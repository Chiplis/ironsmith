//! Estimate which unseen cards a direct player tends to retain. During play the
//! input is an open decklist, public battlefield, turn and public hand size.
use super::{BTreeMap, GameState, Root};
use crate::{cards::Features, interaction::Lists};

const FEATURES: usize = 16;
const GATES: usize = 8;
pub(super) struct Prior([[f32; FEATURES]; GATES]);

fn context(g: &GameState, seat: usize) -> ([f32; GATES], f32) {
    let player = &g.players[seat];
    let mut lands = 0.;
    let mut ready = 0.;
    let mut threats = 0.;
    for &id in &g.battlefield {
        if g.is_face_down(id) {
            continue;
        }
        let Some(o) = g.object(id) else { continue };
        if g.controller_of(o) == player.id {
            if o.is_land() {
                lands += 1.;
                ready += f32::from(!g.is_tapped(id));
            }
        } else if o.is_creature() {
            threats += 1.;
        }
    }
    let turn = g.turn.turn_number as f32;
    (
        [
            1.,
            (turn / 12.).min(1.),
            (1. - turn / 5.).max(0.),
            (lands / 5.0_f32).min(1.),
            (ready / 4.0_f32).min(1.),
            (threats / 3.0_f32).min(1.),
            (player.hand.len() as f32 / 7.).min(1.),
            f32::from(g.turn.active_player == player.id),
        ],
        lands,
    )
}

fn traits(f: &Features, lands: f32) -> [f32; FEATURES] {
    let has = |k: &str| f32::from(f.contains_key(k));
    let mv = f.get("mana_value").copied().unwrap_or_default();
    [
        has("type.land"),
        has("type.creature"),
        has("type.instant"),
        has("type.sorcery"),
        has("type.artifact"),
        has("type.enchantment"),
        has("type.planeswalker"),
        has("alternative"),
        has("aura"),
        (mv / 6.).min(1.),
        f32::from(mv == 0.),
        f32::from(mv > lands),
        f32::from(mv > lands + 1.),
        f32::from(mv >= 4.),
        f32::from(mv <= 2.),
        has("mana.hybrid"),
    ]
}

impl Prior {
    pub(super) fn load(path: &str) -> Result<&'static Self, String> {
        let mut data: serde_json::Value =
            serde_json::from_slice(&std::fs::read(path).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
        let prior =
            Self(serde_json::from_value(data["weights"].take()).map_err(|e| e.to_string())?);
        if data["schema"] != "retention-v1"
            || prior
                .0
                .iter()
                .flatten()
                .any(|v| !v.is_finite() || v.abs() > 20.)
        {
            return Err("invalid retention weights".into());
        }
        Ok(Box::leak(Box::new(prior)))
    }

    fn weights(&self, g: &GameState, lists: &Lists, seat: usize) -> BTreeMap<String, f32> {
        let (gates, lands) = context(g, seat);
        let mut w = [0.; FEATURES];
        for (gate, row) in gates.into_iter().zip(self.0) {
            for (v, weight) in w.iter_mut().zip(row) {
                *v += gate * weight;
            }
        }
        lists
            .profiles(seat)
            .map(|(name, _, f)| {
                let z = traits(f, lands)
                    .into_iter()
                    .zip(w)
                    .map(|(a, b)| a * b)
                    .sum::<f32>();
                (name.to_owned(), z.clamp(-2.9, 2.9).exp())
            })
            .collect()
    }
}

impl Root {
    pub(super) fn opposing_rates(&self) -> Option<BTreeMap<String, f32>> {
        let prior = self.policy.knobs.retention?;
        Some(prior.weights(&self.duel.game, &self.agent.lists, self.actor.index() ^ 1))
    }
}

// Owner's labels only for offline training. Exclude known hands and library
// positions so the exposure counts agree with the sampler's anonymous pool.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn sample(g: &GameState, lists: &Lists, seat: usize) -> Option<serde_json::Value> {
    let player = &g.players[seat];
    if player.hand.is_empty()
        || g.hand_revealed_by_effect(player.id)
        || g.individually_revealed_hand_cards(player.id)
            .next()
            .is_some()
        || !g
            .known_library_positions(g.players[seat ^ 1].id, player.id)
            .is_empty()
        || player
            .hand
            .iter()
            .chain(player.library.iter())
            .any(|&id| g.is_publicly_revealed_hidden_card(id))
    {
        return None;
    }
    let unseen = lists.unseen(g, seat);
    if unseen.values().sum::<usize>() != player.hand.len() + player.library.len() {
        return None;
    }
    let (gates, lands) = context(g, seat);
    let mut hand = BTreeMap::new();
    for &id in &player.hand {
        let name = g.object(id)?.name.as_str();
        let count = hand.entry(name).or_insert(0usize);
        *count += 1;
        if *count > *unseen.get(name)? {
            return None;
        }
    }
    let rows: Vec<_> = lists
        .profiles(seat)
        .filter_map(|(name, _, f)| {
            let n = unseen.get(name).copied()?;
            (n > 0).then(|| (n, hand.get(name).copied().unwrap_or(0), traits(f, lands)))
        })
        .collect();
    Some(serde_json::json!([gates, rows]))
}
