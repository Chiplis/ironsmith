//! Apply continuous effect implementation.

use crate::effects::TargetingCapability as _;
use crate::continuous::{ContinuousEffect, EffectSourceType, EffectTarget, Modification};
use crate::decision::SelectFirstDecisionMaker;
use crate::effect::{ChoiceCount, EffectOutcome, Until, Value};
use crate::effects::helpers::{
    resolve_objects_for_effect, resolve_objects_from_spec, resolve_player_filter, resolve_value,
    validate_target,
};
use crate::effects::{CostExecutableEffect, CostValidationError, EffectExecutor};
use crate::effects::{ExecutionContext, ExecutionError, ResolvedTarget};
use crate::filter::ObjectFilterExt as _;
use crate::game_state::GameState;
use crate::ids::{ObjectId, PlayerId};
use crate::target::{ChooseSpec, PlayerFilter, SourceReferenceSurface};
use crate::types::Supertype;
use crate::zone::Zone;

/// Runtime-resolved continuous modification templates.
#[derive(Debug, Clone, PartialEq)]
pub enum RuntimeModification {
    /// Change controller to the executing effect's controller.
    ChangeControllerToEffectController,
    /// Change controller to a resolved player filter.
    ChangeControllerToPlayer(crate::target::PlayerFilter),
    /// Resolve a copy source at execution, then apply a layer-1 copy effect.
    CopyOf {
        source: ChooseSpec,
        preserve_source_abilities: bool,
        name_override: Option<String>,
        name_override_surface: Option<SourceReferenceSurface>,
        add_supertypes: Vec<Supertype>,
        /// Original parsed exception text, retained only for faithful compiled-text rendering.
        copy_exception_surface: Option<String>,
    },
    /// Resolve power/toughness deltas at execution, then apply layer 7c modification.
    ModifyPowerToughness { power: Value, toughness: Value },
    /// Resolve power delta at execution, then apply layer 7c modification.
    ModifyPower { value: Value },
    /// Resolve toughness delta at execution, then apply layer 7c modification.
    ModifyToughness { value: Value },
    /// Remove all abilities from the affected objects.
    RemoveAllAbilities,
    /// Remove the activated ability currently resolving.
    RemoveThisAbility,
    /// Keep the source's colors as the effect begins: "except it doesn't copy
    /// that creature's color" (CR 707.9b). With a copy, this is a layer-1
    /// exception; on its own it resolves to a layer-5 color set.
    RetainSourceColors,
    ClearCopyManaCost,
    RetainSourceName,
    CopyAbilityAbsent(String),
    /// Set the Aura attachment restriction while this effect applies.
    SetAuraAttachmentFilter(crate::object::AuraAttachmentFilter),
    /// Abilities added as copiable exceptions, applied in layer 1 rather than ordinary grants.
    CopyOfWithAbilities {
        source: ChooseSpec,
        preserve_source_abilities: bool,
        name_override: Option<String>,
        name_override_surface: Option<SourceReferenceSurface>,
        add_supertypes: Vec<Supertype>,
        copy_exception_surface: Option<String>,
        abilities: Vec<crate::ability::Ability>,
    },
}

/// Effect that registers a continuous effect with the game state.
///
/// This is a low-level primitive used by other effects to compose
/// continuous effects without duplicating registration logic.
pub type ApplyContinuousEffect = ironsmith_core::ApplyContinuousEffect<
    EffectTarget,
    Modification,
    RuntimeModification,
    crate::ConditionExpr,
    EffectSourceType,
>;

fn next_turn_number_for_player(game: &GameState, player: PlayerId) -> u32 {
    game.next_turn_number_if_player_stayed(player)
}

fn resolve_target(
    effect: &ApplyContinuousEffect,
    game: &mut GameState,
    ctx: &mut ExecutionContext,
) -> Result<(EffectTarget, Option<Vec<ObjectId>>, bool), ExecutionError> {
    let Some(spec) = &effect.target_spec else {
        return Ok((effect.target.clone(), None, false));
    };

    let mut objects = if spec.is_target() {
        match resolve_objects_for_effect(game, ctx, spec) {
            Ok(objects) => objects,
            Err(ExecutionError::InvalidTarget) => {
                return Ok((EffectTarget::AllPermanents, Some(Vec::new()), true));
            }
            Err(error) => return Err(error),
        }
    } else {
        resolve_non_target_continuous_objects(game, ctx, spec)?
    };
    // A plural reference to a triggering spell after a copy instruction
    // includes the spell copies created in this resolution.
    if effect.set_quantifier_surface == Some(ironsmith_core::SetQuantifierSurface::Those)
        && matches!(spec.base(), ChooseSpec::Tagged(tag) if tag.as_str() == "triggering")
        && let Some(copies) = ctx.get_tagged_all("__copied_stack_object__")
    {
        for copy in copies {
            if game.object(copy.object_id).is_some_and(|object| object.zone == crate::zone::Zone::Stack)
                && !objects.contains(&copy.object_id)
            {
                objects.push(copy.object_id);
            }
        }
    }
    if spec.is_target() {
        objects.retain(|id| validate_target(game, &ResolvedTarget::Object(*id), spec, ctx));
    }
    if objects.is_empty() {
        if spec.is_target() {
            return Ok((EffectTarget::AllPermanents, Some(Vec::new()), true));
        }
        // CR 608.2b / 611.2c: a non-target group ("creatures your opponents
        // control ...") that matches nothing just affects nothing; it must not
        // abort the rest of the instruction sequence.
        if !matches!(spec.base(), ChooseSpec::All(_) | ChooseSpec::Object(_)) {
            return Err(ExecutionError::InvalidTarget);
        }
        return Ok((EffectTarget::AllPermanents, Some(Vec::new()), false));
    }

    if objects.len() == 1 {
        return Ok((EffectTarget::Specific(objects[0]), None, false));
    }

    Ok((EffectTarget::AllPermanents, Some(objects), false))
}

// Both the empty-selection check and target binding must resolve the
// permanent named by a countered ability, whose stack ID is gone.
fn tagged_continuous_objects(
    game: &GameState,
    ctx: &ExecutionContext,
    spec: &ChooseSpec,
) -> Result<Vec<ObjectId>, ExecutionError> {
    if let ChooseSpec::Tagged(tag) = spec.base()
        && let Some(sources) = ctx.get_tagged_all(&format!("__countered_source__{}", tag.as_str()))
    {
        return Ok(sources.iter()
            .map(|source| source.object_id)
            .filter(|id| game.battlefield.contains(id))
            .collect());
    }
    resolve_objects_from_spec(game, spec, ctx)
}

fn resolve_non_target_continuous_objects(
    game: &GameState,
    ctx: &ExecutionContext,
    spec: &ChooseSpec,
) -> Result<Vec<ObjectId>, ExecutionError> {
    if matches!(spec.base(), ChooseSpec::Tagged(_)) {
        return tagged_continuous_objects(game, ctx, spec);
    }
    if let ChooseSpec::Object(filter) = spec.base()
        && object_filter_uses_context_tag(filter)
    {
        return resolve_continuous_filter_objects(game, ctx, filter);
    }

    if let Ok(objects) = resolve_objects_from_spec(game, spec, ctx)
        && !objects.is_empty()
    {
        return Ok(objects);
    }

    if let ChooseSpec::Object(filter) = spec.base() {
        return resolve_continuous_filter_objects(game, ctx, filter);
    }

    Err(ExecutionError::InvalidTarget)
}

fn object_filter_uses_context_tag(filter: &crate::target::ObjectFilter) -> bool {
    !filter.tagged_constraints.is_empty()
        || filter
            .targets_object
            .as_deref()
            .is_some_and(object_filter_uses_context_tag)
        || filter
            .targets_only_object
            .as_deref()
            .is_some_and(object_filter_uses_context_tag)
        || filter
            .attached_to_object
            .as_deref()
            .is_some_and(object_filter_uses_context_tag)
        || filter
            .with_attached_object
            .as_deref()
            .is_some_and(object_filter_uses_context_tag)
        || filter
            .without_attached_object
            .as_deref()
            .is_some_and(object_filter_uses_context_tag)
        || filter
            .blocked_or_was_blocked_by_this_turn
            .as_deref()
            .is_some_and(object_filter_uses_context_tag)
        || filter
            .no_shared_creature_types_with
            .iter()
            .any(object_filter_uses_context_tag)
        || filter.any_of.iter().any(object_filter_uses_context_tag)
}

fn resolve_continuous_filter_objects(
    game: &GameState,
    ctx: &ExecutionContext,
    filter: &crate::target::ObjectFilter,
) -> Result<Vec<ObjectId>, ExecutionError> {
    let filter_ctx = ctx.filter_context(game);
    let objects: Vec<ObjectId> = game
        .battlefield
        .iter()
        .filter_map(|&id| game.object(id))
        .filter(|obj| obj.zone == Zone::Battlefield)
        .filter(|obj| filter.matches(obj, &filter_ctx, game))
        .map(|obj| obj.id)
        .collect();
    Ok(objects)
}

fn lock_targets_for_filter(
    filter: &crate::target::ObjectFilter,
    game: &GameState,
    ctx: &ExecutionContext,
) -> Vec<ObjectId> {
    let filter_ctx = ctx.filter_context(game);
    // "Each legendary card in your graveyard gains ..." (Kethis) locks the
    // cards in the filter's own zone; an unzoned filter means permanents.
    match filter.zone {
        Some(zone) if zone != Zone::Battlefield => game
            .objects_in_deterministic_order()
            .into_iter()
            .filter(|obj| obj.zone == zone)
            .filter(|obj| filter.matches(obj, &filter_ctx, game))
            .map(|obj| obj.id)
            .collect(),
        _ => game
            .battlefield
            .iter()
            .filter_map(|&id| game.object(id))
            .filter(|obj| obj.zone == Zone::Battlefield)
            .filter(|obj| filter.matches(obj, &filter_ctx, game))
            .map(|obj| obj.id)
            .collect(),
    }
}

/// The land types the sacrificed cost land had as it was sacrificed
/// (last-known information, CR 608.2h).
pub(crate) fn sacrificed_cost_land_types(ctx: &ExecutionContext) -> Vec<crate::types::Subtype> {
    use ironsmith_core::tag::SacrificeCostTag;
    let sacrificed = [
        SacrificeCostTag::OriginalResult(0).key(),
        SacrificeCostTag::Selected(0).key(),
        crate::tag::TagKey::from("sacrificed_0"),
    ]
    .into_iter()
    .find_map(|tag| {
        ctx.get_tagged_all(&tag)
            .filter(|snapshots| !snapshots.is_empty())
            .cloned()
    })
    .unwrap_or_default();
    let mut land_types = Vec::new();
    for snapshot in &sacrificed {
        for subtype in &snapshot.subtypes {
            if subtype.is_land_subtype()
                && !land_types.contains(subtype)
            {
                land_types.push(*subtype);
            }
        }
    }
    land_types
}

/// A resolving "gains [keyword] if ... has [keyword]" instruction takes
/// the qualifying variants from the donors present at resolution (CR 608.2h).
/// The compiler represents this with a recipient-independent variant selector
/// that permits the source itself to supply a keyword.
fn freeze_borrowed_keyword_grants(
    mods: Vec<Modification>,
    game: &GameState,
    ctx: &ExecutionContext,
) -> Vec<Modification> {
    use ironsmith_core::StaticAbilityPayload;
    let mut result = Vec::with_capacity(mods.len());
    for modification in mods {
        let Modification::AddAbility(ability) = &modification else {
            result.push(modification);
            continue;
        };
        // The choice belongs to the granting source. An unrelated recipient
        // need not have made any choice, and the source can later leave.
        if matches!(ability.protection_from(), Some(crate::ability::ProtectionFrom::ChosenPlayer)) {
            if let Some(chosen) = game.chosen_player(ctx.source) {
                let bound = crate::filter::ObjectFilter::default()
                    .controlled_by(PlayerFilter::Specific(chosen));
                result.push(Modification::AddAbility(crate::static_abilities::StaticAbility::protection(
                    crate::ability::ProtectionFrom::Permanents(bound),
                )));
            }
            continue;
        }
        // "Protection from each of your opponents" fixes the players as
        // this grant resolves. "Protection from creatures your opponents
        // control" instead describes a live quality of a source.
        if let Some(crate::ability::ProtectionFrom::Permanents(filter)) = ability.protection_from()
            && filter == &crate::filter::ObjectFilter::default().opponent_controls()
        {
            for opponent in game.players.iter().filter(|p| p.is_in_game()
                && game.are_opponents(ctx.controller, p.id)
                && game.player_is_within_range(ctx.controller, p.id))
            {
                let bound = crate::filter::ObjectFilter::default()
                    .controlled_by(PlayerFilter::Specific(opponent.id));
                result.push(Modification::AddAbility(crate::static_abilities::StaticAbility::protection(
                    crate::ability::ProtectionFrom::Permanents(bound),
                )));
            }
            continue;
        }
        let Some(StaticAbilityPayload::CopyStaticAbilityVariants(copy)) =
            ability.compiled_model().map(|model| &model.payload)
        else {
            result.push(modification);
            continue;
        };
        if copy.exclude_source_id || copy.copy_all || copy.recipient.is_some() {
            result.push(modification);
            continue;
        }
        let filter_ctx = ctx.filter_context(game);
        let mut variants = Vec::new();
        let mut donors: Vec<_> = game
            .objects_map()
            .values()
            .filter(|donor| copy.filter.zone.is_none_or(|zone| zone == donor.zone))
            .collect();
        donors.sort_unstable_by_key(|donor| donor.id);
        for donor in donors {
            if game.is_phased_out(donor.id)
                || !game.object_is_within_range(ctx.controller, donor.id, Some(ctx.source))
                || !copy.filter.matches(donor, &filter_ctx, game)
            {
                continue;
            }
            let Some(chars) = game.current_characteristics(donor.id) else {
                continue;
            };
            for keyword in &chars.static_abilities {
                keyword.visit_borrowed_variants(game, donor.id, |variant| {
                    crate::continuous::select_distinct_static_variant(
                        variant,
                        &copy.selectors,
                        &mut variants,
                    );
                });
            }
        }
        result.extend(variants.into_iter().map(Modification::AddAbility));
    }
    result
}

/// "Target creature gains all creature types until end of turn" (Amoeboid
/// Changeling, Mirror Entity) lowers to a granted changeling. Changeling means
/// "this object is every creature type" (CR 702.73a): a type-changing effect
/// (layer 4, CR 613.1d), which a layer-6 ability grant alone never reaches.
/// The same effect group also adds every creature type in layer 4.
fn expand_granted_changeling_creature_types(mut mods: Vec<Modification>) -> Vec<Modification> {
    let grants_changeling = mods.iter().any(|modification| matches!(modification,
        Modification::AddAbility(ability)
            if ability.id() == crate::static_abilities::StaticAbilityId::Changeling));
    let adds_creature_types = mods.iter().any(|modification| matches!(modification,
        Modification::AddAllSubtypesOfFamily(crate::types::SubtypeFamily::Creature)));
    if grants_changeling && !adds_creature_types {
        mods.push(Modification::AddAllSubtypesOfFamily(crate::types::SubtypeFamily::Creature));
    }
    mods
}

/// "landwalk of each of the land types of the sacrificed land" (Excavator):
/// one landwalk grant per land type of the sacrificed cost land (CR 702.14a).
fn expand_sacrificed_land_type_landwalk_modifications(
    mods: Vec<Modification>,
    ctx: &ExecutionContext,
) -> Vec<Modification> {
    let mut expanded = Vec::with_capacity(mods.len());
    for modification in mods {
        match &modification {
            Modification::AddAbility(ability)
                if ability.landwalk_kind()
                    == Some(crate::static_abilities::LandwalkKind::SacrificedLandTypes) =>
            {
                expanded.extend(sacrificed_cost_land_types(ctx).into_iter().map(|subtype| {
                    Modification::AddAbility(crate::static_abilities::StaticAbility::landwalk(
                        subtype,
                    ))
                }));
            }
            _ => expanded.push(modification),
        }
    }
    expanded
}

fn resolve_set_pt_modification(
    effect: &ApplyContinuousEffect,
    game: &GameState,
    ctx: &mut ExecutionContext,
    modification: &Modification,
) -> Result<Modification, ExecutionError> {
    if let Modification::AddAbility(ability) = modification
        && let Some(materialized) = ability.materialize_resolution_values(game, ctx)?
    {
        return Ok(Modification::AddAbility(materialized));
    }

    // The generic grant carries the same static ability one level in, so it
    // has to materialize its resolution values too.
    if let Modification::AddAbilityGeneric(granted) = modification
        && let crate::ability::AbilityKind::Static(ability) = &granted.kind
        && let Some(materialized) = ability.materialize_resolution_values(game, ctx)?
    {
        let mut granted = granted.clone();
        granted.kind = crate::ability::AbilityKind::Static(materialized);
        return Ok(Modification::AddAbilityGeneric(granted));
    }

    if !effect.resolve_set_pt_values_at_resolution {
        return Ok(modification.clone());
    }

    match modification {
        Modification::SetPower { value, sublayer } => Ok(Modification::SetPower {
            value: Value::Fixed(resolve_value(game, value, ctx)?),
            sublayer: *sublayer,
        }),
        Modification::SetToughness { value, sublayer } => Ok(Modification::SetToughness {
            value: Value::Fixed(resolve_value(game, value, ctx)?),
            sublayer: *sublayer,
        }),
        Modification::SetPowerToughness {
            power,
            toughness,
            sublayer,
        } => Ok(Modification::SetPowerToughness {
            power: Value::Fixed(resolve_value(game, power, ctx)?),
            toughness: Value::Fixed(resolve_value(game, toughness, ctx)?),
            sublayer: *sublayer,
        }),
        _ => Ok(modification.clone()),
    }
}

fn is_copy_characteristic_exception(modification: &Modification) -> bool {
    matches!(modification, Modification::AddCardTypes(_) | Modification::SetCardTypes(_)
        | Modification::RemoveCardTypes(_) | Modification::AddSubtypes(_)
        | Modification::SetSubtypes(_) | Modification::RemoveSubtypes(_)
        | Modification::RemoveAllSubtypesOfFamily(_) | Modification::RemoveAllCreatureTypes
        | Modification::AddSupertypes(_) | Modification::RemoveSupertypes(_)
        | Modification::SetColors(_) | Modification::AddColors(_) | Modification::MakeColorless)
}

/// Characteristics specified as exceptions to a copy are part of its layer-1
/// values, including when another object copies the result (CR 707.9b/d).
fn apply_copy_characteristic_exceptions(values: &mut crate::snapshot::CopiableValues, modifications: &[Modification],game:&GameState) {
    crate::static_abilities::exclude_cdas_from_copy(&mut values.abilities, &mut values.ability_labels,
        false,
        modifications.iter().any(|m| matches!(m, Modification::SetColors(_) | Modification::MakeColorless)),
        modifications.iter().any(|m| matches!(m, Modification::SetCardTypes(_) | Modification::SetSubtypes(_)
            | Modification::RemoveAllSubtypesOfFamily(crate::types::SubtypeFamily::Creature) | Modification::RemoveAllCreatureTypes)));
    for ty in &mut values.subtypes {*ty=game.admitted_subtype(*ty);}
    for modification in modifications {
        match modification {
            Modification::SetColors(colors) => values.colors = *colors,
            Modification::AddColors(colors) => values.colors = values.colors.union(*colors),
            Modification::MakeColorless => values.colors = crate::color::ColorSet::COLORLESS,
            Modification::AddCardTypes(types) => { for ty in types { if !values.card_types.contains(ty) { values.card_types.push(*ty); } } },
            Modification::SetCardTypes(types) | Modification::RemoveCardTypes(types) => {
                let mut card_types = values.card_types.clone().into();
                let mut subtypes = values.subtypes.clone().into();
                if matches!(modification, Modification::SetCardTypes(_)) {
                    crate::continuous::replace_card_types_and_prune_subtypes_in_game(&mut card_types, &mut subtypes, types, game);
                } else {
                    crate::continuous::remove_card_types_and_prune_subtypes_in_game(&mut card_types, &mut subtypes, types, game);
                }
                values.card_types = card_types.to_vec(); values.subtypes = subtypes.to_vec();
            },
            Modification::AddSubtypes(types) => { let mut subtypes=std::mem::take(&mut values.subtypes).into();for ty in types {crate::continuous::merge_characteristic_subtype(&mut subtypes,game.admitted_subtype(*ty));}values.subtypes=subtypes.to_vec(); },
            Modification::SetSubtypes(types) => {
                let mut subtypes = values.subtypes.clone().into();
                crate::continuous::replace_subtypes_for_set_in_game(&mut subtypes, types, game);
                values.subtypes = subtypes.to_vec();
            },
            Modification::RemoveSubtypes(types) => values.subtypes.retain(|ty| !types.contains(ty)),
            Modification::RemoveAllSubtypesOfFamily(family) => values.subtypes.retain(|ty| !ty.belongs_to_family(*family)),
            Modification::RemoveAllCreatureTypes => values.subtypes.retain(|ty| !ty.is_creature_type()),
            Modification::AddSupertypes(types) => { for ty in types { if !values.supertypes.contains(ty) { values.supertypes.push(*ty); } } },
            Modification::RemoveSupertypes(types) => values.supertypes.retain(|ty| !types.contains(ty)),
            _ => unreachable!("only characteristic copy exceptions are collected"),
        }
    }
    values.subtypes.retain(|subtype| crate::continuous::card_types_support_subtype(&values.card_types, *subtype));

}

fn resolve_runtime_modification(
    recipient: Option<&ChooseSpec>,
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    modification: &RuntimeModification,
    copy_pt_exception: Option<(i32, i32)>,
    copy_color_exception: Option<crate::color::ColorSet>,
    copy_characteristic_exceptions: &[Modification],
    clear_copy_mana_cost: bool,
    copy_ability_absent_marker: Option<&str>,
) -> Result<Modification, ExecutionError> {
    match modification {
        RuntimeModification::ChangeControllerToEffectController => {
            Ok(Modification::ChangeController(ctx.controller))
        }
        RuntimeModification::ChangeControllerToPlayer(player) => Ok(
            Modification::ChangeController(resolve_player_filter(game, player, ctx)?),
        ),
        RuntimeModification::CopyOf {
            source,
            preserve_source_abilities,
            name_override,
            name_override_surface,
            add_supertypes,
            copy_exception_surface: _,
        }
        | RuntimeModification::CopyOfWithAbilities {
            source,
            preserve_source_abilities,
            name_override,
            name_override_surface,
            add_supertypes,
            ..
        } => {
            // Copy exceptions naming the source may have been normalized
            // during parsing. Preserve its printed English spelling.
            let printed_name = game.object(ctx.source).map(|o| o.identity_name().to_string());
            let canonical_override = name_override.as_ref().map(|name| {
                printed_name.as_ref()
                    .filter(|printed| printed.eq_ignore_ascii_case(name))
                    .unwrap_or(name).clone()
            });
            let name_override = &canonical_override;
            let sacrificed_snapshot = source
                .sacrificed_object_kind()
                .and_then(|_| match source.base() {
                    ChooseSpec::Tagged(tag) => ctx.get_tagged(tag.as_str()).cloned(),
                    _ => None,
                })
                .or_else(|| {
                    // "Exile another target nontoken creature. If you do,
                    // this creature becomes a copy of that creature"
                    // (Identity Thief): "that creature" is the permanent this
                    // resolution exiled, so the copy uses its last known
                    // copiable values on the battlefield, including "as ...
                    // enters" power/toughness choices (CR 707.2, 608.2h),
                    // not the card's printed values in exile.
                    let ChooseSpec::Tagged(tag) = source.base() else {
                        return None;
                    };
                    if ironsmith_core::tag::pre_move_history_base_tag(tag).is_some() {
                        return None;
                    }
                    let current = ctx.get_tagged(tag.as_str())?;
                    if current.zone == crate::zone::Zone::Battlefield {
                        return None;
                    }
                    ctx.get_tagged_all(ironsmith_core::tag::pre_move_history_tag(tag))?
                        .iter()
                        .find(|before| {
                            before.zone == crate::zone::Zone::Battlefield
                                && (before.stable_id == current.stable_id
                                    || game.current_object_id_after_zone_change(before.object_id)
                                        == Some(current.object_id))
                        })
                        .cloned()
                })
                .or_else(|| {
                    // "The exiled creature" in an exile-cost reference
                    // denotes the permanent as it left, unlike "the exiled
                    // card". Bind the departure to this exact exile event.
                    let ChooseSpec::Object(filter) = source.base() else { return None };
                    let [constraint] = filter.tagged_constraints.as_slice() else { return None };
                    if source.is_target()
                        || constraint.relation != crate::filter::TaggedOpbjectRelation::IsTaggedObject
                        || !filter.additional_cost_object_surface().is_some_and(|surface|
                            surface.action == ironsmith_core::AdditionalCostObjectAction::Exiled)
                    {
                        return None;
                    }
                    let [paid] = ctx.get_tagged_all(constraint.tag.as_str())?.as_slice() else {
                        return None;
                    };
                    let history = &game.turn_store.turn_history;
                    history.event_records.iter().chain(history.staged_event_records.iter()).rev()
                        .filter_map(|record| record.event.downcast::<crate::events::ZoneChangeEvent>())
                        .filter(|change| change.from == crate::zone::Zone::Battlefield
                            && change.to == crate::zone::Zone::Exile)
                        .flat_map(|change| change.snapshots().iter().filter(move |before| {
                            before.stable_id == paid.stable_id &&
                                (before.object_id == paid.object_id
                                    || change.destination_objects().contains(&paid.object_id))
                        }))
                        .next().cloned()
                })
                .or_else(|| {
                    // A non-targeted reference to a specific departed
                    // permanent (for example a death-trigger subject)
                    // copies its last known copiable characteristics.
                    if source.is_target() {
                        return None;
                    }
                    let ChooseSpec::Object(filter) = source.base() else {
                        return None;
                    };
                    let [constraint] = filter.tagged_constraints.as_slice() else {
                        return None;
                    };
                    if constraint.relation != crate::filter::TaggedOpbjectRelation::IsTaggedObject {
                        return None;
                    }
                    let [snapshot] = ctx.get_tagged_all(constraint.tag.as_str())?.as_slice() else {
                        return None;
                    };
                    if game
                        .object(snapshot.object_id)
                        .is_some_and(|object| object.zone == snapshot.zone)
                    {
                        return None;
                    }
                    let departure =
                        crate::effects::helpers::latest_zone_change_snapshot_for_object(
                            game,
                            snapshot.object_id,
                        )
                        .filter(|departure| departure.zone == snapshot.zone)
                        .unwrap_or_else(|| snapshot.clone());
                    filter
                        .matches_snapshot(&departure, &ctx.filter_context(game), game)
                        .then_some(departure)
                })
                .or_else(|| {
                    // A non-targeted named incarnation can be copied from
                    // its departure copiable values in any zone. In particular,
                    // a paid exile tag points at the exiled incarnation; if it
                    // leaves exile before resolution, a later return is not it.
                    if source.is_target() {
                        return None;
                    }
                    let ChooseSpec::Tagged(tag) = source.base() else {
                        return None;
                    };
                    let snapshot = ctx.get_tagged(tag.as_str())?;
                    if game
                        .object(snapshot.object_id)
                        .is_some_and(|object| object.zone == snapshot.zone)
                    {
                        return None;
                    }
                    Some(
                        crate::effects::helpers::latest_zone_change_snapshot_for_object(
                            game,
                            snapshot.object_id,
                        )
                        .filter(|departure| departure.zone == snapshot.zone)
                        .unwrap_or_else(|| snapshot.clone()),
                    )
                })
                .or_else(|| {
                    // "That creature becomes a copy of this creature" after
                    // this creature left the battlefield (Permeating Mass
                    // dying to the combat damage that triggered it) copies
                    // its last known copiable values (CR 707.2, 608.2h).
                    if !matches!(source.base(), ChooseSpec::Source) {
                        return None;
                    }
                    let snapshot = ctx.source_snapshot.as_ref()?;
                    if game
                        .object(ctx.source)
                        .is_some_and(|object| object.zone == snapshot.zone)
                    {
                        return None;
                    }
                    Some(snapshot.clone())
                });
            // A targeted donor is a separate announcement role. The
            // continuous effect itself is scoped to the recipient, so read
            // the donor from its own retained slot, including illegality.
            let donor = ctx.announced_target_assignments.iter()
                .find(|assignment| assignment.spec == *source && source.is_target()
                    && assignment.range.len() == 1)
                .and_then(|assignment| ctx.announced_target_slots.get(assignment.range.start));
            let source_id = if let Some(snapshot) = sacrificed_snapshot.as_ref() {
                snapshot.object_id
            } else if let Some(slot) = donor {
                match slot {
                    (ResolvedTarget::Object(id), true) => *id,
                    _ => return Err(ExecutionError::InvalidTarget),
                }
            } else {
                resolve_objects_for_effect(game, ctx, source)?
                    .into_iter()
                    .next()
                    .ok_or(ExecutionError::InvalidTarget)?
            };
            let mut copiable_values = if let Some(snapshot) = sacrificed_snapshot.as_ref() {
                snapshot.copiable_values.clone()
            } else {
                let effects = game.all_continuous_effects();
                crate::continuous::copiable_values_with_effects(
                    source_id,
                    game.objects_map(),
                    &effects,
                    &game.battlefield,
                    game.commander_objects(),
                    game,
                )
                .ok_or(ExecutionError::InvalidTarget)?
            };
            let apply_exceptions = |values: &mut crate::snapshot::CopiableValues| {
            if let Some(colors) = copy_color_exception {
                crate::static_abilities::exclude_cdas_from_copy(
                    &mut values.abilities,
                    &mut values.ability_labels,
                    false, true, false,
                );
                values.colors = colors;
            }
            // An animation in layer 4 cannot provide characteristics
            // absent from the copy in layer 1. Preserve printed Vehicle P/T.
            if let Some((power, toughness)) = copy_pt_exception
                && (values.power.is_some() || values.card_types.contains(&crate::types::CardType::Creature)
                    || copy_characteristic_exceptions.iter().any(|m| matches!(m,
                        Modification::AddCardTypes(types) | Modification::SetCardTypes(types)
                            if types.contains(&crate::types::CardType::Creature))))
            {
                crate::static_abilities::exclude_pt_cdas_from_copy(
                    &mut values.abilities,
                    &mut values.ability_labels,
                );
                values.power = Some(power);
                values.toughness = Some(toughness);
            }
            apply_copy_characteristic_exceptions(values, copy_characteristic_exceptions,game);
            if clear_copy_mana_cost { values.mana_cost = None; }
            if let RuntimeModification::CopyOfWithAbilities { abilities, .. } = modification
                && copy_ability_absent_marker.is_none_or(|marker| !crate::filter::copy_abilities_have_marker(&values.abilities, marker)) {
                let old_len = values.abilities.len();
                values
                    .ability_labels
                    .resize(old_len, String::new());
                for ability in abilities {
                    crate::static_abilities::add_copy_exception_ability(
                        &mut values.abilities,
                        &mut values.ability_labels,
                        &mut values.compiled_card_text,
                        ability.clone(),
                        None,
                    );
                }
            }
                if let Some(name) = name_override { values.name = name.clone(); }
                for supertype in add_supertypes { if !values.supertypes.contains(supertype) { values.supertypes.push(*supertype); } }
            };
            apply_exceptions(&mut copiable_values);
            if let Some(other) = copiable_values.other_copy_face.as_mut() { apply_exceptions(other); }
            let mut preserve_all = *preserve_source_abilities;
            if *preserve_source_abilities {
                // "This ability" refers to the resolving ability, not every
                // ability printed on the permanent. Freeze that one ability
                // in the copiable values so later copies retain the exception.
                let source_abilities = ctx
                    .source_snapshot
                    .as_ref()
                    .map(|snapshot| snapshot.abilities.as_ref().clone())
                    .or_else(|| game.current_abilities(ctx.source));
                let resolving = source_abilities.as_ref().and_then(|abilities| {
                    if let Some(identity) = ctx.trigger_identity {
                        abilities.iter().find(|ability| {
                            matches!(&ability.kind,
                            crate::ability::AbilityKind::Triggered(triggered)
                                if crate::triggers::compute_trigger_identity(triggered) == identity)
                        })
                    } else {
                        ctx.ability_index.and_then(|index| abilities.get(index))
                    }
                }).or_else(|| {
                    // A reflexive "When you do, this creature becomes a copy
                    // ..., except it has this ability" (Aurora Shifter) is
                    // part of the ability that created it (CR 603.12), so
                    // "this ability" is that enclosing printed ability: the
                    // one source ability whose program carries this exact
                    // copy instruction.
                    let abilities = source_abilities.as_ref()?;
                    fn owns(effect: &crate::Effect, modification: &RuntimeModification) -> bool {
                        if effect.downcast_ref::<ApplyContinuousEffect>()
                            .is_some_and(|apply| apply.runtime_modifications.contains(modification))
                        {
                            return true;
                        }
                        let mut found = false;
                        effect.visit_child_effects(&mut |child| found = found || owns(child, modification));
                        found
                    }
                    let mut owners = abilities.iter().filter(|ability| {
                        let mut found = false;
                        crate::ability::visit_owned_effects(ability, &mut |effect| {
                            found = found || owns(effect, modification);
                        });
                        found
                    });
                    let owner = owners.next()?;
                    owners.next().is_none().then_some(owner)
                });
                if let Some(ability) = resolving {
                    std::sync::Arc::make_mut(&mut copiable_values.abilities).push(ability.clone());
                    preserve_all = false;
                }
            }
            Ok(Modification::CopyOf {
retain_original_types: false, retain_original_name: false,
                target_id: source_id,
                copiable_values: Box::new(copiable_values),
                preserve_source_abilities: preserve_all,
                name_override: name_override.clone(),
                name_override_surface: name_override_surface.clone(),
                add_supertypes: add_supertypes.clone(),
            })
        }
        RuntimeModification::ModifyPowerToughness { power, toughness } => {
            // Resolve the same CR 107.1b modifier as the direct combat effect.
            // A negative calculated X does not turn a bonus into a penalty.
            let pt = super::ResolvedPowerToughness::resolve_modifier(recipient, game, ctx, power, toughness)?;
            Ok(Modification::ModifyPowerToughness {
                power: pt.power,
                toughness: pt.toughness,
            })
        }
        RuntimeModification::ModifyPower { value } => {
            Ok(Modification::ModifyPower(resolve_value(game, value, ctx)?))
        }
        RuntimeModification::ModifyToughness { value } => Ok(Modification::ModifyToughness(
            resolve_value(game, value, ctx)?,
        )),
        RuntimeModification::RemoveAllAbilities => Ok(Modification::RemoveAllAbilities),
        RuntimeModification::RemoveThisAbility => {
            let ability_index = ctx.ability_index.ok_or_else(|| {
                ExecutionError::Impossible(
                    "this ability removal requires a resolving activated ability".to_string(),
                )
            })?;
            let ability = game
                .current_ability(ctx.source, ability_index)
                .ok_or_else(|| {
                    ExecutionError::Impossible(
                        "resolving source no longer has the referenced ability".to_string(),
                    )
                })?;
            Ok(Modification::RemoveAbilityGeneric {
                ability,
                mode: ironsmith_core::AbilityLossMode::Lose,
            })
        }
        RuntimeModification::SetAuraAttachmentFilter(filter) => {
            Ok(Modification::SetAuraAttachmentFilter(filter.clone().into()))
        }
        RuntimeModification::CopyAbilityAbsent(_) => Err(ExecutionError::InternalError("conditional copy ability requires a copy instruction".into())),
        RuntimeModification::RetainSourceName => Err(ExecutionError::InternalError("name retention requires a copy instruction".into())),
        RuntimeModification::ClearCopyManaCost => Err(ExecutionError::InternalError("mana-cost copy exception requires a copy instruction".into())),
        RuntimeModification::RetainSourceColors => Ok(Modification::SetColors(
            game.current_colors(ctx.source).unwrap_or_default(),
        )),
    }
}

fn target_object_ids(
    target: &EffectTarget,
    source_type: &Option<EffectSourceType>,
) -> Vec<ObjectId> {
    if let Some(EffectSourceType::Resolution { locked_targets }) = source_type {
        return locked_targets.clone();
    }
    match target {
        EffectTarget::Specific(id) => vec![*id],
        _ => Vec::new(),
    }
}

fn control_change_target_object_ids(
    target: &EffectTarget,
    source_type: &Option<EffectSourceType>,
    game: &GameState,
    ctx: &ExecutionContext,
) -> Vec<ObjectId> {
    let explicit = target_object_ids(target, source_type);
    if !explicit.is_empty() {
        return explicit;
    }
    match target {
        EffectTarget::Filter(filter) => lock_targets_for_filter(filter, game, ctx),
        EffectTarget::AllPermanents => game
            .battlefield
            .iter()
            .copied()
            .filter(|id| game.object(*id).is_some())
            .collect(),
        EffectTarget::AllCreatures => game
            .battlefield
            .iter()
            .copied()
            .filter(|id| game.current_is_creature(*id))
            .collect(),
        _ => Vec::new(),
    }
}

// Permanent characteristic conversions can be explicit payments just like
// controller changes. The enclosing selection cost owns exact cardinality;
// this leaf changes only the selected, still-present objects.
pub(crate) fn is_static_characteristic_change_cost(effect: &ApplyContinuousEffect) -> bool {
    let allowed = |modification: &Modification| matches!(modification,
        Modification::SetName(_) | Modification::SetCardTypes(_)
        | Modification::AddCardTypes(_) | Modification::RemoveCardTypes(_)
        | Modification::AddSupertypes(_) | Modification::RemoveSupertypes(_)
        | Modification::AddSubtypes(_) | Modification::RemoveSubtypes(_)
        | Modification::RemoveAllSubtypesOfFamily(_)
        | Modification::AddAbility(_) | Modification::AddAbilityGeneric(_)
        | Modification::RemoveAllAbilities);
    effect.modification.as_ref().is_some_and(allowed)
        && effect.additional_modifications.iter().all(allowed)
        && effect.runtime_modifications.is_empty()
        && effect.condition.is_none()
        && effect.target_spec.as_ref().is_some_and(|target| !target.is_target())
}
fn explicitly_empty_cost_binding(effect: &ApplyContinuousEffect, ctx: &ExecutionContext) -> bool {
    matches!(effect.target_spec.as_ref().map(ChooseSpec::base), Some(ChooseSpec::Tagged(tag))
        if ctx.tagged_objects.get(tag).is_some_and(Vec::is_empty))
}

fn is_controller_change_cost(effect: &ApplyContinuousEffect) -> bool {
    let base_is_controller_change = effect.modification.as_ref().is_none_or(|modification| {
        matches!(
            modification,
            Modification::ChangeController(_) | Modification::ChangeControllerToEffectController
        )
    });
    let additional_are_controller_changes =
        effect.additional_modifications.iter().all(|modification| {
            matches!(
                modification,
                Modification::ChangeController(_)
                    | Modification::ChangeControllerToEffectController
            )
        });
    let runtime_are_controller_changes = effect.runtime_modifications.iter().all(|modification| {
        matches!(
            modification,
            RuntimeModification::ChangeControllerToEffectController
                | RuntimeModification::ChangeControllerToPlayer(_)
        )
    });
    let has_controller_change = effect.modification.as_ref().is_some_and(|modification| {
        matches!(
            modification,
            Modification::ChangeController(_) | Modification::ChangeControllerToEffectController
        )
    }) || effect.additional_modifications.iter().any(|modification| {
        matches!(
            modification,
            Modification::ChangeController(_) | Modification::ChangeControllerToEffectController
        )
    }) || effect.runtime_modifications.iter().any(|modification| {
        matches!(
            modification,
            RuntimeModification::ChangeControllerToEffectController
                | RuntimeModification::ChangeControllerToPlayer(_)
        )
    });

    has_controller_change
        && base_is_controller_change
        && additional_are_controller_changes
        && runtime_are_controller_changes
}

fn materialize_runtime_condition(
    condition: &crate::ConditionExpr,
    game: &GameState,
    ctx: &ExecutionContext,
) -> Result<crate::ConditionExpr, ExecutionError> {
    match condition {
        crate::ConditionExpr::TaggedObjectMatches(tag,filter) if filter.match_current_state=>{
            let snapshots=ctx.get_tagged_all(tag.as_str()).cloned().unwrap_or_default();
            let mut predicates=snapshots.into_iter().map(|snapshot|{
                let mut current=filter.clone();current.match_current_state=false;
                current.specific=Some(snapshot.object_id);current.zone=filter.zone.or(Some(snapshot.zone));
                crate::ConditionExpr::ValueComparison{left:Value::Count(current),operator:ironsmith_core::ValueComparisonOperator::GreaterThan,right:Value::Fixed(0)}
            });
            let first=predicates.next().unwrap_or(crate::ConditionExpr::ValueComparison{left:Value::Fixed(0),operator:ironsmith_core::ValueComparisonOperator::GreaterThan,right:Value::Fixed(0)});
            Ok(predicates.fold(first,|left,right|crate::ConditionExpr::Or(Box::new(left),Box::new(right))))
        }
        crate::ConditionExpr::TaggedObjectIsTopOfLibrary { tag, player } => {
            let player_id = resolve_player_filter(game, player, ctx)?;
            let Some(snapshot) = ctx
                .get_tagged_all(tag.as_str())
                .and_then(|items| items.first())
            else {
                return Ok(crate::ConditionExpr::Custom(
                    "unresolved tagged top-library condition".into(),
                ));
            };
            Ok(crate::ConditionExpr::StableObjectIsTopOfLibrary {
                stable_id: snapshot.stable_id,
                player: player_id,
                library_top_revision: game.library_top_revision(player_id),
            })
        }
        crate::ConditionExpr::Not(inner) => Ok(crate::ConditionExpr::Not(Box::new(
            materialize_runtime_condition(inner, game, ctx)?,
        ))),
        crate::ConditionExpr::And(left, right) => Ok(crate::ConditionExpr::And(
            Box::new(materialize_runtime_condition(left, game, ctx)?),
            Box::new(materialize_runtime_condition(right, game, ctx)?),
        )),
        crate::ConditionExpr::Or(left, right) => Ok(crate::ConditionExpr::Or(
            Box::new(materialize_runtime_condition(left, game, ctx)?),
            Box::new(materialize_runtime_condition(right, game, ctx)?),
        )),
        _ => Ok(condition.clone()),
    }
}

fn materialize_duration_object(
    reference: &ironsmith_core::ContinuousDurationObject,
    target: &EffectTarget,
    source_type: &Option<EffectSourceType>,
    game: &GameState,
    ctx: &ExecutionContext,
) -> Option<ironsmith_core::ContinuousDurationObject> {
    use ironsmith_core::ContinuousDurationObject as ObjectRef;

    let id = match reference {
        ObjectRef::Source => ctx.source,
        ObjectRef::SourceInZone(zone) => {
            if let Some(source)=game.object(ctx.source).filter(|source|source.zone==*zone) {
                source.id
            } else {
                let origin=ctx.source_snapshot.as_ref()?;
                let arrivals=ctx.get_tagged_all(crate::tag::SOURCE_EXILED_SELF_TAG)?;
                let [arrival]=arrivals.as_slice() else {return None;};
                if arrival.stable_id!=origin.stable_id || arrival.zone!=*zone {return None;}
                let live=game.object(arrival.object_id)?;
                if live.stable_id!=origin.stable_id || live.zone!=*zone {return None;}
                live.id
            }
        },
        ObjectRef::AffectedObject => {
            let affected = target_object_ids(target, source_type);
            if affected.len() != 1 {
                return None;
            }
            affected[0]
        }
        ObjectRef::Tagged(tag) => {
            ctx.get_tagged_all(tag.as_str())
                .and_then(|snapshots| snapshots.first())?
                .object_id
        }
        ObjectRef::Specific(id) => *id,
    };
    Some(ObjectRef::Specific(id))
}

fn materialize_duration_player(
    reference: &ironsmith_core::ContinuousDurationPlayer,
    target: &EffectTarget,
    source_type: &Option<EffectSourceType>,
    game: &GameState,
    ctx: &ExecutionContext,
) -> Option<ironsmith_core::ContinuousDurationPlayer> {
    use ironsmith_core::ContinuousDurationPlayer as PlayerRef;

    let id = match reference {
        PlayerRef::EffectController => ctx.controller,
        PlayerRef::ControllerOf(object) => {
            let object = materialize_duration_object(object, target, source_type, game, ctx)?;
            let ironsmith_core::ContinuousDurationObject::Specific(object) = object else {
                return None;
            };
            game.current_controller(object)?
        }
        PlayerRef::Tagged(tag) => *ctx.get_tagged_players(tag.as_str())?.first()?,
        PlayerRef::Specific(id) => *id,
    };
    Some(PlayerRef::Specific(id))
}

/// CR 611.2b. A source that untapped or changed controllers in response
/// already broke the corresponding duration even if its state was restored.
fn interrupted_source_duration(
    predicate: &ironsmith_core::ContinuousDurationPredicate,
    source: crate::ids::ObjectId,
    event: &crate::triggers::TriggerEvent,
) -> bool {
    use ironsmith_core::{ContinuousDurationPredicate as Predicate, ContinuousDurationObject as Object};
    match predicate {
        Predicate::All(parts) => parts.iter().any(|p| interrupted_source_duration(p, source, event)),
        Predicate::ObjectTapped(Object::Source) => event
            .downcast::<crate::events::PermanentUntappedEvent>()
            .is_some_and(|e| e.permanent == source),
        Predicate::ObjectControlledBy {
            object: Object::Source,
            player: ironsmith_core::ContinuousDurationPlayer::EffectController,
        } => event
            .downcast::<crate::events::ControlChangedEvent>()
            .is_some_and(|e| e.permanent == source),
        _ => false,
    }
}

pub(crate) fn materialize_duration_predicate(
    predicate: &ironsmith_core::ContinuousDurationPredicate,
    target: &EffectTarget,
    source_type: &Option<EffectSourceType>,
    game: &GameState,
    ctx: &ExecutionContext,
) -> Option<ironsmith_core::ContinuousDurationPredicate> {
    use ironsmith_core::ContinuousDurationPredicate as Predicate;

    Some(match predicate {
        Predicate::All(predicates) => Predicate::All(
            predicates
                .iter()
                .map(|predicate| {
                    materialize_duration_predicate(predicate, target, source_type, game, ctx)
                })
                .collect::<Option<Vec<_>>>()?,
        ),
        Predicate::ObjectOnBattlefield(object) => Predicate::ObjectOnBattlefield(
            materialize_duration_object(object, target, source_type, game, ctx)?,
        ),
        Predicate::ObjectInZone { object, zone } => Predicate::ObjectInZone {
            object: materialize_duration_object(object, target, source_type, game, ctx)?,
            zone: *zone,
        },
        Predicate::ObjectTapped(object) => Predicate::ObjectTapped(materialize_duration_object(
            object,
            target,
            source_type,
            game,
            ctx,
        )?),
        // "for as long as you control both of them" (CR 611.2b): a tagged
        // set holds the effect only while every tagged object stays under
        // that player's control, so expand it to one predicate per object.
        Predicate::ObjectControlledBy {
            object: ironsmith_core::ContinuousDurationObject::Tagged(tag),
            player,
        } => {
            let player = materialize_duration_player(player, target, source_type, game, ctx)?;
            let mut each = ctx
                .get_tagged_all(tag.as_str())?
                .iter()
                .map(|snapshot| Predicate::ObjectControlledBy {
                    object: ironsmith_core::ContinuousDurationObject::Specific(snapshot.object_id),
                    player: player.clone(),
                })
                .collect::<Vec<_>>();
            match each.len() {
                0 => return None,
                1 => each.pop()?,
                _ => Predicate::All(each),
            }
        }
        Predicate::ObjectControlledBy { object, player } => Predicate::ObjectControlledBy {
            object: materialize_duration_object(object, target, source_type, game, ctx)?,
            player: materialize_duration_player(player, target, source_type, game, ctx)?,
        },
        Predicate::ObjectHasCounter {
            object,
            counter_type,
            minimum,
        } => Predicate::ObjectHasCounter {
            object: materialize_duration_object(object, target, source_type, game, ctx)?,
            counter_type: *counter_type,
            minimum: *minimum,
        },
        Predicate::ObjectAttachedTo {
            attachment,
            attached_to,
        } => Predicate::ObjectAttachedTo {
            attachment: materialize_duration_object(attachment, target, source_type, game, ctx)?,
            attached_to: materialize_duration_object(attached_to, target, source_type, game, ctx)?,
        },
        Predicate::ObjectIsEnchanted(object) => Predicate::ObjectIsEnchanted(
            materialize_duration_object(object, target, source_type, game, ctx)?,
        ),
        Predicate::ObjectFaceUp(object) => Predicate::ObjectFaceUp(
            materialize_duration_object(object, target, source_type, game, ctx)?,
        ),
        Predicate::PlayerIsMonarch(player) => Predicate::PlayerIsMonarch(
            materialize_duration_player(player, target, source_type, game, ctx)?,
        ),
        Predicate::ObjectPowerAtMostObject { lesser, greater } => {
            Predicate::ObjectPowerAtMostObject {
                lesser: materialize_duration_object(lesser, target, source_type, game, ctx)?,
                greater: materialize_duration_object(greater, target, source_type, game, ctx)?,
            }
        }
    })
}

/// True when evaluating `value` needs this resolution's execution context
/// (an earlier instruction's result, the announced X, a tagged count) and it
/// does not read the entering object itself.
fn entry_count_needs_resolution_context(value: &Value) -> bool {
    fn reads_entering_object(value: &Value) -> bool {
        match value {
            Value::SurfaceHinted { value, .. }
            | Value::Scaled(value, _)
            | Value::DividedRoundedDown(value, _)
            | Value::HalfRoundedDown(value) => reads_entering_object(value),
            Value::Add(left, right) | Value::Min(left, right) => {
                reads_entering_object(left) || reads_entering_object(right)
            }
            Value::SourcePower
            | Value::SourceToughness
            | Value::CountersOnSource(_)
            | Value::ManaSpentToCastThisSpell
            | Value::ColorsOfManaSpentToCastThisSpell => true,
            Value::PowerOf(spec)
            | Value::ToughnessOf(spec)
            | Value::ManaValueOf(spec)
            | Value::CommanderCastCountOf(spec)
            | Value::CountersOn(spec, _) => matches!(spec.base(), ChooseSpec::Source),
            _ => false,
        }
    }
    fn needs_context(value: &Value) -> bool {
        match value {
            Value::SurfaceHinted { value, .. }
            | Value::Scaled(value, _)
            | Value::DividedRoundedDown(value, _)
            | Value::HalfRoundedDown(value) => needs_context(value),
            Value::Add(left, right) | Value::Min(left, right) => {
                needs_context(left) || needs_context(right)
            }
            Value::PriorEffectMetric { .. }
            | Value::EffectMetric { .. }
            | Value::EffectMetricOffset { .. }
            | Value::EffectValue(_)
            | Value::EffectValueOffset(..)
            | Value::TaggedCount
            | Value::X
            | Value::XTimes(_) => true,
            _ => false,
        }
    }
    needs_context(value) && !reads_entering_object(value)
}

/// A granted upkeep trigger naming a player of the granting resolution ("...
/// and gains 'At the beginning of that player's upkeep, ...'", Takklemaggot)
/// can't read this resolution's tagged objects once it is on the permanent,
/// so the player is fixed as the grant resolves. Attachment-relative
/// references ("enchanted"/"equipped") stay dynamic: the trigger matcher
/// follows the source's current attachment.
/// A gained ability resolves in its host's context, so references to an
/// explicit parent object are sampled per acquisition. A host-wide map would
/// conflate two grants that happen to use the same lexical reference tag.
fn capture_granted_cast_object_references(
    modification: Modification,
    ctx: &ExecutionContext,
) -> Modification {
    let Modification::AddAbilityGeneric(mut ability) = modification else {return modification;};
    capture_ability_object_references(&mut ability, ctx);
    Modification::AddAbilityGeneric(ability)
}

/// CR 607.1: an ability created by another (a grant, or a created token's
/// ability) is linked to the objects its creator named. Sample those
/// references once, as the creating instruction resolves.
pub(crate) fn capture_ability_object_references(
    ability: &mut crate::ability::Ability,
    ctx: &ExecutionContext,
) {
    let program = match &mut ability.kind {
        crate::ability::AbilityKind::Triggered(triggered) => &mut triggered.effects,
        crate::ability::AbilityKind::Activated(activated) => &mut activated.effects,
        _ => return,
    };
    for tag in program.object_reference_imports.clone() {
        if program.captured_object_references.iter().any(|(key,_)|key==&tag) {continue;}
        let snapshots=ctx.get_tagged_all(tag.as_str()).or_else(|| {
            // An explicit singular "the exiled card" inside gained text
            // names the parent's own successful exile arrival, not the
            // recipient's unrelated source-wide links.
            (tag.as_str()==crate::tag::PRIOR_EXILED_CARD_TAG)
                .then(||ctx.get_tagged_all(crate::tag::SOURCE_EXILED_SELF_TAG)).flatten()
        });
        let ids=snapshots.into_iter().flatten().map(|snapshot|snapshot.object_id).collect::<Vec<_>>();
        // An unavailable explicit parent remains an empty exact capture;
        // it cannot fall through to an unrelated tag on the new host.
        program.captured_object_references.push((tag,ids));
    }
}

fn bind_granted_trigger_context(
    modification: Modification,
    game: &GameState,
    ctx: &ExecutionContext,
) -> Modification {
    let Modification::AddAbilityGeneric(mut ability) = modification else {
        return modification;
    };
    if let crate::ability::AbilityKind::Triggered(triggered) = &mut ability.kind {
        // An ability explicitly conditioned on its own zone functions
        // in that zone, including when another instruction grants it.
        if let Some(crate::effect::Condition::SourceIsInZone(zone)) = &triggered.intervening_if
            && ability.functional_zones.as_slice() == [crate::zone::Zone::Battlefield]
        {
            ability.functional_zones = vec![*zone];
        }
        // "The player who cast [this spell]" refers to its cast event,
        // even if control changed later. A copy put directly on the stack
        // has no caster, so the granted trigger matches no player.
        if let Some(damage) = triggered.trigger.downcast_ref::<crate::triggers::ThisDealsDamageTrigger>()
            && matches!(damage.damaged_player, Some(PlayerFilter::EffectController))
            && game.object(ctx.source).is_some_and(|o| o.zone == crate::zone::Zone::Stack)
        {
            let caster = game.turn_store.turn_history.event_records.iter()
                .filter_map(|record| record.event.downcast::<crate::events::spells::SpellCastEvent>())
                .find(|event| event.spell == ctx.source)
                .map(|event| event.caster);
            let mut bound = damage.clone();
            bound.damaged_player = Some(caster.map_or_else(|| PlayerFilter::Excluding {
                base: Box::new(PlayerFilter::Any),
                excluded: Box::new(PlayerFilter::Any),
            }, PlayerFilter::Specific));
            let mut trigger = crate::triggers::Trigger::new(bound);
            if let Some(intro) = triggered.trigger.intro_surface() {
                trigger = trigger.with_intro_surface(intro);
            }
            triggered.trigger = trigger;
        }
    }
    if let crate::ability::AbilityKind::Triggered(triggered) = &mut ability.kind
        && let Some(upkeep) = triggered
            .trigger
            .downcast_ref::<crate::triggers::BeginningOfUpkeepTrigger>()
        && let PlayerFilter::ControllerOf(crate::target::ObjectRef::Tagged(tag))
        | PlayerFilter::OwnerOf(crate::target::ObjectRef::Tagged(tag)) = &upkeep.player
        && !matches!(tag.as_str(), "enchanted" | "equipped")
        && ctx.get_tagged(tag.as_str()).is_some()
        && let Ok(player) = resolve_player_filter(game, &upkeep.player, ctx)
    {
        let intro = triggered.trigger.intro_surface();
        let mut bound =
            crate::triggers::Trigger::beginning_of_upkeep(PlayerFilter::Specific(player));
        if let Some(intro) = intro {
            bound = bound.with_intro_surface(intro);
        }
        triggered.trigger = bound;
    }
    Modification::AddAbilityGeneric(ability)
}

/// "If it doesn't have \"...,\" it gains that ability" (Musician): drop every
/// locked recipient whose current abilities already include each ability this
/// instruction grants, in the form the layer system would add it. When no
/// recipient remains the instruction resolves without registering anything,
/// so repeated resolutions never stack duplicate copies.
fn skip_objects_already_having_grants(
    mods: &[Modification],
    source_type: &mut Option<EffectSourceType>,
    game: &GameState,
    ctx: &ExecutionContext,
) -> Option<AcquiredContinuousAction> {
    let granted = mods
        .iter()
        .filter_map(|modification| {
            let bound = bind_granted_trigger_context(
                modification.clone().bind_granting_player_activation(ctx.controller),
                game,
                ctx,
            );
            match bound {
                Modification::AddAbilityGeneric(ability) => Some(
                    crate::continuous::bind_effect_controller_in_ability(&ability, ctx.controller),
                ),
                _ => None,
            }
        })
        .collect::<Vec<_>>();
    if granted.is_empty() {
        return None;
    }
    let Some(EffectSourceType::Resolution { locked_targets }) = source_type else {
        return None;
    };
    // Runtime effect equality is executor identity; an equal ability granted
    // by an independently compiled source (another copy of the card, or a
    // restored checkpoint) is the same ability by its structure (CR 113.2).
    locked_targets.retain(|id| match game.current_abilities(*id) {
        Some(current) => granted.iter().any(|ability| {
            !current.iter().any(|existing| {
                crate::ability_program_identity::abilities_match(existing, ability)
            })
        }),
        None => true,
    });
    locked_targets
        .is_empty()
        .then(|| AcquiredContinuousAction::Terminal(EffectOutcome::resolved()))
}

/// A granted "enters with counters" ability outlives this resolution: freeze
/// the parts of it that read this resolution's context. The amount is
/// computed now ("where X is the total mana value of cards revealed this
/// way"), and a filter naming a tagged object ("that creature enters with
/// ...") is pinned to that object's identity, which it keeps while it
/// becomes a permanent.
fn freeze_granted_entry_counter_context(
    modification: Modification,
    game: &GameState,
    ctx: &ExecutionContext,
) -> Modification {
    let freeze = |value: &mut Value| {
        if entry_count_needs_resolution_context(value)
            && let Ok(amount) = resolve_value(game, value, ctx)
        {
            *value = Value::Fixed(amount);
        }
    };
    let (ability, rewrap): (
        _,
        Box<dyn FnOnce(crate::static_abilities::StaticAbility) -> Modification>,
    ) = match modification {
        Modification::AddAbility(ability) => (ability, Box::new(Modification::AddAbility)),
        Modification::AddAbilityGeneric(granted) => {
            let crate::ability::AbilityKind::Static(ability) = granted.kind.clone() else {
                return Modification::AddAbilityGeneric(granted);
            };
            (
                ability,
                Box::new(move |materialized| {
                    let mut granted = granted.clone();
                    granted.kind = crate::ability::AbilityKind::Static(materialized);
                    Modification::AddAbilityGeneric(granted)
                }),
            )
        }
        other => return other,
    };
    let Some(mut model) = ability.compiled_model().cloned() else {
        return rewrap(ability);
    };
    match &mut model.payload {
        ironsmith_core::StaticAbilityPayload::EntersWithCountersValue { count, .. } => {
            freeze(count);
        }
        ironsmith_core::StaticAbilityPayload::EntersWithCountersAndSubtypesForFilter {
            filter,
            count,
            otherwise_count,
            ..
        } => {
            freeze(count);
            if let Some(otherwise_count) = otherwise_count {
                freeze(otherwise_count);
            }
            if filter.specific.is_none()
                && let [constraint] = filter.tagged_constraints.as_slice()
                && constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                && let Some([snapshot]) = ctx
                    .get_tagged_all(constraint.tag.as_str())
                    .map(Vec::as_slice)
            {
                filter.specific = Some(snapshot.object_id);
                filter.tagged_constraints.clear();
            }
        }
        _ => return rewrap(ability),
    }
    rewrap(crate::static_abilities::StaticAbility::from_model(model))
}

fn materialize_granted_entry_counter_source(
    modification: Modification,
    outer_source: ObjectId,
) -> Modification {
    fn is_outer_source_spec(spec: &ChooseSpec) -> bool {
        if !matches!(spec.base(), ChooseSpec::Source) {
            return false;
        }
        !matches!(
            spec.source_reference_surface(),
            Some(SourceReferenceSurface::ThisPermanentType(noun)) if noun == "it"
        )
    }

    fn materialize_value(value: &mut Value, outer_source: ObjectId) {
        match value {
            Value::SurfaceHinted { value, .. }
            | Value::Scaled(value, _)
            | Value::DividedRoundedDown(value, _)
            | Value::HalfRoundedDown(value) => materialize_value(value, outer_source),
            Value::Add(left, right) | Value::Min(left, right) => {
                materialize_value(left, outer_source);
                materialize_value(right, outer_source);
            }
            Value::SourcePower => {
                *value = Value::PowerOf(Box::new(ChooseSpec::SpecificObject(outer_source)));
            }
            Value::SourceToughness => {
                *value = Value::ToughnessOf(Box::new(ChooseSpec::SpecificObject(outer_source)));
            }
            Value::CountersOnSource(counter_type) => {
                *value = Value::CountersOn(
                    Box::new(ChooseSpec::SpecificObject(outer_source)),
                    Some(*counter_type),
                );
            }
            Value::PowerOf(spec)
            | Value::ToughnessOf(spec)
            | Value::ManaValueOf(spec)
            | Value::CommanderCastCountOf(spec)
            | Value::CountersOn(spec, _)
                if is_outer_source_spec(spec) =>
            {
                *spec = Box::new(ChooseSpec::SpecificObject(outer_source));
            }
            _ => {}
        }
    }

    // Unwrap either grant representation to the static ability it carries, and
    // remember how to put it back.
    let (ability, rewrap): (
        _,
        Box<dyn FnOnce(crate::static_abilities::StaticAbility) -> Modification>,
    ) = match modification {
        Modification::AddAbility(ability) => (ability, Box::new(Modification::AddAbility)),
        Modification::AddAbilityGeneric(granted) => {
            let crate::ability::AbilityKind::Static(ability) = granted.kind.clone() else {
                return Modification::AddAbilityGeneric(granted);
            };
            (
                ability,
                Box::new(move |materialized| {
                    let mut granted = granted.clone();
                    granted.kind = crate::ability::AbilityKind::Static(materialized);
                    Modification::AddAbilityGeneric(granted)
                }),
            )
        }
        other => return other,
    };
    let Some(mut model) = ability.compiled_model().cloned() else {
        return rewrap(ability);
    };
    let ironsmith_core::StaticAbilityPayload::EntersWithCountersAndSubtypesForFilter {
        count,
        otherwise_count,
        ..
    } = &mut model.payload
    else {
        return rewrap(ability);
    };
    materialize_value(count, outer_source);
    if let Some(otherwise_count) = otherwise_count {
        materialize_value(otherwise_count, outer_source);
    }
    rewrap(crate::static_abilities::StaticAbility::from_model(model))
}

/// Selected inputs of one continuous instruction. Ordinary execution resolves
/// each modification immediately before publishing it; simultaneous preparation
/// resolves the same modifications before any peer publishes an original.
#[derive(Debug)]
struct ContinuousActionInputs {
    target: EffectTarget,
    source_type: Option<EffectSourceType>,
    materialized_until: Until,
    effect_group: Option<crate::continuous::ContinuousEffectGroupId>,
    modifications: Vec<Modification>,
    affected_objects: Vec<ObjectId>,
}

#[derive(Debug)]
enum AcquiredContinuousAction {
    Terminal(EffectOutcome),
    Register(ContinuousActionInputs),
}

#[derive(Debug)]
enum PreparedContinuousAction {
    Terminal(EffectOutcome),
    Register {
        effects: Vec<ContinuousEffect>,
        affected_objects: Vec<ObjectId>,
    },
}

fn acquire_continuous_action(
    definition: &ApplyContinuousEffect,
    game: &mut GameState,
    ctx: &mut ExecutionContext,
) -> Result<AcquiredContinuousAction, ExecutionError> {
    game.establish_control_transition_boundary()
        .map_err(ExecutionError::ContinuousDiscovery)?;
    // "As you cast" grants are acquired at proposal, including by spells
    // not yet in hand. Repeated grants each install a distinct instance.
    if let EffectTarget::Filter(filter) = &definition.target
        && filter.has_as_you_cast_this_turn_surface()
        && definition.until == Until::EndOfTurn
        && let Some(Modification::AddAbility(ability)) = &definition.modification
    {
        let granted = crate::ability::Ability::static_ability(ability.clone())
            .in_zones(vec![Zone::Stack]);
        game.add_temporary_spell_ability_grant(
            ctx.controller, ctx.source, filter.clone(),
            ctx.bind_definition_scope_ability(granted)?, 1,
        );
        if let Some(grant) = game.effect_store.temporary_spell_ability_grants.last_mut() {
            grant.repeat_for_turn = true;
        }
        return Ok(AcquiredContinuousAction::Terminal(EffectOutcome::resolved()));
    }
    // A tagged reference names the objects selected by an earlier action.
    // An empty selection has no characteristics to change.
    if let Some(spec) = &definition.target_spec
        && !spec.is_target()
        && matches!(spec.base(), ChooseSpec::Tagged(_))
        && tagged_continuous_objects(game, ctx, spec)?.is_empty()
    {
        return Ok(AcquiredContinuousAction::Terminal(EffectOutcome::resolved()));
    }
    // The face-down instruction installed its defining values before entry or
    // the status change. Its companion clause reports the objects so later
    // instructions can reference them without installing a lasting type effect.
    if definition.defines_face_down_form && let Some(target) = &definition.target_spec {
        let ids = resolve_objects_from_spec(game, target, ctx)?.into_iter()
            .filter(|id| game.object(*id).is_some_and(|o| o.zone == crate::zone::Zone::Battlefield)
                && game.is_face_down(*id))
            .collect();
        return Ok(AcquiredContinuousAction::Terminal(EffectOutcome::with_objects(ids)));
    }
    // "Can attack as though they didn't have defender" changes a rule of
    // combat, even though represented by a static permission. CR 611.2c
    // leaves a non-targeted group open to later arrivals.
    let live_combat_rule = matches!(&definition.modification,
        Some(Modification::AddAbility(ability))
            if matches!(ability.id(),
                crate::static_abilities::StaticAbilityId::CanAttackAsThoughNoDefender
                | crate::static_abilities::StaticAbilityId::AssignsDamageAsUnblocked))
        && matches!(&definition.target, EffectTarget::Filter(filter) if filter.tagged_constraints.is_empty())
        && definition.target_spec.as_ref().is_none_or(|spec| {
            !spec.is_target() && matches!(spec.base(), ChooseSpec::All(_) | ChooseSpec::Object(_))
        });
    let (target, spec_locked_targets, target_invalid) = if live_combat_rule {
        (definition.target.clone(), None, false)
    } else {
        resolve_target(definition, game, ctx)?
    };
    if target_invalid {
        return Ok(AcquiredContinuousAction::Terminal(
            EffectOutcome::target_invalid(),
        ));
    }
    let mut source_type = definition.source_type.clone();
    // A resolved single-object instruction is a resolution effect too.
    // Keep its locked identity explicit, as for multi-object instructions.
    if source_type.is_none()
        && let EffectTarget::Specific(object) = &target
    {
        source_type = Some(EffectSourceType::Resolution {
            locked_targets: vec![*object],
        });
    }

    let filter_locked_targets = if let EffectTarget::Filter(filter) = &target {
        // Tagged filters depend on spell-resolution context and cannot be evaluated
        // dynamically once the one-shot effect has finished.
        let must_lock_tagged_filter = !filter.tagged_constraints.is_empty();
        if (definition.lock_filter_at_resolution && !live_combat_rule) || must_lock_tagged_filter {
            let mut locked = lock_targets_for_filter(filter, game, ctx);
            // “Equipped creature or a creature ... named ... gets ...”
            // asks for one recipient on resolution. Neither is targeted.
            if locked.len() > 1 && filter.any_of.len() == 2
                && filter.any_of.iter().any(|branch| branch.name.is_some())
                && filter.any_of.iter().any(|branch| branch.tagged_constraints.iter()
                    .any(|constraint| constraint.tag.as_str() == "equipped"))
            {
                let candidates = locked.iter().filter_map(|id| game.object(*id))
                    .map(|object| crate::decisions::context::SelectableObject::new(object.id, object.name.to_string()))
                    .collect();
                let choice = crate::decisions::context::SelectObjectsContext::new(
                    ctx.controller, Some(ctx.source), "Choose a creature", candidates, 1, Some(1),
                );
                let chosen = ctx.decision_maker.decide_objects(game, &choice);
                locked = chosen.into_iter().filter(|id| locked.contains(id)).take(1).collect();
            }
            Some(locked)
        } else {
            None
        }
    } else {
        None
    };

    let locked_targets = filter_locked_targets.or(spec_locked_targets);
    if let Some(locked_targets) = locked_targets {
        source_type = Some(EffectSourceType::Resolution { locked_targets });
    }
    if let Some(EffectSourceType::Resolution { locked_targets }) = &mut source_type {
        // CR 702.26b, 611.2c. Even a direct reference to the source cannot
        // lock in a phased-out permanent when the ability resolves.
        locked_targets.retain(|id| !game.is_phased_out(*id));
        if locked_targets.is_empty() {
            return Ok(AcquiredContinuousAction::Terminal(EffectOutcome::resolved()));
        }
    }

    let materialized_until = match &definition.until {
        Until::UntilControllersNextUntapStep { object } => {
            let object = materialize_duration_object(object, &target, &source_type, game, ctx)
                .ok_or_else(|| {
                    ExecutionError::UnresolvableValue(
                        "next-untap beginning duration must identify one object".into(),
                    )
                })?;
            Until::UntilControllersNextUntapStep { object }
        }
        Until::ObjectIsCast { object, from_zone } => {
            let object = materialize_duration_object(object, &target, &source_type, game, ctx)
                .ok_or_else(|| match object {
                    ironsmith_core::ContinuousDurationObject::Tagged(tag) => {
                        ExecutionError::TagNotFound(tag.as_str().to_string())
                    }
                    _ => ExecutionError::UnresolvableValue(
                        "cast-event duration must identify one object".into(),
                    ),
                })?;
            let ironsmith_core::ContinuousDurationObject::Specific(id) = object else {
                unreachable!()
            };
            if game.object_completed_cast_from(id, *from_zone) {
                return Ok(AcquiredContinuousAction::Terminal(EffectOutcome::resolved()));
            }
            Until::ObjectIsCast {
                object: ironsmith_core::ContinuousDurationObject::Specific(id),
                from_zone: *from_zone,
            }
        }
        Until::SourceUntaps => {
            // CR 611.2b. Retapping the source before resolution does not
            // restart an already interrupted "remains tapped" duration.
            if !game.is_tapped(ctx.source) || game.duration_event_occurred(ctx.duration_window_start, |event| {
                event.downcast::<crate::events::PermanentUntappedEvent>()
                    .is_some_and(|untap| untap.permanent == ctx.source)
            })? {
                return Ok(AcquiredContinuousAction::Terminal(EffectOutcome::resolved()));
            }
            Until::SourceUntaps
        }
        Until::ForAsLongAs(predicate) => {
            if game.duration_event_occurred(ctx.duration_window_start, |event| {
                interrupted_source_duration(predicate, ctx.source, event)
            })? {
                return Ok(AcquiredContinuousAction::Terminal(EffectOutcome::resolved()));
            }
            let Some(predicate) =
                materialize_duration_predicate(predicate, &target, &source_type, game, ctx)
            else {
                return Ok(AcquiredContinuousAction::Terminal(EffectOutcome::resolved()));
            };
            if !crate::continuous::continuous_duration_predicate_matches(&predicate, game) {
                return Ok(AcquiredContinuousAction::Terminal(EffectOutcome::resolved()));
            }
            Until::ForAsLongAs(predicate)
        }
        Until::APlayerPlaneswalks { .. } => Until::APlayerPlaneswalks {
            planeswalks_observed: game.planeswalk_count().unwrap_or_default(),
        },
        Until::AnyPlayerCastsCreatureSpell { .. } => Until::AnyPlayerCastsCreatureSpell {
            creature_spells_observed: crate::continuous::creature_spells_cast_this_game(game),
        },
        Until::EndOfTurnOrAnyPlayerRolls { result, .. } => {
            let matching_rolls_observed = game
                .turn_store
                .turn_history
                .die_rolls_this_turn
                .values()
                .flatten()
                .filter(|rolled| **rolled == *result)
                .count() as u32;
            Until::EndOfTurnOrAnyPlayerRolls {
                result: *result,
                matching_rolls_observed,
            }
        }
        until => until.clone(),
    };

    // "The player with the lowest (highest) life total gains control":
    // when two or more players are tied there is no such single player,
    // so the control change doesn't happen (the card's own tie clause,
    // e.g. Loxodon Peacekeeper, decides instead).
    if definition.runtime_modifications.iter().any(|modification| {
        matches!(
            modification,
            RuntimeModification::ChangeControllerToPlayer(
                PlayerFilter::LowestLifeTied | PlayerFilter::MostLifeTied
            )
        )
    }) {
        let lives = game.players_in_source_range(ctx.controller, Some(ctx.source))
            .map(|player| player.life_for_rules())
            .collect::<Vec<_>>();
        let tied = |extreme: Option<i32>| {
            extreme.is_some_and(|life| lives.iter().filter(|l| **l == life).count() > 1)
        };
        let lowest_tied = tied(lives.iter().copied().min());
        let most_tied = tied(lives.iter().copied().max());
        if definition
            .runtime_modifications
            .iter()
            .any(|modification| match modification {
                RuntimeModification::ChangeControllerToPlayer(PlayerFilter::LowestLifeTied) => {
                    lowest_tied
                }
                RuntimeModification::ChangeControllerToPlayer(PlayerFilter::MostLifeTied) => {
                    most_tied
                }
                _ => false,
            })
        {
            return Ok(AcquiredContinuousAction::Terminal(EffectOutcome::resolved()));
        }
    }

    let mut mods = Vec::with_capacity(
        definition.additional_modifications.len() + definition.runtime_modifications.len() + 1,
    );
    if let Some(modification) = &definition.modification {
        mods.push(modification.clone());
    }
    // Stack grants install their own entry rider at publication. Do
    // not also apply the compiler's conditional permanent-side pair:
    // its condition can see the grant source instead of the spell.
    let grants_spell_sunburst = matches!(&definition.modification, Some(Modification::AddAbility(ability))
        if matches!(ability.keyword_marker_mechanic(), Some(ironsmith_core::KeywordMarkerMechanic::Sunburst)))
        && target_object_ids(&target, &source_type).iter()
            .any(|id| game.object(*id).is_some_and(|object| object.zone == Zone::Stack));
    mods.extend(definition.additional_modifications.iter().filter(|modification| {
        if grants_spell_sunburst
            && let Modification::AddAbility(ability) = modification
            && let Some(model) = ability.canonical_model()
            && let ironsmith_core::StaticAbilityPayload::Conditional { ability, .. } = &model.payload
            && matches!(&ability.payload, ironsmith_core::StaticAbilityPayload::EntersWithCountersValue {
                count: crate::effect::Value::ColorsOfManaSpentToCastThisSpell, ..
            })
        {
            return false;
        }
        true
    }).cloned());
    // BecomeCopy lowering carries a resolution-locked P/T exception beside
    // the runtime copy. Fold it into layer 1, not a separate layer-7b effect:
    // it must exclude donor CDAs and survive a subsequent copy (CR 707.9b/d).
    let has_runtime_copy = definition.runtime_modifications.iter().any(|modification| {
        matches!(modification, RuntimeModification::CopyOf { .. }
            | RuntimeModification::CopyOfWithAbilities { .. })
    });
    let copy_characteristic_exceptions = if has_runtime_copy {
        let exceptions = mods.iter().filter(|m| is_copy_characteristic_exception(m)).cloned().collect::<Vec<_>>();
        mods.retain(|m| !is_copy_characteristic_exception(m));
        exceptions
    } else { Vec::new() };
    let clear_copy_mana_cost = has_runtime_copy && definition.runtime_modifications.iter()
        .any(|m| matches!(m, RuntimeModification::ClearCopyManaCost));
    let retain_original_name = has_runtime_copy && definition.runtime_modifications.iter().any(|modification| matches!(modification, RuntimeModification::RetainSourceName));
    let copy_ability_absent_marker = definition.runtime_modifications.iter().find_map(|modification| match modification { RuntimeModification::CopyAbilityAbsent(marker) => Some(marker.as_str()), _ => None });
    let mut copy_pt_exception = None;
    if has_runtime_copy && definition.resolve_set_pt_values_at_resolution {
        for modification in &mods {
            if let Modification::SetPowerToughness {
                power, toughness, sublayer: crate::continuous::PtSublayer::Setting,
            } = modification {
                copy_pt_exception = Some((resolve_value(game, power, ctx)?, resolve_value(game, toughness, ctx)?));
            }
        }
        if copy_pt_exception.is_some() {
            mods.retain(|modification| !matches!(modification,
                Modification::SetPowerToughness { sublayer: crate::continuous::PtSublayer::Setting, .. }));
        }
    }
    // Retained color is a copiable layer-1 exception (CR 707.3, 707.9d).
    let copy_color_exception = (has_runtime_copy && definition.runtime_modifications.iter()
        .any(|m| matches!(m, RuntimeModification::RetainSourceColors)))
        .then(|| game.current_colors(ctx.source).unwrap_or_default());
    // A directly bound recipient has no target spec, but can still name its
    // own stats in a signed doubling or tripling (CR 107.1b).
    let bound_recipient = match &definition.target {
        EffectTarget::Specific(id) => Some(ChooseSpec::SpecificObject(*id)),
        _ => None,
    };
    let recipient = definition.target_spec.as_ref().or(bound_recipient.as_ref());
    for runtime_modification in &definition.runtime_modifications {
        if has_runtime_copy && matches!(runtime_modification, RuntimeModification::CopyAbilityAbsent(_)) { continue; }
        if retain_original_name && matches!(runtime_modification, RuntimeModification::RetainSourceName) { continue; }
        if clear_copy_mana_cost && matches!(runtime_modification, RuntimeModification::ClearCopyManaCost) { continue; }
        if copy_color_exception.is_some()
            && matches!(runtime_modification, RuntimeModification::RetainSourceColors) {
            continue;
        }
        mods.push(resolve_runtime_modification(
            recipient,
            game,
            ctx,
            runtime_modification,
            copy_pt_exception,
            copy_color_exception,
            &copy_characteristic_exceptions,
            clear_copy_mana_cost,
            copy_ability_absent_marker,
        )?);
    }
    if retain_original_name {
        for modification in &mut mods { if let Modification::CopyOf { retain_original_name, .. } = modification { *retain_original_name = true; } }
    }
    let mods = expand_sacrificed_land_type_landwalk_modifications(mods, ctx);
    let mods = freeze_borrowed_keyword_grants(mods, game, ctx);
    let mods = expand_granted_changeling_creature_types(mods);
    let mods=mods.into_iter().map(|modification|ctx.bind_definition_scope_modification(modification)).collect::<Result<Vec<_>,_>>()?;
    // CR 101.2, 611.2c: a control change fixes its objects as it resolves.
    // One the new controller can't gain control of at that moment (Guardian
    // Beast) is left out, together with any object given away alongside the
    // prohibition's source, and doesn't follow later once the prohibition
    // ends (Coveted Falcon).
    let sole_control_recipient = match mods.as_slice() {
        [Modification::ChangeController(player)] => Some(*player),
        [Modification::ChangeControllerToEffectController] => Some(ctx.controller),
        _ => None,
    };
    if let Some(new_controller) = sole_control_recipient
        && let Some(EffectSourceType::Resolution { locked_targets }) = &mut source_type
    {
        locked_targets.retain(|id| {
            game.object(*id).is_none_or(|object| {
                object.zone != Zone::Battlefield
                    || game.control_acquisition_allowed(*id, game.controller_of(object), new_controller)
            })
        });
        if locked_targets.is_empty() {
            return Ok(AcquiredContinuousAction::Terminal(EffectOutcome::resolved()));
        }
    }
    if definition.grant_only_if_absent
        && let Some(terminal) = skip_objects_already_having_grants(&mods, &mut source_type, game, ctx)
    {
        return Ok(terminal);
    }
    let effect_group =
        (mods.len() > 1).then(|| game.effect_store.continuous_effects.next_effect_group_id());

    if definition.require_creature_target {
        for id in target_object_ids(&target, &source_type) {
            // CR 608.2b: a target that left its zone since the spell's
            // targets were checked (an earlier mode bounced it) is now
            // illegal, so this instruction does nothing to it.
            if game.object(id).is_none() {
                return Ok(AcquiredContinuousAction::Terminal(
                    EffectOutcome::target_invalid(),
                ));
            }
            if !game.current_is_creature(id) {
                return Ok(AcquiredContinuousAction::Terminal(
                    EffectOutcome::target_invalid(),
                ));
            }
        }
    }

    // Result-tagged compositions need the actual resolution set, even
    // when this effect has no announced targets (for example a chosen set).
    let affected_objects = control_change_target_object_ids(&target, &source_type, game, ctx);
    Ok(AcquiredContinuousAction::Register(ContinuousActionInputs {
        target,
        source_type,
        materialized_until,
        effect_group,
        modifications: mods,
        affected_objects,
    }))
}

impl ContinuousActionInputs {
    fn resolve_modification(
        &self,
        definition: &ApplyContinuousEffect,
        modification: Modification,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<Option<ContinuousEffect>, ExecutionError> {
        let resolved_modification = freeze_granted_entry_counter_context(
            materialize_granted_entry_counter_source(
                resolve_set_pt_modification(definition, game, ctx, &modification)?,
                ctx.source,
            ),
            game,
            ctx,
        )
        .bind_chosen_protection_qualities(game, ctx.source, false)
        .bind_granting_player_activation(ctx.controller);
        let resolved_modification =
            bind_granted_trigger_context(resolved_modification, game, ctx);
        let resolved_modification=capture_granted_cast_object_references(resolved_modification, ctx);
        if let Modification::ChangeController(new_controller) = &resolved_modification {
            // CR 800.4b: an effect cannot give control of an object to a
            // player who has left the game.
            if !game
                .player(*new_controller)
                .is_some_and(|player| player.is_in_game())
            {
                return Ok(None);
            }
            // Reconciliation after applying the complete layer result
            // owns sickness/soulbond changes. A false duration or condition
            // must not manufacture a controller transition here.
        }
        let expires_end_of_turn = match definition.until {
            Until::EndOfTurn
            | Until::EndOfTurnOrAnyPlayerRolls { .. }
            | Until::YourNextTurn
            | Until::ControllersNextUntapStep => game.turn.turn_number,
            Until::YourNextTurnEnd => next_turn_number_for_player(game, ctx.controller),
            // Created during or after this turn's end step: the next end
            // step is the next turn's.
            Until::NextEndStep => {
                if matches!(game.turn.phase, crate::game_state::Phase::Ending) {
                    game.turn.turn_number.saturating_add(1)
                } else {
                    game.turn.turn_number
                }
            }
            // The controller's own next end step: this turn's when it is
            // theirs and the end step hasn't begun, else their next turn's.
            Until::YourNextEndStep => {
                if game.is_active_player(ctx.controller)
                    && !matches!(game.turn.phase, crate::game_state::Phase::Ending)
                {
                    game.turn.turn_number
                } else {
                    next_turn_number_for_player(game, ctx.controller)
                }
            }
            _ => u32::MAX,
        };
        let mut effect = ContinuousEffect::new(
            ctx.source,
            ctx.controller,
            self.target.clone(),
            resolved_modification,
        )
        .until(self.materialized_until.clone())
        .with_expires_end_of_turn(expires_end_of_turn);

        if let Some(source_type) = &self.source_type {
            effect = effect.with_source_type(source_type.clone());
        }

        // A resolving grant that is prohibited now cannot start applying
        // after the prohibition leaves. Filter each grant independently so
        // other modifications in the same action still affect the recipient.
        if let EffectSourceType::Resolution { locked_targets } = &mut effect.source_type {
            let grant = match &effect.modification {
                Modification::AddAbility(keyword) => Some(crate::ability::Ability::static_ability(keyword.clone())),
                Modification::AddAbilityGeneric(ability) => Some(ability.clone()),
                _ => None,
            };
            if let Some(grant) = grant {
                locked_targets.retain(|&id| {
                    !game.calculated_characteristics_arc(id).is_some_and(|chars| {
                        chars.ability_gain_prohibitions().iter().any(|template| {
                            crate::continuous::object_ability_matches_loss(&grant, template)
                        })
                    })
                });
                if locked_targets.is_empty() {
                    return Ok(None);
                }
            }
        }

        // The nested text is printed on this object for linking (CR 607.1a).
        // Keep the captured parent acquisition; a targeted grant to another
        // object or an independently gained ability cannot inherit its links.
        if matches!(definition.target, EffectTarget::Source)
            && matches!(&effect.modification, Modification::AddAbilityGeneric(_)
                | Modification::AddAbility(_) | Modification::SetAbilities(_))
            && let Some(owner) = ctx.linked_exile_owner.as_ref()
            && owner.host == ctx.source
            && owner.acquisition.is_printed_rules_text()
        {
            effect.linked_exile_self_grant_owner = Some(Box::new(owner.clone()));
        }
        if let Some(condition) = &definition.condition {
            effect = effect.with_condition(materialize_runtime_condition(condition, game, ctx)?);
        }
        if let Some(group) = self.effect_group {
            effect = effect.with_group(group);
        }

        Ok(Some(effect))
    }
}

impl AcquiredContinuousAction {
    fn prepare(
        self,
        definition: &ApplyContinuousEffect,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<PreparedContinuousAction, ExecutionError> {
        let Self::Register(mut inputs) = self else {
            let Self::Terminal(outcome) = self else {
                unreachable!()
            };
            return Ok(PreparedContinuousAction::Terminal(outcome));
        };
        let mut effects = Vec::new();
        for modification in std::mem::take(&mut inputs.modifications) {
            if let Some(effect) =
                inputs.resolve_modification(definition, modification, game, ctx)?
            {
                effects.push(effect);
            }
        }
        Ok(PreparedContinuousAction::Register {
            effects,
            affected_objects: inputs.affected_objects,
        })
    }
}

#[derive(Clone, Copy)]
pub(crate) enum ControlAssignmentPolicy {
    AllOrNothing,
    Independent,
}

/// Prepare every captured controller assignment before registering any of
/// them, then reconcile the complete layer result once. This is a coordinated
/// commit, not a sequence of independently observable controller changes.
pub(crate) fn commit_control_assignments(
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    assignments: &[(ObjectId, PlayerId)],
    policy: ControlAssignmentPolicy,
) -> Result<Vec<EffectOutcome>, ExecutionError> {
    crate::effects::composition::execute_transaction(game, ctx, Vec::new, |game, ctx| {
        if matches!(policy, ControlAssignmentPolicy::AllOrNothing)
            && assignments.iter().any(|(object, player)| {
                // A spell on the stack can change control too (CR 112.2:
                // its controller is the player who controls it now).
                game.object(*object)
                    .is_none_or(|object| !matches!(object.zone, Zone::Battlefield | Zone::Stack))
                    || game
                        .player(*player)
                        .is_none_or(|player| !player.is_in_game())
            })
        {
            return Ok(vec![EffectOutcome::target_invalid()]);
        }
        let mut prepared = Vec::new();
        for (object, controller) in assignments {
            let definition = ApplyContinuousEffect::new(
                EffectTarget::Specific(*object),
                Modification::ChangeController(*controller),
                Until::Forever,
            );
            prepared.push(acquire_continuous_action(&definition, game, ctx)?.prepare(
                &definition,
                game,
                ctx,
            )?);
        }
        let mut completions = Vec::new();
        for action in prepared {
            match action {
                PreparedContinuousAction::Terminal(outcome) => {
                    completions.push((outcome, Vec::new()))
                }
                PreparedContinuousAction::Register {
                    effects,
                    affected_objects,
                } => {
                    let active = effects.iter().any(|effect| {
                        crate::continuous::continuous_effect_duration_and_condition_are_active(
                            effect, game,
                        )
                    });
                    ctx.created_continuous_effects
                        .extend(register_resolved_continuous_batch(game, effects));
                    completions.push((
                        EffectOutcome::resolved(),
                        if active { affected_objects } else { Vec::new() },
                    ));
                }
            }
        }
        game.refresh_continuous_state()
            .map_err(ExecutionError::ContinuousDiscovery)?;
        Ok(completions
            .into_iter()
            .map(|(outcome, affected)| {
                if affected.is_empty() {
                    outcome
                } else {
                    outcome.with_affected_objects_from_game(game, affected)
                }
            })
            .collect())
    })
}

/// Apply a captured list with a separate resolution instruction/timestamp for
/// each grant. Later grants cannot reselect recipients or reread donor abilities.
pub(crate) fn apply_captured_modifications(
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    target: EffectTarget,
    source_type: Option<EffectSourceType>,
    modifications: Vec<Modification>,
    duration: Until,
) -> Result<EffectOutcome, ExecutionError> {
    let effects = modifications
        .into_iter()
        .map(|modification| {
            let mut apply =
                ApplyContinuousEffect::new(target.clone(), modification, duration.clone());
            if let Some(source_type) = &source_type {
                apply = apply.with_source_type(source_type.clone());
            }
            crate::effect::Effect::new(apply)
        })
        .collect();
    crate::effects::SequenceEffect::new(effects).execute(game, ctx)
}

/// Register already captured modifications without discovery or refresh between
/// writes. Exchange callers must capture *both* sides before entering this owner.
/// The caller decides whether IDs belong in its instruction output context.
pub(crate) fn register_resolved_continuous_batch(
    game: &mut GameState,
    effects: impl IntoIterator<Item = ContinuousEffect>,
) -> Vec<crate::continuous::ContinuousEffectId> {
    effects
        .into_iter()
        .map(|effect| game.effect_store.continuous_effects.add_effect(effect))
        .collect()
}

/// Registration owns timestamps, created-effect IDs, activity observation,
/// continuous-state refresh and the instruction's affected-object result.
fn publish_continuous_action(
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    affected_objects: Vec<ObjectId>,
    mut next: impl FnMut(
        &mut GameState,
        &mut ExecutionContext,
    ) -> Result<Option<ContinuousEffect>, ExecutionError>,
) -> Result<EffectOutcome, ExecutionError> {
    let mut registered_active_modification = false;
    // Players given control by this action, when every registered effect is
    // a control change ("draw a card for each one they gained control of
    // this way", Coveted Falcon).
    let mut control_recipients = Vec::new();
    let mut only_control_changes = true;
    while let Some(effect) = next(game, ctx)? {
        registered_active_modification |=
            crate::continuous::continuous_effect_duration_and_condition_are_active(&effect, game);
        match &effect.modification {
            Modification::ChangeController(player) => control_recipients.push(*player),
            _ => only_control_changes = false,
        }
        // CR 702.44: each instance of sunburst on a permanent spell
        // supplies a separate entry replacement. At this point each
        // granted keyword marker identifies one such instance.
        if let Modification::AddAbility(keyword) = &effect.modification
            && matches!(keyword.keyword_marker_mechanic(), Some(ironsmith_core::KeywordMarkerMechanic::Sunburst))
            && crate::continuous::continuous_effect_duration_and_condition_are_active(&effect, game)
        {
            for &id in &affected_objects {
                let Some(object) = game.object(id).filter(|object| object.zone == Zone::Stack) else {
                    continue;
                };
                let counter = if object.card_types.contains(&crate::types::CardType::Creature) {
                    crate::object::CounterType::PlusOnePlusOne
                } else {
                    crate::object::CounterType::Charge
                };
                game.grant_cast_this_way_rider_until_end_of_turn(
                    id,
                    crate::static_abilities::StaticAbility::enters_with_counters_value(
                        counter, crate::effect::Value::ColorsOfManaSpentToCastThisSpell,
                    ),
                );
            }
        }
        ctx.created_continuous_effects.extend(register_resolved_continuous_batch(game, [effect]));
    }

    game.refresh_continuous_state()
        .map_err(ExecutionError::ContinuousDiscovery)?;

    // An object a "can't gain control" prohibition kept from changing
    // controller (Guardian Beast) wasn't affected by the control change
    // (CR 101.2, 613.1b).
    let mut affected_objects = affected_objects;
    if only_control_changes && !control_recipients.is_empty() {
        affected_objects.retain(|object| {
            game.current_controller(*object)
                .is_some_and(|controller| control_recipients.contains(&controller))
        });
    }

    Ok(if registered_active_modification {
        EffectOutcome::resolved().with_affected_objects_from_game(game, affected_objects)
    } else {
        EffectOutcome::resolved()
    })
}

impl PreparedContinuousAction {
    fn commit(
        self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<EffectOutcome, ExecutionError> {
        match self {
            Self::Terminal(outcome) => Ok(outcome),
            Self::Register {
                effects,
                affected_objects,
            } => {
                let mut effects = effects.into_iter();
                publish_continuous_action(game, ctx, affected_objects, |_, _| Ok(effects.next()))
            }
        }
    }
}

#[derive(Debug)]
struct ContinuousActionProposal {
    definition: crate::effect::Effect,
    player: Option<PlayerId>,
    prepared: Option<PreparedContinuousAction>,
}

impl crate::effects::SimultaneousEffectProposal for ContinuousActionProposal {
    fn prepare_original(
        &mut self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<(), ExecutionError> {
        if self.prepared.is_some() {
            return Ok(());
        }
        ctx.with_temp_iterated_player(self.player, |ctx| {
            if !crate::effects::runtime::prepare_reached_effect_inputs(game, &self.definition, ctx)?
            {
                return Ok(());
            }
            self.prepared = crate::effects::runtime::with_instruction_bindings(
                game,
                &self.definition,
                ctx,
                &self.definition,
                || None,
                |effect, game, ctx| {
                    let definition =
                        effect
                            .downcast_ref::<ApplyContinuousEffect>()
                            .ok_or_else(|| {
                                ExecutionError::InternalError(
                                    "continuous proposal lost its instruction definition".into(),
                                )
                            })?;
                    acquire_continuous_action(definition, game, ctx)?
                        .prepare(definition, game, ctx)
                        .map(Some)
                },
            )?;
            Ok(())
        })
    }

    fn commit_original_with_outputs(
        mut self: Box<Self>,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<
        crate::effects::SimultaneousEffectCommit<crate::effects::CompletedEffectOutputs>,
        ExecutionError,
    > {
        if self.prepared.is_none() {
            self.prepare_original(game, ctx)?;
        }
        let mut prepared = self.prepared.take();
        ctx.with_temp_iterated_player(self.player, |ctx| {
            crate::effects::runtime::prepare_effect_original_with_outputs(
                game,
                &self.definition,
                ctx,
                |_, game, ctx| {
                    let outcome = match prepared.take() {
                        Some(prepared) => prepared.commit(game, ctx)?,
                        None => EffectOutcome::count(0),
                    };
                    Ok(crate::effects::SimultaneousEffectCommit::finished(
                        crate::effects::CompletedEffectOutputs::aggregate_only(outcome),
                    ))
                },
            )
        })
    }

    fn commit(
        self: Box<Self>,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<EffectOutcome, ExecutionError> {
        self.commit_original_with_outputs(game, ctx)
            .map(|receipt| receipt.outcome.into_outcome())
    }
}

crate::effect_defaults!(ApplyContinuousEffect => ApplyContinuousEffect;
    ManaProductionCapability
);

impl crate::effects::EffectStructure for ApplyContinuousEffect {
    fn visit_resolution_child_effects(&self, _visitor: &mut dyn FnMut(&crate::effect::Effect)) {}

    fn visit_child_effects(&self, visitor: &mut dyn FnMut(&crate::effect::Effect)) {
        for modification in self
            .modification
            .iter()
            .chain(&self.additional_modifications)
        {
            modification.visit_owned_effects(visitor);
        }
        for modification in &self.runtime_modifications {
            if let RuntimeModification::CopyOfWithAbilities { abilities, .. } = modification {
                for ability in abilities {
                    crate::ability::visit_owned_effects(ability, visitor);
                }
            }
        }
    }
}

impl crate::effects::TargetingCapability for ApplyContinuousEffect {
    fn directly_mentions_player_filter(&self, needle: &PlayerFilter) -> bool {
        self.get_target_spec().is_some_and(|spec| spec.mentions_player_filter(needle))
            || self.runtime_modifications.iter().any(|modification| {
                matches!(modification, RuntimeModification::ChangeControllerToPlayer(player)
                    if player.mentions_player_filter(needle))
            })
    }

    fn supports_additional_target_role(&self, spec: &ChooseSpec) -> bool {
        self.target_spec.as_ref().is_some_and(|role| role == spec)
    }

    fn decision_related_object_specs(&self) -> Vec<ChooseSpec> {
        if let Some(spec) = &self.target_spec
            && spec.is_target()
        {
            return vec![spec.clone()];
        }
        match &self.target {
            EffectTarget::Filter(filter) => vec![ChooseSpec::All(filter.clone())],
            EffectTarget::Specific(id) => vec![ChooseSpec::SpecificObject(*id)],
            _ => Vec::new(),
        }
    }

    fn get_target_spec(&self) -> Option<&ChooseSpec> {
        self.target_spec.as_ref().filter(|spec| spec.is_target())
    }

    fn get_target_count(&self) -> Option<ChoiceCount> {
        self.get_target_spec().map(ChooseSpec::count)
    }

    fn target_description(&self) -> &'static str {
        "target"
    }
}

impl crate::effects::CostCapability for ApplyContinuousEffect {
    fn as_cost_executable(&self) -> Option<&dyn CostExecutableEffect> {
        (is_controller_change_cost(self) || is_static_characteristic_change_cost(self)).then_some(self)
    }

    fn cost_choice_bindings(&self) -> crate::effects::CostChoiceBindings {
        // "Have two lands you control ... become ...": the characteristic
        // payment consumes the objects its preceding chooser tagged.
        if is_static_characteristic_change_cost(self)
            && let Some(spec) = &self.target_spec
        {
            return crate::effects::CostChoiceBindings::from_spec(spec);
        }
        self.get_target_spec()
            .map(crate::effects::CostChoiceBindings::from_spec)
            .unwrap_or_default()
    }
}

impl crate::effects::PreparedActionCapability for ApplyContinuousEffect {
    fn supports_simultaneous_player_action(&self) -> bool {
        true
    }

    fn prepare_simultaneous_player_action(
        &self,
        _game: &GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<Box<dyn crate::effects::SimultaneousEffectProposal>, ExecutionError> {
        Ok(Box::new(ContinuousActionProposal {
            definition: crate::effect::Effect::new(self.clone()),
            player: ctx.iteration.iterated_player,
            prepared: None,
        }))
    }
}

impl crate::effects::EffectForecast for ApplyContinuousEffect {
    fn forecast_children(&self) -> crate::effects::ForecastChildren {
        crate::effects::ForecastChildren::Deferred
    }

    fn result_action(&self) -> Option<crate::effect::PriorEffectAction> {
        // "This spell costs {1} less for each land affected this way": a
        // permanent characteristic conversion remembers the objects it changed.
        is_static_characteristic_change_cost(self).then_some(crate::effect::PriorEffectAction::Affected)
    }
}

impl EffectExecutor for ApplyContinuousEffect {
    fn execute(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<EffectOutcome, ExecutionError> {
        // CR 611.2c: a group attack requirement changes declaration rules.
        // Legacy definitions encode it as a lone MustAttack grant, which
        // would freeze recipients and omit later creatures.
        if let EffectTarget::Filter(filter) = &self.target
            && self.target_spec.is_none()
            && self.condition.is_none()
            && self.additional_modifications.is_empty()
            && self.runtime_modifications.is_empty()
            && matches!(&self.modification, Some(Modification::AddAbility(ability))
                if ability.id() == crate::static_abilities::StaticAbilityId::MustAttack)
        {
            return crate::effects::restrictions::CantEffect::new(
                crate::effect::Restriction::must_attack(filter.clone()), self.until.clone(),
            ).execute(game, ctx);
        }
        // CR 702.26e: a phased-out permanent isn't included in the affected
        // set of a resolving effect, even when that effect names it.
        if let EffectTarget::Specific(id) = &self.target
            && self.source_type.is_none()
            && game.is_phased_out(*id)
        {
            return Ok(EffectOutcome::impossible());
        }
        match acquire_continuous_action(self, game, ctx)? {
            AcquiredContinuousAction::Terminal(outcome) => Ok(outcome),
            AcquiredContinuousAction::Register(mut inputs) => {
                let mut modifications = std::mem::take(&mut inputs.modifications).into_iter();
                let affected_objects = std::mem::take(&mut inputs.affected_objects);
                publish_continuous_action(game, ctx, affected_objects, |game, ctx| {
                    for modification in modifications.by_ref() {
                        if let Some(effect) =
                            inputs.resolve_modification(self, modification, game, ctx)?
                        {
                            return Ok(Some(effect));
                        }
                    }
                    Ok(None)
                })
            }
        }
    }
}

impl CostExecutableEffect for ApplyContinuousEffect {
    fn execute_payment_with_outputs(
        &self, game: &mut GameState, ctx: &mut ExecutionContext,
    ) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
        if is_static_characteristic_change_cost(self) && explicitly_empty_cost_binding(self, ctx) {
            return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(EffectOutcome::count(0)));
        }
        self.execute_with_outputs(game, ctx)
    }
    fn can_execute_as_cost_with_context(
        &self, game: &GameState, ctx: &mut ExecutionContext, _reason: crate::costs::PaymentReason,
    ) -> Result<(), CostValidationError> {
        if !is_static_characteristic_change_cost(self) {
            return <Self as CostExecutableEffect>::can_execute_as_cost(self, game, ctx.source, ctx.controller);
        }
        if explicitly_empty_cost_binding(self, ctx) { return Ok(()); }
        let target = self.target_spec.as_ref().expect("characteristic cost has an object selector");
        // "Have two lands you control ... become ...": the converted objects
        // are the ones a preceding chooser in this same cost program selects.
        // Before payment that binding does not exist yet; the chooser's own
        // preflight is what proves enough objects are available.
        if let ChooseSpec::Tagged(tag) = target.base()
            && !ctx.tagged_objects.contains_key(tag)
        {
            return Ok(());
        }
        let objects = resolve_non_target_continuous_objects(game, ctx, target)
            .map_err(CostValidationError::ExecutionFailed)?;
        if objects.is_empty() || objects.iter().any(|id|
            game.is_phased_out(*id) || !game.object(*id).is_some_and(|object| object.zone == Zone::Battlefield)) {
            return Err(CostValidationError::NotEnoughObjects);
        }
        Ok(())
    }
    fn can_execute_as_cost(
        &self,
        game: &GameState,
        source: ObjectId,
        controller: PlayerId,
    ) -> Result<(), CostValidationError> {
        if is_static_characteristic_change_cost(self) {
            let mut ctx = ExecutionContext::new_default(source, controller);
            return <Self as CostExecutableEffect>::can_execute_as_cost_with_context(self, game, &mut ctx, crate::costs::PaymentReason::Other);
        }
        if !is_controller_change_cost(self) {
            return Err(CostValidationError::Other(
                "only controller-change continuous effects can be paid as costs".to_string(),
            ));
        }

        let mut simulated_game = game.clone();
        let mut simulated_decision_maker = SelectFirstDecisionMaker;
        let mut simulated_ctx =
            ExecutionContext::new(source, controller, &mut simulated_decision_maker);
        match self.execute(&mut simulated_game, &mut simulated_ctx) {
            Ok(outcome) if !outcome.status.is_failure() => Ok(()),
            Ok(outcome) => Err(CostValidationError::Other(format!(
                "controller-change cost could not resolve: {:?}",
                outcome.status
            ))),
            Err(err) => Err(CostValidationError::Other(format!(
                "controller-change cost could not resolve: {err:?}"
            ))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ability::{Ability, AbilityKind, ActivatedAbility, ActivationTiming};
    use crate::card::{CardBuilder, PowerToughness};
    use crate::continuous::{ContinuousEffect, Modification};
    use crate::cost::TotalCost;
    use crate::costs::Cost;
    use crate::effect::Effect;
    use crate::effects::{ExecutionContext, ResolvedTarget, execute_effect};
    use crate::ids::{CardId, ObjectId, PlayerId};
    use crate::mana::{ManaCost, ManaSymbol};
    use crate::object::{CounterType, Object};
    use crate::snapshot::ObjectSnapshot;
    use crate::static_abilities::StaticAbility;
    use crate::tag::TagKey;
    use crate::target::{
        ChooseSpecSurfaceHint, ObjectFilter, PlayerFilter, SacrificedObjectKind,
        TaggedObjectConstraint, TaggedOpbjectRelation,
    };
    use crate::types::{CardType, Subtype, Supertype};
    use crate::zone::Zone;

    fn setup_game() -> GameState {
        crate::tests::test_helpers::setup_two_player_game()
    }

    fn create_creature(game: &mut GameState, name: &str, controller: PlayerId) -> ObjectId {
        let id = game.new_object_id();
        let card = CardBuilder::new(CardId::from_raw(id.0 as u32), name)
            .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Generic(2)]]))
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();
        let obj = Object::from_card(id, &card, controller, Zone::Battlefield);
        game.add_object(obj);
        id
    }

    fn create_land(game: &mut GameState, name: &str, controller: PlayerId) -> ObjectId {
        let id = game.new_object_id();
        let card = CardBuilder::new(CardId::from_raw(id.0 as u32), name)
            .card_types(vec![CardType::Land])
            .build();
        let obj = Object::from_card(id, &card, controller, Zone::Battlefield);
        game.add_object(obj);
        id
    }

    fn fixed_block_cost_from_current_abilities(
        game: &GameState,
        blocker: ObjectId,
        attacker: ObjectId,
    ) -> ManaCost {
        game.current_abilities(blocker)
            .expect("blocker has current abilities")
            .iter()
            .filter_map(|ability| match &ability.kind {
                AbilityKind::Static(ability) => ability.block_cost_for_declaration(
                    game,
                    blocker,
                    game.current_controller(blocker)
                        .expect("blocker controller"),
                    blocker,
                    attacker,
                ),
                _ => None,
            })
            .find_map(|cost| cost.mana_cost().cloned())
            .expect("granted fixed block cost")
    }

    #[test]
    fn compiled_ability_prohibition_locks_recipients_and_expires() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source = create_land(&mut game, "Restriction source", alice);
        let own = create_creature(&mut game, "Own creature", alice);
        let existing = create_creature(&mut game, "Existing opponent creature", bob);
        let mut filter = ObjectFilter::creature();
        filter.controller = Some(PlayerFilter::Opponent);
        let mut ctx = ExecutionContext::new_default(source, alice);
        for ability in [StaticAbility::hexproof(), StaticAbility::shroud()] {
            let restriction = Effect::new(ApplyContinuousEffect::new(
                EffectTarget::Filter(filter.clone()),
                Modification::RemoveAbilityGeneric {
                    ability: Ability::static_ability(ability),
                    mode: ironsmith_core::AbilityLossMode::LoseAndCantHaveOrGain,
                },
                Until::EndOfTurn,
            ).lock_filter_at_resolution());
            execute_effect(&mut game, &restriction, &mut ctx).unwrap();
        }
        let later = create_creature(&mut game, "Later opponent creature", bob);
        for ability in [StaticAbility::hexproof(), StaticAbility::shroud()] {
            let grant = Effect::new(ApplyContinuousEffect::new(
                EffectTarget::Filter(ObjectFilter::creature()),
                Modification::AddAbility(ability), Until::Forever,
            ));
            execute_effect(&mut game, &grant, &mut ctx).unwrap();
        }
        let protected = |game: &GameState, id| game.current_abilities(id).unwrap().iter().filter(|ability|
            matches!(&ability.kind, AbilityKind::Static(a) if matches!(a.id(), crate::static_abilities::StaticAbilityId::Hexproof | crate::static_abilities::StaticAbilityId::Shroud))
        ).count();
        assert_eq!(protected(&game, own), 2);
        assert_eq!(protected(&game, existing), 0, "later grants must remain prohibited");
        assert_eq!(protected(&game, later), 2, "new creatures were not affected at resolution");
        game.effect_store.continuous_effects.cleanup_end_of_turn();
        assert_eq!(protected(&game, existing), 2, "prohibition expires at end of turn");
    }

    #[test]
    fn dynamic_block_tax_captures_x_and_applies_to_later_creatures() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source = create_creature(&mut game, "Tax Source", alice);
        let existing_blocker = create_creature(&mut game, "Existing Blocker", bob);
        let attacker = create_creature(&mut game, "Attacker", alice);
        let dynamic_x = Cost::dynamic_mana(ironsmith_core::DynamicManaCost::new(
            ManaCost::from_pips(vec![vec![ManaSymbol::X]]),
            None,
            None,
            None,
            ironsmith_core::DynamicManaDisplayHint::Default,
        ));
        let block_cost = StaticAbility::block_cost(
            ObjectFilter::source(),
            ObjectFilter::creature(),
            TotalCost::from_cost(dynamic_x),
            "This creature can't block unless its controller pays {X}",
        );
        let effect = Effect::new(ApplyContinuousEffect::new(
            EffectTarget::Filter(ObjectFilter::creature()),
            Modification::AddAbility(block_cost),
            Until::EndOfTurn,
        ));
        let mut ctx = ExecutionContext::new_default(source, alice).with_x(2);

        execute_effect(&mut game, &effect, &mut ctx).expect("register dynamic block tax");
        let later_blocker = create_creature(&mut game, "Later Blocker", bob);

        for blocker in [existing_blocker, later_blocker] {
            assert_eq!(
                fixed_block_cost_from_current_abilities(&game, blocker, attacker).pips(),
                &[vec![ManaSymbol::Generic(2)]],
                "X should be captured as two and the live filter should include later entrants"
            );
        }
    }

    #[test]
    fn temporary_creature_type_addition_keeps_and_then_restores_land_type() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = create_creature(&mut game, "Animator", alice);
        let land = create_land(&mut game, "Animated Land", alice);
        let mut ctx = ExecutionContext::new_default(source, alice);
        let effect = Effect::new(
            ApplyContinuousEffect::new(
                EffectTarget::Specific(land),
                Modification::AddCardTypes(vec![CardType::Creature]),
                Until::EndOfTurn,
            )
            .with_additional_modification(Modification::SetPowerToughness {
                power: Value::Fixed(3),
                toughness: Value::Fixed(3),
                sublayer: crate::continuous::PtSublayer::Setting,
            })
            .with_type_retention_surface(Some(ironsmith_core::TypeRetentionSurface::StillALand)),
        );

        execute_effect(&mut game, &effect, &mut ctx).expect("animate land");
        assert!(game.current_card_types(land).is_some_and(|types| {
            types.contains(&CardType::Land) && types.contains(&CardType::Creature)
        }));
        assert_eq!(game.current_power(land), Some(3));
        assert_eq!(game.current_toughness(land), Some(3));

        // The game loop performs end-of-turn cleanup before advancing the
        // turn. This focused test bypasses that loop, so invoke the same
        // continuous-effect cleanup explicitly.
        game.effect_store.continuous_effects.cleanup_end_of_turn();
        assert!(game.current_card_types(land).is_some_and(|types| {
            types.contains(&CardType::Land) && !types.contains(&CardType::Creature)
        }));
        assert_eq!(game.current_power(land), None);
        assert_eq!(game.current_toughness(land), None);
    }

    #[test]
    fn continuous_outcome_reports_the_active_resolution_set() {
        for amount in [0, 2] {
            for active in [false, true] {
                let mut game = setup_game();
                let alice = PlayerId::from_index(0);
                let bob = PlayerId::from_index(1);
                let source = create_land(&mut game, "Source", alice);
                let first = create_creature(&mut game, "First", alice);
                let second = create_creature(&mut game, "Second", alice);
                let opponent = create_creature(&mut game, "Opponent", bob);
                if active {
                    game.tap(source);
                }
                let mut ctx = ExecutionContext::new_default(source, alice)
                    .with_targets(vec![ResolvedTarget::Object(opponent)]);
                let effect = ApplyContinuousEffect::new_runtime(
                    EffectTarget::Filter(ObjectFilter::creature().controlled_by(PlayerFilter::You)),
                    RuntimeModification::ModifyPowerToughness {
                        power: Value::Fixed(amount),
                        toughness: Value::Fixed(amount),
                    },
                    Until::EndOfTurn,
                )
                .with_condition(crate::ConditionExpr::SourceIsTapped);
                let outcome = effect.execute(&mut game, &mut ctx).unwrap();
                let affected = outcome.affected_objects().unwrap_or_default();
                if active {
                    assert_eq!(affected.len(), 2);
                    assert!(affected.contains(&first) && affected.contains(&second));
                    assert!(!affected.contains(&opponent));
                } else {
                    assert!(affected.is_empty());
                }
            }
        }
    }

    #[test]
    fn conditional_continuous_effect_only_applies_while_condition_true() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);

        let source = create_creature(&mut game, "Source", alice);
        let target = create_creature(&mut game, "Target", alice);

        let mut ctx = ExecutionContext::new_default(source, alice);
        let effect = Effect::new(
            ApplyContinuousEffect::new_runtime(
                EffectTarget::Specific(target),
                RuntimeModification::ModifyPowerToughness {
                    power: Value::Fixed(2),
                    toughness: Value::Fixed(-2),
                },
                Until::ThisLeavesTheBattlefield,
            )
            .with_condition(crate::ConditionExpr::SourceIsTapped),
        );

        execute_effect(&mut game, &effect, &mut ctx).expect("execute conditional apply");

        // Condition false: source is untapped
        assert_eq!(game.calculated_power(target), Some(2));
        assert_eq!(game.calculated_toughness(target), Some(2));

        game.tap(source);
        assert_eq!(game.calculated_power(target), Some(4));
        assert_eq!(game.calculated_toughness(target), Some(0));

        game.untap(source);
        assert_eq!(game.calculated_power(target), Some(2));
        assert_eq!(game.calculated_toughness(target), Some(2));
    }

    #[test]
    fn copy_runtime_exception_overrides_name_and_adds_supertype() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);

        let copy_target = create_creature(&mut game, "Sarkhan", alice);
        let copied_dragon = create_creature(&mut game, "Dragon Stand-In", alice);

        let mut ctx = ExecutionContext::new_default(copy_target, alice);
        let effect = Effect::new(ApplyContinuousEffect::new_runtime(
            EffectTarget::Specific(copy_target),
            RuntimeModification::CopyOf {
                source: ChooseSpec::SpecificObject(copied_dragon),
                preserve_source_abilities: false,
                name_override: Some("Sarkhan, Soul Aflame".to_string()),
                name_override_surface: None,
                add_supertypes: vec![Supertype::Legendary],
                copy_exception_surface: None,
            },
            Until::EndOfTurn,
        ));

        execute_effect(&mut game, &effect, &mut ctx).expect("execute copy effect");

        let current = game
            .current_characteristics(copy_target)
            .expect("current characteristics");
        assert_eq!(current.name, "Sarkhan, Soul Aflame");
        assert!(current.supertypes.contains(&Supertype::Legendary));
        assert_eq!(current.power, Some(2));
        assert_eq!(current.toughness, Some(2));
    }

    #[test]
    fn copy_pt_exception_is_copiable_and_preserves_explicitly_granted_cda() {
        for grant_cda in [false, true] {
            let mut game = setup_game();
            let alice = PlayerId::from_index(0);
            let recipient = create_creature(&mut game, "Copy recipient", alice);
            let donor = create_creature(&mut game, "CDA donor", alice);
            game.object_mut(donor).unwrap().abilities_mut().push(Ability::static_ability(
                StaticAbility::characteristic_defining_pt(Value::Fixed(8), Value::Fixed(8)),
            ));
            let abilities = if grant_cda {
                vec![Ability::static_ability(StaticAbility::characteristic_defining_pt(
                    Value::Fixed(4), Value::Fixed(4),
                ))]
            } else { vec![] };
            let effect = Effect::new(ApplyContinuousEffect::new_runtime(
                EffectTarget::Specific(recipient),
                RuntimeModification::CopyOfWithAbilities {
                    source: ChooseSpec::SpecificObject(donor), preserve_source_abilities: false,
                    name_override: None, name_override_surface: None, add_supertypes: vec![],
                    copy_exception_surface: None, abilities,
                },
                Until::EndOfTurn,
            ).with_additional_modification(Modification::SetPowerToughness {
                power: Value::Fixed(1), toughness: Value::Fixed(1),
                sublayer: crate::continuous::PtSublayer::Setting,
            }).resolve_set_pt_values_at_resolution());
            let mut ctx = ExecutionContext::new_default(recipient, alice);
            execute_effect(&mut game, &effect, &mut ctx).unwrap();
            let expected = if grant_cda { 4 } else { 1 };
            assert_eq!(game.calculated_power(recipient), Some(expected));
            assert_eq!(game.current_abilities(recipient).unwrap().len(), usize::from(grant_cda));

            let copy = crate::effects::CreateTokenCopyEffect::one(ChooseSpec::SpecificObject(recipient));
            let outcome = copy.execute(&mut game, &mut ctx).unwrap();
            let crate::effect::OutcomeValue::Objects(ids) = outcome.value else { panic!("copy token"); };
            assert_eq!(game.calculated_power(ids[0]), Some(expected));
            assert_eq!(game.object(ids[0]).unwrap().base_power, Some(crate::card::PtValue::Fixed(1)));
            game.effect_store.continuous_effects.cleanup_end_of_turn();
            assert_eq!(game.calculated_power(recipient), Some(2));
            assert_eq!(game.calculated_power(ids[0]), Some(expected));
            assert_eq!(game.calculated_power(donor), Some(8));
        }
    }

    #[test]
    fn sacrificed_continuous_copy_source_persists_snapshot_backed_values() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let copy_target = create_creature(&mut game, "Dane", alice);
        let sacrificed = create_creature(&mut game, "Battlefield Form", alice);
        let snapshot = ObjectSnapshot::from_object_with_calculated_characteristics(
            game.object(sacrificed).expect("sacrifice source exists"),
            &game,
        );
        let graveyard_id = game
            .move_object(
                sacrificed,
                Zone::Graveyard,
                crate::events::EventCause::effect(),
            )
            .expect("sacrifice source moves");
        game.object_mut(graveyard_id)
            .expect("moved card exists")
            .name = "Graveyard Form".into();

        let mut ctx = ExecutionContext::new_default(copy_target, alice);
        ctx.set_tagged_objects("sacrifice_cost_0", vec![snapshot]);
        let source = ChooseSpec::Tagged(TagKey::from("sacrifice_cost_0")).with_surface_hint(
            ChooseSpecSurfaceHint::SacrificedObject(SacrificedObjectKind::Creature),
        );
        let effect = Effect::new(ApplyContinuousEffect::new_runtime(
            EffectTarget::Specific(copy_target),
            RuntimeModification::CopyOf {
                source,
                preserve_source_abilities: true,
                name_override: None,
                name_override_surface: None,
                add_supertypes: Vec::new(),
                copy_exception_surface: None,
            },
            Until::EndOfTurn,
        ));

        execute_effect(&mut game, &effect, &mut ctx).expect("apply snapshot-backed copy");
        assert_eq!(
            game.current_characteristics(copy_target)
                .expect("copied characteristics")
                .name,
            "Battlefield Form"
        );
    }

    #[test]
    fn all_or_nothing_control_batch_rejects_a_departed_participant_before_any_write() {
        let mut game = setup_game();
        let a = PlayerId(0);
        let b = PlayerId(1);
        let first = create_creature(&mut game, "Still here", a);
        let second = create_creature(&mut game, "Departed", b);
        game.move_object_by_effect(second, Zone::Hand).unwrap();
        let mut ctx = ExecutionContext::new_default(first, a);
        let count = game.effect_store.continuous_effects.effects().len();
        let output = commit_control_assignments(&mut game, &mut ctx, &[(first, b), (second, a)],
            ControlAssignmentPolicy::AllOrNothing).unwrap();
        assert_eq!(output[0].status, crate::effect::OutcomeStatus::TargetInvalid);
        assert_eq!(game.current_controller(first), Some(a));
        assert_eq!(game.effect_store.continuous_effects.effects().len(), count);
        assert!(ctx.created_continuous_effects.is_empty());
    }

    #[test]
    fn coordinated_control_assignments_publish_each_transition_once_with_prechange_snapshots() {
        let mut game = setup_game();
        let a = PlayerId(0);
        let b = PlayerId(1);
        let first = create_creature(&mut game, "First control subject", a);
        let second = create_creature(&mut game, "Second control subject", b);
        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, a);
        game.establish_control_transition_boundary().unwrap();
        let start = game.effect_store.pending_trigger_events.len();
        let results = commit_control_assignments(&mut game, &mut ctx, &[(first, b), (second, a)], ControlAssignmentPolicy::AllOrNothing).unwrap();
        assert_eq!(results.len(), 2);
        assert_eq!(game.current_controller(first), Some(b));
        assert_eq!(game.current_controller(second), Some(a));
        let events = game.remove_pending_trigger_events_matching_from(start,
            |event| event.kind() == crate::events::EventKind::ControlChanged);
        assert_eq!(events.len(), 2);
        for event in events {
            let event = event.downcast::<crate::events::ControlChangedEvent>().unwrap();
            let old = if event.permanent == first { a } else { b };
            assert_eq!(event.previous_controller, old);
            assert_eq!(event.previous_snapshot.as_ref().unwrap().controller, old);
            assert_eq!(event.snapshot.as_ref().unwrap().controller, event.new_controller);
        }
        assert_eq!(ctx.created_continuous_effects.len(), 2);
    }

    #[test]
    fn change_controller_continuous_effect_breaks_soulbond_pair() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let paired_a = create_creature(&mut game, "Soulbond A", alice);
        let paired_b = create_creature(&mut game, "Soulbond B", alice);
        game.set_soulbond_pair(paired_a, paired_b);
        assert_eq!(game.soulbond_partner(paired_a), Some(paired_b));

        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, bob);
        let effect = Effect::new(ApplyContinuousEffect::new(
            EffectTarget::Specific(paired_a),
            Modification::ChangeController(bob),
            Until::EndOfTurn,
        ));

        execute_effect(&mut game, &effect, &mut ctx).expect("execute control change");

        assert_eq!(game.soulbond_partner(paired_a), None);
        assert_eq!(game.soulbond_partner(paired_b), None);
        assert!(
            game.is_summoning_sick(paired_a),
            "a creature becomes summoning sick when its controller changes"
        );
    }

    #[test]
    fn multiplayer_800_4b_cannot_give_control_to_player_who_left() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into(), "Charlie".into()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let target = create_creature(&mut game, "Control Target", bob);
        game.player_mut(alice).expect("Alice").has_left_game = true;
        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, bob);
        let effect = Effect::new(ApplyContinuousEffect::new(
            EffectTarget::Specific(target),
            Modification::ChangeController(alice),
            Until::Forever,
        ));

        execute_effect(&mut game, &effect, &mut ctx)
            .expect("control instruction should be skipped");

        assert_eq!(game.current_controller(target), Some(bob));
    }

    #[test]
    fn seat_relative_control_uses_the_nearest_in_game_player_to_your_right() {
        let mut game = GameState::new(
            vec![
                "Alice".into(),
                "Bob".into(),
                "Charlie".into(),
                "Dana".into(),
            ],
            20,
        );
        let alice = PlayerId::from_index(0);
        let charlie = PlayerId::from_index(2);
        let dana = PlayerId::from_index(3);
        let target = create_creature(&mut game, "Passing Artifact", alice);
        game.player_mut(dana).expect("Dana").has_left_game = true;
        let mut ctx = ExecutionContext::new_default(target, alice);
        let effect = Effect::new(ApplyContinuousEffect::new_runtime(
            EffectTarget::Specific(target),
            RuntimeModification::ChangeControllerToPlayer(PlayerFilter::PlayerToYourRight),
            Until::Forever,
        ));

        execute_effect(&mut game, &effect, &mut ctx).expect("pass control to the right");

        assert_eq!(
            game.current_controller(target),
            Some(charlie),
            "the rightward seat walk should skip a player who left the game"
        );
    }

    #[test]
    fn change_controller_until_next_turn_end_survives_controller_next_turn() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        game.turn.active_player = bob;
        let source = create_creature(&mut game, "Source", alice);
        let target = create_creature(&mut game, "Target", bob);
        let mut ctx = ExecutionContext::new_default(source, alice);
        let effect = Effect::new(ApplyContinuousEffect::new(
            EffectTarget::Specific(target),
            Modification::ChangeController(alice),
            Until::YourNextTurnEnd,
        ));

        execute_effect(&mut game, &effect, &mut ctx).expect("execute control change");
        assert_eq!(game.current_controller(target), Some(alice));

        game.next_turn();
        assert_eq!(game.turn.active_player, alice);
        assert_eq!(game.current_controller(target), Some(alice));
        game.remove_summoning_sickness(target);

        game.next_turn();
        assert_eq!(game.current_controller(target), Some(bob));
        assert!(
            !game.is_summoning_sick(target),
            "the returning controller controls it from the beginning of their new turn"
        );
    }

    #[test]
    fn tagged_same_name_filter_locks_targets_using_execution_context_tags() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();

        let target = create_creature(&mut game, "Bear", alice);
        let same_name_other = create_creature(&mut game, "Bear", alice);
        let different_name = create_creature(&mut game, "Wolf", alice);

        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![ResolvedTarget::Object(target)]);
        let target_snapshot = ObjectSnapshot::from_object(game.object(target).unwrap(), &game);
        ctx.set_tagged_objects(TagKey::from("marked"), vec![target_snapshot]);

        let mut filter = ObjectFilter::creature();
        filter.tagged_constraints.push(TaggedObjectConstraint {
            tag: TagKey::from("marked"),
            relation: TaggedOpbjectRelation::SameNameAsTagged,
        });
        filter.tagged_constraints.push(TaggedObjectConstraint {
            tag: TagKey::from("marked"),
            relation: TaggedOpbjectRelation::IsNotTaggedObject,
        });

        let apply = ApplyContinuousEffect::new_runtime(
            EffectTarget::Filter(filter),
            RuntimeModification::ModifyPowerToughness {
                power: Value::Fixed(-2),
                toughness: Value::Fixed(-2),
            },
            Until::EndOfTurn,
        );

        execute_effect(&mut game, &Effect::new(apply), &mut ctx).unwrap();

        let effects = game.effect_store.continuous_effects.effects_sorted();
        assert_eq!(effects.len(), 1);
        match &effects[0].source_type {
            EffectSourceType::Resolution { locked_targets } => {
                assert!(locked_targets.contains(&same_name_other));
                assert!(!locked_targets.contains(&target));
                assert!(!locked_targets.contains(&different_name));
            }
            _ => panic!("expected resolution-locked effect for tagged filter"),
        }
    }

    #[test]
    fn control_effect_with_no_recipients_does_not_register_a_duration() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source = create_creature(&mut game, "Control source", alice);
        let bystander = create_creature(&mut game, "Nonblocking creature", bob);
        let mut filter = ObjectFilter::creature().in_zone(Zone::Battlefield);
        filter.blocking = true;
        let effect = Effect::new(ApplyContinuousEffect::with_spec(
            ChooseSpec::Object(filter),
            Modification::ChangeController(alice),
            Until::YouStopControllingThis,
        ));
        let mut ctx = ExecutionContext::new_default(source, alice);

        for _ in 0..2 {
            execute_effect(&mut game, &effect, &mut ctx).expect("empty resolution");
        }

        assert!(game.effect_store.continuous_effects.effects().is_empty());
        assert_eq!(game.current_controller(bystander), Some(bob));
    }

    #[test]
    fn nested_any_of_tagged_filter_locks_the_full_resolution_set() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        let first = create_creature(&mut game, "First Marked", alice);
        let second = create_creature(&mut game, "Second Marked", alice);
        let ambient_target = create_creature(&mut game, "Ambient Target", alice);

        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![ResolvedTarget::Object(ambient_target)]);
        ctx.set_tagged_objects(
            "marked",
            [first, second]
                .into_iter()
                .map(|id| ObjectSnapshot::from_object(game.object(id).unwrap(), &game))
                .collect(),
        );

        let constraint = TaggedObjectConstraint {
            tag: TagKey::from("marked"),
            relation: TaggedOpbjectRelation::IsTaggedObject,
        };
        let mut creature_arm = ObjectFilter::creature();
        creature_arm.tagged_constraints.push(constraint.clone());
        let mut equipment_arm = ObjectFilter::default().with_subtype(Subtype::Equipment);
        equipment_arm.tagged_constraints.push(constraint);
        let filter = ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
            zone: Some(Zone::Battlefield),
            any_of: vec![creature_arm, equipment_arm],
            ..Default::default()
        });
        assert!(object_filter_uses_context_tag(&filter));

        let mut apply = ApplyContinuousEffect::new_runtime(
            EffectTarget::Filter(filter.clone()),
            RuntimeModification::ModifyPowerToughness {
                power: Value::Fixed(1),
                toughness: Value::Fixed(1),
            },
            Until::EndOfTurn,
        );
        apply.target_spec = Some(ChooseSpec::Object(filter));
        execute_effect(&mut game, &Effect::new(apply), &mut ctx).unwrap();

        let effects = game.effect_store.continuous_effects.effects_sorted();
        assert_eq!(effects.len(), 1);
        let EffectSourceType::Resolution { locked_targets } = &effects[0].source_type else {
            panic!(
                "nested tagged union must lock at resolution: {:#?}",
                effects[0]
            );
        };
        assert_eq!(locked_targets.len(), 2, "{locked_targets:#?}");
        assert!(locked_targets.contains(&first), "{locked_targets:#?}");
        assert!(locked_targets.contains(&second), "{locked_targets:#?}");
        assert!(
            !locked_targets.contains(&ambient_target),
            "{locked_targets:#?}"
        );
    }

    #[test]
    fn ordinary_any_of_filter_does_not_claim_a_context_tag_dependency() {
        let filter = ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
            any_of: vec![
                ObjectFilter::creature(),
                ObjectFilter::default().with_subtype(Subtype::Equipment),
            ],
            ..Default::default()
        });

        assert!(!object_filter_uses_context_tag(&filter));
    }

    #[test]
    fn double_power_uses_negative_power_at_resolution() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);

        let source = create_creature(&mut game, "Source", alice);
        let target = create_creature(&mut game, "Target", alice);
        game.effect_store.continuous_effects.add_effect(
            ContinuousEffect::new(
                source,
                alice,
                EffectTarget::Specific(target),
                Modification::ModifyPower(-5),
            )
            .until(Until::EndOfTurn),
        );
        assert_eq!(game.calculated_power(target), Some(-3));

        let mut ctx = ExecutionContext::new_default(source, alice);
        let effect = Effect::new(
            ApplyContinuousEffect::new_runtime(
                EffectTarget::Specific(target),
                RuntimeModification::ModifyPowerToughness {
                    power: Value::PowerOf(Box::new(ChooseSpec::SpecificObject(target))),
                    toughness: Value::Fixed(0),
                },
                Until::EndOfTurn,
            )
            .require_creature_target(),
        );

        execute_effect(&mut game, &effect, &mut ctx).expect("execute double power");

        assert_eq!(
            game.calculated_power(target),
            Some(-6),
            "doubling negative power should add the current negative value again"
        );
    }

    #[test]
    fn triple_power_uses_negative_power_at_resolution() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);

        let source = create_creature(&mut game, "Source", alice);
        let target = create_creature(&mut game, "Target", alice);
        game.effect_store.continuous_effects.add_effect(
            ContinuousEffect::new(
                source,
                alice,
                EffectTarget::Specific(target),
                Modification::ModifyPower(-5),
            )
            .until(Until::EndOfTurn),
        );
        assert_eq!(game.calculated_power(target), Some(-3));

        let mut ctx = ExecutionContext::new_default(source, alice);
        let effect = Effect::new(
            ApplyContinuousEffect::new_runtime(
                EffectTarget::Specific(target),
                RuntimeModification::ModifyPowerToughness {
                    power: Value::Scaled(
                        Box::new(Value::PowerOf(Box::new(ChooseSpec::SpecificObject(target)))),
                        2,
                    ),
                    toughness: Value::Fixed(0),
                },
                Until::EndOfTurn,
            )
            .require_creature_target(),
        );

        execute_effect(&mut game, &effect, &mut ctx).expect("execute triple power");

        assert_eq!(
            game.calculated_power(target),
            Some(-9),
            "tripling negative power should add twice the current negative value"
        );
    }

    #[test]
    fn remove_this_ability_removes_resolving_activated_ability_only() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = create_creature(&mut game, "Licid Stand-In", alice);
        game.object_mut(source)
            .expect("source exists")
            .abilities_mut()
            .push(Ability {
                kind: AbilityKind::Activated(ActivatedAbility {
                    keyword: None,
                    mana_cost: TotalCost::default(),
                    effects: crate::resolution::ResolutionProgram::from_effects(vec![]),
                    choices: vec![],
                    timing: ActivationTiming::AnyTime,
                    additional_restrictions: vec![],
                    activation_restrictions: vec![],
                    mana_output: None,
                    activation_condition: None,
                    mana_usage_restrictions: vec![],
                    is_loyalty_ability: false,
                }),
                designations: Default::default(),
                functional_zones: vec![Zone::Battlefield],
            });
        let ability_index = game
            .object(source)
            .unwrap()
            .abilities
            .iter()
            .position(|ability| matches!(ability.kind, AbilityKind::Activated(_)))
            .expect("activated ability exists");

        let mut ctx =
            ExecutionContext::new_default(source, alice).with_ability_index(ability_index);
        let effect = Effect::new(ApplyContinuousEffect::new_runtime(
            EffectTarget::Specific(source),
            RuntimeModification::RemoveThisAbility,
            Until::Forever,
        ));

        execute_effect(&mut game, &effect, &mut ctx).expect("remove this ability");

        let current = game.current_abilities(source).expect("source abilities");
        assert!(
            current
                .iter()
                .all(|ability| !matches!(ability.kind, AbilityKind::Activated(_))),
            "the resolving activated ability should be absent from current characteristics"
        );
    }

    fn execute_latched_control(
        game: &mut GameState,
        source: ObjectId,
        controller: PlayerId,
        target: ObjectId,
        predicate: ironsmith_core::ContinuousDurationPredicate,
    ) {
        let effect = Effect::new(ApplyContinuousEffect::with_spec(
            ChooseSpec::target(ChooseSpec::creature()),
            Modification::ChangeController(controller),
            Until::ForAsLongAs(predicate),
        ));
        let mut ctx = ExecutionContext::new_default(source, controller)
            .with_targets(vec![ResolvedTarget::Object(target)]);
        execute_effect(game, &effect, &mut ctx).expect("latched control effect resolves");
    }

    #[test]
    fn u079_latched_duration_that_is_false_at_creation_starts_no_effect() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source = create_creature(&mut game, "Duration Source", alice);
        let target = create_creature(&mut game, "Duration Target", bob);

        execute_latched_control(
            &mut game,
            source,
            alice,
            target,
            ironsmith_core::ContinuousDurationPredicate::affected_object_has_counter(
                CounterType::Shield,
            ),
        );

        assert_eq!(game.current_controller(target), Some(bob));
        assert!(
            game.effect_store.continuous_effects.effects().is_empty(),
            "CR 611.2b: a false initial duration must create no effect"
        );
    }

    #[test]
    fn u079_counter_and_monarch_durations_expire_once_and_never_restart() {
        use ironsmith_core::{
            ContinuousDurationObject as ObjectRef, ContinuousDurationPlayer as PlayerRef,
            ContinuousDurationPredicate as Predicate,
        };

        let mut counter_game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source = create_creature(&mut counter_game, "Counter Source", alice);
        let target = create_creature(&mut counter_game, "Counter Target", bob);
        counter_game
            .object_mut(target)
            .unwrap()
            .counters
            .insert(CounterType::Shield, 1);
        execute_latched_control(
            &mut counter_game,
            source,
            alice,
            target,
            Predicate::affected_object_has_counter(CounterType::Shield),
        );
        let (effect_id, timestamp) = {
            let effect = &counter_game.effect_store.continuous_effects.effects()[0];
            (effect.id, effect.timestamp)
        };
        assert_eq!(counter_game.current_controller(target), Some(alice));
        counter_game
            .object_mut(target)
            .unwrap()
            .counters
            .remove(&CounterType::Shield);
        assert_eq!(counter_game.current_controller(target), Some(bob));
        counter_game
            .object_mut(target)
            .unwrap()
            .counters
            .insert(CounterType::Shield, 1);
        assert_eq!(counter_game.current_controller(target), Some(bob));
        let effect = &counter_game.effect_store.continuous_effects.effects()[0];
        assert_eq!((effect.id, effect.timestamp), (effect_id, timestamp));

        let mut monarch_game = setup_game();
        let source = create_creature(&mut monarch_game, "Monarch Source", alice);
        let target = create_creature(&mut monarch_game, "Monarch Target", bob);
        monarch_game
            .set_monarch(Some(bob))
            .expect("checked designation/departure fixture");
        execute_latched_control(
            &mut monarch_game,
            source,
            alice,
            target,
            Predicate::PlayerIsMonarch(PlayerRef::ControllerOf(ObjectRef::AffectedObject)),
        );
        assert_eq!(monarch_game.current_controller(target), Some(alice));
        monarch_game
            .set_monarch(Some(alice))
            .expect("checked designation/departure fixture");
        assert_eq!(monarch_game.current_controller(target), Some(bob));
        monarch_game
            .set_monarch(Some(bob))
            .expect("checked designation/departure fixture");
        assert_eq!(monarch_game.current_controller(target), Some(bob));
    }

    #[test]
    fn u079_tagged_attachment_duration_latches_and_preserves_separate_identity() {
        use ironsmith_core::{
            ContinuousDurationObject as ObjectRef, ContinuousDurationPredicate as Predicate,
        };

        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source = create_creature(&mut game, "Attachment Trigger Source", alice);
        let target = create_creature(&mut game, "Attachment Host", bob);
        let aura_card = CardBuilder::new(CardId::from_raw(97_901), "Duration Aura")
            .card_types(vec![CardType::Enchantment])
            .subtypes(vec![Subtype::Aura])
            .build();
        let aura = game.create_object_from_card(&aura_card, alice, Zone::Battlefield);
        assert!(
            game.attach_object_to_target(aura, crate::object::AttachmentTarget::Object(target))
        );
        let aura_snapshot = ObjectSnapshot::from_object(game.object(aura).unwrap(), &game);

        let effect = Effect::new(ApplyContinuousEffect::with_spec(
            ChooseSpec::target(ChooseSpec::creature()),
            Modification::ChangeController(alice),
            Until::ForAsLongAs(Predicate::ObjectAttachedTo {
                attachment: ObjectRef::Tagged(TagKey::from("triggering")),
                attached_to: ObjectRef::AffectedObject,
            }),
        ));
        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![ResolvedTarget::Object(target)]);
        ctx.set_tagged_objects("triggering", vec![aura_snapshot]);
        execute_effect(&mut game, &effect, &mut ctx).expect("attachment duration resolves");
        assert_eq!(game.current_controller(target), Some(alice));

        assert!(game.detach_object_from_current_target(aura));
        assert_eq!(game.current_controller(target), Some(bob));
        assert!(
            game.attach_object_to_target(aura, crate::object::AttachmentTarget::Object(target))
        );
        assert_eq!(game.current_controller(target), Some(bob));
    }

    #[test]
    fn u079_composite_power_duration_uses_current_characteristics_and_latches() {
        use ironsmith_core::{
            ContinuousDurationObject as ObjectRef, ContinuousDurationPredicate as Predicate,
        };

        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source = create_creature(&mut game, "Power Source", alice);
        let target = create_creature(&mut game, "Power Target", bob);
        game.tap(source);
        execute_latched_control(
            &mut game,
            source,
            alice,
            target,
            Predicate::all([
                Predicate::ObjectTapped(ObjectRef::Source),
                Predicate::ObjectPowerAtMostObject {
                    lesser: ObjectRef::AffectedObject,
                    greater: ObjectRef::Source,
                },
            ]),
        );
        assert_eq!(game.current_controller(target), Some(alice));

        game.effect_store
            .continuous_effects
            .add_effect(ContinuousEffect::new(
                source,
                bob,
                EffectTarget::Specific(target),
                Modification::ModifyPowerToughness {
                    power: 2,
                    toughness: 0,
                },
            ));
        assert_eq!(game.calculated_power(target), Some(4));
        assert_eq!(game.current_controller(target), Some(bob));

        game.effect_store
            .continuous_effects
            .add_effect(ContinuousEffect::new(
                source,
                bob,
                EffectTarget::Specific(source),
                Modification::ModifyPowerToughness {
                    power: 3,
                    toughness: 0,
                },
            ));
        assert!(game.calculated_power(source).unwrap() > game.calculated_power(target).unwrap());
        assert_eq!(game.current_controller(target), Some(bob));
    }

    #[test]
    fn compound_source_control_and_tapped_duration_expires_when_source_changes_controller() {
        use ironsmith_core::{
            ContinuousDurationObject as ObjectRef, ContinuousDurationPlayer as PlayerRef,
            ContinuousDurationPredicate as Predicate,
        };

        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source = create_creature(&mut game, "Compound Duration Source", alice);
        let target = create_creature(&mut game, "Compound Duration Target", bob);
        game.tap(source);

        execute_latched_control(
            &mut game,
            source,
            alice,
            target,
            Predicate::all([
                Predicate::ObjectControlledBy {
                    object: ObjectRef::Source,
                    player: PlayerRef::EffectController,
                },
                Predicate::ObjectTapped(ObjectRef::Source),
            ]),
        );
        assert_eq!(game.current_controller(target), Some(alice));

        game.effect_store
            .continuous_effects
            .add_effect(ContinuousEffect::new(
                source,
                bob,
                EffectTarget::Specific(source),
                Modification::ChangeController(bob),
            ));
        assert_eq!(game.current_controller(source), Some(bob));
        assert_eq!(game.current_controller(target), Some(bob));
    }

    #[test]
    fn u079_phased_out_tracked_object_expires_duration_before_it_phases_in() {
        use ironsmith_core::{
            ContinuousDurationObject as ObjectRef, ContinuousDurationPredicate as Predicate,
        };

        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source = create_creature(&mut game, "Phasing Source", alice);
        let target = create_creature(&mut game, "Phasing Target", bob);
        execute_latched_control(
            &mut game,
            source,
            alice,
            target,
            Predicate::ObjectOnBattlefield(ObjectRef::AffectedObject),
        );
        assert_eq!(game.current_controller(target), Some(alice));
        game.phase_out(target);
        assert_eq!(game.current_controller(target), Some(bob));
        game.phase_in(target);
        assert_eq!(game.current_controller(target), Some(bob));
    }

    #[test]
    fn u079_cloned_duration_payload_materializes_independent_affected_objects() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source = create_creature(&mut game, "Copied Ability Source", alice);
        let first = create_creature(&mut game, "First Target", bob);
        let second = create_creature(&mut game, "Second Target", bob);
        for target in [first, second] {
            game.object_mut(target)
                .unwrap()
                .counters
                .insert(CounterType::Shield, 1);
        }
        let copied_effect = Effect::new(ApplyContinuousEffect::with_spec(
            ChooseSpec::target(ChooseSpec::creature()),
            Modification::ChangeController(alice),
            Until::ForAsLongAs(
                ironsmith_core::ContinuousDurationPredicate::affected_object_has_counter(
                    CounterType::Shield,
                ),
            ),
        ));
        for target in [first, second] {
            let mut ctx = ExecutionContext::new_default(source, alice)
                .with_targets(vec![ResolvedTarget::Object(target)]);
            execute_effect(&mut game, &copied_effect.clone(), &mut ctx)
                .expect("each copied duration resolves independently");
        }
        game.object_mut(first)
            .unwrap()
            .counters
            .remove(&CounterType::Shield);
        assert_eq!(game.current_controller(first), Some(bob));
        assert_eq!(game.current_controller(second), Some(alice));
    }
}

#[cfg(test)]
mod granted_capture_import_policy_tests {
    use super::*;
    #[test]
    fn locally_produced_cast_tag_is_not_imported_from_identically_named_parent() {
        let player=PlayerId(0);let mut game=GameState::new(vec!["A".into(),"B".into()],20);
        let card=crate::card::CardBuilder::new(crate::CardId::new(),"Parent referent")
            .card_types(vec![crate::CardType::Creature]).build();
        let parent=game.create_object_from_card(&card,player,Zone::Exile);
        let snapshot=crate::snapshot::ObjectSnapshot::from_object(game.object(parent).unwrap(),&game);
        let mut ctx=ExecutionContext::new_default(parent,player);ctx.set_tagged_objects("shared",vec![snapshot]);
        for imported in [false,true] {
            let mut program=crate::resolution::ResolutionProgram::from_effects(vec![
                crate::effect::Effect::new(crate::effects::TargetOnlyEffect::new(ChooseSpec::SpecificObject(parent))).tag_all("shared"),
                crate::effect::Effect::new(crate::effects::CastTaggedEffect::new("shared",PlayerFilter::You).as_copy()),
            ]);
            if imported {program.object_reference_imports.push(crate::tag::TagKey::from("shared"));}
            let granted=crate::ability::Ability::triggered(crate::triggers::Trigger::this_attacks(),program);
            let Modification::AddAbilityGeneric(granted)=capture_granted_cast_object_references(Modification::AddAbilityGeneric(granted),&ctx) else {panic!("grant")};
            let crate::ability::AbilityKind::Triggered(triggered)=granted.kind else {panic!("trigger")};
            assert_eq!(!triggered.effects.captured_object_references.is_empty(),imported,
                "runtime must follow typed free-import metadata, never scan a local body for matching parent tag names");
        }
    }
}

#[cfg(test)]
mod current_identity_grant_predicate_tests {
    use super::*;
    use crate::target::ObjectFilter;
    #[test]
    fn frozen_current_identity_condition_hides_and_restores_without_following_reentry(){
        let player=PlayerId(0);let mut game=GameState::new(vec!["A".into(),"B".into()],20);
        let card=crate::card::CardBuilder::new(crate::CardId::new(),"Current identity witness").card_types(vec![crate::CardType::Sorcery]).build();let id=game.create_object_from_card(&card,player,Zone::Exile);let stable=game.object(id).unwrap().stable_id;
        let identity=crate::ability::Ability::static_ability(crate::static_abilities::StaticAbility::from_model(crate::static_abilities::CompiledStaticAbility::custom_keyword_identity("Witness")));game.object_mut(id).unwrap().abilities_mut().push(identity.clone());
        let snapshot=crate::snapshot::ObjectSnapshot::from_object(game.object(id).unwrap(),&game);let mut ctx=ExecutionContext::new_default(id,player);ctx.set_tagged_objects("linked_card",vec![snapshot]);
        let mut filter=ObjectFilter::default();filter.match_current_state=true;filter.ability_markers.push("custom keyword:Witness".into());
        let bound=materialize_runtime_condition(&crate::ConditionExpr::TaggedObjectMatches(crate::tag::TagKey::from("linked_card"),filter),&game,&ctx).unwrap();
        assert!(crate::condition_eval::evaluate_condition_resolution(&game,&bound,&ctx).unwrap());
        game.object_mut(id).unwrap().abilities_mut().clear();assert!(!crate::condition_eval::evaluate_condition_resolution(&game,&bound,&ctx).unwrap());
        game.object_mut(id).unwrap().abilities_mut().push(identity);assert!(crate::condition_eval::evaluate_condition_resolution(&game,&bound,&ctx).unwrap());
        let hand=game.move_object_by_effect(id,Zone::Hand).unwrap();let exile=game.move_object_by_effect(hand,Zone::Exile).unwrap();assert_ne!(exile,id);assert_eq!(game.find_object_by_stable_id(stable),Some(exile));
        assert!(!crate::condition_eval::evaluate_condition_resolution(&game,&bound,&ctx).unwrap(),"new incarnation cannot satisfy frozen reference even if keyword is printed on it");
    }
}
