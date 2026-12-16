// SPDX-License-Identifier: GPL-3.0-or-later
//! DiscardAi.checkApiLogic and discardTargetAI for direct discard spells.
use super::*;
use ironsmith::{
    effects::{DiscardEffect, ForPlayersEffect},
    resolution::ResolutionProgram,
};
use ironsmith_core::{EventCause, effect_capabilities::EffectKind as K};

pub(super) fn score(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    plan: &mut Plan,
    memory: &mut Memory,
) -> Option<i32> {
    let mut effects = program
        .segments
        .iter()
        .flat_map(|s| &s.default_effects)
        .map(cards::instruction);
    let first = effects.next()?;
    let targeted = first.0.effect_kind() == K::TargetOnlyEffect;
    let discard = if targeted {
        effects.next()?.downcast_ref::<DiscardEffect>()?
    } else {
        let each = first.downcast_ref::<ForPlayersEffect>()?;
        if each.filter != ironsmith::PlayerFilter::Opponent {
            return None;
        }
        let [one] = each.effects.as_slice() else {
            return None;
        };
        cards::instruction(one).downcast_ref::<DiscardEffect>()?
    };
    if effects.next().is_some() || discard.any_number || discard.card_filter.is_some() {
        return None;
    }
    let mut selected = None;
    if targeted {
        let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
            g,
            program,
            p,
            Some(id),
            None,
        );
        let [req] = reqs.as_slice() else {
            return Some(0);
        };
        if req.max_targets != Some(1) || req.chooser.is_some() {
            return None;
        }
        let cause = EventCause::from_spell_resolution(id, p);
        let choices: Vec<_> = opponents(g, p)
            .filter(|op| {
                !op.hand.is_empty()
                    && g.can_discard_with_cause(op.id, &cause)
                    && req.legal_targets.contains(&Target::Player(op.id))
            })
            .map(|op| Target::Player(op.id))
            .collect();
        if choices.is_empty() {
            return Some(0);
        }
        // Collections.shuffle uses a separate stream from MyRandom.
        // Shuffling just the eligible opponents is also uniform.
        let mut order: Vec<_> = (0..choices.len()).collect();
        memory.shuffle_modes(&mut order);
        selected = Some(choices[order[0]]);
    } else if opponents(g, p).count() == 1 && multiplayer::weakest(g, p).hand.is_empty() {
        return Some(0);
    }
    match discard.count.unhinted() {
        ironsmith::Value::X => {
            // This cap is based on the weakest opponent even if another
            // seat was picked as the target. Forge checks it before timing.
            let max = payable_x(g, p, id, 99, Some(memory))?;
            let x = max.min(multiplayer::weakest(g, p).hand.len() as u32);
            if x == 0 {
                return Some(0);
            }
            plan.pay_x = Some(x);
        }
        n if n.constant_integer()? < 1 => return Some(0),
        _ => {}
    }
    if !matches!(g.turn.phase, Phase::NextMain | Phase::Ending) {
        return Some(0);
    }
    plan.announcement.targets = selected.map(|t| vec![t]);
    Some(600)
}

// AiController.getCardsToDiscard. Each pick changes the remaining
// candidates, including how many land drops they can provide.
pub(super) fn choose(g: &GameState, c: &SelectObjectsContext) -> Option<Vec<ObjectId>> {
    if c.min == 0 || c.allow_partial_completion || !c.description.ends_with(" to discard") {
        return None;
    }
    let mut ids = vec![];
    for item in c.candidates.iter().filter(|item| item.legal) {
        if !g.players[c.player.index()].hand.contains(&item.id)
            || g.object(item.id)?.name.as_str() != item.name
            || g.is_face_down(item.id)
        {
            return None;
        }
        if !ids.contains(&item.id) {
            ids.push(item.id);
        }
    }
    if ids.len() <= c.min {
        return None;
    }
    let producing = g
        .battlefield
        .iter()
        .filter(|&&id| {
            g.current_controller(id) == Some(c.player)
                && g.calculated_card_types(id).contains(&CardType::Land)
                && g.object(id)
                    .is_some_and(|o| outputs(&cards::features(o)).contains(&true))
        })
        .count();
    let mut selected = Vec::new();
    let cmc = |id| g.object(id).map_or(0, mana_value);
    while selected.len() < c.min {
        let lands: Vec<_> = ids
            .iter()
            .copied()
            .filter(|&id| g.object(id).is_some_and(|o| o.is_land()))
            .collect();
        let n = lands.len();
        let pick = if n > 3
            || (n > 2 && producing > 0)
            || (n > 1 && producing > 2)
            || (n > 0 && producing > 5)
        {
            lands[0]
        } else {
            ids.sort_by_key(|&id| std::cmp::Reverse(cmc(id)));
            let available = producing + usize::from(n > 0);
            if cmc(*ids.first()?) > available as i32 {
                ids[0]
            } else {
                tribute::worst(g, &ids)?
            }
        };
        ids.retain(|&id| id != pick);
        selected.push(pick);
    }
    let mut menu = c.clone();
    menu.candidates.retain(|item| selected.contains(&item.id));
    fallback::objects(g, &menu)?;
    Some(selected)
}
