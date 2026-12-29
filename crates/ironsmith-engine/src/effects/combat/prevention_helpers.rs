use crate::color::{Color, ColorSet};
use crate::effect::{Effect, Until};
use crate::effects::helpers::{resolve_objects_from_spec, resolve_players_from_spec};
use crate::effects::{ExecutionContext, ExecutionError, ResolvedTarget};
use crate::game_state::{GameState, TargetAssignment};
use crate::ids::ObjectId;
use crate::prevention::{DamageFilter, PreventionShield, PreventionShieldId, PreventionTarget};
use crate::target::ChooseSpec;

pub enum SourceChoiceSelection {
    Chosen(ObjectId),
    NoAvailableSource,
    NoChoiceMade,
}

/// Choose a damage source as an effect resolves for "a source of your choice" shields.
pub fn choose_source_of_your_choice(
    game: &GameState,
    ctx: &mut ExecutionContext,
) -> SourceChoiceSelection {
    choose_source_of_your_choice_matching_colors(game, ctx, None, None)
}

/// Choose a damage source restricted to objects matching `filter`
/// ("a creature of your choice").
pub fn choose_source_of_your_choice_matching_filter(
    game: &GameState,
    ctx: &mut ExecutionContext,
    filter: &crate::target::ObjectFilter,
) -> SourceChoiceSelection {
    choose_source_of_your_choice_matching_colors(game, ctx, None, Some(filter))
}

/// Choose a source whose current colors overlap the colors used to activate
/// the resolving ability.
pub fn choose_source_sharing_activation_payment_color(
    game: &GameState,
    ctx: &mut ExecutionContext,
) -> SourceChoiceSelection {
    let payment = &ctx.mana.activation_payment;
    let mut colors = ColorSet::new();
    for (color, amount) in [
        (Color::White, payment.white),
        (Color::Blue, payment.blue),
        (Color::Black, payment.black),
        (Color::Red, payment.red),
        (Color::Green, payment.green),
    ] {
        if amount > 0 {
            colors = colors.with(color);
        }
    }
    choose_source_of_your_choice_matching_colors(game, ctx, Some(colors), None)
}

fn choose_source_of_your_choice_matching_colors(
    game: &GameState,
    ctx: &mut ExecutionContext,
    required_colors: Option<ColorSet>,
    required_filter: Option<&crate::target::ObjectFilter>,
) -> SourceChoiceSelection {
    let mut candidates = Vec::new();
    candidates.extend_from_slice(&game.battlefield);
    // CR 609.7a: a source of damage may also be an object referred to by an
    // object on the stack, or a face-up object in the command zone.
    // Keep original identities even for objects that have since changed
    // zones. Their new incarnations are not the objects being referred to.
    for entry in &game.stack {
        candidates.push(entry.object_id);
        candidates.extend(entry.targets.iter().filter_map(|target| match target {
            crate::game_state::Target::Object(id) => Some(*id),
            _ => None,
        }));
        candidates.extend(
            entry
                .tagged_objects
                .values()
                .flatten()
                .map(|object| object.object_id),
        );
        let linked = match &entry.linked_exile_owner {
            Some(owner) => game.linked_exile_pair_members(owner).unwrap_or_default(),
            None => game.get_exiled_with_source_links(entry.object_id),
        };
        candidates.extend_from_slice(linked);
    }
    for trigger in &game.effect_store.delayed_triggers {
        candidates.extend(trigger.ability_source);
        candidates.extend_from_slice(&trigger.target_objects);
        candidates.extend(
            trigger
                .tagged_objects
                .values()
                .flatten()
                .map(|object| object.object_id),
        );
        if let Some(owner) = &trigger.linked_exile_owner
            && let Ok(linked) = game.linked_exile_pair_members(owner)
        {
            candidates.extend_from_slice(linked);
        }
    }
    for shield in game.effect_store.prevention_effects.shields() {
        candidates.extend(shield.damage_filter.from_specific_source);
        candidates.extend(shield.damage_filter.excluded_specific_source);
        candidates.extend(shield.damage_filter.resolved_permanent_source);
        if let PreventionTarget::Permanent(id) = shield.protected {
            candidates.push(id);
        }
        candidates.extend(
            shield
                .follow_up_targets
                .iter()
                .filter_map(|target| match target {
                    ResolvedTarget::Object(id) => Some(*id),
                    ResolvedTarget::Player(_) => None,
                }),
        );
    }
    for effect in game.effect_store.replacement_effects.effects() {
        if let Some(matcher) = &effect.matcher {
            matcher.referenced_objects(&mut candidates);
        }
        use crate::replacement::{RedirectTarget, ReplacementAction};
        if let ReplacementAction::Redirect { target, .. }
        | ReplacementAction::RedirectDamageAmount { target, .. }
        | ReplacementAction::RedirectExcessDamage { target, .. } = &effect.replacement
            && let RedirectTarget::ToObject(id) | RedirectTarget::ToAttachedPermanent(id) = target
        {
            candidates.push(*id);
        }
    }
    candidates.extend(game.command_zone.iter().copied().filter(|id| {
        game.object(*id).is_some() && !game.is_face_down(*id) && !game.is_face_down_conspiracy(*id)
    }));
    candidates.sort_by_key(|id| id.0);
    candidates.dedup();
    candidates.retain(|id| !game.is_phased_out(*id));
    if let Some(filter) = required_filter {
        use crate::filter::ObjectFilterExt as _;
        let filter_ctx = ctx.filter_context(game);
        candidates.retain(|id| {
            game.object(*id)
                .is_some_and(|object| filter.matches(object, &filter_ctx, game))
        });
    }
    if let Some(required_colors) = required_colors {
        candidates.retain(|id| {
            game.current_colors(*id)
                .is_some_and(|colors| !colors.intersection(required_colors).is_empty())
        });
    }

    if candidates.is_empty() {
        return SourceChoiceSelection::NoAvailableSource;
    }

    let selectable = candidates
        .iter()
        .copied()
        .map(|id| {
            let name = game
                .object(id)
                .filter(|object| !object.zone.is_hidden() && !game.is_face_down(id))
                .map(|object| object.name.to_string())
                .unwrap_or_else(|| format!("object {}", id.0));
            crate::decisions::context::SelectableObject::new(id, name)
        })
        .collect::<Vec<_>>();
    let select_ctx = crate::decisions::context::SelectObjectsContext::new(
        ctx.controller,
        Some(ctx.source),
        "Choose a source",
        selectable,
        1,
        Some(1),
    );
    let chosen_source = ctx
        .decision_maker
        .decide_objects(game, &select_ctx)
        .into_iter()
        .find(|id| candidates.contains(id));
    if ctx.decision_maker.awaiting_choice() {
        return SourceChoiceSelection::NoChoiceMade;
    }
    chosen_source
        .map(SourceChoiceSelection::Chosen)
        .unwrap_or(SourceChoiceSelection::NoChoiceMade)
}

/// Resolve a [`ChooseSpec`] into a [`PreventionTarget`] for prevention effects.
pub fn resolve_prevention_target_from_spec(
    game: &GameState,
    target_spec: &ChooseSpec,
    ctx: &ExecutionContext,
) -> Result<PreventionTarget, ExecutionError> {
    if matches!(
        target_spec,
        ChooseSpec::AnyTarget | ChooseSpec::AnyOtherTarget | ChooseSpec::PlayerOrPlaneswalker(_)
    ) && let Some(target) = ctx.targets.first()
    {
        return Ok(match target {
            ResolvedTarget::Object(object_id) => PreventionTarget::Permanent(*object_id),
            ResolvedTarget::Player(player_id) => PreventionTarget::Player(*player_id),
        });
    }

    if let Ok(objects) = resolve_objects_from_spec(game, target_spec, ctx)
        && let Some(object_id) = objects.first()
    {
        return Ok(PreventionTarget::Permanent(*object_id));
    }
    if let Ok(players) = resolve_players_from_spec(game, target_spec, ctx)
        && let Some(player_id) = players.first()
    {
        return Ok(PreventionTarget::Player(*player_id));
    }
    Err(ExecutionError::InvalidTarget)
}

/// Build and register a prevention shield on the game state.
pub fn register_prevention_shield(
    game: &mut GameState,
    ctx: &ExecutionContext,
    protected: PreventionTarget,
    amount: Option<u32>,
    duration: Until,
    damage_filter: DamageFilter,
    follow_up_effects: Vec<Effect>,
    follow_up_targets: Vec<ResolvedTarget>,
    follow_up_target_assignments: Vec<TargetAssignment>,
) -> PreventionShieldId {
    // "Damage from sources that player controls" keeps naming the player this
    // resolution meant after its targets and loop binding are gone.
    let mut damage_filter = damage_filter;
    if let Some(from_source) = damage_filter.from_source.as_ref() {
        damage_filter.from_source = Some(
            crate::effects::player_reference_binding::bind_filter_player_references(
                from_source,
                game,
                ctx,
            ),
        );
    }
    let shield = PreventionShield::new(ctx.source, ctx.controller, protected, amount, duration)
        .with_filter(damage_filter)
        .with_follow_up_effects(follow_up_effects)
        .with_follow_up_targets(follow_up_targets)
        .with_follow_up_target_assignments(follow_up_target_assignments);
    // Turn-relative shield durations are measured from the creation turn.
    game.effect_store
        .prevention_effects
        .set_turn(game.turn.turn_number);
    game.effect_store.prevention_effects.add_shield(shield)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::PlayerId;

    fn setup_game() -> GameState {
        crate::tests::test_helpers::setup_two_player_game()
    }

    #[test]
    fn test_resolve_prevention_target_strict_selection_uses_players() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        let ctx = ExecutionContext::new_default(source, alice);

        let target =
            resolve_prevention_target_from_spec(&game, &ChooseSpec::SourceController, &ctx)
                .unwrap();

        assert_eq!(target, PreventionTarget::Player(alice));
    }

    #[test]
    fn test_resolve_prevention_target_strict_selection_uses_context_target() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        let protected_object = game.new_object_id();
        let ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![ResolvedTarget::Object(protected_object)]);

        let target =
            resolve_prevention_target_from_spec(&game, &ChooseSpec::AnyTarget, &ctx).unwrap();

        assert_eq!(target, PreventionTarget::Permanent(protected_object));
    }

    #[test]
    fn test_register_prevention_shield_adds_shield() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        let ctx = ExecutionContext::new_default(source, alice);

        let id = register_prevention_shield(
            &mut game,
            &ctx,
            PreventionTarget::Player(alice),
            Some(3),
            Until::EndOfTurn,
            DamageFilter::all(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
        );

        let shields = game.effect_store.prevention_effects.shields();
        assert_eq!(shields.len(), 1);
        assert_eq!(shields[0].id, id);
        assert_eq!(shields[0].amount_remaining, Some(3));
    }
}
