#![recursion_limit = "256"]
#![expect(
    dead_code,
    reason = "the runtime effect vocabulary includes canonical operations that are not yet reached by every card family"
)]
#![expect(
    clippy::large_enum_variant,
    reason = "runtime AST and decision nodes remain value-semantic across the compiler materialization boundary"
)]
#![expect(
    clippy::type_complexity,
    reason = "effect composition APIs preserve complete typed runtime state in their public signatures"
)]
#![expect(
    clippy::too_many_arguments,
    reason = "gameplay operations carry explicit game, source, target, duration, and decision context"
)]
#![expect(
    clippy::field_reassign_with_default,
    reason = "runtime filters and game fixtures are assembled incrementally from independent rule clauses"
)]
#![expect(
    clippy::enum_variant_names,
    reason = "runtime rule enums retain family-qualified variants for unambiguous call sites"
)]
#![expect(
    clippy::ptr_arg,
    reason = "mutating gameplay helpers retain vector capacity and insertion semantics across calls"
)]
#![expect(
    clippy::question_mark,
    reason = "explicit matcher guards keep semantic rejection points visible in renderer composition"
)]
#![expect(
    clippy::nonminimal_bool,
    reason = "correlation predicates spell out symmetric tag and controller exclusions for auditability"
)]
#![expect(
    clippy::if_same_then_else,
    reason = "distinct authored grammar shapes intentionally converge on the same canonical surface"
)]

#[cfg(test)]
extern crate self as ironsmith;

pub mod linked_exile;
pub mod subroutines;
pub mod source_numbers;
pub mod ability;
pub mod ability_program_identity;
pub mod alternative_cast;
#[cfg(feature = "bench-support")]
pub mod bench_support;
pub mod card;
pub mod cards;
mod boxed_clone;
pub mod color;
pub mod combat_state;
pub mod companion;
pub mod condition_eval;
pub mod continuous;
pub mod cost;
pub mod costs;
pub mod decision;
pub mod decisions;
pub mod dependency;
pub(crate) mod derived_view;
pub mod dungeon;
pub mod effect;
#[cfg(feature = "effect-model-interpreter")]
pub mod effect_model_interpreter;
pub mod effects;
pub mod events;
pub mod filter;
pub(crate) mod resolution_forecast;
pub mod game_loop;
pub mod game_state;
pub mod grant;
pub mod grant_registry;
pub(crate) mod granted_spell_keywords;
pub(crate) mod granted_optional_spell_costs;
pub(crate) mod casting_price_modifiers;
pub mod ids;
pub mod incremental;
pub mod mana;
pub mod mana_payment;
pub mod marker;
pub mod object_groups;
pub mod object;
pub(crate) mod object_query;
pub(crate) mod party;
pub(crate) mod perf;
pub mod cow;
pub use perf::{cow_copy_report, take_tier_counts, take_tier_notes, take_work_counts};
pub mod player;
pub mod prevention;
pub mod provenance;
pub mod replacement;
pub mod replacement_ability_processor;
pub mod resolution;
pub mod rules;
pub mod runtime_display;
pub mod zone_sequence;
#[cfg(feature = "analysis")]
pub mod semantic_compare {
    pub use ironsmith_semantic_compare::*;
}
pub mod session;
pub mod snapshot;
pub mod special_actions;
pub mod static_abilities;
pub mod static_ability_processor;
pub mod tag;
pub mod target;
pub mod targeting;
pub(crate) mod trigger_identity;
pub mod triggers;
pub mod turn;
pub mod turn_history;
pub mod turn_runner;
pub mod types;
pub mod zone;

pub(crate) type FxMap<K, V> = std::collections::HashMap<K, V, rustc_hash::FxBuildHasher>;
/// A persistent `FxMap`: clones share structure, so a map that grows with
/// the board costs nothing to copy with the game.
pub(crate) type FxPersistentMap<K, V> = im::HashMap<K, V, rustc_hash::FxBuildHasher>;

#[cfg(test)]
mod tests;

#[cfg(test)]
pub(crate) mod test_prelude {
    pub(crate) use crate::effect::EffectId;
    pub(crate) use crate::{
        ChoiceCount, ChooseSpec, CounterType, Effect, ManaCost, ObjectFilter, PlayerFilter, Until,
        Value,
    };
}

/// Preferred import surface for gameplay/runtime consumers.
pub mod engine {
    /// High-signal engine types and functions for external consumers.
    pub mod prelude {
        pub use crate::{
            CardCatalog, CardDefinition, CardRegistry, CombatState, EffectContext, ExecutionProgress, PendingDecision, GameSession,
            GameState, ManaSymbol, PlayerId, TriggerQueue, Zone, execute_turn_with,
        };
    }
}

pub use ability::{Ability, AbilityKind, ActivatedAbility, TriggeredAbility};
pub use alternative_cast::{AlternativeCastingMethod, CastingMethod, TrapCondition};
pub use card::{Card, CardBuilder, PowerToughness, PtValue};
pub use color::{Color, ColorSet};
pub use companion::{
    CompanionDesignationError, companion_deck_facts_from_definition,
    companion_deck_facts_from_object, companion_definition_condition,
    validate_companion_definition,
};
pub use continuous::{
    ContinuousEffect, ContinuousEffectId, ContinuousEffectManager, EffectSourceType, Layer,
    Modification, PtSublayer,
};
pub use cost::{OptionalCost, OptionalCostsPaid, TotalCost};
pub use effect::Condition as ConditionExpr;
pub use effect::{
    AttachmentConditionHost, ChoiceCount, Effect, PermanentLeftBattlefieldControlSurface,
    SourceCounterThresholdSurface, Until, Value,
};
pub use effects::{DealDamageEffect, EffectExecutor};
pub use events::processing::{
    DestroyResult,
    DrawResult,
    EtbEventResult,
    ReplacementPriority,
    TraitEventResult,
    ZoneChangeResult,
    process_damage_assignments_with_event,
    process_destroy_full,
    process_dies_with_event,
    process_draw_full,
    process_etb_with_event,
    process_event_with_chosen_replacement_trait,
    process_event_with_chosen_replacement_trait_and_applied_effects,
    process_put_counters_with_event,
    process_token_creation_with_event,
    // Event-based processing functions
    process_trait_event,
    process_zone_change_full,
    process_zone_change_with_event,
};
pub use events::{DamageTarget as GameEventDamageTarget, ObjectSnapshot};
pub use filter::{
    Comparison, FilterContext, ObjectCharacteristic, ObjectCharacteristicRelation,
    ObjectCharacteristicRelationKind, ObjectFilter, PlayerFilter, PlayerFilterExt,
    TaggedObjectConstraint, TaggedOpbjectRelation,
};
pub use game_state::{
    AlternatingTeamsState, ArchenemyState, ArchenemyVariant, AttackDirection, CantEffectTracker,
    CommanderDraftBooster, CommanderDraftProduct, CommanderDraftState, ConspiracyDraftState,
    ConspiracySetupCard, ConspiracyState, DraftCard, DraftCardView, DraftSelection,
    DraftStepActions, DraftVisibility, EmperorState, FreeForAllAttackOption, FreeForAllState, GameState,
    GrandMeleeMarkerRestore, GrandMeleeMarkerStatus, GrandMeleeMarkerView, GrandMeleeRestore,
    GrandMeleeState, Phase, PlanarCardKind, PlanarDieFace, PlanechaseState, SharedTeamTurnsState,
    StackEntry, Step, Target, TeamState, TeamVsTeamState, TurnState, TwoHeadedGiantState,
};
pub use ids::{CardId, ObjectId, PlayerId};
pub use ironsmith_core::{CoinFace, CoinFlipKind};
pub use mana::{ManaCost, ManaSymbol};
pub use object::{CounterType, Object, ObjectKind};
pub use player::{ManaPool, Player};
pub use prevention::{
    DamageFilter, PreventionEffectManager, PreventionShield, PreventionShieldId, PreventionTarget,
};
pub use provenance::{ProvNodeId, ProvenanceGraph, ProvenanceNode, ProvenanceNodeKind};
pub use replacement::{
    ReplacementAction, ReplacementEffect, ReplacementEffectId, ReplacementEffectManager,
};
pub use resolution::{ResolutionProgram, ResolutionSegment, SelfReplacementBranch};
pub use static_abilities::{CompanionDeckCardFacts, CompanionDeckCondition, StaticAbility};
pub use tag::TagKey;
pub use target::ChooseSpec;
pub use types::{CardType, Subtype, Supertype};
pub use zone::Zone;

// Phase 4 exports
pub use cards::{CardDefinition, CardRegistry};
pub use combat_state::{
    AttackTarget, AttackerInfo, CombatError, CombatState, attackers_targeting_planeswalker,
    attackers_targeting_player, declare_attackers, declare_blockers, end_combat, get_attack_target,
    get_blocked_attacker, get_blockers, get_damage_assignment_order, is_attacking, is_blocked,
    is_blocking, is_unblocked, new_combat, set_damage_assignment_order,
};
pub use decision::{
    AttackerDeclaration, AttackerOption, AutoPassDecisionMaker, BlockerDeclaration, BlockerOption,
    ChoiceOption, DecisionMaker, DecisionRouter, GameProgress, GameResult, LegalAction, ModeOption,
    NumericInputDecisionMaker, OptionalCostOption, ReplacementOption, ResponseError,
    TargetRequirement, compute_legal_actions, compute_legal_attackers, compute_legal_blockers,
};
pub use decisions::context::{
    AttackerOptionContext, AttackersContext, BlockerOptionContext, BlockersContext, BooleanContext,
    ColorsContext, CountersContext, DecisionContext, DecisionHiddenCardView,
    DecisionHiddenCardVisibility, DistributeContext, DistributeTarget, NumberContext, OrderContext,
    PartitionContext, PriorityContext, ProliferateContext, SelectObjectsContext,
    SelectOptionsContext, SelectableObject, SelectableOption,
};
pub use effects::{
    EffectContext, ExecutionError, ResolvedTarget, TargetError, execute_effect, resolve_value,
    validate_target,
};
pub use game_loop::{
    CombatDamageEvent, ExecutionProgress, PendingDecision, GameLoopError, PriorityLoopState, PriorityResponse, advance_priority,
    apply_attacker_declarations, apply_blocker_declarations, apply_priority_response,
    check_and_apply_sbas, compute_legal_targets, execute_combat_damage_step,
    execute_combat_damage_step_with_dm, execute_turn_with,
    extract_target_requirements_from_program_with_modes, extract_target_spec,
    generate_and_queue_step_triggers, get_declare_attackers_decision,
    get_declare_blockers_decision, put_triggers_on_stack, queue_combat_damage_triggers,
    requires_target_selection, resolve_stack_entry, run_priority_loop_with,
    spell_has_legal_targets,
};
pub use rules::{
    DamageResult, DamageTarget, StateBasedAction, apply_state_based_actions, calculate_damage,
    calculate_trample_excess, can_attack, can_block, check_state_based_actions, has_vigilance,
    is_lethal, minimum_blockers, must_attack,
};
pub use session::{CardCatalog, GameSession};
pub use snapshot::ObjectSnapshot as UnifiedObjectSnapshot;
pub use special_actions::{ActionError, SpecialAction};
pub use targeting::{
    PendingWardCost, TargetingInvalidReason, TargetingResult, WardCost, WardPaymentResult,
    can_target_object, collect_ward_costs, get_ward_cost, has_protection_from_source,
    source_matches_protection,
};
pub use triggers::{
    AttackEventTarget, DamageEventTarget, TriggerEvent, TriggerQueue, TriggeredAbilityEntry,
    check_triggers, generate_step_trigger_events, generate_step_trigger_events_for_active_players,
    player_filter_matches_with_context,
};
pub use turn::{
    PriorityResult, PriorityTracker, TurnError, advance_phase, advance_step,
    current_phase_description, execute_cleanup_step, execute_draw_step, execute_untap_step,
    execute_untap_step_with, first_step_of_phase, has_priority, is_combat_phase, is_main_phase,
    is_no_priority_step, is_sorcery_timing, next_phase, next_step, pass_priority, priority_holder,
    reset_priority,
};
pub use turn_history::{TurnEventRecord, TurnHistory};
pub use turn_runner::{TurnAction, TurnRunner, TurnState as TurnRunnerState};
// Trait-based events module re-exports
pub use events::{
    // Matchers
    CombatDamageMatcher,
    // Event types
    DamageEvent,
    DamageFromSourceMatcher,
    DamageToObjectMatcher,
    DamageToPlayerMatcher,
    DamageToSelfMatcher,
    DestroyEvent,
    DiscardEvent,
    DrawEvent,
    EnterBattlefieldEvent,
    Event,
    // Core traits
    EventContext,
    EventKind,
    GameEventType,
    GiftGivenEvent,
    LifeGainEvent,
    LifeLossEvent,
    MoveCountersEvent,
    NoncombatDamageMatcher,
    PutCountersEvent,
    RegenerationShieldMatcher,
    RemoveCountersEvent,
    RemovePlayerCountersEvent,
    ReplacementMatcher,
    ReplacementPriority as NewReplacementPriority,
    SacrificeEvent,
    SearchLibraryEvent,
    ShuffleLibraryEvent,
    TapEvent,
    ThisWouldBeDestroyedMatcher,
    ThisWouldDieMatcher,
    ThisWouldEnterBattlefieldMatcher,
    UntapEvent,
    WouldBeDestroyedMatcher,
    WouldBeExiledMatcher,
    WouldBeSacrificedMatcher,
    WouldBecomeTappedMatcher,
    WouldBecomeUntappedMatcher,
    WouldDieMatcher,
    WouldDiscardMatcher,
    WouldDrawCardMatcher,
    WouldDrawFirstCardMatcher,
    WouldEnterBattlefieldMatcher,
    WouldGainLifeMatcher,
    WouldGoToGraveyardMatcher,
    WouldLeaveBattlefieldMatcher,
    WouldLoseLifeMatcher,
    WouldPutCountersMatcher,
    WouldRemoveCountersMatcher,
    ZoneChangeEvent,
    // Helper functions
    downcast_event,
};

#[cfg(test)]
pub(crate) use cards::CardDefinitionBuilder;

pub mod action_use_receipts;
pub mod activation_cost_alternatives;
pub mod activation_zone_permissions;
/// Source-backed chosen setup cards and their opening-hand exchange session.
pub mod pregame_setup;

mod activation_color_history;

pub(crate) mod execution_reference_graph;
pub use execution_reference_graph::map_effect_player_filters;
