//! Resumable exact mana search. A suspended query is never cached as unpayable.
use super::*;
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};

/// Work chunk for synchronous finite-source queries, not a legality cutoff.
const SYNC_SEARCH_NODE_CHUNK: usize = 65_536;

#[derive(Debug, Clone)]
struct Node {
    pip: usize,
    pool: crate::player::ManaPool,
    snow: crate::player::ManaPool,
    used: Vec<bool>,
    life: u32,
}

/// Sources that are interchangeable for this query: same outputs, same snow
/// provenance, same spending policy. Only one member of a class needs to branch
/// at any node, so the classes are computed once per query instead of rescanned
/// for every source at every node expansion.
#[derive(Debug, Clone)]
struct SourceClasses {
    /// Member source indices, ascending, one entry per class.
    classes: Vec<Vec<usize>>,
}

impl SourceClasses {
    fn build(
        sources: &[AvailableManaSource],
        source_policies: &[crate::player::ManaSpendPolicy],
    ) -> Self {
        let mut classes: Vec<Vec<usize>> = Vec::new();
        for index in 0..sources.len() {
            let existing = classes.iter_mut().find(|members| {
                let first = members[0];
                sources[first].outputs == sources[index].outputs
                    && sources[first].from_snow_source == sources[index].from_snow_source
                    && source_policies[first] == source_policies[index]
            });
            match existing {
                Some(members) => members.push(index),
                None => classes.push(vec![index]),
            }
        }
        Self { classes }
    }

    /// The canonical branch candidates for a node: the lowest-indexed unused
    /// member of each class, in descending index order so the depth-first
    /// preference matches the original per-source scan.
    fn representatives(&self, used: &[bool], out: &mut Vec<usize>) {
        out.clear();
        for members in &self.classes {
            if let Some(index) = members.iter().copied().find(|index| !used[*index]) {
                out.push(index);
            }
        }
        out.sort_unstable_by(|a, b| b.cmp(a));
    }
}

/// Every input the search reads. Held owned so a lookup compares exactly, with
/// no formatted string key and no chance of a hash collision deciding
/// payability.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ManaQuery {
    pips: Vec<Vec<ManaSymbol>>,
    pool: crate::player::ManaPool,
    snow: crate::player::ManaPool,
    sources: Vec<AvailableManaSource>,
    max_life: u32,
    policy: crate::player::ManaSpendPolicy,
    source_policies: Vec<crate::player::ManaSpendPolicy>,
}

/// A borrowed view of the same inputs, so the hot lookup path hashes and
/// compares without cloning anything.
#[derive(Clone, Copy)]
struct ManaQueryRef<'a> {
    pips: &'a [Vec<ManaSymbol>],
    pool: &'a crate::player::ManaPool,
    snow: &'a crate::player::ManaPool,
    sources: &'a [AvailableManaSource],
    max_life: u32,
    policy: &'a crate::player::ManaSpendPolicy,
    source_policies: &'a [crate::player::ManaSpendPolicy],
}

fn hash_pool<H: Hasher>(pool: &crate::player::ManaPool, state: &mut H) {
    // Hash as the historical u32 fields whenever the amount fits.
    for amount in [pool.white, pool.blue, pool.black, pool.red, pool.green, pool.colorless] {
        match u32::try_from(amount) {
            Ok(amount) => amount.hash(state),
            Err(_) => amount.hash(state),
        }
    }
}

fn hash_policy<H: Hasher>(policy: &crate::player::ManaSpendPolicy, state: &mut H) {
    policy.mode.hash(state);
    policy.any_color_mana_symbols.hash(state);
    policy.other_mana_only_as_colorless.hash(state);
    policy.symbol_as_symbol.hash(state);
}

fn hash_source<H: Hasher>(source: &AvailableManaSource, state: &mut H) {
    source.source_id.hash(state);
    source.outputs.hash(state);
    source.from_snow_source.hash(state);
}

impl ManaQueryRef<'_> {
    fn digest(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.pips.hash(&mut hasher);
        hash_pool(self.pool, &mut hasher);
        hash_pool(self.snow, &mut hasher);
        self.sources.len().hash(&mut hasher);
        for source in self.sources {
            hash_source(source, &mut hasher);
        }
        self.max_life.hash(&mut hasher);
        hash_policy(self.policy, &mut hasher);
        for policy in self.source_policies {
            hash_policy(policy, &mut hasher);
        }
        hasher.finish()
    }

    fn matches(&self, owned: &ManaQuery) -> bool {
        self.max_life == owned.max_life
            && self.pips == owned.pips.as_slice()
            && self.pool == &owned.pool
            && self.snow == &owned.snow
            && self.policy == &owned.policy
            && self.sources == owned.sources.as_slice()
            && self.source_policies == owned.source_policies.as_slice()
    }

    fn to_owned_query(self) -> ManaQuery {
        ManaQuery {
            pips: self.pips.to_vec(),
            pool: self.pool.clone(),
            snow: self.snow.clone(),
            sources: self.sources.to_vec(),
            max_life: self.max_life,
            policy: self.policy.clone(),
            source_policies: self.source_policies.to_vec(),
        }
    }
}

#[derive(Debug, Clone)]
struct Search {
    frontier: Vec<Node>,
    seen: HashSet<(ManaPaymentSearchKey, Vec<bool>)>,
    result: Option<bool>,
    classes: SourceClasses,
}

/// A fact about the analysis snapshot that does not depend on the mana search.
/// The session is installed only while a sliced analysis runs against an owned,
/// immutable `GameState`, so an entry stays valid for the life of the job and
/// is dropped with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct SnapshotFactKey {
    pub(crate) kind: SnapshotFactKind,
    pub(crate) object: ObjectId,
    pub(crate) player: PlayerId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum SnapshotFactKind {
    CastTargetLegality,
}

/// The rest of the memo key, compared exactly rather than hashed, so two
/// casting methods for the same card can never share an entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SnapshotFactContext {
    pub(crate) casting_method: crate::alternative_cast::CastingMethod,
    pub(crate) mana_cost: Option<crate::mana::ManaCost>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
enum PaymentQueryContext {
    #[default]
    Root,
    ContinuousCheckedRoot,
    ProposedSpellRoot(ObjectId),
    ProposedSpellCheckedRoot(ObjectId),
    DeclaredCastRoot(ObjectId, crate::alternative_cast::CastingMethod, crate::cost::OptionalCostsPaid),
    DeclaredCastCheckedRoot(ObjectId, crate::alternative_cast::CastingMethod, crate::cost::OptionalCostsPaid),
}

/// Everything a cast payment proposal is built from, besides the game it is
/// built on (the session's root or its checked query, named by `context`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ProposalKey {
    context: PaymentQueryContext,
    caster: PlayerId,
    spell: ObjectId,
    method: crate::alternative_cast::CastingMethod,
    /// The session already identifies its immutable root. A face
    /// derived from that root by the keyed method needs no extra key.
    /// An independently supplied face must still compare in full.
    face: Option<String>,
}

/// A proposed-spell game built from the session's immutable root. A menu is
/// enumerated again on every slice of its analysis, and each pass asked for
/// the same proposal several times per card; every request copied the game
/// and refreshed the copy.
///
/// A proposal is a whole refreshed game, and a wide board has one analysis
/// session per card, so what stays alive between slices is capped across all
/// sessions (`MAX_PROPOSALS_BETWEEN_SLICES`). The cap only decides how often a
/// proposal is rebuilt, never what a query answers.
#[derive(Debug)]
pub(super) struct RetainedProposal {
    key: ProposalKey,
    game: Box<GameState>,
}

static LIVE_PROPOSALS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
const MAX_PROPOSALS_BETWEEN_SLICES: usize = 8;
const MAX_PROPOSALS_PER_SESSION: usize = 4;

impl RetainedProposal {
    pub(super) fn game(&self) -> &GameState { &self.game }
}

impl Drop for RetainedProposal {
    fn drop(&mut self) {
        LIVE_PROPOSALS.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
    }
}

/// The key for a proposal built on `game`, when `game` is the game the
/// installed session is bound to. Any other game has no retained proposals.
pub(super) fn proposal_key(
    game: &GameState, caster: PlayerId, spell: ObjectId,
    method: &crate::alternative_cast::CastingMethod, supplied_face: Option<&crate::object::Object>,
) -> Option<ProposalKey> {
    let context = SESSION.with(|slot| {
        let slot = slot.borrow();
        let session = slot.as_ref()?;
        (session.bound_root.is_some()
            && session.active_root == Some(game as *const GameState as usize)
            && matches!(session.active_context, PaymentQueryContext::Root | PaymentQueryContext::ContinuousCheckedRoot))
        .then(|| session.active_context.clone())
    })?;
    Some(ProposalKey { context, caster, spell, method: method.clone(), face: supplied_face.map(|face| format!("{face:?}")) })
}

/// Remove the retained proposal for `key`; the caller hands it back with
/// `retain_proposal` once it has been read. Nothing borrows the session while
/// the proposal is in use, so nested queries can use the session freely.
pub(super) fn take_proposal(key: &ProposalKey) -> Option<RetainedProposal> {
    SESSION.with(|slot| {
        let mut slot = slot.borrow_mut();
        let session = slot.as_mut()?;
        let index = session.proposals.iter().position(|proposal| proposal.key == *key)?;
        Some(session.proposals.swap_remove(index))
    })
}

pub(super) fn new_proposal(key: ProposalKey, game: GameState) -> Option<RetainedProposal> {
    SESSION.with(|slot| {
        let mut slot = slot.borrow_mut();
        slot.as_mut()?;
        LIVE_PROPOSALS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Some(RetainedProposal { key, game: Box::new(game) })
    })
}

pub(super) fn retain_proposal(root: &GameState, proposal: RetainedProposal) {
    SESSION.with(|slot| {
        if let Some(session) = slot.borrow_mut().as_mut()
            && session.active_root == Some(root as *const GameState as usize)
            && session.active_context == proposal.key.context
        {
            if session.proposals.len() >= MAX_PROPOSALS_PER_SESSION {
                session.proposals.remove(0);
            }
            session.proposals.push(proposal);
        }
    });
}

#[derive(Debug)]
enum PaymentSearch {
    Running(Box<crate::mana_payment::ManaPaymentAnalysis>),
    Finished(Result<(), crate::mana_payment::ManaPaymentFailure>),
}

/// Owned by a single immutable priority snapshot. Completed queries are reused
/// across menu passes; unfinished queries retain their frontier without restart.
#[derive(Debug, Default)]
pub struct ManaAnalysisSession {
    searches: HashMap<u64, Vec<(ManaQuery, Search)>>,
    facts: HashMap<SnapshotFactKey, Vec<(SnapshotFactContext, bool)>>,
    payment_searches: Vec<(PaymentQueryContext, crate::mana_payment::ManaPaymentRequest, PaymentSearch)>,
    root_facts: Vec<(PaymentQueryContext, RootFacts)>,
    proposals: Vec<RetainedProposal>,
    /// Identity checks only: these addresses are never dereferenced. The owner
    /// must retain its immutable snapshot for the session's lifetime.
    bound_root: Option<usize>,
    active_root: Option<usize>,
    active_context: PaymentQueryContext,
    remaining: usize,
    pending: bool,
    /// An incomplete calculation is not evidence that a payment is illegal.
    failure: Option<crate::effects::ExecutionError>,
    /// Incremented whenever a query suspends, so a caller can tell whether the
    /// work it just ran was complete or provisional.
    suspensions: u64,
    /// Node pops consumed by the most recent slice.
    last_slice_nodes: usize,
    /// A priority-menu session: affordability is a negative-only bound.
    bound_payments: bool,
    /// This slice resumes a session that an earlier slice left suspended.
    resumed_after_suspension: bool,
}

thread_local! {
    static ASSUME_MANA_FOR_PRESENTATION: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(crate) fn mana_payment_is_assumed() -> bool {
    ASSUME_MANA_FOR_PRESENTATION.with(|value| value.get())
}

/// Recompute current timing, targets and non-mana costs without an affordability
/// search. These candidates may start an announcement; payment remains an
/// independently validated step before the action can complete.
pub(crate) fn with_assumed_mana_for_presentation<T>(compute: impl FnOnce() -> T) -> T {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) { ASSUME_MANA_FOR_PRESENTATION.with(|value| value.set(self.0)); }
    }
    let _restore = Restore(ASSUME_MANA_FOR_PRESENTATION.with(|value| value.replace(true)));
    compute()
}

thread_local! {
    static SESSION: RefCell<Option<ManaAnalysisSession>> = const { RefCell::new(None) };
}

impl ManaAnalysisSession {
    /// A session for a priority menu. The menu does not prove payments:
    /// announcing an action validates its payment authoritatively, so the
    /// menu only leaves out what certainly cannot be paid. Every other
    /// session keeps the exact, resumable search.
    pub fn menu_bound() -> Self {
        Self { bound_payments: true, ..Self::default() }
    }

    pub fn run<T>(&mut self, budget: usize, compute: impl FnOnce() -> T) -> (T, bool) {
        self.run_with_root(None, budget, compute)
    }

    /// Bind full payment queries to this exact immutable game. Hypothetical
    /// clones cannot reuse its frontier, even if their payment requests match.
    pub fn run_for_game<T>(&mut self, game: &GameState, budget: usize, compute: impl FnOnce() -> T) -> (T, bool) {
        self.run_with_root(Some(game as *const GameState as usize), budget, compute)
    }

    fn run_with_root<T>(&mut self, root: Option<usize>, budget: usize, compute: impl FnOnce() -> T) -> (T, bool) {
        if root.is_some() && self.bound_root != root {
            let bound_payments = self.bound_payments;
            *self = Self::default();
            self.bound_payments = bound_payments;
            self.bound_root = root;
        }
        self.active_root = root;
        self.active_context = PaymentQueryContext::Root;
        struct Restore<'a>(&'a mut ManaAnalysisSession);
        impl Drop for Restore<'_> {
            fn drop(&mut self) {
                *self.0 = SESSION.with(|slot| slot.borrow_mut().take().unwrap());
            }
        }
        let budget = budget.max(1);
        self.remaining = budget;
        self.pending = false;
        self.resumed_after_suspension = self.suspensions > 0;
        SESSION.with(|slot| {
            assert!(slot.borrow().is_none(), "nested mana analysis session");
            *slot.borrow_mut() = Some(std::mem::take(self));
        });
        let restore = Restore(self);
        let result = compute();
        let complete = SESSION.with(|slot| {
            let mut slot = slot.borrow_mut();
            let session = slot.as_mut().unwrap();
            session.last_slice_nodes = budget.saturating_sub(session.remaining);
            !session.pending && session.failure.is_none()
        });
        drop(restore);
        self.active_root = None;
        if LIVE_PROPOSALS.load(std::sync::atomic::Ordering::Relaxed) > MAX_PROPOSALS_BETWEEN_SLICES {
            self.proposals.clear();
        }
        (result, complete)
    }

    /// A terminal calculation failure for this immutable analysis job. Callers
    /// must surface it instead of publishing a complete or negative menu.
    pub fn failure(&self) -> Option<&crate::effects::ExecutionError> { self.failure.as_ref() }

    /// Node pops the last slice actually consumed. A slice that returns fewer
    /// nodes than its budget was limited by the fixed cost of re-enumerating
    /// the menu, not by the search, which is what the scheduler needs to know
    /// to size the next slice.
    pub fn last_slice_nodes(&self) -> usize {
        self.last_slice_nodes
    }
}

/// A nested query from a bound cast proposal must not reuse that
/// proposal's address as the identity of an independent checked view.
pub(crate) fn can_lend_checked_root(game: &GameState) -> bool {
    SESSION.with(|slot| {
        slot.borrow().as_ref().is_none_or(|session| {
            session.active_root != Some(game as *const GameState as usize)
                || session.active_context == PaymentQueryContext::Root
        })
    })
}

/// The legal-action boundary has just successfully computed this exact
/// continuous-query snapshot from the immutable root. Give that deterministic
/// view its own cache namespace; no arbitrary hypothetical clone is admitted.
pub(crate) fn with_checked_query<T>(root: &GameState, checked: &GameState, compute: impl FnOnce() -> T) -> T {
    let previous = SESSION.with(|slot| {
        let mut slot = slot.borrow_mut();
        let session = slot.as_mut()?;
        if session.active_root != Some(root as *const GameState as usize)
            || session.active_context != PaymentQueryContext::Root { return None; }
        let previous = (session.active_root, session.active_context.clone());
        session.active_root = Some(checked as *const GameState as usize);
        session.active_context = PaymentQueryContext::ContinuousCheckedRoot;
        Some(previous)
    });
    struct Restore(Option<(Option<usize>, PaymentQueryContext)>);
    impl Drop for Restore {
        fn drop(&mut self) {
            if let Some((root, context)) = self.0.take() {
                SESSION.with(|slot| {
                    if let Some(session) = slot.borrow_mut().as_mut() {
                        session.active_root = root;
                        session.active_context = context;
                    }
                });
            }
        }
    }
    let _restore = Restore(previous);
    compute()
}

/// The casting boundary changes only this proposed spell's zone to Stack.
/// Bind that deterministic view separately from root and continuous-check
/// queries. Other hypothetical games remain outside the resumable session.
pub(super) fn with_proposed_spell<T>(
    root: &GameState, proposed: &GameState, spell: ObjectId, compute: impl FnOnce() -> T,
) -> T {
    let previous = SESSION.with(|slot| {
        let mut slot = slot.borrow_mut();
        let session = slot.as_mut()?;
        if session.active_root != Some(root as *const GameState as usize) { return None; }
        let context = match session.active_context.clone() {
            PaymentQueryContext::Root => PaymentQueryContext::ProposedSpellRoot(spell),
            PaymentQueryContext::ContinuousCheckedRoot => PaymentQueryContext::ProposedSpellCheckedRoot(spell),
            _ => return None,
        };
        let previous = (session.active_root, session.active_context.clone());
        session.active_root = Some(proposed as *const GameState as usize);
        session.active_context = context;
        Some(previous)
    });
    struct Restore(Option<(Option<usize>, PaymentQueryContext)>);
    impl Drop for Restore {
        fn drop(&mut self) {
            if let Some((root, context)) = self.0.take() {
                SESSION.with(|slot| {
                    if let Some(session) = slot.borrow_mut().as_mut() {
                        session.active_root = root;
                        session.active_context = context;
                    }
                });
            }
        }
    }
    let _restore = Restore(previous);
    compute()
}

/// Capture the first failed calculation, including while a nested planner has
/// temporarily removed the thread-local session to avoid recursive caching.
fn payment_result<T>(
    game: &GameState,
    result: Result<T, crate::mana_payment::ManaPaymentFailure>,
    session: Option<&mut ManaAnalysisSession>,
) -> bool {
    match result {
        Ok(_) => true,
        Err(crate::mana_payment::ManaPaymentFailure::EffectExecutionFailed(error)) => {
            game.record_token_resource_failure(&error);
            if let Some(session) = session {
                if session.failure.is_none() { session.failure = Some(error); }
                session.pending = true;
                session.suspensions = session.suspensions.saturating_add(1);
            }
            false
        }
        Err(_) => false,
    }
}


pub(super) fn failed_calculation(game: &GameState, error: crate::effects::ExecutionError) -> bool {
    SESSION.with(|slot| payment_result::<()>(game,
        Err(crate::mana_payment::ManaPaymentFailure::EffectExecutionFailed(error)),
        slot.borrow_mut().as_mut()))
}

/// A selected cast face and price are part of the payment query identity.
/// Only a deterministic declaration from the bound immutable root is admitted.
pub(super) fn with_declared_cast<T>(
    root: &GameState, proposed: &GameState, spell: ObjectId,
    method: &crate::alternative_cast::CastingMethod, optional_costs: &crate::cost::OptionalCostsPaid, compute: impl FnOnce() -> T,
) -> T {
    let previous = SESSION.with(|slot| {
        let mut slot = slot.borrow_mut();
        let session = slot.as_mut()?;
        if session.active_root != Some(root as *const GameState as usize) { return None; }
        let context = match session.active_context.clone() {
            PaymentQueryContext::Root => PaymentQueryContext::DeclaredCastRoot(spell, method.clone(), optional_costs.clone()),
            PaymentQueryContext::ContinuousCheckedRoot => PaymentQueryContext::DeclaredCastCheckedRoot(spell, method.clone(), optional_costs.clone()),
            _ => return None,
        };
        let previous = (session.active_root, session.active_context.clone());
        session.active_root = Some(proposed as *const GameState as usize);
        session.active_context = context;
        Some(previous)
    });
    struct Restore(Option<(Option<usize>, PaymentQueryContext)>);
    impl Drop for Restore {
        fn drop(&mut self) {
            if let Some((root, context)) = self.0.take() {
                SESSION.with(|slot| {
                    if let Some(session) = slot.borrow_mut().as_mut() {
                        session.active_root = root;
                        session.active_context = context;
                    }
                });
            }
        }
    }
    let _restore = Restore(previous);
    compute()
}

pub(crate) fn analysis_failure() -> Option<crate::effects::ExecutionError> {
    SESSION.with(|slot| slot.borrow().as_ref().and_then(|session| session.failure.clone()))
}

/// Answers about one session root that do not depend on which action asks.
///
/// A menu asks whether each candidate's cost might be payable, and every ask
/// used to rebuild the same inventory of the same unchanged game: which
/// permanents make mana, whether any trigger could add more, whether any
/// permanent grants an optional spell cost. The session's root is immutable
/// while it is bound, so each of those is computed once per root.
#[derive(Debug, Default)]
struct RootFacts {
    mana_trigger_objects: Option<bool>,
    restricted_mana_sources: Option<bool>,
    optional_spell_cost_provider: Option<bool>,
    simple_mana_analysis:
        Vec<(PlayerId, std::sync::Arc<crate::derived_view::SimpleBattlefieldManaAnalysis>)>,
    /// `GameState::player_mana_life_payments(payer)` per player on this root.
    mana_life_payments: Vec<(PlayerId, crate::mana::ManaLifePayments)>,
    /// Unconstrained `tally_bound` supply `(units, activation_mana)` per player.
    tally_supply: Vec<(PlayerId, Option<(Vec<u8>, usize)>)>,
    /// Complete caster-or-assist answers after selecting the spell's price.
    cast_payments: Vec<CastPayment>,
    /// `payment_may_be_possible` per exact request.
    payment_bounds: Vec<(crate::mana_payment::ManaPaymentRequest, bool)>,
}

#[derive(Debug)]
struct CastPayment {
    // A printed alternative can change the proposed face even when two
    // routes quote the same cost. None is the ordinary, unprojected query.
    alternative: Option<usize>,
    bound_only: bool,
    caster: PlayerId,
    spell: ObjectId,
    cost: crate::mana::ManaCost,
    x: u32,
    payable: bool,
}

/// A normal menu cast can ask the same question for the hand card, the
/// zero-optional-cost proposal and the target preflight. All three already
/// computed their own price. Share only the payment proof on this exact
/// root, after the caller has ruled out proposal-specific spending rules.
pub(super) fn menu_cast_payment(
    game: &GameState,
    caster: PlayerId,
    spell: ObjectId,
    cost: &crate::mana::ManaCost,
    x: u32,
    compute: impl FnOnce() -> bool,
) -> bool {
    menu_payment_for_route(game, caster, spell, cost, x, None, compute)
}

/// An alternative index identifies a price and a deterministic stack face
/// only for the exact physical card on this immutable root. The caller must
/// keep independently supplied views on the full proposal path.
pub(super) fn menu_payment_for_route(
    game: &GameState,
    caster: PlayerId,
    spell: ObjectId,
    cost: &crate::mana::ManaCost,
    x: u32,
    alternative: Option<usize>,
    compute: impl FnOnce() -> bool,
) -> bool {
    // Bound-only answers are weaker than the proof a sliced menu asks
    // for. A session can enter both modes, so keep those answers apart.
    let bound_only = bound_only_recheck();
    if mana_payment_is_assumed()
        || !SESSION.with(|slot| {
            slot.borrow()
                .as_ref()
                .is_some_and(|s| (bound_only || s.bound_payments) && s.remaining > 0 && !s.pending)
        })
        || game.token_resource_failure().is_some()
    {
        return compute();
    }
    let found = with_root_facts(game, |facts| {
        facts
            .cast_payments
            .iter()
            .rev()
            .find(|p| {
                p.bound_only == bound_only
                    && p.alternative == alternative
                    && p.caster == caster
                    && p.spell == spell
                    && p.x == x
                    && &p.cost == cost
            })
            .map(|p| p.payable)
    });
    match found {
        None => return compute(),
        Some(Some(answer)) => return answer,
        Some(None) => {}
    }

    // Unlike scalar root facts, recomputing a hit for diagnostics would
    // spend this slice's search budget and could itself suspend.
    let before = root_fact_guard(game);
    let payable = compute();
    if before.is_some()
        && before == root_fact_guard(game)
        && game.token_resource_failure().is_none()
    {
        with_root_facts(game, |facts| {
            facts.cast_payments.push(CastPayment {
                alternative,
                bound_only,
                caster,
                spell,
                x,
                cost: cost.clone(),
                payable,
            })
        });
    }
    payable
}

/// A yes/no fact about a session root, see `RootFacts`.
#[derive(Debug, Clone, Copy)]
pub(crate) enum RootFlag {
    /// Some object has a functioning triggered ability that makes mana.
    ManaTriggerObjects,
    /// At least one battlefield ability can produce restricted mana.
    RestrictedManaSources,
    /// Some phased-in object grants an optional spell cost.
    OptionalSpellCostProvider,
}

/// The facts of the root `game` is bound as, when it is one and nothing
/// about the current calculation makes its answers provisional: a failed
/// session proved nothing, and a characteristic calculation in progress on
/// this game exposes partial characteristics.
fn with_root_facts<T>(game: &GameState, access: impl FnOnce(&mut RootFacts) -> T) -> Option<T> {
    if crate::continuous::characteristic_memo_context(game).is_some()
        || crate::continuous::nested_regeneration_context(game).is_some()
    {
        return None;
    }
    SESSION.with(|slot| {
        let mut slot = slot.borrow_mut();
        let session = slot.as_mut()?;
        if session.active_root != Some(game as *const GameState as usize)
            || session.failure.is_some()
        {
            return None;
        }
        let index = match session
            .root_facts
            .iter()
            .position(|(context, _)| *context == session.active_context)
        {
            Some(index) => index,
            None => {
                session
                    .root_facts
                    .push((session.active_context.clone(), RootFacts::default()));
                session.root_facts.len() - 1
            }
        };
        Some(access(&mut session.root_facts[index].1))
    })
}

/// What must be unchanged across a computation for its answer to be kept.
fn root_fact_guard(game: &GameState) -> Option<(u64, PaymentQueryContext)> {
    SESSION.with(|slot| {
        slot.borrow()
            .as_ref()
            .filter(|session| {
                session.active_root == Some(game as *const GameState as usize)
                    && session.failure.is_none()
            })
            .map(|session| (session.suspensions, session.active_context.clone()))
    })
}

fn root_fact<T: Clone + PartialEq + std::fmt::Debug>(
    game: &GameState,
    read: impl FnOnce(&RootFacts) -> Option<T>,
    compute: impl FnOnce() -> T,
    write: impl FnOnce(&mut RootFacts, T),
) -> T {
    if let Some(Some(known)) = with_root_facts(game, |facts| read(facts)) {
        #[cfg(feature = "paranoid-invariants")]
        assert_eq!(known, compute(), "a session root fact changed under its root");
        return known;
    }
    let marker = crate::continuous::provisional_condition_marker();
    let guard = root_fact_guard(game);
    let had_failure = game.token_resource_failure().is_some();
    let value = compute();
    // A suspended, failed or re-rooted computation answered provisionally.
    if guard.is_some()
        && guard == root_fact_guard(game)
        && !crate::continuous::computed_provisionally(marker)
        && !crate::game_loop::turn_deadline_exceeded()
        && !had_failure
        && game.token_resource_failure().is_none()
    {
        with_root_facts(game, |facts| write(facts, value.clone()));
    }
    value
}

pub(crate) fn root_flag(game: &GameState, flag: RootFlag, compute: impl FnOnce() -> bool) -> bool {
    root_fact(
        game,
        |facts| match flag {
            RootFlag::ManaTriggerObjects => facts.mana_trigger_objects,
            RootFlag::RestrictedManaSources => facts.restricted_mana_sources,
            RootFlag::OptionalSpellCostProvider => facts.optional_spell_cost_provider,
        },
        compute,
        |facts, value| match flag {
            RootFlag::ManaTriggerObjects => facts.mana_trigger_objects = Some(value),
            RootFlag::RestrictedManaSources => facts.restricted_mana_sources = Some(value),
            RootFlag::OptionalSpellCostProvider => {
                facts.optional_spell_cost_provider = Some(value)
            }
        },
    )
}

pub(crate) fn root_simple_mana_analysis(
    game: &GameState,
    player: PlayerId,
    compute: impl FnOnce() -> std::sync::Arc<crate::derived_view::SimpleBattlefieldManaAnalysis>,
) -> std::sync::Arc<crate::derived_view::SimpleBattlefieldManaAnalysis> {
    root_fact(
        game,
        |facts| {
            facts
                .simple_mana_analysis
                .iter()
                .find(|(known, _)| *known == player)
                .map(|(_, analysis)| std::sync::Arc::clone(analysis))
        },
        compute,
        |facts, analysis| facts.simple_mana_analysis.push((player, analysis)),
    )
}

pub(crate) fn root_mana_life_payments(
    game: &GameState,
    player: PlayerId,
    compute: impl FnOnce() -> crate::mana::ManaLifePayments,
) -> crate::mana::ManaLifePayments {
    root_fact(
        game,
        |facts| {
            facts
                .mana_life_payments
                .iter()
                .find(|(known, _)| *known == player)
                .map(|(_, payments)| *payments)
        },
        compute,
        |facts, payments| facts.mana_life_payments.push((player, payments)),
    )
}

pub(crate) fn root_tally_supply(
    game: &GameState,
    player: PlayerId,
    compute: impl FnOnce() -> Option<(Vec<u8>, usize)>,
) -> Option<(Vec<u8>, usize)> {
    root_fact(
        game,
        |facts| {
            facts
                .tally_supply
                .iter()
                .find(|(known, _)| *known == player)
                .map(|(_, supply)| supply.clone())
        },
        compute,
        |facts, supply| facts.tally_supply.push((player, supply)),
    )
}

thread_local! {
    static BOUNDED_RECHECK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Run `check` with affordability answered by the menu's negative-only bound
/// when `bounded` is set. A menu built from that bound offers actions whose
/// payment is not proven; re-validating one of them exactly as it is
/// announced would search for the payment the menu deliberately did not, and
/// refuse the click instead of opening its payment prompt.
pub(crate) fn with_bounded_payment_recheck<T>(bounded: bool, check: impl FnOnce() -> T) -> T {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            BOUNDED_RECHECK.with(|flag| flag.set(self.0));
        }
    }
    let _restore = Restore(BOUNDED_RECHECK.with(|flag| flag.replace(bounded || flag.get())));
    check()
}

/// Whether this slice resumes a session that an earlier slice left
/// suspended. A query that could not finish in a whole slice is evaluated
/// after the cheaper ones it would otherwise keep waiting.
pub(crate) fn resuming_suspended_session() -> bool {
    SESSION.with(|slot| slot.borrow().as_ref().is_some_and(|session| session.resumed_after_suspension))
}

/// Whether a priority-menu session is running on this thread. Its
/// affordability answers are upper bounds; every other caller stays exact.
pub(super) fn bound_only_recheck() -> bool {
    BOUNDED_RECHECK.with(std::cell::Cell::get)
}

pub(super) fn bounding_payments() -> bool {
    bound_only_recheck() || SESSION.with(|slot| {
        slot.borrow()
            .as_ref()
            .is_some_and(|session| session.bound_payments && session.active_root.is_some())
    })
}

/// Use the authoritative planner's resumable search for a query against the
/// bound root. Pending remains provisional and prevents publishing a complete
/// menu. Other games retain the synchronous oracle, never a cached root answer.
pub(super) fn check_payment_result(
    game: &GameState,
    request: &crate::mana_payment::ManaPaymentRequest,
) -> Result<(), crate::mana_payment::ManaPaymentFailure> {
    if !mana_payment_is_assumed()
        && !BOUNDED_RECHECK.with(std::cell::Cell::get)
        && !SESSION.with(|slot| slot.borrow().is_some())
    {
        return crate::mana_payment::check_mana_payment(game, request);
    }
    if check_payment(game, request) {
        return Ok(());
    }
    Err(match analysis_failure().or_else(|| game.token_resource_failure()) {
        Some(error) => crate::mana_payment::ManaPaymentFailure::EffectExecutionFailed(error),
        None => crate::mana_payment::ManaPaymentFailure::NoLegalPlan,
    })
}

pub(super) fn check_payment(game: &GameState, request: &crate::mana_payment::ManaPaymentRequest) -> bool {
    if mana_payment_is_assumed() { return true; }
    // A menu, and the re-check of an action picked from it, first ask the
    // negative-only bound: what certainly cannot be paid is left out without
    // any search.
    let menu_session = SESSION.with(|slot| {
        slot.borrow()
            .as_ref()
            .is_some_and(|session| session.bound_payments && session.active_root.is_some())
    });
    let recheck = BOUNDED_RECHECK.with(std::cell::Cell::get);
    if menu_session || recheck {
        let may_be_possible = root_fact(
            game,
            |facts| {
                facts
                    .payment_bounds
                    .iter()
                    .find(|(known, _)| known == request)
                    .map(|(_, possible)| *possible)
            },
            || crate::mana_payment::payment_may_be_possible(game, request),
            |facts, possible| facts.payment_bounds.push((request.clone(), possible)),
        );
        if !may_be_possible {
            // A bound that failed to calculate proved nothing. Surface the
            // failure as an incomplete query instead of a negative answer.
            return match game.token_resource_failure() {
                Some(error) => failed_calculation(game, error),
                None => false,
            };
        }
        // An announced action only has to reach its payment prompt.
        if recheck {
            return true;
        }
        // "Not ruled out" is not "payable". The menu marks an action as
        // payable only when the search below finds a payment; a search that
        // runs out of budget leaves the action offered but unproven.
    }
    let bound = SESSION.with(|slot| slot.borrow().as_ref().is_some_and(|session|
        session.active_root == Some(game as *const GameState as usize)));
    // Nested affordability checks inside one planner work unit must remain
    // exact; they must not turn a suspended inner solver into a negative veto.
    struct Restore(Option<ManaAnalysisSession>);
    impl Drop for Restore {
        fn drop(&mut self) { SESSION.with(|slot| *slot.borrow_mut() = self.0.take()); }
    }
    let mut restore = Restore(SESSION.with(|slot| slot.borrow_mut().take()));
    let skip_gate = menu_session && game.continuous_state_is_clean();
    if !bound {
        // A hypothetical game inside a menu session has no stable identity to
        // keep a frontier under. Give it this slice's budget; an unfinished
        // search leaves the query pending, never negative.
        if menu_session && let Some(session) = restore.0.as_mut() {
            if session.remaining == 0 {
                session.pending = true;
                session.suspensions = session.suspensions.saturating_add(1);
                return false;
            }
            let mut search = if skip_gate {
                crate::mana_payment::ManaPaymentAnalysis::check_after_affordability_gate(game, request.clone())
            } else {
                crate::mana_payment::ManaPaymentAnalysis::check(game, request.clone())
            };
            let result = search.step(session.remaining);
            session.remaining = session.remaining.saturating_sub(search.last_slice_units().max(1));
            return match result {
                Some(result) => payment_result(game, result, Some(session)),
                None => {
                    session.pending = true;
                    session.suspensions = session.suspensions.saturating_add(1);
                    false
                }
            };
        }
        return payment_result(game, crate::mana_payment::check_mana_payment(game, request), restore.0.as_mut());
    }
    let session = restore.0.as_mut().unwrap();
    let context = session.active_context.clone();
    let index = session.payment_searches.iter().position(|(kind, key, _)| *kind == context && key == request)
        .unwrap_or_else(|| {
            let search = if skip_gate {
                crate::mana_payment::ManaPaymentAnalysis::check_after_affordability_gate(game, request.clone())
            } else {
                crate::mana_payment::ManaPaymentAnalysis::check(game, request.clone())
            };
            session.payment_searches.push((context.clone(), request.clone(), PaymentSearch::Running(Box::new(search))));
            session.payment_searches.len() - 1
        });
    if session.remaining == 0 {
        session.pending = true;
        session.suspensions = session.suspensions.saturating_add(1);
        return false;
    }
    let search = match &mut session.payment_searches[index].2 {
        PaymentSearch::Finished(result) => {
            let result = result.clone();
            return payment_result(game, result, Some(session));
        }
        PaymentSearch::Running(search) => search,
    };
    let result = search.step(session.remaining);
    session.remaining = session.remaining.saturating_sub(search.last_slice_units());
    if let Some(result) = &result {
        // Only the verdict is read again. The finished search still owned its
        // copy of the game, with every cache the search warmed.
        session.payment_searches[index].2 = PaymentSearch::Finished(result.clone().map(|_| ()));
    }
    match result {
        Some(result) => payment_result(game, result, Some(session)),
        None => {
            session.pending = true;
            session.suspensions = session.suspensions.saturating_add(1);
            false
        }
    }
}

/// Memoizes a fact that depends only on the analysis snapshot, not on the mana
/// search. Without a session installed (every synchronous caller) this is a
/// plain call through.
///
/// A value computed while the enclosing query suspended is provisional, so it
/// is recomputed on a later slice rather than cached.
pub(crate) fn memo_snapshot_fact(
    key: SnapshotFactKey,
    context: &SnapshotFactContext,
    compute: impl FnOnce() -> bool,
) -> bool {
    let cached = SESSION.with(|slot| {
        slot.borrow().as_ref().and_then(|session| {
            session.facts.get(&key).and_then(|entries| {
                entries
                    .iter()
                    .find(|(candidate, _)| candidate == context)
                    .map(|(_, value)| *value)
            })
        })
    });
    if let Some(cached) = cached {
        return cached;
    }
    let suspensions_before =
        SESSION.with(|slot| slot.borrow().as_ref().map(|session| session.suspensions));
    let value = compute();
    SESSION.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(session) = slot.as_mut() else {
            return;
        };
        if session.failure.is_none() && suspensions_before == Some(session.suspensions) {
            session
                .facts
                .entry(key)
                .or_default()
                .push((context.clone(), value));
        }
    });
    value
}

pub(super) fn solve(
    pips: &[Vec<ManaSymbol>],
    pool: crate::player::ManaPool,
    snow: crate::player::ManaPool,
    sources: &[AvailableManaSource],
    max_life: u32,
    policy: &crate::player::ManaSpendPolicy,
    source_policies: &[crate::player::ManaSpendPolicy],
) -> bool {
    // A concrete pool-only payment is a sound success shortcut. Failure of
    // this greedy attempt is not a proof: hybrid choices may need backtracking.
    let mut direct_pool = pool.clone();
    let mut direct_snow = snow.clone();
    let mut direct_life = 0u32;
    let direct = pips.iter().all(|pip| {
        pip.iter().any(|symbol| {
            if let ManaSymbol::Life(amount) = *symbol {
                if direct_life.saturating_add(amount as u32) <= max_life {
                    direct_life += amount as u32;
                    return true;
                }
                return false;
            }
            remove_mana_for_pip(&mut direct_pool, &mut direct_snow, *symbol, policy)
        })
    });
    if direct {
        return true;
    }
    if !pips
        .iter()
        .flatten()
        .any(|symbol| matches!(symbol, ManaSymbol::Life(_)))
    {
        let capacity = sources.iter().fold(pool.total() as usize, |sum, source| {
            sum.saturating_add(source.outputs.iter().map(Vec::len).max().unwrap_or(0))
        });
        if capacity < pips.len() {
            return false;
        }
    }
    // Includes every input read by the search, including contextual source
    // spending permissions. Structural hash plus exact comparison; no formatted
    // key and no game-pointer identity.
    let query = ManaQueryRef {
        pips,
        pool: &pool,
        snow: &snow,
        sources,
        max_life,
        policy,
        source_policies,
    };
    let digest = query.digest();
    let initial = || Search {
        frontier: vec![Node {
            pip: 0,
            pool: pool.clone(),
            snow: snow.clone(),
            used: vec![false; sources.len()],
            life: 0,
        }],
        seen: HashSet::new(),
        result: None,
        classes: SourceClasses::build(sources, source_policies),
    };
    SESSION.with(|slot| {
        let mut slot = slot.borrow_mut();
        if let Some(session) = slot.as_mut() {
            let bucket = session.searches.entry(digest).or_default();
            let position = bucket
                .iter()
                .position(|(candidate, _)| query.matches(candidate));
            let index = match position {
                Some(index) => index,
                None => {
                    bucket.push((query.to_owned_query(), initial()));
                    bucket.len() - 1
                }
            };
            let search = &mut bucket[index].1;
            advance(
                search,
                pips,
                sources,
                max_life,
                policy,
                source_policies,
                &mut session.remaining,
            );
            match search.result {
                Some(result) => result,
                None => {
                    session.pending = true;
                    session.suspensions = session.suspensions.saturating_add(1);
                    false
                }
            }
        } else {
            let mut search = initial();
            // Every source is used at most once in this solver, so its state
            // space is finite. Exhaustion of a work chunk is not unpayability.
            while search.result.is_none() {
                let mut remaining = SYNC_SEARCH_NODE_CHUNK;
                advance(&mut search, pips, sources, max_life, policy,
                    source_policies, &mut remaining);
            }
            search.result.unwrap()
        }
    })
}

fn advance(
    search: &mut Search,
    pips: &[Vec<ManaSymbol>],
    sources: &[AvailableManaSource],
    max_life: u32,
    policy: &crate::player::ManaSpendPolicy,
    source_policies: &[crate::player::ManaSpendPolicy],
    remaining: &mut usize,
) {
    if search.result.is_some() {
        return;
    }
    let mut representatives: Vec<usize> = Vec::with_capacity(search.classes.classes.len());
    while *remaining > 0 {
        let Some(node) = search.frontier.pop() else {
            search.result = Some(false);
            return;
        };
        *remaining -= 1;
        if node.pip == pips.len() {
            search.result = Some(true);
            search.frontier.clear();
            search.seen.clear();
            return;
        }
        let key = (
            ManaPaymentSearchKey::new(node.pip, &node.pool, &node.snow, node.life, 0),
            node.used.clone(),
        );
        if !search.seen.insert(key) {
            continue;
        }
        // Interchangeable sources need only one branch. Their object identity
        // remains in the query key; equivalence is local to this payment's
        // resolved policy and output choices, and the partition is computed
        // once per query rather than rescanned per source.
        search
            .classes
            .representatives(&node.used, &mut representatives);
        // Reverse insertion preserves the old depth-first preference: life,
        // floating pool, then the first available source/output.
        for &symbol in pips[node.pip].iter().rev() {
            if let ManaSymbol::Life(amount) = symbol {
                let life = node.life.saturating_add(amount as u32);
                if life <= max_life {
                    search.frontier.push(Node {
                        pip: node.pip + 1,
                        life,
                        ..node.clone()
                    });
                }
                continue;
            }
            for &index in representatives.iter() {
                let source = &sources[index];
                for output in source.outputs.iter().rev() {
                    if let Some((extra, extra_snow)) = consume_output_for_pip(
                        output,
                        symbol,
                        &source_policies[index],
                        source.from_snow_source,
                    ) {
                        let mut next = node.clone();
                        next.pip += 1;
                        next.used[index] = true;
                        add_pool(&mut next.pool, &extra);
                        add_pool(&mut next.snow, &extra_snow);
                        search.frontier.push(next);
                    }
                }
            }
            let mut next = node.clone();
            if remove_mana_for_pip(&mut next.pool, &mut next.snow, symbol, policy) {
                next.pip += 1;
                search.frontier.push(next);
            }
        }
    }
    if search.frontier.is_empty() {
        search.result = Some(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resource_fixture() -> (GameState, PlayerId, ObjectId, crate::mana_payment::ManaPaymentRequest) {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let player = PlayerId::from_index(0);
        game.turn.active_player = player; game.turn.priority_player = Some(player);
        game.turn.phase = crate::game_state::Phase::FirstMain; game.turn.step = None;
        let card = crate::CardBuilder::new(crate::CardId::new(), "Query source")
            .card_types(vec![crate::CardType::Land]).build();
        let source = game.create_object_from_card(&card, player, crate::Zone::Battlefield);
        game.object_mut(source).unwrap().abilities_mut().push(crate::Ability::mana(
            crate::cost::TotalCost::from_cost(crate::costs::Cost::tap()), vec![ManaSymbol::Green]));
        game.effect_store.replacement_effects.add_resolution_effect(crate::replacement::ReplacementEffect::with_matcher(
            source, player, crate::events::mana::matchers::ManaProducedBySourceMatcher::new(crate::target::ObjectFilter::specific(source)),
            crate::replacement::ReplacementAction::Additionally(vec![crate::effect::Effect::new(crate::effects::CreateTokenEffect::you(crate::cards::tokens::treasure_token_definition(), 2))]),
        ));
        // Token counts clamp to the creation budget; the instruction work guard still fails.
        game.set_token_creation_limits(crate::effects::tokens::TokenCreationLimits { max_instructions: 0, ..Default::default() });
        let request = crate::mana_payment::ManaPaymentRequest::new(player, source, crate::costs::PaymentReason::Effect,
            crate::mana::ManaCost::from_symbols(vec![ManaSymbol::Green]));
        (game, player, source, request)
    }

    #[test]
    fn resource_failed_payment_is_neither_complete_nor_a_cached_negative_fact() {
        let (game, player, source, request) = resource_fixture();
        for bind_root in [false, true] {
            let mut session = ManaAnalysisSession::default();
            let key = SnapshotFactKey { kind: SnapshotFactKind::CastTargetLegality, object: source, player };
            let context = SnapshotFactContext { casting_method: crate::alternative_cast::CastingMethod::Normal, mana_cost: Some(request.cost.clone()) };
            let mut failure_seen = false;
            for _ in 0..256 {
                let compute = || memo_snapshot_fact(key, &context, || check_payment(&game, &request));
                let (payable, complete) = if bind_root { session.run_for_game(&game, 1, compute) }
                    else { session.run(1, compute) };
                if session.failure().is_some() {
                    assert!(!payable); assert!(!complete);
                    assert!(matches!(session.failure(), Some(crate::effects::ExecutionError::ResourceLimitExceeded { .. })));
                    assert!(!session.facts.contains_key(&key));
                    failure_seen = true; break;
                }
                assert!(!complete, "resource-limited payment cannot finish as unavailable");
            }
            assert!(failure_seen);
        }
        assert!(!game.is_tapped(source)); assert_eq!(game.battlefield.len(), 1);
    }

    #[test]
    fn legal_action_root_surfaces_resource_unknown_and_new_job_can_recover() {
        let (mut game, player, source, _) = resource_fixture();
        let spell = crate::CardBuilder::new(crate::CardId::new(), "Green spell")
            .card_types(vec![crate::CardType::Creature])
            .mana_cost(crate::mana::ManaCost::from_symbols(vec![ManaSymbol::Green])).build();
        let card = game.create_object_from_card(&spell, player, crate::Zone::Hand);
        assert!(matches!(crate::decision::compute_legal_actions(&game, player),
            Err(crate::effects::ExecutionError::ResourceLimitExceeded { .. })));
        assert!(!game.is_tapped(source)); assert_eq!(game.battlefield.len(), 1);
        assert!(game.player(player).unwrap().hand.contains(&card));
        game.set_token_creation_limits(Default::default());
        let actions = crate::decision::compute_legal_actions(&game, player).unwrap();
        assert!(actions.iter().any(|action| matches!(action, crate::decision::LegalAction::CastSpell { spell_id, .. } if *spell_id == card)));
        assert!(!game.is_tapped(source)); assert_eq!(game.battlefield.len(), 1);
    }

    #[test]
    fn full_payment_queries_resume_without_publishing_pending_as_unpayable() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let definition = crate::cards::CardDefinitionBuilder::new(crate::ids::CardId::new(), "Life-cost mana source")
            .card_types(vec![crate::types::CardType::Land])
            .with_ability(crate::Ability::mana_with_effects(
                crate::cost::TotalCost::from_cost(crate::costs::Cost::life(1)),
                vec![crate::effect::Effect::add_mana_of_any_color_restricted(1,
                    vec![crate::color::Color::White, crate::color::Color::Blue])])).build();
        let source = game.create_object_from_definition(&definition, alice, crate::zone::Zone::Battlefield);
        game.create_object_from_definition(&definition, alice, crate::zone::Zone::Battlefield);
        for amount in [1, 2, 3] {
            let request = crate::mana_payment::ManaPaymentRequest::new(alice, source,
                crate::costs::PaymentReason::Effect,
                crate::mana::ManaCost::from_pips(vec![vec![ManaSymbol::Blue]; amount]));
            let expected = crate::mana_payment::check_mana_payment(&game, &request).is_ok();
            let mut session = ManaAnalysisSession::default();
            let mut completed = false;
            let mut suspended = false;
            for _ in 0..1000 {
                let (actual, complete) = session.run_for_game(&game, 1, || check_payment(&game, &request));
                assert!(session.last_slice_nodes() <= 1);
                if complete {
                    assert_eq!(actual, expected, "cost {amount}");
                    completed = true;
                    break;
                }
                suspended = true;
            }
            assert!(completed, "full search must finish its frontier for cost {amount}");
            if amount <= 2 {
                assert!(expected && suspended, "payable fallback must retain and resume its frontier for cost {amount}");
            } else {
                // Three pips exceed these two fixed, single-use sources. A
                // sound finite-production proof may finish without suspension.
                assert!(!expected);
            }
            let (again, complete) = session.run_for_game(&game, 1, || check_payment(&game, &request));
            assert!(complete);
            assert_eq!(again, expected);
            assert_eq!(session.last_slice_nodes(), 0, "completed exact query is reusable");
            assert_eq!(game.player(alice).unwrap().life, 20);
            assert!(!game.is_tapped(source));
        }
    }

    #[test]
    fn menu_cast_payment_matches_uncached_hand_and_graveyard_actions() {
        use crate::decision::{LegalAction, compute_legal_actions};
        let mut game = GameState::new(vec!["A".into(), "B".into()], 20);
        let payer = PlayerId::from_index(0);
        game.turn.active_player = payer;
        game.turn.priority_player = Some(payer);
        game.turn.phase = crate::game_state::Phase::FirstMain;
        game.turn.step = None;
        let blue = crate::mana::ManaCost::from_symbols(vec![ManaSymbol::Blue]);
        let card =
            crate::cards::CardDefinitionBuilder::new(crate::ids::CardId::new(), "Two routes")
                .mana_cost(blue.clone())
                .card_types(vec![crate::types::CardType::Instant])
                .with_spell_effect(vec![crate::effect::Effect::gain_life(1)])
                .flashback(blue.add_generic(1))
                .build();
        let hand = game.create_object_from_definition(&card, payer, Zone::Hand);
        let graveyard = game.create_object_from_definition(&card, payer, Zone::Graveyard);
        for available in 0..=2 {
            game.player_mut(payer).unwrap().mana_pool.blue = available;
            game.refresh_continuous_state().unwrap();
            let uncached = compute_legal_actions(&game, payer).unwrap();
            let mut session = ManaAnalysisSession::default();
            let (actions, complete) = session.run_for_game(&game, usize::MAX, || {
                with_bounded_payment_recheck(true, || compute_legal_actions(&game, payer).unwrap())
            });
            assert!(complete);
            assert_eq!(actions, uncached);
            let offered = |id| {
                actions.iter().any(|a| {
                    matches!(a,
                LegalAction::CastSpell { spell_id, .. } if *spell_id == id)
                })
            };
            assert_eq!(offered(hand), available >= 1);
            assert_eq!(offered(graveyard), available >= 2);
            assert_eq!(game.player(payer).unwrap().mana_pool.blue, available);
        }
    }

    #[test]
    fn menu_cast_payment_keeps_each_declared_route_separate() {
        let game = GameState::new(vec!["A".into(), "B".into()], 20);
        let caster = PlayerId::from_index(0);
        let spell = ObjectId::from_raw(12);
        let cost = crate::mana::ManaCost::from_symbols(vec![ManaSymbol::Blue]);
        let mut session = ManaAnalysisSession::default();
        let (_, complete) = session.run_for_game(&game, usize::MAX, || {
            with_bounded_payment_recheck(true, || {
                for route in [None, Some(0), Some(1)] {
                    let payable = route == Some(0);
                    assert_eq!(
                        menu_payment_for_route(&game, caster, spell, &cost, 0, route, || payable),
                        payable
                    );
                }
                for route in [Some(1), Some(0), None] {
                    assert_eq!(
                        menu_payment_for_route(&game, caster, spell, &cost, 0, route, || panic!(
                            "rechecked complete route"
                        )),
                        route == Some(0)
                    );
                }
            })
        });
        assert!(complete);
    }

    #[test]
    fn menu_cast_payment_separates_roots_prices_and_provisional_results() {
        let game = GameState::new(vec!["A".into(), "B".into()], 20);
        let other = game.clone();
        let a = PlayerId::from_index(0);
        let b = PlayerId::from_index(1);
        let id = ObjectId::from_raw(12);
        let free = crate::mana::ManaCost::new();
        let one = crate::mana::ManaCost::new().add_generic(1);
        let mut session = ManaAnalysisSession::menu_bound();
        let (_, complete) = session.run_for_game(&game, 100, || {
            assert!(menu_cast_payment(&game, a, id, &free, 0, || true));
            assert!(menu_cast_payment(&game, a, id, &free, 0, || panic!(
                "repeated proof"
            )));
            assert!(!menu_cast_payment(&other, a, id, &free, 0, || false));
            assert!(!menu_cast_payment(&game, b, id, &free, 0, || false));
            assert!(!menu_cast_payment(
                &game,
                a,
                ObjectId::from_raw(13),
                &free,
                0,
                || false
            ));
            assert!(!menu_cast_payment(&game, a, id, &free, 1, || false));
            assert!(!menu_cast_payment(&game, a, id, &one, 0, || {
                SESSION.with(|slot| {
                    let mut slot = slot.borrow_mut();
                    let s = slot.as_mut().unwrap();
                    s.pending = true;
                    s.suspensions += 1;
                });
                false
            }));
        });
        assert!(!complete);
        let (answer, complete) = session.run_for_game(&game, 100, || {
            assert!(!with_bounded_payment_recheck(true, || menu_cast_payment(
                &game,
                a,
                id,
                &free,
                0,
                || false
            )));
            assert!(with_assumed_mana_for_presentation(|| menu_cast_payment(
                &game,
                b,
                id,
                &free,
                0,
                || true
            )));
            menu_cast_payment(&game, a, id, &one, 0, || true)
        });
        assert!(answer && complete);
        let mut session = ManaAnalysisSession::default();
        let (_, complete) = session.run_for_game(&game, usize::MAX, || {
            with_bounded_payment_recheck(true, || {
                assert!(!menu_cast_payment(&game, a, id, &one, 0, || false));
                assert!(!menu_cast_payment(&game, a, id, &one, 0, || panic!(
                    "repeat bound"
                )));
            });
            assert!(menu_cast_payment(&game, a, id, &one, 0, || true));
        });
        assert!(complete);
    }

    #[test]
    fn full_payment_root_cache_does_not_alias_hypothetical_game_or_request() {
        let game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let request = crate::mana_payment::ManaPaymentRequest::new(alice, ObjectId::from_raw(999),
            crate::costs::PaymentReason::Effect,
            crate::mana::ManaCost::from_pips(vec![vec![ManaSymbol::Blue]]));
        let mut hypothetical = game.clone();
        hypothetical.player_mut(alice).unwrap().mana_pool.blue = 1;
        let mut session = ManaAnalysisSession::default();
        let (actual, complete) = session.run_for_game(&game, 100, || {
            let root = check_payment(&game, &request);
            let alternate = check_payment(&hypothetical, &request);
            let mut free = request.clone();
            free.cost = crate::mana::ManaCost::new();
            let changed_request = check_payment(&game, &free);
            (root, alternate, changed_request)
        });
        assert!(complete);
        assert_eq!(actual, (false, true, true));
        let (actual, complete) = session.run_for_game(&hypothetical, 100, || check_payment(&hypothetical, &request));
        assert!(complete && actual, "binding a different root must discard old root facts");
    }

    #[test]
    fn resumable_search_matches_recursive_oracle() {
        let game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let player = PlayerId::from_index(0);
        let outputs = [
            vec![ManaSymbol::White],
            vec![ManaSymbol::Blue],
            vec![ManaSymbol::White, ManaSymbol::Blue],
        ];
        let costs = [
            vec![vec![ManaSymbol::White]],
            vec![vec![ManaSymbol::White], vec![ManaSymbol::Blue]],
            vec![
                vec![ManaSymbol::White, ManaSymbol::Blue],
                vec![ManaSymbol::Generic(1)],
            ],
            vec![vec![ManaSymbol::Snow], vec![ManaSymbol::Colorless]],
            vec![
                vec![ManaSymbol::Life(2), ManaSymbol::Blue],
                vec![ManaSymbol::White],
            ],
            vec![vec![ManaSymbol::Generic(1)]; 4],
        ];
        for mask in 0..81usize {
            let mut code = mask;
            let sources = (0..4)
                .map(|index| {
                    let choice = code % 3;
                    code /= 3;
                    AvailableManaSource {
                        source_id: ObjectId::from_raw(index + 1),
                        outputs: vec![outputs[choice].clone()],
                        from_snow_source: index % 2 == 0,
                    }
                })
                .collect::<Vec<_>>();
            for policy in [
                crate::player::ManaSpendPolicy::default(),
                crate::player::ManaSpendPolicy::from_any_color(true),
            ] {
                for pips in &costs {
                    let pool = crate::player::ManaPool {
                        colorless: 1,
                        ..Default::default()
                    };
                    let snow = crate::player::ManaPool::default();
                    let expected = can_pay_expanded_pips(
                        &game,
                        player,
                        pips,
                        0,
                        pool.clone(),
                        snow.clone(),
                        &sources,
                        0,
                        0,
                        4,
                        &policy,
                        None,
                        &mut HashSet::new(),
                    );
                    let mut session = ManaAnalysisSession::default();
                    let mut finished = false;
                    for _ in 0..1000 {
                        let (actual, complete) = session.run(1, || {
                            solve(
                                pips,
                                pool.clone(),
                                snow.clone(),
                                &sources,
                                4,
                                &policy,
                                &vec![policy.clone(); sources.len()],
                            )
                        });
                        if complete {
                            assert_eq!(actual, expected, "mask={mask}, pips={pips:?}");
                            finished = true;
                            break;
                        }
                    }
                    assert!(finished, "search failed to resume");
                }
            }
        }
    }

    #[test]
    fn pending_is_not_cached_as_unpayable_and_complete_queries_are_reused() {
        let sources = vec![AvailableManaSource {
            source_id: ObjectId::from_raw(1),
            outputs: vec![vec![ManaSymbol::Blue]],
            from_snow_source: false,
        }];
        let policy = crate::player::ManaSpendPolicy::default();
        let mut session = ManaAnalysisSession::default();
        let query = || {
            solve(
                &[vec![ManaSymbol::Blue]],
                Default::default(),
                Default::default(),
                &sources,
                0,
                &policy,
                &[policy.clone()],
            )
        };
        assert_eq!(session.run(1, query), (false, false));
        assert_eq!(session.run(1, query), (true, true));
        assert_eq!(session.run(1, query), (true, true));
    }

    #[test]
    fn more_than_128_sources_keep_exact_snow_and_color_semantics() {
        let sources = (0..130)
            .map(|i| AvailableManaSource {
                source_id: ObjectId::from_raw(i + 1),
                outputs: vec![vec![ManaSymbol::Blue]],
                from_snow_source: i == 129,
            })
            .collect::<Vec<_>>();
        let policy = crate::player::ManaSpendPolicy::default();
        assert!(solve(
            &[vec![ManaSymbol::Snow], vec![ManaSymbol::Blue]],
            Default::default(),
            Default::default(),
            &sources,
            0,
            &policy,
            &vec![policy.clone(); sources.len()]
        ));
        assert!(!solve(
            &[vec![ManaSymbol::Snow], vec![ManaSymbol::Snow]],
            Default::default(),
            Default::default(),
            &sources,
            0,
            &policy,
            &vec![policy.clone(); sources.len()]
        ));
    }
}
