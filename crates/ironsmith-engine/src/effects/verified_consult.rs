//! Batched reveals for Verified-mode library consultations.
//!
//! "Reveal cards from the top of your library until ..." (Demonic
//! Consultation) used to suspend once per hidden card. Each suspension costs a
//! signed action, a reveal-token exchange and a quorum vote, and the engine
//! replays the whole resolution for every card.
//!
//! When the consultation reaches a card whose identity is still private, the
//! library owner instead gets up to two prompts:
//!
//! 1. A peek offer, when `verified_consult_peek_candidates` allows one. On
//!    yes, the owner privately looks at every library card nobody knew. That
//!    is an ordinary owner-only private view, so the transport fetches all of
//!    its reveal tokens in one batch, and peers hand them out only because
//!    their own replay of this answer shows the view.
//! 2. A reveal of the next run of private cards from the top, in one answer.
//!    The prompt carries a suggested length: the earliest point where the
//!    consultation could stop, given what the deciding engine knows. After a
//!    peek the owner's engine knows the hit; otherwise this is the guaranteed
//!    minimum. Every peer checks that the answer is a top run and that the
//!    consultation stopped on its last card, so revealing past the stopping
//!    point is rejected as a cheat.
//!
//! After a peek, the peeked cards still hidden in the library are
//! re-randomized around the kept cards before anyone gets another prompt.
//!
//! Exile and mill consultations ("exile cards from the top of your library
//! until ...", "mill cards until ...") batch the same way: the run is opened
//! publicly first, then each card moves as an ordinary zone change with its
//! identity already known. Without this, those moves ran on placeholders that
//! never match, so the action's preview asked to open the whole library. A
//! moved card can leave the process early (a self-replacement such as
//! "shuffle it into its owner's library instead", a prevented move), so:
//!
//! - a run ends at any card the deciding engine cannot see, and at any card
//!   that is the source of a zone-change replacement;
//! - while a zone-change replacement from a public source could apply, there
//!   is no peek and a run is one card. Only public sources count, so every
//!   peer takes the same branch.
//!
//! Every peer checks that each opened card is one the process went on to
//! consult (the cards it tried to reveal, exile or mill).
//!
//! Tainted Pact-style "you may" processes keep their card-by-card flow.
use crate::decision::FallbackStrategy;
use crate::decisions::context::{DecisionContext, SelectionRevealPolicy, VerifiedConsultHint};
use crate::decisions::spec::{DecisionPrimitive, DecisionSpec};
use crate::decisions::specs::{ChooseObjectsSpec, MaySpec};
use crate::effects::consult_helpers::{LibraryConsultMode, LibraryConsultStopRule};
use crate::effects::{ExecutionContext, ExecutionError};
use crate::events::EventKind;
use crate::game_state::GameState;
use crate::ids::{ObjectId, PlayerId};
use crate::snapshot::ObjectSnapshot;
use crate::zone::Zone;
use std::collections::HashSet;

pub(crate) const PEEK_DESCRIPTION: &str =
    "look through your library privately so all the cards to reveal go in one step? Faster when you expect to reveal many cards; the cards you see that stay in your library are shuffled afterward";
pub(crate) const REVEAL_PREFIX_DESCRIPTION: &str = "Reveal consulted cards from the top of your library";

/// Progress of a consultation when a batch is requested.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct ConsultProgress {
    pub matched: usize,
    pub matched_mana_value: u32,
    pub exposed: usize,
}

/// Per-execution state. Replays rebuild it from the same answers.
#[derive(Debug)]
pub(crate) struct VerifiedConsultBatch {
    /// Exile and mill consultations move each consulted card.
    moves_cards: bool,
    peek_offered: bool,
    peeked: Vec<ObjectId>,
    opened: Vec<ObjectId>,
}

/// Outcome of [`VerifiedConsultBatch::open_next`].
pub(crate) enum BatchStep {
    /// The decision maker is waiting for an answer.
    Suspended,
    /// The run was opened publicly; the consultation may continue.
    Opened,
}

impl VerifiedConsultBatch {
    pub(crate) fn new(mode: LibraryConsultMode) -> Self {
        Self {
            moves_cards: mode != LibraryConsultMode::Reveal,
            peek_offered: false,
            peeked: Vec::new(),
            opened: Vec::new(),
        }
    }

    /// Called when the consultation reaches `remaining[0]`, a card whose
    /// identity is private and was not opened by an earlier batch.
    pub(crate) fn open_next(
        &mut self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
        owner: PlayerId,
        remaining: &[ObjectId],
        stop_rule: &LibraryConsultStopRule,
        progress: ConsultProgress,
        is_match: &mut dyn FnMut(&crate::object::Object, &GameState) -> bool,
    ) -> Result<BatchStep, ExecutionError> {
        // Public state only: every peer decides this branch the same way.
        let single_card = self.moves_cards && public_move_replacement_may_apply(game, ctx);
        if !self.peek_offered {
            self.peek_offered = true;
            let peekable = if single_card {
                None
            } else {
                game.verified_consult_peek_candidates(owner)
            };
            if let Some(peekable) = peekable {
                let spec = PeekOfferSpec {
                    inner: MaySpec::new(ctx.source, PEEK_DESCRIPTION),
                    cards: peekable.len(),
                };
                let accepted = crate::decisions::make_decision(
                    game,
                    &mut *ctx.decision_maker,
                    owner,
                    Some(ctx.source),
                    spec,
                );
                if ctx.decision_maker.awaiting_choice() {
                    return Ok(BatchStep::Suspended);
                }
                if accepted {
                    // CR 722.4: whoever controls the owner sees what the owner
                    // sees.
                    for viewer in game.private_information_viewers_for(owner, Zone::Library) {
                        let view = crate::decisions::context::ViewCardsContext::new(
                            viewer,
                            owner,
                            Some(ctx.source),
                            Zone::Library,
                            "Look through your library for a consultation",
                        )
                        .audit_only();
                        ctx.decision_maker.view_cards(game, viewer, &peekable, &view);
                        if ctx.decision_maker.awaiting_choice() {
                            return Ok(BatchStep::Suspended);
                        }
                    }
                    self.peeked = peekable;
                }
            }
        }

        let mut candidates: Vec<ObjectId> = remaining
            .iter()
            .copied()
            .filter(|id| game.hidden_identity_is_private(*id) && !self.opened.contains(id))
            .collect();
        if candidates.is_empty() {
            return Ok(BatchStep::Opened);
        }
        if single_card {
            candidates.truncate(1);
        }
        // Read after the peek, which may have shown this engine the cards.
        let run_breaks = if self.moves_cards {
            RunBreaks::Moves(replacement_sources(game))
        } else {
            RunBreaks::Reveals
        };
        let suggested_count = suggested_prefix(
            game,
            remaining,
            &candidates,
            stop_rule,
            progress,
            &run_breaks,
            is_match,
        );
        let spec = RevealPrefixSpec {
            inner: ChooseObjectsSpec::new(
                ctx.source,
                REVEAL_PREFIX_DESCRIPTION,
                candidates.clone(),
                1,
                Some(candidates.len()),
            )
            .require_explicit_choice()
            .with_selection_reveal_policy(SelectionRevealPolicy::Public),
            suggested_count,
            peeked: !self.peeked.is_empty(),
        };
        let chosen: Vec<ObjectId> = crate::decisions::make_decision(
            game,
            &mut *ctx.decision_maker,
            owner,
            Some(ctx.source),
            spec,
        );
        if ctx.decision_maker.awaiting_choice() {
            return Ok(BatchStep::Suspended);
        }
        let count = chosen.len();
        let mut sorted = chosen.clone();
        sorted.sort_unstable();
        sorted.dedup();
        let mut expected = candidates.get(..count).map(<[_]>::to_vec).unwrap_or_default();
        expected.sort_unstable();
        if count == 0 || sorted != expected {
            return Err(ExecutionError::IncompleteEvidence(
                "consulted cards must be revealed as a run from the top of the library".into(),
            ));
        }
        let run = &candidates[..count];
        if run.iter().any(|id| game.is_hidden_card_placeholder(*id)) {
            return Err(ExecutionError::IncompleteEvidence(
                "a mandatory public reveal lacks an authenticated selected identity".into(),
            ));
        }
        game.mark_hidden_cards_publicly_revealed(run);
        self.opened.extend_from_slice(run);
        Ok(BatchStep::Opened)
    }

    /// Called once the consultation stops. `consulted` is every library card
    /// it went on to reveal, exile or mill (attempted, for a move that a
    /// replacement changed or prevented), in order.
    pub(crate) fn finish(
        self,
        game: &mut GameState,
        owner: PlayerId,
        consulted: &[ObjectId],
    ) -> Result<(), ExecutionError> {
        if self.opened.iter().any(|id| !consulted.contains(id)) {
            return Err(ExecutionError::IncompleteEvidence(
                "a batched consultation revealed cards past its stopping point".into(),
            ));
        }
        if !self.peeked.is_empty() {
            game.rerandomize_after_verified_consult_peek(owner, &self.peeked)
                .map_err(ExecutionError::InternalError)?;
        }
        Ok(())
    }
}

/// Where a run must end besides the consultation's own stop.
enum RunBreaks {
    /// Revealing leaves every card in place.
    Reveals,
    /// Moving a card may end the process early or reorder the library: a run
    /// ends at a card this engine cannot see and at a card that is the source
    /// of a zone-change replacement. `None`: the sources are unknown, so every
    /// card ends a run.
    Moves(Option<HashSet<ObjectId>>),
}

impl RunBreaks {
    fn ends_run_at(&self, game: &GameState, id: ObjectId) -> bool {
        match self {
            Self::Reveals => false,
            Self::Moves(None) => true,
            Self::Moves(Some(sources)) => {
                game.is_hidden_card_placeholder(id) || sources.contains(&id)
            }
        }
    }
}

/// Whether a zone-change replacement from a public source could change a
/// consulted card's move. Such a replacement may prevent the move, send the
/// card to a hidden zone or rewrite what follows, so the consultation opens
/// one card at a time. Replacements whose source is a private card are left
/// out: only some peers can see them, and this branch must be the same on
/// every peer. A card in the run that is such a source ends its run instead
/// (see [`RunBreaks`]).
fn public_move_replacement_may_apply(game: &GameState, ctx: &ExecutionContext) -> bool {
    if !ctx.additional_replacement_effects_snapshot().is_empty() {
        return true;
    }
    let Ok(query) = game.continuous_query_snapshot() else {
        return true;
    };
    let manager = &query.effect_store.replacement_effects;
    let registered = manager.effects();
    manager
        .event_kind_candidates(EventKind::ZoneChange)
        .iter()
        .map(|&position| registered[position as usize].source)
        .any(|source| {
            query.object(source).is_none_or(|object| {
                object.zone.is_public() && !query.hidden_identity_is_private(source)
            })
        })
}

/// Every object this engine sees as the source of a zone-change replacement.
fn replacement_sources(game: &GameState) -> Option<HashSet<ObjectId>> {
    let query = game.continuous_query_snapshot().ok()?;
    let manager = &query.effect_store.replacement_effects;
    let registered = manager.effects();
    Some(
        manager
            .event_kind_candidates(EventKind::ZoneChange)
            .iter()
            .map(|&position| registered[position as usize].source)
            .collect(),
    )
}

/// The earliest point the consultation could stop. A card this engine cannot
/// see is assumed to match, so the run never extends past a real stop.
fn suggested_prefix(
    game: &GameState,
    remaining: &[ObjectId],
    candidates: &[ObjectId],
    stop_rule: &LibraryConsultStopRule,
    progress: ConsultProgress,
    run_breaks: &RunBreaks,
    is_match: &mut dyn FnMut(&crate::object::Object, &GameState) -> bool,
) -> usize {
    let required = stop_rule.required_matches() as usize;
    let max_exposed = match stop_rule {
        LibraryConsultStopRule::FirstMatchOrExposedCount(count) => Some(*count as usize),
        _ => None,
    };
    let mut matched = progress.matched;
    let mut mana_value = progress.matched_mana_value;
    let mut exposed = progress.exposed;
    let mut count = 0usize;
    for &id in remaining {
        if candidates.contains(&id) {
            count += 1;
        }
        exposed += 1;
        let Some(object) = game.object(id) else {
            break;
        };
        if game.is_hidden_card_placeholder(id) {
            matched += 1;
            if matches!(stop_rule, LibraryConsultStopRule::TotalManaValue(_)) || matched >= required {
                break;
            }
        } else if is_match(object, game) {
            matched += 1;
            mana_value = mana_value.saturating_add(ObjectSnapshot::from_object(object, game).mana_value());
            if matched >= required
                || matches!(stop_rule, LibraryConsultStopRule::TotalManaValue(threshold) if mana_value >= *threshold)
            {
                break;
            }
        }
        if max_exposed.is_some_and(|maximum| exposed >= maximum)
            || run_breaks.ends_run_at(game, id)
        {
            break;
        }
    }
    count.max(1)
}

#[derive(Debug)]
struct PeekOfferSpec {
    inner: MaySpec,
    cards: usize,
}

impl DecisionSpec for PeekOfferSpec {
    type Response = bool;

    fn description(&self) -> String {
        self.inner.description()
    }

    fn primitive(&self) -> DecisionPrimitive {
        self.inner.primitive()
    }

    fn default_response(&self, _strategy: FallbackStrategy) -> bool {
        // Accepting loses a few hundred milliseconds on a short reveal and
        // saves seconds on a long one; the owner's client accepts unasked.
        true
    }

    fn build_context(
        &self,
        player: PlayerId,
        source: Option<ObjectId>,
        game: &GameState,
    ) -> DecisionContext {
        let mut context = self.inner.build_context(player, source, game);
        if let DecisionContext::Boolean(boolean) = &mut context {
            boolean.ui_hints.verified_consult =
                Some(VerifiedConsultHint::PeekOffer { cards: self.cards });
        }
        context
    }
}

#[derive(Debug)]
struct RevealPrefixSpec {
    inner: ChooseObjectsSpec,
    suggested_count: usize,
    peeked: bool,
}

impl DecisionSpec for RevealPrefixSpec {
    type Response = Vec<ObjectId>;

    fn description(&self) -> String {
        self.inner.description()
    }

    fn primitive(&self) -> DecisionPrimitive {
        self.inner.primitive()
    }

    fn default_response(&self, _strategy: FallbackStrategy) -> Vec<ObjectId> {
        self.inner.candidates.iter().copied().take(self.suggested_count).collect()
    }

    fn build_context(
        &self,
        player: PlayerId,
        source: Option<ObjectId>,
        game: &GameState,
    ) -> DecisionContext {
        let mut context = self.inner.build_context(player, source, game);
        if let DecisionContext::SelectObjects(objects) = &mut context {
            objects.ui_hints.verified_consult = Some(VerifiedConsultHint::RevealPrefix {
                suggested_count: self.suggested_count,
                peeked: self.peeked,
            });
        }
        context
    }
}
