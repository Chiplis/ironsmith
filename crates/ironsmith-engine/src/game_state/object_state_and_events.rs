use super::*;

/// Authored installations have distinct existing duplicate contracts.
#[derive(Debug, Clone, Copy)]
pub(crate) enum AuthoredAbilityDuplicatePolicy {
    PreserveAll,
    SuppressEquivalentKindAndZones,
    SuppressEqualAbility,
}

impl GameState {
    /// Install an authored ability on this exact object incarnation.
    /// Callers retain their authored duplicate policy: all occurrences,
    /// equivalent kind/functional zones, or full ability equality. Temporary
    /// grants use their separate timestamp and expiry owner.
    pub(crate) fn install_authored_object_ability(
        &mut self,
        object_id: ObjectId,
        ability: crate::ability::Ability,
        duplicate_policy: AuthoredAbilityDuplicatePolicy,
    ) -> bool {
        let Some(object) = self.object_mut(object_id) else {
            return false;
        };
        let duplicate = match duplicate_policy {
            AuthoredAbilityDuplicatePolicy::PreserveAll => false,
            AuthoredAbilityDuplicatePolicy::SuppressEquivalentKindAndZones => {
                let fingerprint = |ability: &crate::ability::Ability| {
                    format!("{:?}|{:?}", ability.kind, ability.functional_zones)
                };
                let new_fingerprint = fingerprint(&ability);
                object
                    .abilities
                    .iter()
                    .any(|existing| fingerprint(existing) == new_fingerprint)
            }
            AuthoredAbilityDuplicatePolicy::SuppressEqualAbility => {
                object.abilities.contains(&ability)
            }
        };
        if duplicate {
            return false;
        }
        object.abilities_mut().push(ability);
        true
    }

    /// Check if a creature has summoning sickness.
    pub fn is_summoning_sick(&self, id: ObjectId) -> bool {
        self.battlefield_flags.summoning_sick.contains(&id)
    }

    /// Set summoning sickness on a creature.
    pub fn set_summoning_sick(&mut self, id: ObjectId) {
        // This receipt is consumed at upkeep. Only the sickness change
        // below can invalidate characteristics during controller reconciliation.
        self.turn_store.get_mut_for_derived_update()
            .came_under_control_since_last_upkeep
            .insert(id);
        if self.battlefield_flags_mut().summoning_sick.insert(id) {
            self.mark_summoning_sickness_changed(id);
        }
    }

    /// Remove summoning sickness from a creature (e.g., haste).
    pub fn remove_summoning_sickness(&mut self, id: ObjectId) {
        if self.battlefield_flags_mut().summoning_sick.remove(&id) {
            self.mark_summoning_sickness_changed(id);
        }
    }

    /// Get the damage marked on an object.
    pub fn damage_on(&self, id: ObjectId) -> u32 {
        self.battlefield_flags
            .damage_marked
            .get(&id)
            .copied()
            .unwrap_or(0)
    }

    /// Mark damage on an object.
    pub fn mark_damage(&mut self, id: ObjectId, amount: u32) {
        if amount > 0 {
            self.object_store.changes.record(id);
            self.object_store.render_changes.record(id);
            let marked = self
                .battlefield_flags_mut()
                .damage_marked
                .entry(id)
                .or_insert(0);
            *marked = marked.saturating_add(amount);
        }
    }

    /// Greatest damage currently marked on `id` from any one source.
    pub fn max_damage_marked_from_single_source(&self, id: ObjectId) -> u32 {
        self.battlefield_flags
            .damage_marked_by_source
            .get(&id)
            .and_then(|by_source| by_source.values().copied().max())
            .unwrap_or(0)
    }

    /// Attribute newly marked damage to its source.
    pub fn mark_damage_from_source(&mut self, id: ObjectId, source: ObjectId, amount: u32) {
        if amount == 0 {
            return;
        }
        let entry = self
            .battlefield_flags_mut()
            .damage_marked_by_source
            .entry(id)
            .or_default()
            .entry(source)
            .or_insert(0);
        *entry = entry.saturating_add(amount);
    }

    /// Set the exact damage marked on an object.
    pub fn set_damage_marked(&mut self, id: ObjectId, amount: u32) {
        self.object_store.changes.record(id);
        self.object_store.render_changes.record(id);
        // Removing marked damage can't leave more attributed to one source
        // than remains in total.
        if let Some(by_source) = self.battlefield_flags_mut().damage_marked_by_source.get_mut(&id) {
            for marked in by_source.values_mut() {
                *marked = (*marked).min(amount);
            }
            by_source.retain(|_, marked| *marked > 0);
        }
        if amount == 0 {
            self.battlefield_flags_mut().damage_marked.remove(&id);
            self.battlefield_flags_mut().damage_marked_by_source.remove(&id);
        } else {
            self.battlefield_flags_mut()
                .damage_marked
                .insert(id, amount);
        }
    }

    /// Record that a creature was dealt nonzero damage by a source with deathtouch.
    pub fn mark_deathtouch_damage_since_sba(&mut self, id: ObjectId) {
        self.object_store.changes.record(id);
        self.battlefield_flags_mut()
            .dealt_deathtouch_damage_since_sba
            .insert(id);
    }

    /// Returns true if the creature was dealt nonzero damage by a source with
    /// deathtouch since the last time state-based actions were checked.
    pub fn has_deathtouch_damage_since_sba(&self, id: ObjectId) -> bool {
        self.battlefield_flags
            .dealt_deathtouch_damage_since_sba
            .contains(&id)
    }

    /// Clears the transient deathtouch-damage tracker used by SBA evaluation.
    pub fn clear_deathtouch_damage_since_sba(&mut self) {
        for id in self
            .battlefield_flags
            .dealt_deathtouch_damage_since_sba
            .iter()
            .copied()
        {
            self.object_store.changes.record(id);
        }
        if !self.battlefield_flags.dealt_deathtouch_damage_since_sba.is_empty() {
            self.battlefield_flags_mut()
                .dealt_deathtouch_damage_since_sba
                .clear();
        }
    }

    /// Returns true if `creature` was dealt damage by `source` this turn.
    pub fn creature_was_damaged_by_source_this_turn(
        &self,
        creature: ObjectId,
        source: ObjectId,
    ) -> bool {
        self.turn_store
            .turn_history
            .creature_was_damaged_by_source_this_turn(creature, source)
    }

    /// Returns true if `creature` was dealt damage by any source this turn.
    pub fn creature_was_damaged_this_turn(&self, creature: ObjectId) -> bool {
        self.turn_store
            .turn_history
            .creature_was_damaged_this_turn(creature)
    }

    pub fn source_dealt_combat_damage_to_player_this_turn(&self, source: ObjectId) -> bool {
        let stable_id = self.object(source).map(|obj| obj.stable_id);
        self.turn_store
            .turn_history
            .source_dealt_combat_damage_to_player_this_turn(source, stable_id)
    }

    pub fn source_dealt_damage_to_player_this_turn(
        &self,
        source: ObjectId,
        player: PlayerId,
    ) -> bool {
        let stable_id = self.object(source).map(|obj| obj.stable_id);
        self.turn_store
            .turn_history
            .source_dealt_damage_to_player_this_turn(source, stable_id, player)
    }

    /// The object dealt damage to anything this turn (active voice).
    pub fn source_dealt_damage_this_turn(&self, source: ObjectId) -> bool {
        let stable_id = self.object(source).map(|obj| obj.stable_id);
        self.turn_store
            .turn_history
            .source_dealt_damage_this_turn(source, stable_id)
    }

    /// Whether this exact source object has dealt positive damage to `player`
    /// at any earlier point in the game.
    ///
    /// The raw object ID comparison is intentional. A card that leaves a zone
    /// and returns is a new object and must not inherit the earlier object's
    /// damage history through its stable card identity.
    pub fn source_dealt_damage_to_player_this_game(
        &self,
        source: ObjectId,
        player: PlayerId,
    ) -> bool {
        self.players.iter().any(|involved| {
            self.action_history_for_player(involved.id).any(|record| {
                record
                    .event
                    .downcast::<crate::events::DamageEvent>()
                    .is_some_and(|event| {
                        event.source == source
                            && event.amount > 0
                            && matches!(
                                event.target,
                                crate::events::DamageTarget::Player(target) if target == player
                            )
                    })
            })
        })
    }

    /// Whether this exact source object has dealt positive damage to this
    /// exact object at any earlier point in the game.
    pub fn source_dealt_damage_to_object_this_game(
        &self,
        source: ObjectId,
        object: ObjectId,
    ) -> bool {
        self.players.iter().any(|involved| {
            self.action_history_for_player(involved.id).any(|record| {
                record
                    .event
                    .downcast::<crate::events::DamageEvent>()
                    .is_some_and(|event| {
                        event.source == source
                            && event.amount > 0
                            && matches!(
                                event.target,
                                crate::events::DamageTarget::Object(target) if target == object
                            )
                    })
            })
        })
    }

    /// Clear damage from an object.
    pub fn clear_damage(&mut self, id: ObjectId) {
        self.object_store.changes.record(id);
        self.object_store.render_changes.record(id);
        self.battlefield_flags_mut().damage_marked.remove(&id);
        self.battlefield_flags_mut().damage_marked_by_source.remove(&id);
    }

    /// Get the number of regeneration shields on an object.
    pub fn regeneration_shield_count(&self, id: ObjectId) -> u32 {
        self.battlefield_flags
            .regeneration_shields
            .get(&id)
            .copied()
            .unwrap_or(0)
    }

    /// Add regeneration shields to an object.
    pub fn add_regeneration_shield(&mut self, id: ObjectId, count: u32) {
        if count > 0 {
            let shields = self
                .battlefield_flags_mut()
                .regeneration_shields
                .entry(id)
                .or_insert(0);
            *shields = shields.saturating_add(count);
        }
    }

    /// Use one regeneration shield. Returns true if a shield was used.
    pub fn use_regeneration_shield(&mut self, id: ObjectId) -> bool {
        let mut remove_empty_shield_entry = false;
        let used_shield = if let Some(shields) = self
            .battlefield_flags_mut()
            .regeneration_shields
            .get_mut(&id)
        {
            if *shields > 0 {
                *shields -= 1;
                remove_empty_shield_entry = *shields == 0;
                true
            } else {
                false
            }
        } else {
            false
        };

        if used_shield {
            if remove_empty_shield_entry {
                self.battlefield_flags_mut()
                    .regeneration_shields
                    .remove(&id);
            }
            self.record_regeneration(id);
        }

        used_shield
    }

    pub(crate) fn record_regeneration(&mut self, id: ObjectId) {
        let count = self.battlefield_flags_mut().regenerated_this_turn.entry(id).or_default();
        *count = count.saturating_add(1);
    }

    /// Get how many times an object regenerated this turn.
    pub fn regenerated_this_turn_count(&self, id: ObjectId) -> u32 {
        self.battlefield_flags
            .regenerated_this_turn
            .get(&id)
            .copied()
            .unwrap_or(0)
    }

    /// Clear all per-object regeneration counts for this turn.
    pub fn clear_regenerated_this_turn(&mut self) {
        self.battlefield_flags_mut().regenerated_this_turn.clear();
    }

    /// Clear all regeneration shields from an object.
    pub fn clear_regeneration_shields(&mut self, id: ObjectId) {
        self.battlefield_flags_mut()
            .regeneration_shields
            .remove(&id);
    }

    /// Remove cleanup-step damage and regeneration state in one copy-on-write
    /// mutation. Runtime cost follows the sparse tracker sizes rather than the
    /// number of permanents on the battlefield.
    pub(crate) fn cleanup_damage_and_regeneration_end_of_turn(&mut self) {
        self.cleanup_custom_statuses_end_of_turn();
        if self.battlefield_flags.damage_marked.is_empty()
            && self.battlefield_flags.regeneration_shields.is_empty()
            && self.battlefield_flags.regenerated_this_turn.is_empty()
        {
            return;
        }

        for id in self.battlefield_flags.damage_marked.keys().copied() {
            self.object_store.changes.record(id);
            self.object_store.render_changes.record(id);
        }
        let flags = self.battlefield_flags_mut();
        flags
            .damage_marked
            .retain(|object, _| flags.cold.damage_persists.contains(object));
        if !flags.cold.damage_marked_by_source.is_empty()
            || !flags.cold.regeneration_shields.is_empty()
            || !flags.cold.regenerated_this_turn.is_empty()
        {
            let cold = crate::cow::CowArc::make_mut(&mut flags.cold);
            cold.damage_marked_by_source
                .retain(|object, _| cold.damage_persists.contains(object));
            cold.regeneration_shields.clear();
            cold.regenerated_this_turn.clear();
        }
    }

    /// Whether this permanent's entry lore instruction already completed.
    pub fn has_processed_saga_entry_lore(&self, id: ObjectId) -> bool {
        self.battlefield_flags
            .saga_entry_lore_processed
            .contains(&id)
    }

    /// Record completed entry processing independently of how many counters it placed.
    pub fn mark_saga_entry_lore_processed(&mut self, id: ObjectId) {
        if self
            .object(id)
            .is_some_and(|object| object.zone == Zone::Battlefield)
            && self
                .battlefield_flags_mut()
                .saga_entry_lore_processed
                .insert(id)
        {
            self.object_store.changes.record(id);
        }
    }

    /// Check if a creature is monstrous.
    pub fn is_monstrous(&self, id: ObjectId) -> bool {
        self.battlefield_flags.monstrous.contains(&id)
    }

    /// Whether this permanent has dealt damage since it entered.
    pub fn has_dealt_damage_since_entered(&self, id: ObjectId) -> bool {
        self.battlefield_flags.dealt_damage_since_entered.contains(&id)
    }

    pub fn has_dealt_combat_damage_since_entered(&self, id: ObjectId) -> bool {
        self.battlefield_flags
            .dealt_combat_damage_since_entered
            .contains(&id)
    }

    /// Record that a battlefield permanent dealt (unprevented) combat damage.
    pub fn mark_dealt_combat_damage_since_entered(&mut self, id: ObjectId) {
        if !self
            .object(id)
            .is_some_and(|object| object.zone == Zone::Battlefield)
        {
            return;
        }
        if self
            .battlefield_flags_mut()
            .dealt_combat_damage_since_entered
            .insert(id)
        {
            self.mark_object_changed_and_continuous_state_dirty(id);
        }
    }

    /// Record that a battlefield permanent dealt (unprevented) damage.
    pub fn mark_dealt_damage_since_entered(&mut self, id: ObjectId) {
        if !self
            .object(id)
            .is_some_and(|object| object.zone == Zone::Battlefield)
        {
            return;
        }
        if self.battlefield_flags_mut().dealt_damage_since_entered.insert(id) {
            self.mark_object_changed_and_continuous_state_dirty(id);
        }
    }

    /// Mark a creature as monstrous.
    pub fn set_monstrous(&mut self, id: ObjectId) {
        if self.battlefield_flags_mut().monstrous.insert(id) {
            self.mark_object_changed_and_continuous_state_dirty(id);
        }
    }

    /// Check if a creature is renowned.
    pub fn is_renowned(&self, id: ObjectId) -> bool {
        self.battlefield_flags.renowned.contains(&id)
    }

    /// Mark a creature as renowned.
    pub fn set_renowned(&mut self, id: ObjectId) {
        self.battlefield_flags_mut().renowned.insert(id);
    }

    /// Return how many permanents this object devoured as it entered.
    pub fn devoured_count(&self, id: ObjectId) -> u32 {
        self.battlefield_flags
            .devoured_counts
            .get(&id)
            .copied()
            .unwrap_or(0)
    }

    /// Record how many permanents this object devoured as it entered.
    pub fn set_devoured_count(&mut self, id: ObjectId, count: u32) {
        let changed = if count == 0 {
            self.battlefield_flags_mut()
                .devoured_counts
                .remove(&id)
                .is_some()
        } else {
            self.battlefield_flags_mut()
                .devoured_counts
                .insert(id, count)
                != Some(count)
        };
        if changed {
            self.mark_object_changed_and_continuous_state_dirty(id);
        }
    }

    /// The permanents this object devoured as it entered, as last known.
    pub fn devoured_objects(&self, id: ObjectId) -> &[crate::snapshot::ObjectSnapshot] {
        self.battlefield_flags
            .devoured_objects
            .get(&id)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    /// Record the permanents this object devoured as it entered.
    pub fn set_devoured_objects(
        &mut self,
        id: ObjectId,
        objects: Vec<crate::snapshot::ObjectSnapshot>,
    ) {
        if objects.is_empty() {
            self.battlefield_flags_mut().devoured_objects.remove(&id);
        } else {
            self.battlefield_flags_mut()
                .devoured_objects
                .insert(id, objects);
        }
    }

    /// Check if a permanent is suspected.
    pub fn is_suspected(&self, id: ObjectId) -> bool {
        self.battlefield_flags.suspected.contains(&id)
    }

    /// Return all currently suspected permanents.
    pub(crate) fn suspected_ids(&self) -> impl Iterator<Item = ObjectId> + '_ {
        self.battlefield_flags.suspected.iter().copied()
    }

    /// Mark a permanent as suspected.
    pub fn set_suspected(&mut self, id: ObjectId) -> bool {
        self.update_cant_effects();
        let Some(object) = self
            .object(id)
            .filter(|object| object.zone == Zone::Battlefield)
        else {
            return false;
        };
        if self.is_phased_out(id)
            || self
                .effect_store
                .cant_effects
                .cant_become_suspected
                .contains(&id)
        {
            return false;
        }
        let controller = self.current_controller(id).unwrap_or(object.owner);
        if self.battlefield_flags_mut().suspected.insert(id) {
            // CR 701.60c, 613.7: the designation grants abilities in layer six
            // with the timestamp of suspecting, so later ability loss wins.
            for ability in [
                crate::static_abilities::StaticAbility::menace(),
                crate::static_abilities::StaticAbility::cant_block(),
            ] {
                let effect = crate::continuous::ContinuousEffect::new(
                    id,
                    controller,
                    crate::continuous::EffectTarget::Specific(id),
                    crate::continuous::Modification::AddAbility(ability),
                )
                .with_source_type(crate::continuous::EffectSourceType::Resolution {
                    locked_targets: vec![id],
                })
                .with_condition(crate::ConditionExpr::SourceSuspected)
                .until(crate::effect::Until::ThisLeavesTheBattlefield);
                self.effect_store.continuous_effects.add_effect(effect);
            }
            self.mark_object_changed_and_continuous_state_dirty(id);
            return true;
        }
        false
    }

    /// Clear the suspected designation from a permanent.
    pub fn clear_suspected(&mut self, id: ObjectId) -> bool {
        if self.is_phased_out(id)
            || !self
                .object(id)
                .is_some_and(|object| object.zone == Zone::Battlefield)
        {
            return false;
        }
        let removed = self.battlefield_flags_mut().suspected.remove(&id);
        if removed {
            self.mark_object_changed_and_continuous_state_dirty(id);
        }
        removed
    }

    /// Check if a permanent is prepared.
    pub fn is_prepared(&self, id: ObjectId) -> bool {
        self.battlefield_flags.prepared.contains(&id)
    }

    /// Record that a stack object was cast from a prepare spell copy.
    pub fn record_prepared_spell_cast(&mut self, spell_id: ObjectId) {
        self.cast_permission_flags_mut()
            .prepared_spells_cast
            .insert(spell_id);
    }

    /// Whether a stack object is a prepared spell (cast from a prepare spell
    /// copy).
    pub fn was_cast_as_prepared_spell(&self, spell_id: ObjectId) -> bool {
        self.cast_permission_flags
            .prepared_spells_cast
            .contains(&spell_id)
            // CR 722.3c: the cast prepare spell copy keeps its identity on the
            // stack (its exile link is dropped as it leaves exile).
            || self.object(spell_id).is_some_and(|object| {
                object.zone == Zone::Stack
                    && self
                        .cast_permission_flags
                        .prepare_spell_copy_stables
                        .contains(&object.stable_id)
            })
    }

    pub(crate) fn may_have_token_or_copy(&self) -> bool {
        !self.cast_permission_flags.prepare_spell_copy_stables.is_empty()
            || self.board_static_summary().token_or_copy
    }

    /// Whether an object is (the current incarnation of) a prepare spell
    /// copy, a copy of a card (CR 722.3, 704.5e).
    pub(crate) fn is_prepare_spell_copy_object(&self, id: ObjectId) -> bool {
        self.object(id).is_some_and(|object| {
            self.cast_permission_flags
                .prepare_spell_copy_stables
                .contains(&object.stable_id)
        })
    }

    /// Return all currently prepared permanents.
    pub(crate) fn prepared_ids(&self) -> impl Iterator<Item = ObjectId> + '_ {
        self.battlefield_flags.prepared.iter().copied()
    }

    /// Mark a permanent as prepared, putting a copy of its prepare spell into
    /// exile. Returns true if this changed game state.
    ///
    /// A permanent cannot become prepared twice: the second attempt is a no-op
    /// rather than a second prepare spell copy.
    pub fn set_prepared(&mut self, id: ObjectId) -> bool {
        if !self.object(id).is_some_and(|object| object.zone == Zone::Battlefield)
            || self.is_phased_out(id) || !self.has_prepare_spell(id)
            || !self.battlefield_flags_mut().prepared.insert(id)
        {
            return false;
        }
        self.refresh_prepared_spell_copy(id);
        self.mark_object_changed_and_continuous_state_dirty(id);
        true
    }

    /// CR 722.3c / 702.26: the designation survives phasing, the waiting
    /// copy does not. Phasing in prepared creates a fresh waiting copy.
    pub(crate) fn refresh_prepared_spell_copy(&mut self, id: ObjectId) {
        if !self.is_prepared(id) {
            return;
        }
        if let Some(copy) = self.unlink_prepared_spell_copy(id)
            && self.object(copy).is_some_and(|object| object.zone == Zone::Exile)
        {
            self.remove_object(copy);
        }
        if self.is_phased_out(id) {
            return;
        }
        if let Some(definition) = self.prepare_spell_definition(id)
            && let Some(controller) = self.object(id).map(|object| self.controller_of(object))
        {
            let copy_id = self.create_object_from_definition(&definition, controller, Zone::Exile);
            if let Some(stable) = self.object(copy_id).map(|object| object.stable_id) {
                self.cast_permission_flags_mut().prepare_spell_copy_stables.insert(stable);
            }
            self.cast_permission_flags_mut().prepared_spell_copies.insert(id, copy_id);
            self.cast_permission_flags_mut().prepared_spell_sources.insert(copy_id, id);
        }
    }

    /// Clear the prepared designation from a permanent, and with it the prepare
    /// spell copy waiting in exile.
    ///
    /// Used when the permanent leaves the battlefield or an effect unprepares
    /// it. A copy that has already left exile is being cast, so it is left
    /// alone; [`Self::unprepare_for_cast`] is that path.
    pub fn clear_prepared(&mut self, id: ObjectId) -> bool {
        // Read before writing: every object leaving the battlefield calls this,
        // and `battlefield_flags_mut` would clone the copy-on-write flag block
        // (and invalidate the batched layer rebuild) for objects that were
        // never prepared.
        if !self.battlefield_flags.prepared.contains(&id) {
            return false;
        }
        self.battlefield_flags_mut().prepared.remove(&id);
        if let Some(copy_id) = self.unlink_prepared_spell_copy(id)
            && self
                .object(copy_id)
                .is_some_and(|object| object.zone == Zone::Exile)
        {
            self.remove_object(copy_id);
        }
        self.mark_object_changed_and_continuous_state_dirty(id);
        true
    }

    /// The prepared permanent a prepare spell copy belongs to, if any.
    pub fn prepared_spell_source(&self, copy_id: ObjectId) -> Option<ObjectId> {
        self.cast_permission_flags
            .prepared_spell_sources
            .get(&copy_id)
            .copied()
    }

    /// Whether an exiled object is a prepare spell copy its controller may cast.
    pub fn is_prepared_spell_copy(&self, copy_id: ObjectId) -> bool {
        self.cast_permission_flags
            .prepared_spell_sources
            .contains_key(&copy_id)
    }

    /// Drop the designation as the prepare spell copy is cast (CR: the creature
    /// stops being prepared as the copy is cast). The copy is already on its way
    /// to the stack, so it is not removed here.
    pub fn unprepare_for_cast(&mut self, copy_id: ObjectId) {
        let Some(source) = self.prepared_spell_source(copy_id) else {
            return;
        };
        self.battlefield_flags_mut().prepared.remove(&source);
        self.unlink_prepared_spell_copy(source);
        self.mark_object_changed_and_continuous_state_dirty(source);
    }

    fn unlink_prepared_spell_copy(&mut self, id: ObjectId) -> Option<ObjectId> {
        let copy_id = self
            .cast_permission_flags_mut()
            .prepared_spell_copies
            .remove(&id)?;
        self.cast_permission_flags_mut()
            .prepared_spell_sources
            .remove(&copy_id);
        Some(copy_id)
    }

    /// Scalar snapshots retain the established tuple wire surface.
    pub fn named_action_history(&self,id:ObjectId)->std::collections::BTreeMap<String,(u32,u32,u32)> {
        self.battlefield_flags.named_action_counts.get(&id).into_iter().flat_map(|labels|labels.iter())
            .map(|(label,entry)|(label.clone(),(entry.total,entry.turn,entry.turn_count))).collect()
    }
    pub fn named_action_count(&self,id:ObjectId,label:&str,this_turn:bool)->u32 {
        self.battlefield_flags.named_action_counts.get(&id).and_then(|labels|labels.get(&label.trim().to_ascii_lowercase()))
            .map(|entry|if this_turn {if entry.turn==self.turn.turn_number {entry.turn_count}else{0}}else{entry.total}).unwrap_or(0)
    }
    pub fn named_action_affected_this_turn(&self,performer:ObjectId,label:&str,recipient:ObjectId)->bool {
        self.battlefield_flags.named_action_counts.get(&performer).and_then(|labels|labels.get(&label.trim().to_ascii_lowercase()))
            .is_some_and(|entry|entry.turn==self.turn.turn_number && entry.recipients_this_turn.contains(&recipient))
    }
    /// Whether `recipient` is one of the objects any performer completed the
    /// `label` action with this turn ("if it was revived").
    pub fn object_was_named_action_object_this_turn(&self,recipient:ObjectId,label:&str)->bool {
        let label=label.trim().to_ascii_lowercase();
        self.battlefield_flags.named_action_counts.values().filter_map(|labels|labels.get(&label))
            .any(|entry|entry.turn==self.turn.turn_number && entry.recipients_this_turn.contains(&recipient))
    }
    pub fn record_named_action(&mut self,id:ObjectId,label:&str)->Result<Option<u32>,crate::effects::ExecutionError>{
        self.record_named_action_with_objects(id,label,&[])
    }
    pub fn record_named_action_with_objects(&mut self,id:ObjectId,label:&str,objects:&[crate::snapshot::ObjectSnapshot])->Result<Option<u32>,crate::effects::ExecutionError>{
        let label=label.trim().to_ascii_lowercase();if label.is_empty(){return Ok(None)}
        let live=self.object(id).is_some_and(|object|object.zone==Zone::Battlefield)&&!self.is_phased_out(id);
        if !live&&objects.is_empty(){return Ok(None)}
        let turn=self.turn.turn_number;
        // Retain departed actors only through the turn their relational
        // receipts can still be read by a queued intervening-if ability.
        let battlefield=self.battlefield.iter().copied().collect::<HashSet<_>>();
        self.battlefield_flags_mut().named_action_counts.retain(|actor,labels|battlefield.contains(actor)||labels.values().any(|entry|entry.turn==turn));
        let total=if live{self.named_action_count(id,&label,false).saturating_add(1)}else{self.named_action_count(id,&label,false)};
        let count=if live{self.named_action_count(id,&label,true).saturating_add(1)}else{self.named_action_count(id,&label,true)};
        let entry=self.battlefield_flags_mut().named_action_counts.entry(id).or_default().entry(label).or_default();
        if entry.turn!=turn{entry.recipients_this_turn.clear();}entry.turn=turn;entry.total=total;entry.turn_count=count;
        entry.recipients_this_turn.extend(objects.iter().map(|object|object.object_id));
        if live{self.mark_object_changed_and_continuous_state_dirty(id);}
        Ok(live.then_some(total))
    }

    /// Record successful exact members of a source-owned collection. This is
    /// independent of any ability on either endpoint and survives ability loss.
    /// A distinct label or source incarnation has a distinct collection.
    pub fn note_source_collection(&mut self, source: ObjectId, source_zone: Option<Zone>,
        name: &str, member_zone: Zone, members: &[ObjectId]) -> bool {
        if name.is_empty() || !self.object(source).is_some_and(|object|self.find_object_by_stable_id(object.stable_id)==Some(source) && source_zone.is_none_or(|zone|object.zone==zone)) { return false; }
        let members=members.iter().copied().filter(|id|self.is_current_object_in_zone(*id,member_zone)).collect::<Vec<_>>();
        if members.is_empty() { return false; }
        let mut changed=false;
        if let Some(collection)=self.effect_store.source_object_collections.iter_mut().find(|collection|
            collection.source==source && collection.name==name && collection.source_zone==source_zone && collection.member_zone==member_zone) {
            for member in members { if !collection.members.contains(&member) { collection.members.push(member); changed=true; } }
        } else {
            self.effect_store.source_object_collections.push(SourceObjectCollection{source,source_zone,name:name.into(),member_zone,members});changed=true;
        }
        if changed { self.mark_continuous_state_dirty(); }
        changed
    }

    fn is_current_object_in_zone(&self, id:ObjectId, zone:Zone)->bool {
        self.object(id).is_some_and(|object|object.zone==zone && self.find_object_by_stable_id(object.stable_id)==Some(id))
    }

    /// Current exact members, independent of pending delayed watcher entries.
    /// Neither endpoint can revive a relation by leaving and returning.
    pub fn source_collection_objects(&self, source: ObjectId, name: &str) -> Vec<ObjectId> {
        let mut ids=self.effect_store.source_object_collections.iter()
            .filter(|collection|collection.source==source && collection.name==name && collection.source_zone.is_none_or(|zone|self.is_current_object_in_zone(source,zone)))
            .flat_map(|collection|collection.members.iter().copied().filter(|id|self.is_current_object_in_zone(*id,collection.member_zone)))
            .collect::<Vec<_>>();
        ids.sort();ids.dedup();ids
    }

    /// Event-only membership against a departing object's last known zone.
    /// Callers must supply only the current event's departed snapshots.
    pub(crate) fn source_collection_had_member(&self, source:ObjectId, name:&str,
        member:ObjectId, previous_zone:Zone)->bool {
        self.effect_store.source_object_collections.iter().any(|collection|
            collection.source==source && collection.name==name && collection.member_zone==previous_zone
            && collection.members.contains(&member)
            && collection.source_zone.is_none_or(|zone|self.is_current_object_in_zone(source,zone)))
    }

    /// Named statuses are battlefield-incarnation state, not copiable abilities.
    pub fn has_custom_status(&self, id: ObjectId, name: &str) -> bool {
        self.battlefield_flags.custom_statuses.get(&id).is_some_and(|statuses| statuses.contains_key(name))
            || self.battlefield_flags.custom_status_event_expiry.get(&id).is_some_and(|statuses| statuses.contains_key(name))
    }

    pub fn custom_status_names(&self, id: ObjectId) -> Vec<String> {
        self.battlefield_flags.custom_statuses.get(&id).into_iter().flat_map(|statuses| statuses.keys())
            .chain(self.battlefield_flags.custom_status_event_expiry.get(&id).into_iter().flat_map(|statuses| statuses.keys()))
            .cloned().collect::<std::collections::BTreeSet<_>>().into_iter().collect()
    }

    pub fn apply_custom_status_until_event(&mut self, id: ObjectId, name: &str, event: ironsmith_core::CustomStatusExpiryEvent) -> bool {
        if name.is_empty() || !self.object(id).is_some_and(|o| o.zone == Zone::Battlefield) { return false; }
        // A counter-absence lifetime that has already ended applies nothing.
        if let ironsmith_core::CustomStatusExpiryEvent::NoCounters(kind) = event
            && self.object(id).is_none_or(|object| object.counters.get(&kind).copied().unwrap_or(0) == 0)
        {
            return false;
        }
        let fresh = !self.has_custom_status(id, name);
        self.battlefield_flags_mut().custom_status_event_expiry.entry(id).or_default().entry(name.to_owned()).or_default().insert(event);
        self.mark_object_changed_and_continuous_state_dirty(id);
        fresh
    }

    pub(crate) fn expire_custom_status_event(&mut self, id: ObjectId, event: ironsmith_core::CustomStatusExpiryEvent) {
        let Some(statuses) = self.battlefield_flags_mut().custom_status_event_expiry.get_mut(&id) else { return; };
        let mut changed = false;
        statuses.retain(|_, events| { changed |= events.remove(&event); !events.is_empty() });
        if changed { self.mark_object_changed_and_continuous_state_dirty(id); }
    }

    pub fn set_custom_status_in_zone(&mut self, id: ObjectId, name: &str, zone: Zone, present: bool) -> bool {
        if name.is_empty() || !self.object(id).is_some_and(|object| object.zone == zone) { return false; }
        let had = self.has_custom_status(id, name);
        if present {
            self.battlefield_flags_mut().custom_statuses.entry(id).or_default().insert(name.to_owned(), false);
        } else {
            if let Some(statuses) = self.battlefield_flags_mut().custom_statuses.get_mut(&id) { statuses.remove(name); }
            if let Some(statuses) = self.battlefield_flags_mut().custom_status_event_expiry.get_mut(&id) { statuses.remove(name); }
        }
        if had != present { self.mark_object_changed_and_continuous_state_dirty(id); }
        had != present
    }

    pub fn set_custom_status_in_zone_with_cast_continuation(&mut self, id: ObjectId, name: &str,
        zone: Zone, present: bool, carry_to_stack: bool) -> bool {
        if name.is_empty() || !self.object(id).is_some_and(|object|object.zone==zone) { return false; }
        let changed=self.set_custom_status_in_zone(id,name,zone,present);
        if present && carry_to_stack {
            self.exile_tracking_mut().cast_continuation_statuses.entry(id).or_default().insert(name.to_owned());
        } else if let Some(names)=self.exile_tracking_mut().cast_continuation_statuses.get_mut(&id) {
            names.remove(name);
        }
        changed
    }

    pub fn apply_custom_status(&mut self, id: ObjectId, name: &str, until_end_of_turn: bool) -> bool {
        if name.is_empty() || self.is_phased_out(id)
            || !self.object(id).is_some_and(|object| object.zone == Zone::Battlefield) { return false; }
        let fresh = !self.has_custom_status(id, name);
        let statuses = self.battlefield_flags_mut().custom_statuses.entry(id).or_default();
        // A shorter repeated application cannot shorten a lasting status.
        statuses.entry(name.to_owned()).and_modify(|expires| *expires &= until_end_of_turn)
            .or_insert(until_end_of_turn);
        self.mark_object_changed_and_continuous_state_dirty(id);
        fresh
    }

    pub fn apply_custom_status_in_zone(&mut self, id: ObjectId, name: &str, zone: Zone) -> bool {
        if name.is_empty() || self.is_phased_out(id)
            || !self.object(id).is_some_and(|object| object.zone == zone) { return false; }
        let fresh = !self.has_custom_status(id, name);
        self.battlefield_flags_mut().custom_statuses.entry(id).or_default().insert(name.to_owned(), false);
        self.mark_object_changed_and_continuous_state_dirty(id);
        fresh
    }

    /// Every physical zone transition creates a new incarnation. Zone-bound
    /// designations never follow a StableId across that transition.
    pub(crate) fn clear_incarnation_custom_statuses(&mut self, id: ObjectId) {
        if self.battlefield_flags.custom_statuses.contains_key(&id)
            || self.battlefield_flags.custom_status_event_expiry.contains_key(&id)
        {
            self.battlefield_flags_mut().custom_statuses.remove(&id);
            self.battlefield_flags_mut().custom_status_event_expiry.remove(&id);
        }
    }

    pub fn cleanup_custom_statuses_end_of_turn(&mut self) {
        let changed: Vec<_> = self.battlefield_flags.custom_statuses.iter()
            .filter(|(_, statuses)| statuses.values().any(|expires| *expires))
            .map(|(id, _)| *id).collect();
        self.battlefield_flags_mut().custom_statuses.retain(|_, statuses| {
            statuses.retain(|_, expires| !*expires);
            !statuses.is_empty()
        });
        for id in changed {
            self.mark_object_changed_and_continuous_state_dirty(id);
        }
    }

    pub fn is_harnessed(&self, id: ObjectId) -> bool {
        self.battlefield_flags.harnessed.contains(&id)
    }

    pub fn harness(&mut self, id: ObjectId) -> bool {
        if !self
            .object(id)
            .is_some_and(|object| object.zone == Zone::Battlefield)
        {
            return false;
        }
        let changed = self.battlefield_flags_mut().harnessed.insert(id);
        if changed {
            self.mark_continuous_state_dirty();
        }
        changed
    }

    pub fn is_case_solved(&self, id: ObjectId) -> bool {
        self.battlefield_flags.solved_cases.contains(&id)
    }

    /// A Class permanent's level (CR 716.2). Classes are level 1 unless they
    /// gained a level; this is a designation, not level counters (716.4).
    pub fn class_level(&self, id: ObjectId) -> u32 {
        self.battlefield_flags
            .class_levels
            .get(&id)
            .copied()
            .unwrap_or(1)
    }

    /// Set a Class permanent's level. Returns true if this changed game state.
    pub fn set_class_level(&mut self, id: ObjectId, level: u32) -> bool {
        let previous = self.class_level(id);
        if previous == level {
            return false;
        }
        if level <= 1 {
            self.battlefield_flags_mut().class_levels.remove(&id);
        } else {
            self.battlefield_flags_mut().class_levels.insert(id, level);
        }
        self.mark_object_changed_and_continuous_state_dirty(id);
        true
    }

    /// Mark a Case permanent solved. Returns true if this changed game state.
    pub fn solve_case(&mut self, id: ObjectId) -> bool {
        let changed = self.battlefield_flags_mut().solved_cases.insert(id);
        if changed {
            self.mark_object_changed_and_continuous_state_dirty(id);
        }
        changed
    }

    /// Check if a permanent is saddled (until end of turn).
    pub fn is_saddled(&self, id: ObjectId) -> bool {
        self.battlefield_flags
            .saddled_until_end_of_turn
            .contains(&id)
    }

    /// Mark a permanent as saddled until end of turn.
    pub fn set_saddled_until_end_of_turn(&mut self, id: ObjectId) {
        if self
            .battlefield_flags_mut()
            .saddled_until_end_of_turn
            .insert(id)
        {
            self.mark_object_changed_and_continuous_state_dirty(id);
        }
    }

    /// Check if a permanent is flipped.
    pub fn is_flipped(&self, id: ObjectId) -> bool {
        self.battlefield_flags.flipped.contains(&id)
    }

    /// Flip a permanent.
    pub fn flip(&mut self, id: ObjectId) {
        self.mark_continuous_state_dirty();
        self.battlefield_flags_mut().flipped.insert(id);
    }

    /// Flip a flip-card permanent, updating every applicable component of a
    /// merged permanent as required by CR 730.2h.
    pub fn flip_permanent(&mut self, id: ObjectId) -> bool {
        if self.is_flipped(id) {
            return false;
        }

        // Flipped status and the face-down overlay are independent (710.2).
        // Change the underlying face, then reinstate the same public overlay;
        // otherwise turning face up would restore the pre-flip characteristics.
        let overlay = self.object(id).and_then(|object| {
            object.face_down_cast_state.as_ref().map(|state| {
                (state.disguise_ward, state.custom_copiable_values.clone())
            })
        });
        if let Some((disguise_ward, custom)) = overlay {
            self.object_mut(id).unwrap().end_face_down_cast_overlay();
            let was_face_down = self.battlefield_flags_mut().face_down.remove(&id);
            let changed = self.flip_permanent(id);
            let object = self.object_mut(id).unwrap();
            object.apply_face_down_cast_overlay_with_disguise_ward(disguise_ward);
            if let Some(custom) = custom {
                object.apply_custom_face_down_overlay(*custom);
            }
            if was_face_down {
                self.battlefield_flags_mut().face_down.insert(id);
            }
            return changed;
        }

        if let Some(values) = self.object(id).and_then(|object| object.copied_face_values.clone()) {
            if values.copy_face_layout == crate::card::LinkedFaceLayout::Flip {
                if let Some(other) = &values.other_copy_face {
                    self.object_mut(id).unwrap().copy_copiable_values_from_values(other);
                    self.object_mut(id).unwrap().copied_face_values = Some(values);
                    self.flip(id);
                    return true;
                }
            }
        }
        // An ongoing copy effect carries its own frozen flip half.
        if self.object(id).is_some_and(|object| object.linked_face_layout != crate::card::LinkedFaceLayout::Flip)
            && self.calculated_copiable_values(id).is_some_and(|values|
            values.copy_face_layout == crate::card::LinkedFaceLayout::Flip && values.other_copy_face.is_some()) {
            self.flip(id);
            return true;
        }

        let merged_stable_id = self.object(id).and_then(|object| {
            self.commander_tracking
                .merged_permanents
                .contains_key(&object.stable_id)
                .then_some(object.stable_id)
        });
        if let Some(stable_id) = merged_stable_id {
            let Some(mut merged) = self
                .commander_tracking
                .merged_permanents
                .get(&stable_id)
                .cloned()
            else {
                return false;
            };
            let mut changed = false;
            for component in &mut merged.components {
                if component.flipped || !is_flip_card_layout(component.object.linked_face_layout) {
                    continue;
                }
                let Some(other_definition) = self.linked_face_definition_by_name_or_id(
                    component.object.other_face_name.as_deref(),
                    component.object.other_face,
                ) else {
                    continue;
                };
                component.object.apply_flipped_face(&other_definition);
                component.flipped = true;
                changed = true;
            }
            if !changed {
                return false;
            }
            self.commander_tracking_mut()
                .merged_permanents
                .insert(stable_id, merged);
            self.refresh_merged_permanent_characteristics(id);
            self.flip(id);
            return true;
        }

        let Some(object) = self.object(id) else {
            return false;
        };
        // Only a flip card can flip; a double-faced or split card isn't one.
        if !is_flip_card_layout(object.linked_face_layout) {
            return false;
        }
        let Some(other_definition) = self.linked_face_definition_by_name_or_id(
            object.other_face_name.as_deref(),
            object.other_face,
        ) else {
            return false;
        };
        if let Some(object) = self.object_mut(id) {
            object.apply_flipped_face(&other_definition);
        }
        self.flip(id);
        true
    }

    /// Check if a permanent is face-down.
    pub fn is_face_down(&self, id: ObjectId) -> bool {
        self.battlefield_flags.face_down.contains(&id) || self.drawn_card_waits_for_announcement(id)
    }

    /// Eligibility for turning an existing permanent face down (CR 712.11).
    /// This is deliberately separate from `set_face_down`: a double-faced
    /// card can enter face down through manifest, cloak, or a face-down cast.
    /// Whether this object is a physical double-faced card (CR 712). Adventurer
    /// and Omen cards share the linked-face representation but have one face.
    pub(crate) fn object_is_physical_double_faced_card(
        &self,
        object: &crate::object::Object,
    ) -> bool {
        if object.linked_face_layout != LinkedFaceLayout::TransformLike {
            return false;
        }
        let single_faced_inset = |subtypes: &[crate::types::Subtype]| {
            subtypes.contains(&crate::types::Subtype::Adventure)
                || subtypes.contains(&crate::types::Subtype::Omen)
        };
        if single_faced_inset(&object.subtypes) {
            return false;
        }
        !self
            .linked_face_definition_by_name_or_id(
                object.other_face_name.as_deref(),
                object.other_face,
            )
            .is_some_and(|other| single_faced_inset(&other.card.subtypes))
    }

    /// CR 713.7 concerns the physical card, even while it copies something else.
    fn object_is_meld_front(&self, object: &crate::object::Object) -> bool {
        if object.kind != crate::object::ObjectKind::Card {
            return false;
        }
        let name = object.enters_as_copy_restore_state.as_ref()
            .map_or(object.name.as_ref(), |state| state.printed.name.as_ref());
        crate::cards::meld_counterpart_name(name).is_some()
            || self.linked_face_definitions_by_name.get(name)
                .is_some_and(|definition| definition.card.meld_partner_name.is_some())
    }

    pub fn can_turn_face_down_permanent(&self, id: ObjectId) -> bool {
        let Some(object) = self.object(id) else {
            return false;
        };
        if object.zone != Zone::Battlefield || self.is_face_down(id) || self.is_phased_out(id) {
            return false;
        }
        let double_faced =
            |object: &crate::object::Object| self.object_is_physical_double_faced_card(object);
        // CR 712.13 and 713.7 cover double-faced cards, meld fronts and melded permanents.
        if self.object_is_meld_front(object) || double_faced(object)
            || self
                .commander_tracking
                .melded_permanents
                .contains_key(&object.stable_id)
        {
            return false;
        }
        !self
            .commander_tracking
            .merged_permanents
            .get(&object.stable_id)
            .is_some_and(|merged| {
                merged
                    .components
                    .iter()
                    .any(|component| double_faced(&component.object))
            })
    }

    /// Set an object face down.
    ///
    /// CR 731.2f turns every face-up component of a merged permanent face
    /// down. CR 731.2j forbids the action if the face-up merged permanent
    /// contains a double-faced card.
    pub fn set_face_down(&mut self, id: ObjectId) -> bool {
        // CR 708.2b: a second face-down instruction does not change the
        // existing overlay or the status of any underlying merged component.
        if self.is_face_down(id) {
            return false;
        }
        // CR 713.7: a melded permanent cannot be turned face down.
        if self.object(id).is_some_and(|object| {
            object.zone == Zone::Battlefield
                && self
                    .commander_tracking
                    .melded_permanents
                    .contains_key(&object.stable_id)
        }) {
            return false;
        }
        let merged_stable_id = self.object(id).and_then(|object| {
            self.commander_tracking
                .merged_permanents
                .contains_key(&object.stable_id)
                .then_some(object.stable_id)
        });
        if let Some(stable_id) = merged_stable_id {
            let contains_double_faced_card = self
                .commander_tracking
                .merged_permanents
                .get(&stable_id)
                .is_some_and(|merged| {
                    merged.components.iter().any(|component| {
                        component.object.kind == crate::object::ObjectKind::Card
                            && self.object_is_physical_double_faced_card(&component.object)
                    })
                });
            if contains_double_faced_card {
                return false;
            }
            if let Some(merged) = self
                .commander_tracking_mut()
                .merged_permanents
                .get_mut(&stable_id)
            {
                for component in &mut merged.components {
                    component.face_down = true;
                    component.object.apply_face_down_cast_overlay();
                }
            }
        }

        // Store the underlying characteristics on the object so layer 1b can
        // apply after any layer-1a copy effect. This same reversible overlay is
        // already used by morph-style face-down casting.
        let overlay_changed = self.object_store.object_mut(id).is_some_and(|object| {
            matches!(object.zone, Zone::Battlefield | Zone::Stack)
                && object.apply_face_down_cast_overlay()
        });
        let face_status_changed = self.battlefield_flags_mut().face_down.insert(id);
        if face_status_changed || overlay_changed {
            self.mark_face_down_state_changed(id);
        }
        face_status_changed || overlay_changed
    }

    pub(crate) fn set_face_down_form(&mut self, id: ObjectId, form: &ironsmith_core::effect::FaceDownForm) {
        if let Some(object) = self.object_mut(id) {
            object.apply_face_down_form(form, &[]);
            let stable = object.stable_id;
            if let Some(merged) = self.commander_tracking_mut().merged_permanents.get_mut(&stable)
                && let Some(top) = merged.components.first_mut()
            {
                top.object.apply_face_down_form(form, &[]);
            }
            self.mark_face_down_state_changed(id);
        }
    }

    pub fn set_described_face_down(&mut self, id: ObjectId) {
        if self.battlefield_flags_mut().described_face_down.insert(id) {
            self.mark_object_changed_and_continuous_state_dirty(id);
        }
    }

    pub fn has_printed_cost_turn_face_up_permission(&self, id: ObjectId) -> bool {
        self.is_manifested(id) || self.is_cloaked(id)
            || self.battlefield_flags.described_face_down.contains(&id)
    }

    /// Mark a face-down permanent as manifested.
    pub fn set_manifested(&mut self, id: ObjectId) {
        if self.battlefield_flags_mut().manifested.insert(id) {
            self.mark_object_changed_and_continuous_state_dirty(id);
        }
    }

    /// Record cloak on the exact battlefield incarnation. Current ward and
    /// characteristics cannot reconstruct this provenance.
    pub fn set_cloaked(&mut self, id: ObjectId) {
        if self.battlefield_flags_mut().cloaked.insert(id) {
            self.mark_object_changed_and_continuous_state_dirty(id);
        }
    }

    pub fn is_cloaked(&self, id: ObjectId) -> bool {
        self.battlefield_flags.cloaked.contains(&id)
    }

    /// Check if a permanent is manifested.
    pub fn is_manifested(&self, id: ObjectId) -> bool {
        self.battlefield_flags.manifested.contains(&id)
    }

    /// Whether an object can currently be turned face up.
    ///
    /// CR 731.2g prohibits turning up a face-down merged permanent that
    /// contains an instant or sorcery card.
    pub fn can_turn_face_up_permanent(&self, id: ObjectId) -> bool {
        if !self.is_face_down(id) || self.is_phased_out(id) {
            return false;
        }
        !self
            .effect_store
            .cant_effects
            .cant_turn_face_up
            .contains(&id)
            && !self.merged_permanent_blocks_turn_face_up(id)
            && !self.manifested_spell_card_blocks_turn_face_up(id)
    }

    /// CR 701.40g, 701.58g: a manifested or cloaked permanent represented by
    /// an instant or sorcery card can't be turned face up. Only a face-down
    /// battlefield permanent can be one (morph and disguise need a permanent
    /// card), so the printed card types under the face-down overlay decide.
    /// An identity the local engine doesn't know yet (a hidden placeholder)
    /// is not blocked here.
    fn manifested_spell_card_blocks_turn_face_up(&self, id: ObjectId) -> bool {
        let Some(object) = self.object(id) else {
            return false;
        };
        if object.zone != Zone::Battlefield || !self.is_face_down(id) {
            return false;
        }
        let card_types = object
            .physical_card_under_face_down()
            .map(|state| &state.card_types)
            .unwrap_or(&object.card_types);
        object.kind == crate::object::ObjectKind::Card
            && (card_types.contains(&CardType::Instant) || card_types.contains(&CardType::Sorcery))
    }

    fn known_reveal_identity(&self, object: &Object) -> Option<(StableId, String)> {
        if object.kind == crate::object::ObjectKind::Card && object.card.is_none() {
            return None;
        }
        Some((object.stable_id, object.revealed_identity_name().to_string()))
    }

    pub(crate) fn record_known_identity_reveal(&mut self, object: &Object, player: PlayerId) {
        if let Some((stable, name)) = self.known_reveal_identity(object) {
            self.publish_card_reveal(stable, player, name);
        }
    }

    pub(crate) fn record_face_down_reveal(&mut self, id: ObjectId, player: PlayerId) {
        if let Some((stable, name)) = self.object(id).and_then(|o| self.known_reveal_identity(o)) {
            self.publish_card_reveal(stable, player, name);
        }
    }

    /// CR 708.9 and 702.143f. Inspect the physical components even when the
    /// merged permanent's top card is face up. Each identity is revealed once.
    pub(super) fn face_down_reveals(&self, owner: Option<PlayerId>) -> Vec<(StableId, PlayerId, String)> {
        let mut reveals = Vec::new();
        let mut collect = |object: &Object| {
            if owner.is_none_or(|p| p == object.owner)
                && let Some((stable, name)) = self.known_reveal_identity(object)
            {
                reveals.push((stable, object.owner, name));
            }
        };
        for id in &self.battlefield_flags.face_down {
            let Some(object) = self.object(*id) else { continue };
            if match object.zone {
                Zone::Stack => true,
                Zone::Battlefield => self.merged_permanent(object.stable_id).is_none(),
                Zone::Exile => self.is_prepared_face_down(*id),
                _ => false,
            } {
                collect(object);
            }
        }
        for merged in self.commander_tracking.merged_permanents.values() {
            for component in &merged.components {
                if component.face_down {
                    collect(&component.destination_object);
                }
            }
        }
        // CR 702.106e also reveals face-down conspiracies in the command zone.
        for id in self.conspiracy_cards() {
            if self.is_face_down_conspiracy(id)
                && let Some(object) = self.object(id)
            {
                collect(object);
            }
        }
        reveals.sort_unstable_by_key(|(stable, _, _)| *stable);
        reveals
    }

    pub(crate) fn reveal_face_down_objects(&mut self, owner: Option<PlayerId>) {
        self.publish_face_down_reveals(self.face_down_reveals(owner));
    }

    pub(super) fn publish_face_down_reveals(&mut self, reveals: Vec<(StableId, PlayerId, String)>) {
        for (stable, player, name) in reveals {
            self.publish_card_reveal(stable, player, name);
        }
    }

    fn publish_card_reveal(&mut self, stable_id: StableId, player: PlayerId, name: String) {
        self.metadata.public_card_reveals.push_back(PublicCardReveal {
            stable_id,
            player,
            name: name.clone(),
        });
        self.record_ui_effect_event("reveal", Some(player), None, vec![stable_id], None, Some(name));
    }

    pub fn public_card_reveals(&self) -> impl ExactSizeIterator<Item = &PublicCardReveal> {
        self.metadata.public_card_reveals.iter()
    }

    /// Publish required terminal disclosures, including newly authenticated cards.
    pub fn reveal_face_down_objects_at_game_end(&mut self) {
        let reveals = self.unpublished_end_reveals();
        self.metadata.end_reveals_published.get_or_insert_with(Default::default)
            .extend(reveals.iter().map(|(stable, _, _)| *stable));
        for (stable, player, name) in reveals {
            self.publish_card_reveal(stable, player, name);
        }
    }

    // A terminal state can be queried again after a private card is opened.
    fn unpublished_end_reveals(&self) -> Vec<(StableId, PlayerId, String)> {
        let mut reveals = self.face_down_reveals(None);
        if let Some(published) = &self.metadata.end_reveals_published {
            reveals.retain(|(stable, _, _)| !published.contains(stable));
        }
        reveals
    }

    /// Carry public information into the game that will next be visible.
    pub(super) fn inherit_ending_game_reveals(&mut self, ending: &GameState) {
        self.metadata.public_card_reveals = ending.metadata.public_card_reveals.clone();
        self.publish_face_down_reveals(ending.unpublished_end_reveals());
    }

    fn reveal_face_down_permanent_for_failed_turn_face_up(&mut self, id: ObjectId) {
        if let Some(controller) = self.current_controller(id) {
            self.record_face_down_reveal(id, controller);
        }
    }

    fn merged_permanent_blocks_turn_face_up(&self, id: ObjectId) -> bool {
        let Some(object) = self.object(id) else {
            return true;
        };
        self.commander_tracking
            .merged_permanents
            .get(&object.stable_id)
            .is_some_and(|merged| {
                merged.components.iter().any(|component| {
                    let card_types = &component.destination_object.card_types;
                    component.object.kind == crate::object::ObjectKind::Card
                        && (card_types.contains(&CardType::Instant)
                            || card_types.contains(&CardType::Sorcery))
                })
            })
    }

    fn reveal_merged_permanent_for_failed_turn_face_up(&mut self, id: ObjectId) {
        let Some(controller) = self.current_controller(id) else { return };
        let Some(merged) = self.object(id).and_then(|o| self.merged_permanent(o.stable_id)) else {
            return;
        };
        let identities: Vec<_> = merged.components.iter()
            .filter_map(|component| self.known_reveal_identity(&component.destination_object))
            .collect();
        for (stable, name) in identities {
            self.publish_card_reveal(stable, controller, name);
        }
    }

    /// Turn an object face up, including every face-down merged component.
    pub fn set_face_up(
        &mut self,
        id: ObjectId,
    ) -> Result<bool, crate::static_ability_processor::StaticEffectDiscoveryError> {
        let checkpoint = self.clone();
        let result = (|| {
            self.refresh_continuous_state()?;
            let changed = self.set_face_up_with_current_restrictions(id);
            if changed {
                self.refresh_continuous_state()?;
            }
            Ok(changed)
        })();
        if result.is_err() {
            self.restore_execution_checkpoint(checkpoint, false);
        }
        result
    }

    /// Calculate the face-up view for a query, without executing immediate
    /// programmes or rules procedures belonging to an actual game action.
    pub(crate) fn hypothetical_face_up(
        &self,
        id: ObjectId,
    ) -> Result<Option<Self>, crate::static_ability_processor::StaticEffectDiscoveryError> {
        let mut snapshot = self.continuous_query_snapshot()?;
        if !snapshot.set_face_up_with_current_restrictions(id) {
            return Ok(None);
        }
        Ok(Some(snapshot.continuous_query_snapshot()?))
    }

    fn set_face_up_with_current_restrictions(&mut self, id: ObjectId) -> bool {
        if self
            .effect_store
            .cant_effects
            .cant_turn_face_up
            .contains(&id)
        {
            return false;
        }
        if !self.is_face_down(id) || self.is_phased_out(id) {
            return false;
        }
        if self.merged_permanent_blocks_turn_face_up(id) {
            // CR 731.2g requires the failed action to reveal the permanent,
            // leave it face down, and emit no turned-face-up event.
            self.reveal_merged_permanent_for_failed_turn_face_up(id);
            return false;
        }
        if self.manifested_spell_card_blocks_turn_face_up(id) {
            // CR 701.40g / 701.58g: reveal it and leave it face down; no
            // "turned face up" event (callers emit none on `false`).
            self.reveal_face_down_permanent_for_failed_turn_face_up(id);
            return false;
        }
        let merged_stable_id = self.object(id).and_then(|object| {
            self.commander_tracking
                .merged_permanents
                .contains_key(&object.stable_id)
                .then_some(object.stable_id)
        });
        if let Some(stable_id) = merged_stable_id
            && let Some(merged) = self
                .commander_tracking_mut()
                .merged_permanents
                .get_mut(&stable_id)
        {
            for component in &mut merged.components {
                component.face_down = false;
                component.object.end_face_down_cast_overlay();
            }
        }
        let _ = self
            .object_store
            .object_mut(id)
            .is_some_and(|object| object.end_face_down_cast_overlay());
        if merged_stable_id.is_some() {
            self.refresh_merged_permanent_characteristics(id);
        }
        let (face_down_changed, origin_changed) = {
            let flags = self.battlefield_flags_mut();
            (
                flags.face_down.remove(&id),
                flags.manifested.remove(&id) | flags.cloaked.remove(&id) | flags.described_face_down.remove(&id),
            )
        };
        if face_down_changed {
            self.expire_custom_status_event(id, ironsmith_core::CustomStatusExpiryEvent::TurnsFaceUp);
            for action in &mut self.effect_store.repeatable_mana_payment_actions {
                if action.source == id && action.restrictions.face_down_exile_cast.is_some() {
                    action.restrictions.remaining_uses = Some(0);
                }
            }
            self.mark_face_down_state_changed(id);
        } else if origin_changed {
            self.mark_object_changed_and_continuous_state_dirty(id);
        }
        face_down_changed
    }

    /// Return how many times a permanent has transformed since it entered the battlefield.
    pub fn transform_count(&self, id: ObjectId) -> u64 {
        self.battlefield_flags
            .transform_count
            .get(&id)
            .copied()
            .unwrap_or(0)
    }

    /// Record that a permanent transformed and refresh its timestamp per CR 613.7g.
    pub fn mark_transformed(&mut self, id: ObjectId) {
        self.mark_continuous_state_dirty();
        let next = self
            .battlefield_flags
            .transform_count
            .get(&id)
            .copied()
            .unwrap_or(0)
            .saturating_add(1);
        self.battlefield_flags_mut()
            .transform_count
            .insert(id, next);
        self.effect_store.continuous_effects.record_entry(id);
        self.restamp_object_stickers(id);
        if let Some(stable_id) = self.object(id).map(|o| o.stable_id) {
            self.record_ui_effect_event("transform", None, None, vec![stable_id], None, None);
        }
    }

    /// Return how many times a permanent has mutated since it entered the battlefield.
    pub fn mutation_count(&self, id: ObjectId) -> u32 {
        self.battlefield_flags
            .mutation_count
            .get(&id)
            .copied()
            .unwrap_or(0)
    }

    /// Record that a permanent mutated.
    pub fn mark_mutated(&mut self, id: ObjectId) {
        let next = self.mutation_count(id).saturating_add(1);
        self.battlefield_flags_mut().mutation_count.insert(id, next);
    }

    /// Transform a transform-like permanent in place.
    pub fn transform_permanent(
        &mut self,
        id: ObjectId,
    ) -> Result<bool, crate::static_ability_processor::StaticEffectDiscoveryError> {
        let checkpoint = self.clone();
        let result = (|| {
            self.refresh_continuous_state()?;
            let transformed = self.transform_permanent_with_current_restrictions(id);
            if transformed {
                // The new face can introduce a failing discovery graph. Do not
                // return success with its face, timestamp or notification committed.
                self.refresh_continuous_state()?;
            }
            Ok(transformed)
        })();
        if result.is_err() {
            self.restore_execution_checkpoint(checkpoint, false);
        }
        result
    }

    /// One instruction transforms all admitted original objects before any
    /// post-transform program can observe or alter another original recipient.
    pub(crate) fn transform_permanents_in_instruction(
        &mut self, ids: &[ObjectId],
    ) -> Result<Vec<ObjectId>, crate::static_ability_processor::StaticEffectDiscoveryError> {
        let checkpoint = self.clone();
        let result = (|| {
            self.refresh_continuous_state()?;
            let mut seen = std::collections::HashSet::new();
            let admitted = ids.iter().copied().filter(|id| seen.insert(*id))
                .filter(|id| !self.is_face_down(*id) && !self.is_phased_out(*id) && self.can_transform(*id))
                .collect::<Vec<_>>();
            let mut changed = Vec::new();
            for id in admitted {
                if self.transform_permanent_prevalidated(id) { changed.push(id); }
            }
            if !changed.is_empty() { self.refresh_continuous_state()?; }
            Ok(changed)
        })();
        if result.is_err() { self.restore_execution_checkpoint(checkpoint, false); }
        result
    }

    fn transform_permanent_with_current_restrictions(&mut self, id: ObjectId) -> bool {
        // CR 712.15a / 702.26b apply equally to transform and convert.
        if self.is_face_down(id) || self.is_phased_out(id) || !self.can_transform(id) {
            return false;
        }
        self.transform_permanent_prevalidated(id)
    }

    fn transform_permanent_prevalidated(&mut self, id: ObjectId) -> bool {
        let merged_stable_id = self.object(id).and_then(|object| {
            self.commander_tracking
                .merged_permanents
                .contains_key(&object.stable_id)
                .then_some(object.stable_id)
        });
        if let Some(stable_id) = merged_stable_id {
            let Some(mut merged) = self
                .commander_tracking
                .merged_permanents
                .get(&stable_id)
                .cloned()
            else {
                return false;
            };
            let mut transformed = false;
            for component in &mut merged.components {
                if component.object.linked_face_layout != LinkedFaceLayout::TransformLike {
                    continue;
                }
                let Some(other_definition) = self.linked_face_definition_by_name_or_id(
                    component.object.other_face_name.as_deref(),
                    component.object.other_face,
                ) else {
                    continue;
                };
                if other_definition
                    .card
                    .card_types
                    .contains(&CardType::Instant)
                    || other_definition
                        .card
                        .card_types
                        .contains(&CardType::Sorcery)
                {
                    continue;
                }
                component.object.apply_transforming_face(&other_definition);
                transformed = true;
            }
            if !transformed {
                return false;
            }
            self.commander_tracking_mut()
                .merged_permanents
                .insert(stable_id, merged);
            self.refresh_merged_permanent_characteristics(id);
            self.mark_transformed(id);
            return true;
        }
        let Some(target) = self.object(id) else {
            return false;
        };
        if target.zone != Zone::Battlefield
            || target.linked_face_layout != LinkedFaceLayout::TransformLike
        {
            return false;
        }
        let Some(other_def) = self.linked_face_definition_by_name_or_id(
            target.other_face_name.as_deref(),
            target.other_face,
        ) else {
            return false;
        };
        if other_def.card.card_types.contains(&CardType::Instant)
            || other_def.card.card_types.contains(&CardType::Sorcery)
        {
            return false;
        }
        let handles = self.object_store.shared_handles_for_definition(&other_def);
        if let Some(obj) = self.object_mut(id) {
            obj.apply_transforming_face_with_shared(&other_def, &handles);
        }
        self.mark_transformed(id);
        true
    }

    /// `false` proves the object has no daybound/nightbound behavior
    /// (`has_day_night_transform_behavior` is false for both): it prints no
    /// such ability on either face or component, and no live continuous
    /// effect could grant one.
    fn object_may_have_day_night_behavior(&self, object: &crate::object::Object) -> bool {
        object.other_face.is_some()
            || object.other_face_name.is_some()
            || self.commander_tracking.merged_permanents.contains_key(&object.stable_id)
            || object.abilities.iter().any(|ability| {
                matches!(&ability.kind, crate::ability::AbilityKind::Static(static_ability)
                    if Self::static_is_day_night(static_ability))
            })
            || self.static_ability_may_be_granted(&Self::static_is_day_night)
    }

    pub(super) fn static_is_day_night(ability: &crate::static_abilities::StaticAbility) -> bool {
        use crate::static_abilities::StaticAbilityId::{Daybound, Nightbound};
        matches!(ability.id(), Daybound | Nightbound)
            || matches!(ability.keyword_marker_mechanic(),
                Some(ironsmith_core::KeywordMarkerMechanic::DayNightTransformDefinition { .. }))
    }

    pub(crate) fn has_day_night_transform_behavior(&self, id: ObjectId, ability_id: crate::static_abilities::StaticAbilityId) -> bool {
        if self.current_has_static_ability_id(id, ability_id) { return true; }
        let day_face = ability_id == crate::static_abilities::StaticAbilityId::Daybound;
        self.current_characteristics_shared(id).is_some_and(|current| current.static_abilities.iter().any(|ability|
            ability.is_active(self, id) && ability.keyword_marker_mechanic() == Some(ironsmith_core::KeywordMarkerMechanic::DayNightTransformDefinition { day_face })
        ))
    }

    fn permanent_has_day_night_keyword(
        &self,
        id: ObjectId,
        ability_id: crate::static_abilities::StaticAbilityId,
    ) -> bool {
        !self.is_phased_out(id)
            && !self.is_face_down(id)
            && self
                .object(id)
                .is_some_and(|object| object.zone == Zone::Battlefield)
            && self.has_day_night_transform_behavior(id, ability_id)
    }

    /// CR 702.145d/g: any permanent with daybound or nightbound, including a
    /// face-down one that was granted the keyword, sets day or night.
    fn permanent_has_day_night_keyword_for_designation(
        &self,
        id: ObjectId,
        ability_id: crate::static_abilities::StaticAbilityId,
    ) -> bool {
        !self.is_phased_out(id)
            && self
                .object(id)
                .is_some_and(|object| object.zone == Zone::Battlefield)
            && self.has_day_night_transform_behavior(id, ability_id)
    }

    /// Whether a permanent currently has daybound or nightbound, which carry
    /// the "can't transform except due to its daybound/nightbound ability"
    /// restriction (CR 702.145b/e).
    pub(crate) fn permanent_has_day_or_nightbound(&self, id: ObjectId) -> bool {
        use crate::static_abilities::StaticAbilityId::{Daybound, Nightbound};
        self.permanent_has_day_night_keyword(id, Daybound)
            || self.permanent_has_day_night_keyword(id, Nightbound)
    }

    fn permanent_has_transforming_component(&self, id: ObjectId) -> bool {
        let Some(object) = self.object(id) else {
            return false;
        };
        self.commander_tracking
            .merged_permanents
            .get(&object.stable_id)
            .map(|merged| {
                merged.components.iter().any(|component| {
                    component.object.linked_face_layout == LinkedFaceLayout::TransformLike
                })
            })
            .unwrap_or(object.linked_face_layout == LinkedFaceLayout::TransformLike)
    }

    fn object_starts_daytime_if_unset_as_enters(object: &Object) -> bool {
        object.has_static_ability_id(
            crate::static_abilities::StaticAbilityId::DayNightStartsDayAsEnters,
        )
    }

    /// Apply day/nightbound transformations for the current day/night designation.
    pub fn apply_day_nightbound_transformations(&mut self) {
        self.try_apply_day_nightbound_transformations()
            .expect("day/night transformations require successful continuous discovery");
    }

    pub fn try_apply_day_nightbound_transformations(
        &mut self,
    ) -> Result<(), crate::static_ability_processor::StaticEffectDiscoveryError> {
        self.refresh_continuous_state()?;
        self.apply_day_nightbound_transformations_with_current_restrictions();
        Ok(())
    }

    pub(super) fn apply_day_nightbound_transformations_with_current_restrictions(
        &mut self,
    ) -> bool {
        use crate::static_abilities::StaticAbilityId::{Daybound, Nightbound};
        // No designation or transformation is possible without either
        // keyword. Keep the layered scan for grants and unusual faces.
        if self.effect_free_gate_open()
            && crate::continuous::characteristic_memo_context(self).is_none()
            && !self.board_static_summary().day_night
            && !self.static_ability_may_be_granted(&Self::static_is_day_night)
        {
            #[cfg(feature = "paranoid-invariants")]
            for &id in &self.battlefield {
                assert!(!self.has_day_night_transform_behavior(id, Daybound)
                    && !self.has_day_night_transform_behavior(id, Nightbound));
            }
            return false;
        }
        let ids = self.battlefield.clone();
        let mut designation_changed = false;
        if !self.has_day_night() {
            // CR 702.145d/g apply immediately, including when an ability is
            // gained or a permanent phases in, not only upon entry.
            let daybound = ids
                .iter()
                .any(|&id| self.permanent_has_day_night_keyword_for_designation(id, Daybound));
            let nightbound = ids
                .iter()
                .any(|&id| self.permanent_has_day_night_keyword_for_designation(id, Nightbound));
            if !daybound && !nightbound {
                return false;
            }
            designation_changed = self.set_day_night_designation(daybound);
        }
        let mut transformed = false;
        for id in ids {
            let should_transform = self.object(id).is_some_and(|object| {
                object.zone == Zone::Battlefield
                    && self.permanent_has_transforming_component(id)
                    // CR 702.145c/f: a daybound permanent transforms at night
                    // only while front face up; a nightbound one by day only
                    // while back face up.
                    && ((self.is_night()
                        && self.permanent_has_day_night_keyword(id, Daybound)
                        && !self.is_transformed_permanent(id))
                        || (!self.is_night()
                            && self.permanent_has_day_night_keyword(id, Nightbound)
                            && self.is_transformed_permanent(id)))
            });
            if should_transform && self.transform_permanent_with_current_restrictions(id) {
                transformed = true;
                // CR 702.145b/e, 701.27e: the permanent transforms, so
                // "transforms into" triggers see it and "As this transforms"
                // programs (CR 712.20) run; those need a decision maker and are
                // applied before the next priority (see check_and_apply_sbas_with).
                // Publication waits for all "as transforms" programs. An
                // early pending event can be drained before those choices by
                // the next state-based-action owner.
                self.turn_store.pending_day_night_as_transforms.push(id);
            }
        }
        transformed || designation_changed
    }

    /// Run "As this transforms" programs (CR 712.20) for permanents that
    /// transformed because day became night or night became day.
    pub(crate) fn apply_pending_day_night_as_transforms(
        &mut self,
        decision_maker: &mut dyn crate::decision::DecisionMaker,
    ) -> Result<(), crate::game_loop::GameLoopError> {
        if self.turn_store.pending_day_night_as_transforms.is_empty() {
            return Ok(());
        }
        let checkpoint = self.clone();
        let result = (|| {
            let (mut completed, observations) =
                crate::effects::with_action_observations(self, |game| {
                    let mut completed = Vec::new();
                    while let Some(id) = game
                        .turn_store
                        .pending_day_night_as_transforms
                        .first()
                        .copied()
                    {
                        if let Some(controller) = game
                            .object(id)
                            .filter(|object| object.zone == Zone::Battlefield)
                            .and_then(|_| game.current_controller(id))
                        {
                            game.execute_as_transforms_effect_programs(
                                id,
                                controller,
                                decision_maker,
                            )?;
                            if decision_maker.awaiting_choice() {
                                return Ok(completed);
                            }
                        }
                        game.turn_store.pending_day_night_as_transforms.remove(0);
                        let provenance = game
                            .provenance_graph_mut()
                            .alloc_root_event(crate::events::EventKind::Transformed);
                        completed.push(crate::triggers::TriggerEvent::new_with_provenance(
                            crate::events::other::TransformedEvent::new(id),
                            provenance,
                        ));
                    }
                    Ok(completed)
                })?;
            if decision_maker.awaiting_choice() {
                return Ok(());
            }
            // All day/night changes and "as transforms" choices belong to
            // one completed operation. Never freeze intermediate faces.
            crate::effects::observe_lifecycle_completions_with_observations(
                self,
                &mut completed,
                &observations,
            )?;
            for event in completed {
                self.queue_trigger_event(event.provenance(), event);
            }
            Ok(())
        })();
        if result.is_err() || decision_maker.awaiting_choice() {
            self.restore_execution_checkpoint(
                checkpoint,
                result.is_ok() && decision_maker.awaiting_choice(),
            );
        }
        result
    }

    /// Apply day/night setup rules for a permanent that just entered the battlefield.
    pub fn handle_day_night_object_entered(&mut self, id: ObjectId) {
        // Both keyword reads below calculate the entrant's characteristics,
        // which on a just-changed board recomputes every permanent. Skip them
        // only when the answer is provably "no".
        let may_be_day_night = self.object(id).is_some_and(|object| {
            self.object_may_have_day_night_behavior(object)
        });
        let Some((sets_day_if_unset, daybound, nightbound)) = self.object(id).and_then(|object| {
            (object.zone == Zone::Battlefield).then(|| {
                (
                    Self::object_starts_daytime_if_unset_as_enters(object)
                        && self.current_has_static_ability_id(id, crate::static_abilities::StaticAbilityId::DayNightStartsDayAsEnters),
                    may_be_day_night && self.permanent_has_day_night_keyword_for_designation(
                        id,
                        crate::static_abilities::StaticAbilityId::Daybound,
                    ),
                    may_be_day_night && self.permanent_has_day_night_keyword_for_designation(
                        id,
                        crate::static_abilities::StaticAbilityId::Nightbound,
                    ),
                )
            })
        }) else {
            return;
        };
        let daybound_or_nightbound = !self.is_face_down(id) && (daybound || nightbound);

        if !self.has_day_night() {
            if sets_day_if_unset || daybound {
                // CR 702.145d: a daybound permanent makes it day.
                self.set_daytime(true);
            } else if nightbound {
                // CR 702.145g: a nightbound permanent makes it night, unless
                // a daybound permanent is on the battlefield (702.145d).
                let daybound_on_battlefield = self.battlefield.iter().any(|&other| {
                    self.permanent_has_day_night_keyword_for_designation(
                        other,
                        crate::static_abilities::StaticAbilityId::Daybound,
                    )
                });
                self.set_daytime(daybound_on_battlefield);
            }
        }
        // CR 702.145b / 712.14: if it is night, a daybound double-faced
        // permanent enters transformed. Entering transformed isn't
        // transforming, so no transform event, "As this transforms" program or
        // transform count is produced for it.
        if daybound_or_nightbound && self.has_day_night() && self.is_night() {
            self.enter_daybound_permanent_transformed(id);
        }
        if daybound_or_nightbound {
            self.apply_day_nightbound_transformations();
        }
    }

    /// CR 712.13a/702.145b: a resolving daybound spell would enter
    /// transformed at night; if its back face is an instant or sorcery it
    /// doesn't enter the battlefield and goes to its owner's graveyard.
    pub(crate) fn resolving_daybound_spell_cannot_enter(&self, id: ObjectId) -> bool {
        let Some(spell) = self.object(id) else {
            return false;
        };
        if !(self.has_day_night() && self.is_night())
            || spell.zone != Zone::Stack
            || spell.linked_face_layout != LinkedFaceLayout::TransformLike
            || !self.current_has_static_ability_id(
                id,
                crate::static_abilities::StaticAbilityId::Daybound,
            )
        {
            return false;
        }
        self.linked_face_definition_by_name_or_id(
            spell.other_face_name.as_deref(),
            spell.other_face,
        )
        .is_some_and(|other| {
            other.card.card_types.contains(&CardType::Instant)
                || other.card.card_types.contains(&CardType::Sorcery)
        })
    }

    /// Put a just-entered daybound permanent back face up (CR 702.145b).
    fn enter_daybound_permanent_transformed(&mut self, id: ObjectId) -> bool {
        let Some(target) = self.object(id) else {
            return false;
        };
        if target.zone != Zone::Battlefield
            || target.linked_face_layout != LinkedFaceLayout::TransformLike
            || !self.permanent_has_day_night_keyword(
                id,
                crate::static_abilities::StaticAbilityId::Daybound,
            )
            || self
                .commander_tracking
                .merged_permanents
                .contains_key(&target.stable_id)
        {
            return false;
        }
        let Some(other_def) = self.linked_face_definition_by_name_or_id(
            target.other_face_name.as_deref(),
            target.other_face,
        ) else {
            return false;
        };
        if other_def.card.card_types.contains(&CardType::Instant)
            || other_def.card.card_types.contains(&CardType::Sorcery)
        {
            return false;
        }
        let handles = self.object_store.shared_handles_for_definition(&other_def);
        if let Some(obj) = self.object_mut(id) {
            obj.apply_transforming_face_with_shared(&other_def, &handles);
        }
        self.mark_continuous_state_dirty();
        // It is a transformed permanent (back face up), so the face parity
        // reads odd; no transform happened, so no event or new timestamp.
        self.battlefield_flags_mut().transform_count.insert(id, 1);
        true
    }

    /// Change the designation without recursively refreshing characteristics.
    fn set_day_night_designation(&mut self, daytime: bool) -> bool {
        let night = !daytime;
        let had_day_night = self.has_day_night();
        let changed = self.is_night() != night;
        if had_day_night && !changed {
            return false;
        }
        self.update_designations(|d| d.night = Some(night));
        // CR 731.1a: starting a designation is not "day becomes night" or
        // "night becomes day", the transition represented by this event.
        if had_day_night {
            self.record_ui_effect_event(
                "day_night",
                None,
                None,
                Vec::new(),
                None,
                Some(if daytime { "day" } else { "night" }.to_string()),
            );
            let provenance = self
                .provenance_graph_mut()
                .alloc_root_event(crate::events::EventKind::DayNightChanged);
            let event = crate::triggers::TriggerEvent::new_with_provenance(
                crate::events::DayNightChangedEvent::new(daytime),
                provenance,
            );
            self.queue_trigger_event(provenance, event);
        }
        true
    }

    /// Set the global day/night designation and transform daybound/nightbound permanents.
    pub fn set_daytime(&mut self, daytime: bool) {
        if self.set_day_night_designation(daytime) {
            self.apply_day_nightbound_transformations();
        }
    }

    pub fn has_day_night(&self) -> bool {
        self.designations.night.is_some()
    }

    pub fn is_daytime(&self) -> bool {
        self.has_day_night() && !self.is_night()
    }

    /// Check if a permanent is phased out.
    pub fn is_phased_out(&self, id: ObjectId) -> bool {
        self.battlefield_flags.phased_out.contains(&id)
    }

    #[cfg(test)]
    pub(crate) fn phased_out_ids(&self) -> impl Iterator<Item = ObjectId> + '_ {
        self.battlefield_flags.phased_out.iter().copied()
    }

    /// CR 702.26n: directly phased-out permanents whose departed controller's
    /// next turn would have begun by `turn_number`. A departed seat is
    /// skipped without incrementing the turn number, so the next real
    /// untap can share that hypothetical turn number.
    pub(crate) fn phased_out_under_departed_due(&self, turn_number: u32) -> Vec<ObjectId> {
        let mut due: Vec<ObjectId> = self
            .battlefield_flags
            .phased_out_under_departed_until_turn
            .iter()
            .filter(|(id, boundary)| {
                turn_number >= **boundary
                    && self.is_phased_out(**id)
                    && !self.battlefield_flags.indirectly_phased_out.contains(id)
                    && !self.is_phase_out_held(**id)
            })
            .map(|(id, _)| *id)
            .collect();
        due.sort();
        due
    }

    pub(crate) fn record_phased_out_under_departed(&mut self, player: PlayerId, boundary: u32) {
        let ids: Vec<ObjectId> = self
            .battlefield_flags
            .phased_out_under_controller
            .iter()
            .filter(|(_, controller)| **controller == player)
            .map(|(id, _)| *id)
            .collect();
        if ids.is_empty() {
            return;
        }
        let flags = self.battlefield_flags_mut();
        for id in ids {
            flags.phased_out_under_departed_until_turn.insert(id, boundary);
        }
    }

    pub(crate) fn directly_phased_out_under(
        &self,
        controller: PlayerId,
    ) -> impl Iterator<Item = ObjectId> + '_ {
        self.battlefield_flags
            .phased_out_under_controller
            .iter()
            .filter(move |(id, phased_controller)| {
                **phased_controller == controller
                    && !self.battlefield_flags.indirectly_phased_out.contains(id)
                    && !self.is_phase_out_held(**id)
            })
            .map(|(id, _)| *id)
    }

    /// Prevent a directly phased-out permanent from phasing in during untap
    /// until the specified source leaves the battlefield.
    pub fn hold_phased_out_until_source_leaves(&mut self, permanent: ObjectId, source: ObjectId) {
        if !self.is_phased_out(permanent) {
            return;
        }
        self.battlefield_flags_mut()
            .phase_out_holds_by_source
            .entry(source)
            .or_default()
            .insert(permanent);
    }

    /// The Pandorica: this source's holds end when it becomes untapped.
    pub fn release_phase_out_holds_when_source_untaps(&mut self, source: ObjectId) {
        self.battlefield_flags_mut()
            .phase_out_holds_release_on_untap
            .insert(source);
    }

    /// Tap `permanent` as its source-linked hold phases it in.
    pub fn tap_as_held_phase_in(&mut self, permanent: ObjectId) {
        if self.is_phased_out(permanent) {
            self.battlefield_flags_mut().tap_on_held_phase_in.insert(permanent);
        }
    }

    pub(super) fn is_phase_out_held(&self, permanent: ObjectId) -> bool {
        self.battlefield_flags
            .phase_out_holds_by_source
            .values()
            .any(|held| held.contains(&permanent))
            || self
                .battlefield_flags
                .phase_out_holds_until_visit_roll
                .contains_key(&permanent)
            || self.battlefield_flags.phase_out_holds_until_nth_spell.contains_key(&permanent)
            || self.battlefield_flags.phase_out_holds_until_end_of_turn.contains_key(&permanent)
            || self.battlefield_flags.missed_phase_duration_returns.contains(&permanent)
    }

    /// Keep a directly phased-out permanent phased out until `player` rolls
    /// `max_result` or less while rolling to visit their Attractions
    /// (Ferris Wheel). It doesn't phase in during untap steps meanwhile.
    pub fn hold_phased_out_until_visit_roll(
        &mut self,
        permanent: ObjectId,
        player: PlayerId,
        max_result: u32,
    ) {
        if !self.is_phased_out(permanent) {
            return;
        }
        self.battlefield_flags_mut()
            .phase_out_holds_until_visit_roll
            .insert(permanent, (player, max_result));
    }

    /// CR 701.52a with Ferris Wheel: `player`'s completed visit roll of
    /// `result` phases in every permanent held until they roll that low.
    pub fn release_visit_roll_phase_out_holds(&mut self, player: PlayerId, result: u32) {
        if self.battlefield_flags.phase_out_holds_until_visit_roll.is_empty() {
            return;
        }
        let mut released = self
            .battlefield_flags
            .phase_out_holds_until_visit_roll
            .iter()
            .filter(|(_, (holder, max_result))| *holder == player && result <= *max_result)
            .map(|(permanent, _)| *permanent)
            .collect::<Vec<_>>();
        if released.is_empty() {
            return;
        }
        released.sort();
        for permanent in &released {
            self.battlefield_flags_mut()
                .phase_out_holds_until_visit_roll
                .remove(permanent);
        }
        let still_held = released
            .iter()
            .copied()
            .filter(|permanent| self.is_phase_out_held(*permanent))
            .collect::<Vec<_>>();
        released.retain(|permanent| !still_held.contains(permanent));
        self.commit_phase_duration_returns(released.into_iter().map(|id| (id, false)).collect());
    }

    /// The held incarnation skips ordinary untap phasing until a future matching cast.
    pub fn hold_phased_out_until_nth_spell(&mut self, permanent: ObjectId, player: PlayerId, nth: u32) {
        if nth == 0 || !self.is_phased_out(permanent) { return; }
        self.battlefield_flags_mut().phase_out_holds_until_nth_spell.insert(permanent, (player, nth));
    }

    /// Called after this cast's trigger observers have been captured. Phasing in
    /// cannot make the returning permanent observe the cast that released it.
    pub(crate) fn release_nth_spell_phase_out_holds(&mut self, player: PlayerId, nth: u32) {
        let mut released = self.battlefield_flags.phase_out_holds_until_nth_spell.iter()
            .filter(|(_, (holder, ordinal))| *holder == player && *ordinal == nth)
            .map(|(id, _)| *id).collect::<Vec<_>>();
        released.sort();
        for id in &released { self.battlefield_flags_mut().phase_out_holds_until_nth_spell.remove(id); }
        released.retain(|id| !self.is_phase_out_held(*id));
        self.commit_phase_duration_returns(released.into_iter().map(|id| (id, false)).collect());
    }

    /// Keep this exact incarnation out through any extra untap occurrences.
    /// Independent phasing in or departure cancels its former deadline.
    pub fn hold_phased_out_until_end_of_turn(&mut self, permanent: ObjectId) {
        if !self.is_phased_out(permanent) {return;}
        let turn=self.turn.turn_number;
        self.battlefield_flags_mut().phase_out_holds_until_end_of_turn.insert(permanent,turn);
    }

    /// CR514.2 duration expiration is a turn-based transition, not a delayed
    /// trigger with a stack/priority window. Phase all eligible roots together.
    pub(crate) fn release_end_of_turn_phase_out_holds(&mut self)->bool {
        let turn=self.turn.turn_number;
        let mut released=self.battlefield_flags.phase_out_holds_until_end_of_turn.iter()
            .filter(|(_,deadline)|**deadline<=turn).map(|(id,_)|*id).collect::<Vec<_>>();
        released.sort();
        for id in &released {self.battlefield_flags_mut().phase_out_holds_until_end_of_turn.remove(id);}
        released.retain(|id| !self.is_phase_out_held(*id) && self.is_phased_out(*id));
        self.commit_phase_duration_returns(released.iter().map(|&id| (id, false)).collect());
        released.iter().any(|&id| !self.is_phased_out(id))
    }

    /// Record that `source` phased `permanent` out.
    pub fn record_phased_out_with_source(&mut self, source: ObjectId, permanent: ObjectId) {
        self.battlefield_flags_mut()
            .phased_out_with_source
            .entry(source)
            .or_default()
            .insert(permanent);
    }

    /// Whether `source` (this incarnation) has phased `permanent` out.
    pub fn was_phased_out_with_source(&self, source: ObjectId, permanent: ObjectId) -> bool {
        self.battlefield_flags
            .phased_out_with_source
            .get(&source)
            .is_some_and(|phased| phased.contains(&permanent))
    }

    /// Release every permanent held phased out by a source that is leaving.
    pub(crate) fn release_phase_out_holds_for_source(&mut self, source: ObjectId) {
        let returns = self.take_phase_out_holds_for_source(source);
        self.complete_source_phase_duration_returns(returns);
    }

    pub(super) fn take_phase_out_holds_for_source(&mut self, source: ObjectId) -> std::collections::BTreeMap<ObjectId, bool> {
        let held = self.battlefield_flags_mut().phase_out_holds_by_source.remove(&source).unwrap_or_default();
        self.battlefield_flags_mut().phase_out_holds_release_on_untap.remove(&source);
        held.into_iter().map(|object| {
            let tapped = self.battlefield_flags_mut().tap_on_held_phase_in.remove(&object);
            (object, tapped)
        }).collect()
    }

    pub(super) fn complete_source_phase_duration_returns(&mut self, returns: std::collections::BTreeMap<ObjectId, bool>) {
        if returns.is_empty() { return; }
        if let Some(batch) = self.simultaneous_action_batch() {
            let pending = self.auxiliary_tracking_mut().pending_phase_duration_returns.entry(batch).or_default();
            for (object, tapped) in returns { *pending.entry(object).or_default() |= tapped; }
        } else {
            self.commit_phase_duration_returns(returns);
        }
    }

    pub(super) fn finish_phase_duration_returns(&mut self, batch: crate::provenance::ProvNodeId) {
        let returns = self.auxiliary_tracking_mut().pending_phase_duration_returns.remove(&batch).unwrap_or_default();
        self.commit_phase_duration_returns(returns);
    }

    fn commit_phase_duration_returns(&mut self, returns: std::collections::BTreeMap<ObjectId, bool>) {
        if returns.is_empty() { return; }
        // Evaluate prohibitions after all simultaneous source departures.
        self.update_cant_effects();
        let mut incoming = Vec::new();
        for (object, tapped) in returns {
            if !self.can_phase_in_directly(object) {
                if self.is_phased_out(object) && !self.can_phase_in(object) {
                    self.battlefield_flags_mut().missed_phase_duration_returns.insert(object);
                }
                continue;
            }
            if tapped { self.tap(object); }
            incoming.push(object);
        }
        // Every duration ended by one simultaneous event returns its objects
        // in one independent phasing instruction (CR 610.4d).
        self.phase_in_simultaneously(&incoming);
    }

    /// Commit an already-chosen "enters attacking" role. The caller owns
    /// eligibility and any pending choice; this does not declare an attacker
    /// or publish declaration triggers.
    pub(crate) fn add_entering_attacker(
        &mut self,
        creature: ObjectId,
        target: crate::combat_state::AttackTarget,
    ) {
        // A creature is attacking at most once (CR 506.4): an entry already
        // made attacking by one instruction isn't added again by another.
        if self.current_attack_target_across_lanes(creature).is_some() {
            return;
        }
        if self.control_transition_boundary_is_held()
            && let Some(player) = self.controller_of_id(creature)
            && self.battlefield_flags.controller_at_last_refresh.get(&creature)
                .is_some_and(|old| *old != player)
        {
            self.combat_transients_mut().pending_attacker_controllers.insert(creature, player);
        }
        let turn = self
            .controller_of_id(creature)
            .and_then(|player| self.combat_turn_for_attacking_player(player))
            .unwrap_or(&self.turn);
        let active = turn.active_player;
        let after_blockers = turn.phase == super::Phase::Combat
            && matches!(
                turn.step,
                Some(
                    super::Step::DeclareBlockers
                        | super::Step::CombatDamage
                        | super::Step::EndCombat
                )
            );
        let attacked_permanent = target.attacked_permanent();
        let combat = self
            .combat_slot_for_turn_mut(active)
            .get_or_insert_with(Default::default);
        combat.attackers.push(crate::combat_state::AttackerInfo {
            creature,
            target: target.clone(),
        });
        if after_blockers {
            combat.block_declaration_complete = true;
        }
        self.retain_attacking_role(creature, &target);
        // Combat roles can change characteristics and replacement eligibility.
        self.mark_continuous_state_dirty();
        // Capture history at the role commit. Waiting until a later refresh
        // can record the next instruction's changed types as the original
        // attacked types (CR 506.4e).
        if let Some(permanent) = attacked_permanent {
            let original_types = target.permanent_types(self, permanent);
            self.combat_slot_for_turn_mut(active)
                .as_mut()
                .expect("role committed")
                .attacked_permanent_types
                .entry(permanent)
                .or_insert(original_types);
        }
    }

    /// Remove an attacking or blocking permanent from combat (CR 506.4).
    /// Creatures it blocked stay blocked (CR 509.1h).
    pub(crate) fn remove_object_from_combat(&mut self, id: ObjectId) {
        self.remove_object_from_combat_with(id, false);
    }

    /// CR 506.4 / 509.1g: remove a combatant that left the battlefield; its
    /// blockers stay blocking creatures.
    pub(crate) fn remove_departed_object_from_combat(&mut self, id: ObjectId) {
        self.remove_object_from_combat_with(id, true);
    }

    pub(crate) fn blocked_at_departure(&self, attacker: ObjectId, blocker: ObjectId) -> bool {
        self.combat_transients
            .departed_block_relations
            .contains(&(attacker, blocker))
    }

    fn remove_object_from_combat_with(&mut self, id: ObjectId, departed: bool) {
        self.retire_attacking_role(id);
        let mut departure_relations = Vec::new();
        let was_participating = self.mutate_combat_lanes(|combat| {
            if departed {
                for (&attacker, blockers) in &combat.blockers {
                    if attacker == id {
                        departure_relations
                            .extend(blockers.iter().map(|&blocker| (attacker, blocker)));
                    } else if blockers.contains(&id) {
                        departure_relations.push((attacker, id));
                    }
                }
            }
            combat.remove_combatant(id)
        });
        if !departure_relations.is_empty() {
            self.combat_transients_mut()
                .departed_block_relations
                .extend(departure_relations);
        }
        self.clear_ninjutsu_attack_targets_for(id);
        if was_participating {
            // Combat roles can condition abilities and replacement matchers.
            // Publish their removal to every calculated-characteristic cache.
            self.mark_continuous_state_dirty();
        }
    }

    /// CR 506.4 / 506.4c: stop a planeswalker or battle from being attacked.
    /// Creatures attacking it remain attacking creatures but attack nothing;
    /// they keep the defending player they had at declaration (CR 508.5),
    /// which is `defending_player` when given, else the permanent's current
    /// controller (planeswalker) or protector (battle).
    pub(crate) fn remove_attacked_permanent_from_combat(
        &mut self,
        permanent: ObjectId,
        defending_player: Option<PlayerId>,
    ) {
        let planeswalker_defender = defending_player.or_else(|| self.controller_of_id(permanent));
        let battle_defender = defending_player.or_else(|| self.battle_protector(permanent));
        if self.mutate_combat_lanes(|combat| {
            combat.remove_attacked_permanent(permanent, planeswalker_defender, battle_defender)
        }) {
            self.mark_continuous_state_dirty();
        }
    }

    /// Check if a card is exiled via madness.
    pub fn is_madness_exiled(&self, id: ObjectId) -> bool {
        self.cast_permission_flags.madness_exiled.contains(&id)
    }

    /// Mark a card as exiled via madness.
    pub fn set_madness_exiled(&mut self, id: ObjectId) {
        self.cast_permission_flags_mut().madness_exiled.insert(id);
    }

    /// CR 400.7k: the object a madness-exiled card became when its resolved
    /// madness trigger moved it, uncast, to a public zone.
    pub fn madness_public_arrival(&self, exiled: ObjectId) -> Option<ObjectId> {
        self.cast_permission_flags
            .madness_public_arrivals
            .get(&exiled)
            .copied()
    }

    pub(crate) fn record_madness_public_arrival(&mut self, exiled: ObjectId, arrival: ObjectId) {
        self.cast_permission_flags_mut()
            .madness_public_arrivals
            .insert(exiled, arrival);
    }

    /// Clear madness exiled status.
    pub fn clear_madness_exiled(&mut self, id: ObjectId) {
        self.cast_permission_flags_mut().madness_exiled.remove(&id);
    }

    /// Open the madness cast window while the card's madness trigger casts it.
    pub(crate) fn authorize_madness_cast(&mut self, id: ObjectId) {
        self.cast_permission_flags_mut()
            .madness_cast_authorized
            .insert(id);
    }

    /// Close the madness cast window.
    pub(crate) fn revoke_madness_cast(&mut self, id: ObjectId) {
        self.cast_permission_flags_mut()
            .madness_cast_authorized
            .remove(&id);
    }

    /// Open the miracle cast window while the card's miracle trigger casts it.
    pub(crate) fn authorize_miracle_cast(&mut self, id: ObjectId) {
        self.cast_permission_flags_mut()
            .miracle_cast_authorized
            .insert(id);
    }

    /// Close the miracle cast window.
    pub(crate) fn revoke_miracle_cast(&mut self, id: ObjectId) {
        self.cast_permission_flags_mut()
            .miracle_cast_authorized
            .remove(&id);
    }

    /// Whether this card may be cast for its miracle cost now: only while its
    /// miracle trigger resolves (CR 702.94a).
    pub fn miracle_cast_is_authorized(&self, id: ObjectId) -> bool {
        self.cast_permission_flags
            .miracle_cast_authorized
            .contains(&id)
    }

    /// Whether `player` may cast this exiled card for its madness cost now:
    /// only its owner, only while its madness trigger resolves (CR 702.35a).
    pub fn madness_cast_is_authorized(&self, id: ObjectId, player: PlayerId) -> bool {
        self.cast_permission_flags.madness_exiled.contains(&id)
            && self
                .cast_permission_flags
                .madness_cast_authorized
                .contains(&id)
            && self.object(id).is_some_and(|object| object.owner == player)
    }

    /// Check if a card is exiled via foretell.
    pub fn is_foretold(&self, id: ObjectId) -> bool {
        self.is_prepared_face_down(id) && !self.cast_permission_flags.descriptive_exile_preparations.contains(&id)
    }

    pub fn is_prepared_face_down(&self, id: ObjectId) -> bool {
        self.cast_permission_flags.foretold_cards.contains_key(&id)
    }

    pub(crate) fn mark_selected_exile_preparation(&mut self, id: ObjectId, method_index: usize, face_up: bool, player: PlayerId) {
        let turn=self.turn.turn_number;
        let flags=self.cast_permission_flags_mut();
        flags.descriptive_exile_preparations.insert(id);
        flags.selected_exile_preparations.insert(id,method_index);
        if !face_up { flags.foretold_cards.insert(id,turn); }
        if face_up { self.exile_tracking_mut().plotted_cards.insert(id,(player,turn)); }
        self.mark_continuous_state_dirty();
    }
    pub fn exile_preparation_grant(&self,id:ObjectId)->Option<&crate::alternative_cast::GrantSelection> {self.cast_permission_flags.exile_preparation_grants.get(&id)}
    pub(crate) fn retain_exile_preparation_grant(&mut self,id:ObjectId,grant:crate::alternative_cast::GrantSelection) {self.cast_permission_flags_mut().exile_preparation_grants.insert(id,grant);}
    pub(crate) fn record_next_resolution_preparation_name(&mut self,id:ObjectId,name:String) {self.cast_permission_flags_mut().next_resolution_preparation_names.insert(id,name);}
    pub(crate) fn next_resolution_preparation_name(&self,id:ObjectId)->Option<&str> {self.cast_permission_flags.next_resolution_preparation_names.get(&id).map(String::as_str)}
    pub(crate) fn selected_exile_preparation_index(&self,id:ObjectId)->Option<usize> { self.cast_permission_flags.selected_exile_preparations.get(&id).copied() }
    pub(crate) fn selected_exile_preparation_allows(&self,id:ObjectId,method:&crate::alternative_cast::AlternativeCastingMethod)->bool {
        match self.cast_permission_flags.selected_exile_preparations.get(&id) {
            Some(index)=>self.object(id).and_then(|object|object.alternative_casts.get(*index))==Some(method),
            None=>method.exile_preparation().is_none(),
        }
    }

    /// The turn on which a card became foretold.
    pub fn foretold_turn(&self, id: ObjectId) -> Option<u32> {
        self.cast_permission_flags.foretold_cards.get(&id).copied()
    }

    /// Whether a foretold card may be cast for a foretell cost now: only after
    /// the turn it became foretold has ended (CR 702.143a, 702.143d).
    pub fn foretold_card_is_castable(&self, id: ObjectId) -> bool {
        self.foretold_turn(id)
            .is_some_and(|turn| turn < self.turn.turn_number)
    }

    /// Mark a card as exiled via foretell on the current turn.
    pub fn set_foretold(&mut self, id: ObjectId) {
        self.set_foretold_on_turn(id, self.turn.turn_number);
    }

    /// Mark a card as foretold on a specific turn.
    pub fn set_foretold_on_turn(&mut self, id: ObjectId, turn: u32) {
        // Record the public claim alongside the foretell permission.
        self.record_hidden_foretell_obligation(id);
        if self
            .cast_permission_flags_mut()
            .foretold_cards
            .insert(id, turn)
            .is_none()
        {
            self.mark_continuous_state_dirty();
        }
    }

    /// Record that a foretold card's foretell cost is its mana cost reduced by
    /// `reduction` generic mana, for each of its spell faces.
    pub(crate) fn set_foretold_face_cost_reduction(&mut self, id: ObjectId, reduction: u32) {
        self.cast_permission_flags_mut()
            .foretold_face_cost_reductions
            .insert(id, reduction);
        self.mark_continuous_state_dirty();
    }

    /// CR 702.143a with Dream Devourer / Ethereal Valkyrie rulings: a foretold
    /// split, Adventure, or modal double-faced card may be cast as its other
    /// face for that face's mana cost reduced by the same amount. `card` is
    /// the proposed face; the physical front keeps its stamped foretell cost,
    /// so this applies only to a face without its own foretell method.
    pub(crate) fn foretold_face_cast_permission(
        &self,
        card: &crate::object::Object,
        zone: Zone,
        player: PlayerId,
    ) -> Option<crate::grant_registry::GrantedAlternativeCast> {
        use crate::alternative_cast::AlternativeCastingMethod;
        let reduction = *self
            .cast_permission_flags
            .foretold_face_cost_reductions
            .get(&card.id)?;
        if zone != Zone::Exile
            || card.zone != Zone::Exile
            || card.owner != player
            || !self.is_foretold(card.id)
            || card
                .alternative_casts
                .iter()
                .any(|method| matches!(method, AlternativeCastingMethod::Foretell { .. }))
        {
            return None;
        }
        let cost = card.mana_cost_owned()?.reduce_generic(reduction);
        Some(crate::grant_registry::GrantedAlternativeCast {
            constraints: Default::default(),
            permission_identity: None,
            method: AlternativeCastingMethod::Foretell { cost },
            source_id: card.id,
            zone,
            usage_limit: None,
            shared_usage_id: None,
            cast_this_way_grants: Vec::new(),
            permanent_this_way_grants: Vec::new(),
            on_use_effects: Vec::new(),
            cast_this_way_filter: None,
        })
    }

    /// Clear foretell exiled status.
    pub fn clear_foretold(&mut self, id: ObjectId) {
        if self
            .cast_permission_flags_mut()
            .foretold_cards
            .remove(&id)
            .is_some()
        {
            self.mark_continuous_state_dirty();
        }
    }

    /// Check if a card is exiled because its Adventure spell resolved.
    pub fn is_adventure_exiled(&self, id: ObjectId) -> bool {
        self.cast_permission_flags
            .adventure_exiled
            .contains_key(&id)
    }

    /// The player who may play a card exiled by its resolving Adventure
    /// spell: the controller of that spell, not necessarily the card's owner
    /// (CR 715.3d).
    pub fn adventure_exiled_player(&self, id: ObjectId) -> Option<PlayerId> {
        self.cast_permission_flags
            .adventure_exiled
            .get(&id)
            .copied()
    }

    /// Mark a card as exiled because its Adventure spell resolved, playable
    /// by its owner.
    pub fn set_adventure_exiled(&mut self, id: ObjectId) {
        let Some(owner) = self.object(id).map(|object| object.owner) else {
            return;
        };
        self.set_adventure_exiled_for(id, owner);
    }

    /// Mark a card as exiled because an Adventure spell controlled by
    /// `player` resolved (CR 715.3d).
    pub fn set_adventure_exiled_for(&mut self, id: ObjectId, player: PlayerId) {
        self.cast_permission_flags_mut()
            .adventure_exiled
            .insert(id, player);
    }

    /// Clear adventure exiled status.
    pub fn clear_adventure_exiled(&mut self, id: ObjectId) {
        self.cast_permission_flags_mut()
            .adventure_exiled
            .remove(&id);
    }

    /// Check if a card is exiled via plot by the given player.
    pub fn is_plotted_by(&self, id: ObjectId, player: PlayerId) -> bool {
        !self.cast_permission_flags.descriptive_exile_preparations.contains(&id) && self.is_prepared_face_up_by(id, player)
    }

    pub(crate) fn is_prepared_face_up_by(&self, id: ObjectId, player: PlayerId) -> bool {
        self.exile_tracking
            .plotted_cards
            .get(&id)
            .is_some_and(|(plotter, _)| *plotter == player)
    }

    pub fn plotted_by(&self, id: ObjectId) -> Option<PlayerId> {
        if self.cast_permission_flags.descriptive_exile_preparations.contains(&id) { return None; }
        self.exile_tracking
            .plotted_cards
            .get(&id)
            .map(|(player, _)| *player)
    }

    /// Return the turn number on which a card was plotted.
    pub fn plotted_turn(&self, id: ObjectId) -> Option<u32> {
        self.exile_tracking
            .plotted_cards
            .get(&id)
            .map(|(_, turn)| *turn)
    }

    /// Mark a card as plotted by a player on the current turn.
    pub fn set_plotted(&mut self, id: ObjectId, player: PlayerId) {
        self.set_plotted_on_turn(id, player, self.turn.turn_number);
    }

    pub fn set_plotted_on_turn(&mut self, id: ObjectId, player: PlayerId, turn: u32) {
        self.exile_tracking_mut()
            .plotted_cards
            .insert(id, (player, turn));
    }

    /// The plotted designation itself grants casting permission, even when the
    /// card has no printed plot ability. Keep this tied to the exile object.
    pub(crate) fn plotted_cast_permission(
        &self,
        id: ObjectId,
        zone: Zone,
        player: PlayerId,
    ) -> Option<crate::grant_registry::GrantedAlternativeCast> {
        use crate::alternative_cast::AlternativeCastingMethod;
        let card = self.object(id)?;
        if zone != Zone::Exile
            || card.zone != Zone::Exile
            || card.owner != player
            || !self.is_plotted_by(id, player)
            || card
                .alternative_casts
                .iter()
                .any(|method| method.prepares_face_up_sorcery())
        {
            return None;
        }
        Some(crate::grant_registry::GrantedAlternativeCast {
            constraints: Default::default(),
            permission_identity: None,
            method: AlternativeCastingMethod::Plot {
                cost: crate::mana::ManaCost::new(),
            },
            source_id: id,
            zone,
            usage_limit: None,
            shared_usage_id: None,
            cast_this_way_grants: Vec::new(),
            permanent_this_way_grants: Vec::new(),
            on_use_effects: Vec::new(),
            cast_this_way_filter: None,
        })
    }

    /// Whether this exact exiled card was exiled by warp's delayed trigger.
    pub fn is_warped(&self, id: ObjectId) -> bool {
        self.exile_tracking.warped_cards.contains(&id)
    }

    /// Mark an exact exiled card as warped.
    pub fn set_warped(&mut self, id: ObjectId) {
        self.exile_tracking_mut().warped_cards.insert(id);
    }

    /// Clear plot state for a card.
    pub fn clear_plotted(&mut self, id: ObjectId) {
        self.exile_tracking_mut().plotted_cards.remove(&id);
    }

    /// Track that a player has taken the foretell special action this turn.
    pub fn record_foretell_action(&mut self, player: PlayerId) {
        self.turn_store
            .turn_history
            .foretell_actions_this_turn
            .insert(player);
    }

    /// Check whether the player has already taken the foretell special action this turn.
    pub fn has_foretold_this_turn(&self, player: PlayerId) -> bool {
        self.turn_store
            .turn_history
            .foretell_actions_this_turn
            .contains(&player)
    }

    /// Check if an object is designated as a commander.
    pub fn is_commander_object(&self, id: ObjectId) -> bool {
        self.is_commander(id)
    }

    /// Designate an object as a commander.
    pub fn set_commander(&mut self, id: ObjectId) {
        self.mark_continuous_state_dirty();
        self.commander_tracking_mut().commanders.insert(id);
    }

    /// Clear battlefield state for an object (when leaving battlefield).
    pub fn clear_battlefield_state(&mut self, id: ObjectId) {
        self.clear_soulbond_pair(id);
        self.clear_directed_permanent_links_involving(id);
        self.clear_prepared(id);
        let departed_protector = self.battle_protector(id);
        let retain_action_relations=self.battlefield_flags.named_action_counts.get(&id).is_some_and(|labels|
            labels.values().any(|entry|entry.turn==self.turn.turn_number&&!entry.recipients_this_turn.is_empty()));
        {
            let flags = self.battlefield_flags_mut();
            flags.tapped_permanents.remove(&id);
            flags.summoning_sick.remove(&id);
            flags.controller_at_last_refresh.remove(&id);
            flags.control_baseline_departed.insert(id);
            flags.damage_marked.remove(&id);
            flags.damage_marked_by_source.remove(&id);
            flags.tap_on_held_phase_in.remove(&id);
            flags.battle_protectors.remove(&id);
            flags.monstrous.remove(&id);
            flags.dealt_damage_since_entered.remove(&id);
            flags.dealt_combat_damage_since_entered.remove(&id);
            flags.suspected.remove(&id);
            flags.dealt_deathtouch_damage_since_sba.remove(&id);
            flags.regeneration_shields.remove(&id);
            flags.devoured_counts.remove(&id);
            flags.devoured_objects.remove(&id);
            flags.solved_cases.remove(&id);
            flags.class_levels.remove(&id);
            flags.harnessed.remove(&id);
            flags.custom_statuses.remove(&id);
            if !retain_action_relations{flags.named_action_counts.remove(&id);}
            flags.custom_status_event_expiry.remove(&id);
            flags.renowned.remove(&id);
            flags.saga_entry_lore_processed.remove(&id);
            flags.flipped.remove(&id);
            flags.face_down.remove(&id);
            flags.manifested.remove(&id);
            flags.cloaked.remove(&id);
            flags.described_face_down.remove(&id);
            flags.fully_unlocked_rooms.remove(&id);
            flags.rooms_with_no_unlocked_door.remove(&id);
            flags.copied_room_unlocked_halves.remove(&id);
            flags.transform_count.remove(&id);
            flags.mutation_count.remove(&id);
            flags.phased_out.remove(&id);
            flags.phased_out_under_controller.remove(&id);
            flags.phased_out_under_departed_until_turn.remove(&id);
            flags.indirectly_phased_out.remove(&id);
            flags.phase_out_holds_by_source.remove(&id);
            for held in flags.phase_out_holds_by_source.values_mut() {
                held.remove(&id);
            }
            flags
                .phase_out_holds_by_source
                .retain(|_, held| !held.is_empty());
            flags.phase_out_holds_until_visit_roll.remove(&id);
            flags.phase_out_holds_until_nth_spell.remove(&id);
            flags.phase_out_holds_until_end_of_turn.remove(&id);
            flags.missed_phase_duration_returns.remove(&id);
            flags.phased_out_with_source.remove(&id);
            for phased in flags.phased_out_with_source.values_mut() {
                phased.remove(&id);
            }
            flags
                .phased_out_with_source
                .retain(|_, phased| !phased.is_empty());
        }
        if let Some(protector) = departed_protector {
            self.auxiliary_tracking_mut().departed_battle_protectors.insert(id, protector);
        }
        self.exile_tracking_mut().imprinted_cards.remove(&id);
        self.object_annotations_mut().noted_life_totals.remove(&id);
        self.object_annotations_mut().noted_creature_types.remove(&id);
        self.object_annotations_mut().stored_die_results.remove(&id);
        self.object_annotations_mut().turn_face_up_before_action.remove(&id);
        {
            let choices = self.choice_store_mut();
            choices.chosen_colors.remove(&id);
            choices.chosen_color_sets.remove(&id);
            choices.chosen_basic_land_types.remove(&id);
            choices.chosen_land_types.remove(&id);
            choices.chosen_basic_land_type_sequences.remove(&id);
            choices.creature_type_choice_origin.remove(&id);
            choices.chosen_creature_types.remove(&id);
            choices.chosen_types_by_player.remove(&id);
            choices.secret_chosen_subtypes.remove(&id);
            choices.secret_chosen_players.remove(&id);
            choices.chosen_creature_type_sets.remove(&id);
            choices.chosen_card_types.remove(&id);
            choices.chosen_players.remove(&id);
            choices.copied_player_choices.remove(&id);
            choices.chosen_player_sets.remove(&id);
            choices.chosen_objects.remove(&id);
            choices.chosen_named_options.remove(&id);
            choices.chosen_player_named_options.remove(&id);
            choices.numbers_chosen_by_source.remove(&id);
            choices
                .numeric_acquisitions
                .retain(|owner, _| owner.host != id);
            choices
                .chosen_modes_by_ability
                .retain(|(source, _), _| *source != id);
        }
        self.turn_store
            .turn_history
            .chosen_modes_by_ability_this_turn
            .retain(|(source, _), _| *source != id);
        // Note: commanders persist across zone changes
    }

    /// Return the player currently designated to protect a battle.
    pub fn battle_protector(&self, battle: ObjectId) -> Option<PlayerId> {
        self.battlefield_flags
            .battle_protectors
            .get(&battle)
            .copied()
    }

    /// Players its controller can currently choose as a new protector.
    pub fn legal_battle_protectors(&self, battle: ObjectId) -> Vec<PlayerId> {
        let Some(object) = self.object(battle) else {
            return Vec::new();
        };
        if object.zone != Zone::Battlefield
            || !self
                .current_card_types(battle)
                .is_some_and(|types| types.contains(&crate::types::CardType::Battle))
        {
            return Vec::new();
        }
        let controller = self.current_controller(battle).unwrap_or(object.owner);
        let is_siege = self
            .current_subtypes(battle)
            .is_some_and(|subtypes| subtypes.contains(&crate::types::Subtype::Siege));
        self.legal_battle_protectors_for(controller, is_siege)
    }

    /// Return the players who may protect a battle with the prospective
    /// controller and battle type. Entry processing uses this before the zone
    /// change is committed so an asynchronous protector choice cannot leave a
    /// half-entered permanent behind.
    pub(crate) fn legal_battle_protectors_for(
        &self,
        controller: PlayerId,
        is_siege: bool,
    ) -> Vec<PlayerId> {
        self.players
            .iter()
            .filter(|player| {
                player.is_in_game()
                    && self.battle_type_allows_protector(controller, is_siege, player.id)
                    && self.player_is_within_range(controller, player.id)
            })
            .map(|player| player.id)
            .collect()
    }

    /// CR 310.9a, 310.12a: battle type determines who can be its protector.
    /// CR 801.5a adds a range requirement when making a new choice.
    pub(crate) fn battle_type_allows_protector(
        &self,
        controller: PlayerId,
        is_siege: bool,
        protector: PlayerId,
    ) -> bool {
        if is_siege {
            self.are_opponents(controller, protector)
        } else {
            controller == protector
        }
    }

    /// Designate a legal protector for a battle.
    pub fn set_battle_protector(&mut self, battle: ObjectId, protector: PlayerId) -> bool {
        if !self.legal_battle_protectors(battle).contains(&protector) {
            return false;
        }
        self.object_store.changes.record(battle);
        let previous = self
            .battlefield_flags_mut()
            .battle_protectors
            .insert(battle, protector);
        // CR 506.4c: a battle being attacked whose protector changes is
        // removed from combat. Its attackers keep attacking, now attacking
        // nothing, and the previous protector stays their defending player.
        if let Some(previous) = previous
            && previous != protector
            && let Some(combat) = self.combat.as_mut()
        {
            combat.remove_attacked_permanent(battle, None, Some(previous));
        }
        if previous != Some(protector) {
            self.mark_continuous_state_dirty();
        }
        true
    }

    /// Ask the battle's controller to choose its protector from the legal set.
    pub fn choose_battle_protector(
        &mut self,
        battle: ObjectId,
        decision_maker: &mut dyn crate::decision::DecisionMaker,
    ) -> bool {
        let legal = self.legal_battle_protectors(battle);
        let Some(object) = self.object(battle) else {
            return false;
        };
        let controller = self.current_controller(battle).unwrap_or(object.owner);
        let options = legal
            .iter()
            .enumerate()
            .map(|(index, player)| {
                crate::decisions::context::SelectableOption::new(
                    index,
                    self.player(*player)
                        .map(|player| player.name.clone())
                        .unwrap_or_else(|| format!("Player {}", player.0)),
                )
            })
            .collect();
        let mut context = crate::decisions::context::SelectOptionsContext::new(
            controller,
            Some(battle),
            "Choose a player to protect this battle",
            options,
            1,
            1,
        );
        context.player_choices.clone_from(&legal);
        let selected = decision_maker
            .decide_options(self, &context)
            .into_iter()
            .find_map(|index| legal.get(index).copied())
            .or_else(|| {
                (!decision_maker.awaiting_choice())
                    .then(|| legal.first().copied())
                    .flatten()
            });
        selected.is_some_and(|protector| self.set_battle_protector(battle, protector))
    }

    /// Seed intrinsic defense/protector state for direct battlefield fixtures.
    pub(crate) fn initialize_intrinsic_battle_state(&mut self, battle: ObjectId) {
        if !self
            .current_card_types(battle)
            .is_some_and(|types| types.contains(&crate::types::CardType::Battle))
        {
            return;
        }
        let printed_defense = self.object(battle).and_then(|object| object.base_defense);
        if let Some(defense) = printed_defense
            && defense > 0
            && self.counter_count(battle, crate::object::CounterType::Defense) == 0
            && let Some(object) = self.object_mut(battle)
        {
            object.add_counters(crate::object::CounterType::Defense, defense);
        }
        if self.battle_protector(battle).is_none()
            && let Some(protector) = self.legal_battle_protectors(battle).first().copied()
        {
            self.battlefield_flags_mut()
                .battle_protectors
                .insert(battle, protector);
        }
    }

    fn soulbond_pair_is_valid(&self, left: ObjectId, right: ObjectId) -> bool {
        if left == right {
            return false;
        }
        let Some(left_obj) = self.object(left) else {
            return false;
        };
        let Some(right_obj) = self.object(right) else {
            return false;
        };
        if left_obj.zone != Zone::Battlefield || right_obj.zone != Zone::Battlefield {
            return false;
        }
        if !self.current_is_creature(left) || !self.current_is_creature(right) {
            return false;
        }
        self.controller_of(left_obj) == self.controller_of(right_obj)
    }

    pub fn clear_soulbond_pair(&mut self, object_id: ObjectId) {
        if !self
            .combat_transients
            .soulbond_pairs
            .contains_key(&object_id)
        {
            return;
        }
        let transients = self.combat_transients_mut();
        let partner = transients.soulbond_pairs.remove(&object_id);
        if let Some(partner_id) = partner {
            transients.soulbond_pairs.remove(&partner_id);
        }
        self.mark_object_changed_and_continuous_state_dirty(object_id);
        if let Some(partner_id) = partner {
            self.mark_object_changed_and_continuous_state_dirty(partner_id);
        }
    }

    /// Pairing ends immediately when its requirements stop holding, including
    /// between instructions of one resolution (CR 702.95e), before any SBA.
    pub(crate) fn reconcile_soulbond_pairs(&mut self) -> bool {
        let invalid: Vec<_> = self.combat_transients.soulbond_pairs.iter()
            .filter_map(|(&left, &right)| {
                if left > right { return None; }
                let remains = match (self.object(left), self.object(right)) {
                    (Some(left_object), Some(right_object)) => {
                        left_object.zone == Zone::Battlefield && right_object.zone == Zone::Battlefield
                            && self.controller_of(left_object) == self.controller_of(right_object)
                            // Phasing preserves the paired status. An absent
                            // permanent does not undergo type changes.
                            && (self.is_phased_out(left) || self.current_is_creature(left))
                            && (self.is_phased_out(right) || self.current_is_creature(right))
                    }
                    _ => false,
                };
                (!remains).then_some(left)
            }).collect();
        for id in &invalid { self.clear_soulbond_pair(*id); }
        !invalid.is_empty()
    }

    pub fn set_soulbond_pair(&mut self, left: ObjectId, right: ObjectId) {
        if !self.soulbond_pair_is_valid(left, right) {
            return;
        }
        if self.combat_transients.soulbond_pairs.get(&left) == Some(&right)
            && self.combat_transients.soulbond_pairs.get(&right) == Some(&left)
        {
            return;
        }
        self.clear_soulbond_pair(left);
        self.clear_soulbond_pair(right);
        let transients = self.combat_transients_mut();
        transients.soulbond_pairs.insert(left, right);
        transients.soulbond_pairs.insert(right, left);
        self.mark_object_changed_and_continuous_state_dirty(left);
        self.mark_object_changed_and_continuous_state_dirty(right);
    }

    pub(crate) fn soulbond_pairs(&self) -> &HashMap<ObjectId, ObjectId> {
        &self.combat_transients.soulbond_pairs
    }

    pub(crate) fn soulbond_identity(&self) -> crate::incremental::ChangeCursor {
        self.combat_transients.soulbond_pairs.cursor()
    }

    pub fn soulbond_partner(&self, object_id: ObjectId) -> Option<ObjectId> {
        let partner = self
            .combat_transients
            .soulbond_pairs
            .get(&object_id)
            .copied()?;
        if self
            .combat_transients
            .soulbond_pairs
            .get(&partner)
            .is_none_or(|paired_back| *paired_back != object_id)
        {
            return None;
        }
        self.soulbond_pair_is_valid(object_id, partner)
            .then_some(partner)
    }

    pub(crate) fn soulbond_partner_for_shared_bonus(
        &self,
        object_id: ObjectId,
    ) -> Option<ObjectId> {
        let partner = self
            .combat_transients
            .soulbond_pairs
            .get(&object_id)
            .copied()?;
        if self
            .combat_transients
            .soulbond_pairs
            .get(&partner)
            .is_none_or(|paired_back| *paired_back != object_id)
        {
            return None;
        }
        let left_obj = self.object(object_id)?;
        let right_obj = self.object(partner)?;
        if left_obj.zone != Zone::Battlefield || right_obj.zone != Zone::Battlefield {
            return None;
        }
        if self.controller_of(left_obj) != self.controller_of(right_obj) {
            return None;
        }
        Some(partner)
    }

    pub fn is_soulbond_paired(&self, object_id: ObjectId) -> bool {
        self.soulbond_partner(object_id).is_some()
    }

    /// Clear exile state for an object (when leaving exile).
    pub fn clear_exile_state(&mut self, id: ObjectId) {
        {
            let flags = self.cast_permission_flags_mut();
            flags.madness_exiled.remove(&id);
            flags.foretold_cards.remove(&id);
            flags.descriptive_exile_preparations.remove(&id);
            flags.selected_exile_preparations.remove(&id);
            flags.exile_preparation_grants.remove(&id);
            flags.next_resolution_preparation_names.remove(&id);
            flags.adventure_exiled.remove(&id);
        }
        // A prepare spell copy only leaves exile by being cast (or ceasing to
        // exist); either way its permanent stops being prepared. The zone move
        // gives the copy a new ID, so this is the last point where the old
        // copy ID still resolves to its source; unlinking here without
        // dropping the designation would leave the source stuck prepared.
        if let Some(source) = self.prepared_spell_source(id) {
            self.unlink_prepared_spell_copy(source);
            if self.battlefield_flags.prepared.contains(&source) {
                self.battlefield_flags_mut().prepared.remove(&source);
                self.mark_object_changed_and_continuous_state_dirty(source);
            }
        }
        {
            let tracking = self.exile_tracking_mut();
            tracking.plotted_cards.remove(&id);
            tracking.warped_cards.remove(&id);
            tracking.face_down_exile_viewers.remove(&id);
            tracking.face_down_exile_view_sources.remove(&id);
        }
        self.remove_exiled_with_source_link(id);
    }

    /// Allow a player to keep looking at a face-down exiled card.
    pub fn grant_face_down_exile_view(&mut self, id: ObjectId, viewer: PlayerId) {
        self.object_store.changes.record(id);
        self.object_store.render_changes.record(id);
        Arc::make_mut(&mut self.exile_tracking)
            .face_down_exile_viewers
            .entry(id)
            .or_default()
            .insert(viewer);
    }

    // A departed player's decisions may pass to the next player in turn
    // order (CR 800.4h), but permission to see hidden information does not.
    fn shares_look_permission(&self, entitled: PlayerId, viewer: PlayerId) -> bool {
        self.player(entitled).is_some_and(|player| player.is_in_game())
            && (entitled == viewer || self.controlling_player_for(entitled) == viewer)
    }

    /// Whether `viewer` may look at the front face of face-down permanent
    /// `id`: its controller always may (CR 708.5), and a rule effect may let
    /// other players look at it any time (CR 708.6; Found Footage).
    pub fn can_player_look_at_face_down_permanent(&self, id: ObjectId, viewer: PlayerId) -> bool {
        let Some(object) = self.object(id) else {
            return false;
        };
        let controller = self.controller_of(object);
        // CR 708.9: at the end of each game, all face-down permanents are
        // revealed to all players.
        let game_ended = self.metadata.end_reveals_published.is_some()
            || self.players.iter().any(|player| player.has_won)
            || self.players.iter().all(|player| !player.is_in_game());
        game_ended
            || self.shares_look_permission(controller, viewer)
            || self
                .effect_store
                .cant_effects
                .face_down_viewers
                .get(&id)
                .is_some_and(|viewers| {
                    viewers.iter().any(|&player| self.shares_look_permission(player, viewer))
                })
    }

    /// Check whether a player may inspect a face-down exiled card.
    pub fn can_player_look_at_face_down_exiled_card(&self, id: ObjectId, viewer: PlayerId) -> bool {
        self.exile_tracking
            .face_down_exile_viewers
            .get(&id)
            .is_some_and(|viewers| {
                viewers.iter().any(|&player| self.shares_look_permission(player, viewer))
            })
            || self
                .face_down_exile_source_controllers(id)
                .into_iter().any(|player| self.shares_look_permission(player, viewer))
    }

    /// A resolution-created look permission follows the source permanent's
    /// controller, but never a new incarnation of either linked object.
    pub fn grant_face_down_exile_source_controller_view(&mut self, id: ObjectId, source: ObjectId) {
        self.exile_tracking_mut()
            .face_down_exile_view_sources
            .entry(id).or_default().insert(source);
        self.remember_face_down_exile_source_controllers();
    }

    fn face_down_exile_source_controllers(&self,id:ObjectId)->Vec<PlayerId>{
        if !self.object(id).is_some_and(|object|object.zone==Zone::Exile){return Vec::new();}
        self.exile_tracking.face_down_exile_view_sources.get(&id).into_iter().flatten()
            .filter_map(|source|self.object(*source)
                .filter(|object|object.zone==Zone::Battlefield&&!self.is_phased_out(*source))
                .and_then(|_|self.current_controller(*source))).collect()
    }

    /// CR 406.3: once entitled, a player keeps permission even after control
    /// changes or the source leaves. This does not require actually looking.
    pub(crate) fn remember_face_down_exile_source_controllers(&mut self) {
        let grants = self
            .exile_tracking
            .face_down_exile_view_sources
            .keys()
            .copied()
            .flat_map(|id|self.face_down_exile_source_controllers(id).into_iter().map(move|player|(id,player)))
            .filter(|(id, player)| {
                !self
                    .exile_tracking
                    .face_down_exile_viewers
                    .get(id)
                    .is_some_and(|viewers| viewers.contains(player))
            })
            .collect::<Vec<_>>();
        for (id, player) in grants {
            self.grant_face_down_exile_view(id, player);
        }
    }

    /// CR 406.3 retains a rules player's inspection entitlement without any
    /// requirement that they actually looked. Exact member incarnations and
    /// active acquisition-bound readers supply new entitlements; the durable
    /// map deliberately does not retain the source as a continuing authority.
    pub(crate) fn remember_linked_exile_inspection_entitlements(&mut self) {
        let entitlements = self
            .effect_store
            .grant_registry
            .linked_exile_inspection_entitlements(self);
        for (member, player) in entitlements {
            if !self
                .exile_tracking
                .face_down_exile_viewers
                .get(&member)
                .is_some_and(|viewers| viewers.contains(&player))
            {
                self.grant_face_down_exile_view(member, player);
            }
        }
    }

    // === Chosen color helpers ===

    /// Record a chosen color for a permanent.
    pub fn set_chosen_color(&mut self, permanent_id: ObjectId, color: crate::color::Color) {
        let mut origins = self.current_characteristics(permanent_id).map(|chars| {
            chars.abilities.iter().enumerate().filter_map(|(slot, ability)| {
                let crate::ability::AbilityKind::Static(ability) = &ability.kind else { return None; };
                ability.color_choice_as_enters().and_then(|_| chars.abilities.origin(slot)).map(|origin| origin.acquisition_origin())
            }).collect::<Vec<_>>()
        }).unwrap_or_default();
        if origins.is_empty() { origins.push(crate::continuous::AbilityOrigin::Printed(0)); }
        for origin in origins {
            let memory = self.choice_store_mut().chosen_color_acquisitions.entry(permanent_id).or_default();
            let group = memory.get(&origin).map(|record| record.1).unwrap_or(memory.len() as u64);
            memory.insert(origin, (color, group));
        }
        self.mark_continuous_state_dirty();
        self.choice_store_mut()
            .chosen_colors
            .insert(permanent_id, color);
    }

    /// Get a chosen color for a permanent, if any.
    pub fn chosen_color(&self, permanent_id: ObjectId) -> Option<crate::color::Color> {
        self.choice_store.chosen_colors.get(&permanent_id).copied().or_else(|| {
            let card = self.object(permanent_id)?;
            self.commander_tracking.pregame_colors.get(&card.stable_id).copied()
        })
    }

    /// An acquired reader cannot reuse a choice made by a different text box.
    /// Retain old acquisitions so ending a copy effect restores its own choice.
    pub(crate) fn chosen_color_for_ability(&self, source: ObjectId, origin: Option<&crate::continuous::AbilityOrigin>) -> Option<crate::color::Color> {
        let origin = origin.cloned().unwrap_or(crate::continuous::AbilityOrigin::Printed(0)).acquisition_origin();
        self.choice_store.chosen_color_acquisitions.get(&source)?.get(&origin).map(|record| record.0)
    }

    /// Public proof uses choice-order ordinals rather than local effect IDs.
    pub fn chosen_color_acquisition_proof(&self, source: ObjectId, public: bool) -> Result<(Vec<(u64, crate::color::Color)>, Vec<(usize, Option<u64>)>), crate::effects::ExecutionError> {
        if !public { return Ok((Vec::new(), Vec::new())); }
        let memory = self.choice_store.chosen_color_acquisitions.get(&source);
        if memory.is_none() { return Ok((Vec::new(), Vec::new())); }
        let mut records = memory.into_iter().flat_map(|memory| memory.values().map(|(color, group)| (*group, *color))).collect::<Vec<_>>();
        records.sort_by_key(|record| record.0);
        let chars = self.try_current_characteristics(source).map_err(crate::effects::ExecutionError::ContinuousDiscovery)?;
        let bindings = chars.map(|chars| (0..chars.abilities.len()).map(|slot| {
            (slot, chars.abilities.origin(slot).and_then(|origin| memory.and_then(|memory| memory.get(&origin.acquisition_origin())).map(|record| record.1)))
        }).collect()).unwrap_or_default();
        Ok((records, bindings))
    }

    /// Record several chosen colors for a permanent ("choose two colors").
    pub fn set_chosen_colors(&mut self, permanent_id: ObjectId, colors: crate::color::ColorSet) {
        self.mark_continuous_state_dirty();
        self.choice_store_mut()
            .chosen_color_sets
            .insert(permanent_id, colors);
    }

    /// Every color chosen for a permanent: a multi-color choice, or the single
    /// chosen color as a one-color set.
    pub fn chosen_colors(&self, permanent_id: ObjectId) -> Option<crate::color::ColorSet> {
        let set = self.choice_store.chosen_color_sets.get(&permanent_id).copied();
        let single = self
            .chosen_color(permanent_id)
            .map(crate::color::ColorSet::from_color);
        match (set, single) {
            (Some(set), Some(single)) => Some(set.union(single)),
            (set, single) => set.or(single),
        }
    }

    // === Chosen basic land type helpers ===

    /// Record a chosen basic land type for a permanent.
    pub fn set_chosen_basic_land_type(
        &mut self,
        permanent_id: ObjectId,
        subtype: crate::types::Subtype,
    ) {
        self.mark_continuous_state_dirty();
        self.choice_store_mut()
            .chosen_basic_land_types
            .insert(permanent_id, subtype);
    }

    /// Get a chosen basic land type for a permanent, if any.
    pub fn chosen_basic_land_type(&self, permanent_id: ObjectId) -> Option<crate::types::Subtype> {
        self.choice_store
            .chosen_basic_land_types
            .get(&permanent_id)
            .copied()
    }

    /// Record the basic land types a permanent chose in order.
    pub fn set_chosen_basic_land_type_sequence(
        &mut self,
        permanent_id: ObjectId,
        subtypes: Vec<crate::types::Subtype>,
    ) {
        self.mark_continuous_state_dirty();
        self.choice_store_mut()
            .chosen_basic_land_type_sequences
            .insert(permanent_id, subtypes);
    }

    /// The basic land types a permanent chose in order, if any.
    pub fn chosen_basic_land_type_sequence(
        &self,
        permanent_id: ObjectId,
    ) -> Option<&[crate::types::Subtype]> {
        self.choice_store
            .chosen_basic_land_type_sequences
            .get(&permanent_id)
            .map(Vec::as_slice)
    }

    // === Chosen land type helpers ===

    /// Record a chosen land type for a permanent.
    pub fn set_chosen_land_type(&mut self, permanent_id: ObjectId, subtype: crate::types::Subtype) {
        self.mark_continuous_state_dirty();
        self.choice_store_mut()
            .chosen_land_types
            .insert(permanent_id, subtype);
    }

    /// Get a chosen land type for a permanent, if any.
    pub fn chosen_land_type(&self, permanent_id: ObjectId) -> Option<crate::types::Subtype> {
        self.choice_store
            .chosen_land_types
            .get(&permanent_id)
            .copied()
    }

    // === Chosen creature type helpers ===

    pub(crate) fn creature_type_choice_origin(&self, source: ObjectId) -> Option<&crate::continuous::AbilityOrigin> {
        self.choice_store.creature_type_choice_origin.get(&source)
    }

    /// Record a chosen creature type for a permanent.
    pub fn set_chosen_creature_type(
        &mut self,
        permanent_id: ObjectId,
        subtype: crate::types::Subtype,
    ) {
        let origin = self.current_characteristics(permanent_id).and_then(|chars| {
            chars.abilities.iter().enumerate().find_map(|(slot, ability)| {
                let crate::ability::AbilityKind::Static(ability) = &ability.kind else { return None; };
                ability.creature_type_choice_as_enters()?;
                Some(chars.abilities.origin(slot)?.acquisition_origin())
            })
        }).unwrap_or(crate::continuous::AbilityOrigin::Printed(0));
        self.choice_store_mut().creature_type_choice_origin.insert(permanent_id, origin);
        self.set_chosen_subtype(permanent_id, subtype);
    }

    pub(crate) fn set_participant_subtype(
        &mut self,
        source: ObjectId,
        player: PlayerId,
        subtype: crate::types::Subtype,
    ) {
        self.record_chosen_subtype(source, subtype);
        self.choice_store_mut()
            .chosen_types_by_player
            .entry(source)
            .or_default()
            .insert(player, subtype);
    }

    pub(crate) fn participant_subtype(&self, source: ObjectId, player: PlayerId) -> Option<crate::types::Subtype> {
        self.choice_store.chosen_types_by_player.get(&source)?.get(&player).copied()
    }

    /// Record a chosen subtype of any family for a source object.
    pub fn set_chosen_subtype(&mut self, permanent_id: ObjectId, subtype: crate::types::Subtype) {
        self.choice_store_mut().chosen_types_by_player.remove(&permanent_id);
        self.record_chosen_subtype(permanent_id, subtype);
    }

    fn record_chosen_subtype(&mut self, permanent_id: ObjectId, subtype: crate::types::Subtype) {
        self.mark_continuous_state_dirty();
        let choices = self.choice_store_mut();
        choices.chosen_creature_types.insert(permanent_id, subtype);
        choices
            .chosen_creature_type_sets
            .entry(permanent_id)
            .or_default()
            .insert(subtype);
    }

    /// Store a hidden choice on this exact object, without publishing it as a characteristic.
    pub fn set_secret_chosen_subtype(
        &mut self,
        source: ObjectId,
        chooser: PlayerId,
        subtype: crate::types::Subtype,
    ) {
        self.choice_store_mut()
            .secret_chosen_subtypes
            .insert(source, (chooser, subtype));
    }

    pub(crate) fn secret_subtype_snapshot(
        &self,
        source: ObjectId,
    ) -> Option<(PlayerId, crate::types::Subtype)> {
        self.choice_store
            .secret_chosen_subtypes
            .get(&source)
            .copied()
    }

    /// A hidden choice can be inspected only by the player who made it.
    pub fn secret_chosen_subtype(
        &self,
        source: ObjectId,
        viewer: PlayerId,
    ) -> Option<crate::types::Subtype> {
        self.choice_store
            .secret_chosen_subtypes
            .get(&source)
            .filter(|(chooser, _)| *chooser == viewer)
            .map(|(_, subtype)| *subtype)
    }

    /// Get a chosen creature type for a permanent, if any.
    pub fn chosen_creature_type(&self, permanent_id: ObjectId) -> Option<crate::types::Subtype> {
        self.chosen_subtype(permanent_id)
    }

    /// Get the chosen subtype of any family for a source object, if any.
    pub fn chosen_subtype(&self, permanent_id: ObjectId) -> Option<crate::types::Subtype> {
        self.choice_store
            .chosen_creature_types
            .get(&permanent_id)
            .copied()
    }

    /// Every subtype selected for this source, including multi-player choices.
    pub fn chosen_subtypes(&self, source_id: ObjectId) -> Option<&HashSet<crate::types::Subtype>> {
        self.choice_store.chosen_creature_type_sets.get(&source_id)
    }

    // === Chosen card type helpers ===

    /// Record a chosen card type for a source object.
    pub fn set_chosen_card_type(&mut self, source_id: ObjectId, card_type: crate::types::CardType) {
        self.mark_continuous_state_dirty();
        self.choice_store_mut()
            .chosen_card_types
            .insert(source_id, card_type);
    }

    /// Get a chosen card type for a source object, if any.
    pub fn chosen_card_type(&self, source_id: ObjectId) -> Option<crate::types::CardType> {
        self.choice_store.chosen_card_types.get(&source_id).copied()
    }

    // === Chosen player helpers ===

    /// Resolve the current copy acquisition without recalculating the
    /// object's abilities: filter contexts themselves read chosen players.
    fn player_choice_copy(&self, id: ObjectId) -> Option<crate::continuous::ContinuousEffectId> {
        use crate::continuous::{EffectSourceType, Modification};
        self.effect_store.continuous_effects.effects().iter()
            .filter(|effect| {
                matches!(effect.modification, Modification::CopyOf { .. })
                    && matches!(&effect.source_type, EffectSourceType::Resolution { locked_targets }
                        if locked_targets.contains(&id))
                    && crate::continuous::continuous_effect_duration_and_condition_are_active(effect, self)
            })
            .max_by_key(|effect| effect.timestamp)
            .and_then(|effect| effect.registration_id)
    }

    /// Record a chosen player for a permanent.
    pub fn set_chosen_player(&mut self, permanent_id: ObjectId, player: PlayerId) {
        let copy = self.player_choice_copy(permanent_id);
        self.mark_continuous_state_dirty();
        let choices = self.choice_store_mut();
        if let Some(copy) = copy {
            choices.copied_player_choices.entry(permanent_id).or_default().insert(copy, player);
        } else {
            choices.chosen_players.insert(permanent_id, player);
        }
    }

    /// Store a hidden player choice on this exact source, without publishing
    /// it as the source's chosen player.
    pub fn set_secret_chosen_player(&mut self, source: ObjectId, chooser: PlayerId, player: PlayerId) {
        self.choice_store_mut()
            .secret_chosen_players
            .insert(source, (chooser, player));
    }

    /// A hidden player choice can be inspected only by the player who made it.
    pub fn secret_chosen_player(&self, source: ObjectId, viewer: PlayerId) -> Option<PlayerId> {
        self.choice_store
            .secret_chosen_players
            .get(&source)
            .filter(|(chooser, _)| *chooser == viewer)
            .map(|(_, player)| *player)
    }

    /// Reveal the viewer's hidden player choice for this source: it becomes
    /// the source's public chosen player.
    pub fn reveal_secret_chosen_player(&mut self, source: ObjectId, viewer: PlayerId) -> Option<PlayerId> {
        let player = self.secret_chosen_player(source, viewer)?;
        self.choice_store_mut().secret_chosen_players.remove(&source);
        self.set_chosen_player(source, player);
        Some(player)
    }

    /// Get a chosen player for a permanent, if any.
    pub fn chosen_player(&self, permanent_id: ObjectId) -> Option<PlayerId> {
        let printed = self.choice_store.chosen_players.get(&permanent_id);
        let copied = self.choice_store.copied_player_choices.get(&permanent_id);
        if printed.is_none() && copied.is_none() {
            return None;
        }
        match self.player_choice_copy(permanent_id) {
            Some(copy) => copied?.get(&copy).copied(),
            None => printed.copied(),
        }
    }

    /// Record several chosen players for a permanent ("choose two players").
    pub fn set_chosen_players(&mut self, permanent_id: ObjectId, players: Vec<PlayerId>) {
        self.mark_continuous_state_dirty();
        self.choice_store_mut()
            .chosen_player_sets
            .insert(permanent_id, players);
    }

    /// Every player chosen by a permanent: a multi-player choice, else the
    /// single chosen player.
    pub fn chosen_players(&self, permanent_id: ObjectId) -> Vec<PlayerId> {
        if let Some(players) = self.choice_store.chosen_player_sets.get(&permanent_id) {
            return players.clone();
        }
        self.chosen_player(permanent_id).into_iter().collect()
    }

    // === Chosen object helpers ===

    /// Record the singular object chosen for a source.
    pub fn set_chosen_object(
        &mut self,
        source_id: ObjectId,
        object: crate::snapshot::ObjectSnapshot,
    ) {
        self.mark_continuous_state_dirty();
        self.choice_store_mut()
            .chosen_objects
            .insert(source_id, object);
    }

    /// Get the object chosen for a source, if any.
    pub fn chosen_object(&self, source_id: ObjectId) -> Option<&crate::snapshot::ObjectSnapshot> {
        self.choice_store.chosen_objects.get(&source_id)
    }

    // === Chosen named option helpers ===

    /// Record every player's named option for a permanent ("each player
    /// chooses war or peace").
    pub fn set_player_named_option_choices(
        &mut self,
        permanent_id: ObjectId,
        choices: Vec<(PlayerId, String)>,
    ) {
        self.mark_continuous_state_dirty();
        self.choice_store_mut()
            .chosen_player_named_options
            .insert(permanent_id, choices);
    }

    /// Every player's named option recorded for a permanent, in choice order.
    pub fn player_named_option_choices(&self, permanent_id: ObjectId) -> &[(PlayerId, String)] {
        self.choice_store
            .chosen_player_named_options
            .get(&permanent_id)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// Record a chosen named option for a permanent.
    pub fn set_chosen_named_option(&mut self, permanent_id: ObjectId, option: String) {
        self.mark_continuous_state_dirty();
        self.choice_store_mut()
            .chosen_named_options
            .insert(permanent_id, option);
    }

    pub(crate) fn apply_power_toughness_choice_as_enters_or_turns_face_up(
        &mut self,
        permanent_id: ObjectId,
        controller: PlayerId,
        decision_maker: &mut dyn crate::decision::DecisionMaker,
    ) {
        let abilities = self
            .object(permanent_id)
            .map(|object| object.abilities_vec())
            .unwrap_or_default();
        for ability in abilities {
            let crate::ability::AbilityKind::Static(static_ability) = &ability.kind else {
                continue;
            };
            let Some(spec) = static_ability.power_toughness_choice_as_enters_or_turns_face_up()
            else {
                continue;
            };
            if spec.options.is_empty() {
                continue;
            }
            let display_options = spec
                .options
                .iter()
                .enumerate()
                .map(|(idx, option)| {
                    crate::decisions::spec::DisplayOption::new(
                        idx,
                        format!("{}/{}", option.power, option.toughness),
                    )
                })
                .collect::<Vec<_>>();
            let choice_spec =
                crate::decisions::specs::ChoiceSpec::single(permanent_id, display_options);
            let mut chosen = crate::decisions::make_decision(
                self,
                decision_maker,
                controller,
                Some(permanent_id),
                choice_spec,
            );
            if let Some(chosen_idx) = chosen.pop().filter(|idx| *idx < spec.options.len()) {
                let option = &spec.options[chosen_idx];
                if let Some(object) = self.object_mut(permanent_id) {
                    object.base_power = Some(crate::card::PtValue::Fixed(option.power));
                    object.base_toughness = Some(crate::card::PtValue::Fixed(option.toughness));
                    if let Some(types) = &option.card_types { object.card_types = types.clone().into(); }
                    for subtype in &option.added_subtypes { if !object.subtypes.contains(subtype) { object.subtypes.push(*subtype); } }
                    for granted in &option.abilities {
                        let ability = crate::ability::Ability::static_ability(granted.clone());
                        self.install_authored_object_ability(
                            permanent_id,
                            ability,
                            AuthoredAbilityDuplicatePolicy::SuppressEqualAbility,
                        );
                    }
                    self.mark_continuous_state_dirty();
                }
            }
        }
    }

    /// Numbers `source` already chose in "... that hasn't been chosen"
    /// instructions.
    pub fn numbers_chosen_by_source(&self, source: ObjectId) -> &[u32] {
        self.choice_store
            .numbers_chosen_by_source
            .get(&source)
            .map_or(&[], Vec::as_slice)
    }

    pub fn record_number_chosen_by_source(&mut self, source: ObjectId, number: u32) {
        self.bump_mutation_revision();
        self.choice_store_mut()
            .numbers_chosen_by_source
            .entry(source)
            .or_default()
            .push(number);
    }

    pub fn set_number_for_acquisition(
        &mut self,
        owner: crate::source_numbers::NumberChoiceOwner,
        number: u32,
    ) -> Result<(), crate::effects::ExecutionError> {
        let public_group = if let Some(record) = self.choice_store.numeric_acquisitions.get(&owner)
        {
            record.public_group
        } else if let Some(last) = self
            .choice_store
            .numeric_acquisitions
            .iter()
            .filter(|(known, _)| known.host == owner.host)
            .map(|(_, record)| record.public_group)
            .max()
        {
            last.checked_add(1)
                .ok_or(crate::effects::ExecutionError::ResourceLimitExceeded {
                    resource: "numeric choice group sequence",
                    requested: u128::from(last) + 1,
                    maximum: u128::from(u64::MAX),
                })?
        } else {
            0
        };
        // Numeric memory is noncopiable snapshot evidence even when no layer
        // descriptor changes. Invalidate the object snapshot cache as well as
        // calculated characteristics before publishing the completed choice.
        self.bump_mutation_revision();
        self.mark_continuous_state_dirty();
        self.choice_store_mut().numeric_acquisitions.insert(
            owner,
            crate::source_numbers::NumberChoiceRecord {
                number,
                public_group,
            },
        );
        Ok(())
    }
    pub fn numeric_choice_memory(
        &self,
        source: ObjectId,
    ) -> crate::source_numbers::NumberChoiceMemory {
        self.choice_store
            .numeric_acquisitions
            .iter()
            .filter(|(owner, _)| owner.host == source)
            .map(|(owner, number)| (owner.clone(), *number))
            .collect()
    }
    /// A captured empty choice set is different from an uncaptured set.
    pub(crate) fn shared_numeric_choice_memory(
        &self,
        source: ObjectId,
    ) -> Arc<crate::source_numbers::NumberChoiceMemory> {
        static EMPTY: std::sync::LazyLock<Arc<crate::source_numbers::NumberChoiceMemory>> =
            std::sync::LazyLock::new(Default::default);
        if self.choice_store.numeric_acquisitions.is_empty() {
            Arc::clone(&EMPTY)
        } else {
            Arc::new(self.numeric_choice_memory(source))
        }
    }

    pub fn number_for_acquisition(
        &self,
        owner: &crate::source_numbers::NumberChoiceOwner,
        retained: Option<&crate::snapshot::ObjectSnapshot>,
    ) -> Result<Option<u32>, crate::effects::ExecutionError> {
        if self.object(owner.host).is_some() {
            return Ok(self
                .choice_store
                .numeric_acquisitions
                .get(owner)
                .map(|record| record.number));
        }
        // A later completed choice before departure supersedes the older
        // admission snapshot. Neither path follows a new object incarnation.
        let snapshot = self
            .source_departure_snapshot(owner.host)
            .or_else(|| retained.filter(|snapshot| snapshot.object_id == owner.host));
        let choices=snapshot.and_then(|snapshot|snapshot.numeric_choice_memory.as_deref())
            .ok_or_else(||crate::effects::ExecutionError::IncompleteEvidence(
                "numeric acquisition history is unavailable; the public proof is not an executable acquisition receipt".into()))?;
        Ok(choices.get(owner).map(|record| record.number))
    }

    /// The number chosen for a permanent as it entered ("choose 2, 3, or 4
    /// at random"), stored as its named option.
    pub fn chosen_number(&self, permanent_id: ObjectId) -> Option<i32> {
        self.chosen_named_option(permanent_id)
            .and_then(|option| option.trim().parse::<i32>().ok())
    }

    /// Get a chosen named option for a permanent, if any.
    /// The player's current program (custom CR 701.81a), 0 = Program A.
    pub fn current_program(&self, player: PlayerId) -> Option<u8> {
        self.choice_store.current_programs.get(&player).copied()
    }

    pub fn set_current_program(&mut self, player: PlayerId, program: u8) {
        self.choice_store_mut().current_programs.insert(player, program);
    }

    pub fn chosen_named_option(&self, permanent_id: ObjectId) -> Option<&str> {
        self.choice_store
            .chosen_named_options
            .get(&permanent_id)
            .map(String::as_str)
    }

    // === Imprint helpers ===

    /// Imprint a card onto a permanent (used by Chrome Mox, Isochron Scepter, etc.).
    pub fn imprint_card(&mut self, permanent_id: ObjectId, exiled_card_id: ObjectId) {
        self.exile_tracking_mut()
            .imprinted_cards
            .entry(permanent_id)
            .or_default()
            .push(exiled_card_id);
        self.object_store.render_changes.record(permanent_id);
    }

    /// Get the cards imprinted on a permanent.
    pub fn get_imprinted_cards(&self, permanent_id: ObjectId) -> &[ObjectId] {
        self.exile_tracking
            .imprinted_cards
            .get(&permanent_id)
            .map(|v| v.as_slice())
            .unwrap_or(&[])
    }

    /// Check if a permanent has any imprinted cards.
    pub fn has_imprinted_cards(&self, permanent_id: ObjectId) -> bool {
        self.exile_tracking
            .imprinted_cards
            .get(&permanent_id)
            .map(|v| !v.is_empty())
            .unwrap_or(false)
    }

    /// Clear imprinted cards when a permanent leaves the battlefield.
    pub fn clear_imprinted_cards(&mut self, permanent_id: ObjectId) {
        self.exile_tracking_mut()
            .imprinted_cards
            .remove(&permanent_id);
    }

    /// Record that `exiled_card_id` was exiled by `source_id`.
    pub fn add_exiled_with_source_link(&mut self, source_id: ObjectId, exiled_card_id: ObjectId) {
        // The last linked incarnation remains the last even after it leaves
        // exile; deleting an active link must not revive an older card.
        self.object_annotations_mut().last_exiled_with_source.insert(source_id, exiled_card_id);
        let inserted = {
            let entry = self
                .exile_tracking_mut()
                .exiled_with_source
                .entry(source_id)
                .or_default();
            if entry.contains(&exiled_card_id) {
                false
            } else {
                entry.push(exiled_card_id);
                true
            }
        };
        if inserted {
            let revision = self
                .exile_tracking_mut()
                .exiled_with_source_revisions
                .entry(source_id)
                .or_default();
            *revision = revision.saturating_add(1);
            // The source's view names the cards it holds in exile.
            self.object_store.render_changes.record(source_id);
        }
    }

    /// Record the player who performed the exile of this exact incarnation,
    /// and the current turn.
    pub fn record_source_exiler(&mut self, exiled_card_id: ObjectId, exiler: PlayerId) {
        let turn = self.turn.turn_number;
        self.exile_tracking_mut()
            .source_exilers
            .insert(exiled_card_id, (exiler, turn));
        // An active per-exiler look permission entitles its exiler now
        // (CR 406.3), before any later control reconciliation.
        self.remember_linked_exile_inspection_entitlements();
    }

    /// The player who exiled this exact incarnation with its linked source.
    pub fn source_exiler(&self, exiled_card_id: ObjectId) -> Option<PlayerId> {
        self.exile_tracking.source_exilers.get(&exiled_card_id).map(|(player, _)| *player)
    }

    /// The turn number on which this exact incarnation was exiled with its source.
    pub fn source_exile_turn(&self, exiled_card_id: ObjectId) -> Option<u32> {
        self.exile_tracking.source_exilers.get(&exiled_card_id).map(|(_, turn)| *turn)
    }

    /// "cards they exiled with this <source> this turn" (Uba Mask).
    pub fn exiled_with_source_by_player_this_turn(
        &self,
        source_id: ObjectId,
        exiled_card_id: ObjectId,
        player: PlayerId,
    ) -> bool {
        self.exiled_with_source_by_player(source_id, exiled_card_id, player)
            && self.source_exile_turn(exiled_card_id) == Some(self.turn.turn_number)
    }

    /// "cards they exiled with this <source>": linked to `source_id`, still in
    /// exile, and exiled by `player`.
    pub fn exiled_with_source_by_player(
        &self,
        source_id: ObjectId,
        exiled_card_id: ObjectId,
        player: PlayerId,
    ) -> bool {
        self.get_exiled_with_source_links(source_id).contains(&exiled_card_id)
            && self
                .object(exiled_card_id)
                .is_some_and(|object| object.zone == Zone::Exile)
            && self.source_exiler(exiled_card_id) == Some(player)
    }

    pub fn add_exiled_with_source_link_returning_to(
        &mut self,
        source_id: ObjectId,
        exiled_card_id: ObjectId,
        return_zone: Zone,
    ) {
        self.add_exiled_with_source_link(source_id, exiled_card_id);
        self.exile_tracking_mut()
            .exiled_with_source_return_zones
            .entry(source_id)
            .or_default()
            .insert(exiled_card_id, return_zone);
    }

    pub fn mark_return_exiled_when_source_leaves(&mut self, source_id: ObjectId) {
        self.exile_tracking_mut()
            .return_exiled_when_source_leaves
            .insert(source_id);
    }

    /// End an "exile ... until this leaves the battlefield" duration. The
    /// return is queued for a caller with a player decision channel (see
    /// `process_pending_duration_end_returns`).
    pub fn return_exiled_for_source_leave(&mut self, source_id: ObjectId) {
        self.return_exiled_for_sources_leave(&[source_id]);
    }

    pub(crate) fn return_exiled_for_sources_leave(&mut self, sources: &[ObjectId]) {
        let mut batch = Vec::new();
        for &source in sources {
            let returns = self.take_source_leave_returns(source);
            if !returns.is_empty() { batch.push((source, returns)); }
        }
        if !batch.is_empty() { self.auxiliary_tracking_mut().pending_duration_end_returns.push(batch); }
    }

    fn take_source_leave_returns(&mut self, source_id: ObjectId) -> Vec<(ObjectId, Zone)> {
        let (linked, return_zones) = {
            let tracking = self.exile_tracking_mut();
            if !tracking.return_exiled_when_source_leaves.remove(&source_id) {
                return Vec::new();
            }
            let linked = tracking
                .exiled_with_source
                .get(&source_id)
                .cloned()
                .unwrap_or_default();
            let return_zones = tracking
                .exiled_with_source_return_zones
                .remove(&source_id)
                .unwrap_or_default();
            (linked, return_zones)
        };
        let returns = linked
            .into_iter()
            .filter_map(|object_id| {
                // The source may also have an unrelated exile ability. Only
                // an actual "exile until" receipt creates this duration;
                // source ownership alone must not invent a return to play.
                let return_zone = return_zones.get(&object_id).copied()?;
                self.object(object_id)
                    .is_some_and(|object| object.zone == Zone::Exile)
                    .then_some((object_id, return_zone))
            })
            .collect::<Vec<_>>();
        returns
    }

    /// CR 610.3 / 610.3c: when an "exile ... until" duration ends, the cards
    /// return by a one-shot effect. A battlefield return is an ordinary,
    /// simultaneous (CR 610.3d) battlefield entry under its owner's control,
    /// so it goes through ETB replacement processing: intrinsic loyalty and
    /// defense counters, enters-tapped, as-enters choices, copy choices and
    /// CR 303.4f Aura attachment. Other return zones use the zone-change
    /// replacement pipeline.
    ///
    /// Duration ends aren't resolving effects. Entry choices are asked of the
    /// players through `decision_maker`. A caller without a player decision
    /// channel queues the return instead; the next trigger drain that has one
    /// (and at the latest the priority advance) performs it, before any
    /// player receives priority.
    fn execute_duration_end_returns(
        &mut self,
        groups: Vec<(ObjectId, Vec<(ObjectId, Zone)>)>,
        decision_maker: &mut dyn crate::decision::DecisionMaker,
    ) -> Result<(), crate::effects::ExecutionError> {
        let mut requests = Vec::new();
        for (source, returns) in groups {
            for (object, zone) in returns {
                if self.object(object).is_some_and(|o| o.zone == Zone::Exile) {
                    let mut cause = crate::events::cause::EventCause::from_effect(source, self.object(object).unwrap().owner);
                    cause.duration_return_source = Some(source);
                    requests.push((object, zone, cause));
                }
            }
        }
        let Some((first, _, cause)) = requests.first() else { return Ok(()); };
        let controller = self.object(*first).unwrap().owner;
        let mut ctx = crate::effects::ExecutionContext::new(cause.source.unwrap_or(*first), controller, decision_maker).with_cause(cause.clone());
        let _ = crate::effects::zones::execute_duration_returns(self, &mut ctx, requests)?;
        Ok(())
    }

    pub(crate) fn has_duration_end_work(&self) -> bool {
        !self.exile_tracking.return_exiled_when_source_leaves.is_empty()
            || !self.exile_tracking.return_exiled_when_opponent_becomes_monarch.is_empty()
            || self.has_pending_duration_end_returns()
    }

    pub(crate) fn has_pending_duration_end_returns(&self) -> bool {
        !self
            .auxiliary_tracking
            .pending_duration_end_returns
            .is_empty()
    }

    /// Perform queued exile-until returns (in the order their durations
    /// ended), asking entry choices through `decision_maker`. Cards that left
    /// exile meanwhile are new objects and stay where they are (CR 400.7).
    pub(crate) fn process_pending_duration_end_returns(
        &mut self,
        decision_maker: &mut dyn crate::decision::DecisionMaker,
    ) -> Result<(), crate::effects::ExecutionError> {
        let checkpoint = self.clone();
        let result = self.process_pending_duration_end_returns_inner(decision_maker);
        if result.is_err() || decision_maker.awaiting_choice() {
            self.restore_execution_checkpoint(checkpoint, result.is_ok() && decision_maker.awaiting_choice());
        }
        result
    }

    fn process_pending_duration_end_returns_inner(
        &mut self,
        decision_maker: &mut dyn crate::decision::DecisionMaker,
    ) -> Result<(), crate::effects::ExecutionError> {
        let pending =
            std::mem::take(&mut self.auxiliary_tracking_mut().pending_duration_end_returns);
        for groups in pending {
            self.execute_duration_end_returns(groups, &mut *decision_maker)?;
            if decision_maker.awaiting_choice() { return Ok(()); }
        }
        Ok(())
    }

    /// Track a one-shot exile duration that ends the next time one of the
    /// effect controller's opponents becomes the monarch.
    pub fn track_exiled_until_opponent_becomes_monarch(
        &mut self,
        controller: PlayerId,
        stable_ids: Vec<StableId>,
        return_zone: Zone,
    ) {
        if stable_ids.is_empty() {
            return;
        }
        let group_id = self.create_linked_exile_group(stable_ids, return_zone, true);
        self.exile_tracking_mut()
            .return_exiled_when_opponent_becomes_monarch
            .insert(group_id, controller);
    }

    /// [`Self::track_exiled_until_opponent_becomes_monarch`] for the exact
    /// exiled incarnations, so a later incarnation of the same card isn't
    /// returned when the duration ends.
    pub fn track_exiled_incarnations_until_opponent_becomes_monarch(
        &mut self,
        controller: PlayerId,
        object_ids: Vec<ObjectId>,
        return_zone: Zone,
    ) {
        let stable_ids = object_ids
            .iter()
            .filter_map(|id| self.object(*id).map(|object| object.stable_id))
            .collect::<Vec<_>>();
        if stable_ids.is_empty() {
            return;
        }
        let group_id = self.create_linked_exile_group(stable_ids, return_zone, true);
        let tracking = self.exile_tracking_mut();
        tracking
            .return_exiled_when_opponent_becomes_monarch
            .insert(group_id, controller);
        tracking.monarch_exile_incarnations.insert(group_id, object_ids);
    }

    /// End all qualifying monarch-event exile durations. This is a one-shot
    /// duration ending, not a triggered ability, so the cards return directly
    /// as the designation changes.
    pub fn return_exiled_for_opponent_becoming_monarch(&mut self, monarch: PlayerId) {
        let qualifying_groups = self
            .exile_tracking
            .return_exiled_when_opponent_becomes_monarch
            .iter()
            .filter_map(|(&group_id, &controller)| {
                self.are_opponents(controller, monarch).then_some(group_id)
            })
            .collect::<Vec<_>>();
        // Sorted: returns allocate new object ids, so order must match on every peer.
        let mut qualifying_groups = qualifying_groups;
        qualifying_groups.sort_unstable();

        let mut batch = Vec::new();
        for group_id in qualifying_groups {
            self.exile_tracking_mut()
                .return_exiled_when_opponent_becomes_monarch
                .remove(&group_id);
            let incarnations = self
                .exile_tracking_mut()
                .monarch_exile_incarnations
                .remove(&group_id);
            let Some(group) = self.take_linked_exile_group(group_id) else {
                continue;
            };
            let returns = group
                .stable_ids
                .into_iter()
                .filter_map(|stable_id| self.find_object_by_stable_id(stable_id))
                .filter(|object_id| {
                    self.object(*object_id)
                        .is_some_and(|object| object.zone == Zone::Exile)
                        && incarnations
                            .as_ref()
                            .is_none_or(|incarnations| incarnations.contains(object_id))
                })
                .map(|object_id| (object_id, group.return_zone))
                .collect::<Vec<_>>();
            // The effect that exiled them is long gone; any stable reference works.
            let Some(source_id) = returns.first().map(|(object_id, _)| *object_id) else {
                continue;
            };
            batch.push((source_id, returns));
        }
        if !batch.is_empty() { self.auxiliary_tracking_mut().pending_duration_end_returns.push(batch); }
    }

    /// Get cards exiled by a specific source object ID.
    /// Record the exact resulting incarnation for this proven ability pair.
    pub fn add_linked_exile_pair_member(
        &mut self,
        owner: crate::linked_exile::LinkedExileOwner,
        member: ObjectId,
    ) {
        let owner = self.exile_tracking.linked_exile_pair_aliases.get(&owner)
            .cloned().unwrap_or(owner);
        self.object_store.render_changes.record(owner.host);
        let members = self
            .exile_tracking_mut()
            .linked_exile_pairs
            .entry(owner)
            .or_default();
        if !members.contains(&member) {
            members.push(member);
        }
        self.remember_linked_exile_inspection_entitlements();
    }

    pub fn linked_exile_pair_members(
        &self,
        owner: &crate::linked_exile::LinkedExileOwner,
    ) -> Result<&[ObjectId], crate::effects::ExecutionError> {
        if self.exile_tracking.linked_exile_pairs_incomplete {
            return Err(crate::effects::ExecutionError::IncompleteEvidence(
                "linked exile ownership was omitted by a source-only state import; full replay required".into()));
        }
        let owner = self.exile_tracking.linked_exile_pair_aliases.get(owner).unwrap_or(owner);
        Ok(self
            .exile_tracking
            .linked_exile_pairs
            .get(owner)
            .map(Vec::as_slice)
            .unwrap_or(&[]))
    }

    /// A spell and the permanent it normally becomes share the linked
    /// collection created while paying that spell's costs (CR 400.7).
    pub(crate) fn transfer_cast_linked_exile_pairs(&mut self, old: ObjectId, new: ObjectId) {
        let tracking = self.exile_tracking_mut();
        let pairs = tracking.linked_exile_pairs.keys().filter(|owner| owner.host == old).cloned().collect::<Vec<_>>();
        for owner in pairs {
            let Some(members) = tracking.linked_exile_pairs.remove(&owner) else { continue; };
            let mut entrant = owner; entrant.host = new;
            let target = tracking.linked_exile_pairs.entry(entrant).or_default();
            for member in members { if !target.contains(&member) { target.push(member); } }
        }
        let aliases = std::mem::take(&mut tracking.linked_exile_pair_aliases);
        for (mut reader, mut creator) in aliases {
            if reader.host == old { reader.host = new; }
            if creator.host == old { creator.host = new; }
            tracking.linked_exile_pair_aliases.insert(reader, creator);
        }
    }

    /// The as-enters program ran on the prospective incarnation. Its exact
    /// paired collection belongs to the resulting entrant (CR 607.2b).
    pub(crate) fn transfer_entry_linked_exile_pairs(
        &mut self,
        transfers: &[super::zones_and_characteristics::EntryLinkedExileTransfer],
        new: ObjectId,
    ) {
        let tracking = self.exile_tracking_mut();
        for transfer in transfers {
            let mut entrant = transfer.owner.clone();
            entrant.host = new;
            if let Some(previous) = tracking.linked_exile_pairs.get_mut(&transfer.owner) {
                previous.retain(|member| !transfer.members.contains(member));
            }
            let retained = tracking.linked_exile_pairs.entry(entrant.clone()).or_default();
            for &member in &transfer.members {
                if !retained.contains(&member) { retained.push(member); }
            }
            for reader in &transfer.aliases {
                if let Some(creator) = tracking.linked_exile_pair_aliases.get_mut(reader)
                    && *creator == transfer.owner
                {
                    *creator = entrant.clone();
                }
            }
        }
    }

    pub(crate) fn bind_created_emblem_linked_pair(
        &mut self,
        emblem: ObjectId,
        creator: crate::linked_exile::LinkedExileOwner,
    ) {
        let reader = crate::linked_exile::LinkedExileOwner {
            host: emblem,
            pair: creator.pair,
            acquisition: crate::linked_exile::LinkedExileAcquisition::Printed,
        };
        // Flatten at creation, never follow a physical card into a new zone
        // incarnation or rebind an existing emblem after its creator returns.
        let creator = self.exile_tracking.linked_exile_pair_aliases.get(&creator)
            .cloned().unwrap_or(creator);
        self.exile_tracking_mut().linked_exile_pair_aliases.insert(reader, creator);
        self.bump_mutation_revision();
        self.remember_linked_exile_inspection_entitlements();
    }

    /// Acquire a created token's explicitly compiled reader pairs from this
    /// creation's exact exile results. Another token, a copied token, and a
    /// returned incarnation cannot borrow this membership.
    pub(crate) fn add_created_token_exile_link(&mut self,token:ObjectId,member:ObjectId){
        let pairs=self.object(token).map(|object|object.abilities.iter().filter_map(|ability|match &ability.kind {
            crate::ability::AbilityKind::Static(ability)=>ability.source_exiled_inspection_pair().flatten(),
            crate::ability::AbilityKind::Activated(ability)=>ability.effects.linked_exile_pair,
            crate::ability::AbilityKind::Triggered(ability)=>ability.effects.linked_exile_pair,
        }).collect::<Vec<_>>()).unwrap_or_default();
        self.add_exiled_with_source_link(token,member);
        for pair in pairs{
            self.add_linked_exile_pair_member(crate::linked_exile::LinkedExileOwner{
                host:token,pair,acquisition:crate::linked_exile::LinkedExileAcquisition::Printed,
            },member);
        }
    }

    pub(crate) fn shuffle_face_down_exile_pile(&mut self, mut cards: Vec<ObjectId>) {
        let Some(&pile) = cards.first() else { return };
        self.shuffle_slice(&mut cards);
        let tracking = self.exile_tracking_mut();
        for (position, card) in cards.into_iter().enumerate() {
            // CR 406.3 ends prior look permissions when the pile is shuffled.
            tracking.face_down_exile_viewers.remove(&card);
            tracking.shuffled_exile_positions.insert(card, (pile, position));
        }
    }

    /// Shuffling ends an earlier view's ability to identify the card (CR 406.3).
    pub fn is_in_shuffled_exile_pile(&self, card: ObjectId) -> bool {
        self.exile_tracking.shuffled_exile_positions.contains_key(&card)
    }

    pub(crate) fn top_cards_of_exiled_piles(&self, members: &[ObjectId], exiler: Option<PlayerId>) -> Vec<ObjectId> {
        let mut tops = std::collections::BTreeMap::new();
        for &card in members {
            if exiler.is_some_and(|player| self.source_exiler(card) != Some(player)) {
                continue;
            }
            let Some(&(pile, position)) = self.exile_tracking.shuffled_exile_positions.get(&card) else {
                continue;
            };
            let top = tops.entry(pile).or_insert((position, card));
            if position < top.0 {
                *top = (position, card);
            }
        }
        tops.into_values().map(|(_, card)| card).collect()
    }

    pub fn get_exiled_with_source_links(&self, source_id: ObjectId) -> &[ObjectId] {
        let source_id = self
            .exile_tracking
            .linked_exile_source_aliases
            .get(&source_id)
            .copied()
            .unwrap_or(source_id);
        self.exile_tracking
            .exiled_with_source
            .get(&source_id)
            .map(|v| v.as_slice())
            .unwrap_or(&[])
    }

    /// The cards in exile that `source_id` still refers to: imprinted on it,
    /// exiled by one of its linked abilities (CR 607), or returning when it
    /// leaves. A card it merely exiled in passing (graveyard hate) is not one.
    pub fn held_exiled_cards(&self, source_id: ObjectId) -> Vec<ObjectId> {
        let tracking = &self.exile_tracking;
        self.get_exiled_with_source_links(source_id)
            .iter()
            .copied()
            .filter(|id| self.object(*id).is_some_and(|object| object.zone == Zone::Exile))
            .filter(|id| {
                tracking.linked_exile_pairs_incomplete
                    || self.get_imprinted_cards(source_id).contains(id)
                    || tracking
                        .exiled_with_source_return_zones
                        .get(&source_id)
                        .is_some_and(|zones| zones.contains_key(id))
                    || tracking
                        .linked_exile_pairs
                        .iter()
                        .any(|(owner, members)| owner.host == source_id && members.contains(id))
            })
            .collect()
    }

    /// Monotonic successful-exile revision for one source object identity.
    pub fn exiled_with_source_revision(&self, source_id: ObjectId) -> u64 {
        self.exile_tracking
            .exiled_with_source_revisions
            .get(&source_id)
            .copied()
            .unwrap_or(0)
    }

    /// Record an object identity put onto the battlefield by this source.
    pub fn add_battlefield_put_with_source_link(
        &mut self,
        source_id: ObjectId,
        object_id: ObjectId,
    ) {
        self.exile_tracking_mut()
            .battlefield_put_with_source
            .entry(source_id)
            .or_default()
            .insert(object_id);
    }

    /// Whether this exact battlefield object identity was put there by the
    /// specified source. A later zone change creates a new object ID and
    /// therefore breaks this relationship.
    pub fn was_put_onto_battlefield_with_source(
        &self,
        source_id: ObjectId,
        object_id: ObjectId,
    ) -> bool {
        self.exile_tracking
            .battlefield_put_with_source
            .get(&source_id)
            .is_some_and(|objects| objects.contains(&object_id))
    }

    /// Whether this exact object was assimilated by the specified source:
    /// the source's lasting control change from a resolved effect still
    /// applies to it (assimilating a permanent), or the source put it onto
    /// the battlefield (assimilating a card). A zone change creates a new
    /// object the link no longer names.
    pub fn was_assimilated_with_source(&self, source_id: ObjectId, object_id: ObjectId) -> bool {
        if self.was_put_onto_battlefield_with_source(source_id, object_id) {
            return true;
        }
        self.effect_store.continuous_effects.effects().iter().any(|effect| {
            effect.source == source_id
                && matches!(
                    effect.modification,
                    crate::continuous::Modification::ChangeController(_)
                        | crate::continuous::Modification::ChangeControllerToEffectController
                )
                && (matches!(effect.applies_to, crate::continuous::EffectTarget::Specific(id) if id == object_id)
                    || matches!(
                        &effect.source_type,
                        crate::continuous::EffectSourceType::Resolution { locked_targets }
                            if locked_targets.contains(&object_id)
                    ))
        })
    }

    /// Record that a token instance was created by an effect of a particular
    /// source instance. Both sides use stable identity because the source may
    /// have changed zones before a linked leaves-trigger resolves.
    pub fn add_token_created_with_source_link(
        &mut self,
        source_stable_id: StableId,
        token_stable_id: StableId,
    ) {
        self.object_annotations_mut()
            .token_creation_sources
            .insert(token_stable_id, source_stable_id);
    }

    /// Record the exact source incarnation that created a token instance.
    pub(crate) fn add_token_created_with_source_incarnation(
        &mut self,
        source: ObjectId,
        token_stable_id: StableId,
    ) {
        self.object_annotations_mut()
            .token_creation_source_incarnations
            .insert(token_stable_id, source);
    }

    /// Whether the token instance was created by this exact source
    /// incarnation, when that incarnation was recorded (CR 400.7, 607.2c).
    pub(crate) fn token_created_by_source_incarnation(
        &self,
        source: ObjectId,
        token_stable_id: StableId,
    ) -> bool {
        self.object_annotations
            .token_creation_source_incarnations
            .get(&token_stable_id)
            .is_none_or(|created_by| *created_by == source)
    }

    /// Whether this token instance was created by the specified source
    /// instance.
    pub fn was_token_created_with_source(
        &self,
        source_stable_id: StableId,
        token_stable_id: StableId,
    ) -> bool {
        self.object_annotations
            .token_creation_sources
            .get(&token_stable_id)
            .is_some_and(|created_by| *created_by == source_stable_id)
    }

    /// Record that the source instance `source` put (`removed == false`) or
    /// removed (`removed == true`) counters of `counter_type` on/from the
    /// exact object `object`. The record lasts the whole game.
    pub fn record_counter_source_history(
        &mut self,
        source: StableId,
        object: ObjectId,
        counter_type: crate::object::CounterType,
        removed: bool,
    ) {
        let key = (source, object, counter_type);
        let annotations = &self.object_annotations;
        let known = if removed {
            annotations.counters_removed_by_source.contains(&key)
        } else {
            annotations.counters_put_by_source.contains(&key)
        };
        if known {
            return;
        }
        let annotations = self.object_annotations_mut();
        if removed {
            annotations.counters_removed_by_source.insert(key);
        } else {
            annotations.counters_put_by_source.insert(key);
        }
        self.bump_mutation_revision();
        self.mark_continuous_state_dirty();
    }

    /// Whether the source instance has ever put a counter of this kind on
    /// this exact object ("a land that a mire counter was put onto with this
    /// artifact").
    pub fn source_put_counter_on_object(
        &self,
        source: StableId,
        object: ObjectId,
        counter_type: crate::object::CounterType,
    ) -> bool {
        self.object_annotations
            .counters_put_by_source
            .contains(&(source, object, counter_type))
    }

    /// Whether the source instance has ever removed a counter of this kind
    /// from this exact object.
    pub fn source_removed_counter_from_object(
        &self,
        source: StableId,
        object: ObjectId,
        counter_type: crate::object::CounterType,
    ) -> bool {
        self.object_annotations
            .counters_removed_by_source
            .contains(&(source, object, counter_type))
    }

    /// The stable identity of an instruction's counter source: the live
    /// object, or the resolving context's last-known source when the source
    /// has left its zone (a delayed trigger from a card now in a graveyard).
    pub(crate) fn counter_history_source_identity(
        &self,
        source: ObjectId,
        ctx: &crate::effects::ExecutionContext,
    ) -> Option<StableId> {
        self.object(source)
            .map(|object| object.stable_id)
            .or_else(|| {
                (source == ctx.source)
                    .then(|| ctx.source_snapshot.as_ref().map(|snapshot| snapshot.stable_id))
                    .flatten()
            })
    }

    pub fn exiled_with_source_entries(&self) -> impl Iterator<Item = (&ObjectId, &Vec<ObjectId>)> {
        self.exile_tracking.exiled_with_source.iter()
    }

    pub fn return_exiled_when_source_leaves_ids(&self) -> impl Iterator<Item = &ObjectId> {
        self.exile_tracking.return_exiled_when_source_leaves.iter()
    }

    pub fn replace_exiled_with_source_links(&mut self, links: HashMap<ObjectId, Vec<ObjectId>>) {
        let tracking = self.exile_tracking_mut();
        tracking.exiled_with_source = links;
        tracking.linked_exile_pairs.clear();
        tracking.linked_exile_pair_aliases.clear();
        tracking.linked_exile_pairs_incomplete = true;
    }

    pub fn replace_return_exiled_when_source_leaves(&mut self, sources: HashSet<ObjectId>) {
        self.exile_tracking_mut().return_exiled_when_source_leaves = sources;
    }

    /// `reader` reads the cards exiled with `source` as its own linked pool
    /// (an emblem's "cards exiled with Tibalt").
    pub fn alias_exiled_with_source_links(&mut self, reader: ObjectId, source: ObjectId) {
        if reader != source {
            self.exile_tracking_mut()
                .linked_exile_source_aliases
                .insert(reader, source);
        }
    }

    pub fn transfer_exiled_with_source_links(
        &mut self,
        old_source_id: ObjectId,
        new_source_id: ObjectId,
    ) {
        if old_source_id == new_source_id {
            return;
        }
        // A reader aliased to the entering incarnation keeps reading the
        // links that incarnation's own as-enters transfer carries forward.
        if self
            .exile_tracking
            .linked_exile_source_aliases
            .values()
            .any(|source| *source == old_source_id)
        {
            for source in self.exile_tracking_mut().linked_exile_source_aliases.values_mut() {
                if *source == old_source_id {
                    *source = new_source_id;
                }
            }
        }

        let linked = self
            .exile_tracking_mut()
            .exiled_with_source
            .remove(&old_source_id)
            .unwrap_or_default();
        for exiled_card_id in linked {
            self.add_exiled_with_source_link(new_source_id, exiled_card_id);
        }

        if let Some(return_zones) = self
            .exile_tracking_mut()
            .exiled_with_source_return_zones
            .remove(&old_source_id)
        {
            self.exile_tracking_mut()
                .exiled_with_source_return_zones
                .entry(new_source_id)
                .or_default()
                .extend(return_zones);
        }

        if self
            .exile_tracking_mut()
            .return_exiled_when_source_leaves
            .remove(&old_source_id)
        {
            self.exile_tracking_mut()
                .return_exiled_when_source_leaves
                .insert(new_source_id);
        }
    }

    /// Carry only a captured collection to a source's new incarnation. Older
    /// linked cards retain their old owner and cannot contaminate a new entry.
    pub(crate) fn transfer_captured_exiled_with_source_links(
        &mut self,
        old_source_id: ObjectId,
        new_source_id: ObjectId,
        objects: &[ObjectId],
    ) {
        if old_source_id == new_source_id { return; }
        let selected = objects.iter().copied().collect::<HashSet<_>>();
        let mut return_zones = HashMap::new();
        let transfer_return = {
            let tracking = self.exile_tracking_mut();
            if let Some(links) = tracking.exiled_with_source.get_mut(&old_source_id) {
                links.retain(|id| !selected.contains(id));
            }
            if let Some(zones) = tracking.exiled_with_source_return_zones.get_mut(&old_source_id) {
                for id in &selected {
                    if let Some(zone) = zones.remove(id) { return_zones.insert(*id, zone); }
                }
            }
            let transfer_return = tracking.return_exiled_when_source_leaves.contains(&old_source_id)
                && !return_zones.is_empty();
            if tracking.exiled_with_source.get(&old_source_id).is_some_and(Vec::is_empty) {
                tracking.exiled_with_source.remove(&old_source_id);
                tracking.return_exiled_when_source_leaves.remove(&old_source_id);
            }
            if tracking.exiled_with_source_return_zones.get(&old_source_id).is_some_and(HashMap::is_empty) {
                tracking.exiled_with_source_return_zones.remove(&old_source_id);
            }
            transfer_return
        };
        let mut installed = HashSet::new();
        for &id in objects {
            if installed.insert(id) { self.add_exiled_with_source_link(new_source_id, id); }
        }
        if !return_zones.is_empty() {
            self.exile_tracking_mut().exiled_with_source_return_zones
                .entry(new_source_id).or_default().extend(return_zones);
        }
        if transfer_return {
            self.exile_tracking_mut().return_exiled_when_source_leaves.insert(new_source_id);
        }
    }

    /// Remove an exiled card from all source-link lists.
    pub fn remove_exiled_with_source_link(&mut self, exiled_card_id: ObjectId) {
        let tracking = self.exile_tracking_mut();
        tracking.shuffled_exile_positions.remove(&exiled_card_id);
        tracking.linked_exile_pairs.retain(|_, members| {
            members.retain(|member| *member != exiled_card_id);
            !members.is_empty()
        });
        tracking.exiled_with_source.retain(|_, linked| {
            linked.retain(|id| *id != exiled_card_id);
            !linked.is_empty()
        });
        tracking.exiled_with_source_return_zones.retain(|_, zones| {
            zones.remove(&exiled_card_id);
            !zones.is_empty()
        });
    }

    /// Record the component-card identity for a melded permanent.
    pub fn set_melded_permanent(
        &mut self,
        permanent_id: ObjectId,
        components: Vec<MeldComponentState>,
    ) {
        let Some(stable_id) = self
            .object(permanent_id)
            .map(|permanent| permanent.stable_id)
        else {
            return;
        };
        self.commander_tracking_mut()
            .melded_permanents
            .insert(stable_id, MeldedPermanentState { components });
    }

    /// Get meld metadata for a permanent by its stable ID.
    pub fn melded_permanent(&self, stable_id: StableId) -> Option<&MeldedPermanentState> {
        self.commander_tracking.melded_permanents.get(&stable_id)
    }

    /// Remove and return meld metadata for a permanent by stable ID.
    pub fn take_melded_permanent(&mut self, stable_id: StableId) -> Option<MeldedPermanentState> {
        self.commander_tracking_mut()
            .melded_permanents
            .remove(&stable_id)
    }

    /// Get CR 730 merged-permanent metadata by the permanent's stable identity.
    pub fn merged_permanent(&self, stable_id: StableId) -> Option<&MergedPermanentState> {
        self.commander_tracking.merged_permanents.get(&stable_id)
    }

    /// Remove and return CR 730 merged-permanent metadata.
    pub fn take_merged_permanent(&mut self, stable_id: StableId) -> Option<MergedPermanentState> {
        self.commander_tracking_mut()
            .merged_permanents
            .remove(&stable_id)
    }

    /// Partition a card-only zone replacement across a token merged
    /// permanent (CR 730.3e): card components use the replacement destination,
    /// while token components use the original destination.
    pub(crate) fn prepare_merged_token_card_component_destinations(
        &mut self,
        permanent_id: ObjectId,
        original_destination: Zone,
        replacement_destination: Zone,
    ) {
        let Some(stable_id) = self.object(permanent_id).and_then(|object| {
            (object.kind == crate::object::ObjectKind::Token).then_some(object.stable_id)
        }) else {
            return;
        };
        let Some(merged) = self.merged_permanent(stable_id) else {
            return;
        };
        let destinations = merged
            .components
            .iter()
            .map(|component| {
                if component.object.kind == crate::object::ObjectKind::Card {
                    replacement_destination
                } else {
                    original_destination
                }
            })
            .collect();
        self.commander_tracking_mut()
            .pending_merged_component_destinations
            .insert(stable_id, destinations);
    }

    /// Rebuild the visible characteristics of a merged permanent from its
    /// physical top component plus every component's abilities (CR 730.2a).
    pub(super) fn refresh_merged_permanent_characteristics(&mut self, permanent_id: ObjectId) -> bool {
        let Some(stable_id) = self.object(permanent_id).map(|object| object.stable_id) else {
            return false;
        };
        let Some(state) = self
            .commander_tracking
            .merged_permanents
            .get(&stable_id)
            .cloned()
        else {
            return false;
        };
        let Some(top) = state
            .components
            .first()
            .map(|component| component.object.clone())
        else {
            return false;
        };

        let mut all_abilities = Vec::new();
        let mut all_alternative_casts = Vec::new();
        let mut all_optional_costs = Vec::new();
        let Some(mut all_temporary_grants) = self.object(permanent_id).map(|object| {
            object
                .temporary_static_ability_grants
                .empty_with_allocator()
        }) else {
            return false;
        };
        let mut merged_text = Vec::new();
        let mut merged_labels = Vec::new();
        let mut labels_aligned = true;
        for component in &state.components {
            // Merge in layer 1a only acquires component text. Ward supplied
            // by a face-down overlay belongs to layer 1b of the whole permanent.
            if component.face_down {
                continue;
            }
            all_abilities.extend(component.object.abilities.iter().cloned());
            labels_aligned &=
                component.object.ability_labels.len() == component.object.abilities.len();
            merged_labels.extend(component.object.ability_labels.iter().cloned());
            all_alternative_casts.extend(component.object.alternative_casts.iter().cloned());
            all_optional_costs.extend(component.object.optional_costs.iter().cloned());
            all_temporary_grants.extend_existing(&component.object.temporary_static_ability_grants);
            if !component.object.compiled_card_text.trim().is_empty() {
                merged_text.push(component.object.compiled_card_text.to_string());
            }
        }

        let Some(permanent) = self.object_mut(permanent_id) else {
            return false;
        };
        permanent.kind = top.kind;
        permanent.card = top.card;
        permanent.name = top.name;
        permanent.first_printed_set_name = top.first_printed_set_name;
        permanent.mana_cost = top.mana_cost;
        permanent.color_override = top.color_override;
        permanent.supertypes = top.supertypes;
        permanent.card_types = top.card_types;
        permanent.subtypes = top.subtypes;
        permanent.compiled_card_text = std::sync::Arc::from(merged_text.join("\n"));
        permanent.ability_labels = if labels_aligned {
            merged_labels.into()
        } else {
            Default::default()
        };
        permanent.rules_text_color_identity = top.rules_text_color_identity;
        permanent.other_face = top.other_face;
        permanent.other_face_name = top.other_face_name;
        permanent.linked_face_layout = top.linked_face_layout;
        permanent.base_power = top.base_power;
        permanent.base_toughness = top.base_toughness;
        permanent.base_loyalty = top.base_loyalty;
        permanent.base_defense = top.base_defense;
        permanent.abilities = std::sync::Arc::new(all_abilities);
        permanent.aura_attach_filter = top.aura_attach_filter;
        permanent.bestow_cast_state = top.bestow_cast_state;
        permanent.face_down_cast_state = top.face_down_cast_state;
        permanent.prototype_cast_state = top.prototype_cast_state;
        permanent.alternative_casts = all_alternative_casts.into();
        permanent.optional_costs = all_optional_costs.into();
        permanent.temporary_static_ability_grants = all_temporary_grants;
        true
    }

    /// Capture the front/default characteristics a physical card component
    /// will have after the merged permanent leaves the battlefield (CR 730.3).
    /// Live flips and transforms subsequently update `component.object`, but
    /// never this immutable destination snapshot.
    fn merged_component_destination_object(
        &self,
        object: &Object,
        current_is_secondary_face: bool,
    ) -> Object {
        let mut destination = object.clone();
        // Each component becomes a new object with its printed characteristics
        // (CR 729.3, 400.7): a Clone's copy effect ends (CR 707.2), a
        // face-down card is turned face up (CR 708.9), and prototype/bestow
        // cast characteristics end (CR 718.4, 702.103). Same order as an
        // ordinary battlefield leave.
        destination.end_face_down_cast_overlay();
        destination.end_bestow_cast_overlay();
        destination.end_prototype_cast_overlay();
        destination.end_enters_as_copy_overlay();
        if destination.kind != crate::object::ObjectKind::Card {
            return destination;
        }
        // CR 712.8a: outside the battlefield a transforming DFC has only its
        // front face. Decide by the printed faces rather than transform-count
        // parity, which misses permanents that entered transformed.
        let front_definition = self
            .default_face_definition_for_transform_like_return(&destination)
            .or_else(|| {
                (current_is_secondary_face && destination.name == object.name)
                    .then(|| {
                        self.linked_face_definition_by_name_or_id(
                            destination.other_face_name.as_deref(),
                            destination.other_face,
                        )
                    })
                    .flatten()
            });
        if let Some(front_definition) = front_definition {
            destination.apply_definition_face(&front_definition);
        }
        destination
    }

    /// Merge a mutating creature spell with its legal battlefield target.
    ///
    /// The target remains the same permanent: it does not leave or enter the
    /// battlefield, keeps its counters/controller/tapped state/timestamp, and
    /// gains the abilities of every physical component.  `spell_on_top`
    /// selects the component that supplies the other copiable characteristics.
    pub fn merge_mutating_creature_spell(
        &mut self,
        spell_id: ObjectId,
        target_id: ObjectId,
        spell_on_top: bool,
    ) -> Option<ObjectId> {
        let spell = self.object(spell_id)?.clone();
        let target = self.object(target_id)?.clone();
        if spell.zone != Zone::Stack
            || target.zone != Zone::Battlefield
            || spell.owner != target.owner
            || !self.current_is_creature(target_id)
            || self
                .calculated_subtypes(target_id)
                .contains(&Subtype::Human)
        {
            return None;
        }

        self.merge_object_into_permanent(spell_id,target_id,spell_on_top,false)
    }

    /// Prepare an atomic battlefield merge using the same physical component
    /// model as a mutating spell. The incoming object is hidden from the
    /// battlefield index while ordinary counter/attachment operations finish.
    pub(crate) fn begin_battlefield_merge(&mut self,incoming:ObjectId,host:ObjectId,on_top:bool)->Option<ObjectId>{
        if incoming==host || !self.object(incoming).is_some_and(|o|o.zone==Zone::Battlefield)
            || !self.object(host).is_some_and(|o|o.zone==Zone::Battlefield){return None;}
        self.merge_object_into_permanent(incoming,host,on_top,true)
    }
    pub(crate) fn finish_battlefield_merge(&mut self,incoming:ObjectId){
        self.clear_battlefield_state(incoming);
        self.remove_object(incoming);
    }
    fn merge_object_into_permanent(&mut self,spell_id:ObjectId,target_id:ObjectId,spell_on_top:bool,from_battlefield:bool)->Option<ObjectId>{
        let spell=self.object(spell_id)?.clone();let target=self.object(target_id)?.clone();
        let target_stable_id = target.stable_id;
        let target_face_down = self.is_face_down(target_id);
        let target_flipped = self.is_flipped(target_id);
        let target_destination_object = self.merged_component_destination_object(
            &target,
            target_flipped
                || (target.linked_face_layout == LinkedFaceLayout::TransformLike
                    && self.transform_count(target_id) % 2 == 1),
        );
        let mut state = self
            .commander_tracking
            .merged_permanents
            .get(&target_stable_id)
            .cloned()
            .unwrap_or_else(|| MergedPermanentState {
                components: vec![MergedPermanentComponentState {
                    is_commander: self.is_commander(target_id),
                    object: target.clone(),
                    destination_object: target_destination_object,
                    face_down: target_face_down,
                    flipped: target_flipped,
                }],
            });
        let spell_flipped = self.is_flipped(spell_id);
        let spell_component = MergedPermanentComponentState {
            is_commander: self.is_commander(spell_id),
            object: spell.clone(),
            destination_object: self.merged_component_destination_object(
                &spell,
                spell_flipped
                    || (spell.linked_face_layout == LinkedFaceLayout::TransformLike
                        && self.transform_count(spell_id) % 2 == 1),
            ),
            face_down: self.is_face_down(spell_id),
            flipped: spell_flipped,
        };
        let mut incoming_components=if from_battlefield {
            self.commander_tracking_mut().merged_permanents.remove(&spell.stable_id)
                .map(|group|group.components).unwrap_or_else(||vec![spell_component])
        }else{vec![spell_component]};
        for component in &mut incoming_components {
            // Counter and attachment state belongs to the resulting permanent,
            // never to a later recreated physical component.
            component.object.counters.clear();component.object.attachments.clear();component.object.attached_to=None;
        }
        let incoming_ids=incoming_components.iter().map(|component|component.object.stable_id).collect::<Vec<_>>();
        if spell_on_top{state.components.splice(0..0,incoming_components);}else{state.components.extend(incoming_components);}

        // The existing permanent's flipped status applies to incoming flip
        // components too, regardless of which component is placed on top.
        if target_flipped {
            for component in &mut state.components {
                if component.flipped || !is_flip_card_layout(component.object.linked_face_layout) {
                    continue;
                }
                if let Some(definition) = self.linked_face_definition_by_name_or_id(
                    component.object.other_face_name.as_deref(),
                    component.object.other_face,
                ) {
                    component.object.apply_flipped_face(&definition);
                    component.flipped = true;
                }
            }
        }

        let top_face_down = state.components.first()?.face_down;
        self.commander_tracking_mut()
            .merged_permanents
            .insert(target_stable_id, state);
        self.refresh_merged_permanent_characteristics(target_id);
        // A whole incoming merged group contributes each physical component
        // exactly once. Its old recipient-bound copy effects are not retargeted.
        let order=if spell_on_top{incoming_ids.iter().rev().copied().collect::<Vec<_>>()}else{incoming_ids.clone()};
        for component in order {
            self.effect_store.continuous_effects.add_effect(
                crate::continuous::ContinuousEffect::new(target_id,target.initial_controller,
                    crate::continuous::EffectTarget::Specific(target_id),
                    crate::continuous::Modification::MergeComponent{
                        component,on_top:spell_on_top&&incoming_ids.first()==Some(&component),
                    }).with_source_type(crate::continuous::EffectSourceType::Copy));
        }



        // Merging adopts the top component's status without turning the
        // permanent face up or down (CR 730.2e), so no face-change event is
        // emitted. The merge itself gives the copiable effect a new timestamp.
        let face_status_changed = {
            let flags = self.battlefield_flags_mut();
            if top_face_down {
                flags.face_down.insert(target_id)
            } else {
                let changed = flags.face_down.remove(&target_id);
                flags.manifested.remove(&target_id);
                flags.cloaked.remove(&target_id);
            flags.described_face_down.remove(&target_id);
                changed
            }
        };
        if face_status_changed {
            self.mark_object_changed_and_continuous_state_dirty(target_id);
        }
        self.effect_store
            .continuous_effects
            .record_face_change(target_id);
        if !from_battlefield {
            self.effect_store.continuous_effects.retarget_merged_spell(spell_id,target_id);
        }
        // CR 123.5b: the incoming component's stickers join the merged permanent.
        for component in incoming_ids {self.absorb_component_stickers(component,target_id);}
        if from_battlefield{self.object_store.battlefield.remove_id(spell_id);}else{self.remove_object(spell_id);}
        self.mark_continuous_state_dirty();
        Some(target_id)
    }

    /// Record the destination objects created by a zone change.
    pub fn record_zone_change_results(&mut self, source_id: ObjectId, result_ids: Vec<ObjectId>) {
        self.object_store.zone_change_result_objects
            .insert(source_id, result_ids);
    }

    /// Every destination object one recorded zone change produced; a melded
    /// permanent's departure produces one per component card (CR 713.8c).
    pub fn zone_change_result_ids(&self, source_id: ObjectId) -> &[ObjectId] {
        self.zone_change_result_objects
            .get(&source_id)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// Return the live object for a prior object id after a zone change, if known.
    pub fn current_object_id_after_zone_change(&self, source_id: ObjectId) -> Option<ObjectId> {
        let mut current = source_id;
        let mut seen = HashSet::new();
        loop {
            if self.objects.contains_key(&current) {
                return Some(current);
            }
            if !seen.insert(current) {
                return None;
            }
            current = self
                .zone_change_result_objects
                .get(&current)
                .and_then(|result_ids| result_ids.first().copied())?;
        }
    }

    /// Take the destination objects created by a zone change.
    pub fn take_zone_change_results(&mut self, source_id: ObjectId) -> Vec<ObjectId> {
        self.object_store.zone_change_result_objects
            .remove(&source_id)
            .unwrap_or_default()
    }

    /// Create a linked exile group and return its generated group ID.
    pub fn create_linked_exile_group(
        &mut self,
        mut stable_ids: Vec<StableId>,
        return_zone: Zone,
        return_under_owner_control: bool,
    ) -> u64 {
        // Keep stable order while de-duplicating.
        stable_ids.dedup();

        let tracking = self.exile_tracking_mut();
        tracking.next_linked_exile_group_id = tracking.next_linked_exile_group_id.saturating_add(1);
        let group_id = tracking.next_linked_exile_group_id;
        tracking.linked_exile_groups.insert(
            group_id,
            LinkedExileGroup {
                stable_ids,
                return_zone,
                return_under_owner_control,
            },
        );
        group_id
    }

    /// Take (and clear) a linked exile group.
    pub fn take_linked_exile_group(&mut self, group_id: u64) -> Option<LinkedExileGroup> {
        self.exile_tracking_mut()
            .linked_exile_groups
            .remove(&group_id)
    }

    /// Queue a trigger event to be processed by the game loop.
    /// Use this when effects need to emit events that should generate triggers.
    ///
    /// `parent` is the causal provenance node for this emitted event. If the
    /// event already has a valid provenance, it is preserved.
    fn projected_turn_event_snapshots(
        &self,
        event: &crate::triggers::TriggerEvent,
    ) -> (
        Option<crate::snapshot::ObjectSnapshot>,
        Option<crate::snapshot::ObjectSnapshot>,
    ) {
        // Object and source can refer to the same raw object. Reuse only
        // a fresh raw capture, never an event's historical or layered frame.
        let mut raw_id = None;
        let mut raw_object = |id| {
            let obj = self.object(id)?;
            raw_id = Some(id);
            Some(crate::snapshot::ObjectSnapshot::from_object(obj, self))
        };
        let object_snapshot = event
            .downcast::<crate::events::zones::ZoneChangeEvent>()
            .filter(|zone_change| zone_change.to == Zone::Battlefield)
            .and_then(|zone_change| {
                zone_change
                    .destination_snapshots
                    .first()
                    .cloned()
                    .or_else(|| {
                        zone_change.objects.first().copied().and_then(&mut raw_object)
                    })
            })
            .or_else(|| event.snapshot().cloned())
            .or_else(|| {
                // Attack-history characteristics are fixed after attackers
                // are declared, including static bonuses for attacking.
                // Raw object P/T omits those layer-7 modifications.
                event
                    .downcast::<crate::events::combat::CreatureAttackedEvent>()
                    .and_then(|attack| self.object(attack.attacker))
                    .and_then(|object| {
                        crate::snapshot::ObjectSnapshot::capture_for_execution(object, self)
                    })
            })
            .or_else(|| {
                event.object_id().and_then(&mut raw_object)
            });
        let source_snapshot = event.source_snapshot().cloned().or_else(|| {
            event.inner().source_object().and_then(|id| {
                if raw_id == Some(id) {
                    object_snapshot.clone()
                } else {
                    self.object(id)
                        .map(|obj| crate::snapshot::ObjectSnapshot::from_object(obj, self))
                }
            })
        });
        (object_snapshot, source_snapshot)
    }

    /// Execute state construction through ordinary mutation/replacement owners
    /// while suppressing action history and trigger publication. Local receipt
    /// journals still serve child programs; enclosing journals/queues are kept
    /// outside the scope. The caller owns world rollback and pending choices.
    pub fn with_suppressed_action_observations<T>(
        &mut self,
        body: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let previous = self.effect_store.action_observations_suppressed;
        let events = std::mem::take(&mut self.effect_store.pending_trigger_events);
        let entries = std::mem::take(&mut self.effect_store.pending_trigger_entries);
        let choices = std::mem::take(&mut self.effect_store.pending_trigger_class_choices);
        let reflexive = std::mem::take(&mut self.effect_store.pending_reflexive_triggers);
        let observers = std::mem::take(&mut self.effect_store.action_observation_records);
        let original_observers =
            std::mem::take(&mut self.effect_store.retained_original_observation_scopes);
        let results = std::mem::take(&mut self.effect_store.instruction_result_records);
        let matched = std::mem::take(&mut self.effect_store.matched_outcome_events);
        self.effect_store.action_observations_suppressed = true;
        let result = body(self);
        self.effect_store.action_observations_suppressed = previous;
        self.effect_store.pending_trigger_events = events;
        self.effect_store.pending_trigger_entries = entries;
        self.effect_store.pending_trigger_class_choices = choices;
        self.effect_store.pending_reflexive_triggers = reflexive;
        self.effect_store.action_observation_records = observers;
        self.effect_store.retained_original_observation_scopes = original_observers;
        self.effect_store.instruction_result_records = results;
        self.effect_store.matched_outcome_events = matched;
        result
    }

    pub(crate) fn action_observations_suppressed(&self) -> bool {
        self.effect_store.action_observations_suppressed
    }

    pub(crate) fn retain_action_observation(&mut self, event: &crate::triggers::TriggerEvent) {
        if self.effect_store.action_observation_records.is_empty() {
            return;
        }
        for observations in &mut self.effect_store.action_observation_records {
            if let Some(previous) = observations
                .iter_mut()
                .find(|previous| previous.occurrence_key() == event.occurrence_key())
            {
                *previous = if previous.completed_action_provenance().is_some() {
                    event.with_completed_action_receipt(previous)
                } else {
                    event.clone()
                };
            } else {
                observations.push_back(event.clone());
            }
        }
    }

    // History publication below owns its own invalidation through
    // invalidate_continuous_history_modifiers. Recording the same receipt in
    // both histories must not invalidate a board that cannot read history.
    // Any unrelated pending turn-store write keeps its own cursor.
    pub(crate) fn history_for_publication(&mut self) -> &mut crate::turn_history::TurnHistory {
        &mut self.turn_store.get_mut_for_derived_update().turn_history
    }

    pub(crate) fn stage_turn_history_event(&mut self, incoming: &crate::triggers::TriggerEvent) {
        let incoming = self.event_with_retained_trigger_capture(incoming);
        let incoming = &incoming;
        if incoming.ordinary_triggers_captured() || incoming.delayed_triggers_captured() {
            self.retain_trigger_capture_receipt(incoming);
        }
        if self.action_observations_suppressed() {
            self.retain_action_observation(incoming);
            return;
        }
        // An older alias cannot replace an archived completion's frozen payload.
        let event = self
            .turn_store
            .action_history
            .occurrence_records(incoming.occurrence_key())
            .find(|record| record.event.completed_action_provenance().is_some())
            .map(|record| incoming.with_completed_action_receipt(&record.event))
            .unwrap_or_else(|| incoming.clone());
        self.retain_action_observation(&event);
        if event.completed_action_provenance().is_some() {
            // A completed receipt freezes both snapshots (including their
            // absence). Only a raw first observation can accept a projection.
            let key = event.occurrence_key();
            let previous = self.turn_store.turn_history.event_records
                .occurrence_records(key).next()
                .or_else(|| self.turn_store.action_history.occurrence_records(key).next());
            let (object_snapshot, source_snapshot) = if previous.is_some_and(|record| {
                record.event.completed_action_provenance().is_none()
            }) {
                self.projected_turn_event_snapshots(&event)
            } else {
                (None, None)
            };
            let record = self
                .history_for_publication()
                .refresh_completed_action_record(
                    &event,
                    object_snapshot.clone(),
                    source_snapshot.clone(),
                )
                .or_else(|| {
                    self.turn_store.get_mut_for_derived_update()
                        .action_history
                        .refresh_completed_action_record(&event, object_snapshot, source_snapshot)
                });
            if let Some(record) = record {
                // Both views share one immutable receipt; replacing it retains
                // chronology and never appends a past action into the new turn.
                self.turn_store.get_mut_for_derived_update().action_history.replace_shared(record);
                if event.kind() != crate::events::EventKind::CharacteristicGained {
                    self.invalidate_continuous_history_modifiers();
                }
                return;
            }
        }
        // Captured or archived occurrences have already been counted. This
        // applies even after turn rollover clears the local alias map/history.
        if event.triggers_captured()
            || self
                .effect_store
                .matched_outcome_events
                .contains_key(&event.occurrence_key())
            || self
                .turn_store
                .action_history
                .contains_occurrence(event.occurrence_key())
        {
            return;
        }
        let (object_snapshot, source_snapshot) = self.projected_turn_event_snapshots(&event);
        self.history_for_publication()
            .stage_event(&event, object_snapshot, source_snapshot);
        // See `record_turn_history_event`: a gained characteristic reports the
        // continuous state, it does not change it.
        if event.kind() != crate::events::EventKind::CharacteristicGained {
            self.invalidate_continuous_history_modifiers();
        }
    }

    pub(crate) fn record_turn_history_event(&mut self, event: &crate::triggers::TriggerEvent) {
        if self.action_observations_suppressed()
            || event.triggers_captured()
            || self
                .turn_store
                .turn_history
                .event_records
                .contains_occurrence(event.occurrence_key())
            || self
                .turn_store
                .action_history
                .contains_occurrence(event.occurrence_key())
        {
            return;
        }
        if let Some(mutated) = event.downcast::<crate::events::other::MutatedEvent>() {
            self.mark_mutated(mutated.permanent);
        }
        if let Some(spell_cast) = event.downcast::<crate::events::spells::SpellCastEvent>() {
            let name = spell_cast.snapshot.as_ref().map(|snapshot| snapshot.name.to_string())
                .or_else(|| self.object(spell_cast.spell).map(|object| object.name.to_string()));
            let is_creature_spell = match spell_cast.snapshot.as_ref() {
                Some(snapshot) => snapshot.card_types.contains(&crate::types::CardType::Creature),
                None => self
                    .object(spell_cast.spell)
                    .is_some_and(|object| object.card_types.iter().any(|kind| *kind == crate::types::CardType::Creature)),
            };
            if let Some(player) = self.player_mut(spell_cast.caster) {
                player.spells_cast_this_game = player.spells_cast_this_game.saturating_add(1);
                if let Some(name) = name {
                    player.spell_cast_names_this_game.insert(spell_cast.spell, name);
                }
                if is_creature_spell {
                    player.creature_spells_cast_this_game =
                        player.creature_spells_cast_this_game.saturating_add(1);
                }
            }
        }
        if let Some(cycle) = event.downcast::<crate::events::KeywordActionEvent>()
            && cycle.action == crate::events::KeywordActionKind::Cycle
            && let Some(name) = self.object(cycle.source).map(|object| object.name.to_string()).or_else(|| {
                event.lookback_source_snapshots().iter()
                    .find(|snapshot| snapshot.object_id == cycle.source)
                    .map(|snapshot| snapshot.name.clone())
            })
            && let Some(player) = self.player_mut(cycle.player)
        {
            let count = player.cycled_card_names_this_game.entry(name).or_insert(0);
            *count = count.saturating_add(1);
        }
        if let Some(attacked) = event.downcast::<crate::events::combat::CreatureAttackedEvent>()
            && let Some(stable_id) = self
                .object(attacked.attacker)
                .map(|object| object.stable_id)
        {
            self.turn_store.get_mut_for_derived_update()
                .creature_last_attacked_turn
                .insert(stable_id, self.turn.turn_number);
        }
        if let Some(damage) = event.downcast::<crate::events::DamageEvent>()
            && damage.is_combat
            && damage.amount > 0
            && let crate::events::DamageTarget::Player(player) = damage.target
        {
            self.turn_store.get_mut_for_derived_update()
                .player_last_dealt_combat_damage_turn
                .insert(player, self.turn.turn_number);
        }
        if let Some(blocked) = event.downcast::<crate::events::combat::CreatureBlockedEvent>()
            && let Some(stable_id) = self.object(blocked.blocker).map(|object| object.stable_id)
        {
            self.turn_store.get_mut_for_derived_update()
                .creature_last_blocked_turn
                .insert(stable_id, self.turn.turn_number);
        }
        let became_blocked = event
            .downcast::<crate::events::combat::CreatureBecameBlockedEvent>()
            .map(|blocked| blocked.attacker)
            .or_else(|| {
                event
                    .downcast::<crate::events::combat::CreatureBlockedEvent>()
                    .map(|blocked| blocked.attacker)
            });
        if let Some(attacker) = became_blocked
            && let Some(stable_id) = self.object(attacker).map(|object| object.stable_id)
        {
            self.turn_store.get_mut_for_derived_update()
                .creature_last_became_blocked_turn
                .insert(stable_id, self.turn.turn_number);
        }
        let (object_snapshot, source_snapshot) = self.projected_turn_event_snapshots(event);
        if let Some(attacker) = became_blocked
            && let Some((_, store)) = self.other_turn_for_attacker_mut(attacker)
        {
            // A later effect in the attacker's combat can ask who blocked it.
            // Record the occurrence there without queuing its triggers twice.
            store.turn_history.record_event(event, object_snapshot.clone(), source_snapshot.clone());
        }
        self.history_for_publication()
            .record_event(event, object_snapshot, source_snapshot);
        // A gained characteristic is published from a completed refresh: it
        // reports what the continuous state already is. Invalidating that
        // state for each one forced a full refresh per gained subtype, and a
        // land that becomes a creature "with all creature types" gains a few
        // hundred of them in one instruction.
        if event.kind() != crate::events::EventKind::CharacteristicGained {
            self.invalidate_continuous_history_modifiers();
        }
        let Some(record) = self.turn_store.turn_history.event_records.last_shared() else {
            return;
        };
        self.turn_store.get_mut_for_derived_update().action_history.push_shared(record);
    }

    /// Read only proof for this exact occurrence from the current branch's
    /// immutable receipts. An equal-looking later event is a distinct action.
    pub(crate) fn event_with_retained_trigger_capture(
        &self,
        event: &crate::triggers::TriggerEvent,
    ) -> crate::triggers::TriggerEvent {
        let mut event = event.clone();
        if event.triggers_captured() {
            return event;
        }
        if let Some(receipt) = self
            .effect_store
            .matched_outcome_events
            .get(&event.occurrence_key())
        {
            event = event.with_retained_trigger_capture(receipt);
            if event.triggers_captured() {
                return event;
            }
        }
        // Any other occurrence leaves the event as it is: visit only this
        // occurrence's records, in `retained_action_observations` order.
        let key = event.occurrence_key();
        let receipts = self
            .turn_store
            .turn_history
            .projected_occurrence_records(key)
            .chain(self.turn_store.action_history.occurrence_records(key))
            .map(|record| &record.event);
        for receipt in receipts {
            event = event.with_retained_trigger_capture(receipt);
            if event.triggers_captured() {
                break;
            }
        }
        event
    }

    pub(crate) fn event_is_pending_for_trigger_matching(
        &self,
        event: &crate::triggers::TriggerEvent,
    ) -> bool {
        self.effect_store
            .pending_trigger_events
            .iter()
            .any(|pending| pending.ptr_eq(event))
    }

    /// Only an actual matching owner publishes observer proof. Retain metadata
    /// on the physical receipt without changing history counts or chronology.
    pub(crate) fn retain_trigger_capture_receipt(
        &mut self,
        incoming: &crate::triggers::TriggerEvent,
    ) {
        if self.action_observations_suppressed() {
            return;
        }
        let event = self.event_with_retained_trigger_capture(incoming);
        let store = self.turn_store.get_mut_for_derived_update();
        if !store.turn_history.retain_trigger_capture_receipt(&event, &mut store.action_history) {
            let (object_snapshot, source_snapshot) = self.projected_turn_event_snapshots(&event);
            self.history_for_publication()
                .stage_event(&event, object_snapshot, source_snapshot);
        }
        for observations in &mut self.effect_store.action_observation_records {
            for previous in observations
                .iter_mut()
                .filter(|previous| previous.ptr_eq(&event))
            {
                previous.inherit_trigger_capture(&event);
            }
        }
        if self.effect_store.per_event_trigger_matching {
            self.effect_store
                .matched_outcome_events
                .insert(event.occurrence_key(), event);
        }
    }

    /// Shared history write for native activation completion and notification
    /// publication. Callers retain their existing earlier/later boundaries.
    pub(crate) fn record_land_mana_activation(
        &mut self,
        source: ObjectId,
        activator: PlayerId,
        snapshot: Option<&ObjectSnapshot>,
    ) {
        let is_land = self
            .object(source)
            .map(|object| object.is_land())
            .or_else(|| snapshot.map(|snapshot| snapshot.is_land()))
            .unwrap_or(false);
        if is_land {
            self.turn_store
                .turn_history
                .players_tapped_land_for_mana_this_turn
                .insert(activator);
        }
    }

    /// Allocate one activation notification occurrence from an already bound
    /// payload. Its caller owns queueing and immediate-mana trigger timing.
    pub(crate) fn complete_activation_notification(
        &mut self,
        activation: crate::events::AbilityActivatedEvent,
    ) -> crate::effects::CompletedEffectOutputs {
        if activation.is_mana_ability {
            self.record_land_mana_activation(
                activation.source,
                activation.activator,
                activation.snapshot.as_ref(),
            );
        }
        let provenance = self
            .provenance_graph_mut()
            .alloc_root_event(crate::events::EventKind::AbilityActivated);
        let event = crate::triggers::TriggerEvent::new_with_provenance(activation, provenance);
        crate::effects::CompletedEffectOutputs::aggregate_only(
            crate::effect::EffectOutcome::resolved().with_event(event),
        )
    }

    /// Exact departure evidence survives turn cleanup through the existing
    /// physical event archive. Never follow another stable-card incarnation.
    pub(crate) fn source_departure_snapshot(&self, source: ObjectId) -> Option<&ObjectSnapshot> {
        self.turn_store
            .turn_history
            .source_departure_snapshot(source)
            .or_else(|| {
                self.turn_store
                    .action_history
                    .iter()
                    .rev()
                    .find_map(|record| record.event.source_departure_snapshot(source))
            })
    }

    /// As above, with physical phasing receipts admitted explicitly.
    pub(crate) fn source_last_known_snapshot(&self, source: ObjectId) -> Option<&ObjectSnapshot> {
        self.turn_store
            .turn_history
            .source_last_known_snapshot(source)
            .or_else(|| {
                self.turn_store
                    .action_history
                    .iter()
                    .rev()
                    .find_map(|record| record.event.source_last_known_snapshot(source))
            })
    }

    /// Historical characteristics for an execution source. None means that
    /// current characteristics are authoritative (or no exact evidence exists).
    /// This does not resolve an object for a physical action.
    pub(crate) fn source_characteristic_lki_snapshot<'a>(
        &'a self,
        source: ObjectId,
        retained: Option<&'a ObjectSnapshot>,
    ) -> Option<&'a ObjectSnapshot> {
        if self.is_phased_out(source) {
            return self
                .source_last_known_snapshot(source)
                .or_else(|| retained.filter(|snapshot| snapshot.object_id == source));
        }
        if let Some(current) = self.object(source) {
            // Preserve a caller's explicit old-incarnation binding, while
            // preferring its actual departure over an earlier announcement.
            let previous = retained.filter(|snapshot| {
                snapshot.stable_id == current.stable_id
                    && (snapshot.object_id != current.id || snapshot.zone != current.zone)
            })?;
            return self
                .source_departure_snapshot(previous.object_id)
                .or(Some(previous));
        }
        self.source_departure_snapshot(source)
            .or_else(|| retained.filter(|snapshot| snapshot.object_id == source))
    }

    /// Current projections and retained full-game observations are the receipt
    /// authority, including aliases created before a later turn boundary.
    pub(crate) fn retained_action_observations(
        &self,
    ) -> impl Iterator<Item = &crate::triggers::TriggerEvent> {
        self.turn_store
            .turn_history
            .projected_records()
            .chain(self.turn_store.action_history.iter())
            .map(|record| &record.event)
    }

    /// CR 406.4: an uninspected card ID identifies its exile pile, not a
    /// selectable physical member. Exact arrival receipts keep successive
    /// exiles by the same source separate, including across turn boundaries.
    pub(crate) fn randomize_uninspected_exile_choices(
        &self, chooser: PlayerId, selected: Vec<ObjectId>, eligible: &[ObjectId],
    ) -> Vec<ObjectId> {
        let blind = |id| {
            self.object(id).is_some_and(|object| object.zone == Zone::Exile)
                && self.is_face_down(id)
                && !self.can_player_look_at_face_down_exiled_card(id, chooser)
        };
        if !selected.iter().any(|&id| blind(id)) {
            return selected;
        }
        #[derive(PartialEq)]
        enum Pile {
            Shuffled(ObjectId),
            Arrival(crate::provenance::ProvNodeId, crate::events::EventCause),
            Single(ObjectId),
        }
        let pile = |id| {
            if let Some(&(group, _)) = self.exile_tracking.shuffled_exile_positions.get(&id) {
                return Pile::Shuffled(group);
            }
            self.retained_action_observations()
                .chain(self.effect_store.pending_trigger_events.iter())
                .find_map(|event| {
                    let movement = event.downcast::<crate::events::zones::ZoneChangeEvent>()?;
                    (movement.to == Zone::Exile && movement.result_objects.contains(&id)).then(|| {
                        Pile::Arrival(event.simultaneous_batch().unwrap_or(event.provenance()), movement.cause.clone())
                    })
                })
                .unwrap_or(Pile::Single(id))
        };
        // Fix specific choices before sampling any blind choices from the same pile.
        let exact: Vec<_> = selected.iter().copied().filter(|&id| !blind(id)).collect();
        let mut result = Vec::with_capacity(selected.len());
        for id in selected {
            if exact.contains(&id) {
                if !result.contains(&id) {
                    result.push(id);
                }
                continue;
            }
            let group = pile(id);
            let mut members: Vec<_> = eligible.iter().copied().filter(|candidate| {
                !result.contains(candidate) && !exact.contains(candidate)
                    && self.is_face_down(*candidate)
                    && self.object(*candidate).is_some_and(|object| object.zone == Zone::Exile)
                    && pile(*candidate) == group
            }).collect();
            if members.len() > 1 {
                self.shuffle_slice(&mut members);
            }
            if let Some(&member) = members.first() {
                result.push(member);
            }
        }
        result
    }

    /// Freeze public milling characteristics at the outer instruction boundary,
    /// after all players' prepared moves commit. Later instructions never update
    /// the already completed batch, and exact IDs cannot follow a new incarnation.
    pub(crate) fn finalize_milling_event_snapshots(&mut self) {
        let Some(batch) = self
            .auxiliary_tracking
            .simultaneous_action_scope
            .and_then(|scope| scope.batch)
        else {
            return;
        };
        let updates: Vec<_> = self
            .effect_store
            .pending_trigger_events
            .iter()
            .enumerate()
            .filter(|(_, event)| event.simultaneous_batch() == Some(batch))
            .filter_map(|(index, event)| {
                let mut milled = event.downcast::<crate::events::CardMilledEvent>()?.clone();
                // Absence denotes a hidden destination; never reveal it here.
                let previous = milled.snapshot.as_ref()?;
                if let Some(object) = self
                    .object(milled.card)
                    .filter(|object| object.zone == previous.zone)
                    && !self.is_face_down(object.id)
                {
                    milled.snapshot = ObjectSnapshot::capture_for_execution(object, self);
                }
                Some((index, event.with_inner_event(milled)))
            })
            .collect();
        for (index, event) in updates {
            self.effect_store.pending_trigger_events[index] = event;
        }
    }

    /// Freeze actual entry characteristics at the completed original-operation
    /// boundary. Both reported and queued events use this owner. Simultaneous
    /// callers supply the entire batch after timestamps, before added programs.
    pub fn freeze_completed_entry_events<'a>(
        &mut self,
        events: impl IntoIterator<Item = &'a mut crate::triggers::TriggerEvent>,
    ) -> Result<(), crate::effects::ExecutionError> {
        if self.effect_store.trigger_matching_holds > 0
            || self.auxiliary_tracking.simultaneous_action_scope.is_some()
        {
            return Ok(());
        }
        let mut reported = events.into_iter().collect::<Vec<_>>();
        let mut pending = std::mem::take(&mut self.effect_store.pending_trigger_events);
        let result = (|| {
            let mut all = reported
                .iter_mut()
                .map(|event| &mut **event)
                .chain(pending.iter_mut())
                .collect::<Vec<_>>();
            let retained = self
                .retained_action_observations()
                .filter(|receipt| receipt.completed_action_provenance().is_some())
                .map(|receipt| receipt.occurrence_key())
                .collect::<std::collections::HashSet<_>>();
            let entries = all
                .iter()
                .enumerate()
                .filter_map(|(index, event)| {
                    let entry = event.downcast::<crate::events::EnterBattlefieldEvent>()?;
                    // Unobserved departures still need their own retained original
                    // boundary; do not follow a returned card or invent its arrival.
                    (entry.completed_snapshot.is_some()
                        || event.completed_action_provenance().is_some()
                        || retained.contains(&event.occurrence_key())
                        || self
                            .object(entry.object)
                            .is_some_and(|object| object.zone == Zone::Battlefield))
                    .then_some(index)
                })
                .collect::<Vec<_>>();
            if entries.is_empty() {
                return Ok(());
            }
            let completions = entries
                .iter()
                .map(|&index| {
                    let event = &*all[index];
                    let parent = self
                        .provenance_graph()
                        .node(event.provenance())
                        .map(|_| event.provenance());
                    (event.clone(), parent)
                })
                .collect();
            let completed =
                crate::effects::observe_action_completions_retaining_groups(self, completions)?;
            let destinations = completed
                .iter()
                .filter_map(|event| event.snapshot().cloned())
                .collect::<Vec<_>>();
            let emerge_receipts = completed
                .iter()
                .filter_map(|event| {
                    let entry = event.downcast::<crate::events::EnterBattlefieldEvent>()?;
                    entry
                        .emerge_sacrifice
                        .clone()
                        .map(|receipt| (entry.object, receipt))
                })
                .collect::<std::collections::HashMap<_, _>>();
            for (index, event) in entries.into_iter().zip(completed) {
                *all[index] = event;
            }
            // Preserve origin LKI and attach the same exact destination receipt
            // to zone notifications, including reported and queued token events.
            for event in &mut all {
                let Some(zone) = event.downcast::<crate::events::ZoneChangeEvent>() else {
                    continue;
                };
                if zone.to != Zone::Battlefield {
                    continue;
                }
                let mut zone = zone.clone();
                for snapshot in &destinations {
                    if zone.destination_objects().contains(&snapshot.object_id)
                        && zone.destination_snapshot(snapshot.object_id).is_none()
                    {
                        zone.destination_snapshots.push(snapshot.clone());
                    }
                }
                if zone.from == Zone::Stack {
                    for destination in zone.destination_objects().to_vec() {
                        if let Some(receipt) = emerge_receipts.get(&destination) {
                            zone.destination_emerge_sacrifices
                                .insert(destination, receipt.clone());
                        }
                    }
                }
                **event = event.with_inner_event(zone);
                self.stage_turn_history_event(event);
            }
            Ok(())
        })();
        self.effect_store.pending_trigger_events = pending;
        result
    }

    pub fn queue_trigger_event(
        &mut self,
        parent: ProvNodeId,
        mut event: crate::triggers::TriggerEvent,
    ) {
        use crate::events::DamageEvent;
        use crate::events::DamageTarget;
        use crate::events::permanents::SacrificeEvent;
        use crate::events::zones::ZoneChangeEvent;

        if let Some(draw) = event.downcast::<crate::events::CardsDrawnEvent>()
            && draw.snapshots.is_empty()
        {
            let snapshots = draw
                .cards
                .iter()
                .filter_map(|id| crate::snapshot::ObjectSnapshot::from_object_id(self, *id))
                .collect();
            event = event.with_inner_event(draw.clone().with_snapshots(snapshots));
        }
        if let Some(targeted) = event.downcast::<crate::events::BecomesTargetedEvent>() {
            event = event.with_inner_event(targeted.clone().with_participant_snapshots(self));
        }
        // CR 700.11: whether a permanent card was put into a graveyard depends
        // on the card as it exists there (an Adventure or a manifested instant
        // differs from its origin LKI). The same applies to mana values
        // noted in exile when a face-down permanent leaves the battlefield.
        if let Some(zone_change) = event.downcast::<ZoneChangeEvent>()
            && matches!(zone_change.to, Zone::Graveyard | Zone::Exile)
            && zone_change.from != zone_change.to
            && zone_change.destination_snapshots.is_empty()
            && !zone_change.result_objects.is_empty()
        {
            let snapshots: Vec<_> = zone_change
                .result_objects
                .iter()
                .filter_map(|id| {
                    self.object(*id)
                        .filter(|object| object.zone == zone_change.to)
                        .map(|object| crate::snapshot::ObjectSnapshot::from_object(object, self))
                })
                .collect();
            if !snapshots.is_empty() {
                let mut zone_change = zone_change.clone();
                zone_change.destination_snapshots = snapshots;
                event = event.with_inner_event(zone_change);
            }
        }
        if let Some(damage) = event.downcast::<DamageEvent>()
            && let DamageTarget::Object(object_id) = damage.target
            && let Some(obj) = self.object(object_id)
            && obj.zone == Zone::Battlefield
        {
            self.record_ui_battlefield_transition(
                UiBattlefieldTransitionKind::Damaged,
                obj.stable_id,
            );
        }

        if let Some(sacrifice) = event.downcast::<SacrificeEvent>() {
            let stable_id = sacrifice
                .snapshot
                .as_ref()
                .map(|snapshot| snapshot.stable_id)
                .or_else(|| self.object(sacrifice.permanent).map(|obj| obj.stable_id));
            if let Some(stable_id) = stable_id {
                self.record_ui_battlefield_transition(
                    UiBattlefieldTransitionKind::Sacrificed,
                    stable_id,
                );
            }
        }

        if let Some(zone_change) = event.downcast::<ZoneChangeEvent>()
            && zone_change.from == Zone::Battlefield
            && zone_change.to == Zone::Exile
        {
            let stable_id = zone_change
                .snapshot
                .as_ref()
                .map(|snapshot| snapshot.stable_id)
                .or_else(|| {
                    zone_change
                        .objects
                        .first()
                        .and_then(|object_id| self.object(*object_id))
                        .map(|obj| obj.stable_id)
                });
            if let Some(stable_id) = stable_id {
                self.record_ui_battlefield_transition(
                    UiBattlefieldTransitionKind::Exiled,
                    stable_id,
                );
            }
        }

        if let Some(mana_added) = event.downcast::<crate::events::ManaAddedEvent>()
            && !mana_added.mana.is_empty()
        {
            let player = mana_added.player;
            let count = i64::try_from(mana_added.mana_amount()).unwrap_or(i64::MAX);
            let pattern: String = mana_added
                .mana
                .iter()
                .map(|symbol| {
                    format!(
                        "{{{}}}",
                        match symbol {
                            crate::mana::ManaSymbol::White => "W".to_string(),
                            crate::mana::ManaSymbol::Blue => "U".to_string(),
                            crate::mana::ManaSymbol::Black => "B".to_string(),
                            crate::mana::ManaSymbol::Red => "R".to_string(),
                            crate::mana::ManaSymbol::Green => "G".to_string(),
                            crate::mana::ManaSymbol::Colorless => "C".to_string(),
                            crate::mana::ManaSymbol::Snow => "S".to_string(),
                            crate::mana::ManaSymbol::X => "X".to_string(),
                            crate::mana::ManaSymbol::Generic(n) => n.to_string(),
                            crate::mana::ManaSymbol::Life(_) => "P".to_string(),
                        }
                    )
                })
                .collect();
            // A counted (multiplied) production names its pattern once.
            let text = if mana_added.mana_multiplier > 1 {
                format!("{pattern} x{}", mana_added.mana_multiplier)
            } else {
                pattern
            };
            let stable_ids = self
                .object(mana_added.source)
                .map(|obj| vec![obj.stable_id])
                .unwrap_or_default();
            self.record_ui_effect_event(
                "mana_added",
                Some(player),
                None,
                stable_ids,
                Some(count),
                Some(text),
            );
        }

        let initial_provenance = event.provenance();
        if initial_provenance == ProvNodeId::default()
            || self.provenance_graph().node(initial_provenance).is_none()
        {
            let event_provenance = if parent == ProvNodeId::default()
                || self.provenance_graph().node(parent).is_none()
            {
                self.provenance_graph_mut().alloc_root_event(event.kind())
            } else {
                self.alloc_child_event_provenance(parent, event.kind())
            };
            event.set_provenance(event_provenance);
        }

        let queued = self
            .provenance_graph_mut()
            .alloc_child(event.provenance(), ProvenanceNodeKind::TriggerQueued);
        // Queueing is a scheduling observation. A completed action already has
        // its own immutable causal row; do not replace it with the queue node.
        if event.completed_action_provenance().is_none() {
            event.set_provenance(queued);
        }
        // CR 603.2c: zone changes performed together (one instruction's
        // objects, one state-based-action check) are one simultaneous event.
        if event.simultaneous_batch().is_none()
            && event.kind() == crate::events::EventKind::ZoneChange
            && let Some(batch) = self.simultaneous_action_batch()
        {
            event = event.with_simultaneous_batch(batch);
        }
        // Completed receipts keep their original provenance when queued.
        // Removing their staged row here would leave only the archive copy;
        // refreshing that archive cannot restore the current turn's history.
        if event.completed_action_provenance().is_none() {
            self.history_for_publication().remove_staged_event(initial_provenance);
        }
        self.stage_turn_history_event(&event);
        if !self.effect_store.instruction_result_records.is_empty() {
            let facts = crate::effects::outcome_recording::event_facts(self, &event);
            if let Some(record) = self.effect_store.instruction_result_records.last_mut() {
                record.extend(facts);
            }
        }
        if let Err(error)=crate::effects::capture_hand_reveal_window(self,&event) {
            self.record_token_resource_failure(&error);
        }
        self.effect_store.pending_trigger_events.push_back(event);
    }

    /// Drop the not-yet-matched "becomes the target" events a stack object
    /// reported for targets it no longer has.
    ///
    /// A copy reports its original targets as it is created, but when new
    /// targets are chosen for it as part of creating it, only the targets it
    /// ends up with ever became its targets (CR 707.10c, 115.7).
    pub(crate) fn drop_pending_stale_becomes_targeted_events(
        &mut self,
        source: ObjectId,
        by_ability: bool,
        stack_ability: Option<ObjectId>,
        final_targets: &[crate::game_state::Target],
    ) {
        use crate::events::spells::BecomesTargetedEvent;

        let mut dropped = Vec::new();
        self.effect_store.pending_trigger_events.retain(|event| {
            let stale = event
                .downcast::<BecomesTargetedEvent>()
                .is_some_and(|targeted| {
                    targeted.source == source
                        && targeted.by_ability == by_ability
                        && targeted.stack_ability == stack_ability
                        && !final_targets.contains(&targeted.target)
                });
            if stale {
                dropped.push(event.provenance());
            }
            !stale
        });
        for provenance in dropped {
            self.turn_store.turn_history.remove_staged_event(provenance);
        }
    }

    pub(crate) fn tag_pending_zone_change_event_for_object(
        &mut self,
        event_object: ObjectId,
        tag: crate::tag::TagKey,
        snapshot: crate::snapshot::ObjectSnapshot,
    ) {
        use crate::events::zones::ZoneChangeEvent;

        let Some((index, mut zone_change)) = self
            .effect_store
            .pending_trigger_events
            .iter()
            .enumerate()
            .rev()
            .find_map(|(index, event)| {
                let zone_change = event.downcast::<ZoneChangeEvent>()?;
                let matches_object = zone_change.objects.contains(&event_object)
                    || zone_change.result_objects.contains(&event_object)
                    || zone_change.snapshot.as_ref().is_some_and(|event_snapshot| {
                        event_snapshot.object_id == event_object
                            || event_snapshot.stable_id == snapshot.stable_id
                    });
                matches_object.then(|| (index, zone_change.clone()))
            })
        else {
            return;
        };

        zone_change = zone_change.with_object_tag(tag, snapshot);
        let replacement =
            self.effect_store.pending_trigger_events[index].with_inner_event(zone_change);
        self.effect_store.pending_trigger_events[index] = replacement;
    }

    /// Take all pending trigger events (empties the queue).
    pub fn take_pending_trigger_events(&mut self) -> Vec<crate::triggers::TriggerEvent> {
        std::mem::take(&mut self.effect_store.pending_trigger_events).into_iter().collect()
    }

    pub(crate) fn defer_trigger_entries(
        &mut self,
        entries: impl IntoIterator<Item = crate::triggers::TriggeredAbilityEntry>,
    ) {
        if self.action_observations_suppressed() {
            return;
        }
        self.effect_store.pending_trigger_entries.extend(entries);
    }

    pub(crate) fn take_pending_trigger_entries(
        &mut self,
    ) -> Vec<crate::triggers::TriggeredAbilityEntry> {
        std::mem::take(&mut self.effect_store.pending_trigger_entries)
    }

    pub(crate) fn remove_pending_trigger_events_matching_from(
        &mut self,
        start_index: usize,
        mut predicate: impl FnMut(&crate::triggers::TriggerEvent) -> bool,
    ) -> Vec<crate::triggers::TriggerEvent> {
        let mut removed = Vec::new();
        let mut retained = Vec::new();
        for (index, event) in std::mem::take(&mut self.effect_store.pending_trigger_events)
            .into_iter()
            .enumerate()
        {
            if index >= start_index && predicate(&event) {
                self.turn_store
                    .turn_history
                    .remove_staged_event(event.provenance());
                removed.push(event);
            } else {
                retained.push(event);
            }
        }
        self.effect_store.pending_trigger_events = retained.into_iter().collect();
        removed
    }

    pub fn record_ui_battlefield_transition(
        &mut self,
        kind: UiBattlefieldTransitionKind,
        stable_id: StableId,
    ) {
        if self
            .metadata
            .ui_battlefield_transitions
            .iter()
            .any(|entry| entry.kind == kind && entry.stable_id == stable_id)
        {
            return;
        }
        self.metadata
            .ui_battlefield_transitions
            .push_back(UiBattlefieldTransition { stable_id, kind });
    }

    pub fn take_ui_battlefield_transitions(&mut self) -> Vec<UiBattlefieldTransition> {
        std::mem::take(&mut self.metadata.ui_battlefield_transitions)
            .into_iter()
            .collect()
    }

    pub fn has_ui_battlefield_transitions(&self) -> bool {
        !self.metadata.ui_battlefield_transitions.is_empty()
    }

    pub fn ui_zone_transitions(&self) -> impl Iterator<Item = &UiZoneTransition> {
        self.metadata.ui_zone_transitions.iter()
    }

    pub(super) fn record_ui_zone_transition(
        &mut self,
        old_object_id: ObjectId,
        new_object_id: ObjectId,
        from: Zone,
        to: Zone,
    ) {
        const MAX_UI_ZONE_TRANSITIONS: usize = 128;
        if from == to {
            return;
        }
        let Some(object) = self.object(new_object_id) else {
            return;
        };
        let transition = UiZoneTransition {
            id: self.metadata.next_ui_zone_transition_id,
            old_object_id,
            new_object_id,
            stable_id: object.stable_id,
            owner: object.owner,
            controller: self.controller_of(object),
            from,
            to,
        };
        self.metadata.next_ui_zone_transition_id =
            self.metadata.next_ui_zone_transition_id.saturating_add(1);
        self.metadata.ui_zone_transitions.push_back(transition);
        if self.metadata.ui_zone_transitions.len() > MAX_UI_ZONE_TRANSITIONS {
            while self.metadata.ui_zone_transitions.len() > MAX_UI_ZONE_TRANSITIONS {
                self.metadata.ui_zone_transitions.pop_front();
            }
        }
    }

    pub fn ui_effect_events(&self) -> impl Iterator<Item = &UiEffectEvent> {
        self.metadata.ui_effect_events.iter()
    }

    /// Record a UI-only effect event for the frontend animation layer.
    ///
    /// This has no rules meaning: it is a bounded, append-only feed of
    /// "something visually interesting happened" hints keyed by monotonic id.
    pub fn record_ui_effect_event(
        &mut self,
        kind: &str,
        player: Option<PlayerId>,
        other_player: Option<PlayerId>,
        stable_ids: Vec<StableId>,
        value: Option<i64>,
        text: Option<String>,
    ) {
        const MAX_UI_EFFECT_EVENTS: usize = 64;
        let event = UiEffectEvent {
            id: self.metadata.next_ui_effect_event_id,
            kind: kind.to_string(),
            player,
            other_player,
            stable_ids,
            value,
            text,
        };
        self.metadata.next_ui_effect_event_id =
            self.metadata.next_ui_effect_event_id.saturating_add(1);
        self.metadata.ui_effect_events.push_back(event);
        if self.metadata.ui_effect_events.len() > MAX_UI_EFFECT_EVENTS {
            while self.metadata.ui_effect_events.len() > MAX_UI_EFFECT_EVENTS {
                self.metadata.ui_effect_events.pop_front();
            }
        }
    }

    pub fn provenance_graph(&self) -> &ProvenanceGraph {
        &self.metadata.provenance_graph
    }

    pub fn provenance_graph_mut(&mut self) -> &mut ProvenanceGraph {
        &mut self.metadata.provenance_graph
    }

    /// Ensure a replacement-event envelope has provenance.
    pub fn ensure_event_provenance(&mut self, mut event: Event) -> Event {
        let provenance = event.provenance();
        if provenance == ProvNodeId::default() || self.provenance_graph().node(provenance).is_none()
        {
            let provenance = self.provenance_graph_mut().alloc_root_event(event.kind());
            event.set_provenance(provenance);
        }
        event
    }

    /// Ensure a trigger-event envelope has provenance.
    pub fn ensure_trigger_event_provenance(
        &mut self,
        mut event: crate::triggers::TriggerEvent,
    ) -> crate::triggers::TriggerEvent {
        let provenance = event.provenance();
        if provenance == ProvNodeId::default() || self.provenance_graph().node(provenance).is_none()
        {
            let provenance = self.provenance_graph_mut().alloc_root_event(event.kind());
            event.set_provenance(provenance);
        }
        event
    }

    /// Allocate a provenance child event under `parent` (or a root when parent is unset/invalid).
    pub fn alloc_child_event_provenance(
        &mut self,
        parent: ProvNodeId,
        kind: EventKind,
    ) -> ProvNodeId {
        self.provenance_graph_mut().alloc_child_event(parent, kind)
    }
}

/// Whether a permanent with this linked-face layout is a flip card (CR 710).
/// Hand-built flip fixtures carry a linked face with no layout at all.
fn is_flip_card_layout(layout: LinkedFaceLayout) -> bool {
    matches!(layout, LinkedFaceLayout::Flip | LinkedFaceLayout::None)
}

impl GameState {
    /// A face-down casting instruction can require exposure before the next
    /// damage assignment, damage event, or tap. This follows only resolution
    /// of that spell into its permanent, never later unrelated zone objects.
    pub fn object_requires_turn_face_up_before_action(&self, object: crate::ids::ObjectId) -> bool {
        self.object_annotations.turn_face_up_before_action.contains(&object) && self.is_face_down(object)
    }

    pub fn register_turn_face_up_before_action(&mut self, object: crate::ids::ObjectId) {
        self.object_annotations_mut().turn_face_up_before_action.insert(object);
    }

    /// Returns false when a required authenticated identity or characteristic
    /// choice suspends the action. Callers must preserve their enclosing action
    /// checkpoint and resume the original action after the choice completes.
    pub fn prepare_turn_face_up_before_action(
        &mut self,
        object: crate::ids::ObjectId,
        dm: &mut dyn crate::decision::DecisionMaker,
    ) -> Result<bool, crate::effects::ExecutionError> {
        if !self.object_annotations.turn_face_up_before_action.contains(&object)
            || !self.is_face_down(object)
        {
            return Ok(!dm.awaiting_choice());
        }
        let Some(controller) = self.current_controller(object) else {
            return Ok(true);
        };
        use crate::effects::EffectExecutor;
        let mut ctx = crate::effects::ExecutionContext::new(object, controller, dm);
        let outcome = crate::effects::permanents::TurnFaceUpEffect::new(crate::target::ChooseSpec::Source)
            .execute(self, &mut ctx)?;
        if ctx.decision_maker.awaiting_choice() {
            return Ok(false);
        }
        if self.is_face_down(object) {
            return Err(crate::effects::ExecutionError::Impossible(
                "required face-up transition could not complete".into(),
            ));
        }
        for event in outcome.events {
            self.queue_trigger_event(event.provenance(), event);
        }
        self.object_annotations_mut().turn_face_up_before_action.remove(&object);
        Ok(true)
    }
}

#[cfg(test)]
mod source_object_collection_tests {
    use super::*;
    fn setup()->(GameState,ObjectId,ObjectId,ObjectId){
        let mut game=GameState::new(vec!["A".into(),"B".into()],20);let owner=PlayerId(0);
        let card=crate::card::CardBuilder::new(crate::CardId::new(),"Source collection witness").card_types(vec![crate::CardType::Creature]).build();
        let source=game.create_object_from_card(&card,owner,Zone::Exile);let first=game.create_object_from_card(&card,owner,Zone::Battlefield);let second=game.create_object_from_card(&card,owner,Zone::Battlefield);(game,source,first,second)
    }
    #[test]
    fn labels_and_exact_sources_keep_independent_collections_without_delayed_watchers(){
        let (mut game,source,first,second)=setup();assert!(game.note_source_collection(source,Some(Zone::Exile),"host",Zone::Battlefield,&[first]));
        assert!(game.note_source_collection(source,Some(Zone::Exile),"other",Zone::Battlefield,&[second]));
        assert!(!game.note_source_collection(source,Some(Zone::Exile),"host",Zone::Battlefield,&[first]));
        assert_eq!(game.source_collection_objects(source,"host"),vec![first]);assert_eq!(game.source_collection_objects(source,"other"),vec![second]);assert!(game.effect_store.delayed_triggers.is_empty());
        game.object_mut(source).unwrap().abilities_mut().clear();game.set_current_controller(first,PlayerId(1)).unwrap();
        assert_eq!(game.source_collection_objects(source,"host"),vec![first],"noncopiable relation survives ability loss and controller change");
    }
    #[test]
    fn departure_reentry_of_either_endpoint_does_not_revive_membership(){
        let (mut game,source,first,second)=setup();game.note_source_collection(source,Some(Zone::Exile),"host",Zone::Battlefield,&[first,second]);
        let hand=game.move_object_by_effect(first,Zone::Hand).unwrap();let returned=game.move_object_by_effect(hand,Zone::Battlefield).unwrap();
        assert_ne!(first,returned);assert_eq!(game.source_collection_objects(source,"host"),vec![second]);
        let hand=game.move_object_by_effect(source,Zone::Hand).unwrap();let reexiled=game.move_object_by_effect(hand,Zone::Exile).unwrap();
        assert!(game.source_collection_objects(source,"host").is_empty());assert!(game.source_collection_objects(reexiled,"host").is_empty());
    }
    #[test]
    fn ungated_collection_remains_readable_by_departed_original_owner_for_queued_return(){
        let (mut game,source,first,_)=setup();game.note_source_collection(source,None,"pending-return",Zone::Battlefield,&[first]);
        let hand=game.move_object_by_effect(source,Zone::Hand).unwrap();
        assert_eq!(game.source_collection_objects(source,"pending-return"),vec![first]);
        assert!(game.source_collection_objects(hand,"pending-return").is_empty(),"new incarnation owns no old collection");
    }
    #[test]
    fn historical_member_is_visible_only_in_scoped_departure_event(){
        let (mut game,source,first,_)=setup();game.note_source_collection(source,Some(Zone::Exile),"host",Zone::Battlefield,&[first]);
        let snapshot=crate::snapshot::ObjectSnapshot::from_object(game.object(first).unwrap(),&game);
        game.move_object_by_effect(first,Zone::Graveyard).unwrap();
        let filter=crate::target::ObjectFilter::creature().match_tagged("source_collection:host",crate::target::TaggedOpbjectRelation::SameObjectId);
        let normal=crate::filter::FilterContext::new(PlayerId(0)).with_source(source);
        assert!(!filter.matches_snapshot(&snapshot,&normal,&game));
        let mut lookback=normal.clone();lookback.departed_battlefield_lookback=Some(vec![snapshot.clone()].into());
        assert!(filter.matches_snapshot(&snapshot,&lookback,&game));
        game.move_object_by_effect(source,Zone::Hand).unwrap();assert!(!filter.matches_snapshot(&snapshot,&lookback,&game));
    }
    #[test]
    fn retained_old_record_cannot_reestablish_either_endpoint(){
        for replace_source in [false,true]{
            let (mut game,source,first,_)=setup();game.note_source_collection(source,Some(Zone::Exile),"host",Zone::Battlefield,&[first]);
            let old=if replace_source{source}else{first};let mut newer=game.object(old).unwrap().clone();newer.id=game.new_object_id();game.add_object(newer);
            assert!(game.object(old).is_some());assert!(game.source_collection_objects(source,"host").is_empty());
        }
    }
}
