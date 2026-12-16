// SPDX-License-Identifier: GPL-3.0-or-later
//! ComputerUtilCard.shouldPumpCard and the mana held by AiController.
use super::*;
use ironsmith::{
    costs::PaymentReason,
    mana_payment::{ManaPaymentRequest, plan_first_mana_payment},
};

pub(super) fn reserved(g: &GameState, m: &Memory, source: ObjectId) -> bool {
    // ComputerUtilMana releases held sources when it checks a payment
    // during the blockers window. If a trick was cast early instead, no
    // such check may occur and the hold survives into the second main.
    !matches!(g.turn.step, Some(Step::DeclareBlockers | Step::Cleanup))
        && m.trick_mana.contains(&source)
}

pub(super) fn sources(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    m: &mut Memory,
) -> Option<Vec<ObjectId>> {
    let o = g.object(id)?;
    let cost = o.mana_cost.as_deref().filter(|_| o.zone == Zone::Hand)?;
    let mut request = ManaPaymentRequest::new(p, id, PaymentReason::CastSpell, cost.clone())
        .with_spend_policy(g.mana_spend_policy_for_cast(p, Some(id)));
    request
        .preferences
        .excluded_sources
        .extend_from_slice(&m.trick_mana);
    let paid = plan_first_mana_payment(g, &request).ok()?;
    let mut sources = Vec::new();
    for step in &paid.mana_ability_steps {
        m.percent_roll();
        if !sources.contains(&step.source) {
            sources.push(step.source);
        }
    }
    Some(if sources.len() >= cost.mana_value() as usize {
        sources
    } else {
        Vec::new()
    })
}

// Only one attacker may be committed this way. If another trick is
// already held, don't cast a second one before blocks either.
pub(super) fn hold(m: &mut Memory, id: ObjectId, sources: Vec<ObjectId>) -> bool {
    if !m.trick_mana.is_empty() {
        return true;
    }
    for _ in &sources {
        m.percent_roll();
    }
    if sources.is_empty() {
        return false;
    }
    m.trick_mana = sources;
    if !m.attackers.contains(&id) {
        m.attackers.push(id);
    }
    true
}

fn through(
    g: &GameState,
    combat: &ironsmith::CombatState,
    id: ObjectId,
    unit: &evaluate::Body,
) -> i32 {
    if !combat.blocked_attackers.contains(&id) {
        return unit.damage();
    }
    if !unit.trample {
        return 0;
    }
    unit.damage()
        - combat
            .blockers
            .get(&id)
            .into_iter()
            .flatten()
            .map(|&b| body(g, b).life.max(0))
            .sum::<i32>()
}

pub(super) fn after_blocks(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    plan: &Plan,
    m: &mut Memory,
) -> bool {
    let Some(c) = &g.combat else { return false };
    let enemy = weakest(g, p);
    let before = combat::fighting_body(g, id, g.turn.active_player == p);
    let mut pumped = before.clone();
    let (power, toughness) = plan.boost.unwrap_or_default();
    pumped.power += if plan.doubles_power {
        before.power
    } else {
        power
    };
    pumped.life += toughness;
    if pumped.life <= 0 {
        return false;
    }
    pumped.first |= plan.grant == Some(Key::FirstStrike);
    pumped.double |= plan.grant == Some(Key::DoubleStrike);
    pumped.touch |= plan.grant == Some(Key::Deathtouch);
    pumped.trample |= plan.grant == Some(Key::Trample);
    pumped.protected |= plan.grant == Some(Key::Indestructible);
    let mut chance = 0.0;
    let attacking = c.attackers.iter().any(|a| a.creature == id);
    let mut blocking = false;
    if attacking {
        let blockers: Vec<_> = c
            .blockers
            .get(&id)
            .into_iter()
            .flatten()
            .map(|&b| combat::fighting_body(g, b, false))
            .collect();
        let group: Vec<_> = blockers.iter().collect();
        let old = combat::exchange(&before, &group);
        let new = combat::exchange(&pumped, &group);
        if old.killed && !new.killed && !plan.berserk || new.cost > old.cost {
            return true;
        }
        if enemy.life > 0 {
            // The unpumped comparison uses full unblocked power on a
            // trampler. Only the pumped estimate deducts lethal damage.
            let dmg = if c.blocked_attackers.contains(&id) && !before.trample {
                0
            } else if before.infect {
                0
            } else {
                before.damage()
            };
            let improved = through(g, c, id, &pumped);
            if improved > dmg {
                if improved >= enemy.life
                    || before.infect && i64::from(improved) >= i64::from(enemy.poison_counters)
                {
                    return true;
                }
                let mut total = 0;
                for attack in &c.attackers {
                    let a = attack.creature;
                    let unit = body(g, a);
                    if c.blocked_attackers.contains(&a) && !unit.trample {
                        continue;
                    }
                    total += if a == id {
                        improved
                    } else {
                        through(g, c, a, &unit)
                    };
                }
                if total >= enemy.life {
                    return true;
                }
            }
            chance += (improved - dmg) as f32 / enemy.life as f32;
        }
    } else {
        for (&attacker, group) in &c.blockers {
            if !group.contains(&id) {
                continue;
            }
            blocking = true;
            let a = combat::fighting_body(g, attacker, true);
            let others: Vec<_> = group
                .iter()
                .filter(|&&b| b != id)
                .map(|&b| combat::fighting_body(g, b, false))
                .collect();
            let test = |b: &evaluate::Body| {
                combat::exchange(
                    &a,
                    &std::iter::once(b).chain(others.iter()).collect::<Vec<_>>(),
                )
            };
            let old = test(&before);
            let new = test(&pumped);
            if new.killed && !old.killed || new.cost < old.cost {
                return true;
            }
        }
    }
    let player = &g.players[p.index()];
    if (attacking || blocking)
        && !before.lifelink
        && plan.grant == Some(Key::Lifelink)
        && g.can_gain_life(p)
        && player.life > 0
    {
        chance += pumped.power as f32 / player.life as f32;
    }
    consider(m, plan, chance)
}

pub(super) fn consider(m: &mut Memory, plan: &Plan, chance: f32) -> bool {
    if plan.berserk && m.profile == Profile::Cautious {
        return false;
    }
    // The hold probability is sampled even when the play cannot be held.
    m.percent_roll();
    m.fraction() < chance
}
