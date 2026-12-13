//! Read-only attack estimates. The interactive variant models one trick per
//! player. Neither path advances the actual game or reads opposing cards.
use crate::{Agent, GameState, PlayerId, advanced, duel, joint, mechanics, plans, policy::Model};
use ironsmith::{
    AttackerInfo, CombatState, ObjectId,
    decision::{AttackerDeclaration as Attack, BlockerDeclaration as Block},
    decisions::context::DecisionContext,
};
use ironsmith_core::StaticAbilityId as Key;

fn predict(
    lists: &crate::interaction::Lists,
    g: &GameState,
    model: &Model,
    plan: &[Attack],
    tapping: &[ObjectId],
) -> Vec<Block> {
    if plan.is_empty() {
        return vec![];
    }
    let mut combat = CombatState::default();
    combat.attackers = plan
        .iter()
        .map(|a| AttackerInfo {
            creature: a.creature,
            target: a.target.clone(),
        })
        .collect();
    let defender = PlayerId::from_index(1 - g.turn.active_player.index() as u8);
    let DecisionContext::Blockers(ctx) =
        ironsmith::get_declare_blockers_decision(g, &combat, defender)
    else {
        return vec![];
    };
    let mut agent = Agent::predictor(model, lists);
    let base = agent
        .assign_blocks(g, &ctx, None, tapping.len())
        .into_iter()
        .map(|b| Block {
            blocker: b.blocker,
            blocking: b.blocking,
        })
        .collect();
    let mut options = plans::blocks(&ctx, base);
    let rows: Vec<_> = options
        .iter()
        .enumerate()
        .map(|(i, p)| joint::block(g, &ctx, p, i == 0))
        .collect();
    let best = joint::rank(model.plans.as_ref().unwrap(), &rows);
    mechanics::refine(
        g,
        &ctx,
        options.swap_remove(best),
        model.mechanics.as_ref().unwrap(),
        &mut Default::default(),
    )
}

pub fn estimate(
    lists: &crate::interaction::Lists,
    g: &GameState,
    model: &Model,
    plan: &[Attack],
) -> Vec<f32> {
    let tapping: Vec<_> = plan
        .iter()
        .map(|a| a.creature)
        .filter(|&id| !mechanics::has(g, id, Key::Vigilance))
        .collect();
    let blocks = predict(lists, g, model, plan, &tapping);
    project(g, plan, &blocks, &tapping)
}

// Estimate a single instant per seat after a predicted block declaration.
// No ID or card identity from the defending hand participates in this calculation.
#[derive(Copy, Clone, Debug)]
enum Response {
    Pass,
    Surge(ObjectId),
    Flare(ObjectId),
}

fn responses(
    g: &GameState,
    own: impl Iterator<Item = ObjectId>,
    enemy: impl Iterator<Item = ObjectId>,
    pump: bool,
    burn: bool,
) -> Vec<Response> {
    let mut actions = vec![Response::Pass];
    if pump {
        actions.extend(own.map(Response::Surge));
    }
    if burn {
        actions.extend(
            enemy
                .filter(|&id| {
                    !mechanics::has(g, id, Key::Indestructible)
                        && g.object(id).unwrap().toughness().unwrap_or_default()
                            - g.damage_on(id) as i32
                            <= 3
                })
                .map(Response::Flare),
        );
    }
    actions
}

#[derive(Default)]
struct Changes {
    pumps: Vec<ObjectId>,
    removed: Vec<ObjectId>,
}

fn changes(first: Response, second: Response) -> Changes {
    let mut result = Changes::default();
    for play in [first, second] {
        match play {
            Response::Pass => {}
            Response::Surge(id) => result.pumps.push(id),
            Response::Flare(id) => result.removed.push(id),
        }
    }
    // A responding Surge protects against Flare. In the reverse order,
    // Flare kills the creature before the pump resolves.
    if let (Response::Flare(a), Response::Surge(b)) = (first, second)
        && a == b
    {
        result.removed.clear();
    }
    result
}

pub fn interactive(
    lists: &crate::interaction::Lists,
    g: &GameState,
    model: &Model,
    plan: &[Attack],
    belief: &crate::interaction::Belief,
    net: &crate::policy::Dense,
    practice: bool,
) -> (Vec<f32>, f32, crate::reserve::Table) {
    let tapping: Vec<_> = plan
        .iter()
        .map(|a| a.creature)
        .filter(|&id| !mechanics::has(g, id, Key::Vigilance))
        .collect();
    let blocks = predict(lists, g, model, plan, &tapping);
    let baseline = project(g, plan, &blocks, &tapping);
    let attackers = || plan.iter().map(|a| a.creature);
    let guards = || blocks.iter().map(|b| b.blocker);
    let mine = responses(
        g,
        attackers(),
        guards(),
        practice || belief.pump,
        practice || belief.burn,
    );
    let theirs = responses(
        g,
        guards(),
        attackers(),
        practice || belief.probabilities[1] + belief.probabilities[3] > 0.,
        practice || belief.probabilities[2] + belief.probabilities[3] > 0.,
    );
    let mut table = crate::reserve::Table { variants: vec![] };
    // Commit to one action before marginalizing over possible hands.
    // Only the defender may select its reply conditional on its own cards.
    for &play in &mine {
        let mut worst = [f32::INFINITY; 4];
        for &reply in &theirs {
            let mut row = if matches!((play, reply), (Response::Pass, Response::Pass)) {
                baseline.clone()
            } else {
                modified(g, plan, &blocks, &tapping, changes(play, reply))
            };
            if !matches!(play, Response::Pass) {
                row[1] -= 1. / 7.;
            }
            if !matches!(reply, Response::Pass) {
                row[11] -= 1. / 7.;
            }
            let score = if row[advanced::BOARD] > 0. {
                1.
            } else {
                1. / (1. + (-net.score(&row[..advanced::BOARD])).exp())
            };
            let required = match reply {
                Response::Pass => 0,
                Response::Surge(_) => 1,
                Response::Flare(_) => 2,
            };
            for (mask, v) in worst.iter_mut().enumerate() {
                if mask & required == required {
                    *v = v.min(score);
                }
            }
        }
        let mask = match play {
            Response::Pass => 0,
            Response::Surge(_) => 1,
            Response::Flare(_) => 2,
        };
        table.variants.push((mask, worst));
    }
    let best = table
        .choice(
            belief.pump as usize + 2 * belief.burn as usize,
            belief.probabilities,
        )
        .0;
    (baseline, best, table)
}

fn project(g: &GameState, plan: &[Attack], blocks: &[Block], tapping: &[ObjectId]) -> Vec<f32> {
    modified(g, plan, blocks, tapping, Changes::default())
}

fn modified(
    g: &GameState,
    plan: &[Attack],
    blocks: &[Block],
    tapping: &[ObjectId],
    changes: Changes,
) -> Vec<f32> {
    let bonus = |id| if changes.pumps.contains(&id) { 3 } else { 0 };
    let has = |id, key| mechanics::has(g, id, key);
    let power = |id| g.object(id).unwrap().power().unwrap_or_default().max(0) + bonus(id);
    let hp = |id| {
        g.object(id).unwrap().toughness().unwrap_or_default() - g.damage_on(id) as i32 + bonus(id)
    };
    let mut dead = changes.removed;
    let mut life = [0; 2];
    for a in plan {
        let id = a.creature;
        if dead.contains(&id) {
            continue;
        }
        let mut guards: Vec<_> = blocks
            .iter()
            .filter(|b| b.blocking == id)
            .map(|b| (b.blocker, hp(b.blocker)))
            .collect();
        let blocked = !guards.is_empty();
        guards.retain(|(id, _)| !dead.contains(id));
        let mut health = hp(id);
        for early in [true, false] {
            let strikes = |x| has(x, Key::DoubleStrike) || has(x, Key::FirstStrike) == early;
            let mut left = if strikes(id) { power(id) } else { 0 };
            // Both sides deal damage before casualties leave this step.
            for (b, t) in &mut guards {
                if strikes(*b) {
                    let p = power(*b);
                    if has(*b, Key::Lifelink) {
                        life[1] += p;
                    }
                    health -= p;
                    if p > 0 && has(*b, Key::Deathtouch) {
                        health = 0;
                    }
                }
                let lethal = if has(id, Key::Deathtouch) {
                    1
                } else {
                    (*t).max(0)
                };
                let hit = left.min(lethal);
                left -= hit;
                *t -= hit;
                if hit > 0 && has(id, Key::Deathtouch) {
                    *t = 0;
                }
                if has(id, Key::Lifelink) {
                    life[0] += hit;
                }
            }
            if !blocked || has(id, Key::Trample) {
                life[1] -= left;
                if has(id, Key::Lifelink) {
                    life[0] += left;
                }
            } else if !guards.is_empty() && has(id, Key::Lifelink) {
                life[0] += left;
            }
            guards.retain(|&(b, t)| {
                if t > 0 || has(b, Key::Indestructible) {
                    true
                } else {
                    dead.push(b);
                    false
                }
            });
            if health <= 0 && !has(id, Key::Indestructible) {
                dead.push(id);
                break;
            }
        }
    }
    let mut x = duel::projected_features(g, &dead, tapping).to_vec();
    for side in 0..2 {
        x[10 * side] += life[side] as f32 / 20.;
    }
    advanced::append_keywords(g, &mut x, &dead);
    x.push((x[10] < 0.025) as u8 as f32);
    x
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Zone, curriculum::creature};

    #[test]
    fn projected_damage_uses_strike_steps_and_retains_blocked_status() {
        for (trample, damage) in [(false, 0.), (true, 4.)] {
            let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
            let [a, b] = [0, 1].map(PlayerId::from_index);
            let mut attacker = creature("Twin", (3, 2))
                .double_strike()
                .lifelink()
                .vigilance();
            if trample {
                attacker = attacker.trample();
            }
            let id = g.create_object_from_definition(&attacker.build(), a, Zone::Battlefield);
            let blocker = g.create_object_from_definition(
                &creature("Guard", (4, 2)).build(),
                b,
                Zone::Battlefield,
            );
            let before = advanced::board(&g);
            let projected = project(
                &g,
                &[Attack {
                    creature: id,
                    target: ironsmith::AttackTarget::Player(b),
                }],
                &[Block {
                    blocker,
                    blocking: id,
                }],
                &[],
            );
            assert_eq!(projected[10], 1. - damage / 20.);
            assert_eq!((projected[8], projected[13]), (0.125, 0.));
            assert_eq!(projected[0], if trample { 1.3 } else { 1.15 });
            assert_eq!(advanced::board(&g), before);
        }
    }
}
