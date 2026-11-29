use crate::effect::{Condition, Effect, Restriction, Value};
use crate::filter::Comparison;
use crate::target::{ChooseSpec, ObjectFilter, PlayerFilter};

fn comparison_mentions_iterated_player(comparison: &Comparison) -> bool {
    match comparison {
        Comparison::EqualExpr(value)
        | Comparison::NotEqualExpr(value)
        | Comparison::LessThanExpr(value)
        | Comparison::LessThanOrEqualExpr(value)
        | Comparison::GreaterThanExpr(value)
        | Comparison::GreaterThanOrEqualExpr(value) => value_mentions_iterated_player(value),
        _ => false,
    }
}

fn comparison_contains_pending_effect_metric(comparison: &Comparison) -> bool {
    match comparison {
        Comparison::EqualExpr(value)
        | Comparison::NotEqualExpr(value)
        | Comparison::LessThanExpr(value)
        | Comparison::LessThanOrEqualExpr(value)
        | Comparison::GreaterThanExpr(value)
        | Comparison::GreaterThanOrEqualExpr(value) => value_contains_pending_effect_metric(value),
        _ => false,
    }
}

pub fn object_filter_mentions_iterated_player(filter: &ObjectFilter) -> bool {
    [
        filter.controller.as_ref(),
        filter.cast_by.as_ref(),
        filter.owner.as_ref(),
        filter.targets_player.as_ref(),
        filter.targets_only_player.as_ref(),
        filter
            .attacking_player_or_planeswalker_controlled_by
            .as_ref(),
        filter.protected_by.as_ref(),
        filter.attached_to_player.as_ref(),
        filter.entered_battlefield_controller.as_ref(),
        filter
            .counters_put_on_this_turn
            .as_ref()
            .map(|constraint| &constraint.source_controller),
        filter.discarded_or_cycled_this_turn_by.as_ref(),
        filter.dealt_damage_to_player_this_turn.as_ref(),
        filter.last_drawn_this_turn.as_ref(),
    ]
    .into_iter()
    .flatten()
    .any(PlayerFilter::mentions_iterated_player)
        || filter
            .targets_object
            .as_deref()
            .is_some_and(object_filter_mentions_iterated_player)
        || filter
            .targets_only_object
            .as_deref()
            .is_some_and(object_filter_mentions_iterated_player)
        || filter
            .attached_to_object
            .as_deref()
            .is_some_and(object_filter_mentions_iterated_player)
        || filter
            .blocked_or_was_blocked_by_this_turn
            .as_deref()
            .is_some_and(object_filter_mentions_iterated_player)
        || filter
            .no_shared_creature_types_with
            .iter()
            .any(object_filter_mentions_iterated_player)
        || filter
            .characteristic_relations
            .iter()
            .any(|relation| object_filter_mentions_iterated_player(&relation.comparison))
        || filter
            .any_of
            .iter()
            .any(object_filter_mentions_iterated_player)
        || [
            filter.power.as_ref(),
            filter.toughness.as_ref(),
            filter.total_power_toughness.as_ref(),
            filter.mana_value.as_ref(),
            filter.color_count.as_ref(),
            filter.card_type_count.as_ref(),
        ]
        .into_iter()
        .flatten()
        .any(comparison_mentions_iterated_player)
}

fn object_filter_contains_pending_effect_metric(filter: &ObjectFilter) -> bool {
    filter
        .targets_object
        .as_deref()
        .is_some_and(object_filter_contains_pending_effect_metric)
        || filter
            .targets_only_object
            .as_deref()
            .is_some_and(object_filter_contains_pending_effect_metric)
        || filter
            .blocked_or_was_blocked_by_this_turn
            .as_deref()
            .is_some_and(object_filter_contains_pending_effect_metric)
        || filter
            .no_shared_creature_types_with
            .iter()
            .any(object_filter_contains_pending_effect_metric)
        || filter
            .characteristic_relations
            .iter()
            .any(|relation| object_filter_contains_pending_effect_metric(&relation.comparison))
        || filter
            .any_of
            .iter()
            .any(object_filter_contains_pending_effect_metric)
        || [
            filter.power.as_ref(),
            filter.toughness.as_ref(),
            filter.total_power_toughness.as_ref(),
            filter.mana_value.as_ref(),
            filter.color_count.as_ref(),
            filter.card_type_count.as_ref(),
        ]
        .into_iter()
        .flatten()
        .any(comparison_contains_pending_effect_metric)
}

pub fn choose_spec_mentions_iterated_player(spec: &ChooseSpec) -> bool {
    match spec {
        ChooseSpec::SurfaceHinted { spec, .. }
        | ChooseSpec::Target(spec)
        | ChooseSpec::WithCount(spec, _) => choose_spec_mentions_iterated_player(spec),
        ChooseSpec::WithCountValue(spec, _, value) => {
            choose_spec_mentions_iterated_player(spec) || value_mentions_iterated_player(value)
        }
        ChooseSpec::Player(player)
        | ChooseSpec::PlayerOrPlaneswalker(player)
        | ChooseSpec::EachPlayer(player) => player.mentions_iterated_player(),
        ChooseSpec::Object(filter) | ChooseSpec::All(filter) => {
            object_filter_mentions_iterated_player(filter)
        }
        _ => false,
    }
}

fn choose_spec_contains_pending_effect_metric(spec: &ChooseSpec) -> bool {
    match spec {
        ChooseSpec::SurfaceHinted { spec, .. }
        | ChooseSpec::Target(spec)
        | ChooseSpec::WithCount(spec, _) => choose_spec_contains_pending_effect_metric(spec),
        ChooseSpec::WithCountValue(spec, _, value) => {
            choose_spec_contains_pending_effect_metric(spec)
                || value_contains_pending_effect_metric(value)
        }
        ChooseSpec::Object(filter) | ChooseSpec::All(filter) => {
            object_filter_contains_pending_effect_metric(filter)
        }
        _ => false,
    }
}

pub fn value_mentions_iterated_player(value: &Value) -> bool {
    match value {
        Value::DamageHistory(query) => {
            query
                .reference_specs()
                .any(choose_spec_mentions_iterated_player)
                || query
                    .object_filters()
                    .any(object_filter_mentions_iterated_player)
                || query
                    .player_filter()
                    .is_some_and(PlayerFilter::mentions_iterated_player)
        }

        Value::SurfaceHinted { value, .. }
        | Value::Scaled(value, _)
        | Value::DividedRoundedDown(value, _)
        | Value::HalfRoundedDown(value) => value_mentions_iterated_player(value),
        Value::Add(left, right) | Value::Min(left, right) => {
            value_mentions_iterated_player(left) || value_mentions_iterated_player(right)
        }
        Value::Count(filter)
        | Value::CountScaled(filter, _)
        | Value::GreatestCount(filter)
        | Value::LeastCount(filter)
        | Value::GreatestSharedCreatureTypeCount(filter)
        | Value::GreatestSharedNameCount(filter)
        | Value::CardTypesSharedByAll(filter)
        | Value::TotalPower(filter)
        | Value::TotalToughness(filter)
        | Value::TotalManaValue(filter)
        | Value::GreatestPower(filter)
        | Value::GreatestToughness(filter)
        | Value::GreatestManaValue(filter)
        | Value::LeastPower(filter)
        | Value::LeastToughness(filter)
        | Value::LeastManaValue(filter)
        | Value::BasicLandTypesAmong(filter)
        | Value::CreatureTypesAmong(filter)
        | Value::PermanentTypesAmong(filter)
        | Value::CardTypesAmong(filter)
        | Value::ColorsAmong(filter)
        | Value::ColorPairsAmong(filter)
        | Value::DistinctCounterTypesAmong(filter)
        | Value::DistinctNames(filter)
        | Value::DistinctManaValues(filter)
        | Value::DistinctManaCosts(filter)
        | Value::UnlockedDoorsAmong(filter)
        | Value::DistinctPowers(filter) => object_filter_mentions_iterated_player(filter),
        Value::PlayersWhoControl { players, filter }
        | Value::PlayersWhoControlMoreThanYou { players, filter }
        | Value::PlayersWhoControlAtLeastMoreThanYou {
            players, filter, ..
        } => players.mentions_iterated_player() || object_filter_mentions_iterated_player(filter),
        Value::StaticAbilitiesAmong { filter, .. } => {
            object_filter_mentions_iterated_player(filter)
        }
        Value::PriorEffectMetric { query, .. } | Value::PendingPriorEffectMetric(query) => {
            query
                .filter
                .as_ref()
                .is_some_and(object_filter_mentions_iterated_player)
                || query
                    .player
                    .as_ref()
                    .is_some_and(PlayerFilter::mentions_iterated_player)
        }
        Value::PowerOf(spec)
        | Value::BasePowerOf(spec)
        | Value::StationContributionOf(spec)
        | Value::ToughnessOf(spec)
        | Value::ManaValueOf(spec)
        | Value::CommanderCastCountOf(spec)
        | Value::ColorsOf(spec)
        | Value::ChosenColorsOf(spec)
        | Value::NotedCreatureTypeCount(spec)
        | Value::TypeCountOf(spec)
        | Value::GenericManaInManaCostOf(spec)
        | Value::TotalToxicValueOf(spec)
        | Value::ManaSymbolsInManaCostOf { spec, .. }
        | Value::CountersOn(spec, _) => choose_spec_mentions_iterated_player(spec),
        Value::CreaturesDiedThisTurnControlledBy(player)
        | Value::CountPlayers(player)
        | Value::CountPlayersWithCardsInHandAtLeast(player, _)
        | Value::CountPlayersWithCardsInLibraryAtMost(player, _)
        | Value::CountPlayersWithCardsInGraveyardAtLeast(player, _)
        | Value::CountPlayersWithPoisonCountersAtLeast(player, _)
        | Value::PartySize(player)
        | Value::LifeTotal(player)
        | Value::MaximumLifeTotal(player) | Value::MinimumLifeTotal(player)
        | Value::CountPlayersBelowHalfStartingLifeTotal(player)
        | Value::LifeTotalAsTurnBegan(player)
        | Value::LifeTotalDifference(player)
        | Value::UnspentMana(player)
        | Value::Speed(player)
        | Value::StartingLifeTotal(player)
        | Value::StartingDeckSize(player)
        | Value::HalfLifeTotalRoundedUp(player)
        | Value::HalfLifeTotalRoundedDown(player)
        | Value::HalfStartingLifeTotalRoundedUp(player)
        | Value::HalfStartingLifeTotalRoundedDown(player)
        | Value::CardsInHand(player)
        | Value::CardsInLibrary(player)
        | Value::DevotionToChosenColor(player)
        | Value::LifeGainedThisTurn(player)
        | Value::LifeLostThisTurn(player)
        | Value::CardsDiscardedThisTurn(player)
        | Value::AttractionsVisitedThisTurn(player)
        | Value::DamageDealtToPlayersThisTurn(player)
        | Value::NoncombatDamageDealtToPlayersThisTurn(player)
        | Value::MaxCardsDrawnThisTurn(player)
        | Value::MaxDiceRolledThisTurn(player)
        | Value::LandsEnteredBattlefieldThisTurn(player)
        | Value::MaxCardsInHand(player)
        | Value::MaxSpeed(player)
        | Value::CardsInGraveyard(player)
        | Value::SpellsCastThisTurn(player)
        | Value::SpellsCastBeforeThisTurn(player)
        | Value::CommanderCastCount(player)
        | Value::CommandersCastFromCommandZoneBy(player)
        | Value::CardTypesInGraveyard(player)
        | Value::PlayerCounters(player, _)
        | Value::PlayerVoteCount(player) => player.mentions_iterated_player(),
        Value::NoncombatDamageDealtBySourcesControlledThisTurn { player, .. }
        | Value::Devotion { player, .. }
        | Value::DevotionToColors { player, .. } => player.mentions_iterated_player(),
        Value::SpellsCastThisTurnMatching { player, filter, .. }
        | Value::TotalManaValueOfSpellsCastThisTurnMatching { player, filter, .. } => {
            player.mentions_iterated_player() || object_filter_mentions_iterated_player(filter)
        }
        Value::TurnHistoryCount(query) => {
            use ironsmith_core::TurnHistoryCount;

            match query {
                TurnHistoryCount::Died { filter, .. }
                | TurnHistoryCount::EnteredBattlefield(filter)
                | TurnHistoryCount::DealtExcessDamage(filter)
                | TurnHistoryCount::DiedTotalPower(filter)
                | TurnHistoryCount::MovedZones { filter, .. } | TurnHistoryCount::MovedZonesEver { filter, .. }
                | TurnHistoryCount::CountersRemovedFrom { filter, .. } => {
                    object_filter_mentions_iterated_player(filter)
                }
                TurnHistoryCount::CountersPutOn {
                    source_controller,
                    filter,
                    ..
                } => {
                    source_controller
                        .as_ref()
                        .is_some_and(|player| player.mentions_iterated_player())
                        || object_filter_mentions_iterated_player(filter)
                }
                TurnHistoryCount::LibrarySearches { player, .. }
                | TurnHistoryCount::TokensCreated(player)
                | TurnHistoryCount::TurnedFaceUp(player)
                | TurnHistoryCount::PlayersAttackedThisCombat(player)
                | TurnHistoryCount::OpponentsAttacked(player)
                | TurnHistoryCount::PlayersDiscarded(player)
                | TurnHistoryCount::PlayersDealtDamage(player)
                | TurnHistoryCount::DiscardedOrCycled(player)
                | TurnHistoryCount::Cycled(player)
                | TurnHistoryCount::LandsPlayed(player)
                | TurnHistoryCount::PlayerCountersRemoved { player, .. }
                | TurnHistoryCount::KeywordActionsPerformed { player, .. }
                | TurnHistoryCount::CardsDrawn(player)
                | TurnHistoryCount::PlayersLostLife(player)
                | TurnHistoryCount::UntappedLandsAtTurnStart(player)
                | TurnHistoryCount::Descended(player)
                | TurnHistoryCount::ColorsAmongPermanentsAndSpellsCast(player) => {
                    player.mentions_iterated_player()
                }
                TurnHistoryCount::PutIntoGraveyard { owner, .. } => {
                    owner.mentions_iterated_player()
                }
                TurnHistoryCount::MaxEnteredBattlefieldByController { player, filter }
                | TurnHistoryCount::Sacrificed { player, filter }
                | TurnHistoryCount::TokensCreatedMatching { player, filter }
                | TurnHistoryCount::SacrificedCardTypes { player, filter }
                | TurnHistoryCount::SacrificedDistinct { player, filter, .. }
                | TurnHistoryCount::CreaturesAttackedWith { player, filter, .. } => {
                    player.mentions_iterated_player()
                        || object_filter_mentions_iterated_player(filter)
                }
                TurnHistoryCount::PlayersDealtCombatDamageBy { players, sources } => {
                    players.mentions_iterated_player()
                        || object_filter_mentions_iterated_player(sources)
                }
                TurnHistoryCount::CombatDamageSourcesToPlayers { player, recipients, filter } => {
                    player.mentions_iterated_player()
                        || recipients.mentions_iterated_player()
                        || object_filter_mentions_iterated_player(filter)
                }
                TurnHistoryCount::SpellsCast { player, filter, .. } => {
                    player.mentions_iterated_player()
                        || object_filter_mentions_iterated_player(filter)
                }
                TurnHistoryCount::DestroyedBy { filter, cause } => {
                    object_filter_mentions_iterated_player(filter)
                        || cause
                            .source_filter
                            .as_ref()
                            .is_some_and(object_filter_mentions_iterated_player)
                }
                TurnHistoryCount::CastSpellsCounteredBy {
                    caster,
                    filter,
                    cause,
                } => {
                    caster.mentions_iterated_player()
                        || object_filter_mentions_iterated_player(filter)
                        || cause
                            .source_filter
                            .as_ref()
                            .is_some_and(object_filter_mentions_iterated_player)
                }
                TurnHistoryCount::DamageDealtToSource | TurnHistoryCount::DamageDealtBySource => {
                    false
                }
            }
        }
        _ => false,
    }
}

pub fn value_contains_pending_effect_metric(value: &Value) -> bool {
    match value {
        Value::DamageHistory(query) => {
            query
                .reference_specs()
                .any(choose_spec_contains_pending_effect_metric)
                || query
                    .object_filters()
                    .any(object_filter_contains_pending_effect_metric)
        }

        Value::PendingEffectMetric { .. }
        | Value::PendingEffectMetricOffset { .. }
        | Value::PendingComparisonLeft
        | Value::PendingComparisonRight
        | Value::PendingComparisonDifference
        | Value::PendingPriorEffectMetric(_) => true,
        Value::SurfaceHinted { value, .. }
        | Value::Scaled(value, _)
        | Value::DividedRoundedDown(value, _)
        | Value::HalfRoundedDown(value) => value_contains_pending_effect_metric(value),
        Value::Add(left, right) | Value::Min(left, right) => {
            value_contains_pending_effect_metric(left)
                || value_contains_pending_effect_metric(right)
        }
        Value::Count(filter)
        | Value::CountScaled(filter, _)
        | Value::GreatestCount(filter)
        | Value::LeastCount(filter)
        | Value::GreatestSharedCreatureTypeCount(filter)
        | Value::GreatestSharedNameCount(filter)
        | Value::CardTypesSharedByAll(filter)
        | Value::TotalPower(filter)
        | Value::TotalToughness(filter)
        | Value::TotalManaValue(filter)
        | Value::GreatestPower(filter)
        | Value::GreatestToughness(filter)
        | Value::GreatestManaValue(filter)
        | Value::LeastPower(filter)
        | Value::LeastToughness(filter)
        | Value::LeastManaValue(filter)
        | Value::BasicLandTypesAmong(filter)
        | Value::CreatureTypesAmong(filter)
        | Value::PermanentTypesAmong(filter)
        | Value::CardTypesAmong(filter)
        | Value::ColorsAmong(filter)
        | Value::ColorPairsAmong(filter)
        | Value::DistinctCounterTypesAmong(filter)
        | Value::DistinctNames(filter)
        | Value::DistinctManaValues(filter)
        | Value::DistinctManaCosts(filter)
        | Value::UnlockedDoorsAmong(filter)
        | Value::DistinctPowers(filter) => object_filter_contains_pending_effect_metric(filter),
        Value::PlayersWhoControl { filter, .. }
        | Value::PlayersWhoControlMoreThanYou { filter, .. }
        | Value::PlayersWhoControlAtLeastMoreThanYou { filter, .. } => {
            object_filter_contains_pending_effect_metric(filter)
        }
        Value::StaticAbilitiesAmong { filter, .. } => {
            object_filter_contains_pending_effect_metric(filter)
        }
        Value::PowerOf(spec)
        | Value::BasePowerOf(spec)
        | Value::StationContributionOf(spec)
        | Value::ToughnessOf(spec)
        | Value::ManaValueOf(spec)
        | Value::CommanderCastCountOf(spec)
        | Value::ColorsOf(spec)
        | Value::ChosenColorsOf(spec)
        | Value::NotedCreatureTypeCount(spec)
        | Value::TypeCountOf(spec)
        | Value::GenericManaInManaCostOf(spec)
        | Value::TotalToxicValueOf(spec)
        | Value::ManaSymbolsInManaCostOf { spec, .. }
        | Value::CountersOn(spec, _) => choose_spec_contains_pending_effect_metric(spec),
        Value::SpellsCastThisTurnMatching { filter, .. }
        | Value::TotalManaValueOfSpellsCastThisTurnMatching { filter, .. } => {
            object_filter_contains_pending_effect_metric(filter)
        }
        _ => false,
    }
}

fn anthem_count_mentions_iterated_player(count: &ironsmith_core::AnthemCountExpression) -> bool {
    use ironsmith_core::AnthemCountExpression;
    match count {
        AnthemCountExpression::MatchingFilter(filter)
        | AnthemCountExpression::GreatestManaValueAmong(filter)
        | AnthemCountExpression::AttachedToSource(filter)
        | AnthemCountExpression::AttachedToAffected(filter)
        | AnthemCountExpression::CountersAmong(filter, _)
        | AnthemCountExpression::DistinctCounterTypesAmong(filter)
        | AnthemCountExpression::BasicLandTypesAmong(filter)
        | AnthemCountExpression::CreatureTypesAmong(filter) => {
            object_filter_mentions_iterated_player(filter)
        }
        AnthemCountExpression::CommanderCastCount(player)
        | AnthemCountExpression::PlayerSpeed(player)
        | AnthemCountExpression::TotalUnspentMana(player)
        | AnthemCountExpression::PlayerCounters(player, _)
        | AnthemCountExpression::UnspentMana { player, .. } => player.mentions_iterated_player(),
        AnthemCountExpression::GraveyardsWithAtLeastCards { .. } => false,
        _ => false,
    }
}

pub fn condition_mentions_iterated_player(condition: &Condition) -> bool {
    use Condition::*;
    match condition {
        YouControl(filter)
        | OpponentControls(filter)
        | YouHaveCardInHandMatching(filter)
        | TopCardOfYourLibraryMatches(filter)
        | ObjectEnteredBattlefieldThisTurn(filter)
        | ObjectEnteredBattlefieldLastTurn(filter)
        | ObjectPutIntoGraveyardFromBattlefieldThisTurn(filter)
        | SourceCrewedByExactly { filter, .. }
        | SourceMatches(filter)
        | AttachedToSourceMatches(filter)
        | TaggedObjectMatches(_, filter)
        | TargetMatches(filter) => object_filter_mentions_iterated_player(filter),
        AttachmentCount {
            attachment, host, ..
        } => {
            object_filter_mentions_iterated_player(attachment)
                || matches!(
                    host,
                    ironsmith_core::AttachmentConditionHost::Matching(filter)
                        if object_filter_mentions_iterated_player(filter)
                )
        }
        PlayerControls { player, filter }
        | PlayerHasAtLeast { player, filter, .. }
        | PlayerControlsExactly { player, filter, .. }
        | PlayerHasAtLeastWithDifferentPowers { player, filter, .. }
        | PlayerControlsMost { player, filter }
        | PlayerControlsMoreThanEachOtherPlayer { player, filter }
        | PlayerControlsMoreThanYou { player, filter }
        | AnOpponentControlsMoreThanPlayer { player, filter }
        | AnOpponentHasFewerThanPlayer { player, filter }
        | PlayerTaggedObjectMatches { player, filter, .. } => {
            player.mentions_iterated_player() || object_filter_mentions_iterated_player(filter)
        }
        PlayerControlsBasicLandTypesAmongLandsOrMore { player, .. }
        | PlayerLifeAtMostHalfStartingLifeTotal { player }
        | PlayerLifeLessThanHalfStartingLifeTotal { player }
        | PlayerHasLessLifeThanYou { player }
        | PlayerHasMoreLifeThanYou { player }
        | PlayerHasNoOpponentWithMoreLifeThan { player }
        | PlayerHasMoreLifeThanEachOtherPlayer { player }
        | PlayerHasMoreLifeThanAnotherOpponent { player }
        | PlayerIsMonarch { player }
        | PlayerWasMonarchAtTurnStart { player }
        | PlayerIsYou { player }
        | PlayerHasInitiative { player }
        | PlayerHasCitysBlessing { player }
        | PlayerNamedActionHistory { player, .. } | PlayerHasDesignation { player, .. }
        | PlayerHasEnduringStory { player }
        | SourceIsRingBearer { player }
        | PlayerSpentManaToCastSpellsThisTurnAtLeast { player, .. }
        | PlayerRingTemptedThisGameOrMore { player, .. }
        | PlayerCommittedCrimeThisTurn { player }
        | PlayerRolledResultThisTurn { player, .. }
        | PlayerCompletedDungeon { player, .. }
        | PlayerCardsInHandOrMore { player, .. }
        | PlayerCardsInHandOrFewer { player, .. }
        | PlayerCardsInHandAtTurnStartOrMore { player, .. }
        | PlayerCardsInHandAtTurnStartOrFewer { player, .. }
        | PlayerHasMoreCardsInHandThanYou { player }
        | PlayerHasMoreCardsInHandThanEachOtherPlayer { player }
        | PlayerHasPoisonCountersOrMore { player, .. }
        | PlayerCastSpellsThisTurnOrMore { player, .. }
        | PlayerTappedLandForManaThisTurn { player }
        | PlayerGainedLifeThisTurnOrMore { player, .. }
        | PlayerPaidOrLostEnergyThisTurnOrMore { player, .. }
        | PlayerHadLandEnterBattlefieldThisTurn { player }
        | PlayerDescendedThisTurn { player }
        | PlayerHasCardTypesInGraveyardOrMore { player, .. }
        | PlayerWasDealtCombatDamageByCreatureSubtypeThisTurn { player, .. }
        | TaggedObjectIsTopOfLibrary { player, .. }
        | PlayerTaggedObjectEnteredBattlefieldThisTurn { player, .. }
        | PlayerOwnsCardNamedInZones { player, .. } => player.mentions_iterated_player(),
        ValueComparison { left, right, .. } => {
            value_mentions_iterated_player(left) || value_mentions_iterated_player(right)
        }
        CountComparison { count, .. } => anthem_count_mentions_iterated_player(count),
        CountParity { count, .. } => anthem_count_mentions_iterated_player(count),
        Not(inner) => condition_mentions_iterated_player(inner),
        And(left, right) | Or(left, right) => {
            condition_mentions_iterated_player(left) || condition_mentions_iterated_player(right)
        }
        _ => false,
    }
}

fn restriction_mentions_iterated_player(restriction: &Restriction) -> bool {
    use Restriction::*;
    match restriction {
        CastOrActivatePayments { player, sacrifice, .. } => player.mentions_iterated_player()
            || sacrifice.as_ref().is_some_and(object_filter_mentions_iterated_player),
        MoveBetweenZones { .. } => false,
        AdditionalLandPlays(player, _)
        | NoMaximumHandSize(player)
        | ReduceMaximumHandSize(player, _)
        | DrawFromBottom(player)
        | ActivateAbilities(player)
        | GainLife(player)
        | SearchLibraries(player)
        | SearchOwnLibraryFromOwnEffects(player)
        | CastSpellsOnlyAsSorcery(player)
        | ActivateNonManaAbilities(player)
        | ActivateNonManaNonLoyaltyAbilities(player)
        | DamageAsThoughInfect(player)
        | DrawCards(player)
        | DrawExtraCards(player)
        | PoisonCounters(player)
        | GetCounters(player)
        | RadiationGainsLife(player)
        | LoseLife(player)
        | DamageCauseLifeLoss(player)
        | DamageReduceLifeBelowOne(player)
        | DamageReduceLifeBelow { player, .. }
        | ChangeLifeTotal(player)
        | LoseGame(player)
        | LoseGameForZeroLife(player)
        | WinGame(player)
        | BecomeMonarch(player)
        | VentureMoreThanOnceEachTurn(player)
        | BlockWithMoreThan { player, .. }
        | LoseUnspentMana(player, _)
        | BeTargetedPlayer(player) => player.mentions_iterated_player(),
        // "Other players can't play lands or cast spells from their
        // graveyards this turn" (Shaman's Trance): with no enclosing loop,
        // the land-play and cast checks bind an unbound iterated player to
        // the restricted player itself (`iterated_player.or(Some(player))`),
        // so only the restricted-player filter needs an outer binder.
        PlayLandsMatching(player, _) | CastSpellsMatching(player, _) => {
            player.mentions_iterated_player()
        }
        CastMoreThanOneSpellEachTurn(player, filter)
        | CastMoreThanNSpellsEachTurn {
            player,
            spells: filter,
            ..
        } => {
            player.mentions_iterated_player() || object_filter_mentions_iterated_player(filter)
        }
        DiscardByCause { player, cause } => {
            player.mentions_iterated_player()
                || cause
                    .source_filter
                    .as_ref()
                    .is_some_and(object_filter_mentions_iterated_player)
        }
        BeSacrificedByCause { filter, cause } | BeExiledByCause { filter, cause } => {
            object_filter_mentions_iterated_player(filter)
                || cause
                    .source_filter
                    .as_ref()
                    .is_some_and(object_filter_mentions_iterated_player)
        }
        ActivateLoyaltyAbilitiesOf(filter)
        | ActivateKeywordAbilitiesOf { filter, .. }
        | ActivateAbilitiesOf(filter)
        | ActivateTapAbilitiesOf(filter)
        | ActivateNonManaAbilitiesOf(filter)
        | MustAttack(filter)
        | MustBlock(filter)
        | Attack(filter)
        | AttackAlone(filter)
        | AttackOnlyAlone(filter)
        | AttackOnlyNearestOpponentInChosenDirection { attackers: filter }
        | Block(filter)
        | MustBeBlocked(filter)
        | BlockAlone(filter)
        | Untap(filter)
        | BeBlocked(filter)
        | BeDestroyed(filter)
        | BeRegenerated(filter)
        | BeSacrificed(filter)
        | BecomeSuspected(filter)
        | MaximumBlockers { filter, .. }
        | HaveCountersPlaced(filter)
        | HaveCounterTypePlaced(filter, _)
        | HaveCounterTypeRemoved(filter, _)
        | DamageSourcesAreColorless(filter)
        | BeTargeted(filter)
        | BeCountered(filter)
        | TurnFaceUp(filter)
        | Transform(filter)
        | PhaseOut(filter)
        | PhaseIn(filter)
        | AttackOrBlock(filter)
        | AttackOrBlockAlone(filter)
        | EnterBattlefield(filter)
        | BecomeUntapped(filter)
        | AttackBlockOrCrew(filter)
        | MustBeBlockedByAtLeast {
            attacker: filter, ..
        } => object_filter_mentions_iterated_player(filter),
        ObjectRule { objects, rule } => {
            object_filter_mentions_iterated_player(objects)
                || matches!(
                    rule,
                    ironsmith_core::ObjectRule::FaceDownVisibleTo(player)
                        if player.mentions_iterated_player()
                )
        }
        AttackPlayerOrPlaneswalkersControlledBy { attackers, player }
        | AttackPlayerOrPermanentsControlledBy { attackers, player }
        | AttackPlayer { attackers, player }
        | MustAttackPlayer { attackers, player }
        | GainControl(attackers, player) => {
            object_filter_mentions_iterated_player(attackers) || player.mentions_iterated_player()
        }
        BlockSpecificAttacker { blockers, attacker }
        | MustBlockSpecificAttacker { blockers, attacker }
        | MustBeBlockedBy { blockers, attacker }
        | BeCounteredFrom(blockers, attacker)
        | BeTargetedFrom(blockers, attacker)
        | BeTargetedByRequirementsLimitedTo(blockers, attacker)
        | BeAttachedBy(blockers, attacker)
        | BeAttachedByNew(blockers, attacker)
        | AttackPermanents {
            attackers: blockers,
            permanents: attacker,
        }
        | MustAttackPermanents {
            attackers: blockers,
            permanents: attacker,
        } => {
            object_filter_mentions_iterated_player(blockers)
                || object_filter_mentions_iterated_player(attacker)
        }
        BeTargetedPlayerFrom(player, source) | PlayerHexproofFrom(player, source) => {
            player.mentions_iterated_player() || object_filter_mentions_iterated_player(source)
        }
        PreventDamageFrom { sources, .. } => object_filter_mentions_iterated_player(sources),
        PreventDamageTo { recipients, .. } => object_filter_mentions_iterated_player(recipients),
        PreventDamageFromTo {
            sources,
            recipients,
            ..
        } => {
            object_filter_mentions_iterated_player(sources)
                || object_filter_mentions_iterated_player(recipients)
        }
        AttackTax(rule) => object_filter_mentions_iterated_player(&rule.attackers),
        SetSchemesInMotion | PreventDamage | PreventCombatDamage | AllDamageAsThoughWither
        | AttackYouUnlessControllerPaysPerAttacker(..) => false,
    }
}

pub fn effect_mentions_iterated_player(effect: &Effect) -> bool {
    let target_iterated_player_is_bound_by_delegated_chooser =
        if let Some(target) = effect.downcast_ref::<crate::effects::TargetOnlyEffect>() {
            target.chooser.is_some()
        } else {
            let mut found = false;
            effect.visit_child_effects(&mut |child| {
                if let Some(target) = child.downcast_ref::<crate::effects::TargetOnlyEffect>() {
                    found |= target.chooser.is_some();
                }
            });
            found
        };
    if !target_iterated_player_is_bound_by_delegated_chooser
        && effect
            .target_spec()
            .is_some_and(choose_spec_mentions_iterated_player)
    {
        return true;
    }
    if let Some(cant) = effect.downcast_ref::<crate::effects::CantEffect>()
        && restriction_mentions_iterated_player(&cant.restriction)
    {
        return true;
    }
    if let Some(conditional) = effect.downcast_ref::<crate::effects::ConditionalEffect>()
        && condition_mentions_iterated_player(&conditional.condition)
    {
        return true;
    }
    if let Some(choose) = effect.downcast_ref::<crate::effects::ChooseObjectsEffect>()
        && (choose.chooser.mentions_iterated_player()
            || object_filter_mentions_iterated_player(&choose.filter)
            || choose
                .count_value
                .as_ref()
                .is_some_and(value_mentions_iterated_player))
    {
        return true;
    }
    if let Some(draw) = effect.downcast_ref::<crate::effects::DrawCardsEffect>()
        && (draw.player.mentions_iterated_player() || value_mentions_iterated_player(&draw.count))
    {
        return true;
    }
    if let Some(exile_top) = effect.downcast_ref::<crate::effects::ExileTopOfLibraryEffect>()
        && (exile_top.player.mentions_iterated_player()
            || value_mentions_iterated_player(&exile_top.count))
    {
        return true;
    }
    if let Some(damage) = effect.downcast_ref::<crate::effects::DealDamageEffect>()
        && value_mentions_iterated_player(&damage.amount)
    {
        return true;
    }
    if let Some(create) = effect.downcast_ref::<crate::effects::CreateTokenEffect>()
        && (create.controller.mentions_iterated_player()
            || create.next_end_step_player.mentions_iterated_player()
            || create
                .controller_target
                .as_ref()
                .is_some_and(choose_spec_mentions_iterated_player)
            || value_mentions_iterated_player(&create.count))
    {
        return true;
    }
    if let Some(copy) = effect.downcast_ref::<crate::effects::CreateTokenCopyEffect>()
        && (copy.controller.mentions_iterated_player()
            || copy.next_end_step_player.mentions_iterated_player()
            || value_mentions_iterated_player(&copy.count))
    {
        return true;
    }
    if let Some(search) = effect.downcast_ref::<crate::effects::SearchLibraryEffect>()
        && (search.chooser.mentions_iterated_player()
            || search.player.mentions_iterated_player()
            || object_filter_mentions_iterated_player(&search.filter)
            || search
                .library_position_from_top
                .as_ref()
                .is_some_and(value_mentions_iterated_player))
    {
        return true;
    }
    if let Some(may) = effect.downcast_ref::<crate::effects::MayEffect<Effect>>()
        && may
            .decider
            .as_ref()
            .is_some_and(PlayerFilter::mentions_iterated_player)
    {
        return true;
    }
    if let Some(unless_pays) = effect.downcast_ref::<crate::effects::UnlessPaysEffect<Effect>>()
        && unless_pays.player.mentions_iterated_player()
    {
        return true;
    }
    if let Some(unless_action) = effect.downcast_ref::<crate::effects::UnlessActionEffect<Effect>>()
        && unless_action.player.mentions_iterated_player()
    {
        return true;
    }
    if let Some(for_players) = effect.downcast_ref::<crate::effects::ForPlayersEffect<Effect>>()
        && for_players.filter.mentions_iterated_player()
    {
        return true;
    }
    if let Some(for_each) = effect.downcast_ref::<crate::effects::ForEachObject>()
        && object_filter_mentions_iterated_player(&for_each.filter)
    {
        return true;
    }
    if let Some(delayed) = effect.downcast_ref::<crate::effects::ScheduleDelayedTriggerEffect>()
        && (delayed.controller.mentions_iterated_player()
            || delayed
                .target_filter
                .as_ref()
                .is_some_and(object_filter_mentions_iterated_player))
    {
        return true;
    }
    if let Some(delayed) =
        effect.downcast_ref::<crate::effects::ScheduleEffectsWhenTaggedLeavesEffect>()
        && delayed.controller.mentions_iterated_player()
    {
        return true;
    }
    let mut found = false;
    effect.visit_child_effects(&mut |child| {
        found |= effect_mentions_iterated_player(child);
    });
    found
}

pub fn effect_contains_pending_effect_metric(effect: &Effect) -> bool {
    if effect
        .target_spec()
        .is_some_and(choose_spec_contains_pending_effect_metric)
    {
        return true;
    }
    if effect.as_choose_mode().is_some_and(|modal| {
        value_contains_pending_effect_metric(&modal.min)
            || value_contains_pending_effect_metric(&modal.max)
            || value_contains_pending_effect_metric(&modal.choose_count)
            || value_contains_pending_effect_metric(&modal.min_choose_count)
    }) {
        return true;
    }
    macro_rules! value_field {
        ($type:ty, $field:ident) => {
            if let Some(value_effect) = effect.downcast_ref::<$type>()
                && value_contains_pending_effect_metric(&value_effect.$field)
            {
                return true;
            }
        };
    }
    value_field!(crate::effects::DealDamageEffect, amount);
    value_field!(crate::effects::DrawCardsEffect, count);
    value_field!(crate::effects::PutCountersEffect, amount);
    value_field!(crate::effects::RemoveCountersEffect, count);
    value_field!(crate::effects::RepeatEffectsEffect, count);
    value_field!(crate::effects::CreateTokenEffect, count);
    value_field!(crate::effects::CreateTokenCopyEffect, count);
    value_field!(crate::effects::DiscardEffect, count);
    value_field!(crate::effects::MillEffect, count);
    value_field!(crate::effects::ScryEffect, count);
    value_field!(crate::effects::SurveilEffect, count);
    value_field!(crate::effects::FatesealEffect, count);
    value_field!(crate::effects::ExileTopOfLibraryEffect, count);
    value_field!(crate::effects::InvestigateEffect, count);
    value_field!(crate::effects::GainLifeEffect, amount);
    value_field!(crate::effects::LoseLifeEffect, amount);
    value_field!(crate::effects::SetLifeTotalEffect, amount);
    value_field!(crate::effects::PoisonCountersEffect, count);
    value_field!(crate::effects::AdditionalLandPlaysEffect, count);
    value_field!(crate::effects::PreventDamageEffect, amount);
    value_field!(crate::effects::AddManaOfLandProducedTypesEffect, amount);
    value_field!(crate::effects::ConniveEffect, count);
    value_field!(crate::effects::RemoveUpToCountersEffect, max_count);
    if let Some(create) = effect.downcast_ref::<crate::effects::IncubateEffect>()
        && (value_contains_pending_effect_metric(&create.amount)
            || value_contains_pending_effect_metric(&create.count))
    {
        return true;
    }
    if let Some(choose) = effect.downcast_ref::<crate::effects::ChooseObjectsEffect>()
        && choose
            .count_value
            .as_ref()
            .is_some_and(value_contains_pending_effect_metric)
    {
        return true;
    }
    if let Some(search) = effect.downcast_ref::<crate::effects::SearchLibraryEffect>()
        && search
            .library_position_from_top
            .as_ref()
            .is_some_and(value_contains_pending_effect_metric)
    {
        return true;
    }
    let mut found = false;
    effect.visit_child_effects(&mut |child| {
        found |= effect_contains_pending_effect_metric(child);
    });
    found
}

pub fn effects_contain_pending_effect_metric(effects: &[Effect]) -> bool {
    effects.iter().any(effect_contains_pending_effect_metric)
}
