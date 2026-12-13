use crate::tag::TagKeyWalk;

use super::*;
use crate::ConditionConjunction;

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk)]
pub enum LandwalkKind {
    Subtype { subtype: Subtype, snow: bool },
    AnyLand,
    NonbasicLand,
    ArtifactLand,
    /// CR 702.14c: "legendary landwalk" — the defending player controls a
    /// legendary land.
    LegendaryLand,
    /// CR 702.14c: "snow landwalk" — the defending player controls a snow
    /// land (of any subtype).
    SnowLand,
    /// "landwalk of the chosen type" granted by a resolving instruction
    /// (Illusionary Presence, Barbarian Guides): the land type chosen for that
    /// resolution, materialized to [`Self::Subtype`] as the grant resolves
    /// (CR 702.14a). Unmaterialized, it grants no evasion.
    ChosenType { snow: bool },
    /// "landwalk of each of the land types of the sacrificed land"
    /// (Excavator): one landwalk per land type the sacrificed cost land had
    /// (CR 702.14a), expanded as the grant resolves. Unexpanded, it grants no
    /// evasion.
    SacrificedLandTypes,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq)]
/// The condition guarding this static ability, over whatever vocabulary the
/// phase using it speaks. Defaults to the resolved [`Condition`], so the
/// runtime spells it the way it always has.
#[derive(TagKeyWalk)]
pub struct Anthem<Cond = Condition> {
    pub filter: Option<ObjectFilter>,
    pub power: AnthemValue,
    pub toughness: AnthemValue,
    pub condition: Option<Cond>,
    /// Original leading set quantifier, retained only for compiled-text surface.
    pub set_quantifier_surface: Option<SetQuantifierSurface>,
    /// True when the original oracle text expressed the scaling count with a
    /// "where X is …" clause rather than "for each …". Purely a surface hint
    /// for rendering; the count itself is identical either way.
    pub count_uses_where_x: bool,
    /// True when the authored fixed modifier was introduced as "an
    /// additional P/T". This does not change layer semantics; it preserves
    /// the additive presentation when independently executable static
    /// siblings are rejoined.
    pub additional_surface: bool,
    /// Absolute power/toughness from an Oracle "gets P/T instead" continuation.
    ///
    /// The executable anthem stores only the conditional delta so layer 7c
    /// semantics remain additive. This typed surface fact lets rendering recover
    /// the replacement wording without rediscovering it from Oracle text.
    pub replacement_surface: Option<AnthemReplacementSurface>,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk)]
pub struct AnthemReplacementSurface {
    pub power: i32,
    pub toughness: i32,
}

impl<Cond> Anthem<Cond> {
    /// Translate this ability's condition into another phase's vocabulary.
    pub fn try_map_condition<Cond2, Err>(
        self,
        map_condition: impl FnOnce(Cond) -> Result<Cond2, Err>,
    ) -> Result<Anthem<Cond2>, Err> {
        let Anthem {
            condition,
            filter,
            power,
            toughness,
            set_quantifier_surface,
            count_uses_where_x,
            additional_surface,
            replacement_surface,
        } = self;
        Ok(Anthem {
            condition: condition.map(map_condition).transpose()?,
            filter,
            power,
            toughness,
            set_quantifier_surface,
            count_uses_where_x,
            additional_surface,
            replacement_surface,
        })
    }
}

impl<Cond: ConditionConjunction> Anthem<Cond> {
    pub fn new(filter: ObjectFilter, power: i32, toughness: i32) -> Self {
        Self {
            filter: Some(filter),
            power: AnthemValue::Fixed(power),
            toughness: AnthemValue::Fixed(toughness),
            condition: None,
            set_quantifier_surface: None,
            count_uses_where_x: false,
            additional_surface: false,
            replacement_surface: None,
        }
    }
    pub fn for_source(power: i32, toughness: i32) -> Self {
        Self {
            filter: None,
            power: AnthemValue::Fixed(power),
            toughness: AnthemValue::Fixed(toughness),
            condition: None,
            set_quantifier_surface: None,
            count_uses_where_x: false,
            additional_surface: false,
            replacement_surface: None,
        }
    }
    pub fn with_values(mut self, power: AnthemValue, toughness: AnthemValue) -> Self {
        self.power = power;
        self.toughness = toughness;
        self
    }
    pub fn with_condition(mut self, condition: Cond) -> Self {
        self.condition = Some(condition);
        self
    }
    pub fn with_count_uses_where_x(mut self, uses_where_x: bool) -> Self {
        self.count_uses_where_x = uses_where_x;
        self
    }
    pub fn with_additional_surface(mut self, additional_surface: bool) -> Self {
        self.additional_surface = additional_surface;
        self
    }
    pub fn with_set_quantifier_surface(mut self, surface: Option<SetQuantifierSurface>) -> Self {
        self.set_quantifier_surface = surface;
        self
    }
    pub fn with_replacement_surface(mut self, power: i32, toughness: i32) -> Self {
        self.replacement_surface = Some(AnthemReplacementSurface { power, toughness });
        self
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct AttachedAbilityGrant<T, E, C, Cond, ICond = Condition> {
    pub ability: AbilityModel<T, E, C, Cond, ICond>,
    pub additional_abilities: Vec<AbilityModel<T, E, C, Cond, ICond>>,
    pub display: String,
    pub condition: Option<ICond>,
    pub protection_does_not_remove_controlled_attachments: bool,
    /// The grant's subject was authored as the generic "enchanted
    /// permanent" (Hardlight Containment: "Enchant artifact you control ...
    /// Enchanted permanent has ward {1}."). Compiled-text surface only.
    #[cfg_attr(feature = "serde", serde(default))]
    pub permanent_subject_surface: bool,
    /// The two authored parts of a `display` that reads "<subject> has
    /// <granted>": the attached object as the card names it ("enchanted
    /// creature") and the granted ability's own wording. Absent when the
    /// sentence is not that frame. Compiled-text surface only.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub authored_parts: Option<AttachedGrantAuthoredParts>,
}

/// See [`AttachedAbilityGrant::authored_parts`].
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, Eq, Hash, TagKeyWalk)]
pub struct AttachedGrantAuthoredParts {
    pub subject: String,
    pub granted: String,
    /// The granted ability was authored inside quotation marks, which
    /// `granted` leaves out.
    #[cfg_attr(feature = "serde", serde(default))]
    pub quoted: bool,
}

impl AttachedGrantAuthoredParts {
    /// The sentence these parts were authored as.
    pub fn sentence(&self) -> String {
        if self.quoted {
            format!("{} has \"{}\"", self.subject, self.granted)
        } else {
            format!("{} has {}", self.subject, self.granted)
        }
    }
}

impl<T, E, C, Cond, ICond> AttachedAbilityGrant<T, E, C, Cond, ICond> {
    pub fn new(ability: AbilityModel<T, E, C, Cond, ICond>, display: impl Into<String>) -> Self {
        Self {
            ability,
            additional_abilities: Vec::new(),
            display: display.into(),
            condition: None,
            protection_does_not_remove_controlled_attachments: false,
            permanent_subject_surface: false,
            authored_parts: None,
        }
    }
    pub fn with_authored_parts(mut self, parts: Option<AttachedGrantAuthoredParts>) -> Self {
        self.authored_parts = parts;
        self
    }
    pub fn with_permanent_subject_surface(mut self, authored: bool) -> Self {
        self.permanent_subject_surface = authored;
        self
    }
    pub fn with_additional_abilities(
        mut self,
        abilities: Vec<AbilityModel<T, E, C, Cond, ICond>>,
    ) -> Self {
        self.additional_abilities = abilities;
        self
    }
    pub fn with_condition(mut self, condition: ICond) -> Self {
        self.condition = Some(condition);
        self
    }
    pub fn with_protection_attachment_exception(mut self, enabled: bool) -> Self {
        self.protection_does_not_remove_controlled_attachments = enabled;
        self
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct AttachedChosenLandwalkGrant {
    pub display: String,
    pub snow: bool,
}

impl AttachedChosenLandwalkGrant {
    pub fn new(display: impl Into<String>, snow: bool) -> Self {
        Self {
            display: display.into(),
            snow,
        }
    }
    pub fn with_condition<C>(self, _condition: C) -> Self {
        self
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, PartialEq, TagKeyWalk)]
pub struct GrantObjectAbilityForFilter<T, E, C, Cond, ICond = Condition> {
    pub filter: ObjectFilter,
    pub ability: AbilityModel<T, E, C, Cond, ICond>,
    pub additional_abilities: Vec<AbilityModel<T, E, C, Cond, ICond>>,
    pub display: String,
    pub condition: Option<ICond>,
    /// Original leading set quantifier, retained only for compiled-text surface.
    pub set_quantifier_surface: Option<SetQuantifierSurface>,
    /// Render the granted ability's own text instead of the authored `display`.
    ///
    /// This is the only thing that used to separate a `GrantAbility` payload
    /// from this one. Carrying it as data keeps a single grant model, so a
    /// consumer cannot implement one form and silently forget the other.
    #[cfg_attr(feature = "serde", serde(default))]
    pub derived_ability_display: bool,
}

impl<T, E, C, Cond, ICond> std::fmt::Debug for GrantObjectAbilityForFilter<T, E, C, Cond, ICond>
where
    T: std::fmt::Debug,
    E: std::fmt::Debug,
    C: std::fmt::Debug,
    Cond: std::fmt::Debug,
    ICond: std::fmt::Debug,
{
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GrantObjectAbilityForFilter")
            .field("filter", &self.filter)
            .field("ability", &self.ability)
            .field("additional_abilities", &self.additional_abilities)
            .field(
                "generated_modification",
                &format!("AddAbilityGeneric({:?})", self.ability),
            )
            .field("display", &self.display)
            .field("condition", &self.condition)
            .field("set_quantifier_surface", &self.set_quantifier_surface)
            .field("derived_ability_display", &self.derived_ability_display)
            .finish()
    }
}

impl<T, E, C, Cond, ICond> GrantObjectAbilityForFilter<T, E, C, Cond, ICond> {
    pub fn new(
        filter: ObjectFilter,
        ability: AbilityModel<T, E, C, Cond, ICond>,
        display: impl Into<String>,
    ) -> Self {
        Self {
            filter,
            ability,
            additional_abilities: Vec::new(),
            display: display.into(),
            condition: None,
            set_quantifier_surface: None,
            derived_ability_display: false,
        }
    }

    /// A source-only grant that renders the granted ability's own text.
    pub fn source(ability: impl Into<AbilityModel<T, E, C, Cond, ICond>>) -> Self {
        Self::from_static_grant(ObjectFilter::source(), ability.into())
    }

    /// A grant that renders the granted ability's own text.
    pub fn from_static_grant(
        filter: ObjectFilter,
        ability: AbilityModel<T, E, C, Cond, ICond>,
    ) -> Self {
        Self {
            derived_ability_display: true,
            ..Self::new(filter, ability, String::new())
        }
    }

    pub fn with_additional_abilities(
        mut self,
        abilities: Vec<AbilityModel<T, E, C, Cond, ICond>>,
    ) -> Self {
        self.additional_abilities = abilities;
        self
    }
    pub fn with_condition(mut self, condition: ICond) -> Self {
        self.condition = Some(condition);
        self
    }
    pub fn with_set_quantifier_surface(mut self, surface: Option<SetQuantifierSurface>) -> Self {
        self.set_quantifier_surface = surface;
        self
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct CopyActivatedAbilities {
    pub filter: ObjectFilter,
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Vec::is_empty"))]
    pub excluded_ability_designations: Vec<String>,
    pub counter: Option<CounterType>,
    pub only_loyalty: bool,
    pub exclude_source_name: bool,
    pub exclude_source_id: bool,
    pub force_once_each_turn: bool,
    pub display: String,
    /// "... except mana abilities" (Sharkey, Tyrant of the Shire).
    #[cfg_attr(feature = "serde", serde(default))]
    pub exclude_mana_abilities: bool,
    /// "... except for loyalty abilities" (Scheming Fence).
    #[cfg_attr(feature = "serde", serde(default))]
    pub exclude_loyalty_abilities: bool,
}

impl CopyActivatedAbilities {
    pub fn new(filter: ObjectFilter) -> Self {
        Self {
            excluded_ability_designations: Vec::new(),
            filter,
            counter: None,
            only_loyalty: false,
            exclude_source_name: false,
            exclude_source_id: true,
            force_once_each_turn: false,
            display: "Has all activated abilities of matching objects".to_string(),
            exclude_mana_abilities: false,
            exclude_loyalty_abilities: false,
        }
    }
    pub fn with_exclude_mana_abilities(mut self, exclude: bool) -> Self {
        self.exclude_mana_abilities = exclude;
        self
    }
    pub fn with_exclude_loyalty_abilities(mut self, exclude: bool) -> Self {
        self.exclude_loyalty_abilities = exclude;
        self
    }
    pub fn with_exclude_source_name(mut self, exclude: bool) -> Self {
        self.exclude_source_name = exclude;
        self
    }
    pub fn with_exclude_source_id(mut self, exclude: bool) -> Self {
        self.exclude_source_id = exclude;
        self
    }
    pub fn with_display(mut self, display: impl Into<String>) -> Self {
        self.display = display.into();
        self
    }
    pub fn with_counter(mut self, counter: CounterType) -> Self {
        self.counter = Some(counter);
        self
    }
    pub fn with_only_loyalty(mut self) -> Self {
        self.only_loyalty = true;
        self
    }
    pub fn with_once_each_turn(mut self) -> Self {
        self.force_once_each_turn = true;
        self
    }
    pub fn with_condition<C>(self, _condition: C) -> Self {
        self
    }
}

/// Selects which complete static-ability instances may be inherited.
///
/// `Any` is the common case and deliberately preserves the selected ability's
/// complete payload. The color-protection selector represents Oracle's
/// narrower "protection from any color" category without treating unrelated
/// protection qualities as colors.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk)]
pub enum StaticAbilityVariantSelector {
    Any(StaticAbilityId),
    ProtectionFromColor,
}

impl StaticAbilityVariantSelector {
    pub const fn any(id: StaticAbilityId) -> Self {
        Self::Any(id)
    }

    pub const fn ability_id(self) -> StaticAbilityId {
        match self {
            Self::Any(id) => id,
            Self::ProtectionFromColor => StaticAbilityId::Protection,
        }
    }
}

/// Inherit complete static-ability variants from objects matching a filter.
///
/// Unlike a fixed ability grant, this preserves payloads such as a protection
/// quality, a landwalk kind, or a qualified-hexproof filter.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct CopyStaticAbilityVariants {
    pub filter: ObjectFilter,
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Vec::is_empty"))]
    pub excluded_ability_designations: Vec<String>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub copy_all: bool,
    pub selectors: Vec<StaticAbilityVariantSelector>,
    pub exclude_source_id: bool,
    pub display: String,
    /// The objects that inherit the variants ("equipped creature has
    /// flying"). Absent means the source itself ("this creature has ...").
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub recipient: Option<ObjectFilter>,
}

impl CopyStaticAbilityVariants {
    pub fn new(
        filter: ObjectFilter,
        selectors: Vec<StaticAbilityVariantSelector>,
        display: impl Into<String>,
    ) -> Self {
        Self {
            excluded_ability_designations: Vec::new(),
            copy_all: false,
            filter,
            selectors,
            exclude_source_id: true,
            display: display.into(),
            recipient: None,
        }
    }

    pub fn with_exclude_source_id(mut self, exclude: bool) -> Self {
        self.exclude_source_id = exclude;
        self
    }

    pub fn with_recipient(mut self, recipient: Option<ObjectFilter>) -> Self {
        self.recipient = recipient;
        self
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct CopyTriggeredAbilities {
    pub filter: ObjectFilter,
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Vec::is_empty"))]
    pub excluded_ability_designations: Vec<String>,
    pub exclude_source_name: bool,
    pub display: String,
}

impl CopyTriggeredAbilities {
    pub fn new(filter: ObjectFilter) -> Self {
        Self {
            excluded_ability_designations: Vec::new(),
            filter,
            exclude_source_name: false,
            display: "Has all triggered abilities of matching objects".to_string(),
        }
    }
    pub fn with_exclude_source_name(mut self, exclude: bool) -> Self {
        self.exclude_source_name = exclude;
        self
    }
    pub fn with_display(mut self, display: impl Into<String>) -> Self {
        self.display = display.into();
        self
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct CostReductionCharacteristicIntersection {
    pub characteristic: crate::ObjectCharacteristic,
    pub comparison: ObjectFilter,
    /// Authored comparison-set surface, such as
    /// "cards exiled with this creature".
    pub comparison_surface: Option<String>,
    /// The comparison set is the source's chosen colors instead of
    /// `comparison` ("for each of the chosen colors it is", Seal of the
    /// Guildpact).
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "std::ops::Not::not"))]
    pub against_source_chosen_colors: bool,
    /// Count the comparison objects that share the characteristic with the
    /// spell instead of the distinct shared values ("for each card with the
    /// same name as that spell in your graveyard", Locket of Yesterdays).
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "std::ops::Not::not"))]
    pub count_matching_objects: bool,
}

impl CostReductionCharacteristicIntersection {
    pub fn new(characteristic: crate::ObjectCharacteristic, comparison: ObjectFilter) -> Self {
        Self {
            characteristic,
            comparison,
            comparison_surface: None,
            against_source_chosen_colors: false,
            count_matching_objects: false,
        }
    }

    /// Count the comparison objects sharing the characteristic with the
    /// spell rather than the shared values.
    pub fn counting_matching_objects(mut self) -> Self {
        self.count_matching_objects = true;
        self
    }

    /// Count the candidate spell's colors among the source's chosen colors.
    pub fn source_chosen_colors() -> Self {
        Self {
            characteristic: crate::ObjectCharacteristic::Color,
            comparison: ObjectFilter::default(),
            comparison_surface: Some("the chosen colors".to_string()),
            against_source_chosen_colors: true,
            count_matching_objects: false,
        }
    }

    pub fn with_comparison_surface(mut self, surface: impl Into<String>) -> Self {
        self.comparison_surface = Some(surface.into());
        self
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq)]
/// The condition guarding this static ability, over whatever vocabulary the
/// phase using it speaks. Defaults to the resolved [`Condition`], so the
/// runtime spells it the way it always has.
#[derive(TagKeyWalk)]
pub struct CostReduction<Cond = Condition> {
    pub filter: ObjectFilter,
    pub amount: Value,
    pub condition: Option<Cond>,
    pub per_target: bool,
    /// Count distinct values of one characteristic shared by the candidate
    /// spell and the comparison set, then reduce by `amount` for each.
    pub characteristic_intersection: Option<CostReductionCharacteristicIntersection>,
}

impl<Cond> CostReduction<Cond> {
    /// Translate this ability's condition into another phase's vocabulary.
    pub fn try_map_condition<Cond2, Err>(
        self,
        map_condition: impl FnOnce(Cond) -> Result<Cond2, Err>,
    ) -> Result<CostReduction<Cond2>, Err> {
        let CostReduction {
            condition,
            filter,
            amount,
            per_target,
            characteristic_intersection,
        } = self;
        Ok(CostReduction {
            condition: condition.map(map_condition).transpose()?,
            filter,
            amount,
            per_target,
            characteristic_intersection,
        })
    }
}

impl<Cond: ConditionConjunction> CostReduction<Cond> {
    pub fn new(filter: ObjectFilter, amount: Value) -> Self {
        Self {
            filter,
            amount,
            condition: None,
            per_target: false,
            characteristic_intersection: None,
        }
    }

    pub fn with_condition(mut self, condition: Cond) -> Self {
        self.condition = Some(match self.condition.take() {
            Some(existing) => existing.and(condition),
            None => condition,
        });
        self
    }

    pub fn with_per_target(mut self) -> Self {
        self.per_target = true;
        self
    }

    pub fn with_characteristic_intersection(
        mut self,
        intersection: CostReductionCharacteristicIntersection,
    ) -> Self {
        self.characteristic_intersection = Some(intersection);
        self
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct OptionalLifeAdditionalCost {
    pub label: String,
    pub life_cost: u32,
}

impl OptionalLifeAdditionalCost {
    pub fn new(label: impl Into<String>, life_cost: u32) -> Self {
        Self {
            label: label.into(),
            life_cost,
        }
    }
}

/// Serde default for a missing `colored_only` flag (see
/// [`CostReductionManaCost::colored_only`]).
#[cfg(feature = "serde")]
fn colored_only_default_for_stale_data() -> bool {
    true
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq)]
/// The condition guarding this static ability, over whatever vocabulary the
/// phase using it speaks. Defaults to the resolved [`Condition`], so the
/// runtime spells it the way it always has.
#[derive(TagKeyWalk)]
pub struct CostReductionManaCost<Cond = Condition> {
    pub filter: ObjectFilter,
    pub cost: ManaCost,
    pub condition: Option<Cond>,
    pub per_target: bool,
    pub optional_life_additional_cost: Option<OptionalLifeAdditionalCost>,
    /// "This effect reduces only the amount of colored mana you pay." Without
    /// it, the part of a colored reduction the cost doesn't require reduces
    /// generic mana instead (CR 118.7b-c).
    ///
    /// A missing field defaults to `true`: payloads serialized before this
    /// flag existed never spilled a colored reduction onto generic mana, so
    /// stale compiled data (Morophon, the Defilers) keeps that safe behaviour
    /// until it is re-baked. Current payloads always write the field.
    #[cfg_attr(feature = "serde", serde(default = "colored_only_default_for_stale_data"))]
    pub colored_only: bool,
    /// Select a colored requirement actually present; only if none exists
    /// reduce generic mana instead. Distinct from an explicit hybrid symbol.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "std::ops::Not::not"))]
    pub one_mana_of_any_color: bool,
    /// "costs {U} less to cast for each land you control with a flood
    /// counter on it" (Eluge): the mana reduction applies once per unit of
    /// this count, evaluated as the total cost is determined (CR 601.2f).
    #[cfg_attr(feature = "serde", serde(default))]
    pub repetitions: Option<Value>,
}

impl<Cond> CostReductionManaCost<Cond> {
    /// Translate this ability's condition into another phase's vocabulary.
    pub fn try_map_condition<Cond2, Err>(
        self,
        map_condition: impl FnOnce(Cond) -> Result<Cond2, Err>,
    ) -> Result<CostReductionManaCost<Cond2>, Err> {
        let CostReductionManaCost {
            condition,
            filter,
            cost,
            per_target,
            optional_life_additional_cost,
            colored_only,
            one_mana_of_any_color,
            repetitions,
        } = self;
        Ok(CostReductionManaCost {
            condition: condition.map(map_condition).transpose()?,
            filter,
            cost,
            per_target,
            optional_life_additional_cost,
            colored_only,
            one_mana_of_any_color,
            repetitions,
        })
    }
}

impl<Cond: ConditionConjunction> CostReductionManaCost<Cond> {
    pub fn new(filter: ObjectFilter, cost: ManaCost) -> Self {
        Self {
            filter,
            cost,
            condition: None,
            per_target: false,
            optional_life_additional_cost: None,
            colored_only: false,
            one_mana_of_any_color: false,
            repetitions: None,
        }
    }

    pub fn with_colored_only(mut self, colored_only: bool) -> Self {
        self.colored_only = colored_only;
        self
    }

    pub fn with_repetitions(mut self, count: Value) -> Self {
        self.repetitions = Some(count);
        self
    }

    pub fn with_optional_life_additional_cost(
        mut self,
        label: impl Into<String>,
        life_cost: u32,
    ) -> Self {
        self.optional_life_additional_cost =
            Some(OptionalLifeAdditionalCost::new(label, life_cost));
        self
    }
    pub fn with_condition(mut self, condition: Cond) -> Self {
        self.condition = Some(match self.condition.take() {
            Some(existing) => existing.and(condition),
            None => condition,
        });
        self
    }

    pub fn with_per_target(mut self) -> Self {
        self.per_target = true;
        self
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq)]
/// The condition guarding this static ability, over whatever vocabulary the
/// phase using it speaks. Defaults to the resolved [`Condition`], so the
/// runtime spells it the way it always has.
#[derive(TagKeyWalk)]
pub struct CostIncrease<Cond = Condition> {
    pub filter: ObjectFilter,
    pub amount: Value,
    pub condition: Option<Cond>,
    pub per_target: bool,
}

impl<Cond> CostIncrease<Cond> {
    /// Translate this ability's condition into another phase's vocabulary.
    pub fn try_map_condition<Cond2, Err>(
        self,
        map_condition: impl FnOnce(Cond) -> Result<Cond2, Err>,
    ) -> Result<CostIncrease<Cond2>, Err> {
        let CostIncrease {
            condition,
            filter,
            amount,
            per_target,
        } = self;
        Ok(CostIncrease {
            condition: condition.map(map_condition).transpose()?,
            filter,
            amount,
            per_target,
        })
    }
}

impl<Cond: ConditionConjunction> CostIncrease<Cond> {
    pub fn new(filter: ObjectFilter, amount: Value) -> Self {
        Self {
            filter,
            amount,
            condition: None,
            per_target: false,
        }
    }
    pub fn with_condition(mut self, condition: Cond) -> Self {
        self.condition = Some(match self.condition.take() {
            Some(existing) => existing.and(condition),
            None => condition,
        });
        self
    }

    pub fn with_per_target(mut self) -> Self {
        self.per_target = true;
        self
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq)]
/// The condition guarding this static ability, over whatever vocabulary the
/// phase using it speaks. Defaults to the resolved [`Condition`], so the
/// runtime spells it the way it always has.
#[derive(TagKeyWalk)]
pub struct CostIncreaseManaCost<Cond = Condition> {
    pub filter: ObjectFilter,
    pub cost: ManaCost,
    pub condition: Option<Cond>,
    pub per_target: bool,
}

impl<Cond> CostIncreaseManaCost<Cond> {
    /// Translate this ability's condition into another phase's vocabulary.
    pub fn try_map_condition<Cond2, Err>(
        self,
        map_condition: impl FnOnce(Cond) -> Result<Cond2, Err>,
    ) -> Result<CostIncreaseManaCost<Cond2>, Err> {
        let CostIncreaseManaCost {
            condition,
            filter,
            cost,
            per_target,
        } = self;
        Ok(CostIncreaseManaCost {
            condition: condition.map(map_condition).transpose()?,
            filter,
            cost,
            per_target,
        })
    }
}

impl<Cond: ConditionConjunction> CostIncreaseManaCost<Cond> {
    pub fn new(filter: ObjectFilter, cost: ManaCost) -> Self {
        Self {
            filter,
            cost,
            condition: None,
            per_target: false,
        }
    }
    pub fn with_condition(mut self, condition: Cond) -> Self {
        self.condition = Some(match self.condition.take() {
            Some(existing) => existing.and(condition),
            None => condition,
        });
        self
    }

    pub fn with_per_target(mut self) -> Self {
        self.per_target = true;
        self
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct ThisSpellCostReduction<Cond> {
    pub amount: Value,
    pub condition: Cond,
    pub affinity_filter: Option<ObjectFilter>,
    /// Limits this self-reduction to one alternative casting method.
    ///
    /// This is distinct from an object filter because the ability lives on the
    /// spell being cast and must inspect the casting choice currently being
    /// evaluated (for example, "less to cast this way" after flashback).
    pub alternative_cast: Option<crate::AlternativeCastKind>,
}

impl<Cond> ThisSpellCostReduction<Cond> {
    pub fn new(amount: Value, condition: Cond) -> Self {
        Self {
            amount,
            condition,
            affinity_filter: None,
            alternative_cast: None,
        }
    }

    pub fn with_affinity_filter(mut self, filter: ObjectFilter) -> Self {
        self.affinity_filter = Some(filter);
        self
    }

    pub fn with_alternative_cast(mut self, kind: crate::AlternativeCastKind) -> Self {
        self.alternative_cast = Some(kind);
        self
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct ThisSpellCostReductionManaCost<Cond> {
    pub cost: ManaCost,
    pub repetitions: Option<Value>,
    pub condition: Cond,
    /// See [`CostReductionManaCost::colored_only`] (CR 118.7b-c), including
    /// why a missing field defaults to `true`.
    #[cfg_attr(feature = "serde", serde(default = "colored_only_default_for_stale_data"))]
    pub colored_only: bool,
    /// Select a colored requirement actually present; only if none exists
    /// reduce generic mana instead. Distinct from an explicit hybrid symbol.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "std::ops::Not::not"))]
    pub one_mana_of_any_color: bool,
}

impl<Cond> ThisSpellCostReductionManaCost<Cond> {
    pub fn new(cost: ManaCost, condition: Cond) -> Self {
        Self {
            cost,
            repetitions: None,
            condition,
            colored_only: false,
            one_mana_of_any_color: false,
        }
    }

    pub fn with_colored_only(mut self, colored_only: bool) -> Self {
        self.colored_only = colored_only;
        self
    }

    pub fn with_repetitions(mut self, repetitions: Value) -> Self {
        self.repetitions = Some(repetitions);
        self
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct SetColorsForFilter {
    pub filter: ObjectFilter,
    pub color: ColorSet,
}

impl SetColorsForFilter {
    pub fn new(filter: ObjectFilter, color: ColorSet) -> Self {
        Self { filter, color }
    }
    pub fn with_condition<C>(self, _condition: C) -> Self {
        self
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq)]
/// The condition guarding this static ability, over whatever vocabulary the
/// phase using it speaks. Defaults to the resolved [`Condition`], so the
/// runtime spells it the way it always has.
#[derive(TagKeyWalk)]
pub struct RemoveCardTypesForFilter<Cond = Condition> {
    pub filter: ObjectFilter,
    pub types: Vec<CardType>,
    pub condition: Option<Cond>,
}

impl<Cond> RemoveCardTypesForFilter<Cond> {
    /// Translate this ability's condition into another phase's vocabulary.
    pub fn try_map_condition<Cond2, Err>(
        self,
        map_condition: impl FnOnce(Cond) -> Result<Cond2, Err>,
    ) -> Result<RemoveCardTypesForFilter<Cond2>, Err> {
        let RemoveCardTypesForFilter {
            condition,
            filter,
            types,
        } = self;
        Ok(RemoveCardTypesForFilter {
            condition: condition.map(map_condition).transpose()?,
            filter,
            types,
        })
    }
}

impl<Cond: ConditionConjunction> RemoveCardTypesForFilter<Cond> {
    pub fn new(filter: ObjectFilter, types: Vec<CardType>) -> Self {
        Self {
            filter,
            types,
            condition: None,
        }
    }
    pub fn with_condition(mut self, condition: Cond) -> Self {
        self.condition = Some(condition);
        self
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub enum ActivatedAbilityCostCondition {
    TargetsExactly { count: usize, filter: ObjectFilter },
    /// The ability being activated is an equip ability (CR 702.6), optionally
    /// one with a target matching `targeting`, read relative to the cost
    /// modifier's source ("equip abilities you activate that target this
    /// creature").
    EquipAbility { targeting: Option<ObjectFilter> },
    /// "This ability costs {N} less to activate": only the activated ability
    /// printed with it (CR 602.2b), by its index among the source's
    /// abilities. `None` until lowering binds the preceding activated ability;
    /// an unbound condition applies to every activated ability of the source.
    ThisAbility { ability_index: Option<usize> },
    /// Independent gates on the same priced activation. Appended for artifact compatibility.
    All(Vec<ActivatedAbilityCostCondition>),
    /// The actual selected activation carries this gameplay keyword.
    Keyword(crate::ActivatedAbilityKeyword),
    NonManaAbility,
    LoyaltyAbility,
    /// The activator, relative to the modifier's controller; not source ownership.
    Activator(PlayerFilter),
    /// The priced activation is the first ability with this keyword its
    /// activator activates this turn ("the first equip ability you activate
    /// each turn", "the first card you cycle each turn"); with
    /// `during_your_turn`, only during the activator's own turns ("during
    /// each of your turns"). Appended for artifact compatibility.
    FirstKeywordAbilityThisTurn {
        keyword: crate::ActivatedAbilityKeyword,
        during_your_turn: bool,
    },
    /// The priced activation is a mana ability ("Mana abilities of this land
    /// cost an additional 1 life to activate", Thran Portal). Appended for
    /// artifact compatibility.
    ManaAbility,
    /// The priced activation is the first activated ability of a source
    /// matching `filter` its activator activates this turn ("The first
    /// activated ability of an artifact you activate each turn costs {2} less
    /// to activate", Tezzeret, Betrayer of Flesh). Appended for artifact
    /// compatibility.
    FirstActivationOfMatchingSourceThisTurn { filter: ObjectFilter },
    /// The priced activation is the first activated ability its activator
    /// activates during their own turn that targets an object matching
    /// `filter` ("The first activated ability you activate during your turn
    /// that targets a creature you control costs {2} less to activate",
    /// Professor Hojo). Earlier activations are read from the turn's
    /// activation events and their recorded targets. Appended for artifact
    /// compatibility.
    FirstTargetingActivationDuringYourTurn { filter: ObjectFilter },
    /// The exact name on the original selected activation program.
    Named(String),
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub enum AttackCostCondition {
    PayGenericPerSourceCounter {
        counter_type: CounterType,
        amount_per_counter: u32,
    },
    ReturnPermanentsToOwnersHand {
        filter: ObjectFilter,
        count: u32,
    },
    SacrificePermanents {
        filter: ObjectFilter,
        count: u32,
    },
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub enum AttackingGroupAttackCondition {
    AtLeastNOtherCreaturesAttack(u32),
    BlackOrGreenCreatureAlsoAttacks,
    CreatureWithGreaterPowerAlsoAttacks,
    /// "can't block unless at least N other creatures block" (Orcish
    /// Conscripts): judged against the whole blocker declaration.
    AtLeastNOtherCreaturesBlock(u32),
    /// "can't block unless a creature with greater power also blocks" (Okk).
    CreatureWithGreaterPowerAlsoBlocks,
    CreatureOfColorsAlsoAttacks(crate::ColorSet),
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq)]
#[expect(
    clippy::large_enum_variant,
    reason = "defending-player conditions preserve typed object filters inline"
)]
#[derive(TagKeyWalk)]
pub enum DefendingPlayerAttackCondition {
    Controls(ObjectFilter),
    ControlsEnchantmentOrEnchantedPermanent,
    HasCardsInGraveyardOrMore(u32),
    IsMonarch,
    IsPoisoned,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq)]
#[expect(
    clippy::large_enum_variant,
    reason = "attack restrictions preserve typed conditions and filters inline"
)]
#[derive(TagKeyWalk)]
pub enum CantAttackUnlessConditionSpec<Cond = Condition> {
    AttackCost(AttackCostCondition),
    AttackingGroupCondition(AttackingGroupAttackCondition),
    BattlefieldCountAtLeast { filter: ObjectFilter, count: u32 },
    ControllerControlsMoreThanDefendingPlayer(ObjectFilter),
    ControllerGraveyardHasCardsAtLeast(u32),
    DefendingPlayerCondition(DefendingPlayerAttackCondition),
    OpponentWasDealtDamageThisTurn,
    SourceCondition(Cond),
}
impl<Cond> CantAttackUnlessConditionSpec<Cond> {
    /// Translate the source condition into another phase's vocabulary.
    pub fn try_map_condition<Cond2, Err>(
        self,
        map_condition: impl FnOnce(Cond) -> Result<Cond2, Err>,
    ) -> Result<CantAttackUnlessConditionSpec<Cond2>, Err> {
        use CantAttackUnlessConditionSpec as Spec;
        Ok(match self {
            Spec::SourceCondition(condition) => Spec::SourceCondition(map_condition(condition)?),
            Spec::AttackCost(cost) => Spec::AttackCost(cost),
            Spec::AttackingGroupCondition(group) => Spec::AttackingGroupCondition(group),
            Spec::BattlefieldCountAtLeast { filter, count } => {
                Spec::BattlefieldCountAtLeast { filter, count }
            }
            Spec::ControllerControlsMoreThanDefendingPlayer(filter) => {
                Spec::ControllerControlsMoreThanDefendingPlayer(filter)
            }
            Spec::ControllerGraveyardHasCardsAtLeast(count) => {
                Spec::ControllerGraveyardHasCardsAtLeast(count)
            }
            Spec::DefendingPlayerCondition(condition) => Spec::DefendingPlayerCondition(condition),
            Spec::OpponentWasDealtDamageThisTurn => Spec::OpponentWasDealtDamageThisTurn,
        })
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct EnterAsCopyAsEntersSpec<T, E, C, Cond, ICond = Condition> {
    pub filter: ObjectFilter,
    pub affected_filter: Option<ObjectFilter>,
    pub may: bool,
    pub enters_tapped_if_chosen: bool,
    /// If present, the copied characteristics expire at this duration instead
    /// of replacing the entering object's copiable values permanently.
    pub copy_duration: Option<Until>,
    pub linked_exile_pair: Option<EnterAsCopyLinkedExilePairSpec>,
    pub copy_source_self: bool,
    pub copy_source_enchanted: bool,
    pub name_override: Option<String>,
    pub added_colors: ColorSet,
    pub added_card_types: Vec<CardType>,
    /// "except it's a Vehicle artifact ... and it loses all other card types"
    /// (Imposter Mech): the copy's card types are exactly `added_card_types`.
    #[cfg_attr(feature = "serde", serde(default))]
    pub removes_other_card_types: bool,
    #[cfg_attr(feature = "serde", serde(default))]
    pub added_supertypes: Vec<Supertype>,
    pub removed_supertypes: Vec<Supertype>,
    pub added_subtypes: Vec<Subtype>,
    pub added_abilities: Vec<AbilityModel<T, E, C, Cond, ICond>>,
    pub set_base_power_toughness: Option<(i32, i32)>,
    /// Add the extra abilities only when the chosen copy source matches this filter.
    #[cfg_attr(feature = "serde", serde(default))]
    pub additional_counters: Vec<(crate::CounterType, u32)>,
    /// Additional batches use the entering object’s own announced X (zero when uncast).
    pub additional_x_counters: Vec<crate::CounterType>,
    /// Retain other copiable abilities of this source, excluding this copy occurrence.
    pub keep_other_source_abilities: bool,
    #[cfg_attr(feature = "serde", serde(default))]
    pub additional_counters_source_filter: Option<ObjectFilter>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub added_abilities_source_filter: Option<ObjectFilter>,
    pub set_base_power_toughness_from_self: bool,
    /// Extra counters placed only when the chosen copy source matches the
    /// entry's filter ("it enters with an additional +1/+1 counter on it if
    /// it's a creature, … loyalty counter … if it's a planeswalker").
    #[cfg_attr(feature = "serde", serde(default))]
    pub conditional_additional_counters: Vec<ConditionalAdditionalCounters>,
    /// What else happens once a copy was chosen ("When you do, exile that
    /// card", "If you do, it gains haste until end of turn").
    #[cfg_attr(feature = "serde", serde(default))]
    pub copy_followups: Vec<EnterAsCopyFollowup>,
}

/// A consequence of choosing a copy for an enter-as-copy replacement.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub enum EnterAsCopyFollowup {
    /// "When you do, exile that card": a reflexive triggered ability
    /// (CR 603.12) that exiles the copied object if it's still where it was.
    ExileCopiedObject,
    /// "If you do, it gains haste until end of turn": part of the
    /// replacement, applied as the copy enters.
    GainsHasteUntilEndOfTurn,
    /// "When you do, tap the copied creature and it doesn't untap during its
    /// controller's untap step for as long as you control this creature"
    /// (Wall of Stolen Identity): a reflexive triggered ability (CR 603.12).
    TapCopiedObjectFrozenWhileYouControlSource,
    /// "except it doesn't copy that creature's color" (Vesuvan Doppelganger,
    /// CR 707.9b): the copy keeps the entering object's own colors. Applied as
    /// the copy's copiable values are set, not as a later effect.
    RetainOwnColors,
    /// Apply the embalm copy exceptions only if the entering token was embalmed.
    RetainEmbalmCharacteristics,
    /// Add the chosen permanent's counter kinds and quantities to the entry event.
    CountersFromCopiedPermanent,
    /// An exception to the resulting copy's characteristics, selected against
    /// the entering object (not the permanent being copied). Frozen once
    /// when this copy replacement applies, before later entry instructions.
    ConditionalCharacteristics {
        entering_filter: ObjectFilter,
        remove_mana_cost: bool,
        set_base_power_toughness: Option<(i32, i32)>,
    },
    /// A frozen copy exception, independent of its printed source name.
    RemoveManaCost,

}

/// One conditional counter batch for an enter-as-copy replacement.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct ConditionalAdditionalCounters {
    pub counter_type: crate::CounterType,
    pub count: u32,
    pub source_filter: ObjectFilter,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk)]
pub struct EnterAsCopyLinkedExilePairSpec {
    pub counter_type: CounterType,
}

impl<T, E, C, Cond, ICond> crate::GrantStaticAbility for StaticAbility<T, E, C, Cond, ICond>
where
    T: Clone + PartialEq + std::fmt::Debug + 'static,
    E: Clone + PartialEq + std::fmt::Debug + 'static,
    C: Clone + PartialEq + std::fmt::Debug + 'static,
    Cond: Clone + PartialEq + std::fmt::Debug + 'static,
    ICond: Clone + PartialEq + std::fmt::Debug + ConditionConjunction + 'static,
{
    fn grant_flash() -> Self {
        Self::flash()
    }

    fn grant_display(&self) -> String {
        self.display()
    }

    fn grant_has_flash(&self) -> bool {
        self.id() == StaticAbilityId::Flash
    }

    fn grant_is_source_owner_graveyard_exile(&self) -> bool {
        matches!(&self.payload,
            StaticAbilityPayload::ExileToExileInsteadOfGraveyard {
                filter, graveyard_owner: PlayerFilter::OwnerOf(crate::ObjectRef::FilterCandidate),
                exclude_cycled: false, link_to_source: false,
            } if *filter == ObjectFilter::source())
    }

    fn grant_is_source_any_graveyard_exile(&self) -> bool {
        matches!(&self.payload,
            StaticAbilityPayload::ExileToExileInsteadOfGraveyard {
                filter, graveyard_owner: PlayerFilter::Any,
                exclude_cycled: false, link_to_source: false,
            } if *filter == ObjectFilter::source())
    }

    fn grant_source_added_subtypes(&self) -> Option<Vec<crate::Subtype>> {
        match &self.payload {
            StaticAbilityPayload::AddSubtypes { filter, subtypes }
                if *filter == ObjectFilter::source() && !subtypes.is_empty() =>
            {
                Some(subtypes.clone())
            }
            _ => None,
        }
    }
}

impl LandwalkKind {
    pub fn display(self) -> String {
        match self {
            Self::Subtype {
                subtype,
                snow: false,
            } => format!("{subtype}walk"),
            Self::Subtype {
                subtype,
                snow: true,
            } => format!("Snow {subtype}walk"),
            Self::AnyLand => "Landwalk".to_string(),
            Self::NonbasicLand => "Nonbasic landwalk".to_string(),
            Self::ArtifactLand => "Artifact landwalk".to_string(),
            Self::LegendaryLand => "Legendary landwalk".to_string(),
            Self::SnowLand => "Snow landwalk".to_string(),
            Self::ChosenType { snow: false } => "Landwalk of the chosen type".to_string(),
            Self::ChosenType { snow: true } => "Snow landwalk of the chosen type".to_string(),
            Self::SacrificedLandTypes => {
                "Landwalk of each of the land types of the sacrificed land".to_string()
            }
        }
    }
}

/// A completely parsed rules-text alternative. Source labels are presentation
/// only; execution selects typed abilities and programs by the removal mask.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct OptionalTextFragmentVariant<T, E, C, Cond, ICond = Condition> {
    pub removed: u64,
    pub abilities: Vec<AbilityModel<T, E, C, Cond, ICond>>,
    pub ability_labels: Vec<String>,
    pub spell_effect: Option<crate::ResolutionProgram<E>>,
    pub aura_attach_filter: Option<crate::AuraAttachmentFilter>,
    pub canonical_text: String,
}
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct OptionalTextFragmentsSpec<T, E, C, Cond, ICond = Condition> {
    pub labels: Vec<String>,
    pub variants: Vec<OptionalTextFragmentVariant<T, E, C, Cond, ICond>>,
    /// Immutable source slots whose acquisition/history owner survives changes.
    pub invariant_slots: Vec<usize>,
    pub current_removed: u64,
    pub casting_payment: Option<usize>,
}
impl<T,E,C,Cond,ICond> OptionalTextFragmentsSpec<T,E,C,Cond,ICond> {
    pub fn complete_mask(&self)->Option<u64>{(self.labels.len()<64).then(||(1u64<<self.labels.len())-1)}
    pub fn variant(&self,mask:u64)->Option<&OptionalTextFragmentVariant<T,E,C,Cond,ICond>>{self.variants.iter().find(|variant|variant.removed==mask)}
    pub fn selection_matches_payments(&self,mask:u64,payments:u32)->bool{
        self.complete_mask().is_some_and(|all|mask & !all == 0 && mask.count_ones()==payments.min(self.labels.len() as u32))
    }
    pub fn validate(&self)->Result<(),&'static str>{
        if self.labels.len()>12{return Err("optional text fragment variant resource limit exceeded")}
        let count=1usize<<self.labels.len();
        if self.variants.len()!=count{return Err("optional text fragment plan omits a typed subset")}
        for (mask,variant) in self.variants.iter().enumerate(){
            if variant.removed!=mask as u64{return Err("optional text fragment variants are not uniquely ordered")}
            if variant.ability_labels.len()!=variant.abilities.len(){return Err("optional text fragment ability labels are incomplete")}
            if variant.abilities.len()!=self.variants[0].abilities.len(){return Err("optional text fragment changes the ability acquisition shape")}
        }
        if self.current_removed & !self.complete_mask().unwrap_or(0)!=0{return Err("optional text fragment selection contains an unknown fragment")}
        if self.invariant_slots.iter().any(|slot|*slot>=self.variants[0].abilities.len()){return Err("optional text fragment invariant slot is missing")}
        Ok(())
    }
}
