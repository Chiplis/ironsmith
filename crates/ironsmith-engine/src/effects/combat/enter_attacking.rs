//! Enter attacking effect implementation.

use crate::combat_state::AttackTarget;
use crate::effect::EffectOutcome;
use crate::effects::EffectExecutor;
use crate::effects::{ExecutionContext, ExecutionError};
use crate::game_state::GameState;
use crate::ids::{ObjectId, PlayerId};
use crate::target::ChooseSpec;
use crate::zone::Zone;

/// Effect that causes a creature that was just put onto the battlefield to be
/// attacking (if combat is active). Its controller chooses what it attacks
/// (CR 508.4).
#[derive(Debug, Clone, PartialEq)]
pub struct EnterAttackingEffect {
    pub target: ChooseSpec,
}

impl EnterAttackingEffect {
    pub fn new(target: ChooseSpec) -> Self {
        Self { target }
    }
}

/// CR 506.3a / 506.3b / 506.3f / 508.4: may the permanent `object_id`, just
/// put onto the battlefield "attacking", actually become an attacking
/// creature? Only during a combat phase, only if it's a creature (and not a
/// battle), and only if its controller is an attacking player. Otherwise it
/// enters but is never attacking.
pub(crate) fn can_enter_attacking(game: &GameState, object_id: ObjectId) -> bool {
    let Some(object) = game.object(object_id) else {
        return false;
    };
    if object.zone != Zone::Battlefield
        || !game.current_is_creature(object_id)
        || game.current_has_card_type(object_id, crate::types::CardType::Battle)
    {
        return false;
    }
    game.combat_turn_for_attacking_player(game.controller_of(object))
        .is_some()
}

/// CR 506.3 and 508.4a. The cost fixes the defender, but control and types
/// can change before the permanent enters.
pub(crate) fn enter_attacking_recorded_target(
    game: &mut GameState,
    creature: ObjectId,
    target: AttackTarget,
) {
    if can_enter_attacking(game, creature)
        && let Some(controller) = game.controller_of_id(creature)
        && enters_attacking_targets(game, controller).contains(&target)
    {
        game.add_entering_attacker(creature, target);
    }
}

/// CR 509.4 / 509.4a / 506.3a / 506.3e / 506.3f: make `blocker`, just put
/// onto the battlefield "blocking `attacker`", a blocking creature. It
/// becomes one only during combat, only if it's a creature (not a battle),
/// only if `attacker` is still attacking, and only if its controller is the
/// defending player for that attacker (attacked directly, through a
/// planeswalker they control, or through a battle they protect). Returns
/// whether it's now blocking. It never "blocked" (CR 509.4), so no blocks
/// trigger event is produced.
pub(crate) fn put_onto_battlefield_blocking(
    game: &mut GameState,
    blocker: ObjectId,
    attacker: ObjectId,
) -> bool {
    if !game.combat_lanes_with_turn().any(|(combat, turn, _)| {
        turn.phase == crate::game_state::Phase::Combat
            && crate::combat_state::is_attacking(combat, attacker)
    }) {
        return false;
    }
    let Some(object) = game.object(blocker) else {
        return false;
    };
    if object.zone != Zone::Battlefield
        || !game.current_is_creature(blocker)
        || game.current_has_card_type(blocker, crate::types::CardType::Battle)
    {
        return false;
    }
    let controller = game.controller_of(object);
    let Some(target) = game.current_attack_target_across_lanes(attacker).cloned() else {
        return false;
    };
    if crate::combat_state::defending_player_for_attack_target(game, &target) != Some(controller) {
        return false;
    }
    let Some(combat) = game.combat_for_attacker_mut(attacker) else {
        return false;
    };
    let blockers = combat.blockers.entry(attacker).or_default();
    if !blockers.contains(&blocker) {
        blockers.push(blocker);
    }
    if let Some(order) = combat.damage_assignment_order.get_mut(&attacker)
        && !order.contains(&blocker)
    {
        order.push(blocker);
    }
    combat.blocked_attackers.insert(attacker);
    game.mark_continuous_state_dirty();
    true
}

/// CR 509.3a-e / 509.4: make `blocker` block `attacker` after blockers were
/// declared and queue the resulting block transitions. A creature put onto the
/// battlefield blocking (`entered`) never blocked, so only the attacker side
/// triggers; an effect making an existing creature block produces both. The
/// attacker "becomes blocked" only if it wasn't already blocked.
pub(crate) fn add_blocker_after_declaration(
    game: &mut GameState,
    blocker: ObjectId,
    attacker: ObjectId,
    entered: bool,
) -> bool {
    let Some(combat) = game.combat_for_attacker(attacker) else {
        return false;
    };
    if crate::combat_state::get_blockers(combat, attacker).contains(&blocker) {
        return true;
    }
    let attacker_was_blocked = crate::combat_state::is_blocked(combat, attacker);
    let blocker_was_blocking = crate::combat_state::is_blocking(combat, blocker);
    if !put_onto_battlefield_blocking(game, blocker, attacker) {
        return false;
    }
    publish_block_transition(
        game,
        blocker,
        attacker,
        entered,
        blocker_was_blocking,
        attacker_was_blocked,
    );
    true
}

/// Publish a newly established blocking relationship after all assignments are in place.
pub(super) fn publish_block_transition(
    game: &mut GameState,
    blocker: ObjectId,
    attacker: ObjectId,
    entered: bool,
    blocker_was_blocking: bool,
    attacker_was_blocked: bool,
) {
    let snapshot = |game: &GameState, id: ObjectId| {
        game.object(id).map(|object| {
            crate::snapshot::ObjectSnapshot::from_object_with_calculated_characteristics(
                object, game,
            )
        })
    };
    let blocker_snapshot = snapshot(game, blocker);
    let attacker_snapshot = snapshot(game, attacker);
    let blocked_event = match (blocker_snapshot.clone(), attacker_snapshot.clone()) {
        (Some(blocker_snapshot), Some(attacker_snapshot)) => {
            crate::events::CreatureBlockedEvent::with_snapshots(
                blocker,
                attacker,
                blocker_snapshot,
                attacker_snapshot,
            )
        }
        _ => crate::events::CreatureBlockedEvent::new(blocker, attacker),
    }
    .with_combat_phase(
        game.combat_lanes_with_turn()
            .find(|(combat, _, _)| crate::combat_state::is_attacking(combat, attacker))
            .map_or(
                game.turn_store.combat_phases_started_this_turn,
                |(_, _, store)| store.combat_phases_started_this_turn,
            ),
    )
    .after_declaration(entered, blocker_was_blocking);
    let provenance = game
        .provenance_graph_mut()
        .alloc_root_event(crate::events::EventKind::CreatureBlocked);
    game.queue_trigger_event(
        provenance,
        crate::triggers::TriggerEvent::new_with_provenance(blocked_event, provenance),
    );
    if !attacker_was_blocked
        && let Some(target) = game.current_attack_target_across_lanes(attacker).cloned()
    {
        let event = crate::events::CreatureBecameBlockedEvent::with_target_and_blockers(
            attacker,
            vec![blocker],
            Some(crate::triggers::AttackEventTarget::from(&target)),
            attacker_snapshot,
            blocker_snapshot.into_iter().collect(),
        );
        let provenance = game
            .provenance_graph_mut()
            .alloc_root_event(crate::events::EventKind::CreatureBecameBlocked);
        let reference = game.retain_attacking_role(attacker, &target);
        game.queue_trigger_event(
            provenance,
            crate::triggers::TriggerEvent::new_with_provenance(event, provenance)
                .with_defending_player_reference(reference),
        );
    }
}

/// CR 506.2 / 802.2 / 508.4: what a creature put onto the battlefield
/// attacking under `controller`'s control may attack — every defending
/// player of this combat (not only players something already attacks), the
/// planeswalkers they control and the battles they protect.
///
/// Empty outside a combat phase or when `controller` isn't an attacking player
/// (CR 506.3b: the creature enters but is never attacking).
pub(crate) fn enters_attacking_targets(
    game: &GameState,
    controller: PlayerId,
) -> Vec<AttackTarget> {
    if game.combat_turn_for_attacking_player(controller).is_none() {
        return Vec::new();
    }

    let defending_players = game
        .players
        .iter()
        .filter(|player| {
            player.is_in_game()
                && game.are_opponents(controller, player.id)
                && game.player_is_within_range(controller, player.id)
                && game.attack_direction_allows_defender(controller, player.id)
        })
        .map(|player| player.id)
        .collect::<Vec<_>>();

    let all_effects = game.all_continuous_effects();
    let mut targets = Vec::new();
    for defender in defending_players {
        targets.push(AttackTarget::Player(defender));
        for &object_id in &game.battlefield {
            let Some(object) = game.object(object_id) else {
                continue;
            };
            if object.zone != Zone::Battlefield {
                continue;
            }
            if game.controller_of(object) == defender
                && game.object_has_card_type_with_effects(
                    object_id,
                    crate::types::CardType::Planeswalker,
                    &all_effects,
                )
            {
                targets.push(AttackTarget::Planeswalker(object_id));
            } else if game.object_has_card_type_with_effects(
                object_id,
                crate::types::CardType::Battle,
                &all_effects,
            ) && game.battle_protector(object_id) == Some(defender)
            {
                targets.push(AttackTarget::Battle(object_id));
            }
        }
    }
    targets
}

fn attack_target_description(game: &GameState, target: &AttackTarget) -> String {
    match target {
        AttackTarget::Player(player) => game
            .player(*player)
            .map(|player| player.name.to_string())
            .unwrap_or_else(|| format!("player {}", player.0)),
        AttackTarget::Planeswalker(object_id) => game
            .object(*object_id)
            .map(|object| object.name.to_string())
            .unwrap_or_else(|| format!("planeswalker #{}", object_id.0)),
        AttackTarget::Battle(object_id) => game
            .object(*object_id)
            .map(|object| object.name.to_string())
            .unwrap_or_else(|| format!("battle #{}", object_id.0)),
        AttackTarget::Nothing { .. } => "nothing".to_string(),
    }
}

/// CR 506.3c / 508.4a: whether the player an effect says a creature enters
/// attacking is no longer in the game: a specific departed player, or the
/// defending player of a retained attack whose candidates have all left.
pub(crate) fn specified_attack_player_departed(
    game: &GameState,
    filter: &crate::target::PlayerFilter,
    ctx: &ExecutionContext<'_>,
) -> bool {
    match filter {
        crate::target::PlayerFilter::Specific(player) => {
            game.player(*player).is_none_or(|player| !player.is_in_game())
        }
        crate::target::PlayerFilter::Defending => ctx.combat.defending_player_reference.is_some(),
        _ => false,
    }
}

/// CR 508.4: the entering creature's controller chooses which defending
/// player, planeswalker or battle it's attacking.
pub(crate) fn choose_enters_attacking_target(
    game: &GameState,
    ctx: &mut ExecutionContext<'_>,
    entering_id: ObjectId,
) -> Option<AttackTarget> {
    if !can_enter_attacking(game, entering_id) {
        return None;
    }
    let chooser = game
        .object(entering_id)
        .map(|object| game.controller_of(object))
        .unwrap_or(ctx.controller);
    let targets = enters_attacking_targets(game, chooser);
    if targets.len() <= 1 {
        return targets.first().cloned();
    }

    let options = targets
        .iter()
        .enumerate()
        .map(|(index, target)| {
            crate::decisions::DisplayOption::new(index, attack_target_description(game, target))
        })
        .collect();
    let source = ctx.source;
    let selected = crate::decisions::make_decision(
        game,
        &mut *ctx.decision_maker,
        chooser,
        Some(source),
        crate::decisions::ChoiceSpec::single(source, options),
    );
    if ctx.decision_maker.awaiting_choice() {
        return None;
    }
    let selected_index = selected.into_iter().next().unwrap_or(0);
    targets
        .get(selected_index)
        .cloned()
        .or_else(|| targets.first().cloned())
}

/// Make each permanent a replacement marked as entering attacking (Kira
/// Nerys, Firebrand) attacking, through the same post-move choice that
/// "put onto the battlefield attacking" uses (CR 508.4). It never was
/// declared as an attacker, so nothing "attacks". An entry that can't attack
/// (outside combat, not a creature, controller not attacking) just stays on
/// the battlefield. Pending entries survive an unanswered choice.
pub(crate) fn drain_pending_entering_attackers(game: &mut GameState, ctx: &mut ExecutionContext<'_>) {
    while let Some(&(creature, turn, combat)) = game.effect_store.pending_entering_attackers.first() {
        if ctx.decision_maker.awaiting_choice() {
            return;
        }
        if turn != game.turn.turn_number
            || combat != game.turn_store.combat_phases_started_this_turn
        {
            game.effect_store.pending_entering_attackers.remove(0);
            continue;
        }
        let target = choose_enters_attacking_target(game, ctx, creature);
        if ctx.decision_maker.awaiting_choice() {
            return;
        }
        game.effect_store.pending_entering_attackers.remove(0);
        if let Some(target) = target {
            game.add_entering_attacker(creature, target);
        }
    }
}

crate::effect_defaults!(EnterAttackingEffect => EnterAttackingEffect;
    EffectStructure, CostCapability, PreparedActionCapability, ManaProductionCapability, EffectForecast
);

impl crate::effects::TargetingCapability for EnterAttackingEffect {
    fn supports_additional_target_role(&self, spec: &ChooseSpec) -> bool { self.target == *spec }

    fn get_target_spec(&self) -> Option<&ChooseSpec> {
        Some(&self.target)
    }
}

impl EffectExecutor for EnterAttackingEffect {
    fn execute(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<EffectOutcome, ExecutionError> {
        if ctx.decision_maker.awaiting_choice() {
            return Ok(EffectOutcome::count(0));
        }
        let creatures = crate::effects::helpers::resolve_objects_for_effect(game, ctx, &self.target)?;
        let Some(assignments) = crate::effects::composition::scoped_choice::collect_choices_before_commit(
            game, ctx, creatures, |game, ctx, creature| {
                Ok(choose_enters_attacking_target(game, ctx, creature).map(|target| (creature, target)))
            },
        )? else { return Ok(EffectOutcome::count(0)); };
        for (creature, target) in assignments.into_iter().flatten() {
            game.add_entering_attacker(creature, target);
        }

        Ok(EffectOutcome::resolved())
    }
}
