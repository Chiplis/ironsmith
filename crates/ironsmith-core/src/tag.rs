//! Tagging primitives for cross-effect composition.
//!
//! Tags are dynamic keys used to pass references (objects, players, counts)
//! between effects during the same spell/ability resolution.

#[path = "tag/tag_walk.rs"]
mod tag_walk;

pub use ironsmith_tag_walk_derive::TagKeyWalk;
pub use tag_walk::{TagKeyWalk, tag_keys_of};

use std::borrow::Borrow;
use std::fmt;

/// Object bindings published by named action proposals and completions.
pub const NAMED_ACTION_PERFORMER_TAG: &str = "__named_action_source";
pub const NAMED_ACTION_PARTICIPANTS_TAG: &str = "__named_action_objects";
pub const NAMED_ACTION_CREATED_OBJECTS_TAG: &str = "__named_action_created_objects";
pub const PROPOSED_ACTION_OBJECTS_TAG: &str = "__proposed_action_objects";

/// Runtime tag for cards linked as "exiled with this source object".
pub const SOURCE_EXILED_TAG: &str = "__source_exiled__";
/// The top cards of a resolving ability’s linked face-down piles.
pub const EXILED_PILE_TOP_TAG: &str = "__exiled_pile_top__";
pub const YOUR_EXILED_PILE_TOP_TAG: &str = "__your_exiled_pile_top__";
/// Cards milled to pay an activation cost ("Mill a card: ... the milled
/// card", Charmed Pendant), exposed to the ability's effects.
pub const COST_MILLED_TAG: &str = "__cost_milled__";

/// Exact retained result of an instruction or cost that exiles its source.
/// A changed/prevented action retains its receipt-result/original incarnation;
/// permission consumers still require that object actually to be in exile.
/// Never widened to the source's other linked exile objects.
pub const SOURCE_EXILED_SELF_TAG: &str = "__source_exiled_self__";

/// Exact public-zone successor created by the original self-exile cost action.
/// Captured before replacement additions; prevention and hidden arrivals bind
/// an empty set. Stack admission must never repoint this completed receipt.
pub const SOURCE_COST_PUBLIC_ARRIVAL_TAG: &str = "__source_cost_public_arrival__";

/// Runtime tag for only the cards the current resolution exiled with its
/// source. Filter contexts widen [`SOURCE_EXILED_TAG`] to every linked card,
/// so "each other card exiled with ~" excludes the just-exiled card through
/// this resolution-scoped identity.
pub const SOURCE_EXILED_THIS_RESOLUTION_TAG: &str = "__source_exiled_this_resolution__";
/// The latest exact exile result, distinct from the accumulated linked pool.
pub const LAST_EXILED_RESULT_TAG: &str = "__last_exiled_result__";

/// Runtime tag for the permanents the source sacrificed to its devour ability
/// as it entered ("the number of Goblins it devoured", CR 702.82b). Evaluated
/// from the source's recorded devour snapshots rather than captured.
pub const SOURCE_DEVOURED_TAG: &str = "__source_devoured__";

/// Exact creature chosen by one completed Ring-temptation action. This is
/// event evidence, not a dynamically resolved current-bearer reference.
pub const RING_BEARER_CHOSEN_TAG: &str = "__ring_bearer_chosen__";

/// Runtime tag, recorded on a token when it is created, for the objects the
/// creating ability exiled to pay its cost, the ability's source included
/// ("all triggered abilities of the exiled cards", The Book of Vile
/// Darkness).
pub const COST_EXILED_TAG: &str = "__cost_exiled__";

/// Runtime tag for cards in exile that "you" (the filter context's player)
/// exiled: cards linked as exiled by a source that player controls, or that
/// its owner controlled when it left the battlefield ("cards you exiled").
/// Evaluated directly from the exile links rather than captured.
pub const EXILED_BY_YOU_TAG: &str = "__exiled_by_you__";

/// Runtime tag for cards linked as exiled with the filter's source whose
/// recorded exiler is "you", the filter context's player ("cards they exiled
/// with this enchantment", Shared Fate). A permission evaluated per
/// beneficiary therefore covers exactly the cards that player exiled.
/// Evaluated from the exile links and per-card exiler records, never captured.
pub const SOURCE_EXILED_BY_YOU_TAG: &str = "__source_exiled_by_you__";

/// [`SOURCE_EXILED_BY_YOU_TAG`] narrowed to cards exiled during the current
/// turn ("cards they exiled with this artifact this turn", Uba Mask).
pub const SOURCE_EXILED_BY_YOU_THIS_TURN_TAG: &str = "__source_exiled_by_you_this_turn__";

/// Runtime tag for the card on top of the filter context player's library
/// ("that card" after "as long as the top card of your library is ...").
/// Evaluated from the live library (CR 401.1), never captured.
pub const TOP_OF_YOUR_LIBRARY_TAG: &str = "__top_of_your_library__";

/// Runtime tag for the objects chosen in earlier rounds of the enclosing
/// repeated process ("can't choose a card already chosen for <this>"). The
/// process owns it: after each completed round it appends that round's choice
/// before the next round chooses (Forgotten Lore).
pub const PRIOR_PROCESS_CHOICES_TAG: &str = "__prior_process_choices__";

/// The exact new object created by a zone-change replacement before its
/// replacement follow-up effects execute.
pub const ZONE_REPLACEMENT_OBJECT_TAG: &str = "__zone_replacement_object__";
/// The card(s) an "Exile a card from your hand" activation cost exiled,
/// published by cost payment to the ability ("the card exiled this way").
pub const COST_EXILED_FROM_HAND_TAG: &str = "__cost_exiled_from_hand__";

/// Runtime tag for a card explicitly referenced later as "the exiled card".
pub const PRIOR_EXILED_CARD_TAG: &str = "__prior_exiled_card__";

/// Object set produced by reveal-hand effects in the current resolution.
///
/// Keeping this in the shared model lets compiler reference analysis and
/// runtime execution agree on the same typed result-set identity.
pub const REVEALED_THIS_WAY_TAG: &str = "__revealed_this_way__";

/// Objects actually sacrificed by the preceding instruction in this resolution.
pub const SACRIFICED_THIS_WAY_TAG: &str = "__this_way_sacrificed__";

/// The creatures that actually fought in the current resolution ("a creature
/// that fought this way", T'Pring, Never Parted). A fight that does not
/// happen (CR 701.14b) or an optional fight that is declined adds nothing.
pub const FOUGHT_THIS_WAY_TAG: &str = "__fought_this_way__";

/// Object set produced by a private look at a player's hand in the current
/// resolution ("look at target opponent's hand and exile those cards").
///
/// Distinct from [`REVEALED_THIS_WAY_TAG`]: a look shows the cards only to the
/// looking player, so this set is resolution-local bookkeeping and never marks
/// the cards publicly revealed.
pub const LOOKED_AT_HAND_TAG: &str = "__looked_at_hand__";

/// Snapshots of the spells cast this turn, gathered as the comparison set of
/// a same-name check ("a spell with the same name as a spell that was cast
/// this turn").
pub const SPELLS_CAST_THIS_TURN_TAG: &str = "__spells_cast_this_turn__";

/// Runtime tag for the resolving spell or ability's source object.
///
/// This gives object-relative player filters (for example, "this artifact's
/// owner") the same snapshot-backed representation as other tagged-object
/// references without inventing a separate player-filter primitive.
pub const SOURCE_OBJECT_TAG: &str = "__source_object__";

/// The actual pre-payment creature snapshot sacrificed for this source's
/// Emerge alternative cost. Imported only by that incarnation's ETB event.
/// A named optional additional cost's completed tap action. The name is
/// attributed source metadata, independent of the tapped permanent's status.
pub fn additional_cost_tap_receipt(keyword: &str) -> TagKey {
    TagKey::new(format!("__additional_cost_tap:{}",keyword.trim().to_lowercase()))
}

pub fn additional_cost_tap_instance(reference:&crate::OptionalCostRef,keyword:&str)->TagKey{
    TagKey::new(format!("__additional_cost_tap_instance:{}:{:?}",keyword.trim().to_lowercase(),reference.discriminator))
}
pub fn selected_additional_cost_tap(keyword:&str)->TagKey{
    TagKey::new(format!("__selected_additional_cost_tap:{}",keyword.trim().to_lowercase()))
}

pub const SOURCE_EMERGE_SACRIFICE_TAG: &str = "__source_emerge_sacrifice__";

/// A sacrifice cost's announced object set and its completed original action
/// are different references when a replacement changes the payment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SacrificeCostTag {
    Selected(usize),
    OriginalResult(usize),
}

impl SacrificeCostTag {
    pub fn parse(tag: &TagKey) -> Option<Self> {
        if let Some(ordinal) = tag.as_str().strip_prefix("sacrifice_cost_") {
            return ordinal.parse().ok().map(Self::Selected);
        }
        tag.as_str().strip_prefix("__original_sacrifice_cost_")?
            .parse().ok().map(Self::OriginalResult)
    }

    pub fn key(self) -> TagKey {
        match self {
            Self::Selected(ordinal) => TagKey::new(format!("sacrifice_cost_{ordinal}")),
            Self::OriginalResult(ordinal) => TagKey::new(format!("__original_sacrifice_cost_{ordinal}")),
        }
    }

    pub fn original_result_key(self) -> TagKey {
        match self { Self::Selected(ordinal) | Self::OriginalResult(ordinal) => Self::OriginalResult(ordinal).key() }
    }
}

/// Departure history of a tagged instruction's selected objects: each as it
/// last existed in the zone it left during that instruction (CR 608.2h).
/// "the exiled creature's power" (Yannik) reads this battlefield LKI rather
/// than the card now in exile.
pub const PRE_MOVE_HISTORY_TAG_PREFIX: &str = "__pre_move_history__";

pub fn pre_move_history_tag(tag: &TagKey) -> TagKey {
    TagKey::new(format!("{PRE_MOVE_HISTORY_TAG_PREFIX}{}", tag.as_str()))
}

pub fn pre_move_history_base_tag(tag: &TagKey) -> Option<TagKey> {
    tag.as_str()
        .strip_prefix(PRE_MOVE_HISTORY_TAG_PREFIX)
        .map(TagKey::new)
}

/// Runtime player tag for the opponent a resolving clash was performed with
/// (CR 701.30a). "Clash with an opponent. ... Otherwise, that player ..."
/// refers back to this player.
pub const CLASH_OPPONENT_TAG: &str = "__clash_opponent__";

/// Runtime tag for the object whose effect granted the resolving ability to
/// its source (CR 113.3, 613.1f): the Equipment or Aura in `Equipped creature
/// has "... Return Trusty Boomerang to its owner's hand."`. Captured when an
/// effect-granted ability is activated or triggers; absent for printed
/// abilities.
pub const GRANTING_SOURCE_TAG: &str = "__granting_source__";

/// Player targets captured when a delayed trigger is registered.
///
/// A delayed trigger may both wait for and later affect a player chosen by
/// the resolving spell or ability. The ordinary target list is local to that
/// resolution, so the delayed registration preserves those players under
/// this system tag.
pub const DELAYED_TARGET_PLAYERS_TAG: &str = "__delayed_target_players__";
/// The player chosen for "up to N target cards from a player's graveyard"
/// when no card was targeted; "that player" names them (Lodestone Bauble).
pub const TARGET_GRAVEYARD_PLAYER_TAG: &str = "__target_graveyard_player__";
/// The single player a permanent's own entering trigger targeted, exposed to
/// that permanent's linked leaves-the-battlefield trigger as "that player"
/// (CR 607.2a).
pub const LINKED_TRIGGER_PLAYER_TAG: &str = "__linked_trigger_player__";

/// The controller the triggering event names beyond its trigger player, such
/// as the controller of the spell or ability that caused a discard ("When a
/// spell or ability an opponent controls causes you to discard this card,
/// that player ..."). Populated from the event when a triggered ability
/// resolves.
pub const TRIGGERING_EVENT_CONTROLLER_TAG: &str = "__triggering_event_controller__";
pub const TRIGGERING_EVENT_CAUSE_CONTROLLER_TAG: &str = "__triggering_event_cause_controller__";
/// Every player dealt damage in the simultaneous damage batch that triggered
/// a grouped "deal damage to your opponents" ability ("each of those
/// opponents", "for each opponent dealt damage"). Collected as the batch's
/// matching damage events are coalesced into one triggered ability.
pub const DAMAGE_BATCH_PLAYERS_TAG: &str = "__damage_batch_players__";
/// The player who paid for part of a spell with assist (CR 702.132a), carried
/// by that spell's cast event so a cast trigger can name them ("if another
/// player spent mana to cast it, you and that player each draw a card").
pub const ASSISTING_PLAYERS_TAG: &str = "__assisting_players__";
/// The permanents a player controlled as they lost the game (CR 800.4a),
/// as last known information: "for each artifact and creature they
/// controlled" in a "when they lose the game" ability (Miss Highwater).
pub const LOST_PLAYER_CONTROLLED_PERMANENTS_TAG: &str = "__lost_player_controlled_permanents__";

/// The object selected by an authored "the chosen object" choice.
///
/// Resolution-local reference analysis may alias this key to a concrete
/// effect tag. When a later ability on the same source refers to the choice,
/// runtime filter contexts populate this canonical key from persistent source
/// memory instead.
pub const CHOSEN_OBJECTS_TAG: &str = "__chosen_objects__";

/// "both creatures" in a "<subject> blocks or becomes blocked by a creature"
/// trigger: the subject half of the pair. Lowering rebinds it to the source
/// or to the attached (equipped/enchanted) creature the trigger watches.
pub const BLOCK_PAIR_SUBJECT_TAG: &str = "__block_pair_subject__";

/// The attacking creature an attack cost is being charged for (CR 508.1d),
/// bound while that cost's dynamic amount is resolved.
pub const TAXED_ATTACKER_TAG: &str = "__taxed_attacker__";

/// One source snapshot per mana unit spent to cast the current spell.
pub const MANA_SOURCES_SPENT_TO_CAST_TAG: &str = "__mana_sources_spent_to_cast__";
/// The spell or ability whose transaction consumed one concrete mana unit.
pub const MANA_PAID_OBJECT_TAG: &str = "__mana_paid_object__";

/// The color shared by the most permanents on the battlefield.
///
/// This is a derived characteristic rather than a resolution-local result
/// set, so runtime filter contexts compute it on demand under this canonical
/// key instead of a tag written by an earlier effect.
pub const MOST_COMMON_PERMANENT_COLOR_TAG: &str = "most_common_permanent_color";

/// Runtime tag for the creature sacrificed to an exploit action.
pub const EXPLOITED_TAG: &str = "exploited";

/// Runtime tag for the object whose exploit action sacrificed another object.
pub const EXPLOITER_TAG: &str = "exploiter";

/// Runtime tag for cards seen by a surveil action this turn.
pub const SURVEILLED_THIS_TURN_TAG: &str = "__surveilled_this_turn__";

/// The permanent whose "hexproof from" is being checked. Targeting legality
/// populates it, so "hexproof from each of its colors" (Tam, Mindful
/// First-Year) is a filter sharing a color with this protected object.
pub const HEXPROOF_PROTECTED_OBJECT_TAG: &str = "__hexproof_protected_object__";

/// Runtime resolution tag for the cards the latest surveil kept on top of
/// its player's library ("for each card you put on top of your library").
pub const SURVEIL_KEPT_ON_TOP_TAG: &str = "__surveil_kept_on_top__";

/// Runtime resolution tag for the cards the latest surveil put into a
/// graveyard, as their new graveyard objects ("If you put a card ... into
/// your graveyard this way, put that card into your hand").
pub const SURVEIL_PUT_INTO_GRAVEYARD_TAG: &str = "__surveil_put_into_graveyard__";

/// Runtime action-event tag for the card put into a graveyard while
/// performing the manifest-dread keyword action.
pub const MANIFEST_DREAD_GRAVEYARD_TAG: &str = "__manifest_dread_graveyard__";

/// The two exact participants of a matched attachment transition. The
/// recipient is the permanent "that creature/permanent" in its body.
pub const TRIGGER_ATTACHMENT_TAG: &str = "__trigger_attachment__";
pub const TRIGGER_ATTACHMENT_RECIPIENT_TAG: &str = "__trigger_attachment_recipient__";

/// The complete set of attackers captured by a group attack trigger.
pub const ATTACKING_GROUP_TAG: &str = "__attacking_group__";

/// The complete set of sources captured by a one-or-more combat-damage
/// trigger.
///
/// This preserves the individual source controllers for follow-ups such as
/// "the controller of those creatures," even though the trigger itself is
/// coalesced into one simultaneous damage-batch event.
pub const COMBAT_DAMAGE_GROUP_TAG: &str = "__combat_damage_group__";

/// The complete set of objects captured by a one-or-more zone-change trigger.
///
/// The snapshots are the matched objects' last-known information, so aggregate
/// values in the triggered ability remain stable after those objects leave
/// their original zone.
pub const ZONE_CHANGE_GROUP_TAG: &str = "__zone_change_group__";
/// Matched objects in one simultaneous tap/untap instruction.
pub const TAP_STATE_GROUP_TAG: &str = "__tap_state_group__";
/// Exact participants of one matched simultaneous phasing transition.
pub const PHASING_GROUP_TAG: &str = "__phasing_group__";
/// Frozen actor and directly attacked player of one declared attack pair.
pub const ATTACK_DECLARATION_ACTOR_TAG: &str = "__attack_declaration_actor__";
pub const ATTACK_DECLARATION_DEFENDER_TAG: &str = "__attack_declaration_defender__";
/// Controller when the triggering completed damage was dealt, not the source's current controller.
pub const DAMAGE_SOURCE_CONTROLLER_TAG: &str = "__damage_source_controller__";
/// Live controllers attacking the event's frozen defender when an effect
/// constructs its filter context (CR 508.6), not the declaration's old actors.
pub const CURRENT_PLAYERS_ATTACKING_EVENT_DEFENDER_TAG: &str = "__current_players_attacking_event_defender__";

/// Players the resolving source creature attacked during its controller's
/// most recent combat ("an opponent at random that this creature didn't
/// attack during your last combat" — Territorial Hellkite). The runtime binds
/// the set from turn history when constructing a filter context.
pub const SOURCE_ATTACKED_DURING_YOUR_LAST_COMBAT_TAG: &str =
    "__source_attacked_during_your_last_combat__";
/// The players directly attacked by the matched group of a "whenever one or
/// more <creatures> attack one or more players" trigger ("you and those
/// players each draw a card", Zurzoth). Runtime filter contexts derive it
/// from the triggering declaration and the trigger's attacking-group tag.
pub const ATTACKING_GROUP_DEFENDERS_TAG: &str = "__attacking_group_defenders__";

/// The players a source chose ("As this enters, choose two players", Sower of
/// Discord). Runtime filter contexts populate this system tag from the
/// source's recorded player choices, so "one of the chosen players" is
/// `PlayerFilter::TaggedPlayer` of this key.
pub const SOURCE_CHOSEN_PLAYERS_TAG: &str = "__source_chosen_players__";

/// The player who currently holds the initiative designation.
///
/// Runtime filter contexts populate this system tag from game state so typed
/// player references can follow the designation as it changes hands.
pub const INITIATIVE_HOLDER_TAG: &str = "__initiative_holder__";

/// Snapshots processed before the current object in an ordered iteration.
pub const PREVIOUS_ITERATED_OBJECTS_TAG: &str = "__previous_iterated_objects__";

/// Modified creatures controlled by the caster when the current spell was cast.
///
/// This preserves the cast-time set for effects whose value is defined by
/// "modified creatures you controlled as you cast this spell", rather than
/// accidentally recounting the battlefield when the spell resolves.
pub const CAST_MODIFIED_CREATURES_TAG: &str = "__cast_modified_creatures__";

/// Objects controlled by the caster when the current spell was cast.
///
/// This preserves the cast-time set for aggregate values such as "the
/// greatest power among creatures you controlled as you cast this spell".
pub const CAST_CONTROLLED_OBJECTS_TAG: &str = "__cast_controlled_objects__";

/// The card-global reference keys the compiler and runtime agree on by name.
/// A parse binds each of them once, in the document's symbol scope.
pub const WELL_KNOWN_TAGS: &[&str] = &[
    SOURCE_EXILED_TAG,
    SOURCE_EXILED_SELF_TAG,
    EXILED_PILE_TOP_TAG,
    YOUR_EXILED_PILE_TOP_TAG,
    SOURCE_EXILED_THIS_RESOLUTION_TAG,
    LAST_EXILED_RESULT_TAG,
    EXILED_BY_YOU_TAG,
    SOURCE_EXILED_BY_YOU_TAG,
    SOURCE_EXILED_BY_YOU_THIS_TURN_TAG,
    ZONE_REPLACEMENT_OBJECT_TAG,
    PRIOR_EXILED_CARD_TAG,
    REVEALED_THIS_WAY_TAG,
    SACRIFICED_THIS_WAY_TAG,
    FOUGHT_THIS_WAY_TAG,
    LOOKED_AT_HAND_TAG,
    SOURCE_OBJECT_TAG,
    DELAYED_TARGET_PLAYERS_TAG,
    CHOSEN_OBJECTS_TAG,
    MANA_SOURCES_SPENT_TO_CAST_TAG,
    MANA_PAID_OBJECT_TAG,
    MOST_COMMON_PERMANENT_COLOR_TAG,
    EXPLOITED_TAG,
    EXPLOITER_TAG,
    SURVEILLED_THIS_TURN_TAG,
    SURVEIL_KEPT_ON_TOP_TAG,
    SURVEIL_PUT_INTO_GRAVEYARD_TAG,
    HEXPROOF_PROTECTED_OBJECT_TAG,
    MANIFEST_DREAD_GRAVEYARD_TAG,
    ATTACKING_GROUP_TAG,
    COMBAT_DAMAGE_GROUP_TAG,
    ZONE_CHANGE_GROUP_TAG,
    TAP_STATE_GROUP_TAG,
    PHASING_GROUP_TAG,
    TRIGGER_ATTACHMENT_TAG,
    ATTACK_DECLARATION_ACTOR_TAG,
    ATTACK_DECLARATION_DEFENDER_TAG,
    DAMAGE_SOURCE_CONTROLLER_TAG,
    CURRENT_PLAYERS_ATTACKING_EVENT_DEFENDER_TAG,
    SOURCE_ATTACKED_DURING_YOUR_LAST_COMBAT_TAG,
    ATTACKING_GROUP_DEFENDERS_TAG,
    INITIATIVE_HOLDER_TAG,
    PREVIOUS_ITERATED_OBJECTS_TAG,
    CAST_MODIFIED_CREATURES_TAG,
    CAST_CONTROLLED_OBJECTS_TAG,
    SOURCE_COST_PUBLIC_ARRIVAL_TAG,
    SOURCE_EMERGE_SACRIFICE_TAG,
];

/// Dynamic tag key used by the tagging system.
///
/// Using an owned key instead of `&'static str` enables tags built at runtime
/// while keeping convenient string-based APIs.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct TagKey(String);

impl TagKey {
    /// Create a new tag key from any string-like value.
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// Return the tag key as a string slice.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl AsRef<str> for TagKey {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl fmt::Debug for TagKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("TagKey").field(&self.0).finish()
    }
}

impl fmt::Display for TagKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Borrow<str> for TagKey {
    fn borrow(&self) -> &str {
        self.as_str()
    }
}

impl From<&str> for TagKey {
    fn from(value: &str) -> Self {
        Self::new(value.to_string())
    }
}

impl From<String> for TagKey {
    fn from(value: String) -> Self {
        Self::new(value)
    }
}

impl From<&String> for TagKey {
    fn from(value: &String) -> Self {
        Self::new(value.clone())
    }
}

/// Binding for actual sacrifices paid for one typed optional cost. Selected
/// objects and unrelated mandatory/additional costs never populate this key.
pub fn optional_cost_sacrifice_receipt(reference: &crate::cost_model::OptionalCostRef) -> TagKey {
    TagKey::new(format!("__optional_cost_sacrifice:{:?}:{:?}", reference.kind, reference.discriminator))
}

/// Resolve to the last source-linked exiled incarnation when mana is produced.
pub const LAST_SOURCE_EXILED_AT_PRODUCTION_TAG: &str = "__last_source_exiled_at_production__";

/// Immutable object operand of an active object iteration. Distinct from
/// ordinary `it`, which a child instruction may rebind.
pub const CURRENT_ITERATED_OBJECT_TAG: &str = "__current_iterated_object__";

/// Immutable actual destination and departure packet of a completed planeswalk.
/// These are event receipts, not current command-zone state queries.
pub const PLANESWALK_DESTINATION_TAG: &str = "__planeswalk_destination__";
pub const PLANESWALK_ORIGINS_TAG: &str = "__planeswalk_origins__";

/// Who minted a tag key, read from the key's interchange spelling. The
/// spelling is owned here; renderers and analyses match on [`TagKind`]
/// instead of testing name prefixes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TagOrigin {
    /// `<role>` or `<role>_<detail>`: a role-named binding ("created_0").
    Plain,
    /// `__sentence_helper_<purpose>_l<line>_s<start>_e<end>`.
    SentenceHelper,
    /// `__original_<role>_<ordinal>`: the completed original cost action.
    Original,
    /// Any other `__`-prefixed runtime or compiler-internal key.
    Internal,
}

/// The role word a tag key opens with (after its origin prefix).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TagRole {
    AbilityControllerTargetChoice,
    Airbent,
    Amassed,
    AnimatedCreature,
    AttachmentTarget,
    ConsultMatch,
    ConsultMatched,
    ControllerConsultMatched,
    Copied,
    Countered,
    Counters,
    Created,
    Damaged,
    Destroyed,
    Died,
    Discard,
    DiscardCost,
    Discarded,
    DiscardedManaLadder,
    EachPlayerConsultMatched,
    Exile,
    ExileCost,
    Exiled,
    ExiledAggregate,
    ExiledUpTo,
    Goaded,
    Milled,
    Moved,
    ParticipantChoice,
    Phased,
    PileProgramLeftPile,
    PlayerNumberChoice,
    PlayerNumberGuess,
    PlayerOptionChoice,
    Prevented,
    Pumped,
    Retargeted,
    Returned,
    Revealed,
    Sacrifice,
    SacrificeCost,
    Sacrificed,
    Shuffled,
    Source,
    TapCost,
    Tapped,
    TappedGroup,
    Targeted,
    TurnedFaceDown,
    UnattachCost,
    Untapped,
    /// No role this vocabulary names.
    Other,
}

/// Role words, as spelled in keys. A role whose word extends another's by
/// whole `_`-separated words narrows it (see [`TagRole::within`]).
const TAG_ROLE_WORDS: &[(TagRole, &str)] = &[
    (TagRole::AbilityControllerTargetChoice, "ability_controller_target_choice"),
    (TagRole::Airbent, "airbent"),
    (TagRole::Amassed, "amassed"),
    (TagRole::AnimatedCreature, "animated_creature"),
    (TagRole::AttachmentTarget, "attachment_target"),
    (TagRole::ConsultMatch, "consult_match"),
    (TagRole::ConsultMatched, "consult_matched"),
    (TagRole::ControllerConsultMatched, "controller_consult_matched"),
    (TagRole::Copied, "copied"),
    (TagRole::Countered, "countered"),
    (TagRole::Counters, "counters"),
    (TagRole::Created, "created"),
    (TagRole::Damaged, "damaged"),
    (TagRole::Destroyed, "destroyed"),
    (TagRole::Died, "died"),
    (TagRole::Discard, "discard"),
    (TagRole::DiscardCost, "discard_cost"),
    (TagRole::Discarded, "discarded"),
    (TagRole::DiscardedManaLadder, "discarded_mana_ladder"),
    (TagRole::EachPlayerConsultMatched, "each_player_consult_matched"),
    (TagRole::Exile, "exile"),
    (TagRole::ExileCost, "exile_cost"),
    (TagRole::Exiled, "exiled"),
    (TagRole::ExiledAggregate, "exiled_aggregate"),
    (TagRole::ExiledUpTo, "exiled_up_to"),
    (TagRole::Goaded, "goaded"),
    (TagRole::Milled, "milled"),
    (TagRole::Moved, "moved"),
    (TagRole::ParticipantChoice, "participant_choice"),
    (TagRole::Phased, "phased"),
    (TagRole::PileProgramLeftPile, "pile_program_left_pile"),
    (TagRole::PlayerNumberChoice, "player_number_choice__"),
    (TagRole::PlayerNumberGuess, "player_number_guess__"),
    (TagRole::PlayerOptionChoice, "player_option_choice__"),
    (TagRole::Prevented, "prevented"),
    (TagRole::Pumped, "pumped"),
    (TagRole::Retargeted, "retargeted"),
    (TagRole::Returned, "returned"),
    (TagRole::Revealed, "revealed"),
    (TagRole::Sacrifice, "sacrifice"),
    (TagRole::SacrificeCost, "sacrifice_cost"),
    (TagRole::Sacrificed, "sacrificed"),
    (TagRole::Shuffled, "shuffled"),
    (TagRole::Source, "source"),
    (TagRole::TapCost, "tap_cost"),
    (TagRole::Tapped, "tapped"),
    (TagRole::TappedGroup, "tapped_group"),
    (TagRole::Targeted, "targeted"),
    (TagRole::TurnedFaceDown, "turned_face_down"),
    (TagRole::UnattachCost, "unattach_cost"),
    (TagRole::Untapped, "untapped"),
];

impl TagRole {
    fn word(self) -> &'static str {
        TAG_ROLE_WORDS
            .iter()
            .find(|(role, _)| *role == self)
            .map(|(_, word)| *word)
            .unwrap_or("")
    }

    /// Whether this role is `base` or narrows it by further words
    /// (`SacrificeCost` is within `Sacrifice`, `TappedGroup` within `Tapped`).
    pub fn within(self, base: TagRole) -> bool {
        if self == base {
            return true;
        }
        if self == TagRole::Other || base == TagRole::Other {
            return false;
        }
        let (word, base_word) = (self.word(), base.word());
        word.len() > base_word.len()
            && word.as_bytes()[base_word.len()] == b'_'
            && word.as_bytes()[..base_word.len()] == *base_word.as_bytes()
    }
}

/// Typed reading of a [`TagKey`]: its origin, its role, and whatever follows
/// the role word (an ordinal, a source span, a chosen option's name).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TagKind<'a> {
    pub origin: TagOrigin,
    pub role: TagRole,
    /// The key's text after the role word and its separator; empty when the
    /// key is the bare role word.
    pub detail: &'a str,
    /// Whether a separator followed the role word.
    separated: bool,
}

impl<'a> TagKind<'a> {
    fn read(name: &'a str) -> Self {
        let (origin, rest) = if let Some(rest) = name.strip_prefix("__sentence_helper_") {
            (TagOrigin::SentenceHelper, rest)
        } else if let Some(rest) = name.strip_prefix("__original_") {
            (TagOrigin::Original, rest)
        } else if let Some(rest) = name.strip_prefix("__") {
            (TagOrigin::Internal, rest)
        } else {
            (TagOrigin::Plain, name)
        };
        let mut found: Option<(TagRole, &'static str, bool)> = None;
        for (role, word) in TAG_ROLE_WORDS {
            let Some(after) = rest.strip_prefix(word) else {
                continue;
            };
            let separated = after.starts_with('_') || after.starts_with(':');
            if !(after.is_empty() || separated) {
                continue;
            }
            if found.is_none_or(|(_, best, _)| word.len() > best.len()) {
                found = Some((*role, word, separated));
            }
        }
        match found {
            Some((role, word, separated)) => Self {
                origin,
                role,
                detail: &rest[word.len() + usize::from(separated)..],
                separated,
            },
            None => Self { origin, role: TagRole::Other, detail: rest, separated: false },
        }
    }

    /// A key of any origin whose role is `role` or narrows it.
    pub fn has_role(&self, role: TagRole) -> bool {
        self.role.within(role)
    }

    /// A key that binds the card a consult stopped on, whoever consulted.
    pub fn is_consult_match(&self) -> bool {
        self.role.within(TagRole::ConsultMatch)
            || matches!(
                self.role,
                TagRole::ConsultMatched
                    | TagRole::EachPlayerConsultMatched
                    | TagRole::ControllerConsultMatched
            )
    }

    /// A key that binds a declared target, or the new target a retargeting
    /// instruction chose.
    pub fn binds_target(&self) -> bool {
        self.role.within(TagRole::Targeted) || self.role == TagRole::Retargeted
    }

    /// A plain role-named key: `<role>` alone or with any continuation.
    pub fn is_named(&self, role: TagRole) -> bool {
        self.origin == TagOrigin::Plain && self.role.within(role)
    }

    /// A plain role-named key carrying a continuation: `<role>_<detail>`
    /// ("created_0", "sacrifice_cost_2").
    pub fn is_result_of(&self, role: TagRole) -> bool {
        self.origin == TagOrigin::Plain
            && self.role.within(role)
            && (self.separated || self.role != role)
    }

    /// A sentence-helper key whose purpose is `role` or narrows it.
    pub fn is_helper_for(&self, role: TagRole) -> bool {
        self.origin == TagOrigin::SentenceHelper && self.role.within(role)
    }

    /// An internal (`__`-prefixed, non-helper) key carrying a continuation
    /// after `role` ("__source_exiled__", "__player_option_choice__:war").
    pub fn is_internal_of(&self, role: TagRole) -> bool {
        self.origin == TagOrigin::Internal
            && self.role.within(role)
            && (self.separated || self.role != role)
    }

    /// The completed original action of a cost: `__original_<role>_<n>`.
    pub fn is_original_of(&self, role: TagRole) -> bool {
        self.origin == TagOrigin::Original
            && self.role.within(role)
            && (self.separated || self.role != role)
    }

    /// The numeric ordinal that follows the role word ("3" of
    /// "__sentence_helper_exiled_aggregate_3"), when the continuation is
    /// exactly one.
    pub fn ordinal(&self) -> Option<u64> {
        (self.separated && self.detail.bytes().all(|byte| byte.is_ascii_digit()))
            .then(|| self.detail.parse().ok())
            .flatten()
    }

    /// Whether the key is compiler- or runtime-internal rather than a plain
    /// role-named binding.
    pub fn is_internal(&self) -> bool {
        self.origin != TagOrigin::Plain
    }

    /// The continuation after `role` on a plain key ("0" of "moved_0").
    pub fn result_detail(&self, role: TagRole) -> Option<&'a str> {
        (self.origin == TagOrigin::Plain && self.role == role && self.separated)
            .then_some(self.detail)
    }

    /// The continuation after `role` on a sentence-helper key (its source
    /// span, "l0_s3_e9").
    pub fn helper_detail(&self, role: TagRole) -> Option<&'a str> {
        (self.origin == TagOrigin::SentenceHelper && self.role == role && self.separated)
            .then_some(self.detail)
    }

    /// The continuation after `role` on an internal key (the option of
    /// "__player_option_choice__:war").
    pub fn internal_detail(&self, role: TagRole) -> Option<&'a str> {
        (self.origin == TagOrigin::Internal && self.role == role && self.separated)
            .then_some(self.detail)
    }
}

impl TagKey {
    /// The typed reading of this key (see [`TagKind`]).
    pub fn kind(&self) -> TagKind<'_> {
        TagKind::read(self.as_str())
    }
}
