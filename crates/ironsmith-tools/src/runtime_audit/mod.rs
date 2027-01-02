//! Structural and execution observations. None of these APIs treats absence of
//! an exception as proof of Oracle correctness or complete scenario coverage.

pub mod contracts;
pub mod execution;
pub mod actions;
pub mod capabilities;

#[cfg(test)]
mod card_regressions;
