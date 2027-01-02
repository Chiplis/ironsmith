use super::super::grammar::effects::combat_shapes as combat_grammar;
use crate::cards::builders::DamageActionAst;
use crate::recognition::{ParseOutcome, RuleId};
use crate::registry::{
    HeadDiscriminator, RegistryCandidate, RegistryRuleMetadata, resolve_registry_candidates,
};

fn attach_tagged_filter(
    shape: combat_grammar::CombatAttachTaggedObjectShape,
) -> Option<ObjectFilter> {
    let mut filter = ObjectFilter::default();
    match shape {
        combat_grammar::CombatAttachTaggedObjectShape::Plain => return None,
        combat_grammar::CombatAttachTaggedObjectShape::Equipment => {
            filter.card_types.push(CardType::Artifact);
            filter.subtypes.push(Subtype::Equipment);
        }
        combat_grammar::CombatAttachTaggedObjectShape::Aura => {
            filter.card_types.push(CardType::Enchantment);
            filter.subtypes.push(Subtype::Aura);
        }
        combat_grammar::CombatAttachTaggedObjectShape::Artifact => {
            filter.card_types.push(CardType::Artifact);
        }
        combat_grammar::CombatAttachTaggedObjectShape::Enchantment => {
            filter.card_types.push(CardType::Enchantment);
        }
    }
    filter.zone = Some(Zone::Battlefield);
    filter.tagged_constraints.push(TaggedObjectConstraint {
        tag: (crate::tag::CompilerReferenceTag::It.bind()).into(),
        relation: TaggedOpbjectRelation::IsTaggedObject,
    });
    Some(filter)
}

fn parse_combat_player_damage_target(
    tokens: &[OwnedLexToken],
    allow_prefix: bool,
) -> Option<combat_grammar::CombatPlayerDamageTargetShape> {
    combat_grammar::parse_combat_player_damage_target_shape_lexed(tokens, allow_prefix)
}

fn combat_player_damage_target_effect(
    amount: Value,
    target: combat_grammar::CombatPlayerDamageTargetShape,
) -> EffectAst {
    match target {
        combat_grammar::CombatPlayerDamageTargetShape::EachPlayer => {
            EffectAst::ForEach(ForEachEffectAst::ForEachPlayer {
                effects: vec![EffectAst::subject_verb_damage(
                    amount,
                    TargetAst::Player(PlayerFilter::IteratedPlayer, None),
                )],
            })
        }
        combat_grammar::CombatPlayerDamageTargetShape::EachOtherPlayer => {
            EffectAst::ForEach(ForEachEffectAst::ForEachPlayersFiltered {
                sequential: false,
                filter: PlayerFilter::NotYou,
                effects: vec![EffectAst::subject_verb_damage(
                    amount,
                    TargetAst::Player(PlayerFilter::IteratedPlayer, None),
                )],
            })
        }
        combat_grammar::CombatPlayerDamageTargetShape::EachOpponent => {
            EffectAst::ForEach(ForEachEffectAst::ForEachOpponent {
                effects: vec![EffectAst::subject_verb_damage(
                    amount,
                    TargetAst::Player(PlayerFilter::IteratedPlayer, None),
                )],
            })
        }
        combat_grammar::CombatPlayerDamageTargetShape::EachOtherOpponent => {
            damage_each_other_opponent(amount)
        }
    }
}

fn combat_player_damage_target_filter(
    target: combat_grammar::CombatPlayerDamageTargetShape,
) -> PlayerFilter {
    match target {
        combat_grammar::CombatPlayerDamageTargetShape::EachPlayer => PlayerFilter::Any,
        combat_grammar::CombatPlayerDamageTargetShape::EachOtherPlayer => PlayerFilter::NotYou,
        combat_grammar::CombatPlayerDamageTargetShape::EachOpponent => PlayerFilter::Opponent,
        combat_grammar::CombatPlayerDamageTargetShape::EachOtherOpponent => {
            PlayerFilter::excluding(PlayerFilter::Opponent, PlayerFilter::DamagedPlayer)
        }
    }
}

fn combat_simple_damage_target_ast(
    shape: combat_grammar::CombatSimpleDamageTargetShape,
    tokens: &[OwnedLexToken],
) -> TargetAst {
    match shape {
        combat_grammar::CombatSimpleDamageTargetShape::DefaultAny => {
            TargetAst::PlayerOrPlaneswalker(PlayerFilter::Any, None)
        }
        // "that creature's controller" names the antecedent's controller; it
        // is a derived recipient, never a player target (CR 115.1).
        combat_grammar::CombatSimpleDamageTargetShape::CreatureController => TargetAst::Player(
            PlayerFilter::ControllerOf(crate::target::ObjectRef::tagged(
                crate::tag::CompilerReferenceTag::It.bind(),
            )),
            None,
        ),
        combat_grammar::CombatSimpleDamageTargetShape::IteratedPlayer => {
            TargetAst::Player(PlayerFilter::IteratedPlayer, span_from_tokens(tokens))
        }
    }
}

fn damage_each_other_opponent(amount: Value) -> EffectAst {
    EffectAst::ForEach(ForEachEffectAst::ForEachPlayersFiltered {
        sequential: false,
        filter: PlayerFilter::excluding(PlayerFilter::Opponent, PlayerFilter::DamagedPlayer),
        effects: vec![EffectAst::subject_verb_damage(
            amount,
            TargetAst::Player(PlayerFilter::IteratedPlayer, None),
        )],
    })
}

fn damage_to_embedded_target_controller(
    amount: Value,
    target_tokens: &[OwnedLexToken],
) -> Option<EffectAst> {
    let anchor =
        match combat_grammar::parse_combat_embedded_target_controller_shape_lexed(target_tokens)? {
            combat_grammar::CombatEmbeddedTargetControllerShape::Spell => {
                TargetAst::Spell(span_from_tokens(target_tokens))
            }
        };
    let recipient = TargetAst::Player(
        PlayerFilter::ControllerOf(crate::target::ObjectRef::tagged(
            crate::tag::CompilerReferenceTag::It.bind(),
        )),
        None,
    );
    Some(EffectAst::Sequence {
        effects: vec![
            EffectAst::subject_verb_target_only(anchor),
            EffectAst::subject_verb_damage(amount, recipient),
        ],
    })
}

pub fn parse_attach_object_phrase(tokens: &[OwnedLexToken]) -> Result<TargetAst, CardTextError> {
    let object_span = span_from_tokens(tokens);
    let shape = combat_grammar::parse_combat_attach_object_shape_lexed(tokens)
        .ok_or_else(|| CardTextError::ParseError("missing object to attach".to_string()))?;
    if crate::lexer::parser_token_word_refs(tokens) == crate::preprocess::GRANTING_SOURCE_SURFACE_WORDS {
        crate::word_claims::claim_tokens(tokens);
    }
    match shape {
        combat_grammar::CombatAttachObjectShape::Source => Ok(TargetAst::Source(object_span)),
        // "attach Shifting Shadow to it" (Shifting Shadow, Nettlevine
        // Blight): the card's own name keeps its authored surface so lowering
        // can bind a quoted granted ability's reference to the granting Aura
        // (CR 113.3) instead of the creature that has the ability.
        combat_grammar::CombatAttachObjectShape::NameLikeSource => {
            // A name-like shape alone is insufficient. Only the card's own
            // verified alias accounts for this source operand.
            let words = crate::lexer::token_word_refs(tokens);
            crate::word_claims::read_card_alias(&words);
            Ok(TargetAst::Object(
                ObjectFilter::source_with_surface(crate::target::SourceReferenceSurface::FullName(
                    words.join(" "),
                )),
                None,
                object_span,
            ))
        }
        combat_grammar::CombatAttachObjectShape::Tagged(shape) => {
            if let Some(tagged_filter) = attach_tagged_filter(shape) {
                Ok(TargetAst::Object(tagged_filter, None, None))
            } else {
                Ok(TargetAst::Tagged(
                    crate::tag::CompilerReferenceTag::It.bind(),
                    object_span,
                ))
            }
        }
        combat_grammar::CombatAttachObjectShape::All { object_tokens } => {
            let mut filter = parse_object_filter(object_tokens, false)?;
            if filter.zone.is_none() {
                filter.zone = Some(Zone::Battlefield);
            }
            Ok(TargetAst::Object(filter, None, None))
        }
        combat_grammar::CombatAttachObjectShape::Counted {
            count,
            object_tokens,
            starts_with_target,
        } => {
            let target = if starts_with_target {
                parse_target_phrase(object_tokens)?
            } else {
                let mut filter = parse_object_filter(object_tokens, false)?;
                if filter.zone.is_none() {
                    filter.zone = Some(Zone::Battlefield);
                }
                TargetAst::Object(filter, None, None)
            };
            Ok(TargetAst::WithCount(Box::new(target), count))
        }
        combat_grammar::CombatAttachObjectShape::Target { target_tokens }
        | combat_grammar::CombatAttachObjectShape::GeneralTarget { target_tokens } => {
            parse_target_phrase(target_tokens)
        }
    }
}
pub fn parse_attach(tokens: &[OwnedLexToken]) -> Result<EffectAst, CardTextError> {
    let clause = crate::lexer::token_word_refs(tokens).join(" ");
    let shape =
        combat_grammar::parse_combat_attach_clause_shape_lexed(tokens).map_err(|error| {
            let message = match error {
                combat_grammar::CombatAttachClauseError::MissingDestination => {
                    format!("attach clause missing destination (clause: '{clause}')")
                }
                combat_grammar::CombatAttachClauseError::MissingObjectOrDestination => {
                    if tokens.is_empty() {
                        "attach clause missing object and destination".to_string()
                    } else {
                        format!("attach clause missing object or destination (clause: '{clause}')")
                    }
                }
            };
            CardTextError::ParseError(message)
        })?;

    match shape {
        combat_grammar::CombatAttachClauseShape::ImplicitSource { target_tokens } => {
            Ok(EffectAst::subject_verb_attach(
                TargetAst::Source(None),
                parse_target_phrase(target_tokens)?,
            ))
        }
        combat_grammar::CombatAttachClauseShape::DestinationFirstTagged {
            tagged_tokens,
            object_tokens,
        } => {
            let target = TargetAst::Tagged(
                crate::tag::CompilerReferenceTag::It.bind(),
                span_from_tokens(tagged_tokens),
            );
            let object = parse_attach_object_phrase(object_tokens)?;
            Ok(EffectAst::subject_verb_attach(object, target))
        }
        combat_grammar::CombatAttachClauseShape::Standard {
            object_tokens,
            target_tokens,
            triggering_object_to_token,
            target_is_tagged,
        } => {
            if triggering_object_to_token {
                return Ok(EffectAst::subject_verb_attach(
                    TargetAst::Tagged(
                        crate::tag::CompilerReferenceTag::Triggering.bind(),
                        span_from_tokens(object_tokens),
                    ),
                    TargetAst::Tagged(
                        crate::tag::CompilerReferenceTag::It.bind(),
                        span_from_tokens(target_tokens),
                    ),
                ));
            }
            if let Some(host_tokens) =
                grammar::match_word_prefix(object_tokens, &["all", "auras", "enchanting"])
            {
                let destination_words = crate::lexer::token_word_refs(target_tokens);
                if crate::word_primitives::parse_any_sequence_complete(
                    &destination_words,
                    &[
                        &["another", "permanent", "with", "same", "controller"],
                        &["another", "permanent", "with", "the", "same", "controller"],
                    ],
                ) {
                    let host = parse_target_phrase(host_tokens)?;
                    let mut aura_filter = ObjectFilter::permanent().in_zone(Zone::Battlefield);
                    aura_filter.subtypes.push(Subtype::Aura);
                    aura_filter.tagged_constraints.push(TaggedObjectConstraint {
                        tag: (crate::tag::CompilerReferenceTag::It.bind()).into(),
                        relation: TaggedOpbjectRelation::AttachedToTaggedObject,
                    });

                    let mut destination = ObjectFilter::permanent().in_zone(Zone::Battlefield);
                    for relation in [
                        TaggedOpbjectRelation::SameControllerAsTagged,
                        TaggedOpbjectRelation::IsNotTaggedObject,
                    ] {
                        destination.tagged_constraints.push(TaggedObjectConstraint {
                            tag: (crate::tag::CompilerReferenceTag::It.bind()).into(),
                            relation,
                        });
                    }

                    return Ok(EffectAst::Sequence {
                        effects: vec![
                            EffectAst::subject_verb_target_only(host),
                            EffectAst::subject_verb_attach(
                                TargetAst::Object(aura_filter, None, None),
                                TargetAst::Object(destination, None, None),
                            ),
                        ],
                    });
                }
            }
            // "Attach target Aura attached to a permanent to another permanent
            // with the same controller" (Simic Guildmage): the destination is
            // chosen on resolution among permanents controlled by the
            // controller of the Aura's current host, excluding that host.
            if !target_is_tagged
                && object_tokens.first().is_some_and(|token| token.is_word("target"))
                && crate::word_primitives::parse_any_sequence_complete(
                    &crate::lexer::token_word_refs(target_tokens),
                    &[
                        &["another", "permanent", "with", "same", "controller"],
                        &["another", "permanent", "with", "the", "same", "controller"],
                    ],
                )
            {
                let aura = parse_attach_object_phrase(object_tokens)?;
                let aura_tag = crate::util::helper_tag_for_tokens(object_tokens, "moved_aura");
                let host_tag = crate::util::helper_tag_for_tokens(object_tokens, "aura_host");
                let mut host = ObjectFilter::permanent().in_zone(Zone::Battlefield);
                host.with_attached_object =
                    Some(Box::new(ObjectFilter::tagged(aura_tag.clone())));
                let mut destination = ObjectFilter::permanent().in_zone(Zone::Battlefield);
                for relation in [
                    TaggedOpbjectRelation::SameControllerAsTagged,
                    TaggedOpbjectRelation::IsNotTaggedObject,
                ] {
                    destination.tagged_constraints.push(TaggedObjectConstraint {
                        tag: host_tag.key.clone(),
                        relation,
                    });
                }
                return Ok(EffectAst::Sequence {
                    effects: vec![
                        EffectAst::TagAffected {
                            effect: Box::new(EffectAst::subject_verb_target_only(aura)),
                            tag: aura_tag.clone(),
                        },
                        EffectAst::subject_verb_tag_matching_objects(
                            host,
                            vec![Zone::Battlefield],
                            host_tag,
                        ),
                        EffectAst::subject_verb_attach(
                            TargetAst::Tagged(aura_tag, span_from_tokens(object_tokens)),
                            TargetAst::Object(destination, None, None),
                        ),
                    ],
                });
            }
            let object = parse_attach_object_phrase(object_tokens)?;
            if !target_is_tagged
                && let Some(target) =
                    attach_to_another_permanent_of_attached_host_type(&object, target_tokens)
            {
                return Ok(EffectAst::subject_verb_attach(object, target));
            }
            let mut target = if target_is_tagged {
                TargetAst::Tagged(
                    crate::tag::CompilerReferenceTag::It.bind(),
                    span_from_tokens(target_tokens),
                )
            } else if matches!(
                crate::lexer::token_word_refs(target_tokens).as_slice(),
                ["one", "of", "your", "opponents"] | ["an", "opponent"]
            ) {
                // "attach a Curse attached to you to one of your opponents"
                // (Lynde, Cheerful Tormentor): an untargeted opponent chosen
                // as the effect resolves.
                crate::word_claims::claim_tokens(target_tokens);
                TargetAst::Player(crate::target::PlayerFilter::Opponent, None)
            } else if let Some(player) = match crate::lexer::token_word_refs(target_tokens).as_slice() {
                ["an", "opponent", "of", "your", "choice"] | ["opponent", "of", "your", "choice"] => {
                    Some(crate::target::PlayerFilter::Opponent)
                }
                ["a", "player", "of", "your", "choice"] | ["player", "of", "your", "choice"] => {
                    Some(crate::target::PlayerFilter::Any)
                }
                _ => None,
            } {
                // "attach it to an opponent of your choice" (The Unluckiest
                // Planeswalker): an untargeted player chosen as the effect
                // resolves.
                crate::word_claims::claim_tokens(target_tokens);
                TargetAst::Player(player, None)
            } else {
                parse_target_phrase(target_tokens)?
            };
            if crate::grammar::filters::reference_tag_stage::has_plural_object_head_surface(
                target_tokens,
            ) && let Some(filter) =
                crate::effect_sentences::zone_counter_helpers::target_object_filter_mut(&mut target)
            {
                filter.set_plural_object_noun_surface(true);
            }
            Ok(EffectAst::subject_verb_attach(object, target))
        }
    }
}
/// "Attach target Aura attached to a creature or land to another permanent of
/// that type" (Enchantment Alteration): "that type" is the card type of the
/// object the targeted Aura is attached to (one of the listed types), and
/// "another" excludes that object.
fn attach_to_another_permanent_of_attached_host_type(
    object: &TargetAst,
    target_tokens: &[OwnedLexToken],
) -> Option<TargetAst> {
    let words = crate::lexer::token_word_refs(target_tokens);
    if !crate::word_primitives::parse_any_sequence_complete(
        &words,
        &[&["another", "permanent", "of", "that", "type"]],
    ) {
        return None;
    }
    let mut object = object.clone();
    let attached_filter =
        crate::effect_sentences::zone_counter_helpers::target_object_filter_mut(&mut object)?;
    let host = attached_filter.attached_to_object.as_deref()?;
    let mut host_types = host.card_types.clone();
    for branch in &host.any_of {
        for card_type in &branch.card_types {
            if !host_types.contains(card_type) {
                host_types.push(*card_type);
            }
        }
    }
    if host_types.is_empty() {
        return None;
    }
    let mut attached_target = ObjectFilter::default();
    attached_target.is_target_object = true;
    let mut current_host = ObjectFilter::permanent().in_zone(Zone::Battlefield);
    current_host.with_attached_object = Some(Box::new(attached_target.clone()));
    let mut destination = ObjectFilter::permanent().in_zone(Zone::Battlefield);
    destination.card_types = host_types;
    destination
        .characteristic_relations
        .push(crate::target::ObjectCharacteristicRelation::shares(
            vec![crate::target::ObjectCharacteristic::CardType],
            current_host,
        ));
    destination.without_attached_object = Some(Box::new(attached_target));
    Some(TargetAst::Object(destination, None, None))
}

fn parse_attached_object_reference(tokens: &[OwnedLexToken]) -> Option<TargetAst> {
    let shape = combat_grammar::parse_attached_object_reference_tokens(tokens)?;
    let tag = match shape.tag {
        combat_grammar::AttachedObjectReferenceTag::Enchanted => {
            crate::tag::CompilerReferenceTag::Enchanted.bind()
        }
        combat_grammar::AttachedObjectReferenceTag::Equipped => {
            crate::tag::CompilerReferenceTag::Equipped.bind()
        }
    };
    let mut filter = match shape.kind {
        combat_grammar::AttachedObjectReferenceKind::Equipment => {
            let mut filter = ObjectFilter::permanent();
            filter.card_types.push(CardType::Artifact);
            filter.subtypes.push(Subtype::Equipment);
            filter
        }
        combat_grammar::AttachedObjectReferenceKind::Artifact => {
            let mut filter = ObjectFilter::permanent();
            filter.card_types.push(CardType::Artifact);
            filter
        }
        combat_grammar::AttachedObjectReferenceKind::Creature => ObjectFilter::creature(),
        combat_grammar::AttachedObjectReferenceKind::Enchantment => {
            let mut filter = ObjectFilter::permanent();
            filter.card_types.push(CardType::Enchantment);
            filter
        }
        combat_grammar::AttachedObjectReferenceKind::Land => ObjectFilter::land(),
        combat_grammar::AttachedObjectReferenceKind::Permanent => ObjectFilter::permanent(),
    }
    .match_tagged(tag, TaggedOpbjectRelation::IsTaggedObject);
    filter.zone = Some(Zone::Battlefield);
    Some(TargetAst::Object(filter, None, None))
}

pub fn parse_unattach(tokens: &[OwnedLexToken]) -> Result<EffectAst, CardTextError> {
    if tokens.is_empty() {
        return Err(CardTextError::ParseError(
            "unattach clause missing object".to_string(),
        ));
    }

    let object_tokens = trim_commas(tokens);
    if object_tokens.is_empty() {
        return Err(CardTextError::ParseError(
            "unattach clause missing object".to_string(),
        ));
    }

    if let Some(target_tokens) =
        grammar::match_word_prefix(&object_tokens, &["all", "equipment", "from"])
    {
        let target = parse_target_phrase(target_tokens)?;
        let mut equipment_filter = ObjectFilter::permanent();
        equipment_filter.card_types.push(CardType::Artifact);
        equipment_filter.subtypes.push(Subtype::Equipment);
        equipment_filter.zone = Some(Zone::Battlefield);
        equipment_filter
            .tagged_constraints
            .push(TaggedObjectConstraint {
                tag: (crate::tag::CompilerReferenceTag::It.bind()).into(),
                relation: TaggedOpbjectRelation::AttachedToTaggedObject,
            });

        return Ok(EffectAst::Sequence {
            effects: vec![
                EffectAst::subject_verb_target_only(target),
                EffectAst::subject_verb_unattach(TargetAst::WithCount(
                    Box::new(TargetAst::Object(equipment_filter, None, None)),
                    ChoiceCount::any_number(),
                )),
            ],
        });
    }

    // "unattach an Equipment from a creature you control": the host is an
    // independent selection (the later "that creature" antecedent), and the
    // detached object must be attached to that host.
    if let Some(from_idx) = object_tokens.iter().position(|token| token.matches_word("from"))
        && from_idx > 0
        && from_idx + 1 < object_tokens.len()
    {
        let mut attachment = parse_target_phrase(&object_tokens[..from_idx])?;
        let mut host = parse_target_phrase(&object_tokens[from_idx + 1..])?;
        if let Some(attachment_filter) = target_object_filter_mut(&mut attachment)
            && let Some(host_filter) = target_object_filter_mut(&mut host)
        {
            if host_filter.with_attached_object.is_none() {
                let mut required = attachment_filter.clone();
                required.zone = None;
                host_filter.with_attached_object = Some(Box::new(required));
            }
            attachment_filter
                .tagged_constraints
                .push(TaggedObjectConstraint {
                    tag: (crate::tag::CompilerReferenceTag::It.bind()).into(),
                    relation: TaggedOpbjectRelation::AttachedToTaggedObject,
                });
            // The "from" naming the host the attachment is detached from.
            crate::word_claims::claim_tokens(&object_tokens[from_idx..=from_idx]);
            return Ok(EffectAst::Sequence {
                effects: vec![
                    EffectAst::subject_verb_target_only(host),
                    EffectAst::subject_verb_unattach(attachment),
                ],
            });
        }
    }

    let object = parse_attached_object_reference(&object_tokens)
        .map(Ok)
        .unwrap_or_else(|| parse_target_phrase(&object_tokens))?;
    Ok(EffectAst::subject_verb_unattach(object))
}

fn target_object_filter_mut(target: &mut TargetAst) -> Option<&mut ObjectFilter> {
    match target {
        TargetAst::Object(filter, _, _) => Some(filter),
        TargetAst::WithCount(inner, _) | TargetAst::WithCountValue(inner, _, _) => {
            target_object_filter_mut(inner)
        }
        _ => None,
    }
}

pub fn damage_clause_has_terminal_unpreventable_rider(tokens: &[OwnedLexToken]) -> bool {
    crate::grammar::effects::clause_dispatch_shapes::split_terminal_unpreventable_damage_rider(
        tokens,
    )
    .is_some()
}

fn strip_terminal_unpreventable_damage_rider(tokens: &[OwnedLexToken]) -> &[OwnedLexToken] {
    crate::grammar::effects::clause_dispatch_shapes::split_terminal_unpreventable_damage_rider(
        tokens,
    )
    .unwrap_or(tokens)
}

pub fn mark_damage_ast_unpreventable(effect: &mut EffectAst) {
    if let EffectAst::SubjectVerb(subject_verb) = effect {
        match &mut subject_verb.action {
            SubjectVerbActionAst::Damage(DamageActionAst::DealDamage { unpreventable, .. })
            | SubjectVerbActionAst::Damage(DamageActionAst::DealDamageEqualToPower {
                unpreventable,
                ..
            }) => {
                *unpreventable = true;
            }
            _ => {}
        }
    }
    crate::model::visit::for_each_nested_effects_mut(effect, true, |nested| {
        for nested_effect in nested {
            mark_damage_ast_unpreventable(nested_effect);
        }
    });
}

pub fn parse_delegated_damage_target(tokens: &[OwnedLexToken]) -> Result<Option<EffectAst>, CardTextError> {
    if !tokens.iter().any(|token| token.matches_word("damage")) {
        return Ok(None);
    }
    // Each member of a damage fanout owns its own target and chooser.
    if crate::grammar::effects::parse_serial_damage_fanout_tokens(tokens)?.is_some() {
        return Ok(None);
    }
    // A redirect owns its delegated destination and remembers that choice.
    // Stripping the chooser here would announce the destination twice.
    if crate::grammar::effects::clause_pattern_shapes::parse_redirect_next_damage_tokens(tokens).is_some() {
        return Ok(None);
    }
    // "deals 1 damage to any target of an opponent's choice" (Karplusan
    // Minotaur): an opponent announces the target (CR 115.4, 601.2c). The
    // delegated declaration precedes the damage, which reuses that same
    // declared target (the Pandemonium delegated-chooser shape).
    if let Some(to_idx) = tokens.iter().rposition(|token| token.matches_word("to"))
        && tokens[to_idx + 1..].iter().any(|token| token.matches_word("target"))
        && let Some(choice) = crate::grammar::choices::parse_possessive_object_choice_tokens(
            &tokens[to_idx + 1..],
        )
        && choice.actor == crate::grammar::choices::PossessiveObjectChoiceActor::Opponent
    {
        let target = parse_target_phrase(&choice.object_tokens)?;
        let mut damage_tokens = tokens[..=to_idx].to_vec();
        damage_tokens.extend_from_slice(&choice.object_tokens);
        let damage = if damage_tokens.iter().any(|token| token.matches_any_word(&["deal", "deals"])) {
            // The document entry point supplies the source and verb; the verb
            // handler supplies only its body. Preserve the source in either route.
            EffectAst::Sequence { effects: crate::effect_sentences::parse_effect_sentence_lexed(&damage_tokens)? }
        } else {
            parse_deal_damage(&damage_tokens)?
        };
        return Ok(Some(EffectAst::Sequence {
            effects: vec![
                EffectAst::subject_verb(
                    crate::cards::builders::SubjectVerbRoleAst::Chooser,
                    crate::cards::builders::PlayerAst::Opponent,
                    crate::cards::builders::SubjectVerbActionAst::TargetOnly {
                        target,
                        explicit_declaration: true,
                    },
                ),
                damage,
            ],
        }));
    }
    Ok(None)
}

pub fn parse_deal_damage(tokens: &[OwnedLexToken]) -> Result<EffectAst, CardTextError> {
    if let Some(and) = tokens.windows(3).position(|window|
        window[0].matches_word("and") && window[1].matches_word("you")
            && window[2].matches_any_word(&["gain", "lose"]))
    {
        let mut effects = vec![parse_deal_damage(&tokens[..and])?];
        effects.extend(crate::effect_sentences::chain_carry::parse_effect_chain_lexed(&tokens[and + 1..])?);
        return Ok(EffectAst::Sequence { effects });
    }
    // A verb body has lost its explicit source/verb prefix. Restore that
    // context before parsing a fanout so each recipient retains its chooser
    // and reflexive recipients still denote the ability's source.
    thread_local! {
        static IN_COMPOUND_FANOUT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    let trimmed = crate::util::trim_edge_punctuation_tokens(tokens);
    if !IN_COMPOUND_FANOUT.with(std::cell::Cell::get)
        && trimmed.iter().any(|token| token.matches_word("and"))
    {
        let mut sentence = crate::lexer::synthetic_word_tokens(["this", "creature", "deals"]);
        sentence.extend_from_slice(trimmed);
        IN_COMPOUND_FANOUT.with(|flag| flag.set(true));
        let parsed =
            crate::effect_sentences::fanout_family::parse_compound_damage_fanout_sentence(&sentence);
        IN_COMPOUND_FANOUT.with(|flag| flag.set(false));
        if let Some(effects) = parsed?
            && !effects.is_empty()
        {
            return Ok(if effects.len() == 1 {
                effects.into_iter().next().expect("one fanout effect")
            } else {
                EffectAst::Sequence { effects }
            });
        }
    }
    if let Some(effect) = parse_delegated_damage_target(tokens)? {
        return Ok(effect);
    }
    let has_unpreventable_rider = damage_clause_has_terminal_unpreventable_rider(tokens);
    let parse_tokens = if has_unpreventable_rider {
        strip_terminal_unpreventable_damage_rider(tokens)
    } else {
        tokens
    };
    let mut effect = parse_deal_damage_inner(parse_tokens)?;
    if has_unpreventable_rider {
        mark_damage_ast_unpreventable(&mut effect);
    }
    Ok(effect)
}

pub fn is_historical_player_object_damage_recipient_clause(tokens: &[OwnedLexToken]) -> bool {
    let shape = combat_grammar::parse_combat_damage_head_shape_lexed(tokens);
    let Some((_, amount_used)) = parse_value(shape.body_tokens) else {
        return false;
    };
    matches!(
        combat_grammar::parse_combat_damage_target_shape_lexed(shape.body_tokens, amount_used),
        Ok(combat_grammar::CombatDamageTargetShape::HistoricalDamageRecipients { .. })
    )
}

/// One recipient chosen during resolution: the prior player or a planeswalker
/// controlled by that same player. The `or` stays inside the damage action.
pub fn is_prior_player_or_controlled_planeswalker_damage_clause(tokens: &[OwnedLexToken]) -> bool {
    let head = combat_grammar::parse_combat_damage_head_shape_lexed(tokens);
    let target = if let Some(equal) = combat_grammar::parse_combat_damage_equal_shape_lexed(head.body_tokens) {
        equal.target_tokens
    } else {
        let Some((_, used)) = parse_value(head.body_tokens) else { return false; };
        let Ok(combat_grammar::CombatDamageTargetShape::General { target_tokens }) =
            combat_grammar::parse_combat_damage_target_shape_lexed(head.body_tokens, used)
        else { return false; };
        target_tokens
    };
    let words = crate::lexer::token_word_refs(target).into_iter().filter(|word| *word != "a").collect::<Vec<_>>();
    if !matches!(words.as_slice(),
        ["that", "player", "or", "planeswalker", "that", "player", "controls"]
        | ["that", "player", "or", "planeswalker", "they", "control"])
    { return false; }
    matches!(parse_target_phrase(target), Ok(TargetAst::ObjectOrPlayer(filter, PlayerFilter::IteratedPlayer, _))
        if filter == ObjectFilter::default().in_zone(Zone::Battlefield)
            .with_type(CardType::Planeswalker).controlled_by(PlayerFilter::IteratedPlayer))
}

/// "that player and each creature that player controls" (Cerebral
/// Eruption): a named player recipient plus a quantified object set. The
/// player half is an ordinary player reference or target; the object half is
/// a battlefield filter.
pub(crate) fn parse_player_and_each_object_recipients(
    target_tokens: &[OwnedLexToken],
) -> Result<Option<(TargetAst, ObjectFilter)>, CardTextError> {
    let Some((and_idx, (), after)) = crate::grammar::primitives::find_prefix(target_tokens, || {
        crate::grammar::primitives::phrase(&["and", "each"])
    }) else {
        return Ok(None);
    };
    if and_idx == 0
        || after.is_empty()
        || after
            .first()
            .is_some_and(|token| token.is_any_word(&["player", "players", "opponent", "opponents"]))
    {
        return Ok(None);
    }
    let Ok(player @ (TargetAst::Player(..) | TargetAst::PlayerOrPlaneswalker(..))) =
        parse_target_phrase(&target_tokens[..and_idx])
    else {
        return Ok(None);
    };
    let Ok(mut filter) = parse_object_filter(after, false) else {
        return Ok(None);
    };
    if filter.zone.is_none() {
        filter.zone = Some(Zone::Battlefield);
    }
    Ok(Some((player, filter)))
}

/// "each creature and each planeswalker": two independently quantified
/// object sets damaged by one simultaneous event. Player sets ("and each
/// player/opponent") are owned by the player-damage readings instead.
pub(crate) fn parse_each_object_set_union(
    filter_tokens: &[OwnedLexToken],
) -> Result<Option<ObjectFilter>, CardTextError> {
    let Some((and_idx, (), after)) = crate::grammar::primitives::find_prefix(filter_tokens, || {
        crate::grammar::primitives::phrase(&["and", "each"])
    }) else {
        return Ok(None);
    };
    if and_idx == 0
        || after.is_empty()
        || after
            .first()
            .is_some_and(|token| token.is_any_word(&["player", "players", "opponent", "opponents", "other"]))
        || crate::grammar::primitives::find_prefix(after, || {
            crate::grammar::primitives::phrase(&["and", "each"])
        })
        .is_some()
    {
        return Ok(None);
    }
    let (Ok(mut left), Ok(mut right)) = (
        parse_object_filter(&filter_tokens[..and_idx], false),
        parse_object_filter(after, false),
    ) else {
        return Ok(None);
    };
    for branch in [&mut left, &mut right] {
        if branch.zone.is_none() {
            branch.zone = Some(Zone::Battlefield);
        }
    }
    Ok(Some(ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
        zone: Some(Zone::Battlefield),
        any_of: vec![left, right],
        ..Default::default()
    })))
}

fn parse_damage_each_filter(
    filter_tokens: &[OwnedLexToken],
) -> Result<ObjectFilter, CardTextError> {
    if let Some(union) = parse_each_object_set_union(filter_tokens)? {
        return Ok(union);
    }
    if let Some(shape) = combat_grammar::parse_combat_except_filter_shape_lexed(filter_tokens) {
        let mut included = parse_object_filter(shape.included_filter_tokens, false)?;
        let excluded = parse_object_filter(shape.excluded_filter_tokens, false)?;
        if excluded.controller.is_some()
            && excluded.static_abilities.len() == 1
            && excluded.excluded_static_abilities.is_empty()
        {
            let mut excluded_basis = excluded.clone();
            excluded_basis.controller = None;
            excluded_basis.static_abilities.clear();
            excluded_basis.union_surface = included.union_surface.clone();
            if excluded_basis == included {
                included.any_of = vec![
                    ObjectFilter::default().controlled_by(
                        if excluded.controller == Some(PlayerFilter::You) {
                            PlayerFilter::NotYou
                        } else {
                            PlayerFilter::excluding(
                                PlayerFilter::Any,
                                excluded.controller.clone().unwrap(),
                            )
                        },
                    ),
                    ObjectFilter::default().without_static_ability(excluded.static_abilities[0]),
                ];
                return Ok(included);
            }
        }
        // "each creature except for tokens you control" (Ajani Unrelenting):
        // the survivors are the included objects that are nontoken or that
        // you don't control.
        if excluded.controller == Some(PlayerFilter::You)
            && excluded.token
            && !excluded.nontoken
            && included.any_of.is_empty()
        {
            let mut residue = excluded.clone();
            residue.controller = None;
            residue.token = false;
            residue
                .card_types
                .retain(|card_type| !included.card_types.contains(card_type));
            residue.union_surface = ObjectFilter::default().union_surface;
            if residue == ObjectFilter::default() {
                let mut nontoken = ObjectFilter::default();
                nontoken.nontoken = true;
                included.any_of = vec![
                    ObjectFilter::default().controlled_by(PlayerFilter::NotYou),
                    nontoken,
                ];
                return Ok(included);
            }
        }
        // Any other exclusion would be read into the included filter by the
        // whole-phrase parser below, inverting it.
        return Err(CardTextError::ParseError(format!(
            "unsupported damage exclusion clause (clause: '{}')",
            crate::lexer::token_word_refs(filter_tokens).join(" ")
        )));
    }
    let mut filter = parse_object_filter(filter_tokens, false)?;
    let words = crate::lexer::token_word_refs(filter_tokens);
    if words.first() == Some(&"those")
        || crate::word_primitives::parse_sequence_prefix(&words, &["of", "those"])
    {
        // "Each of those creatures" refers only to the set produced by the
        // preceding instruction. The quantifier surface alone is display data.
        if filter.tagged_constraints.is_empty() {
            filter.tagged_constraints.push(TaggedObjectConstraint {
                tag: crate::tag::CompilerReferenceTag::It.bind().into(),
                relation: TaggedOpbjectRelation::IsTaggedObject,
            });
        }
        filter.set_set_quantifier_surface(Some(ironsmith_core::SetQuantifierSurface::Those));
    }
    Ok(filter)
}

/// "deals damage to each opponent who controls more lands than you equal to
/// the difference" (Spiteful Repossession) / "deals 2 damage to each opponent
/// who controls more creatures than you": each such opponent is dealt the
/// damage; "the difference" is that opponent's count minus yours. The
/// opponent qualifier is a player condition, never an object filter.
fn parse_damage_each_opponent_controlling_more_than_you(
    tokens: &[OwnedLexToken],
) -> Result<Option<EffectAst>, CardTextError> {
    let tokens = crate::util::trim_edge_punctuation_tokens(tokens);
    let Some(damage_idx) = tokens.iter().position(|token| token.matches_word("damage")) else {
        return Ok(None);
    };
    const HEAD: &[&str] = &["to", "each", "opponent", "who", "controls", "more"];
    let after_damage = &tokens[damage_idx + 1..];
    if after_damage.len() <= HEAD.len()
        || !after_damage
            .iter()
            .zip(HEAD)
            .all(|(token, word)| token.is_word(word))
    {
        return Ok(None);
    }
    let rest = &after_damage[HEAD.len()..];
    let Some(than_idx) = rest.windows(2).position(|window| {
        window[0].matches_word("than") && window[1].matches_word("you")
    }) else {
        return Ok(None);
    };
    if than_idx == 0 {
        return Ok(None);
    }
    let mut counted = parse_object_filter(&rest[..than_idx], false)?;
    counted.zone = Some(Zone::Battlefield);
    let theirs = counted.clone().controlled_by(PlayerFilter::IteratedPlayer);
    let yours = counted.controlled_by(PlayerFilter::You);
    let tail = crate::lexer::token_word_refs(&rest[than_idx + 2..]);
    let amount = match (tail.as_slice(), damage_idx) {
        (["equal", "to", "the", "difference"], 0) => Value::Add(
            Box::new(Value::Count(theirs.clone())),
            Box::new(Value::Scaled(Box::new(Value::Count(yours.clone())), -1)),
        ),
        ([], _) if damage_idx > 0 => {
            let Some((value, used)) = parse_value(&tokens[..damage_idx]) else {
                return Ok(None);
            };
            if used != damage_idx {
                return Ok(None);
            }
            value
        }
        _ => return Ok(None),
    };
    let predicate = crate::cards::builders::PredicateAst::ValueComparison {
        left: Value::Count(theirs),
        operator: crate::effect::ValueComparisonOperator::GreaterThan,
        right: Value::Count(yours),
    };
    // "than you", found by the scan above: the comparison's right side.
    crate::word_claims::claim_tokens(&rest[than_idx..than_idx + 2]);
    Ok(Some(EffectAst::ForEach(ForEachEffectAst::ForEachOpponent {
        effects: vec![EffectAst::Conditionals(
            crate::cards::builders::ConditionalEffectAst::Conditional {
                predicate,
                if_true: vec![EffectAst::subject_verb_damage(
                    amount,
                    TargetAst::Player(PlayerFilter::IteratedPlayer, None),
                )],
                if_false: Vec::new(),
            },
        )],
    })))
}

fn parse_deal_damage_inner(tokens: &[OwnedLexToken]) -> Result<EffectAst, CardTextError> {
    let shape = combat_grammar::parse_combat_damage_head_shape_lexed(tokens);
    let tokens = shape.body_tokens;
    let clause_words = crate::lexer::token_word_refs(tokens);
    if shape.direct_hand_size_each_opponent {
        return Ok(EffectAst::ForEach(ForEachEffectAst::ForEachOpponent {
            effects: vec![EffectAst::subject_verb_damage(
                Value::CardsInHand(PlayerFilter::IteratedPlayer),
                TargetAst::Player(PlayerFilter::IteratedPlayer, None),
            )],
        }));
    }
    if let Some(effect) = parse_damage_each_opponent_controlling_more_than_you(tokens)? {
        return Ok(effect);
    }
    if shape.divided {
        if let Some((value, used)) = parse_value(tokens) {
            return parse_divided_damage_with_amount(tokens, value, used);
        }
        if let Some(effect) = parse_divided_damage_equal_to_amount(tokens)? {
            return Ok(effect);
        }
        return Err(CardTextError::ParseError(format!(
            "unsupported divided-damage distribution clause (clause: '{}')",
            clause_words.join(" ")
        )));
    }
    if let Some(effect) = parse_deal_damage_equal_to_clause(tokens)? {
        return Ok(effect);
    }
    if let Some(effect) = parse_deal_damage_to_target_equal_to_clause(tokens)? {
        return Ok(effect);
    }
    if let Some(prefix_len) = shape.event_amount_prefix_len {
        return parse_deal_damage_with_amount(
            tokens,
            Value::EventValue(EventValueSpec::Amount),
            prefix_len,
        );
    }

    if let Some((value, used)) = parse_value(tokens) {
        return parse_deal_damage_with_amount(tokens, value, used);
    }

    if shape.fallback_hand_size_each_opponent {
        let value = Value::CardsInHand(PlayerFilter::IteratedPlayer);
        return Ok(EffectAst::ForEach(ForEachEffectAst::ForEachOpponent {
            effects: vec![EffectAst::subject_verb_damage(
                value,
                TargetAst::Player(PlayerFilter::IteratedPlayer, None),
            )],
        }));
    }

    Err(CardTextError::ParseError(format!(
        "missing damage amount (clause: '{}')",
        clause_words.join(" ")
    )))
}

fn parse_divided_damage_equal_to_amount(
    tokens: &[OwnedLexToken],
) -> Result<Option<EffectAst>, CardTextError> {
    let Some(shape) = combat_grammar::parse_combat_divided_equal_shape_lexed(tokens) else {
        return Ok(None);
    };
    let words = crate::lexer::token_word_refs(tokens);
    let Some((amount, used)) = parse_value(shape.amount_tokens) else {
        return Err(CardTextError::ParseError(format!(
            "missing divided-damage amount (clause: '{}')",
            words.join(" ")
        )));
    };
    if used != shape.amount_tokens.len() {
        return Err(CardTextError::ParseError(format!(
            "unsupported divided-damage amount (clause: '{}')",
            words.join(" ")
        )));
    }
    let target = parse_divided_damage_target(shape.target_tokens)?;
    let chooser_phrase = crate::grammar::primitives::find_prefix(shape.target_tokens, || {
        crate::grammar::primitives::phrase(&["as", "its", "controller", "chooses"])
    });
    let chooser = if let Some((start, _, rest)) = chooser_phrase {
        // "as its controller chooses": the target's controller divides it.
        let end = shape.target_tokens.len() - rest.len();
        crate::word_claims::claim_tokens(&shape.target_tokens[start..end]);
        PlayerFilter::ControllerOf(crate::target::ObjectRef::Target)
    } else {
        PlayerFilter::You
    };
    Ok(Some(
        EffectAst::subject_verb_distributed_damage_with_source(
            amount,
            target,
            TargetAst::Source(None),
            chooser,
        ),
    ))
}

/// `equal to <n> plus the number of <spells cast ...> this turn` sums a fixed
/// base with a typed turn-history count.
fn parse_fixed_plus_turn_history_value(tokens: &[OwnedLexToken]) -> Option<Value> {
    let equal_idx = (0..tokens.len().saturating_sub(3))
        .find(|&idx| tokens[idx].matches_word("equal") && tokens[idx + 1].matches_word("to"))?;
    let base_token = tokens.get(equal_idx + 2)?;
    let base_word = base_token.parser_word_pieces().first()?.text.as_str();
    let base = crate::util::parse_number_word_u32(base_word)?;
    if !tokens.get(equal_idx + 3)?.is_word("plus") {
        return None;
    }
    let tail = crate::lexer::trim_lexed_commas(tokens.get(equal_idx + 4..)?);
    let history =
        crate::grammar::shared_util::value_semantics::parse_turn_history_count_value(tail)?;
    Some(Value::Add(
        Box::new(Value::Fixed(base as i32)),
        Box::new(history),
    ))
}

fn preserve_equal_to_surface(value: Value) -> Value {
    if value.has_surface_hint(ironsmith_core::ValueSurfaceHint::EqualTo) {
        value
    } else {
        value.with_surface_hint(ironsmith_core::ValueSurfaceHint::EqualTo)
    }
}

/// Preserve an authored optional single target on the equal-to-damage
/// family. Some broader subject/verb routes have already normalized a bare
/// object union by the time the target reaches this handler; the terminal
/// words remain the authoritative proof that choosing no target is legal.
fn preserve_optional_single_damage_target(
    target: TargetAst,
    target_tokens: &[OwnedLexToken],
) -> TargetAst {
    let words = crate::lexer::token_word_refs(target_tokens);
    if !crate::word_primitives::parse_sequence_prefix(&words, &["up", "to", "one", "target"]) {
        return target;
    }

    match target {
        TargetAst::WithCount(inner, count) if count == ChoiceCount::up_to(1) => {
            TargetAst::WithCount(inner, count)
        }
        TargetAst::WithCount(inner, count) if count.is_single() => {
            TargetAst::WithCount(inner, ChoiceCount::up_to(1))
        }
        target @ TargetAst::WithCountValue(..) => target,
        other => TargetAst::WithCount(Box::new(other), ChoiceCount::up_to(1)),
    }
}

pub fn parse_deal_damage_to_target_equal_to_clause(
    tokens: &[OwnedLexToken],
) -> Result<Option<EffectAst>, CardTextError> {
    let Some(shape) = combat_grammar::parse_combat_damage_to_target_equal_shape_lexed(tokens)
    else {
        return Ok(None);
    };
    let amount_tokens = shape.amount_clause_tokens;
    let clause_words = crate::lexer::token_word_refs(tokens);
    let mut candidates = Vec::new();
    let span = span_from_tokens(tokens);
    // Each reader runs in its own claim scope (`scoped`); only the candidate
    // the resolver keeps passes its claims on.
    let mut add_candidate = |id: &'static str,
                             value: Option<Value>,
                             claims: crate::word_claims::ClaimSet| {
        let Some(value) = value else { return };
        // Independently written grammars can prove the same typed amount.
        // Semantic identity ignores presentation-only surface hints: equal
        // unhinted values are one semantic candidate (the first authored
        // surface wins); unequal values remain an explicit ambiguity
        // diagnosed by the registry resolver.
        if candidates
            .iter()
            .any(|candidate: &RegistryCandidate<Value>| {
                candidate.value.unhinted() == value.unhinted()
            })
        {
            return;
        }
        candidates.push(
            RegistryCandidate::new(
                RegistryRuleMetadata::distinct(RuleId::new(id), HeadDiscriminator::grammar(id)),
                value,
                span,
            )
            .with_claims(claims),
        );
    };
    let (relative_aggregate, relative_aggregate_claims) =
        crate::word_claims::scoped(|| parse_equal_to_aggregate_filter_value(amount_tokens));
    add_candidate(
        "damage-amount-relative-aggregate",
        relative_aggregate.clone(),
        relative_aggregate_claims,
    );
    let (object_count, object_count_claims) =
        crate::word_claims::scoped(|| parse_equal_to_number_of_filter_value(amount_tokens));
    add_candidate("damage-amount-object-count", object_count.clone(), object_count_claims);
    let (devotion, devotion_claims) =
        crate::word_claims::scoped(|| parse_devotion_value_from_add_clause(amount_tokens));
    add_candidate("damage-amount-devotion", devotion?, devotion_claims);
    add_candidate(
        "damage-amount-event-result",
        shape
            .amount_is_event_result
            .then_some(Value::EventValue(EventValueSpec::Amount)),
        crate::word_claims::ClaimSet::default(),
    );
    let (complete_maximum, complete_maximum_claims) = crate::word_claims::scoped(|| {
        crate::word_primitives::parse_sequence_suffix(
            &crate::lexer::token_word_refs(amount_tokens),
            &["whichever", "is", "greater"],
        )
        .then(|| parse_add_mana_equal_amount_value(amount_tokens))
        .flatten()
    });
    add_candidate(
        "damage-amount-complete-maximum",
        complete_maximum.clone(),
        complete_maximum_claims,
    );
    let (fixed_plus_history, fixed_plus_history_claims) =
        crate::word_claims::scoped(|| parse_fixed_plus_turn_history_value(amount_tokens));
    // The plain `equal to the number of <filter>` shape and the summed
    // `equal to <n> plus <history>` shape each own their complete amount
    // phrase; the dynamic cost-modifier grammar recovers fragments of the
    // same words (a bare history count, a re-derived filter count bound to
    // a nearby reference) and therefore covers only what those shapes
    // cannot prove.
    // A complete aggregate ("the total mana value of other spells you've
    // cast this turn") likewise owns its whole phrase.
    if fixed_plus_history.is_none()
        && object_count.is_none()
        && complete_maximum.is_none()
        && relative_aggregate.is_none()
    {
        let (dynamic, dynamic_claims) =
            crate::word_claims::scoped(|| parse_dynamic_cost_modifier_value(amount_tokens));
        add_candidate("damage-amount-dynamic-cost-modifier", dynamic?, dynamic_claims);
    }
    add_candidate(
        "damage-amount-fixed-plus-turn-history",
        fixed_plus_history,
        fixed_plus_history_claims,
    );

    let specific_amount = match resolve_registry_candidates(
        RuleId::new("damage-equal-amount-registry"),
        candidates,
        Vec::new(),
    ) {
        ParseOutcome::Match(matched) => Some(matched.value.value),
        ParseOutcome::NoMatch => None,
        ParseOutcome::Error(diagnostic) => return Err(diagnostic.into_card_text_error()),
    };
    // The generic equal-to value grammar is an explicit fallback phase. It
    // cannot compete with a relationship-, aggregate-, event-, devotion-, or
    // cost-specific amount proven by the registry above.
    let amount = specific_amount
        .or_else(|| parse_add_mana_equal_amount_value(amount_tokens))
        .ok_or_else(|| {
            CardTextError::ParseError(format!(
                "missing damage amount (clause: '{}')",
                clause_words.join(" ")
            ))
        })?;
    let amount = preserve_equal_to_surface(amount);
    if let Some(effect) = damage_to_embedded_target_controller(amount.clone(), shape.target_tokens)
    {
        return Ok(Some(effect));
    }
    if let Some(target) = parse_combat_player_damage_target(shape.target_tokens, false) {
        return Ok(Some(combat_player_damage_target_effect(
            amount.clone(),
            target,
        )));
    }
    if shape.target_is_each_or_all {
        if shape.target_tokens.len() < 2 {
            return Err(CardTextError::ParseError(
                "missing damage target filter after 'each'".to_string(),
            ));
        }
        let filter = parse_damage_each_filter(&shape.target_tokens[1..])?;
        return Ok(Some(EffectAst::subject_verb_damage_each(amount, filter)));
    }
    let target = preserve_optional_single_damage_target(
        parse_target_phrase(shape.target_tokens)?,
        shape.target_tokens,
    );
    Ok(Some(EffectAst::subject_verb_damage(amount, target)))
}

#[cfg(test)]
#[path = "combat_verbs_inline_equal_to_damage_surface_tests.rs"]
mod equal_to_damage_surface_tests;

#[path = "combat_verbs/combat_verbs_object_action.rs"]
mod combat_verbs_object_action_programs;
pub use combat_verbs_object_action_programs::parse_instead_if_control_predicate;
#[path = "combat_verbs/combat_verbs_combat.rs"]
mod combat_verbs_combat_programs;
pub use combat_verbs_combat_programs::{
    parse_deal_damage_equal_to_clause, parse_deal_damage_with_amount,
};
use combat_verbs_combat_programs::{parse_divided_damage_target, parse_divided_damage_with_amount};
