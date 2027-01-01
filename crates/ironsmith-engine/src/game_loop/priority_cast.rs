use super::*;
use crate::ability::ActivatedAbilityRuntimeExt;
use crate::cards::CardDefinitionRuntimeExt;
use crate::filter::ObjectFilterExt as _;

fn resolve_modal_count_value(
    value: &crate::effect::Value,
    pending_x_value: Option<u32>,
    fallback: usize,
) -> usize {
    match value {
        crate::effect::Value::Fixed(n) => (*n).max(0) as usize,
        crate::effect::Value::X => pending_x_value.map(|x| usize::try_from(x).unwrap_or(usize::MAX)).unwrap_or(fallback),
        crate::effect::Value::XTimes(multiplier) => pending_x_value
            .map(|x| ironsmith_core::quantity::clamp_usize(i64::from(x).saturating_mul(i64::from(*multiplier))))
            .unwrap_or(fallback),
        _ => fallback,
    }
}

/// CR 601.2b: for a modal spell whose number of modes is X ("Choose X.")
/// with X still unannounced, the mode choice is the choice that defines X,
/// so it is made now: any number of modes from the smallest to the largest
/// X permitted by the spell’s restrictions. Returns that range, or `None` when the mode count
/// is not X or X is already announced.
pub(super) fn x_defined_mode_count_range(
    game: &GameState,
    pending: &PendingCast,
    modal_spec: &crate::effects::ModalSpec,
) -> Option<(usize, usize)> {
    if pending.x_value.is_some()
        || !matches!(modal_spec.max_modes.unhinted(), crate::effect::Value::X)
        || !matches!(modal_spec.min_modes.unhinted(), crate::effect::Value::X)
    {
        return None;
    }
    let mana_cost = pending_cast_base_mana_cost(game, pending);
    let (needs_x, min_x, max_x) = compute_spell_cast_x_bounds(
        game,
        pending.caster,
        pending.spell_id,
        &pending.casting_method,
        mana_cost.as_ref(),
    );
    needs_x.then_some((min_x as usize, (max_x as usize).max(min_x as usize)))
}

/// Keywords granted to the spell being cast by typed `GrantSpellKeyword`
/// statics (replicate, offspring, conspire) are announced as its optional
/// costs (CR 601.2b) and paid with its other costs (CR 601.2f-h).
fn ensure_granted_spell_keyword_optional_costs(
    game: &mut GameState,
    pending: &mut PendingCast,
) -> bool {
    if !crate::granted_spell_keywords::ensure_granted_spell_keyword_optional_costs(game,pending.spell_id,pending.caster){return false;}
    let Some(spell) = game.object(pending.spell_id) else {
        return false;
    };
    pending
        .optional_costs_paid
        .reset_costs(&spell.optional_costs);
    true
}

/// Granted casualty ("The first instant or sorcery spell you cast each turn
/// has casualty 2") is a cast-time optional cost like printed casualty
/// (CR 702.153a, 601.2b/f-h): offer the sacrifice while casting under the
/// label the granted copy trigger checks.
fn ensure_granted_casualty_optional_costs(game: &mut GameState, pending: &mut PendingCast) -> bool {
    use crate::ability::{AbilityKind, PresentationKeyword, PresentationLabel};
    let abilities = game.current_abilities_shared(pending.spell_id).unwrap_or_else(|| {
        game.object(pending.spell_id)
            .map(|spell| spell.abilities.clone())
            .unwrap_or_default()
    });
    let on_spell_powers: Vec<u32> = abilities
        .iter()
        .filter_map(|ability| match &ability.kind {
            AbilityKind::Triggered(triggered) => {
                // The granted copy trigger checks its own "Granted Casualty N"
                // label; the presentation label is kept when available.
                let from_condition = match &triggered.intervening_if {
                    Some(crate::ConditionExpr::ThisSpellPaidLabel(label))
                        if label.kind == crate::cost::OptionalCostKind::GrantedCasualty =>
                    {
                        label
                            .discriminator
                            .as_deref()
                            .and_then(|text| text.rsplit(' ').next())
                            .and_then(|power| power.parse::<u32>().ok())
                    }
                    _ => None,
                };
                from_condition.or(match triggered.presentation_label {
                    Some(PresentationLabel::Keyword(PresentationKeyword::Casualty(power)))
                        if triggered.intervening_if.is_some() =>
                    {
                        Some(power)
                    }
                    _ => None,
                })
            }
            _ => None,
        })
        .collect();
    // The spell isn't a recorded cast yet while it's being cast, so a grant
    // such as "the first instant or sorcery spell you cast each turn has
    // casualty 2" is matched against it as the prospective cast (CR 601.2).
    // Both views can describe the same grant, so each power needs as many
    // costs as the larger view has instances: CR 702.153b pays each instance
    // separately (two grants of casualty 2 give two sacrifices).
    let prospective_powers = prospective_granted_casualty_powers(game, pending);
    let mut distinct_powers = on_spell_powers
        .iter()
        .chain(prospective_powers.iter())
        .copied()
        .collect::<Vec<_>>();
    distinct_powers.sort_unstable();
    distinct_powers.dedup();
    let Some(spell) = game.object(pending.spell_id) else {
        return false;
    };
    let mut powers = Vec::new();
    for power in distinct_powers {
        let instances = on_spell_powers
            .iter()
            .filter(|candidate| **candidate == power)
            .count()
            .max(
                prospective_powers
                    .iter()
                    .filter(|candidate| **candidate == power)
                    .count(),
            );
        let label = format!("Granted Casualty {power}");
        let existing = spell
            .optional_costs
            .iter()
            .filter(|existing| existing.source_label == label)
            .count();
        powers.extend(std::iter::repeat_n(
            power,
            instances.saturating_sub(existing),
        ));
    }
    if powers.is_empty() {
        return false;
    }
    let Some(spell) = game.object_mut(pending.spell_id) else {
        return false;
    };
    for power in powers {
        let mut creature_filter = crate::target::ObjectFilter::creature().you_control();
        creature_filter.power = Some(crate::filter::Comparison::GreaterThanOrEqual(power as i32));
        spell.optional_costs.push(crate::cost::OptionalCost::custom(
            format!("Granted Casualty {power}"),
            crate::cost::TotalCost::from_cost(crate::costs::Cost::sacrifice(creature_filter)),
        ));
    }
    pending
        .optional_costs_paid
        .reset_costs(&spell.optional_costs);
    true
}

/// Casualty powers granted to the spell being cast by battlefield statics
/// whose filter matches it as the prospective cast.
fn prospective_granted_casualty_powers(game: &GameState, pending: &PendingCast) -> Vec<u32> {
    let Some(spell) = game.object(pending.spell_id) else {
        return Vec::new();
    };
    let view = crate::derived_view::DerivedGameView::new(game);
    let mut powers = Vec::new();
    for &permanent in &game.battlefield {
        let Some(permanent_object) = game.object(permanent) else {
            continue;
        };
        let Some(static_abilities) = view.static_abilities_rc(permanent) else {
            continue;
        };
        for static_ability in static_abilities.iter() {
            let Some(ironsmith_core::StaticAbilityPayload::GrantObjectAbilityForFilter(grant)) =
                static_ability.compiled_model().map(|model| &model.payload)
            else {
                continue;
            };
            let ability =
                crate::static_abilities::StaticAbilityModelInterpreter::ability_from_model(
                    &grant.ability,
                );
            let crate::ability::AbilityKind::Triggered(triggered) = &ability.kind else {
                continue;
            };
            let Some(crate::ConditionExpr::ThisSpellPaidLabel(label)) = &triggered.intervening_if
            else {
                continue;
            };
            if label.kind != crate::cost::OptionalCostKind::GrantedCasualty {
                continue;
            }
            let Some(power) = label
                .discriminator
                .as_deref()
                .and_then(|text| text.rsplit(' ').next())
                .and_then(|power| power.parse::<u32>().ok())
            else {
                continue;
            };
            let ctx = game
                .filter_context_for(game.controller_of(permanent_object), Some(permanent))
                .with_caster(Some(pending.caster))
                .with_prospective_cast(pending.spell_id);
            let mut filter = grant.filter.clone();
            filter.zone = None;
            if filter.matches_non_recursive(spell, &ctx, game) {
                powers.push(power);
            }
        }
    }
    powers
}

/// Label of the cast-time "cast it prototyped" announcement.
pub(crate) const PROTOTYPE_CHOICE_LABEL: &str = "Prototype";

/// The spell's prototype characteristics, if it has a prototype ability.
pub(crate) fn spell_prototype_characteristics(
    spell: &crate::object::Object,
) -> Option<(crate::mana::ManaCost, crate::card::PowerToughness)> {
    spell.alternative_casts.iter().find_map(|method| {
        Some((
            method.mana_cost()?.clone(),
            method.prototype_power_toughness()?,
        ))
    })
}

/// CR 718.3 / 702.160a: casting a prototype card prototyped is a choice of
/// alternative characteristics, not an alternative cost, so it combines with
/// any way of casting the card: a granted alternative cost (Omniscience), a
/// "without paying its mana cost" effect (cascade, discover), casting it from
/// another zone, and so on. A normal cast from hand already offers prototype
/// as its own cast action, so the announcement is added only for other casts.
/// Choosing it is carried on the cast as the paid "Prototype" label.
fn ensure_prototype_choice_optional_cost(game: &mut GameState, pending: &mut PendingCast) -> bool {
    // This route already announced its exact characteristic set before
    // choosing both permissions. A late optional change would invalidate the
    // chosen filter/price and could bypass colored or mana-value constraints.
    if matches!(
        pending.casting_method,
        CastingMethod::AlternativePrice { .. } | CastingMethod::ExactPermission { .. }
    ) {
        return false;
    }
    let Some(spell) = game.object(pending.spell_id) else {
        return false;
    };
    if spell.prototype_cast_state.is_some()
        || spell_prototype_characteristics(spell).is_none()
        || spell
            .optional_costs
            .iter()
            .any(|cost| cost.source_label == PROTOTYPE_CHOICE_LABEL)
    {
        return false;
    }
    if let Some((requirement, context)) = &pending.effect_spell_requirement
        && let Some((cost, pt)) = spell_prototype_characteristics(spell)
    {
        let mut prototype = spell.clone();
        prototype.apply_prototype_cast_overlay(cost, pt);
        if !crate::decision::proposed_spell_matches_requirement(
            game, pending.caster, &prototype, requirement, context,
        ).unwrap_or_else(|error| { game.record_token_resource_failure(&error); false }) {
            return false;
        }
    }
    let normal_cast_from_hand = matches!(pending.casting_method, CastingMethod::Normal)
        && pending.from_zone == Zone::Hand
        && !pending.base_mana_cost_waived;
    let already_prototyped = crate::decision::alternative_method_for_casting_method(
        game,
        pending.caster,
        spell,
        &pending.casting_method,
    )
    .is_some_and(|method| method.prototype_power_toughness().is_some());
    if normal_cast_from_hand || already_prototyped {
        return false;
    }
    let Some(spell) = game.object_mut(pending.spell_id) else {
        return false;
    };
    spell.optional_costs.push(crate::cost::OptionalCost::custom(
        PROTOTYPE_CHOICE_LABEL,
        crate::cost::TotalCost::free(),
    ));
    pending
        .optional_costs_paid
        .reset_costs(&spell.optional_costs);
    true
}

fn ensure_optional_life_cost_reduction_costs(
    game: &mut GameState,
    pending: &mut PendingCast,
) -> bool {
    let mut costs = crate::decision::optional_life_cost_reduction_costs_for_cast(
        game,
        pending.caster,
        pending.spell_id,
        &pending.casting_method,
        Some(pending.from_zone),
    );
    if costs.is_empty() {
        return false;
    }
    let Some(existing_spell) = game.object(pending.spell_id) else {
        return false;
    };
    costs.retain(|(source, optional)| {
        let label = crate::decision::optional_life_cost_reduction_label(optional, *source);
        !existing_spell
            .optional_costs
            .iter()
            .any(|existing| existing.source_label == label)
    });
    if costs.is_empty() {
        return false;
    }
    let Some(spell) = game.object_mut(pending.spell_id) else {
        return false;
    };
    for (source, optional) in costs {
        let label = crate::decision::optional_life_cost_reduction_label(&optional, source);
        spell.optional_costs.push(crate::cost::OptionalCost::custom(
            label,
            crate::cost::TotalCost::from_cost(crate::costs::Cost::life(optional.life_cost)),
        ));
    }
    pending
        .optional_costs_paid
        .reset_costs(&spell.optional_costs);
    true
}

/// Collect all available casting methods for a spell.
/// Returns a list of CastingMethodOption structs for each method that can be used.
pub(super) fn collect_available_casting_methods(
    game: &GameState,
    player: PlayerId,
    spell_id: ObjectId,
    from_zone: Zone,
) -> Result<Vec<crate::decision::CastingMethodOption>, crate::effects::ExecutionError> {
    crate::decision::with_complete_legality_query(game, |game| {
        collect_available_casting_methods_checked(game, player, spell_id, from_zone)
    })
}

fn collect_available_casting_methods_checked(
    game: &GameState,
    player: PlayerId,
    spell_id: ObjectId,
    from_zone: Zone,
) -> Result<Vec<crate::decision::CastingMethodOption>, crate::effects::ExecutionError> {
    use crate::decision::CastingMethodOption;

    let candidates = crate::decision::compute_actions_assuming_mana_for_presentation(
        game,
        player,
        Some(spell_id),
    )?;
    let can_announce = |method: &CastingMethod| {
        candidates.iter().any(|action| {
            matches!(action,
        LegalAction::CastSpell { spell_id: id, from_zone: zone, casting_method }
            if *id == spell_id && *zone == from_zone && casting_method == method)
        })
    };
    let mut methods = Vec::new();

    let Some(spell) = game.object(spell_id) else {
        return Ok(methods);
    };

    // Check normal casting method
    if from_zone == Zone::Hand && can_announce(&CastingMethod::Normal) {
        let cost_desc = spell
            .mana_cost
            .as_ref()
            .map(|cost| format_mana_cost_simple(cost))
            .unwrap_or_else(|| "0".to_string());
        let name = if spell.linked_face_layout == crate::card::LinkedFaceLayout::Split {
            spell.name.to_string()
        } else {
            "Normal".to_string()
        };
        methods.push(CastingMethodOption {
            method: CastingMethod::Normal,
            name,
            cost_description: cost_desc,
        });
    }

    // Check alternative casting methods from hand
    if from_zone == Zone::Hand {
        if can_announce(&CastingMethod::FaceDown) {
            methods.push(CastingMethodOption {
                method: CastingMethod::FaceDown,
                name: "Face down".to_string(),
                cost_description: "{3}".to_string(),
            });
        }

        let has_linked_other_half =
            crate::decision::spell_has_castable_linked_other_half(game, spell);
        if has_linked_other_half {
            if can_announce(&CastingMethod::SplitOtherHalf)
                && let Some(other_def) = game.linked_face_definition_by_name_or_id(
                    spell.other_face_name.as_deref(),
                    spell.other_face,
                )
            {
                let cost_desc = other_def
                    .card
                    .mana_cost
                    .as_ref()
                    .map(format_mana_cost_simple)
                    .unwrap_or_else(|| "0".to_string());
                methods.push(CastingMethodOption {
                    method: CastingMethod::SplitOtherHalf,
                    name: other_def.card.name.to_string(),
                    cost_description: cost_desc,
                });
            }

            if spell.linked_face_layout == crate::card::LinkedFaceLayout::Split
                && spell.can_combine_split_halves()
                && can_announce(&CastingMethod::Fuse)
            {
                let cost_desc = crate::decision::spell_mana_cost_for_cast(
                    game,
                    player,
                    spell,
                    &CastingMethod::Fuse,
                    from_zone,
                )
                .as_ref()
                .map(format_mana_cost_simple)
                .unwrap_or_else(|| "0".to_string());
                methods.push(CastingMethodOption {
                    method: CastingMethod::Fuse,
                    name: "Fuse".to_string(),
                    cost_description: cost_desc,
                });
            }
        }

        for (idx, alt_cast) in spell.alternative_casts.iter().enumerate() {
            if alt_cast.cast_from_zone() == Zone::Hand
                && can_announce(&CastingMethod::Alternative(idx))
            {
                let (name, cost_desc) = format_alternative_method(alt_cast, spell);
                methods.push(CastingMethodOption {
                    method: CastingMethod::Alternative(idx),
                    name,
                    cost_description: cost_desc,
                });
            }
        }

        let granted = game
            .effect_store
            .grant_registry
            .granted_alternative_casts_for_card(game, spell_id, Zone::Hand, player);
        let base_alt_idx = spell.alternative_casts.len();
        for (offset, grant) in granted.iter().enumerate() {
            if grant.method.cast_from_zone() != Zone::Hand
                || !can_announce(&CastingMethod::PlayFrom {
                    source: grant.source_id,
                    zone: Zone::Hand,
                    use_alternative: Some(base_alt_idx + offset),
                })
            {
                continue;
            }

            let (name, cost_desc) = format_alternative_method(&grant.method, spell);
            methods.push(CastingMethodOption {
                method: CastingMethod::PlayFrom {
                    source: grant.source_id,
                    zone: Zone::Hand,
                    use_alternative: Some(base_alt_idx + offset),
                },
                name,
                cost_description: cost_desc,
            });
        }
    }

    for method in crate::alternative_cast::price_routes::candidates(game, player, spell)? {
        if can_announce(&method) {
            let receipt =
                crate::alternative_cast::price_routes::price_receipt(game, player, spell, &method)?;
            if let Some(receipt) = receipt {
                let provider = game
                    .object(receipt.source)
                    .map(|object| object.name.to_string())
                    .unwrap_or_else(|| "Alternative price".into());
                let name = if receipt.prototype.is_some() {
                    format!("{provider} (prototyped)")
                } else {
                    provider
                };
                methods.push(CastingMethodOption {
                    method,
                    name,
                    cost_description: receipt.total_cost.display(),
                });
            }
        }
    }
    Ok(methods)
}

pub(super) fn may_have_multiple_casting_methods(
    game: &GameState,
    player: PlayerId,
    spell_id: ObjectId,
    from_zone: Zone,
) -> bool {
    if from_zone != Zone::Hand {
        return false;
    }

    let Some(spell) = game.object(spell_id) else {
        return false;
    };

    if crate::decision::spell_can_be_cast_face_down(game, spell)
        || crate::decision::spell_has_castable_linked_other_half(game, spell)
        || spell.can_combine_split_halves()
        || spell
            .alternative_casts
            .iter()
            .any(|method| method.cast_from_zone() == Zone::Hand)
    {
        return true;
    }

    game.effect_store
        .grant_registry
        .active_grants(game)
        .into_iter()
        .any(|grant| {
            grant.player == player
                && grant.zone == Zone::Hand
                && matches!(
                    grant.grantable,
                    crate::grant::Grantable::AlternativeCast(_)
                        | crate::grant::Grantable::DerivedAlternativeCast(_)
                        | crate::grant::Grantable::AlternativePrice { .. }
                )
        })
}

/// Format a mana cost in simple text form (e.g., "{3}{U}{U}").
pub(super) fn format_mana_cost_simple(cost: &crate::mana::ManaCost) -> String {
    use crate::mana::ManaSymbol;

    let mut parts = Vec::new();
    for pip in cost.pips() {
        if pip.len() == 1 {
            parts.push(match &pip[0] {
                ManaSymbol::Generic(n) => format!("{{{}}}", n),
                ManaSymbol::Colorless => "{C}".to_string(),
                ManaSymbol::White => "{W}".to_string(),
                ManaSymbol::Blue => "{U}".to_string(),
                ManaSymbol::Black => "{B}".to_string(),
                ManaSymbol::Red => "{R}".to_string(),
                ManaSymbol::Green => "{G}".to_string(),
                ManaSymbol::Snow => "{S}".to_string(),
                ManaSymbol::X => "{X}".to_string(),
                ManaSymbol::Life(n) => format!("{{{}/P}}", n),
            });
        } else {
            let alts: Vec<String> = pip
                .iter()
                .map(|s| match s {
                    ManaSymbol::Generic(n) => format!("{}", n),
                    ManaSymbol::Colorless => "C".to_string(),
                    ManaSymbol::White => "W".to_string(),
                    ManaSymbol::Blue => "U".to_string(),
                    ManaSymbol::Black => "B".to_string(),
                    ManaSymbol::Red => "R".to_string(),
                    ManaSymbol::Green => "G".to_string(),
                    ManaSymbol::Snow => "S".to_string(),
                    ManaSymbol::X => "X".to_string(),
                    ManaSymbol::Life(n) => format!("P/{}", n),
                })
                .collect();
            parts.push(format!("{{{}}}", alts.join("/")));
        }
    }
    if parts.is_empty() {
        "0".to_string()
    } else {
        parts.join("")
    }
}

pub(super) fn non_mana_costs_for_casting_method(
    game: &GameState,
    caster: PlayerId,
    spell: &crate::object::Object,
    casting_method: &CastingMethod,
) -> Vec<crate::costs::Cost> {
    match casting_method.without_exact_permission() {
        CastingMethod::AlternativePrice { .. } => {
            let mut costs = crate::alternative_cast::price_routes::receipt_or_latch(
                game,
                caster,
                spell,
                casting_method,
            )
            .map(|receipt| {
                receipt
                    .total_cost
                    .non_mana_costs()
                    .cloned()
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
            if let Some(origin) = crate::alternative_cast::price_routes::origin_alternative(
                game,
                caster,
                spell,
                casting_method,
            ) {
                costs.extend(origin.non_mana_costs());
            }
            costs
        }
        CastingMethod::FaceDown | CastingMethod::FaceDownPlayFrom { .. } => Vec::new(),
        CastingMethod::Alternative(idx) => spell
            .alternative_casts
            .get(*idx)
            .map(|method| method.non_mana_costs())
            .unwrap_or_default(),
        CastingMethod::PlayFrom {
            use_alternative: Some(idx),
            zone,
            ..
        } => {
            crate::decision::resolve_play_from_alternative_method(game, caster, spell, *zone, *idx)
                .or_else(|| spell.cast_alternative_method_owned())
                .map(|method| method.non_mana_costs())
                .unwrap_or_default()
        }
        _ => Vec::new(),
    }
}

pub(super) fn cost_references_x(cost: &crate::costs::Cost) -> bool {
    cost.effect_ref()
        .is_some_and(|effect| effect.references_cost_x())
}

pub(super) fn max_x_from_non_mana_costs(
    game: &GameState,
    caster: PlayerId,
    source: ObjectId,
    costs: &[crate::costs::Cost],
) -> Option<u32> {
    let mut max_x: Option<u32> = None;

    let source_is_reserved_for_tap = costs.iter().any(crate::costs::Cost::requires_tap);
    let source_is_reserved_for_untap = costs.iter().any(crate::costs::Cost::requires_untap);
    for cost in costs {
        let Some(effect) = cost.effect_ref() else {
            continue;
        };
        // The source cannot also satisfy an untapped-object choice when a
        // separate {T} cost already consumes its untapped state. Keep the
        // printed filter intact and narrow only this hypothetical X bound.
        // The same reservation applies to {Q} and a tapped-object untap choice.
        let reserved_choice = if source_is_reserved_for_tap || source_is_reserved_for_untap {
            effect
                .downcast_ref::<crate::effects::ChooseObjectsEffect>()
                .filter(|choose| {
                    !choose.filter.other
                        && ((source_is_reserved_for_tap && choose.filter.untapped)
                            || (source_is_reserved_for_untap && choose.filter.tapped))
                })
                .map(|choose| {
                    let mut choose = choose.clone();
                    choose.filter.other = true;
                    crate::effect::Effect::new(choose)
                })
        } else {
            None
        };
        let effect = reserved_choice.as_ref().unwrap_or(effect);
        if let Some(matching) = effect.max_cost_x(game, source, caster) {
            // A fixed "put N counters on this" component of the same total
            // cost is paid first (CR 601.2h), so "[-X]" plus Carth the Lion's
            // additional "[+1]" may remove one more counter than are present.
            let removal = effect
                .downcast_ref::<crate::effects::WithIdEffect>()
                .map_or(effect, |observed| &observed.effect)
                .downcast_ref::<crate::effects::RemoveAnyCountersFromSourceEffect>();
            let matching = match removal.and_then(|removal| removal.counter_type) {
                Some(kind) => matching.saturating_add(
                    costs
                        .iter()
                        .filter_map(|other| match other.compiled_model() {
                            Some(ironsmith_core::Cost::AddCounters { counter_type, count })
                                if *counter_type == kind =>
                            {
                                Some(*count)
                            }
                            _ => None,
                        })
                        .fold(0u32, u32::saturating_add),
                ),
                None => matching,
            };
            max_x = Some(max_x.map_or(matching, |prev| prev.min(matching)));
        }
    }

    max_x
}

fn max_x_from_static_abilities(
    game: &GameState,
    caster: PlayerId,
    source: ObjectId,
) -> Option<u32> {
    let spell = game.object(source)?;
    let mut max_x: Option<u32> = None;
    for ability in spell.abilities.iter() {
        if !ability.functional_zones.contains(&Zone::Stack) {
            continue;
        }
        let crate::ability::AbilityKind::Static(static_ability) = &ability.kind else {
            continue;
        };
        let Some(value) = static_ability.this_spell_x_maximum_value() else {
            continue;
        };
        let ctx = crate::effects::ExecutionContext::new_default(source, caster);
        let Ok(resolved) = crate::effects::helpers::resolve_value(game, &value, &ctx) else {
            continue;
        };
        let resolved = resolved.max(0) as u32;
        max_x = Some(max_x.map_or(resolved, |prev: u32| prev.min(resolved)));
    }
    max_x
}

fn min_x_from_static_abilities(
    game: &GameState,
    caster: PlayerId,
    source: ObjectId,
) -> Option<u32> {
    let spell = game.object(source)?;
    let mut min_x = None;
    for ability in spell.abilities.iter() {
        if !ability.functional_zones.contains(&Zone::Stack) {
            continue;
        }
        let crate::ability::AbilityKind::Static(static_ability) = &ability.kind else {
            continue;
        };
        let Some(value) = static_ability.this_spell_x_minimum_value() else {
            continue;
        };
        let ctx = crate::effects::ExecutionContext::new_default(source, caster);
        let Ok(resolved) = crate::effects::helpers::resolve_value(game, &value, &ctx) else {
            continue;
        };
        let resolved = resolved.max(0) as u32;
        min_x = Some(min_x.map_or(resolved, |prev: u32| prev.max(resolved)));
    }
    min_x
}

pub(super) fn activation_cost_steps_reference_x(steps: &[ActivationCostStep]) -> bool {
    steps.iter().any(|step| match step {
        ActivationCostStep::Cost(cost) | ActivationCostStep::Sacrifice { cost, .. } => {
            cost_references_x(cost)
        }
        ActivationCostStep::CardChoice(_) => false,
    })
}

pub(super) fn max_x_from_activation_cost_steps(
    game: &GameState,
    caster: PlayerId,
    source: ObjectId,
    steps: &[ActivationCostStep],
) -> Option<u32> {
    let costs: Vec<_> = steps
        .iter()
        .filter_map(|step| match step {
            ActivationCostStep::Cost(cost) | ActivationCostStep::Sacrifice { cost, .. } => {
                Some(cost.clone())
            }
            ActivationCostStep::CardChoice(_) => None,
        })
        .collect();
    max_x_from_non_mana_costs(game, caster, source, &costs)
}

pub(super) fn cast_x_choices(
    game: &GameState,
    pending: &PendingCast,
) -> Result<Option<Vec<u32>>, GameLoopError> {
    let Some(spell) = game.object(pending.spell_id) else {
        return Ok(None);
    };
    let mut choices = crate::decision::spell_defined_x_values(game, pending.caster, spell)
        .map_err(GameLoopError::ExecutionFailed)?;
    let mut costs = non_mana_costs_for_casting_method(
        game, pending.caster, spell, &pending.casting_method,
    );
    if let Some(cost) = &pending.effect_alternative_cost {
        costs.extend(cost.non_mana_costs().cloned());
    }
    for cost in costs {
        let Some(selection) = cost.effect_ref()
            .and_then(|effect| effect.downcast_ref::<crate::effects::ChooseObjectsEffect>())
        else {
            continue;
        };
        if let Some(values) = crate::effects::composition::choose_objects::mana_value_cost_choices(
            selection, game, pending.spell_id, pending.caster,
        ) {
            match &mut choices {
                Some(existing) => existing.retain(|x| values.binary_search(x).is_ok()),
                None => choices = Some(values),
            }
        }
    }
    Ok(choices)
}

pub(super) fn compute_spell_cast_x_bounds(
    game: &GameState,
    caster: PlayerId,
    stack_id: ObjectId,
    casting_method: &CastingMethod,
    mana_cost_to_pay: Option<&crate::mana::ManaCost>,
) -> (bool, u32, u32) {
    let Some(spell) = game.object(stack_id) else {
        return (false, 0, 0);
    };

    let text_defines_x = spell.abilities.iter().any(|ability| ability.functional_zones.contains(&Zone::Stack)
        && matches!(&ability.kind, crate::ability::AbilityKind::Static(rule) if rule.this_spell_x_definition_value().is_some()));
    let printed_has_x = spell.mana_cost.as_ref().is_some_and(|cost| cost.has_x());
    let pay_has_x = mana_cost_to_pay.is_some_and(|cost| cost.has_x());

    let mut non_mana_costs = non_mana_costs_for_casting_method(game, caster, spell, casting_method);
    non_mana_costs.extend(spell.additional_non_mana_costs());
    if let Some(receipt) = &spell.cast_play_permission {
        non_mana_costs.extend_from_slice(&receipt.additional_costs);
    }

    let costs_need_x = non_mana_costs.iter().any(cost_references_x);
    // "As an additional cost to cast this spell, choose a number between 0
    // and 5" (Liquid Fire): a bounded number announced while casting is an X
    // announcement (CR 601.2b) even with no X in any cost; its bounds are the
    // spell's own X maximum/minimum statics.
    let announces_bounded_number = max_x_from_static_abilities(game, caster, stack_id).is_some();
    let needs_x = printed_has_x || pay_has_x || costs_need_x || announces_bounded_number;
    if !needs_x {
        return (false, 0, 0);
    }

    // "If you cast this spell this way, X can't be 0" binds only the method
    // that carries it (Light Up the Night's flashback).
    let method_min_x = match casting_method {
        CastingMethod::Alternative(index) => spell
            .alternative_casts
            .get(*index)
            .map_or(0, |method| match method {
                crate::alternative_cast::AlternativeCastingMethod::Flashback {
                    x_minimum, ..
                } => *x_minimum,
                _ => 0,
            }),
        _ => 0,
    };
    let min_x = min_x_from_static_abilities(game, caster, stack_id)
        .unwrap_or(0)
        .max(method_min_x)
        .max(crate::grant_registry::permission_minimum_x(game, caster, spell, casting_method));
    // CR 107.3b: X in the printed cost cannot be chosen for a fixed
    // alternative price, unless the spell itself defines X.
    if printed_has_x && !text_defines_x && selected_fixed_alternative_price(game, caster, spell, casting_method) {
        return (true, min_x, 0);
    }
    // CR 107.3b: a separately selected price that doesn't contain X fixes
    // printed mana-cost X at zero, even if another additional cost mentions X.
    if printed_has_x && !text_defines_x
        && spell.cast_price.as_ref().is_some_and(|price| {
            !price
                .total_cost
                .costs()
                .iter()
                .any(|cost| cost.mana_cost_ref().is_some_and(crate::mana::ManaCost::has_x)
                    || cost_references_x(cost))
        })
    {
        return (true, min_x, 0);
    }
    let mut max_x: Option<u32> = None;

    // Announce X before payment. Mana production cannot be reliably predicted;
    // an unaffordable announcement can be cancelled during payment.
    if let Some(max_cost) = max_x_from_non_mana_costs(game, caster, stack_id, &non_mana_costs) {
        max_x = Some(max_x.map_or(max_cost, |prev| prev.min(max_cost)));
    }

    if let Some(max_static) = max_x_from_static_abilities(game, caster, stack_id) {
        max_x = Some(max_x.map_or(max_static, |prev| prev.min(max_static)));
    }

    (true, min_x, max_x.unwrap_or(u32::MAX))
}

fn selected_fixed_alternative_price(
    game: &GameState,
    caster: PlayerId,
    spell: &crate::object::Object,
    casting_method: &CastingMethod,
) -> bool {
    crate::decision::alternative_method_for_casting_method(game, caster, spell, casting_method)
        .as_ref()
        .is_some_and(crate::decision::alternative_price_fixes_printed_x)
}

/// Format an alternative casting method's name and cost description.
pub(super) fn format_alternative_method(
    method: &crate::alternative_cast::AlternativeCastingMethod,
    spell: &crate::object::Object,
) -> (String, String) {
    use crate::alternative_cast::AlternativeCastingMethod;

    match method {
        AlternativeCastingMethod::Dash { cost } => {
            let cost_desc = format_mana_cost_simple(cost);
            ("Dash".to_string(), cost_desc)
        }
        AlternativeCastingMethod::Blitz { total_cost } => {
            let cost_desc = total_cost
                .mana_cost()
                .map(format_mana_cost_simple)
                .unwrap_or_else(|| "0".to_string());
            ("Blitz".to_string(), cost_desc)
        }
        AlternativeCastingMethod::Warp {
            cost,
            additional_cost,
            descriptive,
        } => {
            let mut cost_desc = format_mana_cost_simple(cost);
            for component in additional_cost.costs() {
                cost_desc.push_str(&format!(", {}", component.display()));
            }
            (
                (if *descriptive { "Defined delayed exile" } else { "Warp" }).to_string(),
                format!("{cost_desc}, exile later and cast from exile"),
            )
        }
        AlternativeCastingMethod::Plot { cost } => {
            let cost_desc = format_mana_cost_simple(cost);
            (
                "Plot".to_string(),
                format!("{} to plot, free later", cost_desc),
            )
        }
        AlternativeCastingMethod::Suspend { cost, time } => {
            let cost_desc = format_mana_cost_simple(cost);
            (
                "Suspend".to_string(),
                format!("{cost_desc} with {time} time counters"),
            )
        }
        AlternativeCastingMethod::Disturb { cost } => {
            let cost_desc = format_mana_cost_simple(cost);
            ("Disturb".to_string(), format!("{cost_desc} from graveyard"))
        }
        AlternativeCastingMethod::Overload { cost, .. } => {
            let cost_desc = format_mana_cost_simple(cost);
            (
                method.name().to_string(),
                format!("{cost_desc} with each-mode text"),
            )
        }
        AlternativeCastingMethod::Cleave { cost, .. } => {
            let cost_desc = format_mana_cost_simple(cost);
            (
                method.name().to_string(),
                format!("{cost_desc} with bracketed text removed"),
            )
        }
        AlternativeCastingMethod::Awaken { cost, .. } => {
            let cost_desc = format_mana_cost_simple(cost);
            (method.name().to_string(), cost_desc)
        }
        AlternativeCastingMethod::Flashback { .. } => {
            let cost_desc = method
                .mana_cost()
                .map(format_mana_cost_simple)
                .unwrap_or_else(|| "0".to_string());
            ("Flashback".to_string(), cost_desc)
        }
        AlternativeCastingMethod::Harmonize { .. } => {
            let cost_desc = method
                .mana_cost()
                .map(format_mana_cost_simple)
                .unwrap_or_else(|| "0".to_string());
            (
                "Harmonize".to_string(),
                format!("{cost_desc} from graveyard"),
            )
        }
        AlternativeCastingMethod::BeamMeUp { .. } => (
            "Beam me up".to_string(),
            format!("{}, return a creature you control", method.mana_cost()
                .map(format_mana_cost_simple).unwrap_or_else(|| "0".to_string())),
        ),
        AlternativeCastingMethod::Retrace { .. } => {
            let mut parts = Vec::new();
            if let Some(mana) = method.mana_cost() {
                parts.push(format_mana_cost_simple(mana));
            }
            for cost in method.non_mana_costs() {
                let rendered = cost.display();
                if !rendered.trim().is_empty() {
                    parts.push(rendered);
                }
            }
            ("Retrace".to_string(), parts.join(", "))
        }
        AlternativeCastingMethod::JumpStart { .. } => {
            // Jump-start uses the spell's mana cost plus discarding a card
            let cost_desc = spell
                .mana_cost
                .as_ref()
                .map(|cost| format_mana_cost_simple(cost))
                .unwrap_or_else(|| "0".to_string());
            (
                "Jump-Start".to_string(),
                format!("{}, Discard a card", cost_desc),
            )
        }
        AlternativeCastingMethod::Escape {
            cost, exile_count, ..
        } => {
            let cost_desc = cost
                .as_ref()
                .map(format_mana_cost_simple)
                .or_else(|| {
                    spell
                        .mana_cost
                        .as_ref()
                        .map(|cost| format_mana_cost_simple(cost))
                })
                .unwrap_or_else(|| "0".to_string());
            (
                "Escape".to_string(),
                format!("{}, Exile {} cards from graveyard", cost_desc, exile_count),
            )
        }
        AlternativeCastingMethod::Bestow { .. } => {
            let mut parts = Vec::new();
            if let Some(mana) = method.mana_cost() {
                parts.push(format_mana_cost_simple(mana));
            }
            for cost in method.non_mana_costs() {
                let rendered = cost.display();
                if !rendered.trim().is_empty() {
                    parts.push(rendered);
                }
            }
            ("Bestow".to_string(), parts.join(", "))
        }
        AlternativeCastingMethod::Mutate { cost } => {
            ("Mutate".to_string(), format_mana_cost_simple(cost))
        }
        AlternativeCastingMethod::Composed { .. } | AlternativeCastingMethod::FromZone { .. } => {
            let mana_cost = method.mana_cost();
            let name = method.name();
            let mut parts = Vec::new();
            if let Some(mana) = mana_cost {
                parts.push(format_mana_cost_simple(mana));
            }
            for cost in method.non_mana_costs() {
                let rendered = cost.display();
                if !rendered.trim().is_empty() {
                    parts.push(rendered);
                }
            }
            let cost_desc = if parts.is_empty() {
                "Free".to_string()
            } else {
                parts.join(", ")
            };
            (name.to_string(), cost_desc)
        }
        AlternativeCastingMethod::Trap {
            cost, condition, ..
        } => {
            let cost_desc = format_mana_cost_simple(cost);
            let condition_desc = match condition {
                crate::alternative_cast::TrapCondition::OpponentCastSpells { count } => {
                    format!("If opponent cast {}+ spells this turn", count)
                }
                crate::alternative_cast::TrapCondition::OpponentSearchedLibrary => {
                    "If opponent searched their library".to_string()
                }
                crate::alternative_cast::TrapCondition::OpponentCreatureEntered => {
                    "If opponent had a creature enter".to_string()
                }
                crate::alternative_cast::TrapCondition::CreatureDealtDamageToYou => {
                    "If a creature dealt damage to you".to_string()
                }
            };
            (
                "Trap".to_string(),
                format!("{} ({})", cost_desc, condition_desc),
            )
        }
        AlternativeCastingMethod::Madness { total_cost } => {
            let cost_desc = total_cost.display();
            ("Madness".to_string(), cost_desc)
        }
        AlternativeCastingMethod::Miracle { cost } => {
            let cost_desc = format_mana_cost_simple(cost);
            ("Miracle".to_string(), cost_desc)
        }
        AlternativeCastingMethod::FlashWithAdditionalCost {
            additional_cost, ..
        } => (
            "Flash".to_string(),
            format!("{} more", format_mana_cost_simple(additional_cost)),
        ),
        AlternativeCastingMethod::Foretell { cost } => {
            let cost_desc = format_mana_cost_simple(cost);
            ("Foretell".to_string(), cost_desc)
        }
    }
}

/// Helper to extract modal spec from a spell's effects.
///
/// Searches through the spell's effects to find if it has a modal effect.
/// For compositional effects like ConditionalEffect, this evaluates conditions at cast time
/// to determine which branch's modal spec to use (e.g., Akroma's Will checking YouControlCommander).
/// Returns the modal specification if found.
pub(super) fn extract_modal_spec_from_spell(
    game: &GameState,
    spell_id: ObjectId,
    controller: PlayerId,
) -> Option<crate::effects::ModalSpec> {
    let obj = game.object(spell_id)?;

    // Check spell effects with context to handle conditional effects like Akroma's Will
    if let Some(ref effects) = obj.spell_effect {
        for effect in effects.all_effects() {
            if let Some(spec) = effect
                .0
                .get_modal_spec_with_context(game, controller, spell_id)
            {
                return Some(spec);
            }
        }
    }

    None
}

/// Helper to extract modal spec from a resolution program.
pub(super) fn extract_modal_spec_from_program(
    game: &GameState,
    effects: &crate::resolution::ResolutionProgram,
    controller: PlayerId,
    source: ObjectId,
) -> Option<crate::effects::ModalSpec> {
    for effect in effects.all_effects() {
        if let Some(spec) = effect
            .0
            .get_modal_spec_with_context(game, controller, source)
        {
            return Some(spec);
        }
    }

    None
}

/// Retain a casting choice on the exact modal instruction. Spliced programs
/// keep independent choices; program copies retain these instruction values.
pub(super) fn bind_next_cast_modes(
    game: &GameState,
    program: crate::resolution::ResolutionProgram,
    controller: PlayerId,
    source: ObjectId,
    modes: &[usize],
) -> Result<crate::resolution::ResolutionProgram, GameLoopError> {
    fn bind(game: &GameState, effect: Effect, controller: PlayerId, source: ObjectId,
        modes: &[usize], bound: &mut bool) -> Effect {
        if *bound { return effect; }
        if let Some(modal) = effect.downcast_ref::<crate::effects::ChooseModeEffect>() {
            if modal.chooser.is_none() && modal.announced_modes.is_none() {
                let mut modal = modal.clone();
                modal.announced_modes = Some(modes.to_vec());
                *bound = true;
                return Effect::new(modal);
            }
        }
        if let Some(conditional) = effect.downcast_ref::<crate::effects::ConditionalEffect>() {
            let mut conditional = conditional.clone();
            let branch = if crate::condition_eval::evaluate_condition_cast_time(game,
                &conditional.condition, controller, source) {
                &mut conditional.if_true
            } else { &mut conditional.if_false };
            for child in branch { *child = bind(game, child.clone(), controller, source, modes, bound); }
            return Effect::new(conditional);
        }
        effect
    }
    let mut bound = false;
    let program = program.try_map_effects(|effect| Ok::<_, GameLoopError>(
        bind(game, effect, controller, source, modes, &mut bound)))?;
    if !bound { return Err(GameLoopError::InvalidState("Missing modal instruction for casting choice".into())); }
    Ok(program)
}

// CR 601.2b. An X in a mode's result (for example, damage or cards drawn)
// doesn't affect its availability. Only announce X early when the mode range
// or a target restriction needs the number to construct the mode menu.
fn modal_choices_need_x(
    game: &GameState,
    pending: &PendingCast,
    spec: &crate::effects::ModalSpec,
) -> bool {
    use crate::effect::Value;
    use crate::filter::{Comparison, ObjectFilter};
    use crate::target::ChooseSpec;

    fn needs_x(value: &Value) -> bool {
        match value.unhinted() {
            Value::X | Value::XTimes(_) => true,
            Value::Scaled(v, _) | Value::DividedRoundedDown(v, _) | Value::HalfRoundedDown(v) => {
                needs_x(v)
            }
            Value::Add(a, b) | Value::Min(a, b) => needs_x(a) || needs_x(b),
            _ => false,
        }
    }

    fn filter_needs_x(filter: &ObjectFilter) -> bool {
        use Comparison::*;
        [
            &filter.power,
            &filter.toughness,
            &filter.total_power_toughness,
            &filter.mana_value,
            &filter.color_count,
            &filter.card_type_count,
            &filter.creature_type_count,
        ]
        .into_iter()
        .flatten()
        .any(|cmp| match cmp {
            EqualExpr(v)
            | NotEqualExpr(v)
            | LessThanExpr(v)
            | LessThanOrEqualExpr(v)
            | GreaterThanExpr(v)
            | GreaterThanOrEqualExpr(v) => needs_x(v),
            _ => false,
        }) || filter.any_of.iter().any(filter_needs_x)
            || filter
                .target_set_aggregate_constraint
                .as_ref()
                .is_some_and(|range| {
                    range.minimum.as_ref().is_some_and(needs_x) || needs_x(&range.maximum)
                })
    }

    // Inspect the authored target specifications. The ordinary requirements
    // extractor omits impossible targets, including comparisons against an
    // unannounced X, so checking that list would hide the dependency.
    fn targets_need_x(effect: &Effect) -> bool {
        if let Some(profile) = effect.target_selection_profile() {
            let spec = profile.spec;
            if spec.count_value().is_some_and(needs_x)
                || match spec.base() {
                    ChooseSpec::Object(filter)
                    | ChooseSpec::ObjectOrPlayer(filter, _)
                    | ChooseSpec::All(filter) => filter_needs_x(filter),
                    _ => false,
                }
            {
                return true;
            }
        }
        let mut found = false;
        effect.visit_child_effects(&mut |child| found = found || targets_need_x(child));
        found
    }

    needs_x(&spec.min_modes)
        || needs_x(&spec.max_modes)
        || game
            .object(pending.spell_id)
            .and_then(|spell| spell.spell_effect.as_ref())
            .is_some_and(|program| program.all_effects().into_iter().any(targets_need_x))
}

/// Check for modal effects and either prompt for mode selection or continue to splice choices.
///
/// Per MTG rule 601.2b, modes must be chosen before targets.
/// This is called after the spell is proposed (moved to stack).
pub(super) fn check_modes_or_continue(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    state: &mut PriorityLoopState,
    pending: PendingCast,
    decision_maker: &mut impl DecisionMaker,
) -> Result<GameProgress, GameLoopError> {
    // Check if the spell has modal effects (with context for conditional effects like Akroma's Will)
    if let Some(modal_spec) = extract_modal_spec_from_spell(game, pending.spell_id, pending.caster)
    {
        let mut pending = pending;
        // CR 700.2 / 601.2b: "An opponent chooses one —" — that opponent
        // chooses the modes now, as the spell is cast. When several players
        // are eligible, the caster chooses which one.
        if let Some(filter) = modal_spec.cast_chooser.as_ref()
            && pending.mode_chooser.is_none()
        {
            let candidates =
                target_chooser_candidates(game, pending.caster, pending.spell_id, filter, None);
            match candidates.as_slice() {
                [] => {
                    return Err(GameLoopError::InvalidState(
                        "No player can choose this spell's modes".to_string(),
                    ));
                }
                [only] => pending.mode_chooser = Some(*only),
                _ => {
                    let subject = game
                        .object(pending.spell_id)
                        .map(|o| o.name.to_string())
                        .unwrap_or_else(|| "spell".to_string());
                    let ctx = mode_chooser_context(
                        game,
                        pending.caster,
                        pending.spell_id,
                        subject,
                        &candidates,
                    );
                    pending.stage = CastStage::ChoosingModeChooser;
                    pending.pending_mode_chooser_candidates = candidates;
                    state.pending_cast = Some(pending);
                    return Ok(GameProgress::NeedsDecisionCtx(
                        crate::decisions::context::DecisionContext::SelectOptions(ctx),
                    ));
                }
            }
        }
        // The mode chooser is the spell's chosen player: "that player" in
        // its modes and target restrictions names them from here on.
        if let Some(chooser) = pending.mode_chooser {
            game.set_chosen_player(pending.spell_id, chooser);
        }
        // "Choose X" defines X by choosing modes. For other modal spells
        // keep modes first unless their legal choices require X.
        if pending.x_value.is_none()
            && !pending.x_announced_before_modes
            && x_defined_mode_count_range(game, &pending, &modal_spec).is_none()
            && pending_cast_base_mana_cost(game, &pending).is_some_and(|cost| cost.has_x())
            && modal_choices_need_x(game, &pending, &modal_spec)
        {
            pending.x_announced_before_modes = true;
            return check_x_or_continue(game, trigger_queue, state, pending, decision_maker);
        }
        let mode_player = pending.mode_chooser.unwrap_or(pending.caster);
        let player = pending.caster;
        let source = pending.spell_id;
        let spell_effects = game
            .object(source)
            .map(|obj| {
                obj.spell_effect
                    .as_ref()
                    .map(|program| program.all_effects_owned())
                    .unwrap_or_default()
            })
            .unwrap_or_default();

        // Resolve min/max mode counts
        let base_max_modes = resolve_modal_count_value(
            &modal_spec.max_modes,
            pending.x_value,
            modal_spec.mode_descriptions.len().max(1),
        );
        let base_min_modes =
            resolve_modal_count_value(&modal_spec.min_modes, pending.x_value, base_max_modes);
        let (base_min_modes, base_max_modes) =
            x_defined_mode_count_range(game, &pending, &modal_spec)
                .unwrap_or((base_min_modes, base_max_modes));
        let conditional_range = conditional_mode_range_for_pending(game, &pending, &modal_spec);
        let (min_modes, max_modes) = conditional_range
            .map(|(_, conditional_min, conditional_max)| {
                (
                    base_min_modes.min(conditional_min),
                    base_max_modes.max(conditional_max),
                )
            })
            .unwrap_or((base_min_modes, base_max_modes));

        let spell_name = game
            .object(source)
            .map(|o| o.name.to_string())
            .unwrap_or_else(|| "spell".to_string());

        let base_has_legal_targets =
            spell_has_legal_targets(game, &spell_effects, player, Some(source));
        let conditional_has_legal_targets =
            if let Some((optional_cost_index, _, _)) = conditional_range {
                let mut hypothetical = game.clone();
                if let Some(spell) = hypothetical.object_mut(source) {
                    spell.optional_costs_paid.pay_times(optional_cost_index, 1);
                }
                hypothetical
                    .refresh_continuous_state()
                    .map_err(crate::effects::ExecutionError::ContinuousDiscovery)?;
                spell_has_legal_targets(&hypothetical, &spell_effects, player, Some(source))
            } else {
                false
            };
        if !base_has_legal_targets && !conditional_has_legal_targets {
            if pending.x_announced_before_modes {
                // The announced X left no mode castable (CR 601.2c): reverse
                // the proposal rather than strand the cast.
                state.rollback_action(game);
                return Err(GameLoopError::ActionCancelled(
                    "No mode can be chosen with the announced X".to_string(),
                ));
            }
            return Err(GameLoopError::InvalidState(
                "No legal mode/target combination available".to_string(),
            ));
        }

        let mode_options: Vec<crate::decisions::specs::ModeOption> = modal_spec
            .mode_descriptions
            .iter()
            .enumerate()
            .map(|(i, desc)| {
                let legal = spell_has_legal_targets_with_mode_preview(
                    game,
                    &spell_effects,
                    player,
                    Some(source),
                    &[i],
                );
                crate::decisions::specs::ModeOption::with_legality(i, desc.clone(), legal)
            })
            .collect();

        // Set up pending cast for modes stage
        pending.stage = CastStage::ChoosingModes;
        state.pending_cast = Some(pending);

        Ok(GameProgress::NeedsDecisionCtx(
            crate::decisions::context::DecisionContext::Modes(
                crate::decisions::context::ModesContext {
                    player: mode_player,
                    source: Some(source),
                    spell_name,
                    spec: crate::decisions::ModesSpec::new(
                        source,
                        mode_options,
                        min_modes,
                        max_modes,
                        modal_spec.allow_repeated_modes,
                        modal_spec.mode_point_costs,
                    ),
                },
            ),
        ))
    } else {
        if pending.spliced_cards.is_empty() {
            check_splice_or_continue(game, trigger_queue, state, pending, decision_maker)
        } else {
            check_optional_costs_or_continue(game, trigger_queue, state, pending, decision_maker)
        }
    }
}

fn splice_quality_matches_spell(
    game: &GameState,
    spell_id: ObjectId,
    quality: crate::static_abilities::SpliceQuality,
) -> bool {
    match quality {
        crate::static_abilities::SpliceQuality::Arcane => {
            game.current_has_subtype(spell_id, crate::types::Subtype::Arcane)
        }
        crate::static_abilities::SpliceQuality::InstantOrSorcery => {
            game.current_has_card_type(spell_id, crate::types::CardType::Instant)
                || game.current_has_card_type(spell_id, crate::types::CardType::Sorcery)
        }
    }
}

fn applicable_splice_spec(
    game: &GameState,
    card_id: ObjectId,
    spell_id: ObjectId,
) -> Option<crate::static_abilities::SpliceSpec<crate::costs::Cost>> {
    game.current_abilities_shared(card_id)?
        .iter()
        .filter_map(|ability| match &ability.kind {
            crate::ability::AbilityKind::Static(static_ability) => {
                static_ability.splice_spec().cloned()
            }
            _ => None,
        })
        .find(|spec| splice_quality_matches_spell(game, spell_id, spec.quality)
            && game.object(card_id).is_some_and(|card| card.zone == spec.source_zone.unwrap_or(Zone::Hand)))
}

/// Continue CR 601.2b after modes by offering every applicable splice card in
/// the caster's hand. The order returned by the chooser is the order in which
/// the added programs resolve, after the main spell's own program.
pub(super) fn check_splice_or_continue(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    state: &mut PriorityLoopState,
    mut pending: PendingCast,
    decision_maker: &mut impl DecisionMaker,
) -> Result<GameProgress, GameLoopError> {
    let hand = game
        .player(pending.caster)
        .map(|player| player.hand.clone())
        .unwrap_or_default();
    // Only the owner knows which of its hidden hand cards have splice: for a
    // player whose open decklist holds a splice card, offer this peer's
    // private hand cards too (as `hidden_hand_choices` does) whenever a
    // splice could apply to this spell, so every peer asks. Chosen cards are
    // opened before the answer replays and validated then.
    let hidden_splice_choice = game.is_hidden_splice_player(pending.caster)
        && [
            crate::static_abilities::SpliceQuality::Arcane,
            crate::static_abilities::SpliceQuality::InstantOrSorcery,
        ]
        .into_iter()
        .any(|quality| splice_quality_matches_spell(game, pending.spell_id, quality))
        && hand.iter().any(|card_id| {
            *card_id != pending.spell_id && game.hidden_identity_is_private(*card_id)
        });
    let graveyard = game.player(pending.caster).map(|player| player.graveyard.clone()).unwrap_or_default();
    let candidates = hand
        .into_iter().chain(graveyard)
        .filter(|card_id| {
            applicable_splice_spec(game, *card_id, pending.spell_id).is_some()
                || (hidden_splice_choice
                    && *card_id != pending.spell_id
                    && game.is_hidden_card_placeholder(*card_id))
        })
        .map(|card_id| {
            let name = game
                .object(card_id)
                .map(|card| card.name.to_string())
                .unwrap_or_else(|| format!("Card #{}", card_id.0));
            crate::decisions::context::SelectableObject::new(card_id, name)
                .with_selection_identity(crate::decisions::context::SelectionIdentity::StableId)
                .with_reveal_policy(crate::decisions::context::SelectionRevealPolicy::Public)
        })
        .collect::<Vec<_>>();

    if candidates.is_empty() && !hidden_splice_choice {
        return check_optional_costs_or_continue(
            game,
            trigger_queue,
            state,
            pending,
            decision_maker,
        );
    }

    let max = candidates.len();
    let spell_name = game
        .object(pending.spell_id)
        .map(|spell| spell.name.to_string())
        .unwrap_or_else(|| "spell".to_string());
    pending.stage = CastStage::ChoosingSplices;
    let player = pending.caster;
    let source = pending.spell_id;
    state.pending_cast = Some(pending);
    let context = crate::decisions::context::SelectObjectsContext::new(
        player,
        Some(source),
        format!("Reveal cards to splice onto {spell_name}, in resolution order"),
        candidates,
        0,
        Some(max),
    )
    .require_explicit_choice()
    .with_selection_identity(crate::decisions::context::SelectionIdentity::StableId)
    .with_reveal_policy(crate::decisions::context::SelectionRevealPolicy::Public);
    Ok(GameProgress::NeedsDecisionCtx(
        crate::decisions::context::DecisionContext::SelectObjects(context),
    ))
}

/// Resume a retained price subchoice before source movement or receipt commit.
pub(super) fn apply_splice_price_response(
    game:&mut GameState,trigger_queue:&mut TriggerQueue,state:&mut PriorityLoopState,
    choices:&[usize],decision_maker:&mut impl DecisionMaker,
)->Result<GameProgress,GameLoopError>{
    let pending=state.pending_cast.as_mut().ok_or_else(||GameLoopError::InvalidState("No pending casting price".into()))?;
    let (selected,donor,prices)=pending.splice_price_offer.take().ok_or_else(||GameLoopError::InvalidState("No retained named casting price offer".into()))?;
    let Some(cost)=choices.first().filter(|_|choices.len()==1).and_then(|choice|prices.get(*choice)).cloned()else{
        state.rollback_action(game);return Err(GameLoopError::ActionCancelled("Choose exactly one offered named casting price".into()));
    };
    pending.splice_prices.insert(donor,cost);
    apply_splice_response(game,trigger_queue,state,&selected,decision_maker)
}

/// Bind each payment to its donor before source movement or symbol announcements.
fn splice_payment_options(
    game: &GameState,
    pending: &PendingCast,
    donor: ObjectId,
    spec: &crate::static_abilities::SpliceSpec<crate::costs::Cost>,
    decision_maker: &mut impl DecisionMaker,
) -> Result<Vec<crate::cost::TotalCost>, GameLoopError> {
    use crate::cost::{CostPaymentError, TotalCost};
    let mut prices = Vec::new();
    let mut unavailable = None;
    for parts in spec.cost.payment_branches() {
        let bound = parts
            .iter()
            .map(|part| {
                let Some(dynamic) = part.dynamic_mana_cost_ref() else {
                    return Ok(part.clone());
                };
                let mut context =
                    ExecutionContext::new(donor, pending.caster, &mut *decision_maker)
                        .with_provenance(pending.provenance);
                crate::special_actions::resolve_dynamic_mana_cost(game, dynamic, &mut context)
                    .map(crate::costs::Cost::mana)
            })
            .collect::<Result<Vec<_>, _>>();
        match bound {
            Ok(parts) => prices.push(TotalCost::from_costs(parts)),
            Err(CostPaymentError::ExecutionFailed(error)) => {
                return Err(GameLoopError::ExecutionFailed(error));
            }
            Err(CostPaymentError::Cancelled) => {
                return Err(GameLoopError::ActionCancelled(
                    "Splice payment cancelled".into(),
                ));
            }
            Err(error) => unavailable = Some(error),
        }
    }
    if prices.is_empty() {
        let message = unavailable.map_or_else(
            || "Selected text source has no payment alternatives".into(),
            |error| format!("Selected text source has no payable dynamic mana cost: {error:?}"),
        );
        return Err(GameLoopError::ActionCancelled(message));
    }
    if let Some(keyword) = spec.custom_keyword.as_deref() {
        let spell = game
            .object(pending.spell_id)
            .ok_or_else(|| GameLoopError::InvalidState("Proposed spell no longer exists".into()))?;
        let modifiers = crate::casting_price_modifiers::CastingPriceModifiers::for_spell(
            game,
            spell,
            pending.caster,
        );
        return Ok(modifiers.named_prices(keyword, prices.iter().map(TotalCost::costs)));
    }
    Ok(prices)
}

/// Apply the simultaneous splice reveal/order choice and extend the proposed
/// stack spell with copied resolution programs and additional costs.
pub(super) fn apply_splice_response(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    state: &mut PriorityLoopState,
    selected_cards: &[ObjectId],
    decision_maker: &mut impl DecisionMaker,
) -> Result<GameProgress, GameLoopError> {
    if state.pending_cast.as_ref().is_some_and(|pending| pending.splice_reveal.is_some()) {
        return Err(GameLoopError::InvalidState("A pending splice reveal needs its actual decision response".into()));
    }
    let mut pending = state.pending_cast.take().ok_or_else(|| {
        GameLoopError::InvalidState("No pending cast for splice response".to_string())
    })?;
    if pending.stage != CastStage::ChoosingSplices {
        state.rollback_action(game);
        return Err(GameLoopError::InvalidState(
            "Splice response outside the splice announcement stage".to_string(),
        ));
    }

    if pending.splice_price_offer.is_some() {
        state.pending_cast=Some(pending);
        return Err(GameLoopError::InvalidState("A retained named price must be chosen before changing the selected text sources".into()));
    }
    let hand = game
        .player(pending.caster)
        .map(|player| player.hand.clone())
        .unwrap_or_default();
    let graveyard = game.player(pending.caster).map(|player| player.graveyard.clone()).unwrap_or_default();
    let mut limited_counts = std::collections::HashMap::new();
    let mut seen = std::collections::HashSet::new();
    let mut additions = Vec::with_capacity(selected_cards.len());
    let mut added_abilities = Vec::new();
    let mut paid_keywords = Vec::new();
    for card_id in selected_cards {
        if !(hand.contains(card_id) || graveyard.contains(card_id)) || !seen.insert(*card_id) {
            state.rollback_action(game);
            return Err(GameLoopError::ActionCancelled(
                "Each selected text source must be a distinct card in the caster's allowed zone"
                    .to_string(),
            ));
        }
        let Some(spec) = applicable_splice_spec(game, *card_id, pending.spell_id) else {
            state.rollback_action(game);
            return Err(GameLoopError::ActionCancelled(
                "Selected card has no splice ability applicable to this spell".to_string(),
            ));
        };
        if let Some(max) = spec.max_per_spell {
            let count = limited_counts.entry((spec.source_zone, spec.source_destination)).or_insert(0u32);
            *count += 1;
            if *count > max {
                state.rollback_action(game);
                return Err(GameLoopError::ActionCancelled("Too many cards selected for this text-adding cost".into()));
            }
        }
        let Some(card) = game.object(*card_id) else {
            state.rollback_action(game);
            return Err(GameLoopError::ActionCancelled(
                "Selected splice card no longer exists".to_string(),
            ));
        };
        // CR 702.47a/c: the spell gains the spliced card's whole rules text,
        // including its splice ability.
        let mut donated=card.abilities_vec();
        for ability in &mut donated { bind_text_addition_origin(ability,card.stable_id); }
        added_abilities.extend(donated);
        if let Some(keyword)=&spec.custom_keyword {paid_keywords.push(keyword.clone());}
        let source_stable = card.stable_id;
        let source_program = card.spell_effect_owned().unwrap_or_default();
        // Bind a selected text source's dynamic prices before it moves. The
        // receiving spell is a distinct object and cannot supply these costs.
        let mut cost = if let Some(frozen) = pending.splice_prices.get(card_id) {
            frozen.clone()
        } else {
            let prices = splice_payment_options(game, &pending, *card_id, &spec, decision_maker)
                .inspect_err(|_| {
                    state.rollback_action(game);
                })?;
            if prices.len() > 1 {
                let options = prices
                    .iter()
                    .enumerate()
                    .map(|(index, cost)| {
                        crate::decisions::context::SelectableOption::new(index, cost.display())
                    })
                    .collect();
                let context = crate::decisions::context::SelectOptionsContext::new(
                    pending.caster,
                    Some(pending.spell_id),
                    "Choose a named casting price",
                    options,
                    1,
                    1,
                );
                pending.splice_price_offer = Some((selected_cards.to_vec(), *card_id, prices));
                state.pending_cast = Some(pending);
                return Ok(GameProgress::NeedsDecisionCtx(
                    crate::decisions::context::DecisionContext::SelectOptions(context),
                ));
            }
            let chosen = prices
                .into_iter()
                .next()
                .expect("splice payment options are nonempty");
            pending.splice_prices.insert(*card_id, chosen.clone());
            chosen
        };
        if let Some(destination) = spec.source_destination {
            let mut filter = crate::filter::ObjectFilter::default();
            filter.specific = Some(*card_id);
            filter.zone = Some(spec.source_zone.unwrap_or(Zone::Hand));
            filter.owner = Some(crate::target::PlayerFilter::You);
            let movement = crate::costs::Cost::effect(crate::effects::MoveToZoneEffect::new(
                crate::target::ChooseSpec::Object(filter), destination, false));
            let mut components = cost.costs().to_vec();
            components.push(movement);
            cost = crate::cost::TotalCost::from_costs(components);
        }
        additions.push((source_stable, cost, source_program));
    }

    let mut replay = super::splice_reveal::PendingSpliceReveal::new(selected_cards.to_vec(), additions, added_abilities);
    if !replay.additions.is_empty() {
        for keyword in paid_keywords {
            let mut reference=crate::cost::OptionalCostRef::new(crate::cost::OptionalCostKind::Additional);
            reference.custom_keyword=Some(keyword.clone());reference.discriminator=Some(format!("text-addition:{keyword}"));
            pending.optional_costs_paid.mark_label_paid(reference);
        }
        let revealed_cards = selected_cards.iter().copied().filter(|id|
            applicable_splice_spec(game, *id, pending.spell_id).is_some_and(|spec| spec.source_destination.is_none())
        ).collect::<Vec<_>>();
        let viewers = game.players.iter().filter(|player| player.is_in_game()).map(|player|player.id).collect::<Vec<_>>();
        for viewer in viewers {
            crate::effects::cards::public_reveal_view(game, decision_maker, viewer, pending.caster,
                pending.spell_id, Zone::Hand, &revealed_cards, "Reveal cards spliced onto a spell");
        }
        // Freeze every simultaneous reveal's source world before any offer's
        // instruction can change another selected donor.
        for card_id in &revealed_cards {
            let snapshot=game.object(*card_id).map(|card|crate::snapshot::ObjectSnapshot::from_object_with_calculated_characteristics(card,game));
            let event=crate::effects::cards::public_reveal_observation(pending.caster,*card_id,Zone::Hand,
                pending.spell_id,snapshot,None,None,pending.provenance);
            let offers=crate::effects::cards::reveal_action_offers_for_event(game,&event)?;
            replay.push_boundary(event,offers);
        }
    }
    pending.splice_reveal=Some(replay);
    super::splice_reveal::continue_reveal(game,trigger_queue,state,pending,decision_maker)
}

pub(super) fn finish_splice_response(
    game: &mut GameState, trigger_queue: &mut TriggerQueue, state: &mut PriorityLoopState,
    mut pending: PendingCast, additions: Vec<(crate::ids::StableId, crate::cost::TotalCost, crate::resolution::ResolutionProgram)>,
    added_abilities: Vec<crate::ability::Ability>, decision_maker: &mut impl DecisionMaker,
) -> Result<GameProgress, GameLoopError> {
    if !additions.is_empty() {
        let mut retained_main = game.object(pending.spell_id)
            .and_then(|spell| spell.spell_effect_owned()).unwrap_or_default();
        if let Some(modes) = pending.chosen_modes.as_deref() {
            retained_main = bind_next_cast_modes(game, retained_main, pending.caster, pending.spell_id, modes)?;
        }
        let Some(spell) = game.object_mut(pending.spell_id) else {
            state.rollback_action(game);
            return Err(GameLoopError::ActionCancelled(
                "Proposed spell no longer exists".to_string(),
            ));
        };
        spell.begin_splice_cast_overlay();
        spell.add_stack_overlay_abilities(added_abilities);
        let mut program = retained_main;
        for (stable_id, cost, added_program) in additions {
            if let Some(state)=spell.splice_cast_state.as_mut() {
                if !state.text_sources.contains(&stable_id){state.text_sources.push(stable_id);}
            }
            pending.spliced_cards.push(stable_id);
            pending.splice_costs.push(cost);
            program.extend(added_program);
        }
        spell.spell_effect = Some(program.into());
        game.refresh_continuous_state()
            .map_err(crate::effects::ExecutionError::ContinuousDiscovery)?;

        // Announce every added modal instruction before deriving targets.
        if extract_modal_spec_from_spell(game, pending.spell_id, pending.caster).is_some() {
            pending.mode_chooser = None;
            return check_modes_or_continue(game, trigger_queue, state, pending, decision_maker);
        }
        let legal = game
            .object(pending.spell_id)
            .and_then(|spell| spell.spell_effect.as_ref())
            .is_none_or(|program| {
                spell_program_has_legal_targets_with_modes(
                    game,
                    program,
                    pending.caster,
                    Some(pending.spell_id),
                    pending.chosen_modes.as_deref(),
                )
            });
        if !legal {
            state.rollback_action(game);
            return Err(GameLoopError::ActionCancelled(
                "Selected splice text has required choices with no legal completion".to_string(),
            ));
        }
        pending.remaining_requirements = game
            .object(pending.spell_id)
            .and_then(|spell| spell.spell_effect.as_ref())
            .map(|program| {
                extract_target_requirements_from_program_with_modes(
                    game,
                    program,
                    pending.caster,
                    Some(pending.spell_id),
                    pending.chosen_modes.as_deref(),
                )
            })
            .unwrap_or_default();
    }

    check_optional_costs_or_continue(game, trigger_queue, state, pending, decision_maker)
}

/// Cast a spell while another spell or ability is resolving, using the same
/// staged CR 601 transaction as an ordinary priority cast.
///
/// Returning `Ok(None)` means the decision maker surfaced an interactive
/// prompt or cancelled the proposal; in either case the game is restored to
/// the point immediately before the proposal. Internal transaction failures
/// remain errors so callers cannot mistake an incomplete CR 601 transaction
/// for a player cancellation.
#[allow(clippy::too_many_arguments)]
pub(crate) fn cast_spell_from_resolving_effect(
    game: &mut GameState,
    spell_id: ObjectId,
    from_zone: Zone,
    caster: PlayerId,
    casting_method: &CastingMethod,
    base_mana_cost_waived: bool,
    mana_cost_reduction: Option<&crate::mana::ManaCost>,
    provenance: ProvNodeId,
    decision_maker: &mut impl DecisionMaker,
) -> Result<Option<ObjectId>, GameLoopError> {
    cast_spell_from_resolving_effect_with_outputs(
        game,
        spell_id,
        from_zone,
        caster,
        casting_method,
        base_mana_cost_waived,
        mana_cost_reduction,
        provenance,
        decision_maker,
    )
    .map(|result| result.map(|cast| cast.new_id))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn cast_spell_from_resolving_effect_with_outputs(
    game: &mut GameState,
    spell_id: ObjectId,
    from_zone: Zone,
    caster: PlayerId,
    casting_method: &CastingMethod,
    base_mana_cost_waived: bool,
    mana_cost_reduction: Option<&crate::mana::ManaCost>,
    provenance: ProvNodeId,
    decision_maker: &mut impl DecisionMaker,
) -> Result<Option<EffectDrivenCastOutputs>, GameLoopError> {
    cast_spell_from_resolving_effect_with_price_and_outputs(
        game,
        spell_id,
        from_zone,
        caster,
        casting_method,
        base_mana_cost_waived,
        None,
        mana_cost_reduction,
        None,
        ironsmith_core::value_model::ManaSpendMode::Normal,
        std::collections::HashMap::new(),
        provenance,
        decision_maker,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn cast_spell_from_resolving_effect_with_context(
    game: &mut GameState,
    spell_id: ObjectId,
    from_zone: Zone,
    caster: PlayerId,
    casting_method: &CastingMethod,
    base_mana_cost_waived: bool,
    mana_cost_reduction: Option<&crate::mana::ManaCost>,
    additional_mana_cost: Option<&crate::mana::ManaCost>,
    mana_spend_mode: ironsmith_core::value_model::ManaSpendMode,
    tagged_objects: std::collections::HashMap<crate::tag::TagKey, Vec<ObjectSnapshot>>,
    provenance: ProvNodeId,
    decision_maker: &mut impl DecisionMaker,
) -> Result<Option<ObjectId>, GameLoopError> {
    cast_spell_from_resolving_effect_with_price(
        game,
        spell_id,
        from_zone,
        caster,
        casting_method,
        base_mana_cost_waived,
        None,
        mana_cost_reduction,
        additional_mana_cost,
        mana_spend_mode,
        tagged_objects,
        provenance,
        decision_maker,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn cast_spell_from_resolving_effect_with_price(
    game: &mut GameState,
    spell_id: ObjectId,
    from_zone: Zone,
    caster: PlayerId,
    casting_method: &CastingMethod,
    base_mana_cost_waived: bool,
    alternative_cost: Option<&crate::cost::TotalCost>,
    mana_cost_reduction: Option<&crate::mana::ManaCost>,
    additional_mana_cost: Option<&crate::mana::ManaCost>,
    mana_spend_mode: ironsmith_core::value_model::ManaSpendMode,
    tagged_objects: std::collections::HashMap<crate::tag::TagKey, Vec<ObjectSnapshot>>,
    provenance: ProvNodeId,
    decision_maker: &mut impl DecisionMaker,
) -> Result<Option<ObjectId>, GameLoopError> {
    cast_spell_from_resolving_effect_with_captured_price(
        game,
        spell_id,
        from_zone,
        caster,
        casting_method,
        base_mana_cost_waived,
        alternative_cost,
        None,
        mana_cost_reduction,
        additional_mana_cost,
        mana_spend_mode,
        tagged_objects,
        provenance,
        decision_maker,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn cast_spell_from_resolving_effect_with_price_and_outputs(
    game: &mut GameState,
    spell_id: ObjectId,
    from_zone: Zone,
    caster: PlayerId,
    casting_method: &CastingMethod,
    base_mana_cost_waived: bool,
    alternative_cost: Option<&crate::cost::TotalCost>,
    mana_cost_reduction: Option<&crate::mana::ManaCost>,
    additional_mana_cost: Option<&crate::mana::ManaCost>,
    mana_spend_mode: ironsmith_core::value_model::ManaSpendMode,
    tagged_objects: std::collections::HashMap<crate::tag::TagKey, Vec<ObjectSnapshot>>,
    provenance: ProvNodeId,
    decision_maker: &mut impl DecisionMaker,
) -> Result<Option<EffectDrivenCastOutputs>, GameLoopError> {
    cast_spell_from_resolving_effect_with_price_lock_and_outputs(
        game,
        spell_id,
        from_zone,
        caster,
        casting_method,
        base_mana_cost_waived,
        alternative_cost,
        mana_cost_reduction,
        additional_mana_cost,
        mana_spend_mode,
        false,
        tagged_objects,
        provenance,
        decision_maker,
        None,
        false,
    )
}

/// As [`cast_spell_from_resolving_effect_with_price_and_outputs`], with the
/// instruction's payment lock: when `land_mana_abilities_only`, the caster
/// may activate only mana abilities of lands they control while paying.
#[allow(clippy::too_many_arguments)]
pub(crate) fn cast_spell_from_resolving_effect_with_price_lock_and_outputs(
    game: &mut GameState,
    spell_id: ObjectId,
    from_zone: Zone,
    caster: PlayerId,
    casting_method: &CastingMethod,
    base_mana_cost_waived: bool,
    alternative_cost: Option<&crate::cost::TotalCost>,
    mana_cost_reduction: Option<&crate::mana::ManaCost>,
    additional_mana_cost: Option<&crate::mana::ManaCost>,
    mana_spend_mode: ironsmith_core::value_model::ManaSpendMode,
    land_mana_abilities_only: bool,
    tagged_objects: std::collections::HashMap<crate::tag::TagKey, Vec<ObjectSnapshot>>,
    provenance: ProvNodeId,
    decision_maker: &mut impl DecisionMaker,
    spell_requirement: Option<(&crate::target::ObjectFilter, &crate::filter::FilterContext)>,
    face_already_selected: bool,
) -> Result<Option<EffectDrivenCastOutputs>, GameLoopError> {
    cast_spell_from_resolving_effect_with_captured_price_and_outputs(
        game,
        spell_id,
        from_zone,
        caster,
        casting_method,
        base_mana_cost_waived,
        alternative_cost,
        None,
        None,
        mana_cost_reduction,
        additional_mana_cost,
        mana_spend_mode,
        land_mana_abilities_only,
        tagged_objects,
        provenance,
        decision_maker,
        spell_requirement,
        face_already_selected,
    )
}

/// A complete explicitly named instruction price, retained by PendingCast.
#[allow(clippy::too_many_arguments)]
pub(crate) fn cast_spell_from_resolving_effect_with_named_price_lock_and_outputs(
    game: &mut GameState,
    spell_id: ObjectId,
    from_zone: Zone,
    caster: PlayerId,
    casting_method: &CastingMethod,
    base_mana_cost_waived: bool,
    alternative_cost: Option<&crate::cost::TotalCost>,
    alternative_cost_label: Option<&str>,
    mana_cost_reduction: Option<&crate::mana::ManaCost>,
    additional_mana_cost: Option<&crate::mana::ManaCost>,
    mana_spend_mode: ironsmith_core::value_model::ManaSpendMode,
    land_mana_abilities_only: bool,
    tagged_objects: std::collections::HashMap<crate::tag::TagKey, Vec<ObjectSnapshot>>,
    provenance: ProvNodeId,
    decision_maker: &mut impl DecisionMaker,
    spell_requirement: Option<(&crate::target::ObjectFilter, &crate::filter::FilterContext)>,
) -> Result<Option<EffectDrivenCastOutputs>, GameLoopError> {
    cast_spell_from_resolving_effect_with_captured_price_and_outputs(
        game,
        spell_id,
        from_zone,
        caster,
        casting_method,
        base_mana_cost_waived,
        alternative_cost,
        alternative_cost_label,
        None,
        mana_cost_reduction,
        additional_mana_cost,
        mana_spend_mode,
        land_mana_abilities_only,
        tagged_objects,
        provenance,
        decision_maker,
        spell_requirement,
        false,
    )
}

/// Consume one revealed draw's linked casting instruction. The ordinary
/// proposal/payment owner still supplies timing, targets, choices and rollback.
pub(crate) fn cast_spell_from_revealed_miracle(
    game: &mut GameState,
    proof: &crate::events::other::RevealedMiracle,
    caster: PlayerId,
    provenance: ProvNodeId,
    decision_maker: &mut impl DecisionMaker,
) -> Result<Option<ObjectId>, GameLoopError> {
    cast_spell_from_revealed_miracle_with_outputs(game, proof, caster, provenance, decision_maker)
        .map(|result| result.map(|cast| cast.new_id))
}

pub(crate) fn cast_spell_from_revealed_miracle_with_outputs(
    game: &mut GameState,
    proof: &crate::events::other::RevealedMiracle,
    caster: PlayerId,
    provenance: ProvNodeId,
    decision_maker: &mut impl DecisionMaker,
) -> Result<Option<EffectDrivenCastOutputs>, GameLoopError> {
    if !game.object(proof.card).is_some_and(|object| {
        object.zone == Zone::Hand
            && object.stable_id == proof.stable_id
            && object.owner == proof.player
    }) {
        return Ok(None);
    }
    game.authorize_miracle_cast(proof.card);
    let result = cast_spell_from_resolving_effect_with_captured_price_and_outputs(
        game,
        proof.card,
        Zone::Hand,
        caster,
        &CastingMethod::Normal,
        false,
        None,
        None,
        Some(&proof.instance.price),
        None,
        None,
        Default::default(),
        false,
        Default::default(),
        provenance,
        decision_maker,
        None,
        false,
    );
    game.revoke_miracle_cast(proof.card);
    result
}

pub(crate) struct EffectDrivenCastOutputs {
    pub(crate) new_id: ObjectId,
    pub(crate) outputs: crate::effects::PublishedEffectOutputs,
}

#[allow(clippy::too_many_arguments)]
fn cast_spell_from_resolving_effect_with_captured_price(
    game: &mut GameState,
    spell_id: ObjectId,
    from_zone: Zone,
    caster: PlayerId,
    casting_method: &CastingMethod,
    base_mana_cost_waived: bool,
    alternative_cost: Option<&crate::cost::TotalCost>,
    miracle_price: Option<&crate::events::other::DrawnMiraclePrice>,
    mana_cost_reduction: Option<&crate::mana::ManaCost>,
    additional_mana_cost: Option<&crate::mana::ManaCost>,
    mana_spend_mode: ironsmith_core::value_model::ManaSpendMode,
    tagged_objects: std::collections::HashMap<crate::tag::TagKey, Vec<ObjectSnapshot>>,
    provenance: ProvNodeId,
    decision_maker: &mut impl DecisionMaker,
) -> Result<Option<ObjectId>, GameLoopError> {
    cast_spell_from_resolving_effect_with_captured_price_and_outputs(
        game,
        spell_id,
        from_zone,
        caster,
        casting_method,
        base_mana_cost_waived,
        alternative_cost,
        None,
        miracle_price,
        mana_cost_reduction,
        additional_mana_cost,
        mana_spend_mode,
        false,
        tagged_objects,
        provenance,
        decision_maker,
        None,
        false,
    )
    .map(|result| result.map(|completed| completed.new_id))
}

#[allow(clippy::too_many_arguments)]
fn cast_spell_from_resolving_effect_with_captured_price_and_outputs(
    game: &mut GameState,
    spell_id: ObjectId,
    from_zone: Zone,
    caster: PlayerId,
    casting_method: &CastingMethod,
    base_mana_cost_waived: bool,
    alternative_cost: Option<&crate::cost::TotalCost>,
    alternative_cost_label: Option<&str>,
    miracle_price: Option<&crate::events::other::DrawnMiraclePrice>,
    mana_cost_reduction: Option<&crate::mana::ManaCost>,
    additional_mana_cost: Option<&crate::mana::ManaCost>,
    mana_spend_mode: ironsmith_core::value_model::ManaSpendMode,
    land_mana_abilities_only: bool,
    tagged_objects: std::collections::HashMap<crate::tag::TagKey, Vec<ObjectSnapshot>>,
    provenance: ProvNodeId,
    decision_maker: &mut impl DecisionMaker,
    spell_requirement: Option<(&crate::target::ObjectFilter, &crate::filter::FilterContext)>,
    face_already_selected: bool,
) -> Result<Option<EffectDrivenCastOutputs>, GameLoopError> {
    // CR 601.2a: a later instruction may rediscover a previously cast card
    // by stable identity (e.g. two legal targets for the same split card).
    // It cannot announce the very same spell again. A fresh card copy, or
    // an ability whose source is that card, does not occupy its spell slot.
    if game.stack.iter().any(|entry| !entry.is_ability && entry.object_id == spell_id) {
        return Ok(None);
    }
    if alternative_cost_label.is_some_and(|label|label.is_empty())
        || (alternative_cost_label.is_some() && alternative_cost.is_none())
        || (alternative_cost_label.is_some() && miracle_price.is_some()) {
        return Err(GameLoopError::InvalidState("named effect casting price requires one complete unambiguous price".into()));
    }
    // The referenced card may have more than one castable face. Choose its
    // spell before deriving a source-relative price; neither a front-face MV
    // nor the off-stack combined split value is an announced spell price.
    // CR 709.3 / 715.3 / 712.12: an effect that lets a player cast a card
    // lets them cast any face it can be cast as (a split half, an
    // Adventure, a modal DFC's back face). A spell requirement (CR 601.3e)
    // narrows the choice to the faces that qualify.
    let mut required_prototype = None;
    let selected_face = if face_already_selected {
        None
    } else {
        let spell = game
            .object(spell_id)
            .ok_or_else(|| GameLoopError::InvalidState("effect-cast card disappeared".into()))?;
        let mut other = crate::decision::spell_view_for_split_other_half_cast(game, spell)
            .filter(|view| !view.is_land());
        let mut front_allowed = !spell.is_land();
        // Fuse is a choice of spell, not another alternative price. Check
        // the combined characteristics against any spell restriction.
        let mut fused = if from_zone == Zone::Hand && spell.cast_zone_holder() == caster
            && matches!(casting_method.without_exact_permission(), CastingMethod::Normal
                | CastingMethod::PlayFrom { zone: Zone::Hand, use_alternative: None, .. })
        {
            crate::decision::spell_view_for_fused_split_cast(game, spell)
        } else {
            None
        };
        if let Some((requirement, filter_ctx)) = spell_requirement {
            let face_matches = |face: &crate::object::Object| {
                crate::decision::proposed_spell_matches_requirement(
                    game, caster, face, requirement, filter_ctx,
                ).unwrap_or_else(|error| { game.record_token_resource_failure(&error); false })
            };
            front_allowed &= face_matches(spell.projected_front_half().as_ref().unwrap_or(spell));
            // Prototype is a characteristic choice even when a resolving
            // effect waives the mana cost. If only that form qualifies, make
            // that choice before validating the proposed stack object.
            if !front_allowed && base_mana_cost_waived
                && let Some((cost, pt)) = spell_prototype_characteristics(spell)
            {
                let mut prototype = spell.clone();
                if prototype.apply_prototype_cast_overlay(cost.clone(), pt) && face_matches(&prototype) {
                    required_prototype = Some((cost, pt));
                    front_allowed = true;
                }
            }
            other = other.filter(|view| face_matches(view));
            fused = fused.filter(|view| face_matches(view));
        }
        let method = match casting_method.without_exact_permission() {
            CastingMethod::Normal => Some(CastingMethod::SplitOtherHalf),
            CastingMethod::PlayFrom {
                source,
                zone,
                use_alternative: None,
            } => Some(CastingMethod::SplitOtherHalfPlayFrom {
                source: *source,
                zone: *zone,
                use_alternative: None,
            }),
            // Suspend's last-counter cast (CR 702.62a) is free and lets the
            // owner cast either face: an Adventure or split half is cast
            // without paying its mana cost through the same permission
            // (CR 715.3, 709.3). The front face keeps the suspend method.
            CastingMethod::PlayFrom {
                source,
                zone,
                use_alternative: Some(index),
            } if base_mana_cost_waived
                && spell
                    .alternative_casts
                    .get(*index)
                    .is_some_and(|method| method.suspend_spec().is_some()) =>
            {
                Some(CastingMethod::SplitOtherHalfPlayFrom {
                    source: *source,
                    zone: *zone,
                    use_alternative: None,
                })
            }
            _ => None,
        };
        if method.is_none() {
            // A specific alternative or a previously selected back face has
            // its own proposal, validated against the requirement below.
            None
        } else {
            let mut choices = Vec::new();
            if front_allowed {
                choices.push((spell.name.to_string(), None));
            }
            if let Some((other, method)) = other.zip(method) {
                choices.push((other.name.to_string(), Some(method)));
            }
            if let Some(fused) = fused {
                choices.push((format!("{} (fused)", fused.name), Some(CastingMethod::Fuse)));
            }
            match choices.len() {
                0 => return Ok(None),
                1 => choices.pop().unwrap().1,
                _ => {
                    let options = choices.iter().enumerate().map(|(i, (label, _))|
                        crate::decisions::context::SelectableOption::new(i, label.clone())
                    ).collect();
                    let context = crate::decisions::context::SelectOptionsContext::new(
                        caster, Some(spell_id), "Choose which spell to cast", options, 1, 1,
                    );
                    let chosen = decision_maker.decide_options(game, &context);
                    if decision_maker.awaiting_choice() {
                        return Ok(None);
                    }
                    match chosen.as_slice() {
                        [i] if *i < choices.len() => choices.swap_remove(*i).1,
                        _ => return Err(GameLoopError::InvalidState(
                            "Expected one castable spell".into(),
                        )),
                    }
                }
            }
        }
    };
    let casting_method = selected_face.as_ref().unwrap_or(casting_method);
    // A resolving instruction grants the origin/timing, not necessarily a
    // replacement price. Offer independent prices only when it leaves the
    // ordinary mana cost payable; an already-waived/alternative cost cannot
    // be combined with a second alternative (CR 118.9a).
    let selected_price_method =
        if !base_mana_cost_waived && alternative_cost.is_none() && miracle_price.is_none() {
            let spell = game.object(spell_id).ok_or_else(|| {
                GameLoopError::InvalidState("Effect-authorized spell disappeared".into())
            })?;
            let mut prices = crate::alternative_cast::price_routes::effect_candidates(
                game,
                caster,
                spell,
                casting_method,
            )?;
            // CR 118.9. A normal cast from hand may also use an alternative
            // printed on the card. The resolving effect supplies timing.
            if matches!(casting_method, CastingMethod::Normal) && spell.zone == Zone::Hand {
                let view = crate::derived_view::DerivedGameView::new(game);
                for (index, method) in spell.alternative_casts.iter().enumerate() {
                    if method.cast_from_zone() == Zone::Hand
                        && crate::decision::can_cast_with_alternative_with_view_any_time(
                            game, caster, spell, method, &view,
                        )
                    {
                        prices.push(CastingMethod::Alternative(index));
                    }
                }
            }
            if prices.is_empty() {
                None
            } else {
                let mut methods = vec![casting_method.clone()];
                methods.extend(prices);
                let options = methods
                    .iter()
                    .enumerate()
                    .map(|(index, method)| {
                        let description = match method {
                            CastingMethod::AlternativePrice {
                                price, prototype, ..
                            } => format!(
                                "Use {} alternative price{}",
                                game.object(price.source)
                                    .map(|object| object.name.to_string())
                                    .unwrap_or_else(|| "selected source".into()),
                                if prototype.is_some() {
                                    " (prototyped)"
                                } else {
                                    ""
                                }
                            ),
                            CastingMethod::Alternative(index) => {
                                let (name, cost) = format_alternative_method(&spell.alternative_casts[*index], spell);
                                format!("Use alternative cost {name} {cost}")
                            }
                            _ => "Pay the ordinary mana cost".into(),
                        };
                        crate::decisions::context::SelectableOption::new(index, description)
                    })
                    .collect();
                let context = crate::decisions::context::SelectOptionsContext::new(
                    caster,
                    Some(spell_id),
                    "Choose a casting price",
                    options,
                    1,
                    1,
                );
                let choice = decision_maker.decide_options(game, &context);
                if decision_maker.awaiting_choice() {
                    return Ok(None);
                }
                let [index] = choice.as_slice() else {
                    return Err(GameLoopError::InvalidState(
                        "Expected one casting price".into(),
                    ));
                };
                Some(
                    methods.get(*index).cloned().ok_or_else(|| {
                        GameLoopError::InvalidState("Unknown casting price".into())
                    })?,
                )
            }
        } else {
            None
        };
    let casting_method = selected_price_method.as_ref().unwrap_or(casting_method);
    let (miracle_cost, miracle_reduction) = match miracle_price {
        Some(crate::events::other::DrawnMiraclePrice::Fixed(cost)) => (Some(cost.clone()), 0),
        Some(crate::events::other::DrawnMiraclePrice::Descriptive(_)) => (None, 0),
        Some(crate::events::other::DrawnMiraclePrice::ReducedManaCost {
            mana_cost,
            other_face_mana_cost,
            generic_reduction,
        }) => {
            let selected = if matches!(
                casting_method.origin_method(),
                CastingMethod::SplitOtherHalf | CastingMethod::SplitOtherHalfPlayFrom { .. }
            ) {
                other_face_mana_cost
            } else {
                mana_cost
            };
            let Some(cost) = selected else {
                return Ok(None);
            };
            (Some(cost.clone()), *generic_reduction)
        }
        None => (None, 0),
    };
    let mut selected_cost = miracle_cost
        .map(crate::cost::TotalCost::mana)
        .or_else(|| match miracle_price {
            Some(crate::events::other::DrawnMiraclePrice::Descriptive(total)) => Some(total.clone()),
            _ => alternative_cost.cloned(),
        });
    while let Some(branches) = selected_cost.as_ref().and_then(|cost| cost.as_one_of()) {
        if branches.is_empty() {
            return Err(GameLoopError::InvalidState(
                "empty effect casting price".into(),
            ));
        }
        let options = branches
            .iter()
            .enumerate()
            .map(|(index, branch)| {
                crate::decisions::context::SelectableOption::new(index, branch.display())
            })
            .collect();
        let context = crate::decisions::context::SelectOptionsContext::new(
            caster,
            Some(spell_id),
            "Choose the alternative casting cost",
            options,
            1,
            1,
        );
        let choice = decision_maker.decide_options(game, &context);
        if decision_maker.awaiting_choice() {
            return Ok(None);
        }
        let [index] = choice.as_slice() else {
            return Err(GameLoopError::InvalidState(
                "Expected one alternative cost".into(),
            ));
        };
        selected_cost = Some(
            branches
                .get(*index)
                .cloned()
                .ok_or_else(|| GameLoopError::InvalidState("Unknown alternative cost".into()))?,
        );
    }
    // Dynamic mana requires its own prospective-cost announcement. Refuse an
    // unsupported model rather than silently omit that payment component.
    if selected_cost.as_ref().is_some_and(|cost| {
        cost.costs()
            .iter()
            .any(|component| component.dynamic_mana_cost_ref().is_some())
    }) {
        return Err(GameLoopError::InvalidState(
            "unannounced dynamic effect casting price".into(),
        ));
    }

    let mut state = PriorityLoopState::new(game.players_in_game());
    let mut trigger_queue = TriggerQueue::new();
    state.save_checkpoint(game);

    let stack_id = match super::priority_mana::propose_spell_cast_from_effect_with_dm(
        game,
        spell_id,
        from_zone,
        caster,
        casting_method,
        decision_maker,
    ) {
        Ok(Some(stack_id)) => stack_id,
        Ok(None)=>{state.rollback_action(game);return Ok(None);},
        Err(error) => {
            state.rollback_action(game);
            return Err(error);
        }
    };
    if selected_face.is_none()
        && let Some((cost, pt)) = required_prototype
        && let Some(spell) = game.object_mut(stack_id)
    {
        spell.apply_prototype_cast_overlay(cost, pt);
        spell.optional_costs_paid.mark_label_paid(PROTOTYPE_CHOICE_LABEL);
        game.refresh_continuous_state().map_err(crate::effects::ExecutionError::ContinuousDiscovery)?;
    }
    // CR 601.3e: an instruction permitting only a spell with certain
    // qualities considers the proposed spell as it exists on the stack (the
    // face being cast). A spell without them can't be cast this way; the
    // proposal is reversed (CR 601.2).
    if let Some((requirement, filter_ctx)) = spell_requirement
        && !game
            .object(stack_id)
            .is_some_and(|spell| crate::decision::spell_matches_requirement_with_defined_x(game, caster, spell, requirement, filter_ctx)
                .map(|defined| defined.unwrap_or_else(|| requirement.matches(spell, filter_ctx, game)))
                .unwrap_or_else(|error| { game.record_token_resource_failure(&error); false }))
    {
        state.rollback_action(game);
        return Ok(None);
    }
    let effects = game
        .object(stack_id)
        .map(|object| object.spell_effect_owned().unwrap_or_default())
        .unwrap_or_default();
    let optional_costs_paid = game
        .object(stack_id)
        .map(|object| object.optional_costs_paid.clone())
        .unwrap_or_default();
    // CR 601.2c: a spell whose required targets can't all be chosen can't be
    // cast; the proposal is reversed (CR 601.2). Modal spells check their
    // chosen modes in the modes step.
    if extract_modal_spec_from_spell(game, stack_id, caster).is_none()
        && !spell_program_has_legal_targets_with_modes(game, &effects, caster, Some(stack_id), None)
    {
        state.rollback_action(game);
        return Ok(None);
    }
    let requirements = extract_target_requirements_from_program_with_modes(
        game,
        &effects,
        caster,
        Some(stack_id),
        None,
    );
    state.cast_output_receiver = Some(NativeCastOutputReceiver::new(stack_id, caster, provenance));
    let mut pending = PendingCast::new(
        stack_id,
        from_zone,
        caster,
        provenance,
        CastStage::ChoosingModes,
        None,
        requirements,
        casting_method.clone(),
        optional_costs_paid,
        None,
        stack_id,
    );
    pending.base_mana_cost_waived = base_mana_cost_waived || selected_cost.is_some();
    pending.effect_selected_price = match alternative_cost_label {
        Some(label) => {
            let cost=selected_cost.as_ref().ok_or_else(||GameLoopError::InvalidState(
                "named effect casting price lacks its complete selected cost".into()))?;
            if label.is_empty(){return Err(GameLoopError::InvalidState("named effect casting price has an empty identity".into()));}
            Some(crate::alternative_cast::AlternativeCastingMethod::Composed {
                name:label.to_owned().into(),total_cost:cost.clone(),condition:None,
                prototype_power_toughness:None,uses_land_play:false,
                // The instruction supplies a price, not a persistent permission.
                instructions:ironsmith_core::ZoneCastInstructions::default(),
            })
        },
        None=>None,
    };
    pending.effect_alternative_cost = selected_cost;
    pending.effect_alternative_base_generic_reduction = miracle_reduction;
    pending.effect_miracle_cast = miracle_price.is_some();
    pending.effect_descriptive_first_draw = matches!(miracle_price, Some(crate::events::other::DrawnMiraclePrice::Descriptive(_)));
    pending.effect_mana_cost_reduction = mana_cost_reduction.cloned();
    pending.effect_additional_mana_cost = additional_mana_cost.cloned();
    pending.effect_mana_spend_mode = mana_spend_mode;
    pending.effect_land_mana_abilities_only = land_mana_abilities_only;
    pending.tagged_objects = tagged_objects;
    pending.effect_driven = true;
    pending.effect_spell_requirement = spell_requirement.map(|(filter, context)| (filter.clone(), context.clone()));

    let mut progress = match check_modes_or_continue(
        game,
        &mut trigger_queue,
        &mut state,
        pending,
        decision_maker,
    ) {
        Ok(progress) => progress,
        Err(error) => {
            state.rollback_action(game);
            if matches!(error, GameLoopError::ActionCancelled(_)) {
                return Ok(None);
            }
            return Err(error);
        }
    };

    loop {
        check_turn_deadline()?;
        match progress {
            GameProgress::NeedsDecisionCtx(context) => {
                let next = apply_decision_context_with_dm(
                    game,
                    &mut trigger_queue,
                    &mut state,
                    &context,
                    decision_maker,
                );
                if decision_maker.awaiting_choice() {
                    state.rollback_action(game);
                    return Ok(None);
                }
                progress = match next {
                    Ok(progress) => progress,
                    Err(error) => {
                        state.rollback_action(game);
                        if matches!(error, GameLoopError::ActionCancelled(_)) {
                            return Ok(None);
                        }
                        return Err(error);
                    }
                };
            }
            GameProgress::Suspended(_) => {
                state.rollback_action(game);
                return Ok(None);
            }
            GameProgress::Continue if state.pending_cast.is_none() => {
                if game
                    .stack
                    .iter()
                    .any(|entry| entry.object_id == stack_id && !entry.is_ability)
                {
                    // Triggers created while casting wait until the resolving
                    // parent finishes. Preserve the already-matched entries for
                    // that outer resolution boundary instead of discarding this
                    // transaction-local queue.
                    let outputs = state
                        .cast_output_receiver
                        .as_mut()
                        .ok_or_else(|| {
                            GameLoopError::InvalidState(
                                "effect-driven cast lost its output receiver".into(),
                            )
                        })?
                        .take_outputs(stack_id, caster, provenance)?;
                    trigger_queue.defer_into_game(game);
                    return Ok(Some(EffectDrivenCastOutputs {
                        new_id: stack_id,
                        outputs,
                    }));
                }
                state.rollback_action(game);
                return Ok(None);
            }
            GameProgress::Continue => {
                state.rollback_action(game);
                return Err(GameLoopError::InvalidState(
                    "effect-driven cast stopped before completing its CR 601 transaction"
                        .to_string(),
                ));
            }
            GameProgress::StackResolved | GameProgress::GameOver(_) => {
                state.rollback_action(game);
                return Err(GameLoopError::InvalidState(
                    "effect-driven cast advanced the outer game loop during resolution".to_string(),
                ));
            }
        }
    }
}

pub(super) fn activation_stage_after_modes(pending: &PendingActivation) -> ActivationStage {
    if !pending.alternative_cost_branches.is_empty() && pending.selected_alternative_cost.is_none()
    {
        ActivationStage::ChoosingAlternativeCost
    } else if pending.activation_cost_has_x && pending.x_value.is_none() {
        ActivationStage::ChoosingX
    } else if !pending.cost_references_ready {
        ActivationStage::ChoosingCostReferences
    } else if pending.hybrid_choices.is_empty() && !pending.pending_hybrid_pips.is_empty() {
        ActivationStage::AnnouncingCost
    } else {
        activation_stage_after_announcements(pending)
    }
}

/// CR 602.2b applies 601.2b-f to activated abilities: X is announced before
/// the total cost is determined (CR 107.3a), so generic cost reductions and
/// the "less than one mana" floor see X as generic mana. Lock the announced
/// X into every plain mana component before pricing.
pub(super) fn activation_cost_with_locked_x(
    cost: &crate::cost::TotalCost,
    x_value: u32,
) -> crate::cost::TotalCost {
    crate::decision::activation_cost_with_locked_x(cost, x_value)
}

/// Preserve the captured printed branch separately from menu display prices.
pub(super) fn captured_activation_reference_branch(
    pending: &PendingActivation,
    index: usize,
) -> Result<Option<crate::cost::TotalCost>, GameLoopError> {
    let Some(base) = pending.cost_reference_base.as_ref() else {
        return Ok(None);
    };
    base.as_one_of()
        .and_then(|branches| branches.get(index))
        .cloned()
        .map(Some)
        .ok_or_else(|| {
            GameLoopError::InvalidState("captured raw activation branch is absent".into())
        })
}

/// The original producer contract survives target-specific repricing.
pub(super) fn pending_counter_declaration_cost(
    pending: &PendingActivation,
) -> Result<Option<crate::cost::TotalCost>, GameLoopError> {
    if crate::cost::counter_declaration::target_spec(pending.effects.flattened_default_effects())
        .is_none()
    {
        return Ok(None);
    }
    let base = pending.cost_reference_base.as_ref().ok_or_else(|| {
        GameLoopError::InvalidState("counter declaration lost captured cost".into())
    })?;
    let base = selected_activation_cost_branch(base, pending.selected_alternative_cost)
        .ok_or_else(|| {
            GameLoopError::InvalidState("counter declaration has no selected branch".into())
        })?;
    Ok(Some(pending.x_value.map_or_else(
        || base.clone(),
        |x| activation_cost_with_locked_x(&base, x as u32),
    )))
}

/// The selected branch of an activation cost (or the cost itself).
fn selected_activation_cost_branch(
    cost: &crate::cost::TotalCost,
    selected: Option<usize>,
) -> Option<crate::cost::TotalCost> {
    match cost.kind() {
        ironsmith_core::TotalCostKind::All(_) => Some(cost.clone()),
        ironsmith_core::TotalCostKind::OneOf(branches) => branches.get(selected?).cloned(),
    }
}

pub(super) fn announced_activation_cost(
    pending: &PendingActivation,
) -> Result<&super::priority_state::AnnouncedActivationCost, GameLoopError> {
    pending.announced_cost.as_ref().ok_or_else(|| {
        GameLoopError::ExecutionFailed(crate::effects::ExecutionError::IncompleteEvidence(
            "pending activation lost its original ability and cost facts".into(),
        ))
    })
}

pub(super) fn assign_pending_activation_cost(
    game: &GameState,
    pending: &mut PendingActivation,
    cost: &crate::cost::TotalCost,
    decision_maker: &mut impl DecisionMaker,
) -> Result<(), GameLoopError> {
    if let Some(declaration) = pending.counter_removal_declaration {
        crate::cost::counter_declaration::validate_locked(cost, declaration)
            .map_err(|error| GameLoopError::InvalidState(format!("declared payment: {error:?}")))?;
    }
    let components = cost.as_all().ok_or_else(|| {
        GameLoopError::InvalidState(
            "an alternative activation cost must be selected before locking payment".to_string(),
        )
    })?;

    pending.mana_cost_to_pay = None;
    pending.remaining_cost_steps.clear();
    pending.display_mana_pips.clear();
    pending.hybrid_choices.clear();
    pending.pending_hybrid_pips.clear();
    append_activation_cost_steps_from_components(components, &mut pending.remaining_cost_steps);

    for component in components {
        if let Some(dynamic_mana) = component.dynamic_mana_cost_ref() {
            if pending.x_value.is_none()
                && dynamic_mana.base.has_x()
                && dynamic_mana.x_value.is_none()
            {
                pending.mana_cost_to_pay = Some(dynamic_mana.base.clone());
                continue;
            }
            if !pending.cost_references_ready && dynamic_mana.mana_cost_of.is_some() {
                continue;
            }
            let mut execution_ctx =
                ExecutionContext::new(pending.source, pending.activator, &mut *decision_maker)
                    .with_provenance(pending.provenance);
            execution_ctx.x_value = pending.x_value.map(|x| x as u32);
            let resolved = crate::special_actions::resolve_dynamic_mana_cost(
                game,
                dynamic_mana,
                &mut execution_ctx,
            )
            .map_err(|err| {
                GameLoopError::InvalidState(format!(
                    "failed to resolve dynamic activation mana cost: {err:?}"
                ))
            })?;
            pending.mana_cost_to_pay = Some(game.adjust_mana_cost_for_payment_reason(
                pending.activator,
                Some(pending.source),
                &resolved,
                pending.payment_reason,
            ));
            continue;
        }
        if let crate::costs::CostProcessingMode::ManaPayment { cost } = component.processing_mode()
        {
            pending.mana_cost_to_pay = Some(cost);
        }
    }

    // An empty mana component (including explicit {0}) has no payment to
    // confirm. Keep X, waterbend and all non-mana cost steps intact.
    pending.mana_cost_to_pay = pending.mana_cost_to_pay.take()
        .filter(|cost| !cost.reduce_generic(0).is_empty());
    pending.activation_cost_has_tap = components.iter().any(|cost| cost.requires_tap());
    pending.activation_cost_has_x = pending.x_value.is_some()
        || pending
            .mana_cost_to_pay
            .as_ref()
            .is_some_and(crate::mana::ManaCost::has_x)
        || activation_cost_steps_reference_x(&pending.remaining_cost_steps);
    pending.pending_hybrid_pips = pending
        .mana_cost_to_pay
        .as_ref()
        .map(get_pips_requiring_announcement)
        .unwrap_or_default();
    Ok(())
}

/// Lock an optional generic reduction after targets and before payment.
pub(super) fn select_activation_cost_reduction(
    game: &GameState, pending: &mut PendingActivation, amount: u32,
    decision_maker: &mut impl DecisionMaker,
) -> Result<(), GameLoopError> {
    if pending.optional_reduction_max.is_none_or(|maximum| amount > maximum) {
        return Err(GameLoopError::InvalidState("optional reduction exceeds its announced capacity".into()));
    }
    let facts = &mut pending.announced_cost.as_mut().ok_or_else(|| GameLoopError::InvalidState("optional reduction lost the announced ability".into()))?.facts;
    facts.optional_generic_reduction_limit = Some(amount);
    let facts = facts.clone();
    let announced = announced_activation_cost(pending)?;
    let original = pending.cost_reference_base.as_ref().unwrap_or(&announced.ability.mana_cost);
    let base = selected_activation_cost_branch(original, pending.selected_alternative_cost).ok_or_else(|| GameLoopError::InvalidState("optional reduction has no selected cost branch".into()))?;
    let base = pending.x_value.map_or_else(|| base.clone(), |x| activation_cost_with_locked_x(&base, x as u32));
    let base = crate::cost::prospective_references::lock_activation_reference_cost(game, pending.source, pending.activator, &base, &pending.tagged_objects, &pending.announced_cost_objects, pending.x_value.map(|x| x as u32))
        .map_err(|error| GameLoopError::InvalidState(format!("optional reduction cost references: {error:?}")))?;
    let base = if let Some(declaration) = pending.counter_removal_declaration {
        crate::cost::counter_declaration::lock(game, pending.source, &base, declaration)
            .map_err(|error| GameLoopError::InvalidState(format!("optional reduction counter declaration: {error:?}")))?
    } else { base };
    let price = crate::decision::calculate_effective_activation_selected_branch_cost(game, pending.activator, pending.source, &base, &pending.chosen_targets, Some(&facts));
    let hybrid_choices = pending.hybrid_choices.clone();
    assign_pending_activation_cost(game, pending, &price, decision_maker)?;
    if !hybrid_choices.is_empty() {
        pending.hybrid_choices = hybrid_choices;
        pending.pending_hybrid_pips.clear();
    }
    pending.optional_reduction_ready = true;
    pending.stage = activation_stage_after_targets(pending);
    Ok(())
}

/// Check for modal effects on an activated ability and prompt before targets.
///
/// Per MTG rule 602.2b, activated ability modes are announced during activation.
pub(super) fn check_activation_modes_or_continue(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    state: &mut PriorityLoopState,
    pending: PendingActivation,
    decision_maker: &mut impl DecisionMaker,
) -> Result<GameProgress, GameLoopError> {
    if pending.chosen_modes.is_none()
        && let Some(modal_spec) = extract_modal_spec_from_program(
            game,
            &pending.effects,
            pending.activator,
            pending.source,
        )
    {
        let player = pending.activator;
        let source = pending.source;
        let effects = pending.effects.all_effects_owned();
        let pending_x_value = pending.x_value.and_then(|x| u32::try_from(x).ok());

        let max_modes = resolve_modal_count_value(
            &modal_spec.max_modes,
            pending_x_value,
            modal_spec.mode_descriptions.len().max(1),
        );
        let min_modes =
            resolve_modal_count_value(&modal_spec.min_modes, pending_x_value, max_modes);

        if !spell_has_legal_targets(game, &effects, player, Some(source)) {
            return Err(GameLoopError::InvalidState(
                "No legal mode/target combination available".to_string(),
            ));
        }

        // "Choose one that hasn't been chosen [this turn]" (CR 602.2b: the
        // modes are chosen now, so earlier choices are unavailable now).
        let restriction = crate::effects::composition::previously_chosen_mode_restriction(
            game,
            source,
            effects.iter(),
        );
        let mode_options: Vec<crate::decisions::specs::ModeOption> = modal_spec
            .mode_descriptions
            .iter()
            .enumerate()
            .map(|(i, desc)| {
                let legal = !crate::effects::composition::restricted_mode_was_chosen(
                    game,
                    source,
                    restriction,
                    i,
                ) && spell_has_legal_targets_with_mode_preview(
                    game,
                    &effects,
                    player,
                    Some(source),
                    &[i],
                );
                crate::decisions::specs::ModeOption::with_legality(i, desc.clone(), legal)
            })
            .collect();

        let mut pending = pending;
        pending.stage = ActivationStage::ChoosingModes;
        state.pending_activation = Some(pending);

        return Ok(GameProgress::NeedsDecisionCtx(
            crate::decisions::context::DecisionContext::Modes(
                crate::decisions::context::ModesContext {
                    player,
                    source: Some(source),
                    spell_name: game
                        .object(source)
                        .map(|o| format!("{}'s ability", o.name))
                        .unwrap_or_else(|| "ability".to_string()),
                    spec: crate::decisions::ModesSpec::new(
                        source,
                        mode_options,
                        min_modes,
                        max_modes,
                        modal_spec.allow_repeated_modes,
                        modal_spec.mode_point_costs,
                    ),
                },
            ),
        ));
    }

    let mut pending = pending;
    pending.stage = activation_stage_after_modes(&pending);
    continue_activation(game, trigger_queue, state, pending, decision_maker)
}

fn optional_mana_cost_is_affordable_with_spell_modifiers(
    game: &GameState,
    pending: &PendingCast,
    optional_cost_index: usize,
    branch: Option<usize>,
) -> Option<bool> {
    let spell = game.object(pending.spell_id)?;
    let base_cost = pending_cast_base_mana_cost(game, pending)?;

    let mut optional_costs_paid = pending.optional_costs_paid.clone();
    optional_costs_paid.pay_times(optional_cost_index, 1);
    if let Some(branch) = branch {
        optional_costs_paid.set_payment_branch_choice(optional_cost_index,optional_costs_paid.times_paid(optional_cost_index)-1,branch);
    }

    let mut hypothetical_spell = spell.clone();
    hypothetical_spell.optional_costs_paid = optional_costs_paid.clone();
    let combined_options=mana_cost_options_with_paid_prices(&base_cost,&hypothetical_spell,&optional_costs_paid,
        &pending.splice_costs,pending.chosen_modes.as_deref(),pending.x_value.unwrap_or(0));
    Some(combined_options.into_iter().any(|combined_cost| {
    let combined_cost = mana_cost_with_effect_additional_cost(
        &combined_cost,
        pending.effect_additional_mana_cost.as_ref(),
    );
    let mut effective_cost =
        crate::decision::calculate_effective_mana_cost_for_payment_with_chosen_targets_for_casting_method_from_zone(
            game,
            pending.caster,
            &hypothetical_spell,
            &combined_cost,
            &pending.chosen_targets,
            &pending.casting_method,
            pending.from_zone,
        );
    if let Some(reduction) = pending.effect_mana_cost_reduction.as_ref() {
        // CR 601.2f: reductions come before any minimum-total floor.
        effective_cost = crate::decision::apply_minimum_spell_total_mana_with_view(
            &crate::derived_view::DerivedGameView::new(game), pending.caster,
            &crate::decision::reduce_mana_cost(&effective_cost, reduction),
        );
    }

    crate::decision::can_potentially_pay(
        game,
        pending.caster,
        &effective_cost,
        pending.x_value.unwrap_or(0),
    )
        // Convoke, waterbend and other spell payment methods can cover
        // additional costs even with no mana sources. Use the same full
        // payment planner as the cast legality check for this total.
        || (pending.x_value.unwrap_or(0) == 0
            && crate::decision::spell_total_mana_option_is_payable(
                game,
                pending.caster,
                &hypothetical_spell,
                &pending.casting_method,
                &effective_cost,
            ))
    }))
}

/// A mandatory mode-count change ("choose both instead") also constrains
/// which optional costs remain legal once the modes have been announced.
pub(super) fn optional_cost_allows_chosen_modes(
    game: &GameState,
    pending: &PendingCast,
    cost: &crate::cost::OptionalCost,
) -> bool {
    let Some(modes) = pending.chosen_modes.as_deref() else { return true; };
    let Some(modal) = extract_modal_spec_from_spell(game, pending.spell_id, pending.caster)
        else { return true; };
    let Some(range) = modal.conditional_mode_range.as_ref()
        .filter(|range| cost.cost_ref().matches_query(&range.required_optional_cost))
        else { return true; };
    let max = resolve_modal_count_value(&range.max_modes, pending.x_value, modal.mode_descriptions.len());
    let min = resolve_modal_count_value(&range.min_modes, pending.x_value, max);
    mode_point_total(&modal, modes).is_some_and(|total| (min..=max).contains(&total))
}

fn optional_cost_is_affordable_for_pending(
    game: &GameState,
    pending: &PendingCast,
    optional_cost_index: usize,
) -> bool {
    optional_cost_branch_is_affordable_for_pending(game, pending, optional_cost_index, None)
}

/// Affordability of one optional cost, or of one announced branch of a
/// one-of optional cost (Waterbend's "tap an artifact or creature to help").
fn optional_cost_branch_is_affordable_for_pending(
    game: &GameState,
    pending: &PendingCast,
    optional_cost_index: usize,
    branch: Option<usize>,
) -> bool {
    let Some(optional_cost) = game
        .object(pending.spell_id)
        .and_then(|spell| spell.optional_costs.get(optional_cost_index))
    else {
        return false;
    };
    if !optional_cost_allows_chosen_modes(game, pending, optional_cost) {
        return false;
    }
    // CR 702.42b / 601.2c: entwining chooses every mode, so each mode needs a
    // legal target before entwine can be announced.
    if optional_cost.kind.chooses_all_modes()
        && let Some(modal_spec) =
            extract_modal_spec_from_spell(game, pending.spell_id, pending.caster)
    {
        let all_modes: Vec<usize> = (0..modal_spec.mode_descriptions.len()).collect();
        // Validate the selection under the cost being offered. Before that
        // hypothetical payment the modal limit is still "choose one", so a
        // check of every mode would reject entwine even with legal targets.
        let mut preview = game.clone();
        if let Some(spell) = preview.object_mut(pending.spell_id) {
            spell.optional_costs_paid = pending.optional_costs_paid.clone();
            spell.optional_costs_paid.pay_times(optional_cost_index, 1);
        }
        let all_modes_have_targets = preview
            .object(pending.spell_id)
            .and_then(|spell| spell.spell_effect.as_ref())
            .is_none_or(|program| {
                spell_program_has_legal_targets_with_modes(
                    &preview,
                    program,
                    pending.caster,
                    Some(pending.spell_id),
                    Some(&all_modes),
                )
            });
        if !all_modes_have_targets {
            return false;
        }
    }
    let payment_branch = crate::cost::optional_cost_payment_branch(
        &optional_cost.cost,
        branch.or_else(|| {
            pending
                .optional_costs_paid
                .branch_choice(optional_cost_index)
        }),
    );
    // A branch that mixes mana with other components must be able to pay both.
    if payment_branch.costs().iter().any(|cost|cost.is_mana_cost()) && payment_branch.has_non_mana_costs() {
        let non_mana = crate::cost::TotalCost::from_costs(
            payment_branch
                .costs()
                .iter()
                .filter(|component| !component.is_mana_cost())
                .cloned()
                .collect(),
        );
        if crate::cost::can_pay_cost_with_reason(
            game,
            pending.spell_id,
            pending.caster,
            &non_mana,
            crate::costs::PaymentReason::CastSpell,
        )
        .is_err()
        {
            return false;
        }
    }
    if payment_branch.costs().iter().any(|cost|cost.is_mana_cost()) {
        optional_mana_cost_is_affordable_with_spell_modifiers(
            game,
            pending,
            optional_cost_index,
            branch,
        )
        .unwrap_or_else(|| crate::cost::announced_mana_price::mana_options(payment_branch,pending.x_value.unwrap_or(0)).iter().any(|mana_cost|{
            let adjusted_cost=game.adjust_mana_cost_for_payment_reason(pending.caster,Some(pending.spell_id),mana_cost,crate::costs::PaymentReason::CastSpell);
            crate::decision::can_potentially_pay(game,pending.caster,&adjusted_cost,0)
        }))
    } else {
        crate::cost::can_pay_cost_with_reason(
            game,
            pending.spell_id,
            pending.caster,
            payment_branch,
            crate::costs::PaymentReason::CastSpell,
        )
        .is_ok()
    }
}

fn conditional_mode_range_for_pending(
    game: &GameState,
    pending: &PendingCast,
    modal_spec: &crate::effects::ModalSpec,
) -> Option<(usize, usize, usize)> {
    let range = modal_spec.conditional_mode_range.as_ref()?;
    let optional_cost_index = game
        .object(pending.spell_id)?
        .optional_costs
        .iter()
        .position(|cost| cost.cost_ref().matches_query(&range.required_optional_cost))?;
    optional_cost_is_affordable_for_pending(game, pending, optional_cost_index).then(|| {
        let max_modes = resolve_modal_count_value(
            &range.max_modes,
            pending.x_value,
            modal_spec.mode_descriptions.len(),
        );
        let min_modes = resolve_modal_count_value(&range.min_modes, pending.x_value, max_modes);
        (optional_cost_index, min_modes, max_modes)
    })
}

pub(super) fn mode_point_total(
    modal_spec: &crate::effects::ModalSpec,
    modes: &[usize],
) -> Option<usize> {
    let mut seen = std::collections::HashSet::new();
    let mut total = 0usize;
    for mode in modes {
        if *mode >= modal_spec.mode_descriptions.len()
            || (!modal_spec.allow_repeated_modes && !seen.insert(*mode))
        {
            return None;
        }
        total = total.saturating_add(
            modal_spec
                .mode_point_costs
                .get(*mode)
                .copied()
                .unwrap_or(1)
                .max(1) as usize,
        );
    }
    Some(total)
}

/// Validate a mode selection against both its ordinary range and any CR 601.4
/// range enabled by a later optional cost. Returns that required cost's index.
pub(super) fn cast_mode_selection_required_optional_cost(
    game: &GameState,
    pending: &PendingCast,
    modes: &[usize],
) -> Result<Option<usize>, GameLoopError> {
    let modal_spec = extract_modal_spec_from_spell(game, pending.spell_id, pending.caster)
        .ok_or_else(|| GameLoopError::InvalidState("spell has no modal proposal".to_string()))?;
    let total = mode_point_total(&modal_spec, modes).ok_or_else(|| {
        GameLoopError::ActionCancelled(
            "mode selection contains an invalid or duplicate mode".to_string(),
        )
    })?;
    let base_max = resolve_modal_count_value(
        &modal_spec.max_modes,
        pending.x_value,
        modal_spec.mode_descriptions.len().max(1),
    );
    let base_min = resolve_modal_count_value(&modal_spec.min_modes, pending.x_value, base_max);
    let (base_min, base_max) =
        x_defined_mode_count_range(game, pending, &modal_spec).unwrap_or((base_min, base_max));
    if (base_min..=base_max).contains(&total) {
        return Ok(None);
    }
    if let Some((optional_cost_index, conditional_min, conditional_max)) =
        conditional_mode_range_for_pending(game, pending, &modal_spec)
        && (conditional_min..=conditional_max).contains(&total)
    {
        return Ok(Some(optional_cost_index));
    }
    Err(GameLoopError::ActionCancelled(
        "mode selection has no legal joint optional-cost proposal".to_string(),
    ))
}

/// Option ids at or above this base name one payment branch of a one-of
/// optional cost rather than an optional cost itself.
const OPTIONAL_COST_BRANCH_OPTION_BASE: usize = 1 << 20;
const OPTIONAL_COST_BRANCH_OPTION_STRIDE: usize = 1 << 10;

fn encode_optional_cost_branch_option(optional_cost_index: usize, branch: usize) -> usize {
    OPTIONAL_COST_BRANCH_OPTION_BASE
        + optional_cost_index * OPTIONAL_COST_BRANCH_OPTION_STRIDE
        + branch
}

/// Split an optional-cost option id into (optional cost index, announced
/// branch of a one-of optional cost).
pub(super) fn decode_optional_cost_branch_option(option: usize) -> (usize, Option<usize>) {
    match option.checked_sub(OPTIONAL_COST_BRANCH_OPTION_BASE) {
        Some(offset) => (
            offset / OPTIONAL_COST_BRANCH_OPTION_STRIDE,
            Some(offset % OPTIONAL_COST_BRANCH_OPTION_STRIDE),
        ),
        None => (option, None),
    }
}

/// Check for optional costs and either prompt for them or continue to targeting/finalization.
///
/// This is called after modes and before the value of X is chosen.
/// Returns the next decision needed or continues the cast.
pub(super) fn check_optional_costs_or_continue(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    state: &mut PriorityLoopState,
    mut pending: PendingCast,
    decision_maker: &mut impl DecisionMaker,
) -> Result<GameProgress, GameLoopError> {
    // X and other announcement metadata can mutate the stack object before
    // re-entering this stage. Start cast-time cost discovery from one clean
    // state so its first characteristics query uses the batched game cache.
    game.refresh_continuous_state()
        .map_err(crate::effects::ExecutionError::ContinuousDiscovery)?;
    if ensure_granted_spell_keyword_optional_costs(game, &mut pending) {
        // Granted-keyword discovery mutates the stack object; optional-life
        // discovery immediately performs another derived-characteristics query.
        game.refresh_continuous_state()
            .map_err(crate::effects::ExecutionError::ContinuousDiscovery)?;
    }
    if crate::granted_optional_spell_costs::ensure_optional_costs(game, pending.spell_id) {
        if let Some(spell) = game.object(pending.spell_id) { pending.optional_costs_paid.reset_costs(&spell.optional_costs); }
        game.refresh_continuous_state().map_err(crate::effects::ExecutionError::ContinuousDiscovery)?;
    }
    if pending.optional_cost_casting_programs.is_none() {
        pending.optional_cost_casting_programs = Some(crate::granted_optional_spell_costs::casting_programs(game, pending.spell_id));
    }
    if ensure_granted_casualty_optional_costs(game, &mut pending) {
        game.refresh_continuous_state()
            .map_err(crate::effects::ExecutionError::ContinuousDiscovery)?;
    }
    if ensure_prototype_choice_optional_cost(game, &mut pending) {
        game.refresh_continuous_state()
            .map_err(crate::effects::ExecutionError::ContinuousDiscovery)?;
    }
    if ensure_optional_life_cost_reduction_costs(game, &mut pending) {
        // Keep later affordability and target queries on the clean path, while
        // avoiding a refresh when no new optional costs were appended.
        game.refresh_continuous_state()
            .map_err(crate::effects::ExecutionError::ContinuousDiscovery)?;
    }

    // Freeze global payment branches only after every independently granted
    // optional slot has been installed, so restoration never drops a grant.
    if crate::granted_spell_keywords::ensure_optional_cost_payment_alternatives(game,pending.spell_id,pending.caster) {
        if let Some(spell)=game.object(pending.spell_id){pending.optional_costs_paid.reset_costs(&spell.optional_costs);}
        game.refresh_continuous_state().map_err(crate::effects::ExecutionError::ContinuousDiscovery)?;
    }
    // Check if the spell has optional costs
    let optional_costs = if let Some(obj) = game.object(pending.spell_id) {
        obj.optional_costs.clone()
    } else {
        Vec::new().into()
    };

    // "Cast as though it had flash if you pay {N} more": when this cast is
    // being made at a time only that permission allows, its cost must be
    // announced (CR 601.2b, 601.2f); otherwise the completed proposal would
    // be cancelled (CR 601.2e).
    if !pending.effect_driven
        && let Some(flash_index) = optional_costs
            .iter()
            .position(|cost| cost.kind == ironsmith_core::OptionalCostKind::FlashTiming)
        && !pending
            .required_optional_cost_indices
            .contains(&flash_index)
        && game.object(pending.spell_id).is_some_and(|spell| {
            !crate::decision::completed_cast_proposal_is_legal(
                game,
                pending.caster,
                spell,
                &pending.casting_method,
                pending.from_zone,
                &pending.chosen_targets,
            )
        })
    {
        pending.required_optional_cost_indices.push(flash_index);
    }

    if optional_costs.is_empty() {
        // CR 601.2b announces variable values only after modes and alternative/
        // additional costs have been chosen.
        check_x_or_continue(game, trigger_queue, state, pending, decision_maker)
    } else {
        // Build the optional cost options for the decision
        let player = pending.caster;
        let source = pending.spell_id;

        // Check which costs the player can afford (using potential mana)
        let mut options: Vec<OptionalCostOption> = optional_costs
            .iter()
            .enumerate()
            .flat_map(|(index, opt_cost)| {
                // A one-of optional cost (Waterbend) announces which of its
                // payment branches the caster will pay (CR 601.2b), so each
                // branch is its own option.
                if let Some(branches) = opt_cost.cost.as_one_of()
                    && branches.len() > 1
                {
                    return branches
                        .iter()
                        .enumerate()
                        .map(|(branch_index, branch)| OptionalCostOption {
                            index: encode_optional_cost_branch_option(index, branch_index),
                            label: opt_cost.display_label(),
                            repeatable: opt_cost.repeatable,
                            affordable: optional_cost_branch_is_affordable_for_pending(
                                game,
                                &pending,
                                index,
                                Some(branch_index),
                            ),
                            cost_description: branch.display(),
                        })
                        .collect::<Vec<_>>();
                }
                let affordable = optional_cost_is_affordable_for_pending(game, &pending, index);

                // Format the cost description
                let cost_description = if let Some(mana) = opt_cost.cost.mana_cost() {
                    format!("{}", mana.mana_value())
                } else {
                    "special".to_string()
                };

                vec![OptionalCostOption {
                    index,
                    label: opt_cost.display_label(),
                    repeatable: opt_cost.repeatable,
                    affordable,
                    cost_description,
                }]
            })
            .collect();
        options.sort_by_key(|option| {
            !pending
                .required_optional_cost_indices
                .contains(&decode_optional_cost_branch_option(option.index).0)
        });

        // Set up pending cast for optional costs stage
        let mut pending = pending;
        let required_optional_cost_count = pending.required_optional_cost_indices.len();
        pending.stage = CastStage::ChoosingOptionalCosts;
        state.pending_cast = Some(pending);

        // Convert to SelectOptionsContext for optional cost selection
        let selectable_options: Vec<crate::decisions::context::SelectableOption> = options
            .iter()
            .map(|opt| {
                crate::decisions::context::SelectableOption::with_legality(
                    opt.index,
                    format!("{}: {}", opt.label, opt.cost_description),
                    opt.affordable,
                ).with_repeatability(opt.repeatable,if opt.repeatable {None}else{Some(1)})
            })
            .collect();
        let spell_name = game
            .object(source)
            .map(|o| o.name.to_string())
            .unwrap_or_else(|| "spell".to_string());
        let ctx = crate::decisions::context::SelectOptionsContext::new(
            player,
            Some(source),
            format!("Choose optional costs for {}", spell_name),
            selectable_options,
            required_optional_cost_count,
            if options.iter().any(|opt| opt.repeatable) {
                64
            } else {
                options.len()
            },
        );
        Ok(GameProgress::NeedsDecisionCtx(
            crate::decisions::context::DecisionContext::SelectOptions(ctx),
        ))
    }
}

/// Get the effective mana cost for a spell being cast.
///
/// This is called during casting to determine hybrid/Phyrexian pips.
pub(super) fn get_spell_mana_cost(
    game: &GameState,
    spell_id: ObjectId,
    caster: PlayerId,
    casting_method: &CastingMethod,
    from_zone: Zone,
) -> Option<crate::mana::ManaCost> {
    let obj = game.object(spell_id)?;
    crate::decision::spell_mana_cost_for_cast(game, caster, obj, casting_method, from_zone)
}

/// The announced resolving-effect price replaces the mana cost, before all
/// ordinary additional costs, modifiers and final floors (CR 118.9d).
fn unspent_alternative_base_reduction(pending: &PendingCast) -> u32 {
    pending.effect_alternative_cost.as_ref().map_or(0, |cost| {
        let fixed_generic = cost
            .costs()
            .iter()
            .filter_map(|cost| cost.mana_cost_ref())
            .map(|mana| mana.generic_mana_total_at_x(pending.x_value.unwrap_or(0)))
            .fold(0u32, u32::saturating_add);
        pending
            .effect_alternative_base_generic_reduction
            .saturating_sub(fixed_generic)
    })
}

fn pending_cast_base_mana_cost(
    game: &GameState,
    pending: &PendingCast,
) -> Option<crate::mana::ManaCost> {
    if let Some(cost) = &pending.effect_alternative_cost {
        let mana = cost
            .costs()
            .iter()
            .filter_map(|cost| cost.mana_cost_ref())
            .fold(crate::mana::ManaCost::new(), |sum, part| {
                crate::decision::add_mana_cost(&sum, part)
            });
        let mana = if pending.effect_alternative_base_generic_reduction == 0 {
            mana
        } else {
            match pending.x_value {
                Some(x) => crate::decision::mana_cost_with_locked_x_and_generic_reduction(
                    &mana,
                    x,
                    pending.effect_alternative_base_generic_reduction,
                ),
                None => mana.reduce_generic(pending.effect_alternative_base_generic_reduction),
            }
        };
        let mut priced_spell = game.object(pending.spell_id)?.clone();
        priced_spell.mana_cost = Some(mana.into());
        return crate::decision::spell_mana_cost_for_cast(
            game,
            pending.caster,
            &priced_spell,
            &CastingMethod::Normal,
            pending.from_zone,
        );
    }
    if pending.base_mana_cost_waived {
        return Some(crate::decision::spell_mana_cost_with_base(
            game,
            pending.caster,
            game.object(pending.spell_id)?,
            crate::mana::ManaCost::new(),
            pending.from_zone,
        ));
    }
    get_spell_mana_cost(
        game,
        pending.spell_id,
        pending.caster,
        &pending.casting_method,
        pending.from_zone,
    )
}

fn lock_effect_cast_price(
    game: &GameState,
    pending: &mut PendingCast,
) -> Result<(), GameLoopError> {
    let Some(cost) = pending.effect_alternative_cost.take() else {
        return Ok(());
    };
    let mut context =
        crate::effects::ExecutionContext::new_default(pending.spell_id, pending.caster)
            .with_tagged_objects(pending.tagged_objects.clone())
            .with_effect_outcomes(pending.effect_outcomes.clone());
    context.x_value = pending.x_value;
    context.announced_targets = Some(
        pending
            .chosen_targets
            .iter()
            .map(|target| match target {
                Target::Object(id) => crate::effects::ResolvedTarget::Object(*id),
                Target::Player(player) => crate::effects::ResolvedTarget::Player(*player),
            })
            .collect(),
    );
    pending.effect_alternative_cost = Some(cost.try_map(|cost| {
        let Some(effect) = cost.effect_ref() else {
            return Ok(cost);
        };
        let fixed = if let Some(life) = effect.downcast_ref::<crate::effects::LoseLifeEffect>() {
            Some(crate::effect::Effect::new(
                crate::effects::LoseLifeEffect::new(
                    crate::effect::Value::Fixed(crate::effects::helpers::resolve_value(
                        game,
                        &life.amount,
                        &context,
                    )?),
                    life.player.clone(),
                ),
            ))
        } else if let Some(life) = effect.downcast_ref::<crate::effects::PayLifeEffect>() {
            crate::effects::helpers::resolve_payment_amount(game, &life.amount, &context)?.map(|amount| {
                crate::effect::Effect::new(crate::effects::PayLifeEffect::new(amount, life.player.clone()))
            })
        } else if let Some(energy) = effect.downcast_ref::<crate::effects::PayEnergyEffect>() {
            Some(crate::effect::Effect::new(
                crate::effects::PayEnergyEffect::new(
                    crate::effects::helpers::resolve_value(game, &energy.amount, &context)?,
                    energy.player.clone(),
                ),
            ))
        } else {
            None
        };
        Ok::<_, crate::effects::ExecutionError>(
            fixed
                .map(crate::costs::Cost::validated_effect)
                .unwrap_or(cost),
        )
    })?);
    Ok(())
}

fn append_effect_price_cost_steps(pending: &PendingCast, out: &mut Vec<ActivationCostStep>) {
    if let Some(cost) = &pending.effect_alternative_cost {
        let components = cost
            .costs()
            .iter()
            .filter(|cost| cost.mana_cost_ref().is_none())
            .cloned()
            .collect::<Vec<_>>();
        append_activation_cost_steps_from_components(&components, out);
    }
}

/// Get pips that require announcement (hybrid/Phyrexian pips with multiple options).
///
/// Returns a list of (pip_index, alternatives) for each pip that has multiple payment options.
/// Per MTG rule 601.2b, the player must announce how they will pay these during casting.
pub(super) fn get_pips_requiring_announcement(
    cost: &crate::mana::ManaCost,
) -> Vec<(usize, Vec<crate::mana::ManaSymbol>)> {
    cost.pips()
        .iter()
        .enumerate()
        .filter(|(_, pip)| pip.len() > 1) // Multiple options = needs choice
        .map(|(i, pip)| (i, pip.clone()))
        .collect()
}

/// Continue the CR 601.2b announcement sequence after modes and costs.
///
/// The previous cast flow prompted for X before modes and skipped modal
/// selection entirely on modal X spells. Keep X behind the earlier
/// announcements and preserve the pending proposal while the choice is made.
fn cast_resource_sacrifice_filter(game: &GameState, pending: &PendingCast) -> Option<ObjectFilter> {
    let spell = game.object(pending.spell_id)?;
    if let Some(optional) = spell.optional_costs.iter().find(|cost| {
        cost.kind.sacrifice_reduces_mana_cost_and_grants_timing()
            && pending.optional_costs_paid.was_paid_label(cost.cost_ref())
    }) {
        return optional
            .cost
            .non_mana_costs()
            .find_map(|cost| cost.sacrifice_filter().cloned());
    }
    crate::decision::alternative_method_for_casting_method(
        game,
        pending.caster,
        spell,
        &pending.casting_method,
    )?
    .non_mana_costs()
    .into_iter()
    .find_map(|cost| cost.sacrifice_filter().cloned())
}

pub(super) fn cast_cost_resource_candidates(
    game: &GameState,
    pending: &PendingCast,
) -> Option<(bool, Vec<ObjectId>)> {
    let spell = game.object(pending.spell_id)?;
    if let Some(cost) = spell.optional_costs.iter().find(|cost| {
        cost.kind.sacrifice_reduces_mana_cost_and_grants_timing()
            && pending.optional_costs_paid.was_paid_label(cost.cost_ref())
    }) {
        let filter = cost
            .cost
            .non_mana_costs()
            .find_map(|cost| cost.sacrifice_filter().cloned())?;
        return Some((
            false,
            get_legal_sacrifice_targets(
                game,
                pending.caster,
                pending.spell_id,
                &filter,
                crate::costs::PaymentReason::CastSpell,
            ),
        ));
    }
    let method = crate::decision::alternative_method_for_casting_method(
        game,
        pending.caster,
        spell,
        &pending.casting_method,
    )?;
    if method.can_tap_creature_for_power_reduction() {
        return Some((
            true,
            crate::decision::get_convoke_creatures(game, pending.caster)
                .into_iter()
                .map(|(id, _)| id)
                .collect(),
        ));
    }
    if method.sacrifice_reduces_generic_by_mana_value() {
        let filter = method
            .non_mana_costs()
            .into_iter()
            .find_map(|cost| cost.sacrifice_filter().cloned())?;
        return Some((
            false,
            get_legal_sacrifice_targets(
                game,
                pending.caster,
                pending.spell_id,
                &filter,
                crate::costs::PaymentReason::CastSpell,
            ),
        ));
    }
    None
}

fn offering_resource_choices(
    game: &GameState,
    pending: &PendingCast,
) -> Option<Vec<(ObjectId, crate::mana::ManaCost)>> {
    let spell = game.object(pending.spell_id)?;
    if !spell.optional_costs.iter().any(|cost| {
        cost.kind.sacrifice_reduces_mana_cost_and_grants_timing()
            && pending.optional_costs_paid.was_paid_label(cost.cost_ref())
    }) {
        return None;
    }
    let (_, candidates) = cast_cost_resource_candidates(game, pending)?;
    Some(
        candidates
            .into_iter()
            .flat_map(|id| {
                // CR 702.48a: the sacrificed permanent's current mana cost.
                let cost = crate::filter::object_current_mana_cost(game, id).unwrap_or_default();
                cost.offering_reduction_choices()
                    .into_iter()
                    .map(move |reduction| (id, reduction))
            })
            .collect(),
    )
}

pub(super) fn apply_cost_resource_response(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    state: &mut PriorityLoopState,
    choice: usize,
    decision_maker: &mut impl DecisionMaker,
) -> Result<GameProgress, GameLoopError> {
    let mut pending = state
        .pending_cast
        .take()
        .ok_or_else(|| GameLoopError::InvalidState("missing cost proposal".into()))?;
    let (is_tap, candidates) = cast_cost_resource_candidates(game, &pending)
        .ok_or_else(|| GameLoopError::InvalidState("missing cost resource choices".into()))?;
    let offering = offering_resource_choices(game, &pending);
    let offered = offering
        .as_ref()
        .map(|choices| {
            choices
                .get(choice)
                .ok_or_else(|| GameLoopError::InvalidState("invalid offering reduction".into()))
        })
        .transpose()?;
    let selected = if let Some((source, _)) = offered {
        Some(*source)
    } else if is_tap && choice == 0 {
        None
    } else {
        Some(
            *candidates
                .get(choice.saturating_sub(usize::from(is_tap)))
                .ok_or_else(|| GameLoopError::InvalidState("invalid cost resource".into()))?,
        )
    };
    pending.cost_resource_announced = true;
    pending.cost_resource = selected;
    pending.cost_resource_is_tap = is_tap;
    pending.cost_resource_reduction = selected.map_or(0, |id| {
        if is_tap {
            game.current_power(id).unwrap_or(0).max(0) as u32
        } else {
            // CR 702.119a: the sacrificed creature's mana value.
            crate::filter::object_current_mana_value(game, id)
        }
    });
    if let Some((_, reduction)) = offered {
        pending.cost_resource_mana_reduction = Some(reduction.clone());
        pending.cost_resource_reduction = 0;
    }
    check_x_or_continue(game, trigger_queue, state, pending, decision_maker)
}

pub(super) fn check_x_or_continue(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    state: &mut PriorityLoopState,
    mut pending: PendingCast,
    decision_maker: &mut impl DecisionMaker,
) -> Result<GameProgress, GameLoopError> {
    if !pending.cost_resource_announced {
        if let Some((is_tap, candidates)) = cast_cost_resource_candidates(game, &pending) {
            let mut options = Vec::new();
            if is_tap {
                options.push(crate::decisions::context::SelectableOption::new(
                    0,
                    "Do not tap a creature",
                ));
            }
            options.extend(candidates.iter().enumerate().map(|(index, id)| {
                crate::decisions::context::SelectableOption::new(
                    index + usize::from(is_tap),
                    format!(
                        "{} {} (reduce generic by {})",
                        if is_tap { "Tap" } else { "Sacrifice" },
                        game.object(*id).unwrap().name,
                        if is_tap {
                            game.current_power(*id).unwrap_or(0).max(0) as u32
                        } else {
                            crate::filter::object_current_mana_value(game, *id)
                        }
                    ),
                )
                .with_object(*id)
            }));
            if let Some(offerings) = offering_resource_choices(game, &pending) {
                options = offerings
                    .iter()
                    .enumerate()
                    .map(|(index, (id, reduction))| {
                        crate::decisions::context::SelectableOption::new(
                            index,
                            format!(
                                "Sacrifice {} (reduce by {})",
                                game.object(*id).unwrap().name,
                                reduction.to_oracle()
                            ),
                        )
                        .with_object(*id)
                    })
                    .collect();
            }
            let context = crate::decisions::context::SelectOptionsContext::new(
                pending.caster,
                Some(pending.spell_id),
                "Choose a cost reduction resource",
                options,
                1,
                1,
            );
            pending.stage = CastStage::ChoosingCostResource;
            state.pending_cast = Some(pending);
            return Ok(GameProgress::NeedsDecisionCtx(
                crate::decisions::context::DecisionContext::SelectOptions(context),
            ));
        }
        pending.cost_resource_announced = true;
    }
    // CR 107.3b: casting without paying the mana cost forces X to 0 only when
    // X is in that mana cost. An X that appears only in an additional cost
    // ("pay X life", "sacrifice X creatures") is still chosen (CR 107.3a).
    let defined_values = cast_x_choices(game, &pending)?;
    if defined_values.is_none() && ((pending.base_mana_cost_waived
        && pending.effect_alternative_cost.as_ref().is_none_or(|cost| {
            !cost.costs().iter().any(|component| {
                component.mana_cost_ref().is_some_and(|mana| mana.has_x())
                    || cost_references_x(component)
            })
        }))
        || game.object(pending.spell_id).is_some_and(|spell| {
            selected_fixed_alternative_price(game, pending.caster, spell, &pending.casting_method)
        }))
        && game
            .object(pending.spell_id)
            .and_then(|spell| spell.mana_cost.as_ref())
            .is_some_and(|cost| cost.has_x())
    {
        // Proposal has already moved the card to the stack and may have
        // consumed a shared grant. A forced zero is not an exemption from an
        // authored minimum: reject and restore the whole pre-cast transaction
        // before targeting, paying any cost, or committing the spell.
        let allowed = crate::decision::spell_x_minimum_allows_zero(
            game,
            pending.caster,
            game.object(pending.spell_id)
                .expect("forced-X spell exists"),
        );
        match allowed {
            Ok(true) => {}
            Ok(false) => {
                state.rollback_action(game);
                return Err(GameLoopError::ActionCancelled(
                    "The selected free price forces X below this spell's minimum".into(),
                ));
            }
            Err(error) => {
                state.rollback_action(game);
                return Err(GameLoopError::ExecutionFailed(error));
            }
        }
        pending.x_value = Some(0);
        if let Some(spell) = game.object_mut(pending.spell_id) {
            spell.x_value = Some(0);
        }
        return continue_after_x_announcement(
            game,
            trigger_queue,
            state,
            pending,
            decision_maker,
        );
    }

    // CR 601.2b: an announced optional cost with {X} (Kicker {X}) is part of
    // the X the player now announces.
    let mana_cost = pending_cast_base_mana_cost(game, &pending)
        .zip(game.object(pending.spell_id))
        .map(|(base, spell)| {
            mana_cost_with_paid_optional_and_splice_costs(&base, spell, &pending.optional_costs_paid,
                &pending.splice_costs,pending.chosen_modes.as_deref())
        });
    let (mut needs_x, min_x, mut max_x) = compute_spell_cast_x_bounds(
        game,
        pending.caster,
        pending.spell_id,
        &pending.casting_method,
        mana_cost.as_ref(),
    );

    if let Some(cost) = &pending.effect_alternative_cost {
        let non_mana = cost
            .costs()
            .iter()
            .filter(|component| component.mana_cost_ref().is_none())
            .cloned()
            .collect::<Vec<_>>();
        if non_mana.iter().any(cost_references_x) {
            if let Some(bound) =
                max_x_from_non_mana_costs(game, pending.caster, pending.spell_id, &non_mana)
            {
                max_x = if needs_x { max_x.min(bound) } else { bound };
            }
            needs_x = true;
        }
    }

    if needs_x && pending.x_value.is_none() {
        pending.stage = CastStage::ChoosingX;
        if let Some(values) = defined_values {
            let values = values.into_iter().filter(|value| {
                if *value < min_x || *value > max_x { return false; }
                let Some((requirement, context)) = &pending.effect_spell_requirement else { return true; };
                let Some(spell) = game.object(pending.spell_id) else { return false; };
                let mut snapshot = crate::snapshot::ObjectSnapshot::from_object_with_calculated_characteristics(spell, game);
                snapshot.x_value = Some(*value);
                requirement.matches_snapshot(&snapshot, context, game)
            }).collect::<Vec<_>>();
            if values.is_empty() {
                state.rollback_action(game);
                return Err(GameLoopError::ActionCancelled("No payable value satisfies this spell's definition of X".into()));
            }
            let options = values.into_iter().map(|value|
                crate::decisions::context::SelectableOption::new(value as usize, value.to_string())
            ).collect();
            let context = crate::decisions::context::SelectOptionsContext::new(
                pending.caster, Some(pending.spell_id), "Choose X", options, 1, 1,
            );
            state.pending_cast = Some(pending);
            return Ok(GameProgress::NeedsDecisionCtx(crate::decisions::context::DecisionContext::SelectOptions(context)));
        }
        let player = pending.caster;
        let source = pending.spell_id;
        state.pending_cast = Some(pending);
        return Ok(GameProgress::NeedsDecisionCtx(
            crate::decisions::context::DecisionContext::Number(
                crate::decisions::context::NumberContext::x_value_with_min(
                    player, source, min_x, max_x,
                ),
            ),
        ));
    }

    continue_after_x_announcement(game, trigger_queue, state, pending, decision_maker)
}

/// After X is announced (or found not to be needed): an X announced ahead of
/// the modes resumes the mode choice; otherwise targets follow.
pub(super) fn continue_after_x_announcement(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    state: &mut PriorityLoopState,
    mut pending: PendingCast,
    decision_maker: &mut impl DecisionMaker,
) -> Result<GameProgress, GameLoopError> {
    let x=pending.x_value.unwrap_or(0);
    if let Some(spell)=game.object_mut(pending.spell_id){
        let mut costs=spell.optional_costs.to_vec();
        for optional in &mut costs{optional.cost=crate::cost::announced_mana_price::resolve(&optional.cost,x);}
        spell.optional_costs=costs.into();
    }
    for price in &mut pending.splice_costs{*price=crate::cost::announced_mana_price::resolve(price,x);}
    if pending.x_announced_before_modes && pending.chosen_modes.is_none() {
        return check_modes_or_continue(game, trigger_queue, state, pending, decision_maker);
    }
    // An optional cost can change the required targets, and their filters
    // can depend on X. Check the complete announcement, including forced X=0.
    if let Some(spell) = game.object(pending.spell_id)
        && !spell.optional_costs.is_empty()
        && let Some(program) = spell.spell_effect.as_ref()
    {
        if !spell_program_has_legal_targets_with_modes(
            game,
            program,
            pending.caster,
            Some(pending.spell_id),
            pending.chosen_modes.as_deref(),
        ) {
            state.rollback_action(game);
            return Err(GameLoopError::ActionCancelled(
                "Selected optional costs leave the spell with no legal targets".to_string(),
            ));
        }
        pending.remaining_requirements = extract_target_requirements_from_program_with_modes(
            game,
            program,
            pending.caster,
            Some(pending.spell_id),
            pending.chosen_modes.as_deref(),
        );
    }
    continue_to_targeting_or_finalize(game, trigger_queue, state, pending, decision_maker)
}

fn announce_modal_mana_costs(
    game: &GameState,
    pending: &mut PendingCast,
    decision_maker: &mut impl DecisionMaker,
) -> Result<(), GameLoopError> {
    if pending.announced_cost_replacements.is_some() {
        return Ok(());
    }
    let mut steps = collect_spell_cost_steps(
        game,
        pending.spell_id,
        pending.caster,
        &pending.casting_method,
        &pending.optional_costs_paid,
        &pending.splice_costs,
        pending.chosen_modes.as_deref(),
        0,
        pending.from_zone,
    );
    append_effect_price_cost_steps(pending, &mut steps);
    let mut replacements = Vec::new();
    let mut additional = pending
        .effect_additional_mana_cost
        .clone()
        .unwrap_or_default();
    for step in steps {
        let ActivationCostStep::Cost(cost) = step else {
            continue;
        };
        let Some(branches) = crate::costs::simple_modal_mana_cost_branches(&cost) else {
            continue;
        };
        let options = branches
            .iter()
            .enumerate()
            .map(|(index, (label, components))| {
                let mut context =
                    CostContext::new(pending.spell_id, pending.caster, &mut *decision_maker)
                        .with_reason(crate::costs::PaymentReason::CastSpell);
                context.x_value = pending.x_value;
                // Mana is priced only after all announcements and targets. Testing
                // the raw branch here would hide choices made payable by reductions.
                // The aggregate payment request remains the authoritative check.
                let legal = components.iter().all(|component| {
                    component.mana_cost_ref().is_some()
                        || component.can_potentially_pay(game, &context).is_ok()
                });
                crate::decisions::context::SelectableOption::with_legality(
                    index,
                    label.clone(),
                    legal,
                )
            })
            .collect();
        let context = crate::decisions::context::SelectOptionsContext::new(
            pending.caster,
            Some(pending.spell_id),
            "Choose an additional cost",
            options,
            1,
            1,
        );
        let selected = decision_maker.decide_options(game, &context);
        if decision_maker.awaiting_choice() {
            return Ok(());
        }
        let [index] = selected.as_slice() else {
            return Err(GameLoopError::InvalidState(
                "Expected one additional-cost alternative".into(),
            ));
        };
        if !context
            .options
            .get(*index)
            .is_some_and(|option| option.legal)
        {
            return Err(GameLoopError::ActionCancelled(
                "Additional-cost alternative is not payable".into(),
            ));
        }
        let (_, components) = branches.get(*index).ok_or_else(|| {
            GameLoopError::InvalidState("Invalid additional-cost alternative".into())
        })?;
        let mut non_mana = Vec::new();
        for component in components {
            if let Some(mana) = component.mana_cost_ref() {
                additional = mana_cost_with_effect_additional_cost(&additional, Some(mana));
            } else {
                non_mana.push(component.clone());
            }
        }
        replacements.push((cost, non_mana));
    }
    pending.effect_additional_mana_cost = (!additional.is_empty()).then_some(additional);
    pending.announced_cost_replacements = Some(replacements);
    Ok(())
}

/// Continue the casting process to targeting or mana payment.
///
/// Called when there are no optional costs or after optional costs are chosen.
/// Per MTG rule 601.2b, checks for hybrid/Phyrexian pips first.
pub(super) fn continue_to_targeting_or_finalize(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    state: &mut PriorityLoopState,
    pending: PendingCast,
    decision_maker: &mut impl DecisionMaker,
) -> Result<GameProgress, GameLoopError> {
    let mut pending = pending;
    if let Err(error) = announce_modal_mana_costs(game, &mut pending, decision_maker) {
        state.rollback_action(game);
        return Err(error);
    }
    if decision_maker.awaiting_choice() {
        // This is an effect-backed announcement, resumed by its captured root.
        // It must not be mistaken for the optional-cost ordering response.
        pending.stage = CastStage::ProcessingCosts;
        state.pending_cast = Some(pending);
        return Ok(GameProgress::Continue);
    }
    // Per MTG 601.2b: Check for hybrid/Phyrexian pips that need announcement BEFORE targets
    // Skip if we already have hybrid choices (coming back from AnnouncingCost stage)
    if pending.hybrid_choices.is_empty()
        && let Some(mana_cost) = announced_spell_mana_cost(game, &pending)
    {
        let pips_to_announce = get_pips_requiring_announcement(&mana_cost);
        if !pips_to_announce.is_empty() {
            // Need to announce hybrid/Phyrexian choices
            return check_hybrid_announcement_or_continue(
                game,
                trigger_queue,
                state,
                pending,
                pips_to_announce,
                decision_maker,
            );
        }
    }

    // No hybrid/Phyrexian pips (or already announced), continue to targets
    continue_to_targets_or_mana_payment(game, trigger_queue, state, pending, decision_maker)
}

/// Check for hybrid/Phyrexian pips and prompt for announcements.
///
/// Per MTG rule 601.2b, the player announces how they will pay hybrid/Phyrexian costs
/// before targets are chosen.
pub(super) fn check_hybrid_announcement_or_continue(
    game: &mut GameState,
    _trigger_queue: &mut TriggerQueue,
    state: &mut PriorityLoopState,
    pending: PendingCast,
    pips_to_announce: Vec<(usize, Vec<crate::mana::ManaSymbol>)>,
    _decision_maker: &mut impl DecisionMaker,
) -> Result<GameProgress, GameLoopError> {
    let mut pending = pending;
    pending.stage = CastStage::AnnouncingCost;
    pending.pending_hybrid_pips = pips_to_announce;

    // Prompt for the first pip
    prompt_for_next_hybrid_pip(game, state, pending)
}

/// Prompt the player for the next hybrid/Phyrexian pip choice.
pub(super) fn prompt_for_next_hybrid_pip(
    game: &GameState,
    state: &mut PriorityLoopState,
    pending: PendingCast,
) -> Result<GameProgress, GameLoopError> {
    // Get the next pip to announce
    if let Some((pip_idx, alternatives)) = pending.pending_hybrid_pips.first().cloned() {
        let player = pending.caster;
        let source = pending.spell_id;
        let spell_name = game
            .object(source)
            .map(|o| o.name.to_string())
            .unwrap_or_else(|| "spell".to_string());

        // Build hybrid options for each alternative
        let options: Vec<crate::decisions::context::HybridOption> = alternatives
            .iter()
            .enumerate()
            .map(|(i, sym)| crate::decisions::context::HybridOption {
                index: i,
                label: format_mana_symbol_for_choice(sym),
                symbol: *sym,
            })
            .collect();

        state.pending_cast = Some(pending);

        // Create a HybridChoice decision for this pip
        let ctx = crate::decisions::context::HybridChoiceContext::new(
            player,
            Some(source),
            spell_name,
            pip_idx + 1, // 1-based for display
            options,
        );
        Ok(GameProgress::NeedsDecisionCtx(
            crate::decisions::context::DecisionContext::HybridChoice(ctx),
        ))
    } else {
        // No more pips to announce - this shouldn't happen, but handle gracefully
        state.pending_cast = Some(pending);
        Err(GameLoopError::InvalidState(
            "No pending hybrid pips to announce".to_string(),
        ))
    }
}

/// Format a mana symbol for display in hybrid/Phyrexian choice.
pub(super) fn format_mana_symbol_for_choice(sym: &crate::mana::ManaSymbol) -> String {
    use crate::mana::ManaSymbol;
    match sym {
        ManaSymbol::White => "{W} (White mana)".to_string(),
        ManaSymbol::Blue => "{U} (Blue mana)".to_string(),
        ManaSymbol::Black => "{B} (Black mana)".to_string(),
        ManaSymbol::Red => "{R} (Red mana)".to_string(),
        ManaSymbol::Green => "{G} (Green mana)".to_string(),
        ManaSymbol::Colorless => "{C} (Colorless mana)".to_string(),
        ManaSymbol::Generic(n) => format!("{{{}}} ({} generic mana)", n, n),
        ManaSymbol::Snow => "{S} (Snow mana)".to_string(),
        ManaSymbol::Life(n) => format!("{} life (Phyrexian)", n),
        ManaSymbol::X => "{X}".to_string(),
    }
}

/// Continue to target selection or mana payment.
///
/// Called after hybrid/Phyrexian choices are made (or when none are needed).
fn target_chooser_candidates(
    game: &GameState,
    controller: PlayerId,
    source: ObjectId,
    chooser: &crate::target::PlayerFilter,
    references: Option<&std::collections::HashMap<crate::tag::TagKey, Vec<crate::snapshot::ObjectSnapshot>>>,
) -> Vec<PlayerId> {
    let mut filter_ctx = game
        .filter_context_for(controller, Some(source))
        .with_active_player(game.turn.active_player);
    if let Some(references) = references {
        filter_ctx.tagged_objects.extend(references.clone());
    }
    game.players
        .iter()
        .filter(|player| player.is_in_game())
        .filter_map(|player| {
            crate::filter::player_filter_matches_game(chooser, player.id, game, &filter_ctx)
                .then_some(player.id)
        })
        .collect()
}

/// "Choose an opponent to choose the mode": the caster picks which eligible
/// player chooses the spell's modes (CR 700.2).
fn mode_chooser_context(
    game: &GameState,
    controller: PlayerId,
    source: ObjectId,
    subject: String,
    candidates: &[PlayerId],
) -> crate::decisions::context::SelectOptionsContext {
    let options = candidates
        .iter()
        .enumerate()
        .map(|(index, player)| {
            crate::decisions::context::SelectableOption::new(
                index,
                game.player(*player)
                    .map(|candidate| candidate.name.to_string())
                    .unwrap_or_else(|| format!("Player {}", player.0)),
            )
        })
        .collect();
    crate::decisions::context::SelectOptionsContext::new(
        controller,
        Some(source),
        format!("Choose a player to choose the mode for {subject}"),
        options,
        1,
        1,
    )
}

/// Apply the caster's choice of which player chooses the spell's modes, then
/// ask that player for the modes.
pub(super) fn apply_mode_chooser_response(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    state: &mut PriorityLoopState,
    choice: usize,
    decision_maker: &mut impl DecisionMaker,
) -> Result<GameProgress, GameLoopError> {
    let mut pending = state.pending_cast.take().ok_or_else(|| {
        GameLoopError::InvalidState("No pending cast for a mode chooser".to_string())
    })?;
    let Some(chooser) = pending.pending_mode_chooser_candidates.get(choice).copied() else {
        state.pending_cast = Some(pending);
        return Err(GameLoopError::InvalidState(
            "Invalid mode chooser".to_string(),
        ));
    };
    pending.pending_mode_chooser_candidates.clear();
    pending.mode_chooser = Some(chooser);
    pending.stage = CastStage::ChoosingModes;
    check_modes_or_continue(game, trigger_queue, state, pending, decision_maker)
}

pub(super) fn target_chooser_context(
    game: &GameState,
    controller: PlayerId,
    source: ObjectId,
    subject: String,
    candidates: &[PlayerId],
) -> crate::decisions::context::SelectOptionsContext {
    let options = candidates
        .iter()
        .enumerate()
        .map(|(index, player)| {
            crate::decisions::context::SelectableOption::new(
                index,
                game.player(*player)
                    .map(|candidate| candidate.name.to_string())
                    .unwrap_or_else(|| format!("Player {}", player.0)),
            )
        })
        .collect();
    let mut context = crate::decisions::context::SelectOptionsContext::new(
        controller,
        Some(source),
        format!("Choose a player to choose a target for {subject}"),
        options,
        1,
        1,
    );
    context.player_choices = candidates.to_vec();
    context
}

fn resolved_next_target_chooser(
    game: &GameState,
    controller: PlayerId,
    source: ObjectId,
    requirement: &TargetRequirement,
    references: Option<&std::collections::HashMap<crate::tag::TagKey, Vec<crate::snapshot::ObjectSnapshot>>>,
) -> Result<Result<PlayerId, Vec<PlayerId>>, GameLoopError> {
    let Some(filter) = requirement.chooser.as_ref() else {
        return Ok(Ok(controller));
    };
    let candidates = target_chooser_candidates(game, controller, source, filter, references);
    match candidates.as_slice() {
        [chooser] => Ok(Ok(*chooser)),
        [] => Err(GameLoopError::InvalidState(
            "No eligible player can make the delegated target choice".to_string(),
        )),
        _ => Ok(Err(candidates)),
    }
}

/// Flagbearer: while an opponent of a Flagbearer-lock controller chooses
/// targets for a spell or ability they control, they must choose at least one
/// Flagbearer on the battlefield if able. The first requirement that can take
/// a Flagbearer takes one.
fn enforce_flagbearer_targeting(
    game: &GameState,
    player: PlayerId,
    chooser: PlayerId,
    requirements: &mut [TargetRequirement],
) {
    if chooser != player {
        return;
    }
    let mut required_types = Vec::new();
    for &source in &game.battlefield {
        let Some(object) = game.object(source) else { continue };
        let controller = game.controller_of(object);
        if !game.are_opponents(controller, player) || !game.player_is_within_source_range(controller, player, Some(source))
            || !game.object_has_static_ability_id(source, crate::static_abilities::StaticAbilityId::OpponentsMustTargetFlagbearers) { continue; }
        let Some(chars) = game.calculated_characteristics(source) else { continue };
        for ability in chars.static_abilities.iter().filter(|a| a.id() == crate::static_abilities::StaticAbilityId::OpponentsMustTargetFlagbearers) {
            let subtype = match ability.canonical_model().map(|m| m.payload) {
                Some(ironsmith_core::StaticAbilityPayload::OpponentsMustTargetSubtype(subtype)) => subtype,
                _ => crate::types::Subtype::Flagbearer,
            };
            if !required_types.contains(&subtype) { required_types.push(subtype); }
        }
    }
    if required_types.is_empty() { return; }
    let is_flagbearer = |target: &Target| match target {
        Target::Object(id) if game.battlefield.contains(id) => {
            let subtypes = game.calculated_subtypes(*id);
            required_types.iter().any(|ty| subtypes.contains(ty))
        }
        _ => false,
    };
    if let Some(requirement) = requirements
        .iter_mut()
        .find(|requirement| requirement.legal_targets.iter().any(is_flagbearer))
    {
        requirement.legal_targets.retain(is_flagbearer);
        requirement
            .legal_target_sets
            .retain(|targets| targets.iter().any(is_flagbearer));
        requirement.min_targets = requirement.min_targets.max(1);
    }
}

fn specialize_target_requirement_for_chooser(
    game: &GameState,
    controller: PlayerId,
    source: ObjectId,
    chooser: PlayerId,
    requirement: &mut TargetRequirement,
    references: Option<&crate::cost::prospective_references::CostReferenceBindings>,
    declaration: Option<crate::cost::CounterRemovalDeclaration>,
) {
    // A projected domain already accounts for the referenced slot. A
    // standalone filter cannot evaluate a relation to an unbound first slot.
    if requirement.chooser.is_none()
        && (requirement.shared_player_group.as_ref().is_some_and(|g| g.pair_constraint.is_some())
            || !requirement.legal_target_sets.is_empty()
            || requirement.distinct_player_group.is_some())
    {
        return;
    }
    let specialized =
        super::targeting::specialize_iterated_player_choose_spec(&requirement.spec, chooser);
    // The original domain already incorporates restrictive clauses outside
    // the spec (e.g. a spell's ordinal this turn). Recomputing the plain
    // filter for an unchanged, nondelegated slot loses those restrictions.
    if requirement.chooser.is_none() && specialized == requirement.spec {
        return;
    }
    requirement.spec = specialized;
    // A player relation to an earlier target is enforced by the shared-player
    // group, not by the candidate filter.
    let candidate_spec = if requirement.shared_player_group.is_some() {
        super::targeting::relax_target_player_relation(&requirement.spec)
    } else {
        requirement.spec.clone()
    };
    requirement.legal_targets = super::targeting::compute_legal_targets_with_counter_declaration(
        game,
        &candidate_spec,
        controller,
        Some(source),
        references,
        declaration,
    );
    if requirement.source_attachment {
        requirement.legal_targets.retain(|target| {
            let target = match target {
                Target::Object(id) => crate::object::AttachmentTarget::Object(*id),
                Target::Player(id) => crate::object::AttachmentTarget::Player(*id),
            };
            crate::effects::permanents::aura_enchant_restrictions_allow_target(game, source, target)
        });
    }
    if let Some(group) = requirement.shared_player_group.as_mut() {
        group
            .target_players
            .retain(|(target, _)| requirement.legal_targets.contains(target));
    }
    requirement.legal_target_sets = crate::targeting::legal_target_sets_for_spec(
        game,
        &requirement.spec,
        &requirement.legal_targets,
    );
    requirement.aggregate_constraint = crate::targeting::resolved_target_aggregate_constraint(
        game,
        &requirement.spec,
        controller,
        Some(source),
        &requirement.legal_targets,
    );
    crate::targeting::retain_targets_admissible_under_aggregate(
        &mut requirement.legal_targets,
        requirement.aggregate_constraint.as_ref(),
    );
}

impl PriorityLoopState {
    /// A player leaving during announcement does not end the cast. Rebuild
    /// the current prompt without touching the targets already announced.
    pub fn resume_cast_targets_after_departure(
        &mut self,
        game: &mut GameState,
        trigger_queue: &mut TriggerQueue,
        departed: PlayerId,
        decision_maker: &mut impl DecisionMaker,
    ) -> Result<Option<GameProgress>, GameLoopError> {
        if !self.pending_cast.as_ref().is_some_and(|cast| {
            cast.caster != departed
                && matches!(cast.stage, CastStage::ChoosingTargets | CastStage::ChoosingTargetChooser)
        }) {
            return Ok(None);
        }
        let mut pending = self.pending_cast.take().expect("checked above");
        if pending.active_target_chooser == Some(departed) {
            if let Some(original) = pending.delegated_target_requirements.take() {
                pending.remaining_requirements = original;
            }
            pending.active_target_chooser = None;
            pending.active_target_requirement_count = 0;
        }
        pending.pending_target_chooser_candidates.clear();
        pending.stage = CastStage::ChoosingTargets;
        continue_to_targets_or_mana_payment(game, trigger_queue, self, pending, decision_maker)
            .map(Some)
    }
}

pub(super) fn continue_to_targets_or_mana_payment(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    state: &mut PriorityLoopState,
    pending: PendingCast,
    decision_maker: &mut impl DecisionMaker,
) -> Result<GameProgress, GameLoopError> {
    let pending = pending;
    if !pending.cost_references.ready {
        return super::spell_cost_references::continue_announcement(game, trigger_queue, state, pending, decision_maker);
    }
    if let Some(types) = pending_spell_creature_type_options(game, &pending) {
        if types.is_empty() {
            state.rollback_action(game);
            return Err(GameLoopError::ActionCancelled(
                "No creature type permits the required targets".into(),
            ));
        }
        let options = game.subtypes_in_family(crate::types::SubtypeFamily::Creature)
            .iter()
            .enumerate()
            .filter(|(_, subtype)| types.contains(subtype))
            .map(|(index, subtype)| {
                crate::decisions::context::SelectableOption::new(index, subtype.to_string())
            })
            .collect();
        let context = crate::decisions::context::SelectOptionsContext::new(
            pending.caster,
            Some(pending.spell_id),
            "Choose a creature type",
            options,
            1,
            1,
        );
        let mut pending = pending;
        pending.stage = CastStage::ChoosingCreatureType;
        state.pending_cast = Some(pending);
        return Ok(GameProgress::NeedsDecisionCtx(
            crate::decisions::context::DecisionContext::SelectOptions(context),
        ));
    }

    // Announce even without a proven funding path. The payment prompt validates
    // the chosen pips against actual resources before committing the action.

    if pending.remaining_requirements.is_empty() {
        // No targets needed, go to mana payment
        continue_to_mana_payment(
            game,
            trigger_queue,
            state,
            pending,
            Vec::new(),
            decision_maker,
        )
    } else {
        // Need to select targets
        let mut pending = pending;
        let requirement = pending.remaining_requirements[0].clone();
        let player = pending.caster;
        let source = pending.spell_id;
        let context = game
            .object(source)
            .map(|o| o.name.to_string())
            .unwrap_or_else(|| "spell".to_string());

        let chooser = match resolved_next_target_chooser(game, player, source, &requirement, Some(&pending.tagged_objects))? {
            Ok(chooser) => chooser,
            Err(candidates) => {
                pending.stage = CastStage::ChoosingTargetChooser;
                pending.pending_target_chooser_candidates = candidates.clone();
                let ctx = target_chooser_context(game, player, source, context, &candidates);
                state.pending_cast = Some(pending);
                return Ok(GameProgress::NeedsDecisionCtx(
                    crate::decisions::context::DecisionContext::SelectOptions(ctx),
                ));
            }
        };
        let requirement_count = pending
            .remaining_requirements
            .iter()
            .take_while(|candidate| {
                matches!(
                    resolved_next_target_chooser(game, player, source, candidate, Some(&pending.tagged_objects)),
                    Ok(Ok(candidate_chooser)) if candidate_chooser == chooser
                )
            })
            .count();
        for requirement in pending
            .remaining_requirements
            .iter_mut()
            .take(requirement_count)
        {
            specialize_target_requirement_for_chooser(
                game,
                player,
                source,
                chooser,
                requirement,
                Some(&pending.tagged_objects),
                None,
            );
        }
        for requirement in &mut pending.remaining_requirements[..requirement_count] {
            super::targeting::cap_announced_division(game, source, player, pending.x_value, requirement);
        }
        let budget = *pending.additional_target_budgets.entry(chooser)
            .or_insert_with(||additional_spell_target_budget(game,chooser,source,player));
        if budget>0 {pending.target_count_choice_choosers.insert(chooser);}
        pending.active_target_chooser=Some(chooser);
        if pending.target_count_choice_choosers.contains(&chooser) {
            for index in 0..requirement_count {
                let key=pending.chosen_target_assignments.len()+index;
                let requirement=&mut pending.remaining_requirements[index];
                if let Some(count)=pending.announced_target_counts.get(&key).copied() {
                    requirement.min_targets=count;requirement.max_targets=Some(count);requirement.additional_target_budget=0;
                    if !requirement.legal_target_sets.is_empty() {
                        requirement.legal_target_sets=crate::targeting::legal_target_sets_for_spec(game,&target_count_probe(&requirement.spec,count),&requirement.legal_targets);
                    }
                    continue;
                }
                let original_max=requirement.max_targets;
                if requirement.supports_additional_targets {expand_target_requirement(game,requirement,budget);}
                let mut maximum=requirement.max_targets.unwrap_or(requirement.legal_targets.len()).min(requirement.legal_targets.len());
                if !requirement.legal_target_sets.is_empty() {
                    maximum=maximum.min(requirement.legal_target_sets.iter().map(Vec::len).max().unwrap_or(0));
                }
                while maximum>requirement.min_targets && requirement.aggregate_constraint.as_ref().is_some_and(|constraint|!constraint.supports_minimum(maximum)) {maximum-=1;}
                if requirement.distribution_min_per_target>0 {
                    let total=match requirement.distribution_value.as_ref().map(|value|value.unhinted()) {
                        Some(crate::effect::Value::Fixed(value))=>Some((*value).max(0) as usize),
                        Some(crate::effect::Value::X)=>pending.x_value.map(|value|value as usize),
                        _=>None,
                    };
                    if let Some(total)=total {maximum=maximum.min(total/requirement.distribution_min_per_target as usize);}
                }
                if requirement.min_targets>maximum {
                    state.rollback_action(game);
                    return Err(GameLoopError::ActionCancelled("Not enough legal targets for the announced target count".into()));
                }
                if requirement.min_targets==maximum {
                    pending.announced_target_counts.insert(key,maximum);
                    requirement.max_targets=Some(maximum);requirement.additional_target_budget=0;
                    continue;
                }
                let mut count_context=crate::decisions::context::NumberContext::new(chooser,Some(source),requirement.min_targets.min(u32::MAX as usize) as u32,maximum.min(u32::MAX as usize) as u32,format!("Choose the number of targets for {}",requirement.description));
                count_context.authored_max=original_max.map(|_|maximum.min(u32::MAX as usize) as u32);
                pending.pending_target_count=Some((index,original_max,maximum));
                pending.active_target_requirement_count=requirement_count;
                pending.stage=CastStage::ChoosingTargets;
                state.pending_cast=Some(pending);
                return Ok(GameProgress::NeedsDecisionCtx(crate::decisions::context::DecisionContext::Number(count_context)));
            }
        }
        // When a single target remains, omit choices that cannot supply the only
        // available timing permission. Keep the permission out of the resolution
        // target specification: it is checked only while casting.
        if !pending.effect_driven
            && pending.remaining_requirements.len() == 1
            && pending.remaining_requirements[0].max_targets == Some(1)
            && let Some(spell) = game.object(pending.spell_id)
            && !crate::decision::completed_cast_proposal_is_legal(
                game,
                pending.caster,
                spell,
                &pending.casting_method,
                pending.from_zone,
                &pending.chosen_targets,
            )
        {
            let requirement = &mut pending.remaining_requirements[0];
            requirement.legal_targets.retain(|target| {
                let mut targets = pending.chosen_targets.clone();
                targets.push(*target);
                crate::decision::completed_cast_proposal_is_legal(
                    game,
                    pending.caster,
                    spell,
                    &pending.casting_method,
                pending.from_zone,
                    &targets,
                )
            });
            requirement.legal_target_sets.retain(|targets| {
                targets
                    .iter()
                    .all(|target| requirement.legal_targets.contains(target))
            });
            requirement.min_targets = requirement.min_targets.max(1);
            if requirement.legal_targets.is_empty() {
                state.rollback_action(game);
                return Err(GameLoopError::ActionCancelled(
                    "No target satisfies the spell's casting permission".into(),
                ));
            }
        }

        enforce_flagbearer_targeting(
            game,
            player,
            chooser,
            &mut pending.remaining_requirements[..requirement_count],
        );
        // Random targets are picked by the game and stored on the pending
        // requirement, so validation of the announcement sees the same pick.
        for requirement in &mut pending.remaining_requirements[..requirement_count] {
            crate::targeting::narrow_requirement_to_random_targets(game, requirement);
        }
        let requirements = pending.remaining_requirements[..requirement_count].to_vec();
        pending.stage = CastStage::ChoosingTargets;
        pending.active_target_requirement_count = requirements.len();

        state.pending_cast = Some(pending);

        // Convert to TargetsContext
        let ctx = crate::decisions::context::TargetsContext::new(
            chooser,
            source,
            context,
            requirements
                .into_iter()
                .map(|r| crate::decisions::context::TargetRequirementContext {
                    description: r.description,
                    legal_targets: r.legal_targets,
                    legal_target_sets: r.legal_target_sets,
                    aggregate_constraint: r.aggregate_constraint,
                    min_targets: r.min_targets,
                    max_targets: r.max_targets,
                    additional_target_budget: r.additional_target_budget,
                    distinct_player_group: r.distinct_player_group,
                    shared_player_group: r.shared_player_group.clone(),
                })
                .collect(),
        );
        Ok(GameProgress::NeedsDecisionCtx(
            crate::decisions::context::DecisionContext::Targets(ctx),
        ))
    }
}

/// Identity supplied by the native action owner, before its pending frame is consumed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum NativeActionIdentity {
    Cast {
        stack_id: ObjectId,
        caster: PlayerId,
        provenance: ProvNodeId,
    },
    Activation {
        source: ObjectId,
        announced_ability_id: Option<ObjectId>,
        activator: PlayerId,
        provenance: ProvNodeId,
    },
}

/// The action has committed. Later priority processing can fail independently
/// without erasing its actual completion packet. Terminal callers project the
/// same progress result; compound callers retain the action output separately.
pub(super) struct NativeActionCompletion {
    pub(super) identity: NativeActionIdentity,
    pub(super) outputs: crate::effects::CompletedEffectOutputs,
    pub(super) progress: Result<GameProgress, GameLoopError>,
}

impl NativeActionCompletion {
    pub(super) fn into_progress(self) -> Result<GameProgress, GameLoopError> {
        self.progress
    }
}

pub(super) fn finalize_pending_spell_cast(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    state: &mut PriorityLoopState,
    pending: PendingCast,
    decision_maker: &mut impl DecisionMaker,
) -> Result<GameProgress, GameLoopError> {
    finalize_pending_spell_cast_with_outputs(game, trigger_queue, state, pending, decision_maker)
        .and_then(NativeActionCompletion::into_progress)
}

pub(super) fn finalize_pending_spell_cast_with_outputs(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    state: &mut PriorityLoopState,
    mut pending: PendingCast,
    decision_maker: &mut impl DecisionMaker,
) -> Result<NativeActionCompletion, GameLoopError> {
    let identity = NativeActionIdentity::Cast {
        stack_id: pending.stack_id,
        caster: pending.caster,
        provenance: pending.provenance,
    };
    // Announcement-time events (notably revealing splice cards) become
    // triggers only after the proposal survives legality and payment. Until
    // this point they remain in GameState so CR 729 rollback erases them with
    // the rest of an illegal proposal.
    game.refresh_continuous_state()
        .map_err(crate::effects::ExecutionError::ContinuousDiscovery)?;
    try_drain_pending_trigger_events(game, trigger_queue)?;
    if pending.effect_miracle_cast {
        let cost = pending_cast_base_mana_cost(game, &pending).ok_or_else(|| {
            GameLoopError::InvalidState("revealed Miracle lost its captured base price".into())
        })?;
        let alternative = pending.effect_alternative_cost.as_ref().ok_or_else(|| {
            GameLoopError::InvalidState("revealed Miracle lost its alternative price".into())
        })?;
        let alternative = alternative.costs().iter().filter_map(|cost| cost.mana_cost_ref())
            .fold(crate::mana::ManaCost::new(), |sum, part| crate::decision::add_mana_cost(&sum, part));
        // Announcement indices include additional costs. Bind the alternative's
        // own hybrid pips by their preserved order before recording its price.
        let announced_hybrids = cost.pips().iter().enumerate().filter(|(_, pip)| pip.len() > 1);
        let mut choices = Vec::new();
        for ((original_index, _), (announced_index, _)) in alternative.pips().iter()
            .enumerate().filter(|(_, pip)| pip.len() > 1).zip(announced_hybrids)
        {
            if let Some((_, symbol)) = pending.hybrid_choices.iter().find(|(index, _)| *index == announced_index) {
                choices.push((original_index, *symbol));
            }
        }
        let cost = mana_cost_with_announced_hybrid_choices(&alternative, &choices);
        let cost = crate::decision::mana_cost_with_locked_x_and_generic_reduction(
            &cost, pending.x_value.unwrap_or(0), pending.effect_alternative_base_generic_reduction,
        );
        if let Some(spell) = game.object_mut(pending.spell_id) {
            spell.cast_alternative_method = Some(Box::new(
                if pending.effect_descriptive_first_draw {
                    let mut components = vec![crate::costs::Cost::mana(cost)];
                    components.extend(pending.effect_alternative_cost.as_ref().unwrap().non_mana_costs().cloned());
                    crate::alternative_cast::AlternativeCastingMethod::cast_from_zone_with_total_cost(
                        "Parsed first-draw reveal price", Zone::Hand, crate::cost::TotalCost::from_costs(components), None, false,
                    ).with_zone_cast_instructions(ironsmith_core::ZoneCastInstructions { first_draw_reveal_cast: true, ..Default::default() })
                } else { crate::alternative_cast::AlternativeCastingMethod::Miracle { cost } },
            ));
        }
    }
    // Keep each occurrence private during payment, then expose the named
    // payment's completed participant union to ordinary source follow-ups.
    let mut named_taps=std::collections::HashMap::<crate::tag::TagKey,Vec<crate::snapshot::ObjectSnapshot>>::new();
    if let Some(spell)=game.object(pending.spell_id){for cost in spell.optional_costs.iter(){
        if cost.kind!=crate::cost::OptionalCostKind::Additional||!pending.optional_costs_paid.was_paid_label(cost.cost_ref()){continue}
        let Some(keyword)=cost.reference.custom_keyword.as_deref()else{continue};
        let key=ironsmith_core::tag::additional_cost_tap_instance(&cost.reference,keyword);
        if let Some(objects)=pending.tagged_objects.get(&key){
            let output=named_taps.entry(ironsmith_core::tag::additional_cost_tap_receipt(keyword)).or_default();
            for object in objects{if !output.iter().any(|old|old.object_id==object.object_id){output.push(object.clone());}}
        }
    }}
    pending.tagged_objects.extend(named_taps);
    let effect_driven = pending.effect_driven;
    let base_mana_cost_waived = pending.base_mana_cost_waived;
    let mana_spent_to_cast = pending.mana_spent_to_cast.clone();
    let assist_mana_spent_to_cast = pending
        .assist_player
        .filter(|_| pending.assist_mana_spent_to_cast.total() > 0)
        .map(|player| (player, pending.assist_mana_spent_to_cast.clone()));
    for _ in pending
        .hybrid_choices
        .iter()
        .filter(|(_, symbol)| matches!(symbol, crate::mana::ManaSymbol::Life(_)))
    {
        pending
            .optional_costs_paid
            .mark_label_paid("CompleatedLifePaid");
    }
    if game.is_active_player(pending.caster)
        && matches!(
            game.turn.phase,
            crate::game_state::Phase::FirstMain | crate::game_state::Phase::NextMain
        )
    {
        pending
            .optional_costs_paid
            .record_main_phase_cast(pending.caster);
    }
    let captured_targeting = match pending.targeting_announcement.take() {
        Some(queue) => queue,
        None if pending.chosen_targets.is_empty() => TriggerQueue::new(),
        None => {
            return Err(GameLoopError::InvalidState(
                "completed targeted cast has no announced targeting receipt".into(),
            ));
        }
    };
    let spell_cast_provenance =
        game.alloc_child_event_provenance(pending.provenance, crate::events::EventKind::SpellCast);
    // Expanded alternatives belong only to this completed announcement. Restore
    // authored costs before the committed spell can be copied or change zones.
    if let Some(spell)=game.object_mut(pending.spell_id)
        && let Some(authored)=spell.optional_costs_before_payment_alternatives.take(){spell.optional_costs=authored;}
    let result = finalize_spell_cast(
        game,
        trigger_queue,
        state,
        pending.spell_id,
        pending.from_zone,
        pending.caster,
        pending.chosen_targets,
        pending.chosen_target_assignments,
        pending.target_distributions,
        pending.x_value,
        pending.casting_method,
        pending.effect_selected_price,
        pending.optional_costs_paid,
        pending.chosen_modes,
        pending.spliced_cards,
        mana_spent_to_cast,
        assist_mana_spent_to_cast,
        pending.keyword_payment_contributions,
        pending.tagged_objects,
        pending.effect_outcomes,
        &mut pending.payment_trace,
        true,
        base_mana_cost_waived,
        pending.stack_id,
        spell_cast_provenance,
        &mut *decision_maker,
    )?;

    let mut outputs = crate::effects::CompletedEffectOutputs::aggregate_only(
        crate::effect::EffectOutcome::resolved(),
    );
    outputs.retain_published_references(pending.completed_outputs.take_published());

    let queue_before_capture = trigger_queue.clone();
    trigger_queue.append_captured(captured_targeting);

    if effect_driven {
        // The resolving effect reports the SpellCast event through its own
        // EffectOutcome. The parent spell is still resolving, so do not reset
        // priority or advance the normal priority loop here.
        state.clear_checkpoint();
        return Ok(NativeActionCompletion {
            identity,
            outputs,
            progress: Ok(GameProgress::Continue),
        });
    }

    let (capture, captured) = match super::targeting::capture_completed_spell_cast_with_outputs(
        game,
        result.new_id,
        result.caster,
        result.from_zone,
        spell_cast_provenance,
    ) {
        Ok(completed) => completed,
        Err(error) => {
            *trigger_queue = queue_before_capture;
            state.rollback_action(game);
            return Err(GameLoopError::ExecutionFailed(error));
        }
    };
    trigger_queue.append_captured(captured);
    outputs.retain_published_children([capture]);

    state.clear_checkpoint();
    // CR 117.3c: the player who cast the spell receives priority afterward.
    priority_after_player_action(game, &mut state.tracker, result.caster);
    let progress = advance_priority_with_dm(game, trigger_queue, decision_maker);
    Ok(NativeActionCompletion {
        identity,
        outputs,
        progress,
    })
}

pub(super) fn continue_spell_next_cost_or_finalize(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    state: &mut PriorityLoopState,
    mut pending: PendingCast,
    decision_maker: &mut impl DecisionMaker,
) -> Result<GameProgress, GameLoopError> {
    // "This spell costs {2} less to cast for each permanent sacrificed this
    // way": the sacrifices are chosen with the additional cost, before the
    // total cost is locked (CR 601.2b, 601.2f). Pay the non-mana components
    // first, then reduce the mana still to be paid.
    if !pending.cost_payment_sacrifice_reduction_applied
        && pending.pending_mana_payment.is_none()
        && pending.mana_cost_to_pay.is_some()
        && game
            .object(pending.spell_id)
            .is_some_and(crate::decision::spell_has_cost_payment_sacrifice_reduction)
    {
        if !pending.remaining_cost_steps.is_empty() {
            pending.stage = CastStage::ProcessingCosts;
            return continue_spell_cost_payment(
                game,
                trigger_queue,
                state,
                pending,
                decision_maker,
            );
        }
        pending.cost_payment_sacrifice_reduction_applied = true;
        let reduction = game.object(pending.spell_id).map_or(0, |spell| {
            crate::decision::cost_payment_sacrifice_reduction(
                game,
                pending.caster,
                spell,
                &pending.completed_outputs,
                &pending.tagged_objects,
            )
        });
        if reduction > 0
            && let Some(cost) = pending.mana_cost_to_pay.take()
        {
            let reduced =
                crate::decision::mana_cost_with_locked_x_and_generic_reduction(&cost, 0, reduction);
            // A payment-linked reduction is still a reduction of the total
            // cost (CR 601.2f), so the minimum-total floor applies afterwards.
            let reduced = crate::decision::apply_minimum_spell_total_mana_with_view(
                &crate::derived_view::DerivedGameView::new(game), pending.caster, &reduced,
            );
            pending.mana_cost_to_pay = Some(reduced).filter(|cost| !cost.is_empty());
            if pending.mana_cost_to_pay.is_none() {
                return continue_spell_next_cost_or_finalize(
                    game,
                    trigger_queue,
                    state,
                    pending,
                    decision_maker,
                );
            }
        }
    }
    // "... by paying {3}{G} and exiling this card from your graveyard": when
    // a copy is cast, the original card is moved as part of paying the price
    // (CR 601.2h), after the price's own conditions were checked. If the move
    // is prevented, the price can't be paid and the cast is reversed.
    if pending.pending_mana_payment.is_none()
        && let Some(zone) = game.object(pending.spell_id)
            .and_then(|spell| spell.cast_alternative_method.as_deref())
            .and_then(|method| method.battlefield_instructions().source_destination_as_cost)
        && let Some((donor, origin)) = game.cast_origin_snapshot(pending.spell_id)
            .map(|snapshot| (snapshot.object_id, snapshot.zone))
        && game.object(donor).is_some_and(|object| object.zone == origin && origin != zone)
    {
        let donor_stable = game.object(donor).map(|object| object.stable_id);
        let move_donor = crate::effect::Effect::move_to_zone(
            crate::target::ChooseSpec::SpecificObject(donor), zone, false);
        let mut move_ctx = crate::effects::ExecutionContext::new_default(pending.spell_id, pending.caster);
        let moved = crate::effects::execute_effect(game, &move_donor, &mut move_ctx);
        let arrived = moved.is_ok() && donor_stable
            .and_then(|stable| game.find_object_by_stable_id(stable))
            .and_then(|moved| game.object(moved))
            .is_some_and(|moved| moved.zone == zone);
        if !arrived {
            state.rollback_action(game);
            return Err(GameLoopError::ActionCancelled(
                "The original card could not be moved to pay this price".into(),
            ));
        }
    }
    // "You may cast this card from your graveyard if you spend 5 or less mana
    // to cast it": the permission holds only for a total cost within its cap,
    // known once the total cost is locked (CR 601.2f). Otherwise the cast is
    // illegal and is reversed (CR 601.2, 728.1).
    if pending.pending_mana_payment.is_none()
        && let Some(cap) = game.object(pending.spell_id).and_then(|spell| {
            crate::decision::cast_permission_constraints(game, pending.caster, spell, &pending.casting_method)
        }).and_then(|constraints| constraints.max_total_mana_spent)
        && pending.mana_cost_to_pay.as_ref().map_or(0, |cost| cost.mana_value()) > cap
    {
        state.rollback_action(game);
        return Err(GameLoopError::ActionCancelled(format!(
            "this permission allows casting only by spending {cap} or less mana"
        )));
    }
    if pending.mana_cost_to_pay.is_some() && pending.pending_mana_payment.is_none() {
        return begin_spell_mana_payment(game, trigger_queue, state, pending, decision_maker);
    }
    auto_pay_spell_tap_cost_steps(game, trigger_queue, &mut pending, decision_maker)?;
    if decision_maker.awaiting_choice() {
        state.pending_cast = Some(pending);
        return Ok(GameProgress::Continue);
    }
    pending.stage = spell_stage_after_targets(&pending);
    // CR 601.2h. Even a cost with no choices can change what a subsequent
    // cost does (for instance sacrificing permanents before discarding).
    let orderable = spell_cost_indices(&pending.remaining_cost_steps);
    let option_count = usize::from(pending.mana_cost_to_pay.is_some()) + orderable.len();

    if option_count == 1 {
        if pending.mana_cost_to_pay.is_some() {
            let payment = pending.pending_mana_payment.take().ok_or_else(|| {
                GameLoopError::InvalidState(
                    "spell mana sources were not prepared before cost payment".to_string(),
                )
            })?;
            return commit_prepared_spell_mana_payment(
                game,
                trigger_queue,
                state,
                pending,
                payment,
                decision_maker,
            );
        }

        pending.stage = CastStage::ProcessingCosts;
        return continue_spell_cost_payment(game, trigger_queue, state, pending, decision_maker);
    }

    match pending.stage {
        CastStage::ChoosingNextCost => {
            // Keep the fast path for one immediate component and mana.
            if pending.remaining_cost_steps.len() == 1
                && is_atomic_cost_step(&pending.remaining_cost_steps[0])
            {
                pending.stage = CastStage::ProcessingCosts;
                return continue_spell_cost_payment(game, trigger_queue, state, pending, decision_maker);
            }

            let source_name = game
                .object(pending.spell_id)
                .map(|o| o.name.to_string())
                .unwrap_or_else(|| "spell".to_string());
            let ctx = build_next_cost_context(
                pending.caster,
                pending.spell_id,
                source_name,
                pending.mana_cost_to_pay.as_ref(),
                pending.pending_mana_payment.is_some(),
                orderable.iter().map(|&i| &pending.remaining_cost_steps[i]),
            );
            state.pending_cast = Some(pending);
            Ok(GameProgress::NeedsDecisionCtx(
                crate::decisions::context::DecisionContext::SelectOptions(ctx),
            ))
        }
        CastStage::ReadyToFinalize => {
            // A paid `If you do` instruction belongs to casting completion,
            // after all costs and before cast notification/priority. It is
            // never a trigger and cannot run ahead of target announcement.
            let programs: Vec<_> = pending.optional_cost_casting_programs.as_deref().unwrap_or_default().iter()
                .filter(|(reference, _)| pending.optional_costs_paid.was_paid_label(reference.clone()))
                .map(|(_, program)| program.clone()).collect();
            if !programs.is_empty() {
                let queue_checkpoint = trigger_queue.clone();
                let execution: Result<crate::effects::CompletedEffectOutputs, GameLoopError> = crate::effects::composition::execute_result_decision_checkpoint_transaction(
                    game, decision_maker, |game, decision_maker| {
                        let mut children = Vec::new();
                        for program in &programs {
                            let mut ctx = ExecutionContext::new(pending.spell_id, pending.caster, &mut *decision_maker)
                                .with_provenance(pending.provenance);
                            ctx.optional_costs_paid = pending.optional_costs_paid.clone();
                            if let Some(x) = pending.x_value { ctx = ctx.with_x(x); }
                            let execution = super::stack_resolution::execute_resolution_program_with_outputs_typed(
                                game, &mut ctx, pending.caster, pending.spell_id, program, None, &[],
                            ).map_err(GameLoopError::ExecutionFailed)?;
                            if ctx.decision_maker.awaiting_choice() {
                                return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(crate::effect::EffectOutcome::resolved()));
                            }
                            drop(ctx);
                            queue_triggers_for_events(game, trigger_queue, execution.events)?;
                            children.extend(execution.outputs);
                        }
                        try_drain_pending_trigger_events(game, trigger_queue)?;
                        Ok(crate::effects::CompletedEffectOutputs::from_children(children, |outcomes|
                            crate::effect::EffectOutcome::aggregate_with_primary_result(crate::effect::EffectOutcome::resolved(), outcomes)))
                    });
                if execution.is_err() || decision_maker.awaiting_choice() { *trigger_queue = queue_checkpoint; }
                let execution = execution?;
                if decision_maker.awaiting_choice() {
                    state.pending_cast = Some(pending);
                    return Ok(GameProgress::Continue);
                }
                pending.completed_outputs.retain_completed([execution]);
            }
            let completed = finalize_pending_spell_cast_with_outputs(
                game,
                trigger_queue,
                state,
                pending,
                decision_maker,
            )?;
            if let Some(receiver) = state.cast_output_receiver.as_mut() {
                let NativeActionIdentity::Cast {
                    stack_id,
                    caster,
                    provenance,
                } = completed.identity
                else {
                    return Err(GameLoopError::InvalidState(
                        "cast phase received another action's completion".into(),
                    ));
                };
                receiver.accept(stack_id, caster, provenance, completed.outputs)?;
            }
            completed.progress
        }
        other => Err(GameLoopError::InvalidState(format!(
            "unexpected spell payment stage {other}"
        ))),
    }
}

/// Enter the mana component of CR 601.2h after the player selects it from the
/// remaining total-cost components. Assist setup is part of that component, so
/// choosing or paying a non-mana cost never commits mana early.
pub(super) fn begin_spell_mana_payment(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    state: &mut PriorityLoopState,
    pending: PendingCast,
    decision_maker: &mut impl DecisionMaker,
) -> Result<GameProgress, GameLoopError> {
    let can_assist = pending.assist_limit() > 0
        && game.spell_allows_other_player_generic_payment(pending.spell_id);
    if can_assist && !pending.assist_player_choice_made {
        return prompt_spell_assist_player(game, state, pending);
    }
    if pending.assist_player.is_some() && !pending.assist_payment_complete {
        return prompt_spell_assist_contribution(game, state, pending);
    }
    prompt_spell_mana_ability_window(game, trigger_queue, state, pending, decision_maker)
}

pub(super) fn eligible_assist_players(game: &GameState, caster: PlayerId) -> Vec<PlayerId> {
    game.turn_store
        .turn_order
        .iter()
        .copied()
        .filter(|player| *player != caster && game.player(*player).is_some())
        .collect()
}

pub(super) fn prompt_spell_assist_player(
    game: &GameState,
    state: &mut PriorityLoopState,
    mut pending: PendingCast,
) -> Result<GameProgress, GameLoopError> {
    let options = crate::decision::with_complete_legality_query(game, |game| {
        let caster_can_pay = spell_mana_payment_request(game, &pending)
            .is_ok_and(|request| crate::mana_payment::check_mana_payment(game, &request).is_ok());
        let mut options = vec![crate::decisions::context::SelectableOption::with_legality(
            0,
            "Do not choose a player to assist",
            caster_can_pay,
        )];
        let maximum = pending.assist_limit();
        for (offset, player) in eligible_assist_players(game, pending.caster)
            .into_iter()
            .enumerate()
        {
            let name = game
                .player(player)
                .map(|candidate| candidate.name.clone())
                .unwrap_or_else(|| format!("Player {}", player.0));
            let can_complete = (1..=maximum)
                .any(|amount| assist_generic_contribution_is_legal(game, &pending, player, amount));
            options.push(crate::decisions::context::SelectableOption::with_legality(
                offset + 1,
                format!("Choose {name} to assist"),
                can_complete,
            ));
        }

        Ok(options)
    })
    .map_err(|error| {
        state.pending_cast = Some(pending.clone());
        GameLoopError::ExecutionFailed(error)
    })?;

    pending.stage = CastStage::ChoosingAssistPlayer;
    let caster = pending.caster;
    let source = pending.spell_id;
    let spell_name = game
        .object(source)
        .map(|spell| spell.name.to_string())
        .unwrap_or_else(|| "spell".to_string());
    state.pending_cast = Some(pending);
    Ok(GameProgress::NeedsDecisionCtx(
        crate::decisions::context::DecisionContext::SelectOptions(
            crate::decisions::context::SelectOptionsContext::new(
                caster,
                Some(source),
                format!("Choose another player to assist with {spell_name}"),
                options,
                1,
                1,
            ),
        ),
    ))
}

pub(super) fn max_assist_generic_contribution(game: &GameState, pending: &PendingCast) -> u32 {
    let Some(assistant) = pending.assist_player else {
        return 0;
    };
    let maximum = pending.assist_limit();
    (1..=maximum)
        .rev()
        .find(|amount| assist_generic_contribution_is_legal(game, pending, assistant, *amount))
        .unwrap_or(0)
}

fn assist_payment_request(
    game: &GameState,
    pending: &PendingCast,
    assistant: PlayerId,
    amount: u32,
) -> Result<crate::mana_payment::ManaPaymentRequest, GameLoopError> {
    let total = pending.mana_cost_to_pay.as_ref().ok_or_else(|| {
        GameLoopError::InvalidState("Assist payment has no total mana cost".into())
    })?;
    let mut request = crate::mana_payment::ManaPaymentRequest::assist_contribution(
        game, assistant, pending.spell_id, total, amount,
    );
    if total.has_x_spending_restriction() || total.has_waterbend_obligation() {
        let mut caster_pending = pending.clone();
        caster_pending.assist_generic_contribution = amount;
        caster_pending.pending_mana_payment = None;
        let completion = spell_mana_payment_request(game, &caster_pending)?;
        request.assist_completion = Some(Box::new(completion));
    }
    Ok(request)
}

pub(super) fn assist_generic_contribution_is_legal(
    game: &GameState,
    pending: &PendingCast,
    assistant: PlayerId,
    amount: u32,
) -> bool {
    let maximum = pending.assist_limit();
    if amount > maximum {
        return false;
    }
    if amount > 0 {
        let Ok(assistant_request) = assist_payment_request(game, pending, assistant, amount) else {
            return false;
        };
        let legal = crate::mana_payment::check_mana_payment(game, &assistant_request).is_ok();
        if assistant_request.assist_completion.is_some() || !legal {
            return legal;
        }
    }
    let mut caster_pending = pending.clone();
    caster_pending.assist_generic_contribution = amount;
    spell_mana_payment_request(game, &caster_pending)
        .is_ok_and(|request| crate::mana_payment::check_mana_payment(game, &request).is_ok())
}

pub(super) fn prompt_spell_assist_payment_plan(
    game: &mut GameState,
    state: &mut PriorityLoopState,
    mut pending: PendingCast,
) -> Result<GameProgress, GameLoopError> {
    let refining_existing_plan = pending.pending_mana_payment.is_some();
    let assistant = pending.assist_player.ok_or_else(|| {
        GameLoopError::InvalidState("Assist payment has no chosen player".to_string())
    })?;
    let mut request = assist_payment_request(
        game,
        &pending,
        assistant,
        pending.assist_generic_contribution,
    )?;
    if let Some(existing) = pending.pending_mana_payment.as_ref() {
        request.preferences = existing.request.preferences.clone();
    }
    let plan_result =
        crate::mana_payment::plan_prompt_mana_payment(game, &request, !refining_existing_plan);
    let plan_result = plan_result.or_else(|failure| {
        if refining_existing_plan
            && matches!(
                failure,
                crate::mana_payment::ManaPaymentFailure::NoLegalPlan
                    | crate::mana_payment::ManaPaymentFailure::SearchLimitReached
                    | crate::mana_payment::ManaPaymentFailure::ConflictingPreferences
            )
        {
            Ok(crate::mana_payment::unfunded_mana_payment_plan(
                game, &request,
            ))
        } else {
            Err(failure)
        }
    });
    let plan = plan_result.map_err(|failure| {
        if let crate::mana_payment::ManaPaymentFailure::EffectExecutionFailed(error) = failure {
            state.pending_cast = Some(pending.clone());
            return GameLoopError::ExecutionFailed(error);
        }

        state.rollback_action(game);
        GameLoopError::ActionCancelled(format!(
            "the announced Assist contribution has no legal payment plan: {failure:?}"
        ))
    })?;
    pending.display_mana_pips =
        expand_mana_cost_to_display_pips(&request.cost, request.x_value as usize);
    pending.pending_mana_payment = Some(
        (if refining_existing_plan {
            crate::mana_payment::PendingManaPayment::new(request.clone(), plan.clone())
        } else {
            crate::mana_payment::PendingManaPayment::provisional(request.clone(), plan.clone())
        })
        .with_completed_prefix_from(pending.pending_mana_payment.as_ref()),
    );
    pending.stage = CastStage::PayingAssistMana;
    let subject = game
        .object(pending.spell_id)
        .map(|spell| format!("Assist payment for {}", spell.name))
        .unwrap_or_else(|| "Assist payment".to_string());
    state.pending_cast = Some(pending);
    Ok(GameProgress::NeedsDecisionCtx(
        crate::decisions::context::DecisionContext::ManaPayment(
            crate::decisions::context::ManaPaymentContext::new(
                assistant,
                request.source,
                subject,
                request,
                plan,
            ),
        ),
    ))
}

pub(super) fn prompt_spell_assist_contribution(
    game: &GameState,
    state: &mut PriorityLoopState,
    mut pending: PendingCast,
) -> Result<GameProgress, GameLoopError> {
    let assistant = pending.assist_player.ok_or_else(|| {
        GameLoopError::InvalidState("Assist contribution has no chosen player".to_string())
    })?;
    let maximum = pending.assist_limit();
    let options = crate::decision::with_complete_legality_query(game, |game| {
        let options = (0..=maximum)
            .map(|amount| {
                crate::decisions::context::SelectableOption::with_legality(
                    amount as usize,
                    if amount == 0 {
                        "Pay no mana with assist".to_string()
                    } else {
                        format!("Pay {amount} generic mana with assist")
                    },
                    assist_generic_contribution_is_legal(game, &pending, assistant, amount),
                )
            })
            .collect::<Vec<_>>();
        Ok(options)
    })
    .map_err(|error| {
        state.pending_cast = Some(pending.clone());
        GameLoopError::ExecutionFailed(error)
    })?;
    pending.stage = CastStage::ChoosingAssistContribution;
    let source = pending.spell_id;
    let subject = game
        .object(source)
        .map(|spell| spell.name.to_string())
        .unwrap_or_else(|| "spell".to_string());
    state.pending_cast = Some(pending);
    Ok(GameProgress::NeedsDecisionCtx(
        crate::decisions::context::DecisionContext::SelectOptions(
            crate::decisions::context::SelectOptionsContext::new(
                assistant,
                Some(source),
                format!("Choose how much generic mana to pay for {subject}"),
                options,
                1,
                1,
            ),
        ),
    ))
}

pub(super) fn spell_mana_payment_request(
    game: &GameState,
    pending: &PendingCast,
) -> Result<crate::mana_payment::ManaPaymentRequest, GameLoopError> {
    let cost = pending.mana_cost_to_pay.as_ref().ok_or_else(|| {
        GameLoopError::InvalidState("spell payment prompt has no mana cost".to_string())
    })?;
    let mut payment_pips = try_expand_mana_cost_to_pips(
        cost,
        pending.x_value.unwrap_or(0) as usize,
        &pending.hybrid_choices,
    )
    .ok_or_else(|| {
        GameLoopError::ActionCancelled(format!(
            "announced mana cost with X={} exceeds expandable pip limit ({})",
            pending.x_value.unwrap_or(0),
            crate::mana::MAX_EXPANDED_GENERIC_PIPS,
        ))
    })?;
    for _ in 0..pending.assist_generic_contribution {
        if let Some(index) = payment_pips
            .iter()
            .rposition(|pip| pip.as_slice() == [crate::mana::ManaSymbol::Generic(1)])
        {
            payment_pips.remove(index);
        }
    }
    let actual_assist = &pending.assist_mana_spent_to_cast;
    let assist_units = ironsmith_core::mana::ActualManaAllocation(
        [
            actual_assist.white,
            actual_assist.blue,
            actual_assist.black,
            actual_assist.red,
            actual_assist.green,
            actual_assist.colorless,
        ]
        .map(|amount| u32::try_from(amount).unwrap_or(u32::MAX)),
    )
    .symbols();
    let locked_cost = cost
        .clone()
        .bind_x_payment_if_unbound(pending.x_value.unwrap_or(0))
        .with_pips(payment_pips)
        .with_prepaid_generic(assist_units);
    let mut spend_policy = game.mana_spend_policy_for_cast(pending.caster, Some(pending.spell_id));
    spend_policy.allow_mode(pending.effect_mana_spend_mode);
    let mut request = crate::mana_payment::ManaPaymentRequest::new(
        pending.caster,
        pending.spell_id,
        crate::costs::PaymentReason::CastSpell,
        locked_cost,
    )
    .with_spend_policy(spend_policy);
    request.life_payments = game.player_mana_life_payments_for_cost(
        pending.caster,
        Some(pending.spell_id),
        crate::costs::PaymentReason::CastSpell,
        &request.cost,
    );
    if let Some(existing) = pending.pending_mana_payment.as_ref() {
        request.preferences = existing.request.preferences.clone();
    }
    if pending.cost_resource_is_tap
        && let Some(resource) = pending.cost_resource
        && !game.is_tapped(resource)
    {
        request.reserved_tap_sources.push(resource);
    }
    if !pending.cost_resource_is_tap
        && let Some(resource) = pending.cost_resource
        && game
            .object(resource)
            .is_some_and(|object| object.zone == Zone::Battlefield)
    {
        request.reserved_permanent_sources.push(resource);
    }
    if pending.effect_land_mana_abilities_only {
        // Only mana abilities of lands the caster controls may fund this
        // cast; every other permanent's mana abilities stay unavailable for
        // the whole payment, including nested land-ability costs.
        request.activation_excluded_sources.extend(
            game.battlefield.iter().copied().filter(|&id| {
                !game.object(id).is_some_and(|object| {
                    object.is_land() && game.controller_of(object) == pending.caster
                })
            }),
        );
        request.activation_excluded_sources.sort_unstable();
        request.activation_excluded_sources.dedup();
    }
    Ok(request)
}

pub(super) fn spell_mana_payment_is_legal(game: &GameState, pending: &PendingCast) -> bool {
    if spell_mana_payment_request(game, pending)
        .is_ok_and(|request| crate::mana_payment::check_mana_payment(game, &request).is_ok())
    {
        return true;
    }
    let maximum = pending.assist_limit();
    if maximum == 0
        || !game.spell_allows_other_player_generic_payment(pending.spell_id)
    {
        return false;
    }
    let assistants = if pending.assist_player_choice_made {
        pending.assist_player.into_iter().collect::<Vec<_>>()
    } else {
        eligible_assist_players(game, pending.caster)
    };
    assistants.into_iter().any(|assistant| {
        (1..=maximum)
            .any(|amount| assist_generic_contribution_is_legal(game, pending, assistant, amount))
    })
}

pub(super) fn prompt_spell_mana_ability_window(
    game: &mut GameState,
    _trigger_queue: &mut TriggerQueue,
    state: &mut PriorityLoopState,
    mut pending: PendingCast,
    _decision_maker: &mut impl DecisionMaker,
) -> Result<GameProgress, GameLoopError> {
    let refining_existing_plan = pending.pending_mana_payment.is_some();
    let request = spell_mana_payment_request(game, &pending).inspect_err(|err| {
        if matches!(err, GameLoopError::ActionCancelled(_)) {
            state.rollback_action(game);
        }
    })?;
    // A resolving instruction cannot undo the outer action to escape an
    // impossible cast. Preserve the planner's NoLegalPlan verdict on the
    // initial proposal so the effect-cast transaction rolls back only that
    // attempt and the parent resolution continues ("play it if able").
    // Ordinary casts and payment edits still need their manual window.
    let plan_result = if pending.effect_driven && !refining_existing_plan {
        match crate::mana_payment::plan_first_mana_payment(game, &request) {
            // Exhausting the search is not proof that payment is impossible.
            Err(crate::mana_payment::ManaPaymentFailure::SearchLimitReached) => {
                Ok(crate::mana_payment::unfunded_mana_payment_plan(game, &request))
            }
            result => result,
        }
    } else {
        crate::mana_payment::plan_prompt_mana_payment(game, &request, !refining_existing_plan)
    };
    let plan_result = plan_result.or_else(|failure| {
        if refining_existing_plan
            && matches!(
                failure,
                crate::mana_payment::ManaPaymentFailure::NoLegalPlan
                    | crate::mana_payment::ManaPaymentFailure::SearchLimitReached
                    | crate::mana_payment::ManaPaymentFailure::ConflictingPreferences
            )
        {
            Ok(crate::mana_payment::unfunded_mana_payment_plan(
                game, &request,
            ))
        } else {
            Err(failure)
        }
    });
    let plan = plan_result.map_err(|failure| {
        if let crate::mana_payment::ManaPaymentFailure::EffectExecutionFailed(error) = failure {
            state.pending_cast = Some(pending.clone());
            return GameLoopError::ExecutionFailed(error);
        }

        state.rollback_action(game);
        GameLoopError::ActionCancelled(format!(
            "no legal mana payment plan for the spell: {failure:?}"
        ))
    })?;

    pending.display_mana_pips =
        expand_mana_cost_to_display_pips(&request.cost, request.x_value as usize);
    pending.pending_mana_payment = Some(
        (if refining_existing_plan {
            crate::mana_payment::PendingManaPayment::new(request.clone(), plan.clone())
        } else {
            crate::mana_payment::PendingManaPayment::provisional(request.clone(), plan.clone())
        })
        .with_completed_prefix_from(pending.pending_mana_payment.as_ref()),
    );
    pending.mana_ability_window_closed = true;
    pending.stage = CastStage::PayingMana;
    let player = pending.caster;
    let source = pending.spell_id;
    let subject = game
        .object(source)
        .map(|spell| spell.name.to_string())
        .unwrap_or_else(|| "spell".to_string());
    state.pending_cast = Some(pending);
    Ok(GameProgress::NeedsDecisionCtx(
        crate::decisions::context::DecisionContext::ManaPayment(
            crate::decisions::context::ManaPaymentContext::new(
                player, source, subject, request, plan,
            ),
        ),
    ))
}

pub(super) fn prompt_activation_mana_ability_window(
    game: &mut GameState,
    _trigger_queue: &mut TriggerQueue,
    state: &mut PriorityLoopState,
    mut pending: PendingActivation,
    _decision_maker: &mut impl DecisionMaker,
) -> Result<GameProgress, GameLoopError> {
    let refining_existing_plan = pending.pending_mana_payment.is_some();
    let request = activation_mana_payment_request(game, &pending).inspect_err(|err| {
        if matches!(err, GameLoopError::ActionCancelled(_)) {
            state.rollback_action(game);
        }
    })?;
    let cost = pending.mana_cost_to_pay.as_ref().ok_or_else(|| {
        GameLoopError::InvalidState("activation payment prompt has no mana cost".to_string())
    })?;
    let plan_result =
        crate::mana_payment::plan_prompt_mana_payment(game, &request, !refining_existing_plan);
    let plan_result = plan_result.or_else(|failure| {
        if refining_existing_plan
            && matches!(
                failure,
                crate::mana_payment::ManaPaymentFailure::NoLegalPlan
                    | crate::mana_payment::ManaPaymentFailure::SearchLimitReached
                    | crate::mana_payment::ManaPaymentFailure::ConflictingPreferences
            )
        {
            Ok(crate::mana_payment::unfunded_mana_payment_plan(
                game, &request,
            ))
        } else {
            Err(failure)
        }
    });
    let plan = plan_result.map_err(|failure| {
        state.rollback_action(game);
        GameLoopError::ActionCancelled(format!(
            "no legal mana payment plan for the activation: {failure:?}"
        ))
    })?;

    pending.display_mana_pips =
        expand_mana_cost_to_display_pips(cost, pending.x_value.unwrap_or(0));
    pending.pending_mana_payment = Some(
        (if refining_existing_plan {
            crate::mana_payment::PendingManaPayment::new(request.clone(), plan.clone())
        } else {
            crate::mana_payment::PendingManaPayment::provisional(request.clone(), plan.clone())
        })
        .with_completed_prefix_from(pending.pending_mana_payment.as_ref()),
    );
    pending.mana_ability_window_closed = true;
    pending.stage = ActivationStage::PayingMana;
    let player = pending.activator;
    let source = pending.source;
    let subject = format!("{}'s ability", pending.source_name);
    state.pending_activation = Some(pending);
    Ok(GameProgress::NeedsDecisionCtx(
        crate::decisions::context::DecisionContext::ManaPayment(
            crate::decisions::context::ManaPaymentContext::new(
                player, source, subject, request, plan,
            ),
        ),
    ))
}

pub(super) fn activation_mana_payment_request(
    game: &GameState,
    pending: &PendingActivation,
) -> Result<crate::mana_payment::ManaPaymentRequest, GameLoopError> {
    let cost = pending.mana_cost_to_pay.as_ref().ok_or_else(|| {
        GameLoopError::InvalidState("activation payment prompt has no mana cost".to_string())
    })?;
    let expanded_pips = try_expand_mana_cost_to_pips(
        cost,
        pending.x_value.unwrap_or(0),
        &pending.hybrid_choices,
    )
    .ok_or_else(|| {
        GameLoopError::ActionCancelled(format!(
            "announced activation cost with X={} exceeds expandable pip limit ({})",
            pending.x_value.unwrap_or(0),
            crate::mana::MAX_EXPANDED_GENERIC_PIPS,
        ))
    })?;
    let locked_cost = cost
        .clone()
        .bind_x_payment_if_unbound(pending.x_value.unwrap_or(0) as u32)
        .with_pips(expanded_pips);
    let spend_policy =
        game.mana_spend_policy_with_reason(pending.activator, Some(pending.source), pending.payment_reason);
    let mut request = crate::mana_payment::ManaPaymentRequest::new(
        pending.activator,
        pending.source,
        pending.payment_reason,
        locked_cost,
    )
    .with_spend_policy(spend_policy);
    request.life_payments = game.player_mana_life_payments_for_cost(
        pending.activator,
        Some(pending.source),
        pending.payment_reason,
        &request.cost,
    );
    if let Some(existing) = pending.pending_mana_payment.as_ref() {
        request.preferences = existing.request.preferences.clone();
    }
    // Reserve the source only while its tap cost is still outstanding. After
    // paying that cost, rebuilding the mana request must not require the
    // source to be untapped again. Keep activation_cost_has_tap for the event.
    if pending
        .remaining_cost_steps
        .iter()
        .any(|step| matches!(step, ActivationCostStep::Cost(cost) if cost.requires_tap()))
    {
        request.reserved_tap_sources.push(pending.source);
    }
    request.preferences.normalize();
    Ok(request)
}

pub(super) fn auto_pay_spell_tap_cost_steps(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    pending: &mut PendingCast,
    decision_maker: &mut impl DecisionMaker,
) -> Result<(), GameLoopError> {
    let checkpoint = (game.clone(), trigger_queue.clone(), pending.clone());
    let result = auto_pay_spell_tap_cost_steps_inner(game, trigger_queue, pending, decision_maker);
    if result.is_err() || decision_maker.awaiting_choice() {
        game.restore_execution_checkpoint(
            checkpoint.0,
            result.is_ok() && decision_maker.awaiting_choice(),
        );
        *trigger_queue = checkpoint.1;
        *pending = checkpoint.2;
    }
    result
}

fn auto_pay_spell_tap_cost_steps_inner(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    pending: &mut PendingCast,
    decision_maker: &mut impl DecisionMaker,
) -> Result<(), GameLoopError> {
    loop {
        let Some(index) = pending.remaining_cost_steps.iter().position(|step| {
            matches!(
                step,
                ActivationCostStep::Cost(cost) if cost.requires_tap() || cost.requires_untap()
            )
        }) else {
            return Ok(());
        };

        let ActivationCostStep::Cost(cost) = pending.remaining_cost_steps.remove(index) else {
            unreachable!("tap/untap auto-payment only matches cost steps");
        };

        let mut cost_ctx = CostContext::new(pending.spell_id, pending.caster, &mut *decision_maker)
            .with_provenance(pending.provenance);
        cost_ctx.tagged_objects = pending.tagged_objects.clone();
        cost_ctx.effect_outcomes = pending.effect_outcomes.clone();
        cost_ctx.x_value = pending.x_value;
        cost_ctx.announced_targets = pending.chosen_targets.clone();

        let payment = cost.pay_with_outputs(game, &mut cost_ctx);
        if cost_ctx.decision_maker.awaiting_choice() {
            return Ok(());
        }
        let payment = payment.map_err(super::priority_mana::activation_cost_error)?;
        match payment.result {
            crate::costs::CostPaymentResult::Paid => {
                pending.completed_outputs.retain_completed(payment.outputs);
                record_immediate_cost_payment(&mut pending.payment_trace, &cost, pending.spell_id);
                pending.tagged_objects = cost_ctx.tagged_objects;
                pending.effect_outcomes = cost_ctx.effect_outcomes;
                try_drain_pending_trigger_events(game, trigger_queue)?;
            }
            crate::costs::CostPaymentResult::NeedsChoice(description) => {
                return Err(GameLoopError::InvalidState(format!(
                    "Spell tap cost unexpectedly requires choice: {} ({description})",
                    describe_cost_component(&cost)
                )));
            }
        }
    }
}

/// A deferred battlefield choice is paid separately from the component that
/// consumes its tag. Apply the same eligibility predicate as admission before
/// asking for a selection, keeping the authored count and filter constraints.
fn pay_deferred_cost(
    game: &mut GameState,
    ctx: &mut CostContext<'_>,
    cost: &crate::costs::Cost,
    next: Option<&ActivationCostStep>,
) -> Result<crate::costs::CostPaymentReceipt, crate::cost::CostPaymentError> {
    if let Some(choice) = cost.effect_ref()
        .and_then(|effect| effect.downcast_ref::<crate::effects::ChooseObjectsEffect>())
        && choice.zone.or(choice.filter.zone) == Some(Zone::Battlefield)
        && choice.additional_zones.is_empty()
        && choice.count.min > 0 && choice.count_value.is_none()
        && let Some(ActivationCostStep::Cost(next)) = next
        && crate::cost::cost_consumed_choice_tag(next).as_ref() == Some(&choice.tag)
        && let Some(consumer) = next.effect_ref().and_then(|effect| effect.0.as_cost_executable())
    {
        let eligible = ctx.with_execution_context(|execution| {
            game.battlefield.iter().copied().filter(|id| {
                consumer.cost_choice_candidate_is_eligible(
                    game, execution, ctx.reason, &choice.tag, *id,
                ) != Some(false)
            }).collect::<Vec<_>>()
        });
        if eligible.len() < game.battlefield.len() {
            if eligible.len() < choice.count.min {
                return Err(crate::cost::CostPaymentError::Other(
                    "no eligible battlefield object for this cost".into(),
                ));
            }
            let mut limited = choice.clone();
            let branches = std::mem::take(&mut limited.filter.any_of);
            limited.filter.any_of = eligible.into_iter().map(|id| {
                let mut candidate = ObjectFilter::specific(id);
                candidate.any_of = branches.clone();
                candidate
            }).collect();
            return crate::costs::Cost::validated_effect(crate::effect::Effect::new(limited))
                .pay_with_outputs(game, ctx);
        }
    }
    cost.pay_with_outputs(game, ctx)
}

pub(super) fn continue_spell_cost_payment(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    state: &mut PriorityLoopState,
    mut pending: PendingCast,
    decision_maker: &mut impl DecisionMaker,
) -> Result<GameProgress, GameLoopError> {
    let Some(step) = pending.remaining_cost_steps.first().cloned() else {
        return continue_spell_next_cost_or_finalize(
            game,
            trigger_queue,
            state,
            pending,
            decision_maker,
        );
    };

    match step {
        ActivationCostStep::Cost(cost) => {
            let mut cost_ctx =
                CostContext::new(pending.spell_id, pending.caster, &mut *decision_maker)
                    .with_reason(crate::costs::PaymentReason::CastSpell)
                    .with_provenance(pending.provenance);
            cost_ctx.tagged_objects = pending.tagged_objects.clone();
            cost_ctx.effect_outcomes = pending.effect_outcomes.clone();
            cost_ctx.x_value = pending.x_value;
            cost_ctx.announced_targets = pending.chosen_targets.clone();

            let payment = match pay_deferred_cost(
                game, &mut cost_ctx, &cost, pending.remaining_cost_steps.get(1),
            ) {
                Ok(payment) => payment,
                Err(err) => {
                    // CR 601.2h: a cost that cannot be paid makes the cast
                    // illegal, so the whole proposal is reversed.
                    state.rollback_action(game);
                    let description = format!(
                        "Failed to pay deferred spell cost {}: {err:?}",
                        describe_cost_component(&cost)
                    );
                    return Err(cost_payment_failure(description, err));
                }
            };
            if cost_ctx.decision_maker.awaiting_choice() {
                state.pending_cast = Some(pending);
                return Ok(GameProgress::Continue);
            }

            match payment.result {
                crate::costs::CostPaymentResult::Paid => {
                    pending.completed_outputs.retain_completed(payment.outputs);
                    record_immediate_cost_payment(
                        &mut pending.payment_trace,
                        &cost,
                        pending.spell_id,
                    );
                    pending.tagged_objects = cost_ctx.tagged_objects;
                    pending.effect_outcomes = cost_ctx.effect_outcomes;
                    let completes_choice = spell_cost_pair(&pending.remaining_cost_steps);
                    pending.remaining_cost_steps.remove(0);
                    try_drain_pending_trigger_events(game, trigger_queue)?;
                    if completes_choice {
                        return continue_spell_cost_payment(game, trigger_queue, state, pending, decision_maker);
                    }
                    continue_spell_next_cost_or_finalize(
                        game,
                        trigger_queue,
                        state,
                        pending,
                        decision_maker,
                    )
                }
                crate::costs::CostPaymentResult::NeedsChoice(description) => {
                    Err(GameLoopError::InvalidState(format!(
                        "Deferred spell cost unexpectedly requires staged choice: {} ({})",
                        describe_cost_component(&cost),
                        description
                    )))
                }
            }
        }
        ActivationCostStep::Sacrifice {
            filter,
            description,
            ..
        } => {
            let legal_targets = get_legal_sacrifice_targets(
                game,
                pending.caster,
                pending.spell_id,
                &filter,
                crate::costs::PaymentReason::CastSpell,
            );
            if legal_targets.is_empty() {
                // A mandatory additional cost can be impossible even for
                // a free cast. Cancel the proposed spell so the effect-driven
                // transaction rolls it back and finishes the parent effect.
                return Err(GameLoopError::ActionCancelled(
                    "No valid permanents available for spell sacrifice cost".to_string(),
                ));
            }

            let player = pending.caster;
            let source = pending.spell_id;
            pending.stage = CastStage::ChoosingSacrifice;
            state.pending_cast = Some(pending);

            let candidates: Vec<crate::decisions::context::SelectableObject> = legal_targets
                .iter()
                .map(|&id| {
                    let name = game
                        .object(id)
                        .map(|o| o.name.to_string())
                        .unwrap_or_else(|| format!("Object #{}", id.0));
                    crate::decisions::context::SelectableObject::new(id, name)
                })
                .collect();
            let ctx = crate::decisions::context::SelectObjectsContext::new(
                player,
                Some(source),
                description,
                candidates,
                1,
                Some(1),
            )
            .with_reveal_policy(crate::decisions::context::SelectionRevealPolicy::Public);
            Ok(GameProgress::NeedsDecisionCtx(
                crate::decisions::context::DecisionContext::SelectObjects(ctx),
            ))
        }
        ActivationCostStep::CardChoice(card_choice_cost) => {
            let (description, legal_cards) = card_cost_choice_description_and_candidates(
                game,
                pending.caster,
                pending.spell_id,
                &card_choice_cost,
                &[],
            );
            if legal_cards.is_empty() {
                return Err(GameLoopError::InvalidState(
                    "No valid cards available for spell cost choice".to_string(),
                ));
            }

            let player = pending.caster;
            let source = pending.spell_id;
            pending.stage = CastStage::ChoosingCardCost;
            state.pending_cast = Some(pending);

            let candidates: Vec<crate::decisions::context::SelectableObject> = legal_cards
                .iter()
                .map(|&id| {
                    let name = game
                        .object(id)
                        .map(|o| o.name.to_string())
                        .unwrap_or_else(|| format!("Object #{}", id.0));
                    crate::decisions::context::SelectableObject::new(id, name)
                })
                .collect();
            let ctx = crate::decisions::context::SelectObjectsContext::new(
                player,
                Some(source),
                description,
                candidates,
                1,
                Some(1),
            )
            .with_reveal_policy(card_cost_choice_reveal_policy(&card_choice_cost));
            Ok(GameProgress::NeedsDecisionCtx(
                crate::decisions::context::DecisionContext::SelectObjects(ctx),
            ))
        }
    }
}

/// Continue the casting process into selectable payment order.
///
/// Called after targets are chosen (or when no targets needed).
/// Computes the effective mana cost and remaining non-mana payment steps.
fn mana_cost_with_paid_optional_costs(
    base_cost: &crate::mana::ManaCost,
    spell: &crate::object::Object,
    optional_costs_paid: &OptionalCostsPaid,
) -> crate::mana::ManaCost {
    let mut result = base_cost.clone();
    for (index, optional_cost) in spell.optional_costs.iter().enumerate() {
        let times = optional_costs_paid.times_paid(index);
        for occurrence in 0..times {
            if let Some(mana_cost)=crate::cost::optional_cost_payment_branch(
                &optional_cost.cost,optional_costs_paid.payment_branch_choice(index,occurrence),
            ).costs().iter().filter_map(crate::cost::announced_mana_price::unresolved_mana).reduce(|left,right|crate::decision::add_mana_cost(&left,&right)) {
                result=crate::decision::add_mana_cost(&result,&mana_cost);
            }
        }
    }
    result
}

fn mana_cost_with_paid_optional_and_splice_costs(
    base_cost: &crate::mana::ManaCost,
    spell: &crate::object::Object,
    optional_costs_paid: &OptionalCostsPaid,
    splice_costs: &[crate::cost::TotalCost],
    chosen_modes: Option<&[usize]>,
) -> crate::mana::ManaCost {
    let combined = mana_cost_with_paid_optional_costs(base_cost, spell, optional_costs_paid);
    let mut result = combined;
    for splice_cost in splice_costs {
        for mana_cost in splice_cost.costs().iter().filter_map(crate::cost::announced_mana_price::unresolved_mana) {
            result = crate::decision::add_mana_cost(&result, &mana_cost);
        }
    }
    crate::decision::add_mana_cost(&result,&announced_modal_mana_cost(spell,chosen_modes))
}

fn announced_modal_mana_cost(spell:&crate::object::Object,chosen_modes:Option<&[usize]>)->crate::mana::ManaCost {
    let mut result=crate::mana::ManaCost::new();
    if let Some(program) = spell.spell_effect.as_deref() {
        let mut unbound_modes = chosen_modes;
        for effect in program.all_effects() {
            let Some(modal) = effect.modal_effect_spec() else { continue; };
            let selection = modal.announced_modes.or_else(|| unbound_modes.take());
            if modal.spree {
                for mode in selection.into_iter().flatten() {
                    if let Some(cost) = modal.mode_additional_mana_costs.get(*mode) {
                        result = crate::decision::add_mana_cost(&result, cost);
                    }
                }
            }
        }
    }
    result
}

fn paid_price_components<'a>(spell:&'a crate::object::Object,paid:&OptionalCostsPaid,splice:&'a[crate::cost::TotalCost])->Vec<&'a crate::cost::TotalCost>{
    let mut prices=Vec::new();
    for(index,optional)in spell.optional_costs.iter().enumerate(){for occurrence in 0..paid.times_paid(index){
        prices.push(crate::cost::optional_cost_payment_branch(&optional.cost,paid.payment_branch_choice(index,occurrence)));
    }}
    prices.extend(splice.iter());prices
}

fn mana_cost_options_with_paid_prices(
    base:&crate::mana::ManaCost,spell:&crate::object::Object,paid:&OptionalCostsPaid,
    splice:&[crate::cost::TotalCost],modes:Option<&[usize]>,x:u32,
)->Vec<crate::mana::ManaCost>{
    let mut options=vec![base.clone()];
    for price in paid_price_components(spell,paid,splice){
        let additions=crate::cost::announced_mana_price::mana_options(price,x);
        options=options.iter().flat_map(|base|additions.iter().map(move|add|crate::decision::add_mana_cost(base,add))).collect();
    }
    let modal=announced_modal_mana_cost(spell,modes);
    options.into_iter().map(|base|crate::decision::add_mana_cost(&base,&modal)).collect()
}

/// Keep local discounts separate until hybrid/Phyrexian choices are bound.
/// Choice positions come from the complete normalized announcement; generic
/// pip coalescing must not redirect choices between independent components.
fn spell_mana_with_bound_price_recipes(
    game:&GameState,spell:&crate::object::Object,pending:&PendingCast,base:&crate::mana::ManaCost,
 )->Result<(crate::mana::ManaCost,crate::mana::ManaCost),GameLoopError>{
    let raw=announced_spell_mana_cost(game,pending).ok_or_else(||GameLoopError::InvalidState("Missing announced spell price".into()))?;
    let indices=raw.pips().iter().enumerate().filter_map(|(index,pip)|(pip.len()>1).then_some(index)).collect::<Vec<_>>();
    let mut cursor=0;let x=pending.x_value.unwrap_or(0);
    let bound_base=crate::cost::announced_mana_price::bind_mana(base,0,x,&pending.hybrid_choices,&indices,&mut cursor).map_err(GameLoopError::InvalidState)?;
    let mut result=crate::mana::ManaCost::new();
    for price in paid_price_components(spell,&pending.optional_costs_paid,&pending.splice_costs){
        let addition=crate::cost::announced_mana_price::bind_price(price,x,&pending.hybrid_choices,&indices,&mut cursor).map_err(GameLoopError::InvalidState)?;
        result=crate::decision::add_mana_cost(&result,&addition);
    }
    let modal=announced_modal_mana_cost(spell,pending.chosen_modes.as_deref());
    let escalate=mana_cost_with_escalate(&crate::mana::ManaCost::new(),spell,pending.chosen_modes.as_deref());
    let extra=pending.effect_additional_mana_cost.clone().unwrap_or_default();
    for mana in [modal,escalate,extra]{
        let addition=crate::cost::announced_mana_price::bind_mana(&mana,0,x,&pending.hybrid_choices,&indices,&mut cursor).map_err(GameLoopError::InvalidState)?;
        result=crate::decision::add_mana_cost(&result,&addition);
    }
    if cursor!=indices.len(){return Err(GameLoopError::InvalidState("Announced price has unmatched hybrid choices".into()))}
    Ok((bound_base,result))
}

fn spell_escalate_cost(spell: &crate::object::Object) -> Option<&crate::cost::TotalCost> {
    spell.abilities.iter().find_map(|ability| {
        let crate::ability::AbilityKind::Static(static_ability) = &ability.kind else {
            return None;
        };
        static_ability.escalate_spec().map(|spec| &spec.cost)
    })
}

fn mana_cost_with_escalate(
    base_cost: &crate::mana::ManaCost,
    spell: &crate::object::Object,
    chosen_modes: Option<&[usize]>,
) -> crate::mana::ManaCost {
    let times = chosen_modes
        .map(|modes| modes.len().saturating_sub(1))
        .unwrap_or(0);
    let Some(escalate_mana) = spell_escalate_cost(spell).and_then(|cost| cost.mana_cost()) else {
        return base_cost.clone();
    };

    let mut result = base_cost.clone();
    for _ in 0..times {
        result = crate::decision::add_mana_cost(&result, escalate_mana);
    }
    result
}

fn mana_cost_with_effect_additional_cost(
    base_cost: &crate::mana::ManaCost,
    additional_cost: Option<&crate::mana::ManaCost>,
) -> crate::mana::ManaCost {
    let Some(additional_cost) = additional_cost else {
        return base_cost.clone();
    };
    let mut result = base_cost.clone();
    result = crate::decision::add_mana_cost(&result, additional_cost);
    result
}

/// Replace each announced hybrid/Phyrexian pip with the single symbol its
/// payer chose (CR 118.13a). Choices are keyed by the pip's index in the
/// announced cost.
fn mana_cost_with_announced_hybrid_choices(
    cost: &crate::mana::ManaCost,
    hybrid_choices: &[(usize, crate::mana::ManaSymbol)],
) -> crate::mana::ManaCost {
    if hybrid_choices.is_empty() {
        return cost.clone();
    }
    let pips = cost
        .pips()
        .iter()
        .enumerate()
        .map(|(index, pip)| {
            hybrid_choices
                .iter()
                .find(|(choice_index, symbol)| *choice_index == index && pip.contains(symbol))
                .map_or_else(|| pip.clone(), |(_, symbol)| vec![*symbol])
        })
        .collect::<Vec<_>>();
    cost.with_pips(pips)
}

/// The base's remaining recipe reduction sees its announced hybrid choices.
/// Keep extra pips separate until their choices are rebound, since shrinking
/// the base must never redirect an optional/additional-cost hybrid index.
fn spell_mana_with_announced_miracle_recipe(
    game: &GameState,
    spell: &crate::object::Object,
    pending: &PendingCast,
    base: &crate::mana::ManaCost,
) -> Result<crate::mana::ManaCost,GameLoopError> {
    // The announced base already contains mandatory additional mana. Only
    // generic mana introduced by the alternative's own hybrid choices can
    // consume its remaining recipe reduction; additional mana stays payable.
    let is_non_generic = |pip: &&Vec<crate::mana::ManaSymbol>| {
        !matches!(pip.as_slice(), [crate::mana::ManaSymbol::Generic(_) | crate::mana::ManaSymbol::X])
    };
    let alternative_non_generic = pending.effect_alternative_cost.as_ref().map_or(0, |cost| {
        cost.costs().iter().filter_map(|cost| cost.mana_cost_ref())
            .flat_map(|mana| mana.pips().iter()).filter(is_non_generic).count()
    });
    let raw=announced_spell_mana_cost(game,pending).ok_or_else(||GameLoopError::InvalidState("Missing Miracle price announcement".into()))?;
    let indices=raw.pips().iter().enumerate().filter_map(|(index,pip)|(pip.len()>1).then_some(index)).collect::<Vec<_>>();
    let mut hybrid_cursor=0;let mut non_generic_seen=0;let mut selected_base_generic=0u32;
    for pip in base.pips(){
        let global=if pip.len()>1{let index=indices.get(hybrid_cursor).copied();hybrid_cursor+=1;index}else{None};
        if is_non_generic(&pip){
            if non_generic_seen<alternative_non_generic {
                if let Some(index)=global {
                    if let Some((_,crate::mana::ManaSymbol::Generic(amount)))=pending.hybrid_choices.iter().find(|(chosen,_)|*chosen==index){selected_base_generic=selected_base_generic.saturating_add(u32::from(*amount));}
                }
            }
            non_generic_seen+=1;
        }
    }
    let(bound_base,extras)=spell_mana_with_bound_price_recipes(game,spell,pending,base)?;
    let base=bound_base.reduce_generic(unspent_alternative_base_reduction(pending).min(selected_base_generic));
    Ok(crate::decision::add_mana_cost(&base,&extras))
}

fn announced_spell_mana_cost(
    game: &GameState,
    pending: &PendingCast,
) -> Option<crate::mana::ManaCost> {
    let spell = game.object(pending.spell_id)?;
    let base = pending_cast_base_mana_cost(game, pending)?;
    let combined = mana_cost_with_paid_optional_and_splice_costs(
        &base,
        spell,
        &pending.optional_costs_paid,
        &pending.splice_costs,
        pending.chosen_modes.as_deref(),
    );
    let combined = mana_cost_with_escalate(&combined, spell, pending.chosen_modes.as_deref());
    Some(mana_cost_with_effect_additional_cost(
        &combined,
        pending.effect_additional_mana_cost.as_ref(),
    ))
}

pub(super) fn continue_to_mana_payment(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    state: &mut PriorityLoopState,
    pending: PendingCast,
    targets: Vec<Target>,
    decision_maker: &mut impl DecisionMaker,
) -> Result<GameProgress, GameLoopError> {
    use crate::decision::calculate_effective_mana_cost_options_for_payment_from_zone;

    let mut pending = pending;
    pending.chosen_targets = targets;

    // CR 601.2e validates the completed proposal after all announcements and
    // before total-cost calculation, the mana-ability window, or any payment.
    // A failed proposal is cancelled atomically under CR 601.6.
    let proposal_is_legal = game.object(pending.spell_id).is_some_and(|spell| {
        if pending.effect_driven {
            crate::decision::completed_effect_driven_cast_proposal_is_legal(
                game,
                pending.caster,
                spell,
                &pending.casting_method,
                pending.from_zone,
            )
        } else {
            crate::decision::completed_cast_proposal_is_legal(
                game,
                pending.caster,
                spell,
                &pending.casting_method,
                pending.from_zone,
                &pending.chosen_targets,
            )
        }
    });
    if !proposal_is_legal {
        state.rollback_action(game);
        return Err(GameLoopError::ActionCancelled(
            "completed spell proposal is illegal under CR 601.2e".to_string(),
        ));
    }

    if pending.targeting_announcement.is_none() {
        let mut entry = StackEntry::new(pending.stack_id, pending.caster)
            .with_provenance(pending.provenance)
            .with_targets(pending.chosen_targets.clone())
            .with_target_assignments(pending.chosen_target_assignments.clone())
            .with_target_distributions(pending.target_distributions.clone())
            .with_casting_method(pending.casting_method.clone())
            .with_optional_costs_paid(pending.optional_costs_paid.clone())
            .with_chosen_modes(pending.chosen_modes.clone())
            .with_tagged_objects(pending.tagged_objects.clone())
            .with_effect_outcomes(pending.effect_outcomes.clone());
        if let Some(x) = pending.x_value {
            entry = entry.with_x(x);
        }
        pending.targeting_announcement = Some(capture_announced_targeting(game, entry)?);
    }

    complete_cast_announcement_programs(game,trigger_queue,&mut pending,decision_maker)?;
    if decision_maker.awaiting_choice() {
        state.pending_cast=Some(pending);
        return Ok(GameProgress::Continue);
    }

    lock_effect_cast_price(game, &mut pending)?;

    // Compute the effective mana cost for this spell
    let effective_costs = if let Some(obj) = game.object(pending.spell_id) {
        let base_cost = pending_cast_base_mana_cost(game, &pending);

        // Calculate total costs; keyword payment substitutions happen in the planner.
        if let Some(bc)=base_cost {
            let bc=if pending.effect_miracle_cast{
                spell_mana_with_announced_miracle_recipe(game,obj,&pending,&bc)?
            }else{let(base,extras)=spell_mana_with_bound_price_recipes(game,obj,&pending,&bc)?;crate::decision::add_mana_cost(&base,&extras)};
            // CR 107.3a / 601.2f: X has its announced value while the total
            // cost is determined, so cost reductions reduce it like any other
            // generic mana and a minimum-cost floor counts it.
            let announced_x = pending.x_value.unwrap_or(0);
            let Some(bc) = crate::decision::try_mana_cost_with_locked_x_and_generic_reduction(
                &bc,
                announced_x,
                0,
            ) else {
                state.rollback_action(game);
                return Err(GameLoopError::ActionCancelled(format!(
                    "announced mana cost with X={announced_x} exceeds expandable pip limit ({})",
                    crate::mana::MAX_EXPANDED_GENERIC_PIPS,
                )));
            };
            let options = calculate_effective_mana_cost_options_for_payment_from_zone(
                game,
                pending.caster,
                obj,
                &bc,
                &pending.chosen_targets,
                &pending.casting_method,
                pending.from_zone,
            );
            options.into_iter().flat_map(|effective| {
            let effective = pending.cost_resource_mana_reduction.as_ref().map_or(effective.clone(),
                |reduction| crate::decision::reduce_offering_mana_cost(&effective, reduction));
            let effective = crate::decision::mana_cost_with_locked_x_and_generic_reduction(
                &effective,
                pending.x_value.unwrap_or(0),
                pending.cost_resource_reduction,
            );
            // CR 601.2f: the resolving effect's own reduction is a cost
            // reduction like any other, so it applies before a Trinisphere-style
            // minimum rather than after it.
            let options = pending.effect_mana_cost_reduction.as_ref().map_or_else(
                || vec![effective.clone()],
                |reduction| effective.reduced_by_mana_cost_options_with_spill(reduction, false),
            );
            options.into_iter().map(|effective| crate::decision::apply_minimum_spell_total_mana_with_view(
                &crate::derived_view::DerivedGameView::new(game), pending.caster, &effective,
            )).collect::<Vec<_>>()
            }).fold(Vec::new(), |mut options, cost| {
                if !options.contains(&cost) { options.push(cost); }
                options
            })
        }else{Vec::new()}
    } else {
        Vec::new()
    };

    if effective_costs.len() > 1 {
        let options = effective_costs.iter().enumerate().map(|(index, cost)| {
            let payable = game.object(pending.spell_id).is_some_and(|spell|
                crate::decision::spell_total_mana_option_is_payable(
                    game, pending.caster, spell, &pending.casting_method, cost,
                ));
            crate::decisions::SelectableOption::with_legality(index, format!("Pay {}", if cost.is_empty() { "{0}".into() } else { cost.to_oracle() }), payable)
        }).collect();
        let context = crate::decisions::SelectOptionsContext::new(
            pending.caster, Some(pending.spell_id), "Choose the total mana cost", options, 1, 1,
        );
        pending.stage = CastStage::ChoosingTotalManaCost(effective_costs);
        state.pending_cast = Some(pending);
        return Ok(GameProgress::NeedsDecisionCtx(crate::decisions::DecisionContext::SelectOptions(context)));
    }
    pending.mana_cost_to_pay = effective_costs.into_iter().next().filter(|cost| !cost.is_empty());
    continue_cast_with_locked_total(game, trigger_queue, state, pending, decision_maker)
}

pub(super) fn apply_total_mana_cost_choice_response(
    game: &mut GameState, trigger_queue: &mut TriggerQueue, state: &mut PriorityLoopState,
    choice: usize, decision_maker: &mut impl DecisionMaker,
) -> Result<GameProgress, GameLoopError> {
    let mut pending = state.pending_cast.take()
        .ok_or_else(|| GameLoopError::InvalidState("missing total-cost choice".into()))?;
    let CastStage::ChoosingTotalManaCost(options) = &pending.stage else {
        state.pending_cast = Some(pending);
        return Err(GameLoopError::InvalidState("cast is not choosing its total cost".into()));
    };
    let Some(cost) = options.get(choice).cloned() else {
        state.pending_cast = Some(pending);
        return Err(GameLoopError::InvalidState("invalid total-cost choice".into()));
    };
    let payable = game.object(pending.spell_id).is_some_and(|spell|
        crate::decision::spell_total_mana_option_is_payable(
            game, pending.caster, spell, &pending.casting_method, &cost,
        ));
    if !payable {
        state.pending_cast = Some(pending);
        return Err(GameLoopError::ActionCancelled("selected total cost cannot be paid".into()));
    }
    // Continue from the latched branch, never recompute taxes or reductions
    // against a cost that already contains those same modifications.
    pending.mana_cost_to_pay = Some(cost).filter(|cost| !cost.is_empty());
    continue_cast_with_locked_total(game, trigger_queue, state, pending, decision_maker)
}

fn continue_cast_with_locked_total(
    game: &mut GameState, trigger_queue: &mut TriggerQueue, state: &mut PriorityLoopState,
    mut pending: PendingCast, decision_maker: &mut impl DecisionMaker,
) -> Result<GameProgress, GameLoopError> {

    if pending.remaining_cost_steps.is_empty() {
        pending.remaining_cost_steps = collect_spell_cost_steps(
            game,
            pending.spell_id,
            pending.caster,
            &pending.casting_method,
            &pending.optional_costs_paid,
            &pending.splice_costs,
            pending.chosen_modes.as_deref(),
            pending.chosen_targets.len(),
            pending.from_zone,
        );
        let mut price_steps = Vec::new();
        append_effect_price_cost_steps(&pending, &mut price_steps);
        pending.remaining_cost_steps.extend(price_steps);
        if let Some(replacements) = pending.announced_cost_replacements.as_ref() {
            let mut replacements = replacements.clone();
            let mut expanded = Vec::new();
            for step in std::mem::take(&mut pending.remaining_cost_steps) {
                if let ActivationCostStep::Cost(cost) = &step
                    && let Some(index) = replacements
                        .iter()
                        .position(|(original, _)| std::sync::Arc::ptr_eq(&original.0, &cost.0))
                {
                    let (_, components) = replacements.remove(index);
                    append_activation_cost_steps_from_components(&components, &mut expanded);
                } else {
                    expanded.push(step);
                }
            }
            pending.remaining_cost_steps = expanded;
        }
        super::spell_cost_references::lock_payment(game, &mut pending)?;
        // CR 601.2f: fix target-derived costs before mana abilities and cost
        // payments can change or remove those targets.
        for step in &mut pending.remaining_cost_steps {
            if let ActivationCostStep::Cost(cost) = step
                && let Some(effect) = cost.effect_ref()
                && let Some(frozen) =
                    freeze_target_aggregate_cost(effect, game, &pending.chosen_targets)
            {
                *cost = crate::costs::Cost::validated_effect(frozen);
            }
        }
        if let Some(spell) = game.object(pending.spell_id) {
            let surcharge = crate::decision::battlefield_life_cost_increase_for_spell(
                game,
                pending.caster,
                spell,
                &pending.chosen_targets,
                &pending.casting_method,
                Some(pending.from_zone),
            );
            if surcharge > 0 {
                append_activation_cost_steps_from_components(
                    &[crate::costs::Cost::life(surcharge)],
                    &mut pending.remaining_cost_steps,
                );
            }
            // "Spells cost an additional \"Sacrifice a Swamp\" ... for each
            // black mana symbol in their mana costs." (Drought)
            let sacrifices = crate::decision::battlefield_sacrifice_surcharges_for_mana_cost(
                game,
                false,
                spell.mana_cost_owned().as_ref(),
            );
            if !sacrifices.is_empty() {
                append_activation_cost_steps_from_components(
                    &sacrifices,
                    &mut pending.remaining_cost_steps,
                );
            }
        }
        if let Some(resource) = pending.cost_resource {
            let original_filter = cast_resource_sacrifice_filter(game, &pending);
            let emerge = game
                .object(pending.spell_id)
                .and_then(|spell| {
                    crate::decision::alternative_method_for_casting_method(
                        game,
                        pending.caster,
                        spell,
                        &pending.casting_method,
                    )
                })
                .is_some_and(|method| method.sacrifice_reduces_generic_by_mana_value());
            if pending.cost_resource_is_tap {
                pending.remaining_cost_steps.push(ActivationCostStep::Cost(crate::costs::Cost::validated_effect(
                    crate::effect::Effect::tap(ChooseSpec::SpecificObject(resource)))));
            } else if let Some(ActivationCostStep::Sacrifice { filter, is_emerge_resource, .. }) = pending.remaining_cost_steps.iter_mut()
                .find(|step| matches!(step, ActivationCostStep::Sacrifice { filter, .. } if Some(filter) == original_filter.as_ref())) {
                *filter = ObjectFilter::specific(resource);
                *is_emerge_resource = emerge;
            }
        }
    }

    continue_spell_next_cost_or_finalize(game, trigger_queue, state, pending, decision_maker)
}

pub(super) fn get_available_mana_abilities(
    game: &GameState,
    player: PlayerId,
    decision_maker: &mut impl DecisionMaker,
) -> Vec<(ObjectId, usize, String)> {
    let _ = decision_maker;
    collect_available_mana_abilities(game, player, |_, _| true)
}

pub(crate) fn attack_mana_ability_window_context(
    game: &GameState,
    player: PlayerId,
    declaration_source: ObjectId,
) -> Option<crate::decisions::context::SelectOptionsContext> {
    declaration_mana_ability_window_context(
        game,
        player,
        declaration_source,
        "declaring attackers",
        false,
    )
}

pub(crate) fn blocker_mana_ability_window_context(
    game: &GameState,
    player: PlayerId,
    declaration_source: ObjectId,
) -> Option<crate::decisions::context::SelectOptionsContext> {
    declaration_mana_ability_window_context(
        game,
        player,
        declaration_source,
        "declaring blockers",
        true,
    )
}

fn declaration_mana_ability_window_context(
    game: &GameState,
    player: PlayerId,
    declaration_source: ObjectId,
    declaration_kind: &str,
    include_finish_only: bool,
) -> Option<crate::decisions::context::SelectOptionsContext> {
    let mut decision_maker = crate::decision::AutoPassDecisionMaker;
    let mana_abilities = get_available_mana_abilities(game, player, &mut decision_maker);
    if mana_abilities.is_empty() && !include_finish_only {
        return None;
    }

    let mut options = mana_abilities
        .iter()
        .enumerate()
        .map(|(index, (source, _, description))| {
            crate::decisions::context::SelectableOption::new(
                index,
                format!(
                    "Activate {}: {}",
                    describe_permanent(game, *source),
                    description
                ),
            )
            .with_object(*source)
        })
        .collect::<Vec<_>>();
    options.push(crate::decisions::context::SelectableOption::new(
        options.len(),
        "Finish activating mana abilities",
    ));

    Some(crate::decisions::context::SelectOptionsContext::new(
        player,
        Some(declaration_source),
        format!("Activate mana abilities before paying costs for {declaration_kind}"),
        options,
        1,
        1,
    ))
}

/// Apply one response in the CR 508 attack-cost mana-ability window.
/// Returns `true` when the player closes the window and costs may be paid.
pub(crate) fn apply_attack_mana_ability_window_response(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    player: PlayerId,
    choice: usize,
    decision_maker: &mut impl DecisionMaker,
) -> Result<bool, GameLoopError> {
    apply_declaration_mana_ability_window_response(
        game,
        trigger_queue,
        player,
        choice,
        "attack declaration",
        decision_maker,
    )
}

pub(crate) fn apply_blocker_mana_ability_window_response(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    player: PlayerId,
    choice: usize,
    decision_maker: &mut impl DecisionMaker,
) -> Result<bool, GameLoopError> {
    apply_declaration_mana_ability_window_response(
        game,
        trigger_queue,
        player,
        choice,
        "blocker declaration",
        decision_maker,
    )
}

fn apply_declaration_mana_ability_window_response(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    player: PlayerId,
    choice: usize,
    declaration_kind: &str,
    decision_maker: &mut impl DecisionMaker,
) -> Result<bool, GameLoopError> {
    use crate::special_actions::{SpecialAction, perform_with_mana_activation_outputs};

    let mana_abilities = get_available_mana_abilities(game, player, decision_maker);
    if choice > mana_abilities.len() {
        return Err(GameLoopError::InvalidState(format!(
            "Invalid {declaration_kind} mana-ability window choice: {choice} > {}",
            mana_abilities.len()
        )));
    }
    if choice == mana_abilities.len() {
        return Ok(true);
    }

    let (permanent_id, ability_index, _) = mana_abilities[choice];
    let completed = perform_with_mana_activation_outputs(
        SpecialAction::ActivateManaAbility {
            permanent_id,
            ability_index,
        },
        game,
        player,
        decision_maker,
    )
    .map_err(|err| match err {
        crate::special_actions::ActionError::ExecutionFailure { error, .. } => {
            GameLoopError::ExecutionFailed(error)
        }
        other => GameLoopError::InvalidState(format!(
            "Failed to activate mana ability during {declaration_kind}: {other}"
        )),
    })?;
    try_drain_pending_trigger_events(game, trigger_queue)?;
    queue_special_action_mana_completion_with_outputs(
        game,
        trigger_queue,
        decision_maker,
        completed,
    )?;

    Ok(false)
}

fn collect_available_mana_abilities(
    game: &GameState,
    player: PlayerId,
    mut include: impl FnMut(ObjectId, &crate::ability::Ability) -> bool,
) -> Vec<(ObjectId, usize, String)> {
    use crate::special_actions::can_activate_mana_ability_check_with_view;

    let mut abilities = Vec::new();
    let view = crate::derived_view::DerivedGameView::new(game);
    let simple_mana_analysis = view.simple_battlefield_mana_analysis(player);

    for &perm_id in simple_mana_analysis.mana_source_ids() {
        let Some(perm) = game.object(perm_id) else {
            continue;
        };
        let cached_abilities = view.abilities_rc(perm_id);
        let current_abilities = cached_abilities.as_deref().unwrap_or(&perm.abilities);

        for &ability_index in simple_mana_analysis.mana_ability_indices_for(perm_id) {
            let Some(ability) = current_abilities.get(ability_index) else {
                continue;
            };
            if simple_mana_analysis
                .activatable_indices_for(perm_id)
                .contains(&ability_index)
                || can_activate_mana_ability_check_with_view(
                    game,
                    player,
                    perm_id,
                    ability_index,
                    ability,
                    &view,
                    None,
                )
                .is_ok()
            {
                if !include(perm_id, ability) {
                    continue;
                }
                // A declaration's cost-payment window isn't a time an
                // instant could be cast (CR 602.5d).
                if let crate::ability::AbilityKind::Activated(activated) = &ability.kind
                    && crate::special_actions::activation_restricted_to_instant_timing(activated)
                {
                    continue;
                }
                let desc = describe_mana_ability(game, perm_id, player, &ability.kind);
                abilities.push((perm_id, ability_index, desc));
            }
        }
    }

    abilities
}

/// Describe a mana ability for display.
pub(super) fn describe_mana_ability(
    game: &GameState,
    source: ObjectId,
    controller: PlayerId,
    kind: &crate::ability::AbilityKind,
) -> String {
    use crate::ability::AbilityKind;
    use crate::mana::ManaSymbol;

    if let AbilityKind::Activated(mana_ability) = kind
        && mana_ability.is_runtime_mana_ability(game, source, controller)
    {
        let mana_strs: Vec<&str> = mana_ability
            .inferred_mana_symbols(game, source, controller)
            .iter()
            .map(|m| match m {
                ManaSymbol::White => "{W}",
                ManaSymbol::Blue => "{U}",
                ManaSymbol::Black => "{B}",
                ManaSymbol::Red => "{R}",
                ManaSymbol::Green => "{G}",
                ManaSymbol::Colorless => "{C}",
                _ => "mana",
            })
            .collect();
        if mana_strs.is_empty() {
            "Add mana".to_string()
        } else {
            format!("Add {}", mana_strs.join(""))
        }
    } else {
        "Add mana".to_string()
    }
}

/// Describe a permanent for display.
pub(super) fn describe_permanent(game: &GameState, id: ObjectId) -> String {
    game.object(id)
        .map(|obj| obj.name.to_string())
        .unwrap_or_else(|| "Unknown".to_string())
}

/// Get legal sacrifice targets for a filter.
pub(super) fn get_legal_sacrifice_targets(
    game: &GameState,
    player: PlayerId,
    source: ObjectId,
    filter: &ObjectFilter,
    reason: crate::costs::PaymentReason,
) -> Vec<ObjectId> {
    let ctx = game.filter_context_for(player, Some(source));
    game.battlefield
        .iter()
        .copied()
        .filter(|&id| {
            game.object(id).is_some_and(|obj| {
                filter.matches(obj, &ctx, game)
                    && game.can_be_sacrificed(id)
                    && (!reason.is_cast_or_ability_payment()
                        || !game.player_cant_sacrifice_object_to_cast_or_activate(player, id))
            })
        })
        .collect()
}

/// Get legal cards in hand that can be discarded for a cost.
pub(super) fn get_legal_discard_cards(
    game: &GameState,
    player: PlayerId,
    source: ObjectId,
    filter: &crate::filter::ObjectFilter,
) -> Vec<ObjectId> {
    crate::costs::legal_discard_cost_cards(game, player, source, filter)
}

/// Get legal cards in hand that can be exiled for a cost.
pub(super) fn get_legal_exile_from_hand_cards(
    game: &GameState,
    player: PlayerId,
    source: ObjectId,
    color_filter: Option<crate::color::ColorSet>,
) -> Vec<ObjectId> {
    game.player(player)
        .map(|p| {
            p.hand
                .iter()
                .copied()
                .filter(|&card_id| {
                    if card_id == source {
                        return false;
                    }
                    // A hidden placeholder's color is unknown on this peer;
                    // it stays payable and is checked once opened.
                    if color_filter.is_some() && game.is_hidden_card_placeholder(card_id) {
                        return true;
                    }
                    match color_filter {
                        Some(required_colors) => game.current_colors(card_id).is_some_and(|colors| {
                            !colors.intersection(required_colors).is_empty()
                        }),
                        None => game.object(card_id).is_some(),
                    }
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Get legal cards in graveyard that can be exiled for a cost.
pub(super) fn get_legal_exile_from_graveyard_cards(
    game: &GameState,
    player: PlayerId,
    card_type: Option<crate::types::CardType>,
) -> Vec<ObjectId> {
    game.player(player)
        .map(|p| {
            p.graveyard
                .iter()
                .copied()
                .filter(|&card_id| {
                    if let Some(ct) = card_type {
                        game.object(card_id)
                            .is_some_and(|obj| obj.has_card_type(ct))
                    } else {
                        true
                    }
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Get legal cards in hand that can be revealed for a cost.
pub(super) fn get_legal_reveal_from_hand_cards(
    game: &GameState,
    player: PlayerId,
    source: ObjectId,
    card_type: Option<crate::types::CardType>,
    color_filter: Option<crate::color::ColorSet>,
) -> Vec<ObjectId> {
    crate::effects::cards::legal_reveal_from_hand_cards(
        game,
        player,
        source,
        card_type,
        color_filter,
    )
}

/// Get legal permanents that can be returned to hand for a cost.
pub(super) fn get_legal_return_to_hand_targets(
    game: &GameState,
    player: PlayerId,
    source: ObjectId,
    filter: &ObjectFilter,
) -> Vec<ObjectId> {
    let ctx = game.filter_context_for(player, Some(source));
    game.battlefield
        .iter()
        .copied()
        .filter(|&id| {
            game.object(id)
                .is_some_and(|obj| filter.matches(obj, &ctx, game))
        })
        .collect()
}

pub(super) fn get_legal_cost_choice_objects(
    game: &GameState,
    player: PlayerId,
    source: ObjectId,
    filter: &ObjectFilter,
    zone: Zone,
    top_only: bool,
) -> Vec<ObjectId> {
    let ctx = game.filter_context_for(player, Some(source));

    let ids: Vec<ObjectId> = match zone {
        Zone::Battlefield => game.battlefield.to_vec(),
        Zone::Hand => game
            .player(player)
            .map(|p| p.hand.to_vec())
            .unwrap_or_default(),
        // "The top card of your graveyard" names the player's own ordered
        // graveyard; any other graveyard choice may use every graveyard the
        // filter's owner restriction admits ("a Fungus card from a
        // graveyard", Thelon of Havenwood).
        Zone::Graveyard if top_only => game
            .player(player)
            .map_or_else(Vec::new, |p| p.graveyard.iter().rev().copied().collect()),
        Zone::Graveyard => game
            .players
            .iter()
            .flat_map(|p| p.graveyard.iter().copied())
            .collect(),
        Zone::Exile => game.exile.to_vec(),
        // Spells on the stack ("exile a spell", "return a spell you control").
        Zone::Stack => game.objects_in_zone(Zone::Stack),
        _ => Vec::new(),
    };

    // Hidden hand placeholders stay choosable when the filter depends on
    // identities this peer cannot see (see `game_state::hidden_hand_choices`).
    let placeholders = if zone == Zone::Hand
        && game.hand_choice_depends_on_hidden_identity(filter, ids.iter().copied())
    {
        game.hidden_hand_placeholder_candidates(filter, &ctx, ids.iter().copied())
    } else {
        Vec::new()
    };
    let mut candidates = ids
        .into_iter()
        .filter(|&id| {
            game.object(id).is_some_and(|obj| {
                if filter.other && obj.id == source {
                    return false;
                }
                placeholders.contains(&id) || filter.matches(obj, &ctx, game)
            })
        })
        .collect::<Vec<_>>();
    if top_only {
        candidates.truncate(1);
    }
    candidates
}

pub(super) fn card_cost_choice_description_and_candidates(
    game: &GameState,
    player: PlayerId,
    source: ObjectId,
    card_choice_cost: &ActivationCardCostChoice,
    already_chosen: &[ObjectId],
) -> (String, Vec<ObjectId>) {
    let (description, mut candidates) = match card_choice_cost {
        ActivationCardCostChoice::Discard {
            filter,
            description,
            ..
        } => (
            format!("Choose a card to discard: {}", description),
            get_legal_discard_cards(game, player, source, filter),
        ),
        ActivationCardCostChoice::ExileFromHand {
            color_filter,
            description,
            ..
        } => (
            format!("Choose a card to exile: {}", description),
            get_legal_exile_from_hand_cards(game, player, source, *color_filter),
        ),
        ActivationCardCostChoice::ExileFromGraveyard {
            card_type,
            description,
            ..
        } => (
            format!(
                "Choose a card to exile from your graveyard: {}",
                description
            ),
            get_legal_exile_from_graveyard_cards(game, player, *card_type),
        ),
        ActivationCardCostChoice::ExileChosenObject {
            filter,
            zone,
            top_only,
            description,
            ..
        } => (
            format!("Choose an object to exile: {}", description),
            get_legal_cost_choice_objects(game, player, source, filter, *zone, *top_only),
        ),
        ActivationCardCostChoice::RevealFromHand {
            card_type,
            color_filter,
            description,
            ..
        } => (
            format!("Choose a card to reveal: {}", description),
            get_legal_reveal_from_hand_cards(game, player, source, *card_type, *color_filter),
        ),
        ActivationCardCostChoice::ReturnToHand {
            filter,
            description,
            ..
        } => (
            format!("Choose a permanent to return: {}", description),
            get_legal_return_to_hand_targets(game, player, source, filter),
        ),
        ActivationCardCostChoice::MoveChosenObjectToZone {
            filter,
            source_zone,
            destination_zone,
            description,
            ..
        } => (
            format!(
                "Choose an object to move to {}: {}",
                destination_zone, description
            ),
            get_legal_cost_choice_objects(game, player, source, filter, *source_zone, false),
        ),
    };
    candidates.retain(|id| !already_chosen.contains(id));
    (description, candidates)
}

pub(crate) fn card_cost_choice_reveal_policy(
    card_choice_cost: &ActivationCardCostChoice,
) -> crate::decisions::context::SelectionRevealPolicy {
    use crate::decisions::context::SelectionRevealPolicy;

    match card_choice_cost {
        // CR 406.4: choosing the cost resource must not open a face-down
        // exile pile. The actual move/payment owns disclosure, not this menu.
        ActivationCardCostChoice::MoveChosenObjectToZone { source_zone: Zone::Exile, .. } => SelectionRevealPolicy::None,

        ActivationCardCostChoice::Discard { .. }
        | ActivationCardCostChoice::ExileFromHand { .. }
        | ActivationCardCostChoice::ExileFromGraveyard { .. }
        | ActivationCardCostChoice::ExileChosenObject { .. }
        | ActivationCardCostChoice::RevealFromHand { .. } => SelectionRevealPolicy::Public,
        ActivationCardCostChoice::MoveChosenObjectToZone {
            destination_zone, ..
        } if !destination_zone.is_hidden() => SelectionRevealPolicy::Public,
        _ => SelectionRevealPolicy::None,
    }
}

fn filter_names_source_object(game: &GameState, source: ObjectId, filter: &ObjectFilter) -> bool {
    if filter.specific == Some(source) {
        return true;
    }

    let Some(source_name) = game.object(source).map(|object| object.name.as_str()) else {
        return false;
    };

    filter
        .name
        .as_deref()
        .is_some_and(|name| name.eq_ignore_ascii_case(source_name))
}

fn deterministic_named_source_cost(
    game: &GameState,
    source: ObjectId,
    filter: &ObjectFilter,
    description: &str,
    legal_objects: &[ObjectId],
) -> bool {
    if legal_objects.len() != 1 || legal_objects[0] != source {
        return false;
    }

    if filter_names_source_object(game, source, filter) {
        return true;
    }

    let Some(source_name) = game.object(source).map(|object| object.name.as_str()) else {
        return false;
    };
    description
        .to_ascii_lowercase()
        .contains(&source_name.to_ascii_lowercase())
}

fn deterministic_named_source_card_cost(
    game: &GameState,
    source: ObjectId,
    card_choice_cost: &ActivationCardCostChoice,
    legal_objects: &[ObjectId],
) -> bool {
    match card_choice_cost {
        ActivationCardCostChoice::ExileChosenObject {
            filter,
            description,
            ..
        }
        | ActivationCardCostChoice::ReturnToHand {
            filter,
            description,
            ..
        }
        | ActivationCardCostChoice::MoveChosenObjectToZone {
            filter,
            description,
            ..
        } => deterministic_named_source_cost(game, source, filter, description, legal_objects),
        ActivationCardCostChoice::Discard { .. }
        | ActivationCardCostChoice::ExileFromHand { .. }
        | ActivationCardCostChoice::ExileFromGraveyard { .. }
        | ActivationCardCostChoice::RevealFromHand { .. } => false,
    }
}

fn freeze_target_aggregate_cost(
    effect: &crate::effect::Effect,
    game: &GameState,
    targets: &[Target],
) -> Option<crate::effect::Effect> {
    if let Some(evidence) = effect.downcast_ref::<crate::effects::CollectEvidenceEffect>() {
        let crate::effect::Value::AnnouncedTargetTotal(metric) = evidence.amount.unhinted() else {
            return None;
        };
        let ids: std::collections::HashSet<_> = targets.iter().filter_map(|target| match target {
            Target::Object(id) => Some(*id),
            Target::Player(_) => None,
        }).collect();
        let mut frozen = evidence.clone();
        frozen.amount = crate::effect::Value::Fixed(
            crate::targeting::aggregate_object_set_value(game, ids, *metric),
        );
        return Some(crate::effect::Effect::new(frozen));
    }
    if let Some(choose) = effect.downcast_ref::<crate::effects::ChooseObjectsEffect>() {
        let constraint = choose.aggregate_constraint.as_ref()?;
        let crate::effect::Value::AnnouncedTargetTotal(metric) =
            constraint.minimum.as_ref()?.unhinted()
        else {
            return None;
        };
        let ids: std::collections::HashSet<_> = targets
            .iter()
            .filter_map(|target| match target {
                Target::Object(id) => Some(*id),
                Target::Player(_) => None,
            })
            .collect();
        let amount = crate::targeting::aggregate_object_set_value(game, ids, *metric);
        let mut frozen = choose.clone();
        frozen.aggregate_constraint.as_mut().unwrap().minimum =
            Some(crate::effect::Value::Fixed(amount));
        return Some(crate::effect::Effect::new(frozen));
    }
    if let Some(wrapper) = effect.downcast_ref::<crate::effects::WithIdEffect>() {
        let mut frozen = wrapper.clone();
        frozen.effect = Box::new(freeze_target_aggregate_cost(
            &wrapper.effect,
            game,
            targets,
        )?);
        return Some(crate::effect::Effect::new(frozen));
    }
    if let Some(wrapper) = effect.downcast_ref::<crate::effects::TaggedEffect>() {
        let mut frozen = wrapper.clone();
        frozen.effect = Box::new(freeze_target_aggregate_cost(
            &wrapper.effect,
            game,
            targets,
        )?);
        return Some(crate::effect::Effect::new(frozen));
    }
    None
}

pub(super) fn collect_spell_cost_steps(
    game: &GameState,
    spell_id: ObjectId,
    caster: PlayerId,
    casting_method: &CastingMethod,
    optional_costs_paid: &OptionalCostsPaid,
    splice_costs: &[crate::cost::TotalCost],
    chosen_modes: Option<&[usize]>,
    chosen_target_count: usize,
    from_zone: Zone,
) -> Vec<ActivationCostStep> {
    let mut cost_steps = Vec::new();
    let extend_non_mana = |out: &mut Vec<ActivationCostStep>, total: &crate::cost::TotalCost| {
        let non_mana_components: Vec<_> = total
            .costs()
            .iter()
            .filter(|component| component.mana_cost_ref().is_none())
            .cloned()
            .collect();
        append_activation_cost_steps_from_components(&non_mana_components, out);
    };

    if let Some(obj) = game.object(spell_id) {
        let alternative_additional_cost = match casting_method.without_exact_permission() {
            CastingMethod::ExactPermission { .. } => {
                game.record_token_resource_failure(
                    &crate::effects::ExecutionError::IncompleteEvidence(
                        "nested exact permission has no casting costs".into(),
                    ),
                );
                crate::cost::TotalCost::free()
            }
            CastingMethod::AlternativePrice { .. } => crate::cost::TotalCost::from_costs(
                non_mana_costs_for_casting_method(game, caster, obj, casting_method),
            ),
            CastingMethod::Normal => obj
                .cast_alternative_method
                .as_ref()
                .and_then(|method| method.total_cost())
                .cloned()
                .unwrap_or_else(crate::cost::TotalCost::free),
            CastingMethod::FaceDown | CastingMethod::FaceDownPlayFrom { .. } => {
                crate::cost::TotalCost::free()
            }
            CastingMethod::SplitOtherHalf | CastingMethod::Fuse => crate::cost::TotalCost::free(),
            CastingMethod::Alternative(idx) => obj
                .alternative_casts
                .get(*idx)
                .and_then(|method| method.total_cost())
                .cloned()
                .unwrap_or_else(crate::cost::TotalCost::free),
            CastingMethod::GrantedEscape { .. } => crate::cost::TotalCost::free(),
            CastingMethod::GrantedFlashback => crate::cost::TotalCost::free(),
            CastingMethod::PlayFrom {
                use_alternative: None,
                ..
            }
            | CastingMethod::SplitOtherHalfPlayFrom {
                use_alternative: None,
                ..
            } => crate::cost::TotalCost::free(),
            CastingMethod::PlayFrom {
                use_alternative: Some(idx),
                zone,
                ..
            }
            | CastingMethod::SplitOtherHalfPlayFrom {
                use_alternative: Some(idx),
                zone,
                ..
            } => crate::decision::resolve_play_from_alternative_method(
                game, caster, obj, *zone, *idx,
            )
            .or_else(|| obj.cast_alternative_method_owned())
            .and_then(|method| method.total_cost().cloned())
            .unwrap_or_else(crate::cost::TotalCost::free),
        };

        let method_specific_additional_cost = match casting_method.without_exact_permission() {
            CastingMethod::AlternativePrice { .. } | CastingMethod::ExactPermission { .. } => {
                crate::cost::TotalCost::free()
            }
            CastingMethod::Normal => obj
                .cast_alternative_method
                .as_ref()
                .and_then(|method| method.additional_cost())
                .cloned()
                .unwrap_or_else(crate::cost::TotalCost::free),
            CastingMethod::Alternative(idx) => obj
                .alternative_casts
                .get(*idx)
                .or(obj.cast_alternative_method.as_deref())
                .and_then(|method| method.additional_cost())
                .cloned()
                .unwrap_or_else(crate::cost::TotalCost::free),
            CastingMethod::GrantedEscape { exile_count, .. } => crate::cost::TotalCost::from_cost(
                crate::costs::Cost::exile_from_graveyard(*exile_count, None),
            ),
            CastingMethod::PlayFrom {
                use_alternative: Some(idx),
                zone,
                ..
            }
            | CastingMethod::SplitOtherHalfPlayFrom {
                use_alternative: Some(idx),
                zone,
                ..
            } => crate::decision::resolve_play_from_alternative_method(
                game, caster, obj, *zone, *idx,
            )
            .or_else(|| obj.cast_alternative_method_owned())
            .and_then(|method| method.additional_cost().cloned())
            .unwrap_or_else(crate::cost::TotalCost::free),
            CastingMethod::FaceDown
            | CastingMethod::FaceDownPlayFrom { .. }
            | CastingMethod::SplitOtherHalf
            | CastingMethod::Fuse
            | CastingMethod::GrantedFlashback
            | CastingMethod::PlayFrom {
                use_alternative: None,
                ..
            }
            | CastingMethod::SplitOtherHalfPlayFrom {
                use_alternative: None,
                ..
            } => crate::cost::TotalCost::free(),
        };

        extend_non_mana(&mut cost_steps, &alternative_additional_cost);
        // Escape can exile cards just discarded or sacrificed for the spell.
        let escape = matches!(casting_method.without_exact_permission(), CastingMethod::GrantedEscape { .. })
            || matches!(obj.cast_alternative_method.as_deref(), Some(crate::alternative_cast::AlternativeCastingMethod::Escape { .. }));
        if !escape {
            extend_non_mana(&mut cost_steps, &method_specific_additional_cost);
        }
        extend_non_mana(&mut cost_steps, &obj.additional_cost);
        if let Some(receipt) = &obj.cast_play_permission {
            append_activation_cost_steps_from_components(&receipt.additional_costs, &mut cost_steps);
        }
        if escape {
            extend_non_mana(&mut cost_steps, &method_specific_additional_cost);
        }
        for (idx, optional_cost) in obj.optional_costs.iter().enumerate() {
            let times = optional_costs_paid.times_paid(idx);
            for occurrence in 0..times {
                let first = cost_steps.len();
                extend_non_mana(
                    &mut cost_steps,
                    crate::cost::optional_cost_payment_branch(
                        &optional_cost.cost,
                        optional_costs_paid.payment_branch_choice(idx,occurrence),
                    ),
                );
                if !optional_cost.repeatable && optional_cost.kind == crate::cost::OptionalCostKind::Additional
                    && let Some(keyword)=optional_cost.reference.custom_keyword.as_deref()
                {
                    fn taps(effect:&crate::effect::Effect)->usize {
                        if effect.downcast_ref::<crate::effects::TapEffect>().is_some(){return 1;}
                        let mut count=0;effect.0.visit_child_effects(&mut |child|count+=taps(child));count
                    }
                    let tap_count=cost_steps[first..].iter().map(|step|match step{
                        ActivationCostStep::Cost(cost)=>cost.effect_ref().map_or(0,taps),_=>0,
                    }).sum::<usize>();
                    if tap_count==1 {
                        for step in &mut cost_steps[first..] {
                            if let ActivationCostStep::Cost(cost)=step
                                && let Some(effect)=cost.effect_ref()
                                && taps(effect)==1 {
                                *cost=crate::costs::Cost::effect(crate::effects::TaggedEffect{
                                    tag:ironsmith_core::tag::additional_cost_tap_instance(&optional_cost.reference,keyword),effect:Box::new(effect.clone()),outcome_only:true,action:Some(ironsmith_core::PriorEffectAction::Tapped),
                                });
                            }
                        }
                    }
                }
                for step in &mut cost_steps[first..] {
                    if let ActivationCostStep::Sacrifice { optional_cost_origin, .. } = step {
                        *optional_cost_origin = Some(optional_cost.cost_ref());
                    }
                }
            }
        }
        for splice_cost in splice_costs {
            extend_non_mana(&mut cost_steps, splice_cost);
        }
        if let Some(escalate_cost) = spell_escalate_cost(obj) {
            for _ in 0..chosen_modes
                .map(|modes| modes.len().saturating_sub(1))
                .unwrap_or(0)
            {
                extend_non_mana(&mut cost_steps, escalate_cost);
            }
        }
        let life_per_target = obj
            .abilities
            .iter()
            .filter(|ability| ability.functions_in(&obj.zone))
            .filter_map(|ability| match &ability.kind {
                crate::ability::AbilityKind::Static(static_ability) => {
                    static_ability.additional_life_cost_per_target()
                }
                _ => None,
            })
            .fold(0u32, u32::saturating_add);
        let total_life = life_per_target.saturating_mul(chosen_target_count as u32);
        if total_life > 0 {
            append_activation_cost_steps_from_components(
                &[crate::costs::Cost::life(total_life)],
                &mut cost_steps,
            );
        }
        let commander_tax_life =
            crate::decision::commander_tax_life_payment_amount(game, obj, from_zone);
        if commander_tax_life > 0 {
            append_activation_cost_steps_from_components(
                &[crate::costs::Cost::life(commander_tax_life)],
                &mut cost_steps,
            );
        }
    }

    cost_steps
}

pub(super) fn describe_cost_component(cost: &crate::costs::Cost) -> String {
    if cost.requires_tap() {
        return "Tap this permanent".to_string();
    }
    if cost.requires_untap() {
        return "Untap this permanent".to_string();
    }

    if let Some(action) = cost.effect_ref().map(crate::cost::payment_action) {
        if let Some(description) = action.0.cost_description() {
            return description;
        }
        if let Some(sacrifice) = action.downcast_ref::<ironsmith_core::SacrificePlayerEffect>()
            && matches!(&sacrifice.count, crate::effect::Value::Count(filter) if filter == &sacrifice.filter)
        {
            return format!(
                "Sacrifice all {}",
                crate::runtime_display::pluralize_noun_phrase_for_trigger(
                    &sacrifice.filter.description(),
                )
            );
        }
    }
    let display = cost.display();
    if !display.trim().is_empty() {
        display
    } else {
        cost.processing_mode().display()
    }
}

pub(super) fn describe_pending_cost_step(step: &ActivationCostStep) -> String {
    match step {
        ActivationCostStep::Cost(cost) => describe_cost_component(cost),
        ActivationCostStep::Sacrifice { description, .. } => description.clone(),
        ActivationCostStep::CardChoice(choice) => match choice {
            ActivationCardCostChoice::Discard { description, .. }
            | ActivationCardCostChoice::ExileFromHand { description, .. }
            | ActivationCardCostChoice::ExileFromGraveyard { description, .. }
            | ActivationCardCostChoice::ExileChosenObject { description, .. }
            | ActivationCardCostChoice::RevealFromHand { description, .. }
            | ActivationCardCostChoice::ReturnToHand { description, .. }
            | ActivationCardCostChoice::MoveChosenObjectToZone { description, .. } => {
                description.clone()
            }
        },
    }
}

/// A component without a separate staged payment prompt. This does not
/// imply that it commutes with the other components of a spell's cost.
pub(super) fn is_atomic_cost_step(step: &ActivationCostStep) -> bool {
    match step {
        ActivationCostStep::Cost(cost) => {
            // Counter removal spread "from among" permanents reports an
            // immediate processing mode but stages its own distribution
            // prompt, so it is not atomic.
            remove_any_counters_among_effect(cost).is_none()
                && !cost.processing_mode().needs_player_choice()
        }
        ActivationCostStep::Sacrifice { .. } | ActivationCostStep::CardChoice(_) => false,
    }
}

/// Whether paying this step removes the source from its zone (sacrifice,
/// exile or return "this"). Such a step must not be auto-paid ahead of other
/// remaining steps: those may still need the source (for example "remove ten
/// oil counters from this", The Filigree Sylex), and the printed order puts
/// them first.
fn cost_step_moves_source(step: &ActivationCostStep) -> bool {
    let ActivationCostStep::Cost(cost) = step else {
        return false;
    };
    if cost.is_sacrifice_self() {
        return true;
    }
    let Some(mut effect) = cost.effect_ref() else {
        return false;
    };
    while let Some(inner) = effect.transparent_child_effect() {
        effect = inner;
    }
    let is_source =
        |spec: &crate::target::ChooseSpec| matches!(spec.base(), crate::target::ChooseSpec::Source);
    effect.0.is_sacrifice_source_cost()
        || effect
            .downcast_ref::<crate::effects::SacrificeTargetEffect>()
            .is_some_and(|effect| is_source(&effect.target))
        || effect
            .downcast_ref::<crate::effects::ExileEffect>()
            .is_some_and(|effect| is_source(&effect.spec))
        || effect
            .downcast_ref::<crate::effects::ReturnToHandEffect>()
            .is_some_and(|effect| is_source(&effect.spec))
        || effect
            .downcast_ref::<crate::effects::MoveToZoneEffect>()
            .is_some_and(|effect| is_source(&effect.target))
}

/// The next remaining cost step that needs no player input and can be paid
/// immediately. A step that removes the source waits until every other step
/// has been paid.
pub(super) fn next_atomic_cost_step_index(steps: &[ActivationCostStep]) -> Option<usize> {
    let others_remain = |index: usize| {
        steps
            .iter()
            .enumerate()
            .any(|(other, step)| other != index && !cost_step_moves_source(step))
    };
    steps.iter().enumerate().position(|(index, step)| {
        is_atomic_cost_step(step) && (!cost_step_moves_source(step) || !others_remain(index))
    })
}

pub(super) fn delve_cost_step() -> ActivationCostStep {
    ActivationCostStep::CardChoice(ActivationCardCostChoice::ExileFromGraveyard {
        cost: crate::costs::Cost::exile_from_graveyard(1, None),
        card_type: None,
        description: "Delve — exile a card to pay {1}".to_string(),
        generic_mana_reduction: 1,
    })
}

pub(super) fn delve_generic_reduction(step: &ActivationCostStep) -> u32 {
    match step {
        ActivationCostStep::CardChoice(ActivationCardCostChoice::ExileFromGraveyard {
            generic_mana_reduction,
            ..
        }) => *generic_mana_reduction,
        _ => 0,
    }
}

pub(super) fn spell_stage_after_targets(pending: &PendingCast) -> CastStage {
    if !pending.remaining_cost_steps.is_empty() || pending.mana_cost_to_pay.is_some() {
        CastStage::ChoosingNextCost
    } else {
        CastStage::ReadyToFinalize
    }
}

pub(super) fn activation_stage_after_targets(pending: &PendingActivation) -> ActivationStage {
    if !pending.pending_target_distributions.is_empty() {
        ActivationStage::ChoosingDistribution
    } else if !pending.optional_reduction_ready {
        ActivationStage::ChoosingCostReduction
    } else if !pending.remaining_cost_steps.is_empty() || pending.mana_cost_to_pay.is_some() {
        ActivationStage::ChoosingNextCost
    } else {
        ActivationStage::ReadyToFinalize
    }
}

pub(super) fn append_target_distribution_requirements(
    game: &GameState,
    source: ObjectId,
    player: PlayerId,
    x_value: Option<u32>,
    // CR 601.2b precedes 601.2d: an announced kicker can change the amount
    // being divided ("If this spell was kicked, ... instead").
    optional_costs_paid: Option<&crate::cost::OptionalCostsPaid>,
    tagged_objects: &std::collections::HashMap<crate::tag::TagKey, Vec<ObjectSnapshot>>,
    all_targets: &[Target],
    all_assignments: &[crate::game_state::TargetAssignment],
    requirements: &[TargetRequirement],
    new_assignments: &[crate::game_state::TargetAssignment],
    pending: &mut std::collections::VecDeque<PendingTargetDistribution>,
) -> Result<(), GameLoopError> {
    let resolved_targets = all_targets
        .iter()
        .map(|target| match target {
            Target::Object(id) => crate::effects::ResolvedTarget::Object(*id),
            Target::Player(id) => crate::effects::ResolvedTarget::Player(*id),
        })
        .collect::<Vec<_>>();
    let mut decision_maker = crate::decision::SelectFirstDecisionMaker;
    let mut ctx = crate::effects::ExecutionContext::new(source, player, &mut decision_maker)
        .with_targets(resolved_targets)
        .with_target_assignments(all_assignments.to_vec())
        .with_tagged_objects(tagged_objects.clone());
    ctx.x_value = x_value;
    if let Some(paid) = optional_costs_paid {
        ctx.optional_costs_paid = paid.clone();
    }

    for (requirement, assignment) in requirements.iter().zip(new_assignments) {
        let Some(value) = requirement.distribution_value.as_ref() else {
            continue;
        };
        let targets = all_targets
            .get(assignment.range.clone())
            .ok_or_else(|| {
                GameLoopError::InvalidState(
                    "distribution target assignment is outside the chosen target list".to_string(),
                )
            })?
            .to_vec();
        if targets.is_empty() {
            continue;
        }
        // This is the announcement itself. Read the expression now, before
        // paying costs, and retain the resulting shares for resolution.
        let amount = if value.has_surface_hint(ironsmith_core::ValueSurfaceHint::AsYouActivateThisAbility) {
            value.unhinted()
        } else {
            value
        };
        let total = crate::effects::helpers::resolve_value(game, amount, &ctx)
            .map_err(|error| {
                GameLoopError::InvalidState(format!(
                    "cannot resolve announced distribution amount: {error}"
                ))
            })?
            .max(0) as u32;
        let required_minimum = requirement
            .distribution_min_per_target
            .saturating_mul(targets.len() as u32);
        if total < required_minimum {
            return Err(GameLoopError::ActionCancelled(format!(
                "cannot divide {total} with at least {} assigned to each of {} targets",
                requirement.distribution_min_per_target,
                targets.len()
            )));
        }
        pending.push_back(PendingTargetDistribution {
            spec: requirement.spec.clone(),
            range: assignment.range.clone(),
            total,
            targets,
            min_per_target: requirement.distribution_min_per_target,
        });
    }
    Ok(())
}

pub(super) fn target_distribution_context(
    game: &GameState,
    player: PlayerId,
    source: ObjectId,
    pending: &PendingTargetDistribution,
) -> crate::decisions::context::DistributeContext {
    let targets = pending
        .targets
        .iter()
        .map(|target| crate::decisions::context::DistributeTarget {
            target: *target,
            name: match target {
                Target::Object(id) => game
                    .object(*id)
                    .map(|object| object.name.to_string())
                    .unwrap_or_else(|| format!("Object #{}", id.0)),
                Target::Player(id) => format!("Player {}", id.index() + 1),
            },
        })
        .collect();
    crate::decisions::context::DistributeContext::new(
        player,
        Some(source),
        format!("Divide {} among the chosen targets", pending.total),
        pending.total,
        targets,
        pending.min_per_target,
    )
}

pub(super) fn normalized_target_distribution(
    requirement: &PendingTargetDistribution,
    response: &[(Target, u32)],
) -> Result<Vec<(Target, u32)>, GameLoopError> {
    let mut amounts = std::collections::HashMap::new();
    for (target, amount) in response {
        if !requirement.targets.contains(target)
            || *amount < requirement.min_per_target
            || amounts.insert(*target, *amount).is_some()
        {
            return Err(GameLoopError::ActionCancelled(
                "announced distribution contains an invalid target, amount, or duplicate"
                    .to_string(),
            ));
        }
    }
    if amounts.len() != requirement.targets.len()
        || amounts.values().copied().sum::<u32>() != requirement.total
    {
        return Err(GameLoopError::ActionCancelled(format!(
            "announced distribution must assign exactly {} among every chosen target",
            requirement.total
        )));
    }
    Ok(requirement
        .targets
        .iter()
        .map(|target| (*target, amounts[target]))
        .collect())
}

pub(super) fn continue_cast_target_distributions_or_mana_payment(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    state: &mut PriorityLoopState,
    mut pending: PendingCast,
    decision_maker: &mut impl DecisionMaker,
) -> Result<GameProgress, GameLoopError> {
    if let Some(requirement) = pending.pending_target_distributions.front() {
        pending.stage = CastStage::ChoosingDistribution;
        let ctx = target_distribution_context(game, pending.caster, pending.spell_id, requirement);
        state.pending_cast = Some(pending);
        return Ok(GameProgress::NeedsDecisionCtx(
            crate::decisions::context::DecisionContext::Distribute(ctx),
        ));
    }
    let targets = pending.chosen_targets.clone();
    continue_to_mana_payment(game, trigger_queue, state, pending, targets, decision_maker)
}

pub(super) fn apply_target_distribution_response(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    state: &mut PriorityLoopState,
    response: &[(Target, u32)],
    decision_maker: &mut impl DecisionMaker,
) -> Result<GameProgress, GameLoopError> {
    if let Some(mut pending) = state.pending_cast.take() {
        if pending.stage != CastStage::ChoosingDistribution {
            state.pending_cast = Some(pending);
        } else {
            let requirement = pending
                .pending_target_distributions
                .front()
                .cloned()
                .ok_or_else(|| {
                    GameLoopError::InvalidState(
                        "spell distribution stage has no pending requirement".to_string(),
                    )
                })?;
            let allocations = match normalized_target_distribution(&requirement, response) {
                Ok(allocations) => allocations,
                Err(error) => {
                    state.rollback_action(game);
                    return Err(error);
                }
            };
            pending.pending_target_distributions.pop_front();
            pending
                .target_distributions
                .push(crate::game_state::TargetDistribution {
                    spec: requirement.spec,
                    range: requirement.range,
                    allocations,
                });
            return continue_cast_target_distributions_or_mana_payment(
                game,
                trigger_queue,
                state,
                pending,
                decision_maker,
            );
        }
    }

    let mut pending = state.pending_activation.take().ok_or_else(|| {
        GameLoopError::InvalidState("No pending spell or activation distribution".to_string())
    })?;
    if pending.stage != ActivationStage::ChoosingDistribution {
        state.pending_activation = Some(pending);
        return Err(GameLoopError::InvalidState(
            "distribution response outside an announcement distribution stage".to_string(),
        ));
    }
    let requirement = pending
        .pending_target_distributions
        .front()
        .cloned()
        .ok_or_else(|| {
            GameLoopError::InvalidState(
                "activation distribution stage has no pending requirement".to_string(),
            )
        })?;
    let allocations = match normalized_target_distribution(&requirement, response) {
        Ok(allocations) => allocations,
        Err(error) => {
            state.rollback_action(game);
            return Err(error);
        }
    };
    pending.pending_target_distributions.pop_front();
    pending
        .target_distributions
        .push(crate::game_state::TargetDistribution {
            spec: requirement.spec,
            range: requirement.range,
            allocations,
        });
    pending.stage = activation_stage_after_targets(&pending);
    continue_activation(game, trigger_queue, state, pending, decision_maker)
}

// A choice and the action consuming its tag form one payment. Keep the
// two steps adjacent, including when a later cost is selected first.
pub(super) fn spell_cost_pair(steps: &[ActivationCostStep]) -> bool {
    matches!(steps, [ActivationCostStep::Cost(first), ActivationCostStep::Cost(second), ..]
        if crate::cost::cost_object_choice(first).is_some_and(|choice|
            crate::cost::cost_consumed_choice_tag(second).as_ref() == Some(&choice.tag)))
}

pub(super) fn spell_cost_indices(steps: &[ActivationCostStep]) -> Vec<usize> {
    (0..steps.len())
        .filter(|&i| i == 0 || !spell_cost_pair(&steps[i - 1..]))
        .collect()
}

pub(super) fn build_next_cost_context<'a>(
    player: PlayerId,
    source: ObjectId,
    source_name: String,
    mana_cost: Option<&crate::mana::ManaCost>,
    mana_option_legal: bool,
    remaining_cost_steps: impl IntoIterator<Item = &'a ActivationCostStep>,
) -> crate::decisions::context::SelectOptionsContext {
    let mut options = Vec::new();
    let mut next_index = 0usize;

    if let Some(cost) = mana_cost {
        options.push(crate::decisions::context::SelectableOption::with_legality(
            next_index,
            format!("Mana: {}", format_mana_cost_simple(cost)),
            mana_option_legal,
        ));
        next_index += 1;
    }

    for step in remaining_cost_steps {
        options.push(crate::decisions::context::SelectableOption::new(
            next_index,
            describe_pending_cost_step(step),
        ));
        next_index += 1;
    }

    crate::decisions::context::SelectOptionsContext::new(
        player,
        Some(source),
        format!("Choose the next cost to pay for {}", source_name),
        options,
        1,
        1,
    )
    .with_context_text(
        "Choose which component of the total cost to pay next.",
    )
}

pub(super) fn activation_stage_after_announcements(pending: &PendingActivation) -> ActivationStage {
    if !pending.cost_references_ready {
        return ActivationStage::ChoosingCostReferences;
    }
    if !pending.remaining_requirements.is_empty() {
        ActivationStage::ChoosingTargets
    } else {
        activation_stage_after_targets(pending)
    }
}

fn observed_counter_removal_among_cost(cost: &crate::costs::Cost) -> bool {
    cost.effect_ref()
        .and_then(|effect| effect.downcast_ref::<crate::effects::WithIdEffect>())
        .is_some_and(|observed| {
            observed
                .effect
                .downcast_ref::<crate::effects::RemoveAnyCountersAmongEffect>()
                .is_some()
        })
}

pub(super) fn remove_any_counters_among_effect(
    cost: &crate::costs::Cost,
) -> Option<&crate::effects::RemoveAnyCountersAmongEffect> {
    cost.effect_ref()?
        .downcast_ref::<crate::effects::RemoveAnyCountersAmongEffect>()
}

fn staged_remove_counters_among_allocations(
    game: &GameState,
    cost: &crate::effects::RemoveAnyCountersAmongEffect,
    source: ObjectId,
    payer: PlayerId,
    tagged_objects: &std::collections::HashMap<crate::tag::TagKey, Vec<ObjectSnapshot>>,
    distribution: Vec<(Target, u32)>,
) -> Result<std::collections::VecDeque<(ObjectId, u32)>, GameLoopError> {
    let valid_targets = crate::effects::remove_any_counters_among_valid_targets_with_tags(
        cost,
        game,
        source,
        payer,
        tagged_objects,
    );

    let mut allocations: std::collections::HashMap<ObjectId, u32> =
        std::collections::HashMap::new();
    for (target, amount) in distribution {
        if let Target::Object(object_id) = target {
            let allocated = allocations.entry(object_id).or_insert(0);
            *allocated = allocated.saturating_add(amount);
        }
    }

    let distributed_total: u64 = allocations.values().map(|amount| u64::from(*amount)).sum();
    if distributed_total != u64::from(cost.count) {
        return Err(GameLoopError::InvalidState(format!(
            "counter distribution must assign exactly {} counters (got {})",
            cost.count, distributed_total
        )));
    }

    let mut ordered = std::collections::VecDeque::new();
    for object_id in valid_targets {
        let amount = allocations.remove(&object_id).unwrap_or(0);
        if amount > 0 {
            ordered.push_back((object_id, amount));
        }
    }
    if allocations.values().any(|amount| *amount != 0) {
        return Err(GameLoopError::InvalidState(
            "counter distribution includes an ineligible object".into(),
        ));
    }
    if cost.single_object && ordered.len() > 1 {
        return Err(GameLoopError::InvalidState(
            "counter cost requires a single selected object".into(),
        ));
    }
    Ok(ordered)
}

pub(super) fn continue_activation_remove_counters_among_payment(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    state: &mut PriorityLoopState,
    mut pending: PendingActivation,
    decision_maker: &mut impl DecisionMaker,
    provided_ctx: Option<&crate::decisions::context::DecisionContext>,
) -> Result<GameProgress, GameLoopError> {
    let pending_cost = pending
        .remaining_cost_steps
        .first()
        .and_then(|step| match step {
            ActivationCostStep::Cost(cost) => remove_any_counters_among_effect(cost).cloned(),
            _ => None,
        });
    let cost = if pending
        .pending_remove_counters_among
        .as_ref()
        .is_some_and(|staged| staged.distribution_ready)
    {
        pending
            .pending_remove_counters_among
            .as_ref()
            .map(|staged| staged.cost.clone())
            .expect("checked staged remove-counters-among cost")
    } else {
        pending_cost.ok_or_else(|| {
            GameLoopError::InvalidState(
                "No remove-counters-among activation cost is currently pending".to_string(),
            )
        })?
    };

    let requested_count = if cost.dynamic_count {
        let total_available = crate::effects::counters::total_available_with_tags(
            &cost,
            game,
            pending.source,
            pending.activator,
            &pending.tagged_objects,
        );
        let max_count = u64::from(cost.count).min(total_available) as u32;
        if pending.x_value.is_none() {
            if max_count < cost.min_count {
                return Err(GameLoopError::InvalidState(format!(
                    "not enough counters to pay remove-counters-among cost: need at least {}, have {}",
                    cost.min_count, max_count
                )));
            }
            let activator = pending.activator;
            let source = pending.source;
            state.pending_activation = Some(pending);
            let ctx = crate::decisions::context::NumberContext::new(
                activator,
                Some(source),
                cost.min_count,
                max_count,
                "Choose value for X",
            );
            return Ok(GameProgress::NeedsDecisionCtx(
                crate::decisions::context::DecisionContext::Number(ctx),
            ));
        }
        let announced = pending
            .x_value
            .map(|value| u32::try_from(value).unwrap_or(u32::MAX))
            .ok_or_else(|| {
                GameLoopError::InvalidState(
                    "counter-cost quantity was not announced".into(),
                )
            })?;
        if announced < cost.min_count || announced > max_count {
            return Err(GameLoopError::InvalidState(
                "announced counter-cost quantity is not payable".into(),
            ));
        }
        announced
    } else {
        cost.count
    };
    let mut cost = cost;
    cost.count = requested_count;

    let staged = pending
        .pending_remove_counters_among
        .get_or_insert_with(|| PendingRemoveCountersAmongChoice {
            cost: cost.clone(),
            distribution_ready: false,
            allocations: std::collections::VecDeque::new(),
            selected_removals: Vec::new(),
            selected_total: 0,
        });

    if !staged.distribution_ready {
        let distribute_ctx =
            if let Some(crate::decisions::context::DecisionContext::Distribute(ctx)) = provided_ctx
            {
                ctx.clone()
            } else {
                let targets: Vec<Target> =
                    crate::effects::remove_any_counters_among_valid_targets_with_tags(
                        &cost,
                        game,
                        pending.source,
                        pending.activator,
                        &pending.tagged_objects,
                    )
                    .into_iter()
                    .map(Target::Object)
                    .collect();
                let spec = crate::decisions::specs::DistributeSpec::counters(
                    pending.source,
                    cost.count,
                    targets,
                );
                match crate::decisions::spec::DecisionSpec::build_context(
                    &spec,
                    pending.activator,
                    Some(pending.source),
                    game,
                ) {
                    crate::decisions::context::DecisionContext::Distribute(ctx) => ctx,
                    _ => {
                        unreachable!("counter distribution spec should build a distribute context")
                    }
                }
            };

        let distribution = decision_maker.decide_distribute(game, &distribute_ctx);
        if decision_maker.awaiting_choice() {
            state.pending_activation = Some(pending);
            return Ok(GameProgress::Continue);
        }

        staged.allocations = staged_remove_counters_among_allocations(
            game,
            &cost,
            pending.source,
            pending.activator,
            &pending.tagged_objects,
            distribution,
        )?;
        staged.distribution_ready = true;
    }

    let mut used_provided_counters_ctx = false;
    loop {
        let Some(staged) = pending.pending_remove_counters_among.as_mut() else {
            break;
        };
        let Some((object_id, amount_for_target)) = staged.allocations.front().copied() else {
            if staged.selected_total != cost.count {
                return Err(GameLoopError::InvalidState(
                    "staged counter payment selected the wrong number of counters".into(),
                ));
            }
            let events = staged
                .selected_removals
                .iter()
                .map(|(object, kind, count)| {
                    crate::events::Event::remove_counters(*object, *kind, *count)
                        .with_provenance(pending.provenance)
                })
                .collect();
            let source_snapshot = game
                .object(pending.source)
                .map(|object| {
                    ObjectSnapshot::from_object_with_calculated_characteristics(object, game)
                })
                .unwrap_or_else(|| pending.source_snapshot.clone());
            let mut exec = crate::effects::ExecutionContext::new(
                pending.source,
                pending.activator,
                &mut *decision_maker,
            )
            .with_cause(crate::events::cause::EventCause::from_cost(
                pending.source,
                pending.activator,
            ))
            .with_provenance(pending.provenance);
            exec.source_snapshot = Some(source_snapshot.clone());
            exec.tagged_objects = pending.tagged_objects.clone();
            exec.x_value = pending.x_value.and_then(|x| u32::try_from(x).ok());
            let payment = crate::effects::counters::execute_counter_removal_cost_batch_with_outputs(
                game, &mut exec, events,
            );
            if exec.decision_maker.awaiting_choice() && payment.is_ok() {
                state.pending_activation = Some(pending);
                return Ok(GameProgress::Continue);
            }
            let payment = match payment {
                Ok(payment)
                    if payment.outcome.requested_amount() == Some(u64::from(cost.count))
                        && payment.outcome.instruction_result().status
                            == crate::effect::OutcomeStatus::Succeeded =>
                {
                    payment
                }
                Ok(_) => {
                    state.rollback_action(game);
                    return Err(GameLoopError::InvalidState(
                        "counter selections no longer form a payable cost".into(),
                    ));
                }
                Err(error) => {
                    state.rollback_action(game);
                    return Err(GameLoopError::ExecutionFailed(error));
                }
            };
            pending.tagged_objects = exec.tagged_objects;
            pending.source_snapshot = game
                .object(pending.source)
                .map(|object| {
                    ObjectSnapshot::from_object_with_calculated_characteristics(object, game)
                })
                .unwrap_or(source_snapshot);
            for event in payment.outcome.events.clone() {
                game.queue_trigger_event(event.provenance(), event);
            }
            pending.completed_outputs.retain_completed([payment]);
            pending.pending_remove_counters_among = None;
            let paid_cost = crate::costs::Cost::effect(cost.clone());
            record_immediate_cost_payment(&mut pending.payment_trace, &paid_cost, pending.source);
            pending.remaining_cost_steps.remove(0);
            try_drain_pending_trigger_events(game, trigger_queue)?;
            pending.stage = activation_stage_after_targets(&pending);
            return continue_activation(game, trigger_queue, state, pending, decision_maker);
        };

        if let Some(counter_type) = cost.counter_type {
            staged
                .selected_removals
                .push((object_id, counter_type, amount_for_target));
            staged.selected_total = staged.selected_total.saturating_add(amount_for_target);
            staged.allocations.pop_front();
            continue;
        }

        let available_counters: Vec<(CounterType, u32)> = game
            .object(object_id)
            .map(|obj| {
                obj.counters
                    .iter()
                    .filter(|(_, count)| **count > 0)
                    .map(|(counter_type, count)| (*counter_type, *count))
                    .collect()
            })
            .unwrap_or_default();
        let available_total: u64 = available_counters
            .iter()
            .map(|(_, count)| u64::from(*count))
            .sum();
        if available_total < u64::from(amount_for_target) {
            return Err(GameLoopError::InvalidState(
                "allocated target no longer has enough counters".to_string(),
            ));
        }

        let counters_ctx = if !used_provided_counters_ctx {
            if let Some(crate::decisions::context::DecisionContext::Counters(ctx)) = provided_ctx {
                if ctx.target == crate::game_state::Target::Object(object_id) {
                    used_provided_counters_ctx = true;
                    Some(ctx.clone())
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            None
        }
        .unwrap_or_else(|| {
            let spec = crate::decisions::specs::CounterRemovalSpec::new(
                pending.source,
                object_id,
                amount_for_target,
                available_counters.clone(),
            );
            match crate::decisions::spec::DecisionSpec::build_context(
                &spec,
                pending.activator,
                Some(pending.source),
                game,
            ) {
                crate::decisions::context::DecisionContext::Counters(ctx) => ctx,
                _ => unreachable!("counter removal spec should build a counters context"),
            }
        });

        let selections = decision_maker.decide_counters(game, &counters_ctx);
        if decision_maker.awaiting_choice() {
            state.pending_activation = Some(pending);
            return Ok(GameProgress::Continue);
        }

        let mut selected_from_target = 0u32;
        let mut remaining_by_kind = available_counters
            .into_iter()
            .collect::<std::collections::HashMap<_, _>>();
        for (counter_type, requested) in selections {
            if selected_from_target >= amount_for_target {
                break;
            }
            let available = remaining_by_kind.entry(counter_type).or_default();
            let to_remove = requested
                .min(amount_for_target - selected_from_target)
                .min(*available);
            if to_remove == 0 {
                continue;
            }
            *available -= to_remove;
            staged
                .selected_removals
                .push((object_id, counter_type, to_remove));
            selected_from_target += to_remove;
        }
        if selected_from_target != amount_for_target {
            return Err(GameLoopError::InvalidState(
                "failed to select the requested counters".into(),
            ));
        }
        staged.selected_total = staged.selected_total.saturating_add(selected_from_target);
        staged.allocations.pop_front();
    }

    Err(GameLoopError::InvalidState(
        "remove-counters-among payment fell through unexpectedly".to_string(),
    ))
}

pub(super) fn continue_activation_cost_payment(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    state: &mut PriorityLoopState,
    mut pending: PendingActivation,
    decision_maker: &mut impl DecisionMaker,
) -> Result<GameProgress, GameLoopError> {
    let Some(step) = pending.remaining_cost_steps.first().cloned() else {
        pending.stage = activation_stage_after_targets(&pending);
        return continue_activation(game, trigger_queue, state, pending, decision_maker);
    };

    match step {
        ActivationCostStep::Cost(cost) => {
            if remove_any_counters_among_effect(&cost).is_none()
                && !observed_counter_removal_among_cost(&cost)
                && cost.display().to_ascii_lowercase().contains("from among")
            {
                return Err(GameLoopError::InvalidState(format!(
                    "remove-counters-among cost lost effect-backed staged type: {:?}",
                    cost
                )));
            }
            if pending.pending_remove_counters_among.is_some()
                || remove_any_counters_among_effect(&cost).is_some()
            {
                return continue_activation_remove_counters_among_payment(
                    game,
                    trigger_queue,
                    state,
                    pending,
                    decision_maker,
                    None,
                );
            }

            let mut cost_ctx =
                CostContext::new(pending.source, pending.activator, &mut *decision_maker)
                    .with_reason(pending.payment_reason)
                    .with_provenance(pending.provenance);
            cost_ctx.tagged_objects = pending.tagged_objects.clone();
            cost_ctx.effect_outcomes = pending.effect_outcomes.clone();
            cost_ctx.x_value = pending.x_value.and_then(|x| u32::try_from(x).ok());
            // CR 702.29c: a hand ability's costs (discard, then cycle) keep the
            // card's in-hand last-known information for "when you cycle this card".
            if pending.source_snapshot.zone == Zone::Hand {
                cost_ctx.source_snapshot = Some(pending.source_snapshot.clone());
            }
            let pre_cost_source_snapshot = game.object(pending.source).map(|obj| {
                crate::snapshot::ObjectSnapshot::from_object_with_calculated_characteristics(
                    obj, game,
                )
            });

            let payment = match pay_deferred_cost(
                game, &mut cost_ctx, &cost, pending.remaining_cost_steps.get(1),
            ) {
                Ok(payment) => payment,
                Err(err) => {
                    // CR 602.2b: an unpayable cost reverses the activation.
                    state.rollback_action(game);
                    return Err(cost_payment_failure(
                        format!(
                            "Failed to pay deferred activation cost {}: {err:?}",
                            cost.display()
                        ),
                        err,
                    ));
                }
            };
            if cost_ctx.decision_maker.awaiting_choice() {
                state.pending_activation = Some(pending);
                return Ok(GameProgress::Continue);
            }

            match payment.result {
                crate::costs::CostPaymentResult::Paid => {
                    pending.completed_outputs.retain_completed(payment.outputs);
                    record_immediate_cost_payment(
                        &mut pending.payment_trace,
                        &cost,
                        pending.source,
                    );
                    pending.source_snapshot = if let Some(obj) = game.object(pending.source) {
                        crate::snapshot::ObjectSnapshot::from_object_with_calculated_characteristics(
                            obj, game,
                        )
                    } else {
                        pre_cost_source_snapshot.unwrap_or(pending.source_snapshot)
                    };
                    if pending.x_value.is_none() {
                        pending.x_value = cost_ctx.x_value.map(|x| x as usize);
                    }
                    pending.tagged_objects = cost_ctx.tagged_objects;
                    pending.effect_outcomes = cost_ctx.effect_outcomes;
                    if pending.counter_removal_declaration.is_some()
                        && pending
                            .effect_outcomes
                            .contains_key(&crate::effect::EffectId::ACTIVATION_COUNTER_COST)
                        && let Err(error) = crate::cost::counter_declaration::validate_paid(
                            &pending.effect_outcomes,
                        )
                    {
                        state.rollback_action(game);
                        return Err(GameLoopError::InvalidState(format!(
                            "declared payment receipt: {error:?}"
                        )));
                    }
                    pending.remaining_cost_steps.remove(0);
                    try_drain_pending_trigger_events(game, trigger_queue)?;
                    pending.stage = activation_stage_after_targets(&pending);
                    continue_activation(game, trigger_queue, state, pending, decision_maker)
                }
                crate::costs::CostPaymentResult::NeedsChoice(description) => {
                    Err(GameLoopError::InvalidState(format!(
                        "Deferred activation cost unexpectedly requires staged choice: {} ({})",
                        cost.display(),
                        description
                    )))
                }
            }
        }
        ActivationCostStep::Sacrifice {
            ref filter,
            ref description,
            ..
        } => {
            let legal_targets = get_legal_sacrifice_targets(
                game,
                pending.activator,
                pending.source,
                filter,
                pending.payment_reason,
            );

            if legal_targets.is_empty() {
                return Err(GameLoopError::InvalidState(
                    "No valid sacrifice targets".to_string(),
                ));
            }

            if deterministic_named_source_cost(
                game,
                pending.source,
                filter,
                description,
                &legal_targets,
            ) {
                pending.stage = ActivationStage::ChoosingSacrifice;
                state.pending_activation = Some(pending);
                return apply_sacrifice_target_response(
                    game,
                    trigger_queue,
                    state,
                    legal_targets[0],
                    decision_maker,
                );
            }

            let player = pending.activator;
            let source = pending.source;
            pending.stage = ActivationStage::ChoosingSacrifice;
            state.pending_activation = Some(pending);

            let candidates: Vec<crate::decisions::context::SelectableObject> = legal_targets
                .iter()
                .map(|&id| {
                    let name = game
                        .object(id)
                        .map(|o| o.name.to_string())
                        .unwrap_or_else(|| format!("Permanent #{}", id.0));
                    crate::decisions::context::SelectableObject::new(id, name)
                })
                .collect();
            let ctx = crate::decisions::context::SelectObjectsContext::new(
                player,
                Some(source),
                format!("Choose a permanent to sacrifice: {}", description),
                candidates,
                1,
                Some(1),
            )
            .with_reveal_policy(crate::decisions::context::SelectionRevealPolicy::Public);
            Ok(GameProgress::NeedsDecisionCtx(
                crate::decisions::context::DecisionContext::SelectObjects(ctx),
            ))
        }
        ActivationCostStep::CardChoice(card_choice_cost) => {
            let (description, legal_cards) = card_cost_choice_description_and_candidates(
                game,
                pending.activator,
                pending.source,
                &card_choice_cost,
                &[],
            );

            if legal_cards.is_empty() {
                return Err(GameLoopError::InvalidState(
                    "No valid cards available for activation cost choice".to_string(),
                ));
            }

            if deterministic_named_source_card_cost(
                game,
                pending.source,
                &card_choice_cost,
                &legal_cards,
            ) {
                pending.stage = ActivationStage::ChoosingCardCost;
                state.pending_activation = Some(pending);
                return apply_sacrifice_target_response(
                    game,
                    trigger_queue,
                    state,
                    legal_cards[0],
                    decision_maker,
                );
            }

            let player = pending.activator;
            let source = pending.source;
            pending.stage = ActivationStage::ChoosingCardCost;
            state.pending_activation = Some(pending);

            let candidates: Vec<crate::decisions::context::SelectableObject> = legal_cards
                .iter()
                .map(|&id| {
                    let name = game
                        .object(id)
                        .map(|o| o.name.to_string())
                        .unwrap_or_else(|| format!("Card #{}", id.0));
                    crate::decisions::context::SelectableObject::new(id, name)
                })
                .collect();
            let ctx = crate::decisions::context::SelectObjectsContext::new(
                player,
                Some(source),
                description,
                candidates,
                1,
                Some(1),
            )
            .with_reveal_policy(card_cost_choice_reveal_policy(&card_choice_cost));
            Ok(GameProgress::NeedsDecisionCtx(
                crate::decisions::context::DecisionContext::SelectObjects(ctx),
            ))
        }
    }
}

/// Continue the activation process based on current stage.
pub(super) fn continue_activation(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    state: &mut PriorityLoopState,
    mut pending: PendingActivation,
    decision_maker: &mut impl DecisionMaker,
) -> Result<GameProgress, GameLoopError> {
    // Activation legality has already been checked and ability data is captured in
    // PendingActivation. Targets are chosen before costs are paid; once payment begins,
    // the player selects which remaining cost to satisfy next.

    loop {
        check_turn_deadline()?;
        if pending.cost_reference_base.is_some() {
            crate::cost::prospective_references::refresh_source_exiled_reference(
                game,
                pending.source,
                &mut pending.tagged_objects,
            );
        }

        if !pending.optional_reduction_ready
            && matches!(pending.stage, ActivationStage::ChoosingNextCost | ActivationStage::ProcessingCosts | ActivationStage::PayingMana | ActivationStage::ReadyToFinalize)
        {
            pending.stage = ActivationStage::ChoosingCostReduction;
        }

        // Sample once targets and modes are announced, before any cost is paid.
        // The pending program carries these samples into the stack and checkpoints.
        if matches!(pending.stage, ActivationStage::ChoosingNextCost | ActivationStage::ProcessingCosts | ActivationStage::PayingMana | ActivationStage::ReadyToFinalize)
            && pending.effects.activation_values.iter().any(|(_, sample)| sample.is_none()) {
            let mut ctx = crate::effects::ExecutionContext::new(pending.source, pending.activator, decision_maker);
            ctx.source_snapshot = Some(pending.source_snapshot.clone());
            ctx.x_value = pending.x_value.map(|x| x as u32);
            ctx.targets = pending.chosen_targets.iter().map(|target| match target {
                Target::Object(object) => crate::effects::ResolvedTarget::Object(*object),
                Target::Player(player) => crate::effects::ResolvedTarget::Player(*player),
            }).collect();
            ctx.tagged_objects = pending.tagged_objects.clone();
            for (expression, sample) in &mut pending.effects.activation_values {
                if sample.is_none() {
                    *sample = Some(crate::effects::helpers::resolve_value(game, expression.unhinted(), &ctx)
                        .map_err(|error| GameLoopError::InvalidState(format!("activation sample: {error}")))?);
                }
            }
        }

        if pending.targeting_announcement.is_none()
            && matches!(
                pending.stage,
                ActivationStage::ChoosingNextCost
                    | ActivationStage::ProcessingCosts
                    | ActivationStage::PayingMana
                    | ActivationStage::ReadyToFinalize
            )
        {
            let ability_id = *pending
                .announced_stack_ability
                .get_or_insert_with(|| game.allocate_stack_ability_id());
            let mut entry =
                StackEntry::ability(pending.source, pending.activator, pending.effects.clone())
                    .with_ability_index(pending.ability_index)
                    .with_activation_origin(pending.ability_origin.clone())
                    .with_activation_definition(pending.effects.activation_definition)
                    .with_provenance(pending.provenance)
                    .with_source_snapshot(pending.source_snapshot.clone())
                    .with_chosen_modes(pending.chosen_modes.clone())
                    .with_targets(pending.chosen_targets.clone())
                    .with_target_assignments(pending.chosen_target_assignments.clone())
                    .with_target_distributions(pending.target_distributions.clone())
                    .with_tagged_objects(pending.tagged_objects.clone())
                    .with_effect_outcomes(pending.effect_outcomes.clone());
            entry.linked_exile_owner = crate::linked_exile::LinkedExileOwner::capture_activation(
                pending.source,
                pending.effects.linked_exile_pair,
                pending.ability_origin.as_ref(),
            );
            entry.source_number_owner = crate::linked_exile::LinkedExileOwner::capture(
                pending.source,
                pending.effects.source_number_pair,
                pending.ability_origin.as_ref(),
            );
            entry.ability_id = Some(ability_id);
            if let Some(x) = pending.x_value {
                entry = entry.with_x(x as u32);
            }
            pending.targeting_announcement = Some(capture_announced_targeting(game, entry)?);
        }

        match pending.stage {
            ActivationStage::ChoosingCostReduction => {
                let capacity = pending.announced_cost.as_ref().map_or(0, |announced| {
                    crate::decision::optional_activation_reduction_capacity(game, pending.source, &pending.chosen_targets, &announced.facts)
                });
                if capacity == 0 {
                    pending.optional_reduction_ready = true;
                    pending.stage = activation_stage_after_targets(&pending);
                    continue;
                }
                pending.optional_reduction_max = Some(capacity);
                let context = crate::decisions::context::NumberContext::new(
                    pending.activator, Some(pending.source), 0, capacity,
                    "Choose how much to reduce the activation's generic mana cost",
                );
                state.pending_activation = Some(pending);
                return Ok(GameProgress::NeedsDecisionCtx(crate::decisions::context::DecisionContext::Number(context)));
            }

            ActivationStage::ChoosingCostReferences => {
                if pending.counter_removal_declaration.is_none()
                    && let Some(base) = pending_counter_declaration_cost(&pending)?
                {
                    let bounds =
                        crate::cost::counter_declaration::bounds(game, pending.source, &base)
                            .map_err(|error| {
                                GameLoopError::InvalidState(format!(
                                    "counter declaration: {error:?}"
                                ))
                            })?;
                    if bounds.minimum == bounds.maximum {
                        pending.counter_removal_declaration = Some(
                            crate::cost::counter_declaration::declare(
                                game,
                                pending.source,
                                &base,
                                bounds.minimum,
                            )
                            .map_err(|error| {
                                GameLoopError::InvalidState(format!(
                                    "counter declaration: {error:?}"
                                ))
                            })?,
                        );
                    } else {
                        let context = crate::decisions::context::NumberContext::new(
                            pending.activator,
                            Some(pending.source),
                            bounds.minimum,
                            bounds.maximum,
                            "Choose the number of counters to remove for this activation",
                        );
                        state.pending_activation = Some(pending);
                        return Ok(GameProgress::NeedsDecisionCtx(
                            crate::decisions::context::DecisionContext::Number(context),
                        ));
                    }
                }
                if let Some(choice) = pending.cost_reference_choices.first() {
                    let candidates =
                        crate::cost::prospective_references::public_reference_candidates(
                            game,
                            pending.source,
                            pending.activator,
                            choice,
                            &pending.tagged_objects,
                            pending.x_value.map(|x| x as u32),
                        );
                    if candidates.is_empty() {
                        return Err(GameLoopError::InvalidState(
                            "no eligible public cost reference".into(),
                        ));
                    }
                    if candidates.len() == 1 {
                        let selected = candidates[0];
                        state.pending_activation = Some(pending);
                        return apply_sacrifice_target_response(
                            game,
                            trigger_queue,
                            state,
                            selected,
                            decision_maker,
                        );
                    }
                    let context = crate::decisions::context::SelectObjectsContext::new(
                        pending.activator,
                        Some(pending.source),
                        "Choose the object used to determine this activation's cost",
                        candidates
                            .into_iter()
                            .map(|id| {
                                crate::decisions::context::SelectableObject::new(
                                    id,
                                    game.current_name(id).unwrap_or_default(),
                                )
                            })
                            .collect(),
                        1,
                        Some(1),
                    )
                    .with_selection_identity(
                        crate::decisions::context::SelectionIdentity::ObjectId,
                    );
                    state.pending_activation = Some(pending);
                    return Ok(GameProgress::NeedsDecisionCtx(
                        crate::decisions::context::DecisionContext::SelectObjects(context),
                    ));
                }
                let base = pending.cost_reference_base.as_ref().ok_or_else(|| {
                    GameLoopError::InvalidState("cost reference has no captured total cost".into())
                })?;
                let base = selected_activation_cost_branch(base, pending.selected_alternative_cost)
                    .ok_or_else(|| {
                        GameLoopError::InvalidState("cost reference has no selected branch".into())
                    })?;
                let base = pending.x_value.map_or_else(
                    || base.clone(),
                    |x| activation_cost_with_locked_x(&base, x as u32),
                );
                let base = crate::cost::prospective_references::lock_activation_reference_cost(
                    game,
                    pending.source,
                    pending.activator,
                    &base,
                    &pending.tagged_objects,
                    &pending.announced_cost_objects,
                    pending.x_value.map(|x| x as u32),
                )
                .map_err(|error| {
                    GameLoopError::InvalidState(format!("referenced activation cost: {error:?}"))
                })?;
                let base = if let Some(declaration) = pending.counter_removal_declaration {
                    crate::cost::counter_declaration::lock(game, pending.source, &base, declaration)
                        .map_err(|error| {
                            GameLoopError::InvalidState(format!("declared cost: {error:?}"))
                        })?
                } else {
                    base
                };
                let cost = crate::decision::calculate_effective_activation_selected_branch_cost(
                    game,
                    pending.activator,
                    pending.source,
                    &base,
                    &pending.chosen_targets,
                    Some(&announced_activation_cost(&pending)?.facts),
                );
                pending.cost_references_ready = true;
                assign_pending_activation_cost(game, &mut pending, &cost, decision_maker)?;
                pending.remaining_requirements =
                    super::targeting::extract_target_requirements_with_modes_and_announcements(
                        game,
                        pending.effects.flattened_default_effects(),
                        pending.activator,
                        Some(pending.source),
                        pending.chosen_modes.as_deref(),
                        Some(&pending.tagged_objects),
                        pending.counter_removal_declaration,
                    );
                let view = crate::derived_view::DerivedGameView::new(game)
                    .with_target_reference_bindings(pending.tagged_objects.clone())
                    .with_counter_removal_declaration(pending.counter_removal_declaration);
                if !view.spell_has_legal_targets(
                    pending.effects.flattened_default_effects(),
                    pending.activator,
                    Some(pending.source),
                    pending.chosen_modes.as_deref(),
                ) {
                    return Err(GameLoopError::InvalidState(
                        "announced cost object leaves no legal target selection".into(),
                    ));
                }
                pending.stage = activation_stage_after_modes(&pending);
                continue;
            }

            ActivationStage::ChoosingModes => {
                return check_activation_modes_or_continue(
                    game,
                    trigger_queue,
                    state,
                    pending,
                    decision_maker,
                );
            }
            ActivationStage::ChoosingAlternativeCost => {
                let options_result = pending
                    .alternative_cost_branches
                    .iter()
                    .enumerate()
                    .map(|(index, branch)| {
                        let raw = captured_activation_reference_branch(&pending, index)?;
                        let legal = crate::cost::prospective_references::activation_branch_preflight_checked(
                            game, pending.source, pending.ability_index, pending.activator, raw.as_ref(), branch,
                        ).map_err(GameLoopError::ExecutionFailed)?;
                        Ok(crate::decisions::context::SelectableOption::with_legality(
                            index,
                            branch.display(),
                            legal,
                        ))
                    })
                    .collect::<Result<Vec<_>, GameLoopError>>();
                let options = match options_result {
                    Ok(options) => options,
                    Err(error) => {
                        state.pending_activation = Some(pending);
                        return Err(error);
                    }
                };
                let ability_name = game
                    .object(pending.source)
                    .map(|object| format!("{}'s ability", object.name))
                    .unwrap_or_else(|| "ability".to_string());
                let context = crate::decisions::context::SelectOptionsContext::new(
                    pending.activator,
                    Some(pending.source),
                    format!("Choose an activation cost for {ability_name}"),
                    options,
                    1,
                    1,
                );
                state.pending_activation = Some(pending);
                return Ok(GameProgress::NeedsDecisionCtx(
                    crate::decisions::context::DecisionContext::SelectOptions(context),
                ));
            }
            ActivationStage::ChoosingX => {
                // Mana affordability is checked during payment, after X is announced.
                let mut max_x: Option<u32> = None;
                if let Some(cost_max_x) = max_x_from_activation_cost_steps(
                    game,
                    pending.activator,
                    pending.source,
                    &pending.remaining_cost_steps,
                ) {
                    max_x = Some(max_x.map_or(cost_max_x, |mana_max| mana_max.min(cost_max_x)));
                }
                let max_x = max_x.unwrap_or(u32::MAX);
                let min_x = announced_activation_cost(&pending)?
                    .ability
                    .activation_x_minimum();
                if min_x > max_x {
                    return Err(GameLoopError::InvalidState(format!(
                        "No legal X value between {min_x} and {max_x} for this activation"
                    )));
                }

                state.pending_activation = Some(pending.clone());

                let ctx = crate::decisions::context::NumberContext::x_value_with_min(
                    pending.activator,
                    pending.source,
                    min_x,
                    max_x,
                );
                return Ok(GameProgress::NeedsDecisionCtx(
                    crate::decisions::context::DecisionContext::Number(ctx),
                ));
            }
            ActivationStage::ProcessingCosts => {
                return continue_activation_cost_payment(
                    game,
                    trigger_queue,
                    state,
                    pending,
                    decision_maker,
                );
            }
            ActivationStage::ChoosingNextCost => {
                if pending.mana_cost_to_pay.is_some() && pending.pending_mana_payment.is_none() {
                    return prompt_activation_mana_ability_window(
                        game,
                        trigger_queue,
                        state,
                        pending,
                        decision_maker,
                    );
                }
                auto_pay_activation_tap_cost_steps(
                    game,
                    trigger_queue,
                    &mut pending,
                    decision_maker,
                )?;
                if decision_maker.awaiting_choice() {
                    state.pending_activation = Some(pending);
                    return Ok(GameProgress::Continue);
                }
                let option_count = usize::from(pending.mana_cost_to_pay.is_some())
                    + pending.remaining_cost_steps.len();
                if option_count == 0 {
                    pending.stage = ActivationStage::ReadyToFinalize;
                    continue;
                }
                if option_count == 1 {
                    if pending.mana_cost_to_pay.is_some() {
                        let payment = pending.pending_mana_payment.take().ok_or_else(|| {
                            GameLoopError::InvalidState(
                                "activation mana sources were not prepared before cost payment"
                                    .to_string(),
                            )
                        })?;
                        return commit_prepared_activation_mana_payment(
                            game,
                            trigger_queue,
                            state,
                            pending,
                            payment,
                            decision_maker,
                        );
                    } else {
                        pending.stage = ActivationStage::ProcessingCosts;
                    }
                    continue;
                }

                // Pay the components that take no further input rather than
                // listing them as an order to choose. Yawgmoth's life payment
                // resolves on activation, leaving the sacrifice as the only
                // remaining option, which the branch above walks straight into.
                if let Some(index) = next_atomic_cost_step_index(&pending.remaining_cost_steps) {
                    pending.remaining_cost_steps.swap(0, index);
                    pending.stage = ActivationStage::ProcessingCosts;
                    continue;
                }
                // Only source-leaving steps remain besides one step that
                // still needs the source: pay that one first.
                if pending.mana_cost_to_pay.is_none() {
                    let keeps_source = pending
                        .remaining_cost_steps
                        .iter()
                        .enumerate()
                        .filter(|(_, step)| !cost_step_moves_source(step))
                        .map(|(index, _)| index)
                        .collect::<Vec<_>>();
                    if let [index] = keeps_source.as_slice() {
                        pending.remaining_cost_steps.swap(0, *index);
                        pending.stage = ActivationStage::ProcessingCosts;
                        continue;
                    }
                }

                let ability_name = game
                    .object(pending.source)
                    .map(|o| format!("{}'s ability", o.name))
                    .unwrap_or_else(|| "ability".to_string());
                let ctx = build_next_cost_context(
                    pending.activator,
                    pending.source,
                    ability_name,
                    pending.mana_cost_to_pay.as_ref(),
                    pending.pending_mana_payment.is_some(),
                    &pending.remaining_cost_steps,
                );
                state.pending_activation = Some(pending);
                return Ok(GameProgress::NeedsDecisionCtx(
                    crate::decisions::context::DecisionContext::SelectOptions(ctx),
                ));
            }
            ActivationStage::ChoosingSacrifice | ActivationStage::ChoosingCardCost => {
                state.pending_activation = Some(pending);
                return Err(GameLoopError::InvalidState(
                    "Activation object-cost stage requires a SelectObjects response".to_string(),
                ));
            }
            ActivationStage::AnnouncingCost => {
                // Handle hybrid/Phyrexian mana announcement (per MTG rule 601.2b via 602.2b)
                if pending.pending_hybrid_pips.is_empty() {
                    // Actual payment, rather than potential-mana estimation,
                    // validates funding after the player finishes announcing.
                    pending.stage = activation_stage_after_announcements(&pending);
                    continue;
                }

                // Prompt for the next hybrid pip
                let (pip_idx, alternatives) = pending.pending_hybrid_pips[0].clone();
                let player = pending.activator;
                let source = pending.source;
                let ability_name = game
                    .object(source)
                    .map(|o| format!("{}'s ability", o.name))
                    .unwrap_or_else(|| "ability".to_string());

                // Build hybrid options for each alternative
                let options: Vec<crate::decisions::context::HybridOption> = alternatives
                    .iter()
                    .enumerate()
                    .map(|(i, sym)| crate::decisions::context::HybridOption {
                        index: i,
                        label: format_mana_symbol_for_choice(sym),
                        symbol: *sym,
                    })
                    .collect();

                state.pending_activation = Some(pending);

                // Create a HybridChoice decision for this pip
                let ctx = crate::decisions::context::HybridChoiceContext::new(
                    player,
                    Some(source),
                    ability_name,
                    pip_idx + 1, // 1-based for display
                    options,
                );
                return Ok(GameProgress::NeedsDecisionCtx(
                    crate::decisions::context::DecisionContext::HybridChoice(ctx),
                ));
            }
            ActivationStage::ChoosingTargets => {
                if pending.remaining_requirements.is_empty() {
                    pending.stage = activation_stage_after_targets(&pending);
                    continue;
                } else {
                    let requirement = pending.remaining_requirements[0].clone();
                    let player = pending.activator;
                    let source = pending.source;
                    let context = game
                        .object(source)
                        .map(|o| format!("{}'s ability", o.name))
                        .unwrap_or_else(|| "ability".to_string());

                    let chooser =
                        match resolved_next_target_chooser(game, player, source, &requirement, Some(&pending.tagged_objects))? {
                            Ok(chooser) => chooser,
                            Err(candidates) => {
                                pending.stage = ActivationStage::ChoosingTargetChooser;
                                pending.pending_target_chooser_candidates = candidates.clone();
                                let ctx = target_chooser_context(
                                    game,
                                    player,
                                    source,
                                    context,
                                    &candidates,
                                );
                                state.pending_activation = Some(pending);
                                return Ok(GameProgress::NeedsDecisionCtx(
                                    crate::decisions::context::DecisionContext::SelectOptions(ctx),
                                ));
                            }
                        };
                    let requirement_count = pending
                        .remaining_requirements
                        .iter()
                        .take_while(|candidate| {
                            matches!(
                                resolved_next_target_chooser(game, player, source, candidate, Some(&pending.tagged_objects)),
                                Ok(Ok(candidate_chooser)) if candidate_chooser == chooser
                            )
                        })
                        .count();
                    for requirement in pending
                        .remaining_requirements
                        .iter_mut()
                        .take(requirement_count)
                    {
                        specialize_target_requirement_for_chooser(
                            game,
                            player,
                            source,
                            chooser,
                            requirement,
                            Some(&pending.tagged_objects),
                            pending.counter_removal_declaration,
                        );
                    }
                    enforce_flagbearer_targeting(
                        game,
                        player,
                        chooser,
                        &mut pending.remaining_requirements[..requirement_count],
                    );
                    for requirement in &mut pending.remaining_requirements[..requirement_count] {
                        crate::targeting::narrow_requirement_to_random_targets(game, requirement);
                    }
                    let requirements = pending.remaining_requirements[..requirement_count].to_vec();
                    pending.stage = ActivationStage::ChoosingTargets;
                    pending.active_target_requirement_count = requirements.len();

                    // The source can have several activated abilities. Keep the
                    // context tied to this announcement instead of letting UI
                    // enrichment quote the source's entire card text.
                    let ability_text =
                        crate::runtime_display::effect_sentences::effect_summary_text(
                            game,
                            source,
                            Some(&pending.source_snapshot),
                            Some(pending.ability_index),
                            pending.effects.flattened_default_effects(),
                        );
                    state.pending_activation = Some(pending);

                    // Convert to TargetsContext
                    let mut ctx = crate::decisions::context::TargetsContext::new(
                        chooser,
                        source,
                        context,
                        requirements
                            .into_iter()
                            .map(|r| crate::decisions::context::TargetRequirementContext {
                                description: r.description,
                                legal_targets: r.legal_targets,
                                legal_target_sets: r.legal_target_sets,
                                aggregate_constraint: r.aggregate_constraint,
                                min_targets: r.min_targets,
                                max_targets: r.max_targets,
                                additional_target_budget: r.additional_target_budget,
                                distinct_player_group: r.distinct_player_group,
                                shared_player_group: r.shared_player_group.clone(),
                            })
                            .collect(),
                    );
                    if let Some(text) = ability_text {
                        ctx = ctx.with_context_text(text);
                    }
                    return Ok(GameProgress::NeedsDecisionCtx(
                        crate::decisions::context::DecisionContext::Targets(ctx),
                    ));
                }
            }
            ActivationStage::ChoosingTargetChooser => {
                let context = game
                    .object(pending.source)
                    .map(|object| format!("{}'s ability", object.name))
                    .unwrap_or_else(|| "ability".to_string());
                let ctx = target_chooser_context(
                    game,
                    pending.activator,
                    pending.source,
                    context,
                    &pending.pending_target_chooser_candidates,
                );
                state.pending_activation = Some(pending);
                return Ok(GameProgress::NeedsDecisionCtx(
                    crate::decisions::context::DecisionContext::SelectOptions(ctx),
                ));
            }
            ActivationStage::ChoosingDistribution => {
                let requirement =
                    pending
                        .pending_target_distributions
                        .front()
                        .ok_or_else(|| {
                            GameLoopError::InvalidState(
                                "activation distribution stage has no pending requirement"
                                    .to_string(),
                            )
                        })?;
                let ctx = target_distribution_context(
                    game,
                    pending.activator,
                    pending.source,
                    requirement,
                );
                state.pending_activation = Some(pending);
                return Ok(GameProgress::NeedsDecisionCtx(
                    crate::decisions::context::DecisionContext::Distribute(ctx),
                ));
            }
            ActivationStage::PayingMana => {
                let payment = pending.pending_mana_payment.as_ref().ok_or_else(|| {
                    GameLoopError::InvalidState(
                        "activation is in the payment stage without an authoritative plan"
                            .to_string(),
                    )
                })?;
                let ctx = crate::decisions::context::ManaPaymentContext::new(
                    payment.request.payer,
                    payment.request.source,
                    format!("{}'s ability", pending.source_name),
                    payment.request.clone(),
                    payment.plan.clone(),
                );
                state.pending_activation = Some(pending);
                return Ok(GameProgress::NeedsDecisionCtx(
                    crate::decisions::context::DecisionContext::ManaPayment(ctx),
                ));
            }
            ActivationStage::ReadyToFinalize => {
                let completed = finalize_pending_activation_with_outputs(
                    game, trigger_queue, state, pending, decision_maker,
                )?;
                if let Some(receiver) = state.activation_output_receiver.as_mut() {
                    let NativeActionIdentity::Activation { source, activator, provenance, .. } = completed.identity else {
                        return Err(GameLoopError::InvalidState("activation received another action's completion".into()));
                    };
                    receiver.accept(source, activator, provenance, completed.outputs)?;
                }
                return completed.progress;
            }
        }
    }
}

pub(super) fn finalize_pending_activation_with_outputs(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    state: &mut PriorityLoopState,
    mut pending: PendingActivation,
    decision_maker: &mut impl DecisionMaker,
) -> Result<NativeActionCompletion, GameLoopError> {
    let identity = NativeActionIdentity::Activation {
        source: pending.source,
        announced_ability_id: pending.announced_stack_ability,
        activator: pending.activator,
        provenance: pending.provenance,
    };
    if pending.counter_removal_declaration.is_some()
        && let Err(error) =
            crate::cost::counter_declaration::validate_paid(&pending.effect_outcomes)
    {
        state.rollback_action(game);
        return Err(GameLoopError::InvalidState(format!(
            "declared payment receipt: {error:?}"
        )));
    }
    let funding = pending.completed_outputs.take_published();
    let prepared_notification = match pending
        .activation_declaration
        .validate(pending.source, pending.activator, pending.provenance)
        .and_then(|_| {
            pending.activation_declaration.with_published_payment(
                pending.x_value.map(|x| x as u32),
                pending.payment_reason,
                &funding,
            )
        }) {
        Ok(notification) => notification
            .with_loyalty_ability(pending.is_loyalty_ability)
            .with_activation_cost_has_x(pending.activation_cost_has_x)
            .with_activation_cost_has_tap(pending.activation_cost_has_tap)
            .with_stack_entry_provenance(Some(pending.provenance))
            .with_targets(pending.chosen_targets.clone()),
        Err(error) => {
            state.rollback_action(game);
            return Err(GameLoopError::ExecutionFailed(error));
        }
    };
    // Record every committed activation. Lifetime limits and
    // activation-history effects need the same event as turn caps.
    game.record_ability_activation_with_payment(
        pending.source,
        pending.ability_index,
        pending.activator,
        pending.ability_origin.clone(),
        pending.effects.activation_definition,
        prepared_notification.mana_spend_evidence.as_ref(),
    );
    if pending.is_loyalty_ability {
        game.record_loyalty_ability_activation(pending.source);
    }

    // Create ability stack entry with targets
    let mut entry = StackEntry::ability(pending.source, pending.activator, pending.effects.clone())
        .with_ability_index(pending.ability_index)
        .with_activation_origin(pending.ability_origin.clone())
        .with_activation_definition(pending.effects.activation_definition)
        .with_activation_cost_has_x(pending.activation_cost_has_x)
        .with_activation_cost_has_tap(pending.activation_cost_has_tap)
        .with_mana_spent_on_activation(pending.mana_spent_on_activation.clone())
        .with_provenance(pending.provenance)
        .with_source_info(pending.source_stable_id, pending.source_name.clone())
        .with_source_snapshot(pending.source_snapshot.clone())
        .with_chosen_modes(pending.chosen_modes.clone())
        .with_target_distributions(pending.target_distributions.clone())
        .with_mana_usage_restrictions(
            pending.mana_usage_restrictions.clone(),
            pending.mana_source_chosen_creature_type,
        )
        .with_tagged_objects(pending.tagged_objects.clone())
        .with_effect_outcomes(pending.effect_outcomes.clone());
    entry.activation_mana_budget = pending.activation_mana_budget.clone();
    entry.linked_exile_owner = crate::linked_exile::LinkedExileOwner::capture_activation(
        pending.source,
        pending.effects.linked_exile_pair,
        pending.ability_origin.as_ref(),
    );
    entry.source_number_owner = crate::linked_exile::LinkedExileOwner::capture(
        pending.source,
        pending.effects.source_number_pair,
        pending.ability_origin.as_ref(),
    );
    entry.targets = pending.chosen_targets.clone();
    entry.target_assignments = pending.chosen_target_assignments.clone();

    // Pass X value to stack entry so it's available during resolution
    if let Some(x) = pending.x_value {
        entry = entry.with_x(x as u32);
    }

    entry.ability_id = pending.announced_stack_ability;
    game.try_push_to_stack(entry).map_err(crate::effects::ExecutionError::ContinuousDiscovery)?;
    game.finish_library_top_announcement(crate::game_state::LibraryTopAnnouncement::Activation(
        pending.provenance,
    ));
    trigger_queue.append_captured(pending.targeting_announcement.take().ok_or_else(|| {
        GameLoopError::InvalidState(
            "completed activation has no announced targeting receipt".into(),
        )
    })?);
    queue_targeting_crime(
        game,
        trigger_queue,
        &pending.chosen_targets,
        pending.source,
        pending.activator,
        pending.provenance,
    );
    let source_observation =
        activation_source_observation(game, pending.source, Some(&pending.source_snapshot));
    let notification = queue_prepared_activation_notification_with_outputs(
        game,
        trigger_queue,
        &mut *decision_maker,
        prepared_notification.with_snapshot(source_observation),
    )?;

    let mut outputs = crate::effects::CompletedEffectOutputs::aggregate_only(
        crate::effect::EffectOutcome::resolved(),
    );
    outputs.retain_published_references(funding);
    outputs.retain_published_children(notification);

    // Clear pending state and checkpoint - action completed successfully
    state.pending_activation = None;
    state.clear_checkpoint();
    // Effect-driven activation is a genuine activation, but its enclosing
    // spell/ability is still resolving. Targets and activation events are
    // captured now; priority and waiting triggers belong to the outer boundary.
    let progress = if pending.effect_driven { Ok(GameProgress::Continue) } else {
        priority_after_player_action(game, &mut state.tracker, pending.activator);
        advance_priority_with_dm(game, trigger_queue, decision_maker)
    };
    Ok(NativeActionCompletion {
        identity,
        outputs,
        progress,
    })
}

pub(super) fn auto_pay_activation_tap_cost_steps(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    pending: &mut PendingActivation,
    decision_maker: &mut impl DecisionMaker,
) -> Result<(), GameLoopError> {
    let checkpoint = (game.clone(), trigger_queue.clone(), pending.clone());
    let result =
        auto_pay_activation_tap_cost_steps_inner(game, trigger_queue, pending, decision_maker);
    if result.is_err() || decision_maker.awaiting_choice() {
        game.restore_execution_checkpoint(
            checkpoint.0,
            result.is_ok() && decision_maker.awaiting_choice(),
        );
        *trigger_queue = checkpoint.1;
        *pending = checkpoint.2;
    }
    result
}

fn auto_pay_activation_tap_cost_steps_inner(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    pending: &mut PendingActivation,
    decision_maker: &mut impl DecisionMaker,
) -> Result<(), GameLoopError> {
    loop {
        let Some(index) = pending.remaining_cost_steps.iter().position(|step| {
            matches!(
                step,
                ActivationCostStep::Cost(cost) if cost.requires_tap() || cost.requires_untap()
            )
        }) else {
            return Ok(());
        };

        let ActivationCostStep::Cost(cost) = pending.remaining_cost_steps.remove(index) else {
            unreachable!("tap/untap auto-payment only matches cost steps");
        };

        let mut cost_ctx =
            CostContext::new(pending.source, pending.activator, &mut *decision_maker)
                .with_provenance(pending.provenance);
        cost_ctx.tagged_objects = pending.tagged_objects.clone();
        cost_ctx.effect_outcomes = pending.effect_outcomes.clone();
        cost_ctx.x_value = pending.x_value.and_then(|x| u32::try_from(x).ok());
        if pending.source_snapshot.zone == Zone::Hand {
            cost_ctx.source_snapshot = Some(pending.source_snapshot.clone());
        }

        let payment = cost.pay_with_outputs(game, &mut cost_ctx);
        if cost_ctx.decision_maker.awaiting_choice() {
            return Ok(());
        }
        let payment = payment.map_err(super::priority_mana::activation_cost_error)?;
        match payment.result {
            crate::costs::CostPaymentResult::Paid => {
                pending.completed_outputs.retain_completed(payment.outputs);
                record_immediate_cost_payment(&mut pending.payment_trace, &cost, pending.source);
                pending.tagged_objects = cost_ctx.tagged_objects;
                pending.effect_outcomes = cost_ctx.effect_outcomes;
                try_drain_pending_trigger_events(game, trigger_queue)?;
            }
            crate::costs::CostPaymentResult::NeedsChoice(description) => {
                return Err(GameLoopError::InvalidState(format!(
                    "Activation tap cost unexpectedly requires choice: {} ({description})",
                    describe_cost_component(&cost)
                )));
            }
        }
    }
}

#[cfg(test)]
#[path = "cost_resource_tests.rs"]
mod cost_resource_tests;

#[cfg(test)]
#[path = "priced_exile_permission_tests.rs"]
mod priced_exile_permission_tests;

#[cfg(test)]
#[path = "activation_display_tests.rs"]
mod activation_display_tests;

#[cfg(test)]
mod counter_payment_error_bridge_tests {
    use super::*;

    #[test]
    fn staged_counter_cost_respects_the_per_name_token_cap() {
        let player = PlayerId::from_index(0);
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let card = crate::card::CardBuilder::new(crate::ids::CardId::new(), "Counter payment source")
            .card_types(vec![crate::types::CardType::Artifact]).build();
        let source = game.create_object_from_card(&card, player, Zone::Battlefield);
        game.object_mut(source).unwrap().counters.insert(crate::CounterType::Charge, 1);
        game.effect_store.replacement_effects.add_resolution_effect(
            crate::replacement::ReplacementEffect::with_matcher(source, player,
                crate::events::counters::matchers::WouldRemoveCountersMatcher::new(
                    ObjectFilter::specific(source), Some(crate::CounterType::Charge),
                ),
                crate::replacement::ReplacementAction::Additionally(vec![crate::effect::Effect::new(
                    crate::effects::CreateTokenEffect::you(crate::cards::tokens::treasure_token_definition(), 2),
                )]),
            ),
        );
        game.set_token_creation_limits(crate::effects::tokens::TokenCreationLimits {
            max_tokens_per_name_per_batch: 1, ..Default::default()
        });
        let source_snapshot = ObjectSnapshot::from_object_with_calculated_characteristics(
            game.object(source).unwrap(), &game,
        );
        let cost = crate::effects::RemoveAnyCountersAmongEffect::new(1, ObjectFilter::specific(source))
            .with_counter_type(Some(crate::CounterType::Charge));
        let mut pending = PendingActivation::new(
            source, 0, None, player, Default::default(), ActivationStage::ProcessingCosts,
            Default::default(), Vec::new(), None, Vec::new(), crate::costs::PaymentReason::ActivateAbility,
            Vec::new(), vec![ActivationCostStep::Cost(crate::costs::Cost::effect(cost.clone()))],
            Default::default(), 0, false, false, source_snapshot.stable_id, source_snapshot,
            "Counter payment source".into(), None, false, false, Vec::new(), None, Vec::new(),
        );
        pending.pending_remove_counters_among = Some(PendingRemoveCountersAmongChoice {
            cost, distribution_ready: true, allocations: Default::default(),
            selected_removals: vec![(source, crate::CounterType::Charge, 1)], selected_total: 1,
        });
        game.take_pending_trigger_events();
        let mut state = PriorityLoopState::new(2);
        state.save_checkpoint(&game);
        let mut queue = TriggerQueue::new();
        let result = continue_activation_remove_counters_among_payment(
            &mut game, &mut queue, &mut state, pending, &mut crate::decision::SelectFirstDecisionMaker, None,
        );
        // The per-name cap admits one Treasure from this replacement batch.
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(game.counter_count(source, crate::CounterType::Charge), 0);
        assert_eq!(game.battlefield.len(), 2);
    }

    // UNRUN: the legacy activation caller must acknowledge the nominal cost,
    // even when replacement leaves a smaller physical removal receipt.
    #[test]
    fn staged_counter_cost_accepts_prevented_and_modified_payment() {
        for prevented in [false, true] {
            let player = PlayerId::from_index(0);
            let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
            let card = crate::card::CardBuilder::new(crate::CardId::new(), "Counter payment source")
                .card_types(vec![crate::types::CardType::Artifact]).build();
            let source = game.create_object_from_card(&card, player, Zone::Battlefield);
            game.object_mut(source).unwrap().counters.insert(crate::CounterType::Charge, 3);
            let action = if prevented { crate::replacement::ReplacementAction::Prevent }
                else { crate::replacement::ReplacementAction::Modify(crate::replacement::EventModification::Subtract(1)) };
            let shield = game.effect_store.replacement_effects.add_one_shot_effect(
                crate::replacement::ReplacementEffect::with_matcher(source, player,
                    crate::events::counters::matchers::WouldRemoveCountersMatcher::new(
                        ObjectFilter::specific(source), Some(crate::CounterType::Charge)), action));
            let snapshot = ObjectSnapshot::from_object_with_calculated_characteristics(game.object(source).unwrap(), &game);
            let cost = crate::effects::RemoveAnyCountersAmongEffect::new(2, ObjectFilter::specific(source))
                .with_counter_type(Some(crate::CounterType::Charge));
            let mut pending = PendingActivation::new(
                source, 0, None, player, Default::default(), ActivationStage::ProcessingCosts,
                vec![crate::effect::Effect::gain_life(1)].into(), Vec::new(), None, Vec::new(), crate::costs::PaymentReason::ActivateAbility,
                Vec::new(), vec![ActivationCostStep::Cost(crate::costs::Cost::effect(cost.clone()))],
                Default::default(), 0, false, false, snapshot.stable_id, snapshot,
                "Counter payment source".into(), None, false, false, Vec::new(), None, Vec::new(),
            );
            pending.pending_remove_counters_among = Some(PendingRemoveCountersAmongChoice {
                cost, distribution_ready: true, allocations: Default::default(),
                selected_removals: vec![(source, crate::CounterType::Charge, 2)], selected_total: 2,
            });
            let mut state = PriorityLoopState::new(2);
            state.save_checkpoint(&game);
            let mut queue = TriggerQueue::new();
            continue_activation_remove_counters_among_payment(
                &mut game, &mut queue, &mut state, pending, &mut crate::decision::SelectFirstDecisionMaker, None,
            ).unwrap();
            assert_eq!(game.counter_count(source, crate::CounterType::Charge), if prevented { 3 } else { 2 });
            assert!(game.effect_store.replacement_effects.get_effect(shield).is_none());
            assert_eq!(game.stack.len(), 1);
            assert!(state.pending_activation.is_none());
        }
    }
}

#[cfg(test)]
mod optional_sacrifice_origin_tests {
    use super::*;
    #[test]
    fn cost_collection_keeps_optional_sacrifices_separate_from_mandatory_ones() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let player = PlayerId::from_index(0);
        let card = crate::card::CardBuilder::new(crate::ids::CardId::new(), "Cost origin fixture")
            .card_types(vec![crate::types::CardType::Sorcery]).build();
        let id = game.create_object_from_card(&card, player, Zone::Stack);
        let sacrifice = crate::cost::TotalCost::from_cost(crate::costs::Cost::sacrifice(ObjectFilter::creature().you_control()));
        let spell = game.object_mut(id).unwrap();
        spell.additional_cost = sacrifice.clone().into();
        spell.optional_costs.push(crate::cost::OptionalCost::custom("Casualty", sacrifice));
        let mut paid = OptionalCostsPaid::from_costs(&spell.optional_costs);
        paid.pay_times(0, 1);
        let steps = collect_spell_cost_steps(&game, id, player, &CastingMethod::Normal, &paid, &[], None, 0, Zone::Hand);
        let origins = steps.iter().filter_map(|step| match step {
            ActivationCostStep::Sacrifice { optional_cost_origin, .. } => Some(optional_cost_origin.clone()),
            _ => None,
        }).collect::<Vec<_>>();
        assert_eq!(origins, vec![None, Some(crate::cost::OptionalCostRef::from("Casualty"))]);
    }
}

fn bind_text_addition_origin(ability:&mut crate::ability::Ability,origin:crate::ids::StableId) {
    fn bind(filter:&mut crate::filter::ObjectFilter,origin:crate::ids::StableId)->bool{
        let mut changed=false;
        if filter.text_added_from_source {filter.text_added_from_source=false;filter.text_added_from_stable=Some(origin);changed=true;}
        for branch in &mut filter.any_of {changed|=bind(branch,origin);}
        changed
    }
    let crate::ability::AbilityKind::Static(static_ability)=&mut ability.kind else{return;};
    let Some(mut model)=static_ability.canonical_model() else{return;};
    if let ironsmith_core::StaticAbilityPayload::RuleRestriction{restriction,additional_restrictions,..}=&mut model.payload {
        let mut changed=false;
        for restriction in std::iter::once(restriction).chain(additional_restrictions.iter_mut()) {
            match restriction {
                crate::effect::Restriction::PreventDamageFrom{sources,..}=>changed|=bind(sources,origin),
                crate::effect::Restriction::PreventDamageFromTo{sources,recipients,..}=>{changed|=bind(sources,origin);changed|=bind(recipients,origin);}
                _=>{}
            }
        }
        if changed {
            *static_ability=crate::static_abilities::StaticAbility::from_model(model);
            // This restriction is now part of the receiving spell's text and
            // governs its exact text lineage while that spell is on the stack.
            if !ability.functional_zones.contains(&Zone::Stack){ability.functional_zones.push(Zone::Stack);}
        }
    }
}

/// Ordinary authored programs execute inside the existing casting transaction.
/// A suspended prompt restores both the physical game and all proposal-owned
/// bindings; the usual decision replay resumes the exact same proposal.
fn complete_cast_announcement_programs(
    game:&mut GameState,trigger_queue:&mut TriggerQueue,pending:&mut PendingCast,
    decision_maker:&mut impl DecisionMaker,
)->Result<(),GameLoopError> {
    if pending.announcement_programs_completed {return Ok(())}
    let checkpoint=(game.clone(),trigger_queue.clone(),pending.clone());
    let result=complete_cast_announcement_programs_inner(game,pending,decision_maker);
    if result.is_err() || decision_maker.awaiting_choice() {
        game.restore_execution_checkpoint(checkpoint.0,result.is_ok() && decision_maker.awaiting_choice());
        *trigger_queue=checkpoint.1;*pending=checkpoint.2;
    }
    result
}
fn complete_cast_announcement_programs_inner(
    game:&mut GameState,pending:&mut PendingCast,decision_maker:&mut impl DecisionMaker,
)->Result<(),GameLoopError> {
    // "As you cast this spell, ..." functions while the spell is being cast
    // (CR 601.2, 113.6b), whether printed or granted ("Spells you cast have
    // ..."), so a granted rule's default battlefield zone does not exclude it.
    let programs=game.current_abilities_shared(pending.spell_id).unwrap_or_default().iter().filter_map(|ability| {
        let crate::ability::AbilityKind::Static(rule)=&ability.kind else{return None};
        let ironsmith_core::StaticAbilityPayload::CastAnnouncementProgram {program}=&rule.compiled_model()?.payload else{return None};
        Some(program.clone())
    }).collect::<Vec<_>>();
    // "Spells you cast have "As you cast this spell, ..."": a permanent's
    // grant reaches the spell being cast (CR 601.2a); the spell is evaluated
    // as that prospective cast.
    let mut programs=programs;
    if let Some(spell)=game.object(pending.spell_id) {
        for &permanent in &game.battlefield {
            let Some(abilities) = game.current_abilities_shared(permanent) else { continue };
            for ability in abilities.iter() {
                let crate::ability::AbilityKind::Static(rule)=&ability.kind else{continue};
                let Some(spec)=rule.grant_spec() else{continue};
                let crate::grant::Grantable::Ability(granted)=&spec.grantable else{continue};
                let Some(ironsmith_core::StaticAbilityPayload::CastAnnouncementProgram {program})=granted.compiled_model().map(|model|&model.payload) else{continue};
                if programs.contains(program) || !rule.is_active(game,permanent) {continue;}
                let Some(permanent_object)=game.object(permanent) else{continue};
                let filter_ctx=game.filter_context_for(game.controller_of(permanent_object),Some(permanent))
                    .with_caster(Some(pending.caster)).with_prospective_cast(pending.spell_id);
                let mut filter=spec.filter.clone();filter.zone=None;
                if filter.matches_non_recursive(spell,&filter_ctx,game) {programs.push(program.clone());}
            }
        }
    }
    if programs.is_empty() {
        pending.announcement_programs_completed = true;
        return Ok(());
    }
    let mut ctx=crate::effects::ExecutionContext::new(pending.spell_id,pending.caster,decision_maker)
        .with_provenance(pending.provenance)
        .with_targets(pending.chosen_targets.iter().map(|target|match target {
            Target::Object(id)=>crate::effects::ResolvedTarget::Object(*id),
            Target::Player(id)=>crate::effects::ResolvedTarget::Player(*id),
        }).collect())
        .with_target_assignments(pending.chosen_target_assignments.clone())
        .with_tagged_objects(pending.tagged_objects.clone());
    ctx.x_value=pending.x_value;
    ctx.optional_costs_paid=pending.optional_costs_paid.clone();
    ctx.effect_outcomes=pending.effect_outcomes.clone();
    for program in programs {
        let output=super::stack_resolution::execute_resolution_program_with_outputs_typed(
            game,&mut ctx,pending.caster,pending.spell_id,&program,None,&pending.chosen_target_assignments,
        ).map_err(GameLoopError::ExecutionFailed)?;
        if ctx.decision_maker.awaiting_choice() {return Ok(())}
        for event in output.events {game.queue_trigger_event(event.provenance(),event);}
        pending.completed_outputs.retain_completed(output.outputs);
    }
    pending.tagged_objects=ctx.tagged_objects.clone();
    pending.effect_outcomes=ctx.effect_outcomes.clone();
    pending.announcement_programs_completed=true;
    Ok(())
}

fn additional_spell_target_budget(game:&GameState, chooser:PlayerId, spell:ObjectId, caster:PlayerId)->usize {
    let Some(spell_object)=game.object(spell) else {return 0};
    game.battlefield.iter().filter_map(|host| {
        let object=game.object(*host)?;
        if game.controller_of(object)!=chooser || game.is_phased_out(*host) {return None;}
        // Target announcement precedes StackEntry publication. Establish
        // this exact provisional spell and its ACTUAL caster, independently
        // of which player the instruction designates to choose targets.
        let mut context = None;
        let abilities = game.current_abilities_shared(*host)?;
        Some(abilities.iter().filter_map(|ability| {
            let crate::ability::AbilityKind::Static(ability)=&ability.kind else {return None};
            let (filter,amount)=ability.additional_spell_targets_spec()?;
            let context = context.get_or_insert_with(|| {
                game.filter_context_for(chooser, Some(*host))
                    .with_caster(Some(caster)).with_prospective_cast(spell)
            });
            filter.matches(spell_object,context,game).then_some(amount as usize)
        }).fold(0usize,usize::saturating_add))
    }).fold(0usize,usize::saturating_add)
}

fn target_count_probe(spec:&crate::target::ChooseSpec,count:usize)->crate::target::ChooseSpec {
    use crate::target::ChooseSpec;
    match spec {
        ChooseSpec::SurfaceHinted{spec,hints}=>ChooseSpec::SurfaceHinted{spec:Box::new(target_count_probe(spec,count)),hints:hints.clone()},
        ChooseSpec::Target(spec)=>ChooseSpec::Target(Box::new(target_count_probe(spec,count))),
        ChooseSpec::WithCount(inner,_) | ChooseSpec::WithCountValue(inner,_,_)=>ChooseSpec::WithCount(inner.clone(),crate::effect::ChoiceCount::exactly(count)),
        _=>ChooseSpec::WithCount(Box::new(spec.clone()),crate::effect::ChoiceCount::exactly(count)),
    }
}

fn expand_target_requirement(game:&GameState, requirement:&mut TargetRequirement,budget:usize) {
    let Some(original_max)=requirement.max_targets else {return};
    if budget==0 {return;}
    requirement.max_targets=Some(original_max.saturating_add(budget));
    requirement.additional_target_budget=budget;
    if !requirement.legal_target_sets.is_empty() {
        let mut sets=requirement.legal_target_sets.clone();
        for count in original_max.saturating_add(1)..=original_max.saturating_add(budget).min(requirement.legal_targets.len()) {
            sets.extend(crate::targeting::legal_target_sets_for_spec(game,&target_count_probe(&requirement.spec,count),&requirement.legal_targets));
        }
        requirement.legal_target_sets=sets;
    }
}

#[cfg(test)]
mod additional_target_announcement_context_tests {
    use super::*;
    fn provider(game:&mut GameState,controller:PlayerId,cast_by:Option<crate::target::PlayerFilter>)->ObjectId {
        let mut filter=crate::target::ObjectFilter::default();
        filter.zone=Some(Zone::Stack);
        filter.stack_kind=Some(crate::filter::StackObjectKind::Spell);
        filter.card_types=vec![crate::types::CardType::Instant,crate::types::CardType::Sorcery];
        filter.cast_by=cast_by;
        let definition=crate::cards::builders::CardDefinitionBuilder::new(crate::CardId::new(),"Independent target provider")
            .card_types(vec![crate::types::CardType::Creature])
            .with_ability(crate::ability::Ability::static_ability(crate::static_abilities::StaticAbility::from_model(
                crate::static_abilities::CompiledStaticAbility::additional_spell_targets(filter,1)))).build();
        game.create_object_from_definition(&definition,controller,Zone::Battlefield)
    }
    fn spell(game:&mut GameState,caster:PlayerId,card_type:crate::types::CardType)->ObjectId {
        let definition=crate::cards::builders::CardDefinitionBuilder::new(crate::CardId::new(),"Independent provisional spell")
            .card_types(vec![card_type]).build();
        game.create_object_from_definition(&definition,caster,Zone::Stack)
    }
    #[test]
    fn target_modifier_reads_exact_provisional_spell_before_stack_entry_exists() {
        let a=PlayerId(0);let b=PlayerId(1);
        let mut game=GameState::new(vec!["A".into(),"B".into()],20);
        provider(&mut game,a,None);
        let instant=spell(&mut game,a,crate::types::CardType::Instant);
        let sorcery=spell(&mut game,a,crate::types::CardType::Sorcery);
        let creature=spell(&mut game,a,crate::types::CardType::Creature);
        assert!(game.stack.is_empty());
        assert_eq!(additional_spell_target_budget(&game,a,instant,a),1);
        assert_eq!(additional_spell_target_budget(&game,a,sorcery,a),1);
        assert_eq!(additional_spell_target_budget(&game,a,creature,a),0);
        assert_eq!(additional_spell_target_budget(&game,b,instant,a),0);
        assert!(game.stack.is_empty(),"budget discovery cannot publish a fake stack entry");
    }
    #[test]
    fn target_chooser_and_actual_spell_caster_keep_distinct_roles() {
        let a=PlayerId(0);let b=PlayerId(1);
        let mut game=GameState::new(vec!["A".into(),"B".into()],20);
        provider(&mut game,b,Some(crate::target::PlayerFilter::Specific(a)));
        let instant=spell(&mut game,a,crate::types::CardType::Instant);
        assert_eq!(additional_spell_target_budget(&game,b,instant,a),1);
        assert_eq!(additional_spell_target_budget(&game,b,instant,b),0);
    }
}
