// SPDX-License-Identifier: GPL-3.0-or-later
//! Forge default duel controller. The engine owns legality, costs, and the stack.
//! This policy sees only the acting hand, public facts, and offered choices.
//! See NOTICE.md for attribution and the reference revision.
mod ambush;
mod source_tag;
mod animate;
mod anti_buffed;
mod aristocrat;
mod attack_hazards;
mod attack_rules;
mod attribute;
mod backlash;
mod balance;
mod barrens;
mod bids;
mod binary;
mod blight;
mod blink;
mod chain;
mod chance;
mod choose_card;
mod charge;
mod choices;
mod color_choice;
mod combat;
mod combat_hints;
mod combat_predict;
mod consult;
mod copy;
mod counters_all;
mod controller;
mod cost_choice;
mod costs;
mod counter_choice;
mod counter_pick;
mod debuff;
mod deck;
mod discard;
mod donate;
mod earth;
mod effect;
mod endure;
mod energy;
mod enlist;
mod etb_prevented;
use spell::entrance;
mod equipment;
mod evaluate;
mod exert;
mod exile;
mod fight;
mod fog;
mod forecast;
mod free_spell;
mod generic;
mod intuition;
mod kinds;
mod land_removal;
mod level;
mod library;
pub(crate) use library::{order, partition};
mod life;
mod lotus;
mod mill;
mod opening;
mod loyalty;
pub(crate) use lotus::reserve;
mod magnet;
mod mana_order;
mod merge;
mod multiplayer;
mod name_exceptions;
mod nyx;
mod optional;
mod ordering;
mod payment;
mod pending;
mod permanent;
mod piles;
mod planar;
mod pongify;
mod play;
pub use controller::ForgeController;
pub use source_tag::{DecisionSource, Origin};
use multiplayer::{opponents, weakest};
mod process;
mod production;
mod profile;
mod proliferate;
mod punishers;
pub(crate) use proliferate::proliferate;
mod replacement;
mod ritual;
mod scry;
mod sideboard;
mod siege;
mod simulation;
mod small;
pub(crate) use simulation::{DeckStats, pick};
mod special;
mod spell;
mod state;
mod survival;
mod tokens;
mod tribe;
mod tribute;
mod upgrade;
mod triggers;
mod trick;
mod voting;
mod who;
pub use profile::Profile;
#[cfg(test)]
mod tests;

use crate::{cards, fallback, interaction::Lists};
pub(crate) use choices::*;
pub(crate) use combat::{attackers, blockers, combat_distribution};
use evaluate::{body, permanent, value};
use ironsmith::{
    AbilityKind, CardType, GameState, Object, ObjectId, PlayerId, Zone,
    decision::LegalAction,
    decisions::context::*,
    game_state::{Phase, Step, Target},
};
use ironsmith_core::StaticAbilityId as Key;
use spell::Plan;
pub(crate) use spell::Role;

pub(crate) fn spell_role(program: &ironsmith::resolution::ResolutionProgram) -> Role {
    Plan::from_program(program).at(0)
}

pub(crate) fn friendly_aura(o: &Object) -> bool {
    spell::aura_role(o) == Role::Grow
}

#[derive(Clone, Default)]
pub(crate) struct Memory {
    pub(crate) profile: Profile,
    pub(crate) seat_profiles: std::sync::Arc<[Profile]>,
    redraws: usize,
    low_curve: bool,
    creature_scores: Option<std::sync::Arc<library::Creatures>>,
    arrangement: Option<library::Arrangement>,
    // Intuition evaluates mana availability before its own cost is paid.
    search_origin: Option<(ObjectId, std::sync::Arc<GameState>)>,
    registered_deck: Option<std::sync::Arc<[ironsmith::cards::CardDefinition]>>,
    pub(crate) starting_gates: Option<usize>,
    sequence: u64,
    payment_rolls: Option<(ObjectId, usize)>,
    // Choosing among the PlayBeforeLandDrop cards only.
    before_land: bool,
    shuffle_sequence: u64,
    pub(crate) suggestion: Option<simulation::Play>,
    planned: std::collections::VecDeque<simulation::Planned>,
    native_search: Option<(DeckStats, [u32; 3])>,
    // The object and the revision must both match, so shuffling or
    // moving a card invalidates the observation even if it returns on top.
    revealed_top: Option<(ObjectId, ObjectId, u64)>,
    viewed_library: Option<(ObjectId, PlayerId)>,
    counter_roll: Option<(ObjectId, u64)>,
    // Re-evaluate the actual legal menu when an announcement asks for targets.
    // Never carry a target id across a rollback or zone change.
    intent: Option<(ObjectId, Plan)>,
    activations: Vec<(ObjectId, usize)>,
    attackers: Vec<ObjectId>,
    exert_aggressive: bool,
    // Bands announced by reinforceWithBanding for the last declaration.
    bands: Vec<Vec<ObjectId>>,
    enlisting: Vec<ObjectId>,
    predicted_attack: Vec<(ObjectId, bool)>,
    held: Vec<ObjectId>,
    // AiCardMemory ANIMATED_THIS_TURN.
    animated: Vec<ObjectId>,
    fog: Option<fog::Reservation>,
    trick_mana: Vec<ObjectId>,
    sacrifice: Vec<ObjectId>,
    pending: Option<pending::Pending>,
    repeat_draw: Option<(ObjectId, u32)>,
    // Targets chosen for a spell or ability, read when paying its cost.
    pub(crate) chosen_targets: Option<(ObjectId, Vec<ObjectId>)>,
    // The handler behind the last priority decision. "fallback" marks a
    // choice Forge never made: the first legal action, taken because
    // passing was not allowed.
    pub(crate) source: &'static str,
}

impl Memory {
    pub fn new(seed: u64) -> Self {
        Self {
            sequence: seed ^ 0x5deece66d,
            shuffle_sequence: seed.rotate_left(17) ^ 0x5deece66d,
            ..Default::default()
        }
    }
    // MyRandom is shared across controllers in a match. Transfer only
    // its cursor on seat changes, keeping hidden information, tactical
    // decisions and cloned simulations independent.
    pub(crate) fn resume_random(&mut self, previous: &Self) {
        self.sequence = previous.sequence;
    }
    fn bits(&mut self, n: u8) -> u64 {
        self.sequence = self.sequence.wrapping_mul(0x5deece66d).wrapping_add(11) & ((1 << 48) - 1);
        self.sequence >> (48 - n)
    }
    fn roll(&mut self, bound: u64) -> u64 {
        loop {
            let bits = self.bits(31);
            if bound.is_power_of_two() {
                return bits * bound >> 31;
            }
            if bits - bits % bound + bound - 1 <= i32::MAX as u64 {
                return bits % bound;
            }
        }
    }
    // CharmAi and ChooseCompanionAi use Collections.shuffle independently of
    // MyRandom. A separate seeded stream makes local replays stable.
    fn shuffle_modes(&mut self, order: &mut [usize]) {
        std::mem::swap(&mut self.sequence, &mut self.shuffle_sequence);
        for end in (1..order.len()).rev() {
            let other = self.roll((end + 1) as u64) as usize;
            order.swap(end, other);
        }
        std::mem::swap(&mut self.sequence, &mut self.shuffle_sequence);
    }
    fn percent_roll(&mut self) -> u64 {
        self.roll(100)
    }
    fn fraction(&mut self) -> f32 {
        self.bits(24) as f32 / 16_777_216.0
    }

    // ComputerUtilCombat.lifeInDanger samples one probability, then tests
    // it once per possible extra point on the selected profile.
    fn danger_threshold(&mut self) -> i32 {
        let (min, max) = self.profile.settings().danger;
        let chance = self.roll(80) + 5;
        min + (min..max).filter(|_| self.percent_roll() < chance).count() as i32
    }
    // AiBlockController reads the settings of the defending player,
    // even when it runs as part of the attacking player's forecast.
    fn profile_for(&self, p: PlayerId) -> Profile {
        self.seat_profiles
            .get(p.index())
            .copied()
            .unwrap_or(self.profile)
    }
    fn considers_trade(
        &mut self,
        player: &ironsmith::Player,
        attacker: &evaluate::Body,
        blocker: &evaluate::Body,
    ) -> bool {
        // wouldLikeToRandomlyTrade evaluates saving a planeswalker first,
        // including when the current attack is aimed at the player.
        let profile = self.profile_for(player.id);
        let _protect_walker = self.percent_roll() < profile.settings().save_walker;
        self.percent_roll() < combat::trade_chance(player, profile, attacker, blocker)
    }
    // CounterAi rolls once per spell. Repeated presentation and alternative
    // costs must not buy a fresh roll or advance the opponent's policy RNG.
    fn counter(&mut self, g: &GameState, p: PlayerId, source: ObjectId) -> bool {
        let Some(top) = g.stack.last() else {
            return false;
        };
        if !g.are_opponents(p, top.controller) {
            return false;
        }
        if top.ability_id.is_some() {
            return true;
        }
        let key = top.object_id;
        if !g.can_be_countered_from_source(key, source, p, None, true) {
            return false;
        }
        // CounterAi refuses an unless cost the controller can pay before
        // rolling the per-spell chance.
        if g.object(source)
            .and_then(|o| o.spell_effect.as_deref())
            .is_some_and(|program| counter_pick::affordable_unless(g, p, program, true))
        {
            return false;
        }
        if g.is_face_down(key) {
            return true;
        }
        let Some(spell) = g.object(key) else {
            return false;
        };
        let settings = self.profile.settings();
        // CounterAi counts an indeterminate X as three mana.
        let cost = mana_value(spell)
            + if spell.mana_cost.as_ref().is_some_and(|m| m.has_x()) {
                3
            } else {
                0
            };
        let chance = match cost {
            1 => Some(settings.counter[0]),
            2 => Some(settings.counter[1]),
            3 => Some(100),
            _ => None,
        };
        if chance.is_some() && self.counter_roll.is_none_or(|(id, _)| id != key) {
            self.counter_roll = Some((key, self.percent_roll()));
        }
        if cost >= settings.counter_min as i32 {
            return chance.is_none_or(|threshold| {
                self.counter_roll.is_some_and(|(_, roll)| roll < threshold)
            });
        }
        // These exceptions only override the minimum-CMC check, not the
        // probability gate when the spell already satisfies that minimum.
        if spell.aura_attach_filter.is_some()
            || cost == 0
                && spell.is_permanent()
                && spell.abilities.iter().any(|a| a.is_mana_ability())
        {
            return true;
        }
        spell
            .spell_effect
            .as_deref()
            .is_some_and(|program| Plan::from_program(program).counter_exception(self.profile))
    }
    pub(crate) fn view(
        &mut self,
        g: &GameState,
        p: PlayerId,
        cards: &[ObjectId],
        c: &ViewCardsContext,
    ) {
        if c.zone == Zone::Library && c.viewer == p {
            self.viewed_library = c.source.map(|source| (source, c.subject));
        }
        if c.zone == Zone::Library
            && c.viewer == p
            && c.public
            && let Some(source) = c.source
            && let [id] = cards
            && g.players[c.subject.index()].library.last() == Some(id)
        {
            self.revealed_top = Some((source, *id, g.library_top_revision(c.subject)));
        }
    }
    pub(crate) fn set_simulation(&mut self, deck: &[ironsmith::cards::CardDefinition]) {
        self.native_search = Some((DeckStats::from_deck(deck), [0; 3]));
        self.planned.clear();
        self.suggestion = None;
    }

    pub(crate) fn auto_pass(&mut self, g: &GameState, p: PlayerId) {
        self.observe_stack(g, p);
        // Forge considers even unaffordable instants each time priority
        // passes. Their damage and removal forecasts advance the match RNG.
        let main = g.turn.active_player == p
            && g.stack.is_empty()
            && matches!(g.turn.phase, Phase::FirstMain | Phase::NextMain);
        if self.native_search.is_none()
            && g.players[p.index()].hand.iter().any(|&id| {
                g.object(id).is_some_and(|o| {
                    o.has_static_ability_id(Key::Flash)
                        || (o.spell_effect.is_some()
                            && (main || o.card_types.contains(&CardType::Instant)))
                })
            })
            && let Ok(c) = PriorityContext::new(g, p, vec![LegalAction::PassPriority])
        {
            priority(g, &c, || 0, self, &[]);
        }
    }

    pub fn next_turn(&mut self) {
        self.revealed_top = None;
        self.arrangement = None;
        self.viewed_library = None;
        self.search_origin = None;
        self.counter_roll = None;
        self.payment_rolls = None;
        self.activations.clear();
        self.attackers.clear();
        self.exert_aggressive = false;
        self.enlisting.clear();
        self.predicted_attack.clear();
        self.held.clear();
        self.animated.clear();
        self.trick_mana.clear();
        self.fog = None;
        self.pending = None;
        self.repeat_draw = None;
        self.suggestion = None;
        self.planned.clear();
        self.intent = None;
    }
}

fn mana_value(o: &Object) -> i32 {
    o.mana_cost
        .as_ref()
        .map_or(0, |m| m.mana_value().min(10000) as i32)
}

fn mulligan(
    profile: Profile,
    hand: usize,
    mana: usize,
    bottom: usize,
    library: usize,
    lands: usize,
) -> bool {
    // ComputerUtil.scoreHand, default MULLIGAN_THRESHOLD. The library ratio
    // uses integer division. Only zero and negative scores cause a redraw.
    let threshold = profile.settings().mulligan;
    if hand.saturating_sub(bottom) < threshold || lands == 0 || (hand == threshold && mana > 0) {
        return false;
    }
    if mana < 2 {
        return library / lands <= 6;
    }
    (mana == hand || (hand >= 7 && mana + 1 == hand)) && library / lands >= 2
}
pub(crate) fn starting_lands(lists: &Lists, p: PlayerId) -> usize {
    lists
        .profiles(p.index())
        .filter(|(_, _, f)| f.contains_key("type.land"))
        .map(|(_, n, _)| n)
        .sum::<usize>()
}

fn redraw(g: &GameState, p: PlayerId, mut lands: usize, memory: &Memory) -> bool {
    let player = &g.players[p.index()];
    let mut mana = 0;
    for &id in &player.hand {
        if let Some(o) = g.object(id) {
            if o.is_land() {
                lands = lands.saturating_sub(1)
            }
            if mana_value(o) == 0 && (o.is_land() || o.card_types.contains(&CardType::Artifact)) {
                mana += 1
            }
        }
    }
    // A Living End in hand lowers the score below the hand size.
    if opening::holds_living_end(g, p) {
        return opening::score_hand(g, p, memory.redraws, lands, memory.profile) <= 0;
    }
    mulligan(
        memory.profile,
        player.hand.len(),
        mana,
        memory.redraws,
        player.library.len(),
        lands,
    )
}

const COLORS: [&str; 6] = ["White", "Blue", "Black", "Red", "Green", "Colorless"];
fn outputs(f: &cards::Features) -> [bool; 6] {
    std::array::from_fn(|i| {
        let c = COLORS[i];
        f.contains_key(&format!("intrinsic.output.{c}"))
            || f.contains_key(&format!("activated.output.{c}"))
            || (i < 5
                && (f.contains_key("effect.AddManaOfAnyColorEffect")
                    || f.contains_key("effect.AddManaOfAnyOneColorEffect")))
    })
}

// AiController.chooseBestLandToPlay and GameStateEvaluator.evaluateLand.
struct Lands {
    supply: [i32; 6],
    available: i32,
    basic: [bool; 5],
    first: bool,
    one_drop: [bool; 5],
    need_untapped: bool,
    hold_tapped: bool,
    hold_untapped: bool,
}
const BASIC: [&str; 5] = ["Plains", "Island", "Swamp", "Mountain", "Forest"];
impl Lands {
    fn new(g: &GameState, p: PlayerId) -> Self {
        let mut s = Self {
            supply: [0; 6],
            available: 0,
            basic: [false; 5],
            first: true,
            one_drop: [false; 5],
            need_untapped: false,
            hold_tapped: false,
            hold_untapped: false,
        };
        let mut mana = g.players[p.index()].mana_pool.total().min(10000) as i32;
        let mut paid = 0;
        let mut free = false;
        let mut other_permanent = false;
        let mut activation = false;
        let mut on_entry = false;
        for &id in &g.battlefield {
            if g.is_face_down(id) || g.is_phased_out(id) {
                continue;
            }
            let Some(o) = g.object(id) else { continue };
            if g.controller_of(o) != p {
                continue;
            }
            other_permanent |= !o.is_land();
            for ability in o.abilities.iter() {
                match &ability.kind {
                    AbilityKind::Activated(a) => {
                        activation |= a
                            .mana_cost
                            .costs()
                            .iter()
                            .any(|c| c.mana_cost_ref().is_some_and(|m| m.mana_value() > 0));
                    }
                    AbilityKind::Triggered(t) => on_entry |= production::land_trigger(t),
                    _ => (),
                }
            }
            if !o.is_land() && !o.abilities.iter().any(|a| a.is_mana_ability()) {
                continue;
            }
            let f = cards::features(o);
            let src = production::Production::from(
                o,
                &f,
                g.is_tapped(id) || (o.is_creature() && g.is_summoning_sick(id)),
            );
            mana += src.estimate;
            free |= src.free;
            paid += src.paid;
            for (n, count) in s.supply.iter_mut().zip(src.pips) {
                *n += count;
            }
            if !o.is_land() {
                continue;
            }
            s.first = false;
            for (i, c) in BASIC.iter().enumerate() {
                s.basic[i] |= f.contains_key(&format!("subtype.{c}"));
            }
        }
        if !free && paid > 0 {
            mana -= paid;
        }
        s.available = mana;
        let max_increase = g.players[p.index()]
            .hand
            .iter()
            .filter_map(|&id| g.object(id))
            .filter(|o| o.is_land() && !o.has_static_ability_id(Key::EntersTapped))
            .map(|o| production::Production::from(o, &cards::features(o), false).maximum)
            .max()
            .unwrap_or(0);
        let mut cheapest = i32::MAX;
        let mut total = 0;
        for &id in &g.players[p.index()].hand {
            let Some(o) = g.object(id) else { continue };
            if o.is_land() {
                continue;
            }
            let mv = mana_value(o);
            cheapest = cheapest.min(mv);
            total += mv;
            s.need_untapped |= mana > 6
                || max_increase > 0
                    && ((mv > mana && mv <= mana + max_increase)
                        || mv >= mana && o.mana_cost.as_ref().is_some_and(|cost| cost.has_x()));
            if mv == 1 {
                for (i, color) in ironsmith::Color::ALL.iter().enumerate() {
                    s.one_drop[i] |= o.colors().contains(*color)
                }
            }
        }
        // AiController.isSafeToHoldLandDropForMain2, Default profile.
        // A compiled entry trigger may need the land before combat.
        if g.turn.phase == Phase::FirstMain
            && g.turn.turn_number > 2
            && other_permanent
            && !on_entry
        {
            s.hold_tapped = true;
            let can_cast = cheapest > 0 && mana + 1 >= cheapest;
            s.hold_untapped = !activation && !(can_cast && mana <= total);
        }
        s
    }
    fn hold(&self, o: &Object) -> bool {
        if o.has_static_ability_id(Key::EntersTapped) {
            self.hold_tapped
        } else {
            self.hold_untapped
        }
    }
    fn score(&self, o: &Object) -> i32 {
        let (timely, color, value) = self.rank(o);
        if !timely {
            value - 5000
        } else if color > 0 {
            1000 + 100 * color
        } else {
            value
        }
    }
    fn rank(&self, o: &Object) -> (bool, i32, i32) {
        let f = cards::features(o);
        let src = production::Production::from(o, &f, false);
        let timely = !self.need_untapped || !o.has_static_ability_id(Key::EntersTapped);
        let mut score = land_score(o, &src);
        for (i, count) in src.pips.iter().enumerate() {
            score += count * 50 / (self.supply[i] + 1);
            if self.first && i < 5 && self.one_drop[i] && (*count > 0 || src.colors >= 5) {
                // First matching land in WUBRG order wins before evaluation.
                return (timely, 5 - i as i32, 0);
            }
        }
        for (i, c) in BASIC.iter().enumerate() {
            if !self.basic[i] && f.contains_key(&format!("subtype.{c}")) {
                score += 25
            }
        }
        (timely, 0, score)
    }
}

fn land_value(o: &Object, f: &cards::Features) -> i32 {
    land_score(o, &production::Production::from(o, f, false))
}
fn land_score(o: &Object, src: &production::Production) -> i32 {
    let mut score = 3 + 3 * src.colors + 100 * src.maximum;
    for ability in o.abilities.iter() {
        match &ability.kind {
            AbilityKind::Static(s) if s.id() != Key::EntersTapped => score += 6,
            AbilityKind::Activated(_) if !ability.is_mana_ability() => {
                let a = cards::ability_features(ability);
                score += if !a.contains_key("activated.cost.tap") {
                    25
                } else if a.contains_key("activated.cost.sacrifice") {
                    10
                } else {
                    50
                };
            }
            _ => (),
        }
    }
    score
}

pub(crate) fn priority(
    g: &GameState,
    c: &PriorityContext,
    deck_lands: impl FnOnce() -> usize,
    memory: &mut Memory,
    failed: &[LegalAction],
) -> Option<LegalAction> {
    use LegalAction::*;
    let p = c.player;
    if !barrens::before_main2(g) {
        memory.held.clear();
    }
    memory.observe_stack(g, p);
    let allowed = |a: &&LegalAction| {
        !failed.contains(a)
            && (matches!(a, PassPriority)
                || c.payment_proven_actions
                    .as_ref()
                    .is_none_or(|proven| proven.contains(a)))
    };
    let mut actions: Vec<_> = c.actions.iter().filter(allowed).collect();
    actions.retain(|a| !punishers::refuses(g, p, a));
    let has = |a: &LegalAction| actions.contains(&a);
    memory.intent = None;
    memory.predicted_attack.clear();
    // A synchronous DecisionMaker receives ordinary priority only after
    // triggers have been put on the stack. Trial players always pass on
    // the other seats, so a fresh pass tracker suffices here. The browser
    // supplies the actual cursor and trigger queue via prepare_search.
    if failed.is_empty()
        && memory.suggestion.is_none()
        && let Some((stats, mut counts)) = memory.native_search.take()
    {
        // Leave search disabled on trial copies and on the comparison pilot.
        memory.suggestion = pick(
            g,
            &crate::TriggerQueue::new(),
            &ironsmith::PriorityLoopState::new(g.players_in_game()),
            c,
            memory,
            stats,
            &mut counts,
        );
        memory.native_search = Some((stats, counts));
    }
    let play = memory.suggestion.take().filter(|play| has(&play.action));
    let suggestion = play.as_ref().map(|play| play.action.clone());
    if suggestion == Some(PassPriority) {
        memory.source = "search";
        return suggestion;
    }
    if has(&KeepOpeningHand) {
        memory.source = "mulligan";
        if has(&TakeMulligan) && redraw(g, p, deck_lands(), memory) {
            memory.redraws += 1;
            return Some(TakeMulligan);
        }
        return Some(KeepOpeningHand);
    }
    // AiController.chooseSaToActivateFromOpeningHand.
    if let Some(a) = opening::opening_actions(g, p, &actions).into_iter().next() {
        memory.source = "opening";
        return Some(a);
    }
    if let Some(a) = actions.iter().find(|a| matches!(a, BeginGame | ContinuePregame)) {
        memory.source = "pregame";
        return Some((**a).clone());
    }
    let copy_only = suggestion.is_none() && has(&PassPriority) && ordering::copy_only(g, p);
    if copy_only && !actions.iter().any(|a| ordering::copies_spell(g, a)) {
        memory.source = "ordering";
        return Some(PassPriority);
    }
    if suggestion.is_none()
        && let Some(a) = free_spell::before_land(g, c, memory, failed, &actions)
    {
        memory.source = "free_spell";
        return Some(a);
    }
    // AiController chooses a single land first, then decides whether
    // to hold that drop. It never substitutes a lower-ranked land just
    // because the best one can wait. Even obvious first-turn drops take
    // the profile roll before the turn-number and permanent checks.
    let mut lands = None;
    let mut land = None;
    for &a in &actions {
        if suggestion.as_ref().is_some_and(|forced| forced != a) {
            continue;
        }
        let (PlayLand { land_id } | PlayLandBackFace { land_id }) = *a else {
            continue;
        };
        let Some(o) = g.object(land_id) else { continue };
        if opening::redundant_legend(g, p, o) {
            continue;
        }
        let choices = lands.get_or_insert_with(|| Lands::new(g, p));
        let score = choices.rank(o);
        if land.is_none_or(|(best, _, _)| score > best) {
            land = Some((score, a, choices.hold(o)));
        }
    }
    if let Some((_, a, hold)) = land
        && (suggestion.is_some()
            || g.turn.phase != Phase::FirstMain
            || memory.percent_roll() >= memory.profile.settings().hold_land
            || !hold)
    {
        memory.source = if suggestion.is_some() { "search" } else { "land" };
        return Some(a.clone());
    }
    let fallback = actions.first().map(|a| (**a).clone());
    let mut deferred = if suggestion.is_none() {
        ordering::probes(g, p, &actions)
    } else {
        vec![]
    };
    if memory.before_land {
        deferred.retain(|a| free_spell::early(g, a));
    }
    let mut seen = std::collections::HashSet::new();
    if suggestion.is_none() {
        actions.extend(deferred.iter());
        ordering::sort(g, p, &mut actions, memory.profile)
    }
    let mut best = 0;
    let mut chosen = None;
    let mut intent = None;
    let mut living = false;
    let living_end = if suggestion.is_none() {
        opening::LivingEnd::new(g, p, memory)
    } else {
        None
    };
    for &a in &actions {
        if chosen.is_some() {
            break;
        }
        if suggestion.as_ref().is_some_and(|forced| forced != a) {
            continue;
        }
        match living_end.as_ref().and_then(|mode| mode.decide(g, p, a)) {
            Some(true) => {
                chosen = Some(a.clone());
                living = true;
                continue;
            }
            Some(false) => continue,
            None => (),
        }
        let mut plan = None;
        let score = match *a {
            CastSpell {
                spell_id: id,
                ref casting_method,
                ..
            } => {
                if g.is_face_down(id) {
                    continue;
                }
                let Some(o) = g.object(id) else { continue };
                let normal = ordering::hand_spell(a).is_some() && suggestion.is_none();
                if normal && !seen.insert(o.name.as_str()) {
                    continue;
                }
                let (score, choice) = spell::cast(g, p, id, o, casting_method, memory);
                if suggestion.is_none()
                    && choice.primary != Role::Counter
                    && ordering::build_storm(g, p, o, memory.profile)
                {
                    continue;
                }
                if suggestion.is_none()
                    && score > 0
                    && choice.primary == Role::Counter
                    && !memory.counter(g, p, id)
                {
                    continue;
                }
                // canPlaySa runs the spell handler first, then
                // canPlaySpellOrLandBasic checks the entry effects.
                if score > 0
                    && suggestion.is_none()
                    && o.is_permanent()
                    && !merge::is_mutate(o, &casting_method)
                    && (!entrance::willing(g, p, id, o, memory)
                        || free_spell::refuses(g, p, id, o))
                {
                    continue;
                }
                if normal
                    && score > 0
                    && let Some(cost) = o.mana_cost.as_deref()
                    && !cost.has_x()
                {
                    let (sources, declined) = ordering::payment_decision(g, p, id, cost, memory);
                    if declined {
                        continue;
                    }
                    if !deferred.contains(a)
                        && let Some(n) = sources
                    {
                        // When paying for real, ComputerUtilMana walks the
                        // source list from the start for each generic shard.
                        // Already tapped producers still get a reservation
                        // check before the tap cost rules them out.
                        let generic = n.min(cost.generic_mana_total_at_x(0) as usize);
                        memory.payment_rolls = Some((
                            o.stable_id.object_id(),
                            n + generic * generic.saturating_sub(1) / 2,
                        ));
                    }
                }
                if deferred.contains(a) {
                    continue;
                }
                plan = Some((o.stable_id.object_id(), choice));
                score
            }
            ActivateAbility {
                source,
                ability_index,
            }
            | ActivateManaAbility {
                source,
                ability_index,
            } => {
                let Some(ability) = g.current_ability(source, ability_index) else {
                    continue;
                };
                let AbilityKind::Activated(act) = &ability.kind else {
                    continue;
                };
                let Some(o) = g.object(source) else { continue };
                let key = (o.stable_id.object_id(), ability_index);
                let times = memory.activations.iter().filter(|&&k| k == key).count();
                let f = cards::ability_features(&ability);
                if (ability.is_mana_ability() || matches!(a, ActivateManaAbility { .. }))
                    && !nyx::matches(act)
                    && !ritual::considered(g, source, act)
                {
                    continue;
                }
                if (times > 0
                    && !energy::matches(act)
                    && !f.contains_key("activated.cost.mana")
                    && !act
                        .mana_cost
                        .costs()
                        .iter()
                        .any(|cost| cost.life_amount().is_some_and(|n| n > 0)))
                    || times >= 8
                    || costs::life_total(act).is_some_and(|n| !costs::life_ok(g, p, n, 1))
                {
                    continue;
                }
                let (score, choice) =
                    spell::program_score(g, p, source, &act.effects, false, Some(act), memory);
                if score > 0
                    && (!costs::activation(g, p, source, act, &choice, times, memory)
                        || choice.primary == Role::Counter
                            && !counter_pick::discard_hand_ok(g, p, act))
                {
                    continue;
                }
                if choice.reorder_top && times > 0 {
                    continue;
                }
                if choice.kind
                    == Some(ironsmith_core::effect_capabilities::EffectKind::SurveilEffect)
                    && g.can_lose_game(p)
                    && act
                        .mana_cost
                        .costs()
                        .iter()
                        .filter_map(|c| c.life_amount())
                        .any(|life| {
                            let who = &g.players[p.index()];
                            i64::from(who.life) - i64::from(life)
                                < i64::from(who.starting_life)
                                    * i64::from(memory.profile.settings().surveil_life)
                                    / 100
                        })
                {
                    continue;
                }
                let score = if choice.strategy == special::Sequence::GateWin {
                    if special::gate_search(g, p, memory) {
                        700
                    } else {
                        0
                    }
                } else {
                    special::activation(g, p, source, act, &choice, score)
                };
                let loss = if act
                    .mana_cost
                    .costs()
                    .iter()
                    .any(|cost| cost.is_sacrifice_self())
                    && !o.is_land()
                {
                    permanent(g, source)
                } else {
                    0
                };
                plan = Some((o.stable_id.object_id(), choice));
                score - loss
            }
            TurnFaceUp { creature_id, .. }
                if state::willing(g, p, creature_id, state::Change::Up, memory) =>
            {
                700
            }
            SpecialAction(ironsmith::SpecialAction::RollPlanarDie) => {
                if !planar::willing(g, p, memory) {
                    continue;
                }
                30
            }
            SpecialAction(_) | OpenExiledCardForPlay { .. } | CastExiledCardFaceDown { .. }
                if g.turn.active_player == p && g.stack.is_empty() =>
            {
                30
            }
            _ => continue,
        };
        if score > best || suggestion.is_some() {
            best = score;
            chosen = Some(a.clone());
            intent = plan;
        }
    }
    memory.source = match (&chosen, &intent) {
        _ if suggestion.is_some() => "search",
        (Some(_), _) if living => "opening",
        (Some(_), Some((_, plan))) if !plan.source.is_empty() => plan.source,
        (Some(CastSpell { .. } | ActivateAbility { .. } | ActivateManaAbility { .. }), _) => {
            "spell"
        }
        (Some(TurnFaceUp { .. }), _) => "state",
        (Some(SpecialAction(ironsmith::SpecialAction::RollPlanarDie)), _) => "planar",
        (Some(_), _) => "special_action",
        (None, _) if actions.contains(&&PassPriority) => "pass",
        (None, _) => "fallback",
    };
    // With a copy effect available Forge still ranks the whole list.
    // If another play wins it passes, without trying the copy next.
    if copy_only
        && chosen
            .as_ref()
            .is_some_and(|a| !ordering::copies_spell(g, a))
    {
        memory.payment_rolls = None;
        memory.source = "ordering";
        return Some(PassPriority);
    }
    if let (Some((_, plan)), Some(play)) = (&mut intent, play) {
        plan.announcement = play.choices;
    }
    if let Some((stable, plan)) = &intent
        && plan.strategy == special::Sequence::Intuition
    {
        memory.search_origin = Some((*stable, std::sync::Arc::new(simulation::observation(g, p))));
    }
    punishers::announce(g, p, chosen.as_ref(), &mut intent);
    memory.intent = intent;
    if let Some(
        ActivateAbility {
            source,
            ability_index,
        }
        | ActivateManaAbility {
            source,
            ability_index,
        },
    ) = &chosen
        && let Some(o) = g.object(*source)
    {
        memory
            .activations
            .push((o.stable_id.object_id(), *ability_index));
    }
    chosen
        .or_else(|| actions.contains(&&PassPriority).then_some(PassPriority))
        .or(fallback)
}
