use crate::tag::TagKeyWalk;

use crate::cost_model::{CoreCostComponent, TotalCost};
use crate::{
    CardType, ColorSet, Condition, ManaSymbol, ObjectFilter, ObjectId, ResolutionProgram,
    StaticAbilityId, Subtype, Zone,
};

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, TagKeyWalk, Hash)]
pub enum ActivationTiming {
    #[default]
    AnyTime,
    /// "Activate only as an instant": any time its controller has priority,
    /// but never in the middle of casting a spell or activating an ability,
    /// so a mana ability with this restriction can't pay a cost (Lion's Eye
    /// Diamond, CR 602.5, 605.3a).
    AsInstant,
    SorcerySpeed,
    DuringCombat,
    OncePerTurn,
    DuringYourTurn,
    DuringOpponentsTurn,
    /// Any player may activate the ability, but only while that player is the
    /// active player and before the ending phase begins.
    AnyPlayerDuringTheirTurnBeforeEndStep,
    /// Only during the upkeep of the player who owns the source object.
    ///
    /// This is distinct from `DuringYourTurn`: Forecast is activated from a
    /// hidden zone and CR 702.57b keys its permission to the card's owner,
    /// not to the ability's controller.
    DuringSourceOwnersUpkeep,
    /// "Activate only during your upkeep": the ability's controller is the
    /// active player and the game is in the upkeep step.
    DuringYourUpkeep,
    /// "Activate only during an opponent's upkeep".
    DuringOpponentsUpkeep,
    /// "Activate only during any upkeep step".
    DuringAnyUpkeep,
    /// "Activate only during your draw step" (and, for an ability any player
    /// may activate, "only during their draw step"): the activating player is
    /// the active player and the game is in the draw step.
    DuringYourDrawStep,
    /// "Activate only during the declare attackers step".
    DuringDeclareAttackersStep,
    /// "Activate only during the declare blockers step".
    DuringDeclareBlockersStep,
    /// "Activate only before attackers are declared": earlier in the turn
    /// than the declare attackers step of its first combat (CR 506.8).
    BeforeAttackersDeclared,
    /// "Activate only during your turn, before attackers are declared".
    DuringYourTurnBeforeAttackersDeclared,
    /// "Activate only before blockers are declared": earlier in the turn than
    /// the declare blockers step of its first combat (CR 506.8).
    BeforeBlockersDeclared,
    /// "Activate only before the combat damage step" (CR 506.8).
    BeforeCombatDamageStep,
    /// "Activate only before the end of combat step" (CR 506.8).
    BeforeEndOfCombatStep,
    /// The live controller of the creature enchanted by this ability source.
    AnyTimeByEnchantedCreatureController,
    /// "Only your opponents may activate this ability": any opponent of the
    /// source's current controller may activate it, at any time they could
    /// activate an ability (CR 602.1, 602.5).
    AnyTimeByOpponents,
    /// "Only this creature's owner may activate this ability" (Personal
    /// Incarnation): the source's owner, whoever controls it (CR 602.5).
    AnyTimeBySourceOwner,
    /// "Only your opponents may activate this ability and only as a
    /// sorcery": an opponent of the source's controller, during their own
    /// main phase with an empty stack (CR 307.1, 602.5d).
    SorcerySpeedByOpponents,
    /// "Only the player this creature is attacking may activate this ability
    /// and only during the declare attackers step." (Capricopian): the
    /// activator is the player the source is attacking (CR 506.2, 508).
    DeclareAttackersStepByAttackedPlayer,
    /// "Only you may activate this ability" on an ability an effect grants
    /// (Martyrdom): only the player who controlled the granting effect may
    /// activate it, and only while they also control the recipient (the
    /// default CR 602.2 controller rule still applies). `None` before the
    /// grant resolves; the grant binds it to its controller. Appended for
    /// wire stability.
    AnyTimeByGrantingPlayer(Option<crate::ids::PlayerId>),
    /// "Activate only during the end of combat step" (Desert): the game is in
    /// the end of combat step (CR 511). Appended for wire stability.
    DuringEndOfCombatStep,
    /// "Activate only during combat after blockers are declared" (Trap
    /// Runner): the declare blockers step or a later step of combat (CR 509).
    /// Appended for wire stability.
    DuringCombatAfterBlockersDeclared,
    /// "Activate only during an opponent's turn, before attackers are
    /// declared" (Nettling Imp): not the activator's turn, and earlier than
    /// the declare attackers step of the turn's first combat (CR 506.8).
    DuringOpponentsTurnBeforeAttackersDeclared,
    /// "Activate only before combat" (Maddening Imp): the beginning phase or
    /// the precombat main phase, before the turn's first combat begins.
    BeforeCombat,
    /// "Any player may activate this ability but only during their turn"
    /// (Volrath's Dungeon): any player, while they are the active player.
    AnyPlayerDuringTheirTurn,
}

impl ActivationTiming {
    /// The authored window of a step-window timing ("before blockers are
    /// declared"), without the leading "activate only".
    pub fn step_window_phrase(self) -> Option<&'static str> {
        Some(match self {
            ActivationTiming::DuringYourDrawStep => "during your draw step",
            ActivationTiming::DuringDeclareAttackersStep => "during the declare attackers step",
            ActivationTiming::DuringDeclareBlockersStep => "during the declare blockers step",
            ActivationTiming::BeforeAttackersDeclared => "before attackers are declared",
            ActivationTiming::DuringYourTurnBeforeAttackersDeclared => {
                "during your turn, before attackers are declared"
            }
            ActivationTiming::BeforeBlockersDeclared => "before blockers are declared",
            ActivationTiming::BeforeCombatDamageStep => "before the combat damage step",
            ActivationTiming::BeforeEndOfCombatStep => "before the end of combat step",
            ActivationTiming::DuringEndOfCombatStep => "during the end of combat step",
            ActivationTiming::DuringCombatAfterBlockersDeclared => {
                "during combat after blockers are declared"
            }
            ActivationTiming::DuringOpponentsTurnBeforeAttackersDeclared => {
                "during an opponent's turn, before attackers are declared"
            }
            ActivationTiming::BeforeCombat => "before combat",
            _ => return None,
        })
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk, Hash)]
pub enum ManaUsageSubtypeRequirement {
    Exact(Subtype),
    ChosenTypeOfSource,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk, Hash)]
pub enum ManaSpendBonusCondition {
    IfThisManaIsSpentToCast,
    IfThatManaIsSpentToCast,
    IfThisManaIsSpentOn,
    IfThatManaIsSpentOn,
    /// "If any of that mana is spent on ..." (the multi-mana errata wording,
    /// e.g. Generator Servant, Arena of Glory). Each restricted unit carries
    /// the bonus, so spending any one of them on a matching spell applies it.
    IfAnyOfThatManaIsSpentOn,
    WhenYouSpendThisManaToCast,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk, Hash)]
pub enum ManaSpendAbilityGrantDuration {
    UntilEndOfTurn,
    UntilYourNextTurn,
    /// No stated duration ("If that mana is spent on a creature spell, it
    /// gains haste", Hall of the Bandit Lord): the grant lasts for that
    /// object's incarnation, through its Stack -> Battlefield move (CR 611.2a
    /// limits only effects from resolving spells and abilities).
    Indefinitely,
}

/// A keyword ability that can be granted to a spell by mana used to cast it.
///
/// These are kept separate from `StaticAbilityId`: some keywords, such as
/// riot, lower to triggered gameplay abilities rather than a static marker.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk, Hash)]
pub enum ManaSpendGrantedKeyword {
    Riot,
}

/// The engine-facing reason for a complete mana-payment transaction.
///
/// This deliberately lives in the shared model rather than the runtime cost
/// payer so a mana unit's predicate can be compiled without depending on the
/// runtime crate.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk, Hash)]
pub enum ManaPaymentPurpose {
    CastSpell,
    ActivateAbility,
    ActivateManaAbility,
    CumulativeUpkeep,
    UnlockDoor,
    TurnFaceUp,
    Effect,
    Other,
    Foretell,
}

/// The exact announced method, independent of other methods on the permanent.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, TagKeyWalk)]
pub enum ManaTurnFaceUpMethod {
    Morph,
    Megamorph,
    Disguise,
    PrintedManaCost,
}

/// A composable predicate over the complete transaction a mana unit would pay.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq)]
#[expect(
    clippy::large_enum_variant,
    reason = "mana predicates intentionally retain value-semantic object filters"
)]
#[derive(TagKeyWalk, Hash)]
pub enum ManaPaymentPredicate {
    Any,
    Purpose(ManaPaymentPurpose),
    /// The mana unit would pay a generic mana component of the cost. Only
    /// meaningful per pip; at the transaction level it is vacuously satisfied
    /// so `Not(GenericManaCost)` never blocks a whole payment.
    GenericManaCost,
    SourceMatches(ObjectFilter),
    CostContains(ManaSymbol),
    CostContainsX,
    SharesCreatureTypeWithPayersCommander,
    All(Vec<ManaPaymentPredicate>),
    AnyOf(Vec<ManaPaymentPredicate>),
    Not(Box<ManaPaymentPredicate>),
    TurnFaceUpMethod(ManaTurnFaceUpMethod),
    /// Exact battlefield incarnation; cloak is not manifest.
    SourceManifested,
    /// The selected Disturb price, not possession of the keyword.
    DisturbCost,
    ActivatedAbilityKeyword(ActivatedAbilityKeyword),
}

impl Eq for ManaPaymentPredicate {}

/// A generic payload carried by one produced mana unit.
///
/// Each matching unit creates its own copy of this program when spent, which
/// is the per-unit multiplicity required by CR 106.6a.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct ManaSpendPayload<E> {
    pub predicate: ManaPaymentPredicate,
    pub effects: ResolutionProgram<E>,
    pub choices: Vec<crate::ChooseSpec>,
}

impl<E: PartialEq> Eq for ManaSpendPayload<E> {}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq)]
#[expect(
    clippy::large_enum_variant,
    reason = "mana restrictions are a shared value model and retain typed filters inline"
)]
#[derive(TagKeyWalk, Hash)]
pub enum ManaUsageRestriction<E> {
    CastSpell {
        card_types: Vec<CardType>,
        subtype_requirement: Option<ManaUsageSubtypeRequirement>,
        restrict_to_matching_spell: bool,
        grant_uncounterable: bool,
        enters_with_counters: Vec<(crate::CounterType, u32)>,
        granted_abilities: Vec<StaticAbilityId>,
    },
    CastSpellMatching {
        filter: ObjectFilter,
        restrict_to_matching_spell: bool,
        grant_uncounterable: bool,
        enters_with_counters: Vec<(crate::CounterType, u32)>,
        granted_abilities: Vec<StaticAbilityId>,
    },
    /// A bonus carried by a produced mana unit and applied only when that unit
    /// is spent on a spell matching `filter`. Unlike a spending restriction,
    /// this never prevents the mana from being used for a different purpose.
    CastSpellWithManaBonus {
        filter: ObjectFilter,
        condition: ManaSpendBonusCondition,
        grant_uncounterable: bool,
        enters_with_counters: Vec<(crate::CounterType, u32)>,
        granted_abilities: Vec<(StaticAbilityId, ManaSpendAbilityGrantDuration)>,
        granted_keywords: Vec<ManaSpendGrantedKeyword>,
        /// "it enters with a number of additional +1/+1 counters on it equal
        /// to <value>" (Opal Palace): counters whose number is read as the
        /// spell's permanent enters. Appended with a serde default.
        #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Vec::is_empty"))]
        enters_with_counter_values: Vec<(crate::CounterType, crate::Value)>,
    },
    CastSpellOrActivateAbilitySourceMatching {
        spell_filter: ObjectFilter,
        ability_source_filter: ObjectFilter,
    },
    CastSpellOrUnlockDoorOrTurnFaceUp {
        spell_filter: ObjectFilter,
    },
    /// "Spend this mana only to cast <spells> and unlock doors" (Smoky
    /// Lounge): a matching spell or a Room unlock cost (CR 709.5e).
    CastSpellOrUnlockDoor {
        spell_filter: ObjectFilter,
    },
    ActivateAbility,
    /// Generic CR 106.6 transaction rule. An empty `on_spend` list is a pure
    /// spending restriction; a predicate of `Any` with payloads is an
    /// unrestricted mana unit carrying only additional effects.
    PaymentTransaction {
        restriction: Option<ManaPaymentPredicate>,
        on_spend: Vec<ManaSpendPayload<E>>,
    },
}

impl<E: PartialEq> Eq for ManaUsageRestriction<E> {}

impl<E> ManaUsageRestriction<E> {
    pub fn try_map_effects<E2: Clone, Error>(
        self,
        map_effect: &mut impl FnMut(E) -> Result<E2, Error>,
    ) -> Result<ManaUsageRestriction<E2>, Error> {
        Ok(match self {
            Self::CastSpell {
                card_types,
                subtype_requirement,
                restrict_to_matching_spell,
                grant_uncounterable,
                enters_with_counters,
                granted_abilities,
            } => ManaUsageRestriction::CastSpell {
                card_types,
                subtype_requirement,
                restrict_to_matching_spell,
                grant_uncounterable,
                enters_with_counters,
                granted_abilities,
            },
            Self::CastSpellMatching {
                filter,
                restrict_to_matching_spell,
                grant_uncounterable,
                enters_with_counters,
                granted_abilities,
            } => ManaUsageRestriction::CastSpellMatching {
                filter,
                restrict_to_matching_spell,
                grant_uncounterable,
                enters_with_counters,
                granted_abilities,
            },
            Self::CastSpellWithManaBonus {
                filter,
                condition,
                grant_uncounterable,
                enters_with_counters,
                granted_abilities,
                granted_keywords,
                enters_with_counter_values,
            } => ManaUsageRestriction::CastSpellWithManaBonus {
                filter,
                condition,
                grant_uncounterable,
                enters_with_counters,
                granted_abilities,
                granted_keywords,
                enters_with_counter_values,
            },
            Self::CastSpellOrActivateAbilitySourceMatching {
                spell_filter,
                ability_source_filter,
            } => ManaUsageRestriction::CastSpellOrActivateAbilitySourceMatching {
                spell_filter,
                ability_source_filter,
            },
            Self::CastSpellOrUnlockDoorOrTurnFaceUp { spell_filter } => {
                ManaUsageRestriction::CastSpellOrUnlockDoorOrTurnFaceUp { spell_filter }
            }
            Self::CastSpellOrUnlockDoor { spell_filter } => {
                ManaUsageRestriction::CastSpellOrUnlockDoor { spell_filter }
            }
            Self::ActivateAbility => ManaUsageRestriction::ActivateAbility,
            Self::PaymentTransaction {
                restriction,
                on_spend,
            } => ManaUsageRestriction::PaymentTransaction {
                restriction,
                on_spend: on_spend
                    .into_iter()
                    .map(|payload| {
                        Ok(ManaSpendPayload {
                            predicate: payload.predicate,
                            effects: payload.effects.try_map_effects(&mut *map_effect)?,
                            choices: payload.choices,
                        })
                    })
                    .collect::<Result<Vec<_>, Error>>()?,
            },
        })
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct RestrictedManaUnit<E> {
    pub symbol: ManaSymbol,
    pub source: ObjectId,
    pub source_chosen_creature_type: Option<Subtype>,
    pub restrictions: Vec<ManaUsageRestriction<E>>,
    /// Controller of the producing ability/effect, fixed when mana is added.
    /// Old checkpoints retain the legacy live-source fallback.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub source_controller: Option<crate::ids::PlayerId>,
}

impl<E: PartialEq> Eq for RestrictedManaUnit<E> {}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq)]
/// An ability, over whatever vocabulary the phase using it speaks.
///
/// `Cond` is the intervening-if condition; see [`TriggeredAbility`]. It
/// defaults to the resolved [`Condition`] so the runtime spells this the way it
/// always has.
#[derive(TagKeyWalk)]
pub struct Ability<SA, T, E, C, Cond = Condition> {
    pub kind: AbilityKind<SA, T, E, C, Cond>,
    /// Resolved source zones. Conversion and loading must preserve these exactly.
    pub functional_zones: Vec<Zone>,
    /// Authored ability-group designations. These identify semantic groups,
    /// independently of current slot, presentation labels, or effect shape.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Vec::is_empty"))]
    pub designations: Vec<String>,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub enum AbilityKind<SA, T, E, C, Cond = Condition> {
    Static(SA),
    Triggered(TriggeredAbility<T, E, Cond>),
    Activated(ActivatedAbility<E, C, Cond>),
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub enum ProtectionFrom {
    Color(ColorSet),
    Colorless,
    AllColors,
    Creatures,
    CardType(CardType),
    Permanents(ObjectFilter),
    EachManaValueAmong(ObjectFilter),
    ChosenPlayer,
    ChosenColor,
    /// "protection from each color that's not in your commander's color
    /// identity" (Commander's Plate), for the protected permanent's
    /// controller (CR 903.4).
    ColorsOutsideCommanderIdentity,
    /// "protection from the colors of target permanent you control"
    /// (Samite Elder): the referenced object's colors, locked in when the
    /// granting instruction resolves. Materialized to [`Self::Color`] before
    /// the ability is applied; unmaterialized it protects from nothing.
    ColorsOf(Box<crate::target_model::ChooseSpec>),
    /// "protection from each mana value other than the chosen number"
    /// (Haktos the Unscarred): every mana value except the number chosen for
    /// the protected permanent as it entered. Without a choice the ability
    /// grants no protection.
    ManaValuesOtherThanChosenNumber,
    Everything,
    /// Continuously reads the protected object's own colors (CR 702.16).
    OwnColors,
    /// Continuously reads colors among the filtered objects. `None` uses
    /// the protected object's context. A grant binds its exact source
    /// incarnation, whose current controller supplies "you" on every query.
    /// Only continuous static grants bind this reference. A quoted static
    /// ability granted by resolution retains its own recipient context.
    ColorsAmong {
        filter: ObjectFilter,
        reference_source: Option<ObjectId>,
    },
    /// An unquoted instruction to gain protection from a color population
    /// reads the resolving spell/ability controller and population once
    /// (CR 109.5, 608.2h). Materialized to `Color` at resolution.
    ColorsAmongAtResolution(ObjectFilter),
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct LevelAbility<SA> {
    pub min_level: u32,
    pub max_level: Option<u32>,
    pub power_toughness: Option<(i32, i32)>,
    pub abilities: Vec<SA>,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, Eq, Hash, TagKeyWalk)]
pub enum PresentationKeyword {
    Prowess,
    Firebending(String),
    Toxic(u32),
    Poisonous(u32),
    Afflict(u32),
    Amplify(u32),
    Devour(u32),
    Suspend,
    Recover(String),
    Casualty(u32),
    Soulshift(String),
    Melee,
    Provoke,
    Storm,
    Riot,
    Increment,
    Demonstrate,
}

impl PresentationKeyword {
    pub fn from_legacy_keyword(label: &str) -> Option<Self> {
        let payload = label.trim().strip_prefix("keyword:")?.trim();
        let lower = payload.to_ascii_lowercase();
        if lower == "prowess" {
            return Some(Self::Prowess);
        }
        if lower == "suspend" {
            return Some(Self::Suspend);
        }
        if lower == "melee" {
            return Some(Self::Melee);
        }
        if lower == "storm" { return Some(Self::Storm); }
        if lower == "riot" { return Some(Self::Riot); }
        if lower == "demonstrate" { return Some(Self::Demonstrate); }
        if lower == "increment" { return Some(Self::Increment); }
        if lower == "provoke" {
            return Some(Self::Provoke);
        }
        if let Some(rest) = lower.strip_prefix("firebending ") {
            return Some(Self::Firebending(rest.trim().to_string()));
        }
        if let Some(rest) = lower.strip_prefix("toxic ") {
            return rest.parse().ok().map(Self::Toxic);
        }
        if let Some(rest) = lower.strip_prefix("poisonous ") {
            return rest.parse().ok().map(Self::Poisonous);
        }
        if let Some(rest) = lower.strip_prefix("afflict ") {
            return rest.parse().ok().map(Self::Afflict);
        }
        if let Some(rest) = lower.strip_prefix("amplify ") {
            return rest.parse().ok().map(Self::Amplify);
        }
        if let Some(rest) = lower.strip_prefix("devour ") {
            return rest.parse().ok().map(Self::Devour);
        }
        if let Some(rest) = payload
            .strip_prefix("recover ")
            .or_else(|| payload.strip_prefix("recover—"))
        {
            return Some(Self::Recover(rest.trim().to_string()));
        }
        if let Some(rest) = lower.strip_prefix("casualty ") {
            return rest.parse().ok().map(Self::Casualty);
        }
        if let Some(rest) = payload.strip_prefix("soulshift ") {
            return Some(Self::Soulshift(rest.trim().to_string()));
        }
        None
    }

    pub fn display(&self) -> String {
        match self {
            Self::Prowess => "Prowess".to_string(),
            Self::Firebending(amount) => format!("Firebending {amount}"),
            Self::Toxic(amount) => format!("Toxic {amount}"),
            Self::Poisonous(amount) => format!("Poisonous {amount}"),
            Self::Afflict(amount) => format!("Afflict {amount}"),
            Self::Amplify(amount) => format!("Amplify {amount}"),
            Self::Devour(amount) => format!("Devour {amount}"),
            Self::Suspend => "Suspend".to_string(),
            // A non-mana recover cost follows an em dash (CR 702.59a).
            Self::Recover(cost) if cost.is_empty() => "Recover".to_string(),
            Self::Recover(cost) if !cost.starts_with('{') => format!("Recover—{cost}"),
            Self::Recover(cost) => format!("Recover {cost}"),
            Self::Casualty(power) => format!("Casualty {power}"),
            Self::Soulshift(amount) => format!("Soulshift {amount}"),
            Self::Melee => "Melee".to_string(),
            Self::Provoke => "Provoke".to_string(),
            Self::Storm => "Storm".to_string(),
            Self::Riot => "Riot".to_string(),
            Self::Demonstrate => "Demonstrate".to_string(),
            Self::Increment => "Increment".to_string(),
        }
    }

    pub fn matches_name(&self, name: &str) -> bool {
        let lower = name.trim().to_ascii_lowercase();
        matches!(
            (self, lower.as_str()),
            (Self::Prowess, "prowess")
                | (Self::Suspend, "suspend")
                | (Self::Firebending(_), "firebending")
                | (Self::Toxic(_), "toxic")
                | (Self::Poisonous(_), "poisonous")
                | (Self::Afflict(_), "afflict")
                | (Self::Amplify(_), "amplify")
                | (Self::Devour(_), "devour")
                | (Self::Recover(_), "recover")
                | (Self::Casualty(_), "casualty")
                | (Self::Soulshift(_), "soulshift")
                | (Self::Melee, "melee")
                | (Self::Provoke, "provoke")
                | (Self::Storm, "storm")
                | (Self::Riot, "riot")
                | (Self::Increment, "increment")
                | (Self::Demonstrate, "demonstrate")
        )
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, TagKeyWalk)]
pub enum ActivatedPresentationLabel {
    Throw,
    ThrowEllipsis,
    Boast,
    Exhaust,
    Renew,
    Channel,
    Cohort,
    Teleport,
    Transmute,
}

impl ActivatedPresentationLabel {
    pub fn from_label(label: &str) -> Option<Self> {
        let trimmed = label.trim();
        if trimmed.eq_ignore_ascii_case("Throw ...") || trimmed.eq_ignore_ascii_case("Throw...") {
            return Some(Self::ThrowEllipsis);
        }
        if trimmed.eq_ignore_ascii_case("Throw") {
            return Some(Self::Throw);
        }
        let head = trimmed.split_whitespace().next().unwrap_or(trimmed);
        match head.to_ascii_lowercase().as_str() {
            "boast" => Some(Self::Boast),
            "exhaust" => Some(Self::Exhaust),
            "renew" => Some(Self::Renew),
            "channel" => Some(Self::Channel),
            "cohort" => Some(Self::Cohort),
            "teleport" => Some(Self::Teleport),
            "transmute" => Some(Self::Transmute),
            _ => None,
        }
    }

    pub fn display(self) -> &'static str {
        match self {
            Self::Throw => "Throw",
            Self::ThrowEllipsis => "Throw ...",
            Self::Boast => "Boast",
            Self::Exhaust => "Exhaust",
            Self::Renew => "Renew",
            Self::Channel => "Channel",
            Self::Cohort => "Cohort",
            Self::Teleport => "Teleport",
            Self::Transmute => "Transmute",
        }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, Eq, Hash, TagKeyWalk)]
pub enum PresentationLabel {
    AbilityWord(String),
    Keyword(PresentationKeyword),
    CaseSolved,
    CaseToSolve,
    Activated(ActivatedPresentationLabel),
}

impl PresentationLabel {
    pub fn from_ability_word(label: impl Into<String>) -> Self {
        let label = label.into();
        let trimmed = label.trim();
        if trimmed.eq_ignore_ascii_case("solved") {
            return Self::CaseSolved;
        }
        if trimmed.eq_ignore_ascii_case("__ironsmith_case_solved") {
            return Self::CaseSolved;
        }
        if trimmed.eq_ignore_ascii_case("to solve") {
            return Self::CaseToSolve;
        }
        if trimmed.eq_ignore_ascii_case("__ironsmith_case_to_solve") {
            return Self::CaseToSolve;
        }
        if let Some(keyword) = PresentationKeyword::from_legacy_keyword(trimmed) {
            return Self::Keyword(keyword);
        }
        if let Some(activated) = ActivatedPresentationLabel::from_label(trimmed) {
            return Self::Activated(activated);
        }
        Self::AbilityWord(trimmed.to_string())
    }

    pub fn display_prefix(&self) -> Option<String> {
        match self {
            Self::AbilityWord(label) if label.trim().is_empty() => None,
            Self::AbilityWord(label) => Some(label.clone()),
            Self::Keyword(keyword) => Some(keyword.display()),
            Self::CaseSolved => Some("Solved".to_string()),
            Self::CaseToSolve => Some("To solve".to_string()),
            Self::Activated(label) => Some(label.display().to_string()),
        }
    }

    pub fn activated_display(&self) -> Option<&'static str> {
        match self {
            Self::Activated(label) => Some(label.display()),
            _ => None,
        }
    }

    pub fn is_keyword(&self, keyword: &str) -> bool {
        matches!(self, Self::Keyword(label) if label.matches_name(keyword))
    }

    pub fn recover_cost(&self) -> Option<&str> {
        match self {
            Self::Keyword(PresentationKeyword::Recover(cost)) => Some(cost.as_str()),
            _ => None,
        }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
/// A triggered ability, over whatever vocabulary the phase using it speaks.
///
/// `C` is the intervening-if condition. Recognition instantiates it with the
/// *recognized* predicate, so a recognizer can record the condition it read
/// without first resolving it; the runtime instantiates it with the resolved
/// [`Condition`], which is what lowering produces. Pinning this to the resolved
/// type is what used to force recognizers to resolve mid-recognition.
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct TriggeredAbility<T, E, C = Condition> {
    pub trigger: T,
    pub effects: ResolutionProgram<E>,
    pub choices: Vec<crate::ChooseSpec>,
    pub intervening_if: Option<C>,
    pub presentation_label: Option<PresentationLabel>,
}

/// Reusable activation-history policies for acquired groups of abilities.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, TagKeyWalk)]
pub enum ActivationGroupRule { Once, Sequential, Exclusive }

/// Gameplay keyword identity, independent of labels or effect resemblance.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, TagKeyWalk)]
pub enum ActivatedAbilityKeyword {
    Equip,
    PowerUp,
    /// The Class designation reached by this level ability (CR 716).
    ClassLevel(u32),
    // Appended identities: cost selectors read the selected ability, never its text.
    Cycling,
    Ninjutsu,
    Boast,
    Exhaust,
    Craft,
    Encore,
    Fortify,
    Grouped { family: u32, group: u32, step: u32, rule: ActivationGroupRule },
}

impl ActivatedAbilityKeyword {
    /// A generic authored group label binds history independently of its
    /// display keyword and independently of any effect text.
    pub fn from_group_label(label: &str) -> Option<Self> {
        let normalized = label.to_ascii_lowercase();
        let words: Vec<_> = normalized.split_whitespace().collect();
        let (family, words) = if let ["family", family, rest @ ..] = words.as_slice() {
            (family.parse().ok()?, rest)
        } else { (0, words.as_slice()) };
        let [policy, "group", group, "step", step] = words else { return None; };
        let rule = match policy.to_ascii_lowercase().as_str() {
            "once" => ActivationGroupRule::Once,
            "sequential" => ActivationGroupRule::Sequential,
            "exclusive" => ActivationGroupRule::Exclusive,
            _ => return None,
        };
        Some(Self::Grouped { family, group: group.parse().ok()?, step: step.parse().ok()?, rule })
    }

    /// The official keyword ability this identity names (CR 702), if any.
    pub fn official_keyword(self) -> Option<&'static str> {
        Some(match self {
            Self::Equip => "equip",
            Self::PowerUp => "power-up",
            Self::ClassLevel(_) | Self::Grouped { .. } => return None,
            Self::Cycling => "cycling",
            Self::Ninjutsu => "ninjutsu",
            Self::Boast => "boast",
            Self::Exhaust => "exhaust",
            Self::Craft => "craft",
            Self::Encore => "encore",
            Self::Fortify => "fortify",
        })
    }

    /// The identity whose official keyword is `word` (the inverse of
    /// [`Self::official_keyword`]).
    pub fn from_official_keyword(word: &str) -> Option<Self> {
        [
            Self::Equip,
            Self::PowerUp,
            Self::Cycling,
            Self::Ninjutsu,
            Self::Boast,
            Self::Exhaust,
            Self::Craft,
            Self::Encore,
            Self::Fortify,
        ]
        .into_iter()
        .find(|keyword| keyword.official_keyword() == Some(word))
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq)]
/// An activated ability, over whatever vocabulary the phase using it speaks.
///
/// `Cond` is the condition gating activation; see [`TriggeredAbility`]. It
/// defaults to the resolved [`Condition`] so the runtime spells this the way it
/// always has.
#[derive(TagKeyWalk)]
pub struct ActivatedAbility<E, C, Cond = Condition> {
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub keyword: Option<ActivatedAbilityKeyword>,
    pub mana_cost: TotalCost<C>,
    pub effects: ResolutionProgram<E>,
    pub choices: Vec<crate::ChooseSpec>,
    pub timing: ActivationTiming,
    pub is_loyalty_ability: bool,
    pub additional_restrictions: Vec<String>,
    pub activation_restrictions: Vec<Cond>,
    pub mana_output: Option<Vec<ManaSymbol>>,
    pub activation_condition: Option<Cond>,
    pub mana_usage_restrictions: Vec<ManaUsageRestriction<E>>,
}

impl<SA, T, E, C, Cond> Ability<SA, T, E, C, Cond>
where
    E: Clone,
    C: CoreCostComponent,
{
    pub fn with_designation(mut self, designation: impl Into<String>) -> Self {
        let designation = designation.into().trim().to_ascii_lowercase();
        if !designation.is_empty() && !self.designations.contains(&designation) {
            self.designations.push(designation);
        }
        self
    }

    pub fn has_designation(&self, designation: &str) -> bool {
        self.designations.iter().any(|name| name.eq_ignore_ascii_case(designation))
    }

    pub fn static_ability(effect: SA) -> Self
    where
        SA: crate::functional_zones::StaticAbilityFunctionalZones,
    {
        let functional_zones = effect.default_functional_zones();
        Self {
            kind: AbilityKind::Static(effect),
            designations: Default::default(),
            functional_zones,
        }
    }

    pub fn triggered(trigger: T, effects: impl Into<ResolutionProgram<E>>) -> Self {
        Self {
            kind: AbilityKind::Triggered(TriggeredAbility {
                trigger,
                effects: effects.into(),
                choices: vec![],
                intervening_if: None,
                presentation_label: None,
            }),
            designations: Default::default(),
            functional_zones: vec![Zone::Battlefield],
        }
    }

    pub fn triggered_optional(trigger: T, effects: impl Into<ResolutionProgram<E>>) -> Self {
        Self::triggered(trigger, effects)
    }

    pub fn activated(mana_cost: TotalCost<C>, effects: impl Into<ResolutionProgram<E>>) -> Self {
        Self::activated_with_timing(mana_cost, effects, ActivationTiming::AnyTime)
    }

    pub fn activated_with_timing(
        mana_cost: TotalCost<C>,
        effects: impl Into<ResolutionProgram<E>>,
        timing: ActivationTiming,
    ) -> Self {
        Self {
            kind: AbilityKind::Activated(ActivatedAbility {
                keyword: None,
                mana_cost,
                effects: effects.into(),
                choices: vec![],
                timing,
                is_loyalty_ability: false,
                additional_restrictions: vec![],
                activation_restrictions: vec![],
                mana_output: None,
                activation_condition: None,
                mana_usage_restrictions: vec![],
            }),
            designations: Default::default(),
            functional_zones: vec![Zone::Battlefield],
        }
    }

    pub fn activated_with_costs(
        cost: TotalCost<C>,
        additional_costs: Vec<C>,
        effects: impl Into<ResolutionProgram<E>>,
    ) -> Self {
        let mut costs = cost.costs().to_vec();
        costs.extend(additional_costs);
        Self {
            kind: AbilityKind::Activated(ActivatedAbility {
                keyword: None,
                mana_cost: TotalCost::from_costs(costs),
                effects: effects.into(),
                choices: vec![],
                timing: ActivationTiming::AnyTime,
                is_loyalty_ability: false,
                additional_restrictions: vec![],
                activation_restrictions: vec![],
                mana_output: None,
                activation_condition: None,
                mana_usage_restrictions: vec![],
            }),
            designations: Default::default(),
            functional_zones: vec![Zone::Battlefield],
        }
    }

    pub fn mana(cost: TotalCost<C>, mana: Vec<ManaSymbol>) -> Self {
        let mut costs = cost.costs().to_vec();
        if !costs.iter().any(|c| c.requires_tap()) {
            costs.push(C::tap_cost());
        }
        Self {
            kind: AbilityKind::Activated(ActivatedAbility {
                keyword: None,
                mana_cost: TotalCost::from_costs(costs),
                effects: ResolutionProgram::default(),
                choices: vec![],
                timing: ActivationTiming::AnyTime,
                is_loyalty_ability: false,
                additional_restrictions: vec![],
                activation_restrictions: vec![],
                mana_output: Some(mana),
                activation_condition: None,
                mana_usage_restrictions: vec![],
            }),
            designations: Default::default(),
            functional_zones: vec![Zone::Battlefield],
        }
    }

    pub fn mana_with_effects(cost: TotalCost<C>, effects: impl Into<ResolutionProgram<E>>) -> Self {
        let mut costs = cost.costs().to_vec();
        costs.push(C::tap_cost());
        Self {
            kind: AbilityKind::Activated(ActivatedAbility {
                keyword: None,
                mana_cost: TotalCost::from_costs(costs),
                effects: effects.into(),
                choices: vec![],
                timing: ActivationTiming::AnyTime,
                is_loyalty_ability: false,
                additional_restrictions: vec![],
                activation_restrictions: vec![],
                mana_output: Some(vec![]),
                activation_condition: None,
                mana_usage_restrictions: vec![],
            }),
            designations: Default::default(),
            functional_zones: vec![Zone::Battlefield],
        }
    }

    pub fn basic_land_mana(subtype: Subtype) -> Option<Self> {
        let symbol = match subtype {
            Subtype::Plains => ManaSymbol::White,
            Subtype::Island => ManaSymbol::Blue,
            Subtype::Swamp => ManaSymbol::Black,
            Subtype::Mountain => ManaSymbol::Red,
            Subtype::Forest => ManaSymbol::Green,
            _ => return None,
        };

        Some(Self {
            kind: AbilityKind::Activated(ActivatedAbility::basic_mana(symbol)),
            designations: Default::default(),
            functional_zones: vec![Zone::Battlefield],
        })
    }

    pub fn in_zones(mut self, zones: Vec<Zone>) -> Self {
        self.functional_zones = zones;
        self
    }

    pub fn is_mana_ability(&self) -> bool
    where
        E: crate::library_movement::LibraryMovement,
        C: crate::library_movement::LibraryMovement,
    {
        matches!(&self.kind, AbilityKind::Activated(a) if a.is_mana_ability())
    }

    pub fn functions_in(&self, zone: &Zone) -> bool {
        self.functional_zones.contains(zone)
    }

    /// Translate an ability from one phase's vocabulary into another's.
    ///
    /// `map_condition` is where a recognized intervening-if predicate becomes a
    /// resolved condition, so the resolution happens once, here, on the way out
    /// of recognition — not at each recognizer that read one.
    pub fn try_map<SA2, T2, E2, C2, Cond2, Error>(
        self,
        mut map_static: impl FnMut(SA) -> Result<SA2, Error>,
        mut map_trigger: impl FnMut(T) -> Result<T2, Error>,
        mut map_effect: impl FnMut(E) -> Result<E2, Error>,
        mut map_cost: impl FnMut(C) -> Result<C2, Error>,
        mut map_condition: impl FnMut(Cond) -> Result<Cond2, Error>,
    ) -> Result<Ability<SA2, T2, E2, C2, Cond2>, Error>
    where
        E2: Clone,
    {
        let kind = match self.kind {
            AbilityKind::Static(static_ability) => AbilityKind::Static(map_static(static_ability)?),
            AbilityKind::Triggered(triggered) => AbilityKind::Triggered(TriggeredAbility {
                trigger: map_trigger(triggered.trigger)?,
                effects: triggered.effects.try_map_effects(&mut map_effect)?,
                choices: triggered.choices,
                intervening_if: triggered
                    .intervening_if
                    .map(&mut map_condition)
                    .transpose()?,
                presentation_label: triggered.presentation_label,
            }),
            AbilityKind::Activated(activated) => AbilityKind::Activated(ActivatedAbility {
                keyword: activated.keyword,
                mana_cost: activated.mana_cost.try_map(&mut map_cost)?,
                effects: activated.effects.try_map_effects(&mut map_effect)?,
                choices: activated.choices,
                timing: activated.timing,
                is_loyalty_ability: activated.is_loyalty_ability,
                additional_restrictions: activated.additional_restrictions,
                activation_restrictions: activated
                    .activation_restrictions
                    .into_iter()
                    .map(&mut map_condition)
                    .collect::<Result<Vec<_>, Error>>()?,
                mana_output: activated.mana_output,
                activation_condition: activated
                    .activation_condition
                    .map(&mut map_condition)
                    .transpose()?,
                mana_usage_restrictions: activated
                    .mana_usage_restrictions
                    .into_iter()
                    .map(|restriction| restriction.try_map_effects(&mut map_effect))
                    .collect::<Result<Vec<_>, Error>>()?,
            }),
        };

        Ok(Ability {
            kind,
            designations: self.designations.clone(),
            functional_zones: self.functional_zones,
        })
    }
}

impl<SA, T, E, C, Cond> From<SA> for Ability<SA, T, E, C, Cond>
where
    SA: crate::functional_zones::StaticAbilityFunctionalZones,
    E: Clone,
    C: CoreCostComponent,
{
    fn from(value: SA) -> Self {
        Self::static_ability(value)
    }
}

impl<SA> LevelAbility<SA> {
    pub fn new(min_level: u32, max_level: Option<u32>) -> Self {
        Self {
            min_level,
            max_level,
            power_toughness: None,
            abilities: Vec::new(),
        }
    }

    pub fn with_pt(mut self, power: i32, toughness: i32) -> Self {
        self.power_toughness = Some((power, toughness));
        self
    }

    pub fn with_ability(mut self, ability: SA) -> Self {
        self.abilities.push(ability);
        self
    }

    pub fn with_abilities(mut self, abilities: Vec<SA>) -> Self {
        self.abilities.extend(abilities);
        self
    }

    pub fn applies_at_level(&self, level_count: u32) -> bool {
        level_count >= self.min_level && self.max_level.is_none_or(|max| level_count <= max)
    }
}

impl<T, E: Clone> TriggeredAbility<T, E> {
    pub fn with_targets(mut self, targets: Vec<crate::ChooseSpec>) -> Self {
        self.choices = targets;
        self
    }

    pub fn with_intervening_if(mut self, condition: Condition) -> Self {
        self.intervening_if = Some(condition);
        self
    }
}

/// Reading an activation cap means inspecting resolved conditions, so this is
/// only available once the ability speaks the runtime vocabulary.
impl<E: Clone, C: CoreCostComponent> ActivatedAbility<E, C, Condition> {
    pub fn conditional_mana(mana: ManaSymbol, required_subtypes: Vec<Subtype>) -> Self {
        let mut condition: Option<Condition> = None;
        for subtype in required_subtypes {
            let next = Condition::YouControl(
                ObjectFilter::default()
                    .with_type(CardType::Land)
                    .with_subtype(subtype),
            );
            condition = Some(match condition {
                Some(existing) => Condition::Or(Box::new(existing), Box::new(next)),
                None => next,
            });
        }

        Self {
            keyword: None,
            mana_cost: TotalCost::from_cost(C::tap_cost()),
            effects: ResolutionProgram::default(),
            choices: vec![],
            timing: ActivationTiming::AnyTime,
            is_loyalty_ability: false,
            additional_restrictions: vec![],
            activation_restrictions: vec![],
            mana_output: Some(vec![mana]),
            activation_condition: condition,
            mana_usage_restrictions: vec![],
        }
    }

    pub fn max_activations_per_turn(&self) -> Option<u32> {
        fn min_cap(current: Option<u32>, next: u32) -> Option<u32> {
            Some(current.map_or(next, |existing| existing.min(next)))
        }

        let mut cap = None;
        if self.timing == ActivationTiming::OncePerTurn {
            cap = min_cap(cap, 1);
        }

        if let Some(Condition::MaxActivationsPerTurn(limit)) = self.activation_condition.as_ref() {
            cap = min_cap(cap, *limit);
        }

        for restriction in &self.activation_restrictions {
            if let Condition::MaxActivationsPerTurn(limit) = restriction {
                cap = min_cap(cap, *limit);
            }
        }

        if cap.is_some() {
            return cap;
        }

        self.additional_restrictions
            .iter()
            .find_map(|restriction| parse_activation_max_times_per_turn(restriction))
    }
}

impl<E: Clone, C: CoreCostComponent, Cond> ActivatedAbility<E, C, Cond> {
    pub fn produces_mana(&self) -> bool {
        self.mana_output.is_some()
    }

    pub fn has_targets(&self) -> bool {
        self.choices.iter().any(crate::ChooseSpec::is_target)
    }

    pub fn is_loyalty_ability(&self) -> bool {
        self.is_loyalty_ability || self.mana_cost.has_loyalty_activation_cost()
    }

    /// CR 605.1a: mana production is insufficient when a cost or effect moves
    /// cards to/from a library. All authored self-replacement branches count.
    pub fn moves_library_cards(&self) -> bool
    where
        E: crate::library_movement::LibraryMovement,
        C: crate::library_movement::LibraryMovement,
    {
        use crate::library_movement::LibraryMovement;
        let mut context = crate::library_movement::LibraryMovementContext::default();
        self.mana_cost.inspect_library_movement(&mut context)
            || self.effects.segments.iter().any(|segment| {
                context.inspect_branches(std::iter::once(segment.default_effects.as_slice())
                    .chain(segment.self_replacements.iter().map(|branch| branch.replacement_effects.as_slice())))
            })
    }

    pub fn is_mana_ability(&self) -> bool
    where
        E: crate::library_movement::LibraryMovement,
        C: crate::library_movement::LibraryMovement,
    {
        self.produces_mana() && !self.has_targets() && !self.is_loyalty_ability()
            && !self.moves_library_cards()
    }

    pub fn mana_symbols(&self) -> &[ManaSymbol] {
        self.mana_output.as_deref().unwrap_or(&[])
    }

    pub fn with_targets(mut self, targets: Vec<crate::ChooseSpec>) -> Self {
        self.choices = targets;
        self
    }

    pub fn sorcery_speed(mut self) -> Self {
        self.timing = ActivationTiming::SorcerySpeed;
        self
    }

    pub fn once_per_turn(mut self) -> Self {
        self.timing = ActivationTiming::OncePerTurn;
        self
    }

    pub fn with_condition(mut self, condition: Cond) -> Self {
        self.activation_condition = Some(condition);
        self
    }

    pub fn with_costs(mut self, additional_costs: Vec<C>) -> Self {
        let mut costs = self.mana_cost.costs().to_vec();
        costs.extend(additional_costs);
        self.mana_cost = TotalCost::from_costs(costs);
        self
    }

    pub fn has_tap_cost(&self) -> bool {
        self.mana_cost.payment_branches().flatten().any(|cost| cost.requires_tap())
    }

    pub fn has_sacrifice_self_cost(&self) -> bool {
        self.mana_cost.payment_branches().flatten().any(|cost| cost.is_sacrifice_self())
    }

    pub fn life_cost_amount(&self) -> Option<u32> {
        self.mana_cost.payment_branches().flatten().find_map(|cost| cost.life_amount())
    }

    pub fn is_exhaust_ability(&self) -> bool {
        self.additional_restrictions.iter().any(|restriction| {
            let lower = restriction.to_ascii_lowercase();
            lower.contains("activate each exhaust ability only once")
                || lower.contains("activate this exhaust ability only once")
        })
    }

    /// Whether the ability may be activated by a player who does not control
    /// its source. The string fallback preserves older compiled definitions;
    /// new parses use the typed activator-relative timing variant.
    pub fn allows_any_player_to_activate(&self) -> bool {
        matches!(
            self.timing,
            ActivationTiming::AnyPlayerDuringTheirTurnBeforeEndStep
                | ActivationTiming::AnyPlayerDuringTheirTurn
                | ActivationTiming::AnyTimeByEnchantedCreatureController
                | ActivationTiming::AnyTimeByOpponents
                | ActivationTiming::AnyTimeBySourceOwner
                | ActivationTiming::SorcerySpeedByOpponents
                | ActivationTiming::DeclareAttackersStepByAttackedPlayer
        ) || self.additional_restrictions.iter().any(|restriction| {
                restriction
                    .trim()
                    .to_ascii_lowercase()
                    .starts_with("any player may activate this ability")
            })
    }

    /// "This ability can't be copied." (Gogo, Master of Mimicry): copies of
    /// this activated ability can't be created (CR 101.2: the prohibition
    /// wins over an instruction to copy it). Kept on the ability as its
    /// authored restriction surface.
    pub fn ability_cant_be_copied(&self) -> bool {
        self.additional_restrictions.iter().any(|restriction| {
            let normalized = restriction
                .trim()
                .trim_end_matches('.')
                .replace('’', "'")
                .to_ascii_lowercase();
            matches!(
                normalized.as_str(),
                "this ability can't be copied" | "this ability cant be copied"
            )
        })
    }

    /// Minimum X announced for this activation. Oracle currently expresses
    /// this activated-ability constraint as the standalone sentence
    /// "X can't be 0."; keeping it on the ability lets the decision flow
    /// enforce the restriction while retaining the authored surface.
    pub fn activation_x_minimum(&self) -> u32 {
        if self.additional_restrictions.iter().any(|restriction| {
            let normalized = restriction
                .trim()
                .trim_end_matches('.')
                .replace('’', "'")
                .to_ascii_lowercase();
            matches!(normalized.as_str(), "x can't be 0" | "x cant be 0")
        }) {
            1
        } else {
            0
        }
    }

    pub fn basic_mana(mana: ManaSymbol) -> Self {
        Self {
            keyword: None,
            mana_cost: TotalCost::from_cost(C::tap_cost()),
            effects: ResolutionProgram::default(),
            choices: vec![],
            timing: ActivationTiming::AnyTime,
            is_loyalty_ability: false,
            additional_restrictions: vec![],
            activation_restrictions: vec![],
            mana_output: Some(vec![mana]),
            activation_condition: None,
            mana_usage_restrictions: vec![],
        }
    }

    pub fn mana_with_costs(
        cost: TotalCost<C>,
        additional_costs: Vec<C>,
        mana: Vec<ManaSymbol>,
    ) -> Self {
        let mut costs = cost.costs().to_vec();
        costs.extend(additional_costs);
        Self {
            keyword: None,
            mana_cost: TotalCost::from_costs(costs),
            effects: ResolutionProgram::default(),
            choices: vec![],
            timing: ActivationTiming::AnyTime,
            is_loyalty_ability: false,
            additional_restrictions: vec![],
            activation_restrictions: vec![],
            mana_output: Some(mana),
            activation_condition: None,
            mana_usage_restrictions: vec![],
        }
    }
}

/// Read a per-turn limit from an authored activation restriction.
pub fn parse_activation_max_times_per_turn(restriction: &str) -> Option<u32> {
    let normalized = restriction.to_ascii_lowercase();
    let words: Vec<_> = normalized
        .split_ascii_whitespace()
        .map(|word| word.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '-'))
        .filter(|word| !word.is_empty())
        .collect();
    if words.len() < 4 || !words.contains(&"activate") {
        return None;
    }

    let turn = words.windows(2).position(|pair| pair == ["each", "turn"])?;
    let head = &words[..turn];
    let count_words = match head {
        [prefix @ .., "time" | "times"] => prefix,
        _ => head,
    };
    // Try the full compound before its last word ("twenty one" or "one hundred").
    for i in count_words.len().saturating_sub(2)..count_words.len() {
        let tail = &count_words[i..];
        if let Some((count, used)) = activation_count_prefix(tail)
            && used == tail.len()
        {
            return Some(count);
        }
    }

    // The older free-text form can put a qualifier between the cap and "each turn".
    for (i, phrase) in head.windows(3).enumerate() {
        if phrase == ["no", "more", "than"]
            && let Some((count, _)) = activation_count_prefix(&head[i + 3..])
        {
            return Some(count);
        }
    }
    None
}

fn activation_count_prefix(words: &[&str]) -> Option<(u32, usize)> {
    match words {
        ["once", ..] => Some((1, 1)),
        ["twice", ..] => Some((2, 1)),
        _ => crate::parse_cardinal_words(words),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ChooseSpec, Cost, CounterType};

    // Unit is the no-op effect used only by these model fixtures.
    impl crate::library_movement::LibraryMovement for () {
        fn inspect_library_movement(
            &self,
            _: &mut crate::library_movement::LibraryMovementContext,
        ) -> bool { false }
    }

    #[test]
    fn throw_label_preserves_authored_ellipsis() {
        assert_eq!(
            PresentationLabel::from_ability_word("Throw").display_prefix(),
            Some("Throw".to_string())
        );
        assert_eq!(
            PresentationLabel::from_ability_word("Throw ...").display_prefix(),
            Some("Throw ...".to_string())
        );
    }

    #[test]
    fn activation_limit_keeps_the_whole_count_in_legacy_restrictions() {
        let mut ability = ActivatedAbility::<(), Cost<()>>::basic_mana(ManaSymbol::Green);
        for (words, cap) in [("twenty-one", 21), ("twenty one", 21), ("one hundred", 100)] {
            for prefix in ["Activate only up to", "Activate no more than"] {
                ability.additional_restrictions = vec![format!("{prefix} {words} times each turn.")];
                assert_eq!(ability.max_activations_per_turn(), Some(cap));
            }
        }
    }

    #[test]
    fn targeted_mana_production_is_not_a_mana_ability() {
        let mut ability = ActivatedAbility::<(), Cost<()>>::basic_mana(ManaSymbol::Green);
        ability.choices.push(ChooseSpec::target_player());

        assert!(ability.produces_mana());
        assert!(ability.has_targets());
        assert!(!ability.is_mana_ability());
    }

    #[test]
    fn loyalty_mana_production_is_not_a_mana_ability() {
        let mut flagged = ActivatedAbility::<(), Cost<()>>::basic_mana(ManaSymbol::Green);
        flagged.is_loyalty_ability = true;
        assert!(flagged.produces_mana());
        assert!(flagged.is_loyalty_ability());
        assert!(!flagged.is_mana_ability());

        let mut inferred = ActivatedAbility::<(), Cost<()>>::basic_mana(ManaSymbol::Green);
        inferred.mana_cost = TotalCost::from_cost(Cost::add_counters(CounterType::Loyalty, 1));
        assert!(inferred.is_loyalty_ability());
        assert!(!inferred.is_mana_ability());
    }
}

#[cfg(test)]
mod designation_transport_tests {
    use super::*;
    #[test]
    fn designation_identity_is_exact_through_model_mapping() {
        // Even a static fixture uses an actual core cost component: mapping
        // preserves the ability model's ordinary activation-cost contract.
        let ability: Ability<u8, u8, u8, crate::Cost<()>> = Ability {
            kind: AbilityKind::Static(7),
            designations: vec!["steady craft".into()],
            functional_zones: vec![Zone::Battlefield],
        };
        let mapped = ability.try_map(
            |x| Ok::<_, ()>(u16::from(x)), |x| Ok(u16::from(x)),
            |x| Ok(u16::from(x)), |cost| Ok(cost), |condition| Ok(condition),
        ).unwrap();
        assert!(matches!(mapped.kind, AbilityKind::Static(7u16)));
        assert_eq!(mapped.functional_zones, vec![Zone::Battlefield]);
        assert!(mapped.has_designation("STEADY CRAFT"));
        assert!(!mapped.has_designation("craft"));
        assert!(!mapped.has_designation("steady crafting"));
        #[cfg(feature = "serde")]
        {
            let encoded = serde_json::to_value(&mapped).unwrap();
            let restored: Ability<u16, u16, u16, crate::Cost<()>> =
                serde_json::from_value(encoded.clone()).unwrap();
            assert_eq!(restored, mapped);
            let mut legacy = encoded;
            legacy.as_object_mut().unwrap().remove("designations");
            let restored: Ability<u16, u16, u16, crate::Cost<()>> =
                serde_json::from_value(legacy).unwrap();
            assert!(restored.designations.is_empty());
            assert_eq!(restored.kind, mapped.kind);
            assert_eq!(restored.functional_zones, mapped.functional_zones);
        }
    }
}
