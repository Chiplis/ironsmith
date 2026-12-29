//! If effect implementation.

use crate::effects::PreparedActionCapability as _;
use crate::effect::{EffectOutcome, EffectPredicate, EffectPredicateRuntimeExt, ExecutionFact};
use crate::effects::EffectExecutor;
use crate::effects::{ExecutionContext, ExecutionError};
use crate::filter::{ObjectFilterExt, player_filter_matches_game};
use crate::game_state::GameState;
use crate::target::ChooseSpec;
pub type IfEffect = ironsmith_core::IfEffect<crate::effect::Effect>;

fn object_filter_mentions_iterated_player(filter: &crate::target::ObjectFilter) -> bool {
    filter
        .controller
        .as_ref()
        .is_some_and(crate::target::PlayerFilter::mentions_iterated_player)
        || filter
            .owner
            .as_ref()
            .is_some_and(crate::target::PlayerFilter::mentions_iterated_player)
        || filter
            .targets_player
            .as_ref()
            .is_some_and(crate::target::PlayerFilter::mentions_iterated_player)
        || filter
            .targets_only_player
            .as_ref()
            .is_some_and(crate::target::PlayerFilter::mentions_iterated_player)
        || filter
            .attacking_player_or_planeswalker_controlled_by
            .as_ref()
            .is_some_and(crate::target::PlayerFilter::mentions_iterated_player)
        || filter
            .protected_by
            .as_ref()
            .is_some_and(crate::target::PlayerFilter::mentions_iterated_player)
        || filter
            .attached_to_player
            .as_ref()
            .is_some_and(crate::target::PlayerFilter::mentions_iterated_player)
        || filter
            .entered_battlefield_controller
            .as_ref()
            .is_some_and(crate::target::PlayerFilter::mentions_iterated_player)
        || filter
            .counters_put_on_this_turn
            .as_ref()
            .is_some_and(|constraint| constraint.source_controller.mentions_iterated_player())
        || filter
            .attached_to_object
            .as_deref()
            .is_some_and(object_filter_mentions_iterated_player)
        || filter
            .no_shared_creature_types_with
            .iter()
            .any(object_filter_mentions_iterated_player)
        || filter
            .characteristic_relations
            .iter()
            .any(|relation| object_filter_mentions_iterated_player(&relation.comparison))
        || filter
            .any_of
            .iter()
            .any(object_filter_mentions_iterated_player)
}

fn restriction_mentions_iterated_player(restriction: &crate::effect::Restriction) -> bool {
    match restriction {
        crate::effect::Restriction::MustBeBlockedBy { attacker, blockers } => {
            object_filter_mentions_iterated_player(attacker)
                || object_filter_mentions_iterated_player(blockers)
        }
        crate::effect::Restriction::PreventDamageFrom { sources, .. }
        | crate::effect::Restriction::PreventDamageTo { recipients: sources, .. }
        | crate::effect::Restriction::ActivateLoyaltyAbilitiesOf(sources)
        | crate::effect::Restriction::MustAttack(sources)
        | crate::effect::Restriction::MustBlock(sources)
        | crate::effect::Restriction::MaximumBlockers { filter: sources, .. } => {
            object_filter_mentions_iterated_player(sources)
        }
        crate::effect::Restriction::PlayLandsMatching(player, filter) => {
            player.mentions_iterated_player() || object_filter_mentions_iterated_player(filter)
        }
        crate::effect::Restriction::AttackPlayerOrPlaneswalkersControlledBy {
            attackers,
            player,
        }
        | crate::effect::Restriction::AttackPlayerOrPermanentsControlledBy {
            attackers,
            player,
        } => object_filter_mentions_iterated_player(attackers) || player.mentions_iterated_player(),
        _ => false,
    }
}

fn effect_mentions_iterated_player(effect: &crate::effect::Effect) -> bool {
    // A resolved conditional nested inside an opponent loop retains its
    // participant in the draw instruction, even without a target slot.
    if let Some(draw) = effect.downcast_ref::<crate::effects::DrawCardsEffect>()
        && draw.player.mentions_iterated_player()
    {
        return true;
    }
    if let Some(cant) = effect.downcast_ref::<crate::effects::CantEffect>()
        && restriction_mentions_iterated_player(&cant.restriction)
    {
        return true;
    }

    let mut found = false;
    effect.visit_child_effects(&mut |child| {
        if effect_mentions_iterated_player(child) {
            found = true;
        }
    });
    found
}

fn effect_list_mentions_iterated_player(effects: &[crate::effect::Effect]) -> bool {
    effects.iter().any(effect_mentions_iterated_player)
}

fn result_memories_share_characteristic(
    memories: &[&crate::effect::ObjectSnapshot],
    required_count: usize,
    characteristic: crate::ObjectCharacteristic,
) -> bool {
    match characteristic {
        crate::ObjectCharacteristic::AllCardTypes => memories.iter().any(|candidate| {
            memories
                .iter()
                .filter(|memory| {
                    crate::ObjectCharacteristic::card_type_sets_match(
                        &candidate.card_types,
                        &memory.card_types,
                    )
                })
                .count()
                >= required_count
        }),
        crate::ObjectCharacteristic::CardType => memories.iter().any(|candidate| {
            candidate.card_types.iter().any(|card_type| {
                memories
                    .iter()
                    .filter(|memory| memory.card_types.contains(card_type))
                    .count()
                    >= required_count
            })
        }),
        crate::ObjectCharacteristic::PermanentType => memories.iter().any(|candidate| {
            candidate
                .card_types
                .iter()
                .filter(|card_type| {
                    matches!(
                        card_type,
                        crate::types::CardType::Land
                            | crate::types::CardType::Creature
                            | crate::types::CardType::Artifact
                            | crate::types::CardType::Enchantment
                            | crate::types::CardType::Planeswalker
                            | crate::types::CardType::Battle
                    )
                })
                .any(|card_type| {
                    memories
                        .iter()
                        .filter(|memory| memory.card_types.contains(card_type))
                        .count()
                        >= required_count
                })
        }),
        crate::ObjectCharacteristic::Subtype(family) => memories.iter().any(|candidate| {
            candidate
                .subtypes
                .iter()
                .filter(|subtype| subtype.belongs_to_family(family))
                .any(|subtype| {
                    memories
                        .iter()
                        .filter(|memory| memory.subtypes.contains(subtype))
                        .count()
                        >= required_count
                })
        }),
        crate::ObjectCharacteristic::Color => crate::color::Color::ALL.into_iter().any(|color| {
            memories
                .iter()
                .filter(|memory| memory.colors.contains(color))
                .count()
                >= required_count
        }),
        crate::ObjectCharacteristic::ManaValue => memories.iter().any(|candidate| {
            memories
                .iter()
                .filter(|memory| memory.mana_value() == candidate.mana_value())
                .count()
                >= required_count
        }),
        crate::ObjectCharacteristic::Name => memories.iter().any(|candidate| {
            candidate
                .name
                .split(" // ")
                .chain(candidate.split_other_half_name())
                .filter(|name| !crate::filter::name_is_nameless(name))
                .any(|name| {
                    memories
                        .iter()
                        .filter(|memory| {
                            crate::filter::names_match(name, &memory.name)
                                || memory
                                    .split_other_half_name()
                                    .is_some_and(|other| crate::filter::names_match(name, other))
                        })
                        .count()
                        >= required_count
                })
        }),
    }
}

pub(super) fn predicate_matches_with_context(
    predicate: &EffectPredicate,
    outcome: &EffectOutcome,
    game: &GameState,
    ctx: &ExecutionContext,
) -> bool {
    if let EffectPredicate::ResultObjectsMatch {filter,negated}=predicate {
        let (Some(ids),Some(memory))=(outcome.result_objects(),outcome.result_object_memory()) else {return false;};
        // Both halves must describe the same exact original destination set.
        // An absent or partial packet must not turn into negative evidence.
        let ids=ids.iter().copied().collect::<std::collections::HashSet<_>>();
        let retained=memory.iter().map(|object|object.object_id).collect::<std::collections::HashSet<_>>();
        if ids!=retained {return false;}
        let context=ctx.filter_context(game);
        let matched=memory.iter().any(|object|filter.matches_snapshot(object,&context,game));
        return matched!=*negated;
    }
    // "excess damage is dealt to <objects> this way": an excess-damage event
    // of the antecedent whose recipient object matches the filter, judged as
    // the recipient is right after the damage (CR 120.4a).
    if let EffectPredicate::ExcessDamageDealtToObjectMatching(filter) = predicate {
        let context = ctx.filter_context(game);
        return outcome
            .events_of_type::<crate::events::DamageEvent>()
            .any(|event| {
                event.excess_damage > 0
                    && match event.target {
                        crate::events::DamageTarget::Object(id) => {
                            crate::snapshot::ObjectSnapshot::from_object_id(game, id)
                                .is_some_and(|snapshot| {
                                    filter.matches_snapshot(&snapshot, &context, game)
                                })
                        }
                        _ => false,
                    }
            });
    }
    if let EffectPredicate::AffectedObjectsShare { required_count, characteristic } = predicate {
        let Some(memory) = outcome.affected_object_memory() else { return false; };
        let mut seen = std::collections::HashSet::new();
        let objects = memory.iter().filter(|object| seen.insert(object.stable_id)).collect::<Vec<_>>();
        return *required_count >= 2 && objects.len() >= *required_count as usize
            && result_memories_share_characteristic(&objects, *required_count as usize, *characteristic);
    }
    if let EffectPredicate::PlayerActionObjectHasGreatestManaValue { player, action } = predicate {
        let objects = outcome.action_objects(*action, None);
        let Some(greatest) = objects.iter().map(|object| object.mana_value()).max() else { return false; };
        let filter_ctx = ctx.filter_context(game);
        return game.players.iter().any(|candidate| {
            player_filter_matches_game(player, candidate.id, game, &filter_ctx)
                && outcome.action_objects(*action, Some(candidate.id)).iter()
                    .any(|object| object.mana_value() == greatest)
        });
    }
    if let EffectPredicate::PlayerAffectedObjectHasGreatestManaValue { player } = predicate {
        let Some(all_memory) = outcome.affected_object_memory() else {
            return false;
        };
        let Some(greatest) = all_memory.iter().map(|memory| memory.mana_value()).max() else {
            return false;
        };
        let Some(partitions) = outcome.player_affected_object_memory() else {
            return false;
        };
        let filter_ctx = ctx.filter_context(game);
        return partitions.iter().any(|(affected_player, memory)| {
            player_filter_matches_game(player, *affected_player, game, &filter_ctx)
                && memory.iter().any(|object| object.mana_value() == greatest)
        });
    }

    let EffectPredicate::PriorEffectResult(surface) = predicate else {
        return predicate.evaluate_outcome(outcome);
    };
    if surface.negated {
        let mut positive = surface.clone();
        positive.negated = false;
        return !predicate_matches_with_context(
            &EffectPredicate::PriorEffectResult(positive),
            outcome,
            game,
            ctx,
        );
    }
    if matches!(surface.action, crate::effect::PriorEffectAction::CountersMoved(_)) {
        return outcome.count_or_zero() > 0;
    }
    // "When it connives this way" (Psychic Pickpocket): the instructed object
    // is the actor, not a player. CR 701.50c: an object that left the
    // battlefield still connives, and "when [it] connives" abilities trigger,
    // so the connive instruction's own success decides, never the object's
    // current zone. A zero/invalid connive reports no action (CR 701.50e).
    if matches!(surface.actor, crate::effect::PriorEffectResultActor::It)
        && surface.action == crate::effect::PriorEffectAction::Connived
    {
        let instruction = outcome.instruction_result();
        let connived = |result: &EffectOutcome| {
            result
                .events_of_type::<crate::events::KeywordActionEvent>()
                .any(|event| event.action == crate::events::KeywordActionKind::Connive)
        };
        let acted = |result: &EffectOutcome| {
            !result.status.is_failure()
                && matches!(&result.value,
                    crate::effect::OutcomeValue::Objects(objects) if !objects.is_empty())
        };
        return connived(outcome) || connived(instruction) || acted(outcome) || acted(instruction);
    }
    if surface.action == crate::effect::PriorEffectAction::Died {
        let filter_ctx = ctx.filter_context(game);
        let recorded =
            crate::effects::outcome_recording::action_objects(outcome, surface.action, None);
        let known = recorded.is_some();
        let matching = recorded.as_deref().or_else(|| outcome.affected_object_memory()).unwrap_or_default().iter()
            .filter(|memory| memory.card_types.contains(&crate::types::CardType::Creature)
                && surface.filter.matches_snapshot(memory, &filter_ctx, game)
                && (known || outcome.execution_facts.iter().any(|fact|
                                matches!(fact, crate::effect::ExecutionFact::ObjectsDied(ids) if ids.contains(&memory.object_id)))
                            || outcome.events_of_type::<crate::events::ZoneChangeEvent>().any(|event|
                    event.from == crate::zone::Zone::Battlefield
                        && event.to == crate::zone::Zone::Graveyard
                        && event.objects.contains(&memory.object_id))))
            .collect::<Vec<_>>();
        if matching.len() < surface.required_count.unwrap_or(1) as usize {
            return false;
        }
        return surface.shared_characteristic.is_none_or(|characteristic| {
            result_memories_share_characteristic(
                &matching,
                surface.required_count.unwrap_or(2) as usize,
                characteristic,
            )
        });
    }
    if surface.action == crate::effect::PriorEffectAction::Tapped {
        let actor = match surface.actor {
            crate::effect::PriorEffectResultActor::You => Some(ctx.controller),
            crate::effect::PriorEffectResultActor::ThatPlayer => {
                let Some(player) = ctx.iteration.iterated_player else { return false; };
                Some(player)
            }
            crate::effect::PriorEffectResultActor::Passive => None,
            crate::effect::PriorEffectResultActor::It => return false,
        };
        let filter_ctx = ctx.filter_context(game);
        let mut seen = std::collections::HashSet::new();
        let matching = outcome.instruction_result()
            .events_of_type::<crate::events::other::PermanentTappedEvent>()
            .filter(|event| actor.is_none_or(|actor| event.actor == Some(actor)))
            .filter_map(|event| if actor.is_some() {
                event.before_snapshot.as_ref().or(event.snapshot.as_ref())
            } else { event.snapshot.as_ref() })
            .filter(|snapshot| seen.insert(snapshot.object_id))
            .filter(|snapshot| surface.filter.matches_snapshot(snapshot, &filter_ctx, game))
            .collect::<Vec<_>>();
        if matching.len() < surface.required_count.unwrap_or(1) as usize { return false; }
        return surface.shared_characteristic.is_none_or(|characteristic| {
            result_memories_share_characteristic(&matching,
                surface.required_count.unwrap_or(2) as usize, characteristic)
        });
    }
    if surface.action == crate::effect::PriorEffectAction::PutIntoHand {
        let player = match surface.actor {
            crate::effect::PriorEffectResultActor::You => Some(ctx.controller),
            crate::effect::PriorEffectResultActor::ThatPlayer => {
                match ctx.iteration.iterated_player {
                    Some(player) => Some(player),
                    None => return false,
                }
            }
            crate::effect::PriorEffectResultActor::Passive => None,
            crate::effect::PriorEffectResultActor::It => return false,
        };
        let filter_ctx = ctx.filter_context(game);
        let instruction = outcome.instruction_result();
        let original_arrivals = instruction.execution_facts.iter().filter_map(|fact| {
            if let ExecutionFact::OriginalZoneMoveCards(cards) = fact { Some(cards) } else { None }
        }).collect::<Vec<_>>();
        let mut seen = std::collections::HashSet::new();
        let cards = outcome
            .instruction_result()
            .execution_facts
            .iter()
            .filter_map(|fact| {
                let ExecutionFact::CardsPutIntoHand {
                    player: recipient,
                    cards,
                } = fact
                else {
                    return None;
                };
                player
                    .is_none_or(|player| player == *recipient)
                    .then_some(cards)
            })
            .flatten()
            // Replacement programs may put an unrelated card into hand.
            // The movement owner's exact arrival receipt distinguishes that
            // action from the original instruction, even after a later move.
            .filter(|card| original_arrivals.is_empty() || original_arrivals.iter().any(|cards| {
                cards.iter().any(|original| original.object_id == card.object_id)
            }))
            .filter(|card| seen.insert(card.object_id))
            .filter(|card| surface.filter.matches_snapshot(card, &filter_ctx, game))
            .collect::<Vec<_>>();
        if cards.len() < surface.required_count.unwrap_or(1) as usize {
            return false;
        }
        return surface.shared_characteristic.is_none_or(|characteristic| {
            result_memories_share_characteristic(
                &cards,
                surface.required_count.unwrap_or(2) as usize,
                characteristic,
            )
        });
    }
    if surface.action == crate::effect::PriorEffectAction::Drawn
        && surface.filter == crate::target::ObjectFilter::default()
        && surface.shared_characteristic.is_none()
    {
        let player = match surface.actor {
            crate::effect::PriorEffectResultActor::You => Some(ctx.controller),
            crate::effect::PriorEffectResultActor::ThatPlayer => {
                match ctx.iteration.iterated_player {
                    Some(player) => Some(player),
                    None => return false,
                }
            }
            crate::effect::PriorEffectResultActor::Passive => None,
            crate::effect::PriorEffectResultActor::It => return false,
        };
        if let Some(objects) = crate::effects::outcome_recording::action_objects(
            outcome,
            surface.action,
            player.as_ref().map(std::slice::from_ref),
        ) {
            return objects.len() >= surface.required_count.unwrap_or(1) as usize;
        }
        let drawn: u32 = outcome
            .instruction_result()
            .events_of_type::<crate::events::CardsDrawnEvent>()
            .filter(|event| player.is_none_or(|player| event.player == player))
            .map(|event| event.amount())
            .sum();
        return drawn >= surface.required_count.unwrap_or(1);
    }
    // An "unless" clause may have exited its payer scope. The single
    // target player remains bound for the next sentence.
    let that_player = ctx.iteration.iterated_player.or_else(|| match ctx.targets.as_slice() {
        [crate::effects::ResolvedTarget::Player(player)] => Some(*player),
        _ => None,
    });
    if surface.filter == crate::target::ObjectFilter::default()
        && surface.required_count.is_none()
        && surface.shared_characteristic.is_none()
    {
        let player = match surface.actor {
            crate::effect::PriorEffectResultActor::You => Some(ctx.controller),
            crate::effect::PriorEffectResultActor::ThatPlayer => {
                let Some(player) = that_player else {
                    return false;
                };
                Some(player)
            }
            crate::effect::PriorEffectResultActor::Passive => None,
            crate::effect::PriorEffectResultActor::It => return false,
        };
        if let Some(objects) = crate::effects::outcome_recording::action_objects(
            outcome,
            surface.action,
            player.as_ref().map(std::slice::from_ref),
        ) {
            return !objects.is_empty();
        }
        return predicate.evaluate_outcome(outcome.instruction_result());
    }

    let actor = match surface.actor {
        crate::effect::PriorEffectResultActor::You => Some(ctx.controller),
        crate::effect::PriorEffectResultActor::ThatPlayer => {
            let Some(player) = that_player else {
                return false;
            };
            Some(player)
        }
        crate::effect::PriorEffectResultActor::Passive => None,
        crate::effect::PriorEffectResultActor::It => return false,
    };
    let players = actor.map(|actor| vec![actor]);
    let recorded = crate::effects::outcome_recording::action_objects(
        outcome,
        surface.action,
        players.as_deref(),
    );
    // A combined "surveil/scry, then you may reveal" instruction also
    // remembers the cards merely looked at. Only reveal events from this
    // instruction qualify, even if a continuous effect makes the top public.
    let revealed = (recorded.is_none()
        && surface.action == crate::effect::PriorEffectAction::Revealed
        && outcome.instruction_result().events_of_type::<crate::events::KeywordActionEvent>()
            .any(|event| matches!(event.action, crate::events::KeywordActionKind::Surveil
                | crate::events::KeywordActionKind::Scry)))
        .then(|| {
            outcome.instruction_result().events_of_type::<crate::events::CardRevealedEvent>()
                .filter(|event| actor.is_none_or(|player| player == event.player))
                .filter_map(|event| event.snapshot.clone())
                .collect::<Vec<_>>()
        });
    // "When a creature is sacrificed this way": an outcome that records its
    // actions but no sacrifice (the exile alternative of a choice) did not
    // sacrifice anything, even though it remembers a matching object
    // (CR 701.21a).
    if recorded.is_none()
        && surface.action == crate::effect::PriorEffectAction::Sacrificed
        && outcome.instruction_result().execution_facts.iter()
            .any(|fact| matches!(fact, ExecutionFact::ActionObjects { .. }))
    {
        return false;
    }
    let Some(memories) = recorded
        .as_deref()
        .or(revealed.as_deref())
        .or_else(|| outcome.affected_object_memory())
    else {
        return false;
    };
    let filter_ctx = ctx.filter_context(game);
    let matching = memories
        .iter()
        // Typed mill receipts identify the exact public destinations (701.17c),
        // including replacement mills (701.17d). Only legacy mixed memories
        // need the library-origin guard to exclude unrelated created tokens.
        .filter(|memory| {
            surface.action != crate::effect::PriorEffectAction::Milled
                || recorded.is_some()
                || (memory.zone == crate::zone::Zone::Library && !memory.is_token)
        })
        .filter(|memory| surface.filter.matches_snapshot(memory, &filter_ctx, game))
        .collect::<Vec<_>>();
    if surface
        .required_count
        .is_some_and(|required| matching.len() < required as usize)
    {
        return false;
    }
    if let Some(characteristic) = surface.shared_characteristic {
        return result_memories_share_characteristic(
            &matching,
            surface.required_count.unwrap_or(2) as usize,
            characteristic,
        );
    }
    !matching.is_empty()
}

/// Effect that branches based on a prior effect's result.
///
/// Looks up the result of an effect executed with `WithId`, evaluates the predicate,
/// and executes either `then` or `else_` effects.
///
/// # Fields
///
/// * `condition` - The EffectId to check
/// * `predicate` - How to evaluate success
/// * `then` - Effects to execute if predicate is true
/// * `else_` - Effects to execute if predicate is false
///
/// # Example
///
/// ```ignore
/// // "Sacrifice a creature. If you do, draw two cards."
/// let effects = vec![
///     Effect::with_id(EffectId(0), Effect::sacrifice(ObjectFilter::creature(), 1)),
///     Effect::if_then(
///         EffectId(0),
///         EffectPredicate::Happened,
///         vec![Effect::draw(2)],
///     ),
/// ];
/// ```
#[derive(Clone)]
pub(crate) struct PreparedIfBranch {
    pub(crate) player: Option<crate::ids::PlayerId>,
    pub(crate) effects: Vec<crate::effect::Effect>,
    pub(crate) repetitions: usize,
    pub(crate) branch: usize,
}

/// Freeze contextual result predicates and participant partitions once.
pub(crate) fn prepare_if_branches(
    effect: &IfEffect,
    game: &GameState,
    ctx: &ExecutionContext,
) -> Vec<PreparedIfBranch> {
    let outcome = ctx
        .get_outcome(effect.condition)
        .cloned()
        .unwrap_or_else(EffectOutcome::impossible);
    let outcome = outcome.instruction_result();

    // "If a player does, counter this spell" is collective whether the
    // offer was phrased as "any player" or "each player". Declines must
    // not veto other payments and there is only one spell to counter.
    if matches!(effect.predicate, EffectPredicate::Happened)
        && effect.else_.is_empty()
        && let [action] = effect.then.as_slice()
        && action.downcast_ref::<crate::effects::CounterEffect>()
            .is_some_and(|counter| matches!(counter.target.base(), crate::target::ChooseSpec::Source))
        && let Some(counts) = outcome.execution_facts.iter().find_map(|fact| match fact {
            ExecutionFact::PlayerCounts(counts) => Some(counts),
            _ => None,
        })
    {
        return counts.iter().any(|(_, count)| *count > 0)
            .then(|| PreparedIfBranch {
                player: None,
                effects: effect.then.clone(),
                repetitions: 1,
                branch: 0,
            })
            .into_iter()
            .collect();
    }

    // "Each player may draw a card. Each opponent who does ..." (The Second
    // Doctor): an accepted per-player option is also a per-participant
    // result when read back inside a player loop.
    let per_player_chosen = matches!(effect.predicate, EffectPredicate::Chosen)
        && ctx.iteration.iterated_player.is_some();
    if (matches!(
        effect.predicate,
        EffectPredicate::Happened
            | EffectPredicate::DidNotHappen
            | EffectPredicate::SearchedLibrary
    ) || per_player_chosen) && (effect.per_player_result
        || effect_list_mentions_iterated_player(&effect.then)
        || effect_list_mentions_iterated_player(&effect.else_))
        && let Some(player_counts) = outcome.execution_facts.iter().find_map(|fact| match fact {
            ExecutionFact::PlayerCounts(counts) => Some(counts.clone()),
            _ => None,
        })
    {
        let mut branches = Vec::new();
        let searched_players = outcome
            .events
            .iter()
            .filter_map(|event| {
                event
                    .downcast::<crate::events::SearchLibraryEvent>()
                    .map(|event| event.player)
            })
            .collect::<Vec<_>>();
        // Inside a player loop the condition belongs to the iterated
        // player alone ("each opponent who didn't ..."): evaluate only
        // that player's result, treating a player who took no part in
        // the earlier action as one for whom it did not happen.
        let player_counts = match ctx.iteration.iterated_player {
            // An event-bound player is also the default "that player"
            // reference at top level. When only other players were offered
            // a choice, evaluate their actual outcomes, not a fabricated
            // zero for the player whose event triggered the offer.
            Some(player) if effect.per_player_result
                && ctx.iteration.trigger_bound_player == Some(player)
                && !player_counts.iter().any(|(participant, _)| *participant == player) =>
            {
                player_counts
            }
            Some(iterated) => vec![(
                iterated,
                player_counts
                    .iter()
                    .find(|(player, _)| *player == iterated)
                    .map(|(_, count)| *count)
                    .unwrap_or(0),
            )],
            None => player_counts,
        };
        for (player_id, count) in player_counts {
            let predicate_matches = match effect.predicate {
                EffectPredicate::Happened | EffectPredicate::Chosen => count > 0,
                EffectPredicate::DidNotHappen => count <= 0,
                EffectPredicate::SearchedLibrary => searched_players.contains(&player_id),
                _ => false,
            };
            let branch = if predicate_matches {
                &effect.then
            } else {
                &effect.else_
            };
            branches.push(PreparedIfBranch {
                player: Some(player_id),
                effects: branch.clone(),
                repetitions: 1,
                branch: if predicate_matches { 0 } else { 1 },
            });
        }
        return branches;
    }

    let match_repetitions = if let EffectPredicate::Value(cmp) = &effect.predicate {
        let chosen_numbers = outcome
            .execution_facts
            .iter()
            .filter_map(|fact| match fact {
                ExecutionFact::ChosenNumber(n) => Some(i64::from(*n)),
                _ => None,
            })
            .collect::<Vec<_>>();
        if chosen_numbers.is_empty() {
            None
        } else {
            let matches = chosen_numbers
                .into_iter()
                .filter(|value| cmp.evaluate_wide(*value))
                .count();
            Some(matches)
        }
    } else {
        None
    };

    let (branch, repetitions, branch_identity) = if let Some(matches) = match_repetitions {
        if matches > 0 {
            (&effect.then, matches, 0)
        } else {
            (&effect.else_, 1, 1)
        }
    } else if predicate_matches_with_context(&effect.predicate, outcome, game, ctx) {
        (&effect.then, 1, 0)
    } else {
        (&effect.else_, 1, 1)
    };

    if branch.is_empty() {
        Vec::new()
    } else {
        vec![PreparedIfBranch {
            player: None,
            effects: branch.clone(),
            repetitions,
            branch: branch_identity,
        }]
    }
}

fn if_branch_cursor(branches: &[PreparedIfBranch]) -> Box<dyn crate::effects::ActionProgramCursor> {
    super::branch_program::selected_branch_cursor(
        branches
            .iter()
            .enumerate()
            .map(
                |(index, branch)| super::branch_program::SelectedProgramBranch {
                    effects: branch.effects.clone(),
                    identity: vec![branch.branch, index],
                    repetitions: branch.repetitions,
                    scope: crate::effects::ProgramActionScope {
                        iterated_player: branch.player.map(Some),
                        ..Default::default()
                    },
                    child_scope: None,
                    first_scope: None,
                    match_before_first: true,
                },
            )
            .collect(),
    )
}

pub(crate) fn execute_if_branches_with_outputs(
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    branches: &[PreparedIfBranch],
) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
    super::action_program::execute_action_program_with_outputs(
        if_branch_cursor(branches),
        game,
        ctx,
        crate::effects::EffectExecutionPurpose::Action,
    )
}

/// A shared antecedent selects an exact roster for one simultaneous authored
/// action. Delegate it to the same player-action owner as ordinary ForPlayers.
fn correlated_branch(effect: &IfEffect, branches: &[PreparedIfBranch])
    -> Option<(Vec<crate::ids::PlayerId>, Vec<crate::effect::Effect>)> {
    if !effect.per_player_result || !effect.else_.is_empty() { return None; }
    let first = branches.iter().find(|branch| !branch.effects.is_empty())?;
    if !first.effects.iter().all(|effect| effect.0.supports_simultaneous_player_action()
        || effect.0.is_read_only_simultaneous_player_action()
        || effect.0.supports_prepared_action_program()) { return None; }
    if !branches.iter().filter(|branch| !branch.effects.is_empty()).all(|branch|
        branch.player.is_some() && branch.repetitions == 1 && branch.effects == first.effects) { return None; }
    let participants = branches.iter().filter(|branch| !branch.effects.is_empty())
        .filter_map(|branch| branch.player).collect::<Vec<_>>();
    (participants.len() > 1).then(|| (participants, first.effects.clone()))
}

crate::effect_defaults!(IfEffect => IfEffect;
    CostCapability, ManaProductionCapability
);

impl crate::effects::EffectStructure for IfEffect {
    fn visit_child_effects(&self, visitor: &mut dyn FnMut(&crate::effect::Effect)) {
        for effect in &self.then {
            visitor(effect);
        }
        for effect in &self.else_ {
            visitor(effect);
        }
    }
}

impl crate::effects::TargetingCapability for IfEffect {
    fn target_reuse_policy(&self) -> crate::effects::TargetReusePolicy {
        // A fresh target in a conditional branch is still announced at cast time.
        super::target_metadata::first_targeted_effect(&[&self.then, &self.else_])
            .map_or(crate::effects::TargetReusePolicy::ReuseCompatiblePrevious, |effect| {
                effect.0.target_reuse_policy()
            })
    }

    fn get_target_spec(&self) -> Option<&ChooseSpec> {
        super::target_metadata::first_target_spec(&[&self.then, &self.else_])
    }

    fn decision_related_object_specs(&self) -> Vec<ChooseSpec> {
        super::target_metadata::related_object_specs(&[&self.then, &self.else_])
    }

    fn target_description(&self) -> &'static str {
        super::target_metadata::first_target_description(&[&self.then, &self.else_], "target")
    }

    fn get_target_count(&self) -> Option<crate::effect::ChoiceCount> {
        super::target_metadata::first_target_count(&[&self.then, &self.else_])
    }

    fn get_target_distribution_value(&self) -> Option<&crate::effect::Value> {
        super::target_metadata::first_target_distribution(&[&self.then, &self.else_])
    }
}

impl crate::effects::PreparedActionCapability for IfEffect {
    fn supports_prepared_action_program(&self) -> bool {
        // A per-player antecedent owns its own simultaneous roster boundary.
        !self.per_player_result && self.then
            .iter()
            .chain(&self.else_)
            .all(super::action_program::action_program_child_is_prepared)
    }
    fn select_prepared_action_program(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<Option<Box<dyn crate::effects::ActionProgramCursor>>, ExecutionError> {
        if ctx.decision_maker.awaiting_choice() {
            return Ok(None);
        }
        let branches = prepare_if_branches(self, game, ctx);
        Ok(Some(if_branch_cursor(&branches)))
    }
}

impl crate::effects::EffectForecast for IfEffect {
    fn forecast_children(&self) -> crate::effects::ForecastChildren {
        crate::effects::ForecastChildren::Chosen
    }
}

impl EffectExecutor for IfEffect {
    fn supports_replacement_draw_continuation(&self) -> bool {
        self.then.iter().chain(&self.else_).all(crate::effects::replacement::replacement_effect_supported)
    }
    fn prepare_replacement_draw_continuation_with_outputs(
        &self, game: &mut GameState, ctx: &mut ExecutionContext,
    ) -> Result<crate::effects::SimultaneousEffectCommit<crate::effects::CompletedEffectOutputs>, ExecutionError> {
        let branches = prepare_if_branches(self, game, ctx);
        if let Some((participants, effects)) = correlated_branch(self, &branches) {
            let excluded = participants.into_iter().fold(crate::target::PlayerFilter::Any, |remaining, player|
                crate::target::PlayerFilter::excluding(remaining, crate::target::PlayerFilter::Specific(player)));
            let filter = crate::target::PlayerFilter::excluding(crate::target::PlayerFilter::Any, excluded);
            return super::ForPlayersEffect::new(filter, effects).prepare_draw_continuation(game, ctx)
                .map(super::for_players::ForPlayersDrawProgress::into_commit);
        }
        let parent = crate::effects::ExecutionContextCheckpoint::capture(ctx);
        let cursor = self.select_prepared_action_program(game, ctx)?;
        super::object_iteration::prepare_iteration_continuation(cursor, game, ctx, parent)
    }

    #[crate::effects::project_effect_outcome]
    fn execute_with_outputs(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
        // A prior instruction that never ran (a declined optional, an
        // untaken branch, an antecedent skipped because its object is gone)
        // left no result: it didn't happen (CR 608.2c).
        let branches = prepare_if_branches(self, game, ctx);
        if let Some((participants, effects)) = correlated_branch(self, &branches) {
            return super::execute_player_occurrences_with_outputs(&effects, participants, game, ctx);
        }
        execute_if_branches_with_outputs(game, ctx, &branches)
    }
}

#[cfg(test)]
mod tests {
    use crate::effects::TargetingCapability as _;
    use super::*;
    use crate::ids::PlayerId;
    use crate::test_prelude::*;

    fn setup_game() -> GameState {
        crate::tests::test_helpers::setup_two_player_game()
    }

    #[test]
    fn test_if_then_branch_taken() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);

        // Simulate a prior effect that "happened"
        ctx.store_outcome(EffectId(0), EffectOutcome::count(1));

        let initial_life = game.player(alice).unwrap().life;

        let effect = IfEffect::if_then(
            EffectId(0),
            EffectPredicate::Happened,
            vec![Effect::gain_life(5)],
        );
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        // Then branch should execute
        assert_eq!(result.value, crate::effect::OutcomeValue::Count(5));
        assert_eq!(game.player(alice).unwrap().life, initial_life + 5);
    }

    #[test]
    fn test_if_then_branch_not_taken() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);

        // Simulate a prior effect that didn't happen
        ctx.store_outcome(EffectId(0), EffectOutcome::count(0));

        let initial_life = game.player(alice).unwrap().life;

        let effect = IfEffect::if_then(
            EffectId(0),
            EffectPredicate::Happened,
            vec![Effect::gain_life(5)],
        );
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        // Then branch should NOT execute (no else branch, so Resolved)
        assert_eq!(result.status, crate::effect::OutcomeStatus::Succeeded);
        assert_eq!(game.player(alice).unwrap().life, initial_life);
    }

    #[test]
    fn player_partition_did_not_branch_applies_only_to_zero_count_player() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);
        let condition = EffectId(19);
        ctx.store_outcome(
            condition,
            EffectOutcome::count(1).with_player_counts(vec![(alice, 1), (bob, 0)]),
        );

        IfEffect::if_then(
            condition,
            EffectPredicate::DidNotHappen,
            vec![Effect::lose_life_player(
                crate::effect::Value::Fixed(1),
                PlayerFilter::IteratedPlayer,
            )],
        )
        .with_per_player_result(true)
        .execute(&mut game, &mut ctx)
        .expect("per-player result branch should resolve");

        assert_eq!(game.player(alice).expect("alice").life, 20);
        assert_eq!(game.player(bob).expect("bob").life, 19);
    }

    #[test]
    fn unmarked_player_counts_keep_one_global_result_evaluation() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);
        let condition = EffectId(20);
        ctx.store_outcome(
            condition,
            EffectOutcome::count(1).with_player_counts(vec![(alice, 1), (bob, 1)]),
        );

        IfEffect::if_then(
            condition,
            EffectPredicate::Happened,
            vec![Effect::gain_life(1)],
        )
        .execute(&mut game, &mut ctx)
        .expect("an ordinary result branch should resolve once");

        assert_eq!(game.player(alice).expect("alice").life, 21);
        assert_eq!(game.player(bob).expect("bob").life, 20);
    }

    #[test]
    fn test_if_else_branch() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);

        // Simulate a prior effect that didn't happen
        ctx.store_outcome(EffectId(0), EffectOutcome::count(0));

        let initial_life = game.player(alice).unwrap().life;

        let effect = IfEffect::new(
            EffectId(0),
            EffectPredicate::Happened,
            vec![Effect::gain_life(5)],
            vec![Effect::gain_life(2)], // else branch
        );
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        // Else branch should execute
        assert_eq!(result.value, crate::effect::OutcomeValue::Count(2));
        assert_eq!(game.player(alice).unwrap().life, initial_life + 2);
    }

    #[test]
    fn test_if_uses_full_outcome_not_only_summary_result() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);

        ctx.store_outcome(
            EffectId(0),
            EffectOutcome::with_details(
                crate::effect::OutcomeStatus::Succeeded,
                crate::effect::OutcomeValue::Count(0),
                vec![crate::events::RawEvent::new_with_provenance(
                    crate::events::TapEvent { permanent: source },
                    crate::provenance::ProvNodeId::default(),
                )],
                Vec::new(),
            ),
        );

        let initial_life = game.player(alice).unwrap().life;
        let effect = IfEffect::if_then(
            EffectId(0),
            EffectPredicate::Happened,
            vec![Effect::gain_life(5)],
        );
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.value, crate::effect::OutcomeValue::Count(5));
        assert_eq!(game.player(alice).unwrap().life, initial_life + 5);
    }

    #[test]
    fn negated_prior_result_means_no_matching_objects_not_any_nonmatch() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);
        let mut surface = crate::effect::PriorEffectResultSurface::new(
            crate::effect::PriorEffectAction::Revealed,
            crate::target::ObjectFilter::default().with_type(crate::types::CardType::Creature),
            crate::effect::PriorEffectResultActor::Passive,
            crate::effect::PriorEffectResultQuantifier::One,
        );
        surface.negated = true;
        let predicate = EffectPredicate::PriorEffectResult(surface);
        for (types, expected) in [
            (vec![], true),
            (vec![crate::types::CardType::Land], true),
            (vec![crate::types::CardType::Creature], false),
            (
                vec![
                    crate::types::CardType::Land,
                    crate::types::CardType::Creature,
                ],
                false,
            ),
        ] {
            let memories = types
                .iter()
                .enumerate()
                .map(|(i, ty)| {
                    let id = crate::ids::ObjectId::from_raw(1000 + i as u64);
                    {
                        let mut snapshot = crate::snapshot::ObjectSnapshot::public_placeholder(
                            id,
                            crate::ids::StableId::from(id),
                            alice,
                            alice,
                            crate::zone::Zone::Library,
                        );
                        snapshot.name = "Revealed Probe".into();
                        snapshot.power = None;
                        snapshot.toughness = None;
                        snapshot.linked_face_mana_value = Some((1) as u32);
                        snapshot.card_types = vec![*ty];
                        snapshot.colors = crate::color::ColorSet::default();
                        snapshot.subtypes = vec![];
                        snapshot.is_token = false;
                        snapshot
                    }
                })
                .collect();
            let outcome =
                EffectOutcome::count(types.len() as i32).with_affected_object_memory(memories);
            assert_eq!(predicate.evaluate_outcome(&outcome), expected);
            assert_eq!(
                predicate_matches_with_context(&predicate, &outcome, &game, &ctx),
                expected
            );
            ctx.store_outcome(EffectId(0), outcome);
            let life = game.player(alice).unwrap().life;
            IfEffect::if_then(EffectId(0), predicate.clone(), vec![Effect::gain_life(1)])
                .execute(&mut game, &mut ctx)
                .unwrap();
            assert_eq!(game.player(alice).unwrap().life, life + i32::from(expected));
        }
    }

    #[test]
    fn prior_result_counted_shared_color_uses_filtered_affected_object_memory() {
        fn memory(
            id: u64,
            card_type: crate::types::CardType,
            colors: crate::color::ColorSet,
        ) -> crate::effect::ObjectSnapshot {
            let object_id = crate::ids::ObjectId::from_raw(id);
            {
                let mut snapshot = crate::snapshot::ObjectSnapshot::public_placeholder(
                    object_id,
                    crate::ids::StableId::from(object_id),
                    PlayerId::from_index(0),
                    PlayerId::from_index(0),
                    crate::zone::Zone::Library,
                );
                snapshot.name = format!("Card {id}");
                snapshot.power = None;
                snapshot.toughness = None;
                snapshot.linked_face_mana_value = Some((id as i32) as u32);
                snapshot.card_types = vec![card_type];
                snapshot.colors = colors;
                snapshot.subtypes = Vec::new();
                snapshot.is_token = false;
                snapshot
            }
        }

        let game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = crate::ids::ObjectId::from_raw(100);
        let ctx = ExecutionContext::new_default(source, alice);
        let mut nonland = crate::target::ObjectFilter::default();
        nonland
            .excluded_card_types
            .push(crate::types::CardType::Land);
        let predicate = EffectPredicate::PriorEffectResult(
            crate::effect::PriorEffectResultSurface::new(
                crate::effect::PriorEffectAction::Milled,
                nonland,
                crate::effect::PriorEffectResultActor::Passive,
                crate::effect::PriorEffectResultQuantifier::One,
            )
            .with_count_sharing(2, crate::ObjectCharacteristic::Color),
        );

        let shared_blue = EffectOutcome::count(2).with_affected_object_memory(vec![
            memory(
                1,
                crate::types::CardType::Creature,
                crate::color::ColorSet::BLUE,
            ),
            memory(
                2,
                crate::types::CardType::Instant,
                crate::color::ColorSet::BLUE,
            ),
        ]);
        assert!(predicate_matches_with_context(
            &predicate,
            &shared_blue,
            &game,
            &ctx
        ));

        let different_colors = EffectOutcome::count(2).with_affected_object_memory(vec![
            memory(
                3,
                crate::types::CardType::Creature,
                crate::color::ColorSet::BLUE,
            ),
            memory(
                4,
                crate::types::CardType::Instant,
                crate::color::ColorSet::RED,
            ),
        ]);
        assert!(!predicate_matches_with_context(
            &predicate,
            &different_colors,
            &game,
            &ctx
        ));

        let matching_land_is_excluded = EffectOutcome::count(2).with_affected_object_memory(vec![
            memory(
                5,
                crate::types::CardType::Creature,
                crate::color::ColorSet::BLUE,
            ),
            memory(
                6,
                crate::types::CardType::Land,
                crate::color::ColorSet::BLUE,
            ),
        ]);
        assert!(!predicate_matches_with_context(
            &predicate,
            &matching_land_is_excluded,
            &game,
            &ctx
        ));

        let three_share_predicate = EffectPredicate::PriorEffectResult(
            crate::effect::PriorEffectResultSurface::new(
                crate::effect::PriorEffectAction::Milled,
                crate::target::ObjectFilter::default(),
                crate::effect::PriorEffectResultActor::Passive,
                crate::effect::PriorEffectResultQuantifier::One,
            )
            .with_count_sharing(3, crate::ObjectCharacteristic::Color),
        );
        let only_a_pair_shares_blue = EffectOutcome::count(3).with_affected_object_memory(vec![
            memory(
                7,
                crate::types::CardType::Creature,
                crate::color::ColorSet::BLUE,
            ),
            memory(
                8,
                crate::types::CardType::Instant,
                crate::color::ColorSet::BLUE,
            ),
            memory(
                9,
                crate::types::CardType::Sorcery,
                crate::color::ColorSet::RED,
            ),
        ]);
        assert!(!predicate_matches_with_context(
            &three_share_predicate,
            &only_a_pair_shares_blue,
            &game,
            &ctx
        ));
    }

    #[test]
    fn action_extremum_excludes_draws_and_compares_all_participants_discards() {
        let game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source = crate::ids::ObjectId::from_raw(100);
        let ctx = ExecutionContext::new_default(source, alice);
        let memory = |id, player, mana_value| {
            let id = crate::ids::ObjectId::from_raw(id);
            let mut object = crate::snapshot::ObjectSnapshot::public_placeholder(
                id, crate::ids::StableId::from(id), player, player, crate::zone::Zone::Hand);
            object.linked_face_mana_value = Some(mana_value);
            object
        };
        let predicate = EffectPredicate::PlayerActionObjectHasGreatestManaValue {
            player: crate::target::PlayerFilter::You,
            action: crate::effect::PriorEffectAction::Discarded,
        };
        for (yours, theirs, expected) in [(3, 5, false), (5, 5, true), (5, 3, true)] {
            let outcome = EffectOutcome::count(4)
                .with_action_objects(crate::effect::PriorEffectAction::Drawn, Some(alice), vec![memory(1, alice, 9)])
                .with_action_objects(crate::effect::PriorEffectAction::Drawn, Some(bob), vec![memory(2, bob, 9)])
                .with_action_objects(crate::effect::PriorEffectAction::Discarded, Some(alice), vec![memory(3, alice, yours)])
                .with_action_objects(crate::effect::PriorEffectAction::Discarded, Some(bob), vec![memory(4, bob, theirs)]);
            assert_eq!(predicate_matches_with_context(&predicate, &outcome, &game, &ctx), expected);
        }
        assert!(!predicate_matches_with_context(&predicate, &EffectOutcome::count(0), &game, &ctx));
    }

    #[test]
    fn participant_discard_extremum_executes_on_a_tie_but_not_a_strict_loss() {
        fn memory(id: u64, player: PlayerId, mana_value: i32) -> crate::effect::ObjectSnapshot {
            let object_id = crate::ids::ObjectId::from_raw(id);
            let mut snapshot = crate::snapshot::ObjectSnapshot::public_placeholder(
                object_id,
                crate::ids::StableId::from(object_id),
                player,
                player,
                crate::zone::Zone::Hand,
            );
            snapshot.name = format!("Discarded {id}");
            snapshot.linked_face_mana_value = Some(mana_value as u32);
            snapshot.card_types = vec![crate::types::CardType::Sorcery];
            snapshot
        }

        fn run_case(your_mana_value: i32, their_mana_value: i32) -> u32 {
            let mut game = setup_game();
            let alice = PlayerId::from_index(0);
            let bob = PlayerId::from_index(1);
            let source_card =
                crate::card::CardBuilder::new(crate::ids::CardId::new(), "Cage Brawler")
                    .card_types(vec![crate::types::CardType::Creature])
                    .build();
            let source =
                game.create_object_from_card(&source_card, alice, crate::zone::Zone::Battlefield);
            let mut ctx = ExecutionContext::new_default(source, alice);
            let condition = EffectId(7);
            let yours = memory(7001, alice, your_mana_value);
            let theirs = memory(7002, bob, their_mana_value);
            ctx.store_outcome(
                condition,
                EffectOutcome::count(2)
                    .with_affected_object_memory(vec![yours.clone(), theirs.clone()])
                    .with_player_affected_object_memory(vec![
                        (alice, vec![yours]),
                        (bob, vec![theirs]),
                    ]),
            );

            IfEffect::if_then(
                condition,
                EffectPredicate::PlayerAffectedObjectHasGreatestManaValue {
                    player: crate::target::PlayerFilter::You,
                },
                vec![Effect::put_counters_on_source(
                    crate::object::CounterType::PlusOnePlusOne,
                    2,
                )],
            )
            .execute(&mut game, &mut ctx)
            .expect("participant-result branch should resolve");

            game.counter_count(source, crate::object::CounterType::PlusOnePlusOne)
        }

        assert_eq!(run_case(5, 5), 2, "a tied maximum satisfies the branch");
        assert_eq!(
            run_case(5, 6),
            0,
            "another participant's strict maximum rejects the branch"
        );
    }

    #[test]
    fn test_if_skipped_condition_does_not_happen() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);
        let effect = IfEffect::if_then(
            EffectId(0),
            EffectPredicate::Happened,
            vec![Effect::gain_life(5)],
        );
        let outcome = effect
            .execute(&mut game, &mut ctx)
            .expect("a skipped antecedent did not happen");
        assert_eq!(game.player(alice).unwrap().life, 20);
        assert!(outcome.events.is_empty());
        assert!(ctx.get_outcome(EffectId(0)).is_none());
        let negative = IfEffect::if_then(
            EffectId(0),
            EffectPredicate::DidNotHappen,
            vec![Effect::gain_life(2)],
        );
        negative
            .execute(&mut game, &mut ctx)
            .expect("did-not-happen branch handles a skipped antecedent");
        assert_eq!(game.player(alice).unwrap().life, 22);
    }

    #[test]
    fn test_if_clone_box() {
        let effect = IfEffect::if_then(
            EffectId(0),
            EffectPredicate::Happened,
            vec![Effect::gain_life(1)],
        );
        let cloned = effect.clone_box();
        assert!(format!("{:?}", cloned).contains("IfEffect"));
    }

    #[test]
    fn if_effect_forwards_inner_target_spec_from_then_branch() {
        let effect = IfEffect::if_then(
            EffectId(0),
            EffectPredicate::Happened,
            vec![Effect::counter(ChooseSpec::target_spell())],
        );

        assert!(effect.get_target_spec().is_some());
        assert_eq!(effect.target_description(), "spell to counter");
    }

    #[test]
    fn if_effect_forwards_inner_target_spec_from_else_branch() {
        let effect = IfEffect::new(
            EffectId(0),
            EffectPredicate::Happened,
            vec![Effect::draw(1)],
            vec![Effect::counter(ChooseSpec::target_spell())],
        );

        assert!(effect.get_target_spec().is_some());
        assert_eq!(effect.target_description(), "spell to counter");
    }
}

#[cfg(test)]
mod replacement_original_if_adapter_contract_tests {
    use super::*;
    use crate::effect::{Effect, EffectId};
    #[test]
    fn auxiliary_player_counts_do_not_create_original_per_player_followups() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = crate::ids::PlayerId::from_index(0);
        let bob = crate::ids::PlayerId::from_index(1);
        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);
        ctx.store_outcome(
            EffectId(921),
            EffectOutcome::aggregate_replacement_outcomes(
                EffectOutcome::count(0),
                [EffectOutcome::count(1).with_player_counts(vec![(bob, 1)])],
            ),
        );
        IfEffect::if_then(
            EffectId(921),
            EffectPredicate::Happened,
            vec![Effect::lose_life_player(
                crate::effect::Value::Fixed(1),
                crate::target::PlayerFilter::IteratedPlayer,
            )],
        )
        .with_per_player_result(true)
        .execute(&mut game, &mut ctx)
        .unwrap();
        assert_eq!(game.player(alice).unwrap().life, 20);
        assert_eq!(game.player(bob).unwrap().life, 20);
    }
    #[test]
    fn auxiliary_chosen_number_does_not_repeat_original_value_followup() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = crate::ids::PlayerId::from_index(0);
        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);
        ctx.store_outcome(
            EffectId(922),
            EffectOutcome::aggregate_replacement_outcomes(
                EffectOutcome::count(0),
                [EffectOutcome::count(1).with_execution_fact(ExecutionFact::ChosenNumber(1))],
            ),
        );
        IfEffect::if_then(
            EffectId(922),
            EffectPredicate::Value(crate::effect::Comparison::Equal(1)),
            vec![Effect::gain_life(5)],
        )
        .execute(&mut game, &mut ctx)
        .unwrap();
        assert_eq!(game.player(alice).unwrap().life, 20);
    }
    #[test]
    fn auxiliary_search_event_does_not_satisfy_original_player_search_followup() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = crate::ids::PlayerId::from_index(0);
        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);
        let auxiliary =
            EffectOutcome::count(0).with_event(crate::events::RawEvent::new_with_provenance(
                crate::events::SearchLibraryEvent::new(alice, Some(alice)),
                crate::provenance::ProvNodeId::default(),
            ));
        ctx.store_outcome(
            EffectId(923),
            EffectOutcome::aggregate_replacement_outcomes(
                EffectOutcome::count(0).with_player_counts(vec![(alice, 0)]),
                [auxiliary],
            ),
        );
        IfEffect::if_then(
            EffectId(923),
            EffectPredicate::SearchedLibrary,
            vec![Effect::gain_life(5)],
        )
        .with_per_player_result(true)
        .execute(&mut game, &mut ctx)
        .unwrap();
        assert_eq!(
            ctx.get_outcome(EffectId(923)).unwrap().events.len(),
            1,
            "actual auxiliary search remains observable"
        );
        assert_eq!(game.player(alice).unwrap().life, 20);
    }
    #[test]
    fn result_name_relation_requires_one_common_name_and_retains_split_names() {
        use crate::{ObjectCharacteristic, PlayerId, Zone};
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let mut memory = |left: &str, right: Option<&str>| {
            let id = game.new_object_id();
            let mut snapshot = crate::snapshot::ObjectSnapshot::public_placeholder(
                id,
                id.into(),
                PlayerId(0),
                PlayerId(0),
                Zone::Hand,
            );
            snapshot.name = left.into();
            if let Some(right) = right {
                snapshot.linked_face_layout = crate::card::LinkedFaceLayout::Split;
                snapshot.other_face_name = Some(right.into());
            }
            Clone::clone(&snapshot)
        };
        let ab = memory("Alpha", Some("Beta"));
        let bc = memory("Beta", Some("Gamma"));
        let ca = memory("Gamma", Some("Alpha"));
        let beta = memory("Beta", None);
        let nameless = memory("", None);
        assert!(result_memories_share_characteristic(
            &[&ab, &bc, &beta],
            3,
            ObjectCharacteristic::Name
        ));
        assert!(!result_memories_share_characteristic(
            &[&ab, &bc, &ca],
            3,
            ObjectCharacteristic::Name
        ));
        assert!(!result_memories_share_characteristic(
            &[&nameless],
            1,
            ObjectCharacteristic::Name
        ));
    }
    #[test]
    fn affected_name_subset_uses_distinct_latest_objects_and_rejects_short_or_empty_sets() {
        use crate::ids::PlayerId;
        let game = crate::tests::test_helpers::setup_two_player_game();
        let ctx = ExecutionContext::new_default(crate::ids::ObjectId::from_raw(500), PlayerId(0));
        let memory = |id: u64, name: &str| {
            let object = crate::ids::ObjectId::from_raw(id);
            let mut snapshot = crate::snapshot::ObjectSnapshot::public_placeholder(
                object, object.into(), PlayerId(0), PlayerId(0), crate::zone::Zone::Library,
            );
            snapshot.name = name.into();
            snapshot
        };
        let pair = vec![memory(1, "Same"), memory(2, "Same"), memory(3, "Other"), memory(4, "Different")];
        let predicate = EffectPredicate::AffectedObjectsShare {
            required_count: 2, characteristic: crate::ObjectCharacteristic::Name,
        };
        for (objects, expected) in [
            (pair.clone(), true), (pair[..2].to_vec(), true),
            (vec![pair[0].clone()], false), (Vec::new(), false),
            (vec![pair[0].clone(), pair[0].clone()], false),
            (vec![pair[1].clone(), pair[2].clone()], false),
            (vec![memory(5, ""), memory(6, "")], false),
        ] {
            let result = EffectOutcome::count(objects.len() as i32).with_affected_object_memory(objects);
            assert_eq!(predicate_matches_with_context(&predicate, &result, &game, &ctx), expected);
        }
    }

}

#[cfg(test)]
mod tap_result_receipt_regression {
    use super::*;
    #[test]
    fn attempted_selection_does_not_count_as_completed_tap() {
        let game = GameState::new(vec!["A".into(), "B".into()], 20);
        let player = crate::ids::PlayerId::from_index(0);
        let source = crate::ids::ObjectId::from_raw(987);
        let mut snapshot = crate::snapshot::ObjectSnapshot::public_placeholder(
            source, crate::ids::StableId::from(source), player, player, crate::zone::Zone::Battlefield);
        snapshot.card_types = vec![crate::types::CardType::Creature];
        let ctx = ExecutionContext::new_default(source, player);
        let predicate = EffectPredicate::PriorEffectResult(crate::effect::PriorEffectResultSurface::new(
            crate::effect::PriorEffectAction::Tapped, crate::target::ObjectFilter::source(),
            crate::effect::PriorEffectResultActor::Passive, crate::effect::PriorEffectResultQuantifier::One));
        let attempted = EffectOutcome::count(0).with_action_objects(
            crate::effect::PriorEffectAction::Tapped, Some(player), vec![snapshot.clone()]);
        assert!(!predicate_matches_with_context(&predicate, &attempted, &game, &ctx));
        let mut event = crate::events::other::PermanentTappedEvent::new(source);
        event.snapshot = Some(snapshot.clone()); event.before_snapshot = Some(snapshot); event.actor = Some(player);
        let completed = attempted.with_event(crate::triggers::TriggerEvent::new_with_provenance(event, Default::default()));
        assert!(predicate_matches_with_context(&predicate, &completed, &game, &ctx));
    }
}

#[cfg(test)]
mod original_result_object_predicates {
    use super::*;
    #[test]
    fn accepted_payment_and_added_tokens_cannot_replace_original_creation_evidence() {
        let game=crate::tests::test_helpers::setup_two_player_game();
        let ctx=ExecutionContext::new_default(crate::ids::ObjectId::from_raw(800),crate::ids::PlayerId(0));
        let mut filter=crate::target::ObjectFilter::default();filter.token=true;
        let positive=EffectPredicate::ResultObjectsMatch{filter:filter.clone(),negated:false};
        let negative=EffectPredicate::ResultObjectsMatch{filter,negated:true};
        let id=crate::ids::ObjectId::from_raw(801);
        let mut token=crate::snapshot::ObjectSnapshot::public_placeholder(id,id.into(),crate::ids::PlayerId(0),crate::ids::PlayerId(0),crate::Zone::Battlefield);
        token.kind=crate::object::ObjectKind::Token;token.is_token=true;
        let packet=|objects:Vec<crate::snapshot::ObjectSnapshot>| {
            EffectOutcome::count(0).with_execution_fact(ExecutionFact::Accepted)
                .with_result_objects(objects.iter().map(|object|object.object_id).collect())
                .with_execution_fact(ExecutionFact::ResultObjectMemory(objects))
        };
        let absent=EffectOutcome::count(1).with_execution_fact(ExecutionFact::Accepted);
        assert!(!predicate_matches_with_context(&positive,&absent,&game,&ctx));
        assert!(!predicate_matches_with_context(&negative,&absent,&game,&ctx));
        let empty=packet(Vec::new());let created=packet(vec![token]);
        for (original,added,expected) in [(empty.clone(),created.clone(),false),(created.clone(),empty.clone(),true)] {
            let outcome=EffectOutcome::aggregate_replacement_outcomes(original,[added]);
            assert_eq!(predicate_matches_with_context(&positive,&outcome,&game,&ctx),expected);
            assert_eq!(predicate_matches_with_context(&negative,&outcome,&game,&ctx),!expected);
        }
        let incomplete=EffectOutcome::count(1).with_result_objects(vec![id]);
        assert!(!predicate_matches_with_context(&negative,&incomplete,&game,&ctx));
        assert!(predicate_matches_with_context(&negative,&empty,&game,&ctx));
        assert!(predicate_matches_with_context(&positive,&created,&game,&ctx));
    }
}
