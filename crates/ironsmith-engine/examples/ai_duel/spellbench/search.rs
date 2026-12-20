//! Local mtg-kernel sparring adapter. Its action prior is a logit pool of
//! Basilisk 4 and 3. IronSmith uses its own direct action policy instead.
use super::*;
use crate::ace_value::{Model, Side};
use crate::race::Evidence;

fn distilled(session: &Session, p: usize) -> Option<f32> {
    let model = Model::load().ok()?;
    let g = session.game_state();
    if !g.stack.is_empty() {
        return None;
    }
    let mut sides = [p, p ^ 1].map(|s| {
        Side::new(
            g.players[s].life as i32,
            g.players[s].hand.len(),
            g.active_player.0 as usize == s,
        )
    });
    for (side, s) in sides.iter_mut().zip([p, p ^ 1]) {
        for &id in &g.players[s].battlefield {
            let o = &g.objects[id];
            if o.v4.face_down_v1.is_some() {
                return None;
            }
            let card = &CARD_DEFS[o.card_def as usize];
            let body = object_has_type(g, id, CardType::Creature);
            let (power, toughness) = if body {
                (
                    effective_power(g, id) as i32,
                    effective_toughness(g, id) as i32,
                )
            } else {
                (0, 0)
            };
            side.add(
                model,
                card.name,
                card.is_land,
                body,
                o.tapped,
                power,
                toughness,
            );
        }
    }
    Some(
        model.score(
            &sides,
            g.players[p]
                .hand
                .iter()
                .map(|&id| CARD_DEFS[g.objects[id].card_def as usize].name),
        ),
    )
}

fn rollout(
    policy: &mut Policy,
    mut world: Session,
    mut action: u32,
    actor: Seat,
    steps: u32,
) -> Option<f32> {
    for depth in 0..=steps + 12 {
        let d = match world.current_response() {
            Response::Terminal(t) if t.terminal_classification == Natural => {
                return Some(t.winner.map_or(0.5, |p| if p == actor { 1. } else { 0. }))
            }
            Response::Terminal(_) => return None,
            Response::Decision(d) => d,
        };
        if depth > 0 {
            if d.legal_action_count == 1 {
                action = 0
            } else {
                let scores = policy.score_fast_session_v1(&world).ok()?;
                if depth >= steps && d.acting_player == actor {
                    let teacher = ((scores.value + 1.) * 0.5).clamp(0., 1.);
                    let student = distilled(&world, seat(actor)).unwrap_or(teacher);
                    return Some(0.85 * teacher + 0.15 * student);
                }
                action = best(&scores.logits) as u32;
            }
        }
        world.step(d.episode_id, d.step, action).ok()?;
    }
    None
}

pub fn search(
    players: &mut [Policy],
    session: &Session,
    stats: &mut [u32; 3],
) -> Result<u32, String> {
    let Response::Decision(d) = session.current_response() else {
        return Err("missing decision".into());
    };
    let primary = players[3].score_fast_session_v1(session)?;
    let backup = players[2].score_fast_session_v1(session)?;
    let logits: Vec<_> = primary
        .logits
        .iter()
        .zip(&backup.logits)
        .map(|(a, b)| 0.8 * a + 0.2 * b)
        .collect();
    let base = best(&logits);
    let menu = session
        .diagnostic_current_action_semantics()
        .ok_or("missing menu")?;
    let mut moves: Vec<_> = (0..logits.len())
        .filter(|&i| {
            i != base
                && !matches!(menu[i], Action::ActivateManaAbility { .. })
                && logits[base] - logits[i] < 3.5
        })
        .collect();
    moves.sort_by(|&a, &b| logits[b].total_cmp(&logits[a]));
    moves.truncate(2);
    if moves.is_empty() || stats[0] >= 32 || primary.value.abs() > 0.96 {
        return Ok(base as u32);
    }
    stats[0] += 1;
    let mut rng = SplitMix64::seed(0xb5d2_69ad_0931_a186 ^ d.step);
    let mut lines: Vec<_> = moves
        .into_iter()
        .map(|i| (i, Evidence::default()))
        .collect();
    for round in 0..3 {
        let Some(world) = session.ace_sample(rng.next_u64()) else {
            break;
        };
        if world.current_response() != session.current_response() {
            break;
        }
        let depth = if round == 0 { 7 } else { 14 };
        let mut score = |i: usize| {
            rollout(
                &mut players[3],
                world.clone(),
                i as u32,
                d.acting_player,
                depth,
            )
        };
        let Some(reference) = score(base) else { break };
        stats[1] += 1;
        lines.retain_mut(|(choice, e)| {
            let Some(value) = score(*choice) else {
                return false;
            };
            stats[1] += 1;
            e.add(reference, value);
            e.rank() > 0.009
        });
        lines.sort_by(|a, b| b.1.rank().total_cmp(&a.1.rank()));
        let Some(&(pick, ev)) = lines.first() else {
            break;
        };
        if round >= 1 && (ev.rank() >= 0.09 || round == 2) {
            if ev.confirmed() {
                stats[2] += 1;
                return Ok(pick as u32);
            }
            break;
        }
        if round == 1 {
            lines.truncate(1)
        }
    }
    Ok(base as u32)
}
