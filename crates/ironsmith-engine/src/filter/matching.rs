//! Shared predicate interpreter for live objects and historical snapshots.
use super::*;

pub(super) fn matches_subject(
    filter: &ObjectFilter,
    subject: ObjectSubject<'_>,
    ctx: &FilterContext,
    game: &GameState,
    allow_calculated_pt: bool,
    view: Option<&crate::derived_view::DerivedGameView<'_>>,
) -> bool {
    // Entry reference authority is source-owned, never an anonymous tag table
    // inherited while another static ability changes the source binding.
    let entry_context = if filter.tagged_constraints.iter().any(|constraint|
        constraint.tag.as_str().starts_with("__entry_reference_exiled")) {
        let mut bound=ctx.clone();
        for constraint in &filter.tagged_constraints {
            let reference=constraint.tag.as_str();
            let receipt=if reference=="__entry_reference_exiled__" {Some("__entry_action_exiled__".to_string())}
                else {reference.strip_prefix("__entry_reference_exiled_by__:")
                    .map(|label|format!("__entry_action_exiled_by__:{label}"))};
            if let Some(receipt)=receipt {
                let snapshots=ctx.source.map(|source|super::entry_exiled_reference_snapshots(
                    game,source,ctx.source_snapshot.as_ref(),&receipt)).unwrap_or_default();
                bound.tagged_objects.insert(constraint.tag.clone(),snapshots);
            }
        }
        Some(bound)
    } else {None};
    let ctx=entry_context.as_ref().unwrap_or(ctx);
    if filter.named_tap_payment.as_deref().is_some_and(|name| !super::admits_named_tap_payment(game, subject.object_id(), name)) { return false; }
    if !object_group_filter_matches(filter,subject.object_id(),ctx,game){return false}
    if let Some(relation)=&filter.linked_from_source {
        if ctx.source.and_then(|source|game.linked_permanent_for_grant(source,relation)) != Some(subject.object_id()) { return false; }
    }
    if !filter.excluded_rules.is_empty()
        && (game.object(subject.object_id()).is_none()
            || filter.excluded_rules.iter().any(|rule|
                game.effect_store.cant_effects.object_has_rule(subject.object_id(), rule)))
    {
        return false;
    }
    if filter.excluded_custom_statuses.iter().any(|name| match subject {
        ObjectSubject::Live(object) => game.has_custom_status(object.id, name),
        ObjectSubject::Snapshot(snapshot) => snapshot.custom_statuses.contains(name),
    }) { return false; }
    if !filter.custom_statuses.iter().all(|name| match subject {
        ObjectSubject::Live(object) => game.has_custom_status(object.id, name),
        ObjectSubject::Snapshot(snapshot) => snapshot.custom_statuses.contains(name),
    }) { return false; }
    if filter.text_added_from_source || filter.text_added_from_stable.is_some() {
        let origin=filter.text_added_from_stable.or_else(||ctx.source_snapshot.as_ref().map(|source|source.stable_id))
            .or_else(||ctx.source.and_then(|id|game.object(id).map(|source|source.stable_id)));
        let Some(origin)=origin else{return false;};
        let matches=match subject {
            ObjectSubject::Live(object)=>object.splice_cast_state.as_ref().is_some_and(|state|state.text_sources.contains(&origin)),
            ObjectSubject::Snapshot(snapshot)=>snapshot.text_addition_sources.contains(&origin),
        };
        if !matches{return false;}
    }
    if filter.renowned && !game.is_renowned(subject.object_id()) {
        return false;
    }
    // Numeric comparisons can already bind an outer candidate. Preserve that
    // lexical binding; otherwise relative owner/controller predicates refer
    // to the object being matched, for live objects and snapshots alike.
    let candidate_context = if ctx.filter_candidate_players.is_none()
        && [&filter.owner, &filter.controller].into_iter().any(|player| matches!(player,
            Some(PlayerFilter::OwnerOf(ObjectRef::FilterCandidate)
                | PlayerFilter::ControllerOf(ObjectRef::FilterCandidate))))
    {
        let mut bound = ctx.clone();
        bound.filter_candidate_players = Some((subject.controller(game).unwrap_or(subject.owner()), subject.owner()));
        Some(bound)
    } else { None };
    let ctx = candidate_context.as_ref().unwrap_or(ctx);
    if filter.match_captured_public_destination {
        let mut saw_capture = false;
        for constraint in filter.tagged_constraints.iter().filter(|constraint|
            matches!(constraint.relation, TaggedOpbjectRelation::IsTaggedObject | TaggedOpbjectRelation::SameObjectId))
        {
            saw_capture = true;
            let Some(captured) = ctx.tagged_objects.get(&constraint.tag) else {
                game.record_token_resource_failure(&crate::effects::ExecutionError::IncompleteEvidence(
                    "public destination reference has no exact producer collection".into(),
                ));
                return false;
            };
            if !captured.iter().any(|snapshot| snapshot.object_id == subject.object_id()
                && snapshot.stable_id == subject.stable_id()
                && snapshot.zone.is_public()
                && subject.zone() == snapshot.zone)
            {
                return false;
            }
        }
        if !saw_capture {
            game.record_token_resource_failure(&crate::effects::ExecutionError::IncompleteEvidence(
                "public destination reference has no captured object identity".into(),
            ));
            return false;
        }
    }
    // Specific object check
    if let Some(id) = filter.specific
        && subject.object_id() != id
    {
        return false;
    }
    if filter.excluded_specific == Some(subject.object_id()) {
        return false;
    }

    if filter.source
        && ctx
            .source
            .is_none_or(|source_id| subject.object_id() != source_id)
    {
        return false;
    }

    if filter.put_onto_battlefield_with_source
        && ctx.source.is_none_or(|source_id| {
            !game.was_put_onto_battlefield_with_source(source_id, subject.object_id())
        })
    {
        return false;
    }

    if filter.assimilated_with_source
        && ctx.source.is_none_or(|source_id| {
            !game.was_assimilated_with_source(source_id, subject.object_id())
        })
    {
        return false;
    }

    if filter.created_with_source {
        let source_stable_id = ctx
            .source
            .and_then(|source_id| game.object(source_id).map(|source| source.stable_id))
            .or_else(|| ctx.source_snapshot.as_ref().map(|source| source.stable_id));
        if source_stable_id.is_none_or(|source_stable_id| {
            !game.was_token_created_with_source(source_stable_id, subject.stable_id())
        }) {
            return false;
        }
        let source_incarnation = ctx
            .source
            .or_else(|| ctx.source_snapshot.as_ref().map(|source| source.object_id));
        if source_incarnation.is_some_and(|source| {
            !game.token_created_by_source_incarnation(source, subject.stable_id())
        }) {
            return false;
        }
    }

    if let Some(constraint) = &filter.counters_put_on_this_turn
        && counters_put_on_exact_object_this_turn(game, subject.object_id(), constraint, ctx)
            < constraint.minimum
    {
        return false;
    }

    // Lasting per-source counter history ("a land that a mire counter was put
    // onto with this artifact but that a mire counter has not been removed
    // from with this artifact"): "this artifact" is the current source
    // instance, live or last known.
    if let Some(constraint) = &filter.counter_source_history {
        let source_stable_id = ctx
            .source
            .and_then(|source_id| game.object(source_id).map(|source| source.stable_id))
            .or_else(|| ctx.source_snapshot.as_ref().map(|source| source.stable_id));
        let Some(source_stable_id) = source_stable_id else {
            return false;
        };
        let object = subject.object_id();
        if constraint.put_by_source
            && !game.source_put_counter_on_object(source_stable_id, object, constraint.counter_type)
        {
            return false;
        }
        if constraint.not_removed_by_source
            && game.source_removed_counter_from_object(
                source_stable_id,
                object,
                constraint.counter_type,
            )
        {
            return false;
        }
    }

    if let Some(targetability) = &filter.could_be_targeted_by
        && !object_could_be_targeted_by(subject.object_id(), targetability, ctx, game)
    {
        return false;
    }

    if let Some(source_filter) = &filter.not_targeted_by_ability_from {
        let subject_id = subject.object_id();
        let targeted = game.stack.iter().any(|entry| {
            entry.is_ability
                && entry.targets.iter().any(|target| {
                    matches!(target, crate::game_state::Target::Object(id) if *id == subject_id)
                })
                && game
                    .object(entry.object_id)
                    .is_some_and(|source| source_filter.matches(source, ctx, game))
        });
        if targeted {
            return false;
        }
    }

    if let Some(would) = &filter.would_act_on
        && !crate::resolution_forecast::stack_object_would_act_on(
            game,
            subject.object_id(),
            would,
            ctx,
        )
    {
        return false;
    }

    if !filter.any_of.is_empty()
        && !filter
            .any_of
            .iter()
            .any(|filter| subject.matches_nested(filter, ctx, game, allow_calculated_pt, view))
    {
        return false;
    }

    if filter.entered_since_your_last_turn_ended && !game.is_summoning_sick(subject.object_id()) {
        return false;
    }
    // CR 302.6: the summoning-sickness flag records that the permanent's
    // controller hasn't controlled it continuously since their most recent
    // turn began.
    if let Some(required) = filter.controlled_continuously_since_turn_began
        && game.is_summoning_sick(subject.object_id()) == required
    {
        return false;
    }

    if filter.didnt_enter_battlefield_this_turn
        && game
            .turn_store
            .turn_history
            .object_entered_battlefield_controller_this_turn(subject.stable_id())
            .is_some()
    {
        return false;
    }

    // CR 708.8: turning a permanent face up doesn't change its identity, so
    // the turn's history names the same object.
    if filter.turned_face_up_this_turn
        && !game
            .turn_store
            .turn_history
            .object_turned_face_up_this_turn(subject.stable_id(), subject.object_id())
    {
        return false;
    }

    if subject.is_live()
        && (filter.entered_battlefield_this_turn || filter.entered_battlefield_controller.is_some())
    {
        if subject.zone() != Zone::Battlefield {
            return false;
        }
        let Some(entry_controller) = game
            .turn_store
            .turn_history
            .object_entered_battlefield_controller_this_turn(subject.stable_id())
        else {
            return false;
        };
        if let Some(filter) = &filter.entered_battlefield_controller
            && !filter.matches_player(entry_controller, ctx)
        {
            return false;
        }
    }

    // A past-tense predicate may intentionally bind a retained graveyard
    // snapshot after the card was returned. Its exact old incarnation still
    // needs origin/turn evidence; being a snapshot cannot satisfy it by itself.
    if filter.entered_graveyard_from_battlefield_this_turn
        && (subject.zone() != Zone::Graveyard
            || !game
                .turn_store
                .turn_history
                .graveyard_incarnation_entered_this_turn(
                    subject.object_id(),
                    Some(Zone::Battlefield),
                ))
    {
        return false;
    }

    // "that wasn't put there this combat" (Storrev, Devkarin Lich).
    if subject.is_live()
        && filter.not_put_into_graveyard_this_combat
        && subject.zone() == Zone::Graveyard
        && game
            .turn_store
            .turn_history
            .graveyard_incarnation_entered_this_combat(subject.object_id())
    {
        return false;
    }

    if subject.is_live()
        && filter.entered_graveyard_not_from_battlefield_this_turn
        && (subject.zone() != Zone::Graveyard
            || !game
                .turn_store
                .turn_history
                .graveyard_incarnation_entered_this_turn(subject.object_id(), None)
            || game
                .turn_store
                .turn_history
                .graveyard_incarnation_entered_this_turn(
                    subject.object_id(),
                    Some(Zone::Battlefield),
                ))
    {
        return false;
    }

    if filter.milled_into_graveyard_this_turn
        && (subject.zone() != Zone::Graveyard
            || !game.turn_store.turn_history.graveyard_incarnation_was_milled_this_turn(subject.object_id()))
    {
        return false;
    }

    if filter.entered_graveyard_from_library_this_turn {
        let history = &game.turn_store.turn_history;
        let entered = if subject.is_live() {
            history.graveyard_incarnation_entered_this_turn(
                subject.object_id(),
                Some(Zone::Library),
            )
        } else {
            history.object_was_put_into_graveyard_from_zone_this_turn(
                subject.stable_id(),
                Zone::Library,
            )
        };
        if subject.zone() != Zone::Graveyard || !entered {
            return false;
        }
    }

    if filter.entered_graveyard_this_turn
        && (subject.zone() != Zone::Graveyard
            || !game
                .turn_store
                .turn_history
                .graveyard_incarnation_entered_this_turn(subject.object_id(), None))
    {
        return false;
    }

    if subject.is_live()
        && filter.surveilled_this_turn
        && !game
            .turn_store
            .turn_history
            .incarnation_was_surveilled_this_turn(subject.object_id())
    {
        return false;
    }

    if filter.fought_this_turn
        && !game
            .turn_store
            .turn_history
            .object_fought_this_turn(subject.object_id(), subject.stable_id())
    {
        return false;
    }

    if let Some(player_filter) = &filter.discarded_or_cycled_this_turn_by
        && subject.is_live()
    {
        let matches_player = game.players.iter().any(|player| {
            // This is a historical relationship. Conceding does not
            // undo damage already dealt to an opponent this turn.
            let matches_recipient = match player_filter {
                PlayerFilter::Opponent => ctx.you.is_some_and(|you| {
                    game.historical_opponents(you, ctx.source).any(|id| id == player.id)
                }),
                _ => player_filter.matches_player(player.id, ctx),
            };
            matches_recipient && game
                    .turn_store
                    .turn_history
                    .object_was_discarded_or_cycled_by_this_turn(
                        subject.object_id(),
                        game,
                        player.id,
                    )
        });
        if !matches_player {
            return false;
        }
    }

    // Damage history is indexed by exact object incarnation. A captured
    // combat snapshot must satisfy this condition just like a live object.
    if filter.was_dealt_damage_this_turn
        && !game.creature_was_damaged_this_turn(subject.object_id())
    {
        return false;
    }

    if subject.is_live()
        && filter.dealt_damage_this_turn
        && !game.source_dealt_damage_this_turn(subject.object_id())
    {
        return false;
    }

    if let Some(damager) = &filter.dealt_damage_by_source_this_turn {
        let Some(source) = ctx.source else {
            return false;
        };
        let damage_source = match damager {
            ironsmith_core::DamagedBySource::ThisCreature => Some(source),
            ironsmith_core::DamagedBySource::EquippedCreature
            | ironsmith_core::DamagedBySource::EnchantedCreature => game
                .object(source)
                .and_then(|obj| obj.attached_to.as_ref())
                .and_then(|target| match target {
                    crate::object::AttachmentTarget::Object(id) => Some(*id),
                    _ => None,
                }),
        };
        let Some(damage_source) = damage_source else {
            return false;
        };
        if !game
            .turn_store
            .turn_history
            .creature_was_damaged_by_source_identity_this_turn(
                subject.object_id(),
                Some(subject.stable_id()),
                damage_source,
                game.object(damage_source)
                    .map(|obj| obj.stable_id)
                    .or_else(|| {
                        (subject.is_snapshot() && damage_source == source)
                            .then(|| {
                                ctx.source_snapshot
                                    .as_ref()
                                    .map(|snapshot| snapshot.stable_id)
                            })
                            .flatten()
                    }),
            )
        {
            return false;
        }
    }

    if subject.is_live() && filter.was_dealt_damage_by_source_this_game {
        let Some(source) = ctx.source else {
            return false;
        };
        if !game.source_dealt_damage_to_object_this_game(source, subject.object_id()) {
            return false;
        }
    }

    if let Some(player_filter) = &filter.dealt_damage_to_player_this_turn
        && subject.is_live()
    {
        let dealt_damage_to_matching_player = game.players.iter().any(|player| {
            // This is a historical relationship. Conceding does not
            // undo damage already dealt to an opponent this turn.
            let matches_recipient = match player_filter {
                PlayerFilter::Opponent => ctx.you.is_some_and(|you| {
                    game.historical_opponents(you, ctx.source).any(|id| id == player.id)
                }),
                _ => player_filter.matches_player(player.id, ctx),
            };
            matches_recipient && game
                    .turn_store
                    .turn_history
                    .source_dealt_damage_to_player_this_turn_matching(
                        subject.object_id(),
                        Some(subject.stable_id()),
                        player.id,
                        filter.dealt_damage_to_player_this_turn_combat_only,
                    )
        });
        if !dealt_damage_to_matching_player {
            return false;
        }
    }

    if subject.is_live()
        && filter.drawn_this_turn
        && !game
            .turn_store
            .turn_history
            .object_was_drawn_this_turn(subject.object_id())
    {
        return false;
    }

    if let Some(player_filter) = &filter.last_drawn_this_turn {
        if !subject.is_live() || !game.players.iter().any(|player|
            player.is_in_game() && player_filter.matches_player(player.id, ctx)
                && game.turn_store.turn_history.last_card_drawn_by_player(player.id) == Some(subject.object_id()))
        {
            return false;
        }
    }

    let Some(stack_entry) = subject.stack_context(filter, ctx, game) else {
        return false;
    };

    let calculated_chars = subject.calculated_chars(filter, game, allow_calculated_pt, view);
    let calculated_chars_ref = calculated_chars.as_deref();
    let object_card_types = subject.card_types(calculated_chars_ref);
    let object_subtypes = subject.subtypes(calculated_chars_ref);
    let object_supertypes = subject.supertypes(calculated_chars_ref);
    let object_colors = subject.colors(calculated_chars_ref);

    // CR 700.9: a permanent is modified if it has one or more counters on it,
    // is equipped, or is enchanted by an Aura controlled by its controller.
    // Phased-out attachments don't exist (CR 702.26b). A last-known subject
    // uses its recorded counters and the attachments it had.
    if filter.modified {
        if subject.zone() != Zone::Battlefield {
            return false;
        }

        let has_counters = subject.counters().values().any(|count| *count > 0);
        let subject_controller = subject.controller(game);
        let visible_attachment = |attachment_id: &ObjectId| {
            game.object(*attachment_id).filter(|attachment| {
                attachment.zone == Zone::Battlefield && !game.is_phased_out(*attachment_id)
            })
        };
        let has_equipment = subject.attachments().iter().any(|attachment_id| {
            visible_attachment(attachment_id).is_some_and(|attachment| {
                filter_object_has_subtype_with_view(
                    attachment,
                    Subtype::Equipment,
                    allow_calculated_pt,
                    view,
                    game,
                )
            })
        });
        let has_controlled_aura = subject_controller.is_some_and(|controller| {
            subject.attachments().iter().any(|attachment_id| {
                visible_attachment(attachment_id).is_some_and(|attachment| {
                    game.current_controller(*attachment_id)
                        .is_some_and(|aura_controller| aura_controller == controller)
                        && filter_object_has_subtype_with_view(
                            attachment,
                            Subtype::Aura,
                            allow_calculated_pt,
                            view,
                            game,
                        )
                })
            })
        });
        if !(has_counters || has_equipment || has_controlled_aura) {
            return false;
        }
    }

    if filter.suspected
        && (subject.zone() != Zone::Battlefield || !subject.suspected(game))
    {
        return false;
    }
    if filter.transformed
        && (subject.zone() != Zone::Battlefield
            || !game.is_transformed_permanent(subject.object_id()))
    {
        return false;
    }
    if filter.goaded && (subject.zone() != Zone::Battlefield || !subject.goaded(game)) {
        return false;
    }
    if filter.prepared
        && !match subject.zone() {
            Zone::Battlefield => game.is_prepared(subject.object_id()),
            Zone::Stack => game.was_cast_as_prepared_spell(subject.object_id()),
            _ => false,
        }
    {
        return false;
    }

    if filter.ring_bearer && (subject.zone() != Zone::Battlefield || !subject.ring_bearer(game)) {
        return false;
    }

    // CR 702.158b: sector designations exist only on the battlefield.
    if let Some(predicate) = filter.sector {
        use ironsmith_core::filter_model::{SectorName, SectorPredicate};
        let current = if subject.zone() == Zone::Battlefield {
            game.sector_designation(subject.object_id())
                .map(|sector| match sector {
                    crate::marker::SectorDesignation::Alpha => SectorName::Alpha,
                    crate::marker::SectorDesignation::Beta => SectorName::Beta,
                    crate::marker::SectorDesignation::Gamma => SectorName::Gamma,
                })
        } else {
            None
        };
        let matched = match predicate {
            SectorPredicate::In(sector) => current == Some(sector),
            SectorPredicate::NotIn(sector) => current != Some(sector),
            SectorPredicate::ChosenBySource => ctx
                .source
                .and_then(|source| game.chosen_named_option(source))
                .and_then(SectorName::from_word)
                .is_some_and(|chosen| current == Some(chosen)),
        };
        if !matched {
            return false;
        }
    }

    // Controller check
    if let Some(controller_filter) = &filter.controller
        && !subject.controller(game).is_some_and(|controller| {
            player_filter_matches_game(controller_filter, controller, game, ctx)
        })
    {
        return false;
    }

    let mut resolved_cast_player = None;

    // Caster check
    if let Some(caster_filter) = &filter.cast_by {
        let cast_player = ctx.caster.or_else(|| {
            if subject.zone() == Zone::Stack {
                subject.cast_player(game, stack_entry)
            } else if filter.cast_this_turn {
                // "target creature you cast this turn" (Cycle of Life): a
                // resolved permanent keeps its cast record for this turn.
                game.turn_store
                    .turn_history
                    .spell_caster_this_turn(subject.object_id())
                    .or_else(|| {
                        crate::turn_history::spell_resolved_into(game, subject.object_id())
                            .and_then(|spell| {
                                game.turn_store.turn_history.spell_caster_this_turn(spell)
                            })
                    })
            } else {
                None
            }
        });
        let Some(cast_player) = cast_player else {
            return false;
        };
        // Active includes both teammates on a shared turn, including in
        // exclusions such as "except during its controller's turn".
        if !player_filter_matches_game(caster_filter, cast_player, game, ctx) {
            return false;
        }
        resolved_cast_player = subject.is_live().then_some(cast_player);
    }

    // "permanents that were cast this turn" (Emrakul, the World Anew): a
    // resolved permanent is a new object (CR 400.7), so its cast record is
    // the one of the spell that resolved into it this turn.
    if filter.cast_this_turn
        && !subject.has_recorded_cast_order()
        && game
            .turn_store
            .turn_history
            .spell_cast_order(subject.object_id())
            .is_none()
        && !(subject.zone() == Zone::Battlefield
            && crate::turn_history::spell_resolved_into(game, subject.object_id()).is_some_and(
                |spell| game.turn_store.turn_history.spell_cast_order(spell).is_some(),
            ))
    {
        return false;
    }

    if let Some(source_filter) = &filter.mana_from_source_spent_to_cast
        && !subject.mana_sources_spent_to_cast().is_some_and(|sources| {
            mana_from_matching_source_was_spent_to_cast(source_filter, sources, ctx, game)
        })
    {
        return false;
    }

    // "share a color with the spell most recently cast this turn" (Mana
    // Maze): the turn's latest completed cast; none yet means no match.
    if filter.shares_color_with_last_spell_cast_this_turn
        && !game
            .turn_store
            .turn_history
            .spell_cast_snapshot_history()
            .last()
            .is_some_and(|last| !last.colors.intersection(object_colors).is_empty())
    {
        return false;
    }

    if filter.first_spell_cast_each_turn
        && !first_matching_spell_cast_each_turn_matches(
            filter,
            subject.object_id(),
            ctx,
            game,
            resolved_cast_player,
        )
    {
        return false;
    }
    if let Some(minimum) = filter.spell_cast_minimum_each_turn
        && !matching_spell_cast_ordinal_each_turn_matches(
            filter,
            minimum,
            true,
            subject.object_id(),
            ctx,
            game,
            resolved_cast_player,
        )
    {
        return false;
    }
    if let Some(ordinal) = filter.spell_cast_ordinal_each_turn
        && !matching_spell_cast_ordinal_each_turn_matches(
            filter,
            ordinal,
            false,
            subject.object_id(),
            ctx,
            game,
            resolved_cast_player,
        )
    {
        return false;
    }

    // Owner check
    if let Some(owner_filter) = &filter.owner
        && !player_filter_matches_game(owner_filter, subject.owner(), game, ctx)
    {
        return false;
    }

    let matches_subtype = |subtype| {
        if subtype == Subtype::Adventure && subject.zone() == Zone::Stack {
            // Older catalogs encode "creature spell that has an Adventure"
            // with a permanent type and the Adventure selector together.
            let linked = filter.has_adventure || (!filter.type_or_subtype_union
                && !filter.card_types.is_empty()
                && filter.card_types.iter().all(|ty| ty.is_permanent_type()));
            let inset = object_subtypes.contains(&Subtype::Adventure);
            if !linked {
                return inset;
            }
            if inset {
                return false;
            }
        }
        subject.matches_subtype(calculated_chars_ref, subtype, game)
    };
    if filter.type_or_subtype_union {
        let type_match = !filter.card_types.is_empty()
            && filter
                .card_types
                .iter()
                .any(|t| object_card_types.contains(t));
        let subtype_match = !filter.subtypes.is_empty()
            && filter
                .subtypes
                .iter()
                .any(|t| matches_subtype(*t));
        if (!filter.card_types.is_empty() || !filter.subtypes.is_empty())
            && !(type_match || subtype_match)
        {
            return false;
        }
    } else if !filter.card_types.is_empty()
        // CR 110.4c: anything on the battlefield is a permanent, even when an
        // effect removed all of its card types; the "permanent" noun's type
        // list describes permanent cards elsewhere.
        && !(subject.zone() == crate::zone::Zone::Battlefield
            && is_permanent_card_type_set(&filter.card_types))
        && !filter
            .card_types
            .iter()
            .any(|t| object_card_types.contains(t))
    {
        return false;
    }

    // Card types (must have all if specified)
    if !filter.all_card_types.is_empty()
        && !filter
            .all_card_types
            .iter()
            .all(|t| object_card_types.contains(t))
    {
        return false;
    }

    // Excluded card types (must have none of these)
    if filter
        .excluded_card_types
        .iter()
        .any(|t| object_card_types.contains(t))
    {
        return false;
    }

    // Subtypes (must have at least one if specified)
    if !filter.type_or_subtype_union
        && !filter.subtypes.is_empty()
        && !filter
            .subtypes
            .iter()
            .any(|t| matches_subtype(*t))
    {
        return false;
    }
    // Compound subtype phrases such as "Eldrazi Spawn" require every
    // authored subtype, unlike the inclusive-any `subtypes` collection.
    if !filter.all_subtypes.is_empty()
        && !filter
            .all_subtypes
            .iter()
            .all(|t| matches_subtype(*t))
    {
        return false;
    }

    // Excluded subtypes (must have none of these)
    if filter
        .excluded_subtypes
        .iter()
        .any(|t| matches_subtype(*t))
    {
        return false;
    }
    if filter.chosen_creature_type {
        let Some(source) = ctx.source else {
            return false;
        };
        if filter.has_chosen_type_this_way_surface() {
            let Some(chosen_types) = game.chosen_subtypes(source) else {
                return false;
            };
            if !chosen_types
                .iter()
                .any(|chosen_type| object_subtypes.contains(chosen_type))
            {
                return false;
            }
        } else if let Some(chosen_type) = ctx.iterated_player
            .and_then(|player| game.participant_subtype(source, player))
            .or_else(|| game.chosen_subtype(source)).or_else(|| {
            // A delayed ability follows its source card by stable identity
            // after the source left (Long List of the Ents sacrificed after
            // its last chapter); the type chosen as it was created is the one
            // captured on the scheduling snapshot (CR 603.7c).
            ctx.source_snapshot
                .as_ref()
                .filter(|snapshot| {
                    snapshot.object_id == source
                        || game
                            .object(source)
                            .is_some_and(|object| object.stable_id == snapshot.stable_id)
                })
                .and_then(|snapshot| snapshot.chosen_subtype)
        }) {
            if !object_subtypes.contains(&chosen_type) {
                return false;
            }
        } else if let Some(chosen_type) = game.chosen_card_type(source).or_else(|| {
            ctx.source_snapshot.as_ref().filter(|snapshot| snapshot.object_id == source)
                .and_then(|snapshot| snapshot.chosen_card_type)
        }) {
            if !object_card_types.contains(&chosen_type) {
                return false;
            }
        } else {
            return false;
        }
    }
    if filter.chosen_land_type {
        let Some(chosen_type) = ctx.source.and_then(|source| game.chosen_land_type(source)) else {
            return false;
        };
        if !subject.matches_subtype(calculated_chars_ref, chosen_type, game) {
            return false;
        }
    }
    if filter.has_basic_land_type
        && !object_subtypes
            .iter()
            .any(|subtype| subtype.is_basic_land_type())
    {
        return false;
    }
    if filter.has_nonbasic_land_type
        && !object_subtypes
            .iter()
            .any(|subtype| game.admitted_subtype(*subtype).is_land_subtype() && !subtype.is_basic_land_type())
    {
        return false;
    }
    if filter.chosen_card_type {
        let Some(chosen_type) = ctx.source.and_then(|source| game.chosen_card_type(source).or_else(|| {
            ctx.source_snapshot.as_ref().filter(|snapshot| snapshot.object_id == source)
                .and_then(|snapshot| snapshot.chosen_card_type)
        })) else {
            return false;
        };
        if !object_card_types.contains(&chosen_type) {
            return false;
        }
    }
    if filter.excluded_chosen_creature_type {
        let Some(source) = ctx.source else {
            return false;
        };
        if let Some(chosen_type) = game.chosen_subtype(source) {
            if object_subtypes.contains(&chosen_type) {
                return false;
            }
        } else if let Some(chosen_type) = game.chosen_card_type(source) {
            if object_card_types.contains(&chosen_type) {
                return false;
            }
        } else {
            return false;
        }
    }
    if filter.excluded_any_chosen_creature_type {
        let Some(source) = ctx.source else {
            return false;
        };
        let Some(chosen_types) = game.chosen_subtypes(source) else {
            return false;
        };
        if chosen_types
            .iter()
            .any(|chosen_type| object_subtypes.contains(chosen_type))
        {
            return false;
        }
    }

    // Supertypes (must have at least one if specified)
    if !filter.supertypes.is_empty()
        && !filter
            .supertypes
            .iter()
            .any(|t| object_supertypes.contains(t))
    {
        return false;
    }

    // Excluded supertypes (must have none of these)
    if filter
        .excluded_supertypes
        .iter()
        .any(|t| object_supertypes.contains(t))
    {
        return false;
    }

    if let Some(comparison) = &filter.creature_type_count {
        let count = object_subtypes
            .iter()
            .enumerate()
            .filter(|(index, subtype)| {
                game.admitted_subtype(**subtype).is_creature_type() && !object_subtypes[..*index].contains(subtype)
            })
            .count() as i32;
        if !comparison.satisfies_with_context(count, game, ctx, stack_entry) {
            return false;
        }
    }

    if let Some(comparison) = &filter.card_type_count {
        let count = object_card_types
            .iter()
            .enumerate()
            .filter(|(index, card_type)| !object_card_types[..*index].contains(card_type))
            .count() as i32;
        if !comparison.satisfies_with_context(count, game, ctx, stack_entry) {
            return false;
        }
    }

    // Color check
    if let Some(required_colors) = filter.required_colors
        && !object_colors.contains_all(required_colors)
    {
        return false;
    }
    if let Some(required_colors) = &filter.colors
        && required_colors.intersection(object_colors).is_empty()
    {
        return false;
    }
    if filter.chosen_color {
        // "of the chosen color" / "at least one of the chosen colors": a
        // multi-color choice (Tablet of the Guilds) matches any chosen color.
        let Some(chosen_colors) = ctx.source.and_then(|source| game.chosen_colors(source)) else {
            return false;
        };
        if object_colors.intersection(chosen_colors).is_empty() {
            return false;
        }
    }
    if let Some(card_name) = &filter.colors_chosen_while_drafting_named {
        let Some(player) = ctx.you else {
            return false;
        };
        let drafted = game.draft_chosen_colors(player, card_name);
        if drafted.intersection(object_colors).is_empty() {
            return false;
        }
    }
    if let Some(card_name) = &filter.creature_types_noted_while_drafting_named {
        let Some(player) = ctx.you else { return false; };
        if !game.draft_noted_creature_types(player, card_name).iter()
            .any(|subtype| subject.matches_subtype(calculated_chars_ref, *subtype, game))
        {
            return false;
        }
    }
    if let Some(card_name) = &filter.exiled_with_cards_named {
        let Some(player) = ctx.you else {
            return false;
        };
        if !game.card_exiled_with_cards_named(player, card_name, subject.object_id()) {
            return false;
        }
    }
    if let Some(card_name) = &filter.name_noted_while_drafting_named {
        let Some(player) = ctx.you else {
            return false;
        };
        if !game.draft_noted_card_names(player, card_name).iter().any(|name| match subject {
            ObjectSubject::Live(object) => subject_has_name_in_game(object, name, game),
            ObjectSubject::Snapshot(snapshot) => subject_has_name_in_game(snapshot, name, game),
        }) {
            return false;
        }
    }

    // Excluded colors check
    if !filter.excluded_colors.is_empty()
        && !filter
            .excluded_colors
            .intersection(object_colors)
            .is_empty()
    {
        return false;
    }

    // Colorless check
    if filter.colorless && !object_colors.is_empty() {
        return false;
    }

    // Multicolored check
    if filter.multicolored && object_colors.count() < 2 {
        return false;
    }

    // "double-faced card" (CR 712.1): a second face that isn't a split or
    // flip half printed on the same face.
    if filter.double_faced {
        let (other_face, layout) = match subject {
            ObjectSubject::Live(object) => (object.other_face, object.linked_face_layout),
            ObjectSubject::Snapshot(snapshot) => {
                (snapshot.other_face, snapshot.linked_face_layout)
            }
        };
        if other_face.is_none()
            || matches!(
                layout,
                crate::card::LinkedFaceLayout::Split | crate::card::LinkedFaceLayout::Flip
            )
        {
            return false;
        }
    }

    // Monocolored check
    if filter.monocolored && object_colors.count() != 1 {
        return false;
    }

    if let Some(require_all_colors) = filter.all_colors {
        let is_all_colors = object_colors.count() == 5;
        if require_all_colors != is_all_colors {
            return false;
        }
    }

    if let Some(require_exactly_two_colors) = filter.exactly_two_colors {
        let is_exactly_two_colors = object_colors.count() == 2;
        if require_exactly_two_colors != is_exactly_two_colors {
            return false;
        }
    }
    if let Some(color_count_cmp) = &filter.color_count {
        let color_count = object_colors.count() as i32;
        if !color_count_cmp.satisfies_with_context(color_count, game, ctx, stack_entry) {
            return false;
        }
    }

    let is_historic = object_card_types.contains(&CardType::Artifact)
        || object_supertypes.contains(&Supertype::Legendary)
        || object_subtypes.contains(&Subtype::Saga);
    if filter.historic && !is_historic {
        return false;
    }
    if filter.nonhistoric && is_historic {
        return false;
    }

    // Tokens and spell copies can briefly be present in the graveyard before
    // state-based actions. Neither is a card (CR 108.2), even if its types match.
    if subject.zone() == Zone::Graveyard && filter.has_explicit_card_noun() {
        let kind = match subject {
            ObjectSubject::Live(object) => object.kind,
            ObjectSubject::Snapshot(snapshot) => snapshot.kind,
        };
        if kind != ObjectKind::Card || subject.is_token() {
            return false;
        }
    }
    // Token/nontoken check
    if filter.token && !subject.is_token() {
        return false;
    }
    if filter.nontoken && subject.is_token() {
        return false;
    }
    if filter.spell_copy {
        let is_copy=match subject {
            ObjectSubject::Live(object) => object.kind == ObjectKind::SpellCopy,
            ObjectSubject::Snapshot(snapshot) => snapshot.kind == ObjectKind::SpellCopy,
        };
        if !is_copy{return false;}
    }
    // "a spell for its showcase cost": the candidate's own cast receipt
    // records the named paid cost (CR 601.2b, 118.9).
    if let Some(label) = &filter.cast_paid_label {
        let (paid, controller) = match subject {
            ObjectSubject::Live(object) => (&object.optional_costs_paid, game.controller_of(object)),
            ObjectSubject::Snapshot(snapshot) => (&snapshot.optional_costs_paid, snapshot.controller),
        };
        if !crate::condition_eval::evaluate_paid_cost_receipt(paid, label, game.turn.turn_number, controller)
            .unwrap_or(false)
        {
            return false;
        }
    }
    if filter.physical_card && !subject.is_physical_card() {
        return false;
    }
    // CR 707.10, 707.12. A copy of a card may actually have been cast.
    if filter.not_cast && subject.cast_player(game, stack_entry).is_some() {
        return false;
    }
    if let Some(require_face_down) = filter.face_down {
        // A prospective cast has a selected object view before its public
        // status is installed. Use that view only for this exact candidate;
        // ordinary battlefield and historical filters retain public status.
        let face_down = match subject {
            ObjectSubject::Live(object) if ctx.prospective_cast == Some(object.id) => {
                object.face_down_cast_state.is_some()
            }
            _ => subject.face_down(game),
        };
        if face_down != require_face_down { return false; }
    }
    if filter.foretold && !game.is_foretold(subject.object_id()) {
        return false;
    }
    if filter.warped && !game.is_warped(subject.object_id()) {
        return false;
    }

    // "Other" ordinarily excludes announced target objects. When the
    // filter itself is an exact tagged-set reference, however, it means
    // the other member of that set relative to a temporarily rebound
    // source (for example, each of two chosen creatures affecting the
    // other). In that shape, exclude the source rather than the full
    // announced target set.
    let other_member_of_tagged_set = filter.other
        && filter.set_quantifier_surface() == Some(ironsmith_core::SetQuantifierSurface::Those)
        && filter.tagged_constraints.len() == 1
        && filter.tagged_constraints[0].relation == TaggedOpbjectRelation::IsTaggedObject;
    // An explicit "other than this [object]" reference stays relative
    // to the source even when other targets have already been announced.
    let other_relative_to_source = other_member_of_tagged_set || filter.source_surface.is_some();
    // "The other cards exiled this way" already excludes the card
    // returned by the preceding instruction. The source itself may be
    // one of the other exiled cards and must not be excluded twice.
    let explicit_exile_complement = filter.zone == Some(crate::zone::Zone::Exile)
        && filter.tagged_constraints.iter().any(|constraint|
            constraint.relation == TaggedOpbjectRelation::IsTaggedObject
                && constraint.tag.as_str() == crate::tag::SOURCE_EXILED_TAG)
        && filter.tagged_constraints.iter().any(|constraint|
            constraint.relation == TaggedOpbjectRelation::IsNotTaggedObject);
    if filter.other && !explicit_exile_complement
        && (ctx.target_objects.is_empty() || other_relative_to_source)
        && let Some(source_id) = ctx.source
        && (subject.object_id() == source_id
            || (subject.is_snapshot()
                && game
                    .object(source_id)
                    .is_some_and(|source| source.stable_id == subject.stable_id()))
            || (game.object(source_id).is_none()
                && ctx.source_snapshot.as_ref().is_some_and(|source| {
                    source.object_id == source_id && source.stable_id == subject.stable_id()
                })))
    {
        return false;
    }
    if filter.other && !explicit_exile_complement
        && !other_relative_to_source
        && ctx.target_objects.iter().any(|target| {
            target.object_id == subject.object_id() || target.stable_id == subject.stable_id()
        })
    {
        return false;
    }
    if filter.is_target_object
        && !ctx.target_objects.iter().any(|target| {
            target.object_id == subject.object_id() || target.stable_id == subject.stable_id()
        })
    {
        return false;
    }

    // CR 110.5d: only permanents on the battlefield are tapped or untapped.
    if (filter.tapped || filter.untapped) && subject.zone() != crate::zone::Zone::Battlefield {
        return false;
    }
    // Read tapped state only for a filter that asks about it: the read marks
    // every cached derivation as invalidated by a later tap.
    if filter.tapped || filter.untapped {
        let is_tapped = subject.tapped(game);
        if filter.tapped && !is_tapped {
            return false;
        }
        if filter.untapped && is_tapped {
            return false;
        }
    }
    if filter.enlist_eligible && !object_is_enlist_eligible(game, subject.object_id()) {
        return false;
    }
    if (filter.attacking || filter.blocking)
        && !(filter.attacking && subject.attacking(game) || filter.blocking && subject.blocking(game))
    {
        return false;
    }
    if filter.attacking_alone && !subject.attacking_alone(game) {
        return false;
    }
    if filter.blocking_alone && !subject.blocking_alone(game) {
        return false;
    }
    if filter.attacking_battle
        && !game.combat_lanes().any(|combat| {
            combat.attackers.iter().any(|attacker| {
                attacker.creature == subject.object_id()
                    && matches!(attacker.target, crate::combat_state::AttackTarget::Battle(_))
            })
        })
    {
        return false;
    }
    if filter.attacking_planeswalker
        && !game.combat_lanes().any(|combat| {
            combat.attackers.iter().any(|attacker| {
                attacker.creature == subject.object_id()
                    && matches!(
                        attacker.target,
                        crate::combat_state::AttackTarget::Planeswalker(_)
                    )
            })
        })
    {
        return false;
    }
    if filter.attacked_this_turn && !game.creature_attacked_this_turn(subject.object_id()) {
        return false;
    }
    // "that attacked you this turn" (Jabari's Influence): this exact object
    // was declared attacking a matching player (CR 508.1b); attacking a
    // planeswalker or battle that player controls or protects doesn't count.
    if let Some(player_filter) = &filter.attacked_player_this_turn
        && !game.turn_store.turn_history.projected_records().any(|record| {
            record
                .event
                .downcast::<crate::events::CreatureAttackedEvent>()
                .is_some_and(|event| {
                    event.attacker == subject.object_id()
                        && matches!(
                            event.target,
                            crate::triggers::event::AttackEventTarget::Player(defender)
                                if player_filter.matches_player(defender, ctx)
                        )
                })
        })
    {
        return false;
    }
    if filter.ability_activated_this_turn
        && !game
            .turn_store
            .turn_history
            .activated_abilities_this_turn
            .iter()
            .any(|(source, _)| *source == subject.object_id())
    {
        return false;
    }
    if filter.blocked_this_turn && !game.creature_blocked_this_turn(subject.object_id()) {
        return false;
    }
    if filter.was_blocked_this_turn && !game.creature_was_blocked_this_turn(subject.object_id()) { return false; }
    if filter.didnt_attack_this_turn && game.creature_attacked_this_turn(subject.object_id()) {
        return false;
    }
    // "creatures that attacked during their controller's last turn" (Halls
    // of Mist): the controller's most recent turn's attack record.
    if filter.attacked_during_controllers_last_turn
        && !subject.controller(game).is_some_and(|controller| {
            game.last_turn_history_for_player(controller)
                .is_some_and(|history| {
                    history.creatures_attacked_this_turn.contains(&subject.object_id())
                })
        })
    {
        return false;
    }
    if filter.could_have_attacked_this_turn && !subject.can_attack(game) {
        return false;
    }
    if let Some(player_filter) = &filter.attacking_player_or_planeswalker_controlled_by {
        let defending_player = if filter.attacking_player_only {
            attacking_player_for_object(subject.object_id(), game)
        } else {
            attacking_defending_player_for_object(subject.object_id(), game)
        };
        let Some(defending_player) = defending_player else {
            return false;
        };
        if !player_filter.matches_player(defending_player, ctx) {
            return false;
        }
    }
    if let Some(player_filter) = &filter.protected_by {
        let Some(protector) = game.battle_protector(subject.object_id()) else {
            return false;
        };
        if !player_filter.matches_player(protector, ctx) {
            return false;
        }
    }
    if filter.nonattacking && subject.attacking(game) || filter.nonblocking && subject.blocking(game) {
        return false;
    }
    if filter.blocked && subject.blocked_status(game) != Some(true)
        || filter.unblocked && subject.blocked_status(game) != Some(false)
    {
        return false;
    }
    if let Some(blocker_ref) = &filter.blocked_by
        && !creature_was_blocked_by_ref(game, ctx, subject.object_id(), blocker_ref)
    {
        return false;
    }
    if filter.blocked_by_source {
        let Some(source_id) = ctx.source else {
            return false;
        };
        let currently_blocked = game.combat_lanes().any(|combat| {
            combat
                .blockers
                .get(&subject.object_id())
                .is_some_and(|blockers| blockers.contains(&source_id))
        });
        let source_left = game
            .object(source_id)
            .is_none_or(|source| source.zone != crate::zone::Zone::Battlefield);
        let blocked_at_source_lki =
            source_left && game.blocked_at_departure(subject.object_id(), source_id);
        if !currently_blocked && !blocked_at_source_lki {
            return false;
        }
    }
    if filter.blocked_source_this_turn {
        let Some(source_id) = ctx.source else {
            return false;
        };
        if !game.creature_was_blocked_by_this_turn(source_id, subject.object_id()) {
            return false;
        }
    }
    // "that hasn't been phased out with this Attraction" (Ferris Wheel).
    if filter.not_phased_out_with_source {
        let Some(source_id) = ctx.source else {
            return false;
        };
        if game.was_phased_out_with_source(source_id, subject.object_id()) {
            return false;
        }
    }
    // "a Vehicle crewed by this creature this turn": the turn's crew history
    // records each Vehicle's crewers as its crew ability resolves.
    if filter.crewed_by_source_this_turn {
        let Some(source_id) = ctx.source else {
            return false;
        };
        if !game
            .turn_store
            .turn_history
            .crewed_this_turn
            .get(&subject.object_id())
            .is_some_and(|crewers| crewers.contains(&source_id))
        {
            return false;
        }
    }
    // "Merfolk tapped this turn to pay for its abilities": a cost tap whose
    // ability source is the current source (or its last-known incarnation).
    if filter.tapped_to_pay_for_source_abilities_this_turn {
        let sources = ctx
            .source
            .into_iter()
            .chain(ctx.source_snapshot.as_ref().map(|snapshot| snapshot.object_id))
            .collect::<Vec<_>>();
        if sources.is_empty()
            || !game.turn_store.turn_history.projected_records().any(|record| {
                record
                    .event
                    .downcast::<crate::events::PermanentTappedEvent>()
                    .is_some_and(|tapped| {
                        tapped.permanent == subject.object_id()
                            && tapped
                                .cost_source
                                .is_some_and(|source| sources.contains(&source))
                    })
            })
        {
            return false;
        }
    }
    if filter.in_combat_with_source
        && !object_is_in_combat_with_source_lki(game, ctx, subject.object_id())
    {
        return false;
    }
    if filter.attacking_same_defender_as_source
        && !object_attacks_same_defender_as_source(game, ctx, subject.object_id())
    {
        return false;
    }
    if filter.could_be_enchanted_by_source
        && !object_could_be_enchanted_by_source(game, ctx, subject.object_id())
    {
        return false;
    }
    if let Some(reference) = &filter.in_combat_with {
        let mut partners = resolve_object_ref_ids(reference, ctx);
        // "creature blocking equipped creature": outside resolution the
        // attachment words name this source's current host.
        if partners.is_empty()
            && let ObjectRef::Tagged(tag) = reference
            && matches!(tag.as_str(), "equipped" | "enchanted" | "fortified")
            && let Some(source) = ctx.source
            && let Some(host) = crate::effects::helpers::source_attachment_target_with_lki(
                game, source, ctx.source_snapshot.as_ref(),
            ).and_then(|target| target.object_id())
        {
            partners.push(host);
        }
        if !game.combat_lanes().any(|combat| partners.iter().any(|partner| {
                crate::combat_state::get_blockers(combat, *partner).contains(&subject.object_id())
                    || combat.blockers.get(&subject.object_id())
                        .is_some_and(|blockers| blockers.contains(partner))
            }))
        {
            return false;
        }
    }

    // Power check
    if let Some(power_cmp) = &filter.power {
        if let Some(power) = subject.power(
            calculated_chars_ref,
            game,
            filter.power_reference,
            allow_calculated_pt,
        ) {
            // "A creature with power equal to its toughness" tests the
            // entering candidate itself. Preserve any explicit antecedent
            // and use the same characteristic view for both operands.
            let satisfied = if let crate::filter::Comparison::EqualExpr(value) = power_cmp
                && let crate::effect::Value::ToughnessOf(spec) = value.unhinted()
                && let crate::target::ChooseSpec::Tagged(tag) = spec.unhinted()
                && tag.as_str() == "__it__" && !ctx.tagged_objects.contains_key(tag)
            {
                subject.toughness(calculated_chars_ref, game, PtReference::Effective, allow_calculated_pt) == Some(power)
            } else if power_cmp.references_filter_candidate() {
                // The operand is relative to this candidate ("the greatest
                // power among creatures that player controls").
                let owner = subject.owner();
                let controller = subject.controller(game).unwrap_or(owner);
                let mut candidate_ctx = ctx.clone();
                candidate_ctx.filter_candidate_players = Some((controller, owner));
                candidate_bound_comparison(power_cmp, subject)
                    .satisfies_with_context(power, game, &candidate_ctx, stack_entry)
            } else {
                candidate_bound_comparison(power_cmp, subject)
                    .satisfies_with_context(power, game, ctx, stack_entry)
            };
            if !satisfied {
                return false;
            }
        } else {
            return false; // No power means not a creature
        }
    }
    if let Some(power_parity) = filter.power_parity {
        if let Some(power) = subject.power(
            calculated_chars_ref,
            game,
            filter.power_reference,
            allow_calculated_pt,
        ) {
            if !power_parity.matches(power, game, ctx) {
                return false;
            }
        } else {
            return false;
        }
    }
    if filter.power_greater_than_base_power || filter.power_comparison_to_base.is_some() {
        let Some(effective_power) = subject.power(
            calculated_chars_ref,
            game,
            PtReference::Effective,
            allow_calculated_pt,
        ) else {
            return false;
        };
        let Some(base_power) = subject.power(
            calculated_chars_ref,
            game,
            PtReference::Base,
            allow_calculated_pt,
        ) else {
            return false;
        };
        if (filter.power_greater_than_base_power && effective_power <= base_power)
            || filter.power_comparison_to_base.is_some_and(|operator| !operator.evaluate(effective_power, base_power))
        {
            return false;
        }
    }
    if let Some(relation) = filter.power_toughness_relation {
        let Some(power) = subject.power(
            calculated_chars_ref,
            game,
            PtReference::Effective,
            allow_calculated_pt,
        ) else {
            return false;
        };
        let Some(toughness) = subject.toughness(
            calculated_chars_ref,
            game,
            PtReference::Effective,
            allow_calculated_pt,
        ) else {
            return false;
        };
        match relation {
            PowerToughnessRelation::PowerGreaterThanToughness if power <= toughness => {
                return false;
            }
            PowerToughnessRelation::ToughnessGreaterThanPower if toughness <= power => {
                return false;
            }
            PowerToughnessRelation::NotEqual if power == toughness => return false,
            _ => {}
        }
    }

    if let Some(relation) = filter.power_relative_to_source {
        let Some(candidate_power) = subject.power(
            calculated_chars_ref,
            game,
            PtReference::Effective,
            allow_calculated_pt,
        ) else {
            return false;
        };
        let Some(source_id) = ctx.source else {
            return false;
        };
        // CR 608.2b / 112.7a (mentor rulings): once the source has left its
        // zone, use its power as it last existed there.
        let source_power = match game.object(source_id) {
            Some(source_obj) => subject.source_power(source_obj, game, allow_calculated_pt),
            None => ctx
                .source_snapshot
                .as_ref()
                .filter(|snapshot| snapshot.object_id == source_id)
                .and_then(|snapshot| snapshot.power),
        };
        let Some(source_power) = source_power else {
            return false;
        };
        match relation {
            SourcePowerRelation::LessThanSource => {
                if candidate_power >= source_power {
                    return false;
                }
            }
        }
    }

    // Toughness check
    if let Some(toughness_cmp) = &filter.toughness {
        if let Some(toughness) = subject.toughness(
            calculated_chars_ref,
            game,
            filter.toughness_reference,
            allow_calculated_pt,
        ) {
            if !candidate_bound_comparison(toughness_cmp, subject)
                .satisfies_with_context(toughness, game, ctx, stack_entry)
            {
                return false;
            }
        } else {
            return false;
        }
    }
    if let Some(total_cmp) = &filter.total_power_toughness {
        let Some(power) = subject.power(
            calculated_chars_ref,
            game,
            PtReference::Effective,
            allow_calculated_pt,
        ) else {
            return false;
        };
        let Some(toughness) = subject.toughness(
            calculated_chars_ref,
            game,
            PtReference::Effective,
            allow_calculated_pt,
        ) else {
            return false;
        };
        if !total_cmp.satisfies_with_context(power.saturating_add(toughness), game, ctx, stack_entry) {
            return false;
        }
    }

    // Price filters keep the cast origin for zone restrictions, but CR 202.3
    // uses the announced spell's X even in that projected view.
    let mana_value = || match subject {
        ObjectSubject::Live(object) if ctx.prospective_cast == Some(object.id)
            && object.zone != Zone::Stack && object.x_value.is_some()
            && object.mana_cost.as_ref().is_some_and(|cost| cost.has_x()) => {
            let mut announced = object.clone();
            announced.zone = Zone::Stack;
            object_mana_value_for_filter(&announced)
        }
        _ => subject.mana_value(game),
    };
    // Mana value check
    if let Some(mv_cmp) = &filter.mana_value {
        let mv = mana_value();
        let satisfied = if mv_cmp.references_filter_candidate() {
            // The operand is relative to this candidate ("cards in its
            // controller's graveyard"), so bind the candidate's players.
            let owner = subject.owner();
            let controller = subject.controller(game).unwrap_or(owner);
            let mut candidate_ctx = ctx.clone();
            candidate_ctx.filter_candidate_players = Some((controller, owner));
            // "... less than or equal to the number of rust counters on it":
            // bind the candidate's own counters into the operand.
            candidate_bound_comparison(mv_cmp, subject)
                .satisfies_with_context(mv, game, &candidate_ctx, stack_entry)
        } else {
            mv_cmp.satisfies_with_context(mv, game, ctx, stack_entry)
        };
        if !satisfied {
            return false;
        }
    }
    if let Some(mana_value_parity) = filter.mana_value_parity {
        let mv = mana_value();
        if !mana_value_parity.matches(mv, game, ctx) {
            return false;
        }
    }
    if let Some(counter_type) = filter.mana_value_eq_counters_on_source {
        let Some(source_id) = ctx.source else {
            return false;
        };
        // CR 608.2h/113.7a: a source sacrificed to pay its own cost
        // (Engineered Explosives) is read from last known information; the
        // card in the graveyard is a new object without its counters.
        let live = game
            .object(source_id)
            .filter(|source| source.zone == Zone::Battlefield)
            .map(|source| source.counters.get(&counter_type).copied().unwrap_or(0));
        let Some(required) = live
            .or_else(|| {
                ctx.source_snapshot
                    .as_ref()
                    .map(|snapshot| snapshot.counters.get(&counter_type).copied().unwrap_or(0))
            })
            .or_else(|| {
                game.source_last_known_snapshot(source_id)
                    .map(|snapshot| snapshot.counters.get(&counter_type).copied().unwrap_or(0))
            })
            .or_else(|| {
                game.object(source_id)
                    .map(|source| source.counters.get(&counter_type).copied().unwrap_or(0))
            })
        else {
            return false;
        };
        let required = required as i32;
        let mv = mana_value();
        if mv != required {
            return false;
        }
    }
    if let Some(total_counters_parity) = filter.total_counters_parity {
        let total_counters = subject.counters().values().copied().sum::<u32>() as i32;
        if !total_counters_parity.matches(total_counters, game, ctx) {
            return false;
        }
    }

    if filter.mana_cost_payable_with.is_some() || filter.exact_mana_cost.is_some()
        || filter.has_mana_cost || filter.has_x_in_cost || filter.no_x_in_cost
        || filter.has_phyrexian_mana_symbol || filter.mana_symbol_count.is_some()
        || filter.colored_mana_symbol_count.is_some()
    {
        let stack_spell = subject.zone() == Zone::Stack && (filter.zone == Some(Zone::Stack)
            || filter.stack_kind == Some(StackObjectKind::Spell));
        if !mana_cost_matches_filter(filter, subject.mana_cost(game).as_deref(), !stack_spell) {
            return false;
        }
    }

    if let Some(sticker) = filter.sticker
        && game.sticker_count_on_object(subject.object_id(), sticker, None) == 0
    {
        return false;
    }

    match subject {
        ObjectSubject::Live(object) => {
            if let Some(chars) = calculated_chars_ref {
                filter.matches_shared_tail(
                    &LayeredSubject { object, chars },
                    ctx,
                    game,
                    stack_entry,
                )
            } else {
                filter.matches_shared_tail(object, ctx, game, stack_entry)
            }
        }
        ObjectSubject::Snapshot(snapshot) => {
            filter.matches_shared_tail(snapshot, ctx, game, stack_entry)
        }
    }
}

/// Bind candidate-relative counter operands ("the number of rust counters on
/// it") to the filtered candidate. Comparisons without such operands are
/// borrowed unchanged.
fn candidate_bound_comparison<'c>(
    comparison: &'c crate::filter::Comparison,
    subject: ObjectSubject<'_>,
) -> std::borrow::Cow<'c, crate::filter::Comparison> {
    if comparison.references_filter_candidate() {
        std::borrow::Cow::Owned(comparison.bind_filter_candidate_counters(subject.counters()))
    } else {
        std::borrow::Cow::Borrowed(comparison)
    }
}

fn is_permanent_card_type_set(card_types: &[crate::types::CardType]) -> bool {
    use crate::types::CardType;
    card_types.len() == 6
        && [
            CardType::Artifact,
            CardType::Creature,
            CardType::Enchantment,
            CardType::Land,
            CardType::Planeswalker,
            CardType::Battle,
        ]
        .iter()
        .all(|card_type| card_types.contains(card_type))
}


#[cfg(test)]
mod graveyard_snapshot_history_tests {
    use super::*;
    #[test]
    fn retained_graveyard_origin_qualifier_requires_exact_incarnation_evidence() {
        for origin in [Zone::Battlefield, Zone::Library, Zone::Hand] {
            let mut game = GameState::new(vec!["A".into(), "B".into()], 20);
            let owner = crate::PlayerId::from_index(0);
            let card = crate::card::CardBuilder::new(crate::CardId::new(), "History recipient")
                .card_types(vec![crate::CardType::Creature]).build();
            let before = game.create_object_from_card(&card, owner, origin);
            let initial = crate::snapshot::ObjectSnapshot::from_object(game.object(before).unwrap(), &game);
            let grave = game.move_object_by_effect(before, Zone::Graveyard).unwrap();
            let event = crate::triggers::TriggerEvent::new(crate::events::ZoneChangeEvent::with_results(
                before, vec![grave], origin, Zone::Graveyard, crate::events::EventCause::effect(), Some(initial.clone())), Default::default());
            game.turn_store.turn_history.record_event(&event, Some(initial), None);
            let retained = crate::snapshot::ObjectSnapshot::from_object(game.object(grave).unwrap(), &game);
            game.move_object_by_effect(grave, Zone::Battlefield).unwrap();
            let filter = ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields { entered_graveyard_this_turn: true,
                entered_graveyard_from_battlefield_this_turn: true, ..ironsmith_core::filter_model::ObjectFilterFields::from(ObjectFilter::default()) });
            let ctx = game.filter_context_for(owner, None);
            assert_eq!(filter.matches_snapshot(&retained, &ctx, &game), origin == Zone::Battlefield,
                "a retained card needs its actual graveyard origin, not merely a matching physical card");
            let mut unrelated = retained.clone();
            unrelated.object_id = game.new_object_id();
            assert!(!filter.matches_snapshot(&unrelated, &game.filter_context_for(owner, None), &game),
                "a different incarnation of the same physical card cannot borrow its receipt");
            game.turn_store.turn_history = Default::default();
            assert!(!filter.matches_snapshot(&retained, &game.filter_context_for(owner, None), &game),
                "a prior-turn receipt cannot satisfy this-turn history");
        }
    }
}
