// SPDX-License-Identifier: GPL-3.0-or-later
//! Planeswalker decisions in SpecialCardAi. Identify the ability from
//! its loyalty flag and the instructions in its own resolution program.
use super::*;
use ironsmith::{
    ChooseSpec, Comparison, Effect, Subtype, Value,
    ability::ActivatedAbility,
    effects::{CreateTokenEffect, DealDamageEffect, ExileEffect, ForEachObject, MoveToZoneEffect},
    object::CounterType,
};
use ironsmith_core::effect_capabilities::EffectKind as K;
use std::cmp::Reverse;

#[derive(Clone, Copy, Default, PartialEq)]
enum Action {
    #[default]
    Other,
    Exile,
    Return,
    Grant,
    Reveal,
    Dig,
    Offer,
    Dragon,
    Ultimate,
}

fn recognize(a: &ActivatedAbility, plan: &Plan) -> Action {
    if !a.is_loyalty_ability {
        return Action::Other;
    }
    if let [first, second, third] = plan.modes.as_slice()
        && first.grant == Some(Key::Vigilance)
        && second.grant == Some(Key::Lifelink)
        && third.grant == Some(Key::Indestructible)
    {
        return Action::Grant;
    }
    fn inspect(raw: &Effect, state: &mut Action, depth: u8) {
        if depth > 24 {
            return;
        }
        let e = cards::instruction(raw);
        // This choice is made on resolution. modal_effect_spec() only
        // exposes modes announced before payment.
        if let Some(choice) = e.downcast_ref::<ironsmith::effects::ChooseModeEffect>() {
            let grants = [Key::Vigilance, Key::Lifelink, Key::Indestructible];
            let matches = choice.modes.iter().zip(grants).all(|(mode, want)| {
                mode.effects.iter().any(|e| {
                    use ironsmith::effects::continuous::ApplyContinuousEffect;
                    let Some(x) = cards::instruction(e).downcast_ref::<ApplyContinuousEffect>() else {
                        return false;
                    };
                    matches!(&x.modification, Some(ironsmith::Modification::AddAbility(a)) if a.id()==want)
                })
            });
            if choice.modes.len() == grants.len() && matches {
                *state = Action::Grant;
                return;
            }
        }
        match e.0.effect_kind() {
            K::ExileEffect => {
                if let Some(x) = e.downcast_ref::<ExileEffect>()
                    && let ChooseSpec::All(f) = x.spec.base()
                    && f.colors.is_some()
                    && let Some(Comparison::LessThanOrEqualExpr(v)) = &f.mana_value
                    && matches!(v.unhinted(), Value::X)
                {
                    *state = Action::Exile;
                }
            }
            K::MoveToZoneEffect => {
                if let Some(x) = e.downcast_ref::<MoveToZoneEffect>()
                    && x.zone == Zone::Battlefield
                    && x.target.is_target()
                    && let ChooseSpec::Object(f) = x.target.base()
                    && f.zone == Some(Zone::Graveyard)
                    && f.owner == Some(ironsmith::PlayerFilter::You)
                    && f.card_types.contains(&CardType::Creature)
                    && let Some(Comparison::EqualExpr(v)) = &f.mana_value
                    && matches!(v.unhinted(), Value::X)
                {
                    *state = Action::Return;
                }
            }
            K::RevealTopEffect => *state = Action::Reveal,
            K::DealDamageEffect if *state == Action::Reveal => {
                if let Some(x) = e.downcast_ref::<DealDamageEffect>()
                    && matches!(x.target.base(), ChooseSpec::Source)
                    && matches!(x.amount.unhinted(), Value::ManaValueOf(_))
                {
                    *state = Action::Dig;
                }
            }
            K::SacrificeTargetEffect => *state = Action::Offer,
            K::CreateTokenEffect if *state == Action::Offer => {
                if let Some(x) = e.downcast_ref::<CreateTokenEffect>() {
                    let token = cards::face(&x.token);
                    if token.has_subtype(Subtype::Dragon)
                        && token.power() == Some(5)
                        && token.toughness() == Some(5)
                    {
                        *state = Action::Dragon;
                    }
                }
            }
            K::ForEachObject => {
                if let Some(x) = e.downcast_ref::<ForEachObject>()
                    && x.filter.subtypes.contains(&Subtype::Dragon)
                    && x.effects.iter().any(|e| {
                        cards::instruction(e)
                            .downcast_ref::<DealDamageEffect>()
                            .is_some_and(|d| matches!(d.amount.unhinted(), Value::PowerOf(_)))
                    })
                {
                    *state = Action::Ultimate;
                }
            }
            _ => (),
        }
        e.visit_child_effects(&mut |child| inspect(child, state, depth + 1));
    }
    let mut state = Action::Other;
    for e in a.effects.segments.iter().flat_map(|s| &s.default_effects) {
        inspect(e, &mut state, 0);
    }
    state
}

pub(super) fn sweeper(a: &ActivatedAbility, plan: &Plan) -> bool {
    a.is_loyalty_ability && plan.mass && recognize(a, plan) == Action::Exile
}

fn allies(g: &GameState, p: PlayerId) -> impl Iterator<Item = ObjectId> + '_ {
    g.battlefield.iter().copied().filter(move |&id| {
        g.current_controller(id) == Some(p)
            && g.calculated_card_types(id).contains(&CardType::Creature)
    })
}

// Ugin looks for the first strict improvement to the value of the
// sweep. Only mana values present on the board can improve that score.
fn sweep(g: &GameState, p: PlayerId, id: ObjectId, loyalty: u32) -> Option<u32> {
    let mut permanents = vec![];
    for &obj in &g.battlefield {
        let Some(o) = g.object(obj) else { continue };
        let owner = g.controller_of(o);
        let mv = mana_value(o).max(0) as u32;
        if mv >= loyalty
            || (owner != p && !g.are_opponents(p, owner))
            || g.current_colors(obj)
                .unwrap_or_else(|| o.colors())
                .is_empty()
            || g.is_phased_out(obj)
        {
            continue;
        }
        permanents.push((mv, obj, owner != p));
    }
    permanents.sort_by_key(|&(mv, _, _)| mv);
    let (mut balance, mut best) = (0i64, 0i64);
    let mut foes = vec![];
    let mut single = None;
    let mut chosen = None;
    for (index, &(mv, obj, enemy)) in permanents.iter().enumerate() {
        let points = i64::from(mv) + 1;
        if enemy {
            balance += points;
            foes.push(obj)
        } else {
            balance -= points
        }
        if permanents.get(index + 1).is_some_and(|v| v.0 == mv) {
            continue;
        }
        let score = balance - i64::from(mv);
        if score > best {
            best = score;
            chosen = Some(mv);
            single = if let [only] = foes.as_slice() {
                Some(*only)
            } else {
                None
            };
        }
    }
    if let Some(target) = single
        && g.object(id)?.abilities.iter().any(|a| {
            let AbilityKind::Activated(a) = &a.kind else {
                return false;
            };
            a.effects
                .segments
                .iter()
                .flat_map(|s| &s.default_effects)
                .any(|e| {
                    cards::instruction(e)
                        .downcast_ref::<DealDamageEffect>()
                        .is_some_and(|d| {
                            d.amount.constant_integer() == Some(3)
                                && ironsmith::game_loop::compute_legal_targets(
                                    g,
                                    &d.target,
                                    p,
                                    Some(id),
                                )
                                .contains(&Target::Object(target))
                        })
                })
        })
    {
        let types = g.calculated_card_types(target);
        let b = body(g, target);
        if (types.contains(&CardType::Creature) && !b.protected && !b.shield && b.life <= 3)
            || (types.contains(&CardType::Planeswalker)
                && g.counter_count(target, CounterType::Loyalty) <= 3)
        {
            return None;
        }
    }
    chosen
}

pub(super) fn score(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    act: &ActivatedAbility,
    plan: &mut Plan,
) -> Option<i32> {
    let loyalty = g.counter_count(id, CounterType::Loyalty);
    let menu = || {
        ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
            g,
            &act.effects,
            p,
            Some(id),
            None,
        )
    };
    match recognize(act, plan) {
        Action::Other | Action::Reveal | Action::Offer => return None,
        Action::Exile => {
            let Some(amount) = sweep(g, p, id, loyalty) else {
                return Some(0);
            };
            plan.pay_x = Some(amount);
        }
        // Sorin starts from descending mana value, then compares creature
        // scores without the mana-value bonus. Ties keep the first card.
        Action::Return => {
            let chosen = g.players[p.index()]
                .graveyard
                .iter()
                .copied()
                .filter_map(|i| {
                    let o = g.object(i)?;
                    let mv = mana_value(o);
                    if !o.is_creature() || mv < 0 || mv as u32 >= loyalty {
                        return None;
                    }
                    let b = body(g, i);
                    (b.life > 0).then_some((i, mv, b.value - 5 * mv))
                })
                .min_by_key(|&(_, mv, value)| Reverse((value, mv)));
            let Some((chosen, x, _)) = chosen else {
                return Some(0);
            };
            plan.pay_x = Some(x as u32);
            plan.announcement.targets = Some(vec![Target::Object(chosen)]);
        }
        Action::Grant => {
            let reqs = menu();
            let chosen = allies(g, p)
                .filter(|&i| {
                    i != id
                        && reqs
                            .iter()
                            .any(|r| r.legal_targets.contains(&Target::Object(i)))
                })
                .min_by_key(|&i| Reverse(body(g, i).value));
            // GideonBlackblade.consider is willing without a target, but the
            // script's ConditionDefined$ Targeted (the grant does nothing
            // without one) then fails SpellAbilityAi.checkConditions.
            let Some(chosen) = chosen else {
                return Some(0);
            };
            plan.announcement.targets = Some(vec![Target::Object(chosen)]);
        }
        Action::Dig => return Some(if loyalty == 1 { 700 } else { 0 }),
        Action::Dragon => {
            let reqs = menu();
            let units = || {
                allies(g, p).filter(|&i| {
                    reqs.iter()
                        .any(|r| r.legal_targets.contains(&Target::Object(i)))
                })
            };
            if !units().any(|i| {
                g.calculated_power(i).is_some_and(|n| n < 5)
                    && g.calculated_toughness(i).is_some_and(|n| n < 5)
            }) {
                return Some(0);
            }
            let Some(worst) = units().min_by_key(|&i| body(g, i).value) else {
                return Some(0);
            };
            plan.announcement.targets = Some(vec![Target::Object(worst)]);
        }
        Action::Ultimate => {
            let power = allies(g, p)
                .filter(|&i| g.current_has_subtype(i, Subtype::Dragon))
                .map(|i| i64::from(g.calculated_power(i).unwrap_or(0)))
                .sum::<i64>();
            let foe = weakest(g, p);
            if power < i64::from(foe.life)
                || !menu()
                    .iter()
                    .any(|r| r.legal_targets.contains(&Target::Player(foe.id)))
            {
                return Some(0);
            }
            plan.announcement.targets = Some(vec![Target::Player(foe.id)]);
            return Some(40000);
        }
    }
    Some(700)
}
