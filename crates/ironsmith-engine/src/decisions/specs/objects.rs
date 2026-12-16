//! Object selection decision specifications.
//!
//! These specs are for decisions where the player selects one or more objects
//! (permanents, cards, etc.) from a list of candidates.

use crate::decision::FallbackStrategy;
use crate::decisions::context::{
    DecisionContext, DecisionHiddenCardVisibility, ProliferateContext, SelectObjectsContext,
    SelectableObject, SelectionRevealPolicy,
};
use crate::decisions::spec::{DecisionPrimitive, DecisionSpec};
use crate::game_state::GameState;
use crate::ids::{ObjectId, PlayerId};
use crate::targeting::normalize_targets_for_requirements;

// ============================================================================
// SacrificeSpec - Choose permanent(s) to sacrifice
// ============================================================================

/// Specification for choosing a permanent to sacrifice.
#[derive(Debug, Clone)]
pub struct SacrificeSpec {
    /// The source of the effect.
    pub source: ObjectId,
    /// Description of what kind of permanent to sacrifice (e.g., "a creature").
    pub description: String,
    /// The candidates (objects that can be sacrificed).
    /// This is stored here so specs can be fully self-contained.
    pub candidates: Vec<ObjectId>,
}

impl SacrificeSpec {
    /// Create a new SacrificeSpec.
    pub fn new(
        source: ObjectId,
        description: impl Into<String>,
        candidates: Vec<ObjectId>,
    ) -> Self {
        Self {
            source,
            description: description.into(),
            candidates,
        }
    }
}

impl DecisionSpec for SacrificeSpec {
    type Response = ObjectId;

    fn description(&self) -> String {
        format!("Choose {} to sacrifice", self.description)
    }

    fn primitive(&self) -> DecisionPrimitive {
        DecisionPrimitive::SelectObjects {
            min: 1,
            max: Some(1),
        }
    }

    fn default_response(&self, _strategy: FallbackStrategy) -> ObjectId {
        // For mandatory sacrifice, default to first candidate
        self.candidates
            .first()
            .copied()
            .expect("SacrificeSpec requires at least one candidate")
    }

    fn build_context(
        &self,
        player: PlayerId,
        _source: Option<ObjectId>,
        game: &GameState,
    ) -> DecisionContext {
        let candidates: Vec<SelectableObject> = self
            .candidates
            .iter()
            .map(|&id| {
                let name = game
                    .object(id)
                    .map(|o| o.name.to_string())
                    .unwrap_or_else(|| "Unknown".to_string());
                SelectableObject::new(id, name)
            })
            .collect();

        DecisionContext::SelectObjects(
            SelectObjectsContext::new(
                player,
                Some(self.source),
                format!("Choose {} to sacrifice", self.description),
                candidates,
                1,
                Some(1),
            )
            .with_reveal_policy(SelectionRevealPolicy::Public),
        )
    }
}

// ============================================================================
// ChooseObjectsSpec - Choose one or more objects from candidates
// ============================================================================

/// Specification for choosing one or more objects from a list of candidates.
#[derive(Debug, Clone)]
pub struct ChooseObjectsSpec {
    pub ballot: Option<crate::decisions::context::Ballot<ObjectId>>,
    /// The hidden cards inspected in a search, including cards the filter rejects.
    pub search_pool: Option<Vec<ObjectId>>,
    pub alternatives: Vec<crate::decisions::context::ObjectSelectionAlternative>,
    /// The source of the effect.
    pub source: ObjectId,
    pub cost_payment: Option<crate::decisions::context::CostPaymentIdentity>,
    /// Description shown to the player.
    pub description: String,
    /// Objects that can be chosen.
    pub candidates: Vec<ObjectId>,
    /// Minimum number of objects to choose.
    pub min: usize,
    /// Maximum number of objects to choose (None = unlimited).
    pub max: Option<usize>,
    /// Optional aggregate characteristic bound for the complete selection.
    pub aggregate_constraint: Option<crate::effect::ChoiceAggregateConstraint>,
    pub relation_filter: Option<crate::filter::ObjectFilter>,
    /// Whether the chooser may submit fewer than `min`.
    pub allow_partial_completion: bool,
    /// Whether the decision must be offered even when one required candidate exists.
    pub require_explicit_choice: bool,
    /// Send a mandatory whole-hand reveal through the normal owner proof protocol.
    pub automatic_public_reveal: bool,
    /// See `SelectObjectsContext::private_gate`.
    pub private_gate: Option<crate::decisions::context::PrivateRevealGate>,
    /// Whether hidden candidate identities should be opened while the decision is active.
    pub hidden_card_visibility: DecisionHiddenCardVisibility,
    /// How the *chosen* candidates are revealed, independent of
    /// `hidden_card_visibility` (which opens every candidate while the
    /// decision is active). `Public` makes peer front ends open the chosen
    /// hidden cards publicly before the answer is replayed, without showing
    /// the candidates that were not chosen.
    pub selection_reveal_policy: Option<SelectionRevealPolicy>,
}

impl ChooseObjectsSpec {
    /// Create a new ChooseObjectsSpec.
    pub fn new(
        source: ObjectId,
        description: impl Into<String>,
        candidates: Vec<ObjectId>,
        min: usize,
        max: Option<usize>,
    ) -> Self {
        Self {
            ballot: None,
            source,
            cost_payment: None,
            alternatives: Vec::new(),
            search_pool: None,
            description: description.into(),
            candidates,
            min,
            max,
            aggregate_constraint: None,
            relation_filter: None,
            allow_partial_completion: false,
            require_explicit_choice: false,
            automatic_public_reveal: false,
            private_gate: None,
            hidden_card_visibility: DecisionHiddenCardVisibility::None,
            selection_reveal_policy: None,
        }
    }

    /// Reveal only the chosen candidates with `policy` (see
    /// `selection_reveal_policy`).
    pub fn with_selection_reveal_policy(mut self, policy: SelectionRevealPolicy) -> Self {
        self.selection_reveal_policy = Some(policy);
        self
    }

    pub fn with_cost_payment(mut self, source: ObjectId, payer: PlayerId) -> Self {
        self.cost_payment = Some(crate::decisions::context::CostPaymentIdentity { source, payer });
        self
    }

    pub fn allow_partial_completion(mut self) -> Self {
        self.allow_partial_completion = true;
        self
    }

    pub fn require_explicit_choice(mut self) -> Self {
        self.require_explicit_choice = true;
        self
    }

    pub fn with_relation_filter(mut self, filter: crate::filter::ObjectFilter) -> Self {
        self.relation_filter = Some(filter);
        self
    }

    pub fn with_aggregate_constraint(
        mut self,
        constraint: crate::effect::ChoiceAggregateConstraint,
    ) -> Self {
        self.aggregate_constraint = Some(constraint);
        self
    }

    pub fn with_hidden_card_visibility(mut self, visibility: DecisionHiddenCardVisibility) -> Self {
        self.hidden_card_visibility = visibility;
        self
    }
}

impl DecisionSpec for ChooseObjectsSpec {
    type Response = Vec<ObjectId>;

    fn description(&self) -> String {
        self.description.clone()
    }

    fn primitive(&self) -> DecisionPrimitive {
        DecisionPrimitive::SelectObjects {
            min: self.min,
            max: self.max,
        }
    }

    fn default_response(&self, _strategy: FallbackStrategy) -> Vec<ObjectId> {
        if self.min == 0 {
            return Vec::new();
        }
        self.candidates.iter().copied().take(self.min).collect()
    }

    fn build_context(
        &self,
        player: PlayerId,
        _source: Option<ObjectId>,
        game: &GameState,
    ) -> DecisionContext {
        let candidates: Vec<SelectableObject> = self
            .candidates
            .iter()
            .map(|&id| {
                let name = game
                    .object(id)
                    .map(|o| o.name.to_string())
                    .unwrap_or_else(|| "Unknown".to_string());
                SelectableObject::new(id, name)
            })
            .collect();

        let mut ctx = SelectObjectsContext::new(
            player,
            Some(self.source),
            self.description.clone(),
            candidates,
            self.min,
            self.max,
        );
        ctx.ballot = self.ballot.clone();
        ctx.cost_payment = self.cost_payment;
        ctx.alternatives = self.alternatives.clone();
        let ctx = if let Some(constraint) = self.aggregate_constraint.clone() {
            ctx.with_aggregate_constraint(constraint)
        } else {
            ctx
        };
        let ctx = if let Some(filter) = self.relation_filter.clone() { ctx.with_relation_filter(filter) } else { ctx };
        let ctx = if self.allow_partial_completion {
            ctx.allow_partial_completion()
        } else {
            ctx
        };
        let ctx = if self.require_explicit_choice {
            ctx.require_explicit_choice()
        } else {
            ctx
        };
        let ctx = ctx.with_reveal_policy(
            self.selection_reveal_policy
                .unwrap_or_else(|| SelectionRevealPolicy::from(self.hidden_card_visibility)),
        );
        let ctx = ctx.with_hidden_card_view(
            self.search_pool.as_ref().unwrap_or(&self.candidates).clone(),
            self.hidden_card_visibility,
            self.description.clone(),
        );

        let mut ctx = ctx;
        ctx.private_search = self.search_pool.is_some();
        ctx.automatic_public_reveal = self.automatic_public_reveal;
        ctx.private_gate = self.private_gate;
        DecisionContext::SelectObjects(ctx)
    }
}

// ============================================================================
// DiscardSpec - Choose card(s) to discard
// ============================================================================

/// Specification for choosing a card to discard from hand.
#[derive(Debug, Clone)]
pub struct DiscardSpec {
    /// The source of the effect.
    pub source: ObjectId,
    /// Description of what to discard.
    pub description: String,
    /// Cards that can be discarded.
    pub candidates: Vec<ObjectId>,
    /// Whether this is optional (can choose to not discard).
    pub optional: bool,
}

impl DiscardSpec {
    /// Create a mandatory discard spec.
    pub fn new(
        source: ObjectId,
        description: impl Into<String>,
        candidates: Vec<ObjectId>,
    ) -> Self {
        Self {
            source,
            description: description.into(),
            candidates,
            optional: false,
        }
    }

    /// Create an optional discard spec.
    pub fn optional(
        source: ObjectId,
        description: impl Into<String>,
        candidates: Vec<ObjectId>,
    ) -> Self {
        Self {
            source,
            description: description.into(),
            candidates,
            optional: true,
        }
    }
}

impl DecisionSpec for DiscardSpec {
    type Response = Option<ObjectId>;

    fn description(&self) -> String {
        if self.optional {
            format!("You may {}", self.description)
        } else {
            self.description.clone()
        }
    }

    fn primitive(&self) -> DecisionPrimitive {
        DecisionPrimitive::SelectObjects {
            min: if self.optional { 0 } else { 1 },
            max: Some(1),
        }
    }

    fn default_response(&self, strategy: FallbackStrategy) -> Option<ObjectId> {
        if self.optional {
            match strategy {
                FallbackStrategy::Accept => self.candidates.first().copied(),
                _ => None,
            }
        } else {
            self.candidates.first().copied()
        }
    }

    fn build_context(
        &self,
        player: PlayerId,
        _source: Option<ObjectId>,
        game: &GameState,
    ) -> DecisionContext {
        let candidates: Vec<SelectableObject> = self
            .candidates
            .iter()
            .map(|&id| {
                let name = game
                    .object(id)
                    .map(|o| o.name.to_string())
                    .unwrap_or_else(|| "Unknown".to_string());
                SelectableObject::new(id, name)
            })
            .collect();

        let description = if self.optional {
            format!("You may {}", self.description)
        } else {
            self.description.clone()
        };

        DecisionContext::SelectObjects(
            SelectObjectsContext::new(
                player,
                Some(self.source),
                description,
                candidates,
                if self.optional { 0 } else { 1 },
                Some(1),
            )
            .with_reveal_policy(SelectionRevealPolicy::Public),
        )
    }
}

// ============================================================================
// ExileSpec - Choose card(s) to exile from hand
// ============================================================================

/// Specification for choosing a card to exile from hand.
/// Used for costs like Force of Will's alternative cost.
#[derive(Debug, Clone)]
pub struct ExileSpec {
    /// The source of the effect.
    pub source: ObjectId,
    /// Description of what to exile.
    pub description: String,
    /// Cards that can be exiled.
    pub candidates: Vec<ObjectId>,
}

impl ExileSpec {
    /// Create a new ExileSpec.
    pub fn new(
        source: ObjectId,
        description: impl Into<String>,
        candidates: Vec<ObjectId>,
    ) -> Self {
        Self {
            source,
            description: description.into(),
            candidates,
        }
    }
}

impl DecisionSpec for ExileSpec {
    type Response = ObjectId;

    fn description(&self) -> String {
        self.description.clone()
    }

    fn primitive(&self) -> DecisionPrimitive {
        DecisionPrimitive::SelectObjects {
            min: 1,
            max: Some(1),
        }
    }

    fn default_response(&self, _strategy: FallbackStrategy) -> ObjectId {
        self.candidates
            .first()
            .copied()
            .expect("ExileSpec requires at least one candidate")
    }

    fn build_context(
        &self,
        player: PlayerId,
        _source: Option<ObjectId>,
        game: &GameState,
    ) -> DecisionContext {
        let candidates: Vec<SelectableObject> = self
            .candidates
            .iter()
            .map(|&id| {
                let name = game
                    .object(id)
                    .map(|o| o.name.to_string())
                    .unwrap_or_else(|| "Unknown".to_string());
                SelectableObject::new(id, name)
            })
            .collect();

        DecisionContext::SelectObjects(
            SelectObjectsContext::new(
                player,
                Some(self.source),
                self.description.clone(),
                candidates,
                1,
                Some(1),
            )
            .with_reveal_policy(SelectionRevealPolicy::Public),
        )
    }
}

// ============================================================================
// SearchSpec - Choose card(s) from library search
// ============================================================================

/// Specification for choosing a card from a library search.
#[derive(Debug, Clone)]
pub struct SearchSpec {
    /// The source of the effect.
    pub source: ObjectId,
    /// Cards matching the search criteria.
    pub matching_cards: Vec<ObjectId>,
    pub prompt: Option<String>,
    /// Cards actually inspected during this search, including nonmatches.
    pub viewed_cards: Option<Vec<ObjectId>>,
    /// Whether the search is revealed to all players.
    pub reveal: bool,
    /// Whether the player can "fail to find" (choose nothing).
    pub may_fail_to_find: bool,
    /// Whether hidden candidate identities should be opened while the search is active.
    pub hidden_card_visibility: DecisionHiddenCardVisibility,
}

impl SearchSpec {
    pub fn with_viewed_cards(mut self, cards: Vec<ObjectId>) -> Self {
        self.viewed_cards = Some(cards);
        self
    }

    /// Create a new SearchSpec.
    pub fn new(source: ObjectId, matching_cards: Vec<ObjectId>, reveal: bool) -> Self {
        Self {
            source,
            matching_cards,
            prompt: None,
            viewed_cards: None,
            reveal,
            may_fail_to_find: true, // Most searches can fail to find
            hidden_card_visibility: DecisionHiddenCardVisibility::PrivateToDecisionPlayer,
        }
    }

    /// Create a mandatory search (must find a card if possible).
    pub fn mandatory(source: ObjectId, matching_cards: Vec<ObjectId>, reveal: bool) -> Self {
        Self {
            source,
            matching_cards,
            prompt: None,
            viewed_cards: None,
            reveal,
            may_fail_to_find: false,
            hidden_card_visibility: DecisionHiddenCardVisibility::PrivateToDecisionPlayer,
        }
    }

    pub fn with_hidden_card_visibility(mut self, visibility: DecisionHiddenCardVisibility) -> Self {
        self.hidden_card_visibility = visibility;
        self
    }
}

impl DecisionSpec for SearchSpec {
    type Response = Option<ObjectId>;

    fn description(&self) -> String {
        if let Some(prompt) = &self.prompt {
            return prompt.clone();
        }
        if self.reveal {
            "Search library (revealed)".to_string()
        } else {
            "Search library".to_string()
        }
    }

    fn primitive(&self) -> DecisionPrimitive {
        DecisionPrimitive::SelectObjects {
            min: if self.may_fail_to_find { 0 } else { 1 },
            max: Some(1),
        }
    }

    fn default_response(&self, strategy: FallbackStrategy) -> Option<ObjectId> {
        match strategy {
            FallbackStrategy::Decline if self.may_fail_to_find => None,
            _ => self.matching_cards.first().copied(),
        }
    }

    fn build_context(
        &self,
        player: PlayerId,
        _source: Option<ObjectId>,
        game: &GameState,
    ) -> DecisionContext {
        let candidates: Vec<SelectableObject> = self
            .matching_cards
            .iter()
            .map(|&id| {
                let name = game
                    .object(id)
                    .map(|o| o.name.to_string())
                    .unwrap_or_else(|| "Unknown".to_string());
                SelectableObject::new(id, name)
            })
            .collect();

        let description = self.description();

        let mut ctx = SelectObjectsContext::new(
            player,
            Some(self.source),
            description,
            candidates,
            if self.may_fail_to_find { 0 } else { 1 },
            Some(1),
        );
        ctx.private_search = self.viewed_cards.is_some();
        let ctx = if self.may_fail_to_find {
            ctx.allow_partial_completion()
        } else {
            ctx
        };
        let ctx = ctx.with_reveal_policy(if self.reveal {
            SelectionRevealPolicy::Public
        } else {
            SelectionRevealPolicy::from(self.hidden_card_visibility)
        });
        let ctx = ctx.with_hidden_card_view(
            self.viewed_cards.as_ref().unwrap_or(&self.matching_cards).clone(),
            self.hidden_card_visibility,
            "Search library",
        );

        DecisionContext::SelectObjects(ctx)
    }
}

// ============================================================================
// DiscardToHandSizeSpec - Discard down to maximum hand size
// ============================================================================

/// Specification for discarding cards to reach maximum hand size.
#[derive(Debug, Clone)]
pub struct DiscardToHandSizeSpec {
    /// Number of cards that must be discarded.
    pub count: usize,
    /// Cards in hand that can be discarded.
    pub hand: Vec<ObjectId>,
}

impl DiscardToHandSizeSpec {
    /// Create a new DiscardToHandSizeSpec.
    pub fn new(count: usize, hand: Vec<ObjectId>) -> Self {
        Self { count, hand }
    }
}

impl DecisionSpec for DiscardToHandSizeSpec {
    type Response = Vec<ObjectId>;

    fn description(&self) -> String {
        format!("Discard {} card(s) to reach maximum hand size", self.count)
    }

    fn primitive(&self) -> DecisionPrimitive {
        DecisionPrimitive::SelectObjects {
            min: self.count,
            max: Some(self.count),
        }
    }

    fn default_response(&self, _strategy: FallbackStrategy) -> Vec<ObjectId> {
        // Default: discard the last N cards in hand
        self.hand.iter().rev().take(self.count).copied().collect()
    }

    fn build_context(
        &self,
        player: PlayerId,
        _source: Option<ObjectId>,
        game: &GameState,
    ) -> DecisionContext {
        let candidates: Vec<SelectableObject> = self
            .hand
            .iter()
            .map(|&id| {
                let name = game
                    .object(id)
                    .map(|o| o.name.to_string())
                    .unwrap_or_else(|| "Unknown".to_string());
                SelectableObject::new(id, name)
            })
            .collect();

        DecisionContext::SelectObjects(
            SelectObjectsContext::new(
                player,
                None,
                format!("Discard {} card(s) to reach maximum hand size", self.count),
                candidates,
                self.count,
                Some(self.count),
            )
            .with_reveal_policy(SelectionRevealPolicy::Public),
        )
    }
}

// ============================================================================
// LegendRuleSpec - Choose which legend to keep
// ============================================================================

/// Specification for legend rule - choose which legendary permanent to keep.
#[derive(Debug, Clone)]
pub struct LegendRuleSpec {
    /// Name of the legendary permanent.
    pub name: String,
    /// The legendary permanents with this name.
    pub legends: Vec<ObjectId>,
}

impl LegendRuleSpec {
    /// Create a new LegendRuleSpec.
    pub fn new(name: impl Into<String>, legends: Vec<ObjectId>) -> Self {
        Self {
            name: name.into(),
            legends,
        }
    }
}

impl DecisionSpec for LegendRuleSpec {
    type Response = ObjectId;

    fn description(&self) -> String {
        format!("Choose which {} to keep (legend rule)", self.name)
    }

    fn primitive(&self) -> DecisionPrimitive {
        DecisionPrimitive::SelectObjects {
            min: 1,
            max: Some(1),
        }
    }

    fn default_response(&self, _strategy: FallbackStrategy) -> ObjectId {
        // Default: keep the first one (usually the one that was already on the battlefield)
        self.legends
            .first()
            .copied()
            .expect("LegendRuleSpec requires at least two legends")
    }

    fn build_context(
        &self,
        player: PlayerId,
        _source: Option<ObjectId>,
        game: &GameState,
    ) -> DecisionContext {
        let candidates: Vec<SelectableObject> = self
            .legends
            .iter()
            .map(|&id| {
                let name = game
                    .object(id)
                    .map(|o| o.name.to_string())
                    .unwrap_or_else(|| self.name.to_string());
                SelectableObject::new(id, name)
            })
            .collect();

        DecisionContext::SelectObjects(SelectObjectsContext::new(
            player,
            None,
            format!("Choose which {} to keep (legend rule)", self.name),
            candidates,
            1,
            Some(1),
        ))
    }
}

// ============================================================================
// ProliferateSpec - Choose permanents and players to proliferate
// ============================================================================

/// Specification for proliferate - choose any number of permanents and players with counters.
#[derive(Debug, Clone)]
pub struct ProliferateSpec {
    pub context_text: Option<String>,
    /// The source of the effect.
    pub source: ObjectId,
    /// Permanents with counters that can be proliferated.
    pub eligible_permanents: Vec<ObjectId>,
    /// Players with counters that can be proliferated.
    pub eligible_players: Vec<PlayerId>,
}

impl ProliferateSpec {
    pub fn with_context_text(mut self, text: Option<String>) -> Self {
        self.context_text = text;
        self
    }

    /// Create a new ProliferateSpec.
    pub fn new(
        source: ObjectId,
        eligible_permanents: Vec<ObjectId>,
        eligible_players: Vec<PlayerId>,
    ) -> Self {
        Self {
            context_text: None,
            source,
            eligible_permanents,
            eligible_players,
        }
    }
}

/// Response for proliferate: selected permanents and players.
#[derive(Debug, Clone, Default)]
pub struct ProliferateResponse {
    pub permanents: Vec<ObjectId>,
    pub players: Vec<PlayerId>,
}

impl DecisionSpec for ProliferateSpec {
    type Response = ProliferateResponse;

    fn description(&self) -> String {
        self.context_text.clone().unwrap_or_else(|| "Choose permanents and players to proliferate".to_string())
    }

    fn primitive(&self) -> DecisionPrimitive {
        DecisionPrimitive::SelectMixed
    }

    fn default_response(&self, strategy: FallbackStrategy) -> ProliferateResponse {
        match strategy {
            FallbackStrategy::Maximum => ProliferateResponse {
                permanents: self.eligible_permanents.clone(),
                players: self.eligible_players.clone(),
            },
            _ => ProliferateResponse::default(),
        }
    }

    fn build_context(
        &self,
        player: PlayerId,
        _source: Option<ObjectId>,
        game: &GameState,
    ) -> DecisionContext {
        let eligible_permanents: Vec<(ObjectId, String)> = self
            .eligible_permanents
            .iter()
            .map(|&id| {
                let name = game
                    .object(id)
                    .map(|o| o.name.to_string())
                    .unwrap_or_else(|| "Unknown".to_string());
                (id, name)
            })
            .collect();

        let eligible_players: Vec<(PlayerId, String)> = self
            .eligible_players
            .iter()
            .map(|&id| {
                let name = game
                    .player(id)
                    .map(|p| p.name.to_string())
                    .unwrap_or_else(|| "Unknown".to_string());
                (id, name)
            })
            .collect();

        let mut context = ProliferateContext::new(
            player,
            Some(self.source),
            eligible_permanents,
            eligible_players,
        );
        context.context_text = self.context_text.clone();
        DecisionContext::Proliferate(context)
    }
}

// ============================================================================
// MayChooseCardSpec - Optional card selection from hand
// ============================================================================

/// Specification for optionally choosing a card from hand.
/// Used for effects like Chrome Mox's imprint.
#[derive(Debug, Clone)]
pub struct MayChooseCardSpec {
    /// The source of the effect.
    pub source: ObjectId,
    /// Description of what kind of card can be chosen.
    pub description: String,
    /// Cards that can be chosen.
    pub candidates: Vec<ObjectId>,
}

impl MayChooseCardSpec {
    /// Create a new MayChooseCardSpec.
    pub fn new(
        source: ObjectId,
        description: impl Into<String>,
        candidates: Vec<ObjectId>,
    ) -> Self {
        Self {
            source,
            description: description.into(),
            candidates,
        }
    }
}

impl DecisionSpec for MayChooseCardSpec {
    type Response = Option<ObjectId>;

    fn description(&self) -> String {
        format!("You may {}", self.description)
    }

    fn primitive(&self) -> DecisionPrimitive {
        DecisionPrimitive::SelectObjects {
            min: 0,
            max: Some(1),
        }
    }

    fn default_response(&self, strategy: FallbackStrategy) -> Option<ObjectId> {
        match strategy {
            FallbackStrategy::Accept => self.candidates.first().copied(),
            _ => None,
        }
    }

    fn build_context(
        &self,
        player: PlayerId,
        _source: Option<ObjectId>,
        game: &GameState,
    ) -> DecisionContext {
        let candidates: Vec<SelectableObject> = self
            .candidates
            .iter()
            .map(|&id| {
                let name = game
                    .object(id)
                    .map(|o| o.name.to_string())
                    .unwrap_or_else(|| "Unknown".to_string());
                SelectableObject::new(id, name)
            })
            .collect();

        DecisionContext::SelectObjects(SelectObjectsContext::new(
            player,
            Some(self.source),
            format!("You may {}", self.description),
            candidates,
            0,
            Some(1),
        ))
    }
}

// ============================================================================
// TargetsSpec - Choose targets for a spell or ability
// ============================================================================

/// A targeting requirement.
#[derive(Debug, Clone)]
pub struct TargetRequirement {
    /// Description of what's being targeted.
    pub description: String,
    /// Legal targets that match this specification.
    pub legal_targets: Vec<crate::game_state::Target>,
    /// Legal target groups for constraints that apply to the selected set.
    /// If empty, any combination of legal targets is allowed.
    pub legal_target_sets: Vec<Vec<crate::game_state::Target>>,
    /// Resolved restriction on the selected target set as a whole.
    pub aggregate_constraint: Option<crate::targeting::ResolvedTargetAggregateConstraint>,
    /// Minimum number of targets to choose.
    pub min_targets: usize,
    /// Maximum number of targets to choose (None = unlimited).
    pub max_targets: Option<usize>,
    /// Shared optional extra-target budget; original maximum is max minus this allowance.
    pub additional_target_budget: usize,
}

impl TargetRequirement {
    /// Create a requirement for exactly one target.
    pub fn single(
        description: impl Into<String>,
        legal_targets: Vec<crate::game_state::Target>,
    ) -> Self {
        Self {
            description: description.into(),
            legal_targets,
            legal_target_sets: Vec::new(),
            aggregate_constraint: None,
            min_targets: 1,
            max_targets: Some(1),
            additional_target_budget: 0,
        }
    }

    /// Create a requirement for any number of targets.
    pub fn any_number(
        description: impl Into<String>,
        legal_targets: Vec<crate::game_state::Target>,
    ) -> Self {
        Self {
            description: description.into(),
            legal_targets,
            legal_target_sets: Vec::new(),
            aggregate_constraint: None,
            min_targets: 0,
            max_targets: None,
            additional_target_budget: 0,
        }
    }
}

fn runtime_requirements(
    requirements: &[TargetRequirement],
) -> Vec<crate::decisions::context::TargetRequirementContext> {
    requirements
        .iter()
        .map(|req| crate::decisions::context::TargetRequirementContext {
            description: req.description.clone(),
            legal_targets: req.legal_targets.clone(),
            legal_target_sets: req.legal_target_sets.clone(),
            aggregate_constraint: req.aggregate_constraint.clone(),
            min_targets: req.min_targets,
            max_targets: req.max_targets,
            additional_target_budget: req.additional_target_budget,
            distinct_player_group: None,
            shared_player_group: None,
        })
        .collect()
}

/// Specification for choosing targets for a spell or ability.
#[derive(Debug, Clone)]
pub struct TargetsSpec {
    /// The source spell or ability.
    pub source: ObjectId,
    /// Description of what is being targeted.
    pub context: String,
    /// The targeting requirements.
    pub requirements: Vec<TargetRequirement>,
}

impl TargetsSpec {
    /// Create a new TargetsSpec.
    pub fn new(
        source: ObjectId,
        context: impl Into<String>,
        requirements: Vec<TargetRequirement>,
    ) -> Self {
        Self {
            source,
            context: context.into(),
            requirements,
        }
    }
}

impl DecisionSpec for TargetsSpec {
    type Response = Vec<crate::game_state::Target>;

    fn description(&self) -> String {
        format!("Choose targets for {}", self.context)
    }

    fn primitive(&self) -> DecisionPrimitive {
        // Calculate total min/max from all requirements
        let min: usize = self.requirements.iter().map(|r| r.min_targets).sum();
        let max: Option<usize> = {
            let maxes: Vec<_> = self
                .requirements
                .iter()
                .filter_map(|r| r.max_targets.map(|max|max.saturating_sub(r.additional_target_budget)))
                .collect();
            if maxes.len() == self.requirements.len() {
                Some(maxes.iter().sum::<usize>().saturating_add(self.requirements.iter().map(|r|r.additional_target_budget).max().unwrap_or(0)))
            } else {
                None // At least one requirement has unlimited targets
            }
        };

        DecisionPrimitive::SelectObjects { min, max }
    }

    fn default_response(&self, _strategy: FallbackStrategy) -> Vec<crate::game_state::Target> {
        let requirements = runtime_requirements(&self.requirements);
        normalize_targets_for_requirements(&requirements, Vec::new()).unwrap_or_default()
    }

    fn build_context(
        &self,
        player: PlayerId,
        _source: Option<ObjectId>,
        game: &GameState,
    ) -> DecisionContext {
        // Flatten all legal targets from all requirements into a single list
        // Note: This simplification works for most cases, but complex multi-requirement
        // targeting might need a more sophisticated approach
        let mut candidates: Vec<SelectableObject> = Vec::new();

        for req in &self.requirements {
            for target in &req.legal_targets {
                let (id, name) = match target {
                    crate::game_state::Target::Object(id) => {
                        let name = game
                            .object(*id)
                            .map(|o| o.name.to_string())
                            .unwrap_or_else(|| "Unknown".to_string());
                        (*id, name)
                    }
                    crate::game_state::Target::Player(pid) => {
                        let name = game
                            .player(*pid)
                            .map(|p| p.name.to_string())
                            .unwrap_or_else(|| "Unknown player".to_string());
                        // Use a synthetic ObjectId for players in the selection context
                        // This is a workaround since SelectObjectsContext uses ObjectId
                        (ObjectId::from_raw(pid.index() as u64 + 0x8000_0000), name)
                    }
                };
                // Avoid duplicates
                if !candidates.iter().any(|c| c.id == id) {
                    candidates.push(SelectableObject::new(id, name));
                }
            }
        }

        let min: usize = self.requirements.iter().map(|r| r.min_targets).sum();
        let max: Option<usize> = {
            let maxes: Vec<_> = self
                .requirements
                .iter()
                .filter_map(|r| r.max_targets.map(|max|max.saturating_sub(r.additional_target_budget)))
                .collect();
            if maxes.len() == self.requirements.len() {
                Some(maxes.iter().sum::<usize>().saturating_add(self.requirements.iter().map(|r|r.additional_target_budget).max().unwrap_or(0)))
            } else {
                None
            }
        };

        DecisionContext::SelectObjects(SelectObjectsContext::new(
            player,
            Some(self.source),
            format!("Choose targets for {}", self.context),
            candidates,
            min,
            max,
        ))
    }
}

// ============================================================================
// Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decision::FallbackStrategy;
    use crate::game_state::Target;

    #[test]
    fn test_sacrifice_spec() {
        let source = ObjectId::from_raw(1);
        let candidates = vec![ObjectId::from_raw(2), ObjectId::from_raw(3)];
        let spec = SacrificeSpec::new(source, "a creature", candidates.clone());

        assert!(spec.description().contains("sacrifice"));
        assert!(matches!(
            spec.primitive(),
            DecisionPrimitive::SelectObjects {
                min: 1,
                max: Some(1)
            }
        ));
        assert_eq!(
            spec.default_response(FallbackStrategy::FirstOption),
            candidates[0]
        );
    }

    #[test]
    fn test_discard_spec_optional() {
        let source = ObjectId::from_raw(1);
        let candidates = vec![ObjectId::from_raw(2)];
        let spec = DiscardSpec::optional(source, "discard a card", candidates);

        assert!(spec.description().contains("may"));
        assert!(matches!(
            spec.primitive(),
            DecisionPrimitive::SelectObjects {
                min: 0,
                max: Some(1)
            }
        ));
        assert!(spec.default_response(FallbackStrategy::Decline).is_none());
    }

    #[test]
    fn test_search_spec() {
        let source = ObjectId::from_raw(1);
        let cards = vec![ObjectId::from_raw(2)];
        let spec = SearchSpec::new(source, cards.clone(), true);

        assert!(spec.description().contains("revealed"));
        assert!(spec.default_response(FallbackStrategy::Decline).is_none());
        assert_eq!(
            spec.default_response(FallbackStrategy::FirstOption),
            Some(cards[0])
        );
    }

    #[test]
    fn test_discard_to_hand_size_spec() {
        let hand = vec![
            ObjectId::from_raw(1),
            ObjectId::from_raw(2),
            ObjectId::from_raw(3),
        ];
        let spec = DiscardToHandSizeSpec::new(2, hand);

        let response = spec.default_response(FallbackStrategy::FirstOption);
        assert_eq!(response.len(), 2);
    }

    #[test]
    fn test_proliferate_spec() {
        let source = ObjectId::from_raw(1);
        let perms = vec![ObjectId::from_raw(2)];
        let players = vec![PlayerId::from_index(0)];
        let spec = ProliferateSpec::new(source, perms.clone(), players.clone());

        let max_response = spec.default_response(FallbackStrategy::Maximum);
        assert_eq!(max_response.permanents, perms);
        assert_eq!(max_response.players, players);
    }

    #[test]
    fn test_targets_spec_default_response_supports_multi_target_requirement() {
        let first = Target::Object(ObjectId::from_raw(2));
        let second = Target::Object(ObjectId::from_raw(3));
        let spec = TargetsSpec::new(
            ObjectId::from_raw(1),
            "test spell",
            vec![TargetRequirement {
                description: "two targets".to_string(),
                legal_targets: vec![first, second],
                legal_target_sets: Vec::new(),
                aggregate_constraint: None,
                min_targets: 2,
                max_targets: Some(2),
                additional_target_budget: 0,
            }],
        );

        assert_eq!(
            spec.default_response(FallbackStrategy::FirstOption),
            vec![first, second]
        );
    }
}
