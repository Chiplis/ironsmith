// SPDX-License-Identifier: GPL-3.0-or-later
//! AiAttackController.exertAttackers and ComputerUtilCard.willUntap.
use super::*;
use ironsmith::{
    ChooseSpec,
    effects::{EffectContext, helpers::resolve_objects_from_spec},
};
use ironsmith_core::{
    StaticAbilityPayload as S, effect_capabilities::EffectKind as K, trigger_model::TriggerKind,
};

fn untaps(g: &GameState, p: PlayerId, id: ObjectId) -> bool {
    g.battlefield.iter().any(|&source| {
        let Some(o) = g.object(source) else {
            return false;
        };
        if g.controller_of(o) != p {
            return false;
        }
        let current = g.current_abilities(source);
        current.as_deref().unwrap_or(&o.abilities).iter().any(|a| {
            let AbilityKind::Static(s) = &a.kind else {
                return false;
            };
            let Some(S::UntapDuringEachOtherPlayersUntapStep { filter, .. }) =
                s.compiled_model().map(|m| &m.payload)
            else {
                return false;
            };
            let mut decisions = ironsmith::decision::SelectFirstDecisionMaker;
            let ctx = EffectContext::new(source, p, &mut decisions);
            resolve_objects_from_spec(g, &ChooseSpec::All(filter.clone()), &ctx)
                .is_ok_and(|ids| ids.contains(&id))
        })
    })
}

fn temporary(g: &GameState, id: ObjectId) -> bool {
    g.effect_store.delayed_triggers.iter().any(|d| {
        d.one_shot
            && d.target_objects.contains(&id)
            && d.not_before_turn.is_none_or(|n| n <= g.turn.turn_number)
            && d.expires_at_turn.is_none_or(|n| n >= g.turn.turn_number)
            && matches!(
                d.trigger.compiled_model().map(|m| &m.kind),
                Some(TriggerKind::BeginningOfEndStep { .. } | TriggerKind::EndOfCombat)
            )
            && matches!(
                Plan::from_program(&d.effects).kind,
                Some(
                    K::ExileEffect
                        | K::ReturnToHandEffect
                        | K::SacrificeTargetEffect
                        | K::DestroyEffect
                )
            )
    })
}

pub(super) fn choose(g: &GameState, p: PlayerId, id: ObjectId, aggressive: bool) -> bool {
    let Some(o) = g.object(id) else { return false };
    let current = g.current_abilities(id);
    let abilities = current.as_deref().unwrap_or(&o.abilities);
    let mut free = aggressive || temporary(g, id);
    for a in abilities {
        if let AbilityKind::Triggered(t) = &a.kind
            && matches!(
                t.trigger.compiled_model().map(|m| &m.kind),
                Some(TriggerKind::BeginningOfEndStep { .. } | TriggerKind::EndOfCombat)
            )
            && t.effects.iter().any(|e| {
                cards::instruction(e)
                    .downcast_ref::<ironsmith_core::SacrificeTargetEffect>()
                    .is_some_and(|s| matches!(s.target.base(), ChooseSpec::Source))
            })
        {
            free = true;
        }
        let AbilityKind::Static(s) = &a.kind else {
            continue;
        };
        free |= s.id() == Key::Vigilance;
        let Some(S::ExertAttack {
            linked_trigger: Some(t),
            ..
        }) = s.compiled_model().map(|m| &m.payload)
        else {
            continue;
        };
        // Even free exert is declined if a curse would have to hit an ally.
        let plan = Plan::from_program(&t.effects);
        let curse = plan.primary.hostile() || plan.kind == Some(K::CantEffect);
        let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
            g,
            &t.effects,
            p,
            Some(id),
            None,
        );
        if reqs.is_empty()
            && (t.choices.iter().any(ChooseSpec::is_target)
                || t.effects.iter().any(|e| {
                    cards::instruction(e)
                        .target_selection_profile()
                        .is_some_and(|x| x.spec.is_target())
                }))
        {
            return false;
        }
        for req in reqs {
            if !req.legal_targets.iter().any(|target| {
                let Target::Object(k) = *target else {
                    return false;
                };
                !curse
                    || g.current_controller(k)
                        .is_some_and(|q| g.are_opponents(p, q))
            }) {
                return false;
            }
        }
    }
    // Forge passes a null ability to xCount for the team untap condition.
    // Its YouCtrl count therefore remains zero even with three tapped allies.
    free || untaps(g, p, id)
}
