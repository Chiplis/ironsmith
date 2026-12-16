//! Learn whether to take a second validated answer instead of the v13 default.
//! The trace stores numeric observations only. A probe changes exactly one choice.
use crate::{Agent, GameState, PlayerId, Seat, Zone, cards, fallback, policy::Dense};
use ironsmith::{ObjectId, decisions::context::*, game_state::Target};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub const SCHEMA: &str = "ironsmith-prompt-delta-v1";
pub const WIDTH: usize = 64;
const KINDS: [&str; 6] = [
    "boolean",
    "options",
    "targets",
    "objects",
    "partition",
    "number",
];

pub struct Head {
    net: Dense,
    supported: Vec<String>,
}
impl Head {
    pub fn parse(data: &Value) -> Result<Self, String> {
        let supported: Vec<String> =
            serde_json::from_value(data["kinds"].clone()).map_err(|e| e.to_string())?;
        if supported.is_empty() || supported.iter().any(|s| !KINDS.contains(&s.as_str())) {
            return Err("invalid prompt categories".into());
        }
        Ok(Self {
            net: Dense::parse(data, SCHEMA)?,
            supported,
        })
    }
}

#[derive(Default, Clone)]
pub struct Trace {
    pub impact: bool,
    pub impact_turn: [Option<u32>; 2],
    pub trace: bool,
    pub line: Option<crate::coach::Line>,
    pub burn: bool,
    pub strategy: bool,
    pub snapshots: Vec<(u32, usize, Vec<f32>)>,
    pub choices_seen: [u32; 2],
    pub probe: usize,
    pub turn: u32,
    // Per seat and kind: all, fallback, two candidates, neural, chose second.
    pub counts: [BTreeMap<&'static str, [u32; 5]>; 2],
    pub menus: Vec<Value>,
    pub cancelled: usize,
    pub material: Vec<(u32, f32)>,
}
impl Trace {
    pub fn record_strategy(&mut self, mut menu: Value) -> bool {
        let take = if let Some(line) = &mut self.line {
            let Some(take) = line.decide(&menu) else {
                return false;
            };
            take
        } else {
            self.probe == self.menus.len() + 1
        };
        menu["alt"] = json!(take);
        if self.line.as_ref().is_none_or(|l| l.expected.is_none()) {
            self.menus.push(menu);
        }
        take
    }
    pub fn count(&mut self, p: PlayerId, kind: &'static str, generic: bool) {
        if !self.trace {
            return;
        }
        let c = self.counts[p.index()].entry(kind).or_default();
        c[0] += 1;
        c[1] += generic as u32;
    }

    pub fn snapshot(&mut self, g: &GameState) {
        if !self.trace || self.turn == g.turn.turn_number {
            return;
        }
        self.turn = g.turn.turn_number;
        let side = |i: usize| {
            let p = &g.players[i];
            let mut value = p.life as f32 * 0.25 + p.hand.len() as f32;
            for &id in &g.battlefield {
                let Some(o) = g.object(id) else { continue };
                if g.controller_of(o).index() != i {
                    continue;
                }
                value += if o.is_land() {
                    0.65
                } else if o.is_creature() {
                    0.8 + 0.25 * g.calculated_power(id).unwrap_or(0).max(0) as f32
                        + 0.15 * g.calculated_toughness(id).unwrap_or(0).max(0) as f32
                } else {
                    1.0
                };
            }
            value
        };
        self.material.push((self.turn, side(0) - side(1)));
    }
}

#[derive(Default)]
pub struct Choice {
    pub size: usize,
    pub text: String,
    pub targets: Vec<Target>,
}
impl Choice {
    pub fn objects(ids: &[ObjectId]) -> Self {
        Self {
            size: ids.len(),
            targets: ids.iter().copied().map(Target::Object).collect(),
            ..Default::default()
        }
    }
    pub fn amount(n: usize) -> Self {
        Self {
            size: n,
            ..Default::default()
        }
    }
    fn encode(&self, g: &GameState, p: PlayerId, x: &mut [f32]) {
        x[0] = self.size.min(10) as f32 / 4.;
        for t in &self.targets {
            match *t {
                Target::Player(id) => x[if id == p { 1 } else { 2 }] += 1.,
                Target::Object(id) => {
                    let Some(o) = g.object(id) else { continue };
                    // No identities from a hidden library or an opposing hand.
                    if !(matches!(o.zone, Zone::Battlefield | Zone::Graveyard | Zone::Stack)
                        || (o.zone == Zone::Hand && o.owner == p))
                    {
                        continue;
                    }
                    x[if g.controller_of(o) == p { 3 } else { 4 }] += 1.;
                    x[5] += o.is_land() as u8 as f32;
                    x[6] += o.is_creature() as u8 as f32;
                    x[7] += o.power().unwrap_or_default() as f32 / 5.;
                    x[8] += o.toughness().unwrap_or_default() as f32 / 5.;
                    x[9] += o.mana_cost.as_ref().map_or(0, |c| c.mana_value()) as f32 / 5.;
                    x[10] += g.is_tapped(id) as u8 as f32;
                }
            }
        }
        let lower = self.text.to_ascii_lowercase();
        for (i, word) in [
            "pay", "draw", "life", "cancel", "mana", "decline", "counter", "land",
        ]
        .iter()
        .enumerate()
        {
            x[11 + i] = lower.contains(word) as u8 as f32;
        }
    }
}

fn observation(
    g: &GameState,
    p: PlayerId,
    src: Option<ObjectId>,
    kind: &str,
    desc: &str,
    choices: [Choice; 2],
) -> [f32; WIDTH] {
    let mut x = [0.; WIDTH];
    for (i, k) in KINDS.iter().enumerate() {
        x[i] = (*k == kind) as u8 as f32;
    }
    let seat = p.index();
    for (i, player) in [seat, seat ^ 1].into_iter().enumerate() {
        x[7 + i] = g.players[player].life as f32 / 20.;
        x[9 + i] = g.players[player].hand.len() as f32 / 7.;
        x[11 + i] = crate::interaction::mana_up(g, player) as f32 / 6.;
    }
    x[13] = (p == g.turn.active_player) as u8 as f32;
    let text = desc.to_ascii_lowercase();
    for (i, word) in [
        "pay",
        "life",
        "draw",
        "discard",
        "sacrifice",
        "search",
        "return",
    ]
    .iter()
    .enumerate()
    {
        x[14 + i] = text.contains(word) as u8 as f32;
    }
    if let Some(o) = src.and_then(|id| g.object(id))
        && (matches!(o.zone, Zone::Battlefield | Zone::Graveyard | Zone::Stack)
            || (o.owner == p && o.zone == Zone::Hand))
    {
        let profile = cards::features(o);
        for (i, word) in ["damage", "destroy", "draw", "counter", "stat_change"]
            .iter()
            .enumerate()
        {
            x[21 + i] = profile
                .keys()
                .any(|k| k.to_ascii_lowercase().contains(word)) as u8
                as f32;
        }
    }
    choices[0].encode(g, p, &mut x[26..45]);
    choices[1].encode(g, p, &mut x[45..]);
    x.map(|v| v.clamp(-4., 4.))
}

impl Agent<'_> {
    pub fn compare(
        &mut self,
        g: &GameState,
        p: PlayerId,
        src: Option<ObjectId>,
        kind: &'static str,
        desc: &str,
        answers: Option<[Choice; 2]>,
    ) -> bool {
        let seat = p.index();
        let head = match self.seats[seat] {
            Seat::Network(m) => m.prompts.as_ref(),
            _ => None,
        };
        let active = head.filter(|h| h.supported.iter().any(|s| s == kind));
        let Some(answers) = answers else {
            self.prompts.count(p, kind, true);
            return false;
        };
        if !self.prompts.trace && active.is_none() {
            return false;
        }
        let row = observation(g, p, src, kind, desc, answers);
        let policy = active.is_some_and(|h| h.net.score(&row) > 0.);
        // Strategic probes must never flip a routine prompt on the way.
        if self.prompts.burn
            || self.prompts.impact
            || (self.prompts.strategy && self.prompts.line.is_none())
        {
            return policy;
        }
        let intervention = self.prompts.probe == self.prompts.menus.len() + 1;
        let second = policy ^ intervention;
        if self.prompts.trace {
            self.prompts.count(p, kind, active.is_none());
            let c = self.prompts.counts[seat].entry(kind).or_default();
            c[2] += 1;
            c[3] += active.is_some() as u32;
            c[4] += second as u32;
            self.prompts.menus.push(json!({"p":seat,"kind":kind,"row":row.as_slice(),"alt":second,"turn":g.turn.turn_number}));
        }
        second
    }

    pub fn generic_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        let base = fallback::targets(c);
        let mut other = c.clone();
        for r in &mut other.requirements {
            r.legal_targets.reverse();
            if r.min_targets == 0 && r.max_targets != Some(0) && !r.legal_targets.is_empty() {
                r.min_targets = 1
            }
        }
        let alt = fallback::targets(&other)
            .filter(|t| ironsmith::targeting::validate_flat_target_assignment(&c.requirements, t));
        let choices = base
            .as_ref()
            .zip(alt.as_ref())
            .filter(|(a, b)| a != b)
            .map(|(a, b)| {
                [a, b].map(|t| Choice {
                    size: t.len(),
                    targets: t.clone(),
                    ..Default::default()
                })
            });
        let take = self.compare(g, c.player, Some(c.source), "targets", "", choices);
        self.checked(if take { alt } else { base }, "targets")
    }

    pub fn generic_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let base = fallback::objects(g, c);
        let mut other = c.clone();
        other.candidates.reverse();
        if c.min == 0 && c.max != Some(0) {
            other.min = 1
        }
        let alt = fallback::objects(g, &other);
        let choices = base
            .as_ref()
            .zip(alt.as_ref())
            .filter(|(a, b)| a != b)
            .map(|(a, b)| [Choice::objects(a), Choice::objects(b)]);
        let take = self.compare(g, c.player, c.source, "objects", &c.description, choices);
        self.checked(if take { alt } else { base }, "objects")
    }

    pub fn generic_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        let base = fallback::options(c);
        let mut other = c.clone();
        other.options.reverse();
        if other.min == 0 {
            other.min = 1
        }
        let alt = fallback::options(&other);
        let choices = base
            .as_ref()
            .zip(alt.as_ref())
            .filter(|(a, b)| a != b)
            .map(|(a, b)| {
                [a, b].map(|ids| {
                    let mut v = Choice::amount(ids.len());
                    for id in ids {
                        if let Some(o) = c.options.iter().find(|o| o.index == *id) {
                            v.text.push_str(&o.description);
                            if let Some(id) = o.object_id {
                                v.targets.push(Target::Object(id))
                            }
                        }
                    }
                    v
                })
            });
        if choices.is_some()
            && let (Some(first), Some(other)) = (&base, &alt)
            && let Some(answer) = self.payments.alternative(c.player, first, other)
        {
            self.prompts.count(c.player, "payment_retry", false);
            return answer;
        }
        let take = self.compare(g, c.player, c.source, "options", &c.description, choices);
        if let Some(answer) = if take { &alt } else { &base } {
            self.payments.remember(c.player, answer)
        }
        self.checked(if take { alt } else { base }, "options")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::policy::{Model, SPELL_SCHEMA};
    use ironsmith::decision::DecisionMaker;

    fn test_policy() -> Value {
        let mut row = vec![0.; WIDTH];
        row[0] = 1.;
        let mut w = vec![vec![0.; WIDTH]; 32];
        w[0][0] = 1.;
        let mut out = vec![0.; 32];
        out[0] = 1.;
        json!({"schema":SPELL_SCHEMA,"input":([[0.;28];32]),"bias":([0.;32]),"output":([0.;32]),
            "checks":[[([0.;28]),0.]],"prompts":{"schema":SCHEMA,"kinds":["boolean"],"input":w,
            "bias":([0.;32]),"output":out,"checks":[[row,1.]]}})
    }

    #[test]
    fn neural_decisions_are_seat_specific_and_respect_legality() {
        let mut data = test_policy();
        let net = Model::parse(&data).unwrap();
        let mut agent = Agent::new([Seat::Network(&net), Seat::Teacher], 0, false);
        agent.prompts.trace = true;
        let g = GameState::new(vec!["a".into(), "b".into()], 20);
        let mut c = BooleanContext::new(PlayerId::from_index(0), None, "draw");
        assert!(agent.decide_boolean(&g, &c));
        c.can_accept = false;
        assert!(!agent.decide_boolean(&g, &c));
        c.player = PlayerId::from_index(1);
        c.can_accept = true;
        assert!(!agent.decide_boolean(&g, &c));
        assert_eq!(agent.prompts.counts[0]["boolean"], [2, 1, 1, 1, 1]);
        assert_eq!(agent.prompts.counts[1]["boolean"], [1, 1, 1, 0, 0]);
        data["prompts"]["kinds"] = json!(["unknown"]);
        assert!(Model::parse(&data).is_err());
        data["prompts"]["kinds"] = json!(["boolean"]);
        data["prompts"]["checks"][0][1] = json!(2.);
        assert!(Model::parse(&data).is_err());
    }

    #[test]
    fn strategic_probe_cannot_change_a_prompt() {
        let g = GameState::new(vec!["a".into(), "b".into()], 20);
        let mut agent = Agent::new([Seat::Teacher; 2], 0, false);
        agent.prompts.trace = true;
        agent.prompts.strategy = true;
        agent.prompts.probe = 1;
        let ctx = BooleanContext::new(PlayerId::from_index(0), None, "optional");
        assert!(!agent.decide_boolean(&g, &ctx));
        assert!(agent.prompts.menus.is_empty());
    }

    #[test]
    fn probe_changes_one_answer_and_never_selects_an_illegal_option() {
        let g = GameState::new(vec!["a".into(), "b".into()], 20);
        let mut agent = Agent::new([Seat::Teacher; 2], 0, false);
        agent.prompts.trace = true;
        agent.prompts.probe = 2;
        let c = SelectOptionsContext::new(
            PlayerId::from_index(0),
            None,
            "test",
            vec![
                SelectableOption::new(2, "a"),
                SelectableOption::new(7, "b"),
                SelectableOption::with_legality(8, "c", false),
            ],
            1,
            1,
        );
        let answers: Vec<_> = (0..3).map(|_| agent.decide_options(&g, &c)).collect();
        assert_eq!(answers, vec![vec![2], vec![7], vec![2]]);
        assert_eq!(agent.prompts.counts[0]["options"], [3, 3, 3, 0, 1]);
    }

    #[test]
    fn prompt_rows_do_not_read_an_opposing_hand_or_hidden_library() {
        let cards = crate::deck(true);
        let [a, b] = [0, 1].map(PlayerId::from_index);
        let encode = |which: usize| {
            let mut g = GameState::new(vec!["a".into(), "b".into()], 20);
            let hidden = g.create_object_from_definition(&cards[which], b, Zone::Hand);
            let top = g.create_object_from_definition(&cards[which], a, Zone::Library);
            observation(
                &g,
                a,
                Some(hidden),
                "objects",
                "choose",
                [Choice::objects(&[hidden]), Choice::objects(&[top])],
            )
        };
        assert_eq!(encode(0), encode(17));
    }
}
