//! Public operation boundaries. A successful result reports whether the
//! operation committed. A suspended operation can be replayed from its input.
use super::{DecisionMaker, GameResult, GameState, LegalAction, ObjectId, PlayerId, Target};
use crate::decisions::context::DecisionContext;
use std::cell::Cell;
use std::time::Instant;

thread_local! {
    /// Optional cooperative wall-clock deadline for headless simulation loops.
    /// `None` (default) imposes zero syscalls and never interrupts gameplay.
    static TURN_DEADLINE: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// Set or clear the cooperative mid-turn deadline for the current thread.
pub fn set_turn_deadline(deadline: Option<Instant>) {
    TURN_DEADLINE.with(|slot| slot.set(deadline));
}

/// Returns the current thread-local cooperative deadline, if any.
#[inline]
pub fn current_turn_deadline() -> Option<Instant> {
    TURN_DEADLINE.with(Cell::get)
}

/// RAII guard that installs a scoped cooperative deadline for the current
/// thread and restores the previous deadline on drop. If an outer deadline is
/// already set and earlier, the earlier deadline is preserved so inner scopes
/// can never extend an outer game clock.
#[derive(Debug)]
pub struct ScopedTurnDeadline {
    prev: Option<Instant>,
}

impl ScopedTurnDeadline {
    /// Tightens the current thread's deadline to at most `Instant::now() + budget`.
    #[inline]
    pub fn new(budget: std::time::Duration) -> Self {
        let target = Instant::now().checked_add(budget);
        Self::from_deadline(target)
    }

    /// Tightens the current thread's deadline to at most `deadline` (if `Some`).
    #[inline]
    pub fn from_deadline(deadline: Option<Instant>) -> Self {
        let prev = TURN_DEADLINE.with(|slot| {
            let prev = slot.get();
            let effective = match (prev, deadline) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (Some(a), None) => Some(a),
                (None, Some(b)) => Some(b),
                (None, None) => None,
            };
            slot.set(effective);
            prev
        });
        Self { prev }
    }
}

impl Drop for ScopedTurnDeadline {
    #[inline]
    fn drop(&mut self) {
        TURN_DEADLINE.with(|slot| slot.set(self.prev));
    }
}

/// Runs `f` with a cooperative deadline tightened to at most `budget` from now.
/// Restores the previous deadline even if `f` panics.
#[inline]
pub fn with_scoped_deadline<R>(budget: std::time::Duration, f: impl FnOnce() -> R) -> R {
    let _guard = ScopedTurnDeadline::new(budget);
    f()
}

/// Returns `true` iff a thread deadline is set and has elapsed.
#[inline]
pub fn turn_deadline_exceeded() -> bool {
    TURN_DEADLINE.with(|slot| match slot.get() {
        Some(deadline) => Instant::now() >= deadline,
        None => false,
    })
}

#[inline]
pub(crate) fn check_turn_deadline() -> Result<(), super::GameLoopError> {
    if turn_deadline_exceeded() {
        Err(super::GameLoopError::DeadlineExceeded)
    } else {
        Ok(())
    }
}

/// Prompt captured from the decision service. Some hosts suspend for external
/// input (for example, opening hidden cards) without a player choice.
#[derive(Debug, Clone)]
pub enum PendingDecision {
    Choice(Box<DecisionContext>),
    External,
}

#[derive(Debug, Clone)]
#[must_use = "handle suspension and game termination before advancing the game"]
pub enum ExecutionProgress<T> {
    Complete(T),
    Pending(PendingDecision),
    GameOver(GameResult),
}

impl<T> ExecutionProgress<T> {
    pub fn is_pending(&self) -> bool {
        matches!(self, Self::Pending(_))
    }

    pub fn expect_pending(self) -> PendingDecision {
        match self {
            Self::Pending(prompt) => prompt,
            _ => panic!("operation did not suspend"),
        }
    }

    /// Use only for a synchronous driver whose decisions cannot suspend.
    pub fn expect_complete(self) -> T {
        match self {
            Self::Complete(value) => value,
            Self::Pending(_) => panic!("synchronous operation suspended"),
            Self::GameOver(result) => panic!("game ended during synchronous operation: {result:?}"),
        }
    }
}

/// Capture the first unanswered primitive, never a later provisional answer.
/// Wrapping a borrowed trait object keeps nested resolution monomorphic.
pub(super) struct DecisionCapture<'a> {
    inner: &'a mut dyn DecisionMaker,
    pending: Option<Box<DecisionContext>>,
}

impl<'a> DecisionCapture<'a> {
    pub(super) fn new(inner: &'a mut dyn DecisionMaker) -> Self {
        Self {
            inner,
            pending: None,
        }
    }

    /// Convert an unanswered legacy decision at a step boundary before any
    /// caller can mistake its provisional result for permission to advance.
    pub(super) fn step(
        &mut self,
        run: impl FnOnce(&mut Self) -> Result<super::GameProgress, super::GameLoopError>,
    ) -> Result<super::GameProgress, super::GameLoopError> {
        if let Some(prompt) = self.suspension() {
            return Ok(super::GameProgress::Suspended(prompt));
        }
        let result = run(self);
        if matches!(&result, Err(super::GameLoopError::ExecutionFailed(e)) if e.is_incomplete_execution())
        {
            return result;
        }
        match self.suspension() {
            Some(prompt) => Ok(super::GameProgress::Suspended(prompt)),
            None => result,
        }
    }

    pub(super) fn suspension(&mut self) -> Option<PendingDecision> {
        self.pending
            .take()
            .map(PendingDecision::Choice)
            .or_else(|| {
                self.inner
                    .awaiting_choice()
                    .then_some(PendingDecision::External)
            })
    }
}

// Each primitive is forwarded exactly once. Clone the prompt only when the
// host could not answer it. A nested decision never overwrites the first one.
macro_rules! capture_decisions {
    ($($method:ident($context:ident) -> $result:ty => $variant:ident;)*) => {$(
        fn $method(&mut self, game: &GameState, ctx: &crate::decisions::context::$context) -> $result {
            let answer = self.inner.$method(game, ctx);
            if self.pending.is_none() && self.inner.awaiting_choice() {
                self.pending = Some(Box::new(DecisionContext::$variant(ctx.clone())));
            }
            answer
        }
    )*};
}

impl DecisionMaker for DecisionCapture<'_> {
    fn answers_player_choices(&self) -> bool {
        self.inner.answers_player_choices()
    }

    fn planned_mana_output(
        &mut self,
        game: &GameState,
        choice: &crate::mana_payment::ManaProductionChoice,
    ) -> Result<Option<Vec<crate::mana::ManaSymbol>>, String> {
        self.inner.planned_mana_output(game, choice)
    }

    fn take_mana_replacement_witness(
        &mut self,
        game: &GameState,
        event: &crate::events::ManaAddedEvent,
    ) -> Result<Option<crate::mana_payment::ManaReplacementWitness>, String> {
        self.inner.take_mana_replacement_witness(game, event)
    }

    fn on_auto_pass(&mut self, game: &GameState, player: PlayerId) {
        self.inner.on_auto_pass(game, player)
    }

    fn before_priority_context(
        &mut self,
        game: &GameState,
        queue: &crate::triggers::TriggerQueue,
        state: &super::PriorityLoopState,
        ctx: &DecisionContext,
    ) {
        self.inner.before_priority_context(game, queue, state, ctx)
    }

    fn on_action_cancelled(&mut self, game: &GameState, reason: &str) {
        self.inner.on_action_cancelled(game, reason)
    }

    fn awaiting_choice(&self) -> bool {
        self.pending.is_some() || self.inner.awaiting_choice()
    }

    fn view_cards(
        &mut self,
        game: &GameState,
        viewer: PlayerId,
        cards: &[ObjectId],
        ctx: &crate::decisions::context::ViewCardsContext,
    ) {
        self.inner.view_cards(game, viewer, cards, ctx)
    }

    capture_decisions! {
        decide_boolean(BooleanContext) -> bool => Boolean;
        decide_number(NumberContext) -> u32 => Number;
        decide_objects(SelectObjectsContext) -> Vec<ObjectId> => SelectObjects;
        decide_options(SelectOptionsContext) -> Vec<usize> => SelectOptions;
        decide_mana_payment(ManaPaymentContext) -> crate::mana_payment::ManaPaymentResponse => ManaPayment;
        decide_text(TextInputContext) -> String => TextInput;
        decide_order(OrderContext) -> Vec<ObjectId> => Order;
        decide_attackers(AttackersContext) -> Vec<crate::decisions::spec::AttackerDeclaration> => Attackers;
        decide_blockers(BlockersContext) -> Vec<crate::decisions::spec::BlockerDeclaration> => Blockers;
        decide_distribute(DistributeContext) -> Vec<(Target, u32)> => Distribute;
        decide_colors(ColorsContext) -> Vec<crate::color::Color> => Colors;
        decide_counters(CountersContext) -> Vec<(crate::object::CounterType, u32)> => Counters;
        decide_partition(PartitionContext) -> Vec<ObjectId> => Partition;
        decide_proliferate(ProliferateContext) -> crate::decisions::specs::ProliferateResponse => Proliferate;
        decide_priority(PriorityContext) -> LegalAction => Priority;
        decide_targets(TargetsContext) -> Vec<Target> => Targets;
    }
}
