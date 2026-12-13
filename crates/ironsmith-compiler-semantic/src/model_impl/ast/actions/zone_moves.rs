//! The zonemoves actions of `SubjectVerbActionAst`.

use super::*;
use ironsmith_compiler_ast::TagRef;

#[derive(Clone, PartialEq, TagKeyWalk)]
pub enum ZoneMoveActionAst {
    ReturnSourceTransformedFromExile,
    ReturnSourceWithHasteAndExileDeadline,
    ExchangeSourceWithHandAura,
    ExileWhenSourceLeaves {
        target: TargetAst,
    },
    SacrificeSourceWhenLeaves {
        target: TargetAst,
    },
    ExileInsteadOfGraveyardThisTurn,
    /// Put the chosen/iterated objects onto the battlefield under a resolved
    /// controller. Inside a `ForEachTagged`, `TargetAst::Tagged(crate::tag::CompilerReferenceTag::It.as_str())` lowers
    /// to `ChooseSpec::Iterated`; otherwise the tagged collection is used.
    /// Lowers to `Effect::put_onto_battlefield`.
    PutOntoBattlefield {
        described_face_down: bool,
        no_turn_up_permission: bool,
        exile_cast_permission: Option<ironsmith_core::DescribedFaceDownCastPermission>,
        target: TargetAst,
        tapped: bool,
        controller: ReturnControllerAst,
        cloak: bool,
        /// Manifest rather than put face up (CR 701.40a): each card enters
        /// face down as a 2/2 creature. Exclusive with `cloak`.
        manifest: bool,
        shuffle_before: bool,
    },
    MayMoveToZone {
        target: TargetAst,
        zone: Zone,
    },
    ReturnToBattlefield {
        target: TargetAst,
        result_tag: Option<TagRef>,
        target_reference_surface: Option<ironsmith_core::SearchResultReferenceSurface>,
        from_graveyard_or_exile: bool,
        tapped: bool,
        transformed: bool,
        converted: bool,
        controller: ReturnControllerAst,
        count_value: Option<Value>,
        as_aura: Option<ReturnAsAuraAst>,
        top_only: bool,
        /// "return ... as a non-Aura enchantment" (Takklemaggot): the
        /// returned object enters without the Aura subtype.
        as_non_aura: bool,
        /// "If a land enters this way, it enters tapped" (Silver Surfer):
        /// each returned object matching this filter enters tapped.
        tapped_if: Option<ObjectFilter>,
        /// "with the noted number and kind of counters on it" (Tawnos's
        /// Coffin): the counters a `NoteCounters` instruction recorded under
        /// this tag are part of the returned object's entry.
        noted_counters: Option<TagRef>,
    },
    ReturnAllToBattlefield {
        filter: ObjectFilter,
        tapped: bool,
        face_down: bool,
        controller: ReturnControllerAst,
        verb_surface: ironsmith_core::MoveToZoneVerbSurface,
        /// "Only creatures can be enchanted this way": what a returned Aura
        /// may choose to enchant (CR 303.4f).
        aura_attachment_filter: Option<ObjectFilter>,
    },
    ExileUntilSourceLeaves {
        target: TargetAst,
        duration: ironsmith_core::ExileUntilDuration,
        /// A separately declared permanent whose departure ends the exile
        /// duration. `None` means the ability source is the watcher.
        leave_watcher: Option<TargetAst>,
        face_down: bool,
        all: bool,
        explicit_return_surface: bool,
    },
    MoveToZone {
        entry_grants: Vec<GrantedAbilityAst>,
        entry_type_changes: Option<ironsmith_core::effect::BattlefieldEntryTypeChanges>,
        entry_counters: Vec<ironsmith_core::BattlefieldEntryCounterSpec>,
        retained_reference_tags: Vec<TagRef>,
        target: TargetAst,
        /// The target is selected from the first matching object in its ordered source zone.
        source_top_only: bool,
        zone: Zone,
        /// Captured disjoint groups moved by this same instruction.
        tagged_destinations: Vec<(TagRef, Zone)>,
        to_top: bool,
        library_order: Option<LibraryBottomOrderAst>,
        library_order_chooser: PlayerAst,
        verb_surface: ironsmith_core::MoveToZoneVerbSurface,
        target_plural_surface: bool,
        target_reference_surface: Option<ironsmith_core::SearchResultReferenceSurface>,
        destination_player_surface: Option<PlayerAst>,
        destination_player_reference_surface:
            Option<ironsmith_core::DestinationPlayerReferenceSurface>,
        exiled_with_source_surface: Option<ironsmith_core::ExiledWithSourceMoveSurface>,
        battlefield_controller: ReturnControllerAst,
        battlefield_tapped: bool,
        battlefield_attacking: bool,
        battlefield_attack_target_player_or_planeswalker_controlled_by: Option<PlayerAst>,
        /// "tapped and attacking that opponent" (Kaalia of the Vast): the
        /// entering creature attacks the named player itself, never one of
        /// their planeswalkers or battles (CR 508.4).
        battlefield_attack_player_only: bool,
        /// "onto the battlefield blocking that creature" (Aetherplasm): the
        /// attacker the entering creature blocks (CR 509.4).
        battlefield_blocking: Option<TargetAst>,
        battlefield_face_down: bool,
        battlefield_transformed: bool,
        attached_to: Option<TargetAst>,
        all: bool,
        /// The acting player was carried in from an enclosing clause ("you
        /// may reveal it and put it into your hand"), not authored as this
        /// put's own subject. It still names the actor; only the explicit
        /// actor surface is absent.
        actor_carried: bool,
    },
    SearchLibrary {
        filter: ObjectFilter,
        /// Zones searched by the authored search action. Ordinary library
        /// searches contain only `Library`; multi-zone searches retain every
        /// authored origin so lowering does not collapse them back to one
        /// library when another modifier (such as battlefield entry counters)
        /// selects this AST shape.
        search_zones: Vec<Zone>,
        destination: Zone,
        chooser: PlayerAst,
        player: PlayerAst,
        search_mode: crate::effect::SearchSelectionMode,
        reveal: bool,
        reveal_reference_surface: Option<crate::effect::SearchResultReferenceSurface>,
        shuffle: bool,
        count: ChoiceCount,
        count_value: Option<Value>,
        library_position_from_top: Option<Value>,
        result_reference_surface: crate::effect::SearchResultReferenceSurface,
        search_top_in_any_order_surface: bool,
        tapped: bool,
        enters_with_counters: Vec<ironsmith_core::BattlefieldEntryCounterSpec>,
        /// Whether the put clause hands the found card to the searcher ("… and
        /// put it onto the battlefield under your control"). Without it the card
        /// enters under the SEARCHED player's control, which is only correct
        /// when you searched your own library.
        enters_under_your_control: bool,
        /// An explicit other player named by the put clause ("… onto the
        /// battlefield tapped under target player's control").
        enters_under_player: Option<PlayerAst>,
    },
    SearchLibrarySlotsToHand {
        slots: Vec<SearchLibrarySlotAst>,
        destination: Zone,
        reveal: bool,
        progress_tag: TagRef,
        /// Found cards put onto the battlefield enter tapped.
        tapped: bool,
    },
    Destroy {
        target: TargetAst,
        no_regeneration: bool,
        creature_destroyed_this_way_surface: bool,
        /// "The creature can't be regenerated." (Mephitic Ooze): the
        /// no-regeneration rider names the object by a definite noun.
        definite_noun_rider_surface: bool,
        /// "destroy target Knight and it can't be regenerated" (Knight of the
        /// Mists): the rider is coordinated into the destroy clause.
        coordinated_rider_surface: bool,
    },
    DestroyAll {
        filter: ObjectFilter,
        no_regeneration: bool,
        creature_destroyed_this_way_surface: bool,
    },
    DestroyAllOfChosenColor {
        filter: ObjectFilter,
        no_regeneration: bool,
        creature_destroyed_this_way_surface: bool,
    },
    DestroyAllAttachedTo {
        filter: ObjectFilter,
        target: TargetAst,
    },
    ExileAllAttachedTo {
        filter: ObjectFilter,
        target: TargetAst,
        face_down: bool,
    },
    Exile {
        target: TargetAst,
        face_down: bool,
        shuffle_face_down_pile: bool,
        /// Give the source permanent's current controller continuing look permission.
        source_controller_may_look: bool,
        /// The target is selected from the first matching object in its ordered source zone.
        source_top_only: bool,
        /// The target is selected from the last (bottom) matching object in
        /// its ordered source zone ("the bottom card of target player's
        /// graveyard", Phyrexian Furnace).
        source_bottom_only: bool,
        /// Preserve an authored plural reference even when the linked target
        /// specification itself is represented by a singular tagged handle.
        target_plural_surface: bool,
    },
    ExileAll {
        filter: ObjectFilter,
        face_down: bool,
    },
    ReturnToHand {
        target: TargetAst,
        random: bool,
        destination_player_surface: Option<PlayerAst>,
        exiled_with_source_surface: Option<ironsmith_core::ExiledWithSourceMoveSurface>,
        set_quantifier_surface: Option<ironsmith_core::SetQuantifierSurface>,
        set_reference_surface: Option<String>,
    },
    ReturnAllToHand {
        filter: ObjectFilter,
        destination_player_surface: Option<PlayerAst>,
        exiled_with_source_surface: Option<ironsmith_core::ExiledWithSourceMoveSurface>,
    },
    ReturnAllToHandOfChosenColor {
        filter: ObjectFilter,
    },
    Discard {
        count: Value,
        random: bool,
        any_number: bool,
        filter: Option<ObjectFilter>,
        tag: Option<TagRef>,
    },
    DiscardHand,
    PlayFromGraveyardUntilEot,
    Sacrifice {
        filter: ObjectFilter,
        count: u32,
        target: Option<TargetAst>,
        /// The object phrase selected one member of a referenced collection
        /// ("one of them") rather than referring to a known singleton ("it").
        one_of_referenced_set: bool,
    },
    SacrificeAll {
        filter: ObjectFilter,
    },
}
