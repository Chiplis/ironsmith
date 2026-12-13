//! "Whenever a counter is removed from [filter]" trigger.

use crate::events::EventKind;
use crate::events::other::MarkersChangedEvent;
use crate::filter::ObjectFilterExt as _;
use crate::filter::PlayerFilterExt as _;
use crate::target::ObjectFilter;
use crate::triggers::TriggerEvent;
use crate::triggers::matcher_trait::{TriggerContext, TriggerMatcher};

#[derive(Debug, Clone, PartialEq)]
pub struct CounterRemovedFromTrigger {
    pub filter: ObjectFilter,
    pub counter_type: Option<crate::object::CounterType>,
    pub last: bool,
    pub one_or_more: bool,
    pub caused_by_source: bool,
    /// The controller of the effect or cost that removed the counters.
    pub source_controller: Option<crate::target::PlayerFilter>,
}

impl CounterRemovedFromTrigger {
    pub fn new(filter: ObjectFilter) -> Self {
        Self {
            filter,
            counter_type: None,
            last: false,
            one_or_more: false,
            caused_by_source: false,
            source_controller: None,
        }
    }

    pub fn source_controller(mut self, player: crate::target::PlayerFilter) -> Self {
        self.source_controller = Some(player);
        self
    }

    pub fn one_or_more(mut self) -> Self {
        self.one_or_more = true;
        self
    }

    pub fn counter_type(mut self, counter_type: crate::object::CounterType) -> Self {
        self.counter_type = Some(counter_type);
        self
    }

    pub fn last(mut self) -> Self {
        self.last = true;
        self
    }

    pub fn caused_by_source(mut self) -> Self {
        self.caused_by_source = true;
        self
    }
}

impl TriggerMatcher for CounterRemovedFromTrigger {
    fn matches(&self, event: &TriggerEvent, ctx: &TriggerContext) -> bool {
        if event.kind() != EventKind::MarkersChanged {
            return false;
        }
        let Some(e) = event.downcast::<MarkersChangedEvent>() else {
            return false;
        };
        if !e.is_removed() {
            return false;
        }
        if self
            .counter_type
            .is_some_and(|counter_type| e.marker.as_counter() != Some(counter_type))
            || (self.last && e.count_after != Some(0))
        {
            return false;
        }
        if let Some(player) = &self.source_controller
            && !e.source_controller.is_some_and(|controller| player.matches_player(controller, &ctx.filter_ctx))
        { return false; }
        if self.caused_by_source && e.source != Some(ctx.source_id) {
            return false;
        }

        let Some(object_id) = e.object() else {
            return false;
        };

        if let Some(obj) = ctx.game.object(object_id) {
            self.filter.matches(obj, &ctx.filter_ctx, ctx.game)
        } else {
            false
        }
    }

    fn subscribed_kinds(&self) -> Option<Vec<EventKind>> {
        Some(vec![EventKind::MarkersChanged])
    }

    fn source_must_match_event_object(&self, event_kind: EventKind) -> bool {
        event_kind == EventKind::MarkersChanged && self.filter.source
    }

    fn trigger_count(&self, event: &TriggerEvent) -> u32 {
        if self.one_or_more || self.last {
            return 1;
        }
        event
            .downcast::<MarkersChangedEvent>()
            .map_or(1, |event| event.amount.max(1))
    }

    fn event_value_amount(&self, event: &TriggerEvent, ctx: &TriggerContext) -> Option<i32> {
        if !self.matches(event, ctx) {
            return None;
        }
        let event = event.downcast::<MarkersChangedEvent>()?;
        i32::try_from(event.amount).ok()
    }

    fn display_lead(&self) -> Option<crate::triggers::TriggerLead> {
        Some(if self.last { crate::triggers::TriggerLead::When } else { crate::triggers::TriggerLead::Whenever })
    }

    fn display(&self) -> String {
        let exiled_source = self.filter.source && self.filter.zone == Some(crate::zone::Zone::Exile);
        let zone = if exiled_source { " while it's exiled" } else { "" };
        let subject = if exiled_source {
            self.filter.source_surface.as_ref()
                .map(crate::target::SourceReferenceSurface::display_text)
                .unwrap_or_else(|| "this card".to_string())
        } else { self.filter.description() };
        if self.last {
            let counter = self.counter_type.map_or_else(
                || "counter".to_string(),
                |counter_type| format!("{} counter", counter_type.description()),
            );
            if let Some(player) = &self.source_controller {
                let verb = if matches!(player, crate::target::PlayerFilter::You) { "remove" } else { "removes" };
                return format!("When {} {verb} the last {counter} from {subject}{zone}", player.description());
            }
            return format!(
                "When the last {counter} is removed from {}{zone}",
                subject
            );
        }
        let counter_noun = self.counter_type.map_or_else(
            || "counter".to_string(),
            |counter_type| format!("{} counter", counter_type.description()),
        );
        let counter_phrase = if self.one_or_more {
            format!("one or more {counter_noun}s are")
        } else {
            format!("a {counter_noun} is")
        };
        let this_way = if self.caused_by_source {
            " this way"
        } else {
            ""
        };
        if let Some(player) = &self.source_controller {
            let verb = if matches!(player, crate::target::PlayerFilter::You) { "remove" } else { "removes" };
            let counters = if self.one_or_more { format!("one or more {counter_noun}s") } else { format!("a {counter_noun}") };
            return format!("Whenever {} {verb} {counters} from {subject}{this_way}{zone}", player.description());
        }
        format!(
            "Whenever {counter_phrase} removed from {}{this_way}{zone}",
            subject
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::definitions::grizzly_bears;
    use crate::ids::PlayerId;
    use crate::object::CounterType;
    use crate::zone::Zone;

    #[test]
    fn test_display() {
        let trigger = CounterRemovedFromTrigger::new(ObjectFilter::creature());
        assert!(trigger.display().contains("counter is removed"));
    }

    #[test]
    fn grouped_named_counter_display_keeps_the_counter_type() {
        let trigger = CounterRemovedFromTrigger::new(ObjectFilter::source_with_surface(
            crate::target::SourceReferenceSurface::ShortName("Chandra".to_string()),
        ))
        .counter_type(CounterType::Loyalty)
        .one_or_more();
        assert_eq!(
            trigger.display(),
            "Whenever one or more loyalty counters are removed from Chandra"
        );
    }

    #[test]
    fn last_counter_removal_preserves_the_acting_player() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source = game.create_object_from_definition(&grizzly_bears(), alice, Zone::Battlefield);
        let trigger = CounterRemovedFromTrigger::new(ObjectFilter::source())
            .counter_type(CounterType::Intervention).last()
            .source_controller(crate::target::PlayerFilter::You);
        let ctx = TriggerContext::for_source(source, alice, &game);
        for (actor, remaining, expected) in [(Some(alice), 0, true), (Some(bob), 0, false), (None, 0, false), (Some(alice), 1, false)] {
            let event = TriggerEvent::new(
                MarkersChangedEvent::removed(CounterType::Intervention, source, 1, None, actor).with_count_after(remaining),
                crate::provenance::ProvNodeId::default(),
            );
            assert_eq!(trigger.matches(&event, &ctx), expected, "{actor:?}, {remaining}");
        }
        assert!(trigger.display().starts_with("When you remove the last intervention counter"));
    }

    #[test]
    fn last_named_counter_uses_event_time_remainder_and_exact_type() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let source = game.create_object_from_definition(&grizzly_bears(), alice, Zone::Battlefield);
        let trigger = CounterRemovedFromTrigger::new(ObjectFilter::source())
            .counter_type(CounterType::Charge)
            .last();
        let ctx = TriggerContext::for_source(source, alice, &game);

        let still_has_one = TriggerEvent::new(
            MarkersChangedEvent::removed(CounterType::Charge, source, 1, None, None)
                .with_count_after(1),
            crate::provenance::ProvNodeId::default(),
        );
        let last = TriggerEvent::new(
            MarkersChangedEvent::removed(CounterType::Charge, source, 1, None, None)
                .with_count_after(0),
            crate::provenance::ProvNodeId::default(),
        );
        let wrong_type = TriggerEvent::new(
            MarkersChangedEvent::removed(CounterType::PlusOnePlusOne, source, 1, None, None)
                .with_count_after(0),
            crate::provenance::ProvNodeId::default(),
        );
        assert!(!trigger.matches(&still_has_one, &ctx));
        assert!(trigger.matches(&last, &ctx));
        assert!(!trigger.matches(&wrong_type, &ctx));
        assert!(trigger.last);
        assert_eq!(trigger.counter_type, Some(CounterType::Charge));
        assert!(trigger.filter.source);
    }

    #[test]
    fn grouped_this_way_trigger_matches_only_source_caused_removals_and_exports_amount() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let source = game.create_object_from_definition(&grizzly_bears(), alice, Zone::Battlefield);
        let other = game.create_object_from_definition(&grizzly_bears(), alice, Zone::Battlefield);
        let trigger = CounterRemovedFromTrigger::new(ObjectFilter::source_with_surface(
            crate::target::SourceReferenceSurface::ThisPermanentType("this creature".to_string()),
        ))
        .one_or_more()
        .caused_by_source();
        let ctx = TriggerContext::for_source(source, alice, &game);

        let matching = TriggerEvent::new_with_provenance(
            MarkersChangedEvent::removed(
                CounterType::PlusOnePlusOne,
                source,
                3,
                Some(source),
                Some(alice),
            ),
            crate::provenance::ProvNodeId::default(),
        );
        assert!(trigger.matches(&matching, &ctx));
        assert_eq!(trigger.trigger_count(&matching), 1);
        assert_eq!(trigger.event_value_amount(&matching, &ctx), Some(3));
        assert_eq!(
            trigger.display(),
            "Whenever one or more counters are removed from this creature this way"
        );
        let singular = CounterRemovedFromTrigger::new(ObjectFilter::source()).caused_by_source();
        assert_eq!(
            singular.trigger_count(&matching),
            3,
            "the ungrouped form triggers once for each removed counter"
        );

        let unrelated_cause = TriggerEvent::new_with_provenance(
            MarkersChangedEvent::removed(
                CounterType::PlusOnePlusOne,
                source,
                3,
                Some(other),
                Some(alice),
            ),
            crate::provenance::ProvNodeId::default(),
        );
        assert!(!trigger.matches(&unrelated_cause, &ctx));
        assert_eq!(trigger.event_value_amount(&unrelated_cause, &ctx), None);

        let wrong_object = TriggerEvent::new_with_provenance(
            MarkersChangedEvent::removed(
                CounterType::PlusOnePlusOne,
                other,
                3,
                Some(source),
                Some(alice),
            ),
            crate::provenance::ProvNodeId::default(),
        );
        assert!(!trigger.matches(&wrong_object, &ctx));
    }
}

#[cfg(test)]
#[test]
fn source_exile_filter_renders_the_event_qualifier_once() {
    use crate::triggers::matcher_trait::TriggerMatcher;
    let filter = ObjectFilter::source_with_surface(
        crate::target::SourceReferenceSurface::ThisPermanentType("this card".into()),
    ).in_zone(crate::zone::Zone::Exile);
    let trigger = CounterRemovedFromTrigger::new(filter).counter_type(crate::object::CounterType::Time);
    assert_eq!(trigger.display(), "Whenever a time counter is removed from this card while it's exiled");
    assert_eq!(trigger.last().display(), "When the last time counter is removed from this card while it's exiled");
}
