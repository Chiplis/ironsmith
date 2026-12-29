//! Zone change replacement effect matchers.

use crate::events::cause::{CauseFilter, CauseFilterRuntimeExt as _};
use crate::events::context::EventContext;
use crate::events::traits::{
    EventKind, GameEventType, ReplacementMatcher, ReplacementPriority, downcast_event,
};
use crate::events::{DamageEvent, DamageTarget};
use crate::filter::PlayerFilterExt;
use crate::filter::{ObjectFilterExt as _, StackObjectKind};
use crate::ids::ObjectId;
use crate::target::ObjectFilter;
use crate::zone::Zone;
use ironsmith_core::DamagedBySource;

use super::{EnterBattlefieldEvent, ZoneChangeEvent};

/// Matches when an object matching the filter would enter the battlefield.
#[derive(Debug, Clone)]
pub struct WouldEnterBattlefieldMatcher {
    pub filter: ObjectFilter,
    pub stable_id: Option<crate::ids::StableId>,
}

impl WouldEnterBattlefieldMatcher {
    pub fn new(filter: ObjectFilter) -> Self {
        Self {
            filter,
            stable_id: None,
        }
    }

    pub fn with_stable_id(mut self, stable_id: crate::ids::StableId) -> Self {
        self.stable_id = Some(stable_id);
        self
    }

    /// Matches any creature entering the battlefield.
    pub fn creature() -> Self {
        Self::new(ObjectFilter::creature())
    }

    /// Matches any permanent entering the battlefield.
    pub fn any() -> Self {
        Self::new(ObjectFilter::permanent())
    }

    fn matches_in_prospective_game(
        &self,
        object_id: ObjectId,
        prospective_game: &crate::game_state::GameState,
        ctx: &EventContext,
    ) -> bool {
        let Some(obj) = prospective_game.object(object_id) else {
            return false;
        };
        if self
            .stable_id
            .is_some_and(|stable_id| obj.stable_id != stable_id)
        {
            return false;
        }
        let view = crate::derived_view::DerivedGameView::new(prospective_game);
        self.filter
            .matches_with_view(obj, &ctx.filter_ctx, prospective_game, &view)
    }

    fn matches_would_enter_event(
        &self, event: &EnterBattlefieldEvent,
        ctx: &crate::events::context::PreparedEventContext,
    ) -> bool {
        // "creatures that weren't cast enter ...": the cast happened to the
        // resolving spell, not to the prospective permanent, so a spell's own
        // cast record decides the uncast requirement (CR 601.1, 614.12).
        if self.filter.not_cast
            && event.from == Some(Zone::Stack)
            && ctx.game.object(event.object).and_then(|object| ctx.game.stack_cast(object)).is_some()
        {
            return false;
        }
        ctx.prospective_entry_world(event.object).is_some_and(|world|
            self.matches_in_prospective_game(event.object, world, ctx))
    }

}

impl ReplacementMatcher for WouldEnterBattlefieldMatcher {

    fn may_match_event_kind(&self, kind: EventKind) -> bool {
        matches!(kind, EventKind::ZoneChange | EventKind::EnterBattlefield)
    }

    fn applies_from_entering_source(&self) -> bool {
        self.filter.source
    }

    fn matches_prepared_event(&self, event: &dyn GameEventType, ctx: &crate::events::context::PreparedEventContext) -> bool {
        match event.event_kind() {
            EventKind::ZoneChange => {
                let Some(zone_change) = downcast_event::<ZoneChangeEvent>(event) else {
                    return false;
                };
                if zone_change.to != Zone::Battlefield {
                    return false;
                }
                zone_change.objects.iter().copied().any(|object| {
                    self.matches_would_enter_event(
                        &EnterBattlefieldEvent::new(object, zone_change.from),
                        ctx,
                    )
                })
            }
            EventKind::EnterBattlefield => {
                let Some(etb) = downcast_event::<EnterBattlefieldEvent>(event) else {
                    return false;
                };
                self.matches_would_enter_event(etb, ctx)
            }
            _ => false,
        }
    }

    fn display(&self) -> String {
        "When a permanent would enter".to_string()
    }
}

/// Matches when this specific permanent would enter the battlefield.
#[derive(Debug, Clone)]
pub struct ThisWouldEnterBattlefieldMatcher;

impl ReplacementMatcher for ThisWouldEnterBattlefieldMatcher {

    fn may_match_event_kind(&self, kind: EventKind) -> bool {
        matches!(kind, EventKind::ZoneChange | EventKind::EnterBattlefield)
    }

    fn applies_from_entering_source(&self) -> bool {
        true
    }

    fn matches_prepared_event(&self, event: &dyn GameEventType, ctx: &crate::events::context::PreparedEventContext) -> bool {
        let object_id = match event.event_kind() {
            EventKind::ZoneChange => {
                let Some(zone_change) = downcast_event::<ZoneChangeEvent>(event) else {
                    return false;
                };
                if zone_change.to != Zone::Battlefield {
                    return false;
                }
                let Some(&obj) = zone_change.objects.first() else {
                    return false;
                };
                obj
            }
            EventKind::EnterBattlefield => {
                let Some(etb) = downcast_event::<EnterBattlefieldEvent>(event) else {
                    return false;
                };
                etb.object
            }
            _ => return false,
        };

        ctx.source == Some(object_id)
    }

    fn priority(&self) -> ReplacementPriority {
        ReplacementPriority::Other
    }

    fn display(&self) -> String {
        "When this permanent would enter".to_string()
    }
}

/// Matches when an object matching the filter would die.
#[derive(Debug, Clone)]
pub struct WouldDieMatcher {
    pub filter: ObjectFilter,
}

impl WouldDieMatcher {
    pub fn new(filter: ObjectFilter) -> Self {
        Self { filter }
    }

    /// Matches any creature dying.
    pub fn creature() -> Self {
        Self::new(ObjectFilter::creature())
    }

    /// Matches any permanent dying.
    pub fn any() -> Self {
        Self::new(ObjectFilter::permanent())
    }
}

impl ReplacementMatcher for WouldDieMatcher {
    fn may_match_event_kind(&self, kind: crate::events::EventKind) -> bool {
        matches!(kind, crate::events::EventKind::ZoneChange)
    }


    fn matches_prepared_event(&self, event: &dyn GameEventType, ctx: &crate::events::context::PreparedEventContext) -> bool {
        if event.event_kind() != EventKind::ZoneChange {
            return false;
        }

        let Some(zone_change) = downcast_event::<ZoneChangeEvent>(event) else {
            return false;
        };
        if zone_change.from != Zone::Battlefield || zone_change.to != Zone::Graveyard {
            return false;
        }
        if let Some(obj) = zone_change
            .objects
            .first()
            .and_then(|&id| ctx.game.object(id))
        {
            self.filter.matches(obj, &ctx.filter_ctx, ctx.game)
        } else {
            false
        }
    }

    fn display(&self) -> String {
        "When a creature would die".to_string()
    }
}

/// Matches when an object would die after being dealt damage by a specific source this turn.
#[derive(Debug, Clone)]
pub struct WouldDieDamagedBySourceThisTurnMatcher {
    pub filter: ObjectFilter,
    pub damaged_by: DamagedBySource,
    /// "A creature dealt damage this way": only the permanents one
    /// resolution dealt damage to, rather than everything the source damaged
    /// this turn.
    pub victims: Option<Vec<crate::ids::StableId>>,
}

impl WouldDieDamagedBySourceThisTurnMatcher {
    pub fn new(filter: ObjectFilter, damaged_by: DamagedBySource) -> Self {
        Self {
            filter,
            damaged_by,
            victims: None,
        }
    }

    pub fn with_victims(mut self, victims: Vec<crate::ids::StableId>) -> Self {
        self.victims = Some(victims);
        self
    }

    fn resolve_damager(&self, ctx: &EventContext) -> Option<ObjectId> {
        let source = ctx.source?;
        match self.damaged_by {
            DamagedBySource::ThisCreature => Some(source),
            DamagedBySource::EquippedCreature | DamagedBySource::EnchantedCreature => ctx
                .game
                .object(source)
                .and_then(|obj| obj.attached_to.and_then(|target| target.object_id())),
        }
    }

    fn victim_matches(
        &self,
        victim_id: ObjectId,
        zc: &ZoneChangeEvent,
        ctx: &EventContext,
    ) -> bool {
        if let Some(snapshot) = zc.snapshot.as_ref()
            && snapshot.object_id == victim_id
        {
            return self
                .filter
                .matches_snapshot(snapshot, &ctx.filter_ctx, ctx.game);
        }

        ctx.game
            .object(victim_id)
            .is_some_and(|obj| self.filter.matches(obj, &ctx.filter_ctx, ctx.game))
    }
}

impl ReplacementMatcher for WouldDieDamagedBySourceThisTurnMatcher {
    fn may_match_event_kind(&self, kind: crate::events::EventKind) -> bool {
        matches!(kind, crate::events::EventKind::ZoneChange)
    }


    fn matches_prepared_event(&self, event: &dyn GameEventType, ctx: &crate::events::context::PreparedEventContext) -> bool {
        if event.event_kind() != EventKind::ZoneChange {
            return false;
        }

        let Some(zone_change) = downcast_event::<ZoneChangeEvent>(event) else {
            return false;
        };
        if zone_change.from != Zone::Battlefield || zone_change.to != Zone::Graveyard {
            return false;
        }
        let Some(damager_id) = self.resolve_damager(ctx) else {
            return false;
        };
        let damager_stable_id = ctx.game.object(damager_id).map(|obj| obj.stable_id);

        zone_change.objects.iter().any(|&victim_id| {
            let victim_stable_id = zone_change.snapshot.as_ref().and_then(|snapshot| {
                (snapshot.object_id == victim_id).then_some(snapshot.stable_id)
            });
            if let Some(victims) = &self.victims {
                let stable_id = victim_stable_id
                    .or_else(|| ctx.game.object(victim_id).map(|obj| obj.stable_id));
                if !stable_id.is_some_and(|stable_id| victims.contains(&stable_id)) {
                    return false;
                }
            }
            self.victim_matches(victim_id, zone_change, ctx)
                && ctx
                    .game
                    .turn_store
                    .turn_history
                    .creature_was_damaged_by_source_identity_this_turn(
                        victim_id,
                        victim_stable_id,
                        damager_id,
                        damager_stable_id,
                    )
        })
    }

    fn display(&self) -> String {
        let source_text = match self.damaged_by {
            DamagedBySource::ThisCreature => "this creature",
            DamagedBySource::EquippedCreature => "equipped creature",
            DamagedBySource::EnchantedCreature => "enchanted creature",
        };
        format!(
            "When {} dealt damage by {} this turn would die",
            self.filter.description(),
            source_text
        )
    }
}

/// Matches a would-die event after damage from any source satisfying a typed
/// filter at the time that damage was dealt.
#[derive(Debug, Clone)]
pub struct WouldDieDamagedByFilteredSourceThisTurnMatcher {
    pub victim_filter: ObjectFilter,
    pub damager_filter: ObjectFilter,
}

impl WouldDieDamagedByFilteredSourceThisTurnMatcher {
    pub fn new(victim_filter: ObjectFilter, damager_filter: ObjectFilter) -> Self {
        Self {
            victim_filter,
            damager_filter,
        }
    }

    fn victim_matches(
        &self,
        victim_id: ObjectId,
        zone_change: &ZoneChangeEvent,
        ctx: &EventContext,
    ) -> bool {
        if let Some(snapshot) = zone_change.snapshot.as_ref()
            && snapshot.object_id == victim_id
        {
            return self
                .victim_filter
                .matches_snapshot(snapshot, &ctx.filter_ctx, ctx.game);
        }
        ctx.game.object(victim_id).is_some_and(|object| {
            self.victim_filter
                .matches(object, &ctx.filter_ctx, ctx.game)
        })
    }

    fn was_damaged_by_matching_source(
        &self,
        victim_id: ObjectId,
        victim_stable_id: Option<crate::ids::StableId>,
        ctx: &EventContext,
    ) -> bool {
        ctx.game
            .turn_store
            .turn_history
            .projected_records()
            .any(|record| {
                let Some(damage) = record.event.downcast::<DamageEvent>() else {
                    return false;
                };
                if damage.amount == 0 {
                    return false;
                }
                let target_matches = match damage.target {
                    DamageTarget::Object(target) if target == victim_id => true,
                    DamageTarget::Object(_) => victim_stable_id.is_some_and(|stable_id| {
                        damage
                            .target_snapshot
                            .as_ref()
                            .is_some_and(|snapshot| snapshot.stable_id == stable_id)
                    }),
                    DamageTarget::Player(_) => false,
                };
                if !target_matches {
                    return false;
                }

                if let Some(source_snapshot) = record.source_snapshot.as_ref() {
                    return self.damager_filter.matches_snapshot(
                        source_snapshot,
                        &ctx.filter_ctx,
                        ctx.game,
                    );
                }
                ctx.game.object(damage.source).is_some_and(|source| {
                    self.damager_filter
                        .matches(source, &ctx.filter_ctx, ctx.game)
                })
            })
    }
}

impl ReplacementMatcher for WouldDieDamagedByFilteredSourceThisTurnMatcher {
    fn may_match_event_kind(&self, kind: crate::events::EventKind) -> bool {
        matches!(kind, crate::events::EventKind::ZoneChange)
    }


    fn matches_prepared_event(&self, event: &dyn GameEventType, ctx: &crate::events::context::PreparedEventContext) -> bool {
        if event.event_kind() != EventKind::ZoneChange {
            return false;
        }
        let Some(zone_change) = downcast_event::<ZoneChangeEvent>(event) else {
            return false;
        };
        if zone_change.from != Zone::Battlefield || zone_change.to != Zone::Graveyard {
            return false;
        }

        zone_change.objects.iter().any(|&victim_id| {
            let victim_stable_id = zone_change.snapshot.as_ref().and_then(|snapshot| {
                (snapshot.object_id == victim_id).then_some(snapshot.stable_id)
            });
            self.victim_matches(victim_id, zone_change, ctx)
                && self.was_damaged_by_matching_source(victim_id, victim_stable_id, ctx)
        })
    }

    fn display(&self) -> String {
        format!(
            "When {} dealt damage this turn by {} would die",
            self.victim_filter.description(),
            self.damager_filter.description()
        )
    }
}

/// Matches when this specific permanent would die.
#[derive(Debug, Clone)]
pub struct ThisWouldDieMatcher;

impl ReplacementMatcher for ThisWouldDieMatcher {
    fn may_match_event_kind(&self, kind: crate::events::EventKind) -> bool {
        matches!(kind, crate::events::EventKind::ZoneChange)
    }

    fn ignores_event_amount(&self) -> bool {
        true
    }


    fn matches_prepared_event(&self, event: &dyn GameEventType, ctx: &crate::events::context::PreparedEventContext) -> bool {
        let object_id = if event.event_kind() == EventKind::ZoneChange {
            let Some(zone_change) = downcast_event::<ZoneChangeEvent>(event) else {
                return false;
            };
            if zone_change.from != Zone::Battlefield || zone_change.to != Zone::Graveyard {
                return false;
            }
            let Some(&obj) = zone_change.objects.first() else {
                return false;
            };
            obj
        } else {
            return false;
        };

        ctx.source == Some(object_id)
    }

    fn priority(&self) -> ReplacementPriority {
        ReplacementPriority::Other
    }

    fn display(&self) -> String {
        "When this permanent would die".to_string()
    }
}

/// Matches when an object would go to the graveyard from any zone.
#[derive(Debug, Clone)]
pub struct WouldGoToGraveyardMatcher {
    pub filter: ObjectFilter,
}

impl WouldGoToGraveyardMatcher {
    pub fn new(filter: ObjectFilter) -> Self {
        Self { filter }
    }
}

impl ReplacementMatcher for WouldGoToGraveyardMatcher {
    fn may_match_event_kind(&self, kind: crate::events::EventKind) -> bool {
        matches!(kind, crate::events::EventKind::ZoneChange)
    }


    fn matches_prepared_event(&self, event: &dyn GameEventType, ctx: &crate::events::context::PreparedEventContext) -> bool {
        if event.event_kind() != EventKind::ZoneChange {
            return false;
        }

        let Some(zone_change) = downcast_event::<ZoneChangeEvent>(event) else {
            return false;
        };
        if zone_change.to != Zone::Graveyard {
            return false;
        }
        if let Some(obj) = zone_change
            .objects
            .first()
            .and_then(|&id| ctx.game.object(id))
        {
            self.filter.matches(obj, &ctx.filter_ctx, ctx.game)
        } else {
            false
        }
    }

    fn display(&self) -> String {
        "When an object would be put into a graveyard".to_string()
    }
}

/// Matches when an object matching the filter would move between specific zones.
#[derive(Debug, Clone)]
pub struct WouldChangeZoneMatcher {
    /// Subject of "if a player would put ... onto the battlefield".
    pub(crate) putting_player: Option<crate::target::PlayerFilter>,
    pub filter: ObjectFilter,
    pub from_zone: Option<Zone>,
    pub to_zone: Option<Zone>,
    pub excluded_to_zones: Vec<Zone>,
    pub cause_filter: Option<CauseFilter>,
    pub require_cause_source_match: bool,
    /// Match the finishing move of this successfully resolving spell only.
    pub require_resolving_object_match: bool,
    /// Tagged-object snapshots captured when a delayed matcher is registered.
    /// These keep tag-aware filters meaningful after the resolving effect's
    /// execution context is gone and preserve stable identity across zones.
    pub frozen_tagged_objects:
        std::collections::HashMap<crate::tag::TagKey, Vec<crate::snapshot::ObjectSnapshot>>,
}

impl WouldChangeZoneMatcher {
    pub fn new(filter: ObjectFilter, from_zone: Option<Zone>, to_zone: Option<Zone>) -> Self {
        Self {
            filter,
            from_zone,
            to_zone,
            putting_player: None,
            excluded_to_zones: Vec::new(),
            cause_filter: None,
            require_cause_source_match: false,
            require_resolving_object_match: false,
            frozen_tagged_objects: std::collections::HashMap::new(),
        }
    }

    pub(crate) fn entry_actor(
        &self, change: &ZoneChangeEvent, game: &crate::game_state::GameState,
    ) -> Option<crate::ids::PlayerId> {
        self.putting_player.as_ref()?;
        change.putting_player.or(change.cause.source_controller)
            .or_else(|| change.snapshot.as_ref().map(|snapshot| snapshot.owner))
            .or_else(|| game.object(*change.objects.first()?).map(|obj| obj.owner))
    }

    pub fn excluding_destinations(mut self, zones: Vec<Zone>) -> Self {
        self.excluded_to_zones = zones;
        self
    }

    pub fn with_cause_filter(mut self, cause_filter: CauseFilter) -> Self {
        self.cause_filter = Some(cause_filter);
        self
    }

    pub fn requiring_cause_source_match(mut self) -> Self {
        self.require_cause_source_match = true;
        self
    }

    pub fn with_frozen_tagged_objects(
        mut self,
        tagged_objects: std::collections::HashMap<
            crate::tag::TagKey,
            Vec<crate::snapshot::ObjectSnapshot>,
        >,
    ) -> Self {
        self.frozen_tagged_objects = tagged_objects;
        self
    }
}

impl ReplacementMatcher for WouldChangeZoneMatcher {
    fn may_match_event_kind(&self, kind: crate::events::EventKind) -> bool {
        matches!(kind, crate::events::EventKind::ZoneChange)
    }


    fn applies_from_entering_source(&self) -> bool {
        self.filter.source
    }

    fn matches_prepared_event(&self, event: &dyn GameEventType, ctx: &crate::events::context::PreparedEventContext) -> bool {
        if event.event_kind() != EventKind::ZoneChange {
            return false;
        }

        let Some(zone_change) = downcast_event::<ZoneChangeEvent>(event) else {
            return false;
        };

        if let Some(filter) = &self.putting_player
            && !self.entry_actor(zone_change, ctx.game)
                .is_some_and(|actor| filter.matches_player(actor, &ctx.filter_ctx))
        {
            return false;
        }
        if self.from_zone.is_some_and(|zone| zone_change.from != zone) {
            return false;
        }
        if self.to_zone.is_some_and(|zone| zone_change.to != zone) {
            return false;
        }
        if self.excluded_to_zones.contains(&zone_change.to) {
            return false;
        }
        if let Some(cause_filter) = &self.cause_filter
            && !cause_filter.matches(&zone_change.cause, ctx.game, ctx.controller)
        {
            return false;
        }
        if self.require_resolving_object_match && !zone_change.cause.resolving_spell
            .is_some_and(|spell|zone_change.objects.contains(&spell)) { return false; }
        if self.require_cause_source_match
            && !zone_change
                .cause
                .source
                .is_some_and(|source| zone_change.objects.contains(&source))
        {
            return false;
        }

        let mut filter_ctx = ctx.filter_ctx.clone();
        filter_ctx
            .tagged_objects
            .extend(self.frozen_tagged_objects.clone());

        if self.to_zone == Some(Zone::Battlefield)
            && self.from_zone.is_none()
            && self.filter.zone.is_none()
            && self.filter.stack_kind.is_none()
        {
            let mut filter = self.filter.clone();
            // Zone alternatives qualify the move's origin. Type, name and
            // other characteristics qualify the prospective permanent (614.12).
            if !filter.any_of.is_empty() {
                filter.any_of.retain(|branch| branch.zone.is_none_or(|zone| zone == zone_change.from));
                if filter.any_of.is_empty() {
                    return false;
                }
                for branch in &mut filter.any_of {
                    branch.zone = None;
                }
            }
            // The cast happened to the spell in its original zone. Apply the
            // remaining characteristics to the permanent as it would enter.
            let requires_uncast = std::mem::take(&mut filter.not_cast);
            return zone_change.objects.iter().any(|&id| {
                if requires_uncast && zone_change.from == Zone::Stack
                    && ctx.game.object(id).and_then(|object| ctx.game.stack_cast(object)).is_some()
                {
                    return false;
                }
                ctx.prospective_entry_world(id).is_some_and(|world| {
                    world.object(id).is_some_and(|object| filter.matches(object, &filter_ctx, world))
                })
            });
        }

        if zone_change.from == Zone::Stack {
            let mut filter = self.filter.clone();

            if filter.zone == Some(Zone::Stack) {
                filter.zone = None;
            }
            if filter.stack_kind == Some(StackObjectKind::Spell) {
                filter.stack_kind = None;
            }
            // "if one or more creatures would enter from exile or after being
            // cast from exile" (Don't Blink): with no fixed origin zone, a
            // non-stack zone on the filter names a resolving spell's cast
            // origin, so the spell entering from the stack is judged by where
            // it was cast from.
            if self.from_zone.is_none()
                && filter.zone.is_some_and(|zone| zone != Zone::Stack)
                && filter.stack_kind.is_none()
            {
                filter.stack_kind = Some(StackObjectKind::Spell);
            }

            if let Some(snapshot) = zone_change.snapshot.as_ref().or(ctx.event_source_snapshot) {
                return filter.matches_snapshot(snapshot, &filter_ctx, ctx.game);
            }
        }

        if let Some(obj) = zone_change
            .objects
            .first()
            .and_then(|&id| ctx.game.object(id))
        {
            self.filter.matches(obj, &filter_ctx, ctx.game)
                || self.matches_prepared_merged_card_component_only(zone_change, ctx)
        } else {
            false
        }
    }

    fn matches_prepared_merged_card_component_only(
        &self,
        zone_change: &ZoneChangeEvent,
        ctx: &crate::events::context::PreparedEventContext,
    ) -> bool {
        if zone_change.from == Zone::Stack
            || self.from_zone.is_some_and(|zone| zone_change.from != zone)
            || self.to_zone.is_some_and(|zone| zone_change.to != zone)
            || self.cause_filter.as_ref().is_some_and(|cause_filter| {
                !cause_filter.matches(&zone_change.cause, ctx.game, ctx.controller)
            })
            || (self.require_cause_source_match
                && !zone_change
                    .cause
                    .source
                    .is_some_and(|source| zone_change.objects.contains(&source)))
        {
            return false;
        }

        let Some(object) = zone_change
            .objects
            .first()
            .and_then(|object_id| ctx.game.object(*object_id))
        else {
            return false;
        };
        let mut filter_ctx = ctx.filter_ctx.clone();
        filter_ctx
            .tagged_objects
            .extend(self.frozen_tagged_objects.clone());
        if object.kind != crate::object::ObjectKind::Token
            || self.filter.matches(object, &filter_ctx, ctx.game)
        {
            return false;
        }
        ctx.game
            .merged_permanent(object.stable_id)
            .is_some_and(|merged| {
                merged.components.iter().any(|component| {
                    component.object.kind == crate::object::ObjectKind::Card
                        && self
                            .filter
                            .matches(&component.object, &filter_ctx, ctx.game)
                })
            })
    }

    fn display(&self) -> String {
        let from = self
            .from_zone
            .map(|zone| format!(" from {zone:?}"))
            .unwrap_or_default();
        let to = self
            .to_zone
            .map(|zone| format!(" to {zone:?}"))
            .unwrap_or_default();
        format!("When an object would change zones{from}{to}")
    }
}

/// Matches when an object would be exiled.
#[derive(Debug, Clone)]
pub struct WouldBeExiledMatcher {
    pub filter: ObjectFilter,
}

impl WouldBeExiledMatcher {
    pub fn new(filter: ObjectFilter) -> Self {
        Self { filter }
    }
}

impl ReplacementMatcher for WouldBeExiledMatcher {
    fn may_match_event_kind(&self, kind: crate::events::EventKind) -> bool {
        matches!(kind, crate::events::EventKind::ZoneChange)
    }


    fn matches_prepared_event(&self, event: &dyn GameEventType, ctx: &crate::events::context::PreparedEventContext) -> bool {
        if event.event_kind() != EventKind::ZoneChange {
            return false;
        }

        let Some(zone_change) = downcast_event::<ZoneChangeEvent>(event) else {
            return false;
        };

        if zone_change.to != Zone::Exile {
            return false;
        }

        if let Some(obj) = zone_change
            .objects
            .first()
            .and_then(|&id| ctx.game.object(id))
        {
            self.filter.matches(obj, &ctx.filter_ctx, ctx.game)
        } else {
            false
        }
    }

    fn display(&self) -> String {
        "When an object would be exiled".to_string()
    }
}

/// Matches when this specific object would be put into a graveyard from anywhere.
///
/// Unlike `ThisWouldDieMatcher` which only matches battlefield to graveyard,
/// this matches any zone to graveyard (e.g., library to graveyard, hand to graveyard).
/// Used by effects like Darksteel Colossus: "If this would be put into a graveyard
/// from anywhere, reveal it and shuffle it into its owner's library instead."
#[derive(Debug, Clone)]
pub struct ThisWouldGoToGraveyardMatcher;

impl ReplacementMatcher for ThisWouldGoToGraveyardMatcher {
    fn may_match_event_kind(&self, kind: crate::events::EventKind) -> bool {
        // A discard is asked about again as the zone change it becomes.
        matches!(kind, crate::events::EventKind::Discard | crate::events::EventKind::ZoneChange)
    }

    fn ignores_event_amount(&self) -> bool {
        true
    }


    fn matches_prepared_event(&self, event: &dyn GameEventType, ctx: &crate::events::context::PreparedEventContext) -> bool {
        let object_id = if event.event_kind() == EventKind::ZoneChange {
            let Some(zone_change) = downcast_event::<ZoneChangeEvent>(event) else {
                return false;
            };
            if zone_change.to != Zone::Graveyard {
                return false;
            }
            let Some(&obj) = zone_change.objects.first() else {
                return false;
            };
            obj
        } else {
            return false;
        };

        ctx.source == Some(object_id)
    }

    fn priority(&self) -> ReplacementPriority {
        ReplacementPriority::Other
    }

    fn display(&self) -> String {
        "When this permanent would be put into a graveyard from anywhere".to_string()
    }
}

/// Matches when a card would be put into a player's hand.
#[derive(Debug, Clone)]
pub struct WouldGoToHandMatcher {
    pub player_filter: crate::target::PlayerFilter,
}

impl WouldGoToHandMatcher {
    pub fn new(player_filter: crate::target::PlayerFilter) -> Self {
        Self { player_filter }
    }

    /// Matches cards going to your hand.
    pub fn you() -> Self {
        Self::new(crate::target::PlayerFilter::You)
    }

    /// Matches cards going to any player's hand.
    pub fn any_player() -> Self {
        Self::new(crate::target::PlayerFilter::Any)
    }
}

impl ReplacementMatcher for WouldGoToHandMatcher {
    fn may_match_event_kind(&self, kind: crate::events::EventKind) -> bool {
        matches!(kind, crate::events::EventKind::ZoneChange)
    }


    fn matches_prepared_event(&self, event: &dyn GameEventType, ctx: &crate::events::context::PreparedEventContext) -> bool {
        if event.event_kind() != EventKind::ZoneChange {
            return false;
        }

        let Some(zone_change) = downcast_event::<ZoneChangeEvent>(event) else {
            return false;
        };

        if zone_change.to != Zone::Hand {
            return false;
        }

        // Get the owner of the object to check player filter
        if let Some(obj) = zone_change
            .objects
            .first()
            .and_then(|&id| ctx.game.object(id))
        {
            self.player_filter
                .matches_player(obj.owner, &ctx.filter_ctx)
        } else {
            false
        }
    }

    fn display(&self) -> String {
        match &self.player_filter {
            crate::target::PlayerFilter::You => {
                "When a card would be put into your hand".to_string()
            }
            crate::target::PlayerFilter::Opponent => {
                "When a card would be put into an opponent's hand".to_string()
            }
            _ => "When a card would be put into a player's hand".to_string(),
        }
    }
}

/// Matches when an object would leave the battlefield.
#[derive(Debug, Clone)]
pub struct WouldLeaveBattlefieldMatcher {
    pub filter: ObjectFilter,
}

impl WouldLeaveBattlefieldMatcher {
    pub fn new(filter: ObjectFilter) -> Self {
        Self { filter }
    }
}

impl ReplacementMatcher for WouldLeaveBattlefieldMatcher {
    fn may_match_event_kind(&self, kind: crate::events::EventKind) -> bool {
        matches!(kind, crate::events::EventKind::ZoneChange)
    }


    fn matches_prepared_event(&self, event: &dyn GameEventType, ctx: &crate::events::context::PreparedEventContext) -> bool {
        if event.event_kind() != EventKind::ZoneChange {
            return false;
        }

        let Some(zone_change) = downcast_event::<ZoneChangeEvent>(event) else {
            return false;
        };
        if zone_change.from != Zone::Battlefield {
            return false;
        }
        if let Some(obj) = zone_change
            .objects
            .first()
            .and_then(|&id| ctx.game.object(id))
        {
            self.filter.matches(obj, &ctx.filter_ctx, ctx.game)
        } else {
            false
        }
    }

    fn display(&self) -> String {
        "When a permanent would leave the battlefield".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::{CardBuilder, PowerToughness};
    use crate::game_state::GameState;
    use crate::ids::CardId;
    use crate::ids::{ObjectId, PlayerId};
    use crate::provenance::ProvNodeId;
    use crate::snapshot::ObjectSnapshot;
    use crate::triggers::TriggerEvent;
    use crate::types::CardType;

    fn setup_game() -> GameState {
        crate::tests::test_helpers::setup_two_player_game()
    }

    fn effect_zone_change(
        object: ObjectId,
        from: Zone,
        to: Zone,
        snapshot: Option<crate::snapshot::ObjectSnapshot>,
    ) -> ZoneChangeEvent {
        ZoneChangeEvent::with_cause(
            object,
            from,
            to,
            crate::events::cause::EventCause::effect(),
            snapshot,
        )
    }

    fn create_creature_in_zone(game: &mut GameState, owner: PlayerId, zone: Zone) -> ObjectId {
        let card = CardBuilder::new(CardId::new(), "Matcher Test Creature")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();
        game.create_object_from_card(&card, owner, zone)
    }

    #[test]
    fn test_would_enter_battlefield_matcher() {
        let game = setup_game();
        let alice = PlayerId::from_index(0);

        let ctx = EventContext::for_controller(alice, &game);
        let matcher = WouldEnterBattlefieldMatcher::any();

        // Zone change to battlefield should match
        let event = effect_zone_change(ObjectId::from_raw(1), Zone::Hand, Zone::Battlefield, None);
        // Note: This won't actually match because the object doesn't exist in the game
        // In real usage, the object would be looked up from game state
        assert!(!matcher.matches_event(&event, &ctx).expect("finite matcher fixture evaluates successfully"));

        // Zone change to graveyard should not match
        let event = effect_zone_change(ObjectId::from_raw(1), Zone::Hand, Zone::Graveyard, None);
        assert!(!matcher.matches_event(&event, &ctx).expect("finite matcher fixture evaluates successfully"));
    }

    #[test]
    fn test_would_enter_battlefield_matcher_uses_prospective_battlefield_zone_for_filter() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);

        let creature_id = create_creature_in_zone(&mut game, alice, Zone::Hand);
        let source_id = ObjectId::from_raw(9999);

        let filter = ObjectFilter::creature()
            .you_control()
            .in_zone(Zone::Battlefield);
        let matcher = WouldEnterBattlefieldMatcher::new(filter);
        let ctx = EventContext::for_replacement_effect(alice, source_id, &game);

        let zone_change = effect_zone_change(creature_id, Zone::Hand, Zone::Battlefield, None);
        assert!(
            matcher.matches_event(&zone_change, &ctx).expect("finite matcher fixture evaluates successfully"),
            "zone-change ETB matcher should evaluate the object as entering battlefield"
        );

        let etb = EnterBattlefieldEvent::new(creature_id, Zone::Hand);
        assert!(
            matcher.matches_event(&etb, &ctx).expect("finite matcher fixture evaluates successfully"),
            "ETB matcher should evaluate the object as entering battlefield"
        );
    }

    #[test]
    fn test_this_would_enter_battlefield_priority_is_other() {
        let matcher = ThisWouldEnterBattlefieldMatcher;
        assert_eq!(matcher.priority(), ReplacementPriority::Other);
    }

    #[test]
    fn test_this_would_die_priority_is_other() {
        let matcher = ThisWouldDieMatcher;
        assert_eq!(matcher.priority(), ReplacementPriority::Other);
    }

    #[test]
    fn test_matcher_display() {
        let matcher = WouldEnterBattlefieldMatcher::any();
        assert_eq!(
            matcher.display(),
            "When a permanent would enter"
        );

        let matcher = WouldDieMatcher::creature();
        assert_eq!(matcher.display(), "When a creature would die");
    }

    #[test]
    fn filtered_damage_history_replacement_uses_source_controller_at_damage_time() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let ability_source = create_creature_in_zone(&mut game, alice, Zone::Battlefield);
        let alice_damager = create_creature_in_zone(&mut game, alice, Zone::Battlefield);
        let bob_damager = create_creature_in_zone(&mut game, bob, Zone::Battlefield);
        let alice_victim = create_creature_in_zone(&mut game, bob, Zone::Battlefield);
        let bob_victim = create_creature_in_zone(&mut game, bob, Zone::Battlefield);

        for (damager, victim) in [(alice_damager, alice_victim), (bob_damager, bob_victim)] {
            let target_snapshot = ObjectSnapshot::from_object(
                game.object(victim).expect("damage victim should exist"),
                &game,
            );
            let damage = TriggerEvent::new(
                DamageEvent::with_cause(
                    damager,
                    DamageTarget::Object(victim),
                    1,
                    false,
                    crate::events::cause::EventCause::effect(),
                )
                .with_target_snapshot(target_snapshot),
                ProvNodeId::default(),
            );
            game.record_turn_history_event(&damage);
        }

        let matcher = WouldDieDamagedByFilteredSourceThisTurnMatcher::new(
            ObjectFilter::creature(),
            ObjectFilter::default().you_control(),
        );
        let ctx = EventContext::for_replacement_effect(alice, ability_source, &game);
        let would_die = |victim| {
            let snapshot = ObjectSnapshot::from_object(
                game.object(victim).expect("dying victim should exist"),
                &game,
            );
            effect_zone_change(victim, Zone::Battlefield, Zone::Graveyard, Some(snapshot))
        };

        assert!(matcher.matches_event(&would_die(alice_victim), &ctx).expect("finite matcher fixture evaluates successfully"));
        assert!(!matcher.matches_event(&would_die(bob_victim), &ctx).expect("finite matcher fixture evaluates successfully"));
    }

    #[test]
    fn test_this_would_go_to_graveyard_priority_is_other() {
        let matcher = ThisWouldGoToGraveyardMatcher;
        assert_eq!(matcher.priority(), ReplacementPriority::Other);
    }

    #[test]
    fn test_this_would_go_to_graveyard_matches_zone_change() {
        let game = setup_game();
        let alice = PlayerId::from_index(0);
        let source_id = ObjectId::from_raw(1);

        // Create context with source set so the matcher can compare object identity.
        let ctx = EventContext::for_replacement_effect(alice, source_id, &game);
        let matcher = ThisWouldGoToGraveyardMatcher;

        // Zone change to graveyard for the source should match
        let event = effect_zone_change(source_id, Zone::Library, Zone::Graveyard, None);
        assert!(matcher.matches_event(&event, &ctx).expect("finite matcher fixture evaluates successfully"));

        // Zone change to graveyard for different object should not match
        let other_id = ObjectId::from_raw(2);
        let event = effect_zone_change(other_id, Zone::Library, Zone::Graveyard, None);
        assert!(!matcher.matches_event(&event, &ctx).expect("finite matcher fixture evaluates successfully"));

        // Zone change to exile should not match
        let event = effect_zone_change(source_id, Zone::Library, Zone::Exile, None);
        assert!(!matcher.matches_event(&event, &ctx).expect("finite matcher fixture evaluates successfully"));
    }

    #[test]
    fn test_this_would_go_to_graveyard_display() {
        let matcher = ThisWouldGoToGraveyardMatcher;
        assert_eq!(
            matcher.display(),
            "When this permanent would be put into a graveyard from anywhere"
        );
    }

    #[test]
    fn test_would_go_to_hand_matcher() {
        let game = setup_game();
        let alice = PlayerId::from_index(0);

        let ctx = EventContext::for_controller(alice, &game);
        let matcher = WouldGoToHandMatcher::you();

        // Zone change to hand should try to match (won't match because object doesn't exist)
        let event = effect_zone_change(ObjectId::from_raw(1), Zone::Library, Zone::Hand, None);
        // This won't match because the object doesn't exist in game
        assert!(!matcher.matches_event(&event, &ctx).expect("finite matcher fixture evaluates successfully"));

        // Zone change to battlefield should not match
        let event = effect_zone_change(
            ObjectId::from_raw(1),
            Zone::Library,
            Zone::Battlefield,
            None,
        );
        assert!(!matcher.matches_event(&event, &ctx).expect("finite matcher fixture evaluates successfully"));
    }

    #[test]
    fn test_would_go_to_hand_display() {
        let matcher = WouldGoToHandMatcher::you();
        assert_eq!(matcher.display(), "When a card would be put into your hand");

        let matcher = WouldGoToHandMatcher::any_player();
        assert_eq!(
            matcher.display(),
            "When a card would be put into a player's hand"
        );
    }
}
