//! One phasing instruction changes all direct and indirect participants before
//! completed notifications are published. This never changes zones or links.
use crate::events::{EventKind, PermanentPhasedInEvent, PermanentPhasedOutEvent};
use crate::game_state::GameState;
use crate::ids::{ObjectId, PlayerId};
use crate::types::Subtype;
use crate::snapshot::ObjectSnapshot;
use crate::triggers::TriggerEvent;
use crate::zone::Zone;
use std::collections::{BTreeMap, BTreeSet};

/// Resolve all participants against the same pre-event state. Reaching a
/// selected permanent through an attachment overrides its direct selection.
fn outgoing_participants(game: &GameState, roots: &[ObjectId]) -> BTreeMap<ObjectId, (PlayerId, bool)> {
    let mut outgoing = BTreeMap::new();
    let mut pending: Vec<_> = roots.iter().map(|&id| (id, false)).collect();
    while let Some((id, indirect)) = pending.pop() {
        if let Some((_, was_indirect)) = outgoing.get_mut(&id) {
            *was_indirect |= indirect;
            continue;
        }
        if game.is_phased_out(id) || !game.can_phase_out(id) { continue; }
        let Some(object) = game.object(id).filter(|o| o.zone == Zone::Battlefield) else { continue };
        let Some(controller) = game.current_controller(id) else { continue };
        outgoing.insert(id, (controller, indirect));
        for &attachment in &object.attachments {
            if game.current_subtypes(attachment).is_some_and(|types| types.iter().any(|ty|
                matches!(ty, Subtype::Aura | Subtype::Equipment | Subtype::Fortification))) {
                pending.push((attachment, true));
            }
        }
    }
    outgoing
}

fn incoming_participants(game: &GameState, roots: &[ObjectId]) -> BTreeSet<ObjectId> {
    // CR 610.4a: independent instructions may return directly phased-out
    // permanents before their normal deadline. CR 702.26g: indirect members
    // can only enter this set through their host.
    let mut pending: Vec<_> = roots.iter().copied()
        .filter(|id| game.can_phase_in_directly(*id)).collect();
    let mut incoming = BTreeSet::new();
    while let Some(id) = pending.pop() {
        if !game.can_phase_in(id) || !incoming.insert(id) { continue; }
        if let Some(object) = game.object(id) {
            pending.extend(object.attachments.iter().copied().filter(|attachment|
                game.battlefield_flags.indirectly_phased_out.contains(attachment)));
        }
    }
    incoming
}
impl GameState {
    pub(crate) fn can_phase_in_directly(&self, id: ObjectId) -> bool {
        self.is_phased_out(id) && self.can_phase_in(id)
            && !self.battlefield_flags.indirectly_phased_out.contains(&id)
    }

    pub fn phase_out(&mut self, id: ObjectId) {
        self.phase_out_simultaneously(&[id]);
    }
    pub fn phase_in(&mut self, id: ObjectId) {
        self.phase_in_simultaneously(&[id]);
    }
    pub fn phase_out_simultaneously(&mut self, ids: &[ObjectId]) {
        self.phase_simultaneously(ids, &[]);
    }
    pub fn phase_in_simultaneously(&mut self, ids: &[ObjectId]) {
        self.phase_simultaneously(&[], ids);
    }

    /// CR 502.1 / 702.26: the turn-based exchange phases its incoming and
    /// outgoing sets simultaneously. Other callers supply one instruction.
    pub(crate) fn phase_simultaneously(&mut self, phase_out: &[ObjectId], phase_in: &[ObjectId]) {
        let outgoing = outgoing_participants(self, phase_out);
        let incoming = incoming_participants(self, phase_in);
        if outgoing.is_empty() && incoming.is_empty() {
            return;
        }

        let lookback = self.trigger_source_lookback_snapshots();
        let before: BTreeMap<ObjectId, ObjectSnapshot> = outgoing
            .keys()
            .filter_map(|id| {
                self.object(*id).map(|object| {
                    (
                        *id,
                        self.cached_object_snapshot_with_calculated_characteristics(object),
                    )
                })
            })
            .collect();
        self.mark_continuous_state_dirty();
        for (&id, &(controller, indirect)) in &outgoing {
            if let Some(snapshot) = before.get(&id) {
                // Copied abilities have distinct stack identities but retain
                // this source incarnation. Share the zone-change LKI owner.
                self.refresh_pending_ability_source_lki(snapshot);
            }
            let flags = self.battlefield_flags_mut();
            flags.phased_out.insert(id);
            flags.phased_out_under_controller.insert(id, controller);
            if indirect {
                flags.indirectly_phased_out.insert(id);
            } else {
                flags.indirectly_phased_out.remove(&id);
            }
            self.remove_object_from_combat(id);
            self.remove_attacked_permanent_from_combat(id, None);
        }
        for id in &incoming {
            let flags = self.battlefield_flags_mut();
            flags.phased_out.remove(id);
            flags.phased_out_under_controller.remove(id);
            flags.phased_out_under_departed_until_turn.remove(id);
            flags.indirectly_phased_out.remove(id);
            for held in flags.phase_out_holds_by_source.values_mut() {
                held.remove(id);
            }
            flags.phase_out_holds_until_visit_roll.remove(id);
            flags.phase_out_holds_until_nth_spell.remove(id);
            flags.phase_out_holds_until_end_of_turn.remove(id);
            flags.missed_phase_duration_returns.remove(id);
            flags.tap_on_held_phase_in.remove(id);
            for pending in self.auxiliary_tracking_mut().pending_phase_duration_returns.values_mut() { pending.remove(id); }
        }
        self.mark_continuous_state_dirty();
        self.effect_store
            .continuous_effects
            .expire_presence_durations_for_phased_objects(
                &outgoing.keys().copied().collect::<Vec<_>>(),
            );
        self.effect_store.grant_registry.expire_source_presence_for_phasing(
            &outgoing.keys().copied().collect::<Vec<_>>());
        // Phasing may remove a static prohibition or permanently end a
        // "for as long as" restriction before the next instruction resolves.
        self.update_cant_effects();
        for id in outgoing.keys().chain(incoming.iter()).copied() {
            self.refresh_prepared_spell_copy(id);
        }
        self.reconcile_library_top_identity();
        let kind = if outgoing.is_empty() {
            EventKind::PermanentPhasedIn
        } else {
            EventKind::PermanentPhasedOut
        };
        let batch = self.provenance_graph_mut().alloc_root_event(kind);
        for (&id, snapshot) in &before {
            self.record_ui_effect_event(
                "phase_out",
                None,
                None,
                vec![snapshot.stable_id],
                None,
                None,
            );
            let event = TriggerEvent::new_with_provenance(
                PermanentPhasedOutEvent::new(id, snapshot.controller, Some(snapshot.clone()))
                    .with_complete_source_lookback(),
                batch,
            )
            .with_simultaneous_batch(batch)
            .with_lookback_source_snapshots(lookback.clone());
            self.queue_trigger_event(batch, event);
        }
        for id in incoming {
            if let Some(snapshot) = self
                .object(id)
                .map(|object| self.cached_object_snapshot_with_calculated_characteristics(object))
            {
                self.record_ui_effect_event(
                    "phase_in",
                    None,
                    None,
                    vec![snapshot.stable_id],
                    None,
                    None,
                );
                let event = TriggerEvent::new_with_provenance(
                    PermanentPhasedInEvent::new(id, snapshot.controller, Some(snapshot)),
                    batch,
                )
                .with_simultaneous_batch(batch);
                self.expire_custom_status_event(id, ironsmith_core::CustomStatusExpiryEvent::PhasesIn);
                self.queue_trigger_event(batch, event);
            }
        }
    }
}
