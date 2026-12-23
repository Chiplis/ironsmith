//! Shared constrained contributor selection, independent of the action paid.
use crate::effects::ExecutionContext;
use ironsmith_core::KeywordMarkerMechanic;
use crate::{
    ability::AbilityKind,
    game_state::GameState,
    ids::{ObjectId, PlayerId},
};

pub(super) fn candidates(
    game: &GameState,
    source: ObjectId,
    controller: PlayerId,
    allowed: impl Fn(ObjectId) -> bool,
) -> Vec<ObjectId> {
    candidates_with_source_policy(game, source, controller, false, allowed)
}

/// Crew/Saddle exclude their own permanent; a spell's contributor cost need
/// not exclude its source explicitly. All contributors must be present and untapped.
pub(super) fn candidates_with_source_policy(
    game: &GameState,
    source: ObjectId,
    controller: PlayerId,
    allow_source: bool,
    allowed: impl Fn(ObjectId) -> bool,
) -> Vec<ObjectId> {
    game.battlefield
        .iter()
        .copied()
        .filter(|&id| {
            (allow_source || id != source)
                && game
                    .object(id)
                    .is_some_and(|object| game.controller_of(object) == controller)
                && game.current_is_creature(id)
                && !game.is_tapped(id)
                && !game.is_phased_out(id)
                && allowed(id)
        })
        .collect()
}

#[derive(Clone, Copy)]
pub(super) enum ContributionRequirement { AtLeast(u32), Exactly(usize) }

/// Return the selected contributors and whether their captured contribution
/// meets the threshold. The caller owns alternative payment and completion.
pub(super) fn select_contributors(
    game: &GameState,
    ctx: &mut ExecutionContext,
    candidates: Vec<ObjectId>,
    required: u32,
    prompt: &str,
    value: impl Fn(ObjectId) -> i32,
) -> Option<(Vec<ObjectId>, bool)> {
    select_contributors_with_requirement(game, ctx, candidates,
        ContributionRequirement::AtLeast(required), prompt, value)
}

pub(super) fn select_contributors_with_requirement(
    game: &GameState,
    ctx: &mut ExecutionContext,
    mut candidates: Vec<ObjectId>,
    requirement: ContributionRequirement,
    prompt: &str,
    value: impl Fn(ObjectId) -> i32,
) -> Option<(Vec<ObjectId>, bool)> {
    let (minimum, maximum) = match requirement {
        ContributionRequirement::AtLeast(required) => {
            candidates.sort_by_key(|id| std::cmp::Reverse(value(*id)));
            (usize::from(required != 0), candidates.len())
        }
        ContributionRequirement::Exactly(count) => (count, count),
    };
    let spec = crate::decisions::specs::ChooseObjectsSpec::new(
        ctx.source,
        prompt,
        candidates.clone(),
        minimum,
        Some(maximum),
    );
    let mut chosen = crate::decisions::make_decision(
        game,
        ctx.decision_maker,
        ctx.controller,
        Some(ctx.source),
        spec,
    );
    if ctx.decision_maker.awaiting_choice() {
        return None;
    }
    chosen.retain(|id| candidates.contains(id));
    chosen.sort();
    chosen.dedup();
    if let ContributionRequirement::Exactly(count) = requirement {
        // Preserve exact-cost fallback: fill an underspecified answer, but an
        // overspecified answer does not authorize tapping more contributors.
        for id in candidates {
            if chosen.len() >= count { break; }
            if !chosen.contains(&id) { chosen.push(id); }
        }
        let sufficient = chosen.len() == count;
        return Some((chosen, sufficient));
    }
    let ContributionRequirement::AtLeast(required) = requirement else { unreachable!() };
    let mut total: i64 = chosen
        .iter()
        .fold(0i64, |total, id| total.saturating_add(i64::from(value(*id))));
    for id in candidates {
        if total >= i64::from(required) {
            break;
        }
        if !chosen.contains(&id) && value(id) > 0 {
            chosen.push(id);
            total = total.saturating_add(i64::from(value(id)));
        }
    }
    Some((chosen, total >= i64::from(required)))
}

pub(super) fn object_power(game: &GameState, object_id: ObjectId) -> i32 {
    game.calculated_characteristics(object_id)
        .and_then(|calc| calc.power)
        .or_else(|| game.object(object_id).and_then(|obj| obj.power()))
        .unwrap_or(0)
}

fn object_toughness(game: &GameState, object_id: ObjectId) -> i32 {
    game.calculated_characteristics(object_id)
        .and_then(|calc| calc.toughness)
        .or_else(|| game.object(object_id).and_then(|obj| obj.toughness()))
        .unwrap_or(0)
}

pub(super) fn keyword_marker_mechanics(
    game: &GameState,
    object_id: ObjectId,
) -> Vec<KeywordMarkerMechanic> {
    let abilities = game.current_abilities(object_id).unwrap_or_else(|| {
        game.object(object_id)
            .map(|obj| obj.abilities_vec())
            .unwrap_or_default()
    });
    abilities
        .into_iter()
        .filter_map(|ability| match ability.kind {
            AbilityKind::Static(static_ability) if static_ability.is_active(game, object_id) => {
                static_ability.keyword_marker_mechanic()
            }
            _ => None,
        })
        .collect()
}

/// "Each creature you control with toughness greater than its power
/// stations permanents using its toughness rather than its power" (Tapestry
/// Warden) grants this marker; a creature with it contributes its toughness
/// when it is tapped to station a permanent (CR 702.184a).
pub(crate) fn stations_using_toughness(game: &GameState, object_id: ObjectId) -> bool {
    game.effect_store.cant_effects.object_has_rule(
        object_id,
        &ironsmith_core::ObjectRule::StationsUsingToughness,
    ) || keyword_marker_mechanics(game, object_id)
        .contains(&KeywordMarkerMechanic::StationsUsingToughness)
}

/// The factor a contributor's power is multiplied by when it is tapped to
/// station a permanent (CR 702.184a): "Sulu stations Spacecraft ... as
/// though his power were tripled". `stationed_is_spacecraft` is whether the
/// permanent being stationed is a Spacecraft.
pub(crate) fn station_power_multiplier<'a>(
    mechanics: impl IntoIterator<Item = &'a KeywordMarkerMechanic>,
    stationed_is_spacecraft: bool,
) -> i64 {
    mechanics
        .into_iter()
        .filter_map(|mechanic| match mechanic {
            KeywordMarkerMechanic::ContributesMultipliedPower {
                stations: true,
                stations_spacecraft_only,
                multiplier,
                ..
            } if !*stations_spacecraft_only || stationed_is_spacecraft => {
                Some(i64::from(*multiplier))
            }
            _ => None,
        })
        .fold(1i64, i64::saturating_mul)
}

/// The station multiplier of a contributor on the battlefield.
pub(crate) fn station_power_multiplier_on_battlefield(
    game: &GameState,
    object_id: ObjectId,
    stationed_is_spacecraft: bool,
) -> i64 {
    station_power_multiplier(
        keyword_marker_mechanics(game, object_id).iter(),
        stationed_is_spacecraft,
    )
}

pub(super) fn contribution_value(game: &GameState, object_id: ObjectId, crew: bool) -> i32 {
    let mechanics = keyword_marker_mechanics(game, object_id);
    // A crew-only marker never changes how a creature saddles.
    let applies = |saddles: bool| crew || saddles;
    let use_toughness = mechanics.iter().any(|mechanic| {
        matches!(mechanic, KeywordMarkerMechanic::ContributesToughness { saddles } if applies(*saddles))
    });
    let base = if use_toughness {
        object_toughness(game, object_id)
    } else {
        // "crews Vehicles as though his power were tripled" (Sulu): the
        // multiplied power is what the creature contributes.
        object_power(game, object_id).saturating_mul(
            mechanics
                .iter()
                .filter_map(|mechanic| match mechanic {
                    KeywordMarkerMechanic::ContributesMultipliedPower {
                        crews,
                        saddles,
                        multiplier,
                        ..
                    } if (crew && *crews) || (!crew && *saddles) => {
                        i32::try_from(*multiplier).ok()
                    }
                    _ => None,
                })
                .fold(1i32, i32::saturating_mul),
        )
    };
    mechanics
        .iter()
        .filter_map(|mechanic| match mechanic {
            KeywordMarkerMechanic::ContributesExtraPower { saddles, amount } if applies(*saddles) => {
                Some(i32::try_from(*amount).unwrap_or(i32::MAX))
            }
            _ => None,
        })
        .fold(base, i32::saturating_add)
}

#[cfg(test)]
mod tests {
    use crate::effects::CostCapability as _;
    use super::*;
    use crate::effects::EffectExecutor;
    use crate::{
        card::{CardBuilder, PowerToughness},
        ids::CardId,
        types::CardType,
        zone::Zone,
    };
    fn creature(game: &mut GameState, power: i32, toughness: i32) -> ObjectId {
        game.create_object_from_card(
            &CardBuilder::new(CardId::new(), "Contributor")
                .card_types(vec![CardType::Creature])
                .power_toughness(PowerToughness::fixed(power, toughness))
                .build(),
            PlayerId(0),
            Zone::Battlefield,
        )
    }
    #[test]
    fn contributor_thresholds_keep_the_full_unsigned_requirement() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let source = creature(&mut game, 1, 1);
        let required = i32::MAX as u32 + 1;
        let crew = super::super::CrewCostEffect::new(required);
        let saddle = super::super::SaddleCostEffect::new(required);
        for payable in [false, true] {
            if payable {
                creature(&mut game, i32::MAX, 1);
                creature(&mut game, 1, 1);
            }
            assert_eq!(
                crew.can_execute_as_cost(&game, source, PlayerId(0)).is_ok(),
                payable
            );
            assert_eq!(
                saddle
                    .can_execute_as_cost(&game, source, PlayerId(0))
                    .is_ok(),
                payable
            );
        }
    }

    #[test]
    fn shared_metric_respects_mechanic_specific_markers_and_cost_validation() {
        for saddle in [false, true] {
            let mut game = crate::tests::test_helpers::setup_two_player_game();
            let source = creature(&mut game, 10, 10);
            let payer = creature(&mut game, 1, 4);
            for text in [
                "This creature saddles mounts and crews vehicles using its toughness rather than its power.",
                "This creature crews Vehicles as though its power were 2 greater.",
            ] {
                game.object_mut(payer).unwrap().abilities_mut().push(
                    crate::ability::Ability::static_ability(
                        crate::static_abilities::StaticAbility::keyword_marker(text),
                    ),
                );
            }
            assert_eq!(
                contribution_value(&game, payer, !saddle),
                if saddle { 4 } else { 6 }
            );
            let mut ctx = ExecutionContext::new_default(source, PlayerId(0));
            if saddle {
                let effect = super::super::SaddleCostEffect::new(4);
                effect
                    .can_execute_as_cost(&game, source, PlayerId(0))
                    .unwrap();
                effect.execute_with_outputs(&mut game, &mut ctx).unwrap();
            } else {
                let effect = super::super::CrewCostEffect::new(6);
                effect
                    .can_execute_as_cost(&game, source, PlayerId(0))
                    .unwrap();
                effect.execute_with_outputs(&mut game, &mut ctx).unwrap();
            }
            assert!(game.is_tapped(payer));
            assert!(!game.is_tapped(source));
        }
    }
    #[test]
    fn candidate_policy_keeps_crew_prohibition_out_of_saddle() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let source = creature(&mut game, 3, 3);
        let payer = creature(&mut game, 3, 3);
        game.effect_store.cant_effects.cant_crew.insert(payer);
        assert!(
            candidates(&game, source, PlayerId(0), |id| !game
                .effect_store
                .cant_effects
                .cant_crew
                .contains(&id))
            .is_empty()
        );
        assert_eq!(
            candidates(&game, source, PlayerId(0), |_| true),
            vec![payer]
        );
    }
    #[test]
    fn exact_contributors_filter_invalid_answers_deduplicate_and_fill_without_overpaying() {
        struct Answer(Vec<ObjectId>);
        impl crate::decision::DecisionMaker for Answer {
            fn decide_objects(&mut self, _: &GameState, _: &crate::decisions::context::SelectObjectsContext) -> Vec<ObjectId> { self.0.clone() }
        }
        let game = crate::tests::test_helpers::setup_two_player_game();
        let eligible = vec![ObjectId(1), ObjectId(2), ObjectId(3)];
        for (answer, expected, sufficient) in [
            (vec![ObjectId(99), ObjectId(2), ObjectId(2)], vec![ObjectId(2), ObjectId(1)], true),
            (eligible.clone(), eligible.clone(), false),
            (vec![], vec![ObjectId(1), ObjectId(2)], true),
        ] {
            let mut dm = Answer(answer);
            let mut ctx = ExecutionContext::new(ObjectId(90), PlayerId(0), &mut dm);
            assert_eq!(select_contributors_with_requirement(&game, &mut ctx, eligible.clone(),
                ContributionRequirement::Exactly(2), "Contribute", |_| 50), Some((expected, sufficient)));
        }
    }

}
