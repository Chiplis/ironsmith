// SPDX-License-Identifier: GPL-3.0-or-later
//! LifeExchangeAi, ControlExchangeAi and PowerExchangeAi.
use super::*;
use ironsmith::combat_state::AttackTarget;
use std::cmp::Reverse;

pub(super) fn life(g: &GameState, p: PlayerId, legal: &[Target]) -> Option<Target> {
    // Forge picks the highest life total before testing whether that
    // player can lose life. Ties follow the opponent iteration order.
    let foe = opponents(g, p)
        .filter(|q| legal.contains(&Target::Player(q.id)))
        .min_by_key(|q| Reverse(q.life))?;
    let ours = g.player(p)?.life;
    let threshold = if ours < 5 {
        ours
    } else {
        ours.saturating_add(8)
    };
    (g.can_gain_life(p) && g.can_lose_life(foe.id) && foe.life > threshold)
        .then_some(Target::Player(foe.id))
}

pub(super) fn power(e: &Effect) -> bool {
    use ironsmith::effects::{ExchangeValueOperand::Power, ExchangeValuesEffect};
    e.downcast_ref::<ExchangeValuesEffect>()
        .is_some_and(|x| matches!((&x.left, &x.right), (Power(_), Power(_))))
}

pub(super) fn pair(
    g: &GameState,
    p: PlayerId,
    give: &[Target],
    take: &[Target],
    power: bool,
    memory: &mut Memory,
) -> Option<Vec<Target>> {
    let field = |who: PlayerId, list: &[Target]| {
        g.battlefield
            .iter()
            .copied()
            .filter(|&id| {
                g.current_controller(id) == Some(who) && list.contains(&Target::Object(id))
            })
            .collect::<Vec<_>>()
    };
    // PowerExchangeAi sorts both sides by descending power. Its
    // second list includes every other controller, even teammates.
    let own = field(p, give);
    let (ours, theirs) = if power {
        let key = |id: &ObjectId| Reverse(g.calculated_power(*id).unwrap_or_default());
        (
            own.into_iter().min_by_key(key)?,
            g.battlefield
                .iter()
                .copied()
                .filter(|&id| {
                    g.current_controller(id) != Some(p) && take.contains(&Target::Object(id))
                })
                .min_by_key(key)?,
        )
    } else {
        let opposing = opponents(g, p)
            .flat_map(|q| field(q.id, take))
            .collect::<Vec<_>>();
        let theirs = evaluate::best(g, &opposing, memory)?;
        (tribute::worst(g, &own)?, theirs)
    };
    // ControlExchangeAi uses the creature evaluator for the final
    // comparison even when a target isn't a creature.
    (body(g, theirs).value > body(g, ours).value + 40)
        .then_some(vec![Target::Object(ours), Target::Object(theirs)])
}

/// ControlGainAi prefers card types before comparing individual cards.
pub(super) fn gain(
    g: &GameState,
    p: PlayerId,
    legal: &[Target],
    memory: &mut Memory,
) -> Option<ObjectId> {
    let mut candidates = Vec::new();
    for foe in opponents(g, p) {
        for &id in &g.battlefield {
            if g.current_controller(id) != Some(foe.id) || !legal.contains(&Target::Object(id)) {
                continue;
            }
            let types = g.calculated_card_types(id);
            let mv = g.object(id).map_or(0, mana_value);
            let creature = types.contains(&CardType::Creature);
            // Ignore present tap status and summoning sickness. The
            // reference asks whether the creature can attack next turn.
            if creature
                && (body(g, id).power <= 0
                    || !g.can_attack(id)
                    || g.object_has_static_ability_id(id, Key::Defender)
                    || g.object_has_static_ability_id(id, Key::CantAttack))
            {
                continue;
            }
            let rank = if types.contains(&CardType::Planeswalker) {
                (0, Reverse(mv))
            } else if creature {
                (1, Reverse(body(g, id).value))
            } else if types.contains(&CardType::Artifact) {
                (2, Reverse(mv))
            } else if types.contains(&CardType::Land) {
                (3, Reverse(0))
            } else if types.contains(&CardType::Enchantment) {
                (4, Reverse(mv))
            } else {
                (5, Reverse(mv))
            };
            candidates.push((rank, id));
        }
    }
    let &(best, id) = candidates.iter().min_by_key(|(r, _)| *r)?;
    if best.0 == 3 {
        let lands = candidates
            .iter()
            .filter_map(|&(r, id)| (r == best).then_some(id))
            .collect::<Vec<_>>();
        return land_removal::choose(g, &lands, memory);
    }
    Some(id)
}

// ControlGainVariantAi's GainControlOwns setting is specific to all
// creatures. Returning a stolen artifact alone doesn't justify a play.
fn returns_creatures(e: &Effect) -> bool {
    use ironsmith::{
        PlayerFilter as P,
        effects::{
            ForPlayersEffect,
            continuous::{ApplyContinuousEffect, RuntimeModification},
        },
    };
    let Some(each) = e.downcast_ref::<ForPlayersEffect>() else {
        return false;
    };
    if each.filter != P::Any || each.effects.len() != 1 {
        return false;
    }
    let Some(control) =
        cards::instruction(&each.effects[0]).downcast_ref::<ApplyContinuousEffect>()
    else {
        return false;
    };
    matches!(
        control.runtime_modifications.as_slice(),
        [RuntimeModification::ChangeControllerToPlayer(
            P::IteratedPlayer
        )]
    ) && matches!(control.target_spec.as_ref().map(ChooseSpec::base),Some(ChooseSpec::Object(f))
           if f.owner==Some(P::IteratedPlayer) && f.card_types.as_slice()==[CardType::Creature] && f.controller.is_none())
        && control.until == ironsmith::Until::Forever
}

fn harmful_gain(g: &GameState, p: PlayerId, loss_only: bool) -> bool {
    use ironsmith::PlayerFilter as P;
    use ironsmith_core::{ReplacedEventSpec, StaticAbilityPayload};
    g.battlefield.iter().any(|&id| {
        let Some(controller) = g.current_controller(id) else {
            return false;
        };
        let Some(abilities) = g.current_abilities(id) else {
            return false;
        };
        abilities.iter().any(|ability| {
            let AbilityKind::Static(s) = &ability.kind else {
                return false;
            };
            let Some(StaticAbilityPayload::EventReplacementWithEffects {
                event:
                    ReplacedEventSpec::LifeGain {
                        player,
                        from_own_spell_or_ability: false,
                    },
                replacement_effects,
                optional: false,
                ..
            }) = s.compiled_model().map(|m| &m.payload)
            else {
                return false;
            };
            let opponent = player == &P::Opponent && g.are_opponents(controller, p);
            if !opponent
                && (loss_only || !(player == &P::Any || (player == &P::You && controller == p)))
            {
                return false;
            }
            match replacement_effects.as_slice() {
                [] => !loss_only,
                [one] => {
                    one.downcast_ref::<ironsmith::effects::LoseLifeEffect>()
                        .is_some()
                        || !loss_only
                            && one
                                .downcast_ref::<ironsmith::effects::DrawCardsEffect>()
                                .is_some()
                }
                _ => false,
            }
        })
    })
}

fn lethal_threat(g: &GameState, p: PlayerId, life: i32) -> bool {
    let (_, [damage, poison]) = permanent::incoming_damage(g, p);
    if g.can_lose_game(p)
        && (damage >= life && g.can_lose_life(p)
            || poison > 0
                && poison + g.players[p.index()].poison_counters as i32 >= 10
                && g.can_get_poison_counters(p))
    {
        return true;
    }
    g.stack.last().is_some_and(|s| {
        let Some(effect) = threat::on_stack(g, s) else {
            return false;
        };
        (effect.mass || s.targets.contains(&Target::Player(p)))
            && matches!(effect.primary,Role::Burn(n) if n>=life)
    })
}

fn power_for_life(g: &GameState, p: PlayerId, id: ObjectId, memory: &mut Memory) -> bool {
    let me = &g.players[p.index()];
    let power = g.calculated_power(id).unwrap_or_default();
    if g.turn.step == Some(Step::DeclareBlockers)
        && power > 0
        && power < me.life
        && let Some(combat) = &g.combat
        && let Some(attack) = combat.attackers.iter().find(|a| a.creature == id)
    {
        let defender = match attack.target {
            AttackTarget::Player(q) => Some(q),
            AttackTarget::Planeswalker(obj) => g.current_controller(obj),
            _ => None,
        };
        if combat.block_declaration_complete
            && !combat.blocked_attackers.contains(&id)
            && combat.blockers.get(&id).is_none_or(|b| b.is_empty())
            && let Some(q) = defender
            && g.can_lose_life(q)
            && (power + 1..=me.life).contains(&g.players[q.index()].life)
        {
            return true;
        }
        if body(g, id).lifelink {
            // This branch of LifeExchangeVariantAi uses a uniform draw,
            // unlike ComputerUtilCombat's general danger calculation.
            let (min, max) = memory.profile.settings().danger;
            let danger = if max > min {
                min + memory.roll((max - min) as u64) as i32
            } else {
                min
            };
            return power >= danger && g.can_gain_life(p) && !harmful_gain(g, p, false);
        }
    }
    power > me.life && g.can_gain_life(p) && lethal_threat(g, p, me.life)
}

pub(super) fn activation(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    first: &Effect,
    act: &ironsmith::ability::ActivatedAbility,
    plan: &mut Plan,
    memory: &mut Memory,
) -> Option<bool> {
    use ironsmith::{
        PlayerFilter as P,
        effects::{ExchangeValueOperand::*, ExchangeValuesEffect},
    };
    if returns_creatures(first) {
        let mut stolen = false;
        for &unit in &g.battlefield {
            let ctrl = g.current_controller(unit);
            if ctrl != g.object(unit).map(|o| o.owner)
                && g.current_has_card_type(unit, CardType::Creature)
            {
                if ctrl == Some(p) {
                    return Some(false);
                }
                stolen = true;
            }
        }
        return Some(stolen);
    }
    let effect = first.downcast_ref::<ExchangeValuesEffect>()?;
    match (&effect.left, &effect.right) {
        // The reference performs its checks, but has no success return
        // in the self-toughness branch. It always reaches CantPlayAi.
        (LifeTotal(P::You), Toughness(t)) if matches!(t.base(), ChooseSpec::Source) => Some(false),
        (LifeTotal(P::You), Power(t)) if matches!(t.base(), ChooseSpec::Source) => {
            Some(power_for_life(g, p, id, memory))
        }
        (LifeTotal(P::Target(q)), Toughness(t))
            if **q == P::Opponent && matches!(t.base(), ChooseSpec::Source) =>
        {
            let before = matches!(g.turn.phase, Phase::Beginning | Phase::FirstMain)
                || matches!(
                    g.turn.step,
                    Some(Step::BeginCombat | Step::DeclareAttackers)
                );
            if before
                && act.mana_cost.costs().iter().any(|c| c.requires_tap())
                && g.current_has_card_type(id, CardType::Creature)
                && g.turn_store
                    .extra_turns
                    .last()
                    .copied()
                    .or_else(|| g.next_player_in_game_after(g.turn.active_player))
                    != Some(p)
            {
                return Some(false);
            }
            let toughness = g.calculated_toughness(id)?;
            let spec = ChooseSpec::target(ChooseSpec::Player(P::Opponent));
            let legal = ironsmith::game_loop::compute_legal_targets(g, &spec, p, Some(id));
            let target = opponents(g, p).find(|o| {
                legal.contains(&Target::Player(o.id))
                    && g.can_lose_life(o.id)
                    && (o.life > toughness || g.can_gain_life(o.id) && harmful_gain(g, o.id, true))
            });
            plan.announcement.targets = target.map(|o| vec![Target::Player(o.id)]);
            Some(target.is_some())
        }
        _ => None,
    }
}
