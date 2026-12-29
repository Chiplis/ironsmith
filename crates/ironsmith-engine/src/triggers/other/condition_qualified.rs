//! Event trigger qualified by an event-time `while` condition.

use crate::condition_eval::{ExternalEvaluationContext, evaluate_condition_external};
use crate::effect::Condition;
use crate::events::EventKind;
use crate::triggers::matcher_trait::{SimultaneousTriggerKey, TriggerContext, TriggerMatcher};
use crate::triggers::{Trigger, TriggerEvent};

#[derive(Debug, Clone)]
pub struct ConditionQualifiedTrigger {
    pub trigger: Trigger,
    pub condition: Condition,
    pub surface: String,
    pub stun_counter_reminder_surface: bool,
}

impl ConditionQualifiedTrigger {
    // CR 121.2: a grouped draw still has a distinct event object for
    // each "draws a card" qualifier. Keep the parent occurrence receipt.
    pub(crate) fn matching_draws(&self, event: &TriggerEvent, ctx: &TriggerContext) -> Option<Vec<TriggerEvent>> {
        let draw = event.downcast::<crate::events::CardsDrawnEvent>()?;
        if draw.cards.len() < 2
            || !self.trigger.downcast_ref::<crate::triggers::PlayerDrawsCardTrigger>()?.per_card
        {
            return None;
        }
        Some(draw.cards.iter().enumerate().filter_map(|(index, &card)| {
            let mut single = crate::events::CardsDrawnEvent::new_with_step_context(
                draw.player, vec![card], index == 0 && draw.is_first_this_turn,
                draw.is_during_players_draw_step,
                draw.cards_previously_drawn_this_draw_step.saturating_add(index as u32),
            );
            single.snapshots.extend(draw.snapshots.iter().find(|s| s.object_id == card).cloned());
            if index == 0 { single.miracle = draw.miracle.clone(); }
            let instance = event.with_inner_event(single);
            self.matches(&instance, ctx).then_some(instance)
        }).collect())
    }

    pub fn new(trigger: Trigger, condition: Condition, surface: String) -> Self {
        Self {
            trigger,
            condition,
            surface,
            stun_counter_reminder_surface: false,
        }
    }

    pub fn with_stun_counter_reminder_surface(mut self) -> Self {
        self.stun_counter_reminder_surface = true;
        self
    }
}

/// Surface marker for a triggered ability gated by a level-up range.
pub const LEVEL_RANGE_SURFACE_PREFIX: &str = "__ironsmith_level_range:";

impl TriggerMatcher for ConditionQualifiedTrigger {
    fn matches(&self, event: &TriggerEvent, ctx: &TriggerContext) -> bool {
        if let Some(draws) = self.matching_draws(event, ctx) {
            return !draws.is_empty();
        }
        self.trigger.matches(event, ctx)
            && evaluate_condition_external(
                ctx.game,
                &self.condition,
                &ExternalEvaluationContext {
                    controller: ctx.controller,
                    source: ctx.source_id,
                    defending_player: event
                        .downcast::<crate::events::combat::CreatureAttackedEvent>()
                        .and_then(|attack| {
                            crate::combat_state::defending_player_for_attack_event(
                                ctx.game,
                                attack.target,
                                attack.attacker,
                            )
                        }),
                    filter_source: Some(ctx.source_id),
                    triggering_event: Some(event),
                    iterated_player: event.trigger_player().or_else(|| event.player()),
                    trigger_identity: ctx.trigger_identity,
                    ..Default::default()
                },
            )
    }

    fn trigger_count(&self, event: &TriggerEvent) -> u32 {
        self.trigger.trigger_count(event)
    }

    fn trigger_count_with_context(&self, event: &TriggerEvent, ctx: &TriggerContext) -> u32 {
        if let Some(draws) = self.matching_draws(event, ctx) {
            return draws.len() as u32;
        }
        if self.matches(event, ctx) {
            self.trigger.trigger_count_with_context(event, ctx)
        } else {
            0
        }
    }

    fn event_value_amount(&self, event: &TriggerEvent, ctx: &TriggerContext) -> Option<i32> {
        self.matches(event, ctx)
            .then(|| self.trigger.event_value_amount(event, ctx))
            .flatten()
    }

    fn uses_snapshot(&self) -> bool {
        self.trigger.uses_snapshot()
    }

    fn looks_back_for_source(&self, event: &TriggerEvent) -> bool {
        self.trigger.looks_back_for_source(event)
    }

    fn subscribed_kinds(&self) -> Option<Vec<EventKind>> {
        self.trigger.subscribed_kinds()
    }

    fn source_must_match_event_object(&self, event_kind: EventKind) -> bool {
        self.trigger.source_must_match_event_object(event_kind)
    }

    fn simultaneous_trigger_key(&self, event: &TriggerEvent) -> Option<SimultaneousTriggerKey> {
        self.trigger.simultaneous_trigger_key(event)
    }

    fn display(&self) -> String {
        match self.display_parts() {
            Ok(reading) => reading.text(),
            Err((_, sentence)) => sentence,
        }
    }

    fn display_lead(&self) -> Option<crate::triggers::TriggerLead> {
        match self.display_parts() {
            Ok(reading) => Some(reading.lead),
            Err((lead, _)) => lead,
        }
    }

    fn clause_reading(&self) -> Option<crate::triggers::TriggerClauseReading> {
        self.display_parts().ok()
    }
}

impl ConditionQualifiedTrigger {
    /// [`TriggerMatcher::display`], in typed parts (`Ok`) when the
    /// qualification is an adverbial tail of an event that has a reading.
    fn display_parts(&self) -> Result<crate::triggers::TriggerClauseReading, (Option<crate::triggers::TriggerLead>, String)> {
        use crate::triggers::TriggerLead;
        let inner_lead = || self.trigger.display_lead();
        // A level-range gate (CR 711.2a) is presentation structure: the
        // ability is printed under its LEVEL header, not with a qualifier.
        if self.surface.starts_with(LEVEL_RANGE_SURFACE_PREFIX) {
            return self.trigger.clause_reading().ok_or_else(|| (inner_lead(), self.trigger.display()));
        }
        let condition = if self.surface.trim().is_empty() {
            crate::runtime_display::describe_condition(&self.condition)
        } else {
            self.surface.trim().to_string()
        };
        // "Whenever a spell or ability you control counters a spell" (Baral,
        // Chief of Compliance): the causing controller is the subject of the
        // active verb.
        if let Some(countered) = self.trigger.downcast_ref::<crate::triggers::SpellCounteredTrigger>()
            && countered.filter.is_none()
            && countered.controller == crate::target::PlayerFilter::Any
            && let Condition::TriggeringEventCausedBy {
                controller,
                effect_like_only: true,
            } = &self.condition
        {
            let agent = match controller {
                crate::target::PlayerFilter::You => Some("you control"),
                crate::target::PlayerFilter::Opponent => Some("an opponent controls"),
                _ => None,
            };
            if let Some(agent) = agent {
                return Err((Some(TriggerLead::Whenever), format!("Whenever a spell or ability {agent} counters a spell")));
            }
        }
        // "At the beginning of your first upkeep": the qualification is part
        // of the step's own name, so the surface is the whole event clause.
        if let Some(rest) = condition.strip_prefix("at the beginning of ") {
            return Err((Some(TriggerLead::At), format!("At the beginning of {rest}")));
        }
        // Mana-production qualifications can retain the complete authored
        // event clause, rather than joining two descriptions with "while".
        if self.trigger.downcast_ref::<crate::triggers::ManaFromSourceTrigger>().is_some()
            && matches!(self.condition, Condition::TurnHistory(ironsmith_core::TurnHistoryCondition::TriggeringManaIncludesSourceChosenColor))
            && !self.surface.trim().is_empty()
        {
            return Err((Some(TriggerLead::Whenever), format!("Whenever {}", self.surface.trim())));
        }
        // "Whenever you tap a land for {C}" / "Whenever a basic land is
        // tapped for mana of the chosen color": the produced-mana
        // qualification replaces the event's generic "for mana" tail.
        if self.trigger.downcast_ref::<crate::triggers::TapForManaTrigger>().is_some()
            && matches!(
                self.condition,
                Condition::TurnHistory(
                    ironsmith_core::TurnHistoryCondition::TriggeringManaIncludesSourceChosenColor
                        | ironsmith_core::TurnHistoryCondition::TriggeringManaIncludesSymbol(_)
                )
            )
            && self.surface.trim().starts_with("for ")
        {
            let event = self.trigger.display();
            if let Some(head) = event.strip_suffix(" for mana") {
                return Err((inner_lead(), format!("{head} {}", self.surface.trim())));
            }
        }
        // An adverbial qualification ("from anywhere other than exile",
        // "during your turn") reads directly after the event.
        // "by spending four or more mana to activate it" and "enters
        // transformed" are likewise part of the event's own wording.
        // "Whenever a spell or ability an opponent controls destroys a
        // noncreature permanent you control": the destroying agent reads as
        // the subject of the active verb.
        // "Whenever a spell or ability you control causes you to lose
        // exactly 1 life": the causal clause is the whole authored event.
        if condition.starts_with("a spell or ability ")
            && condition.contains(" causes ")
            && self.trigger.downcast_ref::<crate::triggers::PlayerLosesLifeTrigger>().is_some()
        {
            return Err((Some(TriggerLead::Whenever), format!("Whenever {condition}")));
        }
        // "Whenever a source you control deals damage, if at least one
        // permanent or player was dealt exactly 2 of that damage": an
        // authored event-time `if` qualification keeps its own clause.
        // "Whenever a source you control deals exactly 1 damage to you"
        // (Sahir, Visitor in Darkness): an exact damage amount reads inside
        // the damage event.
        if let Some(amount) = condition.strip_prefix("the damage is exactly ") {
            let event = self.trigger.display();
            if let Some((head, tail)) = event.split_once(" deals damage") {
                return Err((inner_lead(), format!("{head} deals exactly {amount} damage{tail}")));
            }
        }
        // "Whenever Miss Highwater deals combat damage to a player who
        // doesn't have a contract counter": a relative clause on the damaged
        // player reads directly after the event.
        if condition.starts_with("who ") {
            return Err((inner_lead(), format!("{} {}", self.trigger.display(), condition)));
        }
        if condition.starts_with("if ") {
            return Err((inner_lead(), format!("{}, {}", self.trigger.display(), condition)));
        }
        let event = self.trigger.display();
        if let Some(agent) = condition.strip_prefix("by ")
            && let Some(object) = event
                .strip_prefix("Whenever ")
                .and_then(|rest| rest.strip_suffix(" is destroyed"))
        {
            return Err((Some(TriggerLead::Whenever), format!("Whenever {agent} destroys {object}")));
        }
        if condition.starts_with("from ")
            || condition.starts_with("during ")
            || condition.starts_with("by ")
            || condition == "transformed"
            // "At end of combat on your turn" (Raid).
            || condition == "on your turn"
        {
            return match self.trigger.clause_reading() {
                Some(reading) => Ok(reading.with_qualifier(crate::triggers::TriggerQualifierKind::Other, condition)),
                None => Err((inner_lead(), format!("{} {}", self.trigger.display(), condition))),
            };
        }
        Err((inner_lead(), format!("{} while {}", self.trigger.display(), condition)))
    }
}

