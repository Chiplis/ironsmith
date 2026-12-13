//! Hidden cards a player has legitimately seen stay known to that player
//! after the view that showed them ends (a Thoughtseize look at a hand, a
//! scry, a face-down card's identity), for as long as the card is still the
//! same object in the same hidden place.
//!
//! The memory is presentation only and per local engine: it never feeds the
//! rules, a public checkpoint or a peer. Each entry re-validates against the
//! live game on every snapshot, so a card that changed zones (a new object,
//! CR 400.7), turned face up, or sat in a library that was shuffled since is
//! forgotten rather than tracked.
use super::*;
use std::sync::Arc;
use ui_snapshot::{LibraryMemoryRow, GameSnapshot, ViewedCardSnapshot};

#[derive(Clone, Debug)]
struct KnownHiddenCard {
    id: ObjectId,
    stable_id: StableId,
    zone: Zone,
    /// Hidden-info audit log length when the card was seen. A library card is
    /// only known while no shuffle of its owner's library happened since.
    audit_checkpoint: usize,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct HiddenCardMemory {
    known: HashMap<PlayerId, Vec<KnownHiddenCard>>,
}

fn tracked_zone(game: &GameState, id: ObjectId, zone: Zone) -> bool {
    match zone {
        Zone::Hand | Zone::Library => true,
        Zone::Exile | Zone::Battlefield => game.physical_card_is_face_down(id),
        _ => false,
    }
}

fn still_known(game: &GameState, card: &KnownHiddenCard) -> bool {
    let Some((object, zone)) = game.hidden_card_physical_object(card.id) else {
        return false;
    };
    if object.stable_id != card.stable_id
        || zone != card.zone
        || game.is_hidden_card_placeholder(card.id)
        || !tracked_zone(game, card.id, zone)
    {
        return false;
    }
    if card.zone != Zone::Library {
        return true;
    }
    // A rollback can shorten the log; nothing after that point is trusted.
    card.audit_checkpoint <= game.crypto_audit_checkpoint()
        && !game
            .crypto_audit_operations_since(card.audit_checkpoint)
            .iter()
            .any(|operation| matches!(operation,
                HiddenInfoOperation::LibraryShuffle { player, .. } if *player == object.owner))
}

/// Return the physical cards underneath a merged permanent, including a
/// face-down component covered by a face-up card (CR 731.2e).
pub(super) fn inspectable_merged_faces<'a>(
    game: &'a GameState, may_inspect: impl Fn(ObjectId) -> bool + Copy + 'a,
) -> impl Iterator<Item = (StableId, &'a ironsmith::object::Object)> + 'a {
    game.battlefield.iter().filter_map(move |&id| {
        let host = game.object(id)?.stable_id;
        Some((host, game.merged_permanent(host)?))
    }).flat_map(move |(host, merged)| {
        merged.components.iter().filter(move |component| {
            component.face_down && !game.is_hidden_card_placeholder(component.object.id)
                && may_inspect(component.object.id)
        }).map(move |component| (host, &component.destination_object))
    })
}

impl HiddenCardMemory {
    fn remember(&mut self, game: &GameState, viewer: PlayerId, id: ObjectId) {
        let Some((object, zone)) = game.hidden_card_physical_object(id) else {
            return;
        };
        // A player's own hand is always open to them.
        if !tracked_zone(game, id, zone)
            || game.is_hidden_card_placeholder(id)
            || (zone == Zone::Hand && game.controlling_player_for(object.owner) == viewer)
        {
            return;
        }
        let entry = KnownHiddenCard {
            id,
            stable_id: object.stable_id,
            zone,
            audit_checkpoint: game.crypto_audit_checkpoint(),
        };
        let known = self.known.entry(viewer).or_default();
        // Seeing a card again (after a shuffle) restarts its library window.
        known.retain(|card| card.id != id);
        known.push(entry);
    }

    fn remember_view(&mut self, game: &GameState, view: &ActiveViewedCards) {
        let viewers: Vec<PlayerId> = if view.public {
            game.players.iter().map(|player| player.id).collect()
        } else {
            vec![view.viewer]
        };
        for (index, card) in view.cards.iter().enumerate() {
            let id = view.resolved_object_id(game, index, *card);
            for viewer in &viewers {
                self.remember(game, *viewer, id);
            }
        }
    }

    /// Records everything the views and this snapshot show, then adds the
    /// perspective's still-valid memories to each owner's look cards, with
    /// zone and library position so the UI can place them.
    pub(crate) fn apply(
        &mut self,
        game: &GameState,
        views: &[&ActiveViewedCards],
        snapshot: &mut GameSnapshot,
    ) {
        let perspective = PlayerId::from_index(snapshot.perspective);
        for view in views {
            self.remember_view(game, view);
        }
        for player in &snapshot.players {
            for card in player.hand_cards.iter() {
                self.remember(game, perspective, ObjectId::from_raw(card.id));
            }
            for card in player.persistent_look_cards.iter() {
                self.remember(game, perspective, ObjectId::from_raw(card.id));
            }
        }
        if let Some(view) = &snapshot.viewed_cards {
            for card in &view.cards {
                self.remember(game, perspective, ObjectId::from_raw(card.id));
            }
        }
        for known in self.known.values_mut() {
            known.retain(|card| still_known(game, card));
        }
        self.known.retain(|_, known| !known.is_empty());

        // A spell is already on the stack during payment, before the
        // pending cast has a committed stack entry (CR 601.2a, 708.5).
        let face_down = game.battlefield.iter().copied()
            .chain(snapshot.stack_objects.iter().filter(|entry| entry.ability_kind.is_none())
                .filter_map(|entry| entry.inspect_object_id.map(ObjectId::from_raw)))
            .filter(|id| game.is_face_down(*id) && !game.is_hidden_card_placeholder(*id)
                && game.object(*id).is_some_and(|object| game.merged_permanent(object.stable_id).is_none())
                && game.physical_card_viewable_by(*id, perspective));
        let merged = inspectable_merged_faces(game, |id| game.physical_card_viewable_by(id, perspective))
            .map(|(_, object)| object.id);
        let mut seen = HashSet::new();
        let known_ids: Vec<_> = self.known.get(&perspective)
            .into_iter().flatten().map(|card| card.id).chain(face_down).chain(merged)
            .filter(|id| seen.insert(*id)).collect();

        for player in &mut snapshot.players {
            let owner = PlayerId::from_index(player.id);
            let Some(subject) = game.player(owner) else { continue; };
            let mut positions = game.known_library_positions(perspective, owner);
            if player.can_view_library_top && let Some(id) = subject.library.last() {
                positions.insert(*id, (0, 0));
            }
            let exact = |id: ObjectId| positions.get(&id).and_then(|(a,b)| (a == b).then_some(*a));
            // Aggregate before crossing the JS boundary. Neither row order nor
            // allocation IDs may identify a card within an unordered block.
            let mut inventory = std::collections::BTreeMap::new();
            for id in subject.library.iter() {
                let bounds = positions.get(id).copied();
                if game.is_hidden_card_placeholder(*id) || (perspective != owner && bounds.is_none()) { continue; }
                let Some(object) = game.object(*id) else { continue; };
                let key = (bounds, object.name.to_string(), exact(*id).map(|_| id.0));
                *inventory.entry(key).or_insert(0) += 1;
            }
            player.library_memory = inventory.into_iter().map(|((bounds, name, id), count)| {
                let (first, last) = bounds.unzip();
                LibraryMemoryRow { name, count, id, position: if first == last { first } else { None },
                    range_start:first, range_end:last }
            }).collect();
            if let Some(view) = &mut snapshot.viewed_cards {
                for card in &mut view.cards {
                    if card.zone.as_deref() == Some("library") && game.object(ObjectId::from_raw(card.id)).is_some_and(|o| o.owner == owner) {
                        card.position = exact(ObjectId::from_raw(card.id));
                    }
                }
            }
            let needs_position = player.persistent_look_cards.iter().any(|card| card.zone.as_deref() == Some("library"));
            let additions: Vec<_> = known_ids
                .iter()
                .filter_map(|id| game.hidden_card_physical_object(*id))
                .filter(|(object, _)| object.owner == owner)
                .filter(|(object, _)| !player.persistent_look_cards.iter().any(|card| card.id == object.id.0))
                .collect();
            if additions.is_empty() && !needs_position {
                continue;
            }
            let mut cards: Vec<Arc<ViewedCardSnapshot>> = player
                .persistent_look_cards
                .iter()
                .map(|card| {
                    let position = exact(ObjectId::from_raw(card.id));
                    if card.position == position {
                        card.clone()
                    } else {
                        Arc::new(ViewedCardSnapshot { position, ..card.as_ref().clone() })
                    }
                })
                .collect();
            for (object, zone) in additions {
                let mut card = if game.physical_card_is_face_down(object.id) {
                    ui_snapshot::inspected_face_snapshot(object)
                } else {
                    ui_snapshot::viewed_card_snapshot(object)
                };
                card.zone = Some(decision_zone_name(zone));
                card.position = exact(object.id);
                cards.push(Arc::new(card));
            }
            player.persistent_look_cards = Arc::new(cards);
        }
    }
}

impl WasmGame {
    pub(super) fn apply_hidden_card_memory(&mut self, snapshot: &mut GameSnapshot) {
        let game = self.pending_decision_game.as_deref().unwrap_or(&self.game);
        let views: Vec<&ActiveViewedCards> = self
            .active_viewed_cards
            .iter()
            .chain(self.active_audit_viewed_cards.iter())
            .collect();
        self.hidden_card_memory.apply(game, &views, snapshot);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot_with_memory(wasm: &mut WasmGame, viewer: PlayerId) -> GameSnapshot {
        let mut snapshot = GameSnapshot::from_game(
            &wasm.game, viewer, None, None, None, None, None, Vec::new(),
            wasm.active_viewed_cards.as_ref(), false, None, 0,
        );
        let views: Vec<&ActiveViewedCards> = wasm.active_viewed_cards.iter().collect();
        wasm.hidden_card_memory.apply(&wasm.game, &views, &mut snapshot);
        snapshot
    }

    fn private_view(wasm: &WasmGame, viewer: PlayerId, subject: PlayerId, zone: Zone, cards: Vec<ObjectId>) -> ActiveViewedCards {
        ActiveViewedCards {
            acknowledged_by: Vec::new(),
            viewer,
            subject,
            zone,
            card_stable_ids: stable_ids_for_viewed_cards(&wasm.game, &cards),
            cards,
            public: false,
            source: None,
            description: "Look".to_string(),
        }
    }

    fn known(snapshot: &GameSnapshot, owner: PlayerId) -> Vec<(String, Option<String>, Option<usize>)> {
        snapshot.players[owner.index()].persistent_look_cards.iter()
            .map(|card| (card.name.clone(), card.zone.clone(), card.position)).collect()
    }

    fn card(name: &str, id: u32) -> ironsmith::card::Card {
        ironsmith::card::CardBuilder::new(CardId::from_raw(id), name)
            .card_types(vec![CardType::Instant])
            .build()
    }

    #[test]
    fn a_hand_card_seen_once_stays_known_until_it_leaves_the_hand() {
        let mut wasm = WasmGame::new();
        let (alice, bob) = (PlayerId::from_index(0), PlayerId::from_index(1));
        let secret = wasm.game.create_object_from_card(&card("Bob's Secret", 91_001), bob, Zone::Hand);
        wasm.game.create_object_from_card(&card("Bob's Other Card", 91_002), bob, Zone::Hand);
        wasm.active_viewed_cards = Some(private_view(&wasm, alice, bob, Zone::Hand, vec![secret]));
        snapshot_with_memory(&mut wasm, alice);

        wasm.active_viewed_cards = None;
        let after = snapshot_with_memory(&mut wasm, alice);
        assert_eq!(known(&after, bob), vec![("Bob's Secret".to_string(), Some("hand".to_string()), None)]);
        // Bob never looked at his own hand through Alice's eyes.
        assert!(known(&snapshot_with_memory(&mut wasm, bob), bob).is_empty());

        wasm.game.remove_object(secret);
        assert!(known(&snapshot_with_memory(&mut wasm, alice), bob).is_empty());
    }

    #[test]
    fn library_cards_keep_their_order_until_the_library_is_shuffled() {
        let mut wasm = WasmGame::new();
        let (alice, bob) = (PlayerId::from_index(0), PlayerId::from_index(1));
        for (index, name) in ["Bottom", "Third", "Second", "Top"].into_iter().enumerate() {
            wasm.game.create_object_from_card(&card(name, 92_000 + index as u32), bob, Zone::Library);
        }
        let library = wasm.game.player(bob).unwrap().library.to_vec();
        let top_two = vec![library[library.len() - 1], library[library.len() - 2]];
        wasm.active_viewed_cards = Some(private_view(&wasm, alice, bob, Zone::Library, top_two.clone()));
        snapshot_with_memory(&mut wasm, alice);

        // Seeing a card (a search) teaches its name, never its slot.
        wasm.active_viewed_cards = None;
        let mut remembered = known(&snapshot_with_memory(&mut wasm, alice), bob);
        assert!(remembered.iter().all(|(_, _, position)| position.is_none()));

        // A look at the top records where those cards are.
        wasm.game.remember_library_group(alice, bob, &top_two, false);
        remembered = known(&snapshot_with_memory(&mut wasm, alice), bob);
        remembered.sort_by_key(|(_, _, position)| *position);
        assert_eq!(remembered, vec![
            ("Top".to_string(), Some("library".to_string()), Some(0)),
            ("Second".to_string(), Some("library".to_string()), Some(1)),
        ]);

        wasm.game.shuffle_player_library(bob);
        assert!(known(&snapshot_with_memory(&mut wasm, alice), bob).is_empty());
    }
}
