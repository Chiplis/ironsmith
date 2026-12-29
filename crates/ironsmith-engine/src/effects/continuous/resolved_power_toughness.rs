//! Frozen values for resolution-created power/toughness effects only.
//! Counter placement, static abilities, copy and transform keep their own owners.
use crate::continuous::{EffectTarget, Modification, PtSublayer};
use crate::effect::{Until, Value};
use crate::effects::helpers::resolve_value;
use crate::effects::{ApplyContinuousEffect, ExecutionContext, ExecutionError};
use crate::game_state::GameState;

pub(crate) struct ResolvedPowerToughness {
    pub(super) power: i32,
    pub(super) toughness: i32,
}

impl ResolvedPowerToughness {
    pub(crate) fn resolve(
        game: &GameState,
        ctx: &ExecutionContext,
        power: &Value,
        toughness: &Value,
    ) -> Result<Self, ExecutionError> {
        Ok(Self {
            power: resolve_value(game, power, ctx)?,
            toughness: resolve_value(game, toughness, ctx)?,
        })
    }

    /// "Gets +X/+Y": per CR 107.1b a calculated amount that would be
    /// negative is zero (a literal or explicitly negated amount keeps its sign).
    pub(crate) fn resolve_modifier(
        recipient: Option<&crate::target::ChooseSpec>,
        game: &GameState,
        ctx: &ExecutionContext,
        power: &Value,
        toughness: &Value,
    ) -> Result<Self, ExecutionError> {
        // Doubling and tripling are the signed exceptions in CR 107.1b.
        // Lowering expresses these as adding one or two copies of the
        // recipient's own stat. A bonus using power for both axes (+X/+X)
        // does not match this shape, even if it references the recipient.
        fn repeats_stat(value: &Value, recipient: &crate::target::ChooseSpec, is_power: bool) -> bool {
            let value = match value {
                Value::Scaled(inner, 2) => inner.as_ref(),
                _ => value,
            };
            match value {
                Value::Fixed(0) => true,
                Value::PowerOf(spec) if is_power => spec.base() == recipient.base(),
                Value::ToughnessOf(spec) if !is_power => spec.base() == recipient.base(),
                _ => false,
            }
        }
        if let Some(recipient) = recipient
            && repeats_stat(power, recipient, true)
            && repeats_stat(toughness, recipient, false)
        {
            return Self::resolve(game, ctx, power, toughness);
        }
        fn amount(
            game: &GameState,
            ctx: &ExecutionContext,
            value: &Value,
        ) -> Result<i32, ExecutionError> {
            // Value::absolute_difference lowers to -min(a-b, b-a).
            // The leading minus belongs to the arithmetic, not to the
            // modifier's sign. Resolve before clamping any intermediate.
            if let Value::Scaled(minimum, -1) = value
                && let Value::Min(forward, reverse) = minimum.as_ref()
                && let Value::Add(left, neg_right) = forward.as_ref()
                && let Value::Add(right, neg_left) = reverse.as_ref()
                && matches!(neg_right.as_ref(), Value::Scaled(r, -1) if r == right)
                && matches!(neg_left.as_ref(), Value::Scaled(l, -1) if l == left)
            {
                return resolve_value(game, value, ctx);
            }
            Ok(match value {
                Value::SurfaceHinted { value, .. } => amount(game, ctx, value)?,
                Value::Fixed(n) => *n,
                Value::Add(_, _) | Value::XTimes(_) => resolve_value(game, value, ctx)?,
                Value::Scaled(inner, factor) => {
                    resolve_value(game, inner, ctx)?.max(0).saturating_mul(*factor)
                }
                _ => resolve_value(game, value, ctx)?.max(0),
            })
        }
        Ok(Self {
            power: amount(game, ctx, power)?,
            toughness: amount(game, ctx, toughness)?,
        })
    }

    pub(crate) fn scaled(
        game: &GameState,
        ctx: &ExecutionContext,
        power: i32,
        toughness: i32,
        count: &Value,
    ) -> Result<Self, ExecutionError> {
        let count = resolve_value(game, count, ctx)?;
        Ok(Self {
            power: power.saturating_mul(count),
            toughness: toughness.saturating_mul(count),
        })
    }

    pub(crate) fn additive(self, target: EffectTarget, duration: Until) -> ApplyContinuousEffect {
        ApplyContinuousEffect::new(
            target,
            Modification::ModifyPowerToughness {
                power: self.power,
                toughness: self.toughness,
            },
            duration,
        )
    }

    pub(crate) fn setting(self, target: EffectTarget, duration: Until) -> ApplyContinuousEffect {
        ApplyContinuousEffect::new(
            target,
            Modification::SetPowerToughness {
                power: Value::Fixed(self.power),
                toughness: Value::Fixed(self.toughness),
                sublayer: PtSublayer::Setting,
            },
            duration,
        )
    }
}
