//! Public combat estimates for conventional two-player damage races.
//! The engine generates block edges and validates the final declarations.
use crate::{Agent, Seat, plans};
use ironsmith::{
    AttackTarget, AttackerInfo, CombatState, GameState, ObjectId, PlayerId,
    decision::{AttackerDeclaration as Attack, BlockerDeclaration as Block},
    decisions::context::{AttackersContext, BlockersContext, DecisionContext},
};
use ironsmith_core::StaticAbilityId as Key;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Default)]
struct Unit {
    power: i32,
    hp: i32,
    first: bool,
    double: bool,
    touch: bool,
    indestructible: bool,
    link: bool,
    trample: bool,
    vigilant: bool,
}
impl Unit {
    fn read(g: &GameState, id: ObjectId) -> Self {
        let has = |k| g.current_has_static_ability_id(id, k);
        Self {
            power: g.calculated_power(id).unwrap_or_default().clamp(0, 1000),
            hp: g
                .calculated_toughness(id)
                .unwrap_or_default()
                .clamp(0, 1000)
                .saturating_sub(g.damage_on(id).min(1000) as i32),
            first: has(Key::FirstStrike),
            double: has(Key::DoubleStrike),
            touch: has(Key::Deathtouch),
            indestructible: has(Key::Indestructible),
            link: has(Key::Lifelink),
            trample: has(Key::Trample),
            vigilant: has(Key::Vigilance),
        }
    }
    fn strikes(self, early: bool) -> bool {
        self.double || self.first == early
    }
    fn value(self) -> i32 {
        10 + self.power * 8
            + self.hp.max(0) * 3
            + if self.touch || self.link || self.double {
                9
            } else {
                0
            }
    }
}
#[derive(Default, Clone, Copy)]
struct Outcome {
    damage: i32,
    gain: i32,
    exchange: i32,
}
impl Outcome {
    fn plus(self, b: Self) -> Self {
        Self {
            damage: self.damage + b.damage,
            gain: self.gain + b.gain,
            exchange: self.exchange + b.exchange,
        }
    }
    // Scores from the attacking player's perspective. Life totals matter more
    // as the defender approaches lethal. Exchange values are in tenths of life.
    fn score(self, life: i32) -> i32 {
        if self.damage >= life {
            return 1_000_000 + self.exchange;
        }
        self.damage * (if life <= 7 { 17 } else { 8 }) + self.gain * 6 + self.exchange
    }
}
fn fight(attacker: Unit, guards: &[Unit]) -> Outcome {
    let mut out = Outcome::default();
    let mut hp = attacker.hp;
    let mut remaining: Vec<_> = guards.iter().map(|u| u.hp).collect();
    for early in [true, false] {
        let mut left = if attacker.strikes(early) {
            attacker.power
        } else {
            0
        };
        let mut hit = 0;
        let mut touched = false;
        for (b, t) in guards.iter().zip(&mut remaining) {
            if *t <= 0 && !b.indestructible {
                continue;
            }
            if b.strikes(early) {
                hp -= b.power;
                if b.link {
                    out.damage -= b.power
                }
                touched |= b.touch && b.power > 0;
            }
            let amount = left.min(if attacker.touch { 1 } else { (*t).max(0) });
            left -= amount;
            hit += amount;
            *t -= amount;
            if attacker.touch && amount > 0 {
                *t = 0
            }
            if *t <= 0 && !b.indestructible {
                out.exchange += b.value()
            }
        }
        if guards.is_empty() || attacker.trample {
            out.damage += left;
            hit += left;
        } else if hit > 0 {
            hit += left;
        }
        if attacker.link {
            out.gain += hit;
        }
        if (touched || hp <= 0) && !attacker.indestructible {
            out.exchange -= attacker.value();
            break;
        }
    }
    out
}
type Army = BTreeMap<ObjectId, Unit>;
fn army(g: &GameState) -> Army {
    g.battlefield
        .iter()
        .copied()
        .filter(|&id| !g.is_face_down(id) && g.object(id).is_some_and(|o| o.is_creature()))
        .map(|id| (id, Unit::read(g, id)))
        .collect()
}
fn exchange(units: &Army, id: ObjectId, ids: &[ObjectId], life: i32) -> Outcome {
    let bodies: Vec<_> = ids.iter().map(|b| units[b]).collect();
    let first = fight(units[&id], &bodies);
    if let [x, y] = bodies.as_slice() {
        let other = fight(units[&id], &[*y, *x]);
        if other.score(life) > first.score(life) {
            return other;
        }
    }
    first
}
fn solve(
    units: &Army,
    attacks: &[ObjectId],
    c: &BlockersContext,
    life: i32,
) -> Option<(i32, Vec<Block>)> {
    if attacks.len() > 9 || !attacks.iter().all(|i| units.contains_key(i)) {
        return None;
    }
    let mut beam = vec![(Outcome::default(), Vec::<Block>::new())];
    for &id in attacks {
        let mut edges = vec![vec![]];
        if let Some(o) = c.blocker_options.iter().find(|o| o.attacker == id) {
            if o.valid_blockers.len() > 10 || o.min_blockers > 2 {
                return None;
            }
            for (i, &(b, _)) in o.valid_blockers.iter().enumerate() {
                if !units.contains_key(&b) {
                    return None;
                }
                if o.min_blockers <= 1 {
                    edges.push(vec![b]);
                }
                for &(a, _) in &o.valid_blockers[..i] {
                    if a != b {
                        edges.push(vec![a, b]);
                    }
                }
            }
        }
        let mut next = vec![];
        for ids in edges {
            let result = exchange(units, id, &ids, life);
            for (prev, blocks) in &beam {
                if blocks.iter().any(|b| ids.contains(&b.blocker)) {
                    continue;
                }
                let mut updated = blocks.clone();
                updated.extend(ids.iter().map(|&blocker| Block {
                    blocker,
                    blocking: id,
                }));
                next.push((prev.plus(result), updated))
            }
        }
        next.sort_by_key(|(r, _)| r.score(life));
        next.truncate(16);
        beam = next;
    }
    beam.into_iter().next().map(|(r, b)| (r.score(life), b))
}
// Two plies of alpha-beta for a small, fixed public damage model. Alpha
// comes only from a completed attack line. No Monte Carlo value is a bound.
fn minimax_enabled(a: &Agent<'_>, p: PlayerId) -> bool {
    matches!(a.seats[p.index()],Seat::Network(m) if m.planner.as_ref().is_some_and(|n|n.version>=21))
}
fn replies(
    units: &Army,
    attacks: &[ObjectId],
    c: &BlockersContext,
    life: i32,
    alpha: i32,
) -> Option<(i32, Vec<Block>)> {
    let mut guards = BTreeMap::<ObjectId, Vec<ObjectId>>::new();
    for o in &c.blocker_options {
        for &(id, _) in &o.valid_blockers {
            if !units.contains_key(&id) {
                return None;
            }
            guards.entry(id).or_default().push(o.attacker);
        }
    }
    if guards.len() > 4 || attacks.len() > 4 || attacks.iter().any(|id| !units.contains_key(id)) {
        return None;
    }
    let combinations = guards.values().map(|v| v.len() + 1).product::<usize>();
    let mut beta = i32::MAX;
    let mut plan = vec![];
    for mut code in 0..combinations {
        let mut blocks = vec![];
        for (&id, legal) in &guards {
            let k = code % (legal.len() + 1);
            code /= legal.len() + 1;
            if k != 0 {
                blocks.push(Block {
                    blocker: id,
                    blocking: legal[k - 1],
                });
            }
        }
        let mut result = Outcome::default();
        let mut valid = true;
        for &id in attacks {
            let ids: Vec<_> = blocks
                .iter()
                .filter(|b| b.blocking == id)
                .map(|b| b.blocker)
                .collect();
            if !ids.is_empty()
                && c.blocker_options
                    .iter()
                    .any(|o| o.attacker == id && o.min_blockers > ids.len())
            {
                valid = false;
                break;
            }
            result = result.plus(exchange(units, id, &ids, life));
        }
        if valid && result.score(life) < beta {
            beta = result.score(life);
            plan = blocks;
            if beta <= alpha {
                break;
            }
        }
    }
    Some((beta, plan))
}

fn small_attacks(c: &AttackersContext, base: Vec<Attack>) -> Vec<Vec<Attack>> {
    let mut all = vec![base];
    for mask in 0..(1usize << c.attacker_options.len()) {
        let plan: Vec<_> = c
            .attacker_options
            .iter()
            .enumerate()
            .filter(|(i, o)| o.must_attack || mask & (1 << i) != 0)
            .filter_map(|(_, o)| {
                Some(Attack {
                    creature: o.creature,
                    target: o.valid_targets.first()?.clone(),
                })
            })
            .collect();
        if !all.contains(&plan) {
            all.push(plan);
        }
    }
    all
}

fn enabled(agent: &Agent<'_>, p: PlayerId, mask: u64) -> bool {
    matches!(agent.seats[p.index()],Seat::Network(m) if m.battle & mask !=0)
}

pub fn defend(
    agent: &mut Agent<'_>,
    g: &GameState,
    state: &CombatState,
    c: &BlockersContext,
    base: Vec<Block>,
) -> Vec<Block> {
    if !enabled(agent, c.player, 1)
        || !state
            .attackers
            .iter()
            .all(|a| a.target == AttackTarget::Player(c.player))
        || base.len() > 12
    {
        return base;
    }
    let units = army(g);
    let ids: Vec<_> = state.attackers.iter().map(|a| a.creature).collect();
    let life = g.players[c.player.index()].life;
    let exact = minimax_enabled(agent, c.player)
        .then(|| replies(&units, &ids, c, life, i32::MIN))
        .flatten();
    let Some((score, plan)) = exact.or_else(|| solve(&units, &ids, c, life)) else {
        return base;
    };
    if !base.iter().all(|b| units.contains_key(&b.blocker)) {
        return base;
    }
    let mut prior = Outcome::default();
    for &id in &ids {
        let guards: Vec<_> = base
            .iter()
            .filter(|b| b.blocking == id)
            .map(|b| b.blocker)
            .collect();
        prior = prior.plus(exchange(&units, id, &guards, life));
    }
    if score + 4 < prior.score(life) {
        *agent.events[c.player.index()].entry("defense").or_default() += 1;
        plan
    } else {
        base
    }
}

pub fn attack(
    agent: &mut Agent<'_>,
    g: &GameState,
    c: &AttackersContext,
    base: Vec<Attack>,
) -> Vec<Attack> {
    if !enabled(agent, c.player, 2) || c.attacker_options.len() > 9 || agent.prompts.strategy {
        return base;
    }
    let units = army(g);
    let defender = PlayerId::from_index((1 - c.player.index()) as u8);
    let life = g.players[defender.index()].life;
    let mut best = None;
    let small = minimax_enabled(agent, c.player) && c.attacker_options.len() <= 4;
    let candidates = if small {
        small_attacks(c, base.clone())
    } else {
        plans::attacks(c, base.clone())
    };
    for (index, plan) in candidates.into_iter().enumerate() {
        if !plan
            .iter()
            .all(|a| a.target == AttackTarget::Player(defender))
        {
            return base;
        }
        let mut state = CombatState::default();
        state.attackers = plan
            .iter()
            .map(|a| AttackerInfo {
                creature: a.creature,
                target: a.target.clone(),
            })
            .collect();
        let ctx = match ironsmith::get_declare_blockers_decision(g, &state, defender) {
            DecisionContext::Blockers(ctx) => ctx,
            _ => BlockersContext::new(defender, vec![]),
        };
        let ids: Vec<_> = plan.iter().map(|a| a.creature).collect();
        // Except for the first (incumbent) line all adjustments
        // below are non-positive, so this cutoff is conservative.
        let alpha = best.as_ref().map_or(i32::MIN, |(s, _)| *s);
        let exact = small
            .then(|| replies(&units, &ids, &ctx, life, alpha))
            .flatten();
        let Some((mut score, _)) = exact.or_else(|| solve(&units, &ids, &ctx, life)) else {
            return base;
        };
        if score < 500_000 {
            score -= ids.iter().filter(|id| !units[id].vigilant).count() as i32 * 3;
        }
        if index == 0 {
            score += 9;
        }
        if best.as_ref().is_none_or(|(s, _)| score > *s) {
            best = Some((score, plan))
        }
    }
    if let Some((_, plan)) = best
        && plan != base
    {
        *agent.events[c.player.index()].entry("offense").or_default() += 1;
        plan
    } else {
        base
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn body(power: i32, hp: i32) -> Unit {
        Unit {
            power,
            hp,
            ..Default::default()
        }
    }
    #[test]
    fn first_strike_and_double_strike_respect_blocked_status() {
        let blocker = body(5, 1);
        let attacker = Unit {
            double: true,
            link: true,
            ..body(4, 2)
        };
        let r = fight(attacker, &[blocker]);
        assert_eq!((r.damage, r.gain, r.exchange), (0, 4, blocker.value()));
        let r = fight(
            Unit {
                trample: true,
                ..attacker
            },
            &[blocker],
        );
        assert_eq!((r.damage, r.gain, r.exchange), (7, 8, blocker.value()));
        assert!(
            fight(
                body(3, 1),
                &[Unit {
                    first: true,
                    ..body(2, 2)
                }]
            )
            .exchange
                < 0
        );
    }
    #[test]
    fn touch_and_trample_across_two_blockers() {
        let r = fight(
            Unit {
                touch: true,
                trample: true,
                ..body(5, 4)
            },
            &[
                body(1, 5),
                Unit {
                    indestructible: true,
                    ..body(1, 8)
                },
            ],
        );
        assert_eq!(r.damage, 3);
        assert_eq!(r.exchange, body(1, 5).value());
    }
    #[test]
    fn save_the_only_blocker_for_lethal() {
        use ironsmith::decisions::context::BlockerOptionContext;
        let [small, big, b] = [1, 2, 3].map(ObjectId::from_raw);
        let ctx = BlockersContext::new(
            PlayerId::from_index(1),
            [small, big]
                .map(|attacker| BlockerOptionContext {
                    attacker,
                    attacker_name: String::new(),
                    valid_blockers: vec![(b, String::new())],
                    min_blockers: 1,
                })
                .to_vec(),
        );
        let units = Army::from([(small, body(1, 1)), (big, body(8, 8)), (b, body(2, 2))]);
        let (score, plan) = solve(&units, &[small, big], &ctx, 4).unwrap();
        let (full, optimal) = replies(&units, &[small, big], &ctx, 4, i32::MIN).unwrap();
        assert_eq!((full, &optimal), (score, &plan));
        for bound in [-10, 0, 10, 5000, 2_000_000] {
            let (pruned, _) = replies(&units, &[small, big], &ctx, 4, bound).unwrap();
            assert_eq!(pruned.max(bound), full.max(bound));
        }
        assert_eq!(plan.len(), 1);
        assert_eq!(plan[0].blocking, big);
    }
}
