use super::*;

/// The three callers expose different facts. Keep their binding policies here
/// instead of maintaining a separate interpreter for each caller.
pub(super) struct ConditionContext<'a, 'event> {
    pub controller: PlayerId,
    pub source: ObjectId,
    mode: ContextMode<'a, 'event>,
}

enum ContextMode<'a, 'event> {
    CastTime,
    External(&'a ExternalEvaluationContext<'event>),
    Resolution(&'a ExecutionContext<'event>),
}

impl<'a, 'event> ConditionContext<'a, 'event> {
    pub fn cast_time(controller: PlayerId, source: ObjectId) -> Self {
        Self {
            controller,
            source,
            mode: ContextMode::CastTime,
        }
    }

    pub fn external_context(ctx: &'a ExternalEvaluationContext<'event>) -> Self {
        Self {
            controller: ctx.controller,
            source: ctx.source,
            mode: ContextMode::External(ctx),
        }
    }

    pub fn resolution(ctx: &'a ExecutionContext<'event>) -> Self {
        Self {
            controller: ctx.controller,
            source: ctx.source,
            mode: ContextMode::Resolution(ctx),
        }
    }

    pub fn is_cast_time(&self) -> bool {
        matches!(self.mode, ContextMode::CastTime)
    }

    pub fn execution(&self) -> Option<&'a ExecutionContext<'event>> {
        match self.mode {
            ContextMode::Resolution(ctx) => Some(ctx),
            _ => None,
        }
    }

    pub fn external(&self) -> Option<&'a ExternalEvaluationContext<'event>> {
        match self.mode {
            ContextMode::External(ctx) => Some(ctx),
            _ => None,
        }
    }

    pub fn shared(&self) -> SharedConditionContext<'_> {
        match self.mode {
            ContextMode::CastTime => SharedConditionContext {
                controller: self.controller,
                source: self.source,
                filter_source: Some(self.source),
                triggering_event: None,
                trigger_identity: None,
                ability_index: None,
            },
            ContextMode::External(ctx) => SharedConditionContext {
                controller: ctx.controller,
                source: ctx.source,
                filter_source: ctx.filter_source,
                triggering_event: ctx.triggering_event,
                trigger_identity: ctx.trigger_identity,
                ability_index: ctx.ability_index,
            },
            ContextMode::Resolution(ctx) => SharedConditionContext {
                controller: ctx.controller,
                source: ctx.source,
                filter_source: Some(ctx.source),
                triggering_event: ctx.triggering_event.as_ref(),
                trigger_identity: ctx.trigger_identity,
                ability_index: ctx.ability_index,
            },
        }
    }

    /// Missing bindings are false at cast time and during external gating, but
    /// resolution preserves the execution helper's errors.
    pub fn resolve_player(
        &self,
        game: &GameState,
        player: &PlayerFilter,
    ) -> Result<Option<PlayerId>, ExecutionError> {
        match self.mode {
            ContextMode::CastTime => Ok(resolve_condition_player_simple(
                game,
                self.controller,
                Some(self.source),
                player,
            )),
            ContextMode::External(ctx) => Ok(resolve_condition_player_external(game, ctx, player)),
            ContextMode::Resolution(ctx) => {
                crate::effects::helpers::resolve_player_filter(game, player, ctx).map(Some)
            }
        }
    }

    pub fn matching_players(
        &self,
        game: &GameState,
        player: &PlayerFilter,
    ) -> Result<Vec<PlayerId>, ExecutionError> {
        match player {
            PlayerFilter::Opponent | PlayerFilter::NotYou | PlayerFilter::Any => Ok(
                matching_condition_players_simple(game, self.controller, self.source, player),
            ),
            _ => Ok(self.resolve_player(game, player)?.into_iter().filter(|candidate| {
                game.player_is_within_source_range(self.controller, *candidate, Some(self.source))
            }).collect()),
        }
    }

    pub fn filter_context(&self, game: &GameState) -> FilterContext {
        match self.mode {
            ContextMode::CastTime => condition_filter_context(
                game,
                self.controller,
                self.source,
                &PlayerFilter::You,
                None,
            ),
            ContextMode::External(ctx) => {
                game.filter_context_with_range_source(ctx.controller, ctx.filter_source, Some(ctx.source))
            }
            ContextMode::Resolution(ctx) => ctx.filter_context(game),
        }
    }

    pub fn spell_history_filter_context(&self, game: &GameState) -> FilterContext {
        match self.mode {
            ContextMode::CastTime => game.filter_context_for(self.controller, Some(self.source)),
            _ => self.filter_context(game),
        }
    }

    /// Quantifying over players does not change who "you" refers to.
    /// Keep the ability controller as the perspective in every phase and
    /// expose the candidate through the separate iteration binding.
    pub fn player_filter_context(
        &self,
        game: &GameState,
        player: &PlayerFilter,
        candidate: PlayerId,
    ) -> FilterContext {
        let mut filter_ctx = match self.mode {
            ContextMode::Resolution(ctx) => ctx.filter_context(game),
            _ => condition_filter_context(
                game,
                self.controller,
                self.source,
                player,
                self.shared().triggering_event,
            ),
        };
        // The quantified player and the controller restriction inside its
        // permanent filter refer to the same combat participant.
        if *player == PlayerFilter::Defending {
            filter_ctx.defending_player = Some(candidate);
            filter_ctx.defending_players.clear();
            filter_ctx.defending_player_reference = None;
        }
        filter_ctx.iterated_player = Some(candidate);
        filter_ctx
    }

    /// Named ownership checks historically use no trigger snapshot outside
    /// resolution, unlike control/count predicates.
    pub fn owned_card_filter_context(
        &self,
        game: &GameState,
        player: &PlayerFilter,
        candidate: PlayerId,
    ) -> FilterContext {
        if self.execution().is_some() {
            self.player_filter_context(game, player, candidate)
        } else {
            condition_filter_context(game, candidate, self.source, player, None)
        }
    }
}
