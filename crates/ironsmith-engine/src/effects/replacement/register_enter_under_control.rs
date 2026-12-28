use crate::effect::EffectOutcome;
use crate::effects::{ApplyReplacementEffect, EffectExecutor, ExecutionContext, ExecutionError};
use crate::events::ReplacementPriority;
use crate::events::zones::matchers::WouldEnterBattlefieldMatcher;
use crate::game_state::GameState;
use crate::replacement::{ReplacementAction, ReplacementEffect};

pub type RegisterEnterUnderControlReplacementEffect =
    ironsmith_core::RegisterEnterUnderControlReplacementEffect;

crate::effect_defaults!(RegisterEnterUnderControlReplacementEffect => RegisterEnterUnderControlReplacementEffect;
    EffectStructure, TargetingCapability, CostCapability, PreparedActionCapability, ManaProductionCapability, EffectForecast
);

impl EffectExecutor for RegisterEnterUnderControlReplacementEffect {
    fn execute(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<EffectOutcome, ExecutionError> {
        // A replacement of who creates tokens changes their owner and
        // applies before checking that player's token modifiers. Ordinary
        // battlefield-entry replacements only change the controller.
        if self.filter.token && self.filter.zone.is_none() && !self.filter.is_target_object {
            use crate::events::tokens::matchers::WouldCreateTokensUnderControlMatcher;
            let mut filter = self.filter.clone();
            let player = filter.controller.take().unwrap_or(crate::target::PlayerFilter::Any);
            filter.token = false;
            let mut matcher = WouldCreateTokensUnderControlMatcher::new(player);
            if filter != crate::target::ObjectFilter::default() {
                matcher = matcher.with_token_filter(filter);
            }
            let replacement = ReplacementEffect::with_matcher(
                ctx.source, ctx.controller, matcher, ReplacementAction::EnterUnderControl(ctx.controller),
            ).with_priority_override(ReplacementPriority::ControlChanging);
            return ApplyReplacementEffect { effect: replacement, mode: self.mode }
                .execute_child(game, ctx);
        }
        // "put that card onto the battlefield under your control": a filter
        // that names this resolution's target (is_target_object) is judged
        // in the prospective entry world, where the target context and the
        // pre-move zone are gone. Bind it to the targets it matches now
        // (CR 608.2b, 614.1c) so the entry under control still applies.
        let matchers = if self.filter.is_target_object {
            use crate::filter::ObjectFilterExt as _;
            let filter_ctx = ctx.filter_context(game);
            let mut bound = Vec::new();
            for target in &filter_ctx.target_objects {
                let Some(object) = game.object(target.object_id) else {
                    continue;
                };
                if object.stable_id != target.stable_id
                    || !self.filter.matches(object, &filter_ctx, game)
                {
                    continue;
                }
                // A targeted spell is redirected onto the battlefield only
                // if countered this way. An uncounterable spell's ordinary
                // resolution must not inherit this entry replacement.
                if self.filter.zone == Some(crate::zone::Zone::Stack)
                    && self.filter.stack_kind == Some(crate::filter::StackObjectKind::Spell)
                    && !game.can_be_countered_from_source(
                        object.id, ctx.source, ctx.controller, ctx.source_snapshot.as_ref(),
                        ctx.cause.resolving_spell == Some(ctx.source),
                    )
                {
                    continue;
                }
                bound.push(
                    WouldEnterBattlefieldMatcher::new(crate::target::ObjectFilter::specific(
                        object.id,
                    ))
                    .with_stable_id(object.stable_id),
                );
            }
            bound
        } else {
            vec![WouldEnterBattlefieldMatcher::new(self.filter.clone())]
        };

        let mut outcome = EffectOutcome::resolved();
        for matcher in matchers {
            let replacement = ReplacementEffect::with_matcher(
                ctx.source,
                ctx.controller,
                matcher,
                ReplacementAction::EnterUnderControl(ctx.controller),
            )
            .with_priority_override(ReplacementPriority::ControlChanging);

            outcome = ApplyReplacementEffect {
                effect: replacement,
                mode: self.mode,
            }
            .execute_child(game, ctx)?;
        }
        Ok(outcome)
    }
}
