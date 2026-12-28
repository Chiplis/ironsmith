//! Resolved cast offers: candidate discovery and hidden opening belong to callers.
use super::runtime_helpers::*;
use crate::decisions::context::BooleanContext;
use crate::effect::EffectOutcome;
use crate::effects::{CompletedEffectOutputs, ExecutionContext, ExecutionError};
use crate::game_state::GameState;
use crate::ids::{ObjectId, PlayerId};
use crate::target::ObjectFilter;
use crate::zone::Zone;

pub(super) enum CastOfferCandidates {
    Exact {
        object: ObjectId,
        zone: Zone,
        spell_filter: ObjectFilter,
    },
    Resolved(Vec<EffectDrivenCastOption>),
}

pub(super) struct ResolvedCastOffer {
    pub player: PlayerId,
    pub candidates: CastOfferCandidates,
    pub prompt: Option<BooleanContext>,
    pub payment: EffectDrivenCastPayment,
    pub failed_cast: EffectOutcome,
}

impl ResolvedCastOffer {
    pub(super) fn execute(
        self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<CompletedEffectOutputs, ExecutionError> {
        let neutral = || CompletedEffectOutputs::aggregate_only(EffectOutcome::count(0));
        let options = match self.candidates {
            CastOfferCandidates::Exact {
                object,
                zone,
                spell_filter,
            } => {
                if game.object(object).is_none_or(|card| card.zone != zone) {
                    return Ok(neutral());
                }
                effect_driven_cast_options_for_card_in_context(
                    game,
                    self.player,
                    ctx.source,
                    object,
                    zone,
                    &spell_filter,
                    self.payment,
                    &ctx.filter_context(game).with_caster(Some(self.player)),
                )
            }
            CastOfferCandidates::Resolved(options) => options,
        };
        if let Some(mut prompt) = self.prompt {
            prompt.can_accept &= !options.is_empty();
            let accepted = ctx.decision_maker.decide_boolean(game, &prompt);
            if ctx.decision_maker.awaiting_choice() || !accepted {
                return Ok(neutral());
            }
        }
        let option = choose_effect_driven_cast_option(game, ctx, self.player, options);
        if ctx.decision_maker.awaiting_choice() {
            return Ok(neutral());
        }
        let Some(option) = option else {
            return Ok(neutral());
        };
        let cast =
            cast_effect_driven_spell_with_payment(game, ctx, self.player, &option, self.payment)?;
        if ctx.decision_maker.awaiting_choice() {
            return Ok(neutral());
        }
        let Some(cast) = cast else {
            return Ok(CompletedEffectOutputs::aggregate_only(self.failed_cast));
        };
        complete_effect_driven_cast_with_outputs(
            EffectOutcome::with_objects(vec![cast.new_id]),
            game,
            cast,
            self.player,
            ctx.provenance,
        )
    }
}

/// One immediate permission for the physical card that arrived in exile.
/// The enclosing instruction owns rollback if a decision suspends.
pub(crate) fn offer_free_exile_play(
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    object: ObjectId,
    allow_land: bool,
) -> Result<CompletedEffectOutputs, ExecutionError> {
    let neutral = || CompletedEffectOutputs::aggregate_only(EffectOutcome::count(0));
    let Some(card) = game
        .object(object)
        .filter(|card| card.zone == Zone::Exile && card.kind == crate::object::ObjectKind::Card)
    else {
        return Ok(neutral());
    };
    let player = ctx.controller;
    let mut filter = ObjectFilter::default();
    filter.zone = None;
    let spells =
        effect_driven_cast_options_for_card(game, player, ctx.source, object, Zone::Exile, &filter);
    let land = if allow_land
        && game.is_active_player(player)
        && game.player(player).is_some_and(|p| p.can_play_land())
    {
        if card.is_land() {
            Some((false, card.name.to_string()))
        } else {
            crate::decision::linked_other_face_land_definition(game, card)
                .map(|face| (true, face.card.name.to_string()))
        }
    } else {
        None
    };
    if spells.is_empty() && land.is_none() {
        return Ok(neutral());
    }
    let prompt = BooleanContext::new(
        player,
        Some(object),
        format!("Play {} without paying its mana cost?", card.name),
    );
    if !ctx.decision_maker.decide_boolean(game, &prompt) || ctx.decision_maker.awaiting_choice() {
        return Ok(neutral());
    }
    if let Some((back, name)) = land {
        let play_land = if spells.is_empty() {
            true
        } else {
            let Some(choice) = crate::decisions::ask_choose_one(
                game,
                ctx.decision_maker,
                player,
                ctx.source,
                &[
                    ("Cast a spell".to_owned(), false),
                    (format!("Play {name}"), true),
                ],
            ) else {
                return Ok(neutral());
            };
            choice
        };
        if ctx.decision_maker.awaiting_choice() {
            return Ok(neutral());
        }
        if play_land {
            return crate::effects::zones::play_land_face_from_resolving_effect_with_outputs(
                game,
                ctx,
                object,
                player,
                Zone::Exile,
                false,
                back,
            );
        }
    }
    ResolvedCastOffer {
        player,
        candidates: CastOfferCandidates::Resolved(spells),
        prompt: None,
        payment: EffectDrivenCastPayment::WithoutPayingManaCost,
        failed_cast: EffectOutcome::count(0),
    }
    .execute(game, ctx)
}
