//! Paired interventions on the final v24 choices. The log is for offline
//! supervision only. A live score has no access to the shuffle or outcome.
use crate::{
    Agent, GameState, Seat, advanced, cards,
    interaction::mana_up,
    joint, plans,
    policy::{Dense, Row},
};
use ironsmith::{
    CombatState, PlayerId,
    decision::{AttackerDeclaration as Attack, BlockerDeclaration as Block, LegalAction},
    decisions::context::{AttackersContext, BlockersContext, TargetsContext},
    game_state::{Phase, Target},
    targeting::validate_flat_target_assignment,
};
use serde_json::{Value, json};

pub const SCHEMA: &str = "ironsmith-outcome-delta-v1";
pub const WIDTH: usize = 116;
const KINDS: [&str; 4] = ["spell", "attack", "block", "target"];
pub struct Head {
    net: Dense,
    thresholds: [f32; 4],
}
impl Head {
    pub fn parse(v: &Value) -> Result<Self, String> {
        let thresholds: [f32; 4] =
            serde_json::from_value(v["thresholds"].clone()).map_err(|e| e.to_string())?;
        if thresholds.iter().any(|v| !v.is_finite() || *v < 0.) {
            return Err("invalid outcome thresholds".into());
        }
        Ok(Self {
            net: Dense::parse(v, SCHEMA)?,
            thresholds,
        })
    }
}
fn enabled(a: &Agent<'_>, p: PlayerId) -> bool {
    a.prompts.impact || matches!(a.seats[p.index()],Seat::Network(m) if m.impact.is_some())
}
fn pick(a: &mut Agent<'_>, g: &GameState, p: PlayerId, kind: usize, rows: [joint::Row; 2]) -> bool {
    if rows[0] == rows[1] || g.battlefield.iter().any(|&id| g.is_face_down(id)) {
        return false;
    }
    let seat = p.index();
    let mut x = advanced::board(g);
    x.extend([
        g.turn.turn_number as f32 / 20.,
        (g.turn.active_player == p) as u8 as f32,
        mana_up(g, seat) as f32 / 5.,
        mana_up(g, 1 - seat) as f32 / 5.,
    ]);
    x.extend((0..KINDS.len()).map(|k| (k == kind) as u8 as f32));
    x.extend(rows.into_iter().flatten());
    debug_assert_eq!(x.len(), WIDTH);
    for v in &mut x {
        *v = v.clamp(-5., 5.);
    }
    if a.prompts.impact {
        return a.prompts.record_strategy(
            json!({"p":seat,"kind":KINDS[kind],"turn":g.turn.turn_number,"row":x}),
        );
    }
    let Seat::Network(m) = a.seats[seat] else {
        return false;
    };
    let Some(head) = &m.impact else {
        return false;
    };
    let change = head.net.score(&x) > head.thresholds[kind];
    *a.events[seat].entry("impact_options").or_default() += 1;
    if change {
        *a.events[seat]
            .entry(
                [
                    "impact_spell",
                    "impact_attack",
                    "impact_block",
                    "impact_target",
                ][kind],
            )
            .or_default() += 1;
    }
    change
}

pub fn spell(
    a: &mut Agent<'_>,
    g: &GameState,
    p: PlayerId,
    base: usize,
    actions: &[&LegalAction],
    options: &[(Row, i32)],
    profiles: &[cards::Features],
) -> usize {
    use LegalAction::*;
    if !enabled(a, p)
        || p != g.turn.active_player
        || !matches!(g.turn.phase, Phase::FirstMain | Phase::NextMain)
        || !g.stack.is_empty()
        || profiles.len() != actions.len()
        || !matches!(actions[base], CastSpell { .. } | PassPriority)
        || (options[base].0[20] > 0. && options[base].0[19] > 0.)
    {
        return base;
    }
    let at = usize::from(g.turn.phase == Phase::NextMain);
    if a.prompts.impact_turn[at] == Some(g.turn.turn_number) {
        return base;
    }
    let Seat::Network(m) = a.seats[p.index()] else {
        return base;
    };
    let Some(h) = &m.cards else {
        return base;
    };
    let score = |i: usize| h.score(&options[i].0, &profiles[i]);
    let alt = (0..actions.len())
        .filter(|&i| i != base && matches!(actions[i], CastSpell { .. }))
        .max_by(|&i, &j| score(i).total_cmp(&score(j)))
        .or_else(|| {
            (at == 0)
                .then(|| actions.iter().position(|l| matches!(l, PassPriority)))
                .flatten()
        });
    let Some(other) = alt.filter(|&i| i != base) else {
        return base;
    };
    a.prompts.impact_turn[at] = Some(g.turn.turn_number);
    let rows = [base, other].map(|i| {
        let mut row = [0.; 32];
        let f = &profiles[i];
        row[0] = at as f32;
        row[1] = score(i) / 10.;
        row[2..12].copy_from_slice(&options[i].0[15..25]);
        row[12] = (matches!(actions[i], PassPriority)) as u8 as f32;
        for (j, k) in [
            "type.creature",
            "type.instant",
            "type.sorcery",
            "type.artifact",
            "type.enchantment",
            "type.planeswalker",
            "static.Haste",
            "static.Flying",
            "spell.DestroyEffect",
            "spell.ExileEffect",
            "spell.DrawCardsEffect",
            "spell.DealDamageEffect",
            "ability.triggered",
            "ability.activated",
            "spell.CounterEffect",
            "spell.SearchLibraryEffect",
            "spell.CreateTokenEffect",
            "static.Trample",
            "static.Lifelink",
        ]
        .iter()
        .enumerate()
        {
            row[13 + j] = f.get(*k).copied().unwrap_or_default();
        }
        row
    });
    if pick(a, g, p, 0, rows) { other } else { base }
}

pub fn attack(
    a: &mut Agent<'_>,
    g: &GameState,
    state: &CombatState,
    c: &AttackersContext,
    base: Vec<Attack>,
) -> Vec<Attack> {
    if !enabled(a, c.player)
        || c.attacker_options.len() > 10
        || g.battlefield.iter().any(|&id| g.is_face_down(id))
    {
        return base;
    }
    let Seat::Network(m) = a.seats[c.player.index()] else {
        return base;
    };
    let Some(other) = plans::attacks(c, base.clone())
        .into_iter()
        .skip(1)
        .find(|plan| {
            ironsmith::game_loop::preview_required_attack_mana_cost(g, state, plan).is_ok()
        })
    else {
        return base;
    };
    let rows = [&base, &other].map(|plan| joint::attack(&a.lists, g, m, plan, false));
    if pick(a, g, c.player, 1, rows) {
        other
    } else {
        base
    }
}
pub fn block(
    a: &mut Agent<'_>,
    g: &GameState,
    state: &CombatState,
    c: &BlockersContext,
    base: Vec<Block>,
) -> Vec<Block> {
    if !enabled(a, c.player)
        || c.blocker_options.len() > 10
        || g.battlefield.iter().any(|&id| g.is_face_down(id))
    {
        return base;
    }
    let Some(other) = plans::blocks(c, base.clone())
        .into_iter()
        .skip(1)
        .filter(|plan| !plan.is_empty() || base.len() == 1)
        .filter(|plan| {
            ironsmith::combat_state::declare_blockers(
                g,
                &mut state.clone(),
                plan.iter().map(|b| (b.blocker, b.blocking)).collect(),
            )
            .is_ok()
        })
        .max_by_key(|plan| {
            plan.iter()
                .map(|b| g.calculated_power(b.blocking).unwrap_or(0))
                .sum::<i32>()
        })
    else {
        return base;
    };
    let rows = [&base, &other].map(|plan| joint::block(g, c, plan, false));
    if pick(a, g, c.player, 2, rows) {
        other
    } else {
        base
    }
}
pub fn target(a: &mut Agent<'_>, g: &GameState, c: &TargetsContext, base: Target) -> Target {
    let p = c.player;
    if !enabled(a, p) {
        return base;
    }
    let hostile = |t: Target| match t {
        Target::Object(id) => {
            g.battlefield.contains(&id)
                && !g.is_face_down(id)
                && g.object(id).is_some_and(|o| g.controller_of(o) != p)
        }
        Target::Player(id) => id != p,
    };
    if !hostile(base) {
        return base;
    }
    let damage = g
        .object(c.source)
        .and_then(cards::direct_damage)
        .unwrap_or(0);
    if matches!(base, Target::Player(_)) && damage >= g.players[1 - p.index()].life {
        return base;
    }
    let Some(other) = c.requirements[0]
        .legal_targets
        .iter()
        .copied()
        .filter(|&t| {
            t != base && hostile(t) && validate_flat_target_assignment(&c.requirements, &[t])
        })
        .max_by_key(|&t| match t {
            Target::Object(id) => g.calculated_power(id).unwrap_or_default(),
            Target::Player(_) => damage,
        })
    else {
        return base;
    };
    let rows = [base, other].map(|t| {
        let mut r = [0.; 32];
        r[0] = damage as f32 / 6.;
        if let Target::Object(id) = t {
            let f = cards::features(g.object(id).unwrap());
            r[1] = g.calculated_power(id).unwrap_or_default() as f32 / 6.;
            r[2] = g.calculated_toughness(id).unwrap_or_default() as f32 / 6.;
            r[3] = g.is_tapped(id) as u8 as f32;
            r[4..].copy_from_slice(&crate::position::encode(&f)[16..44]);
        } else {
            r[31] = 1.;
        }
        r
    });
    if pick(a, g, p, 3, rows) { other } else { base }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn outcome_forks_count_only_distinct_alternatives() {
        let decks = [crate::deck(true), crate::deck(false)];
        let (g, _) = crate::deal_format(14, &decks, "modern");
        let mut agent = Agent::new([Seat::Teacher; 2], 0, false);
        agent.prompts.impact = true;
        agent.prompts.probe = 2;
        let mut rows = [[0.; 32]; 2];
        let p = g.turn.active_player;
        assert!(!pick(&mut agent, &g, p, 1, rows));
        rows[1][0] = 1.;
        assert!(!pick(&mut agent, &g, p, 1, rows));
        assert!(pick(&mut agent, &g, p, 0, rows));
        assert!(!pick(&mut agent, &g, p, 1, rows));
        assert_eq!(agent.prompts.menus.len(), 3);
        let r = agent.prompts.menus[1]["row"].as_array().unwrap();
        assert_eq!(r.len(), WIDTH);
        assert_eq!(r[48], 1.);
    }
    #[test]
    fn different_unseen_hands_do_not_change_the_input() {
        let decks = [crate::deck(true), crate::deck(false)];
        let (g, lists) = crate::deal_format(13, &decks, "modern");
        let p = g.turn.active_player;
        let defs = decks.iter().flatten().map(|d| (d.name(), d)).collect();
        let sampled =
            crate::coach::sample_with_belief(&g, &lists, &defs, p.index(), crate::Rng(137), 1.)
                .unwrap();
        let mut agent = Agent::new([Seat::Teacher; 2], 0, false);
        agent.prompts.impact = true;
        for state in [&g, &sampled] {
            pick(&mut agent, state, p, 2, [[0.; 32], [1.; 32]]);
        }
        assert_eq!(agent.prompts.menus[0], agent.prompts.menus[1]);
    }
}
