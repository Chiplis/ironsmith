//! Zone change event implementation.

use std::any::Any;
use std::collections::HashMap;

use crate::events::cause::EventCause;
use crate::events::traits::{EventKind, GameEventType};
use crate::game_state::{GameState, Target};
use crate::ids::{ObjectId, PlayerId};
use crate::snapshot::ObjectSnapshot;
use crate::tag::TagKey;
use crate::zone::Zone;

/// A zone change event that can be processed through the replacement effect system.
///
/// This is the primitive event for all zone changes. Higher-level concepts like
/// "dies", "discard", "exile", "ETB" are all just filtered views of zone changes.
#[derive(Debug, Clone)]
pub struct ZoneChangeEvent {
    /// The objects changing zones. Usually one, but can be multiple for batch
    /// operations like "discard your hand" or "mill 3".
    pub objects: Vec<ObjectId>,
    /// The exact destination-zone objects created by the completed move.
    /// Entry and departure triggers retain these identities independently of
    /// origin snapshots, even after the destination objects leave again.
    pub result_objects: Vec<ObjectId>,
    /// The zone the objects are leaving
    pub from: Zone,
    /// The zone the objects are entering
    pub to: Zone,
    /// What caused this zone change (effect, cost, SBA, game rule, etc.)
    pub cause: EventCause,
    /// An instruction can name a player other than the source's controller
    /// to put a card onto the battlefield, even under a third player's control.
    pub putting_player: Option<PlayerId>,
    /// Snapshot of the object's state before the zone change (for LKI).
    /// For batch events, this is the snapshot of the first/primary object.
    pub snapshot: Option<ObjectSnapshot>,
    /// Snapshots of every object's state before the zone change (for batch LKI).
    pub snapshots: Vec<ObjectSnapshot>,
    /// Completed destination characteristics, separate from origin LKI.
    /// Filled by the original batch owner after entry/timestamp choices.
    pub destination_snapshots: Vec<ObjectSnapshot>,
    /// Optional tagged object snapshots attached to this zone-change event.
    pub object_tags: HashMap<TagKey, Vec<ObjectSnapshot>>,
    /// Paid Emerge sacrifice LKI, keyed by exact completed battlefield
    /// destination. Kept separate from origin LKI and unrelated object tags.
    pub destination_emerge_sacrifices: HashMap<ObjectId, Vec<ObjectSnapshot>>,
}

impl ZoneChangeEvent {
    /// Create a zone change event with a specific cause.
    pub fn with_cause(
        object: ObjectId,
        from: Zone,
        to: Zone,
        cause: EventCause,
        snapshot: Option<ObjectSnapshot>,
    ) -> Self {
        Self {
            objects: vec![object],
            result_objects: Vec::new(),
            from,
            to,
            cause,
            putting_player: None,
            snapshots: snapshot.iter().cloned().collect(),
            snapshot,
            object_tags: HashMap::new(),
            destination_snapshots: Vec::new(),
            destination_emerge_sacrifices: HashMap::new(),
        }
    }

    /// Create a zone change event with explicit destination objects.
    pub fn with_results(
        object: ObjectId,
        result_objects: Vec<ObjectId>,
        from: Zone,
        to: Zone,
        cause: EventCause,
        snapshot: Option<ObjectSnapshot>,
    ) -> Self {
        Self {
            objects: vec![object],
            result_objects,
            from,
            to,
            cause,
            putting_player: None,
            snapshots: snapshot.iter().cloned().collect(),
            snapshot,
            object_tags: HashMap::new(),
            destination_snapshots: Vec::new(),
            destination_emerge_sacrifices: HashMap::new(),
        }
    }

    /// Create a batch zone change event for multiple objects.
    pub fn batch(objects: Vec<ObjectId>, from: Zone, to: Zone, cause: EventCause) -> Self {
        Self::batch_with_snapshots(objects, from, to, cause, Vec::new())
    }

    /// Create a batch zone change event for multiple objects with LKI snapshots.
    pub fn batch_with_snapshots(
        objects: Vec<ObjectId>,
        from: Zone,
        to: Zone,
        cause: EventCause,
        snapshots: Vec<ObjectSnapshot>,
    ) -> Self {
        let snapshot = snapshots.first().cloned();
        Self {
            objects,
            result_objects: Vec::new(),
            from,
            to,
            cause,
            putting_player: None,
            snapshot,
            snapshots,
            object_tags: HashMap::new(),
            destination_snapshots: Vec::new(),
            destination_emerge_sacrifices: HashMap::new(),
        }
    }

    /// Pre-change snapshots represented by this event.
    pub fn snapshots(&self) -> &[ObjectSnapshot] {
        if self.snapshots.is_empty() {
            self.snapshot.as_slice()
        } else {
            &self.snapshots
        }
    }

    /// Exact origin-zone incarnations represented by this move. `objects`
    /// also serves ETB matching and can contain destination IDs for moves
    /// from nonbattlefield zones. Origin consumers must read retained LKI.
    /// Older events without LKI keep their explicitly supplied object IDs;
    /// inconsistent retained snapshots never fall back to a later identity.
    pub fn original_objects(&self) -> Vec<ObjectId> {
        let snapshots=self.snapshots();
        if snapshots.is_empty() {return self.objects.clone();}
        snapshots.iter().filter(|snapshot|snapshot.zone==self.from)
            .map(|snapshot|snapshot.object_id).collect()
    }

    pub fn with_object_tag(mut self, tag: TagKey, snapshot: ObjectSnapshot) -> Self {
        self.object_tags.entry(tag).or_default().push(snapshot);
        self
    }

    /// The destination-zone objects represented by this event.
    pub fn destination_objects(&self) -> &[ObjectId] {
        if self.result_objects.is_empty() {
            &self.objects
        } else {
            &self.result_objects
        }
    }

    pub fn destination_snapshot(&self, object: ObjectId) -> Option<&ObjectSnapshot> {
        self.destination_snapshots.iter().find(|snapshot| snapshot.object_id == object)
    }

    /// The per-object views of a zone change that moved several objects at
    /// once ("destroy all", a batch of tokens), or `None` for a single-object
    /// event (including meld entry and departure).
    ///
    /// CR 603.2c / 603.10a: an ability that triggers on "a creature dies"
    /// triggers once for each object, and each instance refers to its own
    /// object, not to the whole batch.
    pub fn per_object_events(&self, game: &GameState) -> Option<Vec<ZoneChangeEvent>> {
        // The publisher supplies the objects seen by trigger matching. A
        // meld has two origin snapshots on entry and two results on exit,
        // but a single permanent enters or leaves. Keep the entire event
        // intact in both directions so all component identities survive.
        if self.objects.len() < 2 {
            return None;
        }
        let snapshots = self.snapshots();
        let stable_id_of = |id: ObjectId| game.object(id).map(|object| object.stable_id);
        let mut events = Vec::with_capacity(self.objects.len());
        for (index, &object) in self.objects.iter().enumerate() {
            // Leave-the-battlefield events keep the old id; other events name
            // the destination object, whose snapshot is the pre-move object.
            let snapshot = snapshots
                .iter()
                .find(|snapshot| snapshot.object_id == object)
                .or_else(|| {
                    let stable_id = stable_id_of(object)?;
                    snapshots
                        .iter()
                        .find(|snapshot| snapshot.stable_id == stable_id)
                })
                .or_else(|| {
                    (snapshots.len() == self.objects.len())
                        .then(|| snapshots.get(index))
                        .flatten()
                })
                .cloned();
            let result_objects = if self.result_objects.is_empty() {
                Vec::new()
            } else {
                let by_identity = snapshot
                    .as_ref()
                    .map(|snapshot| {
                        self.result_objects
                            .iter()
                            .copied()
                            .filter(|&id| stable_id_of(id) == Some(snapshot.stable_id))
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                if !by_identity.is_empty() {
                    by_identity
                } else if self.result_objects.len() == self.objects.len() {
                    vec![self.result_objects[index]]
                } else {
                    Vec::new()
                }
            };
            let destinations = if result_objects.is_empty() { vec![object] } else { result_objects.clone() };
            let destination_snapshots = self.destination_snapshots.iter()
                .filter(|snapshot| destinations.contains(&snapshot.object_id)).cloned().collect();
            events.push(ZoneChangeEvent {
                objects: vec![object],
                result_objects,
                from: self.from,
                to: self.to,
                cause: self.cause.clone(),
                putting_player: self.putting_player,
                snapshots: snapshot.iter().cloned().collect(),
                snapshot,
                object_tags: self.object_tags.clone(),
                destination_snapshots,
                destination_emerge_sacrifices: self.destination_emerge_sacrifices.iter()
                    .filter(|(destination, _)| destinations.contains(destination))
                    .map(|(destination, receipt)| (*destination, receipt.clone())).collect(),
            });
        }
        Some(events)
    }

    /// Get the number of objects in this zone change.
    pub fn count(&self) -> usize {
        self.objects.len()
    }

    /// Return a new event with a different destination zone.
    pub fn with_destination(&self, to: Zone) -> Self {
        Self { to, ..self.clone() }
    }

    /// Check if this is a "dies" event (battlefield to graveyard).
    pub fn is_dies(&self) -> bool {
        self.from == Zone::Battlefield && self.to == Zone::Graveyard
    }

    /// Check if this is a "discard" event (hand to graveyard).
    pub fn is_discard(&self) -> bool {
        self.from == Zone::Hand && self.to == Zone::Graveyard
    }

    /// Check if this is a "mill" event (library to graveyard).
    pub fn is_mill(&self) -> bool {
        self.from == Zone::Library && self.to == Zone::Graveyard
    }

    /// Check if this is entering the battlefield.
    pub fn is_etb(&self) -> bool {
        self.to == Zone::Battlefield
    }

    /// Check if this is leaving the battlefield.
    pub fn is_ltb(&self) -> bool {
        self.from == Zone::Battlefield
    }

    /// Check if this is being exiled.
    pub fn is_exile(&self) -> bool {
        self.to == Zone::Exile
    }

    /// Check if this is entering a graveyard.
    pub fn is_to_graveyard(&self) -> bool {
        self.to == Zone::Graveyard
    }
}

impl GameEventType for ZoneChangeEvent {
    fn event_kind(&self) -> EventKind {
        EventKind::ZoneChange
    }

    fn affected_player(&self, game: &GameState) -> PlayerId {
        // Prefer the pre-change snapshot for LTB-style events, then the
        // destination object, then the event object.
        (self.from == Zone::Battlefield)
            .then(|| self.snapshot.as_ref().map(|snapshot| snapshot.controller))
            .flatten()
            .or_else(|| {
                self.destination_objects()
                    .first()
                    .and_then(|&id| game.object(id))
                    .map(|o| game.controller_of(o))
            })
            .or_else(|| {
                self.objects
                    .first()
                    .and_then(|&id| game.object(id))
                    .map(|o| game.controller_of(o))
            })
            .unwrap_or(game.turn.active_player)
    }

    fn trigger_player(&self) -> Option<PlayerId> {
        // A card put into a graveyard is "that player" = the card's owner, since
        // graveyards are per-owner ("a card is put into an opponent's graveyard,
        // … have that player lose 2 life"). The pre-change snapshot carries the
        // owner even after the object has moved.
        if self.to == Zone::Graveyard {
            return self
                .snapshot
                .as_ref()
                .or_else(|| self.snapshots.first())
                .map(|snapshot| snapshot.owner);
        }
        None
    }

    fn with_target_replaced(&self, _old: &Target, _new: &Target) -> Option<Box<dyn GameEventType>> {
        // Zone changes don't have redirectable targets
        None
    }

    fn source_object(&self) -> Option<ObjectId> {
        self.cause.source
    }

    fn object_id(&self) -> Option<ObjectId> {
        self.objects.first().copied()
    }

    fn display(&self) -> String {
        if self.objects.len() == 1 {
            format!("Move object from {} to {}", self.from, self.to)
        } else {
            format!(
                "Move {} objects from {} to {}",
                self.objects.len(),
                self.from,
                self.to
            )
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn snapshot(&self) -> Option<&ObjectSnapshot> {
        self.snapshot.as_ref()
    }

    fn snapshots(&self) -> Vec<&ObjectSnapshot> {
        ZoneChangeEvent::snapshots(self).iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::cause::CauseType;

    fn effect_zone_change(object: ObjectId, from: Zone, to: Zone) -> ZoneChangeEvent {
        ZoneChangeEvent::with_cause(object, from, to, EventCause::effect(), None)
    }

    #[test]
    fn test_zone_change_event_creation() {
        let event = effect_zone_change(ObjectId::from_raw(1), Zone::Hand, Zone::Battlefield);

        assert_eq!(event.from, Zone::Hand);
        assert_eq!(event.to, Zone::Battlefield);
        assert_eq!(event.objects.first().copied(), Some(ObjectId::from_raw(1)));
        assert_eq!(event.count(), 1);
    }

    #[test]
    fn test_zone_change_with_cause() {
        let cause = EventCause::from_effect(ObjectId::from_raw(99), PlayerId::from_index(0));
        let event = ZoneChangeEvent::with_cause(
            ObjectId::from_raw(1),
            Zone::Hand,
            Zone::Graveyard,
            cause,
            None,
        );

        assert_eq!(event.cause.cause_type, CauseType::Effect);
        assert_eq!(event.cause.source, Some(ObjectId::from_raw(99)));
    }

    #[test]
    fn test_zone_change_batch() {
        let objects = vec![
            ObjectId::from_raw(1),
            ObjectId::from_raw(2),
            ObjectId::from_raw(3),
        ];
        let event = ZoneChangeEvent::batch(
            objects.clone(),
            Zone::Library,
            Zone::Graveyard,
            EventCause::from_effect(ObjectId::from_raw(99), PlayerId::from_index(0)),
        );

        assert_eq!(event.objects, objects);
        assert_eq!(event.count(), 3);
        assert_eq!(event.objects.first().copied(), Some(ObjectId::from_raw(1)));
        assert!(event.is_mill());
    }

    #[test]
    fn per_object_events_pair_each_batch_member_with_its_own_result() {
        let mut game = GameState::new(vec!["A".into(), "B".into()], 20);
        let card = crate::card::CardBuilder::new(crate::CardId::new(), "Batch member")
            .card_types(vec![crate::CardType::Artifact])
            .build();
        let origins = [PlayerId(0), PlayerId(1)].map(|owner| {
            game.create_object_from_card(&card, owner, Zone::Battlefield)
        });
        let snapshots = origins.map(|id| ObjectSnapshot::from_object(game.object(id).unwrap(), &game));
        let results = origins.map(|id| game.move_object_by_effect(id, Zone::Graveyard).unwrap());
        let mut event = ZoneChangeEvent::batch_with_snapshots(
            origins.to_vec(),
            Zone::Battlefield,
            Zone::Graveyard,
            EventCause::effect(),
            snapshots.into_iter().rev().collect(),
        );
        event.result_objects = results.to_vec();
        // Once both results have left, the retained order still pairs the
        // original objects with the exact graveyard incarnations.
        for moved_again in [false, true] {
            if moved_again {
                for id in results {
                    game.move_object_by_effect(id, Zone::Exile).unwrap();
                }
            }
            let events = event.per_object_events(&game).unwrap();
            assert_eq!(events.len(), 2);
            for (index, single) in events.iter().enumerate() {
                assert_eq!(single.objects, [origins[index]]);
                assert_eq!(single.original_objects(), [origins[index]]);
                assert_eq!(single.destination_objects(), &[results[index]]);
            }
        }
    }

    #[test]
    fn test_zone_change_is_dies() {
        let dies_event =
            effect_zone_change(ObjectId::from_raw(1), Zone::Battlefield, Zone::Graveyard);
        assert!(dies_event.is_dies());
        assert!(dies_event.is_ltb());
        assert!(dies_event.is_to_graveyard());

        let not_dies_event = effect_zone_change(ObjectId::from_raw(1), Zone::Hand, Zone::Graveyard);
        assert!(!not_dies_event.is_dies());
        assert!(not_dies_event.is_discard());
    }

    #[test]
    fn test_zone_change_is_etb() {
        let etb_event = effect_zone_change(ObjectId::from_raw(1), Zone::Hand, Zone::Battlefield);
        assert!(etb_event.is_etb());

        let not_etb_event =
            effect_zone_change(ObjectId::from_raw(1), Zone::Battlefield, Zone::Graveyard);
        assert!(!not_etb_event.is_etb());
    }

    #[test]
    fn test_zone_change_is_exile() {
        let exile_event = effect_zone_change(ObjectId::from_raw(1), Zone::Battlefield, Zone::Exile);
        assert!(exile_event.is_exile());
        assert!(exile_event.is_ltb());
    }

    #[test]
    fn test_zone_change_with_destination() {
        let event = effect_zone_change(ObjectId::from_raw(1), Zone::Battlefield, Zone::Graveyard);

        let changed = event.with_destination(Zone::Exile);
        assert_eq!(changed.to, Zone::Exile);
        assert_eq!(changed.from, Zone::Battlefield);
    }

    #[test]
    fn test_zone_change_event_kind() {
        let event = effect_zone_change(ObjectId::from_raw(1), Zone::Hand, Zone::Battlefield);
        assert_eq!(event.event_kind(), EventKind::ZoneChange);
    }

    #[test]
    fn test_zone_change_display() {
        let single = effect_zone_change(ObjectId::from_raw(1), Zone::Hand, Zone::Battlefield);
        assert!(single.display().contains("Move object"));

        let batch = ZoneChangeEvent::batch(
            vec![ObjectId::from_raw(1), ObjectId::from_raw(2)],
            Zone::Library,
            Zone::Graveyard,
            EventCause::effect(),
        );
        assert!(batch.display().contains("2 objects"));
    }
    #[test]
    fn original_objects_read_origin_snapshots_when_etb_matching_names_destination() {
        for from in [Zone::Stack,Zone::Graveyard] {
            let owner=PlayerId(0);let mut game=GameState::new(vec!["A".into(),"B".into()],20);
            let card=crate::card::CardBuilder::new(crate::CardId::new(),"Independent movement origin")
                .card_types(vec![crate::CardType::Artifact]).build();
            let old=game.create_object_from_card(&card,owner,from);
            let to=if from==Zone::Stack{Zone::Graveyard}else{Zone::Battlefield};
            let new=game.move_object_by_effect(old,to).unwrap();
            let events=game.take_pending_trigger_events();
            let event=events.iter().find_map(|event|event.downcast::<ZoneChangeEvent>()).unwrap();
            assert_eq!(event.objects,vec![new],"actual nonbattlefield publisher exposes the destination for ETB matching");
            assert_eq!(event.original_objects(),vec![old],"origin identity remains independently authoritative");
            assert_ne!(old,new);
            let mut inconsistent=event.clone();inconsistent.snapshots[0].zone=Zone::Exile;
            assert!(inconsistent.original_objects().is_empty(),"wrong-zone LKI cannot silently become a destination identity");
        }
        let legacy=effect_zone_change(ObjectId::from_raw(77),Zone::Stack,Zone::Graveyard);
        assert_eq!(legacy.original_objects(),vec![ObjectId::from_raw(77)]);
    }

}
