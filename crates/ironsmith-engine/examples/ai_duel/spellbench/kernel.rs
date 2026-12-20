//! Offline cross-engine teacher and sparring runner. See prepare.py.
mod ace_value;
mod race;
mod search;
use mtg_kernel::{
    card_def::{CardType, CARD_DEFS},
    engine::{effective_power, effective_toughness, object_has_type},
    expanded_deck_training_v1::load_expanded_inference_v1,
    ids::PlayerId,
    rl::{ActionSemanticV1 as Action, PlayerSeatV1 as Seat, TerminalClassificationV1::Natural},
    rl_session::{FastActorResponseV1 as Response, FastActorSessionV1 as Session},
    sideboard::checked_in_pauper_registered_deck_by_id_v1,
    sideboard_play_policy_v1::FrozenPlayPolicyV1 as Policy,
    state::SplitMix64,
};
use search::search;
use serde_json::{json, Value};
use std::{
    fs,
    io::{self, BufRead},
};

const BOTS: [&str; 4] = [
    "oh2-r2s1-b512",
    "chains-a-c4-u1048576",
    "basilisk-3",
    "basilisk-4",
];
const DECKS: [&str; 8] = [
    "Wildfire", "Rally", "Affinity", "Elves", "Spy", "Burn", "CawGates", "Faeries",
];
fn seat(p: Seat) -> usize {
    usize::from(p == Seat::P1)
}
fn load(name: &str) -> Result<Policy, String> {
    let cfg: Value = serde_json::from_slice(
        &fs::read(format!("weights/{name}.scorer.json")).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    let (model, info) = load_expanded_inference_v1(
        &serde_json::from_value(cfg["source"].clone()).map_err(|e| e.to_string())?,
    )?;
    eprintln!("{name} {}", info.state_sha256);
    Ok(model)
}
fn sample_row(game: &Session, p: usize, value: f32) -> Option<Value> {
    let g = game.game_state();
    if !g.stack.is_empty() {
        return None;
    }
    let mut sides = vec![];
    for s in [p, p ^ 1] {
        let player = &g.players[s];
        let mut field = vec![];
        for &id in &player.battlefield {
            let object = &g.objects[id];
            if object.v4.face_down_v1.is_some() {
                return None;
            }
            let card = &CARD_DEFS[object.card_def as usize];
            let body = object_has_type(g, id, CardType::Creature);
            let (power, toughness) = if body {
                (
                    effective_power(g, id) as i32,
                    effective_toughness(g, id) as i32,
                )
            } else {
                (0, 0)
            };
            field.push(json!([
                card.name,
                card.is_land,
                body,
                object.tapped,
                power,
                toughness
            ]));
        }
        sides.push(json!([player.life, player.hand.len(), field]));
    }
    let hand: Vec<_> = g.players[p]
        .hand
        .iter()
        .map(|&id| CARD_DEFS[g.objects[id].card_def as usize].name)
        .collect();
    Some(json!([p, g.active_player.0, g.turn, sides, hand, value]))
}
fn best(logits: &[f32]) -> usize {
    (0..logits.len())
        .max_by(|&a, &b| logits[a].total_cmp(&logits[b]).then(b.cmp(&a)))
        .unwrap()
}
fn game(
    players: &mut [Policy],
    seed: u64,
    pair: [usize; 2],
    bots: [&str; 2],
    collect: bool,
) -> Result<Value, String> {
    let decks = pair.map(|i| DECKS[i].to_owned());
    let lists = decks.each_ref().map(|name| {
        checked_in_pauper_registered_deck_by_id_v1(name)
            .unwrap()
            .registered_configuration()
            .mainboard()
            .to_vec()
    });
    let mut session=Session::reset_with_explicit_decks_and_limits_flat_action_v3_environment_v2_with_starting_player_v1(1,seed,4096,8192,decks,lists,PlayerId(0)).map_err(|e|format!("{e:?}"))?;
    session.enable_hand_knowledge_by_name_v2()?;
    let mut rng = SplitMix64::seed(seed ^ 0x62f32);
    let seeds = [rng.next_u64(), rng.next_u64()];
    for policy in &mut *players {
        policy.reset_sampling_v1(seeds);
    }
    let mut seen = [None; 2];
    let mut rows = vec![];
    let mut stats = [0u32; 3];
    let end = loop {
        let d = match session.current_response() {
            Response::Decision(d) => d,
            Response::Terminal(t) => break t,
        };
        let p = seat(d.acting_player);
        let count = d.legal_action_count as usize;
        let bot = bots[p];
        let choice = if count == 1 {
            0
        } else if bot == "uniform" {
            (rng.next_u64() % count as u64) as u32
        } else if bot == "heuristic" {
            let menu = session
                .diagnostic_current_action_semantics()
                .ok_or("menu")?;
            menu.iter()
                .enumerate()
                .min_by_key(|(_, a)| match a {
                    Action::PlayLand { .. } => 0,
                    Action::CastSpell { .. } => 1,
                    Action::ActivateAbility { .. } | Action::ActivateManaAbility { .. } => 2,
                    Action::ChooseAttackerInclusion { include: true, .. } => 3,
                    Action::ChooseBlockerInclusion { include: false, .. } => 4,
                    _ => 5,
                })
                .unwrap()
                .0 as u32
        } else if bot == "ace" {
            search(players, &session, &mut stats)?
        } else {
            let idx = BOTS
                .iter()
                .position(|&name| name == bot.trim_end_matches("-argmax"))
                .ok_or("unknown bot")?;
            let policy = &mut players[idx];
            if collect
                && seen[p] != Some(session.game_state().turn)
                && session.game_state().stack.is_empty()
            {
                let v = policy.score_fast_session_v1(&session)?.value;
                if let Some(row) = sample_row(&session, p, v) {
                    seen[p] = Some(session.game_state().turn);
                    rows.push(row);
                }
            }
            if bot.ends_with("-argmax") {
                best(&policy.score_fast_session_v1(&session)?.logits) as u32
            } else {
                policy.select_fast_session_v1(&session)?
            }
        };
        session
            .step(d.episode_id, d.step, choice)
            .map_err(|e| format!("{e:?}"))?;
    };
    if end.terminal_classification != Natural {
        return Err(end.terminal_reason);
    }
    Ok(
        json!({"winner":end.winner.map(seat),"turn":session.game_state().turn,"stats":stats,"rows":rows}),
    )
}
fn main() -> Result<(), String> {
    let mut players = BOTS.map(load).into_iter().collect::<Result<Vec<_>, _>>()?;
    for line in io::stdin().lock().lines() {
        let req = line.map_err(|e| e.to_string())?;
        let (seed, pair, bots, collect): (u64, [usize; 2], [&str; 2], bool) =
            serde_json::from_str(&req).map_err(|e| e.to_string())?;
        let mut report =
            game(&mut players, seed, pair, bots, collect).unwrap_or_else(|e| json!({"error":e}));
        report["seed"] = json!(seed);
        report["pair"] = json!(pair);
        report["bots"] = json!(bots);
        println!("{report}");
    }
    Ok(())
}
