use super::*;
use crate::cards::builders::CharacteristicActionAst;
use crate::cards::builders::ConditionalEffectAst;
use crate::cards::builders::DamageActionAst;
use crate::cards::builders::ForEachEffectAst;
use crate::cards::builders::LifeResourceActionAst;
use crate::cards::builders::ObjectChoiceEffectAst;
use crate::cards::builders::PermissionEffectAst;
use crate::cards::builders::StackActionAst;
use crate::cards::builders::TokenActionAst;
use crate::cards::builders::VoteEffectAst;

/// The payment's `it` can name an announced object only when that object is
/// unambiguous at payment time. One choice specification can still announce
/// several targets, and a value-based count can vary with the game state.
fn sole_announced_object_target(choices: &[ChooseSpec]) -> Option<&ChooseSpec> {
    let targets = choices.iter().filter(|spec| spec.is_target()).collect::<Vec<_>>();
    let [target] = targets.as_slice() else {
        return None;
    };
    let count = target.count();
    (matches!(target.base(), ChooseSpec::Object(_))
        && count.is_single()
        && !count.dynamic_x
        && target.count_value().is_none())
    .then_some(*target)
}

/// Rebind the actor of an action offered with "any player/opponent may" to the
/// player currently deciding the sequential offer. The broad offer quantifier
/// (or an implicit actor) is not itself a player who can act.
fn bind_offer_participant_subject(effect: &mut EffectAst, offer_player: PlayerAst) {
    if let EffectAst::SubjectVerb(subject_verb) = effect
        && (subject_verb.subject.player == offer_player
            || matches!(subject_verb.subject.player, PlayerAst::Implicit))
    {
        subject_verb.subject.player = PlayerAst::That;
    }
}

fn normalize_unless_cost_for_payer(cost: crate::cost::TotalCost) -> crate::cost::TotalCost {
    cost.try_map(|component| {
        let component = match component {
            crate::costs::Cost::Sacrifice(mut filter) => {
                bind_relative_iterated_player_filters_to_chooser(&mut filter, &PlayerFilter::You);
                crate::costs::Cost::Sacrifice(filter)
            }
            crate::costs::Cost::DynamicMana(mut dynamic) => {
                for value in [
                    &mut dynamic.x_value,
                    &mut dynamic.additional_generic,
                    &mut dynamic.multiplier,
                ] {
                    if let Some(value) = value.as_mut() {
                        bind_relative_iterated_player_in_value_to_player_filter(
                            value,
                            &PlayerFilter::You,
                        );
                    }
                }
                crate::costs::Cost::DynamicMana(dynamic)
            }
            crate::costs::Cost::Energy(mut value) => {
                bind_relative_iterated_player_in_value_to_player_filter(
                    &mut value,
                    &PlayerFilter::You,
                );
                crate::costs::Cost::Energy(value)
            }
            crate::costs::Cost::Mill(mut value) => {
                bind_relative_iterated_player_in_value_to_player_filter(
                    &mut value,
                    &PlayerFilter::You,
                );
                crate::costs::Cost::Mill(value)
            }
            crate::costs::Cost::Life(mut value) => {
                bind_relative_iterated_player_in_value_to_player_filter(
                    &mut value,
                    &PlayerFilter::You,
                );
                crate::costs::Cost::Life(value)
            }
            crate::costs::Cost::Effect(effect) => {
                if let Some(put) = effect
                    .downcast_ref::<crate::effects::PutCountersEffect>()
                    .cloned()
                {
                    let mut put = put;
                    bind_relative_iterated_player_in_choose_spec_to_player_filter(
                        &mut put.target,
                        &PlayerFilter::You,
                    );
                    bind_relative_iterated_player_in_value_to_player_filter(
                        &mut put.amount,
                        &PlayerFilter::You,
                    );
                    crate::costs::Cost::Effect(Effect::new(put))
                } else if let Some(sacrifice) = effect
                    .downcast_ref::<crate::effects::SacrificeTargetEffect>()
                    .cloned()
                {
                    let mut sacrifice = sacrifice;
                    bind_relative_iterated_player_in_choose_spec_to_player_filter(
                        &mut sacrifice.target,
                        &PlayerFilter::You,
                    );
                    crate::costs::Cost::Effect(Effect::new(sacrifice))
                } else {
                    crate::costs::Cost::Effect(effect)
                }
            }
            other => other,
        };
        Ok::<_, std::convert::Infallible>(component)
    })
    .expect("payer-relative unless-cost normalization is infallible")
}

fn bind_relative_attachment_count_player(value: &mut Value, player: &PlayerFilter) {
    match value {
        Value::SurfaceHinted { value, .. }
        | Value::Scaled(value, _)
        | Value::DividedRoundedDown(value, _)
        | Value::HalfRoundedDown(value) => bind_relative_attachment_count_player(value, player),
        Value::Add(left, right) | Value::Min(left, right) => {
            bind_relative_attachment_count_player(left, player);
            bind_relative_attachment_count_player(right, player);
        }
        Value::Count(filter) | Value::CountScaled(filter, _) => {
            if matches!(
                filter.attached_to_player.as_ref(),
                Some(PlayerFilter::AliasedTarget(inner))
                    if matches!(inner.as_ref(), PlayerFilter::Any)
            ) {
                filter.attached_to_player = Some(player.clone());
            }
        }
        _ => {}
    }
}

fn bind_target_iteration_exclusion_in_attachment_counts(
    effects: &mut [EffectAst],
    excluded: &PlayerFilter,
) {
    for effect in effects {
        if let EffectAst::SubjectVerb(SubjectVerbEffectAst {
            action: SubjectVerbActionAst::LifeResources(LifeResourceActionAst::Draw { count }),
            ..
        }) = effect
        {
            bind_relative_attachment_count_player(count, excluded);
        }
        for_each_nested_effects_mut(effect, true, |nested| {
            bind_target_iteration_exclusion_in_attachment_counts(nested, excluded);
        });
    }
}

fn sacrifice_all_tag_relation(effects: &[EffectAst]) -> Option<(TagKey, TaggedOpbjectRelation)> {
    let [
        EffectAst::SubjectVerb(SubjectVerbEffectAst {
            action: SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::SacrificeAll { filter }),
            ..
        }),
    ] = effects
    else {
        return None;
    };
    filter.tagged_constraints.iter().find_map(|constraint| {
        matches!(
            constraint.relation,
            TaggedOpbjectRelation::IsTaggedObject | TaggedOpbjectRelation::IsNotTaggedObject
        )
        .then(|| (constraint.tag.clone(), constraint.relation))
    })
}

fn binary_pile_choice_labels(
    effects: &[EffectAst],
    alternative: &[EffectAst],
) -> Option<(&'static str, &'static str)> {
    let (main_tag, main_relation) = sacrifice_all_tag_relation(effects)?;
    let (alternative_tag, alternative_relation) = sacrifice_all_tag_relation(alternative)?;
    if main_tag != alternative_tag
        || !matches!(
            (main_relation, alternative_relation),
            (
                TaggedOpbjectRelation::IsTaggedObject,
                TaggedOpbjectRelation::IsNotTaggedObject
            ) | (
                TaggedOpbjectRelation::IsNotTaggedObject,
                TaggedOpbjectRelation::IsTaggedObject
            )
        )
    {
        return None;
    }

    Some(match main_relation {
        TaggedOpbjectRelation::IsTaggedObject => {
            ("Choose the separated pile", "Choose the other pile")
        }
        TaggedOpbjectRelation::IsNotTaggedObject => {
            ("Choose the other pile", "Choose the separated pile")
        }
        _ => return None,
    })
}

fn compiled_effects_are_play_permissions(effects: &[Effect]) -> bool {
    let mut saw_play_grant = false;
    for effect in effects {
        if effect
            .downcast_ref::<crate::effects::GrantPlayTaggedEffect>()
            .is_some()
        {
            saw_play_grant = true;
            continue;
        }
        if effect
            .downcast_ref::<crate::effects::GrantTaggedSpellFreeCastUntilEndOfTurnEffect>()
            .is_some()
        {
            continue;
        }
        return false;
    }
    saw_play_grant
}

fn compiled_effects_handle_their_own_optional_cast_choice(effects: &[Effect]) -> bool {
    matches!(
        effects,
        [effect]
            if effect
                .downcast_ref::<crate::effects::MayCastMatchingSpellWithoutPayingManaCostEffect>()
                .is_some()
    )
}

fn effect_has_may_decider_scoped_search_followup(effect: &Effect, decider: &PlayerFilter) -> bool {
    if effect.downcast_ref::<crate::effects::PutOntoBattlefieldEffect>()
        .is_some_and(|put| put.controller == *decider)
    {
        return true;
    }
    if let Some(for_each) = effect.downcast_ref::<crate::effects::ForEachTaggedEffect<Effect>>() {
        return for_each.effects.iter().any(|inner| {
            inner
                .downcast_ref::<crate::effects::PutOntoBattlefieldEffect>()
                .is_some_and(|put| put.controller == *decider)
        });
    }
    effect
        .downcast_ref::<crate::effects::ShuffleLibraryEffect>()
        .is_some_and(|shuffle| shuffle.player == *decider)
}

fn scope_may_decider_search_effect(
    effect: &Effect,
    decider: &PlayerFilter,
    force_search_scope: bool,
) -> Effect {
    if let Some(sequence) = effect.downcast_ref::<crate::effects::SequenceEffect>() {
        let sequence_scopes_search = sequence
            .effects
            .iter()
            .any(|child| effect_has_may_decider_scoped_search_followup(child, decider));
        let effects = sequence
            .effects
            .iter()
            .map(|child| {
                scope_may_decider_search_effect(
                    child,
                    decider,
                    force_search_scope || sequence_scopes_search,
                )
            })
            .collect();
        let mut reconciled = sequence.clone();
        reconciled.effects = effects;
        return Effect::new(reconciled);
    }

    if let Some(for_each) = effect.downcast_ref::<crate::effects::ForEachTaggedEffect<Effect>>() {
        let effects = for_each
            .effects
            .iter()
            .map(|child| scope_may_decider_search_effect(child, decider, false))
            .collect();
        return Effect::for_each_tagged(for_each.tag.clone(), effects);
    }

    if let Some(with_id) = effect.downcast_ref::<crate::effects::WithIdEffect>() {
        return Effect::with_id(
            with_id.id.0,
            scope_may_decider_search_effect(&with_id.effect, decider, force_search_scope),
        );
    }

    if let Some(tagged) = effect.downcast_ref::<crate::effects::TaggedEffect>() {
        return Effect::new(tagged.with_effect(scope_may_decider_search_effect(
            &tagged.effect,
            decider,
            force_search_scope,
        )));
    }

    // Unlabeled inline alternatives are actions offered to the may-decider.
    // Keep this resolution-time choice with that same player; printed modal
    // choices and explicitly labeled alternatives retain their own chooser.
    if let Some(choice) = effect.downcast_ref::<crate::effects::ChooseModeEffect>()
        && choice.chooser == Some(PlayerFilter::You)
        && choice.modes.iter().all(|mode| mode.source_text.is_empty())
    {
        let mut choice = choice.clone();
        choice.chooser = Some(decider.clone());
        return Effect::new(choice);
    }

    if !matches!(decider, PlayerFilter::You)
        && let Some(shuffle) =
            effect.downcast_ref::<crate::effects::ShuffleHandAndGraveyardIntoLibraryEffect>()
        && shuffle.player == PlayerFilter::You
    {
        return Effect::shuffle_hand_and_graveyard_into_library_player(decider.clone());
    }

    if !matches!(decider, PlayerFilter::You)
        && let Some(shuffle) =
            effect.downcast_ref::<crate::effects::ShuffleGraveyardIntoLibraryEffect>()
        && shuffle.player == PlayerFilter::You
    {
        return Effect::shuffle_graveyard_into_library_player_with_surface(
            decider.clone(),
            shuffle.explicit_all_cards_from,
        );
    }

    if !matches!(decider, PlayerFilter::You)
        && let Some(choose) = effect.downcast_ref::<crate::effects::ChooseObjectsEffect>()
        && choose.is_search
        && choose.zone == Some(Zone::Library)
        && ((choose.filter.owner == Some(PlayerFilter::You) && &choose.chooser == decider)
            || (force_search_scope
                && choose.chooser == PlayerFilter::You
                && matches!(choose.filter.owner.as_ref(), Some(owner) if owner == decider)))
    {
        let mut choose = choose.clone();
        choose.chooser = decider.clone();
        if choose.filter.owner == Some(PlayerFilter::You) {
            choose.filter.owner = Some(decider.clone());
        }
        return Effect::new(choose);
    }

    // "<player> may search their library ...": the player offered the
    // search is the one who searches their own library.
    if !matches!(decider, PlayerFilter::You)
        && let Some(search) = effect.downcast_ref::<crate::effects::SearchLibraryEffect>()
        && search.chooser == PlayerFilter::You
        && &search.player == decider
    {
        let mut search = search.clone();
        search.chooser = decider.clone();
        return Effect::new(search);
    }

    effect.clone()
}

fn scope_may_decider_search_effects(effects: Vec<Effect>, decider: &PlayerFilter) -> Vec<Effect> {
    effects
        .iter()
        .map(|effect| scope_may_decider_search_effect(effect, decider, false))
        .map(|effect| scope_may_decider_mode_choice(effect, decider))
        .collect()
}

/// "that player may put a counter on it or remove a counter from it": the
/// player who takes the optional action also chooses which alternative it is.
fn scope_may_decider_mode_choice(effect: Effect, decider: &PlayerFilter) -> Effect {
    if *decider == PlayerFilter::You {
        return effect;
    }
    if let Some(choice) = effect.downcast_ref::<crate::effects::ChooseModeEffect>()
        && choice.chooser == Some(PlayerFilter::You)
    {
        let mut choice = choice.clone();
        choice.chooser = Some(decider.clone());
        return Effect::new(choice);
    }
    effect
}

fn try_compile_for_each_object_become_copy_of_prior_choice(
    filter: &ObjectFilter,
    effects: &[EffectAst],
    ctx: &mut EffectLoweringContext,
) -> Result<Option<(Vec<Effect>, Vec<ChooseSpec>)>, CardTextError> {
    let [
        EffectAst::SubjectVerb(SubjectVerbEffectAst {
            action:
                SubjectVerbActionAst::Characteristics(CharacteristicActionAst::BecomeCopy {
                    target,
                    source,
                    duration,
                    preserve_source_abilities,
                    name_override,
                    name_override_surface,
                    add_supertypes,
                    remove_supertypes,
                    add_colors,
                    add_card_types,
                    set_card_types,
                    add_subtypes,
                    set_subtypes,
                    granted_abilities,
                    set_base_power_toughness,
                    copy_exception_surface,
                    retain_source_colors,
                    copy_ability_absent_marker,
                }),
            ..
        }),
    ] = effects
    else {
        return Ok(None);
    };
    let source_reference_span = match source {
        TargetAst::Tagged(source_tag, span)
            if source_tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str() =>
        {
            *span
        }
        TargetAst::Object(source_filter, _, reference_span)
            if source_filter.tagged_constraints.iter().any(|constraint| {
                constraint.tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str()
                    && constraint.relation == TaggedOpbjectRelation::IsTaggedObject
            }) =>
        {
            *reference_span
        }
        _ => return Ok(None),
    };
    if !matches!(
        target,
        TargetAst::Tagged(tag, _) if tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str()
    ) && !matches!(target, TargetAst::Object(_, _, _))
    {
        return Ok(None);
    }

    let refs = current_reference_env(ctx);
    let Some(prior_choice_tag) = refs.known_last_object_tag().cloned() else {
        return Ok(None);
    };

    let mut target_filter = resolve_it_tag(filter, &refs)?;
    if target_filter.other {
        target_filter.other = false;
        target_filter
            .tagged_constraints
            .push(TaggedObjectConstraint {
                tag: prior_choice_tag.clone(),
                relation: TaggedOpbjectRelation::IsNotTaggedObject,
            });
    }

    let rewritten = EffectAst::subject_verb_become_copy(
        TargetAst::Object(target_filter, None, None),
        TargetAst::Tagged(
            crate::tag::TagRef::of(prior_choice_tag),
            source_reference_span,
        ),
        duration.clone(),
        *preserve_source_abilities,
        name_override.clone(),
        name_override_surface.clone(),
        add_supertypes.clone(),
        remove_supertypes.clone(),
        *add_colors,
        add_card_types.clone(),
        set_card_types.clone(),
        add_subtypes.clone(),
        set_subtypes.clone(),
        granted_abilities.clone(),
        set_base_power_toughness.clone(),
        copy_exception_surface.clone(),
        *retain_source_colors,
        copy_ability_absent_marker.clone(),
    );
    Ok(Some(compile_effect(&rewritten, ctx)?))
}

fn choose_spec_is_single_damage_recipient(spec: &ChooseSpec) -> bool {
    if spec.is_target() {
        return true;
    }
    match spec.base() {
        ChooseSpec::Object(filter) | ChooseSpec::All(filter) => filter
            .tagged_constraints
            .iter()
            .any(|constraint| constraint.relation == TaggedOpbjectRelation::IsTaggedObject),
        _ => true,
    }
}

fn bind_iterated_source_stat_value(value: &Value) -> Value {
    match value {
        Value::PowerOf(spec) if matches!(spec.base(), ChooseSpec::Tagged(tag) if tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str()) => {
            Value::PowerOf(Box::new(
                ChooseSpec::Iterated.with_surface_hints(spec.surface_hints().to_vec()),
            ))
        }
        Value::ToughnessOf(spec) if matches!(spec.base(), ChooseSpec::Tagged(tag) if tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str()) => {
            Value::ToughnessOf(Box::new(
                ChooseSpec::Iterated.with_surface_hints(spec.surface_hints().to_vec()),
            ))
        }
        Value::SurfaceHinted { value, hints } => Value::SurfaceHinted {
            value: Box::new(bind_iterated_source_stat_value(value)),
            hints: hints.clone(),
        },
        Value::Add(left, right) => Value::Add(
            Box::new(bind_iterated_source_stat_value(left)),
            Box::new(bind_iterated_source_stat_value(right)),
        ),
        Value::Scaled(value, multiplier) => Value::Scaled(
            Box::new(bind_iterated_source_stat_value(value)),
            *multiplier,
        ),
        value => value.clone(),
    }
}

fn target_is_noun_demonstrative(target: &TargetAst) -> bool {
    let TargetAst::Object(filter, None, _) = target else {
        return false;
    };
    filter.tagged_constraints.iter().any(|constraint| {
        constraint.tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str()
            && constraint.relation == TaggedOpbjectRelation::IsTaggedObject
    }) && (filter.demonstrative_antecedent_surface().is_some()
        || !filter.card_types.is_empty()
        || matches!(
            &filter.source_surface,
            Some(crate::target::SourceReferenceSurface::ThisPermanentType(text))
                if text.starts_with("that ")
        ))
}

// Player iteration does not replace the surrounding object's identity.
// Preserve that identity when the damage subject repeats the outer selector.
fn bind_iterated_damage_source_in_player_loops(effects: &mut [EffectAst], filter: &ObjectFilter) {
    for effect in effects {
        match effect {
            EffectAst::ForEach(ForEachEffectAst::ForEachOpponent { effects }
                | ForEachEffectAst::ForEachPlayer { effects }
                | ForEachEffectAst::ForEachPlayersFiltered { effects, .. }) => {
                bind_iterated_damage_source_in_player_loops(effects, filter);
            }
            EffectAst::SubjectVerb(SubjectVerbEffectAst {
                action: SubjectVerbActionAst::Damage(DamageActionAst::DealDamageEqualToPower { source, .. }), ..
            }) if matches!(&*source, TargetAst::Object(source_filter, _, _) if source_filter == filter) => {
                *source = TargetAst::Tagged(crate::tag::CompilerReferenceTag::It.bind(), None);
            }
            _ => {}
        }
    }
}

/// Lower an authored "`Each <object> deals ... equal to its ...`" source set
/// as the damage-source loop. The target is resolved before entering that loop
/// so a demonstrative such as "that permanent" keeps referring to the prior
/// choice instead of being rebound to the current source object.
fn try_compile_for_each_object_as_damage_source(
    filter: &ObjectFilter,
    effects: &[EffectAst],
    ctx: &mut EffectLoweringContext,
) -> Result<Option<(Vec<Effect>, Vec<ChooseSpec>)>, CardTextError> {
    let [EffectAst::SubjectVerb(SubjectVerbEffectAst { action, .. })] = effects else {
        return Ok(None);
    };

    let (source, amount, target, unpreventable) = match action {
        SubjectVerbActionAst::Damage(DamageActionAst::DealDamageEqualToPower {
            source,
            amount,
            target,
            unpreventable,
        }) => (Some(source), amount, target, unpreventable),
        SubjectVerbActionAst::Damage(DamageActionAst::DealDamage {
            amount,
            target,
            unpreventable,
        }) if matches!(
            amount.unhinted(),
            Value::PowerOf(spec) | Value::ToughnessOf(spec)
                if matches!(spec.base(), ChooseSpec::Tagged(tag) if tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str())
        ) =>
        {
            (None, amount, target, unpreventable)
        }
        // "Each Dragon you control deals 1 damage to that creature": the
        // recipient is a demonstrative naming the object from before the
        // loop, so each iterated object is the damage source.
        SubjectVerbActionAst::Damage(DamageActionAst::DealDamage {
            amount,
            target,
            unpreventable,
        }) if target_is_noun_demonstrative(target) => (None, amount, target, unpreventable),
        _ => return Ok(None),
    };

    let source_is_iterand = source.is_none()
        || matches!(
            source,
            Some(TargetAst::Object(source_filter, _, _)) if source_filter == filter
        )
        || matches!(
            source,
            Some(TargetAst::Tagged(tag, _)) if tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str()
        );
    if !source_is_iterand {
        return Ok(None);
    }

    let refs = current_reference_env(ctx);
    let resolved_filter = resolve_it_tag(filter, &refs)?;
    let other_member_of_prior_set = matches!(target, TargetAst::AnyOtherTarget(_))
        && filter.set_quantifier_surface() == Some(ironsmith_core::SetQuantifierSurface::Those)
        && filter.tagged_constraints.len() == 1
        && filter.tagged_constraints[0].relation == TaggedOpbjectRelation::IsTaggedObject
        && (filter.tagged_constraints[0].tag.as_str()
            == crate::tag::CompilerReferenceTag::It.as_str()
            || filter.tagged_constraints[0].tag.as_str()
                == crate::tag::CompilerReferenceTag::ChosenObjects.as_str());
    let (target_spec, choices) = if source.is_some_and(|source| source == target) {
        (ChooseSpec::Iterated, Vec::new())
    } else if other_member_of_prior_set {
        // "The other" is an anaphoric member of the already chosen pair, not
        // a third target. Keep the prior-set tag and exclude the temporarily
        // rebound damage source while each member is iterated.
        (
            ChooseSpec::Object(resolved_filter.clone().other()),
            Vec::new(),
        )
    } else if let TargetAst::Player(
        player @ (PlayerFilter::ControllerOf(crate::target::ObjectRef::Tagged(tag))
        | PlayerFilter::OwnerOf(crate::target::ObjectRef::Tagged(tag))),
        None,
    ) = target
        && tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str()
    {
        // "Each creature deals 1 damage to its controller" (Rakdos Charm):
        // `its` is this loop's iterated source, bound per iteration. The
        // outer reference frame has no `it`, so resolving there would fall
        // back to an undeclared target's controller.
        (ChooseSpec::Player(player.clone()), Vec::new())
    } else {
        let (spec, choices) = resolve_target_spec_with_choices(target, &refs)?;
        // The same possessive without an antecedent outside the loop: no
        // target was announced, so it can only name the iterated source.
        let iterated_possessive = |reference: &crate::target::ObjectRef| {
            *reference == crate::target::ObjectRef::Target
                && choices.is_empty()
                && ctx.last_object_tag.is_none()
                && matches!(target, TargetAst::Player(_, None))
        };
        let it = || {
            crate::target::ObjectRef::tagged(crate::tag::CompilerReferenceTag::It.bind())
        };
        let rebound = match &spec {
            ChooseSpec::Player(PlayerFilter::ControllerOf(reference))
                if iterated_possessive(reference) =>
            {
                Some(ChooseSpec::Player(PlayerFilter::ControllerOf(it())))
            }
            ChooseSpec::Player(PlayerFilter::OwnerOf(reference))
                if iterated_possessive(reference) =>
            {
                Some(ChooseSpec::Player(PlayerFilter::OwnerOf(it())))
            }
            _ => None,
        };
        (rebound.unwrap_or(spec), choices)
    };
    if !choose_spec_is_single_damage_recipient(&target_spec) {
        return Ok(None);
    }

    // Whether implicit or repeated, this subject is the iterand. Bind
    // “its power/toughness” before resolving remaining outer references.
    let resolved_amount = resolve_value_it_tag(&bind_iterated_source_stat_value(amount), &refs)?;
    if source.is_some_and(|source| source == target) {
        let recipients = ChooseSpec::All(resolved_filter);
        let damage = Effect::new(
            crate::effects::DealDamageBySourcesEffect::new(
                vec![recipients.clone()],
                resolved_amount,
                ChooseSpec::Source,
            )
            .with_recipient_binding(ironsmith_core::DamageRecipientSetBinding::EachSource)
            .with_unpreventable(*unpreventable),
        );
        return Ok(Some((
            vec![tag_object_target_effect(
                damage,
                &recipients,
                ctx,
                "damaged",
            )],
            choices,
        )));
    }
    let damage_amount = super::effect_dispatch::bind_source_value_to_damage_source(
        &resolved_amount,
        &ChooseSpec::Iterated,
    );
    let damage = if *unpreventable {
        Effect::deal_unpreventable_damage(damage_amount, target_spec.clone())
    } else {
        Effect::deal_damage(damage_amount, target_spec.clone())
    };
    let per_source_damage = Effect::new(crate::effects::ExecuteWithSourceEffect::new(
        ChooseSpec::Iterated,
        damage,
    ));
    let per_source_damage =
        tag_object_target_effect(per_source_damage, &target_spec, ctx, "damaged");

    if let TargetAst::Player(filter, _) | TargetAst::PlayerOrPlaneswalker(filter, _) = target {
        ctx.last_player_filter = Some(PlayerFilter::Target(Box::new(filter.clone())));
    } else if matches!(
        target,
        TargetAst::AnyTarget(_) | TargetAst::AnyOtherTarget(_)
    ) {
        ctx.last_player_filter = Some(PlayerFilter::DamagedPlayer);
    }

    Ok(Some((
        vec![Effect::for_each(resolved_filter, vec![per_source_damage])],
        choices,
    )))
}

/// Recognize the bounded compound payment from semantic actions, before
/// lowering can wrap their results in tags or effect IDs. Ordinary optional
/// actions retain their established result semantics.
fn optional_payment_actions(effects: &[EffectAst], has_announced_x: bool) -> Option<Vec<EffectAst>> {
    if !has_announced_x {
        let mut actions = effects.to_vec();
        if let [EffectAst::SubjectVerb(SubjectVerbEffectAst {
            action: SubjectVerbActionAst::PermanentState(
                crate::cards::builders::PermanentStateActionAst::Tap {
                    target: TargetAst::WithCount(inner, count),
                }), ..
        })] = actions.as_mut_slice()
            && count.dynamic_x
            && matches!(inner.as_ref(), TargetAst::Object(_, None, _))
        {
            // An optional payment introduces its own X when none was
            // announced. Choose any number; the payment receipt supplies
            // the amount to the linked "if you do" effects.
            *count = crate::effect::ChoiceCount::any_number();
            return Some(actions);
        }
    }
    compound_optional_payment_actions(effects)
}

fn compound_optional_payment_actions(effects: &[EffectAst]) -> Option<Vec<EffectAst>> {
    // An optional disjunction of payments is payable only when at least one
    // complete mode can be paid. The modal cost executor owns that check and
    // excludes impossible modes from the decision.
    if let [EffectAst::ObjectChoices(ObjectChoiceEffectAst::ChooseOneOf { modes, .. })] = effects
        && !modes.is_empty()
        && modes.iter().all(|mode| compound_optional_payment_actions(&mode.effects).is_some())
    {
        return Some(effects.to_vec());
    }
    if let [EffectAst::SubjectVerb(SubjectVerbEffectAst {
        subject,
        action: SubjectVerbActionAst::ZoneMoves(
            ZoneMoveActionAst::Sacrifice { .. } | ZoneMoveActionAst::Discard { .. }
        ),
    })] = effects {
        // "You may have target player discard" is an optional instruction,
        // not payment by the decider. Retain the target declaration.
        if matches!(subject.player, PlayerAst::Target | PlayerAst::TargetOpponent) {
            return None;
        }
        return Some(effects.to_vec());
    }
    // Coordination retains the authored "and" boundary. Expose only that
    // conjunctive payment's semantic members to component lowering; a runtime
    // Sequence would execute them as ordinary independent instructions.
    if let [EffectAst::Coordination(coordination)] = effects {
        if coordination.kind == crate::model::CoordinationKindAst::Disjunction
            || coordination.boundaries.iter().any(|boundary| {
                boundary.operator != crate::model::CoordinationOperatorAst::And
            })
        {
            return None;
        }
        return compound_optional_payment_actions(
            &coordination.effects().cloned().collect::<Vec<_>>(),
        );
    }
    if let [EffectAst::Sequence { effects }] = effects {
        return compound_optional_payment_actions(effects);
    }
    // A constrained selection followed by tapping exactly that selected
    // group is an atomic optional payment. A partial group cannot satisfy
    // an "if you do" consequence, and no crew identity is introduced.
    if let [
        EffectAst::ObjectChoices(ObjectChoiceEffectAst::ChooseObjectsWithAggregateConstraint { tag, .. }),
        EffectAst::SubjectVerb(SubjectVerbEffectAst {
            action: SubjectVerbActionAst::PermanentState(crate::cards::builders::PermanentStateActionAst::TapAll { filter }), ..
        }),
    ] = effects
        && *filter == ObjectFilter::tagged(tag.clone()) {
        return Some(effects.to_vec());
    }
    // Paying mana is a cost even without a second conjunct. An accepted
    // optional offer must not count as paid when no mana is available.
    if let [EffectAst::SubjectVerb(SubjectVerbEffectAst {
        action: SubjectVerbActionAst::Mana(crate::cards::builders::ManaActionAst::PayMana { .. }),
        ..
    })] = effects
    {
        return Some(effects.to_vec());
    }
    // An optional exact counter payment can only be accepted when the
    // complete amount is available. Otherwise the choice receipt alone
    // would incorrectly satisfy a following "when you do" trigger.
    if let [EffectAst::SubjectVerb(SubjectVerbEffectAst {
        action: SubjectVerbActionAst::Counters(crate::cards::builders::CounterActionAst::RemoveUpToAnyCounters {
            amount, counter_type: Some(_), up_to: false,
            distributed_across_all: false, all_of_them: false, ..
        }), ..
    })] = effects
        && matches!(amount.unhinted(), Value::Fixed(count) if *count > 0)
    {
        return Some(effects.to_vec());
    }
    // Match either written order, but preserve the original order when
    // lowering the payment program.
    let [EffectAst::SubjectVerb(first), EffectAst::SubjectVerb(second)] = effects else {
        return None;
    };
    let (mana, payment) = if matches!(first.action, SubjectVerbActionAst::Mana(_)) {
        (first, second)
    } else {
        (second, first)
    };
    let SubjectVerbActionAst::Mana(crate::cards::builders::ManaActionAst::PayMana {
        cost,
        x_value: None,
        x_maximum: None,
        independent_x_choice: false,
        mana_cost_of: None,
        instant_speed_window: false,
    }) = &mana.action else {
        return None;
    };
    let payment_component = matches!(
        &payment.action,
        SubjectVerbActionAst::ZoneMoves(
            ZoneMoveActionAst::Sacrifice { count: 1, one_of_referenced_set: false, .. }
            | ZoneMoveActionAst::Discard {
                count: Value::Fixed(1), any_number: false, random: false, ..
            }
        ) | SubjectVerbActionAst::LifeResources(
            crate::cards::builders::LifeResourceActionAst::PayLife { .. }
        )
    );
    (payment_component && !cost.has_x()
        && matches!(mana.subject.player, PlayerAst::You | PlayerAst::Implicit)
        && matches!(payment.subject.player, PlayerAst::You | PlayerAst::Implicit))
        .then(|| effects.to_vec())
}

fn with_optional_payment_mode(effect: Effect, pay_as_cost: bool) -> Effect {
    let Some(optional) = effect.downcast_ref::<crate::effects::MayEffect<Effect>>() else {
        return effect;
    };
    let mut optional = optional.clone();
    optional.pay_as_cost = pay_as_cost;
    Effect::new(optional)
}

pub(super) fn try_compile_flow_and_iteration_effect(
    effect: &EffectAst,
    ctx: &mut EffectLoweringContext,
) -> Result<Option<(Vec<Effect>, Vec<ChooseSpec>)>, CardTextError> {
    let compiled = match effect {
        EffectAst::Permissions(PermissionEffectAst::May { effects }) => {
            if effects.is_empty() {
                return Err(CardTextError::ParseError(
                    "empty may-effect branch is unsupported".to_string(),
                ));
            }
            if let Some(compiled) = lower_may_imprint_from_hand_effect(effects, ctx)? {
                return Ok(Some(compiled));
            }
            let payment_actions = optional_payment_actions(effects, ctx.has_announced_x);
            let (inner_effects, inner_choices) = compile_effects_preserving_last_effect(
                payment_actions.as_deref().unwrap_or(effects), ctx,
            )?;
            if inner_effects.is_empty() {
                return Err(CardTextError::ParseError(
                    "empty compiled may-effect branch is unsupported".to_string(),
                ));
            }
            if compiled_effects_are_play_permissions(&inner_effects)
                || compiled_effects_handle_their_own_optional_cast_choice(&inner_effects)
            {
                return Ok(Some((inner_effects, inner_choices)));
            }
            let effect = if ctx.iterated_player
                && ctx.last_player_filter.as_ref() == Some(&PlayerFilter::IteratedPlayer)
            {
                let inner_effects =
                    scope_may_decider_search_effects(inner_effects, &PlayerFilter::IteratedPlayer);
                Effect::may_player(PlayerFilter::IteratedPlayer, inner_effects)
            } else {
                Effect::may(inner_effects)
            };
            let effect = with_optional_payment_mode(effect, payment_actions.is_some());
            (vec![effect], inner_choices)
        }
        EffectAst::Permissions(PermissionEffectAst::MayPay { player, effects, payment_receipt }) => {
            // Resolve the authored payer before local choices can shadow the
            // enclosing trigger's player reference environment.
            let payer = resolve_non_target_player_filter(*player, &current_reference_env(ctx))?;
            let (inner_effects, choices) = compile_effects_preserving_last_effect(effects, ctx)?;
            if inner_effects.is_empty() { return Err(CardTextError::ParseError("empty optional cost program".into())); }
            let optional=crate::effects::MayEffect {
                decider:Some(payer),effects:vec![Effect::new(crate::effects::SequenceEffect::new(inner_effects))],
                pay_as_cost:true,payment_receipt:payment_receipt.clone(),
            };
            (vec![Effect::new(optional)], choices)
        }
        EffectAst::Permissions(PermissionEffectAst::MayByPlayer { player, effects }) => {
            if matches!(effects.as_slice(),
                [EffectAst::ForEach(ForEachEffectAst::RepeatThisProcessMay)])
            {
                // The optional wrapper names the one continuation chooser;
                // it must not add a second may choice around the prompt.
                let decider = resolve_non_target_player_filter(*player, &current_reference_env(ctx))?;
                return Ok(Some((vec![Effect::new(
                    crate::effects::RepeatProcessPromptEffect::new(
                        ironsmith_core::RepeatProcessPromptKind::MayRepeatAnyNumberOfTimes,
                    ).with_decider(Some(decider)),
                )], Vec::new())));
            }
            if effects.is_empty() {
                return Err(CardTextError::ParseError(
                    "empty may-by-player effect branch is unsupported".to_string(),
                ));
            }
            if matches!(player, PlayerAst::You | PlayerAst::Implicit)
                && let Some(compiled) = lower_may_imprint_from_hand_effect(effects, ctx)?
            {
                return Ok(Some(compiled));
            }
            // "Any player may <verb>" / "any opponent may <verb>" is a
            // turn-order offer (CR 101.4) whose actor is whichever player
            // accepts, not a single choice made by an arbitrary player (which
            // would resolve to the controller). Lower it through the
            // sequential offer, binding the offered action to the deciding
            // player.
            if matches!(player, PlayerAst::Any | PlayerAst::Opponent) {
                let players = if matches!(player, PlayerAst::Opponent) {
                    PlayerFilter::Opponent
                } else {
                    PlayerFilter::Any
                };
                let mut offered = effects.clone();
                for effect in &mut offered {
                    bind_offer_participant_subject(effect, *player);
                }
                return compile_effect(
                    &EffectAst::Permissions(PermissionEffectAst::AnyPlayerMay {
                        players,
                        effects: offered,
                    }),
                    ctx,
                )
                .map(Some);
            }
            let saved_last_object_tag = ctx.last_object_tag.clone();
            let saved_last_player_filter = ctx.last_player_filter.clone();
            if matches!(player, PlayerAst::ItsController | PlayerAst::ItsOwner)
                && let Some(tag) = single_cast_tagged_reference_tag(effects, ctx)?
            {
                ctx.last_object_tag = Some(tag);
            }
            let subject = LoweredSubject::resolve_chooser(*player, ctx, true, true, true)?;
            let player_filter = subject.into_player_filter();
            ctx.last_object_tag = saved_last_object_tag;
            // The may-decider ("you" in "you may …") is the chooser, not a
            // referenced player; don't let it shadow "that player" inside the may
            // ("you may have that player lose 2 life" → the triggering opponent).
            // An iterated "that player may" actor is different: relative
            // filters inside that offer name the same participant and must not
            // fall back to the trigger's broad lexical player filter.
            ctx.last_player_filter = if matches!(player_filter, PlayerFilter::IteratedPlayer) {
                Some(PlayerFilter::IteratedPlayer)
            } else if matches!(player, PlayerAst::Target | PlayerAst::TargetOpponent) {
                // The enclosing offer introduced this player as an explicit
                // target. Keep that target in scope while lowering references
                // to the same participant inside the offer (for example,
                // "target opponent may ... They may ..."). This does not
                // create a second target choice: the MayByPlayer subject owns
                // the one explicit target declaration.
                Some(player_filter.clone())
            } else {
                saved_last_player_filter
            };
            let payment_actions = optional_payment_actions(effects, ctx.has_announced_x);
            let (inner_effects, inner_choices) = compile_effects_preserving_last_effect(
                payment_actions.as_deref().unwrap_or(effects), ctx,
            )?;
            if inner_effects.is_empty() {
                return Err(CardTextError::ParseError(
                    "empty compiled may-by-player effect branch is unsupported".to_string(),
                ));
            }
            let inner_effects = scope_may_decider_search_effects(inner_effects, &player_filter);
            let mut choices = inner_choices;
            choices.extend(subject.into_choices());
            if compiled_effects_are_play_permissions(&inner_effects)
                || compiled_effects_handle_their_own_optional_cast_choice(&inner_effects)
            {
                return Ok(Some((inner_effects, choices)));
            }
            // "You may put a sticker on it, then it becomes ..." changes
            // subject after the comma. Only placement is the player's choice.
            if let [program] = inner_effects.as_slice()
                && let Some(sequence) = program.downcast_ref::<crate::effects::SequenceEffect>()
                && sequence.surface == ironsmith_core::SequenceSurface::CommaThen
                && let [first, second] = sequence.effects.as_slice()
                && first.downcast_ref::<crate::effects::TaggedEffect>()
                    .is_some_and(|tag| tag.effect.downcast_ref::<crate::effects::PutStickerEffect>().is_some())
                && second.downcast_ref::<crate::effects::TaggedEffect>()
                    .is_some_and(|tag| tag.effect.downcast_ref::<crate::effects::ApplyContinuousEffect>().is_some())
            {
                return Ok(Some((vec![
                    Effect::may_player(player_filter, vec![first.clone()]),
                    second.clone(),
                ], choices)));
            }
            let effect = Effect::may_player(player_filter, inner_effects);
            let effect = with_optional_payment_mode(effect, payment_actions.is_some());
            (vec![effect], choices)
        }
        EffectAst::Permissions(PermissionEffectAst::AnyPlayerMay { players, effects }) => {
            if effects.is_empty() {
                return Err(CardTextError::ParseError(
                    "empty any-player-may effect branch is unsupported".to_string(),
                ));
            }
            let offers = [EffectAst::Permissions(PermissionEffectAst::MayByPlayer {
                player: PlayerAst::That,
                effects: effects.clone(),
            })];
            let (inner_effects, inner_choices) =
                compile_effects_in_iterated_player_context(&offers, ctx, None)?;
            // An offer to spend a participant's own resources (or take
            // damage themselves) remains open to the next player. Moving a
            // single shared card, on the other hand, consumes the offer.
            let independent = matches!(inner_effects.as_slice(), [offer] if
                offer.downcast_ref::<crate::effects::MayEffect<Effect>>().is_some_and(|may| {
                    may.effects.last().is_some_and(|action| {
                        action.downcast_ref::<crate::effects::PayLifeEffect>()
                            .is_some_and(|e| matches!(e.player, ChooseSpec::Player(PlayerFilter::IteratedPlayer)))
                        || action.downcast_ref::<crate::effects::SacrificePlayerEffect>()
                            .is_some_and(|e| e.player == PlayerFilter::IteratedPlayer)
                        || action.downcast_ref::<crate::effects::DiscardEffect>()
                            .is_some_and(|e| e.player == PlayerFilter::IteratedPlayer)
                        || action.as_tap().is_some_and(|e| e.actor == Some(PlayerFilter::IteratedPlayer))
                        || action.as_deal_damage()
                            .is_some_and(|e| matches!(e.target, ChooseSpec::Player(PlayerFilter::IteratedPlayer)))
                    })
                }));
            // Each player chooses in APNAP order before anyone sacrifices.
            // The simultaneous player-action path stages the choices and
            // commits the selected permanents as a single event (CR 101.4).
            let simultaneous_sacrifices = matches!(inner_effects.as_slice(), [offer] if
                offer.downcast_ref::<crate::effects::MayEffect<Effect>>()
                    .and_then(|may| may.effects.last())
                    .and_then(|action| action.downcast_ref::<crate::effects::SacrificePlayerEffect>())
                    .is_some_and(|e| e.player == PlayerFilter::IteratedPlayer));
            let effect = Effect::new(crate::effects::ForPlayersEffect {
                filter: players.clone(),
                effects: inner_effects,
                starting_with_controller: !independent,
                sequential: independent && !simultaneous_sacrifices,
                stop_after_first_happened: !independent,
                announcement_condition: None,
            });
            (vec![effect], inner_choices)
        }
        EffectAst::ForEach(ForEachEffectAst::RepeatThisProcessMay) => (
            vec![Effect::new(crate::effects::RepeatProcessPromptEffect::new(
                ironsmith_core::RepeatProcessPromptKind::MayRepeatAnyNumberOfTimes,
            ))],
            Vec::new(),
        ),
        EffectAst::Conditionals(ConditionalEffectAst::UnlessPays {
            effects,
            player,
            cost,
            before_delayed_step,
        }) => {
            // A trailing "unless they pay" attached to an each-player
            // instruction is evaluated separately for every iterated player.
            // Keep the payment inside the loop so `they` resolves against the
            // loop binding rather than an outer (often "you") antecedent.
            if matches!(player, PlayerAst::That)
                && let [per_player] = effects.as_slice()
            {
                let rewritten = match per_player {
                    EffectAst::ForEach(ForEachEffectAst::ForEachPlayer {
                        effects: per_player_effects,
                    }) => Some(EffectAst::ForEach(ForEachEffectAst::ForEachPlayer {
                        effects: vec![EffectAst::Conditionals(ConditionalEffectAst::UnlessPays {
                            effects: per_player_effects.clone(),
                            player: *player,
                            cost: cost.clone(),
                            before_delayed_step: *before_delayed_step,
                        })],
                    })),
                    EffectAst::ForEach(ForEachEffectAst::ForEachOpponent {
                        effects: per_player_effects,
                    }) => Some(EffectAst::ForEach(ForEachEffectAst::ForEachOpponent {
                        effects: vec![EffectAst::Conditionals(ConditionalEffectAst::UnlessPays {
                            effects: per_player_effects.clone(),
                            player: *player,
                            cost: cost.clone(),
                            before_delayed_step: *before_delayed_step,
                        })],
                    })),
                    EffectAst::ForEach(ForEachEffectAst::ForEachPlayersFiltered {
                        sequential: false,
                        filter,
                        effects: per_player_effects,
                    }) => Some(EffectAst::ForEach(
                        ForEachEffectAst::ForEachPlayersFiltered {
                            sequential: false,
                            filter: filter.clone(),
                            effects: vec![EffectAst::Conditionals(
                                ConditionalEffectAst::UnlessPays {
                                    effects: per_player_effects.clone(),
                                    player: *player,
                                    cost: cost.clone(),
                                    before_delayed_step: *before_delayed_step,
                                },
                            )],
                        },
                    )),
                    _ => None,
                };
                if let Some(rewritten) = rewritten {
                    return Ok(Some(compile_effect(&rewritten, ctx)?));
                }
            }

            if effects.len() == 1
                && let EffectAst::ForEach(ForEachEffectAst::ForEachObject {
                    filter,
                    effects: per_object_effects,
                }) = &effects[0]
            {
                let rewritten = EffectAst::ForEach(ForEachEffectAst::ForEachObject {
                    filter: filter.clone(),
                    effects: vec![EffectAst::Conditionals(ConditionalEffectAst::UnlessPays {
                        effects: per_object_effects.clone(),
                        player: *player,
                        cost: cost.clone(),
                        before_delayed_step: *before_delayed_step,
                    })],
                });
                return Ok(Some(compile_effect(&rewritten, ctx)?));
            }

            let previous_last_player_filter = ctx.last_player_filter.clone();
            // The payment is offered before the consequence executes. Preserve
            // the enclosing object binding before lowering a sacrifice/destroy
            // can replace it with that future action's result tag.
            let cost_reference_env = current_reference_env(ctx);
            let (inner_effects, inner_choices) = compile_effects(effects, ctx)?;
            let (player_filter, mut player_choices) = match player {
                // The payer is determined before the conditional effects
                // execute. Bind an inline target's controller to the target
                // chosen on activation, not an outcome tag those effects will
                // create later (including coordinated source/target moves).
                PlayerAst::ItsController if inner_choices.iter().any(ChooseSpec::is_target) => (
                    PlayerFilter::ControllerOf(crate::target::ObjectRef::Target),
                    Vec::new(),
                ),
                PlayerAst::Target => (
                    PlayerFilter::target_player(),
                    vec![ChooseSpec::target_player()],
                ),
                PlayerAst::TargetOpponent => (
                    PlayerFilter::target_opponent(),
                    vec![ChooseSpec::target(ChooseSpec::Player(
                        PlayerFilter::Opponent,
                    ))],
                ),
                _ => (
                    unless_payer_before_consequence(
                        resolve_unless_player_filter(
                            *player,
                            &current_reference_env(ctx),
                            previous_last_player_filter,
                        )?,
                        &inner_effects,
                    ),
                    Vec::new(),
                ),
            };
            if !matches!(*player, PlayerAst::Implicit) {
                ctx.last_player_filter = Some(player_filter.clone());
            }
            let mut choices = inner_choices;
            choices.append(&mut player_choices);
            let runtime_cost =
                crate::lowering::cost_materialization::materialize_compiler_core_payment_cost(cost)?;
            let payer_relative_cost = normalize_unless_cost_for_payer(runtime_cost);
            // With no object antecedent before the instruction, an authored
            // `it` in the payment names the target that instruction itself
            // declared and tagged, even when a wrapper (ExecuteWithSource)
            // restored the ambient frame after producing the tag ("target
            // enchantment deals damage ... unless that player sacrifices
            // it", Enchanter's Bane). An antecedent captured before the
            // instruction still wins, so a sacrifice/destroy consequence
            // cannot replace it with its own result tag.
            let mut cost_reference_env = cost_reference_env;
            if !matches!(
                cost_reference_env.last_object_tag,
                crate::model::reference_state::RefState::Known(_)
            ) && let Some((tag, _)) =
                super::prepared_effects::last_tagged_default_target(&inner_effects)
            {
                cost_reference_env.last_object_tag =
                    crate::model::reference_state::RefState::Known(tag);
            }
            // A possessive "it" in a payment for one announced object target
            // reads that target's characteristic at payment time. Do not
            // infer a target when multiple distinct object targets exist.
            let enclosing_target = sole_announced_object_target(&choices);
            let resolved_cost = resolve_total_cost_it_tags_with_enclosing_target(
                &payer_relative_cost, &cost_reference_env, enclosing_target,
            )?;
            let effect = Effect::new(crate::effects::UnlessPaysEffect {
                player: player_filter,
                effects: inner_effects,
                cost: resolved_cost,
                leading_surface: false,
                before_delayed_step: *before_delayed_step,
            });
            (vec![effect], choices)
        }
        EffectAst::Conditionals(ConditionalEffectAst::UnlessAction {
            effects,
            alternative,
            player,
        }) => {
            if effects.len() == 1
                && let EffectAst::ForEach(ForEachEffectAst::ForEachObject {
                    filter,
                    effects: per_object_effects,
                }) = &effects[0]
            {
                let rewritten = EffectAst::ForEach(ForEachEffectAst::ForEachObject {
                    filter: filter.clone(),
                    effects: vec![EffectAst::Conditionals(
                        ConditionalEffectAst::UnlessAction {
                            effects: per_object_effects.clone(),
                            alternative: alternative.clone(),
                            player: *player,
                        },
                    )],
                });
                return Ok(Some(compile_effect(&rewritten, ctx)?));
            }

            let previous_last_player_filter = ctx.last_player_filter.clone();
            let (inner_effects, inner_choices) = compile_effects(effects, ctx)?;
            // In `destroy/counter target ... unless its controller ...`, the
            // possessive refers to the target declared by this same primary
            // action. A trigger setup tag may still be the ambient
            // `last_object_tag`; do not let that unrelated antecedent steal
            // the decision from the actual target's controller.
            let mut unless_player_choices = Vec::new();
            let player_filter = if matches!(player, PlayerAst::ItsController)
                && inner_choices.iter().any(ChooseSpec::is_target)
            {
                PlayerFilter::ControllerOf(crate::target::ObjectRef::Target)
            } else if matches!(player, PlayerAst::Target | PlayerAst::TargetOpponent)
                && resolve_unless_player_filter(
                    *player,
                    &current_reference_env(ctx),
                    previous_last_player_filter.clone(),
                )
                .is_err()
            {
                // "... unless target opponent has ..." introduces the
                // unless-player as this clause's own target; declare it here
                // so the alternative can refer back to it.
                let subject =
                    LoweredSubject::resolve_affected_player(*player, ctx, true, true, false)?;
                let filter = subject.clone_player_filter();
                unless_player_choices = subject.into_choices();
                filter
            } else {
                unless_payer_before_consequence(
                    resolve_unless_player_filter(
                        *player,
                        &current_reference_env(ctx),
                        previous_last_player_filter,
                    )?,
                    &inner_effects,
                )
            };
            if !matches!(*player, PlayerAst::Implicit) {
                ctx.last_player_filter = Some(player_filter.clone());
            }
            // The alternative ("unless they discard a card") is performed by
            // the deciding player, so its pronoun actor resolves against the
            // unless-player rather than whatever the consequence referenced
            // last.
            let (alt_effects, alt_choices) = if matches!(*player, PlayerAst::Implicit) {
                compile_effects(alternative, ctx)?
            } else {
                // The unless-player was introduced (and, if targeted, declared)
                // by this clause; the alternative refers back to it.
                let unless_player_filter = ctx.last_player_filter.clone();
                ctx.last_player_filter =
                    Some(as_followup_player_alias(player_filter.clone()));
                let compiled = compile_effects(alternative, ctx);
                ctx.last_player_filter = unless_player_filter;
                compiled?
            };
            // The alternative ("unless they pay X life") is performed by the
            // deciding player before the consequence exists; a payer bound to
            // the consequence's sacrifice result names that same player.
            let alt_effects = alt_effects
                .into_iter()
                .map(|effect| {
                    if let Some(pay_life) = effect.downcast_ref::<crate::effects::PayLifeEffect>()
                        && let ChooseSpec::Player(payer) = &pay_life.player
                        && unless_payer_before_consequence(payer.clone(), &inner_effects)
                            != *payer
                    {
                        let mut rebound = pay_life.clone();
                        rebound.player = ChooseSpec::Player(player_filter.clone());
                        return Effect::new(rebound);
                    }
                    effect
                })
                .collect::<Vec<_>>();
            let effect = if matches!(player_filter, PlayerFilter::You)
                && let Some((main_label, alternative_label)) =
                    binary_pile_choice_labels(effects, alternative)
            {
                Effect::choose_one(vec![
                    EffectMode {
                        source_text: main_label.to_string(),
                        effects: inner_effects,
                    },
                    EffectMode {
                        source_text: alternative_label.to_string(),
                        effects: alt_effects,
                    },
                ])
            } else {
                Effect::unless_action(inner_effects, alt_effects, player_filter)
            };
            let mut choices = inner_choices;
            choices.extend(unless_player_choices);
            choices.extend(alt_choices);
            (vec![effect], choices)
        }
        EffectAst::Conditionals(ConditionalEffectAst::IfResult { predicate, effects }) => {
            let condition = if crate::reference_resolution::if_result_predicate_is_searched_library(predicate) {
                ctx.last_library_search_effect_id.or(ctx.last_effect_id)
            } else {
                ctx.last_effect_id
            }
            .ok_or_else(|| {
                CardTextError::ParseError("missing prior effect for if clause".to_string())
            })?;
            let (inner_effects, inner_choices) = with_preserved_lowering_context(
                ctx,
                |ctx| {
                    ctx.last_effect_id = Some(condition);
                    ctx.bind_unbound_x_to_last_effect =
                        predicate != &IfResultPredicate::AcceptedChoice;
                },
                |ctx| compile_effects(effects, ctx),
            )?;
            let predicate = effect_predicate_from_if_result(predicate.clone());
            let effect = Effect::if_then(condition, predicate, inner_effects);
            (vec![effect], inner_choices)
        }
        EffectAst::Conditionals(ConditionalEffectAst::WhenResult { predicate, effects }) => {
            let condition = ctx.last_effect_id.ok_or_else(|| {
                CardTextError::ParseError("missing prior effect for when clause".to_string())
            })?;
            let (inner_effects, inner_choices) = with_preserved_lowering_context(
                ctx,
                |ctx| {
                    ctx.last_effect_id = Some(condition);
                    ctx.bind_unbound_x_to_last_effect = true;
                },
                |ctx| compile_effects(effects, ctx),
            )?;
            let predicate = effect_predicate_from_if_result(predicate.clone());
            let effect =
                Effect::reflexive_trigger(condition, predicate, inner_effects, inner_choices);
            (vec![effect], Vec::new())
        }
        EffectAst::ForEach(ForEachEffectAst::ForEachOpponent { effects }) => {
            let (inner_effects, inner_choices) =
                compile_effects_in_iterated_player_context(effects, ctx, None)?;
            let effect = Effect::for_each_opponent(inner_effects);
            (vec![effect], inner_choices)
        }
        EffectAst::ForEach(ForEachEffectAst::ForEachPlayersFiltered {
            filter,
            effects,
            sequential,
        }) => {
            let (mut inner_effects, inner_choices) =
                compile_effects_in_iterated_player_context(effects, ctx, None)?;
            // "For each opponent who has three or more poison counters as you
            // cast this spell, ..." (Geth's Summons): the participant gate is
            // fixed on casting; it selects which iterations announce targets
            // and is not rechecked on resolution (CR 601.2c).
            let announcement_condition = if matches!(
                effects.as_slice(),
                [EffectAst::Conditionals(ConditionalEffectAst::Conditional {
                    predicate: crate::cards::builders::PredicateAst::Player(
                        crate::cards::builders::PlayerPredicateAst::PlayerHasPoisonCountersOrMore {
                            as_you_cast: true,
                            ..
                        },
                    ),
                    if_false,
                    ..
                })] if if_false.is_empty()
            ) {
                take_cast_time_participant_gate(&mut inner_effects)
            } else {
                None
            };
            let effect = if *sequential || announcement_condition.is_some() {
                Effect::new(crate::effects::ForPlayersEffect {
                    filter: filter.clone(),
                    effects: inner_effects,
                    sequential: *sequential,
                    starting_with_controller: false,
                    stop_after_first_happened: false,
                    announcement_condition,
                })
            } else {
                try_compile_simultaneous_each_player_scry(filter.clone(), &inner_effects)
                    .unwrap_or_else(|| Effect::for_players(filter.clone(), inner_effects))
            };
            let mut target_choices = Vec::new();
            collect_targeted_player_specs_from_player_filter(filter, &mut target_choices);
            let mut compiled = target_choices
                .iter()
                .cloned()
                .map(|spec| Effect::new(crate::effects::TargetOnlyEffect::new(spec)))
                .collect::<Vec<_>>();
            compiled.push(effect);
            let mut choices = target_choices;
            for choice in inner_choices {
                push_choice(&mut choices, choice);
            }
            (compiled, choices)
        }
        EffectAst::ForEach(ForEachEffectAst::ForEachPlayer { effects }) => {
            if let [
                EffectAst::Permissions(PermissionEffectAst::May {
                    effects: may_effects,
                }),
            ] = effects.as_slice()
                && let [EffectAst::Coordination(coordination)] = may_effects.as_slice()
                && coordination.kind == crate::model::CoordinationKindAst::Sequence
                && coordination.boundaries.last().is_some_and(|boundary| {
                    boundary.operator == crate::model::CoordinationOperatorAst::CommaThen
                })
                && let Some((followup_member, antecedent_members)) =
                    coordination.members.split_last()
                && let [followup] = followup_member.effects.as_slice()
                && matches!(
                    followup,
                    EffectAst::ForEach(ForEachEffectAst::ForEachOpponentDoesNot { .. })
                )
            {
                let antecedent_may_effects = antecedent_members
                    .iter()
                    .flat_map(|member| member.effects.iter().cloned())
                    .collect::<Vec<_>>();
                if !antecedent_may_effects.is_empty() {
                    let antecedent = EffectAst::ForEach(ForEachEffectAst::ForEachPlayer {
                        effects: vec![EffectAst::Permissions(PermissionEffectAst::May {
                            effects: antecedent_may_effects,
                        })],
                    });
                    if let Some((effects, choices)) =
                        compile_if_do_with_opponent_doesnt(&antecedent, followup, ctx)?
                    {
                        return Ok(Some((effects, choices)));
                    }
                }
            }
            if let [
                EffectAst::Permissions(PermissionEffectAst::May {
                    effects: may_effects,
                }),
            ] = effects.as_slice()
                && let [
                    EffectAst::CommaThen {
                        effects: comma_then_effects,
                    },
                ] = may_effects.as_slice()
                && let Some((followup, antecedent_may_effects)) = comma_then_effects.split_last()
                && !antecedent_may_effects.is_empty()
                && matches!(
                    followup,
                    EffectAst::ForEach(ForEachEffectAst::ForEachOpponentDoesNot { .. })
                )
            {
                let antecedent = EffectAst::ForEach(ForEachEffectAst::ForEachPlayer {
                    effects: vec![EffectAst::Permissions(PermissionEffectAst::May {
                        effects: antecedent_may_effects.to_vec(),
                    })],
                });
                if let Some((effects, choices)) =
                    compile_if_do_with_opponent_doesnt(&antecedent, followup, ctx)?
                {
                    return Ok(Some((effects, choices)));
                }
            }
            if let [
                EffectAst::Permissions(PermissionEffectAst::May {
                    effects: may_effects,
                }),
            ] = effects.as_slice()
                && let Some((followup, antecedent_may_effects)) = may_effects.split_last()
                && !antecedent_may_effects.is_empty()
                && matches!(
                    followup,
                    EffectAst::ForEach(ForEachEffectAst::ForEachOpponentDoesNot { .. })
                )
            {
                let antecedent = EffectAst::ForEach(ForEachEffectAst::ForEachPlayer {
                    effects: vec![EffectAst::Permissions(PermissionEffectAst::May {
                        effects: antecedent_may_effects.to_vec(),
                    })],
                });
                if let Some((effects, choices)) =
                    compile_if_do_with_opponent_doesnt(&antecedent, followup, ctx)?
                {
                    return Ok(Some((effects, choices)));
                }
            }
            if let Some((followup, antecedent_effects)) = effects.split_last()
                && !antecedent_effects.is_empty()
                && matches!(
                    followup,
                    EffectAst::ForEach(ForEachEffectAst::ForEachOpponentDoesNot { .. })
                )
            {
                let antecedent = EffectAst::ForEach(ForEachEffectAst::ForEachPlayer {
                    effects: antecedent_effects.to_vec(),
                });
                if let Some((effects, choices)) =
                    compile_if_do_with_opponent_doesnt(&antecedent, followup, ctx)?
                {
                    return Ok(Some((effects, choices)));
                }
            }
            let (inner_effects, inner_choices) =
                compile_effects_in_iterated_player_context(effects, ctx, None)?;
            let effect =
                try_compile_simultaneous_each_player_scry(PlayerFilter::Any, &inner_effects)
                    .unwrap_or_else(|| Effect::for_players(PlayerFilter::Any, inner_effects));
            (vec![effect], inner_choices)
        }
        EffectAst::DirectionalAdjacentPlayerControl {
            filter,
            left_option,
            right_option,
            all_matching,
            fixed_direction,
            controller_chooses,
        } => {
            let mut directional = crate::effects::DirectionalAdjacentPlayerControlEffect::new(
                filter.clone(),
                left_option.clone(),
                right_option.clone(),
            );
            directional.all_matching = *all_matching;
            directional.fixed_direction = *fixed_direction;
            directional.controller_chooses = *controller_chooses;
            let effect = Effect::new(directional);
            (vec![effect], Vec::new())
        }
        EffectAst::ForEach(ForEachEffectAst::ForEachTargetPlayers {
            count,
            filter,
            effects,
        }) => {
            let target_spec = resolve_choose_spec_it_tag(
                &ChooseSpec::target(ChooseSpec::Player(filter.clone())).with_count(*count),
                &current_reference_env(ctx),
            )?;
            let ChooseSpec::Player(resolved_filter) = target_spec.base() else {
                return Err(CardTextError::ParseError(
                    "target-player iterator resolved to a non-player target".to_string(),
                ));
            };
            let mut scoped_effects = effects.clone();
            if let PlayerFilter::Excluding { excluded, .. } = resolved_filter {
                bind_target_iteration_exclusion_in_attachment_counts(&mut scoped_effects, excluded);
            }
            let (inner_effects, inner_choices) =
                compile_effects_in_iterated_player_context(&scoped_effects, ctx, None)?;
            let choose_targets =
                Effect::new(crate::effects::TargetOnlyEffect::new(target_spec.clone()));
            let iteration_filter = PlayerFilter::Target(Box::new(resolved_filter.clone()));
            let effect =
                try_compile_simultaneous_each_player_scry(iteration_filter.clone(), &inner_effects)
                    .unwrap_or_else(|| Effect::for_players(iteration_filter, inner_effects));
            let mut choices = vec![target_spec];
            for choice in inner_choices {
                push_choice(&mut choices, choice);
            }
            (vec![choose_targets, effect], choices)
        }
        EffectAst::ForEach(ForEachEffectAst::ForEachObject { filter, effects }) => {
            if let Some(compiled) =
                try_compile_for_each_object_become_copy_of_prior_choice(filter, effects, ctx)?
            {
                return Ok(Some(compiled));
            }
            if let Some(compiled) =
                try_compile_for_each_object_as_damage_source(filter, effects, ctx)?
            {
                return Ok(Some(compiled));
            }
            let resolved_filter = resolve_it_tag(filter, &current_reference_env(ctx))?;
            let mut scoped_effects = effects.clone();
            bind_iterated_damage_source_in_player_loops(&mut scoped_effects, filter);
            // In "for each permanent attached to it, copy that permanent
            // attached to that creature", the attachment destination is the
            // outer host. Bind it before the loop makes `it` its attachment.
            if let Some(host) = resolved_filter.tagged_constraints.iter().find(|constraint| {
                constraint.relation == crate::filter::TaggedOpbjectRelation::AttachedToTaggedObject
            }) {
                for effect in &mut scoped_effects {
                    if let EffectAst::SubjectVerb(SubjectVerbEffectAst {
                        action: SubjectVerbActionAst::Tokens(
                            TokenActionAst::CreateTokenCopy { attached_to, .. }),
                        ..
                    }) = effect {
                        let refers_to_it = attached_to.as_ref().is_some_and(|target| match target {
                            TargetAst::Tagged(tag, _) => tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str(),
                            TargetAst::Object(filter, _, _) => filter.tagged_constraints.iter().any(|constraint| {
                                constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                                    && constraint.tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str()
                            }),
                            _ => false,
                        });
                        if refers_to_it {
                            *attached_to = Some(TargetAst::Tagged(crate::tag::TagRef::of(host.tag.clone()), None));
                        }
                    }
                }
            }
            // "For each tapped nonland permanent target opponent controls,
            // search that player's library ..." (Dichotomancy): an object loop
            // binds no iterated player, so the library owner "that player" is
            // the iterated set's targeted controller. Left as IteratedPlayer it
            // would be rebound to the implicit chooser (you) during lowering,
            // and a later "that player shuffles" would have no antecedent.
            let iterated_target_controller = match resolved_filter.controller.as_ref() {
                Some(controller @ (PlayerFilter::Target(_) | PlayerFilter::AliasedTarget(_)))
                    if !ctx.iterated_player =>
                {
                    Some(as_followup_player_alias(controller.clone()))
                }
                _ => None,
            };
            let mut bound_iterated_library_owner = false;
            if let Some(controller) = iterated_target_controller.as_ref() {
                for effect in &mut scoped_effects {
                    if let EffectAst::ObjectChoices(
                        ObjectChoiceEffectAst::ChooseObjectsAcrossZones {
                            filter: choice_filter,
                            zones,
                            ..
                        },
                    ) = effect
                        && zones.contains(&Zone::Library)
                        && choice_filter.owner == Some(PlayerFilter::IteratedPlayer)
                    {
                        choice_filter.owner = Some(controller.clone());
                        bound_iterated_library_owner = true;
                    }
                }
            }
            let creates_tokens = ironsmith_compiler_resolve::reference_resolution::effects_only_create_tokens(&scoped_effects);
            let collection_tag = creates_tokens
                .then(|| ctx.take_reserved_object_result_tag("created"))
                .flatten();
            let (inner_effects, mut inner_choices) =
                compile_effects_in_iterated_object_context(&scoped_effects, ctx)?;
            // "put a -1/-1 counter on each creature target player controls"
            // (Contagion Engine): the iteration filter's own player target
            // must be declared, since the loop exposes no target of its own.
            let mut filter_player_targets = Vec::new();
            super::effect_dispatch::collect_object_filter_player_target_choices(
                &resolved_filter,
                &mut filter_player_targets,
            );
            let mut compiled = Vec::new();
            for choice in filter_player_targets {
                let reuses_prior_player_target =
                    ctx.last_player_filter.as_ref().is_some_and(|player| {
                        super::effect_dispatch::player_target_choice_matches_filter(&choice, player)
                    });
                if !inner_choices.iter().any(|existing| existing == &choice)
                    && !reuses_prior_player_target
                {
                    compiled.push(Effect::new(crate::effects::TargetOnlyEffect::new(
                        choice.clone(),
                    )));
                    push_choice(&mut inner_choices, choice);
                }
            }
            let mut iteration = Effect::for_each(resolved_filter, inner_effects);
            if creates_tokens
                && let Some(created) = collection_tag.or_else(|| ctx.last_object_tag.clone()
                    .filter(|tag| tag.as_str().starts_with("created_")))
            {
                // Like tagged iteration, the enclosing object loop publishes
                // its complete created collection after all child actions.
                // A child tag alone would retain only the final iteration.
                iteration = iteration.tag_all(created.clone());
                ctx.last_object_tag = Some(created);
            }
            compiled.push(iteration);
            // The trailing "then that player shuffles" names the same player.
            if bound_iterated_library_owner
                && let Some(controller) = iterated_target_controller
                && ctx
                    .last_player_filter
                    .as_ref()
                    .is_none_or(|player| player.mentions_iterated_player())
            {
                ctx.last_player_filter = Some(controller);
            }
            (compiled, inner_choices)
        }
        EffectAst::ForEach(ForEachEffectAst::ForEachTagged { tag, effects }) => {
            let effective_tag = if let Some(concrete) = ctx.snapshot_bindings.lookup(&tag.key).cloned()
            {
                concrete
            } else if tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str() {
                ctx.last_object_tag
                    .clone()
                    .unwrap_or_else(|| (crate::tag::CompilerReferenceTag::It.bind()).into())
            } else {
                tag.clone().into()
            };

            let creates_tokens = ironsmith_compiler_resolve::reference_resolution::effects_only_create_tokens(effects);
            let collection_tag = creates_tokens
                .then(|| ctx.take_reserved_object_result_tag("created"))
                .flatten();
            let (inner_effects, inner_choices) = compile_effects_in_iterated_player_context(
                effects,
                ctx,
                Some(effective_tag.clone()),
            )?;
            let mut effect = Effect::for_each_tagged(effective_tag, inner_effects);
            if creates_tokens
                && let Some(created) = collection_tag.or_else(|| ctx.last_object_tag.clone()
                    .filter(|tag| tag.as_str().starts_with("created_")))
            {
                // The enclosing annotation names the complete loop result;
                // nested re-annotation may mint a different per-iteration tag.
                effect = effect.tag_all(created.clone());
                ctx.last_object_tag = Some(created);
            }
            (vec![effect], inner_choices)
        }
        EffectAst::ForEach(ForEachEffectAst::ForEachTaggedWithControllerAtLastBlockedBy {
            tag,
            blocker_tag,
            effects,
        }) => {
            let resolve_tag = |tag: &TagKey| {
                ctx.snapshot_bindings
                    .lookup(tag)
                    .cloned()
                    .unwrap_or_else(|| tag.clone())
            };
            let effective_tag = resolve_tag(tag);
            let effective_blocker_tag = resolve_tag(blocker_tag);
            let (inner_effects, inner_choices) = compile_effects_in_iterated_player_context(
                effects,
                ctx,
                Some(effective_tag.clone()),
            )?;
            let effect = Effect::for_each_tagged_with_controller_at_last_blocked_by(
                effective_tag,
                inner_effects,
                effective_blocker_tag,
            );
            (vec![effect], inner_choices)
        }
        EffectAst::MoveTaggedGroupToZone { tag, zone } => {
            let effective_tag = ctx
                .snapshot_bindings
                .lookup(&tag.key)
                .cloned()
                .unwrap_or_else(|| tag.clone().into());
            let effect = Effect::for_each_tagged(
                effective_tag,
                vec![Effect::move_to_zone(ChooseSpec::Iterated, *zone, false)],
            );
            (vec![effect], Vec::new())
        }
        EffectAst::SnapshotLastObjectTag { into } => {
            // Lowering-time alias: bind `into` to the concrete tag currently in
            // `last_object_tag` so later composed effects can reference the
            // earlier looked-at pool even after an intervening `ChooseObjects`
            // clobbers `last_object_tag`. Emits no runtime effect.
            if let Some(concrete) = ctx.last_object_tag.clone() {
                ctx.snapshot_bindings
                    .replace_alias((into.clone().into(), concrete));
            }
            (Vec::new(), Vec::new())
        }
        EffectAst::ForEach(ForEachEffectAst::ForEachTaggedPlayer { tag, effects, require_evidence }) => {
            let (inner_effects, inner_choices) =
                compile_effects_in_iterated_player_context(effects, ctx, None)?;
            let effect = Effect::new(crate::effects::ForEachTaggedPlayerEffect {
                tag: tag.key().clone(), effects: inner_effects, require_evidence: *require_evidence,
            });
            (vec![effect], inner_choices)
        }
        EffectAst::ForEach(ForEachEffectAst::RepeatProcess {
            effects,
            continue_effect_index,
            continue_predicate,
            max_iterations,
        }) => {
            let (mut body_effects, choices, condition) = with_preserved_lowering_context(
                ctx,
                |_| {},
                |ctx| compile_repeat_process_body(effects, *continue_effect_index,
                    matches!(continue_predicate, IfResultPredicate::ConditionMatched), ctx),
            )?;
            // Targets for a repeated process are declared once when the
            // ability is put on the stack. Synthetic TargetOnly declarations
            // inserted while compiling the body must therefore stay outside
            // the loop; otherwise a target changed by the first iteration is
            // revalidated before the second iteration can begin.
            let target_prelude_count = body_effects
                .iter()
                .take_while(|effect| {
                    effect
                        .downcast_ref::<crate::effects::TargetOnlyEffect>()
                        .is_some()
                })
                .count();
            let mut compiled = body_effects
                .drain(..target_prelude_count)
                .collect::<Vec<_>>();
            // A repeated single-card play consumes the current selection. Appending
            // the next choice would keep casting the first, now stale, incarnation.
            if let [selection, action] = body_effects.as_mut_slice()
                && let Some(choice) = selection.downcast_ref::<crate::effects::ChooseObjectsEffect>()
                && let Some(gate) = action.downcast_ref::<crate::effects::WithIdEffect>()
                && let Some(cast) = gate.effect.downcast_ref::<crate::effects::CastTaggedEffect>()
                && cast.tag == choice.tag
            {
                *selection = Effect::new(choice.clone().replace_tagged_objects());
            }
            let choice_history = repeat_process_choice_history(&body_effects);
            let effect = Effect::new(
                crate::effects::RepeatProcessEffect::new(
                    body_effects,
                    condition,
                    effect_predicate_from_if_result(continue_predicate.clone()),
                )
                .with_choice_history(choice_history)
                .with_max_iterations(*max_iterations),
            );
            compiled.push(effect);
            (compiled, choices)
        }
        EffectAst::ForEach(ForEachEffectAst::ForEachOpponentDoesNot { .. }) => {
            return Err(CardTextError::ParseError(
                "for each opponent who doesn't must follow an opponent clause".to_string(),
            ));
        }
        EffectAst::ForEach(ForEachEffectAst::ForEachPlayerDoesNot { .. }) => {
            return Err(CardTextError::ParseError(
                "for each player who doesn't must follow a player clause".to_string(),
            ));
        }
        EffectAst::ForEach(ForEachEffectAst::ForEachOpponentDid { .. }) => {
            return Err(CardTextError::ParseError(
                "for each opponent who ... this way must follow an opponent clause".to_string(),
            ));
        }
        EffectAst::ForEach(ForEachEffectAst::ForEachPlayerDid { .. }) => {
            return Err(CardTextError::ParseError(
                "for each player who ... this way must follow a player clause".to_string(),
            ));
        }
        _ => return Ok(None),
    };

    Ok(Some(compiled))
}

/// Each object choice in a repeated process body that excludes the
/// process's earlier choices (`PriorProcessChoices`, set by resolve for
/// "except that <player> can't choose a card already chosen for <this>")
/// asks the process to accumulate its chosen objects across rounds.
fn repeat_process_choice_history(
    body: &[Effect],
) -> Vec<ironsmith_core::RepeatProcessChoiceHistory> {
    fn visit(effect: &Effect, out: &mut Vec<ironsmith_core::RepeatProcessChoiceHistory>) {
        if let Some(choose) = effect.downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && choose.filter.tagged_constraints.iter().any(|constraint| {
                constraint.tag.as_str() == ironsmith_core::tag::PRIOR_PROCESS_CHOICES_TAG
                    && constraint.relation == crate::filter::TaggedOpbjectRelation::IsNotTaggedObject
            })
        {
            let history = ironsmith_core::RepeatProcessChoiceHistory::new(
                choose.tag.clone(),
                ironsmith_core::tag::PRIOR_PROCESS_CHOICES_TAG,
            );
            if !out.contains(&history) {
                out.push(history);
            }
        }
        // A nested repeated process owns its own rounds.
        if effect.downcast_ref::<crate::effects::RepeatProcessEffect>().is_some() {
            return;
        }
        effect.visit_child_effects(&mut |child| visit(child, out));
    }
    let mut out = Vec::new();
    for effect in body {
        visit(effect, &mut out);
    }
    out
}

fn single_cast_tagged_reference_tag(
    effects: &[EffectAst],
    ctx: &EffectLoweringContext,
) -> Result<Option<TagKey>, CardTextError> {
    let [
        EffectAst::SubjectVerb(SubjectVerbEffectAst {
            action: SubjectVerbActionAst::Stack(StackActionAst::CastTagged { tag, .. }),
            ..
        }),
    ] = effects
    else {
        return Ok(None);
    };

    if tag.as_str() == "__last_revealed__" {
        return Ok(ctx.last_revealed_tag.clone());
    }
    if tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str() {
        return Ok(ctx.last_object_tag.clone());
    }
    Ok(Some(tag.clone().into()))
}

pub(super) fn try_compile_search_and_reorder_effect(
    effect: &EffectAst,
    ctx: &mut EffectLoweringContext,
) -> Result<Option<(Vec<Effect>, Vec<ChooseSpec>)>, CardTextError> {
    let compiled = match effect {
        EffectAst::Votes(VoteEffectAst::VoteOption { option, effects }) => {
            let mut option_effects_ast = effects.clone();
            force_implicit_vote_token_controller_you(&mut option_effects_ast);
            let (repeat_effects, repeat_choices) = compile_effects(&option_effects_ast, ctx)?;
            (
                vec![Effect::repeat_effects(
                    Value::VoteCount(option.clone()),
                    repeat_effects,
                )],
                repeat_choices,
            )
        }
        EffectAst::Votes(VoteEffectAst::SecretChoiceReveal) => (Vec::new(), Vec::new()),
        EffectAst::Votes(VoteEffectAst::VoteStart { .. })
        | EffectAst::Votes(VoteEffectAst::VoteStartObjects { .. })
        | EffectAst::Votes(VoteEffectAst::VoteStartPlayers { .. })
        | EffectAst::Votes(VoteEffectAst::VoteExtra { .. }) => {
            return Err(CardTextError::ParseError(
                "vote clauses must appear together".to_string(),
            ));
        }
        _ => return Ok(None),
    };

    Ok(Some(compiled))
}

/// The player deciding an "unless" is fixed before its consequence happens
/// (CR 118.12), so "its controller sacrifices it unless they pay ..." can't
/// name the controller of the object the consequence would sacrifice later.
/// When the resolved payer points at the result tag of the consequence's own
/// sacrifice, use that sacrifice's actor instead.
fn unless_payer_before_consequence(payer: PlayerFilter, consequence: &[Effect]) -> PlayerFilter {
    let tag = match &payer {
        PlayerFilter::ControllerOf(crate::target::ObjectRef::Tagged(tag))
        | PlayerFilter::AliasedControllerOf(crate::target::ObjectRef::Tagged(tag))
            if crate::reference_helpers::is_sacrificed_object_reference_tag(tag.as_str()) =>
        {
            tag.clone()
        }
        _ => return payer,
    };
    fn actor_for(effects: &[Effect], tag: &crate::tag::TagKey) -> Option<PlayerFilter> {
        for effect in effects {
            if let Some(choose) = effect.downcast_ref::<crate::effects::ChooseObjectsEffect>()
                && &choose.tag == tag
            {
                return Some(choose.chooser.clone());
            }
            if let Some(sacrifice) = effect.downcast_ref::<crate::effects::SacrificeTargetEffect>()
                && let Some(player) = sacrifice.player.clone()
            {
                return Some(player);
            }
            if let Some(sequence) = effect.downcast_ref::<crate::effects::SequenceEffect>()
                && let Some(player) = actor_for(&sequence.effects, tag)
            {
                return Some(player);
            }
        }
        None
    }
    actor_for(consequence, &tag).unwrap_or(payer)
}

#[cfg(test)]
mod zipped_self_damage_lowering_tests {
    use super::*;
    fn owners(effect: &Effect, found: &mut Vec<crate::effects::DealDamageBySourcesEffect>) {
        assert!(
            effect
                .downcast_ref::<crate::effects::ForEachObject>()
                .is_none(),
            "reflexive source set must not survive as a serial loop"
        );
        if let Some(damage) = effect.downcast_ref::<crate::effects::DealDamageBySourcesEffect>() {
            found.push(damage.clone());
        }
        effect.visit_child_effects(&mut |child| owners(child, found));
    }
    #[test]
    fn direct_and_explicit_iteration_shapes_lower_to_the_same_zipped_owner() {
        for nested in [false, true] {
            for unpreventable in [false, true] {
                let mut filter = ObjectFilter::creature();
                filter.tapped = true;
                filter.set_plural_object_noun_surface(true);
                let source = TargetAst::Object(filter.clone(), None, None);
                let mut ast = EffectAst::subject_verb_damage_with_source(
                    source.clone(),
                    Value::SourcePower,
                    source,
                );
                if let EffectAst::SubjectVerb(SubjectVerbEffectAst {
                    action:
                        SubjectVerbActionAst::Damage(DamageActionAst::DealDamageEqualToPower {
                            unpreventable: value,
                            ..
                        }),
                    ..
                }) = &mut ast
                {
                    *value = unpreventable;
                } else {
                    panic!("expected power damage");
                }
                if nested {
                    ast = EffectAst::ForEach(ForEachEffectAst::ForEachObject {
                        filter,
                        effects: vec![ast],
                    });
                }
                let (effects, choices) =
                    compile_effect(&ast, &mut EffectLoweringContext::new()).unwrap();
                assert!(choices.is_empty());
                let mut found = Vec::new();
                for effect in &effects {
                    owners(effect, &mut found);
                }
                assert_eq!(found.len(), 1);
                assert_eq!(
                    found[0].recipient_binding,
                    ironsmith_core::DamageRecipientSetBinding::EachSource
                );
                assert_eq!(
                    found[0].source_binding,
                    ironsmith_core::DamageSourceSetBinding::LiveMembers
                );
                assert_eq!(found[0].amount, Value::SourcePower);
                assert_eq!(found[0].unpreventable, unpreventable);
            }
        }
    }
}

#[cfg(test)]
mod sole_announced_object_target_tests {
    use super::*;

    #[test]
    fn one_choice_spec_does_not_imply_one_target() {
        let target = ChooseSpec::target(ChooseSpec::Object(ObjectFilter::creature()));
        assert!(sole_announced_object_target(&[target.clone()]).is_some());
        assert!(sole_announced_object_target(&[
            target.clone().with_count(ChoiceCount::exactly(2))
        ]).is_none());
        assert!(sole_announced_object_target(&[
            target.clone().with_count(ChoiceCount::up_to(1))
        ]).is_none());
        assert!(sole_announced_object_target(&[
            target.with_count_value(ChoiceCount::exactly(1), Value::Fixed(1))
        ]).is_none());
    }
}

/// Unwrap the single participant gate of a cast-time "for each opponent
/// who ..." body, keeping its target declarations in place.
fn take_cast_time_participant_gate(effects: &mut Vec<Effect>) -> Option<crate::effect::Condition> {
    let index = effects
        .iter()
        .position(|effect| effect.downcast_ref::<crate::effects::ConditionalEffect>().is_some())?;
    let conditional = effects[index].downcast_ref::<crate::effects::ConditionalEffect>()?;
    if !conditional.if_false.is_empty() {
        return None;
    }
    let condition = conditional.condition.clone();
    let body = conditional.if_true.clone();
    effects.splice(index..=index, body);
    Some(condition)
}
