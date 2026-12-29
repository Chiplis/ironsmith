//! Attach arbitrary objects to a target object or player.

use super::choose_color_as_becomes_attached;
#[cfg(test)]
use super::attach_battlefield_object_to_target;
use crate::effect::EffectOutcome;
use crate::effects::EffectExecutor;
use crate::effects::helpers::{
    resolve_objects_for_effect, resolve_single_object_from_spec, resolve_single_target_from_spec,
};
use crate::effects::{ExecutionContext, ExecutionError};
use crate::game_state::GameState;
use crate::object::{AttachmentTarget, AuraAttachmentFilterRuntimeExt as _};
use crate::target::ChooseSpec;
use crate::zone::Zone;
pub use ironsmith_core::AttachObjectsEffect;

fn resolve_attachment_target(
    game: &GameState,
    spec: &ChooseSpec,
    ctx: &ExecutionContext,
) -> Result<AttachmentTarget, ExecutionError> {
    if let ChooseSpec::Tagged(tag) = spec.base()
        && let Some(tagged) = ctx.get_tagged_all(tag)
    {
        for snapshot in tagged {
            if let Some(current_id) = game.find_object_by_stable_id(snapshot.stable_id)
                && game
                    .object(current_id)
                    .is_some_and(|object| object.zone == Zone::Battlefield)
            {
                return Ok(AttachmentTarget::Object(current_id));
            }
        }
    }

    let resolved = match spec.base() {
        ChooseSpec::Player(_)
        | ChooseSpec::SpecificPlayer(_)
        | ChooseSpec::SourceController
        | ChooseSpec::SourceOwner
        | ChooseSpec::EachPlayer(_)
        | ChooseSpec::ObjectOrPlayer(_, _)
        | ChooseSpec::PlayerOrPlaneswalker(_)
        | ChooseSpec::AttackedPlayerOrPlaneswalker
        | ChooseSpec::AnyTarget
        | ChooseSpec::AnyOtherTarget
        | ChooseSpec::Iterated => resolve_single_target_from_spec(game, spec, ctx)?,
        // A counted object target can legitimately resolve to an empty set
        // when its minimum is zero. Keep that absence in the object domain so
        // it becomes `InvalidTarget` (a no-op for this instruction) instead
        // of retrying the same spec as a player and surfacing a type error.
        _ => crate::effects::ResolvedTarget::Object(resolve_single_object_from_spec(
            game, spec, ctx,
        )?),
    };

    match resolved {
        crate::effects::ResolvedTarget::Object(id) => Ok(AttachmentTarget::Object(id)),
        crate::effects::ResolvedTarget::Player(id) => Ok(AttachmentTarget::Player(id)),
    }
}

/// Freeze the complete destination packet, including an authoritative empty
/// retained role. A destination choice never reselects targets.
pub(crate) fn attachment_destinations(
    game: &GameState, spec: &ChooseSpec, ctx: &ExecutionContext,
) -> Result<Vec<AttachmentTarget>, ExecutionError> {
    // A preceding mandatory target may have the same base filter as
    // the optional host. An empty host slot must never borrow it.
    let mut assignments = ctx.target_assignments.iter()
        .filter(|assignment| assignment.spec == *spec).collect::<Vec<_>>();
    if assignments.is_empty() && spec.is_target() && spec.count().min == 0 {
        if let Some(slot) = ctx.announced_target_assignments.iter().find(|a| a.spec == *spec)
            && let Some(hosts) = ctx.announced_target_slots.get(slot.range.clone())
        {
            return Ok(hosts.iter().filter_map(|(target, legal)| {
                legal.then(|| match target {
                    crate::effects::ResolvedTarget::Object(id) => AttachmentTarget::Object(*id),
                    crate::effects::ResolvedTarget::Player(id) => AttachmentTarget::Player(*id),
                })
            }).collect());
        }
        if ctx.target_assignments.iter().any(|a| a.spec.base() == spec.base() && a.spec.count().min > 0) {
            return Ok(Vec::new());
        }
    }
    if assignments.is_empty() {
        assignments.extend(ctx.target_assignments.iter()
            .filter(|assignment| assignment.spec.base() == spec.base()));
    }
    if !assignments.is_empty() {
        return Ok(assignments.into_iter().flat_map(|assignment| ctx.targets[assignment.range.clone()].iter())
            .map(|target| match target {
                crate::effects::ResolvedTarget::Object(id) => AttachmentTarget::Object(*id),
                crate::effects::ResolvedTarget::Player(id) => AttachmentTarget::Player(*id),
            }).collect());
    }
    if matches!(spec.base(), ChooseSpec::Tagged(_)) {
        return crate::effects::helpers::resolve_objects_from_spec(game, spec, ctx)
            .map(|objects| objects.into_iter().map(AttachmentTarget::Object).collect());
    }
    // A non-targeted host is chosen at entry, independently of a
    // targeted Aura card. The entry procedure checks enchant legality.
    if let ChooseSpec::Object(filter) = spec.base()
        && !spec.is_target() && !filter.source
        // A relation such as "shares a creature type with it" restricts
        // the pool. Preserve every match until protection and enchant
        // legality can be checked against the prospective entering Aura.
        && !crate::effects::helpers::filter_names_tagged_members(filter)
        && filter.zone == Some(Zone::Battlefield)
    {
        return crate::effects::helpers::resolve_objects_from_spec(
            game, &ChooseSpec::all(filter.clone()), ctx,
        ).map(|objects| objects.into_iter().map(AttachmentTarget::Object).collect());
    }
    // "As this permanent transforms into Curse of Leeches, attach it to a
    // player." An untargeted player host is chosen by the attachment's
    // controller among every player in the game (CR 303.4f, 701.3a); it is
    // not the first player that matches.
    if let ChooseSpec::Player(filter) = spec.base()
        && matches!(filter, crate::target::PlayerFilter::Any | crate::target::PlayerFilter::Opponent)
        && !spec.is_target()
    {
        let filter_ctx = ctx.filter_context(game);
        let players = game
            .players
            .iter()
            .filter(|player| player.is_in_game())
            .map(|player| player.id)
            .filter(|&player| {
                crate::filter::player_filter_matches_game(filter, player, game, &filter_ctx)
            })
            .map(AttachmentTarget::Player)
            .collect::<Vec<_>>();
        if players.is_empty() {
            return Err(ExecutionError::InvalidTarget);
        }
        return Ok(players);
    }
    resolve_attachment_target(game, spec, ctx).map(|target| vec![target])
}

/// CR 301.5c / 303.4d: one attachment cannot occupy every proposed host.
/// Its controller chooses one legal host; every choice is made before commit.
pub(crate) fn choose_attachment_destination(
    game: &GameState, ctx: &mut ExecutionContext, attachment: crate::ids::ObjectId,
    destinations: &[AttachmentTarget],
) -> Result<Option<AttachmentTarget>, ExecutionError> {
    let options = destinations.iter().copied().filter(|target| {
        super::attachment_can_attach_during_effect(game, ctx, attachment, *target)
            && match target {
                AttachmentTarget::Object(id) => !crate::targeting::has_protection_from_source(game, *id, attachment),
                AttachmentTarget::Player(_) => true,
            }
    }).map(|target| {
        let name = match target {
            AttachmentTarget::Object(id) => game.object(id).map(|object| object.name.to_string()).unwrap_or_else(|| "permanent".into()),
            AttachmentTarget::Player(id) => game.player(id).map(|player| player.name.clone()).unwrap_or_else(|| format!("player {id:?}")),
        };
        (target, name)
    }).collect::<Vec<_>>();
    match options.as_slice() {
        [] => Ok(None),
        [(target, _)] => Ok(Some(*target)),
        _ => crate::effects::composition::scoped_choice::select_typed_option(
            game, ctx, game.controller_of_id(attachment).unwrap_or(ctx.controller),
            "Choose which destination this permanent attaches to", &options,
            crate::effects::composition::scoped_choice::SingleChoicePolicy::Strict,
        ),
    }
}

fn choose_spec_names_tag(spec: &ChooseSpec, tag: &crate::tag::TagKey) -> bool {
    match spec.base() {
        ChooseSpec::Tagged(spec_tag) => spec_tag == tag,
        ChooseSpec::Object(filter) | ChooseSpec::All(filter) => {
            filter.tagged_constraints.iter().any(|constraint| {
                constraint.tag == *tag
                    && matches!(
                        constraint.relation,
                        crate::filter::TaggedOpbjectRelation::IsTaggedObject
                            | crate::filter::TaggedOpbjectRelation::SameObjectId
                    )
            })
        }
        _ => false,
    }
}

/// The attachment destination for "put/return ... onto the battlefield
/// attached to X": a tagged battlefield move immediately followed by an
/// instruction attaching exactly those moved objects to one destination.
pub(crate) fn entry_attachment_for_move(
    effect: &crate::effect::Effect,
    next: Option<&crate::effect::Effect>,
) -> Option<ChooseSpec> {
    // "Create a Monster Role token attached to it" lowers the attach as a
    // tagged (and possibly identified) instruction so a later "that
    // creature" can name the host. Those wrappers don't change which
    // instruction names the entering object's host (CR 303.4i).
    fn peel(mut effect: &crate::effect::Effect) -> &crate::effect::Effect {
        loop {
            if let Some(tagged) = effect.downcast_ref::<crate::effects::TaggedEffect>() {
                effect = &*tagged.effect;
            } else if let Some(with_id) = effect.downcast_ref::<crate::effects::WithIdEffect>() {
                effect = &*with_id.effect;
            } else {
                return effect;
            }
        }
    }
    let next = next.map(peel);
    // "Create an Aura token attached to X": the creation's attachment choice
    // is suppressed and the following instruction names its host.
    if let Some(tagged) = effect.downcast_ref::<crate::effects::TaggedEffect>()
        && let Some(suppress_choice) = tagged.effect.downcast_ref::<crate::effects::CreateTokenEffect>()
            .map(|create| create.suppress_aura_attachment_choice)
            .or_else(|| tagged.effect.downcast_ref::<crate::effects::CreateTokenCopyEffect>()
                .map(|create| create.suppress_aura_attachment_choice))
    {
        if !suppress_choice { return None; }
        let attach = next?.downcast_ref::<AttachObjectsEffect>()?;
        if attach.individual_targets || !choose_spec_names_tag(&attach.objects, &tagged.tag) {
            return None;
        }
        return Some(attach.target.clone());
    }
    let (move_effect, tag) = if let Some(tagged) = effect.downcast_ref::<crate::effects::TaggedEffect>() {
        (tagged.effect.downcast_ref::<crate::effects::MoveToZoneEffect>()?, &tagged.tag)
    } else {
        // Search loops already bind their selected objects, so lowering can
        // emit a bare move of that tag without an additional result wrapper.
        let move_effect = effect.downcast_ref::<crate::effects::MoveToZoneEffect>()?;
        let ChooseSpec::Tagged(tag) = move_effect.target.base() else { return None; };
        (move_effect, tag)
    };
    if move_effect.zone != Zone::Battlefield {
        return None;
    }
    let attach = next?.downcast_ref::<AttachObjectsEffect>()?;
    if attach.individual_targets || !choose_spec_names_tag(&attach.objects, tag) {
        return None;
    }
    Some(attach.target.clone())
}

/// Resolve the destination named by [`entry_attachment_for_move`] before the
/// objects move. `None` when it no longer exists.
pub(crate) fn resolve_entry_attachment_target(
    game: &GameState,
    spec: &ChooseSpec,
    ctx: &ExecutionContext,
) -> Option<AttachmentTarget> {
    resolve_attachment_target(game, spec, ctx)
        .ok()
        .filter(|target| game.attachment_target_exists(*target))
}

/// Whether an Aura outside the battlefield could enter attached to `target`
/// (CR 303.4f): its enchant ability allows the destination and protection
/// doesn't forbid it. When this fails the Aura stays where it is (CR 303.4i).
pub(crate) fn aura_can_enter_attached_to(
    game: &GameState,
    aura_id: crate::ids::ObjectId,
    controller: crate::ids::PlayerId,
    target: AttachmentTarget,
) -> bool {
    let Some(aura) = game.object(aura_id) else {
        return false;
    };
    let Some(filter) = aura.aura_attach_filter_owned() else {
        return false;
    };
    let filter_ctx = game.filter_context_for(controller, Some(aura_id));
    if !filter.matches_target(target, &filter_ctx, game) {
        return false;
    }
    match target {
        AttachmentTarget::Object(target_id) => {
            target_id != aura_id
                && !crate::targeting::has_protection_from_source(game, target_id, aura_id)
        }
        AttachmentTarget::Player(player) => {
            !super::player_has_protection_from_object(game, player, aura)
        }
    }
}

/// [`aura_can_enter_attached_to`] for an Aura token that doesn't exist yet
/// (CR 303.4i: such a token isn't created at all).
pub(crate) fn aura_preview_can_enter_attached_to(
    game: &GameState,
    preview: &crate::object::Object,
    controller: crate::ids::PlayerId,
    target: AttachmentTarget,
) -> bool {
    let Some(filter) = preview.aura_attach_filter_owned() else {
        return false;
    };
    let filter_ctx = game.filter_context_for(controller, None);
    if !filter.matches_target(target, &filter_ctx, game) {
        return false;
    }
    match target {
        AttachmentTarget::Object(target_id) => !crate::targeting::has_protection_from_snapshot(
            game,
            target_id,
            &crate::snapshot::ObjectSnapshot::from_object(preview, game),
        ),
        AttachmentTarget::Player(player) => {
            !super::player_has_protection_from_object(game, player, preview)
        }
    }
}

crate::effect_defaults!(AttachObjectsEffect => AttachObjectsEffect;
    EffectStructure, CostCapability, PreparedActionCapability, ManaProductionCapability, EffectForecast
);

/// Effect that attaches one or more objects to a destination object.
impl crate::effects::TargetingCapability for AttachObjectsEffect {
    fn supports_additional_target_role(&self, spec: &ChooseSpec) -> bool {
        self.target == *spec || self.objects == *spec
    }

    fn get_target_spec(&self) -> Option<&ChooseSpec> {
        self.target.is_target().then_some(&self.target)
    }

    fn target_description(&self) -> &'static str {
        "object to attach to"
    }
}

impl EffectExecutor for AttachObjectsEffect {
    fn execute(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<EffectOutcome, ExecutionError> {
        if let Some(receipts) = &ctx.entry_attachment_receipts {
            // The native entry owner already applied these exact attachments.
            // Reattaching here could undo an intervening replacement programme.
            return Ok(EffectOutcome::count(receipts.iter()
                .filter(|receipt| receipt.choice.performed).count() as i32));
        }
        if self.individual_targets {
            let object_ids = resolve_objects_for_effect(game, ctx, &self.objects)?;
            if object_ids.is_empty() {
                return Ok(EffectOutcome::count(0));
            }

            // Collect every choice before mutating attachments. An interactive
            // decision maker can therefore pause on any one Aura and safely
            // replay earlier choices without partially applying the effect.
            let Some(assignments) =
                crate::effects::composition::scoped_choice::collect_choices_before_commit(
                    game,
                    ctx,
                    object_ids,
                    |game, ctx, object_id| {
                        let candidate_ids =
                            crate::effects::helpers::preview_object_ids_for_choose_spec(
                                game,
                                &self.target,
                                ctx,
                            )
                            .unwrap_or_default();
                        let candidates = candidate_ids
                            .into_iter()
                            .filter(|candidate_id| {
                                super::attachment_can_attach_during_effect(
                                    game, ctx,
                                    object_id,
                                    AttachmentTarget::Object(*candidate_id),
                                )
                                // CR 303.4k / 702.16c: protection forbids the
                                // attachment, so it isn't offered.
                                && !crate::targeting::has_protection_from_source(
                                    game,
                                    *candidate_id,
                                    object_id,
                                )
                            })
                            .filter(|id| game.object(*id).is_some())
                            .collect::<Vec<_>>();
                        if candidates.is_empty() {
                            return Ok(None);
                        }

                        let attachment_name = game
                            .object(object_id)
                            .map(|object| object.name.to_string())
                            .unwrap_or_else(|| "attachment".to_string());
                        let chosen = crate::effects::composition::captured_selection::choose_captured_object(game, ctx, game.controller_of_id(object_id).unwrap_or(ctx.controller), &candidates,
                    &format!("Choose what to attach {attachment_name} to"),
                    crate::effects::composition::captured_selection::CapturedChoicePolicy::EXPLICIT_FIRST)?;
                        Ok(
                            chosen
                                .map(|target_id| (object_id, AttachmentTarget::Object(target_id))),
                        )
                    },
                )?
            else {
                return Ok(EffectOutcome::count(0));
            };

            let mut attached_count = 0i32;
            for (object_id, target) in assignments.into_iter().flatten() {
                if super::attach_battlefield_object_during_effect(game, ctx, object_id, target) {
                    choose_color_as_becomes_attached(game, ctx, object_id, target);
                    attached_count += 1;
                }
            }
            return Ok(EffectOutcome::count(attached_count));
        }

        // "attached to a creature you control" (an untargeted host): the
        // attachment's controller chooses among every current legal host as
        // the attachment happens, after earlier instructions created theirs.
        if let ChooseSpec::Object(filter) = self.target.base()
            && !self.target.is_target()
            && ctx.target_assignments.iter().all(|assignment| assignment.spec.base() != self.target.base())
        {
            let object_ids = resolve_objects_for_effect(game, ctx, &self.objects)?;
            let candidates = crate::effects::helpers::resolve_objects_from_spec(
                game, &ChooseSpec::All(filter.clone()), ctx)?;
            let mut attached_count = 0i32;
            for object_id in object_ids {
                let legal = candidates.iter().copied().filter(|candidate| {
                    *candidate != object_id
                        && super::attachment_can_attach_during_effect(game, ctx, object_id, AttachmentTarget::Object(*candidate))
                        && !crate::targeting::has_protection_from_source(game, *candidate, object_id)
                }).collect::<Vec<_>>();
                let chosen = match legal.as_slice() {
                    [] => None,
                    [only] => Some(*only),
                    _ => {
                        let name = game.object(object_id).map(|object| object.name.to_string()).unwrap_or_else(|| "attachment".into());
                        let chosen = crate::effects::composition::captured_selection::choose_captured_object(
                            game, ctx, game.controller_of_id(object_id).unwrap_or(ctx.controller), &legal,
                            &format!("Choose what to attach {name} to"),
                            crate::effects::composition::captured_selection::CapturedChoicePolicy::EXPLICIT_FIRST)?;
                        if ctx.decision_maker.awaiting_choice() { return Ok(EffectOutcome::count(0)); }
                        chosen
                    }
                };
                if let Some(target) = chosen
                    && super::attach_battlefield_object_during_effect(game, ctx, object_id, AttachmentTarget::Object(target))
                {
                    choose_color_as_becomes_attached(game, ctx, object_id, AttachmentTarget::Object(target));
                    attached_count += 1;
                }
            }
            return Ok(EffectOutcome::count(attached_count));
        }
        let destinations = match attachment_destinations(game, &self.target, ctx) {
            Ok(targets) => targets,
            Err(ExecutionError::InvalidTarget) => return Ok(EffectOutcome::target_invalid()),
            Err(error) => return Err(error),
        };
        // A bare tagged collection can name cards just put onto the
        // battlefield during this resolution (CR 400.7). Resolve the
        // recorded identities before considering the recipient.
        let object_ids = if let ChooseSpec::All(filter) = &self.objects
            && let [constraint] = filter.tagged_constraints.as_slice()
            && *filter == crate::filter::ObjectFilter::tagged(constraint.tag.clone())
        {
            ctx.get_tagged_all(&constraint.tag)
                .into_iter()
                .flatten()
                .filter_map(|entry| crate::effects::helpers::resolve_tagged_object_id(game, ctx, entry))
                .filter(|id| game.object(*id).is_some_and(|object| object.zone == Zone::Battlefield))
                .collect()
        } else {
            resolve_objects_for_effect(game, ctx, &self.objects)?
        };
        if object_ids.is_empty() { return Ok(EffectOutcome::count(0)); }
        let attempted_source = object_ids.contains(&ctx.source);
        let Some(assignments) = crate::effects::composition::scoped_choice::collect_choices_before_commit(
            game, ctx, object_ids, |game, ctx, object| {
                choose_attachment_destination(game, ctx, object, &destinations)
                    .map(|target| target.map(|target| (object, target)))
            },
        )? else { return Ok(EffectOutcome::count(0)); };
        // "Attach them to [a chosen creature]" requires a common
        // destination. An independently targeted host instead gets every
        // attachment that can legally move to it.
        if matches!(self.objects.base(), ChooseSpec::All(_))
            && matches!(self.target.base(), ChooseSpec::Tagged(_))
            && destinations.len() == 1
            && assignments.iter().any(Option::is_none)
        {
            return Ok(EffectOutcome::count(0));
        }
        // The historical source fallback is also chosen before any attachment
        // mutation, so suspending its controller's menu cannot partially commit.
        let fallback = if !attempted_source && assignments.iter().all(Option::is_none) {
            choose_attachment_destination(game, ctx, ctx.source, &destinations)?
        } else { None };
        if ctx.decision_maker.awaiting_choice() { return Ok(EffectOutcome::count(0)); }
        let mut attached_count = 0i32;
        for (object_id, target) in assignments.into_iter().flatten()
            .chain(fallback.map(|target| (ctx.source, target))) {
            if super::attach_battlefield_object_during_effect(game, ctx, object_id, target) {
                choose_color_as_becomes_attached(game, ctx, object_id, target);
                attached_count += 1;
            }
        }

        // A failed required attachment must override any earlier events
        // in a coordinated instruction, e.g. a successful sacrifice.
        if attached_count == 0 && matches!(self.objects.base(), ChooseSpec::Source) {
            return Ok(EffectOutcome::impossible());
        }
        Ok(EffectOutcome::count(attached_count))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::{CardBuilder, PowerToughness};
    use crate::decision::DecisionMaker;
    use crate::decisions::context::SelectObjectsContext;
    use crate::effects::ResolvedTarget;
    use crate::ids::{CardId, ObjectId, PlayerId};
    use crate::mana::{ManaCost, ManaSymbol};
    use crate::object::Object;
    use crate::target::ObjectFilter;
    use crate::types::{CardType, Subtype};
    use crate::zone::Zone;

    fn setup_game() -> GameState {
        crate::tests::test_helpers::setup_two_player_game()
    }

    fn create_creature(game: &mut GameState, name: &str, controller: PlayerId) -> ObjectId {
        let id = game.new_object_id();
        let card = CardBuilder::new(CardId::from_raw(id.0 as u32), name)
            .mana_cost(ManaCost::from_pips(vec![
                vec![ManaSymbol::Generic(1)],
                vec![ManaSymbol::Green],
            ]))
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();
        game.add_object(Object::from_card(id, &card, controller, Zone::Battlefield));
        id
    }

    fn create_land(game: &mut GameState, name: &str, controller: PlayerId) -> ObjectId {
        let id = game.new_object_id();
        let card = CardBuilder::new(CardId::from_raw(id.0 as u32), name)
            .card_types(vec![CardType::Land])
            .subtypes(vec![Subtype::Forest])
            .build();
        game.add_object(Object::from_card(id, &card, controller, Zone::Battlefield));
        id
    }

    fn create_equipment(game: &mut GameState, name: &str, controller: PlayerId) -> ObjectId {
        let id = game.new_object_id();
        let card = CardBuilder::new(CardId::from_raw(id.0 as u32), name)
            .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Generic(1)]]))
            .card_types(vec![CardType::Artifact])
            .subtypes(vec![Subtype::Equipment])
            .build();
        game.add_object(Object::from_card(id, &card, controller, Zone::Battlefield));
        id
    }

    fn create_marker_artifact(game: &mut GameState, name: &str, controller: PlayerId) -> ObjectId {
        let id = game.new_object_id();
        let card = CardBuilder::new(CardId::from_raw(id.0 as u32), name)
            .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Generic(1)]]))
            .card_types(vec![CardType::Artifact])
            .build();
        game.add_object(Object::from_card(id, &card, controller, Zone::Battlefield));
        id
    }

    fn create_aura(game: &mut GameState, name: &str, controller: PlayerId) -> ObjectId {
        let id = game.new_object_id();
        let card = CardBuilder::new(CardId::from_raw(id.0 as u32), name)
            .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::White]]))
            .card_types(vec![CardType::Enchantment])
            .subtypes(vec![Subtype::Aura])
            .build();
        let mut object = Object::from_card(id, &card, controller, Zone::Battlefield);
        object.aura_attach_filter =
            Some(crate::object::AuraAttachmentFilter::from(ObjectFilter::creature()).into());
        game.add_object(object);
        id
    }

    #[test]
    fn enchant_abilities_are_added_removed_and_combined_in_ability_layer() {
        use crate::continuous::Modification;
        use crate::effects::ApplyContinuousEffect;
        use crate::static_abilities::StaticAbility;
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let aura = create_aura(&mut game, "Mutable Aura", alice);
        let creature = create_creature(&mut game, "Creature", alice);
        let land = create_land(&mut game, "Land", alice);
        let creature_target = AttachmentTarget::Object(creature);
        let land_target = AttachmentTarget::Object(land);
        let legal = |game: &GameState, target| {
            super::super::attachment_can_attach_to_target(game, aura, target)
        };
        assert!(legal(&game, creature_target));
        assert!(!legal(&game, land_target));
        let mut ctx = ExecutionContext::new_default(aura, alice);
        let apply = |game: &mut GameState, ctx: &mut ExecutionContext, modification| {
            ApplyContinuousEffect::with_spec(
                ChooseSpec::Source,
                modification,
                crate::effect::Until::Forever,
            )
            .execute(game, ctx)
            .unwrap();
        };
        let land_enchant = StaticAbility::enchant(ObjectFilter::land().into());
        apply(
            &mut game,
            &mut ctx,
            Modification::AddAbility(land_enchant.clone()),
        );
        // Both enchant restrictions apply, so neither ordinary creature nor land qualifies.
        assert!(!legal(&game, creature_target));
        assert!(!legal(&game, land_target));
        apply(
            &mut game,
            &mut ctx,
            Modification::RemoveAbility(StaticAbility::enchant(ObjectFilter::creature().into())),
        );
        assert!(legal(&game, land_target));
        assert!(!legal(&game, creature_target));
        apply(&mut game, &mut ctx, Modification::RemoveAllAbilities);
        assert!(!legal(&game, land_target));
        assert!(
            game.current_characteristics(aura)
                .unwrap()
                .aura_attach_filter
                .is_none()
        );
        apply(&mut game, &mut ctx, Modification::AddAbility(land_enchant));
        assert!(
            legal(&game, land_target),
            "later enchant grant survives earlier ability removal"
        );
    }

    #[test]
    fn graveyard_aura_attachment_obeys_filter_and_survives_state_based_checks() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let card = CardBuilder::new(CardId::from_raw(900), "Graveyard creature")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();
        let buried = game.new_object_id();
        game.add_object(Object::from_card(buried, &card, bob, Zone::Graveyard));
        let aura = create_aura(&mut game, "Graveyard Aura", alice);
        let mut filter = ObjectFilter::creature();
        filter.zone = Some(Zone::Graveyard);
        game.object_mut(aura).unwrap().aura_attach_filter =
            Some(crate::object::AuraAttachmentFilter::from(filter).into());
        let spec = game
            .object(aura)
            .unwrap()
            .aura_attach_filter_owned()
            .unwrap()
            .target_spec();
        assert_eq!(
            crate::targeting::compute_legal_targets(&game, &spec, alice, Some(aura)),
            vec![crate::game_state::Target::Object(buried)],
        );
        let effect = AttachObjectsEffect::new(
            ChooseSpec::SpecificObject(aura),
            ChooseSpec::SpecificObject(buried),
        );
        let mut ctx = ExecutionContext::new_default(aura, alice);
        effect.execute(&mut game, &mut ctx).unwrap();
        assert_eq!(
            game.object(aura).unwrap().attached_to,
            Some(AttachmentTarget::Object(buried))
        );
        assert!(game.object(buried).unwrap().attachments.contains(&aura));
        assert!(!crate::rules::state_based::check_state_based_actions(&game).iter().any(
            |action| matches!(action, crate::rules::state_based::StateBasedAction::AuraFallsOff(id) if *id == aura)
        ));
        let ordinary = create_aura(&mut game, "Battlefield Aura", alice);
        let equipment = create_equipment(&mut game, "Equipment", alice);
        for attachment in [ordinary, equipment] {
            assert!(!attach_battlefield_object_to_target(
                &mut game,
                attachment,
                AttachmentTarget::Object(buried)
            ));
        }
        let living = create_creature(&mut game, "Living creature", alice);
        assert!(!attach_battlefield_object_to_target(
            &mut game,
            aura,
            AttachmentTarget::Object(living)
        ));
        assert_eq!(
            game.object(aura).unwrap().attached_to,
            Some(AttachmentTarget::Object(buried))
        );
        game.move_object_by_effect(buried, Zone::Exile).unwrap();
        assert!(crate::rules::state_based::check_state_based_actions(&game).iter().any(
            |action| matches!(action, crate::rules::state_based::StateBasedAction::AuraFallsOff(id) if *id == aura)
        ));
    }

    #[test]
    fn optional_object_destination_with_no_announced_target_is_a_no_op() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let equipment = create_equipment(&mut game, "Optional Equipment", alice);
        let original_host = create_creature(&mut game, "Original Host", alice);
        assert!(attach_battlefield_object_to_target(
            &mut game,
            equipment,
            AttachmentTarget::Object(original_host),
        ));

        let target = ChooseSpec::target(ChooseSpec::Object(ObjectFilter::creature()))
            .with_count(crate::effect::ChoiceCount::up_to(1));
        let effect = AttachObjectsEffect::new(ChooseSpec::SpecificObject(equipment), target);
        let mut ctx = ExecutionContext::new_default(equipment, alice);
        let outcome = effect
            .execute(&mut game, &mut ctx)
            .expect("declining an optional attachment target should not error");

        assert_eq!(outcome.status, crate::effect::OutcomeStatus::TargetInvalid);
        assert_eq!(
            game.object(equipment).and_then(|object| object.attached_to),
            Some(AttachmentTarget::Object(original_host)),
            "a declined reattachment must leave the Equipment where it was"
        );
    }

    #[test]
    fn test_attach_objects_illegal_equipment_target_does_not_move() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let equipment = create_equipment(&mut game, "Test Equipment", alice);
        let creature = create_creature(&mut game, "Bear", alice);
        let land = create_land(&mut game, "Forest", alice);

        crate::effects::permanents::attach_battlefield_object_to_target(
            &mut game,
            equipment,
            AttachmentTarget::Object(creature),
        );
        let original_timestamp = game
            .effect_store
            .continuous_effects
            .get_attachment_timestamp(equipment)
            .expect("equipment should gain a timestamp when first attached");

        let mut ctx = ExecutionContext::new_default(equipment, alice)
            .with_targets(vec![ResolvedTarget::Object(land)]);
        let effect = AttachObjectsEffect::new(
            ChooseSpec::SpecificObject(equipment),
            ChooseSpec::target_permanent(),
        );

        let result = effect
            .execute(&mut game, &mut ctx)
            .expect("effect should resolve");

        assert_eq!(result.count_or_zero(), 0);
        assert_eq!(
            game.object(equipment).and_then(|object| object.attached_to),
            Some(crate::object::AttachmentTarget::Object(creature)),
            "illegal reattach should leave the equipment on its original creature"
        );
        assert_eq!(
            game.effect_store
                .continuous_effects
                .get_attachment_timestamp(equipment),
            Some(original_timestamp),
            "illegal attach attempts should not create a new timestamp"
        );
    }

    #[test]
    fn test_attach_objects_non_attachment_object_does_not_move() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let marker = create_marker_artifact(&mut game, "Marker", alice);
        let creature = create_creature(&mut game, "Bear", alice);

        let mut ctx = ExecutionContext::new_default(marker, alice)
            .with_targets(vec![ResolvedTarget::Object(creature)]);
        let effect = AttachObjectsEffect::new(
            ChooseSpec::SpecificObject(marker),
            ChooseSpec::target_creature(),
        );

        let result = effect
            .execute(&mut game, &mut ctx)
            .expect("effect should resolve");

        assert_eq!(result.count_or_zero(), 0);
        assert_eq!(
            game.object(marker).and_then(|object| object.attached_to),
            None,
            "objects that are not Auras, Equipment, or Fortifications should remain unattached"
        );
        assert!(
            !game
                .object(creature)
                .expect("creature should exist")
                .attachments
                .contains(&marker),
            "the target should not gain a fake attachment link"
        );
    }

    #[test]
    fn test_attach_objects_to_same_target_is_no_op() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let aura = create_aura(&mut game, "Pacifism", alice);
        let creature = create_creature(&mut game, "Bear", alice);

        assert!(
            crate::effects::permanents::attach_battlefield_object_to_target(
                &mut game,
                aura,
                AttachmentTarget::Object(creature),
            )
        );
        let original_timestamp = game
            .effect_store
            .continuous_effects
            .get_attachment_timestamp(aura)
            .expect("aura should gain a timestamp when first attached");

        let mut ctx = ExecutionContext::new_default(aura, alice)
            .with_targets(vec![ResolvedTarget::Object(creature)]);
        let effect = AttachObjectsEffect::new(
            ChooseSpec::SpecificObject(aura),
            ChooseSpec::target_creature(),
        );

        let result = effect
            .execute(&mut game, &mut ctx)
            .expect("effect should resolve");

        assert_eq!(result.count_or_zero(), 0);
        assert_eq!(
            game.effect_store
                .continuous_effects
                .get_attachment_timestamp(aura),
            Some(original_timestamp),
            "reattaching to the same object should not create a new timestamp"
        );
        assert_eq!(
            game.object(aura).and_then(|object| object.attached_to),
            Some(crate::object::AttachmentTarget::Object(creature))
        );
    }

    #[test]
    fn test_attach_objects_aura_to_player_target() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let aura = create_aura(&mut game, "Curse", alice);
        game.object_mut(aura)
            .expect("aura should exist")
            .aura_attach_filter = Some(
            crate::object::AuraAttachmentFilter::from(crate::target::PlayerFilter::Any).into(),
        );

        let mut ctx = ExecutionContext::new_default(aura, alice)
            .with_targets(vec![ResolvedTarget::Player(bob)]);
        let effect = AttachObjectsEffect::new(
            ChooseSpec::SpecificObject(aura),
            ChooseSpec::target_player(),
        );

        let result = effect
            .execute(&mut game, &mut ctx)
            .expect("effect should resolve");

        assert_eq!(result.count_or_zero(), 1);
        assert_eq!(
            game.object(aura).and_then(|object| object.attached_to),
            Some(AttachmentTarget::Player(bob))
        );
        assert!(
            game.player(bob)
                .expect("bob should exist")
                .attachments
                .contains(&aura),
            "the enchanted player should record the Aura attachment"
        );
    }

    #[test]
    fn test_attach_objects_tagged_target_follows_returned_battlefield_object() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let equipment = create_equipment(&mut game, "Test Equipment", alice);
        let creature = create_creature(&mut game, "Bear", alice);
        let graveyard_id = game
            .move_object_by_effect(creature, Zone::Graveyard)
            .expect("creature should move to graveyard");
        let graveyard_snapshot =
            crate::snapshot::ObjectSnapshot::from_object(game.object(graveyard_id).unwrap(), &game);
        let returned_id = game
            .move_object_by_effect(graveyard_id, Zone::Battlefield)
            .expect("creature should return to battlefield");
        let mut ctx = ExecutionContext::new_default(equipment, alice);
        ctx.tag_object("returned", graveyard_snapshot);

        let effect = AttachObjectsEffect::new(
            ChooseSpec::SpecificObject(equipment),
            ChooseSpec::Tagged("returned".into()),
        );

        let result = effect
            .execute(&mut game, &mut ctx)
            .expect("effect should resolve");

        assert_eq!(result.count_or_zero(), 1);
        assert_eq!(
            game.object(equipment).and_then(|object| object.attached_to),
            Some(AttachmentTarget::Object(returned_id))
        );
        assert!(
            game.object(returned_id)
                .expect("returned creature should exist")
                .attachments
                .contains(&equipment)
        );
    }

    #[test]
    fn test_attach_objects_source_to_original_tag_after_return_sequence() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let equipment = create_equipment(&mut game, "Test Equipment", alice);
        let original = create_creature(&mut game, "Bear", alice);
        let graveyard_id = game
            .move_object_by_effect(original, Zone::Graveyard)
            .expect("creature should move to graveyard");
        let stable_id = game.object(graveyard_id).unwrap().stable_id;
        let graveyard_snapshot =
            crate::snapshot::ObjectSnapshot::from_object(game.object(graveyard_id).unwrap(), &game);
        let mut ctx = ExecutionContext::new_default(equipment, alice);
        ctx.tag_object("triggering", graveyard_snapshot);

        let move_effect = crate::effect::Effect::new(crate::effects::TaggedEffect::new(
            "returned_0",
            crate::effect::Effect::new(
                crate::effects::MoveToZoneEffect::new(
                    ChooseSpec::Tagged("triggering".into()),
                    Zone::Battlefield,
                    false,
                )
                .under_you_control(),
            ),
        ));
        crate::effects::execute_effect(&mut game, &move_effect, &mut ctx)
            .expect("return effect should resolve");
        let returned_id = game
            .find_object_by_stable_id(stable_id)
            .expect("returned creature should keep stable id");

        let attach_effect =
            AttachObjectsEffect::new(ChooseSpec::Source, ChooseSpec::Tagged("triggering".into()));
        let result = attach_effect
            .execute(&mut game, &mut ctx)
            .expect("attach should resolve");

        assert_eq!(result.count_or_zero(), 1);
        assert_eq!(
            game.object(equipment).and_then(|object| object.attached_to),
            Some(AttachmentTarget::Object(returned_id))
        );
    }

    #[test]
    fn individual_targets_choose_a_legal_destination_for_each_attachment() {
        struct OrderedChoices {
            choices: Vec<ObjectId>,
            next: usize,
        }

        impl DecisionMaker for OrderedChoices {
            fn decide_objects(
                &mut self,
                _game: &GameState,
                ctx: &SelectObjectsContext,
            ) -> Vec<ObjectId> {
                let chosen = self.choices[self.next];
                self.next += 1;
                assert!(
                    ctx.candidates
                        .iter()
                        .any(|candidate| candidate.legal && candidate.id == chosen),
                    "scripted attachment destination must be legal: {ctx:?}"
                );
                vec![chosen]
            }
        }

        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let first_aura = create_aura(&mut game, "First Aura", alice);
        let second_aura = create_aura(&mut game, "Second Aura", alice);
        let first_creature = create_creature(&mut game, "First Bear", alice);
        let second_creature = create_creature(&mut game, "Second Bear", alice);
        let mut aura_filter = ObjectFilter::default().in_zone(Zone::Battlefield);
        aura_filter.subtypes.push(Subtype::Aura);
        let destination = ObjectFilter::creature()
            .in_zone(Zone::Battlefield)
            .controlled_by(crate::target::PlayerFilter::You);
        let effect = AttachObjectsEffect::new(
            ChooseSpec::All(aura_filter),
            ChooseSpec::Object(destination),
        )
        .with_individual_targets();
        let mut decisions = OrderedChoices {
            choices: vec![first_creature, second_creature],
            next: 0,
        };
        let mut ctx =
            ExecutionContext::new_default(first_aura, alice).with_decision_maker(&mut decisions);

        let outcome = effect
            .execute(&mut game, &mut ctx)
            .expect("individual attachment choices should resolve");

        assert_eq!(outcome.count_or_zero(), 2);
        assert_eq!(
            game.object(first_aura)
                .and_then(|object| object.attached_to),
            Some(AttachmentTarget::Object(first_creature))
        );
        assert_eq!(
            game.object(second_aura)
                .and_then(|object| object.attached_to),
            Some(AttachmentTarget::Object(second_creature))
        );
    }

    #[test]
    fn formerly_attached_equipment_resolves_from_departed_source_lki() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = create_creature(&mut game, "Counter Inheritance Source", alice);
        let target = create_creature(&mut game, "Counter Inheritance Target", alice);
        let former_equipment = create_equipment(&mut game, "Former Equipment", alice);
        let unrelated_equipment = create_equipment(&mut game, "Unrelated Equipment", alice);

        assert!(
            crate::effects::permanents::attach_battlefield_object_to_target(
                &mut game,
                former_equipment,
                AttachmentTarget::Object(source),
            )
        );
        let source_snapshot = crate::snapshot::ObjectSnapshot::from_object(
            game.object(source).expect("source should exist"),
            &game,
        );
        game.move_object_by_effect(source, Zone::Graveyard)
            .expect("sacrificed source should leave the battlefield");
        assert!(
            game.object(source).is_none(),
            "the attachment's former battlefield host must no longer be a live object"
        );

        let mut formerly_attached_equipment = ObjectFilter::default()
            .in_zone(Zone::Battlefield)
            .with_subtype(Subtype::Equipment);
        formerly_attached_equipment.attached_to_object = Some(Box::new(ObjectFilter::source()));
        let effect = AttachObjectsEffect::new(
            ChooseSpec::All(formerly_attached_equipment),
            ChooseSpec::SpecificObject(target),
        );
        let mut ctx =
            ExecutionContext::new_default(source, alice).with_source_snapshot(source_snapshot);

        let outcome = effect
            .execute(&mut game, &mut ctx)
            .expect("former attachment should resolve from source LKI");

        assert_eq!(outcome.count_or_zero(), 1);
        assert_eq!(
            game.object(former_equipment)
                .and_then(|object| object.attached_to),
            Some(AttachmentTarget::Object(target))
        );
        assert_eq!(
            game.object(unrelated_equipment)
                .and_then(|object| object.attached_to),
            None,
            "Equipment absent from the source snapshot must not be attached"
        );
    }
}

#[cfg(test)]
mod authored_attachment_in_tagged_loop_contract_tests {
    use super::*;
    use crate::ResolvedTarget;
    fn setup_game()->GameState {crate::tests::test_helpers::setup_two_player_game()}
    fn create_creature(game:&mut GameState,name:&str,controller:PlayerId)->ObjectId {
        let definition=CardDefinitionBuilder::new(CardId::new(),name)
            .card_types(vec![CardType::Creature]).power_toughness(crate::card::PowerToughness::fixed(2,2)).build();
        game.create_object_from_definition(&definition,controller,Zone::Battlefield)
    }
    fn create_equipment(game:&mut GameState,name:&str,controller:PlayerId)->ObjectId {
        let definition=CardDefinitionBuilder::new(CardId::new(),name)
            .card_types(vec![CardType::Artifact]).subtypes(vec![Subtype::Equipment]).build();
        game.create_object_from_definition(&definition,controller,Zone::Battlefield)
    }
    use crate::{Ability,CardDefinitionBuilder,CardId,ObjectId,PlayerId};
    use crate::object::AuraAttachmentFilter;
    use crate::static_abilities::StaticAbility;
    use crate::types::{CardType,Subtype};
    use crate::effect::Effect;

    fn moves_and_attaches(tag:&str,target:PlayerId)->Vec<Effect> {
        let mut filter=crate::target::ObjectFilter::default();
        filter.tagged_constraints.push(crate::filter::TaggedObjectConstraint {
            tag:tag.into(),relation:crate::filter::TaggedOpbjectRelation::IsTaggedObject,
        });
        vec![Effect::new(crate::effects::MoveToZoneEffect::new(ChooseSpec::Tagged(tag.into()),Zone::Battlefield,false)),
            Effect::new(AttachObjectsEffect::new(ChooseSpec::Object(filter),ChooseSpec::SpecificPlayer(target)))]
    }

    fn check_entry(loop_body:bool, source_relative:bool, protected:bool) {
        let mut game=GameState::new(vec!["Alice".into(),"Bob".into()],20);
        let alice=PlayerId::from_index(0);let bob=PlayerId::from_index(1);
        if protected {
            game.effect_store.cant_effects.cant_target_players_from.push(crate::game_state::PlayerCantBeTargetedFrom {
                player:bob,controller:bob,
                source_filter:crate::target::ObjectFilter::default().controlled_by(crate::target::PlayerFilter::Opponent),
            });
        }
        let source=if source_relative {
            CardDefinitionBuilder::new(CardId::new(),"Source Aura").card_types(vec![CardType::Enchantment]).subtypes(vec![Subtype::Aura])
                .enchants(AuraAttachmentFilter::Player(crate::target::PlayerFilter::Any))
            .with_ability(Ability::static_ability(StaticAbility::enchant(AuraAttachmentFilter::Player(crate::target::PlayerFilter::Any)))).build()
        } else {CardDefinitionBuilder::new(CardId::new(),"Entry source").card_types(vec![CardType::Artifact]).build()};
        let source=game.create_object_from_definition(&source,alice,Zone::Battlefield);
        if source_relative { assert!(game.attach_object_to_target(source,AttachmentTarget::Player(bob))); }
        let aura=CardDefinitionBuilder::new(CardId::new(),"Entering Aura")
            .card_types(vec![CardType::Enchantment]).subtypes(vec![Subtype::Aura])
            .enchants(AuraAttachmentFilter::Player(crate::target::PlayerFilter::Any))
            .with_ability(Ability::static_ability(StaticAbility::enchant(AuraAttachmentFilter::Player(crate::target::PlayerFilter::Any)))).build();
        let original=game.create_object_from_definition(&aura,alice,Zone::Library);
        assert!(game.object(original).unwrap().aura_attach_filter_owned().is_some(),"native Aura must carry the same entry metadata as compiled enchant player");
        let snapshot=crate::snapshot::ObjectSnapshot::from_object(game.object(original).unwrap(),&game);
        let stable=snapshot.stable_id;game.take_pending_trigger_events();
        struct EntryChoices { asked:usize }
        impl crate::decision::DecisionMaker for EntryChoices {
            fn decide_options(&mut self,_:&GameState,_:&crate::decisions::context::SelectOptionsContext)->Vec<usize> {
                self.asked+=1;vec![0]
            }
        }
        let mut choices=EntryChoices { asked:0 };
        let mut ctx=ExecutionContext::new(source,alice,&mut choices);ctx.tag_object("picked",snapshot);
        let mut body=moves_and_attaches("picked",bob);
        if source_relative {
            let mut attach=body[1].downcast_ref::<AttachObjectsEffect>().unwrap().clone();
            attach.target=ChooseSpec::Player(crate::target::PlayerFilter::TaggedPlayer("enchanted".into()));
            body[1]=Effect::new(attach);
        }
        let effect=if loop_body {Effect::new(crate::effects::ForEachTaggedEffect::new("picked",body))}
            else {Effect::new(crate::effects::SequenceEffect::new(body))};
        let completed = crate::effects::execute_effect(&mut game,&effect,&mut ctx).unwrap();
        let receipt = completed.execution_facts.iter().find_map(|fact| {
            if let crate::effect::ExecutionFact::EntryAttachments(receipts) = fact {
                receipts.iter().find(|receipt| receipt.original_object == original)
            } else { None }
        }).expect("entry owner must retain the original incarnation receipt");
        assert_eq!(receipt.choice.target, Some(AttachmentTarget::Player(bob)));
        assert!(receipt.choice.performed);
        assert_ne!(receipt.entered_object, original);
        assert!(ctx.entry_attachment_receipts.is_none());
        assert!(ctx.pending_entry_attachment.is_none());
        assert!(game.object(original).is_none());
        let current=game.find_object_by_stable_id(stable).unwrap();
        assert_ne!(current,original);assert_eq!(game.object(current).unwrap().zone,Zone::Battlefield);
        assert_eq!(game.object(current).unwrap().attached_to,Some(AttachmentTarget::Player(bob)));
        let events=&game.turn_store.turn_history.event_records;
        assert_eq!(events.iter().filter(|record| {
            crate::events::downcast_event::<crate::events::ZoneChangeEvent>(record.event.inner())
                .is_some_and(|movement| movement.to == Zone::Battlefield
                    && movement.result_objects == vec![current])
        }).count(), 1, "the committed entry has one exact destination receipt");
        assert_eq!(game.player(alice).unwrap().library.len(),0);
        drop(ctx);
        assert_eq!(choices.asked,0,"an authored entry attachment must not ask for a different attachment at commit");
    }

    #[test]
    fn widened_entry_host_choice_is_retained_for_followup_without_reprompt() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0); let bob = PlayerId::from_index(1);
        let source = CardDefinitionBuilder::new(CardId::new(), "entry instruction")
            .card_types(vec![CardType::Artifact]).build();
        let source = game.create_object_from_definition(&source, alice, Zone::Battlefield);
        let filter = AuraAttachmentFilter::Player(crate::target::PlayerFilter::Any);
        let aura = CardDefinitionBuilder::new(CardId::new(), "chosen host Aura")
            .card_types(vec![CardType::Enchantment]).subtypes(vec![Subtype::Aura])
            .enchants(filter.clone()).with_ability(Ability::static_ability(StaticAbility::enchant(filter))).build();
        let original = game.create_object_from_definition(&aura, alice, Zone::Library);
        let snapshot = crate::snapshot::ObjectSnapshot::from_object(game.object(original).unwrap(), &game);
        struct HostChoice { calls: usize }
        impl crate::decision::DecisionMaker for HostChoice {
            fn decide_options(&mut self, game: &GameState, _: &crate::decisions::context::SelectOptionsContext) -> Vec<usize> {
                assert_eq!(game.battlefield.iter().filter(|id| game.object(**id)
                    .is_some_and(|object| object.name.to_string() == "chosen host Aura")).count(), 1,
                    "the menu uses the native prospective world, before any real entry");
                self.calls += 1; vec![1]
            }
        }
        let mut choices = HostChoice { calls: 0 };
        let mut ctx = ExecutionContext::new(source, alice, &mut choices);
        ctx.tag_object("picked", snapshot);
        let destination = ChooseSpec::Player(crate::target::PlayerFilter::Any);
        ctx.targets = vec![crate::effects::ResolvedTarget::Player(alice), crate::effects::ResolvedTarget::Player(bob)];
        ctx.target_assignments = vec![crate::game_state::TargetAssignment { spec: destination.clone(), range: 0..2 }];
        ctx.pending_entry_attachment = Some(destination.clone());
        let movement = crate::effects::MoveToZoneEffect::new(ChooseSpec::Tagged("picked".into()), Zone::Battlefield, false);
        let outcome = crate::effects::execute_effect(&mut game, &Effect::new(movement), &mut ctx).unwrap();
        let receipts = outcome.entry_attachments().expect("native entry packet");
        assert_eq!(receipts.len(), 1);
        let entered = receipts[0].entered_object;
        assert_eq!(receipts[0].original_object, original);
        assert_eq!(receipts[0].choice.target, Some(AttachmentTarget::Player(bob)));
        assert!(receipts[0].choice.performed);
        assert_eq!(game.object(entered).unwrap().attached_to, Some(AttachmentTarget::Player(bob)));
        ctx.pending_entry_attachment = None;
        ctx.entry_attachment_receipts = Some(receipts);
        let followup = AttachObjectsEffect::new(ChooseSpec::Tagged("picked".into()), destination);
        assert_eq!(followup.execute(&mut game, &mut ctx).unwrap().value.as_count(), Some(1));
        drop(ctx);
        assert_eq!(choices.calls, 1, "the generated followup reuses the exact native verdict");
    }

    #[test]
    fn bare_tagged_move_in_sequence_enters_with_authored_attachment(){check_entry(false,false,false);}
    #[test]
    fn bare_tagged_move_in_object_loop_enters_with_authored_attachment(){check_entry(true,false,false);}
    #[test]
    fn sequence_preserves_source_relative_enchanted_player(){check_entry(false,true,false);}
    #[test]
    fn object_loop_preserves_source_relative_enchanted_player(){check_entry(true,true,false);}
    #[test]
    fn sequence_source_relative_attachment_does_not_target_hexproof_player(){check_entry(false,true,true);}
    #[test]
    fn object_loop_source_relative_attachment_does_not_target_hexproof_player(){check_entry(true,true,true);}
    #[test]
    fn unrelated_attachment_does_not_supply_entry_metadata(){
        let bob=PlayerId::from_index(1);let mut body=moves_and_attaches("picked",bob);
        body[1]=moves_and_attaches("unrelated",bob).remove(1);
        assert!(entry_attachment_for_move(&body[0],Some(&body[1])).is_none());
    }

    struct ChooseHostByOwner;
    impl crate::decision::DecisionMaker for ChooseHostByOwner {
        fn decide_options(&mut self, _: &GameState, ctx: &crate::decisions::context::SelectOptionsContext) -> Vec<usize> {
            vec![usize::from(ctx.player == PlayerId::from_index(1))]
        }
    }
    #[test]
    fn widened_destination_is_chosen_by_each_attachment_controller() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0); let bob = PlayerId::from_index(1);
        let left = create_creature(&mut game, "Left host", alice);
        let right = create_creature(&mut game, "Right host", bob);
        let equipment_a = create_equipment(&mut game, "Alice equipment", alice);
        let equipment_b = create_equipment(&mut game, "Bob equipment", bob);
        let spec = ChooseSpec::target_creature();
        let mut dm = ChooseHostByOwner;
        let mut ctx = ExecutionContext::new_default(equipment_a, alice).with_decision_maker(&mut dm);
        ctx.targets = vec![ResolvedTarget::Object(left), ResolvedTarget::Object(right)];
        ctx.target_assignments = vec![crate::game_state::TargetAssignment { spec: spec.clone(), range: 0..2 }];
        for equipment in [equipment_a, equipment_b] {
            AttachObjectsEffect::new(ChooseSpec::SpecificObject(equipment), spec.clone()).execute(&mut game, &mut ctx).unwrap();
        }
        assert_eq!(game.object(equipment_a).unwrap().attached_to, Some(AttachmentTarget::Object(left)));
        assert_eq!(game.object(equipment_b).unwrap().attached_to, Some(AttachmentTarget::Object(right)));
        assert_eq!(ctx.target_assignments[0].range, 0..2);
    }
}

#[cfg(test)]
mod retained_entry_attachment_receipt_tests {
    use super::*;
    use crate::effect::{EntryAttachmentChoice, EntryAttachmentReceipt};
    use crate::ids::{ObjectId, PlayerId};

    #[test]
    fn followup_does_not_resolve_or_mutate_any_current_host() {
        struct NoChoices;
        impl crate::decision::DecisionMaker for NoChoices {
            fn decide_options(&mut self, _: &GameState, _: &crate::decisions::context::SelectOptionsContext) -> Vec<usize> {
                panic!("a retained entry receipt must never prompt again")
            }
        }
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let mut decisions = NoChoices;
        let mut ctx = ExecutionContext::new(ObjectId::from_raw(90), alice, &mut decisions);
        ctx.entry_attachment_receipts = Some(vec![EntryAttachmentReceipt {
            original_object: ObjectId::from_raw(91),
            entered_object: ObjectId::from_raw(92),
            choice: EntryAttachmentChoice { target: Some(AttachmentTarget::Player(alice)), performed: true },
            provenance: ctx.provenance,
        }]);
        // Neither the original nor successor still exists. A replacement's
        // completed programme may have moved it after the original entry.
        let attach = AttachObjectsEffect::new(ChooseSpec::Tagged("absent".into()), ChooseSpec::Source);
        let outcome = attach.execute(&mut game, &mut ctx).unwrap();
        assert_eq!(outcome.value.as_count(), Some(1));
        ctx.entry_attachment_receipts = Some(Vec::new());
        assert_eq!(attach.execute(&mut game, &mut ctx).unwrap().value.as_count(), Some(0));
    }
}
