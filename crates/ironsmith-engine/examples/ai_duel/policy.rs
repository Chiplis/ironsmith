//! Portable scoring of one legal alternative. Exported by train.py.
use serde_json::Value;

pub const OPPONENT_SCHEMA: &str = "ironsmith-block-response-v1";
pub const SCHEMA: &str = "ironsmith-duel-v1";
pub const SPELL_SCHEMA: &str = "ironsmith-duel-spells-v3";
pub type Row = [f32; 28];
const WIDTH: usize = 32;
pub struct Dense {
    input: [Vec<f32>; WIDTH],
    bias: [f32; WIDTH],
    output: [f32; WIDTH],
}

impl Dense {
    pub fn score(&self, row: &[f32]) -> f32 {
        self.input
            .iter()
            .enumerate()
            .map(|(i, weights)| {
                let z = weights
                    .iter()
                    .zip(row)
                    .fold(self.bias[i], |z, (w, x)| z + w * x);
                z.max(0.) * self.output[i]
            })
            .sum()
    }

    pub(crate) fn parse(data: &Value, schema: &str) -> Result<Self, String> {
        if data["schema"] != schema {
            return Err(format!("expected {schema} weights"));
        }
        let model = Self {
            input: serde_json::from_value(data["input"].clone()).map_err(|e| e.to_string())?,
            bias: serde_json::from_value(data["bias"].clone()).map_err(|e| e.to_string())?,
            output: serde_json::from_value(data["output"].clone()).map_err(|e| e.to_string())?,
        };
        let n = match schema {
            crate::prompts::SCHEMA => crate::prompts::WIDTH,
            CARD_SCHEMA => 28 + card_columns(data)?.len(),
            crate::reserve::MANA_SCHEMA => crate::reserve::MANA,
            crate::reserve::RISK_SCHEMA => crate::reserve::RISK,
            SPELL_SCHEMA => 28,
            crate::advanced::STUDENT_SCHEMA | crate::advanced::VALUE_SCHEMA => {
                crate::advanced::BOARD
            }
            crate::advanced::ATTACK_SCHEMA => crate::advanced::ATTACK,
            crate::curriculum::SCHEMA => crate::curriculum::FEATURES,
            crate::joint::SCHEMA | OPPONENT_SCHEMA => crate::joint::FEATURES,
            _ => 20,
        };
        if model.input.iter().any(|row| row.len() != n) {
            return Err(format!("expected {n} features"));
        }
        if !model
            .input
            .iter()
            .flatten()
            .chain(&model.bias)
            .chain(&model.output)
            .all(|v| v.is_finite())
        {
            return Err("non-finite weights".into());
        }
        // Fail before dealing if the Python and native inference paths disagree.
        let checks: Vec<(Vec<f32>, f32)> =
            serde_json::from_value(data["checks"].clone()).map_err(|e| e.to_string())?;
        if checks.is_empty()
            || checks.iter().any(|(row, expected)| {
                if row.len() != n {
                    return true;
                }
                let actual = model.score(row);
                !actual.is_finite()
                    || !expected.is_finite()
                    || (actual - expected).abs() > 1e-4 * (1. + expected.abs())
            })
        {
            return Err("model failed inference parity checks".into());
        }
        Ok(model)
    }
}

pub const CARD_SCHEMA: &str = "ironsmith-card-priority-v1";
fn card_columns(data: &Value) -> Result<Vec<String>, String> {
    if data["features"] != crate::cards::SCHEMA {
        return Err("unknown card feature schema".into());
    }
    let cols: Vec<String> =
        serde_json::from_value(data["columns"].clone()).map_err(|e| e.to_string())?;
    if cols.is_empty()
        || cols.iter().any(|s| s.trim().is_empty())
        || cols.windows(2).any(|w| w[0] >= w[1])
    {
        return Err("expected sorted unique card columns".into());
    }
    Ok(cols)
}

pub struct CardPolicy {
    columns: Vec<String>,
    net: Dense,
}
impl CardPolicy {
    fn parse(data: &Value) -> Result<Self, String> {
        Ok(Self {
            columns: card_columns(data)?,
            net: Dense::parse(data, CARD_SCHEMA)?,
        })
    }
    pub fn score(&self, row: &Row, features: &crate::cards::Features) -> f32 {
        let mut x = Vec::with_capacity(row.len() + self.columns.len());
        x.extend_from_slice(row);
        x.extend(
            self.columns
                .iter()
                .map(|k| features.get(k).copied().unwrap_or_default()),
        );
        self.net.score(&x)
    }
}

pub struct Model {
    pub prompts: Option<crate::prompts::Head>,
    pub cards: Option<CardPolicy>,
    policy: Dense,
    pub mechanics: Option<Dense>,
    pub combat: Option<crate::advanced::CombatModel>,
    pub value: Option<Dense>,
    pub plans: Option<Dense>,
    pub opponent: Option<Dense>,
    pub reply_weight: f32,
}

impl Model {
    pub fn score(&self, row: &Row) -> f32 {
        self.policy.score(row)
    }

    pub fn supports_spells(&self) -> bool {
        self.policy.input[0].len() == 28
    }

    pub fn load(path: &str) -> Result<Self, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
        let data: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        Self::parse(&data)
    }

    pub(crate) fn parse(data: &Value) -> Result<Self, String> {
        let (policy, value) = if data["schema"] == "ironsmith-duel-v2" {
            (
                &data["policy"],
                Some(Dense::parse(&data["value"], crate::duel::VALUE_SCHEMA)?),
            )
        } else {
            (data, None)
        };
        let schema = if policy["schema"] == SPELL_SCHEMA {
            SPELL_SCHEMA
        } else {
            SCHEMA
        };
        let opponent = data
            .get("opponent")
            .map(|p| Dense::parse(p, OPPONENT_SCHEMA))
            .transpose()?;
        let reply_weight = match data.get("reply_weight") {
            Some(w) => w
                .as_f64()
                .filter(|x| (0.0..=1.0).contains(x))
                .ok_or("invalid reply weight")? as f32,
            None => 0.,
        };
        if (opponent.is_some() || reply_weight > 0.)
            && (value.is_none() || policy.get("plans").is_none())
        {
            return Err("extended search requires plans and value".into());
        }
        let mechanics = data
            .get("mechanics")
            .map(|m| Dense::parse(m, crate::curriculum::SCHEMA))
            .transpose()?;
        if mechanics.is_some() && schema != SPELL_SCHEMA {
            return Err("mechanics needs a spell-trained policy".into());
        }
        let combat = data
            .get("combat")
            .map(crate::advanced::CombatModel::parse)
            .transpose()?;
        if combat.is_some()
            && (mechanics.is_none() || policy.get("plans").is_none() || value.is_some())
        {
            return Err("keyword attacks need a standalone coordinated mechanics policy".into());
        }
        let cards = data
            .get("card_priority")
            .map(CardPolicy::parse)
            .transpose()?;
        if cards.is_some() && schema != SPELL_SCHEMA {
            return Err("card priority needs a spell policy".into());
        }
        Ok(Self {
            prompts: data
                .get("prompts")
                .map(crate::prompts::Head::parse)
                .transpose()?,
            cards,
            combat,
            mechanics,
            opponent,
            reply_weight,
            policy: Dense::parse(policy, schema)?,
            plans: policy
                .get("plans")
                .map(|p| Dense::parse(p, crate::joint::SCHEMA))
                .transpose()?,
            value,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn plan_weights_are_optional_but_must_match_schema_and_probes() {
        let mut policy = json!({"schema":SPELL_SCHEMA, "input":([[0.;28];WIDTH]),
            "bias":([0.;WIDTH]), "output":([0.;WIDTH]), "checks":[[([0.;28]),0.]]});
        assert!(Model::parse(&policy).unwrap().plans.is_none());
        policy["mechanics"] = json!({"schema":crate::curriculum::SCHEMA, "input":([[0.;24];WIDTH]),
            "bias":([0.;WIDTH]), "output":([0.;WIDTH]), "checks":[[([0.;24]),0.]]});
        assert!(Model::parse(&policy).unwrap().mechanics.is_some());
        policy["mechanics"]["checks"][0][1] = json!(1.);
        assert!(Model::parse(&policy).is_err());
        policy.as_object_mut().unwrap().remove("mechanics");
        policy["plans"] = policy.clone();
        assert!(Model::parse(&policy).is_err());
        let n = crate::joint::FEATURES;
        policy["plans"]["schema"] = json!(crate::joint::SCHEMA);
        assert!(Model::parse(&policy).is_err());
        policy["plans"]["input"] = json!(vec![vec![0.; n]; WIDTH]);
        policy["plans"]["checks"] = json!([[vec![0.; n], 0.]]);
        assert!(Model::parse(&policy).unwrap().plans.is_some());
        policy["plans"]["checks"][0][1] = json!(1.);
        assert!(Model::parse(&policy).is_err());
    }

    #[test]
    fn extended_search_requires_valid_weights_and_a_coordinated_bundle() {
        let net = |schema: &str, n: usize| {
            json!({"schema":schema, "input":vec![vec![0.;n];WIDTH],
            "bias":([0.;WIDTH]), "output":([0.;WIDTH]), "checks":[[vec![0.;n],0.]]})
        };
        let mut bundle = json!({"schema":"ironsmith-duel-v2", "value":net(crate::duel::VALUE_SCHEMA,20),
            "policy":net(SPELL_SCHEMA,28), "opponent":net(OPPONENT_SCHEMA,32), "reply_weight":0.5});
        assert!(Model::parse(&bundle).is_err());
        bundle["policy"]["plans"] = net(crate::joint::SCHEMA, 32);
        assert_eq!(Model::parse(&bundle).unwrap().reply_weight, 0.5);
        for invalid in [json!(-0.1), json!(1.1), json!("1")] {
            bundle["reply_weight"] = invalid;
            assert!(Model::parse(&bundle).is_err());
        }
        bundle["reply_weight"] = json!(0.);
        bundle["opponent"] = net(crate::joint::SCHEMA, 32);
        assert!(Model::parse(&bundle).is_err());
    }

    #[test]
    fn value_weights_require_the_right_schema_and_matching_probes() {
        let mut bundle = json!({"schema":"ironsmith-duel-v2"});
        for (name, schema) in [("policy", SCHEMA), ("value", crate::duel::VALUE_SCHEMA)] {
            bundle[name] = json!({"schema":schema,"input":([[0.;20];WIDTH]),"bias":([0.;WIDTH]),"output":([0.;WIDTH]),"checks":[[([0.;20]),0.]]});
        }
        assert!(Model::parse(&bundle).unwrap().value.is_some());
        bundle["value"]["checks"][0][1] = json!(0.2);
        assert!(Model::parse(&bundle).is_err());
        bundle["value"] = bundle["policy"].clone();
        assert!(Model::parse(&bundle).is_err());
    }
}
