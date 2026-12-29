use super::*;
use crate::cards::builders::CharacteristicActionAst;
use crate::cards::builders::ControlActionAst;
use crate::cards::builders::CounterActionAst;
use crate::cards::builders::DamageActionAst;
use crate::cards::builders::GameActionAst;
use crate::cards::builders::GrantActionAst;
use crate::cards::builders::KeywordActionAst;
use crate::cards::builders::LibraryActionAst;
use crate::cards::builders::LifeResourceActionAst;
use crate::cards::builders::ManaActionAst;
use crate::cards::builders::PermanentStateActionAst;
use crate::cards::builders::RevealLookActionAst;
use crate::cards::builders::StackActionAst;
use crate::cards::builders::TokenActionAst;
use crate::cards::builders::TurnStructureActionAst;

// A sacrifice refers to the captured permanent, not a later incarnation of
// the same card after it leaves and returns to the battlefield.
fn sacrifice_incarnation_reference(mut spec: ChooseSpec) -> ChooseSpec {
    fn exact_filter(filter: &mut ObjectFilter) {
        for constraint in &mut filter.tagged_constraints {
            if constraint.relation == TaggedOpbjectRelation::IsTaggedObject {
                constraint.relation = TaggedOpbjectRelation::SameObjectId;
            }
        }
        for branch in &mut filter.any_of {
            exact_filter(branch);
        }
    }
    match &mut spec {
        ChooseSpec::Tagged(tag) => {
            return ChooseSpec::Object(ObjectFilter::exact_tagged(tag.clone()));
        }
        ChooseSpec::Object(filter) | ChooseSpec::All(filter) => exact_filter(filter),
        ChooseSpec::SurfaceHinted { spec, .. }
        | ChooseSpec::Target(spec)
        | ChooseSpec::WithCount(spec, _)
        | ChooseSpec::WithCountValue(spec, _, _) => {
            **spec = sacrifice_incarnation_reference((**spec).clone());
        }
        _ => {}
    }
    spec
}

pub(super) fn handles_action(action: &SubjectVerbActionAst) -> bool {
    matches!(
        action,
        SubjectVerbActionAst::TurnStructure(TurnStructureActionAst::AdditionalPhases { .. })
            | SubjectVerbActionAst::Characteristics(CharacteristicActionAst::BecomeMonarch)
            | SubjectVerbActionAst::KeywordActions(KeywordActionAst::ClearSuspected { .. })
            | SubjectVerbActionAst::KeywordActions(KeywordActionAst::ClearGoad { .. })
            | SubjectVerbActionAst::Control(ControlActionAst::ControlPlayer { .. })
            | SubjectVerbActionAst::PermanentState(PermanentStateActionAst::Convert { .. })
            | SubjectVerbActionAst::Stack(StackActionAst::Counter { .. })
            | SubjectVerbActionAst::Stack(StackActionAst::CounterUnlessPays { .. })
            | SubjectVerbActionAst::Tokens(TokenActionAst::CreateEmblem { .. })
            | SubjectVerbActionAst::Damage(DamageActionAst::DealDamage { .. })
            | SubjectVerbActionAst::Damage(DamageActionAst::DealDamageEach { .. })
            | SubjectVerbActionAst::Damage(DamageActionAst::DealDamageToRecipients { .. })
            | SubjectVerbActionAst::Damage(DamageActionAst::DealDamageBySources { .. })
            | SubjectVerbActionAst::Damage(DamageActionAst::DealDamageEqualToPower { .. })
            | SubjectVerbActionAst::Damage(DamageActionAst::DealDistributedDamage { .. })
            | SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::Destroy { .. })
            | SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::DestroyAll { .. })
            | SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::DestroyAllAttachedTo { .. })
            | SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::DestroyAllOfChosenColor { .. })
            | SubjectVerbActionAst::KeywordActions(KeywordActionAst::Detain { .. })
            | SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::Discard { .. })
            | SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::DiscardHand)
            | SubjectVerbActionAst::Counters(CounterActionAst::DoubleCountersOnEach { .. })
            | SubjectVerbActionAst::Counters(CounterActionAst::DoubleCountersOnTarget { .. })
            | SubjectVerbActionAst::Mana(ManaActionAst::DoubleManaPool)
            | SubjectVerbActionAst::Mana(ManaActionAst::EmptyManaPool)
            | SubjectVerbActionAst::Mana(ManaActionAst::ActivateManaAbilityOfEachLand)
            | SubjectVerbActionAst::Game(GameActionAst::EndCombatPhase)
            | SubjectVerbActionAst::Game(GameActionAst::DrawGame)
            | SubjectVerbActionAst::Game(GameActionAst::RedirectEnteringSource { .. })
            | SubjectVerbActionAst::Game(GameActionAst::EndTurn)
            | SubjectVerbActionAst::Counters(CounterActionAst::EnergyCounters { .. })
            | SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::Exile { .. })
            | SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::ExileAll { .. })
            | SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::ExileAllAttachedTo { .. })
            | SubjectVerbActionAst::Counters(CounterActionAst::ExperienceCounters { .. })
            | SubjectVerbActionAst::Counters(CounterActionAst::RadCounters { .. })
            | SubjectVerbActionAst::PermanentState(PermanentStateActionAst::Flip { .. })
            | SubjectVerbActionAst::Counters(
                CounterActionAst::ForEachCounterKindPutOrRemove { .. }
            )
            | SubjectVerbActionAst::KeywordActions(KeywordActionAst::Goad { .. })
            | SubjectVerbActionAst::KeywordActions(KeywordActionAst::MustAttackPlayerThisTurn {
                ..
            })
            | SubjectVerbActionAst::KeywordActions(KeywordActionAst::UnlockTargetRoomDoor { .. })
            | SubjectVerbActionAst::Grants(GrantActionAst::GrantAbilityToSource { .. })
            | SubjectVerbActionAst::Grants(GrantActionAst::GrantNextSpellAbilityThisTurn { .. })
            | SubjectVerbActionAst::Damage(DamageActionAst::HealDamage { .. })
            | SubjectVerbActionAst::RevealLook(RevealLookActionAst::LookAtHand { .. })
            | SubjectVerbActionAst::Game(GameActionAst::LoseGame)
            | SubjectVerbActionAst::Counters(CounterActionAst::MoveAllCounters { .. })
            | SubjectVerbActionAst::Counters(CounterActionAst::MoveOneCounter { .. })
            | SubjectVerbActionAst::Counters(CounterActionAst::MoveCounters { .. })
            | SubjectVerbActionAst::Library(LibraryActionAst::MoveToLibraryNthFromTop { .. })
            | SubjectVerbActionAst::LifeResources(LifeResourceActionAst::PayAnyEnergy { .. })
            | SubjectVerbActionAst::LifeResources(LifeResourceActionAst::PayAnyLife { .. })
            | SubjectVerbActionAst::LifeResources(LifeResourceActionAst::PayEnergy { .. })
            | SubjectVerbActionAst::Mana(ManaActionAst::PayMana { .. })
            | SubjectVerbActionAst::PermanentState(PermanentStateActionAst::PhaseIn { .. })
            | SubjectVerbActionAst::PermanentState(PermanentStateActionAst::PhaseInAll { .. })
            | SubjectVerbActionAst::PermanentState(PermanentStateActionAst::PhaseOut { .. })
            | SubjectVerbActionAst::PermanentState(PermanentStateActionAst::PhaseOutAll { .. })
            | SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::PlayFromGraveyardUntilEot)
            | SubjectVerbActionAst::Counters(CounterActionAst::PoisonCounters { .. })
            | SubjectVerbActionAst::Counters(CounterActionAst::PutCounterChoice { .. })
            | SubjectVerbActionAst::Counters(CounterActionAst::PutCounterOfChosenKind { .. })
            | SubjectVerbActionAst::Counters(CounterActionAst::PutCounterOfRandomKind { .. })
            | SubjectVerbActionAst::Counters(CounterActionAst::PutCounterOfKindChosenFrom { .. })
            | SubjectVerbActionAst::Counters(CounterActionAst::NextAdaptIgnoresCounters { .. })
            | SubjectVerbActionAst::Counters(CounterActionAst::PutCountersAll { .. })
            | SubjectVerbActionAst::PutSticker { .. }
            | SubjectVerbActionAst::Stack(StackActionAst::ReduceMatchingSpellCostThisTurn { .. })
            | SubjectVerbActionAst::Stack(StackActionAst::ReduceNextSpellCostThisTurn { .. })
            | SubjectVerbActionAst::Stack(StackActionAst::FreeCastNextSpellThisTurn { .. })
            | SubjectVerbActionAst::KeywordActions(KeywordActionAst::Regenerate { .. })
            | SubjectVerbActionAst::KeywordActions(KeywordActionAst::RegenerateAll { .. })
            | SubjectVerbActionAst::Counters(CounterActionAst::RemoveCountersAll { .. })
            | SubjectVerbActionAst::PermanentState(
                PermanentStateActionAst::RemoveFromCombat { .. }
            )
            | SubjectVerbActionAst::PermanentState(PermanentStateActionAst::ReselectAttackTarget { .. })
            | SubjectVerbActionAst::PermanentState(PermanentStateActionAst::BecomeBlocked { .. })
            | SubjectVerbActionAst::Counters(CounterActionAst::RemoveUpToAnyCounters { .. })
            | SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::ReturnAllToHand { .. })
            | SubjectVerbActionAst::ZoneMoves(
                ZoneMoveActionAst::ReturnAllToHandOfChosenColor { .. }
            )
            | SubjectVerbActionAst::Game(GameActionAst::ReverseTurnOrder)
            | SubjectVerbActionAst::KeywordActions(KeywordActionAst::RingTemptsYou)
            | SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::Sacrifice { .. })
            | SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::SacrificeAll { .. })
            | SubjectVerbActionAst::PermanentState(
                PermanentStateActionAst::ScalePowerToughnessAll { .. }
            )
            | SubjectVerbActionAst::Characteristics(CharacteristicActionAst::SetLifeTotal { .. })
            | SubjectVerbActionAst::Characteristics(CharacteristicActionAst::ReduceSpeed { .. })
            | SubjectVerbActionAst::TurnStructure(TurnStructureActionAst::SkipCombatPhases)
            | SubjectVerbActionAst::TurnStructure(TurnStructureActionAst::SkipCombatPhasesThisTurn)
            | SubjectVerbActionAst::TurnStructure(TurnStructureActionAst::SkipDrawStep)
            | SubjectVerbActionAst::TurnStructure(TurnStructureActionAst::SkipScheduled { .. })
            | SubjectVerbActionAst::TurnStructure(TurnStructureActionAst::SkipMainPhasesThisTurn)
            | SubjectVerbActionAst::TurnStructure(
                TurnStructureActionAst::SkipNextCombatPhaseThisTurn
            )
            | SubjectVerbActionAst::TurnStructure(TurnStructureActionAst::SkipTurn)
            | SubjectVerbActionAst::KeywordActions(KeywordActionAst::BecomePlotted { .. })
            | SubjectVerbActionAst::KeywordActions(KeywordActionAst::BecomeForetold { .. })
            | SubjectVerbActionAst::KeywordActions(KeywordActionAst::Prepare { .. })
            | SubjectVerbActionAst::KeywordActions(KeywordActionAst::Suspect { .. })
            | SubjectVerbActionAst::PermanentState(
                PermanentStateActionAst::SwitchPowerToughness { .. }
            )
            | SubjectVerbActionAst::KeywordActions(KeywordActionAst::TakeInitiative)
            | SubjectVerbActionAst::PermanentState(PermanentStateActionAst::Tap { .. })
            | SubjectVerbActionAst::PermanentState(PermanentStateActionAst::TapAll { .. })
            | SubjectVerbActionAst::PermanentState(PermanentStateActionAst::TapOrUntap { .. })
            | SubjectVerbActionAst::PermanentState(PermanentStateActionAst::TapOrUntapAll { .. })
            | SubjectVerbActionAst::Counters(CounterActionAst::TicketCounters { .. })
            | SubjectVerbActionAst::PermanentState(PermanentStateActionAst::Transform { .. })
            | SubjectVerbActionAst::PermanentState(PermanentStateActionAst::TurnFaceUp { .. })
            | SubjectVerbActionAst::PermanentState(PermanentStateActionAst::TurnFaceDown { .. })
            | SubjectVerbActionAst::KeywordActions(KeywordActionAst::UnlockRoomDoor)
            | SubjectVerbActionAst::PermanentState(PermanentStateActionAst::Untap { .. })
            | SubjectVerbActionAst::PermanentState(PermanentStateActionAst::UntapAll { .. })
            | SubjectVerbActionAst::KeywordActions(KeywordActionAst::VentureIntoDungeon { .. })
            | SubjectVerbActionAst::Game(GameActionAst::WinGame)
    )
}

fn attachment_reference_tag(spec: &ChooseSpec) -> Option<TagKey> {
    if spec.is_target() {
        return None;
    }
    match spec.base() {
        ChooseSpec::Tagged(tag) => Some(tag.clone()),
        ChooseSpec::Object(filter) => watch_tag_from_filter(filter),
        _ => None,
    }
}

fn return_graveyard_player_surface(
    target: &TargetAst,
    ctx: &EffectLoweringContext,
) -> Result<Option<PlayerFilter>, CardTextError> {
    let target = match target {
        TargetAst::WithCount(inner, _) | TargetAst::WithCountValue(inner, _, _) => inner.as_ref(),
        target => target,
    };
    let TargetAst::Object(filter, _, _) = target else {
        return Ok(None);
    };
    if filter.zone != Some(Zone::Graveyard) {
        return Ok(None);
    }
    Ok(resolve_it_tag(filter, &current_reference_env(ctx))?.owner.clone())
}

pub(super) fn compile_return_to_hand(
    subject_verb: &SubjectVerbEffectAst,
    ctx: &mut EffectLoweringContext,
) -> Result<EffectCompileOutcome, CardTextError> {
    let SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::ReturnToHand {
        target,
        random,
        destination_player_surface,
        exiled_with_source_surface,
        set_quantifier_surface,
        set_reference_surface,
    }) = &subject_verb.action
    else {
        unreachable!("typed return-to-hand route requires a ReturnToHand action")
    };
    let role = subject_verb_role(subject_verb.subject.role);
    let player = subject_verb.subject.player;
    let graveyard_player_surface = return_graveyard_player_surface(target, ctx)?;
    let (mut spec, mut choices) =
        resolve_target_spec_with_choices(target, &current_reference_env(ctx))?;
    let actor_surface = if role == SubjectRole::Actor && !matches!(player, PlayerAst::Implicit) {
        let actor = resolve_subject_verb_subject(role, player, ctx, true, true, false)?;
        for choice in actor.into_choices() {
            push_choice(&mut choices, choice);
        }
        Some(actor.clone_player_filter())
    } else {
        None
    };
    // A plural demonstrative in a later per-player sentence refers to the
    // collection chosen by the preceding quantified sentence. `Iterated`
    // cannot resolve an object while only a player loop is active, so retain
    // the producer tag explicitly instead.
    if ctx.iterated_player
        && !ctx.iterated_object
        && set_reference_surface.is_some()
        && matches!(spec.base(), ChooseSpec::Iterated)
        && let Some(tag) = ctx.last_object_tag.as_ref()
    {
        spec = ChooseSpec::Tagged(tag.clone());
    }
    let destination_player_surface = destination_player_surface
        .map(|player| resolve_non_target_player_filter(player, &current_reference_env(ctx)))
        .transpose()?;
    let from_graveyard = target_mentions_graveyard(target);
    if from_graveyard
        && !ctx.iterated_player
        && ctx.last_player_filter.as_ref() != Some(&PlayerFilter::IteratedPlayer)
        && choose_spec_mentions_iterated_player(&spec)
    {
        replace_iterated_player_with_target_player_in_choose_spec(&mut spec);
    }
    // "That player returns a card from their graveyard to their hand": the
    // named actor, not the resolving ability's controller, picks which card
    // returns. A non-target selection otherwise defaults to the controller
    // (or the iterated player inside a player loop), so make the actor's
    // choice explicit before the move.
    // Likewise "they return a land they control to its owner's hand": the
    // named player chooses among their own permanents.
    let actor_chooses_on_battlefield = !from_graveyard
        && matches!(spec, ChooseSpec::WithCount(..))
        && matches!(spec.base(), ChooseSpec::Object(filter) if filter.zone == Some(Zone::Battlefield));
    let mut actor_choice_prelude = Vec::new();
    if (from_graveyard || actor_chooses_on_battlefield)
        && !spec.is_target()
        && !ctx.iterated_player
        && let Some(actor) = actor_surface.as_ref()
        && !matches!(actor, PlayerFilter::You)
        && let ChooseSpec::Object(filter) = spec.base()
        && !filter.tagged_constraints.iter().any(|constraint| {
            matches!(
                constraint.relation,
                crate::filter::TaggedOpbjectRelation::IsTaggedObject
            )
        })
    {
        let tag = ctx.next_tag("returned_choice");
        let choose = crate::effects::ChooseObjectsEffect::new(
            filter.clone(),
            spec.count(),
            actor.clone(),
            tag.clone(),
        )
        .with_count_value_opt(spec.count_value().cloned())
        .in_zone(if from_graveyard {
            Zone::Graveyard
        } else {
            Zone::Battlefield
        });
        actor_choice_prelude.push(Effect::new(choose));
        spec = ChooseSpec::Tagged(tag.as_str().into());
    }
    let move_effect = if from_graveyard {
        let mut effect =
            crate::effects::ReturnFromGraveyardToHandEffect::new(spec.clone(), *random);
        if let Some(player) = actor_surface.clone() {
            effect = effect.with_actor_surface(player);
        }
        if let Some(player) = graveyard_player_surface {
            effect = effect.with_graveyard_player_surface(player);
        }
        if let Some(player) = destination_player_surface.clone() {
            effect = effect.with_destination_player_surface(player);
        }
        Effect::new(effect)
    } else {
        // "return a card exiled with it at random": the random marker is a
        // property of the bounded selection, not of the graveyard-only
        // return effect.
        let randomized = match &spec {
            ChooseSpec::WithCount(inner, count) if *random => {
                Some(ChooseSpec::WithCount(inner.clone(), count.clone().at_random()))
            }
            _ => None,
        };
        if let Some(randomized) = randomized {
            spec = randomized;
        }
        let mut effect = crate::effects::ReturnToHandEffect::with_spec(spec.clone());
        if let Some(player) = actor_surface.clone() {
            effect = effect.with_actor_surface(player);
        }
        if let Some(player) = destination_player_surface.clone() {
            effect = effect.with_destination_player_surface(player);
        }
        if let Some(surface) = exiled_with_source_surface {
            effect = effect.with_exiled_with_source_surface(surface.clone());
        }
        effect = effect.with_set_quantifier_surface(*set_quantifier_surface);
        effect = effect.with_set_reference_surface(set_reference_surface.clone());
        Effect::new(effect)
    };
    let effect = tag_object_target_effect(move_effect, &spec, ctx, "returned");
    // "Target opponent ... returns it to its owner's hand. Then they ...":
    // an authored returning player stays the player antecedent; the owner
    // only names the destination hand.
    ctx.last_player_filter = Some(
        if let Some(actor) = actor_surface
            .as_ref()
            .filter(|actor| !matches!(actor, PlayerFilter::You | PlayerFilter::Any))
        {
            as_followup_player_alias(actor.clone())
        } else if spec.is_target() {
            PlayerFilter::AliasedOwnerOf(ObjectRef::Target)
        } else if let Some(tag) = ctx.last_object_tag.clone() {
            PlayerFilter::AliasedOwnerOf(ObjectRef::tagged(tag))
        } else {
            PlayerFilter::AliasedOwnerOf(ObjectRef::Target)
        },
    );
    let mut effects = actor_choice_prelude;
    effects.push(effect);
    Ok((effects, choices))
}

/// Preserve a mandatory complete-set discard after subject/player lowering.
///
/// `discard all <matching cards>` is parsed as both an eligible-card filter
/// and a `Value::Count` over that same filter. Player resolution can turn an
/// authored target-player reference into a follow-up alias on the eligible
/// filter. Apply that same canonical filter to the count so the runtime still
/// discards exactly the complete eligible set.
fn replace_complete_discard_count_filter(value: &mut Value, filter: &ObjectFilter) {
    match value {
        Value::SurfaceHinted { value, .. } => {
            replace_complete_discard_count_filter(value, filter);
        }
        Value::Count(count_filter) => *count_filter = filter.clone(),
        _ => {}
    }
}

/// `other` is normally evaluated relative to the resolving ability source.
/// In "A deals ... to another target ...", however, it is relative to the
/// grammatical damage source `A`, which may be a tagged trigger participant
/// rather than the Aura/Equipment carrying the ability. Preserve the authored
/// `other` surface and add the exact tagged-identity exclusion used by target
/// legality.
fn bind_other_damage_target_to_tagged_source(target: &mut ChooseSpec, source: &ChooseSpec) {
    let ChooseSpec::Tagged(source_tag) = source.base() else {
        return;
    };

    fn bind(target: &mut ChooseSpec, source_tag: &TagKey) {
        match target {
            ChooseSpec::SurfaceHinted { spec, .. }
            | ChooseSpec::Target(spec)
            | ChooseSpec::WithCount(spec, _)
            | ChooseSpec::WithCountValue(spec, _, _) => bind(spec, source_tag),
            ChooseSpec::Object(filter)
            | ChooseSpec::All(filter)
            | ChooseSpec::ObjectOrPlayer(filter, _)
                if filter.other =>
            {
                if !filter.tagged_constraints.iter().any(|constraint| {
                    constraint.tag.as_str() == source_tag.as_str()
                        && constraint.relation == TaggedOpbjectRelation::IsNotTaggedObject
                }) {
                    filter
                        .tagged_constraints
                        .push(crate::filter::TaggedObjectConstraint {
                            tag: source_tag.clone(),
                            relation: TaggedOpbjectRelation::IsNotTaggedObject,
                        });
                }
            }
            _ => {}
        }
    }

    bind(target, source_tag);
}

/// "+1: Put a loyalty counter on Gideon for each creature target opponent
/// controls." (Gideon, Champion of Justice; Sting, Bilbo's Sword): a player
/// named only inside the counter amount is still a target the ability must
/// announce (CR 115.1, 601.2c / 602.2b), exactly as the token-count and
/// player-effect amount readers declare it.
pub(super) fn compile_put_counters_action(
    subject_verb: &SubjectVerbEffectAst,
    ctx: &mut EffectLoweringContext,
) -> Result<EffectCompileOutcome, CardTextError> {
    let mut value_choices = Vec::new();
    if let SubjectVerbActionAst::Counters(CounterActionAst::PutCounters { count, .. }) =
        &subject_verb.action
    {
        let resolved = resolve_value_it_tag(count, &current_reference_env(ctx))?;
        super::collect_value_player_target_choices(&resolved, &mut value_choices);
    }
    let (mut effects, mut choices) = compile_put_counters_action_inner(subject_verb, ctx)?;
    // A controller target inside a resolution-time recipient choice is
    // announced now. The recipient permanents are still chosen later.
    for effect in &effects {
        if let Some(choose) = effect.downcast_ref::<crate::effects::ChooseObjectsEffect>() {
            super::collect_object_filter_player_target_choices(&choose.filter, &mut value_choices);
        }
    }
    let mut prelude = Vec::new();
    for choice in value_choices {
        let reuses_prior_player_target = ctx
            .last_player_filter
            .as_ref()
            .is_some_and(|player| super::player_target_choice_matches_filter(&choice, player));
        if !choices.iter().any(|existing| existing == &choice) && !reuses_prior_player_target {
            prelude.push(Effect::new(crate::effects::TargetOnlyEffect::new(choice.clone())));
            push_choice(&mut choices, choice);
        }
    }
    prelude.append(&mut effects);
    Ok((prelude, choices))
}

fn compile_put_counters_action_inner(
    subject_verb: &SubjectVerbEffectAst,
    ctx: &mut EffectLoweringContext,
) -> Result<EffectCompileOutcome, CardTextError> {
    let SubjectVerbActionAst::Counters(CounterActionAst::PutCounters {
        borrow_keyword_variants,
        maximum_total,
        counter_type,
        count,
        target,
        target_count,
        distributed,
        required_recipient,
    }) = &subject_verb.action
    else {
        unreachable!("typed put-counters route requires a PutCounters action")
    };
    let (base_spec, _) = resolve_target_spec_with_choices(target, &current_reference_env(ctx))?;
    let resolved_count = resolve_value_it_tag(count, &current_reference_env(ctx))?;
    // Player counter placement uses the same authored PutCounters operation,
    // but executes through the existing player-marker owner rather than the
    // permanent-only PutCounters executor. Preserve target announcement.
    // "Put a research counter on you" resolves its recipient as the source's
    // controller, the same player as an explicit `you` player filter.
    let player_recipient = match base_spec.base() {
        ChooseSpec::Player(player) => Some(player.clone()),
        ChooseSpec::SourceController => Some(PlayerFilter::You),
        _ => None,
    };
    if let Some(player) = player_recipient
        && maximum_total.is_none() && target_count.is_none()
        && !*distributed && required_recipient.is_none()
    {
        let effect = Effect::player_counters(*counter_type, resolved_count, player);
        let choices = if base_spec.is_target() { vec![base_spec] } else { Vec::new() };
        return Ok((vec![effect], choices));
    }
    let mut spec = base_spec;
    if let Some(target_count) = target_count {
        spec = with_target_count_preserving_value(spec, *target_count);
    }
    // An indefinite recipient is chosen at resolution by the clause's actor.
    // Bare Object specs are legacy cast-time selections in target discovery,
    // so expose the existing ChooseObjects + tagged-counter composition for
    // "you" as well as other players. Existing bound object references do not
    // introduce a new selection. A division with a mandatory member
    // ("among it and any number of commanders") keeps the executor's own
    // recipient selection, which always includes that member.
    if !spec.is_target() && required_recipient.is_none() {
        let chosen = match &spec {
            ChooseSpec::WithCount(inner, choice_count) => match inner.as_ref() {
                ChooseSpec::Object(filter) => Some((filter.clone(), *choice_count)),
                _ => None,
            },
            ChooseSpec::Object(filter) => Some((filter.clone(), ChoiceCount::exactly(1))),
            _ => None,
        };
        if let Some((mut filter, choice_count)) = chosen {
            let subject = resolve_subject_verb_subject(
                subject_verb_role(subject_verb.subject.role),
                subject_verb.subject.player,
                ctx,
                true,
                true,
                true,
            )?;
            let chooser = subject.clone_player_filter();
            // "Blight N" (you): the counter executor chooses the recipient
            // itself, so an optional blight offers only creatures that can
            // have -1/-1 counters put on them, exactly like the blight cost.
            let own_blight = is_you_player_filter(&chooser)
                && count.has_surface_hint(ironsmith_core::ValueSurfaceHint::BlightKeywordAction);
            if !own_blight
                && (!is_you_player_filter(&chooser)
                    || (filter.tagged_constraints.is_empty()
                        && !filter.source
                        && filter.specific.is_none()))
            {
                subject.apply_player_refs_to_filter(&mut filter, ctx);
                // Each resolution-time choice binds only this instruction's
                // recipients, including when a mode repeats (CR 700.2d).
                let tag = ctx.next_tag("counters");
                let choose = crate::effects::ChooseObjectsEffect::new(
                    filter,
                    choice_count,
                    chooser,
                    tag.clone(),
                )
                .in_zone(Zone::Battlefield)
                .replace_tagged_objects();
                let mut put_counters = crate::effects::PutCountersEffect::new(
                    *counter_type,
                    resolved_count,
                    ChooseSpec::Tagged(tag.clone()),
                );
                put_counters.keyword_grant = borrow_keyword_variants.then_some(ironsmith_core::effect::KeywordCounterGrant::FromCondition);
                put_counters.maximum_total = *maximum_total;
                if count.has_surface_hint(ironsmith_core::ValueSurfaceHint::BlightKeywordAction) {
                    put_counters = put_counters
                        .with_completion_action(crate::events::KeywordActionKind::Blight);
                }
                if *distributed {
                    put_counters = put_counters.with_distributed(true);
                }
                ctx.last_object_tag = Some(tag);
                return Ok((
                    vec![Effect::new(choose), Effect::new(put_counters)],
                    subject.into_choices(),
                ));
            }
        }
    }
    let mut put_counters =
        crate::effects::PutCountersEffect::new(*counter_type, resolved_count, spec.clone());
    put_counters.keyword_grant = borrow_keyword_variants.then_some(ironsmith_core::effect::KeywordCounterGrant::FromCondition);
    put_counters.maximum_total = *maximum_total;
    if count.has_surface_hint(ironsmith_core::ValueSurfaceHint::BlightKeywordAction) {
        put_counters =
            put_counters.with_completion_action(crate::events::KeywordActionKind::Blight);
    }
    if let Some(target_count) = target_count {
        put_counters = put_counters.with_target_count(*target_count);
    }
    if *distributed {
        put_counters = put_counters.with_distributed(true);
    }
    if let Some(required) = required_recipient {
        let (required_spec, _) =
            resolve_target_spec_with_choices(required, &current_reference_env(ctx))?;
        put_counters = put_counters.with_required_recipient(required_spec);
    }
    let effect = tag_object_target_effect(Effect::new(put_counters), &spec, ctx, "counters");
    if !spec.is_target()
        && let ChooseSpec::Object(filter) = spec.base()
        && let [constraint] = filter.tagged_constraints.as_slice()
        && constraint.relation == crate::target::TaggedOpbjectRelation::IsTaggedObject
    {
        ctx.last_object_tag = Some(constraint.tag.clone());
    }
    let choices = if spec.is_target() {
        vec![spec.clone()]
    } else {
        Vec::new()
    };
    Ok((vec![effect], choices))
}

pub(super) fn compile_subject_verb_late(
    subject_verb: &SubjectVerbEffectAst,
    ctx: &mut EffectLoweringContext,
) -> Result<Option<EffectCompileOutcome>, CardTextError> {
    let role = subject_verb_role(subject_verb.subject.role);
    let player = subject_verb.subject.player;
    let (tap_actor, tap_actor_choices) = if matches!(
        &subject_verb.action,
        SubjectVerbActionAst::PermanentState(
            PermanentStateActionAst::Tap { .. }
                | PermanentStateActionAst::TapAll { .. }
                | PermanentStateActionAst::TapOrUntap { .. }
                | PermanentStateActionAst::TapOrUntapAll { .. }
                | PermanentStateActionAst::Untap { .. }
                | PermanentStateActionAst::UntapAll { .. }
        )
    ) && !matches!(player, PlayerAst::Implicit)
    {
        let actor = resolve_subject_verb_subject(role, player, ctx, true, true, false)?;
        (Some(actor.clone_player_filter()), actor.into_choices())
    } else {
        (None, Vec::new())
    };
    let result = match &subject_verb.action {
        SubjectVerbActionAst::Grants(GrantActionAst::GrantAbilityToSource {
            ability,
            duration,
        }) => {
            let lowered = lower_parsed_ability(ability.as_ref().clone())?;
            Ok((
                vec![Effect::new(
                    crate::effects::ApplyContinuousEffect::with_spec(
                        crate::target::ChooseSpec::Source,
                        crate::continuous::Modification::AddAbilityGeneric(lowered),
                        duration.clone(),
                    ),
                )],
                Vec::new(),
            ))
        }
        SubjectVerbActionAst::PermanentState(PermanentStateActionAst::TurnFaceDown { target }) => {
            let (effects, choices) =
                compile_tagged_effect_for_target(target, ctx, "turned_face_down", |spec| {
                    Effect::turn_face_down(quantified_object_spec_as_all(spec))
                })?;
            Ok((effects, choices))
        }
        SubjectVerbActionAst::PermanentState(PermanentStateActionAst::TurnFaceUp { target }) => {
            let (effects, choices) =
                compile_tagged_effect_for_target(target, ctx, "turned_face_up", |spec| {
                    Effect::turn_face_up(quantified_object_spec_as_all(spec))
                })?;
            Ok((effects, choices))
        }
        SubjectVerbActionAst::Damage(DamageActionAst::DealDamage {
            amount,
            target,
            unpreventable,
        }) => {
            let mut target_bound_amount = amount.clone();
            fn bind_history_recipient(value: &mut Value, recipient: &ChooseSpec) {
                match value {
                    Value::SurfaceHinted { value, .. } => bind_history_recipient(value, recipient),
                    Value::DamageHistory(query) => {
                        if let ironsmith_core::DamageHistoryRecipients::Reference(spec) =
                            &mut query.recipients
                            && matches!(spec.base(), ChooseSpec::Tagged(tag) if tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str())
                        {
                            *spec = Box::new(recipient.clone());
                        }
                    }
                    _ => {}
                }
            }
            if matches!(target, TargetAst::Object(_, Some(_), _)) {
                let (recipient, _) =
                    resolve_target_spec_with_choices(target, &current_reference_env(ctx))?;
                bind_history_recipient(&mut target_bound_amount, &recipient);
            }
            if let TargetAst::Player(filter, Some(_))
            | TargetAst::PlayerOrPlaneswalker(filter, Some(_)) = target
            {
                // The explicit player target is a typed same-clause
                // antecedent for an authored "that player" inside the damage
                // amount. This is local to this action, so it takes precedence
                // even when an enclosing trigger or loop also carries an
                // iterated-player binding.
                bind_relative_iterated_player_in_value_to_player_filter(
                    &mut target_bound_amount,
                    &PlayerFilter::Target(Box::new(filter.clone())),
                );
            }
            // Bind the same-clause player first. Contextual reference
            // resolution may otherwise consume the IteratedPlayer placeholder
            // as an older trigger/loop antecedent, losing the nearer explicit
            // target provenance before the binder can see it.
            let mut amount_refs = current_reference_env(ctx);
            if let TargetAst::Player(_, _) = target {
                let (recipient, _) = resolve_target_spec_with_choices(target, &amount_refs)?;
                if let ChooseSpec::Player(player) = recipient.base()
                    && !player.mentions_iterated_player()
                {
                    // "to that land's controller equal to ... that player's
                    // graveyard": the explicit recipient is the nearest
                    // player antecedent, even though the destroyed land's
                    // own target filter introduced no player noun.
                    amount_refs.last_player_filter =
                        crate::model::reference_state::RefState::Known(player.clone());
                    amount_refs.iterated_player = false;
                }
            }
            let resolved_amount = resolve_value_it_tag(&target_bound_amount, &amount_refs)?;
            let (mut effects, choices) =
                compile_tagged_effect_for_target(target, ctx, "damaged", |spec| {
                    if *unpreventable {
                        Effect::deal_unpreventable_damage(resolved_amount.clone(), spec)
                    } else {
                        Effect::deal_damage(resolved_amount.clone(), spec)
                    }
                })?;
            if let TargetAst::Player(filter, _) = target
                && matches!(filter, PlayerFilter::IteratedPlayer)
                && !ctx.iterated_player
            {
                // "deals damage to that player": the recipient is the existing
                // player antecedent, not a newly announced target. Keep it.
            } else if let TargetAst::Player(filter, explicit_target_span) = target {
                ctx.last_player_filter = Some(if explicit_target_span.is_some() {
                    PlayerFilter::Target(Box::new(filter.clone()))
                } else {
                    as_followup_player_alias(filter.clone())
                });
            } else if let TargetAst::PlayerOrPlaneswalker(filter, _) = target {
                ctx.last_player_filter = Some(PlayerFilter::Target(Box::new(filter.clone())));
            } else if target_is_any_damage_target(target) {
                let tag = ctx.next_tag("damaged");
                ctx.last_object_tag = Some(tag.clone());
                if let Some(effect) = effects.pop() {
                    let mut tagged = crate::effects::TaggedEffect::new(tag, effect);
                    tagged.outcome_only = ctx.declared_target_references.contains(target);
                    effects.push(Effect::new(tagged));
                }
                ctx.last_player_filter = Some(PlayerFilter::DamagedPlayer);
            }
            Ok((effects, choices))
        }
        SubjectVerbActionAst::Damage(DamageActionAst::DealDamageBySources {
            sources,
            source_binding,
            amount,
            target,
        }) => {
            let refs = current_reference_env(ctx);
            let amount = resolve_value_it_tag(amount, &refs)?;
            let mut specs = Vec::new();
            let mut groups = Vec::new();
            let mut declarations = Vec::new();
            let mut effects = Vec::new();
            let mut choices = Vec::new();
            for source in sources {
                let (mut spec, mut source_choices) = match source {
                    // A nontargeted source filter in this plural-source
                    // instruction names every matching live source.
                    TargetAst::Object(filter, None, _) => {
                        (ChooseSpec::All(resolve_it_tag(filter, &refs)?), Vec::new())
                    }
                    _ => resolve_target_spec_with_choices(source, &refs)?,
                };
                for group in &groups {
                    bind_other_damage_target_to_tagged_source(&mut spec, group);
                    for choice in &mut source_choices {
                        bind_other_damage_target_to_tagged_source(choice, group);
                    }
                }
                if spec.is_target() {
                    let tag = reserved_or_next_object_tag(ctx, "damage_source");
                    effects.push(
                        Effect::new(crate::effects::TargetOnlyEffect::new(spec.clone()))
                            .tag(tag.clone()),
                    );
                    groups.push(ChooseSpec::Tagged(tag));
                } else if matches!(spec.base(), ChooseSpec::Tagged(_) | ChooseSpec::All(_)) {
                    groups.push(spec.clone());
                } else {
                    return Err(CardTextError::ParseError("multi-source damage needs target declarations or a previously bound object set".into()));
                }
                for choice in source_choices {
                    push_choice(&mut choices, choice);
                }
                specs.push(groups.last().expect("source group was bound").clone());
                declarations.push(spec);
            }
            let (mut recipient, mut recipient_choices) =
                resolve_target_spec_with_choices(target, &refs)?;
            for group in &groups {
                bind_other_damage_target_to_tagged_source(&mut recipient, group);
                for choice in &mut recipient_choices {
                    bind_other_damage_target_to_tagged_source(choice, group);
                }
            }
            for choice in recipient_choices {
                push_choice(&mut choices, choice);
            }
            let damage = Effect::new(
                crate::effects::DealDamageBySourcesEffect::new(specs, amount, recipient.clone())
                    .with_source_binding(*source_binding)
                    .with_source_declarations(declarations),
            );
            effects.push(tag_object_target_effect(damage, &recipient, ctx, "damaged"));
            Ok((effects, choices))
        }
        SubjectVerbActionAst::Damage(DamageActionAst::DealDamageToRecipients {
            amount,
            recipients,
            object_groups,
            player_groups,
        }) => {
            let refs = current_reference_env(ctx);
            let amount = resolve_value_it_tag(amount, &refs)?;
            let mut specs = Vec::new();
            for target in recipients {
                let (spec, choices) = resolve_target_spec_with_choices(target, &refs)?;
                if !choices.is_empty() || spec.is_target() {
                    return Err(CardTextError::ParseError(
                        "shared damage recipient set requires previously bound references".into(),
                    ));
                }
                specs.push(spec);
            }
            for filter in object_groups {
                specs.push(ChooseSpec::All(resolve_it_tag(filter, &refs)?));
            }
            for filter in player_groups {
                let (spec, choices) = resolve_target_spec_with_choices(
                    &TargetAst::Player(filter.clone(), None),
                    &refs,
                )?;
                if !choices.is_empty() {
                    return Err(CardTextError::ParseError(
                        "shared damage player group cannot declare a target".into(),
                    ));
                }
                let ChooseSpec::Player(player) = spec.unhinted() else {
                    return Err(CardTextError::ParseError(
                        "unsupported shared damage player group".into(),
                    ));
                };
                specs.push(ChooseSpec::EachPlayer(player.clone()));
            }
            let mut damage = Effect::new(crate::effects::DealDamageToRecipientsEffect {
                amount,
                recipients: specs,
            });
            // "Creatures dealt damage this way" requires the actual affected
            // set, including prevention, not the full list of recipients.
            if ctx.auto_tag_object_targets {
                let tag = reserved_or_next_object_tag(ctx, "damaged");
                damage = damage.tag(tag.clone());
                ctx.last_object_tag = Some(tag);
            }
            Ok((vec![damage], Vec::new()))
        }
        SubjectVerbActionAst::Damage(DamageActionAst::DealDamageEach { amount, filter }) => {
            let outer_env = current_reference_env(ctx);
            // The damage fanout supplies a recipient-local object frame. With
            // no outer antecedent, "that creature" in the amount denotes
            // that recipient, not an unconstrained object count.
            let amount_env = if outer_env.known_last_object_tag().is_none()
                && crate::tag_support::value_references_tag(amount, crate::tag::CompilerReferenceTag::It.as_str())
            {
                let mut env = outer_env.clone();
                env.last_object_tag = crate::model::reference_state::RefState::Known(
                    crate::tag::CompilerReferenceTag::It.bind().into(),
                );
                env.iterated_object = true;
                env
            } else { outer_env.clone() };
            let resolved_amount = resolve_value_it_tag(amount, &amount_env)?;
            let resolved_filter = resolve_it_tag(filter, &outer_env)?;
            let tag = ctx.next_tag("damaged");
            ctx.last_object_tag = Some(tag.clone());
            let effect = Effect::new(crate::effects::DealDamageEachEffect {
                amount: resolved_amount,
                filter: resolved_filter,
            })
            .tag(tag);
            Ok((vec![effect], Vec::new()))
        }
        SubjectVerbActionAst::Damage(DamageActionAst::DealDistributedDamage {
            amount,
            target,
            source,
            chooser,
            distribution,
        }) => {
            let resolved_amount = resolve_value_it_tag(amount, &current_reference_env(ctx))?;
            let (source_spec, source_choices) =
                resolve_target_spec_with_choices(source, &current_reference_env(ctx))?;
            let (mut effects, choices) =
                compile_tagged_effect_for_target(target, ctx, "damaged", |spec| {
                    // "divided evenly, rounded down, among all creatures ...":
                    // an untargeted, uncounted object set is every matching
                    // object as the damage is dealt, not a choice.
                    let spec = match spec {
                        ChooseSpec::Object(filter)
                            if *distribution
                                == ironsmith_core::DamageDistributionMode::EvenRoundedDown
                                && !filter.source =>
                        {
                            ChooseSpec::All(filter)
                        }
                        spec => spec,
                    };
                    Effect::new(
                        crate::effects::DealDistributedDamageEffect::new(
                            resolved_amount.clone(),
                            spec,
                        )
                        .with_source(source_spec.clone())
                        .with_chooser(chooser.clone())
                        .with_distribution(*distribution),
                    )
                })?;
            let mut choices = choices;
            for choice in source_choices {
                push_choice(&mut choices, choice);
            }
            if target_is_any_damage_target(target) {
                let tag = ctx.next_tag("damaged");
                ctx.last_object_tag = Some(tag.clone());
                if let Some(effect) = effects.pop() {
                    let mut tagged = crate::effects::TaggedEffect::new(tag, effect);
                    tagged.outcome_only = ctx.declared_target_references.contains(target);
                    effects.push(Effect::new(tagged));
                }
            }
            Ok((effects, choices))
        }
        SubjectVerbActionAst::Damage(DamageActionAst::DealDamageEqualToPower {
            source,
            amount,
            target,
            unpreventable,
        }) => {
            let (source_spec, mut choices) =
                resolve_target_spec_with_choices(source, &current_reference_env(ctx))?;
            // A bare "it" damage subject inside a becomes-blocked trigger
            // refers to the trigger's source; last-object memory is seeded
            // with the BLOCKER there (for "that creature" references), so
            // the pronoun must not inherit it as the damage source.
            // The pronoun may already have been bound to the blocker by the
            // reference annotation; its retained surface still says `it`.
            let source_is_bare_it = matches!(
                source,
                TargetAst::Tagged(tag, _) if tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str()
            ) || matches!(
                source_spec.source_reference_surface(),
                Some(crate::target::SourceReferenceSurface::ThisPermanentType(text))
                    if text.eq_ignore_ascii_case("it")
            );
            // A bare `it` whose nearest object antecedent is a discarded card
            // ("Target player discards two cards. If this spell was kicked,
            // it deals 3 damage to that player") cannot be the damage
            // source: discarded cards sit in a graveyard and the sentence
            // names the resolving spell or ability.
            // Likewise "Return target creature to its owner's hand. If this
            // spell was kicked, it deals 2 damage to another target creature"
            // (Jilt): once the condition names the source, a bare `it` whose
            // nearest object was just returned to a hand is the source.
            let source_names_bounced_object = source_is_bare_it
                && current_reference_env(ctx).has_source_object_antecedent()
                && matches!(
                    source_spec.base(),
                    ChooseSpec::Tagged(tag) if tag.as_str().starts_with("returned_")
                );
            // A damage recipient may be a player. "It deals ... to any
            // other target" retains the spell as subject after that action.
            let repeats_source = source_is_bare_it
                && matches!(target, TargetAst::AnyOtherTarget(_))
                && matches!(source_spec.base(), ChooseSpec::Tagged(tag) if tag.as_str().starts_with("damaged_"));
            let source_spec = if repeats_source || source_names_bounced_object
                || source_is_bare_it
                    && matches!(
                        source_spec.base(),
                        ChooseSpec::Tagged(tag)
                            if tag.as_str() == "blocking"
                                || tag.as_str() == "discarded"
                                || tag.as_str().starts_with("discarded_")
                    ) {
                ChooseSpec::Source
            } else {
                source_spec
            };
            // "This creature deals damage equal to its power": when the damage
            // subject is the ability's own source, the possessive names that
            // subject, never an object an activation cost introduced ("{T},
            // Unattach <Equipment>: This creature deals damage equal to its
            // power ...").
            // In "each creature ... deals damage equal to its power",
            // the iterated creature is also the local damage source.
            let amount = if matches!(source_spec.base(), ChooseSpec::Source | ChooseSpec::Iterated) {
                bind_it_characteristic_to_damage_source_subject(amount)
            } else {
                amount.clone()
            };
            let source_tag = source_spec
                .is_target()
                .then(|| reserved_or_next_object_tag(ctx, "damage_source"));
            let mut recipient_refs = current_reference_env(ctx);
            // Inside "for each opponent, ... deals damage to that player" the
            // iterated player is the recipient; the source's controller is
            // never the antecedent there.
            if let Some(tag) = source_tag.as_ref()
                && !ctx.iterated_player
                && let ChooseSpec::Object(filter) = source_spec.base()
                && (filter.controller.is_some() || filter.owner.is_some())
            {
                let reference = ObjectRef::tagged(tag.clone());
                let explicit_recipient = matches!(target, TargetAst::Object(_, Some(_), _));
                recipient_refs.last_player_filter = crate::model::reference_state::RefState::Known(
                    if explicit_recipient && filter.owner.is_none() {
                        // The two target slots are announced together. Their
                        // shared-player requirement owns this relationship;
                        // the source's runtime tag does not exist yet.
                        PlayerFilter::TargetPlayerOrControllerOfTarget
                    } else if filter.owner.is_some() {
                        PlayerFilter::AliasedOwnerOf(reference)
                    } else {
                        PlayerFilter::AliasedControllerOf(reference)
                    },
                );
                recipient_refs.iterated_player = false;
            }
            // "It deals damage to target player equal to the number of
            // nonbasic lands that player controls" (Anathemancer): as for the
            // plain damage arm, the explicit player target is the same-clause
            // antecedent of "that player" inside the amount.
            let mut amount = amount;
            if let TargetAst::Player(filter, Some(_))
            | TargetAst::PlayerOrPlaneswalker(filter, Some(_)) = target
            {
                bind_relative_iterated_player_in_value_to_player_filter(
                    &mut amount,
                    &PlayerFilter::Target(Box::new(filter.clone())),
                );
            }
            let amount = resolve_value_it_tag(&amount, &current_reference_env(ctx))?;
            let relation_source = source_tag
                .as_ref()
                .map(|tag| ChooseSpec::Tagged(tag.clone()))
                .unwrap_or_else(|| source_spec.clone());
            let mut damage_target_spec = if source == target {
                source_spec.clone()
            } else {
                let (mut target_spec, mut target_choices) =
                    resolve_target_spec_with_choices(target, &recipient_refs)?;
                if !target_spec.is_target() || !source_spec.is_target() {
                    bind_other_damage_target_to_tagged_source(&mut target_spec, &relation_source);
                    for choice in &mut target_choices {
                        bind_other_damage_target_to_tagged_source(choice, &relation_source);
                    }
                }
                // For two announced object slots, `other` is represented by
                // the ordinary distinct-target group. Adding a runtime-only
                // tag constraint here would make the announcement unbound.
                for choice in target_choices {
                    push_choice(&mut choices, choice);
                }
                target_spec
            };

            let mut effects = Vec::new();
            let mut damage_source_spec = source_spec.clone();
            // `this creature` still names the resolving ability's source
            // when another object deals damage. Capture it before the
            // execution wrapper temporarily changes the damage source.
            if matches!(damage_target_spec.base(), ChooseSpec::Source)
                && !matches!(damage_source_spec.base(), ChooseSpec::Source)
            {
                let original_source = ctx.next_tag("damage_recipient_source");
                effects.push(Effect::new(crate::effects::TagMatchingObjectsEffect::new(
                    ObjectFilter::source(),
                    original_source.clone(),
                )));
                let mut hints = damage_target_spec.surface_hints().to_vec();
                if hints.is_empty() {
                    hints.push(crate::target::ChooseSpecSurfaceHint::SourceReference(
                        crate::target::SourceReferenceSurface::ThisPermanentType(
                            "this source".into(),
                        ),
                    ));
                }
                damage_target_spec =
                    ChooseSpec::Tagged(original_source.into()).with_surface_hints(hints);
            }
            // An explicit target becomes the local source of
            // `ExecuteWithSourceEffect`, so its characteristic values remain
            // source-relative. An anaphoric `it`, however, has already been
            // resolved through the reference environment; bind the same
            // concrete identity into `its power`/`its toughness` values.
            let damage_amount = if matches!(
                source,
                TargetAst::Tagged(tag, _) if tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str()
            ) && !matches!(
                source_spec.base(),
                ChooseSpec::Tagged(tag) if tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str()
            ) {
                bind_source_value_to_damage_source(&amount, &source_spec)
            } else {
                amount.clone()
            };

            if let Some(source_tag) = source_tag {
                effects.push(
                    Effect::new(crate::effects::TargetOnlyEffect::new(source_spec.clone()))
                        .tag(source_tag.clone()),
                );
                ctx.last_object_tag = Some(source_tag.clone());
                // A reflexive instruction has just one announced target.
                // TargetOnly retains its legality check. Read the same
                // selection for both roles instead of projecting another
                // target slot into the damage instruction.
                if source == target {
                    damage_source_spec = ChooseSpec::Tagged(source_tag.clone());
                    damage_target_spec = ChooseSpec::Tagged(source_tag.clone());
                }
                // "... deals damage ... to that player" where that player is
                // the targeted source's controller: bind to the declaration.
                if let ChooseSpec::Player(PlayerFilter::ControllerOf(object)) =
                    &mut damage_target_spec
                    && *object == crate::target::ObjectRef::Target
                {
                    *object = crate::target::ObjectRef::tagged(source_tag.clone());
                }
            }

            let mass_damage_filter = if damage_target_spec.is_target() {
                None
            } else {
                match damage_target_spec.base() {
                    ChooseSpec::All(filter) => Some(filter),
                    ChooseSpec::Object(filter) if filter.has_plural_object_noun_surface() => {
                        Some(filter)
                    }
                    _ => None,
                }
            };
            // CR 614.6. A replacement can turn "create a token" into
            // several tokens. "It deals ... to you" then refers to every
            // created object in the original instruction's receipt.
            if let ChooseSpec::Tagged(tag) = damage_source_spec.base()
                && ctx.created_token_names.iter().any(|(_, created)| created.as_str() == tag.as_str())
                && matches!(damage_target_spec.base(),
                    ChooseSpec::SourceController | ChooseSpec::Player(PlayerFilter::You))
            {
                effects.push(Effect::new(
                    crate::effects::DealDamageBySourcesEffect::new(
                        vec![damage_source_spec.clone()], damage_amount.clone(), damage_target_spec.clone(),
                    ).with_source_binding(ironsmith_core::DamageSourceSetBinding::CapturedIncarnations)
                     .with_unpreventable(*unpreventable),
                ));
            } else if let Some(filter) = mass_damage_filter
                && source != target
            {
                // One source dealing to a quantified recipient set is one
                // damage occurrence, including one lifelink gain. Resolve the
                // set under the actual damage source before any consequences.
                let recipients = ChooseSpec::All(filter.clone());
                let damage = if *unpreventable {
                    Effect::deal_unpreventable_damage(damage_amount.clone(), recipients.clone())
                } else {
                    Effect::deal_damage(damage_amount.clone(), recipients.clone())
                };
                // Keep capture inside the source binding: source-relative
                // recipient filters must use that creature, not its grantor.
                let damage = tag_object_target_effect(damage, &recipients, ctx, "damaged");
                effects.push(Effect::new(crate::effects::ExecuteWithSourceEffect::new(
                    damage_source_spec.clone(),
                    damage,
                )));
            } else if let Some(filter) = mass_damage_filter {
                // The quantified subject and reflexive recipient are the same
                // set, but each object damages only itself. Capture every
                // source and value once before the shared occurrence begins.
                let damage = Effect::new(
                    crate::effects::DealDamageBySourcesEffect::new(
                        vec![ChooseSpec::All(filter.clone())],
                        damage_amount.clone(),
                        ChooseSpec::Source,
                    )
                    .with_recipient_binding(ironsmith_core::DamageRecipientSetBinding::EachSource)
                    .with_unpreventable(*unpreventable),
                );
                effects.push(tag_object_target_effect(
                    damage,
                    &ChooseSpec::All(filter.clone()),
                    ctx,
                    "damaged",
                ));
            } else {
                let damage = if *unpreventable {
                    Effect::deal_unpreventable_damage(
                        damage_amount.clone(),
                        damage_target_spec.clone(),
                    )
                } else {
                    Effect::deal_damage(damage_amount.clone(), damage_target_spec.clone())
                };
                let damage_effect = Effect::new(crate::effects::ExecuteWithSourceEffect::new(
                    damage_source_spec.clone(),
                    damage,
                ));
                // "It deals 1 damage to any target. If a Dragon is dealt
                // damage this way, destroy it": an any-target recipient is
                // an object result exactly like the sourceless damage form.
                let damage_effect = if target_is_any_damage_target(target) {
                    if ctx.auto_tag_object_targets {
                        let tag = ctx
                            .take_reserved_object_result_tag("damaged")
                            .unwrap_or_else(|| ctx.next_tag("damaged"));
                        ctx.last_object_tag = Some(tag.clone());
                        damage_effect.tag(tag)
                    } else {
                        damage_effect
                    }
                } else {
                    tag_object_target_effect(damage_effect, &damage_target_spec, ctx, "damaged")
                };
                effects.push(damage_effect);
            }

            if let TargetAst::Player(PlayerFilter::IteratedPlayer, _) = target
                && !ctx.iterated_player
            {
                // "deals damage to that player": keep the existing antecedent.
            } else if let TargetAst::Player(filter, _)
            | TargetAst::PlayerOrPlaneswalker(filter, _) = target
            {
                ctx.last_player_filter = Some(PlayerFilter::Target(Box::new(filter.clone())));
            } else if matches!(
                target,
                TargetAst::AnyTarget(_) | TargetAst::AnyOtherTarget(_)
            ) {
                ctx.last_player_filter = Some(PlayerFilter::DamagedPlayer);
            }

            Ok((effects, choices))
        }
        SubjectVerbActionAst::PermanentState(PermanentStateActionAst::Tap { target }) => {
            let (spec, choices) =
                resolve_target_spec_with_choices(target, &current_reference_env(ctx))?;
            // A state change names the existing permanent of its antecedent.
            // A replacement-added move cannot turn it into a later incarnation.
            let spec = exact_tap_reference(spec);
            let base_effect = Effect::new(
                crate::effects::TapEffect::with_spec(spec.clone()).with_actor(tap_actor.clone()),
            );
            let effect = tag_object_target_effect(base_effect, &spec, ctx, "tapped");
            Ok((vec![effect], choices))
        }
        SubjectVerbActionAst::PermanentState(PermanentStateActionAst::Untap { target }) => {
            let (spec, choices) =
                resolve_target_spec_with_choices(target, &current_reference_env(ctx))?;
            let base_effect = Effect::new(
                crate::effects::UntapEffect::with_spec(spec.clone()).with_actor(tap_actor.clone()),
            );
            let effect = tag_object_target_effect(base_effect, &spec, ctx, "untapped");
            Ok((vec![effect], choices))
        }
        SubjectVerbActionAst::PermanentState(PermanentStateActionAst::TapAll { filter }) => {
            let resolved_filter = resolve_it_tag(filter, &current_reference_env(ctx))?;
            let (mut prelude, choices) = target_context_prelude_for_filter(&resolved_filter);
            if ctx.auto_tag_object_targets {
                let tag = ctx.next_tag("tapped");
                prelude.push(Effect::new(crate::effects::TagMatchingObjectsEffect::new(
                    resolved_filter.clone(),
                    tag.clone(),
                )));
                ctx.last_object_tag = Some(tag);
            }
            prelude.push(Effect::new(
                crate::effects::TapEffect::all(resolved_filter).with_actor(tap_actor.clone()),
            ));
            Ok((prelude, choices))
        }
        SubjectVerbActionAst::PermanentState(PermanentStateActionAst::UntapAll { filter }) => {
            let refs = current_reference_env(ctx);
            let unresolved_demonstrative_set = refs.known_last_object_tag().is_none()
                && filter.tagged_constraints.iter().any(|constraint| {
                    constraint.tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str()
                        && matches!(constraint.relation, TaggedOpbjectRelation::IsTaggedObject)
                });
            let resolved_filter = resolve_it_tag(filter, &refs)?;
            let (mut prelude, choices) = target_context_prelude_for_filter(&resolved_filter);
            if ctx.auto_tag_object_targets {
                let tag = ctx.next_tag("untapped");
                prelude.push(Effect::new(crate::effects::TagMatchingObjectsEffect::new(
                    resolved_filter.clone(),
                    tag.clone(),
                )));
                ctx.last_object_tag = Some(tag);
            }
            // If "those permanents" arrived without a usable antecedent, do
            // not broaden it into every matching permanent.  A single
            // non-target choice is the conservative executable fallback and
            // preserves the old surface until the missing choice loop is
            // represented explicitly.
            if unresolved_demonstrative_set {
                prelude.push(Effect::new(
                    crate::effects::UntapEffect::target(ChooseSpec::Object(resolved_filter))
                        .with_actor(tap_actor.clone()),
                ));
            } else {
                prelude.push(Effect::new(
                    crate::effects::UntapEffect::all(resolved_filter).with_actor(tap_actor.clone()),
                ));
            }
            Ok((prelude, choices))
        }
        SubjectVerbActionAst::PermanentState(PermanentStateActionAst::TapOrUntap { target }) => {
            let (spec, choices) =
                resolve_target_spec_with_choices(target, &current_reference_env(ctx))?;
            let modes = vec![
                EffectMode {
                    source_text: "Tap".to_string(),
                    effects: vec![Effect::new(
                        crate::effects::TapEffect::with_spec(spec.clone())
                            .with_actor(tap_actor.clone()),
                    )],
                },
                EffectMode {
                    source_text: "Untap".to_string(),
                    effects: vec![Effect::new(
                        crate::effects::UntapEffect::with_spec(spec.clone())
                            .with_actor(tap_actor.clone()),
                    )],
                },
            ];
            let effect =
                tag_object_target_effect(Effect::choose_one(modes), &spec, ctx, "tap_or_untap");
            Ok((vec![effect], choices))
        }
        SubjectVerbActionAst::PermanentState(PermanentStateActionAst::TapOrUntapAll {
            tap_filter,
            untap_filter,
        }) => {
            let resolved_tap = resolve_it_tag(tap_filter, &current_reference_env(ctx))?;
            let resolved_untap = resolve_it_tag(untap_filter, &current_reference_env(ctx))?;
            let (mut prelude, mut choices) = target_context_prelude_for_filter(&resolved_tap);
            let (_, untap_choices) = target_context_prelude_for_filter(&resolved_untap);
            for choice in untap_choices {
                push_choice(&mut choices, choice);
            }
            let modes = vec![
                EffectMode {
                    source_text: "Tap".to_string(),
                    effects: vec![Effect::new(
                        crate::effects::TapEffect::all(resolved_tap).with_actor(tap_actor.clone()),
                    )],
                },
                EffectMode {
                    source_text: "Untap".to_string(),
                    effects: vec![Effect::new(
                        crate::effects::UntapEffect::all(resolved_untap)
                            .with_actor(tap_actor.clone()),
                    )],
                },
            ];
            prelude.push(Effect::choose_one(modes));
            Ok((prelude, choices))
        }
        SubjectVerbActionAst::PermanentState(PermanentStateActionAst::PhaseOut {
            target,
            duration,
            source_surface,
        }) => {
            let (spec, choices) =
                resolve_target_spec_with_choices(target, &current_reference_env(ctx))?;
            let spec = match spec {
                ChooseSpec::Object(filter) if filter.set_quantifier_surface().is_some() => {
                    ChooseSpec::All(filter)
                }
                other => other,
            };
            let mut phase_out = crate::effects::PhaseOutEffect::with_spec(spec.clone());
            phase_out.duration = *duration;
            phase_out.source_surface = source_surface.clone();
            let base_effect = Effect::new(phase_out);
            let effect = tag_object_target_effect(base_effect, &spec, ctx, "phased_out");
            Ok((vec![effect], choices))
        }
        SubjectVerbActionAst::PermanentState(PermanentStateActionAst::PhaseOutAll {
            filter,
            duration,
            source_surface,
        }) => {
            let resolved_filter = resolve_it_tag(filter, &current_reference_env(ctx))?;
            let (mut prelude, choices) = target_context_prelude_for_filter(&resolved_filter);
            let mut phase_out =
                crate::effects::PhaseOutEffect::with_spec(ChooseSpec::all(resolved_filter));
            phase_out.duration = *duration;
            phase_out.source_surface = source_surface.clone();
            prelude.push(Effect::new(phase_out));
            Ok((prelude, choices))
        }
        SubjectVerbActionAst::PermanentState(PermanentStateActionAst::PhaseIn { target }) => {
            let (spec, choices) =
                resolve_target_spec_with_choices(target, &current_reference_env(ctx))?;
            let base_effect = if spec.is_target() {
                Effect::phase_in(spec.clone())
            } else {
                Effect::new(crate::effects::PhaseInEffect::with_spec(spec.clone()))
            };
            let effect = tag_object_target_effect(base_effect, &spec, ctx, "phased_in");
            Ok((vec![effect], choices))
        }
        SubjectVerbActionAst::PermanentState(PermanentStateActionAst::PhaseInAll {
            filter,
            simultaneous_phase_out,
        }) => {
            let resolved_filter = resolve_it_tag(filter, &current_reference_env(ctx))?;
            let (mut prelude, mut choices) = target_context_prelude_for_filter(&resolved_filter);
            let effect = if let Some(out) = simultaneous_phase_out {
                let out = resolve_it_tag(out, &current_reference_env(ctx))?;
                let (out_prelude, out_choices) = target_context_prelude_for_filter(&out);
                prelude.extend(out_prelude);
                choices.extend(out_choices);
                crate::effects::PhaseInEffect::exchange(resolved_filter, out)
            } else {
                crate::effects::PhaseInEffect::with_spec(ChooseSpec::all(resolved_filter))
            };
            prelude.push(Effect::new(effect));
            Ok((prelude, choices))
        }
        SubjectVerbActionAst::PermanentState(PermanentStateActionAst::Transform { target }) => {
            compile_tagged_effect_for_target(target, ctx, "transformed", Effect::transform)
        }
        SubjectVerbActionAst::PermanentState(PermanentStateActionAst::Convert { target }) => {
            compile_tagged_effect_for_target(target, ctx, "converted", Effect::convert)
        }
        // "target opponent destroys four lands they control" (Burning of
        // Xinye): the named player chooses which of their objects are
        // destroyed (CR 701.8a), and "they" is that player.
        SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::Destroy {
            target: TargetAst::WithCount(inner, count),
            no_regeneration: false,
            ..
        }) if !matches!(player, PlayerAst::Implicit | PlayerAst::You)
            && matches!(
                inner.as_ref(),
                TargetAst::Object(filter, ..)
                    if filter.controller == Some(PlayerFilter::IteratedPlayer)
            ) =>
        {
            let TargetAst::Object(filter, ..) = inner.as_ref() else {
                unreachable!("checked by the guard");
            };
            let subject = resolve_subject_verb_subject(role, player, ctx, true, true, true)?;
            let chooser = subject.into_player_filter();
            let choices = subject.into_choices();
            let mut filter = resolve_it_tag(filter, &current_reference_env(ctx))?;
            filter.controller = Some(chooser.clone());
            let tag = ctx.next_tag("destroyed");
            let choose = Effect::new(
                crate::effects::ChooseObjectsEffect::new(
                    filter,
                    count.clone(),
                    chooser,
                    tag.clone(),
                )
                .in_zone(Zone::Battlefield),
            );
            let destroy = Effect::new(crate::effects::DestroyEffect::with_spec(
                ChooseSpec::Tagged(tag.as_str().into()),
            ));
            ctx.last_object_tag = Some(tag);
            Ok((vec![choose, destroy], choices))
        }
        SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::Destroy {
            target,
            no_regeneration,
            creature_destroyed_this_way_surface,
            definite_noun_rider_surface,
            coordinated_rider_surface,
        }) => compile_tagged_effect_for_target(target, ctx, "destroyed", |spec| {
            if *no_regeneration {
                Effect::new(
                    crate::effects::DestroyNoRegenerationEffect::with_spec(spec)
                        .with_creature_destroyed_this_way_surface(
                            *creature_destroyed_this_way_surface,
                        )
                        .with_definite_noun_rider_surface(*definite_noun_rider_surface)
                        .with_coordinated_rider_surface(*coordinated_rider_surface),
                )
            } else {
                Effect::new(crate::effects::DestroyEffect::with_spec(spec))
            }
        }),
        SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::DestroyAll {
            filter,
            no_regeneration,
            creature_destroyed_this_way_surface,
        }) => {
            let resolved_filter = resolve_it_tag(filter, &current_reference_env(ctx))?;
            let (mut prelude, choices) = target_context_prelude_for_filter(&resolved_filter);
            let mut effect = if *no_regeneration {
                Effect::new(
                    crate::effects::DestroyNoRegenerationEffect::all(resolved_filter)
                        .with_creature_destroyed_this_way_surface(
                            *creature_destroyed_this_way_surface,
                        ),
                )
            } else {
                Effect::destroy_all(resolved_filter)
            };
            if ctx.auto_tag_object_targets {
                let tag = ctx.next_tag("destroyed");
                effect = effect.tag(tag.clone());
                ctx.last_object_tag = Some(tag);
            }
            prelude.push(effect);
            Ok((prelude, choices))
        }
        SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::DestroyAllOfChosenColor {
            filter,
            no_regeneration,
            creature_destroyed_this_way_surface,
        }) => {
            let resolved_filter = resolve_it_tag(filter, &current_reference_env(ctx))?;
            let (mut prelude, choices) = target_context_prelude_for_filter(&resolved_filter);
            let mut modes = Vec::new();
            let colors = [
                crate::color::Color::White,
                crate::color::Color::Blue,
                crate::color::Color::Black,
                crate::color::Color::Red,
                crate::color::Color::Green,
            ];
            let auto_tag = if ctx.auto_tag_object_targets {
                let tag = ctx.next_tag("destroyed");
                ctx.last_object_tag = Some(tag.clone());
                Some(tag)
            } else {
                None
            };
            for color in colors {
                let chosen = ColorSet::from(color);
                let mut filter = resolved_filter.clone();
                filter.colors = Some(
                    filter
                        .colors
                        .map_or(chosen, |existing| existing.intersection(chosen)),
                );
                let description = if *no_regeneration {
                    format!(
                        "Destroy all {}. They can't be regenerated.",
                        filter.description()
                    )
                } else {
                    format!("Destroy all {}.", filter.description())
                };
                let mut effect = if *no_regeneration {
                    Effect::new(
                        crate::effects::DestroyNoRegenerationEffect::all(filter)
                            .with_creature_destroyed_this_way_surface(
                                *creature_destroyed_this_way_surface,
                            ),
                    )
                } else {
                    Effect::destroy_all(filter)
                };
                if let Some(tag) = &auto_tag {
                    effect = effect.tag(tag.clone());
                }
                modes.push(EffectMode {
                    source_text: description,
                    effects: vec![effect],
                });
            }
            prelude.push(Effect::choose_one(modes));
            Ok((prelude, choices))
        }
        SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::DestroyAllAttachedTo {
            filter,
            target,
        }) => {
            let (target_spec, choices) =
                resolve_target_spec_with_choices(target, &current_reference_env(ctx))?;
            let mut prelude = Vec::new();
            let mut choices = choices;
            let mut resolved_filter = resolve_it_tag(filter, &current_reference_env(ctx))?;
            if let Some(player_filter) = match target_spec.base() {
                ChooseSpec::Player(player_filter) => Some(player_filter.clone()),
                ChooseSpec::SourceController => Some(PlayerFilter::You),
                _ => None,
            } {
                resolved_filter.attached_to_player = Some(player_filter);
                ctx.last_object_tag = None;
            } else {
                let target_tag = if let Some(tag) = attachment_reference_tag(&target_spec) {
                    tag.clone()
                } else {
                    if !choose_spec_targets_object(&target_spec) || !target_spec.is_target() {
                        return Err(CardTextError::ParseError(
                            "destroy-attached target must be an object, player, or tagged object"
                                .to_string(),
                        ));
                    }
                    let tag = ctx.next_tag("attachment_target");
                    prelude.push(
                        Effect::new(crate::effects::TargetOnlyEffect::new(target_spec.clone()))
                            .tag(tag.clone()),
                    );
                    tag
                };
                ctx.last_object_tag = Some(target_tag.clone());

                resolved_filter
                    .tagged_constraints
                    .push(TaggedObjectConstraint {
                        tag: target_tag,
                        relation: TaggedOpbjectRelation::AttachedToTaggedObject,
                    });
            }

            let (mut filter_prelude, filter_choices) =
                target_context_prelude_for_filter(&resolved_filter);
            for choice in filter_choices {
                push_choice(&mut choices, choice);
            }

            let mut effect = Effect::destroy_all(resolved_filter);
            if ctx.auto_tag_object_targets {
                let tag = ctx.next_tag("destroyed");
                effect = effect.tag(tag.clone());
                ctx.last_object_tag = Some(tag);
            }
            prelude.append(&mut filter_prelude);
            prelude.push(effect);
            Ok((prelude, choices))
        }
        SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::ExileAllAttachedTo {
            filter,
            target,
            face_down,
        }) => {
            let (target_spec, choices) =
                resolve_target_spec_with_choices(target, &current_reference_env(ctx))?;
            let mut prelude = Vec::new();
            let mut choices = choices;
            let mut resolved_filter = resolve_it_tag(filter, &current_reference_env(ctx))?;
            let target_tag = if let Some(tag) = attachment_reference_tag(&target_spec) {
                tag.clone()
            } else {
                if !choose_spec_targets_object(&target_spec) || !target_spec.is_target() {
                    return Err(CardTextError::ParseError(
                        "exile-attached target must be a target object or tagged object"
                            .to_string(),
                    ));
                }
                let tag = ctx.next_tag("attachment_target");
                prelude.push(
                    Effect::new(crate::effects::TargetOnlyEffect::new(target_spec.clone()))
                        .tag(tag.clone()),
                );
                tag
            };
            ctx.last_object_tag = Some(target_tag.clone());

            resolved_filter
                .tagged_constraints
                .push(TaggedObjectConstraint {
                    tag: target_tag.clone(),
                    relation: TaggedOpbjectRelation::AttachedToTaggedObject,
                });

            let (mut filter_prelude, filter_choices) =
                target_context_prelude_for_filter(&resolved_filter);
            for choice in filter_choices {
                push_choice(&mut choices, choice);
            }
            prelude.append(&mut filter_prelude);
            prelude.push(Effect::new(
                crate::effects::ExileEffect::all(resolved_filter).with_face_down(*face_down),
            ));

            let tagged_target = ChooseSpec::Tagged(target_tag);
            // Export the host under the identity reserved by reference
            // analysis. Its last-known counters are needed after exile, and
            // later singular references must not select an attached Aura.
            let mut target_exile = Effect::new(
                crate::effects::ExileEffect::with_spec(tagged_target).with_face_down(*face_down),
            );
            if let Some(tag) = ctx.take_reserved_object_result_tag("affected")
                .or_else(|| ctx.auto_tag_object_targets.then(|| ctx.next_tag("affected")))
            {
                target_exile = target_exile.tag(tag.clone());
                ctx.last_object_tag = Some(tag);
            }
            prelude.push(target_exile);
            Ok((prelude, choices))
        }
        SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::Exile {
            target,
            face_down,
            source_controller_may_look,
            shuffle_face_down_pile,
            source_top_only,
            source_bottom_only,
            target_plural_surface,
        }) => {
            if *shuffle_face_down_pile {
                let (spec, choices) = resolve_target_spec_with_choices(target, &current_reference_env(ctx))?;
                let mut exile = crate::effects::ExileEffect::with_spec(spec).with_face_down(true);
                exile.shuffle_face_down_pile = true;
                return Ok(Some((vec![Effect::new(exile)], choices)));
            }
            if *source_controller_may_look {
                let (spec, choices) =
                    resolve_target_spec_with_choices(target, &current_reference_env(ctx))?;
                return Ok(Some((
                    vec![Effect::new(
                        crate::effects::ExileEffect::with_spec(spec)
                            .with_face_down(*face_down)
                            .with_source_controller_look(),
                    )],
                    choices,
                )));
            }
            if *source_top_only || *source_bottom_only {
                let (spec, choices) =
                    resolve_target_spec_with_choices(target, &current_reference_env(ctx))?;
                let collection_is_plural = !spec.count().is_single();
                let (choose, chosen_spec) = lower_source_edge_choice(
                    &spec,
                    player,
                    ctx,
                    if *source_bottom_only { "chosen_bottom" } else { "chosen_top" },
                    *source_bottom_only,
                )?;
                let chosen_tag = match chosen_spec.base() {
                    ChooseSpec::Tagged(tag) => tag.clone(),
                    _ => unreachable!("ordered source choice always lowers to a tagged object"),
                };
                ctx.last_exiled_collection_tag = Some(chosen_tag.clone());
                ctx.last_exiled_collection_is_plural = collection_is_plural;
                let mut exile =
                    crate::effects::ExileEffect::with_spec(chosen_spec).with_face_down(*face_down);
                // The choosing subject ("that player exiles ...") performs
                // the exile and is recorded as the card's exiler.
                if let Some(chooser) = choose
                    .downcast_ref::<crate::effects::ChooseObjectsEffect>()
                    .map(|choice| choice.chooser.clone())
                    .filter(|chooser| !matches!(chooser, PlayerFilter::You | PlayerFilter::EffectController))
                {
                    exile = exile.with_actor(chooser);
                }
                let exile = Effect::new(exile);
                return Ok(Some((vec![choose, exile], choices)));
            }
            if let Some(compiled) = lower_hand_exile_target(target, *face_down, ctx)? {
                return Ok(Some(compiled));
            }
            if let Some(compiled) = lower_counted_non_target_exile_target(target, *face_down, ctx)?
            {
                return Ok(Some(compiled));
            }
            if let Some(compiled) = lower_single_non_target_exile_target(target, *face_down, ctx)? {
                return Ok(Some(compiled));
            }
            if let Some(compiled) =
                lower_actor_chosen_exile_target(target, *face_down, role, player, ctx)?
            {
                return Ok(Some(compiled));
            }
            let (spec, choices) =
                resolve_target_spec_with_choices(target, &current_reference_env(ctx))?;
            // Exile retains affected-object LKI for "creatures exiled this way"
            // and other linked follow-ups. A generic move's explicit result
            // instead describes the new zone object. Keep that path only for
            // actor/plural presentation fields that ExileEffect cannot carry.
            let has_explicit_actor = !matches!(
                player,
                PlayerAst::Implicit | PlayerAst::Target | PlayerAst::TargetOpponent
            );
            let mut effect = if spec.count().is_single()
                && !*face_down
                && *target_plural_surface
            {
                let mut move_effect =
                    crate::effects::MoveToZoneEffect::new(spec.clone(), Zone::Exile, true);
                if !matches!(
                    player,
                    PlayerAst::Implicit | PlayerAst::Target | PlayerAst::TargetOpponent
                ) {
                    move_effect = move_effect.with_actor_surface(resolve_non_target_player_filter(
                        player,
                        &current_reference_env(ctx),
                    )?);
                }
                if *target_plural_surface {
                    move_effect = move_effect.with_target_plural_surface();
                }
                Effect::new(move_effect)
            } else {
                let mut exile=crate::effects::ExileEffect::with_spec(spec.clone()).with_face_down(*face_down);
                if has_explicit_actor {
                    exile=exile.with_actor(resolve_non_target_player_filter(player,&current_reference_env(ctx))?);
                }
                Effect::new(exile)
            };
            if ctx.auto_tag_object_targets {
                if let ChooseSpec::Tagged(tag) = spec.base()
                    && is_sentence_helper_exiled_collection_tag(tag)
                {
                    effect = effect.tag(tag.clone());
                    ctx.last_object_tag = Some(tag.clone());
                } else if spec.is_target() {
                    let tag = reserved_or_next_object_tag(ctx, "exiled");
                    effect = effect.tag(tag.clone());
                    ctx.last_object_tag = Some(tag);
                } else if choose_spec_targets_object(&spec)
                    || matches!(spec.base(), ChooseSpec::Source)
                {
                    // MoveToZone/Exile populate the source-exiled link without
                    // needing a second runtime tag wrapper.
                    ctx.last_object_tag =
                        Some((crate::tag::CompilerReferenceTag::SourceExiled.bind()).into());
                }
            }
            Ok((vec![effect], choices))
        }
        SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::ExileAll { filter, face_down }) => {
            let mut resolved_filter = resolve_it_tag(filter, &current_reference_env(ctx))?;
            // "Target opponent exiles ... their graveyard": the pronoun names
            // the announced actor, not a loop variable.
            let mut subject_choices = Vec::new();
            if matches!(
                player,
                PlayerAst::That | PlayerAst::Target | PlayerAst::TargetOpponent
            ) && object_filter_mentions_iterated_player(&resolved_filter)
            {
                let subject = resolve_subject_verb_subject(role, player, ctx, true, true, false)?;
                let actor = subject.clone_player_filter();
                bind_relative_iterated_player_filters_to_chooser(&mut resolved_filter, &actor);
                subject_choices = subject.into_choices();
            }
            let (mut prelude, mut choices) = target_context_prelude_for_filter(&resolved_filter);
            for choice in subject_choices {
                push_choice(&mut choices, choice);
            }
            if let Some(player_filter) = player_filter_from_object_filter(&resolved_filter) {
                ctx.last_player_filter = Some(player_filter);
            }
            let keep_last_object_tag =
                resolved_filter.tagged_constraints.iter().any(|constraint| {
                    matches!(
                        constraint.relation,
                        crate::filter::TaggedOpbjectRelation::SameNameAsTagged
                    )
                });
            let mut effect = Effect::new(
                crate::effects::ExileEffect::all(resolved_filter).with_face_down(*face_down),
            );
            if ctx.auto_tag_object_targets {
                if keep_last_object_tag {
                    if let Some(tag) = ctx.last_object_tag.clone() {
                        effect = effect.tag(tag);
                    }
                } else {
                    let tag = reserved_or_next_object_tag(ctx, "exiled");
                    effect = effect.tag(tag.clone());
                    ctx.last_exiled_collection_tag = Some(tag.clone());
                    ctx.last_exiled_collection_is_plural = true;
                    ctx.last_object_tag = Some(tag);
                }
            }
            prelude.push(effect);
            Ok((prelude, choices))
        }
        SubjectVerbActionAst::RevealLook(RevealLookActionAst::LookAtHand { target }) => {
            let refs = current_reference_env(ctx);
            let (spec, choices) = resolve_target_spec_with_choices(target, &refs)?;
            let effect = tag_object_target_effect(
                Effect::new(crate::effects::LookAtHandEffect::new(spec.clone())),
                &spec,
                ctx,
                "targeted",
            );
            match spec.unhinted() {
                ChooseSpec::Player(filter) | ChooseSpec::PlayerOrPlaneswalker(filter) => {
                    ctx.last_player_filter = Some(filter.clone());
                }
                ChooseSpec::Target(inner) => match inner.unhinted() {
                    ChooseSpec::Player(filter) | ChooseSpec::PlayerOrPlaneswalker(filter) => {
                        ctx.last_player_filter =
                            Some(PlayerFilter::Target(Box::new(filter.clone())));
                    }
                    _ => {}
                },
                _ => {}
            }
            crate::reference_helpers::remember_looked_at_hand(&mut ctx.snapshot_bindings);
            Ok((vec![effect], choices))
        }
        SubjectVerbActionAst::Stack(StackActionAst::Counter { target, exile_permission }) => {
            let (spec, choices) =
                resolve_target_spec_with_choices(target, &current_reference_env(ctx))?;
            let spec = if choices.is_empty() {
                match spec {
                    ChooseSpec::Object(filter) => ChooseSpec::All(filter),
                    other => other,
                }
            } else {
                spec
            };
            if let Some(permission) = exile_permission {
                if !matches!(subject_verb.subject.player, PlayerAst::You | PlayerAst::Implicit) {
                    return Err(CardTextError::ParseError(
                        "counter exile permission recipient must be the resolving controller".into(),
                    ));
                }
                // The runtime counter owns both destination rewriting and the
                // priced permission from its successful, committed receipt.
                // A pre-move target tag cannot represent that exile object.
                ctx.last_object_tag = None;
                ctx.last_player_filter = None;
                Ok((
                    vec![Effect::new(
                        ironsmith_core::CounterEffect::new(spec)
                            .with_exile_permission(permission.clone()),
                    )],
                    choices,
                ))
            } else {
                let effect =
                    tag_object_target_effect(Effect::counter(spec.clone()), &spec, ctx, "countered");
                if let Some(tag) = ctx.last_object_tag.clone() {
                    ctx.last_player_filter = Some(PlayerFilter::ControllerOf(ObjectRef::tagged(tag)));
                }
                Ok((vec![effect], choices))
            }
        }
        SubjectVerbActionAst::Stack(StackActionAst::CounterUnlessPays {
            target,
            cost,
            payer_that_player_surface,
            countered_that_spell_surface,
        }) => {
            let cost =
                crate::lowering::cost_materialization::materialize_compiler_core_total_cost(cost)?;
            let cost = resolve_total_cost_it_tags(&cost, &current_reference_env(ctx))?;
            let compiled = compile_tagged_effect_for_target(target, ctx, "countered", |spec| {
                if !*payer_that_player_surface {
                    return Effect::counter_unless_pays_total_cost(spec, cost.clone());
                }
                // "unless that player pays": the same spell controller, named
                // through the player the trigger introduced.
                let reference = match spec.base() {
                    ChooseSpec::SpecificObject(id) => ObjectRef::Specific(*id),
                    ChooseSpec::Tagged(tag) => ObjectRef::Tagged(tag.clone()),
                    _ => ObjectRef::Target,
                };
                let counter = crate::effects::CounterEffect::new(spec);
                let counter = if *countered_that_spell_surface {
                    counter.with_that_spell_surface()
                } else {
                    counter
                };
                Effect::unless_pays_total_cost(
                    vec![Effect::new(counter)],
                    PlayerFilter::AliasedControllerOf(reference),
                    cost.clone(),
                )
            })?;
            if let Some(tag) = ctx.last_object_tag.clone() {
                ctx.last_player_filter = Some(PlayerFilter::ControllerOf(ObjectRef::tagged(tag)));
            }
            Ok(compiled)
        }
        SubjectVerbActionAst::Counters(CounterActionAst::PutCounterChoice {
            counter_types,
            count,
            mode_texts,
            target,
            target_count,
        }) => {
            use crate::effect::EffectMode;

            let (base_spec, _) =
                resolve_target_spec_with_choices(target, &current_reference_env(ctx))?;
            let resolved_count = resolve_value_it_tag(count, &current_reference_env(ctx))?;
            let mut spec = base_spec;
            if let Some(target_count) = target_count {
                spec = with_target_count_preserving_value(spec, *target_count);
            }

            let modes = counter_types
                .iter()
                .enumerate()
                .map(|(idx, counter_type)| EffectMode {
                    source_text: mode_texts
                        .get(idx)
                        .cloned()
                        .unwrap_or_else(|| format!("Put a {} counter", counter_type.description())),
                    effects: vec![Effect::put_counters(
                        *counter_type,
                        resolved_count.clone(),
                        spec.clone(),
                    )],
                })
                .collect();

            let effect = tag_object_target_effect(
                Effect::new(
                    crate::effects::ChooseModeEffect::choose_one(modes)
                        .with_chooser(PlayerFilter::You),
                ),
                &spec,
                ctx,
                "counters",
            );
            let choices = if spec.is_target() {
                vec![spec.clone()]
            } else {
                Vec::new()
            };
            Ok((vec![effect], choices))
        }
        SubjectVerbActionAst::Counters(CounterActionAst::PutCountersAll {
            counter_type,
            count,
            filter,
        }) => {
            // "Target player puts a +1/+1 counter on each creature they
            // control" (Shadrix Silverquill): the targeted actor is announced
            // and "they" names that player.
            let target_actor = if matches!(player, PlayerAst::Target | PlayerAst::TargetOpponent) {
                Some(resolve_subject_verb_subject(role, player, ctx, true, true, true)?)
            } else {
                None
            };
            let resolved_filter = match &target_actor {
                Some(actor) => actor.resolve_object_refs_and_bind_player_refs_in_filter(filter, ctx)?,
                None => resolve_it_tag(filter, &current_reference_env(ctx))?,
            };
            // "put a number of +1/+1 counters on each other creature you
            // control equal to that creature's toughness": with no outer
            // object antecedent, the pronoun in the amount names the object
            // this per-object fanout is currently visiting.
            let outer_env = current_reference_env(ctx);
            let count_env = if outer_env.known_last_object_tag().is_none()
                && crate::tag_support::value_references_tag(
                    count,
                    crate::tag::CompilerReferenceTag::It.as_str(),
                ) {
                let mut env = outer_env.clone();
                env.last_object_tag = crate::model::reference_state::RefState::Known(
                    crate::tag::CompilerReferenceTag::It.bind().into(),
                );
                env.iterated_object = true;
                env
            } else {
                outer_env
            };
            let resolved_count = resolve_value_it_tag(count, &count_env)?;
            let effect = Effect::for_each(
                resolved_filter.clone(),
                vec![Effect::put_counters(
                    *counter_type,
                    resolved_count,
                    ChooseSpec::Iterated,
                )],
            );
            if ctx.auto_tag_object_targets {
                let tag = ctx.next_tag("counters");
                // "Those creatures" names the whole instructed set, even
                // if some members cannot receive counters. Explicit action
                // counts continue to read the counter placement receipts.
                let mut effects = target_actor.as_ref().map(|actor| actor.target_prelude()).unwrap_or_default();
                effects.push(Effect::new(crate::effects::TagMatchingObjectsEffect::new(
                    resolved_filter, tag.clone(),
                )));
                effects.push(effect);
                ctx.last_object_tag = Some(tag);
                return Ok(Some((effects, target_actor.map(|actor| actor.into_choices()).unwrap_or_default())));
            }
            match target_actor {
                Some(actor) => {
                    let mut effects = actor.target_prelude();
                    effects.push(effect);
                    Ok((effects, actor.into_choices()))
                }
                None => Ok((vec![effect], Vec::new())),
            }
        }
        SubjectVerbActionAst::Counters(CounterActionAst::RemoveUpToAnyCounters {
            amount,
            target,
            counter_type,
            up_to,
            distributed_across_all,
            all_of_them,
        }) => {
            if *all_of_them {
                return Err(CardTextError::ParseError(
                    "unable to resolve 'all of them' counter reference".to_string(),
                ));
            }
            let resolved_amount = resolve_value_it_tag(amount, &current_reference_env(ctx))?;
            let id = ctx.next_effect_id();
            ctx.last_effect_id = Some(id);
            let (mut spec, choices) =
                resolve_target_spec_with_choices(target, &current_reference_env(ctx))?;
            if *distributed_across_all {
                spec = match spec.unhinted() {
                    ChooseSpec::Object(filter) | ChooseSpec::All(filter) => {
                        ChooseSpec::All(filter.clone())
                    }
                    _ => {
                        return Err(CardTextError::ParseError(
                            "counter distribution requires an object filter".to_string(),
                        ));
                    }
                };
            }
            let resolved_amount = match (&resolved_amount, counter_type) {
                // "remove all research counters from you": a player holder's
                // count is that player's counters (CR 122.1), not an object's.
                (Value::CountersOn(counter_source, amount_counter_type), Some(counter_type))
                    if matches!(counter_source.as_ref(), ChooseSpec::Source)
                        && amount_counter_type == &Some(*counter_type)
                        && matches!(spec.unhinted(), ChooseSpec::SourceController | ChooseSpec::Player(_)) =>
                {
                    let player = match spec.unhinted() {
                        ChooseSpec::Player(player) => player.clone(),
                        _ => PlayerFilter::You,
                    };
                    Value::PlayerCounters(player, *counter_type)
                }
                (Value::CountersOn(counter_source, amount_counter_type), Some(counter_type))
                    if matches!(counter_source.as_ref(), ChooseSpec::Source)
                        && amount_counter_type == &Some(*counter_type) =>
                {
                    Value::CountersOn(Box::new(spec.clone()), Some(*counter_type))
                }
                (Value::CountersOn(counter_source, None), None)
                    if matches!(counter_source.as_ref(), ChooseSpec::Source) =>
                {
                    Value::CountersOn(Box::new(spec.clone()), None)
                }
                _ => resolved_amount,
            };
            // "remove three quest counters from among permanents you control"
            // (Overseer of Vault 76): N counters in total, distributed among
            // the matching permanents, not N from each (or from the first).
            let among_total = match (
                *distributed_across_all,
                resolved_amount.unhinted(),
                spec.unhinted(),
            ) {
                (true, Value::Fixed(total), ChooseSpec::All(filter)) if *total >= 0 => {
                    Some((*total as u32, filter.clone()))
                }
                _ => None,
            };
            let effect = if let Some((total, filter)) = among_total {
                if *up_to {
                    Effect::remove_dynamic_counters_among(0, total, filter, *counter_type, false)
                } else {
                    Effect::remove_any_counters_among(total, filter, *counter_type)
                }
            } else if let Some(counter_type) = counter_type {
                if *up_to {
                    Effect::remove_up_to_counters(*counter_type, resolved_amount, spec.clone())
                } else {
                    Effect::remove_counters(*counter_type, resolved_amount, spec.clone())
                }
            } else if *up_to {
                Effect::remove_up_to_any_counters(resolved_amount, spec.clone())
            } else {
                Effect::remove_any_counters(resolved_amount, spec.clone())
            };
            let effect =
                tag_object_target_effect(Effect::with_id(id.0, effect), &spec, ctx, "counters");
            Ok((vec![effect], choices))
        }
        SubjectVerbActionAst::Counters(CounterActionAst::MoveAllCounters {
            from,
            to,
            remove_from_source,
        }) => {
            let (from_spec, mut choices) =
                resolve_target_spec_with_choices(from, &current_reference_env(ctx))?;
            let (to_spec, to_choices) =
                resolve_target_spec_with_choices(to, &current_reference_env(ctx))?;
            for choice in to_choices {
                push_choice(&mut choices, choice);
            }
            let effect = tag_object_target_effect(
                tag_object_target_effect(
                    Effect::new(if *remove_from_source {
                        crate::effects::MoveAllCountersEffect::new(
                            from_spec.clone(),
                            to_spec.clone(),
                        )
                    } else {
                        crate::effects::MoveAllCountersEffect::put_referenced(
                            from_spec.clone(),
                            to_spec.clone(),
                        )
                    }),
                    &from_spec,
                    ctx,
                    "from",
                ),
                &to_spec,
                ctx,
                "to",
            );
            Ok((vec![effect], choices))
        }
        SubjectVerbActionAst::Counters(CounterActionAst::MoveCounters {
            counter_type,
            count,
            from,
            to,
            from_all,
        }) => {
            let (mut from_spec, mut choices) =
                resolve_target_spec_with_choices(from, &current_reference_env(ctx))?;
            if *from_all {
                let TargetAst::Object(filter, None, _) = from else {
                    return Err(CardTextError::ParseError("all counter donors require a complete object filter".into()));
                };
                from_spec = ChooseSpec::All(resolve_it_tag(filter, &current_reference_env(ctx))?);
            }
            let (to_spec, to_choices) =
                resolve_target_spec_with_choices(to, &current_reference_env(ctx))?;
            for choice in to_choices {
                push_choice(&mut choices, choice);
            }
            let effect = tag_object_target_effect(
                tag_object_target_effect(
                    Effect::new(match count {
                        ironsmith_core::effect::CounterMoveAmount::Exact(value) => {
                            crate::effects::MoveCountersEffect::new(
                                *counter_type,
                                resolve_value_it_tag(value, &current_reference_env(ctx))?,
                                from_spec.clone(),
                                to_spec.clone(),
                            )
                        }
                        ironsmith_core::effect::CounterMoveAmount::All => {
                            crate::effects::MoveCountersEffect::all(*counter_type, from_spec.clone(), to_spec.clone())
                        }
                        ironsmith_core::effect::CounterMoveAmount::AnyNumber => {
                            crate::effects::MoveCountersEffect::any_number(
                                *counter_type,
                                from_spec.clone(),
                                to_spec.clone(),
                            )
                        }
                        ironsmith_core::effect::CounterMoveAmount::AnyNumberOfAnyKind
                        | ironsmith_core::effect::CounterMoveAmount::OneOrMoreOfAnyKind
                        | ironsmith_core::effect::CounterMoveAmount::OneOfEachKindAbsentFromRecipient => {
                            crate::effects::MoveCountersEffect {
                                counter_type: *counter_type,
                                count: count.clone(),
                                from: from_spec.clone(),
                                to: to_spec.clone(),
                            }
                        }
                    }),
                    &from_spec,
                    ctx,
                    "from",
                ),
                &to_spec,
                ctx,
                "to",
            );
            Ok((vec![effect], choices))
        }
        SubjectVerbActionAst::Counters(CounterActionAst::MoveOneCounter { from, to }) => {
            let (from_spec, mut choices) =
                resolve_target_spec_with_choices(from, &current_reference_env(ctx))?;
            let (to_spec, to_choices) =
                resolve_target_spec_with_choices(to, &current_reference_env(ctx))?;
            for choice in to_choices {
                push_choice(&mut choices, choice);
            }
            let effect = tag_object_target_effect(
                tag_object_target_effect(
                    Effect::move_one_counter(from_spec.clone(), to_spec.clone()),
                    &from_spec,
                    ctx,
                    "from",
                ),
                &to_spec,
                ctx,
                "to",
            );
            Ok((vec![effect], choices))
        }
        SubjectVerbActionAst::Counters(CounterActionAst::ForEachCounterKindPutOrRemove {
            target,
            counter_source,
            all_kinds,
            fixed_counter_type,
            optional_action,
            alternative_put_counter,
            put_only,
            choose_target_per_kind,
        }) => {
            let (mut spec, mut choices) =
                resolve_target_spec_with_choices(target, &current_reference_env(ctx))?;
            let counter_source_spec = if let Some(counter_source) = counter_source {
                let (source_spec, source_choices) =
                    if let TargetAst::Object(filter, explicit_target_span, _) = counter_source
                        && explicit_target_span.is_none()
                    {
                        (
                            ChooseSpec::All(resolve_it_tag(filter, &current_reference_env(ctx))?),
                            Vec::new(),
                        )
                    } else {
                        resolve_target_spec_with_choices(
                            counter_source,
                            &current_reference_env(ctx),
                        )?
                    };
                for choice in source_choices {
                    push_choice(&mut choices, choice);
                }
                Some(source_spec)
            } else {
                None
            };
            if fixed_counter_type.is_some()
                && let TargetAst::Object(filter, explicit_target_span, _) = target
                && explicit_target_span.is_none()
            {
                spec = ChooseSpec::All(resolve_it_tag(filter, &current_reference_env(ctx))?);
            }
            let mut effect = if *put_only
                && *choose_target_per_kind
                && let Some(counter_source_spec) = counter_source_spec.as_ref()
            {
                crate::effects::ForEachCounterKindPutOrRemoveEffect::put_each_kind_from(
                    counter_source_spec.clone(),
                    spec,
                )
            } else if let Some(counter_type) = fixed_counter_type {
                crate::effects::ForEachCounterKindPutOrRemoveEffect::fixed_counter_type(
                    spec,
                    *counter_type,
                    *optional_action,
                )
            } else if *all_kinds {
                crate::effects::ForEachCounterKindPutOrRemoveEffect::new(spec)
            } else {
                crate::effects::ForEachCounterKindPutOrRemoveEffect::one_kind(spec)
            };
            effect.counter_source = counter_source_spec;
            effect.all_kinds = *all_kinds;
            effect.fixed_counter_type = *fixed_counter_type;
            effect.optional_action = *optional_action;
            effect.alternative_put_counter = *alternative_put_counter;
            effect.put_only = *put_only;
            effect.choose_target_per_kind = *choose_target_per_kind;
            Ok((vec![Effect::new(effect)], choices))
        }
        SubjectVerbActionAst::Counters(CounterActionAst::NextAdaptIgnoresCounters { target }) => {
            let (spec, choices) =
                resolve_target_spec_with_choices(target, &current_reference_env(ctx))?;
            Ok((vec![Effect::next_adapt_ignores_counters(spec)], choices))
        }
        SubjectVerbActionAst::Counters(CounterActionAst::PutCounterOfKindChosenFrom {
            kind_source,
            target,
            each,
            exclude_kind_object,
            only_if_absent,
        }) => {
            let (recipients, choices) = match (target, each) {
                (Some(target), _) => {
                    resolve_target_spec_with_choices(target, &current_reference_env(ctx))?
                }
                (None, Some(filter)) => (ChooseSpec::All(filter.clone()), Vec::new()),
                (None, None) => {
                    return Err(CardTextError::ParseError(
                        "chosen counter kind has no recipients".to_string(),
                    ));
                }
            };
            Ok((
                vec![Effect::new(
                    crate::effects::PutCounterOfKindChosenFromEffect::new(
                        kind_source.clone(),
                        recipients,
                    )
                    .excluding_kind_object(*exclude_kind_object)
                    .only_if_absent(*only_if_absent),
                )],
                choices,
            ))
        }
        SubjectVerbActionAst::Counters(CounterActionAst::PutCounterOfChosenKind { target }) => {
            let (spec, choices) =
                resolve_target_spec_with_choices(target, &current_reference_env(ctx))?;
            Ok((
                vec![Effect::new(
                    crate::effects::PutCounterOfChosenKindEffect::new(spec),
                )],
                choices,
            ))
        }
        SubjectVerbActionAst::Counters(CounterActionAst::PutCounterOfRandomKind {
            player_choice,
            kinds,
            target,
            only_absent_kinds,
        }) => {
            let (spec, mut choices) =
                resolve_target_spec_with_choices(target, &current_reference_env(ctx))?;
            let mut effect = crate::effects::PutCounterOfRandomKindEffect::new(
                kinds.clone(), spec, *only_absent_kinds).with_player_choice(*player_choice);
            if *player_choice && !matches!(player, PlayerAst::Implicit) {
                let actor = resolve_subject_verb_subject(role, player, ctx, true, true, false)?;
                effect = effect.with_chooser(actor.clone_player_filter());
                for choice in actor.into_choices() { push_choice(&mut choices, choice); }
            }
            Ok((vec![Effect::new(effect)], choices))
        }
        SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::ReturnAllToHand {
            filter,
            destination_player_surface,
            exiled_with_source_surface,
        }) => {
            let resolved_filter = resolve_it_tag(filter, &current_reference_env(ctx))?;
            let destination_player_surface = destination_player_surface
                .map(|player| resolve_non_target_player_filter(player, &current_reference_env(ctx)))
                .transpose()?;
            let mut effect = crate::effects::ReturnToHandEffect::all(resolved_filter);
            if let Some(player) = destination_player_surface {
                effect = effect.with_destination_player_surface(player);
            }
            if let Some(surface) = exiled_with_source_surface {
                effect = effect.with_exiled_with_source_surface(surface.clone());
            }
            Ok((vec![Effect::new(effect)], Vec::new()))
        }
        SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::ReturnAllToHandOfChosenColor {
            filter,
        }) => {
            let resolved_filter = resolve_it_tag(filter, &current_reference_env(ctx))?;
            let (mut prelude, choices) = target_context_prelude_for_filter(&resolved_filter);
            let mut modes = Vec::new();
            let colors = [
                crate::color::Color::White,
                crate::color::Color::Blue,
                crate::color::Color::Black,
                crate::color::Color::Red,
                crate::color::Color::Green,
            ];
            for color in colors {
                let chosen = ColorSet::from(color);
                let mut filter = resolved_filter.clone();
                filter.colors = Some(
                    filter
                        .colors
                        .map_or(chosen, |existing| existing.intersection(chosen)),
                );
                let description = format!(
                    "Return all {} to their owners' hands.",
                    filter.description()
                );
                modes.push(EffectMode {
                    source_text: description,
                    effects: vec![Effect::return_all_to_hand(filter)],
                });
            }
            prelude.push(Effect::choose_one(modes));
            Ok((prelude, choices))
        }
        SubjectVerbActionAst::Library(LibraryActionAst::MoveToLibraryNthFromTop {
            target,
            position,
        }) => {
            let (spec, choices) =
                resolve_target_spec_with_choices(target, &current_reference_env(ctx))?;
            let mut effect = Effect::new(crate::effects::MoveToLibraryNthFromTopEffect::new(
                spec.clone(),
                position.clone(),
            ));
            if choose_spec_targets_object(&spec) && ctx.auto_tag_object_targets {
                let tag = ctx.next_tag("moved");
                ctx.last_object_tag = Some(tag.clone());
                effect = effect.tag(tag);
            }
            Ok((vec![effect], choices))
        }
        SubjectVerbActionAst::Counters(CounterActionAst::DoubleCountersOnEach {
            counter_type,
            filter,
        }) => {
            let resolved_filter = resolve_it_tag(filter, &current_reference_env(ctx))?;
            let effect = Effect::double_counters(*counter_type, ChooseSpec::All(resolved_filter));
            Ok((vec![effect], Vec::new()))
        }
        SubjectVerbActionAst::Counters(CounterActionAst::DoubleCountersOnTarget {
            counter_type,
            target,
        }) => {
            let (spec, choices) =
                resolve_target_spec_with_choices(target, &current_reference_env(ctx))?;
            let effect = Effect::double_counters(*counter_type, spec);
            Ok((vec![effect], choices))
        }
        SubjectVerbActionAst::Counters(CounterActionAst::RemoveCountersAll {
            amount,
            filter,
            counter_type,
            up_to,
        }) => {
            let resolved_filter = resolve_it_tag(filter, &current_reference_env(ctx))?;
            let resolved_amount = resolve_value_it_tag(amount, &current_reference_env(ctx))?;
            let iterated = ChooseSpec::Iterated;
            let inner = if let Some(counter_type) = counter_type {
                if *up_to {
                    Effect::remove_up_to_counters(*counter_type, resolved_amount, iterated.clone())
                } else {
                    Effect::remove_counters(*counter_type, resolved_amount, iterated.clone())
                }
            } else if *up_to {
                Effect::remove_up_to_any_counters(resolved_amount, iterated.clone())
            } else {
                // "Remove all counters from all permanents" (Aether Snap):
                // every counter is removed; the holder doesn't choose fewer.
                Effect::remove_any_counters(resolved_amount, iterated.clone())
            };
            let effect = Effect::for_each(resolved_filter, vec![inner]);
            Ok((vec![effect], Vec::new()))
        }
        SubjectVerbActionAst::PutSticker {
            target,
            action,
            max_ticket_cost,
            without_paying_ticket_cost,
        } => match target {
            TargetAst::Object(filter, explicit_target_span, _)
                if explicit_target_span.is_none() =>
            {
                let mut resolved_filter = resolve_it_tag(filter, &current_reference_env(ctx))?;
                let choice_zone = resolved_filter.ensure_zone(Zone::Battlefield);
                let tag = ctx.next_tag("stickered");
                let tag_key = tag.clone();
                let choose_effect = crate::effects::ChooseObjectsEffect::new(
                    resolved_filter,
                    ChoiceCount::exactly(1),
                    PlayerFilter::You,
                    tag_key.clone(),
                )
                .in_zone(choice_zone);
                ctx.last_object_tag = Some(tag.clone());
                Ok((
                    vec![
                        Effect::new(choose_effect),
                        Effect::put_sticker_with_ticket_terms(
                            ChooseSpec::Tagged(tag_key),
                            *action,
                            max_ticket_cost.clone(),
                            *without_paying_ticket_cost,
                        ),
                    ],
                    Vec::new(),
                ))
            }
            _ => compile_effect_for_target(target, ctx, |spec| {
                Effect::put_sticker_with_ticket_terms(
                    spec,
                    *action,
                    max_ticket_cost.clone(),
                    *without_paying_ticket_cost,
                )
            }),
        },
        SubjectVerbActionAst::KeywordActions(KeywordActionAst::UnlockRoomDoor) => {
            let subject = resolve_subject_verb_subject(role, player, ctx, true, true, true)?;
            let room_filter = ObjectFilter::default()
                .with_subtype(Subtype::Room)
                .you_control()
                .in_zone(Zone::Battlefield);
            Ok((
                vec![Effect::unlock_room_door(
                    subject.into_player_filter(),
                    room_filter,
                )],
                subject.into_choices(),
            ))
        }
        SubjectVerbActionAst::PermanentState(PermanentStateActionAst::SwitchPowerToughness {
            target,
            duration,
        }) => compile_tagged_effect_for_target(target, ctx, "switched_pt", |spec| {
            Effect::new(
                crate::effects::ApplyContinuousEffect::with_spec(
                    spec,
                    crate::continuous::Modification::SwitchPowerToughness,
                    duration.clone(),
                )
                .require_creature_target(),
            )
        }),
        SubjectVerbActionAst::PermanentState(PermanentStateActionAst::ScalePowerToughnessAll {
            filter,
            power,
            toughness,
            multiplier,
            duration,
        }) => {
            let resolved_filter = resolve_it_tag(filter, &current_reference_env(ctx))?;
            let scaled_stat = |value: Value| {
                if *multiplier == 1 {
                    value
                } else {
                    Value::Scaled(Box::new(value), *multiplier)
                }
            };
            let effect = Effect::for_each(
                resolved_filter,
                vec![Effect::new(
                    crate::effects::ApplyContinuousEffect::with_spec_runtime(
                        ChooseSpec::Iterated,
                        crate::effects::continuous::RuntimeModification::ModifyPowerToughness {
                            power: if *power {
                                scaled_stat(Value::PowerOf(Box::new(ChooseSpec::Iterated)))
                            } else {
                                Value::Fixed(0)
                            },
                            toughness: if *toughness {
                                scaled_stat(Value::ToughnessOf(Box::new(ChooseSpec::Iterated)))
                            } else {
                                Value::Fixed(0)
                            },
                        },
                        duration.clone(),
                    )
                    .require_creature_target(),
                )],
            );
            Ok((vec![effect], Vec::new()))
        }
        SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::Discard {
            count,
            random,
            any_number,
            filter,
            tag,
        }) => {
            let count_names_complete_discard_set = filter.as_ref().is_some_and(|filter| {
                matches!(count.unhinted(), Value::Count(count_filter) if count_filter == filter)
            });
            let discard_references_revealed_hand_choice = filter.as_ref().is_some_and(|filter| {
                filter.zone == Some(Zone::Hand)
                    && filter_references_tag(filter, crate::tag::CompilerReferenceTag::It.as_str())
            });
            let resolved_filter = if let Some(filter) = filter {
                let mut resolved = resolve_it_tag(filter, &current_reference_env(ctx))?;
                if resolved.zone.is_none() {
                    resolved.zone = Some(Zone::Hand);
                }
                if discard_references_revealed_hand_choice
                    && resolved.zone == Some(Zone::Hand)
                    && let Some(revealed_player) = ctx.last_revealed_player_filter.clone()
                {
                    resolved.owner = Some(revealed_player);
                    resolved.controller = None;
                }
                Some(resolved)
            } else {
                None
            };
            let explicit_full_hand_owner = count
                .has_surface_hint(ironsmith_core::ValueSurfaceHint::AllCardsInHand)
                .then(|| match count.unhinted() {
                    Value::CardsInHand(player) => Some(player.clone()),
                    Value::Count(filter) => filter.owner.clone(),
                    _ => None,
                })
                .flatten();
            let (resolved_player, choices) =
                if matches!(subject_verb.subject.player, PlayerAst::Implicit) {
                    if let Some(inferred_player) = resolved_filter
                        .as_ref()
                        .and_then(|filter| {
                            if discard_references_revealed_hand_choice
                                && filter.zone == Some(Zone::Hand)
                            {
                                ctx.last_revealed_player_filter.clone()
                            } else {
                                player_filter_from_object_filter(filter)
                            }
                        })
                        // An explicit possessive full-hand phrase supplies its
                        // own actor. Do not let a prior damaged/targeted player
                        // rebind `Discard all the cards in your hand`.
                        .or(explicit_full_hand_owner)
                        .or_else(|| {
                            ctx.last_player_filter
                                .clone()
                                .filter(|player| !matches!(player, PlayerFilter::Defending))
                        })
                    {
                        (inferred_player, Vec::new())
                    } else {
                        let subject = LoweredSubject::resolve_affected_player(
                            subject_verb.subject.player,
                            ctx,
                            true,
                            true,
                            true,
                        )?;
                        (subject.into_player_filter(), subject.into_choices())
                    }
                } else if matches!(subject_verb.subject.player, PlayerAst::That)
                    && let Some(inferred_player) = resolved_filter
                        .as_ref()
                        .and_then(player_filter_from_object_filter)
                {
                    // "That player discards that card. Then if that player
                    // ...": the named discarding player stays the antecedent.
                    // The demonstrative never announces a new target: it is
                    // the alias of the declaration it names (Revealing Eye).
                    let inferred_player = as_followup_player_alias(inferred_player);
                    ctx.last_player_filter = Some(inferred_player.clone());
                    (inferred_player, Vec::new())
                } else {
                    let subject = LoweredSubject::resolve_affected_player(
                        subject_verb.subject.player,
                        ctx,
                        true,
                        true,
                        true,
                    )?;
                    (subject.into_player_filter(), subject.into_choices())
                };
            let subject = LoweredSubject::from_resolved(resolved_player.clone(), choices);
            let mut resolved_count = resolve_value_it_tag(count, &current_reference_env(ctx))?;
            subject.apply_player_refs_to_value(&mut resolved_count, ctx);
            let resolved_filter = resolved_filter
                .map(|resolved| subject.bind_discard_filter(&resolved, ctx))
                .transpose()?;
            if count_names_complete_discard_set && let Some(filter) = resolved_filter.as_ref() {
                replace_complete_discard_count_filter(&mut resolved_count, filter);
            }
            let tag = tag.clone().unwrap_or_else(|| {
                crate::tag::TagRef::of(reserved_or_next_object_tag(ctx, "discarded"))
            });
            ctx.last_object_tag = Some(tag.clone().into());
            let effect = Effect::new(
                crate::effects::DiscardEffect::new_with_filter(
                    resolved_count,
                    resolved_player,
                    *random,
                    resolved_filter,
                )
                .with_any_number(*any_number)
                .with_tag(tag),
            );
            Ok((vec![effect], subject.into_choices()))
        }
        SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::DiscardHand) => {
            let subject = resolve_subject_verb_subject(role, player, ctx, true, true, true)?;
            let (player_filter, choices) = subject.into_parts();
            compile_player_effect_from_resolved_filter(
                player_filter,
                choices,
                Effect::discard_hand,
                Effect::discard_hand_player,
            )
        }
        SubjectVerbActionAst::Counters(CounterActionAst::PoisonCounters { count }) => {
            compile_subject_verb_player_value_effect(
                role,
                player,
                count,
                ctx,
                true,
                true,
                true,
                false,
                Effect::poison_counters,
                Effect::poison_counters_player,
            )
        }
        SubjectVerbActionAst::Counters(CounterActionAst::EnergyCounters { count }) => {
            compile_subject_verb_player_value_effect(
                role,
                player,
                count,
                ctx,
                true,
                true,
                true,
                false,
                Effect::energy_counters,
                Effect::energy_counters_player,
            )
        }
        SubjectVerbActionAst::Counters(CounterActionAst::ExperienceCounters { count }) => {
            compile_subject_verb_player_value_effect(
                role,
                player,
                count,
                ctx,
                true,
                true,
                true,
                false,
                Effect::experience_counters,
                Effect::experience_counters_player,
            )
        }
        SubjectVerbActionAst::Counters(CounterActionAst::RadCounters { count }) => {
            compile_subject_verb_player_value_effect(
                role,
                player,
                count,
                ctx,
                true,
                true,
                true,
                false,
                |count| {
                    Effect::player_counters(
                        crate::object::CounterType::Rad,
                        count,
                        PlayerFilter::You,
                    )
                },
                |count, player| {
                    Effect::player_counters(crate::object::CounterType::Rad, count, player)
                },
            )
        }
        SubjectVerbActionAst::Counters(CounterActionAst::TicketCounters { count }) => {
            compile_subject_verb_player_value_effect(
                role,
                player,
                count,
                ctx,
                true,
                true,
                true,
                false,
                Effect::ticket_counters,
                Effect::ticket_counters_player,
            )
        }
        SubjectVerbActionAst::LifeResources(LifeResourceActionAst::PayEnergy { amount }) => {
            let subject = resolve_subject_verb_subject(role, player, ctx, false, false, true)?;
            let amount = subject.bind_player_refs_in_value(amount, ctx)?;
            // "pay an amount of {E} equal to target nonland permanent's mana
            // value" (Behemoth of Vault 0): the amount names an object
            // target, chosen with the ability and tagged for later "that
            // permanent" references.
            if let Some(spec) = value_object_target_spec(&amount)
                && ctx.auto_tag_object_targets
            {
                let target_effect = tag_object_target_effect(
                    Effect::new(crate::effects::TargetOnlyEffect::new(spec.clone())),
                    &spec,
                    ctx,
                    "targeted",
                );
                let (mut effects, mut choices) = compile_player_effect_from_resolved_filter(
                    subject.into_player_filter(),
                    subject.into_choices(),
                    || {
                        Effect::new(crate::effects::PayEnergyEffect::new(
                            amount.clone(),
                            ChooseSpec::Player(PlayerFilter::You),
                        ))
                    },
                    |filter| {
                        Effect::new(crate::effects::PayEnergyEffect::new(
                            amount.clone(),
                            ChooseSpec::Player(filter),
                        ))
                    },
                )?;
                effects.insert(0, target_effect);
                push_choice(&mut choices, spec);
                return Ok(Some((effects, choices)));
            }
            compile_player_effect_from_resolved_filter(
                subject.into_player_filter(),
                subject.into_choices(),
                || {
                    Effect::new(crate::effects::PayEnergyEffect::new(
                        amount.clone(),
                        ChooseSpec::Player(PlayerFilter::You),
                    ))
                },
                |filter| {
                    Effect::new(crate::effects::PayEnergyEffect::new(
                        amount.clone(),
                        ChooseSpec::Player(filter),
                    ))
                },
            )
        }
        SubjectVerbActionAst::LifeResources(LifeResourceActionAst::PayAnyEnergy { min_amount }) => {
            let subject = resolve_subject_verb_subject(role, player, ctx, false, false, true)?;
            compile_player_effect_from_resolved_filter(
                subject.into_player_filter(),
                subject.into_choices(),
                || {
                    Effect::new(crate::effects::PayAnyEnergyEffect::new(
                        ChooseSpec::Player(PlayerFilter::You),
                        *min_amount,
                    ))
                },
                |filter| {
                    Effect::new(crate::effects::PayAnyEnergyEffect::new(
                        ChooseSpec::Player(filter),
                        *min_amount,
                    ))
                },
            )
        }
        SubjectVerbActionAst::LifeResources(LifeResourceActionAst::PayAnyLife { min_amount, maximum, source_owned }) => {
            let subject = resolve_subject_verb_subject(role, player, ctx, false, false, true)?;
            let payment = |filter| Effect::new(crate::effects::PayAnyLifeEffect {
                player: ChooseSpec::Player(filter), min_amount: *min_amount,
                maximum: maximum.clone(), source_owned: *source_owned,
            });
            compile_player_effect_from_resolved_filter(
                subject.into_player_filter(), subject.into_choices(),
                || payment(PlayerFilter::You), payment,
            )
        }
        SubjectVerbActionAst::Mana(ManaActionAst::PayMana {
            cost,
            x_value,
            x_maximum,
            independent_x_choice,
            mana_cost_of,
            // The repeatable instant-speed window is realized at the statement
            // (`fuse_repeatable_mana_payment_prevention_until_end_of_turn`);
            // each use is this one payment.
            instant_speed_window: _,
        }) => {
            let subject = resolve_subject_verb_subject(role, player, ctx, false, false, true)?;
            let x_value = x_value
                .as_ref()
                .map(|value| subject.resolve_object_refs_and_bind_player_refs_in_value(value, ctx))
                .transpose()?;
            let x_maximum = x_maximum
                .as_ref()
                .map(|value| subject.resolve_object_refs_and_bind_player_refs_in_value(value, ctx))
                .transpose()?;
            compile_player_effect_from_resolved_filter(
                subject.into_player_filter(),
                subject.into_choices(),
                || {
                    let mut effect = crate::effects::PayManaEffect::new(
                        cost.clone(),
                        ChooseSpec::Player(PlayerFilter::You),
                    );
                    if *independent_x_choice {
                        effect = effect.with_independent_x_choice();
                    }
                    if let Some(object) = mana_cost_of.clone() {
                        effect = effect.with_mana_cost_of(object);
                    }
                    if let Some(x_value) = x_value.clone() {
                        effect = effect.with_x_value(x_value);
                    }
                    if let Some(x_maximum) = x_maximum.clone() {
                        effect = effect.with_x_maximum(x_maximum);
                    }
                    Effect::new(effect)
                },
                |filter| {
                    let mut effect = crate::effects::PayManaEffect::new(
                        cost.clone(),
                        ChooseSpec::Player(filter),
                    );
                    if *independent_x_choice {
                        effect = effect.with_independent_x_choice();
                    }
                    if let Some(object) = mana_cost_of.clone() {
                        effect = effect.with_mana_cost_of(object);
                    }
                    if let Some(x_value) = x_value.clone() {
                        effect = effect.with_x_value(x_value);
                    }
                    if let Some(x_maximum) = x_maximum.clone() {
                        effect = effect.with_x_maximum(x_maximum);
                    }
                    Effect::new(effect)
                },
            )
        }
        SubjectVerbActionAst::Mana(ManaActionAst::DoubleManaPool) => {
            compile_player_role_effect(role, player, ctx, true, true, true, |subject| {
                Effect::double_mana_pool_player(subject.into_player_filter())
            })
        }
        SubjectVerbActionAst::Mana(ManaActionAst::EmptyManaPool) => {
            compile_player_role_effect(role, player, ctx, true, true, true, |subject| {
                Effect::empty_mana_pool_player(subject.into_player_filter())
            })
        }
        SubjectVerbActionAst::Mana(ManaActionAst::ActivateManaAbilityOfEachLand) => {
            compile_player_role_effect(role, player, ctx, true, true, true, |subject| {
                Effect::activate_mana_ability_of_each_land_player(subject.into_player_filter())
            })
        }
        SubjectVerbActionAst::Characteristics(CharacteristicActionAst::ReduceSpeed {
            amount,
            minimum,
        }) => {
            let minimum = *minimum;
            compile_subject_verb_player_value_effect(
                role,
                player,
                amount,
                ctx,
                true,
                true,
                true,
                false,
                move |value| Effect::reduce_speed(value, PlayerFilter::You, minimum),
                move |value, filter| Effect::reduce_speed(value, filter, minimum),
            )
        }
        SubjectVerbActionAst::Characteristics(CharacteristicActionAst::SetLifeTotal { amount }) => {
            compile_subject_verb_player_value_effect(
                role,
                player,
                amount,
                ctx,
                true,
                true,
                true,
                false,
                |value| Effect::set_life_total_player(value, PlayerFilter::You),
                Effect::set_life_total_player,
            )
        }
        SubjectVerbActionAst::Game(GameActionAst::ReverseTurnOrder) => Ok((
            vec![Effect::new(crate::effects::ReverseTurnOrderEffect::new())],
            Vec::new(),
        )),
        SubjectVerbActionAst::Game(GameActionAst::EndTurn) => {
            compile_player_role_effect(role, player, ctx, true, true, true, |subject| {
                Effect::end_turn_player(subject.into_player_filter())
            })
        }
        SubjectVerbActionAst::Game(GameActionAst::EndCombatPhase) => {
            Ok((vec![Effect::end_combat_phase()], Vec::new()))
        }
        SubjectVerbActionAst::Game(GameActionAst::RedirectEnteringSource { destination }) => {
            Ok((vec![Effect::new(crate::effects::RedirectEnteringSourceEffect::new(*destination))], Vec::new()))
        }
        SubjectVerbActionAst::Game(GameActionAst::DrawGame) => {
            Ok((vec![Effect::new(ironsmith_core::DrawTheGameEffect)], Vec::new()))
        }
        SubjectVerbActionAst::TurnStructure(TurnStructureActionAst::SkipTurn) => {
            compile_player_role_effect(role, player, ctx, true, true, true, |subject| {
                Effect::skip_turn_player(subject.into_player_filter())
            })
        }
        SubjectVerbActionAst::TurnStructure(TurnStructureActionAst::SkipCombatPhases) => {
            compile_player_role_effect(role, player, ctx, true, true, true, |subject| {
                Effect::skip_combat_phases_player(subject.into_player_filter())
            })
        }
        SubjectVerbActionAst::TurnStructure(
            TurnStructureActionAst::SkipNextCombatPhaseThisTurn,
        ) => compile_player_role_effect(role, player, ctx, true, true, true, |subject| {
            Effect::skip_next_combat_phase_this_turn_player(subject.into_player_filter())
        }),
        SubjectVerbActionAst::TurnStructure(TurnStructureActionAst::SkipMainPhasesThisTurn) => {
            compile_player_role_effect(role, player, ctx, true, true, true, |subject| {
                Effect::skip_main_phases_this_turn_player(subject.into_player_filter())
            })
        }
        SubjectVerbActionAst::TurnStructure(TurnStructureActionAst::SkipCombatPhasesThisTurn) => {
            compile_player_role_effect(role, player, ctx, true, true, true, |subject| {
                Effect::skip_combat_phases_this_turn_player(subject.into_player_filter())
            })
        }
        SubjectVerbActionAst::TurnStructure(TurnStructureActionAst::SkipScheduled {
            kind,
            count,
        }) => compile_player_role_effect(role, player, ctx, true, true, true, |subject| {
            Effect::new(ironsmith_core::SkipScheduledEffect {
                player: subject.into_player_filter(),
                kind: *kind,
                count: *count,
            })
        }),
        SubjectVerbActionAst::TurnStructure(TurnStructureActionAst::SkipDrawStep) => {
            compile_player_role_effect(role, player, ctx, true, true, true, |subject| {
                Effect::skip_draw_step_player(subject.into_player_filter())
            })
        }
        SubjectVerbActionAst::TurnStructure(TurnStructureActionAst::AdditionalPhases {
            phases,
            after_main_phase,
        }) => {
            let mut effect = crate::effects::AdditionalPhasesEffect::new(phases.clone());
            effect.after_main_phase = *after_main_phase;
            Ok((vec![Effect::new(effect)], Vec::new()))
        }
        SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::PlayFromGraveyardUntilEot) => {
            compile_player_role_effect(role, player, ctx, false, false, true, |subject| {
                Effect::grant_play_from_graveyard_until_eot(subject.into_player_filter())
            })
        }
        SubjectVerbActionAst::Control(ControlActionAst::ControlPlayer {
            player: target_player,
            duration,
            controller: explicit_controller,
        }) => {
            // "You control that player ..." names the player an earlier
            // instruction introduced; outside an iteration bind it to that
            // player rather than an iterated one.
            let prior_player = ctx.last_player_filter.clone();
            let subject = resolve_subject_verb_subject(role, player, ctx, false, false, true)?;
            // "The first player controls the second player ...": a subject
            // other than the effect's controller exercises the control.
            let controlling_player = subject.into_player_filter();
            let rebound_player = match (target_player, prior_player) {
                (PlayerFilter::IteratedPlayer, Some(prior))
                    if !prior.mentions_iterated_player() =>
                {
                    Some(as_followup_player_alias(prior))
                }
                _ => None,
            };
            // "You control target opponent ... If ..., you control that
            // player during their next turn instead": a demonstrative bound to
            // an announced target player is that same target, never a second
            // announcement.
            let rebound_player = rebound_player.or_else(|| match target_player {
                PlayerFilter::Target(inner)
                    if matches!(
                        inner.as_ref(),
                        PlayerFilter::Target(_) | PlayerFilter::AliasedTarget(_)
                    ) =>
                {
                    Some(as_followup_player_alias((**inner).clone()))
                }
                _ => None,
            });
            let target_player = rebound_player.as_ref().unwrap_or(target_player);
            let (start, duration) = match duration {
                ControlDurationAst::UntilEndOfTurn => (
                    crate::game_state::PlayerControlStart::Immediate,
                    crate::game_state::PlayerControlDuration::UntilEndOfTurn,
                ),
                ControlDurationAst::UntilYourNextTurnEnd => (
                    crate::game_state::PlayerControlStart::Immediate,
                    crate::game_state::PlayerControlDuration::UntilEndOfTurn,
                ),
                ControlDurationAst::DuringNextTurn => (
                    crate::game_state::PlayerControlStart::NextTurn,
                    crate::game_state::PlayerControlDuration::WholeTurn,
                ),
                ControlDurationAst::DuringNextCombatPhase => (
                    crate::game_state::PlayerControlStart::NextCombatPhase,
                    crate::game_state::PlayerControlDuration::ThroughCombatPhase,
                ),
                ControlDurationAst::Forever => (
                    crate::game_state::PlayerControlStart::Immediate,
                    crate::game_state::PlayerControlDuration::Forever,
                ),
                ControlDurationAst::AsLongAsYouControlSource => (
                    crate::game_state::PlayerControlStart::Immediate,
                    crate::game_state::PlayerControlDuration::UntilSourceLeaves,
                ),
                ControlDurationAst::UntilSourceFinishesResolving => (
                    crate::game_state::PlayerControlStart::Immediate,
                    crate::game_state::PlayerControlDuration::UntilSourceFinishesResolving,
                ),
            };

            let mut choices = Vec::new();
            if let PlayerFilter::Target(inner) = target_player {
                let spec = ChooseSpec::target(ChooseSpec::Player((**inner).clone()));
                choices.push(spec);
                ctx.last_player_filter = Some(PlayerFilter::target_player());
            } else {
                ctx.last_player_filter = Some(target_player.clone());
            }

            let mut control =
                crate::effects::ControlPlayerEffect::new(target_player.clone(), start, duration);
            if let Some(controller) = explicit_controller {
                control = control.controlled_by(controller.clone());
            } else if matches!(
                controlling_player,
                PlayerFilter::TaggedPlayer(_) | PlayerFilter::Target(_) | PlayerFilter::AliasedTarget(_)
            ) {
                control = control.controlled_by(controlling_player);
            }
            let effect = Effect::new(control);
            Ok((vec![effect], choices))
        }
        SubjectVerbActionAst::Stack(StackActionAst::FreeCastNextSpellThisTurn {
            filter,
            pay_life_equal_to_mana_value,
        }) => {
            let subject = resolve_subject_verb_subject(role, player, ctx, false, false, true)?;
            let player_filter = subject.into_player_filter();
            let resolved_filter = resolve_it_tag(filter, &current_reference_env(ctx))?;
            let grant = if *pay_life_equal_to_mana_value {
                crate::effects::GrantNextSpellCostReductionEffect::next_matching_for_life_equal_to_mana_value_this_turn(
                    player_filter,
                    resolved_filter,
                )
            } else {
                crate::effects::GrantNextSpellCostReductionEffect::next_matching_without_paying_mana_cost_this_turn(
                    player_filter,
                    resolved_filter,
                )
            };
            Ok((vec![Effect::new(grant)], Vec::new()))
        }
        SubjectVerbActionAst::Stack(StackActionAst::ReduceNextSpellCostThisTurn {
            filter,
            reduction,
            starts_during_next_turn,
        }) => {
            let subject = resolve_subject_verb_subject(role, player, ctx, false, false, true)?;
            let mut player_filter = subject.into_player_filter();
            let mut resolved_filter = resolve_it_tag(filter, &current_reference_env(ctx))?;
            if let Some(last_player_filter) = ctx.last_player_filter.clone() {
                bind_relative_iterated_player_to_last_player_filter(
                    &mut player_filter,
                    &mut resolved_filter,
                    &last_player_filter,
                );
            }
            let mut modifier = crate::effects::GrantNextSpellCostReductionEffect::new(
                        player_filter,
                        resolved_filter,
                        reduction.clone(),
                    );
            modifier.starts_during_next_turn = *starts_during_next_turn;
            Ok((vec![Effect::new(modifier)], Vec::new()))
        }
        SubjectVerbActionAst::Stack(StackActionAst::ReduceMatchingSpellCostThisTurn {
            filter,
            reduction,
            duration,
            next_only,
            increase,
        }) => {
            let subject = resolve_subject_verb_subject(role, player, ctx, false, false, true)?;
            let mut player_filter = subject.into_player_filter();
            let mut resolved_filter = resolve_it_tag(filter, &current_reference_env(ctx))?;
            if let Some(last_player_filter) = ctx.last_player_filter.clone() {
                bind_relative_iterated_player_to_last_player_filter(
                    &mut player_filter,
                    &mut resolved_filter,
                    &last_player_filter,
                );
            }
            let mut reduction_effect = if *next_only {
                crate::effects::GrantNextSpellCostReductionEffect::next_matching_this_turn(
                    player_filter,
                    resolved_filter,
                    reduction.clone(),
                )
            } else {
                crate::effects::GrantNextSpellCostReductionEffect::all_matching_until(
                    player_filter,
                    resolved_filter,
                    reduction.clone(),
                    duration.clone(),
                )
            };
            // A single use and the expiration of that use are independent.
            reduction_effect.duration = duration.clone();
            if *increase {
                reduction_effect = reduction_effect.increasing_cost();
            }
            Ok((vec![Effect::new(reduction_effect)], Vec::new()))
        }
        SubjectVerbActionAst::Grants(GrantActionAst::GrantNextSpellAbilityThisTurn {
            repeat_for_turn,
            filter,
            ability,
            mode,
        }) => {
            let subject = resolve_subject_verb_subject(role, player, ctx, true, true, true)?;
            let mut player_filter = subject.clone_player_filter();
            let mut resolved_filter = resolve_it_tag(filter, &current_reference_env(ctx))?;
            if let Some(last_player_filter) = ctx.last_player_filter.clone() {
                bind_relative_iterated_player_to_last_player_filter(
                    &mut player_filter,
                    &mut resolved_filter,
                    &last_player_filter,
                );
            }
            let lowered = lower_granted_abilities_ast_to_object_abilities(std::slice::from_ref(
                ability.as_ref(),
            ))?;
            if lowered.is_empty() {
                return Err(CardTextError::ParseError(
                    "temporary next-spell grant did not lower to an object ability".to_string(),
                ));
            }
            Ok((
                lowered
                    .into_iter()
                    .map(|ability| {
                        Effect::new(crate::effects::GrantNextSpellAbilityEffect::new(
                            player_filter.clone(),
                            resolved_filter.clone(),
                            ability,
                        ).with_mode(*mode).with_repeat_for_turn(*repeat_for_turn))
                    })
                    .collect(),
                subject.into_choices(),
            ))
        }
        SubjectVerbActionAst::KeywordActions(KeywordActionAst::RingTemptsYou) => {
            compile_player_role_effect(role, player, ctx, true, true, true, |subject| {
                Effect::ring_tempts_player(subject.into_player_filter())
            })
        }
        SubjectVerbActionAst::KeywordActions(KeywordActionAst::VentureIntoDungeon {
            undercity_if_no_active, descriptive,
        }) => compile_player_role_effect(role, player, ctx, true, true, true, |subject| {
            let mut effect = ironsmith_core::VentureIntoDungeonEffect::new(subject.into_player_filter());
            effect.undercity_if_no_active = *undercity_if_no_active;
            effect.descriptive = *descriptive;
            Effect::new(effect)
        }),
        SubjectVerbActionAst::Characteristics(CharacteristicActionAst::BecomeMonarch) => {
            compile_player_role_effect(role, player, ctx, true, true, true, |subject| {
                Effect::become_monarch_player(subject.into_player_filter())
            })
        }
        SubjectVerbActionAst::KeywordActions(KeywordActionAst::TakeInitiative) => {
            compile_player_role_effect(role, player, ctx, true, true, true, |subject| {
                Effect::take_initiative_player(subject.into_player_filter())
            })
        }
        SubjectVerbActionAst::Tokens(TokenActionAst::CreateEmblem { emblem }) => {
            let emblem = compile_emblem_description(emblem)?;
            let subject = resolve_subject_verb_subject(role, player, ctx, true, true, true)?;
            let filter = subject.clone_player_filter();
            let effect = if matches!(&filter, PlayerFilter::You | PlayerFilter::IteratedPlayer) {
                Effect::create_emblem(emblem)
            } else {
                Effect::for_players(filter, vec![Effect::create_emblem(emblem)])
            };
            Ok((vec![effect], subject.into_choices()))
        }
        SubjectVerbActionAst::Game(GameActionAst::LoseGame) => {
            let subject = resolve_subject_verb_subject(role, player, ctx, true, true, true)?;
            let (player_filter, choices) = subject.into_parts();
            compile_player_effect_from_resolved_filter(
                player_filter,
                choices,
                Effect::lose_the_game,
                Effect::lose_the_game_player,
            )
        }
        SubjectVerbActionAst::Game(GameActionAst::WinGame) => {
            let subject = resolve_subject_verb_subject(role, player, ctx, true, true, true)?;
            let (player_filter, choices) = subject.into_parts();
            compile_player_effect_from_resolved_filter(
                player_filter,
                choices,
                Effect::win_the_game,
                Effect::win_the_game_player,
            )
        }
        SubjectVerbActionAst::KeywordActions(KeywordActionAst::Detain { target }) => {
            let (spec, choices) =
                resolve_target_spec_with_choices(target, &current_reference_env(ctx))?;
            let spec = if choices.is_empty() {
                match spec {
                    ChooseSpec::Object(filter) => ChooseSpec::All(filter),
                    other => other,
                }
            } else {
                spec
            };
            let effect =
                tag_object_target_effect(Effect::detain(spec.clone()), &spec, ctx, "detained");
            Ok((vec![effect], choices))
        }
        SubjectVerbActionAst::KeywordActions(KeywordActionAst::Goad {
            target,
            duration,
            spelled_out_requirement,
        }) => {
            let (spec, choices) =
                resolve_target_spec_with_choices(target, &current_reference_env(ctx))?;
            let spec = if choices.is_empty()
                || matches!(
                    spec.base(),
                    ChooseSpec::Object(filter) if filter.set_quantifier_surface().is_some()
                ) {
                match spec {
                    ChooseSpec::Object(filter) => ChooseSpec::All(filter),
                    other => other,
                }
            } else {
                spec
            };
            let goad = if *spelled_out_requirement {
                Effect::goad_requirement_for(spec.clone(), duration.clone())
            } else {
                Effect::goad_for(spec.clone(), duration.clone())
            };
            let effect = tag_object_target_effect(goad, &spec, ctx, ironsmith_core::keyword_forms::GOADED);
            track_selected_object_player_provenance(&spec, ctx);
            Ok((vec![effect], choices))
        }
        SubjectVerbActionAst::KeywordActions(KeywordActionAst::UnlockTargetRoomDoor {
            target,
            allow_lock,
        }) => {
            // CR 709.5f: unlock a locked door of the announced Room. The
            // target declaration owns the choice; the unlock effect is
            // restricted to the target object.
            let (spec, choices) =
                resolve_target_spec_with_choices(target, &current_reference_env(ctx))?;
            let mut room_filter = ObjectFilter::default()
                .with_subtype(Subtype::Room)
                .you_control()
                .in_zone(Zone::Battlefield);
            room_filter.is_target_object = true;
            Ok((
                vec![
                    Effect::new(crate::effects::TargetOnlyEffect::new(spec)),
                    Effect::new(
                        crate::effects::UnlockRoomDoorEffect::new(PlayerFilter::You, room_filter)
                            .with_allow_lock(*allow_lock),
                    ),
                ],
                choices,
            ))
        }
        SubjectVerbActionAst::KeywordActions(KeywordActionAst::MustAttackPlayerThisTurn {
            target,
            player,
            controllers_next_combat,
        }) => {
            let (spec, mut choices) =
                resolve_target_spec_with_choices(target, &current_reference_env(ctx))?;
            let (player_spec, player_choices) =
                resolve_target_spec_with_choices(player, &current_reference_env(ctx))?;
            choices.extend(player_choices);
            Ok((
                vec![Effect::new(
                    crate::effects::MustAttackPlayerThisTurnEffect::new(spec, player_spec)
                        .with_controllers_next_combat(*controllers_next_combat),
                )],
                choices,
            ))
        }
        SubjectVerbActionAst::KeywordActions(KeywordActionAst::BecomeForetold {
            target,
            foretell_cost_reduction,
        }) => {
            let (spec, choices) =
                resolve_target_spec_with_choices(target, &current_reference_env(ctx))?;
            Ok((
                vec![Effect::new(
                    crate::effects::BecomeForetoldEffect::new(spec)
                        .with_foretell_cost_reduction(*foretell_cost_reduction),
                )],
                choices,
            ))
        }
        SubjectVerbActionAst::KeywordActions(KeywordActionAst::BecomePlotted { target }) => {
            let (spec, choices) =
                resolve_target_spec_with_choices(target, &current_reference_env(ctx))?;
            Ok((
                vec![Effect::new(crate::effects::BecomePlottedEffect::new(spec))],
                choices,
            ))
        }
        SubjectVerbActionAst::KeywordActions(KeywordActionAst::Prepare { target, unprepare }) => {
            let (spec, choices) =
                resolve_target_spec_with_choices(target, &current_reference_env(ctx))?;
            let spec = if choices.is_empty() {
                match spec {
                    ChooseSpec::Object(filter) => ChooseSpec::All(filter),
                    other => other,
                }
            } else {
                spec
            };
            let prepare = if *unprepare {
                Effect::new(crate::effects::PrepareEffect::unprepare(spec.clone()))
            } else {
                Effect::prepare(spec.clone())
            };
            let effect = tag_object_target_effect(prepare, &spec, ctx, "prepared");
            Ok((vec![effect], choices))
        }
        SubjectVerbActionAst::KeywordActions(KeywordActionAst::Suspect { target }) => {
            let (spec, choices) =
                resolve_target_spec_with_choices(target, &current_reference_env(ctx))?;
            let spec = if choices.is_empty() {
                match spec {
                    ChooseSpec::Object(filter) => ChooseSpec::All(filter),
                    other => other,
                }
            } else {
                spec
            };
            let effect =
                tag_object_target_effect(Effect::suspect(spec.clone()), &spec, ctx, ironsmith_core::keyword_forms::SUSPECTED);
            Ok((vec![effect], choices))
        }
        SubjectVerbActionAst::KeywordActions(KeywordActionAst::ClearSuspected { target }) => {
            let Some(target) = target else {
                return Ok(Some((vec![Effect::clear_all_suspected()], Vec::new())));
            };
            let (spec, choices) =
                resolve_target_spec_with_choices(target, &current_reference_env(ctx))?;
            let spec = if choices.is_empty() {
                match spec {
                    ChooseSpec::Object(filter) => ChooseSpec::All(filter),
                    other => other,
                }
            } else {
                spec
            };
            let effect = tag_object_target_effect(
                Effect::clear_suspected(spec.clone()),
                &spec,
                ctx,
                "no_longer_suspected",
            );
            Ok((vec![effect], choices))
        }
        SubjectVerbActionAst::KeywordActions(KeywordActionAst::ClearGoad { target }) => {
            let Some(target) = target else {
                return Ok(Some((vec![Effect::clear_all_goad()], Vec::new())));
            };
            let (spec, choices) =
                resolve_target_spec_with_choices(target, &current_reference_env(ctx))?;
            let spec = if choices.is_empty() {
                match spec {
                    ChooseSpec::Object(filter) => ChooseSpec::All(filter),
                    other => other,
                }
            } else {
                spec
            };
            let effect = tag_object_target_effect(
                Effect::clear_goad(spec.clone()),
                &spec,
                ctx,
                "no_longer_goaded",
            );
            Ok((vec![effect], choices))
        }
        SubjectVerbActionAst::Damage(DamageActionAst::HealDamage { target, amount }) => {
            compile_tagged_effect_for_target(target, ctx, "healed", |spec| match amount {
                Some(amount) => Effect::heal_damage(spec, amount.clone()),
                None => Effect::heal_all_damage(spec),
            })
        }
        SubjectVerbActionAst::PermanentState(PermanentStateActionAst::BecomeBlocked { target }) => {
            compile_tagged_effect_for_target(target, ctx, "blocked", |spec| {
                let spec = match spec {
                    ChooseSpec::Object(filter)
                        if !filter.source && filter.tagged_constraints.is_empty() =>
                    {
                        ChooseSpec::All(filter)
                    }
                    spec => spec,
                };
                Effect::new(crate::effects::BecomeBlockedEffect::with_spec(spec))
            })
        }
        SubjectVerbActionAst::PermanentState(PermanentStateActionAst::RemoveFromCombat {
            target,
        }) => {
            let (spec, choices) =
                resolve_target_spec_with_choices(target, &current_reference_env(ctx))?;
            // "Remove all attacking creatures from combat" (Illusionist's
            // Gambit): a quantified untargeted set is every matching object,
            // not a selection read from the (empty) target list.
            let spec = match spec {
                ChooseSpec::Object(filter)
                    if filter.tagged_constraints.is_empty()
                        && matches!(
                            filter.set_quantifier_surface(),
                            Some(
                                ironsmith_core::SetQuantifierSurface::All
                                    | ironsmith_core::SetQuantifierSurface::Each
                            )
                        ) =>
                {
                    ChooseSpec::All(filter)
                }
                other => other,
            };
            let effect = tag_object_target_effect(
                Effect::new(crate::effects::RemoveFromCombatEffect::with_spec(
                    spec.clone(),
                )),
                &spec,
                ctx,
                "removed_from_combat",
            );
            Ok((vec![effect], choices))
        }
        SubjectVerbActionAst::PermanentState(PermanentStateActionAst::ReselectAttackTarget {
            target,
            players_only,
            attacked_player,
            enters_combat,
            among_attacked_by,
        }) => {
            let (spec, choices) =
                resolve_target_spec_with_choices(target, &current_reference_env(ctx))?;
            let mut reselect =
                crate::effects::ReselectAttackTargetEffect::new(spec.clone(), *players_only);
            if let Some(player) = attacked_player {
                let player =
                    resolve_non_target_player_filter(*player, &current_reference_env(ctx))?;
                reselect = if *enters_combat {
                    reselect.attacking_player(player)
                } else {
                    reselect.now_attacking(player)
                };
            }
            if let Some(player) = among_attacked_by {
                let player =
                    resolve_non_target_player_filter(*player, &current_reference_env(ctx))?;
                reselect = reselect.attacking_one_attacked_by(player);
            }
            let effect = tag_object_target_effect(
                Effect::new(reselect),
                &spec,
                ctx,
                "attack_reselected",
            );
            Ok((vec![effect], choices))
        }
        SubjectVerbActionAst::PermanentState(PermanentStateActionAst::Flip { target }) => {
            compile_tagged_effect_for_target(target, ctx, "flipped", Effect::flip)
        }
        SubjectVerbActionAst::KeywordActions(KeywordActionAst::Regenerate {
            target,
            follow_up_effects,
            remove_damage_only,
            ordinary_destruction_replacement,
        }) => {
            let (spec, mut choices) =
                resolve_target_spec_with_choices(target, &current_reference_env(ctx))?;
            let mut follow_ups = Vec::new();
            let mut follow_up_player = None;
            // "When it regenerates this way, ..." (Matopi Golem): a reflexive
            // trigger created when the shield replaces a destruction (CR
            // 701.19, 603.12), controlled by the shield's controller. Its
            // targets are chosen when it is put on the stack.
            if let [
                EffectAst::Conditionals(ConditionalEffectAst::WhenResult {
                    effects: trigger_effects,
                    ..
                }),
            ] = follow_up_effects.as_slice()
            {
                let saved_last_object_tag = ctx.last_object_tag.clone();
                ctx.last_object_tag = Some((crate::tag::CompilerReferenceTag::It.bind()).into());
                // "Choose target opponent. Regenerate ... When it regenerates
                // this way, that player may draw a card." (Soldevi Sentry):
                // the activation's player is fixed when the shield is made
                // and the trigger names it as the iterated player of a
                // one-player loop the shield wraps around it.
                let saved_last_player_filter = ctx.last_player_filter.clone();
                let carried_player = match saved_last_player_filter.clone() {
                    Some(PlayerFilter::You | PlayerFilter::IteratedPlayer) | None => None,
                    Some(player) => Some(player),
                };
                if carried_player.is_some() {
                    ctx.last_player_filter = Some(PlayerFilter::IteratedPlayer);
                }
                let compiled_trigger = compile_effects(trigger_effects, ctx);
                ctx.last_player_filter = saved_last_player_filter;
                let (compiled, trigger_choices) = compiled_trigger?;
                if carried_player.is_some()
                    && compiled
                        .iter()
                        .any(crate::compile_support::effect_mentions_iterated_player)
                {
                    follow_up_player = carried_player;
                }
                ctx.last_object_tag = saved_last_object_tag;
                follow_ups.push(Effect::reflexive_trigger(
                    crate::effects::RegenerateEffect::SHIELD_USED_ID,
                    EffectPredicate::Succeeded,
                    compiled,
                    trigger_choices,
                ));
            } else if !follow_up_effects.is_empty() {
                let saved_last_object_tag = ctx.last_object_tag.clone();
                ctx.last_object_tag = Some((crate::tag::CompilerReferenceTag::It.bind()).into());
                let (compiled_follow_ups, follow_up_choices) =
                    compile_effects(follow_up_effects, ctx)?;
                follow_ups = compiled_follow_ups;
                for choice in follow_up_choices {
                    push_choice(&mut choices, choice);
                }
                ctx.last_object_tag = saved_last_object_tag;
            }
            let regenerate = crate::effects::RegenerateEffect::new(
                spec.clone(),
                crate::effect::Until::EndOfTurn,
            )
            .with_follow_up_effects(follow_ups)
            .with_follow_up_player(follow_up_player)
            .with_remove_damage_only(*remove_damage_only)
            .with_ordinary_destruction_replacement(*ordinary_destruction_replacement);
            let effect =
                tag_object_target_effect(Effect::new(regenerate), &spec, ctx, "regenerated");
            Ok((vec![effect], choices))
        }
        SubjectVerbActionAst::KeywordActions(KeywordActionAst::RegenerateAll { filter }) => {
            let (mut prelude, choices) = target_context_prelude_for_filter(filter);
            prelude.push(Effect::regenerate(
                ChooseSpec::all(filter.clone()),
                crate::effect::Until::EndOfTurn,
            ));
            Ok((prelude, choices))
        }
        SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::Sacrifice {
            filter,
            count,
            target,
            one_of_referenced_set,
        }) => {
            if let Some(target) = target {
                let subject = resolve_subject_verb_subject(role, player, ctx, true, true, true)?;
                let chooser = subject.clone_player_filter();
                let mut target = target.clone();
                // A persistent choice names an object, but the named actor can
                // sacrifice it only while controlling it. Keep that actor in
                // the resolving filter rather than choosing a different object.
                if let TargetAst::Object(filter, ..) = &mut target
                    && filter.controller.is_none()
                    && filter.tagged_constraints.iter().any(|constraint| {
                        constraint.tag.as_str()
                            == crate::tag::CompilerReferenceTag::ChosenObjects.as_str()
                            && constraint.relation == TaggedOpbjectRelation::IsTaggedObject
                    })
                {
                    filter.controller = Some(chooser.clone());
                }
                // "Enchanted permanent's controller sacrifices it": the
                // possessive and the pronoun name the same permanent, so the
                // sacrificing player is that permanent's controller rather
                // than the controller of an older antecedent (the trigger's
                // leaving Aura).
                let referenced_tag = if matches!(player, PlayerAst::ItsController) {
                    match resolve_target_spec_with_choices(&target, &current_reference_env(ctx)) {
                        Ok((ChooseSpec::Tagged(tag), _)) => Some(tag),
                        Ok((ChooseSpec::Object(filter), _)) => {
                            object_filter_as_tagged_reference(&filter)
                        }
                        _ => None,
                    }
                } else {
                    None
                };
                // "Its controller sacrifices it" where "it" is this source
                // (Goblin Ski Patrol): the possessive and the pronoun both name
                // the source, so its current controller is the only player who
                // can sacrifice it. There is no target to read a controller
                // from; the sacrifice needs no separate actor restriction.
                let source_self_reference = matches!(player, PlayerAst::ItsController)
                    && referenced_tag.is_none()
                    && matches!(
                        resolve_target_spec_with_choices(&target, &current_reference_env(ctx)),
                        Ok((ChooseSpec::Source, _))
                    );
                let chooser = match referenced_tag {
                    Some(tag) => PlayerFilter::ControllerOf(crate::target::ObjectRef::tagged(tag)),
                    None => chooser,
                };
                let (effects, mut choices) =
                    compile_tagged_effect_for_target(&target, ctx, "sacrificed", |spec| {
                        let mut spec = sacrifice_incarnation_reference(spec);
                        // "Sacrifice them" (Pull): the plural pronoun names
                        // every member of the referenced target set; keep that
                        // authored surface on the exact-incarnation filter.
                        if filter.has_plural_pronoun_reference_surface()
                            && let ChooseSpec::Object(referenced) = &mut spec
                        {
                            referenced.set_plural_pronoun_reference_surface(true);
                        }
                        // "Sacrifice those tokens" (Force of Rage): the plural
                        // demonstrative names every created token.
                        let authored_tokens = |candidate: &ObjectFilter| {
                            candidate.has_plural_object_noun_surface() && candidate.token
                        };
                        let mut authored = &target;
                        while let TargetAst::WithCount(inner, _)
                        | TargetAst::WithCountValue(inner, _, _) = authored
                        {
                            authored = &**inner;
                        }
                        let plural_tokens = authored_tokens(filter)
                            || matches!(authored, TargetAst::Object(target_filter, ..)
                                if authored_tokens(target_filter));
                        if plural_tokens
                            && let ChooseSpec::Object(referenced) = &mut spec
                        {
                            referenced.token = true;
                            referenced.set_plural_object_noun_surface(true);
                        }
                        let sacrifice = crate::effects::SacrificeTargetEffect::new(spec);
                        Effect::new(if source_self_reference {
                            sacrifice
                        } else {
                            sacrifice.with_player(chooser.clone())
                        })
                    })?;
                ctx.last_player_filter = Some(chooser);
                for choice in subject.into_choices() {
                    push_choice(&mut choices, choice);
                }
                return Ok(Some((effects, choices)));
            }
            let subject = resolve_subject_verb_subject(role, player, ctx, true, true, true)?;
            let chooser = subject.clone_player_filter();
            let target_prelude = subject.target_prelude();
            let refs = current_reference_env(ctx);
            let bare_it_with_source_antecedent =
                crate::reference_helpers::sacrifice_filter_uses_source_antecedent(
                    filter,
                    *one_of_referenced_set,
                    &refs,
                );
            let mut resolved_filter = if bare_it_with_source_antecedent {
                ObjectFilter::source()
            } else {
                match subject.bind_sacrifice_filter(filter, ctx) {
                    Ok(resolved) => resolved,
                    Err(_)
                        if filter.tagged_constraints.len() == 1
                            && filter.tagged_constraints[0].tag.as_str()
                                == crate::tag::CompilerReferenceTag::It.as_str() =>
                    {
                        ObjectFilter::source()
                    }
                    Err(err) => return Err(err),
                }
            };
            if resolved_filter.source {
                if *count != 1 {
                    return Err(CardTextError::ParseError(format!(
                        "source sacrifice only supports count 1 (count: {})",
                        count
                    )));
                }
                if !matches!(chooser, PlayerFilter::You) {
                    return Err(CardTextError::ParseError(
                        "source sacrifice requires source controller chooser".to_string(),
                    ));
                }
                let mut effects = target_prelude;
                let source = resolved_filter
                    .source_surface
                    .clone()
                    .map(|surface| {
                        ChooseSpec::Source.with_surface_hint(
                            crate::target::ChooseSpecSurfaceHint::SourceReference(surface),
                        )
                    })
                    .unwrap_or(ChooseSpec::Source);
                effects.push(Effect::new(crate::effects::SacrificeTargetEffect::new(
                    source,
                )));
                return Ok(Some((effects, subject.into_choices())));
            }
            if !*one_of_referenced_set
                && *count == 1
                && let Some(tag) = object_filter_as_tagged_reference(&resolved_filter)
            {
                let mut effects = target_prelude;
                // "Enchanted permanent's controller sacrifices it": the
                // possessive and the pronoun name the same permanent, so the
                // sacrificing player is that permanent's controller rather
                // than the controller of an older antecedent (the trigger's
                // leaving Aura).
                let chooser = if matches!(player, PlayerAst::ItsController) {
                    PlayerFilter::ControllerOf(crate::target::ObjectRef::tagged(tag.clone()))
                } else {
                    chooser
                };
                // CR 701.21a: the named player sacrifices the referenced
                // permanent only while controlling it.
                // "Sacrifice them": the reference names every member of the
                // antecedent set; keep that plural surface.
                let mut referenced = ObjectFilter::exact_tagged(tag);
                if filter.has_plural_pronoun_reference_surface() {
                    referenced.set_plural_pronoun_reference_surface(true);
                }
                // "Sacrifice those tokens" (Force of Rage): the demonstrative
                // names every created token; keep the plural token noun.
                if filter.has_plural_object_noun_surface() && filter.token {
                    referenced.token = true;
                    referenced.set_plural_object_noun_surface(true);
                }
                effects.push(Effect::new(
                    crate::effects::SacrificeTargetEffect::new(ChooseSpec::Object(referenced))
                        .with_player(chooser.clone()),
                ));
                return Ok(Some((effects, subject.into_choices())));
            }

            if *one_of_referenced_set {
                resolved_filter.set_one_of_tagged_set_surface(true);
            }
            // Use the result tag reference annotation predicted for this
            // sacrifice, so a later "they"/"that player" (bound to that tag)
            // names the tag the choice actually binds (Chain of Vapor).
            let tag = ctx
                .take_reserved_object_result_tag("sacrificed")
                .unwrap_or_else(|| ctx.next_tag("sacrificed"));
            ctx.last_object_tag = Some(tag.clone());
            // CR 701.21a also applies to the selection preceding the
            // sacrifice, including choices inside an opponent iteration.
            if resolved_filter.controller.is_none() {
                resolved_filter.controller = Some(chooser.clone());
            }
            let choose = Effect::choose_objects(
                resolved_filter,
                *count as usize,
                chooser.clone(),
                tag.clone(),
            );
            let sacrifice =
                Effect::sacrifice_player(ObjectFilter::tagged(tag), *count, chooser.clone());
            let mut effects = target_prelude;
            effects.push(choose);
            effects.push(sacrifice);
            Ok((effects, subject.into_choices()))
        }
        SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::SacrificeAll { filter }) => {
            let subject = resolve_subject_verb_subject(role, player, ctx, true, true, true)?;
            let chooser = subject.clone_player_filter();
            let resolved_filter = subject.bind_sacrifice_filter(filter, ctx)?;
            let count = Value::Count(resolved_filter.clone());
            let mut effect = Effect::sacrifice_player(resolved_filter, count, chooser.clone());
            // "Sacrifice any number of creatures. This creature's power
            // becomes the total power of those creatures" (Dracoplasm): a
            // later "those" was annotated against this sacrifice's result
            // tag, so retain exactly the sacrificed set under it.
            if let Some(tag) = ctx.take_reserved_object_result_tag("sacrificed") {
                ctx.last_object_tag = Some(tag.clone());
                let mut tagged = crate::effects::TaggedEffect::new(tag, effect);
                tagged.action = Some(ironsmith_core::PriorEffectAction::Sacrificed);
                effect = Effect::new(tagged);
            }
            let mut effects = subject.target_prelude();
            effects.push(effect);
            Ok((effects, subject.into_choices()))
        }
        _ => return Ok(None),
    };
    let (effects, mut choices) = result?;
    for choice in tap_actor_choices {
        push_choice(&mut choices, choice);
    }
    Ok(Some((effects, choices)))
}

/// "Target opponent exiles a creature they control": an explicitly named
/// actor chooses the non-target object set and exiles it. The pronoun binds to
/// that actor (an alias of the announced target), and the actor makes the
/// choice, mirroring the sacrifice lowering.
fn lower_actor_chosen_exile_target(
    target: &TargetAst,
    face_down: bool,
    role: SubjectRole,
    player: PlayerAst,
    ctx: &mut EffectLoweringContext,
) -> Result<Option<(Vec<Effect>, Vec<ChooseSpec>)>, CardTextError> {
    if !matches!(
        player,
        PlayerAst::That | PlayerAst::Target | PlayerAst::TargetOpponent
    ) {
        return Ok(None);
    }
    let (filter, count, count_value) = match target {
        TargetAst::Object(filter, explicit_target_span, _) if explicit_target_span.is_none() => {
            (filter, ChoiceCount::exactly(1), None)
        }
        TargetAst::WithCount(inner, count) => match inner.as_ref() {
            TargetAst::Object(filter, explicit_target_span, _)
                if explicit_target_span.is_none() =>
            {
                (filter, *count, None)
            }
            _ => return Ok(None),
        },
        // "they exile cards from their hand equal to the difference"
        // (Isildur's Fateful Strike): the named player chooses that many.
        TargetAst::WithCountValue(inner, count, value) => match inner.as_ref() {
            TargetAst::Object(filter, explicit_target_span, _)
                if explicit_target_span.is_none() =>
            {
                (filter, *count, Some(value.clone()))
            }
            _ => return Ok(None),
        },
        _ => return Ok(None),
    };
    if !filter.tagged_constraints.is_empty() || filter.source {
        return Ok(None);
    }
    let count_value = count_value
        .map(|value| resolve_value_it_tag(&value, &current_reference_env(ctx)))
        .transpose()?;

    let subject = resolve_subject_verb_subject(role, player, ctx, true, true, true)?;
    let chooser = subject.clone_player_filter();
    if matches!(chooser, PlayerFilter::IteratedPlayer) {
        // Inside a player loop the generic path already binds the pronoun.
        return Ok(None);
    }
    let mut resolved_filter = resolve_it_tag(filter, &current_reference_env(ctx))?;
    let choice_zone = resolved_filter.ensure_zone(Zone::Battlefield);
    bind_relative_iterated_player_filters_to_chooser(&mut resolved_filter, &chooser);
    if choice_zone == Zone::Battlefield && resolved_filter.controller.is_none() {
        resolved_filter.controller = Some(chooser.clone());
    }

    let mut prelude = subject.target_prelude();
    let (filter_prelude, mut choices) = target_context_prelude_for_filter(&resolved_filter);
    prelude.extend(filter_prelude);
    let tag = reserved_or_next_object_tag(ctx, "exiled");
    let tag_key: TagKey = tag.as_str().into();
    ctx.last_object_tag = Some(tag.clone());
    ctx.last_player_filter = Some(chooser.clone());

    let mut choose =
        crate::effects::ChooseObjectsEffect::new(resolved_filter, count, chooser, tag_key.clone())
            .in_zone(choice_zone)
            .with_count_value_opt(count_value);
    if choice_zone == Zone::Library {
        choose = choose.top_only();
    }
    prelude.push(Effect::new(choose));
    prelude.push(Effect::new(
        crate::effects::ExileEffect::with_spec(ChooseSpec::Tagged(tag_key))
            .with_face_down(face_down),
    ));
    for choice in subject.into_choices() {
        push_choice(&mut choices, choice);
    }
    Ok(Some((prelude, choices)))
}

fn bind_it_characteristic_to_damage_source_subject(value: &Value) -> Value {
    // Only the bare possessive pronoun ("its power"); a definite description
    // ("that creature's power") names its own antecedent.
    let is_it = |spec: &ChooseSpec| {
        matches!(
            spec.base(),
            ChooseSpec::Tagged(tag) if tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str()
        ) && spec.surface_hints().iter().any(|hint| {
            matches!(
                hint,
                crate::target::ChooseSpecSurfaceHint::SourceReference(
                    crate::target::SourceReferenceSurface::ThisPermanentType(text)
                ) if text.eq_ignore_ascii_case("it")
            )
        })
    };
    let source = |spec: &ChooseSpec| {
        ChooseSpec::Source.with_surface_hints(spec.surface_hints().iter().cloned())
    };
    match value {
        Value::SurfaceHinted { value, hints } => Value::SurfaceHinted {
            value: Box::new(bind_it_characteristic_to_damage_source_subject(value)),
            hints: hints.clone(),
        },
        Value::PowerOf(spec) if is_it(spec) => Value::PowerOf(Box::new(source(spec))),
        Value::ToughnessOf(spec) if is_it(spec) => Value::ToughnessOf(Box::new(source(spec))),
        other => other.clone(),
    }
}


fn exact_tap_reference(spec: ChooseSpec) -> ChooseSpec {
    fn exact_filter(mut filter: ObjectFilter) -> ObjectFilter {
        for constraint in &mut filter.tagged_constraints {
            if constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject {
                constraint.relation = crate::filter::TaggedOpbjectRelation::SameObjectId;
            }
        }
        filter.any_of = filter.any_of.clone().into_iter().map(exact_filter).collect();
        filter
    }
    match spec {
        ChooseSpec::Tagged(tag) => ChooseSpec::All(ObjectFilter::exact_tagged(tag)),
        ChooseSpec::Object(filter) => ChooseSpec::Object(exact_filter(filter)),
        ChooseSpec::All(filter) => ChooseSpec::All(exact_filter(filter)),
        ChooseSpec::SurfaceHinted { spec, hints } => ChooseSpec::SurfaceHinted { spec: Box::new(exact_tap_reference(*spec)), hints },
        ChooseSpec::WithCount(spec, count) => ChooseSpec::WithCount(Box::new(exact_tap_reference(*spec)), count),
        ChooseSpec::WithCountValue(spec, count, value) => ChooseSpec::WithCountValue(Box::new(exact_tap_reference(*spec)), count, value),
        // Explicit target declarations keep their normal saved-slot owner.
        other => other,
    }
}
