// SPDX-License-Identifier: GPL-3.0-or-later
//! AiController.chooseCardsToDelve and PlayerControllerAi's convoke,
//! improvise and waterbend choices. The engine still proves every payment.
use super::*;
use ironsmith::{
    costs::PaymentReason,
    mana_payment::{
        ManaPaymentPlan, ManaPaymentRequest, ManaPaymentSourceKind as Kind,
        PlannedPipPayment as Paid, RequiredAlternativePayment as Required, plan_first_mana_payment,
    },
};

fn blockers(g: &GameState, p: PlayerId, m: &mut Memory) -> Vec<ObjectId> {
    let attackers: Vec<ObjectId> = if let Some(combat) = &g.combat
        && p != g.turn.active_player
    {
        combat.attackers.iter().map(|a| a.creature).collect()
    } else {
        let Some(q) = multiplayer::preferred(g, p, false, m) else {
            return vec![];
        };
        g.battlefield
            .iter()
            .copied()
            .filter(|&id| {
                g.current_controller(id) == Some(q)
                    && g.current_is_creature(id)
                    && !g.is_phased_out(id)
                    && !g.object_has_static_ability_id(id, Key::Defender)
                    && !g.object_has_static_ability_id(id, Key::CantAttack)
            })
            .collect()
    };
    if attackers.is_empty() {
        return vec![];
    }
    let options = attackers
        .into_iter()
        .filter_map(|id| {
            let a = g.object(id)?;
            let legal = g
                .battlefield
                .iter()
                .copied()
                .filter(|&b| {
                    g.current_controller(b) == Some(p)
                        && !g.is_tapped(b)
                        && combat::legal_block(g, id, b)
                })
                .map(|b| (b, String::new()))
                .collect();
            Some(BlockerOptionContext {
                attacker: id,
                attacker_name: String::new(),
                valid_blockers: legal,
                min_blockers: ironsmith::rules::combat::minimum_blockers_with_game(a, g).max(1),
            })
        })
        .collect();
    combat::blockers(g, &BlockersContext::new(p, options), m)
        .into_iter()
        .map(|a| a.blocker)
        .collect()
}

pub(super) fn select(
    g: &GameState,
    request: &ManaPaymentRequest,
    kind: Kind,
    m: &mut Memory,
) -> Vec<ObjectId> {
    let p = request.payer;
    let generic = request.cost.generic_mana_total_at_x(request.x_value) as usize;
    let available = |id: &ObjectId| !request.preferences.excluded_sources.contains(id);
    if kind == Kind::Delve {
        let mut cards: Vec<_> = g.players[p.index()]
            .graveyard
            .iter()
            .copied()
            .filter(available)
            .filter(|id| !request.reserved_graveyard_sources.contains(id))
            .collect();
        // Stable order keeps the first noncreature and the first tied worst creature.
        cards.sort_by_cached_key(|&id| {
            g.object(id)
                .filter(|o| o.is_creature())
                .map(|_| body(g, id).value)
        });
        cards.truncate(generic);
        return cards;
    }
    let ours = g.turn.active_player == p;
    let before = matches!(g.turn.phase, Phase::Beginning | Phase::FirstMain)
        || g.turn.step == Some(Step::BeginCombat);
    if ours && before && kind != Kind::Improvise {
        return vec![];
    }
    let mut cards: Vec<_> = g
        .battlefield
        .iter()
        .copied()
        .filter(available)
        .filter(|&id| {
            let Some(o) = g.object(id) else { return false };
            if g.controller_of(o) != p
                || g.is_phased_out(id)
                || g.is_tapped(id)
                || request.reserved_tap_sources.contains(&id)
            {
                return false;
            }
            let creature = g.current_is_creature(id);
            let artifact = g.calculated_card_types(id).contains(&CardType::Artifact);
            let eligible = match kind {
                Kind::Convoke => creature,
                Kind::Improvise => artifact && !(creature && ours && before),
                Kind::Waterbend => creature || artifact,
                _ => false,
            };
            eligible
                && !g
                    .current_abilities(id)
                    .as_deref()
                    .unwrap_or(&o.abilities)
                    .iter()
                    .any(|a| a.is_mana_ability())
        })
        .collect();
    if !cards.is_empty()
        && (ours && !before || !ours && (before || g.turn.step == Some(Step::DeclareAttackers)))
    {
        let reserved = blockers(g, p, m);
        let threatened: Vec<_> = reserved
            .iter()
            .copied()
            .filter(|id| cards.contains(id) && spell::threat::on_board(g, *id, Role::Other))
            .collect();
        cards.retain(|id| !reserved.contains(id));
        cards.extend(threatened);
    }
    let mut chosen = Vec::new();
    if kind == Kind::Convoke {
        for pip in request.cost.pips() {
            if let Some(n) = cards.iter().position(|&id| {
                g.current_colors(id).is_some_and(|colors| {
                    pip.iter()
                        .any(|s| s.unit_color().is_some_and(|c| colors.contains(c)))
                })
            }) {
                chosen.push(cards.remove(n));
            }
        }
    }
    chosen.extend(cards.into_iter().take(generic));
    chosen
}

// Ask for the same sources as Java, once per payment. Preserve explicit
// requirements, and let the caller retain the existing legal plan if the
// compiler's cost restrictions make the preferred assignment impossible.
pub(super) fn reconsider(
    g: &GameState,
    request: &ManaPaymentRequest,
    plan: &ManaPaymentPlan,
    m: &Memory,
) -> Option<(ManaPaymentRequest, ManaPaymentPlan)> {
    let prefs = &request.preferences;
    if !plan.payable
        || !matches!(request.reason, PaymentReason::CastSpell)
        || !prefs.required_alternatives.is_empty()
        || !prefs.required_sources.is_empty()
        || !prefs.required_activations.is_empty()
    {
        return None;
    }
    let spell = g.object(request.source)?;
    let kind = if ironsmith::decision::spell_has_delve(g, spell) {
        Kind::Delve
    } else if ironsmith::decision::spell_has_convoke(g, spell) {
        Kind::Convoke
    } else if ironsmith::decision::spell_has_improvise(g, spell) {
        Kind::Improvise
    } else if plan
        .allocations
        .iter()
        .any(|a| matches!(a.payment, Paid::Waterbend(_)))
    {
        Kind::Waterbend
    } else {
        return None;
    };
    let chosen = select(g, request, kind, &mut m.clone());
    let used: Vec<_> = plan
        .allocations
        .iter()
        .filter_map(|a| match a.payment {
            Paid::Delve(id) | Paid::Convoke(id) | Paid::Improvise(id) | Paid::Waterbend(id) => {
                Some(id)
            }
            _ => None,
        })
        .collect();
    if chosen.len() == used.len() && chosen.iter().all(|id| used.contains(id)) {
        return None;
    }
    let mut req = request.clone();
    req.preferences.required_alternatives = chosen
        .iter()
        .map(|&source| Required { source, kind })
        .collect();
    for id in used {
        if !chosen.contains(&id) {
            req.preferences.excluded_sources.push(id);
        }
    }
    req.preferences.normalize();
    if req.preferences == *prefs {
        return None;
    }
    let next = plan_first_mana_payment(g, &req).ok()?;
    next.payable.then_some((req, next))
}

// ComputerUtil.chooseExileFromList. Forage pays with three cards in one
// prompt. Exiling cards as an additional cost can use individual prompts.
pub(super) fn exile(g: &GameState, c: &SelectObjectsContext, m: &Memory) -> Option<Vec<ObjectId>> {
    if c.min == 0 || c.max != Some(c.min) || c.aggregate_constraint.is_some() {
        return None;
    }
    let mut ids: Vec<_> = c
        .candidates
        .iter()
        .filter(|x| x.legal)
        .map(|x| x.id)
        .collect();
    if ids.len() < c.min
        || !ids
            .iter()
            .all(|id| g.players[c.player.index()].graveyard.contains(id))
    {
        return None;
    }
    let ordinary = c.cost_payment.is_some() && c.description.to_ascii_lowercase().contains("exile");
    if !ordinary
        && !(c.min == 3 && (c.cost_payment.is_some() || Plan::current(g, c.source?, m).forage))
    {
        return None;
    }
    ids.sort_by_cached_key(|&id| evaluate::combat_power(g, id));
    ids.truncate(c.min);
    let mut selected = c.clone();
    selected.candidates.retain(|x| ids.contains(&x.id));
    fallback::objects(g, &selected)?;
    Some(ids)
}

// ComputerUtil.chooseCollectEvidence sorts by descending mana value,
// reverses the entire list (including ties), then takes a prefix.
pub(super) fn evidence(g: &GameState, c: &SelectObjectsContext) -> Option<Vec<ObjectId>> {
    let bounds = c.aggregate_constraint.as_ref()?;
    if bounds.metric != ironsmith::effect::ChoiceAggregateMetric::ManaValue || c.min != 0 {
        return None;
    }
    let mut required = bounds.minimum.as_ref()?.constant_integer()?;
    let grave = &g.players[c.player.index()].graveyard;
    let mut ids: Vec<_> = c
        .candidates
        .iter()
        .filter(|v| v.legal)
        .map(|v| v.id)
        .collect();
    if ids.iter().any(|id| !grave.contains(id)) {
        return None;
    }
    ids.sort_by_cached_key(|&id| {
        (
            g.object(id).map(mana_value),
            std::cmp::Reverse(grave.iter().position(|x| *x == id)),
        )
    });
    let mut chosen = Vec::new();
    for id in ids {
        if required <= 0 {
            break;
        }
        required = required.saturating_sub(i64::from(mana_value(g.object(id)?)));
        chosen.push(id);
    }
    if required > 0 || c.max.is_some_and(|n| chosen.len() > n) {
        return None;
    }
    let mut check = c.clone();
    check.candidates.retain(|x| chosen.contains(&x.id));
    check.min = chosen.len();
    check.max = Some(chosen.len());
    check.allow_partial_completion = false;
    fallback::objects(g, &check)?;
    Some(chosen)
}

/// Reality Smasher: a trigger on becoming a target that counters the spell
/// unless its controller discards a card. ComputerUtil.getCardPreference
/// then pays with the worst card instead of declining.
pub(super) fn discard_ward(g: &GameState, source: ObjectId) -> bool {
    use ironsmith::effects::{CounterEffect, UnlessPaysEffect};
    use ironsmith_core::trigger_model::TriggerKind as T;
    fn ward(e: &ironsmith::Effect, depth: u8) -> bool {
        if depth > 16 {
            return false;
        }
        let e = cards::instruction(e);
        if let Some(u) = e.downcast_ref::<UnlessPaysEffect>() {
            return u.effects.iter().any(|e| {
                cards::instruction(e)
                    .downcast_ref::<CounterEffect>()
                    .is_some()
            }) && costs::parts(&u.cost)
                .is_some_and(|p| p.iter().any(|x| matches!(x, costs::Part::Discard(..))));
        }
        let mut found = false;
        e.visit_child_effects(&mut |child| found = found || ward(child, depth + 1));
        found
    }
    g.current_abilities(source)
        .unwrap_or_default()
        .iter()
        .any(|a| {
            let AbilityKind::Triggered(t) = &a.kind else {
                return false;
            };
            matches!(
                t.trigger.compiled_model().map(|m| &m.kind),
                Some(
                    T::BecomesTargeted
                        | T::BecomesTargetedObject { .. }
                        | T::BecomesTargetedBySpell { .. }
                        | T::BecomesTargetedByStackObject { .. }
                        | T::BecomesTargetedObjectByStackObject { .. }
                )
            ) && t
                .effects
                .segments
                .iter()
                .flat_map(|s| &s.default_effects)
                .any(|e| ward(e, 0))
        })
}

/// checkDiscardCost for a discard-ward source: every discard finds a card.
pub(super) fn ward_discard_ok(
    g: &GameState,
    p: PlayerId,
    source: ObjectId,
    parts: &[costs::Part],
) -> bool {
    let n: u32 = parts
        .iter()
        .map(|x| match x {
            costs::Part::Discard(n, None) => *n,
            _ => 0,
        })
        .sum();
    discard_ward(g, source) && g.players[p.index()].hand.len() >= n as usize
}

/// The worst card of the list when a discard-ward source asks.
pub(super) fn ward_discard(
    g: &GameState,
    source: Option<ObjectId>,
    ids: &[ObjectId],
) -> Option<ObjectId> {
    discard_ward(g, source?)
        .then(|| tribute::worst(g, ids))
        .flatten()
}
