//! Typed authored-word traversal of complete static definitions.
//!
//! Models are cloned before any edit. Presentation, names, reference/link
//! identities, literal mana symbols and rules implied by keyword abilities
//! survive unchanged. A model with opaque word provenance or a lossy native
//! materialization path is a checked hold, even when the selected word is absent.
//! This owner never compares runtime costs/abilities through rendered equality.

use super::text_change_predicates::{
    rewrite_anthem_count_words, rewrite_choose_spec_words, rewrite_condition_words, rewrite_filter_words,
    rewrite_player_filter_words, rewrite_value_words,
};
use super::text_change_programs::{
    rewrite_ability_words, rewrite_cost_words, rewrite_program_words, rewrite_effect_words,
    rewrite_total_cost_words, rewrite_triggered_ability_words,
};
use super::text_changes::{
    TextChangeDomainError as Error, rewrite_attachment_words, rewrite_core_landwalk_words,
    rewrite_protection_words,
};
use crate::costs::Cost;
use crate::effect::Effect;
use crate::static_abilities::{CompiledStaticAbility, StaticAbilityId};
use crate::triggers::Trigger;
use ironsmith_core::{
    AnthemValue, Condition, ObjectFilter, PlayerFilter, StaticAbilityPayload as P,
    Subtype, TextChange, ThisSpellCostCondition, Value,
};

type AbilityModel = ironsmith_core::Ability<CompiledStaticAbility, Trigger, Effect, Cost>;

fn hold(model: &CompiledStaticAbility) -> Error {
    Error::StaticAbility(model.id.unwrap_or(StaticAbilityId::RuleFallbackText))
}

pub(super) fn replace_mana_color_word(symbol: &mut ironsmith_core::ManaSymbol, change: TextChange) {
    if let Some(mut color) = symbol.unit_color() {
        change.replace_color_word(&mut color);
        *symbol = ironsmith_core::ManaSymbol::from_color(color);
    }
}

fn optional_filter(filter: &mut Option<ObjectFilter>, change: TextChange) -> Result<(), Error> {
    if let Some(filter) = filter { *filter = rewrite_filter_words(filter, change)?; }
    Ok(())
}

fn optional_player(player: &mut Option<PlayerFilter>, change: TextChange) -> Result<(), Error> {
    if let Some(player) = player { *player = rewrite_player_filter_words(player, change)?; }
    Ok(())
}

fn optional_condition(condition: &mut Option<Condition>, change: TextChange) -> Result<(), Error> {
    if let Some(condition) = condition { *condition = rewrite_condition_words(condition, change)?; }
    Ok(())
}

fn optional_value(value: &mut Option<Value>, change: TextChange) -> Result<(), Error> {
    if let Some(value) = value { *value = rewrite_value_words(value, change)?; }
    Ok(())
}

fn subtype_words(subtypes: &mut Vec<Subtype>, change: TextChange) {
    change.replace_subtype_words(subtypes);
}

fn effects_words(effects: &mut Vec<Effect>, change: TextChange) -> Result<(), Error> {
    *effects = effects.iter().map(|effect| effect.with_text_change(change)).collect::<Result<_, _>>()?;
    Ok(())
}

fn statics_words(abilities: &mut Vec<CompiledStaticAbility>, change: TextChange) -> Result<(), Error> {
    *abilities = abilities.iter().map(|ability| rewrite_static_model_words(ability, change))
        .collect::<Result<_, _>>()?;
    Ok(())
}

fn ability_model_words(ability: &mut AbilityModel, change: TextChange) -> Result<(), Error> {
    match &mut ability.kind {
        ironsmith_core::AbilityKind::Static(model) => *model = rewrite_static_model_words(model, change)?,
        ironsmith_core::AbilityKind::Triggered(model) => *model = rewrite_triggered_ability_words(model, change)?,
        ironsmith_core::AbilityKind::Activated(model) => {
            // The activated vocabulary is already identical on both sides.
            // Use its complete owner rather than reconstructing only cost/effects.
            let runtime = crate::ability::Ability {
                kind: crate::ability::AbilityKind::Activated(model.clone()),
                designations: ability.designations.clone(),
                functional_zones: ability.functional_zones.clone(),
            };
            let transformed = rewrite_ability_words(&runtime, change)?;
            let crate::ability::AbilityKind::Activated(rewritten) = transformed.kind else {
                return Err(Error::ActivatedAbility);
            };
            *model = rewritten;
        }
    }
    Ok(())
}

fn abilities_words(abilities: &mut [AbilityModel], change: TextChange) -> Result<(), Error> {
    for ability in abilities { ability_model_words(ability, change)?; }
    Ok(())
}

fn anthem_value_words(value: &mut AnthemValue, change: TextChange) -> Result<(), Error> {
    match value {
        AnthemValue::Fixed(_) => {}
        AnthemValue::Dynamic(value) => *value = rewrite_value_words(value, change)?,
        AnthemValue::PerCount { count, .. } | AnthemValue::CappedPerCount { count, .. } => {
            *count = rewrite_anthem_count_words(count, change)?;
        }
    }
    Ok(())
}

/// The returned model keeps the original id/label and every presentation field.
/// The immutable runtime wrapper owns occurrence identity and memoization.
/// Do not compare this result with the source using `PartialEq`: nested runtime
/// costs can define equality through their rendered text.
pub(crate) fn rewrite_static_model_words(
    model: &CompiledStaticAbility,
    change: TextChange,
) -> Result<CompiledStaticAbility, Error> {
    let mut rewritten = model.clone();
    match &mut rewritten.payload {
        // Keyword names are identities, not color/type words in rules text.
        P::CustomKeywordIdentity { .. } | P::OptionalTextFragments(_) | P::BattlefieldCastPermission { .. } => {},
        P::NamedActionPaymentAlternative { player, effects: body, .. } => {
            *player = rewrite_player_filter_words(player, change)?;
            effects_words(body, change)?;
        }
        P::ActivateAbilitiesAsThoughZone { filter, .. } => {
            *filter = rewrite_filter_words(filter, change)?;
        }
        // Named price identities are opaque; the eligibility filter still
        // contains authored color and type words.
        P::NamedCastingPriceReduction { filter, keywords: _, maximum: _, optional: _ } => {
            *filter = rewrite_filter_words(filter, change)?;
        }
        P::CardCreationSelectionReplacement { operation_label: _, player, replacement, display: _ } => {
            *player = rewrite_player_filter_words(player, change)?;
            if let Some(effect) = rewrite_effect_words(replacement, change)? { *replacement = effect; }
        }
        P::CopySourceSelectionReplacement {player,replacement,..} => {
            *player = rewrite_player_filter_words(player, change)?;
            if let Some(effect)=rewrite_effect_words(replacement, change)? {*replacement=effect;}
        }
        P::TriggerClassEventChoice { class: _, official_keyword: _, event, sources, include_event_source: _, destination_subject: _, maximum: _, optional: _, automatic: _, caused_by_event: _ } => {
            *event = super::text_change_triggers::rewrite_trigger_words(event, change)?;
            if let Some(filter)=sources { *filter = rewrite_filter_words(filter, change)?; }
        }
        P::GrantOptionalSpellCost { filter, price, effects, generic_reduction, .. } => {
            *filter = rewrite_filter_words(filter, change)?;
            if let ironsmith_core::static_ability_model::GrantedOptionalCostPrice::Fixed(cost) = price {
                *cost = rewrite_total_cost_words(cost, change)?;
            }
            effects_words(effects, change)?;
            optional_value(generic_reduction, change)?;
        }
        P::OptionalCostPaymentAlternative { filter, replacement, .. } => {
            *filter = rewrite_filter_words(filter, change)?;
            *replacement = rewrite_total_cost_words(replacement, change)?;
        }
        P::NamedActionFirstThenOtherMode { player, .. } => {
            *player = rewrite_player_filter_words(player, change)?;
        }
        P::NamedActionTokenAbilityGrant { player, abilities, .. } => {
            *player = rewrite_player_filter_words(player, change)?;
            abilities_words(abilities, change)?;
        }
        P::RevealActionOffer { effects, .. } => effects_words(effects, change)?,
        P::IntrinsicImmediateAction { cost, player, condition, effects, .. } => {
            *cost = rewrite_total_cost_words(cost, change)?;
            *player = rewrite_player_filter_words(player, change)?;
            optional_condition(condition, change)?;
            effects_words(effects, change)?;
        }
        // Generic creature/payment words carry no color, land-type or creature-subtype operand.
        P::GenericManaTapPayment { .. } | P::GenericManaTapPaymentProhibition { .. } => {},
        // Sticker-sheet rows are inert on the sheet (CR 123.2).
        P::TicketAbilitySticker { abilities, .. } => abilities_words(abilities, change)?,
        P::TicketPowerToughnessSticker { .. } => {}
        P::DevotionIncrease { .. } => {}
        P::CommanderPairing { .. } => {}
        P::DeckConstructionCopyLimit { .. } => {}
        P::DeckConstructionColorChoice { .. } => {}
        // Read only by deck validation, before the game exists.
        P::CommanderDeckAllowance { .. } => {}
        P::KeywordMarkerMechanic { .. } => {}
        P::Toxic { .. } => {}
        P::DraftRule { .. } => {}
        P::MustAttackDraftNotedPlayers { .. } => {}
        P::MorphCostIncrease { .. } => {}
        P::UnlockCostReduction { .. } => {}
        P::OpponentDiscardThisToBattlefieldWithCounters { .. } => {}
        P::ShuffleIntoOwnersLibraryInstead { .. } => {}
        P::None | P::SelfSubjectSurface { .. } => {
            if !wordless_leaf(model.id) { return Err(hold(model)); }
        }
        P::SourceLineKeywordGroup { .. } | P::SourceLineStaticGroup { .. } => {}
        P::LookAtSourceExiledCards { pair: _, source: _ } => {},
        P::Protection(from) => *from = rewrite_protection_words(from, change)?,
        P::Landwalk(kind) => *kind = rewrite_core_landwalk_words(*kind, change),
        P::PhaseBoundaryPlayerAction { condition, .. } => { *condition = rewrite_condition_words(condition, change)?; }
        P::TriggerEventProjection { sources, subjects, .. } => {
            *sources = rewrite_filter_words(sources, change)?;
            *subjects = rewrite_filter_words(subjects, change)?;
        }
        P::Enchant(filter) => *filter = rewrite_attachment_words(filter, change)?,
        P::HexproofFrom(filter) if crate::static_abilities::is_exactly_all_magic_colors_filter(filter) => {}
        P::HexproofFrom(filter) | P::BandsWithOther(filter)
        | P::AdditionalSpellTargets { filter, .. }
        | P::CanBeBlockedAsThoughBlockersWereUntapped(filter)
        | P::PreventAllCombatDamageToPermanentsMatching(filter)
        | P::PreventAllCombatDamageToAndByPermanentsMatching(filter)
        | P::PreventAllNoncombatDamageToPermanentsMatching(filter)
        | P::PreventAllDamageToPermanentsMatching(filter)
        | P::FlashIfTargetsMatching(filter) | P::RemoveAllAbilities(filter)
        | P::RemoveAllAbilitiesExceptMana(filter) | P::MakeColorless(filter)
        | P::EntersTappedForFilter(filter) | P::EntersUntappedForFilter(filter)
        | P::EntersTappedAndAttackingForFilter(filter)
        | P::GoadMatching { filter } | P::CostIncreaseLife { filter, .. }
        | P::ActivateAbilitiesAsThoughHaste { filter, .. }
        | P::LoyaltyAbilitiesAnyTime { filter }
        | P::UntapDuringEachOtherPlayersUntapStep { filter, .. }
        | P::SetName { filter, .. } | P::AddSupertypes { filter, .. }
        | P::RemoveSupertypes { filter, .. } | P::AddChosenCreatureType { filter, .. }
        | P::AddChosenBasicLandType { filter, .. } | P::AddChosenColor { filter, .. }
        | P::FirstChosenLandTypeBecomesSecond { filter, .. }
        | P::SourceHasAbilityStickerAbilitiesOf { filter, .. }
        | P::SetChosenColor { filter, .. } | P::SetBasePowerToughness { filter, .. }
        | P::SetBasePower { filter, .. } | P::SetBaseToughness { filter, .. }
        | P::AddCardTypes { filter, .. }
        | P::SetCardTypes { filter, .. } | P::AddAllSubtypesOfFamily { filter, .. }
        | P::RevealFromHandAsEnters { filter, .. } | P::RedirectZoneChange { filter, .. }
        | P::DrawReplacementRevealTopMatchingToHandRestBottom { filter, .. }
        | P::DiscardOrRedirectReplacement { filter, .. }
        | P::SacrificeOrRedirectReplacement { filter, .. }
        | P::RevealCardOrEnterTapped { filter, .. } | P::RedirectWouldEnter { filter, .. }
        | P::CanBlockAdditionalForEach { filter, .. }
        | P::GrantSpellKeyword { filter, .. }

        | P::AlternativeCastFromZoneForFilter { filter, .. } => {
            *filter = rewrite_filter_words(filter, change)?;
        }
        P::EventReplacementWithEffects { event, replacement_effects, .. } => {
            use ironsmith_core::ReplacedEventSpec as E;
            match event {
                E::DamageToObject { target, source_filter, .. } => {
                    *target = rewrite_filter_words(target, change)?;
                    optional_filter(source_filter, change)?;
                }
                E::DamageToPlayer { player, source_filter, .. } => {
                    *player = rewrite_player_filter_words(player, change)?;
                    optional_filter(source_filter, change)?;
                }
                E::KeywordAction { player, .. } | E::LifeGain {player, ..} | E::LifeLoss { player } | E::DrawInstruction {player, ..}
                | E::LifeReducedToZeroOrLess {player} | E::LifePayment {player, ..} => *player = rewrite_player_filter_words(player, change)?,
                E::Destroy {target: object} | E::Untap {object, ..} | E::ZoneChange {object, ..}
                | E::ZoneChangeExcluding {object, ..} => *object = rewrite_filter_words(object, change)?,
                E::SourceDestructionRegenerates => {}
            }
            effects_words(replacement_effects, change)?;
        }
        P::ConditionalAttackRequirement { trigger, required } => {
            *trigger = rewrite_filter_words(trigger, change)?;
            *required = rewrite_filter_words(required, change)?;
        }
        P::LegendRuleDoesntApplyToController { filter } => {
            // This id selects a hardcoded token filter in native materialization.
            if model.id == Some(StaticAbilityId::LegendRuleDoesntApplyToControllerTokens) {
                return Err(hold(model));
            }
            *filter = rewrite_filter_words(filter, change)?;
        }
        P::Companion(condition) => {
            if let ironsmith_core::CompanionDeckCondition::CreatureSubtypes(subtypes) = condition {
                subtype_words(subtypes, change);
            }
        }
        P::Anthem(anthem) => {
            optional_filter(&mut anthem.filter, change)?;
            anthem_value_words(&mut anthem.power, change)?;
            anthem_value_words(&mut anthem.toughness, change)?;
            optional_condition(&mut anthem.condition, change)?;
        }
        P::AttachedAbilityGrant(grant) => {
            ability_model_words(&mut grant.ability, change)?;
            abilities_words(&mut grant.additional_abilities, change)?;
            optional_condition(&mut grant.condition, change)?;
        }
        P::GrantObjectAbilityForFilter(grant) => {
            grant.filter = rewrite_filter_words(&grant.filter, change)?;
            ability_model_words(&mut grant.ability, change)?;
            abilities_words(&mut grant.additional_abilities, change)?;
            optional_condition(&mut grant.condition, change)?;
        }
        P::Conditional { ability, condition, implied_words } => {
            if !*implied_words {
                **ability = rewrite_static_model_words(ability, change)?;
                *condition = rewrite_condition_words(condition, change)?;
            }
        }
        P::CopyActivatedAbilities(copy) => copy.filter = rewrite_filter_words(&copy.filter, change)?,
        P::CopyStaticAbilityVariants(copy) => copy.filter = rewrite_filter_words(&copy.filter, change)?,
        P::CopyTriggeredAbilities(copy) => copy.filter = rewrite_filter_words(&copy.filter, change)?,
        P::CostReduction(spec) => {
            spec.filter = rewrite_filter_words(&spec.filter, change)?;
            spec.amount = rewrite_value_words(&spec.amount, change)?;
            optional_condition(&mut spec.condition, change)?;
            if let Some(intersection) = &mut spec.characteristic_intersection {
                intersection.comparison = rewrite_filter_words(&intersection.comparison, change)?;
            }
        }
        P::CostIncrease(spec) => {
            spec.filter = rewrite_filter_words(&spec.filter, change)?;
            spec.amount = rewrite_value_words(&spec.amount, change)?;
            optional_condition(&mut spec.condition, change)?;
        }
        P::CostReductionManaCost(spec) => {
            spec.filter = rewrite_filter_words(&spec.filter, change)?;
            optional_condition(&mut spec.condition, change)?;
        }
        P::CostIncreaseManaCost(spec) => {
            spec.filter = rewrite_filter_words(&spec.filter, change)?;
            optional_condition(&mut spec.condition, change)?;
        }
        P::ThisSpellCostReduction(spec) => {
            spec.amount = rewrite_value_words(&spec.amount, change)?;
            spell_cost_condition_words(&mut spec.condition, change)?;
            optional_filter(&mut spec.affinity_filter, change)?;
        }
        P::ThisSpellCostReductionManaCost(spec) => {
            optional_value(&mut spec.repetitions, change)?;
            spell_cost_condition_words(&mut spec.condition, change)?;
        }
        P::ThisSpellCastRestriction { kind, .. } => {
            // Restore the stored cast-history predicate before visiting its color filter.
            if kind.condition.is_none() && kind.label == "if you cast another green spell this turn" {
                kind.condition = Some(Condition::ValueComparison {
                    left: Value::SpellsCastThisTurnMatching {
                        player: PlayerFilter::You, filter: ObjectFilter::default().with_colors(ironsmith_core::ColorSet::GREEN),
                        exclude_source: true,
                    },
                    operator: ironsmith_core::ValueComparisonOperator::GreaterThan, right: Value::Fixed(0),
                });
            }
            optional_condition(&mut kind.condition, change)?;
        }
        P::ThisSpellXMaximum { maximum, definition, .. } => {
            *maximum = rewrite_value_words(maximum, change)?;
            if let Some(value) = definition { *value = rewrite_value_words(value, change)?; }
        },
        P::ThisSpellXMinimum { minimum, .. } => *minimum = rewrite_value_words(minimum, change)?,
        P::DieRollResultAdjustment(spec) => {
            if (spec.reroll && (spec.life_cost != 0 || spec.amount != 0 || spec.mana_cost.is_none()))
                || (!spec.reroll && spec.mana_cost.is_some()) { return Err(hold(model)); }
            spec.player = rewrite_player_filter_words(&spec.player, change)?;
        }
        P::LevelAbility(level) => statics_words(&mut level.abilities, change)?,
        P::EquipmentGrant(abilities) => statics_words(abilities, change)?,
        P::SoulbondSharedAbility(ability) => **ability = rewrite_static_model_words(ability, change)?,
        P::SoulbondSharedObjectAbility(ability) => ability_model_words(ability, change)?,
        P::RemoveAbilityForFilter { filter, ability, .. } => {
            *filter = rewrite_filter_words(filter, change)?;
            **ability = rewrite_static_model_words(ability, change)?;
        }
        P::RemoveObjectAbilitiesForFilter { filter, abilities, .. } => {
            *filter = rewrite_filter_words(filter, change)?;
            abilities_words(abilities, change)?;
        }
        P::DamageBetweenChosenPlayers { .. } => {},
        P::AddSubtypesAndGrantAbilities { filter, subtypes, abilities, .. } => {
            *filter = rewrite_filter_words(filter, change)?;
            subtype_words(subtypes, change);
            abilities_words(abilities, change)?;
        }
        P::SourceHasFullTextOfTopGraveyardCard { filter, abilities, .. } => {
            *filter = rewrite_filter_words(filter, change)?;
            abilities_words(abilities, change)?;
        }
        P::PreventAllDamageToSelfFromSourcesMatching(spec) => {
            spec.source_filter = rewrite_filter_words(&spec.source_filter, change)?;
        }
        P::RuleRestriction { restriction, additional_restrictions, .. } => {
            restriction_words(restriction, change)?;
            for restriction in additional_restrictions { restriction_words(restriction, change)?; }
        }
        P::PregameAction { effects, .. } => effects_words(effects, change)?,
        P::Ward(cost) | P::Morph(cost) | P::Disguise(cost) | P::Megamorph(cost) => {
            *cost = rewrite_total_cost_words(cost, change)?;
        }
        P::Splice(spec) => spec.cost = rewrite_total_cost_words(&spec.cost, change)?,
        P::Escalate(spec) => spec.cost = rewrite_total_cost_words(&spec.cost, change)?,
        P::CanBlockAsThoughReachForSubtype(subtype) => change.replace_subtype_word(subtype),
        P::TargetingAsThoughNoAbility(spec) => {
            optional_filter(&mut spec.objects, change)?;
            optional_player(&mut spec.players, change)?;
            spec.sources_controlled_by = rewrite_player_filter_words(&spec.sources_controlled_by, change)?;
        }
        P::BlockingAsThoughNoLandwalk(spec) => {
            spec.objects = rewrite_filter_words(&spec.objects, change)?;
            if let Some(kind) = &mut spec.landwalk { *kind = rewrite_core_landwalk_words(*kind, change); }
        }
        P::CantAttackUnlessCondition { condition, .. } => attack_condition_words(condition, change)?,
        P::AttackCost { attackers, cost, .. } => {
            *attackers = rewrite_filter_words(attackers, change)?;
            *cost = rewrite_total_cost_words(cost, change)?;
        }
        P::BlockCost { blockers, attackers, cost, .. } => {
            *blockers = rewrite_filter_words(blockers, change)?;
            *attackers = rewrite_filter_words(attackers, change)?;
            *cost = rewrite_total_cost_words(cost, change)?;
        }
        P::UntapStepLimit { player, filter, .. } => {
            *player = rewrite_player_filter_words(player, change)?;
            *filter = rewrite_filter_words(filter, change)?;
        }
        P::UntapStepChosenCardTypeOnly { player, .. } => {
            *player = rewrite_player_filter_words(player, change)?;
        }
        P::PlayerProtectionFrom { player, source_filter, .. }
        | P::RedirectDamageToSourceController { target_player_filter: player, source_filter, .. } => {
            *player = rewrite_player_filter_words(player, change)?;
            *source_filter = rewrite_filter_words(source_filter, change)?;
        }
        P::SetColors { filter, colors, .. } | P::AddColors { filter, colors } => {
            // ALL also represents the phrase "all colors", without five
            // authored words. The payload has no spelling provenance.
            if colors.count() == 5 { return Err(hold(model)); }
            *filter = rewrite_filter_words(filter, change)?;
            change.replace_color_words(colors);
        }
        P::SetMaximumHandSize { player, .. } | P::ReduceMaximumHandSize { player, .. }
        | P::IncreaseMaximumHandSize { player, .. }
        | P::MaximumHandSizeSevenMinusYourGraveyardCardTypes { player, .. }
        | P::PlayersSkipUpkeep { player } | P::PlayerSkipsDrawStep { player }
        | P::PlayersSkipUntapStep { player }
        | P::PlayersSkipExtraTurns { player } | P::ChoosePlayerAsEnters { filter: player, .. }
        | P::ExileToCounteredExileInsteadOfGraveyard { player, .. }
        | P::PlayerCounterPerTurnLimitReplacement { player_filter: player, .. }
        | P::DoubleTokenCreationReplacement { controller: player, .. }
        | P::RedirectDrawReplacement { drawer: player, .. }
        | P::DoubleLifeChangeReplacement { player, .. } | P::EntersUnderChosenControl(player)
        | P::AddLifeGainReplacement { player, .. } | P::NoMaximumHandSizeFor(player)
        | P::MaximumHandSizeFromSourceCounters { player, .. }
        | P::RevealCardsDrawn { player }
        | P::ExtraDieIgnoreLowest { player, .. }
        | P::ExtraPlanarDieIgnoreOne { player }
        | P::ExtraCoinIgnoreOne { player } | P::FirstCoinBatchHeadsWin { player }
        | P::SearchLimitedToTopCards { searcher: player, .. } => {
            *player = rewrite_player_filter_words(player, change)?;
        }
        P::DuplicateMatchingTriggeredAbilities { source_filter, event_matcher, .. }
        | P::SuppressMatchingTriggeredAbilities { source_filter, event_matcher, .. } => {
            optional_filter(source_filter, change)?;
            if let Some(trigger) = event_matcher { *trigger = trigger.with_text_change(change)?; }
        }
        P::ExertAttack { linked_trigger, .. } => {
            if let Some(trigger) = linked_trigger { *trigger = rewrite_triggered_ability_words(trigger, change)?; }
        }
        P::EnlistAttack { linked_trigger, .. } => {
            *linked_trigger = rewrite_triggered_ability_words(linked_trigger, change)?;
        }
        P::SetBasePowerToughnessValue { filter, power, toughness } => {
            *filter = rewrite_filter_words(filter, change)?;
            *power = rewrite_value_words(power, change)?;
            *toughness = rewrite_value_words(toughness, change)?;
        }
        P::SourceCharacteristicsOfLastExiledCreatureCard { filter, retained_subtypes: subtypes }
        | P::AddSubtypes { filter, subtypes } | P::SetLandSubtypes { filter, subtypes }
        | P::SetCreatureSubtypes { filter, subtypes }
        | P::EntersWithCharacteristicsForFilter { filter, subtypes, .. } => {
            *filter = rewrite_filter_words(filter, change)?;
            subtype_words(subtypes, change);
        }
        P::RemoveCardTypes { filter, condition, .. } => {
            *filter = rewrite_filter_words(filter, change)?;
            optional_condition(condition, change)?;
        }
        P::ActivatedAbilityCostReduction {
            filter, reduction, replacement_mana_cost, condition, per_matching_objects,
            per_basic_land_types_among, multiplier, ..
        } => {
            // Native replacement pricing drops a simultaneous generic reduction.
            if replacement_mana_cost.is_some() && *reduction != 0 { return Err(hold(model)); }
            *filter = rewrite_filter_words(filter, change)?;
            optional_filter(per_matching_objects, change)?;
            optional_filter(per_basic_land_types_among, change)?;
            optional_value(multiplier, change)?;
            if let Some(condition) = condition { activation_cost_condition_words(condition, change)?; }
        }
        P::ActivatedAbilityCostIncrease { filter, increase, activator, condition, ability_condition, .. } => {
            // The activator constructor replaces the payload's source filter.
            if activator.is_some() && *filter != ObjectFilter::default() { return Err(hold(model)); }
            *filter = rewrite_filter_words(filter, change)?;
            *increase = rewrite_total_cost_words(increase, change)?;
            optional_player(activator, change)?;
            optional_condition(condition, change)?;
            if let Some(condition) = ability_condition { activation_cost_condition_words(condition, change)?; }
        }
        P::ChooseColorAsEnters { excluded, .. } => {
            if let Some(color) = excluded { change.replace_color_word(color); }
        }
        P::ChoosePowerToughnessAsEntersOrTurnsFaceUp { options, .. } => {
            for option in options { statics_words(&mut option.abilities, change)?; }
        }
        P::EnterAsCopyAsEnters { spec, .. } => {
            if spec.added_colors.count() == 5 { return Err(hold(model)); }
            spec.filter = rewrite_filter_words(&spec.filter, change)?;
            optional_filter(&mut spec.affected_filter, change)?;
            change.replace_color_words(&mut spec.added_colors);
            subtype_words(&mut spec.added_subtypes, change);
            abilities_words(&mut spec.added_abilities, change)?;
            optional_filter(&mut spec.additional_counters_source_filter, change)?;
            optional_filter(&mut spec.added_abilities_source_filter, change)?;
            for followup in &mut spec.copy_followups {
                if let ironsmith_core::EnterAsCopyFollowup::ConditionalCharacteristics{entering_filter,..}=followup {
                    *entering_filter=rewrite_filter_words(entering_filter,change)?;
                }
            }
            for counters in &mut spec.conditional_additional_counters {
                counters.source_filter = rewrite_filter_words(&counters.source_filter, change)?;
            }
            // Durations, copy-source references, follow-up operations, name
            // exceptions, link keys and fixed counter/P/T facts are retained.
        }
        P::CastAnnouncementProgram {program} => *program=rewrite_program_words(program,change)?,
        P::AsEntersEffectProgram { program, .. } => *program = rewrite_program_words(program, change)?,
        P::SpellResolutionDestinationProgram { follow_up, .. } => *follow_up = rewrite_program_words(follow_up, change)?,
        P::ExileToExileInsteadOfGraveyard { filter, graveyard_owner, .. } => {
            *filter = rewrite_filter_words(filter, change)?;
            *graveyard_owner = rewrite_player_filter_words(graveyard_owner, change)?;
        }
        P::ExileWouldDieInstead { filter, damaged_by, damager_filter, exile_with_counters, follow_up_effects, .. } => {
            if damager_filter.is_some() && (damaged_by.is_some() || !exile_with_counters.is_empty()
                || !follow_up_effects.is_empty()) { return Err(hold(model)); }
            *filter = rewrite_filter_words(filter, change)?;
            optional_filter(damager_filter, change)?;
            effects_words(follow_up_effects, change)?;
        }
        P::ModifyDamageAmountReplacement { source_filter, target_player_filter, target_object_filter, dynamic_delta, .. } => {
            damage_filters(source_filter, target_player_filter, target_object_filter, change)?;
            optional_value(dynamic_delta, change)?;
        }
        P::MinimumDamageAmountReplacement { source_filter, target_player_filter, target_object_filter, floor, .. } => {
            damage_filters(source_filter, target_player_filter, target_object_filter, change)?;
            *floor = rewrite_value_words(floor, change)?;
        }
        P::DoubleDamageAmountReplacement { source_filter, target_player_filter, target_object_filter, .. }
        | P::PreventHalfDamageReplacement { source_filter, target_player_filter, target_object_filter, .. } => {
            damage_filters(source_filter, target_player_filter, target_object_filter, change)?;
        }
        P::DoubleCountersReplacement { filter, player_filter, actor, includes_permanents, halve, effect_only, .. } => {
            // The legacy constructor choices do not preserve general mixtures
            // of actor scope, player/object scope, or halving. Hold those cases.
            if actor.is_some() || *includes_permanents || *halve
                || (player_filter.is_some() && (*filter != ObjectFilter::default() || *effect_only)) {
                return Err(hold(model));
            }
            *filter = rewrite_filter_words(filter, change)?;
            optional_player(player_filter, change)?;
        }
        P::AddCountersPlacementReplacement { filter, player_filter, .. } => {
            if player_filter.is_some() && *filter != ObjectFilter::default() { return Err(hold(model)); }
            *filter = rewrite_filter_words(filter, change)?;
            optional_player(player_filter, change)?;
        }
        P::ActorCountersAddition { filter, player_filter, actor, .. } => {
            *filter = rewrite_filter_words(filter, change)?;
            optional_player(player_filter, change)?;
            *actor = rewrite_player_filter_words(actor, change)?;
        }
        P::MultiplyTokenCreationReplacement { controller, token_filter, .. } => {
            *controller = rewrite_player_filter_words(controller, change)?;
            optional_filter(token_filter, change)?;
        }
        P::AddTokenCreationReplacement { controller, token_filter, additional_token, additional, per_created, display } => {
            *controller = rewrite_player_filter_words(controller, change)?;
            *token_filter = rewrite_filter_words(token_filter, change)?;
            if *additional_token == ironsmith_core::AdditionalTokenKind::Squirrel {
                let token = crate::cards::tokens::squirrel_token_definition();
                let roles = ironsmith_core::TokenTextRoles::authored(ironsmith_core::TokenNameTextRole::SubtypeDerived, token.abilities.len());
                let template = crate::effects::CreateTokenEffect::you(token, *additional as i32).with_text_roles(roles);
                let template = Effect::new(template).with_text_change(change)?;
                return Ok(CompiledStaticAbility::token_creation_templates(controller.clone(), token_filter.clone(), vec![template],
                    if *per_created { ironsmith_core::TokenCreationTemplateMode::AppendForEach } else { ironsmith_core::TokenCreationTemplateMode::AppendOnce },
                    false, false, display.clone()));
            }
        }
        P::CreateOneOfEachTokenReplacement { kinds, .. } => {
            if kinds.contains(&ironsmith_core::AdditionalTokenKind::Squirrel) { return Err(hold(model)); }
        }
        P::NamedActionReplacement { source_filter, performer_filter, object_requirement, replacement_effects, .. } => {
            *source_filter=rewrite_filter_words(source_filter,change)?;
            optional_player(performer_filter,change)?;
            if let Some(requirement)=object_requirement { *requirement.filter=rewrite_filter_words(&requirement.filter,change)?; }
            effects_words(replacement_effects,change)?;
        }
        P::KeywordActionReplacement { source_filter, performer_filter, replacement_effects, .. } => {
            *source_filter = rewrite_filter_words(source_filter, change)?;
            optional_player(performer_filter, change)?;
            effects_words(replacement_effects, change)?;
        }
        P::ConditionalDrawReplacement { condition, replacement_effects, .. } => {
            *condition = rewrite_condition_words(condition, change)?;
            effects_words(replacement_effects, change)?;
        }
        P::DrawReplacementWithEffects { drawer, replacement_effects, cycling_source, .. } => {
            *drawer = rewrite_player_filter_words(drawer, change)?;
            if let Some(cycling_source) = cycling_source {
                *cycling_source = rewrite_filter_words(cycling_source, change)?;
            }
            effects_words(replacement_effects, change)?;
        }
        P::LoseGameReplacement { replacement_effects, .. } => effects_words(replacement_effects, change)?,
        P::CharacteristicDefiningPt { power, toughness } => {
            *power = rewrite_value_words(power, change)?;
            *toughness = rewrite_value_words(toughness, change)?;
        }
        P::ManaProductionReplacement { source_filter, .. }
        | P::ManaProductionMultiplierReplacement { source_filter, .. }
        | P::PreventDamageToYouFromSourceFilter { source_filter, .. } => {
            *source_filter = rewrite_filter_words(source_filter, change)?;
        }
        P::ManaSpendPermission { permission, .. } => rewrite_mana_spending_permission(permission, change)?,
        P::PreventDamageToSelfRemoveCounter { amount, follow_up, one_damage_per_counter, surface, .. } => {
            if *one_damage_per_counter && (*amount != Value::EventValue(ironsmith_core::EventValueSpec::Amount)
                || follow_up.is_some() || *surface != ironsmith_core::CounterRemovalPreventionSurface::Conjoined) {
                return Err(hold(model));
            }
            *amount = rewrite_value_words(amount, change)?;
        }
        P::PreventConstrainedDamageToSelfPutCountersInstead { source_filter, .. } => optional_filter(source_filter, change)?,
        P::DamagePreventionWithFollowUp { source_filter, target_filter, effects, .. } => {
            *source_filter = rewrite_filter_words(source_filter, change)?;
            *target_filter = rewrite_filter_words(target_filter, change)?;
            effects_words(effects, change)?;
        }
        P::ReplaceDamageWithCountersInstead { source_filter, target_filter, .. } => {
            *source_filter = rewrite_filter_words(source_filter, change)?;
            *target_filter = rewrite_filter_words(target_filter, change)?;
        }
        P::Grants(spec) => rewrite_grant_spec(spec, change, rewrite_static_model_words)?,
        P::EntersTappedUnlessCondition { condition, .. } => *condition = rewrite_condition_words(condition, change)?,
        P::EntersWithCountersIfCondition { count, condition, added_abilities, .. } => {
            *count = rewrite_value_words(count, change)?;
            *condition = rewrite_condition_words(condition, change)?;
            abilities_words(added_abilities, change)?;
        }
        P::EntersWithCountersValue { count, .. } | P::EntersWithCounterChoice { count, .. } => {
            *count = rewrite_value_words(count, change)?;
        }
        P::EntersWithCountersAndSubtypesForFilter { filter, count, counter_kinds_from, count_condition, otherwise_count, subtypes, .. } => {
            if count_condition.is_some() != otherwise_count.is_some() { return Err(hold(model)); }
            *filter = rewrite_filter_words(filter, change)?;
            *count = rewrite_value_words(count, change)?;
            if let Some(source) = counter_kinds_from { *source = rewrite_choose_spec_words(source, change)?; }
            optional_condition(count_condition, change)?;
            optional_value(otherwise_count, change)?;
            subtype_words(subtypes, change);
        }
        P::PreventMatchingDamage(spec) => {
            damage_filters(&mut spec.source_filter, &mut spec.target_player_filter, &mut spec.target_object_filter, change)?;
            if let ironsmith_core::StaticDamagePreventionAmount::Amount(value)
            | ironsmith_core::StaticDamagePreventionAmount::SharedPerSource(value) = &mut spec.amount
            {
                *value = rewrite_value_words(value, change)?;
            }
        }
        P::PreventMatchingDamageWithFollowUp(spec) => {
            damage_filters(&mut spec.source_filter, &mut spec.target_player_filter, &mut spec.target_object_filter, change)?;
            effects_words(&mut spec.effects, change)?;
        }
        P::RedirectMatchingDamage(spec) => {
            damage_filters(&mut spec.source_filter, &mut spec.target_player_filter, &mut spec.target_object_filter, change)?;
        }
        P::TokenCreationTemplates { controller, token_filter, templates, .. } => {
            *controller = rewrite_player_filter_words(controller, change)?;
            *token_filter = rewrite_filter_words(token_filter, change)?;
            effects_words(templates, change)?;
        }
        P::SpellManaSpendingRestriction(restriction) => match restriction {
            ironsmith_core::mana::ManaSpendingRestriction::ProducedBy(filter) => mana_producer_words(filter, change),
            // The color set conflates an authored list with the word "colored".
            ironsmith_core::mana::ManaSpendingRestriction::OnX { colors, .. } => change.replace_color_words(colors),
            ironsmith_core::mana::ManaSpendingRestriction::NoMana
            | ironsmith_core::mana::ManaSpendingRestriction::UnspentActivationColors
            | ironsmith_core::mana::ManaSpendingRestriction::SourceChosenColor
            | ironsmith_core::mana::ManaSpendingRestriction::Colorless
            | ironsmith_core::mana::ManaSpendingRestriction::Snow
            | ironsmith_core::mana::ManaSpendingRestriction::AtLeastColors(_)
            | ironsmith_core::mana::ManaSpendingRestriction::GenericManaByMinusOneCounters => {}
            // Color words would need text-change rewriting (CR 612.2).
            ironsmith_core::mana::ManaSpendingRestriction::Colors(colors) => change.replace_color_words(colors),
        },
        P::ManaProductionRewrite { rule, .. } => rewrite_mana_production_words(rule, change)?,
        // Complete payloads with no authored words in the supported families.
        // Strings in these variants are presentation or names only; keyword
        // rules, chosen types and actual mana symbols remain untouched.
        P::CountersRemainAcrossZoneChanges { .. }
        | P::AnyPlayerMayPayManaToIgnoreSourceEffectUntilEndOfTurn { .. }
        | P::PlayerMaySacrificePermanentToIgnoreSourceEffectUntilEndOfTurn { .. }
        | P::AttachedChosenLandwalkGrant(_) | P::Dredge(_) | P::CounterLimit { .. }
        | P::CanBlockAdditionalCreatureEachCombat(_) | P::CanBlockAsThoughNoShadow
        | P::CanAttackPlayersWhoAttackedControllerLastTurnAsThoughNoDefender
        | P::CantBeBlockedByMoreThan(_) | P::CantBeBlockedExceptByNOrMore(_)
        | P::CantBeBlockedByPowerOrLess(_) | P::CantBeBlockedByPowerOrGreater(_)
        | P::CantBeBlockedAsLongAsDefendingPlayerControlsCardTypes(_)
        | P::MayChooseNotToUntapDuringUntapStep(_) | P::PreventAllDamageToYou
        | P::ControlAttachedPermanent(_) | P::CountAsCardNamedForSpellEffect { .. }
        | P::MaxCreaturesCanAttackEachCombat(_) | P::MaxCreaturesCanAttackYouEachCombat(_)
        | P::MaxCreaturesCanAttackSourceEachCombat(_) | P::CanBlockAsThoughUntapped
        | P::CanBlockAsThoughNoLandwalk
        | P::MaxCreaturesCanBlockEachCombat(_) | P::ChooseBasicLandTypeAsEnters(_)
        | P::ChooseLandTypeAsEnters(_) | P::EnchantedLandIsChosenType(_)
        | P::AttachedIsCopyOfChosenObject(_)
        | P::AttachedIsCopyOfSource { .. }
        | P::SourceLandIsChosenType(_) | P::SoulbondSharedPowerToughness { .. }
        | P::ChooseBasicLandTypesAsEnters { .. }
        | P::CostIncreasePerTargetBeyondFirst(_) | P::CostIncreaseManaCostPerTargetBeyondFirst(_)
        | P::AdditionalLifeCostPerTarget(_) | P::CommanderTaxLifeSubstitution { .. }
        | P::MinimumSpellTotalMana(_) | P::BuybackCostReduction(_)
        | P::ManaMayBePaidWithLife { .. }
        | P::NoteLifeTotalAsEnters(_) | P::DiscardHandAsEnters(_)
        | P::ChooseCardNameAsEnters { .. } | P::ChooseCreatureTypeAsEnters(_)
        | P::DoubleDamageFromSourcesYouControlOfChosenType(_) | P::AdditionalLandPlays(_)
        | P::RevealFirstCardYouDrawEachTurn { .. } | P::ConditionalSpellKeyword(_)
        | P::DrawExtraCardsReplacement { .. } | P::PayLifeOrEnterTapped(_)
        | P::Bloodthirst(_) | P::Tribute(_) | P::PreventDamageToSelfPutCountersInstead { .. }
        | P::HealDamageBeforeDamageToSelf { .. }
        | P::CantAttackYouUnlessControllerPaysPerAttacker(_)
        | P::CantAttackYouOrPlaneswalkersUnlessControllerPaysPerAttacker(_)
        | P::CantAttackYouUnlessControllerPaysPerAttackerBasicLandTypesAmongLandsYouControl
        | P::NativeAlternativeCastFromZone { .. } | P::IntrinsicStartingCounters(_)
        | P::ForetellSpecialActionModifier { .. } | P::FlashIfCastChoice(_) => {}
        // These variants encode literal qualities or executable prices in an
        // enum name/string without enough authored-word role information.
        P::AdditionalSacrificePerManaSymbol { symbol, sacrifice, .. } => {
            replace_mana_color_word(symbol, change);
            *sacrifice = rewrite_filter_words(sacrifice, change)?;
        }
        P::ConvertUnspentMana { player, symbol } => {
            *player = rewrite_player_filter_words(player, change)?;
            replace_mana_color_word(symbol, change);
        }
        P::ChooseNamedOptionAsEnters { options, .. } => rewrite_named_options(options, change),
        P::OpponentsMustTargetFlagbearers => {
            let mut subtype = Subtype::Flagbearer;
            change.replace_subtype_word(&mut subtype);
            if subtype != Subtype::Flagbearer { rewritten.payload = P::OpponentsMustTargetSubtype(subtype); }
        }
        P::OpponentsMustTargetSubtype(subtype) => change.replace_subtype_word(subtype),
        P::FirstEquipCostAlternative(_)

        // A generic instead-replacement's event selectors are not yet
        // rewritten; hold rather than change only part of its words.

        | P::MaySkipDrawStepWithFollowup { .. }
        | P::EchoCostAlternative { .. }
        | P::EventAmountReplacement { .. }
        // The authored display would go stale if only the filter changed.
        | P::CastTargetRestriction { .. }
        | P::EntersAttachedToChosenObject { .. }
        | P::ControllerCounterExilePermission { .. }
        | P::AttackingPlayerChoosesBlocks { .. }
        | P::AttachedControllerMayPayCostToIgnoreSourceEffectUntilEndOfTurn { .. } => {
            return Err(hold(model));
        }
    }
    Ok(rewritten)
}

pub(super) fn rewrite_mana_spending_permission(
    permission: &mut ironsmith_core::ManaSpendPermission,
    change: TextChange,
) -> Result<(), Error> {
    if let Some(symbol) = &mut permission.any_color_mana_symbol {
        replace_mana_color_word(symbol, change);
    }
    if let Some((from, to)) = &mut permission.mana_symbol_as {
        replace_mana_color_word(from, change);
        replace_mana_color_word(to, change);
    }
    permission.player = rewrite_player_filter_words(&permission.player, change)?;
    optional_filter(&mut permission.mana_source_filter, change)?;
    match &mut permission.scope {
        ironsmith_core::ManaSpendScope::ActivationCostsOf(filter)
        | ironsmith_core::ManaSpendScope::CastingSpellsMatching(filter)
        | ironsmith_core::ManaSpendScope::ActivationCostsOfAbilityKind { filter, .. } => {
            *filter = rewrite_filter_words(filter, change)?;
        }
        ironsmith_core::ManaSpendScope::AllCosts
        | ironsmith_core::ManaSpendScope::OneSpellCast
        | ironsmith_core::ManaSpendScope::CastingSpellsWithStableIds(_) => {}
    }
    Ok(())
}

pub(crate) fn rewrite_mana_production_words(
    rule: &mut ironsmith_core::ManaOutputRewrite,
    change: TextChange,
) -> Result<(), Error> {
    rule.source_filter = rewrite_filter_words(&rule.source_filter, change)?;
    optional_player(&mut rule.controller, change)?;
    if let Some(mut clauses) = rule.output.land_type_clauses() {
        let original = clauses;
        for (land, _) in &mut clauses {
            change.replace_subtype_word(land);
        }
        if original != clauses {
            rule.output = ironsmith_core::ManaRewriteOutput::ByLandTypeClauses(clauses);
        }
    } else if rule.surface == ironsmith_core::ManaOutputRewriteSurface::SpellsAndAbilitiesWouldAdd
        && let ironsmith_core::ManaRewriteOutput::Symbol(symbol) = &mut rule.output
    {
        replace_mana_color_word(symbol, change);
    }
    Ok(())
}

/// Named factions and active choices are identities. Only menus whose options
/// describe characteristics contain the corresponding rules words.
pub(crate) fn rewrite_named_options(options: &mut Vec<String>, change: TextChange) {
    use ironsmith_core::{Color, TextWord};
    fn subtype_name(name: &str) -> bool {
        Subtype::all_creature_types()
            .iter()
            .chain(Subtype::all_land_types())
            .any(|s| s.display_name().eq_ignore_ascii_case(name))
    }
    fn quality(option: &str) -> bool {
        let lower = option.to_ascii_lowercase();
        let color_type = |s: &str| {
            s.split_once(' ')
                .is_some_and(|(color, ty)| Color::from_name(color).is_some() && subtype_name(ty))
        };
        Color::from_name(&lower).is_some()
            || subtype_name(&lower)
            || color_type(&lower)
            || lower
                .strip_prefix("a ")
                .and_then(|s| s.split_once(" creature with base power and toughness "))
                .is_some_and(|(qualities, _)| color_type(qualities))
    }
    if !options.iter().all(|option| quality(option)) {
        return;
    }
    let spelling = |word| match word {
        TextWord::Color(color) => color.name().to_owned(),
        TextWord::CreatureType(ty) | TextWord::BasicLandType(ty) => ty.display_name(),
    };
    let from = spelling(change.from()).to_lowercase();
    let to = spelling(change.to());
    for option in options.iter_mut() {
        let original = option.to_ascii_lowercase();
        let Some(start) = original.find(&from) else {
            continue;
        };
        let end = start + from.len();
        if (start == 0 || original.as_bytes()[start - 1] == b' ')
            && (end == original.len() || original.as_bytes()[end] == b' ')
        {
            let replacement = if option[start..end].chars().all(|c| !c.is_uppercase()) {
                to.to_lowercase()
            } else {
                to.clone()
            };
            option.replace_range(start..end, &replacement);
        }
    }
}
fn damage_filters(source: &mut ObjectFilter, player: &mut Option<PlayerFilter>, object: &mut Option<ObjectFilter>, change: TextChange)
    -> Result<(), Error>
{
    *source = rewrite_filter_words(source, change)?;
    optional_player(player, change)?;
    optional_filter(object, change)
}

fn wordless_leaf(id: Option<StaticAbilityId>) -> bool {
    matches!(id, Some(
        StaticAbilityId::Flying | StaticAbilityId::FirstStrike | StaticAbilityId::DoubleStrike
        | StaticAbilityId::Deathtouch | StaticAbilityId::Defender | StaticAbilityId::Flash
        | StaticAbilityId::Haste | StaticAbilityId::Hexproof | StaticAbilityId::Indestructible
        | StaticAbilityId::Intimidate | StaticAbilityId::Lifelink | StaticAbilityId::Menace
        | StaticAbilityId::CanBeBlockedAsThoughBlockersWereUntapped
        | StaticAbilityId::TriggerEventProjection
        | StaticAbilityId::Banding | StaticAbilityId::Reach | StaticAbilityId::Shroud
        | StaticAbilityId::Trample | StaticAbilityId::Vigilance | StaticAbilityId::Fear
        | StaticAbilityId::Skulk | StaticAbilityId::Wither | StaticAbilityId::Infect
        | StaticAbilityId::Changeling | StaticAbilityId::Phasing
        | StaticAbilityId::Shadow | StaticAbilityId::Horsemanship | StaticAbilityId::Prowess
        | StaticAbilityId::Flanking | StaticAbilityId::UmbraArmor | StaticAbilityId::LivingMetal
        | StaticAbilityId::Daybound | StaticAbilityId::Nightbound | StaticAbilityId::Ascend
        | StaticAbilityId::Storied | StaticAbilityId::SplitSecond | StaticAbilityId::Rebound
        | StaticAbilityId::Cascade | StaticAbilityId::ReadAhead | StaticAbilityId::Unleash
        | StaticAbilityId::Delve | StaticAbilityId::Convoke | StaticAbilityId::Improvise
        // "color words" / "the chosen color word" name the family, not a word.
        | StaticAbilityId::MustAttack | StaticAbilityId::DoesntUntap | StaticAbilityId::Unblockable
        | StaticAbilityId::CanAttackAsThoughNoDefender | StaticAbilityId::DoubleCountersReplacement
        | StaticAbilityId::AllColorWordsBecomeChosenColor
    ))
}

fn activation_cost_condition_words(condition: &mut ironsmith_core::ActivatedAbilityCostCondition, change: TextChange)
    -> Result<(), Error>
{
    use ironsmith_core::ActivatedAbilityCostCondition as C;
    match condition {
        C::TargetsExactly { filter, .. }
        | C::FirstActivationOfMatchingSourceThisTurn { filter }
        | C::FirstTargetingActivationDuringYourTurn { filter } => {
            *filter = rewrite_filter_words(filter, change)?
        }
        C::EquipAbility { targeting } => optional_filter(targeting, change)?,
        C::ThisAbility { .. } | C::Named(_) | C::Keyword(_) | C::NonManaAbility | C::ManaAbility | C::LoyaltyAbility
        | C::FirstKeywordAbilityThisTurn { .. } => {}
        C::Activator(player) => *player = rewrite_player_filter_words(player, change)?,
        C::All(conditions) => {
            for condition in conditions { activation_cost_condition_words(condition, change)?; }
        }
    }
    Ok(())
}

fn spell_cost_condition_words(condition: &mut ThisSpellCostCondition, change: TextChange) -> Result<(), Error> {
    use ThisSpellCostCondition as C;
    match condition {
        C::ConditionExpr { condition, .. } | C::AsLongAsConditionExpr { condition, .. } => {
            *condition = rewrite_condition_words(condition, change)?;
        }
        C::TargetsPlayer(player) => *player = rewrite_player_filter_words(player, change)?,
        C::TargetsObject(filter) | C::TargetsObjectWhoseControllerHasCardsInGraveyardOrMore { filter, .. }
        | C::NoCardsInHandMatching { filter, .. } | C::CardInYourGraveyardMatching { filter, .. } => {
            *filter = rewrite_filter_words(filter, change)?;
        }
        C::YouDealtCombatDamageToPlayerWithSubtypeThisTurn(subtype)
        | C::YouDealtCombatDamageToPlayerWithSubtypeOrCommanderThisTurn(subtype) => {
            change.replace_subtype_word(subtype);
        }
        C::All(conditions) | C::Any(conditions) => {
            for condition in conditions {
                spell_cost_condition_words(condition, change)?;
            }
        }
        C::Always | C::YourTurn | C::NotYourTurn | C::YouLifeTotalOrLess(_)
        | C::OpponentHasNoCardsInHand | C::OpponentControlsLandsOrMore(_)
        | C::OpponentControlsAtLeastNMoreCreaturesThanYou(_)
        | C::TotalCreatureCardsInAllGraveyardsOrMore(_) | C::OpponentCastSpellsThisTurnOrMore(_)
        | C::OpponentDrewCardsThisTurnOrMore(_) | C::OpponentHadCardsPutIntoGraveyardThisTurnOrMore(_)
        | C::YouWereDealtDamageByCreaturesThisTurnOrMore(_) | C::FirstSpellYouCastThisGame
        | C::YouCastSpellsThisTurnOrMore { .. } | C::YouGainedLifeThisTurnOrMore(_)
        | C::OpponentHasPoisonCountersOrMore(_) | C::OpponentHasCardsInGraveyardOrMore(_)
        | C::DistinctCardTypesInYourGraveyardOrMore(_) | C::LifeTotalLessThanStarting | C::IsNight
        | C::YouSacrificedArtifactThisTurn | C::YouCommittedCrimeThisTurn
        | C::CreatureLeftBattlefieldUnderYourControlThisTurn | C::YouHaveCardsInYourGraveyardOrMore(_)
        | C::YouHaveCardsOfTypesInYourGraveyardOrMore { .. } | C::OnlyCreatureCardsInHandNamed(_)
        | C::NotStartingPlayer | C::CreatureCardPutIntoYourGraveyardThisTurn | C::CreatureIsAttackingYou
        | C::YouDealtCombatDamageToPlayerSharingCreatureTypeThisTurn => {}
    }
    Ok(())
}

fn attack_condition_words(
    condition: &mut ironsmith_core::CantAttackUnlessConditionSpec,
    change: TextChange,
) -> Result<(), Error> {
    use ironsmith_core::{AttackCostCondition as Cost, AttackingGroupAttackCondition as Group,
        CantAttackUnlessConditionSpec as C, DefendingPlayerAttackCondition as Defender};
    match condition {
        C::AttackCost(cost) => match cost {
            Cost::ReturnPermanentsToOwnersHand { filter, .. } | Cost::SacrificePermanents { filter, .. } => {
                *filter = rewrite_filter_words(filter, change)?;
            }
            Cost::PayGenericPerSourceCounter { .. } => {}
        },
        C::AttackingGroupCondition(group) => match group {
            Group::BlackOrGreenCreatureAlsoAttacks => {
                let original = ironsmith_core::ColorSet::BLACK.union(ironsmith_core::ColorSet::GREEN);
                let mut colors = original;
                change.replace_color_words(&mut colors);
                if colors != original { *group = Group::CreatureOfColorsAlsoAttacks(colors); }
            }
            Group::CreatureOfColorsAlsoAttacks(colors) => change.replace_color_words(colors),
            Group::AtLeastNOtherCreaturesAttack(_) | Group::CreatureWithGreaterPowerAlsoAttacks
            | Group::AtLeastNOtherCreaturesBlock(_) | Group::CreatureWithGreaterPowerAlsoBlocks => {}
        },
        C::BattlefieldCountAtLeast { filter, .. } | C::ControllerControlsMoreThanDefendingPlayer(filter) => {
            *filter = rewrite_filter_words(filter, change)?;
        }
        C::DefendingPlayerCondition(condition) => match condition {
            Defender::Controls(filter) => *filter = rewrite_filter_words(filter, change)?,
            Defender::ControlsEnchantmentOrEnchantedPermanent | Defender::HasCardsInGraveyardOrMore(_)
            | Defender::IsMonarch | Defender::IsPoisoned => {}
        },
        C::SourceCondition(condition) => *condition = rewrite_condition_words(condition, change)?,
        C::ControllerGraveyardHasCardsAtLeast(_) | C::OpponentWasDealtDamageThisTurn => {}
    }
    Ok(())
}

pub(super) fn restriction_words(
    restriction: &mut ironsmith_core::Restriction,
    change: TextChange,
) -> Result<(), Error> {
    use ironsmith_core::Restriction as R;
    match restriction {
        R::MoveBetweenZones { .. } => {},
        R::AdditionalLandPlays(player, _) | R::NoMaximumHandSize(player) | R::GainLife(player)
        | R::ReduceMaximumHandSize(player, _)
        | R::DrawFromBottom(player) | R::ActivateAbilities(player)
        | R::SearchLibraries(player) | R::SearchOwnLibraryFromOwnEffects(player)
        | R::CastSpellsOnlyAsSorcery(player) | R::ActivateNonManaAbilities(player)
        | R::ActivateNonManaNonLoyaltyAbilities(player)
        | R::DamageAsThoughInfect(player)
        | R::DrawCards(player) | R::DrawExtraCards(player) | R::PoisonCounters(player)
        | R::GetCounters(player)
        | R::RadiationGainsLife(player)
        | R::LoseLife(player) | R::DamageCauseLifeLoss(player) | R::DamageReduceLifeBelowOne(player)
        | R::ChangeLifeTotal(player) | R::LoseGame(player) | R::LoseGameForZeroLife(player)
        | R::WinGame(player) | R::BecomeMonarch(player) | R::BeTargetedPlayer(player)
        | R::VentureMoreThanOnceEachTurn(player) | R::BlockWithMoreThan { player, .. }
        | R::DamageReduceLifeBelow { player, .. } => {
            *player = rewrite_player_filter_words(player, change)?;
        }
        R::CastSpellsMatching(player, filter) | R::CastMoreThanOneSpellEachTurn(player, filter)
        | R::CastMoreThanNSpellsEachTurn { player, spells: filter, .. }
        | R::BeTargetedPlayerFrom(player, filter) | R::PlayerHexproofFrom(player, filter)
        | R::PlayLandsMatching(player, filter)
        | R::AttackPlayerOrPlaneswalkersControlledBy { attackers: filter, player }
        | R::AttackPlayerOrPermanentsControlledBy { attackers: filter, player }
        | R::AttackPlayer { attackers: filter, player }
        | R::MustAttackPlayer { attackers: filter, player } => {
            *player = rewrite_player_filter_words(player, change)?;
            *filter = rewrite_filter_words(filter, change)?;
        }
        R::CastOrActivatePayments { player, sacrifice, .. } => {
            *player = rewrite_player_filter_words(player, change)?;
            if let Some(filter) = sacrifice { *filter = rewrite_filter_words(filter, change)?; }
        }
        R::LoseUnspentMana(player, color) => {
            *player = rewrite_player_filter_words(player, change)?;
            if let Some(color) = color { change.replace_color_word(color); }
        }
        R::ActivateAbilitiesOf(filter) | R::ActivateTapAbilitiesOf(filter)
        | R::ActivateNonManaAbilitiesOf(filter) | R::Attack(filter) | R::AttackAlone(filter)
        | R::AttackOnlyAlone(filter)
        | R::AttackOnlyNearestOpponentInChosenDirection { attackers: filter }
        | R::Block(filter) | R::MustBeBlocked(filter) | R::BlockAlone(filter) | R::Untap(filter)
        | R::BeBlocked(filter) | R::BeDestroyed(filter) | R::BeRegenerated(filter)
        | R::BeSacrificed(filter) | R::HaveCountersPlaced(filter) | R::HaveCounterTypePlaced(filter, _)
        | R::HaveCounterTypeRemoved(filter, _)
        | R::DamageSourcesAreColorless(filter)
        | R::BeTargeted(filter) | R::BeCountered(filter) | R::Transform(filter) | R::TurnFaceUp(filter)
        | R::PhaseOut(filter) | R::PhaseIn(filter) | R::AttackOrBlock(filter)
        | R::AttackOrBlockAlone(filter) | R::EnterBattlefield(filter)
        | R::PreventDamageFrom { sources: filter, .. } | R::ActivateLoyaltyAbilitiesOf(filter)
        | R::ActivateKeywordAbilitiesOf { filter, .. }
        | R::PreventDamageTo { recipients: filter, .. }
        | R::MustAttack(filter) | R::BecomeSuspected(filter) | R::BecomeUntapped(filter)
        | R::AttackBlockOrCrew(filter)
        | R::MaximumBlockers { filter, .. }
        | R::MustBeBlockedByAtLeast { attacker: filter, .. }
        | R::MustBlock(filter) => *filter = rewrite_filter_words(filter, change)?,
        R::BlockSpecificAttacker { blockers, attacker } | R::MustBlockSpecificAttacker { blockers, attacker }
        | R::MustBeBlockedBy { blockers, attacker }
        | R::BeCounteredFrom(blockers, attacker) | R::BeTargetedFrom(blockers, attacker) | R::BeAttachedBy(blockers, attacker) | R::BeAttachedByNew(blockers, attacker)
        | R::BeTargetedByRequirementsLimitedTo(blockers, attacker)
        | R::AttackPermanents { attackers: blockers, permanents: attacker }
        | R::MustAttackPermanents { attackers: blockers, permanents: attacker }
        | R::PreventDamageFromTo { sources: blockers, recipients: attacker, .. } => {
            *blockers = rewrite_filter_words(blockers, change)?;
            *attacker = rewrite_filter_words(attacker, change)?;
        }
        R::GainControl(filter, player) => {
            *filter = rewrite_filter_words(filter, change)?;
            *player = rewrite_player_filter_words(player, change)?;
        }
        R::ObjectRule { objects, rule } => {
            *objects = rewrite_filter_words(objects, change)?;
            if let ironsmith_core::ObjectRule::FaceDownVisibleTo(player) = rule {
                *player = rewrite_player_filter_words(player, change)?;
            }
        }
        R::BeSacrificedByCause { filter, cause } | R::BeExiledByCause { filter, cause } => {
            *filter = rewrite_filter_words(filter, change)?;
            optional_filter(&mut cause.source_filter, change)?;
            // Cause controller is a closed relation, not a PlayerFilter.
        }
        R::DiscardByCause { player, cause } => {
            *player = rewrite_player_filter_words(player, change)?;
            optional_filter(&mut cause.source_filter, change)?;
        }
        R::AttackTax(rule) => rule.attackers = rewrite_filter_words(&rule.attackers, change)?,
        R::SetSchemesInMotion | R::PreventDamage | R::PreventCombatDamage | R::AllDamageAsThoughWither
        | R::AttackYouUnlessControllerPaysPerAttacker(_, _) => {}
    }
    Ok(())
}

fn mana_producer_words(filter: &mut ironsmith_core::mana::ManaProducerFilter, change: TextChange) {
    use ironsmith_core::mana::ManaProducerFilter as F;
    match filter {
        F::Subtype(subtype) => change.replace_subtype_word(subtype),
        F::All(filters) => { for filter in filters { mana_producer_words(filter, change); } }
        F::CardType(_) | F::Supertype(_) => {}
    }
}

pub(super) fn rewrite_grant_spec<S>(
    spec: &mut ironsmith_core::GrantSpec<S, Effect, Cost, ThisSpellCostCondition>,
    change: TextChange,
    rewrite_static: impl Fn(&S, TextChange) -> Result<S, Error>,
) -> Result<(), Error> {
    spec.filter = rewrite_filter_words(&spec.filter, change)?;
    spec.beneficiary = rewrite_player_filter_words(&spec.beneficiary, change)?;
    optional_filter(&mut spec.cast_this_way_filter, change)?;
    effects_words(&mut spec.on_use_effects, change)?;
    for ability in spec
        .cast_this_way_grants
        .iter_mut()
        .chain(&mut spec.permanent_this_way_grants)
    {
        *ability = rewrite_static(ability, change)?;
    }
    grantable_words(&mut spec.grantable, change, rewrite_static)
}

fn grantable_words<S>(
    grantable: &mut ironsmith_core::Grantable<S, Effect, Cost, ThisSpellCostCondition>,
    change: TextChange,
    rewrite_static: impl Fn(&S, TextChange) -> Result<S, Error>,
) -> Result<(), Error> {
    use ironsmith_core::{AlternativeCastingMethod as A, DerivedAlternativeCast as D, Grantable as G};
    match grantable {
        G::Ability(model) => *model = rewrite_static(model, change)?,
        G::PlayFrom => {}
        G::AlternativePrice { costs, .. } => {
            *costs = costs.iter().map(|cost| rewrite_cost_words(cost, change)).collect::<Result<_, _>>()?;
        }
        G::DerivedAlternativeCast(derived) => match derived {
            D::FlashbackFromCardManaCost { additional_costs } => {
                *additional_costs = additional_costs.iter().map(|cost| rewrite_cost_words(cost, change)).collect::<Result<_, _>>()?;
            }
            D::ZoneCastFromCardManaCost { additional_costs, .. }
            | D::BeamMeUpFromCardManaCost { additional_costs, .. } => {
                *additional_costs = additional_costs.iter().map(|cost| rewrite_cost_words(cost, change)).collect::<Result<_, _>>()?;
            }
            D::GraveyardCastFromCardManaCost { additional_costs, condition, .. } => {
                *additional_costs = additional_costs.iter().map(|cost| rewrite_cost_words(cost, change)).collect::<Result<_, _>>()?;
                if let Some(condition) = condition { spell_cost_condition_words(condition, change)?; }
            }
            // These derive cost/ability rules from a named keyword. Those
            // implied rules do not acquire authored type/color occurrences.
            D::RetraceFromCardManaCost | D::BlitzFromCardManaCost | D::EmergeFromCardManaCost
            | D::MiracleFromCardManaCostReducedBy { .. } | D::EscapeFromCardManaCost { .. }
            | D::ManaValueAsGenericFromHand | D::LifeEqualManaValueFromHand { .. }
            | D::LifeEqualManaValueFromZone { .. } | D::MadnessFromCardManaCost
            | D::ForetellFromCardManaCostReducedBy { .. } | D::PlotFromCardManaCost
            // Printed-price derivation and its optionality have no authored
            // color/type words. The full preparation label is an identity.
            | D::ExilePreparationFromCardManaCost { reduction: _, optional_cast: _, label: _ } => {}
        },
        G::AlternativeCast(method) => match method {
            A::Blitz { total_cost } | A::Flashback { total_cost, .. } | A::Harmonize { total_cost } | A::BeamMeUp { total_cost }
            | A::Retrace { total_cost } | A::Madness { total_cost } | A::Bestow { total_cost }
            | A::FlashWithAdditionalCost { total_cost, .. } => {
                *total_cost = rewrite_total_cost_words(total_cost, change)?;
            }
            A::Warp { additional_cost, .. } | A::JumpStart { additional_cost }
            | A::Escape { additional_cost, .. } => {
                *additional_cost = rewrite_total_cost_words(additional_cost, change)?;
            }
            A::Overload { effects, .. } | A::Cleave { effects, .. } => effects_words(effects, change)?,
            A::FromZone { total_cost, condition, .. } => {
                *total_cost = rewrite_total_cost_words(total_cost, change)?;
                if let Some(condition) = condition { spell_cost_condition_words(condition, change)?; }
            }
            // Composed still dispatches keyword semantics by name. Awaken's
            // program contains a generated Elemental instruction; there is no
            // distinction between that implied type and an authored one.
            A::Composed { total_cost, instructions, .. } => {
                *total_cost = rewrite_total_cost_words(total_cost, change)?;
                // A named keyword supplies its own rules (including freerunning's Assassin condition).
                for (_, filter) in &mut instructions.generic_cost_reductions { *filter = rewrite_filter_words(filter, change)?; }
                for (_, condition) in &mut instructions.conditional_mana_reductions { spell_cost_condition_words(condition, change)?; }
            }
            A::Awaken { .. } => return Err(Error::Cost),
            A::Dash { .. } | A::Plot { .. } | A::Suspend { .. } | A::Disturb { .. }
            | A::Miracle { .. } | A::Foretell { .. } | A::Trap { .. } | A::Mutate { .. } => {}
        },
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    // Source-only regression witnesses. These were authored without running
    // a compiler, tests, formatter, engine, or corpus under the campaign hold.
    use super::*;
    use crate::cost::TotalCost;
    use crate::effects::DrawCardsEffect;
    use crate::static_abilities::StaticAbility;
    use ironsmith_core::{Color, ColorSet, ManaCost, ManaSymbol, Zone};

    fn change() -> TextChange { TextChange::color(Color::Black, Color::Blue).unwrap() }
    fn black() -> ObjectFilter { ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields { colors: Some(ColorSet::BLACK), ..ironsmith_core::filter_model::ObjectFilterFields::from(ObjectFilter::default()) }) }
    fn blue() -> ObjectFilter { ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields { colors: Some(ColorSet::BLUE), ..ironsmith_core::filter_model::ObjectFilterFields::from(ObjectFilter::default()) }) }
    fn word_effect() -> Effect { Effect::new(DrawCardsEffect::you(Value::Count(black()))) }
    fn pair() -> ironsmith_core::LinkedExilePair {
        ironsmith_core::LinkedExilePair { definition: ironsmith_core::LinkedExileDefinition([9; 32]), pair: 71 }
    }
    fn model(payload: P<Trigger, Effect, Cost, ThisSpellCostCondition>) -> CompiledStaticAbility {
        CompiledStaticAbility { id: None, label: "Black Knight's unchanged label".into(), payload }
    }

    #[test]
    fn implied_word_scopes_preserve_authored_outer_conditions() {
        let forest = Condition::YouControl(ObjectFilter::land().with_subtype(Subtype::Forest));
        let mountain = Condition::YouControl(ObjectFilter::land().with_subtype(Subtype::Mountain));
        let change = TextChange::basic_land_type(Subtype::Forest, Subtype::Mountain).unwrap();
        let leaf = CompiledStaticAbility::landwalk(Subtype::Forest);
        let literal = leaf.clone().with_condition(forest.clone());
        let generated = leaf.with_implied_condition(forest.clone());
        let changed_literal = rewrite_static_model_words(&literal, change).unwrap();
        let P::Conditional { ability, condition, implied_words: false } = &changed_literal.payload else { panic!("authored conditional"); };
        assert_eq!(*condition, mountain);
        assert!(matches!(&ability.payload, P::Landwalk(ironsmith_core::LandwalkKind::Subtype { subtype: Subtype::Mountain, snow: false })));
        let protected = rewrite_static_model_words(&generated, change).unwrap();
        let P::Conditional { ability, condition, implied_words: true } = &protected.payload else { panic!("generated conditional"); };
        assert_eq!(*condition, forest);
        assert!(matches!(&ability.payload, P::Landwalk(ironsmith_core::LandwalkKind::Subtype { subtype: Subtype::Forest, snow: false })));
        let nested = generated.with_condition(forest.clone());
        let changed_nested = rewrite_static_model_words(&nested, change).unwrap();
        let P::Conditional { ability, condition, implied_words: false } = &changed_nested.payload else { panic!("authored outer scope must not merge into generated rules"); };
        assert_eq!(*condition, mountain);
        let P::Conditional { ability, condition, implied_words: true } = &ability.payload else { panic!("preserved generated inner scope"); };
        assert_eq!(*condition, forest);
        assert!(matches!(&ability.payload, P::Landwalk(ironsmith_core::LandwalkKind::Subtype { subtype: Subtype::Forest, snow: false })));
    }

    #[test]
    fn nested_attachment_definition_keeps_links_presentation_mana_and_earlier_capture() {
        let program = crate::resolution::ResolutionProgram::from_effects(vec![word_effect()])
            .with_linked_exile_pair(pair());
        let mut ability = AbilityModel::activated(TotalCost::from_cost(Cost::sacrifice(black())), program)
            .in_zones(vec![Zone::Graveyard]);
        let ironsmith_core::AbilityKind::Activated(activated) = &mut ability.kind else { unreachable!() };
        activated.choices.push(ironsmith_core::ChooseSpec::target(ironsmith_core::ChooseSpec::Object(black())));
        activated.activation_condition = Some(Condition::YouControl(black()));
        activated.mana_output = Some(vec![ManaSymbol::Black]);
        let original = model(P::Conditional {
            implied_words: false,
            condition: Condition::YouControl(black()),
            ability: Box::new(model(P::AttachedAbilityGrant(Box::new(
                ironsmith_core::AttachedAbilityGrant::new(ability, "Black Knight has this ability")
                    .with_condition(Condition::YouControl(black()))
                    .with_protection_attachment_exception(true),
            )))),
        });
        let captured = original.clone();
        let changed = rewrite_static_model_words(&original, change()).unwrap();
        assert_eq!(changed.label, "Black Knight's unchanged label");
        assert_eq!(changed.id, original.id);
        let P::Conditional { ability, condition, .. } = &changed.payload else { unreachable!() };
        assert_eq!(condition, &Condition::YouControl(blue()));
        let P::AttachedAbilityGrant(grant) = &ability.payload else { unreachable!() };
        assert_eq!(grant.display, "Black Knight has this ability");
        assert!(grant.protection_does_not_remove_controlled_attachments);
        assert_eq!(grant.condition, Some(Condition::YouControl(blue())));
        assert_eq!(grant.ability.functional_zones, vec![Zone::Graveyard]);
        let ironsmith_core::AbilityKind::Activated(activated) = &grant.ability.kind else { unreachable!() };
        assert_eq!(activated.effects.linked_exile_pair, Some(pair()));
        assert_eq!(activated.mana_output, Some(vec![ManaSymbol::Black]));
        assert_eq!(activated.activation_condition, Some(Condition::YouControl(blue())));
        assert_eq!(activated.choices, vec![ironsmith_core::ChooseSpec::target(ironsmith_core::ChooseSpec::Object(blue()))]);
        assert_eq!(activated.mana_cost.costs()[0].compiled_model(), Some(&ironsmith_core::Cost::Sacrifice(blue())));
        assert_eq!(activated.effects.flattened_default_effects()[0].downcast_ref::<DrawCardsEffect>().unwrap().count, Value::Count(blue()));
        let P::Conditional { ability, condition, .. } = &captured.payload else { unreachable!() };
        assert_eq!(condition, &Condition::YouControl(black()));
        let P::AttachedAbilityGrant(grant) = &ability.payload else { unreachable!() };
        let ironsmith_core::AbilityKind::Activated(activated) = &grant.ability.kind else { unreachable!() };
        assert_eq!(activated.effects.flattened_default_effects()[0].downcast_ref::<DrawCardsEffect>().unwrap().count, Value::Count(black()));
    }

    #[test]
    fn changed_static_model_materializes_changed_native_layer_effects() {
        let original = model(P::SetColors { filter: black(), colors: ColorSet::BLACK, exclude_from_color_identity: false });
        let changed = rewrite_static_model_words(&original, change()).unwrap();
        let source = crate::ids::ObjectId::from_raw(301);
        let controller = crate::ids::PlayerId::from_index(0);
        let game = crate::game_state::GameState::new(vec!["A".into(), "B".into()], 20);
        let effects = StaticAbility::from_model(changed).generate_effects(source, controller, &game);
        assert_eq!(effects.len(), 1);
        assert!(matches!(&effects[0].applies_to, crate::continuous::EffectTarget::Filter(filter) if filter == &blue()));
        assert!(matches!(&effects[0].modification, crate::continuous::Modification::SetColors(colors) if *colors == ColorSet::BLUE));
        let earlier = StaticAbility::from_model(original).generate_effects(source, controller, &game);
        assert!(matches!(&earlier[0].modification, crate::continuous::Modification::SetColors(colors) if *colors == ColorSet::BLACK));
    }

    #[test]
    fn linked_cast_permission_rewrites_whole_price_scope_and_on_use_definition() {
        let mana = ManaCost::from_pips(vec![vec![ManaSymbol::Black]]);
        let mut permission = ironsmith_core::GrantSpec::new(ironsmith_core::Grantable::AlternativePrice {
            costs: vec![Cost::mana(mana.clone()), Cost::sacrifice(black())], origin: Some(Zone::Exile),
        }, black(), Zone::Exile);
        permission.beneficiary = PlayerFilter::ControlsMost { filter: Box::new(black()) };
        permission.requires_linked_exile_pair = true;
        permission.may_look_at_linked_exile = true;
        permission.linked_exile_pair = Some(pair());
        permission.max_plays = Some(2);
        permission.filtered_zone_surface = Some("black is presentation".into());
        permission.cast_this_way_filter = Some(black());
        permission.cast_this_way_grants.push(CompiledStaticAbility::protection(ironsmith_core::ProtectionFrom::Color(ColorSet::BLACK)));
        permission.on_use_effects.push(word_effect());
        let changed = rewrite_static_model_words(&model(P::Grants(Box::new(permission))), change()).unwrap();
        let P::Grants(permission) = changed.payload else { unreachable!() };
        assert_eq!(permission.filter, blue());
        assert_eq!(permission.cast_this_way_filter, Some(blue()));
        assert_eq!(permission.beneficiary, PlayerFilter::ControlsMost { filter: Box::new(blue()) });
        assert_eq!(permission.linked_exile_pair, Some(pair()));
        assert!(permission.requires_linked_exile_pair && permission.may_look_at_linked_exile);
        assert_eq!(permission.max_plays, Some(2));
        assert_eq!(permission.filtered_zone_surface.as_deref(), Some("black is presentation"));
        let ironsmith_core::Grantable::AlternativePrice { costs, origin } = permission.grantable else { unreachable!() };
        assert_eq!(origin, Some(Zone::Exile));
        assert_eq!(costs[0].compiled_model(), Some(&ironsmith_core::Cost::Mana(mana)));
        assert_eq!(costs[1].compiled_model(), Some(&ironsmith_core::Cost::Sacrifice(blue())));
        assert_eq!(permission.on_use_effects[0].downcast_ref::<DrawCardsEffect>().unwrap().count, Value::Count(blue()));
        assert!(matches!(&permission.cast_this_way_grants[0].payload, P::Protection(ironsmith_core::ProtectionFrom::Color(colors)) if *colors == ColorSet::BLUE));
    }

    #[test]
    fn prevention_follow_up_keeps_amount_basis_and_captured_tag() {
        let changed = rewrite_static_model_words(&model(P::PreventMatchingDamageWithFollowUp(
            ironsmith_core::StaticDamagePreventionFollowUp {
                source_filter: black(), target_player_filter: Some(PlayerFilter::ChosenPlayer),
                target_object_filter: Some(black()), combat_only: true, noncombat_only: false,
                damage_source_tag: Some("black-damage-source".into()), effects: vec![word_effect()],
                display: "black-damage-source is an identity".into(),
                amount_basis: ironsmith_core::PreventionFollowUpAmount::Proposed,
            },
        )), change()).unwrap();
        let P::PreventMatchingDamageWithFollowUp(spec) = changed.payload else { unreachable!() };
        assert_eq!(spec.source_filter, blue());
        assert_eq!(spec.target_object_filter, Some(blue()));
        assert_eq!(spec.target_player_filter, Some(PlayerFilter::ChosenPlayer));
        assert_eq!(spec.damage_source_tag.unwrap().as_str(), "black-damage-source");
        assert_eq!(spec.amount_basis, ironsmith_core::PreventionFollowUpAmount::Proposed);
        assert!(spec.combat_only && !spec.noncombat_only);
        assert_eq!(spec.effects[0].downcast_ref::<DrawCardsEffect>().unwrap().count, Value::Count(blue()));
    }

    #[test]
    fn entry_program_retains_linked_pair_and_source_surface_through_self_replacement() {
        let program = crate::resolution::ResolutionProgram::new(vec![crate::resolution::ResolutionSegment {
            ability_designations: Default::default(),
            default_effects: vec![word_effect()], starts_new_source_line: true,
            self_replacements: vec![crate::resolution::SelfReplacementBranch {
                condition: Condition::YouControl(black()), replacement_effects: vec![word_effect()],
                presentation_label: None, condition_after_replacement: true,
                leading_instead_surface: true, starts_new_source_line: true, repeated_duration_surface: false,
            }],
        }]).with_linked_exile_pair(pair());
        let original = CompiledStaticAbility::as_enters_effect_program(
            program, "Black Knight", true, true, None,
        ).with_entry_instead_surface();
        let changed = rewrite_static_model_words(&original, change()).unwrap();
        let P::AsEntersEffectProgram {
            program, subject, also_turns_face_up, turns_face_up_only,
            uses_enters_with_counter_surface, entry_instead_surface, ..
        } = changed.payload else { unreachable!() };
        assert_eq!(subject, "Black Knight");
        assert!(also_turns_face_up && uses_enters_with_counter_surface && entry_instead_surface);
        assert!(!turns_face_up_only);
        assert_eq!(program.linked_exile_pair, Some(pair()));
        assert!(program.segments[0].starts_new_source_line);
        let branch = &program.segments[0].self_replacements[0];
        assert_eq!(branch.condition, Condition::YouControl(blue()));
        assert!(branch.condition_after_replacement && branch.leading_instead_surface && branch.starts_new_source_line);
        assert_eq!(branch.replacement_effects[0].downcast_ref::<DrawCardsEffect>().unwrap().count, Value::Count(blue()));
        assert_eq!(program.flattened_default_effects()[0].downcast_ref::<DrawCardsEffect>().unwrap().count, Value::Count(blue()));
    }

    #[test]
    fn landwalk_and_cost_condition_words_change_but_runtime_selected_types_do_not() {
        let mut filter = ObjectFilter::default();
        filter.chosen_creature_type = true;
        let original = model(P::AddChosenCreatureType { filter, display: "chosen Elf is not an authored literal".into(), replace_existing: false });
        let changed = rewrite_static_model_words(&original, TextChange::creature_type(Subtype::Elf, Subtype::Vampire).unwrap()).unwrap();
        let P::AddChosenCreatureType { filter, display, .. } = changed.payload else { unreachable!() };
        assert!(filter.chosen_creature_type);
        assert_eq!(display, "chosen Elf is not an authored literal");
        let original = model(P::BlockingAsThoughNoLandwalk(ironsmith_core::static_ability_model::BlockingAsThoughNoLandwalkSpec {
            objects: ObjectFilter::default(),
            landwalk: Some(ironsmith_core::LandwalkKind::Subtype { subtype: Subtype::Island, snow: true }),
            display: "Island is presentation".into(),
        }));
        let changed = rewrite_static_model_words(&original, TextChange::basic_land_type(Subtype::Island, Subtype::Forest).unwrap()).unwrap();
        let P::BlockingAsThoughNoLandwalk(spec) = changed.payload else { unreachable!() };
        assert_eq!(spec.landwalk, Some(ironsmith_core::LandwalkKind::Subtype { subtype: Subtype::Forest, snow: true }));
        let mut condition = ThisSpellCostCondition::YouDealtCombatDamageToPlayerWithSubtypeThisTurn(Subtype::Elf);
        spell_cost_condition_words(&mut condition, TextChange::creature_type(Subtype::Elf, Subtype::Vampire).unwrap()).unwrap();
        assert_eq!(condition, ThisSpellCostCondition::YouDealtCombatDamageToPlayerWithSubtypeThisTurn(Subtype::Vampire));
    }

    #[test]
    fn opaque_child_and_lossy_native_combinations_hold_without_mutating_parent() {
        let original = model(P::EquipmentGrant(vec![
            CompiledStaticAbility::protection(ironsmith_core::ProtectionFrom::Color(ColorSet::BLACK)),
            model(P::SetColors { filter: black(), colors: Color::ALL.into_iter().collect(), exclude_from_color_identity: false }),
        ]));
        assert!(matches!(rewrite_static_model_words(&original, change()), Err(Error::StaticAbility(_))));
        let P::EquipmentGrant(children) = &original.payload else { unreachable!() };
        assert!(matches!(&children[0].payload, P::Protection(ironsmith_core::ProtectionFrom::Color(colors)) if *colors == ColorSet::BLACK));
        let all_colors: ColorSet = Color::ALL.into_iter().collect();
        let lossy = [
            model(P::SetColors { filter: black(), colors: all_colors, exclude_from_color_identity: false }),
            model(P::ExileWouldDieInstead {
                filter: black(), damaged_by: None, damager_filter: Some(black()), damager_filter_surface: None,
                exile_with_counters: vec![], follow_up_effects: vec![word_effect()],
            }),
            model(P::EntersWithCountersAndSubtypesForFilter {
                filter: black(), counter: ironsmith_core::CounterType::PlusOnePlusOne,
                counter_kinds_from: None,
                count: Value::Fixed(1), count_condition: Some(Condition::YouControl(black())),
                otherwise_count: None, subtypes: vec![Subtype::Elf],
            }),
        ];
        for original in lossy {
            assert!(matches!(rewrite_static_model_words(&original, change()), Err(Error::StaticAbility(_))));
        }
    }
    #[test]
    fn immutable_static_rewrites_retain_nested_grant_occurrences_and_old_captures() {
        let original = StaticAbility::from_model(model(P::EquipmentGrant(vec![
            CompiledStaticAbility::protection(ironsmith_core::ProtectionFrom::Color(ColorSet::BLACK)),
        ])));
        let captured = original.clone();
        let first = original.with_text_change(change()).unwrap();
        let repeated = original.with_text_change(change()).unwrap();
        assert!(std::sync::Arc::ptr_eq(&first.0, &repeated.0));
        assert_eq!(first.instance_id(), original.instance_id());
        let first_child = &first.equipment_grant_abilities().unwrap()[0];
        let repeated_child = &repeated.equipment_grant_abilities().unwrap()[0];
        assert_eq!(first_child.instance_id(), repeated_child.instance_id());
        assert_eq!(first_child.protection_from(), Some(&ironsmith_core::ProtectionFrom::Color(ColorSet::BLUE)));
        assert_eq!(captured.equipment_grant_abilities().unwrap()[0].protection_from(),
            Some(&ironsmith_core::ProtectionFrom::Color(ColorSet::BLACK)));
        let second = first.with_text_change(TextChange::color(Color::Blue, Color::Green).unwrap()).unwrap();
        let again = repeated.with_text_change(TextChange::color(Color::Blue, Color::Green).unwrap()).unwrap();
        assert_eq!(second.equipment_grant_abilities().unwrap()[0].instance_id(),
            again.equipment_grant_abilities().unwrap()[0].instance_id());
        assert_eq!(second.equipment_grant_abilities().unwrap()[0].protection_from(),
            Some(&ironsmith_core::ProtectionFrom::Color(ColorSet::GREEN)));
    }

    #[test]
    fn a_replaced_public_static_executor_cannot_reuse_its_old_text_cache() {
        let mut original = StaticAbility::protection(ironsmith_core::ProtectionFrom::Color(ColorSet::BLACK));
        let _first = original.with_text_change(change()).unwrap();
        original.0 = StaticAbility::protection(ironsmith_core::ProtectionFrom::Color(ColorSet::GREEN)).0;
        let current = original.with_text_change(change()).unwrap();
        assert_eq!(current.protection_from(), Some(&ironsmith_core::ProtectionFrom::Color(ColorSet::GREEN)));
    }

    #[test]
    fn static_type_word_sets_collapse_duplicate_destinations() {
        let original = model(P::AddSubtypes { filter: ObjectFilter::creature(),
            subtypes: vec![Subtype::Human, Subtype::Vampire] });
        let changed = rewrite_static_model_words(&original,
            TextChange::creature_type(Subtype::Human, Subtype::Vampire).unwrap()).unwrap();
        let P::AddSubtypes { subtypes, .. } = changed.payload else { unreachable!() };
        assert_eq!(subtypes, vec![Subtype::Vampire]);
    }

    #[ignore = "custom mechanic"]
    #[test]
    fn named_price_filter_rewrites_but_complete_identity_and_policy_do_not() {
        let original=model(P::NamedCastingPriceReduction {filter:black(),keywords:vec!["black human craft".into()],maximum:2,optional:true});
        let changed=rewrite_static_model_words(&original,change()).unwrap();
        let P::NamedCastingPriceReduction {filter,keywords,maximum,optional}=changed.payload else {panic!("typed named price")};
        assert_eq!(filter,blue());assert_eq!(keywords,vec!["black human craft"]);assert_eq!(maximum,2);assert!(optional);
        assert_eq!(changed.label,original.label);
    }

    #[test]
    fn creation_selection_replacement_visits_player_and_template_but_keeps_catalog_identity() {
        let definition=crate::cards::CardDefinitionBuilder::new(crate::ids::CardId::new(),"Black Human")
            .card_types(vec![crate::types::CardType::Creature]).subtypes(vec![Subtype::Human]).build();
        let template=Effect::new(crate::effects::CreateCardsEffect {
            definitions:vec![definition.clone()],definition_scope:None,definition_refs:Vec::new(),
            operation_label:Some("black human conjure".into()),selection:ironsmith_core::CardCreationSelection::Named("Black Human".into()),
            count:Value::Count(black()),player:PlayerFilter::You,zone:Zone::Hand,
            library_position:ironsmith_core::CardCreationLibraryPosition::Top,
        });
        let original=model(P::CardCreationSelectionReplacement {operation_label:Some("black human conjure".into()),
            player:PlayerFilter::ControlsMost{filter:Box::new(black())},replacement:template,display:"Black Human identity".into()});
        let changed=rewrite_static_model_words(&original,change()).unwrap();
        let P::CardCreationSelectionReplacement {operation_label,player,replacement,display}=changed.payload else {panic!("typed creation replacement")};
        assert_eq!(operation_label.as_deref(),Some("black human conjure"));assert_eq!(display,"Black Human identity");
        assert_eq!(player,PlayerFilter::ControlsMost{filter:Box::new(blue())});
        let template=replacement.downcast_ref::<crate::effects::CreateCardsEffect>().unwrap();
        assert_eq!(template.count,Value::Count(blue()));assert_eq!(template.selection,ironsmith_core::CardCreationSelection::Named("Black Human".into()));
        assert_eq!(template.definitions[0].card.id,definition.card.id);assert_eq!(template.definitions[0].card.name,definition.card.name);
        assert_eq!(template.definitions[0].card.subtypes,definition.card.subtypes);
    }

    #[test]
    fn derived_preparation_keeps_full_identity_and_printed_price_recipe() {
        let mut grantable=ironsmith_core::Grantable::DerivedAlternativeCast(ironsmith_core::DerivedAlternativeCast::ExilePreparationFromCardManaCost {
            reduction:2,optional_cast:true,label:Some("black human preparation".into()),
        });
        grantable_words(&mut grantable, change(), rewrite_static_model_words).unwrap();
        assert!(matches!(grantable,ironsmith_core::Grantable::DerivedAlternativeCast(ironsmith_core::DerivedAlternativeCast::ExilePreparationFromCardManaCost {
            reduction:2,optional_cast:true,label:Some(label),
        }) if label=="black human preparation"));
    }
}
