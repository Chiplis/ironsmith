// SPDX-License-Identifier: GPL-3.0-or-later
//! FogAi, including its early reservation and the independent combat check.
use super::*;
use ironsmith::{
    costs::PaymentReason,
    mana_payment::{ManaPaymentRequest, plan_first_mana_payment},
    prevention::{DamageFilter, PreventionTarget},
};
use ironsmith_core::{OptionalCostKind, effect_capabilities::EffectKind as K};

#[derive(Clone, Debug)]
pub(super) struct Reservation {
    pub card: ObjectId,
    sources: Vec<ObjectId>,
}

fn declare(g: &GameState) -> bool {
    matches!(g.turn.phase, Phase::Beginning | Phase::FirstMain)
        || matches!(
            g.turn.step,
            Some(Step::BeginCombat | Step::DeclareAttackers)
        )
}

pub(super) fn reserved(g: &GameState, m: &Memory, source: ObjectId) -> bool {
    m.fog.as_ref().is_some_and(|fog| {
        g.object(fog.card)
            .is_some_and(|o| matches!(o.zone, Zone::Battlefield | Zone::Hand))
            && (declare(g) || g.current_controller(fog.card) == Some(g.turn.active_player))
            && fog.sources.contains(&source)
    })
}

fn prepare(g: &GameState, p: PlayerId, o: &Object, memory: &mut Memory) {
    if memory.fog.is_some() || (g.turn.active_player != p && !declare(g)) {
        return;
    }
    let Some(cost) = o.mana_cost.as_deref().filter(|_| o.zone == Zone::Hand) else {
        return;
    };
    let mut request = ManaPaymentRequest::new(p, o.id, PaymentReason::CastSpell, cost.clone())
        .with_spend_policy(g.mana_spend_policy_for_cast(p, Some(o.id)));
    // hasAFogEffect tests affordability while projecting blocks. Its
    // payment leaves the tap sources marked in PAYS_TAP_COST when
    // reserveManaSources asks for a second assignment.
    let Ok(plan) = plan_first_mana_payment(g, &request) else {
        return;
    };
    request
        .preferences
        .excluded_sources
        .extend(plan.mana_ability_steps.iter().map(|s| s.source));
    if !forecast::Forecast::new(g, p).needs_fog(memory, plan.mana_ability_steps.len()) {
        return;
    }
    let Ok(other) = plan_first_mana_payment(g, &request) else {
        return;
    };
    let sources: Vec<_> = other.mana_ability_steps.iter().map(|s| s.source).collect();
    for _ in &sources {
        memory.percent_roll();
    }
    if !sources.is_empty() {
        memory.fog = Some(Reservation {
            card: o.id,
            sources,
        });
    }
}

/// FogAi's SeriousDamage logic: an activated "prevent all combat damage
/// this turn" paid by removing a +1/+1 counter from its source.
pub(super) fn serious_damage(o: &Object) -> bool {
    o.zone == Zone::Battlefield
        && o.abilities.iter().any(|a| {
            let AbilityKind::Activated(a) = &a.kind else {
                return false;
            };
            Plan::from_program(&a.effects).kind == Some(K::PreventAllCombatDamageEffect)
                && costs::components(a.mana_cost.costs()).iter().any(|x| {
                    matches!(
                        x,
                        costs::Part::RemoveCounter(
                            ironsmith::object::CounterType::PlusOnePlusOne,
                            _
                        )
                    )
                })
        })
}

pub(super) fn use_now(g: &GameState, p: PlayerId, id: ObjectId, memory: &mut Memory) -> bool {
    let Some(o) = g.object(id) else { return false };
    if g.effect_store.prevention_effects.shields().iter().any(|s| {
        s.amount_remaining.is_none()
            && matches!(s.protected, PreventionTarget::All)
            && (s.damage_filter == DamageFilter::combat() || s.damage_filter == DamageFilter::all())
    }) {
        return false;
    }
    if memory
        .fog
        .as_ref()
        .is_some_and(|f| g.object(f.card).is_none())
    {
        memory.fog = None;
    }
    if memory.fog.as_ref().is_some_and(|f| f.card == id)
        && g.turn.active_player != p
        && spell::threat::on_board(g, id, Role::Save)
    {
        memory.fog = None;
        return true;
    }
    prepare(g, p, o, memory);
    if !g.stack.is_empty()
        || g.combat.is_none()
        || g.turn.step != Some(Step::DeclareBlockers)
        || !g.are_opponents(p, g.turn.active_player)
    {
        return false;
    }
    let who = &g.players[p.index()];
    let (_, [damage, poison]) = permanent::incoming_damage(g, p);
    if damage > 2 {
        if o.optional_costs
            .iter()
            .any(|c| c.kind == OptionalCostKind::Buyback)
            && g.battlefield
                .iter()
                .filter(|&&b| {
                    g.current_controller(b) == Some(p)
                        && g.calculated_card_types(b).contains(&CardType::Land)
                })
                .take(4)
                .count()
                == 4
        {
            return true;
        }
        let copies = who
            .hand
            .iter()
            .filter(|&&i| {
                g.object(i)
                    .and_then(|o| o.spell_effect.as_deref())
                    .is_some_and(|program| {
                        Plan::from_program(program).kind == Some(K::PreventAllCombatDamageEffect)
                    })
            })
            .take(3)
            .count();
        if copies == 3 {
            return true;
        }
    }
    // AILogic$ SeriousDamage (Spike Weaver): the fog is an activation that
    // removes a +1/+1 counter from its source. Integer division as in Java.
    if serious_damage(o) {
        let life = who.life;
        if damage > life / 4 || damage >= 5 || life < who.starting_life as i32 / 3 {
            return true;
        }
    }
    g.can_lose_game(p)
        && ((poison > 0 && poison + who.poison_counters as i32 > 7 && g.can_get_poison_counters(p))
            || g.can_lose_life(p)
                && who.life.saturating_sub(damage) < memory.danger_threshold().min(who.life))
}
