//! Combat rules for MTG.
//!
//! This module handles combat-related rules including:
//! - Blocking restrictions (flying, reach, shadow, etc.)
//! - Minimum blockers (menace)
//! - Attack restrictions (defender, summoning sickness)

use crate::ability::{ProtectionFrom, extract_static_abilities};
use crate::color::Color;
use crate::derived_view::DerivedGameView;
use crate::ids::{ObjectId, PlayerId};

use crate::object::Object;
use crate::static_abilities::{LandwalkKind, StaticAbilityId};
use crate::types::{CardType, Supertype};

/// Evasion ability types for convenience.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EvasionType {
    Flying,
    Shadow,
    Horsemanship,
    Fear,
    Intimidate,
    Skulk,
    Menace,
    Unblockable,
}
/// Check if a creature has an evasion ability.
pub fn has_evasion(object: &Object, evasion: EvasionType) -> bool {
    match evasion {
        EvasionType::Flying => object.has_static_ability_id(StaticAbilityId::Flying),
        EvasionType::Shadow => object.has_static_ability_id(StaticAbilityId::Shadow),
        EvasionType::Horsemanship => object.has_static_ability_id(StaticAbilityId::Horsemanship),
        EvasionType::Fear => object.has_static_ability_id(StaticAbilityId::Fear),
        EvasionType::Intimidate => object.has_static_ability_id(StaticAbilityId::Intimidate),
        EvasionType::Skulk => object.has_static_ability_id(StaticAbilityId::Skulk),
        EvasionType::Menace => object.has_static_ability_id(StaticAbilityId::Menace),
        EvasionType::Unblockable => object.has_static_ability_id(StaticAbilityId::Unblockable),
    }
}

/// Extract static abilities from an object's base abilities.
/// Used as a fallback when the object isn't in the game state's characteristics cache.
fn get_static_abilities(object: &Object) -> Vec<crate::static_abilities::StaticAbility> {
    extract_static_abilities(&object.abilities)
}

/// Check if a blocker can legally block an attacker.
///
/// Returns true if the blocker can block the attacker, considering
/// all evasion abilities and blocking restrictions.
///
/// Takes `GameState` to check abilities granted by continuous effects (like protection from Akroma's Will).
pub fn can_block(attacker: &Object, blocker: &Object, game: &crate::game_state::GameState) -> bool {
    // Cached restrictions may belong to a source that has since phased out.
    if !game.continuous_state_is_clean() {
        let mut refreshed = game.clone();
        if refreshed.refresh_continuous_state().is_err() {
            return false;
        }
        let view = DerivedGameView::new(&refreshed);
        return can_block_with_view(attacker, blocker, &refreshed, &view);
    }
    let view = DerivedGameView::new(game);
    can_block_with_view(attacker, blocker, game, &view)
}

pub(crate) fn can_block_with_view(
    attacker: &Object,
    blocker: &Object,
    game: &crate::game_state::GameState,
    view: &DerivedGameView<'_>,
) -> bool {
    if !game.can_block_attacker(blocker.id, attacker.id) {
        return false;
    }
    // CR 509.1a / 702.26b: a phased-out permanent is treated as though it
    // doesn't exist, and a blocking creature can't also be a battle.
    if game.is_phased_out(blocker.id)
        || view.object_has_card_type(blocker.id, crate::types::CardType::Battle)
    {
        return false;
    }

    // Tapped creatures can't block, unless they can block as though they
    // were untapped (CR 509.1a).
    if game.is_tapped(blocker.id)
        && !crate::combat_state::blocker_ignores_tapping_against(game, blocker.id, attacker.id, &game.all_continuous_effects_arc())
    {
        return false;
    }

    // Get calculated abilities for both creatures (includes continuous effects)
    // Fall back to the object's base abilities if not in game state (for unit tests)
    let attacker_chars = view.calculated_characteristics(attacker.id);
    let blocker_chars = view.calculated_characteristics(blocker.id);

    let attacker_abilities = attacker_chars
        .as_ref()
        .map(|c| c.static_abilities.clone())
        .unwrap_or_else(|| get_static_abilities(attacker).into());
    let blocker_abilities = blocker_chars
        .as_ref()
        .map(|c| c.static_abilities.clone())
        .unwrap_or_else(|| get_static_abilities(blocker).into());
    let attacker_colors = attacker_chars
        .as_ref()
        .map(|c| c.colors)
        .unwrap_or_else(|| attacker.colors());
    let blocker_colors = blocker_chars
        .as_ref()
        .map(|c| c.colors)
        .unwrap_or_else(|| blocker.colors());
    let attacker_subtypes = attacker_chars
        .as_ref()
        .map(|c| c.subtypes.clone())
        .unwrap_or_else(|| attacker.subtypes.clone());
    let blocker_is_artifact = blocker_chars
        .as_ref()
        .map(|c| c.card_types.contains(&CardType::Artifact))
        .unwrap_or_else(|| blocker.has_card_type(CardType::Artifact));

    // Helper to check if abilities contain a specific ability ID
    let attacker_has = |id: StaticAbilityId| attacker_abilities.iter().any(|a| a.id() == id);
    let blocker_has = |id: StaticAbilityId| blocker_abilities.iter().any(|a| a.id() == id);
    let blocker_has_subtype_scoped_reach = blocker_abilities.iter().any(|ability| {
        ability
            .can_block_as_though_reach_subtype()
            .is_some_and(|subtype| attacker_subtypes.contains(&subtype))
    });
    let blocker_has_reach_for_attacker =
        blocker_has(StaticAbilityId::Reach) || blocker_has_subtype_scoped_reach;

    // Unblockable creatures and live "can't be blocked" restrictions can't be blocked.
    if attacker_has(StaticAbilityId::Unblockable)
        || !game.can_be_blocked_by_defender(attacker.id, game.controller_of(blocker))
    {
        return false;
    }

    // Flying: can only be blocked by flying or reach
    if attacker_has(StaticAbilityId::Flying) {
        let blocker_has_flying = blocker_has(StaticAbilityId::Flying);
        let blocker_has_reach = blocker_has_reach_for_attacker;
        // "Can block only creatures with flying" restricts blocks; it never
        // grants the ability to block a flyer (CR 509.1b, 702.9b).
        let blocker_can_block_flying = blocker_abilities.iter().any(|ability| {
            if ability.id() != StaticAbilityId::CanBlockFlying {
                return false;
            }

            ability
                .can_block_as_though_reach_subtype()
                .is_none_or(|subtype| attacker_subtypes.contains(&subtype))
        });

        if !blocker_has_flying && !blocker_has_reach && !blocker_can_block_flying {
            return false;
        }
    }

    // "Can't be blocked except by creatures with flying or reach" (without requiring flying)
    if attacker_has(StaticAbilityId::FlyingRestriction) {
        let blocker_has_flying = blocker_has(StaticAbilityId::Flying);
        let blocker_has_reach = blocker_has_reach_for_attacker;
        if !blocker_has_flying && !blocker_has_reach {
            return false;
        }
    }

    // "Can't be blocked except by creatures with flying" (reach does not satisfy this clause).
    if attacker_has(StaticAbilityId::FlyingOnlyRestriction) && !blocker_has(StaticAbilityId::Flying)
    {
        return false;
    }

    // "As though they didn't have shadow" changes how the blocker sees
    // the attacker. The blocker's own shadow restriction still applies.
    let attacker_has_shadow = attacker_has(StaticAbilityId::Shadow)
        && !blocker_abilities
            .iter()
            .any(|ability| ability.blocks_as_though_no_shadow());
    if blocker_has(StaticAbilityId::Shadow) != attacker_has_shadow {
        return false;
    }

    // Horsemanship: can only be blocked by creatures with horsemanship
    if attacker_has(StaticAbilityId::Horsemanship) && !blocker_has(StaticAbilityId::Horsemanship) {
        return false;
    }

    // Fear: can only be blocked by artifact or black creatures
    if attacker_has(StaticAbilityId::Fear) {
        let blocker_is_black = blocker_colors.contains(Color::Black);
        if !blocker_is_artifact && !blocker_is_black {
            return false;
        }
    }

    // Intimidate: can only be blocked by artifact or creatures sharing a color
    if attacker_has(StaticAbilityId::Intimidate) {
        let shares_color = !attacker_colors.intersection(blocker_colors).is_empty();

        if !blocker_is_artifact && !shares_color {
            return false;
        }
    }

    // Skulk: can't be blocked by creatures with greater power.
    if attacker_has(StaticAbilityId::Skulk) {
        let attacker_power = attacker_chars
            .as_ref()
            .and_then(|c| c.power)
            .or_else(|| attacker.power());
        let blocker_power = blocker_chars
            .as_ref()
            .and_then(|c| c.power)
            .or_else(|| blocker.power());
        if let (Some(attacker_power), Some(blocker_power)) = (attacker_power, blocker_power)
            && blocker_power > attacker_power
        {
            return false;
        }
    }

    if let Some(attacker_controller) = game.current_controller(attacker.id)
        && game.ring_level(attacker_controller) >= 1
        && game.current_ring_bearer(attacker_controller) == Some(attacker.id)
    {
        let attacker_power = attacker_chars
            .as_ref()
            .and_then(|c| c.power)
            .or_else(|| attacker.power());
        let blocker_power = blocker_chars
            .as_ref()
            .and_then(|c| c.power)
            .or_else(|| blocker.power());
        if let (Some(attacker_power), Some(blocker_power)) = (attacker_power, blocker_power)
            && blocker_power > attacker_power
        {
            return false;
        }
    }

    // Protection: can't be blocked by creatures the permanent has protection from
    // Check both the object's base abilities AND abilities from continuous effects
    for ability in &attacker_abilities {
        if let Some(prot) = ability.protection_from()
            && protection_prevents_blocking_with_view(prot, blocker, attacker, game, view)
        {
            return false;
        }
    }

    // "Can't block" ability
    if blocker_has(StaticAbilityId::CantBlock) {
        return false;
    }

    // "Can't be blocked by creatures with power N or less"
    if let Some(max_blocker_power) = attacker_abilities
        .iter()
        .filter_map(|ability| ability.blocked_by_power_or_less_threshold())
        .max()
    {
        let blocker_power = blocker_chars
            .as_ref()
            .and_then(|c| c.power)
            .or_else(|| blocker.power());
        if blocker_power.is_some_and(|power| power <= max_blocker_power) {
            return false;
        }
    }

    // "Can't be blocked by creatures with power N or greater"
    if let Some(min_blocker_power) = attacker_abilities
        .iter()
        .filter_map(|ability| ability.blocked_by_power_or_greater_threshold())
        .min()
    {
        let blocker_power = blocker_chars
            .as_ref()
            .and_then(|c| c.power)
            .or_else(|| blocker.power());
        if blocker_power.is_some_and(|power| power >= min_blocker_power) {
            return false;
        }
    }

    // "Creatures with power less than this creature's power can't block it"
    if attacker_has(StaticAbilityId::CantBeBlockedByLowerPowerThanSource) {
        let attacker_power = attacker_chars
            .as_ref()
            .and_then(|c| c.power)
            .or_else(|| attacker.power());
        let blocker_power = blocker_chars
            .as_ref()
            .and_then(|c| c.power)
            .or_else(|| blocker.power());
        if let (Some(attacker_power), Some(blocker_power)) = (attacker_power, blocker_power)
            && blocker_power < attacker_power
        {
            return false;
        }
    }

    // CR 805.10e: the attacked player remains the defending player when
    // another member of their team supplies the blocker.
    let defender = game.current_attack_target_across_lanes(attacker.id)
        .and_then(|target| crate::combat_state::defending_player_for_attack_target(game, target))
        .unwrap_or_else(|| game.controller_of(blocker));
    // A blocker that can block landwalkers as though they didn't have
    // landwalk ignores every landwalk evasion of this attacker (CR 702.14).
    let blocker_ignores_landwalk = blocker_abilities
        .iter()
        .any(|ability| ability.id() == StaticAbilityId::CanBlockAsThoughNoLandwalk);
    for landwalk_kind in attacker_abilities
        .iter()
        .filter_map(|ability| ability.landwalk_kind())
        .filter(|_| !blocker_ignores_landwalk)
    {
        // CR 609.4: this permission changes only this blocking check. The
        // attacker keeps landwalk for every other characteristic query.
        if game
            .effect_store
            .cant_effects
            .ignores_landwalk_for_blocking(game, attacker.id, landwalk_kind)
        {
            continue;
        }
        let defending_has_required_land = game
            .battlefield
            .iter()
            .filter_map(|&id| game.object(id))
            .any(|obj| {
                if game.is_phased_out(obj.id)
                    || game.current_controller(obj.id) != Some(defender)
                    || !view.object_has_card_type(obj.id, CardType::Land)
                {
                    return false;
                }
                let supertypes = || {
                    view.calculated_characteristics(obj.id)
                        .map(|chars| chars.supertypes)
                        .unwrap_or_else(|| obj.supertypes.clone())
                };

                match landwalk_kind {
                    LandwalkKind::Subtype {
                        subtype,
                        snow: false,
                    } => view.calculated_subtypes(obj.id).contains(&subtype),
                    LandwalkKind::Subtype {
                        subtype,
                        snow: true,
                    } => {
                        supertypes().contains(&Supertype::Snow)
                            && view.calculated_subtypes(obj.id).contains(&subtype)
                    }
                    LandwalkKind::AnyLand => true,
                    LandwalkKind::NonbasicLand => !supertypes().contains(&Supertype::Basic),
                    LandwalkKind::ArtifactLand => {
                        view.object_has_card_type(obj.id, CardType::Artifact)
                    }
                    // CR 702.14c: legendary/snow landwalk look at the land's
                    // current supertypes.
                    LandwalkKind::LegendaryLand => supertypes().contains(&Supertype::Legendary),
                    LandwalkKind::SnowLand => supertypes().contains(&Supertype::Snow),
                    // Materialized when the grant resolved; an unbound choice
                    // names no land type.
                    LandwalkKind::ChosenType { .. } | LandwalkKind::SacrificedLandTypes => false,
                }
            });
        if defending_has_required_land {
            return false;
        }
    }

    for required_card_type in attacker_abilities
        .iter()
        .filter_map(|ability| ability.required_defending_player_card_type_for_unblockable())
    {
        let defending_controls_required_type = game
            .battlefield
            .iter()
            .filter_map(|&id| game.object(id))
            .any(|obj| {
                !game.is_phased_out(obj.id) && game.current_controller(obj.id) == Some(defender)
                    && view.object_has_card_type(obj.id, required_card_type)
            });
        if defending_controls_required_type {
            return false;
        }
    }

    for required_card_types in attacker_abilities
        .iter()
        .filter_map(|ability| ability.required_defending_player_card_types_for_unblockable())
    {
        let defending_controls_required_types = game
            .battlefield
            .iter()
            .filter_map(|&id| game.object(id))
            .any(|obj| {
                !game.is_phased_out(obj.id) && game.current_controller(obj.id) == Some(defender)
                    && required_card_types
                        .iter()
                        .all(|required_type| view.object_has_card_type(obj.id, *required_type))
            });
        if defending_controls_required_types {
            return false;
        }
    }

    if attacker_has(StaticAbilityId::CantBeBlockedWhileDefendingPlayerControlsMostCreatures) {
        let creature_count_for = |player| {
            game.battlefield
                .iter()
                .filter(|&&id| {
                    !game.is_phased_out(id) && game.current_controller(id) == Some(player)
                        && view.object_has_card_type(id, CardType::Creature)
                })
                .count()
        };
        let controller = game.controller_of(attacker);
        if game.player_is_within_source_range(controller, defender, Some(attacker.id)) {
            let defending_count = creature_count_for(defender);
            if game.players_in_source_range(controller, Some(attacker.id))
                .all(|player| player.id == defender || defending_count >= creature_count_for(player.id))
            {
                return false;
            }
        }
    }

    // "Can't be blocked unless it's attacking its owner or a permanent its
    // owner controls" (Become the Pilot): the attack target decides.
    if attacker_has(StaticAbilityId::CantBeBlockedUnlessAttackingOwnerOrOwnersPermanent) {
        let owner = attacker.owner;
        let attacking_owner_side = game
            .combat
            .as_ref()
            .and_then(|combat| crate::combat_state::get_attack_target(combat, attacker.id))
            .is_some_and(|target| match target {
                crate::combat_state::AttackTarget::Player(player) => *player == owner,
                crate::combat_state::AttackTarget::Planeswalker(permanent)
                | crate::combat_state::AttackTarget::Battle(permanent) => game
                    .object(*permanent)
                    .is_some_and(|permanent| game.controller_of(permanent) == owner),
                crate::combat_state::AttackTarget::Nothing { .. } => false,
            });
        if !attacking_owner_side {
            return false;
        }
    }

    // "Can block only creatures with flying"
    if blocker_has(StaticAbilityId::CanBlockOnlyFlying) && !attacker_has(StaticAbilityId::Flying) {
        return false;
    }

    true
}

fn protection_prevents_blocking_with_view(
    protection: &ProtectionFrom,
    blocker: &Object,
    attacker: &Object,
    game: &crate::game_state::GameState,
    view: &DerivedGameView<'_>,
) -> bool {
    // All four protection consumers use the same source characteristics,
    // live reference controller, choice ownership, and LKI-capable matcher.
    crate::targeting::protection_from_subject_with_view(
        game, attacker.id, crate::filter::ObjectSubject::Live(blocker), protection, view,
    )
}

/// Returns the minimum number of blockers required to block an attacker.
///
/// Most creatures require 1 blocker. Creatures with menace require 2.
pub fn minimum_blockers(attacker: &Object) -> usize {
    attacker
        .abilities
        .iter()
        .filter_map(|ability| match &ability.kind {
            crate::ability::AbilityKind::Static(static_ability) => {
                static_ability.minimum_blockers()
            }
            _ => None,
        })
        .max()
        .or_else(|| {
            attacker
                .has_static_ability_id(StaticAbilityId::Menace)
                .then_some(2)
        })
        .unwrap_or(1)
}

/// Returns the minimum number of blockers required to block an attacker,
/// accounting for granted abilities from continuous effects.
pub fn minimum_blockers_with_game(attacker: &Object, game: &crate::game_state::GameState) -> usize {
    let view = DerivedGameView::new(game);
    minimum_blockers_with_view(attacker, &view)
}

pub(crate) fn minimum_blockers_with_view(attacker: &Object, view: &DerivedGameView<'_>) -> usize {
    let abilities = view
        .calculated_characteristics(attacker.id)
        .map(|c| c.static_abilities)
        .unwrap_or_else(|| get_static_abilities(attacker).into());

    // CR 702.110b: menace (printed, granted, or from being suspected) needs
    // two or more blockers.
    let minimum = abilities
        .iter()
        .filter_map(|ability| {
            ability
                .minimum_blockers()
                .or((ability.id() == StaticAbilityId::Menace).then_some(2))
        })
        .max()
        .or_else(|| {
            view.object_has_static_ability_id(attacker.id, StaticAbilityId::Menace)
                .then_some(2)
        })
        .unwrap_or(1);
    // Tromokratis: "can't be blocked unless all creatures defending player
    // controls block it" needs every such creature among its blockers.
    if abilities.iter().any(|ability| {
        ability.id() == StaticAbilityId::CantBeBlockedUnlessAllDefendingCreaturesBlock
    }) {
        let game = view.game_state();
        if let Some(defender) = game.current_attack_target_across_lanes(attacker.id)
            .and_then(|target| crate::combat_state::defending_player_for_attack_target(game, target))
        {
            return minimum.max(defending_creatures_for_block_restriction(attacker, defender, view).len());
        }
    }
    minimum
}

pub(crate) fn defending_creatures_for_block_restriction(
    attacker: &Object,
    defender: PlayerId,
    view: &DerivedGameView<'_>,
) -> Vec<ObjectId> {
    let game = view.game_state();
    game.battlefield
        .iter()
        .copied()
        .filter(|&id| {
            !game.is_phased_out(id)
                && game.controller_of_id(id) == Some(defender)
                && game.object_is_within_range(game.controller_of(attacker), id, Some(attacker.id))
                && view.object_has_card_type(id, crate::types::CardType::Creature)
        })
        .collect()
}

/// Returns the maximum number of blockers allowed for an attacker, if restricted.
pub fn maximum_blockers(attacker: &Object, game: &crate::game_state::GameState) -> Option<usize> {
    let view = DerivedGameView::new(game);
    maximum_blockers_with_view(attacker, &view)
}

// The compiler encodes "exactly one ... if able" as two members on a
// single static line. Together they form one requirement (CR 509.1c).
pub(crate) fn exactly_one_blocker_group(group: &[crate::static_abilities::StaticAbility]) -> bool {
    matches!(group, [line, required, limit]
        if line.source_line_static_group_member_count() == Some(2)
        && matches!(required.rule_restriction_parts(), Some((crate::effect::Restriction::MustBeBlocked(filter), _, _)) if filter.source)
        && limit.maximum_blockers() == Some(1))
}

pub(crate) fn maximum_blockers_with_view(
    attacker: &Object,
    view: &DerivedGameView<'_>,
) -> Option<usize> {
    let abilities = view
        .calculated_characteristics(attacker.id)
        .map(|c| c.static_abilities)
        .unwrap_or_else(|| get_static_abilities(attacker).into());

    abilities.iter().enumerate().filter_map(|(index, ability)| {
        if index >= 2 && exactly_one_blocker_group(&abilities[index-2..=index]) {
            return None;
        }
        ability.maximum_blockers()
    })
        .chain(view.rule_maximum_blockers(attacker.id))
        .min()
}

/// Check if a creature can attack this turn.
///
/// Returns true if the creature can attack, considering:
/// - Tapped creatures can't attack
/// - Defender (can't attack unless it has "can attack as though no defender")
/// - Summoning sickness (unless it has haste)
/// - "Can't attack" abilities
pub fn can_attack(creature: &Object, game: &crate::game_state::GameState) -> bool {
    if !game.continuous_state_is_clean() {
        let mut refreshed = game.clone();
        if refreshed.refresh_continuous_state().is_err() {
            return false;
        }
        let view = DerivedGameView::new(&refreshed);
        return can_attack_with_view(creature, &refreshed, &view);
    }
    let view = DerivedGameView::new(game);
    can_attack_with_view(creature, game, &view)
}

pub(crate) fn can_attack_with_view(
    creature: &Object,
    game: &crate::game_state::GameState,
    view: &DerivedGameView<'_>,
) -> bool {
    if !game.can_attack(creature.id) {
        return false;
    }
    // CR 508.1a / 702.26b: a phased-out permanent can't be declared as an
    // attacker, and an attacking creature can't also be a battle.
    if game.is_phased_out(creature.id)
        || view.object_has_card_type(creature.id, crate::types::CardType::Battle)
    {
        return false;
    }

    // Tapped creatures can't attack
    if game.is_tapped(creature.id) {
        return false;
    }

    // Defender prevents attacking
    if view.object_has_static_ability_id(creature.id, StaticAbilityId::Defender) {
        // Unless it has "can attack as though it didn't have defender"
        if !view
            .object_has_static_ability_id(creature.id, StaticAbilityId::CanAttackAsThoughNoDefender)
        {
            return false;
        }
    }

    // Summoning sickness prevents attacking (unless haste). A battlefield
    // permission scoped to some defenders (Frenzied Saddlebrute) leaves the
    // creature able to attack; the per-defender check narrows it.
    if summoning_sick_without_haste(creature, game, view)
        && opponents_attackable_as_though_haste_controllers(game, view).is_empty()
    {
        return false;
    }

    // "Can't attack" ability
    if view.object_has_static_ability_id(creature.id, StaticAbilityId::CantAttack) {
        return false;
    }

    true
}

fn summoning_sick_without_haste(
    creature: &Object,
    game: &crate::game_state::GameState,
    view: &DerivedGameView<'_>,
) -> bool {
    game.is_summoning_sick(creature.id)
        && !view.object_has_static_ability_id(creature.id, StaticAbilityId::Haste)
        && !view.object_has_static_ability_id(creature.id, StaticAbilityId::CanAttackAsThoughHaste)
}

/// Controllers of battlefield sources with "All creatures can attack your
/// opponents and planeswalkers your opponents control as though those
/// creatures had haste" (Frenzied Saddlebrute).
fn opponents_attackable_as_though_haste_controllers(
    game: &crate::game_state::GameState,
    view: &DerivedGameView<'_>,
) -> Vec<crate::ids::PlayerId> {
    let mut controllers = Vec::new();
    for &id in game.battlefield.iter() {
        if !view.object_has_static_ability_id(
            id,
            StaticAbilityId::CreaturesCanAttackOpponentsAsThoughHaste,
        ) {
            continue;
        }
        if let Some(source) = game.object(id) {
            let controller = game.controller_of(source);
            if !controllers.contains(&controller) {
                controllers.push(controller);
            }
        }
    }
    controllers
}

/// Check if a creature can attack a specific defending player.
///
/// Includes all regular attack legality plus defender-dependent requirements like
/// "can't attack unless defending player controls an Island."
pub fn can_attack_defending_player(
    creature: &Object,
    defending_player: crate::ids::PlayerId,
    game: &crate::game_state::GameState,
) -> bool {
    if !game.continuous_state_is_clean() {
        let mut refreshed = game.clone();
        if refreshed.refresh_continuous_state().is_err() {
            return false;
        }
        let view = DerivedGameView::new(&refreshed);
        return can_attack_defending_player_with_view(creature, defending_player, &refreshed, &view);
    }
    let view = DerivedGameView::new(game);
    can_attack_defending_player_with_view(creature, defending_player, game, &view)
}

pub(crate) fn can_attack_defending_player_with_view(
    creature: &Object,
    defending_player: crate::ids::PlayerId,
    game: &crate::game_state::GameState,
    view: &DerivedGameView<'_>,
) -> bool {
    can_attack_defender_kind_with_view(creature, defending_player, None, game, view)
}

/// Attack-target-aware restriction owner. A battle's protector is still its
/// defending player for landwalk and other defender rules, but a prohibition
/// on attacking that player or their planeswalkers does not prohibit a battle.
pub(crate) fn can_attack_target_with_view(
    creature: &Object,
    defending_player: crate::ids::PlayerId,
    target: &crate::combat_state::AttackTarget,
    game: &crate::game_state::GameState,
    view: &DerivedGameView<'_>,
) -> bool {
    if matches!(target, crate::combat_state::AttackTarget::Player(_))
        && !game.can_attack_player_directly(creature.id, defending_player)
    {
        return false;
    }
    // Arboria: no creature can attack a player who neither cast a spell nor
    // put a nontoken permanent onto the battlefield during their last turn.
    if matches!(target, crate::combat_state::AttackTarget::Player(_))
        && game.battlefield.iter().any(|&id| {
            view.object_has_static_ability_id(
                id,
                StaticAbilityId::CreaturesCantAttackPlayersInactiveLastTurn,
            )
        })
        && !crate::static_abilities::player_was_active_during_their_last_turn(
            game,
            defending_player,
        )
    {
        return false;
    }
    if let Some(permanent) = target.attacked_permanent()
        && !game
            .effect_store
            .cant_effects
            .can_attack_permanent(creature.id, permanent)
    {
        return false;
    }
    can_attack_defender_kind_with_view(
        creature,
        defending_player,
        Some(target),
        game,
        view,
    )
}

pub fn can_attack_target(
    creature: &Object,
    defending_player: crate::ids::PlayerId,
    target: &crate::combat_state::AttackTarget,
    game: &crate::game_state::GameState,
) -> bool {
    if !game.continuous_state_is_clean() {
        let mut refreshed = game.clone();
        if refreshed.refresh_continuous_state().is_err() {
            return false;
        }
        return can_attack_target_with_view(
            creature, defending_player, target, &refreshed, &DerivedGameView::new(&refreshed),
        );
    }
    can_attack_target_with_view(
        creature,
        defending_player,
        target,
        game,
        &DerivedGameView::new(game),
    )
}

fn can_attack_defender_kind_with_view(
    creature: &Object,
    defending_player: crate::ids::PlayerId,
    target: Option<&crate::combat_state::AttackTarget>,
    game: &crate::game_state::GameState,
    view: &DerivedGameView<'_>,
) -> bool {
    let battle = matches!(target, Some(crate::combat_state::AttackTarget::Battle(_)));
    if !can_attack_with_view(creature, game, view) {
        return false;
    }
    // "can attack your opponents and planeswalkers your opponents control as
    // though those creatures had haste": only a defending player who is an
    // opponent of a permission source's controller (not a battle) lifts
    // summoning sickness for this attack.
    if summoning_sick_without_haste(creature, game, view)
        && (battle
            || !opponents_attackable_as_though_haste_controllers(game, view)
                .into_iter()
                .any(|controller| game.are_opponents(controller, defending_player)))
    {
        return false;
    }
    let allowed = if battle {
        !game.effect_store.cant_effects.cant_attack_battles.contains(&creature.id)
            && game.are_opponents(game.controller_of(creature), defending_player)
            && game.attack_direction_allows_defender(game.controller_of(creature), defending_player)
            && game.can_attack(creature.id)
    } else {
        game.can_attack_defending_player(creature.id, defending_player)
    };
    if !allowed {
        return false;
    }

    let abilities = view
        .calculated_characteristics(creature.id)
        .map(|c| c.static_abilities)
        .unwrap_or_else(|| get_static_abilities(creature).into());

    for ability in &abilities {
        // Attacking a permanent isn't attacking its controller or protector.
        if target.is_some_and(|target| target.attacked_permanent().is_some())
            && matches!(ability.id(), StaticAbilityId::CantAttackItsOwner
                | StaticAbilityId::CantAttackPlayerAlreadyAttackedThisTurn)
        {
            continue;
        }
        if let Some(can_attack) = ability.can_attack_specific_defender(
            game,
            creature.id,
            game.controller_of(creature),
            defending_player,
        ) && !can_attack
        {
            return false;
        }
    }

    true
}

/// Check if a creature must attack this turn if able.
///
/// Returns true for creatures with "must attack each turn if able" effects.
pub fn must_attack(creature: &Object) -> bool {
    creature.has_static_ability_id(StaticAbilityId::MustAttack)
}

/// Check if a creature must attack this turn if able, with continuous effects applied.
pub fn must_attack_with_game(creature: &Object, game: &crate::game_state::GameState) -> bool {
    // A turn change can expire a requirement while its derived restriction
    // entry is still cached. Refresh that table along with characteristics.
    if !game.continuous_state_is_clean() {
        let mut refreshed = game.clone();
        if refreshed.refresh_continuous_state().is_err() {
            return false;
        }
        let view = DerivedGameView::new(&refreshed);
        return must_attack_with_view(creature, &refreshed, &view);
    }
    let view = DerivedGameView::new(game);
    must_attack_with_view(creature, game, &view)
}

pub(crate) fn must_attack_with_view(
    creature: &Object,
    game: &crate::game_state::GameState,
    view: &DerivedGameView<'_>,
) -> bool {
    view.object_has_static_ability_id(creature.id, StaticAbilityId::MustAttack)
        || game
            .effect_store
            .cant_effects
            .must_attack
            .contains_key(&creature.id)
        || game.has_next_combat_attack_requirement(creature.id)
        || game.is_goaded(creature.id)
}

/// Check if a creature must block this turn if able.
pub fn must_block(creature: &Object) -> bool {
    creature.has_static_ability_id(StaticAbilityId::MustBlock)
}

/// Check if a creature must block this turn if able, with continuous effects applied.
pub fn must_block_with_game(creature: &Object, game: &crate::game_state::GameState) -> bool {
    game.object_has_static_ability_id(creature.id, StaticAbilityId::MustBlock)
        || game.effect_store.cant_effects.must_block.contains_key(&creature.id)
}

/// Check if a creature has vigilance (doesn't tap to attack).
pub fn has_vigilance(creature: &Object) -> bool {
    creature.has_static_ability_id(StaticAbilityId::Vigilance)
        || creature.abilities.iter().any(|ability| {
            ability.functions_in(&creature.zone)
                && matches!(&ability.kind, crate::ability::AbilityKind::Static(ability)
                    if ability.keyword_marker_mechanic() == Some(ironsmith_core::KeywordMarkerMechanic::AttackingDoesNotCauseTap))
        })
}

/// Check if a creature has vigilance (doesn't tap to attack), with continuous effects applied.
pub fn has_vigilance_with_game(creature: &Object, game: &crate::game_state::GameState) -> bool {
    let view = DerivedGameView::new(game);
    has_vigilance_with_view(creature, &view)
}

pub(crate) fn has_vigilance_with_view(creature: &Object, view: &DerivedGameView<'_>) -> bool {
    view.object_has_static_ability_id(creature.id, StaticAbilityId::Vigilance)
        || view.object_has_keyword_marker_mechanic(
            creature.id, ironsmith_core::KeywordMarkerMechanic::AttackingDoesNotCauseTap,
        )
}

/// Check if a creature has first strike.
pub fn has_first_strike(creature: &Object) -> bool {
    creature.has_static_ability_id(StaticAbilityId::FirstStrike)
}

/// Check if a creature has double strike.
pub fn has_double_strike(creature: &Object) -> bool {
    creature.has_static_ability_id(StaticAbilityId::DoubleStrike)
}

/// Check if a creature deals damage in the first strike damage step.
pub fn deals_first_strike_damage(creature: &Object) -> bool {
    get_static_abilities(creature).iter().any(|ability| ability.deals_damage_in_first_step())
}

/// Check if a creature deals damage in the regular combat damage step.
pub fn deals_regular_combat_damage(creature: &Object) -> bool {
    // Double strike deals in both steps
    // First strike only deals in first strike step
    let abilities = get_static_abilities(creature);
    !abilities.iter().any(|ability| ability.deals_damage_in_first_step())
        || abilities.iter().any(|ability| ability.deals_damage_in_both_steps())
}

/// Check if a creature deals first strike damage, considering continuous effects.
/// This checks both native abilities and abilities granted by continuous effects.
pub fn deals_first_strike_damage_with_game(
    creature: &Object,
    game: &crate::game_state::GameState,
) -> bool {
    // Get calculated abilities (includes continuous effects)
    let abilities = game
        .calculated_characteristics(creature.id)
        .map(|c| c.static_abilities)
        .unwrap_or_else(|| get_static_abilities(creature).into());

    abilities
        .iter()
        .any(|a| a.deals_damage_in_first_step())
}

/// Check if a creature deals regular combat damage, considering continuous effects.
/// This checks both native abilities and abilities granted by continuous effects.
pub fn deals_regular_combat_damage_with_game(
    creature: &Object,
    game: &crate::game_state::GameState,
) -> bool {
    // Get calculated abilities (includes continuous effects)
    let abilities = game
        .calculated_characteristics(creature.id)
        .map(|c| c.static_abilities)
        .unwrap_or_else(|| get_static_abilities(creature).into());

    let has_first_strike = abilities
        .iter()
        .any(|a| a.deals_damage_in_first_step());
    let has_double_strike = abilities
        .iter()
        .any(|a| a.deals_damage_in_both_steps());

    // Double strike deals in both steps
    // First strike only deals in first strike step
    !has_first_strike || has_double_strike
}

pub fn deals_both_combat_damage_steps_with_game(creature: &Object, game: &crate::game_state::GameState) -> bool {
    let abilities = game.calculated_characteristics_arc(creature.id)
        .map(|c| c.static_abilities.clone()).unwrap_or_else(|| get_static_abilities(creature).into());
    abilities.iter().any(|ability| ability.deals_damage_in_both_steps())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ability::{Ability, ProtectionFrom};
    use crate::card::PtValue;
    use crate::color::ColorSet;
    use crate::cost::OptionalCostsPaid;
    use crate::game_state::GameState;
    use crate::ids::{ObjectId, PlayerId, StableId};
    use crate::mana::{ManaCost, ManaSymbol};
    use crate::static_abilities::StaticAbility;
    use crate::target::PlayerFilter;
    use crate::types::Subtype;
    use crate::zone::Zone;
    use std::collections::HashMap;

    fn test_game_state() -> GameState {
        GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20)
    }

    static NEXT_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

    fn make_creature(name: &str, power: i32, toughness: i32) -> Object {
        let raw = NEXT_ID.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Object {
            spell_copy_entry_forbidden: false,
            source_definition_metadata: Default::default(),
            copied_face_values: None,
            token_creation_method: None,
            cast_copy_zone_owner: None,
            id: ObjectId::from_raw(raw),
            stable_id: StableId::from_raw(raw),
            last_modified: 0,
            kind: crate::object::ObjectKind::Card,
            card: None,
            zone: Zone::Battlefield,
            owner: PlayerId::from_index(0),
            initial_controller: PlayerId::from_index(0),
            name: name.to_string().into(),
            first_printed_set_name: None,
            mana_cost: None,
            color_override: None,
            supertypes: vec![].into(),
            card_types: vec![CardType::Creature].into(),
            subtypes: vec![].into(),
            compiled_card_text: String::new().into(),
            ability_labels: Default::default(),
            rules_text_color_identity: ColorSet::COLORLESS,
            other_face: None,
            other_face_name: None,
            linked_face_layout: crate::card::LinkedFaceLayout::None,
            linked_face_mana_cost: None,
            split_combined: None,
            base_power: Some(PtValue::Fixed(power)),
            base_toughness: Some(PtValue::Fixed(toughness)),
            base_loyalty: None,
            base_defense: None,
            hand_modifier: 0,
            life_modifier: 0,
            abilities: std::sync::Arc::new(vec![]),
            counters: crate::object::ObjectCounters::default(),
            attached_to: None,
            attachments: vec![],
            spell_effect: None,
            splice_cast_state: None,
            aura_attach_filter: None,
            alternative_casts: vec![].into(),
            cast_alternative_method: None,
            cast_play_from_constraints: None,
            cast_grant_usage_identity: None,
            cast_price: None,
            cast_play_permission: None,
            has_fuse: false,
            optional_costs: vec![].into(),
            optional_costs_before_payment_alternatives: None,
            optional_costs_paid: OptionalCostsPaid::default(),
            mana_spent_to_cast: crate::player::ManaPool::default(),
            caster_mana_spent_to_cast: None,
            assisting_player: None,
            mana_spent_on_x: None,
            snow_mana_spent_to_cast: crate::player::ManaPool::default(),
            temporary_static_ability_grants: crate::object::TemporaryStaticAbilityGrants::new(
                ObjectId::from_raw(raw),
            ),
            x_value: None,
            keyword_payment_contributions_to_cast: vec![],
            cast_tagged_objects: HashMap::new(),
            named_payment_outcomes:Vec::new(),
            additional_cost: crate::cost::TotalCost::free().into(),
            bestow_cast_state: None,
            face_down_cast_state: None,
            prototype_cast_state: None,
            enters_as_copy_restore_state: None,
        }
    }

    fn add_ability(obj: &mut Object, static_ability: StaticAbility) {
        obj.abilities_mut()
            .push(Ability::static_ability(static_ability));
    }

    fn set_mana_value(obj: &mut Object, mana_value: u8) {
        obj.mana_cost =
            Some(ManaCost::from_pips(vec![vec![ManaSymbol::Generic(mana_value)]]).into());
    }

    #[test]
    fn test_flying_blocks_flying() {
        let game = test_game_state();
        let mut attacker = make_creature("Flyer", 2, 2);
        add_ability(&mut attacker, StaticAbility::flying());

        let mut blocker = make_creature("Ground", 2, 2);

        // Ground creature can't block flying
        assert!(!can_block(&attacker, &blocker, &game));

        // Flying creature can block flying
        add_ability(&mut blocker, StaticAbility::flying());
        assert!(can_block(&attacker, &blocker, &game));
    }

    #[test]
    fn test_reach_blocks_flying() {
        let game = test_game_state();
        let mut attacker = make_creature("Flyer", 2, 2);
        add_ability(&mut attacker, StaticAbility::flying());

        let mut blocker = make_creature("Reacher", 2, 2);
        add_ability(&mut blocker, StaticAbility::reach());

        assert!(can_block(&attacker, &blocker, &game));
    }

    #[test]
    fn test_subtype_scoped_reach_blocks_matching_subtype_only() {
        let game = test_game_state();
        let mut dragon = make_creature("Dragon", 2, 2);
        dragon.subtypes.push(Subtype::Dragon);
        add_ability(&mut dragon, StaticAbility::flying());
        let mut bird = make_creature("Bird", 2, 2);
        bird.subtypes.push(Subtype::Bird);
        add_ability(&mut bird, StaticAbility::flying());

        let mut blocker = make_creature("Dragon Hunter", 2, 1);
        add_ability(
            &mut blocker,
            StaticAbility::can_block_subtype_as_though_reach(Subtype::Dragon),
        );

        assert!(can_block(&dragon, &blocker, &game));
        assert!(!can_block(&bird, &blocker, &game));
    }

    #[test]
    fn test_subtype_scoped_reach_satisfies_reach_blocking_restriction() {
        let game = test_game_state();
        let mut dragon = make_creature("Restricted Dragon", 2, 2);
        dragon.subtypes.push(Subtype::Dragon);
        add_ability(&mut dragon, StaticAbility::flying_restriction());

        let mut blocker = make_creature("Dragon Hunter", 2, 1);
        add_ability(
            &mut blocker,
            StaticAbility::can_block_subtype_as_though_reach(Subtype::Dragon),
        );

        assert!(can_block(&dragon, &blocker, &game));
    }

    #[test]
    fn test_tapped_creatures_cannot_block() {
        let mut game = test_game_state();
        let attacker = make_creature("Attacker", 2, 2);
        let blocker = make_creature("Blocker", 2, 2);

        assert!(can_block(&attacker, &blocker, &game));

        game.tap(blocker.id);
        assert!(!can_block(&attacker, &blocker, &game));
    }

    #[test]
    fn test_can_block_only_flying_restriction() {
        let game = test_game_state();
        let attacker = make_creature("Ground", 2, 2);
        let mut blocker = make_creature("Sky Guard", 2, 2);
        add_ability(&mut blocker, StaticAbility::can_block_only_flying());

        assert!(!can_block(&attacker, &blocker, &game));

        // The restriction grants no permission: without flying or reach it
        // still can't block a flyer (CR 509.1b, 702.9b).
        let mut flying_attacker = make_creature("Flyer", 2, 2);
        add_ability(&mut flying_attacker, StaticAbility::flying());
        assert!(!can_block(&flying_attacker, &blocker, &game));
        add_ability(&mut blocker, StaticAbility::flying());
        assert!(can_block(&flying_attacker, &blocker, &game));
    }

    #[test]
    fn test_cant_be_blocked_by_creatures_with_power_or_less() {
        let game = test_game_state();
        let mut attacker = make_creature("Evasive", 3, 3);
        add_ability(
            &mut attacker,
            StaticAbility::cant_be_blocked_by_power_or_less(2),
        );

        let small_blocker = make_creature("Small", 2, 2);
        let big_blocker = make_creature("Big", 3, 3);

        assert!(!can_block(&attacker, &small_blocker, &game));
        assert!(can_block(&attacker, &big_blocker, &game));
    }

    #[test]
    fn test_cant_be_blocked_by_creatures_with_power_or_greater() {
        let game = test_game_state();
        let mut attacker = make_creature("Evasive", 3, 3);
        add_ability(
            &mut attacker,
            StaticAbility::cant_be_blocked_by_power_or_greater(3),
        );

        let small_blocker = make_creature("Small", 2, 2);
        let equal_power_blocker = make_creature("Equal", 3, 3);
        let big_blocker = make_creature("Big", 4, 4);

        assert!(can_block(&attacker, &small_blocker, &game));
        assert!(!can_block(&attacker, &equal_power_blocker, &game));
        assert!(!can_block(&attacker, &big_blocker, &game));
    }

    #[test]
    fn test_cant_be_blocked_by_creatures_with_lower_power_than_source() {
        let game = test_game_state();
        let mut attacker = make_creature("Wandering Wolf", 2, 1);
        add_ability(
            &mut attacker,
            StaticAbility::cant_be_blocked_by_lower_power_than_source(),
        );

        let small_blocker = make_creature("Small", 1, 1);
        let equal_power_blocker = make_creature("Equal", 2, 2);
        let big_blocker = make_creature("Big", 3, 3);

        assert!(!can_block(&attacker, &small_blocker, &game));
        assert!(can_block(&attacker, &equal_power_blocker, &game));
        assert!(can_block(&attacker, &big_blocker, &game));
    }

    #[test]
    fn test_shadow_only_blocks_shadow() {
        let game = test_game_state();
        let mut shadow_attacker = make_creature("Shadow Attacker", 2, 2);
        add_ability(&mut shadow_attacker, StaticAbility::shadow());

        let normal_blocker = make_creature("Normal", 2, 2);
        let mut shadow_blocker = make_creature("Shadow Blocker", 2, 2);
        add_ability(&mut shadow_blocker, StaticAbility::shadow());

        // Normal can't block shadow
        assert!(!can_block(&shadow_attacker, &normal_blocker, &game));

        // Shadow can block shadow
        assert!(can_block(&shadow_attacker, &shadow_blocker, &game));

        // Shadow can't block normal
        let normal_attacker = make_creature("Normal Attacker", 2, 2);
        assert!(!can_block(&normal_attacker, &shadow_blocker, &game));
    }

    #[test]
    fn typed_no_shadow_permission_ignores_only_the_attackers_shadow() {
        let game = test_game_state();
        let mut shadow_attacker = make_creature("Shadow Attacker", 2, 2);
        add_ability(&mut shadow_attacker, StaticAbility::shadow());

        let mut permitted_blocker = make_creature("Permitted Blocker", 2, 2);
        add_ability(
            &mut permitted_blocker,
            StaticAbility::can_block_as_though_no_shadow(),
        );
        assert!(can_block(&shadow_attacker, &permitted_blocker, &game));

        let normal_attacker = make_creature("Normal Attacker", 2, 2);
        let mut shadow_blocker = make_creature("Shadow Blocker", 2, 2);
        add_ability(&mut shadow_blocker, StaticAbility::shadow());
        add_ability(
            &mut shadow_blocker,
            StaticAbility::can_block_as_though_no_shadow(),
        );
        assert!(
            !can_block(&normal_attacker, &shadow_blocker, &game),
            "the permission does not erase shadow from the blocker itself"
        );
        assert!(!can_block(&shadow_attacker, &shadow_blocker, &game));
    }

    #[test]
    fn test_fear_blocked_by_artifact_or_black() {
        let game = test_game_state();
        let mut fear_attacker = make_creature("Fear", 2, 2);
        add_ability(&mut fear_attacker, StaticAbility::fear());

        // White creature can't block
        let mut white_blocker = make_creature("White", 2, 2);
        white_blocker.color_override = Some(ColorSet::WHITE);
        assert!(!can_block(&fear_attacker, &white_blocker, &game));

        // Black creature can block
        let mut black_blocker = make_creature("Black", 2, 2);
        black_blocker.color_override = Some(ColorSet::BLACK);
        assert!(can_block(&fear_attacker, &black_blocker, &game));

        // Artifact creature can block
        let mut artifact_blocker = make_creature("Artifact", 2, 2);
        artifact_blocker.card_types.push(CardType::Artifact);
        assert!(can_block(&fear_attacker, &artifact_blocker, &game));
    }

    #[test]
    fn test_intimidate_blocked_by_artifact_or_same_color() {
        let game = test_game_state();
        let mut intimidate_attacker = make_creature("Intimidate", 2, 2);
        add_ability(&mut intimidate_attacker, StaticAbility::intimidate());
        intimidate_attacker.color_override = Some(ColorSet::RED);

        // Blue creature can't block red intimidate
        let mut blue_blocker = make_creature("Blue", 2, 2);
        blue_blocker.color_override = Some(ColorSet::BLUE);
        assert!(!can_block(&intimidate_attacker, &blue_blocker, &game));

        // Red creature can block red intimidate
        let mut red_blocker = make_creature("Red", 2, 2);
        red_blocker.color_override = Some(ColorSet::RED);
        assert!(can_block(&intimidate_attacker, &red_blocker, &game));

        // Artifact creature can block
        let mut artifact_blocker = make_creature("Artifact", 2, 2);
        artifact_blocker.card_types.push(CardType::Artifact);
        assert!(can_block(&intimidate_attacker, &artifact_blocker, &game));
    }

    #[test]
    fn test_skulk_cant_be_blocked_by_greater_power() {
        let game = test_game_state();
        let mut skulk_attacker = make_creature("Skulker", 2, 2);
        add_ability(&mut skulk_attacker, StaticAbility::skulk());

        let equal_power_blocker = make_creature("Equal", 2, 2);
        let smaller_blocker = make_creature("Small", 1, 1);
        let larger_blocker = make_creature("Large", 3, 3);

        assert!(can_block(&skulk_attacker, &equal_power_blocker, &game));
        assert!(can_block(&skulk_attacker, &smaller_blocker, &game));
        assert!(!can_block(&skulk_attacker, &larger_blocker, &game));
    }

    #[test]
    fn test_ring_bearer_cant_be_blocked_by_greater_power() {
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let mut game = test_game_state();

        let mut ring_bearer = make_creature("Bearer", 2, 2);
        ring_bearer.owner = alice;
        ring_bearer.initial_controller = alice;

        let mut equal_power_blocker = make_creature("Equal", 2, 2);
        equal_power_blocker.owner = bob;
        equal_power_blocker.initial_controller = bob;

        let mut larger_blocker = make_creature("Large", 3, 3);
        larger_blocker.owner = bob;
        larger_blocker.initial_controller = bob;

        game.add_object(ring_bearer.clone());
        game.add_object(equal_power_blocker.clone());
        game.add_object(larger_blocker.clone());
        game.increment_ring_temptations(alice);
        game.set_ring_bearer(alice, ring_bearer.id);

        assert!(can_block(&ring_bearer, &equal_power_blocker, &game));
        assert!(!can_block(&ring_bearer, &larger_blocker, &game));
    }

    #[test]
    fn test_cant_be_blocked_when_defending_player_controls_required_card_type() {
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let mut attacker = make_creature("Beebles", 2, 2);
        attacker.id = ObjectId::from_raw(10);
        attacker.owner = alice;
        attacker.initial_controller = alice;
        add_ability(
            &mut attacker,
            StaticAbility::cant_be_blocked_as_long_as_defending_player_controls_card_type(
                CardType::Artifact,
            ),
        );

        let mut blocker = make_creature("Blocker", 2, 2);
        blocker.id = ObjectId::from_raw(11);
        blocker.owner = bob;
        blocker.initial_controller = bob;

        let mut game_without_artifact = test_game_state();
        game_without_artifact.add_object(attacker.clone());
        game_without_artifact.add_object(blocker.clone());
        assert!(
            can_block(&attacker, &blocker, &game_without_artifact),
            "blocker should block when defending player controls no artifact"
        );

        let mut artifact = make_creature("Relic", 0, 1);
        artifact.id = ObjectId::from_raw(12);
        artifact.owner = bob;
        artifact.initial_controller = bob;
        artifact.card_types.push(CardType::Artifact);

        let mut game_with_artifact = test_game_state();
        game_with_artifact.add_object(attacker.clone());
        game_with_artifact.add_object(blocker.clone());
        game_with_artifact.add_object(artifact);
        assert!(
            !can_block(&attacker, &blocker, &game_with_artifact),
            "blocker should fail when defending player controls an artifact"
        );
    }

    #[test]
    fn test_cant_be_blocked_when_defending_player_controls_required_card_type_conjunction() {
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let mut attacker = make_creature("Tanglewalker", 2, 2);
        attacker.id = ObjectId::from_raw(110);
        attacker.owner = alice;
        attacker.initial_controller = alice;
        add_ability(
            &mut attacker,
            StaticAbility::cant_be_blocked_as_long_as_defending_player_controls_card_types(vec![
                CardType::Artifact,
                CardType::Land,
            ]),
        );

        let mut blocker = make_creature("Blocker", 2, 2);
        blocker.id = ObjectId::from_raw(111);
        blocker.owner = bob;
        blocker.initial_controller = bob;

        let mut game_with_only_artifact = test_game_state();
        let mut artifact_only = make_creature("Relic", 0, 1);
        artifact_only.id = ObjectId::from_raw(112);
        artifact_only.owner = bob;
        artifact_only.initial_controller = bob;
        artifact_only.card_types = vec![CardType::Artifact].into();
        game_with_only_artifact.add_object(attacker.clone());
        game_with_only_artifact.add_object(blocker.clone());
        game_with_only_artifact.add_object(artifact_only);
        assert!(
            can_block(&attacker, &blocker, &game_with_only_artifact),
            "blocker should still block when defending player controls only an artifact"
        );

        let mut game_with_only_land = test_game_state();
        let mut land_only = make_creature("Field", 0, 1);
        land_only.id = ObjectId::from_raw(113);
        land_only.owner = bob;
        land_only.initial_controller = bob;
        land_only.card_types = vec![CardType::Land].into();
        game_with_only_land.add_object(attacker.clone());
        game_with_only_land.add_object(blocker.clone());
        game_with_only_land.add_object(land_only);
        assert!(
            can_block(&attacker, &blocker, &game_with_only_land),
            "blocker should still block when defending player controls only a land"
        );

        let mut game_with_artifact_land = test_game_state();
        let mut artifact_land = make_creature("Seat of Synod", 0, 1);
        artifact_land.id = ObjectId::from_raw(114);
        artifact_land.owner = bob;
        artifact_land.initial_controller = bob;
        artifact_land.card_types = vec![CardType::Artifact, CardType::Land].into();
        game_with_artifact_land.add_object(attacker);
        game_with_artifact_land.add_object(blocker);
        game_with_artifact_land.add_object(artifact_land);
        assert!(
            !can_block(
                &game_with_artifact_land
                    .object(ObjectId::from_raw(110))
                    .expect("attacker should exist")
                    .clone(),
                &game_with_artifact_land
                    .object(ObjectId::from_raw(111))
                    .expect("blocker should exist")
                    .clone(),
                &game_with_artifact_land
            ),
            "blocker should fail only when defending player controls an artifact land permanent"
        );
    }

    #[test]
    fn test_cant_block_specific_attacker_restriction() {
        let mut game = test_game_state();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let mut attacker = make_creature("Attacker", 2, 2);
        attacker.id = ObjectId::from_raw(20);
        attacker.owner = alice;
        attacker.initial_controller = alice;

        let mut other_attacker = make_creature("Other Attacker", 2, 2);
        other_attacker.id = ObjectId::from_raw(21);
        other_attacker.owner = alice;
        other_attacker.initial_controller = alice;

        let mut blocker = make_creature("Blocker", 2, 2);
        blocker.id = ObjectId::from_raw(22);
        blocker.owner = bob;
        blocker.initial_controller = bob;

        game.add_object(attacker.clone());
        game.add_object(other_attacker.clone());
        game.add_object(blocker.clone());
        game.refresh_continuous_state().unwrap();
        game.effect_store
            .cant_effects
            .cant_block_specific_attackers
            .entry(blocker.id)
            .or_default()
            .insert(attacker.id);

        assert!(
            !can_block(&attacker, &blocker, &game),
            "blocker should fail against restricted attacker"
        );
        assert!(
            can_block(&other_attacker, &blocker, &game),
            "blocker should still block other attackers"
        );
    }

    #[test]
    fn test_unblockable() {
        let game = test_game_state();
        let mut unblockable = make_creature("Unblockable", 2, 2);
        add_ability(&mut unblockable, StaticAbility::unblockable());

        let blocker = make_creature("Blocker", 2, 2);
        assert!(!can_block(&unblockable, &blocker, &game));
    }

    #[test]
    fn test_live_cant_be_blocked_restriction() {
        let mut game = test_game_state();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let mut attacker = make_creature("Attacker", 2, 2);
        attacker.owner = alice;
        attacker.initial_controller = alice;

        let mut blocker = make_creature("Blocker", 2, 2);
        blocker.owner = bob;
        blocker.initial_controller = bob;

        game.add_object(attacker.clone());
        game.add_object(blocker.clone());
        game.refresh_continuous_state().unwrap();
        game.effect_store
            .cant_effects
            .add_cant_be_blocked(attacker.id);

        assert!(
            !can_block(&attacker, &blocker, &game),
            "blocker should not be able to block when the game marks the attacker as unblockable"
        );
    }

    #[test]
    fn conditional_be_blocked_checks_each_attackers_actual_defender() {
        use crate::combat_state::{AttackTarget, AttackerInfo, CombatState};
        use crate::effect::{Restriction, Value, ValueComparisonOperator};
        use crate::target::ObjectFilter;

        let mut game = GameState::new(
            vec!["Alice".to_string(), "Bob".to_string(), "Carol".to_string()],
            20,
        );
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let carol = PlayerId::from_index(2);
        let mut defender_creatures = ObjectFilter::creature();
        defender_creatures.controller = Some(PlayerFilter::Defending);
        let condition = crate::ConditionExpr::Not(Box::new(
            crate::ConditionExpr::ValueComparison {
                left: Value::GreatestSharedCreatureTypeCount(defender_creatures),
                operator: ValueComparisonOperator::GreaterThanOrEqual,
                right: Value::Fixed(3),
            },
        ));

        let make_attacker = |name: &str| {
            let mut attacker = make_creature(name, 2, 2);
            attacker.owner = alice;
            attacker.initial_controller = alice;
            add_ability(
                &mut attacker,
                StaticAbility::restriction(
                    Restriction::be_blocked(ObjectFilter::source()),
                    "This creature can't be blocked".to_string(),
                )
                .with_condition(condition.clone())
                .expect("rule restriction accepts a condition"),
            );
            attacker
        };
        let against_bob = make_attacker("Against Bob");
        let against_carol = make_attacker("Against Carol");
        game.add_object(against_bob.clone());
        game.add_object(against_carol.clone());

        // Three creatures total do not satisfy "share a creature type".
        let mut bob_blocker = None;
        for subtype in [Subtype::Goblin, Subtype::Elf, Subtype::Human] {
            let mut creature = make_creature("Bob's creature", 1, 1);
            creature.owner = bob;
            creature.initial_controller = bob;
            creature.subtypes = vec![subtype].into();
            bob_blocker.get_or_insert(creature.id);
            game.add_object(creature);
        }
        // Carol's three creatures do share a creature type.
        let mut carol_blocker = None;
        for _ in 0..3 {
            let mut creature = make_creature("Carol's creature", 1, 1);
            creature.owner = carol;
            creature.initial_controller = carol;
            creature.subtypes = vec![Subtype::Goblin].into();
            carol_blocker.get_or_insert(creature.id);
            game.add_object(creature);
        }
        game.combat = Some(CombatState {
            attackers: vec![
                AttackerInfo {
                    creature: against_bob.id,
                    target: AttackTarget::Player(bob),
                },
                AttackerInfo {
                    creature: against_carol.id,
                    target: AttackTarget::Player(carol),
                },
            ],
            ..Default::default()
        });
        game.refresh_continuous_state().expect("static restrictions refresh");

        // Deliberately pass the other defender as fallback: combat targets
        // determine the defending player when attackers split in multiplayer.
        assert!(!game.can_be_blocked_by_defender(against_bob.id, carol));
        assert!(game.can_be_blocked_by_defender(against_carol.id, bob));
        let bob_blocker = game.object(bob_blocker.unwrap()).unwrap().clone();
        let carol_blocker = game.object(carol_blocker.unwrap()).unwrap().clone();
        assert!(!can_block(&against_bob, &bob_blocker, &game));
        assert!(can_block(&against_carol, &carol_blocker, &game));
    }

    #[test]
    fn test_menace_minimum_blockers() {
        let normal = make_creature("Normal", 2, 2);
        assert_eq!(minimum_blockers(&normal), 1);

        let mut menace = make_creature("Menace", 2, 2);
        add_ability(&mut menace, StaticAbility::menace());
        assert_eq!(minimum_blockers(&menace), 2);
    }

    #[test]
    fn test_cant_attack_unless_defending_player_controls_island() {
        let mut game = test_game_state();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let mut attacker = make_creature("Serpent", 5, 5);
        attacker.owner = alice;
        attacker.initial_controller = alice;
        add_ability(
            &mut attacker,
            StaticAbility::cant_attack_unless_defending_player_controls_land_subtype(
                crate::types::Subtype::Island,
            ),
        );

        // The defender gate resolves the attacker through the game state.
        game.add_object(attacker.clone());

        // Bob controls no Island yet.
        assert!(!can_attack_defending_player(&attacker, bob, &game));

        // Add an Island under Bob's control.
        let mut island = make_creature("Island", 0, 0);
        island.id = ObjectId::from_raw(99);
        island.owner = bob;
        island.initial_controller = bob;
        island.card_types = vec![CardType::Land].into();
        island.subtypes = vec![crate::types::Subtype::Island].into();
        game.add_object(island);

        assert!(can_attack_defending_player(&attacker, bob, &game));
        let island_id = ObjectId::from_raw(99);
        assert_eq!(game.object(island_id).unwrap().owner, bob);
        assert_eq!(game.current_controller(island_id), Some(bob));
        let effect = game.effect_store.continuous_effects.add_effect(
            crate::continuous::ContinuousEffect::gain_control(island_id, alice, island_id, alice),
        );
        game.refresh_continuous_state()
            .expect("Island control change completes");
        assert_eq!(game.object(island_id).unwrap().owner, bob);
        assert_eq!(game.current_controller(island_id), Some(alice));
        assert!(!can_attack_defending_player(&attacker, bob, &game));
        game.effect_store.continuous_effects.remove_effect(effect);
        game.refresh_continuous_state()
            .expect("Island control restores");
        assert!(can_attack_defending_player(&attacker, bob, &game));
    }

    #[test]
    fn test_cant_attack_unless_defending_player_is_poisoned() {
        let mut game = test_game_state();
        let bob = PlayerId::from_index(1);

        let mut attacker = make_creature("Poison Seeker", 3, 2);
        add_ability(
            &mut attacker,
            StaticAbility::cant_attack_unless_condition(
                crate::static_abilities::CantAttackUnlessConditionSpec::DefendingPlayerCondition(
                    crate::static_abilities::DefendingPlayerAttackCondition::IsPoisoned,
                ),
                "Can't attack unless defending player is poisoned",
            ),
        );

        game.add_object(attacker.clone());
        assert!(!can_attack_defending_player(&attacker, bob, &game));
        game.player_mut(bob)
            .expect("defending player should exist")
            .add_poison(1);
        assert!(can_attack_defending_player(&attacker, bob, &game));
    }

    #[test]
    fn test_cant_attack_unless_defending_player_is_the_monarch() {
        let mut game = test_game_state();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let mut attacker = make_creature("Crown-Hunter Hireling Variant", 4, 4);
        add_ability(
            &mut attacker,
            StaticAbility::cant_attack_unless_condition(
                crate::static_abilities::CantAttackUnlessConditionSpec::DefendingPlayerCondition(
                    crate::static_abilities::DefendingPlayerAttackCondition::IsMonarch,
                ),
                "Can't attack unless defending player is the monarch",
            ),
        );

        game.add_object(attacker.clone());
        game.set_monarch(None)
            .expect("checked designation/departure fixture");
        assert!(!can_attack_defending_player(&attacker, bob, &game));

        game.set_monarch(Some(alice))
            .expect("checked designation/departure fixture");
        assert!(!can_attack_defending_player(&attacker, bob, &game));

        game.set_monarch(Some(bob))
            .expect("checked designation/departure fixture");
        assert!(can_attack_defending_player(&attacker, bob, &game));
    }

    #[test]
    fn test_defender_cant_attack() {
        let mut game = test_game_state();
        let mut defender = make_creature("Defender", 0, 4);
        add_ability(&mut defender, StaticAbility::defender());
        game.add_object(defender.clone());
        assert!(!can_attack(&defender, &game));

        // With "can attack as though no defender"
        add_ability(
            &mut defender,
            StaticAbility::can_attack_as_though_no_defender(),
        );
        *game.object_mut(defender.id).unwrap() = defender.clone();
        assert!(can_attack(&defender, &game));
    }

    #[test]
    fn test_summoning_sickness() {
        let mut game = test_game_state();
        let creature = make_creature("New", 2, 2);
        game.add_object(creature.clone());
        game.set_summoning_sick(creature.id);
        assert!(!can_attack(&creature, &game));

        // With haste - add ability to creature
        let mut creature_with_haste = make_creature("New", 2, 2);
        add_ability(&mut creature_with_haste, StaticAbility::haste());
        game.add_object(creature_with_haste.clone());
        game.set_summoning_sick(creature_with_haste.id);
        assert!(can_attack(&creature_with_haste, &game));
    }

    #[test]
    fn test_must_attack() {
        let normal = make_creature("Normal", 2, 2);
        assert!(!must_attack(&normal));

        let mut must = make_creature("Must Attack", 2, 2);
        add_ability(&mut must, StaticAbility::must_attack());
        assert!(must_attack(&must));
    }

    #[test]
    fn test_first_strike_damage_steps() {
        let normal = make_creature("Normal", 2, 2);
        assert!(!deals_first_strike_damage(&normal));
        assert!(deals_regular_combat_damage(&normal));

        let mut first_strike = make_creature("First Strike", 2, 2);
        add_ability(&mut first_strike, StaticAbility::first_strike());
        assert!(deals_first_strike_damage(&first_strike));
        assert!(!deals_regular_combat_damage(&first_strike));

        let mut double_strike = make_creature("Double Strike", 2, 2);
        add_ability(&mut double_strike, StaticAbility::double_strike());
        assert!(deals_first_strike_damage(&double_strike));
        assert!(deals_regular_combat_damage(&double_strike));
    }

    #[test]
    fn test_protection_from_color_blocks() {
        let mut game = test_game_state();
        let mut protected = make_creature("Protected", 2, 2);
        protected
            .abilities_mut()
            .push(Ability::static_ability(StaticAbility::protection(
                ProtectionFrom::Color(ColorSet::RED),
            )));

        let mut red_blocker = make_creature("Red", 2, 2);
        red_blocker.color_override = Some(ColorSet::RED);

        let mut blue_blocker = make_creature("Blue", 2, 2);
        blue_blocker.color_override = Some(ColorSet::BLUE);

        game.add_object(protected.clone());
        game.add_object(red_blocker.clone());
        game.add_object(blue_blocker.clone());

        // Red can't block protection from red
        assert!(!can_block(&protected, &red_blocker, &game));

        // Blue can block protection from red
        assert!(can_block(&protected, &blue_blocker, &game));
    }

    #[test]
    fn rebbec_architect_of_ascension_mana_value_protection_blocks_only_matching_values_you_control()
    {
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let mut attacker = make_creature("Rebbec-protected artifact creature", 2, 2);
        attacker.id = ObjectId::from_raw(2100);
        attacker.owner = alice;
        attacker.initial_controller = alice;
        attacker.card_types.push(CardType::Artifact);
        set_mana_value(&mut attacker, 2);
        add_ability(
            &mut attacker,
            StaticAbility::protection(ProtectionFrom::EachManaValueAmong(
                crate::target::ObjectFilter::artifact().controlled_by(PlayerFilter::You),
            )),
        );

        let mut matching_blocker = make_creature("Matching Mana Value Blocker", 2, 2);
        matching_blocker.id = ObjectId::from_raw(2101);
        matching_blocker.owner = bob;
        matching_blocker.initial_controller = bob;
        set_mana_value(&mut matching_blocker, 2);

        let mut nonmatching_blocker = make_creature("Different Mana Value Blocker", 3, 3);
        nonmatching_blocker.id = ObjectId::from_raw(2102);
        nonmatching_blocker.owner = bob;
        nonmatching_blocker.initial_controller = bob;
        set_mana_value(&mut nonmatching_blocker, 3);

        let mut opponents_artifact_with_nonmatching_value =
            make_creature("Opponent Artifact With Mana Value Three", 0, 1);
        opponents_artifact_with_nonmatching_value.id = ObjectId::from_raw(2103);
        opponents_artifact_with_nonmatching_value.owner = bob;
        opponents_artifact_with_nonmatching_value.initial_controller = bob;
        opponents_artifact_with_nonmatching_value
            .card_types
            .push(CardType::Artifact);
        set_mana_value(&mut opponents_artifact_with_nonmatching_value, 3);

        let mut game = test_game_state();
        game.add_object(attacker.clone());
        game.add_object(matching_blocker.clone());
        game.add_object(nonmatching_blocker.clone());
        game.add_object(opponents_artifact_with_nonmatching_value);

        assert!(
            !can_block(&attacker, &matching_blocker, &game),
            "Rebbec, Architect of Ascension should stop blockers whose mana value is among artifacts the attacker controller controls"
        );
        assert!(
            can_block(&attacker, &nonmatching_blocker, &game),
            "Rebbec, Architect of Ascension should not count artifacts controlled by the defending player for the attacker's mana-value set"
        );
        let artifact = ObjectId::from_raw(2103);
        assert_eq!(game.object(artifact).unwrap().owner, bob);
        assert_eq!(game.current_controller(artifact), Some(bob));
        let effect = game.effect_store.continuous_effects.add_effect(
            crate::continuous::ContinuousEffect::gain_control(artifact, alice, artifact, alice),
        );
        game.refresh_continuous_state()
            .expect("artifact control change completes");
        assert_eq!(game.object(artifact).unwrap().owner, bob);
        assert_eq!(game.current_controller(artifact), Some(alice));
        assert!(
            !can_block(&attacker, &nonmatching_blocker, &game),
            "newly controlled artifact contributes its mana value despite Bob's ownership"
        );
        game.effect_store.continuous_effects.remove_effect(effect);
        game.refresh_continuous_state()
            .expect("artifact control restores");
        assert!(can_block(&attacker, &nonmatching_blocker, &game));
    }

    #[test]
    fn test_cant_block_ability() {
        let game = test_game_state();
        let attacker = make_creature("Attacker", 2, 2);
        let mut cant_block = make_creature("Can't Block", 2, 2);
        add_ability(&mut cant_block, StaticAbility::cant_block());

        assert!(!can_block(&attacker, &cant_block, &game));
    }

    #[test]
    fn test_any_landwalk_checks_for_any_land() {
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let mut attacker = make_creature("Pathwalker", 2, 2);
        attacker.owner = alice;
        attacker.initial_controller = alice;
        add_ability(&mut attacker, StaticAbility::any_landwalk());

        let mut blocker = make_creature("Blocker", 2, 2);
        blocker.owner = bob;
        blocker.initial_controller = bob;

        let mut game = test_game_state();
        game.add_object(attacker.clone());
        game.add_object(blocker.clone());
        assert!(can_block(&attacker, &blocker, &game));

        let mut land = make_creature("Plains", 0, 1);
        land.owner = bob;
        land.initial_controller = bob;
        land.card_types = vec![CardType::Land].into();
        land.subtypes = vec![crate::types::Subtype::Plains].into();
        game.add_object(land);

        assert!(!can_block(&attacker, &blocker, &game));
    }

    #[test]
    fn test_nonbasic_landwalk_requires_nonbasic_land() {
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let mut attacker = make_creature("Boots Walker", 2, 2);
        attacker.owner = alice;
        attacker.initial_controller = alice;
        add_ability(&mut attacker, StaticAbility::nonbasic_landwalk());

        let mut blocker = make_creature("Blocker", 2, 2);
        blocker.owner = bob;
        blocker.initial_controller = bob;

        let mut basic_land = make_creature("Forest", 0, 1);
        basic_land.owner = bob;
        basic_land.initial_controller = bob;
        basic_land.card_types = vec![CardType::Land].into();
        basic_land.subtypes = vec![crate::types::Subtype::Forest].into();
        basic_land.supertypes = vec![Supertype::Basic].into();

        let mut nonbasic_land = make_creature("Maze", 0, 1);
        nonbasic_land.owner = bob;
        nonbasic_land.initial_controller = bob;
        nonbasic_land.card_types = vec![CardType::Land].into();
        nonbasic_land.subtypes = vec![crate::types::Subtype::Desert].into();

        let mut game = test_game_state();
        game.add_object(attacker.clone());
        game.add_object(blocker.clone());
        game.add_object(basic_land);
        assert!(can_block(&attacker, &blocker, &game));

        game.add_object(nonbasic_land);
        assert!(!can_block(&attacker, &blocker, &game));
    }

    #[test]
    fn test_nonbasic_landwalk_uses_current_basic_supertype() {
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let mut attacker = make_creature("Boots Walker", 2, 2);
        attacker.owner = alice;
        attacker.initial_controller = alice;
        add_ability(&mut attacker, StaticAbility::nonbasic_landwalk());

        let mut blocker = make_creature("Blocker", 2, 2);
        blocker.owner = bob;
        blocker.initial_controller = bob;

        let mut land = make_creature("Maze", 0, 1);
        land.owner = bob;
        land.initial_controller = bob;
        land.card_types = vec![CardType::Land].into();
        land.subtypes = vec![crate::types::Subtype::Desert].into();
        let land_id = land.id;

        let mut game = test_game_state();
        game.add_object(attacker.clone());
        game.add_object(blocker.clone());
        game.add_object(land);
        assert!(!can_block(&attacker, &blocker, &game));

        game.effect_store.continuous_effects.add_effect(
            crate::continuous::ContinuousEffect::new(
                land_id,
                bob,
                crate::continuous::EffectTarget::Specific(land_id),
                crate::continuous::Modification::AddSupertypes(vec![Supertype::Basic]),
            )
            .until(crate::effect::Until::EndOfTurn),
        );

        assert!(
            can_block(&attacker, &blocker, &game),
            "a land made Basic by continuous effects should not enable nonbasic landwalk"
        );
    }

    #[test]
    fn test_snow_landwalk_requires_snow_land_of_matching_type() {
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let mut attacker = make_creature("Snow Scout", 2, 2);
        attacker.owner = alice;
        attacker.initial_controller = alice;
        add_ability(
            &mut attacker,
            StaticAbility::snow_landwalk(crate::types::Subtype::Forest),
        );

        let mut blocker = make_creature("Blocker", 2, 2);
        blocker.owner = bob;
        blocker.initial_controller = bob;

        let mut forest = make_creature("Forest", 0, 1);
        forest.owner = bob;
        forest.initial_controller = bob;
        forest.card_types = vec![CardType::Land].into();
        forest.subtypes = vec![crate::types::Subtype::Forest].into();

        let mut snow_forest = forest.clone();
        snow_forest.id = ObjectId::from_raw(5000);
        snow_forest.stable_id = StableId::from_raw(5000);
        snow_forest.supertypes = vec![Supertype::Snow].into();

        let mut game = test_game_state();
        game.add_object(attacker.clone());
        game.add_object(blocker.clone());
        game.add_object(forest);
        assert!(can_block(&attacker, &blocker, &game));

        game.add_object(snow_forest);
        assert!(!can_block(&attacker, &blocker, &game));
    }

    #[test]
    fn test_snow_landwalk_uses_current_snow_supertype() {
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let mut attacker = make_creature("Snow Scout", 2, 2);
        attacker.owner = alice;
        attacker.initial_controller = alice;
        add_ability(
            &mut attacker,
            StaticAbility::snow_landwalk(crate::types::Subtype::Forest),
        );

        let mut blocker = make_creature("Blocker", 2, 2);
        blocker.owner = bob;
        blocker.initial_controller = bob;

        let mut forest = make_creature("Forest", 0, 1);
        forest.owner = bob;
        forest.initial_controller = bob;
        forest.card_types = vec![CardType::Land].into();
        forest.subtypes = vec![crate::types::Subtype::Forest].into();
        let forest_id = forest.id;

        let mut game = test_game_state();
        game.add_object(attacker.clone());
        game.add_object(blocker.clone());
        game.add_object(forest);
        assert!(can_block(&attacker, &blocker, &game));

        game.effect_store.continuous_effects.add_effect(
            crate::continuous::ContinuousEffect::new(
                forest_id,
                bob,
                crate::continuous::EffectTarget::Specific(forest_id),
                crate::continuous::Modification::AddSupertypes(vec![Supertype::Snow]),
            )
            .until(crate::effect::Until::EndOfTurn),
        );

        assert!(
            !can_block(&attacker, &blocker, &game),
            "a Forest made Snow by continuous effects should enable snow landwalk"
        );
    }

    #[test]
    fn test_attached_chosen_landwalk_uses_source_choice() {
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let mut attacker = make_creature("Traveler", 2, 2);
        attacker.owner = alice;
        attacker.initial_controller = alice;

        let mut blocker = make_creature("Blocker", 2, 2);
        blocker.owner = bob;
        blocker.initial_controller = bob;

        let mut aura = make_creature("Traveler's Cloak", 0, 0);
        aura.owner = alice;
        aura.initial_controller = alice;
        aura.card_types = vec![CardType::Enchantment].into();
        aura.subtypes = vec![crate::types::Subtype::Aura].into();
        aura.attached_to = Some(crate::object::AttachmentTarget::Object(attacker.id));
        aura.abilities_mut().push(Ability::static_ability(
            StaticAbility::attached_chosen_landwalk_grant(
                "enchanted creature has landwalk of the chosen type".to_string(),
                false,
            ),
        ));

        let mut chosen_land = make_creature("Desert", 0, 1);
        chosen_land.owner = bob;
        chosen_land.initial_controller = bob;
        chosen_land.card_types = vec![CardType::Land].into();
        chosen_land.subtypes = vec![crate::types::Subtype::Desert].into();

        let mut game = test_game_state();
        let attacker_id = attacker.id;
        let blocker_id = blocker.id;
        let aura_id = aura.id;
        game.add_object(attacker);
        game.add_object(blocker);
        game.add_object(aura);
        game.add_object(chosen_land);
        game.set_chosen_land_type(aura_id, crate::types::Subtype::Desert);

        assert!(!can_block(
            game.object(attacker_id).expect("attacker should exist"),
            game.object(blocker_id).expect("blocker should exist"),
            &game,
        ));
    }

    #[test]
    fn test_quagmire_allows_blocking_swampwalk_creatures() {
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let mut attacker = make_creature("Bog Raider", 2, 2);
        attacker.owner = alice;
        attacker.initial_controller = alice;
        add_ability(
            &mut attacker,
            StaticAbility::landwalk(crate::types::Subtype::Swamp),
        );

        let mut blocker = make_creature("Blocker", 2, 2);
        blocker.owner = bob;
        blocker.initial_controller = bob;

        let mut swamp = make_creature("Swamp", 0, 1);
        swamp.owner = bob;
        swamp.initial_controller = bob;
        swamp.card_types = vec![CardType::Land].into();
        swamp.subtypes = vec![crate::types::Subtype::Swamp].into();

        let mut quagmire = make_creature("Quagmire", 0, 0);
        quagmire.owner = alice;
        quagmire.initial_controller = alice;
        quagmire.card_types = vec![CardType::Enchantment].into();
        quagmire
            .abilities_mut()
            .push(Ability::static_ability(StaticAbility::remove_ability(
                crate::filter::ObjectFilter::creature().with_ability_marker("swampwalk"),
                StaticAbility::landwalk(crate::types::Subtype::Swamp),
            )));

        let mut game = test_game_state();
        game.add_object(attacker.clone());
        game.add_object(blocker.clone());
        game.add_object(swamp);
        assert!(!can_block(&attacker, &blocker, &game));

        game.add_object(quagmire);
        assert!(can_block(&attacker, &blocker, &game));
    }

    #[test]
    fn test_quagmire_does_not_affect_non_swampwalk_attackers() {
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let mut attacker = make_creature("Vanilla Attacker", 2, 2);
        attacker.owner = alice;
        attacker.initial_controller = alice;

        let mut blocker = make_creature("Blocker", 2, 2);
        blocker.owner = bob;
        blocker.initial_controller = bob;

        let mut quagmire = make_creature("Quagmire", 0, 0);
        quagmire.owner = alice;
        quagmire.initial_controller = alice;
        quagmire.card_types = vec![CardType::Enchantment].into();
        quagmire
            .abilities_mut()
            .push(Ability::static_ability(StaticAbility::remove_ability(
                crate::filter::ObjectFilter::creature().with_ability_marker("swampwalk"),
                StaticAbility::landwalk(crate::types::Subtype::Swamp),
            )));

        let mut game = test_game_state();
        game.add_object(attacker.clone());
        game.add_object(blocker.clone());
        game.add_object(quagmire);

        assert!(can_block(&attacker, &blocker, &game));
    }
}
