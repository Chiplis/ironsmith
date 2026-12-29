use crate::effect::RestrictionExt as _;
use crate::filter::ObjectFilterExt as _;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::ops::{Deref, Range};
use std::sync::Arc;

use rand::SeedableRng;
use rand::seq::SliceRandom;
use rand_chacha::ChaCha12Rng;

use crate::ability::{Ability, AbilityKind, ActivatedAbility};
use crate::alternative_cast::CastingMethod;
use crate::card::{Card, LinkedFaceLayout};
use crate::cards::CardRegistry;
use crate::continuous::{
    CalculatedCharacteristics, ContinuousEffect, ContinuousEffectId, ContinuousEffectManager,
     EffectTarget, Modification,
};
use crate::cost::OptionalCostsPaid;
use crate::decision::KeywordPaymentContribution;
use crate::derived_view::DerivedGameView;
use crate::dungeon::ActiveDungeonProgress;
use crate::effect::Until;
use crate::events::{Event, EventKind, KeywordActionKind};
use crate::filter::PlayerFilterExt;
use crate::ids::{CardId, ObjectId, PlayerId, StableId, reset_runtime_id_counters};
use crate::object::{AttachmentTarget, AuraAttachmentFilter, CardSharedHandles, Object};
use crate::player::Player;
use crate::prevention::PreventionEffectManager;
use crate::provenance::{ProvNodeId, ProvenanceGraph, ProvenanceNodeKind};
use crate::replacement::{ReplacementEffectId, ReplacementEffectKey, ReplacementEffectManager};
use crate::snapshot::ObjectSnapshot;
use crate::static_abilities::{ StaticAbility};
use crate::target::ChooseSpec;
use crate::triggers::TriggerIdentity;
use crate::turn_history::{TurnEventRecord, TurnEventRecords, TurnHistory};
use crate::types::{CardType, Subtype};
use crate::zone::Zone;

mod library_knowledge;
mod verified_consult;
mod alternating_teams;
mod exile_relationships;
mod attack_direction;
mod attractions;
mod commander_draft;
mod conspiracy;
mod defending_player;
mod emperor;
mod free_for_all;
mod grand_melee;
mod hidden_hand_choices;
mod life_payments;
mod mana_and_permissions;
pub(crate) use life_payments::PreparedLifePayment;
mod announcement_visibility;
mod duration_windows;
mod mana_activation_guards;
mod mana_activation_reads;
pub(crate) use duration_windows::DurationWindowStart;
mod monarch;
mod permanent_links;
mod object_state_and_events;
pub(crate) use object_state_and_events::AuthoredAbilityDuplicatePolicy;
mod opaque_library_epochs;
pub(crate) use announcement_visibility::{LibraryTopAnnouncement, LibraryTopVisibilityBoundary};
mod attachment_transitions;
mod control_transitions;
mod clone_probe;
mod phasing_transitions;
mod planechase;
mod range_of_influence;
mod restart;
mod schemes;
mod subgames;
#[cfg(test)]
mod zone_movement_admission_tests;
mod team_game;
mod team_vs_team;
mod turns_and_tracking;
mod two_headed_giant;
mod vanguard;
mod zones_and_characteristics;
pub use alternating_teams::AlternatingTeamsState;
pub use attack_direction::AttackDirection;
pub use attractions::AttractionVisitProfile;
pub use commander_draft::{CommanderDraftBooster, CommanderDraftProduct, CommanderDraftState};
pub use conspiracy::{
    ConspiracyDraftState, DeckConstructionColorNote, DraftCard, DraftCardView, DraftSelection,
    DraftStepActions, DraftVisibility, deck_construction_color_choice_count, deck_construction_color_note_error,
    split_deck_construction_color_note,
};
pub use emperor::EmperorState;
pub use free_for_all::{FreeForAllAttackOption, FreeForAllState};
pub use grand_melee::{
    GrandMeleeMarkerRestore, GrandMeleeMarkerStatus, GrandMeleeMarkerView, GrandMeleeRestore,
    GrandMeleeState,
};
pub use hidden_hand_choices::{
    DepartedHiddenCard, EndOfMatchDisclosureCard, FACE_DOWN_CAST_PERMISSION_KIND, FaceDownCastKind,
    FaceDownCastPermission, HIDDEN_IDENTITY_VIOLATION_PREFIX, HiddenIdentityCheck,
    HiddenIdentityObligation, HiddenLibraryAnchor, PendingAutomaticDrawReveal,
};
pub use range_of_influence::LimitedRangeOfInfluenceState;
use subgames::SubgameFrame;
pub use subgames::{SubgameCompletion, SubgameTransferKind};
pub use team_game::{SharedTeamTurnsState, TeamState};
pub use team_vs_team::TeamVsTeamState;
pub use two_headed_giant::TwoHeadedGiantState;
pub(crate) use zones_and_characteristics::{
    PreparedEntryComponent, PreparedEtbChoices, PreparedEtbEntry,
};

/// The two kinds of nontraditional cards allowed in a planar deck.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PlanarCardKind {
    Plane,
    Phenomenon,
}

/// Result of the six-sided planar die.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PlanarDieFace {
    Blank,
    Chaos,
    Planeswalker,
}

/// Planechase-specific supplementary-deck and designation state.
#[derive(Debug, Clone)]
pub struct PlanechaseState {
    /// Individual planar decks, stored bottom-to-top (top is the last element).
    pub decks: BTreeMap<PlayerId, Vec<ObjectId>>,
    /// Optional communal planar deck, also bottom-to-top.
    pub communal_deck: Option<Vec<ObjectId>>,
    /// Original individual-deck owner for each planar card.
    pub deck_owners: HashMap<ObjectId, PlayerId>,
    /// Typed plane/phenomenon identity for every planar object.
    pub card_kinds: BTreeMap<ObjectId, PlanarCardKind>,
    /// Face-up planar objects. Ordinary Planechase has exactly one after setup.
    pub face_up: Vec<ObjectId>,
    /// Player currently designated as planar controller.
    pub planar_controller: PlayerId,
    /// Every planar controller in a Grand Melee game. Ordinary Planechase has
    /// exactly the singular `planar_controller` in this set.
    pub planar_controllers: BTreeSet<PlayerId>,
    /// Controller of each simultaneously face-up planar card.
    pub face_up_controllers: BTreeMap<ObjectId, PlayerId>,
    /// Voluntary planar-die special actions taken by each player this turn.
    pub voluntary_rolls_this_turn: HashMap<PlayerId, u32>,
    /// Number of completed planeswalk actions, for duration/history consumers.
    pub planeswalk_count: u64,
}

/// Vanguard-specific command-zone cards and printed signed modifiers.
#[derive(Debug, Clone)]
pub struct VanguardState {
    /// Exactly one face-up Vanguard command-zone object per player.
    pub cards: BTreeMap<PlayerId, ObjectId>,
    /// Printed signed hand modifier for each player's vanguard.
    pub hand_modifiers: BTreeMap<PlayerId, i32>,
    /// Printed signed life modifier for each player's vanguard.
    pub life_modifiers: BTreeMap<PlayerId, i32>,
}

/// Archenemy rules profile used to validate supplementary scheme decks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ArchenemyVariant {
    Default,
    SupervillainRumble,
    Commander,
}

/// Archenemy-specific face-down supplementary decks and face-up schemes.
#[derive(Debug, Clone)]
pub struct ArchenemyState {
    pub variant: ArchenemyVariant,
    /// Players designated as archenemies.
    pub archenemies: BTreeSet<PlayerId>,
    /// Face-down scheme decks, stored bottom-to-top.
    pub scheme_decks: BTreeMap<PlayerId, Vec<ObjectId>>,
    /// Currently face-up schemes in the command zone.
    pub face_up: Vec<ObjectId>,
}

/// Deck-construction profile for an Attraction deck (CR 717.2a-b).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AttractionDeckFormat {
    Constructed,
    Limited,
}

/// Per-player Attraction supplementary decks and printing-specific light data.
#[derive(Debug, Clone)]
pub struct AttractionState {
    /// Attraction decks stored bottom-to-top (top is the last element).
    pub decks: BTreeMap<PlayerId, Vec<ObjectId>>,
    /// Attraction permanents opened from these decks and still tracked face up.
    pub face_up: Vec<ObjectId>,
    /// Printed lit numbers keyed by the physical card's stable identity.
    pub lights: HashMap<StableId, Vec<u8>>,
    /// Visit ability programs keyed by the physical card's stable identity.
    pub visit_programs: HashMap<StableId, crate::resolution::ResolutionProgram>,
}

/// Conspiracy command-zone and secret linked-choice state.
#[derive(Debug, Clone, Default)]
pub struct ConspiracyState {
    /// Selected conspiracy objects by owner.
    pub cards: HashMap<PlayerId, Vec<ObjectId>>,
    /// Conspiracies whose characteristics and abilities are hidden.
    pub face_down: HashSet<ObjectId>,
    /// Secret names linked to hidden/double agenda, keyed by source object.
    pub agenda_names: HashMap<ObjectId, Vec<String>>,
}

/// One selected sideboard conspiracy and any secret agenda names chosen for it.
#[derive(Debug, Clone)]
pub struct ConspiracySetupCard {
    pub definition: crate::cards::CardDefinition,
    pub agenda_names: Vec<String>,
}

#[cfg(test)]
mod hidden_hand_regression_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod mana_invalidation_tests;
#[cfg(test)]
mod simultaneous_library_position_tests;
#[cfg(test)]
mod phase_duration_return_tests;
#[cfg(test)]
mod exile_duration_return_tests;
#[cfg(test)]
mod meld_sticker_entry_tests;
#[cfg(test)]
mod entry_linked_pair_tests;

/// Pending replacement effect choice when multiple effects apply to the same event.
///
/// Per Rule 616.1e, when multiple replacement effects at the same priority level
/// could apply to an event, the affected player (or controller of the affected
/// object) must choose which one to apply first.
#[derive(Debug, Clone)]
pub struct PendingReplacementChoice {
    /// The event that replacement effects are trying to modify (new trait-based Event)
    pub event: Event,
    /// IDs of the applicable replacement effects
    pub applicable_effects: Vec<ReplacementEffectId>,
    /// Replacement effects that already affected this event before the choice.
    pub applied_effects: HashSet<ReplacementEffectId>,
    /// Stable replacement identities that already affected this event before the choice.
    pub applied_effect_keys: HashSet<ReplacementEffectKey>,
    /// The player who must choose which effect to apply
    pub player: PlayerId,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ActivationGroupReceipt {
    pub family: u32,
    pub source: ObjectId,
    pub acquisition: crate::continuous::AbilityOrigin,
    pub group: u32,
    pub step: u32,
    pub rule: ironsmith_core::ActivationGroupRule,
}

/// Bookkeeping contributed by one exhaust activation announcement. A nested
/// payment can cancel this contribution without undoing completed child actions.
#[derive(Debug, Clone)]
pub struct ExhaustActivationAnnouncement {
    source: ObjectId,
    ability_index: usize,
    origin: Option<(crate::continuous::AbilityOrigin, Option<u32>, u32)>,
    definition: Option<ironsmith_core::LinkedExileDefinition>,
    counters: Vec<(TurnCounterKey, Option<u32>, u32)>,
    was_activated: bool,
    was_exhausted: bool,
    was_in_progress: bool,
    group_receipt: Option<(ActivationGroupReceipt, bool)>,
}

/// Result of moving an object to the battlefield with ETB replacement processing.
///
/// This captures all the modifications that were applied by replacement effects.
#[derive(Debug, Clone)]
pub struct EntersResult {
    /// The new object ID (zone changes create new IDs per rule 400.7)
    pub new_id: ObjectId,
    /// Whether the permanent entered tapped
    pub enters_tapped: bool,
    /// Supplied attachment instruction and actual native entry verdict.
    pub entry_attachment: Option<crate::effect::EntryAttachmentChoice>,
}

/// Completed original entry operation and instructions added by replacements.
/// An enclosing effect finishes its authored work/batch before executing the
/// programs. A pending receipt contains no committed work and must be replayed
/// from the owning instruction's preselection checkpoint.
#[derive(Debug, Clone)]
#[must_use = "finish the original entry and every deferred replacement instruction"]
pub struct EntryCommitResult {
    pub original: crate::events::processing::EventOutcome<EntersResult>,
    pub programs: Vec<crate::events::processing::PreparedReplacementProgram>,
    pub pending: bool,
    /// Immutable outputs already published by entry-owned programs.
    pub(crate) published_outputs: Vec<crate::effects::PublishedEffectOutputs>,
}

impl EntryCommitResult {
    fn pending() -> Self {
        Self {
            original: crate::events::processing::EventOutcome::Prevented,
            programs: Vec::new(),
            pending: true,
            published_outputs: Vec::new(),
        }
    }
}

/// Linked exile group metadata for "exile ... until ..." effects.
#[derive(Debug, Clone)]
pub struct LinkedExileGroup {
    /// Stable identities of objects exiled as part of this linked group.
    pub stable_ids: Vec<StableId>,
    /// Zone to return objects to when the delayed condition is met.
    pub return_zone: Zone,
    /// If returning to the battlefield, reset controller to owner.
    pub return_under_owner_control: bool,
}

/// Stored front-face identity for a melded permanent's component card.
#[derive(Debug, Clone)]
pub struct MeldComponentState {
    pub stable_id: StableId,
    pub owner: PlayerId,
    pub name: String,
}

/// Battlefield metadata for a melded permanent.
#[derive(Debug, Clone)]
pub struct MeldedPermanentState {
    pub components: Vec<MeldComponentState>,
}

/// One physical component of a merged permanent (CR 730).
///
/// Keeping the component object itself lets mutation support both cards and
/// tokens without card-name reconstruction or card-specific definitions.  Its
/// object id is only historical; a component receives a fresh id if the merged
/// permanent later changes zones.
#[derive(Debug, Clone)]
pub struct MergedPermanentComponentState {
    /// The component's current battlefield face and contributed abilities.
    pub object: Object,
    /// The front/default object to create if the component leaves the merged
    /// permanent. This remains immutable while `object` flips or transforms.
    pub destination_object: Object,
    pub is_commander: bool,
    /// The component's own face status. The merged permanent displays the top
    /// component's status, while turn-face actions update every component.
    pub face_down: bool,
    /// Whether this flip-card component has already been flipped.
    pub flipped: bool,
}

/// Components of a merged permanent in physical top-to-bottom order.
#[derive(Debug, Clone)]
pub struct MergedPermanentState {
    pub components: Vec<MergedPermanentComponentState>,
}

/// One-shot battlefield transition hints for the UI animation layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiBattlefieldTransitionKind {
    Damaged,
    Destroyed,
    Sacrificed,
    Exiled,
}

/// A UI-only battlefield transition record keyed by stable object identity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UiBattlefieldTransition {
    pub stable_id: StableId,
    pub kind: UiBattlefieldTransitionKind,
}

/// A UI-only zone transition record for inspector/navigation labels.
///
/// This is intentionally separate from gameplay zone-change events: gameplay
/// events drive rules/triggers, while this bounded feed gives the frontend the
/// original `from` and `to` zones without having to infer them from snapshots.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiZoneTransition {
    pub id: u64,
    pub old_object_id: ObjectId,
    pub new_object_id: ObjectId,
    pub stable_id: StableId,
    pub owner: PlayerId,
    pub controller: PlayerId,
    pub from: Zone,
    pub to: Zone,
}

/// A UI-only effect event record for the frontend animation layer.
/// Bounded feed, same lifecycle as `ui_zone_transitions`.
#[derive(Debug, Clone, PartialEq)]
pub struct UiEffectEvent {
    pub id: u64,
    pub kind: String,
    pub player: Option<PlayerId>,
    pub other_player: Option<PlayerId>,
    pub stable_ids: Vec<StableId>,
    pub value: Option<i64>,
    pub text: Option<String>,
}

/// A public disclosure of a physical face-down card, retained across game boundaries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicCardReveal {
    pub player: PlayerId,
    pub stable_id: StableId,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HiddenCardInfo {
    /// Public zone-change generation within this cryptographic identity.
    /// None is explicitly unknown historical metadata, never generation zero.
    /// Hydration preserves it; a new hidden commitment starts at Some(0).
    pub incarnation: Option<u64>,
    pub owner: PlayerId,
    pub zone: Zone,
    pub slot: u16,
    pub commitment: String,
    /// Immutable first commitment assigned to this physical card.
    pub origin_slot: Option<u16>,
    pub origin_commitment: Option<String>,
    pub public_slot: Option<u16>,
    pub public_commitment: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HiddenInfoOperation {
    HiddenMove {
        owner: PlayerId,
        old_object_id: ObjectId,
        new_object_id: ObjectId,
        from: Zone,
        to: Zone,
        slot: u16,
        commitment: String,
    },
    LibraryShuffle {
        player: PlayerId,
        /// Canonical ciphertext references present at the exact shuffle boundary.
        input_commitments: Vec<String>,
        before_order: Vec<ObjectId>,
        after_order: Vec<ObjectId>,
        random_count_before: u64,
        random_count_after: u64,
    },
    LibraryReorder {
        player: PlayerId,
        before_order: Vec<ObjectId>,
        after_order: Vec<ObjectId>,
        reason: String,
    },
    FairRandom {
        random_count_before: u64,
        random_count_after: u64,
        reason: String,
    },
}

#[derive(Debug, Clone, Default)]
struct MetadataStateStore {
    library_knowledge: im::HashMap<(PlayerId, PlayerId), im::Vector<library_knowledge::LibraryGroup>>,
    ui_battlefield_transitions: im::Vector<UiBattlefieldTransition>,
    ui_zone_transitions: im::Vector<UiZoneTransition>,
    next_ui_zone_transition_id: u64,
    ui_effect_events: im::Vector<UiEffectEvent>,
    next_ui_effect_event_id: u64,
    public_card_reveals: im::Vector<PublicCardReveal>,
    end_reveals_published: Option<im::HashSet<StableId>>,
    provenance_graph: ProvenanceGraph,
}

/// Battlefield-only flags grouped behind copy-on-write storage for cheap clones.
/// One noncopiable exact-performer history record owns both scalar counts
/// and current-turn recipients. A new object incarnation has another key.
#[derive(Debug,Clone,Default)]
pub(crate) struct NamedActionHistoryEntry {
    total:u32,
    turn:u32,
    turn_count:u32,
    recipients_this_turn:HashSet<ObjectId>,
}

#[derive(Debug, Clone, Default)]
struct BattlefieldFlags {
    /// Tapped permanents on the battlefield.
    tapped_permanents: HashSet<ObjectId>,
    /// Creatures that have summoning sickness.
    summoning_sick: HashSet<ObjectId>,
    control_transition_pending: bool,
    /// Damage marked on creatures (cleared at cleanup step).
    damage_marked: HashMap<ObjectId, u32>,
    /// Phased-out permanents.
    phased_out: HashSet<ObjectId>,
    /// Infrequently mutated battlefield flags grouped behind copy-on-write storage.
    cold: crate::cow::CowArc<ColdBattlefieldFlags>,
}

impl std::ops::Deref for BattlefieldFlags {
    type Target = ColdBattlefieldFlags;

    #[inline]
    fn deref(&self) -> &Self::Target {
        &self.cold
    }
}

impl std::ops::DerefMut for BattlefieldFlags {
    #[inline]
    fn deref_mut(&mut self) -> &mut Self::Target {
        crate::cow::CowArc::make_mut(&mut self.cold)
    }
}

#[derive(Debug, Clone, Default)]
struct ColdBattlefieldFlags {
    /// Controller observed after the last continuous-state refresh.
    ///
    /// CR 302.6 cares whether control has been continuous since that
    /// controller's most recent turn began. Keeping the previous derived
    /// controller lets refreshes turn every control transition (including a
    /// static control effect appearing or expiring) into summoning sickness.
    controller_at_last_refresh: HashMap<ObjectId, PlayerId>,
    /// Permanents that left the battlefield since the last control-transition
    /// publication; they are not continuing incarnations for its comparison.
    control_baseline_departed: HashSet<ObjectId>,
    /// The same marked damage split by the object that dealt it.
    damage_marked_by_source: HashMap<ObjectId, HashMap<ObjectId, u32>>,
    /// Player currently designated to protect each battle.
    ///
    /// This designation is battlefield state rather than a copiable value and
    /// survives type/copy changes for as long as the same permanent remains.
    battle_protectors: HashMap<ObjectId, PlayerId>,
    /// Creatures that are monstrous (from monstrosity ability).
    monstrous: HashSet<ObjectId>,
    /// Permanents that have dealt damage since they entered the battlefield
    /// (Karakyk Guardian's "hasn't dealt damage yet").
    dealt_damage_since_entered: HashSet<ObjectId>,
    /// Permanents that have dealt combat damage since they entered the
    /// battlefield (Ruric Thar's "haven't dealt combat damage yet").
    dealt_combat_damage_since_entered: HashSet<ObjectId>,
    /// Permanents that are suspected.
    suspected: HashSet<ObjectId>,
    /// Permanents that are prepared (CR: the Prepared designation).
    ///
    /// A prepared permanent's controller may cast a copy of the card's prepare
    /// spell. The rules put that copy in exile for exactly as long as the
    /// permanent is on the battlefield and prepared, so the designation alone
    /// carries the permission and this set is cleared when either ends.
    prepared: HashSet<ObjectId>,
    /// Mounts that are saddled until end of turn.
    saddled_until_end_of_turn: HashSet<ObjectId>,
    /// Creatures dealt nonzero damage by a source with deathtouch since last SBA check.
    dealt_deathtouch_damage_since_sba: HashSet<ObjectId>,
    /// Permanents whose damage is not removed during cleanup.
    damage_persists: HashSet<ObjectId>,
    /// Regeneration shields on permanents.
    regeneration_shields: HashMap<ObjectId, u32>,
    /// Number of times each permanent successfully regenerated this turn.
    regenerated_this_turn: HashMap<ObjectId, u32>,
    /// Number of permanents sacrificed as a result of this permanent's devour ability.
    devoured_counts: HashMap<ObjectId, u32>,
    /// Last-known snapshots of the permanents each permanent devoured as it
    /// entered ("the number of Goblins it devoured").
    devoured_objects: HashMap<ObjectId, Vec<crate::snapshot::ObjectSnapshot>>,
    /// Cases that have become solved.
    solved_cases: HashSet<ObjectId>,
    /// Class levels above 1 (CR 716.2); absent means level 1.
    class_levels: HashMap<ObjectId, u32>,
    harnessed: HashSet<ObjectId>,
    /// true expires at cleanup, false lasts until this incarnation leaves.
    custom_statuses: HashMap<ObjectId, std::collections::BTreeMap<String, bool>>,
    /// Noncopiable action history for one exact battlefield incarnation:
    /// (lifetime total, most recent turn ordinal, total during that turn).
    named_action_counts: HashMap<ObjectId, std::collections::BTreeMap<String,NamedActionHistoryEntry>>,
    custom_status_event_expiry: HashMap<ObjectId, std::collections::BTreeMap<String, std::collections::BTreeSet<ironsmith_core::CustomStatusExpiryEvent>>>,
    /// Creatures that are renowned.
    renowned: HashSet<ObjectId>,
    /// Entry lore processing completed for this battlefield incarnation, even
    /// when its placement was prevented or replaced with no counters.
    saga_entry_lore_processed: HashSet<ObjectId>,
    /// Flipped permanents.
    flipped: HashSet<ObjectId>,
    /// Face-down permanents.
    face_down: HashSet<ObjectId>,
    /// Face-down permanents created via manifest.
    manifested: HashSet<ObjectId>,
    /// A definition grants printed-mana-cost turn-up without native provenance.
    described_face_down: HashSet<ObjectId>,
    /// Exact cloak origin, distinct from manifest.
    cloaked: HashSet<ObjectId>,
    /// Split Room permanents whose linked locked door has been unlocked.
    fully_unlocked_rooms: HashSet<ObjectId>,
    /// Rooms that entered without either half cast, so neither door has an
    /// unlocked designation yet (CR 709.5d).
    rooms_with_no_unlocked_door: HashSet<ObjectId>,
    /// CR 709.5c: unlocked designations of permanents that are Rooms only
    /// through a layer-1 copy effect (bit 1: the copied first half, bit 2:
    /// its linked half). They belong to the permanent and outlive the copy.
    copied_room_unlocked_halves: HashMap<ObjectId, u8>,
    /// Number of times each battlefield permanent has transformed.
    transform_count: HashMap<ObjectId, u64>,
    /// Number of times each battlefield permanent has mutated.
    mutation_count: HashMap<ObjectId, u32>,
    /// Controller under whose control a permanent directly phased out.
    phased_out_under_controller: HashMap<ObjectId, PlayerId>,
    /// CR 702.26n: permanents that phased out under a player who has since
    /// left the game, keyed to the turn number at which that player's next
    /// turn would have begun. They phase in at the next untap step after it.
    phased_out_under_departed_until_turn: HashMap<ObjectId, u32>,
    /// Attachments that phased out only because the object they were attached
    /// to phased out. They phase in with that object, not independently.
    indirectly_phased_out: HashSet<ObjectId>,
    /// Directly phased-out permanents held by an effect until its source leaves.
    /// The key is the source object that created the duration.
    phase_out_holds_by_source: HashMap<ObjectId, HashSet<ObjectId>>,
    /// A one-shot duration return was prohibited when it came due. Ordinary
    /// untaps do not retry it. An independent phase-in clears this status.
    missed_phase_duration_returns: HashSet<ObjectId>,
    /// Held permanents that are tapped as their hold releases them
    /// (Oubliette: "Tap that creature as it phases in this way").
    tap_on_held_phase_in: HashSet<ObjectId>,
    /// Sources whose phase-out holds also end when the source untaps.
    phase_out_holds_release_on_untap: HashSet<ObjectId>,
    /// Directly phased-out permanents held until the recorded player rolls
    /// at most the recorded result while rolling to visit their Attractions
    /// (Ferris Wheel).
    phase_out_holds_until_visit_roll: HashMap<ObjectId, (PlayerId, u32)>,
    phase_out_holds_until_nth_spell: HashMap<ObjectId, (PlayerId, u32)>,
    /// The permanents each source has phased out ("that hasn't been phased
    /// out with this Attraction", Ferris Wheel), per source incarnation.
    phased_out_with_source: HashMap<ObjectId, HashSet<ObjectId>>,
    /// Exact direct-phase-out incarnations awaiting this turn's cleanup.
    phase_out_holds_until_end_of_turn: HashMap<ObjectId, u32>,
}

/// Exile/casting permission flags grouped behind copy-on-write storage.
#[derive(Debug, Clone, Default)]
struct CastPermissionFlags {
    /// Cards exiled via Madness.
    madness_exiled: HashSet<ObjectId>,
    /// Madness-exiled incarnation -> the object it became when its resolved
    /// madness trigger put it, uncast, into a public zone (CR 400.7k).
    madness_public_arrivals: HashMap<ObjectId, ObjectId>,
    /// Madness cards whose trigger is resolving and casting them right now:
    /// the only window in which the madness cost may be paid (CR 702.35a).
    madness_cast_authorized: HashSet<ObjectId>,
    /// Miracle cards whose miracle trigger is resolving and casting them
    /// right now: the only window for the miracle cost (CR 702.94a).
    miracle_cast_authorized: HashSet<ObjectId>,
    /// Cards exiled via Foretell, with the turn they became foretold
    /// (CR 702.143a/d: castable only after that turn has ended).
    foretold_cards: HashMap<ObjectId, u32>,
    /// Foretold cards whose foretell cost is "its mana cost reduced by {N}"
    /// (Dream Devourer, Ethereal Valkyrie): the generic reduction, so each
    /// other spell face gets its own reduced foretell cost (CR 702.143a).
    foretold_face_cost_reductions: HashMap<ObjectId, u32>,
    /// Same preparation behavior, without Foretell/Plot designations.
    descriptive_exile_preparations: HashSet<ObjectId>,
    selected_exile_preparations: HashMap<ObjectId, usize>,
    exile_preparation_grants: HashMap<ObjectId, crate::alternative_cast::GrantSelection>,
    /// Face-up "when you next resolve a spell, cast this card" preparations:
    /// the selected method's name, which the delayed cast records as its
    /// completed price identity (a custom keyword's payment receipt).
    next_resolution_preparation_names: HashMap<ObjectId, String>,
    /// Cards exiled after resolving as Adventure spells, with the player who
    /// controlled the Adventure spell (CR 715.3d: "that player may cast it").
    adventure_exiled: HashMap<ObjectId, PlayerId>,
    /// Prepare spell copies in exile, keyed by the prepared permanent that
    /// created them. The copy exists for exactly as long as that permanent is
    /// on the battlefield and prepared, and only its controller may cast it.
    prepared_spell_copies: HashMap<ObjectId, ObjectId>,
    /// Reverse index of `prepared_spell_copies`, so a cast can find the
    /// permanent to unprepare from the copy alone.
    prepared_spell_sources: HashMap<ObjectId, ObjectId>,
    /// Stack objects cast from a prepare spell copy ("a prepared spell").
    prepared_spells_cast: HashSet<ObjectId>,
    /// Stable identities of prepare spell copies (copies of a card, CR 722.3,
    /// 704.5e): they cease to exist outside the stack once no longer waiting.
    prepare_spell_copy_stables: HashSet<StableId>,
}

/// CR 706.8. One kind of die stored by a single acquisition of the linked abilities.
#[derive(Debug, Clone)]
pub(crate) struct StoredDieGroup {
    pub acquisition: crate::linked_exile::LinkedExileAcquisition,
    pub sides: u32,
    pub results: Vec<u32>,
}

/// Per-object annotation state grouped behind copy-on-write storage.
#[derive(Debug, Clone, Default)]
struct ObjectAnnotationStore {
    /// Last life total noted for a battlefield source object.
    noted_life_totals: HashMap<ObjectId, i32>,
    /// Last type of mana noted for a battlefield source object
    /// ("Note the type of mana spent to pay this activation cost").
    noted_mana_types: HashMap<ObjectId, crate::mana::ManaSymbol>,
    noted_mana_payments: HashMap<ObjectId, crate::player::ManaPool>,
    last_exiled_with_source: HashMap<ObjectId, ObjectId>,
    /// Creature types noted for a battlefield source object, in note order
    /// ("note one of its creature types that hasn't been noted for Volo's
    /// Journal").
    noted_creature_types: HashMap<ObjectId, Vec<Subtype>>,
    /// Names belong to an incarnation, independently of its current abilities.
    /// Old IDs remain available to pending abilities/LKI; new IDs inherit none.
    noted_card_names: HashMap<crate::linked_exile::LinkedExileOwner, Vec<String>>,
    /// Die results stored on an object ("roll five six-sided dice and store
    /// those results on it", Centaur of Attention): the die size and the
    /// results, in roll order. A new object (CR 400.7) has none.
    stored_die_results: HashMap<ObjectId, Vec<StoredDieGroup>>,
    turn_face_up_before_action: HashSet<ObjectId>,
    /// Stickers attached to an object, keyed by stable object identity.
    object_stickers: HashMap<StableId, Vec<StickerMarker>>,
    /// Names from the player's accessible sticker sheets, keyed by physical sticker identity.
    accessible_name_stickers: HashMap<PlayerId, Vec<(u64, String)>>,
    /// Ability stickers from the player's accessible sticker sheets: each is
    /// a physical sticker carrying abilities and a {TK} ticket cost.
    accessible_ability_stickers: HashMap<PlayerId, Vec<AbilityStickerSheetEntry>>,
    accessible_pt_stickers: HashMap<PlayerId, Vec<(u64, u32, i32, i32)>>,
    accessible_art_stickers: HashMap<PlayerId, Vec<u64>>,
    next_sticker_id: u64,
    pub(crate) numeric_die_replacements: Vec<NumericDieReplacement>,
    next_numeric_die_replacement_id: u64,
    /// Token instance -> source instance that created it. Stable identities
    /// preserve the link when the source leaves the battlefield and its
    /// leaves-trigger resolves from last known information.
    token_creation_sources: HashMap<StableId, StableId>,
    /// Token instance -> the exact source incarnation (object id) whose
    /// effect created it. A source that changes zones is a new object (CR
    /// 400.7) and doesn't inherit its former incarnation's tokens (607.2c).
    token_creation_source_incarnations: HashMap<StableId, ObjectId>,
    /// Lasting per-source counter history ("a land that a mire counter was
    /// put onto with this artifact but that a mire counter has not been
    /// removed from with this artifact", Cyclopean Tomb): (source instance,
    /// exact object, counter kind) triples for counters that source put on
    /// the object. The source is a stable identity so the record survives
    /// the source leaving play; the object is its exact incarnation, so a
    /// permanent that changes zones is a new object with no history.
    counters_put_by_source: HashSet<(StableId, ObjectId, crate::object::CounterType)>,
    /// The same triples for counters that source removed from the object.
    counters_removed_by_source: HashSet<(StableId, ObjectId, crate::object::CounterType)>,
}

/// Commander-format tracking grouped behind copy-on-write storage.
#[derive(Debug, Clone, Default)]
struct CommanderTracking {
    /// CR 903.4b choices belong to the commander card across zone changes.
    pregame_colors: HashMap<StableId, crate::color::Color>,
    /// Objects designated as commanders.
    commanders: HashSet<ObjectId>,
    /// Number of times each commander has been cast from the command zone.
    commander_casts_from_command_zone: HashMap<ObjectId, u32>,
    /// Number of times each player has cast any commander (their own or
    /// another player's) from the command zone.
    commander_casts_from_command_zone_by_player: HashMap<PlayerId, u32>,
    /// Commanders whose owner declined the current move-to-command-zone choice.
    declined_command_zone_moves: HashSet<ObjectId>,
    /// Component-card identity for battlefield melded permanents.
    melded_permanents: HashMap<StableId, MeldedPermanentState>,
    /// Physical components of battlefield merged permanents (currently Mutate).
    merged_permanents: HashMap<StableId, MergedPermanentState>,
    /// Per-component destinations chosen for a merged permanent's pending
    /// hand/library move (notably the CR 903.9b commander exception).
    pending_merged_component_destinations: HashMap<StableId, Vec<Zone>>,
    /// CR 123.5c: the component card the owner chose to keep every sticker
    /// when a merged or melded permanent leaves for a public zone.
    pending_merged_sticker_component: HashMap<StableId, usize>,
}

/// Exile and stack-origin tracking grouped behind copy-on-write storage.
#[derive(Debug, Clone, Default)]
struct ExileTracking {
    /// Exact zone objects whose named designations follow their next move to
    /// the stack. Any other move consumes the instruction without transferring it.
    cast_continuation_statuses: HashMap<ObjectId, HashSet<String>>,
    /// Exact exile incarnation -> (pile id, secret position from the top).
    shuffled_exile_positions: HashMap<ObjectId, (ObjectId, usize)>,
    /// Which players may inspect a face-down card in exile.
    face_down_exile_viewers: HashMap<ObjectId, HashSet<PlayerId>>,
    /// Exact exiled incarnation -> source permanent whose current controller
    /// receives permission to look. Earned permissions also persist above.
    face_down_exile_view_sources: HashMap<ObjectId, HashSet<ObjectId>>,
    /// Snapshot of a card just before it moved to the stack for casting.
    cast_origin_snapshots: HashMap<ObjectId, ObjectSnapshot>,
    /// Original incarnation and zone for completed casts, retained across turns
    /// and later zone changes for event-bounded continuous durations.
    completed_cast_origins: HashMap<ObjectId, Zone>,
    /// Cards exiled via Plot, keyed by object id -> (player who plotted it, turn plotted).
    plotted_cards: HashMap<ObjectId, (PlayerId, u32)>,
    /// Exact exiled incarnations put into exile by warp's delayed trigger
    /// (CR 702.185: "warped" cards).
    warped_cards: HashSet<ObjectId>,
    /// Imprinted cards keyed by source permanent.
    imprinted_cards: HashMap<ObjectId, Vec<ObjectId>>,
    /// Named physical-card associations use exact zone incarnations. These
    /// are rules state, independent of any printed ability/acquisition.
    named_exile_relationships: BTreeMap<(String, ObjectId), Vec<ObjectId>>,
    /// Cards exiled by a specific source object ID.
    exiled_with_source: HashMap<ObjectId, Vec<ObjectId>>,
    /// Objects whose "cards exiled with <source>" pool is another object's
    /// (an emblem created by Tibalt, Cosmic Impostor reads "cards exiled with
    /// Tibalt", CR 607.2a): reader id -> source id whose links it reads. The
    /// links survive the source leaving the battlefield (CR 406.6).
    linked_exile_source_aliases: HashMap<ObjectId, ObjectId>,
    /// Exact exiled incarnation -> the player who performed the exile that
    /// linked it to its source ("cards they exiled with this enchantment"),
    /// and the turn number of that exile ("... this turn", Uba Mask).
    source_exilers: HashMap<ObjectId, (PlayerId, u32)>,
    linked_exile_pairs: HashMap<crate::linked_exile::LinkedExileOwner, Vec<ObjectId>>,
    /// A created emblem's exact printed pair reads its creator's captured pair.
    /// Native clones retain this relation even after the creator leaves play.
    linked_exile_pair_aliases: HashMap<crate::linked_exile::LinkedExileOwner, crate::linked_exile::LinkedExileOwner>,
    /// True after a source-only import, which cannot establish pair absence.
    linked_exile_pairs_incomplete: bool,
    /// Monotonic count of successful exile events attributed to each source
    /// object. Unlike the live link collection, this does not decrease when an
    /// exiled card changes zones.
    exiled_with_source_revisions: HashMap<ObjectId, u64>,
    /// Battlefield object identities put there by an effect of a specific
    /// source. Object IDs intentionally preserve zone-change identity: if the
    /// card later returns independently, it is no longer "the creature put
    /// onto the battlefield with" that source.
    battlefield_put_with_source: HashMap<ObjectId, HashSet<ObjectId>>,
    /// Return zones for cards exiled by a source-leaves duration effect.
    exiled_with_source_return_zones: HashMap<ObjectId, HashMap<ObjectId, Zone>>,
    /// Sources whose linked exiled cards return when the source leaves.
    return_exiled_when_source_leaves: HashSet<ObjectId>,
    /// Linked exile groups that return when a player who is an opponent of
    /// the effect controller becomes the monarch.
    return_exiled_when_opponent_becomes_monarch: HashMap<u64, PlayerId>,
    /// The exact exiled incarnations of those monarch-duration groups. A
    /// card that left exile and was exiled again is a new object the old
    /// duration doesn't return (CR 400.7 / 610.3).
    monarch_exile_incarnations: HashMap<u64, Vec<ObjectId>>,
    /// Linked exile groups keyed by generated runtime ID.
    linked_exile_groups: HashMap<u64, LinkedExileGroup>,
    /// Monotonic ID generator for linked exile groups.
    next_linked_exile_group_id: u64,
}

/// Combat and per-turn transient tracking grouped behind copy-on-write storage.
#[derive(Debug, Clone, Default)]
struct CombatTransientState {
    /// Exact attacker/blocker pairs still engaged when either permanent left play.
    departed_block_relations: HashSet<(ObjectId, ObjectId)>,
    attacking_roles: Vec<crate::combat_state::RetainedAttackingRole>,
    current_attacking_roles: HashMap<ObjectId, crate::combat_state::AttackingRoleId>,
    /// Creatures made attacking after a control change whose publication
    /// is deferred to the end of a simultaneous action.
    pending_attacker_controllers: HashMap<ObjectId, PlayerId>,
    combat_defending_players: Vec<(PlayerId, Vec<PlayerId>)>,
    /// Soulbond pairings (stored bidirectionally: A -> B and B -> A).
    soulbond_pairs: crate::incremental::TrackedValue<HashMap<ObjectId, ObjectId>>,
    directed_permanent_links: crate::incremental::TrackedValue<HashMap<(ObjectId, String), permanent_links::DirectedPermanentLink>>,
    /// Attack targets captured while paying Ninjutsu costs.
    ninjutsu_attack_targets: HashMap<ObjectId, Vec<crate::combat_state::AttackTarget>>,
    /// Attack targets captured while paying Sneak costs.
    sneak_attack_targets: HashMap<ObjectId, Vec<crate::combat_state::AttackTarget>>,
    /// Combat-damage-to-player hits processed in the current trigger batch.
    combat_damage_player_batch_hits: Vec<(ObjectId, PlayerId)>,
    /// Combat-damage-to-object hits processed in the current trigger batch.
    combat_damage_object_batch_hits: Vec<(ObjectId, ObjectId)>,
    /// Players whose inherent speed trigger has already fired this turn.
    speed_increase_triggered_this_turn: HashSet<PlayerId>,
}

/// A player's permission to tap lands they don't control for mana during
/// `turn`, with the spending restrictions bound to mana produced through it.
#[derive(Debug, Clone)]
pub(crate) struct UncontrolledLandManaPermission {
    player: PlayerId,
    turn: u32,
    mana_usage_restrictions: Vec<crate::ability::ManaUsageRestriction>,
}

/// Miscellaneous checkpoint-heavy state grouped behind copy-on-write storage.
/// Combat roles of every combatant at the moment a simultaneous move began.
#[derive(Debug, Clone, Default)]
pub(crate) struct SimultaneousCombatLookback {
    combatants: std::collections::BTreeMap<ObjectId, CombatRoleLookback>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct CombatRoleLookback {
    pub(crate) attacking: bool,
    pub(crate) blocking: bool,
    pub(crate) attacking_alone: bool,
    pub(crate) blocking_alone: bool,
    pub(crate) blocked_status: Option<bool>,
}

#[derive(Debug, Clone, Default)]
struct AuxiliaryTrackingState {
    /// Players who have earned the city's blessing designation this game.
    citys_blessing: HashSet<PlayerId>,
    named_player_designations: HashMap<PlayerId, HashSet<String>>,
    /// Players who have an enduring story (Storied) this game.
    enduring_story: HashSet<PlayerId>,
    /// CR 801.7a: last protector of each battle that left the battlefield,
    /// keyed by its former object ID, for range checks on its departure LKI.
    departed_battle_protectors: HashMap<ObjectId, PlayerId>,
    active_mana_abilities: HashMap<crate::provenance::ProvNodeId, (ObjectId, crate::continuous::AbilityOrigin)>,
    /// A shared rules procedure proved a CR 104.4b mandatory-action loop.
    mandatory_loop_draw_pending: bool,
    /// Controllers of objects proved to participate in that loop (CR 801.16).
    mandatory_loop_draw_controllers: HashSet<PlayerId>,
    /// Current dungeon progress for each player, if any.
    active_dungeons: HashMap<PlayerId, ActiveDungeonProgress>,
    /// Named dungeons each player has completed this game.
    completed_dungeons: HashMap<PlayerId, Vec<String>>,
    /// Active and pending player-control effects.
    player_control_effects: Vec<PlayerControlEffect>,
    /// Player-control effects active only while a resolving instruction is in scope.
    scoped_player_control_effects: Vec<ScopedPlayerControlEffect>,
    /// Decision routing captured at an actual suspension. This is a view of
    /// the pending decision, not an active control effect or a scope token.
    pending_decision_controllers: Option<Vec<(PlayerId, PlayerId)>>,
    /// Timestamp counter for player-control effects.
    player_control_timestamp: u64,
    /// Temporary effects that redirect attacker/blocker choices this turn.
    combat_choice_control_effects: Vec<CombatChoiceControlEffect>,
    /// Timestamp counter for combat-choice control effects.
    combat_choice_control_timestamp: u64,
    /// The turn whose blockers are declared by random piles instead of a
    /// declaration (Camouflage).
    random_pile_block_turn: Option<u32>,
    /// "You choose how each player votes this turn" (Illusion of Choice):
    /// (controller, turn number), latest last.
    vote_control_effects: Vec<(PlayerId, u32)>,
    /// "Until end of turn, you may tap lands you don't control for mana"
    /// (Piracy): one entry per resolved permission, valid during its turn.
    uncontrolled_land_mana_permissions: Vec<UncontrolledLandManaPermission>,
    /// Highest pregame draft-note number recorded by a player for a named card.
    draft_noted_highest_numbers: HashMap<(PlayerId, String), u32>,
    /// Colors selected during draft instructions, grouped by player and the
    /// named card family whose constructed-deck copies share those choices.
    draft_chosen_colors: HashMap<(PlayerId, String), crate::color::ColorSet>,
    /// Players noted while drafting cards of a name ("note the player who
    /// passed it to you", Cogwork Tracker), grouped by drafter and name.
    draft_noted_players: HashMap<(PlayerId, String), Vec<PlayerId>>,
    /// Colors chosen for one physical card as its owner built their deck
    /// ("As you create your deck, circle two of the colors below.", Cryptic
    /// Spires), keyed by the card's stable identity so the choice follows
    /// the card through every zone for the whole game.
    deck_construction_chosen_colors: HashMap<StableId, crate::color::ColorSet>,
    /// Card names a player noted while drafting, grouped by the named card
    /// whose instruction noted them ("note its name", Noble Banneret).
    draft_noted_names: HashMap<(PlayerId, String), Vec<String>>,
    /// Creature types captured during the draft, independent of later card changes.
    draft_noted_creature_types: HashMap<(PlayerId, String), Vec<crate::types::Subtype>>,
    /// Public cards a player removed from the draft, grouped by the card name
    /// they were placed with. Stored object identities retain complete printed
    /// characteristics and abilities for ordinary `ObjectFilter` matching.
    draft_removed_cards: HashMap<(PlayerId, String), HashSet<ObjectId>>,
    /// Private removals aren't objects in a player's sideboard. Only the
    /// count by removing player and source name carries into the game.
    draft_face_down_removals: HashMap<(PlayerId, String), usize>,
    /// Correct guesses a player made during the draft for the guessing
    /// instruction of cards with a given name ("guess that card's name",
    /// Spire Phantasm).
    draft_correct_guesses: HashMap<(PlayerId, String), u32>,
    /// "<player> plays with their hand revealed for as long as this creature
    /// remains on the battlefield" (Stromgald Spy): (player, source) pairs,
    /// live while that source object stays on the battlefield.
    hands_revealed_while_source_on_battlefield: Vec<(PlayerId, ObjectId)>,
    /// "This turn, that player plays with their hand revealed" (Sen
    /// Triplets): (player, turn number) pairs, live during that turn.
    hands_revealed_this_turn: Vec<(PlayerId, u32)>,
    /// CR 103.6b. Opening-hand reveals precede all turn-marker lanes.
    revealed_opening_hand_cards: im::HashSet<ObjectId>,
    /// Energy counters each player paid or lost, as (player, turn number,
    /// amount) records; only the current turn's records are live.
    energy_paid_or_lost_by_turn: Vec<(PlayerId, u32, u32)>,
    /// Cards a player exiled "with cards named" a given name (Volatile
    /// Chimera's pregame exile), shared by every card of that name. Each id
    /// is the exiled incarnation, so a card that leaves exile drops out.
    cards_exiled_with_named: HashMap<(PlayerId, String), HashSet<ObjectId>>,
    /// Cryptographic hidden-card slots that have not been opened on this peer.
    hidden_cards: HashMap<ObjectId, HiddenCardInfo>,
    /// Public generation high-water mark, retained even when identities retire.
    /// New anonymous epochs must not recycle an old commitment/generation pair.
    hidden_incarnation_high_water: u64,
    /// The shared hidden-claim ledger: filters that cards chosen (or withheld)
    /// while hidden from some peer must satisfy once opened. Identical on
    /// every peer (see `hidden_hand_choices::HiddenIdentityObligation`).
    hidden_identity_obligations: Vec<hidden_hand_choices::HiddenIdentityObligation>,
    /// Public face-down cast kinds carried by face-down cast commands of
    /// hidden hand cards (morph, megamorph, disguise). Every peer, including
    /// those that hold only a placeholder, reads the cast's legality and
    /// disguise's ward from it (see `hidden_hand_choices`).
    hidden_face_down_cast_claims: HashMap<ObjectId, hidden_hand_choices::FaceDownCastKind>,
    /// Exact admitted unseen-exile declaration; never reconstructed from a kind claim.
    blind_face_down_declarations:
        HashMap<ObjectId, crate::alternative_cast::blind_play::BlindFaceDownDeclaration>,
    /// Hidden cards snapshotted as their owner left the game (CR 800.4a),
    /// for the end-of-match disclosure.
    departed_hidden_cards: Vec<hidden_hand_choices::DepartedHiddenCard>,
    /// Tokens that left the battlefield into the command zone (CR 111.8):
    /// unlike tokens staged there during creation, they can't move again.
    /// The CR 704.5d state-based action removes them shortly after.
    departed_command_zone_tokens: BTreeSet<ObjectId>,
    /// Exile-until returns whose duration ended where no player decision
    /// channel was available (CR 610.3c), as (duration source, returns).
    pending_duration_end_returns: Vec<Vec<(ObjectId, Vec<(ObjectId, crate::zone::Zone)>)>>,
    pending_phase_duration_returns: HashMap<crate::provenance::ProvNodeId, std::collections::BTreeMap<ObjectId, bool>>,
    /// Hidden cards that are the subject of a pending public claim (chosen
    /// for a filter, withheld from a forced reveal, cast face down), marked
    /// identically on every peer. Such a card entering a library is anchored
    /// to its durable ziffle ciphertext for the end-of-match disclosure.
    hidden_claim_subjects: BTreeSet<StableId>,
    /// Durable ziffle ciphertexts of claim subjects that entered a library
    /// (see `hidden_hand_choices::HiddenLibraryAnchor`). Symmetric.
    hidden_library_anchors: Vec<hidden_hand_choices::HiddenLibraryAnchor>,
    /// Effect permissions to cast cards face down without a printed morph,
    /// megamorph, or disguise (see `hidden_hand_choices`). Public.
    face_down_cast_permissions: Vec<hidden_hand_choices::FaceDownCastPermission>,
    /// Public display/hash identities captured for exact effect source objects.
    /// Never used to rebind a permission to another incarnation of that card.
    face_down_permission_source_public_ids: BTreeMap<ObjectId, StableId>,
    /// Hidden-tracked hand cards whose identity every peer learned through an
    /// owner-answered public reveal (see `hidden_hand_choices`). Symmetric:
    /// it only changes while a decision answer is replayed.
    publicly_revealed_hidden_cards: BTreeSet<ObjectId>,
    /// Players whose deck may hold a card that triggers as it is drawn
    /// (Miracle). Drawing a hidden card opens an owner reveal window for them.
    hidden_draw_reveal_players: BTreeSet<PlayerId>,
    /// Players whose deck may hold a card with splice. Casting a spell with
    /// hidden hand cards always offers them the splice announcement.
    hidden_splice_players: BTreeSet<PlayerId>,
    /// Players whose deck may hold a card with an event-linked "reveal it
    /// from your hand" casting permission. `None` (no open decklists) counts
    /// every player.
    hidden_hand_event_reveal_players: Option<BTreeSet<PlayerId>>,
    /// Hidden cards just drawn whose owner has not yet answered the draw
    /// reveal window, in draw order.
    pending_hidden_draw_reveals: Vec<hidden_hand_choices::PendingDrawReveal>,
    /// "Reveal the first card you draw each turn" reveals of private hidden
    /// cards, deferred until the owner opens the card publicly so every peer
    /// reads the same characteristics (see `hidden_hand_choices`).
    pending_hidden_automatic_draw_reveals: Vec<hidden_hand_choices::DeferredAutomaticDrawReveal>,
    /// Noncopiable alpha/beta/gamma designations on battlefield permanents.
    sector_designations: HashMap<ObjectId, crate::marker::SectorDesignation>,
    /// Partially collected asynchronous CR 704.5u choices for the priority driver.
    pending_sector_designations: Option<PendingSectorDesignationState>,
    /// Trigger-source look-back shared by every event of one simultaneous
    /// state-based-action batch (CR 704.3, 603.10a).
    simultaneous_event_lookback: Option<Vec<ObjectSnapshot>>,
    /// Pre-move combat roles captured when a simultaneous look-back is pinned:
    /// a combatant leaving in the same simultaneous move as another keeps the
    /// attacking/blocking(-alone) state it had before the move (CR 603.10a,
    /// 506.5), even after an earlier-processed departure left combat.
    simultaneous_combat_lookback: Option<std::sync::Arc<SimultaneousCombatLookback>>,
    /// An open simultaneous action (a pinned look-back, a batch entry onto
    /// the battlefield, several sources dealing damage at once): every
    /// zone-change or damage event produced while it is open is part of one
    /// simultaneous event (CR 603.2c), and "one or more" triggers group on
    /// its identity.
    simultaneous_action_scope: Option<SimultaneousActionScope>,
    /// "If one or more tokens would be created ..., those tokens plus an
    /// additional <kind> are created instead" sources already applied inside
    /// the open simultaneous action (CR 616.1, 111.1). Cleared when it closes.
    simultaneous_added_tokens: Vec<(ObjectId, ironsmith_core::AdditionalTokenKind)>,
    /// An enclosing original is collecting all owners’ graveyard placements (CR 404.3).
    collecting_graveyard_order: bool,
    /// Original admission rules shared by every member of this physical action.
    zone_movement_admission: Option<ZoneMovementAdmission>,
    /// Exact library placements owned by one simultaneous physical action.
    /// Retained original frames can resume that batch after an added program;
    /// distinct instructions have distinct batch IDs. Cleared each turn.
    simultaneous_library_placements: HashMap<crate::provenance::ProvNodeId, Vec<(ObjectId, crate::effects::cards::LibraryCardPosition)>>,
    /// One-shot keyword acquisitions made as each exact spell is proposed.
    acquired_spell_keywords: HashMap<ObjectId, Vec<crate::granted_spell_keywords::AcquiredSpellKeyword>>,
    duration_windows: HashMap<LibraryTopAnnouncement, DurationWindowStart>,
    /// CR 603.7b: the simultaneous matches of a queued one-shot delayed
    /// trigger, first match first. Its controller chooses which of them
    /// causes it to trigger when it is put on the stack.
    delayed_trigger_alternatives: Vec<Vec<crate::triggers::TriggeredAbilityEntry>>,
    /// "Target spell's controller exiles it ... the player puts it onto the
    /// stack as a copy of the original spell" (Ertai's Meddling): the
    /// original spell's announced choices, kept with the exiled card by its
    /// stable identity until that card is put back onto the stack.
    retained_spell_choices: HashMap<StableId, RetainedSpellChoices>,
}

/// The announced choices of a spell that left the stack (CR 601.2b-d):
/// targets, their assignments and divisions, X, modes and optional costs.
/// A copy of that original spell put onto the stack later keeps them
/// (CR 707.10).
#[derive(Debug, Clone)]
#[cfg_attr(
    feature = "serialization",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct RetainedSpellChoices {
    pub casting_method: CastingMethod,
    pub spliced_cards: Vec<StableId>,
    /// A stack overlay can differ from the physical card in exile (CR 707.10).
    pub stack_overlay: Option<Box<crate::snapshot::CopiableValues>>,
    pub controller: PlayerId,
    pub targets: Vec<Target>,
    pub target_assignments: Vec<TargetAssignment>,
    pub target_distributions: Vec<TargetDistribution>,
    pub x_value: Option<u32>,
    pub chosen_modes: Option<Vec<usize>>,
    pub optional_costs_paid: OptionalCostsPaid,
}

impl RetainedSpellChoices {
    pub fn from_stack_entry(entry: &StackEntry) -> Self {
        Self {
            casting_method: entry.casting_method.clone(),
            spliced_cards: entry.spliced_cards.clone(),
            stack_overlay: None,
            controller: entry.controller,
            targets: entry.targets.clone(),
            target_assignments: entry.target_assignments.clone(),
            target_distributions: entry.target_distributions.clone(),
            x_value: entry.x_value,
            chosen_modes: entry.chosen_modes.clone(),
            optional_costs_paid: entry.optional_costs_paid.clone(),
        }
    }

    /// The stack entry of a copy of the original spell, represented by
    /// `object_id` and controlled by `controller`.
    pub fn stack_entry(&self, object_id: ObjectId, controller: PlayerId) -> StackEntry {
        let mut entry = StackEntry::new(object_id, controller);
        entry.casting_method = self.casting_method.clone();
        entry.spliced_cards = self.spliced_cards.clone();
        entry.targets = self.targets.clone();
        entry.target_assignments = self.target_assignments.clone();
        entry.target_distributions = self.target_distributions.clone();
        entry.x_value = self.x_value;
        entry.chosen_modes = self.chosen_modes.clone();
        entry.optional_costs_paid = self.optional_costs_paid.clone();
        entry
    }
}

fn delayed_alternative_key(
    entry: &crate::triggers::TriggeredAbilityEntry,
) -> (
    StableId,
    crate::triggers::TriggerIdentity,
    crate::provenance::ProvNodeId,
) {
    (
        entry.source_stable_id,
        entry.trigger_identity,
        entry.triggering_event.provenance(),
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SimultaneousActionScope {
    /// Allocated when the first event of the action is queued.
    batch: Option<crate::provenance::ProvNodeId>,
    /// Whether pinning the look-back opened this scope (so releasing the
    /// pin closes it).
    opened_by_lookback: bool,
}

/// Immutable restriction receipt for one simultaneous physical operation.
/// This is not a source provider cache: outside its operation admission is fresh.
#[derive(Debug, Clone, Default)]
pub(crate) struct ZoneMovementAdmission {
    pub(crate) rules: Vec<(Zone, Option<Zone>, Option<(Zone, bool)>, bool)>,
    pub(crate) failed: bool,
}

/// Immutable native grouping/look-back for a retained physical original.
/// Added programs use their own scope after this frame has been released.
#[derive(Debug, Clone)]
pub(crate) struct CapturedSimultaneousOriginalFrame {
    scope: Option<SimultaneousActionScope>,
    lookback: Option<Vec<ObjectSnapshot>>,
    zone_movement_admission: Option<ZoneMovementAdmission>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PendingSectorDesignationState {
    pub source: ObjectId,
    pub creatures: Vec<(PlayerId, ObjectId)>,
    pub choices: Vec<crate::marker::SectorDesignation>,
}

/// Storage and denormalized zone indexes for live objects in the game.
// Persistent HAMT nodes share unchanged structure between speculative games.
// Game-visible iteration still uses the deterministic zone indexes.
pub(crate) type PersistentMap<K, V> = im::HashMap<K, V, rustc_hash::FxBuildHasher>;
pub(crate) type ObjectMap = PersistentMap<ObjectId, Arc<Object>>;

#[derive(Debug, Clone, Default)]
pub struct ObjectStore {
    objects: ObjectMap,
    pub(crate) changes: crate::incremental::ChangeJournal<ObjectId>,
    render_changes: crate::incremental::ChangeJournal<ObjectId>,
    /// Fast index: stable id -> current object id.
    stable_id_index: PersistentMap<StableId, ObjectId>,
    /// Game-local cache for linked-face definitions so transform/split/disturb
    /// resolution doesn't depend on the shared runtime custom-card registry.
    linked_face_definitions_by_id: PersistentMap<crate::ids::CardId, crate::cards::CardDefinition>,
    linked_face_definitions_by_name: PersistentMap<String, crate::cards::CardDefinition>,
    /// CR 712.8a / 715.4: front face of each registered linked-face family,
    /// keyed by every face's card id. The first face of a family registered
    /// is its front; card ids are opaque and carry no face order.
    linked_face_fronts: PersistentMap<crate::ids::CardId, crate::ids::CardId>,
    /// Game-local Arc-backed payload cache for repeated objects from one card definition.
    card_shared: PersistentMap<CardId, CardSharedHandles>,
    /// Zone indexes (denormalized for efficiency).
    pub battlefield: crate::zone_sequence::ZoneSequence,
    pub command_zone: crate::zone_sequence::ZoneSequence,
    pub exile: crate::zone_sequence::ZoneSequence,
    /// Shared public ante zone (CR 407.2).
    pub ante: crate::zone_sequence::ZoneSequence,
    /// The full set of destination object IDs created by the most recent move
    /// of a given source object.
    zone_change_result_objects: PersistentMap<ObjectId, Vec<ObjectId>>,
}

impl ObjectStore {
    /// Immutable identity for disposable content caches. Mutations must keep
    /// using `object_mut`, whose `Arc::make_mut` invalidates weak cache keys.
    pub(crate) fn shared_object(&self, id: ObjectId) -> Option<&Arc<Object>> {
        self.objects.get(&id)
    }

    fn object(&self, id: ObjectId) -> Option<&Object> {
        self.objects.get(&id).map(Arc::as_ref)
    }

    fn object_mut(&mut self, id: ObjectId) -> Option<&mut Object> {
        let object = self.objects.get_mut(&id)?;
        self.changes.record(id);
        self.render_changes.record(id);
        Some(Arc::make_mut(object))
    }

    fn objects_map(&self) -> &ObjectMap {
        &self.objects
    }

    fn into_owned_object(object: Arc<Object>) -> Object {
        match Arc::try_unwrap(object) {
            Ok(object) => object,
            Err(shared) => (*shared).clone(),
        }
    }

    fn shared_handles_for_definition(
        &mut self,
        def: &crate::cards::CardDefinition,
    ) -> CardSharedHandles {
        if let Some(handles) = self.card_shared.get(&def.card.id)
            && handles.matches_definition(def)
        {
            return handles.clone();
        }
        let handles = CardSharedHandles::from_definition(def);
        self.card_shared.insert(def.card.id, handles.clone());
        handles
    }
}

/// Rules information retained when a player leaves a multiplayer game.
#[derive(Debug, Clone)]
pub struct DepartedPlayerHistory {
    /// Frozen immediately before owned objects leave the game (CR 800.4i).
    pub player_lki: Player,
    /// Actions from the departed player's most recent turn, while the special
    /// CR 800.4i lookup window remains open.
    pub last_turn_history: Option<TurnHistory>,
    /// Turn number at which the departed player's next turn would have begun.
    pub last_turn_expires_before_turn: u32,
}

/// Turn-order, skip/extra-turn, and per-turn history state.
#[derive(Debug, Clone, Default)]
pub struct TurnStore {
    /// Unified owner for per-turn event and action history.
    pub turn_history: TurnHistory,
    /// One chronological full-game log, including observations without player
    /// attribution. Player queries derive membership from its frozen receipts.
    /// Persistent sequences share immutable history across simulation branches.
    action_history: TurnEventRecords,
    state: crate::cow::CowArc<TurnStateRecords>,
}

impl std::ops::Deref for TurnStore {
    type Target = TurnStateRecords;

    fn deref(&self) -> &Self::Target {
        &self.state
    }
}

impl std::ops::DerefMut for TurnStore {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.state
    }
}

/// A history append forks only the event logs. Keep scheduling, prior
/// turns and per-object bookkeeping shared until they actually change.
#[derive(Debug, Clone, Default)]
pub struct TurnStateRecords {
    /// Names of spells each player has resolved during this game, including
    /// spells without paradigm. Not cleared between turns.
    pub resolved_spell_names: im::HashSet<(PlayerId, String)>,
    pub turn_order: Vec<PlayerId>,
    /// Clockwise seats for games without a variant-specific seating profile.
    pub(crate) initial_seats: Vec<PlayerId>,
    /// Whether the active turn was created as an extra turn.
    ///
    /// This is authoritative turn provenance, not a prediction based on the
    /// remaining `extra_turns` queue: the queue no longer contains the active
    /// turn after it has been selected.
    pub current_turn_is_extra: bool,
    /// Active player of the most recent normal (non-extra) turn. CR 500.7:
    /// extra turns are inserted after the turn that created them, so the
    /// normal rotation resumes from this player, not from whoever took the
    /// extra turn. Only consulted while `current_turn_is_extra` is set.
    pub normal_turn_anchor: Option<PlayerId>,
    /// Turns each player has taken this game, counting the current one.
    /// Empty until the first turn change; see [`GameState::turns_taken_by`].
    pub turns_taken: BTreeMap<PlayerId, u32>,
    /// Extra turns queued up (Time Walk, etc.).
    /// Players take these turns in order after the current turn ends.
    pub extra_turns: Vec<PlayerId>,
    /// CR 500.7: "that player takes an extra turn after that player's next
    /// turn" (Emrakul, the Promised End). Each entry is (player, turn number
    /// when created); the extra turn is added directly after that player's
    /// first turn numbered above the creation turn, with no trigger involved.
    pub extra_turns_after_next_turn: Vec<(PlayerId, u32)>,
    /// `extra_turns` slots whose untap step is skipped ("Skip the untap step
    /// of that turn", Savor the Moment).
    pub extra_turn_untap_skips: Vec<usize>,
    /// Players whose next extra turn skips its untap step when no queue slot
    /// identifies the created turn (Grand Melee).
    pub extra_turn_untap_skip_players: Vec<PlayerId>,
    /// CR 614.10 turn-begin skip offers (Time Vault) declined at the current
    /// turn boundary. Cleared when the next turn actually begins.
    pub turn_begin_skip_declined: Vec<ObjectId>,
    /// CR 614.10 draw-step skip offers (Fasting) declined as the current
    /// draw step would begin. Cleared when the next turn begins.
    pub draw_step_skip_declined: Vec<ObjectId>,
    /// CR 614.10b. Run at the first step or phase that actually follows a skipped draw step.
    pub(crate) draw_step_skip_followups: Vec<(PlayerId, ObjectId, Vec<crate::effect::Effect>)>,
    /// Additional phases inserted after the current phase.
    /// These are consumed before the normal turn sequence advances.
    pub additional_phases: Vec<Phase>,
    /// Creation sequence parallel to `additional_phases`.
    pub additional_phase_orders: Vec<u64>,
    /// Order of the added combat chosen by the phase scheduler, if any.
    pub(crate) added_combat_order: Option<u64>,
    /// Optional sole step for CR 500.10 synthetic phases, parallel to the queue.
    pub additional_phase_only_steps: Vec<Option<Step>>,
    /// Monotonic creation sequence shared by phase and step additions.
    pub next_turn_schedule_order: u64,
    /// Normal destination restored after the unified additional-phase queue.
    pub phase_schedule_continuation: Option<TurnScheduleDestination>,
    /// Number of combat phases that have started during the current turn.
    pub combat_phases_started_this_turn: u32,
    /// Number of main phases that have started during the current turn
    /// (CR 505.1b: "second main phase" counts main phases of this turn).
    pub main_phases_started_this_turn: u32,
    /// Upkeep steps that have begun during the current turn (CR 500.10
    /// additions included).
    pub upkeep_steps_started_this_turn: u32,
    /// End steps that have begun during the current turn.
    pub end_steps_started_this_turn: u32,
    /// Battlefield permanents that were untapped as the current turn began
    /// ("if this creature started the turn untapped").
    pub untapped_at_turn_start: im::HashSet<ObjectId>,
    /// Normal phase to resume after inserted additional phases finish.
    pub additional_phase_continuation: Option<Phase>,
    /// Players who will skip their next turn.
    /// Checked and cleared when a player would start their turn.
    pub skip_next_turn: PendingTurnSkips,
    /// Consumable one-shot step skips, preserving independently created effects.
    pub skipped_steps: im::HashMap<(PlayerId, Step), u32>,
    /// Extra steps waiting at a named step/phase boundary in this turn.
    pub added_steps: Vec<AddedStep>,
    /// Additional steps already selected for execution at the current boundary.
    pub pending_added_steps: Vec<ScheduledStep>,
    /// The additional step currently being executed, if any.
    pub active_added_step: Option<ScheduledStep>,
    /// Normal turn position restored after the current additional-step group.
    pub added_step_continuation: Option<TurnScheduleDestination>,
    /// Actual draws by each active player in this draw step. Shared turns must
    /// not reset one player's ordinal when another active player draws.
    pub cards_drawn_this_draw_step: im::HashMap<PlayerId, u32>,
    /// Native receipt for the focused lane's actual untap occurrence.
    /// Later registrations wait for another step, including one in this turn.
    /// The untap transaction restores this receipt when a choice or error pauses.
    pub untap_step_started_at: Option<(u32, u64)>,
    /// CR 502.2 / 731.2: the day/night check belongs to the untap step. The
    /// previous turn's (max per active teammate) spell count waits here until
    /// the untap step performs it; a skipped untap step discards it.
    pub pending_day_night_check: Option<u32>,
    /// CR 508.8: the (turn number, combat index) of the latest combat in
    /// which a creature was declared or put onto the battlefield attacking.
    /// Removing every attacker later doesn't erase that history.
    pub attackers_existed_in_combat: Option<(u32, u32)>,
    /// Players who will skip their next combat phase this turn.
    /// Checked and cleared when entering combat phase.
    pub skip_next_combat_phases: im::HashSet<PlayerId>,
    /// Independently consumable next-combat skips without current-turn expiry.
    pub pending_combat_phase_skips: PendingTurnSkips,
    /// Actual turn boundary already used for continuous-control eligibility.
    pub continuous_control_turn_started: Option<u32>,
    /// Players who will skip all combat phases of their next turn. Moved into
    /// `skip_current_turn_combat_phases` when that player's next turn begins,
    /// so additional combat phases of that turn are skipped too (CR 500.11).
    pub skip_all_combat_phases_next_turn: im::HashSet<PlayerId>,
    /// Players who will skip each remaining combat phase this turn.
    /// Cleared when the turn advances.
    pub skip_current_turn_combat_phases: im::HashSet<PlayerId>,
    /// Players who will skip each remaining main phase this turn.
    /// Cleared when the turn advances.
    pub skip_current_turn_main_phases: im::HashSet<PlayerId>,
    /// Current-turn draw restrictions do not consume future step skips.
    pub skip_current_turn_draw_step: im::HashSet<PlayerId>,
    /// Immutable event and action history for the immediately previous turn.
    /// Intervening-if predicates such as "lost life last turn" must inspect
    /// the completed turn rather than the freshly reset current-turn store.
    pub previous_turn_history: TurnHistory,
    /// Most recently completed turn for each player rather than merely the
    /// immediately previous table turn.
    last_turn_history_by_player: im::HashMap<PlayerId, TurnHistory>,
    /// Persistent combat-history timestamps used by "since your last upkeep"
    /// predicates. Stable identity survives ordinary zone/object-id churn.
    creature_last_attacked_turn: im::HashMap<StableId, u32>,
    creature_last_blocked_turn: im::HashMap<StableId, u32>,
    creature_last_became_blocked_turn: im::HashMap<StableId, u32>,
    current_upkeep_turn_by_player: im::HashMap<PlayerId, u32>,
    previous_upkeep_turn_by_player: im::HashMap<PlayerId, u32>,
    /// Turn number of each player's most recently completed turn, and of the
    /// latest turn in which each player was dealt combat damage. Together
    /// they answer "dealt combat damage since your last turn".
    last_completed_turn_by_player: im::HashMap<PlayerId, u32>,
    player_last_dealt_combat_damage_turn: im::HashMap<PlayerId, u32>,
    /// Players who have begun an extra turn this game ("haven't begun an
    /// extra turn this game", H.M.S. Bounty). Every player of a shared team
    /// turn begins it.
    players_who_began_extra_turn: im::HashSet<PlayerId>,
    /// Frozen LKI and bounded "last turn" windows for departed players.
    departed_player_history: im::HashMap<PlayerId, DepartedPlayerHistory>,
    /// True while `leave_game` is running (CR 800.4c exile is deferred to it).
    pub(crate) leave_game_in_progress: bool,
    /// Hand sizes captured as the current turn began, before the untap step.
    pub hand_sizes_at_turn_start: im::HashMap<PlayerId, usize>,
    /// Total number of spells cast during the immediately previous turn.
    /// Updated when turn advances.
    pub spells_cast_last_turn_total: u32,
    /// Last-known snapshots for objects that entered the battlefield during the immediately
    /// previous turn.
    pub entered_battlefield_last_turn: Vec<ObjectSnapshot>,
    /// Exact permission instances whose once-per-turn casting use was consumed.
    pub grant_cast_uses_this_turn:
        im::HashSet<(PlayerId, crate::grant_registry::GrantPermissionIdentity)>,
    /// Last known information of each spell cast this turn, as it was put on
    /// the stack: its object and stack entry. Self-copy cast triggers (storm,
    /// casualty, replicate, conspire, demonstrate) still copy a spell that
    /// left the stack before they resolved, using this information.
    pub cast_spell_lki: im::HashMap<ObjectId, Arc<(Object, StackEntry)>>,
    /// "The next spell you cast from [zone] this turn" is selected on cast,
    /// even when a later counter or exile prevents its finishing move.
    pub(crate) next_cast_zone_replacements: Vec<(ObjectId, PlayerId, ironsmith_core::RegisterFutureZoneReplacementEffect)>,
    /// Last known stack entry of each ability countered or otherwise removed
    /// from the stack this turn, keyed by the entry's provenance. "Copy that
    /// ability" still copies it as it last existed on the stack (CR 608.2h,
    /// 707.10; Unbound Flourishing after Stifle).
    pub departed_ability_entries: im::HashMap<crate::provenance::ProvNodeId, Arc<StackEntry>>,
    /// Exhaust activated abilities that have been activated by this object instance.
    pub exhaust_abilities_activated: im::HashSet<(ObjectId, usize)>,
    /// Exhaust proposals counted at their beginning; finalization must not count twice.
    pub exhaust_activations_in_progress: im::HashSet<(ObjectId, usize)>,
    /// Activation totals that survive turns and control changes, but not object identity changes.
    pub ability_activations_per_object: im::HashMap<(ObjectId, crate::continuous::AbilityOrigin), u32>,
    /// Actual physical colors spent across turns, keyed by exact incarnation,
    /// acquisition and retained ability definition. None denotes missing proof.
    pub activation_mana_colors: im::HashMap<(ObjectId, crate::continuous::AbilityOrigin, Option<ironsmith_core::LinkedExileDefinition>), Option<crate::color::ColorSet>>,
    /// Committed activation evidence, retained across turns and scoped to the
    /// actual activator and exact incarnation/acquisition/definition.
    pub ability_activations_by_actor: im::HashMap<(ObjectId, crate::continuous::AbilityOrigin, ironsmith_core::LinkedExileDefinition, PlayerId), u32>,
    pub activation_group_receipts: im::HashSet<ActivationGroupReceipt>,
    /// Trigger totals that survive turns and control changes, scoped to incarnation/acquisition.
    pub triggers_fired_per_object: im::HashMap<(ObjectId, crate::triggers::TriggerIdentity), u32>,
    /// Explicit combat damage assignments keyed by attacker then damage recipient.
    pub combat_damage_assignments: HashMap<ObjectId, HashMap<ObjectId, u32>>,
    /// The explicit player share of a chosen division. Manual per-permanent
    /// assignments without this entry still use the implicit excess recipient.
    pub(crate) combat_damage_player_assignments: HashMap<ObjectId, (PlayerId, u32)>,
    /// Objects that assign no combat damage for the rest of the current turn.
    pub no_combat_damage_this_turn: im::HashSet<ObjectId>,
    /// Objects that assign no combat damage for the rest of the current combat.
    pub no_combat_damage_this_combat: im::HashSet<ObjectId>,
    /// Hand cards revealed by Forecast through the end of the current upkeep.
    /// A zone change removes the old object ID immediately.
    pub forecast_revealed_hand_cards: im::HashSet<ObjectId>,
    /// Hand cards revealed until their owner's next turn begins (Firestorm
    /// Phoenix), with whether that owner can't play them meanwhile. Keyed by
    /// the hand object, so leaving the hand ends both.
    pub hand_cards_revealed_until_owners_next_turn: im::HashMap<ObjectId, (PlayerId, bool)>,
    /// Control acquisitions since each controller's latest upkeep began.
    pub came_under_control_since_last_upkeep: im::HashSet<ObjectId>,
    /// Acquisitions in the interval preceding the currently begun upkeep,
    /// retained while its echo triggers await their intervening-if recheck.
    pub echo_eligible_this_upkeep: im::HashSet<ObjectId>,
    /// Permanents transformed by a day/night change whose "As this
    /// transforms" programs (CR 712.20) still need a decision maker.
    pub pending_day_night_as_transforms: Vec<ObjectId>,
    /// CR 724 requested an immediate scheduler transition to the cleanup step.
    ///
    /// The resolving effect performs CR 724.1a-b synchronously, then the turn
    /// runner consumes this marker to perform the no-priority SBA pass and the
    /// resumable cleanup procedure.
    pub end_turn_procedure_pending: bool,
    /// CR 724.2 requested the ordered procedure that ends the current combat.
    ///
    /// The resolving effect performs CR 724.2a-b synchronously, then the turn
    /// runner performs the no-priority SBA pass and skips to the next phase.
    pub end_combat_phase_procedure_pending: bool,
    /// Objects whose next adapt during the recorded turn ignores their +1/+1
    /// counters (Biomancer's Familiar), keyed by stable identity.
    pub adapt_ignores_counters: Vec<(ObjectId, u32)>,
}

/// Noncopiable source-owned object membership. Both endpoints name exact
/// incarnations in declared zones; unrelated ability grants never create links.
#[derive(Debug, Clone)]
pub struct SourceObjectCollection {
    pub source: ObjectId,
    pub source_zone: Option<Zone>,
    pub name: String,
    pub member_zone: Zone,
    pub members: Vec<ObjectId>,
}

/// Runtime effect managers, queued trigger state, and temporary effect registries.
#[derive(Debug, Clone)]
pub struct EffectStore {
    registries: crate::cow::CowArc<EffectRegistries>,
    pub continuous_effects: ContinuousEffectManager,
    pub replacement_effects: crate::cow::CowArc<ReplacementEffectManager>,
    pub prevention_effects: crate::cow::CowArc<PreventionEffectManager>,
    /// Tracker for "can't" effects (Rule 614.17).
    /// These are checked BEFORE events happen, not as replacements.
    pub cant_effects: crate::cow::CowArc<CantEffectTracker>,
    /// Tracker for "spend mana as though it were mana of any color" effects.
    pub mana_spend_effects: crate::cow::CowArc<ManaSpendEffectTracker>,
    /// Persistent: a resolving instruction queues one event per object it
    /// affects while the game is copied many times per object.
    pub pending_trigger_events: im::Vector<crate::triggers::TriggerEvent>,
    pub(crate) departure_hand_reveal_frames: std::collections::HashMap<ObjectId,crate::effects::player::HandRevealFrame>,
    pub(crate) pending_hand_reveal_windows: Vec<crate::effects::player::HandRevealWindow>,
    pub(crate) hand_reveal_events_captured: crate::cow::CowArc<std::collections::HashMap<(u32,usize),crate::triggers::TriggerEvent>>,
    /// Scoped committed-action evidence, independent of trigger queue draining.
    /// Persistent inner lists: an open instruction can accumulate one fact
    /// per event it causes, and the game is copied many times meanwhile.
    pub(crate) instruction_result_records: Vec<im::Vector<crate::effect::ExecutionFact>>,
    /// Scoped observations retained for deferred action completion, independent
    /// of trigger queue consumption. Nested observers each retain their receipts.
    pub(crate) action_observation_records: Vec<im::Vector<crate::triggers::TriggerEvent>>,
    /// Immutable receipts from an actual original group, scoped by its retained
    /// completion owner. Read-only aliases do not publish or drain observations.
    pub(crate) retained_original_observation_scopes:
        Vec<std::sync::Arc<Vec<crate::triggers::TriggerEvent>>>,
    /// Trigger matches produced inside a nested rules transaction, such as a
    /// spell cast while another spell or ability is resolving. They wait here
    /// until the outer resolution boundary can put them into its trigger queue.
    pub pending_trigger_entries: Vec<crate::triggers::TriggeredAbilityEntry>,
    pub(crate) pending_trigger_class_choices: Vec<crate::triggers::class_event_choice::PendingTriggerClassChoice>,
    /// Reflexive triggered abilities ("when you do, ...") that have triggered
    /// and wait to be put on the stack; their targets are chosen then.
    pub(crate) pending_reflexive_triggers:
        Vec<crate::effects::composition::PendingReflexiveTrigger>,
    /// Allocator for the identities of reflexive triggered abilities.
    pub(crate) next_reflexive_trigger_id: u64,
    /// Allocator for [`StackEntry::ability_id`] target identities.
    pub(crate) next_stack_ability_id: u64,
    /// While a spell or ability resolves, triggered abilities are matched
    /// right after each instruction's events (CR 603.2) instead of once the
    /// whole resolution is over.
    pub(crate) per_event_trigger_matching: bool,
    /// Effects that post-process the events their own nested instructions
    /// queued (coalescing token or damage-prevention events, tagging a zone
    /// change) hold matching off until they are done.
    pub(crate) trigger_matching_holds: u32,
    /// State construction can execute entry programs without publishing game
    /// actions. The scoped owner isolates queues and restores this policy.
    pub(crate) action_observations_suppressed: bool,
    /// Events an effect reported in its result that a nested instruction
    /// boundary already matched, by occurrence. They still travel up in the
    /// enclosing instructions' results, and are skipped when those finish.
    /// Holding the events keeps each occurrence's key unique until the
    /// outermost resolution ends.
    pub(crate) matched_outcome_events: crate::cow::CowArc<HashMap<usize, crate::triggers::TriggerEvent>>,
    pub active_state_trigger_conditions: crate::cow::CowArc<HashSet<crate::triggers::ActiveStateTriggerKey>>,
    /// Registry for tracking granted alternative casts and abilities.
    pub grant_registry: crate::grant_registry::GrantRegistry,
}

/// Checkpoints usually leave these registries untouched. Keep the
/// frequently written queues, tracked grants and continuous effects
/// (which can latch a duration during a read) local to each game.
#[derive(Debug, Clone, Default)]
pub struct EffectRegistries {
    pub activation_cost_alternatives: Vec<crate::activation_cost_alternatives::ActivationCostAlternative>,
    pub named_action_uses: HashMap<crate::action_use_receipts::ActionUseKey, (u32, u32)>,
    pub source_object_collections: Vec<SourceObjectCollection>,
    pub delayed_triggers: Vec<crate::triggers::DelayedTrigger>,
    /// Pending replacement effect choice when multiple effects could apply.
    /// When set, advance_priority returns a ChooseReplacementEffect decision
    /// before continuing with normal game flow.
    pub pending_replacement_choice: Option<PendingReplacementChoice>,
    /// Monotonic per-library revision for one-shot "while this remains on top" effects.
    pub library_top_revisions: HashMap<PlayerId, u64>,
    /// Temporary mana abilities granted to players (e.g., Channel), expiring at end of turn.
    pub granted_mana_abilities: Vec<GrantedManaAbility>,
    /// Temporary spell-cost reductions waiting for the next matching spell this turn.
    pub temporary_spell_cost_reductions: Vec<TemporarySpellCostReductionEffectInstance>,
    /// Temporary spell-ability grants waiting for the next matching spell this turn.
    pub temporary_spell_ability_grants: Vec<TemporarySpellAbilityGrantEffectInstance>,
    /// Repeatable priority special actions granted by resolving effects this turn.
    pub repeatable_mana_payment_actions: Vec<RepeatableManaPaymentAction>,
    /// Exact source/face/ability occurrence that has used a once-only static
    /// action. It does not renew when indices shift, control changes, or a
    /// later turn begins; a new zone incarnation has a different object id.
    pub intrinsic_immediate_actions_used: HashSet<(ObjectId, Option<CardId>, crate::continuous::AbilityOrigin)>,
    /// Active restriction effects (spell/ability-based "can't" effects).
    pub restriction_effects: Vec<RestrictionEffectInstance>,
    /// Active goad effects (a creature attacks each combat and attacks a player
    /// other than the goader if able).
    pub goad_effects: Vec<GoadEffectInstance>,
    /// Resolved "triggers an additional time" rules keyed to one object
    /// (Lwaxana Troi, Charming Guest), independent of its abilities.
    pub trigger_multiplier_effects: Vec<TriggerMultiplierEffectInstance>,
    /// Permanents a replacement made enter attacking (Kira Nerys,
    /// Firebrand) whose attack target is still to be chosen. The entry
    /// owner drains these with its decision context right after the move
    /// completes (CR 508.4). Each entry records the turn and combat phase it
    /// entered in; a stale entry is never made attacking later.
    pub pending_entering_attackers: Vec<(ObjectId, u32, u32)>,
    /// (permanent identity, required defender, turn). These are requirements, not restrictions.
    pub attack_player_requirements: Vec<(ObjectId, PlayerId, u32)>,
    /// (permanent identity, its controller at resolution): "attacks during
    /// its controller's next combat phase if able" (CR 508.1d). Active during
    /// that player's turn and spent when that turn's combat phase ends.
    pub next_combat_attack_requirements: Vec<(ObjectId, PlayerId)>,
    /// Latest resolved removal of the goaded designation for each permanent.
    pub goad_cleared_at: HashMap<ObjectId, u64>,
    /// CR 614.13b: while a battlefield-entry batch is being prepared, the
    /// objects its entry replacements have already chosen to change zones.
    /// A later entry choice can't choose them again, even if a replacement
    /// left them where they were. `None` outside entry preparation.
    pub entry_spent_objects: Option<HashSet<ObjectId>>,
    /// Life totals before any simultaneous entry choices. Payment eligibility
    /// still checks live totals so two entrants cannot spend the same life.
    pub(crate) entry_life_totals: Option<HashMap<PlayerId, i32>>,
}

impl Deref for EffectStore {
    type Target = EffectRegistries;

    fn deref(&self) -> &Self::Target {
        &self.registries
    }
}

impl std::ops::DerefMut for EffectStore {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.registries
    }
}

impl EffectStore {
    /// Deferred events, matched abilities and reflexive programs all carry
    /// future trigger work that an empty wire queue cannot replace.
    pub fn has_pending_trigger_work(&self) -> bool {
        !self.pending_trigger_events.is_empty()
            || !self.pending_hand_reveal_windows.is_empty()
            || !self.pending_trigger_entries.is_empty()
            || !self.pending_trigger_class_choices.is_empty()
            || !self.pending_reflexive_triggers.is_empty()
    }
}

impl Default for EffectStore {
    fn default() -> Self {
        Self {
            continuous_effects: ContinuousEffectManager::new(),
            replacement_effects: crate::cow::CowArc::new(ReplacementEffectManager::new()),
            prevention_effects: crate::cow::CowArc::new(PreventionEffectManager::new()),
            cant_effects: CantEffectTracker::clone_pristine(),
            mana_spend_effects: crate::cow::CowArc::new(ManaSpendEffectTracker::new()),
            registries: Default::default(),
            pending_trigger_events: im::Vector::new(),
            pending_hand_reveal_windows: Vec::new(),
            departure_hand_reveal_frames: std::collections::HashMap::new(),
            hand_reveal_events_captured: Default::default(),
            instruction_result_records: Vec::new(),
            action_observation_records: Vec::new(),
            retained_original_observation_scopes: Vec::new(),
            pending_trigger_entries: Vec::new(),
            pending_trigger_class_choices: Vec::new(),
            pending_reflexive_triggers: Vec::new(),
            next_reflexive_trigger_id: 0,
            next_stack_ability_id: STACK_ABILITY_ID_BASE,
            per_event_trigger_matching: false,
            trigger_matching_holds: 0,
            action_observations_suppressed: false,
            matched_outcome_events: Default::default(),
            active_state_trigger_conditions: crate::cow::CowArc::new(HashSet::new()),
            grant_registry: crate::grant_registry::GrantRegistry::new(),
        }
    }
}

/// Persisted chosen values and modal selections keyed by source object.
#[derive(Debug, Clone, Default)]
pub struct ChoiceStore {
    resolving_choice: Option<crate::runtime_display::effect_sentences::choices::ActiveChoice>,
    /// Display context scoped to the mode currently executing.
    pub(crate) resolving_mode_context: Option<(ObjectId, String)>,
    /// Tracks modal choices that were already selected for an activated ability.
    /// Key is (source ObjectId, ability index), value is the set of chosen mode indices.
    pub chosen_modes_by_ability: HashMap<(ObjectId, usize), HashSet<usize>>,
    /// Chosen colors for permanents ("as this enters, choose a color").
    pub chosen_colors: HashMap<ObjectId, crate::color::Color>,
    pub(crate) chosen_color_acquisitions: HashMap<ObjectId, HashMap<crate::continuous::AbilityOrigin, (crate::color::Color, u64)>>,
    /// Several chosen colors for one permanent ("as this enters, choose two
    /// colors", Seal of the Guildpact). Single-color readers keep using
    /// `chosen_colors`; set readers union both.
    pub chosen_color_sets: HashMap<ObjectId, crate::color::ColorSet>,
    /// Chosen basic land types for permanents ("as this Aura enters, choose a basic land type").
    pub chosen_basic_land_types: HashMap<ObjectId, crate::types::Subtype>,
    /// Chosen land types for permanents ("as this enters, choose a land type").
    pub chosen_land_types: HashMap<ObjectId, crate::types::Subtype>,
    /// Several basic land types one permanent chose in order ("as this
    /// enters, choose two basic land types", Illusionary Terrain). Readers
    /// of "the first/second chosen type" index this sequence.
    pub chosen_basic_land_type_sequences: HashMap<ObjectId, Vec<crate::types::Subtype>>,
    /// Chosen creature types for permanents ("as this enters, choose a creature type").
    pub(crate) creature_type_choice_origin: HashMap<ObjectId, crate::continuous::AbilityOrigin>,
    pub chosen_creature_types: HashMap<ObjectId, crate::types::Subtype>,
    /// "Each player chooses a creature type" with a follow-up that reads
    /// that participant's own choice rather than the union of choices.
    pub(crate) chosen_types_by_player: HashMap<ObjectId, HashMap<PlayerId, crate::types::Subtype>>,
    /// Unrevealed choices are separate from public chosen characteristics.
    pub(crate) secret_chosen_subtypes: HashMap<ObjectId, (PlayerId, crate::types::Subtype)>,
    /// Unrevealed player choices ("secretly choose an opponent"), keyed by
    /// source and holding (chooser, chosen player). Revealing moves the
    /// choice into `chosen_players`.
    pub(crate) secret_chosen_players: HashMap<ObjectId, (PlayerId, PlayerId)>,
    /// All subtype choices made for one source. This supplements the ordinary
    /// singular chosen subtype for instructions where multiple players each
    /// choose a type during the same resolution.
    pub chosen_creature_type_sets: HashMap<ObjectId, HashSet<crate::types::Subtype>>,
    /// Chosen card types for spells and abilities that ask a player to choose a card type.
    pub chosen_card_types: HashMap<ObjectId, crate::types::CardType>,
    /// Chosen players for permanents ("as this enters, choose a player").
    pub chosen_players: HashMap<ObjectId, PlayerId>,
    /// A resolving copy effect grants a separate set of linked abilities
    /// (CR 607.5), even if an earlier copy used the same donor.
    pub(crate) copied_player_choices: HashMap<ObjectId, HashMap<crate::continuous::ContinuousEffectId, PlayerId>>,
    /// Several players chosen by one permanent ("as this enters, choose two
    /// players", Sower of Discord), in choice order.
    pub chosen_player_sets: HashMap<ObjectId, Vec<PlayerId>>,
    /// Singular objects chosen by a source and referenced by a later ability.
    /// Snapshots retain stable identity and last-known characteristics when the
    /// chosen object changes zones.
    pub chosen_objects: HashMap<ObjectId, crate::snapshot::ObjectSnapshot>,
    /// Chosen named options for permanents ("as this enters, choose A or B").
    pub chosen_named_options: HashMap<ObjectId, String>,
    /// Each player's current program (custom CR 701.81a): 0 = Program A,
    /// 1 = Program B, 2 = Program C. Absent until the player first runs one.
    pub current_programs: HashMap<PlayerId, u8>,
    /// Named options chosen by each player for a permanent ("As this
    /// creature enters, each player chooses war or peace"), in APNAP order.
    /// Filter contexts expose each option's players as
    /// `player_option_choice_tag(option)` ("players who chose war").
    pub chosen_player_named_options: HashMap<ObjectId, Vec<(PlayerId, String)>>,
    pub(crate) numeric_acquisitions: crate::source_numbers::NumberChoiceMemory,
    /// Every number this object chose in a "choose a number ... that hasn't
    /// been chosen" instruction (The Toymaker's Trap), in choice order.
    pub(crate) numbers_chosen_by_source: HashMap<ObjectId, Vec<u32>>,
    /// The single player targeted by a permanent's own enters-the-battlefield
    /// trigger, keyed by the permanent's stable identity, so its linked
    /// leaves-the-battlefield trigger can refer to "that player" (CR 607.2a;
    /// Laquatus's Champion, Soul Scourge).
    pub(crate) linked_trigger_players: HashMap<crate::ids::StableId, PlayerId>,
}

#[derive(Debug, Clone)]
struct TranscriptLibraryShuffleOrder {
    player: PlayerId,
    before_order: Vec<ObjectId>,
    after_order: Vec<ObjectId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PaymentRestrictionPresenceCache {
    mutation_revision: u64,
    effect_revision: u64,
    turn_number: u32,
    active_player: PlayerId,
    phase: Phase,
    step: Option<Step>,
    may_have_restriction: bool,
}

#[derive(Debug, Clone)]
struct EnterAsCopySourceCache {
    mutation_revision: u64,
    effect_revision: u64,
    zone_revision: u64,
    continuous_context_revision: u64,
    turn_number: u32,
    active_player: PlayerId,
    phase: Phase,
    step: Option<Step>,
    /// `None` means a continuous ability modification can change whether the
    /// ability exists, so callers must use layered characteristics. `Some`
    /// contains the exact active printed/level/temporary abilities that can be
    /// inspected without entering the layer system.
    sparse_candidates:
        Option<Arc<Vec<(ObjectId, crate::continuous::AbilityOrigin, StaticAbility)>>>,
}

/// Inputs supplied by a replay or by callers overriding random outcomes.
/// A checkpoint with queued inputs must have its own consumption cursors.
/// Ordinary games leave the entire group unallocated.
#[derive(Clone, Debug, Default)]
struct ReplayInputs {
    forced_die_rolls: RefCell<VecDeque<u32>>,
    forced_coin_flips: RefCell<VecDeque<ironsmith_core::CoinFace>>,
    transcript_random_seeds: RefCell<VecDeque<u64>>,
    transcript_library_shuffle_orders: RefCell<VecDeque<TranscriptLibraryShuffleOrder>>,
    verified_hidden_library_epochs:
        RefCell<BTreeMap<u64, opaque_library_epochs::VerifiedHiddenLibraryEpoch>>,
    verified_hidden_library_epoch_error: RefCell<Option<String>>,
    verified_hidden_replay_openings:
        RefCell<BTreeMap<(PlayerId, String), opaque_library_epochs::VerifiedHiddenReplayOpening>>,
}

#[derive(Clone, Debug, Default)]
struct PendingEntries {
    /// Indexed in the isolated as-enters query world for its prospective
    /// characteristics, but not yet a permanent contributing to devotion.
    projected_entrant: Option<ObjectId>,
    grant_use_completions:
        HashMap<ObjectId, Vec<crate::grant_registry::GrantUseCompletion>>,
    land_permission_grants: HashMap<ObjectId, Vec<StaticAbility>>,
    /// Private unindexed real cards, with no historical source zone.
    originless_card_entries: HashMap<ObjectId, crate::events::CreateCardsEvent>,
}

#[derive(Debug)]
struct RuntimeCacheState {
    // Most checkpoints only inspect the open visibility boundaries.
    library_top_announcements: crate::cow::CowArc<HashMap<LibraryTopAnnouncement, LibraryTopVisibilityBoundary>>,
    library_top_identity: announcement_visibility::LibraryTopIdentityState,
    pending_entries: crate::cow::CowArc<PendingEntries>,
    token_creation_limits: crate::effects::tokens::TokenCreationLimits,
    static_effect_discovery_limits: crate::static_ability_processor::StaticEffectDiscoveryLimits,
    token_creation_meter: RefCell<Option<crate::effects::tokens::resources::SharedTokenCreationMeter>>,
    observed_players: RefCell<Option<crate::incremental::ChangeCursor>>,
    observed_turn_store: RefCell<Option<crate::incremental::ChangeCursor>>,
    observed_stack: RefCell<Option<crate::incremental::ChangeCursor>>,
    /// `GameState::combat` as last observed. The field is public and written
    /// directly, so a change is detected by value (`observe_combat_mutations`).
    observed_combat: RefCell<Option<Arc<Option<crate::combat_state::CombatState>>>>,
    random_state: Cell<u64>,
    irreversible_random_count: Cell<u64>,
    replay: std::cell::OnceCell<Box<ReplayInputs>>,
    hidden_info_audit_log: RefCell<im::Vector<HiddenInfoOperation>>,
    continuous_state_dirty: Cell<bool>,
    continuous_state_revision: Cell<u64>,
    continuous_state_turn_number: Cell<u32>,
    continuous_state_active_player: Cell<PlayerId>,
    continuous_state_phase: Cell<Phase>,
    continuous_state_step: Cell<Option<Step>>,
    /// Memoized per-player `ManaLifePayments` (e.g. K'rrik).
    mana_life_payments_memo: RefCell<
        Option<(
            DirtyStateKey,
            crate::incremental::ChangeCursor,
            Arc<Vec<(PlayerId, crate::mana::ManaLifePayments)>>,
        )>,
    >,
    /// Memoized unconstrained `tally_bound` supply per player.
    tally_supply_memo: RefCell<
        Option<(
            (DirtyStateKey, crate::incremental::ChangeCursor, usize, usize, usize, usize, usize, usize),
            Arc<Vec<(PlayerId, Option<(Vec<u8>, usize)>)>>,
        )>,
    >,
    /// Monotonic generation for state changes that can alter calculated
    /// characteristics without changing the object, zone, or effect lists.
    /// Combat declarations are the important example: a conditional ability
    /// grant can turn on when its source starts attacking or blocking.
    continuous_context_revision: Cell<u64>,
    /// Memoized "any effect is turn-context-sensitive" keyed by effects
    /// revision — the classification walks every effect's filter recursively
    /// and would otherwise run on every cache-validity check.
    turn_sensitivity: Cell<Option<(u64, bool)>>,
    /// Memo of whether any continuous effect can change when a permanent taps
    /// or a mana pool changes, keyed on the continuous-effects revision.
    tap_sensitivity: Cell<Option<(u64, bool)>>,
    /// `object_ids_in_deterministic_order` for one object membership.
    deterministic_object_ids: RefCell<Option<(u64, Arc<Vec<ObjectId>>)>>,
    /// The simultaneous entry batch whose static replacement publication is
    /// held fixed (see `with_frozen_static_replacements`). Clones taken
    /// inside the batch share it; it ends for all of them when the batch's
    /// guard drops.
    pub(crate) static_replacements_frozen: RefCell<std::sync::Weak<()>>,
    /// The identical-object entry group in progress (see
    /// `GameState::with_grouped_entry`), shared by clones taken inside it.
    pub(crate) grouped_entry: RefCell<Option<GroupedEntry>>,
    /// The hand-reveal frame frozen for the first event of a frozen entry,
    /// with the hands it read: later events of that same simultaneous entry
    /// see the same pre-event grants and hands.
    pub(crate) frozen_hand_reveal_frame: RefCell<
        Option<(std::sync::Weak<()>, Vec<(PlayerId, Vec<ObjectId>)>, crate::effects::HandRevealFrame)>,
    >,
    /// While a batch of simultaneous untaps runs, `untap` records that the
    /// can't-effect tracker is stale here instead of rebuilding it once per
    /// permanent. `None` outside a batch; `Some(pending)` inside one.
    cant_update_deferral: Cell<Option<bool>>,
    /// Depth of derivations (layer calculation, static generation, controller
    /// resolution, restriction/replacement publication) whose results are
    /// retained in caches. Reads of tapped state inside one are recorded.
    derived_tap_read_depth: Cell<u32>,
    /// Whether any derivation since the last global invalidation read tapped
    /// state. While false, no retained derived result depends on which
    /// permanents are tapped, so a tap or untap only invalidates the object.
    derived_state_read_tapped: Cell<bool>,
    /// Mana-pool reads made by the same cached derivations. A mana-only
    /// mutation cannot affect them when this is false. Do not use this for
    /// a whole activation, which can also change tapping and event history.
    derived_state_read_mana: Cell<bool>,
    /// The continuous context revision at which every object was derived
    /// (`derive_every_object_once`).
    mana_sensitivity_prewarmed: Cell<Option<u64>>,
    /// Reads recorded before the global invalidations since the last
    /// regeneration. Restored if the state is marked clean without one
    /// (`retain_continuous_state_after_mana_activation`).
    derived_tap_reads_before_dirty: Cell<bool>,
    derived_mana_reads_before_dirty: Cell<bool>,
    /// A retained derivation read a life total or this turn's life/damage
    /// records (`incremental::note_life_read`), and the same before the last
    /// invalidation; same life cycle as the mana read flags.
    derived_state_read_life: Cell<bool>,
    derived_life_reads_before_dirty: Cell<bool>,
    /// Set while the payment planner simulates a mana activation it has
    /// proven changes nothing a continuous effect can observe
    /// (`hold_continuous_state_for_mana_activation`). Invalidations are
    /// ignored until the hold is released.
    continuous_state_hold: Cell<bool>,
    /// Same, for reads of the stack's entries (`TrackedValue::derived_read`
    /// on `GameState::stack` holds the reads since the last invalidation).
    /// While neither is set, no retained derived result depends on what is on
    /// the stack, so a stack change invalidates nothing derived.
    derived_stack_reads_before_dirty: Cell<bool>,
    effects_snapshot: RefCell<Option<(u64, Arc<Vec<ContinuousEffect>>)>>,
    controller_cache: RefCell<Option<ControllerCache>>,
    reconciled_controllers: Option<control_transitions::ControlInputs>,
    payment_restriction_presence: Cell<Option<PaymentRestrictionPresenceCache>>,
    enter_as_copy_sources: RefCell<Option<EnterAsCopySourceCache>>,
    static_effects_cache: RefCell<crate::cow::CowArc<crate::static_ability_processor::StaticEffectsCache>>,
    trigger_registry: RefCell<Option<Arc<crate::triggers::check::TriggerRegistry>>>,
    object_snapshot_cache: RefCell<crate::cow::CowArc<ObjectSnapshotCache>>,
    dirty_characteristics_memo: RefCell<crate::cow::CowArc<DirtyCharacteristicsMemo>>,
    effect_free_baseline: RefCell<crate::cow::CowArc<EffectFreeBaseline>>,
    /// Per-source results of the three board scans that run on every refresh,
    /// keyed by the effect-free baseline's characteristics `Arc` (see
    /// `GameState::effect_free_view`).
    pub(crate) source_indexes: RefCell<crate::cow::CowArc<SourceIndexes>>,
    /// Replacement effects discovered from abilities for one exact state
    /// (`memoized_replacement_effects_from_abilities`).
    replacement_discovery_memo:
        RefCell<Option<(DirtyStateKey, Arc<Vec<crate::replacement::ReplacementEffect>>)>>,
    // Most speculative copies never run an SBA pass. Share the ordered
    // candidate sets until a pass actually updates them.
    sba_candidates: RefCell<Arc<crate::rules::state_based::SbaCandidateCache>>,
    characteristics_cache: CharacteristicsCache,
    stack_edit_epoch: Cell<u64>,
    work_counters: WorkCounters,
}

impl RuntimeCacheState {
    fn replay_inputs(&self) -> &ReplayInputs {
        self.replay.get_or_init(Box::default)
    }
}

impl Clone for RuntimeCacheState {
    fn clone(&self) -> Self {
        Self {
            library_top_announcements: self.library_top_announcements.clone(),
            library_top_identity: self.library_top_identity.clone(),
            pending_entries: self.pending_entries.clone(),
            token_creation_limits: self.token_creation_limits,
            static_effect_discovery_limits: self.static_effect_discovery_limits,
            // All speculative/nested work belongs to one host computation.
            token_creation_meter: self.token_creation_meter.clone(),
            observed_players: RefCell::new(*self.observed_players.borrow()),
            observed_turn_store: RefCell::new(*self.observed_turn_store.borrow()),
            observed_stack: RefCell::new(*self.observed_stack.borrow()),
            observed_combat: RefCell::new(self.observed_combat.borrow().clone()),
            random_state: Cell::new(self.random_state.get()),
            irreversible_random_count: Cell::new(self.irreversible_random_count.get()),
            replay: self.replay.clone(),
            hidden_info_audit_log: RefCell::new(self.hidden_info_audit_log.borrow().clone()),
            continuous_state_dirty: Cell::new(self.continuous_state_dirty.get()),
            continuous_state_revision: Cell::new(self.continuous_state_revision.get()),
            continuous_state_turn_number: Cell::new(self.continuous_state_turn_number.get()),
            turn_sensitivity: Cell::new(self.turn_sensitivity.get()),
            tap_sensitivity: Cell::new(self.tap_sensitivity.get()),
            deterministic_object_ids: RefCell::new(self.deterministic_object_ids.borrow().clone()),
            static_replacements_frozen: RefCell::new(self.static_replacements_frozen.borrow().clone()),
            grouped_entry: RefCell::new(self.grouped_entry.borrow().clone()),
            frozen_hand_reveal_frame: RefCell::new(self.frozen_hand_reveal_frame.borrow().clone()),
            cant_update_deferral: Cell::new(self.cant_update_deferral.get()),
            // A clone taken inside a derivation is not itself inside one.
            derived_tap_read_depth: Cell::new(0),
            derived_state_read_tapped: Cell::new(self.derived_state_read_tapped.get()),
            derived_state_read_mana: Cell::new(self.derived_state_read_mana.get()),
            mana_sensitivity_prewarmed: Cell::new(self.mana_sensitivity_prewarmed.get()),
            derived_tap_reads_before_dirty: Cell::new(self.derived_tap_reads_before_dirty.get()),
            derived_mana_reads_before_dirty: Cell::new(self.derived_mana_reads_before_dirty.get()),
            derived_state_read_life: Cell::new(self.derived_state_read_life.get()),
            derived_life_reads_before_dirty: Cell::new(self.derived_life_reads_before_dirty.get()),
            // A hold belongs to the activation running on the original.
            continuous_state_hold: Cell::new(false),
            derived_stack_reads_before_dirty: Cell::new(self.derived_stack_reads_before_dirty.get()),
            continuous_state_active_player: Cell::new(self.continuous_state_active_player.get()),
            continuous_state_phase: Cell::new(self.continuous_state_phase.get()),
            continuous_state_step: Cell::new(self.continuous_state_step.get()),
            mana_life_payments_memo: RefCell::new(self.mana_life_payments_memo.borrow().clone()),
            tally_supply_memo: RefCell::new(self.tally_supply_memo.borrow().clone()),
            continuous_context_revision: Cell::new(self.continuous_context_revision.get()),
            // Preserve the revision/epoch-keyed caches: checkpoint restores
            // and hypothetical clones start warm instead of re-deriving the
            // whole board. All keys (revisions, epochs) clone with the state,
            // and payloads are Arcs, so this is spine copies + refcount bumps.
            effects_snapshot: RefCell::new(self.effects_snapshot.borrow().clone()),
            controller_cache: RefCell::new(self.controller_cache.borrow().clone()),
            reconciled_controllers: self.reconciled_controllers,
            payment_restriction_presence: Cell::new(self.payment_restriction_presence.get()),
            enter_as_copy_sources: RefCell::new(self.enter_as_copy_sources.borrow().clone()),
            static_effects_cache: RefCell::new(self.static_effects_cache.borrow().clone()),
            trigger_registry: RefCell::new(self.trigger_registry.borrow().clone()),
            object_snapshot_cache: RefCell::new(self.object_snapshot_cache.borrow().clone()),
            // The copy is the same state under the same revisions, so what
            // was derived for it holds until either side changes. A query
            // snapshot of a dirty game otherwise re-derived the whole board
            // for every snapshot taken of that one state.
            dirty_characteristics_memo: RefCell::new(self.dirty_characteristics_memo.borrow().clone()),
            effect_free_baseline: RefCell::new(self.effect_free_baseline.borrow().clone()),
            source_indexes: RefCell::new(self.source_indexes.borrow().clone()),
            replacement_discovery_memo: RefCell::new(self.replacement_discovery_memo.borrow().clone()),
            sba_candidates: RefCell::new(self.sba_candidates.borrow().clone()),
            characteristics_cache: CharacteristicsCache::cloned_from(&self.characteristics_cache),
            stack_edit_epoch: Cell::new(self.stack_edit_epoch.get()),
            work_counters: WorkCounters::default(),
        }
    }
}

impl RuntimeCacheState {
    fn new(active_player: PlayerId) -> Self {
        Self {
            library_top_announcements: Default::default(),
            library_top_identity: Default::default(),
            pending_entries: Default::default(),
            token_creation_limits: Default::default(),
            static_effect_discovery_limits: Default::default(),
            token_creation_meter: RefCell::new(None),
            observed_players: RefCell::new(None),
            observed_turn_store: RefCell::new(None),
            observed_stack: RefCell::new(None),
            observed_combat: RefCell::new(None),
            random_state: Cell::new(GameState::normalize_random_seed(0)),
            irreversible_random_count: Cell::new(0),
            replay: Default::default(),
            hidden_info_audit_log: RefCell::new(im::Vector::new()),
            continuous_state_dirty: Cell::new(true),
            continuous_state_revision: Cell::new(0),
            continuous_state_turn_number: Cell::new(1),
            turn_sensitivity: Cell::new(None),
            tap_sensitivity: Cell::new(None),
            deterministic_object_ids: RefCell::new(None),
            static_replacements_frozen: RefCell::new(std::sync::Weak::new()),
            grouped_entry: RefCell::new(None),
            frozen_hand_reveal_frame: RefCell::new(None),
            cant_update_deferral: Cell::new(None),
            derived_tap_read_depth: Cell::new(0),
            derived_state_read_tapped: Cell::new(false),
            derived_state_read_mana: Cell::new(false),
            mana_sensitivity_prewarmed: Cell::new(None),
            derived_tap_reads_before_dirty: Cell::new(false),
            derived_mana_reads_before_dirty: Cell::new(false),
            derived_state_read_life: Cell::new(false),
            derived_life_reads_before_dirty: Cell::new(false),
            continuous_state_hold: Cell::new(false),
            derived_stack_reads_before_dirty: Cell::new(false),
            continuous_state_active_player: Cell::new(active_player),
            continuous_state_phase: Cell::new(Phase::Beginning),
            continuous_state_step: Cell::new(Some(Step::Untap)),
            mana_life_payments_memo: RefCell::new(None),
            tally_supply_memo: RefCell::new(None),
            continuous_context_revision: Cell::new(0),
            effects_snapshot: RefCell::new(None),
            controller_cache: RefCell::new(None),
            reconciled_controllers: None,
            payment_restriction_presence: Cell::new(None),
            enter_as_copy_sources: RefCell::new(None),
            static_effects_cache: RefCell::new(crate::cow::CowArc::new(
                crate::static_ability_processor::StaticEffectsCache::default(),
            )),
            trigger_registry: RefCell::new(None),
            object_snapshot_cache: RefCell::new(Default::default()),
            dirty_characteristics_memo: RefCell::new(Default::default()),
            effect_free_baseline: RefCell::new(Default::default()),
            source_indexes: Default::default(),
            replacement_discovery_memo: RefCell::new(None),
            sba_candidates: RefCell::new(Default::default()),
            characteristics_cache: CharacteristicsCache::default(),
            stack_edit_epoch: Cell::new(0),
            work_counters: WorkCounters::default(),
        }
    }
}

/// Every revision a dirty-state characteristic read can observe. Two reads
/// under the same key see the same objects, zones, effects, players, stack,
/// combat context and turn position.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DirtyStateKey {
    mutation_revision: u64,
    zone_revision: u64,
    effect_revision: u64,
    context_revision: u64,
    turn_number: u32,
    active_player: PlayerId,
    phase: Phase,
    step: Option<Step>,
}

/// Regenerated effects and whole-board characteristics for one dirty state.
///
/// A dirty read cannot use the clean caches, so each one used to regenerate
/// every static effect and run a full board pass to answer for one object.
/// A refresh, a state-based-action check or a hand-reveal scan makes one such
/// read per permanent (or per filter candidate) without changing anything in
/// between, which made those scans quadratic in the board.
#[derive(Debug, Default, Clone)]
struct DirtyCharacteristicsMemo {
    key: Option<DirtyStateKey>,
    effects: Option<Arc<Vec<ContinuousEffect>>>,
    /// Whether `effects` came from the limit-checked discovery. A fallible
    /// caller reuses only that; an unchecked list could hide its error.
    effects_checked: bool,
    /// The static-ability part of a checked `effects`, as discovery returned
    /// it. A refresh publishes exactly this list for the same state.
    static_effects: Option<Arc<Vec<ContinuousEffect>>>,
    characteristics:
        Arc<HashMap<ObjectId, Option<Arc<crate::continuous::CalculatedCharacteristics>>>>,
}

/// Characteristics last calculated on an effect-free board, for reuse after
/// unrelated changes (see `effect_free_characteristics_batch`). Each entry
/// keeps a `Weak` to the object it was calculated from: mutations go through
/// `Arc::make_mut`, which gives a changed object a new allocation, so an
/// entry is current only while its `Weak` still upgrades to the same one.
#[derive(Debug, Default, Clone)]
pub(crate) struct EffectFreeBaseline {
    pub(crate) fingerprint: Option<Arc<EffectFreeFingerprint>>,
    pub(crate) entries: PersistentMap<ObjectId, Arc<EffectFreeEntry>>,
    // Kept apart from the unmodified entries. Never serve a modified
    // recipient as the printed baseline after expiration or rollback.
    isolated: Option<Arc<IsolatedRecipient>>,
}

#[derive(Debug)]
struct IsolatedRecipient {
    effects: std::sync::Weak<Vec<ContinuousEffect>>,
    object: std::sync::Weak<Object>,
    timestamps: (Option<u64>, Option<u64>, Vec<(u64, crate::object::CounterType)>),
    characteristics: Arc<crate::continuous::CalculatedCharacteristics>,
}

#[derive(Debug, Clone)]
pub(crate) struct EffectFreeEntry {
    /// Weak, so the cache never keeps an object alive or forces a copy:
    /// `Arc::make_mut` moves a mutated object and disassociates this.
    pub(crate) object: std::sync::Weak<Object>,
    pub(crate) timestamps: (Option<u64>, Option<u64>, Vec<(u64, crate::object::CounterType)>),
    pub(crate) characteristics: Arc<crate::continuous::CalculatedCharacteristics>,
    /// `static_activity_mask` of the result's abilities when calculated.
    pub(crate) activity: Vec<bool>,
}

/// One source's contribution to a board scan, valid while the baseline still
/// serves the same characteristics allocation for it. `Weak`, like the
/// baseline's own entries, so an index never keeps a result alive.
#[derive(Debug)]
pub(crate) struct SourceIndexEntry<T> {
    pub(crate) characteristics: std::sync::Weak<crate::continuous::CalculatedCharacteristics>,
    pub(crate) output: T,
}

impl<T> SourceIndexEntry<T> {
    pub(crate) fn new(characteristics: &Arc<crate::continuous::CalculatedCharacteristics>, output: T) -> Arc<Self> {
        Arc::new(Self { characteristics: Arc::downgrade(characteristics), output })
    }

    pub(crate) fn is_for(&self, characteristics: &Arc<crate::continuous::CalculatedCharacteristics>) -> bool {
        std::ptr::eq(self.characteristics.as_ptr(), Arc::as_ptr(characteristics))
    }
}

/// What an object's own abilities and counters can contribute to the board
/// scans, computed from the object alone (see `GameState::board_static_summary`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct ObjectStaticSummary {
    /// A static functioning in its zone, or a live temporary grant, that may
    /// emit continuous effects (`may_generate_continuous_effects`).
    pub(crate) may_emit: bool,
    /// A level-up tier that grants such a static.
    pub(crate) level_grants_emitter: bool,
    /// A nonzero counter with a power/toughness delta.
    pub(crate) pt_counters: bool,
    /// P/T counters whose numeric range could not be proved locally.
    pub(crate) check_counter_range: bool,
    /// An ability the cant tracker must apply
    /// (`cant_effects_static_scan_can_stay_empty`).
    pub(crate) requires_cant_update: bool,
    /// A static (printed, level or live temporary grant) that is a
    /// history-gated designation (`static_is_history_designation`).
    pub(crate) history_designation: bool,
    /// An unmodified ability occurrence (`unmodified_ability_occurrences`)
    /// that is an "enter as a copy" static.
    pub(crate) enter_as_copy: bool,
    /// A printed goad static (`GameState::GOAD_STATIC_IDS`).
    pub(crate) goad: bool,
    /// Any temporary static grant, or any level-granted static now.
    pub(crate) grant_holder: bool,
    /// A static (printed, level or live temporary grant) that is a
    /// trigger-class event choice rule.
    pub(crate) class_event_choice: bool,
    /// A functioning triggered ability that subscribes to every event kind.
    pub(crate) triggers_on_any_kind: bool,
    /// An unmodified static that grants a permission or a linked-exile
    /// inspection (`GameState::static_grants_permission`), or text this
    /// summary cannot see (a merged permanent, a split card's other half).
    pub(crate) permission_grantor: bool,
    /// A static (printed or counter-borne) granting an alternative cast with
    /// a hand-reveal event (`GameState::static_grants_hand_reveal_cast`).
    pub(crate) hand_reveal_cast_grantor: bool,
    /// Trigger scans must also consider abilities outside the printed list
    /// (split cards, grants and merged components).
    pub(crate) mana_trigger: bool,
    pub(crate) state_trigger: bool,
    /// A trigger can function outside the battlefield, or that object's
    /// ability list cannot be proved from its current printed text.
    pub(crate) off_board_trigger: bool,
    /// The subset in hand, library or sideboard.
    pub(crate) hidden_zone_trigger: bool,
    /// An activation outside the battlefield or a static permission
    /// that can make another zone legal.
    pub(crate) off_board_activation: bool,
    /// A permanent count rule can award a designation such as the city's blessing.
    pub(crate) count_designation: bool,
    pub(crate) day_night: bool,
    pub(crate) intrinsic_action: bool,
    /// Ignore-effect payments, library plot grants and Room doors. Face
    /// down cards and layered grants force the full scan separately.
    pub(crate) battlefield_special_action: bool,
    /// Printed or otherwise intrinsic grants of an ability to filtered objects.
    pub(crate) filtered_ability_grant: bool,
    /// Optional casting costs can come from a static in any zone.
    pub(crate) optional_cost_provider: bool,
    /// A current ability may change spell or activation prices, impose a
    /// minimum, or allow substitution of life for mana.
    pub(crate) payment_modifier: bool,
    /// A battlefield activation might produce restricted mana.
    pub(crate) restricted_mana: bool,
    /// CR 704.5d-e candidates in any zone. Prepare copies also have
    /// separate stable identities in the cast permission registry.
    pub(crate) token_or_copy: bool,
    /// Bit `kind as u8` for each event kind a functioning triggered ability
    /// subscribes to (`may_have_triggered_abilities_for_event_kind`).
    pub(crate) trigger_kinds: u128,
}

impl ObjectStaticSummary {
    fn flags(self) -> [bool; 27] {
        [self.may_emit, self.level_grants_emitter, self.pt_counters, self.check_counter_range, self.requires_cant_update,
            self.history_designation, self.enter_as_copy, self.goad, self.grant_holder,
            self.class_event_choice, self.triggers_on_any_kind, self.permission_grantor,
            self.hand_reveal_cast_grantor, self.mana_trigger, self.state_trigger, self.off_board_trigger, self.hidden_zone_trigger, self.off_board_activation,
            self.count_designation, self.day_night, self.intrinsic_action, self.filtered_ability_grant,
            self.optional_cost_provider, self.battlefield_special_action,
            self.payment_modifier, self.restricted_mana, self.token_or_copy]
    }

    pub(crate) fn or(self, other: Self) -> Self {
        Self {
            may_emit: self.may_emit || other.may_emit,
            level_grants_emitter: self.level_grants_emitter || other.level_grants_emitter,
            pt_counters: self.pt_counters || other.pt_counters,
            check_counter_range: self.check_counter_range || other.check_counter_range,
            requires_cant_update: self.requires_cant_update || other.requires_cant_update,
            history_designation: self.history_designation || other.history_designation,
            enter_as_copy: self.enter_as_copy || other.enter_as_copy,
            goad: self.goad || other.goad,
            grant_holder: self.grant_holder || other.grant_holder,
            class_event_choice: self.class_event_choice || other.class_event_choice,
            triggers_on_any_kind: self.triggers_on_any_kind || other.triggers_on_any_kind,
            permission_grantor: self.permission_grantor || other.permission_grantor,
            hand_reveal_cast_grantor: self.hand_reveal_cast_grantor || other.hand_reveal_cast_grantor,
            mana_trigger: self.mana_trigger || other.mana_trigger,
            state_trigger: self.state_trigger || other.state_trigger,
            off_board_trigger: self.off_board_trigger || other.off_board_trigger,
            hidden_zone_trigger: self.hidden_zone_trigger || other.hidden_zone_trigger,
            off_board_activation: self.off_board_activation || other.off_board_activation,
            count_designation: self.count_designation || other.count_designation,
            day_night: self.day_night || other.day_night,
            intrinsic_action: self.intrinsic_action || other.intrinsic_action,
            battlefield_special_action: self.battlefield_special_action || other.battlefield_special_action,
            filtered_ability_grant: self.filtered_ability_grant || other.filtered_ability_grant,
            optional_cost_provider: self.optional_cost_provider || other.optional_cost_provider,
            payment_modifier: self.payment_modifier || other.payment_modifier,
            restricted_mana: self.restricted_mana || other.restricted_mana,
            token_or_copy: self.token_or_copy || other.token_or_copy,
            trigger_kinds: self.trigger_kinds | other.trigger_kinds,
        }
    }
}

/// How many objects have each `ObjectStaticSummary` flag, so the board's
/// combined summary follows object changes without re-inspecting the rest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SummaryCounts {
    flags: [u32; 27],
    kinds: [u32; 128],
}

impl Default for SummaryCounts {
    fn default() -> Self {
        Self { flags: [0; 27], kinds: [0; 128] }
    }
}

impl SummaryCounts {
    pub(crate) fn add(&mut self, summary: ObjectStaticSummary) {
        for (count, flag) in self.flags.iter_mut().zip(summary.flags()) {
            *count += u32::from(flag);
        }
        let mut kinds = summary.trigger_kinds;
        while kinds != 0 {
            self.kinds[kinds.trailing_zeros() as usize] += 1;
            kinds &= kinds - 1;
        }
    }

    pub(crate) fn remove(&mut self, summary: ObjectStaticSummary) {
        for (count, flag) in self.flags.iter_mut().zip(summary.flags()) {
            *count -= u32::from(flag);
        }
        let mut kinds = summary.trigger_kinds;
        while kinds != 0 {
            self.kinds[kinds.trailing_zeros() as usize] -= 1;
            kinds &= kinds - 1;
        }
    }

    pub(crate) fn combined(&self) -> ObjectStaticSummary {
        let [may_emit, level_grants_emitter, pt_counters, check_counter_range, requires_cant_update, history_designation,
            enter_as_copy, goad, grant_holder, class_event_choice, triggers_on_any_kind,
            permission_grantor, hand_reveal_cast_grantor, mana_trigger, state_trigger, off_board_trigger, hidden_zone_trigger,
            off_board_activation, count_designation, day_night, intrinsic_action, filtered_ability_grant,
            optional_cost_provider, battlefield_special_action, payment_modifier, restricted_mana, token_or_copy] = self.flags.map(|count| count != 0);
        let trigger_kinds = self.kinds.iter().enumerate()
            .filter(|(_, count)| **count != 0)
            .fold(0u128, |mask, (bit, _)| mask | (1 << bit));
        ObjectStaticSummary {
            may_emit, level_grants_emitter, pt_counters, check_counter_range, requires_cant_update,
            history_designation, enter_as_copy, goad, grant_holder, class_event_choice,
            triggers_on_any_kind, permission_grantor, hand_reveal_cast_grantor,
            mana_trigger, state_trigger, off_board_trigger, hidden_zone_trigger, off_board_activation, count_designation, day_night, intrinsic_action,
            filtered_ability_grant, optional_cost_provider, battlefield_special_action, payment_modifier, restricted_mana, token_or_copy, trigger_kinds,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum SourceIndexSlot {
    Layer,
    Replacement,
    ActiveReplacement,
}

#[derive(Debug, Default, Clone)]
pub(crate) struct SourceIndexes {
    /// Deterministically ordered objects that may require a layer check in
    /// the absence of continuous effects and concealed characteristics.
    layer_sources: Option<(crate::incremental::ChangeCursor, Arc<Vec<ObjectId>>)>,
    /// Subset of layer sources whose own text can register replacements.
    replacement_sources: Option<(crate::incremental::ChangeCursor, Arc<Vec<ObjectId>>)>,
    /// Tight subset of replacement sources whose own text can actually generate
    /// replacement effects (excludes non-replacement keywords, anthems, and
    /// ordinary `+1/+1` counters).
    active_replacement_sources: Option<(crate::incremental::ChangeCursor, Arc<Vec<ObjectId>>)>,
    /// Each object's `ObjectStaticSummary`, for the object allocation it was
    /// computed from (`Arc::make_mut` gives a changed object a new one).
    /// While `board_summary` is set, holds exactly the objects it counts,
    /// each with the summary counted for it.
    pub(crate) summaries: PersistentMap<ObjectId, (std::sync::Weak<Object>, ObjectStaticSummary)>,
    /// The per-flag counts over every object, as of one object-store state
    /// (its change cursor is replaced by every object insertion, removal and
    /// mutation) on one turn (temporary grants expire by turn).
    pub(crate) board_summary: Option<(crate::incremental::ChangeCursor, u32, Arc<SummaryCounts>, ObjectStaticSummary)>,
    /// Replacement effects a source generates from its abilities.
    pub(crate) replacements: PersistentMap<ObjectId, Arc<SourceIndexEntry<ReplacementIndexOutput>>>,
    /// Where the last effect-free replacement generation left the object and
    /// timestamp journals, so the next one re-checks only what changed.
    pub(crate) replacement_delta: Option<ReplacementDeltaMemo>,
    /// The replacement manager's `static_publication` token when this index
    /// last published, so `replacements` describes what that manager holds.
    pub(crate) replacement_publication: Option<Arc<()>>,
    /// Stamp `(changes, continuous_rev, context_rev, turn)` of last clean
    /// `update_replacement_effects` publication.
    pub(crate) replacement_pub_stamp: Option<(crate::incremental::ChangeCursor, u64, u64, u32)>,
    /// True when every source published at `replacement_pub_stamp` was
    /// self-contained, `view.is_some()`, and no continuous effect could grant
    /// a replacement ability. Allows skipping regeneration when `changes`
    /// only touched objects outside `active_replacement_sources`.
    pub(crate) replacement_pub_all_self_contained: bool,
    /// `DirtyStateKey` of last `update_cant_effects` publication when
    /// `restriction_effects`, `mana_spend_effects`, and `damage_persists` were empty.
    pub(crate) cant_pub_stamp: Option<DirtyStateKey>,
    /// Weak handle to the exact `CantEffectTracker` allocation populated at `cant_pub_stamp`.
    pub(crate) cant_publication: Option<std::sync::Weak<CantEffectTracker>>,
}

/// One source's indexed replacement output.
#[derive(Debug, Clone)]
pub(crate) struct ReplacementIndexOutput {
    pub(crate) effects: Arc<[crate::replacement::ReplacementEffect]>,
    /// Every static the source has, printed or calculated, is active in
    /// every game state, so its effect-free characteristics (and this
    /// output) change only with the object, its timestamps or the
    /// effect-free fingerprint.
    pub(crate) self_contained: bool,
}

/// One group of identical objects entering one by one inside a frozen
/// simultaneous entry (see `GameState::with_grouped_entry`).
#[derive(Debug, Clone)]
pub(crate) struct GroupedEntry {
    /// Alive exactly while the group runs.
    pub(crate) hold: std::sync::Weak<()>,
    /// The group member whose entry is being prepared.
    pub(crate) entrant: Option<ObjectId>,
    pub(crate) template: GroupedEntryTemplate,
    /// The abilities the group's first plain entry of each shape has as it
    /// would exist on the battlefield. Every member is the same object
    /// entering against the same pre-event battlefield (CR 614.12), so
    /// later members have them too.
    pub(crate) prospective_abilities: Vec<(crate::events::zones::PlainEntryShape, Vec<crate::ability::Ability>)>,
    /// Likewise its prospective characteristics, controller and card, as read
    /// for the entrant's own entry replacements.
    pub(crate) prospective_entries: Vec<(
        crate::events::zones::PlainEntryShape,
        Arc<crate::continuous::CalculatedCharacteristics>,
        PlayerId,
        Option<crate::ids::CardId>,
    )>,
}

/// What the group's first plain entry of one shape found when its
/// replacements were matched against these candidate positions: `true` when
/// no registered replacement applied.
pub(crate) type GroupedEntryTemplate =
    Vec<(crate::events::zones::PlainEntryShape, Arc<[u32]>, bool)>;

/// See `SourceIndexes::replacement_delta`.
#[derive(Debug, Clone)]
pub(crate) struct ReplacementDeltaMemo {
    pub(crate) objects: crate::incremental::ChangeCursor,
    pub(crate) timestamps: crate::incremental::ChangeCursor,
    pub(crate) fingerprint: Arc<EffectFreeFingerprint>,
}

/// Debug text with per-calculation allocation numbers erased, for the
/// shadow checks that compare an index's served result with a recalculation.
#[cfg(debug_assertions)]
pub(crate) fn without_instance_ids(text: String) -> String {
    let mut text = text;
    for mark in ["StaticAbilityInstanceId(", "ReplacementEffectId("] {
        let mut out = String::with_capacity(text.len());
        let mut rest = text.as_str();
        while let Some(at) = rest.find(mark) {
            out.push_str(&rest[..at + mark.len()]);
            rest = &rest[at + mark.len()..];
            rest = rest.trim_start_matches(|c: char| c.is_ascii_digit());
        }
        out.push_str(rest);
        text = out;
    }
    text
}

/// Game-wide inputs an effect-free calculation reads outside the object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EffectFreeFingerprint {
    pub(crate) turn_number: u32,
    pub(crate) active_player: PlayerId,
    pub(crate) ring_bearers: Vec<(PlayerId, Option<ObjectId>)>,
    pub(crate) commanders: Vec<ObjectId>,
}

/// LKI snapshot memo scoped to mutation, continuous-context and effect revisions.
/// Lookups only ever use the current revisions, so entries from older
/// revisions are unreachable; scoping keeps the map bounded by object count
/// instead of growing for the whole session.
#[derive(Debug, Default, Clone)]
struct ObjectSnapshotCache {
    mutation_revision: u64,
    context_revision: u64,
    effect_revision: u64,
    entries: PersistentMap<ObjectId, Arc<ObjectSnapshot>>,
}

#[derive(Debug, Default)]
struct CharacteristicsCache {
    effect_revision: Cell<u64>,
    entries: RefCell<PersistentMap<ObjectId, Option<Arc<CalculatedCharacteristics>>>>,
}

impl CharacteristicsCache {
    fn cloned_from(other: &Self) -> Self {
        Self {
            effect_revision: Cell::new(other.effect_revision.get()),
            entries: RefCell::new(other.entries.borrow().clone()),
        }
    }

    // Entries never survive a global invalidation or a revision change.
    // Remove a locally invalidated entry directly instead of storing and
    // looking up a second map of object revisions on every read.
    fn clear(&self) {
        self.entries.borrow_mut().clear();
    }

    fn invalidate(&self, id: ObjectId) {
        if !self.entries.borrow().is_empty() {
            self.entries.borrow_mut().remove(&id);
        }
    }

    fn prepare_for_effect_revision(&self, effect_revision: u64) {
        if self.effect_revision.get() != effect_revision {
            self.clear();
            self.effect_revision.set(effect_revision);
        }
    }

    fn get(
        &self,
        id: ObjectId,
        effect_revision: u64,
    ) -> Option<Option<Arc<CalculatedCharacteristics>>> {
        self.prepare_for_effect_revision(effect_revision);
        self.entries.borrow().get(&id).cloned()
    }

    fn contains_valid_entry(&self, id: ObjectId, effect_revision: u64) -> bool {
        self.prepare_for_effect_revision(effect_revision);
        self.entries.borrow().contains_key(&id)
    }

    fn insert(
        &self,
        id: ObjectId,
        effect_revision: u64,
        chars: Option<CalculatedCharacteristics>,
    ) -> Option<Arc<CalculatedCharacteristics>> {
        self.insert_arc(id, effect_revision, chars.map(Arc::new))
    }

    fn insert_arc(
        &self,
        id: ObjectId,
        effect_revision: u64,
        chars: Option<Arc<CalculatedCharacteristics>>,
    ) -> Option<Arc<CalculatedCharacteristics>> {
        self.prepare_for_effect_revision(effect_revision);
        self.entries.borrow_mut().insert(id, chars.clone());
        chars
    }
}

#[derive(Debug, Clone)]
struct ControllerCache {
    revision: u64,
    context_revision: u64,
    turn_number: u32,
    active_player: PlayerId,
    phase: Phase,
    step: Option<Step>,
    change_effects: Arc<Vec<ContinuousEffect>>,
    resolved: RefCell<PersistentMap<ObjectId, PlayerId>>,
}

impl ControllerCache {
    fn matches_state(&self, game: &GameState) -> bool {
        self.revision == game.effect_store.continuous_effects.revision()
            && self.context_revision == game.continuous_context_revision()
            && self.turn_number == game.turn.turn_number
            && self.active_player == game.turn.active_player
            && self.phase == game.turn.phase
            && self.step == game.turn.step
    }
}

/// Scope of a derivation tracked by `GameState::derived_tap_read_scope`.
pub(crate) struct DerivedTapReadScope<'a> {
    depth: &'a Cell<u32>,
    read_life: &'a Cell<bool>,
}

impl Drop for DerivedTapReadScope<'_> {
    fn drop(&mut self) {
        if crate::incremental::derived_life_read_in_progress() {
            self.read_life.set(true);
        }
        crate::incremental::exit_derived_reads();
        self.depth.set(self.depth.get().saturating_sub(1));
    }
}

#[derive(Debug, Default)]
struct WorkCounters {
    continuous_global_invalidations: Cell<u64>,
    continuous_local_invalidations: Cell<u64>,
    generic_object_mutations: Cell<u64>,
    characteristics_full_recomputes: Cell<u64>,
    characteristics_cache_hits: Cell<u64>,
    static_ability_regens: Cell<u64>,
    effects_considered: Cell<u64>,
    objects_scanned_in_sba: Cell<u64>,
    derived_view_rebuilds: Cell<u64>,
    dependency_sorts: Cell<u64>,
    dependency_pairs_probed: Cell<u64>,
    shadow_dependency_sorts: Cell<u64>,
    shadow_dependency_pairs_probed: Cell<u64>,
    shadow_characteristic_evaluation: Cell<bool>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(
    feature = "serialization",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct WorkCounterSnapshot {
    pub continuous_global_invalidations: u64,
    pub continuous_local_invalidations: u64,
    pub generic_object_mutations: u64,
    pub characteristics_full_recomputes: u64,
    pub characteristics_cache_hits: u64,
    pub static_ability_regens: u64,
    pub effects_considered: u64,
    pub objects_scanned_in_sba: u64,
    pub derived_view_rebuilds: u64,
    pub dependency_sorts: u64,
    pub dependency_pairs_probed: u64,
    /// Reference work is included in the totals above and also reported here.
    #[cfg_attr(feature = "serialization", serde(default))]
    pub shadow_dependency_sorts: u64,
    #[cfg_attr(feature = "serialization", serde(default))]
    pub shadow_dependency_pairs_probed: u64,
}

impl WorkCounters {
    fn snapshot(&self) -> WorkCounterSnapshot {
        WorkCounterSnapshot {
            continuous_global_invalidations: self.continuous_global_invalidations.get(),
            continuous_local_invalidations: self.continuous_local_invalidations.get(),
            generic_object_mutations: self.generic_object_mutations.get(),
            characteristics_full_recomputes: self.characteristics_full_recomputes.get(),
            characteristics_cache_hits: self.characteristics_cache_hits.get(),
            static_ability_regens: self.static_ability_regens.get(),
            effects_considered: self.effects_considered.get(),
            objects_scanned_in_sba: self.objects_scanned_in_sba.get(),
            derived_view_rebuilds: self.derived_view_rebuilds.get(),
            dependency_sorts: self.dependency_sorts.get(),
            dependency_pairs_probed: self.dependency_pairs_probed.get(),
            shadow_dependency_sorts: self.shadow_dependency_sorts.get(),
            shadow_dependency_pairs_probed: self.shadow_dependency_pairs_probed.get(),
        }
    }

    pub(crate) fn bump_dependency_sorts(&self) {
        self.dependency_sorts
            .set(self.dependency_sorts.get().saturating_add(1));
        if self.shadow_characteristic_evaluation.get() {
            self.shadow_dependency_sorts
                .set(self.shadow_dependency_sorts.get().saturating_add(1));
        }
    }

    pub(crate) fn bump_dependency_pairs_probed(&self) {
        self.dependency_pairs_probed
            .set(self.dependency_pairs_probed.get().saturating_add(1));
        if self.shadow_characteristic_evaluation.get() {
            self.shadow_dependency_pairs_probed
                .set(self.shadow_dependency_pairs_probed.get().saturating_add(1));
        }
    }

    fn bump_characteristics_full_recomputes(&self) {
        self.characteristics_full_recomputes
            .set(self.characteristics_full_recomputes.get().saturating_add(1));
    }

    fn bump_characteristics_cache_hits(&self) {
        self.characteristics_cache_hits
            .set(self.characteristics_cache_hits.get().saturating_add(1));
    }

    fn bump_static_ability_regens(&self) {
        self.static_ability_regens
            .set(self.static_ability_regens.get().saturating_add(1));
    }

    fn add_effects_considered(&self, count: u64) {
        self.effects_considered
            .set(self.effects_considered.get().saturating_add(count));
    }

    fn add_objects_scanned_in_sba(&self, count: u64) {
        self.objects_scanned_in_sba
            .set(self.objects_scanned_in_sba.get().saturating_add(count));
    }

    fn bump_derived_view_rebuilds(&self) {
        self.derived_view_rebuilds
            .set(self.derived_view_rebuilds.get().saturating_add(1));
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ZoneRevisionSnapshot {
    pub battlefield: u64,
    pub command: u64,
    pub exile: u64,
    pub ante: u64,
    pub library: u64,
    pub hand: u64,
    pub graveyard: u64,
    pub outside_game: u64,
    pub stack: u64,
    pub all: u64,
}

/// Key type for extensible per-turn counters.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum TurnCounterKey {
    /// Count by trigger event kind.
    EventKind(EventKind),
    /// Count by structural trigger identity.
    TriggerIdentity(TriggerIdentity),
    /// Arbitrary named counters (cards drawn, ETBs, etc.).
    Named(String),
}

/// Generic per-turn counter tracker.
#[derive(Debug, Clone, Default)]
pub struct TurnCounterTracker {
    // Every event advances a counter. Most turns have only a handful
    // of distinct kinds. Keep those separate from the named keys so a
    // checkpointed increment copies just the compact event counts.
    events: Option<Arc<Vec<(EventKind, u32)>>>,
    counters: im::HashMap<TurnCounterKey, u32>,
}

impl GameState {
    fn activated_ability_turn_counter_name(&self, source: ObjectId, ability_index: usize) -> String {
        // Transforming preserves the object, but each face has its own printed
        // abilities. Reverting must recover the first face's earlier count.
        // Do not reset a grant just because its recipient transformed.
        if self.is_transformed_permanent(source)
            && self.object(source).is_some_and(|o| o.abilities.get(ability_index)
                .is_some_and(|a| matches!(a.kind, crate::ability::AbilityKind::Activated(_))))
        {
            return format!("activated_ability:{}:{}:back", source.0, ability_index);
        }
        format!("activated_ability:{}:{}", source.0, ability_index)
    }
}

fn exhaust_ability_turn_counter_name(player: PlayerId) -> String {
    format!("exhaust_ability:{}", player.0)
}

fn activated_ability_resolution_turn_counter_name(
    source: ObjectId,
    ability_index: usize,
) -> String {
    format!("activated_ability_resolved:{}:{}", source.0, ability_index)
}

fn triggered_ability_resolution_turn_counter_name(
    source: ObjectId,
    trigger_id: TriggerIdentity,
) -> String {
    format!("triggered_ability_resolved:{}:{}", source.0, trigger_id.0)
}

impl TurnCounterTracker {
    pub(crate) fn structural_digest(&self) -> u64 {
        use std::collections::hash_map::DefaultHasher;
        use std::hash::{Hash as _, Hasher as _};
        let mut h = DefaultHasher::new();
        if let Some(events) = &self.events {
            let mut acc = 0u64;
            for (kind, count) in events.iter() {
                let mut eh = DefaultHasher::new();
                kind.hash(&mut eh);
                count.hash(&mut eh);
                acc = acc.wrapping_add(eh.finish());
            }
            events.len().hash(&mut h);
            acc.hash(&mut h);
        }
        if !self.counters.is_empty() {
            let mut acc = 0u64;
            for (key, val) in self.counters.iter() {
                let mut kh = DefaultHasher::new();
                key.hash(&mut kh);
                val.hash(&mut kh);
                acc = acc.wrapping_add(kh.finish());
            }
            self.counters.len().hash(&mut h);
            acc.hash(&mut h);
        }
        h.finish()
    }
    pub fn increment(&mut self, key: TurnCounterKey) {
        if let TurnCounterKey::EventKind(kind) = key {
            self.increment_event_kind(kind);
            return;
        }
        let count = self.counters.entry(key).or_insert(0);
        *count = count.saturating_add(1);
    }

    pub fn increment_event_kind(&mut self, event_kind: EventKind) {
        let events = Arc::make_mut(self.events.get_or_insert_with(Default::default));
        match events.binary_search_by_key(&(event_kind as usize), |(kind, _)| *kind as usize) {
            Ok(index) => events[index].1 = events[index].1.saturating_add(1),
            Err(index) => events.insert(index, (event_kind, 1)),
        }
    }

    pub fn increment_trigger_identity(&mut self, trigger_id: TriggerIdentity) {
        self.increment(TurnCounterKey::TriggerIdentity(trigger_id));
    }

    pub fn increment_named(&mut self, name: impl Into<String>) {
        self.increment(TurnCounterKey::Named(name.into()));
    }

    pub fn get(&self, key: &TurnCounterKey) -> u32 {
        if let TurnCounterKey::EventKind(kind) = key {
            return self.events.as_ref().and_then(|events|
                events.binary_search_by_key(&(*kind as usize), |(event, _)| *event as usize)
                    .ok().map(|index| events[index].1)
            ).unwrap_or(0);
        }
        self.counters.get(key).copied().unwrap_or(0)
    }

    pub fn clear(&mut self) {
        self.events = None;
        self.counters.clear();
    }

    pub fn snapshot(&self) -> Vec<(TurnCounterKey, u32)> {
        self.counters
            .iter()
            .map(|(key, count)| (key.clone(), *count))
            .chain(self.events.iter().flat_map(|events| events.iter())
                .map(|&(kind, count)| (TurnCounterKey::EventKind(kind), count)))
            .collect()
    }
}

// =============================================================================
// "Can't" Effect Tracking (Rule 614.17)
// =============================================================================
//
// "Can't" effects are NOT replacement effects. They are prohibitions that must
// be checked BEFORE attempting an action or event. Per Rule 614.17a, events
// that "can't" happen simply don't happen.
//
// Examples:
// - "You can't gain life" (Sulfuric Vortex)
// - "Players can't search libraries" (Stranglehold)
// - "This creature can't attack" (Pacifism)
// - "That creature can't block" (Goblin War Drums)
// - "Damage can't be prevented" (Leyline of Punishment)
// - "This permanent can't be destroyed" (Indestructible)

/// A per-player cast prohibition and the source object needed to evaluate
/// source-dependent spell filters such as "of the chosen type".
#[derive(Debug, Clone, PartialEq)]
pub struct CastRestrictionFilter {
    pub source_number_owner: Option<crate::source_numbers::NumberChoiceOwner>,
    pub filter: crate::target::ObjectFilter,
    pub source: Option<ObjectId>,
    pub controller: Option<PlayerId>,
    pub iterated_player: Option<PlayerId>,
    pub tagged_objects: HashMap<crate::tag::TagKey, Vec<crate::snapshot::ObjectSnapshot>>,
}

/// A land-play prohibition retains the restriction's source/controller and
/// resolved bindings, independently of the player proposing the special action.
#[derive(Debug, Clone, PartialEq)]
pub struct LandPlayRestrictionFilter {
    pub filter: crate::target::ObjectFilter,
    pub source: Option<ObjectId>,
    pub controller: PlayerId,
    pub iterated_player: Option<PlayerId>,
    pub tagged_objects: HashMap<crate::tag::TagKey, Vec<crate::snapshot::ObjectSnapshot>>,
}

#[derive(Debug, Clone)]
pub struct ScopedCastOrActivatePaymentRestriction {
    pub iterated_player: Option<PlayerId>,
    pub payer: PlayerId,
    pub controller: PlayerId,
    pub source: Option<ObjectId>,
    pub pay_life: bool,
    /// Mana-ability payments are exempt (Karn's Sylex).
    pub exempt_mana_abilities: bool,
    pub sacrifice: Option<crate::target::ObjectFilter>,
    pub tagged_objects: HashMap<crate::tag::TagKey, Vec<crate::snapshot::ObjectSnapshot>>,
}

/// Tracks active "can't" effects in the game.
///
/// Per Rule 614.17, "can't" effects are not replacement effects - they are
/// prohibitions that prevent events from happening at all. They must be
/// checked BEFORE attempting an action or event.
#[derive(Debug, Clone)]
pub struct ConditionalBeBlockedRestriction {
    pub attacker: ObjectId,
    pub source: ObjectId,
    pub controller: PlayerId,
    pub condition: crate::ConditionExpr,
}

#[derive(Debug, Clone, Default)]
pub struct CantEffectTracker {
    pub cant_move_between_zones: Vec<(Zone, Option<Zone>, Option<(Zone, bool)>, bool)>,
    pub cast_or_activate_payment_restrictions: Vec<ScopedCastOrActivatePaymentRestriction>,
    /// Players who can't gain life.
    /// Example: Sulfuric Vortex, Erebos, God of the Dead
    pub cant_gain_life: HashSet<PlayerId>,

    /// Players who can't search libraries.
    /// Example: Stranglehold, Aven Mindcensor (partial)
    pub cant_search: HashSet<PlayerId>,
    pub cant_search_own_library_from_own_effects: HashSet<PlayerId>,

    /// Positive targeting permissions that ignore one named ability without
    /// removing it or widening permissions for other source controllers.
    pub targeting_as_though_overrides: Vec<TargetingAsThoughOverride>,

    /// Blocking-only landwalk permissions, without changing characteristics.
    pub blocking_as_though_landwalk_overrides: Vec<BlockingAsThoughLandwalkOverride>,

    /// Creatures that can't attack.
    /// Example: Pacifism, Propaganda (if unpaid), Maze of Ith
    pub cant_attack: HashSet<ObjectId>,

    /// Creature -> defending players this creature can't attack or attack planeswalkers of.
    /// Example: "Creatures that player controls can't attack you or planeswalkers you control."
    pub cant_attack_defenders: HashMap<ObjectId, HashSet<PlayerId>>,

    /// Creature -> players this creature can't attack DIRECTLY; the player's
    /// planeswalkers and battles remain legal attack targets.
    /// Example: "Creatures can't attack you." (Chronomantic Escape)
    pub cant_attack_players: HashMap<ObjectId, HashSet<PlayerId>>,

    /// An attack restricted to players and their planeswalkers excludes battles.
    pub cant_attack_battles: HashSet<ObjectId>,

    /// Creatures that can't attack alone.
    /// Example: "This creature can't attack alone."
    pub cant_attack_alone: HashSet<ObjectId>,

    /// Creatures that can only attack alone (no other creature may attack
    /// alongside them). Example: "This creature can only attack alone."
    pub attack_only_alone: HashSet<ObjectId>,

    /// Creatures that can't block.
    /// Example: Goblin War Drums, Madcap Skills
    pub cant_block: HashSet<ObjectId>,

    /// Blocker -> attackers this blocker can't block this turn.
    /// Example: "Target creature can't block this creature this turn."
    pub cant_block_specific_attackers: HashMap<ObjectId, HashSet<ObjectId>>,

    /// Blocker -> attackers this blocker must block this turn if able.
    /// Example: "Target creature blocks this creature this turn if able."
    pub must_block_specific_attackers: HashMap<ObjectId, HashSet<ObjectId>>,

    /// Attackers that must be blocked this turn if able.
    /// Example: "Target creature must be blocked this turn if able."
    pub must_be_blocked: HashSet<ObjectId>,

    /// CR 509.1c: how many independent must-be-blocked requirements apply to
    /// each attacker; each counts separately when maximizing obedience.
    pub must_be_blocked_requirement_counts: HashMap<ObjectId, usize>,

    /// CR 509.1c: how many independent requirements make a blocker block a
    /// specific attacker, keyed by (blocker, attacker).
    pub must_block_specific_attacker_counts: HashMap<(ObjectId, ObjectId), usize>,

    /// Each set is one independent existential blocking requirement.
    pub must_be_blocked_by: HashMap<ObjectId, Vec<HashSet<ObjectId>>>,

    /// "must be blocked by two or more creatures if able" (Gorm the Great):
    /// each entry is one requirement's minimum number of blockers.
    pub must_be_blocked_by_at_least: HashMap<ObjectId, Vec<usize>>,

    /// Positive attack requirements from resolving rule effects, not abilities.
    pub must_attack: HashMap<ObjectId, usize>,

    /// Requirements to attack a specific player if able (CR 508.1d), from
    /// resolving rule effects. Each entry counts once per requiring effect.
    pub must_attack_players: HashMap<ObjectId, Vec<PlayerId>>,

    /// Requirements to attack a specific planeswalker or battle if able
    /// (CR 508.1d), from resolving rule effects ("creatures that player
    /// controls attack Gideon Jura if able"). Each entry counts once per
    /// requiring effect.
    pub must_attack_permanents: HashMap<ObjectId, Vec<ObjectId>>,

    /// Positive block requirements from source-owned rules.
    pub must_block: HashMap<ObjectId, usize>,

    /// Source-owned rules limiting blockers for each affected attacker.
    pub maximum_blockers: HashMap<ObjectId, usize>,

    /// Creatures that can't block alone.
    /// Example: "This creature can't block alone."
    pub cant_block_alone: HashSet<ObjectId>,

    /// Permanents that can't untap during their controller's untap step.
    /// Example: "It doesn't untap during its controller's untap step"
    pub cant_untap: HashSet<ObjectId>,

    /// Permanents that can't become untapped by any means.
    /// Example: Blossombind "Enchanted creature can't become untapped".
    pub cant_become_untapped: HashSet<ObjectId>,

    /// Creatures that can't be tapped to pay a crew cost.
    /// Example: Revoke Privileges "can't attack, block, or crew Vehicles".
    pub cant_crew: HashSet<ObjectId>,

    /// Hosts that can't have matching attachments attached to them.
    /// Example: Anti-Magic Aura "can't be enchanted by other Auras".
    pub cant_be_attached_by: Vec<CantBeAttachedBy>,
    pub cant_gain_control: HashMap<ObjectId, HashSet<PlayerId>>,
    pub(crate) control_prohibitions_during_scan: Option<HashMap<ObjectId, HashSet<PlayerId>>>,

    /// Permanents that can't be destroyed (indestructible via effect, not ability).
    /// Note: Intrinsic indestructible keyword is checked separately on the object.
    pub cant_be_destroyed: crate::incremental::ObjectSet,

    /// Permanents that can't be regenerated.
    /// Example: "Target creature can't be regenerated this turn."
    pub cant_be_regenerated: HashSet<ObjectId>,

    /// Permanents that can't be sacrificed.
    pub cant_be_sacrificed: crate::incremental::ObjectSet,

    /// Live designation prohibitions, owned by their source.
    pub cant_become_suspected: crate::incremental::ObjectSet,

    /// Object, protected cause, and controller of the restriction's source.
    pub cant_be_sacrificed_by_cause: Vec<(ObjectId, ironsmith_core::CauseFilter, PlayerId)>,

    /// Object, protected exile cause, and controller of the restriction's source.
    pub cant_be_exiled_by_cause: Vec<(ObjectId, ironsmith_core::CauseFilter, PlayerId)>,

    /// Player, protected discard cause, and controller of the restriction's source.
    pub cant_discard_by_cause: Vec<(PlayerId, ironsmith_core::CauseFilter, PlayerId)>,

    /// Card filters that can't enter the battlefield, evaluated against the
    /// card in the zone it would leave.
    /// Example: Grafdigger's Cage ("Creature cards in graveyards and
    /// libraries can't enter the battlefield.")
    pub cant_enter_battlefield: Vec<CastRestrictionFilter>,

    /// Per-player spell filters that cannot be cast.
    ///
    /// Examples:
    /// - default filter => "can't cast spells"
    /// - creature filter => "can't cast creature spells"
    pub cant_cast_filters: HashMap<PlayerId, Vec<CastRestrictionFilter>>,

    pub cant_play_land_filters: HashMap<PlayerId, Vec<LandPlayRestrictionFilter>>,
    pub cant_activate_loyalty_abilities_of: HashSet<ObjectId>,
    /// Permanents whose activated abilities with the keyword can't be
    /// activated ("power-up abilities can't be activated", Kang).
    pub cant_activate_keyword_abilities_of: HashSet<(ObjectId, ironsmith_core::ActivatedAbilityKeyword)>,

    /// Players who can cast spells only any time they could cast a sorcery.
    pub cast_spells_only_as_sorcery: HashSet<PlayerId>,

    /// Players who can't activate non-mana abilities.
    /// Example: Split second while a split-second spell is on the stack.
    pub cant_activate_non_mana_abilities: HashSet<PlayerId>,

    /// Players who can't activate abilities that aren't mana or loyalty
    /// abilities (Overwhelming Splendor).
    pub cant_activate_non_mana_non_loyalty_abilities: HashSet<PlayerId>,

    /// Players to whom all damage is dealt as though its source had infect
    /// (Phyrexian Unlife).
    pub damage_as_though_infect: HashSet<PlayerId>,

    /// Permanents whose activated abilities can't be activated (including mana abilities).
    /// Example: Collector Ouphe ("Activated abilities of artifacts can't be activated.")
    pub cant_activate_abilities_of: HashSet<ObjectId>,

    /// Permanents whose activated abilities with {T} in their costs can't be activated.
    pub cant_activate_tap_abilities_of: HashSet<ObjectId>,

    /// Permanents whose non-mana activated abilities can't be activated.
    /// Example: Damping Matrix ("... can't be activated unless they're mana abilities.")
    pub cant_activate_non_mana_abilities_of: HashSet<ObjectId>,

    /// Per-player "can't cast more than one matching spell each turn" restrictions.
    ///
    /// Each filter applies to both:
    /// - the spell being cast now, and
    /// - spells this player has already cast this turn.
    ///
    /// This keeps cast-limit restrictions generic (nonartifact, non-Phyrexian, etc.)
    /// without hard-coding one tracker set per variant.
    pub cant_cast_limit_filters: HashMap<PlayerId, Vec<crate::target::ObjectFilter>>,

    /// Counted cast limits ("can cast no more than two spells each turn",
    /// Fires of Invention): the matching spell filter and its maximum.
    pub cant_cast_more_than: HashMap<PlayerId, Vec<(crate::target::ObjectFilter, u32)>>,

    /// Players who draw from the bottom of their library (River Song).
    pub draws_from_bottom: HashSet<PlayerId>,

    /// Attackers that can't attack particular planeswalkers or battles
    /// ("can't attack Jaces you control").
    pub cant_attack_permanents: HashMap<ObjectId, HashSet<ObjectId>>,

    /// Source-owned object rule modifications (`Restriction::ObjectRule`),
    /// keyed by the affected object. These are effects of their source, not
    /// abilities of the object, so ability removal can't erase them.
    pub object_rules: HashMap<ObjectId, Vec<ironsmith_core::ObjectRule>>,

    /// Current station rules also apply to the last known characteristics
    /// of a contributor which left before the ability resolved.
    pub(crate) station_toughness_filters: Vec<(PlayerId, Option<ObjectId>, crate::target::ObjectFilter)>,

    /// Face-down object -> players a rule effect lets look at its front face
    /// any time (CR 708.6; Found Footage, Lumbering Laundry).
    pub face_down_viewers: HashMap<ObjectId, HashSet<PlayerId>>,

    /// Players who can't activate any abilities, mana abilities included,
    /// from any zone (City of Solitude during other players' turns).
    pub cant_activate_abilities: HashSet<PlayerId>,

    /// Players who can't draw cards.
    /// Example: Notion Thief redirecting draws
    pub cant_draw: HashSet<PlayerId>,

    /// Players who can't draw extra cards (more than one per turn).
    /// Maps: restricted player -> restricting player (e.g., opponent of Narset controller)
    /// Example: Narset, Parter of Veils ("Your opponents can't draw more than one card each turn")
    pub cant_draw_extra_cards: HashSet<PlayerId>,

    /// Players who can't get poison counters.
    pub cant_get_poison_counters: HashSet<PlayerId>,

    /// Players who can't get counters of any kind (Solemnity).
    pub cant_get_counters: HashSet<PlayerId>,

    /// Players whose radiation life loss becomes life gain (Strong).
    pub radiation_gains_life: HashSet<PlayerId>,

    /// Creatures that can't be blocked.
    /// Example: Whispersilk Cloak, Invisible Stalker
    pub cant_be_blocked: HashSet<ObjectId>,

    /// Static "can't be blocked if/unless" rules evaluated for the actual
    /// defending player of each attacker at block declaration.
    pub conditional_cant_be_blocked: Vec<ConditionalBeBlockedRestriction>,

    /// Permanents that can't have counters placed on them.
    /// Example: Melira, Sylvok Outcast (for -1/-1 counters on creatures you control)
    /// Note: This is actually a replacement effect in Melira's case, but some
    /// effects truly prevent counters.
    pub cant_have_counters_placed: HashSet<ObjectId>,

    /// Permanents that can't have counters of one kind put on them (Melira:
    /// "can't have -1/-1 counters put on them").
    pub cant_have_counter_types_placed: HashSet<(ObjectId, crate::object::CounterType)>,

    /// Permanents whose counters of one kind can't be removed (Fear of Sleep
    /// Paralysis: "Stun counters can't be removed from permanents your
    /// opponents control").
    pub cant_have_counter_types_removed: HashSet<(ObjectId, crate::object::CounterType)>,

    /// Whether damage prevention is globally disabled.
    /// Example: Leyline of Punishment, Everlasting Torment
    pub damage_cant_be_prevented: bool,
    pub schemes_cant_be_set_in_motion: bool,
    /// Whether prevention is disabled specifically for combat damage.
    pub combat_damage_cant_be_prevented: bool,
    /// Whether all damage is dealt as though its source had wither
    /// (Everlasting Torment).
    pub all_damage_as_though_wither: bool,
    /// Dynamic source-scoped prohibitions supplied by active statics or rules.
    pub source_damage_cant_be_prevented: Vec<SourceDamagePreventionProhibition>,
    /// Permanents and spells that are colorless as sources of damage (Ghostly
    /// Flame). Only `sources` and the host context are read; the prevention
    /// fields are unused. Consulted through `damage_source_is_colorless`.
    pub colorless_damage_sources: Vec<SourceDamagePreventionProhibition>,
    /// Permanents damage to which can't be prevented (Whippoorwill).
    pub damage_to_cant_be_prevented: HashSet<ObjectId>,
    /// Permanents damage to which can't be dealt instead to another
    /// permanent or player (CR 614.9 redirection is barred; Whippoorwill).
    pub damage_to_cant_be_redirected: HashSet<ObjectId>,

    /// Players whose life total can't change.
    /// Example: Platinum Emperion
    pub life_total_cant_change: HashSet<PlayerId>,

    /// Players who can't lose life.
    pub cant_lose_life: HashSet<PlayerId>,

    /// Players whose damage dealt to them does not cause life loss.
    pub damage_cant_cause_life_loss: HashSet<PlayerId>,

    /// Players whose life total damage can't reduce below 1 (Worship).
    pub damage_cant_reduce_life_below_one: HashSet<PlayerId>,

    /// Highest life floor damage can't reduce each player below (Elderscale
    /// Wurm's 7); the Worship floor of 1 stays in the set above.
    pub damage_life_floor: HashMap<PlayerId, u32>,

    /// Players who can't lose the game.
    /// Example: Platinum Angel
    pub cant_lose_game: HashSet<PlayerId>,
    pub cant_lose_game_for_zero_life: HashSet<PlayerId>,

    /// Players who can't win the game.
    /// Example: Angel's Grace preventing opponent's win
    pub cant_win_game: HashSet<PlayerId>,

    /// Players who can't become the monarch.
    pub cant_become_monarch: HashSet<PlayerId>,

    /// Players who can't venture into the dungeon more than once each turn
    /// (Keen-Eared Sentry).
    pub cant_venture_more_than_once_each_turn: HashSet<PlayerId>,

    /// The most creatures each player may declare as blockers (Mirri,
    /// Weatherlight Duelist: "can't block with more than one creature").
    pub max_blocking_creatures_by_player: HashMap<PlayerId, usize>,

    /// Permanents that can't be targeted.
    /// Example: Hexproof/Shroud (tracked separately), but also effects like
    /// "can't be the target of spells or abilities"
    pub cant_be_targeted: HashSet<ObjectId>,

    /// Permanents that can't be targeted by sources matching a filter.
    pub cant_be_targeted_from: Vec<ObjectCantBeTargetedFrom>,

    /// Permanents that can't be chosen for a target requirement limited to
    /// a scope ("spells or abilities that can target only Walls").
    pub cant_be_targeted_by_limited_requirements: Vec<ObjectCantBeTargetedByLimitedRequirement>,

    /// Players that can't be targeted.
    pub cant_target_players: HashSet<PlayerId>,

    /// Players that can't be targeted by sources matching a filter.
    pub cant_target_players_from: Vec<PlayerCantBeTargetedFrom>,

    /// Player hexproof uses the retained targeting controller, independently
    /// of the live/LKI source whose characteristics qualify "hexproof from".
    pub player_hexproof_from: Vec<PlayerCantBeTargetedFrom>,

    /// Players with protection from sources matching a filter (CR 702.16).
    /// Targeting and damage are handled by their own trackers; this is the
    /// single "player has protection from X" record for the other
    /// consequences (can't be enchanted, CR 702.16c/e).
    pub player_protections: Vec<PlayerProtectionFrom>,

    /// Permanents that can't be countered while on the stack.
    /// Example: Vexing Shusher, Prowling Serpopard
    pub cant_be_countered: HashSet<ObjectId>,

    /// Stack spell protection qualified by the countering source.
    pub cant_be_countered_from: Vec<(ObjectId, crate::target::ObjectFilter, PlayerId)>,

    /// Permanents that can't transform.
    /// Example: "Non-Human Werewolves you control can't transform."
    pub cant_transform: HashSet<ObjectId>,

    /// Permanents prohibited from turning face up.
    pub cant_turn_face_up: HashSet<ObjectId>,

    /// Permanents that can't phase out.
    /// Example: "Target permanent can't phase out."
    pub cant_phase_out: HashSet<ObjectId>,

    /// Phased-out permanents that can't phase in.
    /// Example: "Permanents can't phase in."
    pub cant_phase_in: HashSet<ObjectId>,

    /// Players who don't lose unspent mana as steps and phases end.
    /// A `None` entry retains the whole pool; `Some(color)` retains that color.
    /// Example: Upwelling, Kruphix (all mana); Omnath, Locus of Mana (green)
    pub dont_lose_unspent_mana: HashMap<PlayerId, HashSet<Option<crate::color::Color>>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SourceDamagePreventionProhibition {
    pub sources: crate::target::ObjectFilter,
    pub combat_only: bool,
    pub host: Option<ObjectId>,
    pub controller: PlayerId,
    pub iterated_player: Option<PlayerId>,
    pub tagged_objects: HashMap<crate::tag::TagKey, Vec<crate::snapshot::ObjectSnapshot>>,
    /// Only damage dealt to an object matching this filter (Lava Burst:
    /// "if this would deal damage to a creature"); `None` covers every
    /// recipient.
    pub recipients: Option<crate::target::ObjectFilter>,
    /// Redirection replacements (CR 614.9) can't move the matching damage
    /// either ("... or dealt instead to another permanent or player").
    pub or_redirected: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlayerProtectionFrom {
    pub player: PlayerId,
    pub source_filter: crate::target::ObjectFilter,
    /// The permanent granting the protection; the filter's source.
    pub protection_source: ObjectId,
    pub controller: PlayerId,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlayerCantBeTargetedFrom {
    pub player: PlayerId,
    pub source_filter: crate::target::ObjectFilter,
    pub controller: PlayerId,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ObjectCantBeTargetedFrom {
    pub object: ObjectId,
    pub source_filter: crate::target::ObjectFilter,
    pub controller: PlayerId,
}

/// "can't be the target of spells or abilities that can target only Walls":
/// `object` can't be chosen for a target requirement whose filter can match
/// only objects of `requirement_scope`'s card types / subtypes.
#[derive(Debug, Clone, PartialEq)]
pub struct ObjectCantBeTargetedByLimitedRequirement {
    pub object: ObjectId,
    pub requirement_scope: crate::target::ObjectFilter,
    pub controller: PlayerId,
}

/// Whether a target requirement's filter can match only objects with one of
/// `scope`'s subtypes (or card types). Only definite requirements count:
/// "target Wall" can target only Walls, "target creature or Wall" can't.
pub(crate) fn target_requirement_limited_to_scope(
    requirement: &crate::target::ObjectFilter,
    scope: &crate::target::ObjectFilter,
) -> bool {
    let base_limited = (!requirement.subtypes.is_empty()
        && !requirement.type_or_subtype_union
        && requirement.subtypes.iter().all(|subtype| scope.subtypes.contains(subtype)))
        || requirement
            .all_subtypes
            .iter()
            .any(|subtype| scope.subtypes.contains(subtype))
        || (!requirement.card_types.is_empty()
            && !requirement.type_or_subtype_union
            && requirement.card_types.iter().all(|card_type| scope.card_types.contains(card_type)))
        || requirement
            .all_card_types
            .iter()
            .any(|card_type| scope.card_types.contains(card_type));
    base_limited
        || (!requirement.any_of.is_empty()
            && requirement
                .any_of
                .iter()
                .all(|branch| target_requirement_limited_to_scope(branch, scope)))
}

/// A typed stack-kind filter describes the targeting spell/ability, even
/// before stack insertion or after removal for resolution. Untyped filters
/// describe its source's current/LKI characteristics instead. In particular,
/// the ability's controller need not still control its source (CR 113.7a).
fn targeting_source_matches_restriction(
    filter: &crate::target::ObjectFilter,
    source: Option<crate::filter::ObjectSubject<'_>>,
    context: &crate::filter::FilterContext,
    game: &GameState,
    with_ability: bool,
    controller: PlayerId,
    inherited_stack_subject: bool,
) -> bool {
    use crate::filter::StackObjectKind;
    let stack_subject = inherited_stack_subject || filter.stack_kind.is_some();
    match filter.stack_kind {
        Some(StackObjectKind::Spell) if with_ability => return false,
        Some(StackObjectKind::Ability) if !with_ability => return false,
        // Exact subkinds are not supplied by this API. Do not widen one into
        // the other; retain the existing stack-entry matcher for those cases.
        Some(StackObjectKind::ActivatedAbility | StackObjectKind::TriggeredAbility) => {
            return source.is_some_and(|source| source.matches(filter, context, game));
        }
        _ => {}
    }
    let mut qualities = filter.clone();
    qualities.any_of.clear();
    if filter.stack_kind.is_some() {
        qualities.stack_kind = None;
        // The ordinary stack matcher deliberately ignores the generic spell
        // noun's implied mana-cost flag. Costless/copied spells are still spells.
        if filter.stack_kind == Some(StackObjectKind::Spell) {
            qualities.has_mana_cost = false;
        }
        if qualities.zone == Some(Zone::Stack) {
            qualities.zone = None;
        }
    }
    if stack_subject {
        if let Some(required) = &qualities.controller
            && !crate::filter::player_filter_matches_game(required, controller, game, context)
        {
            return false;
        }
        qualities.controller = None;
    }
    // Surface ordering is not a characteristic and must not require a live
    // source for an otherwise fully known (role + controller) prohibition.
    qualities.union_surface = Default::default();
    let matches = source.map_or_else(
        || qualities == crate::target::ObjectFilter::default(),
        |source| source.matches(&qualities, context, game),
    );
    matches
        && (filter.any_of.is_empty()
            || filter.any_of.iter().any(|branch| {
                targeting_source_matches_restriction(
                    branch,
                    source,
                    context,
                    game,
                    with_ability,
                    controller,
                    stack_subject,
                )
            }))
}

#[derive(Debug, Clone, PartialEq)]
pub struct BlockingAsThoughLandwalkOverride {
    pub spec: ironsmith_core::static_ability_model::BlockingAsThoughNoLandwalkSpec,
    pub source: ObjectId,
    pub controller: PlayerId,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TargetingAsThoughOverride {
    pub objects: Option<crate::target::ObjectFilter>,
    pub players: Option<crate::target::PlayerFilter>,
    pub allowed_source_controller: Option<PlayerId>,
    pub ignored_ability: crate::static_abilities::StaticAbilityId,
    pub controller: PlayerId,
    pub source: ObjectId,
}

#[derive(Debug, Clone)]
pub(crate) struct NumericDieReplacement {
    pub id: u64, pub source: ObjectId, pub player: PlayerId,
    pub chooser: PlayerId, pub additional: u32, pub turn: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StickerMarker {
    pub action: KeywordActionKind,
    pub name_letter_count: Option<u32>,
    pub name: Option<String>,
    pub sticker_id: Option<u64>,
    pub name_effect: Option<crate::continuous::ContinuousEffectId>,
    /// Continuous effects granting an ability sticker's abilities to the
    /// stickered object; they follow it like a name sticker's name.
    pub ability_effects: Vec<crate::continuous::ContinuousEffectId>,
    pub power_toughness: Option<(i32, i32)>,
}

/// One ability sticker of a player's accessible sticker sheets: the abilities
/// it grants to the permanent it is put on and its {TK} ticket cost.
#[derive(Debug, Clone)]
pub struct AbilityStickerSheetEntry {
    pub id: u64,
    pub ticket_cost: u32,
    pub abilities: Vec<crate::ability::Ability>,
    pub text: String,
}

pub fn name_sticker_unique_vowels(name: &str) -> u32 {
    ['a', 'e', 'i', 'o', 'u', 'y']
        .into_iter()
        .filter(|vowel| name.chars().any(|ch| ch.eq_ignore_ascii_case(vowel)))
        .count() as u32
}

/// One deferred "put these cards onto the battlefield" instruction of a
/// restarting effect (CR 726.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingRestartBattlefieldEntry {
    /// The cards, as objects of the new game (the exempt cards left in exile).
    pub cards: Vec<ObjectId>,
    /// Who controls them; `None` means each card's owner.
    pub controller: Option<PlayerId>,
    pub enters_tapped: bool,
}

/// One "can't be enchanted/equipped by ..." prohibition on a host.
#[derive(Debug, Clone)]
pub struct CantBeAttachedBy {
    pub only_new: bool,
    pub host: ObjectId,
    pub attachments: crate::target::ObjectFilter,
    pub controller: PlayerId,
    pub source: Option<ObjectId>,
}

impl CantBeAttachedBy {
    pub fn forbids(&self, game: &GameState, host: ObjectId, attachment: &crate::object::Object) -> bool {
        self.host == host
            && !(self.only_new && attachment.attached_to == Some(crate::object::AttachmentTarget::Object(host))) && {
            let ctx = game.filter_context_for(self.controller, self.source);
            self.attachments.matches(attachment, &ctx, game)
        }
    }
}

#[derive(Debug, Clone)]
pub struct RestrictionEffectInstance {
    pub restriction: crate::effect::Restriction,
    pub controller: PlayerId,
    pub source: ObjectId,
    pub iterated_player: Option<PlayerId>,
    pub starts_next_turn_of: Option<PlayerId>,
    /// For "during its controller's next turn", follow the affected object
    /// until the required turn starts, even if it changes controllers.
    pub next_turn_object: Option<ObjectId>,
    pub starts_in_added_combat: Option<u64>,
    /// Pending queue slot, remapped or discarded together with its extra turn.
    pub bound_extra_turn_index: Option<usize>,
    pub tagged_objects: HashMap<crate::tag::TagKey, Vec<ObjectSnapshot>>,
    pub duration: crate::effect::Until,
    pub expires_end_of_turn: u32,
    pub consumed_next_untap: bool,
    /// Exact affected incarnation whose current controller owns the next step.
    /// None preserves fixed-player native owners such as exert.
    pub untap_step_object: Option<ObjectId>,
    /// Further untap steps of the same player a next-untap-step restriction
    /// still covers after the next one ("next two untap steps").
    pub additional_untap_steps: u32,
    /// Creation timestamp, for rule modifications that must be applied in
    /// timestamp order (maximum hand size, CR 613.11 / 402.2).
    pub timestamp: u64,
}

impl RestrictionEffectInstance {
    pub fn untap_step_player(&self, game: &GameState) -> Option<PlayerId> {
        if let crate::effect::Until::PlayersNextUntapStep { ref player } = self.duration {
            return match player {
                crate::target::PlayerFilter::Specific(player) => Some(*player),
                _ => None,
            };
        }
        match self.untap_step_object {
            Some(id) => game
                .object(id)
                .filter(|object| object.zone == Zone::Battlefield)
                .map(|object| game.controller_of(object)),
            None => Some(self.controller),
        }
    }

    pub fn is_pending(&self) -> bool {
        self.starts_next_turn_of.is_some() || self.starts_in_added_combat.is_some()
            || self.bound_extra_turn_index.is_some()
    }

    pub fn is_expired(&self, current_turn: u32) -> bool {
        if matches!(
            self.duration,
            crate::effect::Until::ControllersNextUntapStep | crate::effect::Until::YourNextUntapStep
                | crate::effect::Until::PlayersNextUntapStep { .. }
        ) && self.consumed_next_untap
        {
            return true;
        }
        matches!(self.duration, crate::effect::Until::EndOfTurn)
            && current_turn > self.expires_end_of_turn
    }

    pub fn is_active(&self, game: &GameState, current_turn: u32) -> bool {
        if self.is_pending() || self.is_expired(current_turn) {
            return false;
        }
        if matches!(self.duration, crate::effect::Until::PlayersNextUntapStep { .. })
            && !game.turn_store.untap_step_started_at.is_some_and(|(turn, timestamp)|
                turn == current_turn && self.timestamp <= timestamp)
        {
            return false;
        }

        match self.duration {
            crate::effect::Until::APlayerPlaneswalks { planeswalks_observed } =>
                game.planeswalk_count().unwrap_or_default() == planeswalks_observed,
            crate::effect::Until::OpponentsNextTurn => !(current_turn > self.expires_end_of_turn
                && game.active_players().iter().any(|player| game.are_opponents(self.controller, *player))),
            crate::effect::Until::YourNextTurn | crate::effect::Until::PlayersNextTurn { .. } => {
                !(current_turn > self.expires_end_of_turn
                    && game.is_active_player(self.duration.next_turn_owner(self.controller)))
            }
            crate::effect::Until::YourNextTurnEnd => current_turn <= self.expires_end_of_turn,
            crate::effect::Until::YourNextUpkeep => {
                if current_turn <= self.expires_end_of_turn
                    || !game.is_active_player(self.controller)
                {
                    true
                } else if matches!(game.turn.phase, Phase::Beginning) {
                    !matches!(game.turn.step, Some(Step::Upkeep | Step::Draw))
                } else {
                    false
                }
            }
            crate::effect::Until::PlayersNextUntapStep { .. } => {
                // Grand Melee can have other active players whose independent
                // lanes are not executing this step. The receipt is lane-local.
                self.untap_step_player(game).is_some_and(|player| game.turn_players().contains(&player))
                    && matches!(game.turn.phase, Phase::Beginning)
                    && matches!(game.turn.step, Some(Step::Untap))
            }
            crate::effect::Until::ControllersNextUntapStep | crate::effect::Until::YourNextUntapStep => {
                self.untap_step_player(game).is_some_and(|player| game.is_active_player(player))
                    && matches!(game.turn.phase, Phase::Beginning)
                    && matches!(game.turn.step, Some(Step::Untap))
            }
            crate::effect::Until::ThisLeavesTheBattlefield => game
                .object(self.source)
                .is_some_and(|obj| obj.zone == Zone::Battlefield),
            crate::effect::Until::SourceUntaps => game
                .object(self.source)
                .is_some_and(|obj| obj.zone == Zone::Battlefield && game.is_tapped(self.source)),
            crate::effect::Until::YouStopControllingThis => {
                // CR 702.26d: a phased-out source is treated as though it
                // doesn't exist, so the duration ends.
                game.object(self.source).is_some_and(|obj| {
                    obj.zone == Zone::Battlefield
                        && !game.is_phased_out(self.source)
                        && game.controller_of(obj) == self.controller
                })
            }
            crate::effect::Until::ForAsLongAs(ref predicate) => {
                crate::continuous::continuous_duration_predicate_matches(predicate, game)
            }
            _ => true,
        }
    }
}

/// "If a triggered ability of that creature triggers, that ability triggers
/// an additional time" for a duration, from a resolved effect (CR 603.2d).
/// The rule names the exact object incarnation (CR 400.7) and does not
/// depend on that object's abilities.
#[derive(Debug, Clone)]
pub struct TriggerMultiplierEffectInstance {
    pub object: ObjectId,
    pub source: ObjectId,
    pub controller: PlayerId,
    pub copies: usize,
    pub duration: crate::effect::Until,
    pub expires_end_of_turn: u32,
}

impl TriggerMultiplierEffectInstance {
    pub fn is_active(&self, game: &GameState, current_turn: u32) -> bool {
        match self.duration {
            crate::effect::Until::Forever | crate::effect::Until::Perpetual => true,
            crate::effect::Until::EndOfTurn => current_turn <= self.expires_end_of_turn,
            crate::effect::Until::YourNextTurn => {
                !(current_turn > self.expires_end_of_turn && game.is_active_player(self.controller))
            }
            crate::effect::Until::YourNextTurnEnd => current_turn <= self.expires_end_of_turn,
            crate::effect::Until::ThisLeavesTheBattlefield => game
                .object(self.source)
                .is_some_and(|obj| obj.zone == Zone::Battlefield),
            crate::effect::Until::SourceUntaps => game
                .object(self.source)
                .is_some_and(|obj| obj.zone == Zone::Battlefield && game.is_tapped(self.source)),
            crate::effect::Until::YouStopControllingThis => game.object(self.source).is_some_and(|obj| {
                obj.zone == Zone::Battlefield
                    && !game.is_phased_out(self.source)
                    && game.controller_of(obj) == self.controller
            }),
            crate::effect::Until::ForAsLongAs(ref predicate) => {
                crate::continuous::continuous_duration_predicate_matches(predicate, game)
            }
            _ => current_turn <= self.expires_end_of_turn,
        }
    }
}

#[derive(Debug, Clone)]
pub struct GoadEffectInstance {
    pub creature: ObjectId,
    pub goaded_by: PlayerId,
    pub source: ObjectId,
    pub duration: crate::effect::Until,
    pub expires_end_of_turn: u32,
}

impl GoadEffectInstance {
    pub fn is_expired(&self, current_turn: u32) -> bool {
        matches!(self.duration, crate::effect::Until::EndOfTurn)
            && current_turn > self.expires_end_of_turn
    }

    pub fn is_active(&self, game: &GameState, current_turn: u32) -> bool {
        if self.is_expired(current_turn) {
            return false;
        }

        match self.duration {
            crate::effect::Until::YourNextTurn => {
                !(current_turn > self.expires_end_of_turn && game.is_active_player(self.goaded_by))
            }
            crate::effect::Until::YourNextTurnEnd => current_turn <= self.expires_end_of_turn,
            crate::effect::Until::ThisLeavesTheBattlefield => game
                .object(self.source)
                .is_some_and(|obj| obj.zone == Zone::Battlefield),
            crate::effect::Until::SourceUntaps => game
                .object(self.source)
                .is_some_and(|obj| obj.zone == Zone::Battlefield && game.is_tapped(self.source)),
            crate::effect::Until::YouStopControllingThis => {
                // CR 702.26d: a phased-out source is treated as though it
                // doesn't exist, so the duration ends.
                game.object(self.source).is_some_and(|obj| {
                    obj.zone == Zone::Battlefield
                        && !game.is_phased_out(self.source)
                        && game.controller_of(obj) == self.goaded_by
                })
            }
            crate::effect::Until::ForAsLongAs(ref predicate) => {
                crate::continuous::continuous_duration_predicate_matches(predicate, game)
            }
            _ => true,
        }
    }
}

#[derive(Debug, Clone)]
pub struct TemporarySpellCostReductionEffectInstance {
    pub starts_next_turn_of: Option<PlayerId>,
    pub player: PlayerId,
    pub source: ObjectId,
    pub duration_controller: PlayerId,
    pub filter: crate::target::ObjectFilter,
    pub reduction: crate::mana::ManaCost,
    pub generic_reduction: Option<crate::effect::Value>,
    pub applies_to_all_matching_this_turn: bool,
    /// The generic amount is a cost increase ("... cost {N} more to cast")
    /// rather than a reduction.
    pub increases_cost: bool,
    pub duration: crate::effect::Until,
    pub remaining_uses: u32,
    pub expires_end_of_turn: u32,
}

impl TemporarySpellCostReductionEffectInstance {
    pub fn is_active(&self, game: &GameState) -> bool {
        self.starts_next_turn_of.is_none() && !self.is_expired(game)
    }
    pub fn is_expired(&self, game: &GameState) -> bool {
        if self.remaining_uses == 0 { return true; }
        if self.starts_next_turn_of.is_some() { return false; }
        match self.duration {
            crate::effect::Until::YourNextTurn => {
                game.turn.turn_number > self.expires_end_of_turn
                    && game.is_active_player(self.duration_controller)
            }
            crate::effect::Until::Forever | crate::effect::Until::Perpetual => false,
            _ => game.turn.turn_number > self.expires_end_of_turn,
        }
    }
}

#[derive(Debug, Clone)]
pub struct TemporarySpellAbilityGrantEffectInstance {
    pub repeat_for_turn: bool,
    pub player: PlayerId,
    pub source: ObjectId,
    pub filter: crate::target::ObjectFilter,
    pub ability: crate::ability::Ability,
    pub remaining_uses: u32,
    pub expires_end_of_turn: u32,
    pub mode: ironsmith_core::NextSpellGrantMode,
}

/// Independent eligibility restrictions on an immediate paid action. Defaults
/// preserve an unrestricted priority action. Uses belong to the registered
/// offer, so changing zones cannot renew a once-only permission.
#[derive(Debug, Default, Clone)]
pub struct ImmediateActionRestrictions {
    pub source_controller_acts: bool,
    pub face_down_exile_cast: Option<ironsmith_core::DescribedFaceDownCastPermission>,
    pub source_zone: Option<crate::zone::Zone>,
    pub sorcery_speed: bool,
    pub source_attacking: bool,
    pub remaining_uses: Option<u32>,
}

/// A paid action whose instructions execute immediately without the stack.
#[derive(Debug, Clone)]
pub struct RepeatableManaPaymentAction {
    pub restrictions: ImmediateActionRestrictions,
    pub player: PlayerId,
    pub source: ObjectId,
    pub controller: PlayerId,
    pub cost: crate::mana::ManaCost,
    pub effects: Vec<crate::effect::Effect>,
    pub targets: Vec<crate::effects::ResolvedTarget>,
    pub tagged_objects: HashMap<crate::tag::TagKey, Vec<ObjectSnapshot>>,
    pub tagged_players: HashMap<crate::tag::TagKey, Vec<PlayerId>>,
    pub expires_end_of_turn: u32,
    /// Nonempty for a one-shot "pay [cost] to end this effect" offer (CR
    /// 116.2c): performing it removes these continuous effects instead of
    /// executing `effects`, and the offer is then used up.
    pub ends_continuous_effects: Vec<crate::continuous::ContinuousEffectId>,
}

impl RepeatableManaPaymentAction {
    pub fn is_expired(&self, current_turn: u32) -> bool {
        current_turn > self.expires_end_of_turn
    }

    /// An end-this-effect offer is live only while its source permanent and
    /// at least one of the effects it ends still exist.
    pub fn end_effect_offer_is_live(&self, game: &GameState) -> bool {
        self.ends_continuous_effects.is_empty()
            || (game
                .object(self.source)
                .is_some_and(|object| object.zone == crate::zone::Zone::Battlefield)
                && game
                    .effect_store
                    .continuous_effects
                    .effects()
                    .iter()
                    .any(|effect| self.ends_continuous_effects.contains(&effect.id)))
    }
}

impl TemporarySpellAbilityGrantEffectInstance {
    pub fn is_expired(&self, current_turn: u32) -> bool {
        (!self.repeat_for_turn && self.remaining_uses == 0) || current_turn > self.expires_end_of_turn
    }
}

impl CantEffectTracker {
    /// An untouched tracker needs neither clearing nor detaching when
    /// discovery proves there are no restrictions. Any mutable access
    /// forks this value, including a direct write by a caller.
    fn pristine() -> &'static crate::cow::CowArc<Self> {
        static EMPTY: std::sync::OnceLock<crate::cow::CowArc<CantEffectTracker>> =
            std::sync::OnceLock::new();
        EMPTY.get_or_init(|| crate::cow::CowArc::new(Self::new()))
    }

    fn clone_pristine() -> crate::cow::CowArc<Self> {
        thread_local! {
            static TLS_EMPTY: crate::cow::CowArc<CantEffectTracker> =
                crate::cow::CowArc::new(CantEffectTracker::new());
        }
        TLS_EMPTY.with(|c| c.clone())
    }

    fn is_pristine(&self) -> bool {
        thread_local! {
            static TLS_EMPTY_PTR: usize = 0;
        }
        std::ptr::eq(self, &**Self::pristine())
            || Self::clone_pristine_ptr_eq(self)
    }

    fn clone_pristine_ptr_eq(other: &Self) -> bool {
        thread_local! {
            static TLS_EMPTY: crate::cow::CowArc<CantEffectTracker> =
                crate::cow::CowArc::new(CantEffectTracker::new());
        }
        TLS_EMPTY.with(|c| std::ptr::eq(other, &**c))
    }

    /// Create a new empty tracker.
    pub fn new() -> Self {
        Self::default()
    }

    pub fn ignores_landwalk_for_blocking(
        &self,
        game: &GameState,
        attacker: ObjectId,
        landwalk: crate::static_abilities::LandwalkKind,
    ) -> bool {
        let Some(object) = game.object(attacker) else {
            return false;
        };
        self.blocking_as_though_landwalk_overrides
            .iter()
            .any(|permission| {
                permission
                    .spec
                    .landwalk
                    .is_none_or(|ignored| match (ignored, landwalk) {
                        (
                            ironsmith_core::LandwalkKind::Subtype {
                                subtype: left,
                                snow: left_snow,
                            },
                            crate::static_abilities::LandwalkKind::Subtype {
                                subtype: right,
                                snow: right_snow,
                            },
                        ) => left == right && left_snow == right_snow,
                        (
                            ironsmith_core::LandwalkKind::AnyLand,
                            crate::static_abilities::LandwalkKind::AnyLand,
                        )
                        | (
                            ironsmith_core::LandwalkKind::NonbasicLand,
                            crate::static_abilities::LandwalkKind::NonbasicLand,
                        )
                        | (
                            ironsmith_core::LandwalkKind::ArtifactLand,
                            crate::static_abilities::LandwalkKind::ArtifactLand,
                        )
                        | (
                            ironsmith_core::LandwalkKind::LegendaryLand,
                            crate::static_abilities::LandwalkKind::LegendaryLand,
                        )
                        | (
                            ironsmith_core::LandwalkKind::SnowLand,
                            crate::static_abilities::LandwalkKind::SnowLand,
                        ) => true,
                        (
                            ironsmith_core::LandwalkKind::ChosenType { snow: left },
                            crate::static_abilities::LandwalkKind::ChosenType { snow: right },
                        ) => left == right,
                        (
                            ironsmith_core::LandwalkKind::SacrificedLandTypes,
                            crate::static_abilities::LandwalkKind::SacrificedLandTypes,
                        ) => true,
                        _ => false,
                    })
                    && permission.spec.objects.matches(
                        object,
                        &game.filter_context_for(permission.controller, Some(permission.source)),
                        game,
                    )
            })
    }

    pub fn ignores_target_ability_for_object(
        &self,
        game: &GameState,
        target: ObjectId,
        source_controller: PlayerId,
        ability: crate::static_abilities::StaticAbilityId,
    ) -> bool {
        let Some(target_object) = game.object(target) else {
            return false;
        };
        self.targeting_as_though_overrides.iter().any(|permission| {
            permission.ignored_ability == ability
                && permission
                    .allowed_source_controller
                    .is_none_or(|allowed| allowed == source_controller)
                && permission.objects.as_ref().is_some_and(|filter| {
                    let ctx =
                        game.filter_context_for(permission.controller, Some(permission.source));
                    filter.matches(target_object, &ctx, game)
                })
        })
    }

    /// Whether a permission to target an object "as though it didn't have
    /// hexproof" covers `target`'s hexproof from a quality. Such a permission
    /// also allows choosing a creature with "hexproof from [quality]", so a
    /// permission that names creatures with hexproof counts it as one
    /// (CR 702.11e).
    pub fn ignores_hexproof_from_for_object(
        &self,
        game: &GameState,
        target: ObjectId,
        source_controller: PlayerId,
    ) -> bool {
        let Some(target_object) = game.object(target) else {
            return false;
        };
        let hexproof = crate::static_abilities::StaticAbilityId::Hexproof;
        self.targeting_as_though_overrides.iter().any(|permission| {
            permission.ignored_ability == hexproof
                && permission
                    .allowed_source_controller
                    .is_none_or(|allowed| allowed == source_controller)
                && permission.objects.as_ref().is_some_and(|filter| {
                    let mut filter = filter.clone();
                    filter
                        .static_abilities
                        .retain(|ability| *ability != hexproof);
                    let ctx =
                        game.filter_context_for(permission.controller, Some(permission.source));
                    filter.matches(target_object, &ctx, game)
                })
        })
    }

    pub fn ignores_target_ability_for_player(
        &self,
        game: &GameState,
        target: PlayerId,
        source_controller: PlayerId,
        ability: crate::static_abilities::StaticAbilityId,
    ) -> bool {
        self.targeting_as_though_overrides.iter().any(|permission| {
            permission.ignored_ability == ability
                && permission
                    .allowed_source_controller
                    .is_none_or(|allowed| allowed == source_controller)
                && permission.players.as_ref().is_some_and(|filter| {
                    let ctx =
                        game.filter_context_for(permission.controller, Some(permission.source));
                    filter.matches_player(target, &ctx)
                })
        })
    }

    pub fn merge(&mut self, other: CantEffectTracker) {
        self.cast_or_activate_payment_restrictions.extend(other.cast_or_activate_payment_restrictions);
        self.cant_gain_life.extend(other.cant_gain_life);
        self.cant_search.extend(other.cant_search);
        self.cant_move_between_zones.extend(other.cant_move_between_zones);
        self.cant_search_own_library_from_own_effects
            .extend(other.cant_search_own_library_from_own_effects);
        self.targeting_as_though_overrides
            .extend(other.targeting_as_though_overrides);
        self.blocking_as_though_landwalk_overrides
            .extend(other.blocking_as_though_landwalk_overrides);
        self.cant_attack.extend(other.cant_attack);
        for (creature, defenders) in other.cant_attack_defenders {
            self.cant_attack_defenders
                .entry(creature)
                .or_default()
                .extend(defenders);
        }
        for (creature, players) in other.cant_attack_players {
            self.cant_attack_players
                .entry(creature)
                .or_default()
                .extend(players);
        }
        self.cant_attack_battles.extend(other.cant_attack_battles);
        self.cant_attack_alone.extend(other.cant_attack_alone);
        self.attack_only_alone.extend(other.attack_only_alone);
        self.cant_block.extend(other.cant_block);
        for (blocker, attackers) in other.cant_block_specific_attackers {
            self.cant_block_specific_attackers
                .entry(blocker)
                .or_default()
                .extend(attackers);
        }
        for (blocker, attackers) in other.must_block_specific_attackers {
            self.must_block_specific_attackers
                .entry(blocker)
                .or_default()
                .extend(attackers);
        }
        self.must_be_blocked.extend(other.must_be_blocked);
        for (attacker, count) in other.must_be_blocked_requirement_counts {
            let total = self.must_be_blocked_requirement_counts.entry(attacker).or_default();
            *total = total.saturating_add(count);
        }
        for (pair, count) in other.must_block_specific_attacker_counts {
            let total = self.must_block_specific_attacker_counts.entry(pair).or_default();
            *total = total.saturating_add(count);
        }
        for (attacker, groups) in other.must_be_blocked_by {
            self.must_be_blocked_by.entry(attacker).or_default().extend(groups);
        }
        for (attacker, minimums) in other.must_be_blocked_by_at_least {
            self.must_be_blocked_by_at_least
                .entry(attacker)
                .or_default()
                .extend(minimums);
        }
        for (object, count) in other.must_block {
            let total = self.must_block.entry(object).or_default();
            *total = total.saturating_add(count);
        }
        for (object, count) in other.must_attack {
            let total = self.must_attack.entry(object).or_default();
            *total = total.saturating_add(count);
        }
        for (object, players) in other.must_attack_players {
            self.must_attack_players
                .entry(object)
                .or_default()
                .extend(players);
        }
        for (object, permanents) in other.must_attack_permanents {
            self.must_attack_permanents
                .entry(object)
                .or_default()
                .extend(permanents);
        }
        for (object, maximum) in other.maximum_blockers {
            self.maximum_blockers
                .entry(object)
                .and_modify(|existing| *existing = (*existing).min(maximum))
                .or_insert(maximum);
        }
        self.cant_block_alone.extend(other.cant_block_alone);
        self.cant_untap.extend(other.cant_untap);
        self.cant_become_untapped.extend(other.cant_become_untapped);
        self.cant_crew.extend(other.cant_crew);
        self.cant_be_attached_by.extend(other.cant_be_attached_by);
        for (object, players) in other.cant_gain_control { self.cant_gain_control.entry(object).or_default().extend(players); }
        self.cant_be_destroyed.extend(other.cant_be_destroyed);
        self.cant_be_regenerated.extend(other.cant_be_regenerated);
        self.cant_be_sacrificed.extend(other.cant_be_sacrificed);
        self.cant_become_suspected
            .extend(other.cant_become_suspected);
        self.cant_be_sacrificed_by_cause
            .extend(other.cant_be_sacrificed_by_cause);
        self.cant_be_exiled_by_cause
            .extend(other.cant_be_exiled_by_cause);
        self.cant_discard_by_cause
            .extend(other.cant_discard_by_cause);
        for restriction in other.cant_enter_battlefield {
            if !self.cant_enter_battlefield.contains(&restriction) {
                self.cant_enter_battlefield.push(restriction);
            }
        }
        for (player, filters) in other.cant_cast_filters {
            for restriction in filters {
                self.add_scoped_cant_cast_filter(player, restriction);
            }
        }
        for (player, restrictions) in other.cant_play_land_filters {
            self.cant_play_land_filters
                .entry(player)
                .or_default()
                .extend(restrictions);
        }
        self.cant_activate_loyalty_abilities_of
            .extend(other.cant_activate_loyalty_abilities_of);
        self.cant_activate_keyword_abilities_of
            .extend(other.cant_activate_keyword_abilities_of);
        self.cast_spells_only_as_sorcery
            .extend(other.cast_spells_only_as_sorcery);
        self.cant_activate_non_mana_abilities
            .extend(other.cant_activate_non_mana_abilities);
        self.cant_activate_non_mana_non_loyalty_abilities
            .extend(other.cant_activate_non_mana_non_loyalty_abilities);
        self.damage_as_though_infect
            .extend(other.damage_as_though_infect);
        self.cant_activate_abilities_of
            .extend(other.cant_activate_abilities_of);
        self.cant_activate_tap_abilities_of
            .extend(other.cant_activate_tap_abilities_of);
        self.cant_activate_non_mana_abilities_of
            .extend(other.cant_activate_non_mana_abilities_of);
        for (player, filters) in other.cant_cast_limit_filters {
            for filter in filters {
                self.add_cast_limit_filter(player, filter);
            }
        }
        self.draws_from_bottom.extend(other.draws_from_bottom);
        self.cant_activate_abilities.extend(other.cant_activate_abilities);
        for (creature, permanents) in other.cant_attack_permanents {
            self.cant_attack_permanents
                .entry(creature)
                .or_default()
                .extend(permanents);
        }
        self.station_toughness_filters.extend(other.station_toughness_filters);
        for (object, rules) in other.object_rules {
            self.object_rules.entry(object).or_default().extend(rules);
        }
        for (object, viewers) in other.face_down_viewers {
            self.face_down_viewers
                .entry(object)
                .or_default()
                .extend(viewers);
        }
        for (player, limits) in other.cant_cast_more_than {
            for (filter, maximum) in limits {
                self.add_counted_cast_limit(player, filter, maximum);
            }
        }
        self.cant_draw.extend(other.cant_draw);
        self.cant_draw_extra_cards
            .extend(other.cant_draw_extra_cards);
        self.cant_get_poison_counters
            .extend(other.cant_get_poison_counters);
        self.cant_get_counters.extend(other.cant_get_counters);
        self.radiation_gains_life.extend(other.radiation_gains_life);
        self.cant_be_blocked.extend(other.cant_be_blocked);
        self.conditional_cant_be_blocked
            .extend(other.conditional_cant_be_blocked);
        self.cant_have_counters_placed
            .extend(other.cant_have_counters_placed);
        self.cant_have_counter_types_placed
            .extend(other.cant_have_counter_types_placed);
        self.cant_have_counter_types_removed
            .extend(other.cant_have_counter_types_removed);
        self.damage_cant_be_prevented |= other.damage_cant_be_prevented;
        self.schemes_cant_be_set_in_motion |= other.schemes_cant_be_set_in_motion;
        self.combat_damage_cant_be_prevented |= other.combat_damage_cant_be_prevented;
        self.all_damage_as_though_wither |= other.all_damage_as_though_wither;
        self.source_damage_cant_be_prevented
            .extend(other.source_damage_cant_be_prevented);
        self.colorless_damage_sources
            .extend(other.colorless_damage_sources);
        self.damage_to_cant_be_prevented
            .extend(other.damage_to_cant_be_prevented);
        self.damage_to_cant_be_redirected
            .extend(other.damage_to_cant_be_redirected);
        self.life_total_cant_change
            .extend(other.life_total_cant_change);
        self.cant_lose_life.extend(other.cant_lose_life);
        self.damage_cant_cause_life_loss
            .extend(other.damage_cant_cause_life_loss);
        self.damage_cant_reduce_life_below_one
            .extend(other.damage_cant_reduce_life_below_one);
        for (player, floor) in other.damage_life_floor {
            let entry = self.damage_life_floor.entry(player).or_insert(0);
            *entry = (*entry).max(floor);
        }
        self.cant_lose_game.extend(other.cant_lose_game);
        self.cant_lose_game_for_zero_life
            .extend(other.cant_lose_game_for_zero_life);
        self.cant_win_game.extend(other.cant_win_game);
        self.cant_become_monarch.extend(other.cant_become_monarch);
        self.cant_venture_more_than_once_each_turn
            .extend(other.cant_venture_more_than_once_each_turn);
        for (player, maximum) in other.max_blocking_creatures_by_player {
            self.limit_blocking_creatures(player, maximum);
        }
        self.cant_be_targeted.extend(other.cant_be_targeted);
        self.cant_be_targeted_from
            .extend(other.cant_be_targeted_from.clone());
        self.cant_be_targeted_by_limited_requirements
            .extend(other.cant_be_targeted_by_limited_requirements.clone());
        self.cant_target_players.extend(other.cant_target_players);
        self.cant_target_players_from
            .extend(other.cant_target_players_from.clone());
        self.player_hexproof_from.extend(other.player_hexproof_from);
        self.player_protections
            .extend(other.player_protections.clone());
        self.cant_be_countered.extend(other.cant_be_countered);
        self.cant_be_countered_from.extend(other.cant_be_countered_from);
        self.cant_transform.extend(other.cant_transform);
        self.cant_turn_face_up.extend(other.cant_turn_face_up);
        self.cant_phase_out.extend(other.cant_phase_out);
        self.cant_phase_in.extend(other.cant_phase_in);
        for (player, scopes) in other.dont_lose_unspent_mana {
            self.dont_lose_unspent_mana
                .entry(player)
                .or_default()
                .extend(scopes);
        }
    }

    /// Clear all tracked "can't" effects.
    /// Called when rebuilding the tracker from current game state.
    pub fn clear(&mut self) {
        self.cant_move_between_zones.clear();
        self.cast_or_activate_payment_restrictions.clear();
        self.cant_gain_life.clear();
        self.cant_search.clear();
        self.cant_search_own_library_from_own_effects.clear();
        self.targeting_as_though_overrides.clear();
        self.blocking_as_though_landwalk_overrides.clear();
        self.cant_attack.clear();
        self.cant_attack_defenders.clear();
        self.cant_attack_players.clear();
        self.cant_attack_battles.clear();
        self.cant_attack_alone.clear();
        self.attack_only_alone.clear();
        self.cant_block.clear();
        self.cant_block_specific_attackers.clear();
        self.must_block_specific_attackers.clear();
        self.must_be_blocked.clear();
        self.must_be_blocked_requirement_counts.clear();
        self.must_block_specific_attacker_counts.clear();
        self.must_be_blocked_by.clear();
        self.must_be_blocked_by_at_least.clear();
        self.must_attack.clear();
        self.must_attack_players.clear();
        self.must_attack_permanents.clear();
        self.must_block.clear();
        self.maximum_blockers.clear();
        self.cant_block_alone.clear();
        self.cant_untap.clear();
        self.cant_become_untapped.clear();
        self.cant_crew.clear();
        self.cant_be_attached_by.clear();
        self.cant_gain_control.clear();
        self.cant_be_destroyed.clear();
        self.cant_be_regenerated.clear();
        self.cant_be_sacrificed.clear();
        self.cant_become_suspected.clear();
        self.cant_be_sacrificed_by_cause.clear();
        self.cant_be_exiled_by_cause.clear();
        self.cant_discard_by_cause.clear();
        self.cant_enter_battlefield.clear();
        self.cant_cast_filters.clear();
        self.cant_play_land_filters.clear();
        self.cant_activate_loyalty_abilities_of.clear();
        self.cant_activate_keyword_abilities_of.clear();
        self.cast_spells_only_as_sorcery.clear();
        self.cant_activate_non_mana_abilities.clear();
        self.cant_activate_non_mana_non_loyalty_abilities.clear();
        self.damage_as_though_infect.clear();
        self.cant_activate_abilities_of.clear();
        self.cant_activate_tap_abilities_of.clear();
        self.cant_activate_non_mana_abilities_of.clear();
        self.cant_cast_limit_filters.clear();
        self.cant_cast_more_than.clear();
        self.draws_from_bottom.clear();
        self.cant_activate_abilities.clear();
        self.cant_attack_permanents.clear();
        self.object_rules.clear();
        self.station_toughness_filters.clear();
        self.face_down_viewers.clear();
        self.cant_draw.clear();
        self.cant_draw_extra_cards.clear();
        self.cant_get_poison_counters.clear();
        self.cant_get_counters.clear();
        self.radiation_gains_life.clear();
        self.cant_be_blocked.clear();
        self.conditional_cant_be_blocked.clear();
        self.cant_have_counters_placed.clear();
        self.cant_have_counter_types_placed.clear();
        self.cant_have_counter_types_removed.clear();
        self.damage_cant_be_prevented = false;
        self.schemes_cant_be_set_in_motion = false;
        self.combat_damage_cant_be_prevented = false;
        self.all_damage_as_though_wither = false;
        self.source_damage_cant_be_prevented.clear();
        self.colorless_damage_sources.clear();
        self.damage_to_cant_be_prevented.clear();
        self.damage_to_cant_be_redirected.clear();
        self.life_total_cant_change.clear();
        self.cant_lose_life.clear();
        self.damage_cant_cause_life_loss.clear();
        self.damage_cant_reduce_life_below_one.clear();
        self.damage_life_floor.clear();
        self.cant_lose_game.clear();
        self.cant_lose_game_for_zero_life.clear();
        self.cant_win_game.clear();
        self.cant_become_monarch.clear();
        self.cant_venture_more_than_once_each_turn.clear();
        self.max_blocking_creatures_by_player.clear();
        self.cant_be_targeted.clear();
        self.cant_be_targeted_from.clear();
        self.cant_be_targeted_by_limited_requirements.clear();
        self.cant_target_players.clear();
        self.cant_target_players_from.clear();
        self.player_hexproof_from.clear();
        self.player_protections.clear();
        self.cant_be_countered.clear();
        self.cant_be_countered_from.clear();
        self.cant_transform.clear();
        self.cant_turn_face_up.clear();
        self.cant_phase_out.clear();
        self.cant_phase_in.clear();
        self.dont_lose_unspent_mana.clear();
    }

    /// Mana-retention scopes for a player, if any.
    /// `Some` containing `None` means the whole pool is retained.
    pub fn retained_mana_scopes(
        &self,
        player: PlayerId,
    ) -> Option<&HashSet<Option<crate::color::Color>>> {
        self.dont_lose_unspent_mana.get(&player)
    }

    /// Check if a player can gain life.
    pub fn can_gain_life(&self, player: PlayerId) -> bool {
        !self.cant_gain_life.contains(&player) && !self.life_total_cant_change.contains(&player)
    }

    /// Check if a player can lose life (not from damage).
    pub fn can_lose_life(&self, player: PlayerId) -> bool {
        !self.cant_lose_life.contains(&player) && !self.life_total_cant_change.contains(&player)
    }

    /// Check if damage dealt to a player can cause that player to lose life.
    pub fn can_damage_cause_life_loss(&self, player: PlayerId) -> bool {
        self.can_lose_life(player) && !self.damage_cant_cause_life_loss.contains(&player)
    }

    /// Check if a player's life total can change (Platinum Emperion, etc.).
    pub fn can_change_life_total(&self, player: PlayerId) -> bool {
        !self.life_total_cant_change.contains(&player)
    }

    /// Check if a player can search their library.
    pub fn can_search_library(&self, player: PlayerId) -> bool {
        !self.cant_search.contains(&player)
    }

    /// Check if a creature can attack.
    pub fn can_attack(&self, creature: ObjectId) -> bool {
        !self.cant_attack.contains(&creature)
    }

    /// Check if a creature can attack a defending player or planeswalker they control.
    pub fn can_attack_defending_player(
        &self,
        creature: ObjectId,
        defending_player: PlayerId,
    ) -> bool {
        self.can_attack(creature)
            && self
                .cant_attack_defenders
                .get(&creature)
                .is_none_or(|defenders| !defenders.contains(&defending_player))
    }

    /// Check if a creature can attack a defending player DIRECTLY. A ban here
    /// leaves that player's planeswalkers and battles attackable.
    pub fn can_attack_player_directly(
        &self,
        creature: ObjectId,
        defending_player: PlayerId,
    ) -> bool {
        self.cant_attack_players
            .get(&creature)
            .is_none_or(|players| !players.contains(&defending_player))
    }

    /// Check if a creature can attack alone (as the only attacker).
    pub fn can_attack_alone(&self, creature: ObjectId) -> bool {
        !self.cant_attack_alone.contains(&creature)
    }

    /// Check if a creature may attack alongside other attackers.
    pub fn can_attack_with_others(&self, creature: ObjectId) -> bool {
        !self.attack_only_alone.contains(&creature)
    }

    /// Whether a source-owned rule effect applies `rule` to `object`.
    pub fn object_has_rule(&self, object: ObjectId, rule: &ironsmith_core::ObjectRule) -> bool {
        self.object_rules
            .get(&object)
            .is_some_and(|rules| rules.contains(rule))
    }

    /// Whether a rule effect lets `viewer` look at face-down `object`.
    pub fn face_down_viewable_by(&self, object: ObjectId, viewer: PlayerId) -> bool {
        self.face_down_viewers
            .get(&object)
            .is_some_and(|viewers| viewers.contains(&viewer))
    }

    /// Check if a creature can attack a particular planeswalker or battle.
    pub fn can_attack_permanent(&self, creature: ObjectId, permanent: ObjectId) -> bool {
        self.cant_attack_permanents
            .get(&creature)
            .is_none_or(|banned| !banned.contains(&permanent))
    }

    /// Check if a creature can block.
    pub fn can_block(&self, creature: ObjectId) -> bool {
        !self.cant_block.contains(&creature)
    }

    /// Check if a creature can block a specific attacker.
    pub fn can_block_attacker(&self, blocker: ObjectId, attacker: ObjectId) -> bool {
        self.can_block(blocker)
            && self
                .cant_block_specific_attackers
                .get(&blocker)
                .is_none_or(|attackers| !attackers.contains(&attacker))
    }

    /// Check if a creature can block alone (as the only blocker).
    pub fn can_block_alone(&self, creature: ObjectId) -> bool {
        !self.cant_block_alone.contains(&creature)
    }

    /// Check if a creature must block a specific attacker this turn if able.
    pub fn must_block_attacker(&self, blocker: ObjectId, attacker: ObjectId) -> bool {
        self.must_block_specific_attackers
            .get(&blocker)
            .is_some_and(|attackers| attackers.contains(&attacker))
    }

    /// Check if an attacker must be blocked this turn if able.
    pub fn must_be_blocked(&self, attacker: ObjectId) -> bool {
        self.must_be_blocked.contains(&attacker)
    }

    /// Get required attackers for a blocker, if any.
    pub fn required_attackers_for_blocker(&self, blocker: ObjectId) -> Option<&HashSet<ObjectId>> {
        self.must_block_specific_attackers.get(&blocker)
    }

    /// Check if a permanent can untap during untap step.
    pub fn can_untap(&self, permanent: ObjectId) -> bool {
        !self.cant_untap.contains(&permanent) && !self.cant_become_untapped.contains(&permanent)
    }

    /// Check if a permanent can untap during the specified player's untap step.
    pub fn can_untap_during_step(
        &self,
        permanent: ObjectId,
        permanent_controller: PlayerId,
        untap_player: PlayerId,
    ) -> bool {
        !self.cant_become_untapped.contains(&permanent)
            && (permanent_controller != untap_player || !self.cant_untap.contains(&permanent))
    }

    /// Check if damage can be prevented.
    pub fn can_prevent_damage(&self) -> bool {
        !self.damage_cant_be_prevented
    }

    pub fn can_prevent_damage_of_kind(&self, is_combat: bool) -> bool {
        self.can_prevent_damage() && !(is_combat && self.combat_damage_cant_be_prevented)
    }

    /// Check if a permanent can be destroyed.
    pub fn can_be_destroyed(&self, permanent: ObjectId) -> bool {
        !self.cant_be_destroyed.contains(&permanent)
    }

    /// Check if a permanent can be regenerated.
    pub fn can_be_regenerated(&self, permanent: ObjectId) -> bool {
        !self.cant_be_regenerated.contains(&permanent)
    }

    /// Check if a permanent can be sacrificed.
    pub fn can_be_sacrificed(&self, permanent: ObjectId) -> bool {
        !self.cant_be_sacrificed.contains(&permanent)
    }

    /// Check if a creature can be blocked.
    pub fn can_be_blocked(&self, creature: ObjectId) -> bool {
        !self.cant_be_blocked.contains(&creature)
    }

    /// Check if a player can lose the game.
    pub fn can_lose_game(&self, player: PlayerId) -> bool {
        !self.cant_lose_game.contains(&player)
    }

    /// Check if a player can win the game.
    pub fn can_win_game(&self, player: PlayerId) -> bool {
        !self.cant_win_game.contains(&player)
    }

    /// Check if a player can become the monarch.
    pub fn can_become_monarch(&self, player: PlayerId) -> bool {
        !self.cant_become_monarch.contains(&player)
    }

    /// Record a "can't block with more than N creatures" cap; the most
    /// restrictive cap applies.
    pub fn limit_blocking_creatures(&mut self, player: PlayerId, maximum: usize) {
        self.max_blocking_creatures_by_player
            .entry(player)
            .and_modify(|current| *current = (*current).min(maximum))
            .or_insert(maximum);
    }

    /// The most creatures this player may block with, if capped.
    pub fn max_blocking_creatures_for_player(&self, player: PlayerId) -> Option<usize> {
        self.max_blocking_creatures_by_player.get(&player).copied()
    }

    /// Whether this player is limited to one venture each turn.
    pub fn venture_limited_to_once_each_turn(&self, player: PlayerId) -> bool {
        self.cant_venture_more_than_once_each_turn.contains(&player)
    }

    /// Check if a player can draw cards at all.
    pub fn can_draw(&self, player: PlayerId) -> bool {
        !self.cant_draw.contains(&player)
    }

    /// Check if a player can draw extra cards this turn.
    pub fn can_draw_extra_cards(&self, player: PlayerId) -> bool {
        !self.cant_draw_extra_cards.contains(&player)
    }

    /// Check if a player can get poison counters.
    pub fn can_get_poison_counters(&self, player: PlayerId) -> bool {
        !self.cant_get_poison_counters.contains(&player) && !self.cant_get_counters.contains(&player)
    }

    /// Check if a player can get counters of any kind.
    pub fn can_get_counters(&self, player: PlayerId) -> bool {
        !self.cant_get_counters.contains(&player)
    }

    /// Check if a player can cast spells.
    pub fn can_cast_spells(&self, player: PlayerId) -> bool {
        self.cast_filters_for_player(player).is_none_or(|filters| {
            !filters
                .iter()
                .any(|restriction| restriction.filter == crate::target::ObjectFilter::default())
        })
    }

    /// Check if a player can activate non-mana abilities.
    pub fn can_activate_non_mana_abilities(&self, player: PlayerId) -> bool {
        !self.cant_activate_non_mana_abilities.contains(&player)
            && !self.cant_activate_abilities.contains(&player)
    }

    /// Check if a player can activate abilities at all, mana abilities included.
    pub fn can_activate_abilities(&self, player: PlayerId) -> bool {
        !self.cant_activate_abilities.contains(&player)
    }

    /// Check if activated abilities of a permanent can be activated (including mana abilities).
    pub fn can_activate_abilities_of(&self, source: ObjectId) -> bool {
        !self.cant_activate_abilities_of.contains(&source)
    }

    /// Check if activated abilities with {T} in their costs of a permanent can be activated.
    pub fn can_activate_tap_abilities_of(&self, source: ObjectId) -> bool {
        !self.cant_activate_tap_abilities_of.contains(&source)
    }

    /// Check if non-mana activated abilities of a permanent can be activated.
    pub fn can_activate_non_mana_abilities_of(&self, source: ObjectId) -> bool {
        !self.cant_activate_non_mana_abilities_of.contains(&source)
    }

    /// Check if a player can cast creature spells.
    pub fn can_cast_creature_spells(&self, player: PlayerId) -> bool {
        self.cast_filters_for_player(player).is_none_or(|filters| {
            !filters.iter().any(|restriction| {
                restriction.filter
                    == crate::target::ObjectFilter::default()
                        .with_type(crate::types::CardType::Creature)
            })
        })
    }

    /// Add a cast-prohibition filter for a player ("can't cast [matching] spells").
    pub fn add_cant_cast_filter(
        &mut self,
        player: PlayerId,
        spell_filter: crate::target::ObjectFilter,
    ) {
        self.add_cant_cast_filter_from_source(player, spell_filter, None);
    }

    pub fn add_cant_cast_filter_from_source(
        &mut self,
        player: PlayerId,
        spell_filter: crate::target::ObjectFilter,
        source: Option<ObjectId>,
    ) {
        self.add_scoped_cant_cast_filter(
            player,
            CastRestrictionFilter {
                source_number_owner: None,
                filter: spell_filter,
                source,
                controller: None,
                iterated_player: None,
                tagged_objects: Default::default(),
            },
        );
    }

    pub fn add_scoped_cant_cast_filter(
        &mut self,
        player: PlayerId,
        restriction: CastRestrictionFilter,
    ) {
        let filters = self.cant_cast_filters.entry(player).or_default();
        if !filters.iter().any(|existing| existing == &restriction) {
            filters.push(restriction);
        }
    }

    /// Get active cast-prohibition filters for a player, if any.
    pub fn cast_filters_for_player(&self, player: PlayerId) -> Option<&[CastRestrictionFilter]> {
        self.cant_cast_filters.get(&player).map(Vec::as_slice)
    }

    /// Add a cast-limit filter for a player ("can't cast more than one matching spell each turn").
    pub fn add_cast_limit_filter(
        &mut self,
        player: PlayerId,
        spell_filter: crate::target::ObjectFilter,
    ) {
        let filters = self.cant_cast_limit_filters.entry(player).or_default();
        if !filters.iter().any(|existing| existing == &spell_filter) {
            filters.push(spell_filter);
        }
    }

    /// Add a counted cast limit ("no more than `maximum` matching spells each
    /// turn"). The strictest maximum per filter wins.
    pub fn add_counted_cast_limit(
        &mut self,
        player: PlayerId,
        spell_filter: crate::target::ObjectFilter,
        maximum: u32,
    ) {
        let limits = self.cant_cast_more_than.entry(player).or_default();
        if let Some(existing) = limits.iter_mut().find(|(filter, _)| filter == &spell_filter) {
            existing.1 = existing.1.min(maximum);
        } else {
            limits.push((spell_filter, maximum));
        }
    }

    /// Get active counted cast limits for a player, if any.
    pub fn counted_cast_limits_for_player(
        &self,
        player: PlayerId,
    ) -> Option<&[(crate::target::ObjectFilter, u32)]> {
        self.cant_cast_more_than.get(&player).map(Vec::as_slice)
    }

    /// Get active cast-limit filters for a player, if any.
    pub fn cast_limit_filters_for_player(
        &self,
        player: PlayerId,
    ) -> Option<&[crate::target::ObjectFilter]> {
        self.cant_cast_limit_filters.get(&player).map(Vec::as_slice)
    }

    /// Check if a player can cast an additional spell matching a specific filter this turn.
    pub fn can_cast_additional_spell_matching_this_turn(
        &self,
        player: PlayerId,
        spell_filter: &crate::target::ObjectFilter,
    ) -> bool {
        !self
            .cast_limit_filters_for_player(player)
            .is_some_and(|filters| filters.iter().any(|filter| filter == spell_filter))
    }

    /// Check if a player can cast an additional spell this turn.
    pub fn can_cast_additional_spell_this_turn(&self, player: PlayerId) -> bool {
        self.can_cast_additional_spell_matching_this_turn(
            player,
            &crate::target::ObjectFilter::default(),
        )
    }

    /// Check if a player can cast an additional noncreature spell this turn.
    pub fn can_cast_additional_noncreature_spell_this_turn(&self, player: PlayerId) -> bool {
        self.can_cast_additional_spell_matching_this_turn(
            player,
            &crate::target::ObjectFilter::default().without_type(crate::types::CardType::Creature),
        )
    }

    /// Check if a player can cast an additional nonartifact spell this turn.
    pub fn can_cast_additional_nonartifact_spell_this_turn(&self, player: PlayerId) -> bool {
        self.can_cast_additional_spell_matching_this_turn(
            player,
            &crate::target::ObjectFilter::default().without_type(crate::types::CardType::Artifact),
        )
    }

    /// Check if a player can cast an additional non-Phyrexian spell this turn.
    pub fn can_cast_additional_nonphyrexian_spell_this_turn(&self, player: PlayerId) -> bool {
        self.can_cast_additional_spell_matching_this_turn(
            player,
            &crate::target::ObjectFilter::default()
                .without_subtype(crate::types::Subtype::Phyrexian),
        )
    }

    /// Check if a permanent can have counters placed on it.
    pub fn can_have_counters_placed(&self, permanent: ObjectId) -> bool {
        !self.cant_have_counters_placed.contains(&permanent)
    }

    /// Check if a permanent can have counters of this kind placed on it.
    pub fn can_have_counter_type_placed(
        &self,
        permanent: ObjectId,
        counter_type: crate::object::CounterType,
    ) -> bool {
        self.can_have_counters_placed(permanent)
            && !self
                .cant_have_counter_types_placed
                .contains(&(permanent, counter_type))
    }

    /// Check if counters of this kind can be removed from a permanent.
    pub fn can_have_counter_type_removed(
        &self,
        permanent: ObjectId,
        counter_type: crate::object::CounterType,
    ) -> bool {
        !self
            .cant_have_counter_types_removed
            .contains(&(permanent, counter_type))
    }

    /// Check if an object is untargetable by an independent rule prohibition.
    pub fn is_untargetable(&self, permanent: ObjectId) -> bool {
        self.cant_be_targeted.contains(&permanent)
    }

    pub fn can_target_object_from_source(
        &self,
        game: &GameState,
        object: ObjectId,
        source_id: ObjectId,
    ) -> bool {
        let Some(source) = game.object(source_id) else {
            return !self.is_untargetable(object);
        };

        self.can_target_object_from_subject(
            game,
            object,
            Some(crate::filter::ObjectSubject::Live(source)),
            source.zone != Zone::Stack,
            game.controller_of(source),
        )
    }

    pub(crate) fn can_target_object_from_subject(
        &self,
        game: &GameState,
        object: ObjectId,
        source: Option<crate::filter::ObjectSubject<'_>>,
        targeting_with_ability: bool,
        targeting_controller: PlayerId,
    ) -> bool {
        !self.is_untargetable(object)
            && !self.cant_be_targeted_from.iter().any(|restriction| {
                if restriction.object != object {
                    return false;
                }
                let filter_ctx = game.filter_context_for(
                    restriction.controller,
                    source.map(|source| source.object_id()),
                );
                targeting_source_matches_restriction(
                    &restriction.source_filter,
                    source,
                    &filter_ctx,
                    game,
                    targeting_with_ability,
                    targeting_controller,
                    false,
                )
            })
    }

    /// Whether `object` may be chosen for a target requirement with this
    /// filter, given "can't be the target of spells or abilities that can
    /// target only <scope>" restrictions (Wall of Shadows).
    pub fn can_target_object_for_requirement(
        &self,
        object: ObjectId,
        requirement: &crate::target::ObjectFilter,
    ) -> bool {
        !self
            .cant_be_targeted_by_limited_requirements
            .iter()
            .any(|restriction| {
                restriction.object == object
                    && target_requirement_limited_to_scope(
                        requirement,
                        &restriction.requirement_scope,
                    )
            })
    }

    /// Check if a player can be targeted.
    pub fn can_target_player(&self, player: PlayerId) -> bool {
        !self.cant_target_players.contains(&player)
    }

    /// Check if a player can be targeted by a specific source.
    pub fn can_target_player_from_source(
        &self,
        game: &GameState,
        player: PlayerId,
        source_id: ObjectId,
    ) -> bool {
        let Some(source) = game.object(source_id) else {
            return self.can_target_player(player);
        };

        self.can_target_player_from_subject(
            game,
            player,
            Some(crate::filter::ObjectSubject::Live(source)),
            game.controller_of(source),
        )
    }

    pub(crate) fn can_target_player_from_subject(
        &self,
        game: &GameState,
        player: PlayerId,
        source: Option<crate::filter::ObjectSubject<'_>>,
        targeting_controller: PlayerId,
    ) -> bool {
        if !self.can_target_player(player) {
            return false;
        }
        let matches_source = |restriction: &PlayerCantBeTargetedFrom| {
            restriction.player == player && {
                let filter_ctx = game.filter_context_for(
                    restriction.controller,
                    source.map(|source| source.object_id()),
                );
                source.map_or_else(
                    || restriction.source_filter == crate::target::ObjectFilter::default(),
                    |source| source.matches(&restriction.source_filter, &filter_ctx, game),
                )
            }
        };
        // Protection and independent prohibitions keep the source's actual
        // qualities/controller and cannot be bypassed by ignoring hexproof.
        if self.cant_target_players_from.iter().any(matches_source) {
            return false;
        }
        !game.are_opponents(targeting_controller, player)
            || self.ignores_target_ability_for_player(
                game,
                player,
                targeting_controller,
                crate::static_abilities::StaticAbilityId::Hexproof,
            )
            || !self.player_hexproof_from.iter().any(matches_source)
    }

    /// Check if a spell on the stack can be countered by effects.
    pub fn can_be_countered(&self, spell: ObjectId) -> bool {
        !self.cant_be_countered.contains(&spell)
    }

    /// Check if a permanent can transform.
    pub fn can_transform(&self, permanent: ObjectId) -> bool {
        !self.cant_transform.contains(&permanent)
    }

    /// Check if a permanent can phase out.
    pub fn can_phase_out(&self, permanent: ObjectId) -> bool {
        !self.cant_phase_out.contains(&permanent)
    }

    /// Check if a permanent can phase in.
    pub fn can_phase_in(&self, permanent: ObjectId) -> bool {
        !self.cant_phase_in.contains(&permanent)
    }

    /// Add a player to the "can't gain life" set.
    pub fn add_cant_gain_life(&mut self, player: PlayerId) {
        self.cant_gain_life.insert(player);
    }

    /// Add a creature to the "can't attack" set.
    pub fn add_cant_attack(&mut self, creature: ObjectId) {
        self.cant_attack.insert(creature);
    }

    /// Add defender-specific attack prohibitions for a creature.
    pub fn add_cant_attack_defenders<I>(&mut self, creature: ObjectId, defenders: I)
    where
        I: IntoIterator<Item = PlayerId>,
    {
        self.cant_attack_defenders
            .entry(creature)
            .or_default()
            .extend(defenders);
    }

    /// Add player-only attack prohibitions for a creature; the players'
    /// planeswalkers and battles stay attackable.
    pub fn add_cant_attack_players<I>(&mut self, creature: ObjectId, players: I)
    where
        I: IntoIterator<Item = PlayerId>,
    {
        self.cant_attack_players
            .entry(creature)
            .or_default()
            .extend(players);
    }

    /// Add a creature to the "can't attack alone" set.
    pub fn add_cant_attack_alone(&mut self, creature: ObjectId) {
        self.cant_attack_alone.insert(creature);
    }

    /// Add a creature to the "can't block" set.
    pub fn add_cant_block(&mut self, creature: ObjectId) {
        self.cant_block.insert(creature);
    }

    /// Add a creature to the "can't block alone" set.
    pub fn add_cant_block_alone(&mut self, creature: ObjectId) {
        self.cant_block_alone.insert(creature);
    }

    /// Add a permanent to the "can't untap" set.
    pub fn add_cant_untap(&mut self, permanent: ObjectId) {
        self.cant_untap.insert(permanent);
    }

    /// Add a creature to the "can't be blocked" set.
    pub fn add_cant_be_blocked(&mut self, creature: ObjectId) {
        self.cant_be_blocked.insert(creature);
    }

    /// Set that damage can't be prevented.
    pub fn set_damage_cant_be_prevented(&mut self, value: bool) {
        self.damage_cant_be_prevented = value;
    }

    /// Add a player to the "can't lose game" set.
    pub fn add_cant_lose_game(&mut self, player: PlayerId) {
        self.cant_lose_game.insert(player);
    }

    /// Add a player to the "life total can't change" set.
    pub fn add_life_total_cant_change(&mut self, player: PlayerId) {
        self.life_total_cant_change.insert(player);
    }
}

// =============================================================================
// "Spend Mana As Though Any Color" Tracking
// =============================================================================
//
// These effects allow mana to be spent as though it were any color.
// They are not replacement effects and must be consulted during mana payment.
//
// Examples:
// - "Players may spend mana as though it were mana of any color." (Mycosynth Lattice)
// - "You may spend mana as though it were mana of any color to pay activation costs
//    of ~'s abilities." (Manascape Refractor)

#[derive(Debug, Clone, Default)]
pub struct ManaSpendEffectTracker {
    /// Active permissions that let a player spend mana as though it were mana
    /// of any color.
    pub permissions: Vec<ActiveManaSpendPermission>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ActiveManaSpendPermission {
    pub permission: crate::effect::ManaSpendPermission,
    /// A tagged play producer's exact grant occurrences. None is an
    /// independently authored mana-spending rule, not inferred linkage.
    pub play_permission_identities: Option<Vec<crate::grant_registry::GrantPermissionIdentity>>,
    pub controller: PlayerId,
    pub source: ManaSpendPermissionSource,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ManaSpendPermissionSource {
    StaticAbility,
    /// A static ability whose scope names objects linked to its source
    /// ("cards exiled with this creature", Ian Malcolm, Chaotician).
    StaticAbilityOf {
        source_id: ObjectId,
    },
    Effect {
        source_id: ObjectId,
        expires_end_of_turn: u32,
    },
    /// An explicit end-of-turn instruction ends during cleanup, before a
    /// possible cleanup priority window. Legacy turn-bounded permissions may
    /// intentionally continue until the next turn starts.
    UntilEndOfTurnEffect {
        source_id: ObjectId,
        turn: u32,
    },
}

impl ManaSpendEffectTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.permissions.clear();
    }

    pub fn retain_effect_permissions(&mut self, current_turn: u32) {
        self.permissions.retain(|permission| {
            matches!(
                permission.source,
                ManaSpendPermissionSource::Effect {
                    expires_end_of_turn,
                    ..
                } if current_turn <= expires_end_of_turn
            ) || matches!(permission.source,
                ManaSpendPermissionSource::UntilEndOfTurnEffect { turn, .. } if current_turn <= turn)
        });
    }

    pub fn cleanup_expired(&mut self, current_turn: u32) {
        self.permissions
            .retain(|permission| match permission.source {
                ManaSpendPermissionSource::StaticAbility
                | ManaSpendPermissionSource::StaticAbilityOf { .. } => true,
                ManaSpendPermissionSource::Effect {
                    expires_end_of_turn,
                    ..
                } => current_turn <= expires_end_of_turn,
                ManaSpendPermissionSource::UntilEndOfTurnEffect { turn, .. } => current_turn < turn,
            });
    }
}

impl ActiveManaSpendPermission {
    pub fn allows(&self, game: &GameState, payer: PlayerId, source: Option<ObjectId>) -> bool {
        self.allows_for_reason(game, payer, source, None)
    }

    /// [`Self::allows`] for a payment whose reason is known, so ability-kind
    /// scopes can match the activated ability being paid for.
    pub fn allows_for_reason(
        &self,
        game: &GameState,
        payer: PlayerId,
        source: Option<ObjectId>,
        reason: Option<crate::costs::PaymentReason>,
    ) -> bool {
        if self.permission.mana_source_filter.is_some() {
            return false;
        }
        self.allows_scope(game, payer, source, reason)
    }

    pub fn allows_for_mana_source(
        &self,
        game: &GameState,
        payer: PlayerId,
        payment_source: Option<ObjectId>,
        mana_source: ObjectId,
    ) -> bool {
        if !self.allows_scope(game, payer, payment_source, None) {
            return false;
        }

        let Some(filter) = &self.permission.mana_source_filter else {
            return true;
        };
        let Some(source_obj) = game.object(mana_source) else {
            return false;
        };
        let filter_ctx = game.filter_context_for(self.controller, Some(mana_source));
        filter.matches(source_obj, &filter_ctx, game)
    }

    pub fn allows_with_source_filtered_mana(
        &self,
        game: &GameState,
        payer: PlayerId,
        payment_source: Option<ObjectId>,
    ) -> bool {
        self.permission.mana_source_filter.is_some()
            && self.allows_scope(game, payer, payment_source, None)
    }

    fn allows_scope(
        &self,
        game: &GameState,
        payer: PlayerId,
        source: Option<ObjectId>,
        reason: Option<crate::costs::PaymentReason>,
    ) -> bool {
        if matches!(
            self.source,
            ManaSpendPermissionSource::Effect {
                expires_end_of_turn,
                ..
            } if game.turn.turn_number > expires_end_of_turn
        ) || matches!(self.source,
            ManaSpendPermissionSource::UntilEndOfTurnEffect { turn, .. } if game.turn.turn_number > turn)
        {
            return false;
        }

        let combat = game.combat.as_ref();
        if !crate::game_loop::player_matches_filter_with_combat(
            payer,
            &self.permission.player,
            game,
            self.controller,
            combat,
        ) {
            return false;
        }

        match &self.permission.scope {
            crate::effect::ManaSpendScope::AllCosts => true,
            crate::effect::ManaSpendScope::ActivationCostsOf(filter) => {
                let Some(source_id) = source else {
                    return false;
                };
                let Some(source_obj) = game.object(source_id) else {
                    return false;
                };
                let filter_ctx = game.filter_context_for(self.controller, Some(source_id));
                filter.matches(source_obj, &filter_ctx, game)
            }
            // The paid ability's kind is known only from the payment reason;
            // payments without one (spells, effects, special actions) never
            // match an ability-kind scope.
            crate::effect::ManaSpendScope::ActivationCostsOfAbilityKind { filter, kind } => {
                let kind_matches = match (kind, reason) {
                    (
                        ironsmith_core::ActivatedAbilityKindSelector::Keyword(expected),
                        Some(crate::costs::PaymentReason::ActivateAbilityWithKeyword {
                            keyword, ..
                        }),
                    ) => *expected == keyword,
                    (
                        ironsmith_core::ActivatedAbilityKindSelector::Loyalty,
                        Some(crate::costs::PaymentReason::ActivateLoyaltyAbility),
                    ) => true,
                    _ => false,
                };
                if !kind_matches {
                    return false;
                }
                let Some(source_id) = source else {
                    return false;
                };
                let Some(source_obj) = game.object(source_id) else {
                    return false;
                };
                let filter_ctx = game.filter_context_for(self.controller, Some(source_id));
                filter.matches(source_obj, &filter_ctx, game)
            }
            crate::effect::ManaSpendScope::CastingSpellsWithStableIds(stable_ids) => {
                let Some(source_id) = source else {
                    return false;
                };
                let Some(source_obj) = game.object(source_id) else {
                    return false;
                };
                if !stable_ids.contains(&source_obj.stable_id) {
                    return false;
                }
                source_obj.zone == Zone::Exile
                    || (source_obj.zone == Zone::Stack
                        && game
                            .cast_origin_snapshot(source_id)
                            .is_some_and(|snapshot| snapshot.zone == Zone::Exile))
            }
            crate::effect::ManaSpendScope::OneSpellCast => {
                // Only spell casts qualify: the card being cast (still in its
                // origin zone during a prospective payment) or the spell on
                // the stack; permanents' activations never do.
                let Some(source_id) = source else {
                    return false;
                };
                let Some(source_obj) = game.object(source_id) else {
                    return false;
                };
                payer == self.controller && source_obj.zone != Zone::Battlefield
            }
            crate::effect::ManaSpendScope::CastingSpellsMatching(filter) => {
                let Some(source_id) = source else {
                    return false;
                };
                let Some(source_obj) = game.object(source_id) else {
                    return false;
                };
                let mut filter_ctx = game.filter_context_for(self.controller, Some(source_id));
                // "cards exiled with this creature" names the permission's
                // own source's linked exile, not the spell being paid for.
                let permission_source = match self.source {
                    ManaSpendPermissionSource::StaticAbilityOf { source_id }
                    | ManaSpendPermissionSource::Effect { source_id, .. }
                    | ManaSpendPermissionSource::UntilEndOfTurnEffect { source_id, .. } => {
                        Some(source_id)
                    }
                    ManaSpendPermissionSource::StaticAbility => None,
                };
                if let Some(permission_source) = permission_source {
                    let source_exiled = game
                        .get_exiled_with_source_links(permission_source)
                        .iter()
                        .filter_map(|id| game.object(*id))
                        .map(|object| ObjectSnapshot::from_object(object, game))
                        .collect::<Vec<_>>();
                    // Casting moves the card to the stack before payment
                    // (CR 601.2a), which ends its exile link. A spell cast
                    // from exile through this same source's permission was
                    // one of the cards exiled with it, so its origin snapshot
                    // still counts during payment (CR 601.2h).
                    let mut source_exiled = source_exiled;
                    if source_obj.zone == Zone::Stack
                        && source_obj
                            .cast_play_from_constraints
                            .as_deref()
                            .is_some_and(|(granting, zone, _)| {
                                *granting == permission_source && *zone == Zone::Exile
                            })
                        && let Some(origin) = game
                            .cast_origin_snapshot(source_id)
                            .filter(|snapshot| snapshot.zone == Zone::Exile)
                    {
                        source_exiled.push(origin.clone());
                    }
                    if !source_exiled.is_empty() {
                        filter_ctx
                            .tagged_objects
                            .entry(crate::tag::TagKey::from(crate::tag::SOURCE_EXILED_TAG))
                            .or_default()
                            .extend(source_exiled);
                    }
                }
                filter.matches(source_obj, &filter_ctx, game)
                    || (source_obj.zone == Zone::Stack
                        && game
                            .cast_origin_snapshot(source_id)
                            .is_some_and(|snapshot| {
                                filter.matches_snapshot(snapshot, &filter_ctx, game)
                            }))
            }
        }
    }
}

/// Game phases.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Phase {
    Beginning,
    FirstMain,
    Combat,
    NextMain,
    Ending,
}

impl Phase {
    pub fn name(self) -> &'static str {
        match self {
            Phase::Beginning => "beginning phase",
            Phase::FirstMain => "first main phase",
            Phase::Combat => "combat phase",
            Phase::NextMain => "second main phase",
            Phase::Ending => "ending phase",
        }
    }
}

impl std::fmt::Display for Phase {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

/// Steps within phases.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Step {
    // Beginning phase
    Untap,
    Upkeep,
    Draw,
    // Combat phase
    BeginCombat,
    DeclareAttackers,
    DeclareBlockers,
    CombatDamage,
    EndCombat,
    // Ending phase
    End,
    Cleanup,
}

impl Step {
    /// Phase that normally contains this step (CR 500.10).
    pub const fn containing_phase(self) -> Phase {
        match self {
            Step::Untap | Step::Upkeep | Step::Draw => Phase::Beginning,
            Step::BeginCombat
            | Step::DeclareAttackers
            | Step::DeclareBlockers
            | Step::CombatDamage
            | Step::EndCombat => Phase::Combat,
            Step::End | Step::Cleanup => Phase::Ending,
        }
    }
}

/// Boundary at which an additional step is created.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddedStepPlacement {
    BeforeStep(Step),
    AfterStep(Step),
    AfterPhase(Phase),
}

/// One additional step tied to the turn in which it was created.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AddedStep {
    pub step: Step,
    pub placement: AddedStepPlacement,
    pub turn_number: u32,
    pub creation_order: u64,
}

/// A step selected for execution, including its containing phase.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScheduledStep {
    pub phase: Phase,
    pub step: Step,
    /// CR 500.10 phase synthesized with only this step.
    pub isolated_phase: bool,
}

/// Typed continuation after an additional-step group finishes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnScheduleDestination {
    Step(Step),
    CombatDamageFirstStrike,
    CombatDamageRegular,
    Phase(Phase),
    ResumePhaseSchedule,
    Complete,
}

impl Step {
    pub fn name(self) -> &'static str {
        match self {
            Step::Untap => "untap step",
            Step::Upkeep => "upkeep step",
            Step::Draw => "draw step",
            Step::BeginCombat => "begin combat step",
            Step::DeclareAttackers => "declare attackers step",
            Step::DeclareBlockers => "declare blockers step",
            Step::CombatDamage => "combat damage step",
            Step::EndCombat => "end combat step",
            Step::End => "end step",
            Step::Cleanup => "cleanup step",
        }
    }
}

impl std::fmt::Display for Step {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

/// Turn state tracking.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TurnState {
    pub active_player: PlayerId,
    pub priority_player: Option<PlayerId>,
    pub turn_number: u32,
    pub phase: Phase,
    pub step: Option<Step>,
}

impl TurnState {
    pub fn new(active_player: PlayerId) -> Self {
        Self {
            active_player,
            priority_player: Some(active_player),
            turn_number: 1,
            phase: Phase::Beginning,
            step: Some(Step::Untap),
        }
    }
}

pub use ironsmith_core::{PlayerControlDuration, PlayerControlStart};

/// An effect that lets a player choose attackers and/or blockers this turn.
#[derive(Debug, Clone)]
pub struct CombatChoiceControlEffect {
    pub controller: PlayerId,
    pub choose_attackers: bool,
    pub choose_blockers: bool,
    pub expires_on_turn: u32,
    pub timestamp: u64,
}

/// An effect that causes one player to control another player's decisions.
#[derive(Debug, Clone)]
pub struct PlayerControlEffect {
    pub controller: PlayerId,
    pub target: PlayerId,
    pub start: PlayerControlStart,
    pub duration: PlayerControlDuration,
    pub source: Option<StableId>,
    pub timestamp: u64,
    pub active: bool,
    pub expires_on_turn: Option<u32>,
}

/// A currently resolving scope that causes one player to control another
/// player's decisions.
#[derive(Debug, Clone)]
pub struct ScopedPlayerControlEffect {
    pub controller: PlayerId,
    pub target: PlayerId,
    pub source: Option<StableId>,
    pub timestamp: u64,
}

/// A target for spells or abilities.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(
    feature = "serialization",
    derive(serde::Serialize, serde::Deserialize)
)]
pub enum Target {
    Object(ObjectId),
    Player(PlayerId),
}

/// A chosen target requirement bound to a range within the flattened target list.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(
    feature = "serialization",
    derive(serde::Serialize, serde::Deserialize)
)]
#[cfg_attr(feature = "serialization", serde(deny_unknown_fields))]
pub struct TargetAssignment {
    pub spec: ChooseSpec,
    pub range: Range<usize>,
}

/// A division announced for one target requirement while a spell or ability is proposed.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(
    feature = "serialization",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct TargetDistribution {
    pub spec: ChooseSpec,
    /// Range of target slots whose announced amounts this division follows.
    pub range: Range<usize>,
    pub allocations: Vec<(Target, u32)>,
}

/// First reserved [`StackEntry::ability_id`]. Far above any real object id
/// and below JavaScript's safe-integer limit, since ids cross the wasm
/// boundary as numbers.
pub const STACK_ABILITY_ID_BASE: u64 = 1 << 52;

/// CR 704.6c: 21 combat damage from one commander makes a player lose.
pub const DEFAULT_COMMANDER_DAMAGE_LOSS_THRESHOLD: u32 = 21;

/// An entry on the stack.
#[derive(Debug, Clone)]
pub struct StackEntry {
    pub object_id: ObjectId,
    /// The identity a spell or ability names to target this ability.
    ///
    /// An ability on the stack uses its source's `object_id`, so two
    /// abilities from one permanent (or a storm trigger and its spell) would
    /// otherwise be the same target. Each ability put on the stack is given
    /// its own reserved id (never a real object) so a player can choose
    /// exactly which one to counter, copy or redirect (CR 113.1a, 701.6a).
    pub ability_id: Option<ObjectId>,
    /// Attack destination selected by this activation's Ninjutsu cost.
    pub ninjutsu_attack_target: Option<crate::combat_state::AttackTarget>,
    pub controller: PlayerId,
    pub provenance: ProvNodeId,
    pub targets: Vec<Target>,
    pub target_assignments: Vec<TargetAssignment>,
    /// Divisions announced after targets are chosen (CR 601.2d / 602.2b).
    pub target_distributions: Vec<TargetDistribution>,
    /// Participant references captured by an enclosing iterated instruction.
    pub iteration: crate::effects::IterationContext,
    pub x_value: Option<u32>,
    /// For activated abilities, whether the activation cost contained X.
    pub activation_cost_has_x: bool,
    /// For activated abilities, whether the activation cost contained {T}.
    pub activation_cost_has_tap: bool,
    /// Mana actually spent to activate this ability, color-by-color.
    pub mana_spent_on_activation: crate::player::ManaPool,
    pub activation_mana_budget: ironsmith_core::mana::ManaPaymentBudget,
    /// For triggered/activated abilities, the effects to execute.
    /// For spells, this is None and effects come from the spell itself.
    pub ability_effects: Option<crate::resolution::ResolutionProgram>,
    pub linked_exile_owner: Option<crate::linked_exile::LinkedExileOwner>,
    pub source_number_owner: Option<crate::linked_exile::LinkedExileOwner>,
    /// Spending restrictions for mana produced while resolving this stack entry.
    pub mana_usage_restrictions: Vec<crate::ability::ManaUsageRestriction>,
    /// Chosen creature type snapshot for restricted mana produced by this entry.
    pub mana_source_chosen_creature_type: Option<crate::types::Subtype>,
    /// Whether this is an ability (triggered or activated) vs a spell.
    pub is_ability: bool,
    /// The casting method used (normal or alternative like flashback).
    pub casting_method: CastingMethod,
    /// Which optional costs were paid (kicker, buyback, etc.).
    pub optional_costs_paid: OptionalCostsPaid,
    /// The defending player for combat-related triggers.
    pub defending_player: Option<PlayerId>,
    pub defending_player_reference: Option<crate::combat_state::DefendingPlayerReference>,
    /// The chosen player linked to this source at the time the stack entry was created.
    pub chosen_player: Option<PlayerId>,
    /// If this is a chapter ability, the source object's ID.
    ///
    /// Saga state-based actions use this to delay sacrifice while a chapter
    /// ability from that Saga is still on the stack.
    pub chapter_ability_source: Option<ObjectId>,
    /// If this is a battle's intrinsic defeat ability, the source battle's ID.
    ///
    /// Battle SBAs use this to keep a zero-defense battle on the battlefield
    /// while its intrinsic ability is pending on the stack.
    pub battle_defeat_source: Option<ObjectId>,
    /// The stable instance ID of the source (persists across zone changes).
    /// Used to track the source even after it leaves the battlefield.
    pub source_stable_id: Option<StableId>,
    /// Last known snapshot of the source at the time this stack entry was created.
    /// Used for source-dependent checks when the source object no longer exists.
    pub source_snapshot: Option<crate::snapshot::ObjectSnapshot>,
    /// The name of the source card/permanent for display purposes.
    /// Captured at the time the ability is put on the stack.
    pub source_name: Option<String>,
    /// The event that triggered this ability (for triggered abilities).
    /// Contains information about what caused the trigger (e.g., which object entered the battlefield).
    pub triggering_event: Option<crate::triggers::TriggerEvent>,
    /// Numeric value computed by the trigger matcher for resolving "that many".
    pub event_value_amount: Option<i32>,
    /// Structural identity of the triggered ability represented by this stack entry.
    pub trigger_identity: Option<TriggerIdentity>,
    /// Index of the activated ability represented by this stack entry.
    pub ability_index: Option<usize>,
    /// Exact admitted acquisition; copies retain it and never count as activations.
    pub activation_origin: Option<crate::continuous::AbilityOrigin>,
    pub activation_definition: Option<ironsmith_core::LinkedExileDefinition>,
    /// Intervening-if condition that must be true at resolution time (for triggered abilities).
    /// If this condition is false when the ability would resolve, the ability does nothing.
    pub intervening_if: Option<crate::ConditionExpr>,
    /// Pre-chosen modes for modal spells (chosen during casting per rule 601.2b).
    /// If Some, resolution should use these instead of prompting.
    pub chosen_modes: Option<Vec<usize>>,
    /// Stable identities of the cards revealed to splice text onto this spell.
    pub spliced_cards: Vec<StableId>,
    /// Permanents that contributed keyword-ability alternative payments to this spell cast.
    pub keyword_payment_contributions: Vec<KeywordPaymentContribution>,
    /// Creatures that crewed this object this turn, captured when the entry was created.
    ///
    /// Used to populate runtime tags for filters like "each creature that crewed it this turn".
    pub crew_contributors: Vec<ObjectId>,

    /// Creatures that saddled this object this turn, captured when the entry was created.
    ///
    /// Used to populate runtime tags for filters like "each creature that saddled it this turn".
    pub saddle_contributors: Vec<ObjectId>,
    /// Tagged object snapshots preserved from cost payment and targeting flows.
    ///
    /// This supports resolution-time references like `sacrifice_cost_0`.
    pub tagged_objects:
        std::collections::HashMap<crate::tag::TagKey, Vec<crate::snapshot::ObjectSnapshot>>,
    /// Player references inherited by a reflexive trigger from its parent.
    pub tagged_players: HashMap<crate::tag::TagKey, Vec<PlayerId>>,
    /// Outcomes preserved from cost effects labeled with `WithIdEffect`.
    pub effect_outcomes:
        std::collections::HashMap<crate::effect::EffectId, crate::effect::EffectOutcome>,
}

/// A mana ability granted to a player until end of turn.
///
/// This models effects like Channel that temporarily give a player a mana ability
/// not tied to any permanent.
#[derive(Debug, Clone)]
pub struct GrantedManaAbility {
    pub controller: PlayerId,
    pub ability: crate::ability::ActivatedAbility,
    pub expires_end_of_turn: u32,
    /// The command-zone object that carries the ability so it can be
    /// activated like any other mana source; removed when the grant expires.
    pub carrier: Option<ObjectId>,
}

impl StackEntry {
    /// The id spells and abilities use to target this stack object.
    pub fn target_id(&self) -> ObjectId {
        self.ability_id.unwrap_or(self.object_id)
    }

    pub fn new(object_id: ObjectId, controller: PlayerId) -> Self {
        Self {
            object_id,
            ability_id: None,
            ninjutsu_attack_target: None,
            controller,
            provenance: ProvNodeId::default(),
            targets: Vec::new(),
            target_assignments: Vec::new(),
            target_distributions: Vec::new(),
            x_value: None,
            iteration: Default::default(),
            activation_cost_has_x: false,
            activation_cost_has_tap: false,
            mana_spent_on_activation: crate::player::ManaPool::default(),
            activation_mana_budget: Default::default(),
            ability_effects: None,
            linked_exile_owner: None,
            source_number_owner: None,
            mana_usage_restrictions: Vec::new(),
            mana_source_chosen_creature_type: None,
            is_ability: false,
            casting_method: CastingMethod::Normal,
            optional_costs_paid: OptionalCostsPaid::default(),
            defending_player: None,
            defending_player_reference: None,
            chosen_player: None,
            chapter_ability_source: None,
            battle_defeat_source: None,
            source_stable_id: None,
            source_snapshot: None,
            source_name: None,
            triggering_event: None,
            event_value_amount: None,
            trigger_identity: None,
            ability_index: None,
            activation_origin: None,
            activation_definition: None,
            intervening_if: None,
            chosen_modes: None,
            spliced_cards: Vec::new(),
            keyword_payment_contributions: Vec::new(),
            crew_contributors: Vec::new(),
            saddle_contributors: Vec::new(),
            tagged_objects: std::collections::HashMap::new(),
            tagged_players: std::collections::HashMap::new(),
            effect_outcomes: std::collections::HashMap::new(),
        }
    }

    /// Create a stack entry for a triggered or activated ability.
    pub fn ability(
        source_id: ObjectId,
        controller: PlayerId,
        effects: impl Into<crate::resolution::ResolutionProgram>,
    ) -> Self {
        Self {
            object_id: source_id,
            ability_id: None,
            ninjutsu_attack_target: None,
            controller,
            provenance: ProvNodeId::default(),
            targets: Vec::new(),
            target_assignments: Vec::new(),
            target_distributions: Vec::new(),
            x_value: None,
            iteration: Default::default(),
            activation_cost_has_x: false,
            activation_cost_has_tap: false,
            mana_spent_on_activation: crate::player::ManaPool::default(),
            activation_mana_budget: Default::default(),
            ability_effects: Some(effects.into()),
            linked_exile_owner: None,
            source_number_owner: None,
            mana_usage_restrictions: Vec::new(),
            mana_source_chosen_creature_type: None,
            is_ability: true,
            casting_method: CastingMethod::Normal,
            optional_costs_paid: OptionalCostsPaid::default(),
            defending_player: None,
            defending_player_reference: None,
            chosen_player: None,
            chapter_ability_source: None,
            battle_defeat_source: None,
            source_stable_id: None,
            source_snapshot: None,
            source_name: None,
            triggering_event: None,
            event_value_amount: None,
            trigger_identity: None,
            ability_index: None,
            activation_origin: None,
            activation_definition: None,
            intervening_if: None,
            chosen_modes: None,
            spliced_cards: Vec::new(),
            keyword_payment_contributions: Vec::new(),
            crew_contributors: Vec::new(),
            saddle_contributors: Vec::new(),
            tagged_objects: std::collections::HashMap::new(),
            tagged_players: std::collections::HashMap::new(),
            effect_outcomes: std::collections::HashMap::new(),
        }
    }

    /// Mark this as a chapter ability from the given source.
    pub fn with_chapter_ability_source(mut self, source_id: ObjectId) -> Self {
        self.chapter_ability_source = Some(source_id);
        self
    }

    pub fn with_battle_defeat_source(mut self, source_id: ObjectId) -> Self {
        self.battle_defeat_source = Some(source_id);
        self
    }

    pub fn with_spliced_cards(mut self, spliced_cards: Vec<StableId>) -> Self {
        self.spliced_cards = spliced_cards;
        self
    }

    pub fn with_targets(mut self, targets: Vec<Target>) -> Self {
        self.targets = targets;
        self
    }

    pub fn with_target_assignments(mut self, target_assignments: Vec<TargetAssignment>) -> Self {
        self.target_assignments = target_assignments;
        self
    }

    pub fn with_target_distributions(
        mut self,
        target_distributions: Vec<TargetDistribution>,
    ) -> Self {
        self.target_distributions = target_distributions;
        self
    }

    /// Carry announced divisions along with target-slot changes.
    ///
    /// Rule 115.7f permits new targets but forbids changing the original
    /// division, so amounts remain attached to their corresponding slots.
    pub fn remap_target_distributions(&mut self, old_targets: &[Target]) -> bool {
        let mut remapped = self.target_distributions.clone();
        for distribution in &mut remapped {
            let Some(old_slice) = old_targets.get(distribution.range.clone()) else {
                return false;
            };
            let Some(new_slice) = self.targets.get(distribution.range.clone()) else {
                return false;
            };
            if old_slice.len() != distribution.allocations.len()
                || new_slice.len() != distribution.allocations.len()
                || distribution
                    .allocations
                    .iter()
                    .zip(old_slice)
                    .any(|((announced_target, _), old_target)| announced_target != old_target)
            {
                return false;
            }
            for ((announced_target, _), new_target) in
                distribution.allocations.iter_mut().zip(new_slice)
            {
                *announced_target = *new_target;
            }
        }
        self.target_distributions = remapped;
        true
    }

    pub fn with_provenance(mut self, provenance: ProvNodeId) -> Self {
        self.provenance = provenance;
        self
    }

    pub fn with_x(mut self, x: u32) -> Self {
        self.x_value = Some(x);
        self
    }

    pub fn with_activation_cost_has_x(mut self, has_x: bool) -> Self {
        self.activation_cost_has_x = has_x;
        self
    }

    pub fn with_activation_cost_has_tap(mut self, has_tap: bool) -> Self {
        self.activation_cost_has_tap = has_tap;
        self
    }

    pub fn with_mana_spent_on_activation(mut self, mana_spent: crate::player::ManaPool) -> Self {
        self.mana_spent_on_activation = mana_spent;
        self
    }

    pub fn with_casting_method(mut self, method: CastingMethod) -> Self {
        self.casting_method = method;
        self
    }

    pub fn with_optional_costs_paid(mut self, paid: OptionalCostsPaid) -> Self {
        self.optional_costs_paid = paid;
        self
    }

    pub fn with_defending_player(mut self, player: PlayerId) -> Self {
        self.defending_player = Some(player);
        self
    }

    pub fn with_chosen_player(mut self, player: Option<PlayerId>) -> Self {
        self.chosen_player = player;
        self
    }

    /// Set the source instance ID (stable identifier across zone changes).
    pub fn with_source_stable_id(mut self, stable_id: StableId) -> Self {
        self.source_stable_id = Some(stable_id);
        self
    }

    /// Set the source snapshot for source-LKI lookups during resolution.
    pub fn with_source_snapshot(mut self, snapshot: crate::snapshot::ObjectSnapshot) -> Self {
        self.source_snapshot = Some(snapshot);
        self
    }

    pub fn with_mana_usage_restrictions(
        mut self,
        restrictions: Vec<crate::ability::ManaUsageRestriction>,
        source_chosen_creature_type: Option<crate::types::Subtype>,
    ) -> Self {
        self.mana_usage_restrictions = restrictions;
        self.mana_source_chosen_creature_type = source_chosen_creature_type;
        self
    }

    /// Set the source name for display purposes.
    pub fn with_source_name(mut self, name: String) -> Self {
        self.source_name = Some(name);
        self
    }

    /// Set both source instance ID and name from a source object.
    pub fn with_source_info(mut self, stable_id: StableId, name: String) -> Self {
        self.source_stable_id = Some(stable_id);
        self.source_name = Some(name);
        self
    }

    /// Set the triggering event for this triggered ability.
    pub fn with_triggering_event(mut self, event: crate::triggers::TriggerEvent) -> Self {
        self.triggering_event = Some(event);
        self
    }

    /// Set a numeric value computed by the trigger matcher for grouped events.
    pub fn with_event_value_amount(mut self, amount: i32) -> Self {
        self.event_value_amount = Some(amount);
        self
    }

    /// Set the structural trigger identity for this triggered ability stack entry.
    pub fn with_trigger_identity(mut self, trigger_identity: TriggerIdentity) -> Self {
        self.trigger_identity = Some(trigger_identity);
        self
    }

    /// Retain the exact acquisition admitted by the activation owner.
    pub fn with_activation_origin(
        mut self,
        origin: Option<crate::continuous::AbilityOrigin>,
    ) -> Self {
        self.activation_origin = origin;
        self
    }

    pub fn with_activation_definition(
        mut self,
        definition: Option<ironsmith_core::LinkedExileDefinition>,
    ) -> Self {
        self.activation_definition = definition;
        self
    }

    /// Legacy ordinal used for selection and existing resolution-count readers.
    pub fn with_ability_index(mut self, ability_index: usize) -> Self {
        self.ability_index = Some(ability_index);
        self
    }

    /// Set the intervening-if condition that must be true at resolution time.
    pub fn with_intervening_if(mut self, condition: crate::ConditionExpr) -> Self {
        self.intervening_if = Some(condition);
        self
    }

    /// Set pre-chosen modes for modal spells (per MTG rule 601.2b).
    pub fn with_chosen_modes(mut self, modes: Option<Vec<usize>>) -> Self {
        self.chosen_modes = modes;
        self
    }

    /// Set keyword-ability payment contributors for this stack entry.
    pub fn with_keyword_payment_contributions(
        mut self,
        contributions: Vec<KeywordPaymentContribution>,
    ) -> Self {
        self.keyword_payment_contributions = contributions;
        self
    }

    /// Carry tagged object snapshots into stack resolution context.
    pub fn with_tagged_objects(
        mut self,
        tagged: std::collections::HashMap<crate::tag::TagKey, Vec<crate::snapshot::ObjectSnapshot>>,
    ) -> Self {
        self.tagged_objects = tagged;
        self
    }

    pub fn with_effect_outcomes(
        mut self,
        outcomes: std::collections::HashMap<crate::effect::EffectId, crate::effect::EffectOutcome>,
    ) -> Self {
        self.effect_outcomes = outcomes;
        self
    }
}

/// Complete game state.
#[derive(Debug, Clone)]
pub struct GameState {
    // Host-provided fallback for named cards outside this game's registered pool.
    conjure_loader: Option<fn(&str) -> Result<Vec<crate::cards::CardDefinition>, String>>,
    /// Monotonic, game-local vocabulary from admitted card definitions.
    custom_subtypes: crate::cow::CowArc<Vec<Subtype>>,
    named_ability_counter_programs: crate::cow::CowArc<std::collections::BTreeMap<crate::object::CounterType, Vec<crate::ability::Ability>>>,
    pub(crate) object_groups: crate::cow::CowArc<crate::object_groups::ObjectGroupStore>,
    // Players
    pub players: crate::incremental::TrackedValue<Vec<Player>>,

    // Objects and denormalized zone indexes
    // Read-only checkpoints share zone order, journals and indexes together.
    // The first write forks the persistent containers, not their contents.
    object_store: crate::cow::CowArc<ObjectStore>,

    // The stack
    pub stack: crate::incremental::TrackedValue<Vec<StackEntry>>,

    // Turn tracking
    pub turn: TurnState,
    pub turn_store: crate::incremental::TrackedValue<TurnStore>,
    pub effect_store: EffectStore,
    /// Present only when the Planechase casual variant is active.
    pub planechase: Option<PlanechaseState>,
    /// Present only when the Vanguard casual variant is active.
    pub vanguard: Option<VanguardState>,
    /// Present only when an Archenemy variant is active.
    pub archenemy: Option<ArchenemyState>,
    /// Present when one or more players brought an Attraction deck.
    pub attractions: Option<AttractionState>,
    /// Present only when a Conspiracy Draft game is active.
    pub conspiracy: Option<ConspiracyState>,
    // Most games have none of the optional multiplayer profiles. Keep
    // their data outside the hot path for game and rollback snapshots.
    /// Present only when the CR 806 Free-for-All profile is active.
    free_for_all: Option<Box<FreeForAllState>>,
    /// Present only when the CR 807 Grand Melee profile is active.
    grand_melee: Option<Box<GrandMeleeState>>,
    /// Present only when the CR 809 Emperor profile is active.
    emperor: Option<Box<EmperorState>>,
    /// Present only when the CR 808 Team vs. Team profile is active.
    team_vs_team: Option<Box<TeamVsTeamState>>,
    /// Present only when the CR 810 Two-Headed Giant profile is active.
    two_headed_giant: Option<Box<TwoHeadedGiantState>>,
    /// Present only when the CR 811 Alternating Teams profile is active.
    alternating_teams: Option<Box<AlternatingTeamsState>>,
    /// Present only when the CR 801 limited-range option is active.
    range_of_influence: Option<Box<LimitedRangeOfInfluenceState>>,
    /// Present only when a CR 803 attack-left or attack-right option is active.
    attack_direction: Option<AttackDirection>,
    /// Whether the CR 802 attack multiple players option is active. On by
    /// default (every app format uses it); with it off, a multiplayer game's
    /// active player chooses one defending opponent (CR 703.4h / 506.2a).
    attack_multiple_players: bool,
    /// CR 506.2a / 507.1 defending player chosen at the beginning of combat,
    /// keyed by (turn number, combat phase ordinal) so it lapses on its own.
    chosen_defending_player: Option<(u32, u32, PlayerId)>,
    /// CR 732.3: (turn, game-state fingerprint, activating player, source,
    /// ability index) for each non-mana activation this turn.
    fragmented_loop_history: crate::cow::CowArc<Vec<(u32, (u64, u64), PlayerId, StableId, usize)>>,
    /// CR 732.2: recorded player actions and the loop shortcut on offer.
    pub(crate) loop_shortcut: crate::game_loop::LoopShortcutTracker,
    /// Explicit multiplayer team identity shared by team-format options.
    teams: Option<TeamState>,
    /// Whether CR 804 deploy creatures is active.
    deploy_creatures: bool,
    /// Derived seating, primary-player, and team-order state for CR 805.
    shared_team_turns: Option<Box<SharedTeamTurnsState>>,
    /// Suspended parent-game frame when this state is an active subgame.
    subgame_parent: Option<Box<SubgameFrame>>,
    /// The active child has drawn its initial hands but has not yet completed
    /// the ordinary rule 103 mulligan/opening-action procedure.
    subgame_starting_procedure_pending: bool,
    /// A restart effect rebuilt this game (CR 726.1): the new game's rule 103
    /// mulligan/opening-action procedure and a fresh turn structure are still
    /// owed by the host loop before turn 1 begins.
    restart_starting_procedure_pending: bool,
    /// Frozen once after setup/opening procedures, before the first turn.
    initial_object_states: Option<Arc<HashMap<StableId, (Zone, bool)>>>,
    /// CR 726.4: battlefield entries a restarting effect's later instructions
    /// ("then put those cards onto the battlefield") owe the new game. They
    /// run once the new game's rule 103 procedure is done, just before turn
    /// 1's untap step. Native game-state clones preserve these pending entries.
    pending_restart_battlefield_entries: Vec<PendingRestartBattlefieldEntry>,
    /// One-shot signal for host loops that need to restore their suspended
    /// turn-runner context after `finish_subgame_with` resumes a parent.
    subgame_just_resumed: bool,
    choice_store: Arc<ChoiceStore>,
    metadata: crate::cow::CowArc<MetadataStateStore>,
    mutation_revision: u64,
    next_object_id: u64,
    zone_view_changes: crate::incremental::ChangeJournal<()>,
    zone_revisions: ZoneRevisionSnapshot,

    /// Current combat state (Some during combat phase, None otherwise).
    /// Effects can directly add creatures to combat when this is set.
    pub combat: Option<crate::combat_state::CombatState>,
    designations: Designations,
    battlefield_flags: Arc<BattlefieldFlags>,
    /// The world at the last control-transition publication, with compact
    /// per-permanent facts (see `control_transitions.rs`).
    control_baseline: Option<Arc<control_transitions::ControlBaseline>>,
    clone_counter: crate::perf::CloneCounter,
    /// Bumped whenever an object enters or leaves the object map.
    object_membership_revision: u64,

    combat_transients: Arc<CombatTransientState>,

    auxiliary_tracking: Arc<AuxiliaryTrackingState>,

    object_annotations: Arc<ObjectAnnotationStore>,

    cast_permission_flags: Arc<CastPermissionFlags>,

    commander_tracking: Arc<CommanderTracking>,

    /// Whether CR 704.6c commander-damage loss applies in this variant.
    /// Brawl explicitly disables this state-based action (CR 903.12h).
    commander_damage_loss_enabled: bool,

    /// Combat damage from one commander that makes a player lose (CR 704.6c):
    /// 21, or 16 in Pauper EDH.
    commander_damage_loss_threshold: u32,

    exile_tracking: Arc<ExileTracking>,

    /// Whether required single-object choices with exactly one legal candidate
    /// may be resolved by the generic decision layer without surfacing a prompt.
    auto_choose_single_object_decisions: bool,
    runtime_cache: RuntimeCacheState,
}

impl Deref for GameState {
    type Target = ObjectStore;

    fn deref(&self) -> &Self::Target {
        &self.object_store
    }
}

/// Designations affect characteristic predicates even without a battlefield
/// mutation. Keep all writes behind one invalidation boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Designations {
    monarch: Option<PlayerId>,
    initiative: Option<PlayerId>,
    night: Option<bool>,
}

impl GameState {
    pub fn monarch(&self) -> Option<PlayerId> { self.designations.monarch }
    pub fn initiative(&self) -> Option<PlayerId> { self.designations.initiative }
    pub fn is_night(&self) -> bool { self.designations.night == Some(true) }

    fn update_designations(&mut self, update: impl FnOnce(&mut Designations)) {
        let mut next = self.designations;
        update(&mut next);
        if self.designations != next {
            self.mark_continuous_state_dirty();
            self.designations = next;
        }
    }

    pub(crate) fn exile_order_mut(&mut self) -> &mut crate::zone_sequence::ZoneSequence {
        self.bump_zone_revision(Zone::Exile);
        self.mark_continuous_state_dirty();
        &mut self.object_store.exile
    }

    /// Change iteration order without allowing insertion or removal of objects.
    pub fn reorder_battlefield(&mut self, order: &[ObjectId]) -> Result<(), &'static str> {
        if self.battlefield.as_slice() == order {
            return Ok(());
        }
        let mut expected = self.battlefield.to_vec();
        let mut proposed = order.to_vec();
        expected.sort_unstable();
        proposed.sort_unstable();
        if expected != proposed {
            return Err("battlefield order must contain exactly the current objects");
        }
        self.object_store.battlefield.with_vec_mut(|ids| ids.copy_from_slice(order));
        self.bump_zone_revision(Zone::Battlefield);
        self.mark_continuous_state_dirty();
        Ok(())
    }

    /// Only the as-enters query world may index an object before arrival.
    pub(crate) fn project_battlefield_entry(&mut self, id: ObjectId) {
        if !self.battlefield.contains(&id) {
            self.runtime_cache.pending_entries.projected_entrant = Some(id);
            self.bump_zone_revision(Zone::Battlefield);
            self.mark_continuous_state_dirty();
            self.object_store.battlefield.push(id);
        }
    }
}

fn normalize_draft_note_card_name(name: &str) -> String {
    // Commas are ignored so a name rendered from Oracle tokens ("paliano the
    // high city") matches the printed card name ("Paliano, the High City").
    name.split(|c: char| c.is_whitespace() || c == ',')
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

impl GameState {
    #[track_caller]
    fn battlefield_flags_mut(&mut self) -> &mut BattlefieldFlags {
        crate::perf::note_shared_copy("battlefield_flags", Arc::strong_count(&self.battlefield_flags) > 1);
        Arc::make_mut(&mut self.battlefield_flags)
    }

    #[track_caller]
    fn combat_transients_mut(&mut self) -> &mut CombatTransientState {
        crate::perf::note_shared_copy("combat_transients", Arc::strong_count(&self.combat_transients) > 1);
        Arc::make_mut(&mut self.combat_transients)
    }

    #[track_caller]
    fn auxiliary_tracking_mut(&mut self) -> &mut AuxiliaryTrackingState {
        self.zone_view_changes.record(());
        crate::perf::note_shared_copy("auxiliary_tracking", Arc::strong_count(&self.auxiliary_tracking) > 1);
        Arc::make_mut(&mut self.auxiliary_tracking)
    }

    pub(crate) fn mark_mandatory_loop_draw(&mut self) {
        self.auxiliary_tracking_mut().mandatory_loop_draw_pending = true;
    }

    pub(crate) fn mark_mandatory_loop_draw_for(
        &mut self,
        controllers: impl IntoIterator<Item = PlayerId>,
    ) {
        let tracking = self.auxiliary_tracking_mut();
        tracking.mandatory_loop_draw_pending = true;
        tracking.mandatory_loop_draw_controllers.extend(controllers);
    }

    /// Apply CR 801.16 and clear the pending marker. Returns true only when no
    /// player remains and the whole game is a draw.
    pub(crate) fn resolve_mandatory_loop_draw(
        &mut self,
    ) -> Result<bool, crate::effects::ExecutionError> {
        let controllers = self
            .auxiliary_tracking
            .mandatory_loop_draw_controllers
            .iter()
            .copied()
            .collect::<Vec<_>>();
        let mut affected = HashSet::new();
        if controllers.is_empty() {
            affected.extend(
                self.players
                    .iter()
                    .filter(|player| player.is_in_game())
                    .map(|player| player.id),
            );
        } else {
            for controller in controllers {
                affected.extend(self.players_within_range(controller));
            }
        }
        // The checked departure owner may roll back. Keep the pending loop's
        // exact range controllers until the entire draw has committed.
        self.draw_game_for_players(affected)?;
        {
            let tracking = self.auxiliary_tracking_mut();
            tracking.mandatory_loop_draw_pending = false;
            tracking.mandatory_loop_draw_controllers.clear();
        }
        Ok(!self.players.iter().any(|player| player.is_in_game()))
    }

    pub(crate) fn mandatory_loop_draw_pending(&self) -> bool {
        self.auxiliary_tracking.mandatory_loop_draw_pending
    }

    /// Return a permanent's current space-sculptor sector designation.
    pub fn sector_designation(&self, object: ObjectId) -> Option<crate::marker::SectorDesignation> {
        self.object(object)
            .filter(|object| object.zone == Zone::Battlefield)?;
        self.auxiliary_tracking
            .sector_designations
            .get(&object)
            .copied()
    }

    /// Assign a battlefield permanent to a sector. Returns whether state changed.
    pub fn set_sector_designation(
        &mut self,
        object: ObjectId,
        sector: crate::marker::SectorDesignation,
    ) -> bool {
        if self
            .object(object)
            .is_none_or(|object| object.zone != Zone::Battlefield)
        {
            return false;
        }
        if self.sector_designation(object) == Some(sector) {
            return false;
        }
        self.auxiliary_tracking_mut()
            .sector_designations
            .insert(object, sector);
        self.bump_mutation_revision();
        self.mark_continuous_state_dirty();
        true
    }

    /// Keep the choices of a spell leaving the stack, by its card's stable id.
    pub fn retain_spell_choices(&mut self, card: StableId, choices: RetainedSpellChoices) {
        self.auxiliary_tracking_mut()
            .retained_spell_choices
            .insert(card, choices);
        self.bump_mutation_revision();
    }

    /// The retained choices of the original spell this card was.
    pub fn retained_spell_choices(&self, card: StableId) -> Option<&RetainedSpellChoices> {
        self.auxiliary_tracking.retained_spell_choices.get(&card)
    }

    /// Consume the retained choices as the copy is put onto the stack.
    pub fn take_retained_spell_choices(&mut self, card: StableId) -> Option<RetainedSpellChoices> {
        if !self.auxiliary_tracking.retained_spell_choices.contains_key(&card) {
            return None;
        }
        let taken = self
            .auxiliary_tracking_mut()
            .retained_spell_choices
            .remove(&card);
        self.bump_mutation_revision();
        taken
    }

    /// Clear all sector designations when no space-sculptor source remains.
    pub fn clear_sector_designations(&mut self) -> bool {
        if self.auxiliary_tracking.sector_designations.is_empty() {
            return false;
        }
        self.auxiliary_tracking_mut().sector_designations.clear();
        self.bump_mutation_revision();
        self.mark_continuous_state_dirty();
        true
    }

    pub(crate) fn has_sector_designations(&self) -> bool {
        !self.auxiliary_tracking.sector_designations.is_empty()
    }

    pub(crate) fn take_pending_sector_designations(
        &mut self,
    ) -> Option<PendingSectorDesignationState> {
        self.auxiliary_tracking_mut()
            .pending_sector_designations
            .take()
    }

    pub(crate) fn set_pending_sector_designations(
        &mut self,
        pending: PendingSectorDesignationState,
    ) {
        self.auxiliary_tracking_mut().pending_sector_designations = Some(pending);
    }

    pub(crate) fn clear_pending_sector_designations(&mut self) {
        if self.auxiliary_tracking.pending_sector_designations.is_some() {
            self.auxiliary_tracking_mut().pending_sector_designations = None;
        } else {
            self.zone_view_changes.record(());
        }
    }

    /// Pin the trigger-source look-back for a batch of simultaneous events:
    /// every event of the batch looks back at the same pre-batch sources, so a
    /// permanent leaving in the batch still sees the others leave (CR 704.3,
    /// 603.10a). `None` restores per-event look-back.
    pub(crate) fn set_simultaneous_event_lookback(
        &mut self,
        lookback: Option<Vec<ObjectSnapshot>>,
    ) {
        if lookback.is_none()
            && self
                .auxiliary_tracking
                .simultaneous_event_lookback
                .is_none()
        {
            return;
        }
        if lookback.is_none()
            && self
                .auxiliary_tracking
                .simultaneous_action_scope
                .is_some_and(|scope| scope.opened_by_lookback)
        {
            self.finalize_milling_event_snapshots();
        }
        // Pinning a look-back opens one simultaneous action; the events it
        // queues share one batch identity until the pin is released.
        let phase_return_batch = if lookback.is_none() {
            self.auxiliary_tracking.simultaneous_action_scope.filter(|scope| scope.opened_by_lookback).and_then(|scope| scope.batch)
        } else { None };
        let pinning = lookback.is_some();
        let combat_lookback = if !pinning {
            None
        } else if self.auxiliary_tracking.simultaneous_event_lookback.is_some() {
            self.auxiliary_tracking.simultaneous_combat_lookback.clone()
        } else {
            self.capture_simultaneous_combat_lookback()
        };
        let zone_movement_admission = if pinning && self.auxiliary_tracking.simultaneous_action_scope.is_none() {
            Some(self.capture_zone_movement_admission())
        } else { None };
        let tracking = self.auxiliary_tracking_mut();
        tracking.simultaneous_event_lookback = lookback;
        tracking.simultaneous_combat_lookback = combat_lookback;
        let entry_moment = match (pinning, tracking.simultaneous_action_scope) {
            (true, None) => {
                tracking.zone_movement_admission = zone_movement_admission;
                tracking.simultaneous_action_scope = Some(SimultaneousActionScope {
                    batch: None,
                    opened_by_lookback: true,
                });
                Some(true)
            }
            (false, Some(scope)) if scope.opened_by_lookback => {
                tracking.simultaneous_action_scope = None;
                tracking.zone_movement_admission = None;
                tracking.simultaneous_added_tokens.clear();
                Some(false)
            }
            _ => None,
        };
        match entry_moment {
            Some(true) => self.effect_store.continuous_effects.begin_simultaneous_entry_moment(),
            Some(false) => self.effect_store.continuous_effects.end_simultaneous_entry_moment(),
            None => {}
        }
        if !pinning { self.reconcile_library_top_identity(); }
        if let Some(batch) = phase_return_batch { self.finish_phase_duration_returns(batch); }
    }

    /// Remember the simultaneous matches of a one-shot delayed trigger; the
    /// first is the entry that was queued (CR 603.7b).
    pub(crate) fn record_delayed_trigger_alternatives(
        &mut self,
        alternatives: Vec<crate::triggers::TriggeredAbilityEntry>,
    ) {
        let Some(first) = alternatives.first() else {
            return;
        };
        let key = delayed_alternative_key(first);
        let tracking = self.auxiliary_tracking_mut();
        tracking
            .delayed_trigger_alternatives
            .retain(|group| group.first().map(delayed_alternative_key) != Some(key));
        tracking.delayed_trigger_alternatives.push(alternatives);
    }

    /// The alternatives recorded for a queued one-shot delayed trigger entry.
    pub(crate) fn delayed_trigger_alternatives(
        &self,
        entry: &crate::triggers::TriggeredAbilityEntry,
    ) -> Option<&[crate::triggers::TriggeredAbilityEntry]> {
        let key = delayed_alternative_key(entry);
        self.auxiliary_tracking
            .delayed_trigger_alternatives
            .iter()
            .find(|group| group.first().map(delayed_alternative_key) == Some(key))
            .map(Vec::as_slice)
    }

    /// Forget the alternatives of `entry` (its choice was made), or all of
    /// them when `entry` is `None` (nothing is waiting to be stacked).
    pub(crate) fn clear_delayed_trigger_alternatives(
        &mut self,
        entry: Option<&crate::triggers::TriggeredAbilityEntry>,
    ) {
        if self
            .auxiliary_tracking
            .delayed_trigger_alternatives
            .is_empty()
        {
            return;
        }
        let key = entry.map(delayed_alternative_key);
        self.auxiliary_tracking_mut()
            .delayed_trigger_alternatives
            .retain(|group| key.is_some() && group.first().map(delayed_alternative_key) != key);
    }

    /// Peregrin Took-style "those tokens plus an additional Food" replaces
    /// one instruction's creation event (CR 616.1, 111.1). Inside one open
    /// simultaneous action ("for each of them, create a token copy") each
    /// source adds its tokens once. Returns whether this application may add.
    pub(crate) fn claim_simultaneous_added_tokens(
        &mut self,
        source: ObjectId,
        kind: ironsmith_core::AdditionalTokenKind,
    ) -> bool {
        if self.auxiliary_tracking.simultaneous_action_scope.is_none() {
            return true;
        }
        if self.auxiliary_tracking.simultaneous_added_tokens.contains(&(source, kind)) {
            return false;
        }
        self.auxiliary_tracking_mut().simultaneous_added_tokens.push((source, kind));
        true
    }

    pub(crate) fn collecting_graveyard_order(&self) -> bool {
        self.auxiliary_tracking.collecting_graveyard_order
    }

    pub(crate) fn set_collecting_graveyard_order(&mut self, collecting: bool) {
        self.auxiliary_tracking_mut().collecting_graveyard_order = collecting;
    }

    pub(crate) fn has_open_simultaneous_action(&self) -> bool {
        self.auxiliary_tracking.simultaneous_action_scope.is_some()
    }

    /// Open one simultaneous action for the zone changes (and damage)
    /// performed until [`Self::close_simultaneous_action`] (CR 603.2c).
    /// Returns whether this call opened it; an enclosing action is reused.
    pub(crate) fn open_simultaneous_action(&mut self) -> bool {
        if self.auxiliary_tracking.simultaneous_action_scope.is_some() {
            return false;
        }
        let admission = self.capture_zone_movement_admission();
        self.auxiliary_tracking_mut().zone_movement_admission = Some(admission);
        self.auxiliary_tracking_mut().simultaneous_action_scope = Some(SimultaneousActionScope {
            batch: None,
            opened_by_lookback: false,
        });
        self.effect_store.continuous_effects.begin_simultaneous_entry_moment();
        true
    }

    /// Open one simultaneous action with a caller-chosen identity, so events
    /// produced across several separate steps (delve's one-card-at-a-time
    /// choices) still form one event. Returns whether this call opened it.
    pub(crate) fn open_simultaneous_action_with_batch(
        &mut self,
        batch: crate::provenance::ProvNodeId,
    ) -> bool {
        if self.auxiliary_tracking.simultaneous_action_scope.is_some() {
            return false;
        }
        let admission = self.capture_zone_movement_admission();
        self.auxiliary_tracking_mut().zone_movement_admission = Some(admission);
        self.auxiliary_tracking_mut().simultaneous_action_scope = Some(SimultaneousActionScope {
            batch: Some(batch),
            opened_by_lookback: false,
        });
        self.effect_store.continuous_effects.begin_simultaneous_entry_moment();
        true
    }

    pub(crate) fn close_simultaneous_action(&mut self, opened: bool) {
        if opened {
            self.finalize_milling_event_snapshots();
            let batch = self.auxiliary_tracking.simultaneous_action_scope.and_then(|scope| scope.batch);
            self.auxiliary_tracking_mut().simultaneous_action_scope = None;
            self.auxiliary_tracking_mut().zone_movement_admission = None;
            self.auxiliary_tracking_mut().simultaneous_added_tokens.clear();
            self.effect_store.continuous_effects.end_simultaneous_entry_moment();
            self.reconcile_library_top_identity();
            if let Some(batch) = batch { self.finish_phase_duration_returns(batch); }
        }
    }

    /// Identity of the open simultaneous action whose events are being
    /// produced, allocated on first use.
    pub(crate) fn simultaneous_action_batch(&mut self) -> Option<crate::provenance::ProvNodeId> {
        let scope = self.auxiliary_tracking.simultaneous_action_scope?;
        if let Some(batch) = scope.batch {
            return Some(batch);
        }
        let batch = self
            .provenance_graph_mut()
            .alloc_root_event(crate::events::EventKind::ZoneChange);
        if let Some(scope) = self
            .auxiliary_tracking_mut()
            .simultaneous_action_scope
            .as_mut()
        {
            scope.batch = Some(batch);
        }
        Some(batch)
    }

    /// Retain an existing original scope across a native draw pause. Reserve
    /// its lazy group identity once so resumed originals and earlier siblings
    /// cannot acquire different batches after the enclosing scope closes.
    pub(crate) fn capture_simultaneous_original_frame(
        &mut self,
    ) -> CapturedSimultaneousOriginalFrame {
        if self.has_open_simultaneous_action() {
            let _ = self.simultaneous_action_batch();
        }
        CapturedSimultaneousOriginalFrame {
            scope: self.auxiliary_tracking.simultaneous_action_scope,
            lookback: self.auxiliary_tracking.simultaneous_event_lookback.clone(),
            zone_movement_admission: self.auxiliary_tracking.zone_movement_admission.clone(),
        }
    }

    /// Resume only physical original work in its captured scope. Restore the
    /// caller's exact grouping/look-back on success, suspension and failure;
    /// do not restore the world or run an added program inside this frame.
    pub(crate) fn with_simultaneous_original_frame<T, E>(
        &mut self,
        frame: &CapturedSimultaneousOriginalFrame,
        body: impl FnOnce(&mut Self) -> Result<T, E>,
    ) -> Result<T, E> {
        let tracking = self.auxiliary_tracking_mut();
        let parent_scope = std::mem::replace(&mut tracking.simultaneous_action_scope, frame.scope);
        let parent_admission = std::mem::replace(&mut tracking.zone_movement_admission, frame.zone_movement_admission.clone());
        let parent_lookback = std::mem::replace(
            &mut tracking.simultaneous_event_lookback,
            frame.lookback.clone(),
        );
        let result = body(self);
        if frame.scope.is_some() && frame.scope != parent_scope {
            self.finalize_milling_event_snapshots();
        }
        let tracking = self.auxiliary_tracking_mut();
        tracking.simultaneous_action_scope = parent_scope;
        tracking.zone_movement_admission = parent_admission;
        tracking.simultaneous_event_lookback = parent_lookback;
        if frame.scope != parent_scope {
            self.reconcile_library_top_identity();
            if let Some(batch) = frame.scope.and_then(|scope| scope.batch) { self.finish_phase_duration_returns(batch); }
        }
        result
    }

    fn capture_simultaneous_combat_lookback(
        &self,
    ) -> Option<std::sync::Arc<SimultaneousCombatLookback>> {
        let mut combatants = std::collections::BTreeMap::new();
        for combat in self.combat_lanes() {
            for id in combat
                .attackers
                .iter()
                .map(|attacker| attacker.creature)
                .chain(combat.blocking_creatures())
            {
                combatants.entry(id).or_insert_with(|| CombatRoleLookback {
                    attacking: crate::combat_state::is_attacking(combat, id),
                    blocking: crate::combat_state::is_blocking(combat, id),
                    blocked_status: crate::combat_state::blocked_status(combat, id),
                    attacking_alone: crate::combat_state::is_attacking_alone(self, id),
                    blocking_alone: crate::combat_state::is_blocking_alone(self, id),
                });
            }
        }
        if combatants.is_empty() {
            return None;
        }
        Some(std::sync::Arc::new(SimultaneousCombatLookback {
            combatants,
        }))
    }

    /// The pre-move combat role of `id` while a simultaneous move is pinned,
    /// if it was a combatant when the move began.
    pub(crate) fn simultaneous_combat_role_lookback(
        &self,
        id: ObjectId,
    ) -> Option<CombatRoleLookback> {
        self.auxiliary_tracking.simultaneous_event_lookback.as_ref()?;
        self.auxiliary_tracking
            .simultaneous_combat_lookback
            .as_ref()?
            .combatants
            .get(&id)
            .copied()
    }

    pub(crate) fn simultaneous_event_lookback(&self) -> Option<&[ObjectSnapshot]> {
        self.auxiliary_tracking
            .simultaneous_event_lookback
            .as_deref()
    }

    /// Two permanents are in the same sector only if both have the same designation.
    pub fn permanents_are_in_same_sector(&self, left: ObjectId, right: ObjectId) -> bool {
        self.sector_designation(left)
            .is_some_and(|sector| self.sector_designation(right) == Some(sector))
    }

    pub(crate) fn resolving_choice(&self) -> Option<&crate::runtime_display::effect_sentences::choices::ActiveChoice> {
        self.choice_store.resolving_choice.as_ref()
    }

    pub(crate) fn with_resolving_choice<T>(
        &mut self,
        choice: Option<crate::runtime_display::effect_sentences::choices::ActiveChoice>,
        run: impl FnOnce(&mut Self) -> T,
    ) -> T {
        if choice.is_none() && self.resolving_choice().is_none() {
            return run(self);
        }
        let previous = std::mem::replace(&mut self.choice_store_mut().resolving_choice, choice);
        let result = run(self);
        self.choice_store_mut().resolving_choice = previous;
        result
    }

    pub(crate) fn resolving_mode_context(&self, source: ObjectId) -> Option<&str> {
        self.choice_store
            .resolving_mode_context
            .as_ref()
            .filter(|(id, _)| *id == source)
            .map(|(_, text)| text.as_str())
    }

    pub(crate) fn replace_resolving_mode_context(
        &mut self,
        context: Option<(ObjectId, String)>,
    ) -> Option<(ObjectId, String)> {
        std::mem::replace(&mut self.choice_store_mut().resolving_mode_context, context)
    }

    #[track_caller]
    fn choice_store_mut(&mut self) -> &mut ChoiceStore {
        crate::perf::note_shared_copy("choice_store", Arc::strong_count(&self.choice_store) > 1);
        Arc::make_mut(&mut self.choice_store)
    }

    /// Remember the player a permanent's own entering trigger targeted.
    pub(crate) fn set_linked_trigger_player(
        &mut self,
        source: crate::ids::StableId,
        player: PlayerId,
    ) {
        self.choice_store_mut()
            .linked_trigger_players
            .insert(source, player);
    }

    /// The player a permanent's own entering trigger targeted, if any.
    pub(crate) fn linked_trigger_player(&self, source: crate::ids::StableId) -> Option<PlayerId> {
        self.choice_store
            .linked_trigger_players
            .get(&source)
            .copied()
    }

    #[track_caller]
    fn cast_permission_flags_mut(&mut self) -> &mut CastPermissionFlags {
        self.zone_view_changes.record(());
        crate::perf::note_shared_copy("cast_permission_flags", Arc::strong_count(&self.cast_permission_flags) > 1);
        Arc::make_mut(&mut self.cast_permission_flags)
    }

    #[track_caller]
    fn object_annotations_mut(&mut self) -> &mut ObjectAnnotationStore {
        crate::perf::note_shared_copy("object_annotations", Arc::strong_count(&self.object_annotations) > 1);
        Arc::make_mut(&mut self.object_annotations)
    }

    #[track_caller]
    fn commander_tracking_mut(&mut self) -> &mut CommanderTracking {
        self.zone_view_changes.record(());
        crate::perf::note_shared_copy("commander_tracking", Arc::strong_count(&self.commander_tracking) > 1);
        Arc::make_mut(&mut self.commander_tracking)
    }

    #[track_caller]
    fn exile_tracking_mut(&mut self) -> &mut ExileTracking {
        self.zone_view_changes.record(());
        crate::perf::note_shared_copy("exile_tracking", Arc::strong_count(&self.exile_tracking) > 1);
        Arc::make_mut(&mut self.exile_tracking)
    }

    pub fn commander_objects(&self) -> &HashSet<ObjectId> {
        &self.commander_tracking.commanders
    }

    /// Creates a new game state with the given players.
    pub fn new(player_names: Vec<String>, starting_life: i32) -> Self {
        assert!(player_names.len() <= u8::MAX as usize,
            "Ironsmith supports at most 255 players");
        let players: Vec<Player> = player_names
            .into_iter()
            .enumerate()
            .map(|(i, name)| Player::new(PlayerId::from_index(i as u8), name, starting_life))
            .collect();

        let turn_order: Vec<PlayerId> = players.iter().map(|p| p.id).collect();
        let active_player = turn_order
            .first()
            .copied()
            .unwrap_or(PlayerId::from_index(0));

        Self {
            custom_subtypes: Default::default(),
            named_ability_counter_programs: Default::default(),
            object_groups: Default::default(),
            players: players.into(),
            conjure_loader: None,
            object_store: Default::default(),
            stack: Vec::new().into(),
            turn: TurnState::new(active_player),
            turn_store: crate::incremental::TrackedValue::from(TurnStore {
                state: crate::cow::CowArc::new(TurnStateRecords {
                    initial_seats: turn_order.clone(),
                    turn_order,
                    ..Default::default()
                }),
                turn_history: {
                    let mut history = TurnHistory::default();
                    history.ability_activation_counts = Some(Default::default());
                    history.draw_occurrences = Some(Default::default());
                    history
                },
                action_history: Default::default(),
            }),
            effect_store: EffectStore::default(),
            planechase: None,
            vanguard: None,
            archenemy: None,
            attractions: None,
            conspiracy: None,
            free_for_all: None,
            grand_melee: None,
            emperor: None,
            team_vs_team: None,
            two_headed_giant: None,
            alternating_teams: None,
            range_of_influence: None,
            attack_direction: None,
            attack_multiple_players: true,
            chosen_defending_player: None,
            fragmented_loop_history: Default::default(),
            loop_shortcut: Default::default(),
            teams: None,
            deploy_creatures: false,
            shared_team_turns: None,
            subgame_parent: None,
            subgame_starting_procedure_pending: false,
            restart_starting_procedure_pending: false,
            initial_object_states: None,
            pending_restart_battlefield_entries: Vec::new(),
            subgame_just_resumed: false,
            choice_store: Arc::new(ChoiceStore::default()),
            metadata: crate::cow::CowArc::new(MetadataStateStore {
                library_knowledge: Default::default(),
                ui_battlefield_transitions: im::Vector::new(),
                ui_zone_transitions: im::Vector::new(),
                next_ui_zone_transition_id: 0,
                ui_effect_events: im::Vector::new(),
                next_ui_effect_event_id: 0,
                public_card_reveals: im::Vector::new(),
                end_reveals_published: None,
                provenance_graph: ProvenanceGraph::new(),
            }),
            mutation_revision: 0,
            next_object_id: 1,
            zone_view_changes: crate::incremental::ChangeJournal::default(),
            zone_revisions: ZoneRevisionSnapshot::default(),
            combat: None,
            designations: Designations::default(),
            battlefield_flags: Arc::new(BattlefieldFlags::default()),
            control_baseline: None,
            clone_counter: Default::default(),
            object_membership_revision: 0,
            combat_transients: Arc::new(CombatTransientState::default()),
            auxiliary_tracking: Arc::new(AuxiliaryTrackingState::default()),
            object_annotations: Arc::new(ObjectAnnotationStore::default()),
            cast_permission_flags: Arc::new(CastPermissionFlags::default()),
            commander_tracking: Arc::new(CommanderTracking::default()),
            commander_damage_loss_enabled: true,
            commander_damage_loss_threshold: DEFAULT_COMMANDER_DAMAGE_LOSS_THRESHOLD,
            exile_tracking: Arc::new(ExileTracking::default()),
            auto_choose_single_object_decisions: true,
            runtime_cache: RuntimeCacheState::new(active_player),
        }
    }

    pub fn auto_choose_single_object_decisions(&self) -> bool {
        self.auto_choose_single_object_decisions
    }

    pub fn set_auto_choose_single_object_decisions(&mut self, enabled: bool) {
        self.auto_choose_single_object_decisions = enabled;
    }

    pub fn set_draft_noted_highest_number(
        &mut self,
        player: PlayerId,
        card_name: impl AsRef<str>,
        count: u32,
    ) {
        self.auxiliary_tracking_mut()
            .draft_noted_highest_numbers
            .insert(
                (player, normalize_draft_note_card_name(card_name.as_ref())),
                count,
            );
    }

    pub fn draft_noted_highest_number(&self, player: PlayerId, card_name: impl AsRef<str>) -> u32 {
        self.auxiliary_tracking
            .draft_noted_highest_numbers
            .get(&(player, normalize_draft_note_card_name(card_name.as_ref())))
            .copied()
            .unwrap_or(0)
    }

    /// Record a card name `player` noted while drafting cards named
    /// `card_name` ("As you draft a creature card, you may reveal it, note
    /// its name").
    pub fn record_draft_noted_name(
        &mut self,
        player: PlayerId,
        card_name: impl AsRef<str>,
        noted_name: impl Into<String>,
    ) {
        let noted_name = noted_name.into();
        let names = self
            .auxiliary_tracking_mut()
            .draft_noted_names
            .entry((player, normalize_draft_note_card_name(card_name.as_ref())))
            .or_default();
        if !names
            .iter()
            .any(|name| name.eq_ignore_ascii_case(&noted_name))
        {
            names.push(noted_name);
        }
        self.bump_mutation_revision();
        self.mark_continuous_state_dirty();
    }

    pub(crate) fn draft_noted_card_names(&self, player: PlayerId, card_name: &str) -> &[String] {
        self.auxiliary_tracking.draft_noted_names
            .get(&(player, normalize_draft_note_card_name(card_name)))
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    /// Whether `name` is one `player` noted while drafting cards named
    /// `card_name`. Outside a draft nothing is noted.
    pub fn draft_noted_name_matches(
        &self,
        player: PlayerId,
        card_name: impl AsRef<str>,
        name: &str,
    ) -> bool {
        self.auxiliary_tracking
            .draft_noted_names
            .get(&(player, normalize_draft_note_card_name(card_name.as_ref())))
            .is_some_and(|names| names.iter().any(|noted| noted.eq_ignore_ascii_case(name)))
    }

    /// Record the captured creature types of a revealed draft card. Pass all
    /// creature types for a card with changeling; noncreature subtypes are ignored.
    pub fn record_draft_noted_creature_types(
        &mut self,
        player: PlayerId,
        card_name: impl AsRef<str>,
        types: impl IntoIterator<Item = crate::types::Subtype>,
    ) {
        let noted = self.auxiliary_tracking_mut().draft_noted_creature_types
            .entry((player, normalize_draft_note_card_name(card_name.as_ref())))
            .or_default();
        for subtype in types {
            if subtype.is_creature_type() && !noted.contains(&subtype) {
                noted.push(subtype);
            }
        }
        self.bump_mutation_revision();
        self.mark_continuous_state_dirty();
    }

    pub fn draft_noted_creature_types(
        &self, player: PlayerId, card_name: impl AsRef<str>,
    ) -> &[crate::types::Subtype] {
        self.auxiliary_tracking.draft_noted_creature_types
            .get(&(player, normalize_draft_note_card_name(card_name.as_ref())))
            .map_or(&[], Vec::as_slice)
    }

    /// Record a player `player` noted while drafting a card named `card_name`.
    pub fn record_draft_noted_player(
        &mut self,
        player: PlayerId,
        card_name: impl AsRef<str>,
        noted: PlayerId,
    ) {
        let players = self
            .auxiliary_tracking_mut()
            .draft_noted_players
            .entry((player, normalize_draft_note_card_name(card_name.as_ref())))
            .or_default();
        if !players.contains(&noted) {
            players.push(noted);
        }
        self.bump_mutation_revision();
        self.mark_continuous_state_dirty();
    }

    /// The players `player` noted while drafting cards named `card_name`.
    /// Outside a draft nobody is noted.
    pub fn draft_noted_players(&self, player: PlayerId, card_name: impl AsRef<str>) -> &[PlayerId] {
        self.auxiliary_tracking
            .draft_noted_players
            .get(&(player, normalize_draft_note_card_name(card_name.as_ref())))
            .map_or(&[], Vec::as_slice)
    }

    pub fn set_draft_chosen_colors(
        &mut self,
        player: PlayerId,
        card_name: impl AsRef<str>,
        colors: crate::color::ColorSet,
    ) {
        self.auxiliary_tracking_mut().draft_chosen_colors.insert(
            (player, normalize_draft_note_card_name(card_name.as_ref())),
            colors,
        );
        self.bump_mutation_revision();
        self.mark_continuous_state_dirty();
    }

    pub fn draft_chosen_colors(
        &self,
        player: PlayerId,
        card_name: impl AsRef<str>,
    ) -> crate::color::ColorSet {
        self.auxiliary_tracking
            .draft_chosen_colors
            .get(&(player, normalize_draft_note_card_name(card_name.as_ref())))
            .copied()
            .unwrap_or_default()
    }

    /// Record a public pregame card as removed from the draft with cards of a
    /// given name. The object may live outside the game; its printed
    /// characteristics remain available to draft-dependent static abilities.
    pub fn record_card_removed_from_draft(
        &mut self,
        player: PlayerId,
        card: ObjectId,
        with_cards_named: impl AsRef<str>,
    ) -> bool {
        if self.object(card).is_none() {
            return false;
        }
        let key = (
            player,
            normalize_draft_note_card_name(with_cards_named.as_ref()),
        );
        if !self
            .auxiliary_tracking_mut()
            .draft_removed_cards
            .entry(key)
            .or_default()
            .insert(card)
        {
            return false;
        }
        self.bump_mutation_revision();
        self.mark_continuous_state_dirty();
        true
    }

    /// Record `card` (in exile) as exiled by `player` with cards named
    /// `with_cards_named`.
    pub fn record_card_exiled_with_cards_named(
        &mut self,
        player: PlayerId,
        card: ObjectId,
        with_cards_named: impl AsRef<str>,
    ) -> bool {
        if !self.object(card).is_some_and(|object| object.zone == Zone::Exile) {
            return false;
        }
        let key = (
            player,
            normalize_draft_note_card_name(with_cards_named.as_ref()),
        );
        if !self
            .auxiliary_tracking_mut()
            .cards_exiled_with_named
            .entry(key)
            .or_default()
            .insert(card)
        {
            return false;
        }
        self.bump_mutation_revision();
        self.mark_continuous_state_dirty();
        true
    }

    /// Whether `card` is still in exile as one `player` exiled with cards
    /// named `with_cards_named`.
    pub fn card_exiled_with_cards_named(
        &self,
        player: PlayerId,
        with_cards_named: impl AsRef<str>,
        card: ObjectId,
    ) -> bool {
        let key = (
            player,
            normalize_draft_note_card_name(with_cards_named.as_ref()),
        );
        self.auxiliary_tracking
            .cards_exiled_with_named
            .get(&key)
            .is_some_and(|cards| cards.contains(&card))
            && self.object(card).is_some_and(|object| object.zone == Zone::Exile)
    }

    /// CR 100.4a / Volatile Chimera: "Before you shuffle your deck to start
    /// the game, you may reveal this card from your deck and exile three or
    /// more creature cards you drafted that aren't in your deck." In a
    /// drafted game the cards drafted but not in the deck are the player's
    /// sideboard. Exiles `cards` from `player`'s sideboard and records them
    /// as exiled with cards named `source`'s name; returns their new ids.
    pub fn exile_drafted_cards_before_shuffle(
        &mut self,
        player: PlayerId,
        source: ObjectId,
        ability_index: usize,
        cards: &[ObjectId],
    ) -> Result<Vec<ObjectId>, String> {
        if self.conspiracy.is_none() {
            return Err("only a drafted game has drafted cards outside the deck".to_string());
        }
        let source_object = self
            .object(source)
            .ok_or_else(|| "that card doesn't exist".to_string())?;
        if source_object.owner != player || source_object.zone != Zone::Library {
            return Err("the revealed card must be in your deck".to_string());
        }
        let spec = source_object
            .abilities
            .get(ability_index)
            .and_then(|ability| match &ability.kind {
                crate::ability::AbilityKind::Static(static_ability) => {
                    static_ability.pregame_action_kind()
                }
                _ => None,
            })
            .and_then(|kind| match kind {
                crate::static_abilities::PregameActionKind::ExileDraftedCardsBeforeShuffle(
                    spec,
                ) => Some(spec),
                _ => None,
            })
            .ok_or_else(|| "that ability doesn't exile drafted cards".to_string())?;
        let source_name = source_object.name.to_string();
        let distinct = cards.iter().copied().collect::<HashSet<_>>();
        if let Some(maximum) = spec.maximum
            && cards.len() as u32 > maximum
        {
            return Err(format!("choose at most {maximum} drafted cards"));
        }
        if distinct.len() != cards.len() || (cards.len() as u32) < spec.minimum {
            return Err(format!(
                "choose {} or more different drafted cards",
                spec.minimum
            ));
        }
        let sideboard = self
            .player(player)
            .map(|player| player.sideboard.iter().copied().collect::<HashSet<_>>())
            .unwrap_or_default();
        for card in cards {
            let matches = sideboard.contains(card)
                && self.object(*card).is_some_and(|object| {
                    object.owner == player
                        && (spec.card_types.is_empty()
                            || spec
                                .card_types
                                .iter()
                                .any(|card_type| object.card_types.contains(card_type)))
                });
            if !matches {
                return Err("each exiled card must be a matching drafted card outside your deck"
                    .to_string());
            }
        }
        let mut exiled = Vec::new();
        for card in cards {
            let Some(new_id) = self.move_object_by_game_rule(*card, Zone::Exile) else {
                return Err("a drafted card couldn't be exiled".to_string());
            };
            self.record_card_exiled_with_cards_named(player, new_id, &source_name);
            exiled.push(new_id);
        }
        Ok(exiled)
    }

    /// `player` plays with their hand revealed while `source` remains on the
    /// battlefield as the same object.
    pub fn reveal_hand_while_source_on_battlefield(&mut self, player: PlayerId, source: ObjectId) {
        let records = &mut self.auxiliary_tracking_mut().hands_revealed_while_source_on_battlefield;
        if !records.contains(&(player, source)) {
            records.push((player, source));
        }
        self.bump_mutation_revision();
    }

    /// Record that `player` paid or lost `amount` energy counters this turn.
    pub(crate) fn record_energy_paid_or_lost(&mut self, player: PlayerId, amount: u32) {
        if amount == 0 {
            return;
        }
        let turn = self.turn.turn_number;
        let records = &mut self.auxiliary_tracking_mut().energy_paid_or_lost_by_turn;
        records.retain(|(_, recorded, _)| *recorded == turn);
        if let Some(record) = records
            .iter_mut()
            .find(|(recorded, _, _)| *recorded == player)
        {
            record.2 = record.2.saturating_add(amount);
        } else {
            records.push((player, turn, amount));
        }
        self.bump_mutation_revision();
    }

    /// Energy counters `player` paid or lost during the current turn.
    pub fn energy_paid_or_lost_this_turn(&self, player: PlayerId) -> u32 {
        self.auxiliary_tracking
            .energy_paid_or_lost_by_turn
            .iter()
            .filter(|(recorded, turn, _)| *recorded == player && *turn == self.turn.turn_number)
            .map(|(_, _, amount)| *amount)
            .sum()
    }

    /// `player` plays with their hand revealed for the rest of this turn.
    pub fn reveal_hand_this_turn(&mut self, player: PlayerId) {
        let turn = self.turn.turn_number;
        let records = &mut self.auxiliary_tracking_mut().hands_revealed_this_turn;
        records.retain(|(_, recorded)| *recorded == turn);
        if !records.contains(&(player, turn)) {
            records.push((player, turn));
        }
        self.bump_mutation_revision();
    }

    /// Whether all players see this hand through a resolving or continuous effect.
    pub fn hand_is_public(&self, player: PlayerId) -> bool {
        use crate::static_abilities::StaticAbilityId as Id;
        // A resolved "play with their hand revealed for as long as ..." effect
        // (Stromgald Spy) opens the same public hand view as the statics.
        self.hand_revealed_by_effect(player) || self.object_store.battlefield.iter().any(|id| {
            !self.is_phased_out(*id) && self.object(*id).is_some_and(|object| {
                let controller = self.current_controller(*id).unwrap_or(object.owner);
                self.object_has_static_ability_id(*id, Id::PlayersPlayWithHandsRevealed)
                    || (controller == player && self.object_has_static_ability_id(*id, Id::ControllerPlaysWithHandRevealed))
                    || (self.are_opponents(controller, player) && self.object_has_static_ability_id(*id, Id::OpponentsPlayWithHandsRevealed))
            })
        })
    }

    /// Whether a resolved effect currently has `player` playing with their
    /// hand revealed (its source is still on the battlefield, or the reveal
    /// was for this turn).
    pub fn hand_revealed_by_effect(&self, player: PlayerId) -> bool {
        self.auxiliary_tracking
            .hands_revealed_while_source_on_battlefield
            .iter()
            .any(|(revealed, source)| *revealed == player && self.battlefield.contains(source))
            || self
                .auxiliary_tracking
                .hands_revealed_this_turn
                .iter()
                .any(|(revealed, turn)| *revealed == player && *turn == self.turn.turn_number)
    }

    /// Record that `player` guessed correctly during the draft for the
    /// guessing instruction of a card named `card_name`.
    pub fn record_draft_correct_guess(&mut self, player: PlayerId, card_name: impl AsRef<str>) {
        let guesses = self
            .auxiliary_tracking_mut()
            .draft_correct_guesses
            .entry((player, normalize_draft_note_card_name(card_name.as_ref())))
            .or_default();
        *guesses = guesses.saturating_add(1);
        self.bump_mutation_revision();
        self.mark_continuous_state_dirty();
    }

    /// How many correct draft guesses `player` recorded for cards named
    /// `card_name`. Outside a draft nobody guessed.
    pub fn draft_correct_guess_count(&self, player: PlayerId, card_name: impl AsRef<str>) -> u32 {
        self.auxiliary_tracking
            .draft_correct_guesses
            .get(&(player, normalize_draft_note_card_name(card_name.as_ref())))
            .copied()
            .unwrap_or(0)
    }

    /// How many cards `player` removed from the draft with cards of this name.
    pub fn draft_removed_card_count(
        &self,
        player: PlayerId,
        with_cards_named: impl AsRef<str>,
    ) -> usize {
        let key = (
            player,
            normalize_draft_note_card_name(with_cards_named.as_ref()),
        );
        self.auxiliary_tracking
            .draft_removed_cards
            .get(&key)
            .map_or(0, |cards| cards.len())
            + self.auxiliary_tracking.draft_face_down_removals.get(&key).copied().unwrap_or(0)
    }

    pub(crate) fn removed_draft_cards(&self, player: PlayerId, name: &str) -> impl Iterator<Item = &crate::object::Object> {
        let mut cards = self.auxiliary_tracking.draft_removed_cards
            .get(&(player, normalize_draft_note_card_name(name)))
            .into_iter().flatten().copied().collect::<Vec<_>>();
        cards.sort_unstable();
        cards.into_iter().filter_map(move |id| self.object(id))
    }

    pub(crate) fn removed_from_draft_card_matches(
        &self,
        player: PlayerId,
        with_cards_named: impl AsRef<str>,
        filter: &crate::target::ObjectFilter,
        source: Option<ObjectId>,
    ) -> bool {
        let key = (
            player,
            normalize_draft_note_card_name(with_cards_named.as_ref()),
        );
        let Some(cards) = self.auxiliary_tracking.draft_removed_cards.get(&key) else {
            return false;
        };
        let filter_ctx = self.filter_context_for(player, source);
        cards.iter().any(|card| {
            self.object(*card)
                .is_some_and(|object| filter.matches(object, &filter_ctx, self))
        })
    }

    pub fn note_life_total_for_source(
        &mut self,
        source: ObjectId,
        player: PlayerId,
    ) -> Option<i32> {
        let life_total = self.player(player)?.life;
        self.set_noted_life_total_for_source(source, life_total);
        Some(life_total)
    }

    fn set_noted_life_total_for_source(&mut self, source: ObjectId, life_total: i32) {
        let previous = self
            .object_annotations_mut()
            .noted_life_totals
            .insert(source, life_total);
        if previous != Some(life_total) {
            // The note is an input to both later conditions and departure LKI.
            // Annotation writes alone do not expire cached object snapshots.
            self.bump_mutation_revision();
            self.mark_continuous_state_dirty();
        }
    }

    pub fn note_mana_payment_for_source(&mut self, source: ObjectId, payment: crate::player::ManaPool) {
        self.object_annotations_mut().noted_mana_payments.insert(source, payment);
    }

    pub fn last_exiled_with_source(&self, source: ObjectId) -> Option<ObjectId> {
        self.object_annotations.last_exiled_with_source.get(&source).copied()
    }

    pub fn noted_mana_payment_for_source(&self, source: ObjectId) -> Option<&crate::player::ManaPool> {
        self.object_annotations.noted_mana_payments.get(&source)
    }

    pub fn note_mana_type_for_source(&mut self, source: ObjectId, symbol: crate::mana::ManaSymbol) {
        self.object_annotations_mut()
            .noted_mana_types
            .insert(source, symbol);
    }

    /// Adds `subtype` to the source's noted creature types; returns false when
    /// it was already noted.
    pub fn note_creature_type_for_source(&mut self, source: ObjectId, subtype: Subtype) -> bool {
        let noted = self
            .object_annotations_mut()
            .noted_creature_types
            .entry(source)
            .or_default();
        if noted.contains(&subtype) {
            return false;
        }
        noted.push(subtype);
        self.bump_mutation_revision();
        true
    }

    pub fn note_card_name_for_owner(&mut self, owner: crate::linked_exile::LinkedExileOwner, name: impl Into<String>) -> bool {
        self.note_card_names_for_owner(owner, std::iter::once(name.into().as_str())) != 0
    }

    pub(crate) fn note_card_names_for_owner<'a>(
        &mut self,
        owner: crate::linked_exile::LinkedExileOwner,
        names: impl Iterator<Item = &'a str>,
    ) -> usize {
        let key = |name: &str| crate::filter::normalize_name_for_match(crate::filter::interchangeable_name_key(name));
        let mut seen: std::collections::HashSet<_> = self.noted_card_names_for_owner(&owner)
            .iter().flat_map(|name| name.split(" // ")).map(key).collect();
        let new_names: Vec<_> = names.flat_map(|name| name.split(" // ")).map(str::trim)
            .filter(|name| !crate::filter::name_is_nameless(name) && seen.insert(key(name)))
            .map(str::to_owned).collect();
        let count = new_names.len();
        if count > 0 {
            self.object_annotations_mut().noted_card_names.entry(owner).or_default().extend(new_names);
            self.mark_continuous_state_dirty();
            self.bump_mutation_revision();
        }
        count
    }
    pub fn noted_card_names_for_owner(&self,owner:&crate::linked_exile::LinkedExileOwner)->&[String]{
        self.object_annotations.noted_card_names.get(owner).map(Vec::as_slice).unwrap_or(&[])
    }
    /// Inspection only. Rules readers must use their exact linked acquisition.
    pub fn noted_card_names_for_source(&self,source:ObjectId)->Vec<String>{
        self.object_annotations.noted_card_names.iter().filter(|(owner,_)|owner.host==source).flat_map(|(_,names)|names.iter().cloned()).collect()
    }

    pub fn noted_creature_types_for_source(&self, source: ObjectId) -> &[Subtype] {
        self.object_annotations
            .noted_creature_types
            .get(&source)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    pub fn noted_mana_type_for_source(&self, source: ObjectId) -> Option<crate::mana::ManaSymbol> {
        self.object_annotations
            .noted_mana_types
            .get(&source)
            .copied()
    }

    pub fn noted_life_total_for_source(&self, source: ObjectId) -> Option<i32> {
        self.object_annotations
            .noted_life_totals
            .get(&source)
            .copied()
    }

    pub(crate) fn stored_die_groups(&self, object: ObjectId) -> &[StoredDieGroup] {
        self.object_annotations
            .stored_die_results
            .get(&object)
            .map_or(&[], Vec::as_slice)
    }

    pub fn all_stored_die_results(&self, object: ObjectId) -> impl Iterator<Item = (u32, &[u32])> {
        self.stored_die_groups(object)
            .iter()
            .map(|group| (group.sides, group.results.as_slice()))
    }

    /// Single-kind view of the permanent's printed ability.
    pub fn stored_die_results(&self, object: ObjectId) -> Option<(u32, &[u32])> {
        self.stored_die_groups(object)
            .iter()
            .find(|group| group.acquisition == crate::linked_exile::LinkedExileAcquisition::Printed)
            .map(|group| (group.sides, group.results.as_slice()))
    }

    /// Replace the results for the permanent's printed ability.
    pub fn set_stored_die_results(&mut self, object: ObjectId, sides: u32, results: Vec<u32>) {
        let printed = crate::linked_exile::LinkedExileAcquisition::Printed;
        let groups = self
            .object_annotations_mut()
            .stored_die_results
            .entry(object)
            .or_default();
        groups.retain(|group| group.acquisition != printed);
        groups.push(StoredDieGroup {
            acquisition: printed,
            sides,
            results,
        });
        self.bump_mutation_revision();
        self.mark_continuous_state_dirty();
    }

    pub(crate) fn update_stored_die_group(
        &mut self,
        object: ObjectId,
        acquisition: crate::linked_exile::LinkedExileAcquisition,
        sides: u32,
        update: impl FnOnce(&mut Vec<u32>),
    ) {
        let groups = self
            .object_annotations_mut()
            .stored_die_results
            .entry(object)
            .or_default();
        if let Some(group) = groups
            .iter_mut()
            .find(|group| group.acquisition == acquisition && group.sides == sides)
        {
            update(&mut group.results);
        } else {
            let mut results = Vec::new();
            update(&mut results);
            groups.push(StoredDieGroup {
                acquisition,
                sides,
                results,
            });
        }
        self.bump_mutation_revision();
        self.mark_continuous_state_dirty();
    }

    pub fn greatest_equal_stored_die_result_count(&self, object: ObjectId) -> u32 {
        self.greatest_equal_linked_die_count(
            object,
            &crate::linked_exile::LinkedExileAcquisition::Printed,
        )
    }

    pub(crate) fn greatest_equal_linked_die_count(
        &self,
        object: ObjectId,
        acquisition: &crate::linked_exile::LinkedExileAcquisition,
    ) -> u32 {
        let mut counts = std::collections::BTreeMap::<u32, u32>::new();
        for group in self
            .stored_die_groups(object)
            .iter()
            .filter(|group| &group.acquisition == acquisition)
        {
            for result in &group.results {
                let count = counts.entry(*result).or_default();
                *count = count.saturating_add(1);
            }
        }
        counts.values().copied().max().unwrap_or(0)
    }

    /// A prohibited reversion cannot erase an already accepted controller
    /// merely because its supporting layer-2 effect has ended. The retained
    /// state is incarnation-local and released when the prohibition ends.
    pub(crate) fn initial_controller_with_control_prohibitions(&self, object:ObjectId, initial:PlayerId)->PlayerId {
        let Some(previous)=self.battlefield_flags.controller_at_last_refresh.get(&object).copied() else {return initial;};
        if self.control_acquisition_allowed(object,previous,initial) {initial} else {previous}
    }

    /// Query assembled prohibitions without recursing into layer calculation.
    pub(crate) fn control_acquisition_allowed(&self, object: ObjectId, old: PlayerId, new: PlayerId) -> bool {
        // Reapplying an already accepted continuous control effect is not a
        // new acquisition. In particular, untapping a protection source must
        // not return an artifact stolen while that source was tapped.
        if old == new || self.battlefield_flags.controller_at_last_refresh.get(&object) == Some(&new) { return true; }
        let tracker = &self.effect_store.cant_effects;
        let prohibitions = tracker.control_prohibitions_during_scan.as_ref().unwrap_or(&tracker.cant_gain_control);
        !prohibitions.get(&object).is_some_and(|players| players.contains(&new))
    }

    pub(crate) fn register_extra_die_replacement(&mut self, source: ObjectId, player: PlayerId, chooser: PlayerId, additional: u32) {
        let turn = self.turn.turn_number;
        let store = self.object_annotations_mut(); store.next_numeric_die_replacement_id += 1;
        let id = store.next_numeric_die_replacement_id;
        store.numeric_die_replacements.push(NumericDieReplacement { id, source, player, chooser, additional, turn });
    }
    pub(crate) fn pending_extra_die_replacements(&self, player: PlayerId) -> Vec<NumericDieReplacement> {
        self.object_annotations.numeric_die_replacements.iter().filter(|rule|
            rule.player == player && rule.turn == self.turn.turn_number).cloned().collect()
    }
    pub(crate) fn consume_extra_die_replacements(&mut self, ids: &[u64]) {
        let turn = self.turn.turn_number;
        self.object_annotations_mut().numeric_die_replacements.retain(|rule| rule.turn == turn && !ids.contains(&rule.id));
    }

    pub fn put_sticker_on_object(&mut self, object_id: ObjectId, action: KeywordActionKind) {
        let Some(stable_id) = self.object(object_id).map(|object| object.stable_id) else {
            return;
        };
        self.object_annotations_mut()
            .object_stickers
            .entry(stable_id)
            .or_default()
            .push(StickerMarker {
                action,
                name_letter_count: None,
                name: None,
                sticker_id: None,
                name_effect: None,
                ability_effects: Vec::new(),
                power_toughness: None,
            });
        // A sticker can change what characteristic-defining counts see.
        self.mark_continuous_state_dirty();
    }

    pub fn add_accessible_art_sticker(&mut self, owner: PlayerId) -> u64 {
        let store = self.object_annotations_mut(); store.next_sticker_id += 1;
        let id = store.next_sticker_id;
        store.accessible_art_stickers.entry(owner).or_default().push(id); id
    }
    pub fn available_art_stickers(&self, owner: PlayerId) -> Vec<u64> {
        let used: HashSet<_> = self.object_annotations.object_stickers.values().flatten()
            .filter_map(|marker| marker.sticker_id).collect();
        self.object_annotations.accessible_art_stickers.get(&owner).into_iter().flatten()
            .filter(|id| !used.contains(id)).copied().collect()
    }
    pub fn apply_art_sticker(&mut self, object_id: ObjectId, sticker_id: u64) -> Option<()> {
        let object = self.object(object_id)?;
        if !object.zone.is_public() { return None; }
        let stable_id = object.stable_id;
        self.object_annotations_mut().object_stickers.entry(stable_id).or_default().push(StickerMarker {
            action: KeywordActionKind::ArtSticker, name_letter_count: None, name: None, sticker_id: Some(sticker_id),
            name_effect: None, ability_effects: Vec::new(), power_toughness: None,
        });
        self.mark_continuous_state_dirty();
        Some(())
    }

    /// Register a physical P/T sticker from an accessible sheet.
    pub fn add_accessible_pt_sticker(&mut self, owner: PlayerId, tickets: u32, power: i32, toughness: i32) -> u64 {
        let store = self.object_annotations_mut();
        store.next_sticker_id += 1;
        let id = store.next_sticker_id;
        store.accessible_pt_stickers.entry(owner).or_default().push((id, tickets, power, toughness));
        id
    }

    pub fn available_pt_stickers(&self, owner: PlayerId) -> Vec<(u64, u32, i32, i32)> {
        let used: HashSet<_> = self.object_annotations.object_stickers.values().flatten()
            .filter_map(|marker| marker.sticker_id).collect();
        self.object_annotations.accessible_pt_stickers.get(&owner).into_iter().flatten()
            .filter(|entry| !used.contains(&entry.0)).copied().collect()
    }

    pub fn apply_pt_sticker(&mut self, object_id: ObjectId, sticker_id: u64) -> Option<()> {
        let object = self.object(object_id)?;
        if !object.zone.is_public() { return None; }
        let stable_id = object.stable_id;
        let controller = self.current_controller(object_id).unwrap_or(object.owner);
        let (_, _, power, toughness) = *self.object_annotations.accessible_pt_stickers.values().flatten()
            .find(|entry| entry.0 == sticker_id)?;
        let checkpoint = self.clone();
        let effect = crate::continuous::ContinuousEffect::new(object_id, controller,
            crate::continuous::EffectTarget::Specific(object_id),
            crate::continuous::Modification::SetPowerToughness {
                power: crate::effect::Value::Fixed(power), toughness: crate::effect::Value::Fixed(toughness),
                sublayer: crate::continuous::PtSublayer::Setting,
            }).with_source_type(crate::continuous::EffectSourceType::Resolution { locked_targets: vec![object_id] });
        let id = self.effect_store.continuous_effects.add_effect(effect);
        self.object_annotations_mut().object_stickers.entry(stable_id).or_default().push(StickerMarker {
            action: KeywordActionKind::PowerToughnessSticker, name_letter_count: None, name: None,
            sticker_id: Some(sticker_id), name_effect: None, ability_effects: vec![id],
            power_toughness: Some((power, toughness)),
        });
        if self.refresh_continuous_state().is_err() {
            self.restore_execution_checkpoint(checkpoint, false);
            return None;
        }
        Some(())
    }

    pub(crate) fn sticker_effects_on_object(&self, object: ObjectId) -> Vec<crate::continuous::ContinuousEffectId> {
        self.object(object).and_then(|object| self.object_annotations.object_stickers.get(&object.stable_id))
            .into_iter().flatten()
            .flat_map(|marker| marker.name_effect.into_iter().chain(marker.ability_effects.iter().copied()))
            .collect()
    }

    /// CR 613.7k: when an object receives a new timestamp, each sticker on it
    /// receives a new timestamp immediately after, keeping their relative order.
    pub(crate) fn restamp_object_stickers(&mut self, object_id: ObjectId) {
        let Some(stable_id) = self.object(object_id).map(|object| object.stable_id) else {
            return;
        };
        let ids: Vec<crate::continuous::ContinuousEffectId> = self
            .object_annotations
            .object_stickers
            .get(&stable_id)
            .into_iter()
            .flatten()
            .flat_map(|marker| marker.name_effect.into_iter().chain(marker.ability_effects.iter().copied()))
            .collect();
        if ids.is_empty() {
            return;
        }
        self.effect_store.continuous_effects.restamp_effects(&ids);
        self.mark_continuous_state_dirty();
    }

    pub fn sticker_characteristic_total(&self, object_id: ObjectId, toughness: bool) -> i64 {
        self.object(object_id).and_then(|object| self.object_annotations.object_stickers.get(&object.stable_id))
            .into_iter().flatten().filter_map(|marker| marker.power_toughness)
            .map(|(power, value)| i64::from(if toughness { value } else { power }))
            .fold(0i64, i64::saturating_add)
    }

    /// Register a name from the sheets made accessible during game setup. Equal
    /// printed names remain distinct physical stickers and receive different IDs.
    pub fn add_accessible_name_sticker(&mut self, owner: PlayerId, name: impl Into<String>) -> u64 {
        let store = self.object_annotations_mut();
        store.next_sticker_id += 1;
        let id = store.next_sticker_id;
        store
            .accessible_name_stickers
            .entry(owner)
            .or_default()
            .push((id, name.into()));
        id
    }

    pub fn available_name_stickers(&self, owner: PlayerId) -> Vec<(u64, String)> {
        let used: HashSet<u64> = self
            .object_annotations
            .object_stickers
            .values()
            .flatten()
            .filter_map(|marker| marker.sticker_id)
            .collect();
        self.object_annotations
            .accessible_name_stickers
            .get(&owner)
            .into_iter()
            .flatten()
            .filter(|(id, _)| !used.contains(id))
            .cloned()
            .collect()
    }

    pub fn apply_available_name_sticker(
        &mut self,
        owner: PlayerId,
        object_id: ObjectId,
        sticker_id: u64,
        after_word_count: usize,
    ) -> Option<String> {
        if self.object(object_id)?.owner != owner {
            return None;
        }
        let (_, name) = self
            .available_name_stickers(owner)
            .into_iter()
            .find(|(id, _)| *id == sticker_id)?;
        self.apply_name_sticker(object_id, name.clone(), Some(sticker_id), after_word_count)?;
        Some(name)
    }

    /// Register an ability sticker from the sheets made accessible during
    /// game setup (minimal sticker-sheet model: the sticker's abilities and
    /// its ticket cost).
    pub fn add_accessible_ability_sticker(
        &mut self,
        owner: PlayerId,
        ticket_cost: u32,
        abilities: Vec<crate::ability::Ability>,
        text: impl Into<String>,
    ) -> u64 {
        let store = self.object_annotations_mut();
        store.next_sticker_id += 1;
        let id = store.next_sticker_id;
        store
            .accessible_ability_stickers
            .entry(owner)
            .or_default()
            .push(AbilityStickerSheetEntry {
                id,
                ticket_cost,
                abilities,
                text: text.into(),
            });
        id
    }

    /// Unused ability stickers of `owner`'s sheets.
    pub fn available_ability_stickers(&self, owner: PlayerId) -> Vec<AbilityStickerSheetEntry> {
        let used: HashSet<u64> = self
            .object_annotations
            .object_stickers
            .values()
            .flatten()
            .filter_map(|marker| marker.sticker_id)
            .collect();
        self.object_annotations
            .accessible_ability_stickers
            .get(&owner)
            .into_iter()
            .flatten()
            .filter(|entry| !used.contains(&entry.id))
            .cloned()
            .collect()
    }

    fn ability_sticker_entry(&self, sticker_id: u64) -> Option<&AbilityStickerSheetEntry> {
        self.object_annotations
            .accessible_ability_stickers
            .values()
            .flatten()
            .find(|entry| entry.id == sticker_id)
    }

    /// Put one of `owner`'s accessible ability stickers on an object in a
    /// public zone: the object gains the sticker's abilities.
    pub fn apply_ability_sticker(&mut self, object_id: ObjectId, sticker_id: u64) -> Option<()> {
        let object = self.object(object_id)?;
        if !object.zone.is_public() {
            return None;
        }
        let stable_id = object.stable_id;
        let controller = self.current_controller(object_id).unwrap_or(object.owner);
        let abilities = self.ability_sticker_entry(sticker_id)?.abilities.clone();
        let checkpoint = self.clone();
        let mut ability_effects = Vec::with_capacity(abilities.len());
        for ability in abilities {
            let effect = crate::continuous::ContinuousEffect::new(
                object_id,
                controller,
                crate::continuous::EffectTarget::Specific(object_id),
                crate::continuous::Modification::AddAbilityGeneric(ability),
            )
            .with_source_type(crate::continuous::EffectSourceType::Resolution {
                locked_targets: vec![object_id],
            });
            ability_effects.push(self.effect_store.continuous_effects.add_effect(effect));
        }
        self.object_annotations_mut()
            .object_stickers
            .entry(stable_id)
            .or_default()
            .push(StickerMarker {
                action: KeywordActionKind::AbilitySticker,
                name_letter_count: None,
                name: None,
                sticker_id: Some(sticker_id),
                name_effect: None,
                ability_effects,
                power_toughness: None,
            });
        if self.refresh_continuous_state().is_err() {
            self.restore_execution_checkpoint(checkpoint, false);
            return None;
        }
        Some(())
    }

    /// The abilities of the ability stickers on an object.
    pub fn ability_sticker_abilities_on_object(
        &self,
        object_id: ObjectId,
    ) -> Vec<crate::ability::Ability> {
        let Some(stable_id) = self.object(object_id).map(|object| object.stable_id) else {
            return Vec::new();
        };
        self.object_annotations
            .object_stickers
            .get(&stable_id)
            .into_iter()
            .flatten()
            .filter(|marker| marker.action == KeywordActionKind::AbilitySticker)
            .filter_map(|marker| marker.sticker_id)
            .filter_map(|id| self.ability_sticker_entry(id))
            .flat_map(|entry| entry.abilities.iter().cloned())
            .collect()
    }

    pub fn put_name_sticker_on_object(&mut self, object_id: ObjectId, name: impl Into<String>) {
        let _ = self.apply_name_sticker(object_id, name.into(), None, 0);
    }

    fn apply_name_sticker(
        &mut self,
        object_id: ObjectId,
        name: String,
        sticker_id: Option<u64>,
        after_word_count: usize,
    ) -> Option<()> {
        let object = self.object(object_id)?;
        if !object.zone.is_public() {
            return None;
        }
        let stable_id = object.stable_id;
        let controller = self.current_controller(object_id).unwrap_or(object.owner);
        let checkpoint = self.clone();
        let effect = crate::continuous::ContinuousEffect::new(
            object_id,
            controller,
            crate::continuous::EffectTarget::Specific(object_id),
            crate::continuous::Modification::InsertNameWords {
                words: name.clone(),
                after_word_count,
            },
        )
        .with_source_type(crate::continuous::EffectSourceType::Resolution {
            locked_targets: vec![object_id],
        });
        let effect_id = self.effect_store.continuous_effects.add_effect(effect);
        let name_letter_count = name.chars().filter(|ch| ch.is_alphabetic()).count() as u32;
        self.object_annotations_mut()
            .object_stickers
            .entry(stable_id)
            .or_default()
            .push(StickerMarker {
                action: KeywordActionKind::NameSticker,
                name_letter_count: Some(name_letter_count),
                name: Some(name),
                sticker_id,
                name_effect: Some(effect_id),
                ability_effects: Vec::new(),
                power_toughness: None,
            });
        if self.refresh_continuous_state().is_err() {
            self.restore_execution_checkpoint(checkpoint, false);
            return None;
        }
        Some(())
    }

    fn move_stickers_to_new_object(
        &mut self,
        stable_id: StableId,
        new_id: ObjectId,
        new_zone: Zone,
    ) {
        if new_zone.is_public() {
            let effects: Vec<_> = self
                .object_annotations
                .object_stickers
                .get(&stable_id)
                .into_iter()
                .flatten()
                .flat_map(|marker| marker.name_effect.into_iter().chain(marker.ability_effects.iter().copied()))
                .collect();
            for id in effects {
                self.effect_store
                    .continuous_effects
                    .retarget_sticker(id, new_id);
            }
        } else {
            self.remove_stickers(stable_id);
        }
    }

    /// CR 123.5a/b: stickers on each component of a melded or merged
    /// permanent belong to that permanent, keeping their relative timestamps.
    pub(crate) fn absorb_component_stickers(&mut self, from: StableId, into_object: ObjectId) {
        self.absorb_component_stickers_batch([from], into_object);
    }

    /// Transfer every component before cleanup, then restamp the combined set
    /// once. Restamping one component before collecting its siblings would
    /// reverse their relative order against its newly allocated timestamps.
    pub(crate) fn absorb_component_stickers_batch(
        &mut self,
        sources: impl IntoIterator<Item = StableId>,
        into_object: ObjectId,
    ) {
        let Some(into) = self.object(into_object).map(|object| object.stable_id) else { return; };
        let mut markers = Vec::new();
        for from in sources {
            if from != into {
                markers.extend(self.object_annotations_mut().object_stickers.remove(&from).unwrap_or_default());
            }
        }
        if markers.is_empty() { return; }
        for id in markers.iter().flat_map(|marker| marker.name_effect.into_iter().chain(marker.ability_effects.iter().copied())) {
            self.effect_store.continuous_effects.retarget_sticker(id, into_object);
        }
        self.object_annotations_mut().object_stickers.entry(into).or_default().extend(markers);
        self.restamp_object_stickers(into_object);
        self.mark_continuous_state_dirty();
    }

    /// CR 123.5c: before a stickered merged or melded permanent leaves for a
    /// public zone, its owner chooses the one resulting card that keeps all
    /// of its stickers.
    pub(crate) fn prepare_merged_sticker_component(
        &mut self,
        object_id: ObjectId,
        zone: Zone,
        decision_maker: &mut (impl crate::decision::DecisionMaker + ?Sized),
    ) {
        if !zone.is_public() || zone == Zone::Battlefield {
            return;
        }
        let Some((stable_id, owner)) = self
            .object(object_id)
            .filter(|object| object.zone == Zone::Battlefield)
            .map(|object| (object.stable_id, object.owner))
        else {
            return;
        };
        if self
            .object_annotations
            .object_stickers
            .get(&stable_id)
            .is_none_or(|markers| markers.is_empty())
        {
            return;
        }
        let names: Vec<String> = if let Some(merged) = self.merged_permanent(stable_id) {
            merged
                .components
                .iter()
                .map(|component| component.object.name.to_string())
                .collect()
        } else if let Some(melded) = self.melded_permanent(stable_id) {
            melded.components.iter().map(|component| component.name.clone()).collect()
        } else {
            return;
        };
        if names.len() < 2 {
            return;
        }
        let options = names
            .iter()
            .enumerate()
            .map(|(index, name)| {
                crate::decisions::context::SelectableOption::new(
                    index,
                    format!("Keep the stickers on {name}"),
                )
            })
            .collect();
        let context = crate::decisions::context::SelectOptionsContext::new(
            owner,
            Some(object_id),
            "Choose the card that keeps the stickers",
            options,
            1,
            1,
        );
        let selected = decision_maker.decide_options(self, &context);
        if decision_maker.awaiting_choice() {
            return;
        }
        let index = selected.first().copied().filter(|index| *index < names.len()).unwrap_or(0);
        self.commander_tracking_mut()
            .pending_merged_sticker_component
            .insert(stable_id, index);
    }

    /// Move a departed merged or melded permanent's stickers onto the one
    /// chosen resulting card (the first by default), or off the game when
    /// that card went to a hidden zone.
    pub(crate) fn distribute_merged_stickers(&mut self, departed: StableId, results: &[ObjectId]) {
        let chosen = self
            .commander_tracking_mut()
            .pending_merged_sticker_component
            .remove(&departed)
            .unwrap_or(0);
        if !self.object_annotations.object_stickers.contains_key(&departed) {
            return;
        }
        let Some(&target) = results.get(chosen).or_else(|| results.first()) else {
            self.remove_stickers(departed);
            return;
        };
        if !self.object(target).is_some_and(|object| object.zone.is_public()) {
            self.remove_stickers(departed);
            return;
        }
        let target_stable = self.object(target).map(|object| object.stable_id);
        if target_stable != Some(departed) {
            self.absorb_component_stickers(departed, target);
            return;
        }
        let effects: Vec<_> = self
            .object_annotations
            .object_stickers
            .get(&departed)
            .into_iter()
            .flatten()
            .flat_map(|marker| marker.name_effect.into_iter().chain(marker.ability_effects.iter().copied()))
            .collect();
        for id in effects {
            self.effect_store.continuous_effects.retarget_sticker(id, target);
        }
        self.restamp_object_stickers(target);
        self.mark_continuous_state_dirty();
    }

    fn remove_stickers(&mut self, stable_id: StableId) {
        for marker in self
            .object_annotations_mut()
            .object_stickers
            .remove(&stable_id)
            .unwrap_or_default()
        {
            if let Some(id) = marker.name_effect {
                self.effect_store.continuous_effects.remove_effect(id);
            }
            for id in marker.ability_effects {
                self.effect_store.continuous_effects.remove_effect(id);
            }
        }
    }

    pub fn name_sticker_character_count_on_object(
        &self,
        object_id: ObjectId,
        character: char,
    ) -> u32 {
        let Some(stable_id) = self.object(object_id).map(|object| object.stable_id) else {
            return 0;
        };
        self.object_annotations
            .object_stickers
            .get(&stable_id)
            .into_iter()
            .flatten()
            .filter(|sticker| sticker.action == KeywordActionKind::NameSticker)
            .filter_map(|sticker| sticker.name.as_deref())
            .map(|name| {
                name.chars()
                    .filter(|candidate| candidate.eq_ignore_ascii_case(&character))
                    .count() as u32
            })
            .sum()
    }

    /// Name stickers on the object whose name begins with `letter`
    /// (case-insensitive).
    pub fn name_sticker_count_starting_with(&self, object_id: ObjectId, letter: char) -> u32 {
        let Some(stable_id) = self.object(object_id).map(|object| object.stable_id) else {
            return 0;
        };
        self.object_annotations
            .object_stickers
            .get(&stable_id)
            .into_iter()
            .flatten()
            .filter(|sticker| sticker.action == KeywordActionKind::NameSticker)
            .filter_map(|sticker| sticker.name.as_deref())
            .filter(|name| {
                name.chars()
                    .find(|ch| ch.is_alphabetic())
                    .is_some_and(|first| first.eq_ignore_ascii_case(&letter))
            })
            .count() as u32
    }

    pub fn sticker_count_on_object(
        &self,
        object_id: ObjectId,
        action: KeywordActionKind,
        max_name_letters: Option<u32>,
    ) -> u32 {
        self.sticker_count_on_object_with_name_letter_range(
            object_id,
            action,
            None,
            max_name_letters,
        )
    }

    pub fn sticker_count_on_object_with_name_letter_range(
        &self,
        object_id: ObjectId,
        action: KeywordActionKind,
        min_name_letters: Option<u32>,
        max_name_letters: Option<u32>,
    ) -> u32 {
        let Some(stable_id) = self.object(object_id).map(|object| object.stable_id) else {
            return 0;
        };
        self.object_annotations
            .object_stickers
            .get(&stable_id)
            .into_iter()
            .flatten()
            .filter(|sticker| {
                action.matches_performed_action(sticker.action)
                    && min_name_letters.is_none_or(|min| {
                        sticker
                            .name_letter_count
                            .is_some_and(|letter_count| letter_count >= min)
                    })
                    && max_name_letters.is_none_or(|max| {
                        sticker
                            .name_letter_count
                            .is_none_or(|letter_count| letter_count <= max)
                    })
            })
            .count() as u32
    }

    /// Creates a new game state after explicitly resetting runtime player/object IDs.
    ///
    /// Frontend/bootstrap paths should prefer this constructor when they need a
    /// fresh match identity space. Plain `new()` intentionally does not reset
    /// global counters so existing engine tests and embedded callers keep their
    /// current behavior.
    pub fn new_with_runtime_id_reset(player_names: Vec<String>, starting_life: i32) -> Self {
        reset_runtime_id_counters();
        Self::new(player_names, starting_life)
    }

    fn normalize_random_seed(seed: u64) -> u64 {
        if seed == 0 {
            0x9e37_79b9_7f4a_7c15
        } else {
            seed
        }
    }

    /// Marks the start of a derivation whose result may be retained across a
    /// tap (see `derived_state_read_tapped`). Reads of tapped state are
    /// recorded until the returned scope drops. The scope also tracks reads
    /// through `player_mana_pool`, for mana-only invalidation.
    pub(crate) fn derived_tap_read_scope(&self) -> DerivedTapReadScope<'_> {
        let depth = &self.runtime_cache.derived_tap_read_depth;
        depth.set(depth.get().saturating_add(1));
        crate::incremental::enter_derived_reads();
        DerivedTapReadScope { depth, read_life: &self.runtime_cache.derived_state_read_life }
    }

    /// `derived_tap_read_scope` for derivations that need `&mut self`; pair
    /// with `exit_derived_tap_reads`. An unpaired enter only over-records.
    pub(crate) fn enter_derived_tap_reads(&self) {
        let depth = &self.runtime_cache.derived_tap_read_depth;
        depth.set(depth.get().saturating_add(1));
        crate::incremental::enter_derived_reads();
    }

    pub(crate) fn exit_derived_tap_reads(&self) {
        let depth = &self.runtime_cache.derived_tap_read_depth;
        depth.set(depth.get().saturating_sub(1));
        if crate::incremental::derived_life_read_in_progress() {
            self.runtime_cache.derived_state_read_life.set(true);
        }
        crate::incremental::exit_derived_reads();
    }

    pub(crate) fn note_tapped_state_read(&self) {
        if self.runtime_cache.derived_tap_read_depth.get() > 0 {
            self.runtime_cache.derived_state_read_tapped.set(true);
        }
    }

    /// Whether a derivation retained since the last global invalidation read
    /// tapped state, so a tap or untap must invalidate it.
    pub(crate) fn derived_state_read_tapped(&self) -> bool {
        self.runtime_cache.derived_state_read_tapped.get()
    }

    /// Read the live pool from a rules expression. Cached derivations must
    /// use this instead of reading `Player::mana_pool` directly. Pool writes
    /// and the uncached scalar-domain validation deliberately bypass it.
    pub(crate) fn player_mana_pool(&self, player: PlayerId) -> Option<&crate::player::ManaPool> {
        if self.runtime_cache.derived_tap_read_depth.get() > 0 {
            self.runtime_cache.derived_state_read_mana.set(true);
        }
        self.player(player).map(|player| &player.mana_pool)
    }

    /// Retire resolved continuous effects whose locked objects have all left
    /// their zones (CR 400.7, 611.2c). Cheap when no object left since the
    /// last scan.
    pub(crate) fn remove_effects_with_retired_locked_targets(&mut self) {
        let store = &self.object_store;
        if self
            .effect_store
            .continuous_effects
            .remove_effects_with_retired_locked_targets(self.object_membership_revision, |id| {
                store.shared_object(id).is_some()
            })
        {
            self.mark_continuous_state_dirty();
        }
    }

    pub(crate) fn mark_continuous_state_dirty(&self) {
        if self.runtime_cache.continuous_state_hold.get() {
            return;
        }
        let counter = &self
            .runtime_cache
            .work_counters
            .continuous_global_invalidations;
        counter.set(counter.get().saturating_add(1));
        self.runtime_cache.payment_restriction_presence.set(None);
        self.runtime_cache.tap_sensitivity.set(None);
        self.runtime_cache.continuous_context_revision.set(
            self.runtime_cache
                .continuous_context_revision
                .get()
                .saturating_add(1),
        );
        self.runtime_cache.continuous_state_dirty.set(true);
        // Every retained derivation is recomputed after this, re-recording its
        // reads. A derivation still running may cache its result afterwards,
        // so its reads must survive.
        if self.runtime_cache.derived_tap_read_depth.get() == 0 {
            let before = &self.runtime_cache.derived_tap_reads_before_dirty;
            before.set(before.get() | self.runtime_cache.derived_state_read_tapped.replace(false));
            let before = &self.runtime_cache.derived_mana_reads_before_dirty;
            before.set(before.get() | self.runtime_cache.derived_state_read_mana.replace(false));
            let before = &self.runtime_cache.derived_life_reads_before_dirty;
            before.set(before.get() | self.runtime_cache.derived_state_read_life.replace(false));
            let before = &self.runtime_cache.derived_stack_reads_before_dirty;
            before.set(before.get() | self.stack.take_derived_read());
        }
        // A characteristic query can populate the cache while another refresh
        // is pending. Every later context mutation must invalidate that view.
        self.runtime_cache.characteristics_cache.clear();
    }

    pub(crate) fn mutation_revision_for_fingerprint(&self) -> u64 {
        self.mutation_revision
    }

    pub(crate) fn stack_edit_epoch(&self) -> u64 {
        self.runtime_cache.stack_edit_epoch.get()
    }

    /// Call whenever `game.stack` is modified other than by pushing/popping the top entry.
    pub(crate) fn mark_stack_entries_edited(&self) {
        static NEXT_STACK_EDIT_EPOCH: std::sync::atomic::AtomicU64 =
            std::sync::atomic::AtomicU64::new(1);
        let next = NEXT_STACK_EDIT_EPOCH.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.runtime_cache.stack_edit_epoch.set(next);
    }

    pub(crate) fn continuous_context_revision(&self) -> u64 {
        self.observe_rule_inputs();
        self.runtime_cache.continuous_context_revision.get()
    }

    // Every query of either the cache or its revision must observe the same
    // inputs. A write during a mana hold must remain visible after it ends.
    fn observe_rule_inputs(&self) {
        if self.runtime_cache.continuous_state_hold.get() {
            return;
        }
        self.observe_player_mutations();
        self.observe_stack_mutations();
        self.observe_combat_mutations();
        let cursor = self.turn_store.cursor_ref();
        if self.runtime_cache.observed_turn_store.borrow().as_ref() != Some(cursor) {
            *self.runtime_cache.observed_turn_store.borrow_mut() = Some(*cursor);
            self.mark_continuous_state_dirty();
        }
    }

    fn observe_stack_mutations(&self) {
        let cursor = self.stack.cursor_ref();
        let changed = self.runtime_cache.observed_stack.borrow().as_ref() != Some(cursor);
        if changed {
            *self.runtime_cache.observed_stack.borrow_mut() = Some(*cursor);
            if self.runtime_cache.continuous_state_dirty.get() || self.derived_state_read_stack() {
                self.mark_continuous_state_dirty();
            } else {
                // Every retained derivation records whether it read the
                // stack. None did, so characteristics, static effects and the
                // published restrictions are unchanged by this stack change.
                // Caches keyed by the context revision are computed outside
                // those tracked derivations; they still rebuild.
                self.runtime_cache.payment_restriction_presence.set(None);
                self.runtime_cache.continuous_context_revision.set(
                    self.runtime_cache
                        .continuous_context_revision
                        .get()
                        .saturating_add(1),
                );
            }
        }
    }

    /// Whether a retained derivation read the stack's entries, so a stack
    /// change must invalidate it.
    pub(crate) fn derived_state_read_stack(&self) -> bool {
        self.stack.derived_read() || self.runtime_cache.derived_stack_reads_before_dirty.get()
    }

    /// Combat membership is an input of calculated characteristics and of
    /// static conditions ("as long as this is attacking"). Every assignment
    /// to `combat`, including one that ends combat, invalidates them here.
    fn observe_combat_mutations(&self) {
        let unchanged = self
            .runtime_cache
            .observed_combat
            .borrow()
            .as_ref()
            .is_some_and(|observed| **observed == self.combat);
        if !unchanged {
            *self.runtime_cache.observed_combat.borrow_mut() = Some(Arc::new(self.combat.clone()));
            self.mark_continuous_state_dirty();
        }
    }

    fn observe_player_mutations(&self) {
        let cursor = self.players.cursor_ref();
        let changed = self.runtime_cache.observed_players.borrow().as_ref() != Some(cursor);
        if changed {
            *self.runtime_cache.observed_players.borrow_mut() = Some(*cursor);
            self.mark_continuous_state_dirty();
        }
    }

    /// A change to `id`'s battlefield state that no cached characteristic
    /// derivation read (see `derived_tap_read_scope`). Snapshots and other
    /// mutation-revision caches still observe it; calculated characteristics,
    /// including the object's own, stay valid. Recomputing only this object
    /// against its peers' cached values could even settle a mutual
    /// ability-copy loop differently from a full recompute.
    pub(crate) fn mark_object_state_changed_keeping_characteristics(&mut self, id: ObjectId) {
        self.object_store.changes.record(id);
        self.object_store.render_changes.record(id);
        let counter = &self
            .runtime_cache
            .work_counters
            .continuous_local_invalidations;
        counter.set(counter.get().saturating_add(1));
        self.bump_mutation_revision();
    }

    /// A change to `id`'s state that a continuous effect may observe. There is
    /// deliberately no per-object recompute: rederiving one object against its
    /// peers' cached values is not equivalent to a full layer pass when
    /// objects' characteristics depend on each other (a mutual ability-copy
    /// loop, CR 613.8b), so every such change rebuilds the whole state.
    fn mark_object_changed_and_continuous_state_dirty(&mut self, id: ObjectId) {
        self.object_store.changes.record(id);
        self.object_store.render_changes.record(id);
        self.bump_mutation_revision();
        self.mark_continuous_state_dirty();
        // A mana hold can suppress global invalidation.
        self.runtime_cache.characteristics_cache.invalidate(id);
    }

    pub(crate) fn bump_mutation_revision(&mut self) -> u64 {
        self.mutation_revision = self.mutation_revision.saturating_add(1);
        self.mutation_revision
    }

    fn stamp_object_modified(&mut self, id: ObjectId) {
        let revision = self.bump_mutation_revision();
        if let Some(object) = self.object_store.object_mut(id) {
            object.last_modified = revision;
        }
        self.runtime_cache.characteristics_cache.invalidate(id);
    }

    fn bump_zone_revision(&mut self, zone: Zone) {
        self.zone_revisions.all = self.zone_revisions.all.saturating_add(1);
        match zone {
            Zone::Battlefield => {
                self.zone_revisions.battlefield = self.zone_revisions.battlefield.saturating_add(1);
            }
            Zone::Command => {
                self.zone_revisions.command = self.zone_revisions.command.saturating_add(1);
            }
            Zone::Exile => {
                self.zone_revisions.exile = self.zone_revisions.exile.saturating_add(1);
            }
            Zone::Ante => {
                self.zone_revisions.ante = self.zone_revisions.ante.saturating_add(1);
            }
            Zone::Library => {
                self.zone_revisions.library = self.zone_revisions.library.saturating_add(1);
            }
            Zone::Hand => {
                self.zone_revisions.hand = self.zone_revisions.hand.saturating_add(1);
            }
            Zone::Graveyard => {
                self.zone_revisions.graveyard = self.zone_revisions.graveyard.saturating_add(1);
            }
            Zone::OutsideGame => {
                self.zone_revisions.outside_game =
                    self.zone_revisions.outside_game.saturating_add(1);
            }
            Zone::Stack => {
                self.zone_revisions.stack = self.zone_revisions.stack.saturating_add(1);
            }
        }
    }

    pub fn mutation_revision(&self) -> u64 {
        self.mutation_revision
    }

    /// Cursor for object payload and typed object-local characteristic changes.
    /// Global effects and zone order have separate invalidation domains.
    pub fn object_change_cursor(&self) -> crate::incremental::ChangeCursor {
        self.object_store.changes.cursor()
    }

    /// Broad derived-view invalidation; object-local changes use the journal.
    pub fn derived_view_revision(&self) -> (u64, u64) {
        (
            self.continuous_context_revision(),
            self.effect_store.continuous_effects.revision(),
        )
    }

    pub fn zone_view_identity(
        &self,
    ) -> (
        crate::incremental::ChangeCursor,
        (
            crate::incremental::ChangeCursor,
            crate::incremental::ChangeCursor,
        ),
    ) {
        (
            self.zone_view_changes.cursor(),
            self.effect_store.grant_registry.view_identity(),
        )
    }

    pub fn object_changes_since(
        &self,
        cursor: &crate::incremental::ChangeCursor,
    ) -> Option<Vec<ObjectId>> {
        self.object_store.changes.since(cursor)
    }

    pub fn render_change_cursor(&self) -> crate::incremental::ChangeCursor {
        self.object_store.render_changes.cursor()
    }

    pub fn render_changes_since(
        &self,
        cursor: &crate::incremental::ChangeCursor,
    ) -> Option<Vec<ObjectId>> {
        self.object_store.render_changes.since(cursor)
    }

    pub fn zone_revisions(&self) -> ZoneRevisionSnapshot {
        self.zone_revisions
    }

    #[cfg(feature = "shadow-continuous")]
    pub(crate) fn with_shadow_characteristic_evaluation<T>(
        &self,
        evaluation: impl FnOnce() -> T,
    ) -> T {
        struct RestoreScope<'a> {
            scope: &'a Cell<bool>,
            previous: bool,
        }
        impl Drop for RestoreScope<'_> {
            fn drop(&mut self) {
                self.scope.set(self.previous);
            }
        }
        let scope = &self
            .runtime_cache
            .work_counters
            .shadow_characteristic_evaluation;
        let _restore = RestoreScope {
            scope,
            previous: scope.replace(true),
        };
        evaluation()
    }

    pub fn work_counters(&self) -> WorkCounterSnapshot {
        self.runtime_cache.work_counters.snapshot()
    }

    pub(crate) fn note_dependency_sort(&self) {
        self.runtime_cache.work_counters.bump_dependency_sorts();
    }

    pub(crate) fn note_dependency_pair_probed(&self) {
        self.runtime_cache
            .work_counters
            .bump_dependency_pairs_probed();
    }

    pub(crate) fn count_static_ability_regen(&self) {
        self.runtime_cache
            .work_counters
            .bump_static_ability_regens();
    }

    pub(crate) fn sba_candidate_cache(
        &self,
    ) -> std::cell::RefMut<'_, crate::rules::state_based::SbaCandidateCache> {
        std::cell::RefMut::map(self.runtime_cache.sba_candidates.borrow_mut(), Arc::make_mut)
    }

    pub(crate) fn count_sba_scan_objects(&self, count: usize) {
        self.runtime_cache
            .work_counters
            .add_objects_scanned_in_sba(count as u64);
    }

    pub(crate) fn count_derived_view_rebuild(&self) {
        self.runtime_cache
            .work_counters
            .bump_derived_view_rebuilds();
    }

    pub(crate) fn cached_trigger_registry(
        &self,
        key: crate::triggers::check::TriggerRegistryKey,
        build: impl FnOnce() -> crate::triggers::check::TriggerRegistry,
    ) -> Arc<crate::triggers::check::TriggerRegistry> {
        let mut cached = self.runtime_cache.trigger_registry.borrow_mut();
        if cached.as_ref().is_none_or(|registry| registry.key != key) {
            *cached = Some(Arc::new(build()));
        }
        cached
            .as_ref()
            .expect("trigger registry cache should be populated")
            .clone()
    }

    fn mark_continuous_state_clean(&self) {
        if !self.cached_continuous_turn_state_matches_current() {
            self.runtime_cache.characteristics_cache.clear();
        }
        self.runtime_cache.continuous_state_dirty.set(false);
        // Static effects were just regenerated and the characteristics cache
        // was cleared by the invalidation, so earlier reads are gone.
        self.runtime_cache.derived_tap_reads_before_dirty.set(false);
        self.runtime_cache.derived_mana_reads_before_dirty.set(false);
        self.runtime_cache.derived_life_reads_before_dirty.set(false);
        self.runtime_cache.derived_stack_reads_before_dirty.set(false);
        self.runtime_cache
            .continuous_state_revision
            .set(self.effect_store.continuous_effects.revision());
        self.runtime_cache
            .continuous_state_turn_number
            .set(self.turn.turn_number);
        self.runtime_cache
            .continuous_state_active_player
            .set(self.turn.active_player);
        self.runtime_cache
            .continuous_state_phase
            .set(self.turn.phase);
        self.runtime_cache.continuous_state_step.set(self.turn.step);
    }

    fn cached_continuous_turn_state_matches_current(&self) -> bool {
        if self.runtime_cache.continuous_state_turn_number.get() == self.turn.turn_number
            && self.runtime_cache.continuous_state_active_player.get() == self.turn.active_player
            && self.runtime_cache.continuous_state_phase.get() == self.turn.phase
            && self.runtime_cache.continuous_state_step.get() == self.turn.step
        {
            return true;
        }

        !self.cached_continuous_effects_are_turn_context_sensitive()
    }

    /// Diagnostics accessor: whether cached continuous state can be reused.
    pub fn continuous_state_is_clean_public(&self) -> bool {
        self.continuous_state_is_clean()
    }

    /// Diagnostics: discard every derived continuous result, so the next
    /// refresh recomputes from scratch (differential tests of fast paths).
    pub fn invalidate_continuous_state_public(&self) {
        self.mark_continuous_state_dirty();
    }

    /// Diagnostics accessor: whether a mana activation could change any
    /// continuous effect's result (see `continuous_effects_are_tap_sensitive`).
    pub fn continuous_effects_are_tap_sensitive_public(&self) -> bool {
        self.continuous_effects_are_tap_sensitive()
    }

    pub(crate) fn continuous_state_is_clean(&self) -> bool {
        self.observe_rule_inputs();
        !self.runtime_cache.continuous_state_dirty.get()
            && self.runtime_cache.continuous_state_revision.get()
                == self.effect_store.continuous_effects.revision()
            && self.cached_continuous_turn_state_matches_current()
    }

    /// Whether any continuous effect could produce a different result once a
    /// permanent becomes tapped or a player's mana pool changes.
    ///
    /// Used to decide whether a mana activation invalidates the cached
    /// continuous state. It fails safe: anything not positively recognized as
    /// insensitive answers `true`, so an unrecognized effect keeps the full
    /// recompute rather than silently reading stale state.
    pub(crate) fn continuous_effects_are_tap_sensitive(&self) -> bool {
        let revision = self.effect_store.continuous_effects.revision();
        if let Some((cached_revision, sensitive)) = self.runtime_cache.tap_sensitivity.get()
            && cached_revision == revision
        {
            return sensitive;
        }
        let sensitive = self
            .cached_continuous_effects_snapshot_arc()
            .iter()
            .any(Self::continuous_effect_is_tap_sensitive)
            // Generated scalar effects can hide their original dependency
            // (for example an anthem evaluated from unspent mana). Include
            // inactive and printed abilities as well as the effective ones.
            || self.objects_map().values().any(|object| {
                object.abilities.iter().filter(|ability| ability.functions_in(&object.zone))
                    .any(|ability| match &ability.kind {
                        crate::ability::AbilityKind::Static(ability) =>
                            Self::static_ability_is_mana_sensitive(ability),
                        _ => false,
                    })
            })
            || self.battlefield.iter().any(|&id| {
                self.current_characteristics(id).is_some_and(|chars| {
                    chars.static_abilities.iter().any(Self::static_ability_is_mana_sensitive)
                })
            });
        if sensitive && crate::perf::tiers_enabled() {
            fn short(text: String) -> String {
                text.chars().take(110).collect()
            }
            for effect in self.cached_continuous_effects_snapshot_arc().iter() {
                if Self::continuous_effect_is_tap_sensitive(effect) {
                    crate::perf::tier_note("tap-sensitive effect", || {
                        short(format!(
                            "{:?} | {:?}",
                            self.object(effect.source).map(|o| o.name.to_string()),
                            effect.modification
                        ))
                    });
                }
            }
            for object in self.objects_map().values() {
                for ability in object.abilities.iter().filter(|a| a.functions_in(&object.zone)) {
                    if let crate::ability::AbilityKind::Static(ability) = &ability.kind
                        && Self::static_ability_is_mana_sensitive(ability)
                    {
                        crate::perf::tier_note("tap-sensitive printed", || {
                            short(format!(
                                "{} [{:?}] {:?}",
                                object.name,
                                object.zone,
                                ability.compiled_model().map(|m| &m.payload)
                            ))
                        });
                    }
                }
            }
            for &id in self.battlefield.iter() {
                if let Some(chars) = self.current_characteristics(id) {
                    for ability in chars.static_abilities.iter() {
                        if Self::static_ability_is_mana_sensitive(ability) {
                            crate::perf::tier_note("tap-sensitive derived", || {
                                short(format!(
                                    "{:?} {:?}",
                                    self.object(id).map(|o| o.name.to_string()),
                                    ability.compiled_model().map(|m| &m.payload)
                                ))
                            });
                        }
                    }
                }
            }
        }
        self.runtime_cache
            .tap_sensitivity
            .set(Some((revision, sensitive)));
        sensitive
    }

    fn static_ability_is_mana_sensitive(ability: &StaticAbility) -> bool {
        use ironsmith_core::StaticAbilityPayload as P;
        let Some(model) = ability.compiled_model() else {
            return ability.may_generate_continuous_effects();
        };
        match &model.payload {
            P::AdditionalLandPlays(_) => false,
            // Play permissions retain a live filter and do not generate
            // characteristics. A plain mana activation cannot move a card
            // between the permission's zones or consume a land play.
            P::Grants(spec) if matches!(spec.grantable, ironsmith_core::Grantable::PlayFrom) => {
                Self::object_filter_is_tap_sensitive(&spec.filter)
            }
            P::RuleRestriction {
                restriction,
                additional_restrictions,
                ..
            } if std::iter::once(restriction)
                .chain(additional_restrictions)
                .all(|restriction| {
                    match restriction {
                        crate::effect::Restriction::AdditionalLandPlays(_, _)
                        | crate::effect::Restriction::NoMaximumHandSize(_)
                        | crate::effect::Restriction::ReduceMaximumHandSize(_, _)
                        | crate::effect::Restriction::PreventDamage => true,
                        crate::effect::Restriction::PreventDamageFrom { sources, .. } => {
                            !Self::object_filter_is_tap_sensitive(sources)
                        }
                        _ => false,
                    }
                }) =>
            {
                false
            }
            P::ManaProductionRewrite { rule, .. } => {
                Self::object_filter_is_tap_sensitive(&rule.source_filter)
            }
            P::Anthem(anthem) => {
                anthem
                    .condition
                    .as_ref()
                    .is_some_and(Self::condition_is_mana_sensitive)
                    || anthem
                        .filter
                        .as_ref()
                        .is_some_and(Self::object_filter_is_tap_sensitive)
                    || Self::anthem_value_is_mana_sensitive(&anthem.power)
                    || Self::anthem_value_is_mana_sensitive(&anthem.toughness)
            }
            // These payloads retain their filters in their generated effects.
            P::CopyActivatedAbilities(copy) => Self::object_filter_is_tap_sensitive(&copy.filter),
            P::CopyTriggeredAbilities(copy) => Self::object_filter_is_tap_sensitive(&copy.filter),
            P::CopyStaticAbilityVariants(copy) => {
                Self::object_filter_is_tap_sensitive(&copy.filter)
            }
            // These fixed modifications retain their complete target filter;
            // no scalar dependency is hidden by effect generation.
            P::MakeColorless(filter) | P::AddSubtypes { filter, .. } => {
                Self::object_filter_is_tap_sensitive(filter)
            }
            // Entry replacements apply as an object enters; tapping a source
            // for mana neither creates nor removes them.
            P::EntersTappedUnlessCondition { .. }
            | P::EntersTappedForFilter(_)
            | P::EntersUntappedForFilter(_) => false,
            // Parameterless keywords and landwalk read no tapped state or mana.
            P::Landwalk(_) => false,
            P::None if ability.id().is_keyword() => false,
            P::CharacteristicDefiningPt { power, toughness } => {
                Self::value_is_tap_sensitive(power) || Self::value_is_tap_sensitive(toughness)
            }
            // The attachment itself is not changed by a mana activation, so
            // only the granted statics can carry a dependency.
            P::AttachedAbilityGrant(grant) => {
                grant
                    .condition
                    .as_ref()
                    .is_some_and(Self::condition_is_mana_sensitive)
                    || std::iter::once(&grant.ability)
                        .chain(&grant.additional_abilities)
                        .any(|ability| match &ability.kind {
                            ironsmith_core::AbilityKind::Static(ability) => {
                                Self::static_ability_is_mana_sensitive(&StaticAbility::from_model(
                                    ability.clone(),
                                ))
                            }
                            _ => false,
                        })
            }
            // A currently inactive wrapper may become active after production.
            P::Conditional { ability, condition, .. } => {
                Self::condition_is_mana_sensitive(condition)
                    || Self::static_ability_is_mana_sensitive(&StaticAbility::from_model(
                        (**ability).clone(),
                    ))
            }
            P::GrantObjectAbilityForFilter(grant) => {
                Self::object_filter_is_tap_sensitive(&grant.filter)
                    || grant
                        .condition
                        .as_ref()
                        .is_some_and(Self::condition_is_mana_sensitive)
                    || std::iter::once(&grant.ability)
                        .chain(&grant.additional_abilities)
                        .any(|ability| match &ability.kind {
                            ironsmith_core::AbilityKind::Static(ability) => {
                                Self::static_ability_is_mana_sensitive(&StaticAbility::from_model(
                                    ability.clone(),
                                ))
                            }
                            _ => false,
                        })
            }
            _ => ability.may_generate_continuous_effects(),
        }
    }

    fn continuous_effect_is_tap_sensitive(effect: &ContinuousEffect) -> bool {
        effect
            .condition
            .as_ref()
            .is_some_and(Self::condition_is_mana_sensitive)
            || Self::effect_target_is_tap_sensitive(&effect.applies_to)
            || Self::modification_is_tap_sensitive(&effect.modification)
    }

    /// Whether an activation condition that is false now could become true
    /// through taps, mana and activation records alone.
    pub(crate) fn condition_can_change_with_mana_activations(condition: &crate::ConditionExpr) -> bool {
        Self::condition_is_mana_sensitive(condition)
    }

    /// Whether the condition only counts or tests objects by a filter that
    /// ignores tapped state and activation history. Such a condition changes
    /// only when an object moves or changes, never with a life total.
    pub(crate) fn condition_only_counts_objects(condition: &crate::ConditionExpr) -> bool {
        use crate::ConditionExpr;
        match condition {
            ConditionExpr::And(left, right) | ConditionExpr::Or(left, right) => {
                Self::condition_only_counts_objects(left) && Self::condition_only_counts_objects(right)
            }
            ConditionExpr::Not(inner) => Self::condition_only_counts_objects(inner),
            ConditionExpr::CountComparison {
                count: ironsmith_core::AnthemCountExpression::MatchingFilter(filter),
                ..
            }
            | ConditionExpr::YouControl(filter)
            | ConditionExpr::OpponentControls(filter)
            | ConditionExpr::PlayerControls { filter, .. }
            | ConditionExpr::PlayerHasAtLeast { filter, .. }
            | ConditionExpr::PlayerControlsExactly { filter, .. } => {
                !Self::object_filter_is_tap_sensitive(filter)
            }
            _ => false,
        }
    }

    fn effect_target_is_tap_sensitive(target: &EffectTarget) -> bool {
        match target {
            EffectTarget::Filter(filter) => Self::object_filter_is_tap_sensitive(filter),
            _ => false,
        }
    }

    fn modification_is_tap_sensitive(modification: &Modification) -> bool {
        match modification {
            Modification::CopyActivatedAbilities { filter, .. }
            | Modification::CopyTriggeredAbilities { filter, .. }
            | Modification::CopyStaticAbilityVariants { filter, .. } => {
                Self::object_filter_is_tap_sensitive(filter)
            }
            Modification::SetPower { value, .. } | Modification::SetToughness { value, .. } => {
                Self::value_is_tap_sensitive(value)
            }
            Modification::SetPowerToughness {
                power, toughness, ..
            }
            | Modification::ModifyPowerToughnessValue { power, toughness } => {
                Self::value_is_tap_sensitive(power) || Self::value_is_tap_sensitive(toughness)
            }
            _ => false,
        }
    }

    /// Keeps the cached continuous state through a mana activation the caller
    /// has proven only taps its source and adds mana
    /// (`mana_ability_is_undo_safe`, no mana triggers or replacements).
    ///
    /// Such an activation still marks the state dirty several times over
    /// (the pool, the activation record, its events), and every query between
    /// those marks rederived the whole board to the same result. Returns false,
    /// holding nothing, unless the state is clean and no retained derivation
    /// read tapped state or a mana pool. Pair with
    /// `release_continuous_state_hold`.
    pub(crate) fn hold_continuous_state_for_mana_activation(&self) -> bool {
        if !self.continuous_state_is_clean()
            || self.derived_state_read_tapped()
            || self.runtime_cache.derived_state_read_mana.get()
            || self.mana_activation_may_change_derived_state()
        {
            return false;
        }
        self.runtime_cache.continuous_state_hold.set(true);
        true
    }

    /// Whether tapping a permanent for mana (tapped flag, a mana pool, the
    /// activation's history records) could change anything this state
    /// derives: characteristics, restrictions, replacement or cost effects.
    ///
    /// The static classifier answers first; it proves most plain boards
    /// insensitive without deriving anything, but it fails safe on every
    /// static ability it does not recognize. The exact answer is the one the
    /// game itself runs on: each retained derivation records whether it read
    /// tapped state or a pool (`derived_tap_read_scope`). The activation's
    /// own records in the turn history have no such read path, so every
    /// effect in force is read statically for them
    /// (`effects_in_force_may_read_activation_records`). With every object
    /// derived, neither read recorded and no such effect, no derivation has
    /// an input a mana activation writes.
    pub(crate) fn battlefield_flags_structural_digest(&self) -> u64 {
        use std::collections::hash_map::DefaultHasher;
        use std::hash::{Hash as _, Hasher as _};
        #[inline]
        fn unordered_set_digest<T: std::hash::Hash>(set: &HashSet<T>, tag: u64, h: &mut DefaultHasher) {
            if !set.is_empty() {
                tag.hash(h);
                set.len().hash(h);
                let mut acc = 0u64;
                for item in set {
                    let mut ih = DefaultHasher::new();
                    item.hash(&mut ih);
                    acc = acc.wrapping_add(ih.finish());
                }
                acc.hash(h);
            }
        }
        #[inline]
        fn unordered_map_digest<K: std::hash::Hash, V: std::hash::Hash>(
            map: &HashMap<K, V>,
            tag: u64,
            h: &mut DefaultHasher,
        ) {
            if !map.is_empty() {
                tag.hash(h);
                map.len().hash(h);
                let mut acc = 0u64;
                for (k, v) in map {
                    let mut ih = DefaultHasher::new();
                    k.hash(&mut ih);
                    v.hash(&mut ih);
                    acc = acc.wrapping_add(ih.finish());
                }
                acc.hash(h);
            }
        }
        let f = self.battlefield_flags.as_ref();
        let mut h = DefaultHasher::new();
        unordered_set_digest(&f.tapped_permanents, 1, &mut h);
        unordered_set_digest(&f.summoning_sick, 2, &mut h);
        unordered_map_digest(&f.controller_at_last_refresh, 3, &mut h);
        unordered_set_digest(&f.control_baseline_departed, 4, &mut h);
        f.control_transition_pending.hash(&mut h);
        unordered_map_digest(&f.damage_marked, 5, &mut h);
        if !f.damage_marked_by_source.is_empty() {
            6u64.hash(&mut h);
            f.damage_marked_by_source.len().hash(&mut h);
        }
        unordered_map_digest(&f.battle_protectors, 7, &mut h);
        unordered_set_digest(&f.monstrous, 8, &mut h);
        unordered_set_digest(&f.dealt_damage_since_entered, 9, &mut h);
        unordered_set_digest(&f.dealt_combat_damage_since_entered, 10, &mut h);
        unordered_set_digest(&f.suspected, 11, &mut h);
        unordered_set_digest(&f.prepared, 12, &mut h);
        unordered_set_digest(&f.saddled_until_end_of_turn, 13, &mut h);
        unordered_set_digest(&f.dealt_deathtouch_damage_since_sba, 14, &mut h);
        unordered_set_digest(&f.damage_persists, 15, &mut h);
        unordered_map_digest(&f.regeneration_shields, 16, &mut h);
        unordered_map_digest(&f.regenerated_this_turn, 17, &mut h);
        unordered_map_digest(&f.devoured_counts, 18, &mut h);
        if !f.devoured_objects.is_empty() {
            19u64.hash(&mut h);
            f.devoured_objects.len().hash(&mut h);
        }
        unordered_set_digest(&f.solved_cases, 20, &mut h);
        unordered_map_digest(&f.class_levels, 21, &mut h);
        unordered_set_digest(&f.harnessed, 22, &mut h);
        unordered_map_digest(&f.custom_statuses, 23, &mut h);
        if !f.named_action_counts.is_empty() {
            24u64.hash(&mut h);
            f.named_action_counts.len().hash(&mut h);
        }
        unordered_map_digest(&f.custom_status_event_expiry, 25, &mut h);
        unordered_set_digest(&f.renowned, 26, &mut h);
        unordered_set_digest(&f.saga_entry_lore_processed, 27, &mut h);
        unordered_set_digest(&f.flipped, 28, &mut h);
        unordered_set_digest(&f.face_down, 29, &mut h);
        unordered_set_digest(&f.manifested, 30, &mut h);
        unordered_set_digest(&f.described_face_down, 31, &mut h);
        unordered_set_digest(&f.cloaked, 32, &mut h);
        unordered_set_digest(&f.fully_unlocked_rooms, 33, &mut h);
        unordered_set_digest(&f.rooms_with_no_unlocked_door, 34, &mut h);
        unordered_map_digest(&f.copied_room_unlocked_halves, 35, &mut h);
        unordered_map_digest(&f.transform_count, 36, &mut h);
        unordered_map_digest(&f.mutation_count, 37, &mut h);
        unordered_set_digest(&f.phased_out, 38, &mut h);
        unordered_map_digest(&f.phased_out_under_controller, 39, &mut h);
        unordered_map_digest(&f.phased_out_under_departed_until_turn, 40, &mut h);
        unordered_set_digest(&f.indirectly_phased_out, 41, &mut h);
        if !f.phase_out_holds_by_source.is_empty() {
            42u64.hash(&mut h);
            f.phase_out_holds_by_source.len().hash(&mut h);
        }
        unordered_set_digest(&f.tap_on_held_phase_in, 43, &mut h);
        unordered_set_digest(&f.phase_out_holds_release_on_untap, 44, &mut h);
        unordered_map_digest(&f.phase_out_holds_until_visit_roll, 45, &mut h);
        unordered_map_digest(&f.phase_out_holds_until_nth_spell, 46, &mut h);
        if !f.phased_out_with_source.is_empty() {
            47u64.hash(&mut h);
            f.phased_out_with_source.len().hash(&mut h);
        }
        unordered_map_digest(&f.phase_out_holds_until_end_of_turn, 48, &mut h);
        h.finish()
    }

    /// The battlefield flags (tapped, summoning-sick, damage, phasing and the
    /// rest) as `digest` reads their `Debug` form.
    pub(crate) fn battlefield_flags_digest(&self, digest: impl FnOnce(&dyn std::fmt::Debug) -> u64) -> u64 {
        digest(self.battlefield_flags.as_ref())
    }

    /// Whether a retained derivation read a life total or this turn's life
    /// and damage records. Complete only once every object has been derived
    /// (`derive_every_object_once`).
    pub(crate) fn derived_state_read_life(&self) -> bool {
        self.runtime_cache.derived_state_read_life.get()
            || crate::incremental::derived_life_read_in_progress()
    }

    /// Derive every object once per clean state, so the recorded reads cover
    /// every derivation a later query could make. False when the state is
    /// not clean: nothing can be concluded from its flags then.
    /// Whether an effect now in force may read what a mana activation records
    /// in this turn's history: its activation and production records, as a
    /// filter ("an ability of which was activated this turn"), a condition
    /// or a value. Unlike tapped state, pools and life totals, the turn
    /// records have no single read path to observe, so this is the static
    /// reading of every generated effect, where an unrecognized condition or
    /// value counts as a reader.
    fn effects_in_force_may_read_activation_records(&self) -> bool {
        self.cached_continuous_effects_snapshot_arc()
            .iter()
            .any(Self::continuous_effect_is_tap_sensitive)
            || self.derived_state_may_read_turn_history()
    }

    pub(crate) fn derive_every_object_once(&self) -> bool {
        if !self.continuous_state_is_clean() {
            return false;
        }
        let context = self.runtime_cache.continuous_context_revision.get();
        if self.runtime_cache.mana_sensitivity_prewarmed.get() != Some(context) {
            let ids: Vec<_> = self.objects_map().keys().copied().collect();
            self.prewarm_calculated_characteristics(&ids);
            if !self.continuous_state_is_clean() {
                return false;
            }
            self.runtime_cache.mana_sensitivity_prewarmed.set(Some(context));
        }
        true
    }

    pub(crate) fn mana_activation_may_change_derived_state(&self) -> bool {
        if !self.continuous_effects_are_tap_sensitive() {
            return false;
        }
        // A derivation not made yet has recorded nothing.
        if exact_mana_sensitivity_disabled() || !self.derive_every_object_once() {
            return true;
        }
        self.derived_state_read_tapped()
            || self.runtime_cache.derived_state_read_mana.get()
            || self.effects_in_force_may_read_activation_records()
    }

    /// Ends a hold. The state stays clean only if the activation added or
    /// removed no continuous effect and stayed in the same turn context;
    /// otherwise it is invalidated now.
    pub(crate) fn release_continuous_state_hold(&self) {
        if !self.runtime_cache.continuous_state_hold.replace(false) {
            return;
        }
        if self.runtime_cache.continuous_state_revision.get()
            != self.effect_store.continuous_effects.revision()
            || !self.cached_continuous_turn_state_matches_current()
            // A derivation made during the hold saw the activation half done.
            || self.derived_state_read_tapped()
            || self.runtime_cache.derived_state_read_mana.get()
        {
            self.mark_continuous_state_dirty();
            return;
        }
        // The pool changed and nothing else on the players did.
        *self.runtime_cache.observed_players.borrow_mut() = Some(self.players.cursor());
    }

    /// Restores the cached continuous state after a mana activation that only
    /// tapped a source and added mana, when no continuous effect can observe
    /// either. Returns whether the cache was retained.
    ///
    /// The caller must have started from a clean state and must know the
    /// activation had no other game effect; see `mana_ability_is_undo_safe`.
    pub(crate) fn retain_continuous_state_after_mana_activation(&self) -> bool {
        // Static rule evaluators can retain tapped-state dependencies without
        // generating a continuous effect (for example, a lasting designation
        // whose threshold has not yet been met). Do not erase that invalidation.
        if self.derived_state_read_tapped()
            || self.runtime_cache.derived_tap_reads_before_dirty.get()
            || (self.continuous_effects_are_tap_sensitive()
                && (exact_mana_sensitivity_disabled()
                    || self.runtime_cache.derived_state_read_mana.get()
                    || self.runtime_cache.derived_mana_reads_before_dirty.get()
                    || self.effects_in_force_may_read_activation_records()))
        {
            return false;
        }
        if self.runtime_cache.continuous_state_revision.get()
            != self.effect_store.continuous_effects.revision()
            || !self.cached_continuous_turn_state_matches_current()
        {
            return false;
        }
        // The caller proved that player mutations only changed mana. Observe
        // that cursor too, or the next characteristic query rediscovers the
        // same mutation and immediately invalidates the retained state.
        *self.runtime_cache.observed_players.borrow_mut() = Some(self.players.cursor());
        self.runtime_cache.continuous_state_dirty.set(false);
        // Nothing was rederived, so the retained state keeps its recorded reads.
        let before = self.runtime_cache.derived_tap_reads_before_dirty.replace(false);
        let read = &self.runtime_cache.derived_state_read_tapped;
        read.set(read.get() | before);
        let before = self.runtime_cache.derived_mana_reads_before_dirty.replace(false);
        let read = &self.runtime_cache.derived_state_read_mana;
        read.set(read.get() | before);
        let before = self.runtime_cache.derived_life_reads_before_dirty.replace(false);
        let read = &self.runtime_cache.derived_state_read_life;
        read.set(read.get() | before);
        if self.runtime_cache.derived_stack_reads_before_dirty.replace(false) {
            self.stack.note_derived_read();
        }
        true
    }

    fn cached_continuous_effects_are_turn_context_sensitive(&self) -> bool {
        let revision = self.effect_store.continuous_effects.revision();
        if let Some((cached_revision, sensitive)) = self.runtime_cache.turn_sensitivity.get()
            && cached_revision == revision
        {
            return sensitive;
        }
        let sensitive = self
            .cached_continuous_effects_snapshot_arc()
            .iter()
            .any(Self::continuous_effect_is_turn_context_sensitive);
        self.runtime_cache
            .turn_sensitivity
            .set(Some((revision, sensitive)));
        sensitive
    }

    /// History is staged after an instruction's physical mutations. A query
    /// made during those mutations may already have warmed characteristics, so
    /// invalidate history-reading conditions, selectors, and numeric modifiers
    /// at publication as well. Fixed bonuses can still depend on turn history.
    fn invalidate_continuous_history_modifiers(&self) {
        // Results computed while the state was already dirty (an
        // instruction's own mid-mutation queries) are cached under the
        // current context revision. A newly published history record must
        // retire them too, or a "cards you've drawn this turn" value keeps
        // the pre-publication count (CR 613.1: continuous effects are
        // reevaluated against the current game state).
        if self.runtime_cache.continuous_state_dirty.get() {
            self.mark_continuous_state_dirty();
            return;
        }
        if !self.runtime_cache.continuous_state_dirty.get()
            && self.derived_state_may_read_turn_history()
        {
            self.mark_continuous_state_dirty();
        }
    }

    /// Whether any retained derivation may read turn history: the rule a
    /// published history record itself is invalidated by.
    fn derived_state_may_read_turn_history(&self) -> bool {
        self
                .cached_continuous_effects_snapshot_arc()
                .iter()
                .any(|effect| effect
                    .condition
                    .as_ref()
                    .is_some_and(Self::condition_may_read_turn_history)
                    || Self::effect_target_is_turn_context_sensitive(&effect.applies_to)
                    || Self::modification_is_turn_context_sensitive(&effect.modification))
                // A lasting static designation may read history without
                // producing any continuous effect until its clauses are met.
                // Only a permanent with such a static, printed or granted,
                // is worth a characteristic read.
                || (self.battlefield_may_hold_history_designation()
                    && self.battlefield.iter().copied().any(|id| {
                    self.current_characteristics(id).is_some_and(|characteristics| {
                        characteristics.static_abilities.iter().any(|ability| {
                            matches!(ability.keyword_marker_mechanic(), Some(
                                ironsmith_core::KeywordMarkerMechanic::PermanentCountGrantsDesignation {
                                    history_requirements, ..
                                }
                            ) if !history_requirements.is_empty())
                        })
                    })
                }))
    }

    pub(crate) fn static_is_history_designation(ability: &crate::static_abilities::StaticAbility) -> bool {
        matches!(ability.keyword_marker_mechanic(), Some(
            ironsmith_core::KeywordMarkerMechanic::PermanentCountGrantsDesignation {
                history_requirements, ..
            }
        ) if !history_requirements.is_empty())
    }

    /// `false` proves no permanent's current characteristics hold a
    /// history-gated designation: no object has one of its own (summary) and
    /// no continuous effect could grant or copy one onto it.
    fn battlefield_may_hold_history_designation(&self) -> bool {
        !self.commander_tracking.merged_permanents.is_empty()
            || self.board_static_summary().history_designation
            || self.static_ability_may_be_granted(&Self::static_is_history_designation)
    }

    /// Whether publishing a turn-history record can change `condition`.
    /// Fails safe: only conditions known to read nothing but current game
    /// state (zones, counters, designations, tapped/attached status, whose
    /// turn it is) answer `false`; every other condition stays a dependency.
    fn condition_may_read_turn_history(condition: &crate::ConditionExpr) -> bool {
        use crate::ConditionExpr;
        match condition {
            ConditionExpr::And(left, right) | ConditionExpr::Or(left, right) => {
                Self::condition_may_read_turn_history(left)
                    || Self::condition_may_read_turn_history(right)
            }
            ConditionExpr::Not(inner) => Self::condition_may_read_turn_history(inner),
            ConditionExpr::PlayerHasCardTypesInGraveyardOrMore { player, .. }
            | ConditionExpr::PlayerIsMonarch { player, .. }
            | ConditionExpr::PlayerHasCitysBlessing { player, .. }
            | ConditionExpr::PlayerCardsInHandOrMore { player, .. }
            | ConditionExpr::PlayerCardsInHandOrFewer { player, .. }
            | ConditionExpr::PlayerHasPoisonCountersOrMore { player, .. } => {
                Self::player_filter_is_turn_context_sensitive(player)
            }
            ConditionExpr::PlayerGraveyardHasCardsAtLeast { .. }
            | ConditionExpr::YourTurn
            | ConditionExpr::LifeTotalOrLess(_)
            | ConditionExpr::LifeTotalOrGreater(_)
            | ConditionExpr::CardsInHandOrMore(_)
            | ConditionExpr::SourceIsTapped
            | ConditionExpr::SourceIsUntapped
            | ConditionExpr::SourceIsEquipped
            | ConditionExpr::SourceIsEnchanted
            | ConditionExpr::SourceIsFaceDown
            | ConditionExpr::SourceIsInZone(_)
            | ConditionExpr::SourceHasNoCounter(_)
            | ConditionExpr::SourceHasCounterAtLeast { .. }
            | ConditionExpr::SourceHasCountersAtLeast(_)
            | ConditionExpr::SourceClassLevelAtLeast(_)
            | ConditionExpr::EnchantedPermanentIsCreature
            | ConditionExpr::EnchantedPermanentIsLand
            | ConditionExpr::EnchantedPermanentIsEquipment
            | ConditionExpr::EnchantedPermanentIsVehicle
            | ConditionExpr::EquippedCreatureTapped
            | ConditionExpr::EquippedCreatureUntapped
            | ConditionExpr::YouControlCommander
            // The source's own casting receipt, kept on the object (or its
            // last-known snapshot) and compared with the turn number.
            | ConditionExpr::ThisSpellPaidLabel(_)
            | ConditionExpr::ThisSpellWasKicked => false,
            ConditionExpr::ValueComparison { left, right, .. } => {
                Self::value_may_read_turn_history(left) || Self::value_may_read_turn_history(right)
            }
            // Counts over current zones, attachments and counters.
            ConditionExpr::CountComparison { count, .. } => {
                use ironsmith_core::AnthemCountExpression as Count;
                match count {
                    Count::MatchingFilter(filter)
                    | Count::GreatestManaValueAmong(filter)
                    | Count::AttachedToSource(filter)
                    | Count::AttachedToAffected(filter) => {
                        Self::object_filter_is_turn_context_sensitive(filter)
                    }
                    Count::GraveyardsWithAtLeastCards { .. }
                    | Count::ColorsOfAffected
                    | Count::CountersOnSource(_)
                    | Count::CountersOnAffected(_) => false,
                    _ => true,
                }
            }
            ConditionExpr::AttachmentCount { attachment, host, .. } => {
                Self::object_filter_is_turn_context_sensitive(attachment)
                    || match host {
                        ironsmith_core::AttachmentConditionHost::Source
                        | ironsmith_core::AttachmentConditionHost::SourceAttachedObject => false,
                        ironsmith_core::AttachmentConditionHost::Matching(filter) => {
                            Self::object_filter_is_turn_context_sensitive(filter)
                        }
                    }
            }
            ConditionExpr::YouControl(filter)
            | ConditionExpr::OpponentControls(filter)
            | ConditionExpr::SourceMatches(filter)
            | ConditionExpr::AttachedToSourceMatches(filter) => {
                Self::object_filter_is_turn_context_sensitive(filter)
            }
            _ => true,
        }
    }

    /// `condition_may_read_turn_history` for a value: only values known to
    /// be computed from current zones, life totals and counters answer `false`.
    fn value_may_read_turn_history(value: &crate::effect::Value) -> bool {
        use crate::effect::Value;
        match value {
            Value::Fixed(_) => false,
            Value::SurfaceHinted { value, .. }
            | Value::Scaled(value, _)
            | Value::DividedRoundedDown(value, _)
            | Value::HalfRoundedDown(value) => Self::value_may_read_turn_history(value),
            Value::Add(left, right) | Value::Min(left, right) => {
                Self::value_may_read_turn_history(left) || Self::value_may_read_turn_history(right)
            }
            Value::Count(filter) | Value::CountScaled(filter, _) => {
                Self::object_filter_is_turn_context_sensitive(filter)
            }
            Value::LifeTotal(player)
            | Value::CardsInHand(player)
            | Value::CardsInLibrary(player)
            | Value::CardsInGraveyard(player)
            | Value::CardTypesInGraveyard(player) => {
                Self::player_filter_is_turn_context_sensitive(player)
            }
            _ => true,
        }
    }

    fn continuous_effect_is_turn_context_sensitive(effect: &ContinuousEffect) -> bool {
        !matches!(effect.duration, Until::Forever)
            || effect.condition.is_some()
            || Self::effect_target_is_turn_context_sensitive(&effect.applies_to)
            || Self::modification_is_turn_context_sensitive(&effect.modification)
    }

    fn effect_target_is_turn_context_sensitive(target: &EffectTarget) -> bool {
        match target {
            EffectTarget::Filter(filter) => Self::object_filter_is_turn_context_sensitive(filter),
            _ => false,
        }
    }

    fn modification_is_turn_context_sensitive(modification: &Modification) -> bool {
        match modification {
            Modification::SetPower { value, .. } | Modification::SetToughness { value, .. } => {
                Self::value_is_turn_context_sensitive(value)
            }
            Modification::SetPowerToughness {
                power, toughness, ..
            }
            | Modification::ModifyPowerToughnessValue { power, toughness } => {
                Self::value_is_turn_context_sensitive(power)
                    || Self::value_is_turn_context_sensitive(toughness)
            }
            _ => false,
        }
    }

    fn value_is_turn_context_sensitive(value: &crate::effect::Value) -> bool {
        match value {
            crate::effect::Value::SurfaceHinted { value, .. }
            | crate::effect::Value::Scaled(value, _)
            | crate::effect::Value::DividedRoundedDown(value, _)
            | crate::effect::Value::HalfRoundedDown(value) => {
                Self::value_is_turn_context_sensitive(value)
            }
            crate::effect::Value::Add(left, right) | crate::effect::Value::Min(left, right) => {
                Self::value_is_turn_context_sensitive(left)
                    || Self::value_is_turn_context_sensitive(right)
            }
            crate::effect::Value::Count(filter)
            | crate::effect::Value::CountScaled(filter, _)
            | crate::effect::Value::GreatestCount(filter)
            | crate::effect::Value::LeastCount(filter)
            | crate::effect::Value::GreatestSharedCreatureTypeCount(filter)
            | crate::effect::Value::GreatestSharedNameCount(filter)
            | crate::effect::Value::CardTypesSharedByAll(filter)
            | crate::effect::Value::TotalPower(filter)
            | crate::effect::Value::TotalToughness(filter)
            | crate::effect::Value::TotalManaValue(filter)
            | crate::effect::Value::GreatestPower(filter)
            | crate::effect::Value::GreatestToughness(filter)
            | crate::effect::Value::GreatestManaValue(filter)
            | crate::effect::Value::LeastPower(filter)
            | crate::effect::Value::LeastToughness(filter)
            | crate::effect::Value::LeastManaValue(filter)
            | crate::effect::Value::BasicLandTypesAmong(filter)
            | crate::effect::Value::CreatureTypesAmong(filter)
            | crate::effect::Value::PlaneswalkerTypesAmong(filter)
            | crate::effect::Value::SubtypesAmong { filter, .. }
            | crate::effect::Value::PermanentTypesAmong(filter)
            | crate::effect::Value::CardTypesAmong(filter)
            | crate::effect::Value::ColorsAmong(filter)
            | crate::effect::Value::DistinctNames(filter)
            | crate::effect::Value::DistinctManaValues(filter)
            | crate::effect::Value::DistinctManaCosts(filter)
            | crate::effect::Value::UnlockedDoorsAmong(filter)
            | crate::effect::Value::DistinctPowers(filter)
            | crate::effect::Value::StaticAbilitiesAmong { filter, .. } => {
                Self::object_filter_is_turn_context_sensitive(filter)
            }
            crate::effect::Value::PlayersWhoControl { players, filter }
            | crate::effect::Value::PlayersWhoControlMoreThanYou { players, filter }
            | crate::effect::Value::PlayersWhoControlAtLeastMoreThanYou {
                players, filter, ..
            } => {
                Self::player_filter_is_turn_context_sensitive(players)
                    || Self::object_filter_is_turn_context_sensitive(filter)
            }
            crate::effect::Value::DamageHistory(_)
            | crate::effect::Value::TurnHistoryCount(_)
            | crate::effect::Value::CreaturesDiedThisTurn
            | crate::effect::Value::CreaturesDiedThisTurnControlledBy(_)
            | crate::effect::Value::PlayersBeingAttacked
            | crate::effect::Value::LifeTotalAsTurnBegan(_)
            | crate::effect::Value::LifeGainedThisTurn(_)
            | crate::effect::Value::LifeLostThisTurn(_)
            | crate::effect::Value::CardsDiscardedThisTurn(_)
            | crate::effect::Value::AttractionsVisitedThisTurn(_)
            | crate::effect::Value::DamageDealtToPlayersThisTurn(_)
            | crate::effect::Value::NoncombatDamageDealtToPlayersThisTurn(_)
            | crate::effect::Value::NoncombatDamageDealtBySourcesControlledThisTurn { .. }
            | crate::effect::Value::MaxCardsDrawnThisTurn(_)
            | crate::effect::Value::MaxDiceRolledThisTurn(_)
            | crate::effect::Value::LandsEnteredBattlefieldThisTurn(_)
            | crate::effect::Value::SpellsCastThisTurn(_)
            | crate::effect::Value::SpellsCastBeforeThisTurn(_)
            | crate::effect::Value::SpellsCastThisTurnMatching { .. }
            | crate::effect::Value::TotalManaValueOfSpellsCastThisTurnMatching { .. }
            | crate::effect::Value::CommanderCastCount(_)
            | crate::effect::Value::CommandersCastFromCommandZoneBy(_)
            | crate::effect::Value::CommanderColorIdentityColors(_)
            | crate::effect::Value::ThisAbilityResolvedThisTurnCount | crate::effect::Value::ThisAbilityManaProductionCountThisTurn
            | crate::effect::Value::SourceRegeneratedThisTurnCount
            | crate::effect::Value::SpellsOrAbilitiesThatMadePilesOrGuessesThisTurn
            | crate::effect::Value::DamageDealtThisTurnByTaggedSpellCast(_) => true,
            crate::effect::Value::CountPlayers(player)
            | crate::effect::Value::CountPlayersWithCardsInHandAtLeast(player, _)
            | crate::effect::Value::CountPlayersWithCardsInLibraryAtMost(player, _)
            | crate::effect::Value::CountPlayersWithCardsInGraveyardAtLeast(player, _)
            | crate::effect::Value::CountPlayersWithPoisonCountersAtLeast(player, _)
            | crate::effect::Value::PartySize(player)
            | crate::effect::Value::LifeTotal(player)
            | crate::effect::Value::MaximumLifeTotal(player) | crate::effect::Value::MinimumLifeTotal(player)
            | crate::effect::Value::CountPlayersBelowHalfStartingLifeTotal(player)
            | crate::effect::Value::LifeTotalDifference(player)
            | crate::effect::Value::UnspentMana(player)
            | crate::effect::Value::Speed(player)
            | crate::effect::Value::StartingLifeTotal(player)
            | crate::effect::Value::StartingDeckSize(player)
            | crate::effect::Value::HalfLifeTotalRoundedUp(player)
            | crate::effect::Value::HalfLifeTotalRoundedDown(player)
            | crate::effect::Value::HalfStartingLifeTotalRoundedUp(player)
            | crate::effect::Value::HalfStartingLifeTotalRoundedDown(player)
            | crate::effect::Value::CardsInHand(player)
            | crate::effect::Value::CardsInLibrary(player)
            | crate::effect::Value::DevotionToChosenColor(player)
            | crate::effect::Value::MaxCardsInHand(player)
            | crate::effect::Value::MaxSpeed(player)
            | crate::effect::Value::CardsInGraveyard(player)
            | crate::effect::Value::CardTypesInGraveyard(player)
            | crate::effect::Value::Devotion { player, .. }
            | crate::effect::Value::DevotionToColors { player, .. } => {
                Self::player_filter_is_turn_context_sensitive(player)
            }
            _ => false,
        }
    }

    fn object_filter_is_turn_context_sensitive(filter: &crate::target::ObjectFilter) -> bool {
        filter.cast_this_turn
            || filter.first_spell_cast_each_turn
            || filter.spell_cast_ordinal_each_turn.is_some()
            || filter.spell_cast_minimum_each_turn.is_some()
            || filter.mana_from_source_spent_to_cast.is_some()
            || filter.attacking
            || filter.attacked_this_turn
            || filter.attacked_player_this_turn.is_some()
            || filter.didnt_attack_this_turn
            || filter.attacked_during_controllers_last_turn
            || filter.could_have_attacked_this_turn
            || filter.nonattacking
            || filter.enlist_eligible
            || filter.blocking
            || filter.nonblocking
            || filter.blocked
            || filter.blocked_by.is_some()
            || filter.blocked_by_source
            || filter.crewed_by_source_this_turn
            || filter.tapped_to_pay_for_source_abilities_this_turn
            || filter.blocked_or_was_blocked_by_this_turn.is_some()
            || filter.unblocked
            || filter.is_target_object
            || filter.in_combat_with_source
            || filter.attacking_same_defender_as_source
            || filter.could_be_enchanted_by_source
            || filter.in_combat_with.is_some()
            || filter.entered_since_your_last_turn_ended
            || filter.controlled_continuously_since_turn_began.is_some()
            || filter.didnt_enter_battlefield_this_turn
            || filter.entered_battlefield_this_turn
            || filter.turned_face_up_this_turn
            || filter.entered_graveyard_this_turn
            || filter.entered_graveyard_from_battlefield_this_turn
            || filter.entered_graveyard_from_library_this_turn
            || filter.entered_graveyard_not_from_battlefield_this_turn
            || filter.not_put_into_graveyard_this_combat
            || filter.milled_into_graveyard_this_turn
            || filter.surveilled_this_turn
            || filter.fought_this_turn
            || filter.counters_put_on_this_turn.is_some()
            || filter.counter_source_history.is_some()
            || filter.assimilated_with_source
            || filter.was_dealt_damage_this_turn
            || filter.dealt_damage_this_turn
            || filter.dealt_damage_by_source_this_turn.is_some()
            || filter.was_dealt_damage_by_source_this_game
            || filter.drawn_this_turn
            || filter.last_drawn_this_turn.is_some()
            || Self::player_filter_option_is_turn_context_sensitive(filter.controller.as_ref())
            || Self::player_filter_option_is_turn_context_sensitive(filter.cast_by.as_ref())
            || Self::player_filter_option_is_turn_context_sensitive(filter.owner.as_ref())
            || Self::player_filter_option_is_turn_context_sensitive(filter.targets_player.as_ref())
            || Self::player_filter_option_is_turn_context_sensitive(
                filter.targets_only_player.as_ref(),
            )
            || Self::player_filter_option_is_turn_context_sensitive(
                filter
                    .attacking_player_or_planeswalker_controlled_by
                    .as_ref(),
            )
            || Self::player_filter_option_is_turn_context_sensitive(filter.protected_by.as_ref())
            || Self::player_filter_option_is_turn_context_sensitive(
                filter.attached_to_player.as_ref(),
            )
            || filter
                .attached_to_object
                .as_deref()
                .is_some_and(Self::object_filter_is_turn_context_sensitive)
            || filter
                .blocked_or_was_blocked_by_this_turn
                .as_deref()
                .is_some_and(Self::object_filter_is_turn_context_sensitive)
            || Self::player_filter_option_is_turn_context_sensitive(
                filter.entered_battlefield_controller.as_ref(),
            )
            || filter
                .counters_put_on_this_turn
                .as_ref()
                .is_some_and(|constraint| {
                    Self::player_filter_option_is_turn_context_sensitive(Some(
                        &constraint.source_controller,
                    ))
                })
            || Self::player_filter_option_is_turn_context_sensitive(
                filter.discarded_or_cycled_this_turn_by.as_ref(),
            )
            || Self::player_filter_option_is_turn_context_sensitive(
                filter.dealt_damage_to_player_this_turn.as_ref(),
            )
            || filter
                .targets_object
                .as_deref()
                .is_some_and(Self::object_filter_is_turn_context_sensitive)
            || filter
                .targets_only_object
                .as_deref()
                .is_some_and(Self::object_filter_is_turn_context_sensitive)
            || filter
                .no_shared_creature_types_with
                .iter()
                .any(Self::object_filter_is_turn_context_sensitive)
            || filter
                .characteristic_relations
                .iter()
                .any(|relation| Self::object_filter_is_turn_context_sensitive(&relation.comparison))
            || filter
                .any_of
                .iter()
                .any(Self::object_filter_is_turn_context_sensitive)
    }

    fn player_filter_option_is_turn_context_sensitive(
        filter: Option<&crate::target::PlayerFilter>,
    ) -> bool {
        filter.is_some_and(Self::player_filter_is_turn_context_sensitive)
    }

    fn player_filter_is_turn_context_sensitive(filter: &crate::target::PlayerFilter) -> bool {
        match filter {
            crate::target::PlayerFilter::Active
            | crate::target::PlayerFilter::Attacking
            | crate::target::PlayerFilter::Defending
            | crate::target::PlayerFilter::CastCardTypeThisTurn(_)
            | crate::target::PlayerFilter::TurnHistory(_)
            | crate::target::PlayerFilter::AttackedBySourceThisTurn => true,
            crate::target::PlayerFilter::WasDealtDamageBySourceThisGame { .. }
            | crate::target::PlayerFilter::LostLifeThisTurn { .. } => true,
            crate::target::PlayerFilter::WasDealtCombatDamageByDistinctSourcesThisTurn {
                ..
            } => true,
            crate::target::PlayerFilter::QuantityGreaterThanPlayer { base, other, .. } => {
                Self::player_filter_is_turn_context_sensitive(base)
                    || Self::player_filter_is_turn_context_sensitive(other)
            }
            crate::target::PlayerFilter::CardsInHandAtLeastMoreThanYou { base, .. }
            | crate::target::PlayerFilter::HasMoreLifeThanYou { base }
            | crate::target::PlayerFilter::MostLifeTiedAmong { base }
            | crate::target::PlayerFilter::OpponentOf(base)
            | crate::target::PlayerFilter::PlayerToLeftOf(base)
            | crate::target::PlayerFilter::MaxSpeed { base, .. }
            | crate::target::PlayerFilter::Target(base) => {
                Self::player_filter_is_turn_context_sensitive(base)
            }
            crate::target::PlayerFilter::Excluding { base, excluded } => {
                Self::player_filter_is_turn_context_sensitive(base)
                    || Self::player_filter_is_turn_context_sensitive(excluded)
            }
            _ => false,
        }
    }

    /// Set the deterministic RNG seed for this match.
    pub fn set_random_seed(&mut self, seed: u64) {
        self.runtime_cache
            .random_state
            .set(Self::normalize_random_seed(seed));
    }

    /// Return the current deterministic RNG state.
    pub fn random_seed(&self) -> u64 {
        self.runtime_cache.random_state.get()
    }

    /// Return the count of irreversible random gameplay operations that have occurred.
    pub fn irreversible_random_count(&self) -> u64 {
        self.runtime_cache.irreversible_random_count.get()
    }

    pub fn crypto_audit_checkpoint(&self) -> usize {
        self.runtime_cache.hidden_info_audit_log.borrow().len()
    }

    pub fn crypto_audit_operations_since(&self, checkpoint: usize) -> Vec<HiddenInfoOperation> {
        let log = self.runtime_cache.hidden_info_audit_log.borrow();
        if checkpoint >= log.len() {
            return Vec::new();
        }
        log.iter().skip(checkpoint).cloned().collect()
    }

    fn push_hidden_info_operation(&self, operation: HiddenInfoOperation) {
        self.runtime_cache
            .hidden_info_audit_log
            .borrow_mut()
            .push_back(operation);
    }

    /// Queue a physical coin face; the flip still consumes its normal randomness.
    pub fn force_next_coin_flip(&mut self, face: ironsmith_core::CoinFace) {
        self.runtime_cache.replay_inputs()
            .forced_coin_flips
            .borrow_mut()
            .push_back(face);
    }

    pub(crate) fn take_forced_coin_flip(&self) -> Option<ironsmith_core::CoinFace> {
        self.runtime_cache.replay.get()?
            .forced_coin_flips
            .borrow_mut()
            .pop_front()
    }

    /// Queue a deterministic die result for test harnesses that mirror external fixtures.
    pub fn force_next_die_roll(&mut self, result: u32) {
        self.runtime_cache.replay_inputs()
            .forced_die_rolls
            .borrow_mut()
            .push_back(result);
    }

    /// Consume a queued die result, if one was supplied by a test harness.
    pub fn take_forced_die_roll(&self) -> Option<u32> {
        self.runtime_cache.replay.get()?.forced_die_rolls.borrow_mut().pop_front()
    }

    /// Queue transcript-derived random seeds supplied by the multiplayer audit
    /// protocol. These seeds are consumed before deterministic local RNG output.
    pub fn queue_transcript_random_seeds<I>(&self, seeds: I)
    where
        I: IntoIterator<Item = u64>,
    {
        self.runtime_cache.replay_inputs()
            .transcript_random_seeds
            .borrow_mut()
            .extend(seeds.into_iter().map(Self::normalize_random_seed));
    }

    /// Queue an externally verified library order for the next shuffle of that
    /// player's library. The order is expressed in the same object-id space as
    /// the matching transcript requirement; at shuffle time it is localized to
    /// the live pre-shuffle library by before-order position.
    pub fn queue_transcript_library_shuffle_order(
        &self,
        player: PlayerId,
        before_order: Vec<ObjectId>,
        after_order: Vec<ObjectId>,
    ) {
        if before_order.is_empty() || before_order.len() != after_order.len() {
            return;
        }
        self.runtime_cache.replay_inputs()
            .transcript_library_shuffle_orders
            .borrow_mut()
            .push_back(TranscriptLibraryShuffleOrder {
                player,
                before_order,
                after_order,
            });
    }

    fn take_transcript_library_shuffle_order(
        &self,
        player: PlayerId,
    ) -> Option<TranscriptLibraryShuffleOrder> {
        let mut orders = self
            .runtime_cache.replay.get()?
            .transcript_library_shuffle_orders
            .borrow_mut();
        let index = orders.iter().position(|order| order.player == player)?;
        orders.remove(index)
    }

    fn record_irreversible_random(&self) -> (u64, u64) {
        let before = self.runtime_cache.irreversible_random_count.get();
        let after = before.wrapping_add(1);
        self.runtime_cache.irreversible_random_count.set(after);
        (before, after)
    }

    /// Advance the deterministic RNG and return the next 64 random bits.
    pub fn next_random_u64(&self) -> u64 {
        if let Some(seed) = self.runtime_cache.replay.get()
            .and_then(|inputs| inputs.transcript_random_seeds.borrow_mut().pop_front())
        {
            self.runtime_cache.random_state.set(seed);
            return seed;
        }
        let mut z = self
            .runtime_cache
            .random_state
            .get()
            .wrapping_add(0x9e37_79b9_7f4a_7c15);
        self.runtime_cache.random_state.set(z);
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// Shuffle a slice using the deterministic match RNG.
    pub fn shuffle_slice<T>(&self, values: &mut [T]) {
        let (random_count_before, random_count_after) = self.record_irreversible_random();
        let mut rng = ChaCha12Rng::seed_from_u64(self.next_random_u64());
        values.shuffle(&mut rng);
        self.push_hidden_info_operation(HiddenInfoOperation::FairRandom {
            random_count_before,
            random_count_after,
            reason: "runtime consumed irreversible random output".to_string(),
        });
    }

    /// Shuffle a player's library using the deterministic match RNG.
    pub(crate) fn record_simultaneous_library_placement(&mut self, card: ObjectId, position: crate::effects::cards::LibraryCardPosition) {
        if !self.object(card).is_some_and(|object| object.zone == Zone::Library) { return; }
        if let Some(batch) = self.simultaneous_action_batch() {
            self.auxiliary_tracking_mut().simultaneous_library_placements.entry(batch).or_default().push((card, position));
        }
    }

    pub fn shuffle_player_library(&mut self, player_id: PlayerId) {
        let placements = self.auxiliary_tracking.simultaneous_action_scope
            .and_then(|scope| scope.batch)
            .and_then(|batch| self.auxiliary_tracking.simultaneous_library_placements.get(&batch))
            .cloned().unwrap_or_default();
        let retained = self.player(player_id).map(|player| player.library.iter().copied().enumerate()
            .filter(|(_, card)| placements.iter().any(|(placed, _)| placed == card)).collect::<Vec<_>>()).unwrap_or_default();
        if retained.is_empty() {
            self.shuffle_player_library_random_part(player_id);
            return;
        }
        // CR 701.24g: randomize the complement of the cards whose positions
        // belong to this same action. Internal staging of shuffled cards is
        // not a specified placement and never enters this set.
        self.randomize_library_around_fixed_positions(
            player_id,
            &retained,
            "simultaneous specified library positions retained during shuffle",
        );
        // Reapply the authored placements in the already chosen order against
        // the completed library, including every newly shuffled arrival.
        for (card, position) in placements {
            use crate::effects::cards::LibraryCardPosition;
            match position {
                LibraryCardPosition::Top => { self.move_library_card_to_top(player_id, card, "simultaneous top placement after randomization"); }
                LibraryCardPosition::Bottom => { self.move_library_card_to_bottom(player_id, card, "simultaneous bottom placement after randomization"); }
                LibraryCardPosition::NthFromTop(position) => { self.move_library_card_to_nth_from_top(player_id, card, position, "simultaneous fixed placement after randomization"); }
            }
        }
        self.reconcile_library_top_identity();
    }

    /// Randomize every card of `player`'s library except `retained`, given as
    /// (index from the bottom, card) in ascending index order; each retained
    /// card ends at its exact index. The random part is one ordinary library
    /// shuffle of the other cards (a jointly proven ziffle epoch in Verified
    /// mode, which takes any set of ciphertexts, not only a contiguous run).
    fn randomize_library_around_fixed_positions(
        &mut self,
        player_id: PlayerId,
        retained: &[(usize, ObjectId)],
        reason: &str,
    ) {
        let Some(before_order) = self.player(player_id).map(|player| player.library.to_vec()) else {
            return;
        };
        let retained_ids = retained.iter().map(|(_, id)| *id).collect::<HashSet<_>>();
        if let Some(state) = self.player_mut(player_id) {
            state.library.retain(|id| !retained_ids.contains(id));
        }
        self.shuffle_player_library_random_part(player_id);
        let Some(state) = self.player_mut(player_id) else {
            return;
        };
        // Ascending indices: every lower retained card is already back in
        // place when a card is inserted, so each lands at its own index.
        for &(index, card) in retained {
            state.library.insert(index.min(state.library.len()), card);
        }
        let after_order = state.library.to_vec();
        if before_order.last() != after_order.last() {
            self.bump_library_top_revision(player_id);
        }
        self.record_library_reorder(player_id, before_order, after_order, reason);
    }

    /// Randomize the cards of `player`'s library that are not in `retained`;
    /// each retained card keeps its exact position. Retained cards may sit
    /// anywhere, interleaved with the randomized ones.
    pub(crate) fn shuffle_library_retaining_positions(
        &mut self,
        player: PlayerId,
        retained: &[ObjectId],
        reason: &str,
    ) -> bool {
        let Some(library) = self.player(player).map(|player| player.library.to_vec()) else {
            return false;
        };
        let retained_at: Vec<(usize, ObjectId)> = library
            .iter()
            .copied()
            .enumerate()
            .filter(|(_, id)| retained.contains(id))
            .collect();
        let opened = self.open_simultaneous_action();
        self.randomize_library_around_fixed_positions(player, &retained_at, reason);
        self.close_simultaneous_action(opened);
        self.reconcile_library_top_identity();
        true
    }

    fn shuffle_player_library_random_part(&mut self, player_id: PlayerId) {
        self.metadata.library_knowledge.retain(|(_, owner), _| *owner != player_id);
        let (random_count_before, random_count_after) = self.record_irreversible_random();
        let seed = self.next_random_u64();
        let Some(index) = self
            .players
            .iter()
            .position(|player| player.id == player_id)
        else {
            self.push_hidden_info_operation(HiddenInfoOperation::FairRandom {
                random_count_before,
                random_count_after,
                reason: "shuffle requested for missing player".to_string(),
            });
            return;
        };
        let revealed_top = self.revealed_library_top_before_shuffle(player_id);
        let reconciling_reveal = self.runtime_cache.library_top_identity.reconciling;
        self.runtime_cache.library_top_identity.reconciling = true;
        let before_order = self.players[index].library.to_vec();
        let input_commitments = before_order
            .iter()
            .filter_map(|id| {
                self.hidden_card_info(*id).map(|info| {
                    info.public_commitment
                        .clone()
                        .unwrap_or_else(|| info.commitment.clone())
                })
            })
            .collect();
        if self.apply_verified_hidden_library_epoch(player_id, random_count_before) {
            // A verified epoch creates anonymous slots directly. There is no
            // public permutation and no correspondence to retired objects.
        } else if let Some(transcript_order) = self.take_transcript_library_shuffle_order(player_id)
        {
            let mut id_map = HashMap::with_capacity(before_order.len());
            if transcript_order.before_order.len() == before_order.len()
                && transcript_order.after_order.len() == before_order.len()
            {
                for (transcript_id, live_id) in transcript_order
                    .before_order
                    .iter()
                    .copied()
                    .zip(before_order.iter().copied())
                {
                    id_map.insert(transcript_id, live_id);
                }
                let localized_after = transcript_order
                    .after_order
                    .iter()
                    .copied()
                    .filter_map(|id| id_map.get(&id).copied())
                    .collect::<Vec<_>>();
                let before_set = before_order.iter().copied().collect::<HashSet<_>>();
                let after_set = localized_after.iter().copied().collect::<HashSet<_>>();
                if localized_after.len() == before_order.len()
                    && after_set.len() == before_set.len()
                    && before_set.iter().all(|id| after_set.contains(id))
                {
                    self.players[index].library = localized_after.into();
                } else {
                    let mut rng = ChaCha12Rng::seed_from_u64(seed);
                    self.players[index]
                        .library
                        .with_vec_mut(|ids| ids.shuffle(&mut rng));
                }
            } else {
                let mut rng = ChaCha12Rng::seed_from_u64(seed);
                self.players[index]
                    .library
                    .with_vec_mut(|ids| ids.shuffle(&mut rng));
            }
        } else {
            let mut rng = ChaCha12Rng::seed_from_u64(seed);
            self.players[index]
                .library
                .with_vec_mut(|ids| ids.shuffle(&mut rng));
        }
        let after_order = self.players[index].library.to_vec();
        if before_order.last() != after_order.last() {
            self.bump_library_top_revision(player_id);
        }
        self.push_hidden_info_operation(HiddenInfoOperation::LibraryShuffle {
            player: player_id,
            input_commitments,
            before_order,
            after_order,
            random_count_before,
            random_count_after,
        });
        self.runtime_cache.library_top_identity.reconciling = reconciling_reveal;
        // CR 701.20d also applies when the random order happens to leave the
        // revealed card in its original position. Anonymous shuffle epochs
        // may already have replaced this identity, in which case it is gone.
        if let Some(revealed) = revealed_top {
            self.reidentify_reordered_library_card(revealed);
        }
        self.reconcile_library_top_identity();
    }

    fn same_object_multiset(left: &[ObjectId], right: &[ObjectId]) -> bool {
        if left.len() != right.len() {
            return false;
        }
        let mut counts: HashMap<ObjectId, usize> = HashMap::new();
        for &id in left {
            let tally = counts.entry(id).or_default();
            *tally = tally.saturating_add(1);
        }
        for &id in right {
            let Some(count) = counts.get_mut(&id) else {
                return false;
            };
            if *count == 0 {
                return false;
            }
            *count -= 1;
        }
        counts.values().all(|count| *count == 0)
    }

    fn record_library_reorder(
        &self,
        player: PlayerId,
        before_order: Vec<ObjectId>,
        after_order: Vec<ObjectId>,
        reason: impl Into<String>,
    ) {
        if before_order == after_order || !Self::same_object_multiset(&before_order, &after_order) {
            return;
        }
        self.push_hidden_info_operation(HiddenInfoOperation::LibraryReorder {
            player,
            before_order,
            after_order,
            reason: reason.into(),
        });
    }

    pub fn set_player_library_order_with_audit(
        &mut self,
        player: PlayerId,
        after_order: Vec<ObjectId>,
        reason: impl Into<String>,
    ) -> bool {
        let Some(before_order) = self.player(player).map(|player| player.library.to_vec()) else {
            return false;
        };
        if !Self::same_object_multiset(&before_order, &after_order) {
            return false;
        }
        if let Some(player_state) = self.player_mut(player) {
            player_state.library = after_order.clone().into();
        }
        if before_order.last() != after_order.last() {
            self.bump_library_top_revision(player);
        }
        self.record_library_reorder(player, before_order, after_order, reason);
        self.reconcile_library_top_identity();
        true
    }

    /// Temporarily remove a library object from its indexed position while an
    /// atomic zone-change transaction is prepared. This is not a game action
    /// or a reorder; callers must restore the reservation if the transaction
    /// does not commit.
    pub(crate) fn reserve_library_object_position(
        &mut self,
        player: PlayerId,
        object: ObjectId,
    ) -> Option<usize> {
        let index = self.player(player)?.library.position_of(object)?;
        let was_top = self.player(player)?.library.len().checked_sub(1) == Some(index);
        self.player_mut(player)?.library.remove(index);
        if was_top {
            self.bump_library_top_revision(player);
        }
        Some(index)
    }

    /// Restore a library reservation at its original index.
    pub(crate) fn restore_library_object_position(
        &mut self,
        player: PlayerId,
        object: ObjectId,
        index: usize,
    ) -> bool {
        let Some(library) = self.player(player).map(|state| state.library.to_vec()) else {
            return false;
        };
        if library.contains(&object) {
            return false;
        }
        let old_top = library.last().copied();
        let insert_at = index.min(library.len());
        if let Some(state) = self.player_mut(player) {
            state.library.insert(insert_at, object);
        }
        if self
            .player(player)
            .and_then(|state| state.library.last().copied())
            != old_top
        {
            self.bump_library_top_revision(player);
        }
        true
    }

    pub fn move_library_card_to_top(
        &mut self,
        player: PlayerId,
        card: ObjectId,
        reason: impl Into<String>,
    ) -> bool {
        let Some(before_order) = self.player(player).map(|player| player.library.to_vec()) else {
            return false;
        };
        if !before_order.contains(&card) {
            return false;
        }
        let mut after_order: Vec<_> = before_order
            .iter()
            .copied()
            .filter(|id| *id != card)
            .collect();
        after_order.push(card);
        self.set_player_library_order_with_audit(player, after_order, reason)
    }

    pub fn move_library_card_to_bottom(
        &mut self,
        player: PlayerId,
        card: ObjectId,
        reason: impl Into<String>,
    ) -> bool {
        let Some(before_order) = self.player(player).map(|player| player.library.to_vec()) else {
            return false;
        };
        if !before_order.contains(&card) {
            return false;
        }
        let mut after_order = Vec::with_capacity(before_order.len());
        after_order.push(card);
        after_order.extend(before_order.iter().copied().filter(|id| *id != card));
        self.set_player_library_order_with_audit(player, after_order, reason)
    }

    pub fn move_library_card_to_nth_from_top(
        &mut self,
        player: PlayerId,
        card: ObjectId,
        position_from_top: usize,
        reason: impl Into<String>,
    ) -> bool {
        let Some(before_order) = self.player(player).map(|player| player.library.to_vec()) else {
            return false;
        };
        if !before_order.contains(&card) {
            return false;
        }
        let mut after_order: Vec<_> = before_order
            .iter()
            .copied()
            .filter(|id| *id != card)
            .collect();
        let position = position_from_top.max(1);
        let insert_idx = after_order.len().saturating_sub(position - 1);
        after_order.insert(insert_idx, card);
        self.set_player_library_order_with_audit(player, after_order, reason)
    }

    pub fn shuffle_library_except_then_insert_from_top(
        &mut self,
        player: PlayerId,
        cards_in_insert_order: &[ObjectId],
        position_from_top: usize,
        reason: impl Into<String>,
    ) -> bool {
        let Some(before_order) = self.player(player).map(|player| player.library.to_vec()) else {
            return false;
        };
        if cards_in_insert_order.is_empty() {
            self.shuffle_player_library(player);
            return true;
        }
        let selected: Vec<_> = cards_in_insert_order
            .iter()
            .copied()
            .filter(|id| before_order.contains(id))
            .collect();
        if selected.is_empty() {
            self.shuffle_player_library(player);
            return true;
        }
        let selected_set: HashSet<_> = selected.iter().copied().collect();
        let opened = self.open_simultaneous_action();
        if let Some(player_state) = self.player_mut(player) {
            player_state.library.retain(|id| !selected_set.contains(id));
        }
        self.shuffle_player_library(player);
        let after_order = if let Some(player_state) = self.player_mut(player) {
            let position = position_from_top.max(1);
            let insert_idx = player_state.library.len().saturating_sub(position - 1);
            player_state.library.with_vec_mut(|ids| {
                ids.splice(insert_idx..insert_idx, selected.iter().copied());
            });
            player_state.library.to_vec()
        } else {
            self.close_simultaneous_action(opened);
            return false;
        };
        if before_order.last() != after_order.last() {
            self.bump_library_top_revision(player);
        }
        self.record_library_reorder(player, before_order, after_order, reason);
        self.close_simultaneous_action(opened);
        true
    }

    pub fn shuffle_library_except_then_put_on_top(
        &mut self,
        player: PlayerId,
        top_cards_in_push_order: &[ObjectId],
        reason: impl Into<String>,
    ) -> bool {
        self.shuffle_library_except_then_insert_from_top(player, top_cards_in_push_order, 1, reason)
    }

    /// CR 701.20d: a revealed library card that is reordered becomes a new
    /// object in the same library position. A known hidden commitment keeps
    /// its physical identity and records the new public object generation.
    pub(crate) fn reidentify_reordered_library_card(&mut self, old: ObjectId) -> Option<ObjectId> {
        let object = self.object(old).filter(|o| o.zone == Zone::Library)?.clone();
        let owner = object.owner;
        let position = self.player(owner)?.library.iter().position(|id| *id == old)?;
        let hidden = self.hidden_card_info(old).cloned();
        let next_generation = match hidden.as_ref().and_then(|info| info.incarnation) {
            Some(value) => match value.checked_add(1) {
                Some(next) => Some(next),
                None => {
                    self.record_token_resource_failure(&crate::effects::ExecutionError::IncompleteEvidence(
                        "hidden library identity generation is exhausted".into(),
                    ));
                    return None;
                }
            },
            None => None,
        };
        if self.has_open_simultaneous_action() {
            self.runtime_cache.library_top_identity.pending_reorders.insert(old);
            return None;
        }
        let reentrant = self.runtime_cache.library_top_identity.reconciling;
        self.runtime_cache.library_top_identity.reconciling = true;
        let new_id = self.new_object_id();
        self.auxiliary_tracking_mut().hidden_cards.remove(&old);
        self.forget_public_hidden_card_reveal(old);
        self.effect_store.grant_registry.remove_stable_card_grants_for_zone(object.stable_id, Zone::Library);
        self.remove_object(old);
        let mut object = object;
        object.id = new_id;
        self.add_object(object);
        if let Some(player) = self.player_mut(owner) {
            player.library.with_vec_mut(|ids| {
                ids.retain(|id| *id != new_id);
                let position = position.min(ids.len());
                ids.insert(position, new_id);
            });
        }
        if let Some(mut info) = hidden {
            let audit = info.clone();
            info.incarnation = next_generation;
            self.set_hidden_card_info(new_id, info);
            self.hydrate_verified_library_replay_zone(new_id, Zone::Library);
            self.push_hidden_info_operation(HiddenInfoOperation::HiddenMove {
                owner: audit.owner, old_object_id: old, new_object_id: new_id,
                from: Zone::Library, to: Zone::Library, slot: audit.slot, commitment: audit.commitment,
            });
        }
        self.bump_library_top_revision(owner);
        self.runtime_cache.library_top_identity.reconciling = reentrant;
        if !reentrant { self.reconcile_library_top_identity(); }
        Some(new_id)
    }

    /// Generates a new unique object ID.
    pub fn new_object_id(&mut self) -> ObjectId {
        let id = ObjectId::from_raw(self.next_object_id);
        self.next_object_id = self.next_object_id.saturating_add(1);
        id
    }

    pub fn next_object_id_counter(&self) -> u64 {
        self.next_object_id
    }

    pub fn set_next_object_id_counter(&mut self, next_object_id: u64) {
        self.next_object_id = next_object_id.max(1);
    }

    pub fn add_restriction_effect(
        &mut self,
        restriction: crate::effect::Restriction,
        duration: crate::effect::Until,
        source: ObjectId,
        controller: PlayerId,
        iterated_player: Option<PlayerId>,
    ) {
        self.add_restriction_effect_with_tagged_objects(
            restriction,
            duration,
            source,
            controller,
            iterated_player,
            HashMap::new(),
        );
    }

    pub fn add_restriction_effect_with_tagged_objects(
        &mut self,
        restriction: crate::effect::Restriction,
        duration: crate::effect::Until,
        source: ObjectId,
        controller: PlayerId,
        iterated_player: Option<PlayerId>,
        tagged_objects: HashMap<crate::tag::TagKey, Vec<ObjectSnapshot>>,
    ) {
        self.add_restriction_effect_with_start_and_tagged_objects(
            restriction,
            duration,
            source,
            controller,
            iterated_player,
            None,
            tagged_objects,
        );
    }

    pub(crate) fn add_restriction_effect_with_start_and_tagged_objects(
        &mut self,
        restriction: crate::effect::Restriction,
        duration: crate::effect::Until,
        source: ObjectId,
        controller: PlayerId,
        iterated_player: Option<PlayerId>,
        starts_next_turn_of: Option<PlayerId>,
        tagged_objects: HashMap<crate::tag::TagKey, Vec<ObjectSnapshot>>,
    ) {
        let duration = match duration {
            crate::effect::Until::APlayerPlaneswalks { .. } => crate::effect::Until::APlayerPlaneswalks {
                planeswalks_observed: self.planeswalk_count().unwrap_or_default(),
            },
            other => other,
        };
        let expires_end_of_turn = if starts_next_turn_of.is_some()
            && matches!(&duration, crate::effect::Until::EndOfTurn)
        {
            u32::MAX
        } else {
            match &duration {
                // The turn tracker corrects this prediction for turns
                // added or skipped after the restriction starts.
                crate::effect::Until::YourNextTurnEnd => self.next_turn_number_if_player_stayed(controller),
                crate::effect::Until::EndOfTurn => self.turn.turn_number,
                crate::effect::Until::Forever | crate::effect::Until::Perpetual => u32::MAX,
                _ => self.turn.turn_number,
            }
        };

        self.effect_store.continuous_effects.advance_timestamp();
        let timestamp = self.effect_store.continuous_effects.current_timestamp();
        self.effect_store
            .restriction_effects
            .push(RestrictionEffectInstance {
                restriction,
                controller,
                source,
                iterated_player,
                starts_next_turn_of,
                next_turn_object: None,
                starts_in_added_combat: None,
                bound_extra_turn_index: None,
                tagged_objects,
                duration,
                expires_end_of_turn,
                consumed_next_untap: false,
                untap_step_object: None,
                additional_untap_steps: 0,
                timestamp,
            });
    }

    pub(crate) fn activate_restrictions_starting_this_turn(&mut self) {
        let active_players = self.turn_players();
        let current_turn = self.turn.turn_number;
        // Cost rules begin at the turn boundary, before priority or any
        // turn-step actions, without creating a stack object.
        for effect in &mut self.effect_store.temporary_spell_cost_reductions {
            if effect.starts_next_turn_of.is_some_and(|player| active_players.contains(&player)) {
                effect.starts_next_turn_of = None;
                effect.duration = crate::effect::Until::EndOfTurn;
                effect.expires_end_of_turn = current_turn;
            }
        }
        let had_restrictions = !self.effect_store.restriction_effects.is_empty();
        let pending_controllers = self.effect_store.restriction_effects.iter().enumerate()
            .filter_map(|(index, effect)| {
                let object = effect.next_turn_object?;
                Some((index, self.controller_of_id(object)))
            }).collect::<Vec<_>>();
        for (index, controller) in pending_controllers {
            let effect = &mut self.effect_store.restriction_effects[index];
            if let Some(controller) = controller {
                effect.starts_next_turn_of = Some(controller);
            } else {
                effect.starts_next_turn_of = None;
                effect.expires_end_of_turn = current_turn.saturating_sub(1);
            }
        }
        for effect in &mut self.effect_store.restriction_effects {
            if effect
                .starts_next_turn_of
                .is_some_and(|player| active_players.contains(&player))
            {
                effect.next_turn_object = None;
                effect.starts_next_turn_of = None;
                if matches!(effect.duration, crate::effect::Until::EndOfTurn) {
                    effect.expires_end_of_turn = current_turn;
                }
            }
        }
        if had_restrictions {
            self.update_cant_effects();
        }
    }

    /// End existing goad effects without preventing a later effect from goading again.
    pub fn clear_goad(&mut self, creature: ObjectId) {
        if !self
            .object(creature)
            .is_some_and(|object| object.zone == Zone::Battlefield)
        {
            return;
        }
        self.effect_store
            .goad_effects
            .retain(|effect| effect.creature != creature);
        self.effect_store.continuous_effects.advance_timestamp();
        let timestamp = self.effect_store.continuous_effects.current_timestamp();
        self.effect_store
            .goad_cleared_at
            .insert(creature, timestamp);
    }

    pub fn add_goad_effect(
        &mut self,
        creature: ObjectId,
        goaded_by: PlayerId,
        duration: crate::effect::Until,
        source: ObjectId,
    ) {
        let current_turn = self.turn.turn_number;
        if self.effect_store.goad_effects.iter().any(|effect| {
            effect.creature == creature
                && effect.goaded_by == goaded_by
                && effect.is_active(self, current_turn)
        }) {
            return;
        }

        let expires_end_of_turn = match duration {
            crate::effect::Until::EndOfTurn => self.turn.turn_number,
            crate::effect::Until::Forever | crate::effect::Until::Perpetual => u32::MAX,
            _ => self.turn.turn_number,
        };

        self.effect_store.goad_effects.push(GoadEffectInstance {
            creature,
            goaded_by,
            source,
            duration,
            expires_end_of_turn,
        });
    }

    /// Register a resolved "that ability triggers an additional time" rule
    /// for one exact object (Lwaxana Troi, Charming Guest).
    pub fn add_trigger_multiplier_effect(
        &mut self,
        object: ObjectId,
        controller: PlayerId,
        copies: usize,
        duration: crate::effect::Until,
        source: ObjectId,
    ) {
        let expires_end_of_turn = match duration {
            crate::effect::Until::Forever | crate::effect::Until::Perpetual => u32::MAX,
            _ => self.turn.turn_number,
        };
        self.effect_store
            .trigger_multiplier_effects
            .push(TriggerMultiplierEffectInstance {
                object,
                source,
                controller,
                copies,
                duration,
                expires_end_of_turn,
            });
    }

    pub fn add_temporary_spell_cost_reduction(
        &mut self,
        player: PlayerId,
        source: ObjectId,
        filter: crate::target::ObjectFilter,
        reduction: crate::mana::ManaCost,
        remaining_uses: u32,
    ) {
        self.add_temporary_spell_cost_reduction_until(
            player,
            source,
            player,
            filter,
            reduction,
            remaining_uses,
            crate::effect::Until::EndOfTurn,
        );
    }

    pub fn add_temporary_spell_cost_reduction_until(
        &mut self,
        player: PlayerId,
        source: ObjectId,
        duration_controller: PlayerId,
        filter: crate::target::ObjectFilter,
        reduction: crate::mana::ManaCost,
        remaining_uses: u32,
        duration: crate::effect::Until,
    ) {
        self.effect_store.temporary_spell_cost_reductions.push(
            TemporarySpellCostReductionEffectInstance {
                starts_next_turn_of: None,
                player,
                source,
                duration_controller,
                filter,
                reduction,
                generic_reduction: None,
                applies_to_all_matching_this_turn: false,
                increases_cost: false,
                duration,
                remaining_uses,
                expires_end_of_turn: self.turn.turn_number,
            },
        );
    }

    pub fn add_temporary_matching_spell_cost_reduction_this_turn(
        &mut self,
        player: PlayerId,
        source: ObjectId,
        filter: crate::target::ObjectFilter,
        generic_reduction: crate::effect::Value,
    ) {
        self.add_temporary_matching_spell_cost_reduction_until(
            player,
            source,
            player,
            filter,
            generic_reduction,
            crate::effect::Until::EndOfTurn,
        );
    }

    pub fn add_temporary_matching_spell_cost_reduction_until(
        &mut self,
        player: PlayerId,
        source: ObjectId,
        duration_controller: PlayerId,
        filter: crate::target::ObjectFilter,
        generic_reduction: crate::effect::Value,
        duration: crate::effect::Until,
    ) {
        self.add_temporary_generic_spell_cost_reduction_until(
            player,
            source,
            duration_controller,
            filter,
            generic_reduction,
            u32::MAX,
            true,
            duration,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn add_temporary_generic_spell_cost_reduction_until(
        &mut self,
        player: PlayerId,
        source: ObjectId,
        duration_controller: PlayerId,
        filter: crate::target::ObjectFilter,
        generic_reduction: crate::effect::Value,
        remaining_uses: u32,
        applies_to_all_matching_this_turn: bool,
        duration: crate::effect::Until,
    ) {
        self.effect_store.temporary_spell_cost_reductions.push(
            TemporarySpellCostReductionEffectInstance {
                starts_next_turn_of: None,
                player,
                source,
                duration_controller,
                filter,
                reduction: crate::mana::ManaCost::new(),
                generic_reduction: Some(generic_reduction),
                applies_to_all_matching_this_turn,
                increases_cost: false,
                duration,
                remaining_uses,
                expires_end_of_turn: self.turn.turn_number,
            },
        );
    }

    /// Register a turn-scoped generic cost increase for spells `player`
    /// casts ("spells they cast this turn cost {2} more to cast"). The rule
    /// lives in the effect store, independent of the object that created it.
    #[allow(clippy::too_many_arguments)]
    pub fn add_temporary_generic_spell_cost_increase_until(
        &mut self,
        player: PlayerId,
        source: ObjectId,
        duration_controller: PlayerId,
        filter: crate::target::ObjectFilter,
        generic_increase: crate::effect::Value,
        remaining_uses: u32,
        applies_to_all_matching_this_turn: bool,
        duration: crate::effect::Until,
    ) {
        self.effect_store.temporary_spell_cost_reductions.push(
            TemporarySpellCostReductionEffectInstance {
                starts_next_turn_of: None,
                player,
                source,
                duration_controller,
                filter,
                reduction: crate::mana::ManaCost::new(),
                generic_reduction: Some(generic_increase),
                applies_to_all_matching_this_turn,
                increases_cost: true,
                duration,
                remaining_uses,
                expires_end_of_turn: self.turn.turn_number,
            },
        );
    }

    pub fn add_temporary_spell_ability_grant(
        &mut self,
        player: PlayerId,
        source: ObjectId,
        filter: crate::target::ObjectFilter,
        ability: crate::ability::Ability,
        remaining_uses: u32,
    ) {
        self.add_temporary_spell_ability_grant_with_mode(
            player,
            source,
            filter,
            ability,
            remaining_uses,
            ironsmith_core::NextSpellGrantMode::Ability,
        );
    }

    pub fn add_temporary_spell_ability_grant_with_mode(
        &mut self,
        player: PlayerId,
        source: ObjectId,
        filter: crate::target::ObjectFilter,
        ability: crate::ability::Ability,
        remaining_uses: u32,
        mode: ironsmith_core::NextSpellGrantMode,
    ) {
        self.effect_store.temporary_spell_ability_grants.push(
            TemporarySpellAbilityGrantEffectInstance {
                repeat_for_turn: false,
                player,
                source,
                filter,
                ability,
                remaining_uses,
                expires_end_of_turn: self.turn.turn_number,
                mode,
            },
        );
    }

    pub fn grant_temporary_static_ability_to_object_until_end_of_turn(
        &mut self,
        object_id: ObjectId,
        ability: crate::static_abilities::StaticAbilityId,
    ) {
        self.grant_temporary_static_ability_payload_to_object_until_end_of_turn(
            object_id, ability, None,
        );
    }

    pub fn grant_temporary_static_ability_payload_to_object_until_end_of_turn(
        &mut self,
        object_id: ObjectId,
        ability: crate::static_abilities::StaticAbilityId,
        ability_payload: Option<crate::static_abilities::StaticAbility>,
    ) {
        let expires_end_of_turn = self.turn.turn_number;
        self.grant_temporary_static_ability_payload_to_object_through_turn(
            object_id,
            ability,
            ability_payload,
            expires_end_of_turn,
        );
    }

    pub(crate) fn grant_temporary_static_ability_to_object_through_turn(
        &mut self,
        object_id: ObjectId,
        ability: crate::static_abilities::StaticAbilityId,
        expires_end_of_turn: u32,
    ) {
        self.grant_temporary_static_ability_payload_to_object_through_turn(
            object_id,
            ability,
            None,
            expires_end_of_turn,
        );
    }

    /// Install a cast-this-way rider on the spell just cast this way. Unlike
    /// an ordinary granted ability it describes the spell as cast, so it
    /// functions on the stack (CR 601.2a); it lasts until end of turn.
    pub(crate) fn grant_cast_this_way_rider_until_end_of_turn(
        &mut self,
        spell_id: ObjectId,
        ability: crate::static_abilities::StaticAbility,
    ) {
        if self.object(spell_id).is_none() {
            return;
        }
        let expires_end_of_turn = self.turn.turn_number;
        let acquired_at = self.effect_store.continuous_effects.next_timestamp();
        let object = self.object_mut(spell_id).expect("grant recipient exists");
        object.temporary_static_ability_grants.push_at_timestamp(
            crate::object::TemporaryStaticAbilityGrant {
                ability: ability.id(),
                ability_payload: Some(ability),
                expires_end_of_turn: Some(expires_end_of_turn),
                functions_on_stack: true,
            },
            acquired_at,
        );
    }

    fn grant_temporary_static_ability_payload_to_object_through_turn(
        &mut self,
        object_id: ObjectId,
        ability: crate::static_abilities::StaticAbilityId,
        ability_payload: Option<crate::static_abilities::StaticAbility>,
        expires_end_of_turn: u32,
    ) {
        if self.object(object_id).is_none() {
            return;
        }
        let acquired_at = self.effect_store.continuous_effects.next_timestamp();
        let object = self.object_mut(object_id).expect("grant recipient exists");
        // Each call creates an independent ability grant. Equal payloads and
        // durations do not make two grants the same instance; callers retaining
        // an existing grant must do so before requesting a new one.
        object.temporary_static_ability_grants.push_at_timestamp(
            crate::object::TemporaryStaticAbilityGrant {
                ability,
                ability_payload,
                expires_end_of_turn: Some(expires_end_of_turn), functions_on_stack: false
            },
            acquired_at,
        );
    }

    /// A noncopiable granted ability survives only this object incarnation
    /// (plus the resolving permanent spell's Stack -> Battlefield transition).
    pub(crate) fn grant_incarnation_static_ability(
        &mut self,
        object: ObjectId,
        ability: StaticAbility,
    ) {
        if self.object(object).is_none() {
            return;
        }
        let acquired_at = self.effect_store.continuous_effects.next_timestamp();
        let object = self.object_mut(object).expect("grant recipient exists");
        object.temporary_static_ability_grants.push_at_timestamp(
            crate::object::TemporaryStaticAbilityGrant {
                ability: ability.id(),
                ability_payload: Some(ability),
                expires_end_of_turn: None, functions_on_stack: false
            },
            acquired_at,
        );
    }

    pub fn temporary_granted_spell_abilities(
        &self,
        spell_id: ObjectId,
        player: PlayerId,
    ) -> Vec<crate::ability::Ability> {
        if self.effect_store.temporary_spell_ability_grants.is_empty() {
            return Vec::new();
        }
        let Some(spell_obj) = self.object(spell_id).cloned() else {
            return Vec::new();
        };
        self.temporary_granted_spell_abilities_for(spell_id, spell_obj, player, false)
    }

    /// The pending next-spell grants a card not yet cast would receive as it
    /// is put on the stack (CR 601.2a): the card is evaluated as that spell.
    pub(crate) fn prospective_cast_granted_spell_abilities(
        &self,
        spell_id: ObjectId,
        player: PlayerId,
    ) -> Vec<crate::ability::Ability> {
        if self.effect_store.temporary_spell_ability_grants.is_empty() {
            return Vec::new();
        }
        let Some(mut spell_obj) = self.object(spell_id).cloned() else {
            return Vec::new();
        };
        spell_obj.zone = crate::zone::Zone::Stack;
        self.temporary_granted_spell_abilities_for(spell_id, spell_obj, player, true)
    }

    fn temporary_granted_spell_abilities_for(
        &self,
        spell_id: ObjectId,
        spell_obj: crate::object::Object,
        player: PlayerId,
        prospective: bool,
    ) -> Vec<crate::ability::Ability> {
        let current_turn = self.turn.turn_number;
        let ctx = crate::filter::FilterContext::new(player)
            .with_source(spell_id)
            .with_active_player(self.turn.active_player)
            .with_opponents(
                self.turn_store
                    .turn_order
                    .iter()
                    .copied()
                    .filter(|player_id| *player_id != player)
                    .collect(),
            )
            .with_caster(Some(player));
        self.effect_store
            .temporary_spell_ability_grants
            .iter()
            .filter(|effect| {
                effect.player == player
                    && matches!(
                        effect.mode,
                        ironsmith_core::NextSpellGrantMode::Ability
                            | ironsmith_core::NextSpellGrantMode::IncarnationAbility
                    )
                    && !effect.is_expired(current_turn)
                    && if prospective {
                        // The card is not on the stack yet: the stack
                        // placement and the caster are the prospective cast's.
                        let mut ctx = ctx.clone();
                        ctx.prospective_cast = Some(spell_id);
                        let mut filter = effect.filter.clone();
                        if filter.cast_by.as_ref().is_some_and(|caster| matches!(caster, crate::target::PlayerFilter::You)) {
                            filter.cast_by = None;
                        }
                        filter.stack_kind = None;
                        filter.zone = None;
                        filter.matches(&spell_obj, &ctx, self)
                    } else {
                        self.temporary_spell_filter_matches(
                            &effect.filter,
                            spell_id,
                            &spell_obj,
                            &ctx,
                        )
                    }
            })
            .map(|effect| effect.ability.clone())
            .collect()
    }

    pub(crate) fn acquired_spell_keywords(&self, spell: ObjectId) -> Option<&[crate::granted_spell_keywords::AcquiredSpellKeyword]> {
        self.auxiliary_tracking.acquired_spell_keywords.get(&spell).map(Vec::as_slice)
    }

    pub(crate) fn set_acquired_spell_keywords(&mut self, spell: ObjectId, acquired: Vec<crate::granted_spell_keywords::AcquiredSpellKeyword>) {
        self.auxiliary_tracking_mut().acquired_spell_keywords.insert(spell, acquired);
    }

    /// Attach and consume every matching one-shot spell-ability grant as the
    /// spell is put on the stack during CR 601.2a.
    ///
    /// This must run before announcement choices.  In particular, a granted
    /// ability may add an announcement-time cost or otherwise affect the
    /// proposal.  Each matching grant adds its own ability instance; keyword
    /// abilities such as cascade are cumulative.
    pub fn apply_temporary_spell_ability_grants_for_cast_proposal(
        &mut self,
        spell_id: ObjectId,
        player: PlayerId,
    ) {
        let Some(spell_obj) = self.object(spell_id).cloned() else {
            return;
        };
        let current_turn = self.turn.turn_number;
        let ctx = crate::filter::FilterContext::new(player)
            .with_source(spell_id)
            .with_active_player(self.turn.active_player)
            .with_opponents(
                self.turn_store
                    .turn_order
                    .iter()
                    .copied()
                    .filter(|player_id| *player_id != player)
                    .collect(),
            )
            .with_caster(Some(player));
        let matching = self
            .effect_store
            .temporary_spell_ability_grants
            .iter()
            .enumerate()
            .filter_map(|(idx, effect)| {
                (effect.player == player
                    && matches!(
                        effect.mode,
                        ironsmith_core::NextSpellGrantMode::Ability
                            | ironsmith_core::NextSpellGrantMode::IncarnationAbility
                            | ironsmith_core::NextSpellGrantMode::EntryFollowup
                    )
                    && !effect.is_expired(current_turn)
                    && self.temporary_spell_filter_matches(
                        &effect.filter,
                        spell_id,
                        &spell_obj,
                        &ctx,
                    ))
                .then_some(idx)
            })
            .collect::<Vec<_>>();
        let granted_abilities = matching
            .iter()
            .filter_map(|idx| {
                self.effect_store
                    .temporary_spell_ability_grants
                    .get(*idx)
                    .filter(|effect| {
                        matches!(
                            effect.mode,
                            ironsmith_core::NextSpellGrantMode::Ability
                                | ironsmith_core::NextSpellGrantMode::IncarnationAbility
                            | ironsmith_core::NextSpellGrantMode::EntryFollowup
                        )
                    })
                    .map(|effect| (effect.mode, effect.source, effect.ability.clone()))
            })
            .collect::<Vec<_>>();
        for (mode, source, ability) in granted_abilities {
            if mode == ironsmith_core::NextSpellGrantMode::EntryFollowup {
                if let crate::ability::AbilityKind::Triggered(triggered) = ability.kind {
                    let matcher = crate::triggers::zone_changes::ZoneChangeTrigger::new()
                        .from(Zone::Stack).to(Zone::Battlefield).this();
                    let mut program = triggered.effects;
                    // These references belong to the future entry event, not
                    // to the activation that registered the next-spell offer.
                    program.object_reference_imports.retain(|tag| !matches!(tag.as_str(), "triggering" | "it" | "__it__"));
                    let mut config = crate::effects::delayed::trigger_queue::DelayedTriggerConfig::new(
                        crate::triggers::Trigger::new(matcher), program, true, vec![spell_id], player,
                    ).with_ability_source(Some(source)).with_choices(triggered.choices);
                    config.intervening_if = triggered.intervening_if;
                    crate::effects::delayed::trigger_queue::queue_delayed_trigger(self, config);
                }
                continue;
            }
            if mode == ironsmith_core::NextSpellGrantMode::IncarnationAbility {
                if let crate::ability::AbilityKind::Static(ability) = ability.kind {
                    self.grant_incarnation_static_ability(spell_id, ability);
                }
            } else {
                self.install_authored_object_ability(
                    spell_id,
                    ability,
                    AuthoredAbilityDuplicatePolicy::PreserveAll,
                );
            }
        }
        for idx in matching {
            if let Some(effect) = self
                .effect_store
                .temporary_spell_ability_grants
                .get_mut(idx)
                && effect.remaining_uses > 0 && !effect.repeat_for_turn
            {
                effect.remaining_uses = effect.remaining_uses.saturating_sub(1);
            }
        }
        crate::granted_spell_keywords::acquire_spell_keywords_for_cast(self, spell_id, player);
        crate::granted_optional_spell_costs::acquire_for_cast(self, spell_id, player);
    }

    /// Pure timing query against the already selected prospective face. It
    /// grants no origin, price, priority, land-drop, or opponent-turn right.
    pub(crate) fn next_play_timing_allows(
        &self,
        player: PlayerId,
        object: &crate::object::Object,
        land_play: bool,
    ) -> bool {
        if self.effect_store.temporary_spell_ability_grants.is_empty() {
            return false;
        }
        let ctx = self
            .filter_context_for(player, Some(object.id))
            .with_caster(Some(player));
        let mut proposed = object.clone();
        if !land_play {
            proposed.zone = Zone::Stack;
        }
        self.effect_store
            .temporary_spell_ability_grants
            .iter()
            .any(|grant| {
                grant.player == player
                    && !grant.is_expired(self.turn.turn_number)
                    && match grant.mode {
                        ironsmith_core::NextSpellGrantMode::Ability
                        | ironsmith_core::NextSpellGrantMode::IncarnationAbility
                        | ironsmith_core::NextSpellGrantMode::EntryFollowup => false,
                        ironsmith_core::NextSpellGrantMode::CastTiming => !land_play,
                        ironsmith_core::NextSpellGrantMode::PlayTiming => true,
                    }
                    && grant.filter.matches(&proposed, &ctx, self)
            })
    }

    /// Every completed matching cast consumes its timing budget, regardless
    /// of whether another origin, price, or timing permission was selected.
    pub(crate) fn consume_next_cast_timing(&mut self, player: PlayerId, id: ObjectId) {
        if self.effect_store.temporary_spell_ability_grants.is_empty() {
            return;
        }
        let Some(object) = self.object(id) else {
            return;
        };
        let ctx = self
            .filter_context_for(player, Some(id))
            .with_caster(Some(player));
        let matching = self
            .effect_store
            .temporary_spell_ability_grants
            .iter()
            .enumerate()
            .filter_map(|(index, grant)| {
                (matches!(
                    grant.mode,
                    ironsmith_core::NextSpellGrantMode::CastTiming
                        | ironsmith_core::NextSpellGrantMode::PlayTiming
                ) && grant.player == player
                    && !grant.is_expired(self.turn.turn_number)
                    && self.temporary_spell_filter_matches(&grant.filter, id, object, &ctx))
                .then_some(index)
            })
            .collect::<Vec<_>>();
        for index in matching {
            let grant = &mut self.effect_store.temporary_spell_ability_grants[index];
            grant.remaining_uses = grant.remaining_uses.saturating_sub(1);
        }
    }

    /// Reserve every matching next-play budget before entry replacements can
    /// expose nested choices. The land owners' checkpoint restores pending,
    /// cancelled, and failed instructions, including these reservations.
    pub(crate) fn reserve_next_land_play_timing(&mut self, player: PlayerId, id: ObjectId) {
        if self.effect_store.temporary_spell_ability_grants.is_empty() {
            return;
        }
        let Some(object) = self.object(id) else {
            return;
        };
        let ctx = self.filter_context_for(player, Some(id));
        let matching = self
            .effect_store
            .temporary_spell_ability_grants
            .iter()
            .enumerate()
            .filter_map(|(index, grant)| {
                (grant.mode == ironsmith_core::NextSpellGrantMode::PlayTiming
                    && grant.player == player
                    && !grant.is_expired(self.turn.turn_number)
                    && grant.filter.matches(object, &ctx, self))
                .then_some(index)
            })
            .collect::<Vec<_>>();
        for index in matching {
            let grant = &mut self.effect_store.temporary_spell_ability_grants[index];
            grant.remaining_uses = grant.remaining_uses.saturating_sub(1);
        }
    }

    /// Match a temporary next-spell filter against either the stack object or
    /// its immutable cast-origin snapshot.  Origin clauses ("from your hand",
    /// "from exile", and so on) are facts about the pre-cast card, not the
    /// current stack object's zone, and must not be approximated by ownership.
    fn temporary_spell_filter_matches(
        &self,
        filter: &crate::target::ObjectFilter,
        spell_id: ObjectId,
        spell: &crate::object::Object,
        ctx: &crate::filter::FilterContext,
    ) -> bool {
        // A spell from a specified zone has already left it by proposal.
        // Test the origin there, and the spell characteristics on the stack.
        if filter.has_as_you_cast_this_turn_surface() && spell.zone == Zone::Stack {
            let mut spell_filter = filter.clone();
            if let Some(origin) = spell_filter.zone.take()
                && origin != Zone::Stack
                && !self.cast_origin_snapshot(spell_id).is_some_and(|s| s.zone == origin)
            {
                return false;
            }
            spell_filter.stack_kind = None;
            if matches!(spell_filter.cast_by, Some(crate::target::PlayerFilter::You)) {
                spell_filter.cast_by = None;
            }
            let mut prospective = ctx.clone();
            prospective.prospective_cast = Some(spell_id);
            return spell_filter.matches(spell, &prospective, self);
        }
        // Grants apply during proposal, before a StackEntry is published.
        // Its retained origin is already authoritative at that point.
        let mut ctx = ctx.clone();
        if spell.zone == Zone::Stack && self.cast_origin_snapshot(spell_id).is_some() {
            ctx.prospective_cast = Some(spell_id);
        }
        filter.matches(spell, &ctx, self)
            || (spell.zone == Zone::Stack
                && self
                    .cast_origin_snapshot(spell_id)
                    .is_some_and(|snapshot| filter.matches_snapshot(snapshot, &ctx, self)))
    }

    /// Whether any object could currently have a "goads matching" static
    /// ability.
    ///
    /// Calculated static abilities come from printed abilities plus abilities
    /// added by continuous effects, so when neither mentions this one no object
    /// can have it. Checking that first avoids building a derived view and
    /// reading characteristics for the whole battlefield on every object
    /// snapshot, which is how often goad is queried.
    /// The goad statics `ObjectStaticSummary::goad` records.
    pub(crate) const GOAD_STATIC_IDS: [crate::static_abilities::StaticAbilityId; 3] = [
        crate::static_abilities::StaticAbilityId::GoadedBySourceController,
        crate::static_abilities::StaticAbilityId::AttachedGoadedBySourceController,
        crate::static_abilities::StaticAbilityId::GoadMatching,
    ];

    fn any_goad_ability_exists(&self, goad: crate::static_abilities::StaticAbilityId) -> bool {
        use crate::continuous::Modification;
        let is_goad_ability = |ability: &crate::ability::Ability| matches!(&ability.kind, AbilityKind::Static(static_ability) if static_ability.id() == goad);
        // The summary covers every object's printed statics in `GOAD_STATIC_IDS`.
        ((!Self::GOAD_STATIC_IDS.contains(&goad) || self.board_static_summary().goad)
            && self.battlefield
                .iter()
                .filter_map(|id| self.object(*id))
                .any(|object| object.abilities.iter().any(is_goad_ability)))
            || self
                .effect_store
                .continuous_effects
                .effects()
                .iter()
                .any(|effect| match &effect.modification {
                    Modification::AddAbility(static_ability) => static_ability.id() == goad,
                    Modification::AddAbilityGeneric(ability) => is_goad_ability(ability),
                    _ => false,
                })
    }

    pub fn active_goaders_for(&self, creature: ObjectId) -> HashSet<PlayerId> {
        let current_turn = self.turn.turn_number;
        let mut goaders: HashSet<PlayerId> = self
            .effect_store
            .goad_effects
            .iter()
            .filter(|effect| effect.creature == creature && effect.is_active(self, current_turn))
            .map(|effect| effect.goaded_by)
            .collect();

        // Reading one creature's static abilities does not need a whole derived
        // view; building one here rebuilt every continuous effect whenever the
        // state was dirty, and this runs for every object snapshot taken while
        // effects resolve. Skipped entirely when nothing in the game can goad.
        let static_abilities = if !self
            .any_goad_ability_exists(crate::static_abilities::StaticAbilityId::GoadedBySourceController)
            // An attached permanent grants the goad rather than carrying it,
            // so the granter counts as a goad source for this gate.
            && !self.any_goad_ability_exists(
                crate::static_abilities::StaticAbilityId::AttachedGoadedBySourceController,
            ) {
            Default::default()
        } else {
            self.calculated_characteristics_arc(creature)
                .map(|chars| chars.static_abilities.clone())
                .or_else(|| {
                    self.object(creature).map(|object| {
                        object
                            .abilities
                            .iter()
                            .filter_map(|ability| match &ability.kind {
                                AbilityKind::Static(static_ability) => Some(static_ability.clone()),
                                _ => None,
                            })
                            .collect()
                    })
                })
                .unwrap_or_default()
        };

        if let Some(object) = self.object(creature) {
            let controller = self.controller_of(object);
            for ability in static_abilities {
                if let Some(player) = ability.goaded_by_player(self, creature, controller) {
                    goaders.insert(player);
                }
            }
        }

        // Goad is a designation, not an ability granted to the creature.
        // Evaluate these live predicates after characteristics, so power
        // modifications and removal of the source's ability are respected.
        if let Some(candidate) = self.object(creature)
            && self.any_goad_ability_exists(crate::static_abilities::StaticAbilityId::GoadMatching)
        {
            let view = DerivedGameView::new(self);
            for source in &self.battlefield {
                if self.is_phased_out(*source)
                    || !view.object_has_static_ability_id(
                        *source,
                        crate::static_abilities::StaticAbilityId::GoadMatching,
                    )
                {
                    continue;
                }
                let Some(chars) = view.calculated_characteristics(*source) else {
                    continue;
                };
                let controller = chars.controller;
                let mut ctx = self.filter_context_for(controller, Some(*source));
                // A live same-name predicate reads the source's current name,
                // including a copy/name-changing effect. Do not build a full
                // calculated snapshot here: its goad fact re-enters this query.
                if let Some(snapshots) = ctx.tagged_objects.get_mut(crate::tag::SOURCE_OBJECT_TAG)
                    && let Some(snapshot) = snapshots.first_mut()
                {
                    snapshot.name = chars.name.to_string();
                }
                if chars.static_abilities.iter().any(|ability| {
                    ability
                        .goads_matching()
                        .is_some_and(|filter| filter.matches(candidate, &ctx, self))
                }) {
                    goaders.insert(controller);
                }
            }
        }
        goaders
    }

    pub fn required_attack_players_this_turn(
        &self,
        creature: ObjectId,
    ) -> impl Iterator<Item = PlayerId> + '_ {
        self.effect_store
            .attack_player_requirements
            .iter()
            .filter_map(move |&(id, player, turn)| {
                (id == creature && turn == self.turn.turn_number).then_some(player)
            })
            // Rule-effect requirements ("attacks that player this combat if
            // able") last for their restriction duration.
            .chain(
                self.effect_store
                    .cant_effects
                    .must_attack_players
                    .get(&creature)
                    .into_iter()
                    .flatten()
                    .copied(),
            )
            // "This creature attacks a player you noted for cards named ...
            // each combat if able": one requirement per noted opponent.
            .chain(self.draft_noted_attack_requirements(creature))
    }

    fn draft_noted_attack_requirements(&self, creature: ObjectId) -> Vec<PlayerId> {
        if !self.current_has_static_ability_id(
            creature,
            crate::static_abilities::StaticAbilityId::MustAttackDraftNotedPlayers,
        ) {
            return Vec::new();
        }
        let view = DerivedGameView::new(self);
        let Some(chars) = view.calculated_characteristics(creature) else {
            return Vec::new();
        };
        let controller = chars.controller;
        let mut players = Vec::new();
        for ability in chars.static_abilities.iter() {
            let Some(card_name) = ability.must_attack_draft_noted_card_name() else {
                continue;
            };
            for &noted in self.draft_noted_players(controller, &card_name) {
                if noted != controller
                    && self.player(noted).is_some_and(|state| state.is_in_game())
                    && !players.contains(&noted)
                {
                    players.push(noted);
                }
            }
        }
        players
    }

    /// CR 508.1d: a pending "attacks during its controller's next combat
    /// phase if able" requirement applies on that player's turn.
    pub fn has_next_combat_attack_requirement(&self, creature: ObjectId) -> bool {
        let active = self.turn.active_player;
        self.effect_store
            .next_combat_attack_requirements
            .iter()
            .any(|&(id, player)| id == creature && player == active)
    }

    pub fn is_goaded(&self, creature: ObjectId) -> bool {
        !self.active_goaders_for(creature).is_empty()
    }

    pub fn cleanup_restrictions_end_of_turn(&mut self) {
        let before = self.effect_store.restriction_effects.len();
        let current_turn = self.turn.turn_number;
        self.effect_store.restriction_effects.retain(|effect| {
            effect.starts_in_added_combat.is_none()
                && (!matches!(effect.duration, crate::effect::Until::EndOfTurn)
                    || effect.expires_end_of_turn > current_turn)
        });
        if self.effect_store.restriction_effects.len() != before {
            self.update_cant_effects();
        }
    }

    pub fn cleanup_restrictions_end_of_combat(&mut self) {
        let before = self.effect_store.restriction_effects.len();
        self.effect_store.restriction_effects.retain(|effect| {
            effect.starts_in_added_combat.is_some()
                || !matches!(effect.duration, crate::effect::Until::EndOfCombat)
        });
        if self.effect_store.restriction_effects.len() != before {
            self.update_cant_effects();
        }
    }

    pub fn cleanup_combat_damage_assignment_suppressions_end_of_combat(&mut self) {
        self.turn_store.no_combat_damage_this_combat.clear();
    }

    /// Expire every duration tied to the end of the current combat.
    ///
    /// This is shared by ordinary combat and an effect that ends combat.
    pub fn cleanup_effects_end_of_combat(&mut self) {
        self.cleanup_combat_effects(Some(self.turn.turn_number));
    }

    pub(crate) fn cleanup_effects_for_skipped_combat(&mut self) {
        self.cleanup_combat_effects(None);
    }

    fn cleanup_combat_effects(&mut self, completed_combat_turn: Option<u32>) {
        // The active player's next combat phase is over: spend its pending
        // attack requirements.
        let active = self.turn.active_player;
        self.effect_store
            .next_combat_attack_requirements
            .retain(|&(_, player)| player != active);
        self.effect_store.replacement_effects.clear_end_of_combat_effects();
        self.end_combat_phase_player_control();
        self.cleanup_restrictions_end_of_combat();
        self.cleanup_combat_damage_assignment_suppressions_end_of_combat();
        self.effect_store
            .continuous_effects
            .cleanup_end_of_combat(completed_combat_turn);
        self.effect_store
            .delayed_triggers
            .retain(|trigger| !trigger.expires_at_end_of_combat);
        let retained_prevention_metrics = self
            .effect_store
            .delayed_triggers
            .iter()
            .filter_map(|trigger| trigger.prevention_shield)
            .collect::<std::collections::HashSet<_>>();
        self.effect_store
            .prevention_effects
            .cleanup_end_of_combat_retaining_metrics(&retained_prevention_metrics);
    }

    pub fn cleanup_granted_mana_abilities_end_of_turn(&mut self) {
        let current_turn = self.turn.turn_number;
        let expired_carriers: Vec<ObjectId> = self
            .effect_store
            .granted_mana_abilities
            .iter()
            .filter(|grant| grant.expires_end_of_turn <= current_turn)
            .filter_map(|grant| grant.carrier)
            .collect();
        self.effect_store
            .granted_mana_abilities
            .retain(|grant| grant.expires_end_of_turn > current_turn);
        for carrier in expired_carriers {
            self.remove_object(carrier);
        }
    }

    pub fn cleanup_mana_spend_permissions_end_of_turn(&mut self) {
        self.effect_store
            .mana_spend_effects
            .cleanup_expired(self.turn.turn_number);
    }

    pub fn cleanup_temporary_spell_cost_reductions_end_of_turn(&mut self) {
        let retained = self
            .effect_store
            .temporary_spell_cost_reductions
            .iter()
            .filter(|effect| !effect.is_expired(self))
            .cloned()
            .collect();
        self.effect_store.temporary_spell_cost_reductions = retained;
    }

    pub fn cleanup_temporary_spell_ability_grants_end_of_turn(&mut self) {
        let current_turn = self.turn.turn_number;
        self.effect_store
            .temporary_spell_ability_grants
            .retain(|effect| {
                effect.remaining_uses > 0 && effect.expires_end_of_turn > current_turn
            });
    }

    pub fn cleanup_repeatable_mana_payment_actions_end_of_turn(&mut self) {
        let current_turn = self.turn.turn_number;
        let live = self
            .effect_store
            .repeatable_mana_payment_actions
            .iter()
            .map(|action| {
                action.expires_end_of_turn > current_turn && action.end_effect_offer_is_live(self)
            })
            .collect::<Vec<_>>();
        let mut live = live.into_iter();
        self.effect_store
            .repeatable_mana_payment_actions
            .retain(|_| live.next().unwrap_or(false));
    }

    pub fn cleanup_temporary_object_static_ability_grants_end_of_turn(&mut self) {
        let current_turn = self.turn.turn_number;
        let ids = self
            .objects
            .iter()
            .filter_map(|(&id, object)| {
                object
                    .temporary_static_ability_grants
                    .iter()
                    .any(|grant| {
                        grant
                            .expires_end_of_turn
                            .is_some_and(|end| end <= current_turn)
                    })
                    .then_some(id)
            })
            .collect::<Vec<_>>();
        for id in ids {
            if let Some(object) = self.object_mut(id) {
                object.temporary_static_ability_grants.retain(|grant| {
                    grant
                        .expires_end_of_turn
                        .is_none_or(|end| end > current_turn)
                });
            }
        }
    }

    /// Can the player draw any cards?
    pub fn can_draw(&self, player: PlayerId) -> bool {
        self.effect_store.cant_effects.can_draw(player)
    }

    /// Can the player gain life?
    pub fn can_gain_life(&self, player: PlayerId) -> bool {
        self.shared_life_team_members(player)
            .unwrap_or_else(|| vec![player])
            .into_iter()
            .all(|member| self.effect_store.cant_effects.can_gain_life(member))
    }

    /// Can the player lose life (not from damage)?
    pub fn can_lose_life(&self, player: PlayerId) -> bool {
        self.shared_life_team_members(player)
            .unwrap_or_else(|| vec![player])
            .into_iter()
            .all(|member| self.effect_store.cant_effects.can_lose_life(member))
    }

    /// Is damage dealt to the player unable to reduce their life total below 1?
    pub fn damage_cant_reduce_life_below_one(&self, player: PlayerId) -> bool {
        self.effect_store
            .cant_effects
            .damage_cant_reduce_life_below_one
            .contains(&player)
    }

    /// The life total damage dealt to the player can't reduce them below,
    /// if any (1 for Worship, N for "less than N reduces it to N").
    pub fn damage_life_floor(&self, player: PlayerId) -> Option<u32> {
        let cant = &self.effect_store.cant_effects;
        // Damage to either head reduces the same life total. Only
        // thresholds that can still be crossed apply, including when
        // a higher threshold has already been crossed by non-damage loss.
        let life = self.player(player)?.life;
        let floor_for = |member: PlayerId| {
            let one = cant.damage_cant_reduce_life_below_one.contains(&member).then_some(1);
            let floor = cant.damage_life_floor.get(&member).copied();
            one.into_iter().chain(floor).filter(|&n| i64::from(n) <= i64::from(life)).max()
        };
        match self.shared_life_team_members(player) {
            Some(members) => members.into_iter().filter_map(floor_for).max(),
            None => floor_for(player),
        }
    }

    /// Can damage dealt to the player cause life loss?
    pub fn can_damage_cause_life_loss(&self, player: PlayerId) -> bool {
        self.can_lose_life(player)
            && self
                .effect_store
                .cant_effects
                .can_damage_cause_life_loss(player)
    }

    /// Can the player's life total change?
    pub fn can_change_life_total(&self, player: PlayerId) -> bool {
        self.shared_life_team_members(player)
            .unwrap_or_else(|| vec![player])
            .into_iter()
            .all(|member| self.effect_store.cant_effects.can_change_life_total(member))
    }

    /// Returns true if a player can currently pay the given amount of life.
    pub fn can_pay_life(&self, player: PlayerId, amount: u32) -> bool {
        if amount == 0 {
            return self.player(player).is_some();
        }
        self.can_lose_life(player)
            && self
                .player(player)
                .is_some_and(|p| i64::from(p.life) >= i64::from(amount))
    }

    /// Returns true if a player can currently pay life for the given reason.
    pub fn can_pay_life_with_reason(
        &self,
        player: PlayerId,
        amount: u32,
        reason: crate::costs::PaymentReason,
    ) -> bool {
        if amount > 0 && self.player_cant_pay_life_for_payment_reason(player, reason) {
            return false;
        }
        self.can_pay_life(player, amount)
    }

    /// Returns true if all listed life payments can be made simultaneously.
    ///
    /// CR 810.9b caps the aggregate paid by members of a Two-Headed Giant team
    /// at the team's immutable prepayment life total. Duplicate entries for an
    /// ordinary player are aggregated by the same rule.
    pub fn can_pay_life_simultaneously(&self, payments: &[(PlayerId, u32)]) -> bool {
        self.can_pay_life_simultaneously_with_reason(payments, crate::costs::PaymentReason::Other)
    }

    /// Reason-aware form of [`GameState::can_pay_life_simultaneously`].
    pub fn can_pay_life_simultaneously_with_reason(
        &self,
        payments: &[(PlayerId, u32)],
        reason: crate::costs::PaymentReason,
    ) -> bool {
        let mut totals = HashMap::<(bool, usize), (u32, u32)>::new();
        for (player, amount) in payments.iter().copied() {
            let Some(candidate) = self.player(player) else {
                return false;
            };
            if !self.can_pay_life_with_reason(player, amount, reason) {
                return false;
            }
            let key = self
                .two_headed_giant()
                .and_then(|profile| profile.team_index(player))
                .map(|team| (true, team))
                .unwrap_or_else(|| (false, player.index()));
            let entry = totals
                .entry(key)
                .or_insert((0, candidate.life.max(0) as u32));
            entry.0 = entry.0.saturating_add(amount);
        }
        totals.values().all(|(total, available)| total <= available)
    }

    /// Makes a player lose life if their life total can change.
    ///
    /// Returns the amount of life actually lost.
    pub fn lose_life(&mut self, player: PlayerId, amount: u32) -> u32 {
        if amount == 0 || !self.can_lose_life(player) {
            return 0;
        }
        let Some(current) = self.player(player).map(|candidate| candidate.life) else {
            return 0;
        };
        if self.write_shared_life(
            player,
            current.saturating_sub_unsigned(amount),
        ) {
            amount
        } else {
            0
        }
    }

    /// Makes the affected player gain life while updating a CR 810 team pool.
    pub fn gain_life(&mut self, player: PlayerId, amount: u32) -> u32 {
        if amount == 0 || !self.can_gain_life(player) {
            return 0;
        }
        let Some(current) = self.player(player).map(|candidate| candidate.life) else {
            return 0;
        };
        if self.write_shared_life(
            player,
            current.saturating_add_unsigned(amount),
        ) {
            amount
        } else {
            0
        }
    }

    /// Apply a previously validated absolute life value to a player or shared team pool.
    pub fn write_life_total(&mut self, player: PlayerId, life: i32) -> bool {
        self.write_shared_life(player, life)
    }

    /// Marks a player (and a rules-linked team) as lost in one checked operation.
    pub fn mark_player_lost(
        &mut self,
        player: PlayerId,
    ) -> Result<bool, crate::effects::ExecutionError> {
        self.mark_players_lost_simultaneously(&[player])
            .map(|lost| lost.contains(&player))
    }
    pub fn concede_game(
        &mut self,
        player: PlayerId,
    ) -> Result<bool, crate::effects::ExecutionError> {
        self.mark_player_lost(player)
    }

    /// Mark the complete losing group before departure and choose a monarch
    /// only among survivors of the whole operation, never a transient loser.
    pub fn mark_players_lost_simultaneously(
        &mut self,
        players: &[PlayerId],
    ) -> Result<Vec<PlayerId>, crate::effects::ExecutionError> {
        if players.is_empty() {
            return Ok(Vec::new());
        }
        let checkpoint = self.clone();
        let result = (|| {
            self.refresh_continuous_state()
                .map_err(crate::effects::ExecutionError::ContinuousDiscovery)?;
            let mut losing = players.iter().copied().collect::<Vec<_>>();
            let mut cursor = 0;
            while cursor < losing.len() {
                let player = losing[cursor];
                cursor += 1;
                if let Some(team) = self
                    .emperor_team_members(player)
                    .or_else(|| self.two_headed_giant_team_members(player))
                {
                    for member in team {
                        if !losing.contains(&member) {
                            losing.push(member);
                        }
                    }
                }
            }
            losing.retain(|player| self.player(*player).is_some_and(|p| p.is_in_game()));
            losing.sort();
            losing.dedup();
            // CR 603.10f. Match all losses in the same pre-departure state.
            // Leaving can change the monarch, life rankings, and characteristics
            // of the surviving sources before their triggers reach the stack.
            let lookback = self.try_trigger_source_lookback_snapshots()?;
            let mut losses = Vec::with_capacity(losing.len());
            for &player in &losing {
                let controlled = self.battlefield.iter()
                    .filter_map(|id| self.object(*id))
                    .filter(|object| self.controller_of(object) == player)
                    .map(|object| {
                        crate::snapshot::ObjectSnapshot::try_from_object_with_calculated_characteristics(
                            object, self,
                        )
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                let mut loss = crate::events::PlayerLosesGameEvent::new(player)
                    .with_controlled_permanents(controlled);
                let event = crate::triggers::TriggerEvent::new_with_provenance(
                    loss.clone(), crate::provenance::ProvNodeId::default(),
                ).with_lookback_source_snapshots(lookback.clone());
                loss.pre_loss_triggers = Some(crate::triggers::check_triggers(self, &event).into());
                losses.push(event.with_inner_event(loss));
            }
            if let Some(error) = self.token_resource_failure() {
                return Err(error);
            }
            self.prepare_grand_melee_simultaneous_departures(&losing);
            for (&player, event) in losing.iter().zip(losses) {
                self.player_mut(player).expect("validated player").has_lost = true;
                self.queue_trigger_event(crate::provenance::ProvNodeId::default(), event);
            }
            self.leave_game_group(&losing)?;
            Ok(losing)
        })();
        if result.is_err() {
            self.restore_execution_checkpoint(checkpoint, false);
        }
        result
    }

    /// Apply a chosen redistribution of life totals as one transaction.
    ///
    /// `assignments` names the affected players and the old totals assigned to
    /// them. The old and new totals must be the same multiset. In Two-Headed
    /// Giant, CR 810.9f permits at most one member of each team to be affected.
    pub fn redistribute_life_totals(&mut self, assignments: &[(PlayerId, i32)]) -> bool {
        let mut players = HashSet::new();
        let mut teams = HashSet::new();
        let mut old_totals = Vec::with_capacity(assignments.len());
        let mut new_totals = Vec::with_capacity(assignments.len());

        for (player, new_total) in assignments.iter().copied() {
            let Some(current) = self.player(player).filter(|player| player.is_in_game()) else {
                return false;
            };
            if !players.insert(player) {
                return false;
            }
            if let Some(team) = self
                .two_headed_giant()
                .and_then(|profile| profile.team_index(player))
                && !teams.insert(team)
            {
                return false;
            }
            if (new_total > current.life && !self.can_gain_life(player))
                || (new_total < current.life && !self.can_lose_life(player))
                || (new_total != current.life && !self.can_change_life_total(player))
            {
                return false;
            }
            old_totals.push(current.life);
            new_totals.push(new_total);
        }

        old_totals.sort_unstable();
        new_totals.sort_unstable();
        if old_totals != new_totals {
            return false;
        }

        for (player, life) in assignments.iter().copied() {
            if !self.write_life_total(player, life) {
                return false;
            }
        }
        true
    }

    /// The smallest "searches the top N cards of that library instead" limit
    /// that applies to `searcher` (CR 701.23a), if any.
    pub fn library_search_top_limit(&self, searcher: PlayerId) -> Option<usize> {
        let mut limit: Option<usize> = None;
        for &source_id in &self.battlefield {
            if self.is_phased_out(source_id) {
                continue;
            }
            let Some(chars) = self.current_characteristics(source_id) else {
                continue;
            };
            for static_ability in &chars.static_abilities {
                let Some((player_filter, count)) = static_ability.search_top_card_limit_spec()
                else {
                    continue;
                };
                if !static_ability.is_active(self, source_id) {
                    continue;
                }
                let controller = self.current_controller(source_id).unwrap_or(searcher);
                let filter_ctx = self.filter_context_for(controller, Some(source_id));
                if crate::filter::player_filter_matches_game(
                    player_filter,
                    searcher,
                    self,
                    &filter_ctx,
                ) {
                    let count = count as usize;
                    limit = Some(limit.map_or(count, |current| current.min(count)));
                }
            }
        }
        limit
    }

    /// Restrict library-search candidates to the top cards of each searched
    /// library when a search limit applies to `searcher`.
    pub fn restrict_library_search_candidates(
        &self,
        searcher: PlayerId,
        candidates: &mut Vec<ObjectId>,
    ) {
        let Some(limit) = self.library_search_top_limit(searcher) else {
            return;
        };
        candidates.retain(|id| {
            let Some(object) = self.object(*id) else {
                return false;
            };
            if object.zone != Zone::Library {
                return true;
            }
            self.player(object.owner)
                .is_some_and(|owner| owner.library.iter().rev().take(limit).any(|top| top == id))
        });
    }

    /// Can the player search their library?
    pub fn can_search_library_from_effect(
        &self,
        searcher: PlayerId,
        owner: PlayerId,
        controller: PlayerId,
    ) -> bool {
        self.can_search_library(searcher)
            && !(searcher == owner
                && searcher == controller
                && self
                    .effect_store
                    .cant_effects
                    .cant_search_own_library_from_own_effects
                    .contains(&searcher))
    }

    pub fn can_search_library(&self, player: PlayerId) -> bool {
        self.effect_store.cant_effects.can_search_library(player)
    }

    /// Can the player draw extra cards this turn?
    pub fn can_draw_extra_cards(&self, player: PlayerId) -> bool {
        self.effect_store.cant_effects.can_draw_extra_cards(player)
    }

    /// Can this player receive counters of any kind ("players can't get counters")?
    pub fn can_get_counters(&self, player: PlayerId) -> bool {
        self.effect_store.cant_effects.can_get_counters(player)
    }

    /// Does radiation make this player gain life instead of losing it?
    pub fn radiation_gains_life(&self, player: PlayerId) -> bool {
        self.effect_store
            .cant_effects
            .radiation_gains_life
            .contains(&player)
    }

    /// Can this player receive poison counters, including CR 810 team restrictions?
    pub fn can_get_poison_counters(&self, player: PlayerId) -> bool {
        self.two_headed_giant_team_members(player)
            .unwrap_or_else(|| vec![player])
            .into_iter()
            .all(|member| {
                self.effect_store
                    .cant_effects
                    .can_get_poison_counters(member)
            })
    }

    /// Clear draw ordinals at the actual step boundary, not after the
    /// turn-based draw. Draw-step priority and resolving abilities belong to
    /// the same step; an immediately following extra draw step is distinct.
    pub fn finish_draw_step_tracking(&mut self) {
        self.turn_store.cards_drawn_this_draw_step.clear();
    }

    /// Sync draw-step tracking for callers outside the turn runners.
    pub fn sync_draw_step_tracking(&mut self) {
        if self.turn.step != Some(Step::Draw) {
            self.finish_draw_step_tracking();
        }
    }

    /// Whether this is the player's own draw step, and their prior actual draws.
    pub fn draw_step_context_for_player(&mut self, player: PlayerId) -> (bool, u32) {
        self.sync_draw_step_tracking();
        self.current_draw_step_context_for_player(player)
    }

    /// Read draw-step ordinals without changing tracking at a query boundary.
    pub fn current_draw_step_context_for_player(&self, player: PlayerId) -> (bool, u32) {
        if self.turn.step == Some(Step::Draw)
            && self.is_active_player(player)
        {
            (
                true,
                self.turn_store
                    .cards_drawn_this_draw_step
                    .get(&player)
                    .copied()
                    .unwrap_or(0),
            )
        } else {
            (false, 0)
        }
    }

    /// Record completed draws only. Replaced or prevented proposals contribute
    /// nothing; draws by nonactive players are not their own draw-step draws.
    pub fn record_cards_drawn_in_current_draw_step(&mut self, player: PlayerId, amount: u32) {
        if self.draw_step_context_for_player(player).0 && amount > 0 {
            let count = self
                .turn_store
                .cards_drawn_this_draw_step
                .entry(player)
                .or_default();
            *count = count.saturating_add(amount);
        }
    }

    /// Can the creature attack?
    pub fn can_attack(&self, creature: ObjectId) -> bool {
        self.effect_store.cant_effects.can_attack(creature)
    }

    /// Can the creature attack this player or planeswalkers they control?
    pub fn can_attack_defending_player(
        &self,
        creature: ObjectId,
        defending_player: PlayerId,
    ) -> bool {
        self.object(creature).is_some_and(|creature| {
            self.are_opponents(self.controller_of(creature), defending_player)
                && self.attack_direction_allows_defender(
                    self.controller_of(creature),
                    defending_player,
                )
                && self
                    .effect_store
                    .cant_effects
                    .can_attack_defending_player(creature.id, defending_player)
        })
    }

    /// Can the creature attack this player directly (not merely their
    /// planeswalkers or battles)?
    pub fn can_attack_player_directly(
        &self,
        creature: ObjectId,
        defending_player: PlayerId,
    ) -> bool {
        self.effect_store
            .cant_effects
            .can_attack_player_directly(creature, defending_player)
    }

    /// Can the creature attack as the only attacker?
    pub fn can_attack_alone(&self, creature: ObjectId) -> bool {
        self.effect_store.cant_effects.can_attack_alone(creature)
    }

    /// Can the creature attack alongside other attackers?
    pub fn can_attack_with_others(&self, creature: ObjectId) -> bool {
        self.effect_store.cant_effects.can_attack_with_others(creature)
    }

    /// Can the creature block?
    pub fn can_block(&self, creature: ObjectId) -> bool {
        self.effect_store.cant_effects.can_block(creature)
    }

    /// Can the creature block a specific attacker?
    pub fn can_block_attacker(&self, blocker: ObjectId, attacker: ObjectId) -> bool {
        self.effect_store
            .cant_effects
            .can_block_attacker(blocker, attacker)
    }

    /// Must the creature block a specific attacker this turn if able?
    pub fn must_block_attacker(&self, blocker: ObjectId, attacker: ObjectId) -> bool {
        self.effect_store
            .cant_effects
            .must_block_attacker(blocker, attacker)
    }

    /// Must the attacker be blocked this turn if able?
    pub fn must_be_blocked(&self, attacker: ObjectId) -> bool {
        self.effect_store.cant_effects.must_be_blocked(attacker)
    }

    /// Get required attackers for a blocker, if any.
    pub fn required_attackers_for_blocker(&self, blocker: ObjectId) -> Option<&HashSet<ObjectId>> {
        self.effect_store
            .cant_effects
            .required_attackers_for_blocker(blocker)
    }

    /// Can the creature block as the only blocker?
    pub fn can_block_alone(&self, creature: ObjectId) -> bool {
        self.effect_store.cant_effects.can_block_alone(creature)
    }

    /// Can the permanent untap during untap step?
    pub fn can_untap(&self, permanent: ObjectId) -> bool {
        self.effect_store.cant_effects.can_untap(permanent)
    }

    /// Can the permanent untap during the specified player's untap step?
    pub fn can_untap_during_step(&self, permanent: ObjectId, untap_player: PlayerId) -> bool {
        self.continuous_query_snapshot().is_ok_and(|checked| {
            checked.object(permanent).is_some_and(|object| {
                // "Creatures don't untap during target player's next untap
                // step" applies even to permanents untapping on someone
                // else's step. Ordinary controller-only locks still allow it.
                if checked.controller_of(object) != untap_player
                    && checked.effect_store.cant_effects.cant_untap.contains(&permanent)
                    && checked.effect_store.restriction_effects.iter().any(|effect| {
                        let crate::effect::Restriction::Untap(filter) = &effect.restriction else {
                            return false;
                        };
                        matches!(effect.duration, Until::PlayersNextUntapStep { .. })
                            && effect.untap_step_player(&checked) == Some(untap_player)
                            && effect.is_active(&checked, checked.turn.turn_number)
                            && filter.matches(object, &checked
                                .filter_context_for_combat(effect.controller, Some(effect.source), None, None)
                                .with_iterated_player(effect.iterated_player)
                                .with_tagged_objects(&effect.tagged_objects), &checked)
                    })
                {
                    return false;
                }
                checked.effect_store.cant_effects.can_untap_during_step(
                    permanent,
                    checked.controller_of(object),
                    untap_player,
                )
            })
        })
    }

    /// Can damage be prevented?
    pub fn can_prevent_damage(&self) -> bool {
        self.effect_store.cant_effects.can_prevent_damage()
    }

    pub fn can_prevent_damage_of_kind(&self, is_combat: bool) -> bool {
        self.effect_store
            .cant_effects
            .can_prevent_damage_of_kind(is_combat)
    }

    /// Damage-source-sensitive prevention legality. Hosts have already been
    /// selected by restriction refresh; damage-source LKI only supplies the
    /// proposed event's characteristics and cannot resurrect a departed host.
    pub fn can_prevent_damage_from(
        &self,
        source: ObjectId,
        is_combat: bool,
        source_snapshot: Option<&crate::snapshot::ObjectSnapshot>,
    ) -> bool {
        self.can_prevent_damage_from_to(source, None, is_combat, source_snapshot)
    }

    /// Source-sensitive prevention legality for damage proposed to `target`.
    /// Recipient-keyed source rules (Lava Burst) apply only when the
    /// recipient is known and matches.
    pub fn can_prevent_damage_from_to(
        &self,
        source: ObjectId,
        target: Option<crate::events::DamageTarget>,
        is_combat: bool,
        source_snapshot: Option<&crate::snapshot::ObjectSnapshot>,
    ) -> bool {
        if !self.can_prevent_damage_of_kind(is_combat) {
            return false;
        }
        self.effect_store
            .cant_effects
            .source_damage_cant_be_prevented
            .iter()
            .all(|rule| {
                if rule.combat_only && !is_combat {
                    return true;
                }
                !self.source_damage_rule_applies(rule, source, target, source_snapshot)
            })
    }

    /// Whether damage `source` would deal to `target` may be dealt instead to
    /// another permanent or player by a redirection replacement (CR 614.9),
    /// given the source- and recipient-keyed "can't be dealt instead" rules.
    pub fn can_redirect_damage_from_to(
        &self,
        source: ObjectId,
        target: crate::events::DamageTarget,
        is_combat: bool,
    ) -> bool {
        self.effect_store
            .cant_effects
            .source_damage_cant_be_prevented
            .iter()
            .filter(|rule| rule.or_redirected && (is_combat || !rule.combat_only))
            .all(|rule| !self.source_damage_rule_applies(rule, source, Some(target), None))
    }

    /// The shared damage-source color hook: whether `source` is colorless as
    /// a source of damage ("Black and/or red permanents and spells are
    /// colorless sources of damage", Ghostly Flame). Only permanents and
    /// spells are covered. Every damage-source color check (protection,
    /// prevention and damage filters) reads the source through
    /// `damage_source_color_snapshot` instead of its plain colors.
    pub fn damage_source_is_colorless(
        &self,
        source: ObjectId,
        source_snapshot: Option<&crate::snapshot::ObjectSnapshot>,
    ) -> bool {
        let rules = &self.effect_store.cant_effects.colorless_damage_sources;
        if rules.is_empty() {
            return false;
        }
        let zone = match self.object(source).filter(|_| !self.is_phased_out(source)) {
            Some(object) => Some(object.zone),
            None => source_snapshot
                .filter(|snapshot| snapshot.object_id == source)
                .map(|snapshot| snapshot.zone),
        };
        if !matches!(zone, Some(Zone::Battlefield | Zone::Stack)) {
            return false;
        }
        rules
            .iter()
            .any(|rule| self.source_damage_rule_applies(rule, source, None, source_snapshot))
    }

    /// The damage source's characteristics as a colorless source of damage,
    /// when `damage_source_is_colorless` covers it: its current (or last
    /// known) characteristics with no colors. `None` means the source keeps
    /// its own colors and callers match it as usual.
    pub fn damage_source_color_snapshot(
        &self,
        source: ObjectId,
        source_snapshot: Option<&crate::snapshot::ObjectSnapshot>,
    ) -> Option<crate::snapshot::ObjectSnapshot> {
        if !self.damage_source_is_colorless(source, source_snapshot) {
            return None;
        }
        let mut snapshot = match self.object(source).filter(|_| !self.is_phased_out(source)) {
            Some(object) => crate::snapshot::ObjectSnapshot::capture_for_execution(object, self)?,
            None => source_snapshot
                .filter(|snapshot| snapshot.object_id == source)?
                .clone(),
        };
        snapshot.colors = crate::color::ColorSet::COLORLESS;
        Some(snapshot)
    }

    /// Whether one source-keyed damage rule covers this source (live or by
    /// its damage LKI) and, when the rule names recipients, this recipient.
    fn source_damage_rule_applies(
        &self,
        rule: &SourceDamagePreventionProhibition,
        source: ObjectId,
        target: Option<crate::events::DamageTarget>,
        source_snapshot: Option<&crate::snapshot::ObjectSnapshot>,
    ) -> bool {
        let context = self
            .filter_context_for(rule.controller, rule.host)
            .with_iterated_player(rule.iterated_player)
            .with_tagged_objects(&rule.tagged_objects);
        let source_matches = if let Some(object) =
            self.object(source).filter(|_| !self.is_phased_out(source))
        {
            rule.sources.matches(object, &context, self)
        } else {
            source_snapshot.is_some_and(|snapshot| {
                snapshot.object_id == source
                    && rule.sources.matches_snapshot(snapshot, &context, self)
            })
        };
        if !source_matches {
            return false;
        }
        let Some(recipients) = &rule.recipients else {
            return true;
        };
        match target {
            Some(crate::events::DamageTarget::Object(object)) => self
                .object(object)
                .is_some_and(|object| recipients.matches(object, &context, self)),
            _ => false,
        }
    }

    /// Recipient-keyed prevention legality ("damage that would be dealt to
    /// that creature can't be prevented").
    pub fn can_prevent_damage_to(&self, target: crate::events::DamageTarget) -> bool {
        match target {
            crate::events::DamageTarget::Object(object) => !self
                .effect_store
                .cant_effects
                .damage_to_cant_be_prevented
                .contains(&object),
            crate::events::DamageTarget::Player(_) => true,
        }
    }

    /// Whether damage that would be dealt to `target` may be dealt instead to
    /// another permanent or player by a redirection replacement (CR 614.9).
    pub fn can_redirect_damage_to(&self, target: crate::events::DamageTarget) -> bool {
        match target {
            crate::events::DamageTarget::Object(object) => !self
                .effect_store
                .cant_effects
                .damage_to_cant_be_redirected
                .contains(&object),
            crate::events::DamageTarget::Player(_) => true,
        }
    }

    /// Can the permanent be destroyed?
    pub fn can_be_destroyed(&self, permanent: ObjectId) -> bool {
        !self.is_originless_card_entry_pending(permanent)
            && self.effect_store.cant_effects.can_be_destroyed(permanent)
    }

    /// Can the permanent be regenerated?
    pub fn can_be_regenerated(&self, permanent: ObjectId) -> bool {
        !self.is_originless_card_entry_pending(permanent)
            && self.effect_store.cant_effects.can_be_regenerated(permanent)
    }

    /// Can the permanent be sacrificed?
    pub fn can_be_sacrificed(&self, permanent: ObjectId) -> bool {
        !self.is_originless_card_entry_pending(permanent) && self.object(permanent)
            .is_some_and(|object| object.zone == Zone::Battlefield)
            && !self.is_phased_out(permanent)
            && self.effect_store.cant_effects.can_be_sacrificed(permanent)
    }

    /// Check sacrifice protection against the initiating effect or payment.
    pub fn can_be_sacrificed_with_cause(
        &self,
        permanent: ObjectId,
        cause: &ironsmith_core::EventCause,
    ) -> bool {
        use crate::events::cause::CauseFilterRuntimeExt as _;
        self.can_be_sacrificed(permanent)
            && !self
                .effect_store
                .cant_effects
                .cant_be_sacrificed_by_cause
                .iter()
                .any(|(object, filter, controller)| {
                    *object == permanent
                        && filter.matches_with_context_controller(
                            cause,
                            self,
                            *controller,
                            *controller,
                        )
                })
    }

    /// Check exile protection against the initiating effect ("triggered
    /// abilities you control can't cause you to exile ..."). Only permanents
    /// are protected; the restriction is gathered from the battlefield.
    pub fn can_be_exiled_with_cause(
        &self,
        permanent: ObjectId,
        cause: &ironsmith_core::EventCause,
    ) -> bool {
        use crate::events::cause::CauseFilterRuntimeExt as _;
        !self
            .effect_store
            .cant_effects
            .cant_be_exiled_by_cause
            .iter()
            .any(|(object, filter, controller)| {
                *object == permanent
                    && filter.matches_with_context_controller(
                        cause,
                        self,
                        *controller,
                        *controller,
                    )
            })
    }

    /// Can this cause make the player discard cards?
    pub fn can_discard_with_cause(
        &self,
        player: PlayerId,
        cause: &ironsmith_core::EventCause,
    ) -> bool {
        use crate::events::cause::CauseFilterRuntimeExt as _;
        !self
            .effect_store
            .cant_effects
            .cant_discard_by_cause
            .iter()
            .any(|(protected, filter, controller)| {
                *protected == player
                    && filter.matches_with_context_controller(cause, self, *controller, *controller)
            })
    }

    /// Can the creature be blocked?
    pub fn can_be_blocked(&self, creature: ObjectId) -> bool {
        self.effect_store.cant_effects.can_be_blocked(creature)
    }

    /// Check contextual static blocking restrictions against the player this
    /// attacker is attacking. In multiplayer combat that player can differ
    /// from the controller of an individual blocking creature.
    pub fn can_be_blocked_by_defender(
        &self,
        attacker: ObjectId,
        fallback_defender: PlayerId,
    ) -> bool {
        if !self.can_be_blocked(attacker) {
            return false;
        }
        let defender = self.current_attack_target_across_lanes(attacker)
            .and_then(|target| crate::combat_state::defending_player_for_attack_target(self, target))
            .unwrap_or(fallback_defender);
        !self
            .effect_store
            .cant_effects
            .conditional_cant_be_blocked
            .iter()
            .filter(|restriction| restriction.attacker == attacker)
            .any(|restriction| {
                crate::condition_eval::evaluate_condition_external(
                    self,
                    &restriction.condition,
                    &crate::condition_eval::ExternalEvaluationContext {
                        controller: restriction.controller,
                        source: restriction.source,
                        defending_player: Some(defender),
                        attacking_player: self.controller_of_id(attacker),
                        filter_source: Some(restriction.source),
                        iterated_player: None,
                        triggering_event: None,
                        trigger_identity: None,
                        ability_index: None,
                        options: Default::default(),
                    },
                )
            })
    }

    /// Can the player lose the game?
    pub fn can_lose_game(&self, player: PlayerId) -> bool {
        self.two_headed_giant_team_members(player)
            .unwrap_or_else(|| vec![player])
            .into_iter()
            .all(|member| self.effect_store.cant_effects.can_lose_game(member))
    }

    /// Can the player win the game?
    pub fn can_win_game(&self, player: PlayerId) -> bool {
        self.two_headed_giant_team_members(player)
            .unwrap_or_else(|| vec![player])
            .into_iter()
            .all(|member| self.effect_store.cant_effects.can_win_game(member))
    }

    /// Can the player become the monarch?
    pub fn can_become_monarch(&self, player: PlayerId) -> bool {
        self.effect_store.cant_effects.can_become_monarch(player)
    }

    /// The most creatures this player may declare as blockers this combat,
    /// from "can't block with more than N creatures" (CR 509.1c).
    pub fn max_blocking_creatures_for_player(&self, player: PlayerId) -> Option<usize> {
        self.effect_store
            .cant_effects
            .max_blocking_creatures_for_player(player)
    }

    /// Whether this player may venture into the dungeon now: a player limited
    /// to one venture each turn can't once a venture of theirs completed this
    /// turn (Keen-Eared Sentry, CR 701.49).
    pub fn can_venture_into_dungeon(&self, player: PlayerId) -> bool {
        !self
            .effect_store
            .cant_effects
            .venture_limited_to_once_each_turn(player)
            || self.player_venture_count_this_turn(player) == 0
    }

    /// How many times this player ventured into the dungeon this turn.
    pub fn player_venture_count_this_turn(&self, player: PlayerId) -> usize {
        self.turn_store
            .turn_history
            .event_records
            .iter()
            .chain(self.turn_store.turn_history.staged_event_records.iter())
            .filter_map(|record| record.event.downcast::<crate::events::KeywordActionEvent>())
            .filter(|event| {
                event.action == crate::events::KeywordActionKind::VentureIntoDungeon
                    && event.player == player
            })
            .count()
    }

    /// Can the player cast spells?
    pub fn can_cast_spells(&self, player: PlayerId) -> bool {
        self.effect_store.cant_effects.can_cast_spells(player)
    }

    /// Can the player activate non-mana abilities?
    pub fn can_activate_non_mana_abilities(&self, player: PlayerId) -> bool {
        self.effect_store
            .cant_effects
            .can_activate_non_mana_abilities(player)
    }

    /// Can the player activate abilities at all (mana abilities included)?
    pub fn can_activate_abilities(&self, player: PlayerId) -> bool {
        self.effect_store
            .cant_effects
            .can_activate_abilities(player)
    }

    /// Can activated abilities of this permanent be activated (including mana abilities)?
    pub fn can_activate_abilities_of(&self, source: ObjectId) -> bool {
        self.effect_store
            .cant_effects
            .can_activate_abilities_of(source)
    }

    /// Can activated abilities with {T} in their costs of this permanent be activated?
    pub fn can_activate_tap_abilities_of(&self, source: ObjectId) -> bool {
        self.effect_store
            .cant_effects
            .can_activate_tap_abilities_of(source)
    }

    /// Can non-mana activated abilities of this permanent be activated?
    pub fn can_activate_non_mana_abilities_of(&self, source: ObjectId) -> bool {
        self.effect_store
            .cant_effects
            .can_activate_non_mana_abilities_of(source)
    }

    /// Can the player cast creature spells?
    pub fn can_cast_creature_spells(&self, player: PlayerId) -> bool {
        self.effect_store
            .cant_effects
            .can_cast_creature_spells(player)
    }

    /// Can the player cast another spell this turn?
    pub fn can_cast_additional_spell_this_turn(&self, player: PlayerId) -> bool {
        self.effect_store
            .cant_effects
            .can_cast_additional_spell_this_turn(player)
    }

    /// Can the player cast another noncreature spell this turn?
    pub fn can_cast_additional_noncreature_spell_this_turn(&self, player: PlayerId) -> bool {
        self.effect_store
            .cant_effects
            .can_cast_additional_noncreature_spell_this_turn(player)
    }

    /// Can the player cast another nonartifact spell this turn?
    pub fn can_cast_additional_nonartifact_spell_this_turn(&self, player: PlayerId) -> bool {
        self.effect_store
            .cant_effects
            .can_cast_additional_nonartifact_spell_this_turn(player)
    }

    /// Can the player cast another non-Phyrexian spell this turn?
    pub fn can_cast_additional_nonphyrexian_spell_this_turn(&self, player: PlayerId) -> bool {
        self.effect_store
            .cant_effects
            .can_cast_additional_nonphyrexian_spell_this_turn(player)
    }

    /// Can counters be placed on this permanent?
    pub fn can_have_counters_placed(&self, permanent: ObjectId) -> bool {
        self.effect_store
            .cant_effects
            .can_have_counters_placed(permanent)
    }

    /// Can counters of this kind be put on the permanent (CR 122.5, 614.17)?
    pub fn can_have_counter_type_placed(
        &self,
        permanent: ObjectId,
        counter_type: crate::object::CounterType,
    ) -> bool {
        self.effect_store
            .cant_effects
            .can_have_counter_type_placed(permanent, counter_type)
    }

    /// Can counters of this kind be removed from the permanent (CR 122.1)?
    pub fn can_have_counter_type_removed(
        &self,
        permanent: ObjectId,
        counter_type: crate::object::CounterType,
    ) -> bool {
        self.effect_store
            .cant_effects
            .can_have_counter_type_removed(permanent, counter_type)
    }

    /// When stun replaces an untap cost, a counter must be removable.
    /// Ordinary untap effects can still attempt the action.
    pub fn can_pay_untap_cost(&self, permanent: ObjectId) -> bool {
        let stun = crate::object::CounterType::Stun;
        self.can_untap(permanent)
            && (self.counter_count(permanent, stun) == 0
                || self.can_have_counter_type_removed(permanent, stun))
    }

    /// Is this object untargetable by an independent rule prohibition?
    pub fn is_untargetable(&self, permanent: ObjectId) -> bool {
        self.effect_store.cant_effects.is_untargetable(permanent)
    }

    pub fn can_target_object_from_source(&self, object: ObjectId, source_id: ObjectId) -> bool {
        if let Some(source) = self.object(source_id)
            && !self.object_is_within_range(self.controller_of(source), object, Some(source_id))
        {
            return false;
        }
        self.effect_store
            .cant_effects
            .can_target_object_from_source(self, object, source_id)
    }

    /// Can this player be targeted?
    pub fn can_target_player(&self, player: PlayerId) -> bool {
        self.effect_store.cant_effects.can_target_player(player)
    }

    /// Can this player be targeted by the specified source object?
    pub fn can_target_player_from_source(&self, player: PlayerId, source_id: ObjectId) -> bool {
        if let Some(source) = self.object(source_id)
            && !self.source_is_exempt_from_range(Some(source_id))
            && !self.player_is_within_range(self.controller_of(source), player)
        {
            return false;
        }
        self.effect_store
            .cant_effects
            .can_target_player_from_source(self, player, source_id)
    }

    /// Targeting by a spell/ability whose controller is independent of its
    /// physical source. Use retained characteristics only after the source
    /// leaves or phases out; controller-only hexproof needs no source object.
    pub fn can_target_player_from_source_or_snapshot(
        &self,
        player: PlayerId,
        source_id: Option<ObjectId>,
        source_snapshot: Option<&crate::snapshot::ObjectSnapshot>,
        targeting_controller: PlayerId,
    ) -> bool {
        if !self.source_snapshot_is_exempt_from_range(source_id, source_snapshot)
            && !self.player_is_within_range(targeting_controller, player)
        {
            return false;
        }
        let source = match (source_id.and_then(|id| self.object(id)), source_snapshot) {
            (Some(object), _) if !self.is_phased_out(object.id) => {
                Some(crate::filter::ObjectSubject::Live(object))
            }
            (_, Some(snapshot)) => Some(crate::filter::ObjectSubject::Snapshot(snapshot)),
            (_, None) => None,
        };
        self.effect_store
            .cant_effects
            .can_target_player_from_subject(self, player, source, targeting_controller)
    }

    /// Can this spell on the stack be countered?
    pub fn can_be_countered(&self, spell: ObjectId) -> bool {
        self.effect_store.cant_effects.can_be_countered(spell)
    }

    /// Check a countering instruction against the retained spell/ability role
    /// and the source's current characteristics or exact last known snapshot.
    pub fn can_be_countered_from_source(
        &self, spell: ObjectId, source_id: ObjectId, controller: PlayerId,
        snapshot: Option<&crate::snapshot::ObjectSnapshot>, is_spell: bool,
    ) -> bool {
        let source = match (self.object(source_id), snapshot) {
            (Some(object), _) => Some(crate::filter::ObjectSubject::Live(object)),
            (_, Some(snapshot)) if snapshot.object_id == source_id => Some(crate::filter::ObjectSubject::Snapshot(snapshot)),
            _ => None,
        };
        self.can_be_countered(spell) && !self.effect_store.cant_effects.cant_be_countered_from.iter().any(|(object, filter, rule_controller)| {
            *object == spell && targeting_source_matches_restriction(
                filter, source, &self.filter_context_for(*rule_controller, Some(source_id)),
                self, !is_spell, controller, false,
            )
        })
    }

    /// Can this permanent transform?
    pub fn can_transform(&self, permanent: ObjectId) -> bool {
        self.effect_store.cant_effects.can_transform(permanent)
    }

    /// Can this permanent phase out?
    pub fn can_phase_out(&self, permanent: ObjectId) -> bool {
        self.effect_store.cant_effects.can_phase_out(permanent)
    }

    /// Can this permanent phase in?
    pub fn can_phase_in(&self, permanent: ObjectId) -> bool {
        self.effect_store.cant_effects.can_phase_in(permanent)
    }

    /// Adds an object to the game.
    /// Admit an independently compiled ability-counter definition. A name has
    /// one meaning within a game; conflicting definitions fail before mutation.
    /// The template outlives its provider and is not itself an object ability.
    pub fn register_named_ability_counter(
        &mut self, kind: crate::object::CounterType, abilities: Vec<crate::ability::Ability>,
    ) -> Result<(), String> {
        self.register_named_ability_counters(&[(kind, abilities)])
    }

    /// Preflight the entire incoming vocabulary before publishing any program
    /// or rebinding any existing counter occurrence.
    pub fn register_named_ability_counters(
        &mut self, programs: &[(crate::object::CounterType, Vec<crate::ability::Ability>)],
    ) -> Result<(), String> {
        let mut staged = std::collections::BTreeMap::new();
        for (kind, abilities) in programs {
            let kind = *kind;
            if let crate::object::CounterType::Named(name) = kind {
                let canonical = ironsmith_core::counter::normalize_named_counter_name(name.as_ref())?;
                if canonical != name.as_ref() { return Err("named ability-counter registry requires a canonical counter identity".into()); }
            }
        if !matches!(kind, crate::object::CounterType::Named(_)) {
            return Err("custom ability programs require a named counter identity".into());
        }
        use crate::marker::CounterTypeExt as _;
        let intrinsic_named = kind.is_ability_counter() || [
            crate::object::CounterType::Flying,crate::object::CounterType::FirstStrike,crate::object::CounterType::DoubleStrike,
            crate::object::CounterType::Deathtouch,crate::object::CounterType::Decayed,crate::object::CounterType::Hexproof,
            crate::object::CounterType::Indestructible,crate::object::CounterType::Lifelink,crate::object::CounterType::Menace,
            crate::object::CounterType::Reach,crate::object::CounterType::Trample,crate::object::CounterType::Vigilance,crate::object::CounterType::Haste,
        ].iter().any(|official|matches!(kind,crate::object::CounterType::Named(name) if official.description().eq_ignore_ascii_case(name.as_ref())));
        if intrinsic_named { return Err("an intrinsic keyword counter cannot be redefined by a custom program".into()); }
        if abilities.iter().all(|ability|matches!(&ability.kind,crate::ability::AbilityKind::Static(value) if value.custom_keyword_name().is_some())) {
            return Err("an ability counter must carry an executable ability beyond its identity marker".into());
        }
        if let Some(previous) = self.named_ability_counter_programs.get(&kind) {
            if !crate::ability_program_identity::ability_programs_equivalent(previous, abilities) { return Err("conflicting named ability-counter definition".into()); }
        }
            if let Some(previous) = staged.insert(kind, abilities.clone()) {
                if !crate::ability_program_identity::ability_programs_equivalent(&previous, abilities) { return Err("conflicting named ability-counter definitions in one admission".into()); }
            }
        }
        staged.retain(|kind, _| !self.named_ability_counter_programs.contains_key(kind));
        if staged.is_empty() {
            return Ok(());
        }
        // Existing ordinary counters acquire abilities when a supplied program is admitted.
        // Validate every recipient before publishing any part of the new vocabulary.
        for object in self.objects_map().values() {
            let additional = staged.keys()
                .map(|kind| u128::from(object.counters.get(kind).copied().unwrap_or(0)))
                .sum();
            object.counters.check_occurrence_capacity(additional).map_err(|error| error.to_string())?;
        }
        for (kind, abilities) in staged {
            self.named_ability_counter_programs.insert(kind, abilities.clone());
            let ids = self.objects.keys().copied().collect::<Vec<_>>();
            for id in ids {
                if let Some(object) = self.object_mut(id) { object.counters.bind_named_ability_program(kind, abilities.clone()); }
            }
            self.mark_continuous_state_dirty();
        }
        Ok(())
    }

    /// Admit all programs of a supplied source definition as one transaction.
    pub fn register_ability_counter_definitions(&mut self, definition: &crate::cards::CardDefinition) -> Result<(), String> {
        let programs = definition.ability_counter_definitions.iter().map(|(name, program)| {
            ironsmith_core::counter::normalize_named_counter_name(name)
                .map(|name| (crate::object::CounterType::Named(name.into()), program.clone()))
        }).collect::<Result<Vec<_>, _>>()?;
        self.register_named_ability_counters(&programs)
    }

    /// Record a native object without asserting that a creation has arrived
    /// in any game zone. Only originless entry preparation uses this path.
    fn record_new_object(&mut self, mut object: Object) -> (Zone, ObjectId, PlayerId) {
        for (kind, program) in self.named_ability_counter_programs.iter() {
            object.counters.bind_named_ability_program(*kind, program.clone());
        }
        let mut associations_changed = false;
        for subtype in object.subtypes.iter().copied().filter(|ty| ty.is_custom_vocabulary()) {
            associations_changed |= ironsmith_core::custom_subtypes::merge_subtype_associations(&mut self.custom_subtypes, subtype);
        }
        self.custom_subtypes.sort_by_key(|ty| format!("{ty:?}"));
        if associations_changed {
            self.invalidate_custom_subtype_association_views();
        }
        self.mark_continuous_state_dirty();
        self.bump_mutation_revision();
        let zone = object.zone;
        let id = object.id;
        let owner = object.cast_zone_holder();
        let stable_id = object.stable_id;

        self.next_object_id = self.next_object_id.max(id.0.saturating_add(1));
        self.object_store.changes.record(id);
        self.object_membership_revision += 1;
        self.object_store.objects.insert(id, Arc::new(object));
        self.object_store.render_changes.record(id);
        self.object_store.stable_id_index.insert(stable_id, id);

        (zone, id, owner)
    }

    fn index_new_object_zone(&mut self, zone: Zone, id: ObjectId, owner: PlayerId) {
        self.bump_zone_revision(zone);
        // Update zone indexes
        match zone {
            Zone::Battlefield => {
                self.turn_store
                    .came_under_control_since_last_upkeep
                    .insert(id);
                self.object_store.battlefield.push(id);
                self.battlefield_flags_mut()
                    .controller_at_last_refresh
                    .insert(id, owner);
            }
            Zone::Command => self.object_store.command_zone.push(id),
            Zone::Exile => self.object_store.exile.push(id),
            Zone::Ante => self.object_store.ante.push(id),
            Zone::Library => {
                if let Some(player) = self.player_mut(owner) {
                    player.library.push(id);
                }
                self.bump_library_top_revision(owner);
            }
            Zone::Hand => {
                if let Some(player) = self.player_mut(owner) {
                    player.hand.push(id);
                }
            }
            Zone::Graveyard => {
                if let Some(player) = self.player_mut(owner) {
                    player.graveyard.push(id);
                }
            }
            Zone::OutsideGame => {
                if let Some(player) = self.player_mut(owner) {
                    player.sideboard.push(id);
                }
            }
            Zone::Stack => {
                // Stack entries are managed separately via StackEntry
            }
        }

        // Validate zone consistency in debug builds
        #[cfg(debug_assertions)]
        self.debug_assert_zone_consistency();
    }

    pub fn add_object(&mut self, object: Object) {
        let (zone, id, owner) = self.record_new_object(object);
        self.index_new_object_zone(zone, id, owner);
    }

    /// Creates an object from a card and adds it to the specified zone.
    pub fn create_object_from_card(
        &mut self,
        card: &Card,
        owner: PlayerId,
        zone: Zone,
    ) -> ObjectId {
        self.register_card_subtypes(card);
        // Retain the physical definition at creation, before overlays or copies
        // change the live object's characteristics. Raw Card creation has no
        // authored program, so this is the exact original native definition.
        self.object_store
            .shared_handles_for_definition(&crate::cards::CardDefinition::new(card.clone()));
        self.prime_linked_face_lookup(card.other_face_name.as_deref(), card.other_face);
        let id = self.new_object_id();
        let mut object = Object::from_card(id, card, owner, zone);
        if zone == Zone::Battlefield
            && let Some(loyalty) = object.base_loyalty
            && loyalty > 0
        {
            object.add_counters(crate::object::CounterType::Loyalty, loyalty);
        }
        self.add_object(object);
        if zone == Zone::Battlefield {
            // Seed battlefield objects with an entry timestamp so layer timestamp
            // ordering is deterministic (replay setup, fixtures, etc.).
            self.effect_store.continuous_effects.record_entry(id);
            self.handle_day_night_object_entered(id);
            self.initialize_intrinsic_battle_state(id);
        }
        id
    }

    /// Resolve family metadata against this game's explicitly admitted
    /// vocabulary. Legacy values retain their spelling identity; another
    /// artifact may supply additional associations of that same identity.
    pub fn admitted_subtype(&self, subtype: crate::types::Subtype) -> crate::types::Subtype {
        let crate::types::Subtype::Custom(incoming)=subtype else{return subtype;};
        match self.custom_subtypes.iter().find(|candidate|**candidate==subtype) {
            Some(crate::types::Subtype::Custom(known))=>crate::types::Subtype::Custom(incoming.union_associations(*known)),
            _=>subtype,
        }
    }

    /// Official vocabulary plus this game's referenced custom types, in stable order.
    pub fn subtypes_in_family(&self, family: crate::types::SubtypeFamily) -> Vec<Subtype> {
        let mut result: Vec<_> = family.all_subtypes().iter().copied()
            .filter(|ty| matches!(ty, Subtype::Custom(_)) || !ty.is_custom_vocabulary())
            .collect();
        for &subtype in self.custom_subtypes.iter() {
            if subtype.belongs_to_family(family) && !result.contains(&subtype) {
                result.push(subtype);
            }
        }
        result
    }

    pub fn register_card_subtypes(&mut self, card: &crate::card::Card) {
        let mut changed = false;
        for subtype in card.custom_subtypes.iter().chain(&card.subtypes).copied() {
            changed |= ironsmith_core::custom_subtypes::merge_subtype_associations(&mut self.custom_subtypes, subtype);
        }
        if changed {
            self.custom_subtypes.sort_by_key(|ty| (format!("{:?}", ty), ty.to_string()));
            self.invalidate_custom_subtype_association_views();
            self.mark_continuous_state_dirty();
            self.bump_mutation_revision();
        }
    }

    /// A newly admitted family association of an existing custom subtype
    /// identity changes every derived view that spells it, including stored
    /// effect-free results whose own object and timestamps did not change.
    fn invalidate_custom_subtype_association_views(&self) {
        self.runtime_cache.effect_free_baseline.borrow_mut().entries = Default::default();
    }

    /// Creates an object from a CardDefinition (includes abilities and spell effects).
    fn instantiate_card_definition(
        &mut self, def: &crate::cards::CardDefinition, owner: PlayerId, zone: Zone,
    ) -> Object {
        self.register_ability_counter_definitions(def)
            .expect("conflicting supplied named ability-counter definition");
        self.register_card_subtypes(&def.card);
        self.prime_linked_face_definitions(def);
        let id = self.new_object_id();
        let handles = self.object_store.shared_handles_for_definition(def);
        let mut object = Object::from_card_definition_with_shared(id, def, owner, zone, &handles);
        // CR 709.4: outside the stack a split card's mana value is the total
        // of both halves, so remember the other half's cost.
        if object.linked_face_layout == crate::card::LinkedFaceLayout::Split
            && let Some(other_half) = self.linked_face_definition_by_name_or_id(
                object.other_face_name.as_deref(),
                object.other_face,
            )
        {
            object.linked_face_mana_cost = other_half
                .card
                .mana_cost
                .clone()
                .map(crate::object::SharedValue::from);
            // CR 709.4a-d: it also has both halves' names, colors and types.
            let mut other_half_view = object.clone();
            other_half_view.apply_definition_face(&other_half);
            object.split_combined = Some(
                crate::object::SplitCombinedCharacteristics::from_halves(&object, &other_half_view)
                    .into(),
            );
        }
        object
    }

    pub fn create_object_from_definition(
        &mut self,
        def: &crate::cards::CardDefinition,
        owner: PlayerId,
        zone: Zone,
    ) -> ObjectId {
        let mut object = self.instantiate_card_definition(def, owner, zone);
        let id = object.id;
        if zone == Zone::Battlefield
            && let Some(loyalty) = object.base_loyalty
            && loyalty > 0
        {
            object.add_counters(crate::object::CounterType::Loyalty, loyalty);
        }
        self.add_object(object);
        if zone == Zone::Battlefield {
            self.seed_manual_battlefield_entry(id, owner);
        }
        id
    }

    pub(crate) fn stage_originless_card_entry(
        &mut self, definition: &crate::cards::CardDefinition,
        mut creation: crate::events::CreateCardsEvent,
    ) -> ObjectId {
        let mut definition = definition.clone();
        definition.card.is_token = false;
        let object = self.instantiate_card_definition(&definition, creation.player, Zone::Battlefield);
        let id = object.id;
        creation.amount = 1; creation.selection_finalized = true;
        self.runtime_cache.pending_entries.originless_card_entries.insert(id, creation);
        self.record_new_object(object);
        id
    }

    pub(crate) fn is_originless_card_entry_pending(&self, id: ObjectId) -> bool {
        self.runtime_cache.pending_entries.originless_card_entries.contains_key(&id)
    }

    /// Used only by the isolated native prospective-entry query world.
    pub(crate) fn activate_originless_entry_projection(&mut self, id: ObjectId) {
        self.runtime_cache.pending_entries.originless_card_entries.remove(&id);
    }

    fn materialize_originless_card_entry(&mut self, id: ObjectId, zone: Zone) -> Option<ObjectId> {
        if !self.is_originless_card_entry_pending(id) {
            return None;
        }
        self.runtime_cache.pending_entries.originless_card_entries.remove(&id)?;
        let owner = self.object(id)?.owner;
        self.object_mut(id)?.zone = zone;
        self.index_new_object_zone(zone, id, owner);
        if zone == Zone::Battlefield {
            self.set_summoning_sick(id);
            self.effect_store.continuous_effects.record_entry(id);
            self.restamp_object_stickers(id);
            self.handle_day_night_object_entered(id);
            self.note_attraction_entered_battlefield(id);
        }
        Some(id)
    }

    /// Put a token made from `def` directly into `zone` as a setup action,
    /// outside any effect: no creation event, replacement or trigger.
    pub fn create_token_object_from_definition(
        &mut self,
        def: &crate::cards::CardDefinition,
        controller: PlayerId,
        zone: Zone,
    ) -> ObjectId {
        self.register_ability_counter_definitions(def)
            .expect("conflicting supplied token ability-counter definition");
        let id = self.new_object_id();
        let mut object = self.object_from_token_definition(id, def, controller);
        object.zone = zone;
        if zone == Zone::Battlefield
            && let Some(loyalty) = object.base_loyalty
            && loyalty > 0
        {
            object.add_counters(crate::object::CounterType::Loyalty, loyalty);
        }
        self.add_object(object);
        if zone == Zone::Battlefield {
            self.seed_manual_battlefield_entry(id, controller);
        }
        id
    }

    fn seed_manual_battlefield_entry(&mut self, id: ObjectId, owner: PlayerId) {
        // Seed battlefield objects with an entry timestamp so static ability
        // effects use proper timestamp order in layers.
        self.effect_store.continuous_effects.record_entry(id);
        self.handle_day_night_object_entered(id);
        self.initialize_intrinsic_battle_state(id);
        if self.object(id).is_some_and(|object| {
            object.abilities.iter().any(|ability| match &ability.kind {
                crate::ability::AbilityKind::Static(static_ability) => {
                    static_ability.life_total_note_as_enters().is_some()
                }
                _ => false,
            })
        }) {
            self.note_life_total_for_source(id, owner);
        }
    }

    pub(crate) fn object_from_token_definition(
        &mut self,
        id: ObjectId,
        def: &crate::cards::CardDefinition,
        controller: PlayerId,
    ) -> Object {
        self.register_ability_counter_definitions(def)
            .expect("conflicting supplied token ability-counter definition");
        self.register_card_subtypes(&def.card);
        self.prime_linked_face_definitions(def);
        let handles = self.object_store.shared_handles_for_definition(def);
        Object::from_token_definition_with_shared(id, def, controller, &handles)
    }

    /// Latest exact native definition retained at creation/explicit application.
    /// Read physical metadata from this immutable store, never from a live
    /// object's copied/overlaid characteristics or a mutable name alias.
    pub fn retained_card_definition(&self, id: CardId) -> Option<&crate::cards::CardDefinition> {
        self.object_store
            .card_shared
            .get(&id)
            .map(|handles| handles.definition())
    }

    /// Cache a linked-face definition for later runtime lookups.
    pub fn register_linked_face_definition(&mut self, def: &crate::cards::CardDefinition) {
        self.cache_linked_face_definition(def);
    }

    pub fn set_conjure_loader(
        &mut self,
        loader: fn(&str) -> Result<Vec<crate::cards::CardDefinition>, String>,
    ) {
        self.conjure_loader = Some(loader);
    }

    pub(crate) fn conjure_definition(
        &mut self,
        name: &str,
    ) -> Result<Option<crate::cards::CardDefinition>, String> {
        if let Some(definition) = self.printed_definition_for_noted_name(name) {
            return Ok(Some(definition));
        }
        let Some(load) = self.conjure_loader else { return Ok(None) };
        let faces = load(name)?;
        let key = name.trim().to_lowercase();
        let Some(card) = faces.iter().find(|face| face.name().to_lowercase() == key) else {
            return Ok(None);
        };
        for face in &faces {
            self.register_linked_face_definition(face);
        }
        Ok(Some(card.clone()))
    }

    /// Cache a definition and its linked face using an explicit catalog.
    pub fn register_linked_face_family_from_catalog<C: crate::session::CardCatalog>(
        &mut self,
        def: &crate::cards::CardDefinition,
        catalog: &C,
    ) {
        self.cache_linked_face_definition(def);
        let other_face_name = def
            .card
            .other_face_name
            .as_deref()
            .or_else(|| crate::cards::meld_result_name(def.name()));
        if let Some(other_def) = catalog
            .linked_face_definition(other_face_name, def.card.other_face)
            .cloned()
        {
            self.register_card_subtypes(&other_def.card);
            self.cache_linked_face_definition(&other_def);
        }
    }

    /// Create an object after explicitly priming linked-face lookup from a catalog.
    pub fn create_object_from_catalog_definition<C: crate::session::CardCatalog>(
        &mut self,
        def: &crate::cards::CardDefinition,
        catalog: &C,
        owner: PlayerId,
        zone: Zone,
    ) -> ObjectId {
        self.register_linked_face_family_from_catalog(def, catalog);
        self.create_object_from_definition(def, owner, zone)
    }

    pub fn create_hidden_card_placeholder(
        &mut self,
        owner: PlayerId,
        zone: Zone,
        slot: u16,
        commitment: String,
    ) -> ObjectId {
        let id = self.new_object_id();
        let object = Object::new_hidden_card(id, owner, zone);
        self.add_object(object);
        let incarnation = Some(self.hidden_incarnation_high_water());
        self.auxiliary_tracking_mut().hidden_cards.insert(
            id,
            HiddenCardInfo {
                incarnation,
                owner,
                zone,
                slot,
                origin_slot: Some(slot),
                origin_commitment: Some(commitment.clone()),
                commitment,
                public_slot: None,
                public_commitment: None,
            },
        );
        id
    }

    pub fn hidden_incarnation_high_water(&self) -> u64 {
        self.auxiliary_tracking.hidden_incarnation_high_water
    }

    pub(crate) fn reserve_hidden_incarnation_epoch(&mut self) -> Result<u64, String> {
        let next = self
            .hidden_incarnation_high_water()
            .checked_add(1)
            .ok_or_else(|| "hidden-card incarnation history is exhausted".to_string())?;
        self.auxiliary_tracking_mut().hidden_incarnation_high_water = next;
        Ok(next)
    }

    pub(crate) fn observe_hidden_incarnation(&mut self, incarnation: Option<u64>) {
        if let Some(value) = incarnation {
            let next = self.hidden_incarnation_high_water().max(value);
            self.auxiliary_tracking_mut().hidden_incarnation_high_water = next;
        }
    }

    pub fn hidden_card_info(&self, id: ObjectId) -> Option<&HiddenCardInfo> {
        self.auxiliary_tracking.hidden_cards.get(&id)
    }

    pub fn hidden_card_entries(&self) -> impl Iterator<Item = (&ObjectId, &HiddenCardInfo)> + '_ {
        self.auxiliary_tracking.hidden_cards.iter()
    }

    pub fn set_hidden_card_info(&mut self, id: ObjectId, mut info: HiddenCardInfo) {
        // Hydration and later shuffles update the current identity, never the
        // first commitment that independently authenticates this physical card.
        if let Some(existing) = self.hidden_card_info(id) {
            info.incarnation = existing.incarnation;
            info.origin_slot = existing.origin_slot.or(Some(existing.slot));
            info.origin_commitment = existing
                .origin_commitment
                .clone()
                .or_else(|| Some(existing.commitment.clone()));
        } else {
            if info.incarnation == Some(0) {
                info.incarnation = Some(self.hidden_incarnation_high_water());
            }
            info.origin_slot.get_or_insert(info.slot);
            info.origin_commitment
                .get_or_insert_with(|| info.commitment.clone());
        }
        self.observe_hidden_incarnation(info.incarnation);
        self.auxiliary_tracking_mut().hidden_cards.insert(id, info);
    }

    pub fn is_hidden_card_placeholder(&self, id: ObjectId) -> bool {
        self.auxiliary_tracking.hidden_cards.contains_key(&id)
            && self.hidden_card_physical_object(id).is_some_and(|(object, _)| object.card.is_none())
    }

    pub fn reveal_hidden_card_with_definition(
        &mut self,
        id: ObjectId,
        def: &crate::cards::CardDefinition,
    ) -> Option<HiddenCardInfo> {
        let info = self.auxiliary_tracking.hidden_cards.get(&id)?.clone();
        let (object, zone) = self.hidden_card_physical_object(id)?;
        if let Some(physical_card) = object.card {
            if physical_card != def.card.id {
                return None;
            }
            // Reopening a known physical card authenticates its identity; it
            // must not reset a copied/alternate face or add loyalty counters.
            // Opening never settles the shared claim ledger (openings are not
            // symmetric across peers; see `HiddenIdentityObligation`).
            return Some(info);
        }
        self.register_card_subtypes(&def.card);
        self.prime_linked_face_definitions(def);
        let handles = self.object_store.shared_handles_for_definition(def);
        if let Some((stable, index)) = self.merged_component_location(id) {
            let permanent = self.find_object_by_stable_id(stable)?;
            let component = &mut self.commander_tracking_mut().merged_permanents.get_mut(&stable)?.components[index];
            if !component.object.learn_face_down_identity_with_shared(def, &handles) {
                component.object.apply_card_definition_with_shared(def, &handles);
            }
            component.destination_object.apply_card_definition_with_shared(def, &handles);
            self.refresh_merged_permanent_characteristics(permanent);
        } else {
            let object = self.object_mut(id)?;
            // Learning a face-down object's identity (privately or publicly) does
            // not turn it face up: keep the face-down overlay, its public
            // characteristics and counters, and store the printed card for when it
            // is turned face up (CR 708.2, 708.8).
            if !object.learn_face_down_identity_with_shared(def, &handles) {
                object.apply_card_definition_with_shared(def, &handles);
                if zone == Zone::Battlefield
                    && let Some(loyalty) = object.base_loyalty
                    && loyalty > 0
                {
                    object.add_counters(crate::object::CounterType::Loyalty, loyalty);
                }
            }
        }
        if self.metadata.end_reveals_published.is_some() {
            self.reveal_face_down_objects_at_game_end();
        }
        self.mark_continuous_state_dirty();
        Some(info)
    }

    /// The card a draw by `player` takes: the top of their library (CR
    /// 121.1), or the bottom while a draw-from-bottom rule applies to them.
    pub fn next_draw_card(&self, player: PlayerId) -> Option<ObjectId> {
        let library = &self.player(player)?.library;
        // CR 111.8: tokens that left the battlefield cannot move again.
        // They may still be in the library until the next SBA check.
        let mut cards = library.iter().copied().filter(|id| {
            self.object(*id).is_some_and(|o| o.kind == crate::object::ObjectKind::Card)
        });
        if self.effect_store.cant_effects.draws_from_bottom.contains(&player) {
            cards.next()
        } else {
            cards.next_back()
        }
    }

    /// Draws cards for a player, moving them from library to hand.
    /// Uses move_object to properly update the object's zone.
    /// Returns the new ObjectIds of the drawn cards.
    pub fn draw_cards(&mut self, player: PlayerId, count: usize) -> Vec<ObjectId> {
        let mut drawn = Vec::new();
        for _ in 0..count {
            // The top card of the library (last element), or the bottom card
            // under a draw-from-bottom rule (River Song).
            let card_id = self.next_draw_card(player);

            if let Some(id) = card_id {
                // Move from library to hand
                if let Some(new_id) = self.move_object_by_game_rule(id, Zone::Hand) {
                    self.retain_announcement_draw(new_id);
                    drawn.push(new_id);
                }
            } else {
                self.record_empty_library_draw_attempt(player);
            }
        }
        drawn
    }

    /// Draws cards for a player, allowing commander draw replacements to be chosen.
    ///
    /// Only cards that actually move to hand are returned.
    pub fn draw_cards_with_dm(
        &mut self,
        player: PlayerId,
        count: usize,
        decision_maker: &mut dyn crate::decision::DecisionMaker,
    ) -> Vec<ObjectId> {
        let mut drawn = Vec::new();
        for _ in 0..count {
            let card_id = self.next_draw_card(player);

            let Some(id) = card_id else {
                // The flag is idempotent and nothing refills the library
                // mid-loop, so a saturated count stops after one empty draw.
                self.record_empty_library_draw_attempt(player);
                break;
            };

            // CR 121.2, 401.6. Multi-card draws expose each intervening
            // top card before it leaves the library. The final state alone
            // cannot communicate those public views to observers.
            if self.player(player).is_some_and(|p| p.library.last() == Some(&id))
                && self.library_top_reveal_sources_may_exist()
                && self.library_top_is_publicly_revealed(player)
            {
                for viewer in self.players.iter().filter(|p| p.is_in_game()).map(|p| p.id) {
                    let view = crate::decisions::context::ViewCardsContext::new(
                        viewer, player, None, Zone::Library, "Revealed top card before draw",
                    ).with_public(true);
                    decision_maker.view_cards(self, viewer, &[id], &view);
                }
                if decision_maker.awaiting_choice() {
                    break;
                }
            }

            let final_zone =
                self.resolve_commander_move_destination(id, Zone::Hand, decision_maker);
            if decision_maker.awaiting_choice() {
                break;
            }
            if let Some(new_id) = self.move_object_by_game_rule(id, final_zone)
                && final_zone == Zone::Hand
            {
                self.retain_announcement_draw(new_id);
                drawn.push(new_id);
            }
        }
        drawn
    }

    /// Record one unreplaced attempt to draw from an empty library.
    pub fn record_empty_library_draw_attempt(&mut self, player: PlayerId) {
        if let Some(player) = self.player_mut(player) {
            player.attempted_draw_from_empty_library = true;
        }
    }

    /// Complete the CR 704.5b observation window for a real SBA pass.
    pub(crate) fn clear_empty_library_draw_attempts_since_sba(&mut self) {
        // Mutable access to `players` invalidates the continuous state, so
        // touch them only when a flag is set. This used to run on every pass
        // and hid mutations that did not invalidate on their own; those are
        // now observed directly (`observe_combat_mutations`) and checked by
        // the paranoid fixed-point oracle.
        if !self.players.iter().any(|player| player.attempted_draw_from_empty_library) {
            return;
        }
        for player in &mut self.players {
            player.attempted_draw_from_empty_library = false;
        }
    }

    /// Moves an object to a new zone.
    /// Per MTG rule 400.7, this creates a new object (new ID).
    /// Returns the new ObjectId.
    fn create_meld_component_object(
        &mut self,
        component: &MeldComponentState,
        zone: Zone,
    ) -> Option<ObjectId> {
        let def = self.linked_face_definition_by_name_or_id(Some(&component.name), None)?;
        let new_id = self.new_object_id();
        let handles = self.object_store.shared_handles_for_definition(&def);
        let mut object = crate::object::Object::from_card_definition_with_shared(
            new_id,
            &def,
            component.owner,
            zone,
            &handles,
        );
        object.stable_id = component.stable_id;
        self.add_object(object);
        Some(new_id)
    }

    fn create_merged_component_object(
        &mut self,
        component: &MergedPermanentComponentState,
        zone: Zone,
    ) -> Option<ObjectId> {
        let new_id = self.new_object_id();
        // The destination/front-face representation was captured when the
        // component joined the merge. Never invoke registry/card-name loading
        // while splitting a merged object.
        let mut object = component.destination_object.clone();
        object.id = new_id;
        object.stable_id = component.object.stable_id;
        object.zone = zone;
        object.counters.clear();
        object.attached_to = None;
        object.attachments.clear();
        object.cast_alternative_method = None;
        object.optional_costs_paid = crate::cost::OptionalCostsPaid::default();
        object.keyword_payment_contributions_to_cast.clear();
        object.cast_tagged_objects.clear();
        object.temporary_static_ability_grants.clear();
        object.x_value = None;
        self.add_object(object);
        // Every component is a new object in its destination zone. Record a
        // timestamp now; CR 730.3b may subsequently replace the relative
        // timestamps of simultaneously exiled components in player order.
        self.effect_store.continuous_effects.record_entry(new_id);
        Some(new_id)
    }

    fn cache_linked_face_definition(&mut self, def: &crate::cards::CardDefinition) {
        self.object_store.shared_handles_for_definition(def);
        self.object_store.linked_face_definitions_by_id
            .insert(def.card.id, def.clone());
        self.object_store.linked_face_definitions_by_name
            .insert(def.card.name.to_string(), def.clone());
        // Faces compiled independently name each other but carry unrelated
        // linked ids. A face whose named partner already belongs to a
        // registered family joins that family instead of founding its own.
        let named_family_front = def
            .card
            .other_face_name
            .as_deref()
            .and_then(|name| self.linked_face_definitions_by_name.get(name))
            .filter(|partner| partner.card.other_face_name.as_deref() == Some(def.card.name.as_str()))
            .and_then(|partner| self.linked_face_fronts.get(&partner.card.id).copied());
        if let Some(front) = named_family_front
            && !self.linked_face_fronts.contains_key(&def.card.id)
        {
            self.object_store.linked_face_fronts.insert(def.card.id, front);
            if let Some(other) = def.card.other_face {
                self.object_store.linked_face_fronts.entry(other).or_insert(front);
            }
        } else if let Some(other) = def.card.other_face
            && !self.linked_face_fronts.contains_key(&def.card.id)
            && !self.linked_face_fronts.contains_key(&other)
        {
            self.object_store.linked_face_fronts.insert(def.card.id, def.card.id);
            self.object_store.linked_face_fronts.insert(other, def.card.id);
        }
    }

    /// Whether `shown` is the back face of the linked-face family it shares
    /// with `other` (CR 712.8a). Falls back to card-id order for families
    /// whose registration order is unknown.
    pub(crate) fn linked_face_is_back(
        &self,
        shown: crate::ids::CardId,
        other: crate::ids::CardId,
    ) -> bool {
        match (
            self.linked_face_fronts.get(&shown),
            self.linked_face_fronts.get(&other),
        ) {
            (Some(front), Some(other_front)) if front == other_front => *front != shown,
            _ => shown.0 > other.0,
        }
    }

    fn load_linked_face_definition(
        &self,
        name: Option<&str>,
        id: Option<crate::ids::CardId>,
    ) -> Option<crate::cards::CardDefinition> {
        #[cfg(test)]
        if let Some(definition) = crate::cards::linked_face_definition_by_name_or_id(name, id) {
            return Some(definition);
        }

        if let Some(face_name) = name {
            if let Ok(definition) = crate::cards::CardRegistry::try_compile_card(face_name) {
                return Some(definition);
            }

            let mut registry = crate::cards::CardRegistry::new();
            registry.ensure_cards_loaded([face_name]);
            if let Some(definition) = registry.get(face_name).cloned() {
                return Some(definition);
            }
        }

        let card_id = id?;
        let registry = crate::cards::CardRegistry::with_builtin_cards();
        registry.get_by_id(card_id).cloned()
    }

    fn prime_linked_face_lookup(&mut self, name: Option<&str>, id: Option<crate::ids::CardId>) {
        if let Some(face_name) = name
            && self.linked_face_definitions_by_name.contains_key(face_name)
        {
            return;
        }

        if let Some(card_id) = id
            && self.linked_face_definitions_by_id.contains_key(&card_id)
        {
            return;
        }

        if let Some(other_def) = self.load_linked_face_definition(name, id) {
            self.register_card_subtypes(&other_def.card);
            self.cache_linked_face_definition(&other_def);
        }
    }

    fn prime_linked_face_definitions(&mut self, def: &crate::cards::CardDefinition) {
        self.register_card_subtypes(&def.card);
        if def.card.other_face.is_none() && def.card.other_face_name.is_none() {
            return;
        }

        self.cache_linked_face_definition(def);
        self.prime_linked_face_lookup(def.card.other_face_name.as_deref(), def.card.other_face);
    }

    /// Whether the object's current copiable characteristics include a prepare spell.
    pub fn has_prepare_spell(&self, id: crate::ids::ObjectId) -> bool {
        self.prepare_spell_definition(id).is_some()
    }

    /// CR 722.2a/b: the prepare spell is part of the permanent's current
    /// copiable values, so a copy of a preparation card has it and a
    /// preparation card copying something else doesn't.
    fn copiable_prepare_spell_name(&self, id: crate::ids::ObjectId) -> Option<Option<String>> {
        let object = self.object(id)?;
        if object.zone != crate::zone::Zone::Battlefield {
            return None;
        }
        let chars = self.calculated_characteristics_arc(id)?;
        let values = chars.copy_values.as_ref()?;
        if values.copy_face_layout == crate::card::LinkedFaceLayout::Prepare
            && let Some(face) = values.other_copy_face.as_ref()
        {
            return Some(Some(face.name.clone()));
        }
        // Initial characteristics already contain printed linked values.
        // A missing half is authoritative even when a copy keeps the name.
        Some(None)
    }

    /// Resolve the currently displayed definition without confusing equal names
    /// from independent retained graphs or the original physical card identity.
    pub fn displayed_face_definition(
        &self,
        object: &Object,
    ) -> Option<crate::cards::CardDefinition> {
        if let Some(other_id) = object.other_face
            && let Some(other) = self.linked_face_definitions_by_id.get(&other_id)
            && let Some(shown_id) = other.card.other_face
            && let Some(shown) = self.linked_face_definitions_by_id.get(&shown_id)
            && shown.card.other_face == Some(other_id)
            && shown.card.name == object.name.as_ref()
        {
            return Some(shown.clone());
        }
        // Legacy catalog-backed objects may not have both definitions cached.
        self.linked_face_definition_by_name_or_id(Some(object.name.as_ref()), object.card)
    }

    /// Whether a permanent is a transformed permanent: a transforming
    /// double-faced permanent with its back face up (CR 712.2, glossary
    /// "Transformed Permanent"). Transform-like families keep the front face
    /// at the lower card id, so the face shown is the back face exactly when
    /// its id is greater than its linked face's id.
    pub fn is_transformed_permanent(&self, id: crate::ids::ObjectId) -> bool {
        let Some(object) = self.object(id) else {
            return false;
        };
        if object.zone != crate::zone::Zone::Battlefield
            || object.linked_face_layout != crate::card::LinkedFaceLayout::TransformLike
            || self.is_face_down(id)
            // CR 701.27g / 730.2i: a merged permanent is never a transformed
            // permanent, even if it has a transformed face up.
            || self.merged_permanent(object.stable_id).is_some()
        {
            return false;
        }
        // The face up is the linked partner of the face down. A copy effect
        // rewrites the shown name (Lazotep Convert entering as a copy of a
        // creature card), but the permanent is still its double-faced card
        // with the back face up (CR 712.2, 707.2), so don't require the
        // printed face's name to match.
        let shown_id = object
            .other_face
            .and_then(|other| self.linked_face_definitions_by_id.get(&other))
            .and_then(|other| other.card.other_face)
            .or_else(|| {
                self.displayed_face_definition(object)
                    .map(|definition| definition.card.id)
            });
        let other_id = match object.other_face {
            Some(other) => Some(other),
            None => self
                .linked_face_definition_by_name_or_id(object.other_face_name.as_deref(), None)
                .map(|definition| definition.card.id),
        };
        matches!((shown_id, other_id), (Some(shown), Some(other))
            if self.linked_face_is_back(shown, other)
                // Modal and transforming cards share the TransformLike layout.
                // The linked definition, not the currently copied name, records
                // whether this is a transforming DFC (CR 712.2).
                && self.linked_face_definitions_by_id.get(&shown)
                    .is_none_or(|definition| definition.card.transforming_dfc))
    }
    /// The prepare spell face of a prepared permanent, if it has one.
    pub fn prepare_spell_definition(
        &self,
        id: crate::ids::ObjectId,
    ) -> Option<crate::cards::CardDefinition> {
        let object = self.object(id)?;
        if let Some(copiable) = self.copiable_prepare_spell_name(id) {
            let name = copiable?;
            let definition = if object.linked_face_layout == crate::card::LinkedFaceLayout::Prepare
                && object.other_face_name.as_deref() == Some(name.as_str())
            {
                self.linked_face_definition_by_name_or_id(Some(&name), object.other_face)
            } else {
                self.linked_face_definition_by_name_or_id(Some(&name), None)
            };
            return definition;
        }
        if object.linked_face_layout != crate::card::LinkedFaceLayout::Prepare {
            return None;
        }
        self.linked_face_definition_by_name_or_id(
            object.other_face_name.as_deref(),
            object.other_face,
        )
    }

    /// Resolve an explicitly authored meld pair, falling back to the printed catalog.
    pub fn meld_counterpart_name(&self, name: &str) -> Option<String> {
        if let Some(front) = self.linked_face_definition_by_name_or_id(Some(name), None)
            && let Some(partner_name) = front.card.meld_partner_name.as_deref()
        {
            let partner = self.linked_face_definition_by_name_or_id(Some(partner_name), None)?;
            // Both physical fronts must name each other and the same result.
            if partner.card.meld_partner_name.as_deref().is_some_and(|other| other.eq_ignore_ascii_case(name))
                && front.card.other_face_name.is_some()
                && front.card.other_face_name == partner.card.other_face_name
            {
                return Some(partner.card.name.clone());
            }
            return None;
        }
        crate::cards::meld_counterpart_name(name).map(str::to_owned)
    }

    pub fn linked_face_definition_by_name_or_id(
        &self,
        name: Option<&str>,
        id: Option<crate::ids::CardId>,
    ) -> Option<crate::cards::CardDefinition> {
        // An exact retained graph node takes precedence over a name alias when
        // both identify the same face. Distinct runtime definitions may share
        // names. A different requested name still selects the displayed face:
        // callers can pair that name with the original physical card's id.
        if let Some(card_id) = id
            && let Some(definition) = self.linked_face_definitions_by_id.get(&card_id)
            && name.is_none_or(|face_name| face_name == definition.card.name)
        {
            return Some(definition.clone());
        }

        if let Some(face_name) = name
            && let Some(definition) = self.linked_face_definitions_by_name.get(face_name)
        {
            return Some(definition.clone());
        }

        if let Some(card_id) = id
            && let Some(definition) = self.linked_face_definitions_by_id.get(&card_id)
        {
            return Some(definition.clone());
        }

        self.load_linked_face_definition(name, id)
    }

    /// Resolve a noted name to a printed face without requiring the note to
    /// preserve the capitalization of the registered card definition.
    pub(crate) fn printed_definition_for_noted_name(
        &self,
        name: &str,
    ) -> Option<crate::cards::CardDefinition> {
        let name = name.trim();
        if let Some(definition) = self.linked_face_definitions_by_name.get(name) {
            return Some(definition.clone());
        }
        let folded = name.to_lowercase();
        let mut matches = self
            .linked_face_definitions_by_name
            .iter()
            .filter(|(registered, _)| registered.to_lowercase() == folded);
        if let Some((_, definition)) = matches.next()
            && matches.next().is_none()
        {
            return Some(definition.clone());
        }
        self.load_linked_face_definition(Some(name), None)
    }
}

/// Outstanding skipped turns. Each instruction adds a separate replacement;
/// consuming one turn uses exactly one of them (CR 614.10a).
#[derive(Debug, Clone, Default)]
pub struct PendingTurnSkips {
    // Ordered: `iter()` feeds a first-match consume in team games.
    counts: std::collections::BTreeMap<PlayerId, u32>,
}
impl PendingTurnSkips {
    pub fn insert(&mut self, player: PlayerId) {
        self.add(player, 1);
    }
    pub fn add(&mut self, player: PlayerId, amount: u32) {
        if amount == 0 {
            return;
        }
        let count = self.counts.entry(player).or_default();
        *count = count.saturating_add(amount);
    }
    pub fn remove(&mut self, player: &PlayerId) -> bool {
        let Some(count) = self.counts.get_mut(player) else {
            return false;
        };
        *count -= 1;
        if *count == 0 {
            self.counts.remove(player);
        }
        true
    }
    pub fn contains(&self, player: &PlayerId) -> bool {
        self.counts.contains_key(player)
    }
    pub fn len(&self) -> usize {
        self.counts.len()
    }
    pub fn is_empty(&self) -> bool {
        self.counts.is_empty()
    }
    pub fn iter(&self) -> impl Iterator<Item = &PlayerId> {
        self.counts.keys()
    }
    pub fn pending(&self, player: PlayerId) -> u32 {
        self.counts.get(&player).copied().unwrap_or(0)
    }
    pub fn remove_all(&mut self, player: PlayerId) {
        self.counts.remove(&player);
    }
}
impl FromIterator<PlayerId> for PendingTurnSkips {
    fn from_iter<T: IntoIterator<Item = PlayerId>>(players: T) -> Self {
        let mut schedule = Self::default();
        for player in players {
            schedule.insert(player);
        }
        schedule
    }
}

// Tests expecting a plain completed entry must prove that no continuation or
// added program is being lost. This helper is absent from production APIs.
#[cfg(test)]
impl EntryCommitResult {
    pub(crate) fn assert_completed_without_additions(self) -> Option<EntersResult> {
        assert!(
            !self.pending,
            "fixture expected a completed entry, not a continuation"
        );
        assert!(
            self.programs.is_empty(),
            "fixture must finish its added replacement programs"
        );
        self.original.into_result()
    }
}

impl TurnStore {
    /// Future replacements belong to the shared game, not the lane that
    /// created them. Current-turn restrictions and control guards remain local.
    pub(crate) fn copy_global_scheduled_skips_from(&mut self, other: &Self) {
        self.skip_next_turn = other.skip_next_turn.clone();
        self.skipped_steps = other.skipped_steps.clone();
        self.pending_combat_phase_skips = other.pending_combat_phase_skips.clone();
        self.skip_all_combat_phases_next_turn = other.skip_all_combat_phases_next_turn.clone();
    }
}

impl GameState {
    /// Configure host bounds for static-effect discovery, including speculative
    /// queries and execution checkpoints. Exhaustion remains a typed failure;
    /// changing bounds invalidates snapshots checked with the previous bounds.
    /// Like token limits, these are host resources, not serialized game rules.
    pub fn set_static_effect_discovery_limits(
        &mut self,
        limits: crate::static_ability_processor::StaticEffectDiscoveryLimits,
    ) {
        self.runtime_cache.static_effect_discovery_limits = limits;
        self.mark_continuous_state_dirty();
    }

    pub(crate) fn static_effect_discovery_limits(&self)
        -> crate::static_ability_processor::StaticEffectDiscoveryLimits
    {
        self.runtime_cache.static_effect_discovery_limits
    }

    /// Set host computation limits. They are not serialized game rules and an
    /// exhausted operation reports incomplete execution without committing.
    pub fn set_token_creation_limits(
        &mut self,
        limits: crate::effects::tokens::TokenCreationLimits,
    ) {
        self.runtime_cache.token_creation_limits = limits;
    }
    pub(crate) fn token_creation_limits(&self) -> crate::effects::tokens::TokenCreationLimits {
        self.runtime_cache.token_creation_limits
    }
    pub(crate) fn bind_token_query_meter(
        &mut self,
        meter: crate::effects::tokens::resources::SharedTokenCreationMeter,
    ) {
        *self.runtime_cache.token_creation_meter.get_mut() = Some(meter);
    }
    pub(crate) fn record_token_resource_failure(&self, error: &crate::effects::ExecutionError) {
        if let Some(meter) = self.runtime_cache.token_creation_meter.borrow().as_ref() {
            crate::effects::tokens::resources::record_failure(meter, error);
        }
    }
    pub(crate) fn token_resource_failure(&self) -> Option<crate::effects::ExecutionError> {
        self.runtime_cache
            .token_creation_meter
            .borrow()
            .as_ref()
            .and_then(|meter| crate::effects::tokens::resources::failure(meter))
    }
    pub(crate) fn begin_token_resource_scope(
        &mut self,
    ) -> (
        bool,
        crate::effects::tokens::resources::SharedTokenCreationMeter,
    ) {
        if let Some(meter) = self.runtime_cache.token_creation_meter.get_mut().as_ref()
            && crate::effects::tokens::resources::meter_is_active(meter)
        {
            return (false, meter.clone());
        }
        let meter =
            crate::effects::tokens::resources::new_meter(self.runtime_cache.token_creation_limits);
        *self.runtime_cache.token_creation_meter.get_mut() = Some(meter.clone());
        (true, meter)
    }
    pub(crate) fn end_token_resource_scope(
        &mut self,
        root: bool,
        meter: &crate::effects::tokens::resources::SharedTokenCreationMeter,
    ) {
        if root {
            // Checkpoints can outlive this attempt. They share work while it is
            // active, but must open a fresh allowance when replayed later.
            crate::effects::tokens::resources::close_meter(meter);
            if self
                .runtime_cache
                .token_creation_meter
                .get_mut()
                .as_ref()
                .is_some_and(|active| std::sync::Arc::ptr_eq(active, meter))
            {
                *self.runtime_cache.token_creation_meter.get_mut() = None;
            }
        }
    }
    pub(crate) fn reserve_token_creation(
        &mut self,
        requested: u128,
    ) -> Result<(), crate::effects::ExecutionError> {
        let Some(meter) = self.runtime_cache.token_creation_meter.get_mut().as_ref() else {
            return Err(crate::effects::ExecutionError::InternalError(
                "token creation has no resource scope".into(),
            ));
        };
        crate::effects::tokens::resources::reserve_creation(
            meter,
            requested,
            self.object_store.objects.len(),
        )
    }
    pub(crate) fn commit_token_resource_slot(
        &mut self,
    ) -> Result<(), crate::effects::ExecutionError> {
        let Some(meter) = self.runtime_cache.token_creation_meter.get_mut().as_ref() else {
            return Err(crate::effects::ExecutionError::InternalError(
                "token insertion has no resource scope".into(),
            ));
        };
        crate::effects::tokens::resources::commit_materialization(
            meter,
            self.object_store.objects.len(),
        )
    }
    pub(crate) fn reserve_token_repetition_work(
        &self,
        count: usize,
    ) -> Result<(), crate::effects::ExecutionError> {
        let meter = self.runtime_cache.token_creation_meter.borrow();
        let Some(meter) = meter.as_ref() else {
            return Err(crate::effects::ExecutionError::InternalError(
                "token repetitions have no resource scope".into(),
            ));
        };
        crate::effects::tokens::resources::reserve_repetition_work(meter, count)
    }
}

/// `IRONSMITH_STATIC_MANA_SENSITIVITY=1`: answer from the static classifier
/// alone, for A/B measurements and bisecting a suspected stale derivation.
fn exact_mana_sensitivity_disabled() -> bool {
    static DISABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *DISABLED.get_or_init(|| std::env::var_os("IRONSMITH_STATIC_MANA_SENSITIVITY").is_some())
}
