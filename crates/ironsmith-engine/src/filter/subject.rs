//! Data access policies for a live object and its retained last-known information.
//! Predicate interpretation lives in `matching::matches_subject`.
use super::*;
use crate::derived_view::DerivedGameView;
use crate::game_state::StackEntry;
use crate::mana::ManaCost;

#[derive(Clone, Copy)]
pub(crate) enum ObjectSubject<'a> {
    Live(&'a Object),
    Snapshot(&'a ObjectSnapshot),
}

impl<'a> ObjectSubject<'a> {
    pub(crate) fn is_live(self) -> bool {
        matches!(self, Self::Live(_))
    }
    pub(crate) fn is_snapshot(self) -> bool {
        matches!(self, Self::Snapshot(_))
    }
    pub(crate) fn object_id(self) -> ObjectId {
        match self {
            Self::Live(object) => object.id,
            Self::Snapshot(snapshot) => snapshot.object_id,
        }
    }
    pub(crate) fn stable_id(self) -> StableId {
        match self {
            Self::Live(object) => object.stable_id,
            Self::Snapshot(snapshot) => snapshot.stable_id,
        }
    }
    pub(crate) fn zone(self) -> Zone {
        match self {
            Self::Live(object) => object.zone,
            Self::Snapshot(snapshot) => snapshot.zone,
        }
    }
    pub(crate) fn owner(self) -> PlayerId {
        match self {
            Self::Live(object) => object.owner,
            Self::Snapshot(snapshot) => snapshot.owner,
        }
    }
    /// "a card" as opposed to a token or a copy (CR 108.2, 707.10).
    pub(crate) fn is_physical_card(self) -> bool {
        match self {
            Self::Live(object) => object.kind == ObjectKind::Card,
            Self::Snapshot(snapshot) => snapshot.kind == ObjectKind::Card,
        }
    }
    pub(crate) fn is_token(self) -> bool {
        match self {
            Self::Live(object) => object.kind == ObjectKind::Token,
            Self::Snapshot(snapshot) => snapshot.is_token,
        }
    }
    pub(crate) fn mana_cost(self, game: &GameState) -> Option<std::borrow::Cow<'a, ManaCost>> {
        if self.zone() == Zone::Exile && self.face_down(game) { return None; }
        match self {
            // Layer 1 supplies the cost of a copied permanent, including the
            // unlocked halves if its copiable values describe a Room.
            Self::Live(object) if object.zone == Zone::Battlefield => {
                object_current_mana_cost(game, object.id).map(std::borrow::Cow::Owned)
            }
            // CR 709.4b: both split halves' costs outside the stack.
            Self::Live(object) => match object.split_combined_mana_cost() {
                Some(combined) => Some(std::borrow::Cow::Owned(combined)),
                None => object.mana_cost.as_deref().map(std::borrow::Cow::Borrowed),
            },
            Self::Snapshot(snapshot) => snapshot.mana_cost.as_ref().map(std::borrow::Cow::Borrowed),
        }
    }
    pub(crate) fn counters(self) -> &'a std::collections::BTreeMap<CounterType, u32> {
        match self {
            Self::Live(object) => &object.counters,
            Self::Snapshot(snapshot) => &snapshot.counters,
        }
    }
    pub(crate) fn attachments(self) -> &'a [ObjectId] {
        match self {
            Self::Live(object) => &object.attachments,
            Self::Snapshot(snapshot) => &snapshot.attachments,
        }
    }
    pub(crate) fn mana_value(self, game: &GameState) -> i32 {
        if self.zone() == Zone::Exile && self.face_down(game) { return 0; }
        match self {
            // CR 202.3, 707.2. Temporary copies have the copied permanent's
            // mana cost. Keep projected card faces and snapshots in their own view.
            Self::Live(object) if object.zone == Zone::Battlefield => {
                object_current_mana_value_for_relation(object, game)
            }
            Self::Live(object) => object_mana_value_for_filter(object),
            Self::Snapshot(snapshot) => snapshot_mana_value_for_filter(snapshot),
        }
    }
    pub(crate) fn has_recorded_cast_order(self) -> bool {
        match self {
            Self::Live(_) => false,
            Self::Snapshot(snapshot) => snapshot.cast_order_this_turn.is_some(),
        }
    }
    pub(crate) fn mana_sources_spent_to_cast(self) -> Option<&'a [ObjectSnapshot]> {
        match self {
            Self::Live(object) => object
                .cast_tagged_objects
                .get(ironsmith_core::MANA_SOURCES_SPENT_TO_CAST_TAG)
                .map(Vec::as_slice),
            Self::Snapshot(snapshot) => Some(&snapshot.mana_sources_spent_to_cast),
        }
    }
    pub(crate) fn controller(self, game: &GameState) -> Option<PlayerId> {
        match self {
            Self::Live(object) => game.current_controller(object.id),
            Self::Snapshot(snapshot) => Some(snapshot.controller),
        }
    }
    pub(crate) fn face_down(self, game: &GameState) -> bool {
        match self {
            Self::Live(object) => game.is_face_down(object.id),
            Self::Snapshot(snapshot) => snapshot.face_down,
        }
    }
    pub(crate) fn tapped(self, game: &GameState) -> bool {
        match self {
            Self::Live(object) => game.is_tapped(object.id),
            Self::Snapshot(snapshot) => {
                game.note_tapped_state_read();
                snapshot.tapped
            }
        }
    }
    pub(crate) fn ring_bearer(self, game: &GameState) -> bool {
        let current = || {
            game.players
                .iter()
                .any(|player| game.current_ring_bearer(player.id) == Some(self.object_id()))
        };
        match self {
            Self::Live(_) => current(),
            Self::Snapshot(snapshot) => snapshot.ring_bearer.unwrap_or_else(|| {
                game.record_token_resource_failure(&crate::effects::ExecutionError::IncompleteEvidence(
                    "historical Ring-bearer predicate lacks its captured designation".into(),
                ));
                false
            }),
        }
    }
    pub(crate) fn suspected(self, game: &GameState) -> bool {
        match self {
            Self::Live(object) => game.is_suspected(object.id),
            Self::Snapshot(snapshot) => snapshot.suspected.unwrap_or_else(|| {
                game.record_token_resource_failure(&crate::effects::ExecutionError::IncompleteEvidence(
                    "historical suspected predicate lacks its captured designation".into(),
                ));
                false
            }),
        }
    }
    pub(crate) fn goaded(self, game: &GameState) -> bool {
        match self {
            Self::Live(object) => game.is_goaded(object.id),
            Self::Snapshot(snapshot) => snapshot.goaded.unwrap_or_else(|| {
                game.record_token_resource_failure(&crate::effects::ExecutionError::IncompleteEvidence(
                    "historical goaded predicate lacks its captured designation".into(),
                ));
                false
            }),
        }
    }
    pub(crate) fn attacking(self, game: &GameState) -> bool {
        match self {
            Self::Live(object) => game.current_attack_target_across_lanes(object.id).is_some(),
            Self::Snapshot(snapshot) => snapshot.attacking,
        }
    }
    pub(crate) fn blocking(self, game: &GameState) -> bool {
        match self {
            Self::Live(object) => game
                .combat_lanes()
                .any(|combat| crate::combat_state::is_blocking(combat, object.id)),
            Self::Snapshot(snapshot) => snapshot.blocking,
        }
    }
    pub(crate) fn blocked_status(self, game: &GameState) -> Option<bool> {
        match self {
            Self::Live(object) => game
                .combat_lanes()
                .find_map(|combat| crate::combat_state::blocked_status(combat, object.id)),
            Self::Snapshot(snapshot) => snapshot.blocked_status,
        }
    }
    /// "attacking alone" (CR 506.5), from last-known information for a
    /// creature that has left combat.
    pub(crate) fn attacking_alone(self, game: &GameState) -> bool {
        match self {
            Self::Live(object) => crate::combat_state::is_attacking_alone(game, object.id),
            Self::Snapshot(snapshot) => snapshot.attacking_alone,
        }
    }
    /// "blocking alone" (CR 506.5), from last-known information for a
    /// creature that has left combat.
    pub(crate) fn blocking_alone(self, game: &GameState) -> bool {
        match self {
            Self::Live(object) => crate::combat_state::is_blocking_alone(game, object.id),
            Self::Snapshot(snapshot) => snapshot.blocking_alone,
        }
    }
    pub(crate) fn can_attack(self, game: &GameState) -> bool {
        match self {
            Self::Live(object) => crate::rules::combat::can_attack(object, game),
            Self::Snapshot(snapshot) => game
                .object(snapshot.object_id)
                .is_some_and(|object| crate::rules::combat::can_attack(object, game)),
        }
    }
    pub(super) fn card_types<'b>(
        self,
        chars: Option<&'b CalculatedCharacteristics>,
    ) -> &'b [CardType]
    where
        'a: 'b,
    {
        match self {
            Self::Live(object) => filter_card_types(object, chars),
            Self::Snapshot(snapshot) => &snapshot.card_types,
        }
    }
    pub(super) fn subtypes<'b>(self, chars: Option<&'b CalculatedCharacteristics>) -> &'b [Subtype]
    where
        'a: 'b,
    {
        match self {
            Self::Live(object) => filter_subtypes(object, chars),
            Self::Snapshot(snapshot) => &snapshot.subtypes,
        }
    }
    pub(super) fn supertypes<'b>(
        self,
        chars: Option<&'b CalculatedCharacteristics>,
    ) -> &'b [Supertype]
    where
        'a: 'b,
    {
        match self {
            Self::Live(object) => filter_supertypes(object, chars),
            Self::Snapshot(snapshot) => &snapshot.supertypes,
        }
    }
    pub(super) fn colors(self, chars: Option<&CalculatedCharacteristics>) -> ColorSet {
        match self {
            Self::Live(object) => filter_colors(object, chars),
            Self::Snapshot(snapshot) => snapshot.colors,
        }
    }
    pub(super) fn matches_subtype(
        self,
        chars: Option<&CalculatedCharacteristics>,
        subtype: Subtype,
        game: &GameState,
    ) -> bool {
        match self {
            Self::Live(object) => filter_subject_matches_subtype(
                object,
                chars.map(|chars| LayeredSubject { object, chars }).as_ref(),
                subtype,
                game,
            ),
            Self::Snapshot(snapshot) => snapshot_matches_subtype(snapshot, subtype, game),
        }
    }
    pub(super) fn cast_player(self, game: &GameState, entry: Option<&StackEntry>) -> Option<PlayerId> {
        if entry.is_some_and(|entry| entry.is_ability) { return None; }
        match self {
            Self::Live(object) => game.stack_cast(object).map(|(caster, _)| caster),
            Self::Snapshot(snapshot) => snapshot.stack_cast.map(|(caster, _)| caster)
                .or_else(|| game.turn_store.turn_history.spell_caster_this_turn(snapshot.object_id))
                .or_else(|| game.object(snapshot.object_id).and_then(|object| game.stack_cast(object).map(|(caster, _)| caster)))
                // Older card snapshots predate the separate caster field.
                .or_else(|| snapshot.cast_order_this_turn.map(|_| snapshot.controller)),
        }
    }
    pub(super) fn source_power(
        self,
        source: &Object,
        game: &GameState,
        allow_calculated: bool,
    ) -> Option<i32> {
        match self {
            Self::Live(_) => resolve_object_power_for_filter(
                source,
                game,
                PtReference::Effective,
                allow_calculated,
            ),
            Self::Snapshot(_) => game.calculated_power(source.id).or_else(|| source.power()),
        }
    }
    pub(crate) fn matches(
        self,
        filter: &ObjectFilter,
        ctx: &FilterContext,
        game: &GameState,
    ) -> bool {
        match self {
            Self::Live(object) => filter.matches(object, ctx, game),
            Self::Snapshot(snapshot) => filter.matches_snapshot(snapshot, ctx, game),
        }
    }
    pub(super) fn matches_nested(
        self,
        filter: &ObjectFilter,
        ctx: &FilterContext,
        game: &GameState,
        allow_calculated: bool,
        view: Option<&DerivedGameView<'_>>,
    ) -> bool {
        match self {
            Self::Live(object) => {
                filter.matches_internal(object, ctx, game, allow_calculated, view)
            }
            Self::Snapshot(snapshot) => filter.matches_snapshot(snapshot, ctx, game),
        }
    }
    pub(super) fn power(
        self,
        chars: Option<&CalculatedCharacteristics>,
        game: &GameState,
        reference: PtReference,
        allow_calculated: bool,
    ) -> Option<i32> {
        match self {
            Self::Live(object) => resolve_layered_object_power_for_filter(
                object,
                chars,
                game,
                reference,
                allow_calculated,
            ),
            Self::Snapshot(snapshot) => resolve_snapshot_power_for_filter(snapshot, reference),
        }
    }
    pub(super) fn toughness(
        self,
        chars: Option<&CalculatedCharacteristics>,
        game: &GameState,
        reference: PtReference,
        allow_calculated: bool,
    ) -> Option<i32> {
        match self {
            Self::Live(object) => resolve_layered_object_toughness_for_filter(
                object,
                chars,
                game,
                reference,
                allow_calculated,
            ),
            Self::Snapshot(snapshot) => resolve_snapshot_toughness_for_filter(snapshot, reference),
        }
    }
    pub(super) fn calculated_chars(
        self,
        filter: &ObjectFilter,
        game: &GameState,
        allow_calculated_pt: bool,
        view: Option<&DerivedGameView<'_>>,
    ) -> Option<std::sync::Arc<CalculatedCharacteristics>> {
        let Self::Live(object) = self else {
            return None;
        };
        if let Some(chars) = game.characteristicless_face_down_characteristics(object.id) {
            return Some(std::sync::Arc::new(chars));
        }
        let needs_pt = filter.uses_power_or_toughness_characteristics();
        let needs_non_pt = filter.uses_non_pt_battlefield_characteristics();
        let should_consider_adjusted_object = allow_calculated_pt && (needs_pt || needs_non_pt);
        let should_calculate_chars = should_consider_adjusted_object
            && match view {
                Some(view) if object.zone == Zone::Battlefield => {
                    needs_pt || view.requires_battlefield_characteristic_calculation(object.id)
                }
                Some(_) => true,
                None => true,
            };
        let calculated_chars: Option<std::sync::Arc<CalculatedCharacteristics>> =
            if should_calculate_chars {
                if object.zone == Zone::Battlefield {
                    view.and_then(|view| {
                        if needs_pt
                            || view.requires_battlefield_characteristic_calculation(object.id)
                        {
                            view.calculated_characteristics_arc(object.id)
                        } else {
                            None
                        }
                    })
                    .or_else(|| game.calculated_characteristics_arc(object.id))
                } else {
                    view.and_then(|view| view.current_characteristics_arc(object.id))
                        .or_else(|| {
                            game.current_characteristics(object.id)
                                .map(std::sync::Arc::new)
                        })
                }
            } else {
                None
            };
        calculated_chars
    }
    fn cast_origin(
        self,
        game: &GameState,
        entry: Option<&StackEntry>,
        ctx: &FilterContext,
    ) -> Option<Zone> {
        match self {
            Self::Live(object) => {
                entry
                    .and_then(|entry| stack_spell_cast_origin_zone(game, object, entry))
                    .or_else(|| {
                        // A casting preview uses a stack-shaped copy while the
                        // actual card remains in its hand/graveyard/exile/etc.
                        if ctx.prospective_cast != Some(object.id) {
                            return None;
                        }
                        game.cast_origin_snapshot(object.id)
                            .map(|snapshot| snapshot.zone)
                            .or_else(|| game.object(object.id).map(|original| original.zone))
                            .filter(|zone| *zone != Zone::Stack)
                    })
            }
            Self::Snapshot(snapshot) => {
                snapshot.stack_cast.map(|(_, zone)| zone)
                    .or_else(|| game.cast_origin_snapshot(snapshot.object_id).map(|origin| origin.zone))
                    .or_else(|| game.turn_store.turn_history.spell_cast_event_this_turn(snapshot.object_id).map(|event| event.from_zone))
                    .or_else(|| {
                        let object = game.object(snapshot.object_id)?;
                        let entry = game
                            .stack
                            .iter()
                            .find(|entry| entry.object_id == snapshot.object_id)?;
                        stack_spell_cast_origin_zone(game, object, entry)
                    })
            }
        }
    }

    // Outer None is an unavailable/mismatched zone; inner None means the
    // predicate has no live stack entry. A historical read normally has none;
    // an explicit exact stack-entry context may instead describe an ability
    // whose physical source has departed while the ability remains on stack.
    pub(super) fn stack_context<'g>(
        self,
        filter: &ObjectFilter,
        ctx: &FilterContext,
        game: &'g GameState,
    ) -> Option<Option<&'g StackEntry>> {
        let wants_stack = filter.zone == Some(Zone::Stack)
            || filter.stack_kind.is_some()
            || filter.excluded_cast_origin_zone.is_some()
            || filter.target_count.is_some()
            || filter.targets_only_player.is_some()
            || filter.targets_only_object.is_some()
            || filter.targets_player.is_some()
            || filter.targets_object.is_some()
            || (filter.zone.is_some_and(|zone| zone != Zone::Stack) && self.zone() == Zone::Stack);
        let explicit_retained_entry = self.is_snapshot() && ctx.stack_entry.is_some();
        let has_stack_subject = self.is_live() || explicit_retained_entry;
        // A predicate on a departed spell still needs the targets of
        // that exact stack incarnation (CR 608.2h). Never apply a spell's
        // cast record to an ability sharing the source's object id.
        let entry = if self.is_snapshot()
            && !explicit_retained_entry
            && self.zone() == Zone::Stack
            && filter.stack_kind == Some(StackObjectKind::Spell)
            && matches!(self, Self::Snapshot(snapshot) if snapshot.stack_kind.is_none_or(|kind| kind == StackObjectKind::Spell))
            && game.object(self.object_id()).is_none()
        {
            game.turn_store.cast_spell_lki.get(&self.object_id()).map(|lki| &lki.1)
        } else if has_stack_subject && wants_stack {
            // Abilities share their source's object ID (a storm trigger has
            // its spell's ID), so a kind-restricted filter looks at the entry
            // of that kind, the most recent first (CR 701.6a, 113.1a).
            let object_id = self.object_id();
            if let Some(target_id) = ctx.stack_entry {
                // Evaluating one specific stack object: only its entry counts.
                let entry = game
                    .stack
                    .iter()
                    .find(|entry| entry.target_id() == target_id
                        && (entry.object_id == object_id || (explicit_retained_entry && entry.is_ability
                            && entry.source_snapshot.as_ref().is_some_and(|source| source.object_id == object_id))));
                if entry.is_none() {
                    return None;
                }
                entry
            } else {
                filter
                    .stack_kind
                    .and_then(|kind| {
                        game.stack.iter().rev().find(|entry| {
                            entry.object_id == object_id
                                && ObjectFilter::stack_entry_matches_kind(entry, kind)
                        })
                    })
                    .or_else(|| game.stack.iter().find(|entry| entry.object_id == object_id))
                    // CR 608.2: a resolving spell's entry was popped for
                    // resolution while the spell stays on the stack; its
                    // cast record keeps the entry (targets, kind).
                    .or_else(|| {
                        (self.is_live() && self.zone() == Zone::Stack)
                            .then(|| game.turn_store.cast_spell_lki.get(&object_id))
                            .flatten()
                            .map(|lki| &lki.1)
                    })
            }
        } else {
            None
        };
        if has_stack_subject && wants_stack {
            // CR 601.2a: a card moved to the stack while being cast is
            // already a spell, before its entry is pushed at 601.2i. Layer
            // filters ("creature spells you control", Maskwood Nexus) have
            // no caster in context, so a live stack object needs none.
            let mid_cast_spell = self.is_live() && self.zone() == Zone::Stack;
            let prospective_spell = (self.zone() == Zone::Stack
                || ctx.prospective_cast == Some(self.object_id()))
                // A nested spell qualification may carry just the stack
                // zone. Its enclosing payment filter already asserted Spell.
                && (filter.stack_kind == Some(StackObjectKind::Spell)
                    || (mid_cast_spell && filter.stack_kind.is_none()
                        && filter.zone == Some(Zone::Stack) && ctx.caster.is_some()))
                && (ctx.caster.is_some() || mid_cast_spell)
                && filter.target_count.is_none()
                && filter.targets_only_player.is_none()
                && filter.targets_only_object.is_none()
                && filter.targets_player.is_none()
                && filter.targets_object.is_none();
            if (filter.zone == Some(Zone::Stack) || filter.stack_kind.is_some())
                && entry.is_none()
                && !prospective_spell
            {
                return None;
            }
        }
        if let Some(zone) = filter.zone
            && zone != self.zone()
        {
            // A live stack filter is established by its entry above. Historical
            // snapshots require their retained zone. Non-stack filters on a
            // spell mean its cast origin, with the original live-history fallback.
            let live_stack_entry = (self.is_live() || (explicit_retained_entry && entry.is_some())) && zone == Zone::Stack;
            let cast_from_zone = self.zone() == Zone::Stack
                && zone != Zone::Stack
                && (filter.stack_kind == Some(StackObjectKind::Spell)
                    || ctx.prospective_cast == Some(self.object_id())
                    || (self.is_live()
                        && game
                            .turn_store
                            .turn_history
                            .spell_cast_order(self.object_id())
                            .is_some()))
                && self.cast_origin(game, entry, ctx) == Some(zone);
            if !live_stack_entry && !cast_from_zone {
                return None;
            }
        }
        if filter.cast_origin_zone_owner.is_some() || filter.excluded_cast_origin_zone.is_some() {
            let (cast, proposed_zone_owner) = match self {
                Self::Live(object) => (object.optional_costs_paid.cast_origin, object.cast_copy_zone_owner),
                Self::Snapshot(snapshot) => (snapshot.optional_costs_paid.cast_origin, None),
            };
            let holder = cast.map(|cast| cast.zone_owner).or(proposed_zone_owner).unwrap_or(self.owner());
            let caster = cast.map(|cast| cast.caster).or(ctx.caster);
            if let Some(scope) = &filter.cast_origin_zone_owner
                && !scope.matches_player(holder, &ctx.clone().with_iterated_player(caster))
            {
                return None;
            }
            if let Some(excluded) = filter.excluded_cast_origin_zone {
                let entering_permanent = self.zone() == Zone::Battlefield && filter.zone == Some(Zone::Battlefield);
                if self.zone() != Zone::Stack && !entering_permanent && ctx.prospective_cast != Some(self.object_id()) {
                    return None;
                }
                let zone = cast.map(|cast| cast.zone).or_else(|| self.cast_origin(game, entry, ctx));
                if zone == Some(excluded) && filter.excluded_cast_zone_owner.is_none_or(|scope|
                    scope.matches(holder, ctx.you, caster, self.owner()))
                {
                    return None;
                }
            }
        }
        if let Some(kind) = filter.stack_kind {
            if let Some(entry) = entry {
                if !ObjectFilter::stack_entry_matches_kind(entry, kind) {
                    return None;
                }
            } else if let Self::Snapshot(snapshot) = self
                && let Some(recorded) = snapshot.stack_kind
            {
                let matches = recorded == kind
                    || kind == StackObjectKind::SpellOrAbility
                    || (kind == StackObjectKind::Ability
                        && matches!(
                            recorded,
                            StackObjectKind::ActivatedAbility | StackObjectKind::TriggeredAbility
                        ));
                if !matches {
                    return None;
                }
            } else if !((self.zone() == Zone::Stack
                || ctx.prospective_cast == Some(self.object_id()))
                && kind == StackObjectKind::Spell
                && (ctx.caster.is_some() || (self.is_live() && self.zone() == Zone::Stack)))
            {
                return None;
            }
        }
        Some(entry)
    }
}
