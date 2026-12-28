//! Counter replacement effect matchers.

use crate::events::cause::{CauseFilter, CauseFilterRuntimeExt as _};
use crate::events::context::EventContext;
use crate::events::traits::{EventKind, GameEventType, ReplacementMatcher, downcast_event};
use crate::filter::ObjectFilterExt as _;
use crate::object::CounterType;
use crate::target::ObjectFilter;

use super::PutCountersEvent;

/// Matches when counters would be put on a permanent matching the filter.
#[derive(Debug, Clone)]
pub struct WouldPutCountersMatcher {
    pub filter: ObjectFilter,
    pub counter_type: Option<CounterType>,
    pub cause_filter: CauseFilter,
}

impl WouldPutCountersMatcher {
    pub fn new(filter: ObjectFilter, counter_type: Option<CounterType>) -> Self {
        Self {
            filter,
            counter_type,
            cause_filter: CauseFilter::any(),
        }
    }

    /// Matches any counter type on any permanent.
    pub fn any() -> Self {
        Self::new(ObjectFilter::permanent(), None)
    }

    /// Matches +1/+1 counters on any creature.
    pub fn plus_one_on_creature() -> Self {
        Self::new(ObjectFilter::creature(), Some(CounterType::PlusOnePlusOne))
    }

    /// Restrict this matcher to counters put by causes matching the filter.
    pub fn with_cause_filter(mut self, cause_filter: CauseFilter) -> Self {
        self.cause_filter = cause_filter;
        self
    }
}

impl ReplacementMatcher for WouldPutCountersMatcher {
    fn ignores_event_amount(&self) -> bool {
        true
    }

    fn may_match_event_kind(&self, kind: crate::events::EventKind) -> bool {
        matches!(kind, EventKind::PutCounters | EventKind::EnterBattlefield)
    }

    fn matches_entry_counter_kind(&self, kind: CounterType) -> bool {
        self.counter_type.is_none_or(|required| required == kind)
    }

    fn matches_entering_counter_prevention(
        &self,
        entry: &crate::events::EnterBattlefieldEvent,
        ctx: &EventContext,
    ) -> Result<bool, crate::static_ability_processor::StaticEffectDiscoveryError> {
        if !entry.enters_with_counters.iter().any(|(kind, count)| {
            *count > 0 && self.matches_entry_counter_kind(*kind)
        }) {
            return Ok(false);
        }
        let projected;
        let world = if let Some(world) = ctx.prospective_etb_game {
            world
        } else {
            projected = entry.try_prospective_game_state(ctx.game)?;
            let Some(world) = projected.as_ref() else { return Ok(false) };
            world
        };
        let Some(object) = world.object(entry.object) else { return Ok(false) };
        let controller = world.controller_of(object);
        let cause = crate::events::cause::EventCause::from_effect(entry.object, controller);
        Ok(self.cause_filter.matches(&cause, world, controller)
            && self.filter.matches(object, &ctx.filter_ctx, world))
    }

    fn matches_prepared_event(
        &self,
        event: &dyn GameEventType,
        ctx: &crate::events::context::PreparedEventContext,
    ) -> bool {
        if event.event_kind() != EventKind::PutCounters {
            return false;
        }

        let Some(put_counters) = downcast_event::<PutCountersEvent>(event) else {
            return false;
        };

        // Check counter type if specified
        if let Some(required_type) = &self.counter_type
            && put_counters.counter_type != *required_type
        {
            return false;
        }

        if !self.cause_filter.matches(
            &put_counters.cause,
            ctx.game,
            put_counters.affected_player(ctx.game),
        ) {
            return false;
        }

        // Check if target matches the filter
        match put_counters.target {
            crate::game_state::Target::Object(object) => ctx
                .game
                .object(object)
                .is_some_and(|obj| self.filter.matches(obj, &ctx.filter_ctx, ctx.game)),
            crate::game_state::Target::Player(_) => false,
        }
    }

    fn display(&self) -> String {
        match &self.counter_type {
            Some(ct) => format!(
                "When {} counters would be put on a permanent",
                ct.description()
            ),
            None => "When counters would be put on a permanent".to_string(),
        }
    }
}

/// Matches when counters would be removed from a permanent matching the filter.
#[derive(Debug, Clone)]
pub struct WouldRemoveCountersMatcher {
    pub filter: ObjectFilter,
    pub counter_type: Option<CounterType>,
}

impl WouldRemoveCountersMatcher {
    pub fn new(filter: ObjectFilter, counter_type: Option<CounterType>) -> Self {
        Self {
            filter,
            counter_type,
        }
    }

    /// Matches any counter type on any permanent.
    pub fn any() -> Self {
        Self::new(ObjectFilter::permanent(), None)
    }
}

impl ReplacementMatcher for WouldRemoveCountersMatcher {
    fn ignores_event_amount(&self) -> bool {
        true
    }

    fn may_match_event_kind(&self, kind: crate::events::EventKind) -> bool {
        matches!(kind, crate::events::EventKind::RemoveCounters)
    }

    fn matches_prepared_event(
        &self,
        event: &dyn GameEventType,
        ctx: &crate::events::context::PreparedEventContext,
    ) -> bool {
        if event.event_kind() != EventKind::RemoveCounters {
            return false;
        }

        let Some(remove_counters) = downcast_event::<super::RemoveCountersEvent>(event) else {
            return false;
        };

        // Check counter type if specified
        if let Some(required_type) = &self.counter_type
            && remove_counters.counter_type != *required_type
        {
            return false;
        }

        // Check if target matches the filter
        if let Some(obj) = ctx.game.object(remove_counters.target) {
            self.filter.matches(obj, &ctx.filter_ctx, ctx.game)
        } else {
            false
        }
    }

    fn display(&self) -> String {
        match &self.counter_type {
            Some(ct) => format!(
                "When {} counters would be removed from a permanent",
                ct.description()
            ),
            None => "When counters would be removed from a permanent".to_string(),
        }
    }
}

/// Player-targeted counterpart. Permanent-only removal matchers deliberately
/// retain their object filter and never match this carrier.
#[derive(Debug, Clone)]
pub struct WouldRemovePlayerCountersMatcher {
    pub player: crate::target::PlayerFilter,
    pub counter_type: Option<CounterType>,
}
impl WouldRemovePlayerCountersMatcher {
    pub fn new(player: crate::target::PlayerFilter, counter_type: Option<CounterType>) -> Self {
        Self {
            player,
            counter_type,
        }
    }
}
impl ReplacementMatcher for WouldRemovePlayerCountersMatcher {
    fn may_match_event_kind(&self, kind: crate::events::EventKind) -> bool {
        matches!(kind, crate::events::EventKind::RemoveCounters)
    }

    fn ignores_event_amount(&self) -> bool {
        true
    }

    fn matches_prepared_event(
        &self,
        event: &dyn GameEventType,
        ctx: &crate::events::context::PreparedEventContext,
    ) -> bool {
        use crate::filter::PlayerFilterExt as _;
        let Some(removal) = downcast_event::<super::RemovePlayerCountersEvent>(event) else {
            return false;
        };
        self.counter_type
            .is_none_or(|kind| kind == removal.counter_type)
            && self.player.matches_player(removal.player, &ctx.filter_ctx)
    }
    fn display(&self) -> String {
        match self.counter_type {
            Some(kind) => format!(
                "When {} counters would be removed from a player",
                kind.description()
            ),
            None => "When counters would be removed from a player".into(),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::cause::{CauseType, CauseTypeFilter};
    use crate::game_state::GameState;
    use crate::ids::{ObjectId, PlayerId};

    fn setup_game() -> GameState {
        crate::tests::test_helpers::setup_two_player_game()
    }

    #[test]
    fn test_would_put_counters_matcher() {
        let game = setup_game();
        let alice = PlayerId::from_index(0);

        let ctx = EventContext::for_controller(alice, &game);
        let matcher = WouldPutCountersMatcher::any();

        // The matcher needs an actual object in the game to match against
        // This test verifies the basic structure
        let event = PutCountersEvent::with_cause(
            crate::game_state::Target::Object(ObjectId::from_raw(1)),
            CounterType::PlusOnePlusOne,
            3,
            crate::events::cause::EventCause::effect(),
        );

        // Won't match because object doesn't exist in game
        assert!(!matcher.matches_event(&event, &ctx).expect("finite matcher fixture evaluates successfully"));
    }

    #[test]
    fn test_would_put_counters_with_type_filter() {
        let game = setup_game();
        let alice = PlayerId::from_index(0);

        let ctx = EventContext::for_controller(alice, &game);
        let matcher = WouldPutCountersMatcher::plus_one_on_creature();

        // Test with wrong counter type
        let event = PutCountersEvent::with_cause(
            crate::game_state::Target::Object(ObjectId::from_raw(1)),
            CounterType::Loyalty,
            3,
            crate::events::cause::EventCause::effect(),
        );

        // Won't match even if object existed because counter type is wrong
        assert!(!matcher.matches_event(&event, &ctx).expect("finite matcher fixture evaluates successfully"));
    }

    #[test]
    fn test_matcher_display() {
        let matcher = WouldPutCountersMatcher::any();
        assert_eq!(
            matcher.display(),
            "When counters would be put on a permanent"
        );

        let matcher = WouldPutCountersMatcher::plus_one_on_creature();
        assert_eq!(
            matcher.display(),
            "When +1/+1 counters would be put on a permanent"
        );
    }

    #[test]
    fn test_would_put_counters_with_cause_filter() {
        let game = setup_game();
        let alice = PlayerId::from_index(0);

        let ctx = EventContext::for_controller(alice, &game);
        let matcher = WouldPutCountersMatcher::any().with_cause_filter(CauseFilter {
            cause_type: Some(CauseTypeFilter::Exact(CauseType::Effect)),
            source_filter: None,
            controller_filter: None,
            ability_kind: None,
        });

        let event = PutCountersEvent::with_cause(
            crate::game_state::Target::Object(ObjectId::from_raw(1)),
            CounterType::PlusOnePlusOne,
            1,
            crate::events::cause::EventCause::from_combat_damage(ObjectId::from_raw(2), alice),
        );

        assert!(!matcher.matches_event(&event, &ctx).expect("finite matcher fixture evaluates successfully"));
    }
}
