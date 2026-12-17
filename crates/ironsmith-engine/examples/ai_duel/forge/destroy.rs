// SPDX-License-Identifier: GPL-3.0-or-later
//! DestroyAi.checkAiLogic, checkPhaseRestrictions and checkApiLogic for a
//! single destroy instruction. The AILogic hints are recognized from the
//! compiled program of the ability and the permanents around it.
use super::*;
use ironsmith::{
    ChooseSpec, Effect, PlayerFilter,
    ability::ActivatedAbility,
    effects::{CreateTokenEffect, DestroyEffect, ForPlayersEffect, SkipScheduledEffect},
    mana_payment::{ManaPaymentRequest, check_mana_payment},
    object::CounterType,
    resolution::ResolutionProgram,
};
use ironsmith_core::{
    ScheduledSkipKind, effect_capabilities::EffectKind as K, trigger_model::TriggerKind,
};

#[derive(Clone, Copy, PartialEq)]
enum Logic {
    None,
    // MinLoyalty.N: the walker survives the loyalty payment.
    MinLoyalty(u32),
    // Pactivator: destroy one of our own tokens for a Grave Pact trigger.
    Pactivator,
    // OppDestroyYours: an opponent then destroys one of our creatures.
    OppDestroyYours,
    // WillSkipTurn: destroying the source skips our next turn.
    WillSkipTurn,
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

fn programs(o: &Object) -> impl Iterator<Item = &ResolutionProgram> {
    o.abilities.iter().filter_map(|a| match &a.kind {
        AbilityKind::Activated(act) => Some(&act.effects),
        AbilityKind::Triggered(t) => Some(&t.effects),
        _ => None,
    })
}

// Grave Pact, Butcher of Malakir and Dictate of Erebos: a creature we
// control dying makes each other player sacrifice a creature.
fn pact(o: &Object) -> bool {
    o.abilities.iter().any(|a| {
        let AbilityKind::Triggered(t) = &a.kind else {
            return false;
        };
        let ours = |f: &ironsmith::ObjectFilter| {
            f.card_types.contains(&CardType::Creature) && f.controller == Some(PlayerFilter::You)
        };
        let dies = t
            .trigger
            .compiled_model()
            .is_some_and(|model| match &model.kind {
                TriggerKind::Dies { filter } => ours(filter),
                TriggerKind::ZoneChange(z) => {
                    !z.this
                        && z.from == Some(Zone::Battlefield)
                        && z.to == Some(Zone::Graveyard)
                        && z.filter.as_ref().is_some_and(ours)
                }
                _ => false,
            });
        let mut others_sacrifice = false;
        each(&t.effects, &mut |e| {
            if let Some(each) = e.downcast_ref::<ForPlayersEffect>()
                && matches!(each.filter, PlayerFilter::NotYou | PlayerFilter::Opponent)
            {
                for child in &each.effects {
                    walk(child, 0, &mut |x| {
                        others_sacrifice |= matches!(
                            x.0.effect_kind(),
                            K::SacrificeEffect
                                | K::SacrificeTargetEffect
                                | K::SacrificePlayerEffect
                                | K::EachPlayerSacrificesEffect
                        );
                    });
                }
            }
        });
        dies && others_sacrifice
    })
}

fn recognize(
    g: &GameState,
    id: ObjectId,
    program: &ResolutionProgram,
    act: Option<&ActivatedAbility>,
    spec: &ChooseSpec,
    two_choosers: bool,
) -> Logic {
    let Some(source) = g.object(id) else {
        return Logic::None;
    };
    if let Some(act) = act.filter(|a| a.is_loyalty_ability)
        && let Some(n) = costs::components(act.mana_cost.costs())
            .iter()
            .find_map(|part| match part {
                costs::Part::RemoveCounter(CounterType::Loyalty, n) => Some(*n),
                _ => None,
            })
    {
        return Logic::MinLoyalty(n.saturating_add(1));
    }
    if two_choosers {
        return Logic::OppDestroyYours;
    }
    if matches!(spec.base(), ChooseSpec::Source) {
        let mut skips = false;
        each(program, &mut |e| {
            skips |= e.downcast_ref::<SkipScheduledEffect>().is_some_and(|s| {
                s.player == PlayerFilter::You && s.kind == ScheduledSkipKind::Turn
            });
        });
        if skips {
            return Logic::WillSkipTurn;
        }
    }
    // The source makes the tokens of the only subtype it destroys.
    if act.is_some()
        && spec.is_target()
        && let ChooseSpec::Object(filter) = spec.base()
        && filter.card_types.is_empty()
        && !filter.subtypes.is_empty()
    {
        let mut makes = false;
        for program in programs(source) {
            each(program, &mut |e| {
                makes |= e.downcast_ref::<CreateTokenEffect>().is_some_and(|t| {
                    t.token
                        .card
                        .subtypes
                        .iter()
                        .any(|s| filter.subtypes.contains(s))
                });
            });
        }
        if makes {
            return Logic::Pactivator;
        }
    }
    Logic::None
}

fn creatures(g: &GameState, who: PlayerId) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&id| {
            g.current_controller(id) == Some(who)
                && !g.is_phased_out(id)
                && g.calculated_card_types(id).contains(&CardType::Creature)
        })
        .collect()
}

// Undying compiles to a dies trigger with an intervening +1/+1 counter test.
fn undying(o: &Object) -> bool {
    use ironsmith::ConditionExpr as C;
    o.abilities.iter().any(|a| {
        let AbilityKind::Triggered(t) = &a.kind else {
            return false;
        };
        matches!(t.intervening_if.as_ref(), Some(C::Not(inner))
            if matches!(inner.as_ref(), C::TriggeringObjectHadCounters { counter_type, min_count: 1 }
                if *counter_type == CounterType::PlusOnePlusOne))
    })
}

// ComputerUtilCost.canPayCost of an ability of `host` for its controller.
// An affordable payment visits one mana source per mana paid, and
// isManaSourceReserved draws once for each visit.
fn can_pay(g: &GameState, host: ObjectId, act: &ActivatedAbility, memory: &mut Memory) -> bool {
    let Some(who) = g.current_controller(host) else {
        return false;
    };
    let mut mana = 0;
    let payable = act.mana_cost.costs().iter().all(|c| {
        if c.requires_tap() {
            return !g.is_tapped(host)
                && (!g.is_summoning_sick(host)
                    || !g.object(host).is_some_and(|o| o.is_creature())
                    || g.object_has_static_ability_id(host, Key::Haste));
        }
        c.mana_cost_ref().is_none_or(|m| {
            mana += m.mana_value();
            let request = ManaPaymentRequest::new(
                who,
                host,
                ironsmith::costs::PaymentReason::ActivateAbility,
                m.clone(),
            );
            check_mana_payment(g, &request).is_ok()
        })
    });
    if payable {
        for _ in 0..mana {
            memory.percent_roll();
        }
    }
    payable
}

// Battlefield activated abilities of `id`. Forge's isActivatedAbility() is
// !isTrigger(), so mana abilities count unless `mana` is false.
fn activated_with(g: &GameState, id: ObjectId, mana: bool) -> Vec<ActivatedAbility> {
    g.current_abilities(id)
        .map(|abilities| {
            abilities
                .iter()
                .filter(|a| a.functions_in(&Zone::Battlefield))
                .filter_map(|a| match &a.kind {
                    AbilityKind::Activated(act) if mana || !a.is_mana_ability() => {
                        Some(act.clone())
                    }
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default()
}

fn activated(g: &GameState, id: ObjectId) -> Vec<ActivatedAbility> {
    activated_with(g, id, false)
}

// An activated ability (mana abilities included, as c.getAllSpellAbilities()
// lists them) that sacrifices the permanent itself and that its controller
// can pay in response.
fn sacrifices_in_response(g: &GameState, id: ObjectId, memory: &mut Memory) -> bool {
    activated_with(g, id, true).iter().any(|act| {
        act.mana_cost.costs().iter().any(|c| c.is_sacrifice_self()) && can_pay(g, id, act, memory)
    })
}

// ComputerUtil.canRegenerate: every affordable regeneration ability of the
// controller's permanents is paid for in turn until one applies to `id`.
fn regenerates(g: &GameState, id: ObjectId, memory: &mut Memory) -> bool {
    if !g.can_be_regenerated(id) {
        return false;
    }
    let Some(who) = g.current_controller(id) else {
        return false;
    };
    for host in g.battlefield.clone() {
        if g.current_controller(host) != Some(who) || g.is_phased_out(host) {
            continue;
        }
        for act in activated(g, host) {
            let mut applies = None;
            each(&act.effects, &mut |e| {
                if applies.is_none()
                    && let Some(r) = e.downcast_ref::<ironsmith::effects::RegenerateEffect>()
                {
                    // ChooseSpec::base() strips the Target wrapper, so the
                    // targeted case is tested on the spec itself.
                    // getValidCards(tgt.getValidTgts()): the target filter
                    // must admit `id`.
                    applies = Some(if r.target.is_target() {
                        ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                            g,
                            &act.effects,
                            who,
                            Some(host),
                            None,
                        )
                        .iter()
                        .any(|req| req.legal_targets.contains(&Target::Object(id)))
                    } else {
                        matches!(r.target.base(), ChooseSpec::Source) && host == id
                    });
                }
            });
            let Some(applies) = applies else { continue };
            if can_pay(g, host, &act, memory) && applies {
                return true;
            }
        }
    }
    false
}

/// DestroyAi for a spell or activated ability with a destroy instruction.
#[allow(clippy::too_many_arguments)]
pub(super) fn score(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    instant: bool,
    act: Option<&ActivatedAbility>,
    plan: &mut Plan,
    memory: &mut Memory,
) -> Option<i32> {
    if plan.primary != Role::Destroy || plan.mass || !plan.modes.is_empty() {
        return None;
    }
    let mut destroy = None;
    let mut no_regen = false;
    each(program, &mut |e| {
        if destroy.is_none()
            && let Some(d) = e.downcast_ref::<DestroyEffect>()
        {
            no_regen = e.0.effect_kind() == K::DestroyNoRegenerationEffect;
            destroy = Some(d.spec.clone());
        }
    });
    let spec = destroy?;
    if spec.is_all() {
        return None;
    }
    let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
        g,
        program,
        p,
        Some(id),
        None,
    );
    let two_choosers =
        matches!(reqs.as_slice(), [a, b] if a.chooser.is_none() && b.chooser.is_some());
    let logic = recognize(g, id, program, act, &spec, two_choosers);
    let own = g.turn.active_player == p;
    // checkAiLogic, then checkPhaseRestrictions.
    if let Logic::MinLoyalty(n) = logic
        && g.counter_count(id, CounterType::Loyalty) < n
    {
        return Some(0);
    }
    if logic == Logic::Pactivator
        && g.battlefield.iter().any(|&x| {
            g.current_controller(x) == Some(p)
                && !g.is_phased_out(x)
                && g.object(x).is_some_and(pact)
        })
        && !own
        && matches!(g.turn.step, Some(Step::End | Step::DeclareBlockers))
        && opponents(g, p).any(|q| !creatures(g, q.id).is_empty())
    {
        let [req, ..] = reqs.as_slice() else {
            return Some(0);
        };
        let mine: Vec<_> = req
            .legal_targets
            .iter()
            .filter_map(|t| match *t {
                Target::Object(x) if g.current_controller(x) == Some(p) => Some(x),
                _ => None,
            })
            .collect();
        let Some(worst) = tribute::worst(g, &mine) else {
            return Some(0);
        };
        plan.announcement.targets = Some(vec![Target::Object(worst)]);
        return Some(600);
    }
    if reqs.is_empty() {
        // The Defined branch reads only the source itself.
        if !matches!(spec.base(), ChooseSpec::Source) {
            return None;
        }
        let controller = g.current_controller(id)?;
        if logic == Logic::WillSkipTurn {
            let foe = weakest(g, p);
            if controller == p
                || creatures(g, p).len() < creatures(g, foe.id).len()
                || !own
                || g.players[p.index()].life <= 5
            {
                return Some(0);
            }
        }
        let willing = controller != p && !g.object_has_static_ability_id(id, Key::Indestructible);
        return Some(if willing { 500 } else { 0 });
    }
    let req = &reqs[0];
    if req.chooser.is_some() {
        return None;
    }
    let maximum = req.max_targets.unwrap_or(req.legal_targets.len());
    if maximum == 0 {
        return Some(0);
    }
    // The AI destroys its own permanents only for a recognized logic.
    let mut list: Vec<_> = req
        .legal_targets
        .iter()
        .filter_map(|t| match *t {
            Target::Object(x)
                if g.battlefield.contains(&x)
                    && g.current_controller(x)
                        .is_some_and(|q| g.are_opponents(p, q))
                    && !g.object_has_static_ability_id(x, Key::Indestructible) =>
            {
                Some(x)
            }
            _ => None,
        })
        .collect();
    let only_creatures = |list: &[ObjectId]| {
        list.iter()
            .all(|&x| g.calculated_card_types(x).contains(&CardType::Creature))
    };
    if only_creatures(&list) {
        let targets: Vec<_> = list.iter().copied().map(Target::Object).collect();
        if let Some(urgent) = combat::urgent_removal(g, p, Role::Destroy, &targets, memory.profile)
        {
            list.retain(|x| urgent.contains(x));
        }
    }
    if !act.is_some_and(|a| costs::reusable(g, p, id, a)) {
        list.retain(|&x| {
            let Some(o) = g.object(x) else { return false };
            g.counter_count(x, CounterType::Shield) == 0
                && !sacrifices_in_response(g, x, memory)
                && tribute::sac_me(o).is_none()
                && (!undying(o) || g.counter_count(x, CounterType::PlusOnePlusOne) > 0)
        });
    }
    if !no_regen {
        list.retain(|&x| g.regeneration_shield_count(x) == 0 && !regenerates(g, x, memory));
    }
    list.retain(|&x| !threat::dying(g, x, memory.profile, Role::Destroy));
    if list.is_empty() {
        return Some(0);
    }
    let timing = timing::Timing { g, p, id, instant };
    let mut chosen = vec![];
    while chosen.len() < maximum {
        if list.is_empty() {
            if chosen.len() < req.min_targets.max(1) {
                return Some(0);
            }
            break;
        }
        let creatures_only = only_creatures(&list);
        let Some(choice) = evaluate::best(g, &list, memory) else {
            break;
        };
        if creatures_only && logic == Logic::OppDestroyYours {
            let ours = creatures(g, p);
            let best = ours
                .iter()
                .map(|&x| body(g, x).value)
                .max()
                .unwrap_or(i32::MIN);
            if best > body(g, choice).value - 40 {
                return Some(0);
            }
        }
        if maximum == 1 && !timing.removal(memory, choice, 0, false, false) {
            return Some(0);
        }
        list.retain(|&x| x != choice);
        chosen.push(Target::Object(choice));
    }
    let first = match chosen.first() {
        Some(Target::Object(x)) => *x,
        _ => return Some(0),
    };
    plan.announcement.targets = Some(chosen);
    Some(250 + value(g, p, first))
}

/// DestroyAi.doTriggerNoCost: opposing permanents that would stay
/// destroyed come first. A mandatory trigger without one falls back to
/// the worst creature, or else the cheapest permanent, on the battlefield.
pub(in crate::forge) fn trigger_targets(
    g: &GameState,
    c: &TargetsContext,
    memory: &Memory,
) -> Option<Vec<Target>> {
    let [req] = c.requirements.as_slice() else {
        return None;
    };
    let p = c.player;
    let source = g.object(c.source)?;
    if matches!(source.zone, Zone::Hand | Zone::Stack)
        || memory
            .intent
            .as_ref()
            .is_some_and(|(stable, _)| *stable == source.stable_id.object_id())
    {
        return None;
    }
    let mut no_regen = None;
    for a in source.abilities.iter() {
        let AbilityKind::Triggered(t) = &a.kind else {
            continue;
        };
        each(&t.effects, &mut |e| {
            if no_regen.is_none()
                && let Some(d) = e.downcast_ref::<DestroyEffect>()
                && d.spec.is_target()
            {
                no_regen = Some(e.0.effect_kind() == K::DestroyNoRegenerationEffect);
            }
        });
    }
    let no_regen = no_regen?;
    let mandatory = req.min_targets > 0;
    let maximum = req.max_targets.unwrap_or(req.legal_targets.len());
    let mut list: Vec<_> = g
        .battlefield
        .iter()
        .copied()
        .filter(|&x| req.legal_targets.contains(&Target::Object(x)))
        .collect();
    if list.is_empty() || list.len() < req.min_targets {
        return None;
    }
    list.retain(|&x| !threat::dying(g, x, memory.profile, Role::Destroy));
    let mut preferred: Vec<_> = list
        .iter()
        .copied()
        .filter(|&x| {
            !g.object_has_static_ability_id(x, Key::Indestructible)
                && g.current_controller(x)
                    .is_some_and(|q| g.are_opponents(p, q))
                && g.counter_count(x, CounterType::Shield) == 0
        })
        .collect();
    let only_creatures = |list: &[ObjectId]| {
        list.iter()
            .all(|&x| g.calculated_card_types(x).contains(&CardType::Creature))
    };
    if only_creatures(&preferred) {
        let targets: Vec<_> = preferred.iter().copied().map(Target::Object).collect();
        if let Some(urgent) = combat::urgent_removal(g, p, Role::Destroy, &targets, memory.profile)
        {
            preferred.retain(|x| urgent.contains(x));
        }
    }
    if !no_regen {
        preferred.retain(|&x| g.regeneration_shield_count(x) == 0);
    }
    list.retain(|x| !preferred.contains(x));
    if preferred.is_empty() && !mandatory {
        return Some(vec![]);
    }
    let mut chosen = vec![];
    let mut scratch = memory.clone();
    while chosen.len() < maximum {
        if preferred.is_empty() {
            if chosen.len() < req.min_targets && !mandatory {
                return Some(vec![]);
            }
            break;
        }
        let pick = evaluate::best(g, &preferred, &mut scratch)?;
        preferred.retain(|&x| x != pick);
        chosen.push(pick);
    }
    while chosen.len() < req.min_targets && !list.is_empty() {
        let pick = if only_creatures(&list) {
            let mut worst = None;
            for &x in &list {
                let v = body(g, x).value;
                if worst.is_none_or(|(_, w)| v < w) {
                    worst = Some((x, v));
                }
            }
            worst.map(|(x, _)| x)
        } else {
            let mut cheapest = None;
            for &x in &list {
                let v = g.object(x).map_or(0, mana_value);
                if cheapest.is_none_or(|(_, w)| v <= w) {
                    cheapest = Some((x, v));
                }
            }
            cheapest.map(|(x, _)| x)
        }?;
        list.retain(|&x| x != pick);
        chosen.push(pick);
    }
    (chosen.len() >= req.min_targets).then(|| chosen.into_iter().map(Target::Object).collect())
}
