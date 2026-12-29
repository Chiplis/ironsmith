//! One-shot free-cast effect for matching spells.

use crate::effect::EffectOutcome;
use crate::effects::helpers::resolve_player_filter;
use crate::effects::{EffectExecutor, ExecutionContext, ExecutionError};
use crate::game_state::GameState;
use crate::ids::{ObjectId, PlayerId};
use crate::zone::Zone;
pub use ironsmith_core::MayCastMatchingSpellWithoutPayingManaCostEffect;

use super::runtime_helpers::{
    EffectDrivenCastOption, EffectDrivenCastPayment,
    effect_driven_cast_options_for_card_in_context,
};

fn runtime_payment(
    payment: &ironsmith_core::MayCastMatchingSpellPayment,
) -> EffectDrivenCastPayment {
    match payment {
        ironsmith_core::MayCastMatchingSpellPayment::WithoutPayingManaCost => {
            EffectDrivenCastPayment::WithoutPayingManaCost
        }
        ironsmith_core::MayCastMatchingSpellPayment::AlternativeCost(kind) => {
            EffectDrivenCastPayment::AlternativeCost(*kind)
        }
    }
}

fn object_ids_in_zone(game: &GameState, player: PlayerId, zone: Zone) -> Vec<ObjectId> {
    match zone {
        Zone::Hand => game
            .player(player)
            .map(|player| player.hand.to_vec())
            .unwrap_or_default(),
        Zone::Graveyard => game
            .player(player)
            .map(|player| player.graveyard.to_vec())
            .unwrap_or_default(),
        Zone::Library => game
            .player(player)
            .map(|player| player.library.to_vec())
            .unwrap_or_default(),
        Zone::Exile => game.exile.to_vec(),
        Zone::Battlefield => game.battlefield.to_vec(),
        Zone::Stack => game.stack.iter().map(|entry| entry.object_id).collect(),
        Zone::Command => game.command_zone.to_vec(),
        Zone::Ante => game.ante.to_vec(),
        Zone::OutsideGame => Vec::new(),
    }
}

crate::effect_defaults!(MayCastMatchingSpellWithoutPayingManaCostEffect => MayCastMatchingSpellWithoutPayingManaCostEffect;
    EffectStructure, TargetingCapability, CostCapability, PreparedActionCapability, ManaProductionCapability
);

impl crate::effects::EffectForecast for MayCastMatchingSpellWithoutPayingManaCostEffect {
    fn result_action(&self) -> Option<crate::effect::PriorEffectAction> {
        Some(crate::effect::PriorEffectAction::Cast)
    }
}

impl EffectExecutor for MayCastMatchingSpellWithoutPayingManaCostEffect {
    #[crate::effects::project_effect_outcome]
    fn execute_with_outputs(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
        crate::effects::composition::execute_transaction(
            game,
            ctx,
            || crate::effects::CompletedEffectOutputs::aggregate_only(EffectOutcome::count(0)),
            |game, ctx| {
                let player_id = resolve_player_filter(game, &self.player, ctx)?;
                let zone_owner_id = resolve_player_filter(game, &self.zone_owner, ctx)?;
                let object_ids = object_ids_in_zone(game, zone_owner_id, self.zone);
                let mut options = Vec::<EffectDrivenCastOption>::new();
                let payment = runtime_payment(&self.payment);
                // The permitted cards can be named by a tag bound earlier in this
                // resolution ("a spell from among them"), so the filter has to be read
                // against this resolution's bindings rather than the game alone.
                let mut filter_ctx = ctx.filter_context(game).with_caster(Some(player_id));
                // A comparison to the returned spell or permanent uses its
                // mana value before the move, including X on the stack.
                // Keep this historical view local to the cast comparison.
                for constraint in &self.filter.tagged_constraints {
                    if constraint.relation == crate::filter::TaggedOpbjectRelation::ManaValueLteTagged
                        && let Some(history) = ctx.get_tagged_all(
                            ironsmith_core::tag::pre_move_history_tag(&constraint.tag),
                        )
                        && let Some(results) = filter_ctx.tagged_objects.get_mut(&constraint.tag)
                    {
                        for result in results {
                            if let Some(before) = history.iter().find(|old| {
                                old.stable_id == result.stable_id
                                    && matches!(old.zone, Zone::Battlefield | Zone::Stack)
                            }) {
                                *result = before.clone();
                            }
                        }
                    }
                }
                for object_id in object_ids {
                    options.extend(effect_driven_cast_options_for_card_in_context(
                        game,
                        player_id,
                        ctx.source,
                        object_id,
                        self.zone,
                        &self.filter,
                        payment,
                        &filter_ctx,
                    ));
                }
                // In peer matches only the owner can tell which of its hidden hand
                // cards are castable here: peers hold placeholders with no cast
                // options. Ask every peer the same card choice (placeholders
                // included), open the chosen card publicly before the answer is
                // replayed, then read its options on the opened card (see
                // `game_state::hidden_hand_choices`).
                let mut prompt = None;
                if self.zone == Zone::Hand
                    && object_ids_in_zone(game, zone_owner_id, self.zone)
                        .into_iter()
                        .any(|id| game.is_hidden_tracked_hand_card(id))
                {
                    let hand_ids = object_ids_in_zone(game, zone_owner_id, self.zone);
                    let mut candidates: Vec<ObjectId> = Vec::new();
                    for option in &options {
                        if !candidates.contains(&option.object_id) {
                            candidates.push(option.object_id);
                        }
                    }
                    for id in
                        game.hidden_hand_placeholder_candidates(&self.filter, &filter_ctx, hand_ids)
                    {
                        if !candidates.contains(&id) {
                            candidates.push(id);
                        }
                    }
                    let spec = crate::decisions::specs::ChooseObjectsSpec::new(
                        ctx.source,
                        "Choose a spell to cast without paying its mana cost",
                        candidates.clone(),
                        0,
                        Some(1),
                    )
                    .require_explicit_choice()
                    .with_selection_reveal_policy(
                        crate::decisions::context::SelectionRevealPolicy::Public,
                    );
                    let chosen: Vec<ObjectId> = crate::decisions::make_decision(
                        game,
                        ctx.decision_maker,
                        player_id,
                        Some(ctx.source),
                        spec,
                    );
                    if ctx.decision_maker.awaiting_choice() {
                        return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(
                            EffectOutcome::count(0),
                        ));
                    }
                    let Some(card) = chosen.into_iter().find(|id| candidates.contains(id)) else {
                        return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(
                            EffectOutcome::count(0),
                        ));
                    };
                    game.record_hidden_identity_obligations(
                        &[card],
                        &self.filter,
                        &filter_ctx,
                        "cast a spell matching the filter",
                    );
                    game.mark_hidden_cards_publicly_revealed(&[card]);
                    options = effect_driven_cast_options_for_card_in_context(
                        game,
                        player_id,
                        ctx.source,
                        card,
                        self.zone,
                        &self.filter,
                        payment,
                        &filter_ctx,
                    );
                    if options.is_empty() {
                        return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(
                            EffectOutcome::count(0),
                        ));
                    }
                } else {
                    if options.is_empty() {
                        return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(
                            EffectOutcome::count(0),
                        ));
                    }

                    prompt = Some(crate::decisions::context::BooleanContext::new(
                        player_id, Some(ctx.source), "Cast a spell without paying its mana cost?".to_string(),
                    ));
                }
                super::resolved_cast_offer::ResolvedCastOffer {
                    player: player_id,
                    candidates: super::resolved_cast_offer::CastOfferCandidates::Resolved(options),
                    prompt,
                    payment,
                    failed_cast: EffectOutcome::impossible(),
                }.execute(game, ctx)
            },
        )
    }
}
