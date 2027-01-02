//! Create token copy effect implementation.

use crate::ability::Ability;
use crate::card::PtValue;
use crate::combat_state::AttackTarget;
use crate::effects::composition::scoped_choice::{select_typed_option, SingleChoicePolicy};
use crate::effect::EffectOutcome;
use crate::effects::EffectExecutor;
use crate::effects::helpers::{ resolve_player_filter, resolve_value};
use crate::effects::{ExecutionContext, ExecutionError};
use crate::game_state::GameState;
use crate::ids::{ObjectId, PlayerId};
use crate::object::{CounterType, Object};
use crate::snapshot::ObjectSnapshot;
use crate::static_abilities::StaticAbility;
use crate::target::ChooseSpec;
use crate::types::CardType;
use crate::zone::Zone;

use super::lifecycle::{
    TokenCleanupOptions, TokenEntryOptions, apply_token_battlefield_entry_with_outputs,
    create_replacement_additional_tokens, schedule_token_cleanup_with_outputs,
};

/// Effect that creates a token copy of a permanent.
///
/// # Fields
///
/// * `target` - Which permanent to copy
/// * `count` - How many copies to create
/// * `controller` - Who controls the tokens
/// * `enters_tapped` - Whether the copy enters tapped
/// * `has_haste` - Whether the copy has haste
/// * `enters_attacking` - Whether the copy enters attacking
/// * `attack_target_mode` - Optional custom attack-target selection when attacking
/// * `exile_at_end_of_combat` - Whether to exile at end of combat
///
/// # Example
///
/// ```ignore
/// // Create a token copy of target creature
/// let effect = CreateTokenCopyEffect::one(ChooseSpec::creature());
///
/// // Create a copy with haste that's exiled at end of combat (Kiki-Jiki style)
/// let effect = CreateTokenCopyEffect::kiki_jiki_style(ChooseSpec::creature());
/// ```
pub type CopyPtAdjustment = ironsmith_core::CopyPtAdjustment;
pub type CopyAttackTargetMode = ironsmith_core::CopyAttackTargetMode;
pub type TokenCopyReferenceSurface = ironsmith_core::TokenCopyReferenceSurface;
pub type CreateTokenCopyEffect = ironsmith_core::CreateTokenCopyEffect<StaticAbility>;

/// The authored PlayerOrPlaneswalkerControlledBy mode excludes battles.
/// Unqualified "attacking" uses combat::choose_enters_attacking_target instead.
pub(super) fn attack_targets_for_player(
    game: &GameState,
    player_id: PlayerId,
) -> Vec<AttackTarget> {
    let mut targets = Vec::new();
    if game
        .player(player_id)
        .is_some_and(|player| player.is_in_game())
    {
        targets.push(AttackTarget::Player(player_id));
    }

    for &object_id in &game.battlefield {
        if game.is_phased_out(object_id) {
            continue;
        }
        if let Some(object) = game.object(object_id) {
            if game.controller_of(object) == player_id
                && game.current_has_card_type(object_id, CardType::Planeswalker)
            {
                targets.push(AttackTarget::Planeswalker(object_id));
            }
        }
    }

    targets
}

pub(super) fn choose_attack_target(
    game: &GameState,
    ctx: &mut ExecutionContext,
    player_id: PlayerId,
    targets: &[AttackTarget],
) -> Option<AttackTarget> {
    if targets.len() == 1 {
        return Some(targets[0].clone());
    }

    let player_name = game
        .player(player_id)
        .map(|player| player.name.to_string())
        .unwrap_or_else(|| "that player".to_string());
    let options: Vec<_> = targets
        .iter()
        .map(|target| {
            let description = match target {
                AttackTarget::Player(_) => format!("Attack {player_name}"),
                AttackTarget::Planeswalker(planeswalker_id) => {
                    let walker_name = game
                        .object(*planeswalker_id)
                        .map(|object| object.name.to_string())
                        .unwrap_or_else(|| "a planeswalker".to_string());
                    format!("Attack {walker_name} controlled by {player_name}")
                }
                AttackTarget::Battle(battle_id) => {
                    let battle_name = game
                        .object(*battle_id)
                        .map(|object| object.name.to_string())
                        .unwrap_or_else(|| "a battle".to_string());
                    format!("Attack {battle_name} protected by {player_name}")
                }
                AttackTarget::Nothing { .. } => "Attack nothing".to_string(),
            };
            (target.clone(), description)
        })
        .collect();
    select_typed_option(
        game,
        ctx,
        ctx.controller,
        &format!("Choose attack target for token copy attacking {player_name}"),
        &options,
        SingleChoicePolicy::First,
    )
    .expect("first-option policy cannot fail")
}

fn ability_is_soulbond_pairing(ability: &Ability) -> bool {
    let crate::ability::AbilityKind::Triggered(triggered) = &ability.kind else {
        return false;
    };
    triggered.effects.all_effects().into_iter().any(|effect| {
        effect
            .downcast_ref::<crate::effects::SoulbondPairEffect>()
            .is_some_and(|pair| !pair.descriptive)
    })
}

fn build_token_copy_object(
    effect: &CreateTokenCopyEffect,
    id: ObjectId,
    controller_id: PlayerId,
    target_object: Option<&Object>,
    copy_snapshot: Option<&ObjectSnapshot>,
    resolved_target_id: ObjectId,
    half_power: i32,
    half_toughness: i32,
    resolved_base_power_toughness: Option<(i32, i32)>,
    static_abilities_to_grant: &[StaticAbility],
) -> Result<Object, ExecutionError> {
    let mut token = if let Some(snapshot) = copy_snapshot {
        Object::token_copy_from_snapshot(snapshot, id, controller_id)
    } else {
        let target = target_object.ok_or(ExecutionError::ObjectNotFound(resolved_target_id))?;
        Object::token_copy_of(target, id, controller_id)
    };

    if effect.pt_adjustment.is_some() || resolved_base_power_toughness.is_some() {
        crate::static_abilities::exclude_pt_cdas_from_copy(
            &mut token.abilities,
            &mut token.ability_labels,
        );
    }
    crate::static_abilities::exclude_cdas_from_copy(
        &mut token.abilities,
        &mut token.ability_labels,
        false,
        effect.set_colors.is_some(),
        effect.set_card_types.is_some() || effect.set_subtypes.is_some(),
    );
    if let Some(CopyPtAdjustment::HalfRoundUp) = effect.pt_adjustment {
        token.base_power = Some(PtValue::Fixed(half_power));
        token.base_toughness = Some(PtValue::Fixed(half_toughness));
    }
    if let Some((power, toughness)) = resolved_base_power_toughness {
        token.base_power = Some(PtValue::Fixed(power));
        token.base_toughness = Some(PtValue::Fixed(toughness));
    }
    if let Some(loyalty) = effect.starting_loyalty {
        token.base_loyalty = Some(loyalty);
        token.counters.remove(&CounterType::Loyalty);
        token.add_counters(CounterType::Loyalty, loyalty);
    }
    if let Some(colors) = effect.set_colors {
        token.color_override = Some(colors);
    }
    // CR 707.9b: "in addition to its other colors" keeps the copied colors.
    if !effect.added_colors.is_empty() {
        token.color_override = Some(token.colors().union(effect.added_colors));
    }
    if effect.clear_mana_cost {
        token.mana_cost = None;
    }
    if let Some(card_types) = &effect.set_card_types {
        token.card_types = card_types.clone().into();
    }
    if let Some(subtypes) = &effect.set_subtypes {
        if effect.preserve_noncreature_subtypes {
            token.subtypes.retain(|subtype| !subtype.is_creature_type());
            // CR 205.3d: creature types only on a creature or Kindred object.
            let takes_creature_types = token
                .card_types
                .iter()
                .any(|card_type| matches!(card_type, CardType::Creature | CardType::Kindred));
            for subtype in subtypes {
                if (takes_creature_types || !subtype.is_creature_type())
                    && !token.subtypes.contains(subtype)
                {
                    token.subtypes.push(*subtype);
                }
            }
        } else {
            token.subtypes = subtypes.clone().into();
        }
    }
    for card_type in &effect.added_card_types {
        if !token.card_types.contains(card_type) {
            token.card_types.push(*card_type);
        }
    }
    for subtype in &effect.added_subtypes {
        // CR 205.3d: evaluate the copied types plus copy exceptions.
        // An animation on the original permanent is not copiable.
        if crate::continuous::card_types_support_subtype(&token.card_types, *subtype)
            && !token.subtypes.contains(subtype)
        {
            token.subtypes.push(*subtype);
        }
    }
    if !effect.removed_supertypes.is_empty() {
        token
            .supertypes
            .retain(|supertype| !effect.removed_supertypes.contains(supertype));
    }
    // CR 707.9b: copy exceptions become part of the token's copiable values.
    for supertype in &effect.added_supertypes {
        if !token.supertypes.contains(supertype) {
            token.supertypes.push(*supertype);
        }
    }
    if let Some(name) = &effect.set_name {
        token.name = name.clone().into();
    }
    if effect.loses_soulbond || !effect.removed_ability_designations.is_empty() {
        // Compute one mask from original slots. Sequential removals would
        // reindex abilities before their parallel labels were filtered.
        let keep=token.abilities.iter().map(|ability|
            !(effect.loses_soulbond && ability_is_soulbond_pairing(ability))
                && !effect.removed_ability_designations.iter().any(|name|ability.has_designation(name))
        ).collect::<Vec<_>>();
        let mut index=0usize;
        token.abilities_mut().retain(|_|{let retained=keep[index];index+=1;retained});
        let mut index=0usize;
        token.ability_labels.retain(|_|{let retained=keep.get(index).copied().unwrap_or(true);index+=1;retained});
    }
    // Resolve declared creation parameters after mana-cost exceptions. Fixed
    // numbers survive subsequent copies without sampling the new object.
    let creation_mana_value = token.mana_cost.as_ref().map_or(0, |cost| cost.mana_value());
    for static_ability in static_abilities_to_grant {
        let bound = if let Some(model) = static_ability.canonical_model() {
            let bound = model.try_map(
                |trigger| Ok::<_, std::convert::Infallible>(trigger),
                |effect| Ok::<_, std::convert::Infallible>(effect),
                |cost| Ok::<_, std::convert::Infallible>(cost),
                |condition| Ok::<_, std::convert::Infallible>(condition.bind_copy_creation_parameters(creation_mana_value)),
            ).unwrap_or_else(|never| match never {});
            StaticAbility::from_model(bound)
        } else {
            // Native abilities without a model contain no supplied creation
            // recipe. Keep their native executable definition intact.
            static_ability.clone()
        };
        push_copy_exception_ability(&mut token, Ability::static_ability(bound), None);
    }
    // "except it has haste and 'At the beginning of the end step, sacrifice
    // this token.'" (Kindle the Inner Flame): the copy exception grants a
    // real, copiable triggered ability that fires at every end step, not a
    // one-shot cleanup.
    if grants_end_step_sacrifice_ability(effect) {
        push_copy_exception_ability(
            &mut token,
            Ability::triggered(
                crate::triggers::Trigger::beginning_of_end_step(crate::target::PlayerFilter::Any),
                vec![crate::effect::Effect::new(
                    crate::effects::SacrificeTargetEffect::new(crate::target::ChooseSpec::Source),
                )],
            ),
            effect.sacrifice_at_next_end_step_ability_text.as_deref(),
        );
    }

    // Copy exceptions apply to each copiable face, not just the face initially
    // displayed by the token (CR 707.9b, 709.5b, 710.2).
    if let Some(other) = token.copied_face_values.as_ref()
        .and_then(|values| values.other_copy_face.as_deref()).cloned()
    {
        let mut other_object = token.clone();
        other_object.copy_copiable_values_from_values(&other);
        let other_token = build_token_copy_object(
            effect, id, controller_id, Some(&other_object), None,
            resolved_target_id, half_power, half_toughness,
            resolved_base_power_toughness, static_abilities_to_grant,
        )?;
        let mut values = crate::snapshot::CopiableValues::from_object(&token);
        values.other_copy_face = Some(Box::new(crate::snapshot::CopiableValues::from_object(&other_token)));
        token.copied_face_values = Some(Box::new(values));
    } else if token.copied_face_values.is_some() {
        token.copied_face_values = Some(Box::new(crate::snapshot::CopiableValues::from_object(&token)));
    }
    Ok(token)
}

fn push_copy_exception_ability(token: &mut Object, ability: Ability, printed: Option<&str>) {
    let mut text = token.compiled_card_text.to_string();
    crate::static_abilities::add_copy_exception_ability(
        &mut token.abilities,
        &mut token.ability_labels,
        &mut text,
        ability,
        printed,
    );
    token.compiled_card_text = text.into();
}

fn grants_end_step_sacrifice_ability(effect: &CreateTokenCopyEffect) -> bool {
    effect.sacrifice_at_next_end_step && effect.sacrifice_at_next_end_step_ability_text.is_some()
}

/// Copy values and instruction bindings are fixed before any simultaneous
/// participant mutates the battlefield. The permit spans preparation, original
/// creation and completion without charging a sibling as a nested instruction.
struct TokenCopyProposal {
    copied_exile: Option<ObjectId>,
    effect: CreateTokenCopyEffect,
    token_grants: Vec<super::NamedActionTokenGrant>,
    token_preview: Option<Object>,
    additional_copies: Vec<crate::events::tokens::CopyTokenGroup>,
    controller: PlayerId,
    count: u32,
    configured_attack_player: Option<PlayerId>,
    attack_player_only: bool,
    required_attack_player: Option<PlayerId>,
    cleanup: TokenCleanupOptions,
    original_attack_targets: Vec<Option<AttackTarget>>,
    additional_attack_targets: Vec<Option<AttackTarget>>,
    prepared: Option<crate::events::processing::PreparedTokenCreation>,
    entry_attachment_plan: Option<super::lifecycle::TokenEntryAttachmentPlan>,
    charge_instruction: bool,
    instruction: Option<super::resources::TokenInstructionPermit>,
}
impl std::fmt::Debug for TokenCopyProposal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TokenCopyProposal")
            .field("controller", &self.controller)
            .field("count", &self.count)
            .finish_non_exhaustive()
    }
}
// "That permanent" identifies the sole target when the cast triggered this
// ability. Retargeting or countering that spell cannot change the referent.
fn triggering_cast_copy_source(
    effect: &CreateTokenCopyEffect,
    ctx: &ExecutionContext,
) -> Option<ObjectId> {
    let ChooseSpec::Object(filter) = effect.target.base() else { return None };
    if !filter.tagged_constraints.iter().any(|constraint| {
        constraint.relation == crate::filter::TaggedOpbjectRelation::TargetedByTaggedObject
            && constraint.tag.as_str() == "triggering"
    }) {
        return None;
    }
    let cast = ctx.triggering_event.as_ref()?.downcast::<crate::events::SpellCastEvent>()?;
    let targets = cast.targets.as_deref()?;
    let first @ crate::game_state::Target::Object(id) = targets.first()? else { return None };
    targets.iter().all(|target| target == first).then_some(*id)
}

fn prepare_token_copy_proposal(
    effect: &CreateTokenCopyEffect,
    game: &GameState,
    ctx: &ExecutionContext,
) -> Result<TokenCopyProposal, ExecutionError> {
    if matches!(effect.target.base(), ChooseSpec::Tagged(tag)
        if tag.as_str() == ironsmith_core::tag::LAST_EXILED_RESULT_TAG
            && ctx.get_tagged_all(tag.as_str()).is_some_and(Vec::is_empty))
    {
        return Ok(empty_token_copy_proposal(
            effect, resolve_player_filter(game, &effect.controller, ctx)?,
        ));
    }
    if triggering_cast_copy_source(effect, ctx).is_some() {
        return prepare_single_token_copy_proposal(effect, game, ctx);
    }
    let resolved = crate::effects::helpers::resolve_objects_from_spec(game, &effect.target, ctx);
    let Ok(ids) = resolved else { return prepare_single_token_copy_proposal(effect, game, ctx); };
    if ids.len() <= 1 { return prepare_single_token_copy_proposal(effect, game, ctx); }
    // CR 730.2a, 707.2. A merged or melded permanent can leave several
    // cards in the destination. A copy of the one departing permanent
    // uses its pre-move copiable values, not one copy per resulting card.
    if let ChooseSpec::Tagged(tag) = effect.target.base()
        && let Some(history) = ctx.get_tagged_all(format!("__pre_move_history__{}", tag.as_str()))
        && let [departed] = history.as_slice()
        && departed.zone == Zone::Battlefield
        && ids.iter().all(|id| game.zone_change_result_ids(departed.object_id).contains(id))
    {
        return prepare_single_token_copy_proposal(effect, game, ctx);
    }
    // Every member uses the same pre-creation world, but all members form one
    // creation instruction. Replacement multipliers and "plus one" see the
    // complete group instead of being applied once per linked card (607.3).
    let mut proposals = Vec::with_capacity(ids.len());
    for id in ids {
        let mut selected = effect.clone();
        selected.target = ChooseSpec::SpecificObject(id);
        proposals.push(prepare_single_token_copy_proposal(&selected, game, ctx)?);
    }
    let mut proposal = proposals.remove(0);
    proposal.effect = effect.clone();
    let mut counters = Vec::new();
    for counter in &effect.entry_counters {
        if counter.condition.is_some() || counter.object_filter.is_some() {
            return Err(ExecutionError::InternalError("conditional token entry counters are not a token-creation instruction".into()));
        }
        let count = resolve_value(game, &counter.amount, ctx)?.max(0) as u32;
        if count > 0 { counters.push((counter.counter_type, count)); }
    }
    for member in proposals {
        if member.count == 0 { continue; }
        if let Some(mut token) = member.token_preview {
            token.token_creation_method = effect.creation_method;
            proposal.additional_copies.push(crate::events::tokens::CopyTokenGroup {
                token, count: member.count, initial_counters: counters.clone(),
            });
        }
    }
    Ok(proposal)
}

fn empty_token_copy_proposal(
    effect: &CreateTokenCopyEffect,
    controller_id: PlayerId,
) -> TokenCopyProposal {
    TokenCopyProposal {
        copied_exile: None,
        effect: effect.clone(),
        token_grants: Vec::new(),
        token_preview: None,
        additional_copies: Vec::new(),
        controller: controller_id,
        count: 0,
        configured_attack_player: None,
        attack_player_only: false,
        required_attack_player: None,
        cleanup: TokenCleanupOptions::default(),
        original_attack_targets: Vec::new(),
        additional_attack_targets: Vec::new(),
        prepared: None,
        entry_attachment_plan: None,
        charge_instruction: false,
        instruction: None,
    }
}

fn prepare_single_token_copy_proposal(
    effect: &CreateTokenCopyEffect,
    game: &GameState,
    ctx: &ExecutionContext,
) -> Result<TokenCopyProposal, ExecutionError> {
    let controller_id = resolve_player_filter(game, &effect.controller, ctx)?;
    if !game
        .player(controller_id)
        .is_some_and(|player| player.is_in_game())
    {
        return Ok(empty_token_copy_proposal(effect, controller_id));
    }
    let base_count = resolve_value(game, &effect.count, ctx)?.max(0) as u32;
    // A sacrificed copy source has already left the battlefield. Its tag
    // carries the calculated snapshot captured while paying the cost, so
    // use that identity and LKI directly instead of relocating the object
    // by stable id into its new zone.
    let departed_snapshot =
        effect
            .target
            .sacrificed_object_kind()
            .and_then(|_| match effect.target.base() {
                ChooseSpec::Tagged(tag) => ctx.get_tagged(tag.as_str()).cloned(),
                _ => None,
            });
    // A source that left its zone is a new object even if the physical card
    // can still be found by stable id. Copy its recorded characteristics.
    let departed_snapshot = departed_snapshot.or_else(|| {
        (matches!(effect.target.base(), ChooseSpec::Source) && game.object(ctx.source).is_none())
            .then(|| ctx.source_snapshot.clone())
            .flatten()
    });
    // A tagged copy source that has left the battlefield since it was tagged
    // is a new object (CR 400.7); copy it as it last existed on the
    // battlefield (CR 707.2, 608.2h). Supplant Form's returned face-down
    // creature and Esoteric Duplicator's sacrificed copy both land here.
    let departed_snapshot = departed_snapshot.or_else(|| {
        let ChooseSpec::Tagged(tag) = effect.target.base() else {
            return None;
        };
        // “That card” in a dies trigger refers to the graveyard
        // incarnation. A subsequent exile must not restore battlefield
        // copy effects. Follow only this trigger's exact arrival.
        if matches!(effect.target.source_reference_surface(),
            Some(crate::target::SourceReferenceSurface::ThisPermanentType(noun)) if noun == "that card")
            && let Some(change) = ctx.triggering_event.as_ref()
                .and_then(|event| event.downcast::<crate::events::ZoneChangeEvent>())
            && change.to == Zone::Graveyard
            && let Some(tagged) = ctx.get_tagged(tag.as_str())
            && let Some(snapshot) = change.result_objects.iter().find_map(|id| {
                game.source_last_known_snapshot(*id)
                    .or_else(|| change.destination_snapshot(*id))
                    .filter(|snapshot| snapshot.stable_id == tagged.stable_id && snapshot.zone == Zone::Graveyard)
            })
        {
            return Some(snapshot.clone());
        }
        let left_battlefield = |snapshot: &&ObjectSnapshot| {
            snapshot.zone == Zone::Battlefield
                && game
                    .object(snapshot.object_id)
                    .is_none_or(|object| object.zone != Zone::Battlefield)
        };
        ctx.get_tagged(format!("__pre_move_history__{}", tag.as_str()))
            .filter(left_battlefield)
            .or_else(|| ctx.get_tagged(tag.as_str()).filter(left_battlefield))
            .cloned()
    });
    let cast_source = triggering_cast_copy_source(effect, ctx);
    let departed_snapshot = departed_snapshot.or_else(|| {
        let id = cast_source?;
        if game.object(id).is_some_and(|object| object.zone == Zone::Battlefield) {
            return None;
        }
        game.source_characteristic_lki_snapshot(id, None).cloned()
    });
    let catalog_source = if let Some(name) = &effect.catalog_name {
        let definition = game.printed_definition_for_noted_name(name)
            .filter(|definition| !definition.card.is_token)
            .ok_or_else(|| ExecutionError::IncompleteEvidence(
                format!("named copy source {name} has no printed definition")
            ))?;
        Some(Object::from_token_definition(ObjectId::from_raw(0), &definition, controller_id))
    } else {
        None
    };
    let target_id = if let Some(source) = &catalog_source {
        source.id
    } else if let Some(snapshot) = departed_snapshot.as_ref() {
        snapshot.object_id
    } else if let Some(id) = cast_source {
        id
    } else {
        let resolved =
            match crate::effects::helpers::resolve_objects_from_spec(game, &effect.target, ctx) {
                Ok(ids) => ids,
                Err(ExecutionError::InvalidTarget) => Vec::new(),
                Err(error) => return Err(error),
            };
        match resolved.first() {
            Some(id) => *id,
            None => {
                // A tagged copy source may already have left its zone
                // ("if that creature dies this way" runs after the
                // destroy) — fall back to the tag's LKI snapshot. The tag
                // may sit on the spec itself or in filter constraints.
                let constraint_tag = match effect.target.base() {
                    ChooseSpec::Tagged(tag) => Some(tag.clone()),
                    ChooseSpec::Object(filter) => filter
                        .tagged_constraints
                        .iter()
                        .find(|constraint| {
                            constraint.relation
                                == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                        })
                        .map(|constraint| constraint.tag.clone()),
                    _ => None,
                };
                if let Some(tag) = constraint_tag
                    && let Some(snapshot) = ctx.get_tagged(tag.as_str())
                {
                    snapshot.object_id
                } else {
                    return Err(ExecutionError::InvalidTarget);
                }
            }
        }
    };

    // Resolve target object, falling back to stored LKI snapshots when needed.
    let resolved_target_id = target_id;
    let target_object = catalog_source.or_else(|| {
        departed_snapshot.is_none().then(|| game.object(resolved_target_id).cloned()).flatten()
    });
    let mut stored_snapshot = departed_snapshot;
    if target_object.is_none() {
        if stored_snapshot.is_some() {
            // Typed sacrificed sources always prefer the cost-time LKI.
        } else if let Some(snapshot) = ctx.target_snapshots.get(&target_id) {
            stored_snapshot = Some(snapshot.clone());
        } else {
            match effect.target.base() {
                ChooseSpec::Tagged(tag) => {
                    if let Some(snapshot) = ctx.get_tagged(tag.as_str()) {
                        stored_snapshot = Some(snapshot.clone());
                    }
                }
                ChooseSpec::Object(filter) => {
                    // The compiler may encode "that creature" as an object
                    // filter with an identity constraint rather than Tagged.
                    // Use only LKI for the exact resolved incarnation.
                    stored_snapshot = filter.tagged_constraints.iter()
                        .filter(|c| c.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject)
                        .find_map(|c| ctx.get_tagged_all(c.tag.as_str())?.iter()
                            .find(|snapshot| snapshot.object_id == target_id))
                        .cloned();
                }
                ChooseSpec::Source => {
                    if let Some(snapshot) = &ctx.source_snapshot {
                        stored_snapshot = Some(snapshot.clone());
                    }
                }
                _ => {}
            }
        }
    }
    if stored_snapshot.is_none()
        && effect.catalog_name.is_none()
        && let Some(target) = target_object.as_ref()
    {
        stored_snapshot =
            Some(ObjectSnapshot::try_from_object_with_calculated_characteristics(target, game)?);
    }
    let copy_snapshot = stored_snapshot.as_ref();
    if target_object.is_none() && copy_snapshot.is_none() {
        return Err(ExecutionError::ObjectNotFound(target_id));
    }
    let (configured_attack_player, attack_player_only) = match &effect.attack_target_mode {
        Some(CopyAttackTargetMode::Player(player_filter)) => {
            (Some(resolve_player_filter(game, player_filter, ctx)?), true)
        }
        Some(CopyAttackTargetMode::PlayerOrPlaneswalkerControlledBy(player_filter)) => (
            Some(resolve_player_filter(game, player_filter, ctx)?),
            false,
        ),
        None => (None, false),
    };
    let required_attack_player = effect
        .must_attack_player_this_turn
        .as_ref()
        .map(|player| resolve_player_filter(game, player, ctx))
        .transpose()?;
    let cleanup_options = TokenCleanupOptions::new(
        effect.exile_at_end_of_combat,
        false,
        effect.sacrifice_at_next_end_step && !grants_end_step_sacrifice_ability(effect),
        effect.exile_at_next_end_step,
        effect.next_end_step_player.clone(),
    );
    let mut static_abilities_to_grant =
        Vec::with_capacity(effect.granted_static_abilities.len() + usize::from(effect.has_haste));
    if effect.has_haste && effect.haste_followup_reference_surface.is_none() {
        static_abilities_to_grant.push(StaticAbility::haste());
    }
    static_abilities_to_grant.extend(effect.granted_static_abilities.iter().cloned());

    let (half_power, half_toughness) = match effect.pt_adjustment {
        Some(CopyPtAdjustment::HalfRoundUp) => {
            let (power, toughness) = if let Some(snapshot) = copy_snapshot {
                (snapshot.power.unwrap_or(0), snapshot.toughness.unwrap_or(0))
            } else {
                let target = target_object
                    .as_ref()
                    .expect("target object should exist when no snapshot is available");
                (target.power().unwrap_or(0), target.toughness().unwrap_or(0))
            };
            (power.saturating_add(1) / 2, toughness.saturating_add(1) / 2)
        }
        None => (0, 0),
    };
    let resolved_base_power_toughness =
        if let Some((power, toughness)) = &effect.set_base_power_toughness_value {
            Some((
                resolve_value(game, power, ctx)?,
                resolve_value(game, toughness, ctx)?,
            ))
        } else {
            effect.set_base_power_toughness
        };

    let mut token_preview = build_token_copy_object(
        effect,
        ObjectId::from_raw(0),
        controller_id,
        target_object.as_ref(),
        copy_snapshot,
        resolved_target_id,
        half_power,
        half_toughness,
        resolved_base_power_toughness,
        &static_abilities_to_grant,
    )?;
    let token_grants = super::capture_named_action_token_grants(game, ctx, base_count)?;
    super::apply_named_action_grants_to_object(&mut token_preview, &token_grants);
    // CR 111.5: an effect that would create a token copy of an instant or
    // sorcery card creates no token.
    let base_count = if token_preview.card_types.iter().any(|card_type| {
        matches!(card_type, CardType::Instant | CardType::Sorcery)
    }) {
        0
    } else {
        base_count
    };
    // A copy exception can give the new token a reader for "the exiled
    // card". Bind only the card this resolution exiled and copied. The
    // link belongs to each created token, not to its copiable values.
    let copied_exile = ctx
        .get_tagged_all(crate::tag::SOURCE_EXILED_THIS_RESOLUTION_TAG)
        .and_then(|exiled| {
            let stable_id = copy_snapshot.map(|snapshot| snapshot.stable_id)
                .or_else(|| target_object.as_ref().map(|object| object.stable_id))?;
            exiled.iter().find(|snapshot| snapshot.stable_id == stable_id)
        })
        .filter(|_| effect.granted_static_abilities.iter().any(|ability| {
            let mut reads_exile = false;
            crate::ability::visit_static_owned_effects(ability, &mut |child| {
                if let Some(movement) = child.downcast_ref::<crate::effects::MoveToZoneEffect>()
                    && matches!(movement.target.base(), ChooseSpec::Tagged(tag)
                        if tag.as_str() == crate::tag::SOURCE_EXILED_TAG)
                {
                    reads_exile = true;
                }
            });
            reads_exile
        }))
        .map(|snapshot| snapshot.object_id);
    Ok(TokenCopyProposal {
        copied_exile,
        effect: effect.clone(),
        token_grants,
        token_preview: Some(token_preview),
        additional_copies: Vec::new(),
        controller: controller_id,
        count: base_count,
        configured_attack_player,
        attack_player_only,
        required_attack_player,
        cleanup: cleanup_options,
        original_attack_targets: Vec::new(),
        additional_attack_targets: Vec::new(),
        prepared: None,
        entry_attachment_plan: None,
        charge_instruction: false,
        instruction: None,
    })
}

/// Query the creation group's prospective characteristics without allocating an
/// identity in the actual game or running its entry programs. Resolve destinations
/// against this shared pre-original world, then retain the answers in the proposal.
fn prepare_copy_attack_targets(
    game: &GameState,
    ctx: &mut ExecutionContext,
    token: &Object,
    controller: PlayerId,
    count: u32,
    configured_player: Option<PlayerId>,
    player_only: bool,
) -> Result<Vec<Option<AttackTarget>>, ExecutionError> {
    let mut targets = super::resources::buffer(count as usize)?;
    if count == 0 {
        return Ok(targets);
    }
    let mut preview_game = game.clone();
    let preview_id = preview_game.new_object_id();
    let mut preview = Object::token_copy_of(token, preview_id, controller);
    preview.zone = Zone::Command;
    preview_game.add_object(preview);
    let prospective = crate::events::EnterBattlefieldEvent::new(preview_id, Zone::Command)
        .try_prospective_game_state(&preview_game)
        .map_err(ExecutionError::ContinuousDiscovery)?
        .ok_or_else(|| ExecutionError::InternalError("copy attack preview disappeared".into()))?;
    if !crate::effects::combat::can_enter_attacking(&prospective, preview_id) {
        targets.resize(count as usize, None);
        return Ok(targets);
    }
    for _ in 0..count {
        let target = if let Some(player) = configured_player {
            if player_only {
                game.player(player)
                    .is_some_and(|player| player.is_in_game())
                    .then_some(AttackTarget::Player(player))
            } else {
                let options = attack_targets_for_player(game, player);
                if options.is_empty() {
                    None
                } else {
                    choose_attack_target(game, ctx, player, &options)
                }
            }
        } else {
            crate::effects::combat::choose_enters_attacking_target(&prospective, ctx, preview_id)
        };
        if ctx.decision_maker.awaiting_choice() {
            return Ok(Vec::new());
        }
        targets.push(target);
    }
    Ok(targets)
}

impl crate::effects::SimultaneousEffectProposal for TokenCopyProposal {
    fn prepare_original(
        &mut self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<(), ExecutionError> {
        if self.prepared.is_some() {
            return Ok(());
        }
        if self.charge_instruction && self.instruction.is_none() {
            let (_, meter) = game.begin_token_resource_scope();
            self.instruction = Some(super::resources::TokenInstructionPermit::charge(meter)?);
        }
        let _phase = self
            .instruction
            .as_ref()
            .map(|permit| permit.enter_phase())
            .transpose()?;
        game.clear_pending_decision_controllers();
        let mut event = crate::events::CreateTokensEvent::with_cause(self.controller, self.count, ctx.cause.clone());
        event.token = self.token_preview.clone();
        event.additional_copies = self.additional_copies.clone();
        let mut prepared = crate::events::processing::prepare_token_creation_event_deferred(game, event, ctx)?;
        if ctx.decision_maker.awaiting_choice() {
            return Ok(());
        }
        if let crate::events::processing::PreparedTokenCreation::Proceed { event, .. } = &mut prepared {
            // Reserve once, before allocating per-token choice buffers. The
            // original phase consumes these slots rather than reserving again.
            super::resources::reserve_token_batch(game, event)?;
            if self.effect.enters_attacking || self.configured_attack_player.is_some() {
                use crate::events::tokens::TokenGroupKey;
                self.additional_attack_targets = super::resources::buffer(
                    usize::try_from(event.total_count().saturating_sub(u128::from(event.count)))
                        .unwrap_or(usize::MAX),
                )?;
                for key in event.group_keys() {
                    let token = event.group_object(key).ok_or_else(|| {
                        ExecutionError::InternalError(
                            "copy creation group lost its template".into(),
                        )
                    })?;
                    let choices = prepare_copy_attack_targets(
                        game,
                        ctx,
                        &token,
                        event.controller,
                        event.group_count(key),
                        self.configured_attack_player,
                        self.attack_player_only,
                    )?;
                    if ctx.decision_maker.awaiting_choice() {
                        return Ok(());
                    }
                    match key {
                        TokenGroupKey::Original => self.original_attack_targets = choices,
                        _ => self.additional_attack_targets.extend(choices),
                    }
                }
            }
        }
        if let crate::events::processing::PreparedTokenCreation::Proceed { event, provenance, .. } = &prepared
            && (ctx.pending_entry_attachment.is_some() || self.effect.ability_loss_until.is_some()
                || (!self.effect.suppress_aura_attachment_choice && super::lifecycle::includes_aura(event)))
        {
            let mut counters = Vec::new();
            for counter in &self.effect.entry_counters {
                if counter.condition.is_some() || counter.object_filter.is_some() {
                    return Err(ExecutionError::InternalError("conditional token entry counters are not a token-creation instruction".into()));
                }
                let amount = resolve_value(game, &counter.amount, ctx)?.max(0) as u32;
                if amount > 0 { counters.push((counter.counter_type, amount)); }
            }
            let previous_provenance = std::mem::replace(&mut ctx.provenance, *provenance);
            let entry_modifications=self.effect.ability_loss_until.as_ref().map(|duration|
                (crate::continuous::Modification::RemoveAllAbilities,duration.clone())).into_iter().collect::<Vec<_>>();
            let planned = super::lifecycle::prepare_token_entry_attachments(
                game, ctx, event, &counters, self.effect.enters_tapped, &self.token_grants, &entry_modifications,
                !self.effect.suppress_aura_attachment_choice,
            );
            ctx.provenance = previous_provenance;
            self.entry_attachment_plan = planned?;
            if ctx.decision_maker.awaiting_choice() { return Ok(()); }
        }
        self.prepared = Some(prepared);
        Ok(())
    }
    fn commit_original(
        self: Box<Self>,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<crate::effects::SimultaneousEffectCommit, ExecutionError> {
        self.commit_original_with_outputs(game, ctx)
            .map(crate::effects::SimultaneousEffectCommit::into_aggregate)
    }

    fn commit_original_with_outputs(
        self: Box<Self>,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<
        crate::effects::SimultaneousEffectCommit<crate::effects::CompletedEffectOutputs>,
        ExecutionError,
    > {
        commit_token_copy_proposal(*self, game, ctx)
    }
    fn commit(
        self: Box<Self>,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<EffectOutcome, ExecutionError> {
        complete_token_copy_proposal(*self, game, ctx)
            .map(crate::effects::CompletedEffectOutputs::into_outcome)
    }
}

// CR 608.2d: an unqualified singular permanent (including "a token")
// is chosen on resolution. Preserve targets, tagged referents and groups.
fn copy_choice_spec(effect: &CreateTokenCopyEffect) -> Option<ChooseSpec> {
    if let ChooseSpec::Object(filter) = effect.target.unhinted()
        && !filter.source && filter.tagged_constraints.is_empty()
        && (filter.zone == Some(Zone::Battlefield) || (filter.zone.is_none() && filter.token))
    {
        return Some(effect.target.clone().with_count(crate::effect::ChoiceCount::exactly(1)));
    }
    (!effect.target.is_target()
        && crate::effects::composition::bounded_choice_pool(&effect.target).is_some())
        .then(|| effect.target.clone())
}

fn execute_token_instruction(
    effect: &CreateTokenCopyEffect,
    game: &mut GameState,
    ctx: &mut ExecutionContext,
) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
    if let Some(name) = &effect.catalog_name {
        // Prime the same catalog used by conjure before read-only proposal preparation.
        game.conjure_definition(name).map_err(ExecutionError::IncompleteEvidence)?;
    }
    if let Some(target) = copy_choice_spec(effect) {
        let chosen =
            crate::effects::helpers::resolve_objects_for_effect(game, ctx, &target)?;
        if ctx.decision_maker.awaiting_choice() {
            return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(
                EffectOutcome::count(0),
            ));
        }
        if let [id] = chosen.as_slice() {
            let mut selected = effect.clone();
            selected.target = ChooseSpec::SpecificObject(*id);
            return complete_token_copy_proposal(
                prepare_token_copy_proposal(&selected, game, ctx)?,
                game,
                ctx,
            );
        }
        if chosen.is_empty() {
            return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(
                EffectOutcome::with_objects(Vec::new()),
            ));
        }
    }
    complete_token_copy_proposal(prepare_token_copy_proposal(effect, game, ctx)?, game, ctx)
}

fn complete_token_copy_proposal(
    proposal: TokenCopyProposal,
    game: &mut GameState,
    ctx: &mut ExecutionContext,
) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
    let receipt = commit_token_copy_proposal(proposal, game, ctx)?;
    crate::effects::composition::complete_standalone_original_with_outputs(game, ctx, receipt)
}

fn commit_token_copy_proposal(
    mut proposal: TokenCopyProposal,
    game: &mut GameState,
    ctx: &mut ExecutionContext,
) -> Result<
    crate::effects::SimultaneousEffectCommit<crate::effects::CompletedEffectOutputs>,
    ExecutionError,
> {
    use crate::effects::SimultaneousEffectProposal;
    use crate::events::processing::PreparedTokenCreation;
    if proposal.prepared.is_none() {
        proposal.prepare_original(game, ctx)?;
    }
    if ctx.decision_maker.awaiting_choice() {
        return Ok(crate::effects::SimultaneousEffectCommit::finished(
            crate::effects::CompletedEffectOutputs::aggregate_only(EffectOutcome::count(0)),
        ));
    }
    let phase = proposal
        .instruction
        .as_ref()
        .map(|permit| permit.enter_phase())
        .transpose()?;
    let committed = match proposal.prepared.take().ok_or_else(|| {
        ExecutionError::InternalError("copy proposal has no prepared creation".into())
    })? {
        PreparedTokenCreation::Finished { outputs, programs } => {
            crate::effects::SimultaneousEffectCommit {
                outcome: outputs,
                completion: Some(super::lifecycle::token_instruction_completion(
                    proposal.instruction.take(),
                    Vec::new(),
                    programs,
                )),
            }
        }
        PreparedTokenCreation::Proceed {
            event,
            provenance,
            programs,
        } => {
            ctx.provenance = provenance;
            game.with_frozen_static_replacements(|game| {
                game.with_grouped_entry(|game| {
                    commit_token_copy_original(proposal, game, ctx, event, programs)
                })
            })?
        }
    };
    drop(phase);
    Ok(committed)
}
fn commit_token_copy_original(
    mut proposal: TokenCopyProposal,
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    replacement: crate::events::CreateTokensEvent,
    programs: Vec<crate::events::processing::PreparedReplacementProgram>,
) -> Result<
    crate::effects::SimultaneousEffectCommit<crate::effects::CompletedEffectOutputs>,
    ExecutionError,
> {
    let effect = &proposal.effect;
    let controller_id = replacement.controller;
    let token_preview = replacement
        .token
        .clone()
        .or(proposal.token_preview.take())
        .ok_or_else(|| ExecutionError::InternalError("copy original lost its template".into()))?;
    let count = replacement.count as usize;
    let mut entry_attachment_plan = proposal.entry_attachment_plan.take();
    if (ctx.pending_entry_attachment.is_some() || effect.ability_loss_until.is_some()) && entry_attachment_plan.is_none() {
        return Err(ExecutionError::IncompleteEvidence("authored token-copy attachment lost its prepared entry owner".into()));
    }
    // CR 122.6: counters a token copy "enters with" are part of its entry
    // event ("The token enters with half that many +1/+1 counters on it").
    let mut initial_counters = Vec::with_capacity(effect.entry_counters.len());
    for counter in &effect.entry_counters {
        if counter.condition.is_some() || counter.object_filter.is_some() {
            return Err(ExecutionError::InternalError(
                "conditional token entry counters are not a token-creation instruction".into(),
            ));
        }
        let amount = resolve_value(game, &counter.amount, ctx)?.max(0) as u32;
        if amount > 0 {
            initial_counters.push((counter.counter_type, amount));
        }
    }
    // CR 509.4: "a token that's blocking <that creature>" names the attacker
    // every copy enters blocking; resolve it once.
    let blocking_attacker = match &effect.enters_blocking {
        Some(spec) => crate::effects::helpers::resolve_objects_for_effect(game, ctx, spec)
            .ok()
            .and_then(|ids| ids.first().copied()),
        None => None,
    };
    // Attack choices were retained during preparation, so entry cannot prompt
    // again or use a different destination after a sibling's original mutation.
    let entry_options = TokenEntryOptions::default();
    let mut created_ids = super::resources::buffer(count)?;
    let mut events = super::resources::buffer(count)?;
    let mut entry_receipts = Vec::new();
    let mut attachment_receipts = Vec::new();
    let mut lifecycle_children = Vec::new();
    let mut entry_outputs = Vec::new();

    let pending_start = game.effect_store.pending_trigger_events.len();
    for index in 0..count {
        let (id, token_is_creature, entry_result) = if let Some(plan) = &mut entry_attachment_plan {
            let prepared = plan.take(crate::events::tokens::TokenGroupKey::Original, index)?;
            let id = prepared.id; let is_creature = prepared.is_creature;
            let result = prepared.commit(game, ctx)?;
            (id, is_creature, result)
        } else {
            let id = game.new_object_id();
            let mut token = Object::token_copy_of(&token_preview, id, controller_id);
            token.zone = Zone::Command;
            token.token_creation_method = effect.creation_method;
            let token_is_creature = token.is_creature();
            game.commit_token_resource_slot()?;
            game.add_object(token);
            game.set_grouped_entrant(Some(id));
            let attachment = None;
            let entry_result = game.move_created_token_with_entry_instructions(
                id,
                ctx.cause.clone(),
                &mut ctx.decision_maker,
                effect.enters_tapped,
                !effect.suppress_aura_attachment_choice,
                initial_counters.clone(),
                attachment,
                ctx.pending_entry_attachment.is_some(),
            )?;
            (id, token_is_creature, entry_result)
        };
        if ctx.decision_maker.awaiting_choice() {
            return Ok(crate::effects::SimultaneousEffectCommit::finished(
                crate::effects::CompletedEffectOutputs::aggregate_only(EffectOutcome::count(0)),
            ));
        }
        let Some(entry_result) = super::lifecycle::retain_token_entry_receipt(
            game,
            id,
            ctx.provenance,
            &mut attachment_receipts,
            entry_result,
            &mut entry_outputs,
            &mut entry_receipts,
        )?
        else {
            game.remove_object(id);
            continue;
        };
        let entered_id = entry_result.new_id;
        created_ids.push(entered_id);
        if game
            .object(entered_id)
            .is_some_and(|obj| obj.zone == Zone::Battlefield)
        {
            if let Some(card) = proposal.copied_exile
                && game.object(card).is_some_and(|object| object.zone == Zone::Exile)
            {
                game.add_exiled_with_source_link(entered_id, card);
            }
            let entered_is_creature = game.current_is_creature(entered_id);
            let entry_observation = apply_token_battlefield_entry_with_outputs(
                game,
                ctx,
                entered_id,
                controller_id,
                entered_is_creature || token_is_creature,
                entry_options,
                Zone::Command,
                entry_result.enters_tapped,
                &mut events,
            )?;
            super::lifecycle::retain_token_child(
                &mut events,
                &mut lifecycle_children,
                entry_observation,
            );
            if ctx.decision_maker.awaiting_choice() {
                return Ok(crate::effects::SimultaneousEffectCommit::finished(
                    crate::effects::CompletedEffectOutputs::aggregate_only(
                        EffectOutcome::with_objects(Vec::new()),
                    ),
                ));
            }
            if let Some(Some(target)) = proposal.original_attack_targets.get(index)
                && crate::effects::combat::can_enter_attacking(game, entered_id)
            {
                game.add_entering_attacker(entered_id, target.clone());
            }
            if let Some(attacker) = blocking_attacker {
                crate::effects::combat::add_blocker_after_declaration(game, entered_id, attacker, true);
            }
        }
    }

    game.set_grouped_entrant(None);
    let mut actual_creation = replacement.clone();
    actual_creation.count = created_ids.len() as u32;
    actual_creation.token = Some(token_preview);
    let additional_ids = create_replacement_additional_tokens(
        game,
        ctx,
        controller_id,
        &mut actual_creation,
        &super::lifecycle::AdditionalTokenInstructions {
            entry_attachment_plan: entry_attachment_plan.clone(),
            enters_tapped: effect.enters_tapped,
            suppress_aura_attachment_choice: effect.suppress_aura_attachment_choice,
            entry: entry_options,
            prepared_attack_targets: (effect.enters_attacking
                || proposal.configured_attack_player.is_some())
            .then_some(proposal.additional_attack_targets),
            blocking_attacker,
            operation_grants: proposal.token_grants.clone(),
            ..Default::default()
        },
        &mut events,
        &mut entry_receipts,
        &mut attachment_receipts,
        &mut lifecycle_children,
        &mut entry_outputs,
    )?;
    if ctx.decision_maker.awaiting_choice() {
        return Ok(crate::effects::SimultaneousEffectCommit::finished(
            crate::effects::CompletedEffectOutputs::aggregate_only(EffectOutcome::count(0)),
        ));
    }
    created_ids.extend(additional_ids);
    if !crate::effects::zones::order_simultaneous_creation_entry_timestamps(game, ctx, &created_ids)? {
        return Ok(crate::effects::SimultaneousEffectCommit::finished(
            crate::effects::CompletedEffectOutputs::aggregate_only(EffectOutcome::with_objects(Vec::new())),
        ));
    }
    super::lifecycle::publish_created_token_groups(
        game, ctx, actual_creation, &mut events, pending_start, &created_ids,
    );
    // Cleanup belongs to every original, including added/substituted groups,
    // before a completion is allowed to remove the effect's source or a copy.
    for &id in &created_ids {
        if game
            .object(id)
            .is_some_and(|object| object.zone == Zone::Battlefield)
        {
            if let Some(player) = proposal.required_attack_player {
                game.effect_store.attack_player_requirements.push((
                    id,
                    player,
                    game.turn.turn_number,
                ));
            }
            let cleanup = schedule_token_cleanup_with_outputs(
                game,
                ctx,
                id,
                controller_id,
                proposal.cleanup.clone(),
            )?;
            super::lifecycle::retain_token_child(&mut events, &mut lifecycle_children, cleanup);
        }
    }
    let haste_recipients = if effect.has_haste && effect.haste_followup_reference_surface.is_some()
    {
        created_ids.clone()
    } else {
        Vec::new()
    };
    super::capture_named_action_created_objects(game, ctx, &created_ids)?;
    let mut original = EffectOutcome::with_objects(created_ids.clone())
        .with_result_objects(created_ids).with_events(events);
    if ctx.pending_entry_attachment.is_some() {
        original.execution_facts.push(crate::effect::ExecutionFact::EntryAttachments(attachment_receipts));
    }
    let mut outcome = super::lifecycle::compose_token_original(original, lifecycle_children);
    outcome.retain_published_references(entry_outputs);
    Ok(crate::effects::SimultaneousEffectCommit {
        outcome,
        completion: Some(super::lifecycle::token_instruction_completion_with_haste(
            proposal.instruction.take(),
            entry_receipts,
            programs,
            haste_recipients,
        )),
    })
}

crate::effect_defaults!(CreateTokenCopyEffect => CreateTokenCopyEffect;
    CostCapability, ManaProductionCapability, EffectForecast
);

impl crate::effects::EffectStructure for CreateTokenCopyEffect {
    fn visit_child_effects(&self, visitor: &mut dyn FnMut(&crate::effect::Effect)) {
        for ability in &self.granted_static_abilities {
            crate::ability::visit_static_owned_effects(ability, visitor);
        }
    }
}

impl crate::effects::TargetingCapability for CreateTokenCopyEffect {
    fn get_target_spec(&self) -> Option<&ChooseSpec> {
        // "Create a token that's a copy of a permanent you control" chooses
        // on resolution; only a `Target` spec is announced (CR 115.1, 601.2c).
        self.target.is_target().then_some(&self.target)
    }

    fn target_description(&self) -> &'static str {
        "permanent to copy"
    }
}

impl crate::effects::PreparedActionCapability for CreateTokenCopyEffect {
    fn supports_simultaneous_player_action(&self) -> bool {
        true
    }

    fn prepare_simultaneous_player_action(
        &self,
        game: &GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<Box<dyn crate::effects::SimultaneousEffectProposal>, ExecutionError> {
        // Each player chooses in APNAP order against the same public
        // battlefield, before any tokens enter. A player without a donor
        // does nothing and cannot prevent the others from creating tokens.
        let mut selected;
        let effect = if let Some(spec) = copy_choice_spec(self)
            && let ChooseSpec::Object(filter) = spec.base()
            && filter.zone.is_none_or(|zone| zone == Zone::Battlefield)
            && spec.count() == crate::effect::ChoiceCount::exactly(1)
        {
            let controller = resolve_player_filter(game, &self.controller, ctx)?;
            if crate::effects::helpers::candidate_object_ids_for_filter(game, filter, ctx).is_empty() {
                return Ok(Box::new(empty_token_copy_proposal(self, controller)));
            }
            let chosen = crate::effects::helpers::resolve_objects_for_effect(
                &mut game.clone(), ctx, &spec,
            )?;
            let Some(&id) = chosen.first() else {
                return Ok(Box::new(empty_token_copy_proposal(self, controller)));
            };
            selected = self.clone();
            selected.target = ChooseSpec::SpecificObject(id);
            &selected
        } else {
            self
        };
        let mut proposal = prepare_token_copy_proposal(effect, game, ctx)?;
        proposal.charge_instruction = true;
        Ok(Box::new(proposal))
    }
}

impl EffectExecutor for CreateTokenCopyEffect {
    #[crate::effects::project_effect_outcome]
    fn execute_with_outputs(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
        super::lifecycle::execute_token_instruction_with_pending_value(
            game,
            ctx,
            || {
                crate::effects::CompletedEffectOutputs::aggregate_only(EffectOutcome::with_objects(
                    Vec::new(),
                ))
            },
            |game, ctx| execute_token_instruction(self, game, ctx),
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::ability::AbilityKind;
    use crate::card::{CardBuilder, PowerToughness};
    use crate::cards::{CardDefinition, CardDefinitionBuilder};
    use crate::effects::ResolvedTarget;
    use crate::ids::{CardId, ObjectId, PlayerId};
    use crate::mana::{ManaCost, ManaSymbol};
    use crate::object::CounterType;
    use crate::object::ObjectKind;
    use crate::snapshot::ObjectSnapshot;
    use crate::static_abilities::{StaticAbility, StaticAbilityId};
    use crate::tag::TagKey;
    use crate::target::{ChooseSpecSurfaceHint, ObjectFilter, SacrificedObjectKind};
    use crate::test_prelude::*;
    use crate::types::{CardType, Subtype};

    fn setup_game() -> GameState {
        crate::tests::test_helpers::setup_two_player_game()
    }

    #[test]
    fn copy_pt_exception_removes_cda_but_mutate_preserves_it() {
        for mutate in [false, true] {
            let mut game = setup_game();
            let alice = PlayerId::from_index(0);
            let definition = CardDefinitionBuilder::new(CardId::new(), "Counting creature")
                .card_types(vec![CardType::Creature])
                .power_toughness(PowerToughness::fixed(0, 0))
                .with_ability(Ability::static_ability(StaticAbility::characteristic_defining_pt(
                    Value::Count(ObjectFilter::creature().you_control()),
                    Value::Count(ObjectFilter::creature().you_control()),
                )))
                .with_ability(Ability::static_ability(StaticAbility::flying()))
                .build();
            let original = game.create_object_from_definition(&definition, alice, Zone::Battlefield);
            create_creature(&mut game, "Other creature", alice);
            if mutate {
                let card = make_creature_card(900, "Mutating top");
                let spell = game.create_object_from_card(&card, alice, Zone::Stack);
                assert_eq!(game.merge_mutating_creature_spell(spell, original, true), Some(original));
                assert_eq!(game.object(original).unwrap().base_power, Some(PtValue::Fixed(3)));
            }
            assert_eq!(game.calculated_power(original), Some(2));
            let copy = |game: &mut GameState, source, exception| {
                let mut effect = CreateTokenCopyEffect::one(ChooseSpec::SpecificObject(source));
                if exception {
                    effect = effect.set_base_power_toughness(1, 1);
                }
                let mut ctx = ExecutionContext::new_default(source, alice);
                let outcome = effect.execute(game, &mut ctx).unwrap();
                let crate::effect::OutcomeValue::Objects(ids) = outcome.value else { panic!("copy token"); };
                ids[0]
            };
            let token = copy(&mut game, original, true);
            assert_eq!(game.calculated_power(token), Some(1), "mutated source: {mutate}");
            assert_eq!(game.calculated_toughness(token), Some(1));
            assert_eq!(game.object(token).unwrap().abilities.len(), 1, "flying survives, CDA does not");
            let second = copy(&mut game, token, false);
            assert_eq!(game.calculated_power(second), Some(1));
            let ordinary = copy(&mut game, original, false);
            assert_eq!(game.calculated_power(ordinary), Some(5), "ordinary copies retain the dynamic CDA");
            assert_eq!(game.calculated_power(original), Some(5), "copy exceptions do not change the donor");
        }
    }

    fn make_creature_card(card_id: u32, name: &str) -> crate::card::Card {
        CardBuilder::new(CardId::from_raw(card_id), name)
            .mana_cost(ManaCost::from_pips(vec![
                vec![ManaSymbol::Generic(2)],
                vec![ManaSymbol::Green],
            ]))
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(3, 3))
            .build()
    }

    fn create_creature(game: &mut GameState, name: &str, controller: PlayerId) -> ObjectId {
        let id = game.new_object_id();
        let card = make_creature_card(id.0 as u32, name);
        let obj = Object::from_card(id, &card, controller, Zone::Battlefield);
        game.add_object(obj);
        id
    }

    fn create_planeswalker(game: &mut GameState, name: &str, controller: PlayerId) -> ObjectId {
        let id = game.new_object_id();
        let card = CardBuilder::new(CardId::from_raw(id.0 as u32), name)
            .card_types(vec![CardType::Planeswalker])
            .build();
        let obj = Object::from_card(id, &card, controller, Zone::Battlefield);
        game.add_object(obj);
        id
    }

    fn treasure_token_definition() -> CardDefinition {
        CardDefinitionBuilder::new(CardId::new(), "Treasure")
            .token()
            .card_types(vec![CardType::Artifact])
            .subtypes(vec![Subtype::Treasure])
            .build()
    }

    fn fancy_treasure_token_definition() -> CardDefinition {
        CardDefinitionBuilder::new(CardId::new(), "Fancy Treasure")
            .token()
            .card_types(vec![CardType::Artifact])
            .subtypes(vec![Subtype::Treasure])
            .build()
    }

    fn clue_token_definition() -> CardDefinition {
        CardDefinitionBuilder::new(CardId::new(), "Clue")
            .token()
            .card_types(vec![CardType::Artifact])
            .subtypes(vec![Subtype::Clue])
            .build()
    }

    fn xorn_definition() -> CardDefinition {
        let oracle = "If you would create one or more Treasure tokens, instead create those tokens plus an additional Treasure token.";
        CardDefinitionBuilder::new(CardId::new(), "Xorn")
            .card_types(vec![CardType::Creature])
            .subtypes(vec![Subtype::Elemental])
            .oracle_text(oracle)
            .with_ability(crate::ability::Ability::static_ability(
                StaticAbility::add_token_creation_replacement(
                    PlayerFilter::You,
                    ObjectFilter::default().with_subtype(Subtype::Treasure),
                    ironsmith_core::AdditionalTokenKind::Treasure,
                    1,
                    oracle.to_string(),
                ),
            ))
            .build()
    }

    #[test]
    fn multiple_copy_sources_share_replacements_and_one_instruction_budget() {
        for mode in 0..3 {
            let mut game = setup_game();
            let player = PlayerId::from_index(0);
            let first = game.create_object_from_definition(&fancy_treasure_token_definition(), player, Zone::Battlefield);
            let second = game.create_object_from_definition(&treasure_token_definition(), player, Zone::Battlefield);
            if mode == 1 {
                let doubler = CardDefinitionBuilder::new(CardId::new(), "Group doubler")
                    .card_types(vec![CardType::Enchantment])
                    .with_ability(Ability::static_ability(StaticAbility::double_token_creation_replacement(
                        PlayerFilter::You, "Double tokens".into(),
                    ))).build();
                game.create_object_from_definition(&doubler, player, Zone::Battlefield);
            } else if mode == 2 {
                game.create_object_from_definition(&xorn_definition(), player, Zone::Battlefield);
            }
            game.refresh_continuous_state().unwrap();
            game.set_token_creation_limits(super::super::resources::TokenCreationLimits {
                max_instructions: 1, max_nesting: 1, ..Default::default()
            });
            let mut ctx = ExecutionContext::new_default(first, player);
            ctx.set_tagged_objects("copy_members", [first, second].iter()
                .map(|id| ObjectSnapshot::from_object(game.object(*id).unwrap(), &game)).collect());
            let mut effect = CreateTokenCopyEffect::one(ChooseSpec::tagged("copy_members"));
            effect.entry_counters.push(ironsmith_core::BattlefieldEntryCounterSpec::new(
                CounterType::Charge, 2, ironsmith_core::BattlefieldEntryCounterSurface::Inline,
            ));
            let result = effect.execute(&mut game, &mut ctx).unwrap();
            let crate::effect::OutcomeValue::Objects(ids) = result.value else { panic!("missing created objects") };
            assert_eq!(ids.len(), [2, 4, 3][mode]);
            let mut names = ids.iter().map(|id| game.object(*id).unwrap().name.to_string()).collect::<Vec<_>>();
            names.sort();
            let expected = match mode {
                0 => vec!["Fancy Treasure", "Treasure"],
                1 => vec!["Fancy Treasure", "Fancy Treasure", "Treasure", "Treasure"],
                _ => vec!["Fancy Treasure", "Treasure", "Treasure Token"],
            };
            assert_eq!(names, expected);
            assert_eq!(ids.iter().filter(|id| game.counter_count(**id, CounterType::Charge) == 2).count(), if mode == 1 { 4 } else { 2 });
            assert!(ids.iter().all(|id| game.current_controller(*id) == Some(player)));
        }
    }

    #[test]
    fn copy_followups_apply_to_additional_replacement_tokens() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        game.create_object_from_definition(&xorn_definition(), alice, Zone::Battlefield);
        let original = game.create_object_from_definition(
            &treasure_token_definition(),
            alice,
            Zone::Battlefield,
        );
        game.refresh_continuous_state().expect("test continuous state refresh succeeds");
        let mut effect = CreateTokenCopyEffect::one(ChooseSpec::SpecificObject(original))
            .sacrifice_at_next_end_step(true);
        effect.must_attack_player_this_turn = Some(PlayerFilter::Specific(bob));
        let mut ctx = ExecutionContext::new_default(original, alice);
        let outcome = effect.execute(&mut game, &mut ctx).unwrap();
        let crate::effect::OutcomeValue::Objects(ids) = outcome.value else {
            panic!("missing tokens")
        };
        assert_eq!(ids.len(), 2);
        assert_eq!(game.effect_store.delayed_triggers.len(), 2);
        for id in ids {
            assert_eq!(
                game.required_attack_players_this_turn(id)
                    .collect::<Vec<_>>(),
                vec![bob]
            );
        }
    }

    #[test]
    fn test_create_token_copy() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let creature_id = create_creature(&mut game, "Grizzly Bears", alice);
        let source = game.new_object_id();

        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![ResolvedTarget::Object(creature_id)]);

        let effect = CreateTokenCopyEffect::one(ChooseSpec::creature());
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        if let crate::effect::OutcomeValue::Objects(ids) = result.value {
            assert_eq!(ids.len(), 1);
            let token = game.object(ids[0]).unwrap();
            assert_eq!(token.name, "Grizzly Bears");
            assert_eq!(token.kind, ObjectKind::Token);
            assert_eq!(token.power(), Some(3));
            assert_eq!(token.toughness(), Some(3));
        } else {
            panic!("Expected Objects result");
        }
    }

    #[test]
    fn sacrificed_copy_source_uses_cost_time_lki_after_zone_change() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let creature_id = create_creature(&mut game, "Battlefield Form", alice);
        let snapshot = ObjectSnapshot::from_object_with_calculated_characteristics(
            game.object(creature_id).expect("sacrifice source exists"),
            &game,
        );
        let graveyard_id = game
            .move_object(
                creature_id,
                Zone::Graveyard,
                crate::events::EventCause::effect(),
            )
            .expect("sacrifice source moves");
        game.object_mut(graveyard_id)
            .expect("moved card exists")
            .name = "Graveyard Form".into();

        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);
        ctx.set_tagged_objects("sacrifice_cost_0", vec![snapshot]);
        let target = ChooseSpec::Tagged(TagKey::from("sacrifice_cost_0")).with_surface_hint(
            ChooseSpecSurfaceHint::SacrificedObject(SacrificedObjectKind::Creature),
        );

        let result = CreateTokenCopyEffect::one(target)
            .execute(&mut game, &mut ctx)
            .expect("copy sacrificed creature from LKI");
        let crate::effect::OutcomeValue::Objects(ids) = result.value else {
            panic!("expected copied token");
        };
        assert_eq!(
            game.object(ids[0]).expect("token exists").name,
            "Battlefield Form"
        );
    }

    #[test]
    fn copy_exception_keyword_reaches_the_token_rules_text() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let definition = CardDefinitionBuilder::new(CardId::new(), "Flying original")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .with_ability(Ability::static_ability(StaticAbility::flying()))
            .build();
        let original = game.create_object_from_definition(&definition, alice, Zone::Battlefield);
        let effect = CreateTokenCopyEffect::one(ChooseSpec::SpecificObject(original))
            .grant_static_ability(StaticAbility::menace());
        let mut ctx = ExecutionContext::new_default(original, alice);
        let result = effect.execute(&mut game, &mut ctx).unwrap();
        let crate::effect::OutcomeValue::Objects(ids) = result.value else {
            panic!("Expected Objects result");
        };
        let token = game.object(ids[0]).unwrap();
        let lines: Vec<&str> = token.compiled_card_text.lines().collect();
        assert_eq!(lines.last(), Some(&"Menace"), "{lines:?}");
        assert_eq!(lines.len(), 2, "the copied line stays: {lines:?}");
        assert_eq!(token.ability_labels.len(), token.abilities.len());
        assert_eq!(token.ability_labels.last().map(String::as_str), Some("Menace"));
    }

    #[test]
    fn test_create_token_copy_with_haste() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let creature_id = create_creature(&mut game, "Baneslayer Angel", alice);
        let source = game.new_object_id();

        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![ResolvedTarget::Object(creature_id)]);

        let effect = CreateTokenCopyEffect::with_haste(ChooseSpec::creature());
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        if let crate::effect::OutcomeValue::Objects(ids) = result.value {
            let token = game.object(ids[0]).unwrap();
            // Token should have haste ability
            let has_haste = token.abilities.iter().any(|a| {
                if let AbilityKind::Static(s) = &a.kind {
                    s.has_haste()
                } else {
                    false
                }
            });
            assert!(has_haste, "Token should have haste");
        } else {
            panic!("Expected Objects result");
        }
    }

    #[test]
    fn test_create_token_copy_can_clear_mana_cost_and_add_embalm_modifiers() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source_card = CardBuilder::new(CardId::from_raw(100), "Angel of Sanctions")
            .mana_cost(ManaCost::from_pips(vec![
                vec![ManaSymbol::Generic(3)],
                vec![ManaSymbol::White],
                vec![ManaSymbol::White],
            ]))
            .card_types(vec![CardType::Creature])
            .subtypes(vec![crate::types::Subtype::Angel])
            .power_toughness(PowerToughness::fixed(3, 4))
            .build();
        let source_id = game.new_object_id();
        let source = Object::from_card(source_id, &source_card, alice, Zone::Graveyard);
        game.add_object(source);

        let mut ctx = ExecutionContext::new_default(source_id, alice);
        let effect = CreateTokenCopyEffect::new(ChooseSpec::Source, 1, PlayerFilter::You)
            .set_colors(crate::color::ColorSet::WHITE)
            .added_subtype(crate::types::Subtype::Zombie)
            .without_mana_cost();
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        let crate::effect::OutcomeValue::Objects(ids) = result.value else {
            panic!("Expected Objects result");
        };
        let token = game.object(ids[0]).expect("token should exist");
        assert_eq!(token.name, "Angel of Sanctions");
        assert_eq!(token.mana_cost, None);
        assert_eq!(token.colors(), crate::color::ColorSet::WHITE);
        assert!(token.subtypes.contains(&crate::types::Subtype::Angel));
        assert!(token.subtypes.contains(&crate::types::Subtype::Zombie));
    }

    #[test]
    fn test_create_token_copy_with_haste_is_seen_by_etb_replacements() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let creature_id = create_creature(&mut game, "Swift Probe", alice);
        let source = game.new_object_id();

        let haste_matters = CardDefinitionBuilder::new(CardId::new(), "Haste Matters")
            .card_types(vec![CardType::Enchantment])
            .with_ability(Ability::static_ability(
                StaticAbility::enters_with_counters_for_filter(
                    ObjectFilter::creature().with_static_ability(StaticAbilityId::Haste),
                    CounterType::Vigilance,
                    1,
                ),
            ))
            .build();
        game.create_object_from_definition(&haste_matters, alice, Zone::Battlefield);

        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![ResolvedTarget::Object(creature_id)]);

        let effect = CreateTokenCopyEffect::with_haste(ChooseSpec::creature());
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        let crate::effect::OutcomeValue::Objects(ids) = result.value else {
            panic!("Expected Objects result");
        };
        let token = game.object(ids[0]).expect("token should exist");
        assert_eq!(
            token.counters.get(&CounterType::Vigilance).copied(),
            Some(1),
            "ETB replacement effects should see the token's granted haste while it is being created"
        );
    }

    #[test]
    fn test_create_token_copy_tapped() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let creature_id = create_creature(&mut game, "Serra Angel", alice);
        let source = game.new_object_id();

        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![ResolvedTarget::Object(creature_id)]);

        let effect = CreateTokenCopyEffect::tapped(ChooseSpec::creature());
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        if let crate::effect::OutcomeValue::Objects(ids) = result.value {
            assert!(game.is_tapped(ids[0]), "Token should enter tapped");
        } else {
            panic!("Expected Objects result");
        }
    }

    #[test]
    fn test_create_multiple_token_copies() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let creature_id = create_creature(&mut game, "Llanowar Elves", alice);
        let source = game.new_object_id();

        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![ResolvedTarget::Object(creature_id)]);

        let effect = CreateTokenCopyEffect::new(ChooseSpec::creature(), 3, PlayerFilter::You);
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        if let crate::effect::OutcomeValue::Objects(ids) = result.value {
            assert_eq!(ids.len(), 3);
            for id in ids {
                let token = game.object(id).unwrap();
                assert_eq!(token.name, "Llanowar Elves");
                assert_eq!(token.kind, ObjectKind::Token);
            }
        } else {
            panic!("Expected Objects result");
        }
    }

    #[test]
    fn create_token_copy_replacement_doubles_token_copies_created_under_your_control() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let creature_id = create_creature(&mut game, "Grizzly Bears", alice);
        let source = game.new_object_id();
        let doubler = CardDefinitionBuilder::new(CardId::new(), "Token Doubler")
            .card_types(vec![CardType::Enchantment])
            .with_ability(Ability::static_ability(
                StaticAbility::double_token_creation_replacement(
                    PlayerFilter::You,
                    "If an effect would create one or more tokens under your control, it creates twice that many of those tokens instead.".to_string(),
                ),
            ))
            .build();
        game.create_object_from_definition(&doubler, alice, Zone::Battlefield);
        game.refresh_continuous_state().expect("test continuous state refresh succeeds");

        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![ResolvedTarget::Object(creature_id)]);

        let result = CreateTokenCopyEffect::one(ChooseSpec::creature())
            .execute(&mut game, &mut ctx)
            .unwrap();

        let crate::effect::OutcomeValue::Objects(ids) = result.value else {
            panic!("Expected Objects result");
        };
        assert_eq!(ids.len(), 2);
        assert!(ids.iter().all(|id| {
            game.object(*id).is_some_and(|token| {
                token.name == "Grizzly Bears" && token.kind == ObjectKind::Token
            })
        }));
    }

    #[test]
    fn xorn_adds_one_token_when_copying_a_treasure_token() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let treasure_id = game.create_object_from_definition(
            &fancy_treasure_token_definition(),
            alice,
            Zone::Battlefield,
        );
        let source = game.new_object_id();
        game.create_object_from_definition(&xorn_definition(), alice, Zone::Battlefield);
        game.refresh_continuous_state().expect("test continuous state refresh succeeds");

        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![ResolvedTarget::Object(treasure_id)]);
        let effect = CreateTokenCopyEffect::new(
            ChooseSpec::Object(ObjectFilter::artifact().with_subtype(Subtype::Treasure)),
            1,
            PlayerFilter::You,
        );
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        let crate::effect::OutcomeValue::Objects(ids) = result.value else {
            panic!("Expected Objects result");
        };
        assert_eq!(ids.len(), 2, "Xorn should add one Treasure token");
        let copied_count = ids
            .iter()
            .filter(|id| {
                game.object(**id)
                    .is_some_and(|token| token.name == "Fancy Treasure")
            })
            .count();
        let normal_count = ids
            .iter()
            .filter(|id| {
                game.object(**id)
                    .is_some_and(|token| token.name == "Treasure Token")
            })
            .count();
        assert_eq!(
            copied_count, 1,
            "the original token copy should be preserved"
        );
        assert_eq!(normal_count, 1, "Xorn should add one normal Treasure token");
        assert!(ids.iter().all(|id| {
            game.object(*id).is_some_and(|token| {
                token.kind == ObjectKind::Token
                    && token.subtypes.contains(&Subtype::Treasure)
                    && game.controller_of(token) == alice
            })
        }));
    }

    #[test]
    fn xorn_does_not_add_tokens_when_copying_non_treasure_tokens() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let clue_id =
            game.create_object_from_definition(&clue_token_definition(), alice, Zone::Battlefield);
        let source = game.new_object_id();
        game.create_object_from_definition(&xorn_definition(), alice, Zone::Battlefield);
        game.refresh_continuous_state().expect("test continuous state refresh succeeds");

        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![ResolvedTarget::Object(clue_id)]);
        let effect = CreateTokenCopyEffect::new(
            ChooseSpec::Object(ObjectFilter::artifact().with_subtype(Subtype::Clue)),
            1,
            PlayerFilter::You,
        );
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        let crate::effect::OutcomeValue::Objects(ids) = result.value else {
            panic!("Expected Objects result");
        };
        assert_eq!(ids.len(), 1, "Xorn should ignore non-Treasure token copies");
        let token = game.object(ids[0]).expect("token should exist");
        assert_eq!(token.name, "Clue");
        assert!(token.subtypes.contains(&Subtype::Clue));
    }

    #[test]
    fn xorn_does_not_add_tokens_to_other_players_treasure_token_copies() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let treasure_id = game.create_object_from_definition(
            &treasure_token_definition(),
            bob,
            Zone::Battlefield,
        );
        let source = game.new_object_id();
        game.create_object_from_definition(&xorn_definition(), alice, Zone::Battlefield);
        game.refresh_continuous_state().expect("test continuous state refresh succeeds");

        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![ResolvedTarget::Object(treasure_id)]);
        let effect = CreateTokenCopyEffect::new(
            ChooseSpec::Object(ObjectFilter::artifact().with_subtype(Subtype::Treasure)),
            1,
            PlayerFilter::Specific(bob),
        );
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        let crate::effect::OutcomeValue::Objects(ids) = result.value else {
            panic!("Expected Objects result");
        };
        assert_eq!(
            ids.len(),
            1,
            "Xorn should only affect its controller's Treasure token copies"
        );
        let token = game.object(ids[0]).expect("token should exist");
        assert_eq!(token.name, "Treasure");
        assert_eq!(game.controller_of(token), bob);
    }

    #[test]
    fn test_create_token_copy_no_target() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);

        let effect = CreateTokenCopyEffect::one(ChooseSpec::creature());
        let result = effect.execute(&mut game, &mut ctx);

        assert!(result.is_err(), "Should fail without target");
    }

    #[test]
    fn test_create_token_copy_clone_box() {
        let effect = CreateTokenCopyEffect::one(ChooseSpec::creature());
        let cloned = effect.clone_box();
        assert!(format!("{:?}", cloned).contains("CreateTokenCopyEffect"));
    }

    #[test]
    fn test_create_token_copy_kiki_jiki_style() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let creature_id = create_creature(&mut game, "Pestermite", alice);
        let source = game.new_object_id();

        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![ResolvedTarget::Object(creature_id)]);

        let effect = CreateTokenCopyEffect::kiki_jiki_style(ChooseSpec::creature());
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        if let crate::effect::OutcomeValue::Objects(ids) = result.value {
            let token_id = ids[0];
            let token = game.object(token_id).unwrap();

            // Token should have haste
            let has_haste = token.abilities.iter().any(|a| {
                if let AbilityKind::Static(s) = &a.kind {
                    s.has_haste()
                } else {
                    false
                }
            });
            assert!(has_haste, "Token should have haste");

            // Should have delayed trigger to exile at end of combat
            assert_eq!(game.effect_store.delayed_triggers.len(), 1);
            let delayed = &game.effect_store.delayed_triggers[0];
            assert!(delayed.trigger.display().contains("end of combat"));
            assert!(delayed.one_shot);
            assert_eq!(delayed.target_objects, vec![token_id]);
        } else {
            panic!("Expected Objects result");
        }
    }

    #[test]
    fn test_create_token_copy_enters_attacking() {
        use crate::combat_state::{AttackTarget, AttackerInfo, CombatState};

        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let creature_id = create_creature(&mut game, "Goblin Guide", alice);
        let source = create_creature(&mut game, "Source Attacker", alice);

        // Set up combat with source attacking Bob
        let mut combat = CombatState::default();
        combat.attackers.push(AttackerInfo {
            creature: source,
            target: AttackTarget::Player(bob),
        });
        game.combat = Some(combat);
        game.turn.phase = crate::game_state::Phase::Combat;

        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![ResolvedTarget::Object(creature_id)]);

        let effect = CreateTokenCopyEffect::one(ChooseSpec::creature()).attacking(true);
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        if let crate::effect::OutcomeValue::Objects(ids) = result.value {
            let token_id = ids[0];
            // Token should be added to combat attackers
            let combat = game.combat.as_ref().expect("Combat should still be active");
            assert!(
                combat
                    .attackers
                    .iter()
                    .any(|info| info.creature == token_id),
                "Token should be in combat attackers"
            );
            // Token should be attacking the same target as source
            let token_attacker = combat
                .attackers
                .iter()
                .find(|info| info.creature == token_id)
                .expect("Token should be attacking");
            assert_eq!(
                token_attacker.target,
                AttackTarget::Player(bob),
                "Token should attack the same target as source"
            );
        } else {
            panic!("Expected Objects result");
        }
    }

    #[test]
    fn test_create_token_copy_attacks_chosen_planeswalker_of_iterated_player() {
        use crate::combat_state::{AttackTarget, CombatState};
        use crate::decision::DecisionMaker;

        struct ChooseLastOptionDecisionMaker;
        impl DecisionMaker for ChooseLastOptionDecisionMaker {
            fn decide_options(
                &mut self,
                _game: &GameState,
                ctx: &crate::decisions::context::SelectOptionsContext,
            ) -> Vec<usize> {
                vec![ctx.options.last().map(|option| option.index).unwrap_or(0)]
            }
        }

        let mut game = GameState::new(
            vec![
                "Alice".to_string(),
                "Bob".to_string(),
                "Charlie".to_string(),
            ],
            20,
        );
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let charlie = PlayerId::from_index(2);
        let creature_id = create_creature(&mut game, "Goblin Guide", alice);
        let source = create_creature(&mut game, "Source Attacker", alice);
        let charlie_walker = create_planeswalker(&mut game, "Charlie Walker", charlie);
        game.combat = Some(CombatState::default());
        game.turn.phase = crate::game_state::Phase::Combat;

        let mut dm = ChooseLastOptionDecisionMaker;
        let mut ctx = ExecutionContext::new(source, alice, &mut dm)
            .with_targets(vec![ResolvedTarget::Object(creature_id)]);
        ctx.iteration.iterated_player = Some(charlie);

        let effect = CreateTokenCopyEffect::one(ChooseSpec::creature())
            .attacking_player_or_planeswalker_controlled_by(PlayerFilter::IteratedPlayer);
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        if let crate::effect::OutcomeValue::Objects(ids) = result.value {
            let token_id = ids[0];
            let combat = game.combat.as_ref().expect("Combat should still be active");
            let token_attacker = combat
                .attackers
                .iter()
                .find(|info| info.creature == token_id)
                .expect("Token should be attacking");
            assert_eq!(
                token_attacker.target,
                AttackTarget::Planeswalker(charlie_walker),
                "Token should attack the chosen planeswalker"
            );
        } else {
            panic!("Expected Objects result");
        }
        assert_ne!(bob, charlie, "sanity check");
    }

    #[test]
    fn player_only_attack_mode_does_not_offer_that_players_planeswalkers() {
        use crate::combat_state::{AttackTarget, CombatState};

        let mut game = GameState::new(
            vec![
                "Alice".to_string(),
                "Bob".to_string(),
                "Charlie".to_string(),
            ],
            20,
        );
        let alice = PlayerId::from_index(0);
        let charlie = PlayerId::from_index(2);
        let creature_id = create_creature(&mut game, "Copy Source", alice);
        let source = create_creature(&mut game, "Ability Source", alice);
        let _charlie_walker = create_planeswalker(&mut game, "Charlie Walker", charlie);
        game.combat = Some(CombatState::default());
        game.turn.phase = crate::game_state::Phase::Combat;

        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![ResolvedTarget::Object(creature_id)]);
        ctx.iteration.iterated_player = Some(charlie);
        let result = CreateTokenCopyEffect::one(ChooseSpec::creature())
            .enters_tapped(true)
            .attacking_player(PlayerFilter::IteratedPlayer)
            .execute(&mut game, &mut ctx)
            .expect("create attacking copy");

        let crate::effect::OutcomeValue::Objects(ids) = result.value else {
            panic!("expected copied token");
        };
        let combat = game.combat.as_ref().expect("combat should remain active");
        let token_attacker = combat
            .attackers
            .iter()
            .find(|info| info.creature == ids[0])
            .expect("token should be attacking");
        assert_eq!(token_attacker.target, AttackTarget::Player(charlie));
        assert!(game.is_tapped(ids[0]), "token should enter tapped");
    }

    #[test]
    fn test_composed_myriad_effect_creates_for_each_other_opponent_and_exiles_at_eoc() {
        use crate::combat_state::{AttackTarget, AttackerInfo, CombatState};
        use crate::decision::DecisionMaker;
        use crate::effect::Effect;
        use crate::effects::execute_effect;
        use crate::events::phase::EndOfCombatEvent;
        use crate::triggers::TriggerEvent;

        struct AlwaysYesDecisionMaker;
        impl DecisionMaker for AlwaysYesDecisionMaker {
            fn decide_boolean(
                &mut self,
                _game: &GameState,
                _ctx: &crate::decisions::context::BooleanContext,
            ) -> bool {
                true
            }
        }

        let mut game = GameState::new(
            vec![
                "Alice".to_string(),
                "Bob".to_string(),
                "Charlie".to_string(),
                "Dana".to_string(),
            ],
            20,
        );
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let charlie = PlayerId::from_index(2);
        let dana = PlayerId::from_index(3);
        let source = create_creature(&mut game, "Myriad Source", alice);
        let other_attacker = create_creature(&mut game, "Other Attacker", alice);
        game.combat = Some(CombatState {
            attackers: vec![
                AttackerInfo {
                    creature: source,
                    target: AttackTarget::Player(bob),
                },
                AttackerInfo {
                    creature: other_attacker,
                    target: AttackTarget::Player(charlie),
                },
            ],
            ..CombatState::default()
        });

        game.turn.phase = crate::game_state::Phase::Combat;

        let composed_myriad = Effect::for_players(
            PlayerFilter::excluding(PlayerFilter::Opponent, PlayerFilter::Defending),
            vec![Effect::may(vec![Effect::new(
                CreateTokenCopyEffect::new(ChooseSpec::Source, 1, PlayerFilter::You)
                    .enters_tapped(true)
                    .attacking_player_or_planeswalker_controlled_by(PlayerFilter::IteratedPlayer)
                    .exile_at_eoc(true),
            )])],
        );

        let mut dm = AlwaysYesDecisionMaker;
        let mut ctx = ExecutionContext::new(source, alice, &mut dm).with_defending_player(bob);
        let outcome = execute_effect(&mut game, &composed_myriad, &mut ctx).unwrap();
        assert!(
            outcome.something_happened(),
            "expected composed myriad effect to create at least one token"
        );

        let combat = game.combat.as_ref().expect("combat should exist");
        let token_attackers: Vec<_> = combat
            .attackers
            .iter()
            .filter_map(|info| {
                (info.creature != source && info.creature != other_attacker)
                    .then_some((info.creature, info.target.clone()))
            })
            .collect();
        assert_eq!(token_attackers.len(), 2);

        let mut attacked_players: Vec<_> = token_attackers
            .iter()
            .filter_map(|(_, target)| match target {
                AttackTarget::Player(player) => Some(*player),
                AttackTarget::Planeswalker(_)
                | AttackTarget::Battle(_)
                | AttackTarget::Nothing { .. } => None,
            })
            .collect();
        attacked_players.sort();
        assert_eq!(attacked_players, vec![charlie, dana]);

        let token_ids: Vec<_> = token_attackers.iter().map(|(id, _)| *id).collect();
        let cleanup_trigger_count = game
            .effect_store
            .delayed_triggers
            .iter()
            .filter(|delayed| {
                delayed.trigger.display().contains("end of combat")
                    && delayed.target_objects.len() == 1
                    && token_ids.contains(&delayed.target_objects[0])
            })
            .count();
        assert_eq!(cleanup_trigger_count, 2);

        let mut trigger_queue = crate::triggers::TriggerQueue::new();
        let event = TriggerEvent::new_with_provenance(EndOfCombatEvent::new(), ctx.provenance);
        for entry in crate::triggers::check_delayed_triggers(&mut game, &event) {
            trigger_queue.add(entry);
        }
        crate::game_loop::put_triggers_on_stack(&mut game, &mut trigger_queue)
            .expect("put delayed triggers on stack");
        while !game.stack_is_empty() {
            crate::game_loop::resolve_stack_entry(&mut game).expect("resolve delayed trigger");
        }

        for token_id in token_ids {
            assert!(
                !game.battlefield.contains(&token_id),
                "myriad token should be exiled at end of combat"
            );
        }
    }

    #[test]
    fn test_create_token_copy_uses_source_snapshot_after_zone_change() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = create_creature(&mut game, "Offspring Source", alice);
        let source_snapshot = crate::snapshot::ObjectSnapshot::from_object(
            game.object(source).expect("source exists"),
            &game,
        );

        let moved_id = game
            .move_object_by_effect(source, Zone::Graveyard)
            .expect("source should move to graveyard");
        assert_ne!(
            moved_id, source,
            "zone change should create a new object id"
        );

        let mut ctx =
            ExecutionContext::new_default(source, alice).with_source_snapshot(source_snapshot);
        let effect = CreateTokenCopyEffect::one(ChooseSpec::Source);
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        if let crate::effect::OutcomeValue::Objects(ids) = result.value {
            let token = game.object(ids[0]).expect("token should exist");
            assert_eq!(token.name, "Offspring Source");
            assert_eq!(token.kind, ObjectKind::Token);
            assert_eq!(token.power(), Some(3));
            assert_eq!(token.toughness(), Some(3));
        } else {
            panic!("Expected Objects result");
        }
    }

    #[test]
    fn explicit_starting_loyalty_replaces_copied_loyalty_and_counters() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = create_creature(&mut game, "Copied Walker", alice);
        let walker = game.object_mut(source).expect("source exists");
        walker.card_types = vec![CardType::Planeswalker].into();
        walker.base_loyalty = Some(4);
        walker.counters.insert(CounterType::Loyalty, 4);

        let mut ctx = ExecutionContext::new_default(source, alice);
        let result = CreateTokenCopyEffect::one(ChooseSpec::Source)
            .starting_loyalty(1)
            .execute(&mut game, &mut ctx)
            .unwrap();
        let crate::effect::OutcomeValue::Objects(ids) = result.value else {
            panic!("expected copied token ids");
        };
        let token = game.object(ids[0]).expect("token exists");
        assert_eq!(token.base_loyalty, Some(1));
        assert_eq!(token.counters.get(&CounterType::Loyalty), Some(&1));
    }

    #[test]
    fn test_create_token_copy_uses_target_snapshot_after_zone_change() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let creature_id = create_creature(&mut game, "Returned Copy Target", alice);
        let source = game.new_object_id();

        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![ResolvedTarget::Object(creature_id)]);
        ctx.snapshot_targets(&game);

        let moved_id = game
            .move_object_by_effect(creature_id, Zone::Hand)
            .expect("target should move to hand");
        assert_ne!(
            moved_id, creature_id,
            "zone change should create a new object id"
        );

        let effect = CreateTokenCopyEffect::one(ChooseSpec::target(ChooseSpec::creature()));
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        if let crate::effect::OutcomeValue::Objects(ids) = result.value {
            let token = game.object(ids[0]).expect("token should exist");
            assert_eq!(token.name, "Returned Copy Target");
            assert_eq!(token.kind, ObjectKind::Token);
            assert_eq!(token.power(), Some(3));
            assert_eq!(token.toughness(), Some(3));
        } else {
            panic!("Expected Objects result");
        }
    }
}

#[cfg(test)]
mod simultaneous_copy_resource_contract {
    use super::*;
    use crate::effect::Effect;
    use crate::effects::tokens::TokenCreationLimits;
    use crate::target::PlayerFilter;

    fn fixture() -> (GameState, ObjectId) {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into(), "Carol".into()], 20);
        let definition = crate::cards::CardDefinitionBuilder::new(crate::ids::CardId::new(), "Frozen copy source")
            .card_types(vec![CardType::Creature])
            .power_toughness(crate::card::PowerToughness::fixed(2, 3)).build();
        let source = game.create_object_from_definition(&definition, PlayerId(0), Zone::Battlefield);
        game.take_pending_trigger_events();
        (game, source)
    }
    fn action(source: ObjectId) -> crate::effects::ForPlayersEffect {
        let mut copy = CreateTokenCopyEffect::one(ChooseSpec::SpecificObject(source));
        copy.controller = PlayerFilter::IteratedPlayer;
        crate::effects::ForPlayersEffect::new(PlayerFilter::Any, vec![Effect::new(copy)])
    }
    #[test]
    fn copy_siblings_charge_one_instruction_each_across_all_phases() {
        for dispatcher in [false, true] { for maximum in [0, 1, 3] {
            let (mut game, source) = fixture();
            game.set_token_creation_limits(TokenCreationLimits {max_instructions: maximum,
                max_nesting: 1, ..Default::default()});
            let next = game.next_object_id_counter(); let graph = game.provenance_graph().node_count();
            let mut ctx = ExecutionContext::new_default(source, PlayerId(0));
            let effect = action(source);
            let result = if dispatcher { crate::effects::execute_effect(&mut game, &Effect::new(effect), &mut ctx) }
                else { effect.execute(&mut game, &mut ctx) };
            if maximum < 3 {
                assert!(matches!(result, Err(ExecutionError::ResourceLimitExceeded {resource: "token instruction work", ..})), "{result:?}");
                assert_eq!(game.battlefield, vec![source]);
                assert_eq!(game.next_object_id_counter(), next);
                assert_eq!(game.provenance_graph().node_count(), graph);
                assert!(game.effect_store.pending_trigger_events.is_empty());
            } else {
                result.unwrap();
                for player in [PlayerId(0), PlayerId(1), PlayerId(2)] {
                    let copies: Vec<_> = game.battlefield.iter().copied().filter(|id|
                        game.object(*id).is_some_and(|object| matches!(object.kind, crate::object::ObjectKind::Token)) && game.current_controller(*id) == Some(player)).collect();
                    assert_eq!(copies.len(), 1);
                    assert_eq!(game.object(copies[0]).unwrap().name.as_ref(), "Frozen copy source");
                }
            }
        } }
    }
    #[test]
    fn copy_completion_nested_work_keeps_its_permit_and_rolls_back_every_original_on_failure() {
        for maximum in [1, 2] {
            let (mut game, source) = fixture();
            game.set_token_creation_limits(TokenCreationLimits {max_instructions: 4,
                max_nesting: maximum, ..Default::default()});
            let replacement = game.effect_store.replacement_effects.add_one_shot_effect(
                crate::replacement::ReplacementEffect::with_matcher(source, PlayerId(0),
                    crate::events::tokens::matchers::WouldCreateTokensUnderControlMatcher::new(PlayerFilter::You),
                    crate::replacement::ReplacementAction::Additionally(vec![Effect::new(
                        CreateTokenCopyEffect::one(ChooseSpec::SpecificObject(source)),
                    )]),
                ),
            );
            let next = game.next_object_id_counter();
            let mut ctx = ExecutionContext::new_default(source, PlayerId(0));
            let result = action(source).execute(&mut game, &mut ctx);
            if maximum == 1 {
                assert!(matches!(result, Err(ExecutionError::ResourceLimitExceeded {resource: "nested token instructions", ..})), "{result:?}");
                assert_eq!(game.battlefield, vec![source]); assert_eq!(game.next_object_id_counter(), next);
                assert!(game.effect_store.replacement_effects.get_effect(replacement).is_some());
                assert!(game.effect_store.pending_trigger_events.is_empty());
            } else {
                result.unwrap();
                assert_eq!(game.battlefield.iter().filter(|id| matches!(game.object(**id).unwrap().kind, crate::object::ObjectKind::Token)).count(), 4);
                assert!(game.effect_store.replacement_effects.get_effect(replacement).is_none());
            }
        }
    }
}

#[cfg(test)]
mod combined_designation_copy_removal_tests {
    use super::*;
    use crate::{Effect,PlayerFilter};
    #[test]
    fn combined_pairing_and_designation_removal_uses_original_slots_and_exact_identity() {
        use crate::card::PowerToughness;
        use crate::cards::CardDefinitionBuilder;
        let player=PlayerId::from_index(0);
        let definition=CardDefinitionBuilder::new(crate::ids::CardId::new(),"Explicitly designated source")
            .card_types(vec![crate::types::CardType::Creature]).power_toughness(PowerToughness::fixed(4,4))
            .with_ability(Ability::triggered(crate::triggers::Trigger::this_enters_battlefield(),vec![Effect::new(crate::effects::SoulbondPairEffect::new())]))
            .with_ability(Ability::static_ability(StaticAbility::flying()).with_designation("steady craft"))
            .with_ability(Ability::static_ability(StaticAbility::haste()).with_designation("steady crafting"))
            .with_ability(Ability::static_ability(StaticAbility::trample()).with_designation("craft"))
            .build();
        let mut game=GameState::new(vec!["A".into(),"B".into()],20);let host=game.create_object_from_definition(&definition,player,Zone::Battlefield);
        game.object_mut(host).unwrap().ability_labels=vec!["pairing".into(),"excluded".into(),"near name".into(),"short name".into()].into();
        let mut effect=CreateTokenCopyEffect::new(ChooseSpec::SpecificObject(host),1,PlayerFilter::You).loses_soulbond(true);
        effect.removed_ability_designations=vec!["STEADY CRAFT".into()];
        let copy=build_token_copy_object(&effect,ObjectId::from_raw(900000),player,game.object(host),None,host,4,4,None,&[]).unwrap();
        assert_eq!(copy.abilities.len(),2);assert_eq!(copy.ability_labels.as_slice(),["near name","short name"]);
        assert!(copy.abilities.iter().any(|ability|ability.has_designation("steady crafting")));assert!(copy.abilities.iter().any(|ability|ability.has_designation("craft")));assert!(!copy.abilities.iter().any(|ability|ability.has_designation("steady craft")));
    }
}

#[cfg(test)]
mod retained_entry_proposal_owner_tests {
    use super::*;
    use crate::effects::SimultaneousEffectProposal;
    use crate::target::PlayerFilter;
    use crate::effects::tokens::lifecycle::retained_token_entry_attachment_tests::{source_and_creation, bind_hosts, HostChoices};
    #[test]
    fn proposal_prepares_every_exact_entry_before_any_original_and_commit_does_not_prompt() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = crate::ids::PlayerId::from_index(0); let bob = crate::ids::PlayerId::from_index(1);
        let (source, _creation) = source_and_creation(&mut game, alice);
        let (root, meter) = game.begin_token_resource_scope();
        let guard = super::super::resources::TokenInstructionGuard::enter(meter.clone()).unwrap();
        let mut decisions = HostChoices { calls: 0, pending: false, suspend: false };
        let mut ctx = ExecutionContext::new(source, alice, &mut decisions); bind_hosts(&mut ctx, alice, bob);
        let mut effect = CreateTokenCopyEffect::new(ChooseSpec::Source, 2, PlayerFilter::You);
        effect.suppress_aura_attachment_choice = true;
        let mut proposal = prepare_token_copy_proposal(&effect, &game, &mut ctx).unwrap();
        proposal.prepare_original(&mut game, &mut ctx).unwrap();
        assert!(proposal.entry_attachment_plan.is_some());
        assert_eq!(game.battlefield, vec![source], "entry preparation has not committed any original token");
        let receipt = Box::new(proposal).commit_original_with_outputs(&mut game, &mut ctx).unwrap();
        let completed = crate::effects::composition::complete_standalone_original_with_outputs(&mut game, &mut ctx, receipt).unwrap();
        let entries = completed.outcome.entry_attachments().expect("genuine instruction entry facts");
        assert_eq!(entries.len(), 2);
        assert!(entries.iter().all(|entry| entry.choice.performed && entry.choice.target == Some(crate::object::AttachmentTarget::Player(bob))));
        assert_eq!(game.battlefield.len(), 3);
        drop(ctx); assert_eq!(decisions.calls, 2, "original commit consumes host receipts, it never asks again");
        drop(guard); game.end_token_resource_scope(root, &meter);
    }
    #[test]
    fn timed_copy_ability_loss_preserves_the_copiable_text_and_expires() {
        use crate::card::PowerToughness;
        use crate::cards::builders::CardDefinitionBuilder;
        use crate::ids::CardId;
        let mut game=crate::tests::test_helpers::setup_two_player_game();let player=PlayerId::from_index(0);
        let card=CardDefinitionBuilder::new(CardId::new(),"Independent flying donor")
            .card_types(vec![CardType::Creature]).power_toughness(PowerToughness::fixed(2,2))
            .with_ability(Ability::static_ability(StaticAbility::flying())).build();
        let source=game.create_object_from_definition(&card,player,Zone::Battlefield);
        let mut effect=CreateTokenCopyEffect::one(ChooseSpec::SpecificObject(source));
        effect.ability_loss_until=Some(crate::effect::Until::EndOfTurn);
        let result=effect.execute(&mut game,&mut ExecutionContext::new_default(source,player)).unwrap();
        let crate::effect::OutcomeValue::Objects(ids)=result.value else {panic!("actual token receipt")};let token=ids[0];
        assert!(game.current_abilities(token).unwrap().is_empty());
        assert_eq!(game.calculated_copiable_values(token).unwrap().abilities.len(),1);
        crate::turn::execute_cleanup_step(&mut game);
        assert!(game.object_has_static_ability_id(token,crate::static_abilities::StaticAbilityId::Flying));
    }

}
