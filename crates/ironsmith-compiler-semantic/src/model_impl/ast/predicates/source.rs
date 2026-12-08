//! The source actions of `PredicateAst`.

use super::*;

#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub enum SourcePredicateAst {
    SourceControllersMainPhase,
    /// "if it's your combat phase" (Great Train Heist)
    SourceControllersCombatPhase,
    SourceChosenOption(String),
    SourceBlockedOrBecameBlockedSinceLastUpkeep,
    SourceIsRingBearer {
        player: PlayerAst,
    },
    SourceIsTapped,
    SourceIsEquipped,
    SourceIsEnchanted,
    SourceIsSaddled,
    SourceIsRenowned,
    SourceCrewedByExactly {
        count: u32,
        filter: ObjectFilter,
    },
    SourceMatches(ObjectFilter),
    SourceHasNoCounter(CounterType),
    SourceHasCounterAtLeast {
        counter_type: CounterType,
        count: u32,
        surface: crate::SourceCounterThresholdSurface,
    },
    SourceHasCountersAtLeast(u32),
    SourceHasAttachmentsMatching {
        filter: ObjectFilter,
        comparison: crate::effect::Comparison,
        display: String,
    },
    SourcePowerAtLeast(u32, crate::SourcePowerThresholdSurface),
    SourceDealtCombatDamageToPlayerThisTurn,
    SourceAttackedThisTurn,
    SourceSuspected,
    SourceCameUnderYourControlThisTurn,
    SourceAttackedOrBlockedThisTurn,
    /// An actual declaration by this exact object in the current combat.
    SourceAttackedOrBlockedThisCombat,
    SourceInGraveyardWithCardsAbove {
        filter: ObjectFilter,
        count: u32,
        /// The single card immediately above the source must match.
        directly_above: bool,
    },
    SourceIsInZone(Zone),
    /// "this object's zone is <zone>": exact zone identity, phasing included.
    SourceIsInExactZone(Zone),
    SourceWasCast,
    /// "if this creature attacked a battle this turn"
    SourceAttackedBattleThisTurn,
    /// "as long as this creature is paired"
    SourceIsSoulbondPaired,
    /// "if this creature devoured two or more creatures"
    SourceDevouredCreaturesOrMore(u32),
    /// "at the beginning of its controller's end step"
    SourceControllersEndStep,
    /// "whenever ~ becomes untapped during your untap step"
    SourceControllersUntapStep,
    /// "if this creature started the turn untapped"
    SourceStartedTurnUntapped,
    /// "as long as this creature is attacking"
    SourceIsAttacking,
    /// "as long as this permanent is untapped"
    SourceIsUntapped,
    /// "as long as this creature is monstrous"
    SourceIsMonstrous,
    SourceIsHarnessed,
    /// "if this creature isn't prepared"
    SourceIsPrepared,
    /// "it has dealt damage" since it entered (negated by "hasn't ... yet").
    SourceHasDealtDamageSinceEntered,
    /// "it has dealt combat damage" since it entered (negated by "hasn't ...
    /// yet", Ruric Thar).
    SourceHasDealtCombatDamageSinceEntered,
    /// "if Tolsimir attacked this combat": this exact object was declared as
    /// an attacker in the current combat.
    SourceAttackedThisCombat,
    SourceCameUnderYourControlSinceYourLastUpkeep,
    EachCurrentDesignatedAbilityActivatedByYou { designation: String },
}
