// SPDX-License-Identifier: GPL-3.0-or-later
//! DamageDealAi card logics, recognized from the compiled effects rather
//! than from Forge's AILogic script parameters: XLifeDrain, ProcRaid,
//! Triskelion, SelfDamage, OppAtTenLife, PingAfterAttack, OpponentGainLife,
//! NinThePainArtist, WildHunt and Polukranos (CountersPutAi for its
//! monstrosity, DamageDealAi for the division of its trigger).
use super::*;
use ironsmith::{
    ManaSymbol,
    effects::{
        ConditionalEffect, DealDistributedDamageEffect, ExecuteWithSourceEffect, MonstrosityEffect,
        SequenceEffect, TaggedEffect,
    },
};
use ironsmith_core::{ValueComparisonOperator, value_model::Condition};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Logic {
    // Remove a +1/+1 counter from the source: deal fixed damage.
    Triskelion,
    // A larger amount instead if you attacked this turn.
    ProcRaid(i32),
    // Fixed damage to a target and to you.
    SelfDamage(i32),
    // Damage to a target player only at the given life total.
    LifeExactly(i32),
    // A tapping ping of a player or planeswalker.
    PingAfterAttack,
    // Divided damage, then a target opponent gains life.
    OpponentGainLife,
    // X damage to a creature whose controller draws X cards.
    Nin,
    // Tap the other creatures of a type: each deals damage by power.
    WildHunt,
    // X damage, gaining life capped by the damage dealt.
    XLifeDrain,
    // Monstrosity X with a divided damage trigger answered by fights.
    Polukranos,
}

fn walk<'a>(e: &'a Effect, out: &mut Vec<&'a Effect>, depth: u8) {
    if depth > 12 {
        return;
    }
    let e = cards::instruction(e);
    out.push(e);
    if let Some(t) = e.downcast_ref::<TaggedEffect>() {
        walk(&t.effect, out, depth + 1);
    } else if let Some(s) = e.downcast_ref::<SequenceEffect>() {
        for x in &s.effects {
            walk(x, out, depth + 1);
        }
    } else if let Some(x) = e.downcast_ref::<ExecuteWithSourceEffect>() {
        walk(&x.effect, out, depth + 1);
    } else if let Some(f) = e.downcast_ref::<ironsmith::effects::ForEachObject>() {
        for x in &f.effects {
            walk(x, out, depth + 1);
        }
    } else if let Some(c) = e.downcast_ref::<ConditionalEffect>() {
        for x in c.if_true.iter().chain(&c.if_false) {
            walk(x, out, depth + 1);
        }
    }
}

fn flatten(program: &ResolutionProgram) -> Vec<&Effect> {
    let mut out = vec![];
    for e in program.segments.iter().flat_map(|s| &s.default_effects) {
        walk(e, &mut out, 0);
    }
    out
}

fn damages<'a>(effects: &[&'a Effect]) -> Vec<&'a DealDamageEffect> {
    effects
        .iter()
        .filter_map(|e| e.downcast_ref::<DealDamageEffect>())
        .collect()
}

fn fixed(v: &Value) -> Option<i32> {
    match v.unhinted() {
        Value::Fixed(n) => Some(*n),
        _ => None,
    }
}

fn targeted(spec: &ChooseSpec) -> bool {
    spec.is_target()
}

fn cost_effects(act: &ironsmith::ability::ActivatedAbility) -> Vec<&Effect> {
    act.mana_cost
        .costs()
        .iter()
        .filter_map(|c| c.effect_ref())
        .map(cards::instruction)
        .collect()
}

fn taps(act: &ironsmith::ability::ActivatedAbility) -> bool {
    act.mana_cost.costs().iter().any(|c| c.requires_tap())
}

// The trigger answering a monstrosity: divided damage to opposing
// creatures, each of which deals damage back to the source.
fn fights_back(o: &Object) -> bool {
    o.abilities.iter().any(|a| {
        let AbilityKind::Triggered(t) = &a.kind else {
            return false;
        };
        let effects = flatten(&t.effects);
        effects
            .iter()
            .any(|e| e.downcast_ref::<DealDistributedDamageEffect>().is_some())
            && damages(&effects)
                .iter()
                .any(|d| matches!(d.target.base(), ChooseSpec::Source))
    })
}

fn detect(
    o: &Object,
    program: &ResolutionProgram,
    activation: Option<&ironsmith::ability::ActivatedAbility>,
) -> Option<Logic> {
    let effects = flatten(program);
    let dealt = damages(&effects);
    let aimed: Vec<_> = dealt.iter().filter(|d| targeted(&d.target)).collect();
    if let Some(act) = activation {
        if act.is_loyalty_ability {
            return None;
        }
        if effects
            .iter()
            .any(|e| e.downcast_ref::<MonstrosityEffect>().is_some())
        {
            return fights_back(o).then_some(Logic::Polukranos);
        }
        let costs = cost_effects(act);
        if costs.iter().any(|e| {
            e.downcast_ref::<ironsmith_core::RemoveCountersEffect>()
                .is_some_and(|r| {
                    r.counter_type == ironsmith::object::CounterType::PlusOnePlusOne
                        && matches!(r.target.base(), ChooseSpec::Source)
                })
        }) && let [d] = aimed.as_slice()
            && fixed(&d.amount).is_some()
        {
            return Some(Logic::Triskelion);
        }
        if !taps(act) {
            return None;
        }
        if effects.iter().any(|e| {
            e.downcast_ref::<ironsmith::effects::TapEffect>()
                .is_some_and(|t| matches!(t.target.base(), ChooseSpec::All(_)))
        }) && effects
            .iter()
            .any(|e| e.downcast_ref::<DealDistributedDamageEffect>().is_some())
        {
            return Some(Logic::WildHunt);
        }
        if let [d] = aimed.as_slice()
            && matches!(d.amount.unhinted(), Value::X)
            && effects.iter().any(|e| {
                e.downcast_ref::<ironsmith::effects::DrawCardsEffect>()
                    .is_some_and(|draw| matches!(draw.count.unhinted(), Value::X))
            })
        {
            return Some(Logic::Nin);
        }
        if let [d] = aimed.as_slice()
            && fixed(&d.amount).is_some()
        {
            if let Some(own) = dealt
                .iter()
                .find(|x| matches!(x.target.base(), ChooseSpec::SourceController))
                .and_then(|x| fixed(&x.amount))
            {
                return Some(Logic::SelfDamage(own));
            }
            if matches!(d.target.base(), ChooseSpec::PlayerOrPlaneswalker(_))
                && transforms_after_damage(&effects)
            {
                return Some(Logic::PingAfterAttack);
            }
        }
        return None;
    }
    // Spells.
    for segment in &program.segments {
        for branch in &segment.self_replacements {
            if matches!(branch.condition, Condition::AttackedThisTurn)
                && let [e] = branch.replacement_effects.as_slice()
                && let Some(d) = cards::instruction(e).downcast_ref::<DealDamageEffect>()
                && let Some(n) = fixed(&d.amount)
                && aimed.len() == 1
            {
                return Some(Logic::ProcRaid(n));
            }
        }
    }
    for e in &effects {
        if let Some(c) = e.downcast_ref::<ConditionalEffect>()
            && let Condition::ValueComparison {
                left,
                operator: ValueComparisonOperator::Equal,
                right,
            } = &c.condition
            && matches!(left.unhinted(), Value::LifeTotal(_))
            && let Some(n) = fixed(right)
            && damages(&c.if_true.iter().collect::<Vec<_>>())
                .iter()
                .any(|d| matches!(d.target.base(), ChooseSpec::Player(_)) || targeted(&d.target))
        {
            return Some(Logic::LifeExactly(n));
        }
    }
    let gains = effects
        .iter()
        .filter_map(|e| e.downcast_ref::<ironsmith::effects::GainLifeEffect>())
        .collect::<Vec<_>>();
    if effects
        .iter()
        .any(|e| e.downcast_ref::<DealDistributedDamageEffect>().is_some())
        && gains.iter().any(|gain| {
            !matches!(
                gain.player.base(),
                ChooseSpec::Player(ironsmith::PlayerFilter::You) | ChooseSpec::SourceController
            )
        })
    {
        return Some(Logic::OpponentGainLife);
    }
    // Only a gain capped by the recipient (Drain Life, Soul Burn); an
    // uncapped "gain X life" (Consume Spirit) keeps the generic X path.
    if let [d] = aimed.as_slice()
        && matches!(d.amount.unhinted(), Value::X)
        && gains.iter().any(|gain| capped_gain(&gain.amount))
    {
        return Some(Logic::XLifeDrain);
    }
    None
}

/// The recognized card logic, for the reference tests.
#[cfg(test)]
pub(in crate::forge) fn recognized(
    o: &Object,
    program: &ResolutionProgram,
    activation: Option<&ironsmith::ability::ActivatedAbility>,
) -> Option<String> {
    detect(o, program, activation).map(|l| format!("{l:?}"))
}

// Chandra, Fire of Kaladesh: once the source has dealt enough damage this
// turn, exile it and return it transformed. Other tapping pings of a player
// or planeswalker have no AILogic and keep the generic DamageDealAi.
fn transforms_after_damage(effects: &[&Effect]) -> bool {
    effects.iter().any(|e| {
        let Some(c) = e.downcast_ref::<ConditionalEffect>() else {
            return false;
        };
        let Condition::ValueComparison { left, .. } = &c.condition else {
            return false;
        };
        if !matches!(
            left.unhinted(),
            Value::TurnHistoryCount(ironsmith_core::TurnHistoryCount::DamageDealtBySource)
        ) {
            return false;
        }
        let mut inner = vec![];
        for x in &c.if_true {
            walk(x, &mut inner, 0);
        }
        inner.iter().any(|x| {
            x.downcast_ref::<ironsmith::effects::MoveToZoneEffect>()
                .is_some_and(|m| {
                    m.enters_transformed && matches!(m.target.base(), ChooseSpec::Source)
                })
        })
    })
}

// Life gained equal to the damage dealt, capped by the recipient's life
// total, loyalty or toughness, possibly under a further cap.
fn capped_gain(v: &Value) -> bool {
    use ironsmith_core::value_model::EffectMetric as M;
    match v.unhinted() {
        Value::Min(a, b) => capped_gain(a) || capped_gain(b),
        Value::EffectMetric { metric, .. }
        | Value::EffectMetricOffset { metric, .. }
        | Value::PendingEffectMetric { metric, .. }
        | Value::PendingEffectMetricOffset { metric, .. } => {
            *metric == M::DamageDealtCappedByRecipient
        }
        Value::PriorEffectMetric { query, .. } | Value::PendingPriorEffectMetric(query) => {
            query.metric == M::DamageDealtCappedByRecipient
        }
        _ => false,
    }
}

// ---------------------------------------------------------------------
// Mana payment rolls. isManaSourceReserved draws once for every shard
// paid in each canPayManaCost attempt: colored shards first, scarcest
// color first, then colorless shards, then generic mana.

fn sources(g: &GameState, p: PlayerId, host: ObjectId) -> Vec<u8> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&id| id != host && g.current_controller(id) == Some(p) && !g.is_tapped(id))
        .filter_map(|id| {
            let o = g.object(id)?;
            let made = production::Production::from(o, &cards::features(o), false);
            let mask = made
                .pips
                .iter()
                .take(5)
                .enumerate()
                .filter(|(_, n)| **n > 0)
                .fold(0u8, |m, (i, _)| m | (1 << i));
            (mask != 0 || made.estimate > 0).then_some(mask)
        })
        .collect()
}

fn bit(symbol: ManaSymbol) -> u8 {
    match symbol {
        ManaSymbol::White => 1,
        ManaSymbol::Blue => 2,
        ManaSymbol::Black => 4,
        ManaSymbol::Red => 8,
        ManaSymbol::Green => 16,
        _ => 0,
    }
}

#[derive(Clone, Default)]
struct Shards {
    colored: Vec<u8>,
    colorless: usize,
    generic: usize,
    x: usize,
}

impl Shards {
    fn of(cost: &ironsmith::ManaCost) -> Self {
        let mut s = Shards::default();
        for pip in cost.pips() {
            let mask = pip.iter().fold(0, |m, &k| m | bit(k));
            if mask != 0 {
                s.colored.push(mask);
            } else if pip.contains(&ManaSymbol::X) {
                s.x += 1;
            } else if pip.contains(&ManaSymbol::Colorless) {
                s.colorless += 1;
            } else {
                s.generic += pip
                    .iter()
                    .map(|k| match k {
                        ManaSymbol::Generic(n) => *n as usize,
                        _ => 0,
                    })
                    .sum::<usize>();
            }
        }
        s
    }

    // Returns whether the cost is paid and the shards paid on the way.
    fn pay(&self, sources: &[u8]) -> (bool, usize) {
        let mut used = vec![false; sources.len()];
        let mut colored = self.colored.clone();
        let supply = |mask: u8| sources.iter().filter(|&&s| s & mask != 0).count();
        colored.sort_by_key(|&mask| supply(mask));
        let mut paid = 0;
        for mask in colored {
            let pick = (0..sources.len())
                .filter(|&i| !used[i] && sources[i] & mask != 0)
                .min_by_key(|&i| sources[i].count_ones());
            let Some(i) = pick else {
                return (false, paid);
            };
            used[i] = true;
            paid += 1;
        }
        if self.colorless > 0 {
            return (false, paid);
        }
        for _ in 0..self.generic {
            let Some(i) = (0..sources.len()).find(|&i| !used[i]) else {
                return (false, paid);
            };
            used[i] = true;
            paid += 1;
        }
        (true, paid)
    }

    fn with(&self, extra: &Shards, times: usize) -> Shards {
        let mut s = self.clone();
        for _ in 0..times {
            s.colored.extend(&extra.colored);
            s.colorless += extra.colorless;
            s.generic += extra.generic;
        }
        s
    }
}

fn rolls(memory: &mut Memory, n: usize) {
    for _ in 0..n {
        let _reserve = memory.percent_roll();
    }
}

// ComputerUtilMana.determineLeftoverMana: the largest X whose payment
// with X mana per X shard succeeds.
fn leftover_x(sources: &[u8], cost: &Shards, memory: &mut Memory) -> i32 {
    let base = Shards {
        x: 0,
        ..cost.clone()
    };
    let per = Shards {
        generic: cost.x,
        ..Shards::default()
    };
    for i in 1..=99 {
        let (ok, paid) = base.with(&per, i).pay(sources);
        rolls(memory, paid);
        if !ok {
            return i as i32 - 1;
        }
    }
    99
}

// determineLeftoverMana for a shard color: add that shard until the
// payment fails.
fn leftover_shard(sources: &[u8], cost: &Shards, shard: &Shards, memory: &mut Memory) -> i32 {
    let base = Shards {
        x: 0,
        ..cost.clone()
    };
    for i in 1..100 {
        let (ok, paid) = base.with(shard, i).pay(sources);
        rolls(memory, paid);
        if !ok {
            return i as i32 - 1;
        }
    }
    99
}

// ---------------------------------------------------------------------

// ComputerUtil.playImmediately for a permanent's ability: threatened by
// the stack, or destroyed in the current combat.
fn immediately(g: &GameState, id: ObjectId) -> bool {
    g.object(id).is_some_and(|o| o.zone == Zone::Battlefield)
        && (threat::on_board(g, id, Role::Save)
            || g.turn.phase == Phase::Combat && combat_doomed(g, id))
}

fn combat_doomed(g: &GameState, id: ObjectId) -> bool {
    let Some(c) = &g.combat else { return false };
    if c.attackers.iter().any(|a| a.creature == id) {
        return combat_predict::attacker_would_be_destroyed(g, id);
    }
    combat_predict::blocker_would_be_destroyed(g, id)
}

fn own_after_attackers(g: &GameState, p: PlayerId) -> bool {
    g.turn.active_player == p
        && match g.turn.phase {
            Phase::Combat => !matches!(
                g.turn.step,
                None | Some(Step::BeginCombat) | Some(Step::DeclareAttackers)
            ),
            Phase::NextMain | Phase::Ending => true,
            _ => false,
        }
}

struct Chooser<'a, 'b> {
    burn: Burn<'a, 'b>,
    logic: Logic,
    divided: bool,
    min: usize,
    max: usize,
    immediately: bool,
    ability: Option<&'b ironsmith::ability::ActivatedAbility>,
    sorcery_speed: bool,
}

impl Chooser<'_, '_> {
    // DamageAiBase.avoidTargetP for a source that damages its controller.
    fn avoid_p(&self) -> bool {
        let Logic::SelfDamage(_) = self.logic else {
            return false;
        };
        let g = self.burn.t.g;
        let p = self.burn.t.p;
        // LikeLifeLink Auras count as lifelink.
        let lifelink = g.object_has_static_ability_id(self.burn.t.id, Key::Lifelink)
            || combat_hints::like_lifelink(g, self.burn.t.id);
        (g.players[p.index()].life as f32) * 0.75 < weakest(g, p).life as f32 && !lifelink
    }

    // DamageAiBase.shouldTgtP.
    fn tgt_p(&self, chosen: &[Target], d: i32, memory: &mut Memory) -> bool {
        let g = self.burn.t.g;
        let enemy = weakest(g, self.burn.t.p).id;
        if !self.burn.legal.contains(&Target::Player(enemy))
            || chosen.contains(&Target::Player(enemy))
        {
            return false;
        }
        if self.logic == Logic::OpponentGainLife && g.can_gain_life(enemy) {
            return false;
        }
        if self.avoid_p() {
            return false;
        }
        self.burn.should_target_player(chosen, d, memory)
    }

    // DamageDealAi.damageChoosingTargets for an optional decision.
    fn choose(&self, mut dmg: i32, memory: &mut Memory) -> Option<Vec<(Target, i32)>> {
        let t = self.burn.t;
        let (g, p) = (t.g, t.p);
        if self.max == 0 {
            return None;
        }
        if let Logic::SelfDamage(own) = self.logic
            && g.players[p.index()].life <= own
        {
            return None;
        }
        let enemy = Target::Player(self.burn.enemy);
        let enemy_legal = self.burn.legal.contains(&enemy);
        let kinds = self.burn.kinds;
        let mut chosen: Vec<(Target, i32)> = vec![];
        let targets = |c: &[(Target, i32)]| c.iter().map(|(t, _)| *t).collect::<Vec<_>>();
        let mut last = usize::MAX;
        while chosen.len() < self.max {
            if last == chosen.len() {
                break;
            }
            last = chosen.len();
            let tcs = targets(&chosen);
            if kinds.walker
                && let Some(c) = self.burn.walker_target(&tcs, dmg)
                && !self.tgt_p(&tcs, dmg, memory)
            {
                let assigned = dmg.min(lethal(g, c));
                chosen.push((Target::Object(c), if self.divided { assigned } else { 0 }));
                if self.divided {
                    dmg -= assigned;
                    if dmg <= 0 {
                        break;
                    }
                }
                continue;
            }
            let tcs = targets(&chosen);
            if kinds.creature && kinds.player {
                if self.tgt_p(&tcs, dmg, memory) {
                    chosen.push((enemy, if self.divided { dmg } else { 0 }));
                    if self.divided {
                        break;
                    }
                    continue;
                }
                if let Some(c) = self.burn.creature_target(&tcs, dmg, memory) {
                    if self.ability.is_none()
                        && !self.divided
                        && !self.immediately
                        && self.max == 1
                        && !t.removal(memory, c, dmg, enemy_legal, false)
                    {
                        return None;
                    }
                    let assigned = lethal(g, c);
                    chosen.push((
                        Target::Object(c),
                        if self.divided && assigned <= dmg {
                            assigned
                        } else {
                            0
                        },
                    ));
                    if self.divided {
                        dmg -= assigned;
                        if dmg <= 0 {
                            break;
                        }
                    }
                    continue;
                }
                let mut free = self.immediately || !chosen.is_empty();
                if let Some(act) = self.ability {
                    if g.turn.step == Some(Step::End) && reusable(act) && opponent_end_step(g, p) {
                        free = true;
                    }
                    if g.turn.phase == Phase::NextMain && act.is_loyalty_ability {
                        free = true;
                    }
                }
                if free && enemy_legal && !self.avoid_p() {
                    if !chosen.iter().any(|(x, _)| *x == enemy) {
                        chosen.push((enemy, if self.divided { dmg } else { 0 }));
                    }
                    if self.divided {
                        break;
                    }
                }
            } else if kinds.creature || kinds.walker {
                if let Some(c) = self.burn.creature_target(&tcs, dmg, memory) {
                    if !self.immediately
                        && self.max == 1
                        && !self.divided
                        && self.ability.is_none()
                        && !t.removal(memory, c, dmg, false, false)
                    {
                        return None;
                    }
                    chosen.push((Target::Object(c), 0));
                    if self.divided {
                        let next = self.burn.creature_target(&targets(&chosen), dmg, memory);
                        let dump = next.is_some_and(|n| g.current_controller(n) == Some(p));
                        let assigned = if dump { dmg } else { lethal(g, c) };
                        if let Some(last) = chosen.last_mut() {
                            last.1 = assigned.min(dmg);
                        }
                        dmg -= assigned;
                        if dmg <= 0 {
                            break;
                        }
                    }
                    continue;
                }
            } else if let Logic::LifeExactly(life) = self.logic {
                return opponents(g, p)
                    .find(|q| self.burn.legal.contains(&Target::Player(q.id)) && q.life == life)
                    .map(|q| vec![(Target::Player(q.id), 0)]);
            }
            let tcs = targets(&chosen);
            if enemy_legal && chosen.len() < self.max && !tcs.contains(&enemy) {
                let main2 = self.sorcery_speed && g.turn.phase == Phase::NextMain;
                if opponent_end_step(g, p) || main2 || self.immediately {
                    let ping = self.logic == Logic::PingAfterAttack && own_after_attackers(g, p);
                    if (ping && !self.avoid_p()) || self.tgt_p(&tcs, dmg, memory) {
                        chosen.push((enemy, if self.divided { dmg } else { 0 }));
                        if self.divided {
                            break;
                        }
                    }
                }
            }
        }
        if chosen.len() < self.min || chosen.is_empty() {
            return None;
        }
        if self.logic == Logic::OpponentGainLife
            && chosen.len() == 1
            && chosen[0].0 == enemy
            && g.can_gain_life(self.burn.enemy)
        {
            return None;
        }
        Some(chosen)
    }
}

// ComputerUtilCard.doesCreatureAttackAI: a fresh attack declaration.
fn attacks(g: &GameState, p: PlayerId, c: ObjectId, memory: &mut Memory) -> bool {
    let ready: Vec<_> = g
        .battlefield
        .iter()
        .copied()
        .filter(|&id| {
            g.current_controller(id) == Some(p)
                && g.calculated_card_types(id).contains(&CardType::Creature)
                && !g.is_tapped(id)
                && g.can_attack(id)
                && g.object(id).is_some_and(|o| {
                    !o.has_static_ability_id(Key::Defender)
                        && !o.has_static_ability_id(Key::CantAttack)
                        && (!g.is_summoning_sick(id) || o.has_static_ability_id(Key::Haste))
                })
        })
        .collect();
    if !ready.contains(&c) {
        return false;
    }
    let Some(foe) = multiplayer::preferred(g, p, true, memory) else {
        return false;
    };
    let ctx = AttackersContext::new(
        p,
        ready
            .iter()
            .map(|&creature| AttackerOptionContext {
                creature,
                creature_name: String::new(),
                must_attack: false,
                valid_targets: vec![ironsmith::combat_state::AttackTarget::Player(foe)],
            })
            .collect(),
    );
    combat::declare(g, &ctx, foe, None, memory)
        .into_iter()
        .any(|d| d.creature == c)
}

fn before_blocks(g: &GameState) -> bool {
    match g.turn.phase {
        Phase::Beginning | Phase::FirstMain => true,
        Phase::Combat => matches!(
            g.turn.step,
            None | Some(Step::BeginCombat) | Some(Step::DeclareAttackers)
        ),
        _ => false,
    }
}

fn attacked_this_turn(g: &GameState, p: PlayerId) -> bool {
    g.turn_store
        .turn_history
        .creatures_attacked_by_player_this_turn
        .get(&p)
        .is_some_and(|s| !s.is_empty())
}

// The X-restricted colors of a spell ("Spend only black mana on X").
fn x_colors(o: &Object) -> Option<ironsmith::ColorSet> {
    o.abilities.iter().find_map(|a| {
        let AbilityKind::Static(s) = &a.kind else {
            return None;
        };
        match &s.compiled_model()?.payload {
            ironsmith_core::StaticAbilityPayload::SpellManaSpendingRestriction(
                ironsmith_core::mana::ManaSpendingRestriction::OnX { colors, .. },
            ) => Some(*colors),
            _ => None,
        }
    })
}

fn color_bit(c: ironsmith::Color) -> u8 {
    match c {
        ironsmith::Color::White => 1,
        ironsmith::Color::Blue => 2,
        ironsmith::Color::Black => 4,
        ironsmith::Color::Red => 8,
        ironsmith::Color::Green => 16,
    }
}

// The color whose mana spent on X caps the life gained (Soul Burn).
fn capped_by(v: &Value) -> Option<ironsmith::Color> {
    match v.unhinted() {
        Value::ManaSpentOnX(c) => Some(*c),
        Value::Min(a, b) => capped_by(a).or_else(|| capped_by(b)),
        _ => None,
    }
}

fn score_targets(
    g: &GameState,
    p: PlayerId,
    plan: &mut Plan,
    chosen: Option<Vec<(Target, i32)>>,
    divided: bool,
    memory: &mut Memory,
    reserve: usize,
    damage: i32,
) -> i32 {
    finish(g, p, plan, chosen, Some(divided), memory, reserve, damage).unwrap_or(0)
}

pub(in crate::forge) fn score(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    activation: Option<&ironsmith::ability::ActivatedAbility>,
    plan: &mut Plan,
    memory: &mut Memory,
) -> Option<i32> {
    let o = g.object(id)?;
    let logic = detect(o, program, activation)?;
    let t = timing::Timing {
        g,
        p,
        id,
        instant: activation.is_some() || o.card_types.contains(&CardType::Instant),
    };
    if logic == Logic::Polukranos {
        return Some(monstrosity(g, p, id, activation?, plan, memory));
    }
    let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
        g,
        program,
        p,
        Some(id),
        None,
    );
    // Without a legal target the requirement is absent; the decision
    // still draws its chances before finding nothing to target.
    let (legal, min, max) = reqs.first().map_or((vec![], 1, Some(1)), |r| {
        (r.legal_targets.clone(), r.min_targets, r.max_targets)
    });
    let effects = flatten(program);
    let distributed = effects
        .iter()
        .find_map(|e| e.downcast_ref::<DealDistributedDamageEffect>());
    let aimed = damages(&effects).into_iter().find(|d| targeted(&d.target));
    let spec = match (distributed, aimed) {
        (Some(d), _) if logic != Logic::WildHunt => d.target.clone(),
        (_, Some(d)) => d.target.clone(),
        _ => effects.iter().find_map(|e| {
            e.downcast_ref::<ironsmith::effects::TargetOnlyEffect>()
                .map(|t| t.target.clone())
        })?,
    };
    let enemy = opponents(g, p)
        .filter(|q| legal.contains(&Target::Player(q.id)))
        .min_by_key(|q| q.life)
        .map_or_else(|| weakest(g, p).id, |q| q.id);
    let sorcery = activation.is_none() && o.card_types.contains(&CardType::Sorcery);
    let divided = logic == Logic::OpponentGainLife;
    let chooser = Chooser {
        burn: Burn {
            t: &t,
            legal: &legal,
            kinds: kinds(&spec),
            enemy,
            spell: activation.is_none(),
            sorcery,
        },
        logic,
        divided,
        min,
        max: max.unwrap_or(usize::MAX),
        immediately: immediately(g, id),
        ability: activation,
        sorcery_speed: sorcery,
    };
    match logic {
        Logic::Triskelion => {
            let n = g.counter_count(id, ironsmith::object::CounterType::PlusOnePlusOne) as i32;
            if n == 0 || !chooser.immediately && !g.stack.is_empty() {
                return Some(0);
            }
            let chosen = chooser.choose(n, memory);
            Some(score_targets(g, p, plan, chosen, false, memory, 0, n))
        }
        Logic::XLifeDrain => Some(drain(g, p, id, o, program, &chooser, plan, memory)),
        Logic::Nin => {
            let cost = activation?
                .mana_cost
                .costs()
                .iter()
                .find_map(|c| c.mana_cost_ref())
                .map(Shards::of)
                .unwrap_or_default();
            let dmg = leftover_x(&sources(g, p, id), &cost, memory);
            if hold_x(&t, &chooser, dmg, memory) {
                return Some(0);
            }
            if g.turn.step != Some(Step::End) {
                return Some(0);
            }
            let chosen = Chooser {
                immediately: true,
                ..chooser
            }
            .choose(dmg, memory);
            let Some(list) = chosen else { return Some(0) };
            let turn = g.turn.active_player;
            let ok = list.iter().any(|(target, _)| {
                matches!(*target, Target::Object(c) if g.current_controller(c) == Some(turn))
            });
            if !ok || !draw_drawback(g, p, dmg) {
                return Some(0);
            }
            plan.pay_x = Some(dmg.max(0) as u32);
            Some(score_targets(g, p, plan, Some(list), false, memory, 0, dmg))
        }
        _ => {
            let base = aimed
                .and_then(|d| fixed(&d.amount))
                .or_else(|| distributed.and_then(|d| fixed(&d.amount)))
                .or_else(|| damages(&effects).iter().find_map(|d| fixed(&d.amount)))
                .unwrap_or(0);
            let mut dmg = base;
            if let Logic::ProcRaid(raid) = logic {
                if g.turn.active_player == p && before_blocks(g) {
                    let ours: Vec<_> = g
                        .battlefield
                        .iter()
                        .copied()
                        .filter(|&c| {
                            g.current_controller(c) == Some(p)
                                && g.calculated_card_types(c).contains(&CardType::Creature)
                        })
                        .collect();
                    for c in ours {
                        if attacks(g, p, c, memory) {
                            return Some(0);
                        }
                    }
                }
                if attacked_this_turn(g, p) {
                    dmg = raid;
                }
            }
            if logic == Logic::WildHunt {
                dmg = wolves(g, p, id, &effects)
                    .iter()
                    .map(|&w| body(g, w).power)
                    .sum();
            }
            if dmg <= 0 {
                return Some(0);
            }
            // getDamagingSAToChain rejects divided damage and abilities
            // with subabilities after drawing its chance.
            let mut reserve = 0;
            let subability = effects.len() > 2
                || program
                    .segments
                    .iter()
                    .any(|s| !s.self_replacements.is_empty());
            let bonus = if divided || subability {
                let _ = t.chain_roll(memory);
                0
            } else {
                t.chain_damage(memory, &legal, &mut reserve)
            };
            let chosen = chooser.choose(dmg + bonus, memory);
            let mut score = score_targets(g, p, plan, chosen, divided, memory, reserve, dmg);
            // The damage to you is a subability: damageChooseNontargeted
            // refuses damage that leaves 3 life or less.
            if let Logic::SelfDamage(own) = logic
                && own + 3 >= g.players[p.index()].life
            {
                score = 0;
            }
            if score > 0 && divided {
                // The life gain names a target opponent of its own.
                let mut list = plan.announcement.targets.clone().unwrap_or_default();
                for other in reqs.iter().skip(1) {
                    let Some(q) = opponents(g, p)
                        .map(|q| Target::Player(q.id))
                        .find(|q| other.legal_targets.contains(q))
                    else {
                        score = 0;
                        break;
                    };
                    list.push(q);
                }
                plan.announcement.targets = Some(list);
            }
            Some(score)
        }
    }
}

// The untapped creatures sharing the tapped type, other than the source.
fn wolves(g: &GameState, p: PlayerId, id: ObjectId, effects: &[&Effect]) -> Vec<ObjectId> {
    let Some(filter) = effects.iter().find_map(|e| {
        let tap = e.downcast_ref::<ironsmith::effects::TapEffect>()?;
        match tap.target.base() {
            ChooseSpec::All(f) => Some(f.clone()),
            _ => None,
        }
    }) else {
        return vec![];
    };
    g.battlefield
        .iter()
        .copied()
        .filter(|&w| {
            w != id
                && g.current_controller(w) == Some(p)
                && !g.is_tapped(w)
                && g.calculated_card_types(w).contains(&CardType::Creature)
                && filter
                    .subtypes
                    .iter()
                    .all(|s| g.calculated_subtypes(w).contains(s))
        })
        .collect()
}

// DrawAi.chkDrawback for the X cards the damaged creature's controller
// draws: the untargeted branch still reads our own library and hand.
fn draw_drawback(g: &GameState, p: PlayerId, cards: i32) -> bool {
    let me = &g.players[p.index()];
    let cards = i64::from(cards);
    let library = me.library.len() as i64;
    if cards >= library - 3 {
        return spell::threat::wins_from_empty_library(g, p) && g.can_win_game(p);
    }
    let hand = me.hand.len() as i64;
    let max_hand = if me.max_hand_size < 0 {
        i64::from(i32::MAX)
    } else {
        i64::from(me.max_hand_size)
    };
    !(hand + cards > max_hand && hand > max_hand)
}

// HOLD_X_DAMAGE_SPELLS_FOR_MORE_DAMAGE_CHANCE: true when the AI holds.
fn hold_x(t: &timing::Timing, chooser: &Chooser, dmg: i32, memory: &mut Memory) -> bool {
    let g = t.g;
    let p = t.p;
    let (chance, threshold) = memory.profile.settings().hold_x;
    if memory.percent_roll() >= chance {
        return false;
    }
    // ComputerUtil.aiLifeInDanger(ai, false, 0).
    let in_danger = forecast::Forecast::new(g, p).in_danger(memory);
    let lethal = chooser.burn.kinds.player
        && opponents(g, p)
            .min_by_key(|q| q.life)
            .is_some_and(|q| g.can_lose_game(q.id) && q.life <= dmg);
    dmg < threshold as i32 && g.turn.turn_number / 2 < threshold && !in_danger && !lethal
}

// DamageDealAi.doXLifeDrainLogic.
#[allow(clippy::too_many_arguments)]
fn drain(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    o: &Object,
    program: &ResolutionProgram,
    chooser: &Chooser,
    plan: &mut Plan,
    memory: &mut Memory,
) -> i32 {
    let Some(cost) = o.mana_cost.as_deref() else {
        return 0;
    };
    let cost = Shards::of(cost);
    let lands = sources(g, p, id);
    // XColor names one color. Forge reads a list of colors ("Black,Red")
    // as colorless, which no basic land pays.
    let colors = x_colors(o);
    let shard = match colors {
        Some(set) if set.count() == 1 => Shards {
            colored: vec![
                ironsmith::Color::ALL
                    .into_iter()
                    .filter(|c| set.contains(*c))
                    .map(color_bit)
                    .fold(0, |a, b| a | b),
            ],
            ..Shards::default()
        },
        Some(_) => Shards {
            colorless: 1,
            ..Shards::default()
        },
        None => Shards {
            generic: 1,
            ..Shards::default()
        },
    };
    let mut dmg = leftover_shard(&lands, &cost, &shard, memory);
    // canPayManaCost(sa, ai, dmg) on the damage subability.
    loop {
        let extra = Shards {
            generic: dmg as usize,
            ..Shards::default()
        };
        let (ok, paid) = extra.pay(&lands);
        rolls(memory, paid);
        if ok || dmg <= 0 {
            break;
        }
        dmg -= 1;
    }
    // Soul Burn records how much of X another X color paid.
    let gain_cap = flatten(program).iter().find_map(|e| {
        e.downcast_ref::<ironsmith::effects::GainLifeEffect>()
            .and_then(|gain| capped_by(&gain.amount))
    });
    if let (Some(set), Some(capped)) = (colors, gain_cap) {
        for other in ironsmith::Color::ALL {
            if set.contains(other) && other != capped {
                let other = Shards {
                    colored: vec![color_bit(other)],
                    ..Shards::default()
                };
                let _paid_by_other = leftover_shard(&lands, &cost, &other, memory);
            }
        }
    }
    let foe = weakest(g, p);
    if dmg < 3 && dmg < foe.life {
        return 0;
    }
    let creature = g.battlefield.iter().copied().find(|&c| {
        g.calculated_card_types(c).contains(&CardType::Creature)
            && g.current_controller(c)
                .is_some_and(|q| g.are_opponents(p, q))
            && {
                let b = body(g, c);
                let toughness = g.calculated_toughness(c).unwrap_or(0);
                !g.object_has_static_ability_id(c, Key::Indestructible)
                    && toughness <= dmg
                    && (toughness == dmg && toughness >= 3 || b.power >= 5)
            }
    });
    let target = match creature {
        Some(c) if dmg < foe.life => Target::Object(c),
        _ => Target::Player(foe.id),
    };
    if !chooser.burn.legal.contains(&target) {
        return 0;
    }
    plan.pay_x = Some(dmg.max(0) as u32);
    score_targets(g, p, plan, Some(vec![(target, 0)]), false, memory, 0, dmg)
}

// CountersPutAi for Monstrosity X with the Polukranos logic.
fn monstrosity(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    act: &ironsmith::ability::ActivatedAbility,
    plan: &mut Plan,
    memory: &mut Memory,
) -> i32 {
    if g.is_monstrous(id) {
        return 0;
    }
    let cost = act
        .mana_cost
        .costs()
        .iter()
        .find_map(|c| c.mana_cost_ref())
        .map(Shards::of)
        .unwrap_or_default();
    let amount = leftover_x(&sources(g, p, id), &cost, memory);
    if amount <= 0 {
        return 0;
    }
    // Some opposing creature must fail to kill the monster in a fight.
    let theirs: Vec<_> = opposing_creatures(g, p);
    if !theirs.is_empty() && theirs.iter().all(|&c| can_kill(g, c, id, 0)) {
        return 0;
    }
    // Instant-speed +1/+1 counters wait for the opponent's end step.
    let reusable = reusable(act);
    if !(immediately(g, id) || reusable && opponent_end_step(g, p)) {
        return 0;
    }
    plan.pay_x = Some(amount as u32);
    600
}

fn opposing_creatures(g: &GameState, p: PlayerId) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&c| {
            g.calculated_card_types(c).contains(&CardType::Creature)
                && g.current_controller(c)
                    .is_some_and(|q| g.are_opponents(p, q))
        })
        .collect()
}

// FightAi.canKill: the fighter's power (plus a pump) is lethal.
fn can_kill(g: &GameState, fighter: ObjectId, victim: ObjectId, pump: i32) -> bool {
    let damage = body(g, fighter).power + pump;
    let v = body(g, victim);
    if damage <= 0 || v.shield || combat_predict::can_regenerate(g, victim) {
        return false;
    }
    lethal(g, victim) <= damage
}

/// DamageDealAi's Polukranos logic: divide the monstrosity damage among
/// opposing creatures, best first, skipping any whose fight back (with
/// the damage of those before it) would kill the source.
// Not yet wired to the trigger: its target prompt does not expose the
// monstrosity X (see NOTICE.md), so games still use the generic division.
#[cfg_attr(not(test), allow(dead_code))]
pub(in crate::forge) fn monstrous(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    x: u32,
    legal: &[Target],
    memory: &mut Memory,
) -> Option<Vec<(Target, u32)>> {
    let _ = memory;
    let mut dmg = x as i32;
    let mut theirs: Vec<_> = opposing_creatures(g, p)
        .into_iter()
        .filter(|&c| legal.contains(&Target::Object(c)))
        .collect();
    theirs.sort_by_key(|&c| std::cmp::Reverse(body(g, c).value));
    let mut chosen: Vec<(Target, u32)> = vec![];
    let mut taken = 0;
    for &c in &theirs {
        if can_kill(g, c, id, taken) {
            continue;
        }
        let assigned = lethal(g, c);
        if assigned <= dmg && !body(g, c).shield && !combat_predict::can_regenerate(g, c) {
            chosen.push((Target::Object(c), assigned.max(0) as u32));
            dmg -= assigned;
        }
        taken += body(g, c).power;
        if dmg == 0 {
            return Some(chosen);
        }
    }
    if dmg > 0
        && let Some(last) = chosen.last_mut()
    {
        last.1 += dmg as u32;
        return Some(chosen);
    }
    // A safe target takes the rest. Without one Forge falls through to
    // the general target loop, which the caller's chooser handles; with no
    // legal target at all that loop chooses nothing.
    if theirs.is_empty() {
        return Some(chosen);
    }
    let c = *theirs.iter().find(|&&c| !can_kill(g, c, id, 0))?;
    chosen.push((Target::Object(c), dmg.max(0) as u32));
    Some(chosen)
}
