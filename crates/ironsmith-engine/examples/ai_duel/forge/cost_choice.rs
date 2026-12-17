// SPDX-License-Identifier: GPL-3.0-or-later
//! AiCostDecision's typed cost choices with ComputerUtil's chooseTapType,
//! chooseTapTypeAccumulatePower, chooseUntapType, chooseReturnType,
//! chooseExileFrom, choosePutToLibraryFrom and isUselessCounter, the
//! remove-counter tables of CostRemoveAnyCounter and CostRemoveCounter, and
//! PlayerControllerAi.chooseCardsForSplice. Costs are read from the compiled
//! cost components of the prompting source. See NOTICE.md.
use super::*;
use ironsmith::{
    ChooseSpec, Effect, ManaCost, ObjectFilter, Subtype,
    costs::PaymentReason,
    effects::{
        ChooseObjectsEffect, CrewCostEffect, EffectContext, PutCountersEffect,
        RemoveAnyCountersAmongEffect, helpers::resolve_objects_from_spec,
    },
    mana_payment::{ManaPaymentRequest, check_mana_payment},
    object::CounterType as C,
};
use ironsmith_core::effect_capabilities::EffectKind as K;
use std::cmp::Reverse;

/// The typed cost a prompt pays, read from the source's activation costs.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Typed {
    Tap,
    Untap,
    Return,
}

fn cost_effects(o: &Object) -> impl Iterator<Item = (&ironsmith::ActivatedAbility, Vec<&Effect>)> {
    o.abilities.iter().filter_map(|a| {
        let AbilityKind::Activated(act) = &a.kind else {
            return None;
        };
        let effects = act
            .mana_cost
            .costs()
            .iter()
            .filter_map(|c| c.effect_ref())
            .collect();
        Some((act, effects))
    })
}

// "Tap an untapped creature you control" chooses the creatures, then taps
// the chosen group. Untap costs have the same shape.
fn typed(o: &Object) -> Vec<Typed> {
    let mut out = vec![];
    for (_, effects) in cost_effects(o) {
        let mut chosen = false;
        for e in effects {
            let inner = cards::instruction(e);
            if inner.downcast_ref::<ChooseObjectsEffect>().is_some() {
                chosen = true;
                continue;
            }
            if chosen {
                match inner.0.effect_kind() {
                    K::TapEffect => out.push(Typed::Tap),
                    K::UntapEffect => out.push(Typed::Untap),
                    K::ReturnToHandEffect => out.push(Typed::Return),
                    _ => (),
                }
            }
            chosen = false;
        }
    }
    out
}

fn crew_power(o: &Object) -> Option<u32> {
    cost_effects(o).find_map(|(_, effects)| {
        effects.into_iter().find_map(|e| {
            cards::instruction(e)
                .downcast_ref::<CrewCostEffect>()
                .filter(|c| !c.teamwork)
                .map(|c| c.required_power)
        })
    })
}

// The remove-counter cost and whether it has Power Conduit's
// AIRemoveCounterCostPriority:ANY shape: one counter of any kind from a
// permanent you control (not "another"), paying for an ability that puts
// counters on a chosen target, modes included. Self-pumping costs such as
// Hexavus's carry no ANY hint in Forge.
fn removal(o: &Object) -> Option<(&RemoveAnyCountersAmongEffect, bool)> {
    cost_effects(o).find_map(|(act, effects)| {
        let cost = effects
            .into_iter()
            .find_map(|e| cards::instruction(e).downcast_ref::<RemoveAnyCountersAmongEffect>())?;
        let mut targeted = false;
        for e in act.effects.flattened_default_effects() {
            puts_on_target(e, 0, &mut targeted);
        }
        let any = targeted
            && cost.count == 1
            && cost.counter_type.is_none()
            && !cost.filter.other
            && cost.filter.controller == Some(ironsmith::PlayerFilter::You);
        Some((cost, any))
    })
}

fn puts_on_target(e: &Effect, depth: u8, found: &mut bool) {
    if depth > 24 || *found {
        return;
    }
    let e = cards::instruction(e);
    if e
        .downcast_ref::<PutCountersEffect>()
        .is_some_and(|put| put.target.is_target())
    {
        *found = true;
        return;
    }
    e.visit_child_effects(&mut |child| puts_on_target(child, depth + 1, found));
}

// Position in the zone list Java iterates (battlefield, hand or graveyard).
fn position(g: &GameState, id: ObjectId) -> usize {
    let Some(o) = g.object(id) else {
        return usize::MAX;
    };
    let list = match o.zone {
        Zone::Battlefield => &g.battlefield,
        Zone::Hand => &g.players[o.owner.index()].hand,
        Zone::Graveyard => &g.players[o.owner.index()].graveyard,
        _ => return usize::MAX,
    };
    list.iter().position(|x| *x == id).unwrap_or(usize::MAX)
}

fn legal(g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
    let mut ids: Vec<_> = c
        .candidates
        .iter()
        .filter(|x| x.legal)
        .map(|x| x.id)
        .collect();
    ids.dedup();
    ids.sort_by_key(|&id| position(g, id));
    ids
}

// Keep the prompt's own constraints authoritative.
fn checked(g: &GameState, c: &SelectObjectsContext, ids: Vec<ObjectId>) -> Option<Vec<ObjectId>> {
    if ids.len() < c.min || c.max.is_some_and(|n| ids.len() > n) {
        return None;
    }
    let mut menu = c.clone();
    menu.candidates.retain(|x| ids.contains(&x.id));
    menu.min = ids.len();
    menu.max = Some(ids.len());
    menu.allow_partial_completion = false;
    fallback::objects(g, &menu)?;
    Some(ids)
}

/// AiCostDecision for the object prompts of typed costs, and the splice
/// announcement.
pub(super) fn objects(g: &GameState, c: &SelectObjectsContext) -> Option<Vec<ObjectId>> {
    let source = c.source?;
    let o = g.object(source)?;
    let d = c.description.as_str();
    let ids = legal(g, c);
    let power = |id: &ObjectId| evaluate::combat_power(g, *id);
    let take = |mut ids: Vec<ObjectId>, n: usize| {
        ids.truncate(n);
        ids
    };
    let chosen = if d == "Choose creatures to crew" {
        crew(g, &ids, crew_power(o)?)?
    } else if d.starts_with("Reveal cards to splice onto ") {
        splice(g, c.player, source, ids)
    } else if d.starts_with("Choose a permanent to return: ")
        || d.starts_with("Choose permanents to return: ")
    {
        // chooseReturnType
        let mut ids = ids;
        ids.sort_by_key(power);
        take(ids, c.min)
    } else if d.starts_with("Choose an object to exile: ") {
        // chooseExileFromList
        if !ids
            .iter()
            .all(|id| g.object(*id).is_some_and(|x| x.zone == Zone::Graveyard))
        {
            return None;
        }
        let mut ids = ids;
        ids.sort_by_key(power);
        take(ids, c.min)
    } else if d.starts_with("Choose an object to move to library: ") {
        // choosePutToLibraryFrom reverses the ascending order outside the hand.
        let hand = ids
            .iter()
            .all(|id| g.object(*id).is_some_and(|x| x.zone == Zone::Hand));
        let mut ids = ids;
        ids.sort_by_key(power);
        if !hand {
            ids.reverse();
        }
        take(ids, c.min)
    } else if d.starts_with("Choose a card to reveal: ") {
        // AiController.getCardsToDiscard over the valid cards.
        if ids.len() <= c.min {
            ids
        } else {
            let mut menu = c.clone();
            menu.description = "Choose a card to discard".into();
            discard::choose(g, &menu)?
        }
    } else if d == "Choose one object to remove counters from" {
        let (cost, _) = removal(o)?;
        if !cost.single_object {
            return None;
        }
        let plan = removal_plan(g, c.player, source)?;
        let first = plan.first()?.0;
        vec![first]
    } else if d.starts_with("Choose exactly ") {
        let kinds = typed(o);
        let tapped = ids.iter().all(|&id| g.is_tapped(id));
        let kind = if kinds.contains(&Typed::Return) {
            Typed::Return
        } else if tapped && kinds.contains(&Typed::Untap) {
            Typed::Untap
        } else if !tapped && kinds.contains(&Typed::Tap) {
            Typed::Tap
        } else {
            return None;
        };
        let mut ids = ids;
        if kind != Typed::Untap {
            // chooseTapType and chooseReturnType
            ids.sort_by_key(power);
        } else {
            // chooseUntapType
            ids.sort_by_key(|id| Reverse(power(id)));
        }
        take(ids, c.min)
    } else {
        return None;
    };
    if d.starts_with("Reveal cards to splice onto ") {
        return Some(chosen);
    }
    checked(g, c, chosen)
}

// chooseTapTypeAccumulatePower accumulates from the worst creature. The
// evaluation sort is stable and then reversed, so equal creatures are taken
// from the end of the battlefield.
fn crew(g: &GameState, ids: &[ObjectId], amount: u32) -> Option<Vec<ObjectId>> {
    let amount = amount as i32;
    let mut list = ids.to_vec();
    list.sort_by_key(|&id| Reverse(body(g, id).value));
    list.reverse();
    let mut chosen = vec![];
    let mut total = 0;
    let power = |id: ObjectId| g.calculated_power(id).unwrap_or(0);
    for id in list {
        let pow = power(id);
        if pow <= 0 {
            continue;
        }
        if pow >= amount {
            chosen.clear();
        }
        chosen.push(id);
        total = chosen.iter().map(|&x| power(x)).sum();
        if total >= amount {
            break;
        }
    }
    (total >= amount).then_some(chosen)
}

// PlayerControllerAi.chooseCardsForSplice keeps every splice card, in
// descending mana value, while the spell with all chosen splice costs stays
// payable. Mana the spliced effects would add is not counted.
fn splice(g: &GameState, p: PlayerId, spell: ObjectId, mut ids: Vec<ObjectId>) -> Vec<ObjectId> {
    let Some(o) = g.object(spell) else {
        return vec![];
    };
    let mut pips: Vec<_> = o
        .mana_cost
        .as_ref()
        .map(|m| m.pips().to_vec())
        .unwrap_or_default();
    ids.sort_by_key(|&id| Reverse(g.object(id).map_or(0, mana_value)));
    let mut chosen = vec![];
    for id in ids {
        let Some(card) = g.object(id) else { continue };
        let Some(spec) = card.abilities.iter().find_map(|a| match &a.kind {
            AbilityKind::Static(s) => s.splice_spec(),
            _ => None,
        }) else {
            continue;
        };
        let mut extra = vec![];
        let mut other = false;
        for part in spec.cost.costs() {
            if let Some(m) = part.mana_cost_ref() {
                extra.extend(m.pips().iter().cloned());
            } else {
                other = true;
            }
        }
        if other {
            continue;
        }
        let combined: Vec<_> = pips.iter().cloned().chain(extra).collect();
        let request = ManaPaymentRequest::new(
            p,
            spell,
            PaymentReason::CastSpell,
            ManaCost::from_pips(combined.clone()),
        )
        .with_spend_policy(g.mana_spend_policy_for_reason(
            p,
            Some(spell),
            PaymentReason::CastSpell,
        ));
        if check_mana_payment(g, &request).is_ok() {
            pips = combined;
            chosen.push(id);
        }
    }
    chosen
}

// Undying and persist compile to a dies trigger with an intervening
// counter condition.
fn dies_without(o: &Object, k: C) -> bool {
    use ironsmith::ConditionExpr as X;
    o.abilities.iter().any(|a| {
        let AbilityKind::Triggered(t) = &a.kind else {
            return false;
        };
        matches!(t.intervening_if.as_ref(), Some(X::Not(inner))
            if matches!(inner.as_ref(), X::TriggeringObjectHadCounters { counter_type, min_count: 1 }
                if *counter_type == k))
    })
}

// The host's own entry counters for other creatures name the counters to
// remove first (Tayam, Luminous Enigma's AIRemoveCounterCostPriority).
fn priority(o: &Object) -> Vec<C> {
    o.abilities
        .iter()
        .filter_map(|a| match &a.kind {
            AbilityKind::Static(s) => match s.compiled_model().map(|m| &m.payload) {
                Some(
                    ironsmith_core::StaticAbilityPayload::EntersWithCountersAndSubtypesForFilter {
                        counter,
                        counter_kinds_from: None,
                        ..
                    },
                ) => Some(*counter),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

type Table = Vec<(ObjectId, C, u32)>;

fn put(table: &mut Table, id: ObjectId, k: C, n: u32) {
    if let Some(e) = table.iter_mut().find(|(x, y, _)| *x == id && *y == k) {
        e.2 += n;
    } else {
        table.push((id, k, n));
    }
}

// GameEntityCounterTable.filterToRemove.
fn rest(g: &GameState, table: &Table, id: ObjectId) -> Vec<(C, u32)> {
    let Some(o) = g.object(id) else { return vec![] };
    o.counters
        .iter()
        .filter_map(|(k, n)| {
            let used: u32 = table
                .iter()
                .filter(|(x, y, _)| *x == id && y == k)
                .map(|e| e.2)
                .sum();
            let left = n.saturating_sub(used);
            (left > 0).then_some((*k, left))
        })
        .collect()
}

// AiCostDecision.removeCounter. It compares each card's count with the
// whole remaining amount, so it can remove more than the cost asks for.
fn remove_from(
    g: &GameState,
    table: &mut Table,
    mut prefs: Vec<ObjectId>,
    k: C,
    still: u32,
) -> u32 {
    let mut removed = 0;
    prefs.sort_by_key(|&id| g.counter_count(id, k));
    for id in prefs {
        if still <= removed {
            break;
        }
        let n = g.counter_count(id, k).min(still);
        if n > 0 {
            removed += n;
            put(table, id, k, n);
        }
    }
    removed
}

/// AiCostDecision.visit(CostRemoveAnyCounter) and, for a single permanent
/// with a named counter, visit(CostRemoveCounter). None stands for Forge's
/// null payment.
pub(super) fn removal_plan(g: &GameState, p: PlayerId, host: ObjectId) -> Option<Table> {
    let o = g.object(host)?;
    let (cost, any) = removal(o)?;
    let c = cost.count;
    if c == 0 {
        return None;
    }
    let mut decisions = ironsmith::decision::SelectFirstDecisionMaker;
    let ctx = EffectContext::new(host, p, &mut decisions);
    let filter: &ObjectFilter = &cost.filter;
    let mut list =
        resolve_objects_from_spec(g, &ChooseSpec::All(filter.clone()), &ctx).unwrap_or_default();
    list.retain(|&id| {
        g.battlefield.contains(&id)
            && g.current_controller(id) == Some(p)
            && g.object(id)
                .is_some_and(|x| x.counters.iter().any(|(_, n)| *n > 0))
    });
    list.sort_by_key(|&id| position(g, id));
    let kind = cost.counter_type;
    if cost.single_object
        && let Some(k) = kind
    {
        let id = list.into_iter().find(|&id| g.counter_count(id, k) >= c)?;
        return Some(vec![(id, k, c)]);
    }
    if list.is_empty() {
        return None;
    }
    let mut table = Table::new();
    let mut done = 0;
    let has = |id: ObjectId, k: C| g.counter_count(id, k) > 0;
    let keyed = |k: C, other: C| {
        list.iter()
            .copied()
            .filter(|&id| has(id, k) && g.object(id).is_some_and(|x| dies_without(x, other)))
            .collect::<Vec<_>>()
    };
    if c > done && kind.is_none_or(|k| k == C::MinusOneMinusOne) {
        let prefs = keyed(C::MinusOneMinusOne, C::MinusOneMinusOne);
        done += remove_from(g, &mut table, prefs, C::MinusOneMinusOne, c - done);
    }
    if c > done && kind.is_none_or(|k| k == C::PlusOnePlusOne) {
        let prefs = keyed(C::PlusOnePlusOne, C::PlusOnePlusOne);
        done += remove_from(g, &mut table, prefs, C::PlusOnePlusOne, c - done);
    }
    let first = priority(o);
    let any = first.is_empty() && any;
    if c > done && kind.is_none() {
        for k in &first {
            for &id in &list {
                let n = g.counter_count(id, *k).min(c.saturating_sub(done));
                if n > 0 {
                    done += n;
                    put(&mut table, id, *k, n);
                }
            }
        }
    }
    for stage in [0, 1] {
        if c <= done || kind.is_some() {
            break;
        }
        let test = |id: ObjectId, k: C| {
            if stage == 0 {
                counter_choice::negative(g, id, &k)
            } else {
                counter_choice::useless(g, id, k)
            }
        };
        for &id in &list {
            for (k, left) in rest(g, &table, id) {
                if test(id, k) {
                    let n = left.min(c.saturating_sub(done));
                    if n > 0 {
                        done += n;
                        put(&mut table, id, k, n);
                    }
                }
            }
        }
    }
    // Chronozoa's time counters are recognized by name in Forge and are not
    // ported. Quest counters on permanents without MaxQuestEffect.
    if c > done && kind.is_none_or(|k| k == C::Quest) {
        let mut prefs: Vec<_> = list
            .iter()
            .copied()
            .filter(|&id| has(id, C::Quest))
            .collect();
        prefs.sort_by_key(|&id| Reverse(g.counter_count(id, C::Quest)));
        for id in prefs {
            let n = g.counter_count(id, C::Quest).min(c.saturating_sub(done));
            if n > 0 {
                done += n;
                put(&mut table, id, C::Quest, n);
            }
        }
    }
    if c > done && kind.is_none_or(|k| k == C::Lore) {
        let prefs: Vec<_> = list
            .iter()
            .copied()
            .filter(|&id| has(id, C::Lore) && g.calculated_subtypes(id).contains(&Subtype::Saga))
            .collect();
        done += remove_from(g, &mut table, prefs, C::Lore, c - done);
    }
    if c > done
        && let Some(k) = kind
    {
        for &id in &list {
            let n = g.counter_count(id, k).min(c.saturating_sub(done));
            if n > 0 {
                done += n;
                put(&mut table, id, k, n);
            }
        }
    }
    if c > done && kind.is_none() && any {
        for &id in &list {
            for (k, left) in rest(g, &table, id) {
                let n = left.min(c.saturating_sub(done));
                if n > 0 {
                    done += n;
                    put(&mut table, id, k, n);
                }
            }
        }
    }
    (!table.is_empty()).then_some(table)
}

/// The amounts of a remove-counters-from-among cost, by permanent.
pub(super) fn distribute(g: &GameState, c: &DistributeContext) -> Option<Vec<(Target, u32)>> {
    let source = c.source?;
    let (cost, _) = removal(g.object(source)?)?;
    if cost.count != c.total || cost.single_object {
        return None;
    }
    let plan = removal_plan(g, c.player, source)?;
    let mut left = c.total;
    let mut out = vec![];
    for t in &c.targets {
        let Target::Object(id) = t.target else {
            return None;
        };
        let n = plan
            .iter()
            .filter(|e| e.0 == id)
            .map(|e| e.2)
            .sum::<u32>()
            .min(left);
        if n > 0 {
            left -= n;
            out.push((t.target, n));
        }
    }
    Some(out)
}

/// The kinds of counters to remove from one permanent for that cost.
pub(super) fn counters(g: &GameState, c: &CountersContext) -> Option<Vec<(C, u32)>> {
    let source = c.source?;
    let Target::Object(id) = c.target else {
        return None;
    };
    removal(g.object(source)?)?;
    let plan = removal_plan(g, c.player, source)?;
    let mut left = u32::try_from(c.max_total).unwrap_or(u32::MAX);
    let mut out = vec![];
    for (_, k, n) in plan.into_iter().filter(|e| e.0 == id) {
        let available = c
            .available_counters
            .iter()
            .find(|(x, _)| *x == k)
            .map_or(0, |e| e.1);
        let n = n.min(left).min(available);
        if n > 0 {
            left -= n;
            out.push((k, n));
        }
    }
    let total: u32 = out.iter().map(|e| e.1).sum();
    (u64::from(total) >= c.min_total).then_some(out)
}
