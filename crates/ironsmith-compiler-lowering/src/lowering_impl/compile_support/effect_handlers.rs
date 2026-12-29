use super::*;
use crate::cards::builders::ConditionalEffectAst;
use crate::cards::builders::CounterActionAst;
use crate::cards::builders::DelayedEffectAst;
use crate::model::ast::TriggerIntroSurfaceAst;
use crate::condition_antecedent::{
    ConditionAntecedentBinding, bind_condition_antecedent_in_effects,
    bind_condition_counter_antecedent_in_effects, bind_condition_it_counter_antecedent_in_effects,
    bind_random_count_condition_antecedent_in_effects, predicate_object_filter_antecedent,
    predicate_source_counter_antecedent,
};

pub fn compile_delayed_trigger_spec(
    trigger: &TriggerSpec,
) -> Result<ironsmith_core::DelayedTriggerSpec, CardTextError> {
    match trigger {
        TriggerSpec::ZoneChange(event) => Ok(
            ironsmith_core::DelayedTriggerSpec::ZoneChange(event.clone()),
        ),
        TriggerSpec::SpellCastThroughPreviousPermission => Ok(ironsmith_core::DelayedTriggerSpec::SpellCastThroughPreviousPermission),
        TriggerSpec::PlayedOrCastThroughPreviousPermission(_) => {
            Ok(ironsmith_core::DelayedTriggerSpec::PlayedOrCastThroughPreviousPermission)
        }
        TriggerSpec::ConditionQualified {
            trigger,
            condition,
            surface,
        } => Ok(ironsmith_core::DelayedTriggerSpec::ConditionQualified {
            trigger: Box::new(compile_delayed_trigger_spec(trigger)?),
            condition: compile_condition_from_predicate_ast(
                condition,
                &mut EffectLoweringContext::new(),
                &None,
            )?,
            surface: surface.clone(),
        }),
        TriggerSpec::WithIntro { trigger, .. } => compile_delayed_trigger_spec(trigger),
        TriggerSpec::BeginningOfUpkeep(player) => Ok(
            ironsmith_core::DelayedTriggerSpec::BeginningOfUpkeep(player.clone()),
        ),
        TriggerSpec::BeginningOfDrawStep(player) => Ok(
            ironsmith_core::DelayedTriggerSpec::BeginningOfDrawStep(player.clone()),
        ),
        TriggerSpec::BeginningOfEndStep(player) => Ok(
            ironsmith_core::DelayedTriggerSpec::BeginningOfEndStep(player.clone()),
        ),
        TriggerSpec::BeginningOfTheEndStep | TriggerSpec::BeginningOfEachPlayersEndStep => Ok(
            ironsmith_core::DelayedTriggerSpec::BeginningOfEndStep(PlayerFilter::Any),
        ),
        TriggerSpec::EndOfCombat => Ok(ironsmith_core::DelayedTriggerSpec::EndOfCombat),
        TriggerSpec::DamagePreventedThisWay { source_filter } => Ok(
            ironsmith_core::DelayedTriggerSpec::DamagePreventedThisWay {
                source_filter: source_filter.clone(),
            },
        ),
        TriggerSpec::BeginningOfCombat(player) => Ok(
            ironsmith_core::DelayedTriggerSpec::BeginningOfCombat(player.clone()),
        ),
        TriggerSpec::BeginningOfAddedCombat => Ok(ironsmith_core::DelayedTriggerSpec::BeginningOfAddedCombat),
        TriggerSpec::BeginningOfPrecombatMain(player) => {
            Ok(ironsmith_core::DelayedTriggerSpec::BeginningOfPrecombatMainPhase(player.clone()))
        }
        TriggerSpec::BeginningOfPostcombatMain { player, .. } => {
            Ok(ironsmith_core::DelayedTriggerSpec::BeginningOfPostcombatMainPhase(player.clone()))
        }
        TriggerSpec::ThisEntersBattlefield { .. } => {
            Ok(ironsmith_core::DelayedTriggerSpec::ThisEntersBattlefield)
        }
        TriggerSpec::ThisEntersBattlefieldWithSurface {
            surface,
            subject_number,
            ..
        } => Ok(
            ironsmith_core::DelayedTriggerSpec::ThisEntersBattlefieldWithSurface {
                surface: surface.clone(),
                subject_number: *subject_number,
            },
        ),
        TriggerSpec::EntersBattlefield {
            filter,
            cause_filter,
            ..
        } => Ok(ironsmith_core::DelayedTriggerSpec::EntersBattlefield {
            filter: filter.clone(),
            cause_filter: cause_filter.clone(),
            count: ironsmith_core::trigger_model::CountMode::One,
            tapped: None,
        }),
        TriggerSpec::EntersBattlefieldOneOrMore {
            filter,
            cause_filter,
            ..
        } => Ok(ironsmith_core::DelayedTriggerSpec::EntersBattlefield {
            filter: filter.clone(),
            cause_filter: cause_filter.clone(),
            count: ironsmith_core::trigger_model::CountMode::OneOrMore,
            tapped: None,
        }),
        TriggerSpec::EntersBattlefieldTapped {
            filter,
            cause_filter,
        } => Ok(ironsmith_core::DelayedTriggerSpec::EntersBattlefield {
            filter: filter.clone(),
            cause_filter: cause_filter.clone(),
            count: ironsmith_core::trigger_model::CountMode::One,
            tapped: Some(true),
        }),
        TriggerSpec::EntersBattlefieldUntapped {
            filter,
            cause_filter,
        } => Ok(ironsmith_core::DelayedTriggerSpec::EntersBattlefield {
            filter: filter.clone(),
            cause_filter: cause_filter.clone(),
            count: ironsmith_core::trigger_model::CountMode::One,
            tapped: Some(false),
        }),
        TriggerSpec::IsDealtDamage(filter) => Ok(
            ironsmith_core::DelayedTriggerSpec::IsDealtDamage(ChooseSpec::Object(filter.clone())),
        ),
        TriggerSpec::IsDealtCombatDamage(filter) => Ok(
            ironsmith_core::DelayedTriggerSpec::IsDealtDamage(ChooseSpec::Object(filter.clone())),
        ),
        TriggerSpec::PutIntoGraveyard(filter) | TriggerSpec::PutIntoGraveyardOneOrMore(filter) => {
            Ok(ironsmith_core::DelayedTriggerSpec::PutIntoGraveyard(
                filter.clone(),
            ))
        }
        TriggerSpec::PutIntoGraveyardFromZone {
            filter,
            from,
            one_or_more,
            cause_filter: None,
        } => Ok(
            ironsmith_core::DelayedTriggerSpec::PutIntoGraveyardFromZone {
                filter: filter.clone(),
                from: *from,
                one_or_more: *one_or_more,
            },
        ),
        TriggerSpec::ThisDies => Ok(ironsmith_core::DelayedTriggerSpec::ThisDies),
        TriggerSpec::ThisLeavesBattlefield | TriggerSpec::ThisLeavesBattlefieldWithSurface(_) => {
            Ok(ironsmith_core::DelayedTriggerSpec::ThisLeavesBattlefield)
        }
        TriggerSpec::ThisAttacksAndIsntBlocked => {
            Ok(ironsmith_core::DelayedTriggerSpec::ThisAttacksAndIsntBlocked)
        }
        TriggerSpec::ThisBlocksObject {
            filter,
            min_blocked_objects,
        } => Ok(ironsmith_core::DelayedTriggerSpec::ThisBlocksObject {
            filter: filter.clone(),
            min_blocked_objects: *min_blocked_objects,
        }),
        TriggerSpec::ThisBecomesBlockedByObject(filter) => {
            Ok(ironsmith_core::DelayedTriggerSpec::ThisBecomesBlockedByObject(filter.clone()))
        }
        TriggerSpec::PlayerAttackDeclaration { attacker, defender, grouping } => Ok(
            ironsmith_core::DelayedTriggerSpec::PlayerAttackDeclaration {
                attacker: attacker.clone(),
                defender: defender.clone(),
                grouping: *grouping,
            },
        ),
        TriggerSpec::Attacks(filter) => {
            Ok(ironsmith_core::DelayedTriggerSpec::Attacks(filter.clone()))
        }
        TriggerSpec::AttacksYouOrPlaneswalkerYouControl(filter) => Ok(
            ironsmith_core::DelayedTriggerSpec::AttacksYou(filter.clone()),
        ),
        TriggerSpec::PlayerTapsForMana { player, filter } => {
            Ok(ironsmith_core::DelayedTriggerSpec::PlayerTapsForMana {
                player: player.clone(),
                filter: filter.clone(),
            })
        }
        TriggerSpec::AttacksAndIsntBlocked(filter) => Ok(
            ironsmith_core::DelayedTriggerSpec::AttacksAndIsntBlocked(filter.clone()),
        ),
        TriggerSpec::AttacksOneOrMore(filter) => Ok(
            ironsmith_core::DelayedTriggerSpec::AttacksOneOrMore(filter.clone()),
        ),
        TriggerSpec::Blocks(filter) => {
            Ok(ironsmith_core::DelayedTriggerSpec::Blocks(filter.clone()))
        }
        TriggerSpec::BlocksOneOrMore(filter) => Ok(
            ironsmith_core::DelayedTriggerSpec::BlocksOneOrMore(filter.clone()),
        ),
        TriggerSpec::BecomesBlocked(filter) => Ok(
            ironsmith_core::DelayedTriggerSpec::BecomesBlocked(filter.clone()),
        ),
        TriggerSpec::LeavesBattlefield(filter) => Ok(
            ironsmith_core::DelayedTriggerSpec::LeavesBattlefield(filter.clone()),
        ),
        TriggerSpec::Dies(filter) | TriggerSpec::DiesOneOrMore(filter) => {
            Ok(ironsmith_core::DelayedTriggerSpec::Dies(filter.clone()))
        }
        TriggerSpec::ControlChanged(trigger) => Ok(
            ironsmith_core::DelayedTriggerSpec::ControlChanged(trigger.clone()),
        ),
        TriggerSpec::ThisBecomesUntapped => Ok(
            ironsmith_core::DelayedTriggerSpec::PermanentBecomesUntapped {
                filter: ObjectFilter::source(),
            },
        ),
        TriggerSpec::PermanentBecomesUntapped {
            filter,
            one_or_more: false,
        } => Ok(
            ironsmith_core::DelayedTriggerSpec::PermanentBecomesUntapped {
                filter: filter.clone(),
            },
        ),
        TriggerSpec::PermanentBecomesTapped(filter) => Ok(
            ironsmith_core::DelayedTriggerSpec::PermanentBecomesTapped(filter.clone()),
        ),
        TriggerSpec::DealsCombatDamage(filter) => Ok(
            ironsmith_core::DelayedTriggerSpec::DealsCombatDamage(filter.clone()),
        ),
        TriggerSpec::DealsCombatDamageTo { source, target } => {
            Ok(ironsmith_core::DelayedTriggerSpec::DealsCombatDamageTo {
                source: source.clone(),
                target: target.clone(),
            })
        }
        TriggerSpec::DealsCombatDamageToPlayer { source, player } => Ok(
            ironsmith_core::DelayedTriggerSpec::DealsCombatDamageToPlayer {
                source: source.clone(),
                player: player.clone(),
            },
        ),
        TriggerSpec::DealsCombatDamageToPlayerOneOrMore {
            source,
            player,
            each_damaged_player,
            per_source_controller,
            recipient_passive,
            during_your_turn,
            object_recipient: None,
        } => Ok(
            ironsmith_core::DelayedTriggerSpec::DealsCombatDamageToPlayerOneOrMore {
                source: source.clone(),
                player: player.clone(),
                each_damaged_player: *each_damaged_player,
                per_source_controller: *per_source_controller,
                recipient_passive: *recipient_passive,
                during_your_turn: *during_your_turn,
            },
        ),
        TriggerSpec::SpellCast {
            filter,
            mana_source_filter,
            caster,
            timing,
            during_turn,
            min_spells_this_turn,
            exact_spells_this_turn,
            from_not_hand,
        } => {
            if mana_source_filter.is_some() {
                return Err(CardTextError::InvariantViolation(
                    "delayed spell-cast triggers do not yet carry mana-source provenance"
                        .to_string(),
                ));
            }
            Ok(ironsmith_core::DelayedTriggerSpec::SpellCast {
                filter: filter.clone(),
                caster: caster.clone(),
                timing: *timing,
                during_turn: during_turn.clone(),
                min_spells_this_turn: *min_spells_this_turn,
                exact_spells_this_turn: *exact_spells_this_turn,
                from_not_hand: *from_not_hand,
                first_spell_of_game: false,
            })
        }
        TriggerSpec::BeginningOfMainPhase { player, .. } => Ok(
            ironsmith_core::DelayedTriggerSpec::BeginningOfMainPhase(player.clone()),
        ),
        TriggerSpec::PlayerPlaysLand { player, filter } => {
            Ok(ironsmith_core::DelayedTriggerSpec::PlayerPlaysLand {
                player: player.clone(),
                filter: filter.clone(),
            })
        }
        TriggerSpec::YouGainLife => Ok(ironsmith_core::DelayedTriggerSpec::LifeChanged {
            player: PlayerFilter::You,
            gained: true,
            during_turn: None,
        }),
        TriggerSpec::YouGainLifeDuringTurn(turn) => {
            Ok(ironsmith_core::DelayedTriggerSpec::LifeChanged {
                player: PlayerFilter::You,
                gained: true,
                during_turn: Some(turn.clone()),
            })
        }
        TriggerSpec::PlayerGainsLife {
            player,
            during_turn,
        } => Ok(ironsmith_core::DelayedTriggerSpec::LifeChanged {
            player: player.clone(),
            gained: true,
            during_turn: during_turn.clone(),
        }),
        TriggerSpec::PlayerLosesLife(player) => {
            Ok(ironsmith_core::DelayedTriggerSpec::LifeChanged {
                player: player.clone(),
                gained: false,
                during_turn: None,
            })
        }
        TriggerSpec::PlayerLosesLifeDuringTurn {
            player,
            during_turn,
        } => Ok(ironsmith_core::DelayedTriggerSpec::LifeChanged {
            player: player.clone(),
            gained: false,
            during_turn: Some(during_turn.clone()),
        }),
        TriggerSpec::YouDrawCard => Ok(ironsmith_core::DelayedTriggerSpec::PlayerDrawsCard(
            PlayerFilter::You,
        )),
        TriggerSpec::PlayerDiscardsCard {
            player,
            filter,
            cause_controller,
            effect_like_only,
            one_or_more,
        } => Ok(ironsmith_core::DelayedTriggerSpec::PlayerDiscardsCard {
            player: player.clone(),
            filter: filter.clone(),
            cause_controller: cause_controller.clone(),
            effect_like_only: *effect_like_only,
            one_or_more: *one_or_more,
        }),
        TriggerSpec::PlayerDrawsCard(player) => Ok(
            ironsmith_core::DelayedTriggerSpec::PlayerDrawsCard(player.clone()),
        ),
        TriggerSpec::AbilityActivated {
            activator,
            filter,
            non_mana_only,
            loyalty_only,
            activation_cost_has_tap,
        } => Ok(ironsmith_core::DelayedTriggerSpec::AbilityActivated {
            activator: activator.clone(),
            filter: filter.clone(),
            non_mana_only: *non_mana_only,
            loyalty_only: *loyalty_only,
            activation_cost_has_tap: *activation_cost_has_tap,
        }),
        TriggerSpec::DealsDamage { source, .. } => {
            Ok(ironsmith_core::DelayedTriggerSpec::DealsDamage {
                source: source.clone(),
            })
        }
        TriggerSpec::DealsDamageTo { source, target, .. } => {
            Ok(ironsmith_core::DelayedTriggerSpec::DealsDamageTo {
                source: source.clone(),
                target: target.clone(),
            })
        }
        TriggerSpec::AttacksAlone(filter) => Ok(
            ironsmith_core::DelayedTriggerSpec::AttacksAlone(filter.clone()),
        ),
        // "Whenever a creature you control deals damage to an opponent this
        // turn" (An Invitation to High Rollers).
        TriggerSpec::DealsDamageToPlayer { source, player, damaged_player_one_or_more: false, .. } => Ok(
            ironsmith_core::DelayedTriggerSpec::DealsDamageToPlayer {
                source: source.clone(),
                player: player.clone(),
            },
        ),
        // "Until end of turn, whenever Lyra deals combat damage to a player":
        // an unwatched registration matches against its ability source, so
        // the source filter names the permanent that created it.
        TriggerSpec::ThisDealsCombatDamageToPlayer { player, .. } => Ok(
            ironsmith_core::DelayedTriggerSpec::DealsCombatDamageToPlayer {
                source: ObjectFilter::source(),
                player: player.clone(),
            },
        ),
        TriggerSpec::PlayerLosesGame(player) => Ok(
            ironsmith_core::DelayedTriggerSpec::PlayerLosesGame(player.clone()),
        ),
        TriggerSpec::KeywordAction { action, player, source_filter, during_your_turn } =>
            Ok(ironsmith_core::DelayedTriggerSpec::KeywordAction {
                action: *action, player: player.clone(), source_filter: source_filter.clone(),
                during_your_turn: *during_your_turn,
            }),
        TriggerSpec::Either(left, right) => Ok(ironsmith_core::DelayedTriggerSpec::Either(
            Box::new(compile_delayed_trigger_spec(left)?),
            Box::new(compile_delayed_trigger_spec(right)?),
        )),
        other => Err(CardTextError::ParseError(format!(
            "unsupported delayed trigger spec: {other:?}"
        ))),
    }
}

/// Turn an authored entry-time counter on the next creature spell into a
/// replacement tied to that spell's stable identity. A counter put directly
/// on the stack object would be cleared by the later zone change and is not
/// equivalent to "that creature enters with an additional counter."
fn fuse_next_cast_entry_counter_body(
    trigger: &TriggerSpec,
    one_shot: bool,
    effects: &mut [Effect],
) {
    let TriggerSpec::SpellCast {
        filter: Some(spell_filter),
        mana_source_filter: None,
        caster: PlayerFilter::You,
        timing: None,
        during_turn: None,
        min_spells_this_turn: None,
        exact_spells_this_turn: None,
        from_not_hand: false,
    } = trigger
    else {
        return;
    };
    if !one_shot
        || spell_filter.zone != Some(Zone::Stack)
        || spell_filter.stack_kind != Some(crate::filter::StackObjectKind::Spell)
        || !spell_filter
            .card_types
            .contains(&crate::types::CardType::Creature)
    {
        return;
    }
    let [tag_effect, counter_effect] = effects else {
        return;
    };
    let Some(tag_triggering) =
        tag_effect.downcast_ref::<crate::effects::TagTriggeringObjectEffect>()
    else {
        return;
    };
    let Some(counter) = counter_effect.downcast_ref::<crate::effects::PutCountersEffect>() else {
        return;
    };
    if counter.distributed
        || counter.target_count.is_some()
        || !counter
            .amount
            .has_surface_hint(ironsmith_core::ValueSurfaceHint::InlineBattlefieldEntryCounter)
        || !counter
            .amount
            .has_surface_hint(ironsmith_core::ValueSurfaceHint::AdditionalEntryCounter)
        || !matches!(
            counter.target.base(),
            ChooseSpec::Tagged(tag) if tag == &tag_triggering.tag
        )
    {
        return;
    }

    let mut entry_filter = spell_filter.clone();
    entry_filter.zone = Some(Zone::Battlefield);
    entry_filter.stack_kind = None;
    entry_filter.has_mana_cost = false;
    let replacement = crate::effects::RegisterNextBatchEnterWithCountersEffect::new(
        entry_filter,
        counter.counter_type,
        counter.amount.clone(),
    )
    .same_stable_id_as_tag(tag_triggering.tag.clone());
    *counter_effect = Effect::new(replacement);
}

/// Delayed events whose own object a demonstrative in the delayed body cannot
/// name: the source itself ("When this artifact leaves the battlefield this
/// turn, destroy that creature") or a whole attack by a player ("Whenever you
/// attack this turn, Jaya deals damage ... to that creature").
fn delayed_trigger_event_object_is_source(trigger: &TriggerSpec) -> bool {
    matches!(
        trigger_without_intro(trigger),
        TriggerSpec::ThisLeavesBattlefield
            | TriggerSpec::ThisLeavesBattlefieldWithSurface(_)
            | TriggerSpec::ThisDies
            | TriggerSpec::ThisDiesOrIsExiled
            | TriggerSpec::ThisDiesOrIsExiledWithSurface(_)
            | TriggerSpec::AttacksOneOrMore(_)
            | TriggerSpec::PlayerAttacksOneOrMore { .. }
            | TriggerSpec::PlayerAttackDeclaration { .. }
    )
}

/// A delayed body that measures the registering instruction's result ("for
/// each creature card put into your graveyard this way") reads that result's
/// tagged objects through the registration alias. Bind the alias to the
/// result tag current where the delayed trigger is scheduled; the delayed
/// trigger captures that tag's objects when it is registered.
fn delayed_registration_result_imports(
    effects: &[EffectAst],
    ctx: &EffectLoweringContext,
) -> Option<ReferenceImports> {
    use ironsmith_core::tag::TagKeyWalk;
    let alias = crate::reference_helpers::DELAYED_REGISTRATION_RESULT_ALIAS;
    let mut references_alias = false;
    for effect in effects {
        effect.for_each_tag_key(&mut |key| {
            references_alias |= key.as_str() == alias;
        });
    }
    if !references_alias {
        return None;
    }
    let result_tag = ctx.last_object_tag.clone()?;
    Some(ReferenceImports {
        snapshot_bindings: vec![(TagKey::from(alias), result_tag.into())].into(),
        ..Default::default()
    })
}

fn compile_delayed_effects_preserving_outer_context(
    effects: &[EffectAst],
    ctx: &mut EffectLoweringContext,
) -> Result<(Vec<Effect>, Vec<ChooseSpec>), CardTextError> {
    compile_delayed_effects_preserving_outer_context_with_event_value(effects, ctx, false)
}

fn compile_delayed_effects_preserving_outer_context_with_event_value(
    effects: &[EffectAst],
    ctx: &mut EffectLoweringContext,
    allow_event_value: bool,
) -> Result<(Vec<Effect>, Vec<ChooseSpec>), CardTextError> {
    let saved_frame = ctx.lowering_frame();
    let mut delayed_frame = saved_frame.clone();
    delayed_frame.last_effect_id = None;
    delayed_frame.allow_life_event_value = allow_event_value;
    let mut id_gen = ctx.id_gen_context();
    let (compiled, _delayed_choices, _delayed_frame) =
        compile_effects_with_explicit_frame(effects, &mut id_gen, delayed_frame)?;
    // A delayed ability chooses its own targets when it is put on the stack.
    // Its body can read the registering ability's references, but new targets
    // and references inside that body must not escape into the outer ability.
    ctx.apply_id_gen_context(id_gen);
    ctx.apply_lowering_frame(saved_frame);
    let compiled = rebind_registering_player_or_planeswalker_target(compiled);
    Ok((compiled, Vec::new()))
}

/// "It deals an additional 3 damage to that player or planeswalker at the
/// beginning of your next upkeep step" (Quenchable Fire): inside a delayed
/// ability, "that player or planeswalker" names the registering ability's
/// own target, which the registration carries as `targeted_0` (a
/// planeswalker) or the delayed target-player tag (a player). It is a
/// reference, not a new target announced for the delayed ability.
fn rebind_registering_player_or_planeswalker_target(effects: Vec<Effect>) -> Vec<Effect> {
    fn is_back_reference(spec: &ChooseSpec) -> bool {
        matches!(
            spec.base(),
            ChooseSpec::PlayerOrPlaneswalker(PlayerFilter::TargetPlayerOrControllerOfTarget)
        )
    }
    fn reference() -> ChooseSpec {
        let mut planeswalker = ObjectFilter::default().with_type(crate::types::CardType::Planeswalker);
        planeswalker.zone = Some(Zone::Battlefield);
        planeswalker.tagged_constraints.push(crate::filter::TaggedObjectConstraint {
            tag: crate::tag::CompilerReferenceTag::Targeted0.key(),
            relation: TaggedOpbjectRelation::IsTaggedObject,
        });
        ChooseSpec::ObjectOrPlayer(
            planeswalker,
            PlayerFilter::TaggedPlayer(ironsmith_core::tag::DELAYED_TARGET_PLAYERS_TAG.into()),
        )
    }
    fn rewrite(effect: Effect) -> Option<Effect> {
        if let Some(target_only) = effect.downcast_ref::<crate::effects::TargetOnlyEffect>()
            && is_back_reference(&target_only.target)
        {
            return None;
        }
        if let Some(damage) = effect.downcast_ref::<crate::effects::DealDamageEffect>()
            && is_back_reference(&damage.target)
        {
            let mut damage = damage.clone();
            damage.target = reference();
            return Some(Effect::new(damage));
        }
        if let Some(with_source) = effect.downcast_ref::<crate::effects::ExecuteWithSourceEffect>() {
            let inner = rewrite((*with_source.effect).clone())?;
            let mut with_source = with_source.clone();
            with_source.effect = Box::new(inner);
            return Some(Effect::new(with_source));
        }
        if let Some(tagged) = effect.downcast_ref::<crate::effects::TaggedEffect>() {
            let inner = rewrite((*tagged.effect).clone())?;
            return Some(Effect::new(tagged.with_effect(inner)));
        }
        Some(effect)
    }
    let references_original = effects.iter().any(|effect| {
        effect
            .downcast_ref::<crate::effects::TargetOnlyEffect>()
            .is_some_and(|target_only| is_back_reference(&target_only.target))
    });
    if !references_original {
        // "... unless that player or that planeswalker's controller pays {U}
        // before that step": the punisher wraps the delayed body.
        return effects
            .into_iter()
            .map(|effect| {
                if let Some(unless) = effect.downcast_ref::<crate::effects::UnlessPaysEffect<Effect>>() {
                    let mut unless = unless.clone();
                    unless.effects =
                        rebind_registering_player_or_planeswalker_target(unless.effects);
                    Effect::new(unless)
                } else {
                    effect
                }
            })
            .collect();
    }
    effects.into_iter().filter_map(rewrite).collect()
}

/// A next-end-step payload can consume the amount actually prevented by the
/// shield registered immediately before it. Reference resolution first pins
/// the authored "prevented this way" metric to that producer so unrelated
/// results cannot capture it. The delayed trigger then supplies the shield's
/// accumulated amount as its event value when it resolves.
fn effect_has_put_counters(effect: &EffectAst) -> bool {
    if matches!(
        effect,
        EffectAst::SubjectVerb(subject_verb)
            if matches!(
                subject_verb.action,
                SubjectVerbActionAst::Counters(CounterActionAst::PutCounters { .. })
            )
    ) {
        return true;
    }
    let mut found = false;
    for_each_nested_effects(effect, false, |nested| {
        found |= nested.iter().any(effect_has_put_counters);
    });
    found
}

fn bind_event_amount_value(value: &Value, count: &Value) -> Option<Value> {
    match value {
        // Neither a triggering amount nor an outer instruction's outcome is
        // available to a delayed ability when it resolves.
        Value::EventValue(EventValueSpec::Amount) | Value::EffectValue(_) => Some(count.clone()),
        Value::SurfaceHinted { value, hints } => Some(Value::SurfaceHinted {
            value: Box::new(bind_event_amount_value(value, count)?),
            hints: hints.clone(),
        }),
        _ => None,
    }
}

/// Re-point a delayed body's bare "that many" (no triggering amount exists
/// for a phase trigger) at the scheduling instruction's tagged objects.
fn bind_delayed_event_amount(effect: &Effect, count: &Value) -> Effect {
    if let Some(sequence) = effect.downcast_ref::<crate::effects::SequenceEffect>() {
        let mut sequence = sequence.clone();
        sequence.effects = sequence
            .effects
            .iter()
            .map(|child| bind_delayed_event_amount(child, count))
            .collect();
        return Effect::new(sequence);
    }
    if let Some(consult) = effect.downcast_ref::<crate::effects::ConsultTopOfLibraryEffect>()
        && let crate::effects::ConsultTopOfLibraryStopRule::MatchCount(value) = &consult.stop_rule
        && let Some(bound) = bind_event_amount_value(value, count)
    {
        let mut consult = consult.clone();
        consult.stop_rule = crate::effects::ConsultTopOfLibraryStopRule::MatchCount(bound);
        return Effect::new(consult);
    }
    effect.clone()
}

fn replace_delayed_prior_prevention_amounts(effect: &mut EffectAst) {
    if let EffectAst::SubjectVerb(subject_verb) = effect
        && let SubjectVerbActionAst::Counters(CounterActionAst::PutCounters { count, .. }) =
            &mut subject_verb.action
        && matches!(
            count.unhinted(),
            Value::PendingPriorEffectMetric(query) | Value::PriorEffectMetric { query, .. }
                if query.action == Some(ironsmith_core::PriorEffectAction::Prevented)
        )
    {
        let hints = count.surface_hints().to_vec();
        *count = Value::EventValue(EventValueSpec::Amount).with_surface_hints(hints);
    }
    for_each_nested_effects_mut(effect, false, |nested| {
        for nested_effect in nested {
            replace_delayed_prior_prevention_amounts(nested_effect);
        }
    });
}

fn split_delayed_prepayment(
    effects: Vec<Effect>,
) -> (Vec<Effect>, Option<(PlayerFilter, crate::cost::TotalCost)>) {
    let [effect] = effects.as_slice() else {
        return (effects, None);
    };
    let Some(unless) = effect.downcast_ref::<crate::effects::UnlessPaysEffect<Effect>>() else {
        return (effects, None);
    };
    if unless.leading_surface || !unless.before_delayed_step {
        return (effects, None);
    }
    (
        unless.effects.clone(),
        Some((unless.player.clone(), unless.cost.clone())),
    )
}

fn set_filter_tag_relation(
    filter: &mut ObjectFilter,
    tag: &str,
    from: TaggedOpbjectRelation,
    to: TaggedOpbjectRelation,
) {
    for constraint in &mut filter.tagged_constraints {
        if constraint.tag.as_str() == tag && constraint.relation == from {
            constraint.relation = to;
        }
    }
}

fn set_choose_spec_tag_relation(
    spec: &mut ChooseSpec,
    tag: &str,
    from: TaggedOpbjectRelation,
    to: TaggedOpbjectRelation,
) {
    match spec {
        ChooseSpec::SurfaceHinted { spec, .. }
        | ChooseSpec::Target(spec)
        | ChooseSpec::WithCount(spec, _)
        | ChooseSpec::WithCountValue(spec, _, _) => {
            set_choose_spec_tag_relation(spec, tag, from, to);
        }
        ChooseSpec::Object(filter) | ChooseSpec::All(filter) => {
            set_filter_tag_relation(filter, tag, from, to);
        }
        // "If it's paired with a creature, that creature also gets +2/+2"
        // (Joint Assault): a direct reference to the tagged object becomes
        // the object standing in the new relation to it (its partner).
        ChooseSpec::Tagged(found)
            if found.as_str() == tag
                && from == TaggedOpbjectRelation::IsTaggedObject
                && to == TaggedOpbjectRelation::SoulbondPartnerOfTagged =>
        {
            let mut filter = ObjectFilter::default().in_zone(Zone::Battlefield);
            filter.tagged_constraints.push(crate::filter::TaggedObjectConstraint {
                tag: found.clone(),
                relation: to,
            });
            *spec = ChooseSpec::Object(filter);
        }
        _ => {}
    }
}

fn set_effect_tag_relation(
    effect: Effect,
    tag: &str,
    from: TaggedOpbjectRelation,
    to: TaggedOpbjectRelation,
) -> Effect {
    if let Some(tagged) = effect.downcast_ref::<crate::effects::TaggedEffect>() {
        return Effect::new(tagged.with_effect(set_effect_tag_relation(
            (*tagged.effect).clone(),
            tag,
            from,
            to,
        )));
    }

    if let Some(conditional) = effect.downcast_ref::<crate::effects::ConditionalEffect>() {
        return Effect::new(
            crate::effects::ConditionalEffect::new(
                conditional.condition.clone(),
                set_effects_tag_relation(conditional.if_true.clone(), tag, from, to),
                set_effects_tag_relation(conditional.if_false.clone(), tag, from, to),
            )
            .with_surface(conditional.surface),
        );
    }

    if let Some(apply) = effect.downcast_ref::<crate::effects::ApplyContinuousEffect>() {
        let mut rewritten = apply.clone();
        if let crate::continuous::EffectTarget::Filter(filter) = &mut rewritten.target {
            set_filter_tag_relation(filter, tag, from, to);
        }
        if let Some(spec) = &mut rewritten.target_spec {
            set_choose_spec_tag_relation(spec, tag, from, to);
        }
        return Effect::new(rewritten);
    }

    effect
}

fn set_effects_tag_relation(
    effects: Vec<Effect>,
    tag: &str,
    from: TaggedOpbjectRelation,
    to: TaggedOpbjectRelation,
) -> Vec<Effect> {
    effects
        .into_iter()
        .map(|effect| set_effect_tag_relation(effect, tag, from, to))
        .collect()
}

/// "the creature an opponent controls" as a delayed-trigger subject: a
/// definite description that carries a controller or owner restriction
/// describes which announced target it names, rather than repeating the
/// most recent object result ("that creature").
fn definite_description_of_announced_target(filter: &ObjectFilter) -> bool {
    filter.demonstrative_antecedent_surface().is_some()
        && filter.tagged_constraints.is_empty()
        && !filter.source
        && (filter.controller.is_some() || filter.owner.is_some())
}

fn trigger_without_intro(trigger: &TriggerSpec) -> &TriggerSpec {
    match trigger {
        TriggerSpec::WithIntro { trigger, .. } => trigger_without_intro(trigger),
        trigger => trigger,
    }
}

fn apply_delayed_trigger_duration(
    delayed: crate::effects::ScheduleDelayedTriggerEffect,
    duration: &Until,
) -> Result<crate::effects::ScheduleDelayedTriggerEffect, CardTextError> {
    match duration {
        Until::Forever => Ok(delayed),
        Until::EndOfTurn => Ok(delayed.until_end_of_turn()),
        Until::EndOfCombat => Ok(delayed.until_end_of_combat()),
        Until::YourNextTurn => Ok(delayed.until_controller_next_turn()),
        Until::YourNextTurnEnd => Ok(delayed.until_controller_next_turn_end()),
        Until::SourceUntaps => Ok(delayed.until_source_untaps()),
        Until::PlayersNextTurnEnd { player } => Ok(delayed
            .until_controller_next_turn_end()
            .with_duration_player(player.clone())),
        other => Err(CardTextError::ParseError(format!(
            "unsupported delayed-trigger duration: {other:?}"
        ))),
    }
}

/// "whenever you play a land or cast a spell this way": the played land or
/// cast spell must be one of the cards the scheduling instruction made
/// playable. Bind that prior-object reference before the delayed trigger is
/// registered; the trigger captures the tagged cards it names.
fn resolve_play_or_cast_trigger_references(
    trigger: &TriggerSpec,
    refs: &ReferenceEnv,
) -> Result<TriggerSpec, CardTextError> {
    fn references_it(filter: &ObjectFilter) -> bool {
        filter.tagged_constraints.iter().any(|constraint| {
            constraint.tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str()
        })
    }
    Ok(match trigger {
        TriggerSpec::WithIntro { intro, trigger } => TriggerSpec::WithIntro {
            intro: intro.clone(),
            trigger: Box::new(resolve_play_or_cast_trigger_references(trigger, refs)?),
        },
        TriggerSpec::Either(left, right) => TriggerSpec::Either(
            Box::new(resolve_play_or_cast_trigger_references(left, refs)?),
            Box::new(resolve_play_or_cast_trigger_references(right, refs)?),
        ),
        TriggerSpec::AnyOf(triggers) => TriggerSpec::AnyOf(
            triggers
                .iter()
                .map(|trigger| resolve_play_or_cast_trigger_references(trigger, refs))
                .collect::<Result<Vec<_>, _>>()?,
        ),
        TriggerSpec::ControlChanged(control) if references_it(&control.filter) => {
            let mut control = control.clone();
            control.filter = resolve_it_tag(&control.filter, refs)?;
            TriggerSpec::ControlChanged(control)
        }
        TriggerSpec::PlayerPlaysLand { player, filter } if references_it(filter) => {
            TriggerSpec::PlayerPlaysLand {
                player: player.clone(),
                filter: resolve_it_tag(filter, refs)?,
            }
        }
        TriggerSpec::SpellCast {
            filter: Some(filter),
            ..
        } if references_it(filter) => {
            let mut resolved = trigger.clone();
            if let TriggerSpec::SpellCast {
                filter: Some(filter),
                ..
            } = &mut resolved
            {
                *filter = resolve_it_tag(filter, refs)?;
            }
            resolved
        }
        trigger => trigger.clone(),
    })
}

fn compile_duration_scoped_delayed_trigger(
    trigger: &TriggerSpec,
    effects: &[EffectAst],
    one_shot: bool,
    duration: &Until,
    either_of_watched_objects: bool,
    while_any_tagged_object_in_zone: Option<(&TagKey, Zone)>,
    ctx: &mut EffectLoweringContext,
) -> Result<crate::effects::ScheduleDelayedTriggerEffect, CardTextError> {
    // "Until end of turn, whenever you play a land or cast a spell this way,
    // ..." (Apple of Eden): the body keeps the play-or-cast event's
    // references; the matcher is linked to the exact preceding play grants.
    if let TriggerSpec::PlayedOrCastThroughPreviousPermission(event) =
        trigger_without_intro(trigger)
    {
        let mut schedule = compile_duration_scoped_delayed_trigger(
            event,
            effects,
            one_shot,
            duration,
            either_of_watched_objects,
            while_any_tagged_object_in_zone,
            ctx,
        )?;
        schedule.trigger = ironsmith_core::DelayedTriggerSpec::PlayedOrCastThroughPreviousPermission;
        return Ok(schedule);
    }
    if let TriggerSpec::ConditionQualified {
        trigger,
        condition,
        surface,
    } = trigger_without_intro(trigger)
    {
        let mut schedule = compile_duration_scoped_delayed_trigger(
            trigger,
            effects,
            one_shot,
            duration,
            either_of_watched_objects,
            while_any_tagged_object_in_zone,
            ctx,
        )?;
        schedule.trigger = ironsmith_core::DelayedTriggerSpec::ConditionQualified {
            trigger: Box::new(schedule.trigger),
            condition: compile_condition_from_predicate_ast(condition, ctx, &None)?,
            surface: surface.clone(),
        };
        return Ok(schedule);
    }
    // A delayed trigger whose event names its own untagged object ("whenever
    // a creature becomes tapped, destroy it") supplies the antecedent for its
    // body. Only a trigger that watches a prior object ("whenever that
    // creature ...") or has no event object inherits the scheduling
    // instruction's object antecedent.
    // "whenever you play a land or cast a spell this way, its owner draws a
    // card" (Apple of Eden): each branch's played/cast object is the body's
    // antecedent.
    fn event_object_trigger_supplies_own_object(trigger: &TriggerSpec) -> bool {
        match trigger {
            TriggerSpec::Either(left, right) => {
                event_object_trigger_supplies_own_object(left)
                    && event_object_trigger_supplies_own_object(right)
            }
            TriggerSpec::AnyOf(triggers) => {
                !triggers.is_empty()
                    && triggers
                        .iter()
                        .all(event_object_trigger_supplies_own_object)
            }
            // A cast spell or a played land is always a new object of its
            // own event; a tagged constraint ("... this way") only restricts
            // which cards qualify and never makes it a watched prior object.
            TriggerSpec::SpellCast { filter, .. } => {
                filter.as_ref().is_none_or(|filter| !filter.source)
            }
            TriggerSpec::PlayerPlaysLand { filter, .. } => !filter.source,
            _ => false,
        }
    }
    let trigger_supplies_own_object = matches!(
        trigger_without_intro(trigger),
        TriggerSpec::Either(..) | TriggerSpec::AnyOf(..)
    ) && event_object_trigger_supplies_own_object(
        trigger_without_intro(trigger),
    ) || {
        let event_filter = match trigger_without_intro(trigger) {
            TriggerSpec::PermanentBecomesTapped(filter)
            | TriggerSpec::Dies(filter)
            | TriggerSpec::Attacks(filter)
            | TriggerSpec::AttacksAndIsntBlocked(filter)
            | TriggerSpec::DealsCombatDamage(filter)
            | TriggerSpec::IsDealtDamage(filter)
            | TriggerSpec::IsDealtCombatDamage(filter)
            | TriggerSpec::LeavesBattlefield(filter)
            | TriggerSpec::Blocks(filter)
            | TriggerSpec::BecomesBlocked(filter)
            | TriggerSpec::PutIntoGraveyard(filter)
            | TriggerSpec::DealsCombatDamageToPlayer { source: filter, .. }
            | TriggerSpec::EntersBattlefield { filter, .. } => Some(filter),
            _ => None,
        };
        event_filter.is_some_and(|filter| {
            let mut references_tag = false;
            ironsmith_core::tag::TagKeyWalk::for_each_tag_key(filter, &mut |_| {
                references_tag = true
            });
            !filter.source && !references_tag
        })
    };
    // "When that creature dies, if it has an egg counter on it, ..." (Xira):
    // the dying object is the event's own object, so the body's "it" names
    // it as it last existed on the battlefield (CR 603.10a), not the
    // scheduling instruction's earlier snapshot of it.
    let trigger_supplies_own_object = trigger_supplies_own_object
        || matches!(trigger_without_intro(trigger), TriggerSpec::Dies(_));
    let lowered = compile_trigger_effects_with_imports(
        Some(trigger),
        effects,
        &ReferenceImports {
            // A named duration's actor was fixed at registration. "That
            // player" in its delayed body must not alias the controller
            // of the outer triggering object (e.g. the attacker).
            last_player_filter: match trigger_without_intro(trigger) {
                TriggerSpec::SpellCast { caster: actor @ PlayerFilter::TaggedPlayer(_), .. } =>
                    Some(actor.clone()),
                _ => None,
            },
            last_object_tag: if trigger_supplies_own_object {
                None
            } else {
                ctx.last_object_tag.clone()
            },
            ..Default::default()
        },
    )?;
    let mut delayed_effects = lowered.effects.into_iter().collect::<Vec<_>>();
    // "Exile that creature. When this leaves, return that card": the
    // captured entrant and the delayed event would both use "triggering".
    // Keep the captured card instead of rebinding it to the departing source.
    if matches!(trigger_without_intro(trigger),
        TriggerSpec::ThisLeavesBattlefield | TriggerSpec::ThisLeavesBattlefieldWithSurface(_))
        && let [prelude, movement] = delayed_effects.as_slice()
        && let Some(bind) = prelude.downcast_ref::<crate::effects::TagTriggeringObjectEffect>()
        && let Some(movement) = movement.downcast_ref::<crate::effects::MoveToZoneEffect>()
        && movement.zone == Zone::Battlefield
        && matches!(movement.target.base(), ChooseSpec::Tagged(tag) if tag == &bind.tag)
    {
        delayed_effects.remove(0);
    }
    let refs = current_reference_env(ctx);
    let mut watched_tag = None;
    let mut watched_filter = None;
    fn watches_ability_source(trigger: &TriggerSpec) -> bool {
        match trigger_without_intro(trigger) {
            TriggerSpec::ThisBecomesUntapped => true,
            // "When Tawnos's Coffin leaves the battlefield or becomes
            // untapped": the leave arm watches the registering incarnation;
            // its current-object fallback is already the graveyard card.
            TriggerSpec::ThisLeavesBattlefield
            | TriggerSpec::ThisLeavesBattlefieldWithSurface(_) => true,
            TriggerSpec::PermanentBecomesUntapped { filter, .. } => filter.source,
            TriggerSpec::ControlChanged(control) => control.filter.source,
            TriggerSpec::Either(left, right) => {
                watches_ability_source(left) && watches_ability_source(right)
            }
            TriggerSpec::AnyOf(branches) => {
                !branches.is_empty() && branches.iter().all(watches_ability_source)
            }
            _ => false,
        }
    }
    let mut watch_ability_source = watches_ability_source(trigger);
    let mut watch_all_object_targets = false;

    // A tagged subject becomes the source of its delayed event. Each event
    // determines when its other filter conditions must hold.
    enum FilterTiming {
        Registration,
        Event,
        Both,
    }
    let mut resolve_watched_filter =
        |filter: &ObjectFilter, timing: FilterTiming| -> Result<ObjectFilter, CardTextError> {
            let mut resolved = resolve_it_tag(filter, &refs)?;
            if let Some(tag) = watch_tag_from_filter(&resolved) {
                watched_tag = Some(tag);
                match timing {
                    FilterTiming::Registration => {
                        watched_filter = Some(resolved);
                        return Ok(ObjectFilter::source());
                    }
                    FilterTiming::Both => watched_filter = Some(resolved.clone()),
                    FilterTiming::Event => {}
                }
                resolved.tagged_constraints.clear();
                resolved.source = true;
            }
            Ok(resolved)
        };

    let delayed_trigger = match trigger_without_intro(trigger) {
        TriggerSpec::ZoneChange(event) if event.duration_return_from_source => {
            let tag = event.filter.as_ref().and_then(watch_tag_from_filter).ok_or_else(|| {
                CardTextError::InvariantViolation(
                    "duration-return delayed trigger needs captured exiled-card tag".into(),
                )
            })?;
            watched_tag = Some(tag);
            watch_ability_source = true;
            ironsmith_core::DelayedTriggerSpec::ZoneChange(event.clone())
        }
        TriggerSpec::ZoneChange(event) => {
            let mut event = event.clone();
            if let Some(filter) = &event.filter {
                event.filter = Some(resolve_watched_filter(filter, FilterTiming::Registration)?);
            }
            ironsmith_core::DelayedTriggerSpec::ZoneChange(event)
        }
        TriggerSpec::ControlChanged(control) => {
            let mut control = control.clone();
            control.filter = resolve_watched_filter(&control.filter, FilterTiming::Both)?;
            ironsmith_core::DelayedTriggerSpec::ControlChanged(control)
        }
        TriggerSpec::Attacks(filter) => {
            let source = resolve_watched_filter(filter, FilterTiming::Event)?;
            ironsmith_core::DelayedTriggerSpec::Attacks(source)
        }
        TriggerSpec::Dies(filter) => {
            let source = resolve_watched_filter(filter, FilterTiming::Registration)?;
            ironsmith_core::DelayedTriggerSpec::Dies(source)
        }
        TriggerSpec::ThisLeavesBattlefield | TriggerSpec::ThisLeavesBattlefieldWithSurface(_) => {
            watch_ability_source = true;
            ironsmith_core::DelayedTriggerSpec::ThisLeavesBattlefield
        }
        TriggerSpec::ThisEntersBattlefieldWithSurface {
            surface: crate::target::SourceReferenceSurface::ThisPermanentType(surface),
            subject_number,
            origin_condition: None,
        } if surface == "that permanent" => {
            let prior_result_tag = ctx.last_object_tag.clone().ok_or_else(|| {
                CardTextError::ParseError(
                    "cannot schedule 'that permanent enters' without a prior object result"
                        .to_string(),
                )
            })?;
            watched_tag = Some(prior_result_tag);
            ironsmith_core::DelayedTriggerSpec::ThisEntersBattlefieldWithSurface {
                surface: crate::target::SourceReferenceSurface::ThisPermanentType(surface.clone()),
                subject_number: *subject_number,
            }
        }
        TriggerSpec::PermanentBecomesTapped(filter) => {
            let source = resolve_watched_filter(filter, FilterTiming::Registration)?;
            ironsmith_core::DelayedTriggerSpec::PermanentBecomesTapped(source)
        }
        TriggerSpec::DealsCombatDamage(filter) => {
            let mut source = resolve_watched_filter(filter, FilterTiming::Registration)?;
            if watched_tag.is_none() && either_of_watched_objects {
                watch_all_object_targets = true;
                watched_filter = Some(source);
                source = ObjectFilter::source();
            }
            ironsmith_core::DelayedTriggerSpec::DealsCombatDamage(source)
        }
        TriggerSpec::DealsDamage { source, .. } => ironsmith_core::DelayedTriggerSpec::DealsDamage {
            source: resolve_watched_filter(source, FilterTiming::Registration)?,
        },
        TriggerSpec::DealsCombatDamageTo { source, target } => {
            let source = resolve_watched_filter(source, FilterTiming::Registration)?;
            let target = resolve_it_tag(target, &refs)?;
            if watched_tag.is_none() {
                watch_ability_source = source.source || target.source;
            }
            ironsmith_core::DelayedTriggerSpec::DealsCombatDamageTo { source, target }
        }
        TriggerSpec::DealsCombatDamageToPlayer { source, player } => {
            ironsmith_core::DelayedTriggerSpec::DealsCombatDamageToPlayer {
                source: resolve_watched_filter(source, FilterTiming::Registration)?,
                player: player.clone(),
            }
        }
        TriggerSpec::DealsCombatDamageToPlayerOneOrMore {
            source,
            player,
            each_damaged_player,
            per_source_controller,
            recipient_passive,
            during_your_turn,
            object_recipient: None,
        } => ironsmith_core::DelayedTriggerSpec::DealsCombatDamageToPlayerOneOrMore {
            source: resolve_watched_filter(source, FilterTiming::Registration)?,
            player: player.clone(),
            each_damaged_player: *each_damaged_player,
            per_source_controller: *per_source_controller,
            recipient_passive: *recipient_passive,
            during_your_turn: *during_your_turn,
        },
        _ => {
            compile_delayed_trigger_spec(&resolve_play_or_cast_trigger_references(trigger, &refs)?)?
        }
    };

    let mut delayed = crate::effects::ScheduleDelayedTriggerEffect::new(
        delayed_trigger,
        delayed_effects,
        one_shot,
        Vec::new(),
        PlayerFilter::You,
    );
    delayed.target_tag = watched_tag;
    delayed.target_filter = watched_filter;
    delayed.watch_ability_source = watch_ability_source;
    delayed.watch_all_object_targets = watch_all_object_targets;
    delayed.either_of_watched_objects = either_of_watched_objects;
    if let Some((tag, zone)) = while_any_tagged_object_in_zone {
        delayed = delayed.while_any_tagged_object_in_zone(resolve_it_tag_key(tag, &refs)?, zone);
    }
    apply_delayed_trigger_duration(delayed, duration)
}

pub(super) fn try_compile_timing_and_control_effect(
    effect: &EffectAst,
    ctx: &mut EffectLoweringContext,
) -> Result<Option<(Vec<Effect>, Vec<ChooseSpec>)>, CardTextError> {
    // Every scheduling path passes this boundary, including fixed next-step
    // constructors and branches that return early from the lowering worker.
    let body = match effect {
        EffectAst::Delayed(delayed) => Some(match delayed {
            DelayedEffectAst::DelayedUntilNextEndStep{effects,..}
            |DelayedEffectAst::DelayedUntilNextCleanupStep{effects,..}
            |DelayedEffectAst::DelayedUntilNextUntapStep{effects,..}
            |DelayedEffectAst::DelayedUntilNextUpkeep{effects,..}
            |DelayedEffectAst::DelayedUntilNextDrawStep{effects,..}
            |DelayedEffectAst::DelayedUntilNextMainPhase{effects,..}
            |DelayedEffectAst::DelayedUntilNextFirstMainPhase{effects,..}
            |DelayedEffectAst::DelayedUntilEndStepOfExtraTurn{effects,..}
            |DelayedEffectAst::DelayedUntilEndOfCombat{effects,..}
            |DelayedEffectAst::DelayedUntilNextDeclareAttackersStep{effects,..}
            |DelayedEffectAst::DelayedTriggerThisTurn{effects,..}
            |DelayedEffectAst::DelayedTriggerForDuration{effects,..}
            |DelayedEffectAst::DelayedWhenLastObjectDiesThisTurn{effects,..}
            |DelayedEffectAst::DelayedWhenLastObjectLeavesBattlefield{effects,..}=>effects,
        }), _=>None,
    };
    let refs=current_reference_env(ctx);
    let imports=body.map(|effects|ironsmith_compiler_resolve::tag_support::delayed_cast_object_reference_imports(effects))
        .unwrap_or_default().into_iter().map(|tag|resolve_it_tag_key(&tag,&refs))
        .collect::<Result<Vec<_>,_>>()?;
    Ok(try_compile_timing_and_control_effect_inner(effect,ctx)?.map(|(compiled,choices)|{
        let compiled=compiled.into_iter().map(|effect|{
            if let Some(schedule)=effect.downcast_ref::<crate::effects::ScheduleDelayedTriggerEffect>() {
                let mut schedule=schedule.clone();schedule.object_reference_imports=imports.clone();Effect::new(schedule)
            }else{effect}
        }).collect();(compiled,choices)
    }))
}

fn try_compile_timing_and_control_effect_inner(
    effect: &EffectAst,
    ctx: &mut EffectLoweringContext,
) -> Result<Option<(Vec<Effect>, Vec<ChooseSpec>)>, CardTextError> {
    // "When that creature deals combat damage to a player this turn, ..."
    // (Optimus Prime): a repeating this-turn delayed trigger keeps its
    // authored "When". Lower the bare trigger, then stamp the intro on the
    // scheduling effects it produced.
    if let EffectAst::Delayed(DelayedEffectAst::DelayedTriggerThisTurn {
        trigger: TriggerSpec::WithIntro { intro, trigger: inner },
        effects,
        one_shot,
        until_end_of_combat,
        attach_to_previous_ability,
    }) = effect
    {
        let bare = EffectAst::Delayed(DelayedEffectAst::DelayedTriggerThisTurn {
            trigger: (**inner).clone(),
            effects: effects.clone(),
            one_shot: *one_shot,
            until_end_of_combat: *until_end_of_combat,
            attach_to_previous_ability: *attach_to_previous_ability,
        });
        let intro = match intro {
            TriggerIntroSurfaceAst::When => ironsmith_core::CompilerTriggerIntroSurface::When,
            TriggerIntroSurfaceAst::Whenever => {
                ironsmith_core::CompilerTriggerIntroSurface::Whenever
            }
            TriggerIntroSurfaceAst::At => ironsmith_core::CompilerTriggerIntroSurface::At,
        };
        return Ok(try_compile_timing_and_control_effect(&bare, ctx)?.map(
            |(compiled, choices)| {
                let compiled = compiled
                    .into_iter()
                    .map(|effect| {
                        match effect.downcast_ref::<crate::effects::ScheduleDelayedTriggerEffect>()
                        {
                            Some(schedule) => {
                                Effect::new(schedule.clone().with_intro_surface(intro))
                            }
                            None => effect,
                        }
                    })
                    .collect();
                (compiled, choices)
            },
        ));
    }
    let compiled = match effect {
        EffectAst::Delayed(DelayedEffectAst::DelayedUntilNextEndStep { player, effects }) => {
            let player_spec = crate::reference_helpers::resolve_choose_spec_it_tag(
                &ChooseSpec::Player(player.clone()), &current_reference_env(ctx))?;
            let ChooseSpec::Player(player) = player_spec else {
                return Err(CardTextError::InvariantViolation("delayed timing lost its player".into()));
            };
            // A prevention amount reaches a delayed body only as a counter
            // count ("put a counter on it for each 1 damage prevented this
            // way"); a bare "that many" elsewhere names an earlier result.
            let reads_event_amount = effects
                .iter()
                .any(effect_references_prior_prevention_amount);
            let uses_prior_prevention_amount =
                reads_event_amount && effects.iter().any(effect_has_put_counters);
            let mut effects = effects.clone();
            if uses_prior_prevention_amount {
                for effect in &mut effects {
                    replace_delayed_prior_prevention_amounts(effect);
                }
            }
            let (mut delayed_effects, choices) =
                compile_delayed_effects_preserving_outer_context_with_event_value(
                    &effects,
                    ctx,
                    reads_event_amount,
                )?;
            // "Exile all creatures you control. At the beginning of the next
            // end step, reveal cards until you reveal that many creature
            // cards": the delayed ability has no triggering amount; "that
            // many" counts the objects the scheduling instruction tagged.
            if !uses_prior_prevention_amount && let Some(tag) = ctx.last_object_tag.clone() {
                let mut filter = ObjectFilter::default();
                filter.zone = None;
                filter
                    .tagged_constraints
                    .push(crate::filter::TaggedObjectConstraint {
                        tag: tag.clone(),
                        relation: crate::filter::TaggedOpbjectRelation::IsTaggedObject,
                    });
                let count = Value::Count(filter);
                delayed_effects = delayed_effects
                    .iter()
                    .map(|effect| bind_delayed_event_amount(effect, &count))
                    .collect();
            }
            let mut delayed = crate::effects::ScheduleDelayedTriggerEffect::new(
                ironsmith_core::DelayedTriggerSpec::BeginningOfEndStep(player.clone()),
                delayed_effects,
                true,
                Vec::new(),
                PlayerFilter::You,
            );
            if uses_prior_prevention_amount {
                delayed = delayed.with_prior_prevention_event_value();
            }
            let effect = Effect::new(delayed);
            (vec![effect], choices)
        }
        EffectAst::Delayed(DelayedEffectAst::DelayedUntilNextCleanupStep { player, effects }) => {
            let (delayed_effects, choices) =
                compile_delayed_effects_preserving_outer_context(effects, ctx)?;
            let effect = Effect::new(crate::effects::ScheduleDelayedTriggerEffect::new(
                ironsmith_core::DelayedTriggerSpec::BeginningOfNextCleanupStep(player.clone()),
                delayed_effects,
                true,
                Vec::new(),
                PlayerFilter::You,
            ));
            (vec![effect], choices)
        }
        EffectAst::Delayed(DelayedEffectAst::DelayedUntilNextUntapStep { player, effects }) => {
            let subject = LoweredSubject::resolve_affected_player(*player, ctx, true, true, true)?;
            let player_filter = subject.into_player_filter();
            let mut choices = subject.into_choices();
            let (delayed_effects, nested_choices) =
                compile_delayed_effects_preserving_outer_context(effects, ctx)?;
            choices.extend(nested_choices);
            let effect = Effect::new(
                crate::effects::ScheduleDelayedTriggerEffect::new(
                    ironsmith_core::DelayedTriggerSpec::AsPermanentsUntap {
                        player: player_filter,
                        source_must_be_controlled: true,
                    },
                    delayed_effects,
                    true,
                    Vec::new(),
                    PlayerFilter::You,
                )
                .watch_ability_source(),
            );
            (vec![effect], choices)
        }
        EffectAst::Delayed(DelayedEffectAst::DelayedUntilNextUpkeep { player, effects }) => {
            // "at the beginning of the next turn's upkeep" names no player,
            // so it must not displace the body's "that player" antecedent.
            let subject = LoweredSubject::resolve_affected_player(
                *player,
                ctx,
                true,
                true,
                !matches!(player, PlayerAst::Any),
            )?;
            let player_filter = subject.into_player_filter();
            let mut choices = subject.into_choices();
            let (delayed_effects, nested_choices) =
                compile_delayed_effects_preserving_outer_context(effects, ctx)?;
            choices.extend(nested_choices);
            let (delayed_effects, prepayment) = split_delayed_prepayment(delayed_effects);
            let mut delayed = crate::effects::ScheduleDelayedTriggerEffect::new(
                ironsmith_core::DelayedTriggerSpec::BeginningOfUpkeep(player_filter),
                delayed_effects,
                true,
                Vec::new(),
                PlayerFilter::You,
            )
            .starting_next_turn();
            if let Some((payer, cost)) = prepayment {
                delayed = delayed.unless_paid_before_trigger(payer, cost);
            }
            let effect = Effect::new(delayed);
            (vec![effect], choices)
        }
        EffectAst::Delayed(DelayedEffectAst::DelayedUntilNextDrawStep { player, effects }) => {
            let subject = LoweredSubject::resolve_affected_player(
                *player,
                ctx,
                true,
                true,
                !matches!(player, PlayerAst::Any),
            )?;
            let player_filter = subject.into_player_filter();
            let mut choices = subject.into_choices();
            let (delayed_effects, nested_choices) =
                compile_delayed_effects_preserving_outer_context(effects, ctx)?;
            choices.extend(nested_choices);
            let (delayed_effects, prepayment) = split_delayed_prepayment(delayed_effects);
            let mut delayed = crate::effects::ScheduleDelayedTriggerEffect::new(
                ironsmith_core::DelayedTriggerSpec::BeginningOfDrawStep(player_filter),
                delayed_effects,
                true,
                Vec::new(),
                PlayerFilter::You,
            )
            .starting_next_turn();
            if let Some((payer, cost)) = prepayment {
                delayed = delayed.unless_paid_before_trigger(payer, cost);
            }
            let effect = Effect::new(delayed);
            (vec![effect], choices)
        }
        EffectAst::Delayed(DelayedEffectAst::DelayedUntilNextMainPhase { player, effects }) => {
            let (delayed_effects, choices) =
                compile_delayed_effects_preserving_outer_context(effects, ctx)?;
            let effect = Effect::new(crate::effects::ScheduleDelayedTriggerEffect::new(
                ironsmith_core::DelayedTriggerSpec::BeginningOfMainPhase(player.clone()),
                delayed_effects,
                true,
                Vec::new(),
                PlayerFilter::You,
            ));
            (vec![effect], choices)
        }
        EffectAst::Delayed(DelayedEffectAst::DelayedUntilNextDeclareAttackersStep {
            player,
            effects,
            upcoming,
        }) => {
            let (delayed_effects, choices) =
                compile_delayed_effects_preserving_outer_context(effects, ctx)?;
            let delayed = crate::effects::ScheduleDelayedTriggerEffect::new(
                ironsmith_core::DelayedTriggerSpec::BeginningOfDeclareAttackersStep(
                    player.clone(),
                ),
                delayed_effects,
                true,
                Vec::new(),
                PlayerFilter::You,
            );
            // A one-shot registration fires at the next matching step; the
            // "on <player>'s next turn" form also waits for a later turn.
            let effect = Effect::new(if *upcoming { delayed } else { delayed.starting_next_turn() });
            (vec![effect], choices)
        }
        EffectAst::Delayed(DelayedEffectAst::DelayedUntilNextFirstMainPhase {
            player,
            effects,
        }) => {
            let (delayed_effects, choices) =
                compile_delayed_effects_preserving_outer_context(effects, ctx)?;
            let effect = Effect::new(crate::effects::ScheduleDelayedTriggerEffect::new(
                ironsmith_core::DelayedTriggerSpec::BeginningOfPrecombatMainPhase(player.clone()),
                delayed_effects,
                true,
                Vec::new(),
                PlayerFilter::You,
            ));
            (vec![effect], choices)
        }
        EffectAst::Delayed(DelayedEffectAst::DelayedUntilEndStepOfExtraTurn {
            player,
            effects,
        }) => {
            let subject = LoweredSubject::resolve_affected_player(*player, ctx, true, true, true)?;
            let player_filter = subject.into_player_filter();
            let mut choices = subject.into_choices();
            let (delayed_effects, nested_choices) =
                compile_delayed_effects_preserving_outer_context(effects, ctx)?;
            choices.extend(nested_choices);
            let effect = Effect::new(
                crate::effects::ScheduleDelayedTriggerEffect::new(
                    ironsmith_core::DelayedTriggerSpec::BeginningOfEndStep(player_filter),
                    delayed_effects,
                    true,
                    Vec::new(),
                    PlayerFilter::You,
                )
                .starting_next_turn(),
            );
            (vec![effect], choices)
        }
        EffectAst::Delayed(DelayedEffectAst::DelayedUntilEndOfCombat { effects }) => {
            let (delayed_effects, choices) =
                compile_delayed_effects_preserving_outer_context(effects, ctx)?;
            let effect = Effect::new(crate::effects::ScheduleDelayedTriggerEffect::new(
                ironsmith_core::DelayedTriggerSpec::EndOfCombat,
                delayed_effects,
                true,
                Vec::new(),
                PlayerFilter::You,
            ));
            (vec![effect], choices)
        }
        EffectAst::Delayed(DelayedEffectAst::DelayedTriggerForDuration {
            trigger,
            effects,
            one_shot,
            duration,
            either_of_watched_objects,
            while_any_tagged_object_in_zone,
            source_collection_scope,
            source_absence_state,
        }) => {
            let mut schedule = compile_duration_scoped_delayed_trigger(
                trigger,
                effects,
                *one_shot,
                duration,
                *either_of_watched_objects,
                while_any_tagged_object_in_zone
                    .as_ref()
                    .map(|(tag, zone)| (&tag.key, *zone)),
                ctx,
            )?
            .with_leading_duration_surface();
            schedule.fires_if_watched_source_absent =
                *source_absence_state && schedule.watch_ability_source;
            if let Some(scope) = source_collection_scope {
                schedule.source_collection_scope = Some(scope.clone());
                schedule.watch_ability_source = true;
            }
            (vec![Effect::new(schedule)], Vec::new())
        }
        EffectAst::Delayed(DelayedEffectAst::DelayedTriggerThisTurn {
            trigger,
            effects,
            one_shot,
            until_end_of_combat,
            attach_to_previous_ability,
        }) => {
            // "Sacrifice it when you lose control of this creature" (Seraph,
            // Krovikan Vampire): a one-shot trigger on the source's controller
            // losing control of it, watching the ability's source. Its body
            // keeps the registering ability's references. Beside a return
            // under your control, `fuse_source_control_loss_sacrifice_followup`
            // re-targets the sacrifice at the returned object.
            if let TriggerSpec::ControlChanged(change) = trigger_without_intro(trigger)
                && change.filter.source
                && matches!(
                    change.change,
                    ironsmith_core::trigger_model::ControlChangeDirection::Lost {
                        player: PlayerFilter::You
                    }
                )
                && *one_shot
                && !*until_end_of_combat
                && !*attach_to_previous_ability
            {
                let (delayed_effects, _) =
                    compile_delayed_effects_preserving_outer_context(effects, ctx)?;
                let effect = Effect::new(
                    crate::effects::ScheduleDelayedTriggerEffect::new(
                        ironsmith_core::DelayedTriggerSpec::SourceControllerLosesControl {
                            source_description: "this creature".to_string(),
                        },
                        delayed_effects,
                        true,
                        Vec::new(),
                        PlayerFilter::You,
                    )
                    .watch_ability_source(),
                );
                return Ok(Some((vec![effect], Vec::new())));
            }
            // The next beginning or end of combat this turn has no
            // event object, so its body keeps the scheduling instruction's
            // references (as an unqualified end-of-combat delay does), and
            // the registration expires at end of turn.
            if matches!(
                trigger_without_intro(trigger),
                TriggerSpec::EndOfCombat | TriggerSpec::BeginningOfCombat(_)
            ) && *one_shot
                && !*until_end_of_combat
                && !*attach_to_previous_ability
            {
                let (delayed_effects, choices) =
                    compile_delayed_effects_preserving_outer_context(effects, ctx)?;
                let effect = Effect::new(
                    crate::effects::ScheduleDelayedTriggerEffect::new(
                        compile_delayed_trigger_spec(trigger)?,
                        delayed_effects,
                        true,
                        Vec::new(),
                        PlayerFilter::You,
                    )
                    .until_end_of_turn(),
                );
                return Ok(Some((vec![effect], choices)));
            }
            // "When you play a card this way, ..." (Fires of Mount Doom): the
            // body keeps the play-or-cast event's references; the matcher is
            // linked to the exact preceding play grants.
            if let TriggerSpec::PlayedOrCastThroughPreviousPermission(event) =
                trigger_without_intro(trigger)
                && !*until_end_of_combat
                && !*attach_to_previous_ability
            {
                let (body, _) = compile_trigger_effects(Some(event.as_ref()), effects)?;
                let delayed = crate::effects::ScheduleDelayedTriggerEffect::new(
                    ironsmith_core::DelayedTriggerSpec::PlayedOrCastThroughPreviousPermission,
                    body, *one_shot, Vec::new(), PlayerFilter::You,
                ).until_end_of_turn();
                return Ok(Some((vec![Effect::new(delayed)], Vec::new())));
            }
            if matches!(trigger_without_intro(trigger), TriggerSpec::SpellCastThroughPreviousPermission) {
                // The body has the ordinary cast-event reference scope; only
                // its matcher is linked to the exact preceding permission.
                let cast = TriggerSpec::SpellCast {
                    filter: None, mana_source_filter: None, caster: PlayerFilter::You,
                    timing: None, during_turn: None, min_spells_this_turn: None,
                    exact_spells_this_turn: None, from_not_hand: false,
                };
                let (body, _) = compile_trigger_effects(Some(&cast), effects)?;
                let delayed = crate::effects::ScheduleDelayedTriggerEffect::new(
                    ironsmith_core::DelayedTriggerSpec::SpellCastThroughPreviousPermission,
                    body, true, Vec::new(), PlayerFilter::You,
                ).until_end_of_turn();
                return Ok(Some((vec![Effect::new(delayed)], Vec::new())));
            }
            // "Whenever damage is prevented this way [this turn], ..." (CR
            // 603.7, 615.5): a delayed trigger linked to the shield the
            // preceding instruction created; it resolves on the stack with
            // the prevented amount and the prevented damage's source.
            if let TriggerSpec::DamagePreventedThisWay { source_filter } =
                trigger_without_intro(trigger)
            {
                let mut body_ctx =
                    EffectLoweringContext::from_parts(ctx.id_gen_context(), ctx.lowering_frame());
                body_ctx.allow_life_event_value = true;
                let (body, body_choices) = compile_effects(effects, &mut body_ctx)?;
                ctx.apply_id_gen_context(body_ctx.id_gen_context());
                if !body_choices.is_empty() {
                    return Err(CardTextError::ParseError(
                        "a prevention-linked delayed trigger cannot declare fresh targets".into(),
                    ));
                }
                let mut delayed_effects = vec![Effect::tag_triggering_object(
                    crate::tag::CompilerReferenceTag::TriggeringSource.as_str(),
                )];
                delayed_effects.extend(body);
                let delayed = crate::effects::ScheduleDelayedTriggerEffect::new(
                    ironsmith_core::DelayedTriggerSpec::DamagePreventedThisWay {
                        source_filter: source_filter.clone(),
                    },
                    delayed_effects,
                    // "When damage is prevented this way" (New Way Forward)
                    // triggers once; "Whenever" every time.
                    *one_shot,
                    Vec::new(),
                    PlayerFilter::You,
                )
                .with_prior_prevention_event_value()
                .until_end_of_turn();
                return Ok(Some((vec![Effect::new(delayed)], Vec::new())));
            }
            if matches!(
                trigger_without_intro(trigger),
                TriggerSpec::ConditionQualified { .. }
            ) {
                // "When you lose control of that Equipment this turn, if
                // ..." (Stolen Uniform): the authored duration trails the
                // event; it is not a leading "Until end of turn," frame.
                let schedule = compile_duration_scoped_delayed_trigger(
                    trigger,
                    effects,
                    *one_shot,
                    &if *until_end_of_combat {
                        Until::EndOfCombat
                    } else {
                        Until::EndOfTurn
                    },
                    false,
                    None,
                    ctx,
                )?;
                return Ok(Some((vec![Effect::new(schedule)], Vec::new())));
            }
            // "When this artifact leaves the battlefield this turn, destroy
            // that creature": when the delayed event's own object is the
            // source, a demonstrative in its body names the registering
            // ability's object (captured with the delayed trigger), never
            // the source that left.
            let (mut delayed_effects, _delayed_choices) = match ctx
                .last_object_tag
                .clone()
                .filter(|_| delayed_trigger_event_object_is_source(trigger))
            {
                Some(outer) => {
                    let lowered = compile_trigger_effects_with_imports(
                        Some(trigger),
                        effects,
                        &ReferenceImports {
                            last_object_tag: Some(outer.into()),
                            ..Default::default()
                        },
                    )?;
                    (lowered.effects.to_vec(), lowered.choices)
                }
                None => match delayed_registration_result_imports(effects, ctx) {
                    Some(imports) => {
                        let lowered =
                            compile_trigger_effects_with_imports(Some(trigger), effects, &imports)?;
                        (lowered.effects.to_vec(), lowered.choices)
                    }
                    None => compile_trigger_effects(Some(trigger), effects)?,
                },
            };
            fuse_next_cast_entry_counter_body(trigger, *one_shot, &mut delayed_effects);
            let choices = Vec::new();
            match trigger {
                TriggerSpec::Dies(filter)
                    if *attach_to_previous_ability
                        && filter.dealt_damage_by_source_this_turn
                            == Some(ironsmith_core::DamagedBySource::ThisCreature) =>
                {
                    let watched_tag = ctx.last_object_tag.clone().ok_or_else(|| {
                        CardTextError::ParseError(
                            "cannot schedule a damage-history death trigger without the prior creature target"
                                .to_string(),
                        )
                    })?;
                    let resolved_filter = resolve_it_tag(filter, &current_reference_env(ctx))?;
                    let delayed = crate::effects::ScheduleDelayedTriggerEffect::from_tag(
                        watched_tag.into(),
                        ironsmith_core::DelayedTriggerSpec::Dies(resolved_filter),
                        delayed_effects,
                        *one_shot,
                        Vec::new(),
                        PlayerFilter::You,
                    )
                    .until_end_of_turn();
                    (vec![Effect::new(delayed)], choices)
                }
                TriggerSpec::IsDealtDamage(filter) | TriggerSpec::IsDealtCombatDamage(filter) => {
                    let resolved_filter = resolve_it_tag(filter, &current_reference_env(ctx))?;
                    if let Some(watched_tag) = watch_tag_from_filter(&resolved_filter) {
                        let delayed = crate::effects::ScheduleDelayedTriggerEffect::from_tag(
                            watched_tag.clone(),
                            ironsmith_core::DelayedTriggerSpec::IsDealtDamage(ChooseSpec::Source),
                            delayed_effects,
                            *one_shot,
                            Vec::new(),
                            PlayerFilter::You,
                        );
                        let delayed = delayed
                            .with_target_filter(resolved_filter)
                            .until_end_of_turn();
                        (vec![Effect::new(delayed)], choices)
                    } else {
                        let effect = Effect::new(
                            crate::effects::ScheduleDelayedTriggerEffect::new(
                                ironsmith_core::DelayedTriggerSpec::IsDealtDamage(
                                    ChooseSpec::Object(resolved_filter),
                                ),
                                delayed_effects,
                                *one_shot,
                                Vec::new(),
                                PlayerFilter::You,
                            )
                            .until_end_of_turn(),
                        );
                        (vec![effect], choices)
                    }
                }
                TriggerSpec::DealsCombatDamageToPlayer { source, player } => {
                    let resolved_filter = resolve_it_tag(source, &current_reference_env(ctx))?;
                    if let Some(watched_tag) = watch_tag_from_filter(&resolved_filter) {
                        let delayed = crate::effects::ScheduleDelayedTriggerEffect::from_tag(
                            watched_tag.clone(),
                            ironsmith_core::DelayedTriggerSpec::DealsCombatDamageToPlayer {
                                source: crate::target::ObjectFilter::source(),
                                player: player.clone(),
                            },
                            delayed_effects,
                            *one_shot,
                            Vec::new(),
                            PlayerFilter::You,
                        );
                        let mut delayed = delayed
                            .with_target_filter(resolved_filter)
                            .until_end_of_turn();
                        if *until_end_of_combat {
                            delayed = delayed.until_end_of_combat();
                        }
                        (vec![Effect::new(delayed)], choices)
                    } else {
                        let mut delayed = crate::effects::ScheduleDelayedTriggerEffect::new(
                            ironsmith_core::DelayedTriggerSpec::DealsCombatDamageToPlayer {
                                source: resolved_filter,
                                player: player.clone(),
                            },
                            delayed_effects,
                            *one_shot,
                            Vec::new(),
                            PlayerFilter::You,
                        )
                        .until_end_of_turn();
                        if *until_end_of_combat {
                            delayed = delayed.until_end_of_combat();
                        }
                        (vec![Effect::new(delayed)], choices)
                    }
                }
                TriggerSpec::PutIntoGraveyard(filter)
                | TriggerSpec::PutIntoGraveyardOneOrMore(filter) => {
                    let resolved_filter = resolve_it_tag(filter, &current_reference_env(ctx))?;
                    let watched_tag = watch_tag_from_filter(&resolved_filter).or_else(|| {
                        filter_references_tag(filter, crate::tag::CompilerReferenceTag::It.as_str())
                            .then(|| ctx.last_object_tag.clone())
                            .flatten()
                            .map(TagKey::from)
                    });
                    if let Some(watched_tag) = watched_tag {
                        let lowered = compile_trigger_effects_with_imports(
                            Some(trigger),
                            effects,
                            &ReferenceImports {
                                last_object_tag: Some(watched_tag.clone()),
                                ..Default::default()
                            },
                        )?;
                        let delayed_effects = lowered.effects.to_vec();
                        // The delayed matcher's source is the watched object ID.
                        // A tag alone can match later zone incarnations of the
                        // same card, which are no longer the watched object.
                        let mut event_filter = resolved_filter.clone();
                        event_filter.source = true;
                        let delayed = crate::effects::ScheduleDelayedTriggerEffect::from_tag(
                            watched_tag.clone(),
                            ironsmith_core::DelayedTriggerSpec::PutIntoGraveyard(event_filter),
                            delayed_effects,
                            *one_shot,
                            Vec::new(),
                            PlayerFilter::You,
                        );
                        let delayed = delayed
                            .with_target_filter(resolved_filter)
                            .until_end_of_turn();
                        (vec![Effect::new(delayed)], choices)
                    } else {
                        let effect = Effect::new(
                            crate::effects::ScheduleDelayedTriggerEffect::new(
                                ironsmith_core::DelayedTriggerSpec::PutIntoGraveyard(
                                    resolved_filter,
                                ),
                                delayed_effects,
                                *one_shot,
                                Vec::new(),
                                PlayerFilter::You,
                            )
                            .until_end_of_turn(),
                        );
                        (vec![effect], choices)
                    }
                }
                TriggerSpec::Dies(filter) | TriggerSpec::DiesOneOrMore(filter) => {
                    let resolved_filter = resolve_it_tag(filter, &current_reference_env(ctx))?;
                    let watched_tag = watch_tag_from_filter(&resolved_filter).or_else(|| {
                        filter_references_tag(filter, crate::tag::CompilerReferenceTag::It.as_str())
                            .then(|| ctx.last_object_tag.clone())
                            .flatten()
                            .map(TagKey::from)
                    });
                    if let Some(watched_tag) = watched_tag {
                        let lowered = compile_trigger_effects_with_imports(
                            Some(trigger),
                            effects,
                            &ReferenceImports {
                                last_object_tag: Some(watched_tag.clone()),
                                ..Default::default()
                            },
                        )?;
                        let delayed_effects = lowered.effects.to_vec();
                        let delayed = crate::effects::ScheduleDelayedTriggerEffect::from_tag(
                            watched_tag.clone(),
                            ironsmith_core::DelayedTriggerSpec::ThisDies,
                            delayed_effects,
                            *one_shot,
                            Vec::new(),
                            PlayerFilter::You,
                        );
                        let delayed = delayed
                            .with_target_filter(resolved_filter)
                            .until_end_of_turn();
                        (vec![Effect::new(delayed)], choices)
                    } else {
                        let effect = Effect::new(
                            crate::effects::ScheduleDelayedTriggerEffect::new(
                                ironsmith_core::DelayedTriggerSpec::Dies(resolved_filter),
                                delayed_effects,
                                *one_shot,
                                Vec::new(),
                                PlayerFilter::You,
                            )
                            .until_end_of_turn(),
                        );
                        (vec![effect], choices)
                    }
                }
                // "When you lose control of that Equipment this turn, if it's
                // attached to a creature you control, unattach it." (Stolen
                // Uniform): watch the remembered object itself; the body's
                // pronouns name that watched object, not the registering
                // ability's other references (CR 603.10d looks back for loss
                // of control).
                TriggerSpec::ControlChanged(control)
                    if filter_references_tag(
                        &control.filter,
                        crate::tag::CompilerReferenceTag::It.as_str(),
                    ) =>
                {
                    let resolved_filter =
                        resolve_it_tag(&control.filter, &current_reference_env(ctx))?;
                    let watched_tag = watch_tag_from_filter(&resolved_filter).ok_or_else(|| {
                        CardTextError::ParseError(
                            "control-change delayed trigger has no single watched object"
                                .to_string(),
                        )
                    })?;
                    let lowered = compile_trigger_effects_with_imports(
                        Some(trigger),
                        effects,
                        &ReferenceImports {
                            last_object_tag: Some(watched_tag.clone()),
                            ..Default::default()
                        },
                    )?;
                    let mut watched_change = control.clone();
                    watched_change.filter = ObjectFilter::source();
                    let delayed = crate::effects::ScheduleDelayedTriggerEffect::from_tag(
                        watched_tag.clone(),
                        ironsmith_core::DelayedTriggerSpec::ControlChanged(watched_change),
                        lowered.effects.to_vec(),
                        *one_shot,
                        Vec::new(),
                        PlayerFilter::You,
                    )
                    .with_target_filter(resolved_filter)
                    .until_end_of_turn();
                    (vec![Effect::new(delayed)], choices)
                }
                TriggerSpec::LeavesBattlefield(filter) => {
                    let resolved_filter = resolve_it_tag(filter, &current_reference_env(ctx))?;
                    let watched_tag = watch_tag_from_filter(&resolved_filter).or_else(|| {
                        filter_references_tag(filter, crate::tag::CompilerReferenceTag::It.as_str())
                            .then(|| crate::tag::CompilerReferenceTag::Targeted0.bind())
                            .map(Into::into)
                    });
                    if let Some(watched_tag) = watched_tag {
                        let lowered = compile_trigger_effects_with_imports(
                            Some(trigger),
                            effects,
                            &ReferenceImports {
                                last_object_tag: Some(watched_tag.clone()),
                                ..Default::default()
                            },
                        )?;
                        let delayed_effects = lowered.effects.to_vec();
                        let delayed = crate::effects::ScheduleDelayedTriggerEffect::from_tag(
                            watched_tag.clone(),
                            ironsmith_core::DelayedTriggerSpec::ThisLeavesBattlefield,
                            delayed_effects,
                            *one_shot,
                            Vec::new(),
                            PlayerFilter::You,
                        );
                        let delayed = delayed
                            .with_target_filter(resolved_filter)
                            .until_end_of_turn();
                        (vec![Effect::new(delayed)], choices)
                    } else {
                        let effect = Effect::new(
                            crate::effects::ScheduleDelayedTriggerEffect::new(
                                ironsmith_core::DelayedTriggerSpec::LeavesBattlefield(
                                    resolved_filter,
                                ),
                                delayed_effects,
                                *one_shot,
                                Vec::new(),
                                PlayerFilter::You,
                            )
                            .until_end_of_turn(),
                        );
                        (vec![effect], choices)
                    }
                }
                TriggerSpec::PutIntoGraveyardFromZone {
                    filter,
                    from,
                    one_or_more,
                    cause_filter: None,
                } => {
                    let resolved_filter = resolve_it_tag(filter, &current_reference_env(ctx))?;
                    let effect = Effect::new(
                        crate::effects::ScheduleDelayedTriggerEffect::new(
                            ironsmith_core::DelayedTriggerSpec::PutIntoGraveyardFromZone {
                                filter: resolved_filter,
                                from: *from,
                                one_or_more: *one_or_more,
                            },
                            delayed_effects,
                            *one_shot,
                            Vec::new(),
                            PlayerFilter::You,
                        )
                        .until_end_of_turn(),
                    );
                    (vec![effect], choices)
                }
                TriggerSpec::ThisAttacksAndIsntBlocked => {
                    if let Some(target_tag) = ctx.last_object_tag.clone() {
                        let delayed = crate::effects::ScheduleDelayedTriggerEffect::from_tag(
                            target_tag.clone().into(),
                            ironsmith_core::DelayedTriggerSpec::ThisAttacksAndIsntBlocked,
                            delayed_effects,
                            *one_shot,
                            Vec::new(),
                            PlayerFilter::You,
                        )
                        .until_end_of_turn();
                        (vec![Effect::new(delayed)], choices)
                    } else {
                        let effect = Effect::new(
                            crate::effects::ScheduleDelayedTriggerEffect::new(
                                ironsmith_core::DelayedTriggerSpec::ThisAttacksAndIsntBlocked,
                                delayed_effects,
                                *one_shot,
                                Vec::new(),
                                PlayerFilter::You,
                            )
                            .until_end_of_turn(),
                        );
                        (vec![effect], choices)
                    }
                }
                TriggerSpec::AttacksAndIsntBlocked(filter) => {
                    let resolved_filter = resolve_it_tag(filter, &current_reference_env(ctx))?;
                    if let Some(watched_tag) = watch_tag_from_filter(&resolved_filter) {
                        let delayed = crate::effects::ScheduleDelayedTriggerEffect::from_tag(
                            watched_tag.clone(),
                            ironsmith_core::DelayedTriggerSpec::ThisAttacksAndIsntBlocked,
                            delayed_effects,
                            *one_shot,
                            Vec::new(),
                            PlayerFilter::You,
                        )
                        .with_target_filter(resolved_filter)
                        .until_end_of_turn();
                        (vec![Effect::new(delayed)], choices)
                    } else {
                        let effect = Effect::new(
                            crate::effects::ScheduleDelayedTriggerEffect::new(
                                ironsmith_core::DelayedTriggerSpec::AttacksAndIsntBlocked(
                                    resolved_filter,
                                ),
                                delayed_effects,
                                *one_shot,
                                Vec::new(),
                                PlayerFilter::You,
                            )
                            .until_end_of_turn(),
                        );
                        (vec![effect], choices)
                    }
                }
                TriggerSpec::DealsCombatDamageTo { source, target } => {
                    let resolved_source = resolve_it_tag(source, &current_reference_env(ctx))?;
                    let resolved_target = resolve_it_tag(target, &current_reference_env(ctx))?;
                    if let Some(watched_tag) = watch_tag_from_filter(&resolved_source) {
                        let delayed = crate::effects::ScheduleDelayedTriggerEffect::from_tag(
                            watched_tag.clone(),
                            ironsmith_core::DelayedTriggerSpec::DealsCombatDamageTo {
                                source: crate::target::ObjectFilter::source(),
                                target: resolved_target,
                            },
                            delayed_effects,
                            *one_shot,
                            Vec::new(),
                            PlayerFilter::You,
                        )
                        .with_target_filter(resolved_source)
                        .until_end_of_turn();
                        (vec![Effect::new(delayed)], choices)
                    } else {
                        let effect = Effect::new(
                            crate::effects::ScheduleDelayedTriggerEffect::new(
                                ironsmith_core::DelayedTriggerSpec::DealsCombatDamageTo {
                                    source: resolved_source,
                                    target: resolved_target,
                                },
                                delayed_effects,
                                *one_shot,
                                Vec::new(),
                                PlayerFilter::You,
                            )
                            .until_end_of_turn(),
                        );
                        (vec![effect], choices)
                    }
                }
                TriggerSpec::DealsCombatDamage(filter) => {
                    // "Target creature ... Whenever that creature deals combat
                    // damage this turn, ...": watch the referenced object
                    // itself rather than any creature carrying the tag.
                    let resolved_filter = resolve_it_tag(filter, &current_reference_env(ctx))?;
                    if let Some(watched_tag) = watch_tag_from_filter(&resolved_filter) {
                        let delayed = crate::effects::ScheduleDelayedTriggerEffect::from_tag(
                            watched_tag.clone(),
                            ironsmith_core::DelayedTriggerSpec::DealsCombatDamage(
                                crate::target::ObjectFilter::source(),
                            ),
                            delayed_effects,
                            *one_shot,
                            Vec::new(),
                            PlayerFilter::You,
                        )
                        .with_target_filter(resolved_filter)
                        .until_end_of_turn();
                        (vec![Effect::new(delayed)], choices)
                    } else {
                        let effect = Effect::new(
                            crate::effects::ScheduleDelayedTriggerEffect::new(
                                ironsmith_core::DelayedTriggerSpec::DealsCombatDamage(
                                    resolved_filter,
                                ),
                                delayed_effects,
                                *one_shot,
                                Vec::new(),
                                PlayerFilter::You,
                            )
                            .until_end_of_turn(),
                        );
                        (vec![effect], choices)
                    }
                }
                TriggerSpec::DealsDamage { source, .. } => {
                    // "Whenever that creature deals damage this turn, ...":
                    // watch the referenced object, as the combat form does.
                    let resolved_filter = resolve_it_tag(source, &current_reference_env(ctx))?;
                    let effect = if let Some(watched_tag) = watch_tag_from_filter(&resolved_filter)
                    {
                        crate::effects::ScheduleDelayedTriggerEffect::from_tag(
                            watched_tag.clone(),
                            ironsmith_core::DelayedTriggerSpec::DealsDamage {
                                source: crate::target::ObjectFilter::source(),
                            },
                            delayed_effects,
                            *one_shot,
                            Vec::new(),
                            PlayerFilter::You,
                        )
                        .with_target_filter(resolved_filter)
                        .until_end_of_turn()
                    } else {
                        crate::effects::ScheduleDelayedTriggerEffect::new(
                            ironsmith_core::DelayedTriggerSpec::DealsDamage {
                                source: resolved_filter,
                            },
                            delayed_effects,
                            *one_shot,
                            Vec::new(),
                            PlayerFilter::You,
                        )
                        .until_end_of_turn()
                    };
                    (vec![Effect::new(effect)], choices)
                }
                TriggerSpec::DealsDamageTo { source, target, .. } => {
                    // "Whenever that creature is dealt damage by an attacking
                    // creature this turn" (Glyph of Life): the watched object
                    // is the damage recipient; the source stays a filter.
                    let resolved_source = resolve_it_tag(source, &current_reference_env(ctx))?;
                    let resolved_target = resolve_it_tag(target, &current_reference_env(ctx))?;
                    let effect = if let Some(watched_tag) = watch_tag_from_filter(&resolved_target)
                    {
                        crate::effects::ScheduleDelayedTriggerEffect::from_tag(
                            watched_tag.clone(),
                            ironsmith_core::DelayedTriggerSpec::DealsDamageTo {
                                source: resolved_source,
                                target: crate::target::ObjectFilter::source(),
                            },
                            delayed_effects,
                            *one_shot,
                            Vec::new(),
                            PlayerFilter::You,
                        )
                        .with_target_filter(resolved_target)
                        .until_end_of_turn()
                    } else if let Some(watched_tag) = watch_tag_from_filter(&resolved_source) {
                        crate::effects::ScheduleDelayedTriggerEffect::from_tag(
                            watched_tag.clone(),
                            ironsmith_core::DelayedTriggerSpec::DealsDamageTo {
                                source: crate::target::ObjectFilter::source(),
                                target: resolved_target,
                            },
                            delayed_effects,
                            *one_shot,
                            Vec::new(),
                            PlayerFilter::You,
                        )
                        .with_target_filter(resolved_source)
                        .until_end_of_turn()
                    } else {
                        crate::effects::ScheduleDelayedTriggerEffect::new(
                            ironsmith_core::DelayedTriggerSpec::DealsDamageTo {
                                source: resolved_source,
                                target: resolved_target,
                            },
                            delayed_effects,
                            *one_shot,
                            Vec::new(),
                            PlayerFilter::You,
                        )
                        .until_end_of_turn()
                    };
                    (vec![Effect::new(effect)], choices)
                }
                TriggerSpec::DealsCombatDamageToPlayerOneOrMore {
                    source,
                    player,
                    each_damaged_player,
                    per_source_controller,
                    recipient_passive,
                    during_your_turn,
                    object_recipient: None,
                } => {
                    let resolved_source = resolve_it_tag(source, &current_reference_env(ctx))?;
                    let trigger =
                        ironsmith_core::DelayedTriggerSpec::DealsCombatDamageToPlayerOneOrMore {
                            source: resolved_source.clone(),
                            player: player.clone(),
                            each_damaged_player: *each_damaged_player,
                            per_source_controller: *per_source_controller,
                            recipient_passive: *recipient_passive,
                            during_your_turn: *during_your_turn,
                        };
                    if let Some(watched_tag) = watch_tag_from_filter(&resolved_source) {
                        let delayed = crate::effects::ScheduleDelayedTriggerEffect::from_tag(
                            watched_tag.clone(),
                            trigger,
                            delayed_effects,
                            *one_shot,
                            Vec::new(),
                            PlayerFilter::You,
                        )
                        .with_target_filter(resolved_source)
                        .until_end_of_turn();
                        (vec![Effect::new(delayed)], choices)
                    } else {
                        let effect = Effect::new(
                            crate::effects::ScheduleDelayedTriggerEffect::new(
                                trigger,
                                delayed_effects,
                                *one_shot,
                                Vec::new(),
                                PlayerFilter::You,
                            )
                            .until_end_of_turn(),
                        );
                        (vec![effect], choices)
                    }
                }
                // "When you cast it this turn": the spell filter names the
                // preceding instruction's object by stable identity; bind
                // that pronoun to the object captured with the trigger.
                TriggerSpec::SpellCast {
                    filter: Some(filter),
                    ..
                } if filter_references_tag(
                    filter,
                    crate::tag::CompilerReferenceTag::It.as_str(),
                ) =>
                {
                    let resolved_filter = resolve_it_tag(filter, &current_reference_env(ctx))?;
                    let mut resolved_trigger = trigger.clone();
                    if let TriggerSpec::SpellCast { filter: slot, .. } = &mut resolved_trigger {
                        *slot = Some(resolved_filter);
                    }
                    let effect = Effect::new(
                        crate::effects::ScheduleDelayedTriggerEffect::new(
                            compile_delayed_trigger_spec(&resolved_trigger)?,
                            delayed_effects,
                            *one_shot,
                            Vec::new(),
                            PlayerFilter::You,
                        )
                        .until_end_of_turn(),
                    );
                    (vec![effect], choices)
                }
                _ => {
                    // "Whenever that creature deals combat damage to a player
                    // or planeswalker this turn" (Hunter's Insight): a
                    // compound event still watches the object the preceding
                    // instruction named; bind its bare `it` to that object.
                    let mut bound_trigger = trigger.clone();
                    if let Some(last) = ctx.last_object_tag.clone().map(TagKey::from)
                        && last.as_str() != crate::tag::CompilerReferenceTag::It.as_str()
                    {
                        use ironsmith_core::tag::TagKeyWalk;
                        bound_trigger.map_tag_keys(&mut |key| {
                            if key.as_str() == crate::tag::CompilerReferenceTag::It.as_str() {
                                *key = last.clone();
                            }
                        });
                    }
                    let effect = Effect::new(
                        crate::effects::ScheduleDelayedTriggerEffect::new(
                            compile_delayed_trigger_spec(&bound_trigger)?,
                            delayed_effects,
                            *one_shot,
                            Vec::new(),
                            PlayerFilter::You,
                        )
                        .until_end_of_turn(),
                    );
                    (vec![effect], choices)
                }
            }
        }
        EffectAst::Delayed(DelayedEffectAst::DelayedWhenLastObjectDiesThisTurn {
            filter,
            controller_at_death,
            effects,
        }) => {
            let target_tag = ctx.last_object_tag.clone().ok_or_else(|| {
                CardTextError::ParseError(
                    "cannot schedule 'dies this turn' trigger without prior object context"
                        .to_string(),
                )
            })?;
            let previous_last = ctx.last_object_tag.clone();
            ctx.last_object_tag =
                Some((crate::tag::CompilerReferenceTag::Triggering.bind()).into());
            let compiled = compile_effects_preserving_last_effect(effects, ctx);
            ctx.last_object_tag = previous_last;
            let (delayed_effects, choices) = compiled?;
            if let Some(filter) = filter
                && definite_description_of_announced_target(filter)
            {
                // "When the creature an opponent controls dies this turn"
                // after "... fights target creature an opponent controls":
                // the definite description names the announced target it
                // describes, not the most recent object result.
                let delayed = crate::effects::ScheduleDelayedTriggerEffect::new(
                    ironsmith_core::DelayedTriggerSpec::ThisDies,
                    delayed_effects,
                    true,
                    Vec::new(),
                    PlayerFilter::You,
                )
                .watch_all_object_targets()
                .with_target_filter(resolve_it_tag(filter, &current_reference_env(ctx))?)
                .until_end_of_turn();
                return Ok(Some((vec![Effect::new(delayed)], choices)));
            }
            // The controller in "when it dies under your control" is an
            // event-time, last-known battlefield condition. It must not be a
            // target_filter: that filter is checked when the delayed watcher
            // is installed, before control could change later in the turn.
            let death_trigger = if let Some(controller) = controller_at_death {
                ironsmith_core::DelayedTriggerSpec::ZoneChange(
                    ironsmith_core::trigger_model::ZoneChangeTrigger::new()
                        .from(Zone::Battlefield)
                        .to(Zone::Graveyard)
                        .filter(ObjectFilter::default().controlled_by(controller.clone()))
                        .graveyard_surface(
                            ironsmith_core::trigger_model::GraveyardTriggerSurface::Dies,
                        )
                        .this(),
                )
            } else {
                ironsmith_core::DelayedTriggerSpec::ThisDies
            };
            let mut delayed = crate::effects::ScheduleDelayedTriggerEffect::from_tag(
                target_tag.clone().into(),
                death_trigger,
                delayed_effects,
                true,
                Vec::new(),
                PlayerFilter::You,
            )
            .until_end_of_turn();
            if let Some(filter) = filter {
                delayed = delayed
                    .with_target_filter(resolve_it_tag(filter, &current_reference_env(ctx))?);
            }
            let effect = Effect::new(delayed);
            (vec![effect], choices)
        }
        EffectAst::Delayed(DelayedEffectAst::DelayedWhenLastObjectLeavesBattlefield {
            filter,
            effects,
            watched_object_is_source,
        }) => {
            let target_tag = ctx.last_object_tag.clone().ok_or_else(|| {
                CardTextError::ParseError(
                    "cannot schedule leaves-the-battlefield trigger without prior object context"
                        .to_string(),
                )
            })?;
            let previous_last = ctx.last_object_tag.clone();
            ctx.last_object_tag =
                Some((crate::tag::CompilerReferenceTag::Triggering.bind()).into());
            let compiled = compile_effects_preserving_last_effect(effects, ctx);
            ctx.last_object_tag = previous_last;
            let (mut delayed_effects, choices) = compiled?;
            if *watched_object_is_source {
                // "When it leaves the battlefield, it deals ...": the watched
                // object, as it last existed, is the damage source
                // (CR 608.2h); the delayed ability's controller is still the
                // scheduling ability's controller.
                let source_tag: crate::tag::TagKey = target_tag.clone().into();
                delayed_effects = delayed_effects
                    .into_iter()
                    .map(|effect| {
                        Effect::new(crate::effects::ExecuteWithSourceEffect::new(
                            ChooseSpec::Tagged(source_tag.clone()),
                            effect,
                        ))
                    })
                    .collect();
            }

            let mut watched_filter = filter.clone();
            watched_filter
                .tagged_constraints
                .push(TaggedObjectConstraint {
                    tag: target_tag.clone().into(),
                    relation: TaggedOpbjectRelation::IsTaggedObject,
                });
            let delayed = crate::effects::ScheduleDelayedTriggerEffect::from_tag(
                target_tag.into(),
                ironsmith_core::DelayedTriggerSpec::ThisLeavesBattlefield,
                delayed_effects,
                true,
                Vec::new(),
                PlayerFilter::You,
            )
            .with_target_filter(watched_filter);
            (vec![Effect::new(delayed)], choices)
        }
        _ => return Ok(None),
    };

    Ok(Some(compiled))
}

pub(super) fn try_compile_stack_and_condition_effect(
    effect: &EffectAst,
    ctx: &mut EffectLoweringContext,
) -> Result<Option<(Vec<Effect>, Vec<ChooseSpec>)>, CardTextError> {
    let compiled = match effect {
        EffectAst::Conditionals(ConditionalEffectAst::ResolvedIfResult {
            condition,
            predicate,
            effects,
        }) => {
            // A correlated follow-up outside a participant loop needs the
            // result's player partition to bind its accepting participant.
            // This is reference context, not an announced target: damage to
            // "that player" deliberately exposes no target requirement.
            // "Otherwise" tests the complete antecedent instruction. An
            // earlier participant-bound follow-up may leave its reference
            // context here; it must not turn that collective fallback into
            // one action for every participant who declined.
            let per_player_result = !ctx.iterated_player
                && ctx.last_player_filter == Some(PlayerFilter::IteratedPlayer)
                && !matches!(predicate, IfResultPredicate::Otherwise);
            let (inner_effects, inner_choices) = with_preserved_lowering_context(
                ctx,
                |ctx| {
                    ctx.last_effect_id = Some(*condition);
                },
                |ctx| compile_effects(effects, ctx),
            )?;
            let predicate = effect_predicate_from_if_result(predicate.clone());
            let effect = Effect::new(
                crate::effects::IfEffect::if_then(*condition, predicate, inner_effects)
                    .with_per_player_result(per_player_result),
            );
            (vec![effect], inner_choices)
        }
        EffectAst::Conditionals(ConditionalEffectAst::ResolvedWhenResult {
            condition,
            predicate,
            effects,
        }) => {
            let (inner_effects, inner_choices) = with_preserved_lowering_context(
                ctx,
                |ctx| {
                    ctx.last_effect_id = Some(*condition);
                },
                |ctx| compile_effects(effects, ctx),
            )?;
            // "When its power becomes 20 this way" (Inferno of the Star
            // Mounts): the reflexive ability triggers only if the antecedent
            // left the source at that power (CR 603.12); no "if" is printed,
            // so nothing is rechecked on resolution.
            let power_gate = match predicate {
                IfResultPredicate::SourcePowerBecomes(power) => {
                    Some(crate::effect::Condition::ValueComparison {
                        left: Value::SourcePower,
                        operator: ironsmith_core::ValueComparisonOperator::Equal,
                        right: Value::Fixed(*power as i32),
                    })
                }
                _ => None,
            };
            let predicate = effect_predicate_from_if_result(predicate.clone());
            let mut effect =
                Effect::reflexive_trigger(*condition, predicate, inner_effects, inner_choices);
            if let Some(gate) = power_gate {
                effect = Effect::new(crate::effects::ReflexiveTriggerEffect {
                    intervening_if: Some(gate),
                    ..effect
                        .downcast_ref::<crate::effects::ReflexiveTriggerEffect>()
                        .expect("reflexive_trigger builds a reflexive trigger")
                        .clone()
                });
            }
            (vec![effect], Vec::new())
        }
        EffectAst::Conditionals(ConditionalEffectAst::TrailingIf { predicate, effects }) => {
            let predicate = predicate.clone();
            let (mut compiled, choices) =
                compile_conditional_ast(&predicate, effects, &[], true, ctx)?;
            let Some(lowered_conditional_effect) = compiled.pop() else {
                return Err(CardTextError::ParseError(
                    "trailing-if condition lowered without an effect".to_string(),
                ));
            };
            // A control condition folded into a lasting play permission
            // ("you may play it if you control a Kavu") is already gated.
            if lowered_conditional_effect
                .downcast_ref::<crate::effects::GrantPlayTaggedEffect>()
                .is_some_and(|grant| grant.while_player_controls.is_some())
            {
                compiled.push(lowered_conditional_effect);
                return Ok(Some((compiled, choices)));
            }
            let Some(lowered_conditional) =
                lowered_conditional_effect.downcast_ref::<crate::effects::ConditionalEffect>()
            else {
                return Err(CardTextError::ParseError(
                    "trailing-if condition did not lower to a conditional".to_string(),
                ));
            };
            // “Do X at the beginning of ... if ...” schedules the trigger
            // unconditionally. The trailing predicate belongs to its body.
            if let [scheduled] = lowered_conditional.if_true.as_slice()
                && lowered_conditional.if_false.is_empty()
                && let Some(schedule) = scheduled.downcast_ref::<crate::effects::ScheduleDelayedTriggerEffect>()
                && matches!(lowered_conditional.condition, crate::effect::Condition::TaggedObjectMatches(..))
            {
                let mut schedule = schedule.clone();
                schedule.effects = vec![Effect::new(crate::effects::ConditionalEffect::new(
                    lowered_conditional.condition.clone(), std::mem::take(&mut schedule.effects), vec![],
                ).with_surface(ironsmith_core::ConditionalSurface::TrailingIf))];
                compiled.push(Effect::new(schedule));
                return Ok(Some((compiled, choices)));
            }
            compiled.push(Effect::new(
                crate::effects::ConditionalEffect::new(
                    super::trailing_if_antecedent::narrow_trailing_condition_to_consequence_object(
                        lowered_conditional.condition.clone(),
                        &lowered_conditional.if_true,
                    ),
                    lowered_conditional.if_true.clone(),
                    lowered_conditional.if_false.clone(),
                )
                .with_surface(ironsmith_core::ConditionalSurface::TrailingIf),
            ));
            (compiled, choices)
        }
        EffectAst::Conditionals(ConditionalEffectAst::TrailingUnless { predicate, effects }) => {
            let predicate = PredicateAst::Not(Box::new(predicate.clone()));
            let (mut compiled, choices) =
                compile_conditional_ast(&predicate, effects, &[], true, ctx)?;
            let Some(lowered_conditional_effect) = compiled.pop() else {
                return Err(CardTextError::ParseError(
                    "trailing-unless condition lowered without an effect".to_string(),
                ));
            };
            let Some(lowered_conditional) =
                lowered_conditional_effect.downcast_ref::<crate::effects::ConditionalEffect>()
            else {
                return Err(CardTextError::ParseError(
                    "trailing-unless condition did not lower to a conditional".to_string(),
                ));
            };
            compiled.push(Effect::new(
                crate::effects::ConditionalEffect::new(
                    lowered_conditional.condition.clone(),
                    lowered_conditional.if_true.clone(),
                    lowered_conditional.if_false.clone(),
                )
                .with_surface(ironsmith_core::ConditionalSurface::TrailingUnless),
            ));
            (compiled, choices)
        }
        EffectAst::Conditionals(ConditionalEffectAst::Conditional {
            predicate,
            if_true,
            if_false,
        }) => compile_conditional_ast(predicate, if_true, if_false, false, ctx)?,
        _ => return Ok(None),
    };

    Ok(Some(compiled))
}

/// Lower a state conditional. `trailing` marks a condition written after
/// its consequence ("Destroy target creature if it's tapped", "Put a counter
/// on that creature if the exiled creature was a Thrull"): references in the
/// consequence were written before the condition's subject, so they keep
/// their own antecedents rather than binding to that subject, while a
/// trailing `it` may still name a target the consequence announced.
fn compile_conditional_ast(
    predicate: &PredicateAst,
    if_true: &[EffectAst],
    if_false: &[EffectAst],
    trailing: bool,
    ctx: &mut EffectLoweringContext,
) -> Result<(Vec<Effect>, Vec<ChooseSpec>), CardTextError> {
    let declared_player = match predicate {
        PredicateAst::Player(
            crate::cards::builders::PlayerPredicateAst::PlayerHasMoreCardsInHandThanYou {
                player: PlayerAst::Target,
            },
        ) => Some(PlayerFilter::Any),
        PredicateAst::Player(
            crate::cards::builders::PlayerPredicateAst::PlayerHasMoreCardsInHandThanYou {
                player: PlayerAst::TargetOpponent,
            },
        ) => Some(PlayerFilter::Opponent),
        _ => None,
    };
    let declared_choice = declared_player.map(|player| {
        ctx.last_player_filter = Some(PlayerFilter::Target(Box::new(player.clone())));
        ChooseSpec::target(ChooseSpec::Player(player))
    });
    let mut effective_if_true = if_true.to_vec();
    let predicate_names_explicit_subject = matches!(
        predicate,
        PredicateAst::TaggedMatches(tag, _) | PredicateAst::TaggedMatchedLastKnown(tag, _)
            if tag.as_str() != crate::tag::CompilerReferenceTag::It.as_str()
    );
    if let Some(antecedent) = predicate_object_filter_antecedent(predicate)
        && !(trailing && predicate_names_explicit_subject)
    {
        bind_condition_antecedent_in_effects(
            &mut effective_if_true,
            &antecedent,
            ConditionAntecedentBinding::IncludeRandomWithCountObjects,
        );
    }
    bind_random_count_condition_antecedent_in_effects(&mut effective_if_true, predicate);
    if let Some(counter_type) = predicate_source_counter_antecedent(predicate) {
        bind_condition_counter_antecedent_in_effects(&mut effective_if_true, counter_type);
    }
    bind_condition_it_counter_antecedent_in_effects(&mut effective_if_true, predicate);
    let saved_last_tag = ctx.last_object_tag.clone();
    // The predicate is evaluated before either branch runs, so it
    // reads the player context from before the branches.
    let saved_last_player = ctx.last_player_filter.clone();
    let saved_source_object_antecedent = ctx.source_object_antecedent;
    ctx.source_object_antecedent |= predicate.establishes_source_object_antecedent();
    let (mut true_effects, true_choices) = compile_effects(&effective_if_true, ctx)?;
    // In "if there are no cards exiled with this permanent, sacrifice
    // it", the surviving antecedent is the permanent, not a card that
    // a previous choice just removed from the linked collection.
    if let PredicateAst::ValueComparison {
        left: Value::Count(filter),
        operator: ironsmith_core::ValueComparisonOperator::LessThanOrEqual,
        right: Value::Fixed(0),
    } = predicate
        && filter.zone == Some(crate::zone::Zone::Exile)
        && filter.source_surface.is_some()
        && filter.tagged_constraints.iter().any(|constraint|
            constraint.tag.as_str() == "__source_exiled__")
        && let [effect] = true_effects.as_mut_slice()
        && let Some(sacrifice) = effect.downcast_ref::<crate::effects::SacrificeTargetEffect>()
        && let ChooseSpec::Object(object) = sacrifice.target.base()
        && matches!(object.tagged_constraints.as_slice(), [constraint]
            if constraint.relation == TaggedOpbjectRelation::SameObjectId)
    {
        let mut sacrifice = sacrifice.clone();
        sacrifice.target = ChooseSpec::Source;
        *effect = Effect::new(sacrifice);
    }
    let true_last_tag = ctx.last_object_tag.clone();
    ctx.last_object_tag = saved_last_tag.clone();
    ctx.source_object_antecedent =
        saved_source_object_antecedent || predicate.establishes_source_object_antecedent();
    let (mut false_effects, false_choices) = compile_effects(if_false, ctx)?;
    // "Gain life equal to its mana value. Otherwise, lose that much life."
    // The mutually exclusive branch shares the amount expression. It cannot
    // read a gain receipt, and the previous zone move only counts objects.
    if let ([gain], [loss]) = (true_effects.as_slice(), false_effects.as_mut_slice())
        && let Some(gain) = gain.downcast_ref::<crate::effects::GainLifeEffect>()
        && let Some(lose) = loss.downcast_ref::<crate::effects::LoseLifeEffect>()
        && matches!(gain.amount.unhinted(), Value::ManaValueOf(_))
        && matches!(lose.amount.unhinted(), Value::EffectValue(_))
        && matches!(gain.player.base(), ChooseSpec::Player(player) if *player == lose.player)
    {
        let mut bound = lose.clone();
        bound.amount = gain.amount.clone();
        *loss = Effect::new(bound);
    }
    ctx.source_object_antecedent = saved_source_object_antecedent;
    let predicate_references_it = predicate_uses_implicit_object_reference(predicate)
        || predicate_references_tag(predicate, crate::tag::CompilerReferenceTag::It.as_str());

    // A leading condition's `it` precedes every target its consequence
    // announces; with an established source antecedent it names the source
    // ("When you do, if it has four or more quest counters on it, put a
    // +1/+1 counter on target creature you control").
    // A trailing condition's `it` ("Exile target creature if its power ...")
    // names the target its own consequence announces, even when an earlier
    // antecedent (an additional-cost reveal) is still in scope.
    // A postcondition gates the modification, not the announced target.
    // Publish its identity even when the condition itself does not read it,
    // so a later action can use that object on either path.
    let exports_modified_target = trailing
        && matches!(true_choices.as_slice(), [choice] if choice.is_target()
            && choose_spec_targets_object(choice)
            && tagged_alias_for_choice(&true_effects, choice).is_some())
        && true_effects.iter().any(|e| e.downcast_ref::<crate::effects::TaggedEffect>()
            .is_some_and(|t| t.effect.downcast_ref::<crate::effects::ApplyContinuousEffect>().is_some()));
    let antecedent_choice = if (predicate_references_it || exports_modified_target)
        && (trailing || (saved_last_tag.is_none() && !saved_source_object_antecedent))
    {
        let mut antecedent_choice = None;
        for choice in true_choices.iter().chain(false_choices.iter()) {
            if choice.is_target() && choose_spec_targets_object(choice) {
                antecedent_choice = Some(choice.clone());
                break;
            }
        }
        antecedent_choice
    } else {
        None
    };

    let mut condition_reference_tag = saved_last_tag.clone();
    let mut prelude = Vec::new();
    if let Some(choice) = declared_choice.as_ref() {
        prelude.push(Effect::new(crate::effects::TargetOnlyEffect::explicit(
            choice.clone(),
        )));
    }
    if let Some(choice) = antecedent_choice.clone() {
        let tag = if let Some(existing) = tagged_alias_for_choice(&true_effects, &choice) {
            existing
        } else {
            ctx.next_tag("targeted")
        };
        prelude.push(Effect::new(crate::effects::TargetOnlyEffect::new(choice)).tag(tag.clone()));
        condition_reference_tag = Some(tag);
    }
    // The antecedent prelude announces the branch's target once (CR 115.1,
    // 601.2c). The branch, compiled in isolation, re-exposed that same
    // choice through its own synthetic declaration, and a replacement it
    // registers ("If an artifact or creature spell is countered this way,
    // put that card onto the battlefield ... instead", Desertion) names the
    // announced object rather than choosing another one. Drop the duplicate
    // declaration and bind such registrations to the prelude's tag, so the
    // action after the conditional consumes the single announced target.
    let true_effects = match (antecedent_choice.as_ref(), condition_reference_tag.as_ref()) {
        (Some(choice), Some(tag)) => true_effects
            .into_iter()
            .enumerate()
            .filter(|(index, effect)| {
                *index != 0
                    || effect
                        .downcast_ref::<crate::effects::TargetOnlyEffect>()
                        .is_none_or(|target| target.explicit_declaration || &target.target != choice)
            })
            .map(|(_, effect)| {
                match effect.downcast_ref::<crate::effects::RegisterZoneReplacementEffect>() {
                    Some(replacement) if &replacement.target == choice => {
                        let mut replacement = replacement.clone();
                        replacement.target = ChooseSpec::Tagged(tag.clone().into());
                        Effect::new(replacement)
                    }
                    _ => effect,
                }
            })
            .collect::<Vec<_>>(),
        _ => true_effects,
    };

    let original_last_tag = ctx.last_object_tag.clone();
    ctx.last_object_tag = condition_reference_tag.clone().or(saved_last_tag.clone());
    let original_source_object_antecedent = ctx.source_object_antecedent;
    if ctx.last_object_tag.is_none()
        && antecedent_choice.is_none()
        && predicate_uses_implicit_object_reference(predicate)
    {
        ctx.source_object_antecedent = true;
    }
    // A predicate naming the declared target player ("if target
    // opponent controls more lands than you") reads it from before the
    // branches, which may have moved the player context elsewhere.
    let predicate_names_target_player = matches!(
        predicate,
        PredicateAst::Player(
            crate::cards::builders::PlayerPredicateAst::PlayerControlsMoreThanYou {
                player: PlayerAst::Target | PlayerAst::TargetOpponent,
                ..
            }
        )
    );
    // A leading condition ("Then if that player has more cards in hand than
    // you, return ...") likewise reads its "that player" from the discourse
    // before the branches; a branch's own player (the returned card's owner)
    // must not become the condition's antecedent. A trailing condition may
    // still name a player its consequence introduced.
    let branch_last_player = (predicate_names_target_player || !trailing)
        .then(|| std::mem::replace(&mut ctx.last_player_filter, saved_last_player));
    let condition = compile_condition_from_predicate_ast(predicate, ctx, &condition_reference_tag)?;
    if let Some(branch_last_player) = branch_last_player {
        ctx.last_player_filter = branch_last_player;
    }
    ctx.last_object_tag = original_last_tag;
    ctx.source_object_antecedent = original_source_object_antecedent;

    let true_effects = if matches!(predicate, PredicateAst::ItIsSoulbondPaired)
        && let Some(reference_tag) = condition_reference_tag.as_ref()
    {
        set_effects_tag_relation(
            true_effects,
            reference_tag.as_str(),
            TaggedOpbjectRelation::IsTaggedObject,
            TaggedOpbjectRelation::SoulbondPartnerOfTagged,
        )
    } else {
        true_effects
    };

    // "For as long as they remain exiled, you may play them if you control a
    // Wizard." (Flameshape, Possibility Technician): the control condition
    // gates each use of the lasting permission, not its creation, so it
    // belongs to the permission rather than to a resolution-time branch.
    let true_effects = match (true_effects.as_slice(), false_effects.is_empty(), &condition) {
        (
            [grant],
            true,
            crate::effect::Condition::PlayerControls {
                player: PlayerFilter::You,
                filter,
            },
        ) if prelude.is_empty()
            && grant
                .downcast_ref::<crate::effects::GrantPlayTaggedEffect>()
                .is_some_and(|grant| {
                    grant.duration == crate::effects::GrantPlayTaggedDuration::ForAsLongAsExiled
                        && grant.player == PlayerFilter::You
                        && grant.while_player_controls.is_none()
                        && grant.control_duration.is_none()
                        && grant.during_turns_counter_put_on_source.is_none()
                        && grant.during_turns_attacked_with.is_none()
                        && !grant.during_turns_cast_another_spell
                        && !grant.while_on_top_of_library
                }) =>
        {
            let mut gated = grant
                .downcast_ref::<crate::effects::GrantPlayTaggedEffect>()
                .expect("checked above")
                .clone();
            gated.while_player_controls = Some(filter.clone());
            ctx.last_object_tag = true_last_tag.clone().or_else(|| saved_last_tag.clone());
            return Ok((vec![Effect::new(gated)], true_choices));
        }
        _ => true_effects,
    };
    // "You may cast it if ... . If you don't, put it into your hand." The
    // "if you don't" fallback reads the optional action's result, which never
    // exists when the condition fails; it runs then as well (the card was
    // not cast), so it follows the conditional instead of living inside it.
    let mut trailing_fallback = None;
    let mut true_effects = true_effects;
    if false_effects.is_empty()
        && let Some(last) = true_effects.last()
        && let Some(fallback) = last.downcast_ref::<crate::effects::IfEffect>()
        && fallback.predicate == crate::effect::EffectPredicate::DidNotHappen
        && fallback.else_.is_empty()
        && true_effects[..true_effects.len() - 1].iter().any(|effect| {
            effect
                .downcast_ref::<crate::effects::WithIdEffect>()
                .is_some_and(|with_id| {
                    // Only an optional cast is a separate action whose
                    // absence the fallback observes. A payment or other
                    // action offered by the condition ("If it's greater,
                    // you may pay {X}. If you do, ... If you don't, ...",
                    // Transmute Artifact) keeps both results in its branch.
                    with_id.id == fallback.condition
                        && with_id
                            .effect
                            .downcast_ref::<crate::effects::MayEffect<Effect>>()
                            .is_some_and(|may| may.effects.iter().any(effect_offers_cast))
                })
        })
    {
        trailing_fallback = true_effects.pop();
    }
    // "You may cast that card ... if ... . Otherwise, put it into your
    // hand." (Bre of Clan Stoutarm): the card goes to its owner's hand
    // whenever it isn't cast, including when the eligible cast is declined.
    let true_effects = match (true_effects.as_slice(), false_effects.as_slice()) {
        // If a searched card qualifies for optional placement, "otherwise,
        // put that card into your hand" also covers declining the placement.
        // Both destinations must refer to the same card, not its move result.
        ([may], [fallback])
            if (|| {
                let crate::effect::Condition::TaggedObjectMatches(tag, _) = &condition else {
                    return false;
                };
                let Some(optional) = may.downcast_ref::<crate::effects::MayEffect<Effect>>() else {
                    return false;
                };
                let [placement] = optional.effects.as_slice() else { return false };
                let Some(placement) = placement.downcast_ref::<crate::effects::MoveToZoneEffect>()
                else { return false };
                let Some(otherwise) = fallback.downcast_ref::<crate::effects::MoveToZoneEffect>()
                else { return false };
                placement.zone == Zone::Battlefield
                    && matches!(placement.target.unhinted(), ChooseSpec::Tagged(input) if input == tag)
                    && otherwise.zone == Zone::Hand
                    && otherwise.target == placement.target
            })() =>
        {
            let id = ctx.next_effect_id();
            vec![
                Effect::with_id(id.0, may.clone()),
                Effect::if_then(id, crate::effect::EffectPredicate::WasDeclined, false_effects.clone()),
            ]
        }
        ([may], [fallback])
            if may
                .downcast_ref::<crate::effects::MayEffect<Effect>>()
                .is_some_and(|may| {
                    matches!(may.effects.as_slice(), [cast]
                        if cast.downcast_ref::<crate::effects::CastTaggedEffect>().is_some_and(|cast| {
                            fallback.downcast_ref::<crate::effects::MoveToZoneEffect>().is_some_and(|moved| {
                                moved.zone == Zone::Hand
                                    && matches!(moved.target.unhinted(), ChooseSpec::Tagged(tag) if *tag == cast.tag)
                            })
                        }))
                }) =>
        {
            // "if the spell's mana value is ..." (CR 601.3e): the condition
            // names the prospective spell, so the cast itself also requires
            // the proposed spell (the face being cast) to satisfy it.
            let may = match &condition {
                crate::effect::Condition::ValueComparison {
                    left: crate::effect::Value::ManaValueOf(spec),
                    operator,
                    right,
                } => {
                    let may_effect = may
                        .downcast_ref::<crate::effects::MayEffect<Effect>>()
                        .expect("checked above");
                    let cast = may_effect.effects[0]
                        .downcast_ref::<crate::effects::CastTaggedEffect>()
                        .expect("checked above");
                    if matches!(spec.unhinted(), ChooseSpec::Tagged(tag) if *tag == cast.tag) {
                        let bound = Box::new(right.clone());
                        let comparison = match operator {
                            crate::effect::ValueComparisonOperator::GreaterThan => {
                                crate::filter::Comparison::GreaterThanExpr(bound)
                            }
                            crate::effect::ValueComparisonOperator::GreaterThanOrEqual => {
                                crate::filter::Comparison::GreaterThanOrEqualExpr(bound)
                            }
                            crate::effect::ValueComparisonOperator::Equal => {
                                crate::filter::Comparison::EqualExpr(bound)
                            }
                            crate::effect::ValueComparisonOperator::LessThan => {
                                crate::filter::Comparison::LessThanExpr(bound)
                            }
                            crate::effect::ValueComparisonOperator::LessThanOrEqual => {
                                crate::filter::Comparison::LessThanOrEqualExpr(bound)
                            }
                            crate::effect::ValueComparisonOperator::NotEqual => {
                                crate::filter::Comparison::NotEqualExpr(bound)
                            }
                        };
                        let mut cast = cast.clone();
                        cast.required_spell = Some(ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                            mana_value: Some(comparison),
                            ..ironsmith_core::filter_model::ObjectFilterFields::from(ObjectFilter::default())
                        }));
                        let mut may_effect = may_effect.clone();
                        may_effect.effects[0] = Effect::new(cast);
                        Effect::new(may_effect)
                    } else {
                        may.clone()
                    }
                }
                _ => may.clone(),
            };
            let id = ctx.next_effect_id();
            let gated_by_spell = may
                .downcast_ref::<crate::effects::MayEffect<Effect>>()
                .and_then(|may| may.effects.first())
                .and_then(|cast| cast.downcast_ref::<crate::effects::CastTaggedEffect>())
                .is_some_and(|cast| cast.required_spell.is_some());
            let lowered = vec![
                Effect::with_id(id.0, may),
                Effect::if_then(
                    id,
                    crate::effect::EffectPredicate::DidNotHappen,
                    false_effects.clone(),
                ),
            ];
            // The cast's own prospective-spell requirement replaces the card
            // mana value pre-check (a split half or an Adventure can qualify
            // where the whole card doesn't); a card not cast goes to hand.
            if gated_by_spell {
                prelude.extend(lowered);
                prelude.extend(trailing_fallback);
                ctx.last_object_tag = condition_reference_tag.clone().or(saved_last_tag.clone());
                let mut choices = true_choices;
                if let Some(choice) = declared_choice {
                    push_choice(&mut choices, choice);
                }
                for choice in false_choices {
                    push_choice(&mut choices, choice);
                }
                if let Some(choice) = antecedent_choice {
                    push_choice(&mut choices, choice);
                }
                return Ok((prelude, choices));
            }
            lowered
        }
        _ => true_effects,
    };
    let conditional = if true_effects.is_empty() && false_effects.is_empty() {
        // A bare state gate ("When this ability resolves for the third time
        // this turn, ..." - Gimli) exists only so a later result follow-up can
        // read whether the condition matched, even when that follow-up lowers
        // as a separate statement.
        Effect::new(
            crate::effects::ConditionalEffect::if_only(condition, true_effects)
                .with_condition_result(true),
        )
    } else if false_effects.is_empty() {
        Effect::conditional_only(condition, true_effects)
    } else {
        Effect::conditional(condition, true_effects, false_effects)
    };
    prelude.push(conditional);
    prelude.extend(trailing_fallback);

    if ctx.iterated_object && if_false.is_empty()
        && ironsmith_compiler_resolve::reference_resolution::effects_only_create_tokens(if_true)
        && true_last_tag.as_ref().is_some_and(|tag| tag.as_str().starts_with("created_"))
    {
        ctx.last_object_tag = true_last_tag;
    } else if let Some(reference_tag) = condition_reference_tag {
        ctx.last_object_tag = Some(reference_tag);
    } else if if_false.is_empty() {
        ctx.last_object_tag = true_last_tag.clone().or(saved_last_tag.clone());
    } else {
        ctx.last_object_tag = saved_last_tag.clone();
    }

    let mut choices = true_choices;
    if let Some(choice) = declared_choice {
        push_choice(&mut choices, choice);
    }
    for choice in false_choices {
        push_choice(&mut choices, choice);
    }
    if let Some(choice) = antecedent_choice {
        push_choice(&mut choices, choice);
    }
    Ok((prelude, choices))
}

fn predicate_uses_implicit_object_reference(predicate: &PredicateAst) -> bool {
    match predicate {
        PredicateAst::ItIsLandCard
        | PredicateAst::UnpairedCreaturesCanPair
        | PredicateAst::ItIsSoulbondPaired
        | PredicateAst::ItMatches(_)
        | PredicateAst::ItMatchedLastKnown(_)
        | PredicateAst::TargetMatches(_) => true,
        PredicateAst::Not(inner) => predicate_uses_implicit_object_reference(inner),
        PredicateAst::And(left, right) | PredicateAst::Or(left, right) => {
            predicate_uses_implicit_object_reference(left)
                || predicate_uses_implicit_object_reference(right)
        }
        _ => false,
    }
}

/// Whether an optional action is (or contains) casting a spell.
fn effect_offers_cast(effect: &Effect) -> bool {
    if effect.downcast_ref::<crate::effects::CastTaggedEffect>().is_some()
        || effect.downcast_ref::<crate::effects::CastSourceEffect>().is_some()
    {
        return true;
    }
    let mut found = false;
    effect.visit_child_effects(&mut |child| found |= effect_offers_cast(child));
    found
}

#[cfg(test)]
mod collective_otherwise_scope_tests {
    use super::*;
    use crate::cards::builders::LifeResourceActionAst;

    fn lower_followup(predicate: IfResultPredicate, in_player_loop: bool) -> crate::effect::Effect {
        let mut ctx = EffectLoweringContext::new();
        ctx.last_player_filter = Some(PlayerFilter::IteratedPlayer);
        ctx.iterated_player = in_player_loop;
        let ast = EffectAst::Conditionals(ConditionalEffectAst::ResolvedIfResult {
            condition: crate::effect::EffectId(77),
            predicate,
            effects: vec![EffectAst::subject_verb(
                SubjectVerbRoleAst::AffectedPlayer,
                PlayerAst::You,
                SubjectVerbActionAst::LifeResources(LifeResourceActionAst::Draw {
                    count: Value::Fixed(1),
                }),
            )],
        });
        let (mut effects, choices) = try_compile_stack_and_condition_effect(&ast, &mut ctx)
            .unwrap()
            .unwrap();
        assert!(choices.is_empty());
        assert_eq!(effects.len(), 1);
        effects.remove(0)
    }

    #[test]
    fn collective_otherwise_does_not_inherit_participant_partition() {
        let effect = lower_followup(IfResultPredicate::Otherwise, false);
        let condition = effect.as_if_effect().unwrap();
        assert!(!condition.per_player_result);
        assert_eq!(condition.condition, crate::effect::EffectId(77));
        assert_eq!(condition.predicate, EffectPredicate::DidNotHappen);
    }

    #[test]
    fn explicit_participant_conditions_keep_partition_binding() {
        for predicate in [
            IfResultPredicate::Did,
            IfResultPredicate::DidNot,
            IfResultPredicate::ExplicitDidNot,
        ] {
            assert!(
                lower_followup(predicate, false)
                    .as_if_effect()
                    .unwrap()
                    .per_player_result
            );
        }
    }

    #[test]
    fn condition_inside_participant_loop_does_not_repeat_all_participants() {
        for predicate in [
            IfResultPredicate::Did,
            IfResultPredicate::DidNot,
            IfResultPredicate::Otherwise,
        ] {
            assert!(
                !lower_followup(predicate, true)
                    .as_if_effect()
                    .unwrap()
                    .per_player_result
            );
        }
    }
}
