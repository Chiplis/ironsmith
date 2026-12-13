use std::sync::{Arc, LazyLock};
use crate::tag::TagKeyWalk;

use crate::color::{Color, ColorSet};
mod x_payment;
mod payment_budget;
pub use payment_budget::ManaPaymentBudget;
mod life_payments;
pub use life_payments::ManaLifePayments;
mod waterbend;
pub use waterbend::{WaterbendCapacity, WaterbendObligation, WaterbendPaymentScope, TapPaymentMethod};
pub use x_payment::{XPaymentScope, XManaAllocation, ActualManaAllocation};

/// Atomic mana payment options.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, TagKeyWalk)]
pub enum ManaSymbol {
    /// White mana {W}
    White,
    /// Blue mana {U}
    Blue,
    /// Black mana {B}
    Black,
    /// Red mana {R}
    Red,
    /// Green mana {G}
    Green,
    /// Colorless mana {C}
    Colorless,
    /// Generic mana {1}, {2}, etc.
    Generic(u8),
    /// Snow mana {S}
    Snow,
    /// Life payment for Phyrexian costs
    Life(u8),
    /// Variable mana {X}
    X,
}

impl ManaSymbol {
    /// Returns the mana value contribution of this symbol.
    pub fn mana_value(&self) -> u32 {
        match self {
            ManaSymbol::White => 1,
            ManaSymbol::Blue => 1,
            ManaSymbol::Black => 1,
            ManaSymbol::Red => 1,
            ManaSymbol::Green => 1,
            ManaSymbol::Colorless => 1,
            ManaSymbol::Generic(n) => *n as u32,
            ManaSymbol::Snow => 1,
            ManaSymbol::Life(_) => 0, // Life payment doesn't contribute to mana value
            ManaSymbol::X => 0,       // X is 0 except on the stack
        }
    }

    /// Creates a colored mana symbol from a Color.
    pub fn from_color(color: Color) -> Self {
        match color {
            Color::White => ManaSymbol::White,
            Color::Blue => ManaSymbol::Blue,
            Color::Black => ManaSymbol::Black,
            Color::Red => ManaSymbol::Red,
            Color::Green => ManaSymbol::Green,
        }
    }
}

/// Characteristics of the object that produced a mana unit, frozen at production.
/// This is independent of what the unit may be spent as.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, Eq, Hash, TagKeyWalk)]
pub enum ManaProducerFilter {
    CardType(crate::types::CardType),
    Supertype(crate::types::Supertype),
    Subtype(crate::types::Subtype),
    All(Vec<ManaProducerFilter>),
}

/// A consumer-side condition on actual mana spent on this cost.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, Eq, Hash, TagKeyWalk)]
pub enum ManaSpendingRestriction {
    ProducedBy(ManaProducerFilter),
    /// Only the actual mana allocated to the generic X portion is constrained.
    /// Appended to preserve existing typed-artifact enum discriminants.
    OnX { colors: ColorSet, maximum_per_color: Option<u32> },
    /// "You can't spend mana to cast this spell." (Hogaak, Arisen
    /// Necropolis): no actual mana unit may be spent on this cost, so every
    /// pip is paid by non-mana means such as convoke or delve (CR 601.2h).
    NoMana,
    /// "Spend only mana of the chosen color to activate this ability."
    /// (Throne of Eldraine): every unit spent must be the color chosen for
    /// the object whose cost is being paid. With no chosen color, no mana
    /// unit qualifies.
    SourceChosenColor,
    /// "Spend only black and/or red mana to activate this ability": every
    /// unit spent must be one of these colors (all five for "colored").
    Colors(ColorSet),
    /// "Spend only colorless mana ...": every unit spent must be colorless.
    Colorless,
    /// "Spend only snow mana ...": every unit spent must come from a snow
    /// source (CR 107.4h).
    Snow,
    /// Minimum number of actual colored mana types spent on the whole cost.
    /// Colorless and nonmana substitutes do not contribute.
    AtLeastColors(u8),
    /// Each counter placed on a controlled creature pays one generic mana,
    /// bounded by that creature's remaining toughness (toughness minus damage).
    GenericManaByMinusOneCounters,
    /// Actual colors not previously spent to activate this exact occurrence.
    /// The activation cost owner resolves this against its retained identity.
    UnspentActivationColors,
}

impl ManaSymbol {
    /// The color of one unit of mana of this type, if it is colored.
    pub fn unit_color(self) -> Option<Color> {
        match self {
            ManaSymbol::White => Some(Color::White),
            ManaSymbol::Blue => Some(Color::Blue),
            ManaSymbol::Black => Some(Color::Black),
            ManaSymbol::Red => Some(Color::Red),
            ManaSymbol::Green => Some(Color::Green),
            _ => None,
        }
    }
}

impl ManaProducerFilter {
    pub fn description(&self) -> String {
        match self {
            Self::CardType(kind) => format!("{}s", kind.to_string().to_ascii_lowercase()),
            Self::Supertype(kind) => format!("{} permanents", kind.to_string().to_ascii_lowercase()),
            Self::Subtype(kind) => format!("{kind}s"),
            Self::All(parts) => {
                if let [Self::CardType(kind), Self::Supertype(supertype)] = parts.as_slice() {
                    return format!("{} {}s", supertype.to_string().to_ascii_lowercase(), kind.to_string().to_ascii_lowercase());
                }
                parts.iter().map(Self::description).collect::<Vec<_>>().join(" and ")
            }
        }
    }
}
impl ManaSpendingRestriction {
    pub fn cast_description(&self, alternative: bool) -> String {
        let scope = if alternative { "it this way" } else { "this spell" };
        match self {
            Self::ProducedBy(filter) => format!("Spend only mana produced by {} to cast {scope}", filter.description()),
            Self::OnX { colors, maximum_per_color } => {
                let colors = if colors.count() == 5 { "colored".to_string() } else {
                    Color::ALL.into_iter().filter(|color| colors.contains(*color)).map(Color::name).collect::<Vec<_>>().join(" and/or ")
                };
                let mut text = format!("Spend only {colors} mana on X");
                if let Some(limit) = maximum_per_color {
                    text.push_str(&format!(". No more than {limit} mana of each color may be spent this way"));
                }
                text
            },
            Self::NoMana => format!("You can't spend mana to cast {scope}"),
            Self::AtLeastColors(count) => format!("Spend mana of at least {count} different colors to cast {scope}"),
            Self::GenericManaByMinusOneCounters => "For each generic mana in this spell's total cost, you may put a -1/-1 counter on a creature you control up to its remaining toughness rather than pay that mana".into(),
            _ => format!("Spend only {} to cast {scope}", self.unit_requirement_description()),
        }
    }

    /// The rider an activated ability's restricted cost carries:
    /// "Spend only mana of the chosen color to activate this ability".
    pub fn activation_description(&self) -> String {
        match self {
            Self::OnX { .. } => self.cast_description(false),
            Self::NoMana => "You can't spend mana to activate this ability".to_string(),
            Self::AtLeastColors(count) => format!("Spend mana of at least {count} different colors to activate this ability"),
            Self::GenericManaByMinusOneCounters => "For each generic mana in this ability's total cost, you may put a -1/-1 counter on a creature you control up to its remaining toughness rather than pay that mana".into(),
            _ => format!(
                "Spend only {} to activate this ability",
                self.unit_requirement_description()
            ),
        }
    }

    /// The mana a per-unit restriction admits ("mana of the chosen color",
    /// "black and/or red mana", "mana produced by creatures").
    fn unit_requirement_description(&self) -> String {
        match self {
            Self::ProducedBy(filter) => format!("mana produced by {}", filter.description()),
            Self::SourceChosenColor => "mana of the chosen color".to_string(),
            Self::UnspentActivationColors => "mana of a color that has not been spent this way".to_string(),
            Self::Colors(colors) if colors.count() == 5 => "colored mana".to_string(),
            Self::Colors(colors) => format!(
                "{} mana",
                Color::ALL
                    .into_iter()
                    .filter(|color| colors.contains(*color))
                    .map(Color::name)
                    .collect::<Vec<_>>()
                    .join(" and/or ")
            ),
            Self::Colorless => "colorless mana".to_string(),
            Self::Snow => "snow mana".to_string(),
            Self::OnX { .. } | Self::NoMana | Self::AtLeastColors(_) | Self::GenericManaByMinusOneCounters => "mana".to_string(),
        }
    }

    /// Whether one unit of `symbol` may be spent under this restriction,
    /// judged on the unit itself. `chosen_color` is the paying object's
    /// chosen color; `from_snow_source` is the unit's production provenance.
    /// Producer-type and X-allocation restrictions are judged elsewhere.
    pub fn admits_unit(
        &self,
        symbol: ManaSymbol,
        chosen_color: Option<Color>,
        from_snow_source: bool,
    ) -> bool {
        match self {
            Self::SourceChosenColor => {
                chosen_color.is_some_and(|color| symbol.unit_color() == Some(color))
            }
            Self::Colors(colors) => symbol.unit_color().is_some_and(|color| colors.contains(color)),
            Self::Colorless => symbol == ManaSymbol::Colorless,
            Self::Snow => from_snow_source,
            Self::NoMana | Self::UnspentActivationColors => false,
            Self::ProducedBy(_) | Self::OnX { .. } | Self::AtLeastColors(_) | Self::GenericManaByMinusOneCounters => true,
        }
    }
}

/// Represents a mana cost as a sequence of pips, where each pip is a list of
/// alternative payment options (disjunction).
///
/// The outer vector represents pips that must ALL be paid (conjunction).
/// Each inner vector represents alternative ways to pay that pip (disjunction).
///
/// Examples:
/// - `{2}{W}{W}` = `[[Generic(2)], [White], [White]]`
/// - `{W/U}` (hybrid) = `[[White, Blue]]`
/// - `{2/W}` (twobrid) = `[[Generic(2), White]]`
/// - `{W/P}` (phyrexian) = `[[White, Life(2)]]`
///
/// A proposed payment, a rules snapshot and the printed card can share one
/// price. Keep the pips and their allocation constraints together so a change
/// to either detaches the whole price from the other branches.
#[derive(Clone, PartialEq, Eq, TagKeyWalk, Hash)]
pub struct ManaCost(Arc<ManaCostData>);

impl Default for ManaCost {
    fn default() -> Self {
        static EMPTY: LazyLock<Arc<ManaCostData>> = LazyLock::new(Arc::default);
        Self(Arc::clone(&EMPTY))
    }
}

#[cfg(feature = "serde")]
impl serde::Serialize for ManaCost {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.as_ref().serialize(serializer)
    }
}

#[cfg(feature = "serde")]
impl<'de> serde::Deserialize<'de> for ManaCost {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        ManaCostData::deserialize(deserializer).map(|data| Self(Arc::new(data)))
    }
}

impl std::fmt::Debug for ManaCost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ManaCost")
            .field("pips", &self.0.pips)
            .field("spending_restrictions", &self.0.spending_restrictions)
            .field("x_payment_scope", &self.0.x_payment_scope)
            .field("required_actual_payment", &self.0.required_actual_payment)
            .field("waterbend_payment_scope", &self.0.waterbend_payment_scope)
            .field("priced_from_x", &self.0.priced_from_x)
            .finish()
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename = "ManaCost"))]
#[derive(Clone, PartialEq, Eq, Default, TagKeyWalk, Hash)]
struct ManaCostData {
    pips: Vec<Vec<ManaSymbol>>,
    /// Kept on the priced cost, so taxes, alternative payments, planner roots,
    /// and resumed transactions cannot silently discard a spending condition.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Vec::is_empty"))]
    spending_restrictions: Vec<ManaSpendingRestriction>,
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    x_payment_scope: Option<XPaymentScope>,
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    required_actual_payment: Option<ActualManaAllocation>,
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    waterbend_payment_scope: Option<WaterbendPaymentScope>,
    /// Set once `{X}` pips are rewritten (announced X priced as generic, or a
    /// payment sub-request's expanded pips). The total cost still "contains
    /// {X}" for spend rules such as Rosheen Meanderer's (CR 107.3, 601.2f).
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "is_false_flag"))]
    priced_from_x: bool,
}

#[cfg(feature = "serde")]
fn is_false_flag(value: &bool) -> bool {
    !*value
}

/// Generic mana symbols hold one byte. Larger totals use consecutive pips.
pub fn generic_mana_pips(mut amount: u32) -> impl Iterator<Item = Vec<ManaSymbol>> {
    std::iter::from_fn(move || {
        if amount == 0 {
            return None;
        }
        let chunk = amount.min(u32::from(u8::MAX)) as u8;
        amount -= u32::from(chunk);
        Some(vec![ManaSymbol::Generic(chunk)])
    })
}

fn x_pips(pips: &[Vec<ManaSymbol>]) -> impl Iterator<Item = &Vec<ManaSymbol>> {
    pips.iter().filter(|pip| pip.contains(&ManaSymbol::X))
}

/// Choose one symbol per pip, retaining the first occurrence of each distinct branch.
fn symbol_combinations<P: AsRef<[ManaSymbol]>>(
    pips: impl IntoIterator<Item = P>,
    normalize: impl Fn(&mut [ManaSymbol]),
) -> Vec<Vec<ManaSymbol>> {
    let mut branches = vec![Vec::new()];
    for pip in pips {
        let mut next = Vec::new();
        for branch in &branches {
            for symbol in pip.as_ref() {
                let mut choice = branch.clone();
                choice.push(*symbol);
                normalize(&mut choice);
                if !next.contains(&choice) {
                    next.push(choice);
                }
            }
        }
        branches = next;
    }
    branches
}

impl ManaCost {
    fn make_mut(&mut self) -> &mut ManaCostData {
        Arc::make_mut(&mut self.0)
    }

    /// Creates an empty mana cost.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a mana cost from a list of pips, where each pip is a list of
    /// alternative payment options.
    pub fn from_pips(pips: Vec<Vec<ManaSymbol>>) -> Self {
        if pips.is_empty() {
            return Self::default();
        }
        Self(Arc::new(ManaCostData {
            pips,
            ..Default::default()
        }))
    }

    pub fn from_generic(amount: u32) -> Self {
        Self::from_pips(generic_mana_pips(amount).collect())
    }

    /// Creates a mana cost from a simple list of symbols (each becomes one pip).
    pub fn from_symbols(symbols: Vec<ManaSymbol>) -> Self {
        Self::from_pips(symbols.into_iter().map(|s| vec![s]).collect())
    }

    /// Bind a retained activation's history before payment is locked. Other
    /// spending restrictions and all payment-allocation metadata survive.
    pub fn resolve_activation_history_colors(mut self, allowed: ColorSet) -> Self {
        if self.0.spending_restrictions.is_empty() {
            return self;
        }
        for rule in &mut self.make_mut().spending_restrictions {
            if matches!(rule, ManaSpendingRestriction::UnspentActivationColors) {
                *rule = ManaSpendingRestriction::Colors(allowed);
            }
        }
        self
    }

    /// A designated activation permission removes this rule alone. Preserve
    /// snow/source restrictions, X allocations, exact payment and every pip.
    pub fn without_minimum_color_requirement(mut self) -> Self {
        if self.0.spending_restrictions.is_empty() {
            return self;
        }
        self.make_mut()
            .spending_restrictions
            .retain(|rule| !matches!(rule, ManaSpendingRestriction::AtLeastColors(_)));
        self
    }

    pub fn spending_restrictions(&self) -> &[ManaSpendingRestriction] {
        &self.0.spending_restrictions
    }

    pub fn with_spending_restriction(mut self, restriction: ManaSpendingRestriction) -> Self {
        if matches!(restriction, ManaSpendingRestriction::OnX { .. })
            && self.0.x_payment_scope.is_none()
        {
            self.make_mut().x_payment_scope = Some(XPaymentScope {
                symbols: self.x_pip_count() as u32,
                announced_x: None,
                ordinary_generic: self.generic_mana_total(),
                prepaid_generic: Vec::new(),
                required: None,
                incompatible: false,
            });
        }
        if !self.0.spending_restrictions.contains(&restriction) {
            self.make_mut().spending_restrictions.push(restriction);
        }
        self
    }

    /// Rewrite the price while retaining transaction-wide spending rules.
    pub fn with_pips(&self, pips: Vec<Vec<ManaSymbol>>) -> Self {
        let mut result = ManaCostData {
            pips,
            waterbend_payment_scope: self.0.waterbend_payment_scope.clone(),
            spending_restrictions: self.0.spending_restrictions.clone(),
            x_payment_scope: self.0.x_payment_scope.clone(),
            required_actual_payment: self.0.required_actual_payment,
            priced_from_x: self.0.priced_from_x || self.has_x(),
        };
        if let Some(scope) = result.x_payment_scope.as_mut() {
            let old_x = self.x_pip_count() as u32;
            let new_x = x_pips(&result.pips).count() as u32;
            let added_x = new_x.saturating_sub(old_x);
            scope.symbols = scope.symbols.saturating_add(added_x);
            let value = scope.announced_x.unwrap_or(0);
            let before = self
                .generic_mana_total()
                .saturating_add(old_x.saturating_mul(value));
            let after = result
                .pips
                .iter()
                .filter_map(|pip| match pip.as_slice() {
                    [ManaSymbol::Generic(n)] => Some(u32::from(*n)),
                    _ => None,
                })
                .sum::<u32>()
                .saturating_add(new_x.saturating_mul(value));
            scope.ordinary_generic = scope.ordinary_generic.saturating_add(
                after
                    .saturating_sub(before)
                    .saturating_sub(added_x.saturating_mul(value)),
            );
        }
        let mut result = Self(Arc::new(result));
        result.reprice_waterbend_from(self);
        result
    }

    /// Drop every per-unit spending rule (color, snow, producer, no-mana),
    /// keeping X-allocation rules. Renderers use it to print the rule once
    /// as the ability's rider instead of inside the price.
    pub fn without_unit_spending_restrictions(mut self) -> Self {
        if self.0.spending_restrictions.is_empty() {
            return self;
        }
        self.make_mut().spending_restrictions.retain(|rule| {
            matches!(
                rule,
                ManaSpendingRestriction::OnX { .. }
                    | ManaSpendingRestriction::AtLeastColors(_)
                    | ManaSpendingRestriction::GenericManaByMinusOneCounters
            )
        });
        self
    }

    /// A renderer may print every consumer rider separately from the nominal
    /// price. Only its display clone may erase all riders; payment keeps them.
    pub fn without_spending_restrictions_for_display(mut self) -> Self {
        if self.0.spending_restrictions.is_empty()
            && self.0.x_payment_scope.is_none()
            && self.0.required_actual_payment.is_none()
        {
            return self;
        }
        let data = self.make_mut();
        data.spending_restrictions.clear();
        data.x_payment_scope = None;
        data.required_actual_payment = None;
        self
    }

    pub fn inherit_spending_restrictions(mut self, other: &Self) -> Self {
        for restriction in other.spending_restrictions() {
            self = self.with_spending_restriction(restriction.clone());
        }
        self
    }

    /// Returns the mana value (formerly converted mana cost) of this cost.
    ///
    /// For each pip, uses the maximum mana value among its alternatives.
    pub fn mana_value(&self) -> u32 {
        self.0.pips
            .iter()
            .map(|pip| pip.iter().map(|s| s.mana_value()).max().unwrap_or(0))
            .sum()
    }

    /// Returns this cost's mana value while it is a spell on the stack.
    ///
    /// Outside the stack, X contributes zero. On the stack, each X symbol
    /// contributes the value chosen for X (CR 202.3e).
    pub fn mana_value_with_x(&self, x_value: u32) -> u32 {
        self.0.pips
            .iter()
            .map(|pip| {
                pip.iter()
                    .map(|symbol| match symbol {
                        ManaSymbol::X => x_value,
                        other => other.mana_value(),
                    })
                    .max()
                    .unwrap_or(0)
            })
            .fold(0, u32::saturating_add)
    }

    /// Returns the pips in this mana cost.
    pub fn pips(&self) -> &[Vec<ManaSymbol>] {
        &self.0.pips
    }

    /// The generic total and multiset of other printed symbols (CR 202.1,
    /// 709.4b). A hybrid or Phyrexian pip is one symbol, including all of its
    /// alternatives. Payment permissions and symbol order do not distinguish costs.
    pub fn printed_symbol_key(&self) -> (u64, Vec<Vec<ManaSymbol>>) {
        let mut generic = 0u64;
        let mut symbols = Vec::new();
        for pip in &self.0.pips {
            if let [ManaSymbol::Generic(amount)] = pip.as_slice() {
                generic += u64::from(*amount);
            } else {
                let mut alternatives = pip.clone();
                alternatives.sort_unstable();
                symbols.push(alternatives);
            }
        }
        symbols.sort_unstable();
        (generic, symbols)
    }

    pub fn has_same_printed_symbols(&self, other: &Self) -> bool {
        self.0.pips == other.0.pips || self.printed_symbol_key() == other.printed_symbol_key()
    }

    /// Format the mana cost in oracle-style syntax (e.g., "{2}{W}{W}").
    pub fn to_oracle(&self) -> String {
        fn symbol_text(symbol: ManaSymbol) -> String {
            match symbol {
                ManaSymbol::White => "W".to_string(),
                ManaSymbol::Blue => "U".to_string(),
                ManaSymbol::Black => "B".to_string(),
                ManaSymbol::Red => "R".to_string(),
                ManaSymbol::Green => "G".to_string(),
                ManaSymbol::Colorless => "C".to_string(),
                ManaSymbol::Generic(n) => n.to_string(),
                ManaSymbol::Snow => "S".to_string(),
                ManaSymbol::Life(_) => "P".to_string(),
                ManaSymbol::X => "X".to_string(),
            }
        }

        let mut out = String::new();
        for pip in &self.0.pips {
            let mut parts = Vec::new();
            for symbol in pip {
                parts.push(symbol_text(*symbol));
            }
            out.push('{');
            out.push_str(&parts.join("/"));
            out.push('}');
        }
        out
    }

    /// Adds a pip with a single payment option.
    pub fn push(&mut self, symbol: ManaSymbol) {
        self.push_alternatives(vec![symbol]);
    }

    /// Adds a pip with multiple alternative payment options.
    pub fn push_alternatives(&mut self, alternatives: Vec<ManaSymbol>) {
        if self.0.x_payment_scope.is_none() && self.0.waterbend_payment_scope.is_none() {
            let priced_from_x = self.contains_x_in_total_cost();
            let data = self.make_mut();
            data.priced_from_x = priced_from_x;
            data.pips.push(alternatives);
            return;
        }
        let base = if self.has_waterbend_obligation() {
            self.with_pips(self.pips_with_bound_x_expanded())
        } else { self.clone() };
        let mut pips = base.0.pips.clone();
        pips.push(alternatives);
        *self = base.with_pips(pips);
    }

    /// No mana pips or transaction spending obligations remain. A zero-pip
    /// cost with a spending requirement still needs authoritative validation.
    pub fn is_empty(&self) -> bool {
        self.0.pips.is_empty() && !self.has_waterbend_obligation()
            && self.0.spending_restrictions.is_empty()
    }

    /// Returns the number of pips in this mana cost.
    pub fn pip_count(&self) -> usize {
        self.0.pips.len()
    }

    /// Returns true if this mana cost contains X.
    pub fn has_x(&self) -> bool {
        x_pips(&self.0.pips).next().is_some()
    }

    /// True when this cost contains `{X}` or was priced from a cost that did
    /// (its X pips rewritten to the announced value). "Spend this mana only
    /// on costs that contain {X}" asks this of the whole total cost.
    pub fn contains_x_in_total_cost(&self) -> bool {
        self.0.priced_from_x || self.has_x()
    }

    /// Count each pip offering X once, including pips with other payment options.
    pub fn x_pip_count(&self) -> usize {
        x_pips(&self.0.pips).count()
    }

    /// Generic mana plus the declared value of each pip offering X.
    pub fn generic_mana_total_at_x(&self, x_value: u32) -> u32 {
        self.generic_mana_total()
            .saturating_add((self.x_pip_count() as u32).saturating_mul(x_value))
    }

    /// Returns the total generic mana cost (sum of all Generic(n) pips).
    pub fn generic_mana_total(&self) -> u32 {
        self.0.pips
            .iter()
            .filter_map(|pip| {
                // Only count pips where the only option is Generic
                if pip.len() == 1
                    && let ManaSymbol::Generic(n) = pip[0]
                {
                    return Some(n as u32);
                }
                None
            })
            .sum()
    }

    /// Returns a new ManaCost with generic mana reduced by the given amount.
    /// Reduction cannot make generic costs negative.
    ///
    /// This is used for abilities like Affinity that reduce generic mana costs.
    pub fn reduce_generic(&self, reduction: u32) -> ManaCost {
        // Rewriting X and waterbend also updates their allocation scopes.
        // Even a zero reduction removes explicit single-option {0} pips.
        if reduction == 0
            && self.0.x_payment_scope.is_none()
            && self.0.waterbend_payment_scope.is_none()
            && !self.has_x()
            && !self.0.pips.iter().any(|pip| pip.as_slice() == [ManaSymbol::Generic(0)])
        {
            return self.clone();
        }
        let mut remaining_reduction = reduction;
        let mut new_pips = Vec::new();

        for pip in &self.0.pips {
            // Check if this is a pure Generic pip (single option that is Generic)
            if pip.len() == 1
                && let ManaSymbol::Generic(n) = pip[0]
            {
                let current = n as u32;
                if remaining_reduction >= current {
                    // This pip is fully reduced away
                    remaining_reduction -= current;
                    continue; // Skip this pip entirely
                } else {
                    // Partially reduce this pip
                    let new_generic = current - remaining_reduction;
                    remaining_reduction = 0;
                    if new_generic > 0 {
                        new_pips.push(vec![ManaSymbol::Generic(new_generic as u8)]);
                    }
                    continue;
                }
            }
            // Not a pure Generic pip, keep it as-is
            new_pips.push(pip.clone());
        }

        self.with_pips(new_pips)
    }

    /// Enumerate the payer's cost/reduction choices under CR 118.7.
    /// Hybrid halves remain choices; Phyrexian reduction symbols never reduce life.
    /// The base cost must already have its X value expanded; X in the reduction is zero.
    pub fn reduced_by_mana_cost_options(&self, reduction: &ManaCost) -> Vec<ManaCost> {
        self.reduced_by_mana_cost_options_with_spill(reduction, true)
    }

    /// Preserve every exact payment branch. Colored-only reductions do not
    /// reduce generic mana when their chosen color is absent.
    pub fn reduced_by_mana_cost_options_with_spill(&self, reduction: &ManaCost, spill: bool) -> Vec<ManaCost> {
        fn rank(symbol: &ManaSymbol) -> (u8, u8) {
            match symbol {
                ManaSymbol::Generic(n) => (0, *n),
                ManaSymbol::White => (1, 0),
                ManaSymbol::Blue => (2, 0),
                ManaSymbol::Black => (3, 0),
                ManaSymbol::Red => (4, 0),
                ManaSymbol::Green => (5, 0),
                ManaSymbol::Colorless => (6, 0),
                ManaSymbol::Snow => (7, 0),
                ManaSymbol::Life(n) => (8, *n),
                ManaSymbol::X => (9, 0),
            }
        }
        if reduction.pips().is_empty() {
            return vec![self.clone()];
        }
        let canonical_order = |branch: &mut [ManaSymbol]| branch.sort_by_key(rank);
        let bases = symbol_combinations(self.pips(), canonical_order);
        if bases.is_empty() {
            return Vec::new();
        }
        let halves = reduction.pips().iter().map(|pip| {
            pip.iter()
                .copied()
                .filter(|symbol| !matches!(symbol, ManaSymbol::Life(_)))
                .collect::<Vec<_>>()
        });
        let reductions = symbol_combinations(halves, canonical_order);
        let mut results = Vec::new();
        for base in bases {
            for selected in &reductions {
                let mut remaining = base.clone();
                let mut generic_reduction = 0u32;
                for &symbol in selected {
                    match symbol {
                        ManaSymbol::Generic(n) => generic_reduction += u32::from(n),
                        ManaSymbol::Snow => generic_reduction += 1,
                        ManaSymbol::X => {}
                        ManaSymbol::Life(_) => unreachable!("reduction cannot spend life"),
                        colored => {
                            if let Some(index) =
                                remaining.iter().position(|symbol| *symbol == colored)
                            {
                                remaining.remove(index);
                            } else if spill {
                                generic_reduction += 1;
                            }
                        }
                    }
                }
                let cost = self.with_pips(remaining.into_iter().map(|symbol| vec![symbol]).collect())
                    .reduce_generic(generic_reduction);
                if !results.contains(&cost) {
                    results.push(cost);
                }
            }
        }
        results
    }

    /// "One mana of any color less": remove one existing colored
    /// requirement. A generic reduction is the fallback only when none exists.
    pub fn reduced_by_one_mana_of_any_color_options(&self) -> Vec<ManaCost> {
        self.reduced_by_one_mana_of_any_color_options_with_generic_fallback(true)
    }

    pub fn reduced_by_one_mana_of_any_color_options_with_generic_fallback(&self, generic_fallback: bool) -> Vec<ManaCost> {
        let mut options = Vec::new();
        for symbols in symbol_combinations(self.pips(), |_| {}) {
            let colored = symbols
                .iter()
                .enumerate()
                .filter_map(|(index, symbol)| symbol.unit_color().is_some().then_some(index))
                .collect::<Vec<_>>();
            let pips: Vec<_> = symbols.into_iter().map(|symbol| vec![symbol]).collect();
            if colored.is_empty() {
                let reduced = self.with_pips(pips);
                let reduced = if generic_fallback { reduced.reduce_generic(1) } else { reduced };
                if !options.contains(&reduced) { options.push(reduced); }
            } else {
                for index in colored {
                    let mut reduced = pips.clone();reduced.remove(index);
                    let reduced = self.with_pips(reduced);
                    if !options.contains(&reduced) { options.push(reduced); }
                }
            }
        }
        options
    }

    /// Fixed reductions an offered permanent can contribute. Snow counts as one
    /// generic mana. X and Phyrexian life halves contribute nothing.
    pub fn offering_reduction_choices(&self) -> Vec<Self> {
        let halves = self.pips().iter().map(|pip| {
            pip.iter()
                .filter_map(|symbol| match symbol {
                    ManaSymbol::Life(_) | ManaSymbol::X => None,
                    ManaSymbol::Snow => Some(ManaSymbol::Generic(1)),
                    other => Some(*other),
                })
                .collect::<Vec<_>>()
        });
        // Preserve the ordering of existing offering announcements.
        symbol_combinations(halves.filter(|pip| !pip.is_empty()), |branch| {
            branch.sort_by_key(|symbol| format!("{symbol:?}"))
        })
        .into_iter()
        .map(Self::from_symbols)
        .collect()
    }

    /// Returns a new ManaCost with additional generic mana appended.
    pub fn add_generic(&self, increase: u32) -> ManaCost {
        if increase == 0 {
            return self.clone();
        }

        let mut new_pips = self.0.pips.clone();
        new_pips.extend(generic_mana_pips(increase));
        self.with_pips(new_pips)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cloned_prices_detach_on_payment_changes() {
        let original = ManaCost::from_symbols(vec![ManaSymbol::X]).with_waterbend();
        let branch = original.clone();
        assert!(Arc::ptr_eq(&original.0, &branch.0));
        let mut bound = branch.bind_x_payment(4);
        bound.push(ManaSymbol::Blue);
        assert_eq!(bound.waterbend_capacity(2), 4);
        assert_eq!(original.waterbend_capacity(2), 2);
        assert_eq!(original.to_oracle(), "{X}");
        assert_eq!(bound.to_oracle(), "{4}{U}");
        let ordinary = ManaCost::from_generic(2);
        let unchanged = ordinary
            .clone()
            .bind_x_payment_if_unbound(3)
            .reduce_generic(0);
        assert!(Arc::ptr_eq(&ordinary.0, &unchanged.0));
        assert!(
            ManaCost::from_symbols(vec![ManaSymbol::Generic(0)])
                .reduce_generic(0)
                .is_empty()
        );
        let restricted = ManaCost::new().with_spending_restriction(ManaSpendingRestriction::Snow);
        assert_eq!(
            restricted.spending_restrictions(),
            &[ManaSpendingRestriction::Snow]
        );
        let mut added = ordinary.clone();
        added.push(ManaSymbol::X);
        assert_eq!(ordinary.to_oracle(), "{2}");
        assert_eq!(added, ordinary.with_pips(added.pips().to_vec()));
        added.push(ManaSymbol::Red);
        assert!(added.0.priced_from_x);
        assert!(ManaCost::new().is_empty());
    }

    #[cfg(feature = "serde")]
    #[test]
    fn shared_prices_preserve_the_saved_cost_format() {
        let price = ManaCost::from_symbols(vec![ManaSymbol::Blue]);
        assert_eq!(
            serde_json::to_string(&price).unwrap(),
            r#"{"pips":[["Blue"]]}"#
        );
        let scoped = price
            .with_waterbend()
            .with_spending_restriction(ManaSpendingRestriction::Snow);
        let json = serde_json::to_string(&scoped).unwrap();
        let restored: ManaCost = serde_json::from_str(&json).unwrap();
        assert_eq!(restored, scoped);
        assert_eq!(serde_json::to_string(&restored).unwrap(), json);
    }

    #[test]
    fn source_spending_rules_survive_price_transformations() {
        let rule = ManaSpendingRestriction::ProducedBy(ManaProducerFilter::CardType(crate::types::CardType::Creature));
        let original = ManaCost::from_symbols(vec![ManaSymbol::Generic(2), ManaSymbol::Green])
            .with_spending_restriction(rule.clone());
        for cost in [original.add_generic(3), original.reduce_generic(9), original.with_pips(vec![vec![ManaSymbol::Red]])] {
            assert_eq!(cost.spending_restrictions(), &[rule.clone()]);
        }
        for cost in original.reduced_by_mana_cost_options(&ManaCost::from_symbols(vec![ManaSymbol::Green])) {
            assert_eq!(cost.spending_restrictions(), &[rule.clone()]);
        }
    }

    #[test]
    fn test_mana_symbol_value() {
        assert_eq!(ManaSymbol::White.mana_value(), 1);
        assert_eq!(ManaSymbol::Generic(3).mana_value(), 3);
        assert_eq!(ManaSymbol::X.mana_value(), 0);
        assert_eq!(ManaSymbol::Life(2).mana_value(), 0);
        assert_eq!(ManaSymbol::Colorless.mana_value(), 1);
        assert_eq!(ManaSymbol::Snow.mana_value(), 1);
    }

    #[test]
    fn test_mana_cost_empty() {
        let cost = ManaCost::new();
        assert!(cost.is_empty());
        assert_eq!(cost.mana_value(), 0);
    }

    #[test]
    fn test_mana_cost_simple() {
        // {2}{W}{W} like Serra Angel
        let cost = ManaCost::from_pips(vec![
            vec![ManaSymbol::Generic(2)],
            vec![ManaSymbol::White],
            vec![ManaSymbol::White],
        ]);
        assert_eq!(cost.mana_value(), 4);
        assert_eq!(cost.pip_count(), 3);
    }

    #[test]
    fn test_mana_cost_with_x() {
        // {X}{R}{R} like Fireball
        let cost = ManaCost::from_pips(vec![
            vec![ManaSymbol::X],
            vec![ManaSymbol::Red],
            vec![ManaSymbol::Red],
        ]);
        assert_eq!(cost.mana_value(), 2); // X counts as 0
    }

    #[test]
    fn test_mana_cost_hybrid() {
        // {2}{W/U}{W/U} like some Ravnica cards
        let cost = ManaCost::from_pips(vec![
            vec![ManaSymbol::Generic(2)],
            vec![ManaSymbol::White, ManaSymbol::Blue],
            vec![ManaSymbol::White, ManaSymbol::Blue],
        ]);
        assert_eq!(cost.mana_value(), 4); // max(1,1) = 1 for each hybrid pip
    }

    #[test]
    fn test_mana_cost_twobrid() {
        // {2/W}{2/W}{2/W} like Spectral Procession
        let cost = ManaCost::from_pips(vec![
            vec![ManaSymbol::Generic(2), ManaSymbol::White],
            vec![ManaSymbol::Generic(2), ManaSymbol::White],
            vec![ManaSymbol::Generic(2), ManaSymbol::White],
        ]);
        assert_eq!(cost.mana_value(), 6); // max(2,1) = 2 for each twobrid pip
    }

    #[test]
    fn test_mana_cost_phyrexian() {
        // {1}{W/P}{W/P} like Porcelain Legionnaire
        let cost = ManaCost::from_pips(vec![
            vec![ManaSymbol::Generic(1)],
            vec![ManaSymbol::White, ManaSymbol::Life(2)],
            vec![ManaSymbol::White, ManaSymbol::Life(2)],
        ]);
        assert_eq!(cost.mana_value(), 3); // max(1,0) = 1 for each phyrexian pip
    }

    #[test]
    fn test_mana_cost_phyrexian_hybrid() {
        // {G/U/P} like some cards from All Will Be One
        let cost = ManaCost::from_pips(vec![vec![
            ManaSymbol::Green,
            ManaSymbol::Blue,
            ManaSymbol::Life(2),
        ]]);
        assert_eq!(cost.mana_value(), 1); // max(1,1,0) = 1
    }

    #[test]
    fn test_mana_cost_push() {
        let mut cost = ManaCost::new();
        cost.push(ManaSymbol::Generic(2));
        cost.push(ManaSymbol::Green);
        cost.push(ManaSymbol::Green);
        assert_eq!(cost.mana_value(), 4);
        assert_eq!(cost.pip_count(), 3);
    }

    #[test]
    fn mana_value_with_x_counts_each_x_symbol_on_stack() {
        let cost = ManaCost::from_pips(vec![
            vec![ManaSymbol::X],
            vec![ManaSymbol::X],
            vec![ManaSymbol::Red],
        ]);

        assert_eq!(cost.mana_value(), 1);
        assert_eq!(cost.mana_value_with_x(3), 7);
        assert_eq!(cost.mana_value_with_x(u32::MAX), u32::MAX);
    }

    #[test]
    fn generic_total_at_x_counts_each_x_pip_once() {
        use ManaSymbol::{Generic, Red, X};
        let cost = ManaCost::from_pips(vec![
            vec![Generic(3)],
            vec![Generic(2), Red],
            vec![X],
            vec![X, Red, X],
        ]);
        assert_eq!(cost.generic_mana_total_at_x(0), 3);
        assert_eq!(cost.generic_mana_total_at_x(4), 11);
        assert_eq!(cost.generic_mana_total_at_x(u32::MAX), u32::MAX);
    }

    #[test]
    fn test_mana_cost_push_alternatives() {
        let mut cost = ManaCost::new();
        cost.push(ManaSymbol::Generic(1));
        cost.push_alternatives(vec![ManaSymbol::White, ManaSymbol::Blue]);
        assert_eq!(cost.mana_value(), 2);
        assert_eq!(cost.pip_count(), 2);
    }

    #[test]
    fn test_mana_cost_colorless_eldrazi() {
        // {3}{C} like Thought-Knot Seer
        let cost = ManaCost::from_pips(vec![
            vec![ManaSymbol::Generic(3)],
            vec![ManaSymbol::Colorless],
        ]);
        assert_eq!(cost.mana_value(), 4);
    }

    #[test]
    fn test_generic_mana_total() {
        // {4} - pure generic
        let cost = ManaCost::from_pips(vec![vec![ManaSymbol::Generic(4)]]);
        assert_eq!(cost.generic_mana_total(), 4);

        // {2}{W}{W} - 2 generic plus 2 colored
        let cost = ManaCost::from_pips(vec![
            vec![ManaSymbol::Generic(2)],
            vec![ManaSymbol::White],
            vec![ManaSymbol::White],
        ]);
        assert_eq!(cost.generic_mana_total(), 2);

        // {R}{R} - no generic
        let cost = ManaCost::from_pips(vec![vec![ManaSymbol::Red], vec![ManaSymbol::Red]]);
        assert_eq!(cost.generic_mana_total(), 0);

        // {2/W} hybrid - not pure generic
        let cost = ManaCost::from_pips(vec![vec![ManaSymbol::Generic(2), ManaSymbol::White]]);
        assert_eq!(cost.generic_mana_total(), 0);
    }

    #[test]
    fn test_reduce_generic() {
        // {4} with 3 reduction = {1}
        let cost = ManaCost::from_pips(vec![vec![ManaSymbol::Generic(4)]]);
        let reduced = cost.reduce_generic(3);
        assert_eq!(reduced.mana_value(), 1);
        assert_eq!(reduced.generic_mana_total(), 1);

        // {4} with 4 reduction = free (empty)
        let cost = ManaCost::from_pips(vec![vec![ManaSymbol::Generic(4)]]);
        let reduced = cost.reduce_generic(4);
        assert!(reduced.is_empty());
        assert_eq!(reduced.mana_value(), 0);

        // {4} with 5 reduction = free (capped at 0)
        let cost = ManaCost::from_pips(vec![vec![ManaSymbol::Generic(4)]]);
        let reduced = cost.reduce_generic(5);
        assert!(reduced.is_empty());
        assert_eq!(reduced.mana_value(), 0);

        // {2}{W}{W} with 1 reduction = {1}{W}{W}
        let cost = ManaCost::from_pips(vec![
            vec![ManaSymbol::Generic(2)],
            vec![ManaSymbol::White],
            vec![ManaSymbol::White],
        ]);
        let reduced = cost.reduce_generic(1);
        assert_eq!(reduced.mana_value(), 3);
        assert_eq!(reduced.pip_count(), 3);

        // {2}{W}{W} with 2 reduction = {W}{W}
        let cost = ManaCost::from_pips(vec![
            vec![ManaSymbol::Generic(2)],
            vec![ManaSymbol::White],
            vec![ManaSymbol::White],
        ]);
        let reduced = cost.reduce_generic(2);
        assert_eq!(reduced.mana_value(), 2);
        assert_eq!(reduced.pip_count(), 2);

        // {R}{R} with any reduction = {R}{R} (no generic to reduce)
        let cost = ManaCost::from_pips(vec![vec![ManaSymbol::Red], vec![ManaSymbol::Red]]);
        let reduced = cost.reduce_generic(5);
        assert_eq!(reduced.mana_value(), 2);
        assert_eq!(reduced.pip_count(), 2);

        // {2/W} hybrid with reduction - should not be affected
        let cost = ManaCost::from_pips(vec![vec![ManaSymbol::Generic(2), ManaSymbol::White]]);
        let reduced = cost.reduce_generic(2);
        // Hybrid pip is not pure Generic, so it's kept
        assert_eq!(reduced.pip_count(), 1);
        assert_eq!(reduced.mana_value(), 2);
    }

    #[test]
    fn test_add_generic() {
        let cost = ManaCost::from_pips(vec![vec![ManaSymbol::White], vec![ManaSymbol::Blue]]);
        let increased = cost.add_generic(3);

        assert_eq!(increased.pip_count(), 3);
        assert_eq!(increased.mana_value(), 5);
        assert_eq!(increased.generic_mana_total(), 3);
        assert_eq!(increased.to_oracle(), "{W}{U}{3}");
    }
    #[test]
    fn power_up_mana_reduction_preserves_payer_choices() {
        use ManaSymbol::*;
        let cost = ManaCost::from_pips(vec![vec![Generic(5)], vec![Red, Green], vec![Red, Green]]);
        let reduction = ManaCost::from_pips(vec![vec![Generic(3)], vec![Red, Green]]);
        let mut actual = cost
            .reduced_by_mana_cost_options(&reduction)
            .iter()
            .map(ManaCost::to_oracle)
            .collect::<Vec<_>>();
        actual.sort();
        assert_eq!(actual, vec!["{1}{G}{G}", "{1}{R}{R}", "{2}{G}", "{2}{R}"]);
        // Excess colored reduction becomes generic, never a different color.
        let cost = ManaCost::from_symbols(vec![Generic(2), Blue]);
        assert_eq!(
            cost.reduced_by_mana_cost_options(&ManaCost::from_symbols(vec![Red, Red, Red])),
            vec![ManaCost::from_symbols(vec![Blue])]
        );
        // A Phyrexian symbol in a reduction uses its color, never a life payment.
        assert_eq!(
            cost.reduced_by_mana_cost_options(&ManaCost::from_pips(vec![vec![Blue, Life(2)]])),
            vec![ManaCost::from_symbols(vec![Generic(2)])]
        );
        // Snow reduces generic; colorless reduces matching colorless first.
        assert_eq!(
            ManaCost::from_symbols(vec![Generic(2), Colorless])
                .reduced_by_mana_cost_options(&ManaCost::from_symbols(vec![Colorless, Snow, X])),
            vec![ManaCost::from_symbols(vec![Generic(1)])]
        );
        let mut twobrid = cost
            .reduced_by_mana_cost_options(&ManaCost::from_pips(vec![vec![Generic(2), Blue]]))
            .iter()
            .map(ManaCost::to_oracle)
            .collect::<Vec<_>>();
        twobrid.sort();
        assert_eq!(twobrid, vec!["{2}", "{U}"]);
    }
}

/// Which symbols in a pending production event a replacement rewrites. This
/// is independent of the source filter: colored mana is not colorless mana,
/// and a white-only rewrite must preserve the other symbols in the same event.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, TagKeyWalk)]
pub enum ManaRewriteInput {
    Any,
    Colored,
    Symbol(ManaSymbol),
}
impl ManaRewriteInput {
    pub fn matches(self, symbol: ManaSymbol) -> bool {
        match self {
            Self::Any => true,
            Self::Colored => matches!(symbol, ManaSymbol::White | ManaSymbol::Blue |
                ManaSymbol::Black | ManaSymbol::Red | ManaSymbol::Green),
            Self::Symbol(required) => symbol == required,
        }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, TagKeyWalk)]
pub enum ManaRewriteOutput {
    Symbol(ManaSymbol),
    /// Materialized when a resolving instruction registers its replacement.
    ChosenColor,
    /// A fresh decision when the replacement applies, owned by its controller.
    ChooseColor,
    /// One occurrence selects one matching basic-land rewrite for the entire
    /// production, in Plains/Island/Swamp/Mountain/Forest order. Multiple land
    /// types do not create multiple independently applicable effects.
    ByBasicLandType([Option<ManaSymbol>; 5]),
    /// Text changes can make several printed clauses refer to the same land type.
    ByLandTypeClauses([(crate::Subtype, Option<ManaSymbol>); 5]),
}

impl ManaRewriteOutput {
    pub fn land_type_clauses(self) -> Option<[(crate::Subtype, Option<ManaSymbol>); 5]> {
        use crate::Subtype::{Plains, Island, Swamp, Mountain, Forest};
        match self {
            Self::ByBasicLandType(outputs) => {
                let lands = [Plains, Island, Swamp, Mountain, Forest];
                Some(std::array::from_fn(|i| (lands[i], outputs[i])))
            }
            Self::ByLandTypeClauses(clauses) => Some(clauses),
            _ => None,
        }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, TagKeyWalk)]
pub enum ManaRewriteQuantity {
    Preserve,
    Exact(u32),
}

/// Authoritative typed production rewrite, shared by static and registered
/// replacement owners. None of these semantic fields defaults during decoding.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct ManaOutputRewrite {
    pub source_filter: crate::filter_model::ObjectFilter,
    #[cfg_attr(feature = "serde", serde(deserialize_with = "crate::mana::deserialize_required_mana_option"))]
    pub controller: Option<crate::filter_model::PlayerFilter>,
    pub tapped_for_mana: bool,
    pub input: ManaRewriteInput,
    pub output: ManaRewriteOutput,
    pub quantity: ManaRewriteQuantity,
    /// Authored clause shape; presentation only, never consulted by rules.
    #[cfg_attr(feature = "serde", serde(default))]
    pub surface: ManaOutputRewriteSurface,
}

/// Which authored clause a mana production rewrite was read from.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, TagKeyWalk)]
pub enum ManaOutputRewriteSurface {
    /// "If a land is tapped for mana, it produces ..." (Contamination).
    Passive,
    /// "if a player taps a nonbasic land for mana, it produces ..." (Pale Moon).
    PlayerTaps,
    /// "if a player taps a Mountain for mana, that Mountain produces ..."
    /// (Chaos Moon): `PlayerTaps` with the tapped source named again.
    PlayerTapsNamedSource,
    /// "spells and abilities you control that would add colored mana instead
    /// add that much white mana" (False Dawn).
    SpellsAndAbilitiesWouldAdd,
}

impl Default for ManaOutputRewriteSurface {
    fn default() -> Self {
        Self::Passive
    }
}

#[cfg(all(test, feature = "serde"))]
mod mana_output_rewrite_wire_contract {
    use super::*;
    #[test]
    fn new_rewrite_semantics_are_authoritative_and_never_defaulted_from_a_label() {
        let rule = ManaOutputRewrite {source_filter: crate::filter_model::ObjectFilter::land(), controller: None,
            tapped_for_mana: true, input: ManaRewriteInput::Any, output: ManaRewriteOutput::ChooseColor,
            quantity: ManaRewriteQuantity::Exact(1), surface: ManaOutputRewriteSurface::Passive};
        let wire = serde_json::to_value(&rule).unwrap();
        assert_eq!(serde_json::from_value::<ManaOutputRewrite>(wire.clone()).unwrap(), rule);
        for field in ["source_filter", "controller", "tapped_for_mana", "input", "output", "quantity"] {
            let mut missing = wire.clone(); missing.as_object_mut().unwrap().remove(field);
            assert!(serde_json::from_value::<ManaOutputRewrite>(missing).is_err(), "missing {field}");
        }
    }
}

/// Require the field itself while permitting an explicit null value. Serde's
/// ordinary Option handling would otherwise erase a missing scope silently.
#[cfg(feature = "serde")]
pub(crate) fn deserialize_required_mana_option<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where D: serde::Deserializer<'de>, T: serde::Deserialize<'de> {
    <Option<T> as serde::Deserialize>::deserialize(deserializer)
}

#[cfg(test)]
mod reduction_branch_policy_regressions {
    use super::*;
    #[test]
    fn offering_announcements_keep_choice_order_and_merge_equivalent_halves() {
        use ManaSymbol::*;
        let cost = ManaCost::from_pips(vec![
            vec![Red, Blue], vec![Red, Blue], vec![Snow, Life(2)], vec![X],
        ]);
        let options: Vec<_> = cost.offering_reduction_choices().iter().map(ManaCost::to_oracle).collect();
        assert_eq!(options, ["{1}{R}{R}", "{U}{1}{R}", "{U}{U}{1}"]);
    }

    #[test]
    fn whole_cost_choices_preserve_distinct_colored_pairs_and_spending_policy() {
        use ManaSymbol::*;
        let restriction=ManaSpendingRestriction::Colors([crate::Color::White,crate::Color::Blue].into_iter().collect());
        let cost=ManaCost::from_symbols(vec![White,Blue,Black]).with_spending_restriction(restriction.clone());
        let options=cost.reduced_by_mana_cost_options_with_spill(&ManaCost::from_pips(vec![vec![White,Blue,Black]]),true);
        let mut strings=options.iter().map(ManaCost::to_oracle).collect::<Vec<_>>();strings.sort();
        assert_eq!(strings,vec!["{U}{B}","{W}{B}","{W}{U}"]);
        assert!(options.iter().all(|option|option.spending_restrictions()==std::slice::from_ref(&restriction)));
        let only_generic=ManaCost::from_symbols(vec![Generic(2)]);
        let colored=ManaCost::from_symbols(vec![White]);
        assert_eq!(only_generic.reduced_by_mana_cost_options_with_spill(&colored,false),vec![only_generic.clone()]);
        assert_eq!(only_generic.reduced_by_mana_cost_options_with_spill(&colored,true),vec![ManaCost::from_symbols(vec![Generic(1)])]);
    }
}

#[cfg(test)]
mod actual_colored_requirement_reduction_tests {
    use super::*;
    #[test]
    fn any_color_policy_cannot_choose_absent_color_or_reduce_a_generic_component_first() {
        use ManaSymbol::*;
        let mut options=ManaCost::from_symbols(vec![White,Blue,Black])
            .reduced_by_one_mana_of_any_color_options().iter().map(ManaCost::to_oracle).collect::<Vec<_>>();
        options.sort();assert_eq!(options,vec!["{U}{B}","{W}{B}","{W}{U}"]);
        let options=ManaCost::from_symbols(vec![Generic(1),White,Blue,Black]).reduced_by_one_mana_of_any_color_options();
        assert!(options.iter().all(|cost|cost.generic_mana_total()==1));
        assert_eq!(ManaCost::from_symbols(vec![Generic(2),Colorless]).reduced_by_one_mana_of_any_color_options(),vec![ManaCost::from_symbols(vec![Generic(1),Colorless])]);
        assert_eq!(ManaCost::from_symbols(vec![Snow]).reduced_by_one_mana_of_any_color_options(),vec![ManaCost::from_symbols(vec![Snow])]);
        let mut hybrid=ManaCost::from_pips(vec![vec![White,Blue],vec![Black]])
            .reduced_by_one_mana_of_any_color_options().iter().map(ManaCost::to_oracle).collect::<Vec<_>>();
        hybrid.sort();assert_eq!(hybrid,vec!["{B}","{U}","{W}"]);
    }
}

#[cfg(test)]
mod minimum_color_exception_tests {
 use super::*;
 #[test]fn removing_minimum_colors_preserves_pips_and_independent_snow_rule(){
  let cost=ManaCost::from_symbols(vec![ManaSymbol::Generic(2),ManaSymbol::Blue])
   .with_spending_restriction(ManaSpendingRestriction::AtLeastColors(3))
   .with_spending_restriction(ManaSpendingRestriction::Snow);
  let expected=ManaCost::from_symbols(vec![ManaSymbol::Generic(2),ManaSymbol::Blue]).with_spending_restriction(ManaSpendingRestriction::Snow);
  assert_eq!(cost.without_minimum_color_requirement(),expected);
 }
}
