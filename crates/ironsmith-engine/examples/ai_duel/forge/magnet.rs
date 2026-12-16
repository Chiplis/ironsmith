// SPDX-License-Identifier: GPL-3.0-or-later
//! ChangeTargetsAi.checkApiLogic and doSpellMagnet.
use super::*;
use ironsmith::{
    ChooseSpec, ManaCost, ManaSymbol,
    ability::ActivatedAbility,
    costs::PaymentReason,
    effects::{
        EffectContext, EffectExecutor, ResolvedTarget, RetargetMode, RetargetStackObjectEffect,
    },
    mana_payment::{ManaPaymentRequest, plan_first_mana_payment},
    resolution::ResolutionProgram,
};

fn loses_life(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    ability: &ActivatedAbility,
    damage: i32,
) -> bool {
    let Some(cost) = ability
        .mana_cost
        .costs()
        .iter()
        .find_map(|c| c.mana_cost_ref())
    else {
        return false;
    };
    let mut life = 0;
    let pips = cost
        .pips()
        .iter()
        .map(|alternatives| {
            alternatives
                .iter()
                .copied()
                .filter(|m| {
                    if matches!(m, ManaSymbol::Life(_)) {
                        life += 2;
                        false
                    } else {
                        true
                    }
                })
                .collect()
        })
        .collect();
    if life == 0 || damage > life {
        return false;
    }
    let request = ManaPaymentRequest::new(
        p,
        id,
        PaymentReason::ActivateAbility,
        ManaCost::from_pips(pips),
    );
    plan_first_mana_payment(g, &request).is_err()
}

pub(super) fn score(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    ability: Option<&ActivatedAbility>,
    plan: &mut Plan,
) -> i32 {
    let Some(top) = g.stack.last() else { return 0 };
    if top.targets.is_empty() || !g.are_opponents(p, top.controller) {
        return 0;
    }
    let Some(o) = g.object(id) else { return 0 };
    let mut first_card = None;
    let mut first_player = None;
    for &target in &top.targets {
        match target {
            Target::Object(x) => {
                if x == id
                    || (g.current_controller(x) == Some(p)
                        && g.object(x).is_some_and(|other| o.name == other.name))
                {
                    return 0;
                }
                first_card.get_or_insert(x);
            }
            Target::Player(q) => {
                first_player.get_or_insert(q);
            }
        }
    }
    if first_player.is_some_and(|q| q != p)
        || first_card
            .and_then(|x| g.current_controller(x))
            .is_some_and(|q| q != p && g.are_opponents(top.controller, q))
    {
        return 0;
    }
    let mut redirect = None;
    for part in &program.segments {
        for e in &part.default_effects {
            let e = cards::instruction(e);
            if let Some(x) = e.downcast_ref::<RetargetStackObjectEffect>()
                && matches!(&x.mode, RetargetMode::OneToFixed(spec) if matches!(spec.base(),ChooseSpec::Source))
            {
                redirect = Some(x);
            }
        }
    }
    // Forge declines voluntary redirection without a fixed magnet.
    let Some(effect) = redirect else { return 0 };
    let target = top.ability_id.unwrap_or(top.object_id);
    if !ironsmith::game_loop::compute_legal_targets(g, &effect.target, p, Some(id))
        .contains(&Target::Object(target))
    {
        return 0;
    }
    if first_player == Some(p)
        && g.can_lose_life(p)
        && let Some(act) = ability
        && let Some(spell) = top
            .ability_effects
            .as_ref()
            .or_else(|| g.object(top.object_id)?.spell_effect.as_deref())
        && let Role::Burn(damage) = Plan::from_program(spell).primary
        && loses_life(g, p, id, act, damage)
    {
        return 0;
    }
    // Resolve just the change on a private copy, so a protection or
    // distinct-target restriction is checked against the original spell.
    let mut trial = g.clone();
    let mut chooser = ironsmith::decision::SelectFirstDecisionMaker;
    let mut ctx =
        EffectContext::new(id, p, &mut chooser).with_targets(vec![ResolvedTarget::Object(target)]);
    if effect.execute(&mut trial, &mut ctx).is_err()
        || !trial
            .stack
            .last()
            .is_some_and(|e| e.targets.contains(&Target::Object(id)))
    {
        return 0;
    }
    plan.announcement.targets = Some(vec![Target::Object(target)]);
    900
}
