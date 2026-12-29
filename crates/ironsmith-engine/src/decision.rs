//! Player decision system for MTG.
//!
//! This module provides:
//! - `DecisionMaker` and typed decision contexts for player input
//! - `LegalAction` and related types for describing legal game actions
//! - Helper functions to compute legal actions

use crate::alternative_cast::CastingMethod;
use crate::combat_state::{AttackTarget, CombatState};
use crate::derived_view::DerivedGameView;
use crate::effects::ExecutionContext;
use crate::effects::helpers::resolve_value;
use crate::game_state::{GameState, Phase, Target};
use crate::ids::{ObjectId, PlayerId};
use crate::perf::PerfTimer;
use crate::special_actions::{SpecialAction, can_activate_mana_ability_check_with_view};
use crate::target::ChooseSpec;
use crate::targeting::normalize_targets_for_requirements;
use crate::zone::Zone;
use crate::{CounterType, ManaSymbol, Step};
use std::cell::RefCell;
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::rc::Rc;

mod attack_block;
mod io;
mod legal_actions;
mod mana;
mod perf;
mod types;

#[allow(unused_imports)]
use attack_block::*;
#[allow(unused_imports)]
use io::*;
pub(crate) use legal_actions::{
    collect_non_battlefield_source_ids,
    activation_step_window_allows, activation_timing_allows, exhaust_activation_allows,
    can_invoke_designated_ability_without_costs,
};
#[allow(unused_imports)]
use legal_actions::*;
#[allow(unused_imports)]
use mana::*;
pub(crate) use mana::{latched_card_copy_price, AvailableManaSource, can_pay_mana_cost_with_available_sources, can_pay_mana_cost_with_available_sources_except, check_scoped_mana_payment, check_scoped_mana_payment_result, mana_payment_is_assumed, payment_requires_stateful_sources, root_flag, root_mana_life_payments, root_simple_mana_analysis, root_tally_supply, with_assumed_mana_for_presentation, with_bounded_payment_recheck, RootFlag};
#[allow(unused_imports)]
use perf::*;
#[allow(unused_imports)]
use types::*;

pub use attack_block::*;
pub use io::*;
pub use legal_actions::*;
pub use mana::*;
pub use perf::*;
pub use types::*;

#[cfg(test)]
mod tests;
