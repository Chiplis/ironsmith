//! Color and curve features shared by human replay scoring and live play.
//! The mana estimate covers printed land outputs. The engine still proves payment.
use super::{COLORS, produces};
use crate::{
    Agent, Seat,
    cards::{self, Features},
};
use ironsmith::{AbilityKind, Color, GameState, Object, ObjectId, PlayerId};
use serde_json::Value;
const N: usize = 18;
pub type Row = [f32; N];
#[derive(Default, Clone)]
pub struct Card {
    pub land: bool,
    pub mana: u8,
    old: u8,
    tapped: bool,
    pub cost: usize,
    pips: Vec<u8>,
    body: bool,
    pub demand: [f32; 5],
}
fn channels(mask: u8) -> impl Iterator<Item = usize> {
    (0..5).filter(move |i| mask & (1 << i) != 0)
}
fn demand(f: &Features) -> [f32; 5] {
    std::array::from_fn(|i| {
        f.get(&format!("mana.{}", COLORS[i]))
            .copied()
            .unwrap_or_default()
    })
}
impl Card {
    pub fn read(o: &Object) -> Self {
        let f = cards::features(o);
        let mut c = Self {
            land: o.is_land(),
            body: o.is_creature(),
            tapped: f.contains_key("static.EntersTapped"),
            demand: demand(&f),
            ..Default::default()
        };
        if c.land {
            for (i, name) in COLORS.iter().enumerate() {
                if produces(&f, name) {
                    c.old |= 1 << i
                }
                if f.contains_key(&format!("intrinsic.output.{name}"))
                    || f.contains_key(&format!("activated.output.{name}"))
                {
                    c.mana |= 1 << i;
                }
            }
            // A restricted choice of two colors uses the same effect class
            // as an unrestricted source. Read its actual allowed color set.
            for a in o.abilities.iter() {
                if let AbilityKind::Activated(action) = &a.kind
                    && a.is_mana_ability()
                {
                    for e in action
                        .effects
                        .segments
                        .iter()
                        .flat_map(|s| &s.default_effects)
                    {
                        if let Some(add) =
                            e.downcast_ref::<ironsmith_core::AddManaOfAnyColorEffect>()
                        {
                            if let Some(colors) = &add.available_colors {
                                for (i, color) in Color::ALL.iter().enumerate() {
                                    if colors.contains(color) {
                                        c.mana |= 1 << i
                                    }
                                }
                            } else if add.available_colors_among.is_none()
                                && add.available_colors_chosen_while_drafting_named.is_none()
                                && !add.available_colors_chosen_at_deck_construction
                            {
                                c.mana = 31;
                            }
                        }
                    }
                }
            }
        } else if let Some(cost) = &o.mana_cost {
            c.cost = cost.mana_value() as usize;
            for choices in cost.pips() {
                let mut mask = 0;
                for sym in choices {
                    if let Some(i) = COLORS.iter().position(|name| format!("{sym:?}") == *name) {
                        mask |= 1 << i
                    }
                }
                if mask != 0 {
                    c.pips.push(mask)
                }
            }
        }
        c
    }
}
// Maximum bipartite matching for colored pips. A dual land is one source.
fn missing(pips: &[u8], sources: &[u8]) -> usize {
    fn add(
        i: usize,
        pips: &[u8],
        sources: &[u8],
        assigned: &mut [usize],
        seen: &mut [bool],
    ) -> bool {
        for (j, m) in sources.iter().enumerate() {
            if seen[j] || pips[i] & m == 0 {
                continue;
            }
            seen[j] = true;
            if assigned[j] == usize::MAX || add(assigned[j], pips, sources, assigned, seen) {
                assigned[j] = i;
                return true;
            }
        }
        false
    }
    let mut assigned = vec![usize::MAX; sources.len()];
    let mut n = 0;
    for i in 0..pips.len() {
        if !add(
            i,
            pips,
            sources,
            &mut assigned,
            &mut vec![false; sources.len()],
        ) {
            n += 1
        }
    }
    n
}
pub fn rows(board: &[&Card], hand: &[&Card], deck: [f32; 5], options: &[&Card]) -> Vec<(Row, f32)> {
    let mut old = [0.; 5];
    let mut have = [0.; 5];
    let mut need = [0.; 5];
    let mut now: Vec<_> = board.iter().map(|c| c.mana).collect();
    let n = now.len();
    for c in board {
        for i in channels(c.old) {
            old[i] += 1.;
        }
        for i in channels(c.mana) {
            have[i] += 1.;
        }
    }
    let mut spells = vec![];
    for &c in hand {
        if c.land {
            continue;
        }
        for &mask in &c.pips {
            for i in channels(mask) {
                need[i] += 6. / (1. + c.cost as f32);
            }
        }
        spells.push((c, missing(&c.pips, &now)));
    }
    let demand = |i: usize, supply: f32| (0.15 + need[i] + 0.025 * deck[i]) / (1. + supply * 3.);
    options
        .iter()
        .map(|&card| {
            let base = channels(card.old).map(|i| demand(i, old[i])).sum();
            let mut r = [0.; N];
            r[0] = card.tapped as u8 as f32;
            r[1] = card.mana.count_ones() as f32;
            r[2] = hand
                .iter()
                .filter(|c| c.land && c.mana == card.mana)
                .count() as f32;
            for i in channels(card.mana) {
                r[3] += demand(i, have[i]);
                r[4] += deck[i] / 20.;
                r[5] += need[i] / 4.;
                r[6] += (have[i] == 0.) as u8 as f32;
                r[7] += have[i];
            }
            now.push(card.mana);
            for &(c, before) in &spells {
                let after = missing(&c.pips, &now);
                if after < before {
                    r[8] += 1.;
                    r[9] += (after == 0) as u8 as f32;
                    r[10] += (c.cost <= n + 2) as u8 as f32;
                    r[11] += (c.cost == n + 2 && after == 0) as u8 as f32;
                }
                if after == 0 && c.cost <= n + usize::from(!card.tapped) {
                    r[12] += 1.;
                    r[13] += (c.cost == n + 1) as u8 as f32;
                    r[14] += c.body as u8 as f32;
                    r[15] += (before != 0) as u8 as f32;
                    r[16] = r[16].max(c.cost as f32);
                }
            }
            now.pop();
            r[17] = r[0] * n as f32;
            (r, base)
        })
        .collect()
}

pub struct Head {
    weights: Row,
    pub search: bool,
}
impl Head {
    pub fn parse(v: &Value) -> Result<Self, String> {
        if v["schema"] != "ironsmith-land-choice-v1" {
            return Err("unknown land policy".into());
        }
        let weights: Row =
            serde_json::from_value(v["weights"].clone()).map_err(|e| e.to_string())?;
        if weights.iter().any(|x| !x.is_finite() || x.abs() > 32.) {
            return Err("invalid land weights".into());
        }
        let head = Self {
            weights,
            search: v["search"].as_bool().ok_or("land search flag")?,
        };
        let tests: Vec<(Row, f32)> =
            serde_json::from_value(v["checks"].clone()).map_err(|e| e.to_string())?;
        if tests.len() < 3
            || tests.iter().any(|(r, s)| {
                !s.is_finite()
                    || r.iter().any(|x| !x.is_finite() || x.abs() > 1024.)
                    || (head.score(r) - s).abs() > 0.0001
            })
        {
            return Err("land ranker parity".into());
        }
        Ok(head)
    }
    fn score(&self, x: &Row) -> f32 {
        self.weights.iter().zip(x).map(|(a, b)| a * b).sum()
    }
}
pub fn choose(
    a: &Agent<'_>,
    g: &GameState,
    p: PlayerId,
    ids: &[ObjectId],
    search: bool,
) -> Option<ObjectId> {
    let Seat::Network(m) = a.seats[p.index()] else {
        return None;
    };
    let head = m.land_choice.as_ref()?;
    if ids.len() < 2 || ids.len() > 40 || search && !head.search || p != g.turn.active_player {
        return None;
    }
    let mut board = vec![];
    for &id in &g.battlefield {
        if g.is_face_down(id) {
            return None;
        }
        let o = g.object(id)?;
        if g.controller_of(o) == p && o.is_land() {
            board.push(Card::read(o))
        }
    }
    if board.len() > 3 {
        return None;
    }
    let hand = g.players[p.index()]
        .hand
        .iter()
        .map(|&id| g.object(id).map(Card::read))
        .collect::<Option<Vec<_>>>()?;
    let mut deck = [0.; 5];
    for (_, count, f) in a.lists.profiles(p.index()) {
        for (n, x) in deck.iter_mut().zip(demand(f)) {
            *n += x * count as f32;
        }
    }
    let mut options = vec![];
    for &id in ids {
        let o = g.object(id)?;
        if o.owner != p
            || o.zone
                != if search {
                    ironsmith::Zone::Library
                } else {
                    ironsmith::Zone::Hand
                }
        {
            return None;
        }
        let c = Card::read(o);
        if !c.land || c.mana == 0 {
            return None;
        }
        options.push(c);
    }
    let scores = rows(
        &board.iter().collect::<Vec<_>>(),
        &hand.iter().collect::<Vec<_>>(),
        deck,
        &options.iter().collect::<Vec<_>>(),
    );
    scores
        .iter()
        .zip(ids)
        .max_by(|((x, b), _), ((y, d), _)| {
            head.score(x)
                .total_cmp(&head.score(y))
                .then_with(|| b.total_cmp(d))
        })
        .map(|(_, id)| *id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn card(name: &str, text: &str) -> Card {
        let d =
            ironsmith_compiler_runtime::compile_to_runtime_definition(name, text, false).unwrap();
        Card::read(&cards::face(&d))
    }

    #[test]
    fn dual_is_one_restricted_source() {
        let c = card(
            "Blossoming Sands",
            "Type: Land\nThis land enters tapped.\nWhen this land enters, you gain 1 life.\n{T}: Add {G} or {W}.",
        );
        assert_eq!(c.mana, 17);
        assert_eq!(c.old, 31);
        assert!(c.tapped);
        assert_eq!(missing(&[1, 16], &[c.mana]), 1);
        assert_eq!(missing(&[1, 16], &[c.mana, 1]), 0);
        assert_eq!(missing(&[2, 16], &[c.mana, 1]), 1);
        assert_eq!(missing(&[3, 1], &[1, 2]), 0);
    }

    #[test]
    fn tapped_source_delays_one_drop() {
        let spell = Card {
            cost: 1,
            pips: vec![1],
            body: true,
            ..Default::default()
        };
        let mut tap = Card {
            land: true,
            mana: 1,
            ..Default::default()
        };
        let fast = tap.clone();
        tap.tapped = true;
        let scores = rows(&[], &[&spell, &tap, &fast], [0.; 5], &[&fast, &tap]);
        assert_eq!(scores[0].0[14], 1.);
        assert_eq!(scores[1].0[14], 0.);
        assert_eq!(scores[1].0[9], 1.);
    }

    #[test]
    fn rejects_invalid_head() {
        let mut v = json!({"schema":"ironsmith-land-choice-v1","weights":vec![0.;N],"search":false,
            "checks":vec![(vec![1.;N],0.);3]});
        assert!(Head::parse(&v).is_ok());
        v["checks"][0][1] = json!(1.);
        assert!(Head::parse(&v).is_err());
        v["checks"][0][1] = json!(0.);
        v["weights"][0] = json!(33.);
        assert!(Head::parse(&v).is_err());
    }

    #[test]
    fn learned_choice_sees_only_the_menu_own_hand_and_registered_data() {
        use crate::{
            Subtype,
            finishers::tests::{compile, land, test_model},
        };
        use ironsmith::Zone;
        let mut model = test_model("removal", "hostile-v1");
        let mut weights = [0.; N];
        weights[14] = 1.;
        model.land_choice = Some(Head {
            weights,
            search: true,
        });
        let [p, q] = [0, 1].map(PlayerId::from_index);
        let a = Agent::new([Seat::Network(&model), Seat::Teacher], 33, false);
        let blue = land("Island", Subtype::Island);
        let green = land("Forest", Subtype::Forest);
        let body = compile(
            "Elf",
            "Mana cost: {G}\nType: Creature — Elf\nPower/Toughness: 1/1",
        );
        for search in [false, true] {
            let zone = if search { Zone::Library } else { Zone::Hand };
            for swap in [false, true] {
                let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
                g.turn.active_player = p;
                let island = g.create_object_from_definition(&blue, p, zone);
                let forest = g.create_object_from_definition(&green, p, zone);
                g.create_object_from_definition(&body, p, Zone::Hand);
                let foreign =
                    g.create_object_from_definition(if swap { &green } else { &blue }, q, zone);
                g.create_object_from_definition(if swap { &body } else { &green }, q, Zone::Hand);
                let order = if swap { [&blue, &body] } else { [&body, &blue] };
                for d in order {
                    g.create_object_from_definition(d, p, Zone::Library);
                }
                let menu = if swap {
                    [island, forest]
                } else {
                    [forest, island]
                };
                assert_eq!(choose(&a, &g, p, &menu, search), Some(forest));
                assert!(choose(&a, &g, p, &[forest, foreign], search).is_none());
                assert!(choose(&a, &g, p, &menu, !search).is_none());
            }
        }
    }
}
