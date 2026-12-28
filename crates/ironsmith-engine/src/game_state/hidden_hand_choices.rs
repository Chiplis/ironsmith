//! Choices among cards in a hidden hand in peer (mental-poker) matches.
//!
//! Every peer runs its own engine. The owner of a hidden hand card knows its
//! identity; the other peers hold a "Hidden Card" placeholder with no
//! characteristics. A choice such as "put a creature card from your hand onto
//! the battlefield" therefore sees real matches on the owner and nothing on the
//! other peers. Anything decided from that filter result — whether a prompt
//! exists, its bounds, auto-picking a lone candidate, skipping an empty choice —
//! desyncs the positional decision stream.
//!
//! The rule used here mirrors hidden library searches:
//!
//! * Whether a choice "depends on hidden identity" is judged only from facts
//!   every peer shares: the filter states a quality (CR 701.19b) and the hand
//!   holds cards tracked by the mental-poker layer (`hidden_card_info`, which is
//!   created for every dealt card on every peer and survives the owner's
//!   private opening).
//! * Such a choice is always offered, may be completed partially, and is never
//!   auto-picked or skipped because of the local filter result.
//! * Peers offer placeholders (whose filter result they cannot evaluate) next to
//!   the cards they know match. A chosen placeholder is recorded as an
//!   obligation and checked against the filter once its identity is opened
//!   (the chosen card normally becomes public right away: it moves to a public
//!   zone or is revealed, and the peer front end opens command-referenced cards
//!   before replaying the command, so the choice is validated by the replay
//!   itself). A cheating choice of a non-matching card is rejected either way.

use super::{GameState, MergedPermanentComponentState};
use crate::filter::{FilterContext, ObjectFilter, ObjectFilterExt as _};
use crate::ids::{ObjectId, PlayerId, StableId};
use crate::object::Object;
use crate::zone::Zone;

/// A pending check on a card whose identity was hidden from this peer when a
/// public decision depended on it. It is evaluated once the card is opened
/// (cast, discarded, revealed, moved to a public zone, or disclosed at the end
/// of the match) against the opened card's printed characteristics.
///
/// The ledger is shared: every peer records every claim, identically and in
/// the same order, whether it holds a placeholder for the card or knows it
/// (the owner, or a peer the card was privately revealed to). Only the checks
/// differ: a peer checks a claim whenever it opens the card. Every entry is a
/// public fact about a tracked card, and `filter_ctx` is recorded in public
/// claim form (see `GameState::public_claim_filter_context`), so the ledger
/// leaks no hidden identity and is byte-identical on every peer: it is part of
/// the public audit checkpoint.
///
/// Entries leave the ledger only at symmetric points: when the card leaves a
/// public zone face up (every peer had to open it there), when a claim
/// subject that is no longer marked enters a library, or through a checkpoint
/// restore. Opening a card never removes a claim, because openings are not
/// symmetric (private reveals, an owner re-opening its own cards).
#[derive(Debug, Clone)]
pub struct HiddenIdentityObligation {
    pub stable_id: StableId,
    /// The card's owner (public).
    pub owner: PlayerId,
    /// The zone the card was in when the claim was made; the check evaluates
    /// the opened card there.
    pub zone: Zone,
    pub filter: ObjectFilter,
    pub filter_ctx: FilterContext,
    pub description: String,
    pub check: HiddenIdentityCheck,
    /// Set once the card entered a library while the claim was pending: the
    /// key of the [`HiddenLibraryAnchor`] naming the physical card's durable
    /// ziffle ciphertext. From then on the claim no longer follows the
    /// object's stable id (a reshuffle breaks the placeholder-to-card link) and
    /// is checked against the anchor's end-of-match disclosure instead.
    pub library_anchor: Option<String>,
}

impl HiddenIdentityObligation {
    /// Whether this entry still follows the object with `stable_id`.
    fn follows(&self, stable_id: StableId) -> bool {
        self.library_anchor.is_none() && self.stable_id == stable_id
    }

    /// Whether two entries record the same claim (checkpoint merges).
    pub fn same_claim(&self, other: &Self) -> bool {
        self.stable_id == other.stable_id
            && self.owner == other.owner
            && self.zone == other.zone
            && self.check == other.check
            && self.description == other.description
            && self.library_anchor == other.library_anchor
            && self.filter == other.filter
    }
}

/// The durable reference of a hidden card that entered a library while a
/// claim about it was pending (see `anchor_hidden_card_entering_library`).
///
/// Peers never know a placeholder's deck-manifest slot (the ziffle shuffles
/// exist to hide it), but they do know the public ziffle position the card
/// was dealt from: `ziffle:<deck hash>:<position>`, a ciphertext in a verified
/// ceremony record that later shuffles never change. At the end of the match
/// the owner must open that ciphertext (every seat provides its reveal token;
/// the game is over, so revealing is harmless) and every peer checks the
/// anchored claims against the opened card, wherever the card went after it
/// entered the library.
///
/// Anchors are recorded identically on every peer: only public facts decide
/// whether a card is a claim subject.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HiddenLibraryAnchor {
    pub owner: PlayerId,
    /// The library object the card became (bookkeeping for disclosure
    /// reports only; it may no longer exist).
    pub object_id: ObjectId,
    pub slot: u16,
    pub commitment: String,
    pub origin_slot: Option<u16>,
    pub origin_commitment: Option<String>,
    pub public_slot: Option<u16>,
    pub public_commitment: Option<String>,
    /// The printed name, when this engine knew the card as it entered the
    /// library (the owner's engine). Never exported to other perspectives.
    pub known_name: Option<String>,
}

impl HiddenLibraryAnchor {
    /// The durable key of the anchored ciphertext: its public ziffle position
    /// commitment when the card had one, else its deck-manifest slot (a card
    /// never shuffled still sits at its committed manifest slot).
    pub fn key(&self) -> String {
        match self.public_commitment.as_deref() {
            Some(commitment) if !commitment.is_empty() => {
                format!("{}:{commitment}", self.owner.index())
            }
            _ => format!(
                "{}:slot:{}:{}",
                self.owner.index(),
                self.slot,
                self.commitment
            ),
        }
    }
}

/// What an obligation claims about the hidden card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HiddenIdentityCheck {
    /// The card was chosen for the filter, so it must match it.
    Matches,
    /// The owner withheld the card from a forced reveal or claimed it was
    /// not a match ("reveal every creature card", "no creature card to
    /// discard"), so it must not match the filter.
    ///
    /// Limit: the filter is re-evaluated against the card's printed
    /// characteristics with the recorded filter context; qualities that
    /// depended on transient state at the time of the claim (effects that
    /// modified the card in hand, dynamic values that changed since) are
    /// judged as they stand when the card is opened.
    DoesNotMatch,
    /// The card was cast face down with this public kind, so its printed
    /// abilities must include that keyword (CR 702.37a, 702.168a).
    CastFaceDown(FaceDownCastKind),
    /// The card was foretold face down, so its printed alternative costs must
    /// contain foretell. Kept on every peer until the card is opened.
    Foretell,
    ExilePreparation { method_index: usize, preparation: crate::alternative_cast::ExilePreparation },
}

/// The public kind of a face-down cast (CR 702.37, 702.37b, 702.168).
///
/// A face-down cast command carries it, so every peer (including those that
/// hold only a hidden-card placeholder) agrees the cast is legal and whether
/// the face-down spell has disguise's ward {2}. Peers holding a placeholder
/// record it as a [`HiddenIdentityCheck::CastFaceDown`] obligation checked
/// when the card is opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FaceDownCastKind {
    Morph,
    Megamorph,
    Disguise,
    Defined { ward: bool },
    /// Cast face down through an effect's permission ("you may cast that
    /// card face down as a 2/2 creature spell", see
    /// [`FaceDownCastPermission`]) rather than a printed keyword. `source` is
    /// the permission's public source; the claim checked once the card opens
    /// is the permission's filter.
    Permission {
        source: ObjectId,
    },
}

/// Wire name of [`FaceDownCastKind::Permission`].
pub const FACE_DOWN_CAST_PERMISSION_KIND: &str = "permission";

impl FaceDownCastKind {
    pub fn grants_ward(self) -> bool { matches!(self, Self::Disguise | Self::Defined { ward: true }) }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Morph => "morph",
            Self::Megamorph => "megamorph",
            Self::Disguise => "disguise",
            Self::Defined { ward: false } => "defined-face-down",
            Self::Defined { ward: true } => "defined-face-down-ward",
            Self::Permission { .. } => FACE_DOWN_CAST_PERMISSION_KIND,
        }
    }

    /// Parse a printed face-down cast kind. A permission kind also needs its
    /// source; see [`FaceDownCastKind::from_wire`].
    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "morph" => Some(Self::Morph),
            "megamorph" => Some(Self::Megamorph),
            "disguise" => Some(Self::Disguise),
            "defined-face-down" => Some(Self::Defined { ward: false }),
            "defined-face-down-ward" => Some(Self::Defined { ward: true }),
            _ => None,
        }
    }

    /// Parse the public kind a face-down cast command carries.
    pub fn from_wire(name: &str, permission_source: Option<ObjectId>) -> Option<Self> {
        if name
            .trim()
            .eq_ignore_ascii_case(FACE_DOWN_CAST_PERMISSION_KIND)
        {
            return permission_source.map(|source| Self::Permission { source });
        }
        Self::from_name(name)
    }

    /// The permission source of a permission kind.
    pub fn permission_source(self) -> Option<ObjectId> {
        match self {
            Self::Permission { source } => Some(source),
            _ => None,
        }
    }

    fn of_static_ability(ability: &crate::static_abilities::StaticAbility) -> Option<Self> {
        ability.turn_face_up_cost()?;
        Some(if let Some(ward) = ability.defined_face_down_ward() {
            Self::Defined { ward }
        } else if ability.is_disguise() {
            Self::Disguise
        } else if ability.is_megamorph() {
            Self::Megamorph
        } else {
            Self::Morph
        })
    }

    /// The face-down cast kind `abilities` allow: the first morph, megamorph,
    /// or disguise ability.
    pub fn of_abilities(abilities: &[crate::ability::Ability]) -> Option<Self> {
        abilities.iter().find_map(|ability| match &ability.kind {
            crate::ability::AbilityKind::Static(static_ability) => {
                Self::of_static_ability(static_ability)
            }
            _ => None,
        })
    }

    /// Whether `abilities` include an ability of this kind. A permission kind
    /// is never satisfied by printed abilities: its claim is recorded as the
    /// permission's filter instead.
    fn is_allowed_by(self, abilities: &[crate::ability::Ability]) -> bool {
        if matches!(self, Self::Permission { .. }) {
            return false;
        }
        abilities.iter().any(|ability| match &ability.kind {
            crate::ability::AbilityKind::Static(static_ability) => {
                Self::of_static_ability(static_ability) == Some(self)
            }
            _ => false,
        })
    }
}

/// An effect's permission to cast cards face down as 2/2 creature spells
/// without a printed morph, megamorph, or disguise ("you may cast creature
/// spells face down", "you may cast that card face down as a 2/2 creature
/// spell", Illusionary Mask). CR 708.4: the spell is cast face down with the
/// face-down characteristics of CR 708.2, for {3} (CR 702.37c) unless the
/// permission says otherwise.
///
/// Every field is public, so the permission is identical on every peer. A
/// face-down cast through it carries [`FaceDownCastKind::Permission`] with
/// the permission's source; peers that hold only a placeholder accept the
/// cast from that public claim and record the permission's `filter` as a
/// [`HiddenIdentityCheck::Matches`] obligation checked once the card opens.
#[derive(Debug, Clone, PartialEq)]
pub struct FaceDownCastPermission {
    /// The object whose effect grants the permission.
    pub source: ObjectId,
    /// The player who may cast face down.
    pub player: PlayerId,
    /// The zone the cards are cast from.
    pub zone: Zone,
    /// The cards the permission covers ("creature card").
    pub filter: ObjectFilter,
    /// Public description used in obligation reports.
    pub description: String,
    /// The permission ends when its source leaves the battlefield (a static
    /// ability's grant).
    pub requires_source_on_battlefield: bool,
    /// The permission ends after this turn number (an "until end of turn"
    /// effect), if set.
    pub expires_after_turn: Option<u32>,
    /// The permission is used up by one face-down cast.
    pub single_use: bool,
}

impl FaceDownCastPermission {
    fn filter_context(&self) -> FilterContext {
        FilterContext::new(self.player).with_source(self.source)
    }
}

/// A "reveal the first card you draw each turn" reveal (Primitive Etchings,
/// Keranos, God-Eternal Kefnet, ...) whose drawn card was private when drawn.
///
/// The reveal's own "whenever you reveal a creature card this way" trigger
/// reads the card's characteristics, which peers holding a placeholder do not
/// know. Draw-step draws cannot pause for the owner's answer mid-step, so the
/// reveal is deferred to the draw reveal windows answered before triggers are
/// put on the stack: the owner reveals the card publicly (the peer front end
/// opens it on every peer before replaying the answer) and only then is the
/// reveal event emitted and its triggers checked, identically on every peer.
#[derive(Debug, Clone, PartialEq)]
pub struct PendingAutomaticDrawReveal {
    pub player: PlayerId,
    pub card: ObjectId,
    /// The permanent whose static ability reveals the card.
    pub source: ObjectId,
    /// "You may reveal ..." (the owner may decline).
    pub optional: bool,
    pub occurrence: crate::events::other::FirstDrawRevealOccurrence,
    pub source_snapshot: crate::snapshot::ObjectSnapshot,
}

/// Late discovery from an opened card observes the original draw, rather than
/// manufacturing another action with a new occurrence and lost draw context.
#[derive(Debug, Clone)]
pub(crate) struct PendingDrawReveal {
    pub announcement_deferred: bool,
    pub player: PlayerId,
    pub card: ObjectId,
    pub event: crate::triggers::TriggerEvent,
}

/// A pending disclosure retains the observation policy of the action that
/// scheduled it. Opening a hidden identity remains necessary even when setup
/// suppresses history and triggers; postponement must not change that policy.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct DeferredAutomaticDrawReveal {
    pub reveal: PendingAutomaticDrawReveal,
    pub parent_provenance: crate::provenance::ProvNodeId,
    pub observations_suppressed: bool,
}

/// Prefix of every obligation violation message. The peer front end treats
/// failures carrying it as a detected cheat.
pub const HIDDEN_IDENTITY_VIOLATION_PREFIX: &str = "Hidden identity obligation violated";

/// Whether `filter` states a quality of the card itself (CR 701.19b) rather
/// than naming objects already known to every peer (specific or tagged
/// objects, the source).
fn filter_depends_on_card_identity(filter: &ObjectFilter) -> bool {
    (filter.has_search_stated_quality() || filter.distinct_names || filter.shares_name || filter.shares_color)
        && filter.specific.is_none()
        && !filter.source
        && filter.tagged_constraints.is_empty()
        && !filter
            .any_of
            .iter()
            .any(|branch| branch.specific.is_some() || !branch.tagged_constraints.is_empty())
}

/// The part of `filter` that does not depend on card identity.
pub(crate) fn identity_free_filter(filter: &ObjectFilter) -> ObjectFilter {
    let mut generic = ObjectFilter::default();
    generic.zone = filter.zone;
    generic.owner = filter.owner.clone();
    generic.controller = filter.controller.clone();
    generic
}

/// Receipt equality is public evidence; a native graph allocation ordinal is
/// not. One claim context shares these labels across all of its outcomes and
/// recursive original results. Traversal order, rather than native allocation
/// order or HashMap iteration, determines the public first-occurrence labels.
#[derive(Default)]
struct PublicClaimReceiptIds {
    native_to_public: std::collections::HashMap<crate::provenance::ProvNodeId, crate::provenance::ProvNodeId>,
    // This private scratch allocator only constructs opaque representable IDs.
    // Its nodes never enter the game's graph or any serialized gameplay state.
    labels: crate::provenance::ProvenanceGraph,
}

impl PublicClaimReceiptIds {
    fn project(&mut self, native: crate::provenance::ProvNodeId) -> crate::provenance::ProvNodeId {
        // Preserve the unavailable/default sentinel; it is not evidence of a
        // newly identified receipt. Missing facts are never manufactured here.
        if native == crate::provenance::ProvNodeId::default() {
            return native;
        }
        if let Some(public) = self.native_to_public.get(&native) {
            return *public;
        }
        let public = self.labels.alloc_root_event(crate::events::EventKind::DamagePrevented);
        self.native_to_public.insert(native, public);
        public
    }
}

/// An effect outcome in public claim form (see
/// `GameState::public_claim_filter_context`).
fn public_claim_outcome(
    outcome: &crate::effect::EffectOutcome,
    hidden_match: bool,
    receipt_ids: &mut PublicClaimReceiptIds,
) -> crate::effect::EffectOutcome {
    use crate::effect::ExecutionFact;
    fn public_snapshot(
        snapshot: &crate::snapshot::ObjectSnapshot,
        hidden: bool,
    ) -> crate::snapshot::ObjectSnapshot {
        let mut public = if hidden && (snapshot.zone.is_hidden() || snapshot.face_down) {
            let mut public = crate::snapshot::ObjectSnapshot::public_placeholder(
                snapshot.object_id,
                snapshot.stable_id,
                snapshot.owner,
                snapshot.controller,
                snapshot.zone,
            );
            public.discard_characteristics_undefined = snapshot.discard_characteristics_undefined;
            public.kind = snapshot.kind;
            public.is_token = snapshot.is_token;
            public.face_down = snapshot.face_down;
            public.tapped = snapshot.tapped;
            public.attacking = snapshot.attacking;
            public.counters = snapshot.counters.clone();
            public.attached_to = snapshot.attached_to;
            public.attachments = snapshot.attachments.clone();
            public.is_commander = snapshot.is_commander;
            public
        } else {
            snapshot.clone()
        };
        public.strip_to_public_claim_form();
        public.paid_optional_cost_objects = public.paid_optional_cost_objects.iter().map(|(tag, snapshots)| (tag.clone(), snapshots.iter().map(|snapshot| public_snapshot(snapshot, hidden)).collect())).collect();
        public.chosen_object = public
            .chosen_object
            .take()
            .map(|snapshot| Box::new(public_snapshot(&snapshot, hidden)));
        public.attachment_snapshots = public
            .attachment_snapshots
            .iter()
            .map(|snapshot| public_snapshot(snapshot, hidden))
            .collect();
        public.mana_sources_spent_to_cast = public
            .mana_sources_spent_to_cast
            .iter()
            .map(|snapshot| public_snapshot(snapshot, hidden))
            .collect();
        public
    }
    let memory =
        |snapshot: &crate::snapshot::ObjectSnapshot| public_snapshot(snapshot, hidden_match);
    let execution_facts = outcome
        .execution_facts
        .iter()
        .map(|fact| match fact {
            ExecutionFact::PreventedDamageReceipt { receipt, amount } => ExecutionFact::PreventedDamageReceipt {
                receipt: receipt_ids.project(*receipt),
                amount: *amount,
            },
            ExecutionFact::ResultObjectMemory(memories) => {
                ExecutionFact::ResultObjectMemory(memories.iter().map(memory).collect())
            }
            ExecutionFact::ChosenObjectMemory(memories) => {
                ExecutionFact::ChosenObjectMemory(memories.iter().map(memory).collect())
            }
            ExecutionFact::AffectedObjectMemory(memories) => {
                ExecutionFact::AffectedObjectMemory(memories.iter().map(memory).collect())
            }
            ExecutionFact::OriginalSacrificeObjects(memories) => {
                ExecutionFact::OriginalSacrificeObjects(memories.iter().map(memory).collect())
            }
            ExecutionFact::OriginalZoneMoveCards(memories) => {
                ExecutionFact::OriginalZoneMoveCards(memories.iter().map(memory).collect())
            }
            ExecutionFact::RevealedCards(memories) => {
                ExecutionFact::RevealedCards(memories.iter().map(memory).collect())
            }
            ExecutionFact::PlayerAffectedObjectMemory(entries) => {
                ExecutionFact::PlayerAffectedObjectMemory(
                    entries
                        .iter()
                        .map(|(player, memories)| (*player, memories.iter().map(memory).collect()))
                        .collect(),
                )
            }
            ExecutionFact::ActionObjects {
                action,
                player,
                objects,
            } => ExecutionFact::ActionObjects {
                action: *action,
                player: *player,
                objects: objects.iter().map(memory).collect(),
            },
            ExecutionFact::CardsPutIntoHand { player, cards } => ExecutionFact::CardsPutIntoHand {
                player: *player,
                cards: cards.iter().map(memory).collect(),
            },
            other => other.clone(),
        })
        .collect();
    crate::effect::EffectOutcome {
        status: outcome.status,
        value: outcome.value.clone(),
        events: Vec::new(),
        execution_facts,
        instruction_result: outcome.instruction_result.as_deref().map(|original|
            Box::new(public_claim_outcome(original, hidden_match, receipt_ids))),
    }
}

impl GameState {
    /// Whether a hand card's identity is tracked by the mental-poker layer,
    /// i.e. it is (or was) hidden from at least one peer. This is the same on
    /// every peer, unlike "do I know this card".
    pub(crate) fn is_hidden_tracked_hand_card(&self, id: ObjectId) -> bool {
        self.hidden_card_info(id).is_some()
            && self
                .object(id)
                .is_some_and(|object| object.zone == Zone::Hand)
    }

    /// Whether choosing hand cards with `filter` among `hand_ids` depends on
    /// identities that some peer cannot see. Symmetric across peers.
    pub(crate) fn hand_choice_depends_on_hidden_identity(
        &self,
        filter: &ObjectFilter,
        hand_ids: impl IntoIterator<Item = ObjectId>,
    ) -> bool {
        filter_depends_on_card_identity(filter)
            && hand_ids
                .into_iter()
                .any(|id| self.is_hidden_tracked_hand_card(id))
    }

    /// Whether a choice of hand cards with `filter` (any player's hand, the
    /// filter's owner/controller restricting it) depends on hidden identity.
    /// Symmetric across peers.
    pub(crate) fn hidden_hand_choice_for_filter(
        &self,
        filter: &ObjectFilter,
        filter_ctx: &FilterContext,
    ) -> bool {
        if filter.zone != Some(Zone::Hand) || !filter_depends_on_card_identity(filter) {
            return false;
        }
        let generic = identity_free_filter(filter);
        self.players
            .iter()
            .flat_map(|player| player.hand.iter().copied())
            .filter(|id| self.is_hidden_tracked_hand_card(*id))
            .any(|id| {
                self.object(id)
                    .is_some_and(|object| generic.matches(object, filter_ctx, self))
            })
    }

    /// Every player's hand cards, for callers that restrict by filter.
    pub(crate) fn all_hand_card_ids(&self) -> Vec<ObjectId> {
        self.players
            .iter()
            .flat_map(|player| player.hand.iter().copied())
            .collect()
    }

    /// Placeholders among `hand_ids` that pass the identity-free part of
    /// `filter`. Their full filter result is unknown locally, so they stay
    /// choosable (the owner, who knows them, never sees placeholders).
    pub(crate) fn hidden_hand_placeholder_candidates(
        &self,
        filter: &ObjectFilter,
        filter_ctx: &FilterContext,
        hand_ids: impl IntoIterator<Item = ObjectId>,
    ) -> Vec<ObjectId> {
        let generic = identity_free_filter(filter);
        hand_ids
            .into_iter()
            .filter(|id| self.is_hidden_card_placeholder(*id))
            .filter(|id| {
                self.object(*id).is_some_and(|object| {
                    object.zone == Zone::Hand && generic.matches(object, filter_ctx, self)
                })
            })
            .collect()
    }

    /// Sideboard placeholders (private decklists) that pass the identity-free
    /// part of `filter`, kept choosable for the same reason as hand ones: a
    /// wish chooses among cards only their owner can see.
    pub(crate) fn hidden_outside_game_placeholder_candidates(
        &self,
        filter: &ObjectFilter,
        filter_ctx: &FilterContext,
        ids: impl IntoIterator<Item = ObjectId>,
    ) -> Vec<ObjectId> {
        let generic = identity_free_filter(filter);
        ids.into_iter()
            .filter(|id| self.is_hidden_card_placeholder(*id))
            .filter(|id| {
                self.object(*id).is_some_and(|object| {
                    object.zone == Zone::OutsideGame && generic.matches(object, filter_ctx, self)
                })
            })
            .collect()
    }

    /// Placeholders among `ids` that a cost or legality check must treat as
    /// matching hand cards: the filter states a quality of hidden hand cards
    /// this peer cannot evaluate, and the owner (who never sees placeholders)
    /// may be paying with one of them. The chosen card is opened before the
    /// payment replays, so it is validated then. Empty unless the choice
    /// depends on hidden identity.
    pub(crate) fn hidden_hand_payable_placeholders(
        &self,
        filter: &ObjectFilter,
        filter_ctx: &FilterContext,
        ids: impl IntoIterator<Item = ObjectId>,
    ) -> Vec<ObjectId> {
        let hand: Vec<ObjectId> = ids
            .into_iter()
            .filter(|id| {
                self.object(*id)
                    .is_some_and(|object| object.zone == Zone::Hand)
            })
            .collect();
        if !self.hand_choice_depends_on_hidden_identity(filter, hand.iter().copied()) {
            return Vec::new();
        }
        self.hidden_hand_placeholder_candidates(filter, filter_ctx, hand)
    }

    /// Whether `id`'s identity is hidden from some player right now, judged
    /// only from facts every peer shares: the card is tracked by the
    /// mental-poker layer, was not opened by an owner-answered public reveal,
    /// and sits in a hidden zone or face down. A peer that happens to know
    /// the card (its owner, a peer it was privately revealed to) answers the
    /// same as a peer holding a placeholder.
    pub(crate) fn claim_identity_is_private(&self, id: ObjectId) -> bool {
        self.hidden_card_info(id).is_some()
            && !self.is_publicly_revealed_hidden_card(id)
            && self.object(id).is_some_and(|object| {
                object.zone.is_hidden() || self.is_face_down(id) || self.is_prepared_face_down(id)
            })
    }

    /// Whether this match tracks hidden cards at all (peer matches). Symmetric.
    pub(crate) fn tracks_hidden_cards(&self) -> bool {
        !self.auxiliary_tracking.hidden_cards.is_empty()
    }

    /// `ctx` in public claim form: the form in which it is recorded in the
    /// shared obligation ledger (identical on every peer, safe to publish).
    ///
    /// * Plain fields (players, source id, X, ...) are public and kept.
    /// * Every snapshot (source, targets, tagged objects, nested chosen /
    ///   mana-source / attachment snapshots) of an object that was in a
    ///   hidden zone or face down is replaced by
    ///   [`ObjectSnapshot::public_placeholder`], i.e. exactly what a peer
    ///   holding a placeholder knows. A hidden-zone card every peer opened
    ///   through an owner-answered public reveal and that is still the same
    ///   object in the same zone is re-snapshotted from the live object
    ///   instead (every peer knows it).
    /// * Compiled abilities, secretly chosen subtypes and card-definition ids
    ///   are dropped from every snapshot: abilities have no wire encoding, a
    ///   secret choice is private, and `CardId`s are allocated per engine in
    ///   load order (names keep the identity). A claim whose filter reads a
    ///   context object's abilities is therefore judged without them,
    ///   identically on every peer.
    /// * Effect outcomes keep their status, value and execution facts; events
    ///   are dropped and object memories of hidden-zone objects are reduced
    ///   to identity, ownership and zone. Prevention receipt IDs become
    ///   context-local first-occurrence labels, preserving aliases across
    ///   sorted effect outcomes and recursive original results.
    ///
    /// Outside peer matches (no hidden cards) nothing is ever recorded, so
    /// this never runs there.
    ///
    /// [`ObjectSnapshot::public_placeholder`]: crate::snapshot::ObjectSnapshot::public_placeholder
    pub(crate) fn public_claim_filter_context(&self, ctx: &FilterContext) -> FilterContext {
        let hidden_match = self.tracks_hidden_cards();
        let mut public = ctx.clone();
        public.source_snapshot = ctx
            .source_snapshot
            .as_ref()
            .map(|snapshot| self.public_claim_snapshot(snapshot, hidden_match));
        public.target_objects = ctx
            .target_objects
            .iter()
            .map(|snapshot| self.public_claim_snapshot(snapshot, hidden_match))
            .collect();
        public.tagged_objects = ctx
            .tagged_objects
            .iter()
            .map(|(tag, snapshots)| {
                (
                    tag.clone(),
                    snapshots
                        .iter()
                        .map(|snapshot| self.public_claim_snapshot(snapshot, hidden_match))
                        .collect(),
                )
            })
            .collect();
        let mut outcomes = ctx.effect_outcomes.iter().collect::<Vec<_>>();
        outcomes.sort_unstable_by_key(|(id, _)| id.0);
        let mut receipt_ids = PublicClaimReceiptIds::default();
        public.effect_outcomes = outcomes.into_iter()
            .map(|(id, outcome)| (*id, public_claim_outcome(outcome, hidden_match, &mut receipt_ids)))
            .collect();
        public
    }

    fn public_claim_snapshot(
        &self,
        snapshot: &crate::snapshot::ObjectSnapshot,
        hidden_match: bool,
    ) -> crate::snapshot::ObjectSnapshot {
        use crate::snapshot::ObjectSnapshot;
        let private = hidden_match && (snapshot.zone.is_hidden() || snapshot.face_down);
        let mut public = if snapshot.discard_characteristics_undefined || !private {
            snapshot.clone()
        } else if let Some(live) = self.object(snapshot.object_id).filter(|live| {
            live.stable_id == snapshot.stable_id
                && live.zone == snapshot.zone
                && live.zone.is_hidden()
                && self.is_publicly_revealed_hidden_card(live.id)
                && !self.is_face_down(live.id)
        }) {
            ObjectSnapshot::from_object(live, self)
        } else {
            let mut placeholder = ObjectSnapshot::public_placeholder(
                snapshot.object_id,
                snapshot.stable_id,
                snapshot.owner,
                snapshot.controller,
                snapshot.zone,
            );
            placeholder.kind = snapshot.kind;
            placeholder.is_token = snapshot.is_token;
            placeholder.face_down = snapshot.face_down;
            placeholder.tapped = snapshot.tapped;
            placeholder.attacking = snapshot.attacking;
            placeholder.counters = snapshot.counters.clone();
            placeholder.attached_to = snapshot.attached_to;
            placeholder.attachments = snapshot.attachments.clone();
            placeholder.is_commander = snapshot.is_commander;
            placeholder
        };
        public.strip_to_public_claim_form();
        public.paid_optional_cost_objects = public.paid_optional_cost_objects.iter().map(|(tag, snapshots)| (tag.clone(), snapshots.iter().map(|snapshot| self.public_claim_snapshot(snapshot, hidden_match)).collect())).collect();
        public.chosen_object = public
            .chosen_object
            .take()
            .map(|chosen| Box::new(self.public_claim_snapshot(&chosen, hidden_match)));
        public.mana_sources_spent_to_cast = public
            .mana_sources_spent_to_cast
            .iter()
            .map(|source| self.public_claim_snapshot(source, hidden_match))
            .collect();
        public.attachment_snapshots = public
            .attachment_snapshots
            .iter()
            .map(|attachment| self.public_claim_snapshot(attachment, hidden_match))
            .collect();
        public
    }

    /// Append entries to the shared obligation ledger, canonicalizing their
    /// filter context. Callers pass entries built from symmetric facts only.
    fn push_hidden_identity_obligations(
        &mut self,
        obligations: Vec<HiddenIdentityObligation>,
    ) {
        if obligations.is_empty() {
            return;
        }
        let obligations: Vec<_> = obligations
            .into_iter()
            .map(|mut obligation| {
                obligation.filter_ctx = self.public_claim_filter_context(&obligation.filter_ctx);
                obligation
            })
            .collect();
        self.auxiliary_tracking_mut()
            .hidden_identity_obligations
            .extend(obligations);
    }

    /// Record that the `chosen` cards whose identity is private (see
    /// [`GameState::claim_identity_is_private`]) must satisfy `filter` once
    /// opened. `chosen` is the public answer, identical on every peer, so the
    /// recorded entries are too.
    pub(crate) fn record_hidden_identity_obligations(
        &mut self,
        chosen: &[ObjectId],
        filter: &ObjectFilter,
        filter_ctx: &FilterContext,
        description: &str,
    ) {
        if !filter.has_search_stated_quality() {
            return;
        }
        self.mark_hidden_claim_subjects(chosen.iter().copied());
        let obligations: Vec<_> = chosen
            .iter()
            .filter(|id| self.claim_identity_is_private(**id))
            .filter_map(|id| self.object(*id))
            .map(|object| HiddenIdentityObligation {
                stable_id: object.stable_id,
                owner: object.owner,
                zone: object.zone,
                filter: filter.clone(),
                filter_ctx: filter_ctx.clone(),
                description: description.to_string(),
                check: HiddenIdentityCheck::Matches,
                library_anchor: None,
            })
            .collect();
        self.push_hidden_identity_obligations(obligations);
    }

    /// Record that the private cards among `withheld` must *not* satisfy
    /// `filter` once opened: their owner left them out of a forced reveal of
    /// every matching card.
    ///
    /// Completeness of such an answer cannot be checked while the cards stay
    /// hidden (it would take a zero-knowledge non-membership proof), so it is
    /// checked later, whenever each card is opened; a violation is reported
    /// through the same failed-verification path as any other bad opening.
    /// `withheld` must be identical on every peer: every peer (the owner
    /// included) records the same entries.
    ///
    /// `withheld_is_public` says whether its cards are marked as claim
    /// subjects here; callers that mark a symmetric superset themselves pass
    /// `false`.
    pub(crate) fn record_hidden_non_matching_obligations(
        &mut self,
        withheld: &[ObjectId],
        filter: &ObjectFilter,
        filter_ctx: &FilterContext,
        description: &str,
        withheld_is_public: bool,
    ) {
        if !filter_depends_on_card_identity(filter) {
            return;
        }
        if withheld_is_public {
            self.mark_hidden_claim_subjects(withheld.iter().copied());
        }
        let mut seen = Vec::new();
        let obligations: Vec<_> = withheld
            .iter()
            .copied()
            .filter(|id| {
                let fresh = !seen.contains(id);
                seen.push(*id);
                fresh
            })
            .filter(|id| self.claim_identity_is_private(*id))
            .filter_map(|id| self.object(id))
            .filter(|object| object.zone.is_hidden())
            .map(|object| HiddenIdentityObligation {
                stable_id: object.stable_id,
                owner: object.owner,
                zone: object.zone,
                filter: filter.clone(),
                filter_ctx: filter_ctx.clone(),
                description: description.to_string(),
                check: HiddenIdentityCheck::DoesNotMatch,
                library_anchor: None,
            })
            .collect();
        self.push_hidden_identity_obligations(obligations);
    }

    /// Record that the face-down spell `id`, cast from a hidden origin with the
    /// public `kind`, must have that keyword once opened. Recorded on every
    /// peer for every tracked card (the owner included), so the shared ledger
    /// stays identical.
    ///
    /// A permission kind records the permission's filter instead
    /// ([`HiddenIdentityCheck::Matches`]): the opened card must be one the
    /// permission covers. `permission` is the permission as it stood when
    /// the cast was proposed (it may be used up by the cast).
    pub(crate) fn record_hidden_face_down_cast_obligation(
        &mut self,
        id: ObjectId,
        kind: FaceDownCastKind,
        origin: Zone,
        permission: Option<&FaceDownCastPermission>,
    ) {
        if self.hidden_card_info(id).is_none() {
            return;
        }
        self.mark_hidden_claim_subjects([id]);
        let Some(object) = self.object(id) else {
            return;
        };
        let (filter, filter_ctx, description, check) = match (kind, permission) {
            (FaceDownCastKind::Permission { .. }, Some(permission)) => (
                permission.filter.clone(),
                permission.filter_context(),
                format!("cast face down using {}", permission.description),
                HiddenIdentityCheck::Matches,
            ),
            // A permission cast whose permission is gone cannot be legal; the
            // claim is recorded so that the opened card is still reported.
            _ => (
                ObjectFilter::default(),
                FilterContext::default(),
                format!("cast face down using {}", kind.as_str()),
                HiddenIdentityCheck::CastFaceDown(kind),
            ),
        };
        let obligation = HiddenIdentityObligation {
            stable_id: object.stable_id,
            owner: object.owner,
            zone: origin,
            filter,
            filter_ctx,
            description,
            check,
            library_anchor: None,
        };
        self.push_hidden_identity_obligations(vec![obligation]);
    }

    /// A foretell action remains a public identity claim while the card stays
    /// hidden. Recorded on every peer (known or not), like every claim.
    pub(crate) fn record_hidden_foretell_obligation(&mut self, id: ObjectId) {
        if self.hidden_card_info(id).is_none() {
            return;
        }
        self.mark_hidden_claim_subjects([id]);
        let Some(object) = self.object(id) else {
            return;
        };
        let obligation = HiddenIdentityObligation {
            stable_id: object.stable_id,
            owner: object.owner,
            zone: Zone::Hand,
            filter: ObjectFilter::default(),
            filter_ctx: FilterContext::default(),
            description: "foretold a card".to_string(),
            check: HiddenIdentityCheck::Foretell,
            library_anchor: None,
        };
        if !self
            .auxiliary_tracking
            .hidden_identity_obligations
            .iter()
            .any(|held| held.same_claim(&obligation))
        {
            self.auxiliary_tracking_mut()
                .hidden_identity_obligations
                .push(obligation);
        }
    }
    pub(crate) fn record_hidden_exile_preparation_obligation(&mut self, id: ObjectId, method_index: usize, preparation: crate::alternative_cast::ExilePreparation) {
        if self.hidden_card_info(id).is_none() {
            return;
        }
        self.mark_hidden_claim_subjects([id]);
        let Some(object) = self.object(id) else {
            return;
        };
        let obligation = HiddenIdentityObligation {
            stable_id: object.stable_id,
            owner: object.owner,
            zone: Zone::Hand,
            filter: ObjectFilter::default(),
            filter_ctx: FilterContext::default(),
            description: "prepared an exact exile-casting ability".to_string(),
            check: HiddenIdentityCheck::ExilePreparation { method_index, preparation },
            library_anchor: None,
        };
        if !self
            .auxiliary_tracking
            .hidden_identity_obligations
            .iter()
            .any(|held| held.same_claim(&obligation))
        {
            self.auxiliary_tracking_mut()
                .hidden_identity_obligations
                .push(obligation);
        }
    }


    /// Whether this peer still holds an unchecked obligation for `id`.
    pub fn has_hidden_identity_obligation(&self, id: ObjectId) -> bool {
        let Some(stable_id) = self.object(id).map(|object| object.stable_id) else {
            return false;
        };
        self.auxiliary_tracking
            .hidden_identity_obligations
            .iter()
            .any(|obligation| obligation.follows(stable_id))
    }

    /// Mark `ids` as subjects of a pending public claim. Callers pass only
    /// lists that are identical on every peer, so the marks (and the library
    /// anchors derived from them) are symmetric. Only hidden-tracked cards
    /// are marked.
    fn mark_hidden_claim_subjects(&mut self, ids: impl IntoIterator<Item = ObjectId>) {
        let subjects: Vec<StableId> = ids
            .into_iter()
            .filter(|id| self.hidden_card_info(*id).is_some())
            .filter_map(|id| self.object(id).map(|object| object.stable_id))
            .filter(|stable_id| {
                !self
                    .auxiliary_tracking
                    .hidden_claim_subjects
                    .contains(stable_id)
            })
            .collect();
        if subjects.is_empty() {
            return;
        }
        self.auxiliary_tracking_mut()
            .hidden_claim_subjects
            .extend(subjects);
    }

    /// Stop tracking `stable_id` as a claim subject (its card became public
    /// on every peer). Symmetric: called from zone moves only.
    pub(crate) fn forget_hidden_claim_subject(&mut self, stable_id: StableId) {
        if self
            .auxiliary_tracking
            .hidden_claim_subjects
            .contains(&stable_id)
        {
            self.auxiliary_tracking_mut()
                .hidden_claim_subjects
                .remove(&stable_id);
        }
    }

    /// A hidden card is entering a library (`new_id`, whose hidden info as it
    /// left its previous zone is `info`).
    ///
    /// A library is re-sealed by verified shuffles, after which a placeholder
    /// object no longer stands for the same physical card, so a pending claim
    /// can no longer follow the object. Instead, when the card is the subject
    /// of a public claim, it is anchored to its durable ziffle ciphertext
    /// ([`HiddenLibraryAnchor`], recorded identically on every peer) and this
    /// peer's pending obligations are re-keyed to the anchor. The owner must
    /// open every anchor in its end-of-match disclosure, where the claims are
    /// checked no matter where the card went afterwards.
    pub(crate) fn anchor_hidden_card_entering_library(
        &mut self,
        new_id: ObjectId,
        info: &super::HiddenCardInfo,
    ) {
        let Some(object) = self.object(new_id) else {
            return;
        };
        let stable_id = object.stable_id;
        let subject = self
            .auxiliary_tracking
            .hidden_claim_subjects
            .contains(&stable_id);
        let has_pending = self
            .auxiliary_tracking
            .hidden_identity_obligations
            .iter()
            .any(|obligation| obligation.follows(stable_id));
        if !subject {
            // Not a claim subject on every peer, so no anchor can be demanded
            // symmetrically. Every recording path marks a symmetric superset
            // of its obligations, so this only drops unreachable leftovers.
            if has_pending {
                self.clear_hidden_identity_obligations(new_id);
            }
            return;
        }
        let known_name = object
            .card
            .as_ref()
            .map(|_| object.revealed_identity_name().to_string());
        let anchor = HiddenLibraryAnchor {
            owner: info.owner,
            object_id: new_id,
            slot: info.slot,
            commitment: info.commitment.clone(),
            origin_slot: info.origin_slot,
            origin_commitment: info.origin_commitment.clone(),
            public_slot: info.public_slot,
            public_commitment: info.public_commitment.clone(),
            known_name,
        };
        let key = anchor.key();
        let tracking = self.auxiliary_tracking_mut();
        tracking.hidden_claim_subjects.remove(&stable_id);
        if !tracking
            .hidden_library_anchors
            .iter()
            .any(|existing| existing.key() == key)
        {
            tracking.hidden_library_anchors.push(anchor);
        }
        for obligation in tracking.hidden_identity_obligations.iter_mut() {
            if obligation.follows(stable_id) {
                obligation.library_anchor = Some(key.clone());
            }
        }
    }

    /// Record the public face-down cast kind carried by a face-down cast
    /// command for the hidden card `id`. Called identically on every
    /// peer before the command is replayed. A permission kind is accepted only
    /// while that permission lets the card's owner cast face down from the
    /// card's zone (identity-free facts every peer shares); otherwise it is
    /// ignored and the cast is rejected as illegal.
    pub fn set_hidden_face_down_cast_claim(&mut self, id: ObjectId, kind: FaceDownCastKind) {
        if self.hidden_card_info(id).is_none() {
            return;
        }
        if let FaceDownCastKind::Permission { source } = kind {
            let Some(object) = self.object(id) else {
                return;
            };
            if self
                .active_face_down_cast_permission(source, object.owner, object.zone)
                .is_none()
            {
                return;
            }
        }
        self.auxiliary_tracking_mut()
            .hidden_face_down_cast_claims
            .insert(id, kind);
    }

    /// Identity-free public declarations offered after an exact blind intent.
    /// Printed kinds are declarations, never a query of the unopened abilities.
    pub(crate) fn blind_face_down_cast_kinds(&self, player: PlayerId) -> Vec<FaceDownCastKind> {
        let mut kinds = vec![FaceDownCastKind::Morph, FaceDownCastKind::Megamorph, FaceDownCastKind::Disguise];
        for permission in self.face_down_cast_permissions() {
            if self.active_face_down_cast_permission(permission.source, player, Zone::Exile).is_some() {
                let kind = FaceDownCastKind::Permission { source: permission.source };
                if !kinds.contains(&kind) { kinds.push(kind); }
            }
        }
        kinds.extend([FaceDownCastKind::Defined { ward: false }, FaceDownCastKind::Defined { ward: true }]);
        kinds
    }

    /// The blind intent owner has already checked the exact card, actor and
    /// unqualified play permission. Tracked cards use the existing public claim
    /// ledger and authenticated opening obligation; untracked native cards can
    /// validate the one explicitly declared rule immediately without disclosing
    /// a face or offering any other private rule.
    pub(crate) fn declare_blind_face_down_cast(
        &mut self, id: ObjectId, player: PlayerId, kind: FaceDownCastKind,
        incarnation: Option<u64>, permission: &crate::alternative_cast::GrantSelection,
    ) -> bool {
        let Some(object) = self.object(id).filter(|object| object.zone == Zone::Exile) else { return false; };
        // Cryptographically tracked faces retain a later authentication
        // obligation even when locally materialized. Untracked native cards
        // have no such ledger, so validate their declared keyword here.
        let tracked = self.hidden_card_info(id).is_some();
        let permitted = match kind {
            FaceDownCastKind::Permission { source } => self.active_face_down_cast_permission(source, player, Zone::Exile)
                .is_some_and(|permission| tracked || permission.filter.matches(object, &permission.filter_context(), self)),
            _ => tracked || kind.is_allowed_by(&object.abilities),
        };
        if !permitted { return false; }
        let tracking = self.auxiliary_tracking_mut();
        tracking.hidden_face_down_cast_claims.insert(id, kind);
        tracking.blind_face_down_declarations.insert(id, crate::alternative_cast::blind_play::BlindFaceDownDeclaration {
            player, incarnation, permission: permission.clone(), kind,
        });
        true
    }

    pub(crate) fn blind_face_down_declaration(&self, id: ObjectId) -> Option<&crate::alternative_cast::blind_play::BlindFaceDownDeclaration> {
        self.auxiliary_tracking.blind_face_down_declarations.get(&id)
    }

    /// Hidden face-down cast claims.
    pub fn hidden_face_down_cast_claims(&self) -> Vec<(ObjectId, FaceDownCastKind)> {
        let mut claims: Vec<_> = self
            .auxiliary_tracking
            .hidden_face_down_cast_claims
            .iter()
            .map(|(id, kind)| (*id, *kind))
            .collect();
        claims.sort_unstable_by_key(|(id, _)| *id);
        claims
    }

    /// The shared obligation ledger, in recording order.
    /// Identical on every peer (see [`HiddenIdentityObligation`]).
    pub fn hidden_identity_obligations(&self) -> &[HiddenIdentityObligation] {
        &self.auxiliary_tracking.hidden_identity_obligations
    }

    /// Whether `obligation` is about a card that currently sits face up in a
    /// public zone (every peer opened it there, so no end-of-match disclosure
    /// is needed for it). Symmetric.
    pub fn hidden_identity_obligation_settled_publicly(
        &self,
        obligation: &HiddenIdentityObligation,
    ) -> bool {
        obligation.library_anchor.is_none()
            && self
                .find_object_by_stable_id(obligation.stable_id)
                .is_some_and(|id| {
                    self.object(id).is_some_and(|object| object.zone.is_public())
                        && !self.is_face_down(id)
                        && !self.is_prepared_face_down(id)
                })
    }

    /// Drop the claims following `stable_id`: its card is leaving a public
    /// zone face up, where every peer had to open (and so check) it. Called
    /// identically on every peer from zone moves.
    pub(crate) fn settle_public_hidden_identity_obligations(&mut self, stable_id: StableId) {
        if self
            .auxiliary_tracking
            .hidden_identity_obligations
            .iter()
            .any(|obligation| obligation.follows(stable_id))
        {
            self.auxiliary_tracking_mut()
                .hidden_identity_obligations
                .retain(|obligation| !obligation.follows(stable_id));
        }
    }

    /// Cards marked as subjects of a pending public claim.
    pub fn hidden_claim_subjects(&self) -> Vec<StableId> {
        self.auxiliary_tracking
            .hidden_claim_subjects
            .iter()
            .copied()
            .collect()
    }

    /// Library anchors.
    pub fn hidden_library_anchors(&self) -> &[HiddenLibraryAnchor] {
        &self.auxiliary_tracking.hidden_library_anchors
    }

    /// Hidden cards retained when their owner left the game.
    pub fn departed_hidden_cards(&self) -> &[DepartedHiddenCard] {
        &self.auxiliary_tracking.departed_hidden_cards
    }

    // ------------------------------------------------------------------
    // Face-down cast permissions
    // ------------------------------------------------------------------

    /// Grant a face-down cast permission (see [`FaceDownCastPermission`]).
    /// A permission from the same source for the same player and zone is
    /// replaced.
    pub fn grant_face_down_cast_permission(&mut self, permission: FaceDownCastPermission) {
        let public_id = self.object(permission.source).map(|source| source.stable_id);
        let tracking = self.auxiliary_tracking_mut();
        if let Some(public_id) = public_id {
            tracking.face_down_permission_source_public_ids.insert(permission.source, public_id);
        }
        tracking.face_down_cast_permissions.retain(|existing| {
            !(existing.source == permission.source
                && existing.player == permission.player
                && existing.zone == permission.zone)
        });
        tracking.face_down_cast_permissions.push(permission);
    }

    /// Exact-keyed public evidence survives source departure and native recovery.
    /// Absence is incomplete evidence, never a lookup of a later stable card.
    pub(crate) fn face_down_permission_source_public_id(&self, source: ObjectId) -> Option<StableId> {
        self.auxiliary_tracking.face_down_permission_source_public_ids.get(&source).copied()
    }

    /// Remove every face-down cast permission granted by `source`.
    pub fn revoke_face_down_cast_permissions_from(&mut self, source: ObjectId) {
        if self
            .auxiliary_tracking
            .face_down_cast_permissions
            .iter()
            .any(|permission| permission.source == source)
        {
            self.auxiliary_tracking_mut()
                .face_down_cast_permissions
                .retain(|permission| permission.source != source);
        }
    }

    /// Face-down cast permissions.
    pub fn face_down_cast_permissions(&self) -> &[FaceDownCastPermission] {
        &self.auxiliary_tracking.face_down_cast_permissions
    }

    fn face_down_cast_permission_is_active(&self, permission: &FaceDownCastPermission) -> bool {
        if permission
            .expires_after_turn
            .is_some_and(|turn| self.turn.turn_number > turn)
        {
            return false;
        }
        !permission.requires_source_on_battlefield
            || self
                .object(permission.source)
                .is_some_and(|source| source.zone == Zone::Battlefield)
    }

    /// The active permission from `source` letting `player` cast face down
    /// from `zone`. Identity-free: every peer agrees on it.
    pub(crate) fn active_face_down_cast_permission(
        &self,
        source: ObjectId,
        player: PlayerId,
        zone: Zone,
    ) -> Option<&FaceDownCastPermission> {
        self.auxiliary_tracking
            .face_down_cast_permissions
            .iter()
            .find(|permission| {
                permission.source == source
                    && permission.player == player
                    && permission.zone == zone
                    && self.face_down_cast_permission_is_active(permission)
            })
    }

    /// The source of an active permission that covers `spell` (read on an
    /// engine that knows the card; a placeholder matches no filter). The
    /// card's owner casts it from its current zone.
    pub(crate) fn face_down_cast_permission_source_for(
        &self,
        spell: &crate::object::Object,
    ) -> Option<ObjectId> {
        let permissions = &self.auxiliary_tracking.face_down_cast_permissions;
        if permissions.is_empty() {
            return None;
        }
        permissions
            .iter()
            .filter(|permission| permission.player == spell.owner && permission.zone == spell.zone)
            .filter(|permission| self.face_down_cast_permission_is_active(permission))
            .find(|permission| {
                permission
                    .filter
                    .matches(spell, &permission.filter_context(), self)
            })
            .map(|permission| permission.source)
    }

    /// Use up a single-use permission after a face-down cast through it.
    pub(crate) fn consume_face_down_cast_permission(
        &mut self,
        source: ObjectId,
        player: PlayerId,
        zone: Zone,
    ) {
        if self
            .auxiliary_tracking
            .face_down_cast_permissions
            .iter()
            .any(|permission| {
                permission.single_use
                    && permission.source == source
                    && permission.player == player
                    && permission.zone == zone
            })
        {
            self.auxiliary_tracking_mut()
                .face_down_cast_permissions
                .retain(|permission| {
                    !(permission.single_use
                        && permission.source == source
                        && permission.player == player
                        && permission.zone == zone)
                });
        }
    }

    /// The public face-down cast kind claimed for `id`, if any.
    pub fn hidden_face_down_cast_claim(&self, id: ObjectId) -> Option<FaceDownCastKind> {
        self.auxiliary_tracking
            .hidden_face_down_cast_claims
            .get(&id)
            .copied()
    }

    /// Withdraw a public cast kind that was never dispatched, or that no
    /// longer describes this object.
    pub fn clear_hidden_face_down_cast_claim(&mut self, id: ObjectId) {
        if self.auxiliary_tracking.blind_face_down_declarations.contains_key(&id) {
            self.auxiliary_tracking_mut().blind_face_down_declarations.remove(&id);
        }
        if self
            .auxiliary_tracking
            .hidden_face_down_cast_claims
            .contains_key(&id)
        {
            self.auxiliary_tracking_mut()
                .hidden_face_down_cast_claims
                .remove(&id);
        }
    }

    /// Check a hidden card about to be opened with `def` against the choices
    /// made while it was a placeholder. Returns a description of the first
    /// violated choice. Does not change state.
    pub fn hidden_identity_obligation_violation(
        &self,
        id: ObjectId,
        def: &crate::cards::CardDefinition,
    ) -> Option<String> {
        let object = self.object(id)?;
        self.hidden_identity_obligation_violation_for_object(object, def)
    }

    fn hidden_identity_obligation_violation_for_object(
        &self,
        object: &crate::object::Object,
        def: &crate::cards::CardDefinition,
    ) -> Option<String> {
        let stable_id = object.stable_id;
        self.hidden_identity_violation_among(object, def, |obligation| {
            obligation.follows(stable_id)
        })
    }

    /// Evaluate the obligations selected by `selects` against `object`
    /// opened as `def`. Returns the first violation.
    fn hidden_identity_violation_among(
        &self,
        object: &crate::object::Object,
        def: &crate::cards::CardDefinition,
        selects: impl Fn(&HiddenIdentityObligation) -> bool,
    ) -> Option<String> {
        let obligations = &self.auxiliary_tracking.hidden_identity_obligations;
        if !obligations.iter().any(&selects) {
            return None;
        }
        let mut opened = object.clone();
        opened.face_down_cast_state = None;
        opened.apply_card_definition_with_shared(
            def,
            &crate::object::CardSharedHandles::from_definition(def),
        );
        obligations
            .iter()
            .filter(|obligation| selects(obligation))
            .find_map(|obligation| {
                let mut candidate = opened.clone();
                candidate.zone = obligation.zone;
                let satisfied = match &obligation.check {
                    HiddenIdentityCheck::Matches => obligation.filter.matches_non_recursive(
                        &candidate,
                        &obligation.filter_ctx,
                        self,
                    ),
                    HiddenIdentityCheck::DoesNotMatch => !obligation.filter.matches_non_recursive(
                        &candidate,
                        &obligation.filter_ctx,
                        self,
                    ),
                    HiddenIdentityCheck::CastFaceDown(kind) => {
                        kind.is_allowed_by(&candidate.abilities)
                    }
                    HiddenIdentityCheck::Foretell => candidate.alternative_casts.iter().any(|method| matches!(method,crate::alternative_cast::AlternativeCastingMethod::Foretell { .. })),
                    HiddenIdentityCheck::ExilePreparation { method_index, preparation } => candidate.alternative_casts.get(*method_index).and_then(|method|method.exile_preparation())==Some(preparation),
                };
                (!satisfied).then(|| {
                    format!(
                        "{HIDDEN_IDENTITY_VIOLATION_PREFIX}: {} does not satisfy the hidden choice \"{}\"",
                        def.card.name, obligation.description
                    )
                })
            })
    }

    /// Drop the obligations following `id` (used where every peer drops them
    /// at the same point, e.g. a card that is no longer a claim subject
    /// entering a library). Obligations anchored to a library ciphertext
    /// stay: the object need not be that physical card.
    pub(crate) fn clear_hidden_identity_obligations(&mut self, id: ObjectId) {
        let Some(stable_id) = self.object(id).map(|object| object.stable_id) else {
            return;
        };
        if self
            .auxiliary_tracking
            .hidden_identity_obligations
            .iter()
            .any(|obligation| obligation.follows(stable_id))
        {
            self.auxiliary_tracking_mut()
                .hidden_identity_obligations
                .retain(|obligation| !obligation.follows(stable_id));
        }
    }
}

// ============================================================================
// End-of-match disclosure
// ============================================================================
//
// Deferred claims (face-down cast kinds, "did not match" answers) about cards
// that are never opened during the game would otherwise go unchecked. When the
// match ends each player publicly opens every hidden card it still owns in its
// hand, every face-down spell or permanent it owns, and every library anchor
// it owns (the durable ziffle ciphertext of a claim subject that entered a
// library, see `HiddenLibraryAnchor`); peers verify the openings against the
// commitments and the obligation ledger. The rest of the library is never
// disclosed. A player who leaves the game has its objects removed
// (CR 800.4a), so the cards it must disclose are snapshotted as it leaves.

/// A hidden card that left the game with its owner (CR 800.4a), kept for the
/// end-of-match disclosure.
#[derive(Debug, Clone)]
pub struct DepartedHiddenCard {
    pub object: crate::object::Object,
    pub info: super::HiddenCardInfo,
    pub face_down: bool,
}

/// One card a player must open at the end of the match.
#[derive(Debug, Clone)]
pub struct EndOfMatchDisclosureCard {
    pub object_id: ObjectId,
    pub info: super::HiddenCardInfo,
    pub zone: Zone,
    pub face_down: bool,
    /// The printed name, when this engine knows the card (the owner's).
    pub known_name: Option<String>,
    /// The key of the library anchor this card's opening also settles
    /// ([`HiddenLibraryAnchor::key`]). A pure anchor entry has no live object:
    /// its `object_id` is bookkeeping only.
    pub library_anchor: Option<String>,
    /// Whether this entry is only a library anchor (no live or departed
    /// object to open).
    pub anchor_only: bool,
}

impl GameState {
    /// A commitment identifies a physical card, even if its historical ID
    /// now refers to a merged permanent displaying another component.
    pub(super) fn merged_component_location(&self, id: ObjectId) -> Option<(StableId, usize)> {
        if let Some(object) = self.object(id)
            && let Some(group) = self.merged_permanent(object.stable_id)
            && let Some(index) = group.components.iter().position(|c| c.object.id == id)
        {
            return Some((object.stable_id, index));
        }
        self.commander_tracking.merged_permanents.iter().find_map(|(stable, group)| {
            group.components.iter().position(|c| c.object.id == id).map(|index| (*stable, index))
        })
    }

    fn merged_physical_component(&self, id: ObjectId) -> Option<(StableId, &MergedPermanentComponentState)> {
        let (stable, index) = self.merged_component_location(id)?;
        Some((stable, &self.merged_permanent(stable)?.components[index]))
    }

    pub fn hidden_card_physical_object(&self, id: ObjectId) -> Option<(&Object, Zone)> {
        if let Some((_, component)) = self.merged_physical_component(id) {
            return Some((&component.destination_object, Zone::Battlefield));
        }
        self.object(id).map(|object| (object, object.zone))
    }

    pub fn physical_card_is_face_down(&self, id: ObjectId) -> bool {
        if let Some((_, component)) = self.merged_physical_component(id) {
            return component.face_down;
        }
        self.is_face_down(id) || self.is_face_down_conspiracy(id)
    }

    /// Whether a player may inspect this particular physical card (CR 708.5).
    pub fn physical_card_viewable_by(&self, id: ObjectId, viewer: PlayerId) -> bool {
        if self.player(viewer).is_none() {
            return false;
        }
        if let Some((stable, component)) = self.merged_physical_component(id) {
            return !component.face_down || self.find_object_by_stable_id(stable)
                .is_some_and(|host| self.can_player_look_at_face_down_permanent(host, viewer));
        }
        let Some(object) = self.object(id) else { return false };
        match object.zone {
            Zone::OutsideGame => viewer == object.owner,
            Zone::Hand => viewer == object.owner
                || viewer == self.controlling_player_for(object.owner)
                || self.can_review_teammate_hand(viewer, object.owner)
                || self.hand_card_has_active_reveal(id)
                || self.hand_is_public(object.owner),
            Zone::Library => false,
            Zone::Battlefield | Zone::Stack if self.is_face_down(id) => {
                self.can_player_look_at_face_down_permanent(id, viewer)
            }
            Zone::Command if self.is_face_down_conspiracy(id) => {
                self.can_player_look_at_face_down_permanent(id, viewer)
            }
            Zone::Exile if self.is_face_down(id) => self.can_player_look_at_face_down_exiled_card(id, viewer),
            _ => true,
        }
    }

    fn disclosure_object(&self, id: ObjectId) -> Option<(&Object, Zone, bool)> {
        if let Some((_, component)) = self.merged_physical_component(id) {
            return component.face_down.then_some((&component.destination_object, Zone::Battlefield, true));
        }
        let object = self.object(id)?;
        let conspiracy = self.is_face_down_conspiracy(id);
        let face_down = self.is_face_down(id) || conspiracy;
        (object.zone == Zone::Hand || (face_down && (matches!(object.zone, Zone::Battlefield | Zone::Stack)
            || conspiracy || (object.zone == Zone::Exile && self.is_prepared_face_down(id)))))
            .then_some((object, object.zone, face_down))
    }

    /// Snapshot the cards `player` must disclose at the end of the match
    /// before its objects are removed as it leaves the game. Symmetric
    /// across peers (zones, face-down flags, hidden tracking).
    pub(crate) fn note_departing_hidden_cards(&mut self, player: PlayerId) {
        let mut departing: Vec<DepartedHiddenCard> = self
            .auxiliary_tracking
            .hidden_cards
            .iter()
            .filter(|(_, info)| info.owner == player)
            .filter_map(|(id, info)| {
                let (object, zone, face_down) = self.disclosure_object(*id)?;
                let mut object = object.clone();
                object.zone = zone;
                Some(DepartedHiddenCard { object, info: info.clone(), face_down })
            })
            .collect();
        if departing.is_empty() {
            return;
        }
        departing.sort_unstable_by_key(|card| card.object.id);
        self.auxiliary_tracking_mut()
            .departed_hidden_cards
            .extend(departing);
    }

    /// The hidden cards `player` must open at the end of the match, in object
    /// order: its live hand, face-down spells/permanents and foretold exile
    /// cards, plus those snapshotted when it left the game, then its library anchors in the
    /// order they were recorded. Symmetric across peers.
    pub fn end_of_match_disclosure_cards(&self, player: PlayerId) -> Vec<EndOfMatchDisclosureCard> {
        let known_name = |object: &crate::object::Object| {
            object
                .card
                .as_ref()
                .map(|_| object.revealed_identity_name().to_string())
        };
        let mut cards: Vec<EndOfMatchDisclosureCard> = self
            .auxiliary_tracking
            .hidden_cards
            .iter()
            .filter(|(_, info)| info.owner == player)
            .filter_map(|(id, info)| {
                let (object, zone, face_down) = self.disclosure_object(*id)?;
                Some(EndOfMatchDisclosureCard {
                    object_id: *id,
                    info: info.clone(),
                    zone,
                    face_down,
                    known_name: known_name(object),
                    library_anchor: None,
                    anchor_only: false,
                })
            })
            .collect();
        for departed in &self.auxiliary_tracking.departed_hidden_cards {
            if departed.info.owner != player
                || cards
                    .iter()
                    .any(|card| card.object_id == departed.object.id)
            {
                continue;
            }
            cards.push(EndOfMatchDisclosureCard {
                object_id: departed.object.id,
                info: departed.info.clone(),
                zone: departed.object.zone,
                face_down: departed.face_down,
                known_name: known_name(&departed.object),
                library_anchor: None,
                anchor_only: false,
            });
        }
        cards.sort_unstable_by_key(|card| card.object_id);
        for anchor in &self.auxiliary_tracking.hidden_library_anchors {
            if anchor.owner != player {
                continue;
            }
            let key = anchor.key();
            // The card may still sit at the anchored ciphertext (drawn back
            // without a reshuffle): one opening settles both entries.
            let anchor_info = super::HiddenCardInfo {
                incarnation: None,
                owner: anchor.owner,
                zone: Zone::Library,
                slot: anchor.slot,
                commitment: anchor.commitment.clone(),
                origin_slot: anchor.origin_slot,
                origin_commitment: anchor.origin_commitment.clone(),
                public_slot: anchor.public_slot,
                public_commitment: anchor.public_commitment.clone(),
            };
            let same_ciphertext = cards.iter_mut().find(|card| {
                !card.anchor_only
                    && HiddenLibraryAnchor {
                        owner: card.info.owner,
                        object_id: card.object_id,
                        slot: card.info.slot,
                        commitment: card.info.commitment.clone(),
                        origin_slot: card.info.origin_slot,
                        origin_commitment: card.info.origin_commitment.clone(),
                        public_slot: card.info.public_slot,
                        public_commitment: card.info.public_commitment.clone(),
                        known_name: None,
                    }
                    .key()
                        == key
            });
            if let Some(card) = same_ciphertext {
                card.library_anchor = Some(key);
                continue;
            }
            if cards
                .iter()
                .any(|card| card.library_anchor.as_deref() == Some(key.as_str()))
            {
                continue;
            }
            cards.push(EndOfMatchDisclosureCard {
                object_id: anchor.object_id,
                info: anchor_info,
                zone: Zone::Library,
                face_down: false,
                known_name: anchor.known_name.clone(),
                library_anchor: Some(key),
                anchor_only: true,
            });
        }
        cards
    }

    /// Check a card disclosed at the end of the match against the obligation
    /// ledger (the live object, or its snapshot if its owner left the game).
    /// Does not change state.
    pub fn end_of_match_disclosure_violation(
        &self,
        id: ObjectId,
        def: &crate::cards::CardDefinition,
    ) -> Option<String> {
        if let Some(object) = self.object(id) {
            return self.hidden_identity_obligation_violation_for_object(object, def);
        }
        self.auxiliary_tracking
            .departed_hidden_cards
            .iter()
            .find(|departed| departed.object.id == id)
            .and_then(|departed| {
                self.hidden_identity_obligation_violation_for_object(&departed.object, def)
            })
    }

    /// Check one end-of-match disclosure entry opened as `def`: the claims
    /// that follow its object, plus every claim anchored to its library
    /// ciphertext. Does not change state.
    pub fn end_of_match_disclosure_card_violation(
        &self,
        card: &EndOfMatchDisclosureCard,
        def: &crate::cards::CardDefinition,
    ) -> Option<String> {
        if !card.anchor_only
            && let Some(violation) = self.end_of_match_disclosure_violation(card.object_id, def)
        {
            return Some(violation);
        }
        let key = card.library_anchor.as_deref()?;
        let anchored = |obligation: &HiddenIdentityObligation| {
            obligation.library_anchor.as_deref() == Some(key)
        };
        let obligations = &self.auxiliary_tracking.hidden_identity_obligations;
        let first = obligations.iter().find(|obligation| anchored(obligation))?;
        // The anchored card has no live object here; evaluate its printed
        // characteristics on a fresh placeholder owned by its owner.
        let mut base =
            crate::object::Object::new_hidden_card(card.object_id, first.owner, Zone::Library);
        base.stable_id = first.stable_id;
        self.hidden_identity_violation_among(&base, def, anchored)
    }
}

// ============================================================================
// Owner-answered public reveals of hidden hand cards
// ============================================================================
//
// Some rules consult a hand card's identity at the moment it moves or is
// drawn: Madness replaces where a discarded card goes (CR 702.35a), "when you
// discard this card" / "when an opponent causes you to discard this card"
// abilities trigger from the discarded card, and Miracle triggers only if the
// owner reveals the card as it is drawn (CR 702.94a). On peers that hold a
// placeholder those checks see nothing while the owner's engine sees the real
// card, so the owner alone would apply the replacement or put the trigger on
// the stack.
//
// The fix is a sequenced, owner-answered reveal: before the identity-dependent
// step, every peer asks the owner the same select-objects question about the
// same (identity-free) cards. The decision's selection reveal policy is
// `Public`, and the peer front end opens every publicly revealed selected card
// on every peer *before* it replays the owner's answer. Once the answer is
// replayed, all engines know the chosen identities and continue identically.
// Which cards were revealed this way is recorded here, identically on every
// peer, so hand-functioning triggers of those cards may be checked again.

impl GameState {
    /// Whether every peer learned this hidden-tracked card's identity through
    /// an owner-answered public reveal. Symmetric across peers.
    pub fn is_publicly_revealed_hidden_card(&self, id: ObjectId) -> bool {
        self.auxiliary_tracking
            .publicly_revealed_hidden_cards
            .contains(&id)
            || (self.hidden_card_info(id).is_none() && self.is_revealed_by_pending_ninjutsu(id))
    }

    /// CR 702.49b: a card with ninjutsu remains revealed from the time the
    /// ability is announced until the ability leaves the stack.
    pub fn is_revealed_by_pending_ninjutsu(&self, id: ObjectId) -> bool {
        self.object(id).is_some_and(|object| object.zone == Zone::Hand)
            && self.stack.iter().any(|entry| entry.object_id == id && Self::is_ninjutsu_activation(entry))
    }

    fn is_ninjutsu_activation(entry: &crate::game_state::StackEntry) -> bool {
        entry.is_ability && (entry.ninjutsu_attack_target.is_some()
            || entry.ability_effects.as_ref().is_some_and(|program| {
                program.all_effects().into_iter().any(|effect|
                    effect.downcast_ref::<crate::effects::NinjutsuEffect>().is_some())
            }))
    }

    // Abilities activated from hand identify their source while on
    // the stack. Follow the original hand object, never a returned card.
    fn reveals_hand_source(entry: &crate::game_state::StackEntry) -> bool {
        Self::is_ninjutsu_activation(entry)
            || (entry.is_ability && entry.ability_index.is_some()
                && entry.trigger_identity.is_none() && entry.triggering_event.is_none())
    }

    pub fn reveal_opening_hand_card(&mut self, id: ObjectId) {
        if self.object(id).is_some_and(|object| object.zone == Zone::Hand) {
            self.auxiliary_tracking_mut().revealed_opening_hand_cards.insert(id);
        }
    }

    pub fn end_opening_hand_reveals(&mut self) {
        if !self.auxiliary_tracking.revealed_opening_hand_cards.is_empty() {
            self.auxiliary_tracking_mut().revealed_opening_hand_cards.clear();
        }
    }

    // CR 701. Reveal costs stay public while the activation is pending.
    // Restrict this to actual activations: a triggered ability can inherit
    // incidental reveal history from an earlier event.
    fn pending_activation_reveals(&self) -> impl Iterator<Item = ObjectId> + '_ {
        self.stack.iter()
            .filter(|entry| entry.is_ability && entry.trigger_identity.is_none()
                && entry.triggering_event.is_none() && entry.ability_index.is_some())
            .filter_map(|entry| entry.tagged_objects.get(
                &crate::tag::TagKey::from(crate::effects::PUBLIC_REVEALED_TAG)))
            .flatten()
            .filter(|snapshot| snapshot.zone == Zone::Hand)
            .map(|snapshot| snapshot.object_id)
    }

    /// Live, card-specific reveal permissions. A previously disclosed identity
    /// by itself does not keep a card publicly revealed.
    pub fn hand_card_has_active_reveal(&self, id: ObjectId) -> bool {
        self.auxiliary_tracking.revealed_opening_hand_cards.contains(&id)
            || self.is_hand_card_revealed_until_upkeep_ends(id)
            || self.is_hand_card_revealed_until_owners_next_turn(id)
            || (self.object(id).is_some_and(|object| object.zone == Zone::Hand)
                && (self.stack.iter().any(|entry| entry.object_id == id && Self::reveals_hand_source(entry))
                    || self.pending_activation_reveals().any(|card| card == id)))
    }

    pub fn individually_revealed_hand_cards(&self, owner: PlayerId) -> impl Iterator<Item = ObjectId> + '_ {
        let in_hand = move |id: &ObjectId| self.object(*id)
            .is_some_and(|card| card.owner == owner && card.zone == Zone::Hand);
        let tracked = self.auxiliary_tracking.revealed_opening_hand_cards.iter().copied()
            .chain(self.turn_store.forecast_revealed_hand_cards.iter().copied())
            .chain(self.turn_store.hand_cards_revealed_until_owners_next_turn.keys().copied());
        tracked.chain(self.pending_activation_reveals()).filter(in_hand).chain(self.stack.iter()
            .filter(move |entry| in_hand(&entry.object_id) && Self::reveals_hand_source(entry))
            .map(|entry| entry.object_id))
    }

    /// Whether this tracked identity still requires a public opening. A
    /// face-down exiled card is private even though Exile is a public zone.
    /// This test is symmetric across peers, including the owner with a face.
    pub(crate) fn hidden_identity_is_private(&self, id: ObjectId) -> bool {
        self.hidden_card_info(id).is_some()
            && !self.is_publicly_revealed_hidden_card(id)
            && self
                .object(id)
                .is_some_and(|object| object.zone.is_hidden()
                    || (object.zone == Zone::Exile && self.is_face_down(id)))
    }

    /// Record that `ids` were opened publicly on every peer. Only cards the
    /// mental-poker layer tracks are recorded.
    pub fn mark_hidden_cards_publicly_revealed(&mut self, ids: &[ObjectId]) {
        let tracked: Vec<ObjectId> = ids
            .iter()
            .copied()
            .filter(|id| self.hidden_card_info(*id).is_some())
            .filter(|id| !self.is_publicly_revealed_hidden_card(*id))
            .collect();
        if tracked.is_empty() {
            return;
        }
        self.auxiliary_tracking_mut()
            .publicly_revealed_hidden_cards
            .extend(tracked);
    }

    /// Forget the public-reveal mark of an object that left its zone.
    pub(crate) fn forget_public_hidden_card_reveal(&mut self, id: ObjectId) {
        if self.is_publicly_revealed_hidden_card(id) {
            self.auxiliary_tracking_mut()
                .publicly_revealed_hidden_cards
                .remove(&id);
        }
        if self
            .auxiliary_tracking
            .pending_hidden_draw_reveals
            .iter()
            .any(|entry| entry.card == id)
        {
            self.auxiliary_tracking_mut()
                .pending_hidden_draw_reveals
                .retain(|entry| entry.card != id);
        }
    }

    /// Hidden-tracked cards revealed publicly on every peer.
    pub fn publicly_revealed_hidden_cards(&self) -> Vec<ObjectId> {
        self.auxiliary_tracking
            .publicly_revealed_hidden_cards
            .iter()
            .copied()
            .collect()
    }

    /// Players for whom drawing a hidden card opens an owner reveal window.
    ///
    /// Set once at match setup from public information (open decklists), so it
    /// is identical on every peer.
    pub fn set_hidden_draw_reveal_players(&mut self, players: impl IntoIterator<Item = PlayerId>) {
        self.auxiliary_tracking_mut().hidden_draw_reveal_players = players.into_iter().collect();
    }

    /// Players whose deck may hold a card with splice (CR 702.47): with hidden
    /// hand cards, the splice announcement is offered to them whenever a
    /// spell a splice could apply to is cast, since only the owner knows
    /// whether a splice card is in hand.
    ///
    /// Set once at match setup from public information (open decklists), so it
    /// is identical on every peer.
    pub fn set_hidden_splice_players(&mut self, players: impl IntoIterator<Item = PlayerId>) {
        self.auxiliary_tracking_mut().hidden_splice_players = players.into_iter().collect();
    }

    /// Players whose open decklist may hold a card with an event-linked
    /// hand-reveal casting permission (`AlternativeCastingMethod` with a
    /// `hand_reveal_event`). Only for them does an event with a private hand
    /// card open the owner's hand-reveal window: for anyone else every peer
    /// already knows no private hand card could use one.
    ///
    /// Set once at match setup from public information (open decklists), so it
    /// is identical on every peer. Never set counts every player.
    pub fn set_hidden_hand_event_reveal_players(&mut self, players: impl IntoIterator<Item = PlayerId>) {
        self.auxiliary_tracking_mut().hidden_hand_event_reveal_players = Some(players.into_iter().collect());
    }

    /// Whether a private hand card of `owner` could use an event-linked
    /// hand-reveal casting permission: one printed on a card their decklist
    /// may hold, or one granted by the board.
    pub(crate) fn hand_event_reveal_may_apply(&self, owner: PlayerId) -> bool {
        self.auxiliary_tracking
            .hidden_hand_event_reveal_players
            .as_ref()
            .is_none_or(|players| players.contains(&owner))
            || self.hand_reveal_cast_grants_may_exist()
    }

    pub fn hidden_splice_players(&self) -> Vec<PlayerId> {
        self.auxiliary_tracking
            .hidden_splice_players
            .iter()
            .copied()
            .collect()
    }

    pub(crate) fn is_hidden_splice_player(&self, player: PlayerId) -> bool {
        self.auxiliary_tracking
            .hidden_splice_players
            .contains(&player)
    }

    pub fn hidden_draw_reveal_players(&self) -> Vec<PlayerId> {
        self.auxiliary_tracking
            .hidden_draw_reveal_players
            .iter()
            .copied()
            .collect()
    }

    /// Draw reveal windows not yet answered.
    pub fn pending_hidden_draw_reveals(&self) -> Vec<(PlayerId, ObjectId)> {
        self.auxiliary_tracking
            .pending_hidden_draw_reveals
            .iter()
            .map(|entry| (entry.player, entry.card))
            .collect()
    }

    /// Open a draw reveal window for a hidden card drawn by an eligible player.
    ///
    /// Only the first card a player draws each turn can have a draw-reveal
    /// trigger (Miracle, CR 702.94a; no printed card triggers from the hand on
    /// later draws), so only that card is offered. Everything consulted here is
    /// identity-free, so every peer opens the same window.
    pub(crate) fn note_hidden_draw_for_reveal_window(
        &mut self,
        event: &crate::triggers::TriggerEvent,
    ) {
        if self.action_observations_suppressed() {
            return;
        }
        let Some(drawn) = event.downcast::<crate::events::other::CardsDrawnEvent>() else {
            return;
        };
        // The native draw owner already answered this exact reveal window.
        // Do not expose the card again or infer a different Miracle instance.
        if drawn.miracle.as_ref().is_some_and(|decision|
            !matches!(decision, crate::events::other::MiracleDrawDecision::Deferred(_))) { return; }
        if !drawn.is_first_this_turn { return; }
        let Some(card) = drawn.first_card() else { return; };
        let announcement_deferred = self.drawn_card_waits_for_announcement(card);
        if !announcement_deferred && !self.auxiliary_tracking.hidden_draw_reveal_players.contains(&drawn.player) {
            return;
        }
        let owned_hand_card = self
            .object(card)
            .is_some_and(|object| object.zone == Zone::Hand && object.owner == drawn.player);
        if !owned_hand_card || (!announcement_deferred && !self.hidden_identity_is_private(card)) {
            return;
        }
        if self
            .auxiliary_tracking
            .pending_hidden_draw_reveals
            .iter()
            .any(|entry| entry.card == card)
        {
            return;
        }
        self.auxiliary_tracking_mut()
            .pending_hidden_draw_reveals
            .push(PendingDrawReveal {
                announcement_deferred,
                player: drawn.player,
                card,
                event: event.clone(),
            });
    }

    /// Take the next unanswered draw reveal window whose card is still a
    /// hidden-tracked card in its owner's hand (private, or already opened
    /// publicly by another owner-answered reveal).
    pub(crate) fn next_pending_hidden_draw_reveal(&mut self) -> Option<PendingDrawReveal> {
        loop {
            let next = self
                .auxiliary_tracking
                .pending_hidden_draw_reveals
                .first()
                .cloned()?;
            let (player, card) = (next.player, next.card);
            if self.drawn_card_waits_for_announcement(card) { return None; }
            // A card another owner-answered reveal already opened publicly
            // (e.g. "reveal the first card you draw each turn") stays in the
            // window: its draw is re-checked without asking again.
            let still_in_hand = self
                .object(card)
                .is_some_and(|object| object.zone == Zone::Hand && object.owner == player)
                && (next.announcement_deferred || self.hidden_card_info(card).is_some());
            if still_in_hand {
                return Some(next);
            }
            self.auxiliary_tracking_mut()
                .pending_hidden_draw_reveals
                .remove(0);
        }
    }

    /// Defer a "reveal the first card you draw" reveal of a private hidden
    /// card until the owner opens it publicly (see
    /// [`PendingAutomaticDrawReveal`]).
    pub(crate) fn defer_hidden_automatic_draw_reveal(
        &mut self,
        pending: PendingAutomaticDrawReveal,
        parent_provenance: crate::provenance::ProvNodeId,
    ) {
        if self
            .auxiliary_tracking
            .pending_hidden_automatic_draw_reveals
            .iter()
            .any(|entry| entry.reveal == pending)
        {
            return;
        }
        let deferred = DeferredAutomaticDrawReveal {
            reveal: pending,
            parent_provenance,
            observations_suppressed: self.action_observations_suppressed(),
        };
        self.auxiliary_tracking_mut()
            .pending_hidden_automatic_draw_reveals
            .push(deferred);
    }

    /// Take the next deferred automatic draw reveal whose card is still in
    /// its owner's hand. Deferred reveals of cards that left the hand are
    /// dropped (their object no longer exists). Symmetric across peers.
    pub(crate) fn next_pending_hidden_automatic_draw_reveal(
        &mut self,
    ) -> Option<DeferredAutomaticDrawReveal> {
        loop {
            let next = self
                .auxiliary_tracking
                .pending_hidden_automatic_draw_reveals
                .first()
                .cloned()?;
            if self.drawn_card_waits_for_announcement(next.reveal.card) { return None; }
            let in_hand = self
                .object(next.reveal.card)
                .is_some_and(|object| {
                    object.zone == Zone::Hand && object.owner == next.reveal.player
                });
            if in_hand {
                return Some(next);
            }
            self.auxiliary_tracking_mut()
                .pending_hidden_automatic_draw_reveals
                .remove(0);
        }
    }

    /// Remove a deferred automatic draw reveal once it has been answered.
    pub(crate) fn finish_pending_hidden_automatic_draw_reveal(
        &mut self,
        pending: &PendingAutomaticDrawReveal,
    ) {
        self.auxiliary_tracking_mut()
            .pending_hidden_automatic_draw_reveals
            .retain(|entry| entry.reveal != *pending);
    }

    /// Deferred automatic draw reveals not yet answered.
    pub fn pending_hidden_automatic_draw_reveals(&self) -> Vec<PendingAutomaticDrawReveal> {
        self.auxiliary_tracking
            .pending_hidden_automatic_draw_reveals
            .iter()
            .map(|entry| entry.reveal.clone())
            .collect()
    }

    /// Close the draw reveal window for `card`.
    pub(crate) fn finish_pending_hidden_draw_reveal(&mut self, card: ObjectId) {
        self.auxiliary_tracking_mut()
            .pending_hidden_draw_reveals
            .retain(|entry| entry.card != card);
    }

    /// Settle the pool of a random choice among hand cards matching `filter`
    /// ("discard a creature card at random", "exile a nonland card at random
    /// from your hand").
    ///
    /// The owner's engine sees which of its hidden cards match while peers
    /// hold placeholders, so a local pool (and the shuffle drawn over it)
    /// differs between peers. Under the rules the random pick is made among
    /// the qualifying cards, so every peer must agree on that set: each owner
    /// of private candidates in `hand_ids` is asked (the same identity-free
    /// question on every peer) to reveal publicly every such card that
    /// matches. The revealed cards are opened on every peer before the answer
    /// is replayed; revealed cards that do not match are left out, and every
    /// withheld card is recorded as a "does not match" obligation checked
    /// when that card is opened later (or disclosed at the end of the match).
    /// `candidates` is then rebuilt identically on every peer: its
    /// non-private entries (evaluated the same everywhere) followed by the
    /// revealed matches in hand order.
    ///
    /// Leak tradeoff: every qualifying card is revealed, not only the one
    /// picked. That is the minimum a shared random pick over a private hand
    /// needs without a zero-knowledge membership proof.
    ///
    /// Returns `false` while an owner's answer is awaited (the caller must
    /// stop). Never prompts outside hidden-information matches or when the
    /// filter states no quality of the card.
    pub(crate) fn settle_hidden_hand_random_pool(
        &mut self,
        decision_maker: &mut (impl crate::decision::DecisionMaker + ?Sized),
        source: ObjectId,
        filter: &ObjectFilter,
        filter_ctx: &FilterContext,
        hand_ids: &[ObjectId],
        candidates: &mut Vec<ObjectId>,
    ) -> bool {
        if !filter_depends_on_card_identity(filter) {
            return true;
        }
        let generic = identity_free_filter(filter);
        let private: Vec<ObjectId> = hand_ids
            .iter()
            .copied()
            .filter(|id| self.hidden_identity_is_private(*id))
            .filter(|id| {
                self.object(*id).is_some_and(|object| {
                    object.zone == Zone::Hand && generic.matches(object, filter_ctx, self)
                })
            })
            .fold(Vec::new(), |mut unique, id| {
                if !unique.contains(&id) {
                    unique.push(id);
                }
                unique
            });
        if private.is_empty() {
            return true;
        }
        let owners: Vec<PlayerId> = self
            .players
            .iter()
            .map(|player| player.id)
            .filter(|owner| {
                private.iter().any(|id| {
                    self.object(*id)
                        .is_some_and(|object| object.owner == *owner)
                })
            })
            .collect();
        let description = format!(
            "Reveal every {} in your hand (one is chosen at random)",
            filter.description()
        );
        for owner in owners {
            let owned: Vec<ObjectId> = private
                .iter()
                .copied()
                .filter(|id| self.object(*id).is_some_and(|object| object.owner == owner))
                .collect();
            if self
                .reveal_private_hidden_cards_publicly(
                    decision_maker,
                    owner,
                    source,
                    &owned,
                    &description,
                    true,
                )
                .is_none()
            {
                return false;
            }
        }
        // Cards the owners did not reveal are claimed not to match: checked
        // when each is opened later (see `record_hidden_non_matching_obligations`).
        let withheld: Vec<ObjectId> = private
            .iter()
            .copied()
            .filter(|id| !self.is_publicly_revealed_hidden_card(*id))
            .collect();
        self.record_hidden_non_matching_obligations(
            &withheld,
            filter,
            filter_ctx,
            &description,
            true,
        );
        candidates.retain(|id| !private.contains(id));
        for id in private {
            let revealed_match = self.is_publicly_revealed_hidden_card(id)
                && self
                    .object(id)
                    .is_some_and(|object| filter.matches(object, filter_ctx, self));
            if revealed_match && !candidates.contains(&id) {
                candidates.push(id);
            }
        }
        true
    }

    /// Ask `owner` to publicly reveal the private hidden cards among `cards`
    /// before an identity-dependent step.
    ///
    /// With `optional == false` every private card must be revealed (the cards
    /// are about to become public anyway, e.g. discarded); with `optional ==
    /// true` the owner may reveal any of them (Miracle). Cards already public
    /// on every peer, or not tracked by the mental-poker layer, are not asked
    /// about, so outside hidden-information matches this never prompts.
    ///
    /// Returns the cards revealed by this call, or `None` while the decision
    /// is awaiting the owner's answer (the caller must stop and let the answer
    /// be replayed).
    /// Before an instruction acts on "all <quality> cards in a hand", let each
    /// owner of private hand cards reveal which of them match: the owner
    /// knows, peers hold placeholders that never match locally. Revealed
    /// cards are opened on every peer before the answer replays, so the
    /// instruction then sees the same set everywhere; each withheld card is
    /// claimed not to match, checked once it is opened.
    ///
    /// Returns `false` while an owner's answer is awaited.
    pub(crate) fn settle_hidden_hand_all_matching(
        &mut self,
        decision_maker: &mut (impl crate::decision::DecisionMaker + ?Sized),
        source: ObjectId,
        filter: &ObjectFilter,
        filter_ctx: &FilterContext,
    ) -> bool {
        if !self.hidden_hand_choice_for_filter(filter, filter_ctx) {
            return true;
        }
        let generic = identity_free_filter(filter);
        let description = format!("Reveal each {} in your hand", filter.description());
        for player_index in 0..self.players.len() {
            let owner = PlayerId::from_index(player_index as u8);
            let private: Vec<ObjectId> = self
                .player(owner)
                .map(|player| player.hand.to_vec())
                .unwrap_or_default()
                .into_iter()
                .filter(|id| self.hidden_identity_is_private(*id))
                .filter(|id| {
                    self.object(*id)
                        .is_some_and(|object| generic.matches(object, filter_ctx, self))
                })
                .collect();
            if private.is_empty() {
                continue;
            }
            let Some(revealed) = self.reveal_private_hidden_cards_publicly(
                decision_maker,
                owner,
                source,
                &private,
                &description,
                true,
            ) else {
                return false;
            };
            let withheld: Vec<ObjectId> = private
                .into_iter()
                .filter(|id| !revealed.contains(id))
                .collect();
            self.record_hidden_non_matching_obligations(
                &withheld,
                filter,
                filter_ctx,
                &format!("claimed no further match for \"{description}\""),
                true,
            );
        }
        true
    }

    pub(crate) fn reveal_private_hidden_cards_publicly(
        &mut self,
        decision_maker: &mut (impl crate::decision::DecisionMaker + ?Sized),
        owner: PlayerId,
        source: ObjectId,
        cards: &[ObjectId],
        description: &str,
        optional: bool,
    ) -> Option<Vec<ObjectId>> {
        self.reveal_private_hidden_cards_publicly_with_payment(decision_maker, owner, source, cards, description, optional, None, false, None)
    }

    /// Whether a grant (rather than the card itself) could make some hand
    /// card of `player` qualify for `gate`. The owner client answers a gate
    /// unprompted only when this is false and none of its cards qualifies.
    pub fn private_reveal_gate_grant_may_apply(
        &self,
        gate: crate::decisions::context::PrivateRevealGate,
        player: PlayerId,
    ) -> bool {
        match gate {
            crate::decisions::context::PrivateRevealGate::Miracle => {
                crate::effects::cards::miracle_draw::miracle_grant_may_apply(self, player)
            }
            crate::decisions::context::PrivateRevealGate::HandEventCast => {
                self.hand_reveal_cast_grants_may_exist()
            }
        }
    }

    /// An optional reveal that only matters if a card qualifies for `gate`.
    pub(crate) fn reveal_private_hidden_cards_publicly_for_gate(
        &mut self,
        decision_maker: &mut (impl crate::decision::DecisionMaker + ?Sized),
        owner: PlayerId,
        source: ObjectId,
        cards: &[ObjectId],
        description: &str,
        gate: crate::decisions::context::PrivateRevealGate,
    ) -> Option<Vec<ObjectId>> {
        self.reveal_private_hidden_cards_publicly_with_payment(decision_maker, owner, source, cards, description, true, None, false, Some(gate))
    }

    pub(crate) fn reveal_private_hidden_cards_publicly_as_cost(
        &mut self,
        decision_maker: &mut (impl crate::decision::DecisionMaker + ?Sized),
        owner: PlayerId,
        source: ObjectId,
        cards: &[ObjectId],
        description: &str,
        prospective: bool,
    ) -> Option<Vec<ObjectId>> {
        self.reveal_private_hidden_cards_publicly_with_payment(decision_maker, owner, source, cards, description, false,
            Some(crate::decisions::context::CostPaymentIdentity { source, payer: owner }), prospective, None)
    }

    fn reveal_private_hidden_cards_publicly_with_payment(
        &mut self,
        decision_maker: &mut (impl crate::decision::DecisionMaker + ?Sized),
        owner: PlayerId,
        source: ObjectId,
        cards: &[ObjectId],
        description: &str,
        optional: bool,
        payment: Option<crate::decisions::context::CostPaymentIdentity>,
        prospective: bool,
        gate: Option<crate::decisions::context::PrivateRevealGate>,
    ) -> Option<Vec<ObjectId>> {
        use crate::decisions::context::SelectionRevealPolicy;
        use crate::decisions::{make_decision, specs::ChooseObjectsSpec};

        let mut private = Vec::new();
        for &card in cards {
            let owned = self
                .object(card)
                .is_some_and(|object| object.owner == owner);
            if owned && self.hidden_identity_is_private(card) && !private.contains(&card) {
                private.push(card);
            }
        }
        if private.is_empty() {
            return Some(Vec::new());
        }
        let required = if optional { 0 } else { private.len() };
        let mut spec = ChooseObjectsSpec::new(
            source,
            description.to_string(),
            private.clone(),
            required,
            Some(private.len()),
        )
        .require_explicit_choice()
        .with_selection_reveal_policy(SelectionRevealPolicy::Public);
        // The set is already fixed by the effect. Keep the explicit synchronized
        // answer for authenticated openings, but let the owner client submit it.
        spec.automatic_public_reveal = !optional && payment.is_none()
            && self.player(owner).is_some_and(|player| {
                !player.hand.is_empty()
                    && player.hand.iter().all(|id| cards.contains(id))
                    && cards.iter().all(|id| player.hand.contains(id))
            });
        spec.private_gate = gate;
        let spec = if let Some(payment) = payment {
            spec.with_cost_payment(payment.source, payment.payer)
        } else { spec };
        let chosen: Vec<ObjectId> = make_decision(self, decision_maker, owner, Some(source), spec);
        if decision_maker.awaiting_choice() {
            return None;
        }
        if payment.is_some() && (chosen.len() != required
            || chosen.iter().enumerate().any(|(index, id)| !private.contains(id)
                || chosen[..index].contains(id) || (!prospective && self.is_hidden_card_placeholder(*id)))) {
            return None;
        }
        let mut revealed = Vec::new();
        for id in chosen {
            if private.contains(&id) && !revealed.contains(&id) {
                revealed.push(id);
            }
        }
        // A forced reveal is a determined set: the decision requires every
        // listed card (min == max == all candidates), the command validator
        // rejects short or repeated answers on every peer, and the peer front
        // end rejects an answer whose publicly revealed selections it was not
        // given an opening for. An optional reveal's withheld cards need no
        // claim (the owner may decline).
        self.mark_hidden_cards_publicly_revealed(&revealed);
        Some(revealed)
    }
}

#[cfg(test)]
mod replacement_public_claim_contract_tests {
    use super::*;
    use crate::effect::EffectOutcome;
    #[test]
    fn public_claim_sanitizes_original_and_auxiliary_hidden_memories() {
        let id = crate::ids::ObjectId::from_raw(941);
        let player = crate::ids::PlayerId::from_index(0);
        let memory = {
            let mut snapshot = crate::snapshot::ObjectSnapshot::public_placeholder(
                id,
                crate::ids::StableId::from(id),
                player,
                player,
                crate::zone::Zone::Hand,
            );
            snapshot.name = "Private card identity".into();
            snapshot.power = Some(8);
            snapshot.toughness = Some(9);
            snapshot.linked_face_mana_value = Some((7) as u32);
            snapshot.card_types = vec![crate::types::CardType::Creature];
            snapshot.colors = crate::color::ColorSet::COLORLESS;
            snapshot.subtypes = Vec::new();
            snapshot.is_token = false;
            snapshot
        };
        let outcome = EffectOutcome::aggregate_replacement_outcomes(
            EffectOutcome::count(1).with_affected_object_memory(vec![memory.clone()])
                .with_execution_fact(crate::effect::ExecutionFact::CardsPutIntoHand { player, cards: vec![memory.clone()] })
                .with_execution_fact(crate::effect::ExecutionFact::OriginalZoneMoveCards(vec![memory.clone()])),
            [EffectOutcome::count(2).with_chosen_object_memory(vec![memory])]);
        let claim = public_claim_outcome(&outcome, true, &mut PublicClaimReceiptIds::default());
        assert!(claim.instruction_result.is_some());
        let original = &claim.affected_object_memory().unwrap()[0];
        assert_eq!(original.object_id, id);
        assert!(original.name.is_empty());
        assert_eq!(original.power, None);
        assert_eq!(original.toughness, None);
        assert_eq!(original.mana_value(), 0);
        assert!(original.card_types.is_empty());
        for fact in &claim.execution_facts {
            if let crate::effect::ExecutionFact::ChosenObjectMemory(memories) = fact {
                assert!(memories[0].name.is_empty());
                assert_eq!(memories[0].mana_value(), 0);
            }
        }
        for receipt in [&claim, claim.instruction_result()] {
            for fact in &receipt.execution_facts {
                let memories = match fact {
                    crate::effect::ExecutionFact::CardsPutIntoHand { cards, .. }
                    | crate::effect::ExecutionFact::OriginalZoneMoveCards(cards) => cards,
                    _ => continue,
                };
                assert_eq!(memories.len(), 1);
                assert_eq!(memories[0].object_id, id);
                assert!(memories[0].name.is_empty());
                assert!(memories[0].card_types.is_empty());
                assert_eq!(memories[0].mana_value(), 0);
            }
        }
        assert!(claim.events.is_empty());
        assert!(claim.instruction_result().events.is_empty());
        let visible = public_claim_outcome(&outcome, false, &mut PublicClaimReceiptIds::default());
        assert_eq!(visible.affected_object_memory().unwrap()[0].name, "Private card identity");
    }
}

#[cfg(test)]
mod public_prevention_receipt_identity_tests {
    use super::*;
    use crate::effect::{EffectId, EffectOutcome, ExecutionFact};
    use crate::provenance::{ProvNodeId, ProvenanceGraph};

    fn fact(receipt: ProvNodeId, amount: u32) -> ExecutionFact {
        ExecutionFact::PreventedDamageReceipt { receipt, amount }
    }

    fn receipts(outcome: &EffectOutcome) -> Vec<(u64, u32)> {
        outcome.execution_facts.iter().filter_map(|fact| match fact {
            ExecutionFact::PreventedDamageReceipt { receipt, amount } => Some((receipt.raw(), *amount)),
            _ => None,
        }).collect()
    }

    // Authored only: public labels preserve equality, including nested original aliases.
    #[test]
    fn public_receipt_labels_preserve_recursive_aliases_and_distinct_events() {
        let mut graph = ProvenanceGraph::new();
        graph.alloc_root_event(crate::events::EventKind::Damage);
        let first = graph.alloc_root_event(crate::events::EventKind::DamagePrevented);
        let second = graph.alloc_root_event(crate::events::EventKind::DamagePrevented);
        let mut outcome = EffectOutcome::count(0).with_execution_facts([
            fact(first, 3), fact(first, 3), fact(second, 3),
        ]);
        outcome.instruction_result = Some(Box::new(EffectOutcome::count(0)
            .with_execution_facts([fact(second, 3), fact(first, 3)])));
        let public = public_claim_outcome(&outcome, false, &mut PublicClaimReceiptIds::default());
        assert_eq!(receipts(&public), vec![(1, 3), (1, 3), (2, 3)]);
        assert_eq!(receipts(public.instruction_result.as_ref().unwrap()), vec![(2, 3), (1, 3)]);
        assert!(public.events.is_empty());
        assert!(public.instruction_result.as_ref().unwrap().events.is_empty());
        assert_eq!(receipts(&outcome), vec![(first.raw(), 3), (first.raw(), 3), (second.raw(), 3)]);
    }

    fn context(first: ProvNodeId, second: ProvNodeId, reverse_insertion: bool) -> FilterContext {
        let mut context = FilterContext::new(PlayerId::from_index(0));
        let earlier = EffectOutcome::count(0).with_execution_facts([fact(first, 2), fact(second, 5)]);
        let later = EffectOutcome::count(0).with_execution_fact(fact(second, 5));
        if reverse_insertion {
            context.effect_outcomes.insert(EffectId(20), later);
            context.effect_outcomes.insert(EffectId(3), earlier);
        } else {
            context.effect_outcomes.insert(EffectId(3), earlier);
            context.effect_outcomes.insert(EffectId(20), later);
        }
        context
    }

    #[test]
    fn public_context_is_independent_of_native_allocation_and_map_insertion_order() {
        let game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let mut left_graph = ProvenanceGraph::new();
        let left_first = left_graph.alloc_root_event(crate::events::EventKind::DamagePrevented);
        let left_second = left_graph.alloc_root_event(crate::events::EventKind::DamagePrevented);
        let mut right_graph = ProvenanceGraph::new();
        for _ in 0..7 { right_graph.alloc_root_event(crate::events::EventKind::Damage); }
        // The same semantic receipts may have opposite native allocation order.
        let right_second = right_graph.alloc_root_event(crate::events::EventKind::DamagePrevented);
        let right_first = right_graph.alloc_root_event(crate::events::EventKind::DamagePrevented);
        let before = game.provenance_graph().node_count();
        let left = game.public_claim_filter_context(&context(left_first, left_second, false));
        let right = game.public_claim_filter_context(&context(right_first, right_second, true));
        assert_eq!(left.effect_outcomes, right.effect_outcomes);
        assert_eq!(receipts(&left.effect_outcomes[&EffectId(3)]), vec![(1, 2), (2, 5)]);
        assert_eq!(receipts(&left.effect_outcomes[&EffectId(20)]), vec![(2, 5)],
            "related outcomes must share the same receipt label map");
        assert_eq!(game.provenance_graph().node_count(), before);
        assert_eq!(game.public_claim_filter_context(&left).effect_outcomes, left.effect_outcomes,
            "public projection is idempotent");
        #[cfg(feature = "serialization")]
        {
            let encode = |context: &FilterContext| {
                let mut outcomes = context.effect_outcomes.iter().map(|(id, outcome)| (id.0, outcome)).collect::<Vec<_>>();
                outcomes.sort_by_key(|(id, _)| *id);
                serde_json::to_vec(&outcomes).unwrap()
            };
            assert_eq!(encode(&left), encode(&right), "claim digest input bytes must agree");
        }
    }

    #[test]
    fn missing_and_empty_evidence_is_not_replaced_with_a_receipt() {
        let absent = EffectOutcome::count(0);
        let projected = public_claim_outcome(&absent, false, &mut PublicClaimReceiptIds::default());
        assert!(projected.execution_facts.is_empty());
        assert!(projected.instruction_result.is_none());
        let mut graph = ProvenanceGraph::new();
        let actual = graph.alloc_root_event(crate::events::EventKind::DamagePrevented);
        let outcome = EffectOutcome::count(0).with_execution_facts([
            fact(ProvNodeId::default(), 4), fact(actual, 0),
        ]);
        let projected = public_claim_outcome(&outcome, false, &mut PublicClaimReceiptIds::default());
        assert_eq!(receipts(&projected), vec![(0, 4), (1, 0)],
            "unavailable identity and an actual zero-amount receipt stay distinct");
    }
}

#[cfg(test)]
mod automatic_hand_reveal_tests {
    use super::*;
    use crate::decisions::context::SelectObjectsContext;
    #[derive(Default)]
    struct Capture(Option<SelectObjectsContext>);
    impl crate::decision::DecisionMaker for Capture {
        fn decide_objects(
            &mut self,
            _: &GameState,
            context: &SelectObjectsContext,
        ) -> Vec<ObjectId> {
            self.0 = Some(context.clone());
            context.candidates.iter().map(|card| card.id).collect()
        }
    }
    #[test]
    fn only_forced_whole_hand_disclosure_is_automatic() {
        for (whole, optional, cost, public, expected) in [
            (true, false, false, false, true),
            (true, false, false, true, true),
            (false, false, false, false, false),
            (true, true, false, false, false),
            (true, false, true, false, false),
        ] {
            let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
            let owner = PlayerId::from_index(0);
            let card =
                crate::card::CardBuilder::new(crate::ids::CardId::new(), "Hand card").build();
            let hand: Vec<_> = (0..7)
                .map(|slot| {
                    let id = game.create_object_from_card(&card, owner, Zone::Hand);
                    game.set_hidden_card_info(
                        id,
                        crate::game_state::HiddenCardInfo {
                            incarnation: Some(0),
                            owner,
                            zone: Zone::Hand,
                            slot,
                            commitment: format!("slot-{slot}"),
                            origin_slot: None,
                            origin_commitment: None,
                            public_slot: None,
                            public_commitment: None,
                        },
                    );
                    id
                })
                .collect();
            if public {
                game.mark_hidden_cards_publicly_revealed(&hand[..1]);
            }
            let mut dm = Capture::default();
            let cards = if whole { &hand[..] } else { &hand[..2] };
            let payment = cost.then_some(crate::decisions::context::CostPaymentIdentity {
                source: hand[0],
                payer: owner,
            });
            game.reveal_private_hidden_cards_publicly_with_payment(
                &mut dm,
                owner,
                hand[0],
                cards,
                "Reveal hand",
                optional,
                payment,
                false,
                None,
            )
            .unwrap();
            let context = dm.0.expect("opening still needs a synchronized answer");
            assert_eq!(context.automatic_public_reveal, expected);
            assert_eq!(
                context.reveal_policy,
                crate::decisions::context::SelectionRevealPolicy::Public
            );
        }
    }
}
