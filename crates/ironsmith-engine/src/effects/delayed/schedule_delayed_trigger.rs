//! Schedule delayed trigger effect implementation.

use crate::effect::{Effect, EffectOutcome};
use crate::effects::helpers::{resolve_player_filter, resolve_source_object_id};
use crate::effects::{EffectExecutionCategory, EffectExecutor};
use crate::effects::{ExecutionContext, ExecutionError};
use crate::filter::ObjectFilterExt as _;
use crate::game_state::GameState;
use crate::resolution::ResolutionProgram;
use crate::tag::TagKey;
use crate::target::{ObjectFilter, PlayerFilter};
use crate::triggers::Trigger;

use super::trigger_queue::{
    DelayedTriggerTemplate, DelayedWatcherIdentity, queue_delayed_from_template,
    tagged_collection_has_object_in_zone,
};

/// A payment window attached to a delayed-trigger registration.
#[derive(Debug, Clone, PartialEq)]
pub struct DelayedTriggerPrepayment {
    pub player: PlayerFilter,
    pub cost: crate::cost::TotalCost,
}

impl DelayedTriggerPrepayment {
    pub fn new(player: PlayerFilter, cost: crate::cost::TotalCost) -> Self {
        Self { player, cost }
    }
}

/// Effect that schedules a delayed trigger.
#[derive(Debug, Clone, PartialEq)]
pub struct ScheduleDelayedTriggerEffect {
    pub source_collection_scope: Option<ironsmith_core::effect::SourceCollectionScope>,
    pub trigger: Trigger,
    pub persistent_player_rule: Option<String>,
    pub intervening_if: Option<crate::effect::Condition>,
    pub effects: ResolutionProgram,
    pub one_shot: bool,
    pub start_next_turn: bool,
    pub duration: ironsmith_core::DelayedTriggerDuration,
    pub until_end_of_turn: bool,
    pub until_end_of_combat: bool,
    pub leading_duration_surface: bool,
    pub watch_ability_source: bool,
    pub watch_all_object_targets: bool,
    pub either_of_watched_objects: bool,
    pub while_any_tagged_object_in_zone: Option<(TagKey, crate::zone::Zone)>,
    pub target_objects: Vec<crate::ids::ObjectId>,
    /// Override the object used as the delayed ability's source.
    ///
    /// This is useful when a delayed ability watches one object but its
    /// resolving effects refer to that watched object as "this card".
    pub ability_source: Option<crate::ids::ObjectId>,
    pub target_tag: Option<TagKey>,
    pub target_filter: Option<ObjectFilter>,
    pub controller: PlayerFilter,
    pub prepayment: Option<DelayedTriggerPrepayment>,
    /// Capture the prevention shield registered immediately before this
    /// delayed trigger and expose its accumulated prevented damage as the
    /// delayed ability's numeric event value.
    pub event_value_from_prior_prevention: bool,
    /// Player whose turns bound a next-turn duration, resolved at
    /// registration and also tagged as `DELAYED_DURATION_PLAYER_TAG`.
    pub duration_player: Option<PlayerFilter>,
    /// CR 603.8 state delay ("is no longer on the battlefield"): an already
    /// absent watched source triggers the ability at registration.
    pub fires_if_watched_source_absent: bool,
}

impl ScheduleDelayedTriggerEffect {
    pub fn new(
        trigger: Trigger,
        effects: impl Into<ResolutionProgram>,
        one_shot: bool,
        target_objects: Vec<crate::ids::ObjectId>,
        controller: PlayerFilter,
    ) -> Self {
        Self {
            trigger,
            persistent_player_rule: None,
            intervening_if: None,
            effects: effects.into(),
            one_shot,
            start_next_turn: false,
            duration: ironsmith_core::DelayedTriggerDuration::Forever,
            until_end_of_turn: false,
            until_end_of_combat: false,
            leading_duration_surface: false,
            watch_ability_source: false,
            watch_all_object_targets: false,
            either_of_watched_objects: false,
            while_any_tagged_object_in_zone: None,
            source_collection_scope: None,
            target_objects,
            ability_source: None,
            target_tag: None,
            target_filter: None,
            controller,
            prepayment: None,
            event_value_from_prior_prevention: false,
            duration_player: None,
            fires_if_watched_source_absent: false,
        }
    }

    /// Rules text the stack shows for the ability this schedules, for an
    /// engine-created trigger with no printed line of its own (warp, dash,
    /// unearth). Presentation only; see `ResolutionProgram::display_text`.
    pub fn with_display_text(mut self, text: impl Into<String>) -> Self {
        self.effects.display_text = Some(text.into());
        self
    }

    /// Bound a next-turn duration by this player's turns instead of the
    /// controller's (see `ironsmith_core::ScheduleDelayedTriggerEffect`).
    pub fn with_duration_player(mut self, player: PlayerFilter) -> Self {
        self.duration_player = Some(player);
        self
    }

    pub fn from_tag(
        trigger: Trigger,
        effects: impl Into<ResolutionProgram>,
        one_shot: bool,
        target_tag: impl Into<TagKey>,
        controller: PlayerFilter,
    ) -> Self {
        Self {
            target_tag: Some(target_tag.into()),
            ..Self::new(trigger, effects, one_shot, Vec::new(), controller)
        }
    }

    pub fn with_target_filter(mut self, filter: ObjectFilter) -> Self {
        self.target_filter = Some(filter);
        self
    }

    pub fn starting_next_turn(mut self) -> Self {
        self.start_next_turn = true;
        self
    }

    pub fn unless_paid_before_trigger(
        mut self,
        player: PlayerFilter,
        cost: crate::cost::TotalCost,
    ) -> Self {
        self.prepayment = Some(DelayedTriggerPrepayment::new(player, cost));
        self
    }

    pub fn with_prior_prevention_event_value(mut self) -> Self {
        self.event_value_from_prior_prevention = true;
        self
    }

    pub fn until_end_of_turn(mut self) -> Self {
        self.duration = ironsmith_core::DelayedTriggerDuration::EndOfTurn;
        self.until_end_of_turn = true;
        self.until_end_of_combat = false;
        self
    }

    pub fn until_end_of_combat(mut self) -> Self {
        self.duration = ironsmith_core::DelayedTriggerDuration::EndOfCombat;
        self.until_end_of_combat = true;
        self.until_end_of_turn = false;
        self
    }

    pub fn until_controller_next_turn(mut self) -> Self {
        self.duration = ironsmith_core::DelayedTriggerDuration::UntilControllerNextTurn;
        self.until_end_of_turn = false;
        self.until_end_of_combat = false;
        self
    }

    pub fn until_controller_next_turn_end(mut self) -> Self {
        self.duration = ironsmith_core::DelayedTriggerDuration::UntilControllerNextTurnEnd;
        self.until_end_of_turn = false;
        self.until_end_of_combat = false;
        self
    }

    /// "For as long as this creature remains tapped": the registration ends
    /// once the ability's source untaps or leaves the battlefield.
    pub fn until_source_untaps(mut self) -> Self {
        self.duration = ironsmith_core::DelayedTriggerDuration::WhileSourceTapped;
        self.until_end_of_turn = false;
        self.until_end_of_combat = false;
        self
    }

    pub fn with_leading_duration_surface(mut self) -> Self {
        self.leading_duration_surface = true;
        self
    }

    pub fn with_either_of_watched_objects_surface(mut self) -> Self {
        self.either_of_watched_objects = true;
        self
    }

    pub fn with_source_collection_scope(mut self, scope: Option<ironsmith_core::effect::SourceCollectionScope>) -> Self {
        self.source_collection_scope = scope; self
    }

    pub fn while_any_tagged_object_in_zone(
        mut self,
        tag: impl Into<TagKey>,
        zone: crate::zone::Zone,
    ) -> Self {
        self.while_any_tagged_object_in_zone = Some((tag.into(), zone));
        self
    }

    pub fn watch_ability_source(mut self) -> Self {
        self.watch_ability_source = true;
        self
    }

    pub fn with_ability_source(mut self, source: crate::ids::ObjectId) -> Self {
        self.ability_source = Some(source);
        self
    }

    pub fn watch_all_object_targets(mut self) -> Self {
        self.watch_all_object_targets = true;
        self
    }
}

/// "At the beginning of the end step on your next turn" / "... declare
/// attackers step on your next turn" / "the next turn's end step": the
/// registration names one specific turn (CR 603.7). If that turn passes
/// without the step (Time Stop ends the turn), the ability never triggers
/// and must not wait for a later turn's step. Returns
/// `(expires_at_turn, expires_after_controller_turn_after)` bindings.
/// "Your next upkeep" / "the next draw step" name the next occurrence of a
/// step rather than a turn, so they are left unbound.
fn next_turn_step_binding(trigger: &Trigger, current_turn: u32) -> (Option<u32>, Option<u32>) {
    let player = if let Some(t) = trigger.downcast_ref::<crate::triggers::BeginningOfEndStepTrigger>() {
        &t.player
    } else if let Some(t) =
        trigger.downcast_ref::<crate::triggers::BeginningOfDeclareAttackersStepTrigger>()
    {
        &t.player
    } else if let Some(t) = trigger.downcast_ref::<crate::triggers::BeginningOfCombatTrigger>() {
        &t.player
    } else if let Some(t) = trigger.downcast_ref::<crate::triggers::BeginningOfMainPhaseTrigger>() {
        &t.player
    } else if let Some(t) = trigger.downcast_ref::<crate::triggers::BeginningOfCleanupStepTrigger>()
    {
        &t.player
    } else {
        return (None, None);
    };
    match player {
        PlayerFilter::You => (None, Some(current_turn)),
        PlayerFilter::Any => (Some(current_turn.saturating_add(1)), None),
        _ => (None, None),
    }
}

/// "When they lose the game" (Miss Highwater): the player the resolving
/// ability names ("they") is fixed when the registration is created, so the
/// delayed ability watches that exact player rather than whoever the loop
/// variable names later.
fn bind_lose_game_player(trigger: &Trigger, ctx: &ExecutionContext) -> Option<Trigger> {
    let player = ctx.iteration.iterated_player?;
    if let Some(loss) = trigger.downcast_ref::<crate::triggers::PlayerLosesGameTrigger>()
        && loss.player == crate::target::PlayerFilter::IteratedPlayer
    {
        return Some(Trigger::player_loses_game(crate::target::PlayerFilter::Specific(player)));
    }
    let qualified = trigger.downcast_ref::<crate::triggers::ConditionQualifiedTrigger>()?;
    let inner = bind_lose_game_player(&qualified.trigger, ctx)?;
    Some(Trigger::condition_qualified(
        inner,
        qualified.condition.clone(),
        qualified.surface.clone(),
        qualified.stun_counter_reminder_surface,
    ))
}

/// "If you do, at the beginning of the next end step, create a token that's a
/// copy of that artifact" (Esoteric Duplicator, after a sacrifice): the
/// delayed instruction names the object as it last existed on the
/// battlefield (CR 400.7, 608.2h, 707.2). Pinning re-points a live tag at the
/// card's new-zone incarnation, so keep the departed battlefield snapshot as
/// the tag's pre-move history, which LKI readers consult first.
fn retain_departed_battlefield_history(
    game: &GameState,
    ctx: &ExecutionContext,
    tagged_objects: &mut std::collections::HashMap<TagKey, Vec<crate::snapshot::ObjectSnapshot>>,
) {
    let event_snapshot = ctx
        .triggering_event
        .as_ref()
        .and_then(|event| event.snapshot())
        .filter(|snapshot| snapshot.zone == crate::zone::Zone::Battlefield);
    let mut histories = Vec::new();
    for (tag, snapshots) in tagged_objects.iter() {
        if tag.as_str().starts_with("__") || snapshots.is_empty() {
            continue;
        }
        let history_tag = TagKey::from(format!("__pre_move_history__{}", tag.as_str()));
        if tagged_objects.contains_key(&history_tag) {
            continue;
        }
        let departed = snapshots
            .iter()
            .filter_map(|snapshot| {
                let battlefield = if snapshot.zone == crate::zone::Zone::Battlefield {
                    snapshot
                } else {
                    event_snapshot.filter(|event| event.stable_id == snapshot.stable_id)?
                };
                game.object(battlefield.object_id)
                    .is_none_or(|object| object.zone != crate::zone::Zone::Battlefield)
                    .then(|| battlefield.clone())
            })
            .collect::<Vec<_>>();
        if departed.len() == snapshots.len() {
            histories.push((history_tag, departed));
        }
    }
    tagged_objects.extend(histories);
}

/// "Choose a card name. Whenever a creature with the chosen name deals combat
/// damage to a player this turn, ..." (The Clone Saga): the name is this
/// resolution's choice, recorded on its source. The source may leave (a
/// Saga is sacrificed after its last chapter), so the registration binds the
/// literal name now rather than reading the departed source later (CR 607.2d).
fn bind_chosen_name_trigger(
    trigger: &Trigger,
    ctx: &ExecutionContext,
    game: &GameState,
) -> Option<Trigger> {
    const CHOSEN_NAME: &str = "{chosen name}";
    let names = game.chosen_named_option(ctx.source)?;
    let names: Vec<&str> = names.lines().map(str::trim).filter(|name| !name.is_empty()).collect();
    let [name] = names.as_slice() else { return None };
    fn bind(filter: &mut ObjectFilter, name: &str) -> bool {
        let mut changed = false;
        if filter.name.as_deref() == Some(CHOSEN_NAME) {
            filter.name = Some(name.to_string());
            changed = true;
        }
        for branch in &mut filter.any_of {
            changed |= bind(branch, name);
        }
        changed
    }
    let rebuilt = if let Some(native) =
        trigger.downcast_ref::<crate::triggers::DealsCombatDamageToPlayerTrigger>()
    {
        let mut native = native.clone();
        if !bind(&mut native.filter, name) {
            return None;
        }
        Trigger::new(native)
    } else {
        return None;
    };
    Some(match trigger.intro_surface() {
        Some(intro) => rebuilt.with_intro_surface(intro),
        None => rebuilt,
    })
}

crate::effect_defaults!(ScheduleDelayedTriggerEffect => ScheduleDelayedTriggerEffect;
    TargetingCapability, CostCapability, PreparedActionCapability, ManaProductionCapability
);

impl crate::effects::EffectStructure for ScheduleDelayedTriggerEffect {
    fn visit_child_effects(&self, visitor: &mut dyn FnMut(&Effect)) {
        for effect in self.effects.all_effects() {
            visitor(effect);
        }
        if let Some(prepayment) = &self.prepayment {
            crate::ability::visit_total_cost_owned_effects(&prepayment.cost, visitor);
        }
    }
}

impl crate::effects::EffectForecast for ScheduleDelayedTriggerEffect {
    fn primary_execution_category(&self) -> EffectExecutionCategory {
        EffectExecutionCategory::DelayedTriggerRegistration
    }
}

impl EffectExecutor for ScheduleDelayedTriggerEffect {
    fn execute(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<EffectOutcome, ExecutionError> {
        // A future "exile it instead and return it at the next end
        // step" schedules from each replacement, never from the original
        // spell. Use a per-move reference, not the source-wide exile pool.
        if self.one_shot && self.target_tag.is_none() && self.target_objects.is_empty()
            && let [only] = self.effects.flattened_default_effects()
            && let Some(tagged) = only.downcast_ref::<crate::effects::TaggedEffect>()
            && let Some(returned) = tagged.effect.downcast_ref::<crate::effects::ReturnAllToBattlefieldEffect>()
            && returned.filter.zone == Some(crate::zone::Zone::Exile)
            && let [link] = returned.filter.tagged_constraints.as_slice()
            && link.tag.as_str() == crate::tag::SOURCE_EXILED_TAG
            && link.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
        {
            let tag = TagKey::from(crate::tag::ZONE_REPLACEMENT_OBJECT_TAG);
            let mut returned = returned.clone();
            returned.filter.tagged_constraints[0].tag = tag.clone();
            let mut tagged = tagged.clone();
            tagged.effect = Box::new(Effect::new(returned));
            let mut schedule = self.clone();
            schedule.target_tag = Some(tag.clone());
            schedule.target_filter = Some(ObjectFilter::tagged(tag).in_zone(crate::zone::Zone::Exile));
            schedule.effects = vec![Effect::new(tagged)].into();
            if game.effect_store.replacement_effects.bind_exile_return(ctx.source, Effect::new(schedule)) {
                return Ok(EffectOutcome::resolved());
            }
        }
        // The effect that scheduled this has usually just changed the board, and
        // everything below reads calculated characteristics — the filter context
        // snapshots targets, and the queued trigger snapshots its source.
        // Refreshing once is cheaper than letting each of those reads rebuild
        // every continuous effect from scratch.
        game.refresh_continuous_state().map_err(ExecutionError::ContinuousDiscovery)?;
        // New attack/damage observations start their own exact role. Other
        // delayed bodies inherit a selected actor at registration time.
        let bound_trigger = if let Some(watcher) = self.trigger.downcast_ref::<crate::triggers::SpellCastThroughPermissionTrigger>() {
            for grant in &mut game.effect_store.grant_registry.grants {
                if grant.permission_identity.as_ref().is_some_and(|identity| ctx.last_play_permissions.contains(identity)) {
                    grant.play_from_constraints.requires_cast_receipt = true;
                }
            }
            Trigger::new(crate::triggers::SpellCastThroughPermissionTrigger {
                permissions: ctx.last_play_permissions.clone(),
                include_land_plays: watcher.include_land_plays,
            })
        } else if self.trigger.downcast_ref::<crate::triggers::BeginningOfAddedCombatTrigger>().is_some() {
            let Some(order) = ctx.combat.last_added_combat_order else {
                return Ok(EffectOutcome::resolved());
            };
            Trigger::new(crate::triggers::BeginningOfAddedCombatTrigger { order: Some(order) })
        } else if let Some(step) = self.trigger.downcast_ref::<crate::triggers::BeginningOfDeclareAttackersStepTrigger>()
            && let PlayerFilter::OwnerOf(crate::target::ObjectRef::Tagged(tag)) = &step.player
            && let Some(owner) = ctx.get_tagged(tag).map(|snapshot| snapshot.owner).or_else(|| {
                // "Exile this ... at the beginning of its owner's next
                // declare attackers step". The antecedent is the exiled
                // source, not the active player at registration.
                if tag.as_str() != "__it__" {
                    return None;
                }
                let id = resolve_source_object_id(game, ctx)?;
                game.object(id).filter(|obj| obj.zone == crate::zone::Zone::Exile).map(|obj| obj.owner)
            })
        {
            Trigger::new(crate::triggers::BeginningOfDeclareAttackersStepTrigger::new(
                PlayerFilter::Specific(owner),
            ))
        } else if let Some(bound) = bind_lose_game_player(&self.trigger, ctx) {
            bound
        } else if let Some(bound) = bind_chosen_name_trigger(&self.trigger, ctx, game) {
            bound
        } else { self.trigger.clone() };
        let new_combat_observation = self.trigger.subscribed_kinds().is_some_and(|kinds|
            kinds.iter().any(|kind| matches!(kind, crate::events::EventKind::CreatureAttacked
                | crate::events::EventKind::PlayerAttackDeclaration
                | crate::events::EventKind::CreatureAttackedAndUnblocked
                | crate::events::EventKind::CreatureBecameBlocked | crate::events::EventKind::Damage)));
        let needs_defender = self.effects.all_effects().iter()
            .any(|effect| effect.0.mentions_player_filter(&crate::target::PlayerFilter::Defending))
            || self.duration_player.as_ref().is_some_and(|player|
                player.mentions_player_filter(&crate::target::PlayerFilter::Defending));
        let defending_player_reference = if needs_defender && !new_combat_observation {
            if !ctx.bind_defending_player(game)? { return Ok(EffectOutcome::resolved()); }
            ctx.combat.defending_player_reference.or_else(|| ctx.combat.defending_player
                .map(crate::combat_state::DefendingPlayerReference::Selected))
        } else { None };
        let controller_id = resolve_player_filter(game, &self.controller, ctx)?;
        if let Some(name) = &self.persistent_player_rule {
            super::trigger_queue::try_queue_delayed_trigger(game,
                super::trigger_queue::DelayedTriggerConfig::new(self.trigger.clone(), self.effects.clone(), false, Vec::new(), controller_id)
                    .as_persistent_player_rule(name.clone(), self.intervening_if.clone()))?;
            return Ok(EffectOutcome::resolved());
        }

        // Watching the ability source means this exact incarnation. A
        // source that left before registration must not turn a blinked new
        // permanent into the delayed event's subject. Explicit source moves
        // performed by the resolving program update ctx.source themselves.
        // Non-watcher delayed effects retain their existing narrow zone-move
        // reference exceptions (for example a source Aura's graveyard card).
        let ability_source = self.ability_source.or_else(|| {
            // A delayed exile of tokens "created with" the source needs
            // its original incarnation (CR 607.2c), not the card that
            // arrived in a graveyard. Resolve the set of tokens later,
            // since a pending activation can still create more.
            let linked_tokens = self.effects.flattened_default_effects().iter().any(|effect| {
                effect.downcast_ref::<crate::effects::ExileEffect>().is_some_and(|exile|
                    matches!(exile.spec.base(), crate::target::ChooseSpec::All(filter)
                        if filter.created_with_source))
            });
            if self.watch_ability_source || linked_tokens {
                Some(ctx.source)
            } else {
                resolve_source_object_id(game, ctx)
            }
        }).unwrap_or(ctx.source);
        let duration_player = self
            .duration_player
            .as_ref()
            .map(|player| resolve_player_filter(game, player, ctx))
            .transpose()?;
        let filter_ctx = ctx.filter_context(game);
        let mut tagged_players = filter_ctx.tagged_players.clone();
        // "they draw a card at the beginning of the next end step" (Horn of
        // Plenty): the player bound when the registration is created stays
        // "that player" for the delayed ability. `IteratedPlayer` falls back
        // to the `__it__` player tag when no loop binds it at resolution.
        if let Some(player) = ctx.iteration.iterated_player {
            tagged_players
                .entry("__it__".into())
                .or_insert_with(|| vec![player]);
        }
        if let Some(player) = duration_player {
            tagged_players.insert(
                ironsmith_core::DELAYED_DURATION_PLAYER_TAG.into(),
                vec![player],
            );
        }
        if !ctx.targets_are_cost_choices {
            let mut target_players = ctx
                .targets
                .iter()
                .filter_map(|target| match target {
                    crate::effects::ResolvedTarget::Player(player) => Some(*player),
                    crate::effects::ResolvedTarget::Object(_) => None,
                })
                .collect::<Vec<_>>();
            target_players.sort_unstable();
            target_players.dedup();
            if !target_players.is_empty() {
                tagged_players
                    .entry(crate::tag::DELAYED_TARGET_PLAYERS_TAG.into())
                    .or_insert(target_players);
            }
        }
        let prepayment = self
            .prepayment
            .as_ref()
            .map(|payment| {
                resolve_player_filter(game, &payment.player, ctx).map(|player| {
                    crate::triggers::PendingDelayedTriggerPayment {
                        player,
                        cost: payment.cost.clone(),
                        source: ability_source,
                    }
                })
            })
            .transpose()?;
        let prevention_shield = if self.event_value_from_prior_prevention {
            match ctx.last_prevention_shield {
                Some(shield) => Some(shield),
                // "The next time ... prevent that damage. When damage is
                // prevented this way, ..." (New Way Forward): a next-time
                // replacement has no shield identity; the delayed ability is
                // linked to this source's prevention events instead.
                None if self
                    .trigger
                    .downcast_ref::<crate::triggers::DamagePreventedThisWayTrigger>()
                    .is_some() =>
                {
                    None
                }
                None => {
                    return Err(ExecutionError::UnresolvableValue(
                        "delayed prevention metric requires a prior prevention shield"
                            .to_string(),
                    ));
                }
            }
        } else {
            None
        };
        let mut tagged_objects = ctx.tagged_objects.clone();
        if !ctx.targets_are_cost_choices {
            for (idx, target) in ctx.targets.iter().enumerate() {
                let crate::effects::ResolvedTarget::Object(object_id) = target else {
                    continue;
                };
                // An earlier instruction may already have moved the target.
                // Preserve its owner and controller for delayed references
                // without following the card into a new incarnation.
                let tag = TagKey::from(format!("targeted_{idx}"));
                if let Some(snapshot) = game.object(*object_id)
                    .map(|object| crate::snapshot::ObjectSnapshot::from_object_with_calculated_characteristics(object, game))
                    .or_else(|| ctx.target_snapshots.get(object_id).cloned())
                {
                    tagged_objects.entry(tag).or_insert_with(|| vec![snapshot]);
                }
            }
        }

        if let Some(scope) = &self.source_collection_scope {
            let outcome = ctx.get_outcome(scope.capture_from).ok_or_else(|| ExecutionError::IncompleteEvidence("source collection lacks its exact producing action receipt".into()))?;
            let expected=match scope.capture_action {
                ironsmith_core::PriorEffectAction::Exiled=>crate::zone::Zone::Exile,
                ironsmith_core::PriorEffectAction::Returned|ironsmith_core::PriorEffectAction::PutIntoHand=>crate::zone::Zone::Hand,
                ironsmith_core::PriorEffectAction::PutIntoGraveyard=>crate::zone::Zone::Graveyard,
                ironsmith_core::PriorEffectAction::PutOntoBattlefield=>crate::zone::Zone::Battlefield,
                _=>return Err(ExecutionError::IncompleteEvidence("source collection requires a movement-arrival action".into())),
            };
            let facts=&outcome.instruction_result().execution_facts;
            let mut originals=Vec::new();let mut known=false;
            for fact in facts {
                if let crate::effect::ExecutionFact::OriginalZoneMoveObjects(moves)=fact {
                    known=true;
                    originals.extend(moves.iter().map(|(_,_,arrival)|arrival.clone()));
                }
            }
            if !known {
                for fact in facts {
                    if let crate::effect::ExecutionFact::OriginalZoneMoveCards(cards)=fact {known=true;originals.extend(cards.iter().cloned());}
                }
            }
            if !known {return Err(ExecutionError::IncompleteEvidence("source collection lacks exact original movement arrivals".into()));}
            let mut seen=std::collections::HashSet::new();
            let objects=originals.into_iter().filter(|snapshot|snapshot.zone==expected && snapshot.zone==scope.zone
                && game.object(snapshot.object_id).is_some_and(|object|object.zone==scope.zone && object.stable_id==snapshot.stable_id && game.find_object_by_stable_id(snapshot.stable_id)==Some(snapshot.object_id))
                && seen.insert(snapshot.object_id)).collect::<Vec<_>>();
            if objects.is_empty() { return Ok(EffectOutcome::count(0)); }
            tagged_objects.insert(scope.tag.clone(), objects);
        }
        if let Some((tag, zone)) = &self.while_any_tagged_object_in_zone
            && !tagged_collection_has_object_in_zone(game, &tagged_objects, tag, *zone)
        {
            return Ok(EffectOutcome::count(0));
        }
        // CR 611.2b: a "for as long as this remains tapped" registration whose
        // source already untapped (or left) does nothing.
        let while_source_tapped = (self.duration
            == ironsmith_core::DelayedTriggerDuration::WhileSourceTapped)
            .then_some(ability_source);
        if while_source_tapped.is_some_and(|source| {
            !crate::triggers::check::delayed_source_remains_tapped(game, source)
        }) {
            return Ok(EffectOutcome::count(0));
        }

        let (next_turn_expires_at, next_turn_anchor) = if self.start_next_turn
            && ctx.created_extra_turn_index.is_none()
            && self.duration_player.is_none()
        {
            next_turn_step_binding(&bound_trigger, game.turn.turn_number)
        } else {
            (None, None)
        };
        if let Some(tag) = &self.target_tag {
            let Some(tagged) = tagged_objects.get(tag) else {
                return Ok(EffectOutcome::count(0));
            };
            // "Return ... When that permanent enters" observes the
            // immediately preceding move. A watcher registered now would
            // miss that event, and a later reentry is a different object.
            if self.one_shot && self.target_filter.is_none()
                && bound_trigger.downcast_ref::<crate::triggers::ZoneChangeTrigger>()
                    .is_some_and(|change| change.this_object
                        && change.to == crate::zone::Zone::Battlefield.into())
                && let [snapshot] = tagged.as_slice()
                && let Some(id) = crate::effects::helpers::resolve_tagged_object_id(game, ctx, snapshot)
                && ctx.resolution_object_id_floor.is_some_and(|floor| id.0 >= floor.0)
                && game.object(id).is_some_and(|obj| obj.zone == crate::zone::Zone::Battlefield)
                && let [effect] = self.effects.flattened_default_effects()
                && let Some(target) = effect.0.get_target_spec().filter(|spec| spec.is_target())
            {
                let followup = crate::effects::ReflexiveTriggerEffect::new(
                    crate::effect::EffectId::REPLACED_EVENT,
                    crate::effect::EffectPredicate::Happened,
                    vec![effect.clone()], vec![target.clone()],
                );
                return followup.queue_from_outcome(game, ctx, EffectOutcome::count(1));
            }
            let mut filter_ctx = ctx.filter_context(game);
            filter_ctx.tagged_objects = tagged_objects.clone();
            let mut matched = 0i32;
            for snapshot in tagged {
                if let Some(filter) = &self.target_filter
                    && !filter.matches_snapshot(snapshot, &filter_ctx, game)
                {
                    continue;
                }
                let mut delayed_tagged_objects = tagged_objects.clone();
                delayed_tagged_objects.insert(tag.clone(), vec![snapshot.clone()]);
                crate::effects::helpers::pin_tagged_objects_to_current(
                    game,
                    ctx,
                    &mut delayed_tagged_objects,
                );
                let delayed = DelayedTriggerTemplate::new(
                    bound_trigger.clone(),
                    ctx.bind_definition_scope_program(self.effects.clone()),
                    self.one_shot,
                    controller_id,
                )
                // A tagged watched subject owns a declared collection. This
                // also makes its ordinary source-relative body and live controller
                // references refer to that exact recipient incarnation.
                .with_ability_source(Some(if self.source_collection_scope.is_some() { snapshot.object_id } else { ability_source }))
                .with_linked_exile_owner(ctx.linked_exile_owner.clone())
                .with_source_number_owner(ctx.source_number_owner.clone())
        .with_x_value(ctx.x_value)
                .with_not_before_turn(if self.start_next_turn {
                    Some(game.turn.turn_number.saturating_add(1))
                } else {
                    None
                })
                .with_expires_at_turn(if self.until_end_of_turn {
                    Some(game.turn.turn_number)
                } else {
                    next_turn_expires_at
                })
                .with_expires_before_controller_turn_after(
                    (self.duration
                        == ironsmith_core::DelayedTriggerDuration::UntilControllerNextTurn)
                        .then_some(game.turn.turn_number),
                )
                .with_expires_after_controller_turn_after(
            (self.duration == ironsmith_core::DelayedTriggerDuration::UntilControllerNextTurnEnd)
                .then_some(game.turn.turn_number)
                .or(next_turn_anchor),
        )
        .with_expires_at_end_of_combat(self.until_end_of_combat)
                .with_bound_extra_turn_index(
                    self.start_next_turn
                        .then_some(ctx.created_extra_turn_index)
                        .flatten(),
                )
                .while_any_tagged_object_in_zone_opt(self.while_any_tagged_object_in_zone.clone())
        .with_source_collection_scope(self.source_collection_scope.clone())
                .while_source_tapped(while_source_tapped)
                .with_tagged_objects(delayed_tagged_objects)
                .with_tagged_players(tagged_players.clone())
                .with_defending_player_reference(defending_player_reference)
                .with_prepayment(prepayment.clone())
                .with_prevention_shield(prevention_shield);
                queue_delayed_from_template(
                    game,
                    DelayedWatcherIdentity::combined(if self.watch_ability_source && self.source_collection_scope.is_none() {
                        vec![ability_source]
                    } else {
                        vec![snapshot.object_id]
                    }),
                    delayed,
                );
                matched += 1;
            }
            return Ok(EffectOutcome::count(matched));
        }

        let mut tagged_objects = tagged_objects;
        retain_departed_battlefield_history(game, ctx, &mut tagged_objects);
        crate::effects::helpers::pin_tagged_objects_to_current(game, ctx, &mut tagged_objects);
        // CR 603.8: "When <this> is no longer on the battlefield" is a state.
        // If the watched source has already left (a phased-out permanent is
        // still on the battlefield), it is true now, so the ability triggers
        // at once and is put on the stack the next time a player would
        // receive priority, rather than waiting for a leave that happened.
        if self.fires_if_watched_source_absent
            && self.watch_ability_source
            && game.object(ability_source).is_none_or(|object| object.zone != crate::zone::Zone::Battlefield)
        {
            let effects = ctx
                .bind_definition_scope_program(self.effects.clone())
                .flattened_default_effects()
                .to_vec();
            crate::effects::composition::queue_reflexive_trigger(
                game,
                ability_source,
                controller_id,
                effects,
                tagged_objects,
            );
            return Ok(EffectOutcome::count(1));
        }
        let mut delayed_effects = self.effects.clone();
        // "Reveal until you reveal that many ..." uses the size of the
        // completed exile action. The delayed trigger's live object references
        // may shrink before the end step (tokens, commander zone changes).
        // Only bind an unqualified count, never a test of what remains exiled.
        if let [child] = self.effects.flattened_default_effects()
            && let Some(sequence) = child.downcast_ref::<crate::effects::SequenceEffect>()
            && let Some(consult) = sequence.effects.first()
                .and_then(|effect| effect.downcast_ref::<crate::effects::ConsultTopOfLibraryEffect>())
            && let crate::effects::ConsultTopOfLibraryStopRule::MatchCount(value) = &consult.stop_rule
            && let crate::effect::Value::Count(filter) = value.unhinted()
            && let [constraint] = filter.tagged_constraints.as_slice()
            && *filter == ObjectFilter::tagged(constraint.tag.clone())
            && let Some(exiled) = ctx.get_tagged_all(&constraint.tag)
            && (constraint.tag.as_str().starts_with("__sentence_helper_exiled_")
                || exiled.iter().all(|object| object.zone == crate::zone::Zone::Exile))
        {
            let mut consult = consult.clone();
            consult.stop_rule = crate::effects::ConsultTopOfLibraryStopRule::MatchCount(
                crate::effect::Value::Fixed(exiled.len() as i32),
            );
            let mut sequence = sequence.clone();
            sequence.effects[0] = Effect::new(consult);
            delayed_effects = vec![Effect::new(sequence)].into();
        }
        // The delayed trigger resolves outside the object iteration that
        // created it. "Destroy that object" follows this incarnation only.
        if let Some(object) = ctx.iteration.iterated_object
            && let [child] = self.effects.flattened_default_effects()
            && let Some(destroy) = child.downcast_ref::<crate::effects::DestroyEffect>()
            && matches!(destroy.spec.base(), crate::target::ChooseSpec::Iterated)
        {
            let mut bound = destroy.clone();
            bound.spec = crate::target::ChooseSpec::SpecificObject(object);
            delayed_effects = vec![Effect::new(bound)].into();
        }
        // A delayed "for each ... returned this way" refers to the
        // completed instruction in this resolution. Its receipts do not
        // travel to the trigger, and tokens may cease to exist before then.
        if let [child] = self.effects.flattened_default_effects()
            && let Some(tagged) = child.downcast_ref::<crate::effects::TaggedEffect>()
            && let Some(create) = tagged.effect.downcast_ref::<crate::effects::CreateTokenEffect>()
            && let crate::effect::Value::PriorEffectMetric { effect_id, query } = create.count.unhinted()
            && query.action == Some(ironsmith_core::PriorEffectAction::Returned)
            && ctx.get_outcome(*effect_id).is_some()
        {
            let mut create = create.clone();
            create.count = crate::effects::helpers::resolve_value(game, &create.count, ctx)?.into();
            let mut tagged = tagged.clone();
            tagged.effect = Box::new(Effect::new(create));
            delayed_effects = vec![Effect::new(tagged)].into();
        }
        // "Destroy target ... at end of combat" identifies its target now.
        // The delayed trigger neither targets again nor retests blocking.
        if let [crate::effects::ResolvedTarget::Object(object)] = ctx.targets.as_slice()
            && !ctx.targets_are_cost_choices
            && let [child] = self.effects.flattened_default_effects()
            && let Some(destroy) = child.downcast_ref::<crate::effects::DestroyEffect>()
            && destroy.spec.is_target()
            && matches!(destroy.spec.base(), crate::target::ChooseSpec::Object(filter) if filter.blocking)
        {
            let mut bound = destroy.clone();
            bound.spec = crate::target::ChooseSpec::SpecificObject(*object);
            delayed_effects = vec![Effect::new(bound)].into();
        }
        let delayed = DelayedTriggerTemplate::new(
            bound_trigger.clone(),
            ctx.bind_definition_scope_program(delayed_effects),
            self.one_shot,
            controller_id,
        )
        .with_ability_source(Some(ability_source))
        .with_linked_exile_owner(ctx.linked_exile_owner.clone())
        .with_source_number_owner(ctx.source_number_owner.clone())
        .with_x_value(ctx.x_value)
        .with_not_before_turn(if self.start_next_turn {
            Some(game.turn.turn_number.saturating_add(1))
        } else {
            None
        })
        .with_expires_at_turn(if self.until_end_of_turn {
            Some(game.turn.turn_number)
        } else {
            next_turn_expires_at
        })
        .with_expires_before_controller_turn_after(
            (self.duration == ironsmith_core::DelayedTriggerDuration::UntilControllerNextTurn)
                .then_some(game.turn.turn_number),
        )
        .with_expires_after_controller_turn_after(
            (self.duration == ironsmith_core::DelayedTriggerDuration::UntilControllerNextTurnEnd)
                .then_some(game.turn.turn_number)
                .or(next_turn_anchor),
        )
        .with_expires_at_end_of_combat(self.until_end_of_combat)
        // "At the beginning of that turn's end step" after "take an extra turn
        // after this one" (Final Fortune): the trigger belongs to that extra
        // turn, not merely to the next turn (CR 500.7, 603.7).
        .with_bound_extra_turn_index(
            self.start_next_turn
                .then_some(ctx.created_extra_turn_index)
                .flatten(),
        )
        .while_any_tagged_object_in_zone_opt(self.while_any_tagged_object_in_zone.clone())
        .with_source_collection_scope(self.source_collection_scope.clone())
        .while_source_tapped(while_source_tapped)
        .with_tagged_objects(tagged_objects)
        .with_tagged_players(tagged_players)
        .with_defending_player_reference(defending_player_reference)
        .with_prepayment(prepayment)
        .with_prevention_shield(prevention_shield);
        let mut watched_targets = if self.watch_all_object_targets {
            ctx.targets
                .iter()
                .filter_map(|target| match target {
                    crate::effects::ResolvedTarget::Object(object_id) => Some(*object_id),
                    _ => None,
                })
                .collect::<Vec<_>>()
        } else {
            self.target_objects.clone()
        };
        if self.watch_all_object_targets
            && let Some(filter) = &self.target_filter
        {
            let filter_ctx = ctx.filter_context(game);
            watched_targets.retain(|object_id| {
                game.object(*object_id)
                    .is_some_and(|object| filter.matches(object, &filter_ctx, game))
            });
        }
        watched_targets.sort_unstable();
        watched_targets.dedup();

        queue_delayed_from_template(
            game,
            if self.watch_all_object_targets {
                DelayedWatcherIdentity::per_object(watched_targets)
            } else {
                DelayedWatcherIdentity::combined(if self.watch_ability_source {
                    vec![ability_source]
                } else {
                    watched_targets
                })
            },
            delayed,
        );

        Ok(EffectOutcome::resolved())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::{CardBuilder, PowerToughness};
    use crate::effect::Effect;
    use crate::effects::ExecutionContext;
    use crate::game_loop::{put_triggers_on_stack, resolve_stack_entry};
    use crate::ids::{CardId, PlayerId};
    use crate::mana::{ManaCost, ManaSymbol};
    use crate::snapshot::ObjectSnapshot;
    use crate::target::ChooseSpec;
    use crate::triggers::TriggerQueue;
    use crate::types::CardType;
    use crate::zone::Zone;

    fn setup_game() -> GameState {
        crate::tests::test_helpers::setup_two_player_game()
    }

    #[test]
    fn test_schedule_delayed_trigger_captures_tagged_objects() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();

        let card = CardBuilder::new(CardId::from_raw(991), "Tagged Creature")
            .mana_cost(ManaCost::from_pips(vec![
                vec![ManaSymbol::Generic(1)],
                vec![ManaSymbol::Green],
            ]))
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();
        let graveyard_id = game.create_object_from_card(&card, alice, Zone::Graveyard);
        let snapshot = ObjectSnapshot::from_object(
            game.object(graveyard_id)
                .expect("graveyard object should exist"),
            &game,
        );

        let mut ctx = ExecutionContext::new_default(source, alice);
        ctx.tag_object("triggering", snapshot.clone());

        let effect = ScheduleDelayedTriggerEffect::new(
            Trigger::beginning_of_end_step(PlayerFilter::Any),
            vec![Effect::new(
                crate::effects::MoveToZoneEffect::return_from_graveyard(
                    crate::target::ChooseSpec::Tagged("triggering".into()),
                    false,
                ),
            )],
            true,
            Vec::new(),
            PlayerFilter::You,
        );

        let outcome = effect
            .execute(&mut game, &mut ctx)
            .expect("schedule should resolve");
        assert_eq!(outcome.status, crate::effect::OutcomeStatus::Succeeded);
        assert_eq!(game.effect_store.delayed_triggers.len(), 1);

        let delayed = &game.effect_store.delayed_triggers[0];
        let tagged = delayed
            .tagged_objects
            .get("triggering")
            .expect("captured triggering tag");
        assert_eq!(tagged.len(), 1);
        assert_eq!(tagged[0].object_id, snapshot.object_id);
    }

    #[test]
    fn enter_watcher_created_after_the_return_does_not_see_that_entry() {
        // CR 603.2: an ability triggers when its event occurs. A delayed
        // trigger created after the return resolved was not there to see the
        // entry, so it does not fire for it, nor for an unrelated entry.
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let source_card = CardBuilder::new(CardId::from_raw(980), "Linked Return Spell")
            .card_types(vec![CardType::Sorcery])
            .build();
        let source = game.create_object_from_card(&source_card, alice, Zone::Stack);
        let permanent_card = CardBuilder::new(CardId::from_raw(981), "Returned Permanent")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();
        let watched = game.create_object_from_card(&permanent_card, bob, Zone::Graveyard);
        let decoy_card = CardBuilder::new(CardId::from_raw(982), "Unrelated Permanent")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(1, 1))
            .build();
        let decoy = game.create_object_from_card(&decoy_card, bob, Zone::Graveyard);

        let mut ctx = ExecutionContext::new_default(source, alice);
        crate::effects::TaggedEffect::new(
            "returned",
            Effect::new(crate::effects::MoveToZoneEffect::return_from_graveyard(
                ChooseSpec::SpecificObject(watched),
                false,
            )),
        )
        .execute(&mut game, &mut ctx)
        .expect("watched permanent should return");

        ScheduleDelayedTriggerEffect::from_tag(
            Trigger::this_enters_battlefield(),
            vec![Effect::gain_life(3)],
            true,
            "returned",
            PlayerFilter::You,
        )
        .execute(&mut game, &mut ctx)
        .expect("linked enter watcher should register");
        assert_eq!(game.effect_store.delayed_triggers.len(), 1);

        game.move_object_by_effect(decoy, Zone::Battlefield)
            .expect("decoy should enter after the watcher exists");

        let life_before = game.player(alice).expect("Alice should exist").life;
        let mut trigger_queue = TriggerQueue::new();
        crate::game_loop::drain_pending_trigger_events(&mut game, &mut trigger_queue);
        assert!(
            trigger_queue.entries.is_empty(),
            "neither the earlier return nor an unrelated entry fires the watcher"
        );
        assert_eq!(
            game.player(alice).expect("Alice should exist").life,
            life_before
        );
        assert_eq!(
            game.effect_store.delayed_triggers.len(),
            1,
            "the one-shot watcher is not consumed"
        );
    }

    #[test]
    fn test_schedule_delayed_trigger_starting_next_turn_waits_for_next_draw_step() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);

        let effect = ScheduleDelayedTriggerEffect::new(
            Trigger::beginning_of_draw_step(PlayerFilter::You),
            vec![Effect::draw(1)],
            true,
            Vec::new(),
            PlayerFilter::You,
        )
        .starting_next_turn();

        effect
            .execute(&mut game, &mut ctx)
            .expect("schedule should resolve");
        assert_eq!(game.effect_store.delayed_triggers.len(), 1);

        let same_turn_draw = crate::triggers::TriggerEvent::new_with_provenance(
            crate::events::phase::BeginningOfDrawStepEvent::new(alice),
            crate::provenance::ProvNodeId::default(),
        );
        assert!(
            crate::triggers::check_delayed_triggers(&mut game, &same_turn_draw).is_empty(),
            "draw-step trigger should not fire during the turn it was created"
        );

        game.turn.turn_number += 2;
        let next_draw = crate::triggers::TriggerEvent::new_with_provenance(
            crate::events::phase::BeginningOfDrawStepEvent::new(alice),
            crate::provenance::ProvNodeId::default(),
        );
        let triggers = crate::triggers::check_delayed_triggers(&mut game, &next_draw);
        assert_eq!(
            triggers.len(),
            1,
            "draw-step trigger should fire on the next turn's draw step"
        );
    }

    #[test]
    fn scheduled_cleanup_trigger_waits_for_cleanup_step() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);

        let effect = ScheduleDelayedTriggerEffect::new(
            Trigger::beginning_of_cleanup_step(PlayerFilter::Any),
            vec![Effect::draw(1)],
            true,
            Vec::new(),
            PlayerFilter::You,
        );
        effect
            .execute(&mut game, &mut ctx)
            .expect("cleanup schedule should resolve");

        let end_step = crate::triggers::TriggerEvent::new_with_provenance(
            crate::events::phase::BeginningOfEndStepEvent::new(alice),
            crate::provenance::ProvNodeId::default(),
        );
        assert!(
            crate::triggers::check_delayed_triggers(&mut game, &end_step).is_empty(),
            "cleanup action must not fire during the end step"
        );

        let cleanup = crate::triggers::TriggerEvent::new_with_provenance(
            crate::events::phase::BeginningOfCleanupStepEvent::new(alice),
            crate::provenance::ProvNodeId::default(),
        );
        assert_eq!(
            crate::triggers::check_delayed_triggers(&mut game, &cleanup).len(),
            1,
            "cleanup action should fire when the cleanup step begins"
        );
    }

    #[test]
    fn next_cleanup_trigger_exiles_every_captured_tagged_object_once() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);

        let source_card = CardBuilder::new(CardId::from_raw(997), "Delayed Cleanup Source")
            .card_types(vec![CardType::Enchantment])
            .build();
        let source = game.create_object_from_card(&source_card, alice, Zone::Battlefield);
        let token_card = CardBuilder::new(CardId::from_raw(998), "Knight Token")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();
        let token_ids = (0..3)
            .map(|_| game.create_object_from_card(&token_card, alice, Zone::Battlefield))
            .collect::<Vec<_>>();
        let token_snapshots = token_ids
            .iter()
            .map(|object_id| {
                ObjectSnapshot::from_object(
                    game.object(*object_id)
                        .expect("created token should be on the battlefield"),
                    &game,
                )
            })
            .collect::<Vec<_>>();
        let token_stable_ids = token_snapshots
            .iter()
            .map(|snapshot| snapshot.stable_id)
            .collect::<Vec<_>>();

        let mut ctx = ExecutionContext::new_default(source, alice);
        ctx.tag_objects("created_0", token_snapshots);
        let exile_created = crate::effects::MoveToZoneEffect::new(
            ChooseSpec::Tagged("created_0".into()),
            Zone::Exile,
            true,
        )
        .with_target_plural_surface();
        let effect = ScheduleDelayedTriggerEffect::new(
            Trigger::beginning_of_next_cleanup_step(PlayerFilter::Any),
            vec![Effect::new(exile_created)],
            true,
            Vec::new(),
            PlayerFilter::You,
        );
        effect
            .execute(&mut game, &mut ctx)
            .expect("next-cleanup schedule should resolve");
        assert_eq!(game.effect_store.delayed_triggers.len(), 1);

        let end_step = crate::triggers::TriggerEvent::new_with_provenance(
            crate::events::phase::BeginningOfEndStepEvent::new(alice),
            crate::provenance::ProvNodeId::default(),
        );
        assert!(
            crate::triggers::check_delayed_triggers(&mut game, &end_step).is_empty(),
            "next-cleanup action must not fire during the end step"
        );
        assert_eq!(
            game.effect_store.delayed_triggers.len(),
            1,
            "an unrelated event must leave the delayed action armed"
        );

        let cleanup = crate::triggers::TriggerEvent::new_with_provenance(
            crate::events::phase::BeginningOfCleanupStepEvent::new(alice),
            crate::provenance::ProvNodeId::default(),
        );
        let entries = crate::triggers::check_delayed_triggers(&mut game, &cleanup);
        assert_eq!(entries.len(), 1);
        assert!(
            game.effect_store.delayed_triggers.is_empty(),
            "the next-cleanup registration must be consumed by its first match"
        );

        let mut trigger_queue = TriggerQueue::new();
        for entry in entries {
            trigger_queue.add(entry);
        }
        put_triggers_on_stack(&mut game, &mut trigger_queue)
            .expect("next-cleanup action should go on the stack");
        resolve_stack_entry(&mut game).expect("next-cleanup action should resolve");

        for stable_id in token_stable_ids {
            let current_id = game
                .find_object_by_stable_id(stable_id)
                .expect("each created object should still exist in exile");
            assert_eq!(
                game.object(current_id)
                    .expect("exiled object should exist")
                    .zone,
                Zone::Exile
            );
        }

        let second_cleanup = crate::triggers::TriggerEvent::new_with_provenance(
            crate::events::phase::BeginningOfCleanupStepEvent::new(alice),
            crate::provenance::ProvNodeId::default(),
        );
        assert!(
            crate::triggers::check_delayed_triggers(&mut game, &second_cleanup).is_empty(),
            "a one-shot next-cleanup action must not fire again"
        );
    }

    #[test]
    fn scheduled_land_play_trigger_fires_for_the_matching_player() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        let land = CardBuilder::new(CardId::from_raw(992), "Delayed Land")
            .card_types(vec![CardType::Land])
            .build();
        let land_id = game.create_object_from_card(&land, alice, Zone::Battlefield);
        let mut ctx = ExecutionContext::new_default(source, alice);

        let effect = ScheduleDelayedTriggerEffect::new(
            Trigger::player_plays_land(PlayerFilter::You, ObjectFilter::land()),
            vec![Effect::draw(1)],
            true,
            Vec::new(),
            PlayerFilter::You,
        )
        .until_end_of_turn();
        effect
            .execute(&mut game, &mut ctx)
            .expect("schedule should resolve");

        let event = crate::triggers::TriggerEvent::new_with_provenance(
            crate::events::LandPlayedEvent::with_current_snapshot(land_id, alice, Zone::Hand, Zone::Battlefield, &game).unwrap(),
            crate::provenance::ProvNodeId::default(),
        );
        assert_eq!(
            crate::triggers::check_delayed_triggers(&mut game, &event).len(),
            1,
            "scheduled land-play trigger should fire for its controller"
        );
    }

    #[test]
    fn repeating_tagged_trigger_watches_only_the_captured_set_until_controllers_next_turn() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        game.turn.active_player = alice;

        let card = CardBuilder::new(CardId::from_raw(996), "Duration Watcher")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();
        let source = game.create_object_from_card(&card, alice, Zone::Battlefield);
        let chosen_a = game.create_object_from_card(&card, alice, Zone::Battlefield);
        let chosen_b = game.create_object_from_card(&card, alice, Zone::Battlefield);
        let decoy = game.create_object_from_card(&card, alice, Zone::Battlefield);

        let mut ctx = ExecutionContext::new_default(source, alice).with_targets(vec![
            crate::effects::ResolvedTarget::Object(chosen_a),
            crate::effects::ResolvedTarget::Object(chosen_b),
        ]);

        let effect = ScheduleDelayedTriggerEffect::new(
            Trigger::deals_combat_damage(ObjectFilter::source()),
            vec![Effect::draw(1)],
            false,
            Vec::new(),
            PlayerFilter::You,
        )
        .with_target_filter(ObjectFilter::creature())
        .watch_all_object_targets()
        .until_controller_next_turn();
        effect
            .execute(&mut game, &mut ctx)
            .expect("duration-scoped trigger should schedule");
        assert_eq!(
            game.effect_store.delayed_triggers.len(),
            2,
            "one repeating registration should be captured per watched object"
        );

        let combat_damage = |source| {
            crate::triggers::TriggerEvent::new_with_provenance(
                crate::events::DamageEvent::with_cause(
                    source,
                    crate::events::DamageTarget::Player(bob),
                    1,
                    true,
                    crate::events::cause::EventCause::combat_damage(source),
                ),
                crate::provenance::ProvNodeId::default(),
            )
        };

        assert!(
            crate::triggers::check_delayed_triggers(&mut game, &combat_damage(decoy)).is_empty(),
            "an object outside the captured set must not fire the trigger"
        );
        assert_eq!(
            crate::triggers::check_delayed_triggers(&mut game, &combat_damage(chosen_a)).len(),
            1
        );
        assert_eq!(
            crate::triggers::check_delayed_triggers(&mut game, &combat_damage(chosen_a)).len(),
            1,
            "the registration must repeat"
        );

        game.turn.turn_number += 1;
        game.turn.active_player = bob;
        assert_eq!(
            crate::triggers::check_delayed_triggers(&mut game, &combat_damage(chosen_b)).len(),
            1,
            "the registration remains active through intervening turns"
        );

        game.turn.turn_number += 1;
        game.turn.active_player = alice;
        assert!(
            crate::triggers::check_delayed_triggers(&mut game, &combat_damage(chosen_a)).is_empty(),
            "the registration expires before events on its controller's next turn"
        );
        assert!(game.effect_store.delayed_triggers.is_empty());
    }

    #[test]
    fn tagged_leaves_trigger_tracks_chosen_object_and_current_exiled_source() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let source_card = CardBuilder::new(CardId::from_raw(993), "Returning Source")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(3, 3))
            .build();
        let source_battlefield_id =
            game.create_object_from_card(&source_card, alice, Zone::Battlefield);
        let source_snapshot = ObjectSnapshot::from_object(
            game.object(source_battlefield_id)
                .expect("source should be on the battlefield"),
            &game,
        );
        let source_stable_id = source_snapshot.stable_id;
        let source_graveyard_id = game
            .move_object_by_effect(source_battlefield_id, Zone::Graveyard)
            .expect("source should move to the graveyard");
        let source_exile_id = game
            .move_object_by_effect(source_graveyard_id, Zone::Exile)
            .expect("source should move from the graveyard to exile");
        game.take_pending_trigger_events();

        let chosen_card = CardBuilder::new(CardId::from_raw(994), "Chosen Creature")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();
        let chosen_id = game.create_object_from_card(&chosen_card, bob, Zone::Battlefield);
        let chosen_snapshot = ObjectSnapshot::from_object(
            game.object(chosen_id)
                .expect("chosen creature should be on the battlefield"),
            &game,
        );

        let decoy_card = CardBuilder::new(CardId::from_raw(995), "Decoy Creature")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();
        let decoy_id = game.create_object_from_card(&decoy_card, bob, Zone::Battlefield);

        let return_source = crate::effects::MoveToZoneEffect::new(
            ChooseSpec::Object(ObjectFilter::source().in_zone(Zone::Exile)),
            Zone::Battlefield,
            false,
        )
        .under_owner_control();
        let effect = ScheduleDelayedTriggerEffect::from_tag(
            Trigger::this_leaves_battlefield(),
            vec![Effect::new(return_source)],
            true,
            "chosen",
            PlayerFilter::You,
        )
        .with_target_filter(ObjectFilter::creature());

        let mut ctx = ExecutionContext::new_default(source_battlefield_id, alice)
            .with_source_snapshot(source_snapshot);
        ctx.tag_object("chosen", chosen_snapshot);
        effect
            .execute(&mut game, &mut ctx)
            .expect("delayed trigger should be scheduled");

        assert_eq!(game.effect_store.delayed_triggers.len(), 1);
        let delayed = &game.effect_store.delayed_triggers[0];
        assert_eq!(
            delayed.ability_source,
            Some(source_exile_id),
            "the stale pre-zone-change source id should resolve to the current exile object"
        );
        assert_eq!(delayed.ability_source_stable_id, Some(source_stable_id));
        assert_eq!(delayed.target_objects, vec![chosen_id]);
        assert!(!delayed.target_objects.contains(&decoy_id));

        game.move_object_by_effect(decoy_id, Zone::Graveyard)
            .expect("decoy should leave the battlefield");
        let decoy_entries = game
            .take_pending_trigger_events()
            .into_iter()
            .flat_map(|event| crate::triggers::check_delayed_triggers(&mut game, &event))
            .collect::<Vec<_>>();
        assert!(
            decoy_entries.is_empty(),
            "an unrelated creature leaving must not fire the delayed trigger"
        );
        assert_eq!(
            game.effect_store.delayed_triggers.len(),
            1,
            "the one-shot trigger should remain armed after the decoy leaves"
        );

        game.move_object_by_effect(chosen_id, Zone::Graveyard)
            .expect("chosen creature should leave the battlefield");
        let chosen_entries = game
            .take_pending_trigger_events()
            .into_iter()
            .flat_map(|event| crate::triggers::check_delayed_triggers(&mut game, &event))
            .collect::<Vec<_>>();
        assert_eq!(chosen_entries.len(), 1);
        assert_eq!(chosen_entries[0].source, source_exile_id);
        assert_eq!(chosen_entries[0].source_stable_id, source_stable_id);
        assert!(
            game.effect_store.delayed_triggers.is_empty(),
            "the one-shot delayed trigger should be consumed by the chosen creature"
        );

        let mut trigger_queue = TriggerQueue::new();
        for entry in chosen_entries {
            trigger_queue.add(entry);
        }
        put_triggers_on_stack(&mut game, &mut trigger_queue)
            .expect("delayed trigger should go on the stack");
        resolve_stack_entry(&mut game).expect("delayed trigger should resolve");

        let returned_id = game
            .find_object_by_stable_id(source_stable_id)
            .expect("source should still exist after returning from exile");
        let returned = game
            .object(returned_id)
            .expect("returned source object should exist");
        assert_eq!(returned.zone, Zone::Battlefield);
        assert_eq!(returned.owner, alice);
        assert_eq!(game.controller_of(returned), alice);
    }

    #[test]
    fn collection_scoped_upkeep_trigger_partitions_choices_by_active_owner_and_expires() {
        fn resolve_upkeep(game: &mut GameState, player: PlayerId) {
            game.turn.active_player = player;
            let event = crate::triggers::TriggerEvent::new_with_provenance(
                crate::events::phase::BeginningOfUpkeepEvent::new(player),
                crate::provenance::ProvNodeId::default(),
            );
            let entries = crate::triggers::check_delayed_triggers(game, &event);
            assert_eq!(entries.len(), 1, "one collection trigger should fire");
            let mut queue = TriggerQueue::new();
            for entry in entries {
                queue.add(entry);
            }
            put_triggers_on_stack(game, &mut queue).expect("upkeep trigger should reach the stack");
            resolve_stack_entry(game).expect("upkeep return should resolve");
        }

        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let card = |raw_id, name| {
            CardBuilder::new(CardId::from_raw(raw_id), name)
                .card_types(vec![CardType::Creature])
                .power_toughness(PowerToughness::fixed(2, 2))
                .build()
        };
        let alice_exiled =
            game.create_object_from_card(&card(1101, "Alice Exiled"), alice, Zone::Exile);
        let bob_exiled = game.create_object_from_card(&card(1102, "Bob Exiled"), bob, Zone::Exile);
        let alice_stable = game.object(alice_exiled).expect("Alice's card").stable_id;
        let bob_stable = game.object(bob_exiled).expect("Bob's card").stable_id;
        let source =
            game.create_object_from_card(&card(1103, "Schedule Source"), alice, Zone::Graveyard);

        let collection_tag = TagKey::from(crate::tag::SOURCE_EXILED_TAG);
        let choice_tag = TagKey::from("__collection_upkeep_choice");
        let choice_filter = ObjectFilter::tagged(collection_tag.clone())
            .in_zone(Zone::Exile)
            .owned_by(PlayerFilter::Active);
        let choose = crate::effects::ChooseObjectsEffect::new(
            choice_filter,
            crate::effect::ChoiceCount::exactly(1),
            PlayerFilter::Active,
            choice_tag.clone(),
        )
        .in_zone(Zone::Exile);
        let return_owned = crate::effects::MoveToZoneEffect::new(
            ChooseSpec::Tagged(choice_tag),
            Zone::Battlefield,
            false,
        )
        .with_verb_surface(ironsmith_core::MoveToZoneVerbSurface::Return)
        .under_owner_control();
        let schedule = ScheduleDelayedTriggerEffect::new(
            Trigger::beginning_of_upkeep(PlayerFilter::Any),
            vec![Effect::new(choose), Effect::new(return_owned)],
            false,
            Vec::new(),
            PlayerFilter::You,
        )
        .while_any_tagged_object_in_zone(collection_tag.clone(), Zone::Exile);

        let mut ctx = ExecutionContext::new_default(source, alice);
        for object_id in [alice_exiled, bob_exiled] {
            ctx.tag_object(
                collection_tag.clone(),
                ObjectSnapshot::from_object(game.object(object_id).expect("exiled card"), &game),
            );
        }
        schedule
            .execute(&mut game, &mut ctx)
            .expect("collection trigger should register");

        resolve_upkeep(&mut game, alice);
        assert_eq!(
            game.find_object_by_stable_id(alice_stable)
                .and_then(|id| game.object(id))
                .map(|object| object.zone),
            Some(Zone::Battlefield)
        );
        assert_eq!(
            game.object(bob_exiled).map(|object| object.zone),
            Some(Zone::Exile),
            "Alice's upkeep must not return Bob's card"
        );

        resolve_upkeep(&mut game, bob);
        assert_eq!(
            game.find_object_by_stable_id(bob_stable)
                .and_then(|id| game.object(id))
                .map(|object| object.zone),
            Some(Zone::Battlefield)
        );

        game.turn.active_player = alice;
        let empty_event = crate::triggers::TriggerEvent::new_with_provenance(
            crate::events::phase::BeginningOfUpkeepEvent::new(alice),
            crate::provenance::ProvNodeId::default(),
        );
        assert!(
            crate::triggers::check_delayed_triggers(&mut game, &empty_event).is_empty(),
            "the registration must not fire after the captured exile collection empties"
        );
        assert!(game.effect_store.delayed_triggers.is_empty());
    }

    #[test]
    fn delayed_prepayment_is_payable_after_the_source_leaves() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source_card = CardBuilder::new(CardId::new(), "Asp Payment Probe")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(1, 1))
            .build();
        let source = game.create_object_from_card(&source_card, alice, Zone::Battlefield);
        let damage_event = crate::triggers::TriggerEvent::new_with_provenance(
            crate::events::DamageEvent::with_cause(
                source,
                crate::events::DamageTarget::Player(bob),
                1,
                false,
                crate::events::EventCause::from_effect(source, alice),
            ),
            crate::provenance::ProvNodeId::default(),
        );
        let mut ctx =
            ExecutionContext::new_default(source, alice).with_triggering_event(damage_event);
        ScheduleDelayedTriggerEffect::new(
            Trigger::beginning_of_draw_step(PlayerFilter::DamagedPlayer),
            vec![Effect::lose_life_player(1, PlayerFilter::DamagedPlayer)],
            true,
            Vec::new(),
            PlayerFilter::You,
        )
        .starting_next_turn()
        .unless_paid_before_trigger(
            PlayerFilter::DamagedPlayer,
            crate::cost::TotalCost::mana(ManaCost::from_symbols(vec![ManaSymbol::Generic(1)])),
        )
        .execute(&mut game, &mut ctx)
        .expect("Nafs-like delayed obligation should register");

        assert_eq!(game.effect_store.delayed_triggers.len(), 1);
        let delayed = &game.effect_store.delayed_triggers[0];
        assert_eq!(
            delayed.tagged_players.get(&TagKey::from("damaged_player")),
            Some(&vec![bob])
        );
        assert_eq!(
            delayed.prepayment.as_ref().map(|payment| payment.player),
            Some(bob)
        );

        game.move_object_by_effect(source, Zone::Graveyard)
            .expect("source should leave the battlefield");
        game.turn.priority_player = Some(bob);
        game.player_mut(bob)
            .expect("Bob should exist")
            .mana_pool
            .add(ManaSymbol::Colorless, 1);
        let action = crate::special_actions::SpecialAction::PayDelayedTrigger {
            delayed_trigger_index: 0,
        };
        assert!(crate::special_actions::can_perform_check(&action, &game, bob).is_ok());
        assert!(
            crate::decision::compute_legal_actions(&game, bob).expect("fixture has complete replacement state")
                .contains(&crate::decision::LegalAction::SpecialAction(action.clone()))
        );
        let mut decision_maker = crate::decision::SelectFirstDecisionMaker;
        crate::special_actions::perform(action, &mut game, bob, &mut decision_maker)
            .expect("Bob should be able to prepay the delayed obligation");
        assert!(game.effect_store.delayed_triggers.is_empty());
    }

    #[test]
    fn unpaid_delayed_penalty_keeps_the_captured_damaged_player() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source_card = CardBuilder::new(CardId::new(), "Asp Binding Probe")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(1, 1))
            .build();
        let source = game.create_object_from_card(&source_card, alice, Zone::Battlefield);
        let damage_event = crate::triggers::TriggerEvent::new_with_provenance(
            crate::events::DamageEvent::with_cause(
                source,
                crate::events::DamageTarget::Player(bob),
                1,
                false,
                crate::events::EventCause::from_effect(source, alice),
            ),
            crate::provenance::ProvNodeId::default(),
        );
        let mut ctx =
            ExecutionContext::new_default(source, alice).with_triggering_event(damage_event);
        ScheduleDelayedTriggerEffect::new(
            Trigger::beginning_of_draw_step(PlayerFilter::DamagedPlayer),
            vec![Effect::lose_life_player(1, PlayerFilter::DamagedPlayer)],
            true,
            Vec::new(),
            PlayerFilter::You,
        )
        .starting_next_turn()
        .unless_paid_before_trigger(
            PlayerFilter::DamagedPlayer,
            crate::cost::TotalCost::mana(ManaCost::from_symbols(vec![ManaSymbol::Generic(1)])),
        )
        .execute(&mut game, &mut ctx)
        .expect("Nafs-like delayed obligation should register");
        game.move_object_by_effect(source, Zone::Graveyard)
            .expect("source should leave the battlefield");

        game.turn.turn_number = game.turn.turn_number.saturating_add(1);
        game.turn.active_player = bob;
        let draw_step = crate::triggers::TriggerEvent::new_with_provenance(
            crate::events::phase::BeginningOfDrawStepEvent::new(bob),
            crate::provenance::ProvNodeId::default(),
        );
        let triggered = crate::triggers::check_delayed_triggers(&mut game, &draw_step);
        assert_eq!(
            triggered.len(),
            1,
            "captured player's draw step should fire"
        );
        assert!(game.effect_store.delayed_triggers.is_empty());
        assert_eq!(
            triggered[0]
                .triggering_event
                .player_tags()
                .get(&TagKey::from("damaged_player")),
            Some(&vec![bob])
        );

        let effect = triggered[0].ability.effects.flattened_default_effects()[0].clone();
        let mut resolution_ctx = ExecutionContext::new_default(source, alice)
            .with_triggering_event(triggered[0].triggering_event.clone());
        assert_eq!(
            resolution_ctx.get_tagged_players("damaged_player"),
            Some(&vec![bob])
        );
        let life_before = game.player(bob).expect("Bob should exist").life;
        crate::effects::execute_effect(&mut game, &effect, &mut resolution_ctx)
            .expect("unpaid penalty should resolve");
        assert_eq!(
            game.player(bob).expect("Bob should exist").life,
            life_before - 1
        );
    }
}

#[cfg(test)]
mod defending_player_delay_tests {
    // Reconstructed source contracts, UNRUN.
    use super::*;
    use crate::combat_state::{AttackTarget,DefendingPlayerReference};
    use crate::ids::{CardId,PlayerId};
    use crate::zone::Zone;
    fn fixture()->(GameState,crate::ids::ObjectId){
        let mut game=GameState::new(vec!["A".into(),"B".into(),"C".into()],20);
        let source=game.create_object_from_card(&crate::card::CardBuilder::new(CardId::new(),"Delayed combat source").card_types(vec![crate::types::CardType::Creature]).power_toughness(crate::card::PowerToughness::fixed(2,4)).build(),PlayerId(0),Zone::Battlefield);
        game.add_entering_attacker(source,AttackTarget::Player(PlayerId(1)));(game,source)
    }
    #[test]
    fn delayed_end_combat_body_retains_the_registration_actor_across_restore(){
        let (mut game,source)=fixture();let reference=game.retain_attacking_role(source,&AttackTarget::Player(PlayerId(1)));let mut dm=crate::decision::SelectFirstDecisionMaker;
        let mut ctx=ExecutionContext::new(source,PlayerId(0),&mut dm);ctx.combat.defending_player_reference=Some(reference);
        ScheduleDelayedTriggerEffect::new(Trigger::end_of_combat(),vec![Effect::lose_life_player(1,PlayerFilter::Defending)],true,Vec::new(),PlayerFilter::You).execute(&mut game,&mut ctx).unwrap();
        assert_eq!(game.effect_store.delayed_triggers[0].defending_player_reference,Some(DefendingPlayerReference::Selected(PlayerId(1))));let saved=game.clone();game.combat.as_mut().unwrap().attackers[0].target=AttackTarget::Player(PlayerId(2));game.remove_object_from_combat(source);
        let event=crate::triggers::TriggerEvent::new_with_provenance(crate::events::phase::EndOfCombatEvent::new(),Default::default());
        for mut branch in [game,saved]{let triggered=crate::triggers::check_delayed_triggers(&mut branch,&event);assert_eq!(triggered.len(),1);assert_eq!(triggered[0].triggering_event.defending_player_reference(),Some(DefendingPlayerReference::Selected(PlayerId(1))));
            let mut queue=crate::triggers::TriggerQueue::new();for trigger in triggered{queue.add(trigger);}crate::game_loop::put_triggers_on_stack(&mut branch,&mut queue).unwrap();crate::game_loop::resolve_stack_entry(&mut branch).unwrap();assert_eq!(branch.player(PlayerId(1)).unwrap().life,19);assert_eq!(branch.player(PlayerId(2)).unwrap().life,20);}
    }
    #[test]
    fn delayed_attack_starts_a_new_combat_observation_instead_of_inheriting_the_old_actor(){
        let (mut game,source)=fixture();let mut dm=crate::decision::SelectFirstDecisionMaker;let mut ctx=ExecutionContext::new(source,PlayerId(0),&mut dm);ctx.combat.defending_player_reference=Some(DefendingPlayerReference::Selected(PlayerId(1)));
        ScheduleDelayedTriggerEffect::new(Trigger::this_attacks(),vec![Effect::lose_life_player(1,PlayerFilter::Defending)],true,vec![source],PlayerFilter::You).watch_ability_source().execute(&mut game,&mut ctx).unwrap();assert_eq!(game.effect_store.delayed_triggers[0].defending_player_reference,None);
        game.remove_object_from_combat(source);game.add_entering_attacker(source,AttackTarget::Player(PlayerId(2)));let reference=game.retain_attacking_role(source,&AttackTarget::Player(PlayerId(2)));
        let event=crate::triggers::TriggerEvent::new_with_provenance(crate::events::CreatureAttackedEvent::new(source,crate::triggers::AttackEventTarget::Player(PlayerId(2))),Default::default()).with_defending_player_reference(reference);
        let triggered=crate::triggers::check_delayed_triggers(&mut game,&event);assert_eq!(triggered.len(),1);assert_eq!(triggered[0].triggering_event.defending_player_reference(),Some(reference));let mut queue=crate::triggers::TriggerQueue::new();for trigger in triggered{queue.add(trigger);}
        crate::game_loop::put_triggers_on_stack(&mut game,&mut queue).unwrap();crate::game_loop::resolve_stack_entry(&mut game).unwrap();assert_eq!(game.player(PlayerId(1)).unwrap().life,20);assert_eq!(game.player(PlayerId(2)).unwrap().life,19);
    }
}
