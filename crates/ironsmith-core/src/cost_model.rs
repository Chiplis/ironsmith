use crate::tag::TagKeyWalk;

use crate::types::CardType;
use crate::{ColorSet, CounterType, ManaCost, ObjectFilter, Value};

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, Eq, TagKeyWalk, Hash)]
pub enum DynamicManaDisplayHint {
    Default,
    ManaEqualTo,
    EnchantedCreatureManaCost,
    /// "{10}. This cost is reduced by {2} for each basic land type among
    /// lands you control" (Draco): see [`DynamicManaCost::reduced_for_each`].
    /// Appended.
    ReducedForEach,
}

impl Default for DynamicManaDisplayHint {
    fn default() -> Self {
        Self::Default
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct DynamicManaCost {
    pub base: ManaCost,
    /// Resolve the base portion from the object whose spell or ability is
    /// being paid for. This preserves colored and hybrid pips, unlike a mana
    /// value expression, and intentionally fails for cards with no mana cost.
    pub source_mana_cost: bool,
    /// Reduce this cost by the source object's mana cost when this predicate holds.
    /// Reduction preserves colored symbols and the payer's hybrid choices.
    #[cfg_attr(feature = "serde", serde(default))]
    pub source_mana_cost_reduction_condition: Option<Box<crate::Condition>>,
    pub x_value: Option<Value>,
    pub additional_generic: Option<Value>,
    pub multiplier: Option<Value>,
    pub display_hint: DynamicManaDisplayHint,
    /// The exact object whose mana cost is paid. Unlike mana value, this
    /// preserves colored, hybrid, snow and Phyrexian symbols. Announcement
    /// binds cost-choice references before the total cost is locked.
    #[cfg_attr(feature = "serde", serde(default))]
    pub mana_cost_of: Option<Box<crate::ChooseSpec>>,
    /// The operand is the exact original object retained by this spell's
    /// cast-origin snapshot. A later incarnation or the proposed spell's own
    /// definition cannot supply this price. Requires a specific object operand.
    #[cfg_attr(feature="serde",serde(default))]
    pub mana_cost_of_cast_origin: bool,
    /// "its mana cost reduced by {2}" (Flash): generic mana removed from the
    /// resolved cost; colored requirements are never reduced (CR 601.2f).
    #[cfg_attr(feature = "serde", serde(default))]
    pub generic_reduction: u32,
}

impl DynamicManaCost {
    pub fn new(
        base: ManaCost,
        x_value: Option<Value>,
        additional_generic: Option<Value>,
        multiplier: Option<Value>,
        display_hint: DynamicManaDisplayHint,
    ) -> Self {
        Self {
            base,
            source_mana_cost: false,
            source_mana_cost_reduction_condition: None,
            x_value,
            additional_generic,
            multiplier,
            display_hint,
            mana_cost_of: None,
            mana_cost_of_cast_origin: false,
            generic_reduction: 0,
        }
    }

    pub fn from_x(base: ManaCost, x_value: Value) -> Self {
        Self::new(
            base,
            Some(x_value),
            None,
            None,
            DynamicManaDisplayHint::Default,
        )
    }

    pub fn generic_equal_to(value: Value) -> Self {
        Self::new(
            ManaCost::new(),
            None,
            Some(value),
            None,
            DynamicManaDisplayHint::ManaEqualTo,
        )
    }

    /// A printed cost reduced by `per` generic mana for each unit of `count`
    /// ("{5}{R}. This cost is reduced by {1} for each instant and sorcery card
    /// in your graveyard"). Only the generic part can be reduced (CR 601.2f,
    /// 118.7d): the colored symbols stay in `base`, and the printed generic
    /// amount minus the reduction is `additional_generic`, clamped at zero
    /// when the cost is determined.
    pub fn reduced_for_each(printed: &ManaCost, per: u32, count: Value) -> Self {
        let generic = printed.generic_mana_total();
        let colored = ManaCost::from_pips(
            printed
                .pips()
                .iter()
                .filter(|pip| {
                    !(pip.len() == 1 && matches!(pip[0], crate::mana::ManaSymbol::Generic(_)))
                })
                .cloned()
                .collect(),
        );
        Self::new(
            colored,
            None,
            Some(Value::Add(
                Box::new(Value::Fixed(i32::try_from(generic).unwrap_or(i32::MAX))),
                Box::new(Value::Scaled(
                    Box::new(count),
                    -i32::try_from(per).unwrap_or(i32::MAX),
                )),
            )),
            None,
            DynamicManaDisplayHint::ReducedForEach,
        )
    }

    /// The parts of a [`Self::reduced_for_each`] cost: the printed cost, the
    /// per-unit generic reduction, and the counted value.
    pub fn reduced_for_each_parts(&self) -> Option<(ManaCost, u32, &Value)> {
        if self.display_hint != DynamicManaDisplayHint::ReducedForEach
            || self.x_value.is_some()
            || self.multiplier.is_some()
        {
            return None;
        }
        let Some(Value::Add(printed_generic, reduction)) = self.additional_generic.as_ref() else {
            return None;
        };
        let (Value::Fixed(generic), Value::Scaled(count, per)) =
            (printed_generic.as_ref(), reduction.as_ref())
        else {
            return None;
        };
        if *per >= 0 || *generic < 0 {
            return None;
        }
        let mut pips = Vec::new();
        if *generic > 0 {
            pips.push(vec![crate::mana::ManaSymbol::Generic(
                u8::try_from(*generic).unwrap_or(u8::MAX),
            )]);
        }
        pips.extend(self.base.pips().iter().cloned());
        Some((ManaCost::from_pips(pips), per.unsigned_abs(), count.as_ref()))
    }

    pub fn from_source_mana_cost() -> Self {
        Self {
            base: ManaCost::new(),
            source_mana_cost: true,
            source_mana_cost_reduction_condition: None,
            x_value: None,
            additional_generic: None,
            multiplier: None,
            display_hint: DynamicManaDisplayHint::Default,
            mana_cost_of: None,
            mana_cost_of_cast_origin: false,
            generic_reduction: 0,
        }
    }

    pub fn from_object_mana_cost(object: crate::ChooseSpec) -> Self {
        let mut cost = Self::new(ManaCost::new(), None, None, None, DynamicManaDisplayHint::Default);
        cost.mana_cost_of = Some(Box::new(object));
        cost
    }

    pub fn resolved_static_base(&self) -> Option<ManaCost> {
        if !self.source_mana_cost
            && !self.mana_cost_of_cast_origin
            && self.mana_cost_of.is_none()
            && self.source_mana_cost_reduction_condition.is_none()
            && self.x_value.is_none()
            && self.additional_generic.is_none()
            && self.multiplier.is_none()
            && self.generic_reduction == 0
        {
            return Some(self.base.clone());
        }
        None
    }

    pub fn display(&self) -> String {
        if self.mana_cost_of.is_some() {
            if self.x_value.is_none() && self.additional_generic.is_none() && self.multiplier.is_none() {
                if self.generic_reduction > 0 {
                    return format!("its mana cost reduced by {{{}}}", self.generic_reduction);
                }
                return if self.display_hint == DynamicManaDisplayHint::EnchantedCreatureManaCost {
                    "pay enchanted creature's mana cost".into()
                } else { "its mana cost".into() };
            }
        }
        if self.source_mana_cost
            && self.x_value.is_none()
            && self.additional_generic.is_none()
            && self.multiplier.is_none()
        {
            return "its mana cost".to_string();
        }
        match self.display_hint {
            DynamicManaDisplayHint::ManaEqualTo => {
                if let Some(value) = self.additional_generic.as_ref() {
                    return format!("mana equal to {}", audit_value_text(value));
                }
            }
            DynamicManaDisplayHint::ReducedForEach => {
                if let Some((printed, per, count)) = self.reduced_for_each_parts() {
                    return format!(
                        "{}. This cost is reduced by {{{per}}} for each {}",
                        printed.to_oracle(),
                        audit_for_each_text(count)
                    );
                }
            }
            DynamicManaDisplayHint::Default | DynamicManaDisplayHint::EnchantedCreatureManaCost => {}
        }

        let mut text = if self.base.is_empty() {
            "{0}".to_string()
        } else {
            self.base.to_oracle()
        };
        if self.generic_reduction > 0 {
            text.push_str(&format!(" reduced by {{{}}}", self.generic_reduction));
        }
        if let Some(value) = self.x_value.as_ref() {
            text.push_str(&format!(", where X is {}", audit_value_text(value)));
        }
        if let Some(value) = self.additional_generic.as_ref() {
            text.push_str(&format!(" plus an additional {{{value:?}}}"));
        }
        if let Some(value) = self.multiplier.as_ref() {
            text.push_str(&format!(" for each {}", audit_for_each_text(value)));
        }
        text
    }
}

/// A dynamic cost's value in words during a semantic audit (the installed
/// structural value reader); its Debug form otherwise, as before.
fn audit_value_text(value: &Value) -> String {
    crate::semantic_audit::described_value(value).unwrap_or_else(|| format!("{value:?}"))
}

/// "for each card in your hand": a counted value read as the counted noun
/// ("the number of cards in your hand" -> "card in your hand").
fn audit_for_each_text(value: &Value) -> String {
    let Some(described) = crate::semantic_audit::described_value(value) else {
        return format!("{value:?}");
    };
    let Some(counted) = described.strip_prefix("the number of ") else {
        return described;
    };
    // Singular nouns up to the first relative or prepositional word.
    const STOP: [&str; 12] = [
        "in", "on", "you", "your", "with", "that", "among", "an", "the", "from", "attached", "an",
    ];
    let mut in_head = true;
    counted
        .split(' ')
        .map(|word| {
            if STOP.contains(&word) {
                in_head = false;
            }
            if in_head && word.len() > 3 && word.ends_with('s') && !word.ends_with("ss") {
                word[..word.len() - 1].to_string()
            } else {
                word.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq)]
#[expect(
    clippy::large_enum_variant,
    reason = "costs retain typed object-filter and effect values inline across crate boundaries"
)]
#[derive(TagKeyWalk, Hash)]
pub enum Cost<E> {
    Mana(ManaCost),
    DynamicMana(DynamicManaCost),
    Tap,
    Untap,
    DiscardSource,
    SacrificeSelf,
    Sacrifice(ObjectFilter),
    Discard {
        count: u32,
        card_types: Vec<CardType>,
    },
    DiscardHand,
    RemoveCounters {
        counter_type: CounterType,
        count: u32,
    },
    AddCounters {
        counter_type: CounterType,
        count: u32,
    },
    RemoveAnyCountersFromSource {
        counter_type: Option<CounterType>,
        display_x: bool,
        remove_all: bool,
    },
    Energy(Value),
    Mill(Value),
    Life(Value),
    ExileSelf,
    ExileFromHand {
        count: u32,
        color_filter: Option<ColorSet>,
    },
    ExileFromGraveyard {
        count: u32,
        card_types: Vec<CardType>,
    },
    ReturnSelfToHand,
    Effect(E),
}

impl<E> Cost<E> {
    pub fn effect_ref(&self) -> Option<&E> {
        match self {
            Self::Effect(effect) => Some(effect),
            _ => None,
        }
    }

    pub fn validated_effect(effect: E) -> Self {
        Self::Effect(effect)
    }

    pub fn try_from_runtime_effect(effect: E) -> Result<Self, String> {
        Ok(Self::Effect(effect))
    }

    pub fn mana(mana_cost: ManaCost) -> Self {
        Self::Mana(mana_cost)
    }

    pub fn dynamic_mana(dynamic_mana: DynamicManaCost) -> Self {
        Self::DynamicMana(dynamic_mana)
    }

    pub fn discard_source() -> Self {
        Self::DiscardSource
    }

    pub fn sacrifice_self() -> Self {
        Self::SacrificeSelf
    }

    pub fn sacrifice(filter: ObjectFilter) -> Self {
        Self::Sacrifice(filter)
    }

    pub fn effect(effect: impl Into<E>) -> Self {
        Self::Effect(effect.into())
    }

    pub fn discard(count: u32, card_type: Option<CardType>) -> Self {
        Self::Discard {
            count,
            card_types: card_type.into_iter().collect(),
        }
    }

    pub fn discard_types(count: u32, card_types: Vec<CardType>) -> Self {
        Self::Discard { count, card_types }
    }

    pub fn remove_counters(counter_type: CounterType, count: u32) -> Self {
        Self::RemoveCounters {
            counter_type,
            count,
        }
    }

    pub fn add_counters(counter_type: CounterType, count: u32) -> Self {
        Self::AddCounters {
            counter_type,
            count,
        }
    }

    pub fn remove_any_counters_from_source(
        counter_type: Option<CounterType>,
        display_x: bool,
    ) -> Self {
        Self::RemoveAnyCountersFromSource {
            counter_type,
            display_x,
            remove_all: false,
        }
    }

    pub fn remove_all_counters_from_source(counter_type: Option<CounterType>) -> Self {
        Self::RemoveAnyCountersFromSource {
            counter_type,
            display_x: false,
            remove_all: true,
        }
    }

    pub fn discard_hand() -> Self {
        Self::DiscardHand
    }

    pub fn tap() -> Self {
        Self::Tap
    }

    pub fn untap() -> Self {
        Self::Untap
    }

    pub fn life(amount: impl Into<Value>) -> Self {
        Self::Life(amount.into())
    }

    pub fn energy(amount: impl Into<Value>) -> Self {
        Self::Energy(amount.into())
    }

    pub fn mill(count: impl Into<Value>) -> Self {
        Self::Mill(count.into())
    }

    pub fn exile_self() -> Self {
        Self::ExileSelf
    }

    pub fn exile_from_hand(count: u32, color_filter: Option<ColorSet>) -> Self {
        Self::ExileFromHand {
            count,
            color_filter,
        }
    }

    pub fn exile_from_graveyard(count: u32, card_types: Vec<CardType>) -> Self {
        Self::ExileFromGraveyard { count, card_types }
    }

    pub fn return_self_to_hand() -> Self {
        Self::ReturnSelfToHand
    }

    pub fn try_map_effect<E2, Error>(
        self,
        mut map_effect: impl FnMut(E) -> Result<E2, Error>,
    ) -> Result<Cost<E2>, Error> {
        Ok(match self {
            Self::Mana(mana) => Cost::Mana(mana),
            Self::DynamicMana(dynamic_mana) => Cost::DynamicMana(dynamic_mana),
            Self::Tap => Cost::Tap,
            Self::Untap => Cost::Untap,
            Self::DiscardSource => Cost::DiscardSource,
            Self::SacrificeSelf => Cost::SacrificeSelf,
            Self::Sacrifice(filter) => Cost::Sacrifice(filter),
            Self::Discard { count, card_types } => Cost::Discard { count, card_types },
            Self::DiscardHand => Cost::DiscardHand,
            Self::RemoveCounters {
                counter_type,
                count,
            } => Cost::RemoveCounters {
                counter_type,
                count,
            },
            Self::AddCounters {
                counter_type,
                count,
            } => Cost::AddCounters {
                counter_type,
                count,
            },
            Self::RemoveAnyCountersFromSource {
                counter_type,
                display_x,
                remove_all,
            } => Cost::RemoveAnyCountersFromSource {
                counter_type,
                display_x,
                remove_all,
            },
            Self::Energy(amount) => Cost::Energy(amount),
            Self::Mill(count) => Cost::Mill(count),
            Self::Life(amount) => Cost::Life(amount),
            Self::ExileSelf => Cost::ExileSelf,
            Self::ExileFromHand {
                count,
                color_filter,
            } => Cost::ExileFromHand {
                count,
                color_filter,
            },
            Self::ExileFromGraveyard { count, card_types } => {
                Cost::ExileFromGraveyard { count, card_types }
            }
            Self::ReturnSelfToHand => Cost::ReturnSelfToHand,
            Self::Effect(effect) => Cost::Effect(map_effect(effect)?),
        })
    }
}

impl<E> CostComponent for Cost<E>
where
    E: Clone + std::fmt::Debug + PartialEq,
{
    fn mana(mana_cost: ManaCost) -> Self {
        Self::Mana(mana_cost)
    }

    fn display(&self) -> String {
        match self {
            Self::Mana(cost) => cost.payment_surface(),
            Self::DynamicMana(cost) => cost.display(),
            Self::Tap => "{T}".to_string(),
            Self::Untap => "{Q}".to_string(),
            Self::DiscardSource => "discard this card".to_string(),
            Self::SacrificeSelf => "sacrifice this permanent".to_string(),
            Self::Sacrifice(_) => "sacrifice a permanent".to_string(),
            Self::Discard { count, .. } => format!("discard {count}"),
            Self::DiscardHand => {
                format!("discard {} hand", crate::filter_model::payer_possessive())
            }
            Self::RemoveCounters {
                counter_type,
                count,
            } => format!("remove {count} {counter_type:?} counters"),
            Self::AddCounters {
                counter_type,
                count,
            } => format!("put {count} {counter_type:?} counters"),
            Self::RemoveAnyCountersFromSource {
                counter_type,
                display_x,
                remove_all,
            } => format!("remove any counters {counter_type:?} {display_x} {remove_all}"),
            Self::Energy(amount) => format!("pay {amount:?} energy"),
            Self::Mill(count) => format!("mill {count:?}"),
            Self::Life(amount) => format!("pay {amount:?} life"),
            Self::ExileSelf => "exile this card".to_string(),
            Self::ExileFromHand { count, .. } => format!("exile {count} card(s) from hand"),
            Self::ExileFromGraveyard { count, card_types } => {
                let type_text = describe_card_type_cost_list(card_types);
                let card_word = if *count == 1 { "card" } else { "cards" };
                format!("exile {count} {type_text}{card_word} from your graveyard")
            }
            Self::ReturnSelfToHand => "return this permanent to its owner's hand".to_string(),
            Self::Effect(_) => "effect".to_string(),
        }
    }

    fn sacrifice_filter(&self) -> Option<&ObjectFilter> {
        match self {
            Self::Sacrifice(filter) => Some(filter),
            _ => None,
        }
    }

    fn is_mana_cost(&self) -> bool {
        matches!(self, Self::Mana(_) | Self::DynamicMana(_))
    }

    fn mana_cost_ref(&self) -> Option<&ManaCost> {
        match self {
            Self::Mana(cost) => Some(cost),
            _ => None,
        }
    }

    fn dynamic_mana_cost_ref(&self) -> Option<&DynamicManaCost> {
        match self {
            Self::DynamicMana(cost) => Some(cost),
            _ => None,
        }
    }

    fn exile_from_graveyard_details(&self) -> Option<(u32, &[CardType])> {
        match self {
            Self::ExileFromGraveyard { count, card_types } => Some((*count, card_types)),
            _ => None,
        }
    }

    fn is_loyalty_activation_cost(&self) -> bool {
        matches!(
            self,
            Self::RemoveCounters {
                counter_type: CounterType::Loyalty,
                ..
            } | Self::AddCounters {
                counter_type: CounterType::Loyalty,
                ..
            } | Self::RemoveAnyCountersFromSource {
                counter_type: Some(CounterType::Loyalty),
                ..
            }
        )
    }
}

impl<E> CoreCostComponent for Cost<E>
where
    E: Clone + std::fmt::Debug + PartialEq,
{
    fn tap_cost() -> Self {
        Self::Tap
    }
}

fn describe_card_type_cost_list(card_types: &[CardType]) -> String {
    match card_types {
        [] => String::new(),
        [one] => format!("{} ", one.to_string().to_ascii_lowercase()),
        [left, right] => format!(
            "{} and/or {} ",
            left.to_string().to_ascii_lowercase(),
            right.to_string().to_ascii_lowercase()
        ),
        _ => {
            let names = card_types
                .iter()
                .map(|card_type| card_type.to_string().to_ascii_lowercase())
                .collect::<Vec<_>>();
            format!("{} ", names.join(", "))
        }
    }
}

pub trait CostComponent: Clone + std::fmt::Debug + PartialEq {
    fn mana(mana_cost: ManaCost) -> Self;

    fn display(&self) -> String;

    /// The price as the object of "by paying ..." ("{E}", "{2}{G}"). A
    /// cost whose display is a payment instruction ("Pay {E}") names only
    /// what is paid.
    fn price_display(&self) -> String {
        self.display()
    }

    fn sacrifice_filter(&self) -> Option<&ObjectFilter> {
        None
    }

    fn is_mana_cost(&self) -> bool {
        false
    }

    fn requires_tap(&self) -> bool {
        false
    }

    fn life_amount(&self) -> Option<u32> {
        None
    }

    fn is_sacrifice_self(&self) -> bool {
        false
    }

    fn is_loyalty_activation_cost(&self) -> bool {
        false
    }

    fn discard_details(&self) -> Option<(u32, Option<CardType>)> {
        None
    }

    fn exile_from_graveyard_excludes_source(&self) -> bool {
        false
    }

    fn exile_from_hand_details(&self) -> Option<(u32, Option<ColorSet>)> {
        None
    }

    fn exile_from_graveyard_details(&self) -> Option<(u32, &[CardType])> {
        None
    }

    fn mana_cost_ref(&self) -> Option<&ManaCost> {
        None
    }

    fn dynamic_mana_cost_ref(&self) -> Option<&DynamicManaCost> {
        None
    }
}

pub trait CoreCostComponent: CostComponent {
    fn tap_cost() -> Self;
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub enum TotalCostKind<C> {
    All(Vec<C>),
    OneOf(Vec<TotalCost<C>>),
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct TotalCost<C> {
    kind: TotalCostKind<C>,
}

impl<C> TotalCost<C> {
    pub fn free() -> Self {
        Self::from_costs(vec![])
    }

    pub fn from_cost(cost: C) -> Self {
        Self::from_costs(vec![cost])
    }

    pub fn from_costs(costs: Vec<C>) -> Self {
        Self {
            kind: TotalCostKind::All(costs),
        }
    }

    pub fn one_of(branches: Vec<TotalCost<C>>) -> Self {
        Self {
            kind: TotalCostKind::OneOf(branches),
        }
    }

    pub fn kind(&self) -> &TotalCostKind<C> {
        &self.kind
    }

    pub fn as_all(&self) -> Option<&[C]> {
        match &self.kind {
            TotalCostKind::All(costs) => Some(costs),
            TotalCostKind::OneOf(_) => None,
        }
    }

    pub fn as_one_of(&self) -> Option<&[TotalCost<C>]> {
        match &self.kind {
            TotalCostKind::All(_) => None,
            TotalCostKind::OneOf(branches) => Some(branches),
        }
    }

    pub fn costs(&self) -> &[C] {
        self.as_all()
            .expect("TotalCost::costs called for an alternative cost")
    }

    /// Enumerate concrete payments in authored order. A free payment yields an
    /// empty slice, while a choice with no alternatives yields no payments.
    pub fn payment_branches(&self) -> impl Iterator<Item = &[C]> {
        let mut siblings = std::slice::from_ref(self).iter();
        let mut parents = Vec::new();
        std::iter::from_fn(move || loop {
            match siblings.next().map(|cost| &cost.kind) {
                Some(TotalCostKind::All(parts)) => return Some(parts.as_slice()),
                Some(TotalCostKind::OneOf(branches)) => {
                    parents.push(std::mem::replace(&mut siblings, branches.iter()));
                }
                None => siblings = parents.pop()?,
            }
        })
    }

    /// Edit the ordered components of each payable alternative, including free
    /// ones. Nested choices and their branch indices are preserved.
    pub fn edit_payment_branches(&mut self, edit: &mut impl FnMut(&mut Vec<C>)) {
        match &mut self.kind {
            TotalCostKind::All(costs) => edit(costs),
            TotalCostKind::OneOf(branches) => {
                for branch in branches {
                    branch.edit_payment_branches(edit);
                }
            }
        }
    }

    /// A component is mandatory only if every alternative contains a match.
    /// A choice without any alternatives cannot establish a requirement.
    pub fn every_branch_requires(&self, required: fn(&C) -> bool) -> bool {
        match &self.kind {
            TotalCostKind::All(costs) => costs.iter().any(required),
            TotalCostKind::OneOf(branches) => {
                !branches.is_empty()
                    && branches
                        .iter()
                        .all(|branch| branch.every_branch_requires(required))
            }
        }
    }

    pub fn try_map<C2, Error>(
        self,
        mut map_cost: impl FnMut(C) -> Result<C2, Error>,
    ) -> Result<TotalCost<C2>, Error> {
        self.try_map_with(&mut map_cost)
    }

    fn try_map_with<C2, Error>(
        self,
        map_cost: &mut impl FnMut(C) -> Result<C2, Error>,
    ) -> Result<TotalCost<C2>, Error> {
        match self.kind {
            TotalCostKind::All(all) => {
                let mut costs = Vec::with_capacity(all.len());
                for cost in all {
                    costs.push(map_cost(cost)?);
                }
                Ok(TotalCost::from_costs(costs))
            }
            TotalCostKind::OneOf(branches) => {
                let mut mapped = Vec::with_capacity(branches.len());
                for branch in branches {
                    mapped.push(branch.try_map_with(map_cost)?);
                }
                Ok(TotalCost::one_of(mapped))
            }
        }
    }

    pub fn is_free(&self) -> bool {
        self.payment_branches().any(<[_]>::is_empty)
    }
}

impl<C> Default for TotalCost<C> {
    fn default() -> Self {
        Self::free()
    }
}

impl<C: CostComponent> TotalCost<C> {
    pub fn mana(mana_cost: ManaCost) -> Self {
        Self::from_cost(C::mana(mana_cost))
    }

    pub fn non_mana_costs(&self) -> impl Iterator<Item = &C> {
        self.costs().iter().filter(|cost| !cost.is_mana_cost())
    }

    pub fn has_non_mana_costs(&self) -> bool {
        self.payment_branches().flatten().any(|cost| !cost.is_mana_cost())
    }

    pub fn has_loyalty_activation_cost(&self) -> bool {
        self.payment_branches().flatten().any(CostComponent::is_loyalty_activation_cost)
    }

    pub fn display(&self) -> String {
        match &self.kind {
            TotalCostKind::All(costs) => {
                if costs.is_empty() {
                    return "Free".to_string();
                }
                let parts: Vec<String> = costs
                    .iter()
                    .map(|c| c.display())
                    .filter(|part| !part.trim().is_empty())
                    .collect();
                if parts.is_empty() {
                    return "Free".to_string();
                }
                parts.join(", ")
            }
            TotalCostKind::OneOf(branches) => {
                let parts: Vec<String> = branches.iter().map(Self::display).collect();
                if parts.is_empty() {
                    "Free".to_string()
                } else {
                    parts.join(" or ")
                }
            }
        }
    }

    pub fn mana_cost(&self) -> Option<&ManaCost> {
        match &self.kind {
            TotalCostKind::All(costs) => costs.iter().find_map(|c| c.mana_cost_ref()),
            TotalCostKind::OneOf(_) => None,
        }
    }

    pub fn dynamic_mana_cost(&self) -> Option<&DynamicManaCost> {
        match &self.kind {
            TotalCostKind::All(costs) => costs.iter().find_map(|c| c.dynamic_mana_cost_ref()),
            TotalCostKind::OneOf(_) => None,
        }
    }
}

impl<C: CostComponent> From<ManaCost> for TotalCost<C> {
    fn from(mana_cost: ManaCost) -> Self {
        Self::mana(mana_cost)
    }
}

impl<C> From<C> for TotalCost<C> {
    fn from(cost: C) -> Self {
        Self::from_cost(cost)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ManaSymbol;

    #[test]
    fn total_cost_all_display_and_free() {
        let cost: TotalCost<Cost<()>> = TotalCost::from_costs(vec![
            Cost::mana(ManaCost::from_symbols(vec![ManaSymbol::Generic(2)])),
            Cost::life(Value::Fixed(3)),
        ]);

        assert!(!cost.is_free());
        assert_eq!(cost.display(), "{2}, pay Fixed(3) life");
        assert!(cost.has_non_mana_costs());
        assert_eq!(
            cost.mana_cost().map(ManaCost::to_oracle),
            Some("{2}".into())
        );
    }

    #[test]
    fn total_cost_one_of_display_and_introspection() {
        let cost: TotalCost<Cost<()>> = TotalCost::one_of(vec![
            TotalCost::mana(ManaCost::from_symbols(vec![ManaSymbol::Black])),
            TotalCost::mana(ManaCost::from_symbols(vec![ManaSymbol::Generic(3)])),
        ]);

        assert!(!cost.is_free());
        assert!(cost.as_all().is_none());
        assert_eq!(cost.as_one_of().map(<[_]>::len), Some(2));
        assert_eq!(cost.display(), "{B} or {3}");
        assert!(cost.mana_cost().is_none());
    }

    #[test]
    fn total_cost_try_map_recurses_through_alternatives() {
        let cost: TotalCost<Cost<&'static str>> = TotalCost::one_of(vec![
            TotalCost::from_cost(Cost::effect("a")),
            TotalCost::from_cost(Cost::effect("b")),
        ]);

        let mapped = cost
            .try_map(|component| component.try_map_effect(|effect| Ok::<_, ()>(effect.len())))
            .unwrap();

        assert_eq!(
            mapped,
            TotalCost::one_of(vec![
                TotalCost::from_cost(Cost::effect(1usize)),
                TotalCost::from_cost(Cost::effect(1usize)),
            ])
        );
    }

    #[test]
    fn dynamic_mana_is_a_cost_component() {
        let dynamic =
            DynamicManaCost::from_x(ManaCost::from_symbols(vec![ManaSymbol::X]), Value::Fixed(4));
        let cost: Cost<()> = Cost::dynamic_mana(dynamic.clone());
        assert!(cost.is_mana_cost());
        assert_eq!(cost.dynamic_mana_cost_ref(), Some(&dynamic));
    }

    #[test]
    fn behold_optional_cost_refs_preserve_subtype_discriminators() {
        let dragon = OptionalCostRef::with_discriminator(OptionalCostKind::Behold, "Dragon");
        let generic = OptionalCostRef::new(OptionalCostKind::Behold);
        let goblin = OptionalCostRef::with_discriminator(OptionalCostKind::Behold, "Goblin");

        assert_eq!(dragon.display_label(), "Behold Dragon");
        assert_eq!(OptionalCostRef::from_label("Behold Dragon"), dragon);
        assert!(dragon.matches_query(&generic));
        assert!(dragon.matches_query(&dragon));
        assert!(!dragon.matches_query(&goblin));
    }
}

/// Which authored reference to a verified alternative casting method should
/// be used when describing a later "that cost was paid" condition.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, TagKeyWalk)]
pub enum AlternativeCostReferenceSurface {
    ManaCost,
    NamedCost,
    ThatCost,
}

/// A condition reference correlated with an actual alternative casting
/// method on the same card.
///
/// The mana string is canonicalized from a typed `ManaCost` at construction;
/// callers cannot smuggle arbitrary oracle text into this executable key.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, Eq, Hash, TagKeyWalk)]
pub struct AlternativeCostReference {
    method_name: String,
    mana_cost: Option<String>,
    surface: AlternativeCostReferenceSurface,
}

impl AlternativeCostReference {
    fn new(
        method_name: impl Into<String>,
        mana_cost: Option<&ManaCost>,
        surface: AlternativeCostReferenceSurface,
    ) -> Self {
        Self {
            method_name: method_name.into(),
            mana_cost: mana_cost.map(ManaCost::to_oracle),
            surface,
        }
    }

    pub fn by_mana_cost(method_name: impl Into<String>, mana_cost: &ManaCost) -> Self {
        Self::new(
            method_name,
            Some(mana_cost),
            AlternativeCostReferenceSurface::ManaCost,
        )
    }

    pub fn by_name(method_name: impl Into<String>, mana_cost: Option<&ManaCost>) -> Self {
        Self::new(
            method_name,
            mana_cost,
            AlternativeCostReferenceSurface::NamedCost,
        )
    }

    pub fn as_that_cost(method_name: impl Into<String>, mana_cost: Option<&ManaCost>) -> Self {
        Self::new(
            method_name,
            mana_cost,
            AlternativeCostReferenceSurface::ThatCost,
        )
    }

    /// Canonical storage key recorded when the corresponding casting method
    /// is selected. Query matching intentionally ignores this storage surface.
    pub fn paid_marker(method_name: impl Into<String>, mana_cost: Option<&ManaCost>) -> Self {
        Self::new(
            method_name,
            mana_cost,
            AlternativeCostReferenceSurface::NamedCost,
        )
    }

    pub fn method_name(&self) -> &str {
        &self.method_name
    }

    /// The composed keyword of the referenced casting method (see
    /// [`crate::ComposedCostKeyword`]).
    pub fn composed_keyword(&self) -> Option<crate::ComposedCostKeyword> {
        crate::ComposedCostKeyword::from_method_name(&self.method_name)
    }

    pub fn mana_cost_text(&self) -> Option<&str> {
        self.mana_cost.as_deref()
    }

    pub fn surface(&self) -> AlternativeCostReferenceSurface {
        self.surface
    }

    fn matches_query(&self, query: &Self) -> bool {
        match query.surface {
            AlternativeCostReferenceSurface::ManaCost => {
                query.mana_cost.is_some() && self.mana_cost == query.mana_cost
            }
            AlternativeCostReferenceSurface::NamedCost => {
                self.method_name.eq_ignore_ascii_case(&query.method_name)
            }
            AlternativeCostReferenceSurface::ThatCost => {
                self.method_name.eq_ignore_ascii_case(&query.method_name)
                    && self.mana_cost == query.mana_cost
            }
        }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, Eq, Hash, TagKeyWalk)]
pub enum OptionalCostKind {
    Kicker,
    Multikicker,
    Replicate,
    Buyback,
    Entwine,
    Squad,
    /// "Teamwork N": you may tap creatures with total power N or more as an
    /// additional cost.
    Teamwork,
    Offspring,
    Bargain,
    Conspire,
    /// "Casualty N" (CR 702.153a): you may sacrifice a creature with power N
    /// or greater as an additional cost; a cast trigger copies the spell.
    Casualty,
    Gift,
    Behold,
    Waterbend,
    Offering,
    CastDuringYourMainPhase,
    Escape,
    Blitz,
    Evoke,
    Madness,
    Suspend,
    CompleatedLifePaid,
    GrantedConspire,
    /// Casualty granted by another object ("... has casualty N"), paid as a
    /// cast-time optional cost; the discriminator is the full label.
    GrantedCasualty,
    /// The cast-time choice to cast a prototype card prototyped (CR 718.3).
    Prototype,
    Tribute,
    Surge,
    Spectacle,
    Additional,
    /// "you may collect evidence N" (CR 701.59); "if evidence was collected".
    CollectEvidence,
    /// "You may cast this spell as though it had flash if you pay {N} more
    /// to cast it" (Rout, Harbinger of the Tides): an optional additional
    /// cost (CR 118.8, 601.2f) whose payment grants flash timing for this
    /// cast. Being an additional cost, it combines with any way of casting
    /// the spell, including alternative costs and free casts.
    FlashTiming,
    /// A later condition referring to a verified alternative casting method.
    AlternativeCast(AlternativeCostReference),
    CustomUnsupported(String),
    /// The choice to pay a spell's dash alternative cost (CR 702.109).
    /// Appended to preserve the indices of existing serialized variants.
    Dash,
    /// An optional payment chooses every mode without granting Entwine identity.
    ChooseAllModes,
    SacrificeManaCostReduction,
}

impl OptionalCostKind {
    /// The official keyword ability this cost belongs to, if any. Descriptive
    /// and custom payments have none, so they never count as the keyword.
    pub fn official_keyword(&self) -> Option<&'static str> {
        Some(match self {
            Self::Kicker => "kicker",
            Self::Multikicker => "multikicker",
            Self::Replicate => "replicate",
            Self::Buyback => "buyback",
            Self::Entwine => "entwine",
            Self::Squad => "squad",
            Self::Teamwork => "teamwork",
            Self::Offspring => "offspring",
            Self::Bargain => "bargain",
            Self::Conspire | Self::GrantedConspire => "conspire",
            Self::Casualty | Self::GrantedCasualty => "casualty",
            Self::Gift => "gift",
            Self::Offering => "offering",
            Self::Escape => "escape",
            Self::Blitz => "blitz",
            Self::Evoke => "evoke",
            Self::Madness => "madness",
            Self::Suspend => "suspend",
            Self::Prototype => "prototype",
            Self::Tribute => "tribute",
            Self::Surge => "surge",
            Self::Spectacle => "spectacle",
            Self::Dash => "dash",
            _ => return None,
        })
    }

    pub fn sacrifice_reduces_mana_cost_and_grants_timing(&self) -> bool {
        matches!(self, Self::Offering | Self::SacrificeManaCostReduction)
    }

    pub fn chooses_all_modes(&self) -> bool {
        matches!(self, Self::Entwine | Self::ChooseAllModes)
    }

    pub fn from_label(label: &str) -> Self {
        let trimmed = label.trim();
        let lower = trimmed.to_ascii_lowercase();
        match lower.as_str() {
            "kicker" => Self::Kicker,
            "multikicker" => Self::Multikicker,
            "replicate" => Self::Replicate,
            "buyback" => Self::Buyback,
            "entwine" => Self::Entwine,
            "choose all modes" => Self::ChooseAllModes,
            "squad" => Self::Squad,
            "teamwork" => Self::Teamwork,
            "offspring" => Self::Offspring,
            "bargain" => Self::Bargain,
            "conspire" => Self::Conspire,
            "casualty" => Self::Casualty,
            "gift" => Self::Gift,
            "behold" => Self::Behold,
            "waterbend" => Self::Waterbend,
            "offering" => Self::Offering,
            "castduringyourmainphase" => Self::CastDuringYourMainPhase,
            "escape" => Self::Escape,
            "dash" => Self::Dash,
            "blitz" => Self::Blitz,
            "evoke" => Self::Evoke,
            "madness" => Self::Madness,
            "suspend" => Self::Suspend,
            "compleatedlifepaid" => Self::CompleatedLifePaid,
            "granted conspire" => Self::GrantedConspire,
            "prototype" => Self::Prototype,
            "tribute" => Self::Tribute,
            "surge" => Self::Surge,
            "spectacle" => Self::Spectacle,
            "additional" | "additional cost" => Self::Additional,
            "evidence" | "collect evidence" => Self::CollectEvidence,
            "flash" => Self::FlashTiming,
            _ if lower.starts_with("granted casualty") => Self::GrantedCasualty,
            _ if lower.starts_with("kicker ") => Self::Kicker,
            _ if lower.starts_with("gift ") => Self::Gift,
            _ if lower.starts_with("conspire") => Self::Conspire,
            _ if lower.starts_with("behold ") => Self::Behold,
            _ if lower.starts_with("waterbend ") => Self::Waterbend,
            _ if lower.starts_with("as an additional cost to cast this spell, you may behold ") => {
                Self::Behold
            }
            _ if lower.starts_with("as an additional cost to cast this spell, you may ") => {
                Self::Additional
            }
            _ => Self::CustomUnsupported(trimmed.to_string()),
        }
    }

    pub fn canonical_label(&self) -> &str {
        match self {
            Self::Kicker => "Kicker",
            Self::Multikicker => "Multikicker",
            Self::Replicate => "Replicate",
            Self::Buyback => "Buyback",
            Self::Entwine => "Entwine",
            Self::ChooseAllModes => "Choose all modes",
            Self::SacrificeManaCostReduction => "Sacrifice for reduced cost and instant timing",
            Self::Squad => "Squad",
            Self::Teamwork => "Teamwork",
            Self::Offspring => "Offspring",
            Self::Bargain => "Bargain",
            Self::Conspire => "Conspire",
            Self::Casualty => "Casualty",
            Self::Gift => "Gift",
            Self::Behold => "Behold",
            Self::Waterbend => "Waterbend",
            Self::Offering => "Offering",
            Self::CastDuringYourMainPhase => "CastDuringYourMainPhase",
            Self::Escape => "Escape",
            Self::Dash => "Dash",
            Self::Blitz => "Blitz",
            Self::Evoke => "Evoke",
            Self::Madness => "Madness",
            Self::Suspend => "Suspend",
            Self::CompleatedLifePaid => "CompleatedLifePaid",
            Self::GrantedConspire => "Granted Conspire",
            Self::GrantedCasualty => "Granted Casualty",
            Self::Prototype => "Prototype",
            Self::Tribute => "Tribute",
            Self::Surge => "Surge",
            Self::Spectacle => "Spectacle",
            Self::Additional => "Additional",
            Self::CollectEvidence => "Evidence",
            Self::FlashTiming => "Flash",
            Self::AlternativeCast(reference) => reference.method_name(),
            Self::CustomUnsupported(label) => label.as_str(),
        }
    }

    pub fn is_query_for(&self, stored: &Self) -> bool {
        self == stored
            || matches!((self, stored),
                (Self::AlternativeCast(query), Self::AlternativeCast(stored))
                    if stored.matches_query(query)
            )
            // A named alternative-cost query that lowering could not correlate
            // with a printed method (e.g. a static ability's "if this was cast
            // using web-slinging") still reads the named casting receipt.
            || matches!((self, stored),
                (Self::CustomUnsupported(name), Self::AlternativeCast(stored))
                    if stored.method_name().eq_ignore_ascii_case(name.trim())
            )
            || matches!(
                (self, stored),
                (Self::Kicker, Self::Kicker)
                    | (Self::Gift, Self::Gift)
                    | (Self::Conspire, Self::Conspire)
                    | (Self::Behold, Self::Behold)
                    | (
                        Self::Additional,
                        Self::Additional | Self::Behold | Self::Waterbend
                    )
            )
    }
}

/// Which object a "<owner>'s <label> cost was paid" condition was authored
/// as naming: "this spell's kicker cost" or "this creature's sneak cost"
/// (Turncoat Kunoichi). Presentation only; never part of payment identity.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, TagKeyWalk)]
pub enum PaidCostOwnerSurface {
    #[default]
    ThisSpell,
    ThisCreature,
    ThisPermanent,
}

impl PaidCostOwnerSurface {
    pub fn is_this_spell(&self) -> bool {
        *self == Self::ThisSpell
    }

    pub fn phrase(&self) -> &'static str {
        match self {
            Self::ThisSpell => "this spell",
            Self::ThisCreature => "this creature",
            Self::ThisPermanent => "this permanent",
        }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, TagKeyWalk)]
pub struct OptionalCostRef {
    pub kind: OptionalCostKind,
    pub discriminator: Option<String>,
    /// Temporal qualification belongs to the typed query, not its label.
    #[cfg_attr(feature = "serde", serde(default))]
    pub payment_window: CostPaymentWindow,
    /// Source attribution is independent of the exact payment instance. An
    /// authored generic cost can retain its scoped discriminator while being
    /// recognized as a custom keyword's payment. Official identity is unchanged.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub custom_keyword: Option<String>,
    /// A generic payment explicitly created by a source definition may be
    /// attributed without treating its opaque instance discriminator as a name.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "optional_cost_ref_false"))]
    pub custom_keyword_attributable: bool,
    /// The authored owner of the paid cost; excluded from equality and
    /// hashing, so it never distinguishes two payments.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "PaidCostOwnerSurface::is_this_spell"))]
    pub owner_surface: PaidCostOwnerSurface,
}

impl PartialEq for OptionalCostRef {
    fn eq(&self, other: &Self) -> bool {
        self.kind == other.kind
            && self.discriminator == other.discriminator
            && self.payment_window == other.payment_window
            && self.custom_keyword == other.custom_keyword
            && self.custom_keyword_attributable == other.custom_keyword_attributable
    }
}

impl Eq for OptionalCostRef {}

impl std::hash::Hash for OptionalCostRef {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.kind.hash(state);
        self.discriminator.hash(state);
        self.payment_window.hash(state);
        self.custom_keyword.hash(state);
        self.custom_keyword_attributable.hash(state);
    }
}

#[cfg(feature = "serde")]
fn optional_cost_ref_false(value: &bool) -> bool { !*value }

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, TagKeyWalk)]
pub enum CostPaymentWindow {
    #[default]
    AnyTurn,
    ThisTurn,
}

impl OptionalCostRef {
    /// The additional cost of revealing a card of this subtype from hand.
    pub fn reveal_from_hand_subtype(subtype: crate::types::Subtype) -> Self {
        Self::with_discriminator(OptionalCostKind::Additional, format!("Reveal {subtype}"))
    }

    pub fn new(kind: OptionalCostKind) -> Self {
        Self {
            kind,
            discriminator: None,
            payment_window: CostPaymentWindow::AnyTurn,
            custom_keyword: None,
            custom_keyword_attributable: false,
            owner_surface: PaidCostOwnerSurface::ThisSpell,
        }
    }

    pub fn with_discriminator(kind: OptionalCostKind, discriminator: impl Into<String>) -> Self {
        let discriminator = discriminator.into();
        Self {
            kind,
            discriminator: (!discriminator.trim().is_empty()).then_some(discriminator),
            payment_window: CostPaymentWindow::AnyTurn,
            custom_keyword: None,
            custom_keyword_attributable: false,
            owner_surface: PaidCostOwnerSurface::ThisSpell,
        }
    }

    pub fn from_label(label: &str) -> Self {
        let trimmed = label.trim();
        let kind = OptionalCostKind::from_label(trimmed);
        let discriminator = match &kind {
            OptionalCostKind::Kicker => trimmed
                .strip_prefix("Kicker ")
                .or_else(|| trimmed.strip_prefix("kicker "))
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string),
            OptionalCostKind::Gift => trimmed
                .strip_prefix("Gift ")
                .or_else(|| trimmed.strip_prefix("gift "))
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string),
            OptionalCostKind::Waterbend => trimmed
                .strip_prefix("Waterbend ")
                .or_else(|| trimmed.strip_prefix("waterbend "))
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string),
            OptionalCostKind::Behold => trimmed
                .strip_prefix("Behold ")
                .or_else(|| trimmed.strip_prefix("behold "))
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string),
            OptionalCostKind::CustomUnsupported(_) | OptionalCostKind::GrantedCasualty => {
                Some(trimmed.to_string())
            }
            _ => None,
        };
        Self {
            kind,
            discriminator,
            payment_window: CostPaymentWindow::AnyTurn,
            custom_keyword: None,
            custom_keyword_attributable: false,
            owner_surface: PaidCostOwnerSurface::ThisSpell,
        }
    }

    pub fn with_owner_surface(mut self, owner_surface: PaidCostOwnerSurface) -> Self {
        self.owner_surface = owner_surface;
        self
    }

    pub fn this_turn(mut self) -> Self {
        self.payment_window = CostPaymentWindow::ThisTurn;
        self
    }

    pub fn requires_current_turn(&self) -> bool {
        self.payment_window == CostPaymentWindow::ThisTurn
    }

    /// A generic optional additional cost or alternative cast that a custom
    /// keyword's definition created carries that keyword's name.
    pub fn attributed_to_custom_keyword(&self, keyword: &str) -> bool {
        match &self.kind {
            OptionalCostKind::Additional => self.custom_keyword.as_deref()
                .or(self.discriminator.as_deref())
                .is_some_and(|name| name.eq_ignore_ascii_case(keyword.trim())),
            OptionalCostKind::AlternativeCast(reference) => {
                reference.method_name().eq_ignore_ascii_case(keyword.trim())
            }
            _ => false,
        }
    }

    pub fn matches_query(&self, query: &Self) -> bool {
        if query.custom_keyword.as_ref().is_some_and(|name| !self.attributed_to_custom_keyword(name)) {
            return false;
        }
        // A named query ("if its tithe was paid") reads an additional payment
        // whose explicit custom-keyword identity is that name. An opaque
        // discriminator is never inferred as such an identity.
        if let OptionalCostKind::CustomUnsupported(name) = &query.kind
            && self.kind == OptionalCostKind::Additional
            && self.custom_keyword.as_deref().is_some_and(|keyword| keyword.eq_ignore_ascii_case(name.trim()))
        {
            return true;
        }
        if !query.kind.is_query_for(&self.kind) {
            return false;
        }
        match query.discriminator.as_deref() {
            Some(query_discriminator) => {
                self.discriminator.as_deref() == Some(query_discriminator)
                    || matches!(query.kind, OptionalCostKind::CustomUnsupported(_))
            }
            None => true,
        }
    }

    pub fn display_label(&self) -> String {
        if let OptionalCostKind::AlternativeCast(reference) = &self.kind {
            return match reference.surface() {
                AlternativeCostReferenceSurface::ManaCost => reference
                    .mana_cost_text()
                    .unwrap_or("alternative")
                    .to_string(),
                AlternativeCostReferenceSurface::NamedCost => reference.method_name().to_string(),
                AlternativeCostReferenceSurface::ThatCost => "That".to_string(),
            };
        }
        match self.discriminator.as_deref() {
            Some(discriminator)
                if matches!(
                    self.kind,
                    OptionalCostKind::Kicker
                        | OptionalCostKind::Gift
                        | OptionalCostKind::Behold
                        | OptionalCostKind::Waterbend
                ) =>
            {
                format!("{} {discriminator}", self.kind.canonical_label())
            }
            _ => self.kind.canonical_label().to_string(),
        }
    }

    pub fn eq_ignore_ascii_case(&self, other: &str) -> bool {
        self.display_label().eq_ignore_ascii_case(other)
            || self.kind.canonical_label().eq_ignore_ascii_case(other)
    }

    pub fn starts_with(&self, prefix: &str) -> bool {
        self.display_label().starts_with(prefix)
    }

    pub fn to_ascii_lowercase(&self) -> String {
        self.display_label().to_ascii_lowercase()
    }

    pub fn strip_prefix(&self, prefix: &str) -> Option<&str> {
        match (&self.kind, prefix) {
            (OptionalCostKind::Kicker, "Kicker ") => self.discriminator.as_deref(),
            (OptionalCostKind::Gift, "Gift ") => self.discriminator.as_deref(),
            (OptionalCostKind::Behold, "Behold ") => self.discriminator.as_deref(),
            (OptionalCostKind::Waterbend, "Waterbend ") => self.discriminator.as_deref(),
            (OptionalCostKind::CustomUnsupported(label), _) => label.strip_prefix(prefix),
            _ => None,
        }
    }
}

impl From<&str> for OptionalCostRef {
    fn from(label: &str) -> Self {
        Self::from_label(label)
    }
}

impl From<String> for OptionalCostRef {
    fn from(label: String) -> Self {
        Self::from_label(&label)
    }
}

impl From<&String> for OptionalCostRef {
    fn from(label: &String) -> Self {
        Self::from_label(label)
    }
}

impl From<&OptionalCostRef> for OptionalCostRef {
    fn from(value: &OptionalCostRef) -> Self {
        value.clone()
    }
}

impl From<OptionalCostKind> for OptionalCostRef {
    fn from(kind: OptionalCostKind) -> Self {
        Self::new(kind)
    }
}

impl std::fmt::Display for OptionalCostRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.display_label())
    }
}

impl PartialEq<&str> for OptionalCostRef {
    fn eq(&self, other: &&str) -> bool {
        self.display_label() == *other || self.kind.canonical_label() == *other
    }
}

impl PartialEq<str> for OptionalCostRef {
    fn eq(&self, other: &str) -> bool {
        self.display_label() == other || self.kind.canonical_label() == other
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct OptionalCost<C> {
    pub kind: OptionalCostKind,
    pub reference: OptionalCostRef,
    pub source_label: String,
    pub cost: TotalCost<C>,
    pub repeatable: bool,
    pub returns_to_hand: bool,
}

impl<C> OptionalCost<C> {
    fn typed(kind: OptionalCostKind, source_label: impl Into<String>, cost: TotalCost<C>) -> Self {
        let source_label = source_label.into();
        let reference = OptionalCostRef::from_label(&source_label);
        Self {
            kind,
            reference,
            source_label,
            cost,
            repeatable: false,
            returns_to_hand: false,
        }
    }

    pub fn cost_ref(&self) -> OptionalCostRef {
        self.reference.clone()
    }

    pub fn display_label(&self) -> String {
        // CR 702.33h: sticker kicker is a kicker that keeps its own name.
        if self.kind == OptionalCostKind::Kicker
            && self.source_label.eq_ignore_ascii_case("Sticker kicker")
        {
            return self.source_label.clone();
        }
        self.cost_ref().display_label()
    }

    pub fn kicker(cost: TotalCost<C>) -> Self {
        Self::typed(OptionalCostKind::Kicker, "Kicker", cost)
    }

    pub fn multikicker(cost: TotalCost<C>) -> Self {
        Self::typed(OptionalCostKind::Multikicker, "Multikicker", cost).repeatable()
    }

    pub fn replicate(cost: TotalCost<C>) -> Self {
        Self::typed(OptionalCostKind::Replicate, "Replicate", cost).repeatable()
    }

    pub fn buyback(cost: TotalCost<C>) -> Self {
        Self::typed(OptionalCostKind::Buyback, "Buyback", cost).returns_to_hand()
    }

    pub fn entwine(cost: TotalCost<C>) -> Self {
        Self::typed(OptionalCostKind::Entwine, "Entwine", cost)
    }

    pub fn squad(cost: TotalCost<C>) -> Self {
        Self::typed(OptionalCostKind::Squad, "Squad", cost).repeatable()
    }

    pub fn teamwork(cost: TotalCost<C>) -> Self {
        Self::typed(OptionalCostKind::Teamwork, "Teamwork", cost)
    }

    pub fn offspring(cost: TotalCost<C>) -> Self {
        Self::typed(OptionalCostKind::Offspring, "Offspring", cost)
    }

    /// "... as though it had flash if you pay {N} more" (see
    /// [`OptionalCostKind::FlashTiming`]).
    pub fn flash_timing(cost: TotalCost<C>) -> Self {
        Self::typed(OptionalCostKind::FlashTiming, "Flash", cost)
    }

    pub fn custom(label: impl Into<String>, cost: TotalCost<C>) -> Self {
        let label = label.into();
        Self::typed(OptionalCostKind::from_label(&label), label, cost)
    }

    pub fn repeatable(mut self) -> Self {
        self.repeatable = true;
        self
    }

    pub fn returns_to_hand(mut self) -> Self {
        self.returns_to_hand = true;
        self
    }

    pub fn try_map<C2, Error>(
        self,
        map_cost: impl FnMut(C) -> Result<C2, Error>,
    ) -> Result<OptionalCost<C2>, Error> {
        Ok(OptionalCost {
            kind: self.kind,
            reference: self.reference,
            source_label: self.source_label,
            cost: self.cost.try_map(map_cost)?,
            repeatable: self.repeatable,
            returns_to_hand: self.returns_to_hand,
        })
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk)]
/// Facts fixed at cast completion. A cast copy can originate in a private zone
/// belonging to someone other than the copy's owner (CR 112.2a, 707.12).
pub struct CompletedCastOrigin {
    pub caster: crate::PlayerId,
    pub zone: crate::zone::Zone,
    pub zone_owner: crate::PlayerId,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, Eq, Default, TagKeyWalk)]
pub struct OptionalCostsPaid {
    pub costs: Vec<(OptionalCostRef, u32)>,
    /// Cast-proposal provenance: this spell was announced while its controller
    /// could normally cast a sorcery (their main phase, with an empty stack).
    /// This is a timing fact, not an optional cost.
    pub cast_at_sorcery_timing: bool,
    /// For a one-of optional cost (Waterbend: pay {N}, or tap artifacts and
    /// creatures to help), the branch the caster announced, by optional-cost
    /// index. Unlisted one-of costs pay their first branch.
    #[cfg_attr(feature = "serde", serde(default))]
    pub branch_choices: Vec<(usize, usize)>,
    /// Structural choices attached to repeatable costs; spell copies retain
    /// which optional text groups were removed as well as the payment count.
    #[cfg_attr(feature = "serde", serde(default))]
    pub text_fragment_choices: Vec<(usize, u64)>,
    /// Independent branch of each repeated optional payment (cost, occurrence, branch).
    #[cfg_attr(feature = "serde", serde(default))]
    pub payment_branch_choices: Vec<(usize, u32, usize)>,
    /// Exact pre-cast exile designation (CR 702.143c), independent of the
    /// selected casting price. Missing recovered evidence is unknown.
    #[cfg_attr(feature = "serde", serde(default))]
    pub cast_was_foretold: Option<bool>,
    /// Successful cast transaction's payment turn. Missing recovered evidence
    /// cannot establish the date of a known paid alternative cost.
    #[cfg_attr(feature = "serde", serde(default))]
    pub cast_payment_turn: Option<u32>,
    /// Caster, origin zone, and the player whose card supplied that origin.
    /// A resolving permanent retains this incarnation's completed cast.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub cast_origin: Option<CompletedCastOrigin>,
    /// The player whose main phase contained this cast. A copied spell has
    /// no cast event even though it retains kicker and other copied choices.
    #[cfg_attr(feature = "serde", serde(default))]
    pub main_phase_caster: Option<crate::PlayerId>,
}

impl OptionalCostsPaid {
    pub fn new(num_optional_costs: usize) -> Self {
        Self {
            costs: vec![(OptionalCostRef::from(""), 0); num_optional_costs],
            cast_at_sorcery_timing: false,
            branch_choices: Vec::new(),
            text_fragment_choices: Vec::new(),
            payment_branch_choices: Vec::new(),
            cast_was_foretold: None,
            cast_payment_turn: None,
            cast_origin: None,
            main_phase_caster: None,
        }
    }

    pub fn from_costs<C>(costs: &[OptionalCost<C>]) -> Self {
        Self {
            costs: costs.iter().map(|c| (c.cost_ref(), 0)).collect(),
            cast_at_sorcery_timing: false,
            branch_choices: Vec::new(),
            text_fragment_choices: Vec::new(),
            payment_branch_choices: Vec::new(),
            cast_was_foretold: None,
            cast_payment_turn: None,
            cast_origin: None,
            main_phase_caster: None,
        }
    }

    /// The announced branch of the one-of optional cost at `index`.
    pub fn branch_choice(&self, index: usize) -> Option<usize> {
        self.branch_choices
            .iter()
            .find(|(cost, _)| *cost == index)
            .map(|(_, branch)| *branch)
    }

    pub fn payment_branch_choice(&self,index:usize,occurrence:u32)->Option<usize>{
        self.payment_branch_choices.iter().find(|(cost,payment,_)|*cost==index&&*payment==occurrence).map(|(_,_,branch)|*branch).or_else(||self.branch_choice(index))
    }
    pub fn set_payment_branch_choice(&mut self,index:usize,occurrence:u32,branch:usize){
        self.payment_branch_choices.retain(|(cost,payment,_)|*cost!=index||*payment!=occurrence);
        self.payment_branch_choices.push((index,occurrence,branch));
    }
    /// Record the announced branch of the one-of optional cost at `index`.
    pub fn set_branch_choice(&mut self, index: usize, branch: usize) {
        self.branch_choices.retain(|(cost, _)| *cost != index);
        self.branch_choices.push((index, branch));
    }

    /// Rebuild optional-cost slots without discarding captured casting facts.
    pub fn reset_costs<C>(&mut self, costs: &[OptionalCost<C>]) {
        self.costs = costs.iter().map(|cost| (cost.cost_ref(), 0)).collect();
        self.branch_choices.clear();
        self.text_fragment_choices.clear();
        self.payment_branch_choices.clear();
    }

    pub fn set_text_fragment_choice(&mut self,index:usize,mask:u64){
        self.text_fragment_choices.retain(|(known,_)|known!=&index);
        self.text_fragment_choices.push((index,mask));
    }
    pub fn text_fragment_choice(&self,index:usize)->Option<u64>{self.text_fragment_choices.iter().find(|(known,_)|*known==index).map(|(_,mask)|*mask)}

    pub fn any_paid(&self) -> bool {
        self.costs.iter().any(|(_, n)| *n > 0)
    }

    pub fn was_paid(&self, index: usize) -> bool {
        self.costs.get(index).map(|(_, n)| *n > 0).unwrap_or(false)
    }

    /// Whether a payment attributed to the custom keyword `keyword` was made
    /// ("a spell using blink"). Official payments never carry that attribution.
    pub fn paid_custom_keyword(&self, keyword: &str) -> bool {
        self.costs.iter().any(|(stored, n)| *n > 0 && stored.attributed_to_custom_keyword(keyword))
    }

    pub fn was_paid_label(&self, label: impl Into<OptionalCostRef>) -> bool {
        let query = label.into();
        !query.requires_current_turn() && self.costs
            .iter()
            .any(|(stored, n)| stored.matches_query(&query) && *n > 0)
    }

    /// None means a matching payment exists without its required date.
    /// Preserve this unknown evidence through both positive and negated gates.
    pub fn paid_label_at_turn(&self, label: impl Into<OptionalCostRef>, turn: u32) -> Option<bool> {
        let query = label.into();
        let paid = self.costs.iter().any(|(stored, n)| stored.matches_query(&query) && *n > 0);
        if !paid || !query.requires_current_turn() { return Some(paid); }
        self.cast_payment_turn.map(|paid_turn| paid_turn == turn)
    }

    pub fn record_completed_cast_payment(&mut self, turn: u32) {
        self.cast_payment_turn = Some(turn);
    }

    pub fn times_paid(&self, index: usize) -> u32 {
        self.costs.get(index).map(|(_, n)| *n).unwrap_or(0)
    }

    pub fn times_paid_label(&self, label: impl Into<OptionalCostRef>) -> u32 {
        let query = label.into();
        if query.requires_current_turn() { return 0; }
        self.costs
            .iter()
            .filter(|(stored, _)| stored.matches_query(&query))
            .map(|(_, n)| *n)
            .sum()
    }

    pub fn pay(&mut self, index: usize) {
        if let Some((_, times)) = self.costs.get_mut(index) {
            *times += 1;
        }
    }

    pub fn pay_times(&mut self, index: usize, times: u32) {
        if let Some((_, t)) = self.costs.get_mut(index) {
            *t += times;
        }
    }

    pub fn pay_label(&mut self, label: impl Into<OptionalCostRef>) {
        let label = label.into();
        if let Some((_, times)) = self.costs.iter_mut().find(|(stored, _)| *stored == label) {
            *times += 1;
        }
    }

    pub fn mark_label_paid(&mut self, label: impl Into<OptionalCostRef>) {
        let label = label.into();
        if let Some((_, times)) = self.costs.iter_mut().find(|(stored, _)| *stored == label) {
            *times += 1;
        } else {
            self.costs.push((label, 1));
        }
    }

    pub fn mark_cast_at_sorcery_timing(&mut self) {
        self.cast_at_sorcery_timing = true;
    }

    pub fn record_main_phase_cast(&mut self, caster: crate::PlayerId) {
        self.main_phase_caster = Some(caster);
        let label = OptionalCostRef::new(OptionalCostKind::CastDuringYourMainPhase);
        if !self.was_paid_label(&label) { self.mark_label_paid(label); }
    }

    /// CR 707.10 copies decisions and costs, but does not cast the copy.
    pub fn clear_uncopied_cast_facts(&mut self) {
        self.costs.retain(|(reference, _)| reference.kind != OptionalCostKind::CastDuringYourMainPhase);
        self.cast_origin = None;
        self.main_phase_caster = None;
        self.cast_at_sorcery_timing = false;
        self.cast_was_foretold = Some(false);
    }

    pub fn was_cast_at_sorcery_timing(&self) -> bool {
        self.cast_at_sorcery_timing
    }

    pub fn was_kicked(&self) -> bool {
        self.was_paid_label("Kicker") || self.was_paid_label("Multikicker")
    }

    /// A linked printed ability checks the spell's own kicker costs (CR 702.33).
    /// Granted kicker instances still count for other objects observing a kicked spell.
    pub fn paid_intrinsic_kicker(&self) -> bool {
        self.costs.iter().any(|(reference, count)| {
            *count > 0 && matches!(reference.kind, OptionalCostKind::Kicker | OptionalCostKind::Multikicker)
                && !reference.discriminator.as_deref().is_some_and(|id| id.starts_with("granted-"))
        })
    }

    pub fn kick_count(&self) -> u32 {
        self.times_paid_label("Kicker") + self.times_paid_label("Multikicker")
    }

    pub fn was_bought_back(&self) -> bool {
        self.was_paid_label("Buyback")
    }

    pub fn paid_to_choose_all_modes(&self) -> bool {
        self.costs.iter().any(|(reference, count)| *count > 0 && reference.kind.chooses_all_modes())
    }

    pub fn was_entwined(&self) -> bool {
        self.was_paid_label("Entwine")
    }
}

#[cfg(test)]
mod alternative_cost_reference_tests {
    use super::*;
    use crate::ManaSymbol;

    fn mastery_cost() -> ManaCost {
        ManaCost::from_symbols(vec![ManaSymbol::Generic(2), ManaSymbol::Blue])
    }

    #[test]
    fn selected_alternative_cost_matches_typed_name_mana_and_that_references() {
        let cost = mastery_cost();
        let stored = OptionalCostRef::new(OptionalCostKind::AlternativeCast(
            AlternativeCostReference::paid_marker("Sneak", Some(&cost)),
        ));
        let mut paid = OptionalCostsPaid::default();
        paid.mark_label_paid(stored);

        for query in [
            AlternativeCostReference::by_name("Sneak", Some(&cost)),
            AlternativeCostReference::by_mana_cost("Parsed alternative cost", &cost),
            AlternativeCostReference::as_that_cost("Sneak", Some(&cost)),
        ] {
            assert!(
                paid.was_paid_label(OptionalCostRef::new(OptionalCostKind::AlternativeCast(
                    query
                )))
            );
        }
    }

    #[test]
    fn alternative_cost_reference_near_misses_do_not_cross_correlate() {
        let cost = mastery_cost();
        let other_cost = ManaCost::from_symbols(vec![ManaSymbol::Generic(3), ManaSymbol::Blue]);
        let mut paid = OptionalCostsPaid::default();
        paid.mark_label_paid(OptionalCostRef::new(OptionalCostKind::AlternativeCast(
            AlternativeCostReference::paid_marker("Sneak", Some(&cost)),
        )));

        assert!(
            !paid.was_paid_label(OptionalCostRef::new(OptionalCostKind::AlternativeCast(
                AlternativeCostReference::by_name("Mastery", Some(&cost),)
            ),))
        );
        assert!(
            !paid.was_paid_label(OptionalCostRef::new(OptionalCostKind::AlternativeCast(
                AlternativeCostReference::by_mana_cost("Sneak", &other_cost,)
            ),))
        );
    }
}

#[cfg(test)]
mod dash_cost_identity_tests {
    use super::*;

    #[test]
    fn dash_cost_identity_is_typed_and_case_insensitive() {
        let dash = OptionalCostRef::new(OptionalCostKind::Dash);
        for label in ["Dash", "dash", " DASH "] {
            assert_eq!(OptionalCostRef::from_label(label), dash);
        }
        assert_eq!(dash.display_label(), "Dash");
        let mut paid = OptionalCostsPaid::default();
        assert!(!paid.was_paid_label(dash.clone()));
        paid.mark_label_paid("Dash");
        assert!(paid.was_paid_label(dash));
        assert!(paid.was_paid_label("dash"));
        assert!(!paid.was_paid_label("Blitz"));
        assert!(!paid.was_paid_label("Kicker"));
        assert!(matches!(
            OptionalCostKind::from_label("Unknown cost"),
            OptionalCostKind::CustomUnsupported(_)
        ));
    }
}

#[cfg(test)]
mod alternative_payment_window_tests {
    use super::*;
    #[test]
    fn temporal_queries_distinguish_unpaid_paid_now_paid_before_and_unknown() {
        let marker = OptionalCostRef::new(OptionalCostKind::AlternativeCast(
            AlternativeCostReference::paid_marker("Sneak", None)));
        let query = OptionalCostRef::new(OptionalCostKind::AlternativeCast(
            AlternativeCostReference::by_name("Sneak", None))).this_turn();
        let mut paid = OptionalCostsPaid::default();
        assert_eq!(paid.paid_label_at_turn(&query, 7), Some(false));
        paid.mark_label_paid(marker.clone());
        assert_eq!(paid.paid_label_at_turn(&query, 7), None);
        paid.record_completed_cast_payment(7);
        assert_eq!(paid.paid_label_at_turn(&query, 7), Some(true));
        assert_eq!(paid.paid_label_at_turn(&query, 8), Some(false));
        assert!(paid.was_paid_label(&marker));
        assert!(!paid.was_paid_label(&query));
        assert_eq!(paid.clone().paid_label_at_turn(&query, 7), Some(true));
    }
}
