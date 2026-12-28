use ironsmith_core::tag::TagKeyWalk;

use crate::diagnostics::TextSpan;
use ironsmith_core::{ChoiceCount, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk)]
pub enum DamageBySpec {
    ThisCreature,
    EquippedCreature,
    EnchantedCreature,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk)]
#[tag_walk(player_ref)]
pub enum PlayerAst {
    You,
    Active,
    Any,
    Chosen,
    Defending,
    Attacking,
    MostCardsInHand,
    MostLifeTied,
    LowestLifeTied,
    Target,
    TargetOpponent,
    /// "another target player": a new player target distinct from the one
    /// announced earlier in the same ability.
    AnotherTarget,
    Opponent,
    PlayerToYourLeft,
    PlayerToYourRight,
    /// The player enchanted by this Aura or Curse.
    Enchanted,
    /// "a teammate" — only meaningful in multiplayer team formats.
    Teammate,
    NotYou,
    That,
    ThatPlayerOrTargetController,
    /// The controller of the event source captured by a triggered ability.
    TriggeringSourceController,
    ItsController,
    ItsOwner,
    /// The owner of this ability's source, named explicitly ("this artifact's
    /// owner", "<card name>'s owner") rather than through a pronoun.
    SourceOwner,
    /// The controller of the named source, which can differ from the activator.
    SourceController,
    Implicit,
}

impl PlayerAst {
    /// Refers back to an announced player or opponent target in a later clause.
    pub fn in_followup(self) -> Self {
        match self {
            Self::Target | Self::TargetOpponent => Self::That,
            player => player,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk)]
pub enum ReturnControllerAst {
    Preserve,
    Owner,
    You,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk)]
pub enum LibraryConsultModeAst {
    Reveal,
    Exile,
    /// One-card mills repeated until the stop condition (CR 701.13a).
    Mill,
}

#[derive(Debug, Clone, PartialEq, Eq, TagKeyWalk)]
pub enum LibraryConsultStopRuleAst<Value = crate::effect::Value> {
    FirstMatch,
    MatchCount(Value),
    TotalManaValue(Value),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk)]
pub enum LibraryBottomOrderAst {
    Random,
    ChooserChooses,
}

#[derive(Debug, Clone, PartialEq, Eq, TagKeyWalk)]
pub enum ObjectRefAst<Tag = crate::TagRef> {
    Tagged(Tag),
}

#[derive(Debug, Clone, PartialEq, Eq, TagKeyWalk)]
pub struct SearchLibrarySlotAst<Filter = crate::target::ObjectFilter> {
    pub filter: Filter,
    pub optional: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk)]
pub enum ZoneReplacementDurationAst {
    OneShot,
    UntilEndOfTurn,
    UntilYourNextTurn,
    Persistent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk)]
pub enum FutureZoneReplacementCausePolicyAst {
    /// Match zone changes regardless of what caused them.
    Any,
    /// Match only when the changed object is also the source of the effect-like cause.
    ChangedObjectIsCause,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk)]
pub enum ControlDurationAst {
    UntilEndOfTurn,
    UntilYourNextTurnEnd,
    DuringNextTurn,
    AsLongAsYouControlSource,
    Forever,
    /// "during their next combat phase" (player control only).
    DuringNextCombatPhase,
    /// "until this spell finishes resolving" (player control only, CR 722).
    UntilSourceFinishesResolving,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk)]
pub enum ExtraTurnAnchorAst {
    CurrentTurn,
    ReferencedTurn,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk)]
pub enum SharedTypeConstraintAst {
    CardType,
    PermanentType,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk)]
pub enum ExchangeValueKindAst {
    Power,
    Toughness,
}

#[derive(Debug, Clone, PartialEq, Eq, TagKeyWalk)]
pub enum ExchangeValueAst<
    Player = PlayerAst,
    Target = TargetAst<crate::target::PlayerFilter, crate::target::ObjectFilter>,
> {
    LifeTotal(Player),
    Stat {
        target: Target,
        kind: ExchangeValueKindAst,
    },
}

#[derive(Debug, Clone, PartialEq)]
#[allow(
    clippy::large_enum_variant,
    reason = "boxing the count-bearing target value would add indirection to a pervasive canonical AST API"
)]
#[derive(TagKeyWalk)]
pub enum TargetAst<
    PlayerFilter = crate::target::PlayerFilter,
    ObjectFilter = crate::target::ObjectFilter,
    Tag = crate::TagRef,
> {
    Source(#[tag_walk(skip)] Option<TextSpan>),
    AnyTarget(#[tag_walk(skip)] Option<TextSpan>),
    AnyOtherTarget(#[tag_walk(skip)] Option<TextSpan>),
    ObjectOrPlayer(
        ObjectFilter,
        PlayerFilter,
        #[tag_walk(skip)] Option<TextSpan>,
    ),
    PlayerOrPlaneswalker(PlayerFilter, #[tag_walk(skip)] Option<TextSpan>),
    AttackedPlayerOrPlaneswalker(#[tag_walk(skip)] Option<TextSpan>),
    Spell(#[tag_walk(skip)] Option<TextSpan>),
    Player(PlayerFilter, #[tag_walk(skip)] Option<TextSpan>),
    Object(
        ObjectFilter,
        #[tag_walk(skip)] Option<TextSpan>,
        #[tag_walk(skip)] Option<TextSpan>,
    ),
    Tagged(Tag, #[tag_walk(skip)] Option<TextSpan>),
    WithCount(Box<TargetAst<PlayerFilter, ObjectFilter, Tag>>, ChoiceCount),
    WithCountValue(
        Box<TargetAst<PlayerFilter, ObjectFilter, Tag>>,
        ChoiceCount,
        Value,
    ),
}

#[derive(Debug, Clone, PartialEq, Eq, TagKeyWalk)]
pub enum RetargetModeAst<
    Target = TargetAst<crate::target::PlayerFilter, crate::target::ObjectFilter>,
> {
    All,
    OneToFixed { target: Target },
    /// "The copy targets <X>": every target instance becomes X.
    AllToFixed { target: Target },
    /// "reselect the targets at random": every target slot is refilled
    /// at random from its legal targets.
    AllAtRandom,
    One,
}

#[derive(Debug, Clone, PartialEq, Eq, TagKeyWalk)]
pub enum PreventNextTimeDamageSourceAst<
    Filter = crate::target::ObjectFilter,
    Target = TargetAst<crate::target::PlayerFilter, crate::target::ObjectFilter>,
> {
    Choice,
    Target(Target),
    Filter(Filter),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk)]
pub enum RedirectNextTimeDamageDestinationAst {
    /// The source of the damage being replaced, not the ability source.
    DamageSource,
    SourceObject,
    Controller,
    SourceController,
    TargetObject,
}

#[derive(Debug, Clone, PartialEq)]
#[allow(
    clippy::large_enum_variant,
    reason = "this canonical AST wrapper intentionally embeds the complete target vocabulary"
)]
#[derive(TagKeyWalk)]
pub enum PreventNextTimeDamageTargetAst {
    AnyTarget,
    You,
    /// "you and/or creatures you control": the controller plus every
    /// permanent matching the filter.
    YouAndPermanents(crate::target::ObjectFilter),
    /// "to one or more players": damage dealt to any player.
    AnyPlayer,
    Target(TargetAst),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk)]
pub enum ClashOpponentAst {
    Opponent,
    TargetOpponent,
    DefendingPlayer,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_ast_can_wrap_choice_counts() {
        let target = TargetAst::<&'static str, &'static str>::WithCount(
            Box::new(TargetAst::Player("you", None)),
            ChoiceCount::up_to(2),
        );

        match target {
            TargetAst::WithCount(inner, count) => {
                assert!(matches!(*inner, TargetAst::Player("you", None)));
                assert_eq!(count.max, Some(2));
            }
            _ => panic!("expected counted target"),
        }
    }

    #[test]
    fn exchange_value_ast_preserves_target_kind() {
        let value: ExchangeValueAst<PlayerAst, &'static str> = ExchangeValueAst::Stat {
            target: "that creature",
            kind: ExchangeValueKindAst::Power,
        };

        assert!(matches!(
            value,
            ExchangeValueAst::Stat {
                target: "that creature",
                kind: ExchangeValueKindAst::Power
            }
        ));
    }
}
