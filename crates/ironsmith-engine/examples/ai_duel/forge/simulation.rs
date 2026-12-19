// SPDX-License-Identifier: GPL-3.0-or-later
//! Forge simulation.GameStateEvaluator and SpellAbilityPicker.
#[path = "announcement.rs"]
pub(super) mod announcement;
#[path = "projection.rs"]
mod projection;
pub(super) use announcement::Announcement;
pub(crate) use announcement::Play;
// SimulationController.MAX_DEPTH counts recursions after the opening play.
const MAX_DEPTH: usize = 3;
// Experiments may deepen the search with FORGE_SIM_DEPTH; Forge uses 3.
fn max_depth() -> usize {
    static DEPTH: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *DEPTH.get_or_init(|| {
        std::env::var("FORGE_SIM_DEPTH")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(MAX_DEPTH)
    })
}
use super::*;
use ironsmith::{cards::CardDefinition, mana::ManaSymbol};

#[derive(Default, Clone, Copy)]
pub(crate) struct DeckStats {
    max_cost: i32,
    max_pips: [i32; 6],
}

impl DeckStats {
    pub(crate) fn from_deck(deck: &[CardDefinition]) -> Self {
        use ManaSymbol::*;
        let mut stats = Self::default();
        for definition in deck {
            let card = &definition.card;
            if card.card_types.contains(&CardType::Land) {
                continue;
            }
            let Some(cost) = &card.mana_cost else {
                continue;
            };
            stats.max_cost = stats.max_cost.max(cost.mana_value().min(10_000) as i32);
            for (i, symbol) in [White, Blue, Black, Red, Green, Colorless]
                .iter()
                .enumerate()
            {
                let n = cost
                    .pips()
                    .iter()
                    .filter(|pip| pip.contains(symbol))
                    .count() as i32;
                stats.max_pips[i] = stats.max_pips[i].max(n);
            }
        }
        stats
    }

    // Do not examine the library to infer what a mana source is worth.
    // AiDeckStatistics is computed once from the registered deck instead.
    fn mana_base(&self, g: &GameState, p: PlayerId) -> i32 {
        let mut counts = [0; 6];
        let mut total = 0;
        for &id in &g.battlefield {
            let Some(o) = g.object(id) else { continue };
            if g.controller_of(o) != p || g.is_face_down(id) {
                continue;
            }
            if !o.is_land() && !o.abilities.iter().any(|a| a.is_mana_ability()) {
                continue;
            }
            let f = cards::features(o);
            let colors = outputs(&f);
            total += i32::from(colors.contains(&true) || f.contains_key("activated.mana"));
            for (count, has) in counts.iter_mut().zip(colors) {
                *count += i32::from(has);
            }
        }
        let pips = counts
            .into_iter()
            .zip(self.max_pips)
            .map(|(n, max)| n.min(max))
            .sum::<i32>();
        100 * (pips + total.min(self.max_cost)) + 5 * (total - self.max_cost).max(0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Score {
    pub value: i32,
    pub summon_sick_value: i32,
}

impl Score {
    pub(super) fn terminal(value: i32) -> Self {
        Self {
            value,
            summon_sick_value: value,
        }
    }

    // The caller handles any projected combat. This corresponds to
    // getScoreForGameStateImpl, including Java's truncating integer division.
    pub(super) fn board(g: &GameState, p: PlayerId, stats: DeckStats) -> Self {
        let player = &g.players[p.index()];
        if player.has_won {
            return Self::terminal(i32::MAX);
        }
        if !player.is_in_game() {
            return Self::terminal(i32::MIN);
        }
        let hand = player.hand.len() as i64;
        let kept = if player.max_hand_size < 0 {
            hand
        } else {
            hand.min(player.max_hand_size as i64)
        };
        let other_hands = g
            .players
            .iter()
            .filter(|o| o.is_in_game() && o.id != p)
            .map(|o| o.hand.len() as i64)
            .sum::<i64>();
        let their_life = opponents(g, p).map(|o| i64::from(o.life)).sum::<i64>();
        let divisor = g
            .players
            .iter()
            .filter(|o| o.is_in_game() && o.id != p)
            .count()
            .max(1) as i64;
        let mut value = hand - kept + 5 * kept - 4 * other_hands + 2 * i64::from(player.life)
            - 2 * their_life / divisor
            + i64::from(stats.mana_base(g, p));
        let before_main2 = matches!(
            g.turn.phase,
            Phase::Beginning | Phase::FirstMain | Phase::Combat
        );
        let mut sick = value;
        for &id in &g.battlefield {
            let Some(o) = g.object(id) else { continue };
            let ours = g.controller_of(o) == p;
            let v = i64::from(permanent(g, id)) * if ours { 1 } else { -1 };
            value += v;
            if !(ours
                && before_main2
                && g.is_summoning_sick(id)
                && g.calculated_card_types(id).contains(&CardType::Creature)
                && !o.has_static_ability_id(Key::Haste))
            {
                sick += v;
            }
        }
        let score = |n: i64| n.clamp(i32::MIN as i64 + 1, i32::MAX as i64 - 1) as i32;
        Self {
            value: score(value),
            summon_sick_value: score(sick),
        }
    }
}

// Search uses the real priority loop, including mana, stack triggers, targets,
// and replacement effects. A branch is always executed on fresh state.
use crate::TriggerQueue;
use ironsmith::{ExecutionProgress, PriorityLoopState, decision::GameResult};

#[derive(Clone)]
pub(super) struct Trial {
    pub actor: PlayerId,
    pub(super) card_index: usize,
    pub path: std::collections::VecDeque<Play>,
    pub(super) record: Option<(ObjectId, Announcement)>,
    pub(super) alternatives: Vec<Announcement>,
    pub(super) target_groups: Option<Box<announcement::TargetGroups>>,
    pub continuation: Option<Vec<LegalAction>>,
    pub failed: bool,
}

// Forge Plan.Decision ties the next spell to the score before casting,
// its slot in the candidate list and the total number of candidates.
// IronSmith can also check the exact object incarnation in the action.
#[derive(Clone)]
pub(super) struct Planned {
    initial: Score,
    index: usize,
    count: usize,
    play: Play,
}

impl Planned {
    fn matches(&self, g: &GameState, p: PlayerId, score: Score, actions: &[LegalAction]) -> bool {
        if self.initial != score
            || self.count != actions.len()
            || actions.get(self.index) != Some(&self.play.action)
        {
            return false;
        }
        let Some(targets) = &self.play.choices.targets else {
            return true;
        };
        let check = |id, program: &ironsmith::resolution::ResolutionProgram| {
            let requirements =
                ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                    g,
                    program,
                    p,
                    Some(id),
                    self.play.choices.modes.as_deref(),
                );
            let prompts: Vec<_> = requirements
                .into_iter()
                .map(|r| TargetRequirementContext {
                    description: r.description,
                    legal_targets: r.legal_targets,
                    legal_target_sets: r.legal_target_sets,
                    aggregate_constraint: r.aggregate_constraint,
                    min_targets: r.min_targets,
                    max_targets: r.max_targets,
                    additional_target_budget: r.additional_target_budget,
                    distinct_player_group: r.distinct_player_group,
                    shared_player_group: r.shared_player_group,
                })
                .collect();
            ironsmith::targeting::validate_flat_target_assignment(&prompts, targets)
        };
        match self.play.action {
            LegalAction::CastSpell { spell_id, .. } => g
                .object(spell_id)
                .and_then(|o| o.spell_effect.as_deref())
                .is_some_and(|program| check(spell_id, program)),
            LegalAction::ActivateAbility {
                source,
                ability_index,
            } => g.current_ability(source, ability_index).is_some_and(
                |a| matches!(&a.kind,AbilityKind::Activated(act) if check(source,&act.effects)),
            ),
            _ => false,
        }
    }
}

#[derive(Clone, PartialEq)]
struct Line {
    path: Vec<Play>,
    // One observation for every step after the root.
    before: Vec<(Score, usize, usize)>,
}

impl Line {
    fn schedule(&self) -> std::collections::VecDeque<Planned> {
        self.path
            .iter()
            .skip(1)
            .zip(&self.before)
            .map(|(play, &(initial, index, count))| Planned {
                play: play.clone(),
                initial,
                index,
                count,
            })
            .collect()
    }
}

pub(super) fn candidates(g: &GameState, c: &PriorityContext) -> Vec<LegalAction> {
    // ComputerUtilCard.dedupeCards runs before alternative costs and
    // abilities are expanded. Keep all actions of the first visible copy.
    let mut first = std::collections::BTreeMap::new();
    c.payment_proven_actions
        .as_deref()
        .unwrap_or(&c.actions)
        .iter()
        .filter(|action| match **action {
            LegalAction::CastSpell { spell_id, .. } => !g.is_face_down(spell_id),
            LegalAction::PlayLand { .. } | LegalAction::PlayLandBackFace { .. } => true,
            LegalAction::ActivateAbility {
                source,
                ability_index,
            } => g
                .current_ability(source, ability_index)
                .is_some_and(|a| !a.is_mana_ability()),
            _ => false,
        })
        .filter(|action| {
            let id = match **action {
                LegalAction::CastSpell { spell_id, .. } => spell_id,
                LegalAction::PlayLand { land_id } | LegalAction::PlayLandBackFace { land_id } => {
                    land_id
                }
                LegalAction::ActivateAbility { source, .. } => source,
                _ => return false,
            };
            if !g.players[c.player.index()].hand.contains(&id) || g.is_face_down(id) {
                return true;
            }
            let Some(o) = g.object(id) else { return false };
            *first
                .entry((o.owner.index(), o.name.as_str()))
                .or_insert(id)
                == id
        })
        .cloned()
        .collect()
}

impl Trial {
    pub fn next(&mut self, g: &GameState, c: &PriorityContext) -> Option<Play> {
        if self.failed || self.actor != c.player {
            return None;
        }
        if let Some(first) = self.path.front() {
            // Continue the plan only after the previous spell resolves.
            if !g.stack.is_empty() && self.continuation.is_some() {
                return None;
            }
            if c.actions.contains(&first.action) {
                if self.path.len() == 1 {
                    let source = match first.action {
                        LegalAction::CastSpell { spell_id, .. } => Some(spell_id),
                        LegalAction::ActivateAbility { source, .. } => Some(source),
                        _ => None,
                    };
                    self.record = source
                        .and_then(|id| g.object(id))
                        .map(|o| (o.stable_id.object_id(), first.choices.clone()));
                    let host = source
                        .and_then(|id| stable(g, id))
                        .zip(ability_key(&first.action));
                    with_effect_cache(|cache| cache.host = host);
                }
                self.continuation = Some(Vec::new());
                return self.path.pop_front();
            }
            self.failed = true;
        } else if g.stack.is_empty() && self.continuation.as_ref().is_some_and(Vec::is_empty) {
            self.continuation = Some(candidates(g, c));
        }
        None
    }
}

// SimulationController.effectCache. A search records the score change of
// a single-target announcement that did not improve the board, keyed by the
// original host, the ability and the original target. A later announcement
// of the same ability skips that target while its card score is unchanged,
// even deeper in the search. Objects created in a trial have no original.
#[derive(Default)]
pub(super) struct EffectCache {
    originals: std::collections::HashSet<ObjectId>,
    entries: Vec<CachedEffect>,
    // SimulationController.currentHostAndTarget for the running trial.
    host: Option<(ObjectId, String)>,
    target: Option<(ObjectId, ObjectId, i32)>,
}

struct CachedEffect {
    host: ObjectId,
    ability: String,
    target: ObjectId,
    target_score: i32,
}

thread_local! {
    static EFFECT_CACHE: std::cell::RefCell<Option<EffectCache>> =
        const { std::cell::RefCell::new(None) };
}

fn stable(g: &GameState, id: ObjectId) -> Option<ObjectId> {
    g.object(id).map(|o| o.stable_id.object_id())
}

// sa.toString() distinguishes alternative costs and the activated ability.
fn ability_key(action: &LegalAction) -> Option<String> {
    match action {
        LegalAction::CastSpell {
            from_zone,
            casting_method,
            ..
        } => Some(format!("cast {from_zone:?} {casting_method:?}")),
        LegalAction::ActivateAbility { ability_index, .. } => {
            Some(format!("ability {ability_index}"))
        }
        _ => None,
    }
}

// Each search owns a cache, like a SimulationController. Trials run one
// at a time on this thread, so the running announcement is kept here too.
struct CacheScope(Option<EffectCache>);

impl CacheScope {
    fn enter(g: &GameState) -> Self {
        let cache = EffectCache {
            originals: g
                .players
                .iter()
                .flat_map(|p| p.hand.iter().chain(&p.library).chain(&p.graveyard))
                .chain(&g.battlefield)
                .chain(&g.exile)
                .chain(&g.command_zone)
                .chain(g.stack.iter().map(|s| &s.object_id))
                .filter_map(|&id| stable(g, id))
                .collect(),
            ..Default::default()
        };
        Self(EFFECT_CACHE.with(|c| c.borrow_mut().replace(cache)))
    }
}

impl Drop for CacheScope {
    fn drop(&mut self) {
        let previous = self.0.take();
        EFFECT_CACHE.with(|c| *c.borrow_mut() = previous);
    }
}

pub(super) fn with_effect_cache<R>(f: impl FnOnce(&mut EffectCache) -> R) -> Option<R> {
    EFFECT_CACHE.with(|c| c.borrow_mut().as_mut().map(f))
}

impl EffectCache {
    fn begin_trial(&mut self) {
        self.host = None;
        self.target = None;
    }

    // SimulationController.setHostAndTarget, with the card score at the
    // announcement standing in for Forge's stale object if the target dies.
    pub(super) fn announce_target(&mut self, g: &GameState, target: Option<ObjectId>) {
        self.target = target.and_then(|id| Some((id, stable(g, id)?, permanent(g, id))));
    }

    // SimulationController.shouldSkipTarget compares the current card
    // score of the target with its score after the cached resolution.
    pub(super) fn skips(&self, g: &GameState, target: ObjectId) -> bool {
        let Some((host, ability)) = &self.host else {
            return false;
        };
        let Some(target_id) = stable(g, target) else {
            return false;
        };
        if !self.originals.contains(host) || !self.originals.contains(&target_id) {
            return false;
        }
        let score = permanent(g, target);
        self.entries.iter().any(|e| {
            e.host == *host
                && e.target == target_id
                && e.ability == *ability
                && e.target_score == score
        })
    }

    pub(super) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    // The resolved target as SimulationController.possiblyCacheResult
    // evaluates it, or None when the announcement cannot be cached.
    fn resolved(&self, g: &GameState) -> Option<(ObjectId, String, ObjectId, i32)> {
        let (host, ability) = self.host.clone()?;
        let (id, target, before) = self.target?;
        if !self.originals.contains(&host) || !self.originals.contains(&target) {
            return None;
        }
        let score = if stable(g, id) == Some(target) {
            permanent(g, id)
        } else {
            before
        };
        Some((host, ability, target, score))
    }
}

// The native arena can also be linked against a previously built engine.
// Use its public look permissions, mirroring GameState::library_top_viewable_by.
pub(super) fn visible_top(g: &GameState, owner: PlayerId, viewer: PlayerId) -> bool {
    if !g.static_library_top_visible_during_announcements(owner) {
        return false;
    }
    let own = viewer == owner || g.controlling_player_for(owner) == viewer;
    let grants = &g.effect_store.grant_registry;
    grants.grants_private_library_top_view_of(g, viewer, owner)
        || (own && grants.grants_private_library_top_view(g, owner))
        || g.battlefield.iter().any(|&id| {
            !g.is_phased_out(id)
                && (g.object_has_static_ability_id(id, Key::AllPlayersLookAtTopCardsOfLibraries)
                    || (g.current_controller(id) == Some(owner)
                        && (g.object_has_static_ability_id(
                            id,
                            Key::AllPlayersLookAtYourTopLibraryCard,
                        ) || (own
                            && g.object_has_static_ability_id(id, Key::LookAtTopCardOfLibrary)))))
        })
}

// All trials in one search start from the same observation. Preserve counts,
// incarnations, exact remembered positions and look permissions. Resolving
// a draw, mill or forced discard must not expose the real hidden cards.
pub(super) fn observation(g: &GameState, p: PlayerId) -> GameState {
    let mut copy = g.clone();
    let mut hide = |id| {
        if let Some(card) = copy.object_mut(id) {
            card.redact_to_hidden_card();
        }
    };
    for player in &g.players {
        for &id in &player.hand {
            if !g.physical_card_viewable_by(id, p) && !g.is_publicly_revealed_hidden_card(id) {
                hide(id);
            }
        }
        let known = g.known_library_positions(p, player.id);
        for (index, &id) in player.library.iter().rev().enumerate() {
            if known.get(&id) != Some(&(index, index))
                && !(index == 0 && visible_top(g, player.id, p))
            {
                hide(id);
            }
        }
    }
    copy
}

struct Window<'a> {
    game: &'a GameState,
    queue: &'a TriggerQueue,
    priority: &'a PriorityLoopState,
    player: PlayerId,
    stats: DeckStats,
    memory: &'a Memory,
}
// The engine only hands back a live cursor between complete stack
// resolutions. Reuse such a position for sibling continuations, preserving
// all triggers, passes, remembered choices and random state. When a land
// play or special action does not split the segment, replay from the most
// recent earlier boundary instead.
struct Checkpoint {
    game: GameState,
    queue: TriggerQueue,
    priority: Box<PriorityLoopState>,
    chooser: ForgeController,
    played: usize,
    segments: usize,
}
type Prefix = std::rc::Rc<Checkpoint>;

struct Outcome {
    prefix: Option<Prefix>,
    score: Score,
    more: Vec<LegalAction>,
    alternatives: Vec<Announcement>,
    target_groups: Option<Box<announcement::TargetGroups>>,
    announcement: Option<Announcement>,
    resolved: Option<(ObjectId, String, ObjectId, i32)>,
}

// GameSimulator.resolveStack resolves until the stack is empty, checking
// state-based actions and adding new triggers after every resolution.
// Forge has no limit. A branch that runs this many priority segments,
// carried across reused positions, is a loop and cannot be scored.
const MAX_SEGMENTS: usize = 512;

impl Window<'_> {
    fn play(&self, path: &[Play], prefix: Option<&Prefix>) -> Option<Outcome> {
        let start = prefix.map_or(0, |s| s.played);
        let trial = Trial {
            actor: self.player,
            card_index: 0,
            path: path[start..].iter().cloned().collect(),
            continuation: prefix.map(|_| Vec::new()),
            failed: false,
            record: None,
            alternatives: vec![],
            target_groups: None,
        };
        let (mut game, mut queue, mut cursor, mut chooser) = if let Some(s) = prefix {
            let mut chooser = s.chooser.clone();
            chooser.trial = Some(trial);
            (
                s.game.clone(),
                s.queue.clone(),
                Some(s.priority.clone()),
                chooser,
            )
        } else {
            (
                self.game.clone(),
                self.queue.clone(),
                Some(Box::new(self.priority.clone())),
                ForgeController::for_trial(self.game, self.player, self.memory, trial),
            )
        };
        let mut resume = prefix.cloned();
        with_effect_cache(EffectCache::begin_trial);
        let mut segments = prefix.map_or(0, |s| s.segments);
        while segments < MAX_SEGMENTS {
            let progress = ironsmith::game_loop::run_priority_segment_with(
                &mut game,
                &mut queue,
                &mut chooser,
                &mut cursor,
            )
            .ok()?;
            let trial = chooser.trial.as_mut()?;
            if trial.failed {
                return None;
            }
            match progress {
                ExecutionProgress::Pending(_) => return None,
                ExecutionProgress::GameOver(result) => {
                    if !trial.path.is_empty() {
                        return None;
                    }
                    return Some(Outcome {
                        prefix: None,
                        resolved: None,
                        score: projection::result(result, self.player)?,
                        more: vec![],
                        alternatives: std::mem::take(&mut trial.alternatives),
                        target_groups: trial.target_groups.take(),
                        announcement: trial.record.take().map(|(_, a)| a),
                    });
                }
                ExecutionProgress::Complete(()) if cursor.is_none() => {
                    if !trial.path.is_empty() {
                        return None;
                    }
                    let next = trial.continuation.take().unwrap_or_default();
                    let announcement = trial.record.take().map(|(_, a)| a);
                    let alternatives = std::mem::take(&mut trial.alternatives);
                    let target_groups = trial.target_groups.take();
                    let resolved = with_effect_cache(|cache| cache.resolved(&game)).flatten();
                    return Some(Outcome {
                        prefix: resume,
                        resolved,
                        score: projection::score(
                            &mut game,
                            &mut queue,
                            &mut chooser,
                            self.player,
                            self.stats,
                        )?,
                        more: next,
                        alternatives,
                        target_groups,
                        announcement,
                    });
                }
                ExecutionProgress::Complete(()) => {
                    segments += 1;
                    if !path.is_empty()
                        && path.len() <= max_depth()
                        && trial.path.is_empty()
                        && game.stack.is_empty()
                        && trial.continuation.as_ref().is_some_and(Vec::is_empty)
                    {
                        let mut saved = chooser.clone();
                        saved.trial = None;
                        resume = Some(std::rc::Rc::new(Checkpoint {
                            game: game.clone(),
                            queue: queue.clone(),
                            priority: cursor.clone()?,
                            chooser: saved,
                            played: path.len(),
                            segments,
                        }));
                    }
                }
            }
        }
        None
    }
}

/// Forge's SpellAbilityPicker. Compare complete lines
/// by score, then make the independent check for summoning sickness.
pub(crate) fn pick(
    g: &GameState,
    queue: &TriggerQueue,
    priority: &PriorityLoopState,
    ctx: &PriorityContext,
    memory: &mut Memory,
    stats: DeckStats,
    counts: &mut [u32; 3],
) -> Option<Play> {
    if priority.has_pending_action() || !ctx.actions.contains(&LegalAction::PassPriority) {
        return None;
    }
    // SpellAbilityPicker never responds to its own spell. Its timing
    // filter holds unrestricted nonland spells until the first main phase.
    if g.stack.last().is_some_and(|s| s.controller == ctx.player) {
        return Some(LegalAction::PassPriority.into());
    }
    let mut planned = std::mem::take(&mut memory.planned);
    let mut actions = candidates(g, ctx);
    if g.turn.phase == Phase::Beginning && !actions.is_empty() {
        actions.retain(|a| {
            matches!(
                a,
                LegalAction::PlayLand { .. } | LegalAction::PlayLandBackFace { .. }
            )
        });
        if actions.is_empty() {
            return Some(LegalAction::PassPriority.into());
        }
    }
    if actions.is_empty() {
        return None;
    }
    counts[0] = counts[0].saturating_add(1);
    // The browser defers payment proofs to its UI worker. Trials have
    // no worker, so build their legal menus synchronously and restore
    // the caller's settings on every exit, including rejected branches.
    let _settings = crate::planner::AnalysisSettings::enter();
    let observed = observation(g, ctx.player);
    let window = Window {
        game: &observed,
        queue,
        priority,
        player: ctx.player,
        stats,
        memory,
    };
    let base = window.play(&[], None)?.score;
    if let Some(step) = planned.pop_front()
        && step.matches(g, ctx.player, base, &actions)
    {
        memory.planned = planned;
        return Some(step.play);
    }
    let can_wait = g.stack.is_empty()
        && matches!(
            (g.turn.phase, g.turn.step),
            (Phase::FirstMain, _)
                | (
                    Phase::Combat,
                    Some(Step::BeginCombat | Step::DeclareAttackers)
                )
        );
    let later: Vec<_> = actions
        .iter()
        .filter(|a| can_wait && instant_speed(g, a))
        .cloned()
        .collect();
    let (best, mut selected, schedule) = search(&window, base, actions, counts)?;
    if best.summon_sick_value <= base.summon_sick_value
        || (!later.is_empty() && wait_for_blockers(&window, base, best, later, counts))
    {
        selected = LegalAction::PassPriority.into();
    } else {
        memory.planned = schedule;
    }
    let pilot = super::priority(g, ctx, || 0, &mut memory.clone(), &[]);
    if pilot.as_ref() != Some(&selected.action) {
        counts[2] = counts[2].saturating_add(1);
    }
    Some(selected)
}

fn instant_speed(g: &GameState, action: &LegalAction) -> bool {
    match *action {
        LegalAction::CastSpell{spell_id,..}=>g.object(spell_id).is_some_and(|o|
            o.card_types.contains(&CardType::Instant) || o.has_static_ability_id(Key::Flash)),
        LegalAction::ActivateAbility{source,ability_index}=>g.current_ability(source,ability_index)
            .is_some_and(|a|matches!(&a.kind,AbilityKind::Activated(act) if act.timing != ironsmith::ability::ActivationTiming::SorcerySpeed)),
        _=>false
    }
}

// SpellAbilityPicker.createNewPlan compares the whole line now with
// actions which can wait for the opposing block declaration. A tie
// preserves the choice for the later window, with fresh targets.
fn wait_for_blockers(
    window: &Window<'_>,
    base: Score,
    best: Score,
    later: Vec<LegalAction>,
    counts: &mut [u32; 3],
) -> bool {
    let mut game = window.game.clone();
    let mut queue = window.queue.clone();
    let mut chooser = ForgeController::for_trial(
        &game,
        window.player,
        window.memory,
        Trial {
            actor: window.player,
            card_index: 0,
            path: Default::default(),
            continuation: None,
            failed: false,
            record: None,
            alternatives: vec![],
            target_groups: None,
        },
    );
    if projection::to_blockers(
        &mut game,
        &mut queue,
        &mut chooser,
        window.player,
        window.stats,
    )
    .is_none()
    {
        return false;
    }
    let priority = PriorityLoopState::new(game.players_in_game());
    let delayed = Window {
        game: &game,
        queue: &queue,
        priority: &priority,
        ..*window
    };
    search(&delayed, base, later, counts).is_some_and(|(after, _, _)| {
        after.value >= best.value && after.summon_sick_value > base.summon_sick_value
    })
}

fn search(
    window: &Window<'_>,
    base: Score,
    actions: Vec<LegalAction>,
    counts: &mut [u32; 3],
) -> Option<(Score, Play, std::collections::VecDeque<Planned>)> {
    let _cache = CacheScope::enter(window.game);
    let mut schedule = std::collections::VecDeque::new();
    let mut best = base;
    let mut selected: Play = LegalAction::PassPriority.into();
    // Forge runs all continuations of each play before advancing to
    // its next announcement, then the next opening action. A strict
    // score comparison makes this order observable even on ties.
    let mut pending: Vec<_> = actions
        .into_iter()
        .rev()
        .map(|a| {
            (
                Line {
                    path: vec![a.into()],
                    before: vec![],
                },
                None,
                None::<Box<announcement::TargetGroups>>,
            )
        })
        .collect();
    let mut valid = false;
    while let Some((mut line, start, groups)) = pending.pop() {
        if let Some(mut groups) = groups {
            let Some(next) = groups.next() else {
                continue;
            };
            // Queue the sibling before attempting to resolve this branch.
            // Even a failed payment leaves the next assignment available.
            pending.push((line.clone(), start.clone(), Some(groups)));
            line.path.last_mut()?.choices = next;
        }
        let Some(Outcome {
            score,
            more,
            mut alternatives,
            target_groups,
            announcement,
            prefix,
            resolved,
        }) = window.play(&line.path, start.as_ref())
        else {
            continue;
        };
        if let Some(choices) = announcement {
            line.path.last_mut()?.choices = choices;
        }
        // SimulationController.possiblyCacheResult keeps only target
        // announcements that did not improve on the score before them.
        let initial = line.before.last().map_or(base, |b| b.0);
        let delta = i64::from(score.value) - i64::from(initial.value);
        if let Some((host, ability, target, target_score)) = resolved
            && delta <= 0
            && line.path.last()?.choices.caches_target()
        {
            with_effect_cache(|cache| {
                cache.entries.push(CachedEffect {
                    host,
                    ability,
                    target,
                    target_score,
                })
            });
        }
        valid = true;
        counts[1] = counts[1].saturating_add(1);
        if score.value > best.value {
            best = score;
            selected = line.path[0].clone();
            schedule = line.schedule();
            if best.value == i32::MAX {
                break;
            }
        }
        // SpellAbilityChoicesIterator advances the last card choice first,
        // then targets and finally modes. Stable sorting preserves menu order.
        alternatives.sort_by_key(Announcement::choice_order);
        let mut insert_at = pending.len();
        for choices in alternatives.into_iter().rev() {
            let is_mode = choices.is_mode_choice();
            let mut alternate = line.clone();
            alternate.path.last_mut()?.choices = choices;
            if !pending
                .iter()
                .any(|(other, _, groups)| groups.is_none() && other == &alternate)
            {
                pending.push((alternate, start.clone(), None));
                if is_mode {
                    insert_at = pending.len();
                }
            }
        }
        if let Some(groups) = target_groups {
            pending.insert(insert_at, (line.clone(), start.clone(), Some(groups)));
        }
        if line.path.len() > max_depth() {
            continue;
        }
        let count = more.len();
        for (index, action) in more.into_iter().enumerate().rev() {
            // The continuation menu comes from the redacted simulation,
            // so it can include plays newly enabled by the previous action.
            let mut next = line.clone();
            next.before.push((score, index, count));
            next.path.push(action.into());
            pending.push((next, prefix.clone(), None));
        }
    }
    if !valid {
        return None;
    }
    Some((best, selected, schedule))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::curriculum::{creature, mana};

    #[test]
    fn trials_only_resolve_visible_identities() {
        let [p, q] = [0, 1].map(PlayerId::from_index);
        let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
        let unit = creature("Probe", (3, 3)).mana_cost(mana(3)).build();
        let hand = g.create_object_from_definition(&unit, p, Zone::Hand);
        let hidden = g.create_object_from_definition(&unit, q, Zone::Hand);
        let unknown = g.create_object_from_definition(&unit, p, Zone::Library);
        let known = g.create_object_from_definition(&unit, p, Zone::Library);
        let their_card = g.create_object_from_definition(&unit, q, Zone::Library);
        g.remember_library_group(p, p, &[known], false);
        let copy = observation(&g, p);
        for id in [hidden, unknown, their_card] {
            let o = copy.object(id).unwrap();
            assert!(!o.is_creature());
            assert!(o.mana_cost.is_none());
            assert_eq!(o.stable_id, g.object(id).unwrap().stable_id);
            assert!(g.object(id).unwrap().is_creature());
        }
        for id in [hand, known] {
            assert!(copy.object(id).unwrap().is_creature());
        }
        g.reveal_hand_this_turn(q);
        assert!(observation(&g, p).object(hidden).unwrap().is_creature());
    }

    #[test]
    fn java_board_scores() {
        let probe = |size| creature("Probe", (size, size)).mana_cost(mana(3)).build();
        let filler = probe(2);
        let mut cases = 0;
        for line in include_str!("reference/evaluation.txt").lines() {
            let mut fields = line.split_whitespace().map(|x| x.parse::<i32>().unwrap());
            let [count, phase, hand, life, size, value, summon_sick_value] =
                std::array::from_fn(|_| fields.next().unwrap());
            let mut g = GameState::new((0..count).map(|i| format!("P{i}")).collect(), 20);
            g.turn.turn_number = 5;
            g.turn.active_player = PlayerId::from_index(1);
            g.turn.phase = if phase == 1 {
                Phase::FirstMain
            } else {
                Phase::NextMain
            };
            g.turn.step = None;
            let p = PlayerId::from_index(0);
            for i in 0..count {
                let id = PlayerId::from_index(i as u8);
                g.players[id.index()].life = if i == 0 { life } else { 21 - 4 * i };
                let n = if i == 0 { hand } else { i * 2 };
                for _ in 0..n {
                    g.create_object_from_definition(&filler, id, Zone::Hand);
                }
            }
            if size > 0 {
                let id = g.create_object_from_definition(&probe(size), p, Zone::Battlefield);
                g.set_summoning_sick(id);
            }
            assert_eq!(
                Score::board(&g, p, DeckStats::default()),
                Score {
                    value,
                    summon_sick_value
                },
                "{line}"
            );
            cases += 1;
        }
        assert_eq!(cases, 180);
    }
}
