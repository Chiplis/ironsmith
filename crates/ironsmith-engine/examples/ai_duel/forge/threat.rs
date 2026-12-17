// SPDX-License-Identifier: GPL-3.0-or-later
//! ComputerUtil.predictThreatenedObjects and predictCreatureWillDieThisTurn.
use super::*;
use ironsmith::game_state::StackEntry;

// Use the actual spell on the stack, including announced modes and X.
// No speculative card identity is available for a face-down spell.
pub(super) fn on_stack(g: &GameState, s: &StackEntry) -> Option<Plan> {
    let o = g.object(s.object_id);
    let program = s.ability_effects.as_ref().or_else(|| {
        if g.is_face_down(s.object_id) {
            return None;
        }
        o?.spell_effect.as_deref()
    });
    let Some(program) = program else {
        if !g.is_face_down(s.object_id)
            && o?.aura_attach_filter.is_some()
            && aura_role(o?) == Role::Steal
        {
            return Some(Plan {
                primary: Role::Steal,
                ..Plan::default()
            });
        }
        return None;
    };
    let mut plan = Plan::from_program(program);
    plan.chosen = s.chosen_modes.clone().unwrap_or_default();
    if plan.x_damage
        && let Some(x) = s.x_value
    {
        plan.primary = Role::Burn(x.min(i32::MAX as u32) as i32);
        plan.targets.fill(plan.primary);
    }
    Some(plan)
}

fn hits(g: &GameState, entry: &StackEntry, plan: &Plan, id: ObjectId) -> Option<Role> {
    if let Some(index) = entry.targets.iter().position(|&t| t == Target::Object(id)) {
        let r = plan.at(index);
        return Some(if r == Role::Other { plan.primary } else { r });
    }
    if !plan.mass {
        return None;
    }
    let spec = plan.affected.as_deref()?;
    let mut choices = ironsmith::decision::SelectFirstDecisionMaker;
    let context = EffectContext::new(entry.object_id, entry.controller, &mut choices);
    resolve_objects_from_spec(g, spec, &context)
        .ok()?
        .contains(&id)
        .then_some(plan.primary)
}

pub(in crate::forge) fn top_damage(g: &GameState, id: ObjectId) -> Option<i32> {
    let s = g.stack.last()?;
    let plan = on_stack(g, s)?;
    match hits(g, s, &plan, id)? {
        Role::Burn(n) if n > 0 => Some(n),
        _ => None,
    }
}

// ComputerUtilCard.canPumpAgainstRemoval asks about the top spell only.
// A toughness bonus can beat damage and -X/-X. Indestructible cannot
// prevent a zero-toughness death, and hexproof needs a targeted threat.
pub(in crate::forge) fn saves(g: &GameState, id: ObjectId, answer: &Plan) -> bool {
    let Some(entry) = g.stack.last() else {
        return false;
    };
    let Some(plan) = on_stack(g, entry) else {
        return false;
    };
    let hexproof = matches!(answer.grant, Some(Key::Hexproof | Key::Shroud))
        && entry.targets.contains(&Target::Object(id));
    let indestructible = answer.grant == Some(Key::Indestructible);
    let extra = answer.boost.unwrap_or_default().1;
    let b = body(g, id);
    match hits(g, entry, &plan, id) {
        Some(Role::Burn(n)) => {
            !b.protected
                && !b.shield
                && n >= b.life
                && (indestructible || hexproof || n < b.life.saturating_add(extra))
        }
        Some(Role::Destroy) => !b.protected && !b.shield && (indestructible || hexproof),
        Some(Role::Exile | Role::Steal) => hexproof,
        Some(Role::Shrink) => plan.boost.is_some_and(|(_, t)| {
            let toughness = g.calculated_toughness(id).unwrap_or_default();
            let lethal = |n: i32, immune: bool| {
                toughness.saturating_add(n) <= 0 || (!immune && b.life.saturating_add(n) <= 0)
            };
            t < 0
                && lethal(t, b.protected)
                && (hexproof || !lethal(t.saturating_add(extra), b.protected || indestructible))
        }),
        _ => false,
    }
}

pub(in crate::forge) fn on_board(g: &GameState, id: ObjectId, answer: Role) -> bool {
    if g.stack.is_empty() {
        return false;
    }
    let Some(obj) = g.object(id) else {
        return false;
    };
    let unit = body(g, id);
    let removal = matches!(answer, Role::Destroy | Role::Burn(_));
    // The Java predictor asks if this particular response can save
    // the creature. Destroy and damage checks exclude the other families.
    for entry in g.stack.iter().rev() {
        let Some(plan) = on_stack(g, entry) else {
            continue;
        };
        let Some(role) = hits(g, entry, &plan, id) else {
            continue;
        };
        let predicted = match role {
            Role::Burn(n) => !unit.protected && !unit.shield && n > 0 && n >= unit.life,
            _ if removal => false,
            Role::Destroy => !unit.protected && !unit.shield,
            Role::Exile | Role::Steal => true,
            Role::Shrink => plan.boost.is_some_and(|(_, t)| {
                t < 0
                    && (g.calculated_toughness(id).is_some_and(|n| n <= -t)
                        || (!unit.protected && unit.life <= -t))
            }),
            _ => false,
        };
        if predicted
            && !(matches!(answer, Role::Exile | Role::Bounce)
                && role != Role::Steal
                && (obj.kind == ironsmith::object::ObjectKind::Token
                    || g.are_opponents(g.controller_of(obj), obj.owner)))
        {
            return true;
        }
    }
    false
}

pub(in crate::forge) fn dying(g: &GameState, id: ObjectId, profile: Profile, answer: Role) -> bool {
    if g.stack.is_empty() && g.combat.is_none() {
        return false;
    }
    if !g.calculated_card_types(id).contains(&CardType::Creature) {
        return false;
    }
    let permission = profile != Profile::Experimental
        && g.stack
            .iter()
            .any(|s| on_stack(g, s).is_some_and(|plan| plan.primary == Role::Counter));
    (!permission && on_board(g, id, answer))
        || (g.turn.phase == Phase::Combat && blink::endangered(g, id))
}

// The Laboratory Maniac checks in DrawAi, AiController.chooseNumber and
// ComputerUtil's vote logic: a permanent of the player replaces a draw
// from an empty library with that player winning the game.
pub(in crate::forge) fn wins_from_empty_library(g: &GameState, who: PlayerId) -> bool {
    use ironsmith::effect::{Condition, ValueComparisonOperator};
    use ironsmith::{PlayerFilter, Value};
    g.battlefield.iter().any(|&id| {
        !g.is_phased_out(id)
            && g.current_controller(id) == Some(who)
            && g.object(id).is_some_and(|o| {
                o.abilities.iter().any(|a| {
                    let AbilityKind::Static(s) = &a.kind else {
                        return false;
                    };
                    let Some(ironsmith_core::StaticAbilityPayload::ConditionalDrawReplacement {
                        condition,
                        replacement_effects,
                        ..
                    }) = s.compiled_model().map(|m| &m.payload)
                    else {
                        return false;
                    };
                    matches!(
                        condition,
                        Condition::ValueComparison {
                            left: Value::CardsInLibrary(PlayerFilter::You),
                            operator: ValueComparisonOperator::Equal,
                            right: Value::Fixed(0),
                        }
                    ) && replacement_effects.iter().any(|e| {
                        e.downcast_ref::<ironsmith::effects::WinTheGameEffect>()
                            .is_some_and(|w| w.player == PlayerFilter::You)
                    })
                })
            })
    })
}
