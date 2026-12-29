//! Decision context structs for the new DecisionMaker trait methods.
//!
//! Each context struct contains all information needed by a DecisionMaker
//! to render and process a specific type of decision.

use crate::color::Color;
use crate::combat_state::AttackTarget;
use crate::game_state::Target;
use crate::ids::{ObjectId, PlayerId};
use crate::object::CounterType;
use crate::runtime_display::effect_sentences::looks_like_compiled_structure;
use crate::runtime_display::unprocessed_compiled_lines;
use crate::zone::Zone;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChoiceStep {
    /// One-based position among the player prompts in this sequence.
    pub current: usize,
    pub total: usize,
    pub text: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DecisionUiHints {
    pub choice_step: Option<ChoiceStep>,
    pub context_text: Option<String>,
    pub consequence_text: Option<String>,
    pub hidden_card_views: Vec<DecisionHiddenCardView>,
    /// Set on the two prompts of a batched Verified-mode library consultation
    /// ("reveal cards until ..."). See `effects::verified_consult`.
    pub verified_consult: Option<VerifiedConsultHint>,
}

/// Which step of a batched Verified-mode consultation a prompt is.
///
/// The hint is presentation and client policy only. `suggested_count` is
/// computed from the deciding engine's own knowledge, so it differs between
/// peers; the engine never trusts it and validates every answer itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerifiedConsultHint {
    /// "Look through your library privately?" (yes/no). `cards` is how many
    /// unseen library cards the owner would look at.
    PeekOffer { cards: usize },
    /// Reveal the next run of consulted cards from the top (select objects).
    /// Choosing the first `suggested_count` candidates never reveals a card
    /// past the stopping point given what this engine knows.
    RevealPrefix { suggested_count: usize, peeked: bool },
}

impl DecisionUiHints {
    pub fn with_hidden_card_view(
        mut self,
        object_ids: Vec<ObjectId>,
        visibility: DecisionHiddenCardVisibility,
        description: impl Into<String>,
    ) -> Self {
        if visibility != DecisionHiddenCardVisibility::None && !object_ids.is_empty() {
            self.hidden_card_views.push(DecisionHiddenCardView {
                object_ids,
                visibility,
                description: description.into(),
            });
        }
        self
    }
}

/// Visibility policy for hidden cards that are shown as part of a decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecisionHiddenCardVisibility {
    /// Do not expose hidden identities.
    None,
    /// Open the cards privately to the player making the decision. CR 722.4
    /// also shares in-game information with that player's current controller.
    PrivateToDecisionPlayer,
    /// Open the cards to all players.
    Public,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionIdentity {
    /// Submit and validate the current rules object ID exactly as rendered.
    ObjectId,
    /// Submit a stable card identity and remap it to the current local object ID.
    StableId,
    /// Submit hidden-card commitment metadata and remap it to the current local object ID.
    HiddenReference,
}

impl SelectionIdentity {
    pub fn as_str(self) -> &'static str {
        match self {
            SelectionIdentity::ObjectId => "object_id",
            SelectionIdentity::StableId => "stable_id",
            SelectionIdentity::HiddenReference => "hidden_reference",
        }
    }
}

/// Why an optional owner reveal of private hand cards is asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrivateRevealGate {
    /// "You may reveal the first card you drew this turn" (Miracle).
    Miracle,
    /// A hand card with a casting permission for an event.
    HandEventCast,
}

impl PrivateRevealGate {
    pub fn name(self) -> &'static str {
        match self {
            Self::Miracle => "miracle",
            Self::HandEventCast => "hand_event_cast",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SelectionRevealPolicy {
    None,
    PrivateToDecisionPlayer,
    Public,
}

impl SelectionRevealPolicy {
    pub fn as_str(self) -> &'static str {
        match self {
            SelectionRevealPolicy::None => "none",
            SelectionRevealPolicy::PrivateToDecisionPlayer => "private_to_decision_player",
            SelectionRevealPolicy::Public => "public",
        }
    }
}

impl From<DecisionHiddenCardVisibility> for SelectionRevealPolicy {
    fn from(visibility: DecisionHiddenCardVisibility) -> Self {
        match visibility {
            DecisionHiddenCardVisibility::None => SelectionRevealPolicy::None,
            DecisionHiddenCardVisibility::PrivateToDecisionPlayer => {
                SelectionRevealPolicy::PrivateToDecisionPlayer
            }
            DecisionHiddenCardVisibility::Public => SelectionRevealPolicy::Public,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecisionHiddenCardView {
    pub object_ids: Vec<ObjectId>,
    pub visibility: DecisionHiddenCardVisibility,
    pub description: String,
}

// ============================================================================
// Mana Payment Context
// ============================================================================

/// An authoritative proposal for paying a complete mana cost.
///
/// Unlike a generic option prompt, this exposes the whole transaction to UI
/// clients while retaining every executable step in engine-owned data.
#[derive(Debug, Clone)]
pub struct ManaPaymentContext {
    pub player: PlayerId,
    pub source: ObjectId,
    pub subject: String,
    pub request: crate::mana_payment::ManaPaymentRequest,
    pub plan: crate::mana_payment::ManaPaymentPlan,
    pub ui_hints: DecisionUiHints,
}

impl ManaPaymentContext {
    pub fn new(
        player: PlayerId,
        source: ObjectId,
        subject: impl Into<String>,
        request: crate::mana_payment::ManaPaymentRequest,
        plan: crate::mana_payment::ManaPaymentPlan,
    ) -> Self {
        Self {
            player,
            source,
            subject: subject.into(),
            request,
            plan,
            ui_hints: DecisionUiHints::default(),
        }
    }
}

// ============================================================================
// Boolean Context
// ============================================================================

/// Context for boolean (yes/no) decisions.
///
/// Used for: may effects, ward payment, miracle trigger, madness trigger,
/// assign damage as unblocked, etc.
#[derive(Debug, Clone)]
pub struct BooleanContext {
    /// Public cards in a two-pile choice. Declining takes the first pile,
    /// accepting takes the second. Face-down choices do not populate this.
    pub revealed_piles: Option<[Vec<ObjectId>; 2]>,
    /// Seat being designated as a friend or foe. Accepting means friend.
    pub friend_candidate: Option<PlayerId>,
    /// The player making the decision.
    pub player: PlayerId,
    /// The source of the effect (optional).
    pub source: Option<ObjectId>,
    /// Description of what the player may do.
    pub description: String,
    /// Whether accepting is legal in this engine's view. A concealed peer may
    /// allow an answer provisionally until its required public opening arrives.
    pub can_accept: bool,
    /// The legality of accepting depends on cards private to the deciding player.
    pub private_acceptance: bool,
    /// Name of the source card (for display).
    pub source_name: Option<String>,
    /// Optional richer UI hints for contextual rendering.
    pub ui_hints: DecisionUiHints,
}

impl BooleanContext {
    /// Create a new BooleanContext.
    pub fn new(player: PlayerId, source: Option<ObjectId>, description: impl Into<String>) -> Self {
        Self {
            revealed_piles: None,
            friend_candidate: None,
            player,
            source,
            description: description.into(),
            can_accept: true,
            private_acceptance: false,
            source_name: None,
            ui_hints: DecisionUiHints::default(),
        }
    }

    /// Set the source name for display.
    pub fn with_source_name(mut self, name: impl Into<String>) -> Self {
        self.source_name = Some(name.into());
        self
    }

    pub fn with_context_text(mut self, text: impl Into<String>) -> Self {
        self.ui_hints.context_text = Some(text.into());
        self
    }

    pub fn with_consequence_text(mut self, text: impl Into<String>) -> Self {
        self.ui_hints.consequence_text = Some(text.into());
        self
    }

    pub fn with_hidden_card_view(
        mut self,
        object_ids: Vec<ObjectId>,
        visibility: DecisionHiddenCardVisibility,
        description: impl Into<String>,
    ) -> Self {
        self.ui_hints = self
            .ui_hints
            .with_hidden_card_view(object_ids, visibility, description);
        self
    }
}

// ============================================================================
// Number Context
// ============================================================================

/// Context for number selection decisions.
///
/// Used for: X value, "choose a number", "up to N" effects, etc.
#[derive(Debug, Clone)]
pub struct NumberContext {
    /// The player making the decision.
    pub player: PlayerId,
    /// The source of the effect.
    pub source: Option<ObjectId>,
    /// Description of what the number represents.
    pub description: String,
    /// Minimum value (inclusive).
    pub min: u32,
    /// Maximum representable response (inclusive).
    pub max: u32,
    /// The authored limit, absent when the rules let a player choose any number.
    pub authored_max: Option<u32>,
    /// Whether this is an X value decision (affects response type).
    pub is_x_value: bool,
    /// Optional richer UI hints for contextual rendering.
    pub ui_hints: DecisionUiHints,
}

impl NumberContext {
    /// Create a new NumberContext.
    pub fn new(
        player: PlayerId,
        source: Option<ObjectId>,
        min: u32,
        max: u32,
        description: impl Into<String>,
    ) -> Self {
        Self {
            player,
            source,
            min,
            max,
            authored_max: Some(max),
            description: description.into(),
            is_x_value: false,
            ui_hints: DecisionUiHints::default(),
        }
    }

    /// Create a NumberContext for an X value decision.
    pub fn x_value(player: PlayerId, source: ObjectId, max: u32) -> Self {
        Self::x_value_with_min(player, source, 0, max)
    }

    /// Create a NumberContext for an X value decision with a nonzero minimum.
    pub fn x_value_with_min(player: PlayerId, source: ObjectId, min: u32, max: u32) -> Self {
        Self {
            player,
            source: Some(source),
            min,
            max,
            authored_max: (max != u32::MAX).then_some(max),
            description: "Choose value for X".to_string(),
            is_x_value: true,
            ui_hints: DecisionUiHints::default(),
        }
    }

    pub fn with_context_text(mut self, text: impl Into<String>) -> Self {
        self.ui_hints.context_text = Some(text.into());
        self
    }

    pub fn with_consequence_text(mut self, text: impl Into<String>) -> Self {
        self.ui_hints.consequence_text = Some(text.into());
        self
    }

    pub fn with_hidden_card_view(
        mut self,
        object_ids: Vec<ObjectId>,
        visibility: DecisionHiddenCardVisibility,
        description: impl Into<String>,
    ) -> Self {
        self.ui_hints = self
            .ui_hints
            .with_hidden_card_view(object_ids, visibility, description);
        self
    }
}

// ============================================================================
// Text Input Context
// ============================================================================

/// Context for free-form text entry decisions.
#[derive(Debug, Clone)]
pub struct TextInputContext {
    /// The player making the decision.
    pub player: PlayerId,
    /// The source of the effect (optional).
    pub source: Option<ObjectId>,
    /// Description of what text should be entered.
    pub description: String,
    /// Optional placeholder text for the UI.
    pub placeholder: Option<String>,
    /// Optional initial value for the UI.
    pub initial_value: Option<String>,
    /// Whether the entered text must correspond to a known card name.
    pub require_known_value: bool,
    /// CR 201.4a. A name can also be limited to revealed cards or exclude earlier choices.
    pub name_filter: Option<Box<(crate::target::ObjectFilter, crate::filter::FilterContext)>>,
    pub allowed_names: Option<Vec<String>>,
    pub excluded_names: Vec<String>,
    /// Optional richer UI hints for contextual rendering.
    pub ui_hints: DecisionUiHints,
}

impl TextInputContext {
    /// Create a new TextInputContext.
    pub fn new(player: PlayerId, source: Option<ObjectId>, description: impl Into<String>) -> Self {
        Self {
            player,
            source,
            description: description.into(),
            placeholder: None,
            initial_value: None,
            require_known_value: false,
            name_filter: None,
            allowed_names: None,
            excluded_names: Vec::new(),
            ui_hints: DecisionUiHints::default(),
        }
    }

    pub fn with_placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.placeholder = Some(placeholder.into());
        self
    }

    pub fn with_initial_value(mut self, value: impl Into<String>) -> Self {
        self.initial_value = Some(value.into());
        self
    }

    pub fn require_known_value(mut self, require_known_value: bool) -> Self {
        self.require_known_value = require_known_value;
        self
    }

    pub fn with_context_text(mut self, text: impl Into<String>) -> Self {
        self.ui_hints.context_text = Some(text.into());
        self
    }

    pub fn with_consequence_text(mut self, text: impl Into<String>) -> Self {
        self.ui_hints.consequence_text = Some(text.into());
        self
    }

    pub fn with_hidden_card_view(
        mut self,
        object_ids: Vec<ObjectId>,
        visibility: DecisionHiddenCardVisibility,
        description: impl Into<String>,
    ) -> Self {
        self.ui_hints = self
            .ui_hints
            .with_hidden_card_view(object_ids, visibility, description);
        self
    }
}

// ============================================================================
// View Cards Context
// ============================================================================

/// Context for viewing cards in a private zone.
///
/// Used for effects like "Look at target player's hand."
#[derive(Debug, Clone)]
pub struct ViewCardsContext {
    /// The player who is viewing the cards.
    pub viewer: PlayerId,
    /// The player whose cards are being viewed.
    pub subject: PlayerId,
    /// The source of the effect (optional).
    pub source: Option<ObjectId>,
    /// The zone being viewed.
    pub zone: Zone,
    /// Description of why the cards are being viewed.
    pub description: String,
    /// Whether the viewed cards are publicly revealed to all players.
    pub public: bool,
    /// Audit the view without presenting it (see `audit_only()`).
    pub audit_only: bool,
}

impl ViewCardsContext {
    /// Create a new ViewCardsContext.
    pub fn new(
        viewer: PlayerId,
        subject: PlayerId,
        source: Option<ObjectId>,
        zone: Zone,
        description: impl Into<String>,
    ) -> Self {
        Self {
            viewer,
            subject,
            source,
            zone,
            description: description.into(),
            public: false,
            audit_only: false,
        }
    }

    /// Record the view for hidden-card audit (so its private openings are
    /// requested and authorized) without presenting a viewed-cards panel.
    pub fn audit_only(mut self) -> Self {
        self.audit_only = true;
        self
    }

    /// Convenience for "look at target player's hand".
    pub fn look_at_hand(viewer: PlayerId, subject: PlayerId, source: Option<ObjectId>) -> Self {
        Self::new(
            viewer,
            subject,
            source,
            Zone::Hand,
            "Look at target player's hand",
        )
    }

    pub fn with_public(mut self, public: bool) -> Self {
        self.public = public;
        self
    }
}

// ============================================================================
// Select Objects Context
// ============================================================================

/// An object that can be selected.
#[derive(Debug, Clone)]
pub struct SelectableObject {
    /// The object ID.
    pub id: ObjectId,
    /// Display name for this object.
    pub name: String,
    /// Whether this object is currently legal to select.
    pub legal: bool,
    /// Optional override for how this candidate is identified across synced peers.
    pub selection_identity: Option<SelectionIdentity>,
    /// Optional override for whether selecting this candidate opens hidden material.
    pub reveal_policy: Option<SelectionRevealPolicy>,
}

impl SelectableObject {
    /// Create a new legal selectable object.
    pub fn new(id: ObjectId, name: impl Into<String>) -> Self {
        Self {
            id,
            name: name.into(),
            legal: true,
            selection_identity: None,
            reveal_policy: None,
        }
    }

    /// Create a selectable object with explicit legality.
    pub fn with_legality(id: ObjectId, name: impl Into<String>, legal: bool) -> Self {
        Self {
            id,
            name: name.into(),
            legal,
            selection_identity: None,
            reveal_policy: None,
        }
    }

    pub fn with_selection_identity(mut self, identity: SelectionIdentity) -> Self {
        self.selection_identity = Some(identity);
        self
    }

    pub fn with_reveal_policy(mut self, policy: SelectionRevealPolicy) -> Self {
        self.reveal_policy = Some(policy);
        self
    }
}

/// Original native payment responsible for a surfaced selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CostPaymentIdentity {
    pub source: ObjectId,
    pub payer: PlayerId,
}

/// Public information at the time a named or object ballot is cast.
/// The chooser may be controlling another player's vote. Secret votes
/// always have an empty history, even on the voter's extra ballots.
#[derive(Debug, Clone)]
pub struct Ballot<T> {
    pub controller: PlayerId,
    pub voter: PlayerId,
    pub prior: Vec<T>,
}

#[derive(Debug, Clone)]
/// Context for sacrifice, discard, search, exile, and other object choices.
pub struct SelectObjectsContext {
    pub ballot: Option<Ballot<ObjectId>>,
    /// Matching choices and their bounds are private while searching a hidden zone.
    pub private_search: bool,
    /// A complete selection must satisfy at least one branch, when present.
    pub alternatives: Vec<ObjectSelectionAlternative>,
    /// The player making the decision.
    pub player: PlayerId,
    /// The source of the effect.
    pub source: Option<ObjectId>,
    /// Exact native payment requesting this selection, including resolution costs.
    pub cost_payment: Option<CostPaymentIdentity>,
    /// Description of what kind of objects to select.
    pub description: String,
    /// Objects that can be selected.
    pub candidates: Vec<SelectableObject>,
    /// Minimum objects to select (0 for optional).
    pub min: usize,
    /// Maximum objects to select (None = unlimited).
    pub max: Option<usize>,
    /// Optional aggregate characteristic bound for the complete selection.
    pub aggregate_constraint: Option<crate::effect::ChoiceAggregateConstraint>,
    /// Selection-only relations; candidate membership still comes from `candidates`.
    pub relation_filter: Option<crate::filter::ObjectFilter>,
    /// Whether the chooser may stop short of `min` after seeing the candidates.
    ///
    /// Used for hidden-zone searches where "fail to find" means the player can
    /// submit any number from 0 to `max`, even if the effect text asks for an
    /// exact count.
    pub allow_partial_completion: bool,
    /// Whether engine auto-selection of a single required object should be skipped.
    pub require_explicit_choice: bool,
    /// A forced whole-hand disclosure whose answer can be sent by the owner client.
    pub automatic_public_reveal: bool,
    /// An optional owner reveal every peer asks whenever the card *might*
    /// qualify (closed decklists). The owner client may answer it unprompted
    /// when it knows no candidate does.
    pub private_gate: Option<PrivateRevealGate>,
    /// Default synced identity strategy for candidates in this decision.
    pub selection_identity: SelectionIdentity,
    /// Default hidden-card opening policy for selected candidates in this decision.
    pub reveal_policy: SelectionRevealPolicy,
    /// Optional richer UI hints for contextual rendering.
    pub ui_hints: DecisionUiHints,
}

#[derive(Debug, Clone)]
pub struct ObjectSelectionAlternative {
    pub description: String,
    pub candidates: Vec<ObjectId>,
    pub min: usize,
    pub max: usize,
}

impl ObjectSelectionAlternative {
    pub fn accepts(&self, selected: &[ObjectId]) -> bool {
        (self.min..=self.max).contains(&selected.len())
            && selected.iter().enumerate().all(|(i, id)|
                self.candidates.contains(id) && !selected[..i].contains(id))
    }
}

impl SelectObjectsContext {
    pub fn default_alternative_selection(&self) -> Option<Vec<ObjectId>> {
        self.alternatives.iter().find_map(|rule| {
            let selected = rule.candidates.iter().copied().filter(|id|
                self.candidates.iter().any(|c| c.id == *id && c.legal))
                .take(rule.min).collect::<Vec<_>>();
            rule.accepts(&selected).then_some(selected)
        })
    }

    pub fn selection_satisfies_alternatives(&self, selected: &[ObjectId]) -> bool {
        self.alternatives.is_empty() || self.alternatives.iter().any(|rule| rule.accepts(selected))
    }

    /// Create a new SelectObjectsContext.
    pub fn new(
        player: PlayerId,
        source: Option<ObjectId>,
        description: impl Into<String>,
        candidates: Vec<SelectableObject>,
        min: usize,
        max: Option<usize>,
    ) -> Self {
        Self {
            ballot: None,
            player,
            source,
            cost_payment: None,
            description: description.into(),
            candidates,
            min,
            max,
            private_search: false,
            aggregate_constraint: None,
            relation_filter: None,
            alternatives: Vec::new(),
            allow_partial_completion: false,
            require_explicit_choice: false,
            automatic_public_reveal: false,
            private_gate: None,
            selection_identity: SelectionIdentity::StableId,
            reveal_policy: SelectionRevealPolicy::None,
            ui_hints: DecisionUiHints::default(),
        }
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

    /// Validate a submitted public group before an external payment layer
    /// commits its disclosure. Availability may consider unknown placeholders;
    /// actual submitted groups require their opened identities and full filter.
    pub fn selection_satisfies_relation_filter(
        &self,
        game: &crate::game_state::GameState,
        selected: &[ObjectId],
    ) -> bool {
        use crate::filter::ObjectFilterExt;
        let Some(filter) = self.relation_filter.as_ref() else { return true; };
        let mut context = crate::filter::FilterContext::new(self.player);
        if let Some(source) = self.source { context = context.with_source(source); }
        selected.iter().all(|id| game.object(*id).is_some_and(|object|
            !game.is_hidden_card_placeholder(*id) && filter.matches(object, &context, game)))
            && crate::effects::composition::selection_relations::allows(game, filter, selected, false)
    }

    pub fn legal_relation_selection(
        &self,
        game: &crate::game_state::GameState,
        desired: usize,
    ) -> Option<Vec<ObjectId>> {
        let filter = self.relation_filter.as_ref()?;
        let candidates: Vec<_> = self
            .candidates
            .iter()
            .filter(|candidate| candidate.legal)
            .map(|candidate| candidate.id)
            .collect();
        (self.min..=desired.min(candidates.len()))
            .rev()
            .find_map(|count| {
                crate::effects::composition::selection_relations::find_group(
                    game,
                    filter,
                    &candidates,
                    count,
                    true,
                )
            })
    }

    pub fn with_aggregate_constraint(
        mut self,
        constraint: crate::effect::ChoiceAggregateConstraint,
    ) -> Self {
        self.aggregate_constraint = Some(constraint);
        self
    }

    pub fn with_selection_identity(mut self, identity: SelectionIdentity) -> Self {
        self.selection_identity = identity;
        self
    }

    pub fn with_reveal_policy(mut self, policy: SelectionRevealPolicy) -> Self {
        self.reveal_policy = policy;
        self
    }

    pub fn with_context_text(mut self, text: impl Into<String>) -> Self {
        self.ui_hints.context_text = Some(text.into());
        self
    }

    pub fn with_consequence_text(mut self, text: impl Into<String>) -> Self {
        self.ui_hints.consequence_text = Some(text.into());
        self
    }

    pub fn with_hidden_card_view(
        mut self,
        object_ids: Vec<ObjectId>,
        visibility: DecisionHiddenCardVisibility,
        description: impl Into<String>,
    ) -> Self {
        self.ui_hints = self
            .ui_hints
            .with_hidden_card_view(object_ids, visibility, description);
        self.reveal_policy = self
            .reveal_policy
            .max(SelectionRevealPolicy::from(visibility));
        self
    }
}

// ============================================================================
// Select Options Context
// ============================================================================

/// An option that can be selected.
#[derive(Debug, Clone)]
pub struct SelectableOption {
    /// Index of this option.
    pub index: usize,
    /// Description of this option.
    pub description: String,
    /// Whether this option is currently legal to select.
    pub legal: bool,
    /// Whether this option can be selected more than once.
    pub repeatable: bool,
    /// Maximum times this option can be selected when repeatable.
    pub max_count: Option<u32>,
    /// Point cost for weighted option selection. Unweighted options cost 1.
    pub point_cost: u32,
    /// Optional object this option is associated with for richer UI rendering.
    pub object_id: Option<ObjectId>,
    /// Optional related objects this option would affect or otherwise refers to.
    pub related_object_ids: Option<Vec<ObjectId>>,
}

impl SelectableOption {
    /// Create a new legal selectable option.
    pub fn new(index: usize, description: impl Into<String>) -> Self {
        Self {
            index,
            description: description.into(),
            legal: true,
            repeatable: false,
            max_count: Some(1),
            point_cost: 1,
            object_id: None,
            related_object_ids: None,
        }
    }

    /// Create a selectable option with explicit legality.
    pub fn with_legality(index: usize, description: impl Into<String>, legal: bool) -> Self {
        Self {
            index,
            description: description.into(),
            legal,
            repeatable: false,
            max_count: Some(1),
            point_cost: 1,
            object_id: None,
            related_object_ids: None,
        }
    }

    pub fn with_repeatability(mut self, repeatable: bool, max_count: Option<u32>) -> Self {
        self.repeatable = repeatable;
        self.max_count = max_count;
        self
    }

    pub fn with_point_cost(mut self, point_cost: u32) -> Self {
        self.point_cost = point_cost.max(1);
        self
    }

    pub fn with_object(mut self, object_id: ObjectId) -> Self {
        self.object_id = Some(object_id);
        self
    }

    pub fn with_related_objects(mut self, object_ids: Vec<ObjectId>) -> Self {
        self.related_object_ids = Some(object_ids);
        self
    }
}

/// Counter actions offered in option order, with the recipient already
/// selected by the effect. Keep this unset for a choice that precedes
/// selection of the recipient.
#[derive(Debug, Clone)]
pub enum CounterChoice {
    Put { target: Target, kinds: Vec<CounterType> },
    PutOrRemove { target: ObjectId, kinds: Vec<CounterType> },
    /// The first option adds the counter, the second removes it or
    /// adds the alternative kind. An optional third option does neither.
    Adjust { target: ObjectId, kind: CounterType, alternative: Option<CounterType> },
}

/// Context for option selection decisions.
///
/// Used for: modes, choices, priority actions, replacement effects, etc.
#[derive(Debug, Clone)]
pub struct SelectOptionsContext {
    pub counter_choice: Option<CounterChoice>,
    /// Public player IDs indexed by option index for a player selection.
    /// Display names need not be unique.
    pub player_choices: Vec<PlayerId>,
    /// Legal defenders indexed by option when redirecting an attack.
    pub reselect_targets: Vec<crate::combat_state::AttackTarget>,
    /// Legal unpaired creatures indexed by the soulbond choice.
    pub soulbond_partners: Vec<ObjectId>,
    pub ballot: Option<Ballot<usize>>,
    /// The player making the decision.
    pub player: PlayerId,
    /// The source of the effect.
    pub source: Option<ObjectId>,
    /// Description of the choice being made.
    pub description: String,
    /// Options to choose from.
    pub options: Vec<SelectableOption>,
    /// Minimum options to select.
    pub min: usize,
    /// Maximum options to select.
    pub max: usize,
    /// Optional richer UI hints for contextual rendering.
    pub ui_hints: DecisionUiHints,
    /// Native continuation owner for the choice immediately after an exile
    /// opening. Nested replacement/options prompts leave this false.
    pub exile_play_choice: bool,
    /// Public kind declaration for the opaque, no-reveal exile cast owner.
    pub exile_face_down_choice: bool,
    /// Before a casting method is chosen, the card may still be cast face down.
    pub casting_method_choice: bool,
}

impl SelectOptionsContext {
    /// Create a new SelectOptionsContext.
    pub fn new(
        player: PlayerId,
        source: Option<ObjectId>,
        description: impl Into<String>,
        options: Vec<SelectableOption>,
        min: usize,
        max: usize,
    ) -> Self {
        Self {
            ballot: None,
            player,
            source,
            description: description.into(),
            options,
            min,
            max,
            ui_hints: DecisionUiHints::default(),
            counter_choice: None,
            player_choices: Vec::new(),
            reselect_targets: Vec::new(),
            soulbond_partners: Vec::new(),
            exile_play_choice: false,
            exile_face_down_choice: false,
            casting_method_choice: false,
        }
    }

    pub fn with_context_text(mut self, text: impl Into<String>) -> Self {
        self.ui_hints.context_text = Some(text.into());
        self
    }

    pub fn with_consequence_text(mut self, text: impl Into<String>) -> Self {
        self.ui_hints.consequence_text = Some(text.into());
        self
    }

    pub fn with_hidden_card_view(
        mut self,
        object_ids: Vec<ObjectId>,
        visibility: DecisionHiddenCardVisibility,
        description: impl Into<String>,
    ) -> Self {
        self.ui_hints = self
            .ui_hints
            .with_hidden_card_view(object_ids, visibility, description);
        self
    }

    pub fn selected_point_total(&self, selected: &[usize]) -> usize {
        selected
            .iter()
            .filter_map(|idx| self.options.iter().find(|option| option.index == *idx))
            .map(|option| option.point_cost.max(1) as usize)
            .sum()
    }

    pub fn selection_within_limits(&self, selected: &[usize]) -> bool {
        let total = self.selected_point_total(selected);
        total >= self.min && total <= self.max
    }
}

// ============================================================================
// Modes Context
// ============================================================================

/// Context for modal spell mode selection (per MTG rule 601.2b).
///
/// Used during spell casting to select modes before targets are chosen.
#[derive(Debug, Clone)]
pub struct ModesContext {
    /// The player making the decision.
    pub player: PlayerId,
    /// The source spell on the stack.
    pub source: Option<ObjectId>,
    /// Name of the spell being cast.
    pub spell_name: String,
    /// The modes specification with options, min/max counts.
    pub spec: crate::decisions::ModesSpec,
}

impl ModesContext {
    /// Create a new ModesContext.
    pub fn new(
        player: PlayerId,
        source: Option<ObjectId>,
        spell_name: impl Into<String>,
        spec: crate::decisions::ModesSpec,
    ) -> Self {
        Self {
            player,
            source,
            spell_name: spell_name.into(),
            spec,
        }
    }
}

// ============================================================================
// Hybrid Choice Context
// ============================================================================

/// An option for paying a hybrid/Phyrexian mana pip.
#[derive(Debug, Clone)]
pub struct HybridOption {
    /// The index of this option.
    pub index: usize,
    /// Display label for this option (e.g., "{W} (White mana)").
    pub label: String,
    /// The mana symbol this option represents.
    pub symbol: crate::mana::ManaSymbol,
}

/// Context for hybrid/Phyrexian mana payment choice (per MTG rule 601.2b).
///
/// Used during spell casting to announce how hybrid/Phyrexian costs will be paid
/// before targets are chosen.
#[derive(Debug, Clone)]
pub struct HybridChoiceContext {
    /// The player making the decision.
    pub player: PlayerId,
    /// The source spell on the stack.
    pub source: Option<ObjectId>,
    /// Name of the spell being cast.
    pub spell_name: String,
    /// The pip index (1-based for display).
    pub pip_number: usize,
    /// The available payment options.
    pub options: Vec<HybridOption>,
}

impl HybridChoiceContext {
    /// Create a new HybridChoiceContext.
    pub fn new(
        player: PlayerId,
        source: Option<ObjectId>,
        spell_name: impl Into<String>,
        pip_number: usize,
        options: Vec<HybridOption>,
    ) -> Self {
        Self {
            player,
            source,
            spell_name: spell_name.into(),
            pip_number,
            options,
        }
    }
}

// ============================================================================
// Order Context
// ============================================================================

/// Context for ordering decisions.
///
/// Used for: order blockers, order attackers, scry ordering, surveil ordering, etc.
#[derive(Debug, Clone)]
pub struct OrderContext {
    /// Text of the instruction currently being resolved.
    pub context_text: Option<String>,
    /// The player making the decision.
    pub player: PlayerId,
    /// The source of the effect.
    pub source: Option<ObjectId>,
    /// Description of what is being ordered.
    pub description: String,
    /// Items to order (as object IDs with display names).
    pub items: Vec<(ObjectId, String)>,
    /// The chooser alone may inspect the ordering options for a private library arrangement.
    pub private: bool,
    /// The game object each item stands for, parallel to `items`, when the
    /// item id itself is synthetic. Trigger ordering hands out placeholder
    /// ids for the pending abilities; this is how a client still knows which
    /// permanent (or graveyard card) a trigger came from, so it can preview
    /// it. Empty when every item id is already a real object.
    pub item_sources: Vec<Option<ObjectId>>,
    /// Only target-free trigger groups expose an automation identity.
    pub automation_identities: Vec<Option<String>>,
}

impl OrderContext {
    /// Create a new OrderContext.
    pub fn new(
        player: PlayerId,
        source: Option<ObjectId>,
        description: impl Into<String>,
        items: Vec<(ObjectId, String)>,
    ) -> Self {
        Self {
            context_text: None,
            player,
            source,
            description: description.into(),
            items,
            private: false,
            item_sources: Vec::new(),
            automation_identities: Vec::new(),
        }
    }

    pub fn with_private_options(mut self, private: bool) -> Self {
        self.private = private;
        self
    }

    /// Name the game object behind each item, parallel to `items`.
    pub fn with_item_sources(mut self, item_sources: Vec<Option<ObjectId>>) -> Self {
        self.item_sources = item_sources;
        self
    }

    pub fn with_automation_identities(mut self, identities: Vec<Option<String>>) -> Self {
        self.automation_identities = identities;
        self
    }

    /// The game object behind the item at `index`, if one is known.
    pub fn item_source(&self, index: usize) -> Option<ObjectId> {
        self.item_sources.get(index).copied().flatten()
    }
}

// ============================================================================
// Attackers Context
// ============================================================================

/// An attacker option with its valid targets.
#[derive(Debug, Clone)]
pub struct AttackerOptionContext {
    /// The creature that can attack.
    pub creature: ObjectId,
    /// Display name of the creature.
    pub creature_name: String,
    /// Valid targets this creature can attack.
    pub valid_targets: Vec<AttackTarget>,
    /// Whether this creature must attack if able.
    pub must_attack: bool,
}

/// Context for declaring attackers.
#[derive(Debug, Clone)]
pub struct AttackersContext {
    /// The player making the decision.
    pub player: PlayerId,
    /// Creatures that can attack with their valid targets.
    pub attacker_options: Vec<AttackerOptionContext>,
}

impl AttackersContext {
    /// Create a new AttackersContext.
    pub fn new(player: PlayerId, attacker_options: Vec<AttackerOptionContext>) -> Self {
        Self {
            player,
            attacker_options,
        }
    }
}

// ============================================================================
// Blockers Context
// ============================================================================

/// Options for blocking a specific attacker.
#[derive(Debug, Clone)]
pub struct BlockerOptionContext {
    /// The attacking creature.
    pub attacker: ObjectId,
    /// Display name of the attacker.
    pub attacker_name: String,
    /// Creatures that can legally block this attacker (ID and name).
    pub valid_blockers: Vec<(ObjectId, String)>,
    /// Minimum number of blockers required (for menace, etc.).
    pub min_blockers: usize,
}

/// Context for declaring blockers.
#[derive(Debug, Clone)]
pub struct BlockersContext {
    /// The player making the decision.
    pub player: PlayerId,
    /// Options for each attacker.
    pub blocker_options: Vec<BlockerOptionContext>,
}

impl BlockersContext {
    /// Create a new BlockersContext.
    pub fn new(player: PlayerId, blocker_options: Vec<BlockerOptionContext>) -> Self {
        Self {
            player,
            blocker_options,
        }
    }
}

// ============================================================================
// Distribute Context
// ============================================================================

/// A target for distribution with display information.
#[derive(Debug, Clone)]
pub struct DistributeTarget {
    /// The target.
    pub target: Target,
    /// Display name for this target.
    pub name: String,
}

/// Context for distribution decisions.
///
/// Used for: damage distribution, counter distribution, etc.
#[derive(Debug, Clone)]
pub struct DistributeContext {
    /// Text of the instruction currently being resolved.
    pub context_text: Option<String>,
    /// The player making the decision.
    pub player: PlayerId,
    /// The source of the effect.
    pub source: Option<ObjectId>,
    /// Description of what is being distributed.
    pub description: String,
    /// Total amount to distribute.
    pub total: u32,
    /// Valid targets to distribute among.
    pub targets: Vec<DistributeTarget>,
    /// Minimum amount per target (usually 1 for damage).
    pub min_per_target: u32,
}

impl DistributeContext {
    /// Create a new DistributeContext.
    pub fn new(
        player: PlayerId,
        source: Option<ObjectId>,
        description: impl Into<String>,
        total: u32,
        targets: Vec<DistributeTarget>,
        min_per_target: u32,
    ) -> Self {
        Self {
            context_text: None,
            player,
            source,
            description: description.into(),
            total,
            targets,
            min_per_target,
        }
    }
}

// ============================================================================
// Colors Context
// ============================================================================

/// Context for color selection decisions.
///
/// Used for: mana color selection, protection color choice, etc.
#[derive(Debug, Clone)]
pub struct ColorsContext {
    /// Text of the instruction currently being resolved.
    pub context_text: Option<String>,
    /// The player making the decision.
    pub player: PlayerId,
    /// The source of the effect.
    pub source: Option<ObjectId>,
    /// Description of the color choice.
    pub description: String,
    /// Number of colors to select.
    pub count: u32,
    /// If true, all selections must be the same color.
    pub same_color: bool,
    /// If true, selections must be different colors when possible.
    pub distinct_colors: bool,
    /// Available colors (None = all five colors).
    pub available_colors: Option<Vec<Color>>,
}

impl ColorsContext {
    /// Create a new ColorsContext for any color.
    pub fn any_color(
        player: PlayerId,
        source: Option<ObjectId>,
        count: u32,
        same_color: bool,
        distinct_colors: bool,
    ) -> Self {
        Self {
            context_text: None,
            player,
            source,
            description: mana_colors_description(count, same_color, distinct_colors, None),
            count,
            same_color,
            distinct_colors,
            available_colors: None,
        }
    }

    /// Create a new ColorsContext with restricted colors.
    pub fn restricted(
        player: PlayerId,
        source: Option<ObjectId>,
        count: u32,
        same_color: bool,
        distinct_colors: bool,
        available_colors: Vec<Color>,
    ) -> Self {
        Self {
            context_text: None,
            player,
            source,
            description: mana_colors_description(
                count,
                same_color,
                distinct_colors,
                Some(&available_colors),
            ),
            count,
            same_color,
            distinct_colors,
            available_colors: Some(available_colors),
        }
    }
}

/// Prompt text for a mana color choice, stated in terms of the mana the
/// instruction actually adds ("Add three mana of any one color", "Add {X}
/// mana in any combination of {R} and/or {G}").
///
/// `mana_amount` is the total mana being added, which differs from the
/// number of colors picked when every mana shares one color.
pub fn mana_colors_description(
    mana_amount: u32,
    same_color: bool,
    distinct_colors: bool,
    available_colors: Option<&[Color]>,
) -> String {
    let restricted = available_colors
        .filter(|colors| !colors.is_empty() && !Color::ALL.iter().all(|c| colors.contains(c)));
    let symbols = |joiner: &str| {
        let symbols = restricted
            .unwrap_or_default()
            .iter()
            .map(|color| color_mana_symbol(*color))
            .collect::<Vec<_>>();
        match symbols.as_slice() {
            [] => String::new(),
            [only] => (*only).to_string(),
            [init @ .., last] => format!("{} {joiner} {last}", init.join(", ")),
        }
    };
    let amount = mana_amount_words(mana_amount);
    if mana_amount == 1 || same_color {
        let one = if mana_amount == 1 { "" } else { " one" };
        match restricted {
            Some([only]) => format!("Add {}", repeated_symbol(*only, mana_amount)),
            // Oracle states a restricted pick as the alternatives themselves
            // ("Add {W} or {G}", "Add {B}{B} or {G}{G}"), never as "any color".
            Some(colors) => {
                let options = colors
                    .iter()
                    .map(|color| repeated_symbol(*color, mana_amount))
                    .collect::<Vec<_>>();
                match options.as_slice() {
                    [init @ .., last] => format!("Add {} or {last}", init.join(", ")),
                    [] => unreachable!("restricted colors are non-empty"),
                }
            }
            None => format!("Add {amount} mana of any{one} color"),
        }
    } else if distinct_colors {
        match restricted {
            Some(_) => format!("Add {amount} mana of different colors among {}", symbols("and")),
            None => format!("Add {amount} mana of different colors"),
        }
    } else {
        match restricted {
            Some(_) => format!("Add {amount} mana in any combination of {}", symbols("and/or")),
            None => format!("Add {amount} mana in any combination of colors"),
        }
    }
}

/// Prompt text for a color choice that does not add mana.
pub fn plain_colors_description(count: u32, same_color: bool, distinct_colors: bool) -> String {
    if count <= 1 || same_color {
        "Choose a color".to_string()
    } else if distinct_colors {
        format!("Choose {} different colors", mana_amount_words(count))
    } else {
        format!("Choose {} colors", mana_amount_words(count))
    }
}

fn mana_amount_words(amount: u32) -> String {
    const WORDS: [&str; 11] = [
        "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
    ];
    WORDS
        .get(amount as usize)
        .map(|word| (*word).to_string())
        .unwrap_or_else(|| amount.to_string())
}

fn color_mana_symbol(color: Color) -> &'static str {
    match color {
        Color::White => "{W}",
        Color::Blue => "{U}",
        Color::Black => "{B}",
        Color::Red => "{R}",
        Color::Green => "{G}",
    }
}

fn repeated_symbol(color: Color, amount: u32) -> String {
    let symbol = color_mana_symbol(color);
    if amount <= 10 {
        symbol.repeat(amount.max(1) as usize)
    } else {
        format!("{amount} {symbol}")
    }
}

// ============================================================================
// Counters Context
// ============================================================================

/// Context for counter removal decisions.
///
/// Used for: Hex Parasite-style "remove up to X counters" effects.
#[derive(Debug, Clone)]
pub struct CountersContext {
    /// Text of the instruction currently being resolved.
    pub context_text: Option<String>,
    /// The player making the decision.
    pub player: PlayerId,
    /// The source of the effect.
    pub source: Option<ObjectId>,
    /// The permanent or player to remove counters from.
    pub target: Target,
    /// Display name of the target.
    pub target_name: String,
    /// Minimum total counters that must be removed.
    pub min_total: u64,
    /// Maximum total counters that can be removed.
    pub max_total: u64,
    /// Available counters: (counter_type, count_available).
    pub available_counters: Vec<(CounterType, u32)>,
}

impl CountersContext {
    /// Create a new CountersContext.
    pub fn new(
        player: PlayerId,
        source: Option<ObjectId>,
        target: Target,
        target_name: impl Into<String>,
        min_total: u32,
        max_total: u32,
        available_counters: Vec<(CounterType, u32)>,
    ) -> Self {
        Self::new_wide(player, source, target, target_name, u64::from(min_total), u64::from(max_total), available_counters)
    }

    pub fn new_wide(
        player: PlayerId,
        source: Option<ObjectId>,
        target: Target,
        target_name: impl Into<String>,
        min_total: u64,
        max_total: u64,
        available_counters: Vec<(CounterType, u32)>,
    ) -> Self {
        Self {
            context_text: None,
            player,
            source,
            target,
            target_name: target_name.into(),
            min_total,
            max_total,
            available_counters,
        }
    }
}

// ============================================================================
// Partition Context
// ============================================================================

/// Context for partition decisions (scry, surveil).
///
/// The response is a list of object IDs to put in the "secondary" destination:
/// - For scry: cards to put on bottom (rest stay on top)
/// - For surveil: cards to put in graveyard (rest stay on top)
#[derive(Debug, Clone)]
pub struct PartitionContext {
    /// Text of the instruction currently being resolved.
    pub context_text: Option<String>,
    /// The player making the decision.
    pub player: PlayerId,
    /// The source of the effect.
    pub source: Option<ObjectId>,
    /// Description of the partition (e.g., "Scry 2", "Surveil 3").
    pub description: String,
    /// Cards to partition (ID and name).
    pub cards: Vec<(ObjectId, String)>,
    /// Label for primary destination (e.g., "top of library").
    pub primary_label: String,
    /// Label for secondary destination (e.g., "bottom of library", "graveyard").
    pub secondary_label: String,
}

impl PartitionContext {
    /// Create a new PartitionContext.
    pub fn new(
        player: PlayerId,
        source: Option<ObjectId>,
        description: impl Into<String>,
        cards: Vec<(ObjectId, String)>,
        primary_label: impl Into<String>,
        secondary_label: impl Into<String>,
    ) -> Self {
        Self {
            context_text: None,
            player,
            source,
            description: description.into(),
            cards,
            primary_label: primary_label.into(),
            secondary_label: secondary_label.into(),
        }
    }

    /// Create a scry context.
    pub fn scry(
        player: PlayerId,
        source: Option<ObjectId>,
        cards: Vec<(ObjectId, String)>,
    ) -> Self {
        Self::new(
            player,
            source,
            format!("Scry {}", cards.len()),
            cards,
            "top of library",
            "bottom of library",
        )
    }

    /// Create a surveil context.
    pub fn surveil(
        player: PlayerId,
        source: Option<ObjectId>,
        cards: Vec<(ObjectId, String)>,
    ) -> Self {
        Self::new(
            player,
            source,
            format!("Surveil {}", cards.len()),
            cards,
            "top of library",
            "graveyard",
        )
    }
}

// ============================================================================
// Proliferate Context
// ============================================================================

/// Context for proliferate decisions.
///
/// Player chooses any number of permanents and/or players with counters.
/// Each chosen object/player gets one counter of each type it already has.
#[derive(Debug, Clone)]
pub struct ProliferateContext {
    /// Text of the instruction currently being resolved.
    pub context_text: Option<String>,
    /// The player making the decision.
    pub player: PlayerId,
    /// The source of the effect.
    pub source: Option<ObjectId>,
    /// Permanents with counters that can be proliferated (ID and name).
    pub eligible_permanents: Vec<(ObjectId, String)>,
    /// Players with counters that can be proliferated (ID and name).
    pub eligible_players: Vec<(PlayerId, String)>,
}

impl ProliferateContext {
    /// Create a new ProliferateContext.
    pub fn new(
        player: PlayerId,
        source: Option<ObjectId>,
        eligible_permanents: Vec<(ObjectId, String)>,
        eligible_players: Vec<(PlayerId, String)>,
    ) -> Self {
        Self {
            context_text: None,
            player,
            source,
            eligible_permanents,
            eligible_players,
        }
    }
}

// ============================================================================
// Priority Context
// ============================================================================

/// Priority actions and their validated labels, constructed before any prompt.
/// The action list has no mutable access, so labels cannot drift from actions.
#[derive(Debug, Clone, PartialEq)]
pub struct PreparedPriorityActions {
    actions: Vec<crate::decision::LegalAction>,
    labels: Vec<String>,
    face_up_costs: Vec<Option<String>>,
}
impl PreparedPriorityActions {
    pub fn new(game: &crate::game_state::GameState, actions: Vec<crate::decision::LegalAction>)
        -> Result<Self, crate::static_ability_processor::StaticEffectDiscoveryError> {
        let checked = game.continuous_query_view()?;
        let game = &checked;
        let face_up_costs = actions.iter().map(|action| match action {
            crate::decision::LegalAction::TurnFaceUp { creature_id, method } =>
                crate::special_actions::turn_face_up_cost_display(game, *creature_id, *method),
            crate::decision::LegalAction::SpecialAction(
                crate::special_actions::SpecialAction::TurnFaceUp { permanent_id, method }) =>
                crate::special_actions::turn_face_up_cost_display(game, *permanent_id, *method),
            _ => Ok(None),
        }).collect::<Result<Vec<_>, _>>()?;
        let labels = actions.iter().zip(&face_up_costs)
            .map(|(action, cost)| crate::decision::format_action_short(game, action, cost.as_deref())).collect();
        Ok(Self { actions, labels, face_up_costs })
    }
    pub fn iter_with_labels(&self) -> impl Iterator<Item = (&crate::decision::LegalAction, &str)> {
        self.actions.iter().zip(self.labels.iter().map(String::as_str))
    }
    pub fn iter_with_face_up_costs(&self) -> impl Iterator<Item = (&crate::decision::LegalAction, Option<&str>)> {
        self.actions.iter().zip(self.face_up_costs.iter().map(|cost| cost.as_deref()))
    }
    pub fn label(&self, index: usize) -> &str { &self.labels[index] }
    /// Append an action that needs no face-up cost display.
    pub(crate) fn push(&mut self, game: &crate::game_state::GameState, action: crate::decision::LegalAction) {
        self.labels.push(crate::decision::format_action_short(game, &action, None));
        self.face_up_costs.push(None);
        self.actions.push(action);
    }
    pub fn into_vec(self) -> Vec<crate::decision::LegalAction> { self.actions }
}
impl std::ops::Deref for PreparedPriorityActions {
    type Target = [crate::decision::LegalAction];
    fn deref(&self) -> &Self::Target { &self.actions }
}
impl IntoIterator for PreparedPriorityActions {
    type Item = crate::decision::LegalAction;
    type IntoIter = std::vec::IntoIter<Self::Item>;
    fn into_iter(self) -> Self::IntoIter { self.actions.into_iter() }
}
impl<'a> IntoIterator for &'a PreparedPriorityActions {
    type Item = &'a crate::decision::LegalAction;
    type IntoIter = std::slice::Iter<'a, crate::decision::LegalAction>;
    fn into_iter(self) -> Self::IntoIter { self.actions.iter() }
}

#[derive(Debug, Clone)]
pub struct PriorityContext {
    pub analysis_complete: bool,
    /// A partial analysis distinguishes current proofs from cached display
    /// candidates. None means every action in the prepared menu is proven.
    pub payment_proven_actions: Option<Vec<crate::decision::LegalAction>>,
    /// Timing/target-eligible announcements discovered by analysis, not payment proofs.
    /// Kept separate so rendering never enumerates actions or changes legality.
    pub presentation_actions: Vec<crate::decision::LegalAction>,
    /// The analysis gave up on at least one eligible action without either
    /// finding a payment or ruling one out. Such an action is offered
    /// unproven, and the player is still given the chance to act.
    pub payment_unresolved: bool,
    /// The actions given up on: offered, payment neither found nor ruled out.
    pub payment_unknown_actions: Vec<crate::decision::LegalAction>,
    pub player: PlayerId,
    pub actions: PreparedPriorityActions,
}
impl PriorityContext {
    pub fn new(game: &crate::game_state::GameState, player: PlayerId, actions: Vec<crate::decision::LegalAction>)
        -> Result<Self, crate::static_ability_processor::StaticEffectDiscoveryError> {
        Ok(Self { player, actions: PreparedPriorityActions::new(game, actions)?, analysis_complete: true, payment_proven_actions: None, presentation_actions: Vec::new(), payment_unresolved: false, payment_unknown_actions: Vec::new() })
    }
}

// ============================================================================
// Targets Context
// ============================================================================

/// A targeting requirement with legal targets.
/// Cast-time relationship between separately announced targets. A player
/// target represents itself; an object target represents its controller.
#[derive(Debug, Clone)]
pub struct SharedTargetPlayerGroup {
    pub group: usize,
    pub target_players: Vec<(crate::game_state::Target, PlayerId)>,
    /// Exact dependency on an earlier target role, including exclusions.
    pub pair_constraint: Option<TargetPairConstraint>,
}

#[derive(Debug, Clone)]
pub struct TargetPairConstraint {
    pub prior_requirement: usize,
    pub allowed_pairs: Vec<(crate::game_state::Target, crate::game_state::Target)>,
}

#[derive(Debug, Clone)]
pub struct TargetRequirementContext {
    /// Description of what's being targeted.
    pub description: String,
    /// Legal targets for this requirement.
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
    /// Requirements in the same group must select different targets.
    /// The field retains its original player-only API name.
    pub distinct_player_group: Option<usize>,
    /// Requirements in this group resolve to the same player or object controller.
    pub shared_player_group: Option<crate::decisions::context::SharedTargetPlayerGroup>,
}

impl TargetRequirementContext {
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
            distinct_player_group: None,
            shared_player_group: None,
        }
    }
}

/// Context for choosing targets for a spell or ability.
#[derive(Debug, Clone)]
pub struct TargetsContext {
    /// The player making the decision.
    pub player: PlayerId,
    /// The source spell or ability.
    pub source: ObjectId,
    /// Description of what is being targeted (spell/ability name).
    pub context: String,
    /// The targeting requirements.
    pub requirements: Vec<TargetRequirementContext>,
    /// Optional richer UI hints for contextual rendering.
    pub ui_hints: DecisionUiHints,
}

impl TargetsContext {
    /// Create a new TargetsContext.
    pub fn new(
        player: PlayerId,
        source: ObjectId,
        context: impl Into<String>,
        requirements: Vec<TargetRequirementContext>,
    ) -> Self {
        Self {
            player,
            source,
            context: context.into(),
            requirements,
            ui_hints: DecisionUiHints::default(),
        }
    }

    pub fn with_context_text(mut self, text: impl Into<String>) -> Self {
        self.ui_hints.context_text = Some(text.into());
        self
    }

    pub fn with_consequence_text(mut self, text: impl Into<String>) -> Self {
        self.ui_hints.consequence_text = Some(text.into());
        self
    }

    pub fn with_hidden_card_view(
        mut self,
        object_ids: Vec<ObjectId>,
        visibility: DecisionHiddenCardVisibility,
        description: impl Into<String>,
    ) -> Self {
        self.ui_hints = self
            .ui_hints
            .with_hidden_card_view(object_ids, visibility, description);
        self
    }
}

// ============================================================================
// DecisionContext Enum
// ============================================================================

/// Unified enum for all decision context types.
///
/// This enum allows the `build_context()` method to return any context type.
#[derive(Debug, Clone)]
pub enum DecisionContext {
    Boolean(BooleanContext),
    Number(NumberContext),
    TextInput(TextInputContext),
    SelectObjects(SelectObjectsContext),
    SelectOptions(SelectOptionsContext),
    /// Mode selection for modal spells (per MTG rule 601.2b).
    Modes(ModesContext),
    /// Hybrid/Phyrexian mana payment choice (per MTG rule 601.2b).
    HybridChoice(HybridChoiceContext),
    Order(OrderContext),
    Attackers(AttackersContext),
    Blockers(BlockersContext),
    Distribute(DistributeContext),
    Colors(ColorsContext),
    Counters(CountersContext),
    Partition(PartitionContext),
    Proliferate(ProliferateContext),
    /// Priority decisions with full legal action list for response conversion.
    Priority(PriorityContext),
    /// Target selection for spells and abilities.
    Targets(TargetsContext),
    /// Whole-cost mana payment proposal.
    ManaPayment(ManaPaymentContext),
}

impl DecisionContext {
    pub fn player(&self) -> PlayerId {
        match self {
            DecisionContext::Boolean(ctx) => ctx.player,
            DecisionContext::Number(ctx) => ctx.player,
            DecisionContext::TextInput(ctx) => ctx.player,
            DecisionContext::SelectObjects(ctx) => ctx.player,
            DecisionContext::SelectOptions(ctx) => ctx.player,
            DecisionContext::Modes(ctx) => ctx.player,
            DecisionContext::HybridChoice(ctx) => ctx.player,
            DecisionContext::Order(ctx) => ctx.player,
            DecisionContext::Attackers(ctx) => ctx.player,
            DecisionContext::Blockers(ctx) => ctx.player,
            DecisionContext::Distribute(ctx) => ctx.player,
            DecisionContext::Colors(ctx) => ctx.player,
            DecisionContext::Counters(ctx) => ctx.player,
            DecisionContext::Partition(ctx) => ctx.player,
            DecisionContext::Proliferate(ctx) => ctx.player,
            DecisionContext::Priority(ctx) => ctx.player,
            DecisionContext::Targets(ctx) => ctx.player,
            DecisionContext::ManaPayment(ctx) => ctx.player,
        }
    }

    pub fn source(&self) -> Option<ObjectId> {
        match self {
            DecisionContext::Proliferate(ctx) => ctx.source,
            DecisionContext::Partition(ctx) => ctx.source,
            DecisionContext::Counters(ctx) => ctx.source,
            DecisionContext::Colors(ctx) => ctx.source,
            DecisionContext::Distribute(ctx) => ctx.source,
            DecisionContext::Boolean(ctx) => ctx.source,
            DecisionContext::Number(ctx) => ctx.source,
            DecisionContext::TextInput(ctx) => ctx.source,
            DecisionContext::SelectObjects(ctx) => ctx.source,
            DecisionContext::SelectOptions(ctx) => ctx.source,
            DecisionContext::Modes(ctx) => ctx.source,
            DecisionContext::HybridChoice(ctx) => ctx.source,
            DecisionContext::Order(ctx) => ctx.source,
            DecisionContext::Attackers(_)
            | DecisionContext::Blockers(_)
            | DecisionContext::Priority(_) => None,
            DecisionContext::Targets(ctx) => Some(ctx.source),
            DecisionContext::ManaPayment(ctx) => Some(ctx.source),
        }
    }

    pub fn prompt_text(&self) -> Option<&str> {
        match self {
            DecisionContext::Boolean(ctx) => Some(&ctx.description),
            DecisionContext::Number(ctx) => Some(&ctx.description),
            DecisionContext::TextInput(ctx) => Some(&ctx.description),
            DecisionContext::SelectObjects(ctx) => Some(&ctx.description),
            DecisionContext::SelectOptions(ctx) => Some(&ctx.description),
            DecisionContext::Modes(ctx) => Some(&ctx.spell_name),
            DecisionContext::HybridChoice(ctx) => Some(&ctx.spell_name),
            DecisionContext::Order(ctx) => Some(&ctx.description),
            DecisionContext::Targets(ctx) => Some(&ctx.context),
            DecisionContext::ManaPayment(ctx) => Some(&ctx.subject),
            DecisionContext::Attackers(_)
            | DecisionContext::Blockers(_)
            | DecisionContext::Distribute(_)
            | DecisionContext::Colors(_)
            | DecisionContext::Counters(_)
            | DecisionContext::Partition(_)
            | DecisionContext::Proliferate(_)
            | DecisionContext::Priority(_) => None,
        }
    }

    pub fn context_text(&self) -> Option<&str> {
        match self {
            DecisionContext::Proliferate(ctx) => ctx.context_text.as_deref(),
            DecisionContext::Partition(ctx) => ctx.context_text.as_deref(),
            DecisionContext::Counters(ctx) => ctx.context_text.as_deref(),
            DecisionContext::Colors(ctx) => ctx.context_text.as_deref(),
            DecisionContext::Distribute(ctx) => ctx.context_text.as_deref(),
            DecisionContext::Order(ctx) => ctx.context_text.as_deref(),
            DecisionContext::Boolean(ctx) => ctx.ui_hints.context_text.as_deref(),
            DecisionContext::Number(ctx) => ctx.ui_hints.context_text.as_deref(),
            DecisionContext::TextInput(ctx) => ctx.ui_hints.context_text.as_deref(),
            DecisionContext::SelectObjects(ctx) => ctx.ui_hints.context_text.as_deref(),
            DecisionContext::SelectOptions(ctx) => ctx.ui_hints.context_text.as_deref(),
            DecisionContext::Targets(ctx) => ctx.ui_hints.context_text.as_deref(),
            DecisionContext::ManaPayment(ctx) => ctx.ui_hints.context_text.as_deref(),
            DecisionContext::Modes(_)
            | DecisionContext::HybridChoice(_)
            | DecisionContext::Attackers(_)
            | DecisionContext::Blockers(_)
            | DecisionContext::Priority(_) => None,
        }
    }

    pub fn consequence_text(&self) -> Option<&str> {
        match self {
            DecisionContext::Boolean(ctx) => ctx.ui_hints.consequence_text.as_deref(),
            DecisionContext::Number(ctx) => ctx.ui_hints.consequence_text.as_deref(),
            DecisionContext::TextInput(ctx) => ctx.ui_hints.consequence_text.as_deref(),
            DecisionContext::SelectObjects(ctx) => ctx.ui_hints.consequence_text.as_deref(),
            DecisionContext::SelectOptions(ctx) => ctx.ui_hints.consequence_text.as_deref(),
            DecisionContext::Targets(ctx) => ctx.ui_hints.consequence_text.as_deref(),
            DecisionContext::ManaPayment(ctx) => ctx.ui_hints.consequence_text.as_deref(),
            DecisionContext::Modes(_)
            | DecisionContext::HybridChoice(_)
            | DecisionContext::Order(_)
            | DecisionContext::Attackers(_)
            | DecisionContext::Blockers(_)
            | DecisionContext::Distribute(_)
            | DecisionContext::Colors(_)
            | DecisionContext::Counters(_)
            | DecisionContext::Partition(_)
            | DecisionContext::Proliferate(_)
            | DecisionContext::Priority(_) => None,
        }
    }

    pub fn hidden_card_views(&self) -> &[DecisionHiddenCardView] {
        match self {
            DecisionContext::Boolean(ctx) => &ctx.ui_hints.hidden_card_views,
            DecisionContext::Number(ctx) => &ctx.ui_hints.hidden_card_views,
            DecisionContext::TextInput(ctx) => &ctx.ui_hints.hidden_card_views,
            DecisionContext::SelectObjects(ctx) => &ctx.ui_hints.hidden_card_views,
            DecisionContext::SelectOptions(ctx) => &ctx.ui_hints.hidden_card_views,
            DecisionContext::Targets(ctx) => &ctx.ui_hints.hidden_card_views,
            DecisionContext::ManaPayment(ctx) => &ctx.ui_hints.hidden_card_views,
            DecisionContext::Modes(_)
            | DecisionContext::HybridChoice(_)
            | DecisionContext::Order(_)
            | DecisionContext::Attackers(_)
            | DecisionContext::Blockers(_)
            | DecisionContext::Distribute(_)
            | DecisionContext::Colors(_)
            | DecisionContext::Counters(_)
            | DecisionContext::Partition(_)
            | DecisionContext::Proliferate(_)
            | DecisionContext::Priority(_) => &[],
        }
    }

    pub fn with_context_text(mut self, text: impl Into<String>) -> Self {
        let text = text.into();
        match &mut self {
            DecisionContext::Proliferate(ctx) => ctx.context_text = Some(text),
            DecisionContext::Partition(ctx) => ctx.context_text = Some(text),
            DecisionContext::Counters(ctx) => ctx.context_text = Some(text),
            DecisionContext::Colors(ctx) => ctx.context_text = Some(text),
            DecisionContext::Distribute(ctx) => ctx.context_text = Some(text),
            DecisionContext::Order(ctx) => ctx.context_text = Some(text),
            DecisionContext::Boolean(ctx) => ctx.ui_hints.context_text = Some(text),
            DecisionContext::Number(ctx) => ctx.ui_hints.context_text = Some(text),
            DecisionContext::TextInput(ctx) => ctx.ui_hints.context_text = Some(text),
            DecisionContext::SelectObjects(ctx) => ctx.ui_hints.context_text = Some(text),
            DecisionContext::SelectOptions(ctx) => ctx.ui_hints.context_text = Some(text),
            DecisionContext::Targets(ctx) => ctx.ui_hints.context_text = Some(text),
            DecisionContext::ManaPayment(ctx) => ctx.ui_hints.context_text = Some(text),
            DecisionContext::Modes(_)
            | DecisionContext::HybridChoice(_)
            | DecisionContext::Attackers(_)
            | DecisionContext::Blockers(_)
            | DecisionContext::Priority(_) => {}
        }
        self
    }

    pub fn with_consequence_text(mut self, text: impl Into<String>) -> Self {
        let text = text.into();
        match &mut self {
            DecisionContext::Boolean(ctx) => ctx.ui_hints.consequence_text = Some(text),
            DecisionContext::Number(ctx) => ctx.ui_hints.consequence_text = Some(text),
            DecisionContext::TextInput(ctx) => ctx.ui_hints.consequence_text = Some(text),
            DecisionContext::SelectObjects(ctx) => ctx.ui_hints.consequence_text = Some(text),
            DecisionContext::SelectOptions(ctx) => ctx.ui_hints.consequence_text = Some(text),
            DecisionContext::Targets(ctx) => ctx.ui_hints.consequence_text = Some(text),
            DecisionContext::ManaPayment(ctx) => ctx.ui_hints.consequence_text = Some(text),
            DecisionContext::Modes(_)
            | DecisionContext::HybridChoice(_)
            | DecisionContext::Order(_)
            | DecisionContext::Attackers(_)
            | DecisionContext::Blockers(_)
            | DecisionContext::Distribute(_)
            | DecisionContext::Colors(_)
            | DecisionContext::Counters(_)
            | DecisionContext::Partition(_)
            | DecisionContext::Proliferate(_)
            | DecisionContext::Priority(_) => {}
        }
        self
    }

    pub fn with_hidden_card_view(
        mut self,
        object_ids: Vec<ObjectId>,
        visibility: DecisionHiddenCardVisibility,
        description: impl Into<String>,
    ) -> Self {
        let description = description.into();
        match &mut self {
            DecisionContext::Boolean(ctx) => {
                ctx.ui_hints =
                    ctx.ui_hints
                        .clone()
                        .with_hidden_card_view(object_ids, visibility, description)
            }
            DecisionContext::Number(ctx) => {
                ctx.ui_hints =
                    ctx.ui_hints
                        .clone()
                        .with_hidden_card_view(object_ids, visibility, description)
            }
            DecisionContext::TextInput(ctx) => {
                ctx.ui_hints =
                    ctx.ui_hints
                        .clone()
                        .with_hidden_card_view(object_ids, visibility, description)
            }
            DecisionContext::SelectObjects(ctx) => {
                ctx.ui_hints =
                    ctx.ui_hints
                        .clone()
                        .with_hidden_card_view(object_ids, visibility, description)
            }
            DecisionContext::SelectOptions(ctx) => {
                ctx.ui_hints =
                    ctx.ui_hints
                        .clone()
                        .with_hidden_card_view(object_ids, visibility, description)
            }
            DecisionContext::Targets(ctx) => {
                ctx.ui_hints =
                    ctx.ui_hints
                        .clone()
                        .with_hidden_card_view(object_ids, visibility, description)
            }
            DecisionContext::ManaPayment(ctx) => {
                ctx.ui_hints =
                    ctx.ui_hints
                        .clone()
                        .with_hidden_card_view(object_ids, visibility, description)
            }
            DecisionContext::Modes(_)
            | DecisionContext::HybridChoice(_)
            | DecisionContext::Order(_)
            | DecisionContext::Attackers(_)
            | DecisionContext::Blockers(_)
            | DecisionContext::Distribute(_)
            | DecisionContext::Colors(_)
            | DecisionContext::Counters(_)
            | DecisionContext::Partition(_)
            | DecisionContext::Proliferate(_)
            | DecisionContext::Priority(_) => {}
        }
        self
    }

    /// Convert to BooleanContext, panicking if wrong type.
    pub fn into_boolean(self) -> BooleanContext {
        match self {
            DecisionContext::Boolean(ctx) => ctx,
            _ => panic!("Expected BooleanContext"),
        }
    }

    /// Convert to NumberContext, panicking if wrong type.
    pub fn into_number(self) -> NumberContext {
        match self {
            DecisionContext::Number(ctx) => ctx,
            _ => panic!("Expected NumberContext"),
        }
    }

    /// Convert to TextInputContext, panicking if wrong type.
    pub fn into_text_input(self) -> TextInputContext {
        match self {
            DecisionContext::TextInput(ctx) => ctx,
            _ => panic!("Expected TextInputContext"),
        }
    }

    /// Convert to SelectObjectsContext, panicking if wrong type.
    pub fn into_objects(self) -> SelectObjectsContext {
        match self {
            DecisionContext::SelectObjects(ctx) => ctx,
            _ => panic!("Expected SelectObjectsContext"),
        }
    }

    /// Convert to SelectOptionsContext, panicking if wrong type.
    pub fn into_options(self) -> SelectOptionsContext {
        match self {
            DecisionContext::SelectOptions(ctx) => ctx,
            _ => panic!("Expected SelectOptionsContext"),
        }
    }

    /// Convert to OrderContext, panicking if wrong type.
    pub fn into_order(self) -> OrderContext {
        match self {
            DecisionContext::Order(ctx) => ctx,
            _ => panic!("Expected OrderContext"),
        }
    }

    /// Convert to AttackersContext, panicking if wrong type.
    pub fn into_attackers(self) -> AttackersContext {
        match self {
            DecisionContext::Attackers(ctx) => ctx,
            _ => panic!("Expected AttackersContext"),
        }
    }

    /// Convert to BlockersContext, panicking if wrong type.
    pub fn into_blockers(self) -> BlockersContext {
        match self {
            DecisionContext::Blockers(ctx) => ctx,
            _ => panic!("Expected BlockersContext"),
        }
    }

    /// Convert to DistributeContext, panicking if wrong type.
    pub fn into_distribute(self) -> DistributeContext {
        match self {
            DecisionContext::Distribute(ctx) => ctx,
            _ => panic!("Expected DistributeContext"),
        }
    }

    /// Convert to ColorsContext, panicking if wrong type.
    pub fn into_colors(self) -> ColorsContext {
        match self {
            DecisionContext::Colors(ctx) => ctx,
            _ => panic!("Expected ColorsContext"),
        }
    }

    /// Convert to CountersContext, panicking if wrong type.
    pub fn into_counters(self) -> CountersContext {
        match self {
            DecisionContext::Counters(ctx) => ctx,
            _ => panic!("Expected CountersContext"),
        }
    }

    /// Convert to PartitionContext, panicking if wrong type.
    pub fn into_partition(self) -> PartitionContext {
        match self {
            DecisionContext::Partition(ctx) => ctx,
            _ => panic!("Expected PartitionContext"),
        }
    }

    /// Convert to ProliferateContext, panicking if wrong type.
    pub fn into_proliferate(self) -> ProliferateContext {
        match self {
            DecisionContext::Proliferate(ctx) => ctx,
            _ => panic!("Expected ProliferateContext"),
        }
    }

    /// Convert to PriorityContext, panicking if wrong type.
    pub fn into_priority(self) -> PriorityContext {
        match self {
            DecisionContext::Priority(ctx) => ctx,
            _ => panic!("Expected PriorityContext"),
        }
    }

    /// Convert to TargetsContext, panicking if wrong type.
    pub fn into_targets(self) -> TargetsContext {
        match self {
            DecisionContext::Targets(ctx) => ctx,
            _ => panic!("Expected TargetsContext"),
        }
    }

    pub fn into_mana_payment(self) -> ManaPaymentContext {
        match self {
            DecisionContext::ManaPayment(ctx) => ctx,
            _ => panic!("Expected ManaPaymentContext"),
        }
    }
}

/// Replace any structural rendering that reached a player-visible string.
///
/// The engine still keeps `Debug` fallbacks for effects, abilities, conditions
/// and values, and a card definition compiled without canonical text carries
/// one in `compiled_card_text` itself. Individual prompts phrase themselves
/// from card text where they can; this is the backstop that makes "a decision
/// never shows compiled structure" true no matter which path built the string.
fn scrub_compiled_structure(ctx: &mut DecisionContext) {
    fn scrub(text: &mut String, replacement: &str) {
        if looks_like_compiled_structure(text) {
            text.clear();
            text.push_str(replacement);
        }
    }

    fn scrub_hint(hint: &mut Option<String>) {
        if hint.as_deref().is_some_and(looks_like_compiled_structure) {
            *hint = None;
        }
    }

    match ctx {
        DecisionContext::Proliferate(ctx) => scrub_hint(&mut ctx.context_text),
        DecisionContext::Partition(ctx) => scrub_hint(&mut ctx.context_text),
        DecisionContext::Counters(ctx) => scrub_hint(&mut ctx.context_text),
        DecisionContext::Colors(ctx) => scrub_hint(&mut ctx.context_text),
        DecisionContext::Distribute(ctx) => scrub_hint(&mut ctx.context_text),
        DecisionContext::Boolean(ctx) => {
            scrub(&mut ctx.description, "Perform the effect");
            scrub_hint(&mut ctx.ui_hints.context_text);
            scrub_hint(&mut ctx.ui_hints.consequence_text);
        }
        DecisionContext::Number(ctx) => {
            scrub(&mut ctx.description, "Choose a number");
            scrub_hint(&mut ctx.ui_hints.context_text);
            scrub_hint(&mut ctx.ui_hints.consequence_text);
        }
        DecisionContext::TextInput(ctx) => {
            scrub(&mut ctx.description, "Choose a name");
            scrub_hint(&mut ctx.ui_hints.context_text);
            scrub_hint(&mut ctx.ui_hints.consequence_text);
        }
        DecisionContext::SelectObjects(ctx) => {
            scrub(&mut ctx.description, "Choose");
            scrub_hint(&mut ctx.ui_hints.context_text);
            scrub_hint(&mut ctx.ui_hints.consequence_text);
        }
        DecisionContext::SelectOptions(ctx) => {
            scrub(&mut ctx.description, "Choose");
            for (index, option) in ctx.options.iter_mut().enumerate() {
                scrub(&mut option.description, &format!("Option {}", index + 1));
            }
            scrub_hint(&mut ctx.ui_hints.context_text);
            scrub_hint(&mut ctx.ui_hints.consequence_text);
        }
        DecisionContext::Order(ctx) => {
            scrub_hint(&mut ctx.context_text);
            scrub(&mut ctx.description, "Choose an order");
            for (index, (_, label)) in ctx.items.iter_mut().enumerate() {
                scrub(label, &format!("Ability {}", index + 1));
            }
        }
        DecisionContext::Targets(ctx) => {
            scrub(&mut ctx.context, "Choose targets");
            scrub_hint(&mut ctx.ui_hints.context_text);
            scrub_hint(&mut ctx.ui_hints.consequence_text);
        }
        DecisionContext::ManaPayment(ctx) => {
            scrub(&mut ctx.subject, "Pay mana");
            scrub_hint(&mut ctx.ui_hints.context_text);
            scrub_hint(&mut ctx.ui_hints.consequence_text);
        }
        DecisionContext::Modes(_)
        | DecisionContext::HybridChoice(_)
        | DecisionContext::Attackers(_)
        | DecisionContext::Blockers(_)
        | DecisionContext::Priority(_) => {}
    }
}

pub fn enrich_display_hints(
    game: &crate::game_state::GameState,
    ctx: DecisionContext,
) -> DecisionContext {
    let mut ctx = add_display_hints(game, ctx);
    // Scrub last: the hints added above are themselves derived from text that
    // can carry a structural rendering.
    scrub_compiled_structure(&mut ctx);
    ctx
}

fn add_display_hints(game: &crate::game_state::GameState, ctx: DecisionContext) -> DecisionContext {
    let mut ctx = ctx;
    scrub_compiled_structure(&mut ctx);
    if let Some(choice) = game.resolving_choice() {
        choice.annotate(&mut ctx);
    }
    if let Some(text) = ctx.source().and_then(|source| game.resolving_mode_context(source))
        .filter(|text| !text.trim().is_empty())
    {
        ctx = ctx.with_context_text(text.to_string());
    }
    let source_text = ctx.context_text().map(str::to_string).or_else(|| {
        ctx.source()
            .and_then(|source| decision_source_text(game, source))
    });
    let Some(source_text) = source_text.filter(|text| !text.trim().is_empty()) else {
        return ctx;
    };

    let has_explicit_context = ctx.context_text().is_some();
    if !has_explicit_context {
        ctx = ctx.with_context_text(source_text.clone());
    }
    if ctx.consequence_text().is_some() {
        return ctx;
    }
    let Some((context_text, consequence_text)) = infer_follow_up_hints(&ctx, &source_text) else {
        return ctx;
    };
    if !has_explicit_context || ctx.context_text() == Some(source_text.as_str()) {
        ctx = ctx.with_context_text(context_text);
    }
    ctx.with_consequence_text(consequence_text)
}

pub fn decision_source_text(
    game: &crate::game_state::GameState,
    source: ObjectId,
) -> Option<String> {
    // Card text only. Both the cached text and the runtime fallback can hold a
    // structural rendering for a definition compiled without canonical text,
    // and a player must never be shown that.
    fn object_source_text(obj: &crate::object::Object) -> Option<String> {
        let cached_text = obj
            .compiled_card_text
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !looks_like_compiled_structure(line))
            .collect::<Vec<_>>();
        if !cached_text.is_empty() {
            return Some(cached_text.join("; "));
        }

        let lines = unprocessed_compiled_lines(&obj.to_card_definition())
            .into_iter()
            .filter(|line| !looks_like_compiled_structure(line))
            .collect::<Vec<_>>();
        (!lines.is_empty()).then(|| lines.join("; "))
    }

    if let Some(entry) = game
        .stack
        .iter()
        .rev()
        .find(|entry| entry.object_id == source)
    {
        if entry.is_ability {
            // A resolving ability is not a card, so quote the printed sentences
            // of the permanent it came from instead of its compiled program.
            return entry.ability_effects.as_ref().and_then(|effects| {
                crate::runtime_display::effect_sentences::effect_summary_text(
                    game,
                    entry
                        .source_snapshot
                        .as_ref()
                        .map_or(entry.object_id, |snapshot| snapshot.object_id),
                    entry.source_snapshot.as_ref(),
                    entry.ability_index,
                    effects.flattened_default_effects(),
                )
                .filter(|text| !text.trim().is_empty())
            });
        }
        return game.object(source).and_then(object_source_text);
    }

    game.object(source).and_then(object_source_text)
}

fn infer_follow_up_hints(ctx: &DecisionContext, source_text: &str) -> Option<(String, String)> {
    let prompt = ctx.prompt_text()?.trim();
    if prompt.is_empty() {
        return None;
    }
    let (context_text, consequence_text) = split_follow_up_clause(source_text)?;
    prompt_matches_follow_up_antecedent(prompt, &context_text)
        .then_some((context_text, consequence_text))
}

fn split_follow_up_clause(text: &str) -> Option<(String, String)> {
    let lower = text.to_ascii_lowercase();
    for marker in ["if you do, ", "when you do, "] {
        if let Some(idx) = lower.find(marker) {
            let context_text = text[..idx].trim().trim_end_matches('.').trim();
            let consequence_text = text[idx + marker.len()..].trim();
            if context_text.is_empty() || consequence_text.is_empty() {
                continue;
            }
            return Some((
                format!("{context_text}."),
                consequence_text.trim_end_matches('.').trim().to_string(),
            ));
        }
    }
    None
}

fn prompt_matches_follow_up_antecedent(prompt: &str, antecedent: &str) -> bool {
    let prompt = prompt.to_ascii_lowercase();
    let antecedent = antecedent.to_ascii_lowercase();
    [
        "discard",
        "sacrifice",
        "search",
        "exile",
        "return",
        "destroy",
        "draw",
        "reveal",
        "counter",
        "tap",
        "untap",
        "pay",
        "mill",
        "shuffle",
    ]
    .into_iter()
    .any(|keyword| prompt.contains(keyword) && antecedent.contains(keyword))
}

// ============================================================================
// Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mana_colors_description_states_total_mana() {
        // Black Lotus: one color picked for three mana.
        assert_eq!(
            mana_colors_description(3, true, false, None),
            "Add three mana of any one color"
        );
        assert_eq!(mana_colors_description(1, true, false, None), "Add one mana of any color");
        assert_eq!(
            mana_colors_description(4, false, false, Some(&[Color::Red, Color::White])),
            "Add four mana in any combination of {R} and/or {W}"
        );
        assert_eq!(
            mana_colors_description(2, true, false, Some(&[Color::Black, Color::Green])),
            "Add {B}{B} or {G}{G}"
        );
        assert_eq!(
            mana_colors_description(1, true, false, Some(&[Color::White, Color::Green])),
            "Add {W} or {G}"
        );
        assert_eq!(
            mana_colors_description(2, false, true, None),
            "Add two mana of different colors"
        );
        assert_eq!(mana_colors_description(12, true, false, Some(&[Color::Green])), "Add 12 {G}");
    }

    #[test]
    fn test_boolean_context() {
        let player = PlayerId::from_index(0);
        let ctx =
            BooleanContext::new(player, None, "draw a card").with_source_name("Wall of Omens");

        assert_eq!(ctx.description, "draw a card");
        assert_eq!(ctx.source_name, Some("Wall of Omens".to_string()));
        assert_eq!(ctx.ui_hints, DecisionUiHints::default());
    }

    #[test]
    fn test_number_context() {
        let player = PlayerId::from_index(0);
        let ctx = NumberContext::new(player, None, 0, 5, "Choose X");

        assert_eq!(ctx.min, 0);
        assert_eq!(ctx.max, 5);
        assert_eq!(ctx.ui_hints, DecisionUiHints::default());
    }

    #[test]
    fn test_select_objects_context() {
        let player = PlayerId::from_index(0);
        let candidates = vec![
            SelectableObject::new(ObjectId::from_raw(1), "Forest"),
            SelectableObject::new(ObjectId::from_raw(2), "Mountain"),
        ];
        let ctx = SelectObjectsContext::new(
            player,
            None,
            "Choose a land to sacrifice",
            candidates,
            1,
            Some(1),
        );

        assert_eq!(ctx.candidates.len(), 2);
        assert_eq!(ctx.min, 1);
        assert_eq!(ctx.max, Some(1));
        assert_eq!(ctx.ui_hints, DecisionUiHints::default());
    }

    #[test]
    fn test_partition_context_scry() {
        let player = PlayerId::from_index(0);
        let cards = vec![
            (ObjectId::from_raw(1), "Forest".to_string()),
            (ObjectId::from_raw(2), "Lightning Bolt".to_string()),
        ];
        let ctx = PartitionContext::scry(player, None, cards);

        assert!(ctx.description.contains("Scry 2"));
        assert_eq!(ctx.secondary_label, "bottom of library");
    }

    #[test]
    fn test_decision_context_conversions() {
        let player = PlayerId::from_index(0);
        let ctx = DecisionContext::Boolean(BooleanContext::new(player, None, "test"));

        let boolean = ctx.into_boolean();
        assert_eq!(boolean.description, "test");
    }

    #[test]
    fn enrich_display_hints_scrubs_compiled_structure_from_every_visible_string() {
        let game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let debug_text = r#"Effect(WithIdEffect { id: EffectId(0), effect: Effect(CopySpellEffect { copier: You }) })"#;

        let mut boolean = BooleanContext::new(alice, None, debug_text);
        boolean.ui_hints.context_text = Some(debug_text.to_string());
        boolean.ui_hints.consequence_text = Some(debug_text.to_string());
        let enriched =
            enrich_display_hints(&game, DecisionContext::Boolean(boolean)).into_boolean();
        assert_eq!(enriched.description, "Perform the effect");
        assert_eq!(enriched.ui_hints.context_text, None);
        assert_eq!(enriched.ui_hints.consequence_text, None);

        let options = DecisionContext::SelectOptions(SelectOptionsContext::new(
            alice,
            None,
            debug_text,
            vec![SelectableOption::new(0, debug_text)],
            1,
            1,
        ));
        let enriched = enrich_display_hints(&game, options).into_options();
        assert_eq!(enriched.description, "Choose");
        assert_eq!(enriched.options[0].description, "Option 1");

        let order = DecisionContext::Order(OrderContext::new(
            alice,
            None,
            debug_text,
            vec![(ObjectId::from_raw(1), debug_text.to_string())],
        ));
        let enriched = enrich_display_hints(&game, order).into_order();
        assert_eq!(enriched.description, "Choose an order");
        assert_eq!(enriched.items[0].1, "Ability 1");
    }

    #[test]
    fn decision_source_text_never_quotes_a_structural_text_box() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let definition = crate::cards::CardDefinitionBuilder::new(
            crate::ids::CardId::new(),
            "Uncompiled Source",
        )
        .card_types(vec![crate::types::CardType::Creature])
        .with_ability(crate::ability::flying())
        .build();
        let source = game.create_object_from_definition(
            &definition,
            PlayerId::from_index(0),
            crate::zone::Zone::Battlefield,
        );

        // A handwritten keyword ability renders as its printed text, which is
        // quotable. What must never reach a player is a compiled structure,
        // so that is what this checks — on both the cached text box and the
        // runtime fallback behind it.
        let quoted = decision_source_text(&game, source);
        assert!(
            quoted
                .as_deref()
                .is_none_or(|text| !looks_like_compiled_structure(text)),
            "{quoted:?}"
        );

        const STRUCTURAL: &str =
            "GrantAbility { filter: ObjectFilter { zone: Some(Battlefield) } }";
        game.object_mut(source).unwrap().compiled_card_text = STRUCTURAL.into();
        let quoted = decision_source_text(&game, source);
        assert_ne!(quoted.as_deref(), Some(STRUCTURAL));
        assert!(
            quoted
                .as_deref()
                .is_none_or(|text| !looks_like_compiled_structure(text)),
            "{quoted:?}"
        );
    }

    #[test]
    fn modal_context_is_retained_for_proliferate_choices() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let source = game.new_object_id();
        game.replace_resolving_mode_context(Some((source, "Proliferate.".into())));
        let ctx = DecisionContext::Proliferate(ProliferateContext::new(
            PlayerId::from_index(0), Some(source), Vec::new(), Vec::new(),
        ));
        let enriched = enrich_display_hints(&game, ctx);
        assert_eq!(enriched.context_text(), Some("Proliferate."));
    }

    #[test]
    fn enrich_display_hints_splits_if_you_do_follow_up_for_matching_prompt() {
        let game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let source = ObjectId::from_raw(1);
        let ctx = DecisionContext::SelectObjects(
            SelectObjectsContext::new(
                alice,
                Some(source),
                "Choose 1 card to discard",
                Vec::new(),
                1,
                Some(1),
            )
            .with_context_text(
                "When this creature enters, you may discard a card. If you do, search your library for a creature card, reveal it, put it into your hand, then shuffle.",
            ),
        );

        let enriched = enrich_display_hints(&game, ctx).into_objects();
        assert_eq!(
            enriched.ui_hints.context_text.as_deref(),
            Some("When this creature enters, you may discard a card.")
        );
        assert_eq!(
            enriched.ui_hints.consequence_text.as_deref(),
            Some(
                "search your library for a creature card, reveal it, put it into your hand, then shuffle"
            )
        );
    }

    #[test]
    fn enrich_display_hints_keeps_full_context_for_non_matching_follow_up_prompt() {
        let game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let source = ObjectId::from_raw(1);
        let ctx = DecisionContext::SelectObjects(
            SelectObjectsContext::new(
                alice,
                Some(source),
                "Search your library for a creature card",
                Vec::new(),
                1,
                Some(1),
            )
            .with_context_text(
                "When this creature enters, you may discard a card. If you do, search your library for a creature card, reveal it, put it into your hand, then shuffle.",
            ),
        );

        let enriched = enrich_display_hints(&game, ctx).into_objects();
        assert_eq!(
            enriched.ui_hints.context_text.as_deref(),
            Some(
                "When this creature enters, you may discard a card. If you do, search your library for a creature card, reveal it, put it into your hand, then shuffle."
            )
        );
        assert_eq!(enriched.ui_hints.consequence_text, None);
    }
}
