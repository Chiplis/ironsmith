//! What a mana activation can change that a derivation could read.
//!
//! Activating a mana ability writes three things: which permanents are
//! tapped, the players' mana, and this turn's activation records (what was
//! activated or tapped for mana, how often, by whom). The functions here say
//! whether a value, count, condition or filter reads any of them.
//!
//! The answer decides whether payment planning can treat sources as
//! independent. "It might" is always safe, but it is not free: one creature
//! with "+X/+0, where X is the greatest mana value among artifacts you
//! control" then switches off every bound on the payer's mana, and proving
//! that a cost cannot be paid takes four times as long for each two lands.
//! So every variant, and every field of `ObjectFilter`, is named and there is
//! no catch-all: a new one does not compile until someone has decided what it
//! reads. Two things the compiler does not see: a new field in an existing
//! variant (many are matched with `..`), and a wrong "no".
//!
//! What an activation does beside that (a sacrifice, a life payment, a
//! counter removed) is not asked here. Callers that count such activations
//! check them on their own (`stateful` in `mana_payment::tally_bound`).
use super::GameState;
use crate::ConditionExpr;
use crate::effect::Value;
use crate::target::{ChooseSpec, ObjectFilter, PlayerFilter};
use ironsmith_core::AnthemCountExpression;

impl GameState {
    /// Whether an object filter's matches can change with a mana activation.
    ///
    /// The filter is taken apart field by field, without `..`: a new field does
    /// not compile here until someone has put it into one of the groups.
    pub(crate) fn object_filter_is_tap_sensitive(filter: &ObjectFilter) -> bool {
        let ironsmith_core::ObjectFilterFields {
            // Tapped state and activation records, directly or through a rule
            // (enlisting and attacking ask for an untapped creature).
            tapped, untapped, enlist_eligible, could_have_attacked_this_turn,
            ability_activated_this_turn, tapped_to_pay_for_source_abilities_this_turn,
            // Decided by conditions, records or abilities of their own. Rare,
            // so any use of them counts.
            could_be_targeted_by, related_exile_anchor, related_exile_members, library_boundary,
            target_set_aggregate_constraint, would_act_on, named_tap_payment,
            named_action_recipient_this_turn, shares_name_with_named_action_objects,
            could_produce_mana, excluded_rules,
            // Other objects, players, references and numbers.
            controller, cast_by, cast_origin_zone_owner, owner, targets_player,
            targets_only_player, attacked_player_this_turn,
            attacking_player_or_planeswalker_controlled_by, protected_by, attached_to_player,
            entered_battlefield_controller, discarded_or_cycled_this_turn_by,
            dealt_damage_to_player_this_turn, last_drawn_this_turn,
            mana_from_source_spent_to_cast, targets_object, targets_only_object,
            not_targeted_by_ability_from, attached_to_object, with_attached_object,
            without_attached_object, could_enchant_object, controller_controls,
            blocked_or_was_blocked_by_this_turn, card_type_count, creature_type_count,
            color_count, power, toughness, total_power_toughness, mana_value, group_member_of,
            same_group_as, name_noted_for, counters_put_on_this_turn,
            no_shared_creature_types_with, characteristic_relations, any_of,
            // What the object is, where it is and what happened to it outside
            // mana abilities. Characteristics change only through another
            // continuous effect, which is asked about on its own.
            zone: _, match_current_state: _, use_face_up_characteristics: _, renowned: _,
            custom_statuses: _, text_added_from_source: _, text_added_from_stable: _,
            excluded_custom_statuses: _, excluded_cast_origin_zone: _, excluded_cast_zone_owner: _,
            cast_this_turn: _, first_spell_cast_each_turn: _,
            shares_color_with_last_spell_cast_this_turn: _, spell_cast_ordinal_each_turn: _,
            spell_cast_minimum_each_turn: _, single_graveyard: _, targets_any_of: _, stack_kind: _,
            target_count: _, target_set_same_controller: _, target_set_different_controllers: _,
            target_controller_fixed_on_announcement: _, target_set_shared_creature_type: _,
            target_set_equal_metric: _, targets_only_any_of: _, card_types: _, all_card_types: _,
            excluded_card_types: _, subtypes: _, all_subtypes: _, type_or_subtype_union: _,
            union_surface: _, excluded_subtypes: _, supertypes: _, excluded_supertypes: _,
            colors: _, required_colors: _, chosen_color: _, colors_chosen_while_drafting_named: _,
            name_noted_while_drafting_named: _, creature_types_noted_while_drafting_named: _,
            exiled_with_cards_named: _, chosen_land_type: _, has_basic_land_type: _,
            has_nonbasic_land_type: _, chosen_creature_type: _, chosen_card_type: _,
            excluded_chosen_creature_type: _, excluded_any_chosen_creature_type: _,
            excluded_colors: _, colorless: _, multicolored: _, double_faced: _, monocolored: _,
            all_colors: _, exactly_two_colors: _, has_adventure: _, historic: _, nonhistoric: _, modified: _,
            suspected: _, transformed: _, goaded: _, prepared: _, ring_bearer: _,
            linked_from_source: _, sector: _, sticker: _, token: _, nontoken: _, face_down: _,
            foretold: _, warped: _, other: _, attacking: _, attacking_alone: _, blocking_alone: _,
            attacked_this_turn: _, blocked_this_turn: _, was_blocked_this_turn: _,
            didnt_attack_this_turn: _, attacked_during_controllers_last_turn: _,
            attacking_player_only: _, nonattacking: _, blocking: _, nonblocking: _, blocked: _,
            blocked_by: _, blocked_by_source: _, blocked_source_this_turn: _,
            crewed_by_source_this_turn: _, not_phased_out_with_source: _, unblocked: _,
            is_target_object: _, in_combat_with_source: _, attacking_same_defender_as_source: _,
            could_be_enchanted_by_source: _, in_combat_with: _,
            entered_since_your_last_turn_ended: _, controlled_continuously_since_turn_began: _,
            didnt_enter_battlefield_this_turn: _, entered_battlefield_this_turn: _,
            turned_face_up_this_turn: _, put_onto_battlefield_with_source: _,
            put_onto_battlefield_with_source_surface: _, assimilated_with_source: _,
            assimilated_with_source_surface: _, created_with_source: _,
            created_with_source_surface: _, entered_graveyard_this_turn: _,
            entered_graveyard_from_battlefield_this_turn: _,
            entered_graveyard_from_library_this_turn: _,
            entered_graveyard_not_from_battlefield_this_turn: _,
            not_put_into_graveyard_this_combat: _, milled_into_graveyard_this_turn: _,
            surveilled_this_turn: _, fought_this_turn: _, attacking_battle: _,
            attacking_planeswalker: _, counter_source_history: _, was_dealt_damage_this_turn: _,
            dealt_damage_this_turn: _, dealt_damage_by_source_this_turn: _,
            was_dealt_damage_by_source_this_game: _,
            dealt_damage_to_player_this_turn_combat_only: _, drawn_this_turn: _, power_parity: _,
            power_reference: _, power_relative_to_source: _, power_greater_than_base_power: _,
            power_comparison_to_base: _, power_toughness_relation: _, toughness_reference: _,
            mana_value_parity: _, mana_value_eq_counters_on_source: _, exact_mana_cost: _,
            mana_cost_payable_with: _, has_mana_cost: _, has_phyrexian_mana_symbol: _,
            has_tap_activated_ability: _, has_non_mana_activated_ability: _, no_abilities: _,
            no_x_in_cost: _, has_x_in_cost: _, with_counter: _, without_counter: _,
            total_counters_parity: _, name: _, name_surface: _, excluded_name: _,
            excluded_name_surface: _, name_originally_printed_in_set: _, nameless: _,
            distinct_names: _, distinct_mana_values: _, distinct_powers: _,
            distinct_creature_types: _, shares_land_type: _, one_per_card_type: _,
            alternative_cast: _, static_abilities: _, excluded_static_abilities: _,
            has_cumulative_upkeep: _, ability_markers: _, excluded_ability_markers: _,
            shares_creature_type_with_source: _, is_commander: _, noncommander: _,
            tagged_constraints: _, specific: _, excluded_specific: _, source: _, source_surface: _,
            shares_name: _, shares_color: _, has_activated_ability: _, min_activated_abilities: _,
            shares_card_type: _, mana_symbol_count: _, colored_mana_symbol_count: _,
            physical_card: _, not_cast: _, match_captured_public_destination: _,
            castable_face_match: _, noted_name_pair: _, claim_origin: _, spell_copy: _,
            cast_paid_label: _,
        } = &**filter;
        let players = [
            controller, cast_by, cast_origin_zone_owner, owner, targets_player,
            targets_only_player, attacked_player_this_turn,
            attacking_player_or_planeswalker_controlled_by, protected_by, attached_to_player,
            entered_battlefield_controller, discarded_or_cycled_this_turn_by,
            dealt_damage_to_player_this_turn, last_drawn_this_turn,
        ];
        let filters = [
            mana_from_source_spent_to_cast, targets_object, targets_only_object,
            not_targeted_by_ability_from, attached_to_object, with_attached_object,
            without_attached_object, could_enchant_object, controller_controls,
            blocked_or_was_blocked_by_this_turn,
        ];
        let numbers = [
            card_type_count, creature_type_count, color_count, power, toughness,
            total_power_toughness, mana_value,
        ];
        *tapped
            || *untapped
            || *enlist_eligible
            || *could_have_attacked_this_turn
            || *ability_activated_this_turn
            || *tapped_to_pay_for_source_abilities_this_turn
            || could_be_targeted_by.is_some()
            || related_exile_anchor.is_some()
            || related_exile_members.is_some()
            || library_boundary.is_some()
            || target_set_aggregate_constraint.is_some()
            || would_act_on.is_some()
            || named_tap_payment.is_some()
            || named_action_recipient_this_turn.is_some()
            || shares_name_with_named_action_objects.is_some()
            || !could_produce_mana.is_empty()
            || !excluded_rules.is_empty()
            || players.into_iter().flatten().any(Self::player_filter_is_mana_sensitive)
            || filters.into_iter().flatten().any(|nested| Self::object_filter_is_tap_sensitive(nested))
            || numbers.into_iter().flatten().any(Self::comparison_is_mana_sensitive)
            || [group_member_of, same_group_as, name_noted_for]
                .into_iter()
                .flatten()
                .any(|spec| Self::choose_spec_is_mana_sensitive(spec))
            || counters_put_on_this_turn
                .as_ref()
                .is_some_and(|put| Self::player_filter_is_mana_sensitive(&put.source_controller))
            || no_shared_creature_types_with.iter().chain(any_of).any(Self::object_filter_is_tap_sensitive)
            || characteristic_relations
                .iter()
                .any(|relation| Self::object_filter_is_tap_sensitive(&relation.comparison))
    }

    fn comparison_is_mana_sensitive(comparison: &crate::filter::Comparison) -> bool {
        use crate::filter::Comparison;
        match comparison {
            Comparison::Equal(_)
            | Comparison::OneOf(_)
            | Comparison::NotEqual(_)
            | Comparison::LessThan(_)
            | Comparison::LessThanOrEqual(_)
            | Comparison::GreaterThan(_)
            | Comparison::GreaterThanOrEqual(_) => false,
            Comparison::EqualExpr(value)
            | Comparison::NotEqualExpr(value)
            | Comparison::LessThanExpr(value)
            | Comparison::LessThanOrEqualExpr(value)
            | Comparison::GreaterThanExpr(value)
            | Comparison::GreaterThanOrEqualExpr(value) => Self::value_is_tap_sensitive(value),
        }
    }

    /// Whether which players a filter names can change with a mana activation.
    pub(super) fn player_filter_is_mana_sensitive(player: &PlayerFilter) -> bool {
        match player {
            PlayerFilter::Any
            | PlayerFilter::You
            | PlayerFilter::NotYou
            | PlayerFilter::Opponent
            | PlayerFilter::Teammate
            | PlayerFilter::PlayerToYourLeft
            | PlayerFilter::PlayerToYourRight
            | PlayerFilter::OpponentToYourLeft
            | PlayerFilter::Active
            | PlayerFilter::Defending
            | PlayerFilter::Attacking
            | PlayerFilter::DamagedPlayer
            | PlayerFilter::EffectController
            | PlayerFilter::Specific(_)
            | PlayerFilter::MostLifeTied
            | PlayerFilter::LowestLifeTied
            | PlayerFilter::MostCardsInHand
            | PlayerFilter::CastCardTypeThisTurn(_)
            | PlayerFilter::AttackedBySourceThisTurn
            | PlayerFilter::ChosenPlayer
            | PlayerFilter::TaggedPlayer(_)
            | PlayerFilter::IteratedPlayer
            | PlayerFilter::TargetPlayerOrControllerOfTarget
            | PlayerFilter::TargetPlayerOrRelatedPlayerOfTarget(_)
            | PlayerFilter::ControllerOf(_)
            | PlayerFilter::OwnerOf(_)
            | PlayerFilter::AliasedOwnerOf(_)
            | PlayerFilter::AliasedControllerOf(_)
            | PlayerFilter::Monarch
            // Spells cast, attacks and damage: no activation is among them.
            | PlayerFilter::TurnHistory(_) => false,
            PlayerFilter::LostLifeThisTurn { base }
            | PlayerFilter::WasDealtDamageBySourceThisGame { base, .. }
            | PlayerFilter::CardsInHandAtLeastMoreThanYou { base, .. }
            | PlayerFilter::HasMoreLifeThanYou { base }
            | PlayerFilter::MostLifeTiedAmong { base }
            | PlayerFilter::MaxSpeed { base, .. }
            | PlayerFilter::OpponentOf(base)
            | PlayerFilter::PlayerToLeftOf(base)
            | PlayerFilter::Target(base)
            | PlayerFilter::AliasedTarget(base) => Self::player_filter_is_mana_sensitive(base),
            PlayerFilter::Excluding { base, excluded: other }
            | PlayerFilter::QuantityGreaterThanPlayer { base, other, .. } => {
                Self::player_filter_is_mana_sensitive(base)
                    || Self::player_filter_is_mana_sensitive(other)
            }
            PlayerFilter::WasDealtCombatDamageBySourcesThisGame { base: player, sources: filter }
            | PlayerFilter::WasDealtCombatDamageByDistinctSourcesThisTurn {
                base: player,
                sources: filter,
                ..
            }
            | PlayerFilter::OpponentWithMoreControlledObjectsThan { player, filter, .. }
            | PlayerFilter::WithMatchingAttachments { base: player, filter } => {
                Self::player_filter_is_mana_sensitive(player)
                    || Self::object_filter_is_tap_sensitive(filter)
            }
            PlayerFilter::ControlsMost { filter }
            | PlayerFilter::ControlsFewestTied { filter }
            | PlayerFilter::OwnsMatchingObject { filter }
            | PlayerFilter::ControlsMatchingObject { filter } => {
                Self::object_filter_is_tap_sensitive(filter)
            }
        }
    }

    /// Whether which objects or players a reference names can change.
    fn choose_spec_is_mana_sensitive(spec: &ChooseSpec) -> bool {
        match spec {
            ChooseSpec::SurfaceHinted { spec, .. }
            | ChooseSpec::Target(spec)
            | ChooseSpec::WithCount(spec, _) => Self::choose_spec_is_mana_sensitive(spec),
            ChooseSpec::WithCountValue(spec, _, value) => {
                Self::choose_spec_is_mana_sensitive(spec) || Self::value_is_tap_sensitive(value)
            }
            ChooseSpec::Player(player)
            | ChooseSpec::PlayerOrPlaneswalker(player)
            | ChooseSpec::EachPlayer(player) => Self::player_filter_is_mana_sensitive(player),
            ChooseSpec::Object(filter) | ChooseSpec::All(filter) => {
                Self::object_filter_is_tap_sensitive(filter)
            }
            ChooseSpec::ObjectOrPlayer(filter, player) => {
                Self::object_filter_is_tap_sensitive(filter)
                    || Self::player_filter_is_mana_sensitive(player)
            }
            ChooseSpec::SpecificObject(_)
            | ChooseSpec::SpecificPlayer(_)
            | ChooseSpec::AnyTarget
            | ChooseSpec::AnyOtherTarget
            | ChooseSpec::AttackedPlayerOrPlaneswalker
            | ChooseSpec::Source
            | ChooseSpec::SourceController
            | ChooseSpec::SourceOwner
            | ChooseSpec::Tagged(_)
            | ChooseSpec::Iterated => false,
        }
    }

    /// Whether a number can change with a mana activation.
    ///
    /// Power, toughness and other characteristics of an object count as fixed:
    /// they change only through another continuous effect, which is asked about
    /// on its own.
    pub(super) fn value_is_tap_sensitive(value: &Value) -> bool {
        match value {
            Value::UnspentMana(_)
            // Mana abilities resolve, are named actions and can make piles.
            | Value::ThisAbilityResolvedThisTurnCount
            | Value::ThisAbilityManaProductionCountThisTurn
            | Value::NamedActionCount { .. }
            | Value::PlayerNamedActionCount { .. }
            | Value::SpellsOrAbilitiesThatMadePilesOrGuessesThisTurn => true,

            Value::Fixed(_)
            // Announced, paid or chosen before the payment or outside it.
            | Value::X
            | Value::XTimes(_)
            | Value::AnnouncedTargetTotal(_)
            | Value::ManaSpentToCastThisSpell
            | Value::ManaSymbolSpentToCastThisSpell { .. }
            | Value::ManaSpentToCastTriggeringObject
            | Value::ColorsOfManaSpentToCastTriggeringObject
            | Value::ColorsOfManaSpentToCastThisSpell
            | Value::CasterManaSpentToCastTriggeringObject
            | Value::ManaSpentOnX(_)
            | Value::WasKicked
            | Value::WasBoughtBack
            | Value::WasEntwined
            | Value::WasPaid(_)
            | Value::WasPaidLabel(_)
            | Value::TimesPaid(_)
            | Value::TimesPaidLabel(_)
            | Value::KickCount
            | Value::MagicGamesLostToOpponentsSinceLastWin
            | Value::DraftNotedHighestNumber { .. }
            | Value::DraftRemovedCardCount { .. }
            | Value::DraftCorrectGuessCount { .. }
            | Value::LastNotedLifeTotal
            | Value::VoteCount(_)
            | Value::SourceChosenNumber { .. }
            | Value::PlayersChosenNumberExtreme { .. }
            | Value::IteratedPlayerChosenNumber
            // Results of the instruction, event or comparison that is read.
            | Value::EffectValue(_)
            | Value::EffectValueOffset(..)
            | Value::EffectMetric { .. }
            | Value::EffectMetricOffset { .. }
            | Value::PendingEffectMetric { .. }
            | Value::PendingEffectMetricOffset { .. }
            | Value::PriorEffectMetric { .. }
            | Value::PendingPriorEffectMetric(_)
            | Value::PendingComparisonLeft
            | Value::PendingComparisonRight
            | Value::PendingComparisonDifference
            | Value::EventValue(_)
            | Value::EventValueOffset(..)
            | Value::TaggedCount
            // Read from the source itself.
            | Value::SourcePower
            | Value::SourceToughness
            | Value::NameStickerCharacterCountOnSource { .. }
            | Value::NameStickersOnSourceStartingWithChosenLetter { .. }
            | Value::StickersOnSource { .. }
            | Value::CountersOnSource(_)
            | Value::CountersOnFilterCandidate(_)
            | Value::SourceRegeneratedThisTurnCount
            | Value::SourceMutationCount
            | Value::SourceDevouredCreatureCount
            | Value::GreatestEqualStoredDieResultsOnSource
            | Value::GreatestManaValueExiledThisTurnSinceSourceEntered
            // This turn's deaths, attacks and damage.
            | Value::CreaturesDiedThisTurn
            | Value::PlayersBeingAttacked
            | Value::DamageHistory(_)
            | Value::DamageDealtThisTurnByTaggedSpellCast(_) => false,

            Value::TurnHistoryCount(count) => Self::turn_history_count_is_mana_sensitive(count),

            Value::SurfaceHinted { value, .. }
            | Value::Scaled(value, _)
            | Value::DividedRoundedDown(value, _)
            | Value::HalfRoundedDown(value)
            | Value::PowerOfTwo(value) => Self::value_is_tap_sensitive(value),
            Value::Add(left, right) | Value::Min(left, right) => {
                Self::value_is_tap_sensitive(left) || Self::value_is_tap_sensitive(right)
            }

            // Totals over the objects that match now.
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
            | Value::PlaneswalkerTypesAmong(filter)
            | Value::CardTypesAmong(filter)
            | Value::PermanentTypesAmong(filter)
            | Value::SubtypesAmong { filter, .. }
            | Value::StaticAbilitiesAmong { filter, .. }
            | Value::ColorsAmong(filter)
            | Value::ColorPairsAmong(filter)
            | Value::DistinctCounterTypesAmong(filter)
            | Value::DistinctNames(filter)
            | Value::DistinctManaValues(filter)
            | Value::DistinctManaCosts(filter)
            | Value::DistinctPowers(filter)
            | Value::UnlockedDoorsAmong(filter)
            | Value::StickerCharacteristicTotal { filter, .. }
            | Value::TaggedSnapshotCount { filter, .. }
            | Value::ManaFromSourceSpentToCastThisSpell { source_filter: filter, .. } => {
                Self::object_filter_is_tap_sensitive(filter)
            }

            // Life, cards, counters and this turn's spells of some players.
            Value::CreaturesDiedThisTurnControlledBy(player)
            | Value::CountPlayers(player)
            | Value::CountPlayersWithCardsInHandAtLeast(player, _)
            | Value::CountPlayersWithCardsInLibraryAtMost(player, _)
            | Value::CountPlayersWithCardsInGraveyardAtLeast(player, _)
            | Value::CountPlayersWithPoisonCountersAtLeast(player, _)
            | Value::CountPlayersBelowHalfStartingLifeTotal(player)
            | Value::PartySize(player)
            | Value::LifeTotal(player)
            | Value::LifeTotalAsTurnBegan(player)
            | Value::LifeTotalDifference(player)
            | Value::StartingLifeTotal(player)
            | Value::MaximumLifeTotal(player)
            | Value::MinimumLifeTotal(player)
            | Value::HalfLifeTotalRoundedUp(player)
            | Value::HalfLifeTotalRoundedDown(player)
            | Value::HalfStartingLifeTotalRoundedUp(player)
            | Value::HalfStartingLifeTotalRoundedDown(player)
            | Value::Speed(player)
            | Value::MaxSpeed(player)
            | Value::CardsInHand(player)
            | Value::CardsInLibrary(player)
            | Value::CardsInGraveyard(player)
            | Value::CardTypesInGraveyard(player)
            | Value::StartingDeckSize(player)
            | Value::MaxCardsInHand(player)
            | Value::Devotion { player, .. }
            | Value::DevotionToColors { player, .. }
            | Value::DevotionToChosenColor(player)
            | Value::LifeGainedThisTurn(player)
            | Value::LifeLostThisTurn(player)
            | Value::CardsDiscardedThisTurn(player)
            | Value::AttractionsVisitedThisTurn(player)
            | Value::DamageDealtToPlayersThisTurn(player)
            | Value::NoncombatDamageDealtToPlayersThisTurn(player)
            | Value::NoncombatDamageDealtBySourcesControlledThisTurn { player, .. }
            | Value::MaxCardsDrawnThisTurn(player)
            | Value::MaxDiceRolledThisTurn(player)
            | Value::LandsEnteredBattlefieldThisTurn(player)
            | Value::SpellsCastThisTurn(player)
            | Value::SpellsCastBeforeThisTurn(player)
            | Value::CommanderCastCount(player)
            | Value::CommandersCastFromCommandZoneBy(player)
            | Value::CommanderColorIdentityColors(player)
            | Value::PlayerCounters(player, _)
            | Value::PlayerVoteCount(player) => Self::player_filter_is_mana_sensitive(player),

            Value::PlayersWhoControl { players: player, filter }
            | Value::PlayersWhoControlMoreThanYou { players: player, filter }
            | Value::PlayersWhoControlAtLeastMoreThanYou { players: player, filter, .. }
            | Value::SpellsCastThisTurnMatching { player, filter, .. }
            | Value::CardTypesAmongSpellsCastThisTurn { player, filter }
            | Value::TotalManaValueOfSpellsCastThisTurnMatching { player, filter, .. }
            | Value::DistinctAmongSpellsCastThisTurn { player, filter, .. } => {
                Self::player_filter_is_mana_sensitive(player)
                    || Self::object_filter_is_tap_sensitive(filter)
            }

            Value::PowerOf(spec)
            | Value::ToughnessOf(spec)
            | Value::StationContributionOf(spec)
            | Value::ManaValueOf(spec)
            | Value::ManaSpentToCast(spec)
            | Value::ColorsOf(spec)
            | Value::ManaSymbolsInManaCostOf { spec, .. }
            | Value::CountersOn(spec, _)
            | Value::ObjectVoteCount(spec)
            | Value::KicksPaidOf(spec)
            | Value::ModeSelectionsOf(spec)
            | Value::BasePowerOf(spec)
            | Value::ChosenColorsOf(spec)
            | Value::NotedCreatureTypeCount(spec)
            | Value::TypeCountOf(spec)
            | Value::TotalToxicValueOf(spec)
            | Value::CommanderCastCountOf(spec)
            | Value::GenericManaInManaCostOf(spec)
            | Value::TimesPaidLabelOf { object: spec, .. } => {
                Self::choose_spec_is_mana_sensitive(spec)
            }
        }
    }

    fn turn_history_count_is_mana_sensitive(count: &ironsmith_core::TurnHistoryCount) -> bool {
        use ironsmith_core::TurnHistoryCount as Count;
        match count {
            // A keyword action can be part of an activation.
            Count::KeywordActionsPerformed { .. } => true,
            Count::DamageDealtToSource | Count::DamageDealtBySource => false,
            Count::Died { filter, .. }
            | Count::EnteredBattlefield(filter)
            | Count::MovedZones { filter, .. }
            | Count::MovedZonesEver { filter, .. }
            | Count::CountersPutOn { filter, .. }
            | Count::CountersRemovedFrom { filter, .. }
            | Count::DestroyedBy { filter, .. }
            | Count::DealtExcessDamage(filter)
            | Count::DiedTotalPower(filter) => Self::object_filter_is_tap_sensitive(filter),
            Count::Sacrificed { player, filter }
            | Count::SacrificedCardTypes { player, filter }
            | Count::SacrificedDistinct { player, filter, .. }
            | Count::CreaturesAttackedWith { player, filter, .. }
            | Count::CombatDamageSourcesToPlayers { player, filter, .. }
            | Count::PlayersDealtCombatDamageBy { players: player, sources: filter }
            | Count::SpellsCast { player, filter, .. }
            | Count::MaxEnteredBattlefieldByController { player, filter }
            | Count::CastSpellsCounteredBy { caster: player, filter, .. }
            | Count::TokensCreatedMatching { player, filter } => {
                Self::player_filter_is_mana_sensitive(player)
                    || Self::object_filter_is_tap_sensitive(filter)
            }
            Count::TokensCreated(player)
            | Count::TurnedFaceUp(player)
            | Count::PutIntoGraveyard { owner: player, .. }
            | Count::OpponentsAttacked(player)
            | Count::PlayersAttackedThisCombat(player)
            | Count::PlayersDiscarded(player)
            | Count::PlayersDealtDamage(player)
            | Count::DiscardedOrCycled(player)
            | Count::Cycled(player)
            | Count::CardsDrawn(player)
            | Count::PlayersLostLife(player)
            // Noted as the turn began.
            | Count::UntappedLandsAtTurnStart(player)
            | Count::Descended(player)
            | Count::ColorsAmongPermanentsAndSpellsCast(player)
            | Count::LibrarySearches { player, .. }
            | Count::LandsPlayed(player)
            | Count::PlayerCountersRemoved { player, .. } => {
                Self::player_filter_is_mana_sensitive(player)
            }
        }
    }

    /// Whether the count of an anthem ("for each ...") can change.
    pub(super) fn anthem_count_is_mana_sensitive(count: &AnthemCountExpression) -> bool {
        use AnthemCountExpression as Count;
        match count {
            Count::UnspentMana { .. } | Count::TotalUnspentMana(_) => true,
            Count::MatchingFilter(filter)
            | Count::GreatestManaValueAmong(filter)
            | Count::AttachedToSource(filter)
            | Count::AttachedToAffected(filter)
            | Count::CountersAmong(filter, _)
            | Count::DistinctCounterTypesAmong(filter)
            | Count::BasicLandTypesAmong(filter)
            | Count::CreatureTypesAmong(filter) => Self::object_filter_is_tap_sensitive(filter),
            Count::CommanderCastCount(player)
            | Count::PlayerSpeed(player)
            | Count::PlayerCounters(player, _) => Self::player_filter_is_mana_sensitive(player),
            Count::GraveyardsWithAtLeastCards { .. }
            | Count::ColorsOfAffected
            | Count::AffectedAttackedThisTurn
            | Count::CountersOnSource(_)
            | Count::CountersOnSourceWithSurface { .. }
            | Count::CountersOnSourceWithPronoun { .. }
            | Count::StickersOnSource { .. }
            | Count::CountersOnAffected(_)
            | Count::BlockingSource
            | Count::PlayersLostGame
            | Count::ManaSymbolsOfColorInAffectedCost(_)
            | Count::BushidoOfAffected
            | Count::CompletedDungeons
            | Count::DifferentlyNamedCompletedDungeons
            | Count::SourcePower => false,
        }
    }

    pub(super) fn anthem_value_is_mana_sensitive(value: &crate::static_abilities::AnthemValue) -> bool {
        use crate::static_abilities::AnthemValue;
        match value {
            AnthemValue::Fixed(_) => false,
            AnthemValue::Dynamic(value) => Self::value_is_tap_sensitive(value),
            AnthemValue::PerCount { count, .. } | AnthemValue::CappedPerCount { count, .. } => {
                Self::anthem_count_is_mana_sensitive(count)
            }
        }
    }

    /// Whether a condition's answer can change with a mana activation.
    pub(super) fn condition_is_mana_sensitive(condition: &ConditionExpr) -> bool {
        match condition {
            // Tapped state.
            ConditionExpr::TargetIsTapped
            | ConditionExpr::SourceIsTapped
            | ConditionExpr::SourceIsUntapped
            | ConditionExpr::EquippedCreatureTapped
            | ConditionExpr::EquippedCreatureUntapped
            | ConditionExpr::TriggeringObjectBecameTappedFirstTimeThisTurn
            | ConditionExpr::TriggeringObjectTappedForAttack
            // Activation records.
            | ConditionExpr::PlayerTappedLandForManaThisTurn { .. }
            | ConditionExpr::ThisAbilityResolvedThisTurnExactly(_)
            | ConditionExpr::ThisAbilityActivatedThisTurnAtLeast(_)
            | ConditionExpr::EachCurrentDesignatedAbilityActivatedByYou { .. }
            | ConditionExpr::FirstTimeThisTurn
            | ConditionExpr::MaxTimesEachTurn(_)
            | ConditionExpr::DoThisMaxTimesEachTurn(_)
            | ConditionExpr::MaxActivationsPerTurn(_)
            | ConditionExpr::MaxActivationsPerTurnCount(_)
            | ConditionExpr::MaxActivationsPerObject(_)
            | ConditionExpr::MaxTriggersPerObject(_)
            | ConditionExpr::ActivationTiming(_)
            | ConditionExpr::PlayerNamedActionHistory { .. }
            // The payment being made, or free text.
            | ConditionExpr::TriggeringAbilityManaSpentToActivateAtLeast(_)
            | ConditionExpr::ColorsOfManaSpentToActivateThisAbility { .. }
            | ConditionExpr::TriggeringNamedActionPaidMana { .. }
            | ConditionExpr::NamedPaymentOutcome { .. }
            | ConditionExpr::Custom(_)
            // A named designation can be won by tapped permanents or by an
            // activated ability.
            | ConditionExpr::PlayerHasDesignation { .. } => true,

            ConditionExpr::And(left, right) | ConditionExpr::Or(left, right) => {
                Self::condition_is_mana_sensitive(left) || Self::condition_is_mana_sensitive(right)
            }
            ConditionExpr::Not(inner) | ConditionExpr::TriggerEventOnly(inner) => {
                Self::condition_is_mana_sensitive(inner)
            }
            ConditionExpr::ValueComparison { left, right, .. } => {
                Self::value_is_tap_sensitive(left) || Self::value_is_tap_sensitive(right)
            }
            ConditionExpr::ValueIsPrime(value) => Self::value_is_tap_sensitive(value),
            ConditionExpr::CountComparison { count, .. } | ConditionExpr::CountParity { count, .. } => {
                Self::anthem_count_is_mana_sensitive(count)
            }
            ConditionExpr::TurnHistory(history) => Self::turn_history_is_mana_sensitive(history),
            ConditionExpr::AttachmentCount { attachment, host, .. } => {
                Self::object_filter_is_tap_sensitive(attachment)
                    || match host {
                        ironsmith_core::AttachmentConditionHost::Source
                        | ironsmith_core::AttachmentConditionHost::SourceAttachedObject => false,
                        ironsmith_core::AttachmentConditionHost::Matching(filter) => {
                            Self::object_filter_is_tap_sensitive(filter)
                        }
                    }
            }

            // Counts over what is on the battlefield or in a zone now
            // (metalcraft, "if you control a Mountain"): a mana activation
            // moves nothing, so only the filter can change the count.
            ConditionExpr::YouControl(filter)
            | ConditionExpr::OpponentControls(filter)
            | ConditionExpr::YouHaveCardInHandMatching(filter)
            | ConditionExpr::TopCardOfYourLibraryMatches(filter)
            | ConditionExpr::CreatureDealtDamageBySourceDiedThisTurn { victim: filter, .. }
            | ConditionExpr::ObjectEnteredBattlefieldThisTurn(filter)
            | ConditionExpr::ObjectEnteredBattlefieldLastTurn(filter)
            | ConditionExpr::ObjectPutIntoGraveyardFromBattlefieldThisTurn(filter)
            | ConditionExpr::SourceCrewedByExactly { filter, .. }
            | ConditionExpr::SourceMatches(filter)
            | ConditionExpr::AttachedToSourceMatches(filter)
            | ConditionExpr::TaggedObjectMatches(_, filter)
            | ConditionExpr::TaggedObjectMatchedLastKnown(_, filter)
            | ConditionExpr::TargetMatches(filter)
            | ConditionExpr::SourceInGraveyardWithCardsAbove { filter, .. }
            | ConditionExpr::SourceSoulbondPartnerMatches(filter)
            | ConditionExpr::SourceChosenColorMostCommonAmong { filter, .. } => {
                Self::object_filter_is_tap_sensitive(filter)
            }
            ConditionExpr::PlayerControls { player, filter }
            | ConditionExpr::PlayerHasAtLeast { player, filter, .. }
            | ConditionExpr::PlayerControlsExactly { player, filter, .. }
            | ConditionExpr::PlayerHasAtLeastWithDifferentPowers { player, filter, .. }
            | ConditionExpr::PlayerControlsMost { player, filter }
            | ConditionExpr::PlayerControlsMoreThanEachOtherPlayer { player, filter }
            | ConditionExpr::PlayerControlsMoreThanYou { player, filter }
            | ConditionExpr::AnOpponentControlsMoreThanPlayer { player, filter }
            | ConditionExpr::AnOpponentHasFewerThanPlayer { player, filter }
            | ConditionExpr::PlayerRemovedDraftCardMatching { player, filter, .. }
            | ConditionExpr::PlayerTaggedObjectMatches { player, filter, .. } => {
                Self::player_filter_is_mana_sensitive(player)
                    || Self::object_filter_is_tap_sensitive(filter)
            }

            // Life, cards, counters, designations and records of spells,
            // damage, deaths and attacks.
            ConditionExpr::PlayerControlsBasicLandTypesAmongLandsOrMore { player, .. }
            | ConditionExpr::PlayerLifeAtMostHalfStartingLifeTotal { player }
            | ConditionExpr::PlayerLifeLessThanHalfStartingLifeTotal { player }
            | ConditionExpr::PlayerHasLessLifeThanYou { player }
            | ConditionExpr::PlayerHasMoreLifeThanYou { player }
            | ConditionExpr::PlayerHasNoOpponentWithMoreLifeThan { player }
            | ConditionExpr::PlayerHasMoreLifeThanEachOtherPlayer { player }
            | ConditionExpr::PlayerHasMoreLifeThanAnotherOpponent { player }
            | ConditionExpr::PlayerIsMonarch { player }
            | ConditionExpr::PlayerWasMonarchAtTurnStart { player }
            | ConditionExpr::PlayerHasInitiative { player }
            | ConditionExpr::PlayerHasCitysBlessing { player }
            | ConditionExpr::PlayerHasEnduringStory { player }
            | ConditionExpr::SourceIsRingBearer { player }
            | ConditionExpr::PlayerRingTemptedThisGameOrMore { player, .. }
            | ConditionExpr::PlayerCommittedCrimeThisTurn { player }
            | ConditionExpr::PlayerRolledResultThisTurn { player, .. }
            | ConditionExpr::PlayerCompletedDungeon { player, .. }
            | ConditionExpr::PlayerCardsInHandOrMore { player, .. }
            | ConditionExpr::PlayerCardsInHandOrFewer { player, .. }
            | ConditionExpr::PlayerCardsInHandAtTurnStartOrMore { player, .. }
            | ConditionExpr::PlayerCardsInHandAtTurnStartOrFewer { player, .. }
            | ConditionExpr::PlayerHasMoreCardsInHandThanYou { player }
            | ConditionExpr::PlayerHasMoreCardsInHandThanEachOtherPlayer { player }
            | ConditionExpr::PlayerHasPoisonCountersOrMore { player, .. }
            | ConditionExpr::PlayerHasCountersOrMore { player, .. }
            | ConditionExpr::PlayerCastSpellsThisTurnOrMore { player, .. }
            | ConditionExpr::PlayerSpentManaToCastSpellsThisTurnAtLeast { player, .. }
            | ConditionExpr::PlayerGainedLifeThisTurnOrMore { player, .. }
            | ConditionExpr::PlayerPaidOrLostEnergyThisTurnOrMore { player, .. }
            | ConditionExpr::PlayerHadLandEnterBattlefieldThisTurn { player }
            | ConditionExpr::PlayerDescendedThisTurn { player }
            | ConditionExpr::PlayerHasCardTypesInGraveyardOrMore { player, .. }
            | ConditionExpr::PlayerWasDealtCombatDamageByCreatureSubtypeThisTurn { player, .. }
            | ConditionExpr::TaggedObjectIsTopOfLibrary { player, .. }
            | ConditionExpr::PlayerTaggedObjectEnteredBattlefieldThisTurn { player, .. }
            | ConditionExpr::PlayerOwnsCardNamedInZones { player, .. }
            | ConditionExpr::TriggeringEventCausedBy { controller: player, .. }
            | ConditionExpr::PlayerIsYou { player } => Self::player_filter_is_mana_sensitive(player),

            ConditionExpr::LifeTotalOrLess(_)
            | ConditionExpr::LifeTotalOrGreater(_)
            | ConditionExpr::CardsInHandOrMore(_)
            | ConditionExpr::YourTurn
            | ConditionExpr::CurrentTurnIsExtra
            | ConditionExpr::YourFirstTurnsOfTheGameOrFewer(_)
            | ConditionExpr::CreatureDiedThisTurn
            | ConditionExpr::CreatureDiedThisTurnOrMore(_)
            | ConditionExpr::CreatureCardPutIntoYourGraveyardThisTurn
            | ConditionExpr::CastSpellThisTurn
            | ConditionExpr::AttackedThisTurn
            | ConditionExpr::AttackedWithNOrMoreCreaturesThisTurn(_)
            | ConditionExpr::AttackedWithTotalPowerAtLeastThisCombat(_)
            | ConditionExpr::OpponentLostLifeThisTurn
            | ConditionExpr::AnyPlayerLostLifeThisTurnOrMore { .. }
            | ConditionExpr::OpponentWasDealtDamageThisTurn
            | ConditionExpr::OpponentWasDealtDamageThisTurnOrMore(_)
            | ConditionExpr::AnyPlayerWasDealtCombatDamageThisTurnOrMore { .. }
            | ConditionExpr::PermanentLeftBattlefieldThisTurn
            | ConditionExpr::NonlandPermanentLeftBattlefieldThisTurn
            | ConditionExpr::PermanentLeftBattlefieldUnderYourControlThisTurn { .. }
            | ConditionExpr::SpellWasWarpedThisTurn
            | ConditionExpr::NoSpellsWereCastLastTurn
            | ConditionExpr::SpellsWereCastLastTurnOrMore(_)
            | ConditionExpr::YouHaveFullParty
            | ConditionExpr::ItIsNight
            | ConditionExpr::FirstCombatPhaseOfTurn
            | ConditionExpr::FirstEndStepOfTurn
            | ConditionExpr::ActivePlayersFirstTurn | ConditionExpr::FirstUpkeepStepOfTurn
            | ConditionExpr::FirstMainPhaseOfTurn
            | ConditionExpr::SecondMainPhaseOfTurn
            | ConditionExpr::SourceControllersMainPhase
            | ConditionExpr::SourceControllersCombatPhase
            | ConditionExpr::SourceControllersEndStep
            | ConditionExpr::SourceControllersUntapStep
            | ConditionExpr::OpponentsEndStep
            | ConditionExpr::InEndingPhase
            | ConditionExpr::InCombatPhase
            | ConditionExpr::ControlCreaturesTotalPowerAtLeast(_)
            | ConditionExpr::CardInYourGraveyard { .. }
            | ConditionExpr::PlayerGraveyardHasCardsAtLeast { .. }
            | ConditionExpr::OwnsCardExiledWithCounter(_)
            | ConditionExpr::YouControlCommander
            | ConditionExpr::YouChoseAnotherRingBearer
            | ConditionExpr::YouCycledCardNamedThisGameAtLeast { .. }
            | ConditionExpr::YouCastSpellNamedThisGameAtLeast { .. }
            | ConditionExpr::CombatParticipant(_)
            | ConditionExpr::SecretChoicesMatch
            | ConditionExpr::VoteOptionGetsMoreVotes(_)
            | ConditionExpr::VoteOptionGetsMoreVotesOrTied(_)
            | ConditionExpr::StableObjectIsTopOfLibrary { .. }
            // How the spell was cast. X and every choice are announced before
            // any cost is paid (CR 601.2b).
            | ConditionExpr::SourceWasCast
            | ConditionExpr::ThisSpellWasCastAtSorceryTiming
            | ConditionExpr::ThisSpellEscaped
            | ConditionExpr::ThisSpellWasForetold
            | ConditionExpr::ThisSpellWasCastFromZone(_)
            | ConditionExpr::ThisSpellWasCastFromNonHand
            | ConditionExpr::ThisSpellWasKicked
            | ConditionExpr::ThisSpellPaidLabel(_)
            | ConditionExpr::ThisSpellCastOrderThisGame(_)
            | ConditionExpr::XValueAtLeast(_)
            | ConditionExpr::ColoredManaSpentToCastThisSpellAtLeast(_)
            | ConditionExpr::ManaSpentToCastThisSpellAtLeast { .. }
            | ConditionExpr::SnowManaOfAnySpellColorSpentToCastThisSpell
            | ConditionExpr::SameColorManaSpentToCastThisSpellAtLeast(_)
            | ConditionExpr::ColorsOfManaSpentToCastThisSpellOrMore(_)
            // What is targeted, tagged or caused the trigger.
            | ConditionExpr::TargetIsAttacking
            | ConditionExpr::TargetIsBlocked
            | ConditionExpr::TargetWasKicked
            | ConditionExpr::TargetPaidLabel(_)
            | ConditionExpr::TargetSpellCastOrderThisTurn(_)
            | ConditionExpr::TargetSpellControllerIsPoisoned
            | ConditionExpr::TargetSpellManaSpentToCastAtLeast { .. }
            | ConditionExpr::TargetHasGreatestPowerAmongCreatures
            | ConditionExpr::TargetManaValueLteColorsSpentToCastThisSpell
            | ConditionExpr::TargetObjectsHaveDifferentColorSets
            | ConditionExpr::TargetIsSoulbondPaired
            | ConditionExpr::AllTargetsStillLegal
            | ConditionExpr::YouControlMoreCreaturesThanTargetSpellController
            | ConditionExpr::TaggedObjectWasCast(_)
            | ConditionExpr::TaggedObjectIsSoulbondPaired(_)
            | ConditionExpr::TriggeringSpellManaSpentToCastAtLeast { .. }
            | ConditionExpr::TriggeringSpellColoredManaSpentToCastAtLeast(_)
            | ConditionExpr::TriggeringSpellSnowManaOfAnySpellColorSpentToCast
            | ConditionExpr::TriggeringSpellWasKicked
            | ConditionExpr::TriggeringObjectWasEnchanted
            | ConditionExpr::TriggeringObjectHadCountersPutFirstTimeThisTurn
            | ConditionExpr::TriggeringObjectHadToAttackThisCombat
            | ConditionExpr::TriggeringObjectEnteredTransformed
            | ConditionExpr::TriggeringObjectHadCounters { .. }
            | ConditionExpr::TriggeringObjectWasSacrificed
            | ConditionExpr::TriggeringKeywordActionIs(_)
            | ConditionExpr::YouWonTriggeringClash
            | ConditionExpr::EvolveEnteringCreatureIsLarger
            | ConditionExpr::SoulbondPairingPossible
            // The source and what it is attached to.
            | ConditionExpr::SourceStartedTurnUntapped
            | ConditionExpr::SourceIsSaddled
            | ConditionExpr::SourceDevouredCreaturesOrMore(_)
            | ConditionExpr::SourceIsMonstrous
            | ConditionExpr::SourceHasDealtDamageSinceEntered
            | ConditionExpr::SourceHasDealtCombatDamageSinceEntered
            | ConditionExpr::SourceDealtCombatDamageToPlayerThisTurn
            | ConditionExpr::SourceIsHarnessed
            | ConditionExpr::SourceIsPrepared
            | ConditionExpr::SourceIsRenowned
            | ConditionExpr::SourceIsFaceDown
            | ConditionExpr::SourceHasNoCounter(_)
            | ConditionExpr::SourceHasCounterAtLeast { .. }
            | ConditionExpr::SourceHasCountersAtLeast(_)
            | ConditionExpr::SourcePowerAtLeast(..)
            | ConditionExpr::SourceClassLevelAtLeast(_)
            | ConditionExpr::SourceIsInZone(_)
            | ConditionExpr::SourceIsInExactZone(_)
            | ConditionExpr::SourceIsEquipped
            | ConditionExpr::SourceIsEnchanted
            | ConditionExpr::SourceChosenOption(_)
            | ConditionExpr::SourceCaseSolved
            | ConditionExpr::SourceFirstCrewedThisTurn
            | ConditionExpr::SourceAttackedThisTurn
            | ConditionExpr::SourceAttackedThisCombat
            | ConditionExpr::SourceAttackedBattleThisTurn
            | ConditionExpr::SourceAttackedOrBlockedThisTurn
            | ConditionExpr::SourceAttackedOrBlockedThisCombat
            | ConditionExpr::SourceBlockedOrBecameBlockedSinceLastUpkeep
            | ConditionExpr::SourceSuspected
            | ConditionExpr::SourceCameUnderYourControlThisTurn
            | ConditionExpr::SourceCameUnderYourControlSinceYourLastUpkeep
            | ConditionExpr::SourceIsAttacking
            | ConditionExpr::SourceIsBlocking
            | ConditionExpr::SourceIsSoulbondPaired
            | ConditionExpr::EnchantedPermanentAttackedThisTurn
            | ConditionExpr::EnchantedPermanentAttackedOrBlockedSinceLastUpkeep
            | ConditionExpr::EnchantedPermanentIsCreature
            | ConditionExpr::EnchantedPermanentIsLand
            | ConditionExpr::EnchantedPermanentIsEquipment
            | ConditionExpr::EnchantedPermanentIsVehicle
            | ConditionExpr::EquippedCreatureAttacking => false,
        }
    }

    fn turn_history_is_mana_sensitive(history: &ironsmith_core::TurnHistoryCondition) -> bool {
        use ironsmith_core::TurnHistoryCondition as History;
        match history {
            // An activation, or an action one can perform.
            History::PlayerActivatedAbilityOfCardInZoneThisTurn { .. }
            | History::SourceWasNamedActionObjectThisTurn(_) => true,
            History::ObjectAttackedDuringControllersLastTurn(filter)
            | History::SourceCrewedByAtLeast { filter, .. }
            | History::ManaFromSourceSpentOnTriggeringAction { source_filter: filter }
            | History::AnotherOpponentControlsPotentialTarget { filter }
            | History::TriggeringPlayerWasAttackedThisTurnBy { attackers: filter } => {
                Self::object_filter_is_tap_sensitive(filter)
            }
            History::TriggeringAttackerBlockers { required, prohibited, .. } => {
                Self::object_filter_is_tap_sensitive(required)
                    || Self::object_filter_is_tap_sensitive(prohibited)
            }
            History::PlayerPlayedLandThisTurn(player)
            // Loyalty abilities are never mana abilities (CR 605.1a).
            | History::PlayerActivatedLoyaltyAbilityThisTurn(player)
            | History::PlayerPlayedCardFromZoneThisTurn { player, .. }
            | History::PlayerCastSpellFromZoneThisTurn { player, .. }
            | History::PlayerVisitedAttractionThisTurn(player)
            | History::PlayerLostLifeLastTurn(player)
            | History::PlayerWasDealtNoncombatDamageLastTurn(player)
            | History::PlayerWasDealtCombatDamageSinceTheirLastTurn(player)
            | History::PlayerHasBegunExtraTurnThisGame(player) => {
                Self::player_filter_is_mana_sensitive(player)
            }
            History::SpellsCastLastTurnAtLeast(_)
            | History::SourceWasCast { .. }
            | History::SourceWasCastByController { .. }
            | History::SourceWasKicked { .. }
            | History::SourceEnteredBattlefieldThisTurn { .. }
            | History::SourceAttackedThisTurn { .. }
            | History::SourceEnteredFromZoneThisTurn(_)
            | History::SourceWasCastFromZoneThisTurn(_)
            | History::CastFromZone(_)
            | History::AllPlayersLifeAtMost(_)
            | History::ControllerTeamGainedLifeThisTurn
            | History::ActivePlayerAttackedControllerThisTurn
            | History::OpponentAttackedControllerDuringTheirLastTurn
            // About the event that triggered, which has already happened.
            | History::TriggeringObjectEnlistedThisCombat
            | History::TriggeringObjectWasCast
            | History::TriggeringObjectWasCastByController
            | History::TriggeringObjectWasCastFromZone(_)
            | History::TriggeringObjectDied
            | History::TriggeringPlayerAttackedControllerLastTurn
            | History::TriggeringPlayersTurn { .. }
            | History::TriggeringObjectsNoneWereCastOrNoManaSpent
            | History::TriggeringAbilityIsManaAbility
            | History::TriggeringManaIncludesSourceChosenColor
            | History::TriggeringManaIncludesSymbol(_)
            | History::TriggeringObjectEnteredFromZone(_)
            | History::TriggeringSacrificePaidEmergeCost
            | History::TriggeringObjectPaidCustomKeyword(_)
            | History::TriggeringObjectPaidLabel(_)
            | History::TaggedObjectSharesColorWithTriggeringMana { .. } => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_filter_that_reads_tapped_state_says_so_wherever_it_is() {
        let sensitive = GameState::object_filter_is_tap_sensitive;
        let creature = ObjectFilter::creature;
        let tapped = || Box::new(creature().tapped());
        for harmless in [
            creature().you_control(),
            creature().controlled_by(PlayerFilter::ControlsMost { filter: Box::new(creature()) }),
        ] {
            assert!(!sensitive(&harmless));
        }
        let with = |change: &dyn Fn(&mut ObjectFilter)| {
            let mut filter = creature();
            change(&mut filter);
            filter
        };
        for (what, filter) in [
            ("tapped", creature().tapped()),
            ("untapped", creature().untapped()),
            ("can be enlisted", with(&|filter| filter.enlist_eligible = true)),
            ("could have attacked", with(&|filter| filter.could_have_attacked_this_turn = true)),
            ("with a tapped attachment", with(&|filter| filter.with_attached_object = Some(tapped()))),
            ("without one", with(&|filter| filter.without_attached_object = Some(tapped()))),
            ("whose controller has one", with(&|filter| filter.controller_controls = Some(tapped()))),
            (
                "of the player with the most of them",
                creature().controlled_by(PlayerFilter::ControlsMost { filter: tapped() }),
            ),
            (
                "with power greater than the unspent mana",
                with(&|filter| {
                    filter.power = Some(crate::filter::Comparison::GreaterThanExpr(Box::new(
                        Value::UnspentMana(PlayerFilter::You),
                    )));
                }),
            ),
        ] {
            assert!(sensitive(&filter), "{what}");
        }
    }
}
