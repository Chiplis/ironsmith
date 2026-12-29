//! Grant Registry for tracking granted effects.
//!
//! This module provides a unified system for tracking effects granted to cards:
//! - Alternative casting costs (flashback, escape, etc.)
//! - Abilities granted to cards in non-battlefield zones (flash, cycling, etc.)
//!
//! Effects can be granted by:
//! - One-shot effects with duration (e.g., Snapcaster Mage grants flashback until end of turn)
//! - Static abilities (e.g., Underworld Breach grants escape while on battlefield)

use crate::alternative_cast::AlternativeCastingMethod;
use crate::filter::{ObjectFilterExt as _, PlayerFilterExt as _};
use crate::grant::{
    DerivedAlternativeCast, DerivedAlternativeCastRuntimeExt, GrantUsageLimit, Grantable,
};
use crate::ids::{ObjectId, PlayerId, StableId};
use crate::object::CounterType;
use crate::object_query::for_each_candidate_id_for_zone;
use crate::static_abilities::StaticAbility;
use crate::target::ObjectFilter;
use crate::zone::Zone;

/// How a grant was created, determining when it expires.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(
    feature = "serialization",
    derive(serde::Serialize, serde::Deserialize)
)]
pub enum GrantSource {
    /// From a one-shot effect with a duration.
    /// The grant expires at end of turn (or other specified time).
    Effect {
        /// The object that created this grant (for tracking/display).
        source_id: ObjectId,
        /// Turn number when this grant expires (at end of that turn).
        expires_end_of_turn: u32,
    },
    /// From a one-shot effect whose duration is measured through the end of a
    /// particular player's next turn. The numeric boundary is retained for
    /// ordinary cleanup, while the player identity lets CR 800.4m clamp the
    /// duration if that player leaves before the turn can happen.
    ///
    /// The boundary is re-evaluated at every turn start (see
    /// `expire_at_turn_start`): "your next turn" is whichever turn that player
    /// actually takes next, including extra turns created after the grant.
    EffectUntilPlayerNextTurnEnd {
        source_id: ObjectId,
        duration_player: PlayerId,
        expires_end_of_turn: u32,
        /// Set once CR 800.4m clamped the boundary because the player left.
        departure_clamped: bool,
        /// "During your next turn": the grant is usable only during the
        /// boundary turn itself (once `duration_player` is taking it), never
        /// during the turns before it.
        #[cfg_attr(feature = "serialization", serde(default))]
        during_only: bool,
        /// "Until end of combat on your next turn" (Brazen Cannonade): on the
        /// boundary turn the grant ends once that turn's combat phase is over.
        #[cfg_attr(feature = "serialization", serde(default))]
        until_end_of_combat: bool,
    },
    /// From a one-shot effect that lasts "until your next end step": until
    /// the end step of the next turn `duration_player` controls begins. When
    /// granted during that player's turn before its end step, this turn's end
    /// step ends it.
    EffectUntilPlayerNextEndStep {
        source_id: ObjectId,
        duration_player: PlayerId,
        /// The turn whose end step ends the grant, once known.
        #[cfg_attr(
            feature = "serialization",
            serde(deserialize_with = "deserialize_present_permission_reference")
        )]
        final_turn: Option<u32>,
        /// CR 800.4m boundary if the duration player left the game.
        #[cfg_attr(
            feature = "serialization",
            serde(deserialize_with = "deserialize_present_permission_reference")
        )]
        departure_boundary: Option<u32>,
    },
    EffectUntilPlayerNextTurnStart {
        source_id: ObjectId,
        duration_player: PlayerId,
        created_turn: u32,
        #[cfg_attr(
            feature = "serialization",
            serde(deserialize_with = "deserialize_present_permission_reference")
        )]
        departure_boundary: Option<u32>,
    },
    /// From a resolving effect that lasts until the same source object next
    /// successfully exiles a card.
    EffectUntilSourceExilesAnother {
        source_id: ObjectId,
        exile_revision: u64,
    },
    /// From a resolving effect that lasts while the source remains controlled by a player.
    EffectWhileControlled {
        source_id: ObjectId,
        controller: PlayerId,
    },
    /// From a resolving effect that lasts until end of turn only while a
    /// particular physical card remains on top of a player's library.
    EffectWhileStableCardOnTopOfLibrary {
        source_id: ObjectId,
        expires_end_of_turn: u32,
        stable_id: StableId,
        player: PlayerId,
        library_top_revision: u64,
    },
    /// A persistent zone grant whose permission is active only during turns
    /// in which the specified counter was put on its source object.
    EffectDuringTurnsCounterPutOnSource {
        source_id: ObjectId,
        counter_type: CounterType,
    },
    /// A persistent zone grant whose permission is active only during turns
    /// in which `player` attacked with at least `minimum` distinct creatures
    /// matching `filter` ("During any turn you attacked with a Rogue, you may
    /// cast that card"). The filter is read with `source_id` as its source.
    EffectDuringTurnsAttackedWith {
        source_id: ObjectId,
        player: PlayerId,
        filter: ObjectFilter,
        minimum: u32,
    },
    /// A persistent zone grant whose permission is active only while
    /// `player` has already cast another spell this turn ("You may cast this
    /// card from exile as long as you've cast another spell this turn").
    EffectDuringTurnsCastAnotherSpell {
        source_id: ObjectId,
        player: PlayerId,
    },
    /// A persistent zone grant whose permission is usable only while
    /// `player` controls a permanent matching `filter` ("For as long as they
    /// remain exiled, you may play them if you control a Wizard"). The filter
    /// is read with `player` as "you" and `source_id` as its source.
    EffectWhilePlayerControls {
        #[cfg_attr(feature = "serialization", serde(default))]
        expires_when_false: bool,
        source_id: ObjectId,
        player: PlayerId,
        filter: ObjectFilter,
    },
    /// From a static ability on a permanent.
    /// The grant exists only while the source is on the battlefield.
    StaticAbility {
        /// The permanent providing this grant.
        source_id: ObjectId,
    },
    /// Appended: an effect-owned permission; control and ability loss do not
    /// change its beneficiary. Phasing permanently expires it (CR 702.26f).
    EffectWhileSourceOnBattlefield { source_id: ObjectId },
}

impl GrantSource {
    pub fn until_player_next_turn_start(
        source_id: ObjectId,
        duration_player: PlayerId,
        created_turn: u32,
    ) -> Self {
        Self::EffectUntilPlayerNextTurnStart {
            source_id,
            duration_player,
            created_turn,
            departure_boundary: None,
        }
    }

    /// Create a grant sourced from a resolving effect that lasts through end of turn.
    pub fn until_end_of_turn(source_id: ObjectId, turn: u32) -> Self {
        GrantSource::Effect {
            source_id,
            expires_end_of_turn: turn,
        }
    }

    /// Create a grant that lasts through the end of `duration_player`'s next turn.
    pub fn until_player_next_turn_end(
        source_id: ObjectId,
        duration_player: PlayerId,
        turn: u32,
    ) -> Self {
        GrantSource::EffectUntilPlayerNextTurnEnd {
            source_id,
            duration_player,
            expires_end_of_turn: turn,
            departure_clamped: false,
            during_only: false,
            until_end_of_combat: false,
        }
    }

    /// Create a grant usable only during `duration_player`'s next turn
    /// ("During your next turn, you may play that card"). `turn` is the
    /// predicted turn number; `expire_at_turn_start` re-targets it to the
    /// turn the player actually takes next.
    pub fn during_player_next_turn(
        source_id: ObjectId,
        duration_player: PlayerId,
        turn: u32,
    ) -> Self {
        GrantSource::EffectUntilPlayerNextTurnEnd {
            source_id,
            duration_player,
            expires_end_of_turn: turn,
            departure_clamped: false,
            during_only: true,
            until_end_of_combat: false,
        }
    }

    /// Create a grant that lasts until end of combat on `duration_player`'s
    /// next turn ("Until end of combat on your next turn, you may play that
    /// card"). `turn` is the predicted turn number; `expire_at_turn_start`
    /// re-targets it to the turn the player actually takes next.
    pub fn until_end_of_combat_on_player_next_turn(
        source_id: ObjectId,
        duration_player: PlayerId,
        turn: u32,
    ) -> Self {
        GrantSource::EffectUntilPlayerNextTurnEnd {
            source_id,
            duration_player,
            expires_end_of_turn: turn,
            departure_clamped: false,
            during_only: false,
            until_end_of_combat: true,
        }
    }

    /// Create a grant that lasts until `duration_player`'s next end step
    /// begins.
    pub fn until_player_next_end_step(
        source_id: ObjectId,
        duration_player: PlayerId,
        game: &crate::game_state::GameState,
    ) -> Self {
        let before_end_step_of_own_turn = game.turn_players().contains(&duration_player)
            && !matches!(
                game.turn.step,
                Some(crate::game_state::Step::End | crate::game_state::Step::Cleanup)
            );
        GrantSource::EffectUntilPlayerNextEndStep {
            source_id,
            duration_player,
            final_turn: before_end_step_of_own_turn.then_some(game.turn.turn_number),
            departure_boundary: None,
        }
    }

    pub fn until_source_exiles_another(source_id: ObjectId, exile_revision: u64) -> Self {
        GrantSource::EffectUntilSourceExilesAnother {
            source_id,
            exile_revision,
        }
    }

    /// Source object that provided this grant.
    pub fn source_id(&self) -> ObjectId {
        match self {
            GrantSource::Effect { source_id, .. } => *source_id,
            GrantSource::EffectUntilPlayerNextTurnStart { source_id, .. } => *source_id,
            GrantSource::EffectUntilPlayerNextTurnEnd { source_id, .. } => *source_id,
            GrantSource::EffectUntilPlayerNextEndStep { source_id, .. } => *source_id,
            GrantSource::EffectUntilSourceExilesAnother { source_id, .. } => *source_id,
            GrantSource::EffectWhileControlled { source_id, .. } => *source_id,
            GrantSource::EffectWhileStableCardOnTopOfLibrary { source_id, .. } => *source_id,
            GrantSource::EffectDuringTurnsCounterPutOnSource { source_id, .. } => *source_id,
            GrantSource::EffectDuringTurnsAttackedWith { source_id, .. } => *source_id,
            GrantSource::EffectDuringTurnsCastAnotherSpell { source_id, .. } => *source_id,
            GrantSource::EffectWhilePlayerControls { source_id, .. } => *source_id,
            GrantSource::StaticAbility { source_id }
            | GrantSource::EffectWhileSourceOnBattlefield { source_id } => *source_id,
        }
    }

    /// Check if this grant is still valid.
    pub fn is_valid(&self, game: &crate::game_state::GameState) -> bool {
        match self {
            GrantSource::EffectUntilPlayerNextTurnStart {
                duration_player,
                created_turn,
                departure_boundary,
                ..
            } => departure_boundary.map_or(
                !(game.turn.turn_number > *created_turn && game.is_active_player(*duration_player)),
                |boundary| game.turn.turn_number < boundary,
            ),
            GrantSource::EffectUntilPlayerNextEndStep {
                final_turn,
                departure_boundary,
                ..
            } => {
                let turn = game.turn.turn_number;
                departure_boundary.is_none_or(|boundary| turn < boundary)
                    && final_turn.is_none_or(|final_turn| {
                        turn < final_turn
                            || (turn == final_turn
                                && !matches!(
                                    game.turn.step,
                                    Some(
                                        crate::game_state::Step::End
                                            | crate::game_state::Step::Cleanup
                                    )
                                ))
                    })
            }

            // "During your next turn": only the boundary turn itself, once
            // the duration player is actually taking it.
            GrantSource::EffectUntilPlayerNextTurnEnd {
                duration_player,
                expires_end_of_turn,
                during_only: true,
                ..
            } => {
                game.turn.turn_number == *expires_end_of_turn
                    && game.is_active_player(*duration_player)
            }
            // "Until end of combat on your next turn": through the boundary
            // turn's combat phase.
            GrantSource::EffectUntilPlayerNextTurnEnd {
                duration_player,
                expires_end_of_turn,
                until_end_of_combat: true,
                ..
            } => {
                let turn = game.turn.turn_number;
                turn < *expires_end_of_turn
                    || (turn == *expires_end_of_turn
                        && !(game.is_active_player(*duration_player)
                            && matches!(
                                game.turn.phase,
                                crate::game_state::Phase::NextMain
                                    | crate::game_state::Phase::Ending
                            )))
            }
            GrantSource::Effect {
                expires_end_of_turn,
                ..
            }
            | GrantSource::EffectUntilPlayerNextTurnEnd {
                expires_end_of_turn,
                ..
            } => {
                // Valid until the end of the specified turn
                game.turn.turn_number <= *expires_end_of_turn
            }
            GrantSource::EffectUntilSourceExilesAnother {
                source_id,
                exile_revision,
            } => game.exiled_with_source_revision(*source_id) == *exile_revision,
            GrantSource::StaticAbility { source_id } => {
                // Valid only while source is on battlefield
                game.battlefield.contains(source_id)
            }
            GrantSource::EffectWhileSourceOnBattlefield { source_id } => {
                game.object(*source_id)
                    .is_some_and(|source| source.zone == Zone::Battlefield)
                    && !game.is_phased_out(*source_id)
            }
            GrantSource::EffectWhileControlled {
                source_id,
                controller,
            } => game.object(*source_id).is_some_and(|source| {
                source.zone == Zone::Battlefield && game.controller_of(source) == *controller
            }),
            GrantSource::EffectWhileStableCardOnTopOfLibrary {
                expires_end_of_turn,
                stable_id,
                player,
                library_top_revision,
                ..
            } => {
                game.turn.turn_number <= *expires_end_of_turn
                    && stable_card_is_top_of_library_at_revision(
                        game,
                        *stable_id,
                        *player,
                        *library_top_revision,
                    )
            }
            GrantSource::EffectDuringTurnsCounterPutOnSource {
                source_id,
                counter_type,
            } => game
                .turn_store
                .turn_history
                .projected_records()
                .any(|record| {
                    record
                        .event
                        .downcast::<crate::events::other::CounterPlacedEvent>()
                        .is_some_and(|event| {
                            event.permanent == *source_id && event.counter_type == *counter_type
                        })
                }),
            GrantSource::EffectDuringTurnsAttackedWith {
                source_id,
                player,
                filter,
                minimum,
            } => {
                let filter_ctx = crate::filter::FilterContext::new(*player).with_source(*source_id);
                let attacked = crate::turn_history::resolve_turn_history_count(
                    game,
                    &ironsmith_core::TurnHistoryCount::CreaturesAttackedWith {
                        player: crate::target::PlayerFilter::You,
                        filter: filter.clone(),
                        this_combat: false,
                        attacked: None,
                    },
                    &filter_ctx,
                    None,
                );
                attacked >= (*minimum).max(1) as i32
            }
            // The permission is checked while proposing the cast, before
            // this spell's own cast is recorded, so any recorded cast this
            // turn is "another" spell (CR 601.2).
            GrantSource::EffectDuringTurnsCastAnotherSpell { player, .. } => {
                game.turn_store.turn_history.spells_cast_by_player(*player) >= 1
            }
            GrantSource::EffectWhilePlayerControls {
                source_id,
                player,
                filter,
                ..
            } => {
                let filter_ctx = crate::filter::FilterContext::new(*player).with_source(*source_id);
                game.battlefield.iter().any(|id| {
                    game.object(*id).is_some_and(|object| {
                        game.controller_of(object) == *player && !game.is_phased_out(*id) && filter.matches(object, &filter_ctx, game)
                    })
                })
            }
        }
    }

    /// Check if this grant is still valid using raw data (for cleanup).
    pub fn is_valid_raw(&self, turn_number: u32, battlefield: &[ObjectId]) -> bool {
        match self {
            GrantSource::EffectUntilPlayerNextTurnStart {
                departure_boundary, ..
            } => departure_boundary.is_none_or(|boundary| turn_number < boundary),
            GrantSource::EffectUntilPlayerNextEndStep {
                final_turn,
                departure_boundary,
                ..
            } => {
                departure_boundary.is_none_or(|boundary| turn_number < boundary)
                    && final_turn.is_none_or(|final_turn| turn_number <= final_turn)
            }

            GrantSource::Effect {
                expires_end_of_turn,
                ..
            }
            | GrantSource::EffectUntilPlayerNextTurnEnd {
                expires_end_of_turn,
                ..
            } => {
                // Valid until the end of the specified turn
                turn_number <= *expires_end_of_turn
            }
            // Raw turn cleanup cannot evaluate an event revision. Permission
            // checks use `is_valid`, which has the complete game state.
            GrantSource::EffectUntilSourceExilesAnother { .. } => true,
            GrantSource::StaticAbility { source_id } => {
                // Valid only while source is on battlefield
                battlefield.contains(source_id)
            }
            GrantSource::EffectWhileSourceOnBattlefield { source_id }
            | GrantSource::EffectWhileControlled { source_id, .. } => {
                battlefield.contains(source_id)
            }
            GrantSource::EffectWhileStableCardOnTopOfLibrary {
                expires_end_of_turn,
                ..
            } => turn_number <= *expires_end_of_turn,
            GrantSource::EffectDuringTurnsCounterPutOnSource { .. }
            | GrantSource::EffectDuringTurnsAttackedWith { .. }
            | GrantSource::EffectDuringTurnsCastAnotherSpell { .. }
            | GrantSource::EffectWhilePlayerControls { .. } => true,
        }
    }
}

/// Normalized lifetime for a grant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GrantLifetime {
    UntilPlayerNextTurnStart {
        source_id: ObjectId,
        player: PlayerId,
        created_turn: u32,
        departure_boundary: Option<u32>,
    },
    /// Valid until the end of the specified turn.
    UntilEndOfTurn { source_id: ObjectId, turn: u32 },
    UntilSourceExilesAnother {
        source_id: ObjectId,
        exile_revision: u64,
    },
    /// Valid while the source remains on the battlefield.
    WhileSourceOnBattlefield(ObjectId),
    WhileSourceControlledBy {
        source_id: ObjectId,
        controller: PlayerId,
    },
    WhileStableCardOnTopOfLibrary {
        source_id: ObjectId,
        stable_id: StableId,
        player: PlayerId,
        turn: u32,
        library_top_revision: u64,
    },
    DuringTurnsCounterPutOnSource {
        source_id: ObjectId,
        counter_type: CounterType,
    },
    DuringTurnsAttackedWith {
        source_id: ObjectId,
        player: PlayerId,
    },
    DuringTurnsCastAnotherSpell {
        source_id: ObjectId,
        player: PlayerId,
    },
    WhilePlayerControls {
        source_id: ObjectId,
        player: PlayerId,
    },
}

impl GrantLifetime {
    pub fn source_id(&self) -> ObjectId {
        match self {
            GrantLifetime::UntilPlayerNextTurnStart { source_id, .. } => *source_id,
            GrantLifetime::UntilEndOfTurn { source_id, .. } => *source_id,
            GrantLifetime::UntilSourceExilesAnother { source_id, .. } => *source_id,
            GrantLifetime::WhileSourceOnBattlefield(source_id) => *source_id,
            GrantLifetime::WhileSourceControlledBy { source_id, .. } => *source_id,
            GrantLifetime::WhileStableCardOnTopOfLibrary { source_id, .. } => *source_id,
            GrantLifetime::DuringTurnsCounterPutOnSource { source_id, .. } => *source_id,
            GrantLifetime::DuringTurnsAttackedWith { source_id, .. } => *source_id,
            GrantLifetime::DuringTurnsCastAnotherSpell { source_id, .. } => *source_id,
            GrantLifetime::WhilePlayerControls { source_id, .. } => *source_id,
        }
    }
}

impl GrantSource {
    pub fn lifetime(&self) -> GrantLifetime {
        match self {
            GrantSource::EffectUntilPlayerNextTurnStart {
                source_id,
                duration_player,
                created_turn,
                departure_boundary,
            } => GrantLifetime::UntilPlayerNextTurnStart {
                source_id: *source_id,
                player: *duration_player,
                created_turn: *created_turn,
                departure_boundary: *departure_boundary,
            },

            GrantSource::Effect {
                expires_end_of_turn,
                source_id,
            } => GrantLifetime::UntilEndOfTurn {
                source_id: *source_id,
                turn: *expires_end_of_turn,
            },
            GrantSource::EffectUntilPlayerNextTurnEnd {
                source_id,
                expires_end_of_turn,
                ..
            } => GrantLifetime::UntilEndOfTurn {
                source_id: *source_id,
                turn: *expires_end_of_turn,
            },
            GrantSource::EffectUntilPlayerNextEndStep {
                source_id,
                final_turn,
                departure_boundary,
                ..
            } => GrantLifetime::UntilEndOfTurn {
                source_id: *source_id,
                turn: final_turn
                    .or(departure_boundary.map(|boundary| boundary.saturating_sub(1)))
                    .unwrap_or(u32::MAX),
            },
            GrantSource::EffectUntilSourceExilesAnother {
                source_id,
                exile_revision,
            } => GrantLifetime::UntilSourceExilesAnother {
                source_id: *source_id,
                exile_revision: *exile_revision,
            },
            GrantSource::StaticAbility { source_id }
            | GrantSource::EffectWhileSourceOnBattlefield { source_id } => {
                GrantLifetime::WhileSourceOnBattlefield(*source_id)
            }
            GrantSource::EffectWhileControlled {
                source_id,
                controller,
            } => GrantLifetime::WhileSourceControlledBy {
                source_id: *source_id,
                controller: *controller,
            },
            GrantSource::EffectWhileStableCardOnTopOfLibrary {
                source_id,
                stable_id,
                player,
                expires_end_of_turn,
                library_top_revision,
            } => GrantLifetime::WhileStableCardOnTopOfLibrary {
                source_id: *source_id,
                stable_id: *stable_id,
                player: *player,
                turn: *expires_end_of_turn,
                library_top_revision: *library_top_revision,
            },
            GrantSource::EffectDuringTurnsCounterPutOnSource {
                source_id,
                counter_type,
            } => GrantLifetime::DuringTurnsCounterPutOnSource {
                source_id: *source_id,
                counter_type: *counter_type,
            },
            GrantSource::EffectDuringTurnsAttackedWith {
                source_id, player, ..
            } => GrantLifetime::DuringTurnsAttackedWith {
                source_id: *source_id,
                player: *player,
            },
            GrantSource::EffectDuringTurnsCastAnotherSpell { source_id, player } => {
                GrantLifetime::DuringTurnsCastAnotherSpell {
                    source_id: *source_id,
                    player: *player,
                }
            }
            GrantSource::EffectWhilePlayerControls {
                source_id, player, ..
            } => GrantLifetime::WhilePlayerControls {
                source_id: *source_id,
                player: *player,
            },
        }
    }
}

/// Zone whose alternative-cost grants apply to a cast from `zone`.
///
/// "Rather than pay the mana cost" grants for spells you cast (Fist of Suns,
/// Jodah) are registered for hand casts, but a commander cast from the command
/// zone may use them too (CR 903.8, 601.2b). The cast itself keeps
/// `Zone::Command` as its origin.
pub(crate) fn alternative_cast_grant_zone(zone: Zone) -> Zone {
    if zone == Zone::Command {
        Zone::Hand
    } else {
        zone
    }
}

pub(crate) fn stable_card_is_top_of_library_at_revision(
    game: &crate::game_state::GameState,
    stable_id: StableId,
    player: PlayerId,
    library_top_revision: u64,
) -> bool {
    game.library_top_revision(player) == library_top_revision
        && stable_card_is_top_of_library(game, stable_id, player)
}

pub(crate) fn stable_card_is_top_of_library(
    game: &crate::game_state::GameState,
    stable_id: StableId,
    player: PlayerId,
) -> bool {
    let Some(player_state) = game.player(player) else {
        return false;
    };
    let Some(top_id) = player_state.library.last().copied() else {
        return false;
    };
    game.object(top_id)
        .is_some_and(|object| object.stable_id == stable_id)
}

pub(crate) fn grant_usage_limit_allows(
    game: &crate::game_state::GameState,
    player: PlayerId,
    identity: Option<&GrantPermissionIdentity>,
    limit: Option<GrantUsageLimit>,
) -> bool {
    match limit {
        Some(GrantUsageLimit::OnceEachTurn | GrantUsageLimit::OnceDuringEachOfYourTurns) => {
            (limit != Some(GrantUsageLimit::OnceDuringEachOfYourTurns)
                || game.is_active_player(player))
                && identity.is_some_and(|key| {
                    !game
                        .turn_store
                        .grant_cast_uses_this_turn
                        .contains(&(player, key.clone()))
                })
        }
        Some(GrantUsageLimit::DuringYourTurns) => game.is_active_player(player),
        None => true,
    }
}

/// A keyword on a graveyard card is subject to layer-six ability removal.
pub(crate) fn grant_card_conditions_match(game: &crate::game_state::GameState, grant: &Grant, card_id: ObjectId) -> bool {
    if grant.grants_graveyard_casting_ability()
        && game.object(card_id).is_some_and(|card| card.zone == Zone::Graveyard)
        && let Some(loss) = game.calculated_characteristics_arc(card_id)
            .and_then(|c| c.abilities.casting_ability_loss)
    {
        let acquired = match &grant.source {
            GrantSource::StaticAbility { source_id } => {
                let source = game.effect_store.continuous_effects.get_object_timestamp(*source_id).unwrap_or(0);
                let granted = match &grant.permission_identity {
                    Some(GrantPermissionIdentity::Static { origin, .. }) => origin.creating_effect_timestamp(),
                    _ => None,
                };
                source.max(granted.unwrap_or(0))
            }
            _ => grant.acquired_at.unwrap_or(0),
        };
        if acquired <= loss { return false; }
    }
    grant_top_card_matches(game, grant, card_id)
}

/// A top-only permission is checked before the physical card leaves its
/// library. A completed announcement retains the exact selected permission;
/// revealing a different top card during payment cannot invalidate that receipt.
pub(crate) fn grant_top_card_matches(
    game: &crate::game_state::GameState,
    grant: &Grant,
    card_id: ObjectId,
) -> bool {
    if !grant.play_from_constraints.top_card_only {
        return true;
    }
    // "cast instant and sorcery spells from the top of your graveyard"
    // (Bösium Strip): the topmost card of the beneficiary's graveyard. A cast
    // already announced keeps its receipt, like the library case below.
    if grant.zone == Zone::Graveyard {
        let Some(card) = game.object(card_id) else {
            return false;
        };
        if card.zone == Zone::Stack {
            return card
                .cast_play_from_constraints
                .as_ref()
                .is_some_and(|captured| {
                    captured.0 == grant.source.source_id()
                        && captured.1 == Zone::Graveyard
                        && captured.2.top_card_only
                        && card.cast_grant_usage_identity.as_deref()
                            == grant.permission_identity.as_ref()
                })
                && game
                    .cast_origin_snapshot(card_id)
                    .is_some_and(|snapshot| snapshot.zone == Zone::Graveyard);
        }
        return card.zone == Zone::Graveyard
            && card.owner == grant.player
            && game
                .player(card.owner)
                .is_some_and(|player| player.graveyard.last() == Some(&card_id));
    }
    if grant.zone != Zone::Library {
        return false;
    }
    let Some(card) = game.object(card_id) else {
        return false;
    };
    if card.zone == Zone::Stack {
        return card
            .cast_play_from_constraints
            .as_ref()
            .is_some_and(|captured| {
                captured.0 == grant.source.source_id()
                    && captured.1 == Zone::Library
                    && captured.2.top_card_only
                    && card.cast_grant_usage_identity.as_deref()
                        == grant.permission_identity.as_ref()
            })
            && game
                .cast_origin_snapshot(card_id)
                .is_some_and(|snapshot| snapshot.zone == Zone::Library);
    }
    // The permitted library is the beneficiary's own, or the one library a
    // resolved permission names by its locked owner ("the top card of their
    // library", CR 608.2h).
    let names_owner_library = card.owner == grant.player
        || grant.filter.as_ref().is_some_and(|filter| {
            filter.owner == Some(crate::target::PlayerFilter::Specific(card.owner))
        });
    card.zone == Zone::Library
        && names_owner_library
        && game
            .player(card.owner)
            .is_some_and(|player| player.library.last() == Some(&card_id))
}

/// Query a chosen spell face with that face installed under its real object
/// identity. Filter characteristic lookups must not silently read the front
/// face through ObjectId while testing a separately cloned Object.
pub(crate) fn proposed_card_face_query(
    game: &crate::GameState,
    card: &crate::object::Object,
) -> Result<crate::GameState, crate::effects::ExecutionError> {
    // The public status of the origin remains untouched. This query describes
    // the selected face-up spell, even when its physical card is still hidden
    // in exile (CR 406.3b). Admission separately checks inspection/opening.
    let mut query = if card.zone == Zone::Exile && game.is_face_down(card.id)
        && card.face_down_cast_state.is_none()
    {
        game.hypothetical_face_up(card.id)
            .map_err(crate::effects::ExecutionError::ContinuousDiscovery)?
            .unwrap_or_else(|| game.clone())
    } else {
        game.clone()
    };
    *query
        .object_mut(card.id)
        .ok_or(crate::effects::ExecutionError::ObjectNotFound(card.id))? = card.clone();
    if card.face_down_cast_state.is_some() {
        query.set_face_down(card.id);
    }
    query
        .continuous_query_snapshot()
        .map_err(crate::effects::ExecutionError::ContinuousDiscovery)
}

/// A face borrowed from this game already has the right characteristics.
pub(crate) fn query_with_spell_face<'a>(
    game: &'a crate::GameState,
    face: &crate::object::Object,
) -> Result<std::borrow::Cow<'a, crate::GameState>, crate::effects::ExecutionError> {
    let unchanged_face = game.object(face.id).is_some_and(|card| std::ptr::eq(card, face))
        && face.face_down_cast_state.is_none()
        && !(face.zone == Zone::Exile && game.is_face_down(face.id));
    if unchanged_face {
        return game
            .continuous_query_view()
            .map_err(crate::effects::ExecutionError::ContinuousDiscovery);
    }
    proposed_card_face_query(game, face).map(std::borrow::Cow::Owned)
}

/// Identity of a permission independent of its position among available methods.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum GrantPermissionIdentity {
    Static {
        source: ObjectId,
        origin: crate::continuous::AbilityOrigin,
        printed_face: Option<crate::ids::CardId>,
    },
    LinkedFace {
        source: ObjectId,
        face: crate::ids::CardId,
        slot: usize,
    },
    Stored(u64),
}

/// Announcement-owned reflexive program. It contains no live permission lookup:
/// paying a cost may remove its provider before the play/cast completes.
#[derive(Debug, Clone)]
pub(crate) struct GrantUseCompletion {
    source: ObjectId,
    controller: PlayerId,
    effects: Vec<crate::effect::Effect>,
    source_snapshot: Option<crate::snapshot::ObjectSnapshot>,
}
impl GrantUseCompletion {
    pub(crate) fn capture(
        game: &crate::GameState,
        source: ObjectId,
        controller: PlayerId,
        effects: Vec<crate::effect::Effect>,
    ) -> Option<Self> {
        if effects.is_empty() {
            return None;
        }
        Some(Self {
            source,
            controller,
            effects,
            source_snapshot: game.object(source).map(|object| {
                crate::snapshot::ObjectSnapshot::from_object_with_calculated_characteristics(
                    object, game,
                )
            }),
        })
    }
    /// A completed checked discovery owner may supply its already frozen
    /// snapshot rather than entering legacy characteristic discovery again.
    pub(crate) fn capture_with_snapshot(
        source: ObjectId,
        controller: PlayerId,
        effects: Vec<crate::effect::Effect>,
        source_snapshot: Option<crate::snapshot::ObjectSnapshot>,
    ) -> Option<Self> {
        (!effects.is_empty()).then_some(Self {
            source,
            controller,
            effects,
            source_snapshot,
        })
    }
    pub(crate) fn complete(self, game: &mut crate::GameState) {
        let snapshot = game
            .source_last_known_snapshot(self.source)
            .cloned()
            .or(self.source_snapshot);
        crate::effects::composition::queue_reflexive_trigger_with_source_snapshot(
            game,
            self.source,
            self.controller,
            self.effects,
            Default::default(),
            snapshot,
        );
    }
}

/// Jump-start permits casting from the graveyard and adds a discard. It
/// does not replace the spell's mana cost. Append the combined prices after
/// the original grants so existing permission indices remain stable.
pub(crate) fn append_jump_start_prices(card: &crate::object::Object, grants: &mut Vec<GrantedAlternativeCast>) {
    if card.alternative_casts.is_empty()
        || !card.card_types.iter().any(|t| matches!(t, crate::CardType::Instant | crate::CardType::Sorcery))
    {
        return;
    }
    for index in 0..grants.len() {
        let grant = grants[index].clone();
        let AlternativeCastingMethod::JumpStart { additional_cost } = &grant.method else { continue };
        let Some(extra) = additional_cost.as_all() else { continue };
        for price in card.alternative_casts.iter() {
            let AlternativeCastingMethod::Composed {
                total_cost, condition, instructions, prototype_power_toughness: None, uses_land_play: false, ..
            } = price else { continue };
            let Some(parts) = total_cost.as_all() else { continue };
            let mut combined = grant.clone();
            combined.method = AlternativeCastingMethod::FromZone {
                name: format!("Jump-start ({})", price.name()).into(),
                zone: Zone::Graveyard,
                total_cost: crate::cost::TotalCost::from_costs(parts.iter().chain(extra).cloned().collect()),
                condition: condition.clone(),
                exiles_after_resolution: true,
                entry_counters: Vec::new(),
                preparation_total_cost: None,
                instructions: instructions.clone(),
            };
            grants.push(combined);
        }
    }
}

/// A granted alternative casting method for a specific card.
#[derive(Debug, Clone, PartialEq)]
pub struct GrantedAlternativeCast {
    pub permission_identity: Option<GrantPermissionIdentity>,
    pub constraints: PlayFromConstraints,
    pub method: AlternativeCastingMethod,
    pub source_id: ObjectId,
    pub zone: Zone,
    pub usage_limit: Option<GrantUsageLimit>,
    /// The deferred-use budget this price shares with its paired play
    /// permission ("until end of turn, you may cast a spell ... without
    /// paying its mana cost", Court of Locthwain), if any.
    pub shared_usage_id: Option<SharedGrantUsageId>,
    /// Riders belonging to this exact indexed permission, not every equal-cost method.
    pub cast_this_way_grants: Vec<crate::static_abilities::StaticAbility>,
    pub permanent_this_way_grants: Vec<crate::static_abilities::StaticAbility>,
    pub cast_this_way_filter: Option<ObjectFilter>,
    pub on_use_effects: Vec<crate::effect::Effect>,
}

/// A grant that allows playing cards from a zone as though from hand.
#[derive(Debug, Clone, PartialEq)]
pub struct GrantedPlayFrom {
    pub permission_identity: Option<GrantPermissionIdentity>,
    pub source_id: ObjectId,
    pub zone: Zone,
    pub usage_limit: Option<GrantUsageLimit>,
    pub shared_usage_id: Option<SharedGrantUsageId>,
    pub constraints: PlayFromConstraints,
}

impl GrantedPlayFrom {
    /// Separate static abilities on the same permanent can supply independent prices.
    /// A price bound to another permission's use budget belongs to that
    /// permission only, so it never replaces this one's ordinary cost
    /// (Court of Locthwain's paid play permission beside its free cast).
    pub(crate) fn requires_alternative(&self, alternatives: &[GrantedAlternativeCast]) -> bool {
        if self.constraints.requires_tagged_price {
            return true;
        }
        alternatives.iter().any(|alt| alt.source_id == self.source_id
            && (alt.shared_usage_id.is_none() || alt.shared_usage_id == self.shared_usage_id)
            && !matches!((&self.permission_identity, &alt.permission_identity),
                (Some(GrantPermissionIdentity::Static { .. }), Some(GrantPermissionIdentity::Static { .. }))
                if self.permission_identity != alt.permission_identity)
            // A FromZone grant supplies its own origin, so another stored
            // permission can still offer the ordinary price. A Composed
            // price needs the accompanying PlayFrom grant (e.g. airbend),
            // even when the two instructions have separate storage IDs.
            && !matches!((&self.permission_identity, &alt.permission_identity),
                (Some(GrantPermissionIdentity::Stored(a)), Some(GrantPermissionIdentity::Stored(b)))
                if a != b && alt.shared_usage_id.is_none()
                    && matches!(&alt.method, AlternativeCastingMethod::FromZone { .. })))
    }
}

/// Rules linked to using one particular play-from permission.
///
/// These are stored on the permission rather than on the exiled card as an
/// ordinary granted ability, because they apply only when that exact
/// permission is used.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(
    feature = "serialization",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct PlayFromConstraints {
    #[cfg_attr(
        feature = "serialization",
        serde(deserialize_with = "deserialize_present_permission_reference")
    )]
    pub spell_cost_increase: Option<crate::mana::ManaCost>,
    /// "If that spell doesn't target <filter>, it costs {N} more to cast this
    /// way": `spell_cost_increase` applies only when no chosen target of the
    /// spell matches this filter (checked at CR 601.2f, after targets).
    #[cfg_attr(
        feature = "serialization",
        serde(default, skip_serializing_if = "Option::is_none")
    )]
    pub spell_cost_increase_unless_targets: Option<ObjectFilter>,
    #[cfg_attr(
        feature = "serialization",
        serde(deserialize_with = "deserialize_present_permission_reference")
    )]
    pub spell_cost_reduction: Option<crate::mana::ManaCost>,
    /// Generic reduction per opponent of the caster ("That spell has
    /// undaunted", CR 702.125a), counted as the cost is determined.
    #[cfg_attr(feature = "serialization", serde(default))]
    pub spell_cost_reduction_per_opponent: u32,
    pub lands_enter_tapped: bool,
    /// Required in retained native permission carriers; omission cannot widen a library permission.
    pub top_card_only: bool,
    pub instant_timing: bool,
    /// Retained private current-top view permission, independent of the source remaining in play.
    pub may_look_at_top: bool,
    /// Conversion applies only to mana spent for this selected cast.
    #[cfg_attr(
        feature = "serialization",
        serde(
            default,
            skip_serializing_if = "ironsmith_core::value_model::ManaSpendMode::is_normal"
        )
    )]
    pub cast_mana_spend_mode: ironsmith_core::value_model::ManaSpendMode,
    /// The permission's total-mana cap ("if you spend N or less mana to cast
    /// it"), checked once the total cost is determined (CR 601.2f).
    #[cfg_attr(feature = "serialization", serde(default, skip_serializing_if = "Option::is_none"))]
    pub max_total_mana_spent: Option<u32>,
    /// A linked cast watcher requires the chosen grant's immutable receipt.
    #[cfg_attr(feature = "serialization", serde(default))]
    pub requires_cast_receipt: bool,
    /// A second instruction supplies the mandatory casting price for this
    /// permission. Land plays do not use the casting price.
    #[cfg_attr(feature = "serialization", serde(default))]
    pub requires_tagged_price: bool,
}
impl PlayFromConstraints {
    pub fn requires_exact_selection(&self) -> bool {
        self.requires_cast_receipt || !self.cast_mana_spend_mode.is_normal()
    }
}

/// Identity of one shared deferred-use budget across multiple card grants.
///
/// A single resolution of "play one of those cards" grants every card in the
/// collection the same id, so using any one card exhausts the whole pool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(
    feature = "serialization",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct SharedGrantUsageId(u64);

/// A unified grant that can represent either an ability or alternative casting method.
#[derive(Debug, Clone, PartialEq)]
pub struct Grant {
    /// Resolution timestamp for a keyword granted by an instant, sorcery or ability.
    pub(crate) acquired_at: Option<u64>,
    pub permission_identity: Option<GrantPermissionIdentity>,
    /// The specific card that receives this grant (for targeted grants like Snapcaster).
    /// If None, uses the filter instead.
    pub target_id: Option<ObjectId>,
    /// Stable card identity for targeted grants that track "that card" across zone changes.
    pub target_stable_id: Option<StableId>,
    /// A self-grant belonging to one split-card half authorizes only that
    /// face (CR 702.127a, 709.3), even though the off-stack card has both names.
    pub required_face_name: Option<String>,
    /// Filter for cards that receive this grant (for blanket grants like Underworld Breach).
    /// When target_id is present, both identity and filter must match.
    pub filter: Option<ObjectFilter>,
    /// The zone where this grant applies.
    pub zone: Zone,
    /// The player who can use this grant.
    pub player: PlayerId,
    /// What is being granted (ability or alternative casting method).
    pub grantable: Grantable,
    pub cast_this_way_grants: Vec<crate::static_abilities::StaticAbility>,
    pub permanent_this_way_grants: Vec<crate::static_abilities::StaticAbility>,
    pub cast_this_way_filter: Option<ObjectFilter>,
    pub on_use_effects: Vec<crate::effect::Effect>,
    /// How often this grant may be used from the same source.
    pub usage_limit: Option<GrantUsageLimit>,
    /// First turn number on which this grant may be used.
    pub available_starting_turn: Option<u32>,
    /// Extra rules that apply only when `grantable` is `PlayFrom` and this
    /// exact grant is used.
    pub play_from_constraints: PlayFromConstraints,
    /// Shared total-use budget for a tagged play collection.
    pub shared_usage_id: Option<SharedGrantUsageId>,
    /// "The next matching spell you cast this turn can be cast ...": the
    /// grant's shared budget is exhausted as soon as its player casts any
    /// spell matching `filter`, whether or not this grant was used.
    pub ends_on_next_matching_cast: bool,
    /// How this grant was created.
    pub source: GrantSource,
}

#[derive(Debug, Clone)]
struct StaticGrantsCache {
    mutation_revision: u64,
    effects_revision: u64,
    context_revision: u64,
    turn_number: u32,
    active_player: PlayerId,
    phase: crate::game_state::Phase,
    step: Option<crate::game_state::Step>,
    grants: Vec<Grant>,
    inspection: Vec<(ObjectId, PlayerId)>,
}

/// Registry for tracking all granted effects.
#[derive(Debug, Clone, Default)]
pub struct GrantRegistry {
    /// All grants (unified storage).
    pub grants: crate::incremental::TrackedValue<Vec<Grant>>,
    next_shared_usage_id: u64,
    next_permission_identity: u64,
    shared_usage_remaining:
        crate::incremental::TrackedValue<std::collections::HashMap<SharedGrantUsageId, u32>>,
    static_grants_cache: std::cell::RefCell<Option<StaticGrantsCache>>,
}

impl Grant {
    fn grants_graveyard_casting_ability(&self) -> bool {
        use ironsmith_core::grant_model::DerivedAlternativeCast::*;
        self.zone == Zone::Graveyard && match &self.grantable {
            Grantable::AlternativeCast(method) => {
                use crate::alternative_cast::AlternativeCastingMethod as Method;
                matches!(method, Method::Flashback { .. } | Method::Harmonize { .. }
                    | Method::Retrace { .. } | Method::JumpStart { .. } | Method::Escape { .. }
                    | Method::Disturb { .. } | Method::BeamMeUp { .. }) || method.keyword().is_some()
            }
            Grantable::DerivedAlternativeCast(FlashbackFromCardManaCost { .. }
                | EscapeFromCardManaCost { .. } | RetraceFromCardManaCost
                | BeamMeUpFromCardManaCost { .. } | BlitzFromCardManaCost) => true,
            _ => false,
        }
    }
}

impl crate::game_state::EffectStore {
    pub(crate) fn stamp_new_casting_grants(&mut self, first: u64) {
        let registry = &mut self.grant_registry;
        if first == registry.next_permission_identity { return; }
        let mut timestamp = None;
        for grant in registry.grants.iter_mut().rev().take_while(|grant|
            matches!(grant.permission_identity, Some(GrantPermissionIdentity::Stored(id)) if id >= first))
        {
            if grant.acquired_at.is_none() && grant.grants_graveyard_casting_ability() {
                grant.acquired_at = Some(*timestamp.get_or_insert_with(|| self.continuous_effects.next_timestamp()));
            }
        }
    }
}

impl GrantRegistry {
    pub(crate) fn next_grant_identity(&self) -> u64 { self.next_permission_identity }

    pub fn view_identity(
        &self,
    ) -> (
        crate::incremental::ChangeCursor,
        crate::incremental::ChangeCursor,
    ) {
        (self.grants.cursor(), self.shared_usage_remaining.cursor())
    }
    /// Create a new empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a grant to the registry.
    pub fn add_grant(&mut self, mut grant: Grant) {
        if grant.permission_identity.is_none() {
            let id = self.next_permission_identity;
            self.next_permission_identity = id
                .checked_add(1)
                .expect("grant permission identity exhausted");
            grant.permission_identity = Some(GrantPermissionIdentity::Stored(id));
        }
        self.grants.push(grant);
    }

    /// Allocate one total-use budget shared by a collection of grants.
    pub fn create_shared_usage_budget(&mut self, uses: u32) -> SharedGrantUsageId {
        let id = SharedGrantUsageId(self.next_shared_usage_id);
        self.next_shared_usage_id = self.next_shared_usage_id.saturating_add(1);
        self.shared_usage_remaining.insert(id, uses);
        id
    }

    /// Grant play permission to one member of a shared tagged collection.
    pub fn grant_play_from_to_card_in_shared_budget(
        &mut self,
        target_id: ObjectId,
        target_stable_id: Option<StableId>,
        zone: Zone,
        player: PlayerId,
        constraints: PlayFromConstraints,
        source: GrantSource,
        shared_usage_id: SharedGrantUsageId,
    ) {
        self.add_grant(Grant {
            acquired_at: None,
            permission_identity: None,
            required_face_name: None,
            target_id: Some(target_id),
            target_stable_id,
            filter: None,
            zone,
            player,
            grantable: Grantable::PlayFrom,
            usage_limit: None,
            available_starting_turn: None,
            play_from_constraints: constraints,
            cast_this_way_grants: Vec::new(),
            permanent_this_way_grants: Vec::new(),
            on_use_effects: Vec::new(),
            cast_this_way_filter: None,
            shared_usage_id: Some(shared_usage_id),
            ends_on_next_matching_cast: false,
            source,
        });
    }

    fn shared_usage_is_available(&self, id: Option<SharedGrantUsageId>) -> bool {
        id.is_none_or(|id| self.shared_usage_remaining.get(&id).copied().unwrap_or(0) > 0)
    }

    /// Select the shared budget used by one concrete play-from action.
    /// An unlimited matching grant wins, since players may choose that grant
    /// without spending a limited permission.
    pub fn shared_usage_to_consume_for_play_from(
        &self,
        game: &crate::game_state::GameState,
        card_id: ObjectId,
        zone: Zone,
        player: PlayerId,
        source_id: Option<ObjectId>,
    ) -> Option<SharedGrantUsageId> {
        let mut limited = None;
        for grant in self
            .get_grants_for_card(game, card_id, zone, player)
            .into_iter()
            .filter(|grant| matches!(grant.grantable, Grantable::PlayFrom))
            .filter(|grant| source_id.is_none_or(|source| grant.source.source_id() == source))
        {
            let Some(shared_usage_id) = grant.shared_usage_id else {
                return None;
            };
            limited.get_or_insert(shared_usage_id);
        }
        limited
    }

    /// Grant an alternative casting method to the next spell matching
    /// `filter` that `player` casts; see `ends_on_next_matching_cast`.
    pub fn grant_alternative_cast_to_next_matching_spell(
        &mut self,
        filter: ObjectFilter,
        zone: Zone,
        player: PlayerId,
        method: AlternativeCastingMethod,
        source: GrantSource,
    ) {
        let budget = self.create_shared_usage_budget(1);
        self.grant_to_filter(
            filter,
            zone,
            player,
            Grantable::AlternativeCast(method),
            source,
        );
        let grant = self.grants.last_mut().expect("just inserted");
        grant.shared_usage_id = Some(budget);
        grant.ends_on_next_matching_cast = true;
    }

    /// Exhaust every next-matching-spell grant whose filter the spell just
    /// cast by `caster` satisfies.
    pub fn exhaust_next_matching_cast_grants(
        game: &mut crate::game_state::GameState,
        spell_id: ObjectId,
        caster: PlayerId,
    ) {
        let Some(spell) = game.object(spell_id) else {
            return;
        };
        let ctx = game.filter_context_for(caster, None);
        let exhausted = game
            .effect_store
            .grant_registry
            .grants
            .iter()
            .filter(|grant| grant.ends_on_next_matching_cast && grant.player == caster)
            .filter(|grant| grant.source.is_valid(game))
            .filter(|grant| {
                grant.filter.as_ref().is_none_or(|filter| {
                    filter.matches(spell, &grant_filter_context(&ctx, grant, game), game)
                })
            })
            .filter_map(|grant| grant.shared_usage_id)
            .collect::<Vec<_>>();
        for id in exhausted {
            game.effect_store
                .grant_registry
                .shared_usage_remaining
                .insert(id, 0);
        }
    }

    /// Spend one use from a previously selected shared budget.
    pub fn consume_shared_usage(&mut self, id: SharedGrantUsageId) -> bool {
        let Some(remaining) = self.shared_usage_remaining.get_mut(&id) else {
            return false;
        };
        if *remaining == 0 {
            return false;
        }
        *remaining -= 1;
        true
    }

    /// Add a grant for a specific card.
    pub fn grant_to_card(
        &mut self,
        target_id: ObjectId,
        zone: Zone,
        player: PlayerId,
        grantable: Grantable,
        source: GrantSource,
    ) {
        self.add_grant(Grant {
            acquired_at: None,
            permission_identity: None,
            required_face_name: None,
            target_id: Some(target_id),
            target_stable_id: None,
            filter: None,
            zone,
            player,
            grantable,
            usage_limit: None,
            available_starting_turn: None,
            play_from_constraints: PlayFromConstraints::default(),
            cast_this_way_grants: Vec::new(),
            permanent_this_way_grants: Vec::new(),
            on_use_effects: Vec::new(),
            cast_this_way_filter: None,
            shared_usage_id: None,
            ends_on_next_matching_cast: false,
            source,
        });
    }

    /// Add a grant for a specific card that becomes usable on a later turn.
    pub fn grant_to_card_starting_on_turn(
        &mut self,
        target_id: ObjectId,
        zone: Zone,
        player: PlayerId,
        grantable: Grantable,
        available_starting_turn: u32,
        source: GrantSource,
    ) {
        self.add_grant(Grant {
            acquired_at: None,
            permission_identity: None,
            required_face_name: None,
            target_id: Some(target_id),
            target_stable_id: None,
            filter: None,
            zone,
            player,
            grantable,
            usage_limit: None,
            available_starting_turn: Some(available_starting_turn),
            play_from_constraints: PlayFromConstraints::default(),
            cast_this_way_grants: Vec::new(),
            permanent_this_way_grants: Vec::new(),
            on_use_effects: Vec::new(),
            cast_this_way_filter: None,
            shared_usage_id: None,
            ends_on_next_matching_cast: false,
            source,
        });
    }

    /// Add a grant for a specific physical card that should survive object-id changes.
    pub fn grant_to_stable_card(
        &mut self,
        target_id: ObjectId,
        target_stable_id: StableId,
        zone: Zone,
        player: PlayerId,
        grantable: Grantable,
        source: GrantSource,
    ) {
        self.add_grant(Grant {
            acquired_at: None,
            permission_identity: None,
            required_face_name: None,
            target_id: Some(target_id),
            target_stable_id: Some(target_stable_id),
            filter: None,
            zone,
            player,
            grantable,
            usage_limit: None,
            available_starting_turn: None,
            play_from_constraints: PlayFromConstraints::default(),
            cast_this_way_grants: Vec::new(),
            permanent_this_way_grants: Vec::new(),
            on_use_effects: Vec::new(),
            cast_this_way_filter: None,
            shared_usage_id: None,
            ends_on_next_matching_cast: false,
            source,
        });
    }

    /// Add a stable-card play permission whose extra rules apply only when
    /// this exact permission is used.
    pub fn grant_play_from_to_stable_card(
        &mut self,
        target_id: ObjectId,
        target_stable_id: StableId,
        zone: Zone,
        player: PlayerId,
        constraints: PlayFromConstraints,
        source: GrantSource,
    ) {
        self.add_grant(Grant {
            acquired_at: None,
            permission_identity: None,
            required_face_name: None,
            target_id: Some(target_id),
            target_stable_id: Some(target_stable_id),
            filter: None,
            zone,
            player,
            grantable: Grantable::PlayFrom,
            usage_limit: None,
            available_starting_turn: None,
            play_from_constraints: constraints,
            cast_this_way_grants: Vec::new(),
            permanent_this_way_grants: Vec::new(),
            on_use_effects: Vec::new(),
            cast_this_way_filter: None,
            shared_usage_id: None,
            ends_on_next_matching_cast: false,
            source,
        });
    }

    /// Add a constrained play permission for this exact zone-change object.
    ///
    /// This is used by "for as long as it remains exiled" permissions: once
    /// the card leaves exile, a later exile creates a different object and
    /// must not reactivate the old permission.
    pub fn grant_play_from_to_card(
        &mut self,
        target_id: ObjectId,
        zone: Zone,
        player: PlayerId,
        constraints: PlayFromConstraints,
        source: GrantSource,
    ) {
        self.add_grant(Grant {
            acquired_at: None,
            permission_identity: None,
            required_face_name: None,
            target_id: Some(target_id),
            target_stable_id: None,
            filter: None,
            zone,
            player,
            grantable: Grantable::PlayFrom,
            usage_limit: None,
            available_starting_turn: None,
            play_from_constraints: constraints,
            cast_this_way_grants: Vec::new(),
            permanent_this_way_grants: Vec::new(),
            on_use_effects: Vec::new(),
            cast_this_way_filter: None,
            shared_usage_id: None,
            ends_on_next_matching_cast: false,
            source,
        });
    }

    /// Add a grant for cards matching a filter.
    pub fn grant_to_filter(
        &mut self,
        filter: ObjectFilter,
        zone: Zone,
        player: PlayerId,
        grantable: Grantable,
        source: GrantSource,
    ) {
        let filter = normalize_grant_filter(filter);
        self.add_grant(Grant {
            acquired_at: None,
            permission_identity: None,
            required_face_name: None,
            target_id: None,
            target_stable_id: None,
            filter: Some(filter),
            zone,
            player,
            grantable,
            usage_limit: None,
            available_starting_turn: None,
            play_from_constraints: PlayFromConstraints::default(),
            cast_this_way_grants: Vec::new(),
            permanent_this_way_grants: Vec::new(),
            on_use_effects: Vec::new(),
            cast_this_way_filter: None,
            shared_usage_id: None,
            ends_on_next_matching_cast: false,
            source,
        });
    }

    /// A single budget covers every matching card, including cards added later.
    pub fn grant_play_from_to_filter_with_budget(
        &mut self,
        filter: ObjectFilter,
        zone: Zone,
        player: PlayerId,
        source: GrantSource,
        max_plays: u32,
    ) {
        let budget = self.create_shared_usage_budget(max_plays);
        self.grant_to_filter(filter, zone, player, Grantable::PlayFrom, source);
        self.grants
            .last_mut()
            .expect("just inserted")
            .shared_usage_id = Some(budget);
    }

    /// Add a filter grant from a resolving effect until end of turn.
    pub fn grant_to_filter_until_end_of_turn(
        &mut self,
        filter: ObjectFilter,
        zone: Zone,
        player: PlayerId,
        grantable: Grantable,
        source_id: ObjectId,
        turn: u32,
    ) {
        self.grant_to_filter(
            filter,
            zone,
            player,
            grantable,
            GrantSource::until_end_of_turn(source_id, turn),
        );
    }

    /// Add an alternative cast grant for a specific card.
    pub fn grant_alternative_cast_to_card(
        &mut self,
        target_id: ObjectId,
        zone: Zone,
        player: PlayerId,
        method: AlternativeCastingMethod,
        source: GrantSource,
    ) {
        self.grant_to_card(
            target_id,
            zone,
            player,
            Grantable::AlternativeCast(method),
            source,
        );
    }

    /// Add an alternative cast grant for a specific physical card that should survive object-id changes.
    pub fn grant_alternative_cast_to_stable_card(
        &mut self,
        target_id: ObjectId,
        target_stable_id: StableId,
        zone: Zone,
        player: PlayerId,
        method: AlternativeCastingMethod,
        source: GrantSource,
    ) {
        self.grant_to_stable_card(
            target_id,
            target_stable_id,
            zone,
            player,
            Grantable::AlternativeCast(method),
            source,
        );
    }

    /// Add an alternative cast grant for cards matching a filter.
    pub fn grant_alternative_cast_to_filter(
        &mut self,
        filter: ObjectFilter,
        zone: Zone,
        player: PlayerId,
        method: AlternativeCastingMethod,
        source: GrantSource,
    ) {
        self.grant_to_filter(
            filter,
            zone,
            player,
            Grantable::AlternativeCast(method),
            source,
        );
    }

    /// Add an ability grant for cards matching a filter.
    pub fn grant_ability(
        &mut self,
        filter: ObjectFilter,
        zone: Zone,
        player: PlayerId,
        ability: StaticAbility,
        source: GrantSource,
    ) {
        self.grant_to_filter(filter, zone, player, Grantable::Ability(ability), source);
    }

    /// Add an ability grant for a specific card.
    ///
    /// This is used for one-shot effects that grant abilities to a specific target
    /// (e.g., "target creature gains flying until end of turn").
    pub fn grant_ability_to_card(
        &mut self,
        target_id: ObjectId,
        zone: Zone,
        player: PlayerId,
        ability: StaticAbility,
        source: GrantSource,
    ) {
        self.grant_to_card(target_id, zone, player, Grantable::Ability(ability), source);
    }

    /// Get all grants for a specific card.
    ///
    /// This returns grants from both:
    /// - Stored grants (effect-based like Snapcaster Mage)
    /// - Static ability grants computed on-the-fly (like Underworld Breach, Valley Floodcaller)
    pub fn get_grants_for_card(
        &self,
        game: &crate::game_state::GameState,
        card_id: ObjectId,
        card_zone: Zone,
        player: PlayerId,
    ) -> Vec<Grant> {
        self.get_grants_for_card_view(game, card_id, game.object(card_id), card_zone, player)
    }

    pub(crate) fn get_grants_for_card_view(
        &self,
        game: &crate::game_state::GameState,
        card_id: ObjectId,
        card: Option<&crate::object::Object>,
        card_zone: Zone,
        player: PlayerId,
    ) -> Vec<Grant> {
        let mut result = Vec::new();

        // Build filter context once
        let ctx = game.filter_context_for(player, None);
        let card_stable_id = card.map(|card| card.stable_id);

        // 1. Collect stored grants
        for grant in &self.grants {
            if matches!(grant.source, GrantSource::StaticAbility { .. }) {
                continue;
            }

            // Check if grant is still valid
            if !grant.source.is_valid(game) {
                continue;
            }

            if !self.shared_usage_is_available(grant.shared_usage_id) {
                continue;
            }

            if grant
                .available_starting_turn
                .is_some_and(|turn| game.turn.turn_number < turn)
            {
                continue;
            }

            // Check player matches
            if grant.player != player {
                continue;
            }

            // Check zone matches
            if !grant_origin_matches(grant, card_zone)
                || !grant_card_conditions_match(game, grant, card_id)
            {
                continue;
            }

            if grant
                .required_face_name
                .as_ref()
                .is_some_and(|face| card.is_none_or(|card| card.name.as_str() != face))
            {
                continue;
            }

            // Check if this grant applies to this card
            let matches = if let Some(target_id) = grant.target_id {
                // Targeted grant - match the current object id, or the stable card
                // identity when the permission explicitly tracks "that card".
                target_id == card_id
                    || grant.target_stable_id.zip(card_stable_id).is_some_and(
                        |(target_stable_id, card_stable_id)| target_stable_id == card_stable_id,
                    )
            } else if let Some(ref filter) = grant.filter {
                // Filter-based grant - check if card matches filter
                if let Some(card) = card {
                    filter.matches(card, &grant_filter_context(&ctx, grant, game), game)
                } else {
                    false
                }
            } else {
                false
            };

            if matches
                && grant.filter.as_ref().is_none_or(|filter| {
                    card.is_some_and(|card| {
                        filter.matches(card, &grant_filter_context(&ctx, grant, game), game)
                    })
                })
            {
                result.push(grant.clone());
            }
        }

        // 2. Compute grants from static abilities on demand so static and
        // effect-based grants don't drift apart.
        let card = match card {
            Some(c) => c,
            None => return result,
        };
        for grant in self.static_grants(game) {
            if grant
                .required_face_name
                .as_ref()
                .is_some_and(|face| card.name.as_str() != face)
            {
                continue;
            }
            if grant.player != player
                || !grant_origin_matches(&grant, card_zone)
                || !grant_card_conditions_match(game, &grant, card_id)
            {
                continue;
            }

            let matches = if let Some(target_id) = grant.target_id {
                target_id == card_id
            } else if let Some(ref filter) = grant.filter {
                let frame = grant_filter_context(&ctx, &grant, game);
                filter.matches(card, &frame, game)
                    || top_spell_can_meet_minimum(game, &grant, card, &frame)
            } else {
                false
            };

            if matches
                && grant.filter.as_ref().is_none_or(|filter| {
                    let frame = grant_filter_context(&ctx, &grant, game);
                    filter.matches(card, &frame, game)
                        || top_spell_can_meet_minimum(game, &grant, card, &frame)
                })
            {
                result.push(grant);
            }
        }

        result
    }

    /// Capture permission authority before revealing a private hand identity.
    /// Callers must subsequently validate the captured face and full filter.
    pub(crate) fn potential_hand_reveal_grants(
        &self,
        game: &crate::game_state::GameState,
        card_id: ObjectId,
        card_zone: Zone,
        player: PlayerId,
    ) -> Vec<Grant> {
        let card = game.object(card_id);
        let mut result = Vec::new();

        let card_stable_id = card.map(|card| card.stable_id);

        // 1. Collect stored grants
        for grant in &self.grants {
            if matches!(grant.source, GrantSource::StaticAbility { .. }) {
                continue;
            }

            // Check if grant is still valid
            if !grant.source.is_valid(game) {
                continue;
            }

            if !self.shared_usage_is_available(grant.shared_usage_id) {
                continue;
            }

            if grant
                .available_starting_turn
                .is_some_and(|turn| game.turn.turn_number < turn)
            {
                continue;
            }

            // Check player matches
            if grant.player != player {
                continue;
            }

            // Check zone matches
            if !grant_origin_matches(grant, card_zone)
                || !grant_card_conditions_match(game, grant, card_id)
            {
                continue;
            }



            // Check if this grant applies to this card
            let matches = if let Some(target_id) = grant.target_id {
                // Targeted grant - match the current object id, or the stable card
                // identity when the permission explicitly tracks "that card".
                target_id == card_id
                    || grant.target_stable_id.zip(card_stable_id).is_some_and(
                        |(target_stable_id, card_stable_id)| target_stable_id == card_stable_id,
                    )
            } else if grant.filter.is_some() {
                card.is_some()
            } else {
                false
            };

            if matches {
                result.push(grant.clone());
            }
        }

        // 2. Compute grants from static abilities on demand so static and
        // effect-based grants don't drift apart.
        if card.is_none() { return result; }
        for grant in self.static_grants(game) {

            if grant.player != player
                || !grant_origin_matches(&grant, card_zone)
                || !grant_card_conditions_match(game, &grant, card_id)
            {
                continue;
            }

            let matches = if let Some(target_id) = grant.target_id {
                target_id == card_id
            } else if grant.filter.is_some() {
                true
            } else {
                false
            };

            if matches {
                result.push(grant);
            }
        }

        result
    }

    /// An unqualified permission can authorize opening a face-down exiled card
    /// without consulting its hidden characteristics. Exact target IDs and the
    /// zone are public authority; a face-name or characteristic filter is not.
    pub(crate) fn unqualified_exile_play_grants(
        &self,
        game: &crate::GameState,
        card_id: ObjectId,
        player: PlayerId,
    ) -> Vec<Grant> {
        let Some(card) = game.object(card_id).filter(|card| card.zone == Zone::Exile) else {
            return Vec::new();
        };
        self.grants
            .iter()
            .filter(|grant| !matches!(grant.source, GrantSource::StaticAbility { .. }))
            .cloned()
            .chain(self.static_grants(game))
            .filter(|grant| {
                if !matches!(grant.grantable, Grantable::PlayFrom)
                    || grant.player != player
                    || grant.zone != Zone::Exile
                    || !grant.source.is_valid(game)
                    || !self.shared_usage_is_available(grant.shared_usage_id)
                    || grant
                        .available_starting_turn
                        .is_some_and(|turn| game.turn.turn_number < turn)
                    || grant.required_face_name.is_some()
                    || grant.play_from_constraints.top_card_only
                    || !grant_usage_limit_allows(
                        game,
                        player,
                        grant.permission_identity.as_ref(),
                        grant.usage_limit,
                    )
                {
                    return false;
                }
                if let Some(filter) = &grant.filter {
                    let mut unqualified = filter.clone();
                    if unqualified
                        .zone
                        .take()
                        .is_some_and(|zone| zone != Zone::Exile)
                    {
                        return false;
                    }
                    // The existing unmarked source pool is an object-history
                    // relation, not a hidden card quality. Preserve that prior
                    // route without granting it a new definition/acquisition pair.
                    if !unqualified.tagged_constraints.is_empty() {
                        // "cards they exiled with this" (this turn) is the
                        // same object-history relation, scoped to the exiler.
                        let source_id = grant.source.source_id();
                        let exiler_scoped = |constraint: &crate::target::TaggedObjectConstraint| {
                            constraint.relation == crate::target::TaggedOpbjectRelation::IsTaggedObject
                                && match constraint.tag.as_str() {
                                    crate::tag::SOURCE_EXILED_BY_YOU_TAG =>
                                        game.exiled_with_source_by_player(source_id, card_id, player),
                                    crate::tag::SOURCE_EXILED_BY_YOU_THIS_TURN_TAG =>
                                        game.exiled_with_source_by_player_this_turn(source_id, card_id, player),
                                    _ => false,
                                }
                        };
                        if !unqualified.tagged_constraints.iter().all(|constraint| {
                            (constraint.tag.as_str() == crate::tag::SOURCE_EXILED_TAG
                                && constraint.relation
                                    == crate::target::TaggedOpbjectRelation::IsTaggedObject)
                                || exiler_scoped(constraint)
                        }) || !game
                            .get_exiled_with_source_links(grant.source.source_id())
                            .contains(&card_id)
                        {
                            return false;
                        }
                        unqualified.tagged_constraints.clear();
                    }
                    if unqualified != ObjectFilter::default() {
                        return false;
                    }
                }
                match grant.target_id {
                    Some(target) => {
                        target == card_id || grant.target_stable_id == Some(card.stable_id)
                    }
                    None => grant.filter.is_some(),
                }
            })
            .collect()
    }

    /// Check if a card has a specific granted ability.
    pub fn card_has_granted_ability(
        &self,
        game: &crate::game_state::GameState,
        card_id: ObjectId,
        card_zone: Zone,
        player: PlayerId,
        ability: &StaticAbility,
    ) -> bool {
        self.get_grants_for_card(game, card_id, card_zone, player)
            .iter()
            .any(|grant| match &grant.grantable {
                Grantable::Ability(a) => a == ability,
                _ => false,
            })
    }

    /// Check if a card has been granted "play from zone" (Yawgmoth's Will, etc.).
    pub fn card_can_play_from_zone(
        &self,
        game: &crate::game_state::GameState,
        card_id: ObjectId,
        zone: Zone,
        player: PlayerId,
    ) -> bool {
        self.get_grants_for_card(game, card_id, zone, player)
            .iter()
            .any(|grant| matches!(grant.grantable, Grantable::PlayFrom))
    }

    /// Get all granted alternative casting methods for a card.
    pub fn granted_alternative_casts_for_card(
        &self,
        game: &crate::game_state::GameState,
        card_id: ObjectId,
        zone: Zone,
        player: PlayerId,
    ) -> Vec<GrantedAlternativeCast> {
        let mut grants = self.get_grants_for_card(game, card_id, alternative_cast_grant_zone(zone), player)
            .into_iter()
            .filter_map(|grant| materialize_granted_alternative_cast(game, card_id, grant))
            .chain(game.plotted_cast_permission(card_id, zone, player))
            .chain(game.object(card_id).and_then(|card| game.foretold_face_cast_permission(card, zone, player)))
            .collect();
        if let Some(card) = game.object(card_id) {
            append_jump_start_prices(card, &mut grants);
        }
        grants
    }

    /// Get all "play from zone" grants for a card.
    pub fn granted_play_from_for_card(
        &self,
        game: &crate::game_state::GameState,
        card_id: ObjectId,
        zone: Zone,
        player: PlayerId,
    ) -> Vec<GrantedPlayFrom> {
        self.get_grants_for_card(game, card_id, zone, player)
            .into_iter()
            .filter_map(|grant| match grant.grantable {
                Grantable::PlayFrom => Some(GrantedPlayFrom {
                    permission_identity: grant.permission_identity,
                    source_id: grant.source.source_id(),
                    zone: grant.zone,
                    usage_limit: grant.usage_limit,
                    shared_usage_id: grant.shared_usage_id,
                    constraints: grant.play_from_constraints.clone(),
                }),
                _ => None,
            })
            .collect()
    }

    /// A source-only action uses its first available unlimited permission, or
    /// its first available limited permission. Shared-budget selection already
    /// gives an unlimited matching permission precedence. Capture this record
    /// before movement, so constraints, riders and usage refer to the same grant.
    pub(crate) fn selected_play_from_grant_for_card(
        &self,
        game: &crate::game_state::GameState,
        card_id: ObjectId,
        zone: Zone,
        player: PlayerId,
        source_id: ObjectId,
    ) -> Option<Grant> {
        self.selected_play_from_grant_for_card_view(
            game,
            card_id,
            game.object(card_id),
            zone,
            player,
            source_id,
        )
    }

    pub(crate) fn selected_play_from_grant_for_card_view(
        &self,
        game: &crate::game_state::GameState,
        card_id: ObjectId,
        card: Option<&crate::object::Object>,
        zone: Zone,
        player: PlayerId,
        source_id: ObjectId,
    ) -> Option<Grant> {
        let grants = self
            .get_grants_for_card_view(game, card_id, card, zone, player)
            .into_iter()
            .filter(|grant| {
                grant.source.source_id() == source_id
                    && matches!(grant.grantable, Grantable::PlayFrom)
            })
            // New permission-local mana readers need an exact selection.
            // Source-only actions retain their existing unmarked alternatives.
            .filter(|grant| !grant.play_from_constraints.requires_exact_selection())
            .filter(|grant| {
                grant_usage_limit_allows(
                    game,
                    player,
                    grant.permission_identity.as_ref(),
                    grant.usage_limit,
                )
            })
            .collect::<Vec<_>>();
        grants
            .iter()
            .find(|grant| grant.shared_usage_id.is_none() && grant.usage_limit.is_none())
            .cloned()
            .or_else(|| grants.into_iter().next())
    }

    /// Extra rules for the precise play-from grant selected by a spell action.
    pub fn play_from_constraints_for_card(
        &self,
        game: &crate::game_state::GameState,
        card_id: ObjectId,
        zone: Zone,
        player: PlayerId,
        source_id: ObjectId,
    ) -> PlayFromConstraints {
        self.get_grants_for_card(game, card_id, zone, player)
            .into_iter()
            .find(|grant| {
                grant.source.source_id() == source_id
                    && matches!(grant.grantable, Grantable::PlayFrom)
                    && !grant.play_from_constraints.requires_exact_selection()
            })
            .map(|grant| grant.play_from_constraints)
            .unwrap_or_default()
    }

    /// A land action does not currently ask the player to choose among
    /// equivalent play permissions. Therefore the land is constrained only
    /// when every active permission that could authorize this play says it
    /// enters tapped.
    pub fn land_play_from_permissions_enters_tapped(
        &self,
        game: &crate::game_state::GameState,
        card_id: ObjectId,
        zone: Zone,
        player: PlayerId,
    ) -> bool {
        let grants = self
            .get_grants_for_card(game, card_id, zone, player)
            .into_iter()
            .filter(|grant| matches!(grant.grantable, Grantable::PlayFrom))
            .collect::<Vec<_>>();
        !grants.is_empty()
            && grants
                .iter()
                .all(|grant| grant.play_from_constraints.lands_enter_tapped)
    }

    /// Capture expired condition durations before mutating the registry.
    pub(crate) fn failed_control_duration_permissions(&self, game: &crate::game_state::GameState) -> std::collections::HashSet<GrantPermissionIdentity> {
        self.grants.iter().filter(|grant| matches!(&grant.source,
            GrantSource::EffectWhilePlayerControls { expires_when_false: true, .. }
                | GrantSource::EffectWhileControlled { .. }) && !grant.source.is_valid(game))
            .filter_map(|grant| grant.permission_identity.clone()).collect()
    }
    pub(crate) fn expire_permission_identities(&mut self, expired: &std::collections::HashSet<GrantPermissionIdentity>) {
        if expired.is_empty() { return; }
        self.grants.retain(|grant| !grant.permission_identity.as_ref().is_some_and(|id| expired.contains(id)));
        self.cleanup_orphaned_shared_usage();
    }

    /// Remove all grants from a specific source.
    pub fn remove_grants_from_source(&mut self, source_id: ObjectId) {
        self.grants.retain(|grant| {
            !matches!(&grant.source,
                GrantSource::Effect { source_id: sid, .. } |
                GrantSource::EffectUntilPlayerNextTurnStart { source_id: sid, .. } |
                GrantSource::EffectUntilPlayerNextTurnEnd { source_id: sid, .. } |
                GrantSource::EffectUntilPlayerNextEndStep { source_id: sid, .. } |
                GrantSource::EffectWhileControlled { source_id: sid, .. } |
                GrantSource::EffectWhileStableCardOnTopOfLibrary { source_id: sid, .. } |
                GrantSource::EffectDuringTurnsCounterPutOnSource { source_id: sid, .. } |
                GrantSource::EffectDuringTurnsAttackedWith { source_id: sid, .. } |
                GrantSource::EffectDuringTurnsCastAnotherSpell { source_id: sid, .. } |
                GrantSource::EffectWhilePlayerControls { source_id: sid, .. } |
                GrantSource::EffectWhileSourceOnBattlefield { source_id: sid } |
                GrantSource::StaticAbility { source_id: sid }
                if *sid == source_id
            )
        });
        self.cleanup_orphaned_shared_usage();
    }

    /// Clamp turn-relative grants when their duration player leaves the game.
    /// CR 800.4m makes these effects last until that player's next turn would
    /// have begun, rather than allowing the precomputed turn number to drift to
    /// a later surviving player's turn.
    pub fn prepare_for_departing_player(&mut self, player: PlayerId, expires_end_of_turn: u32) {
        for grant in &mut self.grants {
            if let GrantSource::EffectUntilPlayerNextTurnStart {
                duration_player,
                departure_boundary,
                ..
            } = &mut grant.source
                && *duration_player == player
            {
                *departure_boundary = Some(expires_end_of_turn.saturating_add(1));
            }
            if let GrantSource::EffectUntilPlayerNextTurnEnd {
                duration_player,
                expires_end_of_turn: grant_expiry,
                departure_clamped,
                ..
            } = &mut grant.source
                && *duration_player == player
            {
                *grant_expiry = (*grant_expiry).min(expires_end_of_turn);
                *departure_clamped = true;
            }
            if let GrantSource::EffectUntilPlayerNextEndStep {
                duration_player,
                departure_boundary,
                ..
            } = &mut grant.source
                && *duration_player == player
            {
                *departure_boundary = Some(expires_end_of_turn.saturating_add(1));
            }
        }
    }

    pub fn expire_at_turn_start(&mut self, turn: u32, active_players: &[PlayerId]) {
        // Grants are always created during an earlier turn, so this is a turn
        // after the grant's creation: if the duration player is taking it,
        // it is that player's "next turn" (CR 500.7 extra turns included).
        for grant in &mut self.grants {
            match &mut grant.source {
                GrantSource::EffectUntilPlayerNextTurnEnd {
                    duration_player,
                    expires_end_of_turn,
                    departure_clamped: false,
                    ..
                } => {
                    if active_players.contains(duration_player) {
                        *expires_end_of_turn = turn;
                    } else if *expires_end_of_turn == turn {
                        // The predicted turn went to someone else (an extra
                        // turn was inserted); wait for the player's real turn.
                        *expires_end_of_turn = u32::MAX;
                    }
                }
                GrantSource::EffectUntilPlayerNextEndStep {
                    duration_player,
                    final_turn: final_turn @ None,
                    ..
                } if active_players.contains(duration_player) => {
                    *final_turn = Some(turn);
                }
                _ => {}
            }
        }
        self.grants.retain(|grant| match &grant.source {
            GrantSource::EffectUntilPlayerNextTurnStart {
                duration_player,
                created_turn,
                departure_boundary,
                ..
            } => departure_boundary.map_or(
                !(turn > *created_turn && active_players.contains(duration_player)),
                |boundary| turn < boundary,
            ),
            _ => true,
        });
        self.cleanup_orphaned_shared_usage();
    }

    /// Remove grants tied to a physical card's continuous presence in a zone.
    pub fn remove_stable_card_grants_for_zone(&mut self, stable_id: StableId, zone: Zone) {
        self.grants
            .retain(|grant| grant.target_stable_id != Some(stable_id) || grant.zone != zone);
        self.cleanup_orphaned_shared_usage();
    }

    /// Clean up expired grants (call at end of turn).
    pub fn cleanup_expired(&mut self, turn_number: u32, battlefield: &[ObjectId]) {
        self.grants.retain(|grant| match &grant.source {
            GrantSource::EffectUntilPlayerNextTurnStart {
                departure_boundary, ..
            } => departure_boundary.is_none_or(|boundary| turn_number.saturating_add(1) < boundary),
            GrantSource::EffectUntilPlayerNextEndStep {
                final_turn,
                departure_boundary,
                ..
            } => {
                departure_boundary.is_none_or(|boundary| turn_number.saturating_add(1) < boundary)
                    && final_turn.is_none_or(|final_turn| final_turn > turn_number)
            }
            GrantSource::Effect {
                expires_end_of_turn,
                ..
            }
            | GrantSource::EffectUntilPlayerNextTurnEnd {
                expires_end_of_turn,
                ..
            }
            | GrantSource::EffectWhileStableCardOnTopOfLibrary {
                expires_end_of_turn,
                ..
            } => *expires_end_of_turn > turn_number,
            GrantSource::StaticAbility { source_id }
            | GrantSource::EffectWhileSourceOnBattlefield { source_id }
            | GrantSource::EffectWhileControlled { source_id, .. } => {
                battlefield.contains(source_id)
            }
            GrantSource::EffectUntilSourceExilesAnother { .. }
            | GrantSource::EffectDuringTurnsCounterPutOnSource { .. }
            | GrantSource::EffectDuringTurnsAttackedWith { .. }
            | GrantSource::EffectDuringTurnsCastAnotherSpell { .. }
            | GrantSource::EffectWhilePlayerControls { .. } => true,
        });
        self.cleanup_orphaned_shared_usage();
    }

    /// A for-as-long-as presence duration cannot resume after phase-in, even
    /// if no permission query happened while the source was phased out.
    pub(crate) fn expire_source_presence_for_phasing(&mut self, sources: &[ObjectId]) {
        self.grants.retain(|grant| !matches!(&grant.source,
            GrantSource::EffectWhileSourceOnBattlefield { source_id } if sources.contains(source_id)));
        self.cleanup_orphaned_shared_usage();
    }

    fn cleanup_orphaned_shared_usage(&mut self) {
        let live = self
            .grants
            .iter()
            .filter_map(|grant| grant.shared_usage_id)
            .collect::<std::collections::HashSet<_>>();
        self.shared_usage_remaining
            .retain(|shared_usage_id, _| live.contains(shared_usage_id));
    }

    /// Continuous private inspection attached to a resolving top permission.
    /// This is independent of whether a particular top currently matches the
    /// play filter. The beneficiary and duration were fixed at resolution.
    pub fn grants_private_library_top_view(
        &self,
        game: &crate::game_state::GameState,
        player: PlayerId,
    ) -> bool {
        self.grants_private_library_top_view_of(game, player, player)
    }

    /// Continuous private inspection of `subject`'s library top granted to
    /// `viewer` by a resolving top permission. A permission over another
    /// player's library ("look at the top card of their library any time")
    /// names that library by its locked owner; it never reveals the
    /// beneficiary's own top.
    pub fn grants_private_library_top_view_of(
        &self,
        game: &crate::game_state::GameState,
        viewer: PlayerId,
        subject: PlayerId,
    ) -> bool {
        game.player(viewer)
            .is_some_and(|player| player.is_in_game())
            && self.grants.iter().any(|grant| {
                let owner = grant.filter.as_ref().and_then(|filter| match &filter.owner {
                    Some(crate::target::PlayerFilter::Specific(owner)) => Some(*owner),
                    _ => None,
                });
                grant.player == viewer
                    && owner.unwrap_or(viewer) == subject
                    && grant.zone == Zone::Library
                    && grant.play_from_constraints.may_look_at_top
                    && grant.source.is_valid(game)
                    && grant
                        .available_starting_turn
                        .is_none_or(|turn| game.turn.turn_number >= turn)
            })
    }

    /// Snapshot currently active grants, including static grants computed on demand.
    pub fn active_grants(&self, game: &crate::game_state::GameState) -> Vec<Grant> {
        let mut active: Vec<Grant> = self
            .grants
            .iter()
            .filter(|grant| {
                !matches!(grant.source, GrantSource::StaticAbility { .. })
                    && grant.source.is_valid(game)
                    && self.shared_usage_is_available(grant.shared_usage_id)
                    && grant
                        .available_starting_turn
                        .is_none_or(|turn| game.turn.turn_number >= turn)
            })
            .cloned()
            .collect();
        active.extend(self.static_grants(game));
        active
    }

    /// Classify a zone card against one pass-local active-grant snapshot.
    /// This avoids rebuilding static grants once per rendered card.
    pub fn zone_card_grant_kinds_from_snapshot(
        &self,
        game: &crate::game_state::GameState,
        card_id: ObjectId,
        zone: Zone,
        player: PlayerId,
        grants: &[Grant],
    ) -> (bool, bool) {
        let card = game.object(card_id);
        let ctx = game.filter_context_for(player, None);
        let mut kinds = (false, false);
        for grant in grants
            .iter()
            .filter(|grant| grant.player == player && grant.zone == zone)
        {
            let applies = if let Some(target) = grant.target_id {
                target == card_id
                    || (!matches!(grant.source, GrantSource::StaticAbility { .. })
                        && grant
                            .target_stable_id
                            .zip(card.map(|card| card.stable_id))
                            .is_some_and(|(expected, actual)| expected == actual))
            } else if let (Some(filter), Some(card)) = (&grant.filter, card) {
                let frame = grant_filter_context(&ctx, grant, game);
                filter.matches(card, &frame, game)
                    || top_spell_can_meet_minimum(game, grant, card, &frame)
            } else {
                false
            };
            if !applies
                || !grant_card_conditions_match(game, grant, card_id)
                || grant.filter.as_ref().is_some_and(|filter| {
                    card.is_none_or(|card| {
                        let frame = grant_filter_context(&ctx, grant, game);
                        !filter.matches(card, &frame, game)
                            && !top_spell_can_meet_minimum(game, grant, card, &frame)
                    })
                })
            {
                continue;
            }
            if matches!(grant.grantable, Grantable::PlayFrom) {
                kinds.0 = true;
            } else if !kinds.1
                && materialize_granted_alternative_cast(game, card_id, grant.clone()).is_some()
            {
                kinds.1 = true;
            }
            if kinds.0 && kinds.1 {
                break;
            }
        }
        kinds
    }

    fn static_grants(&self, game: &crate::game_state::GameState) -> Vec<Grant> {
        self.collect_static_grants(game).0
    }

    /// Current entitlement, before CR 406.3 turns it into durable per-card
    /// viewer knowledge. It is never a play authority after this scope ends.
    pub(crate) fn linked_exile_inspection_entitlements(
        &self,
        game: &crate::GameState,
    ) -> Vec<(ObjectId, PlayerId)> {
        // Apply the same absence proof as collect_static_grants before
        // fetching characteristics for every permanent. During discovery
        // retain the original per-source check.
        if game.continuous_state_is_clean()
            && crate::continuous::characteristic_memo_context(game).is_none()
            && !game.has_merged_permanents()
            && !game.board_may_hold_static_grants(&game.cached_continuous_effects_snapshot_arc())
        {
            return Vec::new();
        }
        // Only a battlefield source's static inspection pair entitles anyone
        // (see `collect_static_grants`); most boards have none, and then the
        // whole static-grant collection would be discarded.
        let may_entitle = game.battlefield.iter().any(|&id| {
            if game.is_phased_out(id) {
                return false;
            }
            let Some(chars) = game.calculated_characteristics_arc(id) else {
                return true;
            };
            // An exiler-scoped look permission ("Each player may look at
            // cards they exiled with this enchantment", Shared Fate) entitles
            // its beneficiaries as well as a paired inspection does.
            let entitles = |s: &crate::static_abilities::StaticAbility| {
                s.source_exiled_inspection_pair().is_some()
                    || s.grant_spec().is_some_and(|spec| spec.may_look_at_linked_exile)
            };
            chars.abilities.iter().any(|ability| {
                matches!(&ability.kind, crate::ability::AbilityKind::Static(s) if entitles(s))
            }) || chars.static_abilities.iter().any(entitles)
        });
        if !may_entitle {
            return Vec::new();
        }
        self.collect_static_grants(game).1
    }

    fn collect_static_grants(
        &self,
        game: &crate::game_state::GameState,
    ) -> (Vec<Grant>, Vec<(ObjectId, PlayerId)>) {
        let can_cache = game.continuous_state_is_clean()
            && crate::continuous::nested_regeneration_context(game).is_none();
        let cache_key = can_cache.then(|| {
            (
                game.mutation_revision_for_fingerprint(),
                game.effect_store.continuous_effects.revision(),
                game.continuous_context_revision(),
                game.turn.turn_number,
                game.turn.active_player,
                game.turn.phase,
                game.turn.step,
            )
        });
        if let Some((mr, er, cr, tn, ap, ph, st)) = cache_key {
            if let Some(entry) = self.static_grants_cache.borrow().as_ref() {
                if entry.mutation_revision == mr
                    && entry.effects_revision == er
                    && entry.context_revision == cr
                    && entry.turn_number == tn
                    && entry.active_player == ap
                    && entry.phase == ph
                    && entry.step == st
                {
                    return (entry.grants.clone(), entry.inspection.clone());
                }
            }
        }
        let result = self.collect_static_grants_uncached(game);
        if let Some((mr, er, cr, tn, ap, ph, st)) = cache_key {
            *self.static_grants_cache.borrow_mut() = Some(StaticGrantsCache {
                mutation_revision: mr,
                effects_revision: er,
                context_revision: cr,
                turn_number: tn,
                active_player: ap,
                phase: ph,
                step: st,
                grants: result.0.clone(),
                inspection: result.1.clone(),
            });
        }
        result
    }

    fn collect_static_grants_uncached(
        &self,
        game: &crate::game_state::GameState,
    ) -> (Vec<Grant>, Vec<(ObjectId, PlayerId)>) {
        use crate::ability::AbilityKind;
        use crate::game_loop::player_matches_filter_with_combat;

        let mut grants = Vec::new();
        let mut inspection = Vec::new();

        // Outside a nested derivation the effects are the ones every read
        // below derives against.
        let effects = crate::continuous::nested_regeneration_context(game)
            .is_none()
            .then(|| game.try_all_continuous_effects_arc().ok())
            .flatten();
        // Nothing on the board grants a permission and no live effect can
        // add one: skip reading every object's characteristics.
        if let Some(effects) = effects.as_deref()
            && !game.board_may_hold_static_grants(effects)
        {
            return (grants, inspection);
        }
        let mut collect_from_source = |source_id: ObjectId, source_is_battlefield: bool| {
            if source_is_battlefield && game.is_phased_out(source_id) {
                return;
            }
            let Some(source) = game.object(source_id) else {
                return;
            };

            let controller = game.controller_of(source);

            // A split card outside the battlefield and stack also carries the
            // other half's self-grants, such as aftermath's "you may cast this
            // half from your graveyard" (CR 702.127a, 709.3). Those grants are
            // restricted to that face explicitly, not by the combined
            // off-stack card's names.
            let linked_half = (!source_is_battlefield
                && source.zone != Zone::Stack
                && source.linked_face_layout == crate::card::LinkedFaceLayout::Split)
                .then(|| {
                    game.linked_face_definition_by_name_or_id(
                        source.other_face_name.as_deref(),
                        source.other_face,
                    )
                })
                .flatten();
            // Only static abilities grant anything below. A graveyard card
            // whose abilities are its printed ones, none of them static, has
            // nothing to collect.
            if linked_half.is_none()
                && let Some(effects) = effects.as_deref()
                && !crate::continuous::shared_printed_abilities(source, game.turn.turn_number, game)
                    .iter()
                    .any(|ability| matches!(ability.kind, AbilityKind::Static(_)))
                && crate::continuous::hidden_card_keeps_printed_abilities(game, source, effects)
            {
                #[cfg(feature = "paranoid-invariants")]
                assert!(
                    game.current_characteristics(source_id).is_none_or(|chars| !chars
                        .abilities
                        .iter()
                        .any(|ability| matches!(ability.kind, AbilityKind::Static(_)))),
                    "printed-ability grant scan disagrees with the layer calculation for {source_id:?}",
                );
                return;
            }
            let Some(characteristics) = game.current_characteristics_shared(source_id) else {
                return;
            };
            let linked_half_abilities = linked_half
                .as_ref()
                .map(|def| {
                    def.abilities
                        .iter()
                        .enumerate()
                        .map(|(slot, ability)| {
                            (
                                ability,
                                Some(def.card.name.to_string()),
                                GrantPermissionIdentity::LinkedFace {
                                    source: source_id,
                                    face: def.card.id,
                                    slot,
                                },
                            )
                        })
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            let printed = characteristics.abilities.iter().enumerate().filter_map(|(slot, ability)| {
                let Some(origin) = characteristics.abilities.origin(slot).cloned() else {
                    if source_is_battlefield && ability.functions_in(&source.zone)
                        && let AbilityKind::Static(ability) = &ability.kind
                        && (ability.source_exiled_inspection_pair().is_some()
                            || ability.grant_spec().is_some_and(|spec| spec.requires_linked_exile_pair || spec.may_look_at_linked_exile || spec.linked_exile_pair.is_some() || spec.linked_exile_class_level.is_some() || !spec.cast_mana_spend_mode.is_normal()))
                    {
                        game.record_token_resource_failure(&crate::effects::ExecutionError::IncompleteEvidence(
                            "linked static permission omitted its rules-text acquisition; native recovery or replay required".into()));
                    }
                    return None;
                };
                // Combined off-stack split characteristics include the other
                // half's text. Its grants are collected below with the face's
                // own identity; treating them as this face's printed slots
                // would also authorize casting the wrong half.
                if linked_half.is_some()
                    && matches!(&origin, crate::continuous::AbilityOrigin::Printed(slot)
                        if *slot >= source.abilities.len())
                {
                    return None;
                }
                let printed_face = matches!(&origin, crate::continuous::AbilityOrigin::Printed(_)).then_some(source.card).flatten();
                Some((ability, None, GrantPermissionIdentity::Static { source: source_id, origin, printed_face }))
            });
            for (ability, half_name, permission_identity) in printed.chain(linked_half_abilities) {
                let AbilityKind::Static(s) = &ability.kind else {
                    continue;
                };
                if !s.is_active(game, source_id) {
                    continue;
                }
                if let Some(pair) = s.source_exiled_inspection_pair() {
                    if !source_is_battlefield || !ability.functions_in(&source.zone) {
                        continue;
                    }
                    match linked_exile_targets_for_identity(game, pair, &permission_identity) {
                        Ok(members) => inspection
                            .extend(members.into_iter().map(|member| (member, controller))),
                        Err(error) => game.record_token_resource_failure(&error),
                    }
                    continue;
                }
                let Some(spec) = s.grant_spec() else {
                    continue;
                };
                if !spec.cast_mana_spend_mode.is_normal()
                    && !matches!(spec.grantable, Grantable::PlayFrom)
                {
                    game.record_token_resource_failure(
                        &crate::effects::ExecutionError::IncompleteEvidence(
                            "permission-local mana requires a plain play permission".into(),
                        ),
                    );
                    continue;
                }
                if matches!(spec.grantable, Grantable::AlternativePrice { .. })
                    && !ability.functions_in(&source.zone)
                {
                    continue;
                }
                if half_name.is_some() && !(spec.filter.source && spec.zone == source.zone) {
                    continue;
                }

                let is_source_self_grant = spec.filter.source;
                if !source_is_battlefield
                    && source.zone != Zone::Command
                    && (!is_source_self_grant || spec.zone != source.zone)
                {
                    continue;
                }

                if (spec.requires_linked_exile_pair
                    || spec.may_look_at_linked_exile
                    || spec.linked_exile_pair.is_some()
                    || spec.linked_exile_class_level.is_some()
                    || !spec.cast_mana_spend_mode.is_normal())
                    && !ability.functions_in(&source.zone)
                {
                    continue;
                }
                // "Each player may look at cards they exiled with this ...":
                // the pool is the source's links narrowed per beneficiary by
                // the recorded exiler, not a definition-local exile pair.
                let exiler_scoped = has_exiler_scoped_pool(&spec.filter)
                    && !spec.requires_linked_exile_pair
                    && spec.linked_exile_pair.is_none()
                    && spec.linked_exile_class_level.is_none();
                let linked_targets = if exiler_scoped {
                    None
                } else {
                    match static_linked_exile_targets(game, &spec, &permission_identity) {
                        Ok(targets) => targets,
                        Err(error) => {
                            game.record_token_resource_failure(&error);
                            continue;
                        }
                    }
                };
                if exiler_scoped && spec.may_look_at_linked_exile {
                    let combat = game.combat.as_ref();
                    for player in game.players.iter().filter(|player| {
                        player.is_in_game()
                            && match &spec.beneficiary {
                                crate::target::PlayerFilter::TaggedPlayer(_) => spec.beneficiary.matches_player(player.id,
                                    &source_filter_context(&game.filter_context_for(controller,Some(source_id)),source_id,game)),
                                _=>player_matches_filter_with_combat(player.id,&spec.beneficiary,game,controller,combat),
                            }
                    }) {
                        let ctx = source_filter_context(
                            &game.filter_context_for(player.id, None), source_id, game);
                        for &member in game.get_exiled_with_source_links(source_id) {
                            if game.object(member).is_some_and(|object| {
                                object.zone == Zone::Exile && spec.filter.matches(object, &ctx, game)
                            }) {
                                inspection.push((member, player.id));
                            }
                        }
                    }
                }
                for mut spec in spec.zone_specs() {
                    if linked_targets.is_some() {
                        // The exact member ObjectId becomes a conjunctive target.
                        // Never resolve this relation again against source-wide links.
                        spec.filter.tagged_constraints.retain(|constraint| {
                            !(constraint.tag.as_str() == crate::tag::SOURCE_EXILED_TAG
                                && constraint.relation
                                    == crate::target::TaggedOpbjectRelation::IsTaggedObject)
                        });
                    }
                    let targets = linked_targets
                        .as_ref()
                        .map(|members| members.iter().copied().map(Some).collect::<Vec<_>>())
                        .unwrap_or_else(|| vec![is_source_self_grant.then_some(source_id)]);
                    let combat = game.combat.as_ref();
                    for player in game.players.iter().filter(|player| {
                        player.is_in_game()
                            && match &spec.beneficiary {
                                crate::target::PlayerFilter::TaggedPlayer(_) => spec.beneficiary.matches_player(player.id,
                                    &source_filter_context(&game.filter_context_for(controller,Some(source_id)),source_id,game)),
                                _=>player_matches_filter_with_combat(player.id,&spec.beneficiary,game,controller,combat),
                            }
                    }) {
                        for &target_id in &targets {
                            if spec.may_look_at_linked_exile
                                && let Some(member) = target_id
                            {
                                inspection.push((member, player.id));
                            }
                            grants.push(Grant {
                                acquired_at: None,
                                permission_identity: Some(permission_identity.clone()),
                                target_id,
                                target_stable_id: None,
                                filter: (spec.filter != ObjectFilter::source()).then(|| {
                                    let mut filter = normalize_grant_filter(spec.filter.clone());
                                    // "Cast spells from your hand" (Omniscience,
                                    // Omnipresence) compiles to a Hand-zone card filter
                                    // without an owner. "Your hand" is the beneficiary's
                                    // own, so another player's hand opened by Sen Triplets
                                    // is not covered (CR 402.1, 601.3). Zone-less "spells
                                    // you cast" permissions (Jodah, Dracogenesis) still
                                    // cover a spell cast from any hand.
                                    if spec.zone == Zone::Hand
                                        && !is_source_self_grant
                                        && filter.zone == Some(Zone::Hand)
                                        && filter.owner.is_none()
                                    {
                                        filter.owner =
                                            Some(crate::target::PlayerFilter::Specific(player.id));
                                    }
                                    filter
                                }),
                                zone: spec.zone,
                                player: player.id,
                                grantable: spec.grantable.clone(),
                                usage_limit: spec.usage_limit,
                                available_starting_turn: None,
                                required_face_name: (is_source_self_grant
                                    && source.linked_face_layout
                                        == crate::card::LinkedFaceLayout::Split)
                                    .then(|| {
                                        half_name.clone().unwrap_or_else(|| source.name.to_string())
                                    }),
                                play_from_constraints: PlayFromConstraints {
                                    top_card_only: spec.top_card_only,
                                    instant_timing: spec.instant_timing,
                                    may_look_at_top: spec.may_look_at_top,
                                    cast_mana_spend_mode: spec.cast_mana_spend_mode,
                                    max_total_mana_spent: spec.cast_max_total_mana,
                                    ..Default::default()
                                },
                                cast_this_way_grants: spec.cast_this_way_grants.clone(),
                                permanent_this_way_grants: spec.permanent_this_way_grants.clone(),
                                on_use_effects: spec.on_use_effects.clone(),
                                cast_this_way_filter: spec.cast_this_way_filter.clone(),
                                shared_usage_id: None,
                                ends_on_next_matching_cast: false,
                                source: GrantSource::StaticAbility { source_id },
                            });
                        }
                    }
                }
            }
        };

        for &perm_id in &game.battlefield {
            collect_from_source(perm_id, true);
        }

        // Each of these cards is read below; one batch replaces a
        // whole-board pass per card when a layer's dependency order may
        // reach them.
        let mut off_battlefield = Vec::new();
        for zone in [Zone::Graveyard, Zone::Exile, Zone::Command] {
            for_each_candidate_id_for_zone(game, Some(zone), |source_id| off_battlefield.push(source_id));
        }
        game.prewarm_off_battlefield_characteristics(&off_battlefield);

        for zone in [Zone::Graveyard, Zone::Exile, Zone::Command] {
            for_each_candidate_id_for_zone(game, Some(zone), |source_id| {
                if game
                    .object(source_id)
                    .is_some_and(|object| object.zone == Zone::Battlefield)
                {
                    return;
                }
                collect_from_source(source_id, false);
            });
        }

        (grants, inspection)
    }
}

pub(crate) fn grant_origin_matches(grant: &Grant, card_zone: Zone) -> bool {
    match &grant.grantable {
        Grantable::AlternativePrice { origin, .. } => origin.is_none_or(|zone| zone == card_zone),
        _ => grant.zone == card_zone,
    }
}

fn materialize_granted_alternative_cast(
    game: &crate::game_state::GameState,
    card_id: ObjectId,
    grant: Grant,
) -> Option<GrantedAlternativeCast> {
    let (method, usage_limit) = match grant.grantable {
        Grantable::AlternativeCast(method) => (method, None),
        Grantable::DerivedAlternativeCast(spec) => {
            let card = game.object(card_id)?;
            let usage_limit = spec.usage_limit();
            (
                materialize_derived_alternative_cast(card, spec, grant.source.source_id())?,
                usage_limit,
            )
        }
        Grantable::Ability(_) | Grantable::PlayFrom | Grantable::AlternativePrice { .. } => {
            return None;
        }
    };

    Some(GrantedAlternativeCast {
        permission_identity: grant.permission_identity,
        method,
        source_id: grant.source.source_id(),
        zone: grant.zone,
        usage_limit: usage_limit.or(grant.usage_limit),
        shared_usage_id: grant.shared_usage_id,
        constraints: grant.play_from_constraints,
        cast_this_way_grants: grant.cast_this_way_grants,
        permanent_this_way_grants: grant.permanent_this_way_grants,
        on_use_effects: grant.on_use_effects,
        cast_this_way_filter: grant.cast_this_way_filter,
    })
}

fn materialize_derived_alternative_cast(
    card: &crate::object::Object,
    spec: DerivedAlternativeCast,
    grant_source: ObjectId,
) -> Option<AlternativeCastingMethod> {
    spec.materialize_for_grant(card, grant_source)
}

fn normalize_grant_filter(mut filter: ObjectFilter) -> ObjectFilter {
    dedupe_vec(&mut filter.card_types);
    dedupe_vec(&mut filter.all_card_types);
    dedupe_vec(&mut filter.excluded_card_types);
    dedupe_vec(&mut filter.subtypes);
    dedupe_vec(&mut filter.excluded_subtypes);
    dedupe_vec(&mut filter.supertypes);
    dedupe_vec(&mut filter.excluded_supertypes);
    filter
}

/// A pool narrowed to the cards the evaluating player exiled with the source.
fn has_exiler_scoped_pool(filter: &ObjectFilter) -> bool {
    filter.tagged_constraints.iter().any(|constraint| {
        matches!(
            constraint.tag.as_str(),
            crate::tag::SOURCE_EXILED_BY_YOU_TAG | crate::tag::SOURCE_EXILED_BY_YOU_THIS_TURN_TAG
        ) && constraint.relation == crate::target::TaggedOpbjectRelation::IsTaggedObject
    })
}

fn has_linked_exile_pool(filter: &ObjectFilter) -> bool {
    filter.tagged_constraints.iter().any(|constraint| {
        constraint.tag.as_str() == crate::tag::SOURCE_EXILED_TAG
            && constraint.relation == crate::target::TaggedOpbjectRelation::IsTaggedObject
    })
}

/// Expand a static linked reader into exact live exile incarnations. Missing
/// pairing/acquisition/recovery state is an error, never a source-wide fallback.
fn static_linked_exile_targets(
    game: &crate::GameState,
    spec: &crate::grant::GrantSpec,
    identity: &GrantPermissionIdentity,
) -> Result<Option<Vec<ObjectId>>, crate::effects::ExecutionError> {
    if !spec.requires_linked_exile_pair
        && !spec.may_look_at_linked_exile
        && spec.linked_exile_pair.is_none()
        && spec.linked_exile_class_level.is_none()
    {
        return Ok(None);
    }
    if spec.zone != Zone::Exile
        || !spec.additional_zones.is_empty()
        || !has_linked_exile_pool(&spec.filter)
        || spec
            .filter
            .tagged_constraints
            .iter()
            .filter(|constraint| constraint.tag.as_str() == crate::tag::SOURCE_EXILED_TAG)
            .count()
            != 1
    {
        return Err(crate::effects::ExecutionError::IncompleteEvidence(
            "linked static permission omitted its typed pool relation".into(),
        ));
    }
    if spec.may_look_at_linked_exile {
        let mut pool = spec.filter.clone();
        pool.zone = None;
        pool.tagged_constraints
            .retain(|constraint| constraint.tag.as_str() != crate::tag::SOURCE_EXILED_TAG);
        if pool != ObjectFilter::default() {
            return Err(crate::effects::ExecutionError::IncompleteEvidence(
                "linked private inspection requires a proven complete paired-card pool".into(),
            ));
        }
    }
    if let Some(level) = spec.linked_exile_class_level {
        let bridged = match (spec.linked_exile_pair, identity) {
            (Some(pair), GrantPermissionIdentity::Static { source, origin, .. }) => {
                crate::linked_exile::has_class_linked_exile_bridge(*source, pair, level, origin)
            }
            _ => false,
        };
        if !bridged {
            return Err(crate::effects::ExecutionError::IncompleteEvidence(
                "linked Class permission omitted its exact level acquisition".into(),
            ));
        }
    }
    linked_exile_targets_for_identity(game, spec.linked_exile_pair, identity).map(Some)
}

/// Whether the object prints its own linked exile instruction. Such a source's
/// readers must prove their native pair; only a source with no producer of
/// its own (a token created by an external cache action) reads its
/// externally recorded "exiled with" links.
fn source_has_own_linked_exile_producer(game: &crate::GameState, source: ObjectId) -> bool {
    game.object(source).is_some_and(|object| object.abilities_slice().iter().any(|ability| match &ability.kind {
        crate::ability::AbilityKind::Triggered(triggered) => triggered.effects.linked_exile_pair.is_some(),
        crate::ability::AbilityKind::Activated(activated) => activated.effects.linked_exile_pair.is_some(),
        _ => false,
    }))
}

fn linked_exile_targets_for_identity(
    game: &crate::GameState,
    pair: Option<ironsmith_core::LinkedExilePair>,
    identity: &GrantPermissionIdentity,
) -> Result<Vec<ObjectId>, crate::effects::ExecutionError> {
    let owner = match identity {
        GrantPermissionIdentity::Static { source, origin, .. } =>
            crate::linked_exile::LinkedExileOwner::capture(*source, pair, Some(origin)),
        _ => None,
    };
    let Some(owner) = owner else {
        // A definition with no linked exile instruction of its own (a Memory
        // token created by a cache action) reads the cards an external
        // effect exiled with it (CR 607.2a, 701.80a).
        if pair.is_none()
            && let GrantPermissionIdentity::Static { source, .. } = identity
            && !source_has_own_linked_exile_producer(game, *source)
        {
            return Ok(game
                .get_exiled_with_source_links(*source)
                .iter()
                .copied()
                .filter(|member| game.object(*member).is_some_and(|object| object.zone == Zone::Exile))
                .collect());
        }
        return Err(crate::effects::ExecutionError::IncompleteEvidence(
            "linked static permission has no proven definition/acquisition pair; native recovery or replay required".into()));
    };
    Ok(game
        .linked_exile_pair_members(&owner)?
        .iter()
        .copied()
        .filter(|member| {
            game.object(*member)
                .is_some_and(|object| object.zone == Zone::Exile)
        })
        .collect())
}

// CR 601.3: test a proposed X spell using the least X that satisfies
// the permission. Preserve every other qualification, including the
// land/spell branches of a combined play permission.
fn top_spell_x(
    game: &crate::game_state::GameState,
    grant: &Grant,
    card: &crate::object::Object,
    ctx: &crate::filter::FilterContext,
) -> Option<u32> {
    if !grant.play_from_constraints.top_card_only || !matches!(grant.grantable, Grantable::PlayFrom)
        || grant.zone != Zone::Library || card.is_land() { return None; }
    let cost = card.mana_cost.as_ref().filter(|cost| cost.has_x())?;
    let xs = cost.mana_value_with_x(1).checked_sub(cost.mana_value()).filter(|n| *n > 0)?;
    let filter = grant.filter.as_ref()?;
    let mut proposed = card.clone();
    proposed.zone = grant.zone;
    let frame = ctx.clone().with_prospective_cast(card.id);
    std::iter::once(filter).chain(filter.any_of.iter()).filter_map(|branch| {
        let threshold = match branch.mana_value.as_ref()? {
            crate::filter::Comparison::GreaterThanOrEqual(n) => *n,
            crate::filter::Comparison::GreaterThan(n) => n.saturating_add(1),
            _ => return None,
        };
        let x = (threshold.max(0) as u32).saturating_sub(cost.mana_value()).div_ceil(xs);
        proposed.x_value = Some(x);
        filter.matches_non_recursive(&proposed, &frame, game).then_some(x)
    }).min()
}

pub(crate) fn top_spell_can_meet_minimum(
    game: &crate::game_state::GameState,
    grant: &Grant,
    card: &crate::object::Object,
    ctx: &crate::filter::FilterContext,
) -> bool {
    card.zone == Zone::Library && card.x_value.is_none()
        && top_spell_x(game, grant, card, ctx).is_some()
}

pub(crate) fn permission_minimum_x(
    game: &crate::game_state::GameState,
    caster: PlayerId,
    card: &crate::object::Object,
    method: &crate::alternative_cast::CastingMethod,
) -> u32 {
    let crate::alternative_cast::CastingMethod::PlayFrom {
        source, zone: Zone::Library, use_alternative: None,
    } = method.origin_method() else { return 0; };
    if !card.mana_cost.as_ref().is_some_and(|cost| cost.has_x()) { return 0; }
    let ctx = game.filter_context_for(caster, Some(*source));
    game.effect_store.grant_registry.active_grants(game).iter()
        .filter(|grant| grant.player == caster && grant.source.source_id() == *source
            && card.cast_grant_usage_identity.as_deref().is_none_or(|id| grant.permission_identity.as_ref() == Some(id)))
        .filter_map(|grant| top_spell_x(game, grant, card, &grant_filter_context(&ctx, grant, game)))
        .min().unwrap_or_default()
}

pub(crate) fn grant_filter_context(
    ctx: &crate::filter::FilterContext,
    grant: &Grant,
    game: &crate::game_state::GameState,
) -> crate::filter::FilterContext {
    let mut context=source_filter_context(ctx, grant.source.source_id(), game);
    if matches!(&grant.source,GrantSource::StaticAbility {..}) {
        context.iterated_player.get_or_insert(grant.player);
    }
    context
}

/// A permission's card filter context: its source and that source's linked
/// exile pool, for the evaluating player's "you".
fn source_filter_context(
    ctx: &crate::filter::FilterContext,
    source_id: ObjectId,
    game: &crate::game_state::GameState,
) -> crate::filter::FilterContext {
    let mut ctx = ctx.clone();
    ctx.source = Some(source_id);
    if let Some(crate::object::AttachmentTarget::Player(player))=game.object(source_id).and_then(|source|source.attached_to) {
        ctx.tagged_players.insert("enchanted".into(),vec![player]);
    }
    let source_exiled = game
        .get_exiled_with_source_links(source_id)
        .iter()
        .filter_map(|id| {
            game.object(*id)
                .map(|object| crate::snapshot::ObjectSnapshot::from_object(object, game))
        })
        .collect::<Vec<_>>();
    if !source_exiled.is_empty() {
        ctx.tagged_objects
            .insert(crate::tag::SOURCE_EXILED_TAG.into(), source_exiled);
    }
    ctx
}

fn dedupe_vec<T: Eq + std::hash::Hash + Copy>(values: &mut Vec<T>) {
    use std::collections::HashSet;
    let mut seen = HashSet::new();
    values.retain(|value| seen.insert(*value));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ability::Ability;
    use crate::alternative_cast::AlternativeCastingMethod;
    use crate::card::CardBuilder;
    use crate::events::{KeywordActionEvent, KeywordActionKind, RawEvent};
    use crate::ids::{ObjectId, PlayerId};
    use crate::mana::ManaCost;
    use crate::provenance::ProvNodeId;
    use crate::snapshot::ObjectSnapshot;
    use crate::tag::{SURVEILLED_THIS_TURN_TAG, TagKey};
    use crate::target::PlayerFilter;
    use crate::types::CardType;
    use std::collections::HashMap;

    #[test]
    fn native_clone_preserves_exhausted_shared_budgets_and_allocator_gaps() {
        let mut original = GrantRegistry::new();
        let exhausted = original.create_shared_usage_budget(1);
        let unused = original.create_shared_usage_budget(3);
        original.grant_play_from_to_card_in_shared_budget(
            ObjectId::from_raw(10), None, Zone::Exile, PlayerId::from_index(0),
            PlayFromConstraints::default(),
            GrantSource::until_end_of_turn(ObjectId::from_raw(11), 4), exhausted,
        );
        assert!(original.consume_shared_usage(exhausted));
        let mut restored = original.clone();
        assert!(!restored.consume_shared_usage(exhausted));
        assert!(restored.consume_shared_usage(unused));
        assert_eq!(original.shared_usage_remaining.get(&unused), Some(&3));
        let next = restored.create_shared_usage_budget(2);
        assert_ne!(next, exhausted);
        assert_ne!(next, unused);

    }

    #[test]
    fn pass_local_grant_classification_matches_individual_queries() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let card = CardBuilder::new(crate::ids::CardId::from_raw(9985), "Granted card")
            .card_types(vec![CardType::Sorcery])
            .build();
        let ids: Vec<_> = (0..4)
            .map(|_| game.create_object_from_card(&card, alice, Zone::Graveyard))
            .collect();
        let source = GrantSource::Effect {
            source_id: ids[3],
            expires_end_of_turn: game.turn.turn_number,
        };
        game.effect_store
            .grant_registry
            .grant_alternative_cast_to_card(
                ids[0],
                Zone::Graveyard,
                alice,
                AlternativeCastingMethod::Flashback {
                    x_minimum: 0,
                    total_cost: crate::cost::TotalCost::mana(ManaCost::new()),
                },
                source,
            );
        game.effect_store
            .grant_registry
            .grant_to_filter_until_end_of_turn(
                ObjectFilter::nonland(),
                Zone::Graveyard,
                alice,
                Grantable::play_from(),
                ids[3],
                game.turn.turn_number,
            );
        for turn_delta in [0, 1] {
            game.turn.turn_number += turn_delta;
            let registry = &game.effect_store.grant_registry;
            let snapshot = registry.active_grants(&game);
            for id in &ids {
                for player in [alice, bob] {
                    assert_eq!(
                        registry.zone_card_grant_kinds_from_snapshot(
                            &game,
                            *id,
                            Zone::Graveyard,
                            player,
                            &snapshot
                        ),
                        (
                            !registry
                                .granted_play_from_for_card(&game, *id, Zone::Graveyard, player)
                                .is_empty(),
                            !registry
                                .granted_alternative_casts_for_card(
                                    &game,
                                    *id,
                                    Zone::Graveyard,
                                    player
                                )
                                .is_empty()
                        )
                    );
                }
            }
        }
    }

    #[test]
    fn test_grant_registry_creation() {
        let registry = GrantRegistry::new();
        assert!(registry.grants.is_empty());
    }

    #[test]
    fn test_unified_grant_storage() {
        let mut registry = GrantRegistry::new();
        let player = PlayerId::from_index(0);
        let source_id = ObjectId::from_raw(1);
        let target_id = ObjectId::from_raw(2);

        // Add an alternative cast grant
        registry.grant_alternative_cast_to_card(
            target_id,
            Zone::Graveyard,
            player,
            AlternativeCastingMethod::Flashback {
                x_minimum: 0,
                total_cost: crate::cost::TotalCost::mana(ManaCost::new()),
            },
            GrantSource::Effect {
                source_id,
                expires_end_of_turn: 1,
            },
        );

        // Add an ability grant
        registry.grant_ability(
            ObjectFilter::default(),
            Zone::Hand,
            player,
            StaticAbility::flash(),
            GrantSource::StaticAbility { source_id },
        );

        // Both should be in the unified grants list
        assert_eq!(registry.grants.len(), 2);

        // First grant should be alternative cast
        assert!(matches!(
            &registry.grants[0].grantable,
            Grantable::AlternativeCast(AlternativeCastingMethod::Flashback { .. })
        ));

        // Second grant should be ability
        assert!(matches!(
            &registry.grants[1].grantable,
            Grantable::Ability(_)
        ));
    }

    #[test]
    fn targeted_grant_can_start_on_a_later_turn() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let card = CardBuilder::new(crate::ids::CardId::from_raw(61), "Future Cast")
            .card_types(vec![CardType::Creature])
            .build();
        let card_id = game.create_object_from_card(&card, alice, Zone::Exile);
        let available_turn = game.turn.turn_number.saturating_add(1);

        game.effect_store
            .grant_registry
            .grant_to_card_starting_on_turn(
                card_id,
                Zone::Exile,
                alice,
                Grantable::PlayFrom,
                available_turn,
                GrantSource::Effect {
                    source_id: ObjectId::from_raw(9),
                    expires_end_of_turn: u32::MAX,
                },
            );

        assert!(!game.effect_store.grant_registry.card_can_play_from_zone(
            &game,
            card_id,
            Zone::Exile,
            alice,
        ));
        game.turn.turn_number = available_turn;
        assert!(game.effect_store.grant_registry.card_can_play_from_zone(
            &game,
            card_id,
            Zone::Exile,
            alice,
        ));
    }

    #[test]
    fn test_grant_to_filter_until_end_of_turn_uses_effect_source() {
        let mut registry = GrantRegistry::new();
        let player = PlayerId::from_index(0);
        let source_id = ObjectId::from_raw(7);

        registry.grant_to_filter_until_end_of_turn(
            ObjectFilter::nonland(),
            Zone::Graveyard,
            player,
            Grantable::play_from(),
            source_id,
            3,
        );

        assert_eq!(registry.grants.len(), 1);
        assert_eq!(
            registry.grants[0].source,
            GrantSource::until_end_of_turn(source_id, 3)
        );
    }

    #[test]
    fn cleanup_removes_grants_at_the_end_of_their_expiration_turn() {
        let mut registry = GrantRegistry::new();
        let player = PlayerId::from_index(0);

        registry.grant_to_filter(
            ObjectFilter::default(),
            Zone::Graveyard,
            player,
            Grantable::PlayFrom,
            GrantSource::until_end_of_turn(ObjectId::from_raw(7), 3),
        );
        registry.grant_to_filter(
            ObjectFilter::default(),
            Zone::Exile,
            player,
            Grantable::PlayFrom,
            GrantSource::until_end_of_turn(ObjectId::from_raw(8), 4),
        );

        registry.cleanup_expired(3, &[]);

        assert_eq!(registry.grants.len(), 1);
        assert_eq!(registry.grants[0].source.source_id(), ObjectId::from_raw(8));
    }

    #[test]
    fn test_static_self_play_from_graveyard_grant_is_active_in_graveyard() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);

        let card = CardBuilder::new(crate::ids::CardId::from_raw(60), "Max Speed Spell")
            .card_types(vec![CardType::Sorcery])
            .mana_cost(ManaCost::new())
            .build();
        let card_id = game.create_object_from_card(&card, alice, Zone::Graveyard);
        let max_speed = crate::ConditionExpr::ValueComparison {
            left: crate::effect::Value::Speed(PlayerFilter::You),
            operator: crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
            right: crate::effect::Value::Fixed(4),
        };
        let play_self = StaticAbility::grants(crate::grant::GrantSpec::new(
            Grantable::play_from(),
            ObjectFilter::source(),
            Zone::Graveyard,
        ))
        .with_condition(max_speed)
        .expect("play-from grant should accept a static condition");
        game.object_mut(card_id)
            .expect("graveyard card should exist")
            .abilities_mut()
            .push(Ability::static_ability(play_self));

        assert!(
            game.effect_store
                .grant_registry
                .granted_play_from_for_card(&game, card_id, Zone::Graveyard, alice)
                .is_empty(),
            "self grant should be gated before max speed"
        );

        game.increase_speed(alice, 4);

        assert_eq!(
            game.effect_store
                .grant_registry
                .granted_play_from_for_card(&game, card_id, Zone::Graveyard, alice)
                .len(),
            1,
            "self grant should apply to the card while it is in the graveyard"
        );
    }

    #[test]
    fn test_static_graveyard_cast_grant_materializes_with_usage_limit() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);

        let source = CardBuilder::new(crate::ids::CardId::from_raw(61), "Broodship Source")
            .card_types(vec![CardType::Artifact])
            .build();
        let source_id = game.create_object_from_card(&source, alice, Zone::Battlefield);
        let grant_spec = crate::grant::GrantSpec::new(
            Grantable::once_each_turn_graveyard_cast_from_cards_mana_cost(vec![
                crate::costs::Cost::sacrifice(ObjectFilter::land().you_control()),
            ]),
            ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                card_types: vec![CardType::Artifact],
                ..ironsmith_core::filter_model::ObjectFilterFields::from(ObjectFilter::default())
            }),
            Zone::Graveyard,
        );
        game.object_mut(source_id)
            .expect("source permanent should exist")
            .abilities_mut()
            .push(Ability::static_ability(StaticAbility::grants(grant_spec)));

        let card = CardBuilder::new(crate::ids::CardId::from_raw(62), "Buried Artifact")
            .card_types(vec![CardType::Artifact])
            .mana_cost(ManaCost::new())
            .build();
        let card_id = game.create_object_from_card(&card, alice, Zone::Graveyard);

        let grants = game
            .effect_store
            .grant_registry
            .granted_alternative_casts_for_card(&game, card_id, Zone::Graveyard, alice);
        assert_eq!(grants.len(), 1);
        assert_eq!(
            grants[0].usage_limit,
            Some(crate::grant::GrantUsageLimit::OnceDuringEachOfYourTurns)
        );
        assert_eq!(grants[0].method.cast_from_zone(), Zone::Graveyard);
        assert!(!grants[0].method.exiles_after_resolution());
        assert_eq!(grants[0].method.non_mana_costs().len(), 1);
    }

    #[test]
    fn test_static_any_player_flash_grant_applies_to_each_player() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let source = CardBuilder::new(crate::ids::CardId::from_raw(50), "Shared Flash")
            .card_types(vec![CardType::Creature])
            .power_toughness(crate::card::PowerToughness::fixed(3, 3))
            .build();
        let source_id = game.create_object_from_card(&source, alice, Zone::Battlefield);
        game.object_mut(source_id)
            .expect("source permanent should exist")
            .abilities_mut()
            .push(Ability::static_ability(StaticAbility::grants(
                crate::grant::GrantSpec::flash_to_spells().with_beneficiary(PlayerFilter::Any),
            )));

        let alice_spell = CardBuilder::new(crate::ids::CardId::from_raw(51), "Alice Spell")
            .card_types(vec![CardType::Sorcery])
            .build();
        let bob_spell = CardBuilder::new(crate::ids::CardId::from_raw(52), "Bob Spell")
            .card_types(vec![CardType::Sorcery])
            .build();
        let alice_spell_id = game.create_object_from_card(&alice_spell, alice, Zone::Hand);
        let bob_spell_id = game.create_object_from_card(&bob_spell, bob, Zone::Hand);

        let flash = StaticAbility::flash();
        assert!(game.effect_store.grant_registry.card_has_granted_ability(
            &game,
            alice_spell_id,
            Zone::Hand,
            alice,
            &flash,
        ));
        assert!(game.effect_store.grant_registry.card_has_granted_ability(
            &game,
            bob_spell_id,
            Zone::Hand,
            bob,
            &flash,
        ));
    }

    #[test]
    fn surveilled_graveyard_static_grants_apply_only_to_surveilled_cards() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);

        let mut filter = ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
            zone: Some(Zone::Graveyard),
            owner: Some(PlayerFilter::You),
            surveilled_this_turn: true,
            ..Default::default()
        });
        let play_grant = StaticAbility::grants(
            crate::grant::GrantSpec::new(Grantable::play_from(), filter.clone(), Zone::Graveyard)
                .with_beneficiary(PlayerFilter::You),
        );
        filter.excluded_card_types.push(CardType::Land);
        let life_grant = StaticAbility::grants(
            crate::grant::GrantSpec::new(
                Grantable::life_equal_mana_value_from_zone(Zone::Graveyard, None),
                filter,
                Zone::Graveyard,
            )
            .with_beneficiary(PlayerFilter::You),
        );
        let source_card = CardBuilder::new(crate::ids::CardId::from_raw(91_510), "Eye Stand-In")
            .card_types(vec![CardType::Creature])
            .build();
        let source_id = game.create_object_from_card(&source_card, alice, Zone::Battlefield);
        game.object_mut(source_id)
            .expect("source should exist")
            .abilities_mut()
            .extend([
                Ability::static_ability(play_grant),
                Ability::static_ability(life_grant),
            ]);

        let spell_card = CardBuilder::new(crate::ids::CardId::from_raw(91_511), "Seen Spell")
            .card_types(vec![CardType::Sorcery])
            .mana_cost(ManaCost::new())
            .build();
        let seen_spell = game.create_object_from_card(&spell_card, alice, Zone::Graveyard);
        let unseen_spell = game.create_object_from_card(&spell_card, alice, Zone::Graveyard);
        let land_card = CardBuilder::new(crate::ids::CardId::from_raw(91_512), "Seen Land")
            .card_types(vec![CardType::Land])
            .build();
        let seen_land = game.create_object_from_card(&land_card, alice, Zone::Graveyard);

        let mut object_tags = HashMap::new();
        object_tags.insert(
            TagKey::from(SURVEILLED_THIS_TURN_TAG),
            vec![
                ObjectSnapshot::from_object(game.object(seen_spell).unwrap(), &game),
                ObjectSnapshot::from_object(game.object(seen_land).unwrap(), &game),
            ],
        );
        let event = RawEvent::new(
            KeywordActionEvent::new(KeywordActionKind::Surveil, alice, source_id, 2)
                .with_object_tags(object_tags),
            ProvNodeId::default(),
        );
        game.turn_store
            .turn_history
            .record_event(&event, None, None);

        assert_eq!(
            game.effect_store
                .grant_registry
                .granted_play_from_for_card(&game, seen_spell, Zone::Graveyard, alice)
                .len(),
            1,
            "surveilled graveyard spell should be playable"
        );
        assert_eq!(
            game.effect_store
                .grant_registry
                .granted_alternative_casts_for_card(&game, seen_spell, Zone::Graveyard, alice)
                .len(),
            1,
            "surveilled graveyard spell should get the life-cost cast"
        );
        assert!(
            game.effect_store
                .grant_registry
                .granted_play_from_for_card(&game, unseen_spell, Zone::Graveyard, alice)
                .is_empty(),
            "non-surveilled graveyard spell should not be playable"
        );
        assert_eq!(
            game.effect_store
                .grant_registry
                .granted_play_from_for_card(&game, seen_land, Zone::Graveyard, alice)
                .len(),
            1,
            "surveilled graveyard land should be playable"
        );
        assert!(
            game.effect_store
                .grant_registry
                .granted_alternative_casts_for_card(&game, seen_land, Zone::Graveyard, alice)
                .is_empty(),
            "surveilled graveyard land should not get a spell life-cost alternative"
        );
    }

    #[test]
    fn permission_identity_survives_refresh_control_and_other_ability_removal() {
        use crate::continuous::{ContinuousEffect, EffectTarget, Modification};
        use crate::effect::Until;
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let card = CardBuilder::new(crate::ids::CardId::new(), "Permission identity source")
            .card_types(vec![CardType::Artifact]).build();
        let source = game.create_object_from_card(&card, alice, Zone::Battlefield);
        let spec = crate::grant::GrantSpec::new(Grantable::PlayFrom, ObjectFilter::default(), Zone::Graveyard);
        let ability = Ability::static_ability(StaticAbility::grants(spec));
        game.object_mut(source).unwrap().abilities_mut().extend([
            Ability::static_ability(StaticAbility::haste()), ability.clone(), ability,
        ]);
        let identities = |game: &crate::game_state::GameState| game.effect_store.grant_registry.active_grants(game)
            .into_iter().filter(|grant| grant.source.source_id() == source)
            .map(|grant| grant.permission_identity.expect("static origin")).collect::<Vec<_>>();
        let before = identities(&game);
        assert_eq!(before.len(), 2);
        assert_ne!(before[0], before[1], "cloned definitions are independent ability occurrences");
        game.refresh_continuous_state().expect("test continuous state refresh succeeds");
        assert_eq!(identities(&game), before);
        game.effect_store.continuous_effects.add_effect(ContinuousEffect::new(source, alice,
            EffectTarget::Specific(source), Modification::RemoveStaticAbilityFamily(crate::static_abilities::StaticAbilityId::Haste))
            .until(Until::Forever));
        game.refresh_continuous_state().expect("test continuous state refresh succeeds");
        assert_eq!(game.current_characteristics(source).unwrap().abilities.len(), 2);
        assert_eq!(identities(&game), before, "removing another ability must not renumber permission origins");
        game.set_current_controller(source, bob).expect("finite controller fixture must refresh successfully");
        assert_eq!(identities(&game), before, "control changes preserve permission identity");
        assert_eq!(identities(&game.clone()), before, "checkpoints retain permission identity");
    }

    #[test]
    fn stored_permission_identity_survives_other_grant_expiry_and_checkpoint() {
        let mut registry = GrantRegistry::new();
        let source = ObjectId::from_raw(71);
        let player = PlayerId::from_index(0);
        for _ in 0..2 {
            registry.grant_to_filter_until_end_of_turn(ObjectFilter::default(), Zone::Graveyard,
                player, Grantable::PlayFrom, source, 1);
        }
        let before = registry.grants.iter().map(|grant| grant.permission_identity.clone().unwrap()).collect::<Vec<_>>();
        assert_ne!(before[0], before[1]);
        registry.grants.remove(0);
        assert_eq!(registry.grants[0].permission_identity.as_ref(), Some(&before[1]));
        assert_eq!(registry.clone().grants[0].permission_identity.as_ref(), Some(&before[1]));
        registry.grant_to_filter_until_end_of_turn(ObjectFilter::default(), Zone::Graveyard,
            player, Grantable::PlayFrom, source, 1);
        assert_ne!(registry.grants[1].permission_identity.as_ref(), Some(&before[0]));
        assert_ne!(registry.grants[1].permission_identity.as_ref(), Some(&before[1]));
    }
}

#[cfg(feature = "serialization")]
fn deserialize_present_permission_reference<
    'de,
    T: serde::Deserialize<'de>,
    D: serde::Deserializer<'de>,
>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    <Option<T> as serde::Deserialize<'de>>::deserialize(deserializer)
}
#[cfg(test)]
mod native_grant_permission_tests {
    use super::*;
    #[test]
    fn native_clone_permission_preserves_once_turn_budget_after_provider_departure() {
        let mut game = crate::game_state::GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = game.players[0].id;
        let card =
            crate::card::CardBuilder::new(crate::ids::CardId::new(), "Captured provider").build();
        let source = game.create_object_from_card(&card, alice, Zone::Battlefield);
        for key in [
            GrantPermissionIdentity::Static {
                source,
                origin: crate::continuous::AbilityOrigin::Printed(3),
                printed_face: Some(card.id),
            },
            GrantPermissionIdentity::LinkedFace {
                source,
                face: card.id,
                slot: 4,
            },
            GrantPermissionIdentity::Stored(5),
        ] {
            let restored = key.clone();
            assert_eq!(restored, key);
            assert!(grant_usage_limit_allows(
                &game,
                alice,
                Some(&key),
                Some(GrantUsageLimit::OnceEachTurn)
            ));
            game.turn_store
                .grant_cast_uses_this_turn
                .insert((alice, restored));
            assert!(!grant_usage_limit_allows(
                &game,
                alice,
                Some(&key),
                Some(GrantUsageLimit::OnceEachTurn)
            ));
        }
        game.move_object(
            source,
            Zone::Graveyard,
            crate::events::cause::EventCause::effect(),
        )
        .unwrap();
        assert!(game.object(source).is_none());
        let key = GrantPermissionIdentity::Static {
            source,
            origin: crate::continuous::AbilityOrigin::Printed(3),
            printed_face: Some(card.id),
        };
        assert!(!grant_usage_limit_allows(
            &game,
            alice,
            Some(&key),
            Some(GrantUsageLimit::OnceEachTurn)
        ));
        let independent = GrantPermissionIdentity::Static {
            source,
            origin: crate::continuous::AbilityOrigin::Printed(6),
            printed_face: Some(card.id),
        };
        assert!(grant_usage_limit_allows(
            &game,
            alice,
            Some(&independent),
            Some(GrantUsageLimit::OnceEachTurn)
        ));
    }
    #[cfg(feature = "serialization")]
    #[test]
    fn play_from_constraints_require_explicit_fields() {
        let constraints = PlayFromConstraints {
            lands_enter_tapped: true,
            ..Default::default()
        };
        let json = serde_json::to_value(constraints).unwrap();
        let restored: PlayFromConstraints = serde_json::from_value(json.clone()).unwrap();
        assert!(restored.lands_enter_tapped);
        assert!(restored.spell_cost_increase.is_none());
        for field in [
            "spell_cost_increase",
            "spell_cost_reduction",
            "lands_enter_tapped",
            "top_card_only",
            "instant_timing",
            "may_look_at_top",
        ] {
            let mut bad = json.clone();
            bad.as_object_mut().unwrap().remove(field);
            assert!(serde_json::from_value::<PlayFromConstraints>(bad).is_err());
        }
    }
}
