//! "Whenever [filter] becomes tapped" trigger.

use crate::events::EventKind;
use crate::events::other::PermanentTappedEvent;
use crate::filter::ObjectFilterExt as _;
use crate::target::ObjectFilter;
use crate::triggers::TriggerEvent;
use crate::triggers::matcher_trait::{TriggerContext, TriggerMatcher};

#[derive(Debug, Clone, PartialEq)]
pub struct PermanentBecomesTappedTrigger {
    pub cost_kind: Option<ironsmith_core::OptionalCostKind>,
    pub filter: ObjectFilter,
    pub one_or_more: bool,
}

impl PermanentBecomesTappedTrigger {
    pub fn new(filter: ObjectFilter) -> Self {
        Self {
            cost_kind: None,
            filter,
            one_or_more: false,
        }
    }
}

impl TriggerMatcher for PermanentBecomesTappedTrigger {
    fn matches(&self, event: &TriggerEvent, ctx: &TriggerContext) -> bool {
        if event.kind() != EventKind::PermanentTapped {
            return false;
        }
        let Some(e) = event.downcast::<PermanentTappedEvent>() else {
            return false;
        };
        if self.cost_kind.as_ref().is_some_and(|kind| e.cost_kind.as_ref() != Some(kind)) {
            return false;
        }
        if self.filter.source && e.permanent != ctx.source_id { return false; }
        if let Some(snapshot) = &e.snapshot {
            self.filter
                .matches_snapshot(snapshot, &ctx.filter_ctx, ctx.game)
        } else if let Some(obj) = ctx.game.object(e.permanent) {
            self.filter.matches(obj, &ctx.filter_ctx, ctx.game)
        } else {
            false
        }
    }

    fn simultaneous_trigger_key(
        &self,
        event: &TriggerEvent,
    ) -> Option<crate::triggers::matcher_trait::SimultaneousTriggerKey> {
        (self.one_or_more && event.kind() == EventKind::PermanentTapped).then_some(
            crate::triggers::matcher_trait::SimultaneousTriggerKey::TapStateBatch { tapped: true },
        )
    }

    fn event_value_amount(&self, event: &TriggerEvent, ctx: &TriggerContext) -> Option<i32> {
        self.matches(event, ctx).then_some(1)
    }

    fn subscribed_kinds(&self) -> Option<Vec<EventKind>> {
        Some(vec![EventKind::PermanentTapped])
    }

    fn display_lead(&self) -> Option<crate::triggers::TriggerLead> {
        Some(crate::triggers::TriggerLead::Whenever)
    }

    fn display(&self) -> String {
        if let Some(kind) = &self.cost_kind {
            return format!("Whenever {} becomes tapped to pay a {} cost", self.filter.description(), kind.canonical_label().to_ascii_lowercase());
        }
        if self.one_or_more {
            let mut filter = self.filter.clone();
            filter.set_plural_object_noun_surface(true);
            let mut subject = filter.description();
            // A filter without a plural surface still reads as a singular
            // noun phrase ("a creature you control").
            if subject.starts_with("a ") || subject.starts_with("an ") {
                subject = crate::triggers::combat::pluralize_one_or_more_attack_subject(&subject);
            }
            format!("Whenever one or more {subject} become tapped")
        } else {
            format!("Whenever {} becomes tapped", self.filter.description())
        }
    }
}

/// "Whenever this and at least one other <filter> become tapped": the
/// source's own tap event, when its simultaneous action (CR 603.2c) also
/// tapped another permanent matching `other`. Separate actions never pair.
#[derive(Debug, Clone, PartialEq)]
pub struct SourceAndOtherBecomeTappedTrigger {
    pub other: ObjectFilter,
}

impl TriggerMatcher for SourceAndOtherBecomeTappedTrigger {
    fn matches(&self, event: &TriggerEvent, ctx: &TriggerContext) -> bool {
        if event.kind() != EventKind::PermanentTapped {
            return false;
        }
        let Some(own) = event.downcast::<PermanentTappedEvent>() else {
            return false;
        };
        if own.permanent != ctx.source_id {
            return false;
        }
        let Some(batch) = event.simultaneous_batch() else {
            return false;
        };
        let history = &ctx.game.turn_store.turn_history;
        history
            .event_records
            .iter()
            .chain(history.staged_event_records.iter())
            .filter(|record| record.event.simultaneous_batch() == Some(batch))
            .filter_map(|record| record.event.downcast::<PermanentTappedEvent>())
            .any(|other| {
                other.permanent != ctx.source_id
                    && match &other.snapshot {
                        Some(snapshot) => self.other.matches_snapshot(snapshot, &ctx.filter_ctx, ctx.game),
                        None => ctx
                            .game
                            .object(other.permanent)
                            .is_some_and(|object| self.other.matches(object, &ctx.filter_ctx, ctx.game)),
                    }
            })
    }

    fn subscribed_kinds(&self) -> Option<Vec<EventKind>> {
        Some(vec![EventKind::PermanentTapped])
    }

    fn display_lead(&self) -> Option<crate::triggers::TriggerLead> {
        Some(crate::triggers::TriggerLead::Whenever)
    }

    fn display(&self) -> String {
        let other = self.other.description();
        let other = other.strip_prefix("another ").map(|rest| format!("other {rest}")).unwrap_or(other);
        format!("Whenever this and at least one {other} become tapped")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_display() {
        let trigger = PermanentBecomesTappedTrigger::new(ObjectFilter::creature());
        assert!(trigger.display().contains("becomes tapped"));
    }
}
