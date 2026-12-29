use crate::tag::TagKeyWalk;

use crate::{
    AlternativeCastingMethod, CardType, CostComponent, ManaCost, ObjectFilter, PlayerFilter,
    SourceReferenceSurface, ThisSpellCostCondition, Zone,
};

#[cfg(feature = "serde")]
fn is_false(value: &bool) -> bool { !*value }

pub trait GrantStaticAbility: Clone + PartialEq {
    fn grant_flash() -> Self;
    fn grant_display(&self) -> String;
    fn grant_has_flash(&self) -> bool;
    /// Whether this payload replaces its own owner's graveyard arrival with exile.
    fn grant_is_source_owner_graveyard_exile(&self) -> bool {
        false
    }
    /// Whether this payload replaces its own arrival in any graveyard with exile.
    fn grant_is_source_any_graveyard_exile(&self) -> bool {
        false
    }
    /// The subtypes this payload adds to its own recipient ("is a Vampire in
    /// addition to its other types"), when that is all it does.
    fn grant_source_added_subtypes(&self) -> Option<Vec<crate::Subtype>> {
        None
    }
}

/// A granted alternative cast whose exact cost is derived from the granted card.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq)]
#[expect(
    clippy::large_enum_variant,
    reason = "derived casting grants preserve typed conditions and costs inline"
)]
#[derive(TagKeyWalk)]
pub enum DerivedAlternativeCast<C> {
    /// Flashback using the card's mana cost plus optional extra cost components.
    FlashbackFromCardManaCost { additional_costs: Vec<C> },
    /// Retrace using the card's mana cost plus discarding a land card.
    RetraceFromCardManaCost,
    /// Blitz using the card's mana cost.
    BlitzFromCardManaCost,
    /// Emerge using the card's mana cost and sacrificing a creature.
    EmergeFromCardManaCost,
    /// Miracle using the card's mana cost reduced by a fixed generic amount.
    MiracleFromCardManaCostReducedBy { reduction: u32 },
    /// Escape using the card's mana cost and exiling N other graveyard cards.
    EscapeFromCardManaCost { exile_count: u32 },
    /// Cast from hand by paying generic mana equal to the card's mana value.
    ManaValueAsGenericFromHand,
    /// Cast from hand by paying life equal to the card's mana value.
    LifeEqualManaValueFromHand {
        usage_limit: Option<GrantUsageLimit>,
    },
    /// Cast from a specified zone by paying life equal to the card's mana value.
    LifeEqualManaValueFromZone {
        zone: Zone,
        usage_limit: Option<GrantUsageLimit>,
    },
    /// Cast from the graveyard using the card's mana cost plus optional extra cost components.
    GraveyardCastFromCardManaCost {
        additional_costs: Vec<C>,
        usage_limit: Option<GrantUsageLimit>,
        condition: Option<ThisSpellCostCondition>,
        exiles_after_resolution: bool,
    },
    /// Madness (CR 702.35a) whose cost is the card's mana cost ("The madness
    /// cost is equal to its mana cost."). Appended for wire compatibility.
    MadnessFromCardManaCost,
    /// Cast from `zone` by paying the card's mana cost plus the extra cost
    /// components ("you may cast creature spells from among cards you own
    /// exiled with this creature by removing three counters from among
    /// creatures you control in addition to paying their other costs",
    /// Dawnhand Dissident; "... from the top of your library by sacrificing
    /// a nonland permanent ...", Into the Pit). Appended for wire
    /// compatibility.
    ZoneCastFromCardManaCost {
        zone: Zone,
        additional_costs: Vec<C>,
    },
    /// Foretell whose cost is the card's mana cost reduced by a fixed
    /// generic amount ("Each nonland card in your hand without foretell has
    /// foretell. Its foretell cost is equal to its mana cost reduced by
    /// {2}.", Dream Devourer; CR 702.143a). Appended for wire compatibility.
    ForetellFromCardManaCostReducedBy { reduction: u32 },
    /// Plot whose cost is the card's mana cost ("The top card of your
    /// library has plot. The plot cost is equal to its mana cost.", Fblthp,
    /// Lost on the Range; CR 702.170a). Appended for wire compatibility.
    PlotFromCardManaCost,
    /// A hand-zone preparation action whose payment comes from each granted
    /// card's printed price; the followup is independent of that payment.
    ExilePreparationFromCardManaCost {
        reduction: u32,
        optional_cast: bool,
        /// Authored preparation identity, independent of payment and event.
        #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
        label: Option<String>,
    },
    /// Beam me up whose cost is the card's mana cost ("Each card in your
    /// graveyard has beam me up. The beam me up cost is equal to that
    /// spell's mana cost.", Scotty, Miracle Worker). `additional_costs` are
    /// the keyword's own non-mana components (returning another creature you
    /// control to its owner's hand), not authored extras. Only instant and
    /// sorcery cards can be cast this way. Appended for wire compatibility.
    BeamMeUpFromCardManaCost {
        additional_costs: Vec<C>,
        /// "<This> can't be beamed up to cast a spell this way": the
        /// returned creature can't be the permanent granting this cast. The
        /// grant binds its own source when it materializes; printed beam me
        /// up and other grants are unaffected.
        #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "std::ops::Not::not"))]
        excludes_grant_source: bool,
    },
}

impl<C> DerivedAlternativeCast<C> {
    pub fn display_name(&self) -> &'static str {
        match self {
            Self::FlashbackFromCardManaCost { .. } => "flashback",
            Self::RetraceFromCardManaCost => "Retrace",
            Self::BlitzFromCardManaCost => "Blitz",
            Self::EmergeFromCardManaCost => "Emerge",
            Self::MiracleFromCardManaCostReducedBy { .. } => "Miracle",
            Self::EscapeFromCardManaCost { .. } => "Escape",
            Self::ManaValueAsGenericFromHand => "Pay mana value",
            Self::LifeEqualManaValueFromHand { .. } => "Pay life equal to mana value",
            Self::LifeEqualManaValueFromZone { .. } => "Pay life equal to mana value",
            Self::GraveyardCastFromCardManaCost { .. } => "Cast from graveyard",
            Self::MadnessFromCardManaCost => "Madness",
            Self::ForetellFromCardManaCostReducedBy { .. } => "Foretell",
            Self::PlotFromCardManaCost => "Plot",
            Self::ExilePreparationFromCardManaCost { .. } => "Delayed casting preparation",
            Self::ZoneCastFromCardManaCost { .. } => "Cast with additional cost",
            Self::BeamMeUpFromCardManaCost { .. } => "Beam me up",
        }
    }

    pub fn usage_limit(&self) -> Option<GrantUsageLimit> {
        match self {
            Self::LifeEqualManaValueFromHand { usage_limit } => *usage_limit,
            Self::LifeEqualManaValueFromZone { usage_limit, .. } => *usage_limit,
            Self::GraveyardCastFromCardManaCost { usage_limit, .. } => *usage_limit,
            _ => None,
        }
    }

    pub fn try_map<C2, Error>(
        self,
        mut map_cost: impl FnMut(C) -> Result<C2, Error>,
    ) -> Result<DerivedAlternativeCast<C2>, Error> {
        Ok(match self {
            Self::FlashbackFromCardManaCost { additional_costs } => {
                DerivedAlternativeCast::FlashbackFromCardManaCost {
                    additional_costs: additional_costs
                        .into_iter()
                        .map(&mut map_cost)
                        .collect::<Result<Vec<_>, _>>()?,
                }
            }
            Self::RetraceFromCardManaCost => DerivedAlternativeCast::RetraceFromCardManaCost,
            Self::BlitzFromCardManaCost => DerivedAlternativeCast::BlitzFromCardManaCost,
            Self::EmergeFromCardManaCost => DerivedAlternativeCast::EmergeFromCardManaCost,
            Self::MiracleFromCardManaCostReducedBy { reduction } => {
                DerivedAlternativeCast::MiracleFromCardManaCostReducedBy { reduction }
            }
            Self::EscapeFromCardManaCost { exile_count } => {
                DerivedAlternativeCast::EscapeFromCardManaCost { exile_count }
            }
            Self::ManaValueAsGenericFromHand => DerivedAlternativeCast::ManaValueAsGenericFromHand,
            Self::LifeEqualManaValueFromHand { usage_limit } => {
                DerivedAlternativeCast::LifeEqualManaValueFromHand { usage_limit }
            }
            Self::LifeEqualManaValueFromZone { zone, usage_limit } => {
                DerivedAlternativeCast::LifeEqualManaValueFromZone { zone, usage_limit }
            }
            Self::GraveyardCastFromCardManaCost {
                additional_costs,
                usage_limit,
                condition,
                exiles_after_resolution,
            } => DerivedAlternativeCast::GraveyardCastFromCardManaCost {
                additional_costs: additional_costs
                    .into_iter()
                    .map(&mut map_cost)
                    .collect::<Result<Vec<_>, _>>()?,
                usage_limit,
                condition,
                exiles_after_resolution,
            },
            Self::MadnessFromCardManaCost => DerivedAlternativeCast::MadnessFromCardManaCost,
            Self::ForetellFromCardManaCostReducedBy { reduction } => {
                DerivedAlternativeCast::ForetellFromCardManaCostReducedBy { reduction }
            }
            Self::PlotFromCardManaCost => DerivedAlternativeCast::PlotFromCardManaCost,
            Self::ExilePreparationFromCardManaCost { reduction, optional_cast, label } =>
                DerivedAlternativeCast::ExilePreparationFromCardManaCost { reduction, optional_cast, label },
            Self::ZoneCastFromCardManaCost {
                zone,
                additional_costs,
            } => DerivedAlternativeCast::ZoneCastFromCardManaCost {
                zone,
                additional_costs: additional_costs
                    .into_iter()
                    .map(&mut map_cost)
                    .collect::<Result<Vec<_>, _>>()?,
            },
            Self::BeamMeUpFromCardManaCost { additional_costs, excludes_grant_source } => {
                DerivedAlternativeCast::BeamMeUpFromCardManaCost {
                    additional_costs: additional_costs
                        .into_iter()
                        .map(&mut map_cost)
                        .collect::<Result<Vec<_>, _>>()?,
                    excludes_grant_source,
                }
            }
        })
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk)]
pub enum GrantUsageLimit {
    OnceEachTurn,
    OnceDuringEachOfYourTurns,
    /// Any number of times, but only during the beneficiary's own turns
    /// ("During your turn, you may play ...").
    DuringYourTurns,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk)]
pub enum SourceExiledManaRiderSurface {
    ConditionalCast,
    InlineCastSpells,
}

/// Oracle-facing surface for a persistent permission tied to cards exiled by
/// the granting source. Runtime identity is carried by `SOURCE_EXILED_TAG`;
/// this value only preserves the authored source noun and plural spell/pool
/// wording.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, Eq, TagKeyWalk)]
pub struct SourceExiledGrantSurface {
    pub source: SourceReferenceSurface,
    pub plural_spell_subject: bool,
    pub generic_card_pool: bool,
    pub generic_cast_this_way_subject: bool,
    /// Newly authored wording only. Absent on previously admitted carriers,
    /// including non-Normal native/artifact grants whose old text is retained.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub mana_rider: Option<SourceExiledManaRiderSurface>,
}

impl<C: CostComponent> DerivedAlternativeCast<C> {
    pub fn flashback_from_cards_mana_cost() -> Self {
        Self::FlashbackFromCardManaCost {
            additional_costs: Vec::new(),
        }
    }

    pub fn blitz_from_cards_mana_cost() -> Self {
        Self::BlitzFromCardManaCost
    }

    pub fn retrace_from_cards_mana_cost() -> Self {
        Self::RetraceFromCardManaCost
    }

    pub fn emerge_from_cards_mana_cost() -> Self {
        Self::EmergeFromCardManaCost
    }

    pub fn escape_from_cards_mana_cost(exile_count: u32) -> Self {
        Self::EscapeFromCardManaCost { exile_count }
    }

    pub fn miracle_from_cards_mana_cost_reduced_by(reduction: u32) -> Self {
        Self::MiracleFromCardManaCostReducedBy { reduction }
    }

    pub fn foretell_from_cards_mana_cost_reduced_by(reduction: u32) -> Self {
        Self::ForetellFromCardManaCostReducedBy { reduction }
    }

    pub fn once_each_turn_graveyard_cast_from_cards_mana_cost(additional_costs: Vec<C>) -> Self {
        Self::once_each_turn_graveyard_cast_from_cards_mana_cost_exiles_after_resolution(
            additional_costs,
            false,
        )
    }

    pub fn once_each_turn_graveyard_cast_from_cards_mana_cost_exiles_after_resolution(
        additional_costs: Vec<C>,
        exiles_after_resolution: bool,
    ) -> Self {
        Self::GraveyardCastFromCardManaCost {
            additional_costs,
            usage_limit: Some(GrantUsageLimit::OnceDuringEachOfYourTurns),
            condition: None,
            exiles_after_resolution,
        }
    }

    pub fn graveyard_cast_from_cards_mana_cost(
        additional_costs: Vec<C>,
        exiles_after_resolution: bool,
    ) -> Self {
        Self::GraveyardCastFromCardManaCost {
            additional_costs,
            usage_limit: None,
            condition: None,
            exiles_after_resolution,
        }
    }

    pub fn life_equal_mana_value_from_hand(usage_limit: Option<GrantUsageLimit>) -> Self {
        Self::LifeEqualManaValueFromHand { usage_limit }
    }

    pub fn life_equal_mana_value_from_zone(
        zone: Zone,
        usage_limit: Option<GrantUsageLimit>,
    ) -> Self {
        Self::LifeEqualManaValueFromZone { zone, usage_limit }
    }

    pub fn graveyard_cast_from_cards_mana_cost_with_condition(
        condition: ThisSpellCostCondition,
        exiles_after_resolution: bool,
    ) -> Self {
        Self::GraveyardCastFromCardManaCost {
            additional_costs: Vec::new(),
            usage_limit: None,
            condition: Some(condition),
            exiles_after_resolution,
        }
    }
}

/// Duration for one-shot grant effects.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk)]
pub enum GrantDuration {
    /// Permanent (for effects that say "gains X" without duration).
    Forever,
    /// Until end of turn.
    UntilEndOfTurn,
    /// Until the controller's next turn begins.
    UntilYourNextTurn,
    /// Until the end of the controller's next turn.
    UntilYourNextTurnEnd,
}

/// What can be granted to a card.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq)]
#[expect(
    clippy::large_enum_variant,
    reason = "grant payloads preserve shared static-ability values inline"
)]
#[derive(TagKeyWalk)]
pub enum Grantable<SA, E, C, Cond> {
    /// Grant a static ability (flash, flying, hexproof, etc.)
    Ability(SA),
    /// Grant an alternative casting method (flashback, escape, etc.)
    AlternativeCast(AlternativeCastingMethod<E, C, Cond>),
    /// Grant an alternative casting method whose exact cost is derived from the card.
    DerivedAlternativeCast(DerivedAlternativeCast<C>),
    /// Grant the ability to play a card from a non-hand zone as if it were in hand.
    PlayFrom,
    /// An optional replacement for a spell's mana cost. This grants no zone
    /// permission. `origin` restricts eligible independently authorized casts;
    /// None applies to every otherwise legal origin (including command).
    /// Appended to preserve the ordinals of all existing grant payloads.
    AlternativePrice {
        /// A conjunction of paid components. Alternative branches require a
        /// separate announced price, rather than an unresolved nested choice.
        costs: Vec<C>,
        origin: Option<Zone>,
    },
}

impl<SA, E, C, Cond> Grantable<SA, E, C, Cond> {
    /// Create a grantable for a static ability.
    pub fn ability(ability: SA) -> Self {
        Self::Ability(ability)
    }

    /// Create a grantable for playing cards from a non-hand zone as if from hand.
    pub fn play_from() -> Self {
        Self::PlayFrom
    }

    pub fn try_map<SA2, E2, C2, Error>(
        self,
        mut map_static: impl FnMut(SA) -> Result<SA2, Error>,
        mut map_effect: impl FnMut(E) -> Result<E2, Error>,
        mut map_cost: impl FnMut(C) -> Result<C2, Error>,
    ) -> Result<Grantable<SA2, E2, C2, Cond>, Error>
    where
        E2: Clone,
        C: Clone,
        C2: CostComponent,
    {
        Ok(match self {
            Self::Ability(ability) => Grantable::Ability(map_static(ability)?),
            Self::AlternativeCast(method) => {
                Grantable::AlternativeCast(method.try_map(&mut map_effect, &mut map_cost)?)
            }
            Self::DerivedAlternativeCast(spec) => {
                Grantable::DerivedAlternativeCast(spec.try_map(&mut map_cost)?)
            }
            Self::PlayFrom => Grantable::PlayFrom,
            Self::AlternativePrice { costs, origin } => Grantable::AlternativePrice {
                costs: costs.into_iter().map(&mut map_cost).collect::<Result<_, _>>()?, origin,
            },
        })
    }
}

impl<SA, E, C, Cond> Grantable<SA, E, C, Cond>
where
    C: CostComponent,
{
    /// Create a grantable for flashback that uses the granted card's mana cost.
    pub fn flashback_from_cards_mana_cost() -> Self {
        Self::DerivedAlternativeCast(DerivedAlternativeCast::flashback_from_cards_mana_cost())
    }

    /// Create a grantable for blitz that uses the granted card's mana cost.
    pub fn blitz_from_cards_mana_cost() -> Self {
        Self::DerivedAlternativeCast(DerivedAlternativeCast::blitz_from_cards_mana_cost())
    }

    /// Create a grantable for retrace that uses the granted card's mana cost.
    pub fn retrace_from_cards_mana_cost() -> Self {
        Self::DerivedAlternativeCast(DerivedAlternativeCast::retrace_from_cards_mana_cost())
    }

    /// Create a grantable for emerge that uses the granted card's mana cost.
    pub fn emerge_from_cards_mana_cost() -> Self {
        Self::DerivedAlternativeCast(DerivedAlternativeCast::emerge_from_cards_mana_cost())
    }

    /// Create a grantable for escape with the given exile count and the granted card's mana cost.
    pub fn escape(exile_count: u32) -> Self {
        Self::DerivedAlternativeCast(DerivedAlternativeCast::escape_from_cards_mana_cost(
            exile_count,
        ))
    }

    /// Create a grantable for miracle whose cost is the granted card's mana cost reduced by a fixed amount.
    pub fn miracle_from_cards_mana_cost_reduced_by(reduction: u32) -> Self {
        Self::DerivedAlternativeCast(
            DerivedAlternativeCast::miracle_from_cards_mana_cost_reduced_by(reduction),
        )
    }

    /// Foretell with the granted card's mana cost reduced by `reduction`.
    pub fn foretell_from_cards_mana_cost_reduced_by(reduction: u32) -> Self {
        Self::DerivedAlternativeCast(
            DerivedAlternativeCast::foretell_from_cards_mana_cost_reduced_by(reduction),
        )
    }

    /// Create a grantable for casting from hand by paying generic mana equal
    /// to the granted card's mana value.
    pub fn mana_value_as_generic_from_hand() -> Self {
        Self::DerivedAlternativeCast(DerivedAlternativeCast::ManaValueAsGenericFromHand)
    }

    /// Create a grantable for casting from hand by paying life equal to
    /// the granted card's mana value.
    pub fn life_equal_mana_value_from_hand(usage_limit: Option<GrantUsageLimit>) -> Self {
        Self::DerivedAlternativeCast(DerivedAlternativeCast::life_equal_mana_value_from_hand(
            usage_limit,
        ))
    }

    pub fn life_equal_mana_value_from_zone(
        zone: Zone,
        usage_limit: Option<GrantUsageLimit>,
    ) -> Self {
        Self::DerivedAlternativeCast(DerivedAlternativeCast::life_equal_mana_value_from_zone(
            zone,
            usage_limit,
        ))
    }

    pub fn once_each_turn_graveyard_cast_from_cards_mana_cost(additional_costs: Vec<C>) -> Self {
        Self::DerivedAlternativeCast(
            DerivedAlternativeCast::once_each_turn_graveyard_cast_from_cards_mana_cost(
                additional_costs,
            ),
        )
    }

    pub fn once_each_turn_graveyard_cast_from_cards_mana_cost_exiles_after_resolution(
        additional_costs: Vec<C>,
        exiles_after_resolution: bool,
    ) -> Self {
        Self::DerivedAlternativeCast(
            DerivedAlternativeCast::once_each_turn_graveyard_cast_from_cards_mana_cost_exiles_after_resolution(
                additional_costs,
                exiles_after_resolution,
            ),
        )
    }

    pub fn graveyard_cast_from_cards_mana_cost(
        additional_costs: Vec<C>,
        exiles_after_resolution: bool,
    ) -> Self {
        Self::DerivedAlternativeCast(DerivedAlternativeCast::graveyard_cast_from_cards_mana_cost(
            additional_costs,
            exiles_after_resolution,
        ))
    }

    pub fn graveyard_cast_from_cards_mana_cost_with_condition(
        condition: ThisSpellCostCondition,
        exiles_after_resolution: bool,
    ) -> Self {
        Self::DerivedAlternativeCast(
            DerivedAlternativeCast::graveyard_cast_from_cards_mana_cost_with_condition(
                condition,
                exiles_after_resolution,
            ),
        )
    }
}

impl<SA, E, C, Cond> Grantable<SA, E, C, Cond>
where
    SA: GrantStaticAbility,
    E: Clone,
    C: CostComponent,
    Cond: Clone,
{
    /// Get a display string for this grantable.
    pub fn display(&self) -> String {
        match self {
            Self::Ability(a) => a.grant_display(),
            // "Creature cards in your graveyard have sneak {3}{B}" (Ninja
            // Teen): a granted keyword cost reads with its mana cost.
            Self::AlternativeCast(m) => match m.mana_cost() {
                Some(cost)
                    if m.keyword()
                        == Some(crate::alternative_cast_model::AlternativeCastKeyword::Sneak) =>
                {
                    format!("{} {}", m.name(), cost.to_oracle())
                }
                // "Each Lesson card in your graveyard has flashback {1}"
                // (Iroh, Grand Lotus): a granted flashback with its own cost.
                Some(cost)
                    if matches!(
                        m,
                        crate::alternative_cast_model::AlternativeCastingMethod::Flashback { .. }
                    ) || m.keyword()
                        == Some(crate::alternative_cast_model::AlternativeCastKeyword::Warp) =>
                {
                    format!("{} {}", m.name(), cost.to_oracle())
                }
                _ => m.name().to_string(),
            },
            Self::DerivedAlternativeCast(spec) => spec.display_name().to_string(),
            Self::PlayFrom => "play from zone".to_string(),
            Self::AlternativePrice { .. } => "alternative spell price".to_string(),
        }
    }
}

/// A grant specification describing what to grant and to whom.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct GrantSpec<SA, E, C, Cond> {
    /// What to grant (ability or alternative casting method).
    pub grantable: Grantable<SA, E, C, Cond>,
    /// Filter for cards that receive this grant.
    pub filter: ObjectFilter,
    /// The zone where this grant applies.
    pub zone: Zone,
    /// Additional origins belonging to the same permission and use identity.
    /// Each origin receives the same filter; explicit zone constraints are rebound.
    pub additional_zones: Vec<Zone>,
    /// Which player may use the grant when rendered or applied statically.
    pub beneficiary: PlayerFilter,
    /// How often this permission may be used from the same source.
    pub usage_limit: Option<GrantUsageLimit>,
    /// Total plays shared by all cards under a resolving effect's permission.
    #[cfg_attr(feature = "serde", serde(default))]
    pub max_plays: Option<u32>,
    /// Static abilities granted to a spell as it is cast using this permission.
    pub cast_this_way_grants: Vec<SA>,
    /// Noncopiable recipient abilities retained until the played/cast permanent leaves.
    /// Unlike cast_this_way_grants these do not expire at the end of the turn.
    #[cfg_attr(feature = "serde", serde(default = "Vec::new"))]
    pub permanent_this_way_grants: Vec<SA>,
    /// An optional narrower filter for the spell that receives
    /// `cast_this_way_grants`. The permission itself continues to use
    /// `filter`, which matters for permissions that include lands or
    /// noncreature spells but only modify creature spells cast this way.
    pub cast_this_way_filter: Option<ObjectFilter>,
    /// Reflexive instruction triggered only when this exact permission completes a play/cast.
    pub on_use_effects: Vec<E>,
    /// This reader belongs to the typed definition-pair admission path.
    /// Older source-wide readers remain outside that supported scope.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "is_false"))]
    pub requires_linked_exile_pair: bool,
    /// "Once during each of your turns, you may play a land or cast a spell
    /// from among the cards exiled with this permanent without paying its
    /// mana cost." (Hauken's Insight): an `AlternativeCast` permission also
    /// lets its beneficiary play land cards from the same pool. Both are one
    /// permission (one identity), so they share one use budget.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "is_false"))]
    pub land_play_companion: bool,
    /// This static ability also entitles its current beneficiary to inspect
    /// each exact paired exile member. Once entitled, that player retains
    /// inspection subject to CR 406.3, independently of play authority.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "is_false"))]
    pub may_look_at_linked_exile: bool,
    /// Applies only while paying to cast through this exact permission.
    /// A non-normal mode requires an exact permission selection/receipt.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "crate::value_model::ManaSpendMode::is_normal"))]
    pub cast_mana_spend_mode: crate::value_model::ManaSpendMode,
    /// Exact definition-local exile producer paired with this static reader.
    /// Runtime membership also requires the current rules-text acquisition.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub linked_exile_pair: Option<crate::LinkedExilePair>,
    /// A compiler-proved Class reader belongs to the enclosing rules text,
    /// reached through the matching level's source-only static grant.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub linked_exile_class_level: Option<u32>,
    /// Presentation metadata for a persistent source-linked exile grant.
    pub source_exiled_surface: Option<SourceExiledGrantSurface>,
    /// Only the current top card of the beneficiary's library is permitted.
    /// This is authoritative action scope, not just an enumeration shortcut.
    pub top_card_only: bool,
    /// This exact play-from permission supplies instant-speed timing.
    pub instant_timing: bool,
    /// A resolving permission also lets its fixed beneficiary privately inspect each current top.
    pub may_look_at_top: bool,
    /// Complete surface retained only by strict filtered-zone or price productions.
    /// Execution uses the typed filter, origin, timing and use-limit fields.
    #[cfg_attr(feature = "serde", serde(default))]
    pub filtered_zone_surface: Option<String>,
    /// "if you spend N or less mana to cast it" (custom permission rider):
    /// this permission allows the cast only while the spell's total mana cost
    /// is at most N once that total is determined (CR 601.2f).
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub cast_max_total_mana: Option<u32>,
}

/// A filter naming exactly the cards exiled with the granting source (any
/// card type), as opposed to a narrower spell subset of that pool.
fn is_source_exiled_card_pool(filter: &ObjectFilter) -> bool {
    let mut normalized = filter.clone();
    normalized.zone = None;
    let Some(index) = normalized
        .tagged_constraints
        .iter()
        .position(|constraint| constraint.tag.as_str() == crate::tag::SOURCE_EXILED_TAG)
    else {
        return false;
    };
    normalized.tagged_constraints.remove(index);
    normalized == ObjectFilter::default()
}

impl<SA, E, C, Cond> GrantSpec<SA, E, C, Cond> {
    /// Create a new grant specification.
    pub fn new(grantable: Grantable<SA, E, C, Cond>, filter: ObjectFilter, zone: Zone) -> Self {
        Self {
            grantable,
            filter,
            zone,
            additional_zones: Vec::new(),
            beneficiary: PlayerFilter::You,
            usage_limit: None,
            max_plays: None,
            cast_this_way_grants: Vec::new(),
            permanent_this_way_grants: Vec::new(),
            cast_this_way_filter: None,
            on_use_effects: Vec::new(),
            requires_linked_exile_pair: false,
            land_play_companion: false,
            may_look_at_linked_exile: false,
            cast_mana_spend_mode: crate::value_model::ManaSpendMode::Normal,
            linked_exile_pair: None,
            linked_exile_class_level: None,
            source_exiled_surface: None,
            top_card_only: false,
            instant_timing: false,
            may_look_at_top: false,
            filtered_zone_surface: None,
            cast_max_total_mana: None,
        }
    }

    pub fn try_map<SA2, E2, C2, Error>(
        self,
        mut map_static: impl FnMut(SA) -> Result<SA2, Error>,
        mut map_effect: impl FnMut(E) -> Result<E2, Error>,
        mut map_cost: impl FnMut(C) -> Result<C2, Error>,
    ) -> Result<GrantSpec<SA2, E2, C2, Cond>, Error>
    where
        E2: Clone,
        C: Clone,
        C2: CostComponent,
    {
        Ok(GrantSpec {
            grantable: self
                .grantable
                .try_map(&mut map_static, &mut map_effect, &mut map_cost)?,
            filter: self.filter,
            zone: self.zone,
            additional_zones: self.additional_zones,
            beneficiary: self.beneficiary,
            usage_limit: self.usage_limit,
            max_plays: self.max_plays,
            cast_this_way_grants: self
                .cast_this_way_grants
                .into_iter()
                .map(&mut map_static)
                .collect::<Result<Vec<_>, _>>()?,
            permanent_this_way_grants: self
                .permanent_this_way_grants
                .into_iter()
                .map(&mut map_static)
                .collect::<Result<Vec<_>, _>>()?,
            cast_this_way_filter: self.cast_this_way_filter,
            on_use_effects: self.on_use_effects.into_iter().map(&mut map_effect).collect::<Result<_, _>>()?,
            requires_linked_exile_pair: self.requires_linked_exile_pair,
            land_play_companion: self.land_play_companion,
            may_look_at_linked_exile: self.may_look_at_linked_exile,
            cast_mana_spend_mode: self.cast_mana_spend_mode,
            linked_exile_pair: self.linked_exile_pair,
            linked_exile_class_level: self.linked_exile_class_level,
            source_exiled_surface: self.source_exiled_surface,
            top_card_only: self.top_card_only,
            instant_timing: self.instant_timing,
            may_look_at_top: self.may_look_at_top,
            filtered_zone_surface: self.filtered_zone_surface,
            cast_max_total_mana: self.cast_max_total_mana,
        })
    }

    /// Concrete origin scopes share their owning permission identity at runtime.
    /// FromZone alternative costs keep the same payment but use the concrete
    /// origin; a library-top restriction never constrains a hand alternative.
    pub fn zone_specs(&self) -> Vec<Self>
    where SA: Clone, E: Clone, C: Clone, Cond: Clone {
        let mut zones = vec![self.zone];
        for zone in &self.additional_zones { if !zones.contains(zone) { zones.push(*zone); } }
        let multiple = zones.len() > 1;
        let specs: Vec<Self> = zones.into_iter().map(|zone| {
            let mut spec = self.clone(); spec.additional_zones.clear(); spec.zone = zone;
            if multiple {
                spec.filter.zone = Some(zone);
                spec.top_card_only &= zone == Zone::Library;
                spec.may_look_at_top &= zone == Zone::Library;
                if let Grantable::AlternativeCast(AlternativeCastingMethod::FromZone {zone: method_zone, ..}) = &mut spec.grantable {
                    *method_zone = zone;
                }
            }
            spec
        }).collect();
        if !self.land_play_companion || !matches!(self.grantable, Grantable::AlternativeCast(_)) {
            return specs;
        }
        // "play a land or cast a spell from among ...": the same permission
        // (same identity and use budget) also plays the pool's land cards.
        specs.into_iter().flat_map(|spec| {
            let mut land = spec.clone();
            land.land_play_companion = false;
            land.grantable = Grantable::PlayFrom;
            land.filter.excluded_card_types.retain(|card_type| *card_type != CardType::Land);
            land.filter.card_types = vec![CardType::Land];
            land.cast_this_way_grants.clear();
            land.cast_this_way_filter = None;
            let mut cast = spec;
            cast.land_play_companion = false;
            [cast, land]
        }).collect()
    }

    pub fn with_top_card_only(mut self) -> Self { self.top_card_only = true; self }
    pub fn with_instant_timing(mut self) -> Self { self.instant_timing = true; self }

    /// Return a copy of this grant specification with an explicit beneficiary.
    pub fn with_beneficiary(mut self, beneficiary: PlayerFilter) -> Self {
        self.beneficiary = beneficiary;
        self
    }

    pub fn with_max_plays(mut self, max_plays: u32) -> Self {
        self.max_plays = Some(max_plays);
        self
    }

    pub fn with_usage_limit(mut self, usage_limit: GrantUsageLimit) -> Self {
        self.usage_limit = Some(usage_limit);
        self
    }

    pub fn with_cast_this_way_grant(mut self, ability: SA) -> Self {
        self.cast_this_way_grants.push(ability);
        self
    }

    pub fn with_cast_this_way_filter(mut self, filter: ObjectFilter) -> Self {
        self.cast_this_way_filter = Some(filter);
        self
    }

    pub fn with_source_exiled_surface(mut self, surface: SourceExiledGrantSurface) -> Self {
        self.source_exiled_surface = Some(surface);
        self
    }

    /// Create a grant spec for playing cards from your graveyard.
    pub fn play_from_graveyard() -> Self {
        Self::new(
            Grantable::play_from(),
            ObjectFilter::default(),
            Zone::Graveyard,
        )
    }

    /// Create a grant spec for playing lands from your graveyard.
    pub fn play_lands_from_graveyard() -> Self {
        Self::new(
            Grantable::play_from(),
            ObjectFilter::default().with_type(CardType::Land),
            Zone::Graveyard,
        )
    }
}

impl<SA, E, C, Cond> GrantSpec<SA, E, C, Cond>
where
    SA: GrantStaticAbility,
{
    /// Create a grant spec for flash to spells in hand.
    pub fn flash_to_spells() -> Self {
        Self::flash_to_spells_matching(ObjectFilter::nonland())
    }

    /// Create a grant spec for flash to matching spells in hand.
    pub fn flash_to_spells_matching(filter: ObjectFilter) -> Self {
        Self {
            grantable: Grantable::Ability(SA::grant_flash()),
            filter,
            zone: Zone::Hand,
            additional_zones: Vec::new(),
            beneficiary: PlayerFilter::You,
            usage_limit: None,
            max_plays: None,
            cast_this_way_grants: Vec::new(),
            permanent_this_way_grants: Vec::new(),
            cast_this_way_filter: None,
            on_use_effects: Vec::new(),
            requires_linked_exile_pair: false,
            land_play_companion: false,
            may_look_at_linked_exile: false,
            cast_mana_spend_mode: crate::value_model::ManaSpendMode::Normal,
            linked_exile_pair: None,
            linked_exile_class_level: None,
            source_exiled_surface: None,
            top_card_only: false,
            instant_timing: false,
            may_look_at_top: false,
            filtered_zone_surface: None,
            cast_max_total_mana: None,
        }
    }

    /// Timing of matching spells from any independently authorized origin.
    /// Stack is the proposed spell domain, not a permission to cast from it.
    /// Real zone-limited card grants keep using flash_to_spells_matching.
    pub fn flash_timing_for_spells_matching(mut filter: ObjectFilter) -> Self {
        fn spell_domain(filter: &mut ObjectFilter) {
            if matches!(filter.zone, Some(Zone::Battlefield | Zone::Stack)) { filter.zone = None; }
            filter.stack_kind = None;
            for branch in &mut filter.any_of { spell_domain(branch); }
        }
        spell_domain(&mut filter);
        let mut spec = Self::flash_to_spells_matching(filter);
        spec.zone = Zone::Stack;
        spec
    }

    /// Create a grant spec for flash to noncreature spells in hand.
    pub fn flash_to_noncreature_spells() -> Self {
        Self::flash_to_spells_matching(ObjectFilter::noncreature_spell())
    }
}

impl<SA, E, C, Cond> GrantSpec<SA, E, C, Cond>
where
    E: Clone,
    C: CostComponent,
    Cond: Clone,
{
    /// Create a grant spec for casting matching spells from hand without paying mana cost.
    pub fn cast_from_hand_without_paying_mana_cost_matching(filter: ObjectFilter) -> Self {
        Self::new(
            Grantable::AlternativeCast(AlternativeCastingMethod::alternative_cost(
                "Cast without paying mana cost",
                None,
                Vec::new(),
            )),
            filter,
            Zone::Hand,
        )
    }

    /// Create a grant spec for casting matching spells from hand for a fixed alternative mana cost.
    pub fn cast_from_hand_for_alternative_mana_cost_matching(
        filter: ObjectFilter,
        mana_cost: ManaCost,
    ) -> Self {
        Self::new(
            Grantable::AlternativeCast(AlternativeCastingMethod::alternative_cost(
                "alternative mana cost",
                Some(mana_cost),
                Vec::new(),
            )),
            filter,
            Zone::Hand,
        )
    }
}

impl<SA, E, C, Cond> GrantSpec<SA, E, C, Cond>
where
    C: CostComponent,
{
    /// Create a grant spec for escape to nonland cards in graveyard.
    pub fn escape_to_nonland(exile_count: u32) -> Self {
        Self {
            grantable: Grantable::escape(exile_count),
            filter: ObjectFilter::nonland(),
            zone: Zone::Graveyard,
            additional_zones: Vec::new(),
            beneficiary: PlayerFilter::You,
            usage_limit: None,
            max_plays: None,
            cast_this_way_grants: Vec::new(),
            permanent_this_way_grants: Vec::new(),
            cast_this_way_filter: None,
            on_use_effects: Vec::new(),
            requires_linked_exile_pair: false,
            land_play_companion: false,
            may_look_at_linked_exile: false,
            cast_mana_spend_mode: crate::value_model::ManaSpendMode::Normal,
            linked_exile_pair: None,
            linked_exile_class_level: None,
            source_exiled_surface: None,
            top_card_only: false,
            instant_timing: false,
            may_look_at_top: false,
            filtered_zone_surface: None,
            cast_max_total_mana: None,
        }
    }
}

impl<SA, E, C, Cond> GrantSpec<SA, E, C, Cond>
where
    SA: GrantStaticAbility,
    E: Clone,
    C: CostComponent,
    Cond: Clone,
{
    /// A captured permission sentence can start after the usage limit's
    /// lead-in ("During your turn, you may cast ..."); the limit is part of
    /// the permission, so it stays in the text.
    fn surface_with_usage_lead_in(&self, surface: &str) -> String {
        let lead_in = match self.usage_limit {
            Some(GrantUsageLimit::DuringYourTurns) => Some("During your turn, you may"),
            Some(GrantUsageLimit::OnceEachTurn) => Some("Once each turn, you may"),
            Some(GrantUsageLimit::OnceDuringEachOfYourTurns) => {
                Some("Once during each of your turns, you may")
            }
            None => None,
        };
        if let Some(lead_in) = lead_in
            && let Some(rest) = surface.strip_prefix("You may")
        {
            return format!("{lead_in}{rest}");
        }
        surface.to_string()
    }

    /// Get a display string for this grant specification.
    pub fn display(&self) -> String {
        // A captured permission sentence stands in for the zone, filter, and
        // beneficiary fields; an audit must describe those fields instead.
        if let Some(surface) = crate::semantic_audit::authored(self.filtered_zone_surface.as_deref()) {
            // A captured permission sentence that omits the per-cast extra
            // cost ("You may cast spells from the top of your library" +
            // sacrificing a nonland permanent, Into the Pit) still names it.
            let omits_additional_costs = matches!(
                &self.grantable,
                Grantable::DerivedAlternativeCast(
                    DerivedAlternativeCast::ZoneCastFromCardManaCost { additional_costs, .. }
                ) if !additional_costs.is_empty()
            ) && !surface.contains(" by ")
                && !surface.contains("in addition to");
            // A rider attached after the permission sentence was captured
            // ("If you do, it enters with a finality counter on it").
            if !omits_additional_costs
                && (self.cast_this_way_grants.is_empty()
                    || surface.contains(" this way")
                    || surface.contains("If you do"))
            {
                // The captured sentence can start after the usage limit's
                // lead-in ("During your turn, you may cast ..."); the limit
                // is part of the permission, so keep it in the text.
                return self.surface_with_usage_lead_in(surface);
            }
            return self.display_base();
        }
        // "During your turn, you may cast cards exiled with Azula and you may
        // cast them as though they had flash. Mana of any type can be spent to
        // cast those spells." (Azula, Cunning Usurper)
        if self.instant_timing
            && matches!(self.grantable, Grantable::PlayFrom)
            && self.zone == Zone::Exile
            && matches!(self.beneficiary, PlayerFilter::You)
            && matches!(self.usage_limit, Some(GrantUsageLimit::DuringYourTurns))
            && matches!(
                self.cast_mana_spend_mode,
                crate::value_model::ManaSpendMode::AnyType
            )
            && self.cast_this_way_grants.is_empty()
            && let Some(surface) = self.source_exiled_surface.as_ref()
            && surface.generic_card_pool
        {
            let source = surface.source.display_text();
            let source = if source == "this" { crate::filter_model::this_perm().to_string() } else { source };
            return format!(
                "During your turn, you may cast cards exiled with {source} and you may cast them as though they had flash. Mana of any type can be spent to cast those spells"
            );
        }
        let text = self.display_base();
        // "... without paying their mana costs and as though they had flash"
        // (Aluren): the timing belongs to this free price.
        if self.instant_timing
            && matches!(&self.grantable, Grantable::AlternativePrice { costs, .. } if costs.is_empty())
        {
            return format!("{text} and as though they had flash");
        }
        if self.instant_timing {
            format!("{text}. If you cast a spell this way, you may cast it as though it had flash")
        } else { text }
    }

    fn display_base(&self) -> String {
        // A replacement for a spell's mana cost reads as a casting permission
        // ("You may cast Dragon spells without paying their mana costs").
        if let Grantable::AlternativePrice { costs, .. } = &self.grantable {
            let mut filter = self.filter.clone();
            filter.zone = None;
            if matches!(filter.owner, Some(PlayerFilter::You)) {
                filter.owner = None;
            }
            let subject = unlimited_zone_castable_filter_description(&filter);
            let origin = if self.zone == Zone::Hand { String::new() } else { format!(" from your {}", zone_name(self.zone)) };
            let who = if matches!(self.beneficiary, PlayerFilter::Any) { "Any player" } else { "You" };
            if costs.is_empty() {
                return format!("{who} may cast {subject}{origin} without paying their mana costs");
            }
            let price = costs
                .iter()
                .map(|cost| cost.price_display().trim().trim_end_matches('.').to_string())
                .collect::<Vec<_>>()
                .join(" and ");
            return format!("{who} may cast {subject}{origin} by paying {price} rather than their mana costs");
        }
        // The permission reads as the plain play permission, then names the
        // extra cost paid with each cast through it.
        if let Grantable::DerivedAlternativeCast(DerivedAlternativeCast::ZoneCastFromCardManaCost {
            additional_costs,
            ..
        }) = &self.grantable
            && !additional_costs.is_empty()
        {
            let mut permission = self.clone();
            permission.grantable = Grantable::PlayFrom;
            let base = permission.display_base();
            let costs = additional_costs
                .iter()
                .map(|cost| {
                    let text = cost.display();
                    let text = text.trim().trim_end_matches('.');
                    let lowered = text
                        .chars()
                        .next()
                        .map(|first| format!("{}{}", first.to_lowercase(), &text[first.len_utf8()..]))
                        .unwrap_or_default();
                    [
                        ("sacrifice ", "sacrificing "),
                        ("exile ", "exiling "),
                        ("discard ", "discarding "),
                        ("pay ", "paying "),
                        ("reveal ", "revealing "),
                        ("return ", "returning "),
                        ("tap ", "tapping "),
                        ("remove ", "removing "),
                        ("put ", "putting "),
                    ]
                    .into_iter()
                    .find_map(|(verb, gerund)| {
                        lowered.strip_prefix(verb).map(|rest| format!("{gerund}{rest}"))
                    })
                    .unwrap_or(lowered)
                })
                .collect::<Vec<_>>()
                .join(" and ");
            return format!("{base} by {costs} in addition to paying their other costs");
        }
        fn zone_name(zone: Zone) -> &'static str {
            match zone {
                Zone::Battlefield => "battlefield",
                Zone::Hand => "hand",
                Zone::Library => "library",
                Zone::Graveyard => "graveyard",
                Zone::Exile => "exile",
                Zone::Stack => "stack",
                Zone::Command => "command zone",
                Zone::Ante => "ante",
                Zone::OutsideGame => "outside the game",
            }
        }

        fn list_card_types(types: &[CardType]) -> String {
            let names = types
                .iter()
                .map(|card_type| card_type.to_string().to_ascii_lowercase())
                .collect::<Vec<_>>();
            match names.as_slice() {
                [] => String::new(),
                [one] => one.clone(),
                [left, right] => format!("{left} or {right}"),
                _ => {
                    let Some((last, rest)) = names.split_last() else {
                        return String::new();
                    };
                    format!("{}, or {last}", rest.join(", "))
                }
            }
        }

        fn list_card_types_and_or(types: &[CardType]) -> String {
            let names = types
                .iter()
                .map(|card_type| card_type.to_string().to_ascii_lowercase())
                .collect::<Vec<_>>();
            match names.as_slice() {
                [] => String::new(),
                [one] => one.clone(),
                [left, right] => format!("{left} and/or {right}"),
                _ => {
                    let Some((last, rest)) = names.split_last() else {
                        return String::new();
                    };
                    format!("{}, and/or {last}", rest.join(", "))
                }
            }
        }

        fn is_simple_card_type_filter(filter: &ObjectFilter) -> bool {
            if filter.card_types.is_empty() {
                return false;
            }
            let mut normalized = filter.clone();
            normalized.card_types.clear();
            normalized.zone = None;
            normalized == ObjectFilter::default()
        }

        fn article_for(phrase: &str) -> &'static str {
            match phrase.chars().next().map(|c| c.to_ascii_lowercase()) {
                Some('a' | 'e' | 'i' | 'o' | 'u') => "an",
                _ => "a",
            }
        }

        /// Qualifier words for a hand-card grant ("nonland", "enchantment"),
        /// rendered from the card filter itself rather than the castable-spell
        /// description (which drops "nonland" because spells are never lands).
        fn hand_card_grant_base(filter: &ObjectFilter) -> String {
            let mut base_filter = filter.clone();
            base_filter.zone = None;
            if matches!(base_filter.owner, Some(PlayerFilter::You)) {
                base_filter.owner = None;
            }
            if base_filter == ObjectFilter::default() {
                return String::new();
            }
            let description = base_filter.description();
            let trimmed = description
                .strip_prefix("an ")
                .or_else(|| description.strip_prefix("a "))
                .unwrap_or(description.as_str());
            let trimmed = trimmed
                .strip_suffix(" cards")
                .or_else(|| trimmed.strip_suffix(" card"))
                .or_else(|| trimmed.strip_suffix(" permanents"))
                .or_else(|| trimmed.strip_suffix(" permanent"))
                .unwrap_or(trimmed);
            if trimmed == "card" || trimmed == "cards" {
                String::new()
            } else {
                format!("{trimmed} ")
            }
        }

        fn merged_simple_any_of_card_type_filter(filter: &ObjectFilter) -> Option<ObjectFilter> {
            if filter.any_of.is_empty() {
                return None;
            }
            let mut merged = ObjectFilter::default();
            for branch in &filter.any_of {
                if !is_simple_card_type_filter(branch) || branch.card_types.len() != 1 {
                    return None;
                }
                merged.card_types.push(branch.card_types[0]);
            }
            Some(merged)
        }

        fn castable_filter_description(filter: &ObjectFilter) -> String {
            if *filter == ObjectFilter::noncreature_spell() {
                return "noncreature spells".to_string();
            }
            if filter.subtypes.as_slice() == [crate::Subtype::Aura]
                && filter.ability_markers.len() == 1
                && filter.ability_markers[0].eq_ignore_ascii_case("enchant creature")
            {
                let mut normalized = filter.clone();
                normalized.subtypes.clear();
                normalized.ability_markers.clear();
                if normalized == ObjectFilter::default() {
                    return "Aura spells with enchant creature".to_string();
                }
            }
            if filter.excluded_card_types.contains(&CardType::Land) {
                let mut spell_filter = filter.clone();
                spell_filter
                    .excluded_card_types
                    .retain(|card_type| *card_type != CardType::Land);
                return castable_filter_description(&spell_filter);
            }
            if filter.card_types.as_slice() == [CardType::Creature]
                && let Some(crate::filter_model::Comparison::GreaterThanOrEqual(power)) =
                    filter.power
            {
                let mut normalized = filter.clone();
                normalized.card_types.clear();
                normalized.power = None;
                if normalized == ObjectFilter::default() {
                    return format!("creature spells with power {power} or greater");
                }
            }
            if let Some(merged) = merged_simple_any_of_card_type_filter(filter) {
                return castable_filter_description(&merged);
            }
            if !filter.any_of.is_empty() {
                return filter
                    .any_of
                    .iter()
                    .map(castable_filter_description)
                    .collect::<Vec<_>>()
                    .join(" or ");
            }
            if is_simple_card_type_filter(filter) {
                let permanent_types = [
                    CardType::Artifact,
                    CardType::Creature,
                    CardType::Enchantment,
                    CardType::Planeswalker,
                    CardType::Battle,
                ];
                // A land is never a spell, so every permanent type with or
                // without land is "permanent spells" (Nissa, Worldsoul
                // Speaker; CR 110.4b).
                let spell_types = filter
                    .card_types
                    .iter()
                    .copied()
                    .filter(|card_type| *card_type != CardType::Land)
                    .collect::<Vec<_>>();
                if spell_types.len() == permanent_types.len()
                    && permanent_types.iter().all(|card_type| spell_types.contains(card_type))
                {
                    return "a permanent spell".to_string();
                }
                let type_text = list_card_types(&filter.card_types);
                return format!("{} {type_text} spell", article_for(type_text.as_str()));
            }
            let description = filter.description();
            if description.contains(&format!("card exiled with {}", crate::filter_model::this_perm()))
                && description.contains(" card")
            {
                description.replacen(" card", " spell", 1)
            } else if description.contains("permanent") {
                description.replace("permanent", "spell")
            } else if description.contains("spell") {
                description
            } else if description.contains(" card") {
                description.replacen(" card", " spell", 1)
            } else if let Some((head, qualifier)) = description.split_once(" with ") {
                // "creature spells with mana value 3 or less"
                format!("{head} spells with {qualifier}")
            } else {
                format!("{description} spells")
            }
        }

        fn pluralize_castable_spell_subject(subject: String) -> String {
            if subject.ends_with(" spells") || subject.contains(" spells ") {
                return subject;
            }
            let subject = subject
                .strip_prefix("an ")
                .or_else(|| subject.strip_prefix("a "))
                .unwrap_or(&subject)
                .to_string();
            if let Some(rest) = subject.strip_prefix("spell") {
                return format!("spells{rest}");
            }
            if let Some((head, tail)) = subject.split_once(" spell") {
                return format!("{head} spells{tail}");
            }
            subject
        }

        fn unlimited_zone_castable_filter_description(filter: &ObjectFilter) -> String {
            if !filter.any_of.is_empty() {
                return filter
                    .any_of
                    .iter()
                    .map(unlimited_zone_castable_filter_description)
                    .collect::<Vec<_>>()
                    .join(" or ");
            }
            pluralize_castable_spell_subject(castable_filter_description(filter))
        }

        fn filter_can_include_lands(filter: &ObjectFilter) -> bool {
            if filter.excluded_card_types.contains(&CardType::Land) {
                return false;
            }
            if !filter.card_types.is_empty() && !filter.card_types.contains(&CardType::Land) {
                return false;
            }
            if !filter.all_card_types.is_empty() && !filter.all_card_types.contains(&CardType::Land)
            {
                return false;
            }
            if !filter.any_of.is_empty() {
                return filter.any_of.iter().any(filter_can_include_lands);
            }
            true
        }

        fn cast_this_way_spell_subject(filter: &ObjectFilter) -> String {
            let mut filter = filter.clone();
            if filter.zone == Some(Zone::Graveyard) && filter.owner == Some(PlayerFilter::You) {
                filter.zone = None;
                filter.owner = None;
            }
            let cast_desc = castable_filter_description(&filter);
            if let Some(base) = cast_desc.strip_suffix(" spells") {
                return format!("a {base} spell");
            }
            for pt_clause in [" spells with power ", " spells with toughness "] {
                if let Some((base, _)) = cast_desc.split_once(pt_clause) {
                    return format!("a {base} spell");
                }
            }
            if let Some((base, tail)) = cast_desc.split_once(" spells ") {
                return format!("a {base} spell {tail}");
            }
            if cast_desc.starts_with("a ") || cast_desc.starts_with("an ") {
                return cast_desc;
            }
            "a spell".to_string()
        }

        fn cast_this_way_entered_object_subject(filter: &ObjectFilter) -> Option<String> {
            if filter.card_types.len() != 1 {
                return None;
            }
            match filter.card_types[0] {
                CardType::Artifact
                | CardType::Creature
                | CardType::Enchantment
                | CardType::Planeswalker
                | CardType::Battle => Some(filter.card_types[0].to_string().to_ascii_lowercase()),
                _ => None,
            }
        }

        fn sacrifice_cost_filter_description(filter: &ObjectFilter) -> Option<String> {
            let mut normalized = filter.clone();
            normalized.controller = None;
            normalized.zone = None;
            if !matches!(filter.controller, None | Some(PlayerFilter::You))
                || !is_simple_card_type_filter(&normalized)
            {
                return None;
            }
            let type_text = list_card_types(&normalized.card_types);
            Some(format!("{} {type_text}", article_for(type_text.as_str())))
        }

        fn graveyard_cast_cost_text<C: CostComponent>(additional_costs: &[C]) -> String {
            fn cost_text<C: CostComponent>(cost: &C) -> Option<String> {
                // "by foraging in addition to paying their other costs".
                if cost.display().trim().trim_end_matches('.').eq_ignore_ascii_case("forage") {
                    return Some("foraging".to_string());
                }
                if let Some(amount) = cost.life_amount() {
                    return Some(format!("paying {amount} life"));
                }
                if let Some((count, card_type)) = cost.discard_details() {
                    let count_text = if count == 1 {
                        "a".to_string()
                    } else {
                        crate::cardinal_word(count).unwrap_or_else(|| count.to_string())
                    };
                    let type_prefix = card_type
                        .map(|kind| format!("{} ", kind.to_string().to_ascii_lowercase()))
                        .unwrap_or_default();
                    let noun = if count == 1 { "card" } else { "cards" };
                    return Some(format!("discarding {count_text} {type_prefix}{noun}"));
                }
                if let Some(filter) = cost.sacrifice_filter()
                    && let Some(filter_text) = sacrifice_cost_filter_description(filter)
                {
                    return Some(format!("sacrificing {filter_text}"));
                }
                if let Some((count, card_types)) = cost.exile_from_graveyard_details() {
                    let other = cost.exile_from_graveyard_excludes_source();
                    let count_text = if count == 1 {
                        if other { "another" } else { "a" }.to_string()
                    } else {
                        let number =
                            crate::cardinal_word(count).unwrap_or_else(|| count.to_string());
                        if other {
                            format!("{number} other")
                        } else {
                            number
                        }
                    };
                    let type_text = list_card_types_and_or(card_types);
                    let type_prefix = if type_text.is_empty() {
                        String::new()
                    } else {
                        format!("{type_text} ")
                    };
                    let noun = if count == 1 { "card" } else { "cards" };
                    return Some(format!(
                        "exiling {count_text} {type_prefix}{noun} from your graveyard"
                    ));
                }
                // A cost without a typed reading reads as the gerund of its
                // own imperative display: "removing six counters from among
                // creatures you control in addition to paying its other costs".
                let display = cost.display();
                let display = display.trim().trim_end_matches('.');
                for (verb, gerund) in [
                    ("Remove ", "removing "),
                    ("Tap ", "tapping "),
                    ("Return ", "returning "),
                    ("Put ", "putting "),
                    ("Reveal ", "revealing "),
                    ("Mill ", "milling "),
                ] {
                    if let Some(rest) = display.strip_prefix(verb)
                        && !rest.contains(". ")
                        && !rest.contains(", then ")
                    {
                        let rest = match rest.split_once(' ') {
                            Some((count, tail)) => match count
                                .parse::<u32>()
                                .ok()
                                .and_then(crate::cardinal_word)
                            {
                                Some(word) => format!("{word} {tail}"),
                                None => rest.to_string(),
                            },
                            None => rest.to_string(),
                        };
                        return Some(format!("{gerund}{rest}"));
                    }
                }
                None
            }

            if additional_costs.is_empty() {
                "paying its mana cost".to_string()
            } else if let Some(costs) = additional_costs
                .iter()
                .map(cost_text)
                .collect::<Option<Vec<_>>>()
            {
                format!(
                    "{} in addition to paying its other costs",
                    costs.join(" and ")
                )
            } else {
                format!(
                    "paying its mana cost plus {}",
                    additional_costs
                        .iter()
                        .map(CostComponent::display)
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            }
        }

        fn flashback_filter_description(filter: &ObjectFilter) -> String {
            if filter.any_of.len() == 2 {
                let first = &filter.any_of[0];
                let second = &filter.any_of[1];
                if first.zone == second.zone
                    && first.owner == second.owner
                    && first.controller == second.controller
                    && first.card_types.len() == 1
                    && second.card_types.len() == 1
                    && first.subtypes.is_empty()
                    && second.subtypes.is_empty()
                    && first.supertypes.is_empty()
                    && second.supertypes.is_empty()
                {
                    let mut merged = first.clone();
                    merged.card_types = vec![first.card_types[0], second.card_types[0]];
                    // The grant's own zone and owner ("in your graveyard")
                    // live on the outer filter, not on the type branches.
                    if merged.zone.is_none() {
                        merged.zone = filter.zone;
                    }
                    if merged.owner.is_none() {
                        merged.owner = filter.owner.clone();
                    }
                    // "Each instant and sorcery card ...": the quantifier
                    // distributes over both card types.
                    return merged.description().replacen(" or ", " and ", 1);
                }
            }
            filter.description()
        }

        fn beneficiary_may_prefix(beneficiary: &PlayerFilter) -> String {
            match beneficiary {
                PlayerFilter::Any => "Any player may".to_string(),
                PlayerFilter::You => "You may".to_string(),
                PlayerFilter::NotYou => "Any player other than you may".to_string(),
                PlayerFilter::Opponent => "Opponent may".to_string(),
                PlayerFilter::Teammate => "A teammate may".to_string(),
                PlayerFilter::PlayerToYourLeft => "The player to your left may".to_string(),
                PlayerFilter::OpponentToYourLeft => "The opponent to your left may".to_string(),
                PlayerFilter::Monarch => "The monarch may".to_string(),
                PlayerFilter::PlayerToYourRight => "The player to your right may".to_string(),
                PlayerFilter::Active => "The active player may".to_string(),
                PlayerFilter::Defending => "The defending player may".to_string(),
                PlayerFilter::Attacking => "The attacking player may".to_string(),
                PlayerFilter::DamagedPlayer => "That player may".to_string(),
                PlayerFilter::EffectController => "The player who cast this spell may".to_string(),
                PlayerFilter::Specific(_) => "That player may".to_string(),
                PlayerFilter::MostLifeTied => {
                    "The player with the most life or tied for most life may".to_string()
                }
                PlayerFilter::LowestLifeTied => {
                    "The player with the lowest life or tied for lowest life may".to_string()
                }
                PlayerFilter::MostCardsInHand => {
                    "The player who has the most cards in hand may".to_string()
                }
                PlayerFilter::CastCardTypeThisTurn(card_type) => format!(
                    "Any player who cast one or more {} spells this turn may",
                    card_type.to_string().to_ascii_lowercase()
                ),
                PlayerFilter::TurnHistory(history) => {
                    format!("Any player {} may", history.relative_clause())
                }
                PlayerFilter::AttackedBySourceThisTurn => {
                    "A player this creature attacked this turn may".to_string()
                }
                PlayerFilter::WasDealtDamageBySourceThisGame { .. } => {
                    format!("A player {this_src} has dealt damage to this game may", this_src = crate::filter_model::this_src()).to_string()
                }
                PlayerFilter::WasDealtCombatDamageBySourcesThisGame { .. } => {
                    "A player dealt combat damage this game by a matching source may".to_string()
                }
                PlayerFilter::LostLifeThisTurn { .. } => {
                    "A player who lost life this turn may".to_string()
                }
                PlayerFilter::WasDealtCombatDamageByDistinctSourcesThisTurn { .. } => {
                    "That player may".to_string()
                }
                PlayerFilter::CardsInHandAtLeastMoreThanYou { .. } => "That player may".to_string(),
                PlayerFilter::HasMoreLifeThanYou { .. } => "That player may".to_string(),
                PlayerFilter::OpponentWithMoreControlledObjectsThan { .. } => {
                    "That player may".to_string()
                }
                PlayerFilter::ControlsMost { .. } | PlayerFilter::ControlsFewestTied { .. } | PlayerFilter::OwnsMatchingObject { .. } | PlayerFilter::ControlsMatchingObject { .. } | PlayerFilter::WithMatchingAttachments { .. } | PlayerFilter::MostLifeTiedAmong { .. } | PlayerFilter::QuantityGreaterThanPlayer { .. } => {
                    "That player may".to_string()
                }
                PlayerFilter::OpponentOf(_)
                | PlayerFilter::PlayerToLeftOf(_)
                | PlayerFilter::MaxSpeed { .. } => {
                    "That player may".to_string()
                }
                PlayerFilter::ChosenPlayer => "The chosen player may".to_string(),
                PlayerFilter::TaggedPlayer(_)
                | PlayerFilter::IteratedPlayer
                | PlayerFilter::AliasedOwnerOf(_)
                | PlayerFilter::AliasedControllerOf(_) => "That player may".to_string(),
                PlayerFilter::TargetPlayerOrControllerOfTarget => {
                    "That player or that object's controller may".to_string()
                }
                PlayerFilter::TargetPlayerOrRelatedPlayerOfTarget(relation) => {
                    format!("That player or that object's {} may", relation.noun())
                }
                PlayerFilter::Excluding { .. } => "A player may".to_string(),
                PlayerFilter::Target(_) => "Target player may".to_string(),
                PlayerFilter::AliasedTarget(_) => "That player may".to_string(),
                PlayerFilter::ControllerOf(_) => "That object's controller may".to_string(),
                PlayerFilter::OwnerOf(_) => "That object's owner may".to_string(),
            }
        }

        fn source_exiled_cast_subject(
            filter: &ObjectFilter,
            beneficiary: &PlayerFilter,
            surface: Option<&SourceExiledGrantSurface>,
        ) -> Option<String> {
            if filter.zone != Some(Zone::Exile) {
                return None;
            }

            let mut normalized = filter.clone();
            normalized.zone = None;
            let before_constraints = normalized.tagged_constraints.len();
            normalized.tagged_constraints.retain(|constraint| {
                !(constraint.tag.as_str() == crate::SOURCE_EXILED_TAG
                    && constraint.relation
                        == crate::filter_model::TaggedOpbjectRelation::IsTaggedObject)
            });
            if normalized.tagged_constraints.len() == before_constraints
                || !normalized.tagged_constraints.is_empty()
            {
                return None;
            }

            let owner_words = match normalized.owner.take() {
                None => String::new(),
                Some(PlayerFilter::NotYou)
                    if matches!(beneficiary, PlayerFilter::Any | PlayerFilter::Active) =>
                {
                    "they don't own ".to_string()
                }
                Some(PlayerFilter::NotYou) => "you don't own ".to_string(),
                Some(PlayerFilter::You) => "you own ".to_string(),
                Some(_) => return None,
            };

            let (spell_subject, mut card_subject) = if surface
                .is_some_and(|surface| surface.plural_spell_subject)
            {
                (
                    unlimited_zone_castable_filter_description(&normalized),
                    normalized.description().replace("permanent", "card"),
                )
            } else if normalized == ObjectFilter::default() {
                ("a spell".to_string(), "cards".to_string())
            } else if is_simple_card_type_filter(&normalized) && normalized.card_types.len() == 1 {
                let type_text = normalized.card_types[0].to_string().to_ascii_lowercase();
                (
                    format!("{} {type_text} spell", article_for(type_text.as_str())),
                    format!("{type_text} cards"),
                )
            } else if normalized.excluded_card_types.as_slice() == [CardType::Land] && {
                let mut without_land = normalized.clone();
                without_land.excluded_card_types.clear();
                without_land == ObjectFilter::default()
            } {
                ("a nonland spell".to_string(), "nonland cards".to_string())
            } else {
                return None;
            };
            if surface.is_some_and(|surface| surface.generic_card_pool) {
                card_subject = "cards".to_string();
            }
            let article = if owner_words.is_empty()
                || surface.is_some_and(|surface| surface.generic_card_pool)
            {
                ""
            } else {
                "the "
            };
            let source = surface
                .map(|surface| surface.source.display_text())
                .unwrap_or_else(|| crate::filter_model::this_perm().to_string());
            Some(format!(
                "{spell_subject} from among {article}{card_subject} {owner_words}exiled with {source}"
            ))
        }

        fn simple_ability_marker_spell_subject(filter: &ObjectFilter) -> Option<String> {
            let [marker] = filter.ability_markers.as_slice() else {
                return None;
            };
            let mut normalized = filter.clone();
            normalized.ability_markers.clear();
            normalized
                .excluded_card_types
                .retain(|card_type| *card_type != CardType::Land);
            if normalized != ObjectFilter::default() {
                return None;
            }
            let marker = marker.to_ascii_lowercase();
            Some(format!(
                "spells that have {} {marker} ability",
                article_for(&marker)
            ))
        }

        fn countered_exile_filter_facts(
            filter: &ObjectFilter,
        ) -> Option<(crate::CounterType, Option<PlayerFilter>, bool, ObjectFilter)> {
            let crate::filter_model::CounterConstraint::Typed(counter_type) = filter.with_counter?
            else {
                return None;
            };
            if filter.zone != Some(Zone::Exile) {
                return None;
            }
            // Linked to an exiling source: this permanent's own exile links,
            // or every card "you exiled".
            let is_link = |constraint: &crate::filter_model::TaggedObjectConstraint| {
                matches!(
                    constraint.tag.as_str(),
                    crate::SOURCE_EXILED_TAG | crate::tag::EXILED_BY_YOU_TAG
                ) && constraint.relation
                    == crate::filter_model::TaggedOpbjectRelation::IsTaggedObject
            };
            let source_linked = filter.tagged_constraints.iter().any(is_link);
            let mut normalized = filter.clone();
            let owner = normalized.owner.take();
            normalized.zone = None;
            normalized.with_counter = None;
            normalized
                .tagged_constraints
                .retain(|constraint| !is_link(constraint));
            if !normalized.tagged_constraints.is_empty() {
                return None;
            }
            Some((counter_type, owner, source_linked, normalized))
        }

        fn countered_exile_play_permission(
            filter: &ObjectFilter,
            beneficiary: &PlayerFilter,
            may_prefix: &str,
        ) -> Option<String> {
            let owner_clause = |owner: Option<&PlayerFilter>| match owner {
                Some(PlayerFilter::Opponent) => Some("your opponents own"),
                Some(PlayerFilter::You) => Some("you own"),
                Some(PlayerFilter::NotYou) => Some("you don't own"),
                None => Some(""),
                _ => None,
            };
            let counter_clause = |counter_type: crate::CounterType| {
                format!("{} counters on them", counter_type.description())
            };

            if filter.any_of.is_empty() {
                let (counter_type, owner, source_linked, mut normalized) =
                    countered_exile_filter_facts(filter)?;
                if source_linked {
                    return None;
                }
                let excluded_lands = normalized.excluded_card_types.contains(&CardType::Land);
                normalized
                    .excluded_card_types
                    .retain(|card_type| *card_type != CardType::Land);
                if normalized != ObjectFilter::default() {
                    return None;
                }
                let owner_clause = owner_clause(owner.as_ref())?;
                if !excluded_lands {
                    // Lands stay playable, so the authored surface says
                    // "play cards": "you may play cards you don't own with
                    // stash counters on them from exile" (Tinybones).
                    if owner_clause.is_empty() {
                        // "You may play a card from exile with a discovery
                        // counter on it this turn." (Lara Croft, Tomb Raider)
                        let counter_name = counter_type.description().to_string();
                        let article = if counter_name
                            .chars()
                            .next()
                            .is_some_and(|ch| matches!(ch, 'a' | 'e' | 'i' | 'o' | 'u'))
                        {
                            "an"
                        } else {
                            "a"
                        };
                        return Some(format!(
                            "{may_prefix} play a card from exile with {article} {counter_name} counter on it"
                        ));
                    }
                    return Some(format!(
                        "{may_prefix} play cards {owner_clause} with {} from exile",
                        counter_clause(counter_type)
                    ));
                }
                let owner_clause = if owner_clause.is_empty() {
                    String::new()
                } else {
                    format!(" {owner_clause}")
                };
                return Some(format!(
                    "{may_prefix} cast spells from among cards in exile{owner_clause} with {}",
                    counter_clause(counter_type)
                ));
            }

            if filter.any_of.len() != 2 {
                return None;
            }
            let mut outer = filter.clone();
            outer.any_of.clear();
            if outer != ObjectFilter::default() {
                return None;
            }
            let first = countered_exile_filter_facts(&filter.any_of[0])?;
            let second = countered_exile_filter_facts(&filter.any_of[1])?;
            if first.0 != second.0 || first.1 != second.1 || first.2 != second.2 {
                return None;
            }
            // Unlinked lands-plus-spells over an owned countered exile pool:
            // "play lands and cast spells from among cards you own in exile
            // with <type> counters on them" (Grolnok, the Omnivore).
            if !first.2 {
                let (land_branch, spell_branch) =
                    if first.3.card_types.as_slice() == [CardType::Land] {
                        (&first.3, &second.3)
                    } else if second.3.card_types.as_slice() == [CardType::Land] {
                        (&second.3, &first.3)
                    } else {
                        return None;
                    };
                let mut normalized_spells = spell_branch.clone();
                normalized_spells
                    .excluded_card_types
                    .retain(|card_type| *card_type != CardType::Land);
                if land_branch != &ObjectFilter::default().with_type(CardType::Land)
                    || normalized_spells != ObjectFilter::default()
                {
                    return None;
                }
                let owner_clause = owner_clause(first.1.as_ref())?;
                let owner_clause = if owner_clause.is_empty() {
                    String::new()
                } else {
                    format!(" {owner_clause}")
                };
                return Some(format!(
                    "{may_prefix} play lands and cast spells from among cards{owner_clause} in exile with {}",
                    counter_clause(first.0)
                ));
            }
            let (land_branch, spell_branch) = if first.3.card_types.as_slice() == [CardType::Land] {
                (&first.3, &second.3)
            } else if second.3.card_types.as_slice() == [CardType::Land] {
                (&second.3, &first.3)
            } else {
                return None;
            };
            if land_branch != &ObjectFilter::default().with_type(CardType::Land)
                || filter_can_include_lands(spell_branch)
            {
                return None;
            }
            let exiled_by_you = filter.any_of.iter().any(|branch| {
                branch
                    .tagged_constraints
                    .iter()
                    .any(|constraint| constraint.tag.as_str() == crate::tag::EXILED_BY_YOU_TAG)
            });
            let card_pool = if exiled_by_you || matches!(beneficiary, PlayerFilter::You) {
                "cards you exiled".to_string()
            } else {
                format!("cards exiled with {this_perm}", this_perm = crate::filter_model::this_perm())
            };
            Some(format!(
                "{may_prefix} play lands and cast {} from among {card_pool} that have {}",
                unlimited_zone_castable_filter_description(spell_branch),
                counter_clause(first.0)
            ))
        }

        let mut filter = self.filter.clone();
        filter.zone.get_or_insert(self.zone);
        let filter_desc = filter.description();
        let mut may_prefix = beneficiary_may_prefix(&self.beneficiary);
        if matches!(self.usage_limit, Some(GrantUsageLimit::OnceEachTurn))
            && let Some(rest) = may_prefix.strip_prefix("You may")
        {
            may_prefix = format!("Once each turn, you may{rest}");
        } else if matches!(
            self.usage_limit,
            Some(GrantUsageLimit::OnceDuringEachOfYourTurns)
        ) && let Some(rest) = may_prefix.strip_prefix("You may")
        {
            may_prefix = format!("Once during each of your turns, you may{rest}");
        } else if matches!(self.usage_limit, Some(GrantUsageLimit::DuringYourTurns))
            && let Some(rest) = may_prefix.strip_prefix("You may")
        {
            may_prefix = format!("During your turn, you may{rest}");
        }
        if matches!(self.grantable, Grantable::PlayFrom)
            && self.zone == Zone::OutsideGame
            && self.filter == ObjectFilter::default().owned_by(PlayerFilter::You)
            && self.max_plays == Some(1)
        {
            return format!("{may_prefix} play a card you own from outside the game");
        }
        let cast_this_way_ability_suffix = || {
            if self.cast_this_way_grants.is_empty() {
                return String::new();
            }
            // An added subtype shared by the spell and the permanent (The Tomb
            // of Aclazotz) is spoken once, with the permanent's rider below.
            let grants = self
                .cast_this_way_grants
                .iter()
                .filter(|ability| {
                    ability.grant_source_added_subtypes().is_none_or(|added| {
                        added.is_empty()
                            || !self.permanent_this_way_grants.iter().any(|permanent| {
                                permanent.grant_source_added_subtypes().as_ref() == Some(&added)
                            })
                    })
                })
                .map(GrantStaticAbility::grant_display)
                .collect::<Vec<_>>();
            if grants.is_empty() {
                return String::new();
            }
            let cast_filter = self.cast_this_way_filter.as_ref().unwrap_or(&self.filter);
            let entered_object_filter = if self
                .source_exiled_surface
                .as_ref()
                .is_some_and(|surface| surface.generic_cast_this_way_subject)
            {
                // A generic authored rider such as "If you cast a spell this
                // way, that creature ..." inherits its permanent kind from
                // the permission's subject, not from the word `spell`.
                &self.filter
            } else {
                cast_filter
            };
            let cast_spell_text = || {
                // An authored permission sentence already names what may be
                // cast; its rider reads "If you cast a spell this way".
                // "instant and sorcery spells from your graveyard. If a spell
                // cast this way ..." (Jaya Ballard, The Great Work): a bare
                // card-type union already named what may be cast.
                let bare_type_union = cast_filter.any_of.len() >= 2
                    && cast_filter.any_of.iter().all(|branch| {
                        let mut bare = branch.clone();
                        bare.card_types.clear();
                        bare.zone = None;
                        bare.union_surface = Default::default();
                        branch.card_types.len() == 1 && bare == ObjectFilter::default()
                    });
                if self.filtered_zone_surface.is_some()
                    || self.top_card_only
                    || (bare_type_union && self.zone == Zone::Graveyard)
                    || self
                        .source_exiled_surface
                        .as_ref()
                        .is_some_and(|surface| surface.generic_cast_this_way_subject)
                {
                    "a spell".to_string()
                } else {
                    cast_this_way_spell_subject(cast_filter)
                }
            };
            if self.cast_this_way_grants.len() == 1
                && self.cast_this_way_grants[0].grant_is_source_any_graveyard_exile()
            {
                let spell_text = cast_spell_text();
                return format!(
                    ". If {spell_text} cast this way would be put into a graveyard, exile it instead"
                );
            }
            if self.cast_this_way_grants.len() == 1
                && self.cast_this_way_grants[0].grant_is_source_owner_graveyard_exile()
            {
                let spell_text = cast_spell_text();
                return format!(
                    ". If {spell_text} cast this way would be put into your graveyard, exile it instead"
                );
            }
            if grants.len() == 1 && grants[0].eq_ignore_ascii_case("haste") {
                let spell_text = cast_spell_text();
                return format!(
                    ". If you cast {spell_text} this way, it gains haste until end of turn"
                );
            }
            if grants.len() == 1
                && matches!(
                    grants[0].to_ascii_lowercase().as_str(),
                    "enters tapped" | "this enters tapped"
                )
            {
                if self.filter == ObjectFilter::source() {
                    return ". If you do, it enters tapped".to_string();
                }
                let spell_text = cast_spell_text();
                if let Some(subject) = cast_this_way_entered_object_subject(entered_object_filter) {
                    return format!(
                        ". If you cast {spell_text} this way, that {subject} enters tapped"
                    );
                }
                return format!(". If you cast {spell_text} this way, it enters tapped");
            }
            if grants.len() == 1
                && let Some(rest) = grants[0]
                    .strip_prefix("Enters with ")
                    .or_else(|| grants[0].strip_prefix("enters the battlefield with "))
            {
                let spell_text = cast_spell_text();
                if self.filter.source {
                    return format!(". If you do, it enters with {rest}");
                }
                // "You may cast a creature spell from your graveyard this
                // turn. If you do, it enters with a finality counter on it
                // and is a Vampire in addition to its other types." (The
                // Tomb of Aclazotz): a single-use permission's rider, with
                // the recipient's added subtypes kept on the permanent.
                if self.max_plays == Some(1) && self.usage_limit.is_none() {
                    let added = self
                        .permanent_this_way_grants
                        .iter()
                        .map(GrantStaticAbility::grant_source_added_subtypes)
                        .collect::<Option<Vec<_>>>()
                        .map(|lists| lists.into_iter().flatten().collect::<Vec<_>>());
                    match added {
                        Some(subtypes) if !subtypes.is_empty() => {
                            let names = subtypes
                                .iter()
                                .map(|subtype| subtype.to_string())
                                .collect::<Vec<_>>()
                                .join(" ");
                            return format!(
                                ". If you do, it enters with {rest} and is {} {names} in addition to its other types",
                                article_for(names.as_str())
                            );
                        }
                        Some(_) => return format!(". If you do, it enters with {rest}"),
                        None => {}
                    }
                }
                if let Some(subject) = cast_this_way_entered_object_subject(entered_object_filter) {
                    return format!(
                        ". If you cast {spell_text} this way, that {subject} enters with {rest}"
                    );
                }
                return format!(". If you cast {spell_text} this way, it enters with {rest}");
            }
            format!(". Spells cast this way gain {}", grants.join(" and "))
        };
        // A rider attached after the permission sentence was captured
        // ("If you do, it enters with a finality counter on it").
        if let Some(surface) = crate::semantic_audit::authored(self.filtered_zone_surface.as_deref()) {
            return format!(
                "{}{}",
                self.surface_with_usage_lead_in(surface),
                cast_this_way_ability_suffix()
            );
        }
        let cast_this_way_suffix = || {
            let mut suffix = cast_this_way_ability_suffix();
            let Some(surface) = self.source_exiled_surface.as_ref().and_then(|surface| surface.mana_rider)
                else { return suffix; };
            let (mana, noun) = match self.cast_mana_spend_mode {
                crate::value_model::ManaSpendMode::Normal => return suffix,
                crate::value_model::ManaSpendMode::AnyColor => ("mana", "color"),
                crate::value_model::ManaSpendMode::AnyType => ("mana", "type"),
                crate::value_model::ManaSpendMode::ColorlessAsAnyColor => ("colorless mana", "color"),
            };
            suffix.push_str(&match surface {
                SourceExiledManaRiderSurface::ConditionalCast => format!(". If you cast a spell this way, you may spend {mana} as though it were mana of any {noun} to cast it"),
                // The inline rider reads "any type" only in the passive voice
                // ("and mana of any type can be spent to cast those spells").
                SourceExiledManaRiderSurface::InlineCastSpells
                    if self.cast_mana_spend_mode == crate::value_model::ManaSpendMode::AnyType =>
                {
                    ", and mana of any type can be spent to cast those spells".to_string()
                }
                SourceExiledManaRiderSurface::InlineCastSpells => format!(", and you may spend {mana} as though it were mana of any {noun} to cast those spells"),
            });
            suffix
        };

        // Costless Mayhem (Oscorp Industries): play this card from your
        // graveyard if you discarded it this turn.
        if matches!(self.grantable, Grantable::PlayFrom)
            && self.zone == Zone::Graveyard
            && self.filter
                == ObjectFilter::source().discarded_or_cycled_this_turn_by(PlayerFilter::You)
        {
            return "Mayhem".to_string();
        }
        // "Each nonland card in your graveyard has mayhem. The mayhem cost is
        // equal to its mana cost." (Green Goblin): a graveyard play
        // permission over the cards you discarded this turn, at their own
        // mana cost.
        if matches!(self.grantable, Grantable::PlayFrom)
            && self.zone == Zone::Graveyard
            && !self.filter.source
            && self.filter.discarded_or_cycled_this_turn_by == Some(PlayerFilter::You)
            && self.cast_this_way_grants.is_empty()
            && self.usage_limit.is_none()
        {
            let mut subject = filter.clone();
            subject.discarded_or_cycled_this_turn_by = None;
            let filter_desc = flashback_filter_description(&subject);
            return format!(
                "Each {filter_desc} has mayhem. The mayhem cost is equal to its mana cost"
            );
        }
        if matches!(self.grantable, Grantable::PlayFrom)
            && self.zone == Zone::Graveyard
            && self.filter == ObjectFilter::source()
        {
            // A bare source filter (no nonland exclusion) admits land
            // plays: "play this card", not "cast this card".
            return format!(
                "{may_prefix} play this card from your graveyard{}",
                cast_this_way_suffix()
            );
        }
        if matches!(self.grantable, Grantable::PlayFrom)
            && self.zone == Zone::Exile
            && self.filter == ObjectFilter::source()
        {
            // "You may cast this card from exile" lowers to a bare source
            // permission (unlike the graveyard form, which excludes lands).
            return format!(
                "{may_prefix} cast this card from exile{}",
                cast_this_way_suffix()
            );
        }
        // "Each player may ... cards they exiled with <source> [this turn]":
        // a per-beneficiary pool narrowed by each card's recorded exiler.
        if matches!(self.grantable, Grantable::PlayFrom)
            && self.zone == Zone::Exile
            && matches!(self.beneficiary, PlayerFilter::Any)
            && let Some(surface) = self.source_exiled_surface.as_ref()
            && let Some(this_turn) = self.filter.tagged_constraints.iter().find_map(|constraint| {
                (constraint.relation == crate::filter_model::TaggedOpbjectRelation::IsTaggedObject)
                    .then_some(())
                    .and_then(|()| match constraint.tag.as_str() {
                        crate::tag::SOURCE_EXILED_BY_YOU_TAG => Some(false),
                        crate::tag::SOURCE_EXILED_BY_YOU_THIS_TURN_TAG => Some(true),
                        _ => None,
                    })
            })
        {
            let source = surface.source.display_text();
            let when = if this_turn { " this turn" } else { "" };
            if self.may_look_at_linked_exile {
                return format!("Each player may look at cards they exiled with {source}{when}, and they may play lands and cast spells from among those cards{}",
                    cast_this_way_suffix());
            }
            return format!("Each player may play lands and cast spells from among cards they exiled with {source}{when}{}",
                cast_this_way_suffix());
        }
        // "You may play cards exiled with <source>": the pool admits lands,
        // so the permission is to play, not only to cast.
        if matches!(self.grantable, Grantable::PlayFrom)
            && self.zone == Zone::Exile
            && let Some(surface) = self.source_exiled_surface.as_ref()
            && is_source_exiled_card_pool(&self.filter)
        {
            if self.may_look_at_linked_exile {
                return format!("You may look at cards exiled with {}, and you may play lands and cast spells from among those cards{}",
                    surface.source.display_text(), cast_this_way_suffix());
            }
            if surface.plural_spell_subject {
                return format!("{may_prefix} play lands and cast spells from among cards exiled with {}{}",
                    surface.source.display_text(), cast_this_way_suffix());
            }
            return format!(
                "{may_prefix} play cards exiled with {}{}",
                surface.source.display_text(),
                cast_this_way_suffix()
            );
        }
        if matches!(self.grantable, Grantable::PlayFrom)
            && self.zone == Zone::Exile
            && let Some(cast_subject) = source_exiled_cast_subject(
                &self.filter,
                &self.beneficiary,
                self.source_exiled_surface.as_ref(),
            )
        {
            let prefix = if matches!(self.beneficiary, PlayerFilter::Active)
                || (matches!(self.beneficiary, PlayerFilter::Any)
                    && matches!(self.filter.owner, Some(PlayerFilter::NotYou)))
            {
                "During each player's turn, that player may".to_string()
            } else {
                may_prefix.clone()
            };
            // Lands are played, never cast: "You may play lands from among
            // cards exiled with this enchantment" (Hedonist's Trove).
            if let Some(rest) = cast_subject.strip_prefix("a land spell ") {
                return format!("{prefix} play lands {rest}{}", cast_this_way_suffix());
            }
            // "You may cast spells from among cards exiled with this
            // enchantment. You can't cast more than one spell this way each
            // turn." (Hedonist's Trove): a plural pool with a once-each-turn
            // budget states the budget as its own sentence.
            if matches!(self.usage_limit, Some(GrantUsageLimit::OnceEachTurn))
                && matches!(self.beneficiary, PlayerFilter::You)
                && cast_subject.starts_with("spells ")
                && prefix.starts_with("Once each turn, you may")
            {
                return format!(
                    "You may cast {cast_subject}{}. You can't cast more than one spell this way each turn",
                    cast_this_way_suffix()
                );
            }
            return format!("{prefix} cast {cast_subject}{}", cast_this_way_suffix());
        }
        // "During each of your turns, you may play a land and cast a spell
        // from among cards in graveyards that were put there from libraries
        // this turn" (Coram, the Undertaker): one land and one spell, each
        // from the recently milled pool of every graveyard.
        if matches!(self.grantable, Grantable::PlayFrom)
            && self.zone == Zone::Graveyard
            && self.filter.entered_graveyard_from_library_this_turn
            && self.filter.owner.is_none()
            && matches!(self.beneficiary, PlayerFilter::You)
            && matches!(
                self.usage_limit,
                Some(GrantUsageLimit::OnceDuringEachOfYourTurns)
            )
        {
            let mut rest = self.filter.clone();
            rest.entered_graveyard_from_library_this_turn = false;
            rest.union_surface = Default::default();
            let action = if rest == ObjectFilter::default().with_type(CardType::Land) {
                Some("play a land")
            } else if rest == ObjectFilter::default().without_type(CardType::Land) {
                Some("cast a spell")
            } else {
                None
            };
            if let Some(action) = action {
                return format!(
                    "During each of your turns, you may {action} from among cards in graveyards that were put there from libraries this turn"
                );
            }
        }
        // "You may play Forests from your graveyard" (Titania, Nature's
        // Force): a land subtype narrows the permission.
        if matches!(self.grantable, Grantable::PlayFrom)
            && self.zone == Zone::Graveyard
            && self.filter.card_types.as_slice() == [CardType::Land]
            && let [subtype] = self.filter.subtypes.as_slice()
        {
            let noun = subtype.to_string();
            let noun = if noun.ends_with('s') { noun } else { format!("{noun}s") };
            return format!("{may_prefix} play {noun} from your graveyard{}", cast_this_way_suffix());
        }
        if matches!(self.grantable, Grantable::PlayFrom)
            && self.zone == Zone::Graveyard
            && self.filter.card_types.as_slice() == [CardType::Land]
        {
            return format!(
                "{may_prefix} play lands from your graveyard{}",
                cast_this_way_suffix()
            );
        }
        if matches!(self.grantable, Grantable::PlayFrom)
            && self.zone == Zone::Graveyard
            && self.filter == ObjectFilter::default()
        {
            return format!(
                "{may_prefix} play lands and cast spells from your graveyard{}",
                cast_this_way_suffix()
            );
        }
        if matches!(self.grantable, Grantable::PlayFrom)
            && self.zone == Zone::Graveyard
            && self.filter.surveilled_this_turn
        {
            return format!(
                "{may_prefix} play lands and cast spells from among cards in your graveyard you've surveilled this turn"
            );
        }
        if matches!(self.grantable, Grantable::PlayFrom)
            && self.zone == Zone::Graveyard
            && !filter_can_include_lands(&self.filter)
        {
            // The graveyard's owner is stated by the origin phrase, not the
            // spell subject: "from your graveyard" / "from any graveyard".
            let any_graveyard = matches!(self.filter.owner, Some(PlayerFilter::Any));
            let mut subject_filter = self.filter.clone();
            if matches!(subject_filter.owner, Some(PlayerFilter::You | PlayerFilter::Any)) {
                subject_filter.owner = None;
            }
            // "instant and sorcery spells from the top of your graveyard"
            // (Bösium Strip): a bare two-type union reads as one plural noun.
            let bare_type_union = (self.filter.any_of.len() == 2)
                .then(|| {
                    self.filter
                        .any_of
                        .iter()
                        .map(|branch| {
                            let [card_type] = branch.card_types.as_slice() else {
                                return None;
                            };
                            let mut bare = branch.clone();
                            bare.card_types.clear();
                            bare.zone = None;
                            bare.union_surface = Default::default();
                            (bare == ObjectFilter::default()).then(|| card_type.name())
                        })
                        .collect::<Option<Vec<_>>>()
                })
                .flatten();
            let spell_subject = if let Some(names) = bare_type_union {
                format!("{} spells", names.join(" and "))
            } else if subject_filter.source {
                // A card's permission to cast itself (CR 601.3): "this card".
                "this card".to_string()
            } else if self.max_plays == Some(1) && self.usage_limit.is_none() {
                // One spell in all: "You may cast a creature spell from your
                // graveyard this turn" (Chainer, Nightmare Adept).
                castable_filter_description(&subject_filter)
            } else {
                simple_ability_marker_spell_subject(&subject_filter)
                    .unwrap_or_else(|| unlimited_zone_castable_filter_description(&subject_filter))
            };
            // "from the top of your graveyard" (Bösium Strip): only the
            // topmost graveyard card is castable.
            let origin = if self.top_card_only {
                "from the top of your graveyard"
            } else if any_graveyard {
                "from any graveyard"
            } else {
                "from your graveyard"
            };
            return format!(
                "{may_prefix} cast {spell_subject} {origin}{}",
                cast_this_way_suffix()
            );
        }
        if matches!(self.grantable, Grantable::PlayFrom)
            && self.zone == Zone::Exile
            && let Some(permission) =
                countered_exile_play_permission(&self.filter, &self.beneficiary, &may_prefix)
        {
            return format!("{permission}{}", cast_this_way_suffix());
        }
        if matches!(self.grantable, Grantable::PlayFrom)
            && self.zone == Zone::Library
            && self.filter == ObjectFilter::default()
        {
            return format!(
                "{may_prefix} play lands and cast spells from the top of your library{}",
                cast_this_way_suffix()
            );
        }
        if matches!(self.grantable, Grantable::PlayFrom)
            && self.zone == Zone::Library
            && self.filter.card_types.as_slice() == [CardType::Land]
        {
            return format!(
                "{may_prefix} play lands from the top of your library{}",
                cast_this_way_suffix()
            );
        }
        if matches!(self.grantable, Grantable::PlayFrom)
            && self.zone == Zone::Library
            && matches!(self.usage_limit, Some(GrantUsageLimit::OnceEachTurn))
            && self.filter.excluded_card_types.as_slice() == [CardType::Land]
            && self.filter.tagged_constraints.iter().any(|constraint| {
                constraint.tag.as_str() == crate::SOURCE_EXILED_TAG
                    && constraint.relation
                        == crate::filter_model::TaggedOpbjectRelation::SharesCardType
            })
        {
            return format!(
                "{may_prefix} cast a spell from the top of your library if it shares a card type with a card exiled with {this_perm}{}",
                cast_this_way_suffix()
            , this_perm = crate::filter_model::this_perm());
        }
        if matches!(self.grantable, Grantable::PlayFrom)
            && self.zone == Zone::Library
            && self.filter.any_of.len() == 2
        {
            let land_branch = self
                .filter
                .any_of
                .iter()
                .find(|branch| branch.card_types.as_slice() == [CardType::Land]);
            let other_branch = self
                .filter
                .any_of
                .iter()
                .find(|branch| branch.card_types.as_slice() != [CardType::Land]);
            if land_branch.is_some()
                && let Some(other) = other_branch
            {
                return format!(
                    "{may_prefix} play lands and cast {} from the top of your library{}",
                    if self.usage_limit.is_none() {
                        unlimited_zone_castable_filter_description(other)
                    } else {
                        castable_filter_description(other)
                    },
                    cast_this_way_suffix()
                );
            }
        }
        if matches!(self.grantable, Grantable::PlayFrom) && self.zone == Zone::Library {
            if filter_can_include_lands(&self.filter) {
                return format!(
                    "{may_prefix} play {} from the top of your library",
                    filter_desc
                ) + &cast_this_way_suffix();
            }
            // Every card in your library is one you own, so the ownership
            // the filter records goes unsaid: "cast spells from the top of
            // your library" (Falco Spara, Into the Pit).
            let mut castable = self.filter.clone();
            if castable.owner == Some(PlayerFilter::You) {
                castable.owner = None;
            }
            return format!(
                "{may_prefix} cast {} from the top of your library",
                if self.usage_limit.is_none() {
                    unlimited_zone_castable_filter_description(&castable)
                } else {
                    castable_filter_description(&castable)
                }
            ) + &cast_this_way_suffix();
        }
        if let Grantable::AlternativeCast(method) = &self.grantable
            && self.zone == Zone::Hand
            && (self.filter == ObjectFilter::nonland()
                || self.filter == ObjectFilter::nonland().in_zone(Zone::Hand))
            && method.cast_from_zone() == Zone::Hand
            && method.mana_cost().is_none()
            && method.non_mana_costs().is_empty()
        {
            return format!(
                "{may_prefix} cast spells from your hand without paying their mana costs"
            );
        }
        // "The first spell each player casts during each of their turns may
        // be cast without paying its mana cost." (Weftwalking)
        if let Grantable::AlternativeCast(method) = &self.grantable
            && self.zone == Zone::Hand
            && self.filter.first_spell_cast_each_turn
            && self.filter.cast_by == Some(PlayerFilter::Active)
            && self.beneficiary == PlayerFilter::Any
            && method.cast_from_zone() == Zone::Hand
            && method.mana_cost().is_none()
            && method.non_mana_costs().is_empty()
            && method.cast_condition().is_none()
        {
            let mut rest = self.filter.clone();
            rest.first_spell_cast_each_turn = false;
            rest.cast_by = None;
            if rest == ObjectFilter::default() {
                return "The first spell each player casts during each of their turns may be cast without paying its mana cost".to_string();
            }
        }
        // "You may cast Dragon spells without paying their mana costs."
        if let Grantable::AlternativeCast(method) = &self.grantable
            && self.zone == Zone::Hand
            && self.filter.zone.is_none()
            && self.filter != ObjectFilter::default()
            && method.cast_from_zone() == Zone::Hand
            && method.mana_cost().is_none()
            && method.non_mana_costs().is_empty()
            && method.cast_condition().is_none()
        {
            return format!(
                "{may_prefix} cast {} without paying their mana costs",
                pluralize_castable_spell_subject(castable_filter_description(&self.filter))
            );
        }
        // "You may cast spells with mana value less than or equal to the
        // number of creatures you control from your hand without paying their
        // mana costs." (Omnipresence)
        if let Grantable::AlternativeCast(method) = &self.grantable
            && self.zone == Zone::Hand
            && self.filter.zone == Some(Zone::Hand)
            && method.cast_from_zone() == Zone::Hand
            && method.mana_cost().is_none()
            && method.non_mana_costs().is_empty()
            && method.cast_condition().is_none()
        {
            let mut spell_filter = self.filter.clone();
            spell_filter.zone = None;
            let spells = if spell_filter == ObjectFilter::nonland() {
                "spells".to_string()
            } else {
                pluralize_castable_spell_subject(castable_filter_description(&spell_filter))
            };
            return format!(
                "{may_prefix} cast {spells} from your hand without paying their mana costs"
            );
        }
        // "Each legendary spell you cast that's one or more colors has
        // web-slinging {G}{W}{U}." (Amazing Spider-Man): a granted
        // web-slinging names the spells it applies to and keeps its mana cost;
        // its return-a-tapped-creature component is the keyword's own cost.
        if let Grantable::AlternativeCast(
            method @ AlternativeCastingMethod::Composed { name, .. },
        ) = &self.grantable
            && name.eq_ignore_ascii_case("web-slinging")
            && self.zone == Zone::Hand
            && method.cast_from_zone() == Zone::Hand
            && let Some(mana_cost) = method.mana_cost()
        {
            let mut spells = self.filter.clone();
            spells.zone = None;
            spells.owner = None;
            spells.has_mana_cost = false;
            spells
                .excluded_card_types
                .retain(|card_type| *card_type != CardType::Land);
            let colors = match spells.color_count.take() {
                None => Some(String::new()),
                Some(crate::filter_model::Comparison::GreaterThanOrEqual(1)) => {
                    Some(" that's one or more colors".to_string())
                }
                Some(_) => None,
            };
            if let Some(colors) = colors {
                let subject = if spells == ObjectFilter::default() {
                    "spell".to_string()
                } else {
                    castable_filter_description(&spells)
                };
                let subject = subject
                    .strip_prefix("a ")
                    .or_else(|| subject.strip_prefix("an "))
                    .unwrap_or(&subject);
                let subject = match subject.strip_suffix(" spells") {
                    Some(stem) => format!("{stem} spell"),
                    None => subject.to_string(),
                };
                return format!(
                    "Each {subject} you cast{colors} has web-slinging {}",
                    mana_cost.to_oracle()
                );
            }
        }
        // "Dinosaur spells you cast have prowl {2}{R}." (Hunting
        // Velociraptor): a granted named alternative cost reads as its keyword.
        if let Grantable::AlternativeCast(
            method @ AlternativeCastingMethod::Composed { name, .. },
        ) = &self.grantable
            && (name.eq_ignore_ascii_case("prowl") || name.eq_ignore_ascii_case("freerunning"))
            && self.zone == Zone::Hand
            && method.cast_from_zone() == Zone::Hand
            && method.non_mana_costs().is_empty()
            && let Some(mana_cost) = method.mana_cost()
        {
            // "Assassin spells you cast have freerunning {B}{B}." (Ezio
            // Auditore da Firenze) shares the conditional-keyword surface.
            let spells = castable_filter_description(&self.filter);
            let spells = spells.strip_suffix(" you cast").unwrap_or(&spells);
            return format!(
                "{spells} you cast have {} {}",
                name.to_ascii_lowercase(),
                mana_cost.to_oracle()
            );
        }
        if let Grantable::AlternativeCast(method @ AlternativeCastingMethod::Composed { .. }) =
            &self.grantable
            && self.zone == Zone::Hand
            && method.cast_from_zone() == Zone::Hand
            && method.non_mana_costs().is_empty()
            && let Some(mana_cost) = method.mana_cost()
        {
            return format!(
                "{may_prefix} pay {} rather than pay the mana cost for {} you cast",
                mana_cost.to_oracle(),
                castable_filter_description(&self.filter)
            );
        }
        if let Grantable::DerivedAlternativeCast(DerivedAlternativeCast::EscapeFromCardManaCost {
            exile_count,
        }) = &self.grantable
            && self.zone == Zone::Graveyard
        {
            let count_text =
                crate::cardinal_word(*exile_count).unwrap_or_else(|| exile_count.to_string());
            let graveyard = if matches!(filter.owner, Some(PlayerFilter::You)) {
                "your graveyard"
            } else {
                "that graveyard"
            };
            return format!(
                "Each {filter_desc} has escape. The escape cost is equal to the card's mana cost plus exile {count_text} other cards from {graveyard}"
            );
        }
        if let Grantable::DerivedAlternativeCast(
            DerivedAlternativeCast::FlashbackFromCardManaCost { additional_costs },
        ) = &self.grantable
        {
            let filter_desc = flashback_filter_description(&filter);
            let cost_text = if additional_costs.is_empty() {
                "its mana cost".to_string()
            } else {
                format!(
                    "its mana cost plus {}",
                    additional_costs
                        .iter()
                        .map(CostComponent::display)
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            };
            return format!(
                "Each {filter_desc} has flashback. Its flashback cost is equal to {cost_text}"
            );
        }
        // "Each card in your graveyard has beam me up. The beam me up cost is
        // equal to its mana cost." The returned creature is the keyword's own
        // cost component, so it is not restated.
        if let Grantable::DerivedAlternativeCast(
            DerivedAlternativeCast::BeamMeUpFromCardManaCost { excludes_grant_source, .. },
        ) = &self.grantable
        {
            let filter_desc = flashback_filter_description(&filter);
            let exclusion = if *excludes_grant_source {
                format!(". {cap_this_perm} can't be beamed up to cast a spell this way", cap_this_perm = crate::filter_model::cap_this_perm())
            } else {
                String::new()
            };
            return format!(
                "Each {filter_desc} has beam me up. The beam me up cost is equal to its mana cost{exclusion}"
            );
        }
        if let Grantable::DerivedAlternativeCast(DerivedAlternativeCast::RetraceFromCardManaCost) =
            &self.grantable
            && self.zone == Zone::Graveyard
        {
            let mut filter_desc = castable_filter_description(&filter);
            // "nonland permanent cards in your graveyard have retrace" (Six):
            // every permanent type but land, not every spell type.
            let nonland_permanent = filter.excluded_card_types.as_slice() == [CardType::Land]
                && [
                    CardType::Artifact,
                    CardType::Creature,
                    CardType::Enchantment,
                    CardType::Planeswalker,
                    CardType::Battle,
                ]
                .iter()
                .all(|card_type| filter.card_types.contains(card_type))
                && !filter.card_types.contains(&CardType::Instant)
                && !filter.card_types.contains(&CardType::Sorcery);
            if nonland_permanent
                && let Some(rest) = filter_desc.strip_prefix("spell card").map(str::to_string)
            {
                filter_desc = format!("nonland permanent card{rest}");
            }
            // "Merfolk and Druid cards in your graveyard have retrace"
            // (Deeproot Historian): graveyard recipients are cards, not spells.
            if filter_desc.contains(" spell in your graveyard") {
                let plural = filter_desc
                    .replacen(" spell in your graveyard", " cards in your graveyard", 1)
                    .replacen(" or ", " and ", 1);
                let mut chars = plural.chars();
                let subject = match chars.next() {
                    Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
                    None => plural.clone(),
                };
                return format!("{subject} have retrace");
            }
            return format!("Each {filter_desc} has retrace");
        }
        if let Grantable::AlternativeCast(AlternativeCastingMethod::Miracle { cost }) =
            &self.grantable
            && self.zone == Zone::Hand
            && self.additional_zones.is_empty()
            && self.beneficiary == PlayerFilter::You
            && self.usage_limit.is_none()
            && self.max_plays.is_none()
            && self.cast_this_way_grants.is_empty()
            && self.permanent_this_way_grants.is_empty()
            && self.cast_this_way_filter.is_none()
            && self.on_use_effects.is_empty()
            && !self.requires_linked_exile_pair
            && !self.may_look_at_linked_exile
            && self.cast_mana_spend_mode.is_normal()
            && self.linked_exile_pair.is_none()
            && self.linked_exile_class_level.is_none()
            && self.source_exiled_surface.is_none()
            && !self.top_card_only
            && !self.may_look_at_top
        {
            let mut nonland_owned = ObjectFilter::nonland().owned_by(PlayerFilter::You);
            nonland_owned.set_explicit_card_noun(true);
            if self.filter == nonland_owned {
                return format!(
                    "Nonland cards in your hand have miracle {}",
                    cost.to_oracle()
                );
            }
            if self.filter.zone.is_none_or(|zone| zone == Zone::Hand) {
                let mut recipient = self.filter.clone();
                recipient.zone = Some(Zone::Hand);
                recipient.set_explicit_card_noun(true);
                return format!("Each {} has miracle {}", recipient.description(), cost.to_oracle());
            }
        }
        if matches!(
            self.grantable,
            Grantable::DerivedAlternativeCast(DerivedAlternativeCast::MadnessFromCardManaCost)
        ) && self.zone == Zone::Hand
            && self.filter.zone.is_none()
            && self.additional_zones.len() == 4
            && [Zone::Exile, Zone::Graveyard, Zone::Library, Zone::Command]
                .iter()
                .all(|zone| self.additional_zones.contains(zone))
        {
            let description = self.filter.description();
            let description = description
                .strip_prefix("a ")
                .or_else(|| description.strip_prefix("an "))
                .unwrap_or(&description);
            return format!(
                "Each {} that isn't on the battlefield has madness. The madness cost is equal to its mana cost",
                description
            );
        }
        if let Grantable::DerivedAlternativeCast(DerivedAlternativeCast::BlitzFromCardManaCost) =
            &self.grantable
        {
            // "Each creature spell you cast with mana value 4 or greater has
            // blitz" (Henzie "Toolbox" Torre): one grant over every zone the
            // owner's spell can be cast from names no zone.
            if !self.additional_zones.is_empty() {
                let mut cards = self.filter.clone();
                cards.zone = None;
                let yours = cards.owner == Some(PlayerFilter::You);
                cards.owner = None;
                let described = castable_filter_description(&cards);
                let described = described
                    .strip_prefix("a ")
                    .or_else(|| described.strip_prefix("an "))
                    .unwrap_or(&described)
                    .to_string();
                let described = if yours {
                    match described.split_once(" with ") {
                        Some((head, rest)) => format!("{head} you cast with {rest}"),
                        None => format!("{described} you cast"),
                    }
                } else {
                    described
                };
                return format!(
                    "Each {described} has blitz. The blitz cost is equal to its mana cost"
                );
            }
            let filter_desc = castable_filter_description(&filter);
            return format!(
                "Each {filter_desc} has blitz. The blitz cost is equal to its mana cost"
            );
        }
        if let Grantable::DerivedAlternativeCast(DerivedAlternativeCast::EmergeFromCardManaCost) =
            &self.grantable
            && self.zone == Zone::Hand
        {
            let cast_desc = castable_filter_description(&self.filter);
            let filter_desc = cast_desc
                .strip_suffix(" spells")
                .map(|base| format!("{base} spell you cast"))
                .unwrap_or(cast_desc);
            return format!(
                "Each {filter_desc} has emerge. The emerge cost is equal to its mana cost"
            );
        }
        if let Grantable::DerivedAlternativeCast(
            DerivedAlternativeCast::ExilePreparationFromCardManaCost { reduction, optional_cast, label },
        ) = &self.grantable {
            let mut filter = self.filter.clone();
            filter.zone = Some(self.zone);
            return format!("Each {} has \"You may pay its mana cost reduced by {{{reduction}}} and exile this card from your hand as a sorcery. When you next resolve a spell, {}cast this card from exile without paying its mana cost.{}\"", filter.description(), if *optional_cast { "you may " } else { "" }, label.as_ref().map(|label| format!(" This is the {label} preparation ability.")).unwrap_or_default());
        }
        if let Grantable::DerivedAlternativeCast(DerivedAlternativeCast::PlotFromCardManaCost) =
            &self.grantable
            && self.zone == Zone::Library
            && self.top_card_only
        {
            return "The top card of your library has plot. The plot cost is equal to its mana cost"
                .to_string();
        }
        if let Grantable::DerivedAlternativeCast(
            DerivedAlternativeCast::ForetellFromCardManaCostReducedBy { reduction },
        ) = &self.grantable
            && self.zone == Zone::Hand
        {
            let base = hand_card_grant_base(&self.filter);
            let owner_phrase = if matches!(self.filter.owner, Some(PlayerFilter::You)) {
                "your"
            } else {
                "that"
            };
            return format!(
                "Each {base}card in {owner_phrase} hand without foretell has foretell. Its foretell cost is equal to its mana cost reduced by {{{reduction}}}"
            );
        }
        if let Grantable::DerivedAlternativeCast(
            DerivedAlternativeCast::MiracleFromCardManaCostReducedBy { reduction },
        ) = &self.grantable
            && self.zone == Zone::Hand
        {
            let base = hand_card_grant_base(&self.filter);
            let owner_phrase = if matches!(self.filter.owner, Some(PlayerFilter::You)) {
                "your"
            } else {
                "that"
            };
            return format!(
                "Each {base}card in {owner_phrase} hand has miracle. Its miracle cost is equal to its mana cost reduced by {{{reduction}}}"
            );
        }
        if let Grantable::DerivedAlternativeCast(DerivedAlternativeCast::ManaValueAsGenericFromHand) =
            &self.grantable
            && self.zone == Zone::Hand
        {
            return format!(
                "{may_prefix} pay {{X}} rather than pay the mana cost for {} you cast, where X is that spell's mana value",
                castable_filter_description(&self.filter)
            );
        }
        if let Grantable::DerivedAlternativeCast(
            DerivedAlternativeCast::LifeEqualManaValueFromHand { usage_limit },
        ) = &self.grantable
            && self.zone == Zone::Hand
        {
            let prefix = if matches!(
                usage_limit,
                Some(GrantUsageLimit::OnceDuringEachOfYourTurns)
            ) {
                "Once during each of your turns, "
            } else {
                ""
            };
            let filter_desc = castable_filter_description(&self.filter);
            let singular_filter_desc = match filter_desc.as_str() {
                "spell" | "spells" | "a spell" => "a spell".to_string(),
                _ => filter_desc
                    .strip_suffix(" spells")
                    .map(|base| format!("{} {base} spell", article_for(base)))
                    .unwrap_or(filter_desc),
            };
            // The permission is hand-scoped ("cast a spell from your hand by
            // paying life ...", Access Maze).
            return format!(
                "{prefix}{} cast {singular_filter_desc} from your hand by paying life equal to its mana value rather than paying its mana cost",
                may_prefix.to_ascii_lowercase()
            );
        }
        if let Grantable::DerivedAlternativeCast(
            DerivedAlternativeCast::LifeEqualManaValueFromZone { zone, usage_limit },
        ) = &self.grantable
            && self.zone == *zone
        {
            let prefix = if matches!(
                usage_limit,
                Some(GrantUsageLimit::OnceDuringEachOfYourTurns)
            ) {
                "Once during each of your turns, "
            } else {
                ""
            };
            if *zone == Zone::Graveyard && self.filter.surveilled_this_turn {
                return format!(
                    "{prefix}If you cast a spell this way, you pay life equal to its mana value rather than paying its mana cost"
                );
            }
            // The rider of a source-exiled play permission; its availability
            // already follows that permission.
            if *zone == Zone::Exile && self.source_exiled_surface.is_some() {
                return "If you cast a spell this way, pay life equal to its mana value rather than pay its mana cost".to_string();
            }
            let filter_desc = castable_filter_description(&self.filter);
            return format!(
                "{prefix}{} cast {filter_desc} by paying life equal to its mana value rather than paying its mana cost",
                may_prefix.to_ascii_lowercase()
            );
        }
        if let Grantable::DerivedAlternativeCast(
            DerivedAlternativeCast::GraveyardCastFromCardManaCost {
                additional_costs,
                usage_limit,
                condition,
                exiles_after_resolution,
            },
        ) = &self.grantable
            && self.zone == Zone::Graveyard
        {
            let mut cast_filter = self.filter.clone();
            cast_filter.zone = None;
            if cast_filter.owner == Some(PlayerFilter::You) {
                cast_filter.owner = None;
            }
            let filter_desc = castable_filter_description(&cast_filter);
            let filter_desc = if filter_desc == "spell" {
                "a spell".to_string()
            } else {
                filter_desc
            };
            let cost_text = graveyard_cast_cost_text(additional_costs);
            if self.filter == ObjectFilter::source() {
                let mut line = format!("{may_prefix} cast this card from your graveyard");
                if let Some(condition) = condition
                    && let Some(condition_text) = describe_cast_condition(condition)
                {
                    line.push_str(" as long as ");
                    line.push_str(&condition_text);
                }
                if !additional_costs.is_empty() {
                    line.push_str(" by ");
                    line.push_str(&cost_text);
                }
                line.push_str(&cast_this_way_suffix());
                if *exiles_after_resolution {
                    line.push_str(". If you cast it this way and it would be put into your graveyard, exile it instead");
                }
                return line;
            }
            let prefix = if matches!(
                usage_limit,
                Some(GrantUsageLimit::OnceDuringEachOfYourTurns)
            ) {
                "Once during each of your turns, "
            } else {
                ""
            };
            // An unlimited permission covers every matching spell: "you may
            // cast creature spells from your graveyard by foraging in
            // addition to paying their other costs" (Osteomancer Adept).
            let (filter_desc, cost_text) = if usage_limit.is_none() {
                (
                    pluralize_castable_spell_subject(filter_desc),
                    cost_text.replace("paying its other costs", "paying their other costs"),
                )
            } else {
                (filter_desc, cost_text)
            };
            let mut line = if additional_costs.is_empty() {
                format!(
                    "{prefix}{} cast {} from your graveyard",
                    may_prefix.to_ascii_lowercase(),
                    filter_desc
                )
            } else {
                format!(
                    "{prefix}{} cast {} from your graveyard by {}",
                    may_prefix.to_ascii_lowercase(),
                    filter_desc,
                    cost_text
                )
            };
            if let Some(condition) = condition
                && let Some(condition_text) = describe_cast_condition(condition)
            {
                line.push_str(" as long as ");
                line.push_str(&condition_text);
            }
            line.push_str(&cast_this_way_suffix());
            if *exiles_after_resolution {
                line.push_str(
                    ". If a spell cast this way would be put into your graveyard, exile it instead",
                );
            }
            return line;
        }
        if let Grantable::Ability(ability) = &self.grantable
            && ability.grant_has_flash()
            && matches!(self.zone, Zone::Hand | Zone::Stack)
        {
            if self.filter == ObjectFilter::nonland() {
                return format!("{may_prefix} cast spells as though they had flash");
            }
            return format!(
                "{may_prefix} cast {} as though they had flash",
                pluralize_castable_spell_subject(castable_filter_description(&self.filter))
            );
        }
        // "Artifact cards and red creature cards in your hand have warp
        // {2}{R}" (Tannuk, Steadfast Second): a union of typed hand cards
        // names each branch in the plural, and a warp grant keeps its cost.
        if self.zone == Zone::Hand
            && self.filter.zone.is_none()
            && self.filter.owner == Some(PlayerFilter::You)
            && self.filter.any_of.len() >= 2
            && self.filter.card_types.is_empty()
            && self.filter.any_of.iter().all(|branch| {
                branch.zone.is_none()
                    && branch.owner.is_none()
                    && branch.controller.is_none()
                    && branch.any_of.is_empty()
                    && !branch.card_types.is_empty()
            })
        {
            let branches = self
                .filter
                .any_of
                .iter()
                .map(|branch| {
                    let description = branch.description();
                    let description = description
                        .strip_prefix("a ")
                        .or_else(|| description.strip_prefix("an "))
                        .unwrap_or(&description)
                        .to_string();
                    description
                        .strip_suffix(" card")
                        .map(|stem| format!("{stem} cards"))
                })
                .collect::<Option<Vec<_>>>();
            if let Some(branches) = branches {
                let ability = match &self.grantable {
                    Grantable::AlternativeCast(AlternativeCastingMethod::Warp { cost, .. }) => {
                        format!("warp {}", cost.to_oracle())
                    }
                    other => {
                        let ability = other.display();
                        let mut chars = ability.chars();
                        match chars.next() {
                            Some(first) => {
                                format!("{}{}", first.to_ascii_lowercase(), chars.as_str())
                            }
                            None => ability,
                        }
                    }
                };
                let subject = branches.join(" and ");
                let mut chars = subject.chars();
                let subject = match chars.next() {
                    Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
                    None => subject.clone(),
                };
                return format!("{subject} in your hand have {ability}");
            }
        }
        // A typed recipient set keeps its filter: "Instant or sorcery cards
        // in your graveyard that are exactly two colors have jump-start"
        // (Niv-Mizzet, Supreme), "Creature cards in your graveyard have
        // sneak" — not the unfiltered "Cards in graveyard have ...".
        let mut typed = self.filter.clone();
        typed.zone = None;
        typed.owner = None;
        if typed != ObjectFilter::default()
            && !self.filter.source
            && matches!(self.zone, Zone::Graveyard | Zone::Hand)
        {
            let description = filter_desc.clone();
            let description = description
                .strip_prefix("a ")
                .or_else(|| description.strip_prefix("an "))
                .unwrap_or(&description);
            let plural = if let Some(rest) = description.strip_prefix("card") {
                format!("cards{rest}")
            } else if description.contains(" card ") || description.ends_with(" card") {
                description.replacen(" card", " cards", 1)
            } else {
                String::new()
            };
            if !plural.is_empty() {
                let mut plural = plural.replace(" that's ", " that are ");
                // "Instant and sorcery cards in your graveyard that are
                // exactly two colors" (Niv-Mizzet, Supreme): the zone phrase
                // stays with the noun, ahead of the relative clause.
                let reordered = [" in your graveyard", " in your hand"]
                    .into_iter()
                    .find_map(|zone_phrase| {
                        let head = plural.strip_suffix(zone_phrase)?;
                        let (noun, relative) = head.split_once(" that are ")?;
                        Some(format!("{noun}{zone_phrase} that are {relative}"))
                    });
                if let Some(reordered) = reordered {
                    plural = reordered;
                }
                let ability = self.grantable.display();
                let mut chars = ability.chars();
                let ability = match chars.next() {
                    Some(first) => format!("{}{}", first.to_ascii_lowercase(), chars.as_str()),
                    None => ability,
                };
                let mut chars = plural.chars();
                let subject = match chars.next() {
                    Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
                    None => plural.clone(),
                };
                return format!("{subject} have {ability}");
            }
        }
        // "it has flashback {2}{G}" (Viral Spawning): a grant to this card
        // only while it is in its owner's graveyard.
        if self.filter.source
            && self.filter.any_of.is_empty()
            && self.zone == Zone::Graveyard
            && let Grantable::AlternativeCast(method) = &self.grantable
        {
            let name = method.name().to_ascii_lowercase();
            return match method.mana_cost() {
                Some(cost) => format!("it has {name} {}", cost.to_oracle()),
                None => format!("it has {name}"),
            };
        }
        format!(
            "Cards in {} have {}",
            zone_name(self.zone),
            self.grantable.display()
        )
    }
}

fn describe_cast_condition(condition: &ThisSpellCostCondition) -> Option<String> {
    if crate::semantic_audit::semantic_audit_active() {
        return (!matches!(condition, ThisSpellCostCondition::Always)).then(|| {
            crate::semantic_audit::audited_value("ThisSpellCostCondition", condition, condition)
        });
    }
    match condition {
        ThisSpellCostCondition::Always => None,
        ThisSpellCostCondition::ConditionExpr { display, condition }
        | ThisSpellCostCondition::AsLongAsConditionExpr { display, condition } => Some(
            if crate::semantic_audit::semantic_audit_active() {
                crate::semantic_audit::audited_condition("ThisSpellCostCondition", condition)
            } else {
                display.clone()
            },
        ),
        ThisSpellCostCondition::YourTurn => Some("it's your turn".to_string()),
        ThisSpellCostCondition::NotYourTurn => Some("it isn't your turn".to_string()),
        _ => Some("the condition is true".to_string()),
    }
}
