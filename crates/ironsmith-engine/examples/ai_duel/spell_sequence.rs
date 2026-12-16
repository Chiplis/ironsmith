//! Optional spell reranker shared between the actor's hand and candidate cards.
//! Leave legal-action discovery, hidden information and payment to the engine.
use crate::{Agent, GameState, Seat, cards::Features, policy::Row, position};
use serde_json::Value;
pub struct Ranker {
    creatures: bool,
    layers: Vec<Layer>,
}
type Layer = (Vec<Vec<f32>>, Vec<f32>);
fn layer((weights, bias): &Layer, x: &[f32], relu: bool) -> Vec<f32> {
    weights
        .iter()
        .zip(bias)
        .map(|(row, b)| {
            assert_eq!(row.len(), x.len());
            let y = row.iter().zip(x).fold(*b, |v, (w, z)| v + w * z);
            if relu { y.max(0.) } else { y }
        })
        .collect()
}
fn score(l: &[Layer], s: &[f32], h: &[Vec<f32>], d: &[Vec<f32>], c: &[Vec<f32>]) -> Vec<f32> {
    let delta = d[0]
        .iter()
        .zip(&d[1])
        .map(|(a, b)| a - b)
        .collect::<Vec<_>>();
    let mut pooled = layer(&l[3], &delta, false);
    for x in h {
        for (v, e) in pooled.iter_mut().zip(layer(&l[0], x, true)) {
            *v += e / h.len() as f32;
        }
    }
    c.iter()
        .map(|x| {
            let mut z = layer(&l[0], x, true);
            z.extend_from_slice(s);
            z.extend_from_slice(&pooled);
            let diff = (s[6] - x[16]).abs();
            z.extend([
                diff,
                (diff < 0.01) as u8 as f32,
                (x[16] > s[6] + 0.01) as u8 as f32,
            ]);
            layer(&l[2], &layer(&l[1], &z, true), false)[0]
        })
        .collect()
}
impl Ranker {
    pub fn parse(data: &Value) -> Result<Self, String> {
        let creatures = match data["schema"].as_str() {
            Some("creature-sequence-v1") => true,
            Some("spell-sequence-v1") => false,
            _ => return Err("unknown sequencing schema".into()),
        };
        type Check = (
            Vec<f32>,
            Vec<Vec<f32>>,
            Vec<Vec<f32>>,
            Vec<Vec<f32>>,
            Vec<f32>,
        );
        let (layers, checks): (Vec<Layer>, Vec<Check>) =
            serde_json::from_value(data["weights"].clone()).map_err(|e| e.to_string())?;
        let shape = [(32, 64), (48, 75), (1, 48), (32, 64)];
        if layers.len() != shape.len()
            || checks.is_empty()
            || layers.iter().zip(shape).any(|((w, b), (height, width))| {
                w.len() != height
                    || b.len() != height
                    || w.iter().any(|x| x.len() != width)
                    || w.iter()
                        .flatten()
                        .chain(b)
                        .any(|v| !v.is_finite() || v.abs() > 100.)
            })
        {
            return Err("invalid sequencing weights".into());
        }
        for (s, h, d, c, y) in checks {
            if s.len() != 8
                || h.is_empty()
                || d.len() != 2
                || !(2..=24).contains(&c.len())
                || c.len() != y.len()
                || h.iter().chain(&d).chain(&c).any(|x| x.len() != 64)
                || s.iter()
                    .chain(&y)
                    .chain(h.iter().chain(&d).chain(&c).flatten())
                    .any(|v| !v.is_finite())
            {
                return Err("invalid sequencing test vector".into());
            }
            let pred = score(&layers, &s, &h, &d, &c);
            if pred
                .iter()
                .zip(y)
                .any(|(a, b)| !a.is_finite() || (a - b).abs() > 0.0002 * (1. + b.abs()))
            {
                return Err("sequencing parity failure".into());
            }
        }
        Ok(Self { creatures, layers })
    }
    fn pick(
        &self,
        g: &[f32],
        t: &[Vec<f32>],
        r: &[[f32; 28]],
        c: &[Vec<f32>],
        base: usize,
    ) -> (usize, bool) {
        let human = self.creatures;
        let l = &self.layers;
        let eligible = |i: usize| {
            r[i][10] > 0.
                && r[i][15] <= g[44] + 0.0001
                && (!human || (c[i][19] > 0. && g[46] <= 0.4))
        };
        // Keep the engine's prior for lethal burn or an uncertain mana estimate.
        if g[44] <= 0.
            || !eligible(base)
            || (r[base][19] > 0. && r[base][20] > 0.)
            || !(0..r.len()).any(|i| i != base && eligible(i))
        {
            return (base, false);
        }
        let mut s = r[base][..6].to_vec();
        s.extend([g[44], g[46]]);
        let mut hand = t.iter().filter(|x| x[1] > 0.).cloned().collect::<Vec<_>>();
        if hand.is_empty() {
            hand.push(vec![0.; 64]);
        }
        for x in &mut hand {
            x[..16].fill(0.);
        }
        let values = score(l, &s, &hand, &t[t.len() - 2..], c);
        let mut top = base;
        for i in 0..r.len() {
            if eligible(i) && values[i] > values[top] {
                top = i;
            }
        }
        let margin = if human { 0.20 } else { 0.50 };
        (
            if values[top] > values[base] + margin {
                top
            } else {
                base
            },
            true,
        )
    }
}
pub fn choose(
    agent: &mut Agent<'_>,
    g: &GameState,
    seat: usize,
    base: usize,
    options: &[(Row, i32)],
    profiles: &[Features],
) -> usize {
    use ironsmith::game_state::Phase;
    let Seat::Network(model) = agent.seats[seat] else {
        return base;
    };
    let Some(ranker) = &model.spell_sequence else {
        return base;
    };
    if seat != g.turn.active_player.index()
        || !matches!(g.turn.phase, Phase::FirstMain | Phase::NextMain)
        || !g.stack.is_empty()
        || !(2..=24).contains(&options.len())
        || profiles.len() != options.len()
        || agent.lists.starting().iter().any(|deck| deck.is_empty())
    {
        return base;
    }
    let Some(view) = position::Position::read(g, &agent.lists) else {
        return base;
    };
    let rows = options.iter().map(|o| o.0).collect::<Vec<_>>();
    let cards = profiles.iter().map(position::encode).collect::<Vec<_>>();
    let (pick, covered) = ranker.pick(&view.global, &view.tokens, &rows, &cards, base);
    *agent.events[seat].entry("sequence_menus").or_default() += 1;
    if covered {
        *agent.events[seat].entry("sequence_choices").or_default() += 1;
    }
    if pick != base {
        *agent.events[seat].entry("sequence_changes").or_default() += 1;
    }
    pick
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn blank() -> Value {
        let mut layers: Vec<Layer> = [(32, 64), (48, 75), (1, 48), (32, 64)]
            .map(|(y, x)| (vec![vec![0.; x]; y], vec![0.; y]))
            .into();
        // Test scorer prefers the card with the larger power feature.
        layers[0].0[0][17] = 1.;
        layers[1].0[0][0] = 1.;
        layers[2].0[0][0] = 1.;
        let d = vec![vec![0.; 64]; 2];
        let mut c = d.clone();
        c[1][17] = 1.;
        json!({"schema":"creature-sequence-v1","weights":[layers,[[vec![0.;8],d,d,c,[0.,1.]]]]})
    }

    #[test]
    fn validates_dimensions_and_numeric_parity_before_play() {
        for (path, replacement) in [
            ("/schema", json!("missing")),
            ("/weights/0/1/0/0", json!([])),
            ("/weights/1/0/3/0", json!([1.])),
            ("/weights/1/0/4/1", json!(1.5)),
            ("/weights/1", json!([])),
        ] {
            let mut v = blank();
            *v.pointer_mut(path).unwrap() = replacement;
            assert!(Ranker::parse(&v).is_err());
        }
    }

    #[test]
    fn guarded_choice_keeps_the_current_action_outside_scope() {
        let m = Ranker::parse(&blank()).unwrap();
        let mut g = vec![0.; 48];
        g[44] = 0.5;
        let t = vec![vec![0.; 64]; 2];
        let mut c = t.clone();
        let mut r = [[0.; 28]; 2];
        for i in 0..2 {
            r[i][10] = 1.;
            c[i][19] = 1.;
        }
        c[1][17] = 1.;
        assert_eq!(m.pick(&g, &t, &r, &c, 0), (1, true));
        c[1][17] = 0.1;
        assert_eq!(m.pick(&g, &t, &r, &c, 0), (0, true));
        c[1][17] = 1.;
        c[1][19] = 0.;
        assert_eq!(m.pick(&g, &t, &r, &c, 0), (0, false));
        c[1][19] = 1.;
        r[1][15] = 1.;
        assert_eq!(m.pick(&g, &t, &r, &c, 0), (0, false));
        r[1][15] = 0.;
        r[0][19] = 1.;
        r[0][20] = 1.;
        assert_eq!(m.pick(&g, &t, &r, &c, 0), (0, false));
        r[0][20] = 0.;
        r[1][10] = 0.;
        assert_eq!(m.pick(&g, &t, &r, &c, 0), (0, false));
        r[1][10] = 1.;
        g[46] = 0.45;
        assert_eq!(m.pick(&g, &t, &r, &c, 0), (0, false));
    }

    #[test]
    fn requires_deck_context_and_only_the_active_players_observation() {
        use crate::{
            Subtype,
            finishers::tests::{compile, land, puzzle, test_model},
            interaction::Lists,
        };
        use ironsmith::game_state::Phase;
        let mut model = test_model("artifact", "open-v1");
        model.spell_sequence = Some(Ranker::parse(&blank()).unwrap());
        let spells = [
            compile(
                "Brick",
                "Mana cost: {1}\nType: Creature — Wall\nPower/Toughness: 0/3",
            ),
            compile(
                "Beast",
                "Mana cost: {1}\nType: Creature — Beast\nPower/Toughness: 6/6",
            ),
        ];
        let (mut game, decks) = puzzle(&spells, &[land("Island", Subtype::Island)], &[]);
        game.turn.phase = Phase::FirstMain;
        game.turn.active_player = crate::PlayerId::from_index(0);
        let mut agent = Agent::new([Seat::Network(&model); 2], 5, false);
        let features = spells
            .iter()
            .map(|d| crate::cards::features(&crate::cards::face(d)))
            .collect::<Vec<_>>();
        let mut row = [0.; 28];
        row[10] = 1.;
        row[15] = 1. / 6.;
        let menu = [(row, 0); 2];
        assert_eq!(choose(&mut agent, &game, 0, 0, &menu, &features), 0);
        agent.lists = Lists::new([&decks[0], &decks[1]]);
        assert_eq!(choose(&mut agent, &game, 1, 0, &menu, &features), 0);
        assert_eq!(choose(&mut agent, &game, 0, 0, &menu, &features), 1);
        game.turn.active_player = crate::PlayerId::from_index(1);
        assert_eq!(choose(&mut agent, &game, 0, 0, &menu, &features), 0);
    }
}
