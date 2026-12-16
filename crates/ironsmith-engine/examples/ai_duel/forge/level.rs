// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith_core::{ActivatedAbilityKeyword, trigger_model::TriggerKind};

// ClassLevelUpAi.canPlay asks about the payoff at the next level. A
// later passive bonus or an unrelated trigger on this Class cannot
// justify an unusable immediate ability.
pub(super) fn willing(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    act: &ironsmith::ability::ActivatedAbility,
    memory: &mut Memory,
) -> Option<bool> {
    let ActivatedAbilityKeyword::ClassLevel(level) = act.keyword? else {
        return None;
    };
    let source = g.object(id)?;
    for a in source.abilities.iter() {
        let AbilityKind::Triggered(t) = &a.kind else {
            continue;
        };
        let here = match t.trigger.compiled_model().map(|m| &m.kind) {
            Some(TriggerKind::ClassBecomesLevel { level: n }) => level == *n,
            _ => t
                .trigger
                .downcast_ref::<ironsmith::triggers::ClassBecomesLevelTrigger>()
                .is_some_and(|x| x.level == level),
        };
        if !here {
            continue;
        }
        let plan = Plan::from_program(&t.effects);
        let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
            g,
            &t.effects,
            p,
            Some(id),
            None,
        );
        for (index, req) in reqs.iter().enumerate() {
            let role = plan.at(index);
            // The trigger itself is optional from the level-up
            // controller's perspective, even for "up to one" targets.
            let viable = req
                .legal_targets
                .iter()
                .filter(|&&target| role.target(g, p, target, index) > 0)
                .count();
            if viable < req.min_targets.max(1) {
                return Some(false);
            }
        }
        let player = &g.players[p.index()];
        if plan.primary == Role::Draw && reqs.is_empty() {
            let amount = t
                .effects
                .segments
                .iter()
                .flat_map(|s| &s.default_effects)
                .find_map(|e| {
                    cards::instruction(e).downcast_ref::<ironsmith::effects::DrawCardsEffect>()
                })
                .and_then(|draw| draw.count.constant_integer())
                .unwrap_or(1);
            // DrawAi.doTriggerNoCost uses a three-card library margin.
            if amount <= 0
                || !g.can_draw(p)
                || amount >= player.library.len() as i64 - 3
                || player.hand.len() as i32 > player.max_hand_size
            {
                return Some(false);
            }
        }
        if t.effects.segments.iter().flat_map(|s|&s.default_effects).any(|e|
            cards::instruction(e).0.effect_kind()==ironsmith_core::effect_capabilities::EffectKind::ReturnFromGraveyardToHandEffect){
            forecast::Forecast::new(g,p).in_danger(memory);
        }
    }
    Some(true)
}
