//! Completion of positioned library movements, before replacement additions.
use crate::effects::cards::{
    LibraryCardPosition, arrange_library_cards, order_library_cards_with_hidden_labels,
};
use crate::events::processing::{EventOutcome, PreparedEventOutcome};
use crate::{
    effect::EffectOutcome,
    effects::{ExecutionContext, ExecutionError},
    game_state::GameState,
    ids::{ObjectId, PlayerId},
    snapshot::ObjectSnapshot,
    zone::Zone,
};
use std::collections::BTreeMap;
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SourceCompletion {
    Unchanged,
    SnapshotOnly,
    Rebind,
}
struct LibraryArrival<'a> {
    id: ObjectId,
    visibility: &'a super::LibraryArrivalVisibility,
}

fn place_group(
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    owner: PlayerId,
    position: LibraryCardPosition,
    arrivals: &[LibraryArrival],
) {
    // Tokens can move with the cards but are not cards their owner orders (CR 401.4).
    let cards: Vec<_> = arrivals
        .iter()
        .map(|a| a.id)
        .filter(|id| {
            game.object(*id)
                .is_some_and(|o| o.kind == crate::object::ObjectKind::Card)
        })
        .collect();
    let description = match position {
        LibraryCardPosition::Top => "Order cards put on top of your library, topmost first.",
        LibraryCardPosition::Bottom => {
            "Order cards put on the bottom of your library, topmost first."
        }
        LibraryCardPosition::NthFromTop(_) => {
            "Order cards put at the same position in your library, topmost first."
        }
    };
    let mut ordered =
        order_library_cards_with_hidden_labels(game, ctx, owner, description, &cards, |id| {
            arrivals
                .iter()
                .find(|a| a.id == id)?
                .visibility
                .hidden_label_for(owner)
        });
    if ctx.decision_maker.awaiting_choice() {
        return;
    }
    ordered.extend(
        arrivals
            .iter()
            .map(|a| a.id)
            .filter(|id| !cards.contains(id)),
    );
    let reason = "cards positioned in library";
    match position {
        LibraryCardPosition::Top => arrange_library_cards(game, owner, &ordered, &[], reason),
        LibraryCardPosition::Bottom => arrange_library_cards(game, owner, &[], &ordered, reason),
        LibraryCardPosition::NthFromTop(n) => {
            let Some(library) = game.player(owner).map(|p| &p.library) else {
                return;
            };
            let mut rest: Vec<_> = library
                .iter()
                .copied()
                .filter(|id| !ordered.contains(id))
                .collect();
            let index = rest.len().saturating_sub(n.saturating_sub(1));
            rest.splice(index..index, ordered.iter().rev().copied());
            game.forget_library_positions(owner, &ordered);
            game.set_player_library_order_with_audit(owner, rest, reason);
            for (offset, &id) in ordered.iter().enumerate() {
                game.record_simultaneous_library_placement(
                    id,
                    LibraryCardPosition::NthFromTop(n.saturating_add(offset)),
                );
            }
        }
    }
    for viewer in game.players.iter().map(|p| p.id).collect::<Vec<_>>() {
        let known: Vec<_> = arrivals
            .iter()
            .filter(|a| cards.contains(&a.id) && a.visibility.viewers.contains(&viewer))
            .map(|a| a.id)
            .collect();
        game.remember_known_library_group(
            viewer,
            owner,
            &cards,
            &known,
            viewer != owner && cards.len() > 1,
        );
    }
}

pub(super) fn complete_positioned_moves(
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    receipts: &[(ObjectId, PreparedEventOutcome<super::AppliedZoneChange>)],
    placements: &std::collections::HashMap<
        ObjectId,
        (
            crate::effects::cards::LibraryCardPosition,
            ObjectSnapshot,
            super::LibraryArrivalVisibility,
        ),
    >,
    source_policy: SourceCompletion,
) -> Result<EffectOutcome, ExecutionError> {
    let mut moved_ids = Vec::new();
    let mut affected_ids = Vec::new();
    let mut any_replaced = false;
    let mut any_prevented = false;
    let mut moved_source_lki = None;
    let mut groups =
        BTreeMap::<PlayerId, BTreeMap<LibraryCardPosition, Vec<LibraryArrival>>>::new();
    for (object_id, receipt) in receipts {
        let object_id = *object_id;
        let (position, pre_snapshot, visibility) = &placements[&object_id];
        let source_lki_before_move = (source_policy != SourceCompletion::Unchanged
            && pre_snapshot.object_id == ctx.source)
            .then(|| pre_snapshot.clone());
        let from_zone = pre_snapshot.zone;
        let original = receipt.original.clone();
        match original {
            EventOutcome::Prevented => {
                any_prevented = true;
            }
            EventOutcome::Proceed(result) => {
                if result.new_object_ids.is_empty() {
                    continue;
                }
                ctx.refresh_target_snapshot(pre_snapshot.clone());
                if let Some(snapshot) = source_lki_before_move.clone() {
                    if source_policy == SourceCompletion::Rebind {
                        moved_source_lki = Some(snapshot);
                    } else {
                        ctx.refresh_source_snapshot(snapshot);
                    }
                }

                if result.final_zone == Zone::Exile {
                    for &new_id in &result.new_object_ids {
                        game.add_exiled_with_source_link(ctx.source, new_id);
                    }
                } else if result.final_zone == Zone::Library {
                    for &id in &result.new_object_ids {
                        if let Some(object) = game.object(id).filter(|o| o.zone == Zone::Library) {
                            groups
                                .entry(object.owner)
                                .or_default()
                                .entry(*position)
                                .or_default()
                                .push(LibraryArrival { id, visibility });
                        }
                    }
                    if from_zone == Zone::Battlefield {
                        game.record_zone_change_results(object_id, result.new_object_ids.clone());
                    }
                }
                affected_ids.extend(result.new_object_ids.iter().copied());
                moved_ids.extend(result.new_object_ids.iter().copied());
            }
            EventOutcome::Replaced => {
                any_replaced = true;
                if let Some(result) = super::take_recorded_zone_change(game, object_id) {
                    affected_ids.extend(result.new_object_ids);
                }
            }
            EventOutcome::NotApplicable => {
                // A move within the library preserves this incarnation (CR 400.7).
                if from_zone == Zone::Library
                    && let Some(object) = game.object(object_id).filter(|o| o.zone == Zone::Library)
                {
                    groups
                        .entry(object.owner)
                        .or_default()
                        .entry(*position)
                        .or_default()
                        .push(LibraryArrival {
                            id: object_id,
                            visibility,
                        });
                    affected_ids.push(object_id);
                }
            }
        }
    }

    for owner in game.team_apnap_player_order() {
        if let Some(groups) = groups.remove(&owner) {
            for (position, arrivals) in groups {
                place_group(game, ctx, owner, position, &arrivals);
                if ctx.decision_maker.awaiting_choice() {
                    return Ok(EffectOutcome::count(0));
                }
            }
        }
    }

    for (id, receipt) in receipts {
        if let EventOutcome::Proceed(result) = &receipt.original
            && result.new_object_ids.len() > 1
        {
            super::record_library_component_order(game, *id, &mut result.clone(), &mut moved_ids);
        }
    }

    if source_policy == SourceCompletion::Rebind
        && let Some(new_source_id) = moved_ids.first().copied()
    {
        ctx.source = new_source_id;
    }
    if let Some(snapshot) = moved_source_lki {
        ctx.refresh_source_snapshot(snapshot);
    }

    if !moved_ids.is_empty() {
        return Ok(EffectOutcome::with_objects(moved_ids).with_affected_objects(affected_ids));
    }
    if !affected_ids.is_empty() && !any_replaced {
        return Ok(EffectOutcome::count(0).with_affected_objects(affected_ids));
    }
    if any_replaced {
        return Ok(EffectOutcome::replaced().with_affected_objects(affected_ids));
    }
    if any_prevented {
        return Ok(EffectOutcome::prevented());
    }
    Ok(EffectOutcome::target_invalid())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effects::EffectExecutor;
    use crate::{
        card::CardBuilder,
        ids::{CardId, PlayerId},
        target::ChooseSpec,
    };
    #[test]
    fn both_positioned_moves_keep_their_source_rebinding_contract() {
        for mode in 0..3 {
            let mut game = crate::tests::test_helpers::setup_two_player_game();
            let player = PlayerId(0);
            let card = CardBuilder::new(CardId::new(), "Moving source").build();
            let source = game.create_object_from_card(&card, player, Zone::Hand);
            let mut ctx = ExecutionContext::new_default(source, player);
            let output = if mode == 0 {
                super::super::MoveToLibraryNthFromTopEffect::new(ChooseSpec::Source, 1.into())
                    .execute_with_outputs(&mut game, &mut ctx)
                    .unwrap()
            } else {
                super::super::MoveToLibraryTopOrBottomChoiceEffect::new(if mode == 1 {
                    ChooseSpec::Source
                } else {
                    ChooseSpec::SpecificObject(source)
                })
                .execute_with_outputs(&mut game, &mut ctx)
                .unwrap()
            };
            let moved = output.outcome.objects().unwrap()[0];
            assert_eq!(game.object(moved).unwrap().zone, Zone::Library);
            assert_eq!(ctx.source, if mode == 1 { moved } else { source });
            assert_eq!(
                ctx.source_snapshot
                    .as_ref()
                    .map(|snapshot| snapshot.object_id),
                if mode == 2 { None } else { Some(source) }
            );
        }
    }
}
