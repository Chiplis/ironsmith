use crate::alternative_cast::CastingMethod;
use crate::effect::EffectOutcome;
use crate::effects::ExecutionContext;
use crate::effects::ExecutionError;
use crate::filter::AlternativeCastKind;
use crate::filter::ObjectFilterExt as _;
use crate::game_state::GameState;
use crate::ids::{ObjectId, PlayerId};
use crate::triggers::TriggerEvent;
use crate::zone::Zone;

/// Keep a replacement/program execution failure typed across the cast-to-effect
/// boundary. Other casting failures retain the existing impossible-effect form.
pub(super) fn effect_driven_cast_error(error: crate::game_loop::GameLoopError) -> ExecutionError {
    match error {
        crate::game_loop::GameLoopError::ExecutionFailed(error) => error,
        error => ExecutionError::Impossible(error.to_string()),
    }
}

pub(super) fn register_effect_driven_spell_cast(
    game: &mut GameState,
    new_id: ObjectId,
    caster: PlayerId,
    from_zone: Zone,
    provenance: crate::provenance::ProvNodeId,
) -> Result<TriggerEvent, ExecutionError> {
    register_effect_driven_spell_cast_with_outputs(game, new_id, caster, from_zone, provenance)
        .map(|outputs| outputs.outcome.events[0].clone())
}

pub(super) fn register_effect_driven_spell_cast_with_outputs(
    game: &mut GameState,
    new_id: ObjectId,
    caster: PlayerId,
    from_zone: Zone,
    provenance: crate::provenance::ProvNodeId,
) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
    // Publication remains after the effect-driven CR 601 transaction. Its
    // capture owner records cast history without duplicating commander casts.
    let (outputs, mut captured) = crate::game_loop::capture_completed_spell_cast_with_outputs(
        game, new_id, caster, from_zone, provenance,
    )?;
    captured.defer_into_game(game);
    Ok(outputs)
}

pub(super) fn with_spell_cast_event(
    outcome: EffectOutcome,
    game: &mut GameState,
    new_id: ObjectId,
    caster: PlayerId,
    from_zone: Zone,
    provenance: crate::provenance::ProvNodeId,
) -> Result<EffectOutcome, ExecutionError> {
    with_spell_cast_event_with_outputs(outcome, game, new_id, caster, from_zone, provenance)
        .map(crate::effects::CompletedEffectOutputs::into_outcome)
}

pub(super) fn with_spell_cast_event_with_outputs(
    outcome: EffectOutcome,
    game: &mut GameState,
    new_id: ObjectId,
    caster: PlayerId,
    from_zone: Zone,
    provenance: crate::provenance::ProvNodeId,
) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
    let capture = register_effect_driven_spell_cast_with_outputs(
        game, new_id, caster, from_zone, provenance,
    )?;
    let mut outputs = crate::effects::CompletedEffectOutputs::aggregate_only(
        outcome.with_events(capture.outcome.events.clone()),
    );
    outputs.retain_owned_child(capture);
    Ok(outputs)
}

#[derive(Debug, Clone)]
pub(super) struct EffectDrivenCastOption {
    pub object_id: ObjectId,
    pub from_zone: Zone,
    pub casting_method: CastingMethod,
    pub label: String,
    pub requirement: Option<(crate::target::ObjectFilter, crate::filter::FilterContext)>,
}

#[derive(Debug, Clone, Copy)]
pub(super) enum EffectDrivenCastPayment {
    WithoutPayingManaCost,
    AlternativeCost(AlternativeCastKind),
}

#[derive(Debug, Clone)]
pub(super) struct EffectDrivenCastResult {
    pub new_id: ObjectId,
    pub from_zone: Zone,
    pub outputs: crate::effects::PublishedEffectOutputs,
}

/// Complete parent publication at its existing boundary and retain the native
/// cast owner. Neither funding nor the completed cast is reconstructed here.
pub(super) fn complete_effect_driven_cast_with_outputs(
    outcome: EffectOutcome,
    game: &mut GameState,
    cast: EffectDrivenCastResult,
    caster: PlayerId,
    provenance: crate::provenance::ProvNodeId,
) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
    let mut outputs = with_spell_cast_event_with_outputs(
        outcome,
        game,
        cast.new_id,
        caster,
        cast.from_zone,
        provenance,
    )?;
    outputs.retain_published_references([cast.outputs]);
    Ok(outputs)
}

/// Publish a native cast completion without flattening its action output.
pub(crate) fn complete_native_cast_with_outputs(
    outcome: EffectOutcome,
    game: &mut GameState,
    cast: crate::game_loop::EffectDrivenCastOutputs,
    caster: PlayerId,
    from_zone: Zone,
    provenance: crate::provenance::ProvNodeId,
) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
    complete_effect_driven_cast_with_outputs(
        outcome,
        game,
        EffectDrivenCastResult {
            new_id: cast.new_id,
            from_zone,
            outputs: cast.outputs,
        },
        caster,
        provenance,
    )
}

/// Match a caller-supplied permission context, including retained tags from
/// earlier instructions in the same resolution.
fn cast_filter_matches_in_context(
    game: &GameState,
    filter_ctx: &crate::target::FilterContext,
    view: &crate::object::Object,
    filter: &crate::target::ObjectFilter,
) -> bool {
    // A projected Adventure, split half or modal face retains the physical
    // card's id. Looking up current characteristics by that id here would
    // silently reapply the front face (or the off-stack combined halves).
    if game.object(view.id).is_some_and(|physical| std::ptr::eq(view, physical)) {
        filter.matches(view, filter_ctx, game)
    } else {
        filter.matches_non_recursive(view, filter_ctx, game)
    }
}

pub(super) fn effect_driven_cast_options_for_card(
    game: &GameState,
    caster: PlayerId,
    source: ObjectId,
    object_id: ObjectId,
    from_zone: Zone,
    filter: &crate::target::ObjectFilter,
) -> Vec<EffectDrivenCastOption> {
    effect_driven_cast_options_for_card_with_payment(
        game,
        caster,
        source,
        object_id,
        from_zone,
        filter,
        EffectDrivenCastPayment::WithoutPayingManaCost,
    )
}

pub(super) fn effect_driven_cast_options_for_card_in_context(
    game: &GameState,
    caster: PlayerId,
    source: ObjectId,
    object_id: ObjectId,
    from_zone: Zone,
    filter: &crate::target::ObjectFilter,
    payment: EffectDrivenCastPayment,
    filter_ctx: &crate::target::FilterContext,
) -> Vec<EffectDrivenCastOption> {
    effect_driven_cast_options_inner(
        game,
        caster,
        source,
        object_id,
        from_zone,
        filter,
        payment,
        Some(filter_ctx),
    )
}

pub(super) fn effect_driven_cast_options_for_card_with_payment(
    game: &GameState,
    caster: PlayerId,
    source: ObjectId,
    object_id: ObjectId,
    from_zone: Zone,
    filter: &crate::target::ObjectFilter,
    payment: EffectDrivenCastPayment,
) -> Vec<EffectDrivenCastOption> {
    effect_driven_cast_options_inner(
        game, caster, source, object_id, from_zone, filter, payment, None,
    )
}

#[allow(clippy::too_many_arguments)]
fn effect_driven_cast_options_inner(
    game: &GameState,
    caster: PlayerId,
    source: ObjectId,
    object_id: ObjectId,
    from_zone: Zone,
    filter: &crate::target::ObjectFilter,
    payment: EffectDrivenCastPayment,
    filter_ctx: Option<&crate::target::FilterContext>,
) -> Vec<EffectDrivenCastOption> {
    let fallback_context = game.filter_context_for(caster, Some(source)).with_caster(Some(caster));
    let context = filter_ctx.unwrap_or(&fallback_context);
    let matches_filter = |object: &crate::object::Object| {
        // A land front may have a castable Adventure. Only exclude the land
        // face itself, even when the permission does not say "nonland".
        if object.is_land() {
            return false;
        }
        if matches!(payment, EffectDrivenCastPayment::WithoutPayingManaCost) {
            match crate::decision::spell_matches_requirement_with_defined_x(game, caster, object, filter, context) {
                Ok(Some(allowed)) => return allowed,
                Ok(None) => {},
                Err(error) => { game.record_token_resource_failure(&error); return false; }
            }
        }
        cast_filter_matches_in_context(game, context, object, filter)
    };
    let requirement_for = |view: &crate::object::Object| {
        (matches!(payment, EffectDrivenCastPayment::WithoutPayingManaCost)
            && view.abilities.iter().any(|ability| matches!(&ability.kind,
                crate::ability::AbilityKind::Static(rule) if rule.this_spell_x_definition_value().is_some())))
            .then(|| (filter.clone(), context.clone()))
    };
    let Some(object) = game.object(object_id) else {
        return Vec::new();
    };
    if object.zone != from_zone {
        return Vec::new();
    }
    // CR 709.3a: a split card is cast as one half, and only that half is
    // evaluated against the cast permission's filter.
    let chosen_half_view = object.projected_front_half();
    let chosen_half = chosen_half_view.as_ref().unwrap_or(object);

    let mut options = Vec::new();
    if let EffectDrivenCastPayment::AlternativeCost(kind) = payment {
        if !matches_filter(chosen_half) {
            return Vec::new();
        }
        for (idx, method) in object.alternative_casts.iter().enumerate() {
            if alternative_cast_matches_kind(method, kind) {
                options.push(EffectDrivenCastOption {
                    object_id,
                    from_zone,
                    casting_method: CastingMethod::Alternative(idx),
                    label: format!("Cast {} for its {} cost", object.name, method.name()),
                    requirement: requirement_for(chosen_half),
                });
            }
        }
        return options;
    }

    if matches_filter(chosen_half) {
        let casting_method = if from_zone == Zone::Hand && object.owner == caster {
            CastingMethod::Normal
        } else {
            CastingMethod::PlayFrom {
                source,
                zone: from_zone,
                use_alternative: None,
            }
        };
        options.push(EffectDrivenCastOption {
            object_id,
            from_zone,
            casting_method,
            label: format!("Cast {}", object.name),
            requirement: requirement_for(chosen_half),
        });
    }

    if let Some(other_half) = crate::decision::spell_view_for_split_other_half_cast(game, object)
        && matches_filter(&other_half)
    {
        options.push(EffectDrivenCastOption {
            object_id,
            from_zone,
            casting_method: CastingMethod::SplitOtherHalf,
            label: format!("Cast {}", other_half.name),
            requirement: requirement_for(&other_half),
        });
    }

    // CR 702.102: only the caster's hand permits fuse. The proposed
    // combined spell must independently satisfy the instruction's filter.
    if from_zone == Zone::Hand && object.cast_zone_holder() == caster
        && let Some(fused) = crate::decision::spell_view_for_fused_split_cast(game, object)
        && matches_filter(&fused)
    {
        options.push(EffectDrivenCastOption {
            object_id,
            from_zone,
            casting_method: CastingMethod::Fuse,
            label: format!("Cast {} (fused)", fused.name),
            requirement: requirement_for(&fused),
        });
    }

    options
}

fn alternative_cast_matches_kind(
    method: &crate::alternative_cast::AlternativeCastingMethod,
    kind: AlternativeCastKind,
) -> bool {
    use crate::alternative_cast::AlternativeCastingMethod;
    matches!(
        (kind, method),
        (
            AlternativeCastKind::Blitz,
            AlternativeCastingMethod::Blitz { .. }
        ) | (
            AlternativeCastKind::Dash,
            AlternativeCastingMethod::Dash { .. }
        ) | (
            AlternativeCastKind::Flashback,
            AlternativeCastingMethod::Flashback { .. }
        ) | (
            AlternativeCastKind::JumpStart,
            AlternativeCastingMethod::JumpStart { .. }
        ) | (
            AlternativeCastKind::Escape,
            AlternativeCastingMethod::Escape { .. }
        ) | (
            AlternativeCastKind::Madness,
            AlternativeCastingMethod::Madness { .. }
        ) | (
            AlternativeCastKind::Miracle,
            AlternativeCastingMethod::Miracle { .. }
        ) | (
            AlternativeCastKind::Suspend,
            AlternativeCastingMethod::Suspend { .. }
        ) | (
            AlternativeCastKind::Foretell,
            AlternativeCastingMethod::Foretell { .. }
        )
    )
}

pub(super) fn cast_effect_driven_spell_without_paying(
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    caster: PlayerId,
    option: &EffectDrivenCastOption,
) -> Result<Option<EffectDrivenCastResult>, crate::effects::ExecutionError> {
    cast_effect_driven_spell_with_payment(
        game,
        ctx,
        caster,
        option,
        EffectDrivenCastPayment::WithoutPayingManaCost,
    )
}

pub(super) fn cast_effect_driven_spell_with_payment(
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    caster: PlayerId,
    option: &EffectDrivenCastOption,
    payment: EffectDrivenCastPayment,
) -> Result<Option<EffectDrivenCastResult>, ExecutionError> {
    cast_effect_driven_spell_with_payment_policy(game, ctx, caster, option, payment, false)
}

pub(super) fn cast_effect_driven_spell_with_payment_policy(
    game: &mut GameState, ctx: &mut ExecutionContext, caster: PlayerId,
    option: &EffectDrivenCastOption, payment: EffectDrivenCastPayment,
    cancellation_is_decline: bool,
) -> Result<Option<EffectDrivenCastResult>, ExecutionError> {
    // This offer already chose the spell, including which half (or both).
    // Reopening the choice here could bypass the original permission.
    let result = crate::game_loop::cast_spell_from_resolving_effect_with_price_lock_and_outputs(
        game, option.object_id, option.from_zone, caster, &option.casting_method,
        matches!(payment, EffectDrivenCastPayment::WithoutPayingManaCost),
        None, None, None, ironsmith_core::value_model::ManaSpendMode::Normal,
        false, if option.requirement.is_some() { ctx.tagged_objects.clone() } else { Default::default() },
        ctx.provenance, &mut ctx.decision_maker,
        option.requirement.as_ref().map(|(filter, context)| (filter, context)),
        true,
    );
    let result = match result {
        Err(crate::game_loop::GameLoopError::ActionCancelled(_)) if cancellation_is_decline => None,
        other => other.map_err(effect_driven_cast_error)?,
    };
    Ok(result.map(|cast| EffectDrivenCastResult {
        new_id: cast.new_id,
        from_zone: option.from_zone,
        outputs: cast.outputs,
    }))
}


pub(super) fn choose_effect_driven_cast_option(
    game: &mut GameState, ctx: &mut ExecutionContext, player: PlayerId,
    options: Vec<EffectDrivenCastOption>,
) -> Option<EffectDrivenCastOption> {
    match options.len() {
        0 => None,
        1 => options.into_iter().next(),
        _ => crate::decisions::ask_choose_one(game, ctx.decision_maker, player, ctx.source,
            &options.into_iter().map(|option| (option.label.clone(), option)).collect::<Vec<_>>()),
    }
}

/// Structural view of the shared library/casting operations. Their native
/// owner freezes operands, handles keyword replacement and retains the exact
/// consultation receipts at its completion boundary.
pub(super) fn visit_library_cast_program(
    visitor: &mut dyn FnMut(&crate::effect::Effect), player: crate::target::PlayerFilter,
    mode: ironsmith_core::LibraryConsultMode, filter: crate::target::ObjectFilter,
    stop: ironsmith_core::ConsultTopOfLibraryStopRule, all: &str, matched: &str,
    put_declined_in_hand: bool, order: ironsmith_core::LibraryBottomOrder,
) {
    use crate::effect::Effect;
    visitor(&Effect::new(crate::effects::ConsultTopOfLibraryEffect::new(player.clone(), mode,
        filter.clone(), stop, all, matched)));
    visitor(&Effect::new(super::OfferTaggedCast { tag: matched.into(), player: player.clone(),
        zone: if mode == ironsmith_core::LibraryConsultMode::Reveal { Zone::Library } else { Zone::Exile },
        spell_filter: filter, source_name: None }));
    if put_declined_in_hand {
        visitor(&Effect::new(crate::effects::MoveToZoneEffect::new(crate::target::ChooseSpec::tagged(matched), Zone::Hand, false)));
    }
    visitor(&Effect::put_tagged_remainder_on_library_bottom(all, Some(matched.into()), order, player));
}
