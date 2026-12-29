use super::*;

#[derive(Debug, Clone, PartialEq, Eq)]
struct PayableManaUnit {
    symbol: crate::mana::ManaSymbol,
    source: Option<ObjectId>,
    provenance_index: Option<usize>,
    restricted_index: Option<usize>,
    from_snow_source: bool,
}

/// The maximum matching of available mana to expanded pips. A manual source
/// preview only asks whether one more pip can be covered. Append a temporary
/// production, try augmenting paths, then undo even a successful reassignment.
pub(crate) struct ManaCoverage<'a> {
    game: &'a GameState,
    request: &'a crate::mana_payment::ManaPaymentRequest,
    pips: Vec<Vec<crate::mana::ManaSymbol>>,
    edges: Vec<Vec<usize>>,
    owners: Vec<Option<usize>>,
    seen: Vec<bool>,
}

impl ManaCoverage<'_> {
    pub(crate) fn count(&self) -> usize {
        self.owners.iter().flatten().count()
    }

    fn append(&mut self, unit: &PayableManaUnit) -> bool {
        let index = self.edges.len();
        self.edges.push(
            self.pips
                .iter()
                .enumerate()
                .filter_map(|(i, pip)| {
                    pip.iter()
                        .any(|&symbol| {
                            self.game.mana_unit_can_pay(
                                self.request.payer,
                                Some(self.request.source),
                                &self.request.spend_policy,
                                unit,
                                symbol,
                            )
                        })
                        .then_some(i)
                })
                .collect(),
        );
        self.seen.fill(false);
        Self::assign(index, &self.edges, &mut self.owners, &mut self.seen)
    }

    fn assign(
        unit: usize,
        edges: &[Vec<usize>],
        owners: &mut [Option<usize>],
        seen: &mut [bool],
    ) -> bool {
        // A free pip ends the path at once; only otherwise search for an
        // augmenting path, so large interchangeable pools stay linear.
        if let Some(&pip) = edges[unit]
            .iter()
            .find(|&&pip| owners[pip].is_none() && !seen[pip])
        {
            seen[pip] = true;
            owners[pip] = Some(unit);
            return true;
        }
        for &pip in &edges[unit] {
            if seen[pip] {
                continue;
            }
            seen[pip] = true;
            if owners[pip].is_none_or(|previous| Self::assign(previous, edges, owners, seen)) {
                owners[pip] = Some(unit);
                return true;
            }
        }
        false
    }

    /// Only called for reviewed tap-only activations with stable derived
    /// state. Without restrictions or spend grants, the old matching stays
    /// valid. A successful augmentation is sufficient, even for a bundle.
    pub(crate) fn improves_with(
        &mut self,
        credits: &[crate::mana_payment::resources::ManaCredit],
    ) -> Option<bool> {
        use crate::mana::ManaSymbol::*;
        let request = self.request;
        let player = self.game.player(request.payer)?;
        if !request.cost.spending_restrictions().is_empty()
            || !self
                .game
                .effect_store
                .mana_spend_effects
                .permissions
                .is_empty()
            || !player.restricted_mana.is_empty()
            || player
                .mana_source_provenance
                .iter()
                .any(|unit| unit.restricted)
            || self
                .game
                .chosen_color_activation_mana_restriction(
                    request.source,
                    &request.cost,
                    request.reason,
                )
                .is_some()
            || !self.game.try_all_continuous_effects_arc().ok()?.is_empty()
        {
            return None;
        }
        // Stale provenance could otherwise acquire a unit from new production.
        let mut pool = player.mana_pool.clone();
        for record in &player.mana_source_provenance {
            if pool.amount_wide(record.symbol) < record.count {
                return None;
            }
            pool.remove_wide(record.symbol, record.count);
        }
        pool = player.mana_pool.clone();
        for credit in credits {
            let event = &credit.event;
            if event.player != request.payer
                || event.mana_multiplier != 1
                || !credit.context.restrictions.is_empty()
                || event.snapshot.is_none()
            {
                return None;
            }
            for &symbol in &event.mana {
                if !matches!(symbol, White | Blue | Black | Red | Green | Colorless)
                    || pool.amount_wide(symbol) == u64::MAX
                {
                    return None;
                }
                pool.add_wide(symbol, 1);
            }
        }
        let checkpoint = self.edges.len();
        let owners = self.owners.clone();
        let improved = credits.iter().any(|credit| {
            let event = &credit.event;
            let snow = event.snapshot.as_ref().is_some_and(|snapshot| {
                snapshot.supertypes.contains(&crate::types::Supertype::Snow)
            });
            event.mana.iter().any(|&symbol| {
                self.append(&PayableManaUnit {
                    symbol,
                    source: Some(event.source),
                    provenance_index: None,
                    restricted_index: None,
                    from_snow_source: snow,
                })
            })
        });
        self.edges.truncate(checkpoint);
        self.owners = owners;
        Some(improved)
    }
}

#[derive(Debug, Clone)]
struct ManaPaymentPlan {
    pip_payments: Vec<ManaPipCommit>,
    life_to_pay: u32,
    x_allocation: Option<ironsmith_core::mana::XManaAllocation>,
}

#[derive(Debug, Clone, Copy)]
enum ManaPipCommit {
    ManaUnit { index: usize, generic: bool },
    Life(u32),
}

#[derive(Debug, Clone)]
struct SpentManaUnitCommit {
    symbol: crate::mana::ManaSymbol,
    restriction: Option<crate::ability::RestrictedManaUnit>,
    mana_source: ObjectId,
    source_snapshot: Option<crate::snapshot::ObjectSnapshot>,
}

impl GameState {
    pub(crate) fn cached_tally_supply(
        &self,
        payer: PlayerId,
    ) -> Option<Option<(Vec<u8>, usize)>> {
        if crate::continuous::characteristic_memo_context(self).is_some() {
            return None;
        }
        let key = self.tally_supply_memo_key();
        let slot = self.runtime_cache.tally_supply_memo.borrow();
        let (mk, entries) = slot.as_ref()?;
        (*mk == key)
            .then(|| entries.iter().find(|(p, _)| *p == payer).map(|(_, v)| v.clone()))
            .flatten()
    }

    pub(crate) fn store_tally_supply(
        &self,
        payer: PlayerId,
        key: (DirtyStateKey, crate::incremental::ChangeCursor, usize, usize, usize, usize, usize, usize),
        supply: Option<(Vec<u8>, usize)>,
    ) {
        if crate::continuous::characteristic_memo_context(self).is_some()
            || self.tally_supply_memo_key() != key
        {
            return;
        }
        let mut slot = self.runtime_cache.tally_supply_memo.borrow_mut();
        match slot.as_mut() {
            Some((mk, entries)) if *mk == key => {
                if entries.iter().all(|(p, _)| *p != payer) {
                    Arc::make_mut(entries).push((payer, supply));
                }
            }
            _ => {
                *slot = Some((key, Arc::new(vec![(payer, supply)])));
            }
        }
    }

    pub(crate) fn tally_supply_memo_key(
        &self,
    ) -> (DirtyStateKey, crate::incremental::ChangeCursor, usize, usize, usize, usize, usize, usize) {
        let effects = &self.effect_store;
        (
            self.dirty_state_key(),
            self.changes.cursor(),
            effects.replacement_effects.effects().len(),
            effects.delayed_triggers.len(),
            effects.pending_trigger_entries.len(),
            effects.pending_reflexive_triggers.len(),
            effects.granted_mana_abilities.len(),
            effects.mana_spend_effects.permissions.len(),
        )
    }

    /// Update continuous effects from static abilities on the battlefield.
    ///
    /// This scans all permanents with static abilities that generate continuous
    /// effects (anthems, abilities that grant abilities, etc.) and updates the
    /// ContinuousEffectManager with these effects.
    ///
    /// Per Rule 611.3a, static ability effects apply dynamically.
    pub fn update_static_ability_effects(
        &mut self,
    ) -> Result<(), crate::static_ability_processor::StaticEffectDiscoveryError> {
        self.try_update_static_ability_effects(self.static_effect_discovery_limits())
    }

    /// Establish a complete static snapshot before a fallible operation.
    /// An error leaves registered/static effects untouched and never marks
    /// incomplete discovery clean. Existing legacy snapshots require validation.
    pub fn try_update_static_ability_effects(
        &mut self,
        limits: crate::static_ability_processor::StaticEffectDiscoveryLimits,
    ) -> Result<(), crate::static_ability_processor::StaticEffectDiscoveryError> {
        crate::static_ability_processor::validate_mana_scalar_domain(self)?;
        let revision = self.effect_store.continuous_effects.revision();
        if self.continuous_state_is_clean()
            && self
                .runtime_cache
                .static_effects_cache
                .borrow()
                .has_checked_snapshot(revision)
        {
            return Ok(());
        }
        self.count_static_ability_regen();
        // The prohibition scan that opens a refresh already ran this checked
        // discovery for this exact state, and derived the board from it.
        let memoized = (limits == self.static_effect_discovery_limits())
            .then(|| self.dirty_memo_checked_statics())
            .flatten();
        let (effects, derived) = match memoized {
            Some((statics, derived)) => (statics.as_ref().clone(), derived),
            None => {
                // A direct refresh can miss the dirty-query memo and still
                // have derived every final characteristic for range checking.
                // Publish only a completed, unchanged outer calculation with
                // exactly the same registration order as the clean snapshot.
                let key = self.dirty_state_key_for_query_snapshot();
                let marker = crate::continuous::provisional_condition_marker();
                let (effects, validated) = crate::static_ability_processor::
                    try_generate_continuous_effects_and_final_characteristics(self, limits)?;
                let derived = validated
                    .filter(|_| {
                        key.is_some()
                            && key == self.dirty_state_key_for_query_snapshot()
                            && !crate::continuous::computed_provisionally(marker)
                            && self.registered_effect_order_matches(
                                &self.effect_store.continuous_effects.effects_sorted(),
                            )
                    })
                    .into_iter()
                    .flatten()
                    .map(|(id, chars)| (id, Some(Arc::new(chars))))
                    .collect();
                (effects, derived)
            }
        };
        self.effect_store
            .continuous_effects
            .set_static_ability_effects(effects);
        self.mark_continuous_state_clean();
        self.seed_characteristics_cache(derived);
        let revision = self.effect_store.continuous_effects.revision();
        self.runtime_cache
            .static_effects_cache
            .borrow_mut()
            .mark_checked_snapshot(revision);
        Ok(())
    }

    /// Update replacement effects from static abilities on the battlefield.
    ///
    /// This scans all permanents with static abilities that generate replacement
    /// effects (enters tapped, enters with counters, etc.) and updates the
    /// True when the manager's published static replacement effects are
    /// guaranteed current for this clean state (matching lineage and stamp).
    pub(crate) fn replacement_publication_is_current(&self) -> bool {
        if self.effect_store.replacement_effects.simultaneous_static_pins().is_some()
            || !self.continuous_state_is_clean()
        {
            return false;
        }
        let stamp = (
            self.changes.cursor(),
            self.effect_store.continuous_effects.revision(),
            self.continuous_context_revision(),
            self.turn.turn_number,
        );
        let indexes = self.source_indexes().borrow();
        let lineage = indexes
            .replacement_publication
            .as_ref()
            .zip(self.effect_store.replacement_effects.static_publication())
            .is_some_and(|(a, b)| Arc::ptr_eq(a, b));
        lineage && indexes.replacement_pub_stamp == Some(stamp)
    }

    /// ReplacementEffectManager with these effects.
    pub fn update_replacement_effects(
        &mut self,
    ) -> Result<(), crate::static_ability_processor::StaticEffectDiscoveryError> {
        // A simultaneous event uses the static abilities from before it began.
        // Earlier departures can remove abilities or uncover new ones on a
        // later permanent. Neither change modifies this event (CR 614.4).
        if self.effect_store.replacement_effects.simultaneous_static_pins().is_some()
            || self.runtime_cache.static_replacements_frozen.borrow().strong_count() > 0
        {
            return Ok(());
        }
        if self.continuous_state_is_clean() {
            let cur_cursor = self.changes.cursor();
            let cont_rev = self.effect_store.continuous_effects.revision();
            let ctx_rev = self.continuous_context_revision();
            let turn = self.turn.turn_number;
            let stamp = (cur_cursor, cont_rev, ctx_rev, turn);
            let (same_pub, delta_candidate) = {
                let indexes = self.source_indexes().borrow();
                let lineage = indexes
                    .replacement_publication
                    .as_ref()
                    .zip(self.effect_store.replacement_effects.static_publication())
                    .is_some_and(|(a, b)| Arc::ptr_eq(a, b));
                if lineage && indexes.replacement_pub_stamp == Some(stamp) {
                    (true, None)
                } else if lineage
                    && indexes.replacement_pub_all_self_contained
                    && let Some((prev_cursor, prev_cont, prev_ctx, prev_turn)) =
                        indexes.replacement_pub_stamp
                    && prev_cont == cont_rev
                    && prev_ctx == ctx_rev
                    && prev_turn == turn
                {
                    let memo_meta = indexes
                        .replacement_delta
                        .as_ref()
                        .map(|m| (m.timestamps, m.fingerprint.clone()));
                    let active = indexes.active_replacement_sources.clone();
                    (false, Some((prev_cursor, memo_meta, active)))
                } else {
                    (false, None)
                }
            };
            if same_pub {
                return Ok(());
            }
            if let Some((prev_cursor, Some((memo_ts, memo_fp)), Some((active_cursor, active_ids)))) =
                delta_candidate
                && self.effect_free_gate_open()
                && self.conspiracy.is_none()
                && !self.has_deferred_announcement_draws()
                && active_cursor == prev_cursor
                && self.effect_free_fingerprint() == *memo_fp
                && self
                    .effect_store
                    .continuous_effects
                    .timestamp_changes_since(&memo_ts)
                    .is_some_and(|v| v.is_empty())
                && self.changes.all_since(prev_cursor, |&id| {
                    active_ids.binary_search(&id).is_err()
                        && !self.is_active_replacement_candidate(id)
                })
            {
                let mut indexes = self.source_indexes().borrow_mut();
                indexes.replacement_pub_stamp = Some(stamp);
                indexes.active_replacement_sources = Some((cur_cursor, active_ids));
                if let Some(memo) = indexes.replacement_delta.as_mut() {
                    memo.objects = cur_cursor;
                }
                return Ok(());
            }
        }
        // Replacement sources' conditions can read tapped state.
        self.enter_derived_tap_reads();
        let result = self.update_replacement_effects_inner();
        self.exit_derived_tap_reads();
        if result.is_ok() && self.continuous_state_is_clean() {
            let stamp = (
                self.changes.cursor(),
                self.effect_store.continuous_effects.revision(),
                self.continuous_context_revision(),
                self.turn.turn_number,
            );
            self.source_indexes().borrow_mut().replacement_pub_stamp = Some(stamp);
        }
        result
    }

    fn update_replacement_effects_inner(
        &mut self,
    ) -> Result<(), crate::static_ability_processor::StaticEffectDiscoveryError> {
        use crate::replacement_ability_processor::{SourceReplacements, generate_replacement_effect_groups};
        // Establish completeness before clearing the previously published set.
        let groups = generate_replacement_effect_groups(self)?;
        // No static effects to retire or register. Keep the existing
        // manager, including any nonstatic effects and their event index.
        // Without a new publication, do not claim a matching lineage.
        if groups.is_empty()
            && self.effect_store.replacement_effects.static_ability_effects().next().is_none()
        {
            if self.source_indexes().borrow().replacement_publication.is_some() {
                self.source_indexes().borrow_mut().replacement_publication = None;
            }
            #[cfg(debug_assertions)]
            if std::env::var_os("IRONSMITH_EFFECT_FREE_SHADOW").is_some() {
                self.assert_static_replacements_match_full_publication();
            }
            return Ok(());
        }

        // A source whose output is reused unchanged republishes the very
        // effects it registered last time (not regenerated or cloned), in
        // the same order with fresh ids, exactly as a full regeneration
        // registers equal effects. That holds only while the manager is the
        // one this index last published to, with those effects untouched.
        let lineage = {
            let indexes = self.source_indexes().borrow();
            indexes.replacement_publication.as_ref().zip(
                self.effect_store.replacement_effects.static_publication(),
            ).is_some_and(|(indexed, held)| Arc::ptr_eq(indexed, held))
        };
        let registered_len = |effects: &[crate::replacement::ReplacementEffect]| {
            effects.len() + effects.iter().filter(|effect| effect.optional).count()
        };
        // Fast path: every active static replacement effect is already
        // published unchanged in exact order with matching lineage. Avoid
        // mutating `CowArc<ReplacementEffectManager>` (which clones it on
        // shared forks) and avoid ID/publication churn.
        if lineage
            && let Some(start) = self.effect_store.replacement_effects.static_tail_start()
        {
            let statics = &self.effect_store.replacement_effects.effects()[start..];
            let mut at = 0;
            let mut matched = 0;
            for (source, group) in &groups {
                let SourceReplacements::Reused(effects) = group else { break };
                let len = registered_len(effects);
                if statics.len() < at + len
                    || !statics[at..at + len].iter().all(|effect| effect.source == *source)
                {
                    break;
                }
                at += len;
                matched += 1;
            }
            if matched == groups.len()
                && start + at == self.effect_store.replacement_effects.effects().len()
            {
                #[cfg(debug_assertions)]
                if std::env::var_os("IRONSMITH_EFFECT_FREE_SHADOW").is_some() {
                    self.assert_static_replacements_match_full_publication();
                }
                return Ok(());
            }
        }
        let manager = &mut *self.effect_store.replacement_effects;
        // Leading reused sources whose effects already sit, in order, at the
        // start of the published tail keep them in place.
        let mut matched = 0;
        let rest = match manager.static_tail_start().filter(|_| lineage) {
            Some(start) => {
                let statics = &manager.effects()[start..];
                let mut at = 0;
                for (source, group) in &groups {
                    let SourceReplacements::Reused(effects) = group else { break };
                    let len = registered_len(effects);
                    if statics.len() < at + len
                        || !statics[at..at + len].iter().all(|effect| effect.source == *source)
                    {
                        break;
                    }
                    at += len;
                    matched += 1;
                }
                manager.reregister_static_range(start, at);
                manager.take_effects_from(start + at)
            }
            None => manager.take_static_ability_effects(),
        };
        let mut previous: std::collections::HashMap<ObjectId, Vec<crate::replacement::ReplacementEffect>> =
            std::collections::HashMap::new();
        if lineage {
            for effect in rest {
                previous.entry(effect.source).or_default().push(effect);
            }
        }

        // Register new ones from current battlefield state using current
        // battlefield abilities, including grants and ability loss. Other
        // zones retain their printed/granted source abilities.
        for (source, group) in groups.into_iter().skip(matched) {
            let effects = match group {
                SourceReplacements::Reused(effects) => match previous.remove(&source) {
                    Some(held) if held.len() == registered_len(&effects) => {
                        for effect in held {
                            self.effect_store.replacement_effects.add_static_ability_effect(effect);
                        }
                        continue;
                    }
                    _ => effects.to_vec(),
                },
                SourceReplacements::Fresh(effects) => effects,
            };
            self.register_static_replacement_effects(effects);
        }
        let token = self.effect_store.replacement_effects.finish_static_publication();
        self.source_indexes().borrow_mut().replacement_publication = Some(token);
        #[cfg(debug_assertions)]
        if std::env::var_os("IRONSMITH_EFFECT_FREE_SHADOW").is_some() {
            self.assert_static_replacements_match_full_publication();
        }
        Ok(())
    }

    /// Shadow check: the published static effects equal what clearing and
    /// regenerating them registers (ids aside).
    #[cfg(debug_assertions)]
    fn assert_static_replacements_match_full_publication(&self) {
        let mut fresh = self.clone();
        fresh.source_indexes().borrow_mut().replacements = Default::default();
        fresh.source_indexes().borrow_mut().replacement_delta = None;
        fresh.source_indexes().borrow_mut().replacement_publication = None;
        fresh.effect_store.replacement_effects.clear_static_ability_effects();
        let Ok(groups) = crate::replacement_ability_processor::generate_replacement_effect_groups(&fresh) else {
            return;
        };
        for (_, group) in groups {
            if let crate::replacement_ability_processor::SourceReplacements::Fresh(effects) = group {
                fresh.register_static_replacement_effects(effects);
            }
        }
        let statics = |game: &Self| -> Vec<String> {
            game.effect_store.replacement_effects.static_ability_effects()
                .filter(|effect| game.effect_store.replacement_effects.simultaneous_static_pins()
                    .is_none_or(|pins| !pins.iter().any(|pin| pin.source == effect.source)))
                .map(|effect| crate::game_state::without_instance_ids(format!("{effect:?}")))
                .collect()
        };
        assert_eq!(statics(self), statics(&fresh), "indexed replacement publication diverged");
    }

    /// Register one source's freshly generated static replacement effects,
    /// each followed by its decline alternative when optional.
    fn register_static_replacement_effects(&mut self, effects: Vec<crate::replacement::ReplacementEffect>) {
        for effect in effects {
            let decline = effect.optional_decline_effect();
            if matches!(
                effect.replacement,
                crate::replacement::ReplacementAction::TokenCreationTemplates { .. }
            ) {
                let game: &Self = self;
                let alternatives: Vec<_> = effect
                    .token_template_alternatives()
                    .into_iter()
                    .flat_map(|alternative| alternative.token_copy_choice_alternatives(game))
                    .collect();
                // A decline is meaningful only when a legal choice exists.
                if alternatives.is_empty() {
                    continue;
                }
                for alternative in alternatives {
                    self.effect_store
                        .replacement_effects
                        .add_static_ability_effect(alternative);
                }
            } else {
                // Neither expansion applies to any other action.
                self.effect_store
                    .replacement_effects
                    .add_static_ability_effect(effect);
            }
            if let Some(decline) = decline {
                self.effect_store
                    .replacement_effects
                    .add_static_ability_effect(decline);
            }
        }
    }

    /// Run one simultaneous entry with the static replacement effects
    /// published and held fixed while its objects enter one by one: CR
    /// 614.12 reads the battlefield before the event, so an entrant's statics
    /// never replace a sibling's entry (each entrant's own abilities are read
    /// from the entrant). Every clone taken inside shares the hold, which
    /// ends with this call; the entrants' effects are then published.
    pub(crate) fn with_frozen_static_replacements<T>(
        &mut self,
        run: impl FnOnce(&mut Self) -> Result<T, crate::effects::ExecutionError>,
    ) -> Result<T, crate::effects::ExecutionError> {
        if self.runtime_cache.static_replacements_frozen.borrow().strong_count() > 0 {
            return run(self);
        }
        self.update_replacement_effects()
            .map_err(crate::effects::ExecutionError::ContinuousDiscovery)?;
        let hold = std::sync::Arc::new(());
        *self.runtime_cache.static_replacements_frozen.borrow_mut() = std::sync::Arc::downgrade(&hold);
        // "Can't move" rules are read from the same pre-event state for
        // every entrant, as an open simultaneous action reads them.
        let admitted = self.auxiliary_tracking.zone_movement_admission.is_none();
        if admitted {
            let admission = self.capture_zone_movement_admission();
            self.auxiliary_tracking_mut().zone_movement_admission = Some(admission);
        }
        let result = run(self);
        if admitted {
            self.auxiliary_tracking_mut().zone_movement_admission = None;
        }
        drop(hold);
        *self.runtime_cache.static_replacements_frozen.borrow_mut() = std::sync::Weak::new();
        *self.runtime_cache.frozen_hand_reveal_frame.borrow_mut() = None;
        let thawed = self.update_replacement_effects();
        let value = result?;
        thawed.map_err(crate::effects::ExecutionError::ContinuousDiscovery)?;
        Ok(value)
    }

    /// The live hold of the frozen simultaneous entry in progress, if any.
    pub(crate) fn runtime_cache_frozen_hold(&self) -> Option<std::sync::Weak<()>> {
        let hold = self.runtime_cache.static_replacements_frozen.borrow();
        (hold.strong_count() > 0).then(|| hold.clone())
    }

    pub(crate) fn runtime_cache_frozen_hand_reveal_frame(
        &self,
    ) -> std::cell::RefMut<'_, Option<(std::sync::Weak<()>, Vec<(PlayerId, Vec<ObjectId>)>, crate::effects::HandRevealFrame)>> {
        self.runtime_cache.frozen_hand_reveal_frame.borrow_mut()
    }

    /// Run the entries of a group of identical objects (the copies one token
    /// instruction creates) inside a frozen simultaneous entry. The first
    /// plain entry matches registered replacements in full; when none applies
    /// a later member's identical plain entry, against the same unchanged
    /// candidates, finds none either (CR 614.12: all of them are checked
    /// against the battlefield before the event), so its matching is skipped.
    /// Outside a frozen entry this only runs `run`.
    pub(crate) fn with_grouped_entry<T>(&mut self, run: impl FnOnce(&mut Self) -> T) -> T {
        if self.runtime_cache.static_replacements_frozen.borrow().strong_count() == 0
            || self.active_grouped_entry().is_some()
        {
            return run(self);
        }
        let hold = Arc::new(());
        *self.runtime_cache.grouped_entry.borrow_mut() = Some(crate::game_state::GroupedEntry {
            hold: Arc::downgrade(&hold),
            entrant: None,
            template: Vec::new(),
            prospective_abilities: Vec::new(),
            prospective_entries: Vec::new(),
        });
        let result = run(self);
        drop(hold);
        *self.runtime_cache.grouped_entry.borrow_mut() = None;
        result
    }

    fn active_grouped_entry(&self) -> Option<std::cell::RefMut<'_, crate::game_state::GroupedEntry>> {
        std::cell::RefMut::filter_map(self.runtime_cache.grouped_entry.borrow_mut(), |entry| {
            entry.as_mut().filter(|entry| entry.hold.strong_count() > 0)
        })
        .ok()
        .filter(|_| self.runtime_cache.static_replacements_frozen.borrow().strong_count() > 0)
    }

    /// The group member about to enter; `None` once the group's own members
    /// are done (later entries in the same event are not members).
    pub(crate) fn set_grouped_entrant(&self, entrant: Option<ObjectId>) {
        if let Some(mut entry) = self.active_grouped_entry() {
            entry.entrant = entrant;
        }
    }

    /// For the current member's plain entry: whether the group's first entry
    /// of the same shape found no applicable replacement among `candidates`.
    pub(crate) fn grouped_entry_found_no_replacement(
        &self,
        entrant: ObjectId,
        shape: &crate::events::zones::PlainEntryShape,
        candidates: &Arc<[u32]>,
    ) -> bool {
        self.active_grouped_entry().is_some_and(|entry| {
            entry.entrant == Some(entrant)
                && entry.template.iter().any(|(held, matched, found_none)| {
                    *found_none && held == shape && Arc::ptr_eq(matched, candidates)
                })
        })
    }

    /// The current member's prospective abilities for an entry of `shape`,
    /// when an earlier member of the group derived them.
    pub(crate) fn grouped_prospective_abilities(
        &self,
        entrant: ObjectId,
        shape: &crate::events::zones::PlainEntryShape,
    ) -> Option<Vec<crate::ability::Ability>> {
        let entry = self.active_grouped_entry()?;
        if entry.entrant != Some(entrant) {
            return None;
        }
        entry.prospective_abilities.iter().find(|(held, _)| held == shape).map(|(_, abilities)| abilities.clone())
    }

    pub(crate) fn record_grouped_prospective_abilities(
        &self,
        entrant: ObjectId,
        shape: crate::events::zones::PlainEntryShape,
        abilities: &[crate::ability::Ability],
    ) {
        if let Some(mut entry) = self.active_grouped_entry()
            && entry.entrant == Some(entrant)
            && !entry.prospective_abilities.iter().any(|(held, _)| *held == shape)
        {
            entry.prospective_abilities.push((shape, abilities.to_vec()));
        }
    }

    #[allow(clippy::type_complexity)]
    pub(crate) fn grouped_prospective_entry(
        &self,
        entrant: ObjectId,
        shape: &crate::events::zones::PlainEntryShape,
    ) -> Option<(Arc<crate::continuous::CalculatedCharacteristics>, PlayerId, Option<crate::ids::CardId>)> {
        let entry = self.active_grouped_entry()?;
        if entry.entrant != Some(entrant) {
            return None;
        }
        entry.prospective_entries.iter().find(|(held, ..)| held == shape)
            .map(|(_, chars, controller, card)| (chars.clone(), *controller, *card))
    }

    pub(crate) fn record_grouped_prospective_entry(
        &self,
        entrant: ObjectId,
        shape: crate::events::zones::PlainEntryShape,
        chars: Arc<crate::continuous::CalculatedCharacteristics>,
        controller: PlayerId,
        card: Option<crate::ids::CardId>,
    ) {
        if let Some(mut entry) = self.active_grouped_entry()
            && entry.entrant == Some(entrant)
            && !entry.prospective_entries.iter().any(|(held, ..)| *held == shape)
        {
            entry.prospective_entries.push((shape, chars, controller, card));
        }
    }

    /// Record what the group's first plain entry of this shape found.
    pub(crate) fn record_grouped_entry_match(
        &self,
        entrant: ObjectId,
        shape: crate::events::zones::PlainEntryShape,
        candidates: Arc<[u32]>,
        found_none: bool,
    ) {
        if let Some(mut entry) = self.active_grouped_entry()
            && entry.entrant == Some(entrant)
            && !entry.template.iter().any(|(held, _, _)| *held == shape)
        {
            entry.template.push((shape, candidates, found_none));
        }
    }

    /// Pin the battlefield's static replacement effects for one simultaneous
    /// event committed object by object. Returns whether this call pinned.
    pub(crate) fn begin_simultaneous_replacement_pins(
        &mut self,
    ) -> Result<bool, crate::static_ability_processor::StaticEffectDiscoveryError> {
        if self
            .effect_store
            .replacement_effects
            .simultaneous_static_pins()
            .is_some()
        {
            return Ok(false);
        }
        self.update_replacement_effects()?;
        let pins: Vec<_> = self
            .effect_store
            .replacement_effects
            .static_ability_effects()
            .filter(|effect| {
                self.object(effect.source)
                    .is_some_and(|object| object.zone == crate::zone::Zone::Battlefield)
            })
            .cloned()
            .collect();
        let attachments = pins.iter().filter_map(|effect| {
            self.object(effect.source).map(|object| (effect.source, object.attached_to))
        }).collect();
        self.effect_store
            .replacement_effects
            .set_simultaneous_static_pins(Some(pins), attachments);
        Ok(true)
    }

    pub(crate) fn end_simultaneous_replacement_pins(
        &mut self,
        pinned: bool,
    ) -> Result<(), crate::static_ability_processor::StaticEffectDiscoveryError> {
        if !pinned {
            return Ok(());
        }
        self.effect_store
            .replacement_effects
            .set_simultaneous_static_pins(None, Default::default());
        self.update_replacement_effects()
    }

    /// Paranoid oracle for the refresh fixed point: a full recomputation of a
    /// copy of this state must publish exactly the derived state held here.
    /// A difference means some mutation did not invalidate what it changed.
    #[cfg(feature = "paranoid-invariants")]
    pub(crate) fn assert_refreshed_fixed_point_is_exact(&self, site: &'static str) {
        thread_local! {
            static ACTIVE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        }
        if ACTIVE.get() || crate::continuous::nested_regeneration_context(self).is_some() {
            return;
        }
        ACTIVE.set(true);
        struct Reset;
        impl Drop for Reset {
            fn drop(&mut self) {
                ACTIVE.set(false);
            }
        }
        let _reset = Reset;
        let mut fresh = self.clone();
        fresh.forget_dirty_characteristics();
        fresh.mark_continuous_state_dirty();
        if fresh.refresh_continuous_state().is_err() {
            return;
        }
        let held = self.paranoid_derived_fingerprint();
        let recomputed = fresh.paranoid_derived_fingerprint();
        assert_eq!(held.len(), recomputed.len(), "paranoid oracle at {site}: derived part count");
        // Lazily filled caches and change journals are not derived rules state.
        fn strip_balanced(text: &str, prefix: &str, open: u8, close: u8) -> String {
            let mut out = String::with_capacity(text.len());
            let mut rest = text;
            while let Some(at) = rest.find(prefix) {
                out.push_str(&rest[..at]);
                let body = &rest.as_bytes()[at + prefix.len()..];
                let mut depth = 1usize;
                let mut end = body.len();
                for (index, byte) in body.iter().enumerate() {
                    if *byte == open {
                        depth += 1;
                    } else if *byte == close {
                        depth -= 1;
                        if depth == 0 {
                            end = index + 1;
                            break;
                        }
                    }
                }
                rest = &rest[at + prefix.len() + end..];
            }
            out.push_str(rest);
            out
        }
        fn normalized(text: &str) -> String {
            let text = strip_balanced(text, "OnceLock(", b'(', b')');
            let text = strip_balanced(&text, "ChangeJournal {", b'{', b'}');
            let text = strip_balanced(&text, "ReplacementEffectId(", b'(', b')');
            let text = strip_balanced(&text, "effect_sources: {", b'{', b'}');
            let text = strip_balanced(&text, "StaticAbilityInstanceId(", b'(', b')');
            // The replacement manager's id allocator.
            let mut text = match text.rfind("next_id: ") {
                Some(at) => text[..at].to_string(),
                None => text,
            };
            // Further identity-only fragments: `prefix(;prefix{;...`.
            if let Ok(extra) = std::env::var("IRONSMITH_PARANOID_STRIP") {
                for prefix in extra.split(';').filter(|prefix| !prefix.is_empty()) {
                    let (open, close) = match prefix.as_bytes()[prefix.len() - 1] {
                        b'{' => (b'{', b'}'),
                        b'[' => (b'[', b']'),
                        _ => (b'(', b')'),
                    };
                    text = strip_balanced(&text, prefix, open, close);
                }
            }
            text
        }
        fn canonical(text: &str) -> Vec<u8> {
            let mut bytes = text.as_bytes().to_vec();
            bytes.sort_unstable();
            bytes
        }
        thread_local! {
            static REPORTED: std::cell::RefCell<std::collections::HashSet<String>> = Default::default();
        }
        for ((label, held), (_, recomputed)) in held.iter().zip(&recomputed) {
            if held == recomputed {
                continue;
            }
            let (held, recomputed) = (&normalized(held), &normalized(recomputed));
            if held != recomputed && canonical(held) != canonical(recomputed) {
                let at = held
                    .bytes()
                    .zip(recomputed.bytes())
                    .position(|(a, b)| a != b)
                    .unwrap_or(held.len().min(recomputed.len()));
                let window = |text: &str| {
                    let mut from = at.saturating_sub(240);
                    while !text.is_char_boundary(from) { from -= 1; }
                    let mut to = (at + 240).min(text.len());
                    while !text.is_char_boundary(to) { to += 1; }
                    text[from..to].to_string()
                };
                let report = format!(
                    "paranoid oracle at {site}: stale derived state in {label} (turn {} {:?}/{:?})\n held:       ...{}...\n recomputed: ...{}...",
                    self.turn.turn_number, self.turn.phase, self.turn.step, window(held), window(recomputed)
                );
                if std::env::var("IRONSMITH_PARANOID_REPORT").is_ok() {
                    let kind: String = label.chars().filter(|c| !c.is_ascii_digit()).collect();
                    let key = format!("{site}|{kind}|{}", &window(held)[..window(held).len().min(60)]);
                    if REPORTED.with(|seen| seen.borrow_mut().insert(key)) {
                        eprintln!("{report}\n{}", std::backtrace::Backtrace::force_capture());
                    }
                } else {
                    panic!("{report}");
                }
            }
        }
    }

    #[cfg(feature = "paranoid-invariants")]
    fn paranoid_derived_fingerprint(&self) -> Vec<(String, String)> {
        let mut parts = vec![
            ("continuous effects".to_string(), format!("{:?}", self.all_continuous_effects_arc())),
            ("replacement effects".to_string(), format!("{:?}", self.effect_store.replacement_effects)),
            ("cant effects".to_string(), format!("{:?}", self.effect_store.cant_effects)),
            ("players".to_string(), format!("{:?}", self.players)),
            ("controllers at last refresh".to_string(), {
                let mut controllers: Vec<_> =
                    self.battlefield_flags.controller_at_last_refresh.iter().collect();
                controllers.sort();
                format!("{controllers:?}")
            }),
            ("summoning sickness".to_string(), {
                let mut sick: Vec<_> = self.battlefield_flags.summoning_sick.iter().collect();
                sick.sort();
                format!("{sick:?}")
            }),
        ];
        for id in self.object_ids_in_deterministic_order() {
            if self.object(id).is_some_and(|object| object.zone == Zone::Library) {
                continue;
            }
            parts.push((
                format!("characteristics of object #{}", id.0),
                format!("{:?}", self.calculated_characteristics_arc(id)),
            ));
        }
        for &id in self.battlefield.iter() {
            parts.push((
                format!("controller of object #{}", id.0),
                format!("{:?}", self.current_controller(id)),
            ));
        }
        parts
    }

    /// Whether a full continuous refresh has completed for the current state
    /// and nothing it reads has changed since: every refresh procedure would
    /// reproduce the current derived state exactly.
    fn continuous_state_is_refreshed_fixed_point(&self) -> bool {
        let revision = self.effect_store.continuous_effects.revision();
        self.continuous_state_is_clean()
            && !self.battlefield_flags.control_transition_pending
            && self
                .runtime_cache
                .static_effects_cache
                .borrow()
                .has_refreshed_snapshot(revision)
    }

    /// Even a fixed-point refresh can synchronize a spell, expire a grant,
    /// or publish a control change. Only skip the trigger checkpoint when
    /// none of those can happen and no draw or duration choice is pending.
    pub(crate) fn trigger_stack_pass_is_empty(&self) -> bool {
        !self.effect_store.has_pending_trigger_work()
            && self
                .auxiliary_tracking
                .pending_hidden_draw_reveals
                .is_empty()
            && self
                .auxiliary_tracking
                .pending_hidden_automatic_draw_reveals
                .is_empty()
            && !self.has_pending_duration_end_returns()
            && self.continuous_state_is_refreshed_fixed_point()
            && !self.control_transition_boundary_is_held()
            && self.control_baseline_is_current()
            && self.effect_store.grant_registry.grants.is_empty()
            && self.stack_entries_across_lanes().all(|entry| {
                // The refresh synchronizes spell controllers across all
                // lanes. A matching spell with no layer-two dependency
                // cannot cause a stack or cast-history write.
                entry.is_ability
                    || (self.effect_store.continuous_effects.effects().is_empty()
                        && self
                            .effect_store
                            .continuous_effects
                            .static_ability_effects()
                            .is_empty()
                        && self.current_controller(entry.object_id) == Some(entry.controller))
            })
    }

    /// A nonfinal priority pass changes the priority player. With no
    /// outstanding cleanup the empty SBA pass writes only its zone-view
    /// journal. A nonempty pass takes a full backup before its first action.
    pub(crate) fn priority_pass_undo(&self) -> Option<impl FnOnce(&mut Self, bool) + use<>> {
        if !self.can_lend_legality_root()
            || !self.trigger_stack_pass_is_empty()
            || !self.effect_store.continuous_effects.effects().is_empty()
            || !self
                .effect_store
                .continuous_effects
                .static_ability_effects()
                .is_empty()
            || !self.effect_store.active_state_trigger_conditions.is_empty()
            || self
                .auxiliary_tracking
                .pending_sector_designations
                .is_some()
            || !self
                .auxiliary_tracking
                .delayed_trigger_alternatives
                .is_empty()
            || !self
                .battlefield_flags
                .dealt_deathtouch_damage_since_sba
                .is_empty()
            || self
                .players
                .iter()
                .any(|p| p.attempted_draw_from_empty_library)
            || self
                .players
                .iter()
                .filter(|p| p.is_in_game())
                .take(2)
                .count()
                != 2
            || self.sole_surviving_team_winners().is_some()
            || self.mandatory_loop_draw_pending()
            || self.is_subgame()
            || self.grand_melee().is_some()
            || crate::derived_view::DerivedGameView::settled_ability_scan_summary(self)
                .is_none_or(|s| s.state_trigger)
        {
            return None;
        }
        let player = self.turn.priority_player;
        let journal = self.zone_view_changes.clone();
        Some(move |game: &mut Self, incomplete: bool| {
            game.turn.priority_player = player;
            if incomplete
                && game
                    .auxiliary_tracking
                    .pending_decision_controllers
                    .is_some()
            {
                game.clear_pending_decision_controllers();
            }
            game.zone_view_changes = journal;
        })
    }

    /// Prepare a complete read-only query view without performing game rules
    /// procedures such as day/night transformations, ascend or zone changes.
    /// `continuous_query_snapshot` without the copy when there is nothing to
    /// recompute: at a completed refresh the snapshot is this state itself.
    /// A replacement matcher takes this once per effect per event, so a spell
    /// that moves thirty cards one at a time copied the whole game hundreds
    /// of times.
    pub(crate) fn continuous_query_view(
        &self,
    ) -> Result<std::borrow::Cow<'_, Self>, crate::static_ability_processor::StaticEffectDiscoveryError> {
        if self.continuous_state_is_refreshed_fixed_point() {
            crate::static_ability_processor::validate_mana_scalar_domain(self)?;
            #[cfg(feature = "paranoid-invariants")]
            self.assert_refreshed_fixed_point_is_exact("continuous_query_view");
            return Ok(std::borrow::Cow::Borrowed(self));
        }
        self.continuous_query_snapshot().map(std::borrow::Cow::Owned)
    }

    /// A top-level menu may read the published board. Reentrant queries,
    /// replay queues, mana holds and nested layer calculations need the
    /// independent state and read tracking of a real checkpoint.
    pub(crate) fn can_lend_legality_root(&self) -> bool {
        self.runtime_cache.token_creation_meter.borrow().is_none()
            && self.runtime_cache.replay.get().is_none()
            && !self.runtime_cache.continuous_state_hold.get()
            && self.runtime_cache.derived_tap_read_depth.get() == 0
            && crate::continuous::characteristic_memo_context(self).is_none()
    }

    /// The board is immutable but query predicates can draw random values
    /// and report incomplete work. Clones made inside this window inherit
    /// the query's meter. Restore the caller even if a predicate unwinds.
    pub(crate) fn lend_legality_root(
        &self,
        meter: crate::effects::tokens::resources::SharedTokenCreationMeter,
    ) -> impl Drop + '_ {
        struct Restore<'a> {
            cache: &'a RuntimeCacheState,
            random: u64,
            irreversible: u64,
            audit_len: usize,
        }
        impl Drop for Restore<'_> {
            fn drop(&mut self) {
                self.cache.token_creation_meter.take();
                self.cache.random_state.set(self.random);
                self.cache.irreversible_random_count.set(self.irreversible);
                // The replay queue was absent at entry. External hooks may
                // enqueue transcript data through a shared reference.
                if let Some(inputs) = self.cache.replay.get() {
                    inputs.transcript_random_seeds.take();
                    inputs.transcript_library_shuffle_orders.take();
                    inputs.verified_hidden_library_epochs.take();
                    inputs.verified_hidden_library_epoch_error.take();
                    inputs.verified_hidden_replay_openings.take();
                }
                let mut audit = self.cache.hidden_info_audit_log.borrow_mut();
                while audit.len() > self.audit_len {
                    audit.pop_back();
                }
            }
        }
        let cache = &self.runtime_cache;
        let restore = Restore {
            cache,
            random: cache.random_state.get(),
            irreversible: cache.irreversible_random_count.get(),
            audit_len: self.crypto_audit_checkpoint(),
        };
        debug_assert!(self.can_lend_legality_root());
        cache.token_creation_meter.replace(Some(meter));
        restore
    }

    pub fn continuous_query_snapshot(
        &self,
    ) -> Result<Self, crate::static_ability_processor::StaticEffectDiscoveryError> {
        // Legacy restriction discovery evaluates dynamic values before the
        // fallible static refresh. Reject out-of-range mana before entering
        // that infallible adapter as well.
        crate::static_ability_processor::validate_mana_scalar_domain(self)?;
        let dirty_key = self.dirty_state_key_for_query_snapshot();
        self.prewarm_dirty_derivations_for_query_snapshot();
        let mut snapshot = self.clone();
        // A completed refresh is the fixed point of these same procedures
        // (`refresh_continuous_state` skips them under this predicate), so
        // re-running them would rebuild every static effect for nothing.
        // Priority analysis takes this snapshot once per candidate source.
        if self.continuous_state_is_refreshed_fixed_point() {
            #[cfg(feature = "paranoid-invariants")]
            self.assert_refreshed_fixed_point_is_exact("continuous_query_snapshot");
            return Ok(snapshot);
        }
        // Static effects already published for this exact clean state: the
        // discovery steps below change nothing, so each later prohibition
        // scan would read what the first one read. That holds only while the
        // first scan leaves the state clean, the effects unchanged and the
        // control prohibitions (a layer input) as they were.
        let revision = self.effect_store.continuous_effects.revision();
        let settled = dirty_key.is_none()
            && self.continuous_state_is_clean()
            && self
                .runtime_cache
                .static_effects_cache
                .borrow()
                .has_checked_snapshot(revision);
        let prohibitions = settled.then(|| self.effect_store.cant_effects.cant_gain_control.clone());
        snapshot.update_cant_effects();
        if let Some(prohibitions) = prohibitions
            && snapshot.continuous_state_is_clean()
            && snapshot.effect_store.continuous_effects.revision() == revision
            && snapshot
                .runtime_cache
                .static_effects_cache
                .borrow()
                .has_checked_snapshot(revision)
            && snapshot.effect_store.cant_effects.cant_gain_control == prohibitions
        {
            return Ok(snapshot);
        }
        snapshot.update_static_ability_effects()?;
        let prohibitions = snapshot.effect_store.cant_effects.cant_gain_control.clone();
        snapshot.update_cant_effects();
        // The same argument once the copy itself is settled: with the state
        // clean, its static effects published and the prohibitions unchanged
        // by the scan just made, the second discovery is a no-op and the
        // third scan would repeat the second.
        let revision = snapshot.effect_store.continuous_effects.revision();
        let settled = snapshot.continuous_state_is_clean()
            && snapshot
                .runtime_cache
                .static_effects_cache
                .borrow()
                .has_checked_snapshot(revision)
            && snapshot.effect_store.cant_effects.cant_gain_control == prohibitions;
        if !settled {
            snapshot.update_static_ability_effects()?;
            snapshot.update_cant_effects();
        }
        if let Some(key) = dirty_key {
            self.adopt_dirty_derivations_from_query_snapshot(&snapshot, key);
        }
        Ok(snapshot)
    }

    /// Perform a full refresh of all dynamic game state that depends on continuous effects.
    ///
    /// This should be called:
    /// - After state-based actions are checked
    /// - Before processing priority or combat decisions
    /// - After permanents enter or leave the battlefield
    ///
    /// It updates:
    /// - Static ability continuous effects (anthems, etc.)
    /// - Replacement effects from static abilities
    /// - "Can't" effect tracking
    pub fn refresh_continuous_state(
        &mut self,
    ) -> Result<(), crate::static_ability_processor::StaticEffectDiscoveryError> {
        self.refresh_continuous_state_inner(true)
    }

    /// Use only inside an existing rollback boundary, or on a speculative
    /// world that is discarded on error. The caller must propagate failure
    /// immediately. A second checkpoint would fork every register written
    /// by the refresh even on success.
    pub(crate) fn refresh_in_transaction(
        &mut self,
    ) -> Result<(), crate::static_ability_processor::StaticEffectDiscoveryError> {
        self.refresh_continuous_state_inner(false)
    }

    fn refresh_continuous_state_inner(
        &mut self,
        own_checkpoint: bool,
    ) -> Result<(), crate::static_ability_processor::StaticEffectDiscoveryError> {
        crate::static_ability_processor::validate_mana_scalar_domain(self)?;
        if self.continuous_state_is_refreshed_fixed_point() {
            crate::perf::work(crate::perf::Work::RefreshFixedPoint);
            #[cfg(feature = "paranoid-invariants")]
            self.assert_refreshed_fixed_point_is_exact("refresh_continuous_state");
            self.synchronize_spell_controllers();
            self.publish_completed_control_transitions();
            return Ok(());
        }
        crate::perf::work(crate::perf::Work::RefreshFull);
        let checkpoint = own_checkpoint.then(|| self.clone());
        // Everything published below is retained until the next invalidation;
        // record what it reads (tapped state, mana, the stack).
        self.enter_derived_tap_reads();
        let result = (|| {
            // Refresh prohibitions before discovering or committing new
            // controller assignments; source tap-state changes are live now.
            self.update_cant_effects();
            self.update_static_ability_effects()?;
            self.update_cant_effects();
            self.reconcile_continuous_control_changes();

            // A continuous effect may itself inspect summoning-sickness state.
            // Rebuild once after a controller transition so those predicates see
            // the newly sick permanent in this same refresh transaction.
            if !self.continuous_state_is_clean() {
                self.update_static_ability_effects()?;
                self.update_cant_effects();
                self.reconcile_continuous_control_changes();
            }

            // Update replacement effects from static abilities
            self.update_replacement_effects()?;

            // Update "can't" effect tracking
            self.update_cant_effects();

            if self.apply_day_nightbound_transformations_with_current_restrictions() {
                self.update_static_ability_effects()?;
                self.update_cant_effects();
                self.reconcile_continuous_control_changes();
                self.update_replacement_effects()?;
                self.update_cant_effects();
            }

            // Ascend on a permanent is a static ability, not a trigger. Its check
            // happens only after continuous effects have been reapplied. Earning
            // the blessing can itself turn on conditional continuous abilities,
            // so refresh those effects once more when a designation is granted.
            if self.may_grant_count_designations()
                && (self.grant_citys_blessings_from_permanent_ascend()
                    | self.grant_enduring_stories_from_permanent_storied()
                    | self.grant_count_named_designations())
            {
                self.update_static_ability_effects()?;
                self.update_cant_effects();
                self.reconcile_continuous_control_changes();
                self.update_replacement_effects()?;
                self.update_cant_effects();
            }

            while self.reconcile_soulbond_pairs() | self.reconcile_directed_permanent_links() | self.reconcile_library_top_identity() {
                // Pair-dependent grants must disappear in this same immutable
                // world, before a following instruction can restore a type.
                self.update_static_ability_effects()?;
                self.update_cant_effects();
                self.reconcile_continuous_control_changes();
                self.update_replacement_effects()?;
                self.update_cant_effects();
            }

            // CR 800.4c: when the effect giving an in-game player control ends and
            // control would revert to a player who has left the game, the object
            // is exiled immediately (not as a state-based action).
            if self.players.iter().any(|player| player.has_left_game)
                && !self.turn_store.leave_game_in_progress
                && self.remove_objects_controlled_by_departed_players(None)
            {
                self.refresh_in_transaction()?;
            }
            self.publish_completed_control_transitions();
            let revision = self.effect_store.continuous_effects.revision();
            self.runtime_cache
                .static_effects_cache
                .borrow_mut()
                .mark_refreshed_snapshot(revision);
            Ok(())
        })();
        self.exit_derived_tap_reads();
        if result.is_ok() {
            self.synchronize_spell_controllers();
        } else if let Some(checkpoint) = checkpoint {
            self.restore_execution_checkpoint(checkpoint, false);
        }
        result
    }

    /// CR 800.4a/c. During departure, noncard stack objects controlled by
    /// that player cease to exist before the remaining objects are exiled.
    pub(crate) fn remove_objects_controlled_by_departed_players(
        &mut self,
        leaving: Option<PlayerId>,
    ) -> bool {
        let mut cease = Vec::new();
        let mut exile = Vec::new();
        for object in self.objects_map().values() {
            if !matches!(object.zone, Zone::Battlefield | Zone::Stack) {
                continue;
            }
            let Some(controller) = self.current_controller(object.id) else {
                continue;
            };
            if self.player(controller).is_some_and(|player| player.is_in_game()) {
                continue;
            }
            if leaving == Some(controller)
                && object.zone == Zone::Stack
                && object.kind != crate::object::ObjectKind::Card
            {
                cease.push(object.id);
            } else {
                exile.push(object.id);
            }
        }
        cease.sort_unstable();
        exile.sort_unstable();
        let mut changed = !cease.is_empty();
        for id in cease {
            self.remove_object(id);
        }
        for id in exile {
            changed |= self.move_object_by_game_rule(id, Zone::Exile).is_some_and(|new| new != id);
        }
        changed
    }

    /// Translate changes in derived control into CR 302.6 state.
    ///
    /// This comparison belongs at the continuous-state boundary rather than
    /// only in "gain control" executors: static abilities and expired effects
    /// can change a permanent's controller without executing such an effect.
    pub(crate) fn reconcile_continuous_control_changes(&mut self) {
        if self.control_transition_boundary_is_held() {
            if !self.battlefield_flags.control_transition_pending {
                self.battlefield_flags_mut().control_transition_pending = true;
            }
            return;
        }
        if self.battlefield_flags.control_transition_pending {
            self.battlefield_flags_mut().control_transition_pending = false;
        }
        // Most refreshes leave every controller unchanged. In that case
        // keep the published map and still reconcile combat and designations.
        let previous = &self.battlefield_flags.controller_at_last_refresh;
        let inputs = self.independent_control_inputs();
        let retained = inputs.is_some()
            && self
                .runtime_cache
                .reconciled_controllers
                .is_some_and(|prior| prior.still_valid(self, |_| false));
        let same_controllers = || {
            self.battlefield.iter().all(|id| {
                previous.get(id).is_some_and(|old| self.current_controller(*id) == Some(*old))
            })
        };
        let unchanged = previous.len() == self.battlefield.len() && (retained || same_controllers());
        #[cfg(feature = "paranoid-invariants")]
        if unchanged && retained {
            assert!(same_controllers());
        }
        self.runtime_cache.reconciled_controllers = inputs;
        let mut previous_controllers = HashMap::new();
        let updated = (!unchanged).then(|| {
            self.battlefield.iter().copied().filter_map(|id| {
                let controller = self.current_controller(id)?;
                if let Some(&old) = previous.get(&id)
                    && old != controller
                {
                    previous_controllers.insert(id, old);
                }
                Some((id, controller))
            }).collect::<HashMap<_, _>>()
        });
        let controllers = updated.as_ref().unwrap_or(previous);
        let changed = previous_controllers.keys().copied().collect::<Vec<_>>();

        // CR 701.54a: a creature stops being a player's Ring-bearer when
        // another player gains control of it, and the designation doesn't
        // come back if control later returns.
        let lost_ring_bearers = self
            .players
            .iter()
            .filter(|player| {
                player.ring_bearer.is_some_and(|bearer| {
                    controllers
                        .get(&bearer)
                        .is_some_and(|controller| *controller != player.id)
                })
            })
            .map(|player| player.id)
            .collect::<Vec<_>>();
        for player in lost_ring_bearers {
            self.clear_ring_bearer(player);
        }

        // The flags are copied on write: assign only what changed.
        if let Some(updated) = updated {
            self.battlefield_flags_mut().controller_at_last_refresh = updated;
        }
        self.remember_face_down_exile_source_controllers();
        self.remember_linked_exile_inspection_entitlements();
        for &id in &changed {
            self.clear_soulbond_pair(id);
            self.set_summoning_sick(id);
        }
        // Preserve previous destination actors before retiring attackers in
        // the same simultaneous control/type transition.
        self.reconcile_attacked_permanents(&previous_controllers);
        self.reconcile_combat_membership(&changed);
    }

    /// CR 506.4 / 506.4e: a planeswalker or battle that's being attacked is
    /// removed from combat if it leaves the battlefield, its controller
    /// changes, or it stops being a planeswalker (resp. battle). Only a
    /// permanent that was both when it began being attacked stays attacked
    /// while it's still either one, except that one that stops being a battle
    /// but is still a planeswalker is removed unless it's controlled by its
    /// protector. Creatures attacking a removed permanent attack nothing
    /// (CR 506.4c).
    fn reconcile_attacked_permanents(
        &mut self,
        previous_controllers: &HashMap<ObjectId, PlayerId>,
    ) {
        use crate::combat_state::AttackTarget;
        use crate::types::CardType;

        let mut attacked = Vec::new();
        for combat in self.combat_lanes() {
            for info in &combat.attackers {
                let Some(permanent) = info.target.attacked_permanent() else {
                    continue;
                };
                let as_battle = matches!(info.target, AttackTarget::Battle(_));
                let types = combat
                    .attacked_permanent_types
                    .get(&permanent)
                    .copied()
                    .unwrap_or(crate::combat_state::AttackedPermanentTypes {
                        planeswalker: !as_battle
                            || self.object_has_card_type(permanent, CardType::Planeswalker),
                        battle: as_battle || self.object_has_card_type(permanent, CardType::Battle),
                    });
                attacked.push((permanent, as_battle, types));
            }
        }
        self.mutate_combat_lanes(|combat| {
            for (permanent, _, types) in &attacked {
                if combat
                    .attackers
                    .iter()
                    .any(|info| info.target.attacked_permanent() == Some(*permanent))
                {
                    combat
                        .attacked_permanent_types
                        .entry(*permanent)
                        .or_insert(*types);
                }
            }
            false
        });
        attacked.sort_by_key(|(id, as_battle, _)| (id.0, *as_battle));
        attacked.dedup_by_key(|(id, as_battle, _)| (*id, *as_battle));
        for (permanent, as_battle, attacked_as) in attacked {
            let on_battlefield = self
                .object(permanent)
                .is_some_and(|object| object.zone == Zone::Battlefield)
                && !self.is_phased_out(permanent);
            if !on_battlefield {
                self.remove_attacked_permanent_from_combat(permanent, None);
                continue;
            }
            if let Some(previous) = previous_controllers.get(&permanent) {
                // For a planeswalker the defending player was its controller;
                // a battle's defending player is its protector (CR 508.5).
                let defender = if as_battle {
                    self.battle_protector(permanent)
                } else {
                    Some(*previous)
                };
                self.remove_attacked_permanent_from_combat(permanent, defender);
                continue;
            }
            let is_planeswalker = self.object_has_card_type(permanent, CardType::Planeswalker);
            let is_battle = self.object_has_card_type(permanent, CardType::Battle);
            let was_both = attacked_as.planeswalker && attacked_as.battle;
            // CR 506.4e applies to a permanent that is currently both, even
            // when it gained its second type after it began being attacked.
            if is_planeswalker && is_battle && !was_both {
                self.mutate_combat_lanes(|combat| {
                    if let Some(types) = combat.attacked_permanent_types.get_mut(&permanent) {
                        types.planeswalker = true;
                        types.battle = true;
                    }
                    false
                });
                continue;
            }
            let retarget = if !was_both {
                // CR 506.4: attacked as only one of them, it's removed once
                // it stops being that, even if it has become the other.
                let still_attacked = if as_battle {
                    is_battle
                } else {
                    is_planeswalker
                };
                if !still_attacked {
                    self.remove_attacked_permanent_from_combat(permanent, None);
                }
                continue;
            } else {
                // CR 506.4e: it was both when it began being attacked.
                match (is_planeswalker, is_battle) {
                    (false, false) => {
                        self.remove_attacked_permanent_from_combat(permanent, None);
                        continue;
                    }
                    (_, true) if as_battle => continue,
                    // Stopped being a planeswalker but is still a battle.
                    (false, true) => AttackTarget::Battle(permanent),
                    (true, _) if !as_battle => {
                        if !is_battle
                            && self.battle_protector(permanent) != self.controller_of_id(permanent)
                        {
                            self.remove_attacked_permanent_from_combat(permanent, None);
                        }
                        continue;
                    }
                    // Stopped being a battle but is still a planeswalker.
                    (true, false) => {
                        if self.battle_protector(permanent) != self.controller_of_id(permanent) {
                            self.remove_attacked_permanent_from_combat(permanent, None);
                            continue;
                        }
                        AttackTarget::Planeswalker(permanent)
                    }
                    (true, true) => continue,
                }
            };
            self.mutate_combat_lanes(|combat| {
                for info in &mut combat.attackers {
                    if info.target.attacked_permanent() == Some(permanent) {
                        info.target = retarget.clone();
                    }
                }
                true
            });
        }
    }

    /// CR 506.4: a permanent is removed from combat if its controller changes,
    /// or if it's an attacking or blocking creature that stops being a
    /// creature or becomes a battle.
    fn reconcile_combat_membership(&mut self, controller_changed: &[ObjectId]) {
        let mut combatants = Vec::new();
        for combat in self.combat_lanes() {
            for id in combat
                .attackers
                .iter()
                .map(|attacker| attacker.creature)
                .chain(combat.blocking_creatures())
            {
                if !combatants.contains(&id) {
                    combatants.push(id);
                }
            }
        }
        let removed = combatants
            .into_iter()
            .filter(|&id| {
                self.object(id).is_some()
                    && ((controller_changed.contains(&id)
                        && !self.combat_transients.pending_attacker_controllers.get(&id)
                            .is_some_and(|player| self.current_controller(id) == Some(*player)))
                        || !self.object_has_card_type(id, crate::types::CardType::Creature)
                        || self.object_has_card_type(id, crate::types::CardType::Battle))
            })
            .collect::<Vec<_>>();
        if !self.combat_transients.pending_attacker_controllers.is_empty() {
            self.combat_transients_mut().pending_attacker_controllers.clear();
        }
        for id in removed {
            self.remove_object_from_combat(id);
        }
    }

    /// Whether this spell allows another player to help pay generic mana.
    /// Kept separate from the Assist identity used by keyword selectors.
    pub fn spell_allows_other_player_generic_payment(&self, spell: crate::ids::ObjectId) -> bool {
        self.current_has_static_ability_id(spell, crate::static_abilities::StaticAbilityId::Assist)
            || self.current_characteristics(spell).is_some_and(|current| current.static_abilities.iter().any(|ability|
                ability.is_active(self, spell) && ability.keyword_marker_mechanic() == Some(ironsmith_core::KeywordMarkerMechanic::AnotherPlayerPaysGeneric)
            ))
    }

    pub(super) fn static_grants_count_designation(
        ability: &crate::static_abilities::StaticAbility,
    ) -> bool {
        use crate::static_abilities::StaticAbilityId;
        matches!(ability.id(), StaticAbilityId::Ascend | StaticAbilityId::Storied)
            || matches!(ability.keyword_marker_mechanic(),
                Some(ironsmith_core::KeywordMarkerMechanic::PermanentCountGrantsDesignation { .. }))
    }

    fn may_grant_count_designations(&self) -> bool {
        let possible = self.has_merged_permanents()
            || crate::continuous::characteristic_memo_context(self).is_some()
            || self.board_static_summary().count_designation
            || self.static_ability_may_be_granted(&Self::static_grants_count_designation);
        #[cfg(feature = "paranoid-invariants")]
        if !possible {
            for &id in &self.battlefield {
                assert!(self.current_characteristics_shared(id).is_none_or(|chars|
                    !chars.static_abilities.iter().any(Self::static_grants_count_designation)),
                    "count designation absent from object summary for {id:?}");
            }
        }
        possible
    }

    /// Continuous designation grants share the count operation, while their
    /// source ability identity remains independent from the designation.
    fn grant_count_designations(&mut self, enduring_story: bool) -> bool {
        let grants = self.battlefield.iter().copied()
            .filter(|id| !self.is_phased_out(*id))
            .flat_map(|id| {
                let Some(controller) = self.controller_of_id(id) else { return Vec::new(); };
                let Some(characteristics) = self.current_characteristics_shared(id) else { return Vec::new(); };
                characteristics.static_abilities.iter().filter_map(|ability| {
                    if !ability.is_active(self, id) { return None; }
                    let (minimum, historic_only, story) = match ability.keyword_marker_mechanic() {
                        Some(ironsmith_core::KeywordMarkerMechanic::PermanentCountGrantsDesignation { minimum, historic_only, enduring_story, named_designation: None, .. }) => (minimum, historic_only, enduring_story),
                        _ if ability.id() == crate::static_abilities::StaticAbilityId::Ascend => (10, false, false),
                        _ if ability.id() == crate::static_abilities::StaticAbilityId::Storied => (3, true, true),
                        _ => return None,
                    };
                    (story == enduring_story).then_some((controller, minimum, historic_only))
                }).collect::<Vec<_>>()
            }).collect::<Vec<_>>();
        let recipients = grants.into_iter().filter_map(|(player, minimum, historic_only)| {
            if if enduring_story { self.has_enduring_story(player) } else { self.has_citys_blessing(player) } { return None; }
            let count = self.battlefield.iter().copied().filter(|id| {
                !self.is_phased_out(*id) && self.controller_of_id(*id) == Some(player)
                    && (!historic_only || self.current_card_types(*id).is_some_and(|t| t.contains(&crate::types::CardType::Artifact))
                        || self.current_has_supertype(*id, crate::types::Supertype::Legendary)
                        || self.current_subtypes(*id).is_some_and(|t| t.contains(&crate::types::Subtype::Saga)))
            }).count();
            (count >= minimum as usize).then_some(player)
        }).collect::<HashSet<_>>();
        for player in &recipients {
            if enduring_story { self.grant_enduring_story(*player); } else { self.grant_citys_blessing(*player); }
        }
        !recipients.is_empty()
    }

    fn grant_count_named_designations(&mut self) -> bool {
        // These lasting static rules can depend on tapped state even when
        // they have not yet awarded a designation and generated no effects.
        // Retaining their failed check across a local-only tap would skip
        // this evaluator through refresh_continuous_state's clean fast path.
        self.enter_derived_tap_reads();
        let granted = self.grant_count_named_designations_inner();
        self.exit_derived_tap_reads();
        granted
    }

    fn grant_count_named_designations_inner(&mut self) -> bool {
        let grants = self.battlefield.iter().copied().filter(|id| !self.is_phased_out(*id)).flat_map(|id| {
            let Some(controller) = self.controller_of_id(id) else { return Vec::new(); };
            let Some(characteristics) = self.current_characteristics_shared(id) else { return Vec::new(); };
            characteristics.static_abilities.iter().filter_map(|ability| {
                if !ability.is_active(self, id) { return None; }
                match ability.keyword_marker_mechanic()? {
                    ironsmith_core::KeywordMarkerMechanic::PermanentCountGrantsDesignation { minimum, historic_only, tapped_only, named_designation: Some(name), history_requirements, .. } => Some((controller, minimum, historic_only, tapped_only, name, history_requirements)),
                    _ => None,
                }
            }).collect::<Vec<_>>()
        }).collect::<Vec<_>>();
        let recipients = grants.into_iter().filter(|(player, minimum, historic_only, tapped_only, name, requirements)| {
            !self.has_player_designation(*player, name) && self.designation_history_requirements_met(*player, requirements) && self.battlefield.iter().copied().filter(|id| {
                !self.is_phased_out(*id) && self.controller_of_id(*id) == Some(*player)
                    && (!*tapped_only || self.is_tapped(*id))
                    && (!*historic_only || self.current_card_types(*id).is_some_and(|t| t.contains(&crate::types::CardType::Artifact))
                        || self.current_has_supertype(*id, crate::types::Supertype::Legendary)
                        || self.current_subtypes(*id).is_some_and(|t| t.contains(&crate::types::Subtype::Saga)))
            }).count() >= *minimum as usize
        }).map(|(player, _, _, _, name, _)| (player, name)).collect::<Vec<_>>();
        for (player, name) in &recipients { self.grant_player_designation(*player, name); }
        !recipients.is_empty()
    }

    pub fn designation_history_requirements_met(&self, player: PlayerId, requirements: &[ironsmith_core::DesignationHistoryRequirement]) -> bool {
        use ironsmith_core::DesignationHistoryRequirement as R;
        requirements.iter().all(|requirement| match requirement {
            R::Attacked => self.turn_store.turn_history.creatures_attacked_by_player_this_turn.get(&player).is_some_and(|ids| !ids.is_empty()),
            R::ActivatedAbility { nonmana_only } => self.turn_store.turn_history.event_records.iter()
                .chain(self.turn_store.turn_history.staged_event_records.iter())
                .filter_map(|record| record.event.downcast::<crate::events::spells::AbilityActivatedEvent>())
                .any(|event| event.activator == player && (!*nonmana_only || !event.is_mana_ability)),
            R::CastSpellMatchingTypes(types) => self.turn_store.turn_history.event_records.iter()
                .chain(self.turn_store.turn_history.staged_event_records.iter())
                .filter_map(|record| record.event.downcast::<crate::events::spells::SpellCastEvent>())
                .any(|event| event.caster == player && event.snapshot.as_ref().is_some_and(|snapshot| types.is_empty() || types.iter().any(|ty| snapshot.card_types.contains(ty)))),
        })
    }

    pub fn has_player_designation(&self, player: PlayerId, name: &str) -> bool {
        self.auxiliary_tracking.named_player_designations.get(&player).is_some_and(|names| names.contains(name))
    }

    pub fn grant_player_designation(&mut self, player: PlayerId, name: &str) -> bool {
        let granted = self.auxiliary_tracking_mut().named_player_designations.entry(player).or_default().insert(name.to_string());
        if granted { self.mark_continuous_state_dirty(); }
        granted
    }

    fn grant_enduring_stories_from_permanent_storied(&mut self) -> bool {
        self.grant_count_designations(true)
    }

    fn grant_citys_blessings_from_permanent_ascend(&mut self) -> bool {
        self.grant_count_designations(false)
    }

    pub fn library_top_revision(&self, player: PlayerId) -> u64 {
        self.effect_store
            .library_top_revisions
            .get(&player)
            .copied()
            .unwrap_or(0)
    }

    pub(super) fn bump_library_top_revision(&mut self, player: PlayerId) {
        let revision = self
            .effect_store
            .library_top_revisions
            .entry(player)
            .or_insert(0);
        *revision = revision.saturating_add(1);
        self.mark_continuous_state_dirty();
    }

    /// Check if a player may spend mana as though it were mana of any color.
    ///
    /// If `source` is provided, this also checks for source-specific activation permissions.
    pub fn can_spend_mana_as_any_color(&self, payer: PlayerId, source: Option<ObjectId>) -> bool {
        self.effect_store
            .mana_spend_effects
            .permissions
            .iter()
            .any(|permission| {
                permission.allows(self, payer, source)
                    && permission.permission.any_color_mana_symbol.is_none()
                    && permission.permission.mode.allows_any_color()
            })
    }

    pub fn mana_spend_policy(
        &self,
        payer: PlayerId,
        source: Option<ObjectId>,
    ) -> crate::player::ManaSpendPolicy {
        self.mana_spend_policy_for_selection(payer, source, false, None)
    }

    pub(crate) fn mana_spend_policy_for_selection(
        &self,
        payer: PlayerId,
        source: Option<ObjectId>,
        exact: bool,
        selection: Option<&crate::grant_registry::GrantPermissionIdentity>,
    ) -> crate::player::ManaSpendPolicy {
        self.mana_spend_policy_for_selection_and_reason(payer, source, exact, selection, None)
    }

    /// The spend policy for a payment whose reason is known: ability-kind
    /// permissions ("to pay the activation costs of equip abilities") apply
    /// only when the reason names that kind of activation.
    pub(crate) fn mana_spend_policy_with_reason(
        &self,
        payer: PlayerId,
        source: Option<ObjectId>,
        reason: crate::costs::PaymentReason,
    ) -> crate::player::ManaSpendPolicy {
        self.mana_spend_policy_for_selection_and_reason(payer, source, false, None, Some(reason))
    }

    fn mana_spend_policy_for_selection_and_reason(
        &self,
        payer: PlayerId,
        source: Option<ObjectId>,
        exact: bool,
        selection: Option<&crate::grant_registry::GrantPermissionIdentity>,
        reason: Option<crate::costs::PaymentReason>,
    ) -> crate::player::ManaSpendPolicy {
        let mut policy = crate::player::ManaSpendPolicy::default();
        for permission in &self.effect_store.mana_spend_effects.permissions {
            if exact
                && permission
                    .play_permission_identities
                    .as_ref()
                    .is_some_and(|identities| {
                        selection.is_none_or(|selection| !identities.contains(selection))
                    })
            {
                continue;
            }
            if !permission.allows_for_reason(self, payer, source, reason) {
                continue;
            }
            if let Some((symbol, as_symbol)) = permission.permission.mana_symbol_as {
                policy.add_symbol_as_symbol(symbol, as_symbol);
            } else if let Some(symbol) = permission.permission.any_color_mana_symbol {
                policy.add_symbol_as_any_color(symbol);
            } else {
                policy.allow_mode(permission.permission.mode);
            }
            policy.other_mana_only_as_colorless |=
                permission.permission.other_mana_only_as_colorless;
        }
        policy
    }

    /// Casting-only conversion belongs to the frozen selected permission,
    /// never to an unrelated payment made by the same spell/source object.
    pub fn mana_spend_policy_for_cast(
        &self,
        payer: PlayerId,
        source: Option<ObjectId>,
    ) -> crate::player::ManaSpendPolicy {
        match self.try_mana_spend_policy_for_cast(payer, source) {
            Ok(policy) => policy,
            Err(error) => {
                self.record_token_resource_failure(&error);
                self.mana_spend_policy_for_selection(payer, source, true, None)
            }
        }
    }

    pub fn try_mana_spend_policy_for_cast(
        &self,
        payer: PlayerId,
        source: Option<ObjectId>,
    ) -> Result<crate::player::ManaSpendPolicy, crate::effects::ExecutionError> {
        let Some(object) = source
            .and_then(|source| self.object(source))
            .filter(|object| object.zone == Zone::Stack)
        else {
            return Ok(self.mana_spend_policy(payer, source));
        };
        let mut policy = if let Some(receipt) = object.cast_play_permission.as_deref() {
            self.mana_spend_policy_for_selection(
                payer,
                source,
                true,
                (receipt.player == payer).then_some(&receipt.identity),
            )
        } else {
            self.mana_spend_policy(payer, source)
        };
        if let Some(receipt) = object.cast_play_permission.as_deref() {
            let complete = receipt
                .origin_method
                .as_deref()
                .is_some_and(|origin| match origin {
                    crate::alternative_cast::CastingMethod::PlayFrom { source, zone, .. }
                    | crate::alternative_cast::CastingMethod::SplitOtherHalfPlayFrom {
                        source,
                        zone,
                        ..
                    }
                    | crate::alternative_cast::CastingMethod::FaceDownPlayFrom { source, zone } => {
                        *source == receipt.source && *zone == receipt.zone
                    }
                    _ => false,
                })
                && object.cast_grant_usage_identity.as_deref() == Some(&receipt.identity)
                && object.cast_play_from_constraints.as_deref().is_some_and(
                    |(source, zone, constraints)| {
                        *source == receipt.source
                            && *zone == receipt.zone
                            && *constraints == receipt.constraints
                    },
                )
                && self
                    .cast_origin_snapshot(object.id)
                    .is_some_and(|snapshot| {
                        snapshot.object_id == receipt.origin && snapshot.zone == receipt.zone
                    });
            if !complete {
                return Err(crate::effects::ExecutionError::IncompleteEvidence(
                    "permission-local casting mana lost its frozen authority".into(),
                ));
            }
            if receipt.player == payer {
                policy.allow_mode(receipt.constraints.cast_mana_spend_mode);
            }
        } else if object
            .cast_play_from_constraints
            .as_deref()
            .is_some_and(|(_, _, constraints)| !constraints.cast_mana_spend_mode.is_normal())
        {
            return Err(crate::effects::ExecutionError::IncompleteEvidence(
                "permission-local casting mana has no selected-permission receipt".into(),
            ));
        }
        Ok(policy)
    }

    pub fn try_mana_spend_policy_for_reason(
        &self,
        payer: PlayerId,
        source: Option<ObjectId>,
        reason: crate::costs::PaymentReason,
    ) -> Result<crate::player::ManaSpendPolicy, crate::effects::ExecutionError> {
        if reason == crate::costs::PaymentReason::CastSpell {
            self.try_mana_spend_policy_for_cast(payer, source)
        } else {
            Ok(self.mana_spend_policy_with_reason(payer, source, reason))
        }
    }

    pub fn mana_spend_policy_for_reason(
        &self,
        payer: PlayerId,
        source: Option<ObjectId>,
        reason: crate::costs::PaymentReason,
    ) -> crate::player::ManaSpendPolicy {
        if reason == crate::costs::PaymentReason::CastSpell {
            self.mana_spend_policy_for_cast(payer, source)
        } else {
            self.mana_spend_policy_with_reason(payer, source, reason)
        }
    }

    pub fn can_spend_mana_as_any_color_from_mana_source(
        &self,
        payer: PlayerId,
        payment_source: Option<ObjectId>,
        mana_source: ObjectId,
    ) -> bool {
        self.effect_store
            .mana_spend_effects
            .permissions
            .iter()
            .any(|permission| {
                // Only a full any-color conversion widens a whole source.
                // Single-symbol conversions ("colorless mana as though it were
                // mana of any color", CR 609.4b), symbol-as-symbol, Celestial
                // Dawn-style colorless-only and minimum-color waivers are
                // already folded into the base spend policy per symbol.
                permission.permission.mode.allows_any_color()
                    && permission.permission.any_color_mana_symbol.is_none()
                    && permission.permission.mana_symbol_as.is_none()
                    && permission.allows_for_mana_source(self, payer, payment_source, mana_source)
            })
    }

    pub fn has_source_filtered_mana_spend_permission(
        &self,
        payer: PlayerId,
        payment_source: Option<ObjectId>,
    ) -> bool {
        self.effect_store
            .mana_spend_effects
            .permissions
            .iter()
            .any(|permission| {
                permission.allows_with_source_filtered_mana(self, payer, payment_source)
            })
    }

    /// A copied card can be cast. A copy placed directly on the stack has
    /// no caster, even if its casting method was copied from a cast spell.
    pub(crate) fn stack_cast(&self, object: &Object) -> Option<(PlayerId, Zone)> {
        if object.zone != Zone::Stack { return None; }
        object.optional_costs_paid.cast_origin
            .map(|cast| (cast.caster, cast.zone))
            .or_else(|| self.turn_store.turn_history.spell_cast_event_this_turn(object.id)
                .map(|event| (event.caster, event.from_zone)))
            .or_else(|| self.cast_origin_snapshot(object.id)
                .map(|origin| (object.initial_controller, origin.zone)))
    }

    pub fn cast_origin_snapshot(&self, stack_id: ObjectId) -> Option<&ObjectSnapshot> {
        self.exile_tracking.cast_origin_snapshots.get(&stack_id)
    }

    /// Commit the original incarnation only after every casting cost was paid.
    /// Proposal snapshots alone must not expire a land's usable mana ability.
    pub(crate) fn record_completed_cast_origin(&mut self, stack_id: ObjectId, from_zone: Zone) {
        let Some(origin) = self
            .cast_origin_snapshot(stack_id)
            .filter(|origin| origin.zone == from_zone)
            .map(|origin| origin.object_id)
        else {
            return;
        };
        self.exile_tracking_mut()
            .completed_cast_origins
            .insert(origin, from_zone);
        self.mark_continuous_state_dirty();
    }

    pub fn object_completed_cast_from(&self, original: ObjectId, from_zone: Zone) -> bool {
        self.exile_tracking.completed_cast_origins.get(&original) == Some(&from_zone)
    }

    pub fn completed_cast_origins(&self) -> Vec<(ObjectId, Zone)> {
        let mut origins = self
            .exile_tracking
            .completed_cast_origins
            .iter()
            .map(|(&object, &zone)| (object, zone))
            .collect::<Vec<_>>();
        origins.sort_by_key(|(object, _)| *object);
        origins
    }

    pub fn restore_completed_cast_origins(
        &mut self,
        origins: impl IntoIterator<Item = (ObjectId, Zone)>,
    ) {
        self.exile_tracking_mut().completed_cast_origins = origins.into_iter().collect();
        self.mark_continuous_state_dirty();
    }

    pub fn set_cast_origin_snapshot(&mut self, stack_id: ObjectId, snapshot: ObjectSnapshot) {
        self.exile_tracking_mut()
            .cast_origin_snapshots
            .insert(stack_id, snapshot);
    }

    pub(crate) fn with_active_battlefield_static_abilities<T>(
        &self,
        f: impl FnMut(ObjectId, PlayerId, &crate::static_abilities::StaticAbility) -> Option<T>,
    ) -> Option<T> {
        // The shared snapshot, not a copy: on a clean state it is the same
        // allocation the characteristics cache was built from, which lets each
        // permanent's lookup below hit that cache instead of rerunning layers.
        let all_effects = self.all_continuous_effects_arc();
        self.with_active_battlefield_static_abilities_with_effects(&all_effects, f)
    }

    fn with_active_battlefield_static_abilities_with_effects<T>(
        &self,
        all_effects: &[ContinuousEffect],
        mut f: impl FnMut(ObjectId, PlayerId, &crate::static_abilities::StaticAbility) -> Option<T>,
    ) -> Option<T> {
        for &perm_id in &self.battlefield {
            let Some(object) = self.object(perm_id) else {
                continue;
            };
            // Asked once per permanent by permission checks that every legal-
            // action query makes; an uncached read reruns the layer system for
            // each permanent, every query.
            let static_abilities = match self.cached_characteristics_for_effects(perm_id, all_effects) {
                Some(cached) => cached.static_abilities.clone(),
                // On a dirty state this shares the state's one memoized board
                // pass; reading each permanent on its own ran a pass apiece,
                // for every payment node that asked.
                None => self
                    .calculated_characteristics_for_capture(perm_id, all_effects)
                    .map(|chars| chars.static_abilities)
                    .unwrap_or_default(),
            };
            for static_ability in static_abilities {
                if !static_ability.is_active(self, perm_id) {
                    continue;
                }
                if let Some(result) = f(perm_id, self.controller_of(object), &static_ability) {
                    return Some(result);
                }
            }
        }
        None
    }

    /// Mana symbols `payer` may pay with life (K'rrik, Son of Yawgmoth),
    /// from every active permission they control.
    pub fn player_mana_life_payments(
        &self,
        payer: PlayerId,
        _source: Option<ObjectId>,
    ) -> crate::mana::ManaLifePayments {
        if crate::continuous::characteristic_memo_context(self).is_some() {
            return crate::decision::root_mana_life_payments(self, payer, || {
                let mut payments = crate::mana::ManaLifePayments::NONE;
                self.with_active_battlefield_static_abilities(|_, controller, ability| {
                    if controller == payer
                        && let Some((symbol, life)) = ability.mana_life_payment()
                    {
                        payments.grant(symbol, life);
                    }
                    None::<()>
                });
                payments
            });
        }
        let key = self.dirty_state_key();
        let cursor = self.changes.cursor();
        if let Some((mk, mc, entries)) = self.runtime_cache.mana_life_payments_memo.borrow().as_ref()
            && *mk == key
            && *mc == cursor
            && let Some((_, payments)) = entries.iter().find(|(p, _)| *p == payer)
        {
            return *payments;
        }
        let marker = crate::continuous::provisional_condition_marker();
        let payments = crate::decision::root_mana_life_payments(self, payer, || {
            let mut payments = crate::mana::ManaLifePayments::NONE;
            self.with_active_battlefield_static_abilities(|_, controller, ability| {
                if controller == payer
                    && let Some((symbol, life)) = ability.mana_life_payment()
                {
                    payments.grant(symbol, life);
                }
                None::<()>
            });
            payments
        });
        if !crate::continuous::computed_provisionally(marker)
            && self.dirty_state_key() == key
            && self.changes.cursor() == cursor
        {
            let mut slot = self.runtime_cache.mana_life_payments_memo.borrow_mut();
            match slot.as_mut() {
                Some((mk, mc, entries)) if *mk == key && *mc == cursor => {
                    if entries.iter().all(|(p, _)| *p != payer) {
                        Arc::make_mut(entries).push((payer, payments));
                    }
                }
                _ => {
                    *slot = Some((key, cursor, Arc::new(vec![(payer, payments)])));
                }
            }
        }
        payments
    }

    /// [`Self::player_mana_life_payments`] for one payment, empty when the
    /// payer can't pay life for it.
    pub fn player_mana_life_payments_for_reason(
        &self,
        payer: PlayerId,
        source: Option<ObjectId>,
        reason: crate::costs::PaymentReason,
    ) -> crate::mana::ManaLifePayments {
        if self.player_cant_pay_life_for_payment_reason(payer, reason) {
            return crate::mana::ManaLifePayments::NONE;
        }
        self.player_mana_life_payments(payer, source)
    }

    /// [`Self::player_mana_life_payments_for_reason`] limited to the symbols
    /// `cost` names; a cost without such a symbol skips the permission scan.
    pub fn player_mana_life_payments_for_cost(
        &self,
        payer: PlayerId,
        source: Option<ObjectId>,
        reason: crate::costs::PaymentReason,
        cost: &crate::mana::ManaCost,
    ) -> crate::mana::ManaLifePayments {
        if !crate::mana::ManaLifePayments::cost_may_use(cost) {
            return crate::mana::ManaLifePayments::NONE;
        }
        self.player_mana_life_payments_for_reason(payer, source, reason)
            .restricted_to(cost)
    }

    pub fn minimum_total_spell_mana_payment(&self) -> Option<u32> {
        DerivedGameView::new(self).minimum_total_spell_mana_payment()
    }

    fn scoped_cast_or_activate_payment_restrictions(&self) -> Option<Vec<crate::game_state::ScopedCastOrActivatePaymentRestriction>> {
        if self.continuous_state_is_clean() {
            return Some(self.effect_store.cant_effects.cast_or_activate_payment_restrictions.clone());
        }
        if self.effect_store.cant_effects.cast_or_activate_payment_restrictions.is_empty()
            && !self.may_have_cast_or_activate_payment_restriction() { return Some(Vec::new()); }
        let mut refreshed = self.clone();
        refreshed.refresh_continuous_state().ok()?;
        Some(refreshed.effect_store.cant_effects.cast_or_activate_payment_restrictions.clone())
    }

    /// Matching object characteristics are read now, not from the selected cost's printed types.
    pub fn player_cant_sacrifice_object_to_cast_or_activate(&self, player: PlayerId, object: ObjectId) -> bool {
        if self.player_cant_sacrifice_nonland_to_cast_or_activate(player)
            && !self.current_has_card_type(object, crate::types::CardType::Land) { return true; }
        let Some(rules) = self.scoped_cast_or_activate_payment_restrictions() else { return true; };
        let Some(subject) = self.object(object) else { return true; };
        rules.iter().any(|rule| rule.payer == player && rule.sacrifice.as_ref().is_some_and(|filter| {
            let context = self.filter_context_for(rule.controller, rule.source)
                .with_iterated_player(rule.iterated_player).with_tagged_objects(&rule.tagged_objects);
            filter.matches(subject, &context, self)
        }))
    }

    /// Whether a life-payment prohibition on casting/activating also covers
    /// mana abilities: every one does except "to activate abilities that
    /// aren't mana abilities" (Karn's Sylex).
    pub fn player_cant_pay_life_for_mana_abilities(&self, player: PlayerId) -> bool {
        if self.scoped_cast_or_activate_payment_restrictions().is_none_or(|rules| {
            rules.iter().any(|rule| {
                rule.payer == player && rule.pay_life && !rule.exempt_mana_abilities
            })
        }) {
            return true;
        }
        if self.player(player).is_none() || !self.may_have_cast_or_activate_payment_restriction() {
            return false;
        }
        self.with_active_battlefield_static_abilities(|source, controller, ability| {
            if !self.player_is_within_source_range(controller, player, Some(source)) { return None; }
            ability
                .forbids_paying_life_for_cast_or_activate()
                .then_some(true)
        })
        .unwrap_or(false)
    }

    /// Whether `player` can't pay life for a payment of this kind (casting,
    /// activating, and, unless exempt, mana abilities).
    pub fn player_cant_pay_life_for_payment_reason(
        &self,
        player: PlayerId,
        reason: crate::costs::PaymentReason,
    ) -> bool {
        reason.is_cast_or_ability_payment()
            && self.player_cant_pay_life_to_cast_or_activate(player)
            && (!reason.is_mana_ability() || self.player_cant_pay_life_for_mana_abilities(player))
    }

    pub fn player_cant_pay_life_to_cast_or_activate(&self, player: PlayerId) -> bool {
        if self.scoped_cast_or_activate_payment_restrictions().is_none_or(|rules| rules.iter().any(|rule| rule.payer == player && rule.pay_life)) { return true; }
        if self.player(player).is_none() || !self.may_have_cast_or_activate_payment_restriction() {
            return false;
        }
        self.with_active_battlefield_static_abilities(|source, controller, ability| {
            if !self.player_is_within_source_range(controller, player, Some(source)) { return None; }
            ability
                .forbids_paying_life_for_cast_or_activate()
                .then_some(true)
        })
        .unwrap_or(false)
    }

    pub(crate) fn player_cant_pay_life_to_cast_or_activate_with_effects(
        &self,
        player: PlayerId,
        all_effects: &[ContinuousEffect],
    ) -> bool {
        if self.player(player).is_none()
            || !self.may_have_cast_or_activate_payment_restriction_with_effects(all_effects)
        {
            return false;
        }
        self.with_active_battlefield_static_abilities_with_effects(all_effects, |source, controller, ability| {
            if !self.player_is_within_source_range(controller, player, Some(source)) { return None; }
            let scoped = ability.rule_restriction_parts().is_some_and(|(restriction, _, _)| {
                matches!(restriction, crate::effect::Restriction::CastOrActivatePayments { player: filter, pay_life: true, .. }
                    if filter.matches_player(player, &self.filter_context_for(controller, Some(source))))
            });
            (ability.forbids_paying_life_for_cast_or_activate() || scoped).then_some(true)
        })
        .unwrap_or(false)
    }

    pub fn player_cant_sacrifice_nonland_to_cast_or_activate(&self, player: PlayerId) -> bool {
        if self.player(player).is_none() || !self.may_have_cast_or_activate_payment_restriction() {
            return false;
        }
        self.with_active_battlefield_static_abilities(|source, controller, ability| {
            if !self.player_is_within_source_range(controller, player, Some(source)) { return None; }
            ability
                .forbids_sacrificing_nonland_for_cast_or_activate()
                .then_some(true)
        })
        .unwrap_or(false)
    }

    fn may_have_cast_or_activate_payment_restriction(&self) -> bool {
        let cache_key = PaymentRestrictionPresenceCache {
            mutation_revision: self.mutation_revision,
            effect_revision: self.effect_store.continuous_effects.revision(),
            turn_number: self.turn.turn_number,
            active_player: self.turn.active_player,
            phase: self.turn.phase,
            step: self.turn.step,
            may_have_restriction: false,
        };
        if let Some(cached) = self.runtime_cache.payment_restriction_presence.get()
            && cached.mutation_revision == cache_key.mutation_revision
            && cached.effect_revision == cache_key.effect_revision
            && cached.turn_number == cache_key.turn_number
            && cached.active_player == cache_key.active_player
            && cached.phase == cache_key.phase
            && cached.step == cache_key.step
        {
            return cached.may_have_restriction;
        }

        let all_effects = if self.continuous_state_is_clean() {
            self.cached_continuous_effects_snapshot_arc()
        } else {
            Arc::new(self.all_continuous_effects())
        };
        let may_have_restriction =
            self.may_have_cast_or_activate_payment_restriction_with_effects(&all_effects);
        self.runtime_cache.payment_restriction_presence.set(Some(
            PaymentRestrictionPresenceCache {
                may_have_restriction,
                ..cache_key
            },
        ));
        may_have_restriction
    }

    fn may_have_cast_or_activate_payment_restriction_with_effects(
        &self,
        all_effects: &[ContinuousEffect],
    ) -> bool {
        let effects_may_introduce_restriction = all_effects.iter().any(|effect| {
            Self::modification_may_introduce_payment_restriction(&effect.modification)
        });
        let printed_or_granted_restriction = self.battlefield.iter().copied().any(|object_id| {
            let Some(object) = self.object(object_id) else {
                return false;
            };
            object.abilities.iter().any(|ability| {
                ability.functions_in(&object.zone)
                    && matches!(&ability.kind, AbilityKind::Static(static_ability)
                        if Self::is_cast_or_activate_payment_restriction(static_ability))
            }) || object
                .level_granted_abilities()
                .iter()
                .any(Self::is_cast_or_activate_payment_restriction)
                || object
                    .temporary_static_ability_grants
                    .iter()
                    .filter(|grant| !grant.is_expired(self.turn.turn_number))
                    .filter_map(|grant| grant.materialize())
                    .any(|ability| Self::is_cast_or_activate_payment_restriction(&ability))
        });
        effects_may_introduce_restriction || printed_or_granted_restriction
    }

    fn modification_may_introduce_payment_restriction(modification: &Modification) -> bool {
        match modification {
            Modification::Restriction(_) => true,
            Modification::CopyOf { .. } | Modification::MergeComponent { .. }
            | Modification::ChangeText { .. }
            | Modification::RewriteText(_)
            | Modification::SetTextBox(_) => true,
            Modification::AddAbility(static_ability) => {
                Self::is_cast_or_activate_payment_restriction(static_ability)
            }
            Modification::AddAbilityGeneric(ability) => {
                Self::ability_is_cast_or_activate_payment_restriction(ability)
            }
            Modification::SetAbilities(abilities) => abilities
                .iter()
                .any(Self::ability_is_cast_or_activate_payment_restriction),
            _ => false,
        }
    }

    fn ability_is_cast_or_activate_payment_restriction(ability: &crate::ability::Ability) -> bool {
        matches!(&ability.kind, AbilityKind::Static(static_ability)
            if Self::is_cast_or_activate_payment_restriction(static_ability))
    }

    fn is_cast_or_activate_payment_restriction(
        ability: &crate::static_abilities::StaticAbility,
    ) -> bool {
        ability.forbids_paying_life_for_cast_or_activate()
            || ability.forbids_sacrificing_nonland_for_cast_or_activate()
            || ability.rule_restriction_parts().is_some_and(|(restriction, _, _)| matches!(restriction, crate::effect::Restriction::CastOrActivatePayments { .. }))
    }

    /// Return the active non-layered battlefield abilities that can make
    /// another permanent enter as a copy.
    ///
    /// `None` is a deliberate fallback signal: at least one continuous effect
    /// can introduce or remove such an ability, so the caller must inspect
    /// fully calculated characteristics. `Some` is safe to use directly and
    /// is cached by every revision that can alter ability presence/activity.
    pub(crate) fn sparse_enter_as_copy_source_abilities(
        &self,
    ) -> Option<Arc<Vec<(ObjectId, crate::continuous::AbilityOrigin, StaticAbility)>>> {
        let cache_key = EnterAsCopySourceCache {
            mutation_revision: self.mutation_revision,
            effect_revision: self.effect_store.continuous_effects.revision(),
            zone_revision: self.zone_revisions.battlefield,
            continuous_context_revision: self.continuous_context_revision(),
            turn_number: self.turn.turn_number,
            active_player: self.turn.active_player,
            phase: self.turn.phase,
            step: self.turn.step,
            sparse_candidates: None,
        };
        if let Some(cached) = self.runtime_cache.enter_as_copy_sources.borrow().as_ref()
            && cached.mutation_revision == cache_key.mutation_revision
            && cached.effect_revision == cache_key.effect_revision
            && cached.zone_revision == cache_key.zone_revision
            && cached.continuous_context_revision == cache_key.continuous_context_revision
            && cached.turn_number == cache_key.turn_number
            && cached.active_player == cache_key.active_player
            && cached.phase == cache_key.phase
            && cached.step == cache_key.step
        {
            return cached.sparse_candidates.clone();
        }

        let all_effects = if self.continuous_state_is_clean() {
            self.cached_continuous_effects_snapshot_arc()
        } else {
            Arc::new(self.all_continuous_effects())
        };
        let requires_layered_fallback = all_effects.iter().any(|effect| {
            Self::modification_may_change_enter_as_copy_presence(&effect.modification)
        });

        // Without an enter-as-copy static anywhere (summary), the scan below
        // finds no candidate.
        let any_copy_static = !requires_layered_fallback && self.board_static_summary().enter_as_copy;
        let sparse_candidates = (!requires_layered_fallback).then(|| {
            let mut candidates = Vec::new();
            for &object_id in self.battlefield.iter().filter(|_| any_copy_static) {
                let Some(object) = self.object(object_id) else {
                    continue;
                };
                let abilities = crate::continuous::unmodified_ability_occurrences(
                    object,
                    self.turn.turn_number,
                );
                for (index, ability) in abilities.iter().enumerate() {
                    let AbilityKind::Static(static_ability) = &ability.kind else {
                        continue;
                    };
                    if ability.functions_in(&object.zone)
                        && static_ability.enter_as_copy_as_enters().is_some()
                        && static_ability.is_active(self, object_id)
                    {
                        let origin = abilities
                            .origin(index)
                            .expect("unmodified ability and occurrence remain paired")
                            .clone();
                        candidates.push((object_id, origin, static_ability.clone()));
                    }
                }
            }
            Arc::new(candidates)
        });

        *self.runtime_cache.enter_as_copy_sources.borrow_mut() = Some(EnterAsCopySourceCache {
            sparse_candidates: sparse_candidates.clone(),
            ..cache_key
        });
        sparse_candidates
    }

    fn modification_may_change_enter_as_copy_presence(modification: &Modification) -> bool {
        match modification {
            // Copied static occurrences may include conditional as-enters/copy
            // rules from live donors; the unmodified source scan cannot see them.
            Modification::CopyStaticAbilityVariants { .. } => true,
            Modification::CopyOf { .. } | Modification::MergeComponent { .. }
            | Modification::ChangeText { .. }
            | Modification::RewriteText(_)
            // A fragment subset selects a complete precompiled rules graph.
            // It can add or remove the abilities this fast path scans for.
            | Modification::RemoveOptionalTextFragments(_)
            | Modification::SetTextBox(_)
            | Modification::SetAbilities(_)
            | Modification::RemoveAllAbilities
            | Modification::RemoveLandRulesTextAbilities
            | Modification::RemoveAllAbilitiesExceptMana
            | Modification::RemoveStaticAbilityFamily(_) => true,
            Modification::AddAbility(static_ability)
            | Modification::RemoveAbility(static_ability) => {
                Self::static_ability_may_provide_enter_as_copy(static_ability)
            }
            Modification::AddAbilityGeneric(ability)
            | Modification::RemoveAbilityGeneric { ability, .. } => matches!(
                &ability.kind,
                AbilityKind::Static(static_ability)
                    if Self::static_ability_may_provide_enter_as_copy(static_ability)
            ),
            Modification::ChangeController(_)
            | Modification::ChangeControllerToEffectController
            | Modification::SetName(_)
            | Modification::InsertNameWords { .. }
            | Modification::AddCardTypes(_)
            | Modification::RemoveCardTypes(_)
            | Modification::SetCardTypes(_)
            | Modification::SetCreatureTypesFrom { .. }
            | Modification::AddSubtypes(_)
            | Modification::AddAllSubtypesOfFamily(_)
            | Modification::RemoveSubtypes(_)
            | Modification::RemoveAllSubtypesOfFamily(_)
            | Modification::SetSubtypes(_)
            | Modification::SetAuraAttachmentFilter(_)
            | Modification::AddSupertypes(_)
            | Modification::RemoveSupertypes(_)
            | Modification::RemoveAllCreatureTypes
            | Modification::AddColors(_)
            | Modification::RemoveColors(_)
            | Modification::SetColors(_)
            | Modification::MakeColorless
            | Modification::CopyActivatedAbilities { .. }
            | Modification::CopyTriggeredAbilities { .. }
            | Modification::AddCombatDamageDrawAbility
            | Modification::Restriction(_)
            | Modification::SetPower { .. }
            | Modification::SetToughness { .. }
            | Modification::SetPowerToughness { .. }
            | Modification::ModifyPower(_)
            | Modification::ModifyToughness(_)
            | Modification::ModifyPowerToughness { .. }
            | Modification::ModifyPowerToughnessValue { .. }
            | Modification::ModifyPowerToughnessByCreatureTypes { .. }
            | Modification::ModifyPowerToughnessByColorCount { .. }
            | Modification::SwitchPowerToughness => false,
        }
    }

    fn static_ability_may_provide_enter_as_copy(static_ability: &StaticAbility) -> bool {
        static_ability.enter_as_copy_as_enters().is_some()
            || static_ability.level_abilities().is_some_and(|levels| {
                levels.iter().any(|tier| {
                    tier.abilities
                        .iter()
                        .any(Self::static_ability_may_provide_enter_as_copy)
                })
            })
    }

    pub fn player_skips_upkeep_step(&self, player: PlayerId) -> bool {
        if !self.may_have_player_skips_upkeep_static_ability() {
            return false;
        }
        self.with_active_battlefield_static_abilities(|source, controller, ability| {
            ability
                .skips_upkeep_for_player(self, source, controller, player)
                .then_some(true)
        })
        .unwrap_or(false)
            && self.player(player).is_some()
    }

    /// Whether an active battlefield static ability makes this player skip
    /// their draw step. Unlike one-shot skip effects, this is derived from the
    /// source's current controller and ends as soon as the source leaves.
    pub fn player_skips_draw_step(&self, player: PlayerId) -> bool {
        if self.turn_store.skip_current_turn_draw_step.contains(&player) {
            return true;
        }
        self.with_active_battlefield_static_abilities(|source, controller, ability| {
            ability
                .skips_draw_step_for_player(self, source, controller, player)
                .then_some(true)
        })
        .unwrap_or(false)
            && self.player(player).is_some()
    }

    /// Whether an active battlefield static ability makes this player skip
    /// their untap step (CR 502, Stasis).
    pub fn player_skips_untap_step(&self, player: PlayerId) -> bool {
        self.with_active_battlefield_static_abilities(|source, controller, ability| {
            ability
                .skips_untap_step_for_player(self, source, controller, player)
                .then_some(true)
        })
        .unwrap_or(false)
            && self.player(player).is_some()
    }

    /// Whether an active battlefield static ability replaces this player's
    /// next extra turn with skipping that turn. The query is evaluated when
    /// the queued turn would begin, so removing the source restores later
    /// extra turns immediately.
    pub fn player_skips_extra_turn(&self, player: PlayerId) -> bool {
        self.with_active_battlefield_static_abilities(|source, controller, ability| {
            ability
                .skips_extra_turn_for_player(self, source, controller, player)
                .then_some(true)
        })
        .unwrap_or(false)
            && self.player(player).is_some()
    }

    /// CR 614.10 (Time Vault): a tapped permanent `player` controls whose
    /// static ability lets them skip a turn they would begin, excluding the
    /// sources already declined at this turn boundary.
    pub fn turn_begin_skip_offer(&self, player: PlayerId) -> Option<ObjectId> {
        let declined = &self.turn_store.turn_begin_skip_declined;
        self.with_active_battlefield_static_abilities(|source, controller, ability| {
            (controller == player
                && ability.id()
                    == crate::static_abilities::StaticAbilityId::MaySkipTurnWhileSourceTappedThenUntap
                && self.is_tapped(source)
                && !declined.contains(&source))
            .then_some(source)
        })
    }

    /// CR 614.10 (Fasting): a permanent `player` controls whose static
    /// ability lets them skip the draw step they would begin, with the
    /// program to run if they do. Sources already declined at this draw step
    /// are excluded.
    pub fn draw_step_skip_offer(
        &self,
        player: PlayerId,
    ) -> Option<(ObjectId, Vec<crate::effect::Effect>)> {
        let declined = &self.turn_store.draw_step_skip_declined;
        self.with_active_battlefield_static_abilities(|source, controller, ability| {
            if controller != player
                || ability.id()
                    != crate::static_abilities::StaticAbilityId::MaySkipDrawStepWithFollowup
                || declined.contains(&source)
            {
                return None;
            }
            match &ability.compiled_model()?.payload {
                ironsmith_core::StaticAbilityPayload::MaySkipDrawStepWithFollowup {
                    if_you_do,
                    ..
                } => Some((source, if_you_do.clone())),
                _ => None,
            }
        })
    }

    /// CR 702.170a (Fblthp, Lost on the Range): whether `player` controls an
    /// active permanent letting them plot nonland cards from the top of their
    /// library.
    pub fn player_may_plot_nonland_from_top_of_library(&self, player: PlayerId) -> bool {
        self.with_active_battlefield_static_abilities(|_, controller, ability| {
            (controller == player
                && ability.id()
                    == crate::static_abilities::StaticAbilityId::MayPlotNonlandCardsFromTopOfLibrary)
                .then_some(())
        })
        .is_some()
    }

    fn may_have_player_skips_upkeep_static_ability(&self) -> bool {
        use crate::ability::AbilityKind;
        use crate::static_abilities::StaticAbilityId;

        if self
            .cached_continuous_effects_snapshot()
            .iter()
            .any(|effect| {
                Self::modification_may_grant_static_ability_id(
                    &effect.modification,
                    StaticAbilityId::PlayersSkipUpkeep,
                )
            })
        {
            return true;
        }

        self.objects.values().any(|object| {
            if !matches!(object.zone, Zone::Battlefield | Zone::Stack) {
                return false;
            }
            object.abilities.iter().any(|ability| {
                ability.functions_in(&object.zone)
                    && matches!(&ability.kind, AbilityKind::Static(static_ability)
                        if static_ability.id() == StaticAbilityId::PlayersSkipUpkeep)
            })
        })
    }

    pub(crate) fn modification_may_grant_static_ability_id(
        modification: &Modification,
        ability_id: crate::static_abilities::StaticAbilityId,
    ) -> bool {
        Self::modification_may_grant_static_ability(modification, &|ability| {
            ability.id() == ability_id
        })
    }

    /// Whether some live continuous effect may give a permanent a static
    /// ability matching `matches` that its printed abilities lack. Copy and
    /// text effects count (they can bring any ability), so `false` proves a
    /// permanent's static abilities of that kind are exactly its printed ones.
    pub(crate) fn static_ability_may_be_granted(
        &self,
        matches: &dyn Fn(&crate::static_abilities::StaticAbility) -> bool,
    ) -> bool {
        self.all_continuous_effects_arc()
            .iter()
            .any(|effect| Self::modification_may_grant_static_ability(&effect.modification, matches))
    }

    /// `static_ability_may_be_granted` for a world about to change (an entry
    /// being prepared): a granter dormant now may switch on. Besides live
    /// effects, any functioning static that may emit continuous effects, and
    /// any level or temporary grant, counts as a possible granter. `false`
    /// proves no object will have a matching static beyond its printed ones.
    pub(crate) fn static_ability_may_be_granted_after_change(
        &self,
        matches: &dyn Fn(&crate::static_abilities::StaticAbility) -> bool,
    ) -> bool {
        let reaches = |ability: &crate::static_abilities::StaticAbility| {
            matches(ability) || ability.may_generate_continuous_effects()
        };
        // The summary's `may_emit` covers functioning emitting statics (and
        // emitting temporary grants, which `grant_holder` covers anyway).
        let summary = self.board_static_summary();
        summary.grant_holder || summary.may_emit || self.static_ability_may_be_granted(&reaches)
    }

    pub(crate) fn modification_may_grant_static_ability(
        modification: &Modification,
        matches: &dyn Fn(&crate::static_abilities::StaticAbility) -> bool,
    ) -> bool {
        match modification {
            Modification::CopyOf { .. } | Modification::MergeComponent { .. }
            | Modification::ChangeText { .. }
            | Modification::RewriteText(_)
            | Modification::SetTextBox(_)
            // Copies another object's static abilities / rewrites printed
            // text: either can bring any static ability along (fail-safe).
            | Modification::CopyStaticAbilityVariants { .. }
            | Modification::RemoveOptionalTextFragments(_) => true,
            Modification::AddAbility(static_ability) => matches(static_ability),
            Modification::AddAbilityGeneric(ability) => {
                Self::ability_may_grant_static_ability(ability, matches)
            }
            Modification::SetAbilities(abilities) => abilities
                .iter()
                .any(|ability| Self::ability_may_grant_static_ability(ability, matches)),
            // Restriction modifications materialize as static abilities in
            // calculated characteristics (see apply path in continuous.rs).
            Modification::Restriction(restriction) => matches(&restriction.ability()),
            _ => false,
        }
    }

    fn ability_may_grant_static_ability(
        ability: &crate::ability::Ability,
        matches: &dyn Fn(&crate::static_abilities::StaticAbility) -> bool,
    ) -> bool {
        matches!(&ability.kind, crate::ability::AbilityKind::Static(static_ability)
            if matches(static_ability))
    }

    fn object_is_land_for_cost_restrictions(&self, object_id: ObjectId) -> bool {
        let Some(object) = self.object(object_id) else {
            return false;
        };
        if object.zone == Zone::Battlefield {
            return self
                .calculated_characteristics(object_id)
                .is_some_and(|chars| chars.card_types.contains(&crate::types::CardType::Land));
        }
        object.card_types.contains(&crate::types::CardType::Land)
    }

    pub(crate) fn object_is_room_unlock_payment_source(&self, object_id: ObjectId) -> bool {
        self.room_has_locked_door(object_id)
    }

    pub(crate) fn room_has_locked_door(&self, object_id: ObjectId) -> bool {
        let Some(object) = self.object(object_id) else {
            return false;
        };
        if self.copied_room_halves(object_id).is_some() {
            return self.copied_room_unlocked_halves(object_id) != (true, true);
        }
        // Ordered cheapest-first. `current_has_subtype` reads calculated
        // characteristics, which is the expensive layered path whenever any
        // effect grants abilities board-wide, and this predicate is asked once
        // per controlled permanent while enumerating actions. The plain field
        // reads below reject every non-Room before that cost is paid.
        object.zone == Zone::Battlefield
            && object.linked_face_layout == LinkedFaceLayout::Split
            && !self
                .battlefield_flags
                .fully_unlocked_rooms
                .contains(&object_id)
            && (object.copied_face_values.as_deref().is_some_and(crate::continuous::copied_values_are_room)
                || self.linked_face_definition_by_name_or_id(object.other_face_name.as_deref(), object.other_face)
                    .is_some_and(|def| def.card.subtypes.contains(&crate::types::Subtype::Room)))
            && self.current_has_subtype(object_id, crate::types::Subtype::Room)
    }

    /// The current pair of doors supplied by a continuous copy effect.
    /// A printed Room can itself copy a different Room (CR 709.5).
    pub(crate) fn copied_room_halves(
        &self,
        object_id: ObjectId,
    ) -> Option<std::sync::Arc<crate::snapshot::CopiableValues>> {
        let object = self.object(object_id)?;
        if object.zone != Zone::Battlefield {
            return None;
        }
        // Cheap gate before the layered read: only a layer-1 copy effect
        // that may apply to this object can make it a Room.
        let store = &self.effect_store.continuous_effects;
        let may_copy_room = store.effects().iter().chain(store.static_ability_effects().iter()).any(|effect| {
            matches!(&effect.modification, crate::continuous::Modification::CopyOf { copiable_values, .. }
                if copiable_values.copy_face_layout == LinkedFaceLayout::Split
                    || effect.live_copy_source.is_some())
                && match &effect.applies_to {
                    crate::continuous::EffectTarget::Specific(id) => *id == object_id,
                    crate::continuous::EffectTarget::Source => effect.source == object_id,
                    _ => true,
                }
        });
        if !may_copy_room {
            return None;
        }
        let chars = self.calculated_characteristics_arc(object_id)?;
        if !chars.has_copy_overlay {
            return None;
        }
        let values = chars.copy_values.clone()?;
        crate::continuous::copied_values_are_room(&values).then_some(values)
    }

    /// The recipient's left and right designations, independent of the donor.
    pub(crate) fn copied_room_unlocked_halves(&self, object_id: ObjectId) -> (bool, bool) {
        if let Some(object) = self.object(object_id)
            && object.linked_face_layout == LinkedFaceLayout::Split
            && object.subtypes.contains(&crate::types::Subtype::Room)
        {
            if self.room_has_no_unlocked_door(object_id) {
                return (false, false);
            }
            if self.is_room_fully_unlocked(object_id) {
                return (true, true);
            }
            let right = object.room_current_half_is_right();
            return (!right, right);
        }
        let bits = self
            .battlefield_flags
            .copied_room_unlocked_halves
            .get(&object_id)
            .copied()
            .unwrap_or(0);
        (bits & 1 != 0, bits & 2 != 0)
    }

    /// Give or remove one copied-Room half's unlocked designation. Returns
    /// whether the designation changed.
    pub(crate) fn set_copied_room_half_unlocked(
        &mut self,
        object_id: ObjectId,
        second_half: bool,
        unlocked: bool,
    ) -> bool {
        let bit = if second_half { 2 } else { 1 };
        let current = self
            .battlefield_flags
            .copied_room_unlocked_halves
            .get(&object_id)
            .copied()
            .unwrap_or(0);
        let next = if unlocked { current | bit } else { current & !bit };
        if next == current {
            return false;
        }
        let flags = self.battlefield_flags_mut();
        if next == 0 {
            flags.copied_room_unlocked_halves.remove(&object_id);
        } else {
            flags.copied_room_unlocked_halves.insert(object_id, next);
        }
        self.mark_continuous_state_dirty();
        true
    }

    /// CR 709.5d: a Room entering without either half cast has neither
    /// unlocked designation; until a door unlocks it has no name, mana cost or
    /// rules text from either half (CR 709.5).
    pub fn room_has_no_unlocked_door(&self, object_id: ObjectId) -> bool {
        self.battlefield_flags
            .rooms_with_no_unlocked_door
            .contains(&object_id)
    }

    pub fn mark_room_entered_with_no_unlocked_door(&mut self, object_id: ObjectId) {
        if self
            .battlefield_flags_mut()
            .rooms_with_no_unlocked_door
            .insert(object_id)
        {
            self.mark_continuous_state_dirty();
        }
    }

    /// Make the Room's linked other half its current half (used when the
    /// linked door is the first one unlocked, CR 709.5d-e).
    pub(crate) fn switch_room_to_linked_half(&mut self, object_id: ObjectId) -> bool {
        if let Some(next) = self.object(object_id).and_then(|room| room.opposite_copied_room_half()) {
            let room = self.object_mut(object_id).expect("Room was just found");
            room.copy_copiable_values_from_values(&next);
            room.split_combined = None;
            self.mark_continuous_state_dirty();
            return true;
        }
        let Some(linked) = self.object(object_id).and_then(|object| {
            self.linked_face_definition_by_name_or_id(
                object.other_face_name.as_deref(),
                object.other_face,
            )
        }) else {
            return false;
        };
        let handles = self.object_store.shared_handles_for_definition(&linked);
        let Some(object) = self.object_mut(object_id) else {
            return false;
        };
        object.apply_definition_face_with_shared(&linked, &handles);
        self.mark_continuous_state_dirty();
        true
    }

    /// Give the Room's current half its unlocked designation. Returns false
    /// if some half was already unlocked.
    pub(crate) fn unlock_room_first_door(&mut self, object_id: ObjectId) -> bool {
        let changed = self
            .battlefield_flags_mut()
            .rooms_with_no_unlocked_door
            .remove(&object_id);
        if changed {
            self.mark_continuous_state_dirty();
        }
        changed
    }

    /// CR 709.5e: whether this Room has both unlocked designations.
    pub fn is_room_fully_unlocked(&self, object_id: ObjectId) -> bool {
        self.battlefield_flags
            .fully_unlocked_rooms
            .contains(&object_id)
    }

    pub fn mark_room_fully_unlocked(&mut self, object_id: ObjectId) {
        if self.battlefield_flags_mut().fully_unlocked_rooms.insert(object_id) {
            self.mark_continuous_state_dirty();
        }
    }

    /// CR 709.5c: lock the only unlocked door of a Room, leaving it with
    /// neither door unlocked. Returns false if the Room had no unlocked door
    /// or both doors unlocked.
    pub(crate) fn lock_room_only_unlocked_door(&mut self, object_id: ObjectId) -> bool {
        if self.is_room_fully_unlocked(object_id) || self.room_has_no_unlocked_door(object_id) {
            return false;
        }
        let changed = self
            .battlefield_flags_mut()
            .rooms_with_no_unlocked_door
            .insert(object_id);
        if changed {
            self.mark_continuous_state_dirty();
        }
        changed
    }

    /// CR 709.5c: lock one door of a fully unlocked Room. The fused
    /// characteristics of both halves are dropped by re-showing a single half:
    /// locking the linked door re-shows the current half; locking the current
    /// door shows the linked half, which then stays the unlocked one.
    pub(crate) fn lock_door_of_fully_unlocked_room(
        &mut self,
        object_id: ObjectId,
        lock_current_half: bool,
    ) -> bool {
        if !self.is_room_fully_unlocked(object_id) {
            return false;
        }
        if let Some(values) = self.object(object_id)
            .and_then(|room| room.copied_face_values.clone())
            .filter(|values| crate::continuous::copied_values_are_room(values))
        {
            let room = self.object_mut(object_id).expect("Room was just found");
            room.copy_copiable_values_from_values(&values);
            room.split_combined = None;
        } else {
            let Some(linked) = self.object(object_id).and_then(|object| {
                self.linked_face_definition_by_name_or_id(
                    object.other_face_name.as_deref(),
                    object.other_face,
                )
            }) else {
                return false;
            };
            let Some(current) = self.linked_face_definition_by_name_or_id(
                linked.card.other_face_name.as_deref(),
                linked.card.other_face,
            ) else {
                return false;
            };
            let handles = self.object_store.shared_handles_for_definition(&current);
            let Some(object) = self.object_mut(object_id) else {
                return false;
            };
            object.apply_definition_face_with_shared(&current, &handles);
        }
        self.battlefield_flags_mut()
            .fully_unlocked_rooms
            .remove(&object_id);
        self.mark_continuous_state_dirty();
        if lock_current_half {
            return self.switch_room_to_linked_half(object_id);
        }
        true
    }

    fn required_sacrifice_count_for_cost(&self, cost: &crate::costs::Cost) -> usize {
        if cost.is_sacrifice_self() {
            return 1;
        }
        cost.effect_ref()
            .and_then(|effect| effect.downcast_ref::<crate::effects::SacrificeEffect>())
            .and_then(|effect| match effect.count {
                crate::effect::Value::Fixed(count) => Some(count.max(0) as usize),
                _ => None,
            })
            .unwrap_or(1)
    }

    fn legal_sacrifice_targets_for_cost(
        &self,
        payer: PlayerId,
        source: ObjectId,
        filter: &crate::filter::ObjectFilter,
        cast_or_activate: bool,
    ) -> usize {
        let filter_ctx = crate::filter::FilterContext::new(payer).with_source(source);
        self.battlefield
            .iter()
            .filter_map(|&id| self.object(id).map(|obj| (id, obj)))
            .filter(|(id, obj)| {
                self.controller_of(obj) == payer
                    && (!cast_or_activate || !self.player_cant_sacrifice_object_to_cast_or_activate(payer, *id))
                    && filter.matches(obj, &filter_ctx, self)
                    && self.can_be_sacrificed(*id)
            })
            .count()
    }

    pub fn validate_cost_for_payment_reason(
        &self,
        payer: PlayerId,
        source: ObjectId,
        cost: &crate::costs::Cost,
        reason: crate::costs::PaymentReason,
    ) -> Result<(), crate::cost::CostPaymentError> {
        if !reason.is_cast_or_ability_payment() {
            return Ok(());
        }

        let life_amount = match cost.compiled_model() {
            Some(ironsmith_core::Cost::Life(amount)) => Some(amount),
            _ => cost.effect_ref().and_then(|effect| effect.downcast_ref::<crate::effects::PayLifeEffect>()).map(|payment| &payment.amount),
        };
        // Zero life remains payable. Context-dependent amounts are checked by
        // the actual life-payment owner once X and other operands are known.
        let known_positive_life = life_amount.map_or(cost.is_life_cost(), |amount|
            matches!(amount.unhinted(), crate::effect::Value::Fixed(value) if *value > 0));
        if known_positive_life && self.player_cant_pay_life_for_payment_reason(payer, reason) {
            return Err(crate::cost::CostPaymentError::InsufficientLife);
        }

        if cost.is_sacrifice_self() {
            if self.player_cant_sacrifice_object_to_cast_or_activate(payer, source) {
                return Err(crate::cost::CostPaymentError::NoValidSacrificeTarget);
            }
            if !self.can_be_sacrificed(source) {
                return Err(crate::cost::CostPaymentError::NoValidSacrificeTarget);
            }
        }

        if let Some(filter) = cost.sacrifice_filter() {
            // Choose-then-sacrifice activation costs often use a tagged filter for the
            // follow-up sacrifice step. That tag is unresolved during precheck, so only
            // validate concrete sacrifice filters here and let the staged cost flow
            // validate the tagged selection after the player chooses an object.
            if !filter.tagged_constraints.is_empty() {
                return Ok(());
            }
            let required = self.required_sacrifice_count_for_cost(cost);
            if self.legal_sacrifice_targets_for_cost(payer, source, filter, true) < required {
                return Err(crate::cost::CostPaymentError::NoValidSacrificeTarget);
            }
        }

        Ok(())
    }

    pub fn adjust_mana_cost_for_payment_reason(
        &self,
        payer: PlayerId,
        _source: Option<ObjectId>,
        cost: &crate::mana::ManaCost,
        reason: crate::costs::PaymentReason,
    ) -> crate::mana::ManaCost {
        use crate::mana::ManaSymbol;

        let restrict_life = self.player_cant_pay_life_for_payment_reason(payer, reason);
        // Rewriting an X or scoped price can also bind allocation metadata.
        // A plain price needs no rewrite when all choices are still legal.
        if !cost.has_x()
            && cost.x_payment_scope().is_none()
            && cost.waterbend_payment_scope().is_none()
            && (!restrict_life
                || !cost.pips().iter().flatten().any(|s| matches!(s, ManaSymbol::Life(_))))
        {
            return cost.clone();
        }
        let mut pips = cost.pips().to_vec();
        if restrict_life {
            for pip in &mut pips {
                pip.retain(|symbol| !matches!(symbol, ManaSymbol::Life(_)));
            }
        }

        cost.with_pips(pips)
    }

    /// Check if a player can pay a mana cost, accounting for "spend as though any color".
    pub fn can_pay_mana_cost(
        &self,
        payer: PlayerId,
        source: Option<ObjectId>,
        cost: &crate::mana::ManaCost,
        x_value: u32,
    ) -> bool {
        self.can_pay_mana_cost_with_reason(
            payer,
            source,
            cost,
            x_value,
            crate::costs::PaymentReason::Other,
        )
    }

    fn cast_spell_mana_rule_matches_payment_source(
        &self,
        unit: &crate::ability::RestrictedManaUnit,
        card_types: &[CardType],
        subtype_requirement: &Option<crate::ability::ManaUsageSubtypeRequirement>,
        payment_source: Option<ObjectId>,
    ) -> bool {
        let Some(source_id) = payment_source else {
            return false;
        };
        let Some(source_obj) = self.object(source_id) else {
            return false;
        };
        if source_obj.zone != Zone::Stack {
            return false;
        }
        if !card_types
            .iter()
            .all(|card_type| self.current_has_card_type(source_obj.id, *card_type))
        {
            return false;
        }

        let required_subtype = match subtype_requirement {
            Some(crate::ability::ManaUsageSubtypeRequirement::Exact(subtype)) => Some(*subtype),
            Some(crate::ability::ManaUsageSubtypeRequirement::ChosenTypeOfSource) => {
                unit.source_chosen_creature_type
            }
            None => None,
        };
        required_subtype.is_none_or(|subtype| self.current_has_subtype(source_obj.id, subtype))
    }

    fn cast_spell_filter_matches_payment_source(
        &self,
        unit: &crate::ability::RestrictedManaUnit,
        filter: &crate::target::ObjectFilter,
        payment_source: Option<ObjectId>,
    ) -> bool {
        let Some(source_id) = payment_source else {
            return false;
        };
        let Some(source_obj) = self.object(source_id) else {
            return false;
        };
        if source_obj.zone != Zone::Stack {
            return false;
        }

        let Some(controller) = unit
            .source_controller
            .or_else(|| self.current_controller(unit.source))
        else {
            return false;
        };
        let filter_ctx = self
            .filter_context_for(controller, Some(unit.source))
            .with_caster(Some(source_obj.initial_controller));
        let mut stack_filter = filter.clone();
        // A mana restriction can name a specific card in its prior zone.
        // Casting creates a stack incarnation; the cast-origin receipt proves
        // that it came from that exact card, rather than a later blink.
        if let Some(expected) = stack_filter.specific {
            if source_id != expected && !self.cast_origin_snapshot(source_id)
                .is_some_and(|origin| origin.object_id == expected) { return false; }
            stack_filter.specific = None;
        }
        if let Some(zone) = stack_filter.zone {
            if !matches!(zone, Zone::Stack | Zone::Battlefield)
                && !self
                    .cast_origin_snapshot(source_id)
                    .is_some_and(|origin| origin.zone == zone)
            {
                return false;
            }
            stack_filter.zone = Some(Zone::Stack);
        }
        stack_filter.stack_kind = Some(crate::filter::StackObjectKind::Spell);
        // Origin evidence establishes only the origin zone, never the
        // printed face's color/type/keyword for another selected spell face.
        stack_filter.matches(source_obj, &filter_ctx, self)
    }

    fn activate_ability_source_filter_matches_payment_source(
        &self,
        unit: &crate::ability::RestrictedManaUnit,
        filter: &crate::target::ObjectFilter,
        payment_source: Option<ObjectId>,
    ) -> bool {
        let Some(source_id) = payment_source else {
            return false;
        };
        let Some(source_obj) = self.object(source_id) else {
            return false;
        };
        if source_obj.zone == Zone::Stack {
            return false;
        }

        let Some(controller) = unit
            .source_controller
            .or_else(|| self.current_controller(unit.source))
        else {
            return false;
        };
        let filter_ctx = self.filter_context_for(controller, Some(unit.source));
        filter.matches(source_obj, &filter_ctx, self)
    }

    pub(crate) fn mana_payment_predicate_matches(
        &self,
        unit: &crate::ability::RestrictedManaUnit,
        predicate: &crate::ability::ManaPaymentPredicate,
        payment_source: Option<ObjectId>,
        reason: crate::costs::PaymentReason,
        cost: Option<&crate::mana::ManaCost>,
    ) -> bool {
        let effective_cost = cost.or_else(|| {
            payment_source
                .and_then(|source| self.object(source))
                .and_then(|object| object.mana_cost.as_deref())
        });
        match predicate {
            crate::ability::ManaPaymentPredicate::Any => true,
            // Pip-level predicates are decided in `mana_unit_can_pay`; at the
            // transaction level both the predicate and its negation pass.
            crate::ability::ManaPaymentPredicate::GenericManaCost => true,
            crate::ability::ManaPaymentPredicate::Not(inner)
                if matches!(
                    inner.as_ref(),
                    crate::ability::ManaPaymentPredicate::GenericManaCost
                ) =>
            {
                true
            }
            crate::ability::ManaPaymentPredicate::Purpose(purpose) => {
                reason.mana_payment_purpose() == *purpose
            }
            crate::ability::ManaPaymentPredicate::SourceMatches(filter) => {
                if reason == crate::costs::PaymentReason::CastSpell {
                    return self.cast_spell_filter_matches_payment_source(
                        unit,
                        filter,
                        payment_source,
                    );
                }
                let Some(source_id) = payment_source else {
                    return false;
                };
                let Some(source_obj) = self.object(source_id) else {
                    return false;
                };
                let controller = unit
                    .source_controller
                    .or_else(|| self.current_controller(unit.source))
                    .unwrap_or_else(|| self.controller_of(source_obj));
                let filter_ctx = self.filter_context_for(controller, Some(unit.source));
                filter.matches(source_obj, &filter_ctx, self)
            }
            crate::ability::ManaPaymentPredicate::ActivatedAbilityKeyword(keyword) => {
                matches!(reason, crate::costs::PaymentReason::ActivateAbilityWithKeyword { keyword: actual, .. } if actual == *keyword)
            }
            crate::ability::ManaPaymentPredicate::TurnFaceUpMethod(method) => {
                reason == crate::costs::PaymentReason::TurnFaceUpWithMethod(*method)
            }
            crate::ability::ManaPaymentPredicate::SourceManifested => {
                payment_source.is_some_and(|id| {
                    self.is_manifested(id)
                        && self.is_face_down(id)
                        && !self.is_phased_out(id)
                        && self.object(id).is_some_and(|o| o.zone == Zone::Battlefield)
                })
            }
            crate::ability::ManaPaymentPredicate::DisturbCost => {
                reason == crate::costs::PaymentReason::CastSpell
                    && payment_source
                        .and_then(|id| self.object(id))
                        .is_some_and(|object| {
                            object.zone == Zone::Stack
                                && matches!(object.cast_alternative_method.as_deref(),
                            Some(crate::alternative_cast::AlternativeCastingMethod::Disturb { .. }))
                        })
            }
            crate::ability::ManaPaymentPredicate::CostContains(symbol) => effective_cost
                .is_some_and(|cost| cost.pips().iter().any(|pip| pip.contains(symbol))),
            crate::ability::ManaPaymentPredicate::CostContainsX => {
                // CR 601.2b/601.2f: once X is announced the locked total is
                // priced as generic pips, but the spell's total cost (printed
                // {X} or an announced Kicker {X}) still contains {X}. A spell
                // on the stack carries an announced X only for such a cost.
                effective_cost.is_some_and(crate::mana::ManaCost::contains_x_in_total_cost)
                    || (reason == crate::costs::PaymentReason::CastSpell
                        && payment_source
                            .and_then(|source| self.object(source))
                            .is_some_and(|spell| {
                                spell.zone == Zone::Stack && spell.x_value.is_some()
                            }))
            }
            crate::ability::ManaPaymentPredicate::SharesCreatureTypeWithPayersCommander => {
                let Some(source_id) = payment_source else {
                    return false;
                };
                let Some(source_obj) = self.object(source_id) else {
                    return false;
                };
                let payer = self.controller_of(source_obj);
                let Some(source_subtypes) = self.current_subtypes(source_id) else {
                    return false;
                };
                self.player(payer).is_some_and(|player| {
                    player.get_commanders().iter().copied().any(|commander| {
                        self.current_commander_object(commander)
                            .is_some_and(|commander| {
                                self.current_subtypes(commander)
                                    .is_some_and(|commander_subtypes| {
                                        commander_subtypes.iter().any(|subtype| {
                                            self.admitted_subtype(*subtype).is_creature_type()
                                                && source_subtypes.contains(subtype)
                                        })
                                    })
                            })
                    })
                })
            }
            crate::ability::ManaPaymentPredicate::All(predicates) => {
                predicates.iter().all(|part| {
                    self.mana_payment_predicate_matches(
                        unit,
                        part,
                        payment_source,
                        reason,
                        effective_cost,
                    )
                })
            }
            crate::ability::ManaPaymentPredicate::AnyOf(predicates) => {
                predicates.iter().any(|part| {
                    self.mana_payment_predicate_matches(
                        unit,
                        part,
                        payment_source,
                        reason,
                        effective_cost,
                    )
                })
            }
            crate::ability::ManaPaymentPredicate::Not(predicate) => !self
                .mana_payment_predicate_matches(
                    unit,
                    predicate,
                    payment_source,
                    reason,
                    effective_cost,
                ),
        }
    }

    pub(crate) fn restricted_mana_unit_is_payable_for_reason(
        &self,
        unit: &crate::ability::RestrictedManaUnit,
        payment_source: Option<ObjectId>,
        reason: crate::costs::PaymentReason,
    ) -> bool {
        self.restricted_mana_unit_is_payable_for_transaction(unit, payment_source, reason, None)
    }

    pub(crate) fn restricted_mana_unit_is_payable_for_transaction(
        &self,
        unit: &crate::ability::RestrictedManaUnit,
        payment_source: Option<ObjectId>,
        reason: crate::costs::PaymentReason,
        cost: Option<&crate::mana::ManaCost>,
    ) -> bool {
        unit.restrictions
            .iter()
            .all(|restriction| {
                match restriction {
            crate::ability::ManaUsageRestriction::CastSpell {
                card_types,
                subtype_requirement,
                restrict_to_matching_spell,
                ..
            } => {
                !*restrict_to_matching_spell
                    || (reason == crate::costs::PaymentReason::CastSpell
                        && self.cast_spell_mana_rule_matches_payment_source(
                            unit,
                            card_types,
                            subtype_requirement,
                            payment_source,
                        ))
            }
            crate::ability::ManaUsageRestriction::CastSpellMatching {
                filter,
                restrict_to_matching_spell,
                ..
            } => {
                !*restrict_to_matching_spell
                    || (reason == crate::costs::PaymentReason::CastSpell
                        && self.cast_spell_filter_matches_payment_source(
                            unit,
                            filter,
                            payment_source,
                        ))
            }
            crate::ability::ManaUsageRestriction::CastSpellWithManaBonus { .. } => true,
            crate::ability::ManaUsageRestriction::CastSpellOrActivateAbilitySourceMatching {
                spell_filter,
                ability_source_filter,
            } => {
                (reason == crate::costs::PaymentReason::CastSpell
                    && self.cast_spell_filter_matches_payment_source(
                        unit,
                        spell_filter,
                        payment_source,
                    ))
                    || (reason.is_ability() && self.activate_ability_source_filter_matches_payment_source(
                        unit,
                        ability_source_filter,
                        payment_source,
                    ))
            }
            crate::ability::ManaUsageRestriction::CastSpellOrUnlockDoorOrTurnFaceUp {
                spell_filter,
            } => {
                (reason == crate::costs::PaymentReason::CastSpell
                    && self.cast_spell_filter_matches_payment_source(
                        unit,
                        spell_filter,
                        payment_source,
                    ))
                    || (reason.mana_payment_purpose() == crate::ability::ManaPaymentPurpose::TurnFaceUp
                        && payment_source.is_some_and(|source_id| {
                            self.object(source_id)
                                .is_some_and(|source_obj| source_obj.zone == Zone::Battlefield)
                                && self.is_face_down(source_id)
                        }))
                    || (reason == crate::costs::PaymentReason::UnlockDoor
                        && payment_source.is_some_and(|source_id| {
                            self.object_is_room_unlock_payment_source(source_id)
                        }))
            }
            crate::ability::ManaUsageRestriction::CastSpellOrUnlockDoor { spell_filter } => {
                (reason == crate::costs::PaymentReason::CastSpell
                    && self.cast_spell_filter_matches_payment_source(
                        unit,
                        spell_filter,
                        payment_source,
                    ))
                    || (reason == crate::costs::PaymentReason::UnlockDoor
                        && payment_source.is_some_and(|source_id| {
                            self.object_is_room_unlock_payment_source(source_id)
                        }))
            }
            crate::ability::ManaUsageRestriction::ActivateAbility => {
                // A source that left its zone as part of the activation's own
                // cost (craft's "Exile this artifact", sacrifice-self) is still
                // the ability being activated; CR 601.2h/602.2b let the mana be
                // spent after the other costs are paid.
                reason.is_ability() && payment_source.is_some_and(|source_id| {
                    self.object(source_id)
                        .is_none_or(|source_obj| source_obj.zone != Zone::Stack)
                })
            }
            crate::ability::ManaUsageRestriction::PaymentTransaction {
                restriction, ..
            } => restriction.as_ref().is_none_or(|predicate| {
                self.mana_payment_predicate_matches(
                    unit,
                    predicate,
                    payment_source,
                    reason,
                    cost,
                )
            }),
        }
            })
    }

    fn mana_provenance_is_from_snow_source(
        &self,
        unit: &crate::player::ManaSourceProvenance,
    ) -> bool {
        unit.snapshot
            .as_ref()
            .is_some_and(|snapshot| snapshot.supertypes.contains(&crate::types::Supertype::Snow))
            || (unit.snapshot.is_none()
                && self.current_has_supertype(unit.source, crate::types::Supertype::Snow))
    }

    fn payable_mana_units(
        &self,
        payer: PlayerId,
        payment_source: Option<ObjectId>,
        reason: crate::costs::PaymentReason,
        cost: &crate::mana::ManaCost,
        required_pool_symbol: Option<crate::mana::ManaSymbol>,
        x_value: u32,
    ) -> Vec<PayableManaUnit> {
        use crate::mana::ManaSymbol;
        // One payment spends at most this many units, and units of one record
        // are interchangeable: a counted record (or a large untracked pool)
        // is offered only up to this bound, never expanded unit by unit.
        let unit_bound = Self::payment_unit_bound(cost, x_value);

        const SYMBOLS: [ManaSymbol; 6] = [
            ManaSymbol::White,
            ManaSymbol::Blue,
            ManaSymbol::Black,
            ManaSymbol::Red,
            ManaSymbol::Green,
            ManaSymbol::Colorless,
        ];

        let Some(player) = self.player(payer) else {
            return Vec::new();
        };
        let mut represented = crate::player::ManaPool::default();
        let mut used_restricted = std::collections::HashSet::new();
        let mut units = Vec::new();

        for (provenance_index, provenance) in player.mana_source_provenance.iter().enumerate() {
            let available = player
                .mana_pool
                .amount_wide(provenance.symbol)
                .saturating_sub(represented.amount_wide(provenance.symbol));
            if !SYMBOLS.contains(&provenance.symbol) || available == 0 || provenance.count == 0 {
                continue;
            }
            let record_units = provenance.count.min(available);
            represented.add_wide(provenance.symbol, record_units);

            let restricted_index = if provenance.restricted {
                player
                    .restricted_mana
                    .iter()
                    .enumerate()
                    .find(|(index, unit)| {
                        !used_restricted.contains(index)
                            && unit.symbol == provenance.symbol
                            && unit.source == provenance.source
                    })
                    .map(|(index, _)| index)
            } else {
                None
            };
            if provenance.restricted && restricted_index.is_none() {
                continue;
            }
            if let Some(index) = restricted_index {
                used_restricted.insert(index);
                if !self.restricted_mana_unit_is_payable_for_transaction(
                    &player.restricted_mana[index],
                    payment_source,
                    reason,
                    Some(cost),
                ) {
                    continue;
                }
            }
            if required_pool_symbol.is_some_and(|required| required != provenance.symbol) {
                continue;
            }

            if !crate::mana_payment::resources::production_satisfies_cost(
                cost,
                provenance.snapshot.as_ref(),
            ) {
                continue;
            }
            let from_snow_source = self.mana_provenance_is_from_snow_source(provenance);
            if !crate::mana_payment::resources::unit_satisfies_cost(
                self,
                cost,
                payment_source,
                provenance.symbol,
                from_snow_source,
            ) {
                continue;
            }
            let copies = usize::try_from(record_units).unwrap_or(usize::MAX).min(unit_bound);
            units.extend(std::iter::repeat_n(
                PayableManaUnit {
                    symbol: provenance.symbol,
                    source: Some(provenance.source),
                    provenance_index: Some(provenance_index),
                    restricted_index,
                    from_snow_source,
                },
                copies,
            ));
        }

        for symbol in SYMBOLS {
            if !crate::mana_payment::resources::production_satisfies_cost(cost, None) {
                continue;
            }
            if required_pool_symbol.is_some_and(|required| required != symbol) {
                continue;
            }
            if !crate::mana_payment::resources::unit_satisfies_cost(
                self,
                cost,
                payment_source,
                symbol,
                false,
            ) {
                continue;
            }
            let untracked = player
                .mana_pool
                .amount_wide(symbol)
                .saturating_sub(represented.amount_wide(symbol))
                .min(unit_bound as u64);
            units.extend((0..untracked).map(|_| PayableManaUnit {
                symbol,
                source: None,
                provenance_index: None,
                restricted_index: None,
                from_snow_source: false,
            }));
        }

        units
    }

    /// Transaction-qualified pool units shared with compact source assignment.
    /// Native provenance matching remains the owner of snow and restrictions.
    pub(crate) fn payment_mana_units(
        &self,
        request: &crate::mana_payment::ManaPaymentRequest,
    ) -> Vec<crate::mana_payment::resources::PaymentManaUnit> {
        self.payable_mana_units(
            request.payer,
            Some(request.source),
            request.reason,
            &request.cost,
            None,
            request.x_value,
        )
        .into_iter()
        .map(|unit| crate::mana_payment::resources::PaymentManaUnit {
            symbol: unit.symbol,
            snow: unit.from_snow_source,
        })
        .collect()
    }

    /// Maximum number of cost pips covered by the current spendable pool.
    /// Augmenting paths preserve flexible mana for pips that need it.
    pub(crate) fn covered_mana_payment_pips(
        &self,
        request: &crate::mana_payment::ManaPaymentRequest,
    ) -> usize {
        self.mana_payment_pip_coverage(request)
            .iter()
            .filter(|(_, covered)| *covered)
            .count()
    }

    pub(crate) fn uncovered_mana_payment_pips(
        &self,
        request: &crate::mana_payment::ManaPaymentRequest,
    ) -> Vec<Vec<crate::mana::ManaSymbol>> {
        self.mana_payment_pip_coverage(request)
            .into_iter()
            .filter_map(|(pip, covered)| (!covered).then_some(pip))
            .collect()
    }

    fn mana_payment_pip_coverage(
        &self,
        request: &crate::mana_payment::ManaPaymentRequest,
    ) -> Vec<(Vec<crate::mana::ManaSymbol>, bool)> {
        let coverage = self.mana_coverage(request);
        coverage.pips.into_iter().zip(coverage.owners)
            .map(|(pip, owner)| (pip, owner.is_some()))
            .collect()
    }

    pub(crate) fn mana_coverage<'a>(
        &'a self,
        request: &'a crate::mana_payment::ManaPaymentRequest,
    ) -> ManaCoverage<'a> {
        let no_life = crate::mana::ManaLifePayments::NONE;
        let mut pips: Vec<_> = Self::expanded_payment_pips(&request.cost, request.x_value, no_life)
            .into_iter()
            .flat_map(|pip| {
                let units = pip
                    .iter()
                    .filter_map(|symbol| match symbol {
                        crate::mana::ManaSymbol::Generic(amount) => Some(*amount as usize),
                        _ => None,
                    })
                    .max()
                    .unwrap_or(1);
                std::iter::repeat_n(pip, units)
            })
            .collect();
        // Prefer covering constrained pips before generic ones. The augmenting
        // matcher still finds maximum coverage across hybrid and restricted mana.
        pips.sort_by_key(|pip| {
            (
                pip.iter()
                    .any(|symbol| matches!(symbol, crate::mana::ManaSymbol::Generic(_))),
                pip.len(),
            )
        });
        let units = self.payable_mana_units(
            request.payer,
            Some(request.source),
            request.reason,
            &request.cost,
            self.chosen_color_activation_mana_restriction(
                request.source,
                &request.cost,
                request.reason,
            ),
            request.x_value,
        );
        let mut coverage = ManaCoverage {
            game: self,
            request,
            owners: vec![None; pips.len()],
            seen: vec![false; pips.len()],
            edges: Vec::with_capacity(units.len() + 1),
            pips,
        };
        for unit in units {
            coverage.append(&unit);
        }
        coverage
    }

    /// Most units one payment of `cost` can spend (at least the
    /// materialization bound, so ordinary pools are offered unit by unit).
    fn payment_unit_bound(cost: &crate::mana::ManaCost, x_value: u32) -> usize {
        Self::expanded_payment_pips(cost, x_value, crate::mana::ManaLifePayments::NONE)
            .iter()
            .map(|pip| {
                pip.iter()
                    .filter_map(|symbol| match symbol {
                        crate::mana::ManaSymbol::Generic(amount) => Some(*amount as usize),
                        _ => None,
                    })
                    .max()
                    .unwrap_or(1)
            })
            .fold(0usize, usize::saturating_add)
            .max(crate::events::mana::MATERIALIZED_MANA_LIMIT)
    }

    pub(crate) fn expanded_payment_pips(
        cost: &crate::mana::ManaCost,
        x_value: u32,
        life_payments: crate::mana::ManaLifePayments,
    ) -> Vec<Vec<crate::mana::ManaSymbol>> {
        use crate::mana::ManaSymbol;

        let mut pips =
            crate::mana::unit_payment_pips(cost, cost.payment_x_value(x_value), life_payments);
        pips.sort_by_key(|pip| {
            if pip.iter().any(|symbol| matches!(symbol, ManaSymbol::Snow)) {
                0u8
            } else if pip.iter().any(|symbol| {
                matches!(
                    symbol,
                    ManaSymbol::White
                        | ManaSymbol::Blue
                        | ManaSymbol::Black
                        | ManaSymbol::Red
                        | ManaSymbol::Green
                        | ManaSymbol::Colorless
                )
            }) {
                1
            } else if pip
                .iter()
                .any(|symbol| matches!(symbol, ManaSymbol::Generic(_)))
            {
                2
            } else {
                3
            }
        });
        pips
    }

    /// "This mana can't be spent to pay generic mana costs" (Jegantha, the
    /// Wellspring): a restricted unit whose transaction predicate forbids
    /// paying a generic pip.
    fn mana_unit_forbids_generic_payment(&self, payer: PlayerId, unit: &PayableManaUnit) -> bool {
        fn forbids_generic(predicate: &crate::ability::ManaPaymentPredicate) -> bool {
            match predicate {
                crate::ability::ManaPaymentPredicate::Not(inner) => matches!(
                    inner.as_ref(),
                    crate::ability::ManaPaymentPredicate::GenericManaCost
                ),
                crate::ability::ManaPaymentPredicate::All(parts) => {
                    parts.iter().any(forbids_generic)
                }
                _ => false,
            }
        }
        let Some(index) = unit.restricted_index else {
            return false;
        };
        let Some(player) = self.player(payer) else {
            return false;
        };
        player.restricted_mana.get(index).is_some_and(|restricted| {
            restricted
                .restrictions
                .iter()
                .any(|restriction| match restriction {
                    crate::ability::ManaUsageRestriction::PaymentTransaction {
                        restriction: Some(predicate),
                        ..
                    } => forbids_generic(&*predicate),
                    _ => false,
                })
        })
    }

    fn mana_unit_can_pay(
        &self,
        payer: PlayerId,
        payment_source: Option<ObjectId>,
        base_policy: &crate::player::ManaSpendPolicy,
        unit: &PayableManaUnit,
        required: crate::mana::ManaSymbol,
    ) -> bool {
        use crate::mana::ManaSymbol;

        match required {
            ManaSymbol::Snow => unit.from_snow_source,
            ManaSymbol::Generic(_) => !self.mana_unit_forbids_generic_payment(payer, unit),
            ManaSymbol::White
            | ManaSymbol::Blue
            | ManaSymbol::Black
            | ManaSymbol::Red
            | ManaSymbol::Green
            | ManaSymbol::Colorless => {
                let mut policy = base_policy.clone();
                if unit.source.is_some_and(|mana_source| {
                    self.can_spend_mana_as_any_color_from_mana_source(
                        payer,
                        payment_source,
                        mana_source,
                    )
                }) {
                    policy.allow_mode(ironsmith_core::value_model::ManaSpendMode::AnyColor);
                }
                policy.can_pay_symbol(unit.symbol, required)
            }
            ManaSymbol::Life(_) | ManaSymbol::X => false,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn search_mana_payment_plan(
        &self,
        payer: PlayerId,
        payment_source: Option<ObjectId>,
        reason: crate::costs::PaymentReason,
        pips: &[Vec<crate::mana::ManaSymbol>],
        cost: &crate::mana::ManaCost,
        x_value: u32,
        pip_index: usize,
        units: &[PayableManaUnit],
        spend_threshold: Option<(crate::mana::ManaSymbol, usize)>,
        used: &mut [bool],
        selected: &mut Vec<ManaPipCommit>,
        life_to_pay: u32,
        base_policy: &crate::player::ManaSpendPolicy,
        allow_life_payment: bool,
        prefer_life_payment: bool,
        accept: &mut dyn FnMut(&[PayableManaUnit], &ManaPaymentPlan) -> bool,
    ) -> Option<ManaPaymentPlan> {
        use crate::mana::ManaSymbol;

        if pip_index == pips.len() {
            let generic = selected
                .iter()
                .filter_map(|payment| match payment {
                    ManaPipCommit::ManaUnit {
                        index,
                        generic: true,
                    } => units.get(*index).map(|unit| unit.symbol),
                    _ => None,
                })
                .collect::<Vec<_>>();
            let x_allocation = cost.allocate_mana_to_x(&generic, x_value)?;
            let actual_colors = selected.iter().filter_map(|payment| match payment {
                ManaPipCommit::ManaUnit { index, .. } => units.get(*index).and_then(|unit| unit.symbol.unit_color()),
                _ => None,
            }).fold(crate::color::ColorSet::new(), |colors, color| colors.with(color));
            if cost.spending_restrictions().iter().any(|rule| match rule {
                ironsmith_core::mana::ManaSpendingRestriction::AtLeastColors(minimum) => actual_colors.count() < u32::from(*minimum),
                _ => false,
            }) { return None; }
            if let Some(required) = cost.required_actual_payment() {
                let actual = ironsmith_core::mana::ActualManaAllocation::from_symbols(
                    selected.iter().filter_map(|payment| match payment {
                        ManaPipCommit::ManaUnit { index, .. } => {
                            units.get(*index).map(|unit| unit.symbol)
                        }
                        _ => None,
                    }),
                )?;
                if actual != required {
                    return None;
                }
            }
            let plan = ManaPaymentPlan {
                pip_payments: selected.clone(),
                life_to_pay,
                x_allocation,
            };
            return (self.can_pay_life_with_reason(payer, life_to_pay, reason)
                && accept(units, &plan))
            .then_some(plan);
        }

        if cost.has_x_spending_restriction()
            && pips[pip_index..]
                .iter()
                .all(|pip| pip.as_slice() == [ManaSymbol::Generic(1)])
        {
            let paid = selected
                .iter()
                .filter_map(|payment| match payment {
                    ManaPipCommit::ManaUnit {
                        index,
                        generic: true,
                    } => Some(units[*index].symbol),
                    _ => None,
                })
                .collect::<Vec<_>>();
            let available = units
                .iter()
                .enumerate()
                .filter(|(index, unit)| {
                    !used[*index]
                        && self.mana_unit_can_pay(
                            payer,
                            payment_source,
                            base_policy,
                            unit,
                            ManaSymbol::Generic(1),
                        )
                })
                .map(|(_, unit)| unit.symbol)
                .collect::<Vec<_>>();
            if !cost.x_payment_can_complete_generic_suffix(
                &paid,
                &available,
                pips.len() - pip_index,
                x_value,
            ) {
                return None;
            }
        }

        let mut alternatives = pips[pip_index].clone();
        alternatives.sort_by_key(|alternative| match alternative {
            ManaSymbol::Life(_) => u8::from(!prefer_life_payment),
            _ => u8::from(prefer_life_payment),
        });
        for alternative in alternatives {
            if let ManaSymbol::Life(amount) = alternative {
                if !allow_life_payment {
                    continue;
                }
                selected.push(ManaPipCommit::Life(amount as u32));
                if let Some(plan) = self.search_mana_payment_plan(
                    payer,
                    payment_source,
                    reason,
                    pips,
                    cost,
                    x_value,
                    pip_index + 1,
                    units,
                    spend_threshold,
                    used,
                    selected,
                    life_to_pay.saturating_add(amount as u32),
                    base_policy,
                    allow_life_payment,
                    prefer_life_payment,
                    accept,
                ) {
                    return Some(plan);
                }
                selected.pop();
                continue;
            }

            // Preserve colored mana for later colored pips when paying a
            // generic pip in an earlier, separately staged cost. A payment
            // plan for a combined cost already visits colored pips first;
            // this ordering covers effects such as "pay {2}" followed by a
            // spell whose printed cost still needs {U}{U}.
            // A spell with a color-dependent self-replacement (adamant)
            // wants that color until the threshold is met. This is only a
            // search order: normal restrictions and backtracking still apply.
            let preferred = spend_threshold.and_then(|(symbol, target)| {
                let spent = selected.iter().filter(|payment| matches!(
                    payment, ManaPipCommit::ManaUnit { index, .. } if units[*index].symbol == symbol
                )).count();
                (spent < target).then_some(symbol)
            });
            let matching = |symbol| {
                units.iter().enumerate().filter(move |(_, unit)| unit.symbol == symbol)
            };
            let unit_indices = preferred
                .filter(|symbol| *symbol != ManaSymbol::Colorless)
                .into_iter()
                .flat_map(matching)
                .chain(matching(ManaSymbol::Colorless))
                .chain(units.iter().enumerate().filter(|(_, unit)| {
                    unit.symbol != ManaSymbol::Colorless && Some(unit.symbol) != preferred
                }));
            // Swapping indistinguishable pool units cannot change payment or
            // its continuation. Keep provenance/restriction indices distinct:
            // those can change receipts and subsequent legal actions.
            let mut tried_units = Vec::new();
            for (unit_index, unit) in unit_indices {
                if used[unit_index] || tried_units.contains(&unit)
                    || !self.mana_unit_can_pay(
                        payer,
                        payment_source,
                        base_policy,
                        unit,
                        alternative,
                    )
                {
                    continue;
                }
                tried_units.push(unit);
                used[unit_index] = true;
                selected.push(ManaPipCommit::ManaUnit {
                    index: unit_index,
                    generic: matches!(alternative, ManaSymbol::Generic(_)),
                });
                if let Some(plan) = self.search_mana_payment_plan(
                    payer,
                    payment_source,
                    reason,
                    pips,
                    cost,
                    x_value,
                    pip_index + 1,
                    units,
                    spend_threshold,
                    used,
                    selected,
                    life_to_pay,
                    base_policy,
                    allow_life_payment,
                    prefer_life_payment,
                    accept,
                ) {
                    return Some(plan);
                }
                selected.pop();
                used[unit_index] = false;
            }
        }
        None
    }

    fn mana_payment_plan(
        &self,
        payer: PlayerId,
        source: Option<ObjectId>,
        cost: &crate::mana::ManaCost,
        x_value: u32,
        reason: crate::costs::PaymentReason,
        policy_override: Option<&crate::player::ManaSpendPolicy>,
        life_options: Option<(bool, bool, crate::mana::ManaLifePayments)>,
    ) -> Option<(Vec<PayableManaUnit>, ManaPaymentPlan)> {
        self.mana_payment_plan_matching(
            payer,
            source,
            cost,
            x_value,
            reason,
            policy_override,
            life_options,
            &mut |_, _| true,
        )
    }

    fn mana_payment_plan_matching(
        &self,
        payer: PlayerId,
        source: Option<ObjectId>,
        cost: &crate::mana::ManaCost,
        x_value: u32,
        reason: crate::costs::PaymentReason,
        policy_override: Option<&crate::player::ManaSpendPolicy>,
        life_options: Option<(bool, bool, crate::mana::ManaLifePayments)>,
        accept: &mut dyn FnMut(&[PayableManaUnit], &ManaPaymentPlan) -> bool,
    ) -> Option<(Vec<PayableManaUnit>, ManaPaymentPlan)> {
        let needs_default_policy = policy_override.is_none()
            || (reason == crate::costs::PaymentReason::CastSpell
                && source.is_some_and(|s| {
                    self.object(s).is_some_and(|object| {
                        object.zone == Zone::Stack
                            && (object.cast_play_permission.is_some()
                                || object.cast_play_from_constraints.is_some())
                    })
                }));
        let default_policy = if needs_default_policy {
            match self.try_mana_spend_policy_for_reason(payer, source, reason) {
                Ok(policy) => Some(policy),
                Err(error) => {
                    self.record_token_resource_failure(&error);
                    return None;
                }
            }
        } else {
            None
        };
        let policy = policy_override.unwrap_or_else(|| {
            default_policy
                .as_ref()
                .expect("default policy computed when override absent")
        });
        let engine_life_payments =
            self.player_mana_life_payments_for_cost(payer, source, reason, cost);
        let (allow_life_payment, prefer_life_payment, requested_life_payments) =
            life_options.unwrap_or((true, false, engine_life_payments));
        let life_payments = engine_life_payments.intersect(requested_life_payments);
        let required_symbol = source
            .and_then(|source| self.chosen_color_activation_mana_restriction(source, cost, reason));
        let units = self.payable_mana_units(payer, source, reason, cost, required_symbol, x_value);
        let pips = Self::expanded_payment_pips(cost, x_value, life_payments);
        let minimum_mana_units = pips
            .iter()
            .filter(|pip| {
                !pip.iter()
                    .any(|symbol| matches!(symbol, crate::mana::ManaSymbol::Life(_)))
            })
            .count();
        if units.len() < minimum_mana_units {
            return None;
        }
        let spend_threshold = if reason == crate::costs::PaymentReason::CastSpell
            && cost.required_actual_payment().is_none()
            && cost.required_x_allocation().is_none()
            && let Some(program) = source
                .and_then(|id| self.object(id))
                .and_then(|object| object.spell_effect.as_ref())
        {
            program.segments.iter()
                .flat_map(|segment| &segment.self_replacements)
                .find_map(|branch| match &branch.condition {
                    crate::effect::Condition::ManaSpentToCastThisSpellAtLeast {
                        amount,
                        symbol: Some(symbol),
                    } if *amount as usize <= pips.len()
                        && units.iter().filter(|unit| unit.symbol == *symbol).count() >= *amount as usize =>
                    {
                        Some((*symbol, *amount as usize))
                    }
                    _ => None,
                })
        } else {
            None
        };
        let mut used = vec![false; units.len()];
        let mut selected = Vec::new();
        let plan = self.search_mana_payment_plan(
            payer,
            source,
            reason,
            &pips,
            cost,
            x_value,
            0,
            &units,
            spend_threshold,
            &mut used,
            &mut selected,
            0,
            policy,
            allow_life_payment,
            prefer_life_payment,
            accept,
        )?;
        Some((units, plan))
    }

    /// Check if a player can pay a mana cost for a specific reason.
    pub fn can_pay_mana_cost_with_reason(
        &self,
        payer: PlayerId,
        source: Option<ObjectId>,
        cost: &crate::mana::ManaCost,
        x_value: u32,
        reason: crate::costs::PaymentReason,
    ) -> bool {
        self.mana_payment_plan(payer, source, cost, x_value, reason, None, None)
            .is_some()
    }

    /// Check a payment using a transaction-local spend policy.
    pub fn can_pay_mana_cost_with_policy(
        &self,
        payer: PlayerId,
        source: Option<ObjectId>,
        cost: &crate::mana::ManaCost,
        x_value: u32,
        reason: crate::costs::PaymentReason,
        policy: &crate::player::ManaSpendPolicy,
    ) -> bool {
        self.mana_payment_plan(payer, source, cost, x_value, reason, Some(policy), None)
            .is_some()
    }

    /// Check a transaction-local plan with explicit life-payment choices.
    #[allow(clippy::too_many_arguments)]
    pub fn can_pay_mana_cost_with_payment_options(
        &self,
        payer: PlayerId,
        source: Option<ObjectId>,
        cost: &crate::mana::ManaCost,
        x_value: u32,
        reason: crate::costs::PaymentReason,
        policy: &crate::player::ManaSpendPolicy,
        allow_life_payment: bool,
        life_payments: crate::mana::ManaLifePayments,
        prefer_life_payment: bool,
    ) -> bool {
        self.mana_payment_plan(
            payer,
            source,
            cost,
            x_value,
            reason,
            Some(policy),
            Some((allow_life_payment, prefer_life_payment, life_payments)),
        )
        .is_some()
    }

    /// Preview the exact expanded-pip choices selected by the bulk payer.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn preview_mana_cost_payment_with_options(
        &self,
        payer: PlayerId,
        source: Option<ObjectId>,
        cost: &crate::mana::ManaCost,
        x_value: u32,
        reason: crate::costs::PaymentReason,
        policy: &crate::player::ManaSpendPolicy,
        allow_life_payment: bool,
        life_payments: crate::mana::ManaLifePayments,
        prefer_life_payment: bool,
    ) -> Option<(
        Vec<(
            Vec<crate::mana::ManaSymbol>,
            crate::mana_payment::PlannedPipPayment,
        )>,
        u32,
    )> {
        self.preview_payment_assignment(
            payer, source, cost, x_value, reason, policy, allow_life_payment,
            life_payments, prefer_life_payment,
        ).map(|(allocations, life, _)| (allocations, life))
    }

    /// Keep the X evidence from the same assignment as the pip choices.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn preview_payment_assignment(
        &self,
        payer: PlayerId,
        source: Option<ObjectId>,
        cost: &crate::mana::ManaCost,
        x_value: u32,
        reason: crate::costs::PaymentReason,
        policy: &crate::player::ManaSpendPolicy,
        allow_life_payment: bool,
        life_payments: crate::mana::ManaLifePayments,
        prefer_life_payment: bool,
    ) -> Option<(
        Vec<(
            Vec<crate::mana::ManaSymbol>,
            crate::mana_payment::PlannedPipPayment,
        )>,
        u32,
        Option<ironsmith_core::mana::XManaAllocation>,
    )> {
        let actual_life_payments = if life_payments.is_empty() {
            life_payments
        } else {
            self.player_mana_life_payments_for_cost(payer, source, reason, cost)
                .intersect(life_payments)
        };
        let pips = Self::expanded_payment_pips(cost, x_value, actual_life_payments);
        let (units, plan) = self.mana_payment_plan(
            payer,
            source,
            cost,
            x_value,
            reason,
            Some(policy),
            Some((allow_life_payment, prefer_life_payment, life_payments)),
        )?;
        if pips.len() != plan.pip_payments.len() {
            return None;
        }
        let allocations = pips
            .into_iter()
            .zip(plan.pip_payments.iter())
            .map(|(alternatives, payment)| {
                let payment = match payment {
                    ManaPipCommit::ManaUnit { index, .. } => {
                        crate::mana_payment::PlannedPipPayment::Mana(units.get(*index)?.symbol)
                    }
                    ManaPipCommit::Life(amount) => {
                        crate::mana_payment::PlannedPipPayment::Life(*amount)
                    }
                };
                Some((alternatives, payment))
            })
            .collect::<Option<Vec<_>>>()?;
        Some((allocations, plan.life_to_pay, plan.x_allocation))
    }

    /// Find an actual payment whose committed speculative state satisfies a
    /// linked obligation. The returned cost locks the selected actual colors;
    /// final payment still revalidates all source/restriction/provenance rules.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn mana_cost_with_payable_continuation(
        &self,
        payer: PlayerId,
        source: Option<ObjectId>,
        cost: &crate::mana::ManaCost,
        x_value: u32,
        reason: crate::costs::PaymentReason,
        policy: &crate::player::ManaSpendPolicy,
        allow_life_payment: bool,
        life_payments: crate::mana::ManaLifePayments,
        prefer_life_payment: bool,
        mut continuation: impl FnMut(&GameState, ironsmith_core::mana::ActualManaAllocation) -> bool,
    ) -> Result<Option<crate::mana::ManaCost>, crate::effects::ExecutionError> {
        let mut result = None;
        let mut failure = None;
        self.mana_payment_plan_matching(
            payer,
            source,
            cost,
            x_value,
            reason,
            Some(policy),
            Some((allow_life_payment, prefer_life_payment, life_payments)),
            &mut |units, plan| {
                let Some(actual) = ironsmith_core::mana::ActualManaAllocation::from_symbols(
                    plan.pip_payments
                        .iter()
                        .filter_map(|payment| match payment {
                            ManaPipCommit::ManaUnit { index, .. } => {
                                units.get(*index).map(|unit| unit.symbol)
                            }
                            _ => None,
                        }),
                ) else {
                    return false;
                };
                let mut staged = self.clone();
                let paid = match staged.commit_mana_payment_plan(payer, source, reason, units, plan)
                {
                    Ok(paid) => paid,
                    Err(error) => {
                        staged.record_token_resource_failure(&error);
                        failure = Some(error);
                        return false;
                    }
                };
                if !paid || !continuation(&staged, actual) {
                    return false;
                }
                result = Some(cost.clone().with_required_actual_payment(Some(actual)));
                true
            },
        );
        if let Some(error) = failure {
            self.record_token_resource_failure(&error);
            return Err(error);
        }
        Ok(result)
    }

    /// Attempt to pay a mana cost, accounting for "spend as though any color".
    pub fn try_pay_mana_cost(
        &mut self,
        payer: PlayerId,
        source: Option<ObjectId>,
        cost: &crate::mana::ManaCost,
        x_value: u32,
    ) -> Result<bool, crate::effects::ExecutionError> {
        self.try_pay_mana_cost_with_reason(
            payer,
            source,
            cost,
            x_value,
            crate::costs::PaymentReason::Other,
        )
    }

    /// Attempt to pay a mana cost for a specific reason.
    pub fn try_pay_mana_cost_with_reason(
        &mut self,
        payer: PlayerId,
        source: Option<ObjectId>,
        cost: &crate::mana::ManaCost,
        x_value: u32,
        reason: crate::costs::PaymentReason,
    ) -> Result<bool, crate::effects::ExecutionError> {
        let policy = self.continuous_query_view()
            .map_err(crate::effects::ExecutionError::ContinuousDiscovery)?
            .try_mana_spend_policy_for_reason(payer, source, reason)?;
        self.try_pay_mana_cost_with_policy(payer, source, cost, x_value, reason, &policy)
    }

    pub fn try_pay_mana_cost_with_reason_and_dm(
        &mut self,
        payer: PlayerId,
        source: Option<ObjectId>,
        cost: &crate::mana::ManaCost,
        x_value: u32,
        reason: crate::costs::PaymentReason,
        decision_maker: &mut dyn crate::decision::DecisionMaker,
    ) -> Result<bool, crate::effects::ExecutionError> {
        self.try_pay_mana_cost_with_reason_and_outputs(
            payer,
            source,
            cost,
            x_value,
            reason,
            decision_maker,
        )
        .map(|outputs| outputs.is_some())
    }

    pub(crate) fn try_pay_mana_cost_with_reason_and_outputs(
        &mut self,
        payer: PlayerId,
        source: Option<ObjectId>,
        cost: &crate::mana::ManaCost,
        x_value: u32,
        reason: crate::costs::PaymentReason,
        decision_maker: &mut dyn crate::decision::DecisionMaker,
    ) -> Result<Option<Vec<crate::effects::CompletedEffectOutputs>>, crate::effects::ExecutionError>
    {
        self.try_pay_mana_cost_with_reason_and_owned_outputs(
            payer,
            source,
            cost,
            x_value,
            reason,
            decision_maker,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn try_pay_mana_cost_with_reason_and_owned_outputs(
        &mut self,
        payer: PlayerId,
        source: Option<ObjectId>,
        cost: &crate::mana::ManaCost,
        x_value: u32,
        reason: crate::costs::PaymentReason,
        decision_maker: &mut dyn crate::decision::DecisionMaker,
        payment_owner: Option<crate::provenance::ProvNodeId>,
    ) -> Result<Option<Vec<crate::effects::CompletedEffectOutputs>>, crate::effects::ExecutionError>
    {
        let policy = self.continuous_query_view()
            .map_err(crate::effects::ExecutionError::ContinuousDiscovery)?
            .try_mana_spend_policy_for_reason(payer, source, reason)?;
        self.try_pay_mana_cost_with_payment_options_and_owned_outputs(
            payer,
            source,
            cost,
            x_value,
            reason,
            &policy,
            true,
            crate::mana::ManaLifePayments::ALL_REQUESTED,
            false,
            decision_maker,
            None,
            payment_owner,
        )
    }

    /// Commit a payment using a transaction-local spend policy.
    pub fn try_pay_mana_cost_with_policy(
        &mut self,
        payer: PlayerId,
        source: Option<ObjectId>,
        cost: &crate::mana::ManaCost,
        x_value: u32,
        reason: crate::costs::PaymentReason,
        policy: &crate::player::ManaSpendPolicy,
    ) -> Result<bool, crate::effects::ExecutionError> {
        self.try_pay_mana_cost_with_payment_options(
            payer,
            source,
            cost,
            x_value,
            reason,
            policy,
            true,
            crate::mana::ManaLifePayments::ALL_REQUESTED,
            false,
        )
    }

    /// Commit a transaction-local payment with explicit life-payment choices.
    #[allow(clippy::too_many_arguments)]
    pub fn try_pay_mana_cost_with_payment_options(
        &mut self,
        payer: PlayerId,
        source: Option<ObjectId>,
        cost: &crate::mana::ManaCost,
        x_value: u32,
        reason: crate::costs::PaymentReason,
        policy: &crate::player::ManaSpendPolicy,
        allow_life_payment: bool,
        life_payments: crate::mana::ManaLifePayments,
        prefer_life_payment: bool,
    ) -> Result<bool, crate::effects::ExecutionError> {
        self.try_pay_mana_cost_with_payment_options_and_dm(
            payer,
            source,
            cost,
            x_value,
            reason,
            policy,
            allow_life_payment,
            life_payments,
            prefer_life_payment,
            &mut crate::decision::SelectFirstDecisionMaker,
        )
    }
    #[allow(clippy::too_many_arguments)]
    pub fn try_pay_mana_cost_with_payment_options_and_dm(
        &mut self,
        payer: PlayerId,
        source: Option<ObjectId>,
        cost: &crate::mana::ManaCost,
        x_value: u32,
        reason: crate::costs::PaymentReason,
        policy: &crate::player::ManaSpendPolicy,
        allow_life_payment: bool,
        life_payments: crate::mana::ManaLifePayments,
        prefer_life_payment: bool,
        decision_maker: &mut dyn crate::decision::DecisionMaker,
    ) -> Result<bool, crate::effects::ExecutionError> {
        self.try_pay_mana_cost_with_payment_options_in_context(
            payer,
            source,
            cost,
            x_value,
            reason,
            policy,
            allow_life_payment,
            life_payments,
            prefer_life_payment,
            decision_maker,
            None,
        )
    }
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn try_pay_mana_cost_with_payment_options_in_context(
        &mut self,
        payer: PlayerId,
        source: Option<ObjectId>,
        cost: &crate::mana::ManaCost,
        x_value: u32,
        reason: crate::costs::PaymentReason,
        policy: &crate::player::ManaSpendPolicy,
        allow_life_payment: bool,
        life_payments: crate::mana::ManaLifePayments,
        prefer_life_payment: bool,
        decision_maker: &mut dyn crate::decision::DecisionMaker,
        execution: Option<&crate::effects::ExecutionContextCheckpoint>,
    ) -> Result<bool, crate::effects::ExecutionError> {
        self.try_pay_mana_cost_with_payment_options_and_outputs(
            payer,
            source,
            cost,
            x_value,
            reason,
            policy,
            allow_life_payment,
            life_payments,
            prefer_life_payment,
            decision_maker,
            execution,
        )
        .map(|paid| paid.is_some())
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn try_pay_mana_cost_with_payment_options_and_outputs(
        &mut self,
        payer: PlayerId,
        source: Option<ObjectId>,
        cost: &crate::mana::ManaCost,
        x_value: u32,
        reason: crate::costs::PaymentReason,
        policy: &crate::player::ManaSpendPolicy,
        allow_life_payment: bool,
        life_payments: crate::mana::ManaLifePayments,
        prefer_life_payment: bool,
        decision_maker: &mut dyn crate::decision::DecisionMaker,
        execution: Option<&crate::effects::ExecutionContextCheckpoint>,
    ) -> Result<Option<Vec<crate::effects::CompletedEffectOutputs>>, crate::effects::ExecutionError>
    {
        self.try_pay_mana_cost_with_payment_options_and_owned_outputs(
            payer,
            source,
            cost,
            x_value,
            reason,
            policy,
            allow_life_payment,
            life_payments,
            prefer_life_payment,
            decision_maker,
            execution,
            execution.map(crate::effects::ExecutionContextCheckpoint::provenance),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn try_pay_mana_cost_with_payment_options_and_owned_outputs(
        &mut self,
        payer: PlayerId,
        source: Option<ObjectId>,
        cost: &crate::mana::ManaCost,
        x_value: u32,
        reason: crate::costs::PaymentReason,
        policy: &crate::player::ManaSpendPolicy,
        allow_life_payment: bool,
        life_payments: crate::mana::ManaLifePayments,
        prefer_life_payment: bool,
        decision_maker: &mut dyn crate::decision::DecisionMaker,
        execution: Option<&crate::effects::ExecutionContextCheckpoint>,
        payment_owner: Option<crate::provenance::ProvNodeId>,
    ) -> Result<Option<Vec<crate::effects::CompletedEffectOutputs>>, crate::effects::ExecutionError>
    {
        self.try_mana_spend_policy_for_reason(payer, source, reason)?;

        if let Some(execution) = execution
            && payment_owner != Some(execution.provenance())
        {
            return Err(crate::effects::ExecutionError::IncompleteEvidence(
                "mana payment execution belongs to another payment owner".into(),
            ));
        }
        let checkpoint = self.clone();
        let result = (|| {
            self.refresh_continuous_state()
                .map_err(crate::effects::ExecutionError::ContinuousDiscovery)?;
            let Some((units, plan)) = self.mana_payment_plan(
                payer,
                source,
                cost,
                x_value,
                reason,
                Some(policy),
                Some((allow_life_payment, prefer_life_payment, life_payments)),
            ) else {
                return Ok(None);
            };
            // The enclosing transaction already owns the checkpoint, including
            // the refresh above. Do not duplicate it for the same commit.
            self.refresh_continuous_state()
                .map_err(crate::effects::ExecutionError::ContinuousDiscovery)?;
            self.commit_mana_payment_plan_inner_with_outputs(
                payer,
                source,
                reason,
                &units,
                &plan,
                decision_maker,
                execution,
                payment_owner,
            )
        })();
        if !matches!(&result, Ok(Some(_))) {
            self.restore_execution_checkpoint(
                checkpoint,
                result.is_ok() && decision_maker.awaiting_choice(),
            );
        }
        result
    }

    /// Plan scoring observes only the remaining pool. Run the same policy
    /// checks, refresh and assignment as payment, on a disposable world.
    /// Ordinary units only debit their actual symbol. Life payment and
    /// restricted mana can run additional programs and need a full commit.
    pub(crate) fn preview_paid_pool(
        &self,
        request: &crate::mana_payment::ManaPaymentRequest,
    ) -> Result<Option<crate::player::ManaPool>, crate::effects::ExecutionError> {
        let payer = request.payer;
        let source = Some(request.source);
        let reason = request.reason;
        self.try_mana_spend_policy_for_reason(payer, source, reason)?;
        let mut staged = self.clone();
        staged
            .refresh_continuous_state()
            .map_err(crate::effects::ExecutionError::ContinuousDiscovery)?;
        let Some((units, plan)) = staged.mana_payment_plan(
            payer,
            source,
            &request.cost,
            request.x_value,
            reason,
            Some(&request.spend_policy),
            Some((
                request.allow_life_payment,
                request.preferences.prefer_life,
                request.life_payments,
            )),
        ) else {
            return Ok(None);
        };
        staged
            .refresh_continuous_state()
            .map_err(crate::effects::ExecutionError::ContinuousDiscovery)?;
        if plan.life_to_pay == 0 && let Some(player) = staged.player(payer)
            && player.restricted_mana.is_empty()
            && plan.pip_payments.iter().all(|payment| matches!(payment,
                ManaPipCommit::ManaUnit { index, .. } if units.get(*index).is_some_and(|unit| unit.restricted_index.is_none())))
        {
            let mut pool = player.mana_pool.clone();
            for payment in &plan.pip_payments {
                if let ManaPipCommit::ManaUnit { index, .. } = payment
                    && !pool.remove(units[*index].symbol, 1)
                {
                    return Ok(None);
                }
            }
            #[cfg(feature = "paranoid-invariants")]
            {
                let paid = staged.commit_mana_payment_plan_inner_with_outputs(
                    payer, source, reason, &units, &plan, &mut crate::decision::SelectFirstDecisionMaker,
                    None, None,
                )?;
                assert!(paid.is_some());
                assert_eq!(staged.player(payer).unwrap().mana_pool, pool);
            }
            return Ok(Some(pool));
        }
        let committed = staged.commit_mana_payment_plan_inner_with_outputs(
            payer,
            source,
            reason,
            &units,
            &plan,
            &mut crate::decision::SelectFirstDecisionMaker,
            None,
            None,
        )?;
        Ok(committed.and_then(|_| staged.player(payer).map(|player| player.mana_pool.clone())))
    }

    fn commit_mana_payment_plan(
        &mut self,
        payer: PlayerId,
        source: Option<ObjectId>,
        reason: crate::costs::PaymentReason,
        units: &[PayableManaUnit],
        plan: &ManaPaymentPlan,
    ) -> Result<bool, crate::effects::ExecutionError> {
        self.commit_mana_payment_plan_with_dm(
            payer,
            source,
            reason,
            units,
            plan,
            &mut crate::decision::SelectFirstDecisionMaker,
            None,
        )
    }
    fn commit_mana_payment_plan_with_dm(
        &mut self,
        payer: PlayerId,
        source: Option<ObjectId>,
        reason: crate::costs::PaymentReason,
        units: &[PayableManaUnit],
        plan: &ManaPaymentPlan,
        decision_maker: &mut dyn crate::decision::DecisionMaker,
        execution: Option<&crate::effects::ExecutionContextCheckpoint>,
    ) -> Result<bool, crate::effects::ExecutionError> {
        self.commit_mana_payment_plan_with_dm_and_outputs(
            payer,
            source,
            reason,
            units,
            plan,
            decision_maker,
            execution,
            execution.map(crate::effects::ExecutionContextCheckpoint::provenance),
        )
        .map(|paid| paid.is_some())
    }

    fn commit_mana_payment_plan_with_dm_and_outputs(
        &mut self,
        payer: PlayerId,
        source: Option<ObjectId>,
        reason: crate::costs::PaymentReason,
        units: &[PayableManaUnit],
        plan: &ManaPaymentPlan,
        decision_maker: &mut dyn crate::decision::DecisionMaker,
        execution: Option<&crate::effects::ExecutionContextCheckpoint>,
        payment_owner: Option<crate::provenance::ProvNodeId>,
    ) -> Result<Option<Vec<crate::effects::CompletedEffectOutputs>>, crate::effects::ExecutionError>
    {
        let checkpoint = self.clone();
        let result = (|| {
            self.refresh_continuous_state()
                .map_err(crate::effects::ExecutionError::ContinuousDiscovery)?;
            self.commit_mana_payment_plan_inner_with_outputs(
                payer,
                source,
                reason,
                units,
                plan,
                decision_maker,
                execution,
                payment_owner,
            )
        })();
        if !matches!(&result, Ok(Some(_))) {
            self.restore_execution_checkpoint(
                checkpoint,
                result.is_ok() && decision_maker.awaiting_choice(),
            );
        }
        result
    }

    fn commit_mana_payment_plan_inner_with_outputs(
        &mut self,
        payer: PlayerId,
        source: Option<ObjectId>,
        reason: crate::costs::PaymentReason,
        units: &[PayableManaUnit],
        plan: &ManaPaymentPlan,
        decision_maker: &mut dyn crate::decision::DecisionMaker,
        execution: Option<&crate::effects::ExecutionContextCheckpoint>,
        payment_owner: Option<crate::provenance::ProvNodeId>,
    ) -> Result<Option<Vec<crate::effects::CompletedEffectOutputs>>, crate::effects::ExecutionError>
    {
        let Some(player) = self.player(payer) else {
            return Ok(None);
        };
        let original_pool = player.mana_pool.clone();
        let original_restricted = player.restricted_mana.clone();
        let original_provenance = player.mana_source_provenance.clone();

        let selected = plan
            .pip_payments
            .iter()
            .filter_map(|payment| match payment {
                ManaPipCommit::ManaUnit { index, .. } => units.get(*index),
                ManaPipCommit::Life(_) => None,
            })
            .cloned()
            .collect::<Vec<_>>();
        let selected_count = plan
            .pip_payments
            .iter()
            .filter(|payment| matches!(payment, ManaPipCommit::ManaUnit { .. }))
            .count();
        if selected.len() != selected_count {
            return Ok(None);
        }
        let spent_units = selected
            .iter()
            .map(|unit| {
                self.prepare_spent_mana_unit(
                    unit.symbol,
                    unit.restricted_index
                        .and_then(|index| original_restricted.get(index))
                        .cloned(),
                    unit.provenance_index
                        .and_then(|index| original_provenance.get(index)),
                )
            })
            .collect::<Vec<_>>();
        let mut restricted_indices = selected
            .iter()
            .filter_map(|unit| unit.restricted_index)
            .collect::<Vec<_>>();
        let mut provenance_indices = selected
            .iter()
            .filter_map(|unit| unit.provenance_index)
            .collect::<Vec<_>>();
        restricted_indices.sort_unstable();
        restricted_indices.dedup();
        provenance_indices.sort_unstable();
        // Freeze the selected production-time evidence in original bank order,
        // one snapshot per spent unit (a counted record supplies several).
        // Life-payment additions may replenish equivalent provenance before
        // the cast tags publish; that does not undo these original spends.
        let spent_source_snapshots = provenance_indices
            .iter()
            .filter_map(|index| original_provenance.get(*index))
            .filter_map(|unit| unit.snapshot.clone())
            .collect::<Vec<_>>();
        // Units spent from each provenance record, highest index first.
        let mut provenance_spends: Vec<(usize, u64)> = Vec::new();
        for index in provenance_indices.into_iter().rev() {
            if let Some(entry) = provenance_spends.last_mut().filter(|entry| entry.0 == index) {
                entry.1 += 1;
            } else {
                provenance_spends.push((index, 1));
            }
        }

        let committed = if let Some(player) = self.player_mut(payer) {
            let mut removed_all = true;
            for unit in &selected {
                removed_all &= player.mana_pool.remove(unit.symbol, 1);
            }
            if removed_all {
                for index in restricted_indices.into_iter().rev() {
                    player.restricted_mana.remove(index);
                }
                for (index, count) in provenance_spends {
                    player.consume_mana_source_provenance(index, count);
                }
                player.trim_mana_source_provenance_to_pool();
            }
            removed_all
        } else {
            false
        };
        let mut outputs = Vec::new();
        let life_paid = if committed && plan.life_to_pay > 0 {
            let mut ctx = crate::effects::ExecutionContext::new(
                source.unwrap_or(ObjectId::from_raw(0)),
                payer,
                decision_maker,
            );
            if let Some(execution) = execution {
                execution.restore_ref(&mut ctx);
            } else if let Some(owner) = payment_owner {
                ctx.provenance = owner;
            }
            ctx.mana.payment_reason = Some(reason);
            if let Some(paid) =
                self.pay_life_with_context_and_outputs(payer, plan.life_to_pay, &mut ctx)?
            {
                outputs.push(paid);
                true
            } else {
                false
            }
        } else {
            committed
        };
        if !committed || !life_paid {
            if let Some(player) = self.player_mut(payer) {
                player.mana_pool = original_pool;
                player.restricted_mana = original_restricted;
                player.mana_source_provenance = original_provenance;
            }
            return Ok(None);
        }

        if reason == crate::costs::PaymentReason::CastSpell
            && let Some(allocation) = plan.x_allocation
            && let Some(source) = source
            && let Some(spell) = self.object_mut(source)
            && spell.zone == Zone::Stack
        {
            spell.mana_spent_on_x = Some(allocation);
        }

        outputs.extend(self.publish_spent_mana_units_with_outputs(
            payer,
            source,
            reason,
            payment_owner,
            spent_units,
        ));
        self.record_captured_mana_sources_spent_to_cast(source, reason, spent_source_snapshots);
        Ok(Some(outputs))
    }

    /// Freeze selected unit inputs before pool removal and payment additions.
    /// Retained production evidence takes precedence. For legacy units without
    /// it, capture the source at spending preparation rather than publication.
    fn prepare_spent_mana_unit(
        &self,
        symbol: crate::mana::ManaSymbol,
        restriction: Option<crate::ability::RestrictedManaUnit>,
        provenance: Option<&crate::player::ManaSourceProvenance>,
    ) -> SpentManaUnitCommit {
        let mana_source = restriction
            .as_ref()
            .map(|unit| unit.source)
            .or_else(|| provenance.map(|unit| unit.source))
            .unwrap_or_else(|| ObjectId::from_raw(0));
        let source_snapshot = provenance
            .and_then(|unit| unit.snapshot.clone())
            .or_else(|| {
                self.object(mana_source)
                    .map(|object| crate::snapshot::ObjectSnapshot::from_object(object, self))
            });
        SpentManaUnitCommit {
            symbol,
            restriction,
            mana_source,
            source_snapshot,
        }
    }

    fn publish_spent_mana_units_with_outputs(
        &mut self,
        payer: PlayerId,
        payment_source: Option<ObjectId>,
        reason: crate::costs::PaymentReason,
        payment_owner: Option<crate::provenance::ProvNodeId>,
        spent_units: Vec<SpentManaUnitCommit>,
    ) -> Vec<crate::effects::CompletedEffectOutputs> {
        let mut outputs = Vec::new();
        for spent in spent_units {
            outputs.push(self.publish_spent_mana_unit_with_outputs(
                payer,
                payment_source,
                reason,
                payment_owner,
                spent.symbol,
                spent.mana_source,
                spent.source_snapshot,
                spent.restriction,
            ));
        }
        outputs
    }

    fn apply_cast_spell_mana_bonus(
        &mut self,
        payer: PlayerId,
        payment_source: Option<ObjectId>,
        reason: crate::costs::PaymentReason,
        unit: &crate::ability::RestrictedManaUnit,
    ) {
        if reason != crate::costs::PaymentReason::CastSpell {
            return;
        }
        let Some(spell_id) = payment_source else {
            return;
        };
        let bonuses = unit
            .restrictions
            .iter()
            .filter_map(|restriction| match restriction {
                crate::ability::ManaUsageRestriction::CastSpellWithManaBonus {
                    filter,
                    condition: _,
                    grant_uncounterable,
                    enters_with_counters,
                    granted_abilities,
                    granted_keywords,
                    enters_with_counter_values,
                } if self.cast_spell_filter_matches_payment_source(
                    unit,
                    filter,
                    Some(spell_id),
                ) =>
                {
                    Some((
                        *grant_uncounterable,
                        enters_with_counters.clone(),
                        granted_abilities.clone(),
                        granted_keywords.clone(),
                        enters_with_counter_values.clone(),
                    ))
                }
                // Spending-restricted mana can carry the same riders ("and
                // that spell can't be countered", Cavern of Souls). They
                // apply only when the unit pays for a matching spell.
                crate::ability::ManaUsageRestriction::CastSpell {
                    card_types,
                    subtype_requirement,
                    grant_uncounterable,
                    enters_with_counters,
                    granted_abilities,
                    ..
                } if (*grant_uncounterable
                    || !enters_with_counters.is_empty()
                    || !granted_abilities.is_empty())
                    && self.cast_spell_mana_rule_matches_payment_source(
                        unit,
                        card_types,
                        subtype_requirement,
                        Some(spell_id),
                    ) =>
                {
                    Some((
                        *grant_uncounterable,
                        enters_with_counters.clone(),
                        granted_abilities
                            .iter()
                            .map(|ability| {
                                (
                                    ability.clone(),
                                    crate::ability::ManaSpendAbilityGrantDuration::UntilEndOfTurn,
                                )
                            })
                            .collect(),
                        Vec::new(),
                        Vec::new(),
                    ))
                }
                crate::ability::ManaUsageRestriction::CastSpellMatching {
                    filter,
                    grant_uncounterable,
                    enters_with_counters,
                    granted_abilities,
                    ..
                } if (*grant_uncounterable
                    || !enters_with_counters.is_empty()
                    || !granted_abilities.is_empty())
                    && self.cast_spell_filter_matches_payment_source(
                        unit,
                        filter,
                        Some(spell_id),
                    ) =>
                {
                    Some((
                        *grant_uncounterable,
                        enters_with_counters.clone(),
                        granted_abilities
                            .iter()
                            .map(|ability| {
                                (
                                    ability.clone(),
                                    crate::ability::ManaSpendAbilityGrantDuration::UntilEndOfTurn,
                                )
                            })
                            .collect(),
                        Vec::new(),
                        Vec::new(),
                    ))
                }
                _ => None,
            })
            .collect::<Vec<_>>();

        for (
            grant_uncounterable,
            enters_with_counters,
            granted_abilities,
            granted_keywords,
            enters_with_counter_values,
        ) in bonuses
        {
            for (counter_type, count) in enters_with_counter_values {
                let ability =
                    crate::static_abilities::StaticAbility::enters_with_counters_value(
                        counter_type,
                        count,
                    );
                self.install_authored_object_ability(
                    spell_id,
                    crate::ability::Ability::static_ability(ability),
                    AuthoredAbilityDuplicatePolicy::PreserveAll,
                );
            }
            if grant_uncounterable {
                let ability = crate::static_abilities::StaticAbility::uncounterable();
                self.grant_temporary_static_ability_payload_to_object_until_end_of_turn(
                    spell_id,
                    ability.id(),
                    Some(ability),
                );
            }
            for (counter_type, count) in enters_with_counters {
                let ability = crate::static_abilities::StaticAbility::enters_with_counters(
                    counter_type,
                    count,
                );
                self.install_authored_object_ability(
                    spell_id,
                    crate::ability::Ability::static_ability(ability),
                    AuthoredAbilityDuplicatePolicy::PreserveAll,
                );
            }
            for (ability, duration) in granted_abilities {
                match duration {
                    crate::ability::ManaSpendAbilityGrantDuration::UntilEndOfTurn => self
                        .grant_temporary_static_ability_to_object_until_end_of_turn(
                            spell_id, ability,
                        ),
                    crate::ability::ManaSpendAbilityGrantDuration::UntilYourNextTurn => {
                        let expires_end_of_turn = self.next_turn_number_if_player_stayed(payer);
                        self.grant_temporary_static_ability_to_object_through_turn(
                            spell_id,
                            ability,
                            expires_end_of_turn,
                        );
                    }
                    crate::ability::ManaSpendAbilityGrantDuration::Indefinitely => {
                        // The spell keeps the ability as it becomes a
                        // permanent and for as long as that permanent
                        // remains (Hall of the Bandit Lord).
                        let acquired_at = self.effect_store.continuous_effects.next_timestamp();
                        if let Some(object) = self.object_mut(spell_id) {
                            object.temporary_static_ability_grants.push_at_timestamp(
                                crate::object::TemporaryStaticAbilityGrant {
                                    ability,
                                    ability_payload: None,
                                    expires_end_of_turn: None, functions_on_stack: false
                                },
                                acquired_at,
                            );
                        }
                    }
                }
            }
            for keyword in granted_keywords {
                match keyword {
                    crate::ability::ManaSpendGrantedKeyword::Riot => {
                        self.install_authored_object_ability(
                            spell_id,
                            crate::cards::builders::riot_ability(),
                            AuthoredAbilityDuplicatePolicy::PreserveAll,
                        );
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn publish_spent_mana_unit_with_outputs(
        &mut self,
        payer: PlayerId,
        payment_source: Option<ObjectId>,
        reason: crate::costs::PaymentReason,
        payment_owner: Option<crate::provenance::ProvNodeId>,
        symbol: crate::mana::ManaSymbol,
        mana_source: ObjectId,
        source_snapshot: Option<crate::snapshot::ObjectSnapshot>,
        restriction: Option<crate::ability::RestrictedManaUnit>,
    ) -> crate::effects::CompletedEffectOutputs {
        // Preserve the production-time snow property and the actual color of
        // each spent unit; later changes to the mana source cannot alter it.
        if reason == crate::costs::PaymentReason::CastSpell
            && source_snapshot.as_ref().is_some_and(|snapshot| {
                snapshot.supertypes.contains(&crate::types::Supertype::Snow)
            })
            && let Some(spell) = payment_source.and_then(|id| self.object_mut(id))
        {
            spell.snow_mana_spent_to_cast.add(symbol, 1);
        }
        // Only a delayed on-spend payload uses the paid object's LKI.
        // Capture before publication and bonuses, as for the full event.
        let payment_snapshot = payment_source
            .filter(|_| restriction.as_ref().is_some_and(|unit|
                unit.restrictions.iter().any(|rule| matches!(rule,
                    crate::ability::ManaUsageRestriction::PaymentTransaction { on_spend, .. }
                        if !on_spend.is_empty()))))
            .and_then(|source| self.object(source))
            .map(|object| crate::snapshot::ObjectSnapshot::from_object(object, self));
        let event_provenance = self
            .provenance_graph_mut()
            .alloc_root_event(crate::events::EventKind::ManaSpent);
        let event = crate::triggers::TriggerEvent::new_with_provenance(
            crate::events::ManaUnitSpentEvent {
                player: payer,
                mana_source,
                payment_source,
                payment_owner,
                symbol,
                purpose: reason.mana_payment_purpose(),
                source_snapshot: source_snapshot.clone(),
            },
            event_provenance,
        );
        self.queue_trigger_event(event_provenance, event.clone());

        let Some(restriction) = restriction else {
            return crate::effects::CompletedEffectOutputs::aggregate_only(
                crate::effect::EffectOutcome::count(1).with_events(vec![event]),
            );
        };
        self.apply_cast_spell_mana_bonus(payer, payment_source, reason, &restriction);
        for payload in restriction
            .restrictions
            .iter()
            .filter_map(|restriction| match restriction {
                crate::ability::ManaUsageRestriction::PaymentTransaction { on_spend, .. } => {
                    Some(on_spend.as_slice())
                }
                _ => None,
            })
            .flatten()
        {
            if !self.mana_payment_predicate_matches(
                &restriction,
                &payload.predicate,
                payment_source,
                reason,
                None,
            ) {
                continue;
            }
            let ability = crate::ability::TriggeredAbility {
                trigger: crate::triggers::Trigger::custom(
                    "mana_unit_spent_payload",
                    "When you spend this mana".to_string(),
                ),
                effects: payload.effects.clone(),
                choices: payload.choices.clone(),
                intervening_if: None,
                presentation_label: None,
            };
            let trigger_identity = crate::triggers::compute_trigger_identity(&ability);
            let mut tagged_objects = std::collections::HashMap::new();
            if let Some(snapshot) = payment_snapshot.clone() {
                tagged_objects.insert(
                    crate::tag::TagKey::from(ironsmith_core::MANA_PAID_OBJECT_TAG),
                    vec![snapshot],
                );
            }
            self.defer_trigger_entries([crate::triggers::TriggeredAbilityEntry {
                linked_exile_owner: None,
                source_number_owner: None,
                source: mana_source,
                // CR 603.7e: the controller of the mana ability that made this
                // mana controls the delayed trigger, not its source's controller.
                controller: restriction.source_controller.unwrap_or_else(|| {
                    source_snapshot
                        .as_ref()
                        .map(|snapshot| snapshot.controller)
                        .unwrap_or(payer)
                }),
                x_value: payment_snapshot
                    .as_ref()
                    .and_then(|snapshot| snapshot.x_value),
                event_value_amount: None,
                ability,
                triggering_event: event.clone(),
                source_stable_id: source_snapshot
                    .as_ref()
                    .map(|snapshot| snapshot.stable_id)
                    .unwrap_or_else(|| crate::ids::StableId::from(mana_source)),
                source_name: source_snapshot
                    .as_ref()
                    .map(|snapshot| snapshot.name.clone())
                    .unwrap_or_else(|| "mana ability".to_string()),
                source_snapshot: source_snapshot.clone(),
                tagged_objects,
                source_kind: crate::triggers::TriggeredAbilitySourceKind::Object,
                trigger_identity,
            }]);
        }
        crate::effects::CompletedEffectOutputs::aggregate_only(
            crate::effect::EffectOutcome::count(1).with_events(vec![event]),
        )
    }

    fn record_captured_mana_sources_spent_to_cast(
        &mut self,
        source: Option<ObjectId>,
        reason: crate::costs::PaymentReason,
        spent: Vec<crate::snapshot::ObjectSnapshot>,
    ) {
        if reason != crate::costs::PaymentReason::CastSpell || spent.is_empty() {
            return;
        }
        let Some(spell_id) = source else {
            return;
        };
        let Some(spell) = self.object_mut(spell_id) else {
            return;
        };
        spell
            .cast_tagged_objects
            .entry(crate::tag::TagKey::from(
                ironsmith_core::MANA_SOURCES_SPENT_TO_CAST_TAG,
            ))
            .or_default()
            .extend(spent);
    }

    fn chosen_color_activation_mana_restriction(
        &self,
        source: ObjectId,
        cost: &crate::mana::ManaCost,
        reason: crate::costs::PaymentReason,
    ) -> Option<crate::mana::ManaSymbol> {
        fn contains_mana_cost(
            total: &crate::cost::TotalCost,
            mana: &crate::mana::ManaCost,
        ) -> bool {
            if let Some(branches) = total.as_one_of() {
                return branches
                    .iter()
                    .any(|branch| contains_mana_cost(branch, mana));
            }
            total
                .costs()
                .iter()
                .any(|component| component.mana_cost_ref().is_some_and(|cost| cost == mana))
        }
        if !reason.is_non_mana_ability() {
            return None;
        }

        let object = self.object(source)?;
        let has_restricted_activation = object.abilities.iter().any(|ability| {
            let crate::ability::AbilityKind::Activated(activated) = &ability.kind else {
                return false;
            };
            contains_mana_cost(&activated.mana_cost, cost)
                && activated.additional_restrictions.iter().any(|restriction| {
                    restriction.eq_ignore_ascii_case(
                        "spend only mana of the chosen color to activate this ability",
                    )
                })
        });

        has_restricted_activation.then(|| {
            self.chosen_color(source)
                .map(crate::mana::ManaSymbol::from_color)
        })?
    }

    /// Gets a reference to a player by ID.
    pub fn player(&self, id: PlayerId) -> Option<&Player> {
        self.player_last_known_information(id)
    }

    /// Gets a mutable reference to a player by ID.
    pub fn player_mut(&mut self, id: PlayerId) -> Option<&mut Player> {
        self.mark_continuous_state_dirty();
        self.players.get_mut(id.index())
    }

    /// Mutate only a player's mana pool and its unit restrictions/provenance.
    /// The closure must not change life, zones, counters, or other player state.
    /// Unrelated dirty state is never cleared by this narrower mutation path.
    pub(crate) fn with_player_mana_mut<R>(
        &mut self,
        id: PlayerId,
        update: impl FnOnce(&mut Player) -> R,
    ) -> Option<R> {
        let retain =
            self.continuous_state_is_clean() && !self.runtime_cache.derived_state_read_mana.get();
        if !retain {
            self.mark_continuous_state_dirty();
        }
        let result = update(self.players.get_mut(id.index())?);
        if retain {
            // A mana-only mutation cannot invalidate this board's proven
            // insensitive characteristics. Acknowledge its tracked cursor so
            // later reads retain both the cache and its characteristic epoch.
            *self.runtime_cache.observed_players.borrow_mut() = Some(self.players.cursor());
        }
        Some(result)
    }

    pub fn player_speed(&self, id: PlayerId) -> Option<u8> {
        self.player(id).and_then(|player| player.speed)
    }

    pub fn has_max_speed(&self, id: PlayerId) -> bool {
        self.player_speed(id).is_some_and(|speed| speed >= 4)
    }

    pub fn start_engines(&mut self, id: PlayerId) -> bool {
        self.player_mut(id)
            .is_some_and(|player| player.start_engines())
    }

    pub fn increase_speed(&mut self, id: PlayerId, amount: u32) -> u32 {
        self.player_mut(id)
            .map(|player| player.increase_speed(amount))
            .unwrap_or(0)
    }

    pub fn reduce_speed(&mut self, id: PlayerId, amount: u32, minimum: u8) -> u32 {
        self.player_mut(id)
            .map(|player| player.reduce_speed(amount, minimum))
            .unwrap_or(0)
    }

    pub fn speed_increase_triggered_this_turn(&self, id: PlayerId) -> bool {
        self.combat_transients
            .speed_increase_triggered_this_turn
            .contains(&id)
    }

    pub fn mark_speed_increase_triggered_this_turn(&mut self, id: PlayerId) {
        self.combat_transients_mut()
            .speed_increase_triggered_this_turn
            .insert(id);
    }

    /// Designate an object as a commander for a player.
    ///
    /// This sets the commander status on the game state and adds it to the player's commander list.
    pub fn set_as_commander(&mut self, object_id: ObjectId, owner: PlayerId) {
        let identity = self.object(object_id).map_or(object_id, |object| object.stable_id.object_id());
        self.set_commander(object_id);
        if let Some(player) = self.player_mut(owner) {
            player.add_commander(identity);
        }
        self.record_commander_color_identity(owner, identity, object_id);
    }

    /// Fix a commander's color identity as it is designated (CR 903.4a):
    /// later changes to the object (face-down, copy exceptions, added colors)
    /// don't change it. `card_object` is the object representing the card now.
    pub fn record_commander_color_identity(
        &mut self,
        owner: PlayerId,
        commander_id: ObjectId,
        card_object: ObjectId,
    ) {
        let Some(object) = self.object(card_object) else {
            return;
        };
        let identity = self.commander_object_color_identity(object);
        let printed = object.card;
        let stable_id = object.stable_id;
        if let Some(color) = self.chosen_color(card_object)
            && object.abilities.iter().any(|ability| matches!(
                &ability.kind,
                crate::ability::AbilityKind::Static(ability)
                    if matches!(ability.pregame_action_kind(),
                        Some(crate::static_abilities::PregameActionKind::ChooseColor))
            ))
        {
            self.commander_tracking_mut().pregame_colors.insert(stable_id, color);
        }
        if let Some(player) = self.player_mut(owner) {
            player
                .commander_color_identities
                .insert(commander_id, identity);
            if let Some(printed) = printed {
                player.commander_printed_cards.insert(commander_id, printed);
            }
        }
    }

    /// Enable or disable the CR 704.6c commander-damage state-based action.
    pub fn set_commander_damage_loss_enabled(&mut self, enabled: bool) {
        self.commander_damage_loss_enabled = enabled;
    }

    pub fn commander_damage_loss_enabled(&self) -> bool {
        self.commander_damage_loss_enabled
    }

    /// Set how much combat damage from a single commander makes a player lose.
    pub fn set_commander_damage_loss_threshold(&mut self, threshold: u32) {
        self.commander_damage_loss_threshold = threshold;
    }

    pub fn commander_damage_loss_threshold(&self) -> u32 {
        self.commander_damage_loss_threshold
    }

    /// Resolve a commander's stable identity from either its original or current object ID.
    pub fn commander_identity(&self, obj_id: ObjectId) -> Option<ObjectId> {
        if self
            .players
            .iter()
            .any(|player| player.commanders.contains(&obj_id))
        {
            return Some(obj_id);
        }

        let obj = self.object(obj_id)?;
        let stable_identity = obj.stable_id.object_id();
        if self
            .players
            .iter()
            .any(|player| player.commanders.contains(&stable_identity))
        {
            return Some(stable_identity);
        }

        // CR 903.3c: a commander that is a component of a merged permanent
        // keeps its commander designation even when it is not the top
        // component and therefore does not supply the permanent's stable id.
        let merged_identity = self.merged_permanent(obj.stable_id).and_then(|merged| {
            merged.components.iter().find_map(|component| {
                let identity = component.object.stable_id.object_id();
                (component.is_commander
                    || self
                        .players
                        .iter()
                        .any(|player| player.commanders.contains(&identity)))
                .then_some(identity)
            })
        });
        if merged_identity.is_some() {
            return merged_identity;
        }

        // CR 903.3b: a commander melded with the other card of its meld pair
        // makes the melded permanent that player's commander.
        self.melded_permanent_commander_component(obj.stable_id)
    }

    /// The commander identity of a card that is part of the melded permanent
    /// with this stable id (CR 903.3b), if any.
    fn melded_permanent_commander_component(&self, stable_id: StableId) -> Option<ObjectId> {
        self.melded_permanent(stable_id).and_then(|melded| {
            melded.components.iter().find_map(|component| {
                let identity = component.stable_id.object_id();
                self.players
                    .iter()
                    .any(|player| player.commanders.contains(&identity))
                    .then_some(identity)
            })
        })
    }

    /// Resolve the current object ID for a stored commander identity.
    pub fn current_commander_object(&self, commander_id: ObjectId) -> Option<ObjectId> {
        if self.object(commander_id).is_some() {
            return Some(commander_id);
        }

        self.find_object_by_stable_id(StableId::from(commander_id))
            .or_else(|| {
                self.battlefield.iter().copied().find(|permanent_id| {
                    let Some(permanent) = self.object(*permanent_id) else {
                        return false;
                    };
                    self.merged_permanent(permanent.stable_id)
                        .is_some_and(|merged| {
                            merged.components.iter().any(|component| {
                                component.object.stable_id.object_id() == commander_id
                            })
                        })
                        // CR 903.3b: the melded permanent is the commander.
                        || self
                            .melded_permanent(permanent.stable_id)
                            .is_some_and(|melded| {
                                melded.components.iter().any(|component| {
                                    component.stable_id.object_id() == commander_id
                                })
                            })
                })
            })
    }

    /// Resolve the destination for a commander moving to hand or library.
    ///
    /// For all other zone changes, this returns `requested_zone` unchanged.
    pub fn resolve_commander_move_destination(
        &self,
        object_id: ObjectId,
        requested_zone: Zone,
        decision_maker: &mut (impl crate::decision::DecisionMaker + ?Sized),
    ) -> Zone {
        let destination_text = match requested_zone {
            Zone::Hand => "putting it into its owner's hand",
            Zone::Library => "putting it into its owner's library",
            _ => return requested_zone,
        };

        // A merged or melded permanent moves as one object, then its
        // components become separate new objects. CR 730.3d, 903.9b and
        // 903.9c let only the commander component use the hand/library
        // command-zone replacement; see `prepare_merged_component_destinations`.
        if self.object(object_id).is_some_and(|object| {
            self.merged_permanent(object.stable_id).is_some()
                || self.melded_permanent(object.stable_id).is_some()
        }) {
            return requested_zone;
        }

        if !self.is_commander(object_id) {
            return requested_zone;
        }

        let Some(obj) = self.object(object_id) else {
            return requested_zone;
        };
        let owner = obj.owner;
        let name = obj.name.to_string();
        let choice_ctx = crate::decisions::context::BooleanContext::new(
            owner,
            Some(object_id),
            format!("move it to the command zone instead of {destination_text}"),
        )
        .with_source_name(name);

        if decision_maker.decide_boolean(self, &choice_ctx) {
            Zone::Command
        } else {
            requested_zone
        }
    }

    /// Resolve hand/library commander replacement choices independently for
    /// the physical components of a merged or melded permanent.
    pub(crate) fn prepare_merged_component_destinations(
        &mut self,
        object_id: ObjectId,
        requested_zone: Zone,
        decision_maker: &mut (impl crate::decision::DecisionMaker + ?Sized),
    ) {
        if !matches!(requested_zone, Zone::Hand | Zone::Library) {
            return;
        }
        let Some(stable_id) = self.object(object_id).map(|object| object.stable_id) else {
            return;
        };
        // (is_commander, owner, name) for each physical component, in the
        // order the split creates the new objects.
        let components: Vec<(bool, PlayerId, String)> =
            if let Some(merged) = self.merged_permanent(stable_id) {
                merged
                    .components
                    .iter()
                    .map(|component| {
                        let commander_identity = component.object.stable_id.object_id();
                        (
                            component.is_commander
                                || self
                                    .players
                                    .iter()
                                    .any(|player| player.commanders.contains(&commander_identity)),
                            component.object.owner,
                            component.object.name.to_string(),
                        )
                    })
                    .collect()
            } else if let Some(melded) = self.melded_permanent(stable_id) {
                // CR 903.9c: only the meld card that is a commander may go to
                // the command zone; the other card goes to hand/library.
                melded
                    .components
                    .iter()
                    .map(|component| {
                        let commander_identity = component.stable_id.object_id();
                        (
                            self.players
                                .iter()
                                .any(|player| player.commanders.contains(&commander_identity)),
                            component.owner,
                            component.name.clone(),
                        )
                    })
                    .collect()
            } else {
                return;
            };

        let mut destinations = Vec::with_capacity(components.len());
        for (is_commander, owner, name) in components {
            if !is_commander {
                destinations.push(requested_zone);
                continue;
            }
            let destination_text = match requested_zone {
                Zone::Hand => "putting it into its owner's hand",
                Zone::Library => "putting it into its owner's library",
                _ => unreachable!(),
            };
            let choice = crate::decisions::context::BooleanContext::new(
                owner,
                Some(object_id),
                format!("move it to the command zone instead of {destination_text}"),
            )
            .with_source_name(name);
            destinations.push(if decision_maker.decide_boolean(self, &choice) {
                Zone::Command
            } else {
                requested_zone
            });
        }
        self.commander_tracking_mut()
            .pending_merged_component_destinations
            .insert(stable_id, destinations);
    }

    /// Move an object while applying commander hand/library replacement choices.
    pub fn move_object_with_commander_options(
        &mut self,
        object_id: ObjectId,
        requested_zone: Zone,
        cause: crate::events::cause::EventCause,
        decision_maker: &mut (impl crate::decision::DecisionMaker + ?Sized),
    ) -> Option<(ObjectId, Zone)> {
        let final_zone =
            self.resolve_commander_move_destination(object_id, requested_zone, decision_maker);
        self.prepare_merged_component_destinations(object_id, final_zone, decision_maker);
        self.move_object(object_id, final_zone, cause)
            .map(|new_id| (new_id, final_zone))
    }

    /// Returns how many times a commander has been cast from the command zone.
    pub fn commander_cast_count(&self, commander_id: ObjectId) -> u32 {
        let identity = self
            .commander_identity(commander_id)
            .unwrap_or(commander_id);
        self.commander_tracking
            .commander_casts_from_command_zone
            .get(&identity)
            .copied()
            .unwrap_or(0)
    }

    /// Returns how many times all of a player's commanders have been cast from the command zone.
    pub fn commander_cast_count_for_player(&self, player_id: PlayerId) -> u32 {
        let Some(player) = self.player(player_id) else {
            return 0;
        };

        player
            .get_commanders()
            .iter()
            .copied()
            .map(|commander_id| self.commander_cast_count(commander_id))
            .fold(0u32, u32::saturating_add)
    }

    /// Returns how many times a player has cast any commander from the
    /// command zone this game ("each time you've cast a commander from the
    /// command zone this game"), regardless of who owns that commander.
    pub fn commanders_cast_from_command_zone_by(&self, caster: PlayerId) -> u32 {
        self.commander_tracking
            .commander_casts_from_command_zone_by_player
            .get(&caster)
            .copied()
            .unwrap_or(0)
    }

    /// Records that `caster` cast a commander from the command zone, both
    /// for the commander's own count and for the caster's tally.
    pub fn record_commander_cast_from_command_zone_by(
        &mut self,
        commander_id: ObjectId,
        caster: PlayerId,
    ) {
        if self.commander_identity(commander_id).is_some() {
            let tally = self
                .commander_tracking_mut()
                .commander_casts_from_command_zone_by_player
                .entry(caster)
                .or_insert(0);
            *tally = tally.saturating_add(1);
        }
        self.record_commander_cast_from_command_zone(commander_id);
    }

    /// Records that a commander was cast from the command zone.
    pub fn record_commander_cast_from_command_zone(&mut self, commander_id: ObjectId) {
        if let Some(identity) = self.commander_identity(commander_id) {
            let tally = self
                .commander_tracking_mut()
                .commander_casts_from_command_zone
                .entry(identity)
                .or_insert(0);
            *tally = tally.saturating_add(1);
            // Commander-cast counts are read by dynamic continuous effects
            // (for example Commander's Insignia).  They do not change an
            // object's characteristics directly, so invalidate the cached
            // static effects explicitly when the count changes.
            self.mark_continuous_state_dirty();
        }
    }

    /// Records combat damage dealt to a player by a commander.
    pub fn record_commander_damage(
        &mut self,
        player_id: PlayerId,
        commander_id: ObjectId,
        amount: u32,
    ) {
        if amount == 0 {
            return;
        }
        let Some(identity) = self.commander_identity(commander_id) else {
            return;
        };
        if let Some(player) = self.player_mut(player_id) {
            player.record_commander_damage(identity, amount);
        }
    }

    /// Returns true if this exact commander object already declined moving to command zone.
    pub fn commander_command_zone_move_declined(&self, object_id: ObjectId) -> bool {
        self.commander_tracking
            .declined_command_zone_moves
            .contains(&object_id)
    }

    /// Mark this commander object as having declined the current command-zone move.
    pub fn decline_commander_command_zone_move(&mut self, object_id: ObjectId) {
        self.commander_tracking_mut()
            .declined_command_zone_moves
            .insert(object_id);
    }

    /// Set the current initiative designation holder.
    ///
    /// Use `None` to clear the designation.
    pub fn set_initiative(&mut self, initiative: Option<PlayerId>) {
        if initiative.is_some() && initiative != self.initiative() {
            self.record_ui_effect_event("initiative", initiative, None, Vec::new(), None, None);
        }
        self.update_designations(|d| d.initiative = initiative);
    }

    /// Reconcile any Ring-bearers that are no longer valid.
    pub fn reconcile_ring_bearers(&mut self) {
        let player_ids = self
            .players
            .iter()
            .map(|player| player.id)
            .collect::<Vec<_>>();
        for player in player_ids {
            self.reconcile_ring_bearer(player);
        }
    }

    /// Reconcile one player's Ring-bearer state against the live battlefield.
    pub fn reconcile_ring_bearer(&mut self, player: PlayerId) {
        if self.current_ring_bearer(player).is_some() {
            return;
        }
        self.clear_ring_bearer(player);
    }

    /// Returns how many times the Ring has tempted this player this game.
    pub fn ring_temptations(&self, player: PlayerId) -> u32 {
        self.player(player)
            .map(|player| player.ring_temptations)
            .unwrap_or(0)
    }

    /// Returns the unlocked Ring tier for this player, capped at four.
    pub fn ring_level(&self, player: PlayerId) -> u32 {
        self.ring_temptations(player).min(4)
    }

    /// Returns the player's current Ring-bearer if it is still valid.
    pub fn current_ring_bearer(&self, player: PlayerId) -> Option<ObjectId> {
        let bearer = self.player(player)?.ring_bearer?;
        if !self.battlefield.contains(&bearer) {
            return None;
        }
        if self.current_controller(bearer) != Some(player) {
            return None;
        }
        // CR 701.54a–b: creature type is required when choosing a bearer,
        // not for retaining the permanent's designation afterwards.
        Some(bearer)
    }

    /// Increments the number of times the Ring has tempted the player.
    pub fn increment_ring_temptations(&mut self, player: PlayerId) {
        if let Some(player_state) = self.player_mut(player) {
            player_state.ring_temptations = player_state.ring_temptations.saturating_add(1);
        }
    }

    /// Clear the player's current Ring-bearer designation.
    pub fn clear_ring_bearer(&mut self, player: PlayerId) {
        let previous = self
            .player(player)
            .and_then(|player_state| player_state.ring_bearer);
        if let Some(player_state) = self.player_mut(player) {
            player_state.ring_bearer = None;
            player_state.ring_legendary_added = None;
        }
        if previous.is_some() {
            self.mark_continuous_state_dirty();
        }
    }

    /// Set the player's Ring-bearer designation to the given creature.
    ///
    /// "Your Ring-bearer is legendary" is derived in layer 4 from this
    /// designation (CR 701.54c); it is not written into the copiable
    /// supertypes (CR 701.54b).
    pub fn set_ring_bearer(&mut self, player: PlayerId, bearer: ObjectId) {
        self.clear_ring_bearer(player);

        if let Some(player_state) = self.player_mut(player) {
            player_state.ring_bearer = Some(bearer);
            player_state.ring_legendary_added = None;
        }
        self.mark_continuous_state_dirty();
    }

    /// Returns true if the given player is currently the monarch.
    pub fn is_monarch(&self, player: PlayerId) -> bool {
        self.monarch() == Some(player)
    }

    /// Returns true if the given player currently has the initiative.
    pub fn has_initiative(&self, player: PlayerId) -> bool {
        self.initiative() == Some(player)
    }

    /// Returns the player's active dungeon progress, if any.
    pub fn active_dungeon(&self, player: PlayerId) -> Option<&ActiveDungeonProgress> {
        self.auxiliary_tracking.active_dungeons.get(&player)
    }

    /// Set the player's active dungeon progress.
    pub fn set_active_dungeon(&mut self, player: PlayerId, progress: ActiveDungeonProgress) {
        self.auxiliary_tracking_mut()
            .active_dungeons
            .insert(player, progress);
    }

    /// Clear the player's active dungeon progress.
    pub fn clear_active_dungeon(&mut self, player: PlayerId) {
        self.auxiliary_tracking_mut()
            .active_dungeons
            .remove(&player);
    }

    /// Record that the player completed the named dungeon.
    pub fn record_completed_dungeon(&mut self, player: PlayerId, dungeon_name: impl Into<String>) {
        self.auxiliary_tracking_mut()
            .completed_dungeons
            .entry(player)
            .or_default()
            .push(dungeon_name.into());
        // Completion is a persistent input to conditional static abilities.
        // Auxiliary tracking alone does not invalidate their cached snapshot.
        self.mark_continuous_state_dirty();
    }

    /// Returns the names of dungeons the player has completed this game.
    pub fn completed_dungeons(&self, player: PlayerId) -> &[String] {
        self.auxiliary_tracking
            .completed_dungeons
            .get(&player)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// Returns true if the player has completed one or more dungeons this game.
    pub fn has_completed_dungeon(&self, player: PlayerId) -> bool {
        !self.completed_dungeons(player).is_empty()
    }

    /// Returns true if the player has completed the named dungeon this game.
    pub fn has_completed_named_dungeon(&self, player: PlayerId, dungeon_name: &str) -> bool {
        self.completed_dungeons(player)
            .iter()
            .any(|completed| completed.eq_ignore_ascii_case(dungeon_name))
    }

    /// Returns the count of differently named dungeons the player has completed this game.
    pub fn completed_different_dungeon_names_count(&self, player: PlayerId) -> usize {
        let mut seen = HashSet::new();
        for completed in self.completed_dungeons(player) {
            seen.insert(completed.to_ascii_lowercase());
        }
        seen.len()
    }

    /// Returns true if the given player has the city's blessing designation.
    pub fn has_citys_blessing(&self, player: PlayerId) -> bool {
        self.auxiliary_tracking.citys_blessing.contains(&player)
    }

    /// Permanently grant a player the city's blessing designation.
    pub fn grant_citys_blessing(&mut self, player: PlayerId) -> bool {
        let granted = self.auxiliary_tracking_mut().citys_blessing.insert(player);
        if granted {
            self.mark_continuous_state_dirty();
        }
        granted
    }

    /// Returns true if the given player has an enduring story (Storied).
    pub fn has_enduring_story(&self, player: PlayerId) -> bool {
        self.auxiliary_tracking.enduring_story.contains(&player)
    }

    /// Permanently grant a player an enduring story.
    pub fn grant_enduring_story(&mut self, player: PlayerId) -> bool {
        let granted = self.auxiliary_tracking_mut().enduring_story.insert(player);
        if granted {
            self.mark_continuous_state_dirty();
        }
        granted
    }

    /// Returns all object IDs in a given zone.
    pub fn objects_in_zone(&self, zone: Zone) -> Vec<ObjectId> {
        self.zone_ids(zone).collect()
    }

    pub fn zone_ids(&self, zone: Zone) -> Box<dyn Iterator<Item = ObjectId> + '_> {
        match zone {
            Zone::Battlefield => Box::new(self.battlefield.iter().copied()),
            Zone::Graveyard => Box::new(
                self.players
                    .iter()
                    .flat_map(|player| player.graveyard.iter().copied()),
            ),
            Zone::Hand => Box::new(
                self.players
                    .iter()
                    .flat_map(|player| player.hand.iter().copied()),
            ),
            Zone::Library => Box::new(
                self.players
                    .iter()
                    .flat_map(|player| player.library.iter().copied()),
            ),
            Zone::OutsideGame => Box::new(
                self.players
                    .iter()
                    .flat_map(|player| player.sideboard.iter().copied()),
            ),
            Zone::Stack => Box::new(self.stack.iter().map(|entry| entry.object_id)),
            Zone::Exile => Box::new(self.exile.iter().copied()),
            Zone::Command => Box::new(self.command_zone.iter().copied()),
            Zone::Ante => Box::new(self.ante.iter().copied()),
        }
    }

    /// Returns all object IDs in deterministic order.
    pub fn object_ids_in_deterministic_order(&self) -> Vec<ObjectId> {
        // Without merged permanents the order is the sorted membership, which
        // changes only as objects enter or leave the map.
        let merged = !self.commander_tracking.merged_permanents.is_empty();
        if !merged
            && let Some((revision, ids)) = self.runtime_cache.deterministic_object_ids.borrow().as_ref()
            && *revision == self.object_membership_revision
        {
            return ids.as_ref().clone();
        }
        let ids = self.compute_object_ids_in_deterministic_order();
        if !merged {
            *self.runtime_cache.deterministic_object_ids.borrow_mut() =
                Some((self.object_membership_revision, Arc::new(ids.clone())));
        }
        ids
    }

    /// Add every possible recipient of identity-bound effects, including
    /// earlier parts of the same group (CR 613.6). Re-read the target IDs
    /// on every query. A broad filter requires the normal board scan.
    pub(crate) fn static_ability_can_replace(
        sa: &crate::static_abilities::StaticAbility,
        source: ObjectId,
        controller: PlayerId,
    ) -> bool {
        sa.generate_replacement_effect(source, controller).is_some()
            || matches!(
                sa.keyword_marker_mechanic(),
                Some(ironsmith_core::KeywordMarkerMechanic::ExileOnStackExitIfCastFrom { .. })
            )
    }

    pub(crate) fn can_grant_replacement_ability(
        modification: &crate::continuous::Modification,
        source: ObjectId,
        controller: PlayerId,
    ) -> bool {
        use crate::continuous::{Layer, Modification};
        match modification.layer() {
            Layer::Copy | Layer::Text => true,
            Layer::Ability => match modification {
                Modification::AddAbility(sa) => Self::static_ability_can_replace(sa, source, controller),
                Modification::AddAbilityGeneric(ability) => matches!(
                    &ability.kind,
                    crate::ability::AbilityKind::Static(sa)
                        if Self::static_ability_can_replace(sa, source, controller)
                ),
                Modification::SetAbilities(_) | Modification::CopyStaticAbilityVariants { .. } => true,
                _ => false,
            },
            Layer::Control | Layer::Type | Layer::Color | Layer::PowerToughness => false,
        }
    }

    fn with_effect_recipients(
        &self,
        mut ids: Arc<Vec<ObjectId>>,
        effects: &[ContinuousEffect],
        hidden_only: bool,
        for_replacements: bool,
    ) -> Option<Arc<Vec<ObjectId>>> {
        use crate::continuous::{EffectSourceType, EffectTarget};
        let mut insert_candidate = |effect: &ContinuousEffect, id: ObjectId| {
            if let Err(index) = ids.binary_search(&id)
                && let Some(object) = self.object(id)
                && !crate::continuous::effect_target_definitely_excludes_object(
                    effect,
                    object,
                    &self.objects,
                )
            {
                Arc::make_mut(&mut ids).insert(index, id);
            }
        };
        for effect in effects {
            if for_replacements
                && !Self::can_grant_replacement_ability(
                    &effect.modification,
                    effect.source,
                    effect.controller,
                )
            {
                continue;
            }
            if hidden_only && crate::continuous::excludes_inert_zones(effect, &self.objects) {
                continue;
            }
            let attached_target;
            let candidates: &[ObjectId] = match (&effect.source_type, &effect.applies_to) {
                (EffectSourceType::Resolution { locked_targets }, _) => locked_targets.as_slice(),
                (_, EffectTarget::Specific(id)) => std::slice::from_ref(id),
                (_, EffectTarget::Source) => std::slice::from_ref(&effect.source),
                (_, EffectTarget::AttachedTo(source_id)) => {
                    if let Some(crate::object::AttachmentTarget::Object(target_id)) =
                        self.object(*source_id).and_then(|s| s.attached_to)
                    {
                        attached_target = target_id;
                        std::slice::from_ref(&attached_target)
                    } else {
                        &[]
                    }
                }
                (_, EffectTarget::AllPermanents | EffectTarget::AllCreatures) if for_replacements => {
                    for &id in self.battlefield.iter() {
                        insert_candidate(effect, id);
                    }
                    continue;
                }
                (_, EffectTarget::Filter(filter)) if filter.source => {
                    std::slice::from_ref(&effect.source)
                }
                (_, EffectTarget::Filter(filter)) => {
                    if let Some(specific) = filter.specific.as_ref() {
                        std::slice::from_ref(specific)
                    } else if for_replacements {
                        match filter.zone {
                            Some(Zone::Battlefield) => {
                                for &id in self.battlefield.iter() {
                                    insert_candidate(effect, id);
                                }
                                continue;
                            }
                            Some(Zone::Command) => {
                                for &id in self.command_zone.iter() {
                                    insert_candidate(effect, id);
                                }
                                continue;
                            }
                            Some(Zone::Exile) => {
                                for &id in self.exile.iter() {
                                    insert_candidate(effect, id);
                                }
                                continue;
                            }
                            _ => return None,
                        }
                    } else {
                        return None;
                    }
                }
                _ => return None,
            };
            for &id in candidates {
                insert_candidate(effect, id);
            }
        }
        Some(ids)
    }

    /// Shared by numeric validation and replacement discovery. Without
    /// effects, merged objects, or face-down / pending-draw information,
    /// inertness depends only on the object. Recheck just the journal delta.
    pub(crate) fn non_inert_object_ids(&self, effects: &[ContinuousEffect]) -> Arc<Vec<ObjectId>> {
        let relevant = |id| self.object(id).is_some_and(|object|
            !crate::continuous::is_inert_hidden_card(self, object, effects));
        let full = || self.object_ids_in_deterministic_order().into_iter()
            .filter(|&id| relevant(id)).collect::<Vec<_>>();
        if !self.effect_free_gate_open()
            || self.conspiracy.is_some() || self.has_deferred_announcement_draws()
        {
            return Arc::new(full());
        }
        if !effects.is_empty() {
            let Some(ids) = self.with_effect_recipients(self.non_inert_object_ids(&[]), effects, true, false)
                else { return Arc::new(full()); };
            #[cfg(feature = "paranoid-invariants")]
            assert_eq!(ids.as_slice(), full(), "effects reached an omitted layer source");
            return ids;
        }
        self.indexed_source_ids(SourceIndexSlot::Layer, relevant)
    }

    /// With no layer editing abilities, replacement registration reads only
    /// functioning static abilities and stack-exit riders. The printed scan
    /// includes intrinsic starting counters and optional text. Keep all
    /// candidates with text from another face, counters or temporary grants.
    /// These exclusions depend only on the object, never on the result of
    /// evaluating a static condition in this world.
    pub(crate) fn replacement_source_ids(
        &self,
        effects: &[ContinuousEffect],
    ) -> Arc<Vec<ObjectId>> {
        let gate_open = self.effect_free_gate_open();
        if gate_open {
            crate::perf::work(crate::perf::Work::EffectFreeGateOpen);
        } else {
            crate::perf::work(crate::perf::Work::EffectFreeGateClosed);
        }
        if !gate_open
            || self.conspiracy.is_some()
            || crate::continuous::characteristic_memo_context(self).is_some()
        {
            return self.non_inert_object_ids(effects);
        }
        let relevant = |id: ObjectId| {
            self.object(id).is_some_and(|object| {
                if crate::continuous::is_inert_hidden_card(self, object, &[]) {
                    return false;
                }
                // An ordinary spell has no stack-exit rider. Intrinsic
                // riders are functioning statics, checked below.
                (object.zone == Zone::Stack && object.cast_alternative_method.is_some())
                    || object.face_down_cast_state.is_some()
                    || object.linked_face_layout == crate::card::LinkedFaceLayout::Split
                    || object.subtypes.contains(&Subtype::Room)
                    || !object.temporary_static_ability_grants.is_empty()
                    // Counter arithmetic (including hone) can fail even
                    // without a printed replacement. Keep range validation.
                    || !object.counters.counts().is_empty()
                    || !object.attachments.is_empty()
                    || object.counters.has_ability_occurrences()
                    || crate::continuous::shared_printed_abilities_include_static(object, self)
            })
        };
        if self.has_deferred_announcement_draws() {
            let base = Arc::new(
                self.object_ids_in_deterministic_order()
                    .into_iter()
                    .filter(|&id| relevant(id))
                    .collect::<Vec<_>>(),
            );
            if !effects.is_empty() {
                return self
                    .with_effect_recipients(base, effects, false, true)
                    .unwrap_or_else(|| self.non_inert_object_ids(effects));
            }
            return base;
        }
        if !effects.is_empty() {
            // An ability grant can turn an otherwise irrelevant object into
            // a source. Include its exact recipients even in hidden zones.
            return self.with_effect_recipients(self.replacement_source_ids(&[]), effects, false, true)
                .unwrap_or_else(|| self.non_inert_object_ids(effects));
        }
        self.indexed_source_ids(SourceIndexSlot::Replacement, relevant)
    }

    /// Tight subset of objects that can actually generate a replacement effect
    /// (excluding non-replacement static abilities such as keywords/anthems and
    /// ordinary small counters). Kept separate from `replacement_source_ids` so
    /// `mana_payment::color_reachability` retains its broader static-source check.
    pub(crate) fn is_active_replacement_candidate(&self, id: ObjectId) -> bool {
        self.object(id).is_some_and(|object| {
            if crate::continuous::is_inert_hidden_card(self, object, &[]) {
                return false;
            }
            (object.zone == Zone::Stack && object.cast_alternative_method.is_some())
                || object.face_down_cast_state.is_some()
                || object.linked_face_layout == crate::card::LinkedFaceLayout::Split
                || object.subtypes.contains(&Subtype::Room)
                || !object.temporary_static_ability_grants.is_empty()
                || object.counters.has_ability_occurrences()
                || object.counters.counts().iter().any(|(kind, &count)| {
                    count > 1_000_000
                        || matches!(kind, crate::object::CounterType::Named(name) if name.eq_ignore_ascii_case("hone"))
                })
                || crate::continuous::shared_printed_abilities_include_replacement(object, self)
        })
    }

    pub(crate) fn active_replacement_source_ids(
        &self,
        effects: &[ContinuousEffect],
    ) -> Arc<Vec<ObjectId>> {
        let gate_open = self.effect_free_gate_open();
        if gate_open {
            crate::perf::work(crate::perf::Work::EffectFreeGateOpen);
        } else {
            crate::perf::work(crate::perf::Work::EffectFreeGateClosed);
        }
        if !gate_open
            || self.conspiracy.is_some()
            || crate::continuous::characteristic_memo_context(self).is_some()
        {
            return self.non_inert_object_ids(effects);
        }
        let relevant = |id: ObjectId| self.is_active_replacement_candidate(id);
        if self.has_deferred_announcement_draws() {
            let base = Arc::new(
                self.object_ids_in_deterministic_order()
                    .into_iter()
                    .filter(|&id| relevant(id))
                    .collect::<Vec<_>>(),
            );
            if !effects.is_empty() {
                return self
                    .with_effect_recipients(base, effects, false, true)
                    .unwrap_or_else(|| self.non_inert_object_ids(effects));
            }
            return base;
        }
        if !effects.is_empty() {
            return self
                .with_effect_recipients(self.active_replacement_source_ids(&[]), effects, false, true)
                .unwrap_or_else(|| self.non_inert_object_ids(effects));
        }
        self.indexed_source_ids(SourceIndexSlot::ActiveReplacement, relevant)
    }

    /// Journal cursors identify a branch as well as a position. Missing
    /// history falls back to a sorted scan. Never hold the index borrow
    /// while inspecting an object, which can itself request derived state.
    fn indexed_source_ids(
        &self,
        slot_kind: SourceIndexSlot,
        relevant: impl Fn(ObjectId) -> bool,
    ) -> Arc<Vec<ObjectId>> {
        let cursor = self.changes.cursor();
        let previous = {
            let cache = self.source_indexes().borrow();
            match slot_kind {
                SourceIndexSlot::Layer => cache.layer_sources.clone(),
                SourceIndexSlot::Replacement => cache.replacement_sources.clone(),
                SourceIndexSlot::ActiveReplacement => cache.active_replacement_sources.clone(),
            }
        };
        let previous_cursor = previous.as_ref().map(|(at, _)| *at);
        let full = || {
            self.object_ids_in_deterministic_order()
                .into_iter()
                .filter(|&id| relevant(id))
                .collect::<Vec<_>>()
        };
        let ids = if let Some((before, mut ids)) = previous
            && let Some(mut changed) = self.changes.since(&before)
        {
            changed.sort_unstable();
            changed.dedup();
            for id in changed {
                match (ids.binary_search(&id), relevant(id)) {
                    (Ok(index), false) => {
                        Arc::make_mut(&mut ids).remove(index);
                    }
                    (Err(index), true) => Arc::make_mut(&mut ids).insert(index, id),
                    _ => {}
                }
            }
            ids
        } else {
            Arc::new(full())
        };
        #[cfg(feature = "paranoid-invariants")]
        assert_eq!(ids.as_slice(), full(), "stale source membership");
        if previous_cursor != Some(cursor) {
            let mut cache = self.source_indexes().borrow_mut();
            let slot = match slot_kind {
                SourceIndexSlot::Layer => &mut cache.layer_sources,
                SourceIndexSlot::Replacement => &mut cache.replacement_sources,
                SourceIndexSlot::ActiveReplacement => &mut cache.active_replacement_sources,
            };
            *slot = Some((cursor, ids.clone()));
        }
        ids
    }

    fn compute_object_ids_in_deterministic_order(&self) -> Vec<ObjectId> {
        // A battlefield merge has already absorbed its incoming permanent
        // before transferring counters/attachments. Its exact old Object is
        // retained only for those state-transfer operations, not as another
        // independent source of static, replacement or triggered abilities.
        let mut ids: Vec<_> = self.objects.keys().copied().filter(|id| {
            let Some(object) = self.object(*id) else { return false };
            // Token creation changes object membership repeatedly. Without
            // merged components, no object needs a battlefield membership
            // search (a linear scan for each permanent).
            if self.commander_tracking.merged_permanents.is_empty()
                || object.zone != Zone::Battlefield
                || self.battlefield.contains(id)
            {
                return true;
            }
            !self.commander_tracking.merged_permanents.iter().any(|(host, group)| {
                *host != object.stable_id && group.components.iter().any(|component| {
                    component.object.id == *id && component.object.stable_id == object.stable_id
                })
            })
        }).collect();
        ids.sort_unstable();
        ids
    }

    /// Returns all objects in deterministic order by object ID.
    pub fn objects_in_deterministic_order(&self) -> Vec<&Object> {
        self.object_ids_in_deterministic_order()
            .into_iter()
            .filter_map(|id| self.objects.get(&id).map(Arc::as_ref))
            .collect()
    }

    pub(crate) fn cached_object_snapshot_with_calculated_characteristics_and_effects(
        &self,
        object: &Object,
        effects: &[ContinuousEffect],
    ) -> ObjectSnapshot {
        self.try_cached_object_snapshot_with_calculated_characteristics_and_effects(object, effects)
            .expect("legacy snapshot cache caller requires complete evidence")
    }

    pub(crate) fn try_cached_object_snapshot_with_calculated_characteristics_and_effects(
        &self,
        object: &Object,
        effects: &[ContinuousEffect],
    ) -> Result<ObjectSnapshot, crate::effects::ExecutionError> {
        self.try_shared_object_snapshot_with_calculated_characteristics_and_effects(object, effects)
            .map(|snapshot| snapshot.as_ref().clone())
    }

    /// The cached snapshot itself, for a holder that only reads it.
    pub(crate) fn try_shared_object_snapshot_with_calculated_characteristics_and_effects(
        &self,
        object: &Object,
        effects: &[ContinuousEffect],
    ) -> Result<Arc<ObjectSnapshot>, crate::effects::ExecutionError> {
        let mutation_revision = self.mutation_revision;
        // Global invalidation (including source designations such as saddled)
        // need not mutate an object or add a continuous effect. Its snapshots
        // must nevertheless reflect the new state before a zone transition.
        let context_revision = self.continuous_context_revision();
        let effect_revision = self.effect_store.continuous_effects.revision();
        {
            let mut cache = self.runtime_cache.object_snapshot_cache.borrow_mut();
            if cache.mutation_revision != mutation_revision
                || cache.context_revision != context_revision
                || cache.effect_revision != effect_revision
            {
                cache.entries.clear();
                cache.mutation_revision = mutation_revision;
                cache.context_revision = context_revision;
                cache.effect_revision = effect_revision;
            }
            if let Some(snapshot) = cache.entries.get(&object.id) {
                return Ok(Arc::clone(snapshot));
            }
        }
        let snapshot = Arc::new(
            ObjectSnapshot::try_from_object_with_calculated_characteristics_and_effects(
                object, self, effects,
            )?,
        );
        let mut cache = self.runtime_cache.object_snapshot_cache.borrow_mut();
        if cache.mutation_revision == mutation_revision
            && cache.context_revision == context_revision
            && cache.effect_revision == effect_revision
        {
            cache.entries.insert(object.id, Arc::clone(&snapshot));
        }
        Ok(snapshot)
    }

    pub(crate) fn cached_object_snapshot_with_calculated_characteristics(
        &self,
        object: &Object,
    ) -> ObjectSnapshot {
        self.try_cached_object_snapshot_with_calculated_characteristics(object)
            .expect("legacy snapshot cache caller requires complete evidence")
    }

    pub(crate) fn try_cached_object_snapshot_with_calculated_characteristics(
        &self,
        object: &Object,
    ) -> Result<ObjectSnapshot, crate::effects::ExecutionError> {
        let effects = self
            .try_all_continuous_effects_arc()
            .map_err(crate::effects::ExecutionError::ContinuousDiscovery)?;
        self.try_cached_object_snapshot_with_calculated_characteristics_and_effects(
            object, &effects,
        )
    }

    pub(crate) fn trigger_source_lookback_snapshots(&self) -> Vec<ObjectSnapshot> {
        self.try_trigger_source_lookback_snapshots()
            .inspect_err(|error| self.record_token_resource_failure(error))
            .unwrap_or_default()
    }

    pub(crate) fn try_trigger_source_lookback_snapshots(
        &self,
    ) -> Result<Vec<ObjectSnapshot>, crate::effects::ExecutionError> {
        if let Some(lookback) = self.simultaneous_event_lookback() {
            return Ok(lookback.to_vec());
        }
        self.try_current_trigger_source_snapshots()
    }

    pub(crate) fn current_trigger_source_snapshots(&self) -> Vec<ObjectSnapshot> {
        self.try_current_trigger_source_snapshots()
            .inspect_err(|error| self.record_token_resource_failure(error))
            .unwrap_or_default()
    }

    pub(crate) fn try_current_trigger_source_snapshots(
        &self,
    ) -> Result<Vec<ObjectSnapshot>, crate::effects::ExecutionError> {
        Ok(self
            .try_shared_current_trigger_source_snapshots()?
            .iter()
            .map(|snapshot| snapshot.as_ref().clone())
            .collect())
    }

    pub(crate) fn try_shared_current_trigger_source_snapshots(
        &self,
    ) -> Result<Vec<Arc<ObjectSnapshot>>, crate::effects::ExecutionError> {
        let effects = self
            .try_all_continuous_effects_arc()
            .map_err(crate::effects::ExecutionError::ContinuousDiscovery)?;
        let ability_effects_can_add_triggers = effects
            .iter()
            .any(|effect| Self::modification_can_change_triggered_abilities(&effect.modification));
        let mut snapshots = Vec::new();
        for object in self
            .objects_in_deterministic_order()
            .into_iter()
            .filter(|object| !self.is_phased_out(object.id))
            .filter(|object| {
                ability_effects_can_add_triggers
                    || object.abilities.iter().chain(object.counters.occurrence_abilities()).any(|ability| {
                        Self::ability_is_trigger_lookback_relevant(ability, object.zone)
                    })
            })
        {
            let snapshot = self
                .try_shared_object_snapshot_with_calculated_characteristics_and_effects(
                    object, &effects,
                )?;
            // A suppressed trigger needs a pre-event snapshot too. Otherwise
            // post-event discovery sees the restored ability when the source
            // of the ability loss leaves (CR 603.10a).
            if object.abilities.iter().chain(object.counters.occurrence_abilities())
                .any(|ability| Self::ability_is_trigger_lookback_relevant(ability, object.zone))
                || snapshot
                .abilities
                .iter()
                .any(|ability| Self::ability_is_trigger_lookback_relevant(ability, snapshot.zone))
            {
                snapshots.push(snapshot);
            }
        }
        Ok(snapshots)
    }

    /// Triggered abilities, plus the statics that make other abilities
    /// trigger additional times or not at all (Teysa Karlov, Drivnod): a
    /// leaves-the-battlefield trigger looks back at both (CR 603.10a).
    fn ability_is_trigger_lookback_relevant(ability: &crate::ability::Ability, zone: Zone) -> bool {
        if !ability.functions_in(&zone) {
            return false;
        }
        match &ability.kind {
            AbilityKind::Triggered(_) => true,
            AbilityKind::Static(static_ability) => {
                static_ability.trigger_duplication_spec().is_some()
                    || static_ability.trigger_suppression_spec().is_some()
                    || matches!(static_ability.compiled_model().map(|model|&model.payload),
                        Some(ironsmith_core::StaticAbilityPayload::TriggerClassEventChoice { .. }))
            }
            _ => false,
        }
    }

    fn modification_can_change_triggered_abilities(modification: &Modification) -> bool {
        // Exhaustive on purpose: a new Modification variant must decide this
        // explicitly. Answering `false` for a variant that can alter the
        // triggered-ability list silently drops LKI trigger snapshots.
        match modification {
            // Rewrites the whole ability list or text box, so triggered
            // abilities can appear or disappear. SetAbilities replaces the
            // existing list even when it only sets static abilities.
            Modification::CopyOf { .. } | Modification::MergeComponent { .. }
            | Modification::ChangeText { .. }
            | Modification::RewriteText(_)
            // A fragment subset selects a complete precompiled rules graph.
            // It can add or remove the abilities this fast path scans for.
            | Modification::RemoveOptionalTextFragments(_)
            | Modification::SetTextBox(_)
            | Modification::SetAbilities(_)
            | Modification::CopyTriggeredAbilities { .. }
            | Modification::AddCombatDamageDrawAbility
            | Modification::RemoveAllAbilities
            | Modification::RemoveLandRulesTextAbilities
            | Modification::RemoveAllAbilitiesExceptMana => true,
            Modification::AddAbilityGeneric(ability)
            | Modification::RemoveAbilityGeneric { ability, .. } => {
                matches!(ability.kind, AbilityKind::Triggered(_)) || matches!(&ability.kind,
                    AbilityKind::Static(rule) if matches!(rule.compiled_model().map(|model|&model.payload),
                        Some(ironsmith_core::StaticAbilityPayload::TriggerClassEventChoice { .. })))
            }
            Modification::AddAbility(rule) | Modification::RemoveAbility(rule) => {
                matches!(rule.compiled_model().map(|model|&model.payload),
                    Some(ironsmith_core::StaticAbilityPayload::TriggerClassEventChoice { .. }))
            }
            // A copied static may carry a source-authored event-selection rule.
            Modification::CopyStaticAbilityVariants { .. } => true,
            // Other static-only edits and pure characteristic changes cannot
            // add triggered programs or their event-selection policy.
            Modification::RemoveStaticAbilityFamily(_)
            | Modification::CopyActivatedAbilities { .. }
            | Modification::ChangeController(_)
            | Modification::ChangeControllerToEffectController
            | Modification::SetName(_)
            | Modification::InsertNameWords { .. }
            | Modification::AddCardTypes(_)
            | Modification::RemoveCardTypes(_)
            | Modification::SetCardTypes(_)
            | Modification::SetCreatureTypesFrom { .. }
            | Modification::AddSubtypes(_)
            | Modification::AddAllSubtypesOfFamily(_)
            | Modification::RemoveSubtypes(_)
            | Modification::RemoveAllSubtypesOfFamily(_)
            | Modification::SetSubtypes(_)
            | Modification::SetAuraAttachmentFilter(_)
            | Modification::AddSupertypes(_)
            | Modification::RemoveSupertypes(_)
            | Modification::RemoveAllCreatureTypes
            | Modification::AddColors(_)
            | Modification::RemoveColors(_)
            | Modification::SetColors(_)
            | Modification::MakeColorless
            | Modification::Restriction(_)
            | Modification::SetPower { .. }
            | Modification::SetToughness { .. }
            | Modification::SetPowerToughness { .. }
            | Modification::ModifyPower(_)
            | Modification::ModifyToughness(_)
            | Modification::ModifyPowerToughness { .. }
            | Modification::ModifyPowerToughnessValue { .. }
            | Modification::ModifyPowerToughnessByCreatureTypes { .. }
            | Modification::ModifyPowerToughnessByColorCount { .. }
            | Modification::SwitchPowerToughness => false,
        }
    }

    pub(crate) fn may_have_triggered_abilities_for_event_kind(
        &self,
        event_kind: EventKind,
    ) -> bool {
        if self
            .all_continuous_effects_arc()
            .iter()
            .any(|effect| Self::modification_can_change_triggered_abilities(&effect.modification))
        {
            return true;
        }
        // Every object's functioning triggered abilities (printed, counter
        // occurrences and live temporary grants) by subscribed kind.
        let summary = self.board_static_summary();
        summary.triggers_on_any_kind || summary.trigger_kinds & (1u128 << (event_kind as u8)) != 0
    }

    /// Returns all permanents controlled by a player.
    pub fn permanents_controlled_by(&self, controller: PlayerId) -> Vec<ObjectId> {
        self.battlefield
            .iter()
            .filter(|&&id| {
                !self.is_phased_out(id)
                    && self
                        .objects
                        .get(&id)
                        .is_some_and(|o| self.controller_of(o) == controller)
            })
            .copied()
            .collect()
    }

    /// Returns all creatures controlled by a player.
    pub fn creatures_controlled_by(&self, controller: PlayerId) -> Vec<ObjectId> {
        self.battlefield
            .iter()
            .filter(|&&id| {
                !self.is_phased_out(id)
                    && self.objects.get(&id).is_some_and(|o| {
                        self.controller_of(o) == controller && self.current_is_creature(id)
                    })
            })
            .copied()
            .collect()
    }

    /// Returns devotion to a color for permanents controlled by `controller`.
    ///
    /// Devotion counts colored mana symbols in mana costs. Hybrid symbols count
    /// if they include the queried color.
    pub fn devotion_to_color(&self, controller: PlayerId, color: crate::color::Color) -> usize {
        self.devotion_to_colors(controller, color.into())
    }

    pub fn devotion_to_colors(&self, controller: PlayerId, colors: crate::color::ColorSet) -> usize {
        if colors.is_empty() { return 0; }
        // CR 614.12. Evaluate the entrant's own effects as it would exist
        // on the battlefield, using devotion from permanents already there.
        let projected = self.runtime_cache.pending_entries.projected_entrant;
        self.permanents_controlled_by(controller)
            .into_iter()
            .filter(|&id| Some(id) != projected)
            .filter_map(|id| self.current_characteristics(id).map(|chars| (id, chars)))
            .map(|(id, chars)| {
                let symbols = chars.mana_cost.as_ref().map(|mana_cost| mana_cost
                    .pips()
                    .iter()
                    .map(|pip| {
                        usize::from(pip.iter().copied().any(|symbol| {
                            let color = match symbol {
                                crate::mana::ManaSymbol::White => crate::color::Color::White,
                                crate::mana::ManaSymbol::Blue => crate::color::Color::Blue,
                                crate::mana::ManaSymbol::Black => crate::color::Color::Black,
                                crate::mana::ManaSymbol::Red => crate::color::Color::Red,
                                crate::mana::ManaSymbol::Green => crate::color::Color::Green,
                                _ => return false,
                            };
                            colors.contains(color)
                        }))
                    })
                    .sum::<usize>()).unwrap_or(0);
                // CR 700.5a: devotion, including effects that modify it, is
                // calculated after copy, control and text-changing effects but
                // before any other characteristic-changing effects, so a later
                // ability removal (layer 6) can't erase a devotion bonus.
                let devotion_bonus = |ability: &crate::static_abilities::StaticAbility| {
                    match &ability.compiled_model()?.payload {
                        ironsmith_core::StaticAbilityPayload::DevotionIncrease { amount } => Some(*amount as usize),
                        _ => None,
                    }
                };
                let bonus = match self.calculated_copiable_values(id) {
                    Some(values) => values.abilities.iter().filter_map(|ability| match &ability.kind {
                        crate::ability::AbilityKind::Static(static_ability) => devotion_bonus(static_ability),
                        _ => None,
                    }).sum::<usize>(),
                    None => chars.static_abilities.iter().filter_map(devotion_bonus).sum::<usize>(),
                };
                symbols.saturating_add(bonus)
            })
            .sum()
    }
}
