// SPDX-License-Identifier: GPL-3.0-or-later
//! ComputerUtilAbility.saEvaluator and sortCreatureSpells.
use super::*;
use ironsmith::ability::{PresentationKeyword as Keyword, PresentationLabel};
use std::cmp::Reverse;

// AiController.chooseSpellAbilityToPlay normally passes on its own
// stack entry. Recognize the exceptions from the compiled instructions
// and the cost actually paid, including an evoke sacrifice trigger.
pub(super) fn copy_only(g: &GameState, p: PlayerId) -> bool {
    let Some(top) = g.stack.last().filter(|s| s.controller == p) else {
        return false;
    };
    if let Some(ability) = top.ability_effects.as_ref() {
        let plan = Plan::from_program(ability);
        if plan.reorder_top
            || (top.triggering_event.is_some()
                && plan.kind
                    == Some(ironsmith_core::effect_capabilities::EffectKind::SacrificeEffect)
                && g.object(top.object_id)
                    .is_some_and(|o| o.optional_costs_paid.was_paid_label("Evoke")))
        {
            return false;
        }
    }
    true
}

pub(super) fn copies_spell(g: &GameState, action: &LegalAction) -> bool {
    use ironsmith_core::effect_capabilities::EffectKind as K;
    let copy = |program: &ironsmith::resolution::ResolutionProgram| {
        matches!(
            Plan::from_program(program).kind,
            Some(K::CopySpellEffect | K::CopySpellForEachTargetEffect)
        )
    };
    match *action {
        LegalAction::CastSpell { spell_id, .. } => {
            !g.is_face_down(spell_id)
                && g.object(spell_id)
                    .and_then(|o| o.spell_effect.as_deref())
                    .is_some_and(copy)
        }
        LegalAction::ActivateAbility {
            source,
            ability_index,
        } => g
            .current_ability(source, ability_index)
            .is_some_and(|a| matches!(&a.kind,AbilityKind::Activated(act) if copy(&act.effects))),
        _ => false,
    }
}

fn storm(o: &Object) -> bool {
    o.abilities.iter().any(|a| {
        matches!(&a.kind,AbilityKind::Triggered(t)
        if matches!(t.presentation_label,Some(PresentationLabel::Keyword(Keyword::Storm))))
    })
}

pub(super) fn build_storm(g: &GameState, p: PlayerId, o: &Object, profile: Profile) -> bool {
    let settings = profile.settings();
    settings.storm_min > g.turn_store.turn_history.total_spells_cast_this_turn()
        && storm(o)
        && g.players[p.index()].hand.iter().any(|&id| {
            g.object(id)
                .is_some_and(|card| !card.is_land() && !storm(card))
        })
}

#[derive(Clone, Copy)]
struct Rank {
    band: u8,
    score: i32,
    creature: Option<i32>,
}

fn rank(g: &GameState, p: PlayerId, a: &LegalAction, profile: Profile) -> Rank {
    use LegalAction::*;
    let last = Rank {
        band: 0,
        score: 0,
        creature: None,
    };
    let (source, cost, spell, plan) = match *a {
        SpecialAction(ironsmith::SpecialAction::RollPlanarDie) if !planar::low_priority(g) => {
            let cost = g.planar_die_roll_cost(p).unwrap_or_default();
            return Rank {
                band: if cost == 0 { 3 } else { 2 },
                score: cost.min(10000) as i32,
                creature: None,
            };
        }
        PlayLand { .. } | PlayLandBackFace { .. } => return Rank { band: 5, ..last },
        CastSpell {
            spell_id,
            ref casting_method,
            ..
        } => {
            let Some(o) = g.object(spell_id) else {
                return last;
            };
            let cost = if let ironsmith::CastingMethod::Alternative(i) = casting_method
                && let Some(c) = o.alternative_casts.get(*i).and_then(|alt| alt.total_cost())
            {
                c.costs()
                    .iter()
                    .filter_map(|x| x.mana_cost_ref())
                    .map(|m| m.mana_value().min(10000) as i32)
                    .sum()
            } else {
                mana_value(o)
            };
            (
                spell_id,
                cost,
                true,
                o.spell_effect
                    .as_deref()
                    .map(Plan::from_program)
                    .unwrap_or_default(),
            )
        }
        ActivateManaAbility {
            source,
            ability_index,
        }
        | ActivateAbility {
            source,
            ability_index,
        } => {
            let Some(ab) = g.current_ability(source, ability_index) else {
                return last;
            };
            let AbilityKind::Activated(act) = &ab.kind else {
                return last;
            };
            if ab.is_mana_ability() && !nyx::matches(act) {
                return last;
            }
            let cost = act
                .mana_cost
                .costs()
                .iter()
                .filter_map(|x| x.mana_cost_ref())
                .map(|m| m.mana_value().min(10000) as i32)
                .sum();
            let plan = Plan::from_program(&act.effects);
            if loyalty::sweeper(act, &plan) {
                return Rank {
                    band: 3,
                    score: 1,
                    creature: None,
                };
            }
            (source, cost, false, plan)
        }
        _ => return last,
    };
    let Some(o) = g.object(source) else {
        return last;
    };
    let mut score = cost + i32::from(o.is_creature());
    // AIPriorityModifier: Forge authors 9 on the cards that copy your next
    // instant or sorcery or each one you cast (Doublecast, Sevinne).
    if o.spell_effect
        .as_deref()
        .is_some_and(spell::delayed::copies_next)
        || spell::delayed::copies_casts(o)
    {
        score += 9;
    }
    // EndOfTurnLeavePlay: use the abilities of a permanent before it leaves.
    if g.battlefield.contains(&source) && permanent::leaves_at_end(o) {
        score += 1;
    }
    if o.has_subtype(ironsmith::Subtype::Equipment)
        && !g.battlefield.iter().any(|&id| {
            g.current_controller(id) == Some(p)
                && g.calculated_card_types(id).contains(&CardType::Creature)
        })
    {
        score -= 9;
    }
    if storm(o) {
        score -= profile.settings().storm_penalty
    }
    if plan.primary == Role::Destroy && plan.mass {
        score += 4
    }
    score += free_spell::bonus(o);
    // AiController.chooseCounterSpell keeps the playable counter with the
    // highest counterSpellRestriction (the first on ties, as the stable
    // sort does). getPossibleETBCounters follows only when none is played.
    if !g.stack.is_empty() {
        if plan.primary == Role::Counter {
            score = counter_pick::restriction(g, p, a);
        } else if spell && counter_pick::etb_counter(o) {
            score = i32::MIN / 2 + cost;
        }
    }
    let band = if !g.stack.is_empty()
        && (plan.primary == Role::Counter || spell && counter_pick::etb_counter(o))
    {
        4
    } else if cost == 0 && plan.primary != Role::Ritual {
        3
    } else {
        2
    };
    // evaluateCreature(host,true,false) omits the usual 5 points per
    // mana value. Use Java Math.round's floor(x+0.5), even for negatives.
    let creature = (spell && o.is_creature()).then(|| {
        let value = body(g, source).value - 5 * mana_value(o);
        score + (value as f32 / (10.5 + score.abs() as f32) + 0.5).floor() as i32
    });
    Rank {
        band,
        score,
        creature,
    }
}

/// Creature value only affects the order within creature slots. A single
/// combined sort would move unrelated spells across those slots.
pub(super) fn sort(g: &GameState, p: PlayerId, actions: &mut [&LegalAction], profile: Profile) {
    if actions
        .iter()
        .filter(|a| !matches!(a, LegalAction::PassPriority))
        .take(2)
        .count()
        < 2
    {
        return;
    }
    let mut ranked: Vec<_> = actions
        .iter()
        .map(|&a| (a, rank(g, p, a, profile)))
        .collect();
    ranked.sort_by_key(|(_, r)| Reverse((r.band, r.score)));
    let mut creatures: Vec<_> = ranked
        .iter()
        .filter_map(|&(a, r)| Some((a, r.band, r.creature?)))
        .collect();
    creatures.sort_by_key(|&(_, band, value)| Reverse((band, value)));
    let mut order = creatures.into_iter();
    for (slot, (a, r)) in actions.iter_mut().zip(ranked) {
        *slot = if r.creature.is_some() {
            order.next().unwrap().0
        } else {
            a
        };
    }
}

// AiController.canPlayAndPayFor asks whether a spell is worth casting
// before checking payment. Include the omitted, too-expensive cards in
// the same traversal. They must never become selectable actions.
pub(super) fn probes(g: &GameState, p: PlayerId, legal: &[&LegalAction]) -> Vec<LegalAction> {
    if g.stack.last().is_some_and(|s| s.controller == p) {
        return Vec::new();
    }
    let main = g.turn.active_player == p
        && g.stack.is_empty()
        && matches!(g.turn.phase, Phase::FirstMain | Phase::NextMain);
    let open = crate::interaction::mana_up(g, p.index());
    g.players[p.index()]
        .hand
        .iter()
        .filter_map(|&id| {
            let o = g.object(id)?;
            if o.is_land()
                || (!main
                    && !o.card_types.contains(&CardType::Instant)
                    && !o.has_static_ability_id(Key::Flash))
                || g.is_face_down(id)
                || o.mana_cost.as_deref()?.has_x()
                || mana_value(o) as usize <= open
                || legal.iter().any(|a| hand_spell(a) == Some(id))
            {
                return None;
            }
            Some(LegalAction::CastSpell {
                spell_id: id,
                from_zone: Zone::Hand,
                casting_method: ironsmith::CastingMethod::Normal,
            })
        })
        .collect()
}

pub(super) fn hand_spell(a: &LegalAction) -> Option<ObjectId> {
    match *a {
        LegalAction::CastSpell {
            spell_id,
            from_zone: Zone::Hand,
            casting_method: ironsmith::CastingMethod::Normal,
        } => Some(spell_id),
        _ => None,
    }
}

// Each mana source considered by ComputerUtilMana consumes a reservation
// roll. On a failed generic payment every available source is considered.
pub(super) fn payment(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    cost: &ironsmith::ManaCost,
    memory: &mut Memory,
) -> Option<usize> {
    payment_decision(g, p, id, cost, memory).0
}

// Only a deliberate refusal suppresses a cast from the legal menu. A
// failed standalone estimate can miss cost reductions or alternate costs.
pub(super) fn payment_decision(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    cost: &ironsmith::ManaCost,
    memory: &mut Memory,
) -> (Option<usize>, bool) {
    let request = ironsmith::mana_payment::ManaPaymentRequest::new(
        p,
        id,
        ironsmith::costs::PaymentReason::CastSpell,
        cost.clone(),
    )
    .with_spend_policy(g.mana_spend_policy_for_cast(p, Some(id)));
    if mana_order::declines(g, &request, &[]) {
        return (None, true);
    }
    probe_payment(g, p, cost, request, memory)
}

pub(super) fn activation_cost(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    act: &ironsmith::ability::ActivatedAbility,
    memory: &mut Memory,
) -> bool {
    use ironsmith::{
        costs::{CostContext, PaymentReason},
        mana_payment::ManaPaymentRequest,
    };
    let costs = act.mana_cost.costs();
    // ComputerUtilCost resolves the mana check before the other
    // costs, even if a tap cost will ultimately fail.
    for mana in costs.iter().filter_map(|cost| cost.mana_cost_ref()) {
        let request = ManaPaymentRequest::new(p, id, PaymentReason::ActivateAbility, mana.clone());
        if probe_payment(g, p, mana, request, memory).0.is_none() {
            return false;
        }
    }
    let mut dm = ironsmith::decision::CliDecisionMaker;
    let ctx = CostContext::new(id, p, &mut dm).with_reason(PaymentReason::ActivateAbility);
    costs
        .iter()
        .filter(|c| !c.is_mana_cost())
        .all(|c| c.can_pay(g, &ctx).is_ok())
}

fn probe_payment(
    g: &GameState,
    p: PlayerId,
    cost: &ironsmith::ManaCost,
    mut request: ironsmith::mana_payment::ManaPaymentRequest,
    memory: &mut Memory,
) -> (Option<usize>, bool) {
    use ironsmith::mana_payment::plan_first_mana_payment;
    let mut plan = plan_first_mana_payment(g, &request).ok();
    if let Some(proposed) = &plan
        && let Some((adjusted, next)) = payment::reconsider(g, &request, proposed, memory)
    {
        request = adjusted;
        plan = Some(next);
    }
    if g.turn.step == Some(Step::DeclareBlockers)
        && g.turn.active_player == p
        && plan
            .as_ref()
            .is_some_and(|p| !p.mana_ability_steps.is_empty())
    {
        memory.trick_mana.clear();
    }
    let mut declined = false;
    let mut reserved = 0;
    if let Some(ref proposed) = plan
        && let Some(req) = lotus::exclude(g, &request, proposed, memory)
    {
        reserved = req
            .preferences
            .excluded_sources
            .iter()
            .filter(|&&source| trick::reserved(g, memory, source))
            .count();
        plan = plan_first_mana_payment(g, &req).ok();
        declined = plan.is_none();
    }
    let sources = plan.map(|p| p.mana_ability_steps.len());
    for _ in 0..sources.unwrap_or_else(|| {
        // Even a failed probe visits mana creatures and artifacts.
        // Multiple modes of the same source cannot pay two shards.
        ironsmith::mana_payment::immediate_manual_mana_abilities_checked(g, &request)
            .map(|sources| {
                sources
                    .into_iter()
                    .map(|(id, _)| id)
                    .collect::<std::collections::HashSet<_>>()
                    .len()
            })
            .unwrap_or_else(|_| crate::interaction::mana_up(g, p.index()))
            .saturating_sub(reserved)
            .min(cost.mana_value() as usize)
    }) {
        memory.percent_roll();
    }
    (sources, declined)
}
