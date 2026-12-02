use super::*;
use crate::cards::builders::{CharacteristicActionAst, GrantedAbilityAst};
use ironsmith_core::effect::BattlefieldEntryTypeChanges;

fn is_arrival_reference(target: &TargetAst) -> bool {
    matches!(target, TargetAst::Tagged(tag, _) if tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str())
}

/// CR 611.2e: a descriptive type rider belongs to the arrival itself. Only
/// permanent type, color, base P/T, and ability descriptions are owned here;
/// ordinary "becomes" and "gains" instructions retain their separate owners.
pub(crate) fn parse_entry_type_rider(
    tokens: &[OwnedLexToken],
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    if !tokens.iter().any(|token| token.matches_word("battlefield")) {
        return Ok(None);
    }
    let sentences = split_lexed_sentences(tokens);
    if let Some(program) = conditional_described_entry(&sentences)? {
        return Ok(Some(program));
    }
    for index in 1..sentences.len() {
        let rider = sentences[index];
        let view = crate::lexer::TokenWordView::new(rider);
        let all_words = view.word_refs();
        // A conditional is evaluated on the declared X, before replacing the entry.
        let copula_start = if all_words.starts_with(&["if", "x"]) {
            let Some(comma) = rider
                .iter()
                .position(|t| t.kind == crate::lexer::TokenKind::Comma)
            else {
                continue;
            };
            crate::lexer::token_word_refs(&rider[..comma]).len()
        } else {
            0
        };
        let words = &all_words[copula_start..];
        let plural = matches!(
            words,
            ["theyre" | "they're" | "they’re", ..]
                | ["they", "are" | "have", ..]
                | [
                    "those",
                    "permanents" | "creatures" | "cards",
                    "are" | "have",
                    ..
                ]
                | ["each", "of", "them", "is" | "has", ..]
                | [
                    "each",
                    "of",
                    "those",
                    "creatures" | "permanents" | "cards",
                    "is" | "has",
                    ..
                ]
        );
        if !plural
            && !matches!(
                words,
                ["it", "has" | "is", ..]
                    | ["it's" | "its" | "it’s", ..]
                    | ["that", "creature" | "permanent", "has" | "is", ..]
            )
        {
            continue;
        }
        // In "they're black Zombies ... and they gain decayed" only the
        // description travels with the cards. Keep the subsequent grant in order.
        let split = all_words.windows(3).position(|w| {
            matches!(
                w,
                ["and", "they", "gain" | "become"] | ["and", "it", "gains" | "becomes"]
            )
        });
        let end = split.unwrap_or(all_words.len());
        if all_words[copula_start..end]
            .iter()
            .any(|w| matches!(*w, "become" | "becomes" | "gain" | "gains"))
        {
            continue;
        }
        let Some(range) = view.token_span_for_words(0, end) else {
            continue;
        };
        let description = &rider[range];
        let Ok(parsed) = effect_sentences::parse_effect_sentences_lexed(description) else {
            continue;
        };
        let mut changes = BattlefieldEntryTypeChanges::default();
        let mut grants = Vec::new();
        let body = if copula_start > 0 {
            let [
                EffectAst::Conditionals(ConditionalEffectAst::Conditional {
                    predicate:
                        PredicateAst::ValueComparison {
                            left: Value::X,
                            operator: crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                            right: Value::Fixed(minimum),
                        },
                    if_true,
                    if_false,
                }),
            ] = parsed.as_slice()
            else {
                continue;
            };
            if !if_false.is_empty() || *minimum < 0 {
                continue;
            }
            changes.minimum_x = Some(*minimum as u32);
            if_true.as_slice()
        } else {
            parsed.as_slice()
        };
        if !collect_descriptions(body, &mut changes, &mut grants)
            || (changes.minimum_x.is_some() && !grants.is_empty())
        {
            continue;
        }
        // A descriptive entry rider can set base P/T and a creature subtype
        // without making the arriving permanent a creature (CR 205.3d, 208.3a).
        if !all_words[copula_start..end].iter().any(|word| matches!(*word, "creature" | "creatures")) {
            changes.added_card_types.retain(|ty| *ty != CardType::Creature);
        }
        let assemble = |slices: &[&[OwnedLexToken]]| {
            let mut tokens = Vec::new();
            for slice in slices {
                tokens.extend_from_slice(slice);
                tokens.push(OwnedLexToken::period(TextSpan::synthetic()));
            }
            tokens
        };
        let Ok(mut prior) =
            effect_sentences::parse_effect_sentences_lexed(&assemble(&sentences[..index]))
        else {
            continue;
        };
        if !attach_to_arrival(&mut prior, &changes, &grants, plural) {
            continue;
        }
        let mut suffix = Vec::new();
        if let Some(split) = split {
            let Some(range) = view.token_span_for_words(split + 1, all_words.len()) else {
                continue;
            };
            suffix.push(&rider[range]);
        }
        suffix.extend_from_slice(&sentences[index + 1..]);
        if !suffix.is_empty() {
            let Ok(tail) = effect_sentences::parse_effect_sentences_lexed(&assemble(&suffix))
            else {
                continue;
            };
            prior.extend(tail);
        }
        return Ok(Some(prior));
    }
    Ok(None)
}

/// The program reader's exact-type sentence ("It's a Treasure artifact with
/// "..." and it loses all other card types", Vraska, the Silencer) describes
/// the arrival printed just before it (CR 611.2e): fold it into that move's
/// entry characteristics so the object never enters with its old types.
/// Leaves `effects` untouched and returns false when no arrival owns it.
pub(crate) fn attach_described_entry(
    effects: &mut Vec<EffectAst>,
    description: &[EffectAst],
) -> bool {
    let mut changes = BattlefieldEntryTypeChanges::default();
    let mut grants = Vec::new();
    if !collect_descriptions(description, &mut changes, &mut grants) {
        return false;
    }
    let mut attached = effects.clone();
    if !attach_to_arrival(&mut attached, &changes, &grants, false) {
        return false;
    }
    *effects = attached;
    true
}

fn is_arrival_counter(effect: &EffectAst) -> bool {
    match effect {
        EffectAst::SourceSentence { effects, .. } => {
            !effects.is_empty() && effects.iter().all(is_arrival_counter)
        }
        EffectAst::SubjectVerb(SubjectVerbEffectAst {
            action:
                SubjectVerbActionAst::Counters(crate::cards::builders::CounterActionAst::PutCounters {
                    target,
                    ..
                }),
            ..
        }) => is_arrival_reference(target),
        _ => false,
    }
}

fn attach_to_arrival(
    effects: &mut [EffectAst],
    changes: &BattlefieldEntryTypeChanges,
    grants: &[GrantedAbilityAst],
    plural: bool,
) -> bool {
    for effect in effects.iter_mut().rev() {
        // A counter instruction on the entrant keeps its own timing.
        if is_arrival_counter(effect) {
            continue;
        }
        if let EffectAst::SubjectVerb(SubjectVerbEffectAst {
            subject,
            action:
                SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::ReturnAllToBattlefield {
                    filter,
                    tapped,
                    face_down: false,
                    controller,
                    verb_surface,
                    aura_attachment_filter: None,
                }),
        }) = effect
        {
            let mut movement = EffectAst::subject_verb_move_to_zone(
                TargetAst::Object(filter.clone(), None, None),
                Zone::Battlefield,
                false,
                *controller,
                *tapped,
                None,
            );
            if let EffectAst::SubjectVerb(m) = &mut movement {
                m.subject = subject.clone();
                if let SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::MoveToZone {
                    all,
                    verb_surface: verb,
                    ..
                }) = &mut m.action
                {
                    *all = true;
                    *verb = *verb_surface;
                }
            }
            *effect = movement;
        }
        if let EffectAst::SubjectVerb(SubjectVerbEffectAst {
            action:
                SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::ReturnToBattlefield {
                    target,
                    result_tag: None,
                    target_reference_surface,
                    from_graveyard_or_exile: false,
                    tapped,
                    transformed: false,
                    converted: false,
                    controller,
                    count_value: None,
                    as_aura: None,
                    top_only: false,
                    as_non_aura: false,
                    tapped_if: None,
                    noted_counters: None,
                }),
            subject,
        }) = effect
        {
            // "Return each creature card ..." keeps its set quantifier: the
            // move covers every matching card, not one chosen card.
            let each = matches!(target, TargetAst::Object(filter, None, None)
                if filter.union_surface.set_quantifier()
                    == Some(ironsmith_core::SetQuantifierSurface::Each));
            let mut movement = EffectAst::subject_verb_move_to_zone(
                target.clone(),
                Zone::Battlefield,
                false,
                *controller,
                *tapped,
                None,
            );
            if let EffectAst::SubjectVerb(movement) = &mut movement {
                movement.subject = subject.clone();
                if let SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::MoveToZone {
                    all,
                    verb_surface,
                    target_reference_surface: reference,
                    ..
                }) = &mut movement.action
                {
                    *all |= each;
                    *verb_surface = ironsmith_core::MoveToZoneVerbSurface::Return;
                    *reference = target_reference_surface.clone();
                }
            }
            *effect = movement;
        }
        if plural {
            match effect {
                EffectAst::Coordinated { effects, .. } => {
                    return effects
                        .iter_mut()
                        .all(|e| attach_to_arrival(std::slice::from_mut(e), changes, grants, true));
                }
                EffectAst::Coordination(coord) => {
                    return coord.members.iter_mut().all(|member| {
                        attach_to_arrival(&mut member.effects, changes, grants, true)
                    });
                }
                _ => {}
            }
        }
        return match effect {
            EffectAst::Coordination(coordination) => {
                coordination.members.last_mut().is_some_and(|member| {
                    attach_to_arrival(&mut member.effects, changes, grants, plural)
                })
            }
            EffectAst::SubjectVerb(SubjectVerbEffectAst {
                action:
                    SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::MoveToZone {
                        zone: Zone::Battlefield,
                        entry_type_changes,
                        entry_grants,
                        ..
                    }),
                ..
            }) => {
                let entry = entry_type_changes.get_or_insert_with(Default::default);
                if entry.minimum_x != changes.minimum_x
                    && *entry != BattlefieldEntryTypeChanges::default()
                {
                    return false;
                }
                entry_grants.extend_from_slice(grants);
                entry.minimum_x = changes.minimum_x;
                if let Some(pt) = changes.base_power_toughness {
                    entry.base_power_toughness = Some(pt);
                }
                entry
                    .color_changes
                    .extend(changes.color_changes.iter().copied());
                entry
                    .added_card_types
                    .extend(changes.added_card_types.iter().copied());
                entry
                    .added_subtypes
                    .extend(changes.added_subtypes.iter().copied());
                if let Some(types) = &changes.set_card_types {
                    if entry.set_card_types.is_some() {
                        return false;
                    }
                    entry.set_card_types = Some(types.clone());
                }
                for family in &changes.removed_subtype_families {
                    if !entry.removed_subtype_families.contains(family) {
                        entry.removed_subtype_families.push(*family);
                    }
                }
                true
            }
            EffectAst::Permissions(
                PermissionEffectAst::May { effects }
                | PermissionEffectAst::MayByPlayer { effects, .. },
            )
            | EffectAst::Sequence { effects }
            | EffectAst::SourceSentence { effects, .. }
            | EffectAst::Coordinated { effects, .. }
            | EffectAst::CommaThen { effects } => {
                attach_to_arrival(effects, changes, grants, plural)
            }
            EffectAst::Conditionals(ConditionalEffectAst::Conditional {
                if_true,
                if_false,
                ..
            }) if if_false.is_empty() => attach_to_arrival(if_true, changes, grants, plural),
            // "You may pay {1}. If you do, return that card to the
            // battlefield ... It's a Treasure artifact" (Vraska, the
            // Silencer): the gated arrival still owns the description.
            EffectAst::Conditionals(
                ConditionalEffectAst::IfResult { effects, .. }
                | ConditionalEffectAst::ResolvedIfResult { effects, .. }
                | ConditionalEffectAst::IfEffectResult {
                    if_true: effects, ..
                },
            ) => attach_to_arrival(effects, changes, grants, plural),
            _ => false,
        };
    }
    false
}

fn collect_descriptions(
    effects: &[EffectAst],
    changes: &mut BattlefieldEntryTypeChanges,
    grants: &mut Vec<GrantedAbilityAst>,
) -> bool {
    for effect in effects {
        match effect {
            EffectAst::Coordination(coordination) => {
                for member in &coordination.members {
                    if !collect_descriptions(&member.effects, changes, grants) {
                        return false;
                    }
                }
            }
            EffectAst::SubjectVerb(SubjectVerbEffectAst {
                action:
                    SubjectVerbActionAst::Characteristics(CharacteristicActionAst::AddSubtypes {
                        target,
                        subtypes,
                        duration: ironsmith_core::Until::Forever,
                    }),
                ..
            }) if is_arrival_reference(target) => {
                changes.added_subtypes.extend_from_slice(subtypes)
            }
            // "It's a Treasure artifact ... and it loses all other card
            // types": the arrival's replacement card types (CR 205.1a). A
            // subtype must correspond to one of its types (CR 205.3d).
            EffectAst::SubjectVerb(SubjectVerbEffectAst {
                action:
                    SubjectVerbActionAst::Characteristics(CharacteristicActionAst::SetCardTypes {
                        target,
                        card_types,
                        duration: ironsmith_core::Until::Forever,
                    }),
                ..
            }) if is_arrival_reference(target)
                && !card_types.is_empty()
                && changes.set_card_types.is_none() =>
            {
                use crate::types::{CardType, SubtypeFamily};
                for (card_type, family) in [
                    (CardType::Creature, SubtypeFamily::Creature),
                    (CardType::Land, SubtypeFamily::Land),
                    (CardType::Artifact, SubtypeFamily::Artifact),
                    (CardType::Enchantment, SubtypeFamily::Enchantment),
                    (CardType::Planeswalker, SubtypeFamily::Planeswalker),
                    (CardType::Battle, SubtypeFamily::Battle),
                ] {
                    if !card_types.contains(&card_type)
                        && !changes.removed_subtype_families.contains(&family)
                    {
                        changes.removed_subtype_families.push(family);
                    }
                }
                changes.set_card_types = Some(card_types.clone());
            }
            EffectAst::Sequence { effects }
            | EffectAst::Coordinated { effects, .. }
            | EffectAst::CommaThen { effects } => {
                if !collect_descriptions(effects, changes, grants) {
                    return false;
                }
            }
            EffectAst::SubjectVerb(SubjectVerbEffectAst {
                action:
                    SubjectVerbActionAst::Grants(GrantActionAst::GrantAbilitiesToTarget {
                        target,
                        abilities,
                        duration: ironsmith_core::Until::Forever,
                        condition: None,
                        only_if_absent: false,
                        ..
                    }),
                ..
            }) if is_arrival_reference(target) => grants.extend_from_slice(abilities),
            EffectAst::SubjectVerb(SubjectVerbEffectAst {
                action:
                    SubjectVerbActionAst::Characteristics(
                        CharacteristicActionAst::BecomeBasePtCreature {
                            target,
                            name_override: None,
                            add_supertypes,
                            remove_all_abilities: false,
                            remove_other_abilities: false,
                            base_power_toughness,
                            card_types,
                            subtypes,
                            subtype_families,
                            colors,
                            abilities,
                            granted_abilities,
                            preserve_other_types: true,
                            preserve_other_colors,
                            duration: ironsmith_core::Until::Forever,
                            ..
                        },
                    ),
                ..
            }) if is_arrival_reference(target)
                && add_supertypes.is_empty()
                && subtype_families.is_empty() =>
            {
                if let Some((p, t)) = base_power_toughness {
                    let (Value::Fixed(p), Value::Fixed(t)) = (p, t) else {
                        return false;
                    };
                    changes.base_power_toughness = Some((*p, *t));
                }
                changes.added_card_types.extend_from_slice(card_types);
                changes.added_subtypes.extend_from_slice(subtypes);
                if let Some(colors) = colors {
                    changes.color_changes.push(if *preserve_other_colors {
                        ironsmith_core::effect::BattlefieldEntryColorChange::Add(*colors)
                    } else {
                        ironsmith_core::effect::BattlefieldEntryColorChange::Set(*colors)
                    });
                }
                grants.extend_from_slice(granted_abilities);
                grants.extend(abilities.iter().cloned().map(|ability| {
                    GrantedAbilityAst::StaticAbility(Box::new(
                        crate::cards::builders::StaticAbilityAst::Static(ability),
                    ))
                }));
            }
            _ => return false,
        }
    }
    true
}

/// Choose one optional hand card, then describe its entry conditionally from
/// its pre-entry characteristics. The departure replacement is bound only
/// after the actual arrival, so it cannot affect a later incarnation.
fn conditional_described_entry(sentences:&[&[OwnedLexToken]])->Result<Option<Vec<EffectAst>>,CardTextError> {
    let [selection,shield,rider]=sentences else {return Ok(None);};
    let selection=crate::util::trim_edge_punctuation_tokens(selection);
    let view=crate::lexer::TokenWordView::new(selection);
    let words=view.word_refs();
    let Some(filter_words)=words.strip_prefix(&["you","may","put"])
        .and_then(|rest|rest.strip_suffix(&["from","your","hand","onto","the","battlefield"])) else {return Ok(None);};
    if filter_words.is_empty() {return Ok(None);}
    let Some(range)=view.token_span_for_words(3,3+filter_words.len()) else {return Ok(None);};
    let mut selection_filter=match parse_object_filter_lexed(&selection[range],false) {Ok(filter)=>filter,Err(_)=>return Ok(None)};
    let shield_words=crate::lexer::token_word_refs(shield);
    if shield_words.as_slice()!=["exile","that","permanent","if","it","would","leave","the","battlefield"] {return Ok(None);}
    let clean=crate::util::trim_edge_punctuation_tokens(rider);
    let view=crate::lexer::TokenWordView::new(clean);
    let words=view.word_refs();
    let start=if words.starts_with(&["if","its"]) || words.starts_with(&["if","it's"]) {2}
        else if words.starts_with(&["if","it","is"]) {3} else {return Ok(None);};
    let Some(enters)=words.windows(3).position(|part|part==["it","enters","as"]) else {return Ok(None);};
    if enters<=start || enters+3>=words.len() {return Ok(None);}
    let Some(gate_range)=view.token_span_for_words(start,enters) else {return Ok(None);};
    let gate_tokens=crate::lexer::trim_lexed_commas(&clean[gate_range]);
    let gate=match parse_object_filter_lexed(gate_tokens,false) {Ok(filter)=>filter,Err(_)=>return Ok(None)};
    let mut types=Vec::new();let mut subtypes=Vec::new();
    for word in &words[enters+3..] {
        if matches!(*word,"a"|"an"|"and") {continue;}
        if let Some(kind)=crate::util::parse_card_type(word) {types.push(kind);}
        else if let Some(kind)=crate::util::parse_subtype_flexible(word) {subtypes.push(kind);}
        else {return Ok(None);}
    }
    if types.is_empty() {return Ok(None);}
    let tag=helper_tag_for_tokens(selection,"conditional_entry_choice");
    selection_filter=selection_filter.in_zone(Zone::Hand).owned_by(PlayerFilter::You);
    let choice=EffectAst::ObjectChoices(ObjectChoiceEffectAst::ChooseTaggedObjectsInZone {
        filter:selection_filter,count:ChoiceCount::up_to(1),player:PlayerAst::You,
        tag:crate::tag::TagRef::of(tag.clone()),zone:Zone::Hand,
    });
    let move_card=EffectAst::subject_verb_move_to_zone(TargetAst::Tagged(crate::tag::TagRef::of(tag.clone()),None),Zone::Battlefield,false,ReturnControllerAst::Preserve,false,None);
    let mut described_move=move_card.clone();
    if let EffectAst::SubjectVerb(SubjectVerbEffectAst {action:SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::MoveToZone {entry_type_changes,..}),..})=&mut described_move {
        *entry_type_changes=Some(BattlefieldEntryTypeChanges {
            set_card_types:Some(types),added_subtypes:subtypes,
            removed_subtype_families:vec![crate::types::SubtypeFamily::Creature],..Default::default()
        });
    } else {return Ok(None);}
    let arrival=helper_tag_for_tokens(selection,"conditional_entry_arrival");
    let tag_arrival=|movement|EffectAst::TagAffected {
        effect:Box::new(movement),tag:crate::tag::TagRef::of(arrival.clone()),
    };
    let departure=||EffectAst::subject_verb_register_zone_replacement(
        TargetAst::Tagged(crate::tag::TagRef::of(arrival.clone()),None),Some(Zone::Battlefield),None,Zone::Exile,ZoneReplacementDurationAst::Persistent,
    );
    // Capture the actual new incarnation separately in either branch.
    let conditional=EffectAst::Conditionals(ConditionalEffectAst::Conditional {
        predicate:PredicateAst::TaggedMatches(crate::tag::TagRef::of(tag),gate),
        if_true:vec![tag_arrival(described_move),departure()],if_false:vec![tag_arrival(move_card),departure()],
    });
    for sentence in sentences {crate::word_claims::claim_tokens(sentence);}
    Ok(Some(vec![choice,conditional]))
}
