//! Phase-out effect implementation.

use crate::effect::{ChoiceCount, EffectOutcome};
use crate::effects::EffectExecutor;
use crate::effects::helpers::{ObjectApplyResultPolicy, apply_to_selected_objects};
use crate::effects::{ExecutionContext, ExecutionError};
use crate::game_state::GameState;
use crate::ids::ObjectId;
use crate::target::SourceReferenceSurface;
use crate::target::{ChooseSpec, ObjectFilter};
use crate::zone::Zone;

/// How long an effect keeps a permanent phased out.
pub type PhaseOutDuration = ironsmith_core::PhaseOutDuration;

/// CR 400.7 / 610.3c: a source whose object is gone has left the battlefield,
/// even if the same card has since returned as a new object.
fn source_not_on_battlefield(game: &GameState, source: ObjectId) -> bool {
    game.object(source)
        .is_none_or(|source| source.zone != Zone::Battlefield)
}

/// The prohibition starts only if the source continuously remains tapped.
fn tapped_duration_applies(game: &GameState, ctx: &ExecutionContext) -> Result<bool, ExecutionError> {
    use crate::events::{PermanentPhasedInEvent, PermanentPhasedOutEvent, PermanentTappedEvent, PermanentUntappedEvent};
    if !game.is_tapped(ctx.source) || game.is_phased_out(ctx.source) {
        return Ok(false);
    }
    // CR 611.2b: a duration broken while the ability waited on the stack
    // can begin again during that ability's resolution.
    let ended = game.duration_event_occurred(ctx.duration_window_start, |event| {
        event.downcast::<PermanentUntappedEvent>().is_some_and(|e| e.permanent == ctx.source)
            || event.downcast::<PermanentPhasedOutEvent>().is_some_and(|e| e.permanent == ctx.source)
    })?;
    if !ended { return Ok(true); }
    game.duration_event_occurred(ctx.resolution_window_start, |event| {
        event.downcast::<PermanentTappedEvent>().is_some_and(|e| e.permanent == ctx.source)
            || event.downcast::<PermanentPhasedInEvent>().is_some_and(|e| e.permanent == ctx.source)
    })
}

fn schedule_phase_in_on_untap_or_departure(
    game: &mut GameState, ctx: &ExecutionContext, objects: Vec<ObjectId>,
) -> Result<(), ExecutionError> {
    use crate::effect::{Effect, Restriction, Until};
    use crate::effects::delayed::{DelayedTriggerConfig, try_queue_delayed_trigger};
    use crate::triggers::Trigger;
    let mut subjects = ObjectFilter::default();
    subjects.any_of = objects.into_iter().map(ObjectFilter::specific).collect();
    if tapped_duration_applies(game, ctx)? {
        let duration = Until::ForAsLongAs(ironsmith_core::ContinuousDurationPredicate::ObjectTapped(
            ironsmith_core::ContinuousDurationObject::Specific(ctx.source),
        ));
        game.add_restriction_effect(Restriction::PhaseIn(subjects.clone()), duration, ctx.source, ctx.controller, None);
        game.update_cant_effects();
    }
    // CR 603.7: even if the prohibition never began, a subsequent untap
    // or departure can trigger the return of the same object incarnation.
    let trigger = Trigger::either(Trigger::becomes_untapped(), Trigger::this_leaves_battlefield());
    let returns = Effect::new(crate::effects::PhaseInEffect::all(subjects));
    let config = DelayedTriggerConfig::new(trigger, vec![returns], true, Vec::new(), ctx.controller)
        .with_ability_source(Some(ctx.source));
    try_queue_delayed_trigger(game, config)?;
    Ok(())
}

/// Effect that phases permanents out.
#[derive(Debug, Clone, PartialEq)]
pub struct PhaseOutEffect {
    /// What to phase out - can be targeted, all matching, source, etc.
    pub spec: ChooseSpec,
    /// When the permanent is allowed to phase in again.
    pub duration: PhaseOutDuration,
    /// Oracle-facing source wording for source-linked durations.
    pub source_surface: Option<SourceReferenceSurface>,
}

impl PhaseOutEffect {
    /// Create a phase-out effect with a custom spec.
    pub fn with_spec(spec: ChooseSpec) -> Self {
        Self {
            spec,
            duration: PhaseOutDuration::UntilNextUntap,
            source_surface: None,
        }
    }

    /// Keep selected permanents phased out until the resolving ability's source leaves.
    pub fn until_source_leaves(mut self) -> Self {
        self.duration = PhaseOutDuration::UntilSourceLeaves;
        self
    }

    /// Preserve the printed way the duration refers to its source.
    pub fn with_source_surface(mut self, surface: SourceReferenceSurface) -> Self {
        self.source_surface = Some(surface);
        self
    }

    /// Create a targeted phase-out effect (single target).
    pub fn target(spec: ChooseSpec) -> Self {
        Self {
            spec: ChooseSpec::target(spec),
            duration: PhaseOutDuration::UntilNextUntap,
            source_surface: None,
        }
    }

    /// Create a targeted phase-out effect with a specific target count.
    pub fn targets(spec: ChooseSpec, count: ChoiceCount) -> Self {
        Self {
            spec: ChooseSpec::target(spec).with_count(count),
            duration: PhaseOutDuration::UntilNextUntap,
            source_surface: None,
        }
    }

    /// Create a non-targeted phase-out effect for all matching permanents.
    pub fn all(filter: ObjectFilter) -> Self {
        Self {
            spec: ChooseSpec::all(filter),
            duration: PhaseOutDuration::UntilNextUntap,
            source_surface: None,
        }
    }

    /// Create a phase-out effect that phases out the source permanent.
    pub fn source() -> Self {
        Self {
            spec: ChooseSpec::Source,
            duration: PhaseOutDuration::UntilNextUntap,
            source_surface: None,
        }
    }
}

crate::effect_defaults!(PhaseOutEffect => PhaseOutEffect;
    EffectStructure, CostCapability, PreparedActionCapability, ManaProductionCapability, EffectForecast
);

impl crate::effects::TargetingCapability for PhaseOutEffect {
    fn get_target_spec(&self) -> Option<&ChooseSpec> {
        if self.spec.is_target() {
            Some(&self.spec)
        } else {
            None
        }
    }

    fn get_target_count(&self) -> Option<crate::effect::ChoiceCount> {
        if self.spec.is_target() {
            Some(self.spec.count())
        } else {
            None
        }
    }

    fn target_description(&self) -> &'static str {
        "permanent to phase out"
    }
}

impl EffectExecutor for PhaseOutEffect {
    fn execute(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<EffectOutcome, ExecutionError> {
        let duration_event_already_occurred = match self.duration {
            PhaseOutDuration::UntilSourceUntapsOrLeaves => game.duration_event_occurred(ctx.duration_window_start, |event| {
                event.downcast::<crate::events::PermanentUntappedEvent>().is_some_and(|event| event.permanent == ctx.source)
                    || event.downcast::<crate::events::ZoneChangeEvent>().is_some_and(|event| event.from == Zone::Battlefield && event.to != Zone::Battlefield && event.objects.contains(&ctx.source))
            })?,
            PhaseOutDuration::UntilVisitRollAtMost(maximum) => game.duration_event_occurred(ctx.duration_window_start, |event| {
                event.downcast::<crate::events::other::DieRolledEvent>().is_some_and(|event| event.is_attraction_visit && event.player == ctx.controller && event.result <= maximum)
            })?,
            PhaseOutDuration::UntilControllerCastsNthSpellInTurn(nth) => game.duration_event_occurred(ctx.duration_window_start, |event| {
                event.downcast::<crate::events::SpellCastEvent>().is_some_and(|cast| cast.caster == ctx.controller
                    && game.turn_store.turn_history.spell_cast_order_for_player(cast.spell, cast.caster) == Some(nth))
            })?,
            _ => false,
        };
        if duration_event_already_occurred { return Ok(EffectOutcome::count(0)); }
        if self.duration.is_until_source_leaves()
            && source_not_on_battlefield(game, ctx.source)
        {
            return Ok(EffectOutcome::count(0));
        }
        let result_policy = if self.spec.is_target() && self.spec.is_single() {
            ObjectApplyResultPolicy::SingleTargetResolvedOrInvalid
        } else {
            ObjectApplyResultPolicy::CountApplied
        };

        let schedules_return = self.duration == PhaseOutDuration::WhileSourceTappedWithReturnTrigger;
        let mut return_subjects = Vec::new();
        let mut affected = Vec::new();
        let apply_result = apply_to_selected_objects(
            game,
            ctx,
            &self.spec,
            result_policy,
            |game, _ctx, object_id| {
                if game
                    .object(object_id)
                    .is_some_and(|object| object.zone == Zone::Battlefield)
                    && !game.is_phased_out(object_id)
                {
                    if schedules_return && !return_subjects.contains(&object_id) {
                        return_subjects.push(object_id);
                    }
                    if !game.can_phase_out(object_id) || affected.contains(&object_id) {
                        return Ok(false);
                    }
                    affected.push(object_id);
                    Ok(true)
                } else {
                    Ok(false)
                }
            },
        )?;
        // CR 702.26h: the selected permanents phase out at the same time, so
        // an attachment phasing out with its host does so only indirectly.
        game.phase_out_simultaneously(&affected);
        if schedules_return && !return_subjects.is_empty() && !source_not_on_battlefield(game, ctx.source) {
            schedule_phase_in_on_untap_or_departure(game, ctx, return_subjects)?;
        }
        // "that hasn't been phased out with this Attraction" reads this
        // source's phase-out history.
        for &object_id in &affected {
            if game.is_phased_out(object_id) {
                game.record_phased_out_with_source(ctx.source, object_id);
            }
        }
        if let PhaseOutDuration::UntilVisitRollAtMost(max_result) = self.duration {
            for &object_id in &affected {
                game.hold_phased_out_until_visit_roll(object_id, ctx.controller, max_result);
            }
        }
        if let PhaseOutDuration::UntilControllerCastsNthSpellInTurn(nth) = self.duration {
            for &object_id in &affected {
                game.hold_phased_out_until_nth_spell(object_id, ctx.controller, nth);
            }
        }
        if self.duration == PhaseOutDuration::UntilEndOfTurn {
            for &object_id in &affected {
                game.hold_phased_out_until_end_of_turn(object_id);
            }
        }
        if self.duration.is_until_source_leaves() {
            for &object_id in &affected {
                game.hold_phased_out_until_source_leaves(object_id, ctx.source);
                if self.duration == PhaseOutDuration::UntilSourceLeavesThenTapped {
                    game.tap_as_held_phase_in(object_id);
                }
                if self.duration == PhaseOutDuration::UntilSourceUntapsOrLeaves {
                    game.release_phase_out_holds_when_source_untaps(ctx.source);
                }
            }
        }

        Ok(apply_result
            .outcome
            .with_affected_objects_from_game(game, affected))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::CardBuilder;
    use crate::ids::{CardId, PlayerId};
    use crate::types::CardType;

    #[test]
    fn phase_out_effect_respects_cant_phase_out_restriction() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let card = CardBuilder::new(CardId::from_raw(21), "Rooted Relic")
            .card_types(vec![CardType::Artifact])
            .build();
        let permanent_id = game.create_object_from_card(&card, alice, Zone::Battlefield);
        game.effect_store
            .cant_effects
            .cant_phase_out
            .insert(permanent_id);

        let mut ctx = ExecutionContext::new_default(permanent_id, alice);
        PhaseOutEffect::source()
            .execute(&mut game, &mut ctx)
            .expect("phase-out effect should resolve");

        assert!(
            !game.is_phased_out(permanent_id),
            "restricted permanent should not phase out"
        );
    }

    #[test]
    fn source_linked_phase_out_stays_held_then_releases_when_source_leaves() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let source_card = CardBuilder::new(CardId::from_raw(22), "Fading Seal")
            .card_types(vec![CardType::Enchantment])
            .build();
        let creature_card = CardBuilder::new(CardId::from_raw(23), "Patient Bear")
            .card_types(vec![CardType::Creature])
            .build();
        let source = game.create_object_from_card(&source_card, alice, Zone::Battlefield);
        let creature = game.create_object_from_card(&creature_card, alice, Zone::Battlefield);

        let mut ctx = ExecutionContext::new_default(source, alice);
        PhaseOutEffect::with_spec(ChooseSpec::Object(ObjectFilter::specific(creature)))
            .until_source_leaves()
            .with_source_surface(SourceReferenceSurface::ThisPermanentType(
                "this enchantment".to_string(),
            ))
            .execute(&mut game, &mut ctx)
            .expect("creature should phase out until the source leaves");
        assert!(game.is_phased_out(creature));
        assert!(
            !game
                .directly_phased_out_under(alice)
                .any(|candidate| candidate == creature),
            "held permanents must not phase in during their controller's untap step"
        );

        game.move_object_by_effect(source, Zone::Graveyard)
            .expect("source should leave the battlefield");
        assert!(
            !game.is_phased_out(creature),
            "held permanent should phase in as soon as the source leaves"
        );
    }
}
