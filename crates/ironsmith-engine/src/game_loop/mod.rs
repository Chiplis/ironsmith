//! Game loop and integration for MTG.
//!
//! This module provides the main game loop integration including:
//! - Stack resolution
//! - Combat damage execution
//! - Priority loop with player decisions
//! - State-based action integration
//! - Full turn execution

#![allow(unused_imports)]

use crate::ability::AbilityKind;
use crate::alternative_cast::CastingMethod;
use crate::combat_state::{
    AttackTarget, CombatError, CombatState, get_attack_target, get_damage_assignment_order,
    is_blocked, is_unblocked,
};
use crate::cost::OptionalCostsPaid;
use crate::costs::CostContext;
use crate::decision::{
    AlternativePaymentEffect, AttackerDeclaration, BlockerDeclaration, DecisionMaker, GameProgress,
    GameResult, KeywordPaymentContribution, LegalAction, OptionalCostOption, ReplacementOption,
    ResponseError, TargetRequirement, can_activate_ability_with_restrictions,
    compute_commander_actions, compute_legal_actions, compute_legal_attackers,
    compute_legal_blockers, compute_potential_mana,
};
use crate::effect::Effect;
use crate::effects::{ExecutionContext, ResolvedTarget, execute_effect};
use crate::events::DamageTarget as EventDamageTarget;
use crate::events::cause::EventCause;
use crate::events::combat::{
    CreatureAttackedAndUnblockedEvent, CreatureAttackedEvent, CreatureBecameBlockedEvent,
    CreatureBlockedEvent,
};
use crate::events::damage::DamageEvent;
use crate::events::life::{LifeGainEvent, LifeLossEvent};
use crate::events::permanents::SacrificeEvent;
use crate::events::spells::{AbilityActivatedEvent, BecomesTargetedEvent, SpellCastEvent};
#[cfg(test)]
use crate::events::zones::EnterBattlefieldEvent;
use crate::events::{KeywordActionEvent, KeywordActionKind};
use crate::filter::{FilterContext, ObjectFilter};
use crate::game_state::{GameState, StackEntry, Step, Target};
use crate::ids::{ObjectId, PlayerId, StableId};
type CostStep = ();
use crate::object::CounterType;
use crate::player::ManaPool;
use crate::provenance::{ProvNodeId, ProvenanceNodeKind};
use crate::rules::combat::{
    deals_first_strike_damage_with_game, deals_regular_combat_damage_with_game, maximum_blockers,
    minimum_blockers,
};
use crate::rules::damage::{
    DamageResult, DamageTarget, calculate_damage_with_game, distribute_trample_damage,
};
use crate::snapshot::ObjectSnapshot;
use crate::target::ChooseSpec;
use crate::triggers::{
    DamageEventTarget, TriggerEvent, TriggerQueue, TriggeredAbilityEntry, check_triggers,
    check_triggers_batch, generate_step_trigger_events, verify_intervening_if,
};
use crate::turn::{
    PriorityResult, PriorityTracker, TurnError, pass_priority, priority_after_player_action,
    reset_priority,
};
use crate::types::{CardType, Subtype};
use crate::zone::Zone;

mod attractions;
#[cfg(all(test, feature = "engine-integration-tests"))]
mod choose_player_tests;
mod combat_damage;
mod combat_decisions;
mod exile_face_down;
mod exile_play;
mod loop_shortcut;
mod mandatory_loop;
pub(crate) use mandatory_loop::object_control_fingerprint;
mod priority_apply;
mod priority_cast;
mod retained_occurrence;
pub(crate) use retained_occurrence::{RetainedActivatedOccurrence, announce_retained_activated_occurrence_without_costs, defer_forced_trigger_occurrences};
mod progress;
pub use progress::{
    ExecutionProgress, PendingDecision, ScopedTurnDeadline, current_turn_deadline,
    set_turn_deadline, turn_deadline_exceeded, with_scoped_deadline,
};
pub(crate) use progress::check_turn_deadline;
use progress::DecisionCapture;
mod priority_core;
mod priority_mana;
mod priority_state;
mod spell_cost_references;
mod saga;
pub(crate) use sba_triggers::announce_trigger_target_distributions;
pub(crate) use sba_triggers::complete_trigger_class_choices_before_continuation;
pub(crate) use targeting::{
    extract_target_requirements_with_modes,
    extract_target_requirements_with_modes_and_announcements,
};
mod sba_triggers;
mod stack_resolution;
pub(crate) use self::stack_resolution::{
    effect_references_prior_object_targets, previous_object_target_assignments,
};
pub(crate) use targeting::{
    AssignmentLegalTargets, capture_completed_spell_cast,
    capture_completed_spell_cast_with_outputs, current_stack_entry_target_assignments,
    queue_triggers_from_event, queue_triggers_from_event_with_outputs,
    queue_triggers_from_reported_events, specialize_iterated_player_choose_spec,
    stack_entry_assignment_legal_targets, try_queue_triggers_from_reported_events,
};
mod targeting;
pub(crate) use targeting::plan as target_plan;
pub(crate) use targeting::targets_commit_crime;
#[cfg(all(test, feature = "engine-integration-tests"))]
mod tests;
mod turn_execution;
mod types;

use self::combat_damage::*;
use self::combat_decisions::*;
use self::priority_apply::*;
use self::priority_cast::*;
use self::priority_core::*;
use self::priority_mana::*;
use self::priority_state::*;
use self::saga::*;
use self::sba_triggers::*;
use self::stack_resolution::*;
use self::targeting::*;
use self::turn_execution::*;
use self::types::*;

pub use self::attractions::*;
pub use self::combat_damage::*;
pub(crate) use self::combat_damage::prepare_combat_damage_assigners;
pub use self::combat_decisions::*;
pub use self::priority_apply::{apply_priority_response_with_dm, build_target_assignments};
pub use self::targeting::validate_stack_entry_targets;
pub use self::targeting::plan::{TargetPlan, for_effects as compiled_target_plan};
pub(crate) use self::loop_shortcut::LoopShortcutTracker;
pub use self::loop_shortcut::detect_loop_shortcut;
pub use self::loop_shortcut::{
    LoopDeltaEntry, LoopShortcutOffer, LoopShortcutReport, LoopShortcutStop, MAX_LOOP_SHORTCUT_LAPS,
};
pub use self::priority_apply::{PriorityActionPerfMetrics, last_priority_action_perf};
pub(crate) use self::priority_cast::{
    EffectDrivenCastOutputs, cast_spell_from_resolving_effect_with_context,
    cast_spell_from_resolving_effect_with_outputs, cast_spell_from_resolving_effect_with_price,
    cast_spell_from_resolving_effect_with_price_and_outputs,
    cast_spell_from_resolving_effect_with_named_price_lock_and_outputs,
    cast_spell_from_resolving_effect_with_price_lock_and_outputs, cast_spell_from_revealed_miracle,
    cast_spell_from_revealed_miracle_with_outputs,
};
pub use self::priority_core::*;
pub use self::priority_core::{PriorityAdvancePerfMetrics, last_priority_advance_perf};
pub use self::priority_mana::{run_priority_loop_with, run_priority_segment_with};
pub use self::priority_state::*;
pub use self::saga::*;
pub use self::sba_triggers::*;
pub use self::stack_resolution::*;
pub(crate) use self::targeting::DeclaredTarget;
pub use self::targeting::{
    ExtractedTarget, compute_legal_targets, compute_legal_targets_with_tagged_objects,
    extract_target_spec, player_matches_filter_with_combat, requires_target_selection,
    spell_has_legal_targets,
};
pub use self::turn_execution::*;
pub use self::types::*;

pub(crate) use self::priority_cast::{
    apply_attack_mana_ability_window_response, apply_blocker_mana_ability_window_response,
    attack_mana_ability_window_context, blocker_mana_ability_window_context,
    card_cost_choice_reveal_policy, cast_spell_from_resolving_effect,
};
pub(crate) use self::priority_mana::{propose_spell_cast,propose_spell_cast_with_dm};
pub use self::priority_mana::{
    apply_decision_context_with_dm, expand_mana_cost_to_display_pips, mana_ability_is_undo_safe,
};
pub(crate) use self::targeting::{
    CoordinatedTargetState, coordinated_child_target_slots,
    count_target_selection_slots_for_isolated_effect,
    spell_has_legal_targets_with_mode_preview,
    spell_has_legal_targets_with_modes, spell_has_legal_targets_with_modes_and_view,
    spell_program_has_legal_targets_with_modes,
    spell_program_has_legal_targets_with_modes_and_view,
    spell_program_uses_chosen_creature_type_target,
};
pub use self::targeting::{
    drain_pending_trigger_events, drain_pending_trigger_events_with_dm,
    extract_target_requirements_from_program_with_modes, try_drain_pending_trigger_events,
};

#[cfg(test)]
mod creature_type_announcement_tests;

mod splice_reveal;
