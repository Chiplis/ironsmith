//! Explicit structural contracts for the executable effect vocabulary.
//!
//! This table is shared by compiler and runtime payloads. Unknown callbacks
//! must not silently claim that they are safe activated mana abilities.
//! Effect kinds retain their names across artifact compatibility adapters.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibraryMovementPolicy {
    /// A primitive whose own operation cannot move cards across a library boundary.
    Leaf,
    /// Owned programs run later, not during the current instruction.
    Deferred,
    /// An operation whose authored semantics include library movement.
    Moves,
    /// Requires payload-aware origin tracking or immediate child traversal.
    Inspect,
    /// No semantic declaration exists; conservatively disqualify mana handling.
    Unknown,
}

/// A closed, typed dispatch key. The static wire names are used only by
/// artifact serialization and registry validation.
pub trait RegisteredEffect {
    fn effect_kind(&self) -> EffectKind;
}

macro_rules! contracts {
    ($($kind:ident $(<$($param:ident),+>)? => $policy:ident),* $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum EffectKind {
            $($kind,)*
            Native,
        }

        impl EffectKind {
            pub const fn library_movement(self) -> LibraryMovementPolicy {
                match self {
                    $(Self::$kind => LibraryMovementPolicy::$policy,)*
                    Self::Native => LibraryMovementPolicy::Unknown,
                }
            }

            pub const fn wire_name(self) -> &'static str {
                match self {
                    $(Self::$kind => stringify!($kind),)*
                    Self::Native => "Native",
                }
            }

            #[cfg(test)]
            fn from_wire_name(name: &str) -> Option<Self> {
                match name {
                    $(stringify!($kind) => Some(Self::$kind),)*
                    _ => None,
                }
            }
        }

        $(contracts!(@bind $kind $(<$($param),+>)?);)*
    };
    (@bind $kind:ident <Runtime>) => {};
    (@bind $kind:ident $(<$($param:ident),+>)?) => {
        impl $(<$($param),+>)? RegisteredEffect for crate::effect::$kind $(<$($param),+>)? {
            fn effect_kind(&self) -> EffectKind { EffectKind::$kind }
        }
    };
}

// <Runtime> marks types supplied by an adapter instead of the shared model.
contracts! {
    ActivateAbilityWithoutCostsEffect => Moves,
    ActivateManaAbilityOfEachLandEffect => Moves,
    AdaptEffect => Leaf,
    AddColorlessManaEffect<Runtime> => Leaf,
    AddManaEffect => Leaf,
    AddManaEqualToManaCostEffect => Leaf,
    AddManaFromCommanderColorIdentityEffect => Leaf,
    AddManaLostThisWayEffect => Leaf,
    AddManaOfAnyColorEffect => Leaf,
    AddManaOfAnyOneColorEffect => Leaf,
    AddManaOfChosenColorEffect => Leaf,
    AddManaOfColorsAmongEffect => Leaf,
    AddManaOfImprintedColorsEffect => Leaf,
    AddManaOfLandProducedTypesEffect => Leaf,
    AddManaOfNotedTypeEffect => Leaf,
    AddOneManaOfAnyColorAmongEffect => Leaf,
    AddScaledManaEffect => Leaf,
    AdditionalLandPlaysEffect => Leaf,
    AdditionalPhasesEffect => Leaf,
    AdditionalStepsEffect => Leaf,
    AmassEffect => Leaf,
    AmplifyEffect => Leaf,
    ApplyContinuousEffect<Target, Modification, RuntimeModification, Condition, SourceType> => Deferred,
    ApplyDesignation<Runtime> => Leaf,
    ApplyReplacementEffect<Runtime> => Deferred,
    AscendEffect => Leaf,
    AssignNoCombatDamageEffect => Leaf,
    AttachObjectsEffect => Leaf,
    AttachToEffect => Leaf,
    AuraSwapEffect => Leaf,
    BackupEffect<A> => Deferred,
    BecomeBasicLandTypeChoiceEffect => Leaf,
    BecomeBlockedEffect => Leaf,
    BecomeColorChoiceEffect => Leaf,
    BecomeCreatureTypeChoiceEffect => Leaf,
    BecomeForetoldEffect => Leaf,
    BecomeMonarchEffect => Leaf,
    BecomePlottedEffect => Leaf,
    BecomeSaddledUntilEotEffect => Leaf,
    BeholdEffect => Leaf,
    BidLifeEffect<E> => Inspect,
    BindXValueEffect<E> => Inspect,
    BlockAttackerOfChoiceEffect => Leaf,
    BolsterEffect => Leaf,
    CantEffect => Leaf,
    CardDefinitionScopeEffect<Runtime> => Inspect,
    CascadeEffect<Runtime> => Moves,
    CastEncodedCardCopyEffect<Runtime> => Leaf,
    CastFaceDownUsingActivationManaEffect => Leaf,
    CastSourceEffect => Inspect,
    CastStoredCardCopyEffect<Runtime> => Leaf,
    CastTaggedEffect<C> => Inspect,
    ChangeTextEffect<Runtime> => Leaf,
    ChooseCardNameEffect => Leaf,
    ChooseCardTypeEffect => Leaf,
    ChooseColorEffect => Leaf,
    ChooseCreatureTypeEffect => Leaf,
    ChooseFriendsOrFoesEffect => Leaf,
    ChooseLandTypeEffect => Leaf,
    ChooseModeEffect<E> => Inspect,
    ChooseNamedOptionEffect => Leaf,
    ChooseNewTargetsEffect => Leaf,
    ChooseNumberAtRandomEffect => Leaf,
    ChooseNumberEffect => Leaf,
    ChooseObjectsEffect => Inspect,
    ChoosePlayerEffect => Leaf,
    ChoosePlayerOptionEffect => Leaf,
    ChooseSpellCastHistoryEffect => Leaf,
    CipherEffect => Leaf,
    ClashEffect => Leaf,
    ClearDamageEffect<Runtime> => Leaf,
    ClearGoadEffect => Leaf,
    ClearSuspectedEffect => Leaf,
    CoinFlipLifeStakesEffect => Leaf,
    CollectEvidenceEffect => Leaf,
    CollectManaPaymentsEffect<E> => Inspect,
    CompletePlayerDungeon<Runtime> => Leaf,
    ConditionalEffect<E> => Inspect,
    ConniveEffect => Moves,
    ConspireCostEffect => Leaf,
    ConsultTopOfLibraryEffect => Inspect,
    ControlCombatChoicesThisTurnEffect => Leaf,
    ControlPlayerEffect => Leaf,
    ControlVotesThisTurnEffect => Leaf,
    ConvertEffect => Leaf,
    CopyFromDefinitionEffect<Runtime> => Deferred,
    CopySpellEffect => Leaf,
    CopySpellForEachTargetEffect => Leaf,
    CounterAbilityEffect<Runtime> => Inspect,
    CounterEffect => Leaf,
    CounterPlacement<Runtime> => Leaf,
    CounterRemoval<Runtime> => Leaf,
    CounterRemovalCost<Runtime> => Leaf,
    CreateCardsEffect<Runtime> => Moves,
    CreateEmblemEffect<E> => Deferred,
    CreateLinkedFaceTokenEffect => Deferred,
    CreateTokenCopyEffect<A> => Deferred,
    CreateTokenEffect<D> => Deferred,
    CrewCostEffect => Leaf,
    CumulativeUpkeepEffect<E> => Inspect,
    DamageBatch<Runtime> => Leaf,
    DealDamageBySourcesEffect => Leaf,
    DealDamageEachEffect => Leaf,
    DealDamageEffect => Leaf,
    DealDamageToRecipientsEffect => Leaf,
    DealDistributedDamageEffect => Leaf,
    DeclareBlockersByRandomPilesThisTurnEffect => Leaf,
    DestroyEffect => Leaf,
    DestroyNoRegenerationEffect => Leaf,
    DetainEffect => Leaf,
    DevourEffect => Leaf,
    DirectionalAdjacentPlayerControlEffect => Leaf,
    DiscardEffect => Leaf,
    DiscardHandEffect => Leaf,
    DiscoverEffect => Moves,
    DoubleCountersEffect => Leaf,
    DoubleManaPoolEffect => Leaf,
    DrawCardsEffect => Moves,
    DrawForEachTaggedMatchingEffect => Moves,
    DrawTheGameEffect => Leaf,
    EachPlayerSacrificesEffect<Runtime> => Leaf,
    EachPlayerScryEffect => Leaf,
    EarthbendEffect => Leaf,
    EmitGiftGivenEffect => Leaf,
    EmitKeywordActionEffect => Leaf,
    EmpowerJaceEffect => Leaf,
    EmptyManaPoolEffect => Leaf,
    EndCombatPhaseEffect => Leaf,
    EndTurnEffect => Leaf,
    EnergyCountersEffect => Leaf,
    EnterAttackingEffect<Runtime> => Leaf,
    EpicSpellCopyEffect<Runtime> => Leaf,
    EvolveEffect => Leaf,
    ExchangeBlocksEffect => Leaf,
    ExchangeControlEffect => Leaf,
    ExchangeLifeTotalsEffect => Leaf,
    ExchangeTextBoxesEffect => Leaf,
    ExchangeValuesEffect => Leaf,
    ExchangeZonesEffect => Inspect,
    ExecuteWithSourceEffect<E> => Inspect,
    ExertCostEffect => Leaf,
    ExileEffect => Inspect,
    ExileInsteadOfGraveyardEffect => Leaf,
    ExileTaggedWhenSourceLeavesEffect => Leaf,
    ExileThenGrantPlayEffect<Runtime> => Inspect,
    ExileTopOfLibraryEffect => Moves,
    ExileUntilEffect => Inspect,
    ExileUntilMatchCastEffect<Runtime> => Moves,
    ExileUntilMatchEffect<Runtime> => Moves,
    ExileUntilMatchGrantPlayEffect<Runtime> => Moves,
    ExperienceCountersEffect => Leaf,
    ExploreEffect => Moves,
    ExtraTurnAfterNextTurnEffect => Leaf,
    ExtraTurnEffect => Leaf,
    FatesealEffect => Leaf,
    FightEffect => Leaf,
    FirstResolutionEachTurnEffect<E> => Inspect,
    FlipCoinEffect => Leaf,
    FlipEffect => Leaf,
    ForEachAnnouncedTargetSlotEffect<E> => Inspect,
    ForEachControllerOfTaggedEffect<E> => Inspect,
    ForEachCounterKindPutOrRemoveEffect => Leaf,
    ForEachObject<E> => Inspect,
    ForEachObjectCorrelatedResultEffect<E> => Inspect,
    ForEachTaggedEffect<E> => Inspect,
    ForEachTaggedPlayerEffect<E> => Inspect,
    ForPlayersEffect<E> => Inspect,
    GainControlEffect<Runtime> => Leaf,
    GainLifeEffect => Leaf,
    GivePlayerCountersEffect => Leaf,
    GoadEffect => Leaf,
    GrantAbilitiesAllEffect<Runtime> => Deferred,
    GrantAbilitiesTargetEffect<A> => Deferred,
    GrantActivationCostAlternativeEffect => Leaf,
    GrantBySpecEffect<S, D> => Deferred,
    GrantEffect<G, D> => Deferred,
    GrantEndThisEffectPaymentEffect => Leaf,
    GrantExileControllerInspectionEffect => Leaf,
    GrantLoyaltyActivationAllowanceEffect => Leaf,
    GrantManaAbilityUntilEotEffect<Runtime> => Deferred,
    GrantNextSpellAbilityEffect<A> => Deferred,
    GrantNextSpellCostReductionEffect => Leaf,
    GrantObjectAbilityEffect<Runtime> => Deferred,
    GrantPayLifeManaAbilityUntilEndOfTurnEffect => Deferred,
    GrantPlayTaggedEffect<C> => Deferred,
    GrantRepeatableManaPaymentActionUntilEndOfTurnEffect<E> => Deferred,
    GrantTaggedSpellFreeCastUntilEndOfTurnEffect => Deferred,
    GrantTaggedSpellLifeCostByManaValueEffect => Deferred,
    GrantTapUncontrolledLandsForManaEffect => Leaf,
    HauntExileEffect<E> => Deferred,
    HealDamageEffect => Leaf,
    IfEffect<E> => Inspect,
    ImprintFromHandEffect<Runtime> => Leaf,
    IncreaseSpeedEffect => Leaf,
    IncubateEffect => Leaf,
    InvestigateEffect => Leaf,
    KeepGreatestManaValuePlayersEffect => Leaf,
    KeywordActionCompletion<Runtime> => Leaf,
    KeywordActionProgram<Runtime> => Leaf,
    LearnEffect => Moves,
    LifeChanges<Runtime> => Leaf,
    LinkExiledCardsEffect => Leaf,
    LinkObjectsToGroupEffect => Leaf,
    LinkPermanentsEffect => Leaf,
    LocalRewriteEffect<E> => Inspect,
    LookAtCards<Runtime> => Leaf,
    LookAtHandEffect => Leaf,
    LookAtObjectsEffect => Leaf,
    LookAtTopCardsEffect => Inspect,
    LoseLifeEffect => Leaf,
    LoseTheGameEffect => Leaf,
    ManaRestrictedEffect<E> => Inspect,
    ManaRetainedEffect<E> => Inspect,
    ManifestCardFromHandEffect => Leaf,
    ManifestDreadEffect => Moves,
    ManifestObjectsEffect => Inspect,
    ManifestTopCardOfLibraryEffect => Moves,
    MayCastForMadnessCostEffect<Runtime> => Leaf,
    MayCastForMiracleCostEffect => Leaf,
    MayCastMatchingSpellWithoutPayingManaCostEffect => Inspect,
    MayEffect<E> => Inspect,
    MayMoveToZoneEffect => Inspect,
    MeldEffect => Leaf,
    MeleeEffect<Runtime> => Leaf,
    MergePermanentsEffect => Leaf,
    MillEffect => Moves,
    ModifyPowerToughnessAllEffect<Runtime> => Leaf,
    ModifyPowerToughnessEffect => Leaf,
    ModifyPowerToughnessForEachEffect => Leaf,
    MonstrosityEffect => Leaf,
    MoveAllCountersEffect => Leaf,
    MoveCountersEffect => Leaf,
    MoveOneCounterEffect => Leaf,
    MoveReplacedObjectToLibraryEffect<Runtime> => Leaf,
    MoveToLibraryNthFromTopEffect => Inspect,
    MoveToLibraryTopOrBottomChoiceEffect => Inspect,
    MoveToZoneEffect<M> => Inspect,
    MultipliedTokenInstruction<Runtime> => Leaf,
    MustAttackPlayerThisTurnEffect => Leaf,
    NamedActionProgramEffect<E> => Inspect,
    NextAdaptIgnoresCountersEffect => Leaf,
    NinjutsuCostEffect => Leaf,
    NinjutsuEffect => Leaf,
    NoteActivationManaPaymentEffect => Leaf,
    NoteActivationManaTypeEffect => Leaf,
    NoteCountersEffect => Leaf,
    NoteLifeTotalEffect => Leaf,
    NoteObjectNamesEffect<Runtime> => Leaf,
    NoteTriggeringCreatureTypeEffect => Leaf,
    OpenAttractionEffect => Leaf,
    PayAnyEnergyEffect => Leaf,
    PayAnyLifeEffect => Leaf,
    PayEnergyEffect => Leaf,
    PayLifeEffect => Leaf,
    PayManaEffect => Leaf,
    PerformNamedActionEffect => Leaf,
    PhaseInEffect => Leaf,
    PhaseOutEffect => Leaf,
    PlaySubgameEffect<E> => Moves,
    PlayWithHandRevealedEffect => Leaf,
    PlayerCountersEffect<Runtime> => Leaf,
    PlayerOccurrences<Runtime> => Inspect,
    PoisonCountersEffect => Leaf,
    PopulateEffect => Leaf,
    PrepareEffect => Leaf,
    PreventAllCombatDamageEffect => Leaf,
    PreventAllCombatDamageFromEffect<Runtime> => Leaf,
    PreventAllDamageEffect<E> => Deferred,
    PreventAllDamageToTargetEffect<E> => Deferred,
    PreventDamageEffect<E> => Deferred,
    PreventNextTimeDamageEffect<E> => Leaf,
    ProliferateEffect => Leaf,
    PublishKeywordActionCompletion<Runtime> => Leaf,
    PublishVotingFacts<Runtime> => Leaf,
    PutCounterOfChosenKindEffect => Leaf,
    PutCounterOfKindChosenFromEffect => Leaf,
    PutCounterOfRandomKindEffect => Leaf,
    PutCountersEffect => Leaf,
    PutOntoBattlefieldEffect => Inspect,
    PutRetainedSpellCopyOntoStackEffect => Leaf,
    PutStickerEffect => Leaf,
    PutTaggedRemainderOnLibraryBottomEffect => Inspect,
    RadiationEffect<Runtime> => Moves,
    RearrangeLookedCardsInLibraryEffect => Leaf,
    ReconfigureEffect => Leaf,
    RecordSourceCollectionEffect => Leaf,
    RedirectAllDamageThisTurnToTargetEffect => Leaf,
    RedirectEnteringSourceEffect => Leaf,
    RedirectNextDamageToTargetEffect => Leaf,
    RedirectNextTimeDamageToSourceEffect => Leaf,
    RedistributeLifeTotalsEffect => Leaf,
    ReduceSpeedEffect => Leaf,
    ReflexiveTriggerEffect<E> => Deferred,
    RegenerateEffect<E> => Deferred,
    RegisterCounterPlacementReplacementEffect => Leaf,
    RegisterDamageAdditionEffect => Leaf,
    RegisterDamageCounterReplacementEffect => Leaf,
    RegisterDamageMultiplierEffect => Leaf,
    RegisterDamagedBySourceZoneReplacementEffect => Leaf,
    RegisterDrawReplacementEffect<E> => Deferred,
    RegisterEnterTappedReplacementEffect => Leaf,
    RegisterEnterUnderControlReplacementEffect => Leaf,
    RegisterEnterWithCountersReplacementEffect => Leaf,
    RegisterEventReplacementEffect<E> => Deferred,
    RegisterExtraDieReplacementEffect => Leaf,
    RegisterFutureZoneReplacementEffect => Leaf,
    RegisterManaReplacementEffect => Leaf,
    RegisterManaRewriteEffect => Leaf,
    RegisterManaSpendPermissionEffect => Leaf,
    RegisterNextBatchEnterAsCopyEffect => Leaf,
    RegisterNextBatchEnterWithCountersEffect => Leaf,
    RegisterTokenCreationMultiplierEffect => Leaf,
    RegisterZoneReplacementEffect => Leaf,
    RegisteredDrawProgram<Runtime> => Leaf,
    RememberOriginalMovementArrivalsEffect => Inspect,
    RemoveAnyCountersAmongEffect => Leaf,
    RemoveAnyCountersFromSourceEffect => Leaf,
    RemoveCountersEffect => Leaf,
    RemoveFromCombatEffect => Leaf,
    RemoveMarkedDamage<Runtime> => Leaf,
    RemoveOptionalTextFragmentEffect => Leaf,
    RemoveUpToAnyCountersEffect => Leaf,
    RemoveUpToCountersEffect => Leaf,
    RenownEffect => Leaf,
    ReorderGraveyardEffect => Leaf,
    ReorderLibraryTopEffect => Leaf,
    ReorderTopPlanarDeckEffect => Leaf,
    RepeatEffectsEffect<E> => Inspect,
    RepeatProcessEffect<E> => Inspect,
    RepeatProcessPromptEffect => Leaf,
    ReplaceNextDamageToTargetEffect<E> => Leaf,
    RerollStoredDieResultsEffect => Leaf,
    ReselectAttackTargetEffect => Leaf,
    ResolvesDespiteIllegalTargetsEffect => Leaf,
    RestartGameEffect => Moves,
    RetainManaUntilEndOfTurnEffect => Leaf,
    RetainSpellChoicesEffect => Leaf,
    RetargetStackObjectEffect => Leaf,
    ReturnAllToBattlefieldEffect => Inspect,
    ReturnFromGraveyardOrExileToBattlefieldEffect => Leaf,
    ReturnFromGraveyardToHandEffect => Leaf,
    ReturnToHandEffect => Inspect,
    RevealChosenPlayerEffect => Leaf,
    RevealChosenSubtypeEffect => Leaf,
    RevealFromHandEffect => Leaf,
    RevealObjects<Runtime> => Leaf,
    RevealSourceFromHandEffect => Leaf,
    RevealSourceInHandUntilOwnersNextTurnEffect => Leaf,
    RevealTaggedEffect => Leaf,
    RevealTopEffect => Inspect,
    ReverseTurnOrderEffect => Leaf,
    RingTemptsYouEffect => Leaf,
    RippleEffect => Moves,
    RollAndStoreDieResultsEffect => Leaf,
    RollDiceChooseResultEffect => Leaf,
    RollDieEffect => Leaf,
    RollDieKeepHighestPlayersEffect => Leaf,
    RollPlanarDieEffect => Leaf,
    RollToVisitAttractionsEffect => Leaf,
    SacrificeEffect => Leaf,
    SacrificePlayerEffect => Leaf,
    SacrificeSourceWhenTaggedLeavesEffect<Runtime> => Leaf,
    SacrificeTargetEffect => Leaf,
    SaddleCostEffect => Leaf,
    ScaleXValueEffect<Runtime> => Leaf,
    ScheduleDelayedTriggerEffect<E> => Deferred,
    ScheduleEffectsWhenTaggedLeavesEffect<E> => Deferred,
    ScryEffect => Leaf,
    SearchLibraryEffect => Inspect,
    SearchLibrarySlotsEffect => Inspect,
    SecretChoiceEffect => Leaf,
    SequenceEffect<E> => Inspect,
    SetBasePowerToughnessEffect => Leaf,
    SetClassLevelEffect => Leaf,
    SetDayNightEffect => Leaf,
    SetLifeTotalEffect => Leaf,
    SetPermanentDesignationEffect => Leaf,
    ShuffleGraveyardIntoLibraryEffect => Moves,
    ShuffleHandAndGraveyardIntoLibraryEffect => Moves,
    ShuffleLibraryAction<Runtime> => Leaf,
    ShuffleLibraryEffect => Leaf,
    ShuffleObjectsIntoLibraryEffect => Inspect,
    SkipCombatPhasesEffect => Leaf,
    SkipCombatPhasesThisTurnEffect => Leaf,
    SkipDrawStepEffect => Leaf,
    SkipMainPhasesThisTurnEffect => Leaf,
    SkipNextCombatPhaseThisTurnEffect => Leaf,
    SkipScheduledEffect => Leaf,
    SkipTurnEffect => Leaf,
    SneakCostEffect => Leaf,
    SolveCaseEffect => Leaf,
    SoulbondPairEffect => Leaf,
    SupportEffect => Leaf,
    SurveilEffect => Moves,
    SuspectEffect => Leaf,
    TagAllEffect<Runtime> => Inspect,
    TagAttachedToSourceEffect => Leaf,
    TagLastDamageSourceEffect => Leaf,
    TagMatchingObjectsEffect => Inspect,
    TagOtherBlockParticipantEffect => Leaf,
    TagPlayersEffect => Leaf,
    TagSplicedCardsEffect => Leaf,
    TagTriggeringAttackerEffect => Leaf,
    TagTriggeringBlockersEffect => Leaf,
    TagTriggeringDamageTargetEffect => Leaf,
    TagTriggeringObjectEffect => Leaf,
    TagTriggeringSourceEffect => Leaf,
    TaggedEffect<E> => Inspect,
    TakeInitiativeEffect => Leaf,
    TapCostObjects<Runtime> => Leaf,
    TapEffect => Leaf,
    TargetOnlyEffect => Leaf,
    TicketCountersEffect => Leaf,
    TransformEffect => Leaf,
    TriggerAbilitiesByClassEffect => Leaf,
    TriggerAdditionalTimeEffect => Leaf,
    TurnFaceDownEffect => Leaf,
    TurnFaceUpEffect => Leaf,
    UmbraArmorEffect<Runtime> => Leaf,
    UnattachObjectsEffect => Leaf,
    UnblockSoleBlockedAttackersEffect => Leaf,
    UnearthEffect => Leaf,
    UnlessActionEffect<E> => Inspect,
    UnlessPaysEffect<E> => Inspect,
    UnlockRoomDoorEffect => Leaf,
    UntapEffect => Leaf,
    VariableCasualtyPlaneswalkerCopyEffect => Leaf,
    VentureIntoDungeonEffect => Leaf,
    VillainousChoiceEffect<E> => Inspect,
    VoteEffect<E> => Inspect,
    WardCounterEffect<Runtime> => Leaf,
    WinTheGameEffect => Leaf,
    WithIdEffect<E> => Inspect,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_serialized_effect_has_an_explicit_library_contract() {
        let registry = include_str!("../../ironsmith-artifact-effect-decoder/effect-registry.tsv");
        for row in registry
            .lines()
            .filter(|row| !row.is_empty() && !row.starts_with('#'))
        {
            let name = row.split('\t').next().unwrap();
            let kind = EffectKind::from_wire_name(name)
                .unwrap_or_else(|| panic!("missing contract for {name}"));
            assert_eq!(kind.wire_name(), name);
            assert_ne!(kind.library_movement(), LibraryMovementPolicy::Unknown);
        }
    }

    #[test]
    fn linked_definition_creation_and_association_contracts_are_explicit() {
        use EffectKind::*;
        assert_eq!(
            CreateLinkedFaceTokenEffect.library_movement(),
            CreateTokenEffect.library_movement()
        );
        assert_eq!(
            CreateLinkedFaceTokenEffect.library_movement(),
            LibraryMovementPolicy::Deferred
        );
        assert_eq!(
            MergePermanentsEffect.library_movement(),
            LibraryMovementPolicy::Leaf
        );
        assert_eq!(
            LinkExiledCardsEffect.library_movement(),
            LibraryMovementPolicy::Leaf
        );
        assert_eq!(Native.library_movement(), LibraryMovementPolicy::Unknown);
    }
}

impl RegisteredEffect for crate::ChangeTextEffect {
    fn effect_kind(&self) -> EffectKind {
        EffectKind::ChangeTextEffect
    }
}
impl<D> RegisteredEffect for crate::CreateCardsEffect<D> {
    fn effect_kind(&self) -> EffectKind {
        EffectKind::CreateCardsEffect
    }
}
impl<D> RegisteredEffect for crate::CopyFromDefinitionEffect<D> {
    fn effect_kind(&self) -> EffectKind {
        EffectKind::CopyFromDefinitionEffect
    }
}
impl RegisteredEffect for crate::NoteObjectNamesEffect {
    fn effect_kind(&self) -> EffectKind {
        EffectKind::NoteObjectNamesEffect
    }
}
