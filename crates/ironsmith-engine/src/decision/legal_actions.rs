use crate::filter::ObjectFilterExt as _;
use super::*;
use crate::ability::ActivatedAbilityRuntimeExt as _;
use crate::grant_registry::grant_usage_limit_allows;

#[derive(Clone, Copy)]
enum ActionScope {
    All,
    Globals,
    Source(ObjectId),
}
thread_local! {
    static REQUESTED_ACTION_SOURCE: std::cell::Cell<ActionScope> = const { std::cell::Cell::new(ActionScope::All) };
}
fn requested_action_source(id: ObjectId) -> bool {
    REQUESTED_ACTION_SOURCE.with(|source| match source.get() {
        ActionScope::All => true,
        ActionScope::Globals => false,
        ActionScope::Source(requested) => requested == id,
    })
}
fn requested_global_actions() -> bool {
    REQUESTED_ACTION_SOURCE.with(|source| !matches!(source.get(), ActionScope::Source(_)))
}

/// Check one source without filtering the game: other objects still provide
/// mana, targets, restrictions and grants. Global actions have their own job.
pub fn compute_actions_for_source(
    game: &GameState,
    player: PlayerId,
    source: Option<ObjectId>,
) -> Result<Vec<LegalAction>, crate::effects::ExecutionError> {
    compute_scoped_actions(
        game,
        player,
        source.map_or(ActionScope::All, ActionScope::Source),
    )
}
pub fn compute_global_actions(
    game: &GameState,
    player: PlayerId,
) -> Result<Vec<LegalAction>, crate::effects::ExecutionError> {
    compute_scoped_actions(game, player, ActionScope::Globals)
}
/// Current timing, restrictions, targets and non-mana cost eligibility.
/// These candidates authorize starting an announcement, never completing it:
/// mana payment must still be validated by the payment transaction.
pub fn compute_actions_assuming_mana_for_presentation(
    game: &GameState,
    player: PlayerId,
    source: Option<ObjectId>,
) -> Result<Vec<LegalAction>, crate::effects::ExecutionError> {
    super::mana::with_assumed_mana_for_presentation(|| {
        compute_actions_for_source(game, player, source)
    })
}

fn compute_scoped_actions(
    game: &GameState,
    player: PlayerId,
    scope: ActionScope,
) -> Result<Vec<LegalAction>, crate::effects::ExecutionError> {
    struct Restore(ActionScope);
    impl Drop for Restore {
        fn drop(&mut self) {
            REQUESTED_ACTION_SOURCE.with(|slot| slot.set(self.0));
        }
    }
    let _restore = Restore(REQUESTED_ACTION_SOURCE.with(|slot| slot.replace(scope)));
    let mut actions = compute_legal_actions(game, player)?;
    actions.extend(compute_commander_actions(game, player)?);
    Ok(actions)
}

/// Stable presentation order. Lands in hand go first so spell affordability
/// cannot withhold a cheap land play. Include every zone used by enumeration.
pub fn priority_analysis_sources(game: &GameState, player: PlayerId) -> Vec<ObjectId> {
    let mut sources = Vec::new();
    if let Some(p) = game.player(player) {
        sources.extend(
            p.hand
                .iter()
                .copied()
                .filter(|id| game.object(*id).is_some_and(|o| o.is_land())),
        );
        sources.extend(p.hand.iter().copied());
    }
    sources.extend(game.battlefield.iter().copied());
    if let Some(p) = game.player(player) {
        sources.extend(p.graveyard.iter().copied());
    }
    // Land-play grants can refer to cards in another player's public zones.
    for p in game.players.iter() {
        sources.extend(p.graveyard.iter().copied());
    }
    sources.extend(game.exile.iter().copied());
    // Grants can refer to another player's top card, so include all tops.
    for p in game.players.iter() {
        sources.extend(p.library.last().copied());
    }
    // A resolving permission can name another player's revealed hand.
    sources.extend(other_players_granted_hand_cards(game, player));
    sources.extend(game.command_zone.iter().copied());
    if let Some(p) = game.player(player) {
        sources.extend(p.sideboard.iter().copied());
    }
    for p in game.players.iter() {
        sources.extend(p.sideboard.iter().copied());
    }
    sources.extend(game.face_up_planar_objects().iter().copied());
    sources.extend(game.stack.iter().map(|entry| entry.object_id));
    let mut seen = std::collections::HashSet::new();
    sources.retain(|id| seen.insert(*id));
    sources
}

/// Battlefield sources in `sources` that provably offer `players` no action:
/// no activated (or mana) ability, ignore-effect or intrinsic-action static,
/// face-down or locked-door special action, or battlefield casting permission.
/// Mirrors every battlefield site of `compute_legal_actions_checked`, so a
/// scoped computation for one of these returns nothing with or without
/// assumed mana. Empty while any player may cast from the battlefield by a
/// grant.
pub fn priority_analysis_inert_sources(
    game: &GameState,
    players: &[PlayerId],
    sources: &[ObjectId],
) -> std::collections::HashSet<ObjectId> {
    use crate::ability::AbilityKind;
    use crate::static_abilities::StaticAbilityId;
    let view = DerivedGameView::new(game);
    if players.iter().any(|player| view.player_has_active_grants_for_zone(*player, Zone::Battlefield)) {
        return std::collections::HashSet::new();
    }
    let offers_static_action = |ability: &crate::ability::Ability| {
        let AbilityKind::Static(rule) = &ability.kind else { return false };
        matches!(rule.id(),
            StaticAbilityId::AttachedControllerMaySacrificePermanentToIgnoreSourceEffectUntilEndOfTurn
            | StaticAbilityId::AttachedControllerMayPayCostToIgnoreSourceEffectUntilEndOfTurn
            | StaticAbilityId::AnyPlayerMayPayManaToIgnoreSourceEffectUntilEndOfTurn
            | StaticAbilityId::PlayerMaySacrificePermanentToIgnoreSourceEffectUntilEndOfTurn)
            || crate::special_actions::is_intrinsic_action(ability)
    };
    sources
        .iter()
        .copied()
        .filter(|&id| {
            let Some(object) = game.object(id) else { return false };
            if object.zone != Zone::Battlefield
                || game.is_face_down(id)
                || !crate::special_actions::locked_room_doors(game, id).is_empty()
                || object.alternative_casts.iter().any(|method| method.cast_from_zone() == Zone::Battlefield)
                || object.abilities.iter().any(offers_static_action)
            {
                return false;
            }
            let Some(characteristics) = game.current_characteristics_shared(id) else { return false };
            !characteristics.abilities.iter().any(|ability| {
                matches!(ability.kind, AbilityKind::Activated(_)) || offers_static_action(ability)
            })
        })
        .collect()
}

pub fn legal_action_source(action: &LegalAction) -> Option<ObjectId> {
    match action {
        LegalAction::CastSpell { spell_id, .. } => Some(*spell_id),
        LegalAction::OpenExiledCardForPlay { card_id, .. } | LegalAction::CastExiledCardFaceDown { card_id, .. } => Some(*card_id),
        LegalAction::ActivateAbility { source, .. }
        | LegalAction::ActivateManaAbility { source, .. } => Some(*source),
        LegalAction::PlayLand { land_id } | LegalAction::PlayLandBackFace { land_id } => {
            Some(*land_id)
        }
        LegalAction::TurnFaceUp { creature_id, .. } => Some(*creature_id),
        _ => None,
    }
}

/// Enumerate authoritative spell faces before querying marked readers. A
/// permission may match only Bestow/Prototype/the linked face; ordinary absence
/// on another face is not missing evidence and must not poison the menu.
/// Several independent usage-limited permissions from one source can authorize
/// the same card (one budget per permanent type, and a card with two of those
/// types). Which budget the play spends is the player's choice as it is played,
/// so each budget is offered as an exact permission rather than the engine's
/// first match. An unlimited permission from that source spends no budget.
pub(crate) fn is_limited_budget_choice(
    _game: &GameState, _player: PlayerId, grants: &[crate::grant_registry::Grant],
    grant: &crate::grant_registry::Grant,
) -> bool {
    let source = grant.source.source_id();
    let plain = |candidate: &crate::grant_registry::Grant| {
        matches!(candidate.grantable, crate::grant::Grantable::PlayFrom)
            && candidate.source.source_id() == source
            && !candidate.play_from_constraints.requires_exact_selection()
    };
    if !plain(grant) || grant.usage_limit.is_none() || grant.shared_usage_id.is_some()
        || grants.iter().any(|candidate| plain(candidate)
            && candidate.usage_limit.is_none() && candidate.shared_usage_id.is_none())
    {
        return false;
    }
    grants.iter().any(|candidate| plain(candidate)
        && candidate.usage_limit.is_some()
        && candidate.shared_usage_id.is_none()
        && candidate.permission_identity != grant.permission_identity)
}

fn append_exact_permission_actions_for_card(
    game: &GameState, actions: &mut Vec<LegalAction>, player: PlayerId,
    card: &crate::object::Object, zone: Zone, view: &DerivedGameView<'_>,
) -> Result<(), crate::effects::ExecutionError> {
    append_exact_permission_actions_for_card_selected(game, actions, player, card, zone, view, None)
}

fn append_exact_permission_actions_for_card_selected(
    game: &GameState, actions: &mut Vec<LegalAction>, player: PlayerId,
    card: &crate::object::Object, zone: Zone, view: &DerivedGameView<'_>,
    selected: Option<&crate::alternative_cast::GrantSelection>,
) -> Result<(), crate::effects::ExecutionError> {
    let mut origins = vec![CastingMethod::PlayFrom { source: card.id, zone, use_alternative: None }];
    origins.extend(card.alternative_casts.iter().enumerate().filter(|(_, method)| method.cast_from_zone() == Zone::Hand)
        .map(|(index, _)| CastingMethod::PlayFrom { source: card.id, zone, use_alternative: Some(index) }));
    // CR 406.3a exempts a cast being made face down from public opening.
    // This selected path belongs only to the mandatory face-up opening owner;
    // already inspected cards keep their separate existing face-down route.
    if selected.is_none() && spell_can_be_cast_face_down(game, card) {
        origins.push(CastingMethod::FaceDownPlayFrom { source: card.id, zone });
    }
    if let Some(face) = spell_view_for_split_other_half_cast(game, card) {
        origins.push(CastingMethod::SplitOtherHalfPlayFrom { source: card.id, zone, use_alternative: None });
        origins.extend(face.alternative_casts.iter().enumerate().filter(|(_, method)| method.cast_from_zone() == Zone::Hand)
            .map(|(index, _)| CastingMethod::SplitOtherHalfPlayFrom { source: card.id, zone, use_alternative: Some(index) }));
    }
    for origin in origins {
        let (face, _, _) = crate::alternative_cast::play_permission::selected_face(game, player, card, &origin)?;
        let query = crate::grant_registry::query_with_spell_face(game, &face)?;
        let query = query.as_ref();
        let grants = query.effect_store.grant_registry.get_grants_for_card(query, card.id, zone, player);
        if let Some(error) = query.token_resource_failure() { return Err(error); }
        for (index, grant) in grants.iter().enumerate() {
            let derived = crate::alternative_cast::play_permission::printed_price_permission(grant)
                .filter(|_| matches!(&origin, CastingMethod::PlayFrom { use_alternative: Some(_), .. }));
            let additional = matches!(&origin, CastingMethod::FaceDownPlayFrom { .. })
                && crate::alternative_cast::play_permission::face_down_permission_cost(grant).is_some();
            if (!additional && derived.is_none() && !matches!(grant.grantable, crate::grant::Grantable::PlayFrom))
                || selected.map_or(!additional && derived.is_none() && !grant.play_from_constraints.requires_exact_selection()
                    && !is_limited_budget_choice(query, player, &grants, grant), |selected|
                    grant.permission_identity.as_ref() != Some(&selected.identity) || grant.source.source_id() != selected.source)
                || !grant_usage_limit_allows(query, player, grant.permission_identity.as_ref(),
                    derived.map_or(grant.usage_limit, |(limit, _)| limit)) { continue; }
            let identity = grant.permission_identity.clone().ok_or_else(|| crate::effects::ExecutionError::IncompleteEvidence(
                "permission-local mana omitted its immutable acquisition identity".into()))?;
            let source = grant.source.source_id();
            let mut selected_origin = origin.clone();
            match &mut selected_origin {
                CastingMethod::PlayFrom { source: selected, .. }
                | CastingMethod::SplitOtherHalfPlayFrom { source: selected, .. }
                | CastingMethod::FaceDownPlayFrom { source: selected, .. } => *selected = source,
                _ => unreachable!("enumerated ordinary origin"),
            }
            let method = CastingMethod::ExactPermission { origin: Box::new(selected_origin),
                permission: crate::alternative_cast::GrantSelection { source, index, identity } };
            if can_cast_spell_with_view(game, player, card, &method, view) {
                actions.push(LegalAction::CastSpell { spell_id: card.id, from_zone: zone, casting_method: method });
            }
        }
    }
    Ok(())
}

/// Only an explicit public declaration unlocks this generic face-down view.
/// Each exact origin is reindexed in the proposed face's ordinary grant list.
pub(crate) fn declared_blind_face_down_action(
    game: &GameState, player: PlayerId, card_id: ObjectId,
    selected: &crate::alternative_cast::GrantSelection,
) -> Result<Option<LegalAction>, crate::effects::ExecutionError> {
    with_complete_legality_query(game, |game| {
        crate::alternative_cast::blind_play::resolve(game, card_id, player, selected)?;
        if game.hidden_face_down_cast_claim(card_id).is_none() { return Ok(None); }
        let card = game.object(card_id).ok_or(crate::effects::ExecutionError::ObjectNotFound(card_id))?;
        let origin = CastingMethod::FaceDownPlayFrom { source: selected.source, zone: Zone::Exile };
        let (face, _, _) = crate::alternative_cast::play_permission::selected_face(game, player, card, &origin)?;
        let query = crate::grant_registry::proposed_card_face_query(game, &face)?;
        let grants = query.effect_store.grant_registry.get_grants_for_card(&query, card_id, Zone::Exile, player);
        if let Some(error) = query.token_resource_failure() { return Err(error); }
        let Some((index, _)) = grants.iter().enumerate().find(|(_, grant)|
            matches!(grant.grantable, crate::grant::Grantable::PlayFrom)
                && grant.permission_identity.as_ref() == Some(&selected.identity)
                && grant.source.source_id() == selected.source
                && grant_usage_limit_allows(&query, player, grant.permission_identity.as_ref(), grant.usage_limit)) else { return Ok(None); };
        let method = CastingMethod::ExactPermission { origin: Box::new(origin), permission: crate::alternative_cast::GrantSelection {
            identity: selected.identity.clone(), source: selected.source, index,
        }};
        if !crate::alternative_cast::blind_play::declared_method_is_authorized(game, card_id, player, &method)? { return Ok(None); }
        let view = DerivedGameView::new(game);
        Ok(can_cast_spell_with_view(game, player, card, &method, &view).then_some(LegalAction::CastSpell {
            spell_id: card_id, from_zone: Zone::Exile, casting_method: method,
        }))
    })
}

fn append_blind_exile_intents(
    game: &GameState, actions: &mut Vec<LegalAction>, player: PlayerId, card_id: ObjectId, view: &DerivedGameView<'_>,
) -> Result<(), crate::effects::ExecutionError> {
    let permissions = crate::alternative_cast::blind_play::selections(game, card_id, player)?;
    if permissions.is_empty() { return Ok(()); }
    let incarnation = crate::alternative_cast::blind_play::incarnation(game, card_id)?;
    actions.extend(permissions.into_iter().flat_map(|permission| [
        LegalAction::OpenExiledCardForPlay { card_id, incarnation, permission: permission.clone() },
        LegalAction::CastExiledCardFaceDown { card_id, incarnation, permission },
    ]));
    append_declared_blind_face_down_actions(game, actions, player, card_id, view)
}

fn append_declared_blind_face_down_actions(
    game: &GameState, actions: &mut Vec<LegalAction>, player: PlayerId, card_id: ObjectId,
    _view: &DerivedGameView<'_>,
) -> Result<(), crate::effects::ExecutionError> {
    if game.blind_face_down_declaration(card_id).is_none() { return Ok(()); }
    for selection in crate::alternative_cast::blind_play::selections(game, card_id, player)? {
        if let Some(action) = declared_blind_face_down_action(game, player, card_id, &selection)? { actions.push(action); }
    }
    Ok(())
}

/// Only called after the public face-up transition. The opening selected one
/// unqualified authority; this menu may choose a face or price, not another grant.
pub(crate) fn opened_exile_play_actions(
    game: &GameState, player: PlayerId, card_id: ObjectId,
    permission: &crate::alternative_cast::GrantSelection,
) -> Result<Vec<LegalAction>, crate::effects::ExecutionError> {
    with_complete_legality_query(game, |game| {
        let card = game.object(card_id).ok_or(crate::effects::ExecutionError::ObjectNotFound(card_id))?;
        if card.zone != Zone::Exile || game.is_face_down(card_id) {
            return Err(crate::effects::ExecutionError::IncompleteEvidence("opened exile play lost its public origin".into()));
        }
        let authority = crate::alternative_cast::blind_play::selections(game, card_id, player)?;
        if authority.get(permission.index) != Some(permission) { return Ok(Vec::new()); }
        let view = DerivedGameView::new(game); let mut actions = Vec::new();
        append_exact_permission_actions_for_card_selected(game, &mut actions, player, card, Zone::Exile, &view, Some(permission))?;
        for method in crate::alternative_cast::price_routes::candidates(game, player, card)? {
            if matches!(&method, CastingMethod::AlternativePrice { origin_permission: Some(origin), .. }
                if origin.identity == permission.identity && origin.source == permission.source)
                && can_cast_spell_with_view(game, player, card, &method, &view)
            { actions.push(LegalAction::CastSpell { spell_id: card_id, from_zone: Zone::Exile, casting_method: method }); }
        }
        for (special, legal) in [
            (SpecialAction::PlayLand { card_id }, LegalAction::PlayLand { land_id: card_id }),
            (SpecialAction::PlayLandBackFace { card_id }, LegalAction::PlayLandBackFace { land_id: card_id }),
        ] {
            if special_action_is_legal(crate::special_actions::can_perform_check(&special, game, player))? { actions.push(legal); }
        }
        Ok(actions)
    })
}

fn append_front_play_from_actions(
    game: &GameState, actions: &mut Vec<LegalAction>, player: PlayerId,
    card: &crate::object::Object, source_zone: Zone, view: &DerivedGameView<'_>,
) -> Result<(), crate::effects::ExecutionError> {
    let projected = card.projected_front_half().as_ref()
        .map(|front| crate::grant_registry::proposed_card_face_query(game, front)).transpose()?;
    let permission_game = projected.as_ref().unwrap_or(game);
    let front_view = projected.as_ref().map(DerivedGameView::new);
    let front_view = front_view.as_ref().unwrap_or(view);
    let front = permission_game.object(card.id).ok_or(crate::effects::ExecutionError::ObjectNotFound(card.id))?;
    let card_id = card.id;
    // Budget choices were offered above as exact permissions; an unselected
    // action here would let the engine pick the budget instead of the player.
    let budget_choice_sources = {
        let grants = permission_game.effect_store.grant_registry.get_grants_for_card(permission_game, card_id, source_zone, player);
        grants.iter().filter(|grant| is_limited_budget_choice(permission_game, player, &grants, grant))
            .map(|grant| grant.source.source_id()).collect::<Vec<_>>()
    };
    let play_from_grants = front_view.granted_play_from_for_card(card_id, source_zone, player);
    for grant in play_from_grants {
        if grant.constraints.requires_exact_selection() { continue; }
        if grant.usage_limit.is_some() && budget_choice_sources.contains(&grant.source_id) { continue; }
        if !grant_usage_limit_allows(
            game,
            player,
            grant.permission_identity.as_ref(),
            grant.usage_limit,
        ) {
            continue;
        }
        // PlayFrom (e.g., Yawgmoth's Will): can cast from zone as if from hand.
        let from_zone = grant.zone;
        let face_prices = front_view.granted_alternative_casts_for_card(card_id, from_zone, player);
        let method = CastingMethod::PlayFrom { source: grant.source_id, zone: from_zone, use_alternative: None };
        if !grant.requires_alternative(&face_prices)
            && !front.is_land()
            // A zone permission still requires mandatory additional mana
            // even when paying the normal cost. Use the same total as payment.
            && let Some(mana_cost) = super::mana::spell_mana_cost_for_cast(
                permission_game, player, front, &method, from_zone,
            )
            && can_cast_with_cost_with_view_for_casting_method(
                permission_game, player, front, card_id, Some(&mana_cost), None,
                &AdditionalCastRequirements::default(), &method, front_view,
            )
        {
            actions.push(LegalAction::CastSpell { spell_id: card_id, from_zone, casting_method: method });
        }

        if source_zone != Zone::Graveyard {
            // Granted prices use indices in the physical card's published method list.
            let granted_alternatives = if projected.is_some() {
                view.granted_alternative_casts_for_card(card_id, from_zone, player)
            } else {
                face_prices
            };
            let base_alt_idx = card.alternative_casts.len();
            for (offset, granted_alt) in granted_alternatives.iter().enumerate() {
                if !grant_usage_limit_allows(
                    game,
                    player,
                    granted_alt.permission_identity.as_ref(),
                    granted_alt.usage_limit,
                ) {
                    continue;
                }
                let method = CastingMethod::PlayFrom {
                    source: granted_alt.source_id, zone: from_zone, use_alternative: Some(base_alt_idx + offset),
                };
                if can_cast_spell_with_view(game, player, card, &method, view) {
                    actions.push(LegalAction::CastSpell { spell_id: card_id, from_zone, casting_method: method });
                }
            }
        }
    }
    Ok(())
}

fn append_granted_play_from_actions_for_card(
    game: &GameState,
    actions: &mut Vec<LegalAction>,
    player: PlayerId,
    card_id: ObjectId,
    card: &crate::object::Object,
    source_zone: Zone,
    view: &DerivedGameView<'_>,
) -> Result<(), crate::effects::ExecutionError> {
    append_exact_permission_actions_for_card(game, actions, player, card, source_zone, view)?;
    // CR 601.3 and 406.3b: each printed alternative proposes its own spell
    // characteristics before a quality-restricted permission is selected.
    for (index, alternative) in card.alternative_casts.iter().enumerate() {
        if alternative.cast_from_zone() != Zone::Hand { continue; }
        let origin = CastingMethod::PlayFrom {
            source: card_id, zone: source_zone, use_alternative: Some(index),
        };
        let (face, _, _) = crate::alternative_cast::play_permission::selected_face(
            game, player, card, &origin,
        )?;
        let query = crate::grant_registry::proposed_card_face_query(game, &face)?;
        let face_view = DerivedGameView::new(&query);
        let face_card = query.object(card_id)
            .ok_or(crate::effects::ExecutionError::ObjectNotFound(card_id))?;
        let grants = query.effect_store.grant_registry
            .get_grants_for_card(&query, card_id, source_zone, player);
        if let Some(error) = query.token_resource_failure() { return Err(error); }
        for grant in &grants {
            if !matches!(grant.grantable, crate::grant::Grantable::PlayFrom)
                || grant.play_from_constraints.requires_exact_selection()
                || is_limited_budget_choice(&query, player, &grants, grant)
                || !grant_usage_limit_allows(&query, player, grant.permission_identity.as_ref(), grant.usage_limit)
            { continue; }
            let method = CastingMethod::PlayFrom {
                source: grant.source.source_id(), zone: source_zone, use_alternative: Some(index),
            };
            if can_cast_spell_with_view(&query, player, face_card, &method, &face_view) {
                actions.push(LegalAction::CastSpell {
                    spell_id: card_id, from_zone: source_zone, casting_method: method,
                });
            }
        }
    }
    append_front_play_from_actions(game, actions, player, card, source_zone, view)?;

    // Morph/disguise is a different proposed spell face. Its public 2/2
    // characteristics, not the printed card's type/power, select permission.
    if spell_can_be_cast_face_down(game, card) {
        let face = spell_view_for_face_down_cast(game, card);
        let face_game = crate::grant_registry::proposed_card_face_query(game, &face)?;
        let face_view = DerivedGameView::new(&face_game);
        let face_card = face_game
            .object(card_id)
            .ok_or(crate::effects::ExecutionError::ObjectNotFound(card_id))?;
        let cost = face_down_cast_mana_cost();
        let prices = face_view.granted_alternative_casts_for_card(card_id, source_zone, player);
        for grant in face_view.granted_play_from_for_card(card_id, source_zone, player) {
            // The face-down price is already an alternative cost (CR 118.9a).
            if grant.constraints.requires_exact_selection() || grant.requires_alternative(&prices) {
                continue;
            }
            if !grant_usage_limit_allows(
                game,
                player,
                grant.permission_identity.as_ref(),
                grant.usage_limit,
            ) {
                continue;
            }
            let method = CastingMethod::FaceDownPlayFrom {
                source: grant.source_id,
                zone: grant.zone,
            };
            if can_cast_with_cost_with_view_for_casting_method(
                &face_game,
                player,
                face_card,
                card_id,
                Some(&cost),
                None,
                &AdditionalCastRequirements::default(),
                &method,
                &face_view,
            ) {
                actions.push(LegalAction::CastSpell {
                    spell_id: card_id,
                    from_zone: grant.zone,
                    casting_method: method,
                });
            }
        }
    }

    let Some(adventure_view) = spell_view_for_split_other_half_cast(game, card) else {
        return Ok(());
    };
    let face_game = crate::grant_registry::proposed_card_face_query(game, &adventure_view)?;
    let face_view = DerivedGameView::new(&face_game);
    let face_card = face_game
        .object(card_id)
        .ok_or(crate::effects::ExecutionError::ObjectNotFound(card_id))?;
    let adventure_play_from_grants =
        face_view.granted_play_from_for_card(card_id, source_zone, player);
    let face_alternatives =
        view.granted_alternative_casts_for_card_view(card_id, &adventure_view, source_zone, player);
    let face_alternative_base = card.alternative_casts.len()
        + view
            .granted_alternative_casts_for_card(card_id, source_zone, player)
            .len();
    for grant in adventure_play_from_grants {
        if grant.constraints.requires_exact_selection() { continue; }
        if !grant_usage_limit_allows(
            game,
            player,
            grant.permission_identity.as_ref(),
            grant.usage_limit,
        ) {
            continue;
        }
        let normal_face_permission = CastingMethod::SplitOtherHalfPlayFrom {
            source: grant.source_id,
            zone: grant.zone,
            use_alternative: None,
        };
        if !grant.requires_alternative(&face_alternatives)
            && can_cast_spell_with_view(
                &face_game,
                player,
                face_card,
                &CastingMethod::PlayFrom {
                    source: grant.source_id,
                    zone: grant.zone,
                    use_alternative: None,
                },
                &face_view,
            )
        {
            actions.push(LegalAction::CastSpell {
                spell_id: card_id,
                from_zone: grant.zone,
                casting_method: normal_face_permission,
            });
        }
        for (offset, alternative) in face_alternatives.iter().enumerate() {
            // Free exile prices have one face-local owner below, including
            // when an independent ordinary PlayFrom permission also exists.
            if matches!(&alternative.method, crate::alternative_cast::AlternativeCastingMethod::FromZone {
                zone: Zone::Exile, total_cost, .. } if total_cost.costs().is_empty()) {
                continue;
            }
            if !grant_usage_limit_allows(
                game,
                player,
                alternative.permission_identity.as_ref(),
                alternative.usage_limit,
            ) {
                continue;
            }
            if alternative.source_id != grant.source_id {
                continue;
            }
            // CR 702.170d: a plotted card (either half of a split card, or
            // its other face) may be cast only by its owner, at sorcery
            // timing, on a later turn than it became plotted. The physical
            // card's validation below cannot resolve this face-local index
            // to the Plot method, so enforce the timing here.
            if alternative.method.prepares_face_up_sorcery()
                && (card.owner != player
                    || !game.is_active_player(player)
                    || !crate::turn::is_sorcery_timing(game)
                    || !game.is_prepared_face_up_by(card_id, player)
                    || !game
                        .plotted_turn(card_id)
                        .is_some_and(|turn| turn < game.turn.turn_number))
            {
                continue;
            }
            let casting_method = CastingMethod::SplitOtherHalfPlayFrom {
                source: grant.source_id,
                zone: grant.zone,
                use_alternative: Some(face_alternative_base + offset),
            };
            if can_cast_spell_with_view(game, player, card, &casting_method, view) {
                actions.push(LegalAction::CastSpell {
                    spell_id: card_id,
                    from_zone: grant.zone,
                    casting_method,
                });
            }
        }
    }
    Ok(())
}

/// "You may cast creature spells from your graveyard using their sneak
/// abilities." (Ninja Teen): a permanent `player` controls lets a matching
/// card they own be cast from `from_zone` with its `keyword` alternative cost,
/// whether that cost is printed or granted (CR 601.2, 702.190a).
pub(crate) fn filtered_alternative_cast_zone_permission(
    game: &GameState,
    player: PlayerId,
    card: &crate::object::Object,
    from_zone: Zone,
    keyword: Option<ironsmith_core::alternative_cast_model::AlternativeCastKeyword>,
    view: &DerivedGameView<'_>,
) -> bool {
    let Some(keyword) = keyword else {
        return false;
    };
    if card.zone != from_zone || card.owner != player {
        return false;
    }
    game.battlefield.iter().any(|&permanent| {
        let Some(permanent_object) = game.object(permanent) else {
            return false;
        };
        if game.controller_of(permanent_object) != player {
            return false;
        }
        let Some(static_abilities) = view.static_abilities_rc(permanent) else {
            return false;
        };
        static_abilities.iter().any(|static_ability| {
            let Some(ironsmith_core::StaticAbilityPayload::AlternativeCastFromZoneForFilter {
                filter,
                zone,
                method,
            }) = static_ability.compiled_model().map(|model| &model.payload)
            else {
                return false;
            };
            if *zone != from_zone || *method != keyword || !static_ability.is_active(game, permanent)
            {
                return false;
            }
            let ctx = game.filter_context_for(player, Some(permanent));
            let mut filter = filter.clone();
            filter.zone = None;
            filter.matches(card, &ctx, game)
        })
    })
}

pub(crate) fn native_alternative_cast_zone_permission(
    game: &GameState, player: PlayerId, card: &crate::object::Object,
    from_zone: Zone, alt_cast: &crate::alternative_cast::AlternativeCastingMethod,
    view: &DerivedGameView<'_>,
) -> bool {
    if card.zone != from_zone || card.owner != player { return false; }
    let Some(chars) = view.calculated_characteristics_arc(card.id) else { return false; };
    chars.abilities.iter().any(|ability| {
            let crate::ability::AbilityKind::Static(ability) = &ability.kind else { return false; };
            matches!(ability.compiled_model().map(|model| &model.payload),
                Some(ironsmith_core::StaticAbilityPayload::NativeAlternativeCastFromZone { zone, method })
                if *zone == from_zone && alt_cast.keyword() == Some(*method))
        }) || (alt_cast.cast_from_zone() != from_zone
            && filtered_alternative_cast_zone_permission(
                game,
                player,
                card,
                from_zone,
                alt_cast.keyword(),
                view,
            ))
}

fn append_native_alternative_cast_actions_for_card_from_zone(
    game: &GameState,
    actions: &mut Vec<LegalAction>,
    player: PlayerId,
    card_id: ObjectId,
    card: &crate::object::Object,
    from_zone: Zone,
    view: &DerivedGameView<'_>,
) {
    if card.alternative_casts.is_empty() { return; }
    // CR 601.3: an ability of this card must still supply its zone permission.
    if from_zone == Zone::Graveyard
        && view.calculated_characteristics_arc(card_id).is_some_and(|c| c.abilities.casting_ability_loss.is_some()) {
        return;
    }
    for (idx, alt_cast) in card.alternative_casts.iter().enumerate() {
        if game.selected_exile_preparation_index(card_id).is_some_and(|selected|selected!=idx) && (alt_cast.exile_preparation().is_some() || alt_cast.prepares_face_down() || alt_cast.prepares_face_up_sorcery()) { continue; }
        let additional_zone_allowed = native_alternative_cast_zone_permission(
            game, player, card, from_zone, alt_cast, view,
        );
        if (alt_cast.cast_from_zone() == from_zone || additional_zone_allowed)
            && can_cast_with_alternative_with_view(game, player, card, alt_cast, view)
        {
            actions.push(LegalAction::CastSpell {
                spell_id: card_id,
                from_zone,
                casting_method: if alt_cast.cast_from_zone() == from_zone {
                    CastingMethod::Alternative(idx)
                } else {
                    CastingMethod::PlayFrom {
                        source: card_id,
                        zone: from_zone,
                        use_alternative: Some(idx),
                    }
                },
            });
        }
    }
}

fn append_graveyard_granted_alternative_cast_actions_for_card(
    game: &GameState,
    actions: &mut Vec<LegalAction>,
    player: PlayerId,
    card_id: ObjectId,
    card: &crate::object::Object,
    view: &DerivedGameView<'_>,
) {
    append_zone_granted_alternative_cast_actions_for_card(
        game,
        actions,
        player,
        card_id,
        card,
        Zone::Graveyard,
        view,
    );
}

/// Granted alternative casts from a public zone: the graveyard, or the top
/// card of the library ("If you cast a spell this way, pay life equal to its
/// mana value rather than pay its mana cost." — Bolas's Citadel).
fn append_zone_granted_alternative_cast_actions_for_card(
    game: &GameState,
    actions: &mut Vec<LegalAction>,
    player: PlayerId,
    card_id: ObjectId,
    card: &crate::object::Object,
    zone: Zone,
    view: &DerivedGameView<'_>,
) {
    if card.is_land() {
        return;
    }
    let granted_casts = view.granted_alternative_casts_for_card(card_id, zone, player);

    let base_alt_idx = card.alternative_casts.len();
    for (offset, grant) in granted_casts.into_iter().enumerate() {
        let method = &grant.method;
        if !grant_usage_limit_allows(
            game,
            player,
            grant.permission_identity.as_ref(),
            grant.usage_limit,
        ) {
            continue;
        }
        // CR 702.35a: a granted madness cost is usable only while the madness
        // trigger resolves, never as an ordinary cast from exile.
        if method.discard_exile_cast_cost().is_some() && !game.madness_cast_is_authorized(card_id, player) {
            continue;
        }
        let requirements = build_requirements_for_method(method);
        let mana_cost = get_mana_cost_for_method(method, card);
        let casting_method = match method {
            // The shorthand uses the printed mana cost. Keep an explicit
            // escape price indexed to its grant for payment on the stack.
            crate::alternative_cast::AlternativeCastingMethod::Escape { exile_count, cost: None, .. } => {
                CastingMethod::GrantedEscape {
                    source: grant.source_id,
                    exile_count: *exile_count,
                }
            }
            crate::alternative_cast::AlternativeCastingMethod::FromZone {
                zone: method_zone,
                ..
            } if *method_zone == zone => CastingMethod::PlayFrom {
                source: grant.source_id,
                zone,
                use_alternative: Some(base_alt_idx + offset),
            },
            // Keep granted flashback indexed here. The GrantedFlashback
            // shorthand rebuilds the printed mana cost, losing the chosen
            // grant's price and any additional costs during announcement.
            _ if method.cast_from_zone() == zone => CastingMethod::PlayFrom {
                source: grant.source_id,
                zone,
                use_alternative: Some(base_alt_idx + offset),
            },
            // A granted keyword cost that is not itself a cast from this zone
            // ("Creature cards in your graveyard have sneak {3}{B}.") needs a
            // separate permission to be used here (CR 601.2).
            _ if filtered_alternative_cast_zone_permission(
                game,
                player,
                card,
                zone,
                method.keyword(),
                view,
            ) =>
            {
                CastingMethod::PlayFrom {
                    source: grant.source_id,
                    zone,
                    use_alternative: Some(base_alt_idx + offset),
                }
            }
            _ => continue,
        };

        // The zero-component zone price intentionally has no mana component.
        // The complete cast calculation supplies an empty base, then adds
        // mandatory mana costs and cost increases instead of skipping them.
        let can_cast = if matches!(method, crate::alternative_cast::AlternativeCastingMethod::FromZone {
            total_cost, .. } if total_cost.costs().is_empty()) {
            can_cast_spell_with_view(game, player, card, &casting_method, view)
        } else {
            can_cast_with_cost_with_view_for_casting_method(
            game,
            player,
            card,
            card_id,
            mana_cost,
            None,
            &requirements,
            &casting_method,
            view,
            )
        };
        if !can_cast {
            continue;
        }
        if requirements.exile_from_graveyard == 0
            && !can_pay_non_mana_cost_sequence_for_cast(game, player, card_id, method.non_mana_costs())
        {
            continue;
        }

        actions.push(LegalAction::CastSpell {
            spell_id: card_id,
            from_zone: zone,
            casting_method,
        });
    }
}

/// A free exile permission authorizes each eligible spell face directly;
/// it need not (and must not) also grant an ordinary-price PlayFrom route.
fn append_exile_granted_other_face_alternative_cast_actions_for_card(
    game: &GameState,
    actions: &mut Vec<LegalAction>,
    player: PlayerId,
    card_id: ObjectId,
    card: &crate::object::Object,
    view: &DerivedGameView<'_>,
) -> Result<(), crate::effects::ExecutionError> {
    let Some(face) = spell_view_for_split_other_half_cast(game, card) else {
        return Ok(());
    };
    // Preserve discovery failures for the selected face before publishing any
    // actions, including filters which perform object-ID characteristic reads.
    let face_game = crate::grant_registry::proposed_card_face_query(game, &face)?;
    let face_view = DerivedGameView::new(&face_game);
    let face_card = face_game.object(card_id)
        .ok_or(crate::effects::ExecutionError::ObjectNotFound(card_id))?;
    let grants = face_view.granted_alternative_casts_for_card(card_id, Zone::Exile, player);
    let base_alt_idx = card.alternative_casts.len()
        + view.granted_alternative_casts_for_card(card_id, Zone::Exile, player).len();
    for (offset, grant) in grants.into_iter().enumerate() {
        let free_exile_cast = matches!(&grant.method, crate::alternative_cast::AlternativeCastingMethod::FromZone {
            zone: Zone::Exile, total_cost, .. } if total_cost.costs().is_empty())
            // CR 702.170d: a plotted card is cast without paying its mana cost.
            || matches!(&grant.method, crate::alternative_cast::AlternativeCastingMethod::Plot { cost }
                if cost.is_empty())
            // CR 702.143a: a foretold card's other face, for its own reduced
            // foretell cost (`GameState::foretold_face_cast_permission`).
            || matches!(&grant.method, crate::alternative_cast::AlternativeCastingMethod::Foretell { .. });
        if !free_exile_cast
            || !grant_usage_limit_allows(game, player, grant.permission_identity.as_ref(), grant.usage_limit)
        {
            continue;
        }
        let casting_method = CastingMethod::SplitOtherHalfPlayFrom {
            source: grant.source_id,
            zone: Zone::Exile,
            use_alternative: Some(base_alt_idx + offset),
        };
        // Validation runs on the already selected face, so use its local
        // alternative index. The published action retains the original
        // card's combined front/other-face index expected by announcement.
        let face_method = CastingMethod::PlayFrom {
            source: grant.source_id,
            zone: Zone::Exile,
            use_alternative: Some(face_card.alternative_casts.len() + offset),
        };
        if !can_cast_spell_with_view(&face_game, player, face_card, &face_method, &face_view)
            || !can_pay_non_mana_cost_sequence_for_cast(&face_game, player, face_card.id, grant.method.non_mana_costs())
        {
            continue;
        }
        let action = LegalAction::CastSpell {
            spell_id: card_id,
            from_zone: Zone::Exile,
            casting_method,
        };
        if !actions.contains(&action) {
            actions.push(action);
        }
    }
    Ok(())
}

/// CR 715.3a / 601.3: a zone price granted to "spells" (Bolas's Citadel's
/// top-of-library life price, graveyard flashback grants) also applies when
/// the Adventure half is the proposed spell; index space matches
/// `resolve_play_from_alternative_grant` (front grants, then this face's).
fn append_graveyard_granted_adventure_alternative_cast_actions_for_card(
    game: &GameState,
    actions: &mut Vec<LegalAction>,
    player: PlayerId,
    card_id: ObjectId,
    card: &crate::object::Object,
    zone: Zone,
    view: &DerivedGameView<'_>,
) {
    let Some(adventure_view) = spell_view_for_split_other_half_cast(game, card) else {
        return;
    };
    let front_granted_count = view
        .granted_alternative_casts_for_card(card_id, zone, player)
        .len();
    let granted_casts = view.granted_alternative_casts_for_card_view(
        card_id,
        &adventure_view,
        zone,
        player,
    );

    let base_alt_idx = card.alternative_casts.len() + front_granted_count;
    for (offset, grant) in granted_casts.into_iter().enumerate() {
        let method = &grant.method;
        if method.cast_from_zone() != zone
            || !grant_usage_limit_allows(
                game,
                player,
                grant.permission_identity.as_ref(),
                grant.usage_limit,
            )
        {
            continue;
        }

        let requirements = build_requirements_for_method(method);
        let mana_cost = get_mana_cost_for_method(method, &adventure_view);
        let casting_method = CastingMethod::SplitOtherHalfPlayFrom {
            source: grant.source_id,
            zone,
            use_alternative: Some(base_alt_idx + offset),
        };
        if !can_cast_with_cost_with_view_for_casting_method(
            game,
            player,
            &adventure_view,
            card_id,
            mana_cost,
            adventure_view
                .spell_effect
                .as_deref()
                .map(|program| &**program),
            &requirements,
            &casting_method,
            view,
        ) {
            continue;
        }
        if !can_pay_non_mana_cost_sequence_for_cast(game, player, card_id, method.non_mana_costs())
        {
            continue;
        }

        let action = LegalAction::CastSpell {
            spell_id: card_id,
            from_zone: zone,
            casting_method,
        };
        if !actions.contains(&action) {
            actions.push(action);
        }
    }
}

fn append_hand_granted_alternative_cast_actions_for_card(
    game: &GameState,
    actions: &mut Vec<LegalAction>,
    player: PlayerId,
    card_id: ObjectId,
    card: &crate::object::Object,
    view: &DerivedGameView<'_>,
) {
    if card.is_land() {
        return;
    }

    let granted_casts = view.granted_alternative_casts_for_card(card_id, Zone::Hand, player);
    let base_alt_idx = card.alternative_casts.len();

    for (offset, grant) in granted_casts.iter().enumerate() {
        if grant.method.cast_from_zone() != Zone::Hand
            || !grant_usage_limit_allows(
                game,
                player,
                grant.permission_identity.as_ref(),
                grant.usage_limit,
            )
            || !can_cast_with_alternative_from_hand_with_view(
                game,
                player,
                card,
                card_id,
                &grant.method,
                view,
            )
        {
            continue;
        }

        actions.push(LegalAction::CastSpell {
            spell_id: card_id,
            from_zone: Zone::Hand,
            casting_method: CastingMethod::PlayFrom {
                source: grant.source_id,
                zone: Zone::Hand,
                use_alternative: Some(base_alt_idx + offset),
            },
        });
    }
}

fn append_cast_actions_from_zone_for_card(
    game: &GameState,
    actions: &mut Vec<LegalAction>,
    player: PlayerId,
    card_id: ObjectId,
    card: &crate::object::Object,
    from_zone: Zone,
    view: &DerivedGameView<'_>,
    zone_has_active_grants: bool,
) -> Result<(), crate::effects::ExecutionError> {
    if crate::alternative_cast::blind_play::requires_opening(game, card_id, player) {
        append_blind_exile_intents(game, actions, player, card_id, view)?;
        return Ok(());
    }
    append_native_alternative_cast_actions_for_card_from_zone(
        game, actions, player, card_id, card, from_zone, view,
    );
    if zone_has_active_grants && from_zone == Zone::Graveyard {
        append_graveyard_granted_alternative_cast_actions_for_card(
            game, actions, player, card_id, card, view,
        );
        append_graveyard_granted_adventure_alternative_cast_actions_for_card(
            game, actions, player, card_id, card, Zone::Graveyard, view,
        );
    }
    if from_zone == Zone::Exile
        && ((zone_has_active_grants && view.card_may_have_active_grants_in_zone(player, from_zone, card))
            || game
                .plotted_cast_permission(card_id, from_zone, player)
                .is_some())
    {
        append_zone_granted_alternative_cast_actions_for_card(
            game, actions, player, card_id, card, from_zone, view,
        );
    }
    if zone_has_active_grants && from_zone == Zone::Library {
        // Only the top card reaches this path (see `add_library_cast_actions`).
        append_zone_granted_alternative_cast_actions_for_card(
            game,
            actions,
            player,
            card_id,
            card,
            Zone::Library,
            view,
        );
        append_graveyard_granted_adventure_alternative_cast_actions_for_card(
            game, actions, player, card_id, card, Zone::Library, view,
        );
    }
    // A nonselected linked face can authorize its own cast from this zone.
    // Its static permission is absent from the physical front's registry, so
    // the global front-face grant precheck cannot suppress the proposed-face
    // query. That query still proves the selected face's exact permission.
    let card_may_have_grants =
        zone_has_active_grants && view.card_may_have_active_grants_in_zone(player, from_zone, card);
    if card_may_have_grants || spell_view_for_split_other_half_cast(game, card).is_some() {
        append_granted_play_from_actions_for_card(
            game, actions, player, card_id, card, from_zone, view,
        )?;
        if from_zone == Zone::Exile {
            append_exile_granted_other_face_alternative_cast_actions_for_card(
                game, actions, player, card_id, card, view,
            )?;
        }
    } else if from_zone == Zone::Exile
        && game.plotted_cast_permission(card_id, from_zone, player).is_some()
    {
        // CR 702.170d / 715.3: a plotted card may be cast as either of its
        // spell faces (an Adventure half included) without paying its mana cost.
        append_exile_granted_other_face_alternative_cast_actions_for_card(
            game, actions, player, card_id, card, view,
        )?;
    }
    Ok(())
}

/// CR 712.12: offer the back face of a land//land modal DFC as its own land
/// play, alongside the front-face `PlayLand`.
fn push_back_face_land_play_action(
    game: &GameState,
    actions: &mut Vec<LegalAction>,
    player: PlayerId,
    card_id: ObjectId,
    card: &crate::object::Object,
) -> Result<(), crate::effects::ExecutionError> {
    if crate::decision::linked_back_face_land_definition(game, card).is_none() {
        return Ok(());
    }
    let action = SpecialAction::PlayLandBackFace { card_id };
    if special_action_is_legal(crate::special_actions::can_perform_check(
        &action, game, player,
    ))? {
        actions.push(LegalAction::PlayLandBackFace { land_id: card_id });
    }
    Ok(())
}

fn append_granted_land_play_actions_from_public_zone(
    game: &GameState,
    actions: &mut Vec<LegalAction>,
    player: PlayerId,
    zone: Zone,
    _view: &DerivedGameView<'_>,
) -> Result<(), crate::effects::ExecutionError> {
    for card_id in game.zone_ids(zone) {
        if crate::game_loop::turn_deadline_exceeded() {
            return Ok(());
        }
        if !requested_action_source(card_id) {
            continue;
        }
        let Some(card) = game.object(card_id) else {
            continue;
        };
        if crate::alternative_cast::blind_play::requires_opening(game, card_id, player) { continue; }
        if !card.is_land()
            && crate::decision::linked_other_face_land_definition(game, card).is_none()
        {
            continue;
        }
        // The authoritative owner evaluates the chosen land face. Filtering
        // only the front card here hides legal subtype-qualified MDFC backs.
        let action = SpecialAction::PlayLand { card_id };
        if special_action_is_legal(crate::special_actions::can_perform_check(
            &action, game, player,
        ))? {
            actions.push(LegalAction::PlayLand { land_id: card_id });
        }
        push_back_face_land_play_action(game, actions, player, card_id, card)?;
    }
    Ok(())
}

fn append_adventure_exiled_land_play_actions(
    game: &GameState,
    actions: &mut Vec<LegalAction>,
    player: PlayerId,
) -> Result<(), crate::effects::ExecutionError> {
    for &card_id in &game.exile {
        if crate::game_loop::turn_deadline_exceeded() {
            return Ok(());
        }
        if !requested_action_source(card_id) {
            continue;
        }
        let Some(card) = game.object(card_id) else {
            continue;
        };
        if crate::alternative_cast::blind_play::requires_opening(game, card_id, player) { continue; }
        if game.adventure_exiled_player(card_id) != Some(player) || !card.is_land() {
            continue;
        }

        let action = SpecialAction::PlayLand { card_id };
        if special_action_is_legal(crate::special_actions::can_perform_check(
            &action, game, player,
        ))? {
            actions.push(LegalAction::PlayLand { land_id: card_id });
        }
        push_back_face_land_play_action(game, actions, player, card_id, card)?;
    }
    Ok(())
}

/// Compute legal actions for a player who has priority.
///
/// This validates each potential action by testing it against the actual game rules.
/// Only actions that would succeed are included in the result.
fn build_hand_summaries<'a>(game: &'a GameState, hand: &[ObjectId]) -> Vec<HandCardSummary<'a>> {
    hand.iter()
        .filter_map(|&card_id| {
            let card = game.object(card_id)?;
            let has_hand_special_actions = card.alternative_casts.iter().any(|method| {
                crate::alternative_cast::hand_special_action(method, card_id, Some(0)).is_some()
            });
            let has_hand_native_alternatives = card
                .alternative_casts
                .iter()
                .any(|method| method.cast_from_zone() == Zone::Hand);
            let has_split_other_half = spell_has_castable_linked_other_half(game, card);
            Some(HandCardSummary {
                card_id,
                card,
                is_land: card.is_land(),
                has_normal_mana_cost: card.mana_cost.is_some(),
                has_hand_special_actions,
                can_cast_face_down: spell_can_be_cast_face_down(game, card),
                has_split_other_half,
                has_fuse: card.can_combine_split_halves()
                    && card.linked_face_layout == crate::card::LinkedFaceLayout::Split,
                has_hand_native_alternatives,
            })
        })
        .collect()
}

fn collect_controlled_battlefield(game: &GameState, player: PlayerId) -> Vec<ObjectId> {
    game.battlefield
        .iter()
        .copied()
        .filter(|&id| {
            game.object(id)
                .is_some_and(|object| game.controller_of(object) == player)
        })
        .collect()
}

fn add_land_actions(
    game: &GameState,
    actions: &mut Vec<LegalAction>,
    player: PlayerId,
    hand_summaries: &[HandCardSummary<'_>],
    graveyard_has_active_grants: bool,
    exile_has_active_grants: bool,
    library_has_active_grants: bool,
    view: &DerivedGameView<'_>,
) -> Result<(), crate::effects::ExecutionError> {
    use crate::special_actions::{SpecialAction, can_perform_check};

    for summary in hand_summaries {
        if summary.is_land
            || crate::decision::linked_other_face_land_definition(game, summary.card).is_some()
        {
            let action = SpecialAction::PlayLand {
                card_id: summary.card_id,
            };
            if special_action_is_legal(can_perform_check(&action, game, player))? {
                actions.push(LegalAction::PlayLand {
                    land_id: summary.card_id,
                });
            }
            push_back_face_land_play_action(game, actions, player, summary.card_id, summary.card)?;
        }
    }
    if graveyard_has_active_grants {
        append_granted_land_play_actions_from_public_zone(
            game,
            actions,
            player,
            Zone::Graveyard,
            view,
        )?;
    }
    if exile_has_active_grants {
        append_granted_land_play_actions_from_public_zone(
            game,
            actions,
            player,
            Zone::Exile,
            view,
        )?;
    } else {
        // The public-zone scan already checks every land, including Adventures.
        append_adventure_exiled_land_play_actions(game, actions, player)?;
    }
    if library_has_active_grants
        && let Some(card_id) = game
            .player(player)
            .and_then(|player_obj| player_obj.library.last().copied())
        && requested_action_source(card_id)
        && let Some(card) = game.object(card_id)
        && (card.is_land()
            || crate::decision::linked_other_face_land_definition(game, card).is_some())
    {
        let action = SpecialAction::PlayLand { card_id };
        if special_action_is_legal(can_perform_check(&action, game, player))? {
            actions.push(LegalAction::PlayLand { land_id: card_id });
        }
        push_back_face_land_play_action(game, actions, player, card_id, card)?;
    }
    for card_id in other_players_granted_hand_cards(game, player) {
        let Some(card) = game.object(card_id) else {
            continue;
        };
        if !requested_action_source(card_id)
            || (!card.is_land()
                && crate::decision::linked_other_face_land_definition(game, card).is_none())
        {
            continue;
        }
        let action = SpecialAction::PlayLand { card_id };
        if special_action_is_legal(can_perform_check(&action, game, player))? {
            actions.push(LegalAction::PlayLand { land_id: card_id });
        }
        push_back_face_land_play_action(game, actions, player, card_id, card)?;
    }
    if library_has_active_grants {
        for card_id in other_players_granted_library_tops(game, player) {
            let Some(card) = game.object(card_id) else {
                continue;
            };
            if !requested_action_source(card_id)
                || (!card.is_land()
                    && crate::decision::linked_other_face_land_definition(game, card).is_none())
            {
                continue;
            }
            let action = SpecialAction::PlayLand { card_id };
            if special_action_is_legal(can_perform_check(&action, game, player))? {
                actions.push(LegalAction::PlayLand { land_id: card_id });
            }
            push_back_face_land_play_action(game, actions, player, card_id, card)?;
        }
    }
    Ok(())
}

fn add_hand_normal_cast_actions(
    actions: &mut Vec<LegalAction>,
    hand_summaries: &[HandCardSummary<'_>],
    cast_ctx: &CastLegalityContext<'_>,
) {
    for summary in hand_summaries {
        if summary.is_land || !summary.has_normal_mana_cost {
            continue;
        }
        let can_cast_normal =
            can_cast_spell_with_context(summary.card, &CastingMethod::Normal, cast_ctx);
        if can_cast_normal {
            actions.push(LegalAction::CastSpell {
                spell_id: summary.card_id,
                from_zone: Zone::Hand,
                casting_method: CastingMethod::Normal,
            });
        }
    }
}

fn add_hand_special_actions(
    game: &GameState,
    actions: &mut Vec<LegalAction>,
    player: PlayerId,
    hand_summaries: &[HandCardSummary<'_>],
    hand_has_active_grants: bool,
) -> Result<(), crate::effects::ExecutionError> {
    for summary in hand_summaries {
        // A granted special-action keyword ("Each nonland card in your hand
        // without foretell has foretell", Dream Devourer) offers the same
        // hand action as a printed one.
        let materialized_grants=if hand_has_active_grants {
            game.effect_store.grant_registry.granted_alternative_casts_for_card(game,summary.card_id,Zone::Hand,player)
        }else{Vec::new()};
        for (index,granted) in materialized_grants.iter().enumerate() {
            let Some(preparation)=granted.method.exile_preparation()else{continue;};
            let Some(identity)=granted.permission_identity.clone()else{continue;};
            let action=crate::special_actions::SpecialAction::PrepareGrantedExile {card_id:summary.card_id,
                grant:crate::alternative_cast::GrantSelection{identity,source:granted.source_id,index},preparation:preparation.clone()};
            match crate::special_actions::can_perform_check(&action,game,player) {
                Ok(())=>actions.push(LegalAction::SpecialAction(action)),
                Err(crate::special_actions::ActionError::ExecutionFailure{error,..})=>return Err(error),Err(_)=>{}
            }
        }
        let granted:Vec<_>=materialized_grants.into_iter().filter(|grant|grant.method.exile_preparation().is_none()).map(|grant|grant.method).collect();
        if !summary.has_any_hand_special_action() && granted.is_empty() {
            continue;
        }
        let mut offered = Vec::new();
        for (index, method) in summary.card.alternative_casts.iter().chain(granted.iter()).enumerate() {
            let Some(action) =
                crate::alternative_cast::hand_special_action(method, summary.card_id, (index < summary.card.alternative_casts.len()).then_some(index))
            else {
                continue;
            };
            if offered.contains(&action) { continue; }
            match crate::special_actions::can_perform_check(&action, game, player) {
                Ok(()) => {
                    offered.push(action.clone());
                    actions.push(LegalAction::SpecialAction(action));
                }
                Err(crate::special_actions::ActionError::ExecutionFailure { error, .. }) => return Err(error),
                Err(_) => {}
            }
        }
    }
    Ok(())
}

/// "You may cast this spell from the battlefield for {1}{U} rather than pay
/// its mana cost.": a permanent its player controls is cast from the
/// battlefield (it becomes a new object on the stack, CR 400.7), whether the
/// price is printed on it or granted to it.
fn battlefield_cast_permission_is_live(
    game: &GameState,
    card_id: ObjectId,
    card: &crate::object::Object,
) -> bool {
    let is_marker = |ability: &crate::ability::Ability| matches!(&ability.kind,
        crate::ability::AbilityKind::Static(static_ability)
            if matches!(static_ability.compiled_model().map(|model| &model.payload),
                Some(ironsmith_core::StaticAbilityPayload::BattlefieldCastPermission { .. })));
    // A later named-payment attribution may rename the method; the marker
    // is the printed permission itself, whatever its price is called.
    match game.calculated_characteristics(card_id) {
        Some(characteristics) => characteristics.abilities.iter().any(is_marker),
        None => card.abilities.iter().any(is_marker),
    }
}

fn add_battlefield_cast_actions(
    game: &GameState,
    actions: &mut Vec<LegalAction>,
    player: PlayerId,
    view: &DerivedGameView<'_>,
) {
    let has_grants = view.player_has_active_grants_for_zone(player, Zone::Battlefield);
    for card_id in game.zone_ids(Zone::Battlefield) {
        if crate::game_loop::turn_deadline_exceeded() {
            return;
        }
        if !requested_action_source(card_id) {
            continue;
        }
        let Some(card) = game.object(card_id) else { continue; };
        if game.controller_of(card) != player || game.is_phased_out(card_id) {
            continue;
        }
        let native = card.alternative_casts.iter().any(|method| method.cast_from_zone() == Zone::Battlefield);
        if !native && !has_grants {
            continue;
        }
        if native {
            for (idx, method) in card.alternative_casts.iter().enumerate() {
                if method.cast_from_zone() != Zone::Battlefield {
                    continue;
                }
                if named_price_is_prohibited(game, player, card, method.name()) {
                    continue;
                }
                // The printed permission is an ability of the permanent: it
                // exists only while that live ability does (CR 613.1f).
                if !battlefield_cast_permission_is_live(game, card_id, card) {
                    continue;
                }
                if can_cast_with_alternative_with_view(game, player, card, method, view) {
                    actions.push(LegalAction::CastSpell {
                        spell_id: card_id,
                        from_zone: Zone::Battlefield,
                        casting_method: CastingMethod::Alternative(idx),
                    });
                }
            }
        }
        if has_grants {
            let start = actions.len();
            append_zone_granted_alternative_cast_actions_for_card(
                game, actions, player, card_id, card, Zone::Battlefield, view,
            );
            let granted = view.granted_alternative_casts_for_card(card_id, Zone::Battlefield, player);
            let base = card.alternative_casts.len();
            let mut index = start;
            while index < actions.len() {
                let prohibited = matches!(&actions[index], LegalAction::CastSpell {
                    casting_method: CastingMethod::PlayFrom { use_alternative: Some(alt), .. }, ..
                } if alt.checked_sub(base).and_then(|offset| granted.get(offset))
                    .is_some_and(|grant| named_price_is_prohibited(game, player, card, grant.method.name())));
                if prohibited { actions.remove(index); } else { index += 1; }
            }
        }
    }
}

/// "Creatures you control can't be cast using \"relocate\"": a cast
/// prohibition naming one price blocks only that selected price (CR 601.3).
fn named_price_is_prohibited(
    game: &GameState,
    player: PlayerId,
    card: &crate::object::Object,
    price_name: &str,
) -> bool {
    let marker = format!("using {}", price_name.trim().to_ascii_lowercase());
    game.effect_store.cant_effects.cast_filters_for_player(player).is_some_and(|filters| {
        filters.iter().any(|restriction| {
            if !restriction.filter.ability_markers.iter().any(|existing| existing.eq_ignore_ascii_case(&marker)) {
                return false;
            }
            let mut filter = restriction.filter.clone();
            filter.ability_markers.retain(|existing| !existing.eq_ignore_ascii_case(&marker));
            let ctx = game.filter_context_for(restriction.controller.unwrap_or(player), restriction.source);
            filter.matches(card, &ctx, game)
        })
    })
}

fn add_graveyard_cast_actions(
    game: &GameState,
    actions: &mut Vec<LegalAction>,
    player: PlayerId,
    graveyard: &[ObjectId],
    view: &DerivedGameView<'_>,
    graveyard_has_active_grants: bool,
) -> Result<(), crate::effects::ExecutionError> {
    for &card_id in graveyard {
        if crate::game_loop::turn_deadline_exceeded() {
            return Ok(());
        }
        if let Some(card) = game.object(card_id) {
            append_cast_actions_from_zone_for_card(
                game,
                actions,
                player,
                card_id,
                card,
                Zone::Graveyard,
                view,
                graveyard_has_active_grants,
            )?;
        }
    }
    Ok(())
}

fn add_library_cast_actions(
    game: &GameState,
    actions: &mut Vec<LegalAction>,
    player: PlayerId,
    view: &DerivedGameView<'_>,
    library_has_active_grants: bool,
) -> Result<(), crate::effects::ExecutionError> {
    if !library_has_active_grants {
        return Ok(());
    }
    if let Some(card_id) = game
        .player(player)
        .and_then(|player_obj| player_obj.library.last().copied())
        && requested_action_source(card_id)
        && let Some(card) = game.object(card_id)
    {
        append_cast_actions_from_zone_for_card(
            game,
            actions,
            player,
            card_id,
            card,
            Zone::Library,
            view,
            true,
        )?;
    }
    // A resolved permission can name another player's library top ("you may
    // play the top card of their library"); only a grant to this player that
    // covers that exact top opens it.
    for card_id in other_players_granted_library_tops(game, player) {
        if crate::game_loop::turn_deadline_exceeded() {
            return Ok(());
        }
        if !requested_action_source(card_id) {
            continue;
        }
        let Some(card) = game.object(card_id) else {
            continue;
        };
        append_cast_actions_from_zone_for_card(
            game,
            actions,
            player,
            card_id,
            card,
            Zone::Library,
            view,
            true,
        )?;
    }
    Ok(())
}

/// Cards in other players' hands that a resolving permission to `player`
/// covers ("You may play lands and cast spells from that player's hand this
/// turn", Sen Triplets). Such a permission is granted only alongside a
/// public reveal of that hand, so the covered cards are public information.
fn other_players_granted_hand_cards(game: &GameState, player: PlayerId) -> Vec<ObjectId> {
    if !game.effect_store.grant_registry.grants.iter().any(|grant| {
        grant.zone == Zone::Hand
            && grant.player == player
            && matches!(grant.grantable, crate::grant::Grantable::PlayFrom)
    }) {
        return Vec::new();
    }
    game.players
        .iter()
        .filter(|other| other.id != player)
        .flat_map(|other| other.hand.iter().copied())
        .filter(|&card_id| {
            !game
                .effect_store
                .grant_registry
                .granted_play_from_for_card(game, card_id, Zone::Hand, player)
                .is_empty()
        })
        .collect()
}

/// Other players' current library tops that a grant to `player` covers.
fn other_players_granted_library_tops(game: &GameState, player: PlayerId) -> Vec<ObjectId> {
    game.players
        .iter()
        .filter(|other| other.id != player)
        .filter_map(|other| other.library.last().copied())
        .filter(|&card_id| {
            !game
                .effect_store
                .grant_registry
                .get_grants_for_card(game, card_id, Zone::Library, player)
                .is_empty()
        })
        .collect()
}

/// Native exile designations authorize this exact card/copy for one player.
/// They allow its normal face, never arbitrary cards or its Adventure again.
pub(crate) fn native_exile_normal_cast_origin(
    game: &GameState,
    player: PlayerId,
    card_id: ObjectId,
) -> bool {
    game.object(card_id).is_some_and(|card| {
        card.zone == Zone::Exile
            && (game.adventure_exiled_player(card_id) == Some(player)
                || (game.is_prepared_spell_copy(card_id)
                    && prepared_copy_caster(game, card_id, card) == player))
    })
}

/// CR 722.3c: the prepared permanent's current controller may cast its
/// prepare spell copy.
fn prepared_copy_caster(
    game: &GameState,
    copy_id: ObjectId,
    copy: &crate::object::Object,
) -> PlayerId {
    game.prepared_spell_source(copy_id)
        .and_then(|source| game.object(source))
        .map(|source| game.controller_of(source))
        .unwrap_or_else(|| game.controller_of(copy))
}

fn add_exile_cast_actions(
    game: &GameState,
    actions: &mut Vec<LegalAction>,
    player: PlayerId,
    view: &DerivedGameView<'_>,
    exile_has_active_grants: bool,
) -> Result<(), crate::effects::ExecutionError> {
    for &card_id in &game.exile {
        if crate::game_loop::turn_deadline_exceeded() {
            return Ok(());
        }
        if !requested_action_source(card_id) {
            continue;
        }
        let Some(card) = game.object(card_id) else {
            continue;
        };
        if crate::alternative_cast::blind_play::requires_opening(game, card_id, player) {
            append_blind_exile_intents(game, actions, player, card_id, view)?;
            continue;
        }
        // CR 406.3b: a player allowed to look at a face-down exiled card may
        // cast it under a permission for spells with certain qualities when
        // the resulting spell has them; test the face that would be cast.
        let inspected_face_up = if game.is_face_down(card_id)
            && game.can_player_look_at_face_down_exiled_card(card_id, player)
            && (view.card_may_have_active_grants_in_zone(player, Zone::Exile, card)
                || native_exile_normal_cast_origin(game, player, card_id)
                || card.alternative_casts.iter().any(|m| m.cast_from_zone() == Zone::Exile))
        {
            game.hypothetical_face_up(card_id)
                .map_err(crate::effects::ExecutionError::ContinuousDiscovery)?
        } else {
            None
        };
        if let Some(face_up) = &inspected_face_up
            && let Some(face_up_card) = face_up.object(card_id)
        {
            let face_up_view = DerivedGameView::new(face_up);
            append_cast_actions_from_zone_for_card(
                face_up,
                actions,
                player,
                card_id,
                face_up_card,
                Zone::Exile,
                &face_up_view,
                exile_has_active_grants,
            )?;
        } else {
            append_cast_actions_from_zone_for_card(
                game,
                actions,
                player,
                card_id,
                card,
                Zone::Exile,
                view,
                exile_has_active_grants,
            )?;
        }
        // A prepare spell copy waits in exile for exactly one caster: whoever
        // controls the prepared permanent right now.
        // CR 715.3d: the Adventure spell's controller may cast the card.
        if native_exile_normal_cast_origin(game, player, card_id)
            && can_cast_spell_with_view(game, player, card, &CastingMethod::Normal, view)
        {
            actions.push(LegalAction::CastSpell {
                spell_id: card_id,
                from_zone: Zone::Exile,
                casting_method: CastingMethod::Normal,
            });
        }
    }
    Ok(())
}

fn add_hand_alternative_cast_actions(
    game: &GameState,
    actions: &mut Vec<LegalAction>,
    player: PlayerId,
    hand_summaries: &[HandCardSummary<'_>],
    hand_has_active_grants: bool,
    view: &DerivedGameView<'_>,
    cast_ctx: &CastLegalityContext<'_>,
) {
    for summary in hand_summaries {
        if crate::game_loop::turn_deadline_exceeded() {
            return;
        }
        if !summary.has_any_alternative_branch(hand_has_active_grants) {
            continue;
        }
        // Granted prices (including no mana cost) get the first payment-search
        // budget, before native alternatives and the printed mana cost.
        if hand_has_active_grants {
            append_hand_granted_alternative_cast_actions_for_card(
                game,
                actions,
                player,
                summary.card_id,
                summary.card,
                view,
            );
            if summary.has_split_other_half {
                append_graveyard_granted_adventure_alternative_cast_actions_for_card(
                    game, actions, player, summary.card_id, summary.card, Zone::Hand, view,
                );
            }
        }
        if summary.can_cast_face_down
            && can_cast_spell_with_context(summary.card, &CastingMethod::FaceDown, cast_ctx)
        {
            actions.push(LegalAction::CastSpell {
                spell_id: summary.card_id,
                from_zone: Zone::Hand,
                casting_method: CastingMethod::FaceDown,
            });
        }
        if summary.has_split_other_half
            && can_cast_spell_with_context(summary.card, &CastingMethod::SplitOtherHalf, cast_ctx)
        {
            actions.push(LegalAction::CastSpell {
                spell_id: summary.card_id,
                from_zone: Zone::Hand,
                casting_method: CastingMethod::SplitOtherHalf,
            });
        }
        // CR 118.6 / 702.102: a fused split spell's total cost includes both
        // halves' mana costs; a half with no mana cost makes it unpayable.
        if summary.has_split_other_half
            && summary.has_fuse
            && summary.card.mana_cost_owned().is_some()
            && super::mana::linked_face_definition(cast_ctx.game, summary.card)
                .is_some_and(|other| other.card.mana_cost.is_some())
            && can_cast_spell_with_context(summary.card, &CastingMethod::Fuse, cast_ctx)
        {
            actions.push(LegalAction::CastSpell {
                spell_id: summary.card_id,
                from_zone: Zone::Hand,
                casting_method: CastingMethod::Fuse,
            });
        }
        if summary.has_hand_native_alternatives {
            for (idx, alt_cast) in summary.card.alternative_casts.iter().enumerate() {
                if alt_cast.cast_from_zone() == Zone::Hand
                    && can_cast_with_alternative_from_hand_with_context(
                        summary.card,
                        summary.card_id,
                        alt_cast,
                        cast_ctx,
                    )
                {
                    actions.push(LegalAction::CastSpell {
                        spell_id: summary.card_id,
                        from_zone: Zone::Hand,
                        casting_method: CastingMethod::Alternative(idx),
                    });
                }
            }
        }
    }
}

fn special_action_is_legal(
    result: Result<(), crate::special_actions::ActionError>,
) -> Result<bool, crate::effects::ExecutionError> {
    match result {
        Ok(()) => Ok(true),
        Err(crate::special_actions::ActionError::ExecutionFailure { error, .. }) => Err(error),
        Err(_) => Ok(false),
    }
}

fn add_battlefield_special_actions(
    game: &GameState,
    actions: &mut Vec<LegalAction>,
    player: PlayerId,
    controlled_battlefield: &[ObjectId],
) -> Result<(), crate::effects::ExecutionError> {
    use crate::special_actions::{SpecialAction, can_perform_check};

    // Ignore-effect permissions may be usable by a player who does not
    // control the source. Scan every battlefield source before the ordinary
    // controlled-permanent pass so those special actions remain visible.
    for &source_id in &game.battlefield {
        if !requested_action_source(source_id) {
            continue;
        }
        let Some(source) = game.object(source_id) else {
            continue;
        };
        for (ability_index, ability) in source.abilities.iter().enumerate() {
            let crate::ability::AbilityKind::Static(static_ability) = &ability.kind else {
                continue;
            };
            let action = match static_ability.id() {
                crate::static_abilities::StaticAbilityId::AttachedControllerMaySacrificePermanentToIgnoreSourceEffectUntilEndOfTurn
                | crate::static_abilities::StaticAbilityId::AttachedControllerMayPayCostToIgnoreSourceEffectUntilEndOfTurn => {
                    SpecialAction::IgnoreAttachedRestriction {
                        source_id,
                        ability_index,
                    }
                }
                _ => continue,
            };
            if special_action_is_legal(can_perform_check(&action, game, player))? {
                actions.push(LegalAction::SpecialAction(action));
            }
        }
        // CR 116.2d: an ignore-this-effect permission is a current static
        // ability, so granted copies count and removed ones don't.
        let current = game.current_characteristics_shared(source_id);
        let abilities = current.as_ref().map_or(&source.abilities[..], |chars| chars.abilities.as_slice());
        for (ability_index, ability) in abilities.iter().enumerate() {
            let crate::ability::AbilityKind::Static(static_ability) = &ability.kind else {
                continue;
            };
            if !matches!(
                static_ability.id(),
                crate::static_abilities::StaticAbilityId::AnyPlayerMayPayManaToIgnoreSourceEffectUntilEndOfTurn
                    | crate::static_abilities::StaticAbilityId::PlayerMaySacrificePermanentToIgnoreSourceEffectUntilEndOfTurn
            ) {
                continue;
            }
            let action = SpecialAction::IgnoreSourceEffect {
                source_id,
                ability_index,
            };
            if special_action_is_legal(can_perform_check(&action, game, player))? {
                actions.push(LegalAction::SpecialAction(action));
            }
        }
    }

    for &perm_id in controlled_battlefield {
        if game.is_face_down(perm_id) {
            for method in crate::special_actions::available_turn_face_up_methods(game, perm_id)
                .map_err(crate::effects::ExecutionError::ContinuousDiscovery)?
            {
                let action = SpecialAction::TurnFaceUp {
                    permanent_id: perm_id,
                    method,
                };
                if special_action_is_legal(can_perform_check(&action, game, player))? {
                    actions.push(LegalAction::TurnFaceUp {
                        creature_id: perm_id,
                        method,
                    });
                }
            }
        }
        // CR 709.5e: each locked door is its own unlock option (both doors
        // are locked when the Room entered with neither unlocked).
        for door in crate::special_actions::locked_room_doors(game, perm_id) {
            let unlock_action = SpecialAction::UnlockRoomDoor {
                room_id: perm_id,
                door,
            };
            if special_action_is_legal(can_perform_check(&unlock_action, game, player))? {
                actions.push(LegalAction::SpecialAction(unlock_action));
            }
        }
    }

    Ok(())
}

fn add_battlefield_actions(
    game: &GameState,
    actions: &mut Vec<LegalAction>,
    player: PlayerId,
    view: &DerivedGameView<'_>,
    battlefield_ability_ctx: &BattlefieldAbilityContext,
) -> Result<(), crate::effects::ExecutionError> {
    let simple_mana_analysis = view.simple_battlefield_mana_analysis(player);
    for &perm_id in simple_mana_analysis.relevant_source_ids() {
        if crate::game_loop::turn_deadline_exceeded() {
            return Ok(());
        }
        if !requested_action_source(perm_id) {
            continue;
        }
        // A complete simple menu already validated these slots against
        // this view. Preserve their published order and avoid a second
        // object/ability lookup. Partial menus use the full checks below.
        let mana = simple_mana_analysis.mana_ability_indices_for(perm_id);
        if !mana.is_empty() && mana == simple_mana_analysis.activatable_indices_for(perm_id)
            && simple_mana_analysis.activated_ability_indices_for(perm_id).is_empty()
        {
            actions.extend(mana.iter().map(|&ability_index| LegalAction::ActivateManaAbility {
                source: perm_id,
                ability_index,
            }));
            continue;
        }
        if let Some(perm) = game.object(perm_id) {
            let cached_abilities = view.abilities_rc(perm_id);
            let abilities = cached_abilities.as_deref().unwrap_or(&perm.abilities);
            let mana_ability_indices = simple_mana_analysis.mana_ability_indices_for(perm_id);
            let activated_ability_indices =
                simple_mana_analysis.activated_ability_indices_for(perm_id);
            if mana_ability_indices.is_empty() && activated_ability_indices.is_empty() {
                continue;
            };

            for &ability_index in mana_ability_indices {
                let Some(ability) = abilities.get(ability_index) else {
                    continue;
                };
                if simple_mana_analysis
                    .activatable_indices_for(perm_id)
                    .contains(&ability_index)
                {
                    actions.push(LegalAction::ActivateManaAbility {
                        source: perm_id,
                        ability_index,
                    });
                } else {
                    if let crate::ability::AbilityKind::Activated(mana_ability) = &ability.kind
                        && mana_ability
                            .mana_cost
                            .every_branch_requires(crate::costs::Cost::requires_tap)
                        && (game.is_tapped(perm_id) || !game.can_activate_tap_abilities_of(perm_id))
                        && (game.effect_store.activation_cost_alternatives.is_empty()
                            || !crate::activation_cost_alternatives::has_alternative_at(
                                game,
                                player,
                                perm_id,
                                ability_index,
                                &mana_ability.mana_cost,
                            ))
                    {
                        continue;
                    }
                    if can_activate_mana_ability_check_with_view(
                        game,
                        player,
                        perm_id,
                        ability_index,
                        ability,
                        view,
                        Some(battlefield_ability_ctx),
                    )
                    .is_ok()
                    {
                        actions.push(LegalAction::ActivateManaAbility {
                            source: perm_id,
                            ability_index,
                        });
                    }
                }
            }

            if !activated_ability_indices.is_empty() && game.can_activate_non_mana_abilities(player) {
                let source_facts = ActivationSourceFacts::for_source(game, perm_id, view);
                for &ability_index in activated_ability_indices {
                    let Some(ability) = abilities.get(ability_index) else {
                        continue;
                    };
                    let crate::ability::AbilityKind::Activated(activated) = &ability.kind else {
                        continue;
                    };
                    if can_activate_ability_with_restrictions_with_view(
                        game,
                        perm_id,
                        ability_index,
                        activated,
                        view,
                        Some(battlefield_ability_ctx),
                        Some(&source_facts),
                    ) {
                        actions.push(LegalAction::ActivateAbility {
                            source: perm_id,
                            ability_index,
                        });
                    }
                }
            }
        }
    }
    Ok(())
}

pub(crate) fn collect_non_battlefield_source_ids(
    game: &GameState,
    player: PlayerId,
    hand: &[ObjectId],
    graveyard: &[ObjectId],
) -> Vec<ObjectId> {
    let mut non_battlefield_ids = Vec::with_capacity(
        hand.len() + graveyard.len() + game.exile.len() + game.command_zone.len(),
    );
    non_battlefield_ids.extend(hand.iter().copied());
    non_battlefield_ids.extend(graveyard.iter().copied());
    non_battlefield_ids.extend(
        game.exile
            .iter()
            .copied()
            .filter(|id| game.object(*id).is_some_and(|obj| obj.owner == player)
                && !crate::alternative_cast::blind_play::requires_opening(game, *id, player)),
    );
    non_battlefield_ids.extend(
        game.command_zone
            .iter()
            .copied()
            .filter(|id| game.object(*id).is_some_and(|obj| obj.owner == player)),
    );
    // CR 113.6b: an activated ability that states it functions from the
    // library can be activated there.
    if let Some(owner) = game.player(player) {
        // `permission` is None everywhere unless some static grants it.
        let perm_view_cell = std::cell::OnceCell::new();
        let may_permit_cell = std::cell::OnceCell::new();
        let get_perm_view = || perm_view_cell.get_or_init(|| DerivedGameView::new(game));
        let may_permit = || *may_permit_cell.get_or_init(|| {
            if DerivedGameView::settled_ability_scan_summary(game)
                .is_some_and(|s| !s.off_board_activation)
            {
                return false;
            }
            crate::activation_zone_permissions::any_permission_source(get_perm_view(), game)
        });
        non_battlefield_ids.extend(owner.library.iter().copied().filter(|id| {
            game.object(*id).is_some_and(|obj| {
                obj.abilities.iter().enumerate().any(|(index,ability)| {
                    matches!(ability.kind, crate::ability::AbilityKind::Activated(_))
                        && (ability.functions_in(&Zone::Library)
                            || (may_permit()
                                && crate::activation_zone_permissions::permission_with_view(game, get_perm_view(), *id, index).is_some()))
                })
            })
        }));
    }
    if game.planar_controller() == Some(player) {
        non_battlefield_ids.extend(
            game.face_up_planar_objects()
                .iter()
                .copied()
                .filter(|object| game.controller_of_id(*object) == Some(player)),
        );
    }
    non_battlefield_ids.extend(game.stack.iter().map(|entry| entry.object_id));
    non_battlefield_ids.sort_by_key(|id| id.0);
    non_battlefield_ids.dedup();
    non_battlefield_ids
}

fn activated_allows_any_player(activated: &crate::ability::ActivatedAbility) -> bool {
    activated.allows_any_player_to_activate()
}

fn add_non_battlefield_ability_actions(
    game: &GameState,
    actions: &mut Vec<LegalAction>,
    player: PlayerId,
    source_ids: &[ObjectId],
    view: &DerivedGameView<'_>,
) {
    use crate::special_actions::{SpecialAction, can_perform_check};

    for &source_id in source_ids {
        if crate::game_loop::turn_deadline_exceeded() {
            return;
        }
        let Some(obj) = game.object(source_id) else {
            continue;
        };
        if obj.zone == Zone::Battlefield {
            continue;
        }

        let Some(ability_summary) = view.ability_index_summary(source_id) else {
            continue;
        };
        if !ability_summary.has_any_relevant_abilities() {
            continue;
        }

        for &ability_index in ability_summary.mana_ability_indices() {
            let action = SpecialAction::ActivateManaAbility {
                permanent_id: source_id,
                ability_index,
            };
            if can_perform_check(&action, game, player).is_ok() {
                actions.push(LegalAction::ActivateManaAbility {
                    source: source_id,
                    ability_index,
                });
            }
        }

        if game.can_activate_non_mana_abilities(player) {
            let current_abilities = view.abilities_rc(source_id);
            let abilities = current_abilities.as_deref().unwrap_or(&obj.abilities);
            for &ability_index in ability_summary.activated_ability_indices() {
                let Some(ability) = abilities.get(ability_index) else {
                    continue;
                };
                if !ability.functions_in(&obj.zone)
                    && (!view.may_have_zone_activation_permissions()
                        || crate::activation_zone_permissions::permission_with_view(game, view, source_id, ability_index).is_none()) {
                    continue;
                }
                let crate::ability::AbilityKind::Activated(activated) = &ability.kind else {
                    continue;
                };
                if game.controller_of(obj) != player && !activated_allows_any_player(activated) {
                    continue;
                }
                if can_activate_ability_with_restrictions_with_view(
                    game,
                    source_id,
                    ability_index,
                    activated,
                    view,
                    None,
                    None,
                ) {
                    actions.push(LegalAction::ActivateAbility {
                        source: source_id,
                        ability_index,
                    });
                }
            }
        }
    }
}

pub fn compute_legal_actions(
    game: &GameState,
    player: PlayerId,
) -> Result<Vec<LegalAction>, crate::effects::ExecutionError> {
    let mut actions = with_complete_legality_query(game, |checked| {
        compute_legal_actions_checked(checked, player)
    })?;
    // CR 732.3: a fragmented loop that returned the game to an earlier state
    // forces the chooser to make a different game choice.
    let forbidden = game.fragmented_loop_forbidden_activations(player);
    if !forbidden.is_empty() {
        actions.retain(|action| {
            !matches!(action, LegalAction::ActivateAbility { source, ability_index }
                if forbidden.contains(&(*source, *ability_index)))
        });
    }
    Ok(actions)
}

pub(crate) fn with_complete_legality_query<T>(
    game: &GameState,
    compute: impl FnOnce(&GameState) -> Result<T, crate::effects::ExecutionError>,
) -> Result<T, crate::effects::ExecutionError> {
    use std::borrow::Cow;
    let mut checked = if game.can_lend_legality_root() && super::mana::can_lend_checked_root(game) {
        game.continuous_query_view()
    } else {
        game.continuous_query_snapshot().map(Cow::Owned)
    }
    .map_err(crate::effects::ExecutionError::ContinuousDiscovery)?;
    // Legality is a read-only query, including when entered during an actual
    // payment. Its simulated token work must not consume the real operation's
    // allowance. The owned latch retains failures discarded by boolean cost
    // predicates until this Result-bearing boundary can surface them.
    let scope =
        crate::effects::tokens::resources::TokenQueryScope::new(game.token_creation_limits());
    let borrowed = match &mut checked {
        Cow::Borrowed(_) => Some(game.lend_legality_root(scope.meter())),
        Cow::Owned(snapshot) => {
            snapshot.bind_token_query_meter(scope.meter());
            None
        }
    };
    let result = super::mana::with_checked_query(game, &checked, || compute(&checked));
    let failure = super::mana::analysis_failure().or_else(|| checked.token_resource_failure());
    drop(borrowed);
    if let Some(error) = failure {
        game.record_token_resource_failure(&error);
        return Err(error);
    }
    result
}

fn compute_legal_actions_checked(
    game: &GameState,
    player: PlayerId,
) -> Result<Vec<LegalAction>, crate::effects::ExecutionError> {
    if crate::game_loop::turn_deadline_exceeded() {
        return Ok(Vec::new());
    }
    let total_started_at = PerfTimer::start();
    let mut perf = ComputeLegalActionsPerfMetrics::default();
    let empty_zone: &[ObjectId] = &[];
    let (hand, graveyard) = game
        .player(player)
        .map_or((empty_zone, empty_zone), |player_obj| {
            (player_obj.hand.as_slice(), player_obj.graveyard.as_slice())
        });
    let scoped = |ids: &[ObjectId]| {
        (!REQUESTED_ACTION_SOURCE.with(|source| matches!(source.get(), ActionScope::All)))
            .then(|| ids.iter().copied().filter(|id| requested_action_source(*id)).collect::<Vec<_>>())
    };
    let filtered_hand = scoped(hand);
    let hand = filtered_hand.as_deref().unwrap_or(hand);
    let mut filtered_graveyard = scoped(graveyard);
    // Most cards offer at most one action. LegalAction also holds the
    // largest alternative cost, so reserving many slots per object across
    // all zones is expensive. More complex menus grow normally.
    let mut actions = Vec::with_capacity(1 + hand.len() + game.battlefield.len());
    let view_started_at = PerfTimer::start();
    let view = DerivedGameView::new(game);
    perf.derived_view_ms = view_started_at.elapsed_ms();
    // A permission over another player's graveyard offers exactly the covered
    // cards: a resolving one ("cast a creature spell from that player's
    // graveyard this turn", "cast spells from other players' graveyards") or
    // a static one, including a card's own granted permission to be played
    // from its owner's graveyard (an XMage "play this from graveyard"
    // fixture granted to an opponent's card).
    let resolving_graveyard_permission = game.effect_store.grant_registry.grants.iter().any(|grant| {
        grant.zone == Zone::Graveyard
            && grant.player == player
            && matches!(grant.grantable, crate::grant::Grantable::PlayFrom)
    });
    if resolving_graveyard_permission
        || view.player_has_active_grants_for_zone(player, Zone::Graveyard)
    {
        for other in game.players.iter().filter(|other| other.id != player) {
            for &card_id in &other.graveyard {
                if !requested_action_source(card_id) {
                    continue;
                }
                // The memoized view covers static permissions without
                // rebuilding static grants per card.
                let covered = if resolving_graveyard_permission {
                    !game
                        .effect_store
                        .grant_registry
                        .granted_play_from_for_card(game, card_id, Zone::Graveyard, player)
                        .is_empty()
                } else {
                    !view
                        .granted_play_from_for_card(card_id, Zone::Graveyard, player)
                        .is_empty()
                };
                if covered {
                    filtered_graveyard.get_or_insert_with(|| graveyard.to_vec()).push(card_id);
                }
            }
        }
    }
    let graveyard = filtered_graveyard.as_deref().unwrap_or(graveyard);

    let prewarm_started_at = PerfTimer::start();
    view.prewarm_characteristics(&game.battlefield);
    perf.prewarm_ms = prewarm_started_at.elapsed_ms();

    let cast_context_started_at = PerfTimer::start();
    let cast_ctx = CastLegalityContext::new(game, player, &view);
    perf.cast_context_ms = cast_context_started_at.elapsed_ms();

    let battlefield_context_started_at = PerfTimer::start();
    let battlefield_ability_ctx = BattlefieldAbilityContext::new(&view);
    perf.battlefield_ability_context_ms = battlefield_context_started_at.elapsed_ms();

    let active_grant_zone_started_at = PerfTimer::start();
    let hand_has_active_grants = view.player_has_active_grants_for_zone(player, Zone::Hand);
    let graveyard_has_active_grants =
        view.player_has_active_grants_for_zone(player, Zone::Graveyard);
    let exile_has_active_grants = view.player_has_active_grants_for_zone(player, Zone::Exile);
    let library_has_active_grants = view.player_has_active_grants_for_zone(player, Zone::Library);
    perf.active_grant_zone_checks_ms = active_grant_zone_started_at.elapsed_ms();

    let hand_summary_started_at = PerfTimer::start();
    let hand_summaries = build_hand_summaries(game, hand);
    perf.hand_summary_ms = hand_summary_started_at.elapsed_ms();

    let controlled_battlefield_started_at = PerfTimer::start();
    // With no text changes, the summary covers both printed and
    // intrinsic abilities, including split cards. All copied Rooms,
    // face-down cards and partial queries retain the full scan.
    let summary = game.effect_free_gate_open()
        .then(|| view.ability_scan_summary()).flatten();
    let scan_specials = summary.is_none_or(|s| s.battlefield_special_action);
    let controlled_battlefield = scan_specials.then(|| {
        let mut ids = collect_controlled_battlefield(game, player);
        ids.retain(|id| requested_action_source(*id));
        ids
    });
    perf.controlled_battlefield_ms = controlled_battlefield_started_at.elapsed_ms();

    // Intrinsic paid actions are static permissions. They are discovered from
    // current abilities, so losing the permission removes the action at once.
    if summary.is_none_or(|s| s.intrinsic_action) {
        use crate::special_actions::is_intrinsic_action;
        for object in game.objects_in_deterministic_order() {
            if !requested_action_source(object.id) { continue; }
            if view.hidden_card_printed_abilities_lack(object, is_intrinsic_action) { continue; }
            let Some(characteristics) = game.current_characteristics_shared(object.id) else { continue; };
            for (index, ability) in characteristics.abilities.iter().enumerate() {
                if !is_intrinsic_action(ability) { continue; }
                let action = crate::special_actions::SpecialAction::PerformIntrinsicAction {
                    source_id: object.id, ability_index: index,
                };
                if crate::special_actions::can_perform_check(&action, game, player).is_ok() {
                    actions.push(LegalAction::SpecialAction(action));
                }
            }
        }
    }
    actions.push(LegalAction::PassPriority);
    if requested_global_actions() {
        for delayed_trigger_index in 0..game.effect_store.delayed_triggers.len() {
            let action = crate::special_actions::SpecialAction::PayDelayedTrigger {
                delayed_trigger_index,
            };
            if crate::special_actions::can_perform_check(&action, game, player).is_ok() {
                actions.push(LegalAction::SpecialAction(action));
            }
        }
        for action_index in 0..game.effect_store.repeatable_mana_payment_actions.len() {
            let action =
                crate::special_actions::SpecialAction::PerformRepeatableManaPaymentAction {
                    action_index,
                };
            if crate::special_actions::can_perform_check(&action, game, player).is_ok() {
                actions.push(LegalAction::SpecialAction(action));
            }
        }
        let planar_die_action = crate::special_actions::SpecialAction::RollPlanarDie;
        if special_action_is_legal(crate::special_actions::can_perform_check(
            &planar_die_action,
            game,
            player,
        ))? {
            actions.push(LegalAction::SpecialAction(planar_die_action));
        }
        if let Some(companion_id) = game.player(player).and_then(|state| state.companion) {
            let companion_action = crate::special_actions::SpecialAction::Companion {
                card_id: companion_id,
            };
            if crate::special_actions::can_perform_check(&companion_action, game, player).is_ok() {
                actions.push(LegalAction::SpecialAction(companion_action));
            }
        }
        for conspiracy_id in game.conspiracy_cards() {
            let action =
                crate::special_actions::SpecialAction::TurnConspiracyFaceUp { conspiracy_id };
            if crate::special_actions::can_perform_check(&action, game, player).is_ok() {
                actions.push(LegalAction::SpecialAction(action));
            }
        }
    }

    let lands_started_at = PerfTimer::start();
    add_land_actions(
        game,
        &mut actions,
        player,
        &hand_summaries,
        graveyard_has_active_grants,
        exile_has_active_grants,
        library_has_active_grants,
        &view,
    )?;
    perf.lands_ms = lands_started_at.elapsed_ms();

    // Evaluate alternative prices first, while retaining the established menu
    // order (normal before alternative) when the results are displayed. Once
    // a sliced analysis has suspended, an alternative that could not be
    // settled in a whole slice (a bestow price nothing can pay, say) must not
    // keep the normal cast waiting behind it: normal casts go first.
    let hand_casts_first = super::mana::resuming_suspended_session();
    let hand_casts_started_at = PerfTimer::start();
    if hand_casts_first {
        add_hand_normal_cast_actions(&mut actions, &hand_summaries, &cast_ctx);
    }
    let mut hand_casts_ms = hand_casts_started_at.elapsed_ms();
    let hand_alternatives_started_at = PerfTimer::start();
    let mut hand_alternatives = Vec::new();
    add_hand_alternative_cast_actions(
        game,
        &mut hand_alternatives,
        player,
        &hand_summaries,
        hand_has_active_grants,
        &view,
        &cast_ctx,
    );
    perf.hand_alternatives_ms = hand_alternatives_started_at.elapsed_ms();

    if !hand_casts_first {
        let hand_casts_started_at = PerfTimer::start();
        add_hand_normal_cast_actions(&mut actions, &hand_summaries, &cast_ctx);
        hand_casts_ms = hand_casts_started_at.elapsed_ms();
    }
    perf.hand_casts_ms = hand_casts_ms;

    let hand_special_actions_started_at = PerfTimer::start();
    add_hand_special_actions(game, &mut actions, player, &hand_summaries, hand_has_active_grants)?;
    perf.hand_special_actions_ms = hand_special_actions_started_at.elapsed_ms();
    // "You may discard this card any time you could cast an instant."
    for &card_id in hand {
        if crate::game_loop::turn_deadline_exceeded() {
            return Ok(actions);
        }
        let action = crate::special_actions::SpecialAction::DiscardFromHand { card_id };
        if crate::special_actions::has_discard_from_hand_special_action(game, card_id)
            && crate::special_actions::can_perform_check(&action, game, player).is_ok()
        {
            actions.push(LegalAction::SpecialAction(action));
        }
    }
    // "You may plot nonland cards from the top of your library." (Fblthp,
    // Lost on the Range): the plot special action for the library's top card.
    // A special action has no action source, so it belongs to the global
    // query; per-source queries would rescan every permanent to rediscover it.
    if scan_specials && requested_global_actions()
        && game.player_may_plot_nonland_from_top_of_library(player)
        && let Some(&top) = game.player(player).and_then(|state| state.library.last())
    {
        // A printed plot cost and a granted one ("The top card of your library
        // has plot") are separate plot actions (CR 702.170a).
        let granted = crate::special_actions::granted_plot_action(game, player, top);
        for action in std::iter::once(crate::special_actions::SpecialAction::Plot { card_id: top })
            .chain(granted)
        {
            if actions.contains(&LegalAction::SpecialAction(action.clone())) {
                continue;
            }
            match crate::special_actions::can_perform_check(&action, game, player) {
                Ok(()) => actions.push(LegalAction::SpecialAction(action)),
                Err(crate::special_actions::ActionError::ExecutionFailure { error, .. }) => {
                    return Err(error);
                }
                Err(_) => {}
            }
        }
    }

    let graveyard_casts_started_at = PerfTimer::start();
    if crate::game_loop::turn_deadline_exceeded() {
        return Ok(actions);
    }
    add_graveyard_cast_actions(
        game,
        &mut actions,
        player,
        graveyard,
        &view,
        graveyard_has_active_grants,
    )?;
    perf.graveyard_casts_ms = graveyard_casts_started_at.elapsed_ms();

    let exile_casts_started_at = PerfTimer::start();
    if crate::game_loop::turn_deadline_exceeded() {
        return Ok(actions);
    }
    add_exile_cast_actions(game, &mut actions, player, &view, exile_has_active_grants)?;
    perf.exile_casts_ms = exile_casts_started_at.elapsed_ms();

    add_library_cast_actions(game, &mut actions, player, &view, library_has_active_grants)?;
    add_battlefield_cast_actions(game, &mut actions, player, &view);
    // An ordinary play permission can cover command-zone cards that are not
    // commanders. The same permission must expose their alternative prices.
    if view.player_has_active_grants_for_zone(player, Zone::Command) {
        for &card_id in &game.command_zone {
            if !requested_action_source(card_id) { continue; }
            let Some(card) = game.object(card_id) else { continue; };
            append_cast_actions_from_zone_for_card(
                game, &mut actions, player, card_id, card, Zone::Command, &view, true,
            )?;
        }
        append_granted_land_play_actions_from_public_zone(
            game, &mut actions, player, Zone::Command, &view,
        )?;
    }
    for card_id in other_players_granted_hand_cards(game, player) {
        if !requested_action_source(card_id) {
            continue;
        }
        let Some(card) = game.object(card_id) else {
            continue;
        };
        append_cast_actions_from_zone_for_card(
            game,
            &mut actions,
            player,
            card_id,
            card,
            Zone::Hand,
            &view,
            true,
        )?;
    }
    if view.player_has_active_grants_for_zone(player, Zone::OutsideGame)
        && game.can_access_own_sideboard(player)
    {
        for &card_id in &game.player(player).expect("active player").sideboard {
            if !requested_action_source(card_id) {
                continue;
            }
            let Some(card) = game.object(card_id) else {
                continue;
            };
            append_cast_actions_from_zone_for_card(
                game,
                &mut actions,
                player,
                card_id,
                card,
                Zone::OutsideGame,
                &view,
                true,
            )?;
        }
        append_granted_land_play_actions_from_public_zone(
            game,
            &mut actions,
            player,
            Zone::OutsideGame,
            &view,
        )?;
    }

    actions.extend(hand_alternatives);

    // Price grants supply no origins. Build the product of independently
    // authorized origins and eligible prices before ordinary affordability or
    // sorcery timing can filter out a newly payable/flash-enabled proposal.
    if game
        .effect_store
        .grant_registry
        .active_grants(game)
        .iter()
        .any(|grant| {
            grant.player == player
                && crate::alternative_cast::price_routes::grant_is_independent_price(grant)
        })
    {
        for id in priority_analysis_sources(game, player)
            .into_iter()
            .filter(|id| requested_action_source(*id))
        {
            if crate::game_loop::turn_deadline_exceeded() {
                return Ok(actions);
            }
            let Some(card) = game.object(id) else {
                continue;
            };
            if matches!(card.zone, Zone::Battlefield | Zone::Stack)
                || crate::alternative_cast::blind_play::requires_opening(game, id, player) {
                continue;
            }
            for method in crate::alternative_cast::price_routes::candidates(game, player, card)? {
                if can_cast_spell_with_view(game, player, card, &method, &view) {
                    actions.push(LegalAction::CastSpell {
                        spell_id: id,
                        from_zone: card.zone,
                        casting_method: method,
                    });
                }
            }
        }
    }

    let battlefield_abilities_started_at = PerfTimer::start();
    if crate::game_loop::turn_deadline_exceeded() {
        return Ok(actions);
    }
    if let Some(controlled) = controlled_battlefield {
        add_battlefield_special_actions(game, &mut actions, player, &controlled)?;
    }
    #[cfg(feature = "paranoid-invariants")]
    if !scan_specials {
        let mut full = Vec::new();
        let mut controlled = collect_controlled_battlefield(game, player);
        controlled.retain(|id| requested_action_source(*id));
        add_battlefield_special_actions(game, &mut full, player, &controlled)?;
        assert!(full.is_empty() && !game.player_may_plot_nonland_from_top_of_library(player));
    }
    add_battlefield_actions(
        game,
        &mut actions,
        player,
        &view,
        &battlefield_ability_ctx,
    )?;
    perf.battlefield_abilities_ms = battlefield_abilities_started_at.elapsed_ms();
    let battlefield_breakdown = battlefield_ability_ctx.snapshot_perf();
    perf.can_activate_ability_with_restrictions_with_view_ms = battlefield_breakdown.total_ms;
    perf.battlefield_ability_precheck_ms = battlefield_breakdown.precheck_ms;
    perf.battlefield_ability_target_legality_ms = battlefield_breakdown.target_legality_ms;
    perf.battlefield_ability_cost_build_ms = battlefield_breakdown.cost_build_ms;
    perf.battlefield_ability_affordability_ms = battlefield_breakdown.affordability_ms;

    let non_battlefield_abilities_started_at = PerfTimer::start();
    if crate::game_loop::turn_deadline_exceeded() {
        return Ok(actions);
    }
    if view.may_activate_off_battlefield() || cfg!(feature = "paranoid-invariants") {
        let mut ids = collect_non_battlefield_source_ids(game, player, hand, graveyard);
        ids.retain(|id| requested_action_source(*id));
        #[cfg(feature = "paranoid-invariants")]
        if !view.may_activate_off_battlefield() {
            assert!(ids.iter().all(|&id| view.ability_index_summary(id)
                .is_none_or(|summary| !summary.has_any_relevant_abilities())));
        }
        add_non_battlefield_ability_actions(game, &mut actions, player, &ids, &view);
    }

    perf.non_battlefield_abilities_ms = non_battlefield_abilities_started_at.elapsed_ms();
    let cast_breakdown = cast_ctx.snapshot_perf();
    perf.can_cast_spell_with_view_ms = cast_breakdown.total_ms;
    perf.spell_has_legal_targets_ms = cast_breakdown.target_legality_ms;
    perf.compute_potential_mana_with_view_ms = view.potential_mana_compute_ms();
    perf.hand_casts_timing_ms = cast_breakdown.timing_ms;
    perf.hand_casts_restrictions_ms = cast_breakdown.restrictions_ms;
    perf.hand_casts_target_legality_ms = cast_breakdown.target_legality_ms;
    perf.hand_casts_cost_adjustment_ms = cast_breakdown.cost_adjustment_ms;
    perf.hand_casts_affordability_ms = cast_breakdown.affordability_ms;
    perf.total_ms = total_started_at.elapsed_ms();
    perf.action_count = actions.len();
    store_compute_legal_actions_perf(perf);
    Ok(actions)
}

/// Returns whether an activated ability can be used right now based on per-turn
/// limits and textual activation restrictions parsed from Oracle text.
pub(crate) fn can_activate_ability_with_restrictions(
    game: &GameState,
    source: ObjectId,
    ability_index: usize,
    activated: &crate::ability::ActivatedAbility,
) -> bool {
    let view = DerivedGameView::new(game);
    can_activate_ability_with_restrictions_with_view(
        game,
        source,
        ability_index,
        activated,
        &view,
        None,
        None,
    )
}

/// Legality for an effect instructing its controller to activate one current
/// ability with all costs waived. Cost state never blocks the instruction;
/// explicit activation restrictions and genuine target legality still do.
pub(crate) fn can_invoke_activated_ability_without_costs(
    game: &GameState, source: ObjectId, ability_index: usize, activator: PlayerId,
    activated: &crate::ability::ActivatedAbility,
) -> bool {
    can_invoke_designated_ability_without_costs(game, source, ability_index, activator, activated, None)
}

pub(crate) fn can_invoke_designated_ability_without_costs(
    game: &GameState, source: ObjectId, ability_index: usize, activator: PlayerId,
    activated: &crate::ability::ActivatedAbility, action: Option<&str>,
) -> bool {
    let mut permitted = activated.clone();
    if matches!(permitted.timing, crate::ability::ActivationTiming::SorcerySpeed)
        && action.is_some_and(|action| permitted.effects.activation_sorcery_exceptions.iter().any(|name| name.eq_ignore_ascii_case(action))) {
        permitted.timing = crate::ability::ActivationTiming::AnyTime;
        // The same sorcery restriction may also be carried as the ability's
        // activation condition; the exception lifts that copy too.
        if matches!(
            permitted.activation_condition,
            Some(crate::ConditionExpr::ActivationTiming(crate::ability::ActivationTiming::SorcerySpeed))
        ) {
            permitted.activation_condition = None;
        }
    }
    let activated = &permitted;
    let Some(object) = game.object(source) else { return false; };
    if game.current_controller(source) != Some(activator) && !activated_allows_any_player(activated) { return false; }
    let Some(ability) = game.current_ability(source, ability_index) else { return false; };
    if !ability.functional_zones.contains(&object.zone) { return false; }
    // Explicit instant/sorcery activation instructions survive an effect's
    // instruction to activate during its resolution (CR602.1b,602.5d-e).
    if matches!(activated.timing, crate::ability::ActivationTiming::AsInstant | crate::ability::ActivationTiming::SorcerySpeed | crate::ability::ActivationTiming::SorcerySpeedByOpponents) { return false; }
    let view = DerivedGameView::new(game);
    activation_precheck_with_policy(game, source, ability_index, activated, &view, None, None, Some(activator)).is_some()
        && game.object_is_within_range(activator, source, Some(source))
        && activated_ability_has_legal_targets_with_view(game, activated, activator, source, &view)
}

fn sacrifice_x_values(
    game: &GameState,
    source: ObjectId,
    payer: PlayerId,
    cost: &crate::cost::TotalCost,
) -> Option<Vec<u32>> {
    let filter = cost
        .as_all()?
        .iter()
        .filter_map(|c| c.sacrifice_filter())
        .find(|filter| crate::effects::SacrificeEffect::mana_value_is_x(filter))?;
    Some(crate::effects::SacrificeEffect::sacrifice_mana_values(
        game, source, payer, filter,
    ))
}

fn activated_ability_has_legal_targets_with_view(
    game: &GameState,
    activated: &crate::ability::ActivatedAbility,
    controller: PlayerId,
    source: ObjectId,
    view: &DerivedGameView<'_>,
) -> bool {
    let effects = activated.effects.flattened_default_effects();
    if let Some(values) = sacrifice_x_values(game, source, controller, &activated.mana_cost) {
        // CR 602.2b: use one announcement for the cost and all targets.
        return values.into_iter().any(|x| {
            let mut trial = game.clone();
            let Some(object) = trial.object_mut(source) else {
                return false;
            };
            object.x_value = Some(x);
            let view = DerivedGameView::new(&trial);
            view.spell_has_legal_targets(effects, controller, Some(source), None)
                && activation_total_cost_is_payable_with_view(
                    &trial,
                    controller,
                    source,
                    &activated.mana_cost,
                    &view,
                    activated.payment_reason(game, source, controller),
                )
        });
    }
    if effects.is_empty() || view.spell_has_legal_targets(effects, controller, Some(source), None) {
        return true;
    }
    // A monotone power ceiling is widest at the largest payable X.
    // Preflight runs before the normal announcement stores the chosen X.
    if let [choice] = activated.choices.as_slice()
        && let crate::target::ChooseSpec::Object(filter) = choice.base()
        && let Some(crate::filter::Comparison::LessThanOrEqualExpr(value)) = &filter.power
        && matches!(value.as_ref(), crate::effect::Value::X)
    {
        let cost = &activated.mana_cost;
        let facts = ActivationCostAbility::of(game, controller, source, activated);
        let mana_max = crate::decision::maximum_x_for_activation_cost(
            game, controller, source, cost, &[], &facts,
        ).ok().flatten();
        let other_max = cost.as_all().into_iter().flatten()
            .filter_map(|c| c.effect_ref()?.max_cost_x(game, source, controller))
            .min();
        if let Some(x) = mana_max.into_iter().chain(other_max).min() {
            let mut proposal = game.clone();
            if let Some(object) = proposal.object_mut(source) {
                object.x_value = Some(x);
            }
            return DerivedGameView::new(&proposal)
                .spell_has_legal_targets(effects, controller, Some(source), None);
        }
    }
    false
}

pub(crate) fn activation_timing_allows(
    game: &GameState,
    controller: PlayerId,
    source: ObjectId,
    ability_index: usize,
    activated: &crate::ability::ActivatedAbility,
    view: &DerivedGameView<'_>,
    timing: &crate::ability::ActivationTiming,
) -> bool {
    match timing {
        crate::ability::ActivationTiming::AnyTime | crate::ability::ActivationTiming::AsInstant => {
            true
        }
        // CR 702.49. Catalog definitions encode ninjutsu as a combat ability.
        // Its cost requires an unblocked attacker in the activator's combat,
        // regardless of which Grand Melee stack receives the activation.
        crate::ability::ActivationTiming::DuringCombat
            if activated.keyword == Some(ironsmith_core::ActivatedAbilityKeyword::Ninjutsu) =>
        {
            game.combat_turn_for_attacking_player(controller).is_some()
        }
        crate::ability::ActivationTiming::DuringCombat => matches!(game.turn.phase, Phase::Combat),
        crate::ability::ActivationTiming::SorcerySpeed => {
            if activated.is_loyalty_ability()
                && player_may_activate_loyalty_abilities_any_time(game, controller, source, view)
            {
                return true;
            }
            if is_equip_ability(game, source, activated)
                && player_may_activate_equip_abilities_any_time(game, controller, view)
            {
                return true;
            }
            game.is_active_player(controller)
                && matches!(game.turn.phase, Phase::FirstMain | Phase::NextMain)
                && game.stack_is_empty()
        }
        crate::ability::ActivationTiming::OncePerTurn => {
            game.ability_activation_count_this_turn(source, ability_index) == 0
        }
        crate::ability::ActivationTiming::DuringYourTurn => game.is_active_player(controller),
        crate::ability::ActivationTiming::DuringOpponentsTurn => !game.is_active_player(controller),
        crate::ability::ActivationTiming::AnyTimeByEnchantedCreatureController => game
            .object(source)
            .and_then(|object| object.attached_to)
            .and_then(|target| target.object_id())
            .is_some_and(|host| {
                game.object(host)
                    .is_some_and(|object| object.zone == Zone::Battlefield)
                    && game.current_has_card_type(host, crate::CardType::Creature)
                    && game.current_controller(host) == Some(controller)
            }),
        crate::ability::ActivationTiming::AnyPlayerDuringTheirTurnBeforeEndStep => {
            game.is_active_player(controller) && game.turn.phase != Phase::Ending
        }
        crate::ability::ActivationTiming::AnyPlayerDuringTheirTurn => {
            game.is_active_player(controller)
        }
        // "Only your opponents may activate this ability": the activating
        // player must be an opponent of the source's current controller.
        // "Only this creature's owner may activate this ability".
        crate::ability::ActivationTiming::AnyTimeBySourceOwner => game
            .object(source)
            .is_some_and(|object| object.owner == controller),
        crate::ability::ActivationTiming::AnyTimeByOpponents => game
            .current_controller(source)
            .is_some_and(|source_controller| game.are_opponents(controller, source_controller)),
        crate::ability::ActivationTiming::SorcerySpeedByOpponents => {
            game.current_controller(source)
                .is_some_and(|source_controller| game.are_opponents(controller, source_controller))
                && game.is_active_player(controller)
                && matches!(game.turn.phase, Phase::FirstMain | Phase::NextMain)
                && game.stack_is_empty()
        }
        crate::ability::ActivationTiming::DeclareAttackersStepByAttackedPlayer => {
            game.is_being_attacked_by_during_declare_attackers(controller, source)
        }
        crate::ability::ActivationTiming::DuringSourceOwnersUpkeep => {
            game.object(source)
                .is_some_and(|object| game.is_active_player(object.owner))
                && game.turn.step == Some(crate::game_state::Step::Upkeep)
        }
        crate::ability::ActivationTiming::DuringYourUpkeep => {
            game.is_active_player(controller)
                && game.turn.step == Some(crate::game_state::Step::Upkeep)
        }
        crate::ability::ActivationTiming::DuringOpponentsUpkeep => {
            !game.is_active_player(controller)
                && game.turn.step == Some(crate::game_state::Step::Upkeep)
        }
        crate::ability::ActivationTiming::DuringAnyUpkeep => {
            game.turn.step == Some(crate::game_state::Step::Upkeep)
        }
        crate::ability::ActivationTiming::AnyTimeByGrantingPlayer(granter) => {
            granter.is_none_or(|granter| granter == controller)
        }
        timing => activation_step_window_allows(game, controller, *timing),
    }
}

/// The step windows of an activation timing: a named step of the turn, or
/// "before" a combat step, which CR 506.8 reads as earlier in the turn than
/// that step of the turn's first combat.
pub(crate) fn activation_step_window_allows(
    game: &GameState,
    controller: PlayerId,
    timing: crate::ability::ActivationTiming,
) -> bool {
    use crate::ability::ActivationTiming;
    use crate::game_state::Step;
    match timing {
        ActivationTiming::DuringYourDrawStep => {
            game.is_active_player(controller)
                && game.turn.step == Some(Step::Draw)
        }
        ActivationTiming::DuringDeclareAttackersStep => {
            game.turn.step == Some(Step::DeclareAttackers)
        }
        ActivationTiming::DuringDeclareBlockersStep => {
            game.turn.step == Some(Step::DeclareBlockers)
        }
        ActivationTiming::BeforeAttackersDeclared => {
            turn_is_before_first_combat_step(game, Step::DeclareAttackers)
        }
        ActivationTiming::DuringYourTurnBeforeAttackersDeclared => {
            game.is_active_player(controller)
                && turn_is_before_first_combat_step(game, Step::DeclareAttackers)
        }
        ActivationTiming::BeforeBlockersDeclared => {
            turn_is_before_first_combat_step(game, Step::DeclareBlockers)
        }
        ActivationTiming::BeforeCombatDamageStep => {
            turn_is_before_first_combat_step(game, Step::CombatDamage)
        }
        ActivationTiming::BeforeEndOfCombatStep => {
            turn_is_before_first_combat_step(game, Step::EndCombat)
        }
        ActivationTiming::DuringEndOfCombatStep => {
            game.turn.step == Some(Step::EndCombat)
        }
        ActivationTiming::DuringCombatAfterBlockersDeclared => {
            game.turn.phase == Phase::Combat
                && matches!(
                    game.turn.step,
                    Some(Step::DeclareBlockers | Step::CombatDamage | Step::EndCombat)
                )
        }
        ActivationTiming::DuringOpponentsTurnBeforeAttackersDeclared => {
            !game.is_active_player(controller)
                && turn_is_before_first_combat_step(game, Step::DeclareAttackers)
        }
        // Step order 0 is the beginning of combat step, so no combat step
        // precedes it: only the beginning phase and precombat main phase.
        ActivationTiming::BeforeCombat => turn_is_before_first_combat_step(game, Step::BeginCombat),
        _ => true,
    }
}

/// Whether the game is earlier in the turn than `step` of the turn's first
/// combat phase (CR 506.8): the beginning phase, the precombat main phase, or
/// the first combat before that step.
pub(crate) fn turn_is_before_first_combat_step(
    game: &GameState,
    step: crate::game_state::Step,
) -> bool {
    use crate::game_state::Step;
    fn combat_step_order(step: Step) -> u8 {
        match step {
            Step::BeginCombat => 0,
            Step::DeclareAttackers => 1,
            Step::DeclareBlockers => 2,
            Step::CombatDamage => 3,
            Step::EndCombat => 4,
            _ => 0,
        }
    }
    match game.turn.phase {
        Phase::Beginning | Phase::FirstMain => true,
        Phase::Combat => {
            game.turn_store.combat_phases_started_this_turn <= 1
                && game.turn.step.map_or(0, combat_step_order) < combat_step_order(step)
        }
        Phase::NextMain | Phase::Ending => false,
    }
}

fn loyalty_activation_special_rules_allow(
    game: &GameState,
    controller: PlayerId,
    source: ObjectId,
    ability_index: usize,
    activated: &crate::ability::ActivatedAbility,
    view: &DerivedGameView<'_>,
) -> bool {
    if !activated.is_loyalty_ability() {
        return true;
    }

    // CR 606.3: one loyalty activation per permanent each turn, unless an
    // effect this turn allows more ("twice this turn rather than only once").
    let mut allowed = crate::effects::player::loyalty_activation_allowance::loyalty_allowance_count(
        game,
        controller,
        source,
        crate::effects::LoyaltyActivationAllowance::ExtraActivation,
    )
    .saturating_add(1);
    // Oath of Teferi: twice each turn rather than once for planeswalkers its
    // controller controls; Urza, Planeswalker states the same for itself.
    // Temporary and static "twice rather than once" permissions are
    // redundant with each other. Additional activations still accumulate.
    if crate::effects::player::loyalty_activation_allowance::loyalty_allowance_count(
        game,
        controller,
        source,
        crate::effects::LoyaltyActivationAllowance::TwiceThisTurn,
    ) > 0 || game.current_has_static_ability_id(
        source,
        crate::static_abilities::StaticAbilityId::SourceLoyaltyAbilitiesTwiceEachTurn,
    ) || game.object_has_card_type(source, crate::types::CardType::Planeswalker)
        && game.battlefield.iter().any(|&id| {
            game.object(id)
                .is_some_and(|object| game.controller_of(object) == controller)
                && game.current_has_static_ability_id(
                    id,
                    crate::static_abilities::StaticAbilityId::LoyaltyAbilitiesTwiceEachTurn,
                )
        })
    {
        allowed = allowed.saturating_add(1);
    }
    allowed = allowed.saturating_add(game.named_turn_counter(
        &crate::effects::player::loyalty_activation_allowance::ability_allowance_counter(source, ability_index),
    ));
    game.loyalty_activations_this_turn(source) < allowed
        && ((game.is_active_player(controller)
            && matches!(game.turn.phase, Phase::FirstMain | Phase::NextMain)
            && game.stack_is_empty())
            || player_may_activate_loyalty_abilities_any_time(game, controller, source, view))
}

fn loyalty_remove_counters_cost_amount(cost: &crate::costs::Cost) -> Option<u32> {
    let effect = cost.effect_ref()?;
    let effect = effect.downcast_ref::<crate::effects::WithIdEffect>().map_or(effect, |observed| &observed.effect);
    let effect = effect.downcast_ref::<crate::effects::RemoveCountersEffect>()?;
    if effect.counter_type != crate::CounterType::Loyalty {
        return None;
    }
    if !matches!(effect.target.base(), crate::target::ChooseSpec::Source) {
        return None;
    }
    let crate::effect::Value::Fixed(count) = &effect.count else {
        return None;
    };
    Some((*count).max(0) as u32)
}

fn loyalty_negative_costs_payable(
    game: &GameState,
    source: ObjectId,
    costs: &[crate::costs::Cost],
) -> bool {
    let required = costs
        .iter()
        .filter_map(loyalty_remove_counters_cost_amount)
        .sum::<u32>();
    required == 0 || game.counter_count(source, crate::CounterType::Loyalty) >= required
}

/// CR 606.5: a loyalty cost changed by an effect ("cost an additional [+1]",
/// Carth the Lion) is checked as the single changed cost. Returns the cost the
/// printed-cost precheck should price, or `None` when no loyalty cost can be
/// paid.
fn loyalty_precheck_cost<'a>(
    game: &GameState,
    controller: PlayerId,
    source: ObjectId,
    activated: &'a crate::ability::ActivatedAbility,
    view: &DerivedGameView<'_>,
) -> Option<std::borrow::Cow<'a, crate::cost::TotalCost>> {
    let payable = |cost: &crate::cost::TotalCost| match cost.kind() {
        ironsmith_core::TotalCostKind::All(costs) => {
            loyalty_negative_costs_payable(game, source, costs)
        }
        ironsmith_core::TotalCostKind::OneOf(branches) => branches.iter().any(|branch| {
            branch
                .as_all()
                .is_some_and(|costs| loyalty_negative_costs_payable(game, source, costs))
        }),
    };
    // A granted activation can carry its own reduction without any
    // battlefield cost modifier. Preflight the price before paying costs.
    if activated.effects.activation_self_cost_reduction.is_none()
        && (!activated.is_loyalty_ability() || payable(&activated.mana_cost))
    {
        return Some(std::borrow::Cow::Borrowed(&activated.mana_cost));
    }
    let effective = calculate_effective_activation_total_cost_with_view(
        game,
        controller,
        source,
        &activated.mana_cost,
        &[],
        Some(&ActivationCostAbility::of(game, controller, source, activated)),
        view,
    );
    payable(&effective).then_some(std::borrow::Cow::Owned(effective))
}

fn total_cost_branch_is_payable_with_view(
    game: &GameState,
    controller: PlayerId,
    source: ObjectId,
    cost: &crate::cost::TotalCost,
    reason: crate::costs::PaymentReason,
    view: &DerivedGameView<'_>,
) -> bool {
    if let Some(values) = sacrifice_x_values(game, source, controller, cost) {
        return values.into_iter().any(|x| {
            let mut trial = game.clone();
            let Some(object) = trial.object_mut(source) else {
                return false;
            };
            object.x_value = Some(x);
            activation_total_cost_is_payable_with_view(
                &trial,
                controller,
                source,
                cost,
                &DerivedGameView::new(&trial),
                reason,
            )
        });
    }
    let mut decision_maker = crate::decision::SelectFirstDecisionMaker;
    let mut execution =
        crate::effects::ExecutionContext::new(source, controller, &mut decision_maker);
    // CR 601.2g precedes 601.2h. For an untap cost, a currently
    // untapped mana creature can be both producer and cost object.
    let components = cost.as_all().unwrap_or_default();
    if components.iter().any(|component| component.is_mana_cost())
        && components.iter().enumerate().any(|(index, _)| {
            crate::cost::tagged_choice_pair_at(components, index).is_some_and(|choice| {
                choice.filter.tapped && components[index + 1].effect_ref()
                    .is_some_and(|effect| effect.downcast_ref::<crate::effects::UntapEffect>().is_some())
            })
        })
    {
        for &id in &game.battlefield {
            if game.is_tapped(id) { continue; }
            let Some(abilities) = game.current_abilities_shared(id) else { continue };
            for (index, ability) in abilities.iter().enumerate() {
                if !matches!(&ability.kind, crate::ability::AbilityKind::Activated(a) if a.has_tap_cost())
                    || super::mana::simple_battlefield_mana_ability_output(game, controller, id, index, ability, view).is_none()
                { continue; }
                let mut trial = game.clone();
                if crate::special_actions::perform_activate_mana_ability(
                    &mut trial, controller, id, index, &mut crate::decision::SelectFirstDecisionMaker,
                ).is_ok() && trial.is_tapped(id)
                    && activation_total_cost_is_payable_with_view(
                        &trial, controller, source, cost, &DerivedGameView::new(&trial), reason,
                    )
                {
                    return true;
                }
            }
        }
    }
    // A mana ability can supply a removable counter during CR 601.2g.
    // Validate the complete cost again on the funded position, respecting
    // once-per-turn limits and counter replacements in the activation.
    if components.iter().any(|component| component.is_mana_cost())
        && components.iter().any(|component| {
            component
                .effect_ref()
                .map(crate::cost::payment_action)
                .is_some_and(|effect| {
                    effect
                        .downcast_ref::<crate::effects::RemoveAnyCountersAmongEffect>()
                        .is_some()
                })
        })
        && !activation_total_cost_is_payable_with_view(game, controller, source, cost, view, reason)
        && super::mana::mana_activation_unlocks_cost(
            game,
            controller,
            |cost| {
                cost.effect_ref()
                    .map(crate::cost::payment_action)
                    .is_some_and(|effect| {
                        effect
                            .downcast_ref::<crate::effects::PutCountersEffect>()
                            .is_some()
                    })
            },
            false,
            |trial| {
                activation_total_cost_is_payable_with_view(
                    trial,
                    controller,
                    source,
                    cost,
                    &DerivedGameView::new(trial),
                    reason,
                )
            },
        )
    {
        return true;
    }
    if view.has_activated_ability_cost_modifiers()
        || view.source_has_activated_ability_cost_modifiers(source)
    {
        crate::special_actions::can_pay_cost_before_mana_funding_in_context(
            game,
            controller,
            source,
            cost,
            reason,
            &mut execution,
        )
        .is_ok()
    } else {
        crate::special_actions::can_potentially_pay_total_cost_in_context_with_view(
            game,
            controller,
            source,
            cost,
            reason,
            &mut execution,
            view,
        )
        .is_ok()
    }
}

fn activated_minimum_x_cost_is_payable(
    game: &GameState,
    controller: PlayerId,
    source: ObjectId,
    activated: &crate::ability::ActivatedAbility,
) -> bool {
    let minimum = activated.activation_x_minimum();
    if minimum == 0 {
        return true;
    }

    fn branch_maximum_x(
        game: &GameState,
        source: ObjectId,
        controller: PlayerId,
        cost: &crate::cost::TotalCost,
    ) -> Option<u32> {
        match cost.kind() {
            ironsmith_core::TotalCostKind::All(costs) => costs
                .iter()
                .filter_map(|cost| {
                    cost.effect_ref()
                        .and_then(|effect| effect.max_cost_x(game, source, controller))
                })
                .min(),
            ironsmith_core::TotalCostKind::OneOf(branches) => branches
                .iter()
                .filter_map(|branch| branch_maximum_x(game, source, controller, branch))
                .max(),
        }
    }

    branch_maximum_x(game, source, controller, &activated.mana_cost)
        .is_none_or(|maximum| maximum >= minimum)
}

pub(crate) fn is_equip_ability(
    _game: &GameState,
    _source: ObjectId,
    activated: &crate::ability::ActivatedAbility,
) -> bool {
    activated.keyword == Some(ironsmith_core::ActivatedAbilityKeyword::Equip)
}

fn player_may_activate_loyalty_abilities_any_time(
    game: &GameState,
    controller: PlayerId,
    source: ObjectId,
    view: &DerivedGameView<'_>,
) -> bool {
    use crate::filter::ObjectFilterExt;
    let Some(activated_object) = game.object(source) else {
        return false;
    };
    // "you may activate loyalty abilities of Jace planeswalkers you control
    // on any player's turn any time you could cast an instant" (an effect
    // lasting this turn).
    if crate::effects::player::loyalty_activation_allowance::loyalty_allowance_count(
        game,
        controller,
        source,
        crate::effects::LoyaltyActivationAllowance::InstantSpeed,
    ) > 0
    {
        return true;
    }
    // Emblems grant the permission from the command zone (CR 114.4), e.g.
    // Teferi, Temporal Archmage's emblem.
    game.battlefield
        .iter()
        .copied()
        .chain(game.command_zone.iter().copied())
        .any(|permission_source| {
            let Some(object) = game.object(permission_source) else {
                return false;
            };
            if game.controller_of(object) != controller {
                return false;
            }
            let permission_zone = object.zone;
            let abilities = view
                .abilities_rc(permission_source)
                .unwrap_or_else(|| object.abilities.clone());
            let ctx = game.filter_context_for(controller, Some(permission_source));
            abilities.iter().any(|ability| {
                if !ability.functional_zones.contains(&permission_zone) {
                    return false;
                }
                let crate::ability::AbilityKind::Static(static_ability) = &ability.kind else {
                    return false;
                };
                let Some(model) = static_ability.compiled_model() else {
                    return false;
                };
                let ironsmith_core::StaticAbilityPayload::LoyaltyAbilitiesAnyTime { filter } =
                    &model.payload
                else {
                    return false;
                };
                filter.matches(activated_object, &ctx, game)
            })
        })
}

fn player_may_activate_equip_abilities_any_time(
    game: &GameState,
    controller: PlayerId,
    view: &DerivedGameView<'_>,
) -> bool {
    game.battlefield.iter().copied().any(|object_id| {
        let Some(object) = game.object(object_id) else {
            return false;
        };
        if game.is_phased_out(object_id) || game.controller_of(object) != controller {
            return false;
        }
        let abilities = view
            .abilities_rc(object_id)
            .unwrap_or_else(|| object.abilities.clone());
        abilities.iter().any(|ability| {
            matches!(
                &ability.kind,
                crate::ability::AbilityKind::Static(static_ability)
                    if static_ability.id()
                        == crate::static_abilities::StaticAbilityId::EquipAbilitiesAnyTime
            )
        })
    })
}

pub(super) fn cost_is_cycle_keyword_action(cost: &crate::costs::Cost) -> bool {
    cost.effect_ref()
        .and_then(|effect| effect.downcast_ref::<crate::effects::EmitKeywordActionEffect>())
        .is_some_and(|emit| emit.action == crate::events::KeywordActionKind::Cycle)
}

fn players_cant_cycle(game: &GameState, view: &DerivedGameView<'_>) -> bool {
    game.battlefield.iter().copied().any(|object_id| {
        if game.is_phased_out(object_id) {
            return false;
        }
        let Some(object) = game.object(object_id) else {
            return false;
        };
        let abilities = view
            .abilities_rc(object_id)
            .unwrap_or_else(|| object.abilities.clone());
        abilities.iter().any(|ability| {
            matches!(
                &ability.kind,
                crate::ability::AbilityKind::Static(static_ability)
                    if static_ability.id()
                        == crate::static_abilities::StaticAbilityId::PlayersCantCycle
            )
        })
    })
}

/// CR 702.177: Exhaust's restriction applies equally to mana abilities.
pub(crate) fn exhaust_activation_allows(
    game: &GameState,
    controller: PlayerId,
    source: ObjectId,
    ability_index: usize,
    activated: &crate::ability::ActivatedAbility,
    view: &DerivedGameView<'_>,
) -> bool {
    game.activation_group_allows(source, ability_index) && (!activated.is_exhaust_ability()
        || !game.exhaust_ability_activated(source, ability_index)
        || player_may_activate_exhaust_abilities_as_unactivated_this_turn(game, controller, view))
}

fn player_may_activate_exhaust_abilities_as_unactivated_this_turn(
    game: &GameState,
    controller: PlayerId,
    view: &DerivedGameView<'_>,
) -> bool {
    if !game.is_active_player(controller)
        || game.exhaust_ability_activation_count_this_turn(controller) > 0
    {
        return false;
    }

    game.battlefield.iter().copied().any(|object_id| {
        let Some(object) = game.object(object_id) else {
            return false;
        };
        if game.is_phased_out(object_id) || game.controller_of(object) != controller {
            return false;
        }
        let abilities = view
            .abilities_rc(object_id)
            .unwrap_or_else(|| object.abilities.clone());
        abilities.iter().any(|ability| {
            matches!(
                &ability.kind,
                crate::ability::AbilityKind::Static(static_ability)
                    if static_ability.id()
                        == crate::static_abilities::StaticAbilityId::ExhaustAbilitiesAsThoughUnactivatedThisTurn
            )
        })
    })
}

fn activation_precheck_with_view(
    game: &GameState,
    source: ObjectId,
    ability_index: usize,
    activated: &crate::ability::ActivatedAbility,
    view: &DerivedGameView<'_>,
    perf_ctx: Option<&BattlefieldAbilityContext>,
    source_facts: Option<&ActivationSourceFacts>,
) -> Option<PlayerId> {
    activation_precheck_with_policy(game, source, ability_index, activated, view, perf_ctx, source_facts, None)
}

fn activation_precheck_with_policy(
    game: &GameState,
    source: ObjectId,
    ability_index: usize,
    activated: &crate::ability::ActivatedAbility,
    view: &DerivedGameView<'_>,
    perf_ctx: Option<&BattlefieldAbilityContext>,
    source_facts: Option<&ActivationSourceFacts>,
    waived_actor: Option<PlayerId>,
) -> Option<PlayerId> {
    let started_at = PerfTimer::start();
    if game.is_phased_out(source) {
        return None;
    }
    let owned_facts;
    let source_facts = if let Some(source_facts) = source_facts {
        source_facts
    } else {
        owned_facts = ActivationSourceFacts::for_source(game, source, view);
        &owned_facts
    };
    let controller = if let Some(actor) = waived_actor { actor } else if activated_allows_any_player(activated) {
        game.turn.priority_player.unwrap_or(source_facts.controller)
    } else {
        source_facts.controller
    };

    let history_bound;
    let activated=if crate::activation_color_history::needs_binding(&activated.mana_cost) {
        history_bound={let mut ability=activated.clone();ability.mana_cost=crate::activation_color_history::bind(game,source,Some(ability_index),&ability.mana_cost);ability};
        &history_bound
    }else{activated};

    // A cost defined by the linked card cannot be paid without a live
    // member. This differs from a linked card with mana value zero.
    if waived_actor.is_none() && activated.mana_cost.dynamic_mana_cost()
        .is_some_and(crate::linked_exile::price_uses_exiled_mana_value)
    {
        let chars = view.calculated_characteristics_arc(source)?;
        let owner = crate::linked_exile::LinkedExileOwner::capture_activation(
            source, activated.effects.linked_exile_pair, chars.abilities.origin(ability_index),
        );
        let members = match owner {
            Some(owner) => game.linked_exile_pair_members(&owner).ok()?,
            None => game.get_exiled_with_source_links(source),
        };
        if !members.iter().any(|id| game.object(*id).is_some_and(|obj| obj.zone == Zone::Exile)) {
            return None;
        }
    }

    if waived_actor.is_none() && !activated_minimum_x_cost_is_payable(game, controller, source, activated) {
        if let Some(perf_ctx) = perf_ctx {
            perf_ctx.add_precheck_ms(started_at.elapsed_ms());
        }
        return None;
    }

    if activated.is_loyalty_ability()
        && (controller != source_facts.controller
            || game
                .effect_store
                .cant_effects
                .cant_activate_loyalty_abilities_of
                .contains(&source))
    {
        if let Some(perf_ctx) = perf_ctx {
            perf_ctx.add_precheck_ms(started_at.elapsed_ms());
        }
        return None;
    }

    if activated.keyword.is_some_and(|keyword| {
        game.effect_store
            .cant_effects
            .cant_activate_keyword_abilities_of
            .contains(&(source, keyword))
    }) {
        if let Some(perf_ctx) = perf_ctx {
            perf_ctx.add_precheck_ms(started_at.elapsed_ms());
        }
        return None;
    }

    if !activated.is_loyalty_ability()
        && (waived_actor.is_none() || !activated.is_runtime_mana_ability(game, source, controller))
        && game
            .effect_store
            .cant_effects
            .cant_activate_non_mana_non_loyalty_abilities
            .contains(&controller)
    {
        if let Some(perf_ctx) = perf_ctx {
            perf_ctx.add_precheck_ms(started_at.elapsed_ms());
        }
        return None;
    }

    if game.object(source).is_some() && !game.can_activate_non_mana_abilities(controller)
        && (waived_actor.is_none() || !activated.is_runtime_mana_ability(game, source, controller)) {
        if let Some(perf_ctx) = perf_ctx {
            perf_ctx.add_precheck_ms(started_at.elapsed_ms());
        }
        return None;
    }

    if !source_facts.can_activate_abilities {
        if let Some(perf_ctx) = perf_ctx {
            perf_ctx.add_precheck_ms(started_at.elapsed_ms());
        }
        return None;
    }
    let granted_alternative = crate::activation_cost_alternatives::has_alternative_at(
        game, controller, source, ability_index, &activated.mana_cost,
    );
    let every_branch_taps =
        waived_actor.is_none() && !granted_alternative && activated.mana_cost.every_branch_requires(crate::costs::Cost::requires_tap);
    let every_branch_untaps =
        waived_actor.is_none() && !granted_alternative && activated.mana_cost.every_branch_requires(crate::costs::Cost::requires_untap);
    // A required target "of the chosen type" has an empty domain
    // without the source's choice. Do this before the cost-only paths
    // that can accept an activation without enumerating its targets.
    if let [choice] = activated.choices.as_slice()
        && choice.is_target() && choice.count().min > 0
        && let crate::target::ChooseSpec::Object(filter) = choice.base()
        && filter.chosen_creature_type && filter.any_of.is_empty()
        && !filter.has_chosen_type_this_way_surface()
        && game.chosen_subtype(source).is_none()
        && game.chosen_card_type(source).is_none()
    {
        return None;
    }
    if every_branch_taps && !source_facts.can_activate_tap_abilities {
        if let Some(perf_ctx) = perf_ctx {
            perf_ctx.add_precheck_ms(started_at.elapsed_ms());
        }
        return None;
    }
    if every_branch_taps && source_facts.is_tapped {
        if let Some(perf_ctx) = perf_ctx {
            perf_ctx.add_precheck_ms(started_at.elapsed_ms());
        }
        return None;
    }
    if (every_branch_taps || every_branch_untaps)
        && source_facts.is_creature
        && source_facts.is_summoning_sick
        && !source_facts.has_haste
    {
        if let Some(perf_ctx) = perf_ctx {
            perf_ctx.add_precheck_ms(started_at.elapsed_ms());
        }
        return None;
    }
    if every_branch_untaps && (!source_facts.is_tapped || !game.can_pay_untap_cost(source)) {
        if let Some(perf_ctx) = perf_ctx {
            perf_ctx.add_precheck_ms(started_at.elapsed_ms());
        }
        return None;
    }
    if !activated.is_runtime_mana_ability(game, source, controller)
        && !source_facts.can_activate_non_mana_abilities_of_source
    {
        if let Some(perf_ctx) = perf_ctx {
            perf_ctx.add_precheck_ms(started_at.elapsed_ms());
        }
        return None;
    }

    // CR 719.3c: a Case's "Solved — [activated ability]" can be activated
    // only while the Case is solved.
    if activation_requires_solved_case(activated) && !game.is_case_solved(source) {
        if let Some(perf_ctx) = perf_ctx {
            perf_ctx.add_precheck_ms(started_at.elapsed_ms());
        }
        return None;
    }

    // CR 702.29f: an effect that stops players from cycling also stops
    // typecycling; both are activated abilities whose cost cycles the card.
    if activated.mana_cost.every_branch_requires(cost_is_cycle_keyword_action)
        && players_cant_cycle(game, view)
    {
        if let Some(perf_ctx) = perf_ctx {
            perf_ctx.add_precheck_ms(started_at.elapsed_ms());
        }
        return None;
    }

    if !exhaust_activation_allows(game, controller, source, ability_index, activated, view) {
        if let Some(perf_ctx) = perf_ctx {
            perf_ctx.add_precheck_ms(started_at.elapsed_ms());
        }
        return None;
    }

    if activated_ability_uses_simple_precheck(activated) {
        if !loyalty_activation_special_rules_allow(game, controller, source, ability_index, activated, view) {
            if let Some(perf_ctx) = perf_ctx {
                perf_ctx.add_precheck_ms(started_at.elapsed_ms());
            }
            return None;
        }

        if !activation_timing_allows(
            game,
            controller,
            source,
            ability_index,
            activated,
            view,
            &activated.timing,
        ) {
            if let Some(perf_ctx) = perf_ctx {
                perf_ctx.add_precheck_ms(started_at.elapsed_ms());
            }
            return None;
        }

        if let Some(max_activations) = activated.max_activations_per_turn()
            && crate::condition_eval::activation_limit_reached(game, source, ability_index, max_activations)
        {
            if let Some(perf_ctx) = perf_ctx {
                perf_ctx.add_precheck_ms(started_at.elapsed_ms());
            }
            return None;
        }

        if waived_actor.is_none() {
        let reason = activated.payment_reason(game, source, controller);
        let Some(precheck_cost) =
            loyalty_precheck_cost(game, controller, source, activated, view)
        else {
            if let Some(perf_ctx) = perf_ctx {
                perf_ctx.add_precheck_ms(started_at.elapsed_ms());
            }
            return None;
        };
        // A target-dependent price is checked below for each legal announcement.
        if !granted_alternative
            && !activated.mana_cost.dynamic_mana_cost().is_some_and(activation_price_needs_target)
            && !crate::cost::prospective_references::activation_reference_preflight(
            game,
            source,
            ability_index,
            controller,
            activated,
        )
        .unwrap_or_else(|| {
            let cache_key = perf_ctx.and_then(|ctx| {
                if ctx.has_activation_cost_modifiers()
                    || !game.effect_store.activation_cost_alternatives.is_empty()
                    || !game.effect_store.cant_effects.cant_be_sacrificed.is_empty()
                    || !game.effect_store.cant_effects.cant_be_sacrificed_by_cause.is_empty()
                    || game.has_source_filtered_mana_spend_permission(controller, Some(source))
                    || activated.mana_cost.dynamic_mana_cost().is_some()
                    || game.player_cant_sacrifice_object_to_cast_or_activate(controller, source)
                    || game.is_phased_out(source)
                {
                    return None;
                }
                let costs = precheck_cost.as_all()?;
                if costs.is_empty()
                    || !costs.iter().all(|c| {
                        c.is_mana_cost()
                            || c.is_sacrifice_self()
                            || c.effect_ref().is_some_and(|e| e.0.is_tap_source_cost())
                    })
                {
                    return None;
                }
                let obj = game.object(source)?;
                if obj.zone != Zone::Battlefield
                    || !obj.counters.is_empty()
                    || !obj.attachments.is_empty()
                    || obj.face_down_cast_state.is_some()
                    || game.has_active_mana_ability_on(source)
                {
                    return None;
                }
                // Only cache identical-source profiles when tapping/sacrificing
                // this permanent removes the exact same mana capability.
                let mana_analysis = view.simple_battlefield_mana_analysis(controller);
                let mana_indices = mana_analysis.mana_ability_indices_for(source);
                let mut h = std::collections::hash_map::DefaultHasher::new();
                use std::hash::{Hash, Hasher};
                controller.hash(&mut h);
                std::mem::discriminant(&reason).hash(&mut h);
                precheck_cost.display().hash(&mut h);
                (obj.kind == crate::object::ObjectKind::Token).hash(&mut h);
                obj.name.hash(&mut h);
                source_facts.is_tapped.hash(&mut h);
                source_facts.is_summoning_sick.hash(&mut h);
                source_facts.is_creature.hash(&mut h);
                source_facts.has_haste.hash(&mut h);
                source_facts.can_activate_tap_abilities.hash(&mut h);
                if let Some(chars) = view.calculated_characteristics_arc(source) {
                    chars.card_types.as_slice().hash(&mut h);
                    chars.subtypes.as_slice().hash(&mut h);
                    chars.supertypes.as_slice().hash(&mut h);
                    chars.controller.hash(&mut h);
                } else {
                    obj.card_types.as_slice().hash(&mut h);
                    obj.subtypes.as_slice().hash(&mut h);
                    obj.supertypes.as_slice().hash(&mut h);
                }
                mana_indices.len().hash(&mut h);
                if !mana_indices.is_empty() {
                    if crate::mana_payment::has_potential_mana_triggers(game, view) {
                        return None;
                    }
                    let abilities = view.abilities_rc(source);
                    let slice = abilities.as_deref().unwrap_or(&obj.abilities);
                    for &idx in mana_indices {
                        let Some(ab) = slice.get(idx) else {
                            return None;
                        };
                        let crate::ability::AbilityKind::Activated(ma) = &ab.kind else {
                            return None;
                        };
                        if !ma.mana_usage_restrictions.is_empty() {
                            return None;
                        }
                        ma.mana_cost.display().hash(&mut h);
                        ma.mana_output.hash(&mut h);
                        ma.has_tap_cost().hash(&mut h);
                        if ma.mana_output.is_none() {
                            ma.inferred_mana_symbols(game, source, controller).hash(&mut h);
                        }
                    }
                }
                Some(h.finish())
            });
            if let (Some(ctx), Some(key)) = (perf_ctx, cache_key)
                && let Some(cached) = ctx.cached_affordability(key)
            {
                return cached;
            }
            let payable = total_cost_branch_is_payable_with_view(
                game,
                controller,
                source,
                &precheck_cost,
                reason,
                view,
            );
            if let (Some(ctx), Some(key)) = (perf_ctx, cache_key) {
                ctx.record_affordability(key, payable);
            }
            payable
        }) {
            if let Some(perf_ctx) = perf_ctx {
                perf_ctx.add_precheck_ms(started_at.elapsed_ms());
            }
            return None;
        }

        }
        if let Some(perf_ctx) = perf_ctx {
            perf_ctx.add_precheck_ms(started_at.elapsed_ms());
        }
        return Some(controller);
    }

    let eval_ctx = crate::condition_eval::ExternalEvaluationContext {
        controller,
        source,
        defending_player: None,
        attacking_player: None,
        filter_source: Some(source),
        iterated_player: None,
        triggering_event: None,
        trigger_identity: None,
        ability_index: Some(ability_index),
        options: Default::default(),
    };

    if !loyalty_activation_special_rules_allow(game, controller, source, ability_index, activated, view) {
        if let Some(perf_ctx) = perf_ctx {
            perf_ctx.add_precheck_ms(started_at.elapsed_ms());
        }
        return None;
    }

    if !activation_timing_allows(
        game,
        controller,
        source,
        ability_index,
        activated,
        view,
        &activated.timing,
    ) {
        if let Some(perf_ctx) = perf_ctx {
            perf_ctx.add_precheck_ms(started_at.elapsed_ms());
        }
        return None;
    }

    if !matches!(
        activated.timing,
        crate::ability::ActivationTiming::OncePerTurn
    ) && let Some(max_activations) = activated.max_activations_per_turn()
        && crate::condition_eval::activation_limit_reached(game, source, ability_index, max_activations)
    {
        if let Some(perf_ctx) = perf_ctx {
            perf_ctx.add_precheck_ms(started_at.elapsed_ms());
        }
        return None;
    }

    if let Some(condition) = &activated.activation_condition
        && !crate::condition_eval::evaluate_condition_external(game, condition, &eval_ctx)
    {
        if let Some(perf_ctx) = perf_ctx {
            perf_ctx.add_precheck_ms(started_at.elapsed_ms());
        }
        return None;
    }

    if waived_actor.is_none() {
    let reason = activated.payment_reason(game, source, controller);
    let Some(precheck_cost) = loyalty_precheck_cost(game, controller, source, activated, view)
    else {
        if let Some(perf_ctx) = perf_ctx {
            perf_ctx.add_precheck_ms(started_at.elapsed_ms());
        }
        return None;
    };
    // A target-dependent price is checked below for each legal announcement.
    if !granted_alternative
        && !activated.mana_cost.dynamic_mana_cost().is_some_and(activation_price_needs_target)
        && !crate::cost::prospective_references::activation_reference_preflight(
        game,
        source,
        ability_index,
        controller,
        activated,
    )
    .unwrap_or_else(|| {
        total_cost_branch_is_payable_with_view(
            game,
            controller,
            source,
            &precheck_cost,
            reason,
            view,
        )
    }) {
        if let Some(perf_ctx) = perf_ctx {
            perf_ctx.add_precheck_ms(started_at.elapsed_ms());
        }
        return None;
    }

    }
    for condition in &activated.activation_restrictions {
        if !crate::condition_eval::evaluate_condition_external(game, condition, &eval_ctx) {
            if let Some(perf_ctx) = perf_ctx {
                perf_ctx.add_precheck_ms(started_at.elapsed_ms());
            }
            return None;
        }
    }

    for effect in &activated.effects {
        if let Some(modal) = effect.modal_effect_spec()
            && modal.disallow_previously_chosen_modes
            && !game.ability_has_unchosen_mode(
                source,
                ability_index,
                modal.modes.len(),
                modal.disallow_previously_chosen_modes_this_turn,
            )
        {
            if let Some(perf_ctx) = perf_ctx {
                perf_ctx.add_precheck_ms(started_at.elapsed_ms());
            }
            return None;
        }
    }

    if let Some(perf_ctx) = perf_ctx {
        perf_ctx.add_precheck_ms(started_at.elapsed_ms());
    }
    Some(eval_ctx.controller)
}

/// Whether an activated ability is labelled "Solved —" (a Case, CR 719.3c).
fn activation_requires_solved_case(activated: &crate::ability::ActivatedAbility) -> bool {
    activated.additional_restrictions.iter().any(|restriction| {
        restriction
            .strip_prefix("__ironsmith_activation_label:")
            .is_some_and(|label| label.trim().eq_ignore_ascii_case("Solved"))
    })
}

pub(crate) fn activation_total_cost_is_payable_with_view(
    game: &GameState,
    controller: PlayerId,
    source: ObjectId,
    cost: &crate::cost::TotalCost,
    view: &DerivedGameView<'_>,
    reason: crate::costs::PaymentReason,
) -> bool {
    let mut decision_maker = crate::decision::SelectFirstDecisionMaker;
    let mut execution =
        crate::effects::ExecutionContext::new(source, controller, &mut decision_maker);
    crate::special_actions::can_potentially_pay_total_cost_in_context_with_view(
        game,
        controller,
        source,
        cost,
        reason,
        &mut execution,
        view,
    )
    .is_ok()
}

pub(crate) fn activation_total_cost_branch_is_payable_with_view(
    game: &GameState,
    controller: PlayerId,
    source: ObjectId,
    cost: &crate::cost::TotalCost,
    view: &DerivedGameView<'_>,
    reason: crate::costs::PaymentReason,
) -> bool {
    activation_total_cost_is_payable_with_view(game, controller, source, cost, view, reason)
}

pub(crate) fn can_activate_ability_with_restrictions_with_view(
    game: &GameState,
    source: ObjectId,
    ability_index: usize,
    activated: &crate::ability::ActivatedAbility,
    view: &DerivedGameView<'_>,
    perf_ctx: Option<&BattlefieldAbilityContext>,
    source_facts: Option<&ActivationSourceFacts>,
) -> bool {
    let prepared = crate::activation_zone_permissions::prepare_with_view(game, view, source, ability_index, activated);
    let activated = prepared.as_ref().unwrap_or(activated);
    let total_started_at = PerfTimer::start();
    let Some(controller) = activation_precheck_with_view(
        game,
        source,
        ability_index,
        activated,
        view,
        perf_ctx,
        source_facts,
    ) else {
        if let Some(perf_ctx) = perf_ctx {
            perf_ctx.add_total_ms(total_started_at.elapsed_ms());
        }
        return false;
    };
    if !game.object_is_within_range(controller, source, Some(source)) {
        if let Some(perf_ctx) = perf_ctx {
            perf_ctx.add_total_ms(total_started_at.elapsed_ms());
        }
        return false;
    }

    let mut facts = ActivationCostAbility::of(game, controller, source, activated);
    facts.ability_index = Some(ability_index);
    let granted_alternative = crate::activation_cost_alternatives::has_available_alternative(game, source, &facts, &activated.mana_cost);
    // The reference-aware preflight evaluates each public cost choice with
    // its own targets and fully modified price. Never redo it without tags.
    if !granted_alternative && let Some(payable) = crate::cost::prospective_references::activation_reference_preflight(
        game,
        source,
        ability_index,
        controller,
        activated,
    ) {
        return payable;
    }

    let target_started_at = PerfTimer::start();
    let has_legal_targets =
        activated_ability_has_legal_targets_with_view(game, activated, controller, source, view);
    if let Some(perf_ctx) = perf_ctx {
        perf_ctx.add_target_legality_ms(target_started_at.elapsed_ms());
    }
    if !has_legal_targets {
        if let Some(perf_ctx) = perf_ctx {
            perf_ctx.add_total_ms(total_started_at.elapsed_ms());
        }
        return false;
    }

    let cost_started_at = PerfTimer::start();
    let has_activation_cost_modifiers = perf_ctx
        .map(BattlefieldAbilityContext::has_activation_cost_modifiers)
        .unwrap_or_else(|| view.has_activated_ability_cost_modifiers())
        || view.source_has_activated_ability_cost_modifiers(source)
        || !game.effect_store.activation_cost_alternatives.is_empty();
    if !has_activation_cost_modifiers
        && facts.self_cost_reduction.is_none()
        && !activated.mana_cost.dynamic_mana_cost().is_some_and(activation_price_needs_target)
    {
        // The precheck already validated the printed activation costs, so when
        // nothing can modify them we can stop after target legality.
        if let Some(perf_ctx) = perf_ctx {
            perf_ctx.add_total_ms(total_started_at.elapsed_ms());
        }
        return true;
    }

    let ability = Some(&facts);
    let payable = |targets: &[Target]| {
        let total_cost = calculate_effective_activation_total_cost_with_view(
            game, controller, source, &activated.mana_cost, targets, ability, view,
        );
        let loyalty_costs_payable = match total_cost.kind() {
            ironsmith_core::TotalCostKind::All(costs) => loyalty_negative_costs_payable(game, source, costs),
            ironsmith_core::TotalCostKind::OneOf(branches) => branches.iter().any(|branch| {
                branch.as_all().is_some_and(|costs| loyalty_negative_costs_payable(game, source, costs))
            }),
        };
        (!activated.is_loyalty_ability() || loyalty_costs_payable)
            && activation_total_cost_is_payable_with_view(
                game, controller, source, &total_cost, view,
                activated.payment_reason(game, source, controller),
            )
    };
    // Price a one-target activation against each legal announcement. Equip
    // reductions based on the chosen creature's power/color cannot be priced
    // with an empty target list before that creature has been chosen.
    let requirements = crate::game_loop::extract_target_requirements_from_program_with_modes(
        game, &activated.effects, controller, Some(source), None,
    );
    let can_pay = if let [requirement] = requirements.as_slice()
        && requirement.max_targets == Some(1)
        && requirement.aggregate_constraint.is_none()
    {
        (requirement.min_targets == 0 && payable(&[]))
            || requirement.legal_targets.iter().any(|target| {
                (requirement.legal_target_sets.is_empty()
                    || requirement.legal_target_sets.iter().any(|set| set.as_slice() == [*target]))
                    && payable(&[*target])
            })
    } else if let [first, second] = requirements.as_slice()
        && requirements.iter().all(|r| r.min_targets == 1 && r.max_targets == Some(1))
    {
        // A reduction can depend on both targets of an activation. Price
        // only complete announcements, including cross-target constraints.
        let contexts = requirements.iter()
            .map(|r| crate::decisions::context::TargetRequirementContext {
                description: r.description.clone(),
                legal_targets: r.legal_targets.clone(),
                legal_target_sets: r.legal_target_sets.clone(),
                aggregate_constraint: r.aggregate_constraint.clone(),
                min_targets: r.min_targets,
                max_targets: r.max_targets,
                additional_target_budget: r.additional_target_budget,
                distinct_player_group: r.distinct_player_group,
                shared_player_group: r.shared_player_group.clone(),
            })
            .collect::<Vec<_>>();
        first.legal_targets.iter().any(|a| second.legal_targets.iter().any(|b| {
            let pair = [*a, *b];
            crate::targeting::validate_flat_target_assignment(&contexts, &pair)
                && payable(&pair)
        }))
    } else {
        payable(&[])
    };
    if let Some(perf_ctx) = perf_ctx {
        perf_ctx.add_cost_build_ms(cost_started_at.elapsed_ms());
        perf_ctx.add_total_ms(total_started_at.elapsed_ms());
    }
    can_pay
}

/// Compute legal commander actions for a player (casting from command zone).
///
/// These are kept separate from regular legal actions so they can be accessed
/// via 'C' input rather than numeric indices.
pub fn compute_commander_actions(
    game: &GameState,
    player: PlayerId,
) -> Result<Vec<LegalAction>, crate::effects::ExecutionError> {
    // Without commanders there is nothing to offer; don't build a query.
    if game.player(player).is_none_or(|player| player.get_commanders().is_empty()) {
        return Ok(Vec::new());
    }
    with_complete_legality_query(game, |checked| {
        Ok(compute_commander_actions_checked(checked, player))
    })
}

fn compute_commander_actions_checked(game: &GameState, player: PlayerId) -> Vec<LegalAction> {
    let mut actions = Vec::new();
    let view = DerivedGameView::new(game);

    // Check for commanders that can be cast from command zone
    if let Some(player_obj) = game.player(player) {
        for &commander_id in player_obj.get_commanders() {
            if let Some(current_id) = game.current_commander_object(commander_id)
                && requested_action_source(current_id)
                && let Some(commander) = game.object(current_id)
            {
                // Only if the commander is in the command zone
                if commander.zone != Zone::Command {
                    continue;
                }
                // CR 903.8 / 601.2b: casting from the command zone offers every
                // choice a cast from hand would (alternative costs, the other
                // face or Adventure half, face down); commander tax is then
                // added to whichever total cost was chosen.
                let mut methods = vec![CastingMethod::Normal];
                if spell_can_be_cast_face_down(game, commander) {
                    methods.push(CastingMethod::FaceDown);
                }
                if spell_has_castable_linked_other_half(game, commander) {
                    methods.push(CastingMethod::SplitOtherHalf);
                }
                for casting_method in methods {
                    if can_cast_spell_with_view(game, player, commander, &casting_method, &view) {
                        actions.push(LegalAction::CastSpell {
                            spell_id: current_id,
                            from_zone: Zone::Command,
                            casting_method,
                        });
                    }
                }
                for (idx, alt_cast) in commander.alternative_casts.iter().enumerate() {
                    // Alternatives that aren't tied to another zone (dash,
                    // blitz, evoke, emerge, prowl...) report the hand as
                    // their casting zone.
                    if alt_cast.cast_from_zone() == Zone::Hand
                        && !alt_cast.requires_cast_from_hand()
                        && can_cast_with_alternative_from_hand_with_view(
                            game, player, commander, current_id, alt_cast, &view,
                        )
                    {
                        actions.push(LegalAction::CastSpell {
                            spell_id: current_id,
                            from_zone: Zone::Command,
                            casting_method: CastingMethod::Alternative(idx),
                        });
                    }
                }
                // Cost-replacement grants from other permanents ("you may pay
                // {W}{U}{B}{R}{G} rather than pay the mana cost for spells you
                // cast": Fist of Suns, Jodah) are registered for hand casts but
                // apply to any spell you cast, the commander included. Lookups
                // for `Zone::Command` read those hand grants
                // (`alternative_cast_grant_zone`), while the cast method keeps
                // the command zone as its origin and commander tax still applies.
                let granted_casts =
                    view.granted_alternative_casts_for_card(current_id, Zone::Command, player);
                let base_alt_idx = commander.alternative_casts.len();
                for (offset, grant) in granted_casts.iter().enumerate() {
                    if grant.method.cast_from_zone() != Zone::Hand
                        || grant.method.requires_cast_from_hand()
                        || !grant_usage_limit_allows(
                            game,
                            player,
                            grant.permission_identity.as_ref(),
                            grant.usage_limit,
                        )
                        || !can_cast_with_alternative_from_hand_with_view(
                            game,
                            player,
                            commander,
                            current_id,
                            &grant.method,
                            &view,
                        )
                    {
                        continue;
                    }
                    actions.push(LegalAction::CastSpell {
                        spell_id: current_id,
                        from_zone: Zone::Command,
                        casting_method: CastingMethod::PlayFrom {
                            source: grant.source_id,
                            zone: Zone::Command,
                            use_alternative: Some(base_alt_idx + offset),
                        },
                    });
                }
            }
        }
    }

    actions
}

pub(crate) fn commander_action_indices(actions: &[LegalAction]) -> Vec<usize> {
    actions
        .iter()
        .enumerate()
        .filter_map(|(index, action)| match action {
            LegalAction::CastSpell {
                from_zone: Zone::Command,
                ..
            } => Some(index),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod land_enumeration_failure_tests {
    use super::*;
    use crate::ability::{Ability, AbilityKind};
    use crate::card::LinkedFaceLayout;
    use crate::cards::CardDefinitionBuilder;
    use crate::continuous::{ContinuousEffect, EffectTarget, Modification};
    use crate::ids::CardId;
    use crate::static_abilities::{StaticAbility, StaticAbilityId, StaticAbilityKind};

    /// Finite for the real front face, deliberately nonconvergent only after
    /// the isolated land-face proposal has been installed. This ensures an
    /// outer successful discovery cannot hide the inner query's typed error.
    #[derive(Debug, Clone)]
    struct RegrantOnlyForBackFace;
    impl StaticAbilityKind for RegrantOnlyForBackFace {
        fn id(&self) -> StaticAbilityId {
            StaticAbilityId::GrantObjectAbilityForFilter
        }
        fn display(&self) -> String {
            "Back-face discovery failure fixture".into()
        }
        fn generate_effects(
            &self,
            source: ObjectId,
            controller: PlayerId,
            game: &GameState,
        ) -> Vec<ContinuousEffect> {
            if !game
                .objects_in_deterministic_order()
                .iter()
                .any(|object| object.name.as_str() == "Unbounded back")
            {
                return Vec::new();
            }
            let AbilityKind::Static(parent) = &game.object(source).unwrap().abilities[0].kind
            else {
                panic!("fixture parent");
            };
            vec![ContinuousEffect::new(
                source,
                controller,
                EffectTarget::Source,
                Modification::AddAbility(parent.clone()),
            )]
        }
    }

    #[test]
    fn every_land_origin_propagates_selected_face_discovery_failure_without_publishing_partial_actions()
     {
        // Authored only; no execution before the campaign validation gate.
        for (zone, adventure) in [
            (Zone::Hand, false),
            (Zone::Graveyard, false),
            (Zone::Exile, false),
            (Zone::Library, false),
            (Zone::OutsideGame, false),
            (Zone::Exile, true),
        ] {
            let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
                game.set_static_effect_discovery_limits(crate::static_ability_processor::StaticEffectDiscoveryLimits { max_rounds: 2, ..Default::default() });
            let player = PlayerId::from_index(0);
            game.turn.active_player = player;
            game.turn.priority_player = Some(player);
            game.turn.phase = crate::game_state::Phase::FirstMain;
            game.turn.step = None;
            let host = CardDefinitionBuilder::new(CardId::new(), "Finite front query host")
                .card_types(vec![crate::types::CardType::Artifact])
                .with_ability(Ability::static_ability(StaticAbility::new(
                    RegrantOnlyForBackFace,
                )))
                .build();
            game.create_object_from_definition(&host, player, Zone::Battlefield);
            if zone != Zone::Hand && !adventure {
                let mut spec = crate::grant::GrantSpec::play_from_graveyard();
                spec.zone = zone;
                let permission = CardDefinitionBuilder::new(CardId::new(), "Exact zone permission")
                    .card_types(vec![crate::types::CardType::Artifact])
                    .with_ability(Ability::static_ability(StaticAbility::grants(spec)))
                    .build();
                game.create_object_from_definition(&permission, player, Zone::Battlefield);
            }
            let front_id = CardId::new();
            let back_id = CardId::new();
            let front = CardDefinitionBuilder::new(front_id, "Finite front")
                .card_types(vec![crate::types::CardType::Land])
                .other_face(back_id)
                .other_face_name("Unbounded back")
                .linked_face_layout(LinkedFaceLayout::TransformLike)
                .build();
            let back = CardDefinitionBuilder::new(back_id, "Unbounded back")
                .card_types(vec![crate::types::CardType::Land])
                .other_face(front_id)
                .other_face_name("Finite front")
                .linked_face_layout(LinkedFaceLayout::TransformLike)
                .build();
            game.register_linked_face_definition(&front);
            game.register_linked_face_definition(&back);
            let candidate = game.create_object_from_definition(&front, player, zone);
            if adventure {
                game.set_adventure_exiled_for(candidate, player);
            }
            game.continuous_query_snapshot()
                .expect("unselected face is finite");
            for scoped in [false, true] {
                let result = if scoped {
                    compute_actions_for_source(&game, player, Some(candidate))
                } else {
                    compute_legal_actions(&game, player)
                };
                assert!(matches!(result, Err(crate::effects::ExecutionError::ContinuousDiscovery(
                    crate::static_ability_processor::StaticEffectDiscoveryError::RoundLimit { .. }))),
                    "zone={zone:?}, adventure={adventure}, scoped={scoped}: {result:?}");
                assert_eq!(
                    game.object(candidate).unwrap().name.as_str(),
                    "Finite front"
                );
                assert_eq!(game.object(candidate).unwrap().zone, zone);
            }
        }
    }
    #[test]
    fn granted_spell_enumeration_propagates_selected_face_discovery_failure() {
        for zone in [
            Zone::Graveyard,
            Zone::Exile,
            Zone::Library,
            Zone::OutsideGame,
        ] {
            let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
                game.set_static_effect_discovery_limits(crate::static_ability_processor::StaticEffectDiscoveryLimits { max_rounds: 2, ..Default::default() });
            let player = PlayerId::from_index(0);
            game.turn.active_player = player;
            game.turn.priority_player = Some(player);
            game.turn.phase = crate::game_state::Phase::FirstMain;
            game.turn.step = None;
            let host = CardDefinitionBuilder::new(CardId::new(), "Finite spell query host")
                .card_types(vec![crate::types::CardType::Artifact])
                .with_ability(Ability::static_ability(StaticAbility::new(
                    RegrantOnlyForBackFace,
                )))
                .build();
            game.create_object_from_definition(&host, player, Zone::Battlefield);
            let mut spec = crate::grant::GrantSpec::play_from_graveyard();
            spec.zone = zone;
            spec.filter = crate::target::ObjectFilter::creature();
            spec.top_card_only = zone == Zone::Library;
            let permission = CardDefinitionBuilder::new(CardId::new(), "Chosen-face permission")
                .card_types(vec![crate::types::CardType::Artifact])
                .with_ability(Ability::static_ability(StaticAbility::grants(spec)))
                .build();
            game.create_object_from_definition(&permission, player, Zone::Battlefield);
            let front_id = CardId::new();
            let back_id = CardId::new();
            let front = CardDefinitionBuilder::new(front_id, "Finite front")
                .card_types(vec![crate::types::CardType::Artifact])
                .mana_cost(crate::ManaCost::new())
                .other_face(back_id)
                .other_face_name("Unbounded back")
                .linked_face_layout(LinkedFaceLayout::TransformLike)
                .build();
            let back = CardDefinitionBuilder::new(back_id, "Unbounded back")
                .card_types(vec![crate::types::CardType::Creature])
                .mana_cost(crate::ManaCost::new())
                .power_toughness(crate::card::PowerToughness::fixed(2, 2))
                .other_face(front_id)
                .other_face_name("Finite front")
                .linked_face_layout(LinkedFaceLayout::TransformLike)
                .build();
            game.register_linked_face_definition(&front);
            game.register_linked_face_definition(&back);
            let card = game.create_object_from_definition(&front, player, zone);
            game.continuous_query_snapshot()
                .expect("front query is finite");
            for scoped in [false, true] {
                let result = if scoped {
                    compute_actions_for_source(&game, player, Some(card))
                } else {
                    compute_legal_actions(&game, player)
                };
                assert!(
                    matches!(
                        result,
                        Err(crate::effects::ExecutionError::ContinuousDiscovery(_))
                    ),
                    "{zone:?}: {result:?}"
                );
                assert_eq!(game.object(card).unwrap().name.as_str(), "Finite front");
                assert_eq!(game.object(card).unwrap().zone, zone);
            }
        }
    }
}
