pub use ironsmith_compiler_ast::TagRef;
use ironsmith_compiler_ast::symbols::{Cardinality, ObjectDomain, ReferenceRole};
pub use ironsmith_core::TagKey;
pub use ironsmith_core::tag::{TagKeyWalk, tag_keys_of};

/// Compiler-only alias for the current object returned by an earlier
/// instruction. Unlike an affected-object metric, this follows the explicit
/// result-object contract of that return into its destination zone.
pub const RETURNED_THIS_WAY_QUANTITY_TAG: &str = "__returned_this_way_quantity__";

/// Compiler-only live characteristic reference to a prior tap instruction,
/// or to an imported tap-cost object when no local tap supersedes it.
pub const PRIOR_TAPPED_OBJECT_QUANTITY_TAG: &str = "__prior_tapped_object_quantity__";

const SENTENCE_HELPER_ROOT: &str = "__sentence_helper_";

pub fn sentence_helper_tag(purpose: &str, line: usize, start: usize, end: usize) -> TagRef {
    declared({
        TagKey::new(format!(
            "{SENTENCE_HELPER_ROOT}{purpose}_l{line}_s{start}_e{end}"
        ))
    })
}

pub fn is_sentence_helper_tag(tag: &TagKey, purpose: &str) -> bool {
    let Some(rest) = tag.as_str().strip_prefix(SENTENCE_HELPER_ROOT) else {
        return false;
    };
    let Some(rest) = rest.strip_prefix(purpose) else {
        return false;
    };
    let Some(rest) = rest.strip_prefix("_l") else {
        return false;
    };
    let Some((line, rest)) = rest.split_once("_s") else {
        return false;
    };
    let Some((start, end)) = rest.split_once("_e") else {
        return false;
    };
    line.parse::<usize>().is_ok() && start.parse::<usize>().is_ok() && end.parse::<usize>().is_ok()
}

pub fn generated_result_tag(purpose: &str, ordinal: u32) -> TagRef {
    declared({
        if matches!(purpose, "exiled" | "looked" | "chosen" | "revealed") {
            sentence_helper_tag(purpose, 0, 0, ordinal as usize).into()
        } else {
            TagKey::new(format!("{purpose}_{ordinal}"))
        }
    })
}

/// Compiler-owned roles for objects selected while paying a cost.
///
/// The runtime key spelling is an interchange detail centralized here; grammar
/// and resolution carry the role and ordinal instead of assembling prefixes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CompilerCostObjectTag {
    Tap,
    Untap,
    Discard,
    Sacrifice,
    Unattach,
    Exile,
    ReturnToHand,
    Blight,
}

/// Mints a key outside the `CompilerReferenceTag` vocabulary and declares it in
/// the active reference scope. Prefer a vocabulary tag's `bind()`.
pub fn declared_key(key: impl Into<TagKey>) -> TagRef {
    declared(key.into())
}

/// A key the grammar mints for an object it will refer back to: declared in
/// the active reference scope (see `ironsmith_compiler_ast::reference_ledger`).
fn declared(key: TagKey) -> TagRef {
    ironsmith_compiler_ast::reference_ledger::note_minted(
        key,
        ReferenceRole::Affected,
        ObjectDomain::Object,
        Cardinality::Any,
    )
}

impl CompilerCostObjectTag {
    const fn stem(self) -> &'static str {
        match self {
            Self::Tap => "tap_cost",
            Self::Untap => "untap_cost",
            Self::Discard => "discard_cost",
            Self::Sacrifice => "sacrifice_cost",
            Self::Unattach => "unattach_cost",
            Self::Exile => "exile_cost",
            Self::ReturnToHand => "return_cost",
            Self::Blight => "blight_cost",
        }
    }

    pub fn key(self, ordinal: usize) -> TagRef {
        if self == Self::Sacrifice {
            return declared(ironsmith_core::tag::SacrificeCostTag::Selected(ordinal).key());
        }
        declared(TagKey::new(format!("{}_{ordinal}", self.stem())))
    }

    pub fn matches(self, tag: &TagKey) -> bool {
        let stem = self.stem();
        tag.as_str()
            .strip_prefix(stem)
            .and_then(|suffix| suffix.strip_prefix('_'))
            .is_some_and(|ordinal| ordinal.parse::<usize>().is_ok())
    }
}

/// Typed relationships used to derive one compiler binding from another.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CompilerDerivedTag {
    DelegatedSubset,
    ExiledCollection,
    CorrelatedSource,
    CorrelatedResult,
    OpposingTarget,
}

impl CompilerDerivedTag {
    const fn serialized_suffix(self) -> &'static str {
        match self {
            Self::DelegatedSubset => "__delegated_subset",
            Self::ExiledCollection => "__exiled_collection",
            Self::CorrelatedSource => "_correlated_source",
            Self::CorrelatedResult => "_correlated_result",
            Self::OpposingTarget => "_opposing_target",
        }
    }

    pub fn key(self, source: &TagKey) -> TagRef {
        declared(TagKey::new(format!(
            "{}{}",
            source.as_str(),
            self.serialized_suffix()
        )))
    }
}

/// Generated bindings whose identity is an authored member or replacement
/// ordinal rather than a free-form name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CompilerIndexedTag {
    LinkedFanoutPrimary,
    LinkedFanoutPrimaryAffected,
    LinkedFanoutGroup,
    DrawReplacementAll,
    DrawReplacementMatch,
    WaterbendCost,
    ExiledAggregate,
}

impl CompilerIndexedTag {
    const fn stem(self) -> &'static str {
        match self {
            Self::LinkedFanoutPrimary => "linked_fanout_primary",
            Self::LinkedFanoutPrimaryAffected => "linked_fanout_primary_affected",
            Self::LinkedFanoutGroup => "linked_fanout_group",
            Self::DrawReplacementAll => "draw_replacement_all",
            Self::DrawReplacementMatch => "draw_replacement_match",
            Self::WaterbendCost => "waterbend_cost",
            Self::ExiledAggregate => "__sentence_helper_exiled_aggregate",
        }
    }

    pub fn key(self, ordinal: impl std::fmt::Display) -> TagRef {
        declared(TagKey::new(format!("{}_{ordinal}", self.stem())))
    }

    pub fn key_in_scope(self, scope: impl std::fmt::Display) -> TagRef {
        declared(match self {
            Self::DrawReplacementAll => TagKey::new(format!("draw_replacement_{scope}_all")),
            Self::DrawReplacementMatch => TagKey::new(format!("draw_replacement_{scope}_match")),
            _ => (self.key(scope)).into(),
        })
    }
}

/// Compiler-level semantic classes for generated collection bindings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CompilerTagClass {
    RevealedCollection,
    SearchedCollection,
    ExiledCollection,
    SentenceHelperExiledCollection,
    SentenceHelperConsultMatch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CompilerProvenanceTag {
    ParticipantChoice { line: usize, start: usize },
}

impl CompilerProvenanceTag {
    pub fn key(self) -> TagRef {
        declared({
            match self {
                Self::ParticipantChoice { line, start } => {
                    TagKey::new(format!("participant_choice_l{line}_s{start}"))
                }
            }
        })
    }
}

impl CompilerTagClass {
    pub fn contains(self, tag: &TagKey) -> bool {
        let value = tag.as_str();
        match self {
            Self::RevealedCollection => {
                value.starts_with("revealed")
                    || value.starts_with("__sentence_helper_revealed")
                    || value == CompilerReferenceTag::RevealedThisWay.as_str()
            }
            Self::SearchedCollection => value.starts_with("searched"),
            Self::ExiledCollection => {
                value.starts_with("exiled_")
                    || Self::SentenceHelperExiledCollection.contains(tag)
                    || value == CompilerReferenceTag::SourceExiled.as_str()
            }
            Self::SentenceHelperExiledCollection => value.starts_with("__sentence_helper_exiled"),
            Self::SentenceHelperConsultMatch => {
                value.starts_with("__sentence_helper_consult_match")
            }
        }
    }
}

/// Stable compiler-owned identities for recurring semantic bindings.
///
/// Grammar and reference resolution use these variants instead of inventing
/// string keys at individual recognition sites. Conversion to the runtime's
/// dynamic [`TagKey`] is confined to this explicit materialization boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CompilerReferenceTag {
    AdditionalCostObject,
    ThisWaySacrificed,
    PriorExiledCard,
    ExiledThisWay,
    MilledThisWay,
    RevealedThisWay,
    LookedAtHand,
    LookedAtCards,
    SourceObject,
    Exploited,
    Exploiter,
    ManifestDreadGraveyard,
    ManaPaidObject,
    AttackingGroup,
    ZoneChangeGroup,
    InitiativeHolder,
    PreviousIteratedObjects,
    CastModifiedCreatures,
    CastControlledObjects,
    Triggering,
    Enchanted,
    Equipped,
    /// The land a Fortification source is attached to (CR 301.6).
    Fortified,
    DivvySource,
    DivvyChosen,
    DivvyPile,
    LastRevealed,
    Sacrificed0,
    Targeted0,
    Targeted1,
    Keep,
    Damaged0,
    Damaged,
    TriggeringSource,
    TriggeringPermanentSpell,
    SearchLibrarySlotsProgress,
    PublicRevealed,
    ChosenObjects,
    SacrificeCost0,
    TapCost0,
    ModularTriggeringObject,
    ExaltedAttacker,
    DiscardedThisWay,
    DiscardedCost,
    ConvokedThisSpell,
    ChosenForEachPlayer,
    RevealedLibrary,
    It,
    DelegatedLibraryChooser,
    ChosenName,
    NotedCardName,
    Chosen,
    VotedWithYou,
    VotedAgainstYou,
    SearchedOutsideGame,
    SearchedMultiZone,
    Searched,
    SameNameReference,
    SaddledItThisTurn,
    CrewedItThisTurn,
    RevealUntilLandRevealed,
    RevealUntilLandMatched,
    ReturnedControlLoss,
    Rest,
    PhaseOutSelection,
    OutsideGameOrExileSelected,
    OathRevealed,
    OathCreature,
    MultiZoneSearchChosen,
    LivingWeaponCreated,
    JunkExiledCard,
    JointDiscardOrSacrifice,
    IterativeLibraryExiled,
    IterativeLibraryCurrent,
    HideawayLooked,
    HideawayExiled,
    GraftEnteredCreature,
    ForMirrodinCreated,
    ExchangePlayerOne,
    ExchangePlayerTwo,
    /// Players designated "friend" by "choose friend or foe".
    Friends,
    /// Players designated "foe" by "choose friend or foe".
    Foes,
    ExchangeCreaturesOne,
    ExchangeCreaturesTwo,
    EachPlayerShuffled,
    EachPlayerQualifyingShuffled,
    EachPlayerConsultRevealed,
    EachPlayerConsultMatched,
    ControllerConsultRevealed,
    ControllerConsultMatched,
    DivvyOpponent,
    DemonstrateOpponent,
    Blocking,
    Blocked,
    ChosenDiscardingOpponent,
    ChosenCounteredExileSpell,
    BeheldCost0,
    BeheldChosenType,
    GiftedPlayer,
    LinkedTriggerPlayer,
    /// The opponent a resolving clash was performed with (CR 701.30a).
    ClashOpponent,
    /// The object whose effect granted the ability being compiled: the
    /// Equipment or Aura its own name refers to inside a quoted grant
    /// (`Equipped creature has "... Return Trusty Boomerang ..."`).
    GrantingSource,
    WhereXCommanderManaValue,
    SourceExiled,
    ExiledPileTop,
    YourExiledPileTop,
    /// The permanents this source devoured as it entered ("the number of
    /// Goblins it devoured"); evaluated from the source's devour record.
    SourceDevoured,
    /// "the discarded card": the card the latest discard produced, or, with
    /// no discard in this ability, the card whose discard triggered it.
    DiscardedCardReference,
    /// "from among those cards": the collection the previous clause named,
    /// or, with none, the cards whose event triggered this ability.
    ThoseCardsReference,
    /// Cards in exile that the source's controller exiled ("cards you
    /// exiled"), whatever source did the exiling.
    ExiledByYou,
    /// The card on top of the source controller's library.
    TopOfYourLibrary,
    /// Objects chosen in earlier rounds of the enclosing repeated process.
    PriorProcessChoices,
    MillProbe,
    EachPlayerRevealedThisWay,
    EachGraveyardChosen,
    DrawnRevealedCard,
    DelayedOwnedExiledChoice,
    CostExiledTop,
    /// The card exiled from hand to pay an activation cost.
    CostExiledFromHand,
    CopiedStackObject,
    ChosenHandSpellToCast,
    ChosenCastFromGraveyard,
    ChosenCastFromAmong,
    AbilityControllerTargetChoice,
    OpponentTargetChoice,
    VoteWinners,
    VotedObjects,
    TokenDynamicThatCard,
    ConditionCollectionChoice,
    DamagedThisWay,
    ReturnedSourceExiled,
    TwistYourCreatures,
    TwistOpponentCreatures,
    PluralAntecedentCards,
    TappedThisWayGroup,
    OtherAttacker,
    /// Parse-time alias for the object antecedent that the latest object
    /// producer superseded. A definite description whose noun cannot name the
    /// newest result ("create a token and exile that card") reads it.
    PriorObjectAntecedent,
    /// Parse-time alias for the object antecedent current where a "where X
    /// is that creature's power" value was defined, so a later sentence that
    /// reuses X ("draw X cards") reads the same object.
    WhereXObjectAntecedent,
    /// Parse-time marker for "<objects> tapped this way": bound to the
    /// objects a preceding "tap all ..." actually tapped.
    TappedThisWay,
    /// Runtime record of the objects a "tap all ..." actually tapped.
    TappedThisWayResult,
    /// Parse-time marker alias: the newest object antecedent is a card the
    /// latest instruction moved out of a graveyard, hand, or library. Such a
    /// card has no controller, so "that creature's controller" skips it.
    OffBattlefieldCardAntecedent,
    /// Parse-time marker alias: the newest object antecedent is the result of
    /// returning the prior object antecedent itself to the battlefield
    /// ("exile target creature ... return that card"). A demonstrative that
    /// repeats the original noun ("that creature's toughness") still names
    /// the object as it last existed before it left (CR 608.2h).
    ReturnedObjectAntecedent,
    /// Parse-time alias group: one entry per token-creation member of the
    /// latest coordinated creation ("create a Cat, a Bird, and an Ox"), so a
    /// plural "those tokens" can name every member's result.
    CoordinatedCreatedResult,
    JobSelectCreated,
    SourceExiledSelf,
    SourceEmergeSacrifice,
    /// The cards a surveil kept on top of its player's library (runtime
    /// `SURVEIL_KEPT_ON_TOP_TAG`): "for each card you put on top of your library".
    SurveilKeptOnTop,
    /// Compiler-only typed duration references; bound before lowering.
    DurationReferencedCreature,
    DurationReferencedArtifact,
    DurationReferencedPermanent,
    CurrentIteratedObject,
}

impl CompilerReferenceTag {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AdditionalCostObject => "__additional_cost_object__",
            Self::ThisWaySacrificed => ironsmith_core::tag::SACRIFICED_THIS_WAY_TAG,
            Self::PriorExiledCard => "__prior_exiled_card__",
            Self::ExiledThisWay => "__exiled_this_way__",
            Self::MilledThisWay => "__milled_this_way__",
            Self::RevealedThisWay => "__revealed_this_way__",
            Self::LookedAtHand => "__looked_at_hand__",
            Self::LookedAtCards => "__looked_at_cards__",
            Self::SourceObject => "__source_object__",
            Self::SourceEmergeSacrifice => ironsmith_core::tag::SOURCE_EMERGE_SACRIFICE_TAG,
            Self::Exploited => "exploited",
            Self::Exploiter => "exploiter",
            Self::ManifestDreadGraveyard => "__manifest_dread_graveyard__",
            Self::ManaPaidObject => "__mana_paid_object__",
            Self::AttackingGroup => "__attacking_group__",
            Self::ZoneChangeGroup => "__zone_change_group__",
            Self::InitiativeHolder => "__initiative_holder__",
            Self::PreviousIteratedObjects => "__previous_iterated_objects__",
            Self::CurrentIteratedObject => ironsmith_core::tag::CURRENT_ITERATED_OBJECT_TAG,
            Self::CastModifiedCreatures => "__cast_modified_creatures__",
            Self::CastControlledObjects => "__cast_controlled_objects__",
            Self::Triggering => "triggering",
            Self::Enchanted => "enchanted",
            Self::Equipped => "equipped",
            Self::Fortified => "fortified",
            Self::DivvySource => "divvy_source",
            Self::DivvyChosen => "divvy_chosen",
            Self::DivvyPile => "divvy_pile",
            Self::LastRevealed => "__last_revealed__",
            Self::Sacrificed0 => "sacrificed_0",
            Self::Targeted0 => "targeted_0",
            Self::Targeted1 => "targeted_1",
            Self::Keep => "keep",
            Self::Damaged0 => "damaged_0",
            Self::Damaged => "damaged",
            Self::TriggeringSource => "triggering_source",
            Self::TriggeringPermanentSpell => "triggering_permanent_spell",
            Self::SearchLibrarySlotsProgress => "search_library_slots_progress",
            Self::PublicRevealed => "__public_revealed",
            Self::ChosenObjects => "__chosen_objects__",
            Self::SacrificeCost0 => "sacrifice_cost_0",
            Self::TapCost0 => "tap_cost_0",
            Self::ModularTriggeringObject => "modular_triggering_object",
            Self::ExaltedAttacker => "exalted_attacker",
            Self::DiscardedThisWay => "discarded_this_way",
            Self::DiscardedCost => "discarded_cost",
            Self::ConvokedThisSpell => "convoked_this_spell",
            Self::ChosenForEachPlayer => "chosen_for_each_player",
            Self::RevealedLibrary => "__revealed_library__",
            Self::It => "__it__",
            Self::DelegatedLibraryChooser => "__delegated_library_chooser__",
            Self::ChosenName => "__chosen_name__",
            Self::NotedCardName => "__noted_card_name__",
            Self::Chosen => "chosen",
            Self::VotedWithYou => "voted_with_you",
            Self::VotedAgainstYou => "voted_against_you",
            Self::SearchedOutsideGame => "searched_outside_game",
            Self::SearchedMultiZone => "searched_multi_zone",
            Self::Searched => "searched",
            Self::SameNameReference => "same_name_reference",
            Self::SaddledItThisTurn => "saddled_it_this_turn",
            Self::CrewedItThisTurn => "crewed_it_this_turn",
            Self::RevealUntilLandRevealed => "reveal_until_land_revealed",
            Self::RevealUntilLandMatched => "reveal_until_land_matched",
            Self::ReturnedControlLoss => "returned_control_loss",
            Self::Rest => "rest",
            Self::PhaseOutSelection => "phase_out_selection",
            Self::OutsideGameOrExileSelected => "outside_game_or_exile_selected",
            Self::OathRevealed => "oath_revealed",
            Self::OathCreature => "oath_creature",
            Self::MultiZoneSearchChosen => "multi_zone_search_chosen",
            Self::LivingWeaponCreated => "living_weapon_created",
            Self::JobSelectCreated => "job_select_created",
            Self::JunkExiledCard => "junk_exiled_card",
            Self::JointDiscardOrSacrifice => "joint_discard_or_sacrifice",
            Self::IterativeLibraryExiled => "iterative_library_exiled",
            Self::IterativeLibraryCurrent => "iterative_library_current",
            Self::HideawayLooked => "hideaway_looked",
            Self::HideawayExiled => "hideaway_exiled",
            Self::GraftEnteredCreature => "graft_entered_creature",
            Self::ForMirrodinCreated => "for_mirrodin_created",
            Self::ExchangePlayerOne => "exchange_player_one",
            Self::ExchangePlayerTwo => "exchange_player_two",
            Self::Friends => "friends",
            Self::Foes => "foes",
            Self::ExchangeCreaturesOne => "exchange_creatures_one",
            Self::ExchangeCreaturesTwo => "exchange_creatures_two",
            Self::EachPlayerShuffled => "each_player_shuffled",
            Self::EachPlayerQualifyingShuffled => "each_player_qualifying_shuffled",
            Self::EachPlayerConsultRevealed => "each_player_consult_revealed",
            Self::EachPlayerConsultMatched => "each_player_consult_matched",
            Self::ControllerConsultRevealed => "controller_consult_revealed",
            Self::ControllerConsultMatched => "controller_consult_matched",
            Self::DivvyOpponent => "divvy_opponent",
            Self::DemonstrateOpponent => "demonstrate_opponent",
            Self::Blocking => "blocking",
            Self::Blocked => "blocked",
            Self::ChosenDiscardingOpponent => "chosen_discarding_opponent",
            Self::ChosenCounteredExileSpell => "chosen_countered_exile_spell",
            Self::BeheldCost0 => "beheld_cost_0",
            Self::BeheldChosenType => "beheld_chosen_type",
            Self::GiftedPlayer => "gifted_player",
            Self::LinkedTriggerPlayer => ironsmith_core::LINKED_TRIGGER_PLAYER_TAG,
            Self::ClashOpponent => ironsmith_core::CLASH_OPPONENT_TAG,
            Self::GrantingSource => ironsmith_core::GRANTING_SOURCE_TAG,
            Self::WhereXCommanderManaValue => "__where_x_commander_mana_value",
            Self::ExiledPileTop => ironsmith_core::tag::EXILED_PILE_TOP_TAG,
            Self::YourExiledPileTop => ironsmith_core::tag::YOUR_EXILED_PILE_TOP_TAG,
            Self::SourceExiled => "__source_exiled__",
            Self::SourceExiledSelf => ironsmith_core::tag::SOURCE_EXILED_SELF_TAG,
            Self::DurationReferencedCreature => "__duration_reference_creature__",
            Self::DurationReferencedArtifact => "__duration_reference_artifact__",
            Self::DurationReferencedPermanent => "__duration_reference_permanent__",
            Self::SourceDevoured => "__source_devoured__",
            Self::DiscardedCardReference => "__discarded_card__",
            Self::ThoseCardsReference => "__those_cards__",
            Self::ExiledByYou => "__exiled_by_you__",
            Self::TopOfYourLibrary => ironsmith_core::tag::TOP_OF_YOUR_LIBRARY_TAG,
            Self::PriorProcessChoices => ironsmith_core::tag::PRIOR_PROCESS_CHOICES_TAG,
            Self::MillProbe => "__mill_probe__",
            Self::EachPlayerRevealedThisWay => "__each_player_revealed_this_way",
            Self::EachGraveyardChosen => "__each_graveyard_chosen",
            Self::DrawnRevealedCard => "__drawn_revealed_card__",
            Self::DelayedOwnedExiledChoice => "__delayed_owned_exiled_choice",
            Self::CostExiledTop => "__cost_exiled_top__",
            Self::CostExiledFromHand => ironsmith_core::tag::COST_EXILED_FROM_HAND_TAG,
            Self::CopiedStackObject => "__copied_stack_object__",
            Self::ChosenHandSpellToCast => "__chosen_hand_spell_to_cast",
            Self::ChosenCastFromGraveyard => "__chosen_cast_from_graveyard",
            Self::ChosenCastFromAmong => "__chosen_cast_from_among",
            Self::AbilityControllerTargetChoice => "__ability_controller_target_choice_0",
            Self::OpponentTargetChoice => "__opponent_target_choice_1",
            Self::VoteWinners => "__vote_winners__",
            Self::VotedObjects => "__voted_objects__",
            Self::TokenDynamicThatCard => "__token_dynamic_that_card",
            Self::ConditionCollectionChoice => "__condition_collection_choice",
            Self::DamagedThisWay => "damaged_0",
            Self::ReturnedSourceExiled => "source_exiled_returned",
            Self::TwistYourCreatures => "__twist_your_creatures__",
            Self::TwistOpponentCreatures => "__twist_opponent_creatures__",
            Self::PluralAntecedentCards => "plural_antecedent_cards",
            Self::TappedThisWayGroup => "tapped_this_way_group",
            Self::OtherAttacker => "other_attacker",
            Self::PriorObjectAntecedent => "__prior_object_antecedent__",
            Self::WhereXObjectAntecedent => "__where_x_object_antecedent__",
            Self::TappedThisWay => "__tapped_this_way__",
            Self::TappedThisWayResult => "__tapped_this_way_result__",
            Self::OffBattlefieldCardAntecedent => "__off_battlefield_card_antecedent__",
            Self::ReturnedObjectAntecedent => "__returned_object_antecedent__",
            Self::CoordinatedCreatedResult => "__coordinated_created_result__",
            Self::SurveilKeptOnTop => "__surveil_kept_on_top__",
        }
    }

    pub fn key(self) -> TagKey {
        TagKey::new(self.as_str())
    }

    pub fn matches(self, tag: &TagKey) -> bool {
        tag.as_str() == self.as_str()
    }

    /// The symbol role and domain this reference tag stands for.
    pub fn symbol_role(self) -> (ReferenceRole, ObjectDomain) {
        use ObjectDomain as D;
        use ReferenceRole as R;
        match self {
            Self::Triggering
            | Self::TriggeringSource
            | Self::TriggeringPermanentSpell
            | Self::ModularTriggeringObject => (R::Triggering, D::Object),
            Self::Targeted0 | Self::Targeted1 | Self::AbilityControllerTargetChoice => {
                (R::Target, D::Object)
            }
            Self::Chosen
            | Self::ChosenObjects
            | Self::DivvyChosen
            | Self::DivvyPile
            | Self::MultiZoneSearchChosen
            | Self::ChosenHandSpellToCast
            | Self::ChosenCastFromGraveyard
            | Self::ChosenCastFromAmong
            | Self::ChosenCounteredExileSpell
            | Self::EachGraveyardChosen
            | Self::DelayedOwnedExiledChoice
            | Self::PhaseOutSelection
            | Self::OutsideGameOrExileSelected
            | Self::BeheldChosenType => (R::Chosen, D::Object),
            Self::ChosenName | Self::NotedCardName | Self::WhereXCommanderManaValue => (R::Chosen, D::Value),
            Self::ChosenForEachPlayer
            | Self::ChosenDiscardingOpponent
            | Self::DivvyOpponent
            | Self::DemonstrateOpponent
            | Self::GiftedPlayer
            | Self::LinkedTriggerPlayer
            | Self::ClashOpponent
            | Self::InitiativeHolder
            | Self::DelegatedLibraryChooser
            | Self::VotedWithYou
            | Self::VotedAgainstYou
            | Self::ExchangePlayerOne
            | Self::ExchangePlayerTwo
            | Self::Friends
            | Self::Foes => (R::Chosen, D::Player),
            Self::Sacrificed0
            | Self::SourceDevoured
            | Self::ThisWaySacrificed
            | Self::SacrificeCost0
            | Self::JointDiscardOrSacrifice => (R::Sacrificed, D::Object),
            Self::DiscardedThisWay | Self::DiscardedCost | Self::DiscardedCardReference => {
                (R::Discarded, D::Card)
            }
            Self::RevealedThisWay
            | Self::LastRevealed
            | Self::PublicRevealed
            | Self::RevealedLibrary
            | Self::OathRevealed
            | Self::RevealUntilLandRevealed
            | Self::RevealUntilLandMatched
            | Self::EachPlayerRevealedThisWay
            | Self::EachPlayerConsultRevealed
            | Self::EachPlayerConsultMatched
            | Self::ControllerConsultRevealed
            | Self::ControllerConsultMatched
            | Self::DrawnRevealedCard
            | Self::HideawayLooked
            | Self::LookedAtHand
            | Self::LookedAtCards => (R::Revealed, D::Card),
            Self::Searched
            | Self::SearchedOutsideGame
            | Self::SearchedMultiZone
            | Self::SearchLibrarySlotsProgress => (R::Searched, D::Card),
            Self::PriorExiledCard
            | Self::ExiledThisWay
            | Self::ExiledPileTop
            | Self::YourExiledPileTop
            | Self::SourceExiled
            | Self::SourceExiledSelf
            | Self::ExiledByYou
            | Self::HideawayExiled
            | Self::JunkExiledCard
            | Self::IterativeLibraryExiled
            | Self::CostExiledTop
            | Self::CostExiledFromHand
            | Self::ManifestDreadGraveyard => (R::Exiled, D::Card),
            Self::LivingWeaponCreated | Self::ForMirrodinCreated | Self::JobSelectCreated => {
                (R::Created, D::Object)
            }
            Self::CopiedStackObject => (R::Copied, D::Spell),
            Self::PreviousIteratedObjects | Self::IterativeLibraryCurrent | Self::CurrentIteratedObject => {
                (R::Iteration, D::Object)
            }
            Self::ManaPaidObject
            | Self::TapCost0
            | Self::ConvokedThisSpell
            | Self::AdditionalCostObject
            | Self::SourceEmergeSacrifice
            | Self::BeheldCost0 => (R::CostPaid, D::Object),
            Self::SourceObject => (R::Source, D::Object),
            Self::MilledThisWay | Self::SurveilKeptOnTop => (R::Affected, D::Card),
            _ => (R::Affected, D::Object),
        }
    }

    /// Mint this tag's key and declare the symbol it stands for in the
    /// enclosing reference scope (see `ironsmith_compiler_ast::reference_ledger`).
    pub fn bind(self) -> TagRef {
        let key = self.key();
        let (role, domain) = self.symbol_role();
        ironsmith_compiler_ast::reference_ledger::note_minted(key, role, domain, Cardinality::Any)
    }
}
