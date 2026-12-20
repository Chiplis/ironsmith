//! Stateful, two-seat inference using the exact policy and combat planner from training.
#![allow(dead_code)]
include!("shared.rs");
pub use forge::{ForgeController, Profile as ForgeProfile};

#[path = "cantrip/guide.rs"]
mod guide;
#[path = "cantrip/guide_value.rs"]
mod guide_value;

use ironsmith::{
    TurnRunner,
    decision::{AttackerDeclaration, BlockerDeclaration},
    decisions::context::{AttackersContext, BlockersContext},
};
use std::sync::OnceLock;

pub struct Opponent {
    agent: Agent<'static>,
    turn: Option<u32>,
    guide: Option<guide::Guide>,
    forge_search: Option<([forge::DeckStats; 2], [u32; 3])>,
}

impl Opponent {
    pub const DEFAULT_DIFFICULTY: &'static str = "guide-long";

    pub fn new(decks: [&[CardDefinition]; 2]) -> Result<Self, String> {
        Self::with_difficulty(decks, Self::DEFAULT_DIFFICULTY)
    }

    pub fn with_difficulty(
        decks: [&[CardDefinition]; 2],
        difficulty: &str,
    ) -> Result<Self, String> {
        let simulate = difficulty == "forge-simulation";
        if let Some(profile) = forge::Profile::parse(if simulate { "forge" } else { difficulty }) {
            let mut agent = Agent::new([Seat::Forge(profile); 2], 0, false);
            agent.spells = true;
            agent.lists = interaction::Lists::new(decks);
            for (seat, deck) in agent.forge.iter_mut().zip(decks) {
                seat.register_deck(deck);
            }
            return Ok(Self {
                agent,
                turn: None,
                guide: None,
                forge_search: simulate.then(|| (decks.map(forge::DeckStats::from_deck), [0; 3])),
            });
        }
        static CLASSIC: OnceLock<Result<Model, String>> = OnceLock::new();
        static CURRENT: OnceLock<Result<Model, String>> = OnceLock::new();
        static PILOT: OnceLock<Result<Model, String>> = OnceLock::new();
        static STUDY_73: OnceLock<Result<Model, String>> = OnceLock::new();
        static STUDY_74: OnceLock<Result<Model, String>> = OnceLock::new();
        static STUDY_84: OnceLock<Result<Model, String>> = OnceLock::new();
        static SEARCH_95: OnceLock<Result<Model, String>> = OnceLock::new();
        static DIRECT_115: OnceLock<Result<Model, String>> = OnceLock::new();
        // The guide compares alternatives against the frozen direct pilot.
        // Its search state is per match, even when the weights are shared.
        let guide = matches!(difficulty, "guide-long" | "ace" | "basilisk")
            .then(|| guide::Guide::named(decks, difficulty))
            .transpose()?;
        let difficulty = if guide.is_some() { "v115" } else { difficulty };
        let budget = match difficulty {
            "classic" => None,
            "fast" | "pilot" | "study73" | "study74" | "study84" | "v115" => Some(0),
            "strong" | "search95" => Some(4),
            "expert" => Some(12),
            _ => return Err("Unknown duel AI difficulty".into()),
        };
        let slot = match difficulty {
            "classic" => &CLASSIC,
            "pilot" => &PILOT,
            "study73" => &STUDY_73,
            "study74" => &STUDY_74,
            "study84" => &STUDY_84,
            "search95" => &SEARCH_95,
            "v115" => &DIRECT_115,
            _ => &CURRENT,
        };
        let model = slot
            .get_or_init(|| {
                let mut data: serde_json::Value = serde_json::from_slice(include_bytes!(
                    "../../../ironsmith-duel-ai/duel-v18.json"
                ))
                .map_err(|e| e.to_string())?;
                if budget.is_some() {
                    data["planner"] = serde_json::from_slice(include_bytes!(
                        "../../../ironsmith-duel-ai/duel-v24-planner.json"
                    ))
                    .map_err(|e| e.to_string())?;
                }
                if matches!(
                    difficulty,
                    "pilot" | "study73" | "study74" | "study84" | "search95" | "v115"
                ) {
                    let patch: serde_json::Value = serde_json::from_slice(include_bytes!(
                        "../../../ironsmith-duel-ai/duel-v27-pilot.json"
                    ))
                    .map_err(|e| e.to_string())?;
                    if patch["outcome_version"] != 27 {
                        return Err("wrong pilot checkpoint".into());
                    }
                    for key in ["opening", "impact", "sequences", "outcome_version"] {
                        data[key] = patch[key].clone();
                    }
                }
                // The study pilots inherit v27. Never share a cached model between
                // checkpoints: the order games are started must not affect play.
                if matches!(
                    difficulty,
                    "study73" | "study74" | "study84" | "search95" | "v115"
                ) {
                    let patch: serde_json::Value = serde_json::from_slice(include_bytes!(
                        "../../../ironsmith-duel-ai/duel-v73-study.json"
                    ))
                    .map_err(|e| e.to_string())?;
                    if patch["outcome_version"] != 73 || data["planner"]["simulations"] != 0 {
                        return Err("wrong constructed study checkpoint".into());
                    }
                    for key in [
                        "grave_plan",
                        "outcome_version",
                        "ramp",
                        "pitch",
                        "prison",
                        "wildfire",
                        "control",
                        "storm",
                        "burn",
                        "faeries",
                    ] {
                        data[key] = patch
                            .get(key)
                            .ok_or_else(|| format!("missing study field {key}"))?
                            .clone();
                    }
                }
                if difficulty == "study74" {
                    let patch: serde_json::Value = serde_json::from_slice(include_bytes!(
                        "../../../ironsmith-duel-ai/duel-v74-study.json"
                    ))
                    .map_err(|e| e.to_string())?;
                    if patch["outcome_version"] != 74 || !patch["human_opening"].is_object() {
                        return Err("wrong opening study checkpoint".into());
                    }
                    data["outcome_version"] = patch["outcome_version"].clone();
                    data["human_opening"] = patch["human_opening"].clone();
                }
                // v84 branches directly from v73. It has its own redraw value
                // and must never inherit the v74 human opening classifier.
                if matches!(difficulty, "study84" | "search95" | "v115") {
                    let patch: serde_json::Value = serde_json::from_slice(include_bytes!(
                        "../../../ironsmith-duel-ai/duel-v84-study.json"
                    ))
                    .map_err(|e| e.to_string())?;
                    if patch["outcome_version"] != 84 || !patch["redraw_value"].is_object() {
                        return Err("wrong v84 checkpoint".into());
                    }
                    for key in [
                        "combo",
                        "opening",
                        "outcome_version",
                        "redraw_value",
                        "venture",
                    ] {
                        data[key] = patch
                            .get(key)
                            .ok_or_else(|| format!("missing v84 field {key}"))?
                            .clone();
                    }
                }
                if difficulty == "search95" {
                    let patch: serde_json::Value = serde_json::from_slice(include_bytes!(
                        "../../../ironsmith-duel-ai/duel-v95-search.json"
                    ))
                    .map_err(|e| e.to_string())?;
                    if patch["schema"] != "ironsmith-planner-v2" || patch["simulations"] != 4 {
                        return Err("wrong v95 search evaluator".into());
                    }
                    for key in ["schema", "simulations", "value", "checks"] {
                        data["planner"][key] = patch
                            .get(key)
                            .ok_or_else(|| format!("missing v95 field {key}"))?
                            .clone();
                    }
                }
                if difficulty == "v115" {
                    // Share v84's distilled student and deck pilots. The joint
                    // transformer and target rules come from the frozen v115 run.
                    let patch: serde_json::Value = serde_json::from_slice(include_bytes!(
                        "../../../ironsmith-duel-ai/duel-v115-direct.json"
                    ))
                    .map_err(|e| e.to_string())?;
                    let planner = &patch["planner"];
                    if planner["schema"] != "ironsmith-planner-v3"
                        || planner["direct"] != "agreement-v1"
                        || patch["removal"] != "roles-v2"
                        || data["planner"]["simulations"] != 0
                    {
                        return Err("wrong v115 direct checkpoint".into());
                    }
                    data["removal"] = patch["removal"].clone();
                    for key in [
                        "schema",
                        "direct",
                        "allocation",
                        "blend",
                        "checks",
                        "value",
                        "joint",
                        "joint_checks",
                    ] {
                        data["planner"][key] = planner
                            .get(key)
                            .ok_or_else(|| format!("missing v115 field {key}"))?
                            .clone();
                    }
                }
                Model::parse(&data)
            })
            .as_ref()
            .map_err(Clone::clone)?;
        let mut agent = Agent::new([Seat::Network(model); 2], 0, false);
        agent.spells = true;
        agent.lists = interaction::Lists::new(decks);
        agent.planner.budget = budget;
        if budget.is_some_and(|b| b > 0) {
            agent.planner.load(decks);
        }
        Ok(Self {
            agent,
            turn: None,
            guide,
            forge_search: None,
        })
    }

    pub fn prepare_search(
        &mut self,
        game: &GameState,
        runner: Option<&TurnRunner>,
        queue: &TriggerQueue,
        priority: &ironsmith::PriorityLoopState,
        ctx: &ironsmith::decisions::context::DecisionContext,
    ) -> Result<(), String> {
        if self.forge_search.is_some()
            && let ironsmith::decisions::context::DecisionContext::Priority(menu) = ctx
        {
            self.begin(game)?;
            let seat = menu.player.index();
            let memory = &mut self.agent.forge[seat];
            if let Some((stats, counts)) = &mut self.forge_search {
                memory.suggestion =
                    forge::pick(game, queue, priority, menu, memory, stats[seat], counts);
            }
        }
        if self.guide.is_some() {
            self.begin(game)?;
            if let Some(guide) = &mut self.guide {
                guide.prepare(&mut self.agent, game, runner, queue, priority, ctx);
            }
        }
        Ok(())
    }

    /// Counts of search attempts, scored alternatives and changes to the pilot.
    pub fn search_counts(&self) -> [u32; 3] {
        if let Some((_, counts)) = &self.forge_search {
            return *counts;
        }
        self.guide.as_ref().map_or([0; 3], guide::Guide::counts)
    }

    pub fn begin(
        &mut self,
        game: &GameState,
    ) -> Result<&mut impl ironsmith::decision::DecisionMaker, String> {
        if game.players.len() != 2 {
            return Err("The duel AI requires two players".into());
        }
        if self.turn != Some(game.turn.turn_number) {
            self.agent.next_turn();
            self.agent.signals[game.turn.active_player.index()] = false;
            self.turn = Some(game.turn.turn_number);
        }
        self.agent.blocked = None;
        Ok(&mut self.agent)
    }

    pub fn ready(&self) -> Result<(), String> {
        self.agent.ready()
    }

    pub fn attackers(
        &mut self,
        game: &GameState,
        runner: &TurnRunner,
        ctx: &AttackersContext,
    ) -> Result<Vec<AttackerDeclaration>, String> {
        let mut duel = duel::Duel::new(game.clone());
        duel.runner = runner.clone();
        let plan = duel.plan_attackers(&mut self.agent, ctx, true)?;
        Ok(match &self.agent.port {
            Some(port) => port.attacks(game, &self.agent.lists, ctx, plan),
            None => plan,
        })
    }

    pub fn blockers(
        &mut self,
        game: &GameState,
        runner: &TurnRunner,
        ctx: &BlockersContext,
    ) -> Result<Vec<BlockerDeclaration>, String> {
        let mut duel = duel::Duel::new(game.clone());
        duel.runner = runner.clone();
        let plan = duel.plan_blockers(&mut self.agent, ctx, true)?;
        Ok(match &self.agent.port {
            Some(port) => port.blocks(game, &self.agent.lists, ctx, plan),
            None => plan,
        })
    }
}

pub fn combat_damage(
    game: &GameState,
    runner: &TurnRunner,
    c: &ironsmith::decisions::context::DistributeContext,
) -> Option<Vec<(ironsmith::game_state::Target, u32)>> {
    let prompt = runner.current_combat_damage_assignment_prompt(game)?;
    let touch = c
        .source
        .is_some_and(|id| mechanics::has(game, id, ironsmith_core::StaticAbilityId::Deathtouch));
    let proposed = curriculum::split_damage(game, c, touch);
    Some(
        if !c.description.starts_with("Reassign combat damage.")
            && prompt.validate(game, &proposed).is_ok()
        {
            proposed
        } else {
            prompt.default_assignment(game)
        },
    )
}
