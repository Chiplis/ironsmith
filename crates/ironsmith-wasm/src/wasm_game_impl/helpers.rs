impl Default for WasmGame {
    fn default() -> Self {
        Self::new()
    }
}

pub(super) fn build_action_view(
    game: &GameState,
    perspective: PlayerId,
    viewed_cards: Option<&ActiveViewedCards>,
    index: usize,
    action: &LegalAction,
    face_up_cost: Option<&str>,
) -> ActionView {
    let (kind, object_id, ability_index, from_zone, mut to_zone) = action_drag_metadata(action);
    let (drag_requires_targets, drag_requires_modes) =
        action_drag_decision_metadata(game, perspective, action);
    if let LegalAction::UsePregameAction {
        card_id,
        ability_index,
    } = action
        && matches!(
            pregame_action_kind(game, *card_id, *ability_index),
            Some(ironsmith::static_abilities::PregameActionKind::RevealFromOpeningHand(_))
        )
    {
        to_zone = None;
    }
    let source_visible = object_id
        .map(ObjectId::from_raw)
        .is_none_or(|id| object_visible_to_perspective(game, perspective, viewed_cards, id));
    // A turn-face-up cost is printed on the hidden face (CR 708.2), so only a
    // player who may look at that face sees it until the permanent turns over.
    let face_up_cost = face_up_cost.filter(|_| {
        turn_face_up_permanent(action)
            .is_none_or(|id| crate::hidden_object_viewable_by_player(game, id, perspective))
    });
    ActionView {
        index,
        label: if source_visible {
            describe_action_with_face_up_cost(game, action, face_up_cost)
        } else {
            redacted_action_label(action)
        },
        kind: kind.to_string(),
        object_id: source_visible.then_some(object_id).flatten(),
        ability_index,
        mana_payment_available: None,
        payment_proven: None,
        payment_unknown: false,
        from_zone: source_visible.then_some(from_zone).flatten(),
        to_zone: source_visible.then_some(to_zone).flatten(),
        drag_requires_targets: source_visible && drag_requires_targets,
        drag_requires_modes: source_visible && drag_requires_modes,
        action_ref: priority_action_ref_for_game(game, action),
    }
}

/// [`priority_action_ref`] plus the public face-down cast kind of a face-down
/// cast, read from the caster's engine (which knows the card).
pub(super) fn priority_action_ref_for_game(
    game: &GameState,
    action: &LegalAction,
) -> PriorityActionRef {
    let mut action_ref = priority_action_ref(action);
    attach_private_cost_reservation(game, action, &mut action_ref);

    if let PriorityActionRef::CastSpell {
        spell_id,
        casting_method,
        ..
    } = &mut action_ref
        && let CastingMethodRef::FaceDown { face_down_kind, face_down_permission_source }
            | CastingMethodRef::FaceDownPlayFrom { face_down_kind, face_down_permission_source, .. } = casting_method.origin_method_mut()
        && let Some(spell) = game.object(ObjectId::from_raw(*spell_id))
    {
        let kind = ironsmith::decision::face_down_cast_kind(game, spell);
        *face_down_kind = kind.map(|kind| kind.as_str().to_string());
        *face_down_permission_source = kind
            .and_then(|kind| kind.permission_source())
            .map(|source| source.0);
    }
    action_ref
}

/// The action ref without the public face-down cast kind, which the engine's
/// legal actions never carry.
fn action_ref_for_matching(action_ref: &PriorityActionRef) -> PriorityActionRef {
    let mut normalized = action_ref.clone();
    clear_private_cost_reservation(&mut normalized);

    if let PriorityActionRef::CastSpell {
        casting_method,
        ..
    } = &mut normalized
        && let CastingMethodRef::FaceDown { face_down_kind, face_down_permission_source }
            | CastingMethodRef::FaceDownPlayFrom { face_down_kind, face_down_permission_source, .. } = casting_method.origin_method_mut()
    {
        *face_down_kind = None;
        *face_down_permission_source = None;
    }
    normalized
}

#[cfg(test)]
mod exact_permission_adapter_tests {
    use super::*;
    use ironsmith::alternative_cast::{CastingMethod, GrantSelection};
    use ironsmith::game_state::FaceDownCastKind;
    use ironsmith::grant_registry::{GrantPermissionIdentity, GrantSource, PlayFromConstraints};
    use ironsmith_core::value_model::ManaSpendMode;

    #[test]
    fn complete_menu_matching_rechecks_live_permissions_and_ignores_a_stale_action_index() {
        let _ids = crate::test_id_counter_guard();
        let mut game = GameState::new(vec!["A".into(), "B".into()], 20);
        let player = PlayerId(0);
        game.turn.active_player = player;
        game.turn.priority_player = Some(player);
        game.turn.phase = ironsmith::Phase::FirstMain;
        game.turn.step = None;
        let source_card = ironsmith::CardBuilder::new(CardId::new(), "Permission source")
            .card_types(vec![CardType::Enchantment]).build();
        let source = game.create_object_from_card(&source_card, player, Zone::Battlefield);
        let spell_card = ironsmith::CardBuilder::new(CardId::new(), "Exiled spell")
            .card_types(vec![CardType::Sorcery]).mana_cost(ironsmith::mana::ManaCost::new()).build();
        let spell = game.create_object_from_card(&spell_card, player, Zone::Exile);
        for _ in 0..2 {
            game.effect_store.grant_registry.grant_play_from_to_card(spell, Zone::Exile, player,
                PlayFromConstraints { cast_mana_spend_mode: ManaSpendMode::AnyColor, ..Default::default() },
                GrantSource::Effect { source_id: source, expires_end_of_turn: u32::MAX });
        }
        let actions = ironsmith::decision::compute_actions_assuming_mana_for_presentation(&game, player, Some(spell)).unwrap();
        let casts = actions.into_iter().filter(|action| matches!(action,
            LegalAction::CastSpell { casting_method: CastingMethod::ExactPermission { .. }, .. })).collect::<Vec<_>>();
        assert_eq!(casts.len(), 2, "each stored grant has its own identity");
        let first = casts[0].clone();
        let second = casts[1].clone();
        let priority = ironsmith::decisions::context::PriorityContext::new(
            &game, player, vec![second.clone(), first.clone()],
        ).unwrap();
        let reference = priority_action_ref(&first);
        assert_eq!(resolve_priority_action(&game, &priority, Some(0), Some(&reference)).unwrap(), Some(first.clone()));
        let other_menu = ironsmith::decisions::context::PriorityContext::new(
            &game, player, vec![second],
        ).unwrap();
        assert_eq!(resolve_priority_action(&game, &other_menu, Some(0), Some(&reference)).unwrap(), Some(first));
        let mut forged = reference.clone();
        if let PriorityActionRef::CastSpell { casting_method: CastingMethodRef::ExactPermission { permission, .. }, .. } = &mut forged {
            permission.source = 99;
        }
        assert!(resolve_priority_action(&game, &priority, Some(1), Some(&forged)).unwrap().is_none());
        game.effect_store.grant_registry.remove_grants_from_source(source);
        assert!(resolve_priority_action(&game, &priority, None, Some(&reference)).unwrap().is_none(),
            "a cached menu cannot revive a revoked permission");
    }

    #[test]
    fn wrapped_face_down_decoration_and_normalization_keep_all_permission_selectors() {
        let _ids = crate::test_id_counter_guard();
        let mut game = GameState::new(vec!["A".into(), "B".into()], 20);
        let player = PlayerId(0);
        let spell = game.create_hidden_card_placeholder(player, Zone::Exile, 0, "exact-face-down".into());
        game.set_hidden_face_down_cast_claim(spell, FaceDownCastKind::Disguise);
        let source = ObjectId::from_raw(24);
        let permission = GrantSelection { identity: GrantPermissionIdentity::Stored(71), source, index: 1 };
        let origin = CastingMethod::FaceDownPlayFrom { source, zone: Zone::Exile };
        for casting_method in [
            CastingMethod::ExactPermission { origin: Box::new(origin.clone()), permission: permission.clone() },
            CastingMethod::AlternativePrice { origin: Box::new(origin), origin_permission: Some(permission.clone()),
                price: GrantSelection { identity: GrantPermissionIdentity::Stored(72), source, index: 2 }, prototype: None },
        ] {
            let action = LegalAction::CastSpell { spell_id: spell, from_zone: Zone::Exile, casting_method };
            let decorated = priority_action_ref_for_game(&game, &action);
            assert_eq!(face_down_cast_claim_for_action_ref(&decorated), Some((spell, FaceDownCastKind::Disguise)));
            assert_eq!(action_ref_for_matching(&decorated), priority_action_ref(&action));
            let json = serde_json::to_value(&decorated).unwrap();
            assert_eq!(json["casting_method"]["origin"]["face_down_kind"], "disguise");
            let selector = json["casting_method"].get("permission")
                .or_else(|| json["casting_method"].get("origin_permission")).unwrap();
            assert_eq!(*selector, serde_json::json!({ "source": 24, "index": 1 }));
            assert_eq!(action_drag_decision_metadata(&game, player, &action), (false, false));
        }
        let permission_claim = PriorityActionRef::CastSpell {
            spell_id: spell.0, from_zone: "exile".into(),
            casting_method: CastingMethodRef::ExactPermission {
                origin: Box::new(CastingMethodRef::FaceDownPlayFrom { source: source.0, zone: "exile".into(),
                    face_down_kind: Some("permission".into()), face_down_permission_source: Some(25) }),
                permission: GrantSelectionRef { source: source.0, index: 1 },
            },
        };
        assert_eq!(face_down_cast_claim_for_action_ref(&permission_claim),
            Some((spell, FaceDownCastKind::Permission { source: ObjectId::from_raw(25) })));
    }

    #[test]
    fn hidden_placeholder_regeneration_compares_the_complete_exact_ref() {
        let _ids = crate::test_id_counter_guard();
        let mut game = GameState::new(vec!["A".into(), "B".into()], 20);
        let player = PlayerId(0);
        game.turn.active_player = player;
        game.turn.priority_player = Some(player);
        game.turn.phase = ironsmith::game_state::Phase::FirstMain;
        game.turn.step = None;
        game.player_mut(player).unwrap().mana_pool.add(ManaSymbol::Colorless, 20);
        let card = ironsmith::CardBuilder::new(CardId::new(), "Permission source")
            .card_types(vec![CardType::Enchantment]).build();
        let source = game.create_object_from_card(&card, player, Zone::Battlefield);
        let spell = game.create_hidden_card_placeholder(player, Zone::Exile, 0, "exact-hidden-claim".into());
        game.set_face_down(spell);
        game.effect_store.grant_registry.grant_play_from_to_card(spell, Zone::Exile, player,
            PlayFromConstraints { cast_mana_spend_mode: ManaSpendMode::AnyColor, ..Default::default() },
            GrantSource::Effect { source_id: source, expires_end_of_turn: u32::MAX });
        let stale = ironsmith::decisions::context::PriorityContext::new(&game, player, vec![]).unwrap();
        let reference = PriorityActionRef::CastSpell { spell_id: spell.0, from_zone: "exile".into(),
            casting_method: CastingMethodRef::ExactPermission {
                origin: Box::new(CastingMethodRef::FaceDownPlayFrom { source: source.0, zone: "exile".into(),
                    face_down_kind: Some("morph".into()), face_down_permission_source: None }),
                permission: GrantSelectionRef { source: source.0, index: 0 },
            } };
        assert!(resolve_priority_action(&game, &stale, None, Some(&reference)).unwrap().is_none());
        let (claimed_spell, kind) = face_down_cast_claim_for_action_ref(&reference).unwrap();
        game.set_hidden_face_down_cast_claim(claimed_spell, kind);
        assert!(resolve_priority_action(&game, &stale, None, Some(&reference)).unwrap().is_none(),
            "a public kind claim alone cannot bypass the unseen-exile intent");
        let intent = PriorityActionRef::CastExiledCardFaceDown { card_id: spell.0, incarnation: Some(0),
            permission: GrantSelectionRef { source: source.0, index: 0 } };
        let resolved = resolve_priority_action(&game, &stale, None, Some(&intent)).unwrap().unwrap();
        assert_eq!(priority_action_ref_for_game(&game, &resolved), intent);
        for (bad_source, bad_index) in [(source.0, 1), (spell.0, 0)] {
            let mut forged = intent.clone();
            if let PriorityActionRef::CastExiledCardFaceDown { permission, .. } = &mut forged {
                permission.source = bad_source;
                permission.index = bad_index;
            }
            assert!(resolve_priority_action(&game, &stale, Some(0), Some(&forged)).unwrap().is_none());
        }
        let mut deferred = stale.clone();
        deferred.analysis_complete = false;
        assert_eq!(resolve_priority_action(&game, &deferred, None, Some(&intent)).unwrap(), Some(resolved));
    }

    #[test]
    fn exact_permissions_preserve_origin_labels_and_payment_context() {
        let _ids = crate::test_id_counter_guard();
        let mut game = GameState::new(vec!["A".into(), "B".into()], 20);
        let player = PlayerId(0);
        let card = ironsmith::CardBuilder::new(CardId::new(), "Example spell").build();
        let spell = game.create_object_from_card(&card, player, Zone::Exile);
        let source = ObjectId::from_raw(24);
        for origin in [
            CastingMethod::PlayFrom { source, zone: Zone::Exile, use_alternative: None },
            CastingMethod::PlayFrom { source, zone: Zone::Exile, use_alternative: Some(0) },
            CastingMethod::SplitOtherHalfPlayFrom { source, zone: Zone::Exile, use_alternative: None },
            CastingMethod::FaceDownPlayFrom { source, zone: Zone::Exile },
        ] {
            let exact = CastingMethod::ExactPermission { origin: Box::new(origin.clone()),
                permission: GrantSelection { identity: GrantPermissionIdentity::Stored(71), source, index: 0 } };
            let action = |casting_method| LegalAction::CastSpell { spell_id: spell, from_zone: Zone::Exile, casting_method };
            assert_eq!(describe_action_with_face_up_cost(&game, &action(exact.clone()), None),
                describe_action_with_face_up_cost(&game, &action(origin.clone()), None));
            let mut pending = ironsmith::game_loop::PendingCast::new(
                spell, Zone::Exile, player, ironsmith::provenance::ProvNodeId::default(),
                CastStage::PayingMana, Some(2), Vec::new(), origin,
                ironsmith::cost::OptionalCostsPaid::new(0), None, spell,
            );
            pending.base_mana_cost_waived = true;
            let old_context = cast_payment_cost_context(&game, &pending);
            pending.casting_method = exact;
            assert_eq!(cast_payment_cost_context(&game, &pending), old_context);
        }
    }
}

/// The hidden card and public cast kind of a face-down cast ref.
pub(super) fn face_down_cast_claim_for_action_ref(
    action_ref: &PriorityActionRef,
) -> Option<(ObjectId, ironsmith::game_state::FaceDownCastKind)> {
    let PriorityActionRef::CastSpell {
        spell_id,
        casting_method,
        ..
    } = action_ref
    else {
        return None;
    };
    let (CastingMethodRef::FaceDown { face_down_kind, face_down_permission_source }
        | CastingMethodRef::FaceDownPlayFrom { face_down_kind, face_down_permission_source, .. }) = casting_method.origin_method()
    else {
        return None;
    };
    let kind = ironsmith::game_state::FaceDownCastKind::from_wire(
        face_down_kind.as_deref()?,
        face_down_permission_source.map(ObjectId::from_raw),
    )?;
    Some((ObjectId::from_raw(*spell_id), kind))
}

fn activation_mana_payment_available(
    game: &GameState,
    payer: PlayerId,
    action: &LegalAction,
    planner: &mut impl FnMut(&ironsmith::mana_payment::ManaPaymentRequest) -> Option<bool>,
) -> Option<bool> {
    use ironsmith::ability::AbilityKind;
    use ironsmith::mana_payment::{
        ManaPaymentRequest,
    };

    let (LegalAction::ActivateAbility {
        source,
        ability_index,
    }
    | LegalAction::ActivateManaAbility {
        source,
        ability_index,
    }) = action
    else {
        return None;
    };
    let characteristics = game.current_characteristics(*source)?;
    let AbilityKind::Activated(activated) = &characteristics.abilities.get(*ability_index)?.kind
    else {
        return None;
    };

    fn check_cost(
        game: &GameState,
        payer: PlayerId,
        source: ObjectId,
        cost: &ironsmith::cost::TotalCost,
        minimum_x: u32,
        reason: ironsmith::costs::PaymentReason,
        planner: &mut impl FnMut(&ManaPaymentRequest) -> Option<bool>,
    ) -> Option<bool> {
        match cost.kind() {
            ironsmith_core::TotalCostKind::OneOf(branches) => {
                let mut unknown = false;
                for branch in branches {
                    match check_cost(game, payer, source, branch, minimum_x, reason, planner) {
                        Some(true) => return Some(true),
                        None => unknown = true,
                        Some(false) => {}
                    }
                }
                if unknown { None } else { Some(false) }
            }
            ironsmith_core::TotalCostKind::All(costs) => {
                if costs
                    .iter()
                    .any(|cost| cost.dynamic_mana_cost_ref().is_some())
                {
                    return None;
                }
                // Combine components: the same mana must not pay two costs.
                let mut mana = ironsmith::mana::ManaCost::new();
                for cost in costs.iter().filter_map(|cost| cost.mana_cost_ref()) {
                    mana = mana.combined_with(cost);
                }
                if mana.is_empty() { return Some(true); }
                let mut request = ManaPaymentRequest::new(
                    payer,
                    source,
                    reason,
                    mana,
                )
                .with_x(minimum_x)
                .with_spend_policy(game.mana_spend_policy_for_reason(payer, Some(source), reason));
                request.life_payments = game.player_mana_life_payments_for_cost(
                    payer,
                    Some(source),
                    request.reason,
                    &request.cost,
                );
                if costs.iter().any(|cost| cost.requires_tap()) {
                    request.preferences.excluded_sources.push(source);
                }
                planner(&request)
            }
        }
    }

    let cost = ironsmith::decision::calculate_effective_activation_total_cost_for_ability(
        game,
        payer,
        *source,
        &activated.mana_cost,
        &[],
        Some(&ironsmith::decision::ActivationCostAbility::of(
            game,
            payer,
            *source,
            activated,
        )),
    );
    let available = check_cost(
        game,
        payer,
        *source,
        &cost,
        activated.activation_x_minimum(),
        ironsmith::costs::PaymentReason::activation_of_kind(
            activated.keyword,
            matches!(action, LegalAction::ActivateManaAbility { .. }),
            activated.is_loyalty_ability(),
        ),
        planner,
    );
    if available != Some(false) {
        return available;
    }
    // A target-dependent discount cannot be priced before targets are chosen.
    // Leave these actions available instead of treating an estimate as failure.
    for object in game.objects_in_deterministic_order() {
        if let Some(current) = game.current_characteristics(object.id) {
            for ability in &current.abilities {
                if let AbilityKind::Static(static_ability) = &ability.kind
                    && static_ability
                        .activated_ability_cost_reduction()
                        .is_some_and(|reduction| reduction.condition.is_some())
                    && ability.functions_in(&object.zone)
                    && static_ability.is_active(game, object.id)
                {
                    return None;
                }
            }
        }
    }

    available
}

pub(super) fn build_untap_land_action_view(
    game: &GameState,
    perspective: PlayerId,
    viewed_cards: Option<&ActiveViewedCards>,
    index: usize,
    stable_id: u64,
) -> Option<ActionView> {
    let object = game
        .battlefield
        .iter()
        .filter_map(|id| game.object(*id).map(|obj| (*id, obj)))
        .find(|(_, obj)| obj.stable_id.0.0 == stable_id)?;
    let (object_id, object) = object;
    if !object.has_card_type(CardType::Land) || !game.is_tapped(object_id) {
        return None;
    }
    if !object_visible_to_perspective(game, perspective, viewed_cards, object_id) {
        return None;
    }

    Some(ActionView {
        index,
        label: format!("Untap {}", object.name),
        kind: "untap_land".to_string(),
        object_id: Some(object_id.0),
        ability_index: None,
        mana_payment_available: None,
        payment_proven: None,
        payment_unknown: false,
        from_zone: Some(zone_name(Zone::Battlefield)),
        to_zone: Some(zone_name(Zone::Battlefield)),
        drag_requires_targets: false,
        drag_requires_modes: false,
        action_ref: PriorityActionRef::UntapLand { stable_id },
    })
}

fn action_drag_decision_metadata(
    game: &GameState,
    perspective: PlayerId,
    action: &LegalAction,
) -> (bool, bool) {
    let LegalAction::CastSpell { spell_id, casting_method, .. } = action else {
        return (false, false);
    };
    if matches!(casting_method.origin_method(), ironsmith::alternative_cast::CastingMethod::FaceDown | ironsmith::alternative_cast::CastingMethod::FaceDownPlayFrom { .. }) {
        return (false, false);
    }
    let Some(spell) = game.object(*spell_id) else {
        return (false, false);
    };
    let Some(program) = spell.spell_effect.as_ref() else {
        return (false, false);
    };
    let caster = game.turn.priority_player.unwrap_or(perspective);
    let has_modes = program.all_effects().into_iter().any(|effect| {
        effect
            .modal_spec_with_context(game, caster, *spell_id)
            .is_some()
    });
    let requires_targets = !ironsmith::extract_target_requirements_from_program_with_modes(
        game,
        program,
        caster,
        Some(*spell_id),
        None,
    )
    .is_empty();
    (requires_targets, has_modes)
}

pub(super) fn action_drag_metadata(
    action: &LegalAction,
) -> (
    &'static str,
    Option<u64>,
    Option<usize>,
    Option<String>,
    Option<String>,
) {
    match action {
        LegalAction::PassPriority => ("pass_priority", None, None, None, None),
        LegalAction::ShortcutLoop => ("shortcut_loop", None, None, None, None),
        LegalAction::KeepOpeningHand => ("pass_priority", None, None, None, None),
        LegalAction::TakeMulligan => ("take_mulligan", None, None, None, None),
        LegalAction::ChoosePregameTeammate { .. } => ("choose_pregame_teammate", None, None, None, None),
        LegalAction::ContinuePregame => ("pass_priority", None, None, None, None),
        LegalAction::BeginGame => ("pass_priority", None, None, None, None),
        LegalAction::UsePregameAction { card_id, .. } => (
            "use_pregame_action",
            Some(card_id.0),
            None,
            Some(zone_name(Zone::Hand)),
            Some(zone_name(Zone::Battlefield)),
        ),
        LegalAction::OpenExiledCardForPlay { card_id, .. } => (
            "open_exiled_card_for_play", Some(card_id.0), None, Some(zone_name(Zone::Exile)), None,
        ),
        LegalAction::CastExiledCardFaceDown { card_id, .. } => (
            "cast_exiled_card_face_down", Some(card_id.0), None, Some(zone_name(Zone::Exile)), None,
        ),
        LegalAction::PlayLand { land_id } | LegalAction::PlayLandBackFace { land_id } => (
            "play_land",
            Some(land_id.0),
            None,
            Some(zone_name(Zone::Hand)),
            Some(zone_name(Zone::Battlefield)),
        ),
        LegalAction::CastSpell {
            spell_id,
            from_zone,
            ..
        } => (
            "cast_spell",
            Some(spell_id.0),
            None,
            Some(zone_name(*from_zone)),
            Some(zone_name(Zone::Stack)),
        ),
        LegalAction::ActivateAbility {
            source,
            ability_index,
        } => (
            "activate_ability",
            Some(source.0),
            Some(*ability_index),
            Some(zone_name(Zone::Battlefield)),
            Some(zone_name(Zone::Stack)),
        ),
        LegalAction::ActivateManaAbility {
            source,
            ability_index,
        } => (
            "activate_mana_ability",
            Some(source.0),
            Some(*ability_index),
            Some(zone_name(Zone::Battlefield)),
            None,
        ),
        LegalAction::TurnFaceUp {
            creature_id,
            method: _,
        } => (
            "turn_face_up",
            Some(creature_id.0),
            None,
            Some(zone_name(Zone::Battlefield)),
            Some(zone_name(Zone::Battlefield)),
        ),
        LegalAction::SpecialAction(action) => match action {
            ironsmith::special_actions::SpecialAction::PlayLand { card_id }
            | ironsmith::special_actions::SpecialAction::PlayLandBackFace { card_id } => (
                "special_action",
                Some(card_id.0),
                None,
                Some(zone_name(Zone::Hand)),
                Some(zone_name(Zone::Battlefield)),
            ),
            ironsmith::special_actions::SpecialAction::TurnFaceUp { permanent_id, .. } => (
                "special_action",
                Some(permanent_id.0),
                None,
                Some(zone_name(Zone::Battlefield)),
                Some(zone_name(Zone::Battlefield)),
            ),
            ironsmith::special_actions::SpecialAction::Suspend { card_id }
            | ironsmith::special_actions::SpecialAction::PrepareExile { card_id, .. }
            | ironsmith::special_actions::SpecialAction::PrepareGrantedExile { card_id, .. }
            | ironsmith::special_actions::SpecialAction::Foretell { card_id }
            | ironsmith::special_actions::SpecialAction::Plot { card_id }
            | ironsmith::special_actions::SpecialAction::PlotGranted { card_id } => (
                "special_action",
                Some(card_id.0),
                None,
                Some(zone_name(Zone::Hand)),
                Some(zone_name(Zone::Exile)),
            ),
            ironsmith::special_actions::SpecialAction::ActivateManaAbility {
                permanent_id,
                ability_index,
            } => (
                "special_action",
                Some(permanent_id.0),
                Some(*ability_index),
                Some(zone_name(Zone::Battlefield)),
                None,
            ),
            ironsmith::special_actions::SpecialAction::UnlockRoomDoor { room_id, .. } => (
                "special_action",
                Some(room_id.0),
                None,
                Some(zone_name(Zone::Battlefield)),
                Some(zone_name(Zone::Battlefield)),
            ),
            ironsmith::special_actions::SpecialAction::RollPlanarDie => {
                ("special_action", None, None, None, None)
            }
            ironsmith::special_actions::SpecialAction::TurnConspiracyFaceUp { conspiracy_id } => (
                "special_action",
                Some(conspiracy_id.0),
                None,
                Some(zone_name(Zone::Command)),
                Some(zone_name(Zone::Command)),
            ),
            ironsmith::special_actions::SpecialAction::Companion { card_id } => (
                "special_action",
                Some(card_id.0),
                None,
                Some(zone_name(Zone::OutsideGame)),
                Some(zone_name(Zone::Hand)),
            ),
            ironsmith::special_actions::SpecialAction::IgnoreAttachedRestriction {
                source_id,
                ability_index,
            }
            | ironsmith::special_actions::SpecialAction::IgnoreSourceEffect {
                source_id,
                ability_index,
            } => (
                "special_action",
                Some(source_id.0),
                Some(*ability_index),
                Some(zone_name(Zone::Battlefield)),
                None,
            ),
            ironsmith::special_actions::SpecialAction::PerformIntrinsicAction { source_id, ability_index } =>
                ("special_action", Some(source_id.0), Some(*ability_index), None, None),
            ironsmith::special_actions::SpecialAction::PayDelayedTrigger { .. }
            | ironsmith::special_actions::SpecialAction::PerformRepeatableManaPaymentAction {
                ..
            } => ("special_action", None, None, None, None),
            ironsmith::special_actions::SpecialAction::DiscardFromHand { card_id } => (
                "special_action",
                Some(card_id.0),
                None,
                Some(zone_name(Zone::Hand)),
                Some(zone_name(Zone::Graveyard)),
            ),
        },
    }
}

pub(super) fn zone_name(zone: Zone) -> String {
    match zone {
        Zone::Library => "library",
        Zone::Hand => "hand",
        Zone::Battlefield => "battlefield",
        Zone::Graveyard => "graveyard",
        Zone::Exile => "exile",
        Zone::Stack => "stack",
        Zone::Command => "command",
        Zone::Ante => "ante",
        Zone::OutsideGame => "outside_game",
    }
    .to_string()
}

fn pregame_action_kind(
    game: &GameState,
    card_id: ObjectId,
    ability_index: usize,
) -> Option<ironsmith::static_abilities::PregameActionKind> {
    let ability = game.object(card_id)?.abilities.get(ability_index)?;
    let ironsmith::ability::AbilityKind::Static(static_ability) = &ability.kind else {
        return None;
    };
    static_ability.pregame_action_kind()
}

#[cfg(test)]
pub(super) fn describe_action(game: &GameState, action: &LegalAction)
    -> Result<String, ironsmith::static_ability_processor::StaticEffectDiscoveryError> {
    let checked = game.continuous_query_snapshot()?;
    let game = &checked;
    let cost = match action {
        LegalAction::TurnFaceUp { creature_id, method } =>
            ironsmith::special_actions::turn_face_up_cost_display(game, *creature_id, *method)?,
        LegalAction::SpecialAction(ironsmith::special_actions::SpecialAction::TurnFaceUp { permanent_id, method }) =>
            ironsmith::special_actions::turn_face_up_cost_display(game, *permanent_id, *method)?,
        _ => None,
    };
    Ok(describe_action_with_face_up_cost(game, action, cost.as_deref()))
}

fn describe_action_with_face_up_cost(game: &GameState, action: &LegalAction, face_up_cost: Option<&str>) -> String {
    match action {
        LegalAction::PassPriority => "Pass priority".to_string(),
        LegalAction::ShortcutLoop => match game.loop_shortcut_offer() {
            Some(offer) => format!("Repeat loop ({})", offer.describe_per_lap(game)),
            None => "Repeat loop".to_string(),
        },
        LegalAction::KeepOpeningHand => "Keep hand".to_string(),
        LegalAction::TakeMulligan => "Mulligan".to_string(),
        LegalAction::ChoosePregameTeammate { player } => {
            format!("Let {} act first", game.player(*player).map_or("teammate", |p| p.name.as_str()))
        }
        LegalAction::ContinuePregame | LegalAction::BeginGame => "Pregame".to_string(),
        LegalAction::UsePregameAction {
            card_id,
            ability_index,
        } => match pregame_action_kind(game, *card_id, *ability_index) {
            Some(ironsmith::static_abilities::PregameActionKind::BeginOnBattlefield(_)) => {
                format!("Begin with {}", object_name(game, *card_id))
            }
            Some(ironsmith::static_abilities::PregameActionKind::RevealFromOpeningHand(_)) => {
                format!("Reveal {}", object_name(game, *card_id))
            }
            Some(
                ironsmith::static_abilities::PregameActionKind::MulliganExileHandDrawSameCount,
            ) => format!("Use {}", object_name(game, *card_id)),
            Some(ironsmith::static_abilities::PregameActionKind::ChooseColor) => {
                format!("Choose a color for {}", object_name(game, *card_id))
            }
            Some(ironsmith::static_abilities::PregameActionKind::ExileDraftedCardsBeforeShuffle(_)) => {
                format!("Reveal {}", object_name(game, *card_id))
            }
            Some(ironsmith::static_abilities::PregameActionKind::SourceSetup { .. }) => format!("Set up {}", object_name(game, *card_id)),
            Some(ironsmith::static_abilities::PregameActionKind::ChosenOutsideGame(spec)) => format!("Use chosen {}", spec.designation),
            None => format!("Use {}", object_name(game, *card_id)),
        },
        LegalAction::OpenExiledCardForPlay { .. } => "Play exiled card".into(),
        LegalAction::CastExiledCardFaceDown { .. } => "Cast exiled card face down".into(),
        LegalAction::PlayLand { land_id } => {
            let name = game.object(*land_id).map_or_else(
                || object_name(game, *land_id),
                |object| {
                    ironsmith::decision::linked_other_face_land_definition(game, object)
                        .map(|def| def.card.name)
                        .unwrap_or_else(|| object.name.to_string())
                },
            );
            format!("Play {}", name)
        }
        LegalAction::PlayLandBackFace { land_id } => {
            let name = game.object(*land_id).map_or_else(
                || object_name(game, *land_id),
                |object| {
                    ironsmith::decision::linked_back_face_land_definition(game, object)
                        .map(|def| def.card.name)
                        .unwrap_or_else(|| object.name.to_string())
                },
            );
            format!("Play {}", name)
        }
        LegalAction::CastSpell {
            spell_id,
            from_zone,
            casting_method,
        } => {
            let mut name = object_name(game, *spell_id);
            let mut qualifiers = Vec::new();

            match casting_method {
                ironsmith::alternative_cast::CastingMethod::ExactPermission { origin, .. } => {
                    return describe_action_with_face_up_cost(game, &LegalAction::CastSpell {
                        spell_id: *spell_id,
                        from_zone: *from_zone,
                        casting_method: origin.as_ref().clone(),
                    }, face_up_cost);
                }
                ironsmith::alternative_cast::CastingMethod::AlternativePrice { price, origin, prototype, .. } => {
                    if matches!(origin.as_ref(), ironsmith::alternative_cast::CastingMethod::SplitOtherHalf | ironsmith::alternative_cast::CastingMethod::SplitOtherHalfPlayFrom { .. })
                        && let Some(object) = game.object(*spell_id)
                        && let Some(face) = game.linked_face_definition_by_name_or_id(object.other_face_name.as_deref(), object.other_face)
                    { name = face.card.name.clone(); }
                    if matches!(origin.as_ref(), ironsmith::alternative_cast::CastingMethod::Fuse) {
                        qualifiers.push("fuse".to_string());
                    }
                    if let Some(object) = game.object(*spell_id)
                        && let Some(method) = ironsmith::alternative_cast::independent_price_method_name(
                            game, object.owner, object, price,
                        )
                    {
                        qualifiers.push(method.to_string());
                    }
                    qualifiers.push(format!("using {}", object_name(game, price.source)));
                    if prototype.is_some() { qualifiers.push("prototyped".into()); }
                    if *from_zone != Zone::Hand { qualifiers.push(format!("from {}", zone_display_name(*from_zone))); }
                }
                ironsmith::alternative_cast::CastingMethod::Normal => {
                    if *from_zone != Zone::Hand {
                        qualifiers.push(format!("from {}", zone_display_name(*from_zone)));
                    }
                }
                ironsmith::alternative_cast::CastingMethod::FaceDown => {
                    qualifiers.push("face down".to_string());
                }
                ironsmith::alternative_cast::CastingMethod::FaceDownPlayFrom {zone, ..} => {
                    qualifiers.push("face down".to_string());
                    qualifiers.push(format!("from {}", zone_display_name(*zone)));
                }
                ironsmith::alternative_cast::CastingMethod::SplitOtherHalf => {
                    if let Some(obj) = game.object(*spell_id)
                        && let Some(other_def) = game.linked_face_definition_by_name_or_id(
                            obj.other_face_name.as_deref(),
                            obj.other_face,
                        )
                    {
                        name = other_def.card.name.clone();
                    }
                    qualifiers.push("other half".to_string());
                }
                ironsmith::alternative_cast::CastingMethod::Fuse => {
                    qualifiers.push("fuse".to_string());
                }
                ironsmith::alternative_cast::CastingMethod::Alternative(index) => {
                    let method = game.object(*spell_id).and_then(|obj| {
                        obj.alternative_casts
                            .get(*index)
                            .map(|method| (obj, method))
                    });
                    if let Some((
                        obj,
                        ironsmith::alternative_cast::AlternativeCastingMethod::Disturb { .. },
                    )) = method
                        && let Some(other_def) = game.linked_face_definition_by_name_or_id(
                            obj.other_face_name.as_deref(),
                            obj.other_face,
                        )
                    {
                        name = other_def.card.name.clone();
                    }
                    let method_name = method
                        .map(|(_, m)| m.name().to_ascii_lowercase())
                        .unwrap_or_else(|| format!("alternative #{index}"));
                    qualifiers.push(method_name);
                }
                ironsmith::alternative_cast::CastingMethod::GrantedEscape { .. } => {
                    qualifiers.push("escape".to_string());
                }
                ironsmith::alternative_cast::CastingMethod::GrantedFlashback => {
                    qualifiers.push("flashback".to_string());
                }
                ironsmith::alternative_cast::CastingMethod::PlayFrom {
                    zone,
                    use_alternative,
                    ..
                } => {
                    if let Some(index) = use_alternative {
                        let alt = game
                            .object(*spell_id)
                            .and_then(|obj| {
                                ironsmith::decision::resolve_play_from_alternative_method(
                                    game,
                                    game.turn.priority_player.unwrap_or(obj.owner),
                                    obj,
                                    *zone,
                                    *index,
                                )
                            })
                            .map(|m| m.name().to_ascii_lowercase())
                            .unwrap_or_else(|| format!("alternative #{index}"));
                        qualifiers.push(alt);
                    }
                    qualifiers.push(format!("from {}", zone_display_name(*zone)));
                }
                ironsmith::alternative_cast::CastingMethod::SplitOtherHalfPlayFrom {
                    zone,
                    use_alternative,
                    ..
                } => {
                    if let Some(other_def) = game.object(*spell_id).and_then(|obj| {
                        game.linked_face_definition_by_name_or_id(
                            obj.other_face_name.as_deref(),
                            obj.other_face,
                        )
                    }) {
                        name = other_def.card.name.clone();
                    }
                    if let Some(index) = use_alternative {
                        let alt = game.object(*spell_id).and_then(|obj| {
                            ironsmith::decision::resolve_play_from_alternative_method(
                                game, game.turn.priority_player.unwrap_or(obj.owner), obj, *zone, *index,
                            )
                        }).map(|method| method.name().to_ascii_lowercase())
                            .unwrap_or_else(|| format!("alternative #{index}"));
                        qualifiers.push(alt);
                    }
                    qualifiers.push(format!("from {}", zone_display_name(*zone)));
                }
            }

            if qualifiers.is_empty() {
                format!("Cast {}", name)
            } else {
                format!("Cast {} ({})", name, qualifiers.join(", "))
            }
        }
        LegalAction::ActivateAbility {
            source,
            ability_index,
        } => {
            let name = object_name(game, *source);
            let ability_text = current_ability_action_text(game, *source, *ability_index);
            match ability_text {
                Some(text) => format!("Activate {}: {}", name, text),
                None => format!("Activate {} ability #{}", name, ability_index + 1),
            }
        }
        LegalAction::ActivateManaAbility {
            source,
            ability_index,
        } => {
            let name = object_name(game, *source);
            let ability_text = current_ability_action_text(game, *source, *ability_index);
            match ability_text {
                Some(text) => format!("Activate {}: {}", name, text),
                None => format!(
                    "Activate mana ability on {} (# {})",
                    name,
                    ability_index + 1
                ),
            }
        }
        LegalAction::TurnFaceUp {
            creature_id,
            ..
        } => {
            let cost_prefix =
                face_up_cost
                    .map(|cost| format!("{cost}: "))
                    .unwrap_or_default();
            format!(
                "{cost_prefix}Turn this face-down permanent face up. ({})",
                object_name(game, *creature_id)
            )
        }
        LegalAction::SpecialAction(action) => match action {
            ironsmith::special_actions::SpecialAction::PlayLand { card_id }
            | ironsmith::special_actions::SpecialAction::PlayLandBackFace { card_id } => {
                format!("Play {}", object_name(game, *card_id))
            }
            ironsmith::special_actions::SpecialAction::TurnFaceUp {
                permanent_id,
                ..
            } => {
                let cost_prefix = face_up_cost
                .map(|cost| format!("{cost}: "))
                .unwrap_or_default();
                format!(
                    "{cost_prefix}Turn this face-down permanent face up. ({})",
                    object_name(game, *permanent_id)
                )
            }
            ironsmith::special_actions::SpecialAction::Suspend { card_id } => {
                format!(
                    "{} {}",
                    ironsmith::special_actions::suspend_action_keyword(game, *card_id),
                    object_name(game, *card_id)
                )
            }
            ironsmith::special_actions::SpecialAction::PrepareGrantedExile {card_id,grant,..}=>format!("Prepare {} (source {})",object_name(game,*card_id),grant.source.0),
            ironsmith::special_actions::SpecialAction::PrepareExile { card_id, method_index, .. } => format!("Prepare {} (ability {})",object_name(game,*card_id),method_index+1),
            ironsmith::special_actions::SpecialAction::Foretell { card_id } => {
                format!("Foretell {}", object_name(game, *card_id))
            }
            ironsmith::special_actions::SpecialAction::Plot { card_id }
            | ironsmith::special_actions::SpecialAction::PlotGranted { card_id } => {
                match ironsmith::special_actions::plot_action_cost_label(game, action) {
                    Some(cost) => format!("Plot {} ({cost})", object_name(game, *card_id)),
                    None => format!("Plot {}", object_name(game, *card_id)),
                }
            }
            ironsmith::special_actions::SpecialAction::ActivateManaAbility {
                permanent_id, ..
            } => {
                format!(
                    "Activate mana ability on {}",
                    object_name(game, *permanent_id)
                )
            }
            ironsmith::special_actions::SpecialAction::UnlockRoomDoor { room_id, door } => {
                let door_name = ironsmith::special_actions::room_door_name(game, *room_id, *door)
                    .unwrap_or_else(|| object_name(game, *room_id));
                match ironsmith::special_actions::room_unlock_cost_display(game, *room_id, *door) {
                    Some(cost) => format!("{cost}: Unlock {door_name}"),
                    None => format!("Unlock {door_name}"),
                }
            }
            ironsmith::special_actions::SpecialAction::RollPlanarDie => game
                .planar_die_roll_cost(game.turn.priority_player.unwrap_or(game.turn.active_player))
                .map_or_else(
                    || "Roll the planar die".to_string(),
                    |cost| {
                        if cost == 0 {
                            "Roll the planar die".to_string()
                        } else {
                            format!("{{{cost}}}: Roll the planar die")
                        }
                    },
                ),
            ironsmith::special_actions::SpecialAction::TurnConspiracyFaceUp { conspiracy_id } => {
                format!("Turn conspiracy #{} face up", conspiracy_id.0)
            }
            ironsmith::special_actions::SpecialAction::Companion { card_id } => {
                format!(
                    "{{3}}: Put your companion {} into your hand",
                    object_name(game, *card_id)
                )
            }
            ironsmith::special_actions::SpecialAction::IgnoreAttachedRestriction {
                source_id,
                ability_index,
            } => {
                format!(
                    "{}: Ignore this effect until end of turn. ({})",
                    ironsmith::special_actions::ignore_attached_restriction_cost_display(
                        game,
                        *source_id,
                        *ability_index,
                    ),
                    object_name(game, *source_id)
                )
            }
            ironsmith::special_actions::SpecialAction::IgnoreSourceEffect {
                source_id,
                ability_index,
            } => {
                let cost = ironsmith::special_actions::ignore_source_effect_cost_display(
                    game,
                    *source_id,
                    *ability_index,
                )
                .unwrap_or_else(|| "Pay mana".to_string());
                format!(
                    "{cost}: Ignore this effect until end of turn. ({})",
                    object_name(game, *source_id)
                )
            }
            ironsmith::special_actions::SpecialAction::PayDelayedTrigger { .. } => {
                "Pay the pending delayed-trigger cost".to_string()
            }
            ironsmith::special_actions::SpecialAction::PerformIntrinsicAction { source_id, ability_index } =>
                ironsmith::special_actions::intrinsic_action_cost_display(game, *source_id, *ability_index)
                    .map(|cost| format!("{cost}: {}", ironsmith::special_actions::intrinsic_action_label(game, *source_id, *ability_index).unwrap_or_else(|| "Take special action".into())))
                    .unwrap_or_else(|| "Take special action".into()),
            ironsmith::special_actions::SpecialAction::DiscardFromHand { card_id } => {
                format!("Discard {}", object_name(game, *card_id))
            }
            ironsmith::special_actions::SpecialAction::PerformRepeatableManaPaymentAction {
                action_index,
            } => game
                .effect_store
                .repeatable_mana_payment_actions
                .get(*action_index)
                .map(|action| {
                    if action.ends_continuous_effects.is_empty() {
                        format!("{}: Perform granted action", action.cost.to_oracle())
                    } else {
                        format!(
                            "{}: End this effect. ({})",
                            action.cost.to_oracle(),
                            object_name(game, action.source)
                        )
                    }
                })
                .unwrap_or_else(|| "Perform granted action".to_string()),
        },
    }
}

pub(super) fn current_ability_action_text(
    game: &GameState,
    source: ObjectId,
    ability_index: usize,
) -> Option<String> {
    let characteristics = game.current_characteristics(source)?;
    // An ability a permanent gained (a Soul Cauldron copy, for instance) has no
    // line of its own in this object's compiled text. Resolve it the way the
    // text box does, so the action reads as the same sentence the player sees
    // printed on the card instead of a debug rendering of the ability.
    if let Some(object) = game.object(source) {
        let text = crate::ui_snapshot::current_indexed_ability_surface_text(
            game,
            object,
            &characteristics,
            ability_index,
        );
        if !text.is_empty() {
            return Some(effective_equip_action_text(
                game,
                source,
                ability_index,
                normalize_action_text(&text),
            ));
        }
    }
    ironsmith::runtime_display::indexed_ability_surface_text(
        &characteristics.abilities,
        &characteristics.compiled_card_text,
        ability_index,
    )
    .map(|text| {
        effective_equip_action_text(game, source, ability_index, normalize_action_text(&text))
    })
}

fn effective_equip_action_text(
    game: &GameState,
    source: ObjectId,
    ability_index: usize,
    text: String,
) -> String {
    let Some(ability) = game.current_ability(source, ability_index) else {
        return text;
    };
    let ironsmith::ability::AbilityKind::Activated(activated) = &ability.kind else {
        return text;
    };
    if activated.keyword != Some(ironsmith_core::ActivatedAbilityKeyword::Equip) {
        return text;
    }
    let Some(base) = activated.mana_cost.mana_cost() else {
        return text;
    };
    // X and target-dependent prices are settled after announcement. Here we
    // display the same pre-target estimate used by the activation menu.
    if base.has_x() {
        return text;
    }
    let Some(object) = game.object(source) else {
        return text;
    };
    let activator = game
        .turn
        .priority_player
        .unwrap_or_else(|| game.controller_of(object));
    let facts =
        ironsmith::decision::ActivationCostAbility::at(game, activator, source, ability_index);
    let effective = ironsmith::decision::calculate_effective_activation_total_cost_for_ability(
        game,
        activator,
        source,
        &activated.mana_cost,
        &[],
        facts.as_ref(),
    );
    let Some(mana) = effective.mana_cost() else {
        return text;
    };
    let price = if mana.reduce_generic(0).is_empty() {
        "{0}".to_string()
    } else {
        mana.to_oracle()
    };
    let printed = if base.reduce_generic(0).is_empty() {
        "{0}".to_string()
    } else {
        base.to_oracle()
    };
    text.replacen(&printed, &price, 1)
}

pub(super) fn zone_display_name(zone: Zone) -> &'static str {
    match zone {
        Zone::Library => "library",
        Zone::Hand => "hand",
        Zone::Battlefield => "battlefield",
        Zone::Graveyard => "graveyard",
        Zone::Exile => "exile",
        Zone::Stack => "stack",
        Zone::Command => "command zone",
        Zone::Ante => "ante",
        Zone::OutsideGame => "outside the game",
    }
}

pub(super) fn object_name(game: &GameState, id: ObjectId) -> String {
    game.object(id)
        .map(|o| o.name.to_string())
        .unwrap_or_else(|| format!("Object#{}", id.0))
}

pub(super) fn hidden_object_label() -> String {
    "Hidden card".to_string()
}

pub(super) const JS_SAFE_INTEGER_MAX: u64 = 9_007_199_254_740_991;

/// A UI source reference is an inspectable card id, not an engine rules-source
/// sentinel. Keep synthetic identities in engine state and frame metadata;
/// never round them into JavaScript numbers or turn them into clickable cards.
pub(super) fn ui_source_object_id(source: Option<ObjectId>) -> Option<u64> {
    source.map(|id| id.0).filter(|id| *id <= JS_SAFE_INTEGER_MAX)
}

pub(super) fn redacted_choice_id(index: usize) -> u64 {
    JS_SAFE_INTEGER_MAX.saturating_sub(index as u64)
}

pub(super) fn decision_player_for_context(
    game: &GameState,
    decision: &DecisionContext,
) -> PlayerId {
    let chooser = match decision {
        DecisionContext::Attackers(_) => game.combat_choice_controller_for_attackers(),
        DecisionContext::Blockers(_) => game.combat_choice_controller_for_blockers(),
        _ => None,
    };
    game.controlling_player_for(chooser.unwrap_or_else(|| decision.player()))
}

pub(super) fn decision_exposes_object_to_perspective(
    game: &GameState,
    decision: Option<&DecisionContext>,
    perspective: PlayerId,
    id: ObjectId,
) -> bool {
    let Some(decision) = decision else {
        return false;
    };
    let outside_game_private = game
        .object(id)
        .is_some_and(|object| object.zone == Zone::OutsideGame);
    if outside_game_private && decision.player() != perspective {
        return false;
    }
    if !outside_game_private && decision_player_for_context(game, decision) != perspective {
        return false;
    }

    match decision {
        DecisionContext::SelectObjects(objects) => {
            objects.candidates.iter().any(|obj| obj.id == id)
        }
        DecisionContext::SelectOptions(options) => options.options.iter().any(|opt| {
            opt.object_id.is_some_and(|object_id| object_id == id)
                || opt
                    .related_object_ids
                    .as_ref()
                    .is_some_and(|object_ids| object_ids.contains(&id))
        }),
        DecisionContext::Targets(targets) => targets.requirements.iter().any(|requirement| {
            requirement
                .legal_targets
                .iter()
                .any(|target| matches!(target, Target::Object(object_id) if *object_id == id))
        }),
        DecisionContext::Order(order) => order.items.iter().any(|(object_id, _)| *object_id == id),
        DecisionContext::Attackers(attackers) => attackers.attacker_options.iter().any(|option| {
            option.creature == id
                    || option.valid_targets.iter().any(|target| {
                        matches!(target, AttackTarget::Planeswalker(object_id) | AttackTarget::Battle(object_id) if *object_id == id)
                })
        }),
        DecisionContext::Blockers(blockers) => blockers.blocker_options.iter().any(|option| {
            option.attacker == id
                || option
                    .valid_blockers
                    .iter()
                    .any(|(blocker, _)| *blocker == id)
        }),
        DecisionContext::ManaPayment(payment) => {
            payment.source == id
                || payment
                    .plan
                    .mana_ability_steps
                    .iter()
                    .any(|step| step.source == id)
        }
        DecisionContext::Partition(_)
        | DecisionContext::Modes(_)
        | DecisionContext::HybridChoice(_)
        | DecisionContext::TextInput(_)
        | DecisionContext::Boolean(_)
        | DecisionContext::Number(_)
        | DecisionContext::Priority(_)
        | DecisionContext::Distribute(_)
        | DecisionContext::Colors(_)
        | DecisionContext::Counters(_)
        | DecisionContext::Proliferate(_) => false,
    }
}

pub(super) fn object_visible_to_perspective(
    game: &GameState,
    perspective: PlayerId,
    viewed_cards: Option<&ActiveViewedCards>,
    id: ObjectId,
) -> bool {
    let Some(obj) = game.object(id) else {
        return false;
    };

    let visible_via_view_effect = viewed_cards.is_some_and(|view| {
        (view.public
            || view.viewer == perspective
            || (view.zone != Zone::OutsideGame
                && game.controlling_player_for(view.viewer) == perspective))
            && view.contains_object(game, id)
    });
    if obj.zone == Zone::OutsideGame {
        return obj.owner == perspective || visible_via_view_effect;
    }
    if (obj.zone == Zone::Exile && game.is_face_down(id)) || game.is_face_down_conspiracy(id) {
        return game.physical_card_viewable_by(id, perspective) || visible_via_view_effect;
    }

    match obj.zone {
        Zone::Hand => {
            return game.physical_card_viewable_by(id, perspective) || visible_via_view_effect;
        }
        Zone::Library => {
            return visible_via_view_effect
                || library_top_visible_to_perspective(game, perspective, obj.owner, id);
        }
        _ if !obj.zone.is_hidden() => return true,
        _ => {}
    }

    visible_via_view_effect
}

/// The library-top rule the snapshot's `library_cards` uses ("You may look at
/// the top card of your library any time", tops revealed by a static, or a
/// granted look at another player's top), so an action on that card (Mystic
/// Forge casting it) names the same card the pseudo-hand already shows.
fn library_top_visible_to_perspective(
    game: &GameState,
    perspective: PlayerId,
    owner: PlayerId,
    id: ObjectId,
) -> bool {
    if game.player(owner).and_then(|player| player.library.last()) != Some(&id) {
        return false;
    }
    // While a library-top announcement is open, a changed top stays hidden.
    if game.has_library_top_announcement()
        && !game.static_library_top_visible_during_announcements(owner)
    {
        return false;
    }
    let own = owner == perspective || game.controlling_player_for(owner) == perspective;
    (own && crate::can_view_own_library_top(game, owner))
        || crate::library_top_revealed_by_static_ability(game, owner)
        || (!own
            && game
                .effect_store
                .grant_registry
                .grants_private_library_top_view_of(game, perspective, owner))
}

fn turn_face_up_permanent(action: &LegalAction) -> Option<ObjectId> {
    match action {
        LegalAction::TurnFaceUp { creature_id, .. } => Some(*creature_id),
        LegalAction::SpecialAction(ironsmith::special_actions::SpecialAction::TurnFaceUp {
            permanent_id,
            ..
        }) => Some(*permanent_id),
        _ => None,
    }
}

pub(super) fn redacted_action_label(action: &LegalAction) -> String {
    match action {
        LegalAction::OpenExiledCardForPlay { .. } => "Play exiled card".into(),
        LegalAction::CastExiledCardFaceDown { .. } => "Cast exiled card face down".into(),
        LegalAction::CastSpell { .. } => "Cast hidden spell".to_string(),
        LegalAction::PlayLand { .. } | LegalAction::PlayLandBackFace { .. } => {
            "Play hidden land".to_string()
        }
        LegalAction::UsePregameAction { .. } => "Use hidden pregame action".to_string(),
        _ => "Hidden action".to_string(),
    }
}

pub(super) fn optional_cost_selection_metadata(
    game: &GameState,
    source: Option<ObjectId>,
    option_index: usize,
) -> (bool, Option<u32>) {
    let Some(source_id) = source else {
        return (false, None);
    };
    let Some(obj) = game.object(source_id) else {
        return (false, None);
    };
    let Some(optional_cost) = obj.optional_costs.get(option_index) else {
        return (false, None);
    };
    if optional_cost.repeatable {
        // Keep a practical cap for UI count inputs. Engine legality remains authoritative.
        (true, Some(32))
    } else {
        (false, Some(1))
    }
}

pub(super) fn priority_action_ref(action: &LegalAction) -> PriorityActionRef {
    match action {
        LegalAction::PassPriority => PriorityActionRef::PassPriority,
        LegalAction::ShortcutLoop => PriorityActionRef::ShortcutLoop,
        LegalAction::KeepOpeningHand => PriorityActionRef::KeepOpeningHand,
        LegalAction::TakeMulligan => PriorityActionRef::TakeMulligan,
        LegalAction::ChoosePregameTeammate { player } => PriorityActionRef::ChoosePregameTeammate { player: player.0 },
        LegalAction::ContinuePregame => PriorityActionRef::ContinuePregame,
        LegalAction::BeginGame => PriorityActionRef::BeginGame,
        LegalAction::UsePregameAction {
            card_id,
            ability_index,
        } => PriorityActionRef::UsePregameAction {
            card_id: card_id.0,
            ability_index: *ability_index,
        },
        LegalAction::OpenExiledCardForPlay { card_id, incarnation, permission } => PriorityActionRef::OpenExiledCardForPlay {
            card_id: card_id.0, incarnation: *incarnation,
            permission: GrantSelectionRef { source: permission.source.0, index: permission.index },
        },
        LegalAction::CastExiledCardFaceDown { card_id, incarnation, permission } => PriorityActionRef::CastExiledCardFaceDown {
            card_id: card_id.0, incarnation: *incarnation,
            permission: GrantSelectionRef { source: permission.source.0, index: permission.index },
        },
        LegalAction::CastSpell {
            spell_id,
            from_zone,
            casting_method,
        } => PriorityActionRef::CastSpell {
            spell_id: spell_id.0,
            from_zone: zone_name(*from_zone),
            casting_method: casting_method_ref(casting_method),
        },
        LegalAction::ActivateAbility {
            source,
            ability_index,
        } => PriorityActionRef::ActivateAbility {
            source: source.0,
            ability_index: *ability_index,
        },
        LegalAction::PlayLand { land_id } => PriorityActionRef::PlayLand {
            land_id: land_id.0,
            back_face: false,
        },
        LegalAction::PlayLandBackFace { land_id } => PriorityActionRef::PlayLand {
            land_id: land_id.0,
            back_face: true,
        },
        LegalAction::ActivateManaAbility {
            source,
            ability_index,
        } => PriorityActionRef::ActivateManaAbility {
            source: source.0,
            ability_index: *ability_index,
        },
        LegalAction::TurnFaceUp {
            creature_id,
            method,
        } => PriorityActionRef::TurnFaceUp {
            creature_id: creature_id.0,
            method: method.description().to_string(),
        },
        LegalAction::SpecialAction(action) => PriorityActionRef::SpecialAction {
            action: special_action_ref(action),
        },
    }
}

pub(super) fn special_action_ref(
    action: &ironsmith::special_actions::SpecialAction,
) -> SpecialActionRef {
    match action {
        ironsmith::special_actions::SpecialAction::PlayLand { card_id } => {
            SpecialActionRef::PlayLand {
                card_id: card_id.0,
                back_face: false,
            }
        }
        ironsmith::special_actions::SpecialAction::PlayLandBackFace { card_id } => {
            SpecialActionRef::PlayLand {
                card_id: card_id.0,
                back_face: true,
            }
        }
        ironsmith::special_actions::SpecialAction::TurnFaceUp {
            permanent_id,
            method,
        } => SpecialActionRef::TurnFaceUp {
            permanent_id: permanent_id.0,
            method: method.description().to_string(),
        },
        ironsmith::special_actions::SpecialAction::Suspend { card_id } => {
            SpecialActionRef::Suspend { card_id: card_id.0 }
        }
        ironsmith::special_actions::SpecialAction::PrepareGrantedExile {card_id,grant,preparation}=>SpecialActionRef::PrepareGrantedExile {card_id:card_id.0,grant:GrantSelectionRef {source:grant.source.0,index:grant.index},preparation:preparation.clone(),cost_reservation:None},
        ironsmith::special_actions::SpecialAction::PrepareExile { card_id, method_index, preparation } => SpecialActionRef::PrepareExile { card_id:card_id.0,method_index:*method_index,preparation:preparation.clone(),cost_reservation:None },
        ironsmith::special_actions::SpecialAction::Foretell { card_id } => {
            SpecialActionRef::Foretell { card_id: card_id.0 }
        }
        ironsmith::special_actions::SpecialAction::Plot { card_id } => {
            SpecialActionRef::Plot { card_id: card_id.0 }
        }
        ironsmith::special_actions::SpecialAction::PlotGranted { card_id } => {
            SpecialActionRef::PlotGranted { card_id: card_id.0 }
        }
        ironsmith::special_actions::SpecialAction::ActivateManaAbility {
            permanent_id,
            ability_index,
        } => SpecialActionRef::ActivateManaAbility {
            permanent_id: permanent_id.0,
            ability_index: *ability_index,
        },
        ironsmith::special_actions::SpecialAction::UnlockRoomDoor { room_id, door } => {
            SpecialActionRef::UnlockRoomDoor {
                room_id: room_id.0,
                door: match door {
                    ironsmith::special_actions::RoomDoor::Linked => None,
                    ironsmith::special_actions::RoomDoor::Current => Some("current".to_string()),
                },
            }
        }
        ironsmith::special_actions::SpecialAction::RollPlanarDie => SpecialActionRef::RollPlanarDie,
        ironsmith::special_actions::SpecialAction::TurnConspiracyFaceUp { conspiracy_id } => {
            SpecialActionRef::TurnConspiracyFaceUp {
                conspiracy_id: conspiracy_id.0,
            }
        }
        ironsmith::special_actions::SpecialAction::Companion { card_id } => {
            SpecialActionRef::Companion { card_id: card_id.0 }
        }
        ironsmith::special_actions::SpecialAction::IgnoreAttachedRestriction {
            source_id,
            ability_index,
        } => SpecialActionRef::IgnoreAttachedRestriction {
            source_id: source_id.0,
            ability_index: *ability_index,
        },
        ironsmith::special_actions::SpecialAction::IgnoreSourceEffect {
            source_id,
            ability_index,
        } => SpecialActionRef::IgnoreSourceEffect {
            source_id: source_id.0,
            ability_index: *ability_index,
        },
        ironsmith::special_actions::SpecialAction::PerformIntrinsicAction { source_id, ability_index } =>
            SpecialActionRef::PerformIntrinsicAction { source_id: source_id.0, ability_index: *ability_index, cost_reservation: None },
        ironsmith::special_actions::SpecialAction::PayDelayedTrigger {
            delayed_trigger_index,
        } => SpecialActionRef::PayDelayedTrigger {
            delayed_trigger_index: *delayed_trigger_index,
        },
        ironsmith::special_actions::SpecialAction::PerformRepeatableManaPaymentAction {
            action_index,
        } => SpecialActionRef::PerformRepeatableManaPaymentAction {
            action_index: *action_index,
        },
        ironsmith::special_actions::SpecialAction::DiscardFromHand { card_id } => {
            SpecialActionRef::DiscardFromHand { card_id: card_id.0 }
        }
    }
}

pub(super) fn casting_method_ref(
    method: &ironsmith::alternative_cast::CastingMethod,
) -> CastingMethodRef {
    match method {
        ironsmith::alternative_cast::CastingMethod::ExactPermission { origin, permission } => CastingMethodRef::ExactPermission {
            origin: Box::new(casting_method_ref(origin)),
            permission: GrantSelectionRef { source: permission.source.0, index: permission.index },
        },
        ironsmith::alternative_cast::CastingMethod::AlternativePrice { origin, origin_permission, price, prototype } => CastingMethodRef::AlternativePrice {
            origin: Box::new(casting_method_ref(origin)),
            origin_permission: origin_permission.as_ref().map(|key| GrantSelectionRef {source: key.source.0, index: key.index}),
            price: GrantSelectionRef {source: price.source.0, index: price.index},
            prototype: *prototype,
        },
        ironsmith::alternative_cast::CastingMethod::Normal => CastingMethodRef::Normal,
        ironsmith::alternative_cast::CastingMethod::FaceDown => CastingMethodRef::FaceDown {
            face_down_kind: None,
            face_down_permission_source: None,
        },
        ironsmith::alternative_cast::CastingMethod::FaceDownPlayFrom {source, zone} => CastingMethodRef::FaceDownPlayFrom {
            source: source.0, zone: zone_name(*zone), face_down_kind: None, face_down_permission_source: None,
        },
        ironsmith::alternative_cast::CastingMethod::SplitOtherHalf => {
            CastingMethodRef::SplitOtherHalf
        }
        ironsmith::alternative_cast::CastingMethod::Fuse => CastingMethodRef::Fuse,
        ironsmith::alternative_cast::CastingMethod::Alternative(index) => {
            CastingMethodRef::Alternative { index: *index }
        }
        ironsmith::alternative_cast::CastingMethod::GrantedEscape {
            source,
            exile_count,
        } => CastingMethodRef::GrantedEscape {
            source: source.0,
            exile_count: *exile_count,
        },
        ironsmith::alternative_cast::CastingMethod::GrantedFlashback => {
            CastingMethodRef::GrantedFlashback
        }
        ironsmith::alternative_cast::CastingMethod::PlayFrom {
            source,
            zone,
            use_alternative,
        } => CastingMethodRef::PlayFrom {
            source: source.0,
            zone: zone_name(*zone),
            use_alternative: *use_alternative,
        },
        ironsmith::alternative_cast::CastingMethod::SplitOtherHalfPlayFrom {
            source,
            zone,
            use_alternative,
        } => CastingMethodRef::SplitOtherHalfPlayFrom {
            source: source.0,
            zone: zone_name(*zone),
            use_alternative: *use_alternative,
        },
    }
}

/// Whether an action whose payment is unproven may still be offered to start.
pub(super) fn may_announce_unfunded(action: &LegalAction) -> bool {
    matches!(action, LegalAction::CastSpell { .. }
        | LegalAction::ActivateAbility { .. }
        | LegalAction::ActivateManaAbility { .. }
        | LegalAction::TurnFaceUp { .. }
        | LegalAction::SpecialAction(_))
}

pub(super) fn resolve_priority_action(
    game: &GameState,
    priority: &ironsmith::decisions::context::PriorityContext,
    action_index: Option<usize>,
    action_ref: Option<&PriorityActionRef>,
) -> Result<Option<LegalAction>, ironsmith::effects::ExecutionError> {
    if let Some(action_ref) = action_ref {
        let action_ref = &action_ref_for_matching(action_ref);
        if let PriorityActionRef::OpenExiledCardForPlay { card_id, incarnation, .. }
            | PriorityActionRef::CastExiledCardFaceDown { card_id, incarnation, .. } = action_ref {
            // Even a completed cached menu is not authority to open a stale
            // incarnation/grant. Re-derive only the face-independent action.
            if game.turn.priority_player != Some(priority.player) { return Ok(None); }
            let card = ObjectId::from_raw(*card_id);
            let checked = game.continuous_query_snapshot().map_err(ironsmith::effects::ExecutionError::ContinuousDiscovery)?;
            for player in checked.priority_team_players() {
                if !ironsmith::alternative_cast::blind_play::requires_opening(&checked, card, player) { continue; }
                let current_incarnation = ironsmith::alternative_cast::blind_play::incarnation(&checked, card)?;
                if *incarnation != current_incarnation { return Ok(None); }
                for permission in ironsmith::alternative_cast::blind_play::selections(&checked, card, player)? {
                    let action = if matches!(action_ref, PriorityActionRef::CastExiledCardFaceDown { .. }) {
                        LegalAction::CastExiledCardFaceDown { card_id: card, incarnation: current_incarnation, permission }
                    } else { LegalAction::OpenExiledCardForPlay { card_id: card, incarnation: current_incarnation, permission } };
                    if priority_action_ref(&action) == *action_ref { return Ok(Some(action)); }
                }
            }
            return Ok(None);
        }
        // The live context already establishes who has priority. Passing has
        // no payment or target requirements, even while the card menu is still
        // being analyzed. Do not run any affordability query for this action.
        if matches!(action_ref, PriorityActionRef::PassPriority) {
            return Ok(priority.actions.iter().find(|action| matches!(action, LegalAction::PassPriority)).cloned());
        }
        if matches!(action_ref, PriorityActionRef::CastSpell { .. } | PriorityActionRef::ActivateAbility { .. } | PriorityActionRef::ActivateManaAbility { .. }) {
            let source = match action_ref {
                PriorityActionRef::CastSpell { spell_id, .. } => *spell_id,
                PriorityActionRef::ActivateAbility { source, .. } | PriorityActionRef::ActivateManaAbility { source, .. } => *source,
                _ => unreachable!(),
            };
            for player in game.priority_team_players() {
                if let Some(action) = ironsmith::decision::compute_actions_assuming_mana_for_presentation(game, player, Some(ObjectId::from_raw(source)))?
                    .into_iter().find(|action| priority_action_ref(action) == *action_ref) {
                    return Ok(Some(action));
                }
            }
            return Ok(None);
        }
        if priority.analysis_complete && let Some(action) = priority.actions.iter().find(|action| priority_action_ref(action) == *action_ref) {
            return Ok(Some(action.clone()));
        }
        // Foretell never opens the hand card. An explicit reference may be
        // replayed on a committed placeholder after all public timing, owner,
        // zone, and payment checks; the keyword claim is checked on opening.
        if let PriorityActionRef::SpecialAction {
            action: SpecialActionRef::Foretell { card_id },
        } = action_ref
        {
            let card_id = ObjectId::from_raw(*card_id);
            if game.is_hidden_card_placeholder(card_id) {
                let action = ironsmith::special_actions::SpecialAction::Foretell { card_id };
                if game.priority_team_players().into_iter().any(|player| {
                    ironsmith::special_actions::can_announce(&action, game, player).is_ok()
                }) {
                    return Ok(Some(LegalAction::SpecialAction(action)));
                }
            }
        }
        if let PriorityActionRef::SpecialAction { action: SpecialActionRef::PrepareExile { card_id, method_index, preparation, .. } }=action_ref {
            let card_id=ObjectId::from_raw(*card_id);
            if game.is_hidden_card_placeholder(card_id) {
                let action=ironsmith::special_actions::SpecialAction::PrepareExile {card_id,method_index:*method_index,preparation:preparation.clone()};
                if game.priority_team_players().into_iter().any(|player|ironsmith::special_actions::can_announce(&action,game,player).is_ok()) {return Ok(Some(LegalAction::SpecialAction(action)));}
            }
        }
        // Like a spell, a special action may be started before its mana is
        // available: the payment prompt decides, and can be cancelled.
        let announced_source = match action_ref {
            PriorityActionRef::SpecialAction { .. } => Some(None),
            PriorityActionRef::TurnFaceUp { creature_id, .. } => Some(Some(ObjectId::from_raw(*creature_id))),
            _ => None,
        };
        if let Some(source) = announced_source {
            for player in game.priority_team_players() {
                if let Some(action) = ironsmith::decision::compute_actions_assuming_mana_for_presentation(game, player, source)?
                    .into_iter().find(|action| priority_action_ref(action) == *action_ref) { return Ok(Some(action)); }
            }
            return Ok(None);
        }
        // A face-down cast of a hidden card: peers holding a placeholder
        // computed the priority actions before the command's public cast kind
        // was recorded, so recompute the source's actions now.
        let face_down_claim_source = match action_ref {
            PriorityActionRef::CastSpell {
                spell_id,
                casting_method,
                ..
            } if matches!(casting_method.origin_method(), CastingMethodRef::FaceDown { .. } | CastingMethodRef::FaceDownPlayFrom { .. }) => {
                let spell = ObjectId::from_raw(*spell_id);
                game.hidden_face_down_cast_claim(spell).map(|_| spell)
            }
            _ => None,
        };
        if let Some(spell) = face_down_claim_source {
            for player in game.priority_team_players() {
                if let Some(action) = ironsmith::decision::compute_actions_for_source(game, player, Some(spell))?
                    .into_iter().find(|action| priority_action_ref(action) == *action_ref) { return Ok(Some(action)); }
            }
            return Ok(None);
        }
        if !priority.analysis_complete {
            let source = match action_ref {
                PriorityActionRef::CastSpell { spell_id, .. } => Some(ObjectId::from_raw(*spell_id)),
                PriorityActionRef::ActivateAbility { source, .. } | PriorityActionRef::ActivateManaAbility { source, .. } => Some(ObjectId::from_raw(*source)),
                PriorityActionRef::PlayLand { land_id, .. } => Some(ObjectId::from_raw(*land_id)),
                PriorityActionRef::TurnFaceUp { creature_id, .. } => Some(ObjectId::from_raw(*creature_id)),
                _ => None,
            };
            for player in game.priority_team_players() {
                if let Some(action) = ironsmith::decision::compute_actions_for_source(game, player, source)?
                    .into_iter().find(|action| priority_action_ref(action) == *action_ref) { return Ok(Some(action)); }
            }
            return Ok(None);
        }
        return Ok(None);
    }
    let action = action_index.and_then(|index| priority.actions.get(index).cloned());
    if matches!(action, Some(LegalAction::OpenExiledCardForPlay { .. } | LegalAction::CastExiledCardFaceDown { .. })) {
        // A menu index supplies neither a frozen incarnation nor the signed
        // identity used by transport disclosure recovery. Local UI serializes
        // its selected row to an explicit reference before dispatch.
        return Ok(None);
    }
    if let Some(action) = action.as_ref()
        && !priority.analysis_complete {
        return resolve_priority_action(game, priority, None, Some(&priority_action_ref(action)));
    }
    Ok(action)
}

/// Preserve the engine decision variant across the shared select_options wire UI.
/// Option labels, source names and quoted rules text are never discriminants.
pub(super) fn option_choice_kind(ctx: &DecisionContext) -> &'static str {
    match ctx {
        DecisionContext::Boolean(_) => "boolean",
        DecisionContext::Modes(_) => "modes",
        DecisionContext::HybridChoice(_) => "hybrid_payment",
        DecisionContext::Order(order) if order.description.starts_with("Order triggered abilities.") => "trigger_order",
        DecisionContext::Order(_) => "order",
        DecisionContext::Distribute(_) => "distribution",
        DecisionContext::Colors(_) => "colors",
        DecisionContext::Proliferate(_) => "proliferate",
        DecisionContext::SelectOptions(options) if matches!(options.description.to_ascii_lowercase().as_str(),
            "choose which replacement effect to apply" | "choose a draw replacement effect to apply") => "replacement_effect",
        _ => "options",
    }
}

/// Derive a short structured reason label from a DecisionContext.
pub(super) fn decision_reason(ctx: &DecisionContext) -> Option<String> {
    match ctx {
        DecisionContext::Boolean(b) => {
            let d = b.description.to_lowercase();
            if d.contains("ward") {
                Some("Ward".into())
            } else if d.contains("miracle") {
                Some("Miracle".into())
            } else if d.contains("madness") {
                Some("Madness".into())
            } else if d.contains("new targets") {
                Some("Retarget".into())
            } else if d.starts_with("you may") || d.starts_with("may ") {
                Some("May ability".into())
            } else {
                None
            }
        }
        DecisionContext::Number(n) => {
            if n.is_x_value {
                Some("X value".into())
            } else {
                Some("Choose number".into())
            }
        }
        DecisionContext::TextInput(_) => Some("Text entry".into()),
        DecisionContext::SelectOptions(o) => {
            let d = o.description.to_lowercase();
            if matches!(
                d.as_str(),
                "choose which replacement effect to apply" | "choose a draw replacement effect to apply"
            ) {
                Some("Replacement effect".into())
            } else if d.contains("choose the next cost to pay") {
                Some("Next cost".into())
            } else if d.contains("optional cost") {
                Some("Additional costs".into())
            } else {
                None
            }
        }
        DecisionContext::Modes(_) => Some("Modal choice".into()),
        DecisionContext::HybridChoice(_) => Some("Mana payment".into()),
        DecisionContext::Order(o) => {
            let d = o.description.to_lowercase();
            if d.contains("blocker") {
                Some("Order blockers".into())
            } else if d.contains("attacker") {
                Some("Order attackers".into())
            } else if d.contains("trigger") {
                Some("Order triggers".into())
            } else {
                Some("Ordering".into())
            }
        }
        DecisionContext::Distribute(_) => Some("Distribute".into()),
        DecisionContext::Colors(_) => Some("Choose color".into()),
        DecisionContext::Counters(_) => Some("Remove counters".into()),
        DecisionContext::Partition(p) => {
            let d = p.description.to_lowercase();
            if d.starts_with("surveil") {
                Some("Surveil".into())
            } else {
                Some("Scry".into())
            }
        }
        DecisionContext::Proliferate(_) => Some("Proliferate".into()),
        DecisionContext::ManaPayment(_) => Some("Mana payment".into()),
        DecisionContext::SelectObjects(o) => {
            let d = o.description.to_lowercase();
            if d.contains("sacrifice") {
                Some("Sacrifice".into())
            } else if d.contains("discard") {
                Some("Discard".into())
            } else if d.contains("exile") {
                Some("Exile".into())
            } else if d.contains("search") {
                Some("Search library".into())
            } else if d.contains("legend rule") {
                Some("Legend rule".into())
            } else if d.contains("destroy") {
                Some("Destroy".into())
            } else if d.contains("return") {
                Some("Return".into())
            } else {
                None
            }
        }
        DecisionContext::Targets(_) => Some("Choose targets".into()),
        DecisionContext::Priority(_)
        | DecisionContext::Attackers(_)
        | DecisionContext::Blockers(_) => None,
    }
}

pub(super) fn normalize_action_text(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(super) fn target_choice_view(
    game: &GameState,
    perspective: PlayerId,
    viewed_cards: Option<&ActiveViewedCards>,
    decision: Option<&DecisionContext>,
    index: usize,
    target: &Target,
) -> TargetChoiceView {
    match target {
        Target::Player(pid) => TargetChoiceView::Player {
            player: pid.0,
            name: game
                .player(*pid)
                .map(|p| p.name.clone())
                .unwrap_or_else(|| format!("Player {}", pid.0 + 1)),
        },
        Target::Object(id) if game.object(*id).is_none() && game.stack_ability_entry(*id).is_some() => {
            // An ability on the stack, named by its own stack id. Stack
            // objects are public.
            TargetChoiceView::Object {
                object: id.0,
                name: game
                    .stack_ability_name(*id)
                    .expect("checked above"),
            }
        }
        Target::Object(id) => {
            let visible = object_visible_to_perspective(game, perspective, viewed_cards, *id)
                || decision_exposes_object_to_perspective(game, decision, perspective, *id);
            TargetChoiceView::Object {
                object: if visible {
                    id.0
                } else {
                    redacted_choice_id(index)
                },
                name: if visible {
                    object_name(game, *id)
                } else {
                    hidden_object_label()
                },
            }
        }
    }
}

pub(super) fn attack_target_view(game: &GameState, target: &AttackTarget) -> AttackTargetView {
    match target {
        AttackTarget::Player(pid) => AttackTargetView::Player {
            player: pid.0,
            name: game
                .player(*pid)
                .map(|p| p.name.clone())
                .unwrap_or_else(|| format!("Player {}", pid.0 + 1)),
        },
        AttackTarget::Planeswalker(id) => AttackTargetView::Planeswalker {
            object: id.0,
            name: object_name(game, *id),
        },
        AttackTarget::Battle(id) => AttackTargetView::Battle {
            object: id.0,
            name: object_name(game, *id),
        },
        AttackTarget::Nothing { .. } => AttackTargetView::Nothing {
            name: "nothing".to_string(),
        },
    }
}

pub(super) fn attack_target_from_input(input: &AttackTargetInput) -> AttackTarget {
    match input {
        AttackTargetInput::Player { player } => AttackTarget::Player(PlayerId::from_index(*player)),
        AttackTargetInput::Planeswalker { object } => {
            AttackTarget::Planeswalker(ObjectId::from_raw(*object))
        }
        AttackTargetInput::Battle { object } => AttackTarget::Battle(ObjectId::from_raw(*object)),
    }
}

pub(super) fn colors_for_context(
    ctx: &ironsmith::decisions::context::ColorsContext,
) -> Vec<ironsmith::color::Color> {
    if let Some(available) = &ctx.available_colors
        && !available.is_empty()
    {
        return available.clone();
    }
    ironsmith::color::Color::ALL.to_vec()
}

pub(super) fn color_name(color: ironsmith::color::Color) -> &'static str {
    match color {
        ironsmith::color::Color::White => "White",
        ironsmith::color::Color::Blue => "Blue",
        ironsmith::color::Color::Black => "Black",
        ironsmith::color::Color::Red => "Red",
        ironsmith::color::Color::Green => "Green",
    }
}

pub(super) fn unique_indices(indices: &[usize]) -> Vec<usize> {
    let mut unique = Vec::new();
    let mut seen = HashSet::new();
    for &index in indices {
        if seen.insert(index) {
            unique.push(index);
        }
    }
    unique
}

pub(super) fn unique_object_ids(ids: &[u64]) -> Vec<u64> {
    let mut unique = Vec::new();
    let mut seen = HashSet::new();
    for &id in ids {
        if seen.insert(id) {
            unique.push(id);
        }
    }
    unique
}

pub(super) fn decision_context_kind(ctx: &DecisionContext) -> &'static str {
    match ctx {
        DecisionContext::Boolean(_) => "boolean",
        DecisionContext::Number(_) => "number",
        DecisionContext::TextInput(_) => "text_input",
        DecisionContext::SelectObjects(_) => "select_objects",
        DecisionContext::SelectOptions(_) => "select_options",
        DecisionContext::Modes(_) => "modes",
        DecisionContext::HybridChoice(_) => "hybrid_choice",
        DecisionContext::Order(_) => "order",
        DecisionContext::Attackers(_) => "attackers",
        DecisionContext::Blockers(_) => "blockers",
        DecisionContext::Distribute(_) => "distribute",
        DecisionContext::Colors(_) => "colors",
        DecisionContext::Counters(_) => "counters",
        DecisionContext::Partition(_) => "partition",
        DecisionContext::Proliferate(_) => "proliferate",
        DecisionContext::Priority(_) => "priority",
        DecisionContext::Targets(_) => "targets",
        DecisionContext::ManaPayment(_) => "mana_payment",
    }
}

pub(super) fn replay_decision_requires_root_reexecution(ctx: &DecisionContext) -> bool {
    matches!(
        ctx,
        DecisionContext::Boolean(_)
            | DecisionContext::TextInput(_)
            | DecisionContext::SelectOptions(_)
            | DecisionContext::Order(_)
            | DecisionContext::Distribute(_)
            | DecisionContext::Colors(_)
            | DecisionContext::Counters(_)
            | DecisionContext::Partition(_)
            | DecisionContext::Proliferate(_)
            | DecisionContext::ManaPayment(_)
    )
}

pub(super) fn validate_attacker_declarations(
    attackers: &ironsmith::decisions::context::AttackersContext,
    declarations: &[AttackerDeclarationInput],
) -> Result<Vec<AttackerDeclaration>, JsValue> {
    let options: HashMap<u64, &ironsmith::decisions::context::AttackerOptionContext> = attackers
        .attacker_options
        .iter()
        .map(|option| (option.creature.0, option))
        .collect();
    let mut declared_creatures = HashSet::new();
    let mut converted = Vec::new();

    for declaration in declarations {
        let Some(option) = options.get(&declaration.creature) else {
            return Err(JsValue::from_str(&format!(
                "invalid attacker creature id: {}",
                declaration.creature
            )));
        };
        if !declared_creatures.insert(declaration.creature) {
            return Err(JsValue::from_str(&format!(
                "attacker declared twice: {}",
                declaration.creature
            )));
        }

        let target = attack_target_from_input(&declaration.target);
        if !option.valid_targets.contains(&target) {
            return Err(JsValue::from_str(&format!(
                "invalid attack target for creature {}",
                declaration.creature
            )));
        }

        converted.push(AttackerDeclaration {
            creature: ObjectId::from_raw(declaration.creature),
            target,
        });
    }

    // CR 508.1d judges the complete declaration. Several choices may obey the
    // same requirement, and a restriction can make some requirements impossible.
    Ok(converted)
}

pub(super) fn validate_blocker_declarations(
    blockers: &ironsmith::decisions::context::BlockersContext,
    declarations: &[BlockerDeclarationInput],
) -> Result<Vec<BlockerDeclaration>, JsValue> {
    let options: HashMap<u64, &ironsmith::decisions::context::BlockerOptionContext> = blockers
        .blocker_options
        .iter()
        .map(|option| (option.attacker.0, option))
        .collect();

    // Compute per-blocker max assignments: the number of distinct attacker options
    // that list this blocker as valid (i.e. how many attackers it can block).
    let mut blocker_max_assignments: HashMap<u64, usize> = HashMap::new();
    for option in &blockers.blocker_options {
        for (blocker_id, _) in &option.valid_blockers {
            *blocker_max_assignments.entry(blocker_id.0).or_insert(0) += 1;
        }
    }

    let mut blocker_assignment_count: HashMap<u64, usize> = HashMap::new();
    let mut blocker_attacker_pairs: HashSet<(u64, u64)> = HashSet::new();
    let mut counts_by_attacker: HashMap<u64, usize> = HashMap::new();
    let mut converted = Vec::new();

    for declaration in declarations {
        let Some(option) = options.get(&declaration.blocking) else {
            return Err(JsValue::from_str(&format!(
                "invalid blocking attacker id: {}",
                declaration.blocking
            )));
        };
        if !option
            .valid_blockers
            .iter()
            .any(|(id, _)| id.0 == declaration.blocker)
        {
            return Err(JsValue::from_str(&format!(
                "invalid blocker {} for attacker {}",
                declaration.blocker, declaration.blocking
            )));
        }
        // Reject duplicate (blocker, attacker) pairs.
        if !blocker_attacker_pairs.insert((declaration.blocker, declaration.blocking)) {
            return Err(JsValue::from_str(&format!(
                "blocker {} already assigned to attacker {}",
                declaration.blocker, declaration.blocking
            )));
        }
        // Check per-blocker assignment limit.
        let count = blocker_assignment_count
            .entry(declaration.blocker)
            .or_insert(0);
        *count += 1;
        let max = blocker_max_assignments
            .get(&declaration.blocker)
            .copied()
            .unwrap_or(1);
        if *count > max {
            return Err(JsValue::from_str(&format!(
                "blocker {} cannot block more than {} attacker(s)",
                declaration.blocker, max
            )));
        }
        *counts_by_attacker.entry(declaration.blocking).or_insert(0) += 1;
        converted.push(BlockerDeclaration {
            blocker: ObjectId::from_raw(declaration.blocker),
            blocking: ObjectId::from_raw(declaration.blocking),
        });
    }

    for option in &blockers.blocker_options {
        let assigned = counts_by_attacker
            .get(&option.attacker.0)
            .copied()
            .unwrap_or(0);
        // "Minimum blockers" applies only when the attacker is blocked at all.
        // Example: menace means if blocked, it must be by 2+, but not blocked is legal.
        if assigned > 0 && assigned < option.min_blockers {
            return Err(JsValue::from_str(&format!(
                "{} requires at least {} blocker(s)",
                option.attacker_name, option.min_blockers
            )));
        }
    }

    Ok(converted)
}

pub(super) fn validate_option_selection(
    min: usize,
    max: Option<usize>,
    selected: &[usize],
    legal_indices: &[usize],
) -> Result<(), JsValue> {
    if selected.len() < min {
        return Err(JsValue::from_str(&format!(
            "must select at least {min} option(s)"
        )));
    }
    if let Some(max) = max
        && selected.len() > max
    {
        return Err(JsValue::from_str(&format!(
            "must select at most {max} option(s)"
        )));
    }
    for selected_index in selected {
        if !legal_indices.contains(selected_index) {
            return Err(JsValue::from_str(&format!(
                "option index {selected_index} is not legal"
            )));
        }
    }
    Ok(())
}

pub(super) fn validate_object_selection(
    min: usize,
    max: Option<usize>,
    allow_partial_completion: bool,
    selected: &[u64],
    legal_ids: &[u64],
) -> Result<(), JsValue> {
    if !allow_partial_completion && selected.len() < min {
        return Err(runtime_execution_error(&format!(
            "must select at least {min} object(s)"
        )));
    }
    if let Some(max) = max
        && selected.len() > max
    {
        return Err(runtime_execution_error(&format!(
            "must select at most {max} object(s)"
        )));
    }
    for (index, object_id) in selected.iter().enumerate() {
        if !legal_ids.contains(object_id) {
            return Err(runtime_execution_error(&format!(
                "object id {object_id} is not legal"
            )));
        }
        // A repeated id would let a forced reveal of every listed card reach
        // its required count while leaving cards out.
        if selected[..index].contains(object_id) {
            return Err(runtime_execution_error(&format!(
                "object id {object_id} is selected more than once"
            )));
        }
    }
    Ok(())
}

fn hidden_ref_matches_object(game: &GameState, id: ObjectId, hidden_ref: &HiddenObjectRef) -> bool {
    let Some(object) = game.object(id) else {
        return false;
    };
    let hidden = game.hidden_card_info(id);
    let owner = hidden.map(|info| info.owner).unwrap_or(object.owner);
    if hidden_ref.owner.is_some_and(|expected| owner.0 != expected) {
        return false;
    }
    if hidden_ref
        .zone
        .as_ref()
        .is_some_and(|expected| zone_name(object.zone) != *expected)
    {
        return false;
    }
    if let Some(expected_slot) = hidden_ref.slot
        && hidden.is_none_or(|info| info.slot != expected_slot)
    {
        return false;
    }
    if let Some(expected_slot) = hidden_ref.public_slot
        && hidden.is_none_or(|info| info.public_slot != Some(expected_slot))
    {
        return false;
    }
    if let Some(expected_commitment) = hidden_ref.commitment.as_deref()
        && hidden.is_none_or(|info| {
            info.commitment != expected_commitment
                && info.public_commitment.as_deref() != Some(expected_commitment)
        })
    {
        return false;
    }
    if let Some(expected_commitment) = hidden_ref.public_commitment.as_deref()
        && hidden.is_none_or(|info| {
            info.commitment != expected_commitment
                && info.public_commitment.as_deref() != Some(expected_commitment)
        })
    {
        return false;
    }
    true
}

fn unique_legal_candidate_by_stable_id(
    game: &GameState,
    ctx: &ironsmith::decisions::context::SelectObjectsContext,
    stable_id: u64,
) -> Result<ObjectId, JsValue> {
    let mut matches = ctx
        .candidates
        .iter()
        .filter(|candidate| candidate.legal)
        .filter_map(|candidate| {
            game.object(candidate.id)
                .is_some_and(|object| object.stable_id.0.0 == stable_id)
                .then_some(candidate.id)
        });
    let Some(first) = matches.next() else {
        return Err(JsValue::from_str(&format!(
            "stable object id {stable_id} is not legal"
        )));
    };
    if matches.next().is_some() {
        return Err(JsValue::from_str(&format!(
            "stable object id {stable_id} matches multiple legal candidates"
        )));
    }
    Ok(first)
}

fn unique_legal_candidate_by_hidden_ref(
    game: &GameState,
    ctx: &ironsmith::decisions::context::SelectObjectsContext,
    hidden_ref: &HiddenObjectRef,
) -> Result<ObjectId, JsValue> {
    let mut matches = ctx
        .candidates
        .iter()
        .filter(|candidate| candidate.legal)
        .filter(|candidate| hidden_ref_matches_object(game, candidate.id, hidden_ref))
        .map(|candidate| candidate.id);
    let Some(first) = matches.next() else {
        let truncate = |raw: &str| raw.chars().take(12).collect::<String>();
        let candidate_summary: Vec<String> = ctx
            .candidates
            .iter()
            .map(|candidate| {
                let hidden = game.hidden_card_info(candidate.id);
                format!(
                    "id={} legal={} zone={} slot={} pslot={} c={} pc={}",
                    candidate.id.0,
                    candidate.legal,
                    game.object(candidate.id)
                        .map(|object| zone_name(object.zone))
                        .unwrap_or_else(|| "gone".to_string()),
                    hidden.map(|info| info.slot as i32).unwrap_or(-1),
                    hidden
                        .and_then(|info| info.public_slot)
                        .map(|slot| slot as i32)
                        .unwrap_or(-1),
                    hidden
                        .map(|info| truncate(&info.commitment))
                        .unwrap_or_default(),
                    hidden
                        .and_then(|info| info.public_commitment.as_deref())
                        .map(truncate)
                        .unwrap_or_default(),
                )
            })
            .collect();
        return Err(JsValue::from_str(&format!(
            "hidden object reference is not legal (ref owner={:?} zone={:?} slot={:?} pslot={:?} c={} pc={}; candidates: [{}])",
            hidden_ref.owner,
            hidden_ref.zone,
            hidden_ref.slot,
            hidden_ref.public_slot,
            hidden_ref
                .commitment
                .as_deref()
                .map(truncate)
                .unwrap_or_default(),
            hidden_ref
                .public_commitment
                .as_deref()
                .map(truncate)
                .unwrap_or_default(),
            candidate_summary.join("; "),
        )));
    };
    if matches.next().is_some() {
        return Err(JsValue::from_str(
            "hidden object reference matches multiple legal candidates",
        ));
    }
    Ok(first)
}

pub(super) fn normalize_select_object_choice_ids(
    game: &GameState,
    ctx: &ironsmith::decisions::context::SelectObjectsContext,
    selected: &[u64],
    stable_ids: &[Option<u64>],
    hidden_refs: &[Option<HiddenObjectRef>],
) -> Result<Vec<u64>, JsValue> {
    let normalized = selected
        .iter()
        .enumerate()
        .map(|(choice_index, selected_id)| {
            if ctx
                .candidates
                .iter()
                .any(|candidate| candidate.legal && candidate.id.0 == *selected_id)
            {
                return Ok(*selected_id);
            }

            if let Some(mapped_id) = ctx
                .candidates
                .iter()
                .enumerate()
                .find(|(index, candidate)| {
                    candidate.legal && redacted_choice_id(*index) == *selected_id
                })
                .map(|(_, candidate)| candidate.id.0)
            {
                return Ok(mapped_id);
            }

            if let Some(Some(stable_id)) = stable_ids.get(choice_index) {
                return unique_legal_candidate_by_stable_id(game, ctx, *stable_id).map(|id| id.0);
            }

            if let Some(Some(hidden_ref)) = hidden_refs.get(choice_index) {
                return unique_legal_candidate_by_hidden_ref(game, ctx, hidden_ref).map(|id| id.0);
            }

            Ok(*selected_id)
        })
        .collect::<Result<Vec<_>, JsValue>>()?;
    let ids = normalized.iter().copied().map(ObjectId::from_raw).collect::<Vec<_>>();
    if !ctx.selection_satisfies_alternatives(&ids) {
        return Err(JsValue::from_str("selection does not satisfy any offered alternative"));
    }
    Ok(normalized)
}

/// Convert and validate target inputs against the requirements in a TargetsContext.
///
/// Validates that:
/// - Each selected target is legal in at least one requirement
/// - The flattened target list can be assigned to the requirements in order
pub(super) fn convert_and_validate_targets(
    ctx: &ironsmith::decisions::context::TargetsContext,
    inputs: Vec<TargetInput>,
) -> Result<Vec<Target>, String> {
    let converted: Vec<Target> = inputs
        .into_iter()
        .map(|target| match target {
            TargetInput::Player { player } => Target::Player(PlayerId::from_index(player)),
            TargetInput::Object { object } => Target::Object(ObjectId::from_raw(object)),
        })
        .collect();

    // Build the set of all legal targets across all requirements.
    let all_legal: HashSet<Target> = ctx
        .requirements
        .iter()
        .flat_map(|req| req.legal_targets.iter().copied())
        .collect();

    // Validate every chosen target is legal somewhere.
    for target in &converted {
        if !all_legal.contains(target) {
            return Err(format!(
                "target {} is not a legal choice",
                match target {
                    Target::Player(p) => format!("player {}", p.0),
                    Target::Object(o) => format!("object {}", o.0),
                }
            ));
        }
    }

    if !validate_flat_target_assignment(&ctx.requirements, &converted) {
        return Err("targets do not satisfy the targeting requirements in order".to_string());
    }

    Ok(converted)
}

#[cfg(test)]
mod text_replacement_reason_tests {
    use super::*;

    #[test]
    fn choice_kind_survives_snapshot_without_reading_option_text() {
        let _guard = crate::test_id_counter_guard();
        use ironsmith::decisions::context::{SelectOptionsContext, SelectableOption, OrderContext, DistributeContext};
        let player = PlayerId::from_index(0);
        let game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let contexts = [
            (DecisionContext::SelectOptions(SelectOptionsContext::new(player, None,
                "Choose a card name", vec![SelectableOption::new(0, "Pay No Heed")], 1, 1)), "options"),
            (DecisionContext::Order(OrderContext::new(player, None,
                "Order cards", vec![(ObjectId::from_raw(1), "Trigger Happy\nStack text".into())])), "order"),
            (DecisionContext::Order(OrderContext::new(player, None,
                "Order triggered abilities. The leftmost item becomes the top of your stack.", Vec::new())), "trigger_order"),
            (DecisionContext::Distribute(DistributeContext::new(player, None,
                "An arbitrary display label", 3, Vec::new(), 0)), "distribution"),
        ];
        for (context, expected) in contexts {
            let view = DecisionView::from_context(&game, &context, player, None, None);
            let wire = serde_json::to_value(view).unwrap();
            assert_eq!(wire["choice_kind"], expected);
        }
    }

    #[test]
    fn replacement_word_choices_are_not_effect_ordering() {
        use ironsmith::decisions::context::{SelectOptionsContext, SelectableOption};
        for (description, expected) in [
            ("Choose the word to replace", None),
            ("Choose the replacement word", None),
            ("Choose the replacement mana color", None),
            ("Choose which replacement effect to apply", Some("Replacement effect")),
            ("Choose a draw replacement effect to apply", Some("Replacement effect")),
        ] {
            let context = DecisionContext::SelectOptions(SelectOptionsContext::new(
                PlayerId::from_index(0), None, description,
                vec![SelectableOption::new(0, "First"), SelectableOption::new(1, "Second")], 1, 1,
            ));
            assert_eq!(decision_reason(&context).as_deref(), expected, "{description}");
        }
    }
}


#[cfg(test)]
mod intrinsic_action_reference_tests {
    use super::*;
    #[test]
    fn intrinsic_action_reference_roundtrips_as_a_special_action_with_exact_source_and_occurrence() {
        let action = ironsmith::special_actions::SpecialAction::PerformIntrinsicAction {
            source_id: ObjectId::from_raw(42), ability_index: 3,
        };
        let reference = special_action_ref(&action);
        let json = serde_json::to_value(&reference).unwrap();
        assert_eq!(json["kind"], "perform_intrinsic_action");
        assert_eq!(json["source_id"], 42);
        assert_eq!(json["ability_index"], 3);
        let restored: SpecialActionRef = serde_json::from_value(json).unwrap();
        assert_eq!(restored, reference);
        let metadata = action_drag_metadata(&LegalAction::SpecialAction(action));
        assert_eq!(metadata.0, "special_action");
        assert_eq!((metadata.1, metadata.2), (Some(42), Some(3)));
    }
}
