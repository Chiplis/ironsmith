// SPDX-License-Identifier: GPL-3.0-or-later
//! LifeGainAi, LifeLoseAi, LifeSetAi, PoisonAi, GameLossAi and AddTurnAi.
//! The handler, its players and amount are read from the compiled program;
//! the costs from the compiled activation. See NOTICE.md.
use super::*;
use ironsmith::{
    ChooseSpec, Effect, PlayerFilter, Value,
    ability::{ActivatedAbility, ActivationTiming},
    effects::{
        ExtraTurnEffect, ForPlayersEffect, GainLifeEffect, LoseLifeEffect, LoseTheGameEffect,
        PoisonCountersEffect, RepeatEffectsEffect, SequenceEffect, SetLifeTotalEffect,
    },
    object::CounterType,
    resolution::ResolutionProgram,
};
use ironsmith_core::effect_capabilities::EffectKind as K;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Api {
    Gain,
    Lose,
    Set,
    Poison,
    Loss,
    Turn,
}

/// One life instruction: the handler, the players it names and its amount.
#[derive(Clone, Debug)]
struct Instr {
    api: Api,
    player: PlayerFilter,
    // The players of an enclosing "for each" instruction.
    each: Option<PlayerFilter>,
    amount: Value,
    // AddTurnAi refuses a NumTurns that is not a number.
    numeric: bool,
}

impl Instr {
    fn read(e: &Effect, each: Option<&PlayerFilter>) -> Option<Self> {
        let e = cards::instruction(e);
        let spec = |c: &ChooseSpec| match c.base() {
            ChooseSpec::Player(f) | ChooseSpec::EachPlayer(f) => Some(f.clone()),
            ChooseSpec::SourceController => Some(PlayerFilter::You),
            _ => None,
        };
        let (api, player, amount) = match e.0.effect_kind() {
            K::GainLifeEffect => {
                let x = e.downcast_ref::<GainLifeEffect>()?;
                (Api::Gain, spec(&x.player)?, x.amount.clone())
            }
            K::LoseLifeEffect => {
                let x = e.downcast_ref::<LoseLifeEffect>()?;
                (Api::Lose, spec(&x.player)?, x.amount.clone())
            }
            K::SetLifeTotalEffect => {
                let x = e.downcast_ref::<SetLifeTotalEffect>()?;
                (Api::Set, x.player.clone(), x.amount.clone())
            }
            K::PoisonCountersEffect => {
                let x = e.downcast_ref::<PoisonCountersEffect>()?;
                (Api::Poison, x.player.clone(), x.count.clone())
            }
            K::LoseTheGameEffect => {
                let x = e.downcast_ref::<LoseTheGameEffect>()?;
                (Api::Loss, x.player.clone(), Value::Fixed(1))
            }
            K::ExtraTurnEffect => {
                let x = e.downcast_ref::<ExtraTurnEffect>()?;
                (Api::Turn, x.player.clone(), Value::Fixed(1))
            }
            K::RepeatEffectsEffect => {
                let x = e.downcast_ref::<RepeatEffectsEffect>()?;
                let [one] = x.effects.as_slice() else {
                    return None;
                };
                let mut step = Self::read(one, each)?;
                if step.api != Api::Turn {
                    return None;
                }
                step.numeric = x.count.constant_integer().is_some();
                return Some(step);
            }
            K::ForPlayersEffect if each.is_none() => {
                let x = e.downcast_ref::<ForPlayersEffect>()?;
                let [one] = x.effects.as_slice() else {
                    return None;
                };
                return Self::read(one, Some(&x.filter));
            }
            _ => return None,
        };
        Some(Self {
            api,
            player,
            each: each.cloned(),
            amount,
            numeric: true,
        })
    }

    fn targeted(&self) -> bool {
        matches!(
            self.player,
            PlayerFilter::Target(_) | PlayerFilter::AliasedTarget(_)
        )
    }

    // TargetRestrictions.canOnlyTgtOpponent.
    fn only_opponents(&self) -> bool {
        matches!(&self.player, PlayerFilter::Target(f) if **f == PlayerFilter::Opponent)
    }

    // AbilityUtils.getDefinedPlayers for a non-targeted instruction.
    fn defined(
        &self,
        g: &GameState,
        p: PlayerId,
        event: Option<PlayerId>,
    ) -> Option<Vec<PlayerId>> {
        let filter = match (&self.player, &self.each) {
            (PlayerFilter::IteratedPlayer, Some(each)) => each,
            (other, _) => other,
        };
        let all = || g.players.iter().filter(|q| q.is_in_game()).map(|q| q.id);
        Some(match filter {
            PlayerFilter::You => vec![p],
            PlayerFilter::Opponent => opponents(g, p).map(|q| q.id).collect(),
            PlayerFilter::NotYou => all().filter(|&q| q != p).collect(),
            PlayerFilter::Any => all().collect(),
            PlayerFilter::DamagedPlayer => event.into_iter().collect(),
            _ => return None,
        })
    }
}

/// The main instruction and the drawbacks after it.
struct Shape {
    main: Instr,
    subs: Vec<Instr>,
}

impl Shape {
    fn read(program: &ResolutionProgram) -> Option<Self> {
        let mut steps = vec![];
        for segment in &program.segments {
            if !segment.self_replacements.is_empty() {
                return None;
            }
            for e in &segment.default_effects {
                flatten(e, &mut steps, 0)?;
            }
        }
        let mut steps = steps.into_iter();
        let main = steps.next()?;
        let subs: Vec<_> = steps.collect();
        // Only life drawbacks follow; anything else keeps the general path.
        if subs.iter().any(|s| !matches!(s.api, Api::Gain | Api::Lose)) {
            return None;
        }
        Some(Self { main, subs })
    }
}

fn flatten(e: &Effect, out: &mut Vec<Instr>, depth: u8) -> Option<()> {
    if depth >= 32 {
        return None;
    }
    let inner = cards::instruction(e);
    if let Some(seq) = inner.downcast_ref::<SequenceEffect>() {
        for child in &seq.effects {
            flatten(child, out, depth + 1)?;
        }
        return Some(());
    }
    if inner.0.effect_kind() == K::TargetOnlyEffect {
        return Some(());
    }
    out.push(Instr::read(e, None)?);
    Some(())
}

/// The amount, and whether it is the announced X (Count$xPaid).
fn amount(v: &Value) -> (Option<i32>, bool) {
    if matches!(v.unhinted(), Value::X) {
        return (None, true);
    }
    (
        v.constant_integer()
            .map(|n| n.clamp(-10_000, 10_000) as i32),
        false,
    )
}

// PhaseType.isBefore for either player's turn.
fn before_main2(g: &GameState) -> bool {
    !matches!(g.turn.phase, Phase::NextMain | Phase::Ending)
}
fn before_combat_damage(g: &GameState) -> bool {
    match g.turn.phase {
        Phase::Beginning | Phase::FirstMain => true,
        Phase::Combat => matches!(
            g.turn.step,
            Some(Step::BeginCombat | Step::DeclareAttackers | Step::DeclareBlockers)
        ),
        _ => false,
    }
}

fn next_turn(g: &GameState) -> Option<PlayerId> {
    g.upcoming_turn_player()
        .or_else(|| g.next_player_in_game_after(g.turn.active_player))
}

// PhaseHandler.is(END_OF_TURN) with the AI taking the next turn.
fn their_end_step(g: &GameState, p: PlayerId) -> bool {
    g.turn.step == Some(Step::End) && next_turn(g) == Some(p)
}

fn creature(g: &GameState, id: ObjectId) -> bool {
    g.calculated_card_types(id).contains(&CardType::Creature)
}

/// The activation being considered, with its cost parts.
struct Source<'a> {
    g: &'a GameState,
    p: PlayerId,
    id: ObjectId,
    act: Option<&'a ActivatedAbility>,
    parts: Vec<costs::Part<'a>>,
    instant: bool,
}

impl Source<'_> {
    fn sacrifice(&self) -> bool {
        self.parts
            .iter()
            .any(|x| matches!(x, costs::Part::SacrificeSelf | costs::Part::Sacrifice(..)))
    }
    fn sacrifice_self(&self) -> bool {
        self.parts
            .iter()
            .any(|x| matches!(x, costs::Part::SacrificeSelf))
    }
    fn remove_counter(&self) -> bool {
        self.parts
            .iter()
            .any(|x| matches!(x, costs::Part::RemoveCounter(..)))
            || self.act.is_some_and(|a| {
                a.mana_cost.costs().iter().any(|c| {
                    c.effect_ref().is_some_and(|e| {
                        cards::instruction(e).0.effect_kind()
                            == K::RemoveAnyCountersFromSourceEffect
                    })
                })
            })
    }
    // SpellAbilityAi.isSorcerySpeed.
    fn sorcery_speed(&self) -> bool {
        match self.act {
            Some(a) => a.is_loyalty_ability || a.timing == ActivationTiming::SorcerySpeed,
            None => !self.instant,
        }
    }
    // Cost.isReusuableResource: abilities paying only mana, tapping,
    // untapping or adding counters other than -1/-1.
    fn reusable_cost(&self) -> bool {
        self.act.is_some()
            && self.parts.iter().all(|x| match x {
                costs::Part::Mana(_) | costs::Part::Tap | costs::Part::TapOther(..) => true,
                costs::Part::PutCounter(k) => *k != CounterType::MinusOneMinusOne,
                _ => false,
            })
    }
    // ComputerUtil.playImmediately for an ability on the battlefield.
    fn play_immediately(&self) -> bool {
        self.g
            .object(self.id)
            .is_some_and(|o| o.zone == Zone::Battlefield)
            && spell::threat::on_board(self.g, self.id, Role::Save)
    }
    // SpellAbilityAi.playReusable.
    fn play_reusable(&self) -> bool {
        if !self.reusable_cost() {
            return false;
        }
        if self.play_immediately() {
            return true;
        }
        if self.act.is_some_and(|a| a.is_loyalty_ability) && self.own_main2() {
            return true;
        }
        their_end_step(self.g, self.p)
    }
    fn own_main2(&self) -> bool {
        self.g.turn.active_player == self.p && self.g.turn.phase == Phase::NextMain
    }
    // ComputerUtil.activateForCost: a loyalty ability adding loyalty in
    // our second main phase, or a threatened permanent to sacrifice.
    fn activate_for_cost(&self) -> bool {
        let Some(a) = self.act else {
            return false;
        };
        if a.is_loyalty_ability && self.own_main2() {
            for c in a.mana_cost.costs() {
                if let Some(e) = c.effect_ref()
                    && let Some(put) = cards::instruction(e)
                        .downcast_ref::<ironsmith::effects::PutCountersEffect>()
                {
                    return put.amount.constant_integer().is_none_or(|n| n > 0);
                }
            }
        }
        let g = self.g;
        self.parts.iter().any(|x| match x {
            costs::Part::SacrificeSelf => spell::threat::on_board(g, self.id, Role::Save),
            costs::Part::Sacrifice(filter, _) => {
                let mut decisions = ironsmith::decision::SelectFirstDecisionMaker;
                let ctx = ironsmith::effects::EffectContext::new(self.id, self.p, &mut decisions);
                ironsmith::effects::helpers::resolve_objects_from_spec(
                    g,
                    &ChooseSpec::All((*filter).clone()),
                    &ctx,
                )
                .unwrap_or_default()
                .into_iter()
                .any(|c| {
                    g.current_controller(c) == Some(self.p)
                        && g.battlefield.contains(&c)
                        && spell::threat::on_board(g, c, Role::Save)
                })
            }
            _ => false,
        })
    }
    // ComputerUtil.waitForBlocking.
    fn wait_for_blocking(&self) -> bool {
        self.act.is_some()
            && self
                .g
                .object(self.id)
                .is_some_and(|o| o.zone == Zone::Battlefield)
            && creature(self.g, self.id)
            && self.parts.iter().any(|x| matches!(x, costs::Part::Tap))
            && before_blockers(self.g)
            && next_turn(self.g) != Some(self.p)
    }
}

fn before_blockers(g: &GameState) -> bool {
    match g.turn.phase {
        Phase::Beginning | Phase::FirstMain => true,
        Phase::Combat => matches!(
            g.turn.step,
            Some(Step::BeginCombat | Step::DeclareAttackers)
        ),
        _ => false,
    }
}

// ComputerUtil.castSpellInMain1: a pump drawback.
fn main1(shape_program: &ResolutionProgram) -> bool {
    shape_program
        .segments
        .iter()
        .flat_map(|s| &s.default_effects)
        .skip(1)
        .any(|e| {
            matches!(
                cards::instruction(e).0.effect_kind(),
                K::ModifyPowerToughnessEffect | K::ModifyPowerToughnessAllEffect
            )
        })
}

/// The decision, with the target player and X.
#[derive(Default)]
struct Answer {
    target: Option<PlayerId>,
    x: Option<u32>,
}

/// The legal player targets of the single requirement.
fn legal(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
) -> Option<Vec<PlayerId>> {
    let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
        g,
        program,
        p,
        Some(id),
        None,
    );
    match reqs.as_slice() {
        [] => Some(vec![]),
        [req] => req
            .legal_targets
            .iter()
            .map(|t| match t {
                Target::Player(q) => Some(*q),
                _ => None,
            })
            .collect(),
        _ => None,
    }
}

/// The handler decision for a spell or activation whose first instruction
/// changes life, poison, the game or the turn order.
pub(super) fn score(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    instant: bool,
    act: Option<&ActivatedAbility>,
    plan: &mut Plan,
    memory: &mut Memory,
) -> Option<i32> {
    if !plan.modes.is_empty() {
        return None;
    }
    let shape = Shape::read(program)?;
    // A loyalty ability that gains life is SpecialCardAi or the loyalty
    // strategy; LifeGainAi's Ugin exception plays any such ultimate.
    if act.is_some_and(|a| a.is_loyalty_ability) && shape.main.api == Api::Gain {
        return None;
    }
    let source = Source {
        g,
        p,
        id,
        act,
        parts: act.map_or_else(Vec::new, |a| costs::components(a.mana_cost.costs())),
        instant,
    };
    let targets = legal(g, p, id, program)?;
    let mut answer = Answer::default();
    let yes = match shape.main.api {
        Api::Gain => gain(&source, &shape, program, &targets, &mut answer, memory),
        Api::Lose => lose(&source, &shape, program, &targets, &mut answer, memory),
        Api::Set => set(&source, &shape, &targets, &mut answer, memory),
        Api::Poison => poison(&source, &shape, &targets, &mut answer, memory),
        Api::Loss => loss(&source, &shape, &targets, &mut answer),
        Api::Turn => turn(&source, &shape, &targets, &mut answer, false),
    }?;
    if !yes {
        return Some(0);
    }
    if let Some(who) = answer.target {
        plan.announcement.targets = Some(vec![Target::Player(who)]);
    }
    if let Some(x) = answer.x {
        plan.pay_x = Some(x);
    }
    let me = &g.players[p.index()];
    let lost = amount(&shape.main.amount)
        .0
        .unwrap_or(answer.x.unwrap_or(0) as i32);
    let victim = answer
        .target
        .filter(|&q| g.are_opponents(p, q))
        .map_or(weakest(g, p).life, |q| g.players[q.index()].life);
    Some(match shape.main.api {
        Api::Gain | Api::Set if me.life <= 5 => 600,
        Api::Lose if lost >= victim => 40000,
        _ => 450,
    })
}

fn max_x(s: &Source, memory: &mut Memory) -> u32 {
    payable_x(s.g, s.p, s.id, 99, Some(memory)).unwrap_or(0)
}

// ComputerUtil.lifegainPositive and lifegainNegative. IronSmith exposes
// no replacement that turns life gain into a loss here, so a gain is
// positive whenever it can happen and never negative.
fn gain_positive(g: &GameState, who: PlayerId) -> bool {
    g.can_gain_life(who)
}

// LifeGainAi.target.
fn gain_target(
    g: &GameState,
    p: PlayerId,
    legal: &[PlayerId],
    mandatory: bool,
) -> Option<PlayerId> {
    let opps: Vec<_> = opponents(g, p)
        .map(|q| q.id)
        .filter(|q| legal.contains(q))
        .collect();
    let allies: Vec<_> = g
        .players
        .iter()
        .filter(|q| q.id != p && q.is_in_game() && !g.are_opponents(p, q.id))
        .map(|q| q.id)
        .filter(|q| legal.contains(q))
        .collect();
    if legal.contains(&p) && gain_positive(g, p) {
        return Some(p);
    }
    if let Some(&ally) = allies.iter().find(|&&a| gain_positive(g, a)) {
        return Some(ally);
    }
    if !mandatory {
        return None;
    }
    if let Some(&ally) = allies.first() {
        return Some(ally);
    }
    if let Some(&opp) = opps.iter().find(|&&o| !gain_positive(g, o)) {
        return Some(opp);
    }
    // The ally with the most life, or the opponent with the most life.
    let most = |list: &[PlayerId]| {
        list.iter().copied().reduce(|a, b| {
            if g.players[b.index()].life > g.players[a.index()].life {
                b
            } else {
                a
            }
        })
    };
    most(&allies).or_else(|| most(&opps))
}

// LifeGainAi: checkPhaseRestrictions, checkApiLogic, then willPayCosts.
fn gain(
    s: &Source,
    shape: &Shape,
    program: &ResolutionProgram,
    legal: &[PlayerId],
    answer: &mut Answer,
    memory: &mut Memory,
) -> Option<bool> {
    let (g, p) = (s.g, s.p);
    // Decline unsupported amounts before any MyRandom draw below, so the
    // Fallback path does not draw the danger threshold a second time.
    let (fixed, x_paid) = amount(&shape.main.amount);
    if !x_paid && fixed.is_none() {
        return None;
    }
    let life = g.players[p.index()].life;
    // Zuran Orb's CriticalOnly: an activation that sacrifices a land.
    let critical_only = s.act.is_some()
        && s.parts.iter().any(
            |x| matches!(x, costs::Part::Sacrifice(f, _) if f.card_types.contains(&CardType::Land)),
        );
    let activate_for_cost = s.activate_for_cost();
    // checkPhaseRestrictions evaluates lifeInDanger without short-circuit.
    let danger = before_combat_damage(g) && permanent::danger_before_damage(g, p, memory);
    let critical = life <= 5 || danger;
    let host_creature =
        g.object(s.id).is_some_and(|o| o.zone == Zone::Battlefield) && creature(g, s.id);
    if critical && s.act.is_some() && host_creature && (s.remove_counter() || s.sacrifice()) {
        if let Some(top) = g.stack.last()
            && top.targets.contains(&Target::Player(p))
        {
            // ComputerUtil.predictDamageFromSpell for the spell on top.
            return Some(matches!(
                Plan::current(g, top.ability_id.unwrap_or(top.object_id), memory).primary,
                Role::Burn(n) if n > 0
            ));
        }
        if g.turn.phase != Phase::Combat || g.combat.is_none() {
            return Some(false);
        }
        if g.turn.step != Some(Step::DeclareBlockers) {
            return Some(false);
        }
    }
    let sac = s.sacrifice();
    if !critical && before_main2(g) && !main1(program) && !sac {
        return Some(false);
    }
    if !(critical || activate_for_cost || their_end_step(g, p) || s.sorcery_speed()) {
        return Some(false);
    }
    // checkApiLogic.
    let gained = if x_paid {
        let x = max_x(s, memory);
        answer.x = Some(x);
        x as i32
    } else {
        fixed?
    };
    if !activate_for_cost && (gained <= 0 || !g.can_gain_life(p)) {
        return Some(false);
    }
    if shape.main.targeted() {
        let Some(who) = gain_target(g, p, legal, true) else {
            return Some(false);
        };
        answer.target = Some(who);
    }
    let willing = if s.play_immediately()
        || s.sorcery_speed()
        || !shape.subs.is_empty()
        || s.play_reusable()
        || sac
    {
        true
    } else {
        let value = 0.9 * gained as f32 / life as f32;
        value >= 0.2 && memory.fraction() < value
    };
    if !willing {
        return Some(false);
    }
    // willPayCosts.
    let critical =
        life <= 5 || before_combat_damage(g) && permanent::danger_before_damage(g, p, memory);
    if !critical {
        if critical_only
            || !costs::sacrifice_ok(g, p, s.id, &s.parts, false, memory)
            || !life_cost(s).is_none_or(|n| costs::life_ok(g, p, n, 4))
            || !costs::discard_ok(g, p, &s.parts)
            || !costs::counters_ok(g, s.id, &s.parts)
        {
            return Some(false);
        }
    } else {
        let defending = g.turn.step == Some(Step::DeclareBlockers)
            && g.combat.as_ref().is_some_and(|c| {
                c.attackers
                    .iter()
                    .any(|a| a.target == ironsmith::combat_state::AttackTarget::Player(p))
            });
        let skip = s.sacrifice_self() && !creature(g, s.id);
        if !defending && !skip && !costs::sacrifice_ok(g, p, s.id, &s.parts, false, memory) {
            return Some(false);
        }
    }
    Some(drawbacks(s, shape, legal, answer, memory))
}

fn life_cost(s: &Source) -> Option<u32> {
    s.parts
        .iter()
        .filter_map(|x| match x {
            costs::Part::Life(n) => Some(*n),
            _ => None,
        })
        .reduce(u32::saturating_add)
}

// SpellAbilityAi.willPayCosts.
fn will_pay(s: &Source, memory: &Memory) -> bool {
    costs::acceptable(s.g, s.p, s.id, &s.parts, memory)
}

// chkDrawback for the life instructions after the main one.
fn drawbacks(
    s: &Source,
    shape: &Shape,
    legal: &[PlayerId],
    answer: &mut Answer,
    memory: &mut Memory,
) -> bool {
    let (g, p) = (s.g, s.p);
    for sub in &shape.subs {
        let (fixed, x_paid) = amount(&sub.amount);
        let n = if x_paid {
            match answer.x {
                Some(x) => x as i32,
                None => {
                    let x = max_x(s, memory);
                    answer.x = Some(x);
                    x as i32
                }
            }
        } else {
            fixed.unwrap_or(0)
        };
        match sub.api {
            // LifeGainAi.chkDrawback is its mandatory trigger logic.
            Api::Gain => {
                if sub.targeted() && answer.target.is_none() {
                    answer.target = gain_target(g, p, legal, true);
                }
            }
            Api::Lose => {
                let players = if sub.targeted() {
                    answer.target.into_iter().collect()
                } else if matches!(sub.player, PlayerFilter::AliasedTarget(_)) {
                    answer.target.into_iter().collect()
                } else {
                    sub.defined(g, p, None).unwrap_or_default()
                };
                if players.contains(&p) && n > 0 && n + 3 > g.players[p.index()].life {
                    return false;
                }
            }
            _ => return false,
        }
    }
    true
}

// LifeLoseAi.doTgt.
fn lose_target(
    g: &GameState,
    p: PlayerId,
    legal: &[PlayerId],
    mandatory: bool,
) -> Option<PlayerId> {
    let opps: Vec<_> = opponents(g, p)
        .map(|q| q.id)
        .filter(|q| legal.contains(q))
        .collect();
    if let Some(&q) = opps
        .iter()
        .find(|&&q| g.can_lose_life(q) && g.can_lose_game(q))
    {
        return Some(q);
    }
    if !mandatory {
        return None;
    }
    if let Some(&q) = opps.first() {
        return Some(q);
    }
    if let Some(ally) = g
        .players
        .iter()
        .find(|q| q.id != p && !g.are_opponents(p, q.id) && legal.contains(&q.id))
    {
        return Some(ally.id);
    }
    legal.contains(&p).then_some(p)
}

// LifeLoseAi: checkApiLogic, willPayCosts and the drawbacks.
fn lose(
    s: &Source,
    shape: &Shape,
    program: &ResolutionProgram,
    legal: &[PlayerId],
    answer: &mut Answer,
    memory: &mut Memory,
) -> Option<bool> {
    let (g, p) = (s.g, s.p);
    if shape.main.targeted() {
        let Some(who) = lose_target(g, p, legal, false) else {
            return Some(false);
        };
        answer.target = Some(who);
    }
    let (fixed, x_paid) = amount(&shape.main.amount);
    let n = if x_paid {
        let x = max_x(s, memory);
        answer.x = Some(x);
        x as i32
    } else {
        fixed?
    };
    if n <= 0 {
        return Some(false);
    }
    let players = if shape.main.targeted() {
        answer.target.into_iter().collect()
    } else {
        shape.main.defined(g, p, None)?
    };
    let lethal = players
        .iter()
        .any(|&q| g.are_opponents(p, q) && g.players[q.index()].life <= n);
    if !lethal && !s.play_immediately() {
        if before_main2(g) && !main1(program) && !s.sacrifice() {
            return Some(false);
        }
        if s.wait_for_blocking() {
            return Some(false);
        }
        if !(s.sorcery_speed() || s.play_reusable() || s.activate_for_cost()) {
            return Some(false);
        }
    }
    // willPayCosts: a life payment may not exceed the loss, then the
    // ordinary checks.
    if !life_cost(s).is_none_or(|c| costs::life_ok(g, p, c, n)) || !will_pay(s, memory) {
        return Some(false);
    }
    Some(drawbacks(s, shape, legal, answer, memory))
}

// LifeSetAi.checkApiLogic in Java's order.
fn set(
    s: &Source,
    shape: &Shape,
    legal: &[PlayerId],
    answer: &mut Answer,
    memory: &mut Memory,
) -> Option<bool> {
    let (g, p) = (s.g, s.p);
    let my_life = g.players[p.index()].life;
    let opponent = opponents(g, p)
        .filter(|q| legal.contains(&q.id))
        .reduce(|a, b| if b.life > a.life { b } else { a });
    let hlife = opponent.map_or(0, |q| q.life);
    if before_main2(g) {
        return Some(false);
    }
    let (fixed, x_paid) = amount(&shape.main.amount);
    let n = if x_paid {
        let x = max_x(s, memory);
        answer.x = Some(x);
        x as i32
    } else {
        fixed?
    };
    if shape.main.targeted() {
        if shape.main.only_opponents() {
            let Some(q) = opponent else {
                return Some(false);
            };
            if n > hlife || !g.can_lose_life(q.id) {
                return Some(false);
            }
            answer.target = Some(q.id);
        } else if n > my_life && my_life <= 10 && g.can_gain_life(p) {
            answer.target = Some(p);
        } else if hlife > n {
            answer.target = opponent.map(|q| q.id);
        } else if n > my_life && g.can_gain_life(p) {
            answer.target = Some(p);
        } else {
            return Some(false);
        }
    } else {
        if matches!(shape.main.player, PlayerFilter::Any) {
            if n == 0 {
                return Some(false);
            }
            if my_life > n && (my_life < 5 || my_life - n > hlife - n) {
                return Some(false);
            }
        }
        if n <= my_life {
            return Some(false);
        }
    }
    if my_life < 3 && n > my_life && g.can_gain_life(p) {
        return Some(will_pay(s, memory));
    }
    // SpellAbilityAi.checkApiLogic: the first activation this turn plays.
    Some(will_pay(s, memory))
}

// PoisonAi.tgtPlayer.
fn poison_target(
    g: &GameState,
    p: PlayerId,
    legal: &[PlayerId],
    mandatory: bool,
) -> Option<PlayerId> {
    let mut tgts: Vec<_> = opponents(g, p)
        .map(|q| q.id)
        .filter(|q| legal.contains(q))
        .collect();
    if !tgts.is_empty() {
        let better: Vec<_> = tgts
            .iter()
            .copied()
            .filter(|&q| g.can_lose_game(q) && g.can_get_poison_counters(q))
            .collect();
        if !better.is_empty() {
            tgts = better;
        } else if mandatory {
            return Some(tgts[0]);
        }
    }
    if tgts.is_empty() {
        if !mandatory {
            return None;
        }
        if legal.contains(&p) && !g.can_get_poison_counters(p) {
            return Some(p);
        }
        let mut allies: Vec<_> = g
            .players
            .iter()
            .filter(|q| q.id != p && !g.are_opponents(p, q.id) && legal.contains(&q.id))
            .map(|q| q.id)
            .collect();
        if !allies.is_empty() {
            let unaffected: Vec<_> = allies
                .iter()
                .copied()
                .filter(|&a| !g.can_lose_game(a) || !g.can_get_poison_counters(a))
                .collect();
            if !unaffected.is_empty() {
                allies = unaffected;
            }
            return allies.into_iter().reduce(|a, b| {
                if g.players[b.index()].poison_counters < g.players[a.index()].poison_counters {
                    b
                } else {
                    a
                }
            });
        }
        return legal.contains(&p).then_some(p);
    }
    tgts.into_iter().reduce(|a, b| {
        if g.players[b.index()].poison_counters > g.players[a.index()].poison_counters {
            b
        } else {
            a
        }
    })
}

// PoisonAi: checkPhaseRestrictions, checkApiLogic and willPayCosts.
fn poison(
    s: &Source,
    shape: &Shape,
    legal: &[PlayerId],
    answer: &mut Answer,
    memory: &mut Memory,
) -> Option<bool> {
    let g = s.g;
    if before_main2(g) || s.wait_for_blocking() {
        return Some(false);
    }
    if shape.main.targeted() {
        let Some(who) = poison_target(g, s.p, legal, true) else {
            return Some(false);
        };
        answer.target = Some(who);
    }
    Some(will_pay(s, memory) && drawbacks(s, shape, legal, answer, memory))
}

// GameLossAi.canPlay: the strongest opponent must be able to lose.
fn loss(s: &Source, shape: &Shape, legal: &[PlayerId], answer: &mut Answer) -> Option<bool> {
    let g = s.g;
    let opp = opponents(g, s.p).reduce(|a, b| if b.life > a.life { b } else { a })?;
    if !g.can_lose_game(opp.id) {
        return Some(false);
    }
    if shape.main.targeted() && legal.contains(&opp.id) {
        answer.target = Some(opp.id);
        return Some(true);
    }
    Some(false)
}

// AddTurnAi.doTriggerNoCost. IronSmith has no replacement that would
// skip the extra turn (wouldExtraTurnBeSkipped).
fn turn(
    s: &Source,
    shape: &Shape,
    legal: &[PlayerId],
    answer: &mut Answer,
    mandatory: bool,
) -> Option<bool> {
    let (g, p) = (s.g, s.p);
    if shape.main.targeted() {
        if legal.contains(&p) {
            answer.target = Some(p);
        } else if mandatory {
            let ally = g
                .players
                .iter()
                .find(|q| q.id != p && !g.are_opponents(p, q.id) && legal.contains(&q.id));
            // Java adds the first targetable ally, then adds the opponent
            // only `if (!isMinTargetsChosen(...) && opp != null)`, else
            // returns TargetingFailed. An added ally meets the minimum, so
            // that path ends in TargetingFailed.
            if ally.is_some() {
                return Some(false);
            }
            answer.target = opponents(g, p)
                .filter(|q| legal.contains(&q.id))
                .min_by_key(|q| q.life)
                .map(|q| q.id);
            if answer.target.is_none() {
                return Some(false);
            }
        } else {
            return Some(false);
        }
    } else {
        let players = shape.main.defined(g, p, None)?;
        if players.iter().any(|&q| g.are_opponents(p, q)) && !mandatory {
            return Some(false);
        }
        if !shape.main.numeric {
            return Some(false);
        }
    }
    Some(true)
}

/// doTrigger for a triggered life instruction whose cost can be paid.
/// The damaged player of a combat damage trigger is passed as `event`.
/// IronSmith never asks about a mandatory trigger without targets, and an
/// optional one reaches choices::boolean, so only the comparison calls it.
#[cfg(test)]
pub(super) fn trigger(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    mandatory: bool,
    event: Option<PlayerId>,
) -> Option<bool> {
    fn find(e: &Effect, depth: u8) -> Option<Instr> {
        if depth > 24 {
            return None;
        }
        if let Some(step) = Instr::read(e, None) {
            return Some(step);
        }
        let mut found = None;
        cards::instruction(e).visit_child_effects(&mut |child| {
            if found.is_none() {
                found = find(child, depth + 1);
            }
        });
        found
    }
    let main = program
        .segments
        .iter()
        .flat_map(|s| &s.default_effects)
        .find_map(|e| find(e, 0))?;
    let legal = legal(g, p, id, program)?;
    let me = &g.players[p.index()];
    Some(match main.api {
        Api::Gain => !main.targeted() || gain_target(g, p, &legal, mandatory).is_some(),
        Api::Lose => {
            if main.targeted() && lose_target(g, p, &legal, mandatory).is_none() {
                return Some(false);
            }
            if mandatory {
                return Some(true);
            }
            let n = amount(&main.amount).0.unwrap_or(0);
            let players = if main.targeted() {
                vec![]
            } else {
                main.defined(g, p, event).unwrap_or_default()
            };
            !players.contains(&p) || n <= 0 || n + 3 <= me.life
        }
        Api::Poison => {
            if main.targeted() {
                poison_target(g, p, &legal, mandatory).is_some()
            } else if mandatory || !g.can_get_poison_counters(p) {
                true
            } else {
                let players = main.defined(g, p, event).unwrap_or_default();
                if players.is_empty() {
                    false
                } else if !players.contains(&p) {
                    true
                } else {
                    let max = players
                        .iter()
                        .map(|q| g.players[q.index()].poison_counters)
                        .max()
                        .unwrap_or(0);
                    me.poison_counters != max
                }
            }
        }
        Api::Loss => {
            // Phage the Untouchable: the player the host is attacking.
            let loser = g
                .combat
                .as_ref()
                .and_then(|c| c.attackers.iter().find(|a| a.creature == id))
                .and_then(|a| match a.target {
                    ironsmith::combat_state::AttackTarget::Player(q) => Some(q),
                    _ => None,
                })
                .unwrap_or(p);
            mandatory || (loser != p && g.can_lose_game(loser))
        }
        Api::Set => {
            let my_life = me.life;
            let opponent = opponents(g, p)
                .filter(|q| legal.contains(&q.id))
                .reduce(|a, b| if b.life > a.life { b } else { a });
            let hlife = opponent.map_or(0, |q| q.life);
            let n = amount(&main.amount).0.unwrap_or(0);
            if !main.targeted() {
                true
            } else if main.only_opponents() {
                opponent.is_some()
            } else {
                (n > my_life && my_life <= 10) || hlife > n || n > my_life || mandatory
            }
        }
        Api::Turn => {
            let source = Source {
                g,
                p,
                id,
                act: None,
                parts: vec![],
                instant: true,
            };
            let shape = Shape { main, subs: vec![] };
            turn(&source, &shape, &legal, &mut Answer::default(), mandatory)?
        }
    })
}

/// The former timing branches for life instructions inside modal choices
/// and programs that the handlers above do not claim.
pub(super) struct Fallback<'a> {
    pub(super) g: &'a GameState,
    pub(super) p: PlayerId,
    pub(super) instant: bool,
    pub(super) later: bool,
    pub(super) end: bool,
    pub(super) reusable: bool,
    pub(super) amount: i32,
    pub(super) targeted: bool,
    pub(super) best: Option<Target>,
    pub(super) self_loss: bool,
    pub(super) each_opponent: bool,
}

impl Fallback<'_> {
    pub(super) fn decide(&self, kind: K, memory: &mut Memory) -> Option<bool> {
        let (g, p) = (self.g, self.p);
        let player = &g.players[p.index()];
        let foe = weakest(g, p);
        let amount = self.amount;
        Some(match kind {
            K::SetLifeTotalEffect if !self.targeted => {
                self.later && amount > player.life && g.can_gain_life(p)
            }
            K::SetLifeTotalEffect => {
                self.later
                    && match self.best {
                        Some(Target::Player(id)) if id == p => {
                            amount > player.life && g.can_gain_life(id)
                        }
                        Some(Target::Player(id)) => {
                            amount < g.players[id.index()].life && g.can_lose_life(id)
                        }
                        _ => false,
                    }
            }
            K::PoisonCountersEffect => self.later && g.can_get_poison_counters(foe.id),
            K::LoseTheGameEffect if self.targeted => {
                matches!(self.best, Some(Target::Player(id)) if id != p)
            }
            K::ExtraTurnEffect => {
                !self.each_opponent && (!self.targeted || self.best == Some(Target::Player(p)))
            }
            K::GainLifeEffect => {
                let critical = permanent::danger_before_damage(g, p, memory) || player.life <= 5;
                let value = 0.9 * amount as f32 / player.life.max(1) as f32;
                let willing = amount > 0
                    && g.can_gain_life(p)
                    && (critical || self.later && (!self.instant || self.end))
                    && (!self.instant
                        || self.reusable
                        || value >= 0.2 && memory.fraction() < value);
                if willing && player.life > 5 {
                    // willPayCosts repeats the check, this time short-circuiting at five life.
                    let _ = permanent::danger_before_damage(g, p, memory);
                }
                willing
            }
            K::LoseLifeEffect => {
                amount > 0
                    && g.can_lose_life(foe.id)
                    && (!self.self_loss && amount >= foe.life
                        || self.later && (!self.instant || self.reusable))
            }
            _ => return None,
        })
    }
}
