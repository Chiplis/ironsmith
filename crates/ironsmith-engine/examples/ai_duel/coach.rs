//! Offline information-set search. Hidden identities never enter the sampling
//! pool. Construct it from public counts and the actor's own hand instead.
use crate::{
    Agent, CardDefinition, GameState, Model, PlayerId, Rng, Seat, Zone, advanced, duel::Duel,
    interaction::Lists,
};
use ironsmith::{TurnRunnerState, decision::GameResult};
use serde_json::{Value, json};
use std::collections::BTreeMap;
type Catalog<'a> = BTreeMap<&'a str, &'a CardDefinition>;

#[derive(Clone, Default)]
pub struct Line {
    pub seat: usize,
    pub turn: u32,
    pub deep: bool,
    pub attack: bool,
    pub skip_land: bool,
    pub mask: usize,
    pub seen: [bool; 2],
    pub expected: Option<Value>,
    pub applied: bool,
}
impl Line {
    pub fn decide(&mut self, menu: &Value) -> Option<bool> {
        let t = menu["turn"].as_u64()? as u32;
        let at = match t.checked_sub(self.turn)? {
            0 => 0,
            2 => 1,
            _ => return None,
        };
        if self.seen[at]
            || menu["p"] != self.seat
            || self.attack != (menu["kind"] == "attack")
            || (!self.attack && self.skip_land && menu["rows"][0][9].as_f64() == Some(1.))
        {
            return None;
        }
        self.seen[at] = true;
        if self.expected.as_ref().is_some_and(|v| v != menu) {
            return None;
        }
        self.applied = true;
        Some(self.mask & (1 << at) != 0)
    }
}

fn sample(
    g: &GameState,
    lists: &Lists,
    defs: &Catalog<'_>,
    actor: usize,
    rng: Rng,
) -> Result<GameState, String> {
    sample_with_belief(g, lists, defs, actor, rng, 1.)
}

pub fn sample_with_belief(
    g: &GameState,
    lists: &Lists,
    defs: &Catalog<'_>,
    actor: usize,
    rng: Rng,
    interaction_weight: f32,
) -> Result<GameState, String> {
    sample_prior(g, lists, defs, actor, rng, interaction_weight, None, false)
}

pub fn sample_prior(
    g: &GameState,
    lists: &Lists,
    defs: &Catalog<'_>,
    actor: usize,
    rng: Rng,
    interaction_weight: f32,
    learned: Option<&BTreeMap<String, f32>>,
    respect_knowledge: bool,
) -> Result<GameState, String> {
    sample_visible(
        g,
        lists,
        defs,
        actor,
        rng,
        interaction_weight,
        learned,
        respect_knowledge,
        None,
    )
}

// A spell can be drawn and then leave the hand before the next checkpoint.
// Compare only successive hands visible to the same player. IDs are used
// for equality within a hand history, never to infer a hidden library slot.
#[derive(Default)]
pub struct DrawHistory {
    viewer: Option<usize>,
    snapshots: Vec<(usize, Vec<(ironsmith::ObjectId, String)>)>,
}
impl DrawHistory {
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn observe(&mut self, g: &GameState, actor: usize) {
        assert_eq!(*self.viewer.get_or_insert(actor), actor);
        let player = &g.players[actor];
        let size = player.library.len();
        if self.snapshots.last().is_some_and(|(n, hand)| {
            *n == size && hand.iter().map(|(id, _)| id).eq(player.hand.iter())
        }) {
            return;
        }
        let cards = player
            .hand
            .iter()
            .filter_map(|&id| g.object(id).map(|o| (id, o.name.to_string())))
            .collect();
        self.snapshots.push((size, cards));
    }

    fn ordered(&self, g: &GameState, actor: usize, end: usize) -> Option<Vec<&str>> {
        if self.viewer != Some(actor) || self.snapshots.len() < 2 {
            return None;
        }
        let mut size = g.players[actor].library.len();
        let mut previous: Vec<_> = g.players[actor].hand.iter().copied().collect();
        let mut names = Vec::new();
        for (n, cards) in &self.snapshots {
            let count = size.checked_sub(*n)?;
            let start = names.len();
            for (id, name) in cards {
                if !previous.contains(id) {
                    names.push(name.as_str());
                }
            }
            if names.len() - start != count {
                return None;
            }
            previous = cards.iter().map(|&(id, _)| id).collect();
            size = *n;
        }
        (size == end).then_some(names)
    }

    fn place(&self, g: &GameState, actor: usize, end: usize, pool: &mut [&CardDefinition]) -> bool {
        let Some(names) = self.ordered(g, actor, end) else {
            return false;
        };
        if names.is_empty() || names.len() > pool.len() {
            return false;
        }
        // Test the whole sequence before changing any slots, including
        // multiplicities. Draws are taken from the end of the library.
        let mut proposal = pool.to_vec();
        for (i, name) in names.into_iter().enumerate() {
            let n = proposal.len() - i;
            let Some(j) = proposal[..n].iter().position(|d| d.name() == name) else {
                return false;
            };
            proposal.swap(j, n - 1);
        }
        pool.copy_from_slice(&proposal);
        true
    }
}

// Public card counts at a decision within a priority window. They can
// differ from the counts at the last restartable engine checkpoint.
pub struct Evidence {
    pub unseen: [crate::interaction::List; 2],
    pub libraries: [usize; 2],
    known: [BTreeMap<usize, String>; 2],
    own_hand: Vec<String>,
    pub history: DrawHistory,
}
impl Evidence {
    pub fn at(g: &GameState, lists: &Lists, actor: usize) -> Self {
        let mut unseen = std::array::from_fn(|i| lists.unseen(g, i));
        let viewer = g.players[actor].id;
        let known = std::array::from_fn(|i| {
            let p = &g.players[i];
            let visible = g.known_library_positions(viewer, p.id);
            let mut exact = BTreeMap::new();
            for (depth, &id) in p.library.iter().rev().enumerate() {
                if (visible.get(&id) == Some(&(depth, depth))
                    || g.is_publicly_revealed_hidden_card(id))
                    && let Some(o) = g.object(id)
                {
                    exact.insert(depth, o.name.to_string());
                }
            }
            let revealed: Vec<_> = g.individually_revealed_hand_cards(p.id).collect();
            let all = i == actor || g.hand_revealed_by_effect(p.id);
            for &id in &p.hand {
                if (all || revealed.contains(&id) || g.is_publicly_revealed_hidden_card(id))
                    && let Some(o) = g.object(id)
                    && let Some(n) = unseen[i].get_mut(o.name.as_str())
                {
                    *n = n.saturating_sub(1);
                }
            }
            exact
        });
        Self {
            unseen,
            known,
            libraries: std::array::from_fn(|i| g.players[i].library.len()),
            own_hand: Vec::new(),
            history: DrawHistory::default(),
        }
    }

    // A paused native prompt can follow several draws within the same
    // resolution. Only the viewer sees the order in their own hand.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn at_prompt(g: &GameState, lists: &Lists, actor: usize) -> Self {
        let mut info = Self::at(g, lists, actor);
        info.own_hand = g.players[actor]
            .hand
            .iter()
            .map(|&id| g.object(id).map(|o| o.name.to_string()))
            .collect::<Option<Vec<_>>>()
            .unwrap_or_default();
        info
    }

    fn match_draw_order(&self, top: &mut [&CardDefinition]) {
        let Some(start) = self.own_hand.len().checked_sub(top.len()) else {
            return;
        };
        // Reorder only an exact multiset match. A discard, shuffle or
        // different effect may have interleaved with the observed draws.
        let mut remaining = top.to_vec();
        let mut ordered = Vec::with_capacity(top.len());
        for name in self.own_hand[start..].iter().rev() {
            let Some(i) = remaining.iter().position(|d| d.name() == name) else {
                return;
            };
            ordered.push(remaining.swap_remove(i));
        }
        top.copy_from_slice(&ordered);
    }
}

pub fn sample_visible(
    g: &GameState,
    lists: &Lists,
    defs: &Catalog<'_>,
    actor: usize,
    mut rng: Rng,
    interaction_weight: f32,
    learned: Option<&BTreeMap<String, f32>>,
    respect_knowledge: bool,
    evidence: Option<&Evidence>,
) -> Result<GameState, String> {
    // Unknown face-down battlefield and exile cards could otherwise enter
    // the public subtraction and leak through abilities in the checkpoint.
    if g.battlefield
        .iter()
        .chain(g.exile.iter())
        .chain(g.command_zone.iter())
        .any(|&id| g.is_face_down(id))
    {
        return Err("face-down public zone".into());
    }
    let mut copy = g.clone();
    for seat in 0..2 {
        let mut unseen = lists.unseen(g, seat);
        let player = &g.players[seat];
        let viewer = g.players[actor].id;
        let known = if respect_knowledge {
            g.known_library_positions(viewer, player.id)
        } else {
            Default::default()
        };
        let mut intervals = BTreeMap::<_, Vec<_>>::new();
        for (&id, &(lo, hi)) in &known {
            if lo != hi {
                if evidence.is_none() {
                    return Err("unordered known library group".into());
                }
                intervals.entry((lo, hi)).or_default().push(id);
            }
        }
        // Randomize *from the interval*, never the actual permutation.
        // An incomplete interval has anonymous members that the engine
        // tracks by object id. Reject it instead of shrinking the bounds.
        let mut positions = BTreeMap::new();
        for ((lo, hi), mut ids) in intervals {
            ids.sort_unstable_by_key(|&id| (g.object(id).map(|o| o.name.clone()), id));
            let mut slots: Vec<_> = (lo..=hi).collect();
            if ids.len() != slots.len() || hi >= player.library.len() {
                return Err("invalid library interval".into());
            }
            for id in ids {
                let slot = slots.swap_remove(rng.next() as usize % slots.len());
                positions.insert(id, player.library.len() - 1 - slot);
            }
        }
        let exposed: Vec<_> = if respect_knowledge {
            g.individually_revealed_hand_cards(player.id).collect()
        } else {
            vec![]
        };
        let mut remove = vec![];
        let mut pinned = [vec![], vec![]];
        let mut hand = 0;
        for (zone, ids) in [&player.library, &player.hand].into_iter().enumerate() {
            for (i, &id) in ids.iter().enumerate() {
                let visible = (zone == 1 && seat == actor)
                    || (respect_knowledge
                        && (known.contains_key(&id)
                            || g.is_publicly_revealed_hidden_card(id)
                            || (zone == 1
                                && (g.hand_revealed_by_effect(player.id)
                                    || exposed.contains(&id)))));
                if visible {
                    let o = g.object(id).ok_or("missing known card")?;
                    let qty = unseen
                        .get_mut(o.name.as_str())
                        .ok_or("unknown visible card")?;
                    *qty = qty.checked_sub(1).ok_or("inconsistent visible cards")?;
                    if respect_knowledge {
                        pinned[zone].push((positions.get(&id).copied().unwrap_or(i), id))
                    }
                } else {
                    remove.push(id);
                    hand += zone;
                }
            }
        }
        let mut pool = vec![];
        for (name, n) in unseen {
            let d = *defs.get(name.as_str()).ok_or("missing definition")?;
            pool.extend(std::iter::repeat_n(d, n));
        }
        if pool.len() != remove.len() {
            return Err("public count mismatch".into());
        }
        remove.sort_unstable();
        for id in remove {
            copy.remove_object(id)
        }
        for i in (1..pool.len()).rev() {
            pool.swap(i, (rng.next() % (i as u64 + 1)) as usize)
        }
        // The starting shuffle is uniform. Bias only the opponent's
        // hypothetical hand. A second shuffle keeps remaining draws uniform.
        if hand > 0 && (interaction_weight != 1. || learned.is_some()) {
            let mana = crate::interaction::mana_up(g, seat);
            let weights: BTreeMap<_, _> = lists
                .profiles(seat)
                .map(|(name, _, f)| {
                    let instant = f.contains_key("type.instant")
                        && f.get("mana_value").copied().unwrap_or(0.) <= mana as f32;
                    (
                        name,
                        if let Some(prior) = learned {
                            prior.get(name).copied().unwrap_or(1.).clamp(0.05, 20.)
                        } else if instant {
                            interaction_weight.clamp(0.25, 4.)
                        } else {
                            1.
                        },
                    )
                })
                .collect();
            for i in 0..hand {
                let w = |d: &&CardDefinition| weights.get(d.name()).copied().unwrap_or(1.);
                let mut threshold =
                    (rng.next() >> 40) as f32 / 16777216. * pool[i..].iter().map(w).sum::<f32>();
                for j in i..pool.len() {
                    threshold -= w(&pool[j]);
                    if threshold <= 0. {
                        pool.swap(i, j);
                        break;
                    }
                }
            }
            for i in (hand + 1..pool.len()).rev() {
                pool.swap(i, hand + (rng.next() % (i - hand + 1) as u64) as usize);
            }
        }
        if let Some(now) = evidence {
            // If a spell became public since the checkpoint, include it
            // in a random slot of the hypothetical opposing hand. Own new
            // draws are proposed at the top in random order. No real
            // hidden-zone slot or unknown identity is used to do either.
            let draws = player.library.len().saturating_sub(now.libraries[seat]);
            let n = pool.len();
            let mut slots: Vec<_> = if seat == actor {
                (n.saturating_sub(draws).max(hand)..n).collect()
            } else {
                (0..hand).collect()
            };
            let mut needed = BTreeMap::new();
            for d in &pool {
                *needed.entry(d.name()).or_insert(0usize) += 1;
            }
            let mut taken = vec![false; n];
            for (name, count) in needed {
                let missing =
                    count.saturating_sub(now.unseen[seat].get(name).copied().unwrap_or(0));
                for _ in 0..missing.min(slots.len()) {
                    let j = slots.swap_remove(rng.next() as usize % slots.len());
                    let k = (0..n)
                        .find(|&i| !taken[i] && pool[i].name() == name)
                        .ok_or("inconsistent public history")?;
                    pool.swap(j, k);
                    taken[j] = true;
                }
            }
            // A multi-card draw can expose the order of the cards just
            // assigned. Never reorder a pinned slot or an unknown card.
            if seat == actor
                && draws > 0
                && draws <= n
                && pinned[0].iter().all(|&(pos, _)| pos < now.libraries[seat])
            {
                if now.history.place(g, actor, now.libraries[seat], &mut pool) {
                    taken[n - draws..].fill(true);
                    // Removing a particular copy of a repeated name can bias
                    // the remaining order. Shuffle only still-unknown slots.
                    for i in (1..n - draws).rev() {
                        pool.swap(i, rng.next() as usize % (i + 1));
                    }
                } else if draws > 1 && taken[n - draws..].iter().all(|&seen| seen) {
                    now.match_draw_order(&mut pool[n - draws..]);
                }
            }
            // Reproduce a newly observed scry or revealed top card, even
            // when the actor has not drawn anything yet. Only exact
            // positions from the decision maker's view provide constraints.
            for (&depth, name) in &now.known[seat] {
                let Some(index) = player.library.len().checked_sub(1 + draws + depth) else {
                    continue;
                };
                if pinned[0].iter().any(|&(pos, _)| pos == index) {
                    continue;
                }
                let j = hand + index - pinned[0].iter().filter(|&&(pos, _)| pos < index).count();
                if j >= n || taken[j] {
                    continue;
                }
                if let Some(k) = (0..n).find(|&i| !taken[i] && pool[i].name() == name) {
                    pool.swap(j, k);
                    taken[j] = true;
                }
            }
        }
        for (i, d) in pool.into_iter().enumerate() {
            let zone = if i < hand { Zone::Hand } else { Zone::Library };
            copy.create_object_from_definition(d, PlayerId::from_index(seat as u8), zone);
        }
        // Restore known positions without consulting the identity or order of
        // the replaced cards. Reinsert in ascending order after removal.
        for (zone, items) in pinned.iter_mut().enumerate() {
            if items.is_empty() {
                continue;
            }
            let p = &mut copy.players[seat];
            let ids = if zone == 0 {
                &mut p.library
            } else {
                &mut p.hand
            };
            items.sort_unstable();
            for &(_, id) in items.iter() {
                if !ids.remove_id(id) {
                    return Err("lost known card".into());
                }
            }
            for &(offset, id) in items.iter() {
                if offset > ids.len() {
                    return Err("invalid known position".into());
                }
                ids.insert(offset, id);
            }
        }
    }
    Ok(copy)
}

fn rollout(
    mut state: Duel,
    lists: &Lists,
    model: &Model,
    line: Line,
) -> Result<(Value, f32, bool, bool), String> {
    let actor = line.seat;
    let root = line.turn;
    let horizon = root + if line.deep { 6 } else { 2 };
    let attack = line.attack;
    let mut bot = Agent::predictor(model, lists);
    bot.spells = true;
    bot.prompts.strategy = true;
    bot.prompts.line = Some(line);
    for _ in 0..(if bot.prompts.line.as_ref().unwrap().deep {
        640
    } else {
        256
    }) {
        let turn = state.game.turn.turn_number;
        if turn >= horizon && matches!(state.runner.state(), TurnRunnerState::NextMain) {
            let p = model
                .combat
                .as_ref()
                .ok_or("no evaluator")?
                .probability(&advanced::board(&state.game));
            let score = if state.game.turn.active_player.index() == actor {
                p
            } else {
                1. - p
            };
            return Ok((
                bot.prompts.menus.first().ok_or("no menu")?.clone(),
                score,
                false,
                bot.prompts.line.unwrap().seen[1],
            ));
        }
        if turn > horizon {
            return Err("no horizon".into());
        }
        if let Some(outcome) = state.step(&mut bot, true)? {
            let score = match outcome {
                GameResult::Winner(w) => f32::from(w.index() == actor),
                GameResult::Draw => 0.5,
                _ => return Err("partial result".into()),
            };
            return Ok((
                bot.prompts.menus.first().ok_or("no menu")?.clone(),
                score,
                true,
                bot.prompts.line.unwrap().seen[1],
            ));
        }
        if bot.prompts.menus.is_empty()
            && (attack
                || turn > root
                || matches!(state.runner.state(), TurnRunnerState::BeginCombat))
        {
            return Err("no menu".into());
        }
    }
    Err("step budget".into())
}

fn teach(
    root: &Duel,
    lists: &Lists,
    defs: &Catalog<'_>,
    model: &Model,
    line: &Line,
) -> Result<(Value, Value, usize), String> {
    let mut scores = [[0.; 4]; 2];
    let mut menu = None;
    let mut terminal = 0;
    let mut follow = 0;
    for (world, row) in scores.iter_mut().enumerate() {
        let mut start = root.clone();
        // Independent of the real shuffle seed and hidden-zone contents.
        let salt = 0x93e8a491852c7531
            ^ ((line.turn as u64) << 16)
            ^ ((world as u64) << 8)
            ^ line.seat as u64;
        start.game = sample(&root.game, lists, defs, line.seat, Rng(salt))?;
        for mask in 0..4 {
            let (mut chosen, p, done, next) = rollout(
                start.clone(),
                lists,
                model,
                Line {
                    mask,
                    ..line.clone()
                },
            )?;
            let take = mask % 2 == 1;
            if chosen["alt"] != take {
                return Err("wrong action".into());
            }
            chosen["alt"] = json!(false);
            if menu.as_ref().is_some_and(|m| m != &chosen) {
                return Err("inconsistent root".into());
            }
            menu = Some(chosen);
            terminal += usize::from(done);
            follow += usize::from(next);
            row[mask] = p;
        }
    }
    // Commit to one follow-up rule across both worlds. Maximizing independently
    // inside each world would give the search knowledge the actor lacks.
    let values = aggregate(&scores);
    let pick = usize::from(values[1] > values[0] + 0.012);
    let root = menu.unwrap();
    let record = json!({"menu":root,"scores":scores,"values":values,"chosen":pick,"terminal":terminal,"follow":follow});
    Ok((root, record, pick))
}

fn aggregate(scores: &[[f32; 4]; 2]) -> [f32; 2] {
    let mean = |i: usize| (scores[0][i] + scores[1][i]) * 0.5;
    [0, 1].map(|i| mean(i).max(mean(i + 2)))
}

/// Training coaches both seats. The paired search audit enables the same
/// decisions on one seat only, then plays the game to completion.
pub(crate) struct Search<'a> {
    defs: Catalog<'a>,
    model: &'a Model,
    seat: Option<usize>,
    counts: [[usize; 2]; 2],
    pub deep: bool,
    pub lessons: Vec<Value>,
    pub skips: BTreeMap<String, u32>,
}
impl<'a> Search<'a> {
    pub fn new(decks: &'a [Vec<CardDefinition>; 2], model: &'a Model, seat: Option<usize>) -> Self {
        Self {
            defs: decks.iter().flatten().map(|d| (d.name(), d)).collect(),
            model,
            seat,
            counts: [[0; 2]; 2],
            deep: false,
            lessons: vec![],
            skips: BTreeMap::new(),
        }
    }
    pub fn step(
        &mut self,
        live: &mut Duel,
        bot: &mut Agent<'_>,
    ) -> Result<Option<GameResult>, String> {
        let t = live.game.turn.turn_number;
        let seat = live.game.turn.active_player.index();
        let attack = matches!(
            live.runner.state(),
            TurnRunnerState::DeclareAttackersDecision
        );
        let mut pending = None;
        if (3..=14).contains(&t)
            && self.seat.is_none_or(|p| seat == p)
            && (attack || matches!(live.runner.state(), TurnRunnerState::FirstMain))
            && self.counts[seat][attack as usize] < 2
            && live.game.stack.is_empty()
        {
            let line = Line {
                turn: t,
                deep: self.deep,
                seat,
                attack,
                skip_land: t % 3 != 0,
                ..Default::default()
            };
            match teach(live, &bot.lists, &self.defs, self.model, &line) {
                Ok((expected, record, mask)) => {
                    bot.prompts.strategy = true;
                    bot.prompts.line = Some(Line {
                        expected: Some(expected),
                        mask,
                        ..line
                    });
                    pending = Some(record)
                }
                Err(error) => *self.skips.entry(error).or_insert(0u32) += 1,
            }
        }
        let result = live.step(bot, true);
        if let Some(record) = pending {
            if bot.prompts.line.take().unwrap().applied && result.is_ok() {
                self.counts[seat][attack as usize] += 1;
                self.lessons.push(record);
            } else {
                *self
                    .skips
                    .entry("live menu mismatch".to_string())
                    .or_insert(0) += 1
            }
            bot.prompts.strategy = false;
        }

        result
    }
}
pub fn collect(seed: u64, decks: &[Vec<CardDefinition>; 2], fmt: &str, model: &Model) -> Value {
    let (game, lists) = crate::deal_format(seed, decks, fmt);
    let mut search = Search::new(decks, model, None);
    let mut live = Duel::new(game);
    let mut bot = Agent::new([Seat::Network(model); 2], seed, false);
    bot.spells = true;
    bot.lists = lists;
    let mut stopped = None;
    for _ in 0..640 {
        if live.game.turn.turn_number > 14 || search.lessons.len() >= 6 {
            break;
        }
        match search.step(&mut live, &mut bot) {
            Ok(None) => {}
            Ok(Some(_)) => break,
            Err(e) => {
                stopped = Some(e);
                break;
            }
        }
    }
    json!({"lessons":search.lessons,"skips":search.skips,"stopped":stopped,"turn":live.game.turn.turn_number})
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hidden(g: &GameState) -> Vec<Vec<String>> {
        let mut zones = Vec::new();
        for p in &g.players {
            for zone in [&p.hand[..], &p.library[..]] {
                zones.push(
                    zone.iter()
                        .map(|&id| g.object(id).unwrap().name.to_string())
                        .collect(),
                );
            }
        }
        zones
    }

    #[test]
    fn open_list_worlds_keep_the_viewers_known_library_cards() {
        let decks = [crate::deck(true), crate::deck(false)];
        let defs: Catalog = decks.iter().flatten().map(|d| (d.name(), d)).collect();
        let (mut g, lists) = crate::deal_format(17, &decks, "legacy");
        let viewer = g.players[0].id;
        let owner = g.players[1].id;
        let n = g.players[1].library.len();
        let cards = [g.players[1].library[1], g.players[1].library[n - 1]];
        g.remember_library_group(viewer, owner, &cards, false);
        for seed in 1..5 {
            let world = sample_prior(&g, &lists, &defs, 0, Rng(seed), 1., None, true).unwrap();
            assert_eq!(world.players[1].library[1], cards[0]);
            assert_eq!(world.players[1].library[n - 1], cards[1]);
            assert_eq!(
                world.known_library_positions(viewer, owner),
                g.known_library_positions(viewer, owner)
            );
        }
        g.remember_library_group(viewer, owner, &cards, true);
        assert!(sample_prior(&g, &lists, &defs, 0, Rng(4), 1., None, true).is_err());
    }

    #[test]
    fn condition_only_on_newly_visible_draws() {
        let decks = [crate::deck(true), crate::deck(false)];
        let defs: Catalog = decks.iter().flatten().map(|d| (d.name(), d)).collect();
        let (g, lists) = crate::deal_format(17, &decks, "legacy");
        let before = hidden(&g);
        let mut observed = g.clone();
        let seat = g.players[0].id;
        let top = *g.players[0].library.last().unwrap();
        observed.remember_library_group(seat, seat, &[top], false);
        let info = Evidence::at(&observed, &lists, 0);
        assert!(Evidence::at(&observed, &lists, 1).known[0].is_empty());
        for salt in 1..10 {
            let world =
                sample_visible(&g, &lists, &defs, 0, Rng(salt), 1., None, true, Some(&info))
                    .unwrap();
            assert_eq!(hidden(&world)[1].last(), before[1].last());
        }
        assert_eq!(hidden(&g), before);
    }

    #[test]
    fn ordered_draws_use_only_the_viewers_new_hand() {
        let decks = [crate::deck(true), crate::deck(false)];
        let defs: Catalog = decks.iter().flatten().map(|d| (d.name(), d)).collect();
        let (g, lists) = crate::deal_format(17, &decks, "legacy");
        let before = hidden(&g);
        let n = before[1].len();
        let mut observed = g.clone();
        for _ in 0..3 {
            let id = *observed.players[0].library.last().unwrap();
            observed
                .move_object(id, Zone::Hand, ironsmith::events::EventCause::effect())
                .unwrap();
        }
        let info = Evidence::at_prompt(&observed, &lists, 0);
        let other = sample(&g, &lists, &defs, 0, Rng(321)).unwrap();
        assert_ne!(before[1], hidden(&other)[1]);
        let mut unknown = std::collections::BTreeSet::new();
        for salt in 1..10 {
            let draw = |state| {
                hidden(
                    &sample_visible(
                        state,
                        &lists,
                        &defs,
                        0,
                        Rng(salt),
                        1.,
                        None,
                        true,
                        Some(&info),
                    )
                    .unwrap(),
                )
            };
            let world = draw(&g);
            // Changing the secret library and other hand at the checkpoint
            // must leave the entire proposed world unchanged for a fixed salt.
            assert_eq!(world, draw(&other));
            assert_eq!(world[0], before[0]);
            assert_eq!(world[1][n - 3..], before[1][n - 3..]);
            unknown.insert((world[1][..n - 3].to_vec(), world[2].clone()));
        }
        assert!(unknown.len() > 1);
        assert_eq!(hidden(&g), before);
    }

    #[test]
    fn draw_history_survives_a_card_leaving_the_viewers_hand() {
        let decks = [crate::deck(true), crate::deck(false)];
        let defs: Catalog = decks.iter().flatten().map(|d| (d.name(), d)).collect();
        let (g, lists) = crate::deal_format(17, &decks, "legacy");
        let before = hidden(&g);
        let n = before[1].len();
        let mut observed = g.clone();
        let mut history = DrawHistory::default();
        let effect = ironsmith::events::EventCause::effect;
        let first = *observed.players[0].library.last().unwrap();
        observed.move_object(first, Zone::Hand, effect()).unwrap();
        history.observe(&observed, 0);
        let spent = *observed.players[0].hand.last().unwrap();
        observed
            .move_object(spent, Zone::Graveyard, effect())
            .unwrap();
        for _ in 0..3 {
            let id = *observed.players[0].library.last().unwrap();
            observed.move_object(id, Zone::Hand, effect()).unwrap();
        }
        history.observe(&observed, 0);
        assert!(history.ordered(&g, 1, n - 4).is_none());
        assert!(history.ordered(&g, 0, n - 3).is_none());
        let sequence = history.ordered(&g, 0, n - 4).unwrap();
        assert_eq!(
            sequence,
            before[1][n - 4..].iter().rev().collect::<Vec<_>>()
        );
        let mut info = Evidence::at_prompt(&observed, &lists, 0);
        info.history = history;
        let changed = sample(&g, &lists, &defs, 0, Rng(197)).unwrap();
        let mut tails = std::collections::BTreeSet::new();
        for seed in 1..8 {
            let draw = |state| {
                hidden(
                    &sample_visible(
                        state,
                        &lists,
                        &defs,
                        0,
                        Rng(seed),
                        1.,
                        None,
                        true,
                        Some(&info),
                    )
                    .unwrap(),
                )
            };
            let world = draw(&g);
            assert_eq!(world, draw(&changed));
            assert_eq!(world[1][n - 4..], before[1][n - 4..]);
            tails.insert(world[1][..n - 4].to_vec());
        }
        assert!(tails.len() > 1);
        assert_eq!(hidden(&g), before);
    }

    #[test]
    fn incomplete_history_keeps_the_original_proposal() {
        let decks = [crate::deck(true), crate::deck(false)];
        let (g, _) = crate::deal_format(17, &decks, "legacy");
        let mut history = DrawHistory::default();
        history.observe(&g, 0);
        let mut incomplete = g.clone();
        let id = *incomplete.players[0].library.last().unwrap();
        incomplete
            .move_object(id, Zone::Graveyard, ironsmith::events::EventCause::effect())
            .unwrap();
        history.observe(&incomplete, 0);
        let mut pool = [&decks[0][0], &decks[0][17], &decks[0][18]];
        let original = pool.map(|d| d.name());
        assert!(!history.place(&g, 0, incomplete.players[0].library.len(), &mut pool));
        assert_eq!(pool.map(|d| d.name()), original);
    }

    #[test]
    fn incomplete_draw_evidence_does_not_partially_permute_the_sample() {
        let decks = [crate::deck(true), crate::deck(false)];
        let (g, lists) = crate::deal_format(17, &decks, "legacy");
        let mut info = Evidence::at_prompt(&g, &lists, 0);
        let mut top = [&decks[0][0], &decks[0][17], &decks[0][18]];
        let original = top.map(|d| d.name());
        info.own_hand = vec!["absent".into(), original[0].into(), original[2].into()];
        info.match_draw_order(&mut top);
        assert_eq!(top.map(|d| d.name()), original);
        info.own_hand = original.map(str::to_owned).to_vec();
        info.match_draw_order(&mut top);
        assert_eq!(
            top.map(|d| d.name()),
            [original[2], original[1], original[0]]
        );
    }

    #[test]
    fn evidence_uses_public_counts_and_never_the_secret_permutation() {
        let decks = [crate::deck(true), crate::deck(false)];
        let defs: Catalog = decks.iter().flatten().map(|d| (d.name(), d)).collect();
        let (mut g, lists) = crate::deal_format(17, &decks, "legacy");
        let viewer = g.players[0].id;
        let owner = g.players[1].id;
        let n = g.players[1].library.len();
        let group = g.players[1].library[n - 4..].to_vec();
        g.remember_library_group(viewer, owner, &group, true);
        let mut alternate = g.clone();
        for id in group.iter().rev() {
            let library = &mut alternate.players[1].library;
            assert!(library.remove_id(*id));
            library.insert(n - 1, *id);
        }
        let before = hidden(&g);
        let mut info = Evidence::at(&g, &lists, 0);
        // A spell from the opponent's hand is on the stack at the prompt.
        let spell = &before[2][0];
        *info.unseen[1].get_mut(spell).unwrap() -= 1;
        for salt in 1..10 {
            let draw = |state| {
                sample_visible(
                    state,
                    &lists,
                    &defs,
                    0,
                    Rng(salt),
                    1.,
                    None,
                    true,
                    Some(&info),
                )
                .unwrap()
            };
            let world = draw(&g);
            assert_eq!(hidden(&world), hidden(&draw(&alternate)));
            assert_eq!(
                world.known_library_positions(viewer, owner),
                g.known_library_positions(viewer, owner)
            );
            assert!(hidden(&world)[2].contains(spell));
        }
        assert_eq!(hidden(&g), before);
    }

    #[test]
    fn sampler_keeps_own_hand_and_ignores_actual_unknown_cards_and_order() {
        let decks = [crate::deck(true), crate::deck(false)];
        let defs: Catalog = decks.iter().flatten().map(|d| (d.name(), d)).collect();
        for fmt in ["legacy", "commander"] {
            let (game, lists) = crate::deal_format(17, &decks, fmt);
            let before = hidden(&game);
            for seat in 0..2 {
                let sampled = sample(&game, &lists, &defs, seat, Rng(5)).unwrap();
                let other = sample(&game, &lists, &defs, seat, Rng(987)).unwrap();
                let again = sample(&other, &lists, &defs, seat, Rng(5)).unwrap();
                assert_eq!(sampled.command_zone, game.command_zone);
                assert_eq!(hidden(&sampled)[2 * seat], before[2 * seat]);
                assert_eq!(
                    hidden(&sampled).iter().map(Vec::len).collect::<Vec<_>>(),
                    before.iter().map(Vec::len).collect::<Vec<_>>()
                );
                assert_ne!(
                    hidden(&sampled)[2 * (seat ^ 1)],
                    hidden(&other)[2 * (seat ^ 1)]
                );
                assert_ne!(hidden(&sampled)[2 * seat + 1], hidden(&other)[2 * seat + 1]);
                assert_eq!(hidden(&sampled), hidden(&again));
                assert_eq!(hidden(&game), before);
            }
        }
    }

    #[test]
    fn face_down_position_is_not_used() {
        let decks = [crate::deck(true), crate::deck(false)];
        let defs: Catalog = decks.iter().flatten().map(|d| (d.name(), d)).collect();
        let (mut g, lists) = crate::deal_format(18, &decks, "legacy");
        let id = g.create_object_from_definition(
            &decks[0][0],
            PlayerId::from_index(0),
            Zone::Battlefield,
        );
        assert!(g.set_face_down(id));
        assert!(matches!(sample(&g,&lists,&defs,1,Rng(9)), Err(s) if s=="face-down public zone"));
    }

    #[test]
    fn one_follow_up_rule_must_work_in_both_worlds() {
        let matrix = [[1., 0.4, 0., 0.6], [0., 0.4, 1., 0.6]];
        assert_eq!(aggregate(&matrix), [0.5, 0.6]);
    }

    #[test]
    fn interventions_only_apply_once_per_requested_turn_and_seat() {
        let mut line = Line {
            seat: 1,
            turn: 5,
            attack: true,
            mask: 2,
            ..Default::default()
        };
        let root = json!({"turn":5,"kind":"attack","p":1});
        assert_eq!(line.decide(&json!({"turn":5,"kind":"attack","p":0})), None);
        assert_eq!(
            line.decide(&json!({"turn":5,"kind":"priority","p":1})),
            None
        );
        assert_eq!(line.decide(&root), Some(false));
        assert_eq!(line.decide(&root), None);
        assert_eq!(line.decide(&json!({"turn":6,"kind":"attack","p":1})), None);
        let follow = json!({"turn":7,"kind":"attack","p":1});
        assert_eq!(line.decide(&follow), Some(true));
        assert_eq!(line.decide(&follow), None);

        let mut live = Line {
            seat: 1,
            turn: 5,
            attack: true,
            mask: 1,
            expected: Some(json!({"different":true})),
            ..Default::default()
        };
        assert_eq!(live.decide(&root), None);
        assert!(!live.applied);
    }
}
