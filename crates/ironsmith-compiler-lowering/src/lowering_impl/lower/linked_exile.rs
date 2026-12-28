//! Definition-local links for executable scalar references (CR 607).
use crate::ability::AbilityKind;
use crate::cards::CardDefinition;
use crate::effect::{Effect, Value};
use crate::resolution::ResolutionProgram;
use crate::target::ChooseSpec;
use sha2::{Digest, Sha256};

fn program(ability: &crate::ability::Ability) -> Option<&ResolutionProgram> {
    match &ability.kind {
        AbilityKind::Triggered(ability) => Some(&ability.effects),
        AbilityKind::Activated(ability) => Some(&ability.effects),
        _ => None,
    }
}

/// A shuffled pile belongs to the acquisition of the two linked abilities
/// that created it, including when an effect grants the pair (CR 607.5).
pub(super) fn bind_shuffled_exile_piles(definition: &mut CardDefinition) {
    use crate::static_abilities::StaticAbilityPayload;
    use ironsmith_core::tag::TagKeyWalk;

    let mut producers = definition.abilities.iter().enumerate().filter_map(|(index, ability)| {
        let AbilityKind::Triggered(trigger) = &ability.kind else { return None };
        linear_effects(&trigger.effects)?.into_iter().any(|effect| {
            effect.downcast_ref::<crate::effects::ExileEffect>()
                .is_some_and(|exile| exile.shuffle_face_down_pile)
        }).then_some(index)
    });
    let Some(producer) = producers.next() else { return };
    if producers.next().is_some() { return; }
    let mut readers = definition.abilities.iter().enumerate().filter_map(|(index, ability)| {
        let mut reads_pile = false;
        let mut read = |tag: &crate::tag::TagKey| {
            reads_pile |= matches!(tag.as_str(),
                ironsmith_core::tag::EXILED_PILE_TOP_TAG | ironsmith_core::tag::YOUR_EXILED_PILE_TOP_TAG);
        };
        match &ability.kind {
            AbilityKind::Activated(ability) => ability.effects.for_each_tag_key(&mut read),
            AbilityKind::Static(ability) if matches!(&ability.payload, StaticAbilityPayload::ConditionalDrawReplacement { .. }) =>
                ability.for_each_tag_key(&mut read),
            _ => return None,
        }
        reads_pile.then_some(index)
    });
    let Some(reader) = readers.next() else { return };
    if readers.next().is_some() { return; }
    let Ok(bytes) = serde_json::to_vec(&definition.abilities) else { return };
    let pair = ironsmith_core::LinkedExilePair {
        definition: ironsmith_core::LinkedExileDefinition(Sha256::digest(bytes).into()),
        pair: producer as u32,
    };
    if let AbilityKind::Triggered(trigger) = &mut definition.abilities[producer].kind {
        trigger.effects.linked_exile_pair = Some(pair);
    }
    match &mut definition.abilities[reader].kind {
        AbilityKind::Activated(ability) => ability.effects.linked_exile_pair = Some(pair),
        AbilityKind::Static(ability) => {
            if let StaticAbilityPayload::ConditionalDrawReplacement { linked_exile_pair, .. } = &mut ability.payload {
                *linked_exile_pair = Some(pair);
            }
        }
        _ => {}
    }
}

fn scalar_consumer(value: &Value) -> bool {
    match value {
        Value::PowerOf(spec) | Value::ToughnessOf(spec) | Value::ManaValueOf(spec) =>
            matches!(spec.base(), ChooseSpec::Tagged(tag) if tag.as_str() == ironsmith_core::SOURCE_EXILED_TAG),
        // "the number of cards exiled with this ..." (CR 607.2a).
        Value::Count(filter) => filter.tagged_constraints.iter()
            .any(|constraint| constraint.tag.as_str() == ironsmith_core::SOURCE_EXILED_TAG),
        Value::SurfaceHinted { value, .. } | Value::Scaled(value, _) |
        Value::DividedRoundedDown(value, _) | Value::HalfRoundedDown(value) => scalar_consumer(value),
        Value::Add(left, right) | Value::Min(left, right) => scalar_consumer(left) || scalar_consumer(right),
        _ => false,
    }
}

fn inspect(effect: &Effect, producers: &mut usize, compatible: &mut usize, consumes: &mut bool) {
    if let Some(exile) = effect.downcast_ref::<crate::effects::ExileUntilEffect>() {
        *producers += 1;
        if matches!(exile.duration, ironsmith_core::ExileUntilDuration::SourceLeavesBattlefield | ironsmith_core::ExileUntilDuration::SourceLeavesStackOrBattlefield)
            && exile.leave_watcher.is_none()
        {
            *compatible += 1;
        }
    } else if effect.downcast_ref::<crate::effects::ExileEffect>().is_some() {
        // An ordinary exile instruction links what it exiles to its ability
        // (CR 607.2a), like a source-leaves exile.
        *producers += 1;
        *compatible += 1;
    } else if effect.downcast_ref::<crate::effects::ExileTopOfLibraryEffect>().is_some()
        || effect.downcast_ref::<crate::effects::cards::ImprintFromHandEffect>().is_some()
        || effect.downcast_ref::<crate::effects::HauntExileEffect>().is_some()
        || effect.downcast_ref::<crate::effects::ExileTaggedWhenSourceLeavesEffect>().is_some()
        || effect.downcast_ref::<crate::effects::MoveToZoneEffect>()
            .is_some_and(|effect| effect.zone == crate::zone::Zone::Exile)
    {
        *producers += 1;
    }
    crate::compile_support::visit_direct_nested_effect_values(effect, &mut |value| {
        *consumes |= scalar_consumer(value);
    });
    effect.visit_child_effects(&mut |child| inspect(child, producers, compatible, consumes));
}

/// CR 607.2a: an activated instruction returning a creature exiled with
/// this object is tied to its matching exile ability, even when the object
/// acquired both by copying another permanent. Other activated abilities
/// do not interfere unless they could also produce or consume the link.
fn bind_activated_exile_return(definition: &mut CardDefinition) {
    use ironsmith_core::tag::TagKeyWalk;
    use crate::effects::{ExileEffect, MoveToZoneEffect};
    use crate::zone::Zone;

    let mut producer = None;
    let mut consumer = None;
    for (slot, ability) in definition.abilities.iter().enumerate() {
        let AbilityKind::Activated(activated) = &ability.kind else { return };
        if activated.effects.linked_exile_pair.is_some()
            || activated.mana_cost.has_non_mana_costs() { return; }
        let Some(effects) = linear_effects(&activated.effects) else { return };
        let mut consumes = false;
        activated.effects.for_each_tag_key(&mut |tag| {
            consumes |= tag.as_str() == ironsmith_core::SOURCE_EXILED_TAG;
        });
        for effect in &effects {
            let (mut producers, mut compatible, mut scalar) = (0, 0, false);
            inspect(effect, &mut producers, &mut compatible, &mut scalar);
            if scalar { return; }
            if producers == 0 { continue; }
            if producers != 1 || effects.len() != 1 || consumes || producer.replace(slot).is_some() {
                return;
            }
            let Some(exile) = effect.downcast_ref::<ExileEffect>() else { return };
            if !exile.spec.is_target() { return; }
        }
        if consumes {
            let [effect] = effects.as_slice() else { return };
            let Some(movement) = effect.downcast_ref::<MoveToZoneEffect>() else { return };
            let ChooseSpec::Object(filter) = movement.target.base() else { return };
            if movement.zone != Zone::Battlefield || filter.zone != Some(Zone::Exile)
                || !filter.tagged_constraints.iter().any(|constraint|
                    constraint.tag.as_str() == ironsmith_core::SOURCE_EXILED_TAG
                    && constraint.relation == crate::target::TaggedOpbjectRelation::IsTaggedObject)
                || consumer.replace(slot).is_some() { return; }
        }
    }
    let (Some(producer), Some(consumer)) = (producer, consumer) else { return };
    let Ok(bytes) = serde_json::to_vec(&definition.abilities) else { return };
    let pair = ironsmith_core::LinkedExilePair {
        definition: ironsmith_core::LinkedExileDefinition(Sha256::digest(bytes).into()),
        pair: producer as u32,
    };
    for index in [producer, consumer] {
        if let AbilityKind::Activated(ability) = &mut definition.abilities[index].kind {
            ability.effects.linked_exile_pair = Some(pair);
        }
    }
}

/// Stamp only a proven unambiguous executable pair. Unknown, multi-producer,
/// static, and independently authored native bodies keep absent metadata and
/// cannot use the scalar reader. Run after all program-rebuilding finalizers.
pub(super) fn bind_scalar_linked_exile(definition: &mut CardDefinition) {
    bind_activated_exile_return(definition);
    use ironsmith_core::tag::TagKeyWalk;
    // A chapter can refer to the sole exile producer in an earlier chapter.
    // Other definitions still require the unambiguous two-ability shape.
    let saga_chapters = definition.abilities.iter().map(|ability| {
        let AbilityKind::Triggered(ability) = &ability.kind else { return None };
        let ironsmith_core::TriggerKind::SagaChapter { chapters } = &ability.trigger.kind
            else { return None };
        Some(chapters.as_slice())
    }).collect::<Option<Vec<_>>>();
    let is_saga = saga_chapters.is_some();
    if (!is_saga && definition.abilities.len() != 2)
        || definition.abilities.iter().any(|ability| {
        match &ability.kind {
            AbilityKind::Triggered(_) => false,
            AbilityKind::Activated(ability) => ability.mana_cost.has_non_mana_costs()
                || ability.mana_cost.dynamic_mana_cost().is_some()
                || ability.mana_cost.as_one_of().is_some(),
            _ => true,
        }
    }) { return; }
    let mut producer = None;
    let mut consumers = Vec::new();
    let mut has_scalar_consumer = false;
    let mut total = 0;
    let mut compatible_total = 0;
    for (slot, ability) in definition.abilities.iter().enumerate() {
        let Some(program) = program(ability) else { continue; };
        let (mut count, mut compatible, mut consumes) = (0, 0, false);
        for effect in program.all_effects() {
            inspect(effect, &mut count, &mut compatible, &mut consumes);
        }
        total += count;
        compatible_total += compatible;
        if compatible == 1 { producer = Some(slot); }
        has_scalar_consumer |= consumes;
        if is_saga {
            program.for_each_tag_key(&mut |tag| {
                consumes |= tag.as_str() == ironsmith_core::SOURCE_EXILED_TAG;
            });
        }
        if consumes { consumers.push(slot); }
    }
    let Some(producer) = producer else { return; };
    // A saga chapter may read the card it just exiled ("exile a permanent
    // card from your graveyard, then gain life equal to its mana value" --
    // The Aesir Escape Valhalla): the producer is also a consumer of its own
    // link (CR 607.2a). Other definitions keep the two-ability shape.
    if total != 1 || compatible_total != 1 || !has_scalar_consumer
        || (!is_saga && consumers.contains(&producer))
    {
        return;
    }
    if let Some(chapters) = saga_chapters {
        let Some(last_producer_chapter) = chapters[producer].iter().max() else { return };
        if consumers.iter().filter(|slot| **slot != producer).any(|slot| {
            chapters[*slot].is_empty()
                || chapters[*slot].iter().any(|chapter| chapter <= last_producer_chapter)
        }) {
            return;
        }
    } else if consumers.len() != 1 {
        return;
    }
    // Hash typed executable definitions, never a caller's local card number,
    // physical host or Debug rendering. Pair compatibility above uses only
    // typed effects and values; presentation fields never decide membership.
    let Ok(bytes) = serde_json::to_vec(&definition.abilities) else { return; };
    let pair = ironsmith_core::LinkedExilePair {
        definition: ironsmith_core::LinkedExileDefinition(Sha256::digest(bytes).into()),
        pair: producer as u32,
    };
    for (slot, ability) in definition.abilities.iter_mut().enumerate() {
        if slot != producer && !consumers.contains(&slot) { continue; }
        let effects = match &mut ability.kind {
            AbilityKind::Triggered(ability) => &mut ability.effects,
            AbilityKind::Activated(ability) => &mut ability.effects,
            _ => continue,
        };
        if is_saga && slot != producer {
            route_remaining_linked_exile_to_hand(effects);
        }
        effects.linked_exile_pair = Some(pair);
    }
}

fn route_remaining_linked_exile_to_hand(program: &mut ResolutionProgram) {
    use crate::effect::{Condition, EffectPredicate};
    use crate::effects::{ConditionalEffect, IfEffect, MayEffect, MoveToZoneEffect, WithIdEffect};
    use crate::zone::Zone;

    let [segment] = program.segments.as_slice() else { return };
    let [instruction] = segment.default_effects.as_slice() else { return };
    let Some(branch) = instruction.downcast_ref::<ConditionalEffect>() else { return };
    let Condition::TaggedObjectMatches(tag, _) = &branch.condition else { return };
    if tag.as_str() != ironsmith_core::SOURCE_EXILED_TAG || !segment.self_replacements.is_empty() {
        return;
    }
    let [choice, otherwise] = branch.if_true.as_slice() else { return };
    let Some(choice) = choice.downcast_ref::<WithIdEffect>() else { return };
    let Some(optional_move) = choice.effect.downcast_ref::<MayEffect<Effect>>() else { return };
    let [move_effect] = optional_move.effects.as_slice() else { return };
    let Some(to_battlefield) = crate::compile_support::effect_without_result_tags(move_effect)
        .downcast_ref::<MoveToZoneEffect>() else { return };
    let Some(otherwise) = otherwise.downcast_ref::<IfEffect>() else { return };
    let [fallback] = otherwise.then.as_slice() else { return };
    let Some(to_hand) = fallback.downcast_ref::<MoveToZoneEffect>() else { return };
    let [when_no_creature] = branch.if_false.as_slice() else { return };
    if optional_move.pay_as_cost
        || otherwise.condition != choice.id
        || otherwise.predicate != EffectPredicate::WasDeclined
        || otherwise.per_player_result
        || !otherwise.else_.is_empty()
        || when_no_creature.downcast_ref::<MoveToZoneEffect>() != Some(to_hand)
        || to_battlefield.zone != Zone::Battlefield
        || to_hand.zone != Zone::Hand
        || to_battlefield.target != ChooseSpec::Tagged(tag.clone())
        || to_hand.target != to_battlefield.target
    {
        return;
    }
    // A single decision covers the linked set. The fallback reads the same
    // pair again after the move, so only cards still in exile go to hand.
    let mut branch = branch.clone();
    branch.if_true[1] = fallback.clone();
    let mut segment = segment.clone();
    segment.default_effects[0] = Effect::new(branch);
    program.replace_segments(vec![segment]);
}

/// Sentence boundaries and sequential composition do not create another
/// producer. Conditional/replacement bodies must still fail the exact shape
/// checks below, rather than being flattened into an unconditional program.
fn linear_effects(program: &ResolutionProgram) -> Option<Vec<&Effect>> {
    if program.segments.iter().any(|segment| !segment.self_replacements.is_empty()) {
        return None;
    }
    fn append<'a>(effect: &'a Effect, effects: &mut Vec<&'a Effect>) {
        if let Some(sequence) = effect.downcast_ref::<crate::effects::SequenceEffect>() {
            for child in &sequence.effects { append(child, effects); }
        } else {
            effects.push(effect);
        }
    }
    let mut effects = Vec::new();
    for segment in &program.segments {
        for effect in &segment.default_effects { append(effect, &mut effects); }
    }
    Some(effects)
}

fn exclude_prior_exile_viewers(program: &mut ResolutionProgram) {
    fn rewrite(effect: &mut Effect) {
        if let Some(sequence) = effect.downcast_ref::<crate::effects::SequenceEffect>() {
            let mut sequence = sequence.clone();
            for child in &mut sequence.effects { rewrite(child); }
            *effect = Effect::new(sequence);
        } else if let Some(exile) = effect.downcast_ref::<crate::effects::ExileEffect>() {
            let mut exile = exile.clone();
            exile.exclude_prior_zone_viewers = true;
            *effect = Effect::new(exile);
        }
    }
    let mut segments = program.segments.clone();
    for segment in &mut segments {
        for effect in &mut segment.default_effects { rewrite(effect); }
    }
    program.replace_segments(segments);
}

#[derive(Clone, Copy)]
enum StaticExileProducer { FaceUpLibrary, FaceDownLibrary, FaceDownHandChoice, FaceUpHandUntilSourceLeaves }

/// Inventory one complete typed producer, including the private selection's
/// exact dataflow. No wrapper, extra action, label or tag spelling proves a pair.
fn static_exile_producer(program: &ResolutionProgram) -> Option<StaticExileProducer> {
    let effects = linear_effects(program)?;
    if effects.len() == 1
        && let Some(exile) = effects[0].downcast_ref::<crate::effects::ExileTopOfLibraryEffect>()
    {
        return Some(if exile.face_down { StaticExileProducer::FaceDownLibrary } else { StaticExileProducer::FaceUpLibrary });
    }
    if effects.len() == 1
        && let Some(players) = crate::compile_support::effect_without_result_tags(effects[0])
            .downcast_ref::<crate::effects::ForPlayersEffect<Effect>>()
        && players.filter == crate::target::PlayerFilter::Opponent
        && !players.starting_with_controller && !players.sequential && !players.stop_after_first_happened
        && players.effects.len() == 1
        && let Some(exile) = crate::compile_support::effect_without_result_tags(&players.effects[0])
            .downcast_ref::<crate::effects::ExileUntilEffect>()
        && matches!(exile.duration, ironsmith_core::ExileUntilDuration::SourceLeavesBattlefield | ironsmith_core::ExileUntilDuration::SourceLeavesStackOrBattlefield)
        && exile.leave_watcher.is_none() && !exile.face_down && !exile.explicit_return_surface
        && exile.return_zone == crate::zone::Zone::Battlefield
        && !exile.spec.is_target() && exile.spec.count().is_single() && !exile.spec.count().is_random()
        && exile.spec.count_value().is_none()
        && let ChooseSpec::Object(filter) = exile.spec.base()
    {
        let mut plain = filter.clone();
        if plain.zone.take() == Some(crate::zone::Zone::Hand)
            && plain.owner.take() == Some(crate::target::PlayerFilter::IteratedPlayer)
            && plain == crate::target::ObjectFilter::default()
        { return Some(StaticExileProducer::FaceUpHandUntilSourceLeaves); }
    }
    if effects.len() != 2 { return None; }
    let choice = effects[0].downcast_ref::<crate::effects::ChooseObjectsEffect>()?;
    let exile = effects[1].downcast_ref::<crate::effects::ExileEffect>()?;
    if choice.zone != Some(crate::zone::Zone::Hand) || !choice.additional_zones.is_empty()
        || !choice.count.is_single() || choice.count.is_random()
        || choice.count_value.is_some() || choice.aggregate_constraint.is_some()
        || choice.is_search || choice.reveal || choice.top_only || choice.bottom_only
        || choice.remember_as_chosen_object
        || !exile.face_down || exile.source_controller_may_look || exile.turn_face_up
        || !matches!(exile.spec.base(), ChooseSpec::Tagged(tag) if tag == &choice.tag)
    { return None; }
    let mut filter = choice.filter.clone();
    if filter.owner.as_ref() != Some(&choice.chooser) { return None; }
    filter.owner = None;
    if filter.zone == Some(crate::zone::Zone::Hand) { filter.zone = None; }
    if filter != crate::target::ObjectFilter::default() { return None; }
    Some(StaticExileProducer::FaceDownHandChoice)
}

/// Prove one typed exile trigger and one static whole-pool play permission.
/// Leaf evasion keywords are unrelated scopes; any other ability, executable
/// producer, rider, or level/copy scope stays unbound pending typed analysis.
/// This is deliberately separate from the scalar binder's stricter contract.
pub(super) fn bind_static_linked_exile(definition: &mut CardDefinition) {
    use ironsmith_core::{Grantable, StaticAbilityId, StaticAbilityPayload};
    if definition.spell_effect.is_some() || !definition.alternative_casts.is_empty()
        || !definition.optional_costs.is_empty()
        || definition.additional_cost.has_non_mana_costs()
        || definition.additional_cost.dynamic_mana_cost().is_some()
        || definition.additional_cost.as_one_of().is_some()
    { return; }
    let mut producer = None;
    let mut consumer = None;
    for (slot, ability) in definition.abilities.iter().enumerate() {
        match &ability.kind {
            AbilityKind::Triggered(trigger) => {
                if producer.is_some() { return; }
                let Some(kind) = static_exile_producer(&trigger.effects) else { return; };
                producer = Some((slot, kind));
            }
            AbilityKind::Static(ability) => match &ability.payload {
                // A presentation marker grouping one printed line's statics.
                StaticAbilityPayload::SourceLineStaticGroup { .. } => {}
                StaticAbilityPayload::None
                    if matches!(ability.id, Some(StaticAbilityId::Flying | StaticAbilityId::Menace)) => {}
                // These independent player rules contain no producer,
                // executable program, or source-exiled reference. Their own
                // typed runtime owners retain draw/cast behavior unchanged.
                StaticAbilityPayload::PlayerSkipsDrawStep { player: crate::target::PlayerFilter::You } => {}
                StaticAbilityPayload::RuleRestriction {
                    restriction: crate::effect::Restriction::CastMoreThanOneSpellEachTurn(crate::target::PlayerFilter::You, filter),
                    additional_restrictions, ..
                } if filter == &crate::target::ObjectFilter::default() && additional_restrictions.is_empty() => {}
                StaticAbilityPayload::Grants(spec)
                    if spec.requires_linked_exile_pair
                        && matches!(spec.grantable, Grantable::PlayFrom)
                        && spec.zone == crate::zone::Zone::Exile
                        && spec.additional_zones.is_empty()
                        && spec.beneficiary == crate::target::PlayerFilter::You
                        && spec.usage_limit.is_none() && spec.max_plays.is_none()
                        && spec.cast_this_way_grants.is_empty()
                        && spec.permanent_this_way_grants.is_empty()
                        && spec.on_use_effects.is_empty()
                        && spec.cast_this_way_filter.is_none()
                        && !spec.top_card_only && !spec.instant_timing && !spec.may_look_at_top => {
                    if consumer.is_some() { return; }
                    let mut filter = spec.filter.clone();
                    filter.zone = None;
                    if filter.tagged_constraints.len() != 1
                        || filter.tagged_constraints[0].tag.as_str() != ironsmith_core::SOURCE_EXILED_TAG
                        || filter.tagged_constraints[0].relation != crate::target::TaggedOpbjectRelation::IsTaggedObject
                    { return; }
                    filter.tagged_constraints.clear();
                    if filter != crate::target::ObjectFilter::default() { return; }
                    consumer = Some((slot, spec.may_look_at_linked_exile));
                }
                _ => return,
            },
            _ => return,
        }
    }
    let (Some((producer, producer_kind)), Some((consumer, may_look))) = (producer, consumer) else { return; };
    if matches!(producer_kind, StaticExileProducer::FaceDownLibrary | StaticExileProducer::FaceDownHandChoice) && !may_look { return; }
    if matches!(producer_kind, StaticExileProducer::FaceDownHandChoice)
        && let AbilityKind::Triggered(ability) = &mut definition.abilities[producer].kind
    {
        // The active static reader owns inspection of the new exile incarnation.
        exclude_prior_exile_viewers(&mut ability.effects);
    }
    let Ok(bytes) = serde_json::to_vec(&definition.abilities) else { return; };
    let pair = ironsmith_core::LinkedExilePair {
        definition: ironsmith_core::LinkedExileDefinition(Sha256::digest(bytes).into()),
        pair: producer as u32,
    };
    if let AbilityKind::Triggered(ability) = &mut definition.abilities[producer].kind {
        ability.effects.linked_exile_pair = Some(pair);
    }
    if let AbilityKind::Static(ability) = &mut definition.abilities[consumer].kind
        && let StaticAbilityPayload::Grants(spec) = &mut ability.payload
    {
        spec.linked_exile_pair = Some(pair);
    }
}


fn simple_linked_activation(ability: &crate::ability::ActivatedAbility) -> bool {
    ability.choices.is_empty()
        && ability.mana_cost.as_all().is_some_and(|costs| costs.iter().all(|cost|
            matches!(cost, crate::costs::Cost::Mana(_) | crate::costs::Cost::Tap)))
        && ability.effects.segments.len() == 1
        && ability.effects.segments[0].self_replacements.is_empty()
}

fn draw_then_private_hand_exile(program: &ResolutionProgram) -> bool {
    let Some(effects) = linear_effects(program) else { return false; };
    if effects.len() != 3 { return false; }
    let Some(draw) = crate::compile_support::effect_without_result_tags(effects[0])
        .downcast_ref::<crate::effects::DrawCardsEffect>() else { return false; };
    if draw.count != Value::Fixed(1) || draw.player != crate::target::PlayerFilter::You { return false; }
    let hand = ResolutionProgram::from_effects(effects[1..].iter().map(|effect| (*effect).clone()).collect());
    matches!(static_exile_producer(&hand), Some(StaticExileProducer::FaceDownHandChoice))
        && effects[1].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            .is_some_and(|choice| choice.chooser == crate::target::PlayerFilter::You)
}

fn single_paired_return(program: &ResolutionProgram) -> bool {
    let effects = program.all_effects();
    if effects.len() != 1 { return false; }
    let Some(returned) = crate::compile_support::effect_without_result_tags(effects[0])
        .downcast_ref::<crate::effects::ReturnToHandEffect>() else { return false; };
    if returned.spec.is_target() || !returned.spec.count().is_single()
        || !matches!(returned.spec.unhinted(), ChooseSpec::WithCount(_, _)) { return false; }
    if let ChooseSpec::Tagged(tag) = returned.spec.base() {
        return tag.as_str() == ironsmith_core::SOURCE_EXILED_TAG;
    }
    let ChooseSpec::Object(filter) = returned.spec.base() else { return false; };
    if filter.zone != Some(crate::zone::Zone::Exile) || filter.tagged_constraints.len() != 1
        || filter.tagged_constraints[0].tag.as_str() != ironsmith_core::SOURCE_EXILED_TAG
        || filter.tagged_constraints[0].relation != crate::target::TaggedOpbjectRelation::IsTaggedObject { return false; }
    let mut filter = filter.clone(); filter.zone = None; filter.tagged_constraints.clear();
    filter == crate::target::ObjectFilter::default()
}

/// One typed draw/hand-exile producer, one inspector, and one singular return
/// form a complete linked family. Costs are limited to mana and tapping the
/// source; no extra producer, alternative scope or executable child is ignored.
pub(super) fn bind_private_return_linked_exile(definition: &mut CardDefinition) {
    use ironsmith_core::StaticAbilityPayload;
    if definition.abilities.len() != 3 || definition.spell_effect.is_some()
        || !definition.alternative_casts.is_empty() || !definition.optional_costs.is_empty()
        || definition.additional_cost.has_non_mana_costs()
        || definition.additional_cost.dynamic_mana_cost().is_some()
        || definition.additional_cost.as_one_of().is_some() { return; }
    let (mut producer, mut consumer, mut inspector) = (None, None, None);
    for (slot, ability) in definition.abilities.iter().enumerate() {
        match &ability.kind {
            AbilityKind::Static(ability) if matches!(ability.payload, StaticAbilityPayload::LookAtSourceExiledCards { .. }) => {
                if inspector.replace(slot).is_some() { return; }
            }
            AbilityKind::Activated(ability) if simple_linked_activation(ability) => {
                if draw_then_private_hand_exile(&ability.effects) {
                    if producer.replace(slot).is_some() { return; }
                } else if single_paired_return(&ability.effects) {
                    if consumer.replace(slot).is_some() { return; }
                } else { return; }
            }
            _ => return,
        }
    }
    let (Some(producer), Some(consumer), Some(inspector)) = (producer, consumer, inspector) else { return; };
    if let AbilityKind::Activated(ability) = &mut definition.abilities[producer].kind {
        exclude_prior_exile_viewers(&mut ability.effects);
    }
    let Ok(bytes) = serde_json::to_vec(&definition.abilities) else { return; };
    let pair = ironsmith_core::LinkedExilePair {
        definition: ironsmith_core::LinkedExileDefinition(Sha256::digest(bytes).into()), pair: producer as u32,
    };
    for slot in [producer, consumer] {
        if let AbilityKind::Activated(ability) = &mut definition.abilities[slot].kind { ability.effects.linked_exile_pair = Some(pair); }
    }
    if let AbilityKind::Static(ability) = &mut definition.abilities[inspector].kind
        && let StaticAbilityPayload::LookAtSourceExiledCards { pair: member, .. } = &mut ability.payload { *member = Some(pair); }
}

fn class_level_activation(ability: &crate::ability::Ability, level: u32) -> bool {
    let AbilityKind::Activated(activated) = &ability.kind else { return false; };
    if activated.keyword != Some(ironsmith_core::ActivatedAbilityKeyword::ClassLevel(level))
        || activated.timing != crate::ability::ActivationTiming::SorcerySpeed
        || !activated.choices.is_empty() || activated.is_loyalty_ability
        || !activated.activation_restrictions.is_empty() || activated.activation_condition.is_some()
        || activated.mana_output.is_some() || !activated.mana_usage_restrictions.is_empty()
        || !activated.mana_cost.as_all().is_some_and(|costs| !costs.is_empty()
            && costs.iter().all(|cost| matches!(cost, crate::costs::Cost::Mana(_))))
        || activated.effects.segments.len() != 1 || !activated.effects.segments[0].self_replacements.is_empty()
    { return false; }
    let effects = activated.effects.all_effects();
    if effects.len() != 1 { return false; }
    let Some(put) = crate::compile_support::effect_without_result_tags(effects[0])
        .downcast_ref::<crate::effects::PutCountersEffect>() else { return false; };
    put.counter_type == crate::CounterType::Level && put.amount == Value::Fixed(1)
        && put.target == ChooseSpec::Source && put.target_count.is_none() && !put.distributed
        && put.maximum_total.is_none() && put.completion_action.is_none()
}

fn class_private_library_producer(program: &ResolutionProgram) -> bool {
    let Some(effects) = linear_effects(program) else { return false; };
    if effects.len() != 2 { return false; }
    let Some(exile) = crate::compile_support::effect_without_result_tags(effects[0])
        .downcast_ref::<crate::effects::ExileTopOfLibraryEffect>() else { return false; };
    let Some(look) = crate::compile_support::effect_without_result_tags(effects[1])
        .downcast_ref::<crate::effects::LookAtObjectsEffect>() else { return false; };
    if !exile.face_down || exile.count != Value::Fixed(1) || !exile.accumulated_tags.is_empty()
        || exile.moved_tags.len() != 1 || !look.permit_while_exiled
        || look.viewer != crate::target::PlayerFilter::You || look.subject != crate::target::PlayerFilter::You
    { return false; }
    let mut pool = look.filter.clone();
    if pool.tagged_constraints.len() != 1
        || pool.tagged_constraints[0].tag != exile.moved_tags[0]
        || pool.tagged_constraints[0].relation != crate::target::TaggedOpbjectRelation::IsTaggedObject
    { return false; }
    pool.tagged_constraints.clear();
    if pool.zone.take() != Some(crate::zone::Zone::Exile) { return false; }
    pool == crate::target::ObjectFilter::default()
}

/// A complete Class definition proves where the base producer and final
/// reader live. Only this reader may project its generated level wrapper back
/// to the enclosing rules-text acquisition. Other effect/level grants retain
/// their independent owners.
pub(super) fn bind_class_linked_exile(definition: &mut CardDefinition) {
    use ironsmith_core::{Grantable, StaticAbilityId, StaticAbilityPayload};
    if !definition.card.subtypes.contains(&crate::types::Subtype::Class)
        || definition.abilities.len() != 5 || definition.spell_effect.is_some()
        || !definition.alternative_casts.is_empty() || !definition.optional_costs.is_empty()
        || definition.additional_cost.has_non_mana_costs()
        || definition.additional_cost.dynamic_mana_cost().is_some()
        || definition.additional_cost.as_one_of().is_some()
        || definition.abilities.iter().any(|ability| ability.functional_zones != [crate::zone::Zone::Battlefield])
    { return; }
    let AbilityKind::Triggered(trigger) = &definition.abilities[0].kind else { return; };
    if !class_private_library_producer(&trigger.effects)
        || !class_level_activation(&definition.abilities[1], 2)
        || !class_level_activation(&definition.abilities[3], 3) { return; }
    let AbilityKind::Static(menace) = &definition.abilities[2].kind else { return; };
    let StaticAbilityPayload::GrantObjectAbilityForFilter(grant) = &menace.payload else { return; };
    if grant.filter != crate::target::ObjectFilter::creature().you_control()
        || !grant.additional_abilities.is_empty() || grant.condition.is_some()
        || grant.ability.functional_zones != [crate::zone::Zone::Battlefield]
        || !matches!(&grant.ability.kind, AbilityKind::Static(ability)
            if ability.id == Some(StaticAbilityId::Menace) && matches!(ability.payload, StaticAbilityPayload::None))
    { return; }
    let AbilityKind::Static(reader) = &definition.abilities[4].kind else { return; };
    let StaticAbilityPayload::Grants(spec) = &reader.payload else { return; };
    if !spec.requires_linked_exile_pair || !matches!(spec.grantable, Grantable::PlayFrom)
        || spec.zone != crate::zone::Zone::Exile || !spec.additional_zones.is_empty()
        || spec.beneficiary != crate::target::PlayerFilter::You
        || spec.usage_limit.is_some() || spec.max_plays.is_some()
        || !spec.cast_this_way_grants.is_empty() || !spec.permanent_this_way_grants.is_empty()
        || !spec.on_use_effects.is_empty() || spec.cast_this_way_filter.is_some()
        || spec.top_card_only || spec.instant_timing || spec.may_look_at_top || spec.may_look_at_linked_exile
        || spec.cast_mana_spend_mode != ironsmith_core::value_model::ManaSpendMode::AnyColor
    { return; }
    let mut pool = spec.filter.clone();
    if pool.zone.take() != Some(crate::zone::Zone::Exile) || pool.tagged_constraints.len() != 1
        || pool.tagged_constraints[0].tag.as_str() != ironsmith_core::SOURCE_EXILED_TAG
        || pool.tagged_constraints[0].relation != crate::target::TaggedOpbjectRelation::IsTaggedObject { return; }
    pool.tagged_constraints.clear();
    if pool != crate::target::ObjectFilter::default() { return; }
    if let AbilityKind::Static(reader) = &mut definition.abilities[4].kind
        && let StaticAbilityPayload::Grants(spec) = &mut reader.payload { spec.linked_exile_class_level = Some(3); }
    let Ok(bytes) = serde_json::to_vec(&definition.abilities) else { return; };
    let pair = ironsmith_core::LinkedExilePair {
        definition: ironsmith_core::LinkedExileDefinition(Sha256::digest(bytes).into()), pair: 0,
    };
    if let AbilityKind::Triggered(trigger) = &mut definition.abilities[0].kind { trigger.effects.linked_exile_pair = Some(pair); }
    if let AbilityKind::Static(reader) = &mut definition.abilities[4].kind
        && let StaticAbilityPayload::Grants(spec) = &mut reader.payload { spec.linked_exile_pair = Some(pair); }
}

/// Champion's two abilities share an explicit grammar-owned occurrence even
/// when other exile abilities occur in the same definition.
pub(super) fn bind_champion_pairs(definition: &mut CardDefinition) {
    use ironsmith_core::resolution_model::ChampionRole;
    let Ok(bytes) = serde_json::to_vec(&definition.abilities) else { return; };
    let mut digest = Sha256::new(); digest.update(b"champion-pairs"); digest.update(bytes);
    let definition_id = ironsmith_core::LinkedExileDefinition(digest.finalize().into());
    let mut groups = std::collections::BTreeMap::<u32, (usize, usize)>::new();
    for ability in &definition.abilities {
        match program(ability).and_then(|program| program.champion) {
            Some(ChampionRole::Exile(group)) => groups.entry(group).or_default().0 += 1,
            Some(ChampionRole::Return(group)) => groups.entry(group).or_default().1 += 1,
            None => {},
        }
    }
    for ability in &mut definition.abilities {
        let AbilityKind::Triggered(ability) = &mut ability.kind else { continue; };
        let group = match ability.effects.champion {
            Some(ChampionRole::Exile(group) | ChampionRole::Return(group)) => group,
            None => continue,
        };
        if groups.get(&group) == Some(&(1, 1)) {
            ability.effects.linked_exile_pair = Some(ironsmith_core::LinkedExilePair { definition: definition_id, pair: group });
        }
    }
}


/// A permanent spell's printed exile cost and the resulting permanent's
/// printed source-exiled readers form one definition-local family (607.2q).
/// Explicit pair ownership keeps separately acquired abilities independent.
pub(super) fn bind_cost_linked_exile(definition: &mut CardDefinition) {
    use ironsmith_core::tag::TagKeyWalk;
    if definition.spell_effect.is_some()
        || !definition.card.card_types.iter().any(|kind| kind.is_permanent_type()) { return; }
    fn cost_producer(effect: &Effect) -> usize {
        let mut count = usize::from(effect.downcast_ref::<crate::effects::ExileUntilEffect>()
            .is_some_and(|exile| exile.duration == ironsmith_core::ExileUntilDuration::SourceLeavesStackOrBattlefield
                && exile.leave_watcher.is_none()))
            // "As an additional cost ..., exile a card from your graveyard."
            + usize::from(effect.downcast_ref::<crate::effects::ExileEffect>().is_some());
        effect.visit_child_effects(&mut |child| count += cost_producer(child));
        count
    }
    fn inventory(cost: &ironsmith_core::TotalCost<crate::costs::Cost>) -> usize {
        if let Some(branches) = cost.as_one_of() { return branches.iter().map(inventory).sum(); }
        cost.costs().iter().map(|cost| match cost {
            ironsmith_core::Cost::Effect(effect) => cost_producer(effect),
            _ => 0,
        }).sum()
    }
    // A single typed cast-origin producer avoids silently merging independent
    // optional cost families. Multiple instances require explicit relationships.
    if definition.optional_costs.iter().map(|cost| inventory(&cost.cost)).sum::<usize>() != 1 { return; }
    let mut members = Vec::new();
    let mut has_reader = false;
    for (index, ability) in definition.abilities.iter().enumerate() {
        let Some(program) = program(ability) else { continue; };
        let (mut producers, mut compatible, mut consumes) = (0, 0, false);
        for effect in program.all_effects() {
            inspect(effect, &mut producers, &mut compatible, &mut consumes);
            effect.for_each_tag_key(&mut |tag| consumes |= tag.as_str() == ironsmith_core::SOURCE_EXILED_TAG);
        }
        has_reader |= consumes;
        if producers > 0 || consumes { members.push(index); }
    }
    if !has_reader { return; }
    let Ok(bytes) = serde_json::to_vec(&(&definition.optional_costs, &definition.abilities)) else { return; };
    let pair = ironsmith_core::LinkedExilePair {
        definition: ironsmith_core::LinkedExileDefinition(Sha256::digest(bytes).into()), pair: 0,
    };
    fn stamp(effect: &mut Effect, pair: ironsmith_core::LinkedExilePair) -> bool {
        if let Some(exile) = effect.downcast_ref::<crate::effects::ExileUntilEffect>() {
            if exile.duration != ironsmith_core::ExileUntilDuration::SourceLeavesStackOrBattlefield
                || exile.leave_watcher.is_some() { return false; }
            let mut exile = exile.clone(); exile.cost_linked_exile_pair = Some(pair);
            *effect = Effect::new(exile); return true;
        }
        if let Some(exile) = effect.downcast_ref::<crate::effects::ExileEffect>() {
            let mut exile = exile.clone(); exile.cost_linked_exile_pair = Some(pair);
            *effect = Effect::new(exile); return true;
        }
        if let Some(sequence) = effect.downcast_ref::<crate::effects::SequenceEffect>() {
            let mut sequence = sequence.clone();
            for child in &mut sequence.effects {
                if cost_producer(child) > 0 && !stamp(child, pair) { return false; }
            }
            *effect = Effect::new(sequence); return true;
        }
        if let Some(wrapper) = effect.as_with_id() {
            let mut wrapper = wrapper.clone();
            if !stamp(&mut wrapper.effect, pair) { return false; }
            *effect = Effect::new(wrapper); return true;
        }
        if let Some(wrapper) = effect.as_tagged() {
            let mut child = (*wrapper.effect).clone();
            if !stamp(&mut child, pair) { return false; }
            *effect = Effect::new(wrapper.clone().with_effect(child)); return true;
        }
        false
    }
    let mut optional_costs = definition.optional_costs.clone();
    for cost in &mut optional_costs {
        let Ok(mapped) = cost.cost.clone().try_map(|mut component| -> Result<_, ()> {
            if let ironsmith_core::Cost::Effect(effect) = &mut component {
                if cost_producer(effect) > 0 && !stamp(effect, pair) { return Err(()); }
            }
            Ok(component)
        }) else { return; };
        cost.cost = mapped;
    }
    definition.optional_costs = optional_costs;
    for index in members {
        let effects = match &mut definition.abilities[index].kind {
            AbilityKind::Triggered(ability) => &mut ability.effects,
            AbilityKind::Activated(ability) => &mut ability.effects,
            _ => continue,
        };
        effects.linked_exile_pair = Some(pair);
    }
}
