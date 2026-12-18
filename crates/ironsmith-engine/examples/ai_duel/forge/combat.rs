// SPDX-License-Identifier: GPL-3.0-or-later
//! Combat estimates for AiAttackController and AiBlockController. The duel
//! runner validates joint declarations against the live rules before commit.
use super::*;
use evaluate::Body;
use ironsmith::{
    combat_state::AttackTarget,
    decisions::spec::{AttackerDeclaration, BlockerDeclaration},
};
use std::collections::{BTreeMap, BTreeSet};

// ComputerUtilCombat predicts an affordable boost once for each
// activated ability. Keep the creature's current exchange value. These
// bonuses are forecasts, not actual counters or changes to the board.
pub(super) fn fighting_body(g: &GameState, id: ObjectId, attacker: bool) -> Body {
    use ironsmith::{
        ChooseSpec,
        ability::ActivationTiming,
        costs::PaymentReason,
        effects::PutCountersEffect,
        mana_payment::{ManaPaymentRequest, check_mana_payment},
        object::CounterType,
    };
    let mut unit = body(g, id);
    // Pair predictions read block triggers. canRegenerate counts as
    // indestructible in canDestroyAttacker and canDestroyBlocker.
    unit.traits = combat_predict::traits(g, id);
    unit.protected |= combat_predict::can_regenerate(g, id);
    let Some(p) = g.current_controller(id) else {
        return unit;
    };
    let Some(abilities) = g.current_abilities(id) else {
        return unit;
    };
    for ability in abilities.iter() {
        let AbilityKind::Activated(a) = &ability.kind else {
            continue;
        };
        if a.timing != ActivationTiming::AnyTime || !ability.functions_in(&Zone::Battlefield) {
            continue;
        }
        let Some(e) = a
            .effects
            .segments
            .first()
            .and_then(|s| s.default_effects.first())
            .map(cards::instruction)
        else {
            continue;
        };
        let transform = e
            .downcast_ref::<ironsmith::effects::TransformEffect>()
            .filter(|_| !g.is_transformed_permanent(id));
        let (spec, power, life) = if let Some(flip) = transform {
            (&flip.target, 0, 0)
        } else if let Some(put) = e.downcast_ref::<PutCountersEffect>() {
            if put.counter_type != CounterType::PlusOnePlusOne {
                continue;
            }
            let n = put.amount.constant_integer().unwrap_or_default();
            (&put.target, n, n)
        } else if let Some((spec, power, life, _)) = cards::boost(e) {
            (spec, power.unwrap_or_default(), life.unwrap_or_default())
        } else {
            continue;
        };
        if (transform.is_none() && power <= 0 && life <= 0)
            || !matches!(spec.base(), ChooseSpec::Source)
        {
            continue;
        }
        let costs = a.mana_cost.costs();
        let tap = costs.iter().any(|c| c.requires_tap());
        if tap
            && (g.is_tapped(id)
                || g.is_summoning_sick(id) && !g.object_has_static_ability_id(id, Key::Haste))
        {
            continue;
        }
        if !costs.iter().all(|c| {
            c.requires_tap()
                || c.mana_cost_ref().is_some_and(|m| {
                    let request =
                        ManaPaymentRequest::new(p, id, PaymentReason::ActivateAbility, m.clone());
                    check_mana_payment(g, &request).is_ok()
                })
        }) {
            continue;
        }
        if attacker && tap && !unit.vigilance {
            continue;
        }
        // ComputerUtilCombat.canTransform evaluates the back face
        // for kill predictions, while block priorities and value
        // comparisons still refer to the creature in play.
        if transform.is_some() {
            if g.can_transform(id) {
                let mut after = g.clone();
                if matches!(after.transform_permanent(id), Ok(true)) {
                    let mut projected = body(&after, id);
                    projected.value = unit.value;
                    projected.traits = combat_predict::traits(&after, id);
                    return projected;
                }
            }
            continue;
        }
        if !attacker || !tap {
            unit.power = unit
                .power
                .saturating_add(power.clamp(0, 10_000) as i32)
                .min(10000);
        }
        unit.life = unit
            .life
            .saturating_add(life.clamp(0, 10_000) as i32)
            .min(10000);
    }
    unit
}

#[derive(Default, Debug)]
pub(super) struct Exchange {
    pub(super) killed: bool,
    pub(super) cost: i32,
    pub(super) through: i32,
    pub(super) saved: i32,
    /// `saved` less the attacker's unblocked_cut: what the block takes
    /// off the defender's unblocked damage and poison tally.
    pub(super) relief: i32,
}

#[derive(Clone, Copy)]
struct Unit<'a> {
    card: &'a Body,
    remaining: i32,
    shield: bool,
    dead: bool,
}
impl<'a> Unit<'a> {
    fn new(b: &'a Body) -> Self {
        Self {
            card: b,
            remaining: b.life,
            shield: b.shield,
            dead: false,
        }
    }
    fn hits(self, first: bool) -> bool {
        !self.dead && (self.card.double || self.card.first == first)
    }
    fn hit(&mut self, damage: i32, touch: bool) {
        if damage <= 0 || self.dead {
            return;
        }
        if self.shield {
            self.shield = false;
            return;
        }
        self.remaining -= damage;
        self.dead = !self.card.protected && (touch || self.remaining <= 0);
    }
}

// Simultaneous assignment within each damage step. Marked damage, shields and
// surviving blockers carry over from first strike to regular combat damage.
pub(super) fn exchange(a: &Body, group: &[&Body]) -> Exchange {
    // ComputerUtilCombat predicts the block triggers of each pair first.
    let prepared = combat_predict::prepare(a, group);
    let unblocked = a.damage();
    // The defender's tally counts unblocked damage after unblocked_cut.
    let tally = (unblocked - a.traits.unblocked_cut).max(0);
    if prepared.attacker_removed {
        return Exchange {
            killed: true,
            saved: unblocked,
            relief: tally,
            ..Default::default()
        };
    }
    let a = &prepared.attacker;
    let mut attacker = Unit::new(a);
    let mut blockers: Vec<_> = prepared
        .blockers
        .iter()
        .map(|(b, removed)| Unit {
            dead: *removed,
            ..Unit::new(b)
        })
        .collect();
    let mut result = Exchange {
        cost: blockers.iter().filter(|u| u.dead).map(|u| u.card.value).sum(),
        ..Default::default()
    };
    blockers.sort_by_key(|u| std::cmp::Reverse(u.card.value));
    for first in [true, false] {
        let mut incoming = 0;
        let mut touch = false;
        for b in &blockers {
            if b.hits(first) {
                incoming += b.card.power;
                touch |= b.card.touch && b.card.power > 0;
            }
        }
        if attacker.hits(first) {
            let mut left = a.power;
            for b in blockers.iter_mut().filter(|u| !u.dead) {
                let assigned = left.min(if a.touch { 1 } else { b.remaining.max(0) });
                b.hit(assigned, a.touch);
                left -= assigned;
                if b.dead {
                    result.cost += b.card.value
                }
            }
            if a.trample || group.is_empty() {
                result.through += left
            }
        }
        attacker.hit(incoming, touch);
        if attacker.dead {
            break;
        }
    }
    result.killed = attacker.dead;
    result.saved = unblocked - result.through;
    result.relief = (tally - result.through).max(0);
    result
}

pub(super) fn legal_block(g: &GameState, attacker: ObjectId, blocker: ObjectId) -> bool {
    let (Some(a), Some(b)) = (g.object(attacker), g.object(blocker)) else {
        return false;
    };
    ironsmith::rules::combat::can_block(a, b, g)
}

fn danger(g: &GameState, p: PlayerId, infect: bool) -> i32 {
    let player = &g.players[p.index()];
    if infect {
        10 - (player.poison_counters.min(10) as i32)
    } else {
        player.life
    }
}

fn attack_into_trade(
    g: &GameState,
    p: PlayerId,
    foe: PlayerId,
    lethal_unblocked: bool,
    memory: &mut Memory,
) -> bool {
    let settings = memory.profile.settings();
    let trade = memory.percent_roll() < settings.attack_trade;
    if settings.aggro && trade {
        if !lethal_unblocked {
            return true;
        }
        // With lethal power the ordinary trade test is short-circuited
        // after its roll. Reckless also attacks into a tapped-out opponent.
        memory.percent_roll();
        return crate::interaction::mana_up(g, foe.index()) == 0
            || memory.percent_roll() < settings.attack_with_mana;
    }
    let ours = g
        .turn_store
        .turn_history
        .total_life_lost_for_players(&[p])
        .saturating_add(
            g.turn_store
                .previous_turn_history
                .total_life_lost_for_players(&[p]),
        );
    let pressure = g
        .turn_store
        .turn_history
        .total_life_lost_for_players(&[foe])
        .saturating_mul(2);
    memory.percent_roll() < settings.attack_with_mana && ours < pressure
}
#[derive(Default)]
struct Race {
    attrition: bool,
    trade: bool,
    favorable: bool,
    evasive_only: bool,
    lethal_unblocked: bool,
}
// AiAttackController compares the number of turns before either army
// can deal lethal damage. With more attackers than defenders it also
// estimates attrition, losing the most powerful remaining attackers to
// blocks at the end of each round.
fn attack_race(
    g: &GameState,
    p: PlayerId,
    foe: PlayerId,
    army: &[(&AttackerOptionContext, Body)],
    defenders: &[(ObjectId, Body)],
    burn: i32,
) -> Race {
    if !g.can_lose_life(foe) {
        return Race::default();
    }
    let attacks_next = |id| {
        g.object(id).is_some_and(|o| {
            !o.has_static_ability_id(Key::Defender)
                && !o.has_static_ability_id(Key::CantAttack)
                && !g.is_phased_out(id)
        })
    };
    let mut power = 0i64;
    let mut ours = 0;
    let mut potential = Vec::new();
    for &id in &g.battlefield {
        if g.current_controller(id) != Some(p)
            || !g.calculated_card_types(id).contains(&CardType::Creature)
            || !attacks_next(id)
        {
            continue;
        }
        let a = body(g, id);
        if a.damage() > 0 {
            ours += 1;
            power += i64::from(a.damage());
            potential.push(id);
        }
    }
    // CombatUtil.canBlock(..., true) considers blockers next turn.
    // Keep the live tapped state for the current declaration and assault.
    let untapped = defenders.iter().any(|(id, _)| g.is_tapped(*id)).then(|| {
        let mut next = g.clone();
        for &(id, _) in defenders {
            if next.is_tapped(id) {
                next.untap(id);
            }
        }
        next
    });
    let next = untapped.as_ref().unwrap_or(g);
    let mut enemy = 0;
    let mut incoming = 0i64;
    let mut blockers = 0;
    for (id, b) in defenders {
        if b.damage() > 0 && attacks_next(*id) {
            enemy += 1;
            incoming += i64::from(b.damage());
        }
        if let Some(i) = potential.iter().position(|&a| legal_block(next, a, *id)) {
            potential.remove(i);
            blockers += 1;
        }
    }
    let turns = |life: i32, damage: i64| {
        if damage > 0 {
            f64::from(life) / damage as f64
        } else {
            1_000_000.0
        }
    };
    let mut remaining = i64::from(g.players[foe.index()].life);
    let their_clock = turns(g.players[foe.index()].life.saturating_sub(burn), power);
    let our_clock = turns(g.players[p.index()].life, incoming);
    let lead = our_clock - their_clock;
    // Aggression 1 only allows an unblocked attack or a safe attack
    // into one blocker. A race between evasive creatures can restore
    // the ordinary attack strategy even when outnumbered.
    let evasive_only = our_clock <= 1.0 && lead + ours as f64 - (enemy as f64) < -1.0 && {
        let outgoing = army
            .iter()
            .filter(|(opt, _)| {
                defenders
                    .iter()
                    .all(|(id, _)| !legal_block(g, opt.creature, *id))
            })
            .map(|(_, a)| i64::from(a.damage()))
            .sum::<i64>();
        outgoing == 0 || {
            let evade = defenders
                .iter()
                .filter(|(id, _)| {
                    attacks_next(*id)
                        && g.battlefield.iter().all(|&b| {
                            g.current_controller(b) != Some(p)
                                || !g.calculated_card_types(b).contains(&CardType::Creature)
                                || !legal_block(next, *id, b)
                        })
                })
                .map(|(_, b)| i64::from(b.damage()))
                .sum::<i64>();
            -lead >= 1.0 + (remaining - outgoing) as f64 / evade as f64
        }
    };
    let mut race = Race {
        attrition: false,
        trade: army.len() > 1 && lead >= 1.0 && (their_clock < 2.0 || ours > enemy),
        evasive_only,
        favorable: army.len() > 1 && lead >= 0.0,
        lethal_unblocked: their_clock <= 1.0,
    };
    if lead <= 0.0 || army.len() <= enemy {
        return race;
    }
    let mut unblocked = army
        .iter()
        .map(|(_, a)| i64::from(a.power.max(0)))
        .collect::<Vec<_>>();
    unblocked.sort_unstable();
    unblocked.truncate(army.len() - enemy);
    for _ in 1..99 {
        if unblocked.is_empty() {
            break;
        }
        remaining -= unblocked.iter().sum::<i64>();
        if remaining <= 0 {
            race.attrition = true;
            break;
        }
        unblocked.truncate(unblocked.len().saturating_sub(blockers));
    }
    race
}

// doesSpecifiedCreatureAttackAI restricts the attack declaration to a
// single card. The race still compares *both* complete battlefields.
// In particular a virtual pump can fail to enable an attacker when
// the AI would only risk an evasive or singly blocked attack.
pub(super) fn single_attack(
    g: &GameState,
    p: PlayerId,
    foe: PlayerId,
    id: ObjectId,
    attacker: &Body,
    memory: &mut Memory,
) -> (bool, bool) {
    let opt = AttackerOptionContext {
        creature: id,
        creature_name: String::new(),
        must_attack: false,
        valid_targets: vec![AttackTarget::Player(foe)],
    };
    let defenders: Vec<_> = g
        .battlefield
        .iter()
        .copied()
        .filter(|&b| {
            g.current_controller(b) == Some(foe)
                && g.calculated_card_types(b).contains(&CardType::Creature)
        })
        .map(|b| (b, fighting_body(g, b, false)))
        .collect();
    let race = attack_race(g, p, foe, &[(&opt, attacker.clone())], &defenders, 0);
    let trade = race.attrition || attack_into_trade(g, p, foe, race.lethal_unblocked, memory);
    (trade, !trade && race.evasive_only)
}

pub(crate) fn attackers(
    g: &GameState,
    c: &AttackersContext,
    memory: &mut Memory,
) -> Vec<AttackerDeclaration> {
    if c.attacker_options.is_empty() {
        return vec![];
    }
    let p = c.player;
    let Some(foe) = multiplayer::preferred(g, p, true, memory) else {
        return vec![];
    };
    let result = declare(g, c, foe, None, memory);
    enlist::prepare(g, result.iter().map(|a| a.creature), memory);
    result
}

pub(super) fn declare(
    g: &GameState,
    c: &AttackersContext,
    foe: PlayerId,
    removed: Option<ObjectId>,
    memory: &mut Memory,
) -> Vec<AttackerDeclaration> {
    let p = c.player;
    let burn = possible_noncombat_damage(g, p, foe, memory);
    if c.attacker_options.is_empty() || attack_rules::limit(g, foe) == Some(0) {
        return vec![];
    }
    // Forced attackers, or every attacker under Season of the Witch.
    let finish = |forced: &mut dyn Iterator<Item = ObjectId>, memory: &mut Memory| {
        let mut out: Vec<_> = forced
            .map(|creature| AttackerDeclaration {
                creature,
                target: AttackTarget::Player(foe),
            })
            .collect();
        attack_rules::order(g, &mut out, &[], None);
        attack_rules::reinforce(g, c, foe, &mut out, memory);
        attack_rules::pay(g, p, &mut out);
        out
    };
    let season = attack_hazards::season(g);
    let forced: Vec<_> = c
        .attacker_options
        .iter()
        .filter(|o| o.valid_targets.contains(&AttackTarget::Player(foe)))
        .filter(|o| o.must_attack || season)
        .map(|o| o.creature)
        .collect();
    if season {
        return finish(&mut forced.into_iter(), memory);
    }
    let defenders: Vec<_> = g
        .battlefield
        .iter()
        .copied()
        .filter(|&i| {
            g.object(i).is_some_and(|o| {
                Some(i) != removed
                    && g.controller_of(o) == foe
                    && g.calculated_card_types(i).contains(&CardType::Creature)
            })
        })
        .map(|id| (id, fighting_body(g, id, false)))
        .collect();
    let mut army: Vec<_> = c
        .attacker_options
        .iter()
        .map(|opt| (opt, fighting_body(g, opt.creature, true)))
        .collect();
    army.sort_by_key(|(_, a)| std::cmp::Reverse(a.damage()));
    let mut available = BTreeSet::new();
    for (id, _) in &defenders {
        if !g.is_tapped(*id) && g.can_block(*id) {
            available.insert(*id);
        }
    }
    let mut damage = [0; 2];
    let Race {
        attrition,
        trade: winning_race,
        favorable: favorable_race,
        evasive_only,
        lethal_unblocked,
    } = attack_race(g, p, foe, &army, &defenders, burn);
    if army.iter().any(|(_, a)| a.damage() > 0) {
        // The aggression comparison independently estimates the same damage.
        possible_noncombat_damage(g, p, foe, memory);
    }
    // The comparison without the last opposing creature wins by
    // attrition before the controller needs to consider random trades.
    let aggressive = attrition
        || winning_race
        || (removed.is_some() && defenders.is_empty())
        || attack_into_trade(g, p, foe, lethal_unblocked, memory);
    // The safety of an attack against its legal blockers. A battle cry of
    // an earlier attacker reassesses it with the predicted bonus.
    let aggro = memory.profile.settings().aggro;
    let open = available.clone();
    let assess = |creature: ObjectId, a: &Body| {
        let min = g
            .object(creature)
            .map_or(1, |o| {
                ironsmith::rules::combat::minimum_blockers_with_game(o, g)
            })
            .max(1);
        let mut legal: Vec<_> = defenders
            .iter()
            .filter(|(id, _)| open.contains(id) && legal_block(g, creature, *id))
            .collect();
        legal.sort_by_key(|(_, b)| {
            let trade = exchange(a, &[b]);
            (!trade.killed, trade.cost, b.value)
        });
        let group_only = min == 1
            && legal.len() >= 2
            && legal.iter().all(|(_, b)| {
                let r = exchange(a, &[b]);
                !r.killed && r.cost > 0
            });
        // At aggression three Forge accepts a trade when the attacker
        // kills every possible blocker individually and each blocker
        // capable of killing it alone has strictly higher value.
        let favorable_trade = favorable_race
            && legal.iter().all(|(_, b)| {
                let exchange = exchange(a, &[b]);
                exchange.cost > 0 && (!exchange.killed || b.value > a.value)
            });
        let mut safe = true;
        if !group_only && !favorable_trade && legal.len() >= min {
            let mut group = vec![];
            for (_, b) in legal.iter().take(min.max(3)) {
                group.push(b);
                if group.len() < min {
                    continue;
                }
                let trade = exchange(a, &group);
                // A trampler can still damage the player in a trade.
                if (trade.killed
                    && trade.through == 0
                    && !a.cant_block
                    && !(aggressive && trade.cost > 0))
                    || (!trade.killed && trade.through == 0 && trade.cost == 0
                        // At aggression four Forge attacks into a harmless
                        // block, but won't attack only to gain life.
                        && if aggressive && aggro {
                            legal.iter().any(|(_, b)| b.power > 0)
                        } else {
                            // Nor without an attack trigger worth the block.
                            !a.lifelink
                                && !attack_hazards::has_attack_effect(g, creature)
                                && !combat_hints::combat_effect(g, creature)
                        })
                {
                    safe = false;
                    break;
                }
            }
        }
        let edges: Vec<_> = legal.iter().map(|(id, _)| *id).collect();
        (safe, min, edges, group_only)
    };
    let mut proposed = Vec::new();
    for (opt, a) in &army {
        let (safe, min, edges, group_only) = assess(opt.creature, a);
        proposed.push((*opt, a, safe, min, edges, group_only));
    }
    // Reserve blockers for attackers with the fewest legal answers first.
    // This keeps a ground attacker from using up the only flying blocker.
    proposed.sort_by_key(|(_, a, _, _, edges, _)| (edges.len(), std::cmp::Reverse(a.damage())));
    // doAssault leaves out the attackers whose tax it cannot pay.
    let unpaid = attack_rules::unaffordable(
        g,
        p,
        foe,
        &army.iter().map(|(opt, _)| opt.creature).collect::<Vec<_>>(),
    );
    for (opt, a, _, min, edges, _) in &proposed {
        if !opt.valid_targets.contains(&AttackTarget::Player(foe)) || unpaid.contains(&opt.creature)
        {
            continue;
        }
        let ids: Vec<_> = edges
            .iter()
            .copied()
            .filter(|id| available.contains(id))
            .take(*min)
            .collect();
        let i = usize::from(a.infect);
        if ids.len() == *min {
            let mut group = vec![];
            for id in ids {
                available.remove(&id);
                if let Some((_, b)) = defenders.iter().find(|(x, _)| *x == id) {
                    group.push(b)
                }
            }
            damage[i] += exchange(a, &group).through;
        } else {
            damage[i] += a.damage()
        }
    }
    // An attritional attack uses the most aggressive strategy but still
    // reserves enough blockers to survive. Immediate lethal bypasses it.
    let assault = damage[0].saturating_add(burn) >= danger(g, foe, false)
        || damage[1] >= danger(g, foe, true)
        || attack_hazards::ascension(g, p, army.len());
    // AiAttackController.declareAttackers: the exalted attack and the
    // attack limit replace the aggression comparison.
    let max = attack_rules::limit(g, foe);
    let ids: Vec<_> = army.iter().map(|(opt, _)| opt.creature).collect();
    let Some(left) =
        attack_hazards::remaining(g, p, foe, &ids, &forced, &defenders, assault, max, aggro)
    else {
        return finish(&mut forced.into_iter(), memory);
    };
    // removeBlocker affects the comparison of forces. The separate
    // canBeBlockedProfitably simulation uses the real battlefield.
    let actual = removed
        .filter(|&id| {
            g.current_controller(id) == Some(foe)
                && g.calculated_card_types(id).contains(&CardType::Creature)
        })
        .map(|id| (id, fighting_body(g, id, false)));
    let parity = defenders.len() + usize::from(actual.is_some())
        >= g.battlefield
            .iter()
            .filter(|&&id| {
                g.current_controller(id) == Some(p)
                    && g.calculated_card_types(id).contains(&CardType::Creature)
            })
            .count();
    if !assault {
        let forced: Vec<_> = army
            .iter()
            .map(|(opt, _)| opt.creature)
            .filter(|id| {
                memory.attackers.contains(id)
                    || c.attacker_options
                        .iter()
                        .any(|o| o.creature == *id && o.must_attack)
            })
            .collect();
        let bodies: Vec<_> = army
            .iter()
            .filter(|(opt, _)| opt.valid_targets.contains(&AttackTarget::Player(foe)))
            .map(|(opt, a)| (opt.creature, a.clone()))
            .collect();
        if let Some(ids) = attack_rules::exalted_or_limited(
            g, p, &bodies, &defenders, &forced, max, parity, memory,
        ) {
            let mut out: Vec<_> = ids
                .into_iter()
                .map(|creature| AttackerDeclaration {
                    creature,
                    target: AttackTarget::Player(foe),
                })
                .collect();
            // Both branches set aiAggression 6, so exertAttackers exerts.
            if removed.is_none() && g.turn.step == Some(Step::DeclareAttackers) {
                memory.exert_aggressive = true;
            }
            attack_rules::reinforce(g, c, foe, &mut out, memory);
            attack_rules::pay(g, p, &mut out);
            return out;
        }
    }
    if removed.is_none() && g.turn.step == Some(Step::DeclareAttackers) {
        memory.exert_aggressive = aggressive || assault;
    }
    let (held, freed) = if !assault {
        if g.turn_store.extra_turns.last() == Some(&p) {
            (vec![], vec![])
        } else if let Some(fog) = &memory.fog
            && g.object(fog.card).is_some()
        {
            (vec![fog.card], vec![])
        } else {
            forecast::Forecast::new(g, p).hold_back(c, memory)
        }
    } else {
        (vec![], vec![])
    };
    let mut out = vec![];
    // Keep enough creatures home to survive the crack-back, except when
    // pursuing lethal or attacking with vigilance.
    // notNeededAsBlockers adds available creatures back in descending
    // power order. This also determines who gets the first trade roll.
    proposed.sort_by_key(|(_, a, _, _, _, _)| std::cmp::Reverse(a.power));
    let exalted = attack_rules::alone(g, p).exalted;
    for (opt, a, safe, _, edges, group_only) in proposed {
        // isEffectiveAttacker, which also gates the assault.
        // Forge adds the forced and remembered attackers to combat before
        // either loop, so they count wherever they sort.
        let mut declared: Vec<_> = army
            .iter()
            .filter(|(o, _)| {
                (o.must_attack || memory.attackers.contains(&o.creature))
                    && o.valid_targets.contains(&AttackTarget::Player(foe))
            })
            .map(|(o, _)| o.creature)
            .collect();
        for d in &out {
            let d: &AttackerDeclaration = d;
            if !declared.contains(&d.creature) {
                declared.push(d.creature);
            }
        }
        declared.retain(|&id| id != opt.creature);
        let bonus = attack_hazards::battle_cry(g, &declared, opt.creature);
        let boosted;
        let (a, safe, edges, group_only) = if bonus > 0 {
            boosted = Body {
                power: a.power.saturating_add(bonus),
                ..a.clone()
            };
            let (safe, _, edges, group_only) = assess(opt.creature, &boosted);
            (&boosted, safe, edges, group_only)
        } else {
            (a, safe, edges, group_only)
        };
        let effective = attack_hazards::effective(
            g,
            p,
            opt.creature,
            a,
            exalted,
            &declared,
            army.len(),
            false,
        );
        let committed = opt.must_attack || memory.attackers.contains(&opt.creature);
        if !committed && !left.contains(&opt.creature) {
            continue;
        }
        if assault && !committed && !effective {
            continue;
        }
        if !assault && !committed {
            if held.contains(&opt.creature) {
                continue;
            }
            let profitable = !attrition
                && (!edges.is_empty() || actual.is_some())
                && profitable_group(
                    g,
                    foe,
                    opt.creature,
                    a,
                    defenders
                        .iter()
                        .filter(|(id, _)| edges.contains(id))
                        .map(|(id, b)| (*id, b))
                        .chain(
                            actual
                                .iter()
                                .filter(|(id, _)| {
                                    !g.is_tapped(*id)
                                        && g.can_block(*id)
                                        && legal_block(g, opt.creature, *id)
                                })
                                .map(|(id, b)| (*id, b)),
                        )
                        .collect(),
                    parity,
                    memory,
                );
            // Trample alone does not justify losing the attacker. Forge
            // checks whether the defending AI would take a lethal block.
            if a.trample && !aggressive && profitable && !a.cant_block {
                continue;
            }
            // Aggression 3 (nonnegative race with multiple attackers)
            // is selected before the outnumbered, evasive-only branch.
            if !aggressive && !favorable_race && evasive_only && edges.len() > 1 {
                continue;
            }
            if group_only && !aggressive && !favorable_race && !a.cant_block && profitable {
                continue;
            }
            // AiAttackController's aggression levels three and four
            // allow an otherwise stalled attack when the only dangerous
            // blockers die to it. The certain-block profile setting applies
            // to surviving ordinary blockers, even those with zero power.
            let challenge = || {
                let harmful = |b: &Body| b.lifelink || b.infect || b.wither;
                if !(aggressive || favorable_race)
                    || profitable
                    || (memory.profile.settings().avoid_certain_block
                        && !harmful(a)
                        && !combat_hints::combat_effect(g, opt.creature)
                        && army.len() <= defenders.len())
                {
                    return false;
                }
                let mut danger = false;
                let mut power = 0i64;
                for (id, b) in &defenders {
                    if !edges.contains(id) {
                        continue;
                    }
                    let trade = exchange(a, &[b]);
                    // HasCombatEffect and HasBlockEffect blockers are as
                    // dangerous as lifelink and wither ones that survive.
                    if trade.killed
                        || ((harmful(b) || combat_hints::block_effect(g, *id)) && trade.cost == 0)
                    {
                        return false;
                    }
                    danger |= harmful(b);
                    power += i64::from(b.power);
                }
                danger && power < i64::from(a.life)
            };
            if !effective || !attrition && !safe && !challenge() {
                continue;
            }
        }
        let target = opt
            .valid_targets
            .iter()
            .find(|t| **t == AttackTarget::Player(foe))
            .or_else(|| {
                opt.valid_targets
                    .iter()
                    .find(|t| matches!(t, AttackTarget::Player(_)))
            })
            .or_else(|| opt.valid_targets.first());
        if let Some(target) = target {
            out.push(AttackerDeclaration {
                creature: opt.creature,
                target: target.clone(),
            })
        }
    }
    siege::assign(g, c, foe, assault, &defenders, &mut out);
    // The declaration order decides which attack taxes are paid.
    let committed = attack_rules::committed(g, c, memory);
    attack_rules::order(g, &mut out, &committed, (!assault).then_some(&freed[..]));
    if let Some(max) = max {
        attack_rules::truncate(g, &mut out, max);
    }
    attack_rules::reinforce(g, c, foe, &mut out, memory);
    attack_rules::pay(g, p, &mut out);
    out
}

// makeGangBlocks first looks for lethal first-strike damage. This pass
// precedes the trade rolls and may use more than three blockers.
pub(super) fn strike_group<'a>(
    a: &Body,
    min: usize,
    guards: impl Iterator<Item = (ObjectId, &'a Body)>,
) -> Vec<ObjectId> {
    if a.protected || a.first || a.double {
        return vec![];
    }
    let mut strikers: Vec<_> = guards.filter(|(_, b)| b.first || b.double).collect();
    if strikers.len() < 2.max(min) {
        return vec![];
    }
    strikers.sort_by_key(|(_, b)| std::cmp::Reverse(b.power));
    let mut ids = Vec::new();
    let mut total = 0;
    for (id, b) in strikers {
        total += b.power;
        ids.push(id);
        if ids.len() >= min && total >= a.life {
            return ids;
        }
    }
    vec![]
}

// AiBlockController.makeGangBlocks. Input is in ascending power order,
// after filtering out creatures the defender won't risk in a trade.
pub(super) fn gang_block(
    g: &GameState,
    a: &Body,
    min: usize,
    mut group: Vec<(ObjectId, &Body)>,
    danger: bool,
) -> Vec<ObjectId> {
    if group.len() < 2 || a.protected || min > 3 {
        return vec![];
    }
    let pos = group
        .iter()
        .enumerate()
        .min_by_key(|(_, (_, b))| std::cmp::Reverse(b.value))
        .unwrap()
        .0;
    let (id, leader) = group.remove(pos);
    if min == 1 && exchange(a, &[leader]).killed {
        return vec![];
    }
    let absorb = |b: &Body| if a.touch { 1 } else { b.life.max(1) };
    let survives = |x: &Body, y: &Body| absorb(x) + absorb(y) > a.power;
    let mut pair_kills = false;
    for &(other, b) in &group {
        if exchange(a, &[leader, b]).killed {
            pair_kills = true;
            if min <= 2 && (survives(leader, b) || leader.value + b.value - 50 <= a.value || danger)
            {
                return vec![other, id];
            }
        }
    }
    // Forge won't spend a third creature after rejecting a lethal pair.
    if pair_kills && min <= 2 {
        return vec![];
    }
    for &(second, b) in &group {
        for &(third, c) in &group {
            if second == third {
                continue;
            }
            // The reference charges the second creature's value twice.
            if (danger
                || leader.value + 2 * b.value - 50 <= a.value
                || survives(leader, b)
                    && (survives(leader, c) && survives(b, c)
                        || g.object(third)
                            .is_some_and(|o| o.kind == ironsmith::object::ObjectKind::Token)))
                && exchange(a, &[leader, b, c]).killed
            {
                return vec![second, id, third];
            }
        }
    }
    vec![]
}

// AiAttackController asks whether the opponent would actually make a
// killing group block, with no assumptions about cards in their hand.
pub(super) fn profitable_group(
    g: &GameState,
    defender: PlayerId,
    attacker: ObjectId,
    a: &Body,
    mut guards: Vec<(ObjectId, &Body)>,
    parity: bool,
    memory: &mut Memory,
) -> bool {
    if a.protected {
        return false;
    }
    guards.sort_by_key(|(_, b)| b.power);
    let player = &g.players[defender.index()];
    let margin = trade_margin(player, memory.profile_for(defender));
    let single = if a.menace {
        None
    } else {
        let best = guards
            .iter()
            .copied()
            .filter(|(_, b)| exchange(a, &[b]).killed)
            .min_by_key(|(_, b)| b.value);
        if guards.iter().any(|(_, b)| exchange(a, &[b]).cost == 0) {
            return guards.iter().any(|(_, b)| {
                let r = exchange(a, &[b]);
                r.cost == 0 && r.killed
            });
        }
        if best.is_some_and(|(_, b)| b.value + margin < a.value) {
            return true;
        }
        best
    };
    if !strike_group(a, if a.menace { 2 } else { 1 }, guards.iter().copied()).is_empty() {
        return true;
    }
    let bare_attacker = a.value - 5 * g.object(attacker).map_or(0, mana_value);
    let wants_trade = |id, b: &Body, m: &mut Memory| {
        let eligible = parity
            && b.power <= a.power
            && b.value - 5 * g.object(id).map_or(0, mana_value) <= bare_attacker + 1;
        if eligible {
            m.considers_trade(player, a, b)
        } else {
            m.percent_roll();
            false
        }
    };
    guards.retain(|(id, b)| {
        if (a.first || a.double) && !b.first && !b.double {
            return false;
        }
        wants_trade(*id, b, memory) || b.value + margin < a.value
    });
    !gang_block(g, a, if a.menace { 2 } else { 1 }, guards, false).is_empty()
        || single.is_some_and(|(id, b)| wants_trade(id, b, memory))
}

// AiBlockController.makeGoodBlocks accepts a sufficiently favorable
// exchange without entering the random gang and trade stages.
pub(super) fn trade_margin(player: &ironsmith::Player, profile: Profile) -> i32 {
    let margin = player.life.saturating_mul(2).saturating_sub(5);
    if profile.settings().aggro {
        margin.min(0)
    } else {
        margin
    }
}

pub(super) fn trade_chance(
    player: &ironsmith::Player,
    profile: Profile,
    attacker: &Body,
    blocker: &Body,
) -> u64 {
    let (min, max) = profile.settings().trade_range;
    let slope = (max - min) / player.starting_life.saturating_sub(5).max(1);
    let base =
        (max - player.life.saturating_sub(5).max(5).saturating_mul(slope)).clamp(min, max) as u64;
    if attacker.can_embalm && !blocker.can_embalm {
        base.saturating_sub(profile.settings().embalm_penalty)
    } else {
        base
    }
}

// AiBlockController.orderBlockers and ComputerUtilCombat.distributeAIDamage.
// Spend lethal damage in descending creature value order before spending
// any on opponents we can't kill.
pub(crate) fn combat_distribution(
    g: &GameState,
    c: &DistributeContext,
) -> Option<Vec<(Target, u32)>> {
    let source = c.source?;
    let touch = g.object_has_static_ability_id(source, Key::Deathtouch);
    let mut blockers = vec![];
    let mut excess = None;
    for entry in &c.targets {
        if let Target::Object(id) = entry.target
            && g.calculated_card_types(id).contains(&CardType::Creature)
        {
            let b = body(g, id);
            let needed = if touch { 1 } else { b.life.max(1) as u32 };
            blockers.push((entry.target, b.value, needed, b.protected || b.shield));
        } else {
            excess = Some(entry.target);
        }
    }
    blockers.sort_by_key(|b| std::cmp::Reverse(b.1));
    let mut left = c.total;
    let mut out = vec![];
    let mut skip = vec![];
    for (target, _, needed, protected) in blockers {
        if needed > left || protected {
            skip.push((target, needed));
            continue;
        }
        out.push((target, needed));
        left -= needed;
    }
    for (target, needed) in skip {
        if left == 0 {
            break;
        }
        out.push((target, left.min(needed)));
        left = left.saturating_sub(needed);
    }
    if left > 0 {
        if let Some(target) = excess {
            out.push((target, left));
        } else {
            out.last_mut()?.1 += left;
        }
    }
    Some(out)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum BlockPass {
    Good,
    FirstStrike,
    Gang,
    Assess,
    Trade,
    Chump,
    Trample,
    Retry,
    EmergencyTrades,
    Safe,
}

// AiBlockController.assignBlockers uses the same passes in forecasts
// and live combat. A retry starts with a fresh declaration.
pub(super) const BLOCK_PASSES: &[&[BlockPass]] = {
    use BlockPass::*;
    &[
        &[
            Good,
            FirstStrike,
            Gang,
            Assess,
            Trade,
            Chump,
            Trample,
            Retry,
        ],
        &[Trade, Good, Chump, Trample, FirstStrike, Gang],
        &[Chump, EmergencyTrades, Trample, Safe, FirstStrike, Gang],
    ]
};

// Combat.getDefenders includes every possible defender, even one
// without attackers. sortPotentialAttackers checks danger if there
// is more than one, including during a hypothetical counterattack.
pub(super) fn multiple_defenders(g: &GameState, p: PlayerId) -> bool {
    opponents(g, p).nth(1).is_some()
        || g.battlefield.iter().any(|&id| {
            !g.is_phased_out(id)
                && (g
                    .battle_protector(id)
                    .is_some_and(|q| g.are_opponents(p, q))
                    || (g
                        .current_controller(id)
                        .is_some_and(|q| g.are_opponents(p, q))
                        && g.calculated_card_types(id)
                            .contains(&CardType::Planeswalker)))
        })
}

pub(crate) fn blockers(
    g: &GameState,
    c: &BlockersContext,
    memory: &mut Memory,
) -> Vec<BlockerDeclaration> {
    assign(g, c, memory, false)
}

// ComputerUtilCard.canBeBlockedProfitably creates a hypothetical
// Combat with the defending AI as its attacking player. lifeInDanger
// returns early in that case, and checkingOther hides its hand.
pub(super) fn assign(
    g: &GameState,
    c: &BlockersContext,
    memory: &mut Memory,
    checking_other: bool,
) -> Vec<BlockerDeclaration> {
    let mut pool = BTreeMap::new();
    let mut damage = [0; 2];
    let aimed_at_player = |id| {
        g.combat
            .as_ref()
            .and_then(|combat| combat.attackers.iter().find(|a| a.creature == id))
            .is_none_or(|a| matches!(a.target,AttackTarget::Player(p) if p==c.player))
    };
    let walker_target = |id| {
        g.combat
            .as_ref()?
            .attackers
            .iter()
            .find_map(|a| match a.target {
                AttackTarget::Planeswalker(walker) if a.creature == id => Some(walker),
                _ => None,
            })
    };
    let mut attackers = vec![];
    for o in &c.blocker_options {
        let mut a = fighting_body(g, o.attacker, true);
        if aimed_at_player(o.attacker) {
            // Per-source damage floors and halved single poison.
            a.traits.unblocked_cut = combat_predict::unblocked_cut(g, c.player, o.attacker, &a);
            damage[usize::from(a.infect)] += a.damage() - a.traits.unblocked_cut;
        }
        attackers.push((o, a));
        for &(id, _) in &o.valid_blockers {
            pool.entry(id)
                .or_insert_with(|| fighting_body(g, id, false));
        }
    }
    if pool.is_empty() {
        return vec![];
    }
    // When multiple defenders are present sortPotentialAttackers checks
    // danger before deciding whether player damage takes precedence.
    let attacking = attackers
        .first()
        .and_then(|(o, _)| g.current_controller(o.attacker))
        .unwrap_or(g.turn.active_player);
    let multiple = multiple_defenders(g, attacking);
    let defend_player = multiple
        && g.players[c.player.index()].life.saturating_sub(damage[0])
            < memory
                .danger_threshold()
                .min(g.players[c.player.index()].life);
    // AiBlockController.sortPotentialAttackers sorts by evaluation, then
    // stably by combat power. makeGangBlocks can return as soon as it
    // sees a threat with too few defenders, so this order matters even
    // for an attacker that can't be blocked.
    attackers.sort_by_key(|(o, a)| {
        (
            multiple && aimed_at_player(o.attacker) != defend_player,
            std::cmp::Reverse(a.power),
            std::cmp::Reverse(if multiple { 0 } else { a.value }),
        )
    });
    let mut used = BTreeSet::new();
    let mut blocked = BTreeSet::new();
    let mut out: Vec<BlockerDeclaration> = vec![];
    // AiBlockController's Default profile permits a trade when at parity
    // or one creature behind with a replacement in hand.
    let player = &g.players[c.player.index()];
    let defending_profile = memory.profile_for(c.player);
    let settings = defending_profile.settings();
    let mut parity = i32::from(
        !checking_other
            && settings.trade_with_replacement
            && player
                .hand
                .iter()
                .any(|&id| g.object(id).is_some_and(|o| o.is_creature())),
    );
    for &id in &g.battlefield {
        if let Some(o) = g.object(id)
            && g.calculated_card_types(id).contains(&CardType::Creature)
        {
            // wouldLikeToRandomlyTrade compares against the attacking
            // player alone. Other players have separate combats.
            if g.controller_of(o) == c.player {
                parity += 1;
            } else if g.controller_of(o) == attacking {
                parity -= 1;
            }
        }
    }
    let margin = combat::trade_margin(player, defending_profile);
    // AiBlockController.assignBlockers retries the whole declaration if
    // initial profitable blocks still leave us in danger. On the second
    // attempt trade first. If that still loses, prevent damage first.
    let incoming = damage;
    use BlockPass::*;
    let mut risk = false;
    // lifeInDanger excepts Worship and Elderscale Wurm life floors.
    let threatened = |m: &mut Memory, hits: [i32; 2]| {
        !checking_other
            && g.can_lose_game(c.player)
            && !combat_predict::life_floor_holds(g, c.player)
            && (g.can_get_poison_counters(c.player)
                && hits[1] > 0
                && hits[1] > danger(g, c.player, true).saturating_sub(3)
                || g.can_lose_life(c.player)
                    && player.life.saturating_sub(hits[0]) < m.danger_threshold().min(player.life))
    };
    let bare_value = |id, b: &Body| b.value - 5 * g.object(id).map_or(0, mana_value);
    // Trade preferences and gang eligibility use the current face,
    // even when canDestroyAttacker assumes it could transform.
    let faces: std::collections::HashMap<_, _> = attackers
        .iter()
        .map(|(o, _)| o.attacker)
        .chain(pool.keys().copied())
        .filter(|&id| g.object(id).is_some_and(|o| o.other_face.is_some()))
        .map(|id| (id, body(g, id)))
        .collect();
    let wants_trade = |m: &mut Memory, id, attacker, a: &Body| {
        let a = faces.get(&attacker).unwrap_or(a);
        let b = faces.get(&id).unwrap_or(&pool[&id]);
        let down = bare_value(id, b) > bare_value(attacker, a) + 1;
        let walker = m.percent_roll()
            < if down {
                settings.trade_down_for_walker
            } else {
                settings.save_walker
            }
            && walker_target(attacker).is_some();
        (!down || walker)
            && b.power <= a.power
            && parity >= 0
            && (m.percent_roll() < trade_chance(player, defending_profile, a, b) || walker)
    };
    let by_power = |o: &ironsmith::decisions::context::BlockerOptionContext,
                    used: &BTreeSet<ObjectId>| by_power_in(&pool, o, used);
    for (attempt, stages) in BLOCK_PASSES.iter().enumerate() {
        damage = incoming;
        used.clear();
        blocked.clear();
        out.clear();
        let mut provisional = BTreeSet::new();
        let mut chumped = BTreeSet::new();
        let mut gang_complete = true;
        for &stage in *stages {
            match stage {
                Assess => {
                    if gang_complete {
                        blocked.append(&mut provisional);
                    }
                    risk = threatened(memory, damage);
                    continue;
                }
                Trample | Retry => {
                    risk = risk && threatened(memory, damage);
                    if stage == Trample && risk {
                        // reinforceBlockersAgainstTrample: add chump blockers
                        // to blocked tramplers while each still absorbs damage.
                        for (o, a) in &attackers {
                            let current: Vec<_> = out
                                .iter()
                                .filter(|b| b.blocking == o.attacker)
                                .map(|b| b.blocker)
                                .collect();
                            let min = o.min_blockers.max(if a.menace { 2 } else { 1 });
                            // rampagesOrNeedsManyToBlock and
                            // changesPTWhenBlocked(true) exclude the attacker.
                            if !a.trample
                                || min > current.len()
                                || a.traits.changes_pt_when_blocked
                                || g.object(o.attacker).is_some_and(|obj| {
                                    ironsmith::rules::combat::maximum_blockers(obj, g).is_some()
                                })
                            {
                                continue;
                            }
                            // ComputerUtilCombat.shieldDamage: the blocker's
                            // lethal damage, less flanking, plus bushido.
                            let shield = |id: ObjectId| {
                                combat_predict::Pair::new(g, o.attacker, Some(id)).shield_damage()
                            };
                            let mut absorbed: i32 = current.iter().map(|&id| shield(id)).sum();
                            for id in by_power(o, &used) {
                                if a.damage() <= absorbed
                                    || shield(id) <= 0
                                    || !threatened(memory, damage)
                                {
                                    continue;
                                }
                                let mut group: Vec<_> = out
                                    .iter()
                                    .filter(|b| b.blocking == o.attacker)
                                    .map(|b| &pool[&b.blocker])
                                    .collect();
                                let before = exchange(a, &group).relief;
                                group.push(&pool[&id]);
                                if aimed_at_player(o.attacker) {
                                    let i = usize::from(a.infect);
                                    damage[i] = damage[i]
                                        .saturating_sub(exchange(a, &group).relief - before);
                                }
                                absorbed += shield(id);
                                used.insert(id);
                                out.push(BlockerDeclaration {
                                    blocker: id,
                                    blocking: o.attacker,
                                });
                            }
                        }
                    }
                    continue;
                }
                Chump if !risk => continue,
                Safe if risk => continue,
                EmergencyTrades => {
                    risk = risk && threatened(memory, damage);
                    if !risk {
                        continue;
                    }
                }
                _ => (),
            }
            for (o, a) in &attackers {
                if blocked.contains(&o.attacker) {
                    continue;
                }
                if stage == Chump && !threatened(memory, damage) {
                    risk = false;
                    break;
                }
                let i = usize::from(a.infect);
                let mut eligible: Vec<_> = o
                    .valid_blockers
                    .iter()
                    .map(|v| v.0)
                    .filter(|id| !used.contains(id))
                    .collect();
                let min = o.min_blockers.max(if a.menace { 2 } else { 1 });
                if stage != Gang && eligible.len() < min {
                    continue;
                }
                // makeGoodBlocks, makeTradeBlocks and makeChumpBlocks skip
                // attackers that need more than one blocker.
                if min > 1 && !matches!(stage, Gang | FirstStrike) {
                    continue;
                }
                if matches!(stage, Gang | FirstStrike) {
                    let ids = if stage == FirstStrike {
                        strike_group(a, min, eligible.iter().map(|id| (*id, &pool[id])))
                    } else {
                        if a.protected || min > 3 {
                            continue;
                        }
                        eligible.sort_by_key(|id| pool[id].power);
                        let group: Vec<_> = eligible
                            .iter()
                            .copied()
                            .filter(|&id| {
                                let b = faces.get(&id).unwrap_or(&pool[&id]);
                                let a = faces.get(&o.attacker).unwrap_or(a);
                                if (a.first || a.double) && !b.first && !b.double {
                                    return false;
                                }
                                if attempt > 0 && risk {
                                    return true;
                                }
                                wants_trade(memory, id, o.attacker, a) || b.value + margin < a.value
                            })
                            .map(|id| (id, &pool[&id]))
                            .collect();
                        if group.len() < 2 {
                            // makeGangBlocks returns before updating attackersLeft.
                            // The blocks stay assigned, but subsequent passes
                            // can still reinforce an earlier group.
                            gang_complete = false;
                            break;
                        }
                        gang_block(g, a, min, group, attempt > 0 && risk)
                    };
                    if !ids.is_empty() {
                        if aimed_at_player(o.attacker) {
                            let bodies = ids.iter().map(|id| &pool[id]).collect::<Vec<_>>();
                            damage[i] = damage[i].saturating_sub(exchange(a, &bodies).relief);
                        }
                        for blocker in ids {
                            used.insert(blocker);
                            out.push(BlockerDeclaration {
                                blocker,
                                blocking: o.attacker,
                            });
                        }
                        if stage == Gang && attempt == 0 {
                            provisional.insert(o.attacker);
                        } else {
                            blocked.insert(o.attacker);
                        }
                    }
                    continue;
                }
                eligible.sort_by_key(|id| pool[id].value);
                if matches!(stage, Trade | EmergencyTrades) {
                    let Some(&id) = eligible.iter().find(|id| exchange(a, &[&pool[id]]).killed)
                    else {
                        continue;
                    };
                    if !(risk && threatened(memory, damage))
                        && !wants_trade(memory, id, o.attacker, a)
                    {
                        continue;
                    }
                    eligible = vec![id];
                }
                let mut best = None;
                let mut best_score = i64::MIN;
                let mut consider = |ids: &[ObjectId]| {
                    let group: Vec<_> = ids.iter().map(|id| &pool[id]).collect();
                    let r = exchange(a, &group);
                    let forced = ids.iter().any(|&id| g.must_block_attacker(id, o.attacker));
                    let natural = match stage {
                        Good | Safe if r.killed && r.cost == 0 => Some(3),
                        Good | Safe if r.cost == 0 && r.saved > 0 => Some(2),
                        Good | Safe if r.killed && a.value - r.cost > margin => Some(1),
                        Trade | EmergencyTrades => Some(1),
                        Chump if aimed_at_player(o.attacker) && r.saved > 0 => Some(1),
                        _ => None,
                    };
                    let quality = match (forced, natural) {
                        (true, _) => 4,
                        (false, Some(q)) => q,
                        (false, None) => return,
                    };
                    // Each pass spends the lowest-valued suitable blocker.
                    let score = i64::from(quality) * 1_000_000_000
                        - group.iter().map(|b| i64::from(b.value)).sum::<i64>();
                    if score > best_score {
                        best_score = score;
                        // A block made only because of the requirement
                        // stands in for makeRequiredBlocks.
                        best = Some((ids.to_vec(), r.relief, natural.is_none()));
                    }
                };
                for id in &eligible {
                    consider(&[*id])
                }
                if let Some((ids, saved, required)) = best {
                    if aimed_at_player(o.attacker) && !provisional.contains(&o.attacker) {
                        damage[i] = damage[i].saturating_sub(saved);
                    }
                    for blocker in ids {
                        out.push(BlockerDeclaration {
                            blocker,
                            blocking: o.attacker,
                        });
                        if !required || !keeps_blocking(g, &out, blocker) {
                            used.insert(blocker);
                        }
                    }
                    blocked.insert(o.attacker);
                }
            }
            if stage == Chump && risk {
                risk = threatened(memory, damage);
                // makeMultiChumpBlocks: the weakest blockers that satisfy
                // the minimum, whether or not they kill the attacker.
                for (o, a) in &attackers {
                    let min = o.min_blockers.max(if a.menace { 2 } else { 1 });
                    if !risk || min <= 1 || blocked.contains(&o.attacker) {
                        continue;
                    }
                    let free = by_power(o, &used);
                    if free.len() < min {
                        continue;
                    }
                    if aimed_at_player(o.attacker) {
                        let group: Vec<_> = free[..min].iter().map(|id| &pool[id]).collect();
                        let i = usize::from(a.infect);
                        damage[i] = damage[i].saturating_sub(exchange(a, &group).relief);
                    }
                    for &blocker in &free[..min] {
                        used.insert(blocker);
                        out.push(BlockerDeclaration {
                            blocker,
                            blocking: o.attacker,
                        });
                    }
                    blocked.insert(o.attacker);
                    chumped.insert(o.attacker);
                }
            }
        }
        blocked.append(&mut provisional);
        // reinforceBlockersToKill can turn an emergency chump block
        // into a kill even after an equal-cost gang block was rejected.
        for (o, a) in &attackers {
            // Multiple chump blocks don't enter blockedButUnkilled.
            if !blocked.contains(&o.attacker) || a.protected || chumped.contains(&o.attacker) {
                continue;
            }
            let mut group = out
                .iter()
                .filter(|b| b.blocking == o.attacker)
                .map(|b| &pool[&b.blocker])
                .collect::<Vec<_>>();
            if exchange(a, &group).killed {
                continue;
            }
            let mut free: Vec<_> = o
                .valid_blockers
                .iter()
                .map(|pair| pair.0)
                .filter(|id| !used.contains(id))
                .collect();
            free.sort_by_key(|id| (exchange(a, &[&pool[id]]).cost > 0, pool[id].power));
            for id in free {
                let b = &pool[&id];
                let safe = exchange(a, &[b]).cost == 0;
                if b.damage() <= 0
                    || !safe
                        && (b.value + margin >= a.value
                            || (a.first || a.double) && !(b.first || b.double))
                {
                    continue;
                }
                let before = exchange(a, &group);
                group.push(b);
                let after = exchange(a, &group);
                if !safe && !after.killed {
                    group.pop();
                    continue;
                }
                if aimed_at_player(o.attacker) {
                    let i = usize::from(a.infect);
                    damage[i] = damage[i].saturating_sub(after.relief - before.relief);
                }
                out.push(BlockerDeclaration {
                    blocker: id,
                    blocking: o.attacker,
                });
                used.insert(id);
                if after.killed {
                    break;
                }
            }
        }
        // removeUnpayableBlocks follows the first declaration only.
        if attempt == 0 && remove_unpayable(g, c.player, &mut out) {
            used = out.iter().map(|b| b.blocker).collect();
            blocked.retain(|id| out.iter().any(|b| b.blocking == *id));
            damage = incoming;
            for (o, a) in &attackers {
                let group: Vec<_> = out
                    .iter()
                    .filter(|b| b.blocking == o.attacker)
                    .map(|b| &pool[&b.blocker])
                    .collect();
                if aimed_at_player(o.attacker) && !group.is_empty() {
                    let i = usize::from(a.infect);
                    damage[i] = damage[i].saturating_sub(exchange(a, &group).relief);
                }
            }
            risk = threatened(memory, damage);
        }
        let lethal =
            damage[0] >= danger(g, c.player, false) || damage[1] >= danger(g, c.player, true);
        if !risk || (attempt > 0 && !lethal) {
            break;
        }
    }
    // makeRequiredBlocks: every remaining blocker under a requirement
    // to block an attacker (lure) blocks it. A blocker that blocks each
    // combat if able (StaticAbilityMustBlock.blocksEachCombatIfAble)
    // blocks the first attacker, in attackers order, that it can block.
    let blocks_each_combat = |id: ObjectId| {
        g.object_has_static_ability_id(id, Key::MustBlock)
            || g.effect_store
                .cant_effects
                .must_block
                .get(&id)
                .is_some_and(|&n| n > 0)
    };
    // A blocker told to block specific creatures (Card.getMustBlockCards,
    // a resolved "target creature blocks ... if able") stays available
    // while it blocked fewer than it must and can block more
    // (CombatUtil.canBlockMoreCreatures); a lure attacker's requirement
    // and blocksEachCombatIfAble use it up after its first block.
    //
    // The gate is CombatUtil.mustBlockAnAttacker, a check over all of the
    // blocker's requirements, not over the current attacker: the blocker
    // has some requirement among the attackers it can block (lures, and
    // its must-block cards that attack) and blocks none of them
    // (Collections.disjoint). A requirement on an attacker that needs
    // more blockers counts only when the defender's other creatures that
    // can block it reach that minimum on their own. While it holds,
    // CombatUtil.canBlock(attacker, blocker, combat) forbids blocking an
    // attacker that is neither a lure nor one of the blocker's must-block
    // cards, so the blocker goes to its own requirement, not to the first
    // attacker in attackers order.
    let must_block_an_attacker = |id: ObjectId, out: &[BlockerDeclaration]| {
        let Some(all) = g.required_attackers_for_blocker(id) else {
            return false;
        };
        let requirements: Vec<ObjectId> = attackers
            .iter()
            .filter(|(o, a)| {
                let min = o.min_blockers.max(if a.menace { 2 } else { 1 });
                all.contains(&o.attacker)
                    && o.valid_blockers.iter().any(|&(b, _)| b == id)
                    && (min <= 1 || o.valid_blockers.len() > min)
            })
            .map(|(o, _)| o.attacker)
            .collect();
        !requirements.is_empty()
            && !out
                .iter()
                .any(|b| b.blocker == id && requirements.contains(&b.blocking))
    };
    for (o, _) in &attackers {
        for &(id, _) in &o.valid_blockers {
            let blocking = || out.iter().filter(|b| b.blocker == id);
            let required = || {
                g.required_attackers_for_blocker(id)
                    .is_some_and(|all| all.contains(&o.attacker))
            };
            let must = must_block_an_attacker(id, &out);
            if !used.contains(&id)
                && ((must && required()) || (!must && blocks_each_combat(id)))
                && !blocking().any(|b| b.blocking == o.attacker)
                && blocking().count() < block_capacity(g, id)
            {
                out.push(BlockerDeclaration {
                    blocker: id,
                    blocking: o.attacker,
                });
                if !keeps_blocking(g, &out, id) {
                    used.insert(id);
                }
            }
        }
    }
    // AiBlockController.makeChumpBlocksToSavePW runs after ordinary
    // blocks. Withdraw sacrificial blocks if the walker would still die.
    if !risk {
        let mut damage_to = BTreeMap::new();
        for (o, a) in &attackers {
            if let Some(id) = walker_target(o.attacker)
                && !blocked.contains(&o.attacker)
            {
                *damage_to.entry(id).or_insert(0i32) += a.power;
            }
        }
        let loyalty = |id| g.counter_count(id, ironsmith::object::CounterType::Loyalty) as i32;
        let mut proposed = vec![];
        for (o, a) in &attackers {
            if a.trample || a.menace || o.min_blockers > 1 || blocked.contains(&o.attacker) {
                continue;
            }
            let Some(walker) = walker_target(o.attacker) else {
                continue;
            };
            if settings.walker_only_lethal && damage_to[&walker] < loyalty(walker) {
                continue;
            }
            let blocker = o
                .valid_blockers
                .iter()
                .map(|&(id, _)| id)
                .filter(|id| !used.contains(id))
                .filter(|&id| {
                    let token = g
                        .object(id)
                        .is_some_and(|o| o.kind == ironsmith::object::ObjectKind::Token);
                    pool[&id].value
                        <= if token {
                            135
                        } else {
                            settings.walker_chump_limit
                        }
                })
                .min_by_key(|id| pool[id].power);
            if let Some(blocker) = blocker {
                used.insert(blocker);
                proposed.push((
                    walker,
                    a.power,
                    BlockerDeclaration {
                        blocker,
                        blocking: o.attacker,
                    },
                ));
            }
        }
        for (id, power, _) in &proposed {
            if let Some(n) = damage_to.get_mut(id) {
                *n -= power;
            }
        }
        for (id, _, block) in proposed {
            if damage_to[&id] < loyalty(id) {
                out.push(block);
            } else {
                used.remove(&block.blocker);
            }
        }
    }
    // makeGangNonLethalBlocks: two blockers neither of which dies to a
    // menace attacker. The pass ends at the first attacker without two.
    for (o, a) in &attackers {
        if o.min_blockers.max(if a.menace { 2 } else { 1 }) != 2
            || out.iter().any(|b| b.blocking == o.attacker)
        {
            continue;
        }
        let toughness = |id: &ObjectId| pool[id].life + g.damage_on(*id).min(10000) as i32;
        let usable: Vec<_> = by_power(o, &used)
            .into_iter()
            .filter(|id| toughness(id) > a.power)
            .collect();
        if usable.len() < 2 {
            break;
        }
        let leader = *usable
            .iter()
            .min_by_key(|id| pool[id].value)
            .expect("two usable blockers");
        let absorbed = triggers::enough_to_kill(&pool[&leader], a.power, a);
        let partner = usable.iter().copied().find(|&id| {
            id != leader
                && absorbed > a.power
                && triggers::enough_to_kill(&pool[&id], a.power, a) > a.power
        });
        if let Some(partner) = partner {
            for blocker in [partner, leader] {
                used.insert(blocker);
                out.push(BlockerDeclaration {
                    blocker,
                    blocking: o.attacker,
                });
            }
        }
    }
    // The final validity check drops groups below an attacker's minimum.
    for (o, a) in &attackers {
        let min = o.min_blockers.max(if a.menace { 2 } else { 1 });
        let n = out.iter().filter(|b| b.blocking == o.attacker).count();
        if n > 0 && n < min {
            out.retain(|b| b.blocking != o.attacker);
        }
    }
    out
}

fn static_abilities(
    g: &GameState,
    id: ObjectId,
) -> Vec<ironsmith::static_abilities::StaticAbility> {
    g.current_abilities(id)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|a| match a.kind {
            AbilityKind::Static(s) => Some(s),
            _ => None,
        })
        .collect()
}

// A lure: the creature's own compiled "all creatures able to block it
// do so" requirement, which Forge keeps on the attacker rather than in
// the blocker's must-block cards.
fn lures(g: &GameState, attacker: ObjectId) -> bool {
    static_abilities(g, attacker).iter().any(|s| {
        matches!(
            s.rule_restriction_parts(),
            Some((ironsmith::effect::Restriction::MustBlockSpecificAttacker { .. }, _, _))
        )
    })
}

// makeRequiredBlocks keeps a blocker in blockersLeft after a required
// block while it has must-block cards, blocked fewer creatures than it
// must, and can block more (CombatUtil.canBlockMoreCreatures).
fn keeps_blocking(g: &GameState, out: &[BlockerDeclaration], blocker: ObjectId) -> bool {
    let must = must_block_cards(g, blocker);
    let blocked = out.iter().filter(|b| b.blocker == blocker).count();
    must > 0 && blocked != must && blocked < block_capacity(g, blocker)
}

// Card.getMustBlockCards().size(): the creatures a blocker was told to
// block, attacking or not, other than lure requirements. Forge keys the
// must-block cards by timestamp, but getMustBlockCards copies their
// concatenation into a CardCollection, which is a set, so a creature
// named by two resolutions counts once.
fn must_block_cards(g: &GameState, blocker: ObjectId) -> usize {
    g.required_attackers_for_blocker(blocker)
        .map_or(0, |all| all.iter().filter(|&&a| !lures(g, a)).count())
}

// How many attackers a blocker can block (1 + Card.canBlockAdditional,
// or any number with Card.canBlockAny), from its compiled statics.
fn block_capacity(g: &GameState, blocker: ObjectId) -> usize {
    use ironsmith::static_abilities::StaticAbilityId;
    let statics = static_abilities(g, blocker);
    if statics
        .iter()
        .any(|s| s.id() == StaticAbilityId::CanBlockAnyNumber)
    {
        return usize::MAX;
    }
    statics
        .iter()
        .filter_map(|s| s.additional_blockable_attackers_for_source(g, blocker))
        .fold(1, usize::saturating_add)
}

// Unassigned legal blockers in blockersLeft order: power ascending,
// stable over the battlefield order.
fn by_power_in(
    pool: &BTreeMap<ObjectId, Body>,
    o: &ironsmith::decisions::context::BlockerOptionContext,
    used: &BTreeSet<ObjectId>,
) -> Vec<ObjectId> {
    let mut free: Vec<_> = o
        .valid_blockers
        .iter()
        .map(|v| v.0)
        .filter(|id| !used.contains(id))
        .collect();
    free.sort_by_key(|id| pool[id].power);
    free
}

// ComputerUtilMana.getAvailableManaEstimate with untapped sources only.
fn available_mana(g: &GameState, p: PlayerId) -> i32 {
    let (mut mana, mut paid, mut free) = (0, 0, false);
    for &id in &g.battlefield {
        let Some(o) = g.object(id) else { continue };
        if g.controller_of(o) != p
            || g.is_phased_out(id)
            || (!o.is_land() && !o.abilities.iter().any(|a| a.is_mana_ability()))
        {
            continue;
        }
        let src = production::Production::from(
            o,
            &cards::features(o),
            g.is_tapped(id) || (o.is_creature() && g.is_summoning_sick(id)),
        );
        mana += src.estimate;
        paid += src.paid;
        free |= src.free;
    }
    if !free && paid > 0 {
        mana -= paid;
    }
    mana + g.players[p.index()].mana_pool.total() as i32
}

// CombatUtil.getBlockCost: the mana value of every compiled block tax
// for this blocker and the first attacker it blocks.
fn block_tax(g: &GameState, blocker: ObjectId, attacker: ObjectId) -> i32 {
    let mut total = 0;
    for &source in &g.battlefield {
        let Some(controller) = g.current_controller(source) else {
            continue;
        };
        for ability in g.current_abilities(source).unwrap_or_default() {
            let AbilityKind::Static(s) = &ability.kind else {
                continue;
            };
            let Some(cost) = s.block_cost_for_declaration(g, source, controller, blocker, attacker)
            else {
                continue;
            };
            for part in cost.costs() {
                if let Some(m) = part.mana_cost_ref() {
                    total += m.mana_value().min(10000) as i32;
                } else if let Some(d) = part.dynamic_mana_cost_ref() {
                    total += d.base.mana_value().min(10000) as i32;
                }
            }
        }
    }
    total
}

// AiBlockController.removeUnpayableBlocks: keep the strongest blockers
// whose block taxes fit the mana available.
fn remove_unpayable(g: &GameState, p: PlayerId, out: &mut Vec<BlockerDeclaration>) -> bool {
    let free = available_mana(g, p);
    let mut blockers: Vec<ObjectId> = vec![];
    for b in out.iter() {
        if !blockers.contains(&b.blocker) {
            blockers.push(b.blocker);
        }
    }
    blockers.sort_by_key(|&id| std::cmp::Reverse(evaluate::combat_power(g, id)));
    let mut spent = 0;
    let mut dropped = BTreeSet::new();
    for id in blockers {
        let first = out.iter().find(|b| b.blocker == id).map(|b| b.blocking);
        let tax = first.map_or(0, |a| block_tax(g, id, a));
        if free < spent + tax {
            dropped.insert(id);
            continue;
        }
        spent += tax;
    }
    out.retain(|b| !dropped.contains(&b.blocker));
    !dropped.is_empty()
}

#[cfg(test)]
#[test]
fn single_block_predictions_match_forge_computer_util_combat() {
    let fixture = |keyword: &str, power: i32, life: i32| Body {
        power,
        life,
        value: 100,
        first: keyword == "1",
        double: keyword == "2",
        protected: keyword == "3",
        touch: keyword == "4",
        ..Default::default()
    };
    let mut count = 0;
    for line in include_str!("reference/default.txt")
        .lines()
        .filter(|s| s.starts_with("combat "))
    {
        let words: Vec<_> = line.split_whitespace().collect();
        let a = fixture(words[1], 3, 2);
        let n = words[3].parse().unwrap();
        let b = fixture(words[2], n, n);
        let v = exchange(&a, &[&b]);
        assert_eq!(
            (v.killed, v.cost > 0),
            (words[4] == "true", words[5] == "true"),
            "{line}"
        );
        count += 1;
    }
    assert_eq!(count, 125);
}

// AiAttackController.doAssault tests the strongest affordable burn
// spell targeting the defender even during hypothetical attacks.
pub(super) fn possible_noncombat_damage(
    g: &GameState,
    p: PlayerId,
    foe: PlayerId,
    memory: &mut Memory,
) -> i32 {
    use ironsmith_core::trigger_model::TriggerKind;
    let mut damage = 0i32;
    // ComputerUtil.possibleNonCombatDamage walks permanents first.
    // It keeps the largest payable hit, adding life loss from attack
    // triggers as it visits their sources.
    for &id in &g.battlefield {
        if g.current_controller(id) != Some(p) || g.is_phased_out(id) {
            continue;
        }
        let Some(abilities) = g.current_abilities(id) else {
            continue;
        };
        let mut loss = 0i32;
        for a in abilities.iter() {
            match &a.kind {
                AbilityKind::Activated(act)
                    if !a.is_mana_ability() && a.functions_in(&Zone::Battlefield) =>
                {
                    let Role::Burn(n) = Plan::from_program(&act.effects).primary else {
                        continue;
                    };
                    if n <= damage {
                        continue;
                    }
                    let reqs =
                        ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                            g,
                            &act.effects,
                            p,
                            Some(id),
                            None,
                        );
                    if reqs
                        .iter()
                        .any(|r| r.legal_targets.contains(&Target::Player(foe)))
                        && ordering::activation_cost(g, p, id, act, memory)
                    {
                        damage = n;
                    }
                }
                AbilityKind::Triggered(t)
                    if t.trigger
                        .compiled_model()
                        .is_some_and(|m| matches!(m.kind, TriggerKind::ThisAttacks)) =>
                {
                    loss = loss.saturating_add(Plan::from_program(&t.effects).attack_loss());
                }
                _ => (),
            }
        }
        if loss > 0
            && g.object(id)
                .is_some_and(|o| ironsmith::rules::combat::can_attack(o, g))
        {
            damage = damage.saturating_add(loss);
        }
    }
    for &id in &g.players[p.index()].hand {
        let Some(o) = g.object(id) else { continue };
        let (Some(program), Some(cost)) = (o.spell_effect.as_deref(), o.mana_cost.as_deref())
        else {
            continue;
        };
        if !(o.card_types.contains(&CardType::Sorcery) || o.card_types.contains(&CardType::Instant))
        {
            continue;
        }
        let Role::Burn(amount) = Plan::from_program(program).primary else {
            continue;
        };
        if amount <= damage {
            continue;
        }
        let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
            g,
            program,
            p,
            Some(id),
            None,
        );
        if reqs.iter().any(|r| {
            r.legal_targets
                .iter()
                .any(|t| matches!(*t,Target::Player(q) if q==foe))
        }) && ordering::payment(g, p, id, cost, memory).is_some()
            && o.optional_costs.is_empty()
        {
            damage = amount;
        }
    }
    damage
}

// ComputerUtilCard.prioritizeCreaturesWorthRemovingNow. Restrict the
// ordinary evaluation only if a small subset of the possible targets
// cannot be blocked on the next turn.
pub(super) fn urgent_removal(
    g: &GameState,
    p: PlayerId,
    role: Role,
    legal: &[Target],
    profile: Profile,
) -> Option<Vec<ObjectId>> {
    let (limit, only_danger) = profile.settings().priority_removal?;
    if !matches!(role, Role::Destroy | Role::Bounce | Role::Exile) {
        return None;
    }
    let mut targets = Vec::new();
    for t in legal {
        let Target::Object(id) = *t else { return None };
        let o = g.object(id)?;
        if !g.are_opponents(p, g.controller_of(o)) {
            continue;
        }
        if !g.battlefield.contains(&id)
            || !g.calculated_card_types(id).contains(&CardType::Creature)
        {
            return None;
        }
        if role == Role::Destroy && g.object_has_static_ability_id(id, Key::Indestructible) {
            continue;
        }
        targets.push(id);
    }
    if targets.len() < 2 {
        return None;
    }
    let defenders = g
        .battlefield
        .iter()
        .copied()
        .filter(|&id| {
            g.current_controller(id) == Some(p)
                && g.calculated_card_types(id).contains(&CardType::Creature)
        })
        .collect::<Vec<_>>();
    // CombatUtil.canBlock(..., nextTurn=true) ignores current tap state.
    let future = defenders.iter().any(|&id| g.is_tapped(id)).then(|| {
        let mut next = g.clone();
        for &id in &defenders {
            if g.is_tapped(id) {
                next.untap(id);
            }
        }
        next
    });
    let next = future.as_ref().unwrap_or(g);
    let count = targets.len();
    let life = g.players[p.index()].life;
    targets.retain(|&id| {
        (!only_danger || body(g, id).damage() >= life.saturating_sub(5))
            && !defenders.iter().any(|&b| legal_block(next, id, b))
    });
    (!targets.is_empty() && targets.len() <= limit && targets.len() < count).then_some(targets)
}

// SpecialCardAi.DesecrationDemon permits a sacrifice only when the
// creature could actually attack and the damage threatens lethal.
pub(super) fn sacrifice_to_tap(g: &GameState, p: PlayerId, id: ObjectId) -> bool {
    let Some(attacker) = g.object(id) else {
        return false;
    };
    let who = g.controller_of(attacker);
    g.turn.active_player == who
        && g.are_opponents(p, who)
        && ironsmith::rules::combat::can_attack(attacker, g)
        && g.players[p.index()].life <= g.calculated_power(id).unwrap_or_default()
        && !g.battlefield.iter().any(|&b| {
            g.current_controller(b) == Some(p)
                && !g.is_tapped(b)
                && (g.can_attack(b) || g.can_block(b))
                && (g.object_has_static_ability_id(b, Key::Flying)
                    || g.object_has_static_ability_id(b, Key::Reach))
        })
}
