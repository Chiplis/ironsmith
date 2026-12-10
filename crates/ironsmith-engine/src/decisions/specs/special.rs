//! Special decision specifications.
//!
//! These specs are for specialized decisions that don't fit neatly into
//! the other categories: scry, surveil, distribute, mana colors, counter removal.

use crate::color::Color;
use crate::decision::FallbackStrategy;
use crate::decisions::context::{
    ColorsContext, CountersContext, DecisionContext, DistributeContext, DistributeTarget,
    OrderContext, PartitionContext,
};
use crate::decisions::spec::{DecisionPrimitive, DecisionSpec};
use crate::game_state::{GameState, Target};
use crate::ids::{ObjectId, PlayerId};
use crate::object::CounterType;

// ============================================================================
// ScrySpec - Scry N cards
// ============================================================================

/// Specification for scrying cards.
/// Player looks at top N cards and puts any number on bottom in any order.
#[derive(Debug, Clone)]
pub struct ScrySpec {
    /// The source of the effect.
    pub source: ObjectId,
    /// The cards being looked at (top of library).
    pub cards: Vec<ObjectId>,
}

impl ScrySpec {
    /// Create a new ScrySpec.
    pub fn new(source: ObjectId, cards: Vec<ObjectId>) -> Self {
        Self { source, cards }
    }
}

/// Response for scry: cards to put on bottom (in order).
/// Cards not in this list stay on top.
pub type ScryResponse = Vec<ObjectId>;

impl DecisionSpec for ScrySpec {
    type Response = ScryResponse;

    fn description(&self) -> String {
        format!("Scry {} card(s)", self.cards.len())
    }

    fn primitive(&self) -> DecisionPrimitive {
        DecisionPrimitive::Partition
    }

    fn default_response(&self, _strategy: FallbackStrategy) -> ScryResponse {
        // Default: keep all cards on top
        Vec::new()
    }

    fn build_context(
        &self,
        player: PlayerId,
        _source: Option<ObjectId>,
        game: &GameState,
    ) -> DecisionContext {
        let cards: Vec<(ObjectId, String)> = self
            .cards
            .iter()
            .map(|&id| {
                let name = game
                    .object(id)
                    .map(|o| o.name.to_string())
                    .unwrap_or_else(|| "Unknown".to_string());
                (id, name)
            })
            .collect();

        DecisionContext::Partition(PartitionContext::scry(player, Some(self.source), cards))
    }
}

// ============================================================================
// SurveilSpec - Surveil N cards
// ============================================================================

/// Specification for surveilling cards.
/// Player looks at top N cards and puts any number in graveyard.
#[derive(Debug, Clone)]
pub struct SurveilSpec {
    /// The source of the effect.
    pub source: ObjectId,
    /// The cards being looked at (top of library).
    pub cards: Vec<ObjectId>,
}

impl SurveilSpec {
    /// Create a new SurveilSpec.
    pub fn new(source: ObjectId, cards: Vec<ObjectId>) -> Self {
        Self { source, cards }
    }
}

/// Response for surveil: cards to put in graveyard.
/// Cards not in this list stay on top of library.
pub type SurveilResponse = Vec<ObjectId>;

impl DecisionSpec for SurveilSpec {
    type Response = SurveilResponse;

    fn description(&self) -> String {
        format!("Surveil {} card(s)", self.cards.len())
    }

    fn primitive(&self) -> DecisionPrimitive {
        DecisionPrimitive::Partition
    }

    fn default_response(&self, _strategy: FallbackStrategy) -> SurveilResponse {
        // Default: keep all cards on top of library
        Vec::new()
    }

    fn build_context(
        &self,
        player: PlayerId,
        _source: Option<ObjectId>,
        game: &GameState,
    ) -> DecisionContext {
        let cards: Vec<(ObjectId, String)> = self
            .cards
            .iter()
            .map(|&id| {
                let name = game
                    .object(id)
                    .map(|o| o.name.to_string())
                    .unwrap_or_else(|| "Unknown".to_string());
                (id, name)
            })
            .collect();

        DecisionContext::Partition(PartitionContext::surveil(player, Some(self.source), cards))
    }
}

// ============================================================================
// OrderGraveyardSpec - Reorder a graveyard
// ============================================================================

/// Specification for ordering the cards in a graveyard.
#[derive(Debug, Clone)]
pub struct OrderGraveyardSpec {
    /// The source of the effect.
    pub source: ObjectId,
    /// The cards in the graveyard (in current order).
    pub cards: Vec<ObjectId>,
}

impl OrderGraveyardSpec {
    pub fn new(source: ObjectId, cards: Vec<ObjectId>) -> Self {
        Self { source, cards }
    }
}

impl DecisionSpec for OrderGraveyardSpec {
    type Response = Vec<ObjectId>;

    fn description(&self) -> String {
        "Reorder graveyard".to_string()
    }

    fn primitive(&self) -> DecisionPrimitive {
        DecisionPrimitive::Order
    }

    fn default_response(&self, _strategy: FallbackStrategy) -> Vec<ObjectId> {
        self.cards.clone()
    }

    fn build_context(
        &self,
        player: PlayerId,
        _source: Option<ObjectId>,
        game: &GameState,
    ) -> DecisionContext {
        let items: Vec<(ObjectId, String)> = self
            .cards
            .iter()
            .map(|&id| {
                let name = game
                    .object(id)
                    .map(|o| o.name.to_string())
                    .unwrap_or_else(|| "Unknown".to_string());
                (id, name)
            })
            .collect();

        DecisionContext::Order(OrderContext::new(
            player,
            Some(self.source),
            "Reorder graveyard",
            items,
        ))
    }
}

// ============================================================================
// OrderLibraryTopSpec - Reorder the top of a library
// ============================================================================

/// Specification for ordering a tagged set of cards on top of a library.
#[derive(Debug, Clone)]
pub struct OrderLibraryTopSpec {
    /// The source of the effect.
    pub source: ObjectId,
    /// The cards being reordered (in current top-to-bottom order).
    pub cards: Vec<ObjectId>,
}

impl OrderLibraryTopSpec {
    pub fn new(source: ObjectId, cards: Vec<ObjectId>) -> Self {
        Self { source, cards }
    }
}

impl DecisionSpec for OrderLibraryTopSpec {
    type Response = Vec<ObjectId>;

    fn description(&self) -> String {
        "Reorder top of library".to_string()
    }

    fn primitive(&self) -> DecisionPrimitive {
        DecisionPrimitive::Order
    }

    fn default_response(&self, _strategy: FallbackStrategy) -> Vec<ObjectId> {
        self.cards.clone()
    }

    fn build_context(
        &self,
        player: PlayerId,
        _source: Option<ObjectId>,
        game: &GameState,
    ) -> DecisionContext {
        let items: Vec<(ObjectId, String)> = self
            .cards
            .iter()
            .map(|&id| {
                let name = game
                    .object(id)
                    .map(|o| o.name.to_string())
                    .unwrap_or_else(|| "Unknown".to_string());
                (id, name)
            })
            .collect();

        DecisionContext::Order(OrderContext::new(
            player,
            Some(self.source),
            "Reorder top of library",
            items,
        ).with_private_options(true))
    }
}

// ============================================================================
// DistributeSpec - Distribute amount among targets
// ============================================================================

/// Specification for distributing an amount among targets.
/// Used for damage distribution, counter distribution, etc.
#[derive(Debug, Clone)]
pub struct DistributeSpec {
    /// The source of the effect.
    pub source: ObjectId,
    /// Total amount to distribute.
    pub total: u32,
    /// Valid targets to distribute among.
    pub targets: Vec<Target>,
    /// Minimum amount per target (usually 1 for damage).
    pub min_per_target: u32,
}

impl DistributeSpec {
    /// Create a new DistributeSpec.
    pub fn new(source: ObjectId, total: u32, targets: Vec<Target>, min_per_target: u32) -> Self {
        Self {
            source,
            total,
            targets,
            min_per_target,
        }
    }

    /// Create a spec for distributing damage (min 1 per target).
    pub fn damage(source: ObjectId, total: u32, targets: Vec<Target>) -> Self {
        Self::new(source, total, targets, 1)
    }

    /// Create a spec for distributing counters (can put 0 on some targets).
    pub fn counters(source: ObjectId, total: u32, targets: Vec<Target>) -> Self {
        Self::new(source, total, targets, 0)
    }
}

/// Response for distribute: (target, amount) pairs.
pub type DistributeResponse = Vec<(Target, u32)>;

impl DecisionSpec for DistributeSpec {
    type Response = DistributeResponse;

    fn description(&self) -> String {
        format!("Distribute {} among targets", self.total)
    }

    fn primitive(&self) -> DecisionPrimitive {
        DecisionPrimitive::Distribute {
            total: self.total,
            min_per_target: self.min_per_target,
        }
    }

    fn default_response(&self, _strategy: FallbackStrategy) -> DistributeResponse {
        // Default: put all on first target
        if let Some(first) = self.targets.first() {
            vec![(*first, self.total)]
        } else {
            Vec::new()
        }
    }

    fn build_context(
        &self,
        player: PlayerId,
        _source: Option<ObjectId>,
        game: &GameState,
    ) -> DecisionContext {
        let targets: Vec<DistributeTarget> = self
            .targets
            .iter()
            .map(|target| {
                let name = match target {
                    Target::Object(id) => game
                        .object(*id)
                        .map(|o| o.name.to_string())
                        .unwrap_or_else(|| "Unknown".to_string()),
                    Target::Player(pid) => format!("Player {}", pid.index() + 1),
                };
                DistributeTarget {
                    target: *target,
                    name,
                }
            })
            .collect();

        DecisionContext::Distribute(DistributeContext::new(
            player,
            Some(self.source),
            format!("Distribute {} among targets", self.total),
            self.total,
            targets,
            self.min_per_target,
        ))
    }
}

// ============================================================================
// ManaColorsSpec - Choose mana colors
// ============================================================================

/// Specification for choosing mana colors.
/// Used by abilities like Birds of Paradise, City of Brass, etc.
#[derive(Debug, Clone)]
pub struct ManaColorsSpec {
    /// The source of the ability.
    pub source: ObjectId,
    /// Number of mana to add.
    pub count: u32,
    /// If true, all mana must be the same color.
    pub same_color: bool,
    /// If true, selected mana colors must be different when possible.
    pub distinct_colors: bool,
    /// Available colors (None = all five colors).
    pub available_colors: Option<Vec<Color>>,
    /// Total mana the instruction adds. Equals `count` unless one color is
    /// picked for several mana (Black Lotus picks one color for three);
    /// `None` when the colors are chosen for something other than mana.
    pub mana_amount: Option<u32>,
}

impl ManaColorsSpec {
    /// State the total mana being added when it differs from the number of
    /// colors picked.
    pub fn with_mana_amount(mut self, mana_amount: u32) -> Self {
        self.mana_amount = Some(mana_amount);
        self
    }

    /// Colors chosen for something other than adding mana ("As this enters,
    /// choose a color").
    pub fn without_mana(mut self) -> Self {
        self.mana_amount = None;
        self
    }

    /// Create a new ManaColorsSpec for any color.
    pub fn any_color(source: ObjectId, count: u32, same_color: bool) -> Self {
        Self {
            source,
            count,
            same_color,
            distinct_colors: false,
            available_colors: None,
            mana_amount: Some(count),
        }
    }

    /// Create a new ManaColorsSpec for different colors.
    pub fn different_colors(source: ObjectId, count: u32) -> Self {
        Self {
            source,
            count,
            same_color: false,
            distinct_colors: true,
            available_colors: None,
            mana_amount: Some(count),
        }
    }

    /// Create a new ManaColorsSpec with restricted colors.
    pub fn restricted(
        source: ObjectId,
        count: u32,
        same_color: bool,
        available_colors: Vec<Color>,
    ) -> Self {
        Self {
            source,
            count,
            same_color,
            distinct_colors: false,
            available_colors: Some(available_colors),
            mana_amount: Some(count),
        }
    }

    /// Create a new ManaColorsSpec with restricted different colors.
    pub fn restricted_different_colors(
        source: ObjectId,
        count: u32,
        available_colors: Vec<Color>,
    ) -> Self {
        Self {
            source,
            count,
            same_color: false,
            distinct_colors: true,
            available_colors: Some(available_colors),
            mana_amount: Some(count),
        }
    }
}

impl DecisionSpec for ManaColorsSpec {
    type Response = Vec<Color>;

    fn description(&self) -> String {
        let Some(mana_amount) = self.mana_amount else {
            return crate::decisions::context::plain_colors_description(
                self.count,
                self.same_color,
                self.distinct_colors,
            );
        };
        crate::decisions::context::mana_colors_description(
            mana_amount,
            self.same_color,
            self.distinct_colors,
            self.available_colors.as_deref(),
        )
    }

    fn primitive(&self) -> DecisionPrimitive {
        DecisionPrimitive::SelectColors {
            count: self.count,
            same_color: self.same_color,
            distinct_colors: self.distinct_colors,
        }
    }

    fn default_response(&self, _strategy: FallbackStrategy) -> Vec<Color> {
        // Default: green (arbitrary but consistent)
        let available = self.available_colors.as_deref().unwrap_or(&Color::ALL);
        let default_color = available.first().copied().unwrap_or(Color::Green);
        if self.distinct_colors && !self.same_color {
            let mut colors = available
                .iter()
                .copied()
                .take(self.count as usize)
                .collect::<Vec<_>>();
            while colors.len() < self.count as usize {
                colors.push(default_color);
            }
            colors
        } else {
            vec![default_color; self.count as usize]
        }
    }

    fn build_context(
        &self,
        player: PlayerId,
        _source: Option<ObjectId>,
        _game: &GameState,
    ) -> DecisionContext {
        let mut ctx = if let Some(colors) = &self.available_colors {
            ColorsContext::restricted(
                player,
                Some(self.source),
                self.count,
                self.same_color,
                self.distinct_colors,
                colors.clone(),
            )
        } else {
            ColorsContext::any_color(
                player,
                Some(self.source),
                self.count,
                self.same_color,
                self.distinct_colors,
            )
        };
        ctx.description = self.description();

        DecisionContext::Colors(ctx)
    }
}

// ============================================================================
// CounterRemovalSpec - Choose counters to remove
// ============================================================================

/// Specification for choosing counters to remove from a permanent or player.
/// Used by effects like Hex Parasite and Price of Betrayal.
#[derive(Debug, Clone)]
pub struct CounterRemovalSpec {
    /// The source of the effect.
    pub source: ObjectId,
    /// The permanent or player to remove counters from.
    pub target: Target,
    /// Minimum total counters that must be removed.
    pub min_total: u64,
    /// Maximum total counters that can be removed.
    pub max_total: u64,
    /// Available counters: (counter_type, count_available).
    pub available_counters: Vec<(CounterType, u32)>,
}

impl CounterRemovalSpec {
    /// Create a new CounterRemovalSpec.
    pub fn new(
        source: ObjectId,
        target: ObjectId,
        max_total: u32,
        available_counters: Vec<(CounterType, u32)>,
    ) -> Self {
        Self::for_target(
            source,
            Target::Object(target),
            max_total,
            available_counters,
        )
    }

    /// Create a counter-removal decision for a player.
    pub fn for_player(
        source: ObjectId,
        target: PlayerId,
        max_total: u32,
        available_counters: Vec<(CounterType, u32)>,
    ) -> Self {
        Self::for_target(
            source,
            Target::Player(target),
            max_total,
            available_counters,
        )
    }

    /// Create a counter-removal decision for either supported target domain.
    pub fn for_target(
        source: ObjectId,
        target: Target,
        max_total: u32,
        available_counters: Vec<(CounterType, u32)>,
    ) -> Self {
        Self::for_target_wide(source, target, u64::from(max_total), available_counters)
    }

    pub fn for_target_wide(
        source: ObjectId,
        target: Target,
        max_total: u64,
        available_counters: Vec<(CounterType, u32)>,
    ) -> Self {
        Self { source, target, min_total: 0, max_total, available_counters }
    }

    pub fn with_min_total(mut self, min_total: u32) -> Self {
        self.min_total = u64::from(min_total).min(self.max_total);
        self
    }

    pub fn with_min_total_wide(mut self, min_total: u64) -> Self {
        self.min_total = min_total.min(self.max_total);
        self
    }
}

/// Response for counter removal: (counter_type, count_to_remove) pairs.
pub type CounterRemovalResponse = Vec<(CounterType, u32)>;

impl DecisionSpec for CounterRemovalSpec {
    type Response = CounterRemovalResponse;

    fn description(&self) -> String {
        if self.min_total == self.max_total {
            format!("Choose {} counters to remove", self.max_total)
        } else {
            format!("Choose up to {} counters to remove", self.max_total)
        }
    }

    fn primitive(&self) -> DecisionPrimitive {
        DecisionPrimitive::SelectCounters {
            min_total: self.min_total,
            max_total: self.max_total,
        }
    }

    fn default_response(&self, strategy: FallbackStrategy) -> CounterRemovalResponse {
        match strategy {
            FallbackStrategy::Maximum => {
                // Remove as many counters as possible
                let mut remaining = self.max_total;
                let mut selections = Vec::new();
                for (counter_type, available) in &self.available_counters {
                    if remaining == 0 {
                        break;
                    }
                    let to_remove = (*available).min(u32::try_from(remaining).unwrap_or(u32::MAX));
                    if to_remove > 0 {
                        selections.push((*counter_type, to_remove));
                        remaining -= u64::from(to_remove);
                    }
                }
                selections
            }
            _ => Vec::new(), // Default: don't remove any counters
        }
    }

    fn build_context(
        &self,
        player: PlayerId,
        _source: Option<ObjectId>,
        game: &GameState,
    ) -> DecisionContext {
        let target_name = match self.target {
            Target::Object(id) => game.object(id).map(|object| object.name.to_string()),
            Target::Player(id) => game.player(id).map(|player| player.name.clone()),
        }
        .unwrap_or_else(|| "Unknown".to_string());

        DecisionContext::Counters(CountersContext::new_wide(
            player,
            Some(self.source),
            self.target,
            target_name,
            self.min_total,
            self.max_total,
            self.available_counters.clone(),
        ))
    }
}

// ============================================================================
// Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::PlayerId;

    #[test]
    fn test_scry_spec() {
        let source = ObjectId::from_raw(1);
        let cards = vec![ObjectId::from_raw(2), ObjectId::from_raw(3)];
        let spec = ScrySpec::new(source, cards);

        assert!(spec.description().contains("Scry 2"));
        // Default keeps all on top
        assert!(spec.default_response(FallbackStrategy::Decline).is_empty());
    }

    #[test]
    fn test_surveil_spec() {
        let source = ObjectId::from_raw(1);
        let cards = vec![ObjectId::from_raw(2)];
        let spec = SurveilSpec::new(source, cards);

        assert!(spec.description().contains("Surveil 1"));
        // Default keeps all on library
        assert!(spec.default_response(FallbackStrategy::Decline).is_empty());
    }

    #[test]
    fn test_distribute_spec_damage() {
        let source = ObjectId::from_raw(1);
        let targets = vec![
            Target::Player(PlayerId::from_index(0)),
            Target::Player(PlayerId::from_index(1)),
        ];
        let spec = DistributeSpec::damage(source, 5, targets.clone());

        assert!(spec.description().contains("Distribute 5"));
        assert!(matches!(
            spec.primitive(),
            DecisionPrimitive::Distribute {
                total: 5,
                min_per_target: 1
            }
        ));

        // Default puts all on first target
        let response = spec.default_response(FallbackStrategy::FirstOption);
        assert_eq!(response.len(), 1);
        assert_eq!(response[0].1, 5);
    }

    #[test]
    fn test_mana_colors_spec() {
        let source = ObjectId::from_raw(1);
        let spec = ManaColorsSpec::any_color(source, 2, false);

        assert_eq!(spec.description(), "Add two mana in any combination of colors");
        let response = spec.default_response(FallbackStrategy::FirstOption);
        assert_eq!(response.len(), 2);

        // One color picked for three mana still states all three.
        let lotus = ManaColorsSpec::any_color(source, 1, true).with_mana_amount(3);
        assert_eq!(lotus.description(), "Add three mana of any one color");
        assert_eq!(lotus.default_response(FallbackStrategy::FirstOption).len(), 1);
    }

    #[test]
    fn test_counter_removal_spec() {
        let source = ObjectId::from_raw(1);
        let target = ObjectId::from_raw(2);
        let available = vec![(CounterType::PlusOnePlusOne, 3), (CounterType::Loyalty, 2)];
        let spec = CounterRemovalSpec::new(source, target, 4, available);

        assert!(spec.description().contains("up to 4"));

        // Default removes nothing
        assert!(spec.default_response(FallbackStrategy::Decline).is_empty());

        // Maximum removes as much as possible
        let max = spec.default_response(FallbackStrategy::Maximum);
        let total_removed: u32 = max.iter().map(|(_, count)| count).sum();
        assert_eq!(total_removed, 4);

        let mandatory = spec.clone().with_min_total(4);
        assert_eq!(mandatory.description(), "Choose 4 counters to remove");
        assert!(matches!(
            mandatory.primitive(),
            DecisionPrimitive::SelectCounters {
                min_total: 4,
                max_total: 4,
            }
        ));
    }
}
