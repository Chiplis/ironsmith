//! Contextual name-history predicates; requires the separate named-object-name filter package.
#[path="custom_player_named_action_history_support.rs"] mod history;
use history::*;
use ironsmith::{Effect,GameState,Zone};
use ironsmith::effects::{EffectContext,execute_effect};
use ironsmith::target::ChooseSpec;
#[path="custom_final_next_wave_support.rs"] mod support;
