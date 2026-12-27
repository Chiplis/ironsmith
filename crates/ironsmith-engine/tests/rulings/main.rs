//! WotC ruling scenarios. The numeric keys are frozen in pilot.jsonl, never
//! looked up by row number in a live feed.
const FIXTURES: &str = include_str!("pilot.jsonl");
mod support;
use support::*;

mod blocking;
mod casting;
mod cost;
mod death;
mod land;
mod life;
mod mana;
mod stats;
mod target;
mod timing;
