//! Estimate the tactical value of keeping mana open. Labels come from
//! the playing agent's attack menus. The two seats never share private cards.
use crate::{
    GameState, PlayerId,
    interaction::{Belief, Lists},
    mechanics::has,
};
use ironsmith_core::StaticAbilityId as Key;
use serde_json::{Value, json};

pub const DATA: &str = "ironsmith-interactive-training-v1";
pub const MANA: usize = 22;
pub const RISK: usize = 56;

pub fn features(g: &GameState, seat: usize, offense: bool) -> Vec<f32> {
    let mut x = vec![0.; MANA];
    x[0] = offense as u8 as f32;
    for side in 0..2 {
        let who = seat ^ side;
        let k = 1 + 7 * side;
        let attacking = offense == (side == 0);
        x[k] = g.players[who].life as f32 / 20.;
        x[k + 1] = g.players[who].hand.len() as f32 / 7.;
        for &id in &g.battlefield {
            let o = g.object(id).unwrap();
            if g.controller_of(o).index() != who || !o.is_creature() {
                continue;
            }
            // A future attacker will untap. Current blockers and attackers
            // must be untapped. Newly cast blockers can block immediately.
            if (!attacking || offense) && g.is_tapped(id) {
                continue;
            }
            if attacking && offense && g.is_summoning_sick(id) && !has(g, id, Key::Haste) {
                continue;
            }
            if attacking && has(g, id, Key::Defender) {
                continue;
            }
            let p = o.power().unwrap_or_default() as f32
                * if has(g, id, Key::DoubleStrike) {
                    2.
                } else {
                    1.
                };
            x[k + 2] += 0.2;
            x[k + 3] += p / 12.;
            x[k + 4] = x[k + 4].max(p / 6.);
            if o.toughness().unwrap_or_default() <= 3 && !has(g, id, Key::Indestructible) {
                x[k + 5] += p / 12.;
            }
            if has(g, id, Key::Flying) || has(g, id, Key::Shadow) || has(g, id, Key::Horsemanship) {
                x[k + 6] += p / 12.;
            }
        }
    }
    x
}
pub fn setting(mut x: Vec<f32>, mask: usize, odds: [f32; 4]) -> Vec<f32> {
    x[15] = (mask & 1) as f32;
    x[16] = (mask >> 1) as f32;
    x[17] = (mask == 0) as u8 as f32;
    x[18] = odds[1] + odds[3];
    x[19] = odds[2] + odds[3];
    x[20] = x[11] - x[1] * 20. / 12.;
    x[21] = x[4] - x[8] * 20. / 12.;
    x
}

pub fn risk(row: &[f32], before: &[f32], summary: &[f32], belief: &Belief, p: f32) -> Vec<f32> {
    let mut out = row[..44].to_vec();
    let odds = belief.probabilities;
    let removal = odds[2] + odds[3];
    out.extend([
        odds[1] + odds[3],
        removal,
        belief.pump as u8 as f32,
        belief.burn as u8 as f32,
        summary[22],
        summary[24],
        summary[25],
        summary[26],
        summary[27],
        removal * summary[24],
        before[10] - row[10],
        p,
    ]);
    debug_assert_eq!(out.len(), RISK);
    out
}

// [own available spell mask][defender's available spell mask] after
// selecting an offensive line against the published distribution.
#[derive(Clone)]
pub struct Table {
    pub variants: Vec<(usize, [f32; 4])>,
}
impl Table {
    pub fn choice(&self, mask: usize, odds: [f32; 4]) -> (f32, [f32; 4]) {
        let mut best = (f32::NEG_INFINITY, [0.; 4]);
        for &(required, v) in &self.variants {
            if mask & required != required {
                continue;
            }
            let score = v.iter().zip(odds).map(|(x, p)| x * p).sum();
            if score > best.0 {
                best = (score, v);
            }
        }
        best
    }
}

pub fn lesson(
    g: &GameState,
    lists: &Lists,
    actor: PlayerId,
    prior: usize,
    belief: &Belief,
    tables: &[Table],
) -> Value {
    let me = actor.index();
    let mine = belief.pump as usize + 2 * belief.burn as usize;
    let select = |mask, odds| {
        let mut best = (0, f32::NEG_INFINITY, [0.; 4]);
        for (i, t) in tables.iter().enumerate() {
            let (s, values) = t.choice(mask, odds);
            let rank = s + if i == prior { 0.03 } else { 0. };
            if rank > best.1 {
                best = (i, rank, values);
            }
        }
        best
    };
    let mut examples = vec![];
    let attack = features(g, me, true);
    let defense = features(g, me ^ 1, false);
    let dry = select(mine, [1., 0., 0., 0.]);
    let plain = select(0, belief.probabilities);
    for mask in 1..4 {
        let paired = select(mask, belief.probabilities);
        examples.push((
            setting(attack.clone(), mask, belief.probabilities),
            paired.1 - plain.1,
        ));
    }
    // Counterfactual mana changes only the public threat, never the
    // observed cards. Score a bluff against a hand with *no* response.
    for mana in 1..=2 {
        let odds = Belief::odds(g, lists, me ^ 1, mana);
        let live = select(mine, odds);
        for mask in 0..if mana == 1 { 2 } else { 4 } {
            if odds[0] >= 1.
                || mask & 1 != 0 && odds[1] + odds[3] <= 0.
                || mask & 2 != 0 && odds[2] + odds[3] <= 0.
            {
                continue;
            }
            examples.push((
                setting(defense.clone(), mask, odds),
                dry.2[0] - live.2[mask],
            ));
        }
    }
    json!(examples)
}

use crate::{Agent, Seat, interaction::mana_up, policy::Dense};
use ironsmith::{Zone, decision::LegalAction, game_state::Phase};
pub const MANA_SCHEMA: &str = "ironsmith-reserve-v1";
pub const RISK_SCHEMA: &str = "ironsmith-exposure-v1";
pub struct Timing {
    pub mana: Dense,
    pub exposure: Dense,
}
impl Timing {
    pub fn parse(data: &Value) -> Result<Self, String> {
        Ok(Self {
            mana: Dense::parse(&data["mana"], MANA_SCHEMA)?,
            exposure: Dense::parse(&data["exposure"], RISK_SCHEMA)?,
        })
    }
    pub fn score(&self, x: &[f32]) -> f32 {
        let prior = x[RISK - 1];
        if prior >= 1. {
            return prior;
        }
        // A limited on-policy sample should only partially move the prior.
        0.5 * (prior + 1. / (1. + (-self.exposure.score(x)).exp()))
    }
}

fn available(b: &Belief, mana: usize) -> usize {
    usize::from(b.pump && mana > 0) + 2 * usize::from(b.burn && mana > 1)
}

pub fn delay(agent: &mut Agent<'_>, g: &GameState, seat: usize, action: &LegalAction) -> bool {
    let Seat::Network(model) = agent.seats[seat] else {
        return false;
    };
    let Some(net) = model.combat.as_ref().and_then(|h| h.timing.as_ref()) else {
        return false;
    };
    if !agent.lists.interactive() || !g.stack.is_empty() || g.turn.active_player.index() != seat {
        return false;
    }
    // Scope the choice to ordinary creatures, leaving mana abilities,
    // alternate costs, haste, land drops and lethal sorceries alone.
    let LegalAction::CastSpell {
        spell_id,
        from_zone: Zone::Hand,
        ..
    } = action
    else {
        return false;
    };
    let o = g.object(*spell_id).unwrap();
    if !o.is_creature() || has(g, *spell_id, Key::Haste) || !o.alternative_casts.is_empty() {
        return false;
    }
    let now = mana_up(g, seat);
    let cost = o.mana_cost.as_ref().map_or(0, |m| m.mana_value() as usize);
    let left = now.saturating_sub(cost);
    if now == 0 || left >= 2 || cost == 0 {
        return false;
    }
    let b = Belief::new(g, &agent.lists, g.turn.active_player);
    let full = available(&b, now);
    let spent = available(&b, left);
    let count = &mut agent.events[seat];
    let mut event = |key| *count.entry(key).or_default() += 1;
    if g.turn.phase == Phase::FirstMain {
        // Preserve the option to play the creature in second main. A
        // creature without haste cannot contribute to this attack.
        let offense = features(g, seat, true);
        if full != spent && offense[3] > 0. {
            event("offensive_options");
            let gain = |mask| {
                if mask == 0 {
                    0.
                } else {
                    net.mana
                        .score(&setting(offense.clone(), mask, b.probabilities))
                        / 20.
                }
            };
            if gain(full) - gain(spent) > 0.007 {
                event("precombat_hold");
                return true;
            }
        }
    }
    if !matches!(g.turn.phase, Phase::FirstMain | Phase::NextMain) {
        return false;
    }
    let defense = features(g, seat, false);
    if defense[10] == 0. || g.players[seat].hand.len() > 7 {
        return false;
    }
    let bluff = full == 0;
    if !bluff && full == spent {
        return false;
    }
    let odds = Belief::odds(g, &agent.lists, seat, now);
    let after = Belief::odds(g, &agent.lists, seat, left);
    if bluff && (odds[0] >= 1. || odds == after) {
        return false;
    }
    let gain = |mask, dist: [f32; 4]| {
        if dist[0] >= 1. {
            0.
        } else {
            net.mana.score(&setting(defense.clone(), mask, dist)) / 20.
        }
    };
    let premium = gain(full, odds) - gain(spent, after);
    // Approximate development cost. Bluffing requires delaying a real
    // legal cast that would reduce the represented response.
    let price = 0.009 * (o.power().unwrap_or_default() + o.toughness().unwrap_or_default()) as f32;
    if g.turn.phase == Phase::NextMain {
        event(if bluff {
            "bluff_options"
        } else {
            "defense_options"
        });
    }
    if premium <= price {
        return false;
    }
    if g.turn.phase == Phase::NextMain {
        if bluff {
            agent.signals[seat] = true;
        }
        event(if bluff {
            "bluff_hold"
        } else {
            "defensive_hold"
        });
    } else {
        event("defer_to_second_main");
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn choice_commits_before_hidden_reply_and_respects_mana() {
        let t = Table {
            variants: vec![
                (0, [0.8, 0.2, 0.3, 0.2]),
                (1, [0.6, 0.6, 0.1, 0.1]),
                (2, [1.; 4]),
            ],
        };
        let odds = [0.5, 0.5, 0., 0.];
        assert_eq!(t.choice(0, odds).0, 0.5);
        assert_eq!(t.choice(1, odds).0, 0.6); // Cannot take 0.8 and 0.6 from different actions.
        assert_eq!(t.choice(2, odds).0, 1.);
        let b = Belief {
            probabilities: odds,
            pump: true,
            burn: true,
        };
        assert_eq!([0, 1, 2].map(|m| available(&b, m)), [0, 1, 3]);
    }

    #[test]
    fn bluff_target_is_payoff_without_a_reply_even_when_the_real_hand_changes() {
        let deck = crate::interaction::deck(true);
        let tables = [
            Table {
                variants: vec![(0, [0.5; 4])],
            },
            Table {
                variants: vec![(0, [0.6, 0., 0., 0.])],
            },
        ];
        let sample = |hidden: usize| {
            let mut g = GameState::new(vec!["a".into(), "b".into()], 20);
            let [a, b] = [0, 1].map(PlayerId::from_index);
            let cards = [deck[22].clone(), deck[24].clone()];
            let lists = Lists::new([&deck, &cards]);
            g.create_object_from_definition(&cards[hidden], b, Zone::Hand);
            g.create_object_from_definition(&cards[1 - hidden], b, Zone::Library);
            let belief = Belief::new(&g, &lists, a);
            lesson(&g, &lists, a, 0, &belief, &tables)
        };
        let x = sample(0);
        assert_eq!(x, sample(1));
        // With zero mana, attack for 0.6. A represented pump deters
        // that attack in favor of passing for 0.5, even on a bluff.
        assert_eq!(x[3][0][17], 1.);
        assert!((x[3][1].as_f64().unwrap() - 0.1).abs() < 1e-6);
    }
}
