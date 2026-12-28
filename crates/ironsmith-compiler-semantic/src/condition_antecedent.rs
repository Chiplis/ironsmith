use crate::model::ast::TokenCopySourceAst;
use crate::cards::builders::{
    CharacteristicActionAst, ControlActionAst, CounterActionAst, DamageActionAst, EffectAst,
    GrantActionAst, GrantedAbilityAst, KeywordActionAst, LibraryActionAst, ObjectChoiceEffectAst,
    PermanentStateActionAst, PlayerPredicateAst, PredicateAst, RevealLookActionAst,
    SourcePredicateAst, StatChangeActionAst, SubjectVerbActionAst, TargetAst, TokenActionAst,
    ZoneMoveActionAst,
};
use crate::effect::Value;
use crate::filter::{ObjectFilter, TaggedOpbjectRelation};
use crate::object::CounterType;

use crate::model_impl::visit::for_each_nested_effects_mut;

/// A resolution-time object choice that is grammatically nested inside the
/// following action (for example, "gains control of one of those lands of
/// their choice").  Reference tracking deliberately does not export this tag
/// until the consuming action runs, so an earlier subject such as "that
/// creature's controller" still resolves against the trigger object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConditionAntecedentBinding {
    TaggedItOnly,
    IncludeRandomWithCountObjects,
    RandomWithCountObjectsOnly,
}

pub fn predicate_object_filter_antecedent(predicate: &PredicateAst) -> Option<ObjectFilter> {
    if let PredicateAst::And(attached, history) = predicate
        && matches!(attached.as_ref(), PredicateAst::AttachedToSourceMatches(_))
        && matches!(history.as_ref(),PredicateAst::ValueComparison {left:Value::DamageHistory(query),..}
            if matches!(query.sources,ironsmith_core::DamageHistorySources::SourceAttachedObject))
    {
        // History is about the equipped host, and the consequence's "it"
        // names that host. A resolution prelude captures the current host (or
        // the departed Equipment's LKI), not a live attachment-filter scan.
        return Some(ObjectFilter::tagged(
            crate::tag::CompilerReferenceTag::Equipped.key(),
        ));
    }
    // "If that Equipment was attached to a creature, Unforge deals 2 damage
    // to that creature": the consequence names the attachment's former host.
    let attached_host = |tag: ironsmith_core::TagKey, filter: &ObjectFilter| {
        filter.attached_to_object.as_ref().map(|host| {
            host.as_ref()
                .clone()
                .match_tagged(tag, TaggedOpbjectRelation::WasHostOfTaggedObject)
        })
    };
    match predicate {
        PredicateAst::ItMatchedLastKnown(filter) if filter.attached_to_object.is_some() => {
            return attached_host(crate::tag::CompilerReferenceTag::It.key().into(), filter);
        }
        PredicateAst::TaggedMatchedLastKnown(tag, filter) if filter.attached_to_object.is_some() => {
            return attached_host(tag.into(), filter);
        }
        _ => {}
    }
    match predicate {
        // "if enchanted creature is untapped, tap it": the tagged condition
        // subject is the antecedent for "it" in the body effects.
        PredicateAst::TaggedMatches(tag, _) | PredicateAst::TaggedMatchedLastKnown(tag, _) => Some(ObjectFilter::tagged(tag.clone())),
        // "put a +1/+1 counter on enchanted creature if it attacked or
        // blocked since your last upkeep. Otherwise, remove a counter from
        // it": the tested object is the enchanted permanent.
        PredicateAst::EnchantedPermanentAttackedOrBlockedSinceLastUpkeep => Some(
            ObjectFilter::tagged(crate::tag::CompilerReferenceTag::Enchanted.key()),
        ),
        PredicateAst::AttachedToSourceMatches(tested) => {
            // The attachment's host is the referent; the tested property
            // (for example flying) is not a restriction on later references.
            let mut host = ObjectFilter::default();
            host.with_attached_object = Some(Box::new(ObjectFilter::source()));
            // "If enchanted Equipment is attached to a creature, ...
            // that creature" names the second host. Resolve both attachment
            // links when the condition is rechecked, since either may move.
            if let Some(outer) = tested.attached_to_object.as_ref() {
                let equipment = host;
                host = outer.as_ref().clone();
                host.with_attached_object = Some(Box::new(equipment));
            }
            // "if enchanted creature is red, tap it" (Ray of Frost): the
            // consequence names the host by the pronoun it was written with.
            host.source_surface = Some(ironsmith_core::SourceReferenceSurface::ThisPermanentType(
                "it".to_string(),
            ));
            Some(host)
        }
        PredicateAst::TurnHistory(crate::cards::builders::TurnHistoryPredicateAst::AnotherOpponentControlsPotentialTarget { filter }) => {
            let mut candidates = filter.clone();
            candidates.controller = Some(crate::filter::PlayerFilter::Opponent);
            let mut targetability = ironsmith_core::TargetabilityConstraint::by_stack_object(
                crate::filter::ObjectRef::Tagged(crate::tag::CompilerReferenceTag::Triggering.bind().into()),
            );
            targetability.exclude_current_target_controllers = true;
            candidates.could_be_targeted_by = Some(targetability);
            candidates.source_surface = Some(ironsmith_core::SourceReferenceSurface::ThisPermanentType("those permanents".to_owned()));
            candidates.set_one_of_tagged_set_surface(true);
            Some(candidates)
        },
        PredicateAst::And(left, right) => match (
            predicate_object_filter_antecedent(left),
            predicate_object_filter_antecedent(right),
        ) {
            (Some(left), Some(right)) if left == right => Some(left),
            (Some(antecedent), None) | (None, Some(antecedent)) => Some(antecedent),
            _ => None,
        },
        // Either branch of an `or` can make the condition true, so it only
        // establishes an object antecedent when both branches explicitly name
        // the same tagged object. Existential/count predicates and negations
        // describe game state; their filters are not discourse referents.
        PredicateAst::Or(left, right) => match (
            predicate_object_filter_antecedent(left),
            predicate_object_filter_antecedent(right),
        ) {
            (Some(left), Some(right)) if left == right => Some(left),
            _ => None,
        },
        _ => None,
    }
}

fn predicate_random_count_object_filter_antecedent(
    predicate: &PredicateAst,
) -> Option<ObjectFilter> {
    match predicate {
        PredicateAst::ValueComparison { left, right, .. } => {
            match (left.unhinted(), right.unhinted()) {
                (Value::Count(left), Value::Count(right)) if left == right => Some(left.clone()),
                (Value::Count(filter), value) | (value, Value::Count(filter))
                    if !matches!(value, Value::Count(_)) =>
                {
                    Some(filter.clone())
                }
                _ => None,
            }
        }
        PredicateAst::ValueIsPrime(value) => match value.unhinted() {
            Value::Count(filter) => Some(filter.clone()),
            _ => None,
        },
        PredicateAst::Player(PlayerPredicateAst::PlayerHasAtLeast { filter, .. })
        | PredicateAst::Player(PlayerPredicateAst::PlayerControlsExactly { filter, .. })
        | PredicateAst::Player(PlayerPredicateAst::PlayerHasAtLeastWithDifferentPowers {
            filter,
            ..
        }) => Some(filter.clone()),
        PredicateAst::And(left, right) => match (
            predicate_random_count_object_filter_antecedent(left),
            predicate_random_count_object_filter_antecedent(right),
        ) {
            (Some(left), Some(right)) if left == right => Some(left),
            (Some(antecedent), None) | (None, Some(antecedent)) => Some(antecedent),
            _ => None,
        },
        PredicateAst::Or(left, right) => match (
            predicate_random_count_object_filter_antecedent(left),
            predicate_random_count_object_filter_antecedent(right),
        ) {
            (Some(left), Some(right)) if left == right => Some(left),
            _ => None,
        },
        _ => None,
    }
}

pub fn predicate_source_counter_antecedent(predicate: &PredicateAst) -> Option<CounterType> {
    match predicate {
        PredicateAst::Source(SourcePredicateAst::SourceHasCounterAtLeast {
            counter_type, ..
        }) => Some(*counter_type),
        // "if it has three or more ritual counters on it, remove them"
        // (Heirloom Mirror): the threshold comparison over the source's own
        // counters of one kind names those counters as the antecedent.
        PredicateAst::ValueComparison {
            left,
            operator:
                crate::effect::ValueComparisonOperator::GreaterThanOrEqual
                | crate::effect::ValueComparisonOperator::GreaterThan,
            ..
        } => match left.unhinted() {
            Value::CountersOnSource(counter_type) => Some(*counter_type),
            Value::CountersOn(spec, Some(counter_type))
                if matches!(spec.base(), crate::target::ChooseSpec::Source) =>
            {
                Some(*counter_type)
            }
            _ => None,
        },
        PredicateAst::And(left, right) => match (
            predicate_source_counter_antecedent(left),
            predicate_source_counter_antecedent(right),
        ) {
            (Some(left), Some(right)) if left == right => Some(left),
            (Some(counter_type), None) | (None, Some(counter_type)) => Some(counter_type),
            _ => None,
        },
        _ => None,
    }
}

fn bind_random_those_filter(filter: &mut ObjectFilter, antecedent: &ObjectFilter) {
    let mut replacement = antecedent.clone();
    merge_filter_overlay(&mut replacement, filter.clone());
    *filter = replacement;
}

fn bind_condition_antecedent_in_target(
    target: &mut TargetAst,
    antecedent: &ObjectFilter,
    mode: ConditionAntecedentBinding,
) {
    match target {
        TargetAst::Object(filter, _, _)
            if !matches!(mode, ConditionAntecedentBinding::RandomWithCountObjectsOnly) =>
        {
            bind_condition_filter_antecedent(filter, antecedent);
        }
        // "if enchanted creature is untapped, tap it": a bare `it` target
        // binds to the condition subject.
        TargetAst::Tagged(tag, span)
            if tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str()
                && !matches!(mode, ConditionAntecedentBinding::RandomWithCountObjectsOnly) =>
        {
            // The pronoun is an anaphoric reference, never a new target
            // announcement: its span is the reference span.
            *target = TargetAst::Object(antecedent.clone(), None, *span);
        }
        TargetAst::WithCount(inner, count) => {
            if matches!(
                mode,
                ConditionAntecedentBinding::IncludeRandomWithCountObjects
                    | ConditionAntecedentBinding::RandomWithCountObjectsOnly
            ) && count.random
            {
                if let TargetAst::Object(filter, _, _) = inner.as_mut() {
                    let references_it = filter.tagged_constraints.iter().any(|constraint| {
                        constraint.tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str()
                            && matches!(constraint.relation, TaggedOpbjectRelation::IsTaggedObject)
                    });
                    if references_it {
                        bind_condition_filter_antecedent(filter, antecedent);
                    } else if filter.tagged_constraints.is_empty() && filter.with_counter.is_none()
                    {
                        bind_random_those_filter(filter, antecedent);
                    }
                } else {
                    bind_condition_antecedent_in_target(
                        inner,
                        antecedent,
                        ConditionAntecedentBinding::TaggedItOnly,
                    );
                }
            } else if !matches!(mode, ConditionAntecedentBinding::RandomWithCountObjectsOnly) {
                bind_condition_antecedent_in_target(inner, antecedent, mode);
            }
        }
        _ => {}
    }
}

fn target_establishes_body_object_antecedent(target: &TargetAst) -> bool {
    match target {
        TargetAst::Source(_)
        | TargetAst::AnyTarget(_)
        | TargetAst::AnyOtherTarget(_)
        | TargetAst::ObjectOrPlayer(_, _, _)
        | TargetAst::Object(_, _, _) => true,
        TargetAst::Tagged(tag, _) => tag.as_str() != crate::tag::CompilerReferenceTag::It.as_str(),
        TargetAst::WithCount(inner, _) | TargetAst::WithCountValue(inner, _, _) => {
            target_establishes_body_object_antecedent(inner)
        }
        TargetAst::PlayerOrPlaneswalker(_, _)
        | TargetAst::AttackedPlayerOrPlaneswalker(_)
        | TargetAst::Spell(_)
        | TargetAst::Player(_, _) => false,
    }
}

fn effect_establishes_body_object_antecedent(effect: &EffectAst) -> bool {
    match effect {
        EffectAst::SubjectVerb(subject_verb) => match &subject_verb.action {
            SubjectVerbActionAst::PermanentState(PermanentStateActionAst::Tap { target })
            | SubjectVerbActionAst::PermanentState(PermanentStateActionAst::Untap { target })
            | SubjectVerbActionAst::PermanentState(PermanentStateActionAst::TapOrUntap {
                target,
            })
            | SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::ReturnToBattlefield { target, .. })
            | SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::MoveToZone { target, .. })
            | SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::Destroy { target, .. })
            | SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::Exile { target, .. })
            | SubjectVerbActionAst::Damage(DamageActionAst::DealDamage { target, .. })
            | SubjectVerbActionAst::Damage(DamageActionAst::DealDamageEqualToPower {
                target,
                ..
            })
            | SubjectVerbActionAst::Control(ControlActionAst::GainControl { target, .. })
            | SubjectVerbActionAst::Counters(CounterActionAst::PutCounters { target, .. })
            | SubjectVerbActionAst::Counters(CounterActionAst::PutCounterChoice {
                target, ..
            })
            | SubjectVerbActionAst::Counters(CounterActionAst::RemoveUpToAnyCounters {
                target,
                ..
            })
            | SubjectVerbActionAst::StatChanges(StatChangeActionAst::Pump { target, .. })
            | SubjectVerbActionAst::StatChanges(StatChangeActionAst::PumpForEach {
                target, ..
            })
            | SubjectVerbActionAst::Grants(GrantActionAst::GrantAbilitiesToTarget {
                target, ..
            })
            | SubjectVerbActionAst::Grants(GrantActionAst::GrantToTarget { target, .. })
            | SubjectVerbActionAst::Grants(GrantActionAst::GrantActivationCostAlternative { target, .. })
            | SubjectVerbActionAst::StatChanges(StatChangeActionAst::RemoveAbilitiesFromTarget {
                target,
                ..
            })
            | SubjectVerbActionAst::Grants(GrantActionAst::GrantAbilitiesChoiceToTarget {
                target,
                ..
            })
            | SubjectVerbActionAst::TargetOnly { target, .. } => {
                target_establishes_body_object_antecedent(target)
            }
            // These actions export a generated or selected object set when a
            // later body clause references `it`/`those`. Once one occurs, the
            // condition subject is no longer the body's newest antecedent.
            SubjectVerbActionAst::Library(LibraryActionAst::Mill { .. })
            | SubjectVerbActionAst::KeywordActions(KeywordActionAst::Discover { .. })
            | SubjectVerbActionAst::Library(LibraryActionAst::ManifestTopCardOfLibrary)
            | SubjectVerbActionAst::Library(LibraryActionAst::DescribedTopCardFaceDown { .. })
            | SubjectVerbActionAst::Library(LibraryActionAst::CloakTopCardOfLibrary)
            | SubjectVerbActionAst::KeywordActions(KeywordActionAst::ManifestCardFromHand)
            | SubjectVerbActionAst::KeywordActions(KeywordActionAst::CollectEvidence { .. })
            | SubjectVerbActionAst::KeywordActions(KeywordActionAst::EmpowerJace { .. })
            | SubjectVerbActionAst::KeywordActions(KeywordActionAst::Amass { .. })
            | SubjectVerbActionAst::KeywordActions(KeywordActionAst::Populate { .. })
            | SubjectVerbActionAst::Tokens(TokenActionAst::CreateTokenCopy { .. })
            | SubjectVerbActionAst::Tokens(TokenActionAst::CreateTokenWithMods { .. }) => true,
            _ => false,
        },
        EffectAst::ObjectChoices(ObjectChoiceEffectAst::ChooseObjects { .. })
        | EffectAst::ObjectChoices(ObjectChoiceEffectAst::ChooseObjectsWithAggregateConstraint {
            ..
        })
        | EffectAst::ObjectChoices(ObjectChoiceEffectAst::ChooseSourceLinkedCollection { .. })
        | EffectAst::ObjectChoices(ObjectChoiceEffectAst::ChooseObjectsAcrossZones { .. }) => true,
        _ => false,
    }
}

fn bind_condition_antecedent_in_effect(
    effect: &mut EffectAst,
    antecedent: &ObjectFilter,
    mode: ConditionAntecedentBinding,
) -> bool {
    // Only an object reference that was already explicit in the body shadows
    // the condition antecedent. An `it` target resolved below still belongs to
    // the condition and must not prevent later `it` targets from resolving to
    // that same antecedent.
    let establishes_body_antecedent = effect_establishes_body_object_antecedent(effect);
    match effect {
        EffectAst::SubjectVerb(subject_verb) => match &mut subject_verb.action {
            SubjectVerbActionAst::PermanentState(PermanentStateActionAst::Tap { target })
            | SubjectVerbActionAst::PermanentState(PermanentStateActionAst::Untap { target })
            | SubjectVerbActionAst::PermanentState(PermanentStateActionAst::TapOrUntap {
                target,
            })
            | SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::Destroy { target, .. })
            | SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::Exile { target, .. })
            | SubjectVerbActionAst::Damage(DamageActionAst::DealDamage { target, .. })
            | SubjectVerbActionAst::Damage(DamageActionAst::DealDamageEqualToPower {
                target,
                ..
            })
            | SubjectVerbActionAst::Control(ControlActionAst::GainControl { target, .. })
            | SubjectVerbActionAst::Counters(CounterActionAst::PutCounters { target, .. })
            | SubjectVerbActionAst::Counters(CounterActionAst::PutCounterChoice {
                target, ..
            })
            | SubjectVerbActionAst::Counters(CounterActionAst::RemoveUpToAnyCounters {
                target,
                ..
            })
            | SubjectVerbActionAst::StatChanges(StatChangeActionAst::Pump { target, .. })
            | SubjectVerbActionAst::StatChanges(StatChangeActionAst::PumpForEach {
                target, ..
            })
            | SubjectVerbActionAst::Grants(GrantActionAst::GrantAbilitiesToTarget {
                target, ..
            })
            | SubjectVerbActionAst::Grants(GrantActionAst::GrantToTarget { target, .. })
            | SubjectVerbActionAst::Grants(GrantActionAst::GrantActivationCostAlternative { target, .. })
            | SubjectVerbActionAst::StatChanges(StatChangeActionAst::RemoveAbilitiesFromTarget {
                target,
                ..
            })
            | SubjectVerbActionAst::Grants(GrantActionAst::GrantAbilitiesChoiceToTarget {
                target,
                ..
            })
            | SubjectVerbActionAst::TargetOnly { target, .. } => {
                bind_condition_antecedent_in_target(target, antecedent, mode);
            }
            SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::Sacrifice {
                filter,
                target,
                ..
            }) => {
                bind_condition_filter_antecedent(filter, antecedent);
                if let Some(target) = target {
                    bind_condition_antecedent_in_target(target, antecedent, mode);
                }
            }
            _ => {}
        },
        EffectAst::ObjectChoices(ObjectChoiceEffectAst::ChooseObjects { filter, .. })
        | EffectAst::ObjectChoices(ObjectChoiceEffectAst::ChooseObjectsWithAggregateConstraint {
            filter,
            ..
        })
        | EffectAst::ObjectChoices(ObjectChoiceEffectAst::ChooseSourceLinkedCollection {
            filter,
            ..
        })
        | EffectAst::ObjectChoices(ObjectChoiceEffectAst::ChooseObjectsAcrossZones {
            filter,
            ..
        }) => {
            bind_condition_filter_antecedent(filter, antecedent);
        }
        _ => {}
    }

    if establishes_body_antecedent {
        return true;
    }

    let mut saw_nested = false;
    let mut every_nested_branch_establishes = true;
    for_each_nested_effects_mut(effect, true, |nested| {
        saw_nested = true;
        every_nested_branch_establishes &=
            bind_condition_antecedent_in_effects_internal(nested, antecedent, mode);
    });
    saw_nested && every_nested_branch_establishes
}

fn bind_condition_antecedent_in_effects_internal(
    effects: &mut [EffectAst],
    antecedent: &ObjectFilter,
    mode: ConditionAntecedentBinding,
) -> bool {
    for effect in effects {
        if bind_condition_antecedent_in_effect(effect, antecedent, mode) {
            return true;
        }
    }
    false
}

pub fn bind_condition_antecedent_in_effects(
    effects: &mut [EffectAst],
    antecedent: &ObjectFilter,
    mode: ConditionAntecedentBinding,
) {
    let _ = bind_condition_antecedent_in_effects_internal(effects, antecedent, mode);
}

/// "Put a +1/+1 counter on enchanted creature if it attacked ... Otherwise,
/// remove a +1/+1 counter from it.": when the condition tests one tagged
/// object, every bare `it` of the fallback branch names that object.
pub fn bind_fallback_it_to_condition_tag(effects: &mut [EffectAst], predicate: &PredicateAst) {
    use ironsmith_core::tag::TagKeyWalk;
    let Some(antecedent) = predicate_object_filter_antecedent(predicate) else {
        return;
    };
    let [constraint] = antecedent.tagged_constraints.as_slice() else {
        return;
    };
    if constraint.relation != TaggedOpbjectRelation::IsTaggedObject {
        return;
    }
    let mut bare = antecedent.clone();
    bare.tagged_constraints.clear();
    if bare != ObjectFilter::default() {
        return;
    }
    let tag = constraint.tag.clone();
    let it = crate::tag::CompilerReferenceTag::It.as_str();
    for effect in effects {
        effect.map_tag_keys(&mut |key| {
            if key.as_str() == it {
                *key = tag.clone();
            }
        });
    }
}

/// Bind an explicit collection choice such as "choose one of those creatures"
/// to the positive existential set established by an intervening condition.
/// This is intentionally narrower than the ordinary object-antecedent binder:
/// an existential condition alone does not make a bare `it` unambiguous, but
/// the parser's tagged collection constraint records an authored `those`.
pub fn bind_condition_collection_antecedent_in_effects(
    effects: &mut [EffectAst],
    predicate: &PredicateAst,
) {
    fn is_source_exiled_collection(filter: &ObjectFilter) -> bool {
        filter.tagged_constraints.iter().any(|constraint| {
            constraint.tag.as_str() == crate::tag::CompilerReferenceTag::SourceExiled.as_str()
                && constraint.relation == TaggedOpbjectRelation::IsTaggedObject
        })
    }

    fn collection_filter(predicate: &PredicateAst) -> Option<ObjectFilter> {
        match predicate {
            PredicateAst::Player(PlayerPredicateAst::PlayerControls { filter, .. }) => {
                Some(filter.clone())
            }
            PredicateAst::ValueComparison { left, right, .. } => {
                match (left.unhinted(), right.unhinted()) {
                    (Value::Count(filter), Value::Fixed(_))
                    | (Value::Fixed(_), Value::Count(filter))
                        if is_source_exiled_collection(filter) =>
                    {
                        Some(filter.clone())
                    }
                    _ => None,
                }
            }
            PredicateAst::ValueIsPrime(value) => match value.unhinted() {
                Value::Count(filter) if is_source_exiled_collection(filter) => Some(filter.clone()),
                _ => None,
            },
            // "if it targets one or more other permanents you control, create
            // a token that's a copy of one of those permanents" (Orvar, the
            // All-Form): the collection is the matching objects the
            // triggering spell targets.
            PredicateAst::ItMatches(filter)
                if filter.zone == Some(crate::zone::Zone::Stack)
                    && filter.targets_player.is_none()
                    && filter.targets_only_object.is_none() =>
            {
                spell_target_collection(filter)
            }
            PredicateAst::TaggedMatches(tag, filter)
                if tag.as_str() == crate::tag::CompilerReferenceTag::Triggering.as_str()
                    && filter.zone == Some(crate::zone::Zone::Stack)
                    && filter.targets_player.is_none()
                    && filter.targets_only_object.is_none() =>
            {
                spell_target_collection(filter)
            }
            PredicateAst::And(left, right) => {
                match (collection_filter(left), collection_filter(right)) {
                    (Some(left), Some(right)) if left == right => Some(left),
                    (Some(filter), None) | (None, Some(filter)) => Some(filter),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    fn spell_target_collection(filter: &ObjectFilter) -> Option<ObjectFilter> {
        let mut targeted = filter.targets_object.as_deref()?.clone().match_tagged(
            crate::tag::CompilerReferenceTag::Triggering.bind(),
            TaggedOpbjectRelation::TargetedByTaggedObject,
        );
        // A single member is named from the collection ("one of those
        // permanents").
        targeted.source_surface = Some(ironsmith_core::SourceReferenceSurface::ThisPermanentType(
            "one of those permanents".to_owned(),
        ));
        targeted.set_one_of_tagged_set_surface(true);
        Some(targeted)
    }

    fn bind_inline_collection_choice(effect: &mut EffectAst, antecedent: &ObjectFilter) -> bool {
        let EffectAst::SubjectVerb(subject_verb) = effect else {
            return false;
        };
        let SubjectVerbActionAst::Control(ControlActionAst::GainControl { target, controller_reference, .. }) =
            &mut subject_verb.action
        else {
            return false;
        };
        // The actor choosing a member need not control the collection. In
        // particular, a damage source's controller chooses from the damaged
        // player's permanents. Preserve the explicit source-controller actor.
        let chooser = match controller_reference.as_ref() {
            Some(crate::filter::ObjectRef::Tagged(tag)) if tag.as_str() == "triggering" =>
                crate::cards::builders::PlayerAst::TriggeringSourceController,
            None => subject_verb.subject.player,
            // An arbitrary relational actor needs its own explicit player
            // binding; do not silently substitute the condition's subject.
            Some(_) => return false,
        };
        let TargetAst::WithCount(inner, count) = target else {
            return false;
        };
        if !count.is_single() {
            return false;
        }
        let TargetAst::Object(filter, _, _) = inner.as_ref() else {
            return false;
        };
        let references_condition_collection = filter.tagged_constraints.iter().any(|constraint| {
            constraint.tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str()
                && matches!(constraint.relation, TaggedOpbjectRelation::IsTaggedObject)
        });
        if !references_condition_collection {
            return false;
        }

        if chooser == crate::cards::builders::PlayerAst::TriggeringSourceController {
            *controller_reference = Some(crate::filter::ObjectRef::tagged("triggering_source"));
        }
        let mut choice_filter = antecedent.clone();
        // The condition's subject is plural ("one or more lands"), while the
        // nested choice selects exactly one member. Keep the authored plural
        // counter noun but render the selected permanent itself as singular.
        let (one_or_more, plural_noun, _) =
            choice_filter.union_surface.counter_requirement_surface();
        choice_filter.union_surface = choice_filter
            .union_surface
            .with_counter_requirement_surface(one_or_more, plural_noun, false);
        // `PlayerControls` keeps its actor separate from the object filter.
        // Keep its collection relative to that condition subject, independently
        // of the player who chooses and gains control of a member.
        choice_filter
            .controller
            .get_or_insert(crate::filter::PlayerFilter::IteratedPlayer);
        let tag = crate::tag::CompilerReferenceTag::ConditionCollectionChoice.bind();
        let choice = EffectAst::ObjectChoices(ObjectChoiceEffectAst::ChooseObjects {
            filter: choice_filter,
            count: *count,
            count_value: None,
            player: chooser,
            tag: tag.clone(),
        });
        *target = TargetAst::Tagged(tag, None);
        let gain_control = std::mem::replace(
            effect,
            EffectAst::Sequence {
                effects: Vec::new(),
            },
        );
        *effect = EffectAst::Sequence {
            effects: vec![choice, gain_control],
        };
        true
    }

    fn bind_plural_collection_move(effect: &mut EffectAst, antecedent: &ObjectFilter) -> bool {
        let EffectAst::SubjectVerb(subject_verb) = effect else {
            return false;
        };
        let SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::MoveToZone {
            target,
            target_plural_surface,
            all,
            ..
        }) = &mut subject_verb.action
        else {
            return false;
        };
        if !*target_plural_surface
            || !target_references_tag(target, |tag| {
                tag == crate::tag::CompilerReferenceTag::It.as_str()
            })
        {
            return false;
        }
        bind_condition_antecedent_in_target(
            target,
            antecedent,
            ConditionAntecedentBinding::TaggedItOnly,
        );
        *all = true;
        true
    }

    /// "create a token that's a copy of one of those permanents": choose
    /// the copied member of the collection, then copy the chosen object.
    fn bind_token_copy_collection_choice(effect: &mut EffectAst, antecedent: &ObjectFilter) -> bool {
        if !antecedent.tagged_constraints.iter().any(|constraint| {
            constraint.relation == TaggedOpbjectRelation::TargetedByTaggedObject
        }) {
            return false;
        }
        let EffectAst::SubjectVerb(subject_verb) = effect else {
            return false;
        };
        if let SubjectVerbActionAst::Tokens(TokenActionAst::CreateTokenCopy {
            source: TokenCopySourceAst::Target(source), ..
        }) = &mut subject_verb.action
        {
            let it = crate::tag::CompilerReferenceTag::It.as_str();
            let triggering = crate::tag::CompilerReferenceTag::Triggering.as_str();
            if !target_references_tag(source, |tag| tag == it || tag == triggering) {
                return false;
            }
            // The copied object is a permanent; a reference resolved to the
            // triggering spell names the collection the condition set up.
            fn retag(target: &mut TargetAst, from: &str, to: &crate::tag::TagKey) {
                match target {
                    TargetAst::Object(filter, _, _) => {
                        for constraint in &mut filter.tagged_constraints {
                            if constraint.tag.as_str() == from
                                && matches!(constraint.relation, TaggedOpbjectRelation::IsTaggedObject)
                            {
                                constraint.tag = to.clone();
                            }
                        }
                    }
                    TargetAst::WithCount(inner, _) | TargetAst::WithCountValue(inner, _, _) => {
                        retag(inner, from, to)
                    }
                    _ => {}
                }
            }
            retag(source, triggering, &crate::tag::CompilerReferenceTag::It.key());
            bind_condition_antecedent_in_target(
                source,
                antecedent,
                ConditionAntecedentBinding::TaggedItOnly,
            );
            return true;
        }
        let SubjectVerbActionAst::Tokens(TokenActionAst::CreateTokenCopy {
            source: TokenCopySourceAst::Object(crate::cards::builders::ObjectRefAst::Tagged(object_tag)),
            ..
        }) = &mut subject_verb.action
        else {
            return false;
        };
        if object_tag.as_str() != crate::tag::CompilerReferenceTag::It.as_str() {
            return false;
        }
        let tag = crate::tag::CompilerReferenceTag::ConditionCollectionChoice.bind();
        *object_tag = tag.clone();
        let choice = EffectAst::ObjectChoices(ObjectChoiceEffectAst::ChooseObjects {
            filter: antecedent.clone(),
            count: ironsmith_core::ChoiceCount::exactly(1),
            count_value: None,
            player: crate::cards::builders::PlayerAst::You,
            tag,
        });
        let copy = std::mem::replace(effect, EffectAst::Sequence { effects: Vec::new() });
        *effect = EffectAst::Sequence { effects: vec![choice, copy] };
        true
    }

    fn bind(effect: &mut EffectAst, antecedent: &ObjectFilter) {
        if bind_inline_collection_choice(effect, antecedent) {
            return;
        }
        if bind_token_copy_collection_choice(effect, antecedent) {
            return;
        }
        if bind_plural_collection_move(effect, antecedent) {
            return;
        }
        match effect {
            EffectAst::ObjectChoices(ObjectChoiceEffectAst::ChooseObjects { filter, .. })
            | EffectAst::ObjectChoices(
                ObjectChoiceEffectAst::ChooseObjectsWithAggregateConstraint { filter, .. },
            )
            | EffectAst::ObjectChoices(ObjectChoiceEffectAst::ChooseSourceLinkedCollection {
                filter,
                ..
            })
            | EffectAst::ObjectChoices(ObjectChoiceEffectAst::ChooseObjectsAcrossZones {
                filter,
                ..
            }) => {
                bind_condition_filter_antecedent(filter, antecedent);
            }
            _ => {}
        }
        for_each_nested_effects_mut(effect, true, |nested| {
            for nested_effect in nested {
                bind(nested_effect, antecedent);
            }
        });
    }

    let Some(antecedent) = collection_filter(predicate) else {
        return;
    };
    for effect in effects {
        bind(effect, &antecedent);
    }
}

pub fn bind_random_count_condition_antecedent_in_effects(
    effects: &mut [EffectAst],
    predicate: &PredicateAst,
) {
    let Some(antecedent) = predicate_random_count_object_filter_antecedent(predicate) else {
        return;
    };
    bind_condition_antecedent_in_effects(
        effects,
        &antecedent,
        ConditionAntecedentBinding::RandomWithCountObjectsOnly,
    );
}

#[derive(Debug, Clone, Copy, Default)]
struct ObservationAntecedentState {
    saw_top_library_observation: bool,
    observed_object_was_moved: bool,
}

fn target_references_tag(target: &TargetAst, expected: impl Fn(&str) -> bool + Copy) -> bool {
    match target {
        TargetAst::Tagged(tag, _) => expected(tag.as_str()),
        TargetAst::Object(filter, _, _) => filter.tagged_constraints.iter().any(|constraint| {
            matches!(constraint.relation, TaggedOpbjectRelation::IsTaggedObject)
                && expected(constraint.tag.as_str())
        }),
        TargetAst::WithCount(inner, _) | TargetAst::WithCountValue(inner, _, _) => {
            target_references_tag(inner, expected)
        }
        _ => false,
    }
}

fn target_references_observed_object(target: &TargetAst) -> bool {
    target_references_tag(target, |tag| {
        tag == crate::tag::CompilerReferenceTag::It.as_str()
            || tag == "__public_revealed"
            || tag.starts_with("__sentence_helper_revealed")
    })
}

fn bind_unresolved_it_to_antecedent(target: &mut TargetAst, antecedent_tag: &crate::tag::TagKey) {
    match target {
        TargetAst::Tagged(tag, _)
            if tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str() =>
        {
            *tag = ironsmith_compiler_ast::TagRef::of(antecedent_tag.clone());
        }
        TargetAst::Object(filter, explicit_target_span, _) if explicit_target_span.is_none() => {
            for constraint in &mut filter.tagged_constraints {
                if constraint.tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str()
                    && matches!(constraint.relation, TaggedOpbjectRelation::IsTaggedObject)
                {
                    constraint.tag = antecedent_tag.clone();
                }
            }
        }
        TargetAst::WithCount(inner, _) | TargetAst::WithCountValue(inner, _, _) => {
            bind_unresolved_it_to_antecedent(inner, antecedent_tag);
        }
        _ => {}
    }
}

fn is_top_library_observation(action: &SubjectVerbActionAst) -> bool {
    matches!(
        action,
        SubjectVerbActionAst::RevealLook(RevealLookActionAst::RevealTop)
            | SubjectVerbActionAst::RevealLook(RevealLookActionAst::LookAtTopCards { .. })
    )
}

fn persistent_battlefield_subject(action: &mut SubjectVerbActionAst) -> Option<&mut TargetAst> {
    match action {
        // These actions require a battlefield object. Immediately after a
        // top-library observation, a still-unmoved card cannot be their
        // subject, so an unresolved pronoun continues to denote the trigger's
        // persistent object instead.
        SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::Destroy { target, .. })
        | SubjectVerbActionAst::StatChanges(StatChangeActionAst::Pump { target, .. })
        | SubjectVerbActionAst::PermanentState(PermanentStateActionAst::RemoveFromCombat {
            target,
        })
            | SubjectVerbActionAst::PermanentState(PermanentStateActionAst::ReselectAttackTarget { target, .. })
        | SubjectVerbActionAst::PermanentState(PermanentStateActionAst::BecomeBlocked { target }) => {
            Some(target)
        }
        _ => None,
    }
}

fn moves_observed_object(action: &SubjectVerbActionAst) -> bool {
    let target = match action {
        SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::MoveToZone { target, .. })
        | SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::MayMoveToZone { target, .. })
        | SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::PutOntoBattlefield {
            target, ..
        })
        | SubjectVerbActionAst::Library(LibraryActionAst::MoveToLibraryTopOrBottomChoice {
            target,
            ..
        })
        | SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::ReturnToBattlefield {
            target, ..
        })
        | SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::Exile { target, .. }) => target,
        _ => return false,
    };
    target_references_observed_object(target)
}

fn bind_trigger_antecedent_after_observation_in_effects(
    effects: &mut [EffectAst],
    antecedent_tag: &crate::tag::TagKey,
    mut state: ObservationAntecedentState,
) -> ObservationAntecedentState {
    for effect in effects {
        if let EffectAst::SubjectVerb(subject_verb) = effect {
            if is_top_library_observation(&subject_verb.action) {
                state.saw_top_library_observation = true;
                state.observed_object_was_moved = false;
            } else {
                if state.saw_top_library_observation
                    && !state.observed_object_was_moved
                    && let Some(target) = persistent_battlefield_subject(&mut subject_verb.action)
                {
                    bind_unresolved_it_to_antecedent(target, antecedent_tag);
                }
                if state.saw_top_library_observation && moves_observed_object(&subject_verb.action)
                {
                    state.observed_object_was_moved = true;
                }
            }
        }

        if state.saw_top_library_observation {
            let nested_initial = state;
            let mut nested_outcomes = Vec::new();
            for_each_nested_effects_mut(effect, true, |nested| {
                if !nested.is_empty() {
                    nested_outcomes.push(bind_trigger_antecedent_after_observation_in_effects(
                        nested,
                        antecedent_tag,
                        nested_initial,
                    ));
                }
            });
            // A moved object is a safe subsequent antecedent only when every
            // represented branch moves it. A single nested sequence (including
            // a `may` wrapper) carries its result forward within that sequence.
            if !nested_outcomes.is_empty()
                && nested_outcomes
                    .iter()
                    .all(|outcome| outcome.observed_object_was_moved)
            {
                state.observed_object_was_moved = true;
            }
        }
    }
    state
}

/// Preserve the trigger's object antecedent across a top-library observation.
///
/// Revealing or looking at a card makes that card the ordinary `it` referent.
/// A battlefield-only action cannot apply to that card until a zone move makes
/// it a permanent, however, so such an action still refers to the persistent
/// object supplied by the trigger. Once the observed card moves, subsequent
/// references follow the moved result instead.
pub fn bind_trigger_antecedent_after_top_library_observation(
    effects: &mut [EffectAst],
    antecedent_tag: &crate::tag::TagKey,
) {
    let _ = bind_trigger_antecedent_after_observation_in_effects(
        effects,
        antecedent_tag,
        ObservationAntecedentState::default(),
    );
}

fn source_deals_damage_to_player(effect: &EffectAst) -> bool {
    matches!(
        effect,
        EffectAst::SubjectVerb(subject_verb)
            if matches!(
                &subject_verb.action,
                SubjectVerbActionAst::Damage(DamageActionAst::DealDamage {
                    target: TargetAst::Player(_, _),
                    ..
                })
            )
    )
}

fn resolve_implicit_must_attack_to_source(effect: &mut EffectAst) {
    let EffectAst::SubjectVerb(subject_verb) = effect else {
        return;
    };
    let SubjectVerbActionAst::Grants(GrantActionAst::GrantAbilitiesToTarget {
        target,
        abilities,
        ..
    }) = &mut subject_verb.action
    else {
        return;
    };
    if !abilities.contains(&GrantedAbilityAst::MustAttack) {
        return;
    }
    if let TargetAst::Tagged(tag, span) = target
        && tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str()
    {
        *target = TargetAst::Source(*span);
    }
}

fn resolve_source_damage_attack_followups_to_source_internal(effects: &mut [EffectAst]) {
    for index in 1..effects.len() {
        let (before, after) = effects.split_at_mut(index);
        if source_deals_damage_to_player(&before[index - 1]) {
            resolve_implicit_must_attack_to_source(&mut after[0]);
        }
    }

    for effect in effects {
        for_each_nested_effects_mut(effect, true, |nested| {
            resolve_source_damage_attack_followups_to_source_internal(nested);
        });
    }
}

pub fn resolve_source_damage_attack_followups_to_source(effects: &mut [EffectAst]) {
    resolve_source_damage_attack_followups_to_source_internal(effects);
}

fn bind_condition_counter_antecedent_in_effect(effect: &mut EffectAst, counter_type: CounterType) {
    if let EffectAst::SubjectVerb(subject_verb) = effect
        && let SubjectVerbActionAst::Counters(CounterActionAst::RemoveUpToAnyCounters {
            amount,
            target,
            counter_type: remove_counter_type,
            all_of_them,
            ..
        }) = &mut subject_verb.action
        && *all_of_them
        && remove_counter_type.is_none()
        && matches!(target, TargetAst::Source(_))
    {
        *amount = Value::CountersOnSource(counter_type);
        *remove_counter_type = Some(counter_type);
        *all_of_them = false;
    }

    for_each_nested_effects_mut(effect, true, |nested| {
        bind_condition_counter_antecedent_in_effects(nested, counter_type);
    });
}

/// "if it has three or more ritual counters on it, remove them" (Heirloom
/// Mirror): when the threshold is read off the pronoun antecedent `it`, the
/// removal names that same holder's counters of that kind. Binding the
/// removal to the predicate's own holder keeps both references identical
/// whatever `it` resolves to during lowering.
pub fn predicate_it_counter_antecedent(predicate: &PredicateAst) -> Option<CounterType> {
    let PredicateAst::ValueComparison {
        left,
        operator:
            crate::effect::ValueComparisonOperator::GreaterThanOrEqual
            | crate::effect::ValueComparisonOperator::GreaterThan,
        ..
    } = predicate
    else {
        return None;
    };
    let Value::CountersOn(spec, Some(counter_type)) = left.unhinted() else {
        return None;
    };
    match spec.base() {
        crate::target::ChooseSpec::Tagged(tag)
            if tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str() =>
        {
            Some(*counter_type)
        }
        _ => None,
    }
}

fn bind_condition_it_counter_antecedent_in_effect(effect: &mut EffectAst, counter_type: CounterType) {
    if let EffectAst::SubjectVerb(subject_verb) = effect
        && let SubjectVerbActionAst::Counters(CounterActionAst::RemoveUpToAnyCounters {
            amount,
            target,
            counter_type: remove_counter_type,
            all_of_them,
            ..
        }) = &mut subject_verb.action
        && *all_of_them
        && remove_counter_type.is_none()
        && matches!(target, TargetAst::Source(_))
    {
        let span = match target {
            TargetAst::Source(span) => *span,
            _ => None,
        };
        *target = TargetAst::Tagged(crate::tag::CompilerReferenceTag::It.bind(), span);
        *amount = Value::CountersOn(
            Box::new(crate::target::ChooseSpec::Tagged(
                crate::tag::CompilerReferenceTag::It.bind().into(),
            )),
            Some(counter_type),
        );
        *remove_counter_type = Some(counter_type);
        *all_of_them = false;
    }

    for_each_nested_effects_mut(effect, true, |nested| {
        for effect in nested {
            bind_condition_it_counter_antecedent_in_effect(effect, counter_type);
        }
    });
}

/// Bind an unresolved "remove them" to the counters a pronoun-holder
/// threshold predicate names. No-op for any other predicate.
pub fn bind_condition_it_counter_antecedent_in_effects(
    effects: &mut [EffectAst],
    predicate: &PredicateAst,
) {
    let Some(counter_type) = predicate_it_counter_antecedent(predicate) else {
        return;
    };
    for effect in effects {
        bind_condition_it_counter_antecedent_in_effect(effect, counter_type);
    }
}

/// "When this creature dies, if it had two or more +1/+1 counters on it,
/// ... The token enters with half that many +1/+1 counters on it" (Ochre
/// Jelly), "if it had one or more -1/-1 counters on it, its owner draws that
/// many cards": a death event has no amount, so "that many" counts the
/// counters of the kind the intervening if counted on the triggering object
/// (last known information). No-op for any other predicate.
pub fn bind_triggering_had_counters_that_many_in_effects(
    effects: &mut [EffectAst],
    predicate: &PredicateAst,
) {
    let PredicateAst::Triggering(
        crate::cards::builders::TriggeringPredicateAst::TriggeringObjectHadCounterAtLeast {
            counter_type,
            ..
        },
    ) = predicate
    else {
        return;
    };
    fn rebind(value: &mut Value, counter_type: CounterType) -> bool {
        let hints = value.surface_hints().to_vec();
        match value.unhinted() {
            Value::EventValue(crate::effect::EventValueSpec::Amount) => {
                *value = Value::CountersOn(
                    Box::new(crate::target::ChooseSpec::Tagged(
                        crate::tag::declared_key("triggering").into(),
                    )),
                    Some(counter_type),
                )
                .with_surface_hints(hints);
                true
            }
            Value::HalfRoundedDown(inner) => {
                let mut inner = (**inner).clone();
                if !rebind(&mut inner, counter_type) {
                    return false;
                }
                *value = Value::HalfRoundedDown(Box::new(inner)).with_surface_hints(hints);
                true
            }
            _ => false,
        }
    }
    fn bind_effect(effect: &mut EffectAst, counter_type: CounterType) {
        if let EffectAst::SubjectVerb(subject_verb) = effect
            && let SubjectVerbActionAst::Counters(CounterActionAst::PutCounters { count, .. })
            | SubjectVerbActionAst::LifeResources(
                crate::cards::builders::LifeResourceActionAst::Draw { count },
            ) = &mut subject_verb.action
        {
            rebind(count, counter_type);
        }
        for_each_nested_effects_mut(effect, true, |nested| {
            for effect in nested {
                bind_effect(effect, counter_type);
            }
        });
    }
    for effect in effects {
        bind_effect(effect, *counter_type);
    }
}

/// "if life was paid to activate it, you may pay that much life again"
/// (Verrak): "that much" is the life the intervening if measured.
pub fn bind_activation_life_that_much_in_effects(
    effects: &mut [EffectAst],
    predicate: &PredicateAst,
) {
    let PredicateAst::ValueComparison { left, .. } = predicate else {
        return;
    };
    if !matches!(
        left.unhinted(),
        Value::EventValue(crate::effect::EventValueSpec::LifePaidToActivate)
    ) {
        return;
    }
    fn bind_effect(effect: &mut EffectAst) {
        if let EffectAst::SubjectVerb(subject_verb) = effect
            && let SubjectVerbActionAst::LifeResources(
                crate::cards::builders::LifeResourceActionAst::PayLife { amount },
            ) = &mut subject_verb.action
            && matches!(
                amount.unhinted(),
                Value::EventValue(
                    crate::effect::EventValueSpec::Amount
                        | crate::effect::EventValueSpec::LifeAmount
                )
            )
        {
            let hints = amount.surface_hints().to_vec();
            *amount = Value::EventValue(crate::effect::EventValueSpec::LifePaidToActivate)
                .with_surface_hints(hints);
        }
        for_each_nested_effects_mut(effect, true, |nested| {
            for effect in nested {
                bind_effect(effect);
            }
        });
    }
    for effect in effects {
        bind_effect(effect);
    }
}

pub fn bind_condition_counter_antecedent_in_effects(
    effects: &mut [EffectAst],
    counter_type: CounterType,
) {
    for effect in effects {
        bind_condition_counter_antecedent_in_effect(effect, counter_type);
    }
}

fn resolve_it_animation_target_to_source(target: &mut TargetAst) {
    match target {
        TargetAst::Tagged(tag, span)
            if tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str() =>
        {
            *target = TargetAst::Source(*span);
        }
        TargetAst::WithCount(inner, _) => resolve_it_animation_target_to_source(inner),
        _ => {}
    }
}

fn resolve_it_animation_to_source(effect: &mut EffectAst) -> bool {
    // As with condition-filter binding, an implicit `it` that is retargeted to
    // the source is not a new local antecedent. Keep walking so a coordinated
    // sequence of source-bound grants/animations is retargeted consistently.
    let establishes_body_antecedent = effect_establishes_body_object_antecedent(effect);
    if let EffectAst::SubjectVerb(subject_verb) = effect
        && let SubjectVerbActionAst::Characteristics(
            CharacteristicActionAst::BecomeBasePtCreature { target, .. },
        )
        | SubjectVerbActionAst::Grants(GrantActionAst::GrantAbilitiesToTarget {
            target, ..
        })
        | SubjectVerbActionAst::Grants(GrantActionAst::GrantToTarget { target, .. })
            | SubjectVerbActionAst::Grants(GrantActionAst::GrantActivationCostAlternative { target, .. })
        | SubjectVerbActionAst::StatChanges(StatChangeActionAst::RemoveAbilitiesFromTarget {
            target,
            ..
        })
        | SubjectVerbActionAst::Grants(GrantActionAst::GrantAbilitiesChoiceToTarget {
            target,
            ..
        })
        // "if this artifact has fewer than three charge counters on it, put a
        // charge counter on it": the counter holder is the same source the
        // condition just named.
        | SubjectVerbActionAst::Counters(CounterActionAst::PutCounters { target, .. })
        | SubjectVerbActionAst::Counters(CounterActionAst::RemoveUpToAnyCounters {
            target,
            ..
        }) = &mut subject_verb.action
    {
        resolve_it_animation_target_to_source(target);
    }

    if establishes_body_antecedent {
        return true;
    }

    let mut saw_nested = false;
    let mut every_nested_branch_establishes = true;
    for_each_nested_effects_mut(effect, true, |nested| {
        saw_nested = true;
        every_nested_branch_establishes &= resolve_it_animations_to_source_internal(nested);
    });
    saw_nested && every_nested_branch_establishes
}

fn resolve_it_animations_to_source_internal(effects: &mut [EffectAst]) -> bool {
    for effect in effects {
        if resolve_it_animation_to_source(effect) {
            return true;
        }
    }
    false
}

pub fn resolve_it_animations_to_source(effects: &mut [EffectAst]) {
    let _ = resolve_it_animations_to_source_internal(effects);
}

/// The counter-holder and animation half of
/// [`resolve_it_animations_to_source`], for a trigger that announces a spell:
/// "Whenever you cast an instant or sorcery spell, if this artifact has fewer
/// than three charge counters on it, put a charge counter on it" puts the
/// counter on the source, and "When an opponent casts a creature spell, if
/// this permanent is an enchantment, it becomes a 4/4 Giant creature" animates
/// the source, while a granted ability ("that spell gains rebound") stays with
/// the announced spell.
pub fn resolve_it_counter_and_animation_targets_to_source(effects: &mut [EffectAst]) {
    for effect in effects {
        if let EffectAst::SubjectVerb(subject_verb) = effect
            && let SubjectVerbActionAst::Counters(CounterActionAst::PutCounters { target, .. })
            | SubjectVerbActionAst::Counters(CounterActionAst::RemoveUpToAnyCounters {
                target,
                ..
            })
            | SubjectVerbActionAst::Characteristics(
                CharacteristicActionAst::BecomeBasePtCreature { target, .. },
            ) = &mut subject_verb.action
        {
            resolve_it_animation_target_to_source(target);
        }
        for_each_nested_effects_mut(effect, true, |nested| {
            resolve_it_counter_and_animation_targets_to_source(nested);
        });
    }
}

/// The grant half for a trigger that announces a spell: "Whenever you cast an
/// instant or sorcery spell from your hand, if Taigam attacked this turn,
/// that spell gains rebound". The source condition makes the source the
/// antecedent of a bare `it`, but the parsed grant subject keeps no surface
/// to tell "that spell" from `it`, and a granted ability in a cast trigger
/// names the announced spell.
pub fn resolve_it_grant_targets_to_triggering_spell(effects: &mut [EffectAst]) {
    for effect in effects {
        if let EffectAst::SubjectVerb(subject_verb) = effect
            && let SubjectVerbActionAst::Grants(GrantActionAst::GrantAbilitiesToTarget {
                target,
                ..
            })
            | SubjectVerbActionAst::Grants(GrantActionAst::GrantToTarget { target, .. })
            | SubjectVerbActionAst::Grants(GrantActionAst::GrantActivationCostAlternative { target, .. }) =
                &mut subject_verb.action
            && let TargetAst::Tagged(tag, _) = target
            && tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str()
        {
            *tag = crate::tag::CompilerReferenceTag::Triggering.bind();
        }
        for_each_nested_effects_mut(effect, true, |nested| {
            resolve_it_grant_targets_to_triggering_spell(nested);
        });
    }
}

/// Bind a condition's anaphoric filter to the antecedent it refers back to.
pub fn bind_condition_filter_antecedent(filter: &mut ObjectFilter, antecedent: &ObjectFilter) {
    let references_it = filter.tagged_constraints.iter().any(|constraint| {
        constraint.tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str()
            && matches!(constraint.relation, TaggedOpbjectRelation::IsTaggedObject)
    });
    if !references_it {
        return;
    }

    let mut overlay = filter.clone();
    overlay.tagged_constraints.retain(|constraint| {
        !(constraint.tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str()
            && matches!(constraint.relation, TaggedOpbjectRelation::IsTaggedObject))
    });
    let mut replacement = antecedent.clone();
    merge_filter_overlay(&mut replacement, overlay);
    // Binding the executable identity must retain the authored noun used by
    // this reference (for example "that creature" after an attached-host test).
    replacement.source_surface = filter.source_surface.clone().or(replacement.source_surface.clone());
    *filter = replacement;
}

pub fn merge_filter_overlay(base: &mut ObjectFilter, overlay: ObjectFilter) {
    if let Some(zone) = overlay.zone {
        base.zone.get_or_insert(zone);
    }
    if base.controller.is_none() {
        base.controller = overlay.controller.clone();
    }
    if base.owner.is_none() {
        base.owner = overlay.owner.clone();
    }
    base.other |= overlay.other;
    for card_type in overlay.card_types.clone() {
        if !base.card_types.contains(&card_type) {
            base.card_types.push(card_type);
        }
    }
    for subtype in overlay.subtypes.clone() {
        if !base.subtypes.contains(&subtype) {
            base.subtypes.push(subtype);
        }
    }
    if let Some(colors) = overlay.colors {
        base.colors = Some(
            base.colors
                .map_or(colors, |existing| existing.intersection(colors)),
        );
    }
}
