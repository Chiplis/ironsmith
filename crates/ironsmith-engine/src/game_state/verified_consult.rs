//! Library state for batched Verified-mode consultations ("reveal cards from
//! the top of your library until ..."). The decision flow lives in
//! `effects::verified_consult`; this file owns which cards an owner peek may
//! open and the re-randomization that erases what the peek taught the owner.
//!
//! Every input here is public on every peer: whether a card's identity is
//! still private, and which library positions some player is recorded as
//! knowing. The result is therefore identical on every peer.
use super::*;

impl GameState {
    /// Library cards of `owner` (top to bottom) whose identity is private and
    /// whose position no player is recorded as knowing. `None` when a peek is
    /// not offered:
    ///
    /// - fewer than two such cards (nothing to gain);
    /// - a known or public card sits below one of them. The re-randomization
    ///   keeps known cards in place by setting the top run aside, the same
    ///   shuffle-then-reinsert shape tutors use, so every kept card must be
    ///   above every peeked card;
    /// - a top-of-library reveal could apply: each new top card would become
    ///   public mid-consultation.
    pub fn verified_consult_peek_candidates(&self, owner: PlayerId) -> Option<Vec<ObjectId>> {
        let player = self.player(owner)?;
        let known: HashSet<ObjectId> = self
            .metadata
            .library_knowledge
            .iter()
            .filter(|((_, subject), _)| *subject == owner)
            .flat_map(|(_, groups)| groups.iter().flat_map(|group| group.member_ids()))
            .collect();
        let mut peekable = Vec::new();
        for &id in player.library.iter().rev() {
            if self.hidden_identity_is_private(id) && !known.contains(&id) {
                peekable.push(id);
            } else if !peekable.is_empty() {
                return None;
            }
        }
        if peekable.len() < 2 || self.library_top_reveal_sources_may_exist() {
            return None;
        }
        Some(peekable)
    }

    /// After an owner peek, re-randomize the peeked cards still hidden in the
    /// library and keep every other card at its exact position. This is not a
    /// shuffle under the rules (CR 701.24): no shuffle event, no shuffle
    /// trigger. It only restores what nobody knew before the peek, so the
    /// owner leaves the resolution knowing no more than paper rules allow.
    ///
    /// In Verified mode the random part is a jointly proven ziffle shuffle,
    /// so the owner cannot stack it.
    pub(crate) fn rerandomize_after_verified_consult_peek(
        &mut self,
        owner: PlayerId,
        peeked: &[ObjectId],
    ) -> Result<bool, String> {
        let Some(library) = self.player(owner).map(|player| player.library.to_vec()) else {
            return Ok(false);
        };
        let still_hidden: HashSet<ObjectId> = peeked
            .iter()
            .copied()
            .filter(|id| library.contains(id) && self.hidden_identity_is_private(*id))
            .collect();
        if still_hidden.len() < 2 {
            return Ok(false);
        }
        // Bottom to top, as `shuffle_library_except_then_insert_from_top`
        // splices them back.
        let kept: Vec<ObjectId> = library
            .iter()
            .copied()
            .filter(|id| !still_hidden.contains(id))
            .collect();
        let kept_from = library.len() - kept.len();
        if library[kept_from..] != kept[..] {
            return Err("a kept library card lies below a peeked card".into());
        }
        // The random part forgets every recorded position in this library;
        // the kept cards keep their objects and positions, so they keep it.
        let saved: Vec<_> = self
            .metadata
            .library_knowledge
            .iter()
            .filter(|((_, subject), _)| *subject == owner)
            .map(|(key, groups)| (*key, groups.clone()))
            .collect();
        self.shuffle_library_except_then_insert_from_top(
            owner,
            &kept,
            1,
            "cards seen by a verified consultation peek re-randomized",
        );
        for (key, mut groups) in saved {
            for group in groups.iter_mut() {
                group.retain_members(&kept);
            }
            groups.retain(|group| !group.is_empty());
            if !groups.is_empty() {
                self.metadata.library_knowledge.insert(key, groups);
            }
        }
        Ok(true)
    }
}
