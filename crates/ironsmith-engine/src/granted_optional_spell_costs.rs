//! Source-owned optional additional casting payments. Acquisition precedes
//! payment; consequence timing is explicit and never inferred from display.
use crate::filter::ObjectFilterExt as _;
use crate::{
    game_state::GameState,
    ids::{ObjectId, PlayerId},
    zone::Zone,
};
use ironsmith_core::StaticAbilityPayload;
use ironsmith_core::static_ability_model::{GrantedOptionalCostPrice, GrantedOptionalCostTiming};
#[path = "granted_optional_spell_costs/recipe_references.rs"]
mod recipe_references;

pub(crate) fn is_provider(ability: &crate::static_abilities::StaticAbility) -> bool {
    let Some(model) = ability.compiled_model() else { return false };
    let payload = match &model.payload {
        StaticAbilityPayload::Conditional { ability, .. } => &ability.payload,
        payload => payload,
    };
    matches!(payload, StaticAbilityPayload::GrantOptionalSpellCost { .. })
}

fn ability_is_provider(ability: &crate::ability::Ability) -> bool {
    matches!(&ability.kind, crate::ability::AbilityKind::Static(rule) if is_provider(rule))
}

fn copiable_has_provider(values: &crate::snapshot::CopiableValues) -> bool {
    values.abilities.iter().any(ability_is_provider)
        || values
            .other_copy_face
            .as_deref()
            .is_some_and(copiable_has_provider)
}

fn effect_cannot_add_provider(effect: &crate::continuous::ContinuousEffect) -> bool {
    use crate::continuous::Modification as M;
    match &effect.modification {
        M::AddAbility(rule) => !is_provider(rule),
        M::AddAbilityGeneric(ability) => !ability_is_provider(ability),
        M::SetAbilities(abilities) => !abilities.iter().any(ability_is_provider),
        M::CopyOf { copiable_values, .. } => !copiable_has_provider(copiable_values),
        M::SetTextBox(_)
        | M::RewriteText(_)
        | M::CopyStaticAbilityVariants { .. }
        | M::MergeComponent { .. } => false,
        M::ChangeController(_)
        | M::ChangeControllerToEffectController
        | M::ChangeText { .. }
        | M::RemoveOptionalTextFragments(_)
        | M::SetName(_)
        | M::InsertNameWords { .. }
        | M::AddCardTypes(_)
        | M::RemoveCardTypes(_)
        | M::SetCardTypes(_)
        | M::AddSubtypes(_)
        | M::AddAllSubtypesOfFamily(_)
        | M::RemoveSubtypes(_)
        | M::RemoveAllSubtypesOfFamily(_)
        | M::SetSubtypes(_)
        | M::SetAuraAttachmentFilter(_)
        | M::AddSupertypes(_)
        | M::RemoveSupertypes(_)
        | M::RemoveAllCreatureTypes
        | M::AddColors(_)
        | M::RemoveColors(_)
        | M::SetColors(_)
        | M::MakeColorless
        | M::CopyActivatedAbilities { .. }
        | M::CopyTriggeredAbilities { .. }
        | M::AddCombatDamageDrawAbility
        | M::RemoveAbility(_)
        | M::RemoveAbilityGeneric { .. }
        | M::RemoveStaticAbilityFamily(_)
        | M::RemoveAllAbilities
        | M::RemoveAllAbilitiesExceptMana
        | M::Restriction(_)
        | M::SetPower { .. }
        | M::SetToughness { .. }
        | M::SetPowerToughness { .. }
        | M::ModifyPower(_)
        | M::ModifyToughness(_)
        | M::ModifyPowerToughness { .. }
        | M::ModifyPowerToughnessValue { .. }
        | M::ModifyPowerToughnessByColorCount { .. }
        | M::SwitchPowerToughness
        | M::RemoveLandRulesTextAbilities
        | M::ModifyPowerToughnessByCreatureTypes { .. }
        | M::SetCreatureTypesFrom { .. } => true,
    }
}

// The summary includes command-zone emblems, counters and the spell itself.
// Layered and temporary grants must still go through the derived lists.
fn can_exclude_providers(game: &GameState, view: &crate::derived_view::DerivedGameView<'_>) -> bool {
    if !game.effect_free_gate_open() {
        return false;
    }
    if view
        .ability_scan_summary()
        .is_some_and(|s| !s.optional_cost_provider)
    {
        return true;
    }
    !game.has_merged_permanents()
        && !game.board_static_summary().optional_cost_provider
        && view.effects().iter().all(effect_cannot_add_provider)
}

pub(crate) fn acquire_for_cast(game: &mut GameState, spell: ObjectId, caster: PlayerId) {
    let Some(mut candidate) = game.object(spell).cloned() else {
        return;
    };
    if candidate.zone != Zone::Stack {
        return;
    }
    if let Some(chars) = game.current_characteristics(spell) {
        candidate.name = chars.name;
        candidate.card_types = chars.card_types;
        candidate.subtypes = chars.subtypes;
        candidate.supertypes = chars.supertypes;
        candidate.color_override = Some(chars.colors);
    }
    let mut grants = Vec::new();
    let mut used_ids = None;
    let view = crate::derived_view::DerivedGameView::new(game);
    if can_exclude_providers(game, &view) {
        return;
    }
    // Derived static lists enforce each source's functional zones, including
    // command-zone emblems and recipient-local stack policies.
    for source in game
        .objects_in_deterministic_order()
        .into_iter()
        .map(|object| object.id)
        .filter(|source| !game.is_phased_out(*source))
    {
        if crate::game_loop::turn_deadline_exceeded() {
            return;
        }
        let Some(object) = game.object(source) else {
            continue;
        };
        let Some(abilities) = view.static_abilities_rc(source) else {
            continue;
        };
        for (ordinal, ability) in abilities.iter().enumerate() {
            let Some(model) = ability.compiled_model() else {
                continue;
            };
            let payload = match &model.payload {
                StaticAbilityPayload::Conditional { ability, .. } => &ability.payload,
                payload => payload,
            };
            let StaticAbilityPayload::GrantOptionalSpellCost {
                filter,
                price,
                reference,
                effects,
                timing,
                generic_reduction,
                local_object_references,
                display,
            } = payload
            else {
                continue;
            };
            if !ability.is_active(game, source) {
                continue;
            }
            if reference
                .discriminator
                .as_deref()
                .is_some_and(|value| value.starts_with("granted-payment-"))
            {
                continue;
            }
            let context = game
                .filter_context_for(game.controller_of(object), Some(source))
                .with_caster(Some(caster))
                .with_prospective_cast(spell);
            let mut filter = filter.clone();
            filter.zone = None;
            if !filter.matches_non_recursive(&candidate, &context, game) {
                continue;
            }
            let mut reference = reference.clone();
            reference.discriminator = Some(format!(
                "granted-payment-{}-{ordinal}-{:?}-{}",
                object.stable_id.0.0,
                ability.instance_id(),
                reference.discriminator.as_deref().unwrap_or("")
            ));
            if used_ids.is_none() {
                used_ids = match recipe_references::used_effect_ids(game, &candidate) {
                    Ok(ids) => Some(ids),
                    Err(error) => {
                        game.record_token_resource_failure(
                            &crate::effects::ExecutionError::IncompleteEvidence(error),
                        );
                        return;
                    }
                };
            }
            let scope = reference
                .discriminator
                .as_deref()
                .expect("assigned occurrence identity");
            let (price, effects, reduction, locals) = match recipe_references::acquire(
                price,
                effects,
                generic_reduction,
                local_object_references,
                scope,
                used_ids
                    .as_mut()
                    .expect("initialized applicable recipe inventory"),
            ) {
                Ok(recipe) => recipe,
                Err(error) => {
                    game.record_token_resource_failure(
                        &crate::effects::ExecutionError::IncompleteEvidence(error),
                    );
                    return;
                }
            };
            let mut marker = crate::static_abilities::StaticAbility::grant_optional_spell_cost(
                crate::target::ObjectFilter::source(),
                price,
                reference,
                effects,
                *timing,
                display.clone(),
            )
            .with_optional_spell_cost_local_references(locals);
            if let Some(amount) = reduction {
                marker = marker.with_optional_spell_cost_reduction(amount);
            }
            grants.push(marker);
        }
    }
    drop(view);
    for grant in grants {
        let reduction = match grant.compiled_model().map(|model| &model.payload) {
            Some(StaticAbilityPayload::GrantOptionalSpellCost {
                generic_reduction, ..
            }) => generic_reduction.clone(),
            _ => None,
        };
        game.grant_incarnation_static_ability(spell, grant);
        if let Some(amount) = reduction {
            game.grant_incarnation_static_ability(
                spell,
                crate::static_abilities::StaticAbility::new(
                    crate::static_abilities::ThisSpellCostReduction::new(
                        amount,
                        crate::static_abilities::ThisSpellCostCondition::Always,
                    ),
                ),
            );
        }
    }
}

fn acquired(game: &GameState, spell: ObjectId) -> Vec<crate::static_abilities::StaticAbility> {
    let view = crate::derived_view::DerivedGameView::new(game);
    view.static_abilities_rc(spell).map(|abilities| abilities.iter().filter(|ability|
        matches!(ability.compiled_model().map(|model| &model.payload),
            Some(StaticAbilityPayload::GrantOptionalSpellCost { reference, .. })
                if reference.discriminator.as_deref().is_some_and(|value| value.starts_with("granted-payment-"))))
        .cloned().collect()).unwrap_or_default()
}

/// Announce ordinary optional costs, including X in a recipient mana-value
/// recipe. Keeping each original X pip makes the price follow the same X
/// announcement without reading an unannounced value as zero.
pub(crate) fn ensure_optional_costs(game: &mut GameState, spell: ObjectId) -> bool {
    let grants = acquired(game, spell);
    let Some(object) = game.object(spell) else {
        return false;
    };
    let mut additions = Vec::new();
    for grant in grants {
        let Some(model) = grant.compiled_model() else {
            continue;
        };
        let StaticAbilityPayload::GrantOptionalSpellCost {
            price,
            reference,
            effects,
            timing,
            display,
            ..
        } = &model.payload
        else {
            continue;
        };
        if object
            .optional_costs
            .iter()
            .any(|cost| cost.reference == *reference)
        {
            continue;
        }
        let price = match price {
            GrantedOptionalCostPrice::Fixed(price) => price.clone(),
            GrantedOptionalCostPrice::GenericManaValue => {
                let base = object.mana_cost.as_deref();
                let mut pips = Vec::new();
                if let Some(base) = base {
                    pips.extend(
                        base.pips()
                            .iter()
                            .filter(|pip| pip.as_slice() == [crate::mana::ManaSymbol::X])
                            .cloned(),
                    );
                }
                crate::cost::TotalCost::mana(
                    crate::mana::ManaCost::from_pips(pips)
                        .add_generic(base.map_or(0, |cost| cost.mana_value())),
                )
            }
        };
        let mut cost = crate::cost::OptionalCost::custom(reference.display_label(), price);
        cost.kind = reference.kind.clone();
        cost.reference = reference.clone();
        let trigger = (*timing == GrantedOptionalCostTiming::CastTrigger).then(|| {
            let ability = crate::ability::Ability {
                kind: crate::ability::AbilityKind::Triggered(crate::ability::TriggeredAbility {
                    trigger: crate::triggers::Trigger::you_cast_this_spell(),
                    effects: crate::resolution::ResolutionProgram::from_effects(effects.clone()),
                    choices: vec![],
                    intervening_if: Some(crate::ConditionExpr::ThisSpellPaidLabel(
                        reference.clone(),
                    )),
                    presentation_label: None,
                }),
                functional_zones: vec![Zone::Stack],
                // The acquired recipe's explicit source attribution is proof;
                // its display label/discriminator and current source keywords are not.
                designations: reference.custom_keyword.iter().cloned().collect(),
            };
            crate::static_abilities::StaticAbility::grant_object_ability_for_filter(
                crate::target::ObjectFilter::source(),
                ability,
                display.clone(),
            )
        });
        additions.push((cost, trigger));
    }
    let changed = !additions.is_empty();
    for (cost, trigger) in additions {
        if let Some(object) = game.object_mut(spell) {
            object.optional_costs.push(cost);
        }
        if let Some(trigger) = trigger {
            game.grant_incarnation_static_ability(spell, trigger);
        }
    }
    changed
}

pub(crate) fn casting_programs(
    game: &GameState,
    spell: ObjectId,
) -> Vec<(
    crate::cost::OptionalCostRef,
    crate::resolution::ResolutionProgram,
)> {
    acquired(game, spell)
        .into_iter()
        .filter_map(|ability| {
            let model = ability.compiled_model()?;
            let StaticAbilityPayload::GrantOptionalSpellCost {
                reference,
                effects,
                timing: GrantedOptionalCostTiming::DuringCasting,
                ..
            } = &model.payload
            else {
                return None;
            };
            Some((
                reference.clone(),
                crate::resolution::ResolutionProgram::from_effects(effects.clone()),
            ))
        })
        .collect()
}
/// Affordability previews acquire exactly the same source recipes as the
/// committing announcement. The hypothetical recipient is never published.
fn preview_for_cast(
    game: &GameState,
    spell: ObjectId,
    caster: PlayerId,
) -> Option<(GameState, crate::object::Object)> {
    let original = game.object(spell)?;
    if original.zone == Zone::Stack {
        return None;
    }
    // Whether any permanent grants an optional spell cost is the same answer
    // for every card a menu asks about on one session root.
    let has_provider = crate::decision::root_flag(
        game,
        crate::decision::RootFlag::OptionalSpellCostProvider,
        || {
            if crate::derived_view::DerivedGameView::settled_ability_scan_summary(game)
                .is_some_and(|s| !s.optional_cost_provider)
            {
                return false;
            }
            let view = crate::derived_view::DerivedGameView::new(game);
            if can_exclude_providers(game, &view) {
                return false;
            }
            crate::perf::work(crate::perf::Work::UnpayableFallbackScan);
            game.objects_in_deterministic_order()
                    .into_iter()
                    .map(|object| object.id)
                    .filter(|source| !game.is_phased_out(*source))
                    .any(|source| {
                        !crate::game_loop::turn_deadline_exceeded()
                            && view.static_abilities_rc(source)
                                .is_some_and(|abilities| abilities.iter().any(is_provider))
                    })
        },
    );
    if !has_provider {
        return None;
    }
    let mut working = game.clone();
    {
        let candidate = working.object_mut(spell)?;
        candidate.zone = Zone::Stack;
        candidate.initial_controller = caster;
    }
    acquire_for_cast(&mut working, spell, caster);
    if !ensure_optional_costs(&mut working, spell) {
        return None;
    }
    if let Err(error) = working.refresh_continuous_state() {
        game.record_token_resource_failure(&crate::effects::ExecutionError::ContinuousDiscovery(
            error,
        ));
        return None;
    }
    let candidate = working.object(spell)?.clone();
    Some((working, candidate))
}

/// Evaluate the complete private proposal inside the isolated ID scope. The
/// projected state is dropped before the boolean escapes this boundary.
pub(crate) fn with_cast_preview(
    game: &GameState,
    spell: &crate::object::Object,
    caster: PlayerId,
    inspect: impl FnOnce(&GameState, &crate::object::Object) -> bool,
) -> bool {
    crate::static_abilities::with_static_ability_preview(|| {
        let projected = preview_for_cast(game, spell.id, caster);
        let game = projected.as_ref().map_or(game, |(game, _)| game);
        let spell = projected.as_ref().map_or(spell, |(_, spell)| spell);
        inspect(game, spell)
    })
}

#[cfg(test)]
mod preview_identity_tests {
    use super::*;
    use crate::{
        ability::Ability,
        cards::builders::CardDefinitionBuilder,
        ids::CardId,
        static_abilities::{StaticAbility, committed_static_allocations_on_thread},
        types::CardType,
    };
    // Test-only complete native definition diagnostics. The assertion reads
    // immutable payloads; it never reparses text or reconstructs execution.
    fn native_definition_snapshots(game: &GameState) -> Vec<(ObjectId, Zone, String)> {
        game.objects_in_deterministic_order().into_iter().map(|object|
            (object.id, object.zone, format!("{:?}", object.to_card_definition()))
        ).collect()
    }
    #[test]
    fn repeated_uncommitted_recipes_preserve_native_state_provider_identity_and_later_commit() {
        let caster = PlayerId(0);
        let mut game = GameState::new(vec!["A".into(), "B".into()], 20);
        let mut reference =
            crate::cost::OptionalCostRef::new(crate::cost::OptionalCostKind::Additional);
        reference.custom_keyword = Some("independent price".into());
        let policy = StaticAbility::grant_optional_spell_cost(
            crate::target::ObjectFilter::enchantment().you_control(),
            GrantedOptionalCostPrice::Fixed(crate::cost::TotalCost::free()),
            reference,
            vec![],
            GrantedOptionalCostTiming::DuringCasting,
            "optional recipe",
        )
        .with_optional_spell_cost_reduction(crate::effect::Value::Fixed(2));
        let provider_identity = policy.instance_id();
        let provider = CardDefinitionBuilder::new(CardId::new(), "Provider")
            .card_types(vec![CardType::Enchantment])
            .with_ability(Ability::static_ability(policy))
            .build();
        let provider = game.create_object_from_definition(&provider, caster, Zone::Battlefield);
        let recipient = CardDefinitionBuilder::new(CardId::new(), "Recipient")
            .card_types(vec![CardType::Enchantment])
            .mana_cost(crate::mana::ManaCost::new().add_generic(2))
            .build();
        let spell = game.create_object_from_definition(&recipient, caster, Zone::Hand);
        let before = native_definition_snapshots(&game);
        let committed_before = committed_static_allocations_on_thread();
        let mut anticipated_references = None;
        for _ in 0..6 {
            assert!(with_cast_preview(
                &game,
                game.object(spell).unwrap(),
                caster,
                |projected, candidate| {
                    assert_eq!(candidate.optional_costs.len(), 1);
                    let references = candidate
                        .optional_costs
                        .iter()
                        .map(|cost| cost.reference.clone())
                        .collect::<Vec<_>>();
                    if let Some(expected) = &anticipated_references {
                        assert_eq!(expected, &references);
                    } else {
                        anticipated_references = Some(references);
                    }
                    assert!(with_cast_preview(
                        projected,
                        candidate,
                        caster,
                        |_, nested| {
                            assert_eq!(nested.optional_costs.len(), candidate.optional_costs.len());
                            true
                        }
                    ));
                    assert!(
                        candidate
                            .temporary_static_ability_grants
                            .iter()
                            .filter_map(|grant| grant.ability_payload.as_ref())
                            .all(|ability| ability.instance_id().is_preview())
                    );
                    true
                }
            ));
            assert_eq!(before, native_definition_snapshots(&game));
        }
        assert_eq!(committed_static_allocations_on_thread(), committed_before);
        assert_eq!(
            game.object(provider)
                .unwrap()
                .abilities
                .iter()
                .find_map(|ability| match &ability.kind {
                    crate::ability::AbilityKind::Static(ability) => Some(ability.instance_id()),
                    _ => None,
                }),
            Some(provider_identity)
        );
        game.object_mut(spell).unwrap().zone = Zone::Stack;
        acquire_for_cast(&mut game, spell, caster);
        assert!(ensure_optional_costs(&mut game, spell));
        let committed = game.object(spell).unwrap();
        assert_eq!(
            committed
                .optional_costs
                .iter()
                .map(|cost| cost.reference.clone())
                .collect::<Vec<_>>(),
            anticipated_references.unwrap()
        );
        assert!(
            committed
                .temporary_static_ability_grants
                .iter()
                .filter_map(|grant| grant.ability_payload.as_ref())
                .all(|ability| !ability.instance_id().is_preview())
        );
        assert!(committed_static_allocations_on_thread() > committed_before);
    }
}
