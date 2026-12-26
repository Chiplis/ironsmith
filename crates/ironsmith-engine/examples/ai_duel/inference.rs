//! Stateful, two-seat inference using the exact policy and combat planner from training.
// The shared modules' unit tests need the compiler and catalog, so they run in
// the engine's `ai_duel` example. `--all-targets` ignores `test = false` and
// would build them again here without those dependencies.
#![cfg(not(test))]
#![allow(dead_code)]
include!("shared.rs");

// Card-value candidate from spellbench/MANUAL.md. Keep the benchmark baseline separate.
const GUIDE_WEIGHTS: &[u8] = include_bytes!("spellbench/diverse-deep.bin");
const READER_WEIGHTS: &[u8] = include_bytes!("spellbench/diverse-reader.bin");
const CARD_WEIGHTS: &[u8] = include_bytes!("../../../ironsmith-duel-ai/card-value-tuned.json");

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
    guide: guide::Guide,
}

// The direct pilot is shared. Search state and its budget belong to one game.
fn direct_pilot() -> Result<&'static Model, String> {
    static DIRECT: OnceLock<Result<Model, String>> = OnceLock::new();
    DIRECT
        .get_or_init(|| {
            let mut data: serde_json::Value =
                serde_json::from_slice(include_bytes!("../../../ironsmith-duel-ai/duel-v18.json"))
                    .map_err(|e| e.to_string())?;
            data["planner"] = serde_json::from_slice(include_bytes!(
                "../../../ironsmith-duel-ai/duel-v24-planner.json"
            ))
            .map_err(|e| e.to_string())?;
            {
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
            {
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
            {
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
            {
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
        .map_err(Clone::clone)
}

impl Opponent {
    pub fn new(decks: [&[CardDefinition]; 2]) -> Result<Self, String> {
        let mut agent = Agent::new([Seat::Network(direct_pilot()?); 2], 0, false);
        agent.spells = true;
        let mut knobs = guide::Knobs::default();
        knobs.manual = guide::TUNED_CONFIRMATION;
        agent.competitive_opening = [knobs.opening; 2];
        for (memory, deck) in agent.forge.iter_mut().zip(decks) {
            memory.register_deck(deck);
        }
        agent.lists = interaction::Lists::new(decks);
        agent.planner.budget = Some(0);
        Ok(Self {
            agent,
            turn: None,
            guide: guide::Guide::with_knobs(decks, guide::PolicyKind::IronSmith, knobs)?,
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
        self.begin(game)?;
        self.guide
            .prepare(&mut self.agent, game, runner, queue, priority, ctx);
        Ok(())
    }

    /// Counts of search attempts, scored alternatives and changes to the pilot.
    pub fn search_counts(&self) -> [u32; 3] {
        self.guide.counts()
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
