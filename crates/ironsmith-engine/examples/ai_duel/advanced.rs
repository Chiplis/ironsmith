//! Public combat observations for self-play, attack distillation and search.
use crate::{
    CardDefinition, GameState,
    curriculum::{creature, mana},
    mechanics,
};
use ironsmith::{ObjectId, decision::AttackerDeclaration};
use ironsmith_core::StaticAbilityId as Key;

pub const DATA: &str = "ironsmith-combat-selfplay-v1";
pub const BOARD: usize = 44;
pub const ATTACK: usize = 69;

pub fn deck(fast: bool) -> Vec<CardDefinition> {
    let mut cards = mechanics::deck(fast);
    // Replace one copy from seven creature pairs, retaining every v7 keyword.
    for (i, card, cost) in [
        (18, creature("Fencer", (2, 1)).first_strike(), 2),
        (26, creature("Fencer", (2, 1)).first_strike(), 2),
        (20, creature("Prowler", (2, 2)).menace(), 2),
        (24, creature("Prowler", (2, 2)).menace(), 2),
        (28, creature("Twin", (2, 2)).double_strike(), 3),
        (32, creature("Twin", (2, 2)).double_strike(), 3),
        (34, creature("Sentinel", (2, 2)).indestructible(), 3),
    ] {
        cards[i] = card.mana_cost(mana(cost)).build();
    }
    cards
}

pub fn extended(fast: bool) -> Vec<CardDefinition> {
    let mut cards = deck(fast);
    for (i, c, cost) in [
        (18, creature("Rampart", (1, 4)).defender(), 2),
        (20, creature("Shade", (2, 1)).shadow(), 2),
        (28, creature("Rider", (2, 2)).horsemanship(), 3),
        (36, creature("Shade", (2, 1)).shadow(), 2),
        (37, creature("Rider", (2, 2)).horsemanship(), 3),
    ] {
        cards[i] = c.mana_cost(mana(cost)).build();
    }
    cards
}

const KEYS: [Key; 11] = [
    Key::Deathtouch,
    Key::Trample,
    Key::Flying,
    Key::Reach,
    Key::Vigilance,
    Key::Lifelink,
    Key::Haste,
    Key::FirstStrike,
    Key::DoubleStrike,
    Key::Menace,
    Key::Indestructible,
];
fn encode(g: &GameState, id: ObjectId, x: &mut [f32]) {
    let obj = g.object(id).unwrap();
    let power = obj.power().unwrap_or_default() as f32;
    for (i, key) in KEYS.iter().enumerate() {
        if obj.has_static_ability_id(*key) {
            x[i] += 0.25;
        }
    }
    // Printed damage potential before blockers or interaction.
    x[11] += power
        * (if obj.has_static_ability_id(Key::DoubleStrike) {
            2.
        } else {
            1.
        })
        / 20.;
}

pub fn board(g: &GameState) -> Vec<f32> {
    let mut x = crate::duel::features(g).to_vec();
    append_keywords(g, &mut x, &[]);
    x
}

pub fn append_keywords(g: &GameState, x: &mut Vec<f32>, dead: &[ObjectId]) {
    x.resize(BOARD, 0.);
    for &id in &g.battlefield {
        let obj = g.object(id).unwrap();
        if obj.is_creature() && !dead.contains(&id) {
            let k = 20 + 12 * (g.controller_of(obj).index() ^ g.turn.active_player.index());
            encode(g, id, &mut x[k..k + 12]);
        }
    }
}

pub fn attack(
    g: &GameState,
    plan: &[AttackerDeclaration],
    prior: bool,
    base: &crate::joint::Row,
    before: &[f32],
) -> Vec<f32> {
    let mut x = base.to_vec();
    x.resize(44, 0.);
    for attacker in plan {
        encode(g, attacker.creature, &mut x[32..44]);
    }
    x.extend_from_slice(&before[20..]);
    x.push(prior as u8 as f32);
    debug_assert_eq!(x.len(), ATTACK);
    x
}

use crate::policy::Dense;
use serde_json::Value;
pub const VALUE_SCHEMA: &str = "ironsmith-keyword-board-v1";
pub const ATTACK_SCHEMA: &str = "ironsmith-keyword-attack-v1";

pub const STUDENT_SCHEMA: &str = "ironsmith-projected-value-v1";
pub struct CombatModel {
    pub student: Option<Dense>,
    pub open_decks: bool,
    pub timing: Option<crate::reserve::Timing>,
    planner: Dense,
    evaluator: Dense,
    pub lookahead: bool,
    pub joint_value: bool,
}

impl CombatModel {
    pub fn parse(data: &Value) -> Result<Self, String> {
        let student = data
            .get("student")
            .map(|s| Dense::parse(s, STUDENT_SCHEMA))
            .transpose()?;
        if student.is_some() && data["lookahead"] != false {
            return Err("student requires fast mode".into());
        }
        let open_decks = match data.get("interaction") {
            None => false,
            Some(v) if v == "open-lists-v1" && student.is_some() => true,
            _ => return Err("unrecognized interaction policy or missing student".into()),
        };
        let timing = data
            .get("timing")
            .map(crate::reserve::Timing::parse)
            .transpose()?;
        if timing.is_some() && !open_decks {
            return Err("timing needs open lists".into());
        }
        let joint_value = match data.get("joint_value") {
            None => false,
            Some(v) if v == "catalog-v1" && open_decks && student.is_some() => true,
            _ => return Err("invalid joint combat model".into()),
        };
        Ok(Self {
            joint_value,
            timing,
            open_decks,
            student,
            planner: Dense::parse(&data["planner"], ATTACK_SCHEMA)?,
            evaluator: Dense::parse(&data["evaluator"], VALUE_SCHEMA)?,
            lookahead: data["lookahead"]
                .as_bool()
                .ok_or("missing attack lookahead mode")?,
        })
    }
    pub fn probability(&self, x: &[f32]) -> f32 {
        1. / (1. + (-self.evaluator.score(x)).exp())
    }
    pub fn plan(&self, rows: &[Vec<f32>]) -> usize {
        argmax(rows.iter().map(|x| self.planner.score(x)))
    }
    // Preserve the interaction model's response estimate. The new value
    // network reads only a public projection. Reference attack logits to the
    // best plan so a constant output offset cannot change the mixture.
    pub fn combine(
        &self,
        rows: &[Vec<f32>],
        estimates: &[Vec<f32>],
        prior: &[f32],
        best: usize,
    ) -> usize {
        let anchor = self.planner.score(&rows[best]);
        argmax(rows.iter().enumerate().map(|(i, row)| {
            let p = prior[i];
            if p >= 1. {
                return 2. + if i == best { 0.03 } else { 0. };
            }
            let change = (self.planner.score(row) - anchor) / 4.;
            let value = self.evaluator.score(&estimates[i][..BOARD]) + change.max(-3.);
            0.55 * p + 0.45 / (1. + (-value).exp()) + if i == best { 0.03 } else { 0. }
        }))
    }
    pub fn frozen_projection(&self, prior: usize, rows: &[Vec<f32>]) -> usize {
        Self::projected_pick(&self.evaluator, prior, rows)
    }
    pub fn projected_pick(student: &Dense, prior: usize, rows: &[Vec<f32>]) -> usize {
        argmax(rows.iter().enumerate().map(|(i, x)| {
            let p = if x[BOARD] > 0. {
                2.
            } else {
                1. / (1. + (-student.score(&x[..BOARD])).exp())
            };
            p + if i == prior { 0.03 } else { 0. }
        }))
    }
    pub fn search(&self, prior: usize, results: &[(Vec<f32>, Option<f32>)]) -> usize {
        argmax(results.iter().enumerate().map(|(i, (board, terminal))| {
            let p = match *terminal {
                Some(1.) => 2.,
                Some(0.) => -1.,
                Some(draw) => draw,
                None => 1. / (1. + (-self.evaluator.score(board)).exp()),
            };
            // Within 3 percentage points keep the new planner's preference.
            p + if i == prior { 0.03 } else { 0. }
        }))
    }
}

fn argmax(scores: impl Iterator<Item = f32>) -> usize {
    let mut best = (0, f32::NEG_INFINITY);
    for (i, score) in scores.enumerate() {
        if score > best.1 {
            best = (i, score);
        }
    }
    best.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{PlayerId, Zone};
    use serde_json::json;

    #[test]
    fn observations_are_public_and_relative_to_the_active_seat() {
        let cards = deck(true);
        let [a, b] = [0, 1].map(PlayerId::from_index);
        let view = |hidden: usize| {
            let mut game = GameState::new(vec!["A".into(), "B".into()], 20);
            game.create_object_from_definition(&cards[hidden], b, Zone::Hand);
            game.create_object_from_definition(&cards[hidden], b, Zone::Library);
            let id = game.create_object_from_definition(&cards[28], a, Zone::Battlefield);
            game.create_object_from_definition(&cards[34], b, Zone::Battlefield);
            let x = board(&game);
            assert_eq!(x.len(), BOARD);
            assert_eq!((x[28], x[31], x[42]), (0.25, 0.2, 0.25));
            let plan = AttackerDeclaration {
                creature: id,
                target: ironsmith::combat_state::AttackTarget::Player(b),
            };
            let row = attack(&game, &[plan], true, &[0.; 32], &x);
            assert_eq!((row[40], row[43], row[68]), (0.25, 0.2, 1.));
            game.turn.active_player = b;
            let y = board(&game);
            assert_eq!(x[20..32], y[32..44]);
            assert_eq!(x[32..44], y[20..32]);
            (x, row)
        };
        assert_eq!(view(18), view(20));
    }

    #[test]
    fn joint_ranking_uses_public_value_and_preserves_lethal() {
        let net = |schema: &str, width: usize| {
            json!({"schema":schema,"input":vec![vec![0.;width];32],
            "bias":([0.;32]),"output":([0.;32]),"checks":[[vec![0.;width],0.]]})
        };
        let mut data = json!({"planner":net(ATTACK_SCHEMA,ATTACK),"evaluator":net(VALUE_SCHEMA,BOARD),
            "student":net(STUDENT_SCHEMA,BOARD),"lookahead":false,"joint_value":"catalog-v1"});
        assert!(CombatModel::parse(&data).is_err());
        data["interaction"] = json!("open-lists-v1");
        data["evaluator"]["input"][0][0] = json!(1.);
        data["evaluator"]["output"][0] = json!(1.);
        data["evaluator"]["input_limit"] = json!(6.);
        let model = CombatModel::parse(&data).unwrap();
        assert!(model.joint_value);
        let rows = vec![vec![0.; ATTACK]; 2];
        let mut after = vec![vec![0.; BOARD + 1]; 2];
        assert_eq!(model.combine(&rows, &after, &[0.5, 0.5], 0), 0);
        after[1][0] = 1000.;
        assert_eq!(model.evaluator.score(&after[1][..BOARD]), 6.);
        assert_eq!(model.combine(&rows, &after, &[0.5, 0.5], 0), 1);
        assert_eq!(model.combine(&rows, &after, &[2., 0.9], 0), 0);
        data["evaluator"]["input_limit"] = json!(0.);
        assert!(CombatModel::parse(&data).is_err());
        data["evaluator"]
            .as_object_mut()
            .unwrap()
            .remove("input_limit");
        data.as_object_mut().unwrap().remove("joint_value");
        let old = CombatModel::parse(&data).unwrap();
        assert!(!old.joint_value);
        assert_eq!(old.evaluator.score(&after[1][..BOARD]), 1000.);
    }

    #[test]
    fn attack_search_prefers_wins_and_keeps_the_planner_on_ties() {
        let net = |schema: &str, n| {
            json!({"schema":schema,"input":vec![vec![0.;n];32],
            "bias":([0.;32]),"output":([0.;32]),"checks":[[vec![0.;n],0.]]})
        };
        let mut data = json!({"planner":net(ATTACK_SCHEMA,ATTACK),"evaluator":net(VALUE_SCHEMA,BOARD),"lookahead":true});
        let head = CombatModel::parse(&data).unwrap();
        let after = |result| (vec![0.; BOARD], result);
        assert_eq!(head.search(1, &[after(None), after(None)]), 1);
        assert_eq!(head.search(1, &[after(Some(1.)), after(None)]), 0);
        assert_eq!(head.search(0, &[after(Some(0.)), after(None)]), 1);
        data["student"] = net(STUDENT_SCHEMA, BOARD);
        assert!(CombatModel::parse(&data).is_err());
        data["lookahead"] = json!(false);
        let student = CombatModel::parse(&data).unwrap().student.unwrap();
        let mut rows = vec![vec![0.; BOARD + 1]; 2];
        assert_eq!(CombatModel::projected_pick(&student, 1, &rows), 1);
        rows[0][BOARD] = 1.;
        assert_eq!(CombatModel::projected_pick(&student, 1, &rows), 0);
        data["planner"]["checks"][0][1] = json!(10.);
        assert!(CombatModel::parse(&data).is_err());
        data["planner"] = net(ATTACK_SCHEMA, BOARD);
        assert!(CombatModel::parse(&data).is_err());
    }
}
