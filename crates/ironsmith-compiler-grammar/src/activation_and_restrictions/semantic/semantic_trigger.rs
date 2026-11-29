use crate::word_primitives::WordWindows as _;
use super::*;
use crate::cards::builders::PlayerPredicateAst;

#[path = "zone_change_surfaces.rs"]
mod zone_change_surfaces;
#[path = "permanent_tap_state.rs"]
mod permanent_tap_state;
#[path = "attachment_transitions.rs"]
mod attachment_transitions;
#[path = "phasing_transitions.rs"]
mod phasing_transitions;
mod permanent_lifecycle;
mod passive_damage_recipients;
#[path = "milling_transitions.rs"]
mod milling_transitions;
#[path = "player_attack_declarations.rs"]
mod player_attack_declarations;
#[path = "life_change_triggers.rs"]
mod life_change_triggers;
#[path = "qualified_player_events.rs"]
mod qualified_player_events;
#[path = "control_transitions.rs"]
mod control_transitions;
#[path = "causal_events.rs"]
mod causal_events;
#[path = "combat_declaration_shapes.rs"]
mod combat_declaration_shapes;
#[path = "monarch_triggers.rs"]
mod monarch_triggers;
#[path = "paid_cost_triggers.rs"]
mod paid_cost_triggers;

// Private-zone membership implies ownership. Parse the complete origin list so
// a shared or repeated "your" stays attached to every alternative.
fn owned_exile_origin_words(words: &[&str]) -> Option<(usize, Vec<Zone>)> {
    let start = words.word_windows(6).position(|part| {
        matches!(part[0], "is" | "are") && part[1..] == ["put", "into", "exile", "from", "your"]
    })?;
    let mut rest = &words[start + 6..];
    let mut zones = Vec::new();
    loop {
        let zone = match *rest.first()? {
            "hand" => Zone::Hand,
            "library" => Zone::Library,
            "graveyard" => Zone::Graveyard,
            _ => return None,
        };
        if !zones.contains(&zone) {
            zones.push(zone);
        }
        rest = &rest[1..];
        if rest.is_empty() {
            return Some((start, zones));
        }
        if !matches!(rest[0], "and/or" | "or" | "and") {
            return None;
        }
        let connector_len = if rest.starts_with(&["and", "or"]) {
            2
        } else {
            1
        };
        rest = &rest[connector_len..];
        if rest.first() == Some(&"your") {
            rest = &rest[1..];
        }
    }
}

pub(super) fn try_parse_combat_damage_trigger_lexed(
    tokens: &[OwnedLexToken],
) -> Result<Option<TriggerSpec>, CardTextError> {
    let words = crate::lexer::token_word_refs(tokens);
    if trigger_atom_word(&words, TriggerClauseAtom::Deal).is_none()
        || !trigger_pattern_accepts(&words, COMBAT_DAMAGE_TRIGGER_PATTERN)
    {
        return Ok(None);
    }
    // A damage atom cannot own a union that also names another event.
    if trigger_atom_token(tokens, TriggerClauseAtom::Enter).is_some() {
        return Ok(None);
    }
    // "this creature deals combat damage to a player or dies" (Park Heights
    // Maverick): the trailing bare death verb is a second event of the same
    // subject, owned by the shared-subject `or` union.
    if matches!(words.as_slice(), [.., "or", "dies" | "die"]) {
        return Ok(None);
    }
    // "Whenever a creature you control deals combat damage during your turn"
    // (Quilled Greatwurm, The Aetherspark): the turn restriction qualifies
    // the event instead of being dropped with the damage recipient words.
    if let Some(without_turn) = crate::grammar::primitives::strip_lexed_suffix_phrase(
        tokens,
        &["during", "your", "turn"],
    ) {
        let without_turn = without_turn.to_vec();
        let core_words = crate::lexer::token_word_refs(&without_turn);
        let trigger = parse_combat_damage_trigger_lexed(&without_turn, &core_words)?;
        return Ok(Some(TriggerSpec::ConditionQualified {
            trigger: Box::new(trigger),
            condition: crate::cards::builders::PredicateAst::YourTurn,
            surface: "during your turn".to_string(),
        }));
    }
    parse_combat_damage_trigger_lexed(tokens, &words).map(Some)
}

fn parse_combat_damage_trigger_lexed(
    tokens: &[OwnedLexToken],
    words: &[&str],
) -> Result<TriggerSpec, CardTextError> {
    let Some(deals_idx) = trigger_atom_token(tokens, TriggerClauseAtom::Deal) else {
        return Ok(TriggerSpec::ThisDealsCombatDamage);
    };
    // Every reading below is the combat damage event this verb names.
    crate::word_claims::claim_tokens(&tokens[deals_idx..=deals_idx]);
    // "deals combat damage": the combat qualifier of that event (the pattern
    // gate only looked ahead at it).
    if let Some(combat) = tokens.get(deals_idx + 1)
        && combat.as_word() == Some("combat")
    {
        crate::word_claims::claim_tokens(std::slice::from_ref(combat));
    }
    let subject_tokens = &tokens[..deals_idx];
    let subject_words = ActivationRestrictionCompatWords::new(subject_tokens);
    let subject_words = subject_words.to_word_refs();
    let source_surface = source_reference_surface_for_words(&subject_words)
        .or_else(|| this_source_surface_for_words(&subject_words));
    // "this creature deals ...": the subject is the source.
    if source_surface.is_some() {
        crate::word_claims::claim_tokens(subject_tokens);
    }
    let player_subject = trigger_subject_player_selector_lexed(subject_tokens).is_some();
    let one_or_more = has_leading_one_or_more(subject_tokens) || player_subject;
    // The singular controller is quantified outside the group of creatures.
    // A plural opponent qualifier intentionally retains one aggregate group.
    let per_source_controller = one_or_more && subject_words.word_windows(3).any(|words|
        matches!(words, ["an", "opponent", "controls"] | ["a", "player", "controls"]));
    let source_filter = parse_attack_trigger_subject_filter_lexed(subject_tokens)?;
    let Some(damage_idx_rel) =
        trigger_atom_token(&tokens[deals_idx + 1..], TriggerClauseAtom::Damage)
    else {
        return Ok(match source_filter {
            Some(filter) => TriggerSpec::DealsCombatDamage(filter),
            None => TriggerSpec::ThisDealsCombatDamage,
        });
    };
    let damage_idx = deals_idx + 1 + damage_idx_rel;
    let Some(to_idx_rel) = trigger_atom_token(&tokens[damage_idx + 1..], TriggerClauseAtom::To)
    else {
        // "deals combat damage" with no recipient: any combat damage event.
        crate::word_claims::claim_tokens(&tokens[damage_idx..=damage_idx]);
        return Ok(match source_filter {
            Some(filter) => TriggerSpec::DealsCombatDamage(filter),
            None => TriggerSpec::ThisDealsCombatDamage,
        });
    };
    let to_idx = damage_idx + 1 + to_idx_rel;
    let target_tokens = split_target_clause_before_comma(&tokens[to_idx + 1..]);
    if target_tokens.is_empty() {
        return Err(CardTextError::ParseError(format!(
            "missing combat damage recipient filter in trigger clause (clause: '{}')",
            words.join(" ")
        )));
    }
    // "deal(s) [combat] damage to" frames the recipient every reading below
    // interprets.
    for idx in [deals_idx, damage_idx, to_idx] {
        crate::word_claims::claim_tokens(&tokens[idx..=idx]);
    }
    let target_word_view = ActivationRestrictionCompatWords::new(&target_tokens);
    let target_words = target_word_view.to_word_refs();
    // "deals combat damage to a player who doesn't have a contract counter"
    // (Miss Highwater): the damaged player's own counters (CR 122.1) qualify
    // the damage event as it is dealt.
    if let Some((noun, has, counter_words)) = match target_words.as_slice() {
        ["a" | "an", noun @ ("player" | "opponent"), "who", "doesn't" | "doesnt", "have", "a" | "an" | "any", rest @ ..]
        | ["a" | "an", noun @ ("player" | "opponent"), "who", "does", "not", "have", "a" | "an" | "any", rest @ ..]
        | ["a" | "an", noun @ ("player" | "opponent"), "who", "has", "no", rest @ ..] => {
            Some((*noun, false, rest))
        }
        ["a" | "an", noun @ ("player" | "opponent"), "who", "has", "a" | "an" | "one" | "any", rest @ ..] => {
            Some((*noun, true, rest))
        }
        _ => None,
    } && matches!(counter_words.last(), Some(&("counter" | "counters")))
        && counter_words.len() >= 2
        && let Some(counter_type) = crate::grammar::filters::parse_counter_type_words(counter_words)
    {
        let mut base_tokens = tokens[..=to_idx].to_vec();
        let article = if noun == "opponent" { "an" } else { "a" };
        base_tokens.extend(crate::lexer::synthetic_word_tokens([article, noun]));
        let base_words = crate::lexer::token_word_refs(&base_tokens);
        let base = parse_combat_damage_trigger_lexed(&base_tokens, &base_words)?;
        crate::word_claims::claim_tokens(&target_tokens);
        let counters = crate::effect::Value::PlayerCounters(PlayerFilter::IteratedPlayer, counter_type);
        let counter_phrase = counter_words.join(" ");
        let surface = if has {
            format!("who has a {counter_phrase}")
        } else {
            format!("who doesn't have a {counter_phrase}")
        };
        return Ok(TriggerSpec::ConditionQualified {
            trigger: Box::new(base),
            condition: crate::cards::builders::PredicateAst::ValueComparison {
                left: counters,
                operator: if has {
                    crate::effect::ValueComparisonOperator::GreaterThan
                } else {
                    crate::effect::ValueComparisonOperator::Equal
                },
                right: crate::effect::Value::Fixed(0),
            },
            surface,
        });
    }
    // "... to a player" triggers once for each damaged player; "... to one
    // or more players / of your opponents" once for the whole event.
    let each_damaged_player = !has_leading_one_or_more(&target_tokens);
    // "deals combat damage to a player who controls more lands than you"
    // (Cartographer's Hawk): a damaged-player condition, not an object noun.
    let controls_more_player = match target_words.as_slice() {
        [
            "a" | "an",
            "player" | "opponent",
            "who",
            "controls",
            "more",
            noun,
            "than",
            "you",
        ] => [
            ("lands", crate::types::CardType::Land),
            ("creatures", crate::types::CardType::Creature),
            ("artifacts", crate::types::CardType::Artifact),
            ("enchantments", crate::types::CardType::Enchantment),
            ("planeswalkers", crate::types::CardType::Planeswalker),
        ]
        .into_iter()
        .find(|(word, _)| word == noun)
        .map(|(_, card_type)| PlayerFilter::OpponentWithMoreControlledObjectsThan {
            player: Box::new(PlayerFilter::You),
            filter: Box::new(ObjectFilter::default().with_type(card_type)),
            fewer: false,
            as_you_activate: false,
            minimum_difference: 0,
        }),
        // "Whenever a creature deals combat damage to its owner": the damaged
        // player is the damage source's own owner/controller.
        ["its", "owner"] if source_filter.is_some() => Some(PlayerFilter::OwnerOf(
            crate::filter::ObjectRef::FilterCandidate,
        )),
        ["its", "controller"] if source_filter.is_some() => Some(PlayerFilter::ControllerOf(
            crate::filter::ObjectRef::FilterCandidate,
        )),
        // "Whenever this creature deals combat damage to defending player"
        // (Electryte, Latulla's Orders): the defending player of the current
        // combat (CR 506.2). Trigger matching resolves it from the combat
        // state of the damage event.
        ["defending", "player"] | ["the", "defending", "player"] => Some(PlayerFilter::Defending),
        _ => None,
    };
    let exact_recipient = controls_more_player.is_some();
    if let Some(player) =
        controls_more_player.or_else(|| parse_trigger_subject_player_filter(&target_words))
    {
        if exact_recipient {
            // The exact recipient shapes above are read whole.
            crate::word_claims::claim_tokens(&target_tokens);
        }
        return Ok(match source_filter {
            Some(source) if one_or_more => TriggerSpec::DealsCombatDamageToPlayerOneOrMore {
                source,
                player,
                each_damaged_player,
                per_source_controller,
                recipient_passive: false,
                during_your_turn: false,
                object_recipient: None,
            },
            Some(source) => TriggerSpec::DealsCombatDamageToPlayer { source, player },
            None => TriggerSpec::ThisDealsCombatDamageToPlayer {
                player,
                source_surface,
            },
        });
    }

    if let Some((player, target_filter, player_first)) =
        parse_player_or_object_damage_recipient(&target_tokens)
    {
        // "Whenever one or more Dragons you control deal combat damage to a
        // player or battle" (Zurgo and Ojutai): one grouped event for each
        // damaged player or battle, not a per-source battle trigger.
        if one_or_more
            && each_damaged_player
            && !per_source_controller
            && player_first
            && let Some(source) = source_filter.clone()
        {
            return Ok(TriggerSpec::DealsCombatDamageToPlayerOneOrMore {
                source,
                player,
                each_damaged_player,
                per_source_controller,
                recipient_passive: false,
                during_your_turn: false,
                object_recipient: Some(target_filter),
            });
        }
        let player_trigger = match source_filter.clone() {
            Some(source) if one_or_more => TriggerSpec::DealsCombatDamageToPlayerOneOrMore {
                source,
                player,
                each_damaged_player,
                per_source_controller,
                recipient_passive: false,
                during_your_turn: false,
                object_recipient: None,
            },
            Some(source) => TriggerSpec::DealsCombatDamageToPlayer { source, player },
            None if player == PlayerFilter::Any => TriggerSpec::ThisDealsCombatDamageToPlayer {
                player,
                source_surface: source_surface.clone(),
            },
            None => {
                return Err(CardTextError::ParseError(format!(
                    "unsupported combat damage player recipient filter in trigger clause (clause: '{}')",
                    words.join(" ")
                )));
            }
        };
        let object_trigger = match source_filter {
            Some(source) => TriggerSpec::DealsCombatDamageTo {
                source,
                target: target_filter,
            },
            None => TriggerSpec::ThisDealsCombatDamageTo(target_filter),
        };
        return Ok(if player_first {
            TriggerSpec::Either(Box::new(player_trigger), Box::new(object_trigger))
        } else {
            TriggerSpec::Either(Box::new(object_trigger), Box::new(player_trigger))
        });
    }

    let target_one_or_more = has_leading_one_or_more(&target_tokens);
    let target_tokens = strip_leading_one_or_more_lexed(&target_tokens);
    let target_words = ActivationRestrictionCompatWords::new(target_tokens).to_word_refs();
    let target_surface = source_reference_surface_for_words(&target_words)
        .or_else(|| this_source_surface_for_words(&target_words));
    let mut target_filter = if let Some(surface) = target_surface {
        ObjectFilter::source_with_surface(surface)
    } else {
        parse_object_filter_lexed(target_tokens, false).map_err(|_| {
            CardTextError::ParseError(format!(
                "unsupported combat damage recipient filter in trigger clause (clause: '{}')",
                words.join(" ")
            ))
        })?
    };
    target_filter.set_union_one_or_more(target_one_or_more);
    Ok(match source_filter {
        Some(source) => TriggerSpec::DealsCombatDamageTo {
            source,
            target: target_filter,
        },
        None => TriggerSpec::ThisDealsCombatDamageTo(target_filter),
    })
}

pub(super) fn try_parse_source_with_filtered_attack_count_trigger_lexed(
    tokens: &[OwnedLexToken],
) -> Result<Option<TriggerSpec>, CardTextError> {
    let words = crate::lexer::token_word_refs(tokens);
    if !matches!(words.last(), Some(&"attack" | &"attacks")) {
        return Ok(None);
    }

    let attack_word_idx = words.len().saturating_sub(1);
    let attack_token_idx =
        trigger_word_token_start(tokens, attack_word_idx).unwrap_or(tokens.len());
    let subject_tokens = &tokens[..attack_token_idx];
    let Some(and_idx) = trigger_atom_token(subject_tokens, TriggerClauseAtom::And) else {
        return Ok(None);
    };
    let left = trim_edge_punctuation(&subject_tokens[..and_idx]);
    let right = trim_edge_punctuation(&subject_tokens[and_idx + 1..]);
    if left.is_empty()
        || !token_slice_at_is(&right, 0, "at")
        || !token_slice_at_is(&right, 1, "least")
    {
        return Ok(None);
    }
    let Some((other_count, used)) = parse_number(&right[2..]) else {
        return Ok(None);
    };
    let other_surface = right
        .get(2 + used)
        .is_some_and(|token| token.is_word("other"));
    let filter_start = 2 + used + usize::from(other_surface);
    if right[filter_start..].is_empty() {
        return Ok(None);
    }
    let Some(other_filter) = parse_attack_trigger_subject_filter_lexed(&right[filter_start..])?
    else {
        return Ok(None);
    };

    // A non-source subject ("equipped creature", "enchanted creature") is the
    // attacker the threshold is counted around; it must not collapse into the
    // source (an Equipment never attacks itself).
    let left_word_view = ActivationRestrictionCompatWords::new(&left);
    let left_words = non_article_word_refs(&left_word_view.to_word_refs());
    let subject_filter = if is_source_reference_words(&left_words)
        || source_reference_surface_for_trigger_subject(&left).is_some()
    {
        None
    } else {
        parse_attack_trigger_subject_filter_lexed(&left)?.filter(|filter| !filter.source)
    };

    // "<subject> and at least N other <filter> attack": the conjunction, the
    // count and the attack verb are read here (the filters read themselves).
    crate::word_claims::claim_tokens(&subject_tokens[and_idx..=and_idx]);
    crate::word_claims::claim_tokens(&right[..filter_start]);
    crate::word_claims::claim_tokens(&tokens[attack_token_idx..]);
    if subject_filter.is_none() && is_source_reference_words(&left_words) {
        crate::word_claims::claim_tokens(&left);
    }
    let rendered_subject = crate::lexer::render_token_slice(&left).trim().to_string();
    let display_subject = (rendered_subject != "this")
        .then_some(rendered_subject)
        .filter(|subject| !subject.is_empty());
    Ok(Some(TriggerSpec::ThisAttacksWithNOthers {
        other_count,
        display_subject,
        other_filter: Some(other_filter),
        other_surface,
        subject_filter,
    }))
}

#[path = "designated_counter_cause.rs"]
mod designated_counter_cause;

#[path = "named_action_trigger.rs"]
mod named_action_trigger;

fn you_attack_with_at_least(tokens: &[OwnedLexToken]) -> Result<Option<TriggerSpec>, CardTextError> {
    let view = crate::lexer::TokenWordView::new(tokens);
    let words = view.word_refs();
    if !words.starts_with(&["you", "attack", "with"]) || words.len() <= 3 { return Ok(None); }
    let Some(start) = view.token_start_indices().get(3).copied() else { return Ok(None); };
    let Some((count, object_tokens)) = parse_leading_or_more_quantifier(&tokens[start..]) else { return Ok(None); };
    if count < 2 || object_tokens.is_empty() { return Ok(None); }
    let Ok(mut filter) = parse_object_filter_lexed(object_tokens, false) else { return Ok(None); };
    if filter.controller.is_none() { filter.controller = Some(PlayerFilter::You); }
    filter.set_union_one_or_more(true);
    crate::word_claims::claim_tokens(tokens);
    Ok(Some(TriggerSpec::AttacksOneOrMoreWithMinTotal { filter, min_total_attackers: count, per_attacking_player: false }))
}

/// "this and at least one other creature you control become tapped"
/// (Rapport) is one paired event, read before any union split at its "and".
pub(super) fn parse_paired_source_tap_trigger_lexed(
    tokens: &[OwnedLexToken],
) -> Result<Option<TriggerSpec>, CardTextError> {
    if !crate::lexer::token_word_refs(tokens).windows(4).any(|window| window == ["and", "at", "least", "one"]) {
        return Ok(None);
    }
    permanent_tap_state::parse_permanent_tap_state_trigger(tokens)
}

pub(super) fn parse_trigger_clause_lexed_unstacked(
    tokens: &[OwnedLexToken],
) -> Result<TriggerSpec, CardTextError> {
    if let Some(trigger) = designated_counter_cause::read(tokens)? { return Ok(trigger); }
    if let Some(trigger) = named_action_trigger::read_participant_event_union(tokens) { return Ok(trigger); }
    if let Some(trigger) = named_action_trigger::read(tokens)? { return Ok(trigger); }
    // "you attack with three or more creatures" (also as one branch of an
    // "enters or you attack with ..." union): one trigger per declaration
    // with at least that many of your attackers.
    if let Some(trigger) = you_attack_with_at_least(tokens)? { return Ok(trigger); }
    // A bounded characteristic-gain clause describes a transition, not an
    // invocation of the effect which happens to produce it.
    {
        let view = crate::lexer::TokenWordView::new(tokens);
        let words = view.word_refs();
        if let Some(becomes) = words.iter().position(|word| *word == "becomes") {
            let mut value_start = becomes + 1;
            if matches!(words.get(value_start), Some(&"a" | &"an")) { value_start += 1; }
            // An object noun phrase never opens with a player subject: "you
            // cast a creature spell or a creature you control becomes ..." is
            // a union of two events, owned by the union reader.
            let player_subject = words.first() == Some(&"you")
                || matches!(words.get(1), Some(&"player" | &"opponent" | &"players" | &"opponents"));
            if becomes > 0 && value_start < words.len() && !player_subject {
                let value = words[value_start..].join(" ");
                let characteristic = crate::util::parse_card_type(&value)
                    .map(ironsmith_core::trigger_model::GainedCharacteristic::CardType)
                    .or_else(|| crate::util::parse_supertype_word(&value)
                        .map(ironsmith_core::trigger_model::GainedCharacteristic::Supertype))
                    .or_else(|| crate::util::parse_subtype_word(&value)
                        .map(ironsmith_core::trigger_model::GainedCharacteristic::Subtype));
                if let Some(characteristic) = characteristic {
                    let end = view.token_start_indices()[becomes];
                    // A complete disjunction may end in this gain clause.
                    // Let the existing union owner split it rather than
                    // claiming its entire prefix as one object noun phrase.
                    if crate::word_claims::probe_only(|| parse_object_filter_lexed(&tokens[..end], false)).is_ok() {
                        let source_filter = parse_object_filter_lexed(&tokens[..end], false)?;
                        crate::word_claims::claim_tokens(&tokens[end..]);
                        return Ok(TriggerSpec::CharacteristicGained(ironsmith_core::trigger_model::CharacteristicGainTrigger {
                            filter: source_filter, characteristic,
                        }));
                    }
                }
            }
        }
    }
    if crate::lexer::token_word_refs(tokens).as_slice() == ["a", "number", "is", "chosen", "for", "this", "permanent"] {
        crate::word_claims::claim_tokens(tokens);
        return Ok(TriggerSpec::KeywordActionFromSource { action: crate::events::KeywordActionKind::ChoosePermanentNumber, player: PlayerFilter::Any });
    }
    let cause_words=crate::lexer::token_word_refs(tokens);
    let owned_cause = if cause_words.len() >= 8 {
        let start = cause_words.len()-8;
        match &cause_words[start..] {
            ["caused","by","its",label,"activated","ability","you","activated"] => Some((start,*label,Some(PlayerFilter::You))),
            _ => None,
        }
    } else { None }.or_else(|| {
        let start = cause_words.len().checked_sub(6)?;
        match &cause_words[start..] {
            ["caused","by","its",label,"activated","ability"] => Some((start,*label,None)),
            _ => None,
        }
    });
    if let Some((start,label,activator)) = owned_cause {
        let cut=trigger_word_token_start(tokens,start).unwrap_or(tokens.len());
        let filter=match parse_trigger_clause_lexed_unstacked(&tokens[..cut])? {
            TriggerSpec::PermanentTransforms(filter) => filter,
            TriggerSpec::ThisTransforms {destination_name:None} => ObjectFilter::source(),
            TriggerSpec::ThisTransformsWithSurface {surface,destination_name:None} => ObjectFilter::source_with_surface(surface),
            _ => return Err(CardTextError::ParseError("owned activation cause requires a transform event".into())),
        };
        crate::word_claims::claim_tokens(&tokens[cut..]);
        return Ok(TriggerSpec::PermanentTransformsFromOwnNamedActivation {filter,label:label.to_string(),activator});
    }
    if cause_words.len() >= 6 {
        let start=cause_words.len()-6;
        if let ["caused","by","a",label,"activated","ability"]=&cause_words[start..] {
            let cut=trigger_word_token_start(tokens,start).unwrap_or(tokens.len());
            let filter = match parse_trigger_clause_lexed_unstacked(&tokens[..cut])? {
                TriggerSpec::PermanentTransforms(filter) => filter,
                TriggerSpec::ThisTransforms {destination_name:None} => ObjectFilter::source(),
                TriggerSpec::ThisTransformsWithSurface {surface,destination_name:None} => ObjectFilter::source_with_surface(surface),
                _ => return Err(CardTextError::ParseError("named activation cause requires a transform event".into())),
            };
            crate::word_claims::claim_tokens(&tokens[cut..]);
            return Ok(TriggerSpec::PermanentTransformsFromNamedActivation {filter,label:(*label).to_string()});
        }
    }
    // A named source activation producing a counter event. Source-reference
    // recognition owns the subject; the label never selects rules by card name.
    let named_words = crate::lexer::token_word_refs(tokens);
    if let Some(ability) = named_words.iter().position(|word| *word == "ability")
        && ability >= 2
        && named_words.get(ability+1..) == Some(&["puts", "one", "or", "more", "counters", "on", "it"][..]) {
        let mut source_words = named_words[..ability-1].to_vec();
        let mut owned = Vec::new();
        if let Some(last) = source_words.last_mut() {
            if let Some(base) = last.strip_suffix("'s").or_else(||last.strip_suffix("’s")) {
                owned.push(base.to_string()); *last = &owned[0];
            } else if *last == "s" { source_words.pop(); }
        }
        if is_source_reference_words(&source_words) || source_words == ["its"] {
            crate::word_claims::claim_tokens(tokens);
            return Ok(TriggerSpec::CounterPutOn {
                cause_designation: None,
                filter: ObjectFilter::source(), counter_type: None, source_controller: None,
                one_or_more: true, include_players: false, one_or_more_objects: false,
                activation_label: Some(named_words[ability-1].to_string()),
            });
        }
    }
    // The cause operand is independent of the counter event's recipient,
    // count, kind and the triggered effect body.
    let words = crate::lexer::token_word_refs(tokens);
    if words.len() >= 9 {
        let start = words.len() - 9;
        if let ["caused", "by", "the", label, "activated", "ability", "of", "this", "permanent"] = &words[start..] {
            let cut = trigger_word_token_start(tokens, start).unwrap_or(tokens.len());
            let mut trigger = parse_trigger_clause_lexed_unstacked(&tokens[..cut])?;
            if let TriggerSpec::CounterPutOn { activation_label, .. } = &mut trigger {
                *activation_label = Some((*label).to_string());
                crate::word_claims::claim_tokens(&tokens[cut..]);
                return Ok(trigger);
            }
            return Err(CardTextError::ParseError("named activation cause currently requires a counter-placement event".into()));
        }
    }
    {
        let words = crate::lexer::token_word_refs(tokens);
        let (player, tail) = if words.starts_with(&["you", "planeswalk"]) {
            (PlayerFilter::You, &words[2..])
        } else if words.starts_with(&["a", "player", "planeswalks"]) {
            (PlayerFilter::Any, &words[3..])
        } else { (PlayerFilter::Any, &[][..]) };
        let relation = match tail {
            ["to", "this", "plane" | "permanent" | "card"] | ["to", "this"] => Some(ironsmith_core::tag::PLANESWALK_DESTINATION_TAG),
            ["away", "from", "this", "plane" | "permanent" | "card"] | ["away", "from", "this"] => Some(ironsmith_core::tag::PLANESWALK_ORIGINS_TAG),
            _ => None,
        };
        if let Some(relation) = relation {
            crate::word_claims::claim_tokens(tokens);
            return Ok(TriggerSpec::KeywordActionTaggedObject {
                action: crate::events::KeywordActionKind::Planeswalk, player,
                source_filter: ObjectFilter::default(), object_filter: ObjectFilter::source(),
                object_tag: crate::tag::TagRef::of(relation), during_your_main_phase: false,
            });
        }
    }
    if let Some((subject, name)) = crate::custom_status::gained_trigger(tokens) {
        let mut filter = parse_object_filter_lexed(&subject, false)?;
        filter.custom_statuses.push(name);
        return Ok(TriggerSpec::KeywordAction {
            action: crate::events::KeywordActionKind::CustomStatusGained,
            player: PlayerFilter::Any, source_filter: Some(filter), during_your_turn: false,
        });
    }
    if let Some((base, name, negative)) = crate::custom_status::filter_clause(tokens)
        && crate::lexer::token_word_refs(&base).last() == Some(&"attacks") {
        let mut filter = parse_object_filter_lexed(&base[..base.len()-1], false)?;
        if negative {
            filter.excluded_custom_statuses.push(name);
        } else { filter.custom_statuses.push(name); }
        crate::word_claims::claim_tokens(&base[base.len()-1..]);
        return Ok(TriggerSpec::Attacks(filter));
    }
    // "Whenever a saddled creature you control attacks" (Jandor, Fortuned
    // Traveler): the same event as "attacks while saddled" (CR 702.171b).
    {
        let words = crate::lexer::token_word_refs(tokens);
        if words.len() >= 4
            && words.last() == Some(&"attacks")
            && matches!(words[0], "a" | "an" | "each" | "another")
            && words[1] == "saddled"
            && let Some(saddled) = tokens.iter().position(|token| token.matches_word("saddled"))
            && let Some(attacks) = trigger_word_token_start(tokens, words.len() - 1)
            && saddled < attacks
        {
            let mut subject = tokens[..saddled].to_vec();
            subject.extend_from_slice(&tokens[saddled + 1..attacks]);
            if let Some(filter) = parse_attack_trigger_subject_filter_lexed(&subject)? {
                crate::word_claims::claim_tokens(&tokens[saddled..=saddled]);
                crate::word_claims::claim_tokens(&tokens[attacks..]);
                return Ok(TriggerSpec::AttacksWhileSaddled(filter));
            }
        }
    }
    if let Some(trigger) = combat_declaration_shapes::parse(tokens)? { return Ok(trigger); }
    {
        let words = crate::lexer::token_word_refs(tokens);
        if crate::word_primitives::parse_any_sequence_complete(
            &words,
            &[
                &["this", "phases", "out"],
                &["this", "creature", "phases", "out"],
                &["this", "permanent", "phases", "out"],
            ],
        ) {
            return Ok(TriggerSpec::ThisPhasesOut);
        }

        // "a creature you control attacking causes a triggered ability of
        // that creature to trigger" (Firebender Ascension): an ability of that
        // source triggered on its own attack (CR 508.1m).
        if let Some(attacking_idx) =
            crate::slice_primitives::select_position(&words, |word| *word == "attacking")
            && attacking_idx > 0
            && words.get(attacking_idx + 1..).is_some_and(|tail| {
                crate::word_primitives::parse_sequence_complete(
                    tail,
                    &[
                        "causes", "a", "triggered", "ability", "of", "that", "creature", "to",
                        "trigger",
                    ],
                )
            })
        {
            let attacking_token_idx = trigger_word_token_start(tokens, attacking_idx)
                .ok_or_else(|| CardTextError::ParseError("missing attacking source".to_string()))?;
            let source_tokens = strip_leading_articles(&tokens[..attacking_token_idx]);
            let source_filter = parse_object_filter_lexed(&source_tokens, false)?;
            crate::word_claims::claim_word(words[attacking_idx]);
            return Ok(TriggerSpec::AbilityTriggered {
                another: false,
                source_filter: Some(source_filter),
                caused_by_source_entering: false,
                caused_by_source_attacking: true,
                caused_by_permanent_entering: false,
            });
        }

        if let Some(entering_idx) =
            crate::slice_primitives::select_position(&words, |word| *word == "entering")
            && entering_idx > 0
            && words.get(entering_idx + 1..).is_some_and(|tail| {
                crate::word_primitives::parse_choice_sequence_complete(
                    tail,
                    &[
                        &["under"],
                        &["an"],
                        &["opponent's", "opponents", "opponent"],
                        &["control"],
                        &["causes"],
                        &["a"],
                        &["triggered"],
                        &["ability"],
                        &["of"],
                        &["that"],
                        &["creature"],
                        &["to"],
                        &["trigger"],
                    ],
                )
            })
        {
            let entering_token_idx = trigger_word_token_start(tokens, entering_idx)
                .ok_or_else(|| CardTextError::ParseError("missing entering source".to_string()))?;
            let source_tokens = strip_leading_articles(&tokens[..entering_token_idx]);
            let mut source_filter = parse_object_filter_lexed(&source_tokens, false)?;
            source_filter.controller = Some(PlayerFilter::Opponent);
            crate::word_claims::claim_word(words[entering_idx]);
            return Ok(TriggerSpec::AbilityTriggered {
                another: false,
                source_filter: Some(source_filter),
                caused_by_source_entering: true,
                caused_by_source_attacking: false,
                caused_by_permanent_entering: false,
            });
        }
    }
    fn parse_damage_by_dies_trigger_lexed(
        subject_tokens: &[OwnedLexToken],
        other: bool,
        clause_words: &[&str],
    ) -> Result<Option<TriggerSpec>, CardTextError> {
        let subject_word_view = ActivationRestrictionCompatWords::new(subject_tokens);
        let subject_words = subject_word_view.to_word_refs();
        if subject_words.len() < 7 {
            return Ok(None);
        }

        let Some(dealt_word_idx) =
            crate::word_primitives::parse_sequence_start(&subject_words, &["dealt", "damage"])
        else {
            return Ok(None);
        };

        // Both Oracle orders carry the same history predicate:
        //   "dealt damage by [source] this turn"
        //   "dealt damage this turn by [source]"
        let (damager_start_word_idx, damager_end_word_idx) =
            if subject_words.get(dealt_word_idx + 2) == Some(&"by")
                && crate::word_primitives::parse_sequence_suffix(&subject_words, &["this", "turn"])
            {
                (dealt_word_idx + 3, subject_words.len() - 2)
            } else if subject_words
                .get(dealt_word_idx + 2..dealt_word_idx + 5)
                .is_some_and(|tail| {
                    crate::word_primitives::parse_sequence_complete(tail, &["this", "turn", "by"])
                })
            {
                (dealt_word_idx + 5, subject_words.len())
            } else {
                return Ok(None);
            };

        let victim_end = trigger_word_token_start(subject_tokens, dealt_word_idx).unwrap_or(0);
        if victim_end == 0 || victim_end > subject_tokens.len() {
            return Ok(None);
        }

        let victim_tokens = trim_edge_punctuation_tokens(&subject_tokens[..victim_end]);
        let victim_tokens = strip_leading_article_tokens(victim_tokens);
        if victim_tokens.is_empty() {
            return Ok(None);
        }

        let damager_start = trigger_word_token_start(subject_tokens, damager_start_word_idx)
            .unwrap_or(subject_tokens.len());
        let damager_end = trigger_word_token_start(subject_tokens, damager_end_word_idx)
            .unwrap_or(subject_tokens.len());
        if damager_start >= damager_end || damager_end > subject_tokens.len() {
            return Ok(None);
        }

        let damager_tokens =
            trim_edge_punctuation_tokens(&subject_tokens[damager_start..damager_end]);
        let damager_word_view = ActivationRestrictionCompatWords::new(damager_tokens);
        let damager_words = damager_word_view.to_word_refs();
        let has_named_source_words = !damager_words.is_empty()
            && !damager_words.first().is_some_and(|word| {
                trigger_word_accepts_pattern(word, DAMAGER_NAMED_SOURCE_LEADING_EXCLUDED_PATTERN)
            })
            && !damager_words
                .iter()
                .any(|word| trigger_word_accepts_pattern(word, GENERIC_DAMAGE_SOURCE_WORD_PATTERN));

        let damager = if trigger_pattern_accepts(&damager_words, THIS_DAMAGE_SOURCE_TRIGGER_PATTERN)
            || has_named_source_words
        {
            Some(DamageBySpec::ThisCreature)
        } else if trigger_pattern_accepts(
            &damager_words,
            EQUIPPED_CREATURE_DAMAGE_SOURCE_TRIGGER_PATTERN,
        ) {
            Some(DamageBySpec::EquippedCreature)
        } else if trigger_pattern_accepts(
            &damager_words,
            ENCHANTED_CREATURE_DAMAGE_SOURCE_TRIGGER_PATTERN,
        ) {
            Some(DamageBySpec::EnchantedCreature)
        } else {
            None
        };

        let victim = parse_object_filter_lexed(victim_tokens, other).map_err(|_| {
            CardTextError::ParseError(format!(
                "unsupported damaged-by trigger victim filter (clause: '{}')",
                clause_words.join(" ")
            ))
        })?;
        // "dealt damage by <source> this turn" / "... this turn by <source>":
        // the preposition introducing the damage source.
        let by_word_idx = if subject_words.get(dealt_word_idx + 2) == Some(&"by") {
            dealt_word_idx + 2
        } else {
            dealt_word_idx + 4
        };
        crate::word_claims::claim_words(&subject_words[by_word_idx..=by_word_idx]);
        if let Some(damager) = damager {
            // The fixed damager phrase ("this creature", "equipped creature").
            crate::word_claims::claim_tokens(damager_tokens);
            return Ok(Some(TriggerSpec::DiesCreatureDealtDamageByThisTurn {
                victim,
                damager,
            }));
        }

        let damager_filter = parse_object_filter_lexed(damager_tokens, false).map_err(|_| {
            CardTextError::ParseError(format!(
                "unsupported filtered damage source in dies trigger (clause: '{}')",
                clause_words.join(" ")
            ))
        })?;
        Ok(Some(
            TriggerSpec::DiesCreatureDealtDamageByFilteredSourceThisTurn {
                victim,
                damager_filter,
            },
        ))
    }

    fn parse_simple_spell_activity_trigger_lexed(
        tokens: &[OwnedLexToken],
        clause_words: &[&str],
    ) -> Result<Option<TriggerSpec>, CardTextError> {
        if !trigger_pattern_accepts(clause_words, SIMPLE_SPELL_ACTIVITY_OBJECT_PATTERN) {
            return Ok(None);
        }
        if trigger_pattern_accepts(clause_words, SIMPLE_SPELL_ACTIVITY_EXCLUDED_WORD_PATTERN)
            || trigger_pattern_accepts(clause_words, SIMPLE_SPELL_ACTIVITY_EXCLUDED_PHRASE_PATTERN)
            || clause_words
                .iter()
                .any(|word| matches!(*word, "exile" | "graveyard" | "hand"))
        {
            // Origin-qualified spell activity needs the typed spell-filter
            // parser below. This older fast path only modeled hand origins
            // and otherwise collapsed "from exile/graveyard" to an ordinary
            // stack spell.
            return Ok(None);
        }

        let cast_idx = trigger_atom_token(tokens, TriggerClauseAtom::Cast);
        let copy_idx = trigger_atom_token(tokens, TriggerClauseAtom::Copy);
        if cast_idx.is_none() && copy_idx.is_none() {
            return Ok(None);
        }

        let timing = crate::word_primitives::sequence_occurs(clause_words, &["during", "combat"])
            .then_some(ironsmith_core::TriggerTimingRestriction::DuringCombat);

        // The caster is named before the cast/copy verb; scanning the whole
        // clause lets a "targets you ..." tail shadow "an opponent casts".
        let subject_end = match (cast_idx, copy_idx) {
            (Some(cast), Some(copy)) => cast.min(copy),
            (Some(cast), None) => cast,
            (None, Some(copy)) => copy,
            (None, None) => tokens.len(),
        };
        let subject_view = ActivationRestrictionCompatWords::new(&tokens[..subject_end]);
        let subject_words = subject_view.to_word_refs();
        // "another player" / "a player other than you" is every player but
        // you; the word facts alone read it as any player (or as you).
        let subject_player = parse_trigger_subject_player_filter(&subject_words);
        let actor = match subject_player {
            Some(PlayerFilter::NotYou) => PlayerFilter::NotYou,
            _ => parse_subject_clause_player_filter(&subject_words),
        };
        // The caster subject is read when it names exactly the caster; the
        // cast/copy verb names the event every reading below builds.
        let subject_names_actor = subject_player.as_ref() == Some(&actor);
        let during_combat = timing.is_some();
        let claim_caster_and_verb = |verb: usize| {
            if subject_names_actor {
                crate::word_claims::claim_tokens(&tokens[..subject_end]);
            }
            crate::word_claims::claim_tokens(&tokens[verb..=verb]);
            if during_combat {
                let _ = crate::word_primitives::parse_sequence_start(
                    clause_words,
                    &["during", "combat"],
                );
            }
        };
        let parse_filter =
            |filter_tokens: &[OwnedLexToken]| -> Result<Option<ObjectFilter>, CardTextError> {
                let envelope =
                    crate::grammar::trigger_subjects::parse_spell_filter_envelope(filter_tokens);
                let filter_tokens = &filter_tokens[..envelope.end];
                // "a spell using teamwork" (Virtual Assistant): the spell was
                // cast with its Teamwork optional cost paid.
                let using_teamwork = crate::lexer::parser_token_word_refs(filter_tokens)
                    .ends_with(&["using", "teamwork"]);
                // Read the receipt first, so words in its name cannot add a
                // modal or kicked condition to the cast event.
                let using_custom = filter_tokens.iter().rposition(|t| t.matches_word("using")).and_then(|start| {
                    crate::custom_identity_filters::bare_payment_name(&filter_tokens[start + 1..])
                        .map(|name| (start, name))
                });
                let filter_tokens = if using_teamwork {
                    let split = filter_tokens.len().saturating_sub(2);
                    crate::word_claims::claim_tokens(&filter_tokens[split..]);
                    &filter_tokens[..split]
                } else if let Some((start, _)) = &using_custom {
                    crate::word_claims::claim_tokens(&filter_tokens[*start..]);
                    &filter_tokens[..*start]
                } else {
                    filter_tokens
                };
                // "a modal spell" (Riku of Many Paths, CR 700.2): a spell
                // whose text offers modes; the adjective becomes a marker.
                let modal_tokens: Vec<OwnedLexToken>;
                let modal_words: Vec<OwnedLexToken> = filter_tokens
                    .iter()
                    .filter(|token| token.matches_word("modal"))
                    .cloned()
                    .collect();
                let modal = !modal_words.is_empty();
                let filter_tokens = if modal {
                    modal_tokens = filter_tokens
                        .iter()
                        .filter(|token| !token.matches_word("modal"))
                        .cloned()
                        .collect();
                    modal_tokens.as_slice()
                } else {
                    filter_tokens
                };
                let filter_words = ActivationRestrictionCompatWords::new(filter_tokens);
                let filter_words = filter_words.to_word_refs();
                let parser_filter_words = crate::lexer::parser_token_word_refs(filter_tokens);
                let filter_surface_facts =
                    crate::grammar::trigger_subjects::parse_spell_filter_surface_facts(
                        &parser_filter_words,
                    );
                let from_their_hand = matches!(
                    (
                        filter_surface_facts.origin,
                        filter_surface_facts.owner,
                    ),
                    (
                        Some(crate::grammar::trigger_subjects::SpellOriginSurface::Hand),
                        Some(
                            crate::grammar::trigger_subjects::SpellOwnerSurface::SubjectActorPronoun
                        )
                    )
                );
                let from_your_hand = crate::word_primitives::sequence_occurs(
                    &filter_words,
                    &["from", "your", "hand"],
                );
                let from_a_hand =
                    crate::word_primitives::sequence_occurs(&filter_words, &["from", "a", "hand"])
                        || crate::word_primitives::sequence_occurs(
                            &filter_words,
                            &["from", "hand"],
                        );
                // A leading "another" excludes the trigger's own source; the
                // relative-clause filter paths don't self-detect it.
                let other = filter_words
                    .first()
                    .is_some_and(|word| matches!(*word, "another" | "other"));
                let is_unqualified_spell =
                    trigger_pattern_accepts(&filter_words, UNQUALIFIED_SPELL_FILTER_PATTERN);
                // "a modal spell" / "a spell using teamwork" leave a bare
                // "a spell" once the marker words are stripped; the marker
                // still needs a filter to live on (an unqualified spell
                // trigger has none).
                if filter_tokens.is_empty() || (is_unqualified_spell && !modal && !using_teamwork && using_custom.is_none()) {
                    return Ok(None);
                }
                // "a kicked spell" (Vine Gecko): the kicked marker is added
                // below.
                let owned = filter_tokens
                    .iter()
                    .filter(|token| token.matches_word(crate::keyword_forms::KICKED))
                    // "you cast your next instant or sorcery spell"
                    // (Twinferno): the possessive restates the caster.
                    .chain(filter_tokens.first().filter(|token| {
                        token.matches_word("your") && matches!(actor, PlayerFilter::You)
                    }));
                crate::word_claims::with_caller_owned(owned, || {
                    parse_object_filter_lexed(filter_tokens, other)
                })
                    .map(|mut filter| {
                        filter.other |= other;
                        if parser_filter_words.contains(&crate::keyword_forms::KICKED)
                            && !filter
                                .ability_markers
                                .iter()
                                .any(|marker| marker == crate::keyword_forms::KICKED)
                        {
                            filter.ability_markers.push(crate::keyword_forms::KICKED.to_string());
                        }
                        if using_teamwork {
                            filter.ability_markers.push("teamwork".to_string());
                        }
                        if let Some((_, keyword)) = using_custom {
                            filter.ability_markers.push(format!("using {keyword}"));
                        }
                        if modal {
                            // The adjective the marker records.
                            crate::word_claims::claim_tokens(&modal_words);
                            filter.ability_markers.push("modal".to_string());
                        }
                        // The event object is on the stack, but an authored
                        // "from ... hand" clause constrains the cast's origin.
                        if from_their_hand || from_your_hand || from_a_hand {
                            filter.zone = Some(Zone::Hand);
                            filter.cast_origin_zone_owner = filter_surface_facts.owner.map(|owner| owner.zone_owner());
                            if !filter_words.contains(&"own") {
                                filter.owner = None;
                            }
                        }
                        // "Whenever you cast an instant or sorcery spell from
                        // your library" (Melek, Izzet Paragon): the cast origin.
                        if filter_surface_facts.origin
                            == Some(crate::grammar::trigger_subjects::SpellOriginSurface::Library)
                        {
                            filter.zone = Some(Zone::Library);
                            filter.cast_origin_zone_owner = filter_surface_facts.owner.map(|owner| owner.zone_owner());
                            if filter.cast_origin_zone_owner.is_some() && !filter_words.contains(&"own") {
                                filter.owner = None;
                            }
                        }
                        Some(filter)
                    })
                    .map_err(|err| {
                        CardTextError::ParseError(format!(
                            "unsupported spell trigger filter (clause: '{}') [{err:?}]",
                            filter_words.join(" ")
                        ))
                    })
            };

        if let (Some(cast), Some(copy)) = (cast_idx, copy_idx) {
            let (first, second, first_is_cast) = if cast < copy {
                (cast, copy, true)
            } else {
                (copy, cast, false)
            };
            let between_view = ActivationRestrictionCompatWords::new(&tokens[first + 1..second]);
            let between_words = between_view.to_word_refs();
            if trigger_pattern_accepts(&between_words, CAST_OR_COPY_SEPARATOR_PATTERN) {
                let filter = parse_filter(tokens.get(second + 1..).unwrap_or_default())?;
                let cast_trigger = TriggerSpec::SpellCast {
                    filter: filter.clone(),
                    mana_source_filter: None,
                    caster: actor.clone(),
                    timing,
                    during_turn: None,
                    min_spells_this_turn: None,
                    exact_spells_this_turn: None,
                    from_not_hand: false,
                };
                let copied_trigger = TriggerSpec::SpellCopied {
                    filter,
                    copier: actor,
                };
                claim_caster_and_verb(first);
                crate::word_claims::claim_tokens(&tokens[first + 1..=second]);
                return Ok(Some(if first_is_cast {
                    TriggerSpec::Either(Box::new(cast_trigger), Box::new(copied_trigger))
                } else {
                    TriggerSpec::Either(Box::new(copied_trigger), Box::new(cast_trigger))
                }));
            }
        }

        if let Some(cast) = cast_idx {
            let mut filter_tokens = tokens.get(cast + 1..).unwrap_or_default();
            if filter_tokens.is_empty() {
                let mut prefix_tokens = &tokens[..cast];
                while let Some(last_word) = prefix_tokens.last().and_then(OwnedLexToken::as_word) {
                    if trigger_word_accepts_pattern(last_word, LINKING_BE_WORD_PATTERN) {
                        prefix_tokens = &prefix_tokens[..prefix_tokens.len() - 1];
                    } else {
                        break;
                    }
                }
                let has_spell_noun = prefix_tokens
                    .iter()
                    .any(|token| token_matches_clause_shape(token, SPELL_NOUN_PATTERN));
                if has_spell_noun {
                    filter_tokens = prefix_tokens;
                }
            }
            let filter = parse_filter(filter_tokens)?;
            let mana_source_filter =
                super::super::trigger_subject_filters::spell_cast_using_mana_source_filter(
                    tokens.get(cast + 1..).unwrap_or_default(),
                )?;
            claim_caster_and_verb(cast);
            return Ok(Some(TriggerSpec::SpellCast {
                filter,
                mana_source_filter,
                caster: actor,
                timing,
                during_turn: None,
                min_spells_this_turn: None,
                exact_spells_this_turn: None,
                from_not_hand: false,
            }));
        }

        if let Some(copy) = copy_idx {
            let filter = parse_filter(tokens.get(copy + 1..).unwrap_or_default())?;
            claim_caster_and_verb(copy);
            return Ok(Some(TriggerSpec::SpellCopied {
                filter,
                copier: actor,
            }));
        }

        Ok(None)
    }

    fn parse_spell_countered_trigger_lexed(
        tokens: &[OwnedLexToken],
    ) -> Result<Option<TriggerSpec>, CardTextError> {
        let Some(spec) = ability_grammar::parse_spell_countered_trigger_spec_lexed(tokens) else {
            return Ok(None);
        };
        let filter = spec
            .filter_tokens
            .map(|filter_tokens| {
                let filter_words =
                    ActivationRestrictionCompatWords::new(filter_tokens).to_word_refs();
                parse_object_filter_lexed(filter_tokens, false).map_err(|err| {
                    CardTextError::ParseError(format!(
                        "unsupported spell-countered trigger filter (clause: '{}') [{err:?}]",
                        filter_words.join(" ")
                    ))
                })
            })
            .transpose()?;

        Ok(Some(TriggerSpec::SpellCountered {
            filter,
            controller: spec.controller,
        }))
    }

    let word_view = ActivationRestrictionCompatWords::new(tokens);
    let words = word_view.to_word_refs();
    if words.is_empty() {
        return Err(CardTextError::ParseError(
            "empty trigger clause".to_string(),
        ));
    }

    if let [subject @ .., "face" | "faces", "a", "dilemma"] = words.as_slice()
        && let Some(player) = parse_trigger_subject_player_filter(subject)
    {
        // "face(s) a dilemma": the keyword action (choosing modes).
        crate::word_claims::claim_words(&words[subject.len()..]);
        return Ok(TriggerSpec::KeywordAction {
            action: crate::events::KeywordActionKind::FaceDilemma,
            player,
            source_filter: None,
            during_your_turn: false,
        });
    }

    // "a mana ability of this creature resolves" (Tyvar the Bellicose).
    if matches!(
        words.as_slice(),
        ["a", "mana", "ability", "of", "this", "resolves"]
            | ["a", "mana", "ability", "of", "this", "creature" | "permanent" | "artifact" | "land", "resolves"]
    ) {
        crate::word_claims::claim_words(&words);
        return Ok(TriggerSpec::SourceManaAbilityResolves);
    }
    if let Some(trigger) = causal_events::parse(tokens)? { return Ok(trigger); }
    if let Some(trigger) = paid_cost_triggers::parse(tokens) { return Ok(trigger); }
    if let Some(trigger) = monarch_triggers::parse(tokens) {return Ok(trigger);}

    if let Some(player) = parse_unpaid_cumulative_upkeep_player(&words) {
        // "<player> doesn't pay this <source>'s cumulative upkeep": all read.
        crate::word_claims::claim_words(&words);
        return Ok(TriggerSpec::KeywordActionFromSource {
            action: crate::events::KeywordActionKind::CumulativeUpkeepNotPaid,
            player,
        });
    }

    // Ordinary named/source counter-removal triggers are event clauses, even
    // when they do not carry the narrower "this way" provenance suffix. Keep
    // the counter descriptor and grouped surface so loyalty-removal triggers
    // expose the removed amount exactly once.
    let grouped_counter_start =
        crate::word_primitives::parse_sequence_prefix(&words, &["one", "or", "more"])
            .then_some((3usize, true))
            .or_else(|| {
                crate::word_primitives::parse_sequence_prefix(&words, &["a"])
                    .then_some((1usize, false))
            });
    if let Some((descriptor_start_word, one_or_more)) = grouped_counter_start
        && let Some(counter_idx) = words
            .iter()
            .enumerate()
            .skip(descriptor_start_word)
            .find_map(|(idx, word)| matches!(*word, "counter" | "counters").then_some(idx))
        && words
            .get(counter_idx + 1..counter_idx + 4)
            .is_some_and(|tail| {
                crate::word_primitives::parse_choice_sequence_complete(
                    tail,
                    &[&["is", "are"], &["removed"], &["from"]],
                )
            })
    {
        let caused_by_source =
            crate::word_primitives::parse_sequence_suffix(&words, &["this", "way"]);
        let source_word_end = words
            .len()
            .saturating_sub(usize::from(caused_by_source) * 2);
        let source_word_start = counter_idx + 4;
        if source_word_start < source_word_end
            && is_source_reference_words(&words[source_word_start..source_word_end])
        {
            let descriptor_start = trigger_word_token_start(tokens, descriptor_start_word)
                .ok_or_else(|| {
                    CardTextError::ParseError("missing counter descriptor start".to_string())
                })?;
            let descriptor_end =
                trigger_word_token_start(tokens, counter_idx).ok_or_else(|| {
                    CardTextError::ParseError("missing counter descriptor end".to_string())
                })?;
            let source_start = trigger_word_token_start(tokens, source_word_start)
                .ok_or_else(|| CardTextError::ParseError("missing counter source".to_string()))?;
            let source_end =
                trigger_word_token_start(tokens, source_word_end).unwrap_or(tokens.len());
            let counter_type = (descriptor_start < descriptor_end)
                .then(|| {
                    trigger_counter_type_from_descriptor(&tokens[descriptor_start..descriptor_end])
                })
                .flatten();
            if descriptor_start == descriptor_end || counter_type.is_some() {
                let filter =
                    source_reference_surface_for_trigger_subject(&tokens[source_start..source_end])
                        .map(ObjectFilter::source_with_surface)
                        .unwrap_or_else(ObjectFilter::source);
                // The counter noun and the source it leaves.
                crate::word_claims::claim_words(&words[counter_idx..=counter_idx]);
                crate::word_claims::claim_tokens(&tokens[source_start..source_end]);
                return Ok(TriggerSpec::CounterRemovedFrom {
                    source_controller: None,
                    filter,
                    counter_type,
                    last: false,
                    one_or_more,
                    caused_by_source,
                });
            }
        }
    }

    // Active removal names the acting player as well as the changed object.
    if crate::word_primitives::parse_sequence_prefix(&words, &["you", "remove", "the", "last"])
        && let Some(counter_idx) = words.iter().position(|word| *word == "counter")
        && counter_idx > 4
        && words.get(counter_idx + 1) == Some(&"from")
        && is_source_reference_words(&words[counter_idx + 2..])
    {
        let start = trigger_word_token_start(tokens, 4).ok_or_else(|| CardTextError::ParseError("missing counter descriptor".into()))?;
        let end = trigger_word_token_start(tokens, counter_idx).ok_or_else(|| CardTextError::ParseError("missing counter noun".into()))?;
        let source = trigger_word_token_start(tokens, counter_idx + 2).ok_or_else(|| CardTextError::ParseError("missing counter source".into()))?;
        let counter_type = trigger_counter_type_from_descriptor(&tokens[start..end])
            .ok_or_else(|| CardTextError::ParseError("unknown removed counter type".into()))?;
        let filter = source_reference_surface_for_trigger_subject(&tokens[source..])
            .map(ObjectFilter::source_with_surface).unwrap_or_else(ObjectFilter::source);
        // "... counter from <this source>": the noun, preposition and source.
        crate::word_claims::claim_words(&words[counter_idx..counter_idx + 2]);
        crate::word_claims::claim_tokens(&tokens[source..]);
        return Ok(TriggerSpec::CounterRemovedFrom {
            filter, source_controller: Some(PlayerFilter::You),
            counter_type: Some(counter_type), last: true, one_or_more: true, caused_by_source: false,
        });
    }

    // "Whenever you remove a time counter from this card while it's exiled"
    // (Watcher of Hours): every active removal of one named counter by you.
    if crate::word_primitives::parse_sequence_prefix(&words, &["you", "remove"])
        && matches!(words.get(2), Some(&("a" | "an")))
        && let Some(counter_idx) = words.iter().position(|word| *word == "counter")
        && counter_idx > 3
        && words.get(counter_idx + 1) == Some(&"from")
        && is_source_reference_words(&words[counter_idx + 2..])
    {
        let start = trigger_word_token_start(tokens, 3).ok_or_else(|| CardTextError::ParseError("missing counter descriptor".into()))?;
        let end = trigger_word_token_start(tokens, counter_idx).ok_or_else(|| CardTextError::ParseError("missing counter noun".into()))?;
        let source = trigger_word_token_start(tokens, counter_idx + 2).ok_or_else(|| CardTextError::ParseError("missing counter source".into()))?;
        let counter_type = trigger_counter_type_from_descriptor(&tokens[start..end])
            .ok_or_else(|| CardTextError::ParseError("unknown removed counter type".into()))?;
        let filter = source_reference_surface_for_trigger_subject(&tokens[source..])
            .map(ObjectFilter::source_with_surface).unwrap_or_else(ObjectFilter::source);
        // The singular article specifies one removal event; the descriptor
        // reader starts after it, so this event reader owns that token.
        crate::word_claims::claim_words(&words[2..3]);
        // "... counter from <this source>": the noun, preposition and source.
        crate::word_claims::claim_words(&words[counter_idx..counter_idx + 2]);
        crate::word_claims::claim_tokens(&tokens[source..]);
        return Ok(TriggerSpec::CounterRemovedFrom {
            filter, source_controller: Some(PlayerFilter::You),
            counter_type: Some(counter_type), last: false, one_or_more: false, caused_by_source: false,
        });
    }

    // "the last <type> counter is removed from this <source>" is a
    // counter-removal event with an event-time zero remainder, not a generic
    // object subject. Preserve both the named counter and the source surface.
    if crate::word_primitives::parse_sequence_prefix(&words, &["the", "last"])
        && let Some(counter_idx) =
            crate::slice_primitives::select_position(&words, |word| *word == "counter")
        && counter_idx > 2
        && words
            .get(counter_idx + 1..counter_idx + 4)
            .is_some_and(|tail| {
                crate::word_primitives::parse_sequence_complete(tail, &["is", "removed", "from"])
            })
        && let Some(source_words) = words.get(counter_idx + 4..)
        && is_source_reference_words(source_words)
    {
        let descriptor_start = trigger_word_token_start(tokens, 2).ok_or_else(|| {
            CardTextError::ParseError("missing last-counter descriptor".to_string())
        })?;
        let descriptor_end = trigger_word_token_start(tokens, counter_idx)
            .ok_or_else(|| CardTextError::ParseError("missing last-counter noun".to_string()))?;
        let source_start = trigger_word_token_start(tokens, counter_idx + 4)
            .ok_or_else(|| CardTextError::ParseError("missing last-counter source".to_string()))?;
        let counter_type =
            trigger_counter_type_from_descriptor(&tokens[descriptor_start..descriptor_end])
                .ok_or_else(|| {
                    CardTextError::ParseError("unknown last-counter type".to_string())
                })?;
        let filter = source_reference_surface_for_trigger_subject(&tokens[source_start..])
            .map(ObjectFilter::source_with_surface)
            .unwrap_or_else(ObjectFilter::source);
        // The counter noun of "the last <kind> counter is removed".
        crate::word_claims::claim_words(&words[counter_idx..=counter_idx]);
        return Ok(TriggerSpec::CounterRemovedFrom {
                    source_controller: None,
            filter,
            counter_type: Some(counter_type),
            last: true,
            one_or_more: true,
            caused_by_source: false,
        });
    }

    // "... removed from this source this way" is a provenance-qualified
    // counter event, not a damage event whose subject happens to deal damage
    // in the following effect sentence.
    let counter_removed_source = [
        (
            7usize,
            true,
            ONE_OR_MORE_COUNTERS_REMOVED_FROM_PREFIX_PATTERN,
        ),
        (5usize, false, A_COUNTER_REMOVED_FROM_PREFIX_PATTERN),
    ]
    .into_iter()
    .find_map(|(source_word_start, one_or_more, prefix)| {
        if words.len() <= source_word_start + 2
            || !trigger_pattern_accepts(&words[..source_word_start], prefix)
            || !trigger_pattern_accepts(&words[words.len() - 2..], THIS_WAY_EXACT_PATTERN)
        {
            return None;
        }
        let source_word_end = words.len() - 2;
        let source_words = &words[source_word_start..source_word_end];
        if !is_source_reference_words(source_words) {
            return None;
        }
        let source_token_start = trigger_word_token_start(tokens, source_word_start)?;
        let source_token_end = trigger_word_token_start(tokens, source_word_end)?;
        let filter = source_reference_surface_for_trigger_subject(
            &tokens[source_token_start..source_token_end],
        )
        .map(ObjectFilter::source_with_surface)
        .unwrap_or_else(ObjectFilter::source);
        Some(TriggerSpec::CounterRemovedFrom {
                    source_controller: None,
            filter,
            counter_type: None,
            last: false,
            one_or_more,
            caused_by_source: true,
        })
    });
    if let Some(trigger) = counter_removed_source {
        return Ok(trigger);
    }

    if trigger_pattern_accepts(&words, CRAFT_EXILED_FROM_BATTLEFIELD_TRIGGER_PATTERN) {
        return Ok(
            TriggerSpec::ThisExiledFromBattlefieldDuringCostOfAbilityWithMarker {
                marker: "craft".to_string(),
            },
        );
    }

    if words.len() > 6
        && trigger_pattern_accepts(&words, FINAL_CHAPTER_ABILITY_RESOLVES_TRIGGER_PATTERN)
    {
        let mut filter =
            parse_object_filter_lexed(&tokens[5..tokens.len() - 1], false).map_err(|err| {
                CardTextError::ParseError(format!(
                    "unsupported final chapter trigger filter: {} [{err:?}]",
                    words[5..words.len() - 1].join(" ")
                ))
            })?;
        filter.zone.get_or_insert(Zone::Battlefield);
        return Ok(TriggerSpec::FinalChapterAbilityResolved(filter));
    }
    if words.len() > 6
        && trigger_pattern_accepts(&words, FINAL_CHAPTER_ABILITY_TRIGGERS_TRIGGER_PATTERN)
    {
        let mut filter =
            parse_object_filter_lexed(&tokens[5..tokens.len() - 1], false).map_err(|err| {
                CardTextError::ParseError(format!(
                    "unsupported final chapter trigger filter: {} [{err:?}]",
                    words[5..words.len() - 1].join(" ")
                ))
            })?;
        filter.zone.get_or_insert(Zone::Battlefield);
        return Ok(TriggerSpec::FinalChapterAbilityTriggers(filter));
    }

    if trigger_pattern_accepts(&words, DAY_NIGHT_CHANGED_TRIGGER_PATTERN) {
        return Ok(TriggerSpec::DayNightChanged);
    }
    // "Whenever damage that would be dealt to you is prevented" (Selfless
    // Squire): any prevention of damage to you, not only this source's.
    if crate::word_primitives::parse_sequence_complete(
        &words,
        &["damage", "that", "would", "be", "dealt", "to", "you", "is", "prevented"],
    ) {
        return Ok(TriggerSpec::DamageToPlayerPrevented(PlayerFilter::You));
    }
    if crate::word_primitives::parse_sequence_complete(
        &words,
        &["damage", "is", "prevented", "this", "way"],
    ) {
        return Ok(TriggerSpec::DamagePreventedThisWay { source_filter: None });
    }

    if let Some(enters_idx) = trigger_atom_token(tokens, TriggerClauseAtom::Enter) {
        let tail = &tokens[enters_idx + 1..];
        let tail_words = ActivationRestrictionCompatWords::new(tail).to_word_refs();
        let shared_subject_or_combat_damage = trigger_pattern_accepts(
            &tail_words,
            SHARED_SUBJECT_ETB_OR_COMBAT_DAMAGE_TAIL_PATTERN,
        );
        if shared_subject_or_combat_damage {
            let or_idx =
                enters_idx + 1 + tail.iter().position(|token| token.matches_word("or")).unwrap();
            let left_tokens = &tokens[..or_idx];
            let mut right_tokens = tokens[..enters_idx].to_vec();
            right_tokens.extend_from_slice(&tokens[or_idx + 1..]);

            if !left_tokens.is_empty()
                && let (Ok(left), Ok(right)) = (
                    parse_trigger_clause_lexed(left_tokens),
                    parse_trigger_clause_lexed(&right_tokens),
                )
            {
                return Ok(TriggerSpec::Either(Box::new(left), Box::new(right)));
            }
        }
        let shared_subject_or_attack =
            trigger_pattern_accepts(&tail_words, SHARED_SUBJECT_ETB_OR_ATTACK_TAIL_PATTERN);
        if shared_subject_or_attack {
            let or_idx = if trigger_pattern_accepts(&tail_words[..1], OR_WORD_PATTERN) {
                enters_idx + 1
            } else {
                enters_idx + 3
            };
            let attack_idx = or_idx + 1;
            let left_tokens = &tokens[..or_idx];
            let mut right_tokens = tokens[..enters_idx].to_vec();
            right_tokens.push(tokens[attack_idx].clone());

            if !left_tokens.is_empty()
                && let (Ok(left), Ok(right)) = (
                    parse_trigger_clause_lexed(left_tokens),
                    parse_trigger_clause_lexed(&right_tokens),
                )
            {
                return Ok(TriggerSpec::Either(Box::new(left), Box::new(right)));
            }
        }
    }

    // A tagged or filtered subject can occupy either side of one concrete
    // blocking pair: "enchanted creature blocks or becomes blocked by a
    // creature ...". Parse that relationship before the broad `or` splitter;
    // otherwise its right arm is interpreted independently and `becomes`
    // can fall through to an unrelated phase trigger.
    if let Some(blocks_word_idx) = trigger_atom_word(&words, TriggerClauseAtom::Block)
        && words.get(blocks_word_idx..blocks_word_idx + 5)
            == Some(&["blocks", "or", "becomes", "blocked", "by"])
    {
        let subject_end = trigger_word_token_start(tokens, blocks_word_idx).unwrap_or(tokens.len());
        let other_start =
            trigger_word_token_start(tokens, blocks_word_idx + 5).unwrap_or(tokens.len());
        if subject_end > 0
            && other_start < tokens.len()
            && let Some(subject) =
                parse_attack_trigger_subject_filter_lexed(&tokens[..subject_end])?
        {
            let raw_other_tokens = trim_commas(&tokens[other_start..]);
            let one_or_more = has_leading_one_or_more(&raw_other_tokens);
            let other_tokens = strip_leading_one_or_more_lexed(&raw_other_tokens);
            if !other_tokens.is_empty() {
                let mut other = parse_object_filter_lexed(other_tokens, false).map_err(|_| {
                    CardTextError::ParseError(format!(
                        "unsupported opposite blocking-object filter in trigger clause (clause: '{}')",
                        words.join(" ")
                    ))
                })?;
                preserve_trigger_filter_union_surface(&mut other, other_tokens);
                other.set_union_one_or_more(one_or_more);
                // "blocks or becomes blocked by": both blocking relations.
                crate::word_claims::claim_tokens(&tokens[subject_end..other_start]);
                return Ok(TriggerSpec::BlocksOrBecomesBlockedByObject { subject, other });
            }
        }
        // "this creature blocks or becomes blocked by a creature": the `by`
        // object is shared by both arms, so the blocks arm names the blocked
        // creature too. Keep the pair together (the broad `or` splitter would
        // leave the blocks arm without an object, and "that creature" would
        // then bind the blocker itself).
        if subject_end > 0
            && other_start < tokens.len()
            && is_source_reference_words(&crate::lexer::parser_token_word_refs(
                &tokens[..subject_end],
            ))
        {
            let raw_other_tokens = trim_commas(&tokens[other_start..]);
            let one_or_more = has_leading_one_or_more(&raw_other_tokens);
            let other_tokens = strip_leading_one_or_more_lexed(&raw_other_tokens);
            if !other_tokens.is_empty()
                && let Ok(mut other) = parse_object_filter_lexed(other_tokens, false)
            {
                preserve_trigger_filter_union_surface(&mut other, other_tokens);
                other.set_union_one_or_more(one_or_more);
                // The source subject and "blocks or becomes blocked by".
                crate::word_claims::claim_tokens(&tokens[..other_start]);
                return Ok(TriggerSpec::Either(
                    Box::new(TriggerSpec::ThisBlocksObject {
                        filter: other.clone(),
                        min_blocked_objects: one_or_more.then_some(1),
                    }),
                    Box::new(TriggerSpec::ThisBecomesBlockedByObject(other)),
                ));
            }
        }
    }

    // A serial list of complete bare event verbs shares its initial subject.
    // Each arm remains owned by the ordinary single-event reader; no entry,
    // attack or death approximation is allowed to swallow its neighbours.
    if let Some(comma) = tokens.iter().position(|token| token.is_comma())
        && comma > 1
        && tokens.iter().any(|token| token.matches_word("or"))
    {
        let verb = |token: &OwnedLexToken| token.is_any_word(&[
            "enters", "enter", "attacks", "attack", "blocks", "block", "dies", "die",
        ]);
        let start = comma - 1;
        if verb(&tokens[start]) {
            let mut arms = vec![start];
            let mut index = comma;
            let mut complete = true;
            while index < tokens.len() {
                if tokens[index].is_comma() { index += 1; }
                if index < tokens.len() && tokens[index].is_word("or") { index += 1; }
                if index >= tokens.len() || !verb(&tokens[index]) { complete = false; break; }
                arms.push(index);
                index += 1;
                if index < tokens.len() && !tokens[index].is_comma() && !tokens[index].is_word("or") {
                    complete = false; break;
                }
            }
            if complete && arms.len() >= 3 {
                let mut parsed = Vec::new();
                for arm in arms {
                    let mut clause = tokens[..start].to_vec();
                    clause.push(tokens[arm].clone());
                    match parse_trigger_clause_lexed(&clause) {
                        Ok(trigger) => parsed.push(trigger),
                        Err(_) => { complete = false; break; }
                    }
                }
                if complete {
                    crate::word_claims::claim_tokens(&tokens[start..]);
                    let mut parsed = parsed.into_iter();
                    let first = parsed.next().expect("serial list has at least three arms");
                    return Ok(parsed.fold(first, |left, right| TriggerSpec::Either(Box::new(left), Box::new(right))));
                }
            }
        }
    }

    // "this creature attacks, blocks, or becomes the target of a spell": a
    // three-item verb list sharing one subject. Split the leading verb off
    // and union it with the remaining two-item "or" clause.
    if let Some(comma_idx) = tokens.iter().position(|token| token.is_comma())
        && let Some(attack_idx) = trigger_atom_token(tokens, TriggerClauseAtom::Attack)
        && attack_idx > 0
        && attack_idx + 1 == comma_idx
        && tokens
            .get(comma_idx + 1)
            .is_some_and(|token| trigger_token_is_atom(token, TriggerClauseAtom::Block))
        && split_trigger_or_index(&tokens[comma_idx + 1..]).is_some()
    {
        let subject = &tokens[..attack_idx];
        let first = &tokens[..comma_idx];
        let mut rest = subject.to_vec();
        rest.extend(
            trim_commas(&tokens[comma_idx + 1..])
                .into_iter()
                .filter(|token| !token.is_comma()),
        );
        if let (Ok(left), Ok(right)) = (
            parse_trigger_clause_lexed(first),
            parse_trigger_clause_lexed(&rest),
        ) {
            return Ok(TriggerSpec::Either(Box::new(left), Box::new(right)));
        }
    }

    // "you discard one or more cards at random, select one or more targets
    // at random, ..., or roll one or more dice" (Chira, All In): each
    // randomized action is its own event, all sharing the player subject.
    if let Some((subject, arms)) =
        crate::grammar::trigger_clauses::parse_shared_random_action_list(tokens)
        && let Some(player) =
            parse_trigger_subject_player_filter(&crate::lexer::token_word_refs(&tokens[subject.clone()]))
    {
        crate::word_claims::claim_tokens(&tokens[subject.end..]);
        let mut triggers = arms.into_iter().map(|arm| match arm {
            crate::grammar::trigger_clauses::RandomActionTriggerArm::Action(action) => {
                TriggerSpec::KeywordAction {
                    action,
                    player: player.clone(),
                    source_filter: None,
                    during_your_turn: false,
                }
            }
            crate::grammar::trigger_clauses::RandomActionTriggerArm::RollDice => {
                TriggerSpec::PlayerRollsDie { player: player.clone(), one_or_more: true }
            }
        });
        if let Some(first) = triggers.next() {
            return Ok(triggers.fold(first, |left, right| {
                TriggerSpec::Either(Box::new(left), Box::new(right))
            }));
        }
    }
    // A complete keyword-action verb list inherits one player subject. Keep
    // this typed union ahead of the general OR splitter, which otherwise
    // sees a subjectless right arm ("surveil"). Explicit right-hand subjects
    // and trailing qualifiers remain owned by their complete clause rules.
    if let Some((subject, actions)) =
        crate::grammar::trigger_clauses::parse_shared_keyword_action_list(tokens)
        && let Some(player) =
            parse_trigger_subject_player_filter(&crate::lexer::token_word_refs(&tokens[subject.clone()]))
    {
        // The verb list and its separators are this union's arms.
        crate::word_claims::claim_tokens(&tokens[subject.end..]);
        let mut triggers = actions.into_iter().map(|action| TriggerSpec::KeywordAction {
            action,
            player: player.clone(),
            source_filter: None,
            during_your_turn: false,
        });
        if let Some(first) = triggers.next() {
            return Ok(triggers.fold(first, |left, right| {
                TriggerSpec::Either(Box::new(left), Box::new(right))
            }));
        }
    }
    // "an opponent scries, surveils, or searches their library" (River
    // Song): a serial keyword-action list whose final arm is a different
    // complete player action. Every arm shares the subject; the final arm is
    // read as its own complete clause with that subject restored.
    if let Some(or_idx) = tokens.iter().rposition(|token| token.matches_word("or"))
        && or_idx + 1 < tokens.len()
        && tokens
            .get(or_idx + 1)
            .and_then(|token| token.as_word())
            .and_then(crate::events::KeywordActionKind::from_trigger_word)
            .is_none()
    {
        let mut left_end = or_idx;
        while left_end > 0 && tokens[left_end - 1].is_comma() {
            left_end -= 1;
        }
        let action_at = |index: usize| {
            tokens
                .get(index)
                .and_then(|token| token.as_word())
                .and_then(crate::events::KeywordActionKind::from_trigger_word)
        };
        let list_start = (1..left_end).find(|&start| {
            let mut index = start;
            let mut count = 0usize;
            while index < left_end {
                if action_at(index).is_none() {
                    return false;
                }
                count += 1;
                index += 1;
                if index < left_end {
                    if !tokens[index].is_comma() {
                        return false;
                    }
                    index += 1;
                }
            }
            count >= 2
        });
        if let Some(start) = list_start
            && let Some(player) =
                parse_trigger_subject_player_filter(&crate::lexer::token_word_refs(&tokens[..start]))
        {
            let mut last_arm = tokens[..start].to_vec();
            last_arm.extend_from_slice(&tokens[or_idx + 1..]);
            if let Ok(last_trigger) = parse_trigger_clause_lexed(&last_arm) {
                let mut combined: Option<TriggerSpec> = None;
                for index in start..left_end {
                    let Some(action) = action_at(index) else {
                        continue;
                    };
                    let trigger = TriggerSpec::KeywordAction {
                        action,
                        player: player.clone(),
                        source_filter: None,
                        during_your_turn: false,
                    };
                    combined = Some(match combined {
                        Some(left) => TriggerSpec::Either(Box::new(left), Box::new(trigger)),
                        None => trigger,
                    });
                }
                if let Some(left) = combined {
                    // The keyword-action arms, their separators and the "or".
                    crate::word_claims::claim_tokens(&tokens[start..=or_idx]);
                    return Ok(TriggerSpec::Either(Box::new(left), Box::new(last_trigger)));
                }
            }
        }
    }
    if let Some(alternatives) =
        crate::grammar::trigger_clauses::parse_shared_keyword_action_alternatives(tokens)
        && let Some(player) = parse_trigger_subject_player_filter(
            &crate::lexer::token_word_refs(&tokens[alternatives.subject.clone()]),
        )
    {
        // "scry or surveil": both verbs and their "or" are this union.
        crate::word_claims::claim_tokens(&tokens[alternatives.subject.end..]);
        let action_trigger = |action| TriggerSpec::KeywordAction {
            action,
            player: player.clone(),
            source_filter: None,
            during_your_turn: false,
        };
        return Ok(TriggerSpec::Either(
            Box::new(action_trigger(alternatives.left)),
            Box::new(action_trigger(alternatives.right)),
        ));
    }

    if let Some(or_idx) = split_trigger_or_index(tokens) {
        let left_tokens = &tokens[..or_idx];
        let right_tokens = &tokens[or_idx + 1..];
        let right_words = ActivationRestrictionCompatWords::new(right_tokens).to_word_refs();
        let shared_subject_end = if crate::word_primitives::parse_choice_sequence_complete(
            &right_words,
            &[&["block", "blocks"]],
        ) {
            trigger_atom_token(left_tokens, TriggerClauseAtom::Attack)
        } else if crate::word_primitives::parse_choice_sequence_complete(
            &right_words,
            &[&["attack", "attacks"]],
        ) {
            trigger_atom_token(left_tokens, TriggerClauseAtom::Block)
        } else if right_words.first().is_some_and(|word| matches!(*word, "mill" | "mills")) {
            // An explicit player shared by discard/mill alternatives remains
            // the actor of both complete arms (not the effect controller).
            trigger_atom_token(left_tokens, TriggerClauseAtom::Discard)
        } else if right_words
            .first()
            .is_some_and(|word| matches!(*word, "copy" | "copies"))
        {
            trigger_atom_token(left_tokens, TriggerClauseAtom::Cast)
        } else if right_words
            .first()
            .is_some_and(|word| matches!(*word, "cast" | "casts"))
        {
            trigger_atom_token(left_tokens, TriggerClauseAtom::Copy)
                .or_else(|| trigger_atom_token(left_tokens, TriggerClauseAtom::Play))
        } else if right_words
            .first()
            .is_some_and(|word| matches!(*word, "play" | "plays"))
        {
            trigger_atom_token(left_tokens, TriggerClauseAtom::Cast)
        } else if right_words
            .first()
            .is_some_and(|word| matches!(*word, "becomes" | "become"))
        {
            // "enchanted creature blocks or becomes blocked": the right arm
            // shares the left arm's subject, not the ability's source.
            // "this creature leaves the battlefield or becomes untapped"
            // likewise keeps the leaving object as the untap subject.
            trigger_atom_token(left_tokens, TriggerClauseAtom::Block)
                .or_else(|| trigger_atom_token(left_tokens, TriggerClauseAtom::Attack))
                .or_else(|| trigger_atom_token(left_tokens, TriggerClauseAtom::Leave))
        } else if right_words.len() > 2
            && right_words
                .first()
                .is_some_and(|word| matches!(*word, "is" | "are"))
            && right_words.get(1).is_some_and(|word| *word == "put")
        {
            // "a creature you control dies or is put into the command zone"
            // (Reyhan, Last of the Abzan): the movement arm shares the dying
            // subject.
            trigger_atom_token(left_tokens, TriggerClauseAtom::Die)
        } else if right_words.len() > 1
            && right_words
                .first()
                .is_some_and(|word| matches!(*word, "is" | "are"))
            && right_words.get(1).is_some_and(|word| *word == "dealt")
        {
            // "enchanted creature becomes tapped or is dealt damage": the
            // damage arm shares the left arm's subject.
            trigger_atom_token(left_tokens, TriggerClauseAtom::Becomes)
                .or_else(|| trigger_atom_token(left_tokens, TriggerClauseAtom::Attack))
                .or_else(|| trigger_atom_token(left_tokens, TriggerClauseAtom::Block))
        } else if crate::word_primitives::parse_choice_sequence_complete(
            &right_words,
            &[&["dies", "die"]],
        ) {
            // "another creature you control enters or dies" / "an equipped
            // creature you control attacks or dies": the bare verb shares the
            // left arm's subject; it is not the source's own death.
            trigger_atom_token(left_tokens, TriggerClauseAtom::Enter)
                .or_else(|| trigger_atom_token(left_tokens, TriggerClauseAtom::Attack))
                .or_else(|| trigger_atom_token(left_tokens, TriggerClauseAtom::Block))
                .or_else(|| trigger_atom_token(left_tokens, TriggerClauseAtom::Deal))
        } else if right_words.len() > 1
            && right_words
                .first()
                .is_some_and(|word| matches!(*word, "enters" | "enter"))
        {
            // "a creature you control attacks or enters attacking": the
            // entry arm shares the attacking subject; it is not the source's
            // own ETB.
            trigger_atom_token(left_tokens, TriggerClauseAtom::Attack)
                .or_else(|| trigger_atom_token(left_tokens, TriggerClauseAtom::Block))
        } else {
            None
        };
        if let Some(subject_end) = shared_subject_end.filter(|end| *end > 0) {
            let mut shared_subject_right = left_tokens[..subject_end].to_vec();
            shared_subject_right.extend_from_slice(right_tokens);
            // "you play a land or cast a spell from anywhere other than your
            // hand" (Shadow of the Goblin): the trailing origin restricts
            // both arms, so the land arm carries it too.
            let mut left_with_origin = left_tokens.to_vec();
            if trigger_atom_token(left_tokens, TriggerClauseAtom::Play).is_some()
                && let Some(origin_start) = trailing_not_from_hand_origin_start(right_tokens)
            {
                left_with_origin.extend_from_slice(&right_tokens[origin_start..]);
            }
            if let (Ok(left), Ok(right)) = (
                parse_trigger_clause_lexed(&left_with_origin),
                parse_trigger_clause_lexed(&shared_subject_right),
            ) {
                return Ok(TriggerSpec::Either(Box::new(left), Box::new(right)));
            }
        }
        if !left_tokens.is_empty()
            && !right_tokens.is_empty()
            && let (Ok(left), Ok(right)) = (
                parse_trigger_clause_lexed(left_tokens),
                parse_trigger_clause_lexed(right_tokens),
            )
        {
            return Ok(TriggerSpec::Either(Box::new(left), Box::new(right)));
        }
    }
    if let Some(and_idx) = trigger_atom_token(tokens, TriggerClauseAtom::And)
        && tokens
            .get(and_idx + 1)
            .is_some_and(|token| trigger_token_is_atom(token, TriggerClauseAtom::TriggerIntro))
    {
        let left_raw_tokens = &tokens[..and_idx];
        let right_raw_tokens = &tokens[and_idx + 1..];
        let left_tokens = strip_leading_trigger_intro(left_raw_tokens);
        let right_tokens = strip_leading_trigger_intro(right_raw_tokens);
        let mut resolved_right = right_tokens.to_vec();
        if right_tokens
            .first()
            .is_some_and(|token| token.is_word("it"))
            && let Some(enter_idx) = trigger_atom_token(left_tokens, TriggerClauseAtom::Enter)
            && is_source_reference_words(&crate::lexer::parser_token_word_refs(
                &left_tokens[..enter_idx],
            ))
        {
            resolved_right = left_tokens[..enter_idx].to_vec();
            resolved_right.extend_from_slice(&right_tokens[1..]);
        }
        let right_tokens = resolved_right.as_slice();
        if !left_tokens.is_empty()
            && !right_tokens.is_empty()
            && let (Ok(left), Ok(right)) = (
                parse_trigger_clause_lexed(left_tokens),
                parse_trigger_clause_lexed(right_tokens),
            )
        {
            return Ok(TriggerSpec::Either(
                Box::new(apply_leading_trigger_intro_surface(left, left_raw_tokens)),
                Box::new(apply_leading_trigger_intro_surface(right, right_raw_tokens)),
            ));
        }
    }

    if words.len() >= 2
        && trigger_word_at_accepts_pattern(&words, words.len() - 1, ALONE_WORD_PATTERN)
        && trigger_word_at_accepts_pattern(&words, words.len() - 2, ATTACK_OR_ATTACKS_PATTERN)
    {
        let attacks_word_idx = words.len().saturating_sub(2);
        let attacks_token_idx =
            trigger_word_token_start(tokens, attacks_word_idx).unwrap_or(tokens.len());
        let subject_tokens = &tokens[..attacks_token_idx];
        let subject = parse_attack_trigger_subject_filter_lexed(subject_tokens)?;
        crate::word_claims::claim_words(&words[attacks_word_idx..]);
        return Ok(
            match subject {
                Some(filter) => TriggerSpec::AttacksAlone(filter),
                None => TriggerSpec::AttacksAlone(ObjectFilter::source()),
            },
        );
    }

    if let Some(attacks_word_idx) = trigger_atom_word(&words, TriggerClauseAtom::Attack) {
        let tail_words = &words[attacks_word_idx + 1..];
        if tail_words == ["the", "monarch"] {
            let attacks_token_idx =
                trigger_word_token_start(tokens, attacks_word_idx).unwrap_or(tokens.len());
            let subject_tokens = &tokens[..attacks_token_idx];
            let demonstrative = subject_tokens
                .first()
                .is_some_and(|token| token.is_word("that"));
            let mut filter = if demonstrative {
                crate::object_filters::parse_object_filter_lexed(&subject_tokens[1..], false)?
            } else {
                parse_attack_trigger_subject_filter_lexed(subject_tokens)?
                    .unwrap_or_else(ObjectFilter::source)
            };
            if subject_tokens
                .first()
                .is_some_and(|token| token.is_word("that"))
            {
                filter
                    .tagged_constraints
                    .push(crate::target::TaggedObjectConstraint {
                        tag: crate::tag::CompilerReferenceTag::It.bind().into(),
                        relation: crate::target::TaggedOpbjectRelation::IsTaggedObject,
                    });
            }
            filter = filter.attacking_player(PlayerFilter::Any);
            // "[that] ... attacks the monarch": the demonstrative binds the
            // referenced object; verb and defending-monarch tail are read here.
            if demonstrative {
                crate::word_claims::claim_tokens(&subject_tokens[..1]);
            }
            crate::word_claims::claim_words(&words[attacks_word_idx..]);
            return Ok(TriggerSpec::ConditionQualified {
                trigger: Box::new(TriggerSpec::Attacks(filter)),
                condition: crate::cards::builders::PredicateAst::Player(
                    crate::cards::builders::PlayerPredicateAst::PlayerIsMonarch {
                        player: crate::cards::builders::PlayerAst::Defending,
                    },
                ),
                surface: "the defending player is the monarch".to_string(),
            });
        }
        if trigger_pattern_accepts(
            tail_words,
            ATTACKS_YOU_OR_PLANESWALKER_YOU_CONTROL_TAIL_PATTERN,
        ) {
            let attacks_token_idx =
                trigger_word_token_start(tokens, attacks_word_idx).unwrap_or(tokens.len());
            let subject_tokens = &tokens[..attacks_token_idx];
            let subject_filter = parse_attack_trigger_subject_filter_lexed(subject_tokens)?
                .unwrap_or_else(ObjectFilter::source);
            let player_subject = trigger_subject_player_selector_lexed(subject_tokens).is_some();
            return Ok(if player_subject {
                TriggerSpec::AttacksYouOrPlaneswalkerYouControlOneOrMore(subject_filter)
            } else {
                TriggerSpec::AttacksYouOrPlaneswalkerYouControl(subject_filter)
            });
        }
    }

    if words.len() >= 3
        && trigger_word_at_accepts_pattern(&words, words.len() - 3, ATTACK_OR_ATTACKS_PATTERN)
        && trigger_word_at_accepts_pattern(&words, words.len() - 2, WHILE_WORD_PATTERN)
        && trigger_word_at_accepts_pattern(&words, words.len() - 1, SADDLED_WORD_PATTERN)
    {
        let attacks_word_idx = words.len().saturating_sub(3);
        let attacks_token_idx =
            trigger_word_token_start(tokens, attacks_word_idx).unwrap_or(tokens.len());
        let subject_tokens = &tokens[..attacks_token_idx];
        return Ok(
            match parse_attack_trigger_subject_filter_lexed(subject_tokens)? {
                Some(filter) => TriggerSpec::AttacksWhileSaddled(filter),
                None => TriggerSpec::ThisAttacksWhileSaddled,
            },
        );
    }

    if trigger_pattern_accepts(&words, YOU_CAST_THIS_SPELL_TRIGGER_PATTERN) {
        // "you cast this spell[ from ...]": the exact caster and event words.
        if words.starts_with(&["you", "cast", "this", "spell"]) {
            let spell_end = trigger_word_token_start(tokens, 4).unwrap_or(tokens.len());
            crate::word_claims::claim_tokens(&tokens[..spell_end]);
        }
        // "When you cast this spell from your hand" (Banish into Fable) and
        // "from anywhere other than exile" (Rory Williams) qualify the cast
        // event by the spell's origin zone.
        let spell_idx = words
            .word_windows(3)
            .position(|window| matches!(window, ["cast" | "casts", "this", "spell"]))
            .map(|idx| idx + 3);
        let origin = spell_idx.and_then(|idx| {
            let tail = &words[idx..];
            let zone_of = |words: &[&str]| -> Option<Zone> {
                match words {
                    ["your", "hand"] | ["a", "hand"] | ["hand"] => Some(Zone::Hand),
                    ["your", "graveyard"] | ["a", "graveyard"] | ["graveyard"] => {
                        Some(Zone::Graveyard)
                    }
                    ["exile"] => Some(Zone::Exile),
                    ["your", "library"] | ["the", "top", "of", "your", "library"] => {
                        Some(Zone::Library)
                    }
                    ["the", "command", "zone"] => Some(Zone::Command),
                    _ => None,
                }
            };
            match tail {
                ["from", "anywhere", "other", "than", rest @ ..] => {
                    zone_of(rest).map(|zone| (zone, true, rest.contains(&"your")))
                }
                ["from", rest @ ..] => zone_of(rest).map(|zone| (zone, false, rest.contains(&"your"))),
                _ => None,
            }
        });
        if let Some((zone, excluded, your_zone)) = origin {
            let cast_from = crate::cards::builders::PredicateAst::ThisSpellWasCastFromZone(zone);
            let condition = if your_zone {
                crate::cards::builders::PredicateAst::TurnHistory(
                    crate::cards::builders::TurnHistoryPredicateAst::CastFromZone(
                        ironsmith_core::value_model::CastOriginCondition {
                            zone, your_zone, by_you: true, outside_zone: excluded, triggering_object: false,
                        },
                    ),
                )
            } else if excluded {
                crate::cards::builders::PredicateAst::Not(Box::new(cast_from))
            } else {
                cast_from
            };
            let surface = words[spell_idx.unwrap_or(words.len())..].join(" ");
            // "from [anywhere other than] your hand": the origin zone read here.
            if let Some(origin_start) =
                spell_idx.and_then(|idx| trigger_word_token_start(tokens, idx))
            {
                crate::word_claims::claim_tokens(&tokens[origin_start..]);
            }
            return Ok(TriggerSpec::ConditionQualified {
                trigger: Box::new(TriggerSpec::YouCastThisSpell),
                condition,
                surface,
            });
        }
        return Ok(TriggerSpec::YouCastThisSpell);
    }

    if let Some(spell_countered_trigger) = parse_spell_countered_trigger_lexed(tokens)? {
        return Ok(spell_countered_trigger);
    }
    if let Some(spell_activity_trigger) = parse_simple_spell_activity_trigger_lexed(tokens, &words)?
    {
        return Ok(spell_activity_trigger);
    }
    if let Some(spell_activity_trigger) = parse_spell_activity_trigger(tokens)? {
        return Ok(spell_activity_trigger);
    }

    if let Some(play_idx) = trigger_atom_token(tokens, TriggerClauseAtom::Play) {
        let subject_tokens = &tokens[..play_idx];
        let subject_word_view = ActivationRestrictionCompatWords::new(subject_tokens);
        let subject_words = subject_word_view.to_word_refs();
        if let Some(player) = parse_trigger_subject_player_filter(&subject_words) {
            let mut trimmed_object_tokens = trim_commas(&tokens[play_idx + 1..]);
            // "play a land from anywhere other than your hand": the land's
            // play origin excludes its owner's hand.
            let not_from_hand = trailing_not_from_hand_origin_start(&trimmed_object_tokens)
                .map(|start| trimmed_object_tokens.split_off(start));
            let object_tokens = strip_leading_articles(&trimmed_object_tokens);
            let object_word_view = ActivationRestrictionCompatWords::new(&object_tokens);
            let object_words = object_word_view.to_word_refs();
            if object_words
                .iter()
                .any(|word| trigger_word_accepts_pattern(word, LAND_OR_LANDS_PATTERN))
                && let Ok(mut filter) = parse_object_filter_lexed(&object_tokens, false)
            {
                crate::word_claims::claim_tokens(&tokens[play_idx..=play_idx]);
                if let Some(origin_tokens) = &not_from_hand {
                    crate::word_claims::claim_tokens(origin_tokens);
                    filter.excluded_cast_origin_zone = Some(Zone::Hand);
                    filter.excluded_cast_zone_owner = Some(if origin_tokens.iter().any(|token| token.is_word("their")) {
                        ironsmith_core::filter_model::CastZoneOwner::Caster
                    } else {
                        ironsmith_core::filter_model::CastZoneOwner::You
                    });
                }
                return Ok(TriggerSpec::PlayerPlaysLand { player, filter });
            }
            // "Whenever you play an Island" (Jokulmorder): CR 305.1 — only a
            // land is played, so a land-subtype noun names the played land.
            if let Ok(filter) = parse_object_filter_lexed(&object_tokens, false)
                && !filter.subtypes.is_empty()
                && filter.subtypes.iter().all(|subtype| subtype.is_land_subtype())
                && filter.card_types.is_empty()
                && filter.any_of.is_empty()
                && not_from_hand.is_none()
            {
                crate::word_claims::claim_tokens(&tokens[play_idx..=play_idx]);
                return Ok(TriggerSpec::PlayerPlaysLand { player, filter });
            }
        }
    }

    if let Some(search_idx) = trigger_atom_token(tokens, TriggerClauseAtom::Search) {
        let subject_tokens = &tokens[..search_idx];
        let subject_word_view = ActivationRestrictionCompatWords::new(subject_tokens);
        let subject_words = subject_word_view.to_word_refs();
        if let Some(player) = parse_trigger_subject_player_filter(&subject_words) {
            let searched_tokens = trim_commas(&tokens[search_idx + 1..]);
            let searched_word_view = ActivationRestrictionCompatWords::new(&searched_tokens);
            let searched_words = searched_word_view.to_word_refs();
            if trigger_pattern_accepts(&searched_words, LIBRARY_SEARCH_TARGET_PATTERN) {
                crate::word_claims::claim_tokens(&tokens[search_idx..=search_idx]);
                return Ok(TriggerSpec::PlayerSearchesLibrary(player));
            }
        }
    }

    if let Some(shuffle_idx) = trigger_atom_token(tokens, TriggerClauseAtom::Shuffle) {
        let subject_tokens = &tokens[..shuffle_idx];
        let subject_word_view = ActivationRestrictionCompatWords::new(subject_tokens);
        let subject_words = subject_word_view.to_word_refs();
        let shuffled_tokens = trim_commas(&tokens[shuffle_idx + 1..]);
        let shuffled_word_view = ActivationRestrictionCompatWords::new(&shuffled_tokens);
        let shuffled_words = shuffled_word_view.to_word_refs();
        if trigger_pattern_accepts(&shuffled_words, LIBRARY_SHUFFLE_TARGET_PATTERN)
            && let Some((player, caused_by_effect, source_controller_shuffles)) =
                parse_shuffle_trigger_subject(&subject_words)
        {
            crate::word_claims::claim_tokens(&tokens[shuffle_idx..=shuffle_idx]);
            // "a spell or ability causes its controller to": the cause
            // subject, matched word for word.
            if caused_by_effect {
                crate::word_claims::claim_tokens(subject_tokens);
            }
            return Ok(TriggerSpec::PlayerShufflesLibrary {
                player,
                caused_by_effect,
                source_controller_shuffles,
            });
        }
    }

    if let Some(give_idx) = trigger_atom_token(tokens, TriggerClauseAtom::Give) {
        let subject_tokens = &tokens[..give_idx];
        let subject_word_view = ActivationRestrictionCompatWords::new(subject_tokens);
        let subject_words = subject_word_view.to_word_refs();
        if let Some(player) = parse_trigger_subject_player_filter(&subject_words) {
            let gifted_tokens = trim_commas(&tokens[give_idx + 1..]);
            let gifted_word_view = ActivationRestrictionCompatWords::new(&gifted_tokens);
            let gifted_words = gifted_word_view.to_word_refs();
            if trigger_pattern_accepts(&gifted_words, GIFT_TAIL_PATTERN) {
                crate::word_claims::claim_tokens(&tokens[give_idx..=give_idx]);
                return Ok(TriggerSpec::PlayerGivesGift(player));
            }
        }
    }

    if let Some(create_idx) = trigger_atom_token(tokens, TriggerClauseAtom::Create) {
        let subject_tokens = &tokens[..create_idx];
        let subject_word_view = ActivationRestrictionCompatWords::new(subject_tokens);
        let subject_words = subject_word_view.to_word_refs();
        if let Some(player) = parse_trigger_subject_player_filter(&subject_words) {
            // "you create or sacrifice a token" (Mirkwood Bats): one subject
            // performs either verb on the shared object. Distribute the
            // object over both verbs and read each arm on its own.
            if tokens.get(create_idx + 1).is_some_and(|token| token.is_word("or"))
                && tokens.len() > create_idx + 3
            {
                let shared_object = &tokens[create_idx + 3..];
                let mut left_tokens = tokens[..=create_idx].to_vec();
                left_tokens.extend_from_slice(shared_object);
                let mut right_tokens = subject_tokens.to_vec();
                right_tokens.extend_from_slice(&tokens[create_idx + 2..]);
                let left = parse_trigger_clause_lexed(&left_tokens)?;
                let right = parse_trigger_clause_lexed(&right_tokens)?;
                return Ok(TriggerSpec::Either(Box::new(left), Box::new(right)));
            }
            let object_tokens = trim_commas(&tokens[create_idx + 1..]);
            let one_or_more = has_leading_one_or_more(&object_tokens);
            let object_tokens = strip_leading_one_or_more_lexed(&object_tokens);
            let filter = parse_object_filter_lexed(object_tokens, false).map_err(|_| {
                CardTextError::ParseError(format!(
                    "unsupported token-created trigger filter (clause: '{}')",
                    words.join(" ")
                ))
            })?;
            crate::word_claims::claim_tokens(&tokens[create_idx..=create_idx]);
            return Ok(TriggerSpec::TokensCreated {
                player,
                filter,
                one_or_more,
            });
        }
    }

    if let Some(tap_idx) = trigger_atom_token(tokens, TriggerClauseAtom::Tap) {
        let subject_tokens = &tokens[..tap_idx];
        let subject_word_view = ActivationRestrictionCompatWords::new(subject_tokens);
        let subject_words = subject_word_view.to_word_refs();
        if let Some(player) = parse_trigger_subject_player_filter(&subject_words) {
            let after_tap = &tokens[tap_idx + 1..];
            if let Some(for_idx) = trigger_atom_token(after_tap, TriggerClauseAtom::For)
                && for_idx > 0
            {
                let object_tokens = trim_commas(&after_tap[..for_idx]);
                let object_tokens = strip_leading_articles(&object_tokens);
                if !object_tokens.is_empty()
                    && let Ok(filter) = parse_object_filter_lexed(&object_tokens, false)
                {
                    let tapped = TriggerSpec::PlayerTapsForMana { player, filter };
                    // "Whenever you tap a land for {C}" (Ultima, Origin of
                    // Oblivion; Forsaken Monument): the produced mana
                    // qualifies the event itself, like "for mana of the
                    // chosen color" below.
                    let produced = trim_commas(&after_tap[for_idx + 1..]);
                    if let [symbol_token] = produced.as_slice()
                        && symbol_token.as_word().is_none()
                        && let Some(symbols) = crate::util::mana_pips_from_token(symbol_token)
                        && let [symbol] = symbols.as_slice()
                    {
                        // "tap ... for {C}": the tap verb and the produced mana.
                        crate::word_claims::claim_tokens(&tokens[tap_idx..=tap_idx]);
                        crate::word_claims::claim_tokens(&after_tap[for_idx..]);
                        return Ok(TriggerSpec::ConditionQualified {
                            trigger: Box::new(tapped),
                            condition: crate::cards::builders::PredicateAst::TurnHistory(
                                crate::cards::builders::TurnHistoryPredicateAst::TriggeringManaIncludesSymbol(*symbol),
                            ),
                            surface: format!(
                                "for {}",
                                symbol_token.parser_text().to_ascii_uppercase()
                            ),
                        });
                    }
                    // "tap ... for mana": the tap verb and its mana purpose.
                    if crate::lexer::token_word_refs(&produced) == ["mana"] {
                        crate::word_claims::claim_tokens(&tokens[tap_idx..=tap_idx]);
                        crate::word_claims::claim_tokens(&after_tap[for_idx..]);
                    }
                    return Ok(tapped);
                }
            }
        }
    }

    if let Some(tapped_idx) = trigger_atom_token(tokens, TriggerClauseAtom::Tapped)
        && tapped_idx >= 2
        && tokens
            .get(tapped_idx.wrapping_sub(1))
            .is_some_and(|token| trigger_token_is_atom(token, TriggerClauseAtom::IsOrAre))
    {
        let subject_tokens = &tokens[..tapped_idx - 1];
        let after_tapped = &tokens[tapped_idx + 1..];
        if crate::lexer::contains_token_word(after_tapped, "for") {
            let object_tokens = trim_commas(subject_tokens);
            let object_tokens = strip_leading_articles(&object_tokens);
            if !object_tokens.is_empty()
                && let Ok(filter) = parse_object_filter_lexed(&object_tokens, false)
            {
                let tapped = TriggerSpec::PlayerTapsForMana {
                    player: PlayerFilter::Any,
                    filter,
                };
                // "is tapped for mana of the chosen color" (Gauntlet of
                // Power): the produced mana qualifies the event itself.
                let after_words = crate::lexer::token_word_refs(after_tapped);
                if after_words.as_slice() == ["for", "mana", "of", "the", "chosen", "color"] {
                    crate::word_claims::claim_tokens(&tokens[tapped_idx - 1..]);
                    return Ok(TriggerSpec::ConditionQualified {
                        trigger: Box::new(tapped),
                        condition: crate::cards::builders::PredicateAst::TurnHistory(
                            crate::cards::builders::TurnHistoryPredicateAst::TriggeringManaIncludesSourceChosenColor,
                        ),
                        surface: "for mana of the chosen color".to_string(),
                    });
                }
                // "is tapped for mana": the passive tap event and its purpose.
                if after_words.as_slice() == ["for", "mana"] {
                    crate::word_claims::claim_tokens(&tokens[tapped_idx - 1..]);
                }
                return Ok(tapped);
            }
        }
    }

    if crate::word_primitives::parse_any_sequence_complete(
        &words,
        &[
            &["another", "ability", "triggers"],
            &["another", "triggered", "ability", "triggers"],
        ],
    ) {
        return Ok(TriggerSpec::AbilityTriggered {
            another: true,
            source_filter: None,
            caused_by_source_entering: false,
            caused_by_source_attacking: false,
            caused_by_permanent_entering: false,
        });
    }
    if crate::word_primitives::parse_any_sequence_complete(
        &words,
        &[
            &["an", "ability", "triggers"],
            &["a", "triggered", "ability", "triggers"],
        ],
    ) {
        return Ok(TriggerSpec::AbilityTriggered {
            another: false,
            source_filter: None,
            caused_by_source_entering: false,
            caused_by_source_attacking: false,
            caused_by_permanent_entering: false,
        });
    }
    // "a permanent entering causes a triggered ability to trigger" (Strict
    // Proctor): any triggered ability whose trigger event is a permanent
    // entering the battlefield.
    if crate::word_primitives::parse_any_sequence_complete(
        &words,
        &[
            &["a", "permanent", "entering", "causes", "a", "triggered", "ability", "to", "trigger"],
            &[
                "a", "permanent", "entering", "the", "battlefield", "causes", "a", "triggered",
                "ability", "to", "trigger",
            ],
        ],
    ) {
        return Ok(TriggerSpec::AbilityTriggered {
            another: false,
            source_filter: None,
            caused_by_source_entering: false,
            caused_by_source_attacking: false,
            caused_by_permanent_entering: true,
        });
    }

    // "Whenever an ability of equipped creature is activated or triggered"
    // (copy that ability): either event of an ability of that object.
    if let [.., "is", "activated", "or", "triggered"] = &words[..]
        && words.len() > 4
        && let Some(is_token) = trigger_word_token_start(tokens, words.len() - 4)
        && let Some((filter, _)) = parse_ability_of_object_trigger_tail_lexed(
            &tokens[..is_token],
            &words[..words.len() - 4],
        )?
    {
        crate::word_claims::claim_words(&words[words.len() - 4..]);
        return Ok(TriggerSpec::Either(
            Box::new(TriggerSpec::AbilityActivated {
                activator: PlayerFilter::Any,
                filter: filter.clone(),
                non_mana_only: false,
                loyalty_only: false,
                activation_cost_has_tap: None,
            }),
            Box::new(TriggerSpec::AbilityTriggered {
                another: false,
                source_filter: Some(filter),
                caused_by_source_entering: false,
                caused_by_source_attacking: false,
                caused_by_permanent_entering: false,
            }),
        ));
    }
    // "Whenever an ability of equipped creature is activated" (Battlemage's
    // Bracers): the passive form names no activator, so any player's
    // activation of an ability whose source matches counts (CR 602.2).
    if let [.., "is", "activated"] = &words[..]
        && words.len() > 2
        && let Some(is_token) =
            trigger_word_token_start(tokens, words.len() - 2)
        && let Some((filter, non_mana_only)) = parse_ability_of_object_trigger_tail_lexed(
            &tokens[..is_token],
            &words[..words.len() - 2],
        )?
    {
        crate::word_claims::claim_words(&words[words.len() - 2..]);
        return Ok(TriggerSpec::AbilityActivated {
            activator: PlayerFilter::Any,
            filter,
            non_mana_only,
            loyalty_only: false,
            activation_cost_has_tap: None,
        });
    }

    // CR 702.142b: "Whenever a creature you control boasts" (Birgi, God of
    // Storytelling) means that creature's boast ability is activated.
    if let [.., "boasts"] = &words[..]
        && words.len() > 1
        && let Some(boast_token) = trigger_word_token_start(tokens, words.len() - 1)
        && let Ok(filter) = parse_object_filter_lexed(&tokens[..boast_token], false)
    {
        return Ok(TriggerSpec::AbilityActivated {
            activator: PlayerFilter::Any,
            filter: filter.with_ability_marker("boast"),
            non_mana_only: false,
            loyalty_only: false,
            activation_cost_has_tap: None,
        });
    }

    if let Some(activate_idx) = trigger_atom_word(&words, TriggerClauseAtom::Activate) {
        let subject_tokens = &tokens[..activate_idx];
        let subject_word_view = ActivationRestrictionCompatWords::new(subject_tokens);
        let subject_words = subject_word_view.to_word_refs();
        if let Some(activator) = parse_trigger_subject_player_filter(&subject_words) {
            let raw_tail_words = &words[activate_idx + 1..];
            let tail_tokens = &tokens[activate_idx + 1..];
            let (activation_cost_has_tap, ability_tail_tokens, ability_tail_words) =
                split_activation_cost_tap_condition_tail_lexed(tail_tokens, raw_tail_words);
            let ability_tail_tokens = ability_tail_tokens.as_slice();
            let tail_words = ability_tail_words.as_slice();
            // The activation verb every reading below hangs off.
            let claim_verb = || crate::word_claims::claim_words(&words[activate_idx..=activate_idx]);
            // "Whenever an opponent activates a loyalty ability" (Gideon the
            // Oathless): any loyalty ability, whatever its source.
            if matches!(
                tail_words,
                ["a", "loyalty", "ability"] | ["loyalty", "abilities"]
            ) {
                claim_verb();
                crate::word_claims::claim_tokens(ability_tail_tokens);
                return Ok(TriggerSpec::AbilityActivated {
                    activator,
                    filter: ObjectFilter::default(),
                    non_mana_only: false,
                    loyalty_only: true,
                    activation_cost_has_tap,
                });
            }
            if let Some(filter) =
                parse_loyalty_ability_trigger_tail_lexed(ability_tail_tokens, tail_words)?
            {
                claim_verb();
                return Ok(TriggerSpec::AbilityActivated {
                    activator,
                    filter,
                    non_mana_only: false,
                    loyalty_only: true,
                    activation_cost_has_tap,
                });
            }
            if let Some(marker) = parse_named_ability_trigger_tail_lexed(ability_tail_tokens) {
                // "activate(s) a(n) <keyword> ability": the verb and the whole
                // named-ability tail are this reading.
                crate::word_claims::claim_tokens(&tokens[activate_idx..activate_idx + 1]);
                crate::word_claims::claim_tokens(ability_tail_tokens);
                claim_verb();
                return Ok(TriggerSpec::AbilityActivated {
                    activator,
                    filter: ObjectFilter::default().with_ability_marker(marker),
                    non_mana_only: false,
                    loyalty_only: false,
                    activation_cost_has_tap,
                });
            }
            // "activate an invoke ability of a card in your graveyard": the
            // named ability marker plus the object whose ability it is.
            if let Some(of_index) = tail_words.iter().position(|word| *word == "of")
                && of_index >= 2
                && tail_words[of_index - 1] == "ability"
                && tail_words.len() > of_index + 1
                && let Some(of_token) = trigger_word_token_start(ability_tail_tokens, of_index)
                && let Some(marker) = parse_named_ability_trigger_tail_lexed(&ability_tail_tokens[..of_token])
                && let Ok(filter) = parse_object_filter_lexed(&ability_tail_tokens[of_token + 1..], false)
            {
                claim_verb();
                crate::word_claims::claim_tokens(&ability_tail_tokens[..=of_token]);
                return Ok(TriggerSpec::AbilityActivated {
                    activator,
                    filter: filter.with_ability_marker(marker),
                    non_mana_only: false,
                    loyalty_only: false,
                    activation_cost_has_tap,
                });
            }
            if let Some((owner_filter, marker)) =
                parse_possessive_ability_trigger_tail_lexed(ability_tail_tokens, tail_words)?
            {
                let filter = match marker {
                    Some(marker) => owner_filter.with_ability_marker(marker),
                    None => owner_filter,
                };
                claim_verb();
                return Ok(TriggerSpec::AbilityActivated {
                    activator,
                    filter,
                    non_mana_only: false,
                    loyalty_only: false,
                    activation_cost_has_tap,
                });
            }
            if let Some((filter, non_mana_only)) =
                parse_ability_of_object_trigger_tail_lexed(ability_tail_tokens, tail_words)?
            {
                claim_verb();
                return Ok(TriggerSpec::AbilityActivated {
                    activator,
                    filter,
                    non_mana_only,
                    loyalty_only: false,
                    activation_cost_has_tap,
                });
            }
            if let Some(filter) = parse_ability_targets_trigger_tail_lexed(ability_tail_tokens)? {
                claim_verb();
                return Ok(TriggerSpec::AbilityActivated {
                    activator,
                    filter,
                    non_mana_only: false,
                    loyalty_only: false,
                    activation_cost_has_tap,
                });
            }
            if trigger_pattern_accepts(tail_words, ACTIVATED_ABILITY_TAIL_PATTERN) {
                claim_verb();
                return Ok(TriggerSpec::AbilityActivated {
                    activator,
                    filter: ObjectFilter::default(),
                    non_mana_only: trigger_pattern_accepts(tail_words, MANA_ABILITY_TAIL_PATTERN),
                    loyalty_only: false,
                    activation_cost_has_tap,
                });
            }
        }
    }

    if trigger_pattern_accepts(&words, THIS_LEAVES_BATTLEFIELD_TRIGGER_PATTERN)
        || (words.len() == 5
            && trigger_word_at_accepts_pattern(&words, 0, THIS_WORD_PATTERN)
            && trigger_word_at_accepts_pattern(&words, 2, LEAVES_WORD_PATTERN)
            && trigger_word_at_accepts_pattern(&words, 3, THE_WORD_PATTERN)
            && trigger_word_at_accepts_pattern(&words, 4, BATTLEFIELD_WORD_PATTERN))
    {
        let subject_word_count = if words.len() == 5 { 2 } else { 1 };
        let subject_token_end = trigger_word_token_start(tokens, subject_word_count)
            .unwrap_or(subject_word_count.min(tokens.len()));
        return Ok(source_leaves_trigger_for_subject(&tokens[..subject_token_end]));
    }

    if let Some(enters_word_idx) = trigger_atom_word(&words, TriggerClauseAtom::Enter)
        && trigger_pattern_accepts(&words, ENTERS_OR_LEAVES_BATTLEFIELD_SUFFIX_PATTERN)
    {
        let subject_number = enter_trigger_subject_number(words[enters_word_idx]);
        let enters_token_idx =
            trigger_word_token_start(tokens, enters_word_idx).unwrap_or(tokens.len());
        let subject_tokens = &tokens[..enters_token_idx];
        if let Some(surface) = source_reference_surface_for_trigger_subject(
            strip_leading_trigger_intro(subject_tokens),
        ) {
            return Ok(TriggerSpec::Either(
                Box::new(this_enters_battlefield_trigger_spec(
                    Some(surface.clone()),
                    subject_number,
                    None,
                )),
                Box::new(this_leaves_battlefield_trigger_spec(Some(surface))),
            ));
        }
        if token_trigger_pattern_accepts(subject_tokens, &THIS_DESTINATION_TRIGGER_NAME_PATTERN) {
            return Ok(TriggerSpec::Either(
                Box::new(TriggerSpec::ThisEntersBattlefield {
                    origin_condition: None,
                }),
                Box::new(TriggerSpec::ThisLeavesBattlefield),
            ));
        }
    }

    // "Whenever a creature is exiled from the battlefield" (Soulherder): a
    // battlefield exit whose destination is exile.
    if let Some(exiled_word_idx) = words.iter().position(|word| *word == "exiled")
        && exiled_word_idx >= 2
        && matches!(words[exiled_word_idx - 1], "is" | "are")
        && words[exiled_word_idx..] == ["exiled", "from", "the", "battlefield"]
    {
        let verb_token_idx =
            trigger_word_token_start(tokens, exiled_word_idx - 1).unwrap_or(tokens.len());
        let subject_tokens = &tokens[..verb_token_idx];
        if let Some(filter) = crate::grammar::primitives::probe_shape(parse_object_filter_lexed(
            subject_tokens,
            false,
        )) {
            // "is/are exiled from the battlefield": the event verb and origin.
            crate::word_claims::claim_words(&words[exiled_word_idx - 1..]);
            return Ok(TriggerSpec::ExiledFromBattlefield(filter));
        }
    }

    if let Some(leaves_word_idx) = trigger_atom_word(&words, TriggerClauseAtom::Leave)
        && trigger_pattern_accepts(
            &words[leaves_word_idx..],
            LEAVES_BATTLEFIELD_WITHOUT_DYING_SUFFIX_PATTERN,
        )
    {
        let leaves_token_idx =
            trigger_word_token_start(tokens, leaves_word_idx).unwrap_or(tokens.len());
        let subject_tokens = &tokens[..leaves_token_idx];

        if subject_tokens.len() > 2
            && subject_tokens[0].is_word("the")
            && subject_tokens[1].is_word("targeted")
        {
            let filter = parse_object_filter_lexed(&subject_tokens[2..], false)?.match_tagged(
                crate::tag::CompilerReferenceTag::It.bind(),
                TaggedOpbjectRelation::IsTaggedObject,
            );
            return Ok(TriggerSpec::LeavesBattlefield(filter));
        }

        // This form is destination-sensitive: it fires for battlefield exits
        // to hand, exile, library, and so on, but not for deaths. Keep the
        // exclusion typed instead of compiling a broad leaves trigger and
        // treating "without dying" as presentation.
        let mut filter = parse_object_filter_lexed(subject_tokens, false).map_err(|_| {
            CardTextError::ParseError(format!(
                "unsupported filter in leaves-battlefield-without-dying trigger clause (clause: '{}')",
                words.join(" ")
            ))
        })?;
        let one_or_more = has_leading_one_or_more(subject_tokens) || filter.union_is_one_or_more();
        filter.set_union_one_or_more(false);
        return Ok(TriggerSpec::LeavesBattlefieldWithoutDying {
            filter,
            one_or_more,
        });
    }

    if let Some(leaves_word_idx) = trigger_atom_word(&words, TriggerClauseAtom::Leave)
        && trigger_pattern_accepts(&words[leaves_word_idx..], LEAVES_BATTLEFIELD_SUFFIX_PATTERN)
    {
        let leaves_token_idx =
            trigger_word_token_start(tokens, leaves_word_idx).unwrap_or(tokens.len());
        let subject_tokens = &tokens[..leaves_token_idx];

        if let Some(surface) = source_reference_surface_for_trigger_subject(
            strip_leading_trigger_intro(subject_tokens),
        ) {
            return Ok(this_leaves_battlefield_trigger_spec(Some(surface)));
        }

        if let Some(or_idx) = trigger_atom_token(subject_tokens, TriggerClauseAtom::Or) {
            let left_tokens = &subject_tokens[..or_idx];
            let mut right_tokens = &subject_tokens[or_idx + 1..];
            let left_words = non_article_word_refs(
                &ActivationRestrictionCompatWords::new(left_tokens).to_word_refs(),
            );
            if is_source_reference_words(&left_words) && !right_tokens.is_empty() {
                let mut other = false;
                if token_trigger_pattern_accepts(right_tokens, &OTHER_OR_ANOTHER_PREFIX_PATTERN) {
                    other = true;
                    right_tokens = &right_tokens[1..];
                }
                let parsed_filter =
                    parse_subtype_list_enters_trigger_filter_lexed(right_tokens, other).or_else(
                        || {
                            crate::grammar::primitives::probe_shape(parse_object_filter_lexed(
                                right_tokens,
                                other,
                            ))
                        },
                    );
                if let Some(filter) = parsed_filter {
                    return Ok(TriggerSpec::Either(
                        Box::new(TriggerSpec::ThisLeavesBattlefield),
                        Box::new(TriggerSpec::LeavesBattlefield(filter)),
                    ));
                }
            }
        }

        // "When the creature leaves the battlefield this turn" (Phantasmal
        // Mount): a bare definite noun names the object chosen earlier.
        if let [article, noun] = subject_tokens
            && article.is_word("the")
            && noun.as_word().is_some_and(|word| {
                matches!(
                    word,
                    "creature" | "permanent" | "artifact" | "enchantment" | "land"
                )
            })
            && let Ok(filter) = parse_object_filter_lexed(&subject_tokens[1..], false)
        {
            return Ok(TriggerSpec::LeavesBattlefield(filter.match_tagged(
                crate::tag::CompilerReferenceTag::It.bind(),
                TaggedOpbjectRelation::IsTaggedObject,
            )));
        }
        let mut filtered_subject_tokens = subject_tokens;
        let mut other = false;
        if token_trigger_pattern_accepts(filtered_subject_tokens, &OTHER_OR_ANOTHER_PREFIX_PATTERN)
        {
            other = true;
            filtered_subject_tokens = &filtered_subject_tokens[1..];
        }
        // `the chosen <object>` is a durable cross-ability reference. The
        // ordinary object-filter parser accepts the same words as a broad
        // descriptive filter, but that erases the canonical chosen-object
        // tag before lowering can prove that the earlier choice must persist.
        // Route only the grammar-confirmed chosen-object surface through the
        // typed trigger-subject parser before the broad leaves filter.
        if crate::grammar::targets::parse_chosen_object_target(filtered_subject_tokens).is_some()
            && let Some(mut filter) = parse_trigger_subject_filter_lexed(filtered_subject_tokens)?
        {
            if other {
                filter.other = true;
            }
            return Ok(TriggerSpec::LeavesBattlefield(filter));
        }
        let parsed_filter =
            parse_subtype_list_enters_trigger_filter_lexed(filtered_subject_tokens, other).or_else(
                || {
                    crate::grammar::primitives::probe_shape(parse_object_filter_lexed(
                        filtered_subject_tokens,
                        other,
                    ))
                },
            );
        if let Some(mut filter) = parsed_filter {
            if has_leading_one_or_more(subject_tokens) {
                filter.set_union_one_or_more(true);
            }
            return Ok(TriggerSpec::LeavesBattlefield(filter));
        }
    }

    if let Some(dies_word_idx) = trigger_atom_word(&words, TriggerClauseAtom::Die) {
        let dies_token_idx =
            trigger_word_token_start(tokens, dies_word_idx).unwrap_or(tokens.len());
        let subject_tokens = &tokens[..dies_token_idx];
        let subject_word_view = ActivationRestrictionCompatWords::new(subject_tokens);
        let subject_words = subject_word_view.to_word_refs();
        if is_source_reference_words(&subject_words)
            && trigger_pattern_accepts(
                &words[dies_word_idx + 1..],
                OR_IS_PUT_INTO_EXILE_FROM_BATTLEFIELD_TAIL_PATTERN,
            )
        {
            return Ok(source_reference_surface_for_trigger_subject(subject_tokens)
                .map(TriggerSpec::ThisDiesOrIsExiledWithSurface)
                .unwrap_or(TriggerSpec::ThisDiesOrIsExiled));
        }
    }

    if let Some(enters_word_idx) = trigger_atom_word(&words, TriggerClauseAtom::Enter) {
        // Every reading below is the entering event this verb names.
        crate::word_claims::claim_word(words[enters_word_idx]);
        // "Whenever a nontoken creature you control enters during combat"
        // (The Blue Spirit): the entering event is restricted to the combat
        // phase (CR 506), like "dies during combat".
        if enters_word_idx > 0
            && enters_word_idx + 3 == words.len()
            && crate::word_primitives::parse_sequence_suffix(&words, &["during", "combat"])
        {
            let enters_token_idx =
                trigger_word_token_start(tokens, enters_word_idx).unwrap_or(tokens.len());
            let mut subject_tokens = &tokens[..enters_token_idx];
            let one_or_more = has_leading_one_or_more(subject_tokens);
            subject_tokens = strip_leading_one_or_more_lexed(subject_tokens);
            let subject_words =
                ActivationRestrictionCompatWords::new(subject_tokens).to_word_refs();
            let mut trigger = crate::triggers::ZoneChangeTrigger::new()
                .to(Zone::Battlefield)
                .during_combat();
            if is_source_reference_words(&subject_words) {
                trigger = trigger.this();
            } else {
                let filter = parse_object_filter_lexed(subject_tokens, false).map_err(|_| {
                    CardTextError::ParseError(format!(
                        "unsupported enters-during-combat trigger subject filter (clause: '{}')",
                        words.join(" ")
                    ))
                })?;
                trigger = trigger.filter(filter);
            }
            if one_or_more {
                trigger = trigger.count(crate::triggers::CountMode::OneOrMore);
            }
            return Ok(TriggerSpec::ZoneChange(trigger));
        }
        // "When this creature enters during the declare attackers step"
        // (Portal Mage, Misleading Signpost): the entering event itself is
        // restricted to that step (CR 508).
        if enters_word_idx > 0
            && enters_word_idx + 6 == words.len()
            && crate::word_primitives::parse_sequence_suffix(
                &words,
                &["during", "the", "declare", "attackers", "step"],
            )
        {
            let enters_token_idx =
                trigger_word_token_start(tokens, enters_word_idx).unwrap_or(tokens.len());
            let subject_tokens = &tokens[..enters_token_idx];
            if let Some(surface) = source_reference_surface_for_trigger_subject(
                strip_leading_trigger_intro(subject_tokens),
            ) {
                let trigger = crate::triggers::ZoneChangeTrigger::new()
                    .to(Zone::Battlefield)
                    .this()
                    .this_surface(surface)
                    .this_subject_number(enter_trigger_subject_number(words[enters_word_idx]))
                    .during_declare_attackers_step();
                return Ok(TriggerSpec::ZoneChange(trigger));
            }
        }
        let enters_during_turn = trigger_pattern_accepts(&words, DURING_YOUR_TURN_TRIGGER_SUFFIX)
            .then_some(PlayerFilter::You);
        let subject_number = enter_trigger_subject_number(words[enters_word_idx]);
        let enters_token_idx =
            trigger_word_token_start(tokens, enters_word_idx).unwrap_or(tokens.len());
        let origin_condition = parse_moved_or_cast_origin_condition(&words[enters_word_idx + 1..]);
        // The intervening origin clause ("if it entered from ... or was cast /
        // you cast it from ...") is a full-slice parse of the words after the
        // enters verb; claimed at each return that keeps the condition.
        let origin_words: &[&str] = if origin_condition.is_some() { &words[enters_word_idx + 1..] } else { &[] };
        if trigger_pattern_accepts(&words, ENTERS_OR_LEAVES_BATTLEFIELD_SUFFIX_PATTERN) {
            let subject_tokens = &tokens[..enters_token_idx];
            if let Some(surface) = source_reference_surface_for_trigger_subject(
                strip_leading_trigger_intro(subject_tokens),
            ) {
                return Ok(TriggerSpec::Either(
                    Box::new(this_enters_battlefield_trigger_spec(
                        Some(surface.clone()),
                        subject_number,
                        None,
                    )),
                    Box::new(this_leaves_battlefield_trigger_spec(Some(surface))),
                ));
            }
            if token_trigger_pattern_accepts(subject_tokens, &THIS_DESTINATION_TRIGGER_NAME_PATTERN)
            {
                return Ok(TriggerSpec::Either(
                    Box::new(TriggerSpec::ThisEntersBattlefield {
                        origin_condition: None,
                    }),
                    Box::new(TriggerSpec::ThisLeavesBattlefield),
                ));
            }
        }

        let parsed_enters_origin =
            trigger_grammar::parse_enters_origin_clause_words(&words[enters_word_idx + 1..]);
        // "enters from anywhere other than your hand" (The Lost and the
        // Damned): an excluded origin, kept apart from the positive origins.
        let excluded_enters_origin = parsed_enters_origin
            .as_ref()
            .filter(|origin| origin.excluded)
            .map(|origin| origin.zone);
        let enters_origin = parsed_enters_origin
            .filter(|origin| !origin.excluded)
            .map(|origin| (origin.zone, origin.owner));
        // "When this creature enters from anywhere other than a graveyard or
        // exile" ("Name Sticker" Goblin): the source enters from any origin
        // outside the excluded list (CR 603.6a).
        if let Some(excluded_zones) = trigger_grammar::parse_enters_origin_exclusion_list_words(
            &words[enters_word_idx + 1..],
        ) {
            let surface = if enters_word_idx == 0 {
                None
            } else {
                source_reference_surface_for_trigger_subject(strip_leading_trigger_intro(
                    &tokens[..enters_token_idx],
                ))
            };
            if enters_word_idx == 0 || surface.is_some() {
                crate::word_claims::claim_words(&words[enters_word_idx + 1..]);
                let origins = [
                    Zone::Library,
                    Zone::Hand,
                    Zone::Stack,
                    Zone::Graveyard,
                    Zone::Exile,
                    Zone::Command,
                    Zone::Ante,
                    Zone::OutsideGame,
                ]
                .into_iter()
                .filter(|zone| !excluded_zones.contains(zone))
                .collect::<Vec<_>>();
                let mut trigger = crate::triggers::ZoneChangeTrigger::new()
                    .from_any_of(origins)
                    .to(Zone::Battlefield)
                    .this()
                    .this_subject_number(subject_number);
                if let Some(surface) = surface {
                    trigger = trigger.this_surface(surface);
                }
                return Ok(TriggerSpec::ZoneChange(trigger));
            }
        }
        if enters_word_idx == 0 {
            crate::word_claims::claim_words(origin_words);
            return Ok(if let Some((from, owner)) = enters_origin.clone() {
                TriggerSpec::ThisEntersBattlefieldFromZone {
                    subject_filter: ObjectFilter::default(),
                    from,
                    owner,
                }
            } else {
                TriggerSpec::ThisEntersBattlefield { origin_condition }
            });
        }

        let subject_tokens = &tokens[..enters_token_idx];
        if trigger_pattern_accepts(
            &words[enters_word_idx + 1..],
            OR_IS_PUT_INTO_GRAVEYARD_FROM_BATTLEFIELD_TAIL_PATTERN,
        ) {
            let subject_word_view = ActivationRestrictionCompatWords::new(subject_tokens);
            let subject_words = subject_word_view.to_word_refs();
            if is_source_reference_words(&subject_words) {
                return Ok(TriggerSpec::Either(
                    Box::new(this_enters_battlefield_trigger_spec(
                        source_reference_surface_for_trigger_subject(subject_tokens),
                        subject_number,
                        None,
                    )),
                    Box::new(TriggerSpec::PutIntoGraveyardFromZone {
                        filter: ObjectFilter::source(),
                        from: Zone::Battlefield,
                        one_or_more: false,
                        cause_filter: None,
                    }),
                ));
            }
        }
        if trigger_pattern_accepts(
            &words[enters_word_idx + 1..],
            OR_TRANSFORMS_INTO_TAIL_PREFIX_PATTERN,
        ) {
            let destination_name =
                transform_destination_name_after_into(&word_view, enters_word_idx + 2, tokens);
            let subject_word_view = ActivationRestrictionCompatWords::new(subject_tokens);
            let subject_words = subject_word_view.to_word_refs();
            if is_source_reference_words(&subject_words) {
                return Ok(TriggerSpec::Either(
                    Box::new(this_enters_battlefield_trigger_spec(
                        source_reference_surface_for_trigger_subject(subject_tokens),
                        subject_number,
                        None,
                    )),
                    Box::new(this_transforms_trigger_spec(
                        source_reference_surface_for_trigger_subject(subject_tokens),
                        destination_name,
                    )),
                ));
            }
        }
        let subject_word_view = ActivationRestrictionCompatWords::new(subject_tokens);
        let subject_words = subject_word_view.to_word_refs();
        if let Some(shape) =
            crate::grammar::trigger_subjects::parse_source_or_another_shape(&subject_words)
            && shape.one_or_more
            && (shape.connector_words == 2
                || subject_words.get(shape.connector_word) == Some(&"and/or"))
            && let Some((source_filter, mut other_filter)) =
                parse_source_or_another_trigger_subject_filters(subject_tokens)
        {
            // "<source> and/or one or more other <filter>": the connective,
            // the batched quantifier and the other-than-source marker.
            if let Some(start) = trigger_word_token_start(subject_tokens, shape.connector_word) {
                let end = trigger_word_token_start(subject_tokens, shape.other_word + 1)
                    .unwrap_or(subject_tokens.len());
                crate::word_claims::claim_tokens(&subject_tokens[start..end]);
            }
            other_filter.set_union_connective(crate::filter::ObjectFilterUnionConnective::AndOr);
            // The "and/or" connective and "other" read into the source-or-
            // other union.
            crate::word_claims::claim_words(
                &subject_words[shape.connector_word..shape.connector_word + shape.connector_words],
            );
            crate::word_claims::claim_word(subject_words[shape.other_word]);
            let cause_filter = if contains_window(&words, &["without", "being", "played"]) {
                Some(crate::events::cause::CauseFilter::not_type(
                    crate::events::cause::CauseType::SpecialAction,
                ))
            } else {
                None
            };
            if let Some((from, owner)) = enters_origin.clone() {
                return Ok(TriggerSpec::Either(
                    Box::new(TriggerSpec::ThisEntersBattlefieldFromZone {
                        subject_filter: ObjectFilter::default(),
                        from,
                        owner: owner.clone(),
                    }),
                    Box::new(TriggerSpec::EntersBattlefieldFromZone {
                        filter: other_filter,
                        from,
                        owner,
                        one_or_more: true,
                        cause_filter,
                        excluded: false,
                    }),
                ));
            }
            crate::word_claims::claim_words(origin_words);
            return Ok(TriggerSpec::Either(
                Box::new(this_enters_battlefield_trigger_spec(
                    source_filter.source_surface.clone(),
                    ironsmith_core::trigger_model::TriggerSubjectNumber::Singular,
                    origin_condition.clone(),
                )),
                Box::new(TriggerSpec::EntersBattlefieldOneOrMore {
                    filter: other_filter,
                    cause_filter,
                    origin_condition,
                }),
            ));
        }
        if let Some(or_idx) = trigger_atom_token(subject_tokens, TriggerClauseAtom::Or) {
            let or_is_one_or_more_quantifier = or_idx == 1
                && subject_tokens
                    .first()
                    .is_some_and(|token| trigger_token_is_atom(token, TriggerClauseAtom::One))
                && subject_tokens
                    .get(or_idx + 1)
                    .is_some_and(|token| trigger_token_is_atom(token, TriggerClauseAtom::More));
            if or_is_one_or_more_quantifier {
                // "one or more" is a quantifier for a single ETB trigger, not
                // a source-or-other-subject disjunction like "this creature or a token".
            } else {
                let left_tokens = &subject_tokens[..or_idx];
                let mut right_tokens = &subject_tokens[or_idx + 1..];
                let left_word_view = ActivationRestrictionCompatWords::new(left_tokens);
                let left_words = non_article_word_refs(&left_word_view.to_word_refs());
                if is_source_reference_words(&left_words) && !right_tokens.is_empty() {
                    let mut other = false;
                    if token_trigger_pattern_accepts(right_tokens, &OTHER_OR_ANOTHER_PREFIX_PATTERN)
                    {
                        other = true;
                        right_tokens = &right_tokens[1..];
                    }
                    let parsed_filter =
                        parse_subtype_list_enters_trigger_filter_lexed(right_tokens, other)
                            .or_else(|| {
                                crate::grammar::primitives::probe_shape(parse_object_filter_lexed(
                                    right_tokens,
                                    other,
                                ))
                            });
                    if let Some(mut filter) = parsed_filter {
                        if trigger_pattern_accepts(&words, UNDER_YOUR_CONTROL_PATTERN) {
                            filter.controller = Some(PlayerFilter::You);
                            filter.set_enters_under_controller_surface(true);
                        } else if trigger_pattern_accepts(&words, UNDER_OPPONENT_CONTROL_PATTERN) {
                            filter.controller = Some(PlayerFilter::Opponent);
                            filter.set_enters_under_controller_surface(true);
                        }
                        let cause_filter =
                            if contains_window(&words, &["without", "being", "played"]) {
                                Some(crate::events::cause::CauseFilter::not_type(
                                    crate::events::cause::CauseType::SpecialAction,
                                ))
                            } else {
                                None
                            };
                        // CR 603.6a: "this or another permanent enters from a
                        // graveyard" (River Kelpie, Flayer of the Hatebound)
                        // restricts both halves to entries from that zone.
                        if let Some((from, owner)) = enters_origin.clone() {
                            return Ok(TriggerSpec::Either(
                                Box::new(TriggerSpec::ThisEntersBattlefieldFromZone {
                                    subject_filter: ObjectFilter::default(),
                                    from,
                                    owner: owner.clone(),
                                }),
                                Box::new(TriggerSpec::EntersBattlefieldFromZone {
                                    filter,
                                    from,
                                    owner,
                                    one_or_more: false,
                                    cause_filter,
                                    excluded: false,
                                }),
                            ));
                        }
                        let right_trigger =
                            if trigger_pattern_accepts(&words, UNTAPPED_WORD_PATTERN) {
                                TriggerSpec::EntersBattlefieldUntapped {
                                    filter,
                                    cause_filter,
                                }
                            } else if trigger_pattern_accepts(&words, TAPPED_WORD_PATTERN) {
                                TriggerSpec::EntersBattlefieldTapped {
                                    filter,
                                    cause_filter,
                                }
                            } else {
                                TriggerSpec::EntersBattlefield {
                                    filter,
                                    cause_filter,
                                    origin_condition: origin_condition.clone(),
                                    during_turn: enters_during_turn.clone(),
                                }
                            };
                        crate::word_claims::claim_words(origin_words);
                        return Ok(TriggerSpec::Either(
                            Box::new(this_enters_battlefield_trigger_spec(
                                source_reference_surface_for_trigger_subject(left_tokens),
                                subject_number,
                                origin_condition,
                            )),
                            Box::new(right_trigger),
                        ));
                    }
                }
            }
        }
        // CR 603.2, 603.6a: "When this land enters untapped" / "enters
        // tapped" is part of the trigger event, so the source-bound trigger
        // keeps the entering permanent's tapped status.
        let source_subject =
            token_trigger_pattern_accepts(subject_tokens, &THIS_DESTINATION_TRIGGER_NAME_PATTERN)
                || source_reference_surface_for_trigger_subject(subject_tokens).is_some();
        if source_subject && enters_origin.is_none() {
            let entered_untapped = trigger_pattern_accepts(&words, UNTAPPED_WORD_PATTERN);
            if entered_untapped || trigger_pattern_accepts(&words, TAPPED_WORD_PATTERN) {
                let subject_word_view = ActivationRestrictionCompatWords::new(subject_tokens);
                let subject_words = subject_word_view.to_word_refs();
                let mut filter =
                    trigger_grammar::parse_source_trigger_subject_words(&subject_words).filter;
                filter.source = true;
                // The source subject and its entering tapped status.
                crate::word_claims::claim_tokens(subject_tokens);
                let _ = crate::word_primitives::parse_sequence_start(
                    &words[enters_word_idx + 1..],
                    &[if entered_untapped { "untapped" } else { "tapped" }],
                );
                return Ok(if entered_untapped {
                    TriggerSpec::EntersBattlefieldUntapped {
                        filter,
                        cause_filter: None,
                    }
                } else {
                    TriggerSpec::EntersBattlefieldTapped {
                        filter,
                        cause_filter: None,
                    }
                });
            }
        }
        if token_trigger_pattern_accepts(subject_tokens, &THIS_DESTINATION_TRIGGER_NAME_PATTERN) {
            let subject_word_view = ActivationRestrictionCompatWords::new(subject_tokens);
            let subject_words = subject_word_view.to_word_refs();
            crate::word_claims::claim_words(origin_words);
            return Ok(if let Some((from, owner)) = enters_origin.clone() {
                TriggerSpec::ThisEntersBattlefieldFromZone {
                    subject_filter: trigger_grammar::parse_source_trigger_subject_words(
                        &subject_words,
                    )
                    .filter,
                    from,
                    owner,
                }
            } else {
                TriggerSpec::ThisEntersBattlefield {
                    origin_condition: origin_condition.clone(),
                }
            });
        }
        if let Some(surface) = source_reference_surface_for_trigger_subject(subject_tokens) {
            crate::word_claims::claim_words(origin_words);
            return Ok(if let Some((from, owner)) = enters_origin.clone() {
                TriggerSpec::ThisEntersBattlefieldFromZone {
                    subject_filter: ObjectFilter::default(),
                    from,
                    owner,
                }
            } else {
                TriggerSpec::ThisEntersBattlefieldWithSurface {
                    surface,
                    subject_number,
                    origin_condition: origin_condition.clone(),
                }
            });
        }

        let mut filtered_subject_tokens = subject_tokens;
        let mut other = false;
        if token_trigger_pattern_accepts(filtered_subject_tokens, &OTHER_OR_ANOTHER_PREFIX_PATTERN)
        {
            other = true;
            filtered_subject_tokens = &filtered_subject_tokens[1..];
        }
        let one_or_more = ActivationRestrictionCompatWords::new(filtered_subject_tokens)
            .to_word_refs()
            .get(..3)
            .is_some_and(|words| trigger_pattern_accepts(words, ONE_OR_MORE_QUANTIFIER_PATTERN));
        filtered_subject_tokens = strip_leading_one_or_more_lexed(filtered_subject_tokens);
        if token_trigger_pattern_accepts(filtered_subject_tokens, &OTHER_OR_ANOTHER_PREFIX_PATTERN)
        {
            other = true;
            filtered_subject_tokens = &filtered_subject_tokens[1..];
        }
        let parsed_filter =
            parse_subtype_list_enters_trigger_filter_lexed(filtered_subject_tokens, other).or_else(
                || {
                    crate::grammar::primitives::probe_shape(parse_object_filter_lexed(
                        filtered_subject_tokens,
                        other,
                    ))
                },
            );
        if let Some(mut filter) = parsed_filter {
            preserve_trigger_filter_union_surface(&mut filter, filtered_subject_tokens);
            // CR 506.3a/508.4: "enters attacking" is part of the entry event;
            // the entering object must be an attacking creature as it enters.
            if words.get(enters_word_idx + 1) == Some(&"attacking") {
                filter.attacking = true;
                crate::word_claims::claim_word(words[enters_word_idx + 1]);
            }
            // "without being played": the entry's cause excludes the land-play
            // special action.
            if let Some(without) = words
                .windows(3)
                .position(|window| window == ["without", "being", "played"])
            {
                crate::word_claims::claim_words(&words[without..without + 3]);
            }
            let cause_filter = if contains_window(&words, &["without", "being", "played"]) {
                Some(crate::events::cause::CauseFilter::not_type(
                    crate::events::cause::CauseType::SpecialAction,
                ))
            } else {
                None
            };
            if trigger_pattern_accepts(&words, UNDER_YOUR_CONTROL_PATTERN) {
                filter.controller = Some(PlayerFilter::You);
                filter.set_enters_under_controller_surface(true);
                let _ = crate::word_primitives::parse_sequence_start(
                    &words[enters_word_idx + 1..],
                    &["under", "your", "control"],
                );
            } else if trigger_pattern_accepts(&words, UNDER_OPPONENT_CONTROL_PATTERN) {
                filter.controller = Some(PlayerFilter::Opponent);
                filter.set_enters_under_controller_surface(true);
                for phrase in [
                    &["under", "an", "opponents", "control"][..],
                    &["under", "an", "opponent's", "control"],
                    &["under", "your", "opponents", "control"],
                    &["under", "your", "opponents'", "control"],
                ] {
                    let _ = crate::word_primitives::parse_sequence_start(
                        &words[enters_word_idx + 1..],
                        phrase,
                    );
                }
            }
            if trigger_pattern_accepts(&words, UNTAPPED_WORD_PATTERN) {
                let _ = crate::word_primitives::parse_sequence_start(
                    &words[enters_word_idx + 1..],
                    &["untapped"],
                );
                return Ok(TriggerSpec::EntersBattlefieldUntapped {
                    filter,
                    cause_filter,
                });
            }
            if trigger_pattern_accepts(&words, TAPPED_WORD_PATTERN) {
                let _ = crate::word_primitives::parse_sequence_start(
                    &words[enters_word_idx + 1..],
                    &["tapped"],
                );
                return Ok(TriggerSpec::EntersBattlefieldTapped {
                    filter,
                    cause_filter,
                });
            }
            crate::word_claims::claim_words(origin_words);
            return Ok(if let Some((from, owner)) = enters_origin {
                TriggerSpec::EntersBattlefieldFromZone {
                    filter,
                    from,
                    owner,
                    one_or_more,
                    cause_filter,
                    excluded: false,
                }
            } else if let Some(from) = excluded_enters_origin {
                TriggerSpec::EntersBattlefieldFromZone {
                    filter,
                    from,
                    owner: None,
                    one_or_more,
                    cause_filter,
                    excluded: true,
                }
            } else if one_or_more {
                TriggerSpec::EntersBattlefieldOneOrMore {
                    filter,
                    cause_filter,
                    origin_condition,
                }
            } else {
                TriggerSpec::EntersBattlefield {
                    filter,
                    cause_filter,
                    origin_condition,
                    during_turn: enters_during_turn,
                }
            });
        }
    }

    if let Some(transforms_word_idx) = trigger_atom_word(&words, TriggerClauseAtom::Transform) {
        let transforms_token_idx =
            trigger_word_token_start(tokens, transforms_word_idx).unwrap_or(tokens.len());
        let subject_tokens = &tokens[..transforms_token_idx];
        let subject_word_view = ActivationRestrictionCompatWords::new(subject_tokens);
        let subject_words = subject_word_view.to_word_refs();
        if is_source_reference_words(&subject_words)
            && words
                .get(transforms_word_idx + 1)
                .is_some_and(|word| trigger_word_accepts_pattern(word, INTO_WORD_PATTERN))
        {
            let destination_name =
                transform_destination_name_after_into(&word_view, transforms_word_idx, tokens);
            // "transforms into <face>": the event verb this trigger names.
            crate::word_claims::claim_tokens(
                tokens.get(transforms_token_idx..=transforms_token_idx).unwrap_or_default(),
            );
            return Ok(this_transforms_trigger_spec(
                source_reference_surface_for_trigger_subject(subject_tokens),
                destination_name,
            ));
        }
        // "When this creature transforms": the source's own transform event
        // (CR 701.28), with no named destination face.
        if is_source_reference_words(&subject_words) && transforms_word_idx + 1 == words.len() {
            crate::word_claims::claim_tokens(tokens.get(transforms_token_idx..).unwrap_or_default());
            return Ok(this_transforms_trigger_spec(
                source_reference_surface_for_trigger_subject(subject_tokens),
                None,
            ));
        }
    }

    let (zone_change_words, during_turn) =
        if trigger_pattern_accepts(&words, DURING_YOUR_TURN_TRIGGER_SUFFIX) {
            (
                &words[..words.len().saturating_sub(3)],
                Some(PlayerFilter::You),
            )
        } else {
            (words.as_slice(), None)
        };

    if trigger_pattern_accepts(
        zone_change_words,
        SPELL_OR_ABILITY_YOU_CONTROL_EXILES_PERMANENTS_FROM_BATTLEFIELD_PATTERN,
    ) {
        return Ok(TriggerSpec::PutIntoExileFromZones {
            filter: ObjectFilter::permanent_card(),
            from: vec![Zone::Battlefield],
            one_or_more: true,
            during_turn,
            cause_filter: Some(
                crate::events::cause::CauseFilter::effect_like()
                    .with_controller(crate::events::cause::ControllerFilter::ContextController),
            ),
        });
    }

    // "Whenever a spell or ability you control causes one or more cards to be
    // exiled from an opponent's library" (The Madcap Jester): a zone change
    // from a library into exile whose cause is a spell or ability (an
    // effect-like cause) controlled by this ability's controller. The cards
    // are owned by the opponent whose library they left.
    if let Some(rest) = zone_change_words.strip_prefix(&[
        "a", "spell", "or", "ability", "you", "control", "causes",
    ]) {
        let (one_or_more, rest) = match rest {
            ["one", "or", "more", "cards", rest @ ..] => (true, rest),
            ["a", "card", rest @ ..] => (false, rest),
            _ => (false, &[][..]),
        };
        let owner = match rest {
            ["to", "be", "exiled", "from", "an", "opponent's" | "opponents", "library"] => {
                Some(PlayerFilter::Opponent)
            }
            ["to", "be", "exiled", "from", "your", "library"] => Some(PlayerFilter::You),
            ["to", "be", "exiled", "from", "a", "player's" | "players", "library"] => {
                Some(PlayerFilter::Any)
            }
            _ => None,
        };
        if let Some(owner) = owner {
            crate::word_claims::claim_words(zone_change_words);
            let mut filter = ObjectFilter::default();
            filter.owner = Some(owner);
            return Ok(TriggerSpec::PutIntoExileFromZones {
                filter,
                from: vec![Zone::Library],
                one_or_more,
                during_turn,
                cause_filter: Some(
                    crate::events::cause::CauseFilter::effect_like()
                        .with_controller(crate::events::cause::ControllerFilter::ContextController),
                ),
            });
        }
    }

    for tail in [
        ["leave", "your", "graveyard"].as_slice(),
        ["leaves", "your", "graveyard"].as_slice(),
    ] {
        if trigger_pattern_accepts(zone_change_words, ClauseShape::new().suffix(tail)) {
            let subject_word_len = zone_change_words.len().saturating_sub(tail.len());
            let mut subject_tokens = trigger_word_token_start(tokens, subject_word_len)
                .map(|idx| &tokens[..idx])
                .unwrap_or_default();
            let one_or_more = has_leading_one_or_more(subject_tokens);
            subject_tokens = strip_leading_one_or_more_lexed(subject_tokens);
            let subject_view = ActivationRestrictionCompatWords::new(subject_tokens);
            let subject_words = subject_view.to_word_refs();
            let mut filter = if subject_is_card_or_cards(&subject_words) {
                ObjectFilter::default()
            } else {
                parse_object_filter_lexed(subject_tokens, false).map_err(|_| {
                    CardTextError::ParseError(format!(
                        "unsupported filter in leave-your-graveyard trigger clause (clause: '{}')",
                        words.join(" ")
                    ))
                })?
            };
            filter.zone = None;
            filter.controller = None;
            filter.owner = None;
            if subject_mentions_card(&subject_words) {
                filter.nontoken = true;
                filter.set_explicit_card_noun(true);
            }
            return Ok(TriggerSpec::CardsLeaveYourGraveyard {
                filter,
                one_or_more,
                during_your_turn: during_turn == Some(PlayerFilter::You),
            });
        }
    }

    if let Some(suffix_word_len) = trigger_suffix_word_len(
        zone_change_words,
        PUT_INTO_GRAVEYARD_OR_EXILE_FROM_BATTLEFIELD_SUFFIXES,
    ) {
        let subject_tokens =
            trigger_subject_tokens_before_suffix(tokens, zone_change_words.len(), suffix_word_len);
        let subject_view = ActivationRestrictionCompatWords::new(subject_tokens);
        let subject_words = subject_view.to_word_refs();
        let one_or_more = subject_starts_one_or_more(&subject_words);
        // "this creature or another nontoken artifact you control is put into
        // a graveyard from the battlefield or is put into exile from the
        // battlefield": keep the source and the other objects as distinct
        // matcher branches; one folded filter would require both at once.
        if let Some((mut source_filter, mut other_filter)) =
            parse_source_or_another_trigger_subject_filters(subject_tokens)
        {
            for filter in [&mut source_filter, &mut other_filter] {
                filter.zone = None;
                filter.owner = None;
            }
            let branch = |filter: ObjectFilter| {
                TriggerSpec::Either(
                    Box::new(TriggerSpec::PutIntoGraveyardFromZone {
                        filter: filter.clone(),
                        from: Zone::Battlefield,
                        one_or_more,
                        cause_filter: None,
                    }),
                    Box::new(TriggerSpec::PutIntoExileFromZones {
                        filter,
                        from: vec![Zone::Battlefield],
                        one_or_more,
                        during_turn: during_turn.clone(),
                        cause_filter: None,
                    }),
                )
            };
            // "another" plus the graveyard-or-exile suffix, read as the two
            // event branches and the other filter's exclusion.
            let suffix_start = zone_change_words.len() - suffix_word_len;
            crate::word_claims::claim_words(&zone_change_words[suffix_start..]);
            if let Some(another) =
                subject_tokens.iter().position(|token| token.as_word() == Some("another"))
            {
                crate::word_claims::claim_tokens(&subject_tokens[another..=another]);
            }
            return Ok(TriggerSpec::Either(
                Box::new(branch(source_filter)),
                Box::new(branch(other_filter)),
            ));
        }
        let subject_tokens = strip_leading_one_or_more_lexed(subject_tokens);
        let stripped_subject_words =
            ActivationRestrictionCompatWords::new(subject_tokens).to_word_refs();
        let mut filter = if subject_is_card_or_cards(&stripped_subject_words) {
            ObjectFilter::default()
        } else {
            parse_object_filter_lexed(subject_tokens, false).map_err(|_| {
                CardTextError::ParseError(format!(
                    "unsupported filter in put-into-graveyard-or-exile-from-battlefield trigger clause (clause: '{}')",
                    words.join(" ")
                ))
            })?
        };
        filter.zone = None;
        filter.owner = None;
        if filter.controller.is_none()
            && (trigger_pattern_accepts(&subject_words, UNDER_YOUR_CONTROL_PATTERN)
                || contains_window(&subject_words, &["you", "control"]))
        {
            filter.controller = Some(PlayerFilter::You);
        }
        if subject_mentions_card(&subject_words) {
            filter.card_types.clear();
            filter.nontoken = true;
            filter.set_explicit_card_noun(true);
        }
        let suffix_start = zone_change_words.len() - suffix_word_len;
        crate::word_claims::claim_words(&zone_change_words[suffix_start..]);
        return Ok(TriggerSpec::Either(
            Box::new(TriggerSpec::PutIntoGraveyardFromZone {
                filter: filter.clone(),
                from: Zone::Battlefield,
                one_or_more,
                cause_filter: None,
            }),
            Box::new(TriggerSpec::PutIntoExileFromZones {
                filter,
                from: vec![Zone::Battlefield],
                one_or_more,
                during_turn,
                cause_filter: None,
            }),
        ));
    }

    let owned_exile_origin = owned_exile_origin_words(zone_change_words);
    for (tail_len, from_zones, from_your_hand) in [
        (["is", "put", "into", "exile"].as_slice(), Vec::new()),
        (["are", "put", "into", "exile"].as_slice(), Vec::new()),
        (
            [
                "is",
                "put",
                "into",
                "exile",
                "from",
                "graveyards",
                "and",
                "or",
                "the",
                "battlefield",
            ]
            .as_slice(),
            vec![Zone::Graveyard, Zone::Battlefield],
        ),
        (
            [
                "are",
                "put",
                "into",
                "exile",
                "from",
                "graveyards",
                "and",
                "or",
                "the",
                "battlefield",
            ]
            .as_slice(),
            vec![Zone::Graveyard, Zone::Battlefield],
        ),
        (
            [
                "is",
                "put",
                "into",
                "exile",
                "from",
                "graveyards",
                "and/or",
                "the",
                "battlefield",
            ]
            .as_slice(),
            vec![Zone::Graveyard, Zone::Battlefield],
        ),
        (
            [
                "are",
                "put",
                "into",
                "exile",
                "from",
                "graveyards",
                "and/or",
                "the",
                "battlefield",
            ]
            .as_slice(),
            vec![Zone::Graveyard, Zone::Battlefield],
        ),
        (
            [
                "is",
                "put",
                "into",
                "exile",
                "from",
                "graveyard",
                "and",
                "or",
                "battlefield",
            ]
            .as_slice(),
            vec![Zone::Graveyard, Zone::Battlefield],
        ),
        (
            [
                "are",
                "put",
                "into",
                "exile",
                "from",
                "graveyard",
                "and",
                "or",
                "battlefield",
            ]
            .as_slice(),
            vec![Zone::Graveyard, Zone::Battlefield],
        ),
        (
            [
                "is",
                "put",
                "into",
                "exile",
                "from",
                "graveyard",
                "and/or",
                "battlefield",
            ]
            .as_slice(),
            vec![Zone::Graveyard, Zone::Battlefield],
        ),
        (
            [
                "are",
                "put",
                "into",
                "exile",
                "from",
                "graveyard",
                "and/or",
                "battlefield",
            ]
            .as_slice(),
            vec![Zone::Graveyard, Zone::Battlefield],
        ),
        (
            ["is", "put", "into", "exile", "from", "your", "hand"].as_slice(),
            vec![Zone::Hand],
        ),
        (
            ["are", "put", "into", "exile", "from", "your", "hand"].as_slice(),
            vec![Zone::Hand],
        ),
        (
            ["is", "put", "into", "exile", "from", "your", "graveyard"].as_slice(),
            vec![Zone::Graveyard],
        ),
        (
            ["are", "put", "into", "exile", "from", "your", "graveyard"].as_slice(),
            vec![Zone::Graveyard],
        ),
    ]
    .into_iter()
    .filter_map(|(tail, zones)| {
        trigger_pattern_accepts(zone_change_words, ClauseShape::new().suffix(tail)).then(|| {
            let owned = trigger_pattern_accepts(tail, FROM_YOUR_HAND_SUFFIX_PATTERN)
                || crate::word_primitives::parse_sequence_suffix(
                    tail,
                    &["from", "your", "graveyard"],
                );
            (tail.len(), zones, owned)
        })
    })
    .chain(
        owned_exile_origin
            .as_ref()
            .map(|(start, zones)| (zone_change_words.len() - start, zones.clone(), true)),
    ) {
        {
            let subject_word_len = zone_change_words.len().saturating_sub(tail_len);
            let subject_tokens = trigger_word_token_start(tokens, subject_word_len)
                .map(|idx| &tokens[..idx])
                .unwrap_or_default();
            let subject_view = ActivationRestrictionCompatWords::new(subject_tokens);
            let subject_words = subject_view.to_word_refs();
            let one_or_more = subject_starts_one_or_more(&subject_words);
            let subject_tokens = strip_leading_one_or_more_lexed(subject_tokens);
            let stripped_subject_words =
                ActivationRestrictionCompatWords::new(subject_tokens).to_word_refs();
            let mut filter = if subject_is_card_or_cards(&stripped_subject_words) {
                ObjectFilter::default()
            } else {
                parse_object_filter_lexed(subject_tokens, false).map_err(|_| {
                    CardTextError::ParseError(format!(
                        "unsupported filter in put-into-exile-from-zones trigger clause (clause: '{}')",
                        words.join(" ")
                    ))
                })?
            };
            filter.zone = None;
            filter.controller = None;
            filter.owner = if from_your_hand {
                Some(PlayerFilter::You)
            } else {
                None
            };
            if subject_mentions_card(&subject_words) {
                filter.card_types.clear();
                filter.nontoken = true;
                filter.set_explicit_card_noun(true);
            }
            // "is/are put into exile [from <origins>] [during your turn]":
            // the event verb, origin list and turn qualifier are read here.
            crate::word_claims::claim_words(&words[subject_word_len..]);
            return Ok(TriggerSpec::PutIntoExileFromZones {
                filter,
                from: from_zones,
                one_or_more,
                during_turn,
                cause_filter: None,
            });
        }
    }

    // Origin-qualified graveyard triggers are more specific than the broad
    // `put into your graveyard` family. Claim them first so the trailing
    // `from your library/battlefield` cannot be swallowed as part of the
    // object subject and downgraded to an any-origin trigger.
    if let Some(trigger) = parse_opponent_caused_put_into_your_graveyard_from_battlefield(tokens)? {
        return Ok(trigger);
    }
    if let Some(trigger) = parse_put_into_your_graveyard_from_exact_zone(
        tokens,
        &words,
        PUT_INTO_YOUR_GRAVEYARD_FROM_LIBRARY_SUFFIXES,
        Zone::Library,
    )? {
        return Ok(trigger);
    }
    if let Some(trigger) = parse_put_into_your_graveyard_from_exact_zone(
        tokens,
        &words,
        PUT_INTO_YOUR_GRAVEYARD_FROM_BATTLEFIELD_SUFFIXES,
        Zone::Battlefield,
    )? {
        return Ok(trigger);
    }
    if let Some(mut trigger) = parse_put_into_your_graveyard_from_exact_zone(
        tokens,
        &words,
        PUT_INTO_OPPONENT_GRAVEYARD_FROM_THEIR_LIBRARY_SUFFIXES,
        Zone::Library,
    )? {
        if let TriggerSpec::PutIntoGraveyardFromZone { filter, .. } = &mut trigger {
            filter.owner = Some(PlayerFilter::Opponent);
        }
        return Ok(trigger);
    }

    if let Some(suffix_word_len) = trigger_suffix_word_len(&words, PUT_INTO_YOUR_GRAVEYARD_SUFFIXES)
    {
        let mut subject_tokens =
            trigger_subject_tokens_before_suffix(tokens, words.len(), suffix_word_len);
        let one_or_more = has_leading_one_or_more(subject_tokens);
        subject_tokens = strip_leading_one_or_more_lexed(subject_tokens);
        let subject_view = ActivationRestrictionCompatWords::new(subject_tokens);
        let subject_words = subject_view.to_word_refs();
        let mut filter = parse_object_filter_lexed(subject_tokens, false).map_err(|_| {
            CardTextError::ParseError(format!(
                "unsupported card filter in put-into-your-graveyard trigger clause (clause: '{}')",
                words.join(" ")
            ))
        })?;
        filter.zone = None;
        filter.controller = None;
        if filter.owner.is_none() {
            filter.owner = Some(PlayerFilter::You);
        }
        if subject_mentions_permanent(&subject_words) {
            filter.card_types = ObjectFilter::permanent_card().card_types.clone();
        }
        if subject_mentions_card(&subject_words) {
            filter.nontoken = true;
            filter.set_explicit_card_noun(true);
        }
        return Ok(if one_or_more {
            TriggerSpec::PutIntoGraveyardOneOrMore(filter)
        } else {
            TriggerSpec::PutIntoGraveyard(filter)
        });
    }

    if let Some(suffix_word_len) = trigger_suffix_word_len(
        &words,
        PUT_INTO_A_GRAVEYARD_FROM_ANYWHERE_EXCEPT_BATTLEFIELD_SUFFIXES,
    ) {
        let subject_tokens =
            trigger_subject_tokens_before_suffix(tokens, words.len(), suffix_word_len);
        let subject_view = ActivationRestrictionCompatWords::new(subject_tokens);
        let subject_words = subject_view.to_word_refs();
        let one_or_more = subject_starts_one_or_more(&subject_words);
        let mut filter = parse_object_filter_lexed(subject_tokens, false).map_err(|_| {
            CardTextError::ParseError(format!(
                "unsupported filter in put-into-graveyard-from-outside-battlefield trigger clause (clause: '{}')",
                words.join(" ")
            ))
        })?;
        filter.zone = None;
        filter.controller = None;
        filter.owner = None;
        if subject_mentions_card(&subject_words) {
            filter.nontoken = true;
            filter.set_explicit_card_noun(true);
        }
        return Ok(TriggerSpec::PutIntoGraveyardFromAnyExcept {
            filter,
            excluded: Zone::Battlefield,
            one_or_more,
        });
    }

    if let Some(suffix_word_len) =
        trigger_suffix_word_len(&words, PUT_INTO_A_GRAVEYARD_FROM_ANYWHERE_SUFFIXES)
    {
        let subject_tokens =
            trigger_subject_tokens_before_suffix(tokens, words.len(), suffix_word_len);
        let subject_view = ActivationRestrictionCompatWords::new(subject_tokens);
        let subject_words = subject_view.to_word_refs();
        if is_source_reference_words(&subject_words) {
            return Ok(TriggerSpec::PutIntoGraveyard(ObjectFilter::source()));
        }
        // CR 108.2b: a token isn't a card, so a "card" subject excludes tokens.
        let card_noun = |mut filter: ObjectFilter| {
            if subject_mentions_card(&subject_words) {
                filter.nontoken = true;
                filter.set_explicit_card_noun(true);
            }
            filter
        };
        if subject_starts_one_or_more(&subject_words)
            && let Ok(filter) =
                parse_object_filter_lexed(strip_leading_one_or_more_lexed(subject_tokens), false)
        {
            return Ok(TriggerSpec::PutIntoGraveyardOneOrMore(card_noun(filter)));
        }
        if let Ok(filter) = parse_object_filter_lexed(subject_tokens, false) {
            return Ok(TriggerSpec::PutIntoGraveyard(card_noun(filter)));
        }
        return Err(CardTextError::ParseError(format!(
            "unsupported filter in put-into-graveyard-from-anywhere trigger clause (clause: '{}')",
            words.join(" ")
        )));
    }

    if let Some(suffix_word_len) =
        trigger_suffix_word_len(&words, PUT_INTO_OPPONENT_GRAVEYARD_FROM_ANYWHERE_SUFFIXES)
    {
        let subject_tokens =
            trigger_subject_tokens_before_suffix(tokens, words.len(), suffix_word_len);
        let subject_view = ActivationRestrictionCompatWords::new(subject_tokens);
        let subject_words = subject_view.to_word_refs();
        let one_or_more = subject_starts_one_or_more(&subject_words);
        if is_source_reference_words(&subject_words) {
            let mut filter = ObjectFilter::source();
            filter.owner = Some(PlayerFilter::Opponent);
            return Ok(if one_or_more {
                TriggerSpec::PutIntoGraveyardOneOrMore(filter)
            } else {
                TriggerSpec::PutIntoGraveyard(filter)
            });
        }
        let mut filter = parse_object_filter_lexed(subject_tokens, false).map_err(|_| {
                CardTextError::ParseError(format!(
                    "unsupported filter in put-into-opponents-graveyard-from-anywhere trigger clause (clause: '{}')",
                    words.join(" ")
                ))
            })?;
        filter.zone = None;
        filter.controller = None;
        filter.owner = Some(PlayerFilter::Opponent);
        if subject_mentions_card(&subject_words) {
            filter.nontoken = true;
            filter.set_explicit_card_noun(true);
        }
        return Ok(if one_or_more {
            TriggerSpec::PutIntoGraveyardOneOrMore(filter)
        } else {
            TriggerSpec::PutIntoGraveyard(filter)
        });
    }

    if let Some(suffix_word_len) =
        trigger_suffix_word_len(&words, ATTACHED_OBJECT_PUT_INTO_GRAVEYARD_SUFFIXES)
    {
        let subject_tokens =
            trigger_subject_tokens_before_suffix(tokens, words.len(), suffix_word_len);
        let subject_view = ActivationRestrictionCompatWords::new(subject_tokens);
        let subject_words = subject_view.to_word_refs();
        if trigger_pattern_accepts(&subject_words, ATTACHED_OBJECT_PREFIX_PATTERN) {
            let one_or_more = subject_starts_one_or_more(&subject_words);
            let mut filter = parse_object_filter_lexed(subject_tokens, false).map_err(|_| {
                CardTextError::ParseError(format!(
                    "unsupported filter in attached-object put-into-graveyard trigger clause (clause: '{}')",
                    words.join(" ")
                ))
            })?;
            filter.zone = None;
            filter.owner = None;
            return Ok(TriggerSpec::PutIntoGraveyardFromZone {
                filter,
                from: Zone::Battlefield,
                one_or_more,
                cause_filter: None,
            });
        }
    }

    if let Some(suffix_word_len) =
        trigger_suffix_word_len(&words, PUT_INTO_YOUR_GRAVEYARD_FROM_LIBRARY_SUFFIXES)
    {
        let subject_tokens =
            trigger_subject_tokens_before_suffix(tokens, words.len(), suffix_word_len);
        let subject_view = ActivationRestrictionCompatWords::new(subject_tokens);
        let subject_words = subject_view.to_word_refs();
        let one_or_more = subject_starts_one_or_more(&subject_words);
        let mut filter = parse_object_filter_lexed(subject_tokens, false).map_err(|_| {
                CardTextError::ParseError(format!(
                    "unsupported card filter in put-into-your-graveyard-from-library trigger clause (clause: '{}')",
                    words.join(" ")
                ))
            })?;
        filter.zone = None;
        filter.controller = None;
        if filter.owner.is_none() {
            filter.owner = Some(PlayerFilter::You);
        }
        if subject_mentions_card(&subject_words) {
            filter.nontoken = true;
            filter.set_explicit_card_noun(true);
        }
        return Ok(TriggerSpec::PutIntoGraveyardFromZone {
            filter,
            from: Zone::Library,
            one_or_more,
            cause_filter: None,
        });
    }

    if let Some(suffix_word_len) =
        trigger_suffix_word_len(&words, PUT_INTO_YOUR_GRAVEYARD_FROM_BATTLEFIELD_SUFFIXES)
    {
        let subject_tokens =
            trigger_subject_tokens_before_suffix(tokens, words.len(), suffix_word_len);
        let subject_view = ActivationRestrictionCompatWords::new(subject_tokens);
        let subject_words = subject_view.to_word_refs();
        let one_or_more = subject_starts_one_or_more(&subject_words);
        if is_source_reference_words(&subject_words) {
            let mut filter = source_reference_surface_for_trigger_subject(subject_tokens)
                .map(ObjectFilter::source_with_surface)
                .unwrap_or_else(ObjectFilter::source);
            filter.owner = Some(PlayerFilter::You);
            return Ok(TriggerSpec::PutIntoGraveyardFromZone {
                filter,
                from: Zone::Battlefield,
                one_or_more,
                cause_filter: None,
            });
        }
        let mut filter = parse_object_filter_lexed(subject_tokens, false).map_err(|_| {
                CardTextError::ParseError(format!(
                    "unsupported card filter in put-into-your-graveyard-from-battlefield trigger clause (clause: '{}')",
                    words.join(" ")
                ))
            })?;
        filter.zone = None;
        filter.controller = None;
        if filter.owner.is_none() {
            filter.owner = Some(PlayerFilter::You);
        }
        if subject_mentions_card(&subject_words) {
            filter.nontoken = true;
            filter.set_explicit_card_noun(true);
        }
        return Ok(TriggerSpec::PutIntoGraveyardFromZone {
            filter,
            from: Zone::Battlefield,
            one_or_more,
            cause_filter: None,
        });
    }

    if let Some(suffix_word_len) =
        trigger_suffix_word_len(&words, PUT_INTO_GRAVEYARD_FROM_BATTLEFIELD_SUFFIXES)
    {
        let subject_tokens =
            trigger_subject_tokens_before_suffix(tokens, words.len(), suffix_word_len);
        let subject_view = ActivationRestrictionCompatWords::new(subject_tokens);
        let subject_words = subject_view.to_word_refs();
        let one_or_more = subject_starts_one_or_more(&subject_words);
        if let Some((mut source_filter, mut other_filter)) =
            parse_source_or_another_trigger_subject_filters(subject_tokens)
        {
            source_filter.zone = None;
            source_filter.owner = None;
            other_filter.zone = None;
            other_filter.owner = None;
            return Ok(TriggerSpec::Either(
                Box::new(TriggerSpec::PutIntoGraveyardFromZone {
                    filter: source_filter,
                    from: Zone::Battlefield,
                    one_or_more,
                    cause_filter: None,
                }),
                Box::new(TriggerSpec::PutIntoGraveyardFromZone {
                    filter: other_filter,
                    from: Zone::Battlefield,
                    one_or_more,
                    cause_filter: None,
                }),
            ));
        }
        if is_source_reference_words(&subject_words) {
            return Ok(TriggerSpec::PutIntoGraveyardFromZone {
                filter: ObjectFilter::source(),
                from: Zone::Battlefield,
                one_or_more,
                cause_filter: None,
            });
        }
        let mut filter = parse_object_filter_lexed(subject_tokens, false).map_err(|_| {
                CardTextError::ParseError(format!(
                    "unsupported filter in put-into-a-graveyard-from-battlefield trigger clause (clause: '{}')",
                    words.join(" ")
                ))
            })?;
        filter.zone = None;
        // An authored ownership relation ("a permanent owned by another
        // player", Kothophed) is part of the subject, not an artifact of the
        // destination graveyard.
        if !subject_words
            .iter()
            .any(|word| matches!(*word, "owned" | "own" | "owns"))
        {
            filter.owner = None;
        }
        if subject_mentions_card(&subject_words) {
            filter.nontoken = true;
            filter.set_explicit_card_noun(true);
        }
        return Ok(TriggerSpec::PutIntoGraveyardFromZone {
            filter,
            from: Zone::Battlefield,
            one_or_more,
            cause_filter: None,
        });
    }

    if let Some(suffix_word_len) = trigger_suffix_word_len(
        &words,
        PUT_INTO_OPPONENT_GRAVEYARD_FROM_BATTLEFIELD_SUFFIXES,
    ) {
        let subject_tokens =
            trigger_subject_tokens_before_suffix(tokens, words.len(), suffix_word_len);
        let subject_view = ActivationRestrictionCompatWords::new(subject_tokens);
        let subject_words = subject_view.to_word_refs();
        let one_or_more = subject_starts_one_or_more(&subject_words);
        if is_source_reference_words(&subject_words) {
            let mut filter = ObjectFilter::source();
            filter.owner = Some(PlayerFilter::Opponent);
            return Ok(TriggerSpec::PutIntoGraveyardFromZone {
                filter,
                from: Zone::Battlefield,
                one_or_more,
                cause_filter: None,
            });
        }
        let mut filter = parse_object_filter_lexed(subject_tokens, false).map_err(|_| {
                CardTextError::ParseError(format!(
                    "unsupported filter in put-into-opponents-graveyard-from-battlefield trigger clause (clause: '{}')",
                    words.join(" ")
                ))
            })?;
        filter.zone = None;
        filter.controller = None;
        filter.owner = Some(PlayerFilter::Opponent);
        return Ok(TriggerSpec::PutIntoGraveyardFromZone {
            filter,
            from: Zone::Battlefield,
            one_or_more,
            cause_filter: None,
        });
    }

    if let Some(put_word_idx) = trigger_atom_word(&words, TriggerClauseAtom::Put)
        && let Some(source_controller) = parse_trigger_subject_player_filter(&words[..put_word_idx])
        && let Some(counter_word_idx) = trigger_atom_word(&words, TriggerClauseAtom::Counter)
        && counter_word_idx > put_word_idx
        && words
            .get(counter_word_idx + 1..counter_word_idx + 2)
            .is_some_and(|preposition| {
                trigger_pattern_accepts(preposition, COUNTER_RECIPIENT_PREPOSITION_PATTERN)
            })
    {
        let descriptor_word_start = put_word_idx + 1;
        let (descriptor_span, counter_descriptor_tokens) = trigger_counter_descriptor_span(
            tokens,
            descriptor_word_start,
            counter_word_idx,
            &words,
        )?;
        let descriptor_words =
            ActivationRestrictionCompatWords::new(descriptor_span).to_word_refs();
        let one_or_more = trigger_pattern_accepts(&descriptor_words, ONE_OR_MORE_PREFIX_PATTERN);
        let counter_type = trigger_counter_type_from_descriptor(counter_descriptor_tokens);

        let object_word_start = counter_word_idx + 2;
        let object_tokens = trigger_counter_recipient_tokens(tokens, object_word_start, &words)?;
        let (object_tokens, include_players) = split_counter_recipient_or_player(&object_tokens);
        let one_or_more_objects = subject_starts_one_or_more(
            &ActivationRestrictionCompatWords::new(object_tokens).to_word_refs(),
        );
        let filter = parse_object_filter_lexed(object_tokens, false).map_err(|_| {
            CardTextError::ParseError(format!(
                "unsupported counter recipient filter in trigger clause (clause: '{}')",
                words.join(" ")
            ))
        })?;
        // "<player> put(s) ... counters on/onto": the placing verb.
        crate::word_claims::claim_words(&words[put_word_idx..=put_word_idx]);
        // "put a <kind> counter": the singular article of the counted put.
        if matches!(descriptor_words.first().copied(), Some("a" | "an")) {
            crate::word_claims::claim_words(&descriptor_words[..1]);
        }
        // "a counter" / "one or more counters": the counted noun, of any kind
        // when no kind is named.
        crate::word_claims::claim_words(&words[counter_word_idx..=counter_word_idx]);

        return Ok(TriggerSpec::CounterPutOn {
            cause_designation: None,
            filter,
            activation_label: None,
            counter_type,
            source_controller: Some(source_controller),
            one_or_more,
            include_players,
            one_or_more_objects,
        });
    }

    if let Some(get_word_idx) = trigger_atom_word(&words, TriggerClauseAtom::Get)
        && let Some(player) = parse_trigger_subject_player_filter(&words[..get_word_idx])
        && words.get(get_word_idx + 1..).is_some_and(|tail| {
            trigger_pattern_accepts(tail, PLAYER_GETS_ONE_OR_MORE_ENERGY_TAIL_PATTERN)
        })
    {
        // "gets one or more {E}": the gain verb and its energy tail.
        crate::word_claims::claim_words(&words[get_word_idx..]);
        return Ok(TriggerSpec::PlayerGetsCounters {
            player,
            counter_type: Some(CounterType::Energy),
            one_or_more: true,
        });
    }

    if let Some(get_word_idx) = trigger_atom_word(&words, TriggerClauseAtom::Get)
        && let Some(player) = parse_trigger_subject_player_filter(&words[..get_word_idx])
        && let Some(counter_word_idx) = trigger_atom_word(&words, TriggerClauseAtom::Counter)
        && counter_word_idx > get_word_idx
    {
        let descriptor_word_start = get_word_idx + 1;
        let (descriptor_span, counter_descriptor_tokens) = trigger_counter_descriptor_span(
            tokens,
            descriptor_word_start,
            counter_word_idx,
            &words,
        )?;
        let descriptor_words =
            ActivationRestrictionCompatWords::new(descriptor_span).to_word_refs();
        let one_or_more = trigger_pattern_accepts(&descriptor_words, ONE_OR_MORE_PREFIX_PATTERN);
        let counter_type = parse_counter_type_from_tokens(counter_descriptor_tokens);
        crate::word_claims::claim_word(words[get_word_idx]);

        return Ok(TriggerSpec::PlayerGetsCounters {
            player,
            counter_type,
            one_or_more,
        });
    }

    if trigger_pattern_accepts(&words, PLAYERS_FINISH_VOTING_TRIGGER_PATTERN) {
        return Ok(TriggerSpec::KeywordAction {
            action: crate::events::KeywordActionKind::Vote,
            player: PlayerFilter::Any,
            source_filter: None,
            during_your_turn: false,
        });
    }

    if trigger_pattern_accepts(&words, YOU_CYCLE_THIS_CARD_TRIGGER_PATTERN) {
        return Ok(TriggerSpec::KeywordActionFromSource {
            action: crate::events::KeywordActionKind::Cycle,
            player: PlayerFilter::You,
        });
    }

    if trigger_pattern_accepts(&words, YOU_CYCLE_OR_DISCARD_TRIGGER_PATTERN) {
        let card_filter = trigger_pattern_accepts(&words[4..], CYCLE_ANOTHER_CARD_TAIL_PATTERN)
            .then(|| ObjectFilter::default().other());
        return Ok(TriggerSpec::Either(
            Box::new(TriggerSpec::KeywordAction {
                action: crate::events::KeywordActionKind::Cycle,
                player: PlayerFilter::You,
                source_filter: card_filter.clone(),
                during_your_turn: false,
            }),
            Box::new(TriggerSpec::PlayerDiscardsCard {
                player: PlayerFilter::You,
                filter: card_filter,
                cause_controller: None,
                effect_like_only: false,
                one_or_more: false,
            }),
        ));
    }

    let (crime_words, during_your_turn) =
        if trigger_pattern_accepts(&words, DURING_YOUR_TURN_TRIGGER_SUFFIX) {
            (&words[..words.len() - 3], true)
        } else {
            (words.as_slice(), false)
        };
    if trigger_pattern_accepts(crime_words, YOU_COMMIT_CRIME_TRIGGER_PATTERN) {
        return Ok(TriggerSpec::KeywordAction {
            action: crate::events::KeywordActionKind::CommitCrime,
            player: PlayerFilter::You,
            source_filter: None,
            during_your_turn,
        });
    }

    if trigger_pattern_accepts(crime_words, OPPONENT_COMMITS_CRIME_TRIGGER_PATTERN) {
        return Ok(TriggerSpec::KeywordAction {
            action: crate::events::KeywordActionKind::CommitCrime,
            player: PlayerFilter::Opponent,
            source_filter: None,
            during_your_turn,
        });
    }

    if trigger_pattern_accepts(crime_words, PLAYER_COMMITS_CRIME_TRIGGER_PATTERN) {
        return Ok(TriggerSpec::KeywordAction {
            action: crate::events::KeywordActionKind::CommitCrime,
            player: PlayerFilter::Any,
            source_filter: None,
            during_your_turn,
        });
    }

    if let Some(trigger) = trigger_grammar::parse_fully_unlock_room_trigger(tokens) {
        return Ok(TriggerSpec::KeywordAction {
            action: trigger.action,
            player: trigger.player,
            source_filter: Some(trigger.source_filter),
            during_your_turn: false,
        });
    }

    if trigger_pattern_accepts(&words, YOU_UNLOCK_THIS_DOOR_TRIGGER_PATTERN) {
        return Ok(TriggerSpec::KeywordActionFromSource {
            action: crate::events::KeywordActionKind::UnlockDoor,
            player: PlayerFilter::You,
        });
    }

    if trigger_pattern_accepts(&words, THIS_CARD_BECOMES_PLOTTED_TRIGGER_PATTERN) {
        return Ok(TriggerSpec::KeywordActionFromSource {
            action: crate::events::KeywordActionKind::Plot,
            player: PlayerFilter::You,
        });
    }

    if words.len() == 3
        && trigger_pattern_accepts(&words, YOU_EXPEND_TRIGGER_PREFIX)
        && let Some(amount) = parse_named_number(words[2])
    {
        return Ok(TriggerSpec::Expend {
            player: PlayerFilter::You,
            amount,
        });
    }

    if words.len() == 4
        && trigger_pattern_accepts(&words, OPPONENT_EXPENDS_WITH_ARTICLE_TRIGGER_PREFIX)
        && let Some(amount) = parse_named_number(words[3])
    {
        return Ok(TriggerSpec::Expend {
            player: PlayerFilter::Opponent,
            amount,
        });
    }

    if words.len() == 3
        && trigger_pattern_accepts(&words, OPPONENT_EXPENDS_TRIGGER_PREFIX)
        && let Some(amount) = parse_named_number(words[2])
    {
        return Ok(TriggerSpec::Expend {
            player: PlayerFilter::Opponent,
            amount,
        });
    }

    if trigger_pattern_accepts(&words, THE_RING_TEMPTS_YOU_TRIGGER_PATTERN) {
        return Ok(TriggerSpec::KeywordAction {
            action: crate::events::KeywordActionKind::RingTemptsYou,
            player: PlayerFilter::You,
            source_filter: None,
            during_your_turn: false,
        });
    }

    if trigger_pattern_accepts(&words, CHAOS_ENSUES_TRIGGER_PATTERN) {
        return Ok(TriggerSpec::KeywordAction {
            action: crate::events::KeywordActionKind::ChaosEnsues,
            player: PlayerFilter::Any,
            source_filter: None,
            during_your_turn: false,
        });
    }

    if trigger_pattern_accepts(&words, YOU_ENCOUNTER_PHENOMENON_TRIGGER_PATTERN) {
        return Ok(TriggerSpec::KeywordActionFromSource {
            action: crate::events::KeywordActionKind::EncounterPhenomenon,
            player: PlayerFilter::You,
        });
    }

    if trigger_pattern_accepts(&words, YOU_SET_THIS_SCHEME_IN_MOTION_TRIGGER_PATTERN) {
        return Ok(TriggerSpec::KeywordActionFromSource {
            action: crate::events::KeywordActionKind::SetSchemeInMotion,
            player: PlayerFilter::You,
        });
    }

    if let Some(cycle_word_idx) =
        trigger_keyword_action_word(&words, crate::events::KeywordActionKind::Cycle)
    {
        let subject_words = &words[..cycle_word_idx];
        if let Some(player) = parse_trigger_subject_player_filter(subject_words) {
            let tail_words = &words[cycle_word_idx + 1..];
            if trigger_pattern_accepts(tail_words, CYCLE_CARD_TAIL_PATTERN) {
                crate::word_claims::claim_words(&words[cycle_word_idx..=cycle_word_idx]);
                return Ok(TriggerSpec::KeywordAction {
                    action: crate::events::KeywordActionKind::Cycle,
                    player,
                    source_filter: None,
                    during_your_turn: false,
                });
            }
            if trigger_pattern_accepts(tail_words, CYCLE_ANOTHER_CARD_TAIL_PATTERN) {
                crate::word_claims::claim_words(&words[cycle_word_idx..=cycle_word_idx]);
                return Ok(TriggerSpec::KeywordAction {
                    action: crate::events::KeywordActionKind::Cycle,
                    player,
                    source_filter: Some(ObjectFilter::default().other()),
                    during_your_turn: false,
                });
            }
        }
    }

    if let Some(exert_word_idx) =
        trigger_keyword_action_word(&words, crate::events::KeywordActionKind::Exert)
    {
        let subject = &words[..exert_word_idx];
        if let Some(player) = parse_trigger_subject_player_filter(subject) {
            let tail = &words[exert_word_idx + 1..];
            if trigger_pattern_accepts(tail, EXERT_CREATURE_TAIL_PATTERN) {
                crate::word_claims::claim_words(&words[exert_word_idx..=exert_word_idx]);
                return Ok(TriggerSpec::KeywordAction {
                    action: crate::events::KeywordActionKind::Exert,
                    player,
                    source_filter: Some(ObjectFilter::creature()),
                    during_your_turn: false,
                });
            }
        }
    }

    let (core_words, during_your_main_phase) =
        if trigger_pattern_accepts(&words, DURING_YOUR_MAIN_PHASE_SUFFIX_PATTERN) {
            (
                &words[..words.len() - DURING_YOUR_MAIN_PHASE_SUFFIX.len()],
                true,
            )
        } else {
            (words.as_slice(), false)
        };
    if let Some(saddle_word_idx) =
        trigger_keyword_action_word(core_words, crate::events::KeywordActionKind::Saddle)
        && let Some(or_word_idx) =
            trigger_atom_word(&core_words[saddle_word_idx + 1..], TriggerClauseAtom::Or)
                .map(|idx| saddle_word_idx + 1 + idx)
        && let Some(crew_word_idx) = trigger_keyword_action_word(
            &core_words[or_word_idx + 1..],
            crate::events::KeywordActionKind::Crew,
        )
        .map(|idx| or_word_idx + 1 + idx)
    {
        let subject_words = &core_words[..saddle_word_idx];
        let saddle_tail = &core_words[saddle_word_idx + 1..or_word_idx];
        let crew_tail = &core_words[crew_word_idx + 1..];
        if is_source_reference_words(subject_words)
            && trigger_pattern_accepts(saddle_tail, SADDLE_MOUNT_TAIL_PATTERN)
            && trigger_pattern_accepts(crew_tail, CREW_VEHICLE_TAIL_PATTERN)
        {
            let source_filter = source_reference_surface_for_words(subject_words)
                .or_else(|| this_source_surface_for_words(subject_words))
                .map(ObjectFilter::source_with_surface)
                .unwrap_or_else(ObjectFilter::source);
            // Both keyword-action verbs (their tails and the main-phase
            // qualifier are read by the patterns above).
            crate::word_claims::claim_words(&core_words[saddle_word_idx..=saddle_word_idx]);
            crate::word_claims::claim_words(&core_words[crew_word_idx..=crew_word_idx]);
            return Ok(TriggerSpec::Either(
                Box::new(TriggerSpec::KeywordActionTaggedObject {
                    action: crate::events::KeywordActionKind::Saddle,
                    player: PlayerFilter::Any,
                    source_filter: source_filter.clone(),
                    object_tag: crate::tag::CompilerReferenceTag::It.bind(),
                    object_filter: ObjectFilter::default()
                        .in_zone(Zone::Battlefield)
                        .with_subtype(Subtype::Mount),
                    during_your_main_phase,
                }),
                Box::new(TriggerSpec::KeywordActionTaggedObject {
                    action: crate::events::KeywordActionKind::Crew,
                    player: PlayerFilter::Any,
                    source_filter,
                    object_tag: crate::tag::CompilerReferenceTag::It.bind(),
                    object_filter: ObjectFilter::default()
                        .in_zone(Zone::Battlefield)
                        .with_subtype(Subtype::Vehicle),
                    during_your_main_phase,
                }),
            ));
        }
    }

    // "a Vehicle crewed by this creature this turn attacks": the participle
    // qualifies the subject of another event; nothing crews here.
    if let Some(crew_word_idx) =
        trigger_keyword_action_word(&words, crate::events::KeywordActionKind::Crew)
        && !(words[crew_word_idx] == "crewed"
            && words.get(crew_word_idx + 1).is_some_and(|word| *word == "by"))
    {
        let subject_words = &words[..crew_word_idx];
        let source_becomes_crewed = subject_words.last().is_some_and(|word| *word == "becomes")
            && is_source_reference_words(&subject_words[..subject_words.len().saturating_sub(1)]);
        let source_filter = if source_becomes_crewed {
            Some(ObjectFilter::default())
        } else if is_source_reference_words(subject_words) {
            Some(ObjectFilter::source())
        } else {
            let subject_end = word_view
                .token_index_after_words(crew_word_idx)
                .unwrap_or(crew_word_idx);
            parse_trigger_subject_filter_lexed(&tokens[..subject_end])?
        };
        if let Some(source_filter) = source_filter {
            let tail_start = word_view
                .token_index_after_words(crew_word_idx + 1)
                .unwrap_or(tokens.len());
            let tail_words = &words[crew_word_idx + 1..];
            let object_filter = if source_becomes_crewed {
                ObjectFilter::source().with_subtype(Subtype::Vehicle)
            } else if tail_words.is_empty()
                || trigger_pattern_accepts(tail_words, CREW_VEHICLE_TAIL_PATTERN)
            {
                ObjectFilter::default().with_subtype(Subtype::Vehicle)
            } else {
                let tail_tokens = trim_commas(tokens.get(tail_start..).unwrap_or_default());
                parse_object_filter_lexed(&tail_tokens, false).map_err(|_| {
                    CardTextError::ParseError(format!(
                        "unsupported crew object filter in trigger clause (clause: '{}')",
                        words.join(" ")
                    ))
                })?
            };
            crate::word_claims::claim_word(words[crew_word_idx]);
            if source_becomes_crewed {
                crate::word_claims::claim_words(subject_words);
            }
            return Ok(TriggerSpec::KeywordActionTaggedObject {
                action: crate::events::KeywordActionKind::Crew,
                player: PlayerFilter::Any,
                source_filter,
                object_tag: crate::tag::CompilerReferenceTag::It.bind(),
                object_filter,
                during_your_main_phase: false,
            });
        }
    }

    if let Some(explore_word_idx) =
        trigger_keyword_action_word(&words, crate::events::KeywordActionKind::Explore)
    {
        let subject_tokens = &tokens[..explore_word_idx];
        if let Some(filter) = parse_trigger_subject_filter_lexed(subject_tokens)? {
            let tail = &words[explore_word_idx + 1..];
            let revealed_filter = if tail.is_empty() {
                None
            } else if trigger_pattern_accepts(tail, EXPLORE_LAND_CARD_TAIL_PATTERN) {
                Some(ObjectFilter::default().with_type(crate::types::CardType::Land))
            } else if trigger_pattern_accepts(tail, EXPLORE_NONLAND_CARD_TAIL_PATTERN) {
                Some(ObjectFilter::default().without_type(crate::types::CardType::Land))
            } else {
                None
            };
            if revealed_filter.is_some() || tail.is_empty() {
                // "explores" and its revealed-card tail are read here.
                crate::word_claims::claim_words(&words[explore_word_idx..]);
            }
            return Ok(match revealed_filter {
                Some(object_filter) => TriggerSpec::KeywordActionTaggedObject {
                    action: crate::events::KeywordActionKind::Explore,
                    player: PlayerFilter::Any,
                    source_filter: filter,
                    object_tag: crate::tag::CompilerReferenceTag::PublicRevealed.bind(),
                    object_filter,
                    during_your_main_phase: false,
                },
                None if tail.is_empty() => TriggerSpec::KeywordAction {
                    action: crate::events::KeywordActionKind::Explore,
                    player: PlayerFilter::Any,
                    source_filter: Some(filter),
                    during_your_turn: false,
                },
                None => {
                    return Err(CardTextError::ParseError(format!(
                        "unsupported explore trigger tail in trigger clause (clause: '{}')",
                        words.join(" ")
                    )));
                }
            });
        }
    }

    if let Some(fight_word_idx) =
        trigger_keyword_action_word(&words, crate::events::KeywordActionKind::Fight)
    {
        let subject_tokens = &tokens[..fight_word_idx];
        if let Some(filter) = parse_trigger_subject_filter_lexed(subject_tokens)?
            && words[fight_word_idx + 1..].is_empty()
        {
            crate::word_claims::claim_word(words[fight_word_idx]);
            return Ok(TriggerSpec::KeywordAction {
                action: crate::events::KeywordActionKind::Fight,
                player: PlayerFilter::Any,
                source_filter: Some(filter),
                during_your_turn: false,
            });
        }
    }

    // "Whenever a creature you control connives" (CR 701.50): the conniving
    // permanent is the keyword action's source object.
    if let Some(connive_word_idx) =
        trigger_keyword_action_word(&words, crate::events::KeywordActionKind::Connive)
    {
        let subject_tokens = &tokens[..connive_word_idx];
        if let Some(filter) = parse_trigger_subject_filter_lexed(subject_tokens)?
            && words[connive_word_idx + 1..].is_empty()
        {
            crate::word_claims::claim_word(words[connive_word_idx]);
            return Ok(TriggerSpec::KeywordAction {
                action: crate::events::KeywordActionKind::Connive,
                player: PlayerFilter::Any,
                source_filter: Some(filter),
                during_your_turn: false,
            });
        }
    }

    if let Some(put_token_idx) = trigger_atom_token(tokens, TriggerClauseAtom::Put) {
        let subject_words =
            ActivationRestrictionCompatWords::new(&tokens[..put_token_idx]).to_word_refs();
        if let Some(player) = parse_trigger_subject_player_filter(&subject_words)
            && let Some(sticker) =
                crate::grammar::effects::combat_damage_family_shapes::parse_put_sticker_shape(
                    &tokens[put_token_idx..],
                )
        {
            let source_filter =
                parse_object_filter_lexed(sticker.target_tokens, false).map_err(|_| {
                    CardTextError::ParseError(format!(
                        "unsupported sticker recipient in trigger clause (clause: '{}')",
                        words.join(" ")
                    ))
                })?;
            return Ok(TriggerSpec::KeywordAction {
                action: sticker.action,
                player,
                source_filter: Some(source_filter),
                during_your_turn: false,
            });
        }
    }

    if let Some(trigger) = player_attack_declarations::parse_player_attack_declaration(tokens)? { return Ok(trigger); }
    if let Some(trigger) = milling_transitions::parse_milling_trigger(tokens)? {
        return Ok(trigger);
    }
    if words == ["you", "choose", "a", "creature", "as", "your", "ring", "bearer"] {
        // An exact trigger surface.
        crate::word_claims::claim_tokens(tokens);
        return Ok(TriggerSpec::RingBearerChosen(PlayerFilter::You));
    }
    if let Some(trigger) = control_transitions::parse_control_transition_trigger(tokens)? { return Ok(trigger); }
    if let Some(trigger) = phasing_transitions::parse_phasing_transition_trigger(tokens)? {
        return Ok(trigger);
    }
    if let Some(trigger) = attachment_transitions::parse_attachment_transition_trigger(tokens)? {
        return Ok(trigger);
    }
    if let Some(trigger) = permanent_tap_state::parse_player_tap_state_trigger(tokens)? {
        return Ok(trigger);
    }

    if let Some(trigger) = permanent_tap_state::parse_cost_qualified_tap_trigger(tokens)? {
        return Ok(trigger);
    }

    if let Some(trigger) = permanent_tap_state::parse_permanent_tap_state_trigger(tokens)? {
        return Ok(trigger);
    }

    if let Some(tail) = words.strip_prefix(&["you", "become", "the", "target", "of"]) {
        use ironsmith_core::filter_model::StackObjectKind;
        let source = parse_targeting_source_controller_tail(tail).or_else(|| match tail {
            ["a", "spell"] => Some((StackObjectKind::Spell, PlayerFilter::Any)),
            ["an", "ability"] => Some((StackObjectKind::Ability, PlayerFilter::Any)),
            ["a", "spell", "or", "ability"] => Some((StackObjectKind::SpellOrAbility, PlayerFilter::Any)),
            _ => None,
        });
        if let Some((source_kind, source_controller)) = source {
            crate::word_claims::claim_words(&words);
            return Ok(TriggerSpec::PlayerBecomesTargeted { player: PlayerFilter::You, source_controller, source_kind });
        }
    }

    if trigger_pattern_accepts(&words, THIS_BECOMES_MONSTROUS_TRIGGER_PATTERN) {
        return Ok(TriggerSpec::ThisBecomesMonstrous);
    }
    if words.len() == 5
        && trigger_word_at_accepts_pattern(&words, 0, THIS_WORD_PATTERN)
        && words[1].eq_ignore_ascii_case("class")
        && trigger_word_at_accepts_pattern(&words, 2, BECOMES_WORD_PATTERN)
        && words[3].eq_ignore_ascii_case("level")
        && let Some(level) = parse_named_number(words[4])
    {
        // CR 716.2a: Class levels are a designation set by the level ability,
        // not level counters.
        crate::word_claims::claim_words(&words);
        return Ok(TriggerSpec::ThisClassBecomesLevel(level));
    }
    if trigger_pattern_accepts(&words, BECOMES_MONSTROUS_TRIGGER_SUFFIX)
        && words.len() > 2
        && source_reference_surface_for_words(&words[..words.len() - 2]).is_some()
    {
        return Ok(TriggerSpec::ThisBecomesMonstrous);
    }

    if let Some(trigger) = permanent_lifecycle::parse_permanent_lifecycle_trigger(tokens)? {
        return Ok(trigger);
    }

    if trigger_pattern_accepts(&words, THIS_MUTATES_TRIGGER_PATTERN) {
        return Ok(TriggerSpec::ThisMutates);
    }
    if trigger_pattern_accepts(&words, MUTATES_TRIGGER_SUFFIX)
        && words.len() > 1
        && source_reference_surface_for_words(&words[..words.len() - 1]).is_some()
    {
        return Ok(TriggerSpec::ThisMutates);
    }

    if trigger_pattern_accepts(&words, THIS_TURNED_FACE_UP_TRIGGER_PATTERN) {
        return Ok(TriggerSpec::ThisTurnedFaceUp);
    }

    if trigger_pattern_accepts(&words, TURNED_FACE_UP_TRIGGER_SUFFIX) {
        let subject_tokens = trigger_word_token_start(tokens, words.len().saturating_sub(4))
            .map(|idx| &tokens[..idx])
            .unwrap_or_default();
        return Ok(match parse_trigger_subject_filter_lexed(subject_tokens)? {
            Some(filter) => TriggerSpec::TurnedFaceUp(filter),
            None => TriggerSpec::ThisTurnedFaceUp,
        });
    }

    // "Whenever a player chooses one or more targets" (Psychic Battle): once
    // per spell or ability each time its targets are chosen or changed, i.e.
    // any player or object becoming its target (CR 115.1, 115.7).
    if matches!(
        words.as_slice(),
        ["a", "player", "chooses", "one", "or", "more", "targets"]
    ) {
        crate::word_claims::claim_words(&words);
        return Ok(TriggerSpec::PlayerOrObjectBecomesTargetedBySourceController {
            player: PlayerFilter::Any,
            object: ObjectFilter::default(),
            source_controller: PlayerFilter::Any,
            source_kind: ironsmith_core::filter_model::StackObjectKind::SpellOrAbility,
            once_per_stack_object: true,
        });
    }

    // State conditions on arbitrary permanents are evaluated once per
    // object, independently of the permanent carrying this ability.
    if let Some(has) = words.iter().position(|word| *word == "has")
        && words.ends_with(&["counters", "on", "it"])
        && words.get(has + 1..).is_some_and(|tail| tail.contains(&"more"))
        && !is_source_reference_words(&words[..has])
    {
        let head_end = trigger_word_token_start(tokens, has).unwrap_or(tokens.len());
        let tail_start = trigger_word_token_start(tokens, has + 1).unwrap_or(tokens.len());
        let mut filter_tokens = tokens[..head_end].to_vec();
        filter_tokens.extend(crate::lexer::synthetic_word_tokens(["with"]));
        // The counter-filter grammar owns `on it`; dropping that suffix
        // discards the threshold and would trigger for every creature.
        filter_tokens.extend_from_slice(&tokens[tail_start..]);
        let filter = parse_object_filter_lexed(&filter_tokens, false)?;
        return Ok(TriggerSpec::StateBasedObjects {
            filter, display: format!("Whenever {}", words.join(" ")),
        });
    }

    if words.as_slice() == ["a", "spell", "or", "ability", "is", "put", "onto", "the", "stack"] {
        crate::word_claims::claim_words(&words);
        return Ok(TriggerSpec::StackObjectAdded);
    }

    // Object-only targeting batches: "one or more" produces one trigger
    // for an activation even when it targets several matching permanents.
    if let Some(index) = words.iter().position(|word| matches!(*word, "become" | "becomes"))
        && words[..index].starts_with(&["one", "or", "more"])
    {
        let source_kind = match &words[index + 1..] {
            ["the", "target", "of", "an", "activated", "ability"] =>
                Some(ironsmith_core::filter_model::StackObjectKind::ActivatedAbility),
            ["the", "target", "of", "a", "triggered", "ability"] =>
                Some(ironsmith_core::filter_model::StackObjectKind::TriggeredAbility),
            _ => None,
        };
        if let Some(source_kind) = source_kind {
            let start = trigger_word_token_start(tokens, 3).unwrap_or(tokens.len());
            let end = trigger_word_token_start(tokens, index).unwrap_or(tokens.len());
            let object = parse_object_filter_lexed(&tokens[start..end], false)?;
            crate::word_claims::claim_words(&words[..3]);
            crate::word_claims::claim_words(&words[index..]);
            return Ok(TriggerSpec::PlayerOrObjectBecomesTargetedBySourceController {
                player: PlayerFilter::excluding(PlayerFilter::Any, PlayerFilter::Any),
                object,
                source_controller: PlayerFilter::Any,
                source_kind,
                once_per_stack_object: true,
            });
        }
    }

    // "Whenever one or more creatures you control become the target of ..."
    // (Professor Hojo): the plural verb of a one-or-more subject.
    let becomes_target_idx = trigger_atom_word(&words, TriggerClauseAtom::Becomes).or_else(|| {
        if words.starts_with(&["one", "or", "more"]) {
            words.iter().position(|word| *word == "become")
        } else {
            None
        }
    });
    if let Some(becomes_idx) = becomes_target_idx
        && trigger_pattern_accepts(&words[becomes_idx + 1..], BECOMES_TARGET_OF_PREFIX_PATTERN)
    {
        // Every reading below is a becomes-the-target event.
        crate::word_claims::claim_word(words[becomes_idx]);
        let subject_words = &words[..becomes_idx];
        let subject_tokens = trigger_word_token_start(tokens, becomes_idx)
            .map(|idx| &tokens[..idx])
            .unwrap_or_default();
        // "Whenever a player or permanent becomes the target of an ability
        // you control": a player target or a matching object target.
        if subject_words.starts_with(&["a", "player", "or"])
            && let Some((source_kind, source_controller)) =
                parse_targeting_source_controller_tail(&words[becomes_idx + 4..])
            && let Some(object_start) = trigger_word_token_start(tokens, 3)
        {
            let object_tokens = &subject_tokens[object_start.min(subject_tokens.len())..];
            let object = parse_object_filter_lexed(object_tokens, false).map_err(|_| {
                CardTextError::ParseError(format!(
                    "unsupported object in player-or-object becomes-targeted trigger (clause: '{}')",
                    words.join(" ")
                ))
            })?;
            // "a player or": the player half of the participant union.
            crate::word_claims::claim_words(&subject_words[..3]);
            return Ok(
                TriggerSpec::PlayerOrObjectBecomesTargetedBySourceController {
                    player: PlayerFilter::Any,
                    object,
                    source_controller,
                    source_kind,
                    once_per_stack_object: false,
                },
            );
        }
        let subject_filter = parse_trigger_subject_filter_lexed(subject_tokens)?;
        if words[becomes_idx + 4..].starts_with(&["an", "ability", "of"]) {
            let source_start = trigger_word_token_start(tokens, becomes_idx + 7)
                .unwrap_or(tokens.len());
            if source_start == tokens.len() {
                return Err(CardTextError::ParseError("missing physical source in ability-source targeting event".into()));
            }
            let source = parse_object_filter_lexed(&tokens[source_start..], false)?;
            if source == ObjectFilter::default() {
                return Err(CardTextError::ParseError("unqualified physical source in ability-source targeting event".into()));
            }
            let target = match subject_filter.clone() {
                Some(filter) => filter,
                None if is_source_reference_words(subject_words) => ObjectFilter::source(),
                None => return Err(CardTextError::ParseError("unknown participant in ability-source targeting event".into())),
            };
            // "an ability of <source>": the stack-object kind and its source link.
            crate::word_claims::claim_words(&words[becomes_idx + 4..becomes_idx + 7]);
            return Ok(TriggerSpec::BecomesTargetedByAbilitySource { target, source });
        }
        let subject_is_source =
            subject_words.is_empty() || is_source_reference_words(subject_words);
        if subject_is_source {
            let tail_word_start = becomes_idx + 4;
            let tail_words = &words[tail_word_start..];
            if let Some(source_controller) = parse_spell_controller_tail(tail_words) {
                let mut spell_filter = ObjectFilter::spell();
                spell_filter.controller = Some(source_controller);
                return Ok(TriggerSpec::ThisBecomesTargetedBySpell(spell_filter));
            }
            if let Some(source_controller) = parse_spell_or_ability_controller_tail(tail_words) {
                return Ok(TriggerSpec::BecomesTargetedBySourceController {
                    target: ObjectFilter::source(),
                    source_controller,
                });
            }
            if trigger_pattern_accepts(tail_words, SPELL_OR_ABILITY_TARGET_TAIL_PATTERN) {
                return Ok(TriggerSpec::ThisBecomesTargeted);
            }
            if trigger_pattern_accepts(tail_words, ONLY_IT_ABILITY_TARGET_TAIL_PATTERN) {
                let mut ability_filter = ObjectFilter::ability();
                // CR 115.9c: "targets only it" permits selecting that same
                // object for multiple target words. A literal target-count
                // constraint instead counts each chosen instance (115.9a).
                ability_filter.targets_only_object = Some(Box::new(ObjectFilter::source()));
                return Ok(TriggerSpec::ThisBecomesTargetedByStackObject(
                    ability_filter,
                ));
            }
            if trigger_pattern_accepts(tail_words, SPELL_OR_SPELLS_SUFFIX_PATTERN) {
                let tail_token_start =
                    trigger_word_token_start(tokens, tail_word_start).unwrap_or(tokens.len());
                let spell_filter_tokens = trim_commas(&tokens[tail_token_start..]);
                let spell_filter =
                    parse_object_filter_lexed(&spell_filter_tokens, false).map_err(|_| {
                        CardTextError::ParseError(format!(
                            "unsupported spell filter in becomes-targeted trigger clause (clause: '{}')",
                            words.join(" ")
                        ))
                    })?;
                return Ok(TriggerSpec::ThisBecomesTargetedBySpell(spell_filter));
            }
        } else {
            let tail_word_start = becomes_idx + 4;
            let tail_words = &words[tail_word_start..];
            if let Some(source_controller) = parse_spell_controller_tail(tail_words)
                && let Some(target) = subject_filter.clone()
            {
                let mut spell_filter = ObjectFilter::spell();
                spell_filter.controller = Some(source_controller);
                return Ok(TriggerSpec::BecomesTargetedByStackObject {
                    target,
                    stack_object: spell_filter,
                });
            }
            if let Some(source_controller) = parse_spell_or_ability_controller_tail(tail_words)
                && let Some(subject) =
                    trigger_grammar::parse_you_or_controlled_object_subject_words(subject_words)
            {
                return Ok(
                    TriggerSpec::PlayerOrObjectBecomesTargetedBySourceController {
                        player: subject.player,
                        object: subject.filter,
                        source_controller,
                        source_kind: ironsmith_core::filter_model::StackObjectKind::SpellOrAbility,
                        once_per_stack_object: subject.once_per_stack_object,
                    },
                );
            }
            if let Some(source_controller) = parse_spell_or_ability_controller_tail(tail_words)
                && let Some(filter) = subject_filter.clone()
            {
                return Ok(TriggerSpec::BecomesTargetedBySourceController {
                    target: filter,
                    source_controller,
                });
            }
            if trigger_pattern_accepts(tail_words, SPELL_OR_ABILITY_TARGET_TAIL_PATTERN)
                && let Some(filter) = subject_filter
            {
                return Ok(TriggerSpec::BecomesTargeted(filter));
            }
            // "... become the target of an activated ability" (Professor
            // Hojo): only activated abilities (CR 113.3b), not spells or
            // triggered abilities.
            if matches!(tail_words, ["an" | "a", "activated", "ability"])
                && let Some(target) = subject_filter.clone()
            {
                return Ok(TriggerSpec::BecomesTargetedByStackObject {
                    target,
                    stack_object: ObjectFilter::activated_ability(),
                });
            }
            if trigger_pattern_accepts(tail_words, BACKUP_ABILITY_TARGET_TAIL_PATTERN)
                && let Some(filter) = subject_filter
            {
                let ability_filter = ObjectFilter::ability().with_ability_marker("backup");
                return Ok(TriggerSpec::BecomesTargetedByStackObject {
                    target: filter,
                    stack_object: ability_filter,
                });
            }
            if trigger_pattern_accepts(tail_words, SPELL_OR_SPELLS_SUFFIX_PATTERN)
                && let Some(filter) = subject_filter
            {
                let tail_token_start =
                    trigger_word_token_start(tokens, tail_word_start).unwrap_or(tokens.len());
                let spell_filter_tokens = trim_commas(&tokens[tail_token_start..]);
                let spell_filter =
                    parse_object_filter_lexed(&spell_filter_tokens, false).map_err(|_| {
                        CardTextError::ParseError(format!(
                            "unsupported spell filter in becomes-targeted trigger clause (clause: '{}')",
                            words.join(" ")
                        ))
                    })?;
                return Ok(TriggerSpec::BecomesTargetedByStackObject {
                    target: filter,
                    stack_object: spell_filter,
                });
            }
        }
    }

    if let Some(trigger) = passive_damage_recipients::parse(tokens)? { return Ok(trigger); }

    if let Some((recipient_end_word, source_start_word)) = passive_damage_by_word_span(&words) {
        let recipient_end_token =
            trigger_word_token_start(tokens, recipient_end_word).unwrap_or(tokens.len());
        let source_start_token =
            trigger_word_token_start(tokens, source_start_word).unwrap_or(tokens.len());
        let recipient_tokens = trim_edge_punctuation_tokens(&tokens[..recipient_end_token]);
        let source_tokens = trim_edge_punctuation_tokens(&tokens[source_start_token..]);
        if recipient_tokens.is_empty() || source_tokens.is_empty() {
            return Err(CardTextError::ParseError(format!(
                "incomplete passive damage trigger clause (clause: '{}')",
                words.join(" ")
            )));
        }
        let source = parse_passive_damage_source_filter(source_tokens, &words)?;
        let recipient_words =
            ActivationRestrictionCompatWords::new(recipient_tokens).to_word_refs();
        if let Some(player) = parse_trigger_subject_player_filter(&recipient_words) {
            // "is/are dealt damage by": the passive event head.
            crate::word_claims::claim_tokens(&tokens[recipient_end_token..source_start_token]);
            return Ok(TriggerSpec::DealsDamageToPlayer {
                source,
                player,
                source_surface: crate::triggers::DamageSourceSurface::PassiveBy,
                damaged_player_one_or_more: false,
            });
        }
        let target = parse_object_filter_lexed(recipient_tokens, false).map_err(|_| {
            CardTextError::ParseError(format!(
                "unsupported passive damage recipient filter in trigger clause (clause: '{}')",
                words.join(" ")
            ))
        })?;
        crate::word_claims::claim_tokens(&tokens[recipient_end_token..source_start_token]);
        return Ok(TriggerSpec::DealsDamageTo {
            source,
            target,
            source_surface: crate::triggers::DamageSourceSurface::PassiveBy,
            recipient_is_source_target: false,
            noncombat_only: false,
            amount_equals_target_toughness: false,
        });
    }

    if let Some(recipient) =
        trigger_grammar::parse_passive_noncombat_damage_recipient(tokens)
        && let Some(player) = trigger_subject_player_selector_lexed(&tokens[recipient.clone()])
    {
        // No source is singled out by passive recipient wording. Simultaneous
        // damage from several sources is one event for each recipient (or
        // one event for the whole recipient group when "one or more").
        let mut source = ObjectFilter::default();
        source.set_union_one_or_more(true);
        // "is/are dealt noncombat damage": the passive event after the
        // recipient.
        crate::word_claims::claim_tokens(&tokens[recipient.end..]);
        return Ok(TriggerSpec::DealsNoncombatDamageToPlayer {
            source,
            player,
            source_surface: crate::triggers::DamageSourceSurface::Filter,
            damaged_player_one_or_more: has_leading_one_or_more(&tokens[recipient]),
            during_turn: None,
        });
    }

    for (suffix, combat_only) in [
        (&["is", "dealt", "excess", "damage"][..], false),
        (&["is", "dealt", "excess", "combat", "damage"][..], true),
        (&["are", "dealt", "excess", "damage"][..], false),
        (&["are", "dealt", "excess", "combat", "damage"][..], true),
    ] {
        if let Some(subject) = words.strip_suffix(suffix) {
            let token_end = trigger_word_token_start(tokens, subject.len()).unwrap_or(tokens.len());
            if let Some(mut filter) = parse_trigger_subject_filter_lexed(&tokens[..token_end])? {
                if has_leading_one_or_more(&tokens[..token_end]) { filter.set_union_one_or_more(true); }
                crate::word_claims::claim_words(&words[subject.len()..]);
                return Ok(TriggerSpec::IsDealtExcessDamage { filter, combat_only });
            }
        }
    }

    if let Some(is_word_idx) = dealt_excess_noncombat_damage_subject_word_idx(&words) {
        let is_token_idx = trigger_word_token_start(tokens, is_word_idx).unwrap_or(tokens.len());
        let subject_tokens = &tokens[..is_token_idx];
        if let Some(mut filter) = parse_trigger_subject_filter_lexed(subject_tokens)? {
            if crate::word_primitives::parse_sequence_prefix(
                &words[..is_word_idx],
                &["one", "or", "more"],
            ) {
                filter.set_union_one_or_more(true);
            }
            crate::word_claims::claim_words(&words[is_word_idx..]);
            return Ok(TriggerSpec::IsDealtExcessNoncombatDamage(filter));
        }
    }

    // Passive damage recipients are the trigger subjects: qualify by damaged
    // player and active turn, not by the combat damage source's controller.
    // Group all qualifying assignments in a combat damage step (CR 510.2).
    {
        let (core, during_your_turn) = match words.strip_suffix(&["during", "your", "turn"][..]) {
            Some(core) => (core, true),
            None => (words.as_slice(), false),
        };
        if let ["one", "or", "more", subject @ .., "are", "dealt", "combat", "damage"] = core {
            let player = match subject {
                ["opponents"] | ["of", "your", "opponents"] | ["your", "opponents"] => {
                    Some(PlayerFilter::Opponent)
                }
                ["players"] | ["of", "the", "players"] => Some(PlayerFilter::Any),
                _ => None,
            };
            if let Some(player) = player {
                let source = ObjectFilter::default();
                // Recipient group, passive event and turn qualifier: all read.
                crate::word_claims::claim_words(&words);
                return Ok(TriggerSpec::DealsCombatDamageToPlayerOneOrMore {
                    source,
                    player,
                    each_damaged_player: false,
                    per_source_controller: false,
                    recipient_passive: true,
                    during_your_turn,
                    object_recipient: None,
                });
            }
        }
    }

    if let Some((is_word_idx, dealt_combat_damage)) = dealt_damage_suffix_subject_word_idx(&words)
        && !trigger_pattern_accepts(&words, SOURCE_DEALT_DAMAGE_TRIGGER_PREFIX)
    {
        let is_token_idx = trigger_word_token_start(tokens, is_word_idx).unwrap_or(tokens.len());
        if is_word_idx == 0
            && words.first().is_some_and(|word| {
                trigger_word_accepts_pattern(word, YOU_CONTRACTION_WORD_PATTERN)
            })
        {
            if dealt_combat_damage {
                return Ok(TriggerSpec::DealsCombatDamageToPlayer {
                    source: ObjectFilter::default(),
                    player: PlayerFilter::You,
                });
            }
            return Ok(TriggerSpec::DealsDamageToPlayer {
                source: ObjectFilter::default(),
                player: PlayerFilter::You,
                source_surface: crate::triggers::DamageSourceSurface::Filter,
                damaged_player_one_or_more: false,
            });
        }
        let subject_tokens = &tokens[..is_token_idx];
        if let Some(player) = trigger_subject_player_selector_lexed(subject_tokens) {
            if dealt_combat_damage {
                return Ok(TriggerSpec::DealsCombatDamageToPlayer {
                    source: ObjectFilter::default(),
                    player,
                });
            }
            return Ok(TriggerSpec::DealsDamageToPlayer {
                source: ObjectFilter::default(),
                player,
                source_surface: crate::triggers::DamageSourceSurface::Filter,
                damaged_player_one_or_more: false,
            });
        }
        if let Some(filter) = parse_trigger_subject_filter_lexed(subject_tokens)? {
            if dealt_combat_damage {
                return Ok(TriggerSpec::IsDealtCombatDamage(filter));
            }
            return Ok(TriggerSpec::IsDealtDamage(filter));
        }
    }

    if trigger_pattern_accepts(&words, SOURCE_DEALT_DAMAGE_TRIGGER_PREFIX) {
        if trigger_pattern_accepts(&words, SOURCE_DEALT_COMBAT_DAMAGE_TRIGGER_PREFIX) {
            return Ok(TriggerSpec::ThisIsDealtCombatDamage);
        }
        return Ok(TriggerSpec::ThisIsDealtDamage);
    }

    if crate::word_primitives::parse_sequence_suffix(
        &words,
        &["causes", "you", "to", "gain", "life"],
    ) {
        let cause_word_idx = words.len().saturating_sub(5);
        let cause_token_idx =
            trigger_word_token_start(tokens, cause_word_idx).ok_or_else(|| {
                CardTextError::ParseError(format!(
                    "missing causal source boundary in life-gain trigger (clause: '{}')",
                    words.join(" ")
                ))
            })?;
        let source_tokens = trim_commas(&tokens[..cause_token_idx]);
        let source = parse_object_filter_lexed(&source_tokens, false).map_err(|_| {
            CardTextError::ParseError(format!(
                "unsupported causal source filter in life-gain trigger (clause: '{}')",
                words.join(" ")
            ))
        })?;
        return Ok(TriggerSpec::YouGainLifeCausedBy(source));
    }

    if trigger_pattern_accepts(&words, SOURCE_DEALS_TRIGGER_PREFIX)
        && let Some(deals_idx) = trigger_atom_token(tokens, TriggerClauseAtom::Deal)
        && let Some(damage_idx_rel) =
            trigger_atom_token(&tokens[deals_idx + 1..], TriggerClauseAtom::Damage)
    {
        let damage_idx = deals_idx + 1 + damage_idx_rel;
        if let Some(to_idx_rel) =
            trigger_atom_token(&tokens[damage_idx + 1..], TriggerClauseAtom::To)
        {
            let to_idx = damage_idx + 1 + to_idx_rel;
            let amount_tokens = trim_commas(&tokens[deals_idx + 1..damage_idx]);
            if !amount_tokens
                .first()
                .is_some_and(|token| token_matches_clause_shape(token, COMBAT_WORD_PATTERN))
            {
                let amount_view = ActivationRestrictionCompatWords::new(&amount_tokens);
                let amount_words = amount_view.to_word_refs();
                if let Some((amount, _)) =
                    parse_filter_comparison_tokens("damage amount", &amount_words, &words)?
                {
                    let target_tokens = split_target_clause_before_comma(&tokens[to_idx + 1..]);
                    let target_view = ActivationRestrictionCompatWords::new(&target_tokens);
                    let target_words = target_view.to_word_refs();
                    if let Some(player) = parse_trigger_subject_player_filter(&target_words) {
                        crate::word_claims::claim_tokens(&tokens[deals_idx..=deals_idx]);
                        crate::word_claims::claim_tokens(&tokens[damage_idx..=damage_idx]);
                        crate::word_claims::claim_tokens(&tokens[to_idx..=to_idx]);
                        return Ok(TriggerSpec::ThisDealsDamageToPlayer {
                            player,
                            amount: Some(amount),
                        });
                    }
                }
            }
        }
    }

    if trigger_pattern_accepts(&words, SOURCE_DEALS_DAMAGE_TO_TRIGGER_PREFIX)
        && let Some(to_idx) = trigger_atom_token(tokens, TriggerClauseAtom::To)
    {
        let target_tokens = split_target_clause_before_comma(&tokens[to_idx + 1..]);
        let target_one_or_more = has_leading_one_or_more(&target_tokens);
        if target_tokens.is_empty() {
            return Err(CardTextError::ParseError(format!(
                "missing damage recipient filter in trigger clause (clause: '{}')",
                words.join(" ")
            )));
        }
        let target_view = ActivationRestrictionCompatWords::new(&target_tokens);
        let target_words = target_view.to_word_refs();
        if let Some((player, target_filter, player_first)) =
            parse_player_or_object_damage_recipient(&target_tokens)
        {
            let player_trigger = TriggerSpec::ThisDealsDamageToPlayer {
                player,
                amount: None,
            };
            let object_trigger = TriggerSpec::ThisDealsDamageTo(target_filter);
            return Ok(if player_first {
                TriggerSpec::Either(Box::new(player_trigger), Box::new(object_trigger))
            } else {
                TriggerSpec::Either(Box::new(object_trigger), Box::new(player_trigger))
            });
        }
        if let Some(player) = parse_trigger_subject_player_filter(&target_words) {
            return Ok(TriggerSpec::ThisDealsDamageToPlayer {
                player,
                amount: None,
            });
        }
        let mut target_filter =
            parse_object_filter_lexed(strip_leading_one_or_more_lexed(&target_tokens), false)
                .map_err(|_| {
                    CardTextError::ParseError(format!(
                        "unsupported damage recipient filter in trigger clause (clause: '{}')",
                        words.join(" ")
                    ))
                })?;
        target_filter.set_union_one_or_more(target_one_or_more);
        return Ok(TriggerSpec::ThisDealsDamageTo(target_filter));
    }

    // "Whenever this creature deals 4 or more damage" (Spinneret and
    // Spiderling): the damage amount must meet the threshold.
    if trigger_pattern_accepts(&words, SOURCE_DEALS_TRIGGER_PREFIX)
        && let Some(deals_idx) = trigger_atom_token(tokens, TriggerClauseAtom::Deal)
        && let Some(damage_idx_rel) =
            trigger_atom_token(&tokens[deals_idx + 1..], TriggerClauseAtom::Damage)
        && trigger_atom_token(&tokens[deals_idx + 1 + damage_idx_rel + 1..], TriggerClauseAtom::To)
            .is_none()
    {
        let damage_idx = deals_idx + 1 + damage_idx_rel;
        let amount_tokens = trim_commas(&tokens[deals_idx + 1..damage_idx]);
        let amount_view = ActivationRestrictionCompatWords::new(&amount_tokens);
        let amount_words = amount_view.to_word_refs();
        if !amount_words.is_empty()
            && !amount_tokens
                .first()
                .is_some_and(|token| token_matches_clause_shape(token, COMBAT_WORD_PATTERN))
            && let Some((amount, _)) =
                parse_filter_comparison_tokens("damage amount", &amount_words, &words)?
            && let Some((operator, threshold)) = damage_amount_comparison_operator(&amount)
        {
            // The damage noun the threshold measures.
            crate::word_claims::claim_tokens(&tokens[damage_idx..=damage_idx]);
            return Ok(TriggerSpec::ConditionQualified {
                trigger: Box::new(TriggerSpec::ThisDealsDamage),
                condition: crate::cards::builders::PredicateAst::ValueComparison {
                    left: crate::effect::Value::EventValue(crate::effect::EventValueSpec::Amount),
                    operator,
                    right: crate::effect::Value::Fixed(threshold),
                },
                surface: format!("the damage is {}", amount_words.join(" ")),
            });
        }
    }

    if trigger_pattern_accepts(&words, SOURCE_DEALS_DAMAGE_TRIGGER_PREFIX) {
        return Ok(TriggerSpec::ThisDealsDamage);
    }

    let has_deal = trigger_atom_word(&words, TriggerClauseAtom::Deal).is_some();
    if has_deal
        && trigger_pattern_accepts(&words, DAMAGE_WORD_PATTERN)
        && let Some(deals_idx) = trigger_atom_token(tokens, TriggerClauseAtom::Deal)
    {
        let subject_tokens = &tokens[..deals_idx];
        if let Some(damage_idx_rel) =
            trigger_atom_token(&tokens[deals_idx + 1..], TriggerClauseAtom::Damage)
            && let Some(to_idx_rel) = trigger_atom_token(
                &tokens[deals_idx + 1 + damage_idx_rel + 1..],
                TriggerClauseAtom::To,
            )
        {
            let damage_idx = deals_idx + 1 + damage_idx_rel;
            let to_idx = damage_idx + 1 + to_idx_rel;
            // "deals damage to <recipient>": every reading below is the
            // damage event this verb names, to the recipient this preposition
            // introduces.
            crate::word_claims::claim_tokens(&tokens[deals_idx..=deals_idx]);
            crate::word_claims::claim_tokens(&tokens[damage_idx..=damage_idx]);
            crate::word_claims::claim_tokens(&tokens[to_idx..=to_idx]);
            let amount_words =
                ActivationRestrictionCompatWords::new(&tokens[deals_idx + 1..damage_idx])
                    .to_word_refs();
            let exact_amount = parse_leading_exactly_quantifier(&tokens[deals_idx + 1..damage_idx])
                .and_then(|(amount, remainder)| remainder.is_empty().then_some(amount));
            let target_tokens = split_target_clause_before_comma(&tokens[to_idx + 1..]);
            if let Some(trigger) =
                parse_single_target_source_damages_its_target_lexed(subject_tokens, &target_tokens)?
            {
                return Ok(trigger);
            }
            let (target_tokens_without_turn, during_turn) = if let Some(without_turn) =
                crate::grammar::primitives::strip_lexed_suffix_phrase(
                    &target_tokens,
                    &["during", "your", "turn"],
                ) {
                (without_turn, Some(PlayerFilter::You))
            } else {
                (target_tokens.as_slice(), None)
            };
            let target_one_or_more = has_leading_one_or_more(target_tokens_without_turn);
            let target_view = ActivationRestrictionCompatWords::new(target_tokens_without_turn);
            let target_words = target_view.to_word_refs();
            if trigger_pattern_accepts(&amount_words, NONCOMBAT_DAMAGE_AMOUNT_PATTERN)
                && let Some(player) = parse_trigger_subject_player_filter(&target_words)
                && let Some((source, source_surface)) =
                    parse_damage_source_trigger_filter_lexed(subject_tokens)?
            {
                // The "noncombat" qualifier and a trailing "during your turn".
                crate::word_claims::claim_words(&amount_words);
                if during_turn.is_some() {
                    crate::word_claims::claim_tokens(
                        &target_tokens[target_tokens_without_turn.len()..],
                    );
                }
                return Ok(TriggerSpec::DealsNoncombatDamageToPlayer {
                    source,
                    player,
                    source_surface,
                    damaged_player_one_or_more: target_one_or_more,
                    during_turn,
                });
            }
            if let Some((player, target, player_first)) =
                parse_player_or_object_damage_recipient(&target_tokens)
                && let Some((source, source_surface)) =
                    parse_damage_source_trigger_filter_lexed(subject_tokens)?
            {
                if let Some(amount) = exact_amount {
                    return Ok(TriggerSpec::DealsExactDamageToObjectOrPlayer {
                        source,
                        object: target,
                        player,
                        player_first,
                        amount,
                        source_surface,
                    });
                }
                // "deals damage to one or more permanents and/or players"
                // (The Red Terror): the quantifier covers both recipient
                // kinds, so each arm groups by damage source and one source's
                // simultaneous damage is a single occurrence (CR 603.2c).
                let player_trigger = TriggerSpec::DealsDamageToPlayer {
                    source: source.clone(),
                    player,
                    source_surface,
                    damaged_player_one_or_more: target_one_or_more,
                };
                let object_trigger = TriggerSpec::DealsDamageTo {
                    source,
                    target,
                    source_surface,
                    recipient_is_source_target: false,
                    noncombat_only: false,
                    amount_equals_target_toughness: false,
                };
                return Ok(if player_first {
                    TriggerSpec::Either(Box::new(player_trigger), Box::new(object_trigger))
                } else {
                    TriggerSpec::Either(Box::new(object_trigger), Box::new(player_trigger))
                });
            }
            if let Some(player) = parse_trigger_subject_player_filter(&target_words)
                && let Some((source, source_surface)) =
                    parse_damage_source_trigger_filter_lexed(subject_tokens)?
            {
                // "deal damage to your opponents" (Breeches, Malcolm): the
                // plural recipient groups every damaged opponent of one
                // simultaneous batch into a single event.
                let plural_recipient = target_one_or_more
                    || matches!(
                        target_words.as_slice(),
                        ["your", "opponents"] | ["opponents"] | ["players"]
                    );
                let trigger = TriggerSpec::DealsDamageToPlayer {
                    source,
                    player,
                    source_surface,
                    damaged_player_one_or_more: plural_recipient,
                };
                // "deals 5 or more damage to a player" (Dragonborn Champion):
                // the event's damage amount must meet the threshold when the
                // damage is dealt.
                if !amount_words.is_empty()
                    && let Some((amount, _)) =
                        parse_filter_comparison_tokens("damage amount", &amount_words, &words)?
                    && let Some((operator, threshold)) = damage_amount_comparison_operator(&amount)
                {
                    return Ok(TriggerSpec::ConditionQualified {
                        trigger: Box::new(trigger),
                        condition: crate::cards::builders::PredicateAst::ValueComparison {
                            left: crate::effect::Value::EventValue(
                                crate::effect::EventValueSpec::Amount,
                            ),
                            operator,
                            right: crate::effect::Value::Fixed(threshold),
                        },
                        surface: format!("the damage is {}", amount_words.join(" ")),
                    });
                }
                return Ok(trigger);
            }
            // A self-name subject ("Lu Xun deals damage to an opponent")
            // yields no source filter; keep the recipient instead of
            // falling through to the recipient-less ThisDealsDamage.
            if let Some(player) = parse_trigger_subject_player_filter(&target_words)
                && parse_damage_source_trigger_filter_lexed(subject_tokens)?.is_none()
            {
                return Ok(TriggerSpec::ThisDealsDamageToPlayer {
                    player,
                    amount: None,
                });
            }
            // "deals noncombat damage to a creature equal to that creature's
            // toughness" (Taii Wakeen): event qualifications on the ordinary
            // object-damage trigger.
            let noncombat_only = amount_words.as_slice() == ["noncombat"];
            let toughness_stripped = [
                &["equal", "to", "that", "creatures", "toughness"][..],
                &["equal", "to", "that", "creature's", "toughness"][..],
                &["equal", "to", "that", "creature", "s", "toughness"][..],
                &["equal", "to", "its", "toughness"][..],
            ]
            .iter()
            .find_map(|phrase| {
                crate::grammar::primitives::strip_lexed_suffix_phrase(&target_tokens, phrase)
            });
            let amount_equals_target_toughness = toughness_stripped.is_some();
            if noncombat_only || amount_equals_target_toughness {
                let qualified_target_tokens =
                    toughness_stripped.unwrap_or(target_tokens.as_slice());
                if let Ok(mut target) = parse_object_filter_lexed(
                    strip_leading_one_or_more_lexed(qualified_target_tokens),
                    false,
                ) && let Some((source, source_surface)) =
                    parse_damage_source_trigger_filter_lexed(subject_tokens)?
                {
                    target.set_union_one_or_more(target_one_or_more);
                    if noncombat_only {
                        // The "noncombat" damage qualifier.
                        crate::word_claims::claim_words(&amount_words);
                    }
                    return Ok(TriggerSpec::DealsDamageTo {
                        source,
                        target,
                        source_surface,
                        recipient_is_source_target: false,
                        noncombat_only,
                        amount_equals_target_toughness,
                    });
                }
            }
            if let Ok(mut target) =
                parse_object_filter_lexed(strip_leading_one_or_more_lexed(&target_tokens), false)
                && let Some((source, source_surface)) =
                    parse_damage_source_trigger_filter_lexed(subject_tokens)?
            {
                target.set_union_one_or_more(target_one_or_more);
                return Ok(TriggerSpec::DealsDamageTo {
                    source,
                    target,
                    source_surface,
                    recipient_is_source_target: false,
                    noncombat_only: false,
                    amount_equals_target_toughness: false,
                });
            }
            if let Ok(mut target) =
                parse_object_filter_lexed(strip_leading_one_or_more_lexed(&target_tokens), false)
                && parse_damage_source_trigger_filter_lexed(subject_tokens)?.is_none()
            {
                target.set_union_one_or_more(target_one_or_more);
                return Ok(TriggerSpec::ThisDealsDamageTo(target));
            }
        }
        // "<source> deals damage": the bare event, verb and noun read here.
        if tokens[deals_idx + 1..]
            .iter()
            .filter(|token| token.as_word().is_some())
            .all(|token| token.parser_text() == "damage")
        {
            crate::word_claims::claim_tokens(&tokens[deals_idx..]);
        }
        return Ok(
            match parse_damage_source_trigger_filter_lexed(subject_tokens)? {
                Some((source, source_surface)) => TriggerSpec::DealsDamage {
                    source,
                    source_surface,
                },
                None => TriggerSpec::ThisDealsDamage,
            },
        );
    }

    if let Some(trigger) = qualified_player_events::parse(tokens)? { return Ok(trigger); }
    if let Some(trigger) = life_change_triggers::parse_life_change_trigger(tokens) {
        return Ok(trigger);
    }

    if trigger_pattern_accepts(&words, YOU_GAIN_LIFE_TRIGGER_PATTERN) {
        return Ok(TriggerSpec::YouGainLife);
    }

    if words.len() >= 6
        && trigger_pattern_accepts(&words, DURING_YOUR_TURN_TRIGGER_SUFFIX)
        && trigger_pattern_accepts(&words[..words.len() - 3], YOU_GAIN_LIFE_PREFIX_PATTERN)
    {
        return Ok(TriggerSpec::YouGainLifeDuringTurn(PlayerFilter::You));
    }

    if let Some(amount) = trigger_grammar::parse_opponents_each_lose_exact_life_words(&words) {
        return Ok(TriggerSpec::OpponentsEachLoseExactLife { amount });
    }

    if let Some(clause) = trigger_grammar::parse_players_lose_life_one_or_more_clause(tokens) {
        return Ok(TriggerSpec::PlayersLoseLifeOneOrMore(clause.player));
    }

    if trigger_pattern_accepts(&words, LOSE_LIFE_TRIGGER_SUFFIX) {
        let subject = &words[..words.len().saturating_sub(2)];
        if let Some(player) = parse_trigger_subject_player_filter(subject) {
            return Ok(TriggerSpec::PlayerLosesLife(player));
        }
    }

    if trigger_pattern_accepts(&words, LOSE_GAME_TRIGGER_SUFFIX) {
        let subject = &words[..words.len().saturating_sub(3)];
        if let Some(player) = parse_trigger_subject_player_filter(subject) {
            return Ok(TriggerSpec::PlayerLosesGame(player));
        }
    }

    if words.len() >= 5
        && trigger_pattern_accepts(&words, DURING_YOUR_TURN_TRIGGER_SUFFIX)
        && trigger_pattern_accepts(&words[..words.len() - 3], LOSE_LIFE_TRIGGER_SUFFIX)
    {
        let subject = &words[..words.len() - 5];
        if let Some(player) = parse_trigger_subject_player_filter(subject) {
            return Ok(TriggerSpec::PlayerLosesLifeDuringTurn {
                player,
                during_turn: PlayerFilter::You,
            });
        }
    }

    if let Some(draw_word_idx) = trigger_atom_word(&words, TriggerClauseAtom::Draw) {
        let subject = &words[..draw_word_idx];
        if let Some(player) = parse_trigger_subject_player_filter(subject) {
            let tail = &words[draw_word_idx + 1..];
            if let Some(during_turn) =
                trigger_grammar::parse_not_during_turn_draw_suffix_words(tail)
            {
                // A full-slice parse of the tail: verb and suffix are read.
                crate::word_claims::claim_words(&words[draw_word_idx..]);
                return Ok(TriggerSpec::PlayerDrawsCardNotDuringTurn {
                    player,
                    during_turn,
                });
            }
            // "draws a card except during their draw step": every draw in
            // the drawer's own draw step is excluded (not only the first).
            if matches!(
                tail,
                ["a", "card", "except", "during", "their" | "your" | "his" | "her", "draw", "step"]
                    | ["a", "card", "except", "during", "their" | "your", "own", "draw", "step"]
            ) {
                crate::word_claims::claim_words(&words[draw_word_idx..]);
                return Ok(TriggerSpec::PlayerDrawsCardOutsideOwnDrawStep(player));
            }
            if has_draw_except_first_in_draw_step_pattern(tail) {
                // The surface sequences are the whole tail when the lengths
                // agree ("a card except the first one/card <player> draw(s) in
                // [each of] <their> draw step(s)").
                if matches!(tail.len(), 12 | 14) {
                    crate::word_claims::claim_words(&words[draw_word_idx..]);
                }
                return Ok(TriggerSpec::PlayerDrawsCardExceptFirstInDrawStep(player));
            }
            // Characteristics of the drawn card qualify the draw event;
            // they are checked now, rather than again when the trigger resolves.
            if tail.starts_with(&["a", "card", "with"])
                && let Some(draw_token_idx) = trigger_word_token_start(tokens, draw_word_idx)
                && let Ok(filter) = crate::object_filters::parse_object_filter(
                    &tokens[draw_token_idx + 1..], false,
                )
            {
                // The draw verb; the drawn-card filter read the rest.
                crate::word_claims::claim_words(&words[draw_word_idx..=draw_word_idx]);
                return Ok(TriggerSpec::ConditionQualified {
                    trigger: Box::new(TriggerSpec::PlayerDrawsCard(player)),
                    condition: crate::cards::builders::PredicateAst::TaggedMatches(
                        crate::tag::CompilerReferenceTag::Triggering.bind(), filter,
                    ),
                    surface: tail[2..].join(" "),
                });
            }
            let card_numbers = parse_draw_numbers_each_turn(tail);
            // "a player draws their second card during their turn" (The
            // Council of Four): only the active player's own draws count.
            let player = if matches!(player, PlayerFilter::Any)
                && tail.ends_with(&["during", "their", "turn"])
            {
                PlayerFilter::Active
            } else {
                player
            };
            if !card_numbers.is_empty() {
                crate::word_claims::claim_words(&words[draw_word_idx..=draw_word_idx]);
            }
            match card_numbers.as_slice() {
                [card_number] => {
                    return Ok(TriggerSpec::PlayerDrawsNthCardEachTurn {
                        player,
                        card_number: *card_number,
                    });
                }
                [_, _, ..] => {
                    return Ok(TriggerSpec::PlayerDrawsNumberedCardsEachTurn {
                        player,
                        card_numbers,
                    });
                }
                _ => {}
            }
        }
    }

    if trigger_pattern_accepts(&words, DRAW_A_CARD_TRIGGER_SUFFIX) {
        let subject = &words[..words.len().saturating_sub(3)];
        if trigger_pattern_accepts(subject, YOU_DRAW_CARD_TRIGGER_SUBJECT_PATTERN) {
            return Ok(TriggerSpec::YouDrawCard);
        }
        if let Some(player) = parse_trigger_subject_player_filter(subject) {
            return Ok(TriggerSpec::PlayerDrawsCard(player));
        }
    }

    if trigger_pattern_accepts(&words, OPPONENT_EFFECT_DISCARDS_THIS_CARD_TRIGGER_PATTERN) {
        return Ok(TriggerSpec::PlayerDiscardsCard {
            player: PlayerFilter::You,
            filter: Some(ObjectFilter::source()),
            cause_controller: Some(PlayerFilter::Opponent),
            effect_like_only: true,
            one_or_more: false,
        });
    }

    if let Some(discard_word_idx) = trigger_atom_word(&words, TriggerClauseAtom::Discard)
        && let Some(discard_token_idx) = trigger_word_token_start(tokens, discard_word_idx)
    {
        let subject_words = &words[..discard_word_idx];
        if let Some(player) = parse_trigger_subject_player_filter(subject_words)
            && let Ok(filter) =
                parse_discard_trigger_card_filter(&tokens[discard_token_idx + 1..], &words)
        {
            let tail_words = ActivationRestrictionCompatWords::new(
                tokens.get(discard_token_idx + 1..).unwrap_or_default(),
            )
            .to_word_refs();
            let one_or_more = trigger_grammar::find_trigger_surface_window(
                &tail_words,
                3,
                ONE_OR_MORE_QUANTIFIER_PATTERN,
            )
            .is_some();
            crate::word_claims::claim_words(&words[discard_word_idx..=discard_word_idx]);
            return Ok(TriggerSpec::PlayerDiscardsCard {
                player,
                filter,
                cause_controller: None,
                effect_like_only: false,
                one_or_more,
            });
        }
    }

    if let Some(reveal_word_idx) = trigger_atom_word(&words, TriggerClauseAtom::Reveal)
        && let Some(player) = parse_trigger_subject_player_filter(&words[..reveal_word_idx])
    {
        let mut tail_tokens = trim_commas(
            &tokens
                [trigger_word_token_start(tokens, reveal_word_idx + 1).unwrap_or(tokens.len())..],
        );
        let tail_view = ActivationRestrictionCompatWords::new(&tail_tokens);
        let tail_words = tail_view.to_word_refs();
        let from_source = trigger_pattern_accepts(&tail_words, THIS_WAY_REVEAL_TAIL_PATTERN);
        let mut this_way_tokens = Vec::new();
        if from_source {
            let cutoff = trigger_word_token_start(&tail_tokens, tail_words.len().saturating_sub(2))
                .unwrap_or(tail_tokens.len());
            this_way_tokens = tail_tokens[cutoff..].to_vec();
            tail_tokens = trim_commas(&tail_tokens[..cutoff]);
        }
        if !tail_tokens.is_empty()
            && let Ok(mut filter) = parse_object_filter_lexed(&tail_tokens, false)
        {
            // The reveal verb and its "this way" result tail.
            crate::word_claims::claim_words(&words[reveal_word_idx..=reveal_word_idx]);
            crate::word_claims::claim_tokens(&this_way_tokens);
            filter.zone = None;
            return Ok(TriggerSpec::PlayerRevealsCard {
                player,
                filter,
                from_source,
                first_draw_pair: None,
            });
        }
    }

    if let Some(sacrifice_word_idx) = trigger_atom_word(&words, TriggerClauseAtom::Sacrifice)
        && let Some(sacrifice_token_idx) = trigger_word_token_start(tokens, sacrifice_word_idx)
    {
        let subject_words = &words[..sacrifice_word_idx];
        if let Some(player) = parse_trigger_subject_player_filter(subject_words) {
            crate::word_claims::claim_words(&words[sacrifice_word_idx..=sacrifice_word_idx]);
            let mut filter_tokens = &tokens[sacrifice_token_idx + 1..];
            // "Whenever you sacrifice a permanent during your turn" (Tolls of
            // War): the turn restriction qualifies the event.
            let during_your_turn = if let Some(without_turn) =
                crate::grammar::primitives::strip_lexed_suffix_phrase(
                    filter_tokens,
                    &["during", "your", "turn"],
                ) {
                filter_tokens = without_turn;
                true
            } else {
                false
            };
            let qualify = |trigger: TriggerSpec| -> TriggerSpec {
                if during_your_turn {
                    TriggerSpec::ConditionQualified {
                        trigger: Box::new(trigger),
                        condition: crate::cards::builders::PredicateAst::YourTurn,
                        surface: "during your turn".to_string(),
                    }
                } else {
                    trigger
                }
            };
            let filter_word_view = ActivationRestrictionCompatWords::new(filter_tokens);
            let filter_words = filter_word_view.to_word_refs();
            let one_or_more = trigger_grammar::find_trigger_surface_window(
                &filter_words,
                3,
                ONE_OR_MORE_QUANTIFIER_PATTERN,
            )
            .is_some();
            let mut other = false;
            if filter_tokens.first().is_some_and(|token| {
                token_matches_clause_shape(token, OTHER_OR_ANOTHER_EXACT_PATTERN)
            }) {
                other = true;
                filter_tokens = &filter_tokens[1..];
            }

            // "you sacrifice Kingpin or another creature": the source and
            // the other objects are distinct matcher branches.
            if !other
                && let Some((source_filter, other_filter)) =
                    parse_source_or_another_trigger_subject_filters(filter_tokens)
            {
                // "another" is the other branch's `other` exclusion.
                if let Some(another) =
                    filter_tokens.iter().position(|token| token.as_word() == Some("another"))
                {
                    crate::word_claims::claim_tokens(&filter_tokens[another..=another]);
                }
                return Ok(qualify(TriggerSpec::Either(
                    Box::new(TriggerSpec::PlayerSacrifices {
                        player: player.clone(),
                        filter: source_filter,
                        one_or_more,
                    }),
                    Box::new(TriggerSpec::PlayerSacrifices {
                        player,
                        filter: other_filter,
                        one_or_more,
                    }),
                )));
            }
            let filter = if filter_tokens.is_empty() {
                let mut filter = ObjectFilter::permanent();
                if other {
                    filter.other = true;
                }
                filter
            } else if filter_tokens
                .first()
                .is_some_and(|token| token_matches_clause_shape(token, THIS_OR_IT_PATTERN))
            {
                let filter_word_view = ActivationRestrictionCompatWords::new(filter_tokens);
                let filter_words = filter_word_view.to_word_refs();
                let mut filter = ObjectFilter::source();
                let is_artifact =
                    trigger_pattern_accepts(&filter_words, SOURCE_ARTIFACT_WORD_PATTERN);
                let is_creature =
                    trigger_pattern_accepts(&filter_words, SOURCE_CREATURE_WORD_PATTERN);
                let is_enchantment =
                    trigger_pattern_accepts(&filter_words, SOURCE_ENCHANTMENT_WORD_PATTERN);
                let is_land = trigger_pattern_accepts(&filter_words, SOURCE_LAND_WORD_PATTERN);
                let is_planeswalker =
                    trigger_pattern_accepts(&filter_words, SOURCE_PLANESWALKER_WORD_PATTERN);
                if is_artifact {
                    filter = filter.with_type(CardType::Artifact);
                } else if is_creature {
                    filter = filter.with_type(CardType::Creature);
                } else if is_enchantment {
                    filter = filter.with_type(CardType::Enchantment);
                } else if is_land {
                    filter = filter.with_type(CardType::Land);
                } else if is_planeswalker {
                    filter = filter.with_type(CardType::Planeswalker);
                }
                // "this <noun>" / "it": the whole phrase names the source.
                if matches!(filter_words.as_slice(), ["it"] | ["this"])
                    || this_source_surface_for_words(&filter_words).is_some()
                {
                    crate::word_claims::claim_tokens(filter_tokens);
                }
                filter
            } else {
                parse_object_filter_lexed(filter_tokens, other).map_err(|_| {
                    CardTextError::ParseError(format!(
                        "unsupported sacrifice trigger filter (clause: '{}')",
                        words.join(" ")
                    ))
                })?
            };
            return Ok(qualify(TriggerSpec::PlayerSacrifices {
                player,
                filter,
                one_or_more,
            }));
        }
    }

    if let Some(roll_word_idx) = trigger_atom_word(&words, TriggerClauseAtom::Roll) {
        let subject_words = &words[..roll_word_idx];
        let result_words = &words[roll_word_idx + 1..];
        if let Some(player) = parse_trigger_subject_player_filter(subject_words) {
            use crate::grammar::trigger_clauses::RollResultShape;
            let roll_result = trigger_grammar::parse_roll_result_words(result_words);
            if roll_result.is_some() {
                // The "roll" verb the result shape hangs off.
                crate::word_claims::claim_words(&words[roll_word_idx..=roll_word_idx]);
            }
            match roll_result {
                Some(RollResultShape::Natural(result)) => {
                    let result = i32::try_from(result).map_err(|_|CardTextError::ParseError("die result exceeds supported representation".into()))?;
                    return Ok(TriggerSpec::PlayerRollsResultMatching { player, result: crate::filter::Comparison::Equal(result), natural: true });
                }
                Some(RollResultShape::AtLeast(result)) => {
                    let result = i32::try_from(result).map_err(|_|CardTextError::ParseError("die result exceeds supported representation".into()))?;
                    return Ok(TriggerSpec::PlayerRollsResultMatching { player, result: crate::filter::Comparison::GreaterThanOrEqual(result), natural: false });
                }
                Some(RollResultShape::Either(left,right)) => {
                    let results = [left,right].into_iter().map(i32::try_from).collect::<Result<Vec<_>,_>>()
                        .map_err(|_|CardTextError::ParseError("die result exceeds supported representation".into()))?;
                    return Ok(TriggerSpec::PlayerRollsResultMatching { player, result: crate::filter::Comparison::OneOf(results.into()), natural: false });
                }
                Some(RollResultShape::Nth(ordinal)) => {
                    if (result_words.first() == Some(&"your")) != matches!(player, PlayerFilter::You) {
                        return Err(CardTextError::ParseError("die ordinal possessive does not match its rolling player".into()));
                    }
                    return Ok(TriggerSpec::PlayerRollsNthDie { player, ordinal });
                }
                Some(RollResultShape::PlanarDie) => return Ok(TriggerSpec::PlayerRollsPlanarDie { player }),
                Some(RollResultShape::ToVisitAttractions) => {
                    return Ok(TriggerSpec::PlayerRollsToVisitAttractions { player });
                }
                Some(RollResultShape::HighestNatural) => {
                    return Ok(TriggerSpec::PlayerRollsHighestNaturalResult { player });
                }
                Some(RollResultShape::Fixed(result)) => {
                    return Ok(TriggerSpec::PlayerRollsResult { player, result });
                }
                Some(RollResultShape::UnspecifiedDie) => {
                    return Ok(TriggerSpec::PlayerRollsDie {
                        player,
                        one_or_more: false,
                    });
                }
                Some(RollResultShape::OneOrMoreDice) => {
                    return Ok(TriggerSpec::PlayerRollsDie {
                        player,
                        one_or_more: true,
                    });
                }
                None => {}
            }
        }
    }

    if let Some(result_idx) = crate::slice_primitives::select_position(&words, |word| {
        word.eq_ignore_ascii_case("win")
            || word.eq_ignore_ascii_case("wins")
            || word.eq_ignore_ascii_case("lose")
            || word.eq_ignore_ascii_case("loses")
    }) && crate::word_primitives::parse_sequence_complete(
        &words[result_idx + 1..],
        &["a", "coin", "flip"],
    ) && let Some(player) = parse_trigger_subject_player_filter(&words[..result_idx])
    {
        let won = words[result_idx].eq_ignore_ascii_case("win")
            || words[result_idx].eq_ignore_ascii_case("wins");
        // The flip result verb is the event read here.
        crate::word_claims::claim_word(words[result_idx]);
        return Ok(TriggerSpec::PlayerCoinFlipResult { player, won });
    }

    if trigger_pattern_accepts(
        &words,
        clause_shape!(exact & ["this", "creature", "enlists", "a", "creature"]),
    ) {
        return Ok(TriggerSpec::KeywordActionFromSource {
            action: crate::events::KeywordActionKind::Enlist,
            player: PlayerFilter::You,
        });
    }

    // "Manifest dread" is one indivisible keyword action. Keep this exact
    // two-word shape ahead of the generic final-word dispatch so an ordinary
    // manifest action can never satisfy a manifest-dread observer.
    if trigger_pattern_accepts(&words, YOU_MANIFEST_DREAD_TRIGGER_PATTERN) {
        return Ok(TriggerSpec::KeywordAction {
            action: crate::events::KeywordActionKind::ManifestDread,
            player: PlayerFilter::You,
            source_filter: None,
            during_your_turn: false,
        });
    }

    // Winning is part of the observed clash result, not a second independent
    // action. Route this surface through the same winner-aware matcher as
    // "you win a clash" so losing the clash can never satisfy the trigger.
    if trigger_pattern_accepts(&words, YOU_CLASH_AND_WIN_TRIGGER_PATTERN) {
        return Ok(TriggerSpec::WinsClash {
            player: PlayerFilter::You,
            surface: ironsmith_core::ClashWinTriggerSurface::ClashAndWin,
        });
    }

    // "Whenever this creature becomes saddled" (Stubborn Burrowfiend) watches
    // the permanent becoming saddled (CR 702.171b), not this creature
    // saddling another Mount.
    if let [subject @ .., "becomes", crate::keyword_forms::SADDLED] = words.as_slice()
        && is_source_reference_words(subject)
    {
        crate::word_claims::claim_words(&words[subject.len()..]);
        return Ok(TriggerSpec::KeywordActionFromSource {
            action: crate::events::KeywordActionKind::BecomeSaddled,
            player: PlayerFilter::You,
        });
    }

    // "Whenever you place a sticker" (Wee Champion): any sticker kind, on
    // any recipient.
    if let [subject @ .., "place" | "places" | "put" | "puts", "a", "sticker"] = words.as_slice()
        && let Some(player) = parse_trigger_subject_player_filter(subject)
    {
        crate::word_claims::claim_words(&words[subject.len()..]);
        return Ok(TriggerSpec::KeywordAction {
            action: crate::events::KeywordActionKind::Sticker,
            player,
            source_filter: None,
            during_your_turn: false,
        });
    }
    if let [subject @ .., "collect" | "collects", "evidence"] = words.as_slice()
        && let Some(player) = parse_trigger_subject_player_filter(subject)
    {
        crate::word_claims::claim_words(&words[subject.len()..]);
        return Ok(TriggerSpec::KeywordAction {
            action: crate::events::KeywordActionKind::CollectEvidence,
            player,
            source_filter: None,
            during_your_turn: false,
        });
    }
    // "Whenever a land's ability causes you to add one or more mana of the
    // chosen color" (Caged Sun): your land's mana production that includes
    // the color chosen for this source.
    if let [
        "a",
        "land's" | "lands",
        "ability",
        "causes",
        "you",
        "to",
        "add",
        "one",
        "or",
        "more",
        "mana",
        "of",
        "the",
        "chosen",
        "color",
    ] = words.as_slice()
    {
        crate::word_claims::claim_words(&words);
        return Ok(TriggerSpec::ConditionQualified {
            trigger: Box::new(TriggerSpec::PlayerAddsManaFromSource {
                player: PlayerFilter::You,
                filter: ObjectFilter::land(),
            }),
            condition: crate::cards::builders::PredicateAst::TurnHistory(
                crate::cards::builders::TurnHistoryPredicateAst::TriggeringManaIncludesSourceChosenColor,
            ),
            surface: "a land's ability causes you to add one or more mana of the chosen color"
                .to_string(),
        });
    }
    // "Whenever you solve a Case" (Case File Auditor): CR 719.4.
    if let [subject @ .., "solve" | "solves", "a", "case"] = words.as_slice()
        && let Some(player) = parse_trigger_subject_player_filter(subject)
    {
        crate::word_claims::claim_words(&words[subject.len()..]);
        return Ok(TriggerSpec::KeywordAction {
            action: crate::events::KeywordActionKind::SolveCase,
            player,
            source_filter: None,
            during_your_turn: false,
        });
    }
    // "Whenever you foretell a card" (Dream Devourer): CR 702.143a.
    if let [subject @ .., "foretell" | "foretells", "a", "card"] = words.as_slice()
        && let Some(player) = parse_trigger_subject_player_filter(subject)
    {
        crate::word_claims::claim_words(&words[subject.len()..]);
        return Ok(TriggerSpec::KeywordAction {
            action: crate::events::KeywordActionKind::Foretell,
            player,
            source_filter: None,
            during_your_turn: false,
        });
    }
    if let Some(last_word) = words.last().copied()
        && let Some(action) = crate::events::KeywordActionKind::from_trigger_word(last_word)
    {
        let subject = &words[..words.len().saturating_sub(1)];
        // The keyword-action verb ending the clause ("you scry").
        let claim_action = || crate::word_claims::claim_words(&words[words.len() - 1..]);
        if is_source_reference_words(subject) {
            claim_action();
            return Ok(TriggerSpec::KeywordActionFromSource {
                action,
                player: PlayerFilter::You,
            });
        }
        if subject.len() > 2 && is_source_reference_words(&subject[..2]) {
            let trailing_ok = subject[2..].iter().all(|word| {
                trigger_word_accepts_pattern(word, SOURCE_KEYWORD_ACTION_TRAILING_WORD_PATTERN)
            });
            if trailing_ok {
                claim_action();
                crate::word_claims::claim_words(&subject[2..]);
                return Ok(TriggerSpec::KeywordActionFromSource {
                    action,
                    player: PlayerFilter::You,
                });
            }
        }
        if let Some(player) = parse_trigger_subject_player_filter(subject) {
            claim_action();
            return Ok(TriggerSpec::KeywordAction {
                action,
                player,
                source_filter: None,
                during_your_turn: false,
            });
        }
    }

    // "Whenever you visit an Attraction" (Motion Sickness): the visit keyword
    // action of the rolling player (CR 701.51).
    if let [subject @ .., "visit" | "visits", "an" | "a", "attraction"] = words.as_slice()
        && let Some(player) = parse_trigger_subject_player_filter(subject)
    {
        crate::word_claims::claim_words(&words[subject.len()..]);
        return Ok(TriggerSpec::KeywordAction {
            action: crate::events::KeywordActionKind::VisitAttraction,
            player,
            source_filter: None,
            during_your_turn: false,
        });
    }
    if trigger_pattern_accepts(&words, YOU_OPEN_ATTRACTION_TRIGGER_PATTERN) {
        return Ok(TriggerSpec::KeywordAction {
            action: crate::events::KeywordActionKind::OpenAttraction,
            player: PlayerFilter::You,
            source_filter: None,
            during_your_turn: false,
        });
    }

    if trigger_pattern_accepts(&words, YOU_CLAIM_ATTRACTION_PRIZE_TRIGGER_PATTERN) {
        return Ok(TriggerSpec::KeywordAction {
            action: crate::events::KeywordActionKind::ClaimAttractionPrize,
            player: PlayerFilter::You,
            source_filter: None,
            during_your_turn: false,
        });
    }

    if let Some(exploit_word_idx) =
        trigger_keyword_action_word(&words, crate::events::KeywordActionKind::Exploit)
    {
        let subject_words = &words[..exploit_word_idx];
        let tail_words = &words[exploit_word_idx + 1..];
        if !is_source_reference_words(subject_words) {
            let subject_end = word_view
                .token_index_after_words(exploit_word_idx)
                .unwrap_or(exploit_word_idx);
            let tail_start = word_view
                .token_index_after_words(exploit_word_idx + 1)
                .unwrap_or(tokens.len());
            let tail_tokens = tokens.get(tail_start..).unwrap_or_default();
            let object_filter = if tail_words.is_empty()
                || trigger_pattern_accepts(tail_words, EXPLOIT_CREATURE_TAIL_PATTERN)
            {
                None
            } else {
                Some(parse_object_filter_lexed(tail_tokens, false).map_err(|_| {
                    CardTextError::ParseError(format!(
                        "unsupported exploit object filter in trigger clause (clause: '{}')",
                        words.join(" ")
                    ))
                })?)
            };
            let subject_tokens = &tokens[..subject_end];
            if let Some(filter) = parse_trigger_subject_filter_lexed(subject_tokens)? {
                // The keyword-action verb; a bare "a creature" tail is the
                // exploited object of any kind.
                crate::word_claims::claim_words(&words[exploit_word_idx..=exploit_word_idx]);
                if object_filter.is_none() {
                    crate::word_claims::claim_words(tail_words);
                }
                return Ok(match object_filter {
                    Some(object_filter) => TriggerSpec::KeywordActionTaggedObject {
                        action: crate::events::KeywordActionKind::Exploit,
                        player: PlayerFilter::Any,
                        source_filter: filter,
                        object_tag: crate::tag::CompilerReferenceTag::Exploited.bind(),
                        object_filter,
                        during_your_main_phase: false,
                    },
                    None => TriggerSpec::KeywordAction {
                        action: crate::events::KeywordActionKind::Exploit,
                        player: PlayerFilter::Any,
                        source_filter: Some(filter),
                        during_your_turn: false,
                    },
                });
            }
        }
    }

    // "Whenever <creature> mentors a creature": the mentor ability's
    // keyword-action event names the creature that got the counter (CR
    // 702.134), so "that creature" in the effect binds to it.
    if let Some(mentor_word_idx) =
        trigger_keyword_action_word(&words, crate::events::KeywordActionKind::Mentor)
        && mentor_word_idx > 0
        && mentor_word_idx + 1 < words.len()
    {
        let subject_words = &words[..mentor_word_idx];
        let subject_end = word_view
            .token_index_after_words(mentor_word_idx)
            .unwrap_or(mentor_word_idx);
        let source_filter = if is_source_reference_words(subject_words) {
            Some(ObjectFilter::source())
        } else {
            parse_trigger_subject_filter_lexed(&tokens[..subject_end])?
        };
        if let Some(source_filter) = source_filter {
            let tail_start = word_view
                .token_index_after_words(mentor_word_idx + 1)
                .unwrap_or(tokens.len());
            let tail_tokens = trim_commas(tokens.get(tail_start..).unwrap_or_default());
            let object_filter = parse_object_filter_lexed(&tail_tokens, false).map_err(|_| {
                CardTextError::ParseError(format!(
                    "unsupported mentor object filter in trigger clause (clause: '{}')",
                    words.join(" ")
                ))
            })?;
            crate::word_claims::claim_words(&words[mentor_word_idx..=mentor_word_idx]);
            return Ok(TriggerSpec::KeywordActionTaggedObject {
                action: crate::events::KeywordActionKind::Mentor,
                player: PlayerFilter::Any,
                source_filter,
                object_tag: crate::tag::CompilerReferenceTag::It.bind(),
                object_filter,
                during_your_main_phase: false,
            });
        }
    }

    if trigger_pattern_accepts(&words, THIS_EXPLOITS_TRIGGER_PATTERN) {
        crate::word_claims::claim_words(&words);
        return Ok(TriggerSpec::KeywordActionFromSource {
            action: crate::events::KeywordActionKind::Exploit,
            player: PlayerFilter::You,
        });
    }

    if trigger_pattern_accepts(&words, YOU_COMPLETE_DUNGEON_TRIGGER_PATTERN) {
        return Ok(TriggerSpec::KeywordAction {
            action: crate::events::KeywordActionKind::CompleteDungeon,
            player: PlayerFilter::You,
            source_filter: None,
            during_your_turn: false,
        });
    }

    if trigger_pattern_accepts(&words, WINS_CLASH_TRIGGER_SUFFIX_PATTERN) {
        let subject = &words[..words.len().saturating_sub(3)];
        if let Some(player) = parse_trigger_subject_player_filter(subject) {
            return Ok(TriggerSpec::WinsClash {
                player,
                surface: ironsmith_core::ClashWinTriggerSurface::WinAClash,
            });
        }
    }

    if let Some(counter_word_idx) = trigger_atom_word(&words, TriggerClauseAtom::Counter)
        && trigger_pattern_accepts(&words[counter_word_idx..], PASSIVE_COUNTER_PUT_TAIL_PATTERN)
    {
        let one_or_more = trigger_pattern_accepts(&words, ONE_OR_MORE_PREFIX_PATTERN);
        let descriptor_token_end =
            trigger_word_token_start(tokens, counter_word_idx).unwrap_or(tokens.len());
        let counter_descriptor_tokens = &tokens[..(descriptor_token_end + 1)];
        let counter_type = parse_counter_type_from_tokens(counter_descriptor_tokens);

        let object_word_start = counter_word_idx + 4;
        let object_tokens = trigger_counter_recipient_tokens(tokens, object_word_start, &words)?;
        let (object_tokens, include_players) = split_counter_recipient_or_player(&object_tokens);
        let one_or_more_objects = subject_starts_one_or_more(
            &ActivationRestrictionCompatWords::new(object_tokens).to_word_refs(),
        );
        let filter = parse_object_filter_lexed(object_tokens, false).map_err(|_| {
            CardTextError::ParseError(format!(
                "unsupported counter recipient filter in trigger clause (clause: '{}')",
                words.join(" ")
            ))
        })?;
        // "counter(s) is/are put on/onto": the passive event verb.
        crate::word_claims::claim_words(&words[counter_word_idx..counter_word_idx + 4]);

        let ordinal_word_idx = words[..counter_word_idx]
            .iter()
            .position(|word| ironsmith_core::parse_ordinal_word(word).is_some());
        let counter_number = ordinal_word_idx
            .and_then(|idx| ironsmith_core::parse_ordinal_word(words[idx]));
        if !include_players
            && let (Some(counter_number), Some(counter_type)) = (counter_number, counter_type)
        {
            // "the <ordinal> <kind> counter": the ordinal is the event's
            // crossing counter number.
            if let Some(idx) = ordinal_word_idx {
                crate::word_claims::claim_words(&words[idx..=idx]);
            }
            return Ok(TriggerSpec::NthCounterPutOn {
                filter,
                counter_type,
                counter_number,
            });
        }

        return Ok(TriggerSpec::CounterPutOn {
            cause_designation: None,
            filter,
            activation_label: None,
            counter_type,
            source_controller: None,
            one_or_more,
            include_players,
            one_or_more_objects,
        });
    }

    if let Some(attacks_word_idx) = trigger_atom_word(&words, TriggerClauseAtom::Attack) {
        let tail_words = &words[attacks_word_idx + 1..];
        if tail_words.first() == Some(&"while")
            && matches!(words.first(), Some(&"this") | Some(&"it"))
        {
            let predicate_word_idx = attacks_word_idx + 2;
            let predicate_token_idx =
                trigger_word_token_start(tokens, predicate_word_idx).unwrap_or(tokens.len());
            let predicate_tokens = trim_edge_punctuation(&tokens[predicate_token_idx..]);
            if let PredicateAst::Player(PlayerPredicateAst::PlayerControls {
                player: PlayerAst::You,
                filter,
            }) = crate::grammar::structure::parse_predicate_with_grammar_entrypoint_lexed(
                &predicate_tokens,
            )? {
                // "this creature attacks while ...": the source, its attack
                // and the qualifying "while" (the predicate reads itself).
                crate::word_claims::claim_words(&words[..=attacks_word_idx + 1]);
                return Ok(TriggerSpec::ThisAttacksWhileYouControl(filter));
            }
        }
        // "one or more creatures an opponent controls attack you and aren't
        // blocked" (Coveted Jewel): one grouped event per attacking player.
        let (attacks_you, unblocked_tail) = match tail_words.split_first() {
            Some((&"you", rest)) => (true, rest),
            _ => (false, tail_words),
        };
        if matches!(
            unblocked_tail,
            ["and", "arent" | "aren't", "blocked"] | ["and", "are", "not", "blocked"]
        ) {
            let attacks_token_idx =
                trigger_word_token_start(tokens, attacks_word_idx).unwrap_or(tokens.len());
            if let Some((1, subject_tokens)) =
                parse_leading_or_more_quantifier(&tokens[..attacks_token_idx])
                && let Some(mut filter) = parse_attack_trigger_subject_filter_lexed(subject_tokens)?
            {
                if attacks_you {
                    filter.attacking_player_or_planeswalker_controlled_by = Some(PlayerFilter::You);
                    filter.targets_only_player = Some(PlayerFilter::You);
                }
                crate::word_claims::claim_words(&words[attacks_word_idx..]);
                return Ok(TriggerSpec::AttacksAndIsntBlockedOneOrMore(filter));
            }
        }
        // "Whenever this creature attacks a player and isn't blocked" (Master
        // of Cruelties): only an attack on a player, never a planeswalker or
        // battle; "that player" is the attacked player.
        if let ["a", "player", unblocked_tail @ ..] = tail_words
            && trigger_pattern_accepts(unblocked_tail, ATTACKS_AND_IS_NOT_BLOCKED_TAIL_PATTERN)
        {
            let attacks_token_idx =
                trigger_word_token_start(tokens, attacks_word_idx).unwrap_or(tokens.len());
            let subject_tokens = &tokens[..attacks_token_idx];
            let mut filter = match parse_attack_trigger_subject_filter_lexed(subject_tokens)? {
                Some(filter) => filter,
                None => source_reference_surface_for_trigger_subject(subject_tokens)
                    .map(ObjectFilter::source_with_surface)
                    .unwrap_or_else(ObjectFilter::source),
            };
            filter.attacking_player_or_planeswalker_controlled_by = Some(PlayerFilter::Any);
            filter.attacking_player_only = true;
            crate::word_claims::claim_words(&words[attacks_word_idx..]);
            return Ok(TriggerSpec::AttacksAndIsntBlocked(filter));
        }
        if trigger_pattern_accepts(tail_words, ATTACKS_AND_IS_NOT_BLOCKED_TAIL_PATTERN) {
            let attacks_token_idx =
                trigger_word_token_start(tokens, attacks_word_idx).unwrap_or(tokens.len());
            let subject_tokens = &tokens[..attacks_token_idx];
            let trigger = match parse_attack_trigger_subject_filter_lexed(subject_tokens)? {
                Some(filter) => TriggerSpec::AttacksAndIsntBlocked(filter),
                None => {
                    if is_source_reference_words(&words[..attacks_word_idx]) {
                        crate::word_claims::claim_tokens(subject_tokens);
                    }
                    TriggerSpec::ThisAttacksAndIsntBlocked
                }
            };
            crate::word_claims::claim_words(&words[attacks_word_idx..]);
            return Ok(trigger);
        }
    }

    // Per-block-pair power comparisons use CreatureBlockedEvent rather than
    // the aggregate "becomes blocked" event. Preserve both object filters so
    // runtime matching can compare the two event snapshots without treating
    // either creature as the ability source.
    if crate::word_primitives::parse_sequence_suffix(&words, &["with", "lesser", "power"]) {
        let relative_tail_word = words.len().saturating_sub(3);
        let relative_tail_token =
            trigger_word_token_start(tokens, relative_tail_word).unwrap_or(tokens.len());

        if let Some(becomes_word) =
            crate::word_primitives::parse_sequence_start(&words, &["becomes", "blocked", "by"])
        {
            let subject_end =
                trigger_word_token_start(tokens, becomes_word).unwrap_or(tokens.len());
            let blocker_start =
                trigger_word_token_start(tokens, becomes_word + 3).unwrap_or(tokens.len());
            if subject_end > 0
                && blocker_start < relative_tail_token
                && relative_tail_token <= tokens.len()
            {
                let blocked = parse_attack_trigger_subject_filter_lexed(&tokens[..subject_end])?
                    .unwrap_or_else(ObjectFilter::source);
                let blocker_tokens =
                    trim_edge_punctuation(&tokens[blocker_start..relative_tail_token]);
                let blocker = parse_object_filter_lexed(&blocker_tokens, false).map_err(|_| {
                    CardTextError::ParseError(format!(
                        "unsupported lesser-power blocker filter in trigger clause (clause: '{}')",
                        words.join(" ")
                    ))
                })?;
                // "becomes blocked by" and "with lesser power" were matched;
                // each filter read itself.
                crate::word_claims::claim_tokens(&tokens[subject_end..blocker_start]);
                crate::word_claims::claim_tokens(&tokens[relative_tail_token..]);
                return Ok(TriggerSpec::BecomesBlockedByObjectWithLesserPower { blocked, blocker });
            }
        }

        if let Some(blocks_word) = trigger_atom_word(&words, TriggerClauseAtom::Block) {
            let subject_end = trigger_word_token_start(tokens, blocks_word).unwrap_or(tokens.len());
            let blocked_start =
                trigger_word_token_start(tokens, blocks_word + 1).unwrap_or(tokens.len());
            if subject_end > 0
                && blocked_start < relative_tail_token
                && relative_tail_token <= tokens.len()
            {
                let blocker = parse_attack_trigger_subject_filter_lexed(&tokens[..subject_end])?
                    .unwrap_or_else(ObjectFilter::source);
                let blocked_tokens =
                    trim_edge_punctuation(&tokens[blocked_start..relative_tail_token]);
                let blocked =
                    parse_object_filter_lexed(&blocked_tokens, false).map_err(|_| {
                        CardTextError::ParseError(format!(
                            "unsupported lesser-power blocked-object filter in trigger clause (clause: '{}')",
                            words.join(" ")
                        ))
                    })?;
                // The block verb and "with lesser power" were matched; each
                // filter read itself.
                crate::word_claims::claim_tokens(&tokens[subject_end..blocked_start]);
                crate::word_claims::claim_tokens(&tokens[relative_tail_token..]);
                return Ok(TriggerSpec::BlocksObjectWithLesserPower { blocker, blocked });
            }
        }
    }

    if trigger_pattern_accepts(&words, THIS_BLOCKS_OR_BECOMES_BLOCKED_TRIGGER_PATTERN) {
        crate::word_claims::claim_words(&words);
        return Ok(TriggerSpec::Either(
            Box::new(TriggerSpec::ThisBlocks),
            Box::new(TriggerSpec::ThisBecomesBlocked),
        ));
    }

    if trigger_pattern_accepts(&words, THIS_BECOMES_BLOCKED_BY_TRIGGER_PREFIX)
        && let Some(by_idx) = trigger_atom_token(tokens, TriggerClauseAtom::By)
    {
        let raw_blocker_tokens = trim_commas(&tokens[by_idx + 1..]);
        let one_or_more = has_leading_one_or_more(&raw_blocker_tokens);
        let blocker_tokens = strip_leading_one_or_more_lexed(&raw_blocker_tokens);
        if !blocker_tokens.is_empty() {
            let mut blocker_filter =
                parse_object_filter_lexed(blocker_tokens, false).map_err(|_| {
                    CardTextError::ParseError(format!(
                        "unsupported blocking-object filter in trigger clause (clause: '{}')",
                        words.join(" ")
                    ))
                })?;
            preserve_trigger_filter_union_surface(&mut blocker_filter, blocker_tokens);
            blocker_filter.set_union_one_or_more(one_or_more);
            crate::word_claims::claim_tokens(&tokens[..=by_idx]);
            return Ok(TriggerSpec::ThisBecomesBlockedByObject(blocker_filter));
        }
    }

    if trigger_pattern_accepts(&words, THIS_BLOCKS_OR_BECOMES_BLOCKED_BY_TRIGGER_PREFIX)
        && let Some(by_idx) = trigger_atom_token(tokens, TriggerClauseAtom::By)
    {
        let raw_blocker_tokens = trim_commas(&tokens[by_idx + 1..]);
        let one_or_more = has_leading_one_or_more(&raw_blocker_tokens);
        let blocker_tokens = strip_leading_one_or_more_lexed(&raw_blocker_tokens);
        if !blocker_tokens.is_empty() {
            let mut blocker_filter =
                parse_object_filter_lexed(blocker_tokens, false).map_err(|_| {
                    CardTextError::ParseError(format!(
                        "unsupported blocking-object filter in trigger clause (clause: '{}')",
                        words.join(" ")
                    ))
                })?;
            preserve_trigger_filter_union_surface(&mut blocker_filter, blocker_tokens);
            blocker_filter.set_union_one_or_more(one_or_more);
            crate::word_claims::claim_tokens(&tokens[..=by_idx]);
            return Ok(TriggerSpec::Either(
                Box::new(TriggerSpec::ThisBlocksObject {
                    filter: blocker_filter.clone(),
                    min_blocked_objects: one_or_more.then_some(1),
                }),
                Box::new(TriggerSpec::ThisBecomesBlockedByObject(blocker_filter)),
            ));
        }
    }

    // "Whenever equipped creature becomes blocked by one or more colorless
    // creatures" (Hedron Blade): the aggregate "becomes blocked" event for a
    // non-source subject, gated on at least one matching blocker. ("this
    // creature becomes blocked by ..." is handled above; per-blocker "a
    // creature" wording and "N or more" counts are not claimed here.)
    if let Some(becomes_word) =
        crate::word_primitives::parse_sequence_start(&words, &["becomes", "blocked", "by"])
        && becomes_word > 0
        && !words[..becomes_word]
            .iter()
            .any(|word| matches!(*word, "block" | "blocks" | "or" | "and"))
    {
        let subject_end = trigger_word_token_start(tokens, becomes_word).unwrap_or(tokens.len());
        let blocker_start =
            trigger_word_token_start(tokens, becomes_word + 3).unwrap_or(tokens.len());
        if subject_end > 0 && blocker_start < tokens.len() {
            let raw_blocker_tokens = trim_commas(&tokens[blocker_start..]);
            if has_leading_one_or_more(&raw_blocker_tokens)
                && let Some(subject_filter) =
                    parse_attack_trigger_subject_filter_lexed(&tokens[..subject_end])?
            {
                let blocker_tokens = strip_leading_one_or_more_lexed(&raw_blocker_tokens);
                if !blocker_tokens.is_empty()
                    && let Ok(blocker_filter) = parse_object_filter_lexed(blocker_tokens, false)
                {
                    let blocker_words = crate::lexer::token_word_refs(blocker_tokens);
                    // No blocker is excluded: blockers are on the battlefield,
                    // never in a library.
                    let no_blocker = ObjectFilter::default().in_zone(Zone::Library);
                    return Ok(TriggerSpec::ConditionQualified {
                        trigger: Box::new(TriggerSpec::BecomesBlocked(subject_filter)),
                        condition: crate::cards::builders::PredicateAst::TurnHistory(
                            crate::cards::builders::TurnHistoryPredicateAst::TriggeringAttackerBlockers {
                                required: blocker_filter,
                                required_count: 1,
                                prohibited: no_blocker,
                            },
                        ),
                        surface: format!(
                            "it's blocked by one or more {}",
                            blocker_words.join(" ")
                        ),
                    });
                }
            }
        }
    }

    if trigger_pattern_accepts(&words, THIS_BLOCKS_PREFIX_PATTERN)
        && let Some(blocks_idx) = trigger_atom_token(tokens, TriggerClauseAtom::Block)
    {
        let raw_tail_tokens = trim_commas(&tokens[blocks_idx + 1..]);
        let (min_blocked_objects, tail_tokens) = parse_leading_or_more_quantifier(&raw_tail_tokens)
            .map(|(count, stripped)| (Some(count), stripped))
            .unwrap_or((None, raw_tail_tokens.as_slice()));
        if !tail_tokens.is_empty() && !token_slice_at_is(tail_tokens, 0, "or") {
            let mut blocked_filter =
                parse_object_filter_lexed(tail_tokens, false).map_err(|_| {
                    CardTextError::ParseError(format!(
                        "unsupported blocked-object filter in trigger clause (clause: '{}')",
                        words.join(" ")
                    ))
                })?;
            blocked_filter.set_union_one_or_more(min_blocked_objects.is_some());
            // "this creature blocks": the source subject and the block verb.
            crate::word_claims::claim_tokens(&tokens[..=blocks_idx]);
            return Ok(TriggerSpec::ThisBlocksObject {
                filter: blocked_filter,
                min_blocked_objects,
            });
        }
    }

    // "Whenever equipped creature blocks a creature" (Shield of the
    // Righteous): one trigger per blocking pair, binding the blocked creature
    // as "that creature".
    if let Some(blocks_word_idx) = trigger_atom_word(&words, TriggerClauseAtom::Block)
        && words.get(blocks_word_idx) == Some(&"blocks")
        && blocks_word_idx > 0
        && blocks_word_idx + 1 < words.len()
        && !matches!(words.get(blocks_word_idx + 1), Some(&"or"))
        && !words[blocks_word_idx + 1..]
            .iter()
            .any(|word| matches!(*word, "or" | "power" | "turn" | "combat"))
    {
        let subject_end = trigger_word_token_start(tokens, blocks_word_idx).unwrap_or(tokens.len());
        let blocked_start =
            trigger_word_token_start(tokens, blocks_word_idx + 1).unwrap_or(tokens.len());
        if subject_end > 0
            && blocked_start < tokens.len()
            && !has_leading_one_or_more(&tokens[..subject_end])
            && let Some(blocker) =
                parse_attack_trigger_subject_filter_lexed(&tokens[..subject_end])?
            && blocker.tagged_constraints.iter().any(|constraint| {
                constraint.relation == TaggedOpbjectRelation::IsTaggedObject
                    && matches!(constraint.tag.as_str(), "equipped" | "enchanted")
            })
        {
            let blocked_tokens = trim_edge_punctuation(&tokens[blocked_start..]);
            if let Ok(blocked) = parse_object_filter_lexed(&blocked_tokens, false) {
                crate::word_claims::claim_word(words[blocks_word_idx]);
                return Ok(TriggerSpec::BlocksObject { blocker, blocked });
            }
        }
    }

    if let Some(attacks_word_idx) = trigger_atom_word(&words, TriggerClauseAtom::Attack) {
        let subject_words = &words[..attacks_word_idx];
        let tail = &words[attacks_word_idx + 1..];
        // "Whenever a player attacks one of your opponents" (Breena, the
        // Demagogue): once for each opponent attacked (CR 508.1), so "that
        // opponent" is the defending player of that group.
        if matches!(tail, ["one", "of", "your", "opponents"]) {
            let attacks_token_idx =
                trigger_word_token_start(tokens, attacks_word_idx).unwrap_or(tokens.len());
            let subject_tokens = &tokens[..attacks_token_idx];
            if subject_words.first().is_some_and(|word| matches!(*word, "a" | "each" | "any"))
                && subject_words.last() == Some(&"player")
                && let Some(attacker) = trigger_subject_player_selector_lexed(subject_tokens)
            {
                // "attacks one of your opponents" is read whole here.
                crate::word_claims::claim_tokens(&tokens[attacks_token_idx..]);
                return Ok(TriggerSpec::PlayerAttacksTargetWithOneOrMore {
                    attacker,
                    target: ironsmith_core::AttackTargetRestriction::Player(PlayerFilter::Opponent),
                });
            }
        }
        if let Some(target) = parse_planeswalker_attacked_with_one_or_more_creatures_target(tail) {
            let attacks_token_idx =
                trigger_word_token_start(tokens, attacks_word_idx).unwrap_or(tokens.len());
            let subject_tokens = &tokens[..attacks_token_idx];
            if let Some(attacker) = trigger_subject_player_selector_lexed(subject_tokens) {
                crate::word_claims::claim_words(&words[attacks_word_idx..]);
                return Ok(TriggerSpec::PlayerAttacksTargetWithOneOrMore { attacker, target });
            }
        }
        if let Some(target) = parse_one_or_more_planeswalker_attack_target(tail) {
            let attacks_token_idx =
                trigger_word_token_start(tokens, attacks_word_idx).unwrap_or(tokens.len());
            let subject_tokens = &tokens[..attacks_token_idx];
            if let Some(attacker) = trigger_subject_player_selector_lexed(subject_tokens) {
                // The verb and the attack-target tail read into `target`.
                crate::word_claims::claim_words(&words[attacks_word_idx..]);
                return Ok(TriggerSpec::PlayerAttacksOneOrMore { attacker, target });
            }
        }
        let life_advantage_tail = non_article_word_refs(tail);
        if is_source_reference_words(subject_words)
            && let Some(attacked_player) =
                crate::grammar::shared_util::reference_shapes::parse_life_advantage_player(
                    &life_advantage_tail,
                )
        {
            let attacks_token_idx =
                trigger_word_token_start(tokens, attacks_word_idx).unwrap_or(tokens.len());
            let mut source = source_reference_surface_for_trigger_subject(&trim_edge_punctuation(
                &tokens[..attacks_token_idx],
            ))
            .map(ObjectFilter::source_with_surface)
            .unwrap_or_else(ObjectFilter::source);
            source.attacking_player_or_planeswalker_controlled_by = Some(attacked_player.clone());
            // This wording names the attacked player itself, not a
            // planeswalker or battle that player protects.
            source.targets_only_player = Some(attacked_player);
            crate::word_claims::claim_words(&words[attacks_word_idx..=attacks_word_idx]);
            return Ok(TriggerSpec::Attacks(source));
        }
        // "Whenever equipped creature attacks the player with the most life
        // or tied for most life" (Seraphic Greatsword): the same attacked-
        // player restriction on a non-source attacker filter.
        if !is_source_reference_words(subject_words)
            && let Some(attacked_player) =
                crate::grammar::shared_util::reference_shapes::parse_life_advantage_player(
                    &life_advantage_tail,
                )
        {
            let attacks_token_idx =
                trigger_word_token_start(tokens, attacks_word_idx).unwrap_or(tokens.len());
            if let Some(mut filter) =
                parse_attack_trigger_subject_filter_lexed(&tokens[..attacks_token_idx])?
            {
                filter.attacking_player_or_planeswalker_controlled_by =
                    Some(attacked_player.clone());
                filter.targets_only_player = Some(attacked_player);
                crate::word_claims::claim_words(&words[attacks_word_idx..=attacks_word_idx]);
                return Ok(TriggerSpec::Attacks(filter));
            }
        }
        // "Whenever this creature attacks a battle" (CR 508.1b): the attack
        // target restriction stays on the attacker filter so attacking a
        // player or planeswalker doesn't trigger it.
        // "attacks a battle" / "attacks a planeswalker" (CR 508.1b): the
        // attack-target kind stays on the attacker filter, so attacking a
        // player (or the other permanent kind) doesn't trigger it.
        if tail == ["a", "battle"] || tail == ["a", "planeswalker"] {
            let attacks_planeswalker = tail[1] == "planeswalker";
            let attacks_token_idx =
                trigger_word_token_start(tokens, attacks_word_idx).unwrap_or(tokens.len());
            let subject_tokens = trim_edge_punctuation(&tokens[..attacks_token_idx]);
            let filter = if is_source_reference_words(subject_words) {
                Some(
                    source_reference_surface_for_trigger_subject(&subject_tokens)
                        .map(ObjectFilter::source_with_surface)
                        .unwrap_or_else(ObjectFilter::source),
                )
            } else {
                parse_attack_trigger_subject_filter_lexed(&subject_tokens)?
            };
            if let Some(mut filter) = filter {
                if attacks_planeswalker {
                    filter.attacking_planeswalker = true;
                } else {
                    filter.attacking_battle = true;
                }
                // The attack verb and the attacked-object kind are read here.
                crate::word_claims::claim_words(&words[attacks_word_idx..]);
                if is_source_reference_words(subject_words) {
                    crate::word_claims::claim_tokens(&subject_tokens);
                }
                return Ok(TriggerSpec::Attacks(filter));
            }
        }
        if matches!(subject_words.first(), Some(&"this") | Some(&"it"))
            && let Some((count, filter)) = parse_attacks_player_who_controls_at_least_tail(tail)
        {
            // "attacks a player who controls <n> or more lands", matched word
            // for word (the subject read by its own reader).
            crate::word_claims::claim_words(&words[attacks_word_idx..]);
            return Ok(TriggerSpec::ThisAttacksPlayerWhoControlsAtLeast { count, filter });
        }
    }

    let unsplit_words: &[&str] = &words;
    let (words, attacked_player_filter, attacked_target_must_be_player) =
        if let Some(attacks_word_idx) = trigger_atom_word(&words, TriggerClauseAtom::Attack) {
            let tail = &words[attacks_word_idx + 1..];
            if std::env::var("IRONSMITH_CHOICE_TRACE").is_ok() {
                eprintln!("attacks-tail: {tail:?}");
            }
            if crate::word_primitives::parse_sequence_complete(
                tail,
                &["one", "or", "more", "players"],
            ) {
                // "Whenever one or more Devils you control attack one or more
                // players" (Zurzoth): one trigger for the whole player-attacking
                // group, not one per defending player.
                (&words[..=attacks_word_idx], None, true)
            } else if trigger_pattern_accepts(tail, ATTACKS_A_PLAYER_TAIL_PATTERN) {
                (&words[..=attacks_word_idx], Some(PlayerFilter::Any), true)
            } else if trigger_pattern_accepts(tail, ATTACKS_YOU_TAIL_PATTERN) {
                (&words[..=attacks_word_idx], Some(PlayerFilter::You), true)
            } else if trigger_pattern_accepts(tail, ATTACKS_OPPONENT_TAIL_PATTERN) {
                (
                    &words[..=attacks_word_idx],
                    Some(PlayerFilter::Opponent),
                    true,
                )
            } else if crate::word_primitives::parse_sequence_complete(
                tail,
                &["enchanted", "player"],
            ) {
                (
                    &words[..=attacks_word_idx],
                    Some(PlayerFilter::TaggedPlayer(
                        (crate::tag::CompilerReferenceTag::Enchanted.bind()).into(),
                    )),
                    true,
                )
            } else if crate::word_primitives::parse_sequence_complete(
                tail,
                &["the", "player", "who", "has", "the", "initiative"],
            ) {
                (
                    &words[..=attacks_word_idx],
                    Some(PlayerFilter::TaggedPlayer(
                        (crate::tag::CompilerReferenceTag::InitiativeHolder.bind()).into(),
                    )),
                    true,
                )
            } else if trigger_pattern_accepts(tail, ATTACKS_DEFENDING_PLAYER_TAIL_PATTERN) {
                (&words[..=attacks_word_idx], Some(PlayerFilter::Any), true)
            } else if trigger_pattern_accepts(tail, ATTACKS_OPPONENT_OR_PLANESWALKER_TAIL_PATTERN) {
                (
                    &words[..=attacks_word_idx],
                    Some(PlayerFilter::Opponent),
                    false,
                )
            } else if trigger_pattern_accepts(
                tail,
                ATTACKS_ENCHANTED_PLAYER_OR_PLANESWALKER_TAIL_PATTERN,
            ) {
                (
                    &words[..=attacks_word_idx],
                    Some(PlayerFilter::TaggedPlayer(
                        (crate::tag::CompilerReferenceTag::Enchanted.bind()).into(),
                    )),
                    false,
                )
            } else {
                // An unmodeled tail is never dropped here: the trigger would
                // fire on every attack. "attacks a battle/planeswalker" is read
                // above into `attacking_battle` / `attacking_planeswalker`.
                (&words[..], None, false)
            }
        } else {
            (&words[..], None, false)
        };

    // The attacked-player tail ("attacks you", "attacks a player") is read
    // into the attacked-player restriction; an unrestricted tail ("attacks
    // a planeswalker") stays unread.
    if attacked_player_filter.is_some() || attacked_target_must_be_player {
        crate::word_claims::claim_words(&unsplit_words[words.len()..]);
    }

    let last = words
        .last()
        .copied()
        .ok_or_else(|| CardTextError::ParseError("empty trigger clause".to_string()))?;

    if let Some(attacked) = crate::grammar::trigger_clauses::parse_players_attacked_clause(tokens) {
        let attacked_player_words = crate::lexer::token_word_refs(&tokens[attacked.player]);
        if let Some(player_filter) = parse_trigger_subject_player_filter(&attacked_player_words) {
            return Ok(TriggerSpec::PlayersAttackedOneOrMore(player_filter));
        }
    }

    // "a creature attacking one of your opponents becomes blocked by two or
    // more creatures" (Seifer, Balamb Rival): the blocked trigger, gated on
    // how many creatures block that attacker.
    if let [.., "becomes", "blocked", "by", count, "or", "more", "creatures"] = words
        && let Some(count) = crate::util::parse_number_word_u32(count)
        && count >= 2
    {
        let becomes_word_idx = words.len() - 7;
        let becomes_token_idx =
            trigger_word_token_start(tokens, becomes_word_idx).unwrap_or(tokens.len());
        let subject_tokens = &tokens[..becomes_token_idx];
        let trigger = match parse_attack_trigger_subject_filter_lexed(subject_tokens)? {
            Some(filter) => TriggerSpec::BecomesBlocked(filter),
            None => TriggerSpec::ThisBecomesBlocked,
        };
        crate::word_claims::claim_words(&words[becomes_word_idx..]);
        // No blocker is excluded: blockers are on the battlefield, never in a
        // library.
        let no_blocker = ObjectFilter::default().in_zone(Zone::Library);
        return Ok(TriggerSpec::ConditionQualified {
            trigger: Box::new(trigger),
            condition: crate::cards::builders::PredicateAst::TurnHistory(
                crate::cards::builders::TurnHistoryPredicateAst::TriggeringAttackerBlockers {
                    required: ObjectFilter::creature(),
                    required_count: count,
                    prohibited: no_blocker,
                },
            ),
            surface: format!("it's blocked by {} or more creatures", words[words.len() - 4]),
        });
    }

    if last == "blocked" && words.len() >= 2 && words[words.len().saturating_sub(2)] == "becomes" {
        let becomes_word_idx = words.len().saturating_sub(2);
        let becomes_token_idx =
            trigger_word_token_start(tokens, becomes_word_idx).unwrap_or(tokens.len());
        let subject_tokens = &tokens[..becomes_token_idx];
        let trigger = match parse_attack_trigger_subject_filter_lexed(subject_tokens)? {
            Some(filter) => TriggerSpec::BecomesBlocked(filter),
            None => TriggerSpec::ThisBecomesBlocked,
        };
        crate::word_claims::claim_words(&words[becomes_word_idx..]);
        return Ok(trigger);
    }

    match last {
        "attack" | "attacks" => {
            crate::word_claims::claim_word(last);
            let attack_word_idx = words.len().saturating_sub(1);
            let attack_token_idx =
                trigger_word_token_start(tokens, attack_word_idx).unwrap_or(tokens.len());
            let subject_tokens = &tokens[..attack_token_idx];
            let (minimum_attackers, subject_tokens) =
                parse_leading_or_more_quantifier(subject_tokens)
                    .map(|(count, stripped)| (Some(count), stripped))
                    .unwrap_or((None, subject_tokens));
            // "Whenever all non-Wall creatures you control attack" (Mob
            // Mentality): one trigger per declaration, and only when no
            // matching creature you control was left out of the attack.
            if attacked_player_filter.is_none()
                && minimum_attackers.is_none()
                && subject_tokens
                    .first()
                    .is_some_and(|token| token.is_word("all"))
                && let Some(filter) =
                    parse_attack_trigger_subject_filter_lexed(&subject_tokens[1..])?
                && filter.controller == Some(PlayerFilter::You)
            {
                let mut left_out = filter.clone();
                left_out.nonattacking = true;
                left_out.zone = Some(Zone::Battlefield);
                return Ok(TriggerSpec::ConditionQualified {
                    trigger: Box::new(TriggerSpec::AttacksOneOrMore(filter)),
                    condition: crate::cards::builders::PredicateAst::Not(Box::new(
                        crate::cards::builders::PredicateAst::YouControl(left_out),
                    )),
                    surface: "all of them attack".to_string(),
                });
            }
            let player_subject = trigger_subject_player_selector_lexed(subject_tokens).is_some();
            let one_or_more = minimum_attackers.is_some() || player_subject;
            Ok(
                match parse_attack_trigger_subject_filter_lexed(subject_tokens)? {
                    Some(mut filter) => {
                        if let Some(player_filter) = attacked_player_filter.clone() {
                            filter.attacking_player_or_planeswalker_controlled_by =
                                Some(player_filter.clone());
                            if attacked_target_must_be_player {
                                filter.targets_only_player = Some(player_filter);
                            }
                        } else if attacked_target_must_be_player {
                            filter.attacking_player_only = true;
                        }
                        if let Some(min_total_attackers) =
                            minimum_attackers.filter(|count| *count > 1)
                        {
                            TriggerSpec::AttacksOneOrMoreWithMinTotal {
                                filter,
                                min_total_attackers,
                                per_attacking_player: false,
                            }
                        } else if one_or_more {
                            TriggerSpec::AttacksOneOrMore(filter)
                        } else {
                            TriggerSpec::Attacks(filter)
                        }
                    }
                    // "Whenever this creature attacks a player": keep the
                    // attacked-player restriction on the source filter so a
                    // planeswalker or battle attack does not trigger it.
                    None if attacked_player_filter.is_some() && minimum_attackers.is_none() => {
                        let player_filter =
                            attacked_player_filter.clone().expect("checked is_some");
                        let mut source =
                            source_reference_surface_for_trigger_subject(subject_tokens)
                                .map(ObjectFilter::source_with_surface)
                                .unwrap_or_else(ObjectFilter::source);
                        source.attacking_player_or_planeswalker_controlled_by =
                            Some(player_filter.clone());
                        if attacked_target_must_be_player {
                            source.targets_only_player = Some(player_filter);
                        }
                        TriggerSpec::Attacks(source)
                    }
                    None => {
                        // "this creature attacks": the subject is the source.
                        if is_source_reference_words(&crate::lexer::token_word_refs(
                            subject_tokens,
                        )) {
                            crate::word_claims::claim_tokens(subject_tokens);
                        }
                        source_reference_surface_for_trigger_subject(subject_tokens)
                            .filter(|surface| {
                                matches!(
                                    surface,
                                    crate::target::SourceReferenceSurface::ShortName(_)
                                        | crate::target::SourceReferenceSurface::FullName(_)
                                )
                            })
                            .map(|surface| {
                                TriggerSpec::Attacks(ObjectFilter::source_with_surface(surface))
                            })
                            .unwrap_or(TriggerSpec::ThisAttacks)
                    }
                },
            )
        }
        "block" | "blocks" => {
            crate::word_claims::claim_word(last);
            let block_word_idx = words.len().saturating_sub(1);
            let block_token_idx =
                trigger_word_token_start(tokens, block_word_idx).unwrap_or(tokens.len());
            let subject_tokens = &tokens[..block_token_idx];
            let one_or_more = has_leading_one_or_more(subject_tokens);
            Ok(match parse_trigger_subject_filter_lexed(subject_tokens)? {
                Some(filter) if one_or_more => TriggerSpec::BlocksOneOrMore(filter),
                Some(filter) => TriggerSpec::Blocks(filter),
                None => TriggerSpec::ThisBlocks,
            })
        }
        "dies" | "die" => {
            let dies_word_idx = words.len().saturating_sub(1);
            let dies_token_idx =
                trigger_word_token_start(tokens, dies_word_idx).unwrap_or(tokens.len());
            // Every reading in this arm is the dies event this verb names.
            crate::word_claims::claim_tokens(tokens.get(dies_token_idx..).unwrap_or_default());
            let mut subject_tokens = &tokens[..dies_token_idx];
            if subject_tokens.is_empty() {
                return Ok(TriggerSpec::ThisDies);
            }

            if subject_tokens.first().is_some_and(|token| {
                token_matches_clause_shape(token, THIS_DESTINATION_TRIGGER_NAME_PATTERN)
            }) {
                let subject_word_view = ActivationRestrictionCompatWords::new(subject_tokens);
                let subject_words = subject_word_view.to_word_refs();
                // "this creature or another <filter> dies", and "this creature
                // or a Dragon you control dies" (Dragon-Kami's Egg).
                if let Some(or_word_idx) =
                    crate::word_primitives::parse_sequence_start(&subject_words, OR_ANOTHER_WORDS)
                        .or_else(|| {
                            crate::word_primitives::parse_sequence_start(
                                &subject_words,
                                &["or", "a"],
                            )
                        })
                        .or_else(|| {
                            crate::word_primitives::parse_sequence_start(
                                &subject_words,
                                &["or", "an"],
                            )
                        })
                {
                    let rhs_word_idx = or_word_idx + 2;
                    let rhs_token_idx = trigger_word_token_start(subject_tokens, rhs_word_idx)
                        .unwrap_or(subject_tokens.len());
                    if rhs_token_idx < subject_tokens.len() {
                        let rhs_tokens = trim_edge_punctuation(&subject_tokens[rhs_token_idx..]);
                        if !rhs_tokens.is_empty()
                            && let Ok(filter) = parse_object_filter_lexed(&rhs_tokens, true)
                        {
                            return Ok(TriggerSpec::Either(
                                Box::new(TriggerSpec::ThisDies),
                                Box::new(TriggerSpec::Dies(filter)),
                            ));
                        }
                    }
                }
                if is_source_reference_words(&subject_words) {
                    return Ok(TriggerSpec::ThisDies);
                }
                // A qualified source noun retains its ordinary event-time
                // predicate (for example, nontoken or a creature type).
                // It is still this exact source incarnation, not any object
                // matching that predicate.
                if subject_tokens.first().is_some_and(|token|token.is_word("this"))
                    && subject_tokens.len()>1
                    && let Ok(mut filter)=parse_object_filter_lexed(&subject_tokens[1..],false)
                {
                    filter.source=true;
                    crate::word_claims::claim_tokens(&subject_tokens[..1]);
                    return Ok(TriggerSpec::Dies(filter));
                }
                return Err(CardTextError::ParseError(format!(
                    "unsupported this-prefixed dies trigger subject (clause: '{}')",
                    words.join(" ")
                )));
            }

            // Builder-aware preprocessing may restore an authored source name
            // after the CST boundary has been found. Keep that named source
            // and the "another" subject as distinct matcher branches: folding
            // both into one ObjectFilter makes `source` an AND constraint and
            // silently stops the trigger from seeing every other object.
            if let Some((_source_filter, other_filter)) =
                parse_source_or_another_trigger_subject_filters(subject_tokens)
            {
                return Ok(TriggerSpec::Either(
                    Box::new(TriggerSpec::ThisDies),
                    Box::new(TriggerSpec::Dies(other_filter)),
                ));
            }

            let subject_word_view = ActivationRestrictionCompatWords::new(subject_tokens);
            let subject_words = subject_word_view.to_word_refs();
            if trigger_pattern_accepts(&subject_words, THE_CREATURE_HAUNTS_PATTERN) {
                // "the creature it haunts" / "the creature this card haunts":
                // the haunter is the source.
                let haunter = subject_words
                    .get(2..subject_words.len().saturating_sub(1))
                    .unwrap_or_default();
                if matches!(haunter, ["it"])
                    || (!haunter.is_empty()
                        && (source_reference_surface_for_words(haunter).is_some()
                            || this_source_surface_for_words(haunter).is_some()))
                {
                    crate::word_claims::claim_words(&subject_words);
                }
                return Ok(TriggerSpec::HauntedCreatureDies);
            }

            let one_or_more = has_leading_one_or_more(subject_tokens);
            let mut other = false;
            subject_tokens = strip_leading_one_or_more_lexed(subject_tokens);
            if subject_tokens.first().is_some_and(|token| {
                token_matches_clause_shape(token, OTHER_OR_ANOTHER_EXACT_PATTERN)
            }) {
                other = true;
                subject_tokens = &subject_tokens[1..];
            }
            subject_tokens = strip_leading_one_or_more_lexed(subject_tokens);
            if subject_tokens.first().is_some_and(|token| {
                token_matches_clause_shape(token, OTHER_OR_ANOTHER_EXACT_PATTERN)
            }) {
                other = true;
                subject_tokens = &subject_tokens[1..];
            }
            if subject_tokens.is_empty() {
                return Err(CardTextError::ParseError(format!(
                    "missing subject in dies trigger clause (clause: '{}')",
                    words.join(" ")
                )));
            }

            if let Some(damaged_by_trigger) =
                parse_damage_by_dies_trigger_lexed(subject_tokens, other, words)?
            {
                return Ok(damaged_by_trigger);
            }

            if let Ok(mut filter) = parse_object_filter_lexed(subject_tokens, other) {
                preserve_trigger_filter_union_surface(&mut filter, subject_tokens);
                return Ok(if one_or_more {
                    TriggerSpec::DiesOneOrMore(filter)
                } else {
                    TriggerSpec::Dies(filter)
                });
            }
            let mut normalized_subject_tokens = Vec::with_capacity(subject_tokens.len());
            let mut idx = 0usize;
            while idx < subject_tokens.len() {
                if token_matches_clause_shape(&subject_tokens[idx], AND_WORD_PATTERN)
                    && subject_tokens
                        .get(idx + 1)
                        .is_some_and(|token| token_matches_clause_shape(token, OR_WORD_PATTERN))
                {
                    idx += 1;
                    continue;
                }
                normalized_subject_tokens.push(subject_tokens[idx].clone());
                idx += 1;
            }
            if normalized_subject_tokens.len() != subject_tokens.len()
                && let Ok(mut filter) = parse_object_filter_lexed(&normalized_subject_tokens, other)
            {
                preserve_trigger_filter_union_surface(&mut filter, subject_tokens);
                return Ok(if one_or_more {
                    TriggerSpec::DiesOneOrMore(filter)
                } else {
                    TriggerSpec::Dies(filter)
                });
            }

            Err(CardTextError::ParseError(format!(
                "unsupported dies trigger subject filter (clause: '{}')",
                words.join(" ")
            )))
        }
        "turn" if words.len() >= 3 && trigger_pattern_accepts(words, DIES_THIS_TURN_SUFFIX) => {
            let dies_word_idx = words.len().saturating_sub(3);
            let dies_token_idx =
                trigger_word_token_start(tokens, dies_word_idx).unwrap_or(tokens.len());
            let mut subject_tokens = &tokens[..dies_token_idx];
            let one_or_more = has_leading_one_or_more(subject_tokens);
            let mut other = false;
            subject_tokens = strip_leading_one_or_more_lexed(subject_tokens);
            if subject_tokens.first().is_some_and(|token| {
                token_matches_clause_shape(token, OTHER_OR_ANOTHER_EXACT_PATTERN)
            }) {
                other = true;
                subject_tokens = &subject_tokens[1..];
            }
            subject_tokens = strip_leading_one_or_more_lexed(subject_tokens);
            if subject_tokens.first().is_some_and(|token| {
                token_matches_clause_shape(token, OTHER_OR_ANOTHER_EXACT_PATTERN)
            }) {
                other = true;
                subject_tokens = &subject_tokens[1..];
            }
            if subject_tokens.is_empty() {
                return Err(CardTextError::ParseError(format!(
                    "missing subject in dies-this-turn trigger clause (clause: '{}')",
                    words.join(" ")
                )));
            }
            let mut filter =
                parse_trigger_subject_filter_lexed(subject_tokens)?.ok_or_else(|| {
                    CardTextError::ParseError(format!(
                        "unsupported dies-this-turn trigger subject filter (clause: '{}')",
                        words.join(" ")
                    ))
                })?;
            if other {
                filter.other = true;
            }
            Ok(if one_or_more {
                TriggerSpec::DiesOneOrMore(filter)
            } else {
                TriggerSpec::Dies(filter)
            })
        }
        "turn"
            if words.len() >= 4 && trigger_pattern_accepts(words, DIES_DURING_YOUR_TURN_SUFFIX) =>
        {
            let dies_word_idx = words.len().saturating_sub(4);
            let dies_token_idx =
                trigger_word_token_start(tokens, dies_word_idx).unwrap_or(tokens.len());
            let mut subject_tokens = &tokens[..dies_token_idx];
            let one_or_more = has_leading_one_or_more(subject_tokens);
            let mut other = false;
            subject_tokens = strip_leading_one_or_more_lexed(subject_tokens);
            if subject_tokens.first().is_some_and(|token| {
                token_matches_clause_shape(token, OTHER_OR_ANOTHER_EXACT_PATTERN)
            }) {
                other = true;
                subject_tokens = &subject_tokens[1..];
            }
            subject_tokens = strip_leading_one_or_more_lexed(subject_tokens);
            if subject_tokens.first().is_some_and(|token| {
                token_matches_clause_shape(token, OTHER_OR_ANOTHER_EXACT_PATTERN)
            }) {
                other = true;
                subject_tokens = &subject_tokens[1..];
            }
            if subject_tokens.is_empty() {
                return Err(CardTextError::ParseError(format!(
                    "missing subject in dies-during-turn trigger clause (clause: '{}')",
                    words.join(" ")
                )));
            }
            let filter = parse_object_filter_lexed(subject_tokens, other).map_err(|_| {
                CardTextError::ParseError(format!(
                    "unsupported dies-during-turn trigger subject filter (clause: '{}')",
                    words.join(" ")
                ))
            })?;
            Ok(TriggerSpec::DiesDuringTurn {
                filter,
                one_or_more,
                during_turn: PlayerFilter::You,
            })
        }
        "combat"
            if crate::word_primitives::parse_sequence_suffix(
                words,
                &["dies", "during", "combat"],
            ) =>
        {
            let dies_word_idx = words.len() - 3;
            let dies_token_idx =
                trigger_word_token_start(tokens, dies_word_idx).unwrap_or(tokens.len());
            let mut subject_tokens = &tokens[..dies_token_idx];
            let one_or_more = has_leading_one_or_more(subject_tokens);
            subject_tokens = strip_leading_one_or_more_lexed(subject_tokens);
            let subject_words =
                ActivationRestrictionCompatWords::new(subject_tokens).to_word_refs();
            if is_source_reference_words(&subject_words) {
                return Ok(TriggerSpec::DiesDuringCombat {
                    filter: None,
                    one_or_more,
                });
            }
            let filter = parse_object_filter_lexed(subject_tokens, false).map_err(|_| {
                CardTextError::ParseError(format!(
                    "unsupported dies-during-combat trigger subject filter (clause: '{}')",
                    words.join(" ")
                ))
            })?;
            Ok(TriggerSpec::DiesDuringCombat {
                filter: Some(filter),
                one_or_more,
            })
        }
        // The public triggered-line splitter owns the leading trigger intro
        // (`At`) and passes only the remaining clause to this parser. Keep
        // that representation event-qualified too; otherwise the broad
        // end-step grammar silently turns the monarch's end step into every
        // player's end step.
        _ if crate::word_primitives::parse_any_sequence_complete(
            words,
            &[
                &[
                    "at",
                    "the",
                    "beginning",
                    "of",
                    "the",
                    "monarchs",
                    "end",
                    "step",
                ],
                &[
                    "at",
                    "the",
                    "beginning",
                    "of",
                    "the",
                    "monarch",
                    "end",
                    "step",
                ],
                &["at", "beginning", "of", "monarch", "end", "step"],
                &["the", "beginning", "of", "the", "monarchs", "end", "step"],
                &["the", "beginning", "of", "the", "monarch", "end", "step"],
                &["beginning", "of", "monarch", "end", "step"],
            ],
        ) =>
        {
            Ok(TriggerSpec::BeginningOfMonarchEndStep)
        }
        _ if trigger_pattern_accepts(words, BEGINNING_END_STEP_TRIGGER_PATTERN)
            && !trigger_pattern_accepts(words, NEXT_END_STEP_TRIGGER_PATTERN) =>
        {
            claim_definite_beginning(words);
            claim_step_phrase(words, &[&["end", "step"]]);
            let player = parse_possessive_clause_player_filter(words);
            let definite_surface = player == PlayerFilter::Any
                && crate::word_primitives::sequence_occurs(words, &["the", "end", "step"]);
            Ok(if definite_surface {
                TriggerSpec::BeginningOfTheEndStep
            } else {
                TriggerSpec::BeginningOfEndStep(player)
            })
        }
        _ if trigger_pattern_accepts(words, BEGINNING_UPKEEP_TRIGGER_PATTERN) => {
            claim_definite_beginning(words);
            claim_step_phrase(words, &[&["upkeeps"], &["upkeep"]]);
            let upkeep =
                TriggerSpec::BeginningOfUpkeep(parse_possessive_clause_player_filter(words));
            // The ordinal (and "each turn") qualifying which upkeep, read as
            // the condition below.
            let claim_qualifier = |phrase: &[&str], qualifier: std::ops::Range<usize>| {
                if let Some(at) = words.windows(phrase.len()).position(|window| window == phrase) {
                    crate::word_claims::claim_words(&words[at + qualifier.start..at + qualifier.end]);
                }
            };
            // "at the beginning of enchanted player's first upkeep each turn"
            // (Paradox Haze): additional upkeep steps don't trigger it.
            if crate::word_primitives::sequence_occurs(words, &["first", "upkeep", "each", "turn"])
            {
                claim_qualifier(&["first", "upkeep", "each", "turn"], 0..4);
                Ok(TriggerSpec::ConditionQualified {
                    trigger: Box::new(upkeep),
                    condition: crate::cards::builders::PredicateAst::FirstUpkeepStepOfTurn,
                    surface: "during the first upkeep each turn".to_string(),
                })
            } else if crate::word_primitives::sequence_occurs(words, &["your", "first", "upkeep"])
            {
                // "at the beginning of your first upkeep": the upkeep step of
                // your first turn of the game, never a later or extra one.
                use crate::cards::builders::PredicateAst;
                claim_qualifier(&["your", "first", "upkeep"], 1..2);
                Ok(TriggerSpec::ConditionQualified {
                    trigger: Box::new(upkeep),
                    condition: PredicateAst::And(
                        Box::new(PredicateAst::YourFirstTurnsOfTheGameOrFewer(1)),
                        Box::new(PredicateAst::FirstUpkeepStepOfTurn),
                    ),
                    surface: "at the beginning of your first upkeep".to_string(),
                })
            } else {
                Ok(upkeep)
            }
        }
        _ if trigger_pattern_accepts(words, BEGINNING_DRAW_STEP_TRIGGER_PATTERN) => {
            claim_definite_beginning(words);
            claim_step_phrase(words, &[&["draw", "steps"], &["draw", "step"]]);
            claim_draw_step_possessor(words);
            Ok(TriggerSpec::BeginningOfDrawStep(parse_possessive_clause_player_filter(words)))
        }
        _ if trigger_pattern_accepts(words, BEGINNING_FIRST_MAIN_PHASE_TRIGGER_PATTERN) => {
            claim_definite_beginning(words);
            claim_step_phrase(words, &[&["first", "main", "phase"]]);
            Ok(TriggerSpec::BeginningOfPrecombatMain(parse_possessive_clause_player_filter(words)))
        }
        _ if trigger_pattern_accepts(words, BEGINNING_SECOND_MAIN_PHASE_TRIGGER_PATTERN) => {
            claim_definite_beginning(words);
            claim_step_phrase(words, &[&["second", "main", "phase"]]);
            Ok(TriggerSpec::BeginningOfPostcombatMain {
                player: parse_possessive_clause_player_filter(words),
                surface: ironsmith_core::trigger_model::PostcombatMainPhaseSurface::SecondMain,
            })
        }
        _ if trigger_pattern_accepts(words, BEGINNING_PRECOMBAT_MAIN_TRIGGER_PATTERN) => {
            claim_definite_beginning(words);
            claim_step_phrase(
                words,
                &[&["precombat", "main", "phases"], &["precombat", "main", "phase"], &["precombat", "main"]],
            );
            Ok(TriggerSpec::BeginningOfPrecombatMain(parse_possessive_clause_player_filter(words)))
        }
        _ if trigger_pattern_accepts(words, BEGINNING_POSTCOMBAT_MAIN_TRIGGER_PATTERN) => {
            claim_definite_beginning(words);
            claim_step_phrase(
                words,
                &[
                    &["postcombat", "main", "phases"],
                    &["postcombat", "main", "phase"],
                    &["postcombat", "main"],
                ],
            );
            // "each of your postcombat main phases" / "each of enchanted
            // player's postcombat main phases" (Shadow of the Second Sun).
            let each_of = words.word_windows(2).any(|pair| pair == ["each", "of"])
                && crate::word_primitives::sequence_occurs(
                    words,
                    &["postcombat", "main", "phases"],
                );
            if each_of
                && let Some(start) = words.windows(2).position(|pair| pair == ["each", "of"])
            {
                // "each of": every postcombat main phase, read into the surface.
                crate::word_claims::claim_words(&words[start..start + 2]);
            }
            Ok(TriggerSpec::BeginningOfPostcombatMain {
                player: parse_possessive_clause_player_filter(words),
                surface: if each_of {
                    ironsmith_core::trigger_model::PostcombatMainPhaseSurface::EachOfPostcombatMains
                } else {
                    ironsmith_core::trigger_model::PostcombatMainPhaseSurface::PostcombatMain
                },
            })
        }
        _ if trigger_pattern_accepts(words, BEGINNING_MAIN_PHASE_TRIGGER_PATTERN) => {
            claim_definite_beginning(words);
            claim_step_phrase(words, &[&["main", "phases"], &["main", "phase"]]);
            let each_of = crate::word_primitives::sequence_occurs(
                words,
                &["each", "of", "your", "main", "phases"],
            );
            if each_of
                && let Some(start) = words
                    .windows(5)
                    .position(|window| window == ["each", "of", "your", "main", "phases"])
            {
                // "each of your main phases": every main phase, read into the
                // surface.
                crate::word_claims::claim_words(&words[start..start + 5]);
            }
            Ok(TriggerSpec::BeginningOfMainPhase {
                player: parse_possessive_clause_player_filter(words),
                surface: if each_of {
                    ironsmith_core::trigger_model::MainPhaseSurface::EachOfMainPhases
                } else {
                    ironsmith_core::trigger_model::MainPhaseSurface::MainPhase
                },
            })
        }
        _ if trigger_pattern_accepts(words, BEGINNING_COMBAT_TRIGGER_PATTERN) => {
            claim_definite_beginning(words);
            claim_step_phrase(words, &[&["combat"]]);
            Ok(TriggerSpec::BeginningOfCombat(parse_possessive_clause_player_filter(words)))
        }
        _ => {
            if let Some(trigger) = zone_change_surfaces::parse_complete_zone_change(tokens)? {
                Ok(trigger)
            } else {
                Err(CardTextError::ParseError(format!(
                    "unsupported trigger clause (clause: '{}')",
                    words.join(" ")
                )))
            }
        }
    }
}

/// "at the beginning of <step>": the step readings above read "beginning"
/// and the step; the definite article before "beginning" is part of the
/// same phrase.
/// Where a trailing "from anywhere other than your/their hand" starts.
fn trailing_not_from_hand_origin_start(tokens: &[OwnedLexToken]) -> Option<usize> {
    let words = crate::lexer::token_word_refs(tokens);
    let suffix_len = if words.ends_with(&["from", "anywhere", "other", "than", "your", "hand"])
        || words.ends_with(&["from", "anywhere", "other", "than", "their", "hand"])
    {
        6
    } else {
        return None;
    };
    trigger_word_token_start(tokens, words.len() - suffix_len)
}

/// The step or phase a beginning arm names (located without claiming by the
/// arm's word-set pattern), read into the arm's step-specific trigger.
fn claim_step_phrase(words: &[&str], phrases: &[&[&str]]) {
    for phrase in phrases {
        if let Some(start) = words.windows(phrase.len()).position(|window| window == *phrase) {
            crate::word_claims::claim_words(&words[start..start + phrase.len()]);
            return;
        }
    }
}

/// "[the] beginning of each of your draw steps": the possessor between the
/// beginning and the step names whose draw step it is.
fn claim_draw_step_possessor(words: &[&str]) {
    let Some(of) = words.iter().position(|word| *word == "of") else {
        return;
    };
    let Some(draw) = words.iter().position(|word| *word == "draw") else {
        return;
    };
    if draw <= of + 1 {
        return;
    }
    let possessor = &words[of + 1..draw];
    if matches!(
        possessor,
        ["your"]
            | ["each", "of", "your"]
            | ["each"]
            | ["each", "player's" | "players" | "opponent's" | "opponents"]
            | ["that", "player's" | "players"]
            | ["enchanted", "player's" | "players"]
    ) {
        crate::word_claims::claim_words(possessor);
    }
}

fn claim_definite_beginning(words: &[&str]) {
    // "[the] beginning of": the step/phase start every beginning arm reads.
    match words {
        ["the", "beginning", "of", ..] => crate::word_claims::claim_words(&words[..3]),
        ["the", "beginning", ..] => crate::word_claims::claim_words(&words[..1]),
        ["beginning", "of", ..] => crate::word_claims::claim_words(&words[..2]),
        _ => {}
    }
}

pub(super) fn parse_named_ability_trigger_tail_lexed(
    tail_tokens: &[OwnedLexToken],
) -> Option<String> {
    trigger_grammar::parse_named_ability_tail(tail_tokens).map(|tail| tail.marker)
}

pub(super) fn parse_possessive_ability_trigger_tail_lexed(
    tail_tokens: &[OwnedLexToken],
    tail_words: &[&str],
) -> Result<Option<(ObjectFilter, Option<String>)>, CardTextError> {
    let Some(tail) = trigger_grammar::parse_possessive_ability_tail(tail_tokens) else {
        return Ok(None);
    };
    let owner_subject_tokens = &tail_tokens[tail.owner.clone()];
    let owner_filter = parse_object_filter_lexed(owner_subject_tokens, false).map_err(|_| {
        CardTextError::ParseError(format!(
            "unsupported activated-ability trigger source filter (clause: '{}')",
            tail_words.join(" ")
        ))
    })?;
    // "<owner>'s [<marker>] ability": the marker and ability noun are read
    // into the owner filter's ability marker.
    crate::word_claims::claim_tokens(&tail_tokens[tail.owner.end..]);

    Ok(Some((owner_filter, tail.marker)))
}

/// "<spell> that targets only a single <object> deals damage to that
/// <object>" (CR 115.1): the source's sole target restriction stays on the
/// source filter, and the recipient must be that source's own target rather
/// than any object matching the noun.
fn parse_single_target_source_damages_its_target_lexed(
    subject_tokens: &[OwnedLexToken],
    target_tokens: &[OwnedLexToken],
) -> Result<Option<TriggerSpec>, CardTextError> {
    const SINGLE_TARGET_TAIL: [&str; 5] = ["that", "targets", "only", "a", "single"];
    let [that, recipient_noun] = target_tokens else {
        return Ok(None);
    };
    if !that.is_word("that") {
        return Ok(None);
    }
    let Some(tail_idx) = (0..subject_tokens.len()).find(|&idx| {
        SINGLE_TARGET_TAIL.iter().enumerate().all(|(offset, word)| {
            subject_tokens
                .get(idx + offset)
                .is_some_and(|token| token.matches_word(word))
        })
    }) else {
        return Ok(None);
    };
    let object_tokens = &subject_tokens[tail_idx + SINGLE_TARGET_TAIL.len()..];
    let [object_noun] = object_tokens else {
        return Ok(None);
    };
    let noun_matches = ["creature", "permanent", "planeswalker", "battle", "artifact", "enchantment", "land"]
        .iter()
        .any(|noun| object_noun.is_word(noun) && recipient_noun.matches_word(noun));
    if !noun_matches {
        return Ok(None);
    }
    let Ok(target) = parse_object_filter_lexed(object_tokens, false) else {
        return Ok(None);
    };
    let Some((source, source_surface)) =
        parse_damage_source_trigger_filter_lexed(&subject_tokens[..tail_idx])?
    else {
        return Ok(None);
    };
    let source = source
        .targeting_only_object(target.clone())
        .target_count_exact(1);
    // "that targets only a single <noun>" and the recipient noun, matched
    // word by word above.
    crate::word_claims::claim_tokens(&subject_tokens[tail_idx..]);
    crate::word_claims::claim_tokens(std::slice::from_ref(recipient_noun));
    Ok(Some(TriggerSpec::DealsDamageTo {
        source,
        target,
        source_surface,
        recipient_is_source_target: true,
        noncombat_only: false,
        amount_equals_target_toughness: false,
    }))
}

/// "an ability that targets [only] <objects or players>": the activated
/// ability's own targeting relation. The fields live on the trigger filter's
/// targeting slots; the activation matcher evaluates them against the
/// activation's stack entry rather than its source permanent.
pub(super) fn parse_ability_targets_trigger_tail_lexed(
    tail_tokens: &[OwnedLexToken],
) -> Result<Option<ObjectFilter>, CardTextError> {
    let head_len = match tail_tokens {
        [article, ability, that, targets, ..]
            if (article.is_word("an") || article.is_word("a"))
                && ability.is_word("ability")
                && that.is_word("that")
                && targets.is_word("targets") =>
        {
            4
        }
        _ => return Ok(None),
    };
    let mut rest = &tail_tokens[head_len..];
    let only = rest.first().is_some_and(|token| token.is_word("only"));
    if only {
        rest = &rest[1..];
    }
    let rest = trim_commas(rest);
    if rest.is_empty() {
        return Ok(None);
    }
    let Ok((target_player, target_object, targets_any_of)) =
        crate::keyword_static::parse_cost_modifier_target_spec(&rest)
    else {
        return Ok(None);
    };
    let mut filter = ObjectFilter::default();
    if only {
        filter.targets_only_player = target_player;
        filter.targets_only_object = target_object;
        filter.targets_only_any_of = targets_any_of;
    } else {
        filter.targets_player = target_player;
        filter.targets_object = target_object;
        filter.targets_any_of = targets_any_of;
    }
    Ok(Some(filter))
}

pub(super) fn parse_ability_of_object_trigger_tail_lexed(
    tail_tokens: &[OwnedLexToken],
    tail_words: &[&str],
) -> Result<Option<(ObjectFilter, bool)>, CardTextError> {
    let Some(tail) = trigger_grammar::parse_ability_of_object_tail(tail_tokens) else {
        return Ok(None);
    };
    let filter_tokens = &tail_tokens[tail.filter.clone()];
    let mut filter = parse_object_filter_lexed(filter_tokens, false).map_err(|_| {
        CardTextError::ParseError(format!(
            "unsupported activated-ability trigger source filter (clause: '{}')",
            tail_words.join(" ")
        ))
    })?;
    if filter_tokens.windows(3).any(|tokens| {
        tokens[0].matches_word("on") && tokens[1].matches_word("the") && tokens[2].matches_word("battlefield")
    }) {
        filter.set_activation_source_battlefield_surface(true);
    }
    if tail.chosen_type_reference {
        filter.chosen_creature_type = true;
    }
    // "an ability of <object>": the activated ability whose source the
    // filter names; "that isn't a mana ability" is the non-mana restriction.
    let head = &tail_tokens[..tail.filter.start];
    if matches!(
        crate::lexer::token_word_refs(head).as_slice(),
        ["an" | "any", "ability", "of"]
            | ["an" | "any", "activated", "ability", "of"]
            | ["activated", "abilities", "of"]
            | ["abilities", "of"]
    ) {
        crate::word_claims::claim_tokens(head);
    }
    let rest = &tail_tokens[tail.filter.end..];
    let rest_words = crate::lexer::token_word_refs(rest);
    if (tail.non_mana_only
        && matches!(
            rest_words.as_slice(),
            ["that", "isnt" | "isn't", "a", "mana", "ability"]
                | ["that", "arent" | "aren't", "mana", "abilities"]
        ))
        || (tail.chosen_type_reference && rest_words.as_slice() == ["of", "that", "type"])
    {
        crate::word_claims::claim_tokens(rest);
    }
    Ok(Some((filter, tail.non_mana_only)))
}

/// The single-threshold comparisons a damage-amount trigger qualifier can
/// express as a value comparison against the event's amount.
fn damage_amount_comparison_operator(
    comparison: &crate::filter::Comparison,
) -> Option<(crate::effect::ValueComparisonOperator, i32)> {
    use crate::effect::ValueComparisonOperator as Op;
    use crate::filter::Comparison as Cmp;
    Some(match comparison {
        Cmp::GreaterThan(n) => (Op::GreaterThan, *n),
        Cmp::GreaterThanOrEqual(n) => (Op::GreaterThanOrEqual, *n),
        Cmp::Equal(n) => (Op::Equal, *n),
        Cmp::LessThan(n) => (Op::LessThan, *n),
        Cmp::LessThanOrEqual(n) => (Op::LessThanOrEqual, *n),
        Cmp::NotEqual(n) => (Op::NotEqual, *n),
        _ => return None,
    })
}

#[cfg(test)]
mod qualified_source_death_tests {
 use super::*;
 #[test]
 fn source_death_keeps_token_and_type_predicates() {
  let tokens=crate::lexer::lex_line("this nontoken creature dies",0).unwrap();
  let TriggerSpec::Dies(filter)=parse_trigger_clause_lexed_unstacked(&tokens).unwrap() else {panic!("qualified source death needs filtered event")};
  assert!(filter.source); assert!(filter.nontoken); assert!(filter.card_types.contains(&crate::types::CardType::Creature));
  let bare=crate::lexer::lex_line("this creature dies",0).unwrap();
  assert!(matches!(parse_trigger_clause_lexed_unstacked(&bare).unwrap(),TriggerSpec::ThisDies));
 }
}

#[cfg(test)]
mod characteristic_gain_clause_tests {
    use super::*;
    use ironsmith_core::trigger_model::GainedCharacteristic as C;
    #[test]
    fn bounded_type_subtype_and_supertype_clauses_use_distinct_facts() {
        for (text, expected) in [
            ("a creature you control becomes a Rebel", C::Subtype(crate::types::Subtype::Rebel)),
            ("a creature you control becomes legendary", C::Supertype(crate::types::Supertype::Legendary)),
            ("an artifact becomes a creature", C::CardType(crate::types::CardType::Creature)),
        ] {
            let tokens = crate::lexer::lex_line(text, 0).unwrap();
            let TriggerSpec::CharacteristicGained(actual) =
                parse_trigger_clause_lexed_unstacked(&tokens).unwrap() else { panic!("typed transition fact: {text}") };
            assert_eq!(actual.characteristic, expected);
            assert_ne!(actual.filter, ObjectFilter::default());
        }
    }
    #[test]
    fn distinct_event_union_keeps_its_typed_gain_arm() {
        let tokens = crate::lexer::lex_line("you cast a creature spell or a creature you control becomes legendary", 0).unwrap();
        fn has_gain(trigger: &TriggerSpec) -> bool {
            match trigger {
                TriggerSpec::CharacteristicGained(_) => true,
                TriggerSpec::Either(left, right) => has_gain(left) || has_gain(right),
                TriggerSpec::AnyOf(branches) => branches.iter().any(has_gain),
                _ => false,
            }
        }
        let trigger = parse_trigger_clause_lexed_unstacked(&tokens).unwrap();
        assert!(matches!(trigger, TriggerSpec::Either(..) | TriggerSpec::AnyOf(..)));
        assert!(has_gain(&trigger));
    }
    #[test]
    fn transition_reader_does_not_claim_unrecognized_or_incomplete_suffix() {
        for text in ["a creature becomes a glittering", "a creature becomes legendary then", "a creature becomes"] {
            let tokens = crate::lexer::lex_line(text, 0).unwrap();
            assert!(parse_trigger_clause_lexed_unstacked(&tokens).is_err(), "{text}");
        }
    }
}
