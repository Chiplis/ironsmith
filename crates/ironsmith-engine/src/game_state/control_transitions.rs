//! A single completed-state owner for explicit, static and expired control
//! effects. Entry and phasing do not manufacture control-change events.
use super::*;

impl GameState {
    pub(crate) fn control_transition_boundary_is_held(&self) -> bool {
        self.effect_store.trigger_matching_holds > 0
            || self.auxiliary_tracking.simultaneous_action_scope.is_some()
            || self.simultaneous_event_lookback().is_some()
    }
    /// Establish the actual derived state before the next instruction, without
    /// invoking turn procedures or rebuilding unrelated replacement rules.
    pub(crate) fn establish_control_transition_boundary(
        &mut self,
    ) -> Result<(), crate::static_ability_processor::StaticEffectDiscoveryError> {
        let checkpoint = self.clone();
        let result = (|| {
            self.update_static_ability_effects()?;
            self.reconcile_continuous_control_changes();
            if !self.continuous_state_is_clean() {
                self.update_static_ability_effects()?;
                self.reconcile_continuous_control_changes();
            }
            self.synchronize_spell_controllers();
            self.publish_completed_control_transitions();
            Ok(())
        })();
        if result.is_err() {
            self.restore_execution_checkpoint(checkpoint, false);
        }
        result
    }

    /// Rebase only the observation baseline after a saved game has restored
    /// its actual continuous effects and verified every effective controller.
    /// Rebuilding current facts is not a new game event and must preserve the
    /// serialized summoning-sickness and soulbond state.
    pub fn initialize_control_transition_baseline(&mut self) {
        let controllers = self
            .battlefield
            .iter()
            .copied()
            .filter_map(|id| {
                self.current_controller(id)
                    .map(|controller| (id, controller))
            })
            .collect();
        let flags = self.battlefield_flags_mut();
        flags.controller_at_last_refresh = controllers;
        flags.control_transition_pending = false;
        flags.control_baseline_departed.clear();
        self.control_baseline = None;
        let baseline = self.capture_control_baseline();
        self.control_baseline = Some(baseline);
    }

    /// Exact-incarnation facts the publication compares, per unphased
    /// battlefield permanent: what its snapshot's controller and types are.
    fn current_control_facts(&self) -> Vec<(ObjectId, Arc<crate::continuous::CalculatedCharacteristics>)> {
        let effects = self
            .try_all_continuous_effects_arc()
            .expect("legacy snapshot cache caller requires complete evidence");
        // The borrow holds the same published board for the whole loop.
        // Dirty states and nested layer frames still use the capture path.
        let revision = self.effect_store.continuous_effects.revision();
        let published = self.continuous_state_is_clean()
            && crate::continuous::characteristic_memo_context(self).is_none()
            && self.runtime_cache.effects_snapshot.borrow().as_ref()
                .is_some_and(|(held, snapshot)| *held == revision && Arc::ptr_eq(snapshot, &effects));
        let mut facts = Vec::with_capacity(self.battlefield.len());
        for &id in &self.battlefield {
            if self.is_phased_out(id) || self.object(id).is_none() {
                continue;
            }
            let calculated = if published {
                self.clean_characteristics_hit(id, revision)
                    .unwrap_or_else(|| self.calculated_characteristics_arc(id))
            } else {
                self.calculated_characteristics_arc_for_capture(id, &effects)
            }.expect("legacy snapshot cache caller requires complete evidence");
            facts.push((id, calculated));
        }
        facts.sort_unstable_by_key(|(id, _)| *id);
        facts.dedup_by_key(|(id, _)| *id);
        facts
    }

    /// The world as it is now, for later lookback. Its own baseline is
    /// dropped so worlds never chain. Without any unphased battlefield
    /// objects no incarnation can continue across the next boundary.
    fn capture_control_baseline(&self) -> Arc<ControlBaseline> {
        debug_assert!(self.control_baseline.is_none());
        let facts = self.current_control_facts();
        let stamp = self.control_baseline_stamp();
        let world = (!facts.is_empty()).then(|| std::sync::Mutex::new(self.clone()));
        Arc::new(ControlBaseline { facts, stamp, world })
    }

    pub(super) fn control_baseline_is_current(&self) -> bool {
        self.control_baseline.as_ref()
            .is_some_and(|baseline| baseline.stamp == self.control_baseline_stamp())
    }

    fn control_baseline_stamp(&self) -> (u64, u64, u64) {
        // The same identity the shared snapshot cache trusts: snapshots taken
        // under one stamp are equal, so an unchanged stamp publishes nothing.
        (
            self.mutation_revision,
            self.continuous_context_revision(),
            self.effect_store.continuous_effects.revision(),
        )
    }

    /// As `cached_object_snapshot_with_calculated_characteristics`, sharing
    /// the cached snapshot.
    fn shared_object_snapshot_with_calculated_characteristics(
        &self,
        object: &Object,
    ) -> Arc<ObjectSnapshot> {
        self.try_all_continuous_effects_arc()
            .map_err(crate::effects::ExecutionError::ContinuousDiscovery)
            .and_then(|effects| {
                self.try_shared_object_snapshot_with_calculated_characteristics_and_effects(
                    object, &effects,
                )
            })
            .expect("legacy snapshot cache caller requires complete evidence")
    }

    fn snapshot_in_world(&self, id: ObjectId) -> Option<ObjectSnapshot> {
        self.object(id)
            .map(|object| self.shared_object_snapshot_with_calculated_characteristics(object).as_ref().clone())
    }

    fn shared_current_trigger_source_snapshots(&self) -> Vec<Arc<ObjectSnapshot>> {
        self.try_shared_current_trigger_source_snapshots()
            .inspect_err(|error| self.record_token_resource_failure(error))
            .unwrap_or_default()
    }

    pub(crate) fn publish_completed_control_transitions(&mut self) {
        // A coordinated operation may hold matching until all its mutations
        // finish. Preserve the old baseline across that entire operation.
        if self.control_transition_boundary_is_held() {
            self.battlefield_flags_mut().control_transition_pending = true;
            return;
        }
        // A completed instruction observes duration failures even if no player
        // queried a permission during the gap. Such durations never resume.
        let expired = self.effect_store.grant_registry.failed_control_duration_permissions(self);
        self.effect_store.grant_registry.expire_permission_identities(&expired);
        // Nothing changed since the last publication: every snapshot it would
        // take equals the baseline's, so there is nothing to publish and the
        // baseline stays as it is.
        if self.control_baseline_is_current() {
            return;
        }
        let previous_baseline = self.control_baseline.take();
        let current = self.capture_control_baseline();
        let mut transitions = Vec::new();
        let mut characteristic_gains = Vec::new();
        if let Some(previous) = previous_baseline.as_ref() {
            let departed = &self.battlefield_flags.control_baseline_departed;
            // Merge sorted incarnations in publication order. A shared
            // calculated value proves both the controller and types unchanged.
            let mut old = previous.facts.iter().peekable();
            for &(id, ref after) in &current.facts {
                while old.peek().is_some_and(|(prior, _)| *prior < id) {
                    old.next();
                }
                let Some((prior, before)) = old.peek().copied() else { break };
                if *prior != id || Arc::ptr_eq(before, after) || departed.contains(&id) {
                    continue;
                }
                if before.controller != after.controller {
                    transitions.push(id);
                }
                for value in &after.card_types {
                    if !before.card_types.contains(value) {
                        characteristic_gains.push((id, ironsmith_core::trigger_model::GainedCharacteristic::CardType(*value)));
                    }
                }
                for value in &after.subtypes {
                    if !before.subtypes.contains(value) {
                        characteristic_gains.push((id, ironsmith_core::trigger_model::GainedCharacteristic::Subtype(*value)));
                    }
                }
                for value in &after.supertypes {
                    if !before.supertypes.contains(value) {
                        characteristic_gains.push((id, ironsmith_core::trigger_model::GainedCharacteristic::Supertype(*value)));
                    }
                }
            }
        }
        let mut distinct_gains = std::collections::HashSet::new();
        characteristic_gains.retain(|(id, characteristic)| distinct_gains.insert((*id, *characteristic)));
        // Publish a completed baseline before queueing observations; a later
        // refresh, including one caused while matching, cannot duplicate them.
        self.control_baseline = Some(Arc::clone(&current));
        if !self.battlefield_flags.control_baseline_departed.is_empty() {
            self.battlefield_flags_mut().control_baseline_departed.clear();
        }
        let Some(previous) = previous_baseline else { return; };
        if transitions.is_empty() && characteristic_gains.is_empty() {
            return;
        }
        // An observer departing in this same operation belongs to the old
        // source set. A separate completed instruction already advances this
        // baseline, so a previously departed observer is not resurrected.
        let lookback = if transitions.is_empty() {
            Vec::new()
        } else {
            let world = previous.lookback_world();
            world
                .shared_current_trigger_source_snapshots()
                .into_iter()
                .filter(|snapshot| {
                    snapshot.zone != Zone::Battlefield || !world.is_phased_out(snapshot.object_id)
                })
                .map(|snapshot| snapshot.as_ref().clone())
                .collect::<Vec<_>>()
        };
        let pair = |id: ObjectId| -> Option<(ObjectSnapshot, ObjectSnapshot)> {
            let before = previous.lookback_world().snapshot_in_world(id)?;
            let after = current.lookback_world().snapshot_in_world(id)?;
            Some((before, after))
        };
        let gains = characteristic_gains
            .into_iter()
            .filter_map(|(id, characteristic)| pair(id).map(|(before, after)| (before, after, characteristic)))
            .collect::<Vec<_>>();
        let transitions = transitions.into_iter().filter_map(pair).collect::<Vec<_>>();
        for (previous, current, characteristic) in gains {
            // A typed fact has no performed-action identity or action receipt.
            // Match after-state observers; control-loss lookback is separate.
            let event = crate::events::CharacteristicGainedEvent {
                permanent: current.object_id, characteristic,
                previous_snapshot: previous, snapshot: current,
            };
            let provenance = self.provenance_graph_mut().alloc_root_event(EventKind::CharacteristicGained);
            self.queue_trigger_event(provenance,
                crate::triggers::TriggerEvent::new_with_provenance(event, provenance));
            let mut receipt = self.effect_store.pending_trigger_events.pop_back()
                .expect("characteristic transition receipt was queued");
            let mut matched = crate::triggers::TriggerQueue::new();
            crate::game_loop::queue_triggers_from_reported_events(
                self, &mut matched, vec![receipt.clone()], true,
            );
            matched.defer_into_game(self);
            receipt.mark_triggers_captured();
            self.effect_store.pending_trigger_events.push_back(receipt);
        }
        for (previous, current) in transitions {
            let event = crate::events::ControlChangedEvent::new(
                current.object_id,
                previous.controller,
                current.controller,
            )
            .with_snapshots(previous.clone(), current.clone())
            .with_complete_source_lookback();
            let provenance = self
                .provenance_graph_mut()
                .alloc_root_event(EventKind::ControlChanged);
            let notification =
                crate::triggers::TriggerEvent::new_with_provenance(event, provenance)
                    .with_lookback_source_snapshots(lookback.clone());
            self.record_ui_effect_event(
                "control_change",
                Some(current.controller),
                Some(previous.controller),
                vec![current.stable_id],
                None,
                None,
            );
            self.queue_trigger_event(provenance, notification);
            // Both ordinary gain observers and lookback loss observers must
            // see this completed transition before a later instruction can
            // remove an ability. Keep its physical history receipt afterward.
            let mut receipt = self
                .effect_store
                .pending_trigger_events
                .pop_back()
                .expect("control receipt was queued");
            let mut matched = crate::triggers::TriggerQueue::new();
            crate::game_loop::queue_triggers_from_reported_events(
                self,
                &mut matched,
                vec![receipt.clone()],
                true,
            );
            matched.defer_into_game(self);
            receipt.mark_triggers_captured();
            self.effect_store.pending_trigger_events.push_back(receipt);
        }
    }
}

/// The completed world of the previous authoritative instruction or
/// continuous-state boundary, for CR 603.10d lookback. Holding the world
/// (a persistent clone) lets the publication compare compact facts and take
/// full snapshots of the two worlds only for permanents that changed.
pub(crate) struct ControlBaseline {
    // Locked only to take lookback snapshots, when something changed. The
    // lock keeps `GameState: Send` (its caches are not `Sync`).
    world: Option<std::sync::Mutex<GameState>>,
    facts: Vec<(ObjectId, Arc<crate::continuous::CalculatedCharacteristics>)>,
    stamp: (u64, u64, u64),
}

impl ControlBaseline {
    /// Called only for a permanent present on both sides of the boundary.
    fn lookback_world(&self) -> std::sync::MutexGuard<'_, GameState> {
        self.world.as_ref().expect("continuing permanent")
            .lock().expect("control baseline world")
    }
}

impl std::fmt::Debug for ControlBaseline {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ControlBaseline")
            .field("permanents", &self.facts.len())
            .field("stamp", &self.stamp)
            .finish()
    }
}

#[cfg(test)]
mod characteristic_gain_transition_tests {
    use super::*;
    use crate::{Ability, CardDefinitionBuilder, CardId, CardType, Effect, Subtype};
    use crate::types::Supertype;
    use crate::continuous::Modification;
    use crate::effect::Until;
    use crate::effects::{ApplyContinuousEffect, ExecutionContext, execute_effect};
    use crate::target::{ChooseSpec, ObjectFilter};
    use ironsmith_core::trigger_model::{CharacteristicGainTrigger, GainedCharacteristic as C};
    const A: PlayerId = PlayerId(0);
    const B: PlayerId = PlayerId(1);

    fn creature(game: &mut GameState, name: &str) -> ObjectId {
        let definition = CardDefinitionBuilder::new(CardId::new(), name)
            .card_types(vec![CardType::Creature])
            .power_toughness(crate::card::PowerToughness::fixed(2, 2)).build();
        game.create_object_from_definition(&definition, A, Zone::Battlefield)
    }
    #[test]
    fn control_lookback_retains_only_worlds_with_a_possible_continuation() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        game.initialize_control_transition_baseline();
        assert!(game.control_baseline.as_ref().unwrap().world.is_none());
        let id = creature(&mut game, "First");
        game.refresh_continuous_state().unwrap();
        let previous = Arc::clone(game.control_baseline.as_ref().unwrap());
        assert_eq!(previous.facts[0].0, id);
        game.remove_object(id);
        game.refresh_continuous_state().unwrap();
        assert!(game.control_baseline.as_ref().unwrap().world.is_none());
        assert!(previous.lookback_world().object(id).is_some());
    }

    fn observe(game: &mut GameState, characteristic: C, filter: ObjectFilter) -> ObjectId {
        let definition = CardDefinitionBuilder::new(CardId::new(), "Independent transition observer")
            .card_types(vec![CardType::Enchantment])
            .with_ability(Ability::triggered(crate::triggers::Trigger::characteristic_gained(CharacteristicGainTrigger { filter, characteristic }), vec![Effect::gain_life(1)]))
            .build();
        game.create_object_from_definition(&definition, A, Zone::Battlefield)
    }
    fn change(game: &mut GameState, target: ObjectId, modification: Modification, until: Until) {
        let effect = Effect::new(ApplyContinuousEffect::with_spec(
            ChooseSpec::SpecificObject(target), modification, until));
        execute_effect(game, &effect, &mut ExecutionContext::new_default(target, A)).unwrap();
        game.refresh_continuous_state().unwrap();
    }
    fn gains(game: &mut GameState) -> Vec<crate::events::CharacteristicGainedEvent> {
        let events = game.take_pending_trigger_events();
        assert!(events.iter().all(|event| event.downcast::<crate::events::NamedActionEvent>().is_none()),
            "characteristic transitions must not publish custom-action history facts");
        events.into_iter().filter_map(|event|
            event.downcast::<crate::events::CharacteristicGainedEvent>().cloned()).collect()
    }
    #[test]
    fn derived_subtype_gain_notifies_each_independent_observer_once_and_can_recur_after_loss() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let subject = creature(&mut game, "Unrelated actor");
        for _ in 0..2 { observe(&mut game, C::Subtype(Subtype::Rebel), ObjectFilter::creature().you_control()); }
        let named_observer = CardDefinitionBuilder::new(CardId::new(), "Action observer is not a gain observer")
            .card_types(vec![CardType::Enchantment])
            .with_ability(Ability::triggered(crate::triggers::Trigger::from_model(ironsmith_core::trigger_model::Trigger::named_action(
                "characteristic transition subtype rebel".into(), crate::target::PlayerFilter::Any,
                ObjectFilter::default(), None)).unwrap(), vec![Effect::gain_life(100)]))
            .build();
        game.create_object_from_definition(&named_observer, A, Zone::Battlefield);
        game.refresh_continuous_state().unwrap(); game.initialize_control_transition_baseline();
        game.take_pending_trigger_entries(); gains(&mut game);
        change(&mut game, subject, Modification::AddSubtypes(vec![Subtype::Rebel]), Until::EndOfTurn);
        let entries = game.take_pending_trigger_entries();
        assert_eq!(entries.len(), 2, "only the two typed observers capture the one actual gain; named actions stay isolated");
        for entry in entries {
            let event = entry.triggering_event.downcast::<crate::events::CharacteristicGainedEvent>().unwrap();
            assert_eq!(event.permanent, subject);
            assert!(event.snapshot.subtypes.contains(&Subtype::Rebel));
            assert!(!event.previous_snapshot.subtypes.contains(&Subtype::Rebel));
        }
        assert_eq!(gains(&mut game).len(), 1);
        game.refresh_continuous_state().unwrap();
        assert!(gains(&mut game).is_empty());
        change(&mut game, subject, Modification::AddSubtypes(vec![Subtype::Rebel]), Until::EndOfTurn);
        assert!(gains(&mut game).is_empty(), "applying the same characteristic twice is not becoming it twice");
        assert!(game.take_pending_trigger_entries().is_empty());
        game.effect_store.continuous_effects.cleanup_end_of_turn();
        game.refresh_continuous_state().unwrap();
        assert!(!game.current_characteristics(subject).unwrap().subtypes.contains(&Subtype::Rebel));
        assert!(gains(&mut game).is_empty(), "loss does not emit a gain");
        change(&mut game, subject, Modification::AddSubtypes(vec![Subtype::Rebel]), Until::EndOfTurn);
        assert_eq!(gains(&mut game).len(), 1);
        assert_eq!(game.take_pending_trigger_entries().len(), 2);
    }
    #[test]
    fn grouped_multi_characteristic_change_uses_completed_snapshot_and_current_controller() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let subject = creature(&mut game, "Grouped actor");
        observe(&mut game, C::Supertype(Supertype::Legendary), ObjectFilter::creature().you_control());
        game.refresh_continuous_state().unwrap(); game.initialize_control_transition_baseline();
        gains(&mut game); game.take_pending_trigger_entries();
        game.effect_store.trigger_matching_holds += 1;
        change(&mut game, subject, Modification::AddSupertypes(vec![Supertype::Legendary]), Until::Forever);
        change(&mut game, subject, Modification::AddSubtypes(vec![Subtype::Rebel]), Until::Forever);
        change(&mut game, subject, Modification::AddCardTypes(vec![CardType::Artifact]), Until::Forever);
        assert!(gains(&mut game).is_empty(), "the held operation has not published an intermediate state");
        game.effect_store.trigger_matching_holds -= 1;
        game.refresh_continuous_state().unwrap();
        let events = gains(&mut game);
        assert_eq!(events.len(), 3);
        for event in &events {
            assert_eq!(event.snapshot.controller, A); assert_eq!(event.permanent, subject);
            assert!(event.snapshot.supertypes.contains(&Supertype::Legendary));
            assert!(event.snapshot.subtypes.contains(&Subtype::Rebel));
            assert!(event.snapshot.card_types.contains(&CardType::Artifact));
        }
        assert_eq!(game.take_pending_trigger_entries().len(), 1, "legendary observer fires once, not once per simultaneous gain");
        game.set_current_controller(subject, B).unwrap();
        assert!(gains(&mut game).is_empty(), "control changes alone do not gain an already-present type");
        change(&mut game, subject, Modification::RemoveSupertypes(vec![Supertype::Legendary]), Until::Forever);
        assert!(gains(&mut game).is_empty());
        change(&mut game, subject, Modification::AddSupertypes(vec![Supertype::Legendary]), Until::Forever);
        let regained = gains(&mut game);
        assert_eq!(regained.len(), 1); assert_eq!(regained[0].snapshot.controller, B);
        assert!(game.take_pending_trigger_entries().is_empty(), "you-control filter uses the gain's current controller");
    }
    #[test]
    fn entry_phase_cycle_and_new_incarnation_do_not_gain_existing_characteristics() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let definition = CardDefinitionBuilder::new(CardId::new(), "Already all three")
            .card_types(vec![CardType::Creature, CardType::Artifact])
            .subtypes(vec![Subtype::Rebel]).supertypes(vec![Supertype::Legendary])
            .power_toughness(crate::card::PowerToughness::fixed(2, 2)).build();
        game.refresh_continuous_state().unwrap(); game.initialize_control_transition_baseline();
        let subject = game.create_object_from_definition(&definition, A, Zone::Battlefield);
        game.refresh_continuous_state().unwrap(); assert!(gains(&mut game).is_empty());
        game.phase_out(subject); game.refresh_continuous_state().unwrap();
        game.phase_in(subject); game.refresh_continuous_state().unwrap();
        assert!(gains(&mut game).is_empty());
        game.move_object_by_effect(subject, Zone::Graveyard).unwrap();
        game.refresh_continuous_state().unwrap();
        game.create_object_from_definition(&definition, A, Zone::Battlefield);
        game.refresh_continuous_state().unwrap();
        assert!(gains(&mut game).is_empty());
    }
}
