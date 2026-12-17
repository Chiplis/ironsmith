// SPDX-License-Identifier: GPL-3.0-or-later
//! ChangeZoneAi.doSacAndUpgradeLogic (Birthing Pod, Natural Order, Eldritch
//! Evolution) and doSacAndReturnFromGraveLogic (Recurring Nightmare). The
//! AIPreference of the sacrifice is the filter of the compiled sacrifice
//! cost; the goal is the library search or graveyard target of the program.
use super::*;
use ironsmith::{
    ChooseSpec, Comparison, Effect, ObjectFilter, Value,
    costs::Cost,
    effects::{
        ChooseObjectsEffect, EffectContext, MoveToZoneEffect, PutOntoBattlefieldEffect,
        SacrificeEffect, helpers::resolve_objects_from_spec,
    },
    resolution::ResolutionProgram,
};

enum Logic {
    // Search the library for a creature card relative to the sacrifice.
    Upgrade(ObjectFilter),
    // Return target creature card from our graveyard.
    Return,
}

fn walk(e: &Effect, depth: u8, f: &mut dyn FnMut(&Effect)) {
    if depth > 24 {
        return;
    }
    let e = cards::instruction(e);
    f(e);
    e.visit_child_effects(&mut |child| walk(child, depth + 1, f));
}

fn each(program: &ResolutionProgram, f: &mut dyn FnMut(&Effect)) {
    for segment in &program.segments {
        for e in &segment.default_effects {
            walk(e, 0, f);
        }
    }
}

// The AIPreference SacCost$ filter: one creature sacrificed as a cost.
fn sacrifice(costs: &[Cost]) -> Option<ObjectFilter> {
    let mut chosen: Option<&ObjectFilter> = None;
    let mut found = None;
    for c in costs {
        let Some(e) = c.effect_ref() else { continue };
        let e = cards::instruction(e);
        if let Some(choose) = e.downcast_ref::<ChooseObjectsEffect>() {
            if choose.zone == Some(Zone::Battlefield)
                || choose.filter.zone == Some(Zone::Battlefield)
            {
                chosen = Some(&choose.filter);
            }
            continue;
        }
        let filter = if let Some(s) = e.downcast_ref::<SacrificeEffect>() {
            (s.count.constant_integer() == Some(1)).then_some(&s.filter)
        } else if e.0.effect_kind()
            == ironsmith_core::effect_capabilities::EffectKind::SacrificePlayerEffect
        {
            chosen.take()
        } else {
            None
        };
        if let Some(f) = filter {
            if found.is_some() {
                return None;
            }
            found = Some(f.clone());
        }
    }
    found.filter(|f| f.card_types == [CardType::Creature])
}

fn logic(program: &ResolutionProgram) -> Option<Logic> {
    let mut searches = vec![];
    let mut entering = vec![];
    let mut returns = false;
    each(program, &mut |e| {
        if let Some(c) = e.downcast_ref::<ChooseObjectsEffect>()
            && c.is_search
            && c.zone == Some(Zone::Library)
            && c.filter.card_types.contains(&CardType::Creature)
        {
            searches.push((c.tag.clone(), c.filter.clone()));
        }
        if let Some(put) = e.downcast_ref::<PutOntoBattlefieldEffect>()
            && let ChooseSpec::Tagged(tag) = put.target.base()
        {
            entering.push(tag.clone());
        }
        if let Some(m) = e.downcast_ref::<MoveToZoneEffect>()
            && m.zone == Zone::Battlefield
            && m.target.is_target()
            && let ChooseSpec::Object(f) = m.target.base()
            && f.zone == Some(Zone::Graveyard)
            && f.card_types.contains(&CardType::Creature)
        {
            returns = true;
        }
    });
    if let [(tag, filter)] = searches.as_slice()
        && entering.contains(tag)
    {
        return Some(Logic::Upgrade(filter.clone()));
    }
    returns.then_some(Logic::Return)
}

// The mana value an expression of the sacrificed creature evaluates to.
fn amount(v: &Value, sacrificed: i32) -> Option<i32> {
    match v.unhinted() {
        Value::Fixed(n) => Some(*n),
        Value::Add(a, b) => amount(a, sacrificed)?.checked_add(amount(b, sacrificed)?),
        Value::ManaValueOf(spec) if matches!(spec.base(), ChooseSpec::Tagged(_)) => {
            Some(sacrificed)
        }
        _ => None,
    }
}

// The goal of one sacrifice candidate. A goal without a mana value bound
// ("anyCMC") must cost more than the sacrifice.
fn goal(filter: &ObjectFilter, sacrificed: i32) -> Option<ObjectFilter> {
    let mut f = filter.clone();
    f.mana_value = Some(match &filter.mana_value {
        None => Comparison::GreaterThanOrEqual(sacrificed + 1),
        Some(Comparison::EqualExpr(v)) => Comparison::Equal(amount(v, sacrificed)?),
        Some(Comparison::LessThanOrEqualExpr(v)) => {
            Comparison::LessThanOrEqual(amount(v, sacrificed)?)
        }
        Some(Comparison::LessThanExpr(v)) => Comparison::LessThan(amount(v, sacrificed)?),
        Some(Comparison::GreaterThanOrEqualExpr(v)) => {
            Comparison::GreaterThanOrEqual(amount(v, sacrificed)?)
        }
        Some(Comparison::GreaterThanExpr(v)) => Comparison::GreaterThan(amount(v, sacrificed)?),
        Some(other) => other.clone(),
    });
    Some(f)
}

fn matching(g: &GameState, p: PlayerId, source: ObjectId, filter: &ObjectFilter) -> Vec<ObjectId> {
    let mut decisions = ironsmith::decision::SelectFirstDecisionMaker;
    let ctx = EffectContext::new(source, p, &mut decisions);
    resolve_objects_from_spec(g, &ChooseSpec::All(filter.clone()), &ctx).unwrap_or_default()
}

fn cmc(g: &GameState, id: ObjectId) -> i32 {
    g.object(id).map_or(0, mana_value)
}

// A stable sort by mana value, the highest first unless `ascending`.
fn by_cmc(g: &GameState, ids: &mut [ObjectId], ascending: bool) {
    ids.sort_by_key(|&id| {
        let v = cmc(g, id);
        if ascending { v } else { -v }
    });
}

// ComputerUtil.getCardPreference with AIPreferenceOverride Creature.cmcEQn.
fn preferred(g: &GameState, candidates: &[ObjectId], n: i32) -> Option<ObjectId> {
    let list: Vec<_> = candidates
        .iter()
        .copied()
        .filter(|&id| cmc(g, id) == n)
        .collect();
    tribute::worst(g, &list)
}

/// The SacAndUpgrade and SacAndRetFromGrave logics of ChangeZoneAi. A
/// positive decision names the creature to sacrifice.
pub(super) fn score(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    activation: Option<&ironsmith::ability::ActivatedAbility>,
    plan: &mut Plan,
) -> Option<i32> {
    let costs = match activation {
        Some(act) => act.mana_cost.costs(),
        None => g.object(id)?.additional_cost.costs(),
    };
    let sac = sacrifice(costs)?;
    let logic = logic(program)?;
    let candidates: Vec<_> = matching(g, p, id, &sac)
        .into_iter()
        .filter(|&x| g.battlefield.contains(&x) && g.current_controller(x) == Some(p))
        .collect();
    match logic {
        Logic::Upgrade(filter) => {
            // Wait for the second main phase to use creatures cast first.
            if g.turn.phase != Phase::NextMain {
                return Some(0);
            }
            // An exact mana value climbs from the most expensive creature,
            // other goals (SacWorst) from the cheapest.
            let exact = matches!(filter.mana_value, Some(Comparison::EqualExpr(_)));
            let mut list = candidates.clone();
            by_cmc(g, &mut list, !exact);
            for x in list {
                let n = cmc(g, x);
                let Some(goal) = goal(&filter, n) else {
                    continue;
                };
                let found = matching(g, p, id, &goal).into_iter().any(|c| {
                    g.players[p.index()].library.contains(&c)
                        && g.object(c).is_some_and(|o| {
                            !o.supertypes.contains(&ironsmith::Supertype::Legendary)
                                || !g.battlefield.iter().any(|&b| {
                                    g.current_controller(b) == Some(p)
                                        && g.object(b).is_some_and(|b| b.name == o.name)
                                })
                        })
                });
                if found {
                    plan.sacrifice = preferred(g, &candidates, n);
                    return Some(600);
                }
            }
            Some(0)
        }
        Logic::Return => {
            let mut sacs = candidates.clone();
            by_cmc(g, &mut sacs, true);
            let mut dead: Vec<_> = g.players[p.index()]
                .graveyard
                .iter()
                .copied()
                .filter(|&x| g.calculated_card_types(x).contains(&CardType::Creature))
                .collect();
            by_cmc(g, &mut dead, false);
            let (Some(&worst), Some(&best)) = (sacs.first(), dead.first()) else {
                return Some(0);
            };
            if cmc(g, best) <= cmc(g, worst) || body(g, best).value <= body(g, worst).value {
                return Some(0);
            }
            let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                g,
                program,
                p,
                Some(id),
                None,
            );
            if !reqs
                .first()
                .is_some_and(|r| r.legal_targets.contains(&Target::Object(best)))
            {
                return Some(0);
            }
            plan.announcement.targets = Some(vec![Target::Object(best)]);
            plan.sacrifice = preferred(g, &candidates, cmc(g, worst));
            Some(600)
        }
    }
}
