//! WotC ruling scenarios. The numeric keys are frozen in pilot.jsonl, never
//! looked up by row number in a live feed.
const FIXTURES: &str = include_str!("pilot.jsonl");
#[path = "../rulings/support.rs"]
mod support;
use support::*;

mod blink;
mod control;
mod copy;
mod damage;
mod fizzle;
mod layers;
mod linked;
mod lki;
mod replace;
mod spellcopy;
