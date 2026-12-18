// SPDX-License-Identifier: GPL-3.0-or-later
//! AiAttackController attack taxes (doAssault and the payments that
//! follow a declaration), attack limits, exalted and reinforceWithBanding.
//! Everything is read from compiled static abilities and triggers.
use super::*;
use evaluate::Body;
use ironsmith::{
    decisions::spec::AttackerDeclaration,
    static_abilities::{AttackTaxTargetKind, StaticAbility},
};

fn statics(g: &GameState, id: ObjectId) -> Vec<StaticAbility> {
    g.current_abilities(id)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|a| match a.kind {
            AbilityKind::Static(s) => Some(s),
            _ => None,
        })
        .collect()
}

fn permanents(g: &GameState, p: PlayerId) -> impl Iterator<Item = ObjectId> + '_ {
    g.battlefield
        .iter()
        .copied()
        .filter(move |&id| g.current_controller(id) == Some(p) && !g.is_phased_out(id))
}

// The generic mana of a compiled attack cost. A dynamic amount (Sphere
// of Safety's X) is evaluated for the imposing permanent.
fn mana_of(g: &GameState, cost: &ironsmith::cost::TotalCost, source: ObjectId, p: PlayerId) -> u32 {
    let ctx = ironsmith::effects::EffectContext::new_default(source, p);
    let value = |v: &Option<ironsmith::Value>| {
        v.as_ref().map(|v| {
            ironsmith::effects::helpers::resolve_value(g, v, &ctx)
                .unwrap_or(0)
                .max(0) as u32
        })
    };
    let mut total = 0u32;
    for c in cost.costs() {
        if let Some(m) = c.mana_cost_ref() {
            total = total.saturating_add(m.mana_value());
        } else if let Some(d) = c.dynamic_mana_cost_ref() {
            let mut n = d.base.mana_value();
            if d.base.has_x() {
                n = n.saturating_add(value(&d.x_value).unwrap_or(0));
            }
            n = n.saturating_add(value(&d.additional_generic).unwrap_or(0));
            if let Some(m) = value(&d.multiplier) {
                n = n.saturating_mul(m);
            }
            total = total.saturating_add(n);
        }
    }
    total
}

fn defender_tax(
    g: &GameState,
    attacker: ObjectId,
    defender: PlayerId,
    kind: AttackTaxTargetKind,
) -> u32 {
    let mut total = 0u32;
    for id in permanents(g, defender) {
        for s in statics(g, id) {
            if s.generic_attack_tax_applies_to(kind)
                && let Some(n) = s.generic_attack_tax_per_attacker_against_you(g, id, defender)
            {
                total = total.saturating_add(n);
            }
            if let Some(cost) = s.attack_cost_for_declaration(g, id, defender, attacker, kind) {
                total = total.saturating_add(mana_of(g, &cost, id, defender));
            }
        }
    }
    total
}

fn own_cost(g: &GameState, attacker: ObjectId) -> u32 {
    let Some(controller) = g.current_controller(attacker) else {
        return 0;
    };
    let mut total = 0u32;
    for s in statics(g, attacker) {
        if let Some(n) = s.generic_attack_mana_cost_for_source(g, attacker, controller) {
            total = total.saturating_add(n);
        }
        if let Some(cost) = s.self_attack_cost_for_declaration(g, attacker, controller, attacker) {
            total = total.saturating_add(mana_of(g, &cost, attacker, controller));
        }
    }
    total
}

// CombatUtil.getAttackCost: the generic mana an attacker pays to attack
// `defender`, from the defender's compiled attack taxes (Propaganda,
// Ghostly Prison, Sphere of Safety, Windborn Muse) and its own costs.
pub(super) fn tax(g: &GameState, attacker: ObjectId, defender: PlayerId) -> u32 {
    defender_tax(g, attacker, defender, AttackTaxTargetKind::Player)
        .saturating_add(own_cost(g, attacker))
}

fn declaration_tax(g: &GameState, a: &AttackerDeclaration) -> u32 {
    ironsmith::combat_state::defending_player_for_attack_target(g, &a.target).map_or(0, |d| {
        defender_tax(g, a.creature, d, AttackTaxTargetKind::from(&a.target))
            .saturating_add(own_cost(g, a.creature))
    })
}

// Untapped sources that add one mana for {T} alone. Creatures need to be
// able to tap, and creatures in `tapping` are tapped by the attack.
pub(super) fn free_mana(g: &GameState, p: PlayerId, tapping: &[ObjectId]) -> u32 {
    permanents(g, p)
        .filter(|&id| {
            if g.is_tapped(id) || tapping.contains(&id) {
                return false;
            }
            let creature = g.calculated_card_types(id).contains(&CardType::Creature);
            if creature
                && g.is_summoning_sick(id)
                && !g.object_has_static_ability_id(id, Key::Haste)
            {
                return false;
            }
            let basic = g.calculated_card_types(id).contains(&CardType::Land)
                && g.calculated_subtypes(id)
                    .iter()
                    .any(|&kind| ironsmith::Ability::basic_land_mana(kind).is_some());
            basic
                || g.current_abilities(id).unwrap_or_default().iter().any(|a| {
                    let AbilityKind::Activated(act) = &a.kind else {
                        return false;
                    };
                    a.is_mana_ability() && act.mana_cost.costs().iter().all(|c| c.requires_tap())
                })
        })
        .count() as u32
}

// CardLists.sortByPowerDesc over the creatures in play: a stable sort of
// battlefield order.
pub(super) fn by_power(g: &GameState, ids: &mut [ObjectId]) {
    let index = |id: &ObjectId| g.battlefield.iter().position(|x| x == id);
    ids.sort_by_key(|id| {
        (
            std::cmp::Reverse(g.calculated_power(*id).unwrap_or(0)),
            index(id),
        )
    });
}

// PhaseHandler.declareAttackersTurnBasedAction taps the attackers, then
// asks for each attack cost in declaration order (combat.getAttackers()).
// The AI pays while it can and removes the attackers it cannot pay for.
// `out` must already be in AiAttackController's declaration order (see
// `order`).
pub(super) fn pay(g: &GameState, p: PlayerId, out: &mut Vec<AttackerDeclaration>) {
    let costs: Vec<_> = out.iter().map(|a| declaration_tax(g, a)).collect();
    if costs.iter().all(|&c| c == 0) {
        return;
    }
    let tapping: Vec<_> = out
        .iter()
        .map(|a| a.creature)
        .filter(|&id| !g.object_has_static_ability_id(id, Key::Vigilance))
        .collect();
    let mut mana = free_mana(g, p, &tapping);
    let mut keep = costs.iter().map(|&cost| {
        let paid = cost <= mana;
        if paid {
            mana -= cost;
        }
        paid
    });
    out.retain(|_| keep.next().unwrap_or(true));
}

// sortAttackers: creatures with an Attacks trigger (TriggerType.Attacks,
// which includes exalted) come first, for battle cry.
pub(super) fn attack_trigger(g: &GameState, id: ObjectId) -> bool {
    use ironsmith_core::trigger_model::TriggerKind;
    g.current_abilities(id).unwrap_or_default().iter().any(|a| {
        let AbilityKind::Triggered(t) = &a.kind else {
            return false;
        };
        t.trigger.compiled_model().is_some_and(|m| {
            matches!(
                m.kind,
                TriggerKind::ThisAttacks
                    | TriggerKind::ThisAttacksWhileYouControl { .. }
                    | TriggerKind::ThisAndAnotherAttackDifferentPlayers
                    | TriggerKind::ThisAttacksPlayerWhoControlsAtLeast { .. }
                    | TriggerKind::ThisAttacksPlayerWithMostLife
                    | TriggerKind::ThisAttacksWithGreaterPower
                    | TriggerKind::ThisAttacksWithNOthers { .. }
                    | TriggerKind::ThisAttacksWithExactNOthers { .. }
                    | TriggerKind::ThisAttacksWhileSaddled
                    | TriggerKind::Attacks { .. }
                    | TriggerKind::AttacksWhileSaddled { .. }
                    | TriggerKind::AttacksAlone { .. }
                    | TriggerKind::AttacksYou { .. }
            )
        })
    })
}

// The order in which declareAttackers adds attackers to combat: the
// committed attackers first (in `committed` order), then the others in
// descending power order. The normal attack (`sorted`) instead uses
// sortAttackers over the notNeededAsBlockers list `freed`.
pub(super) fn order(
    g: &GameState,
    out: &mut [AttackerDeclaration],
    committed: &[ObjectId],
    sorted: Option<&[ObjectId]>,
) {
    let mut power: Vec<_> = out.iter().map(|a| a.creature).collect();
    by_power(g, &mut power);
    let at = |list: &[ObjectId], id: ObjectId| list.iter().position(|&x| x == id);
    out.sort_by_cached_key(|a| {
        let id = a.creature;
        let first = at(committed, id);
        let (trigger, listed) = match sorted {
            Some(freed) if first.is_none() => (!attack_trigger(g, id), at(freed, id)),
            _ => (false, None),
        };
        (
            first.is_none(),
            first,
            trigger,
            listed.is_none(),
            listed,
            at(&power, id),
        )
    });
}

// The committed attackers in declaration order: the forced attackers,
// then the remembered mandatory attackers, each in descending power order.
pub(super) fn committed(g: &GameState, c: &AttackersContext, memory: &Memory) -> Vec<ObjectId> {
    let mut forced: Vec<_> = c
        .attacker_options
        .iter()
        .filter(|o| o.must_attack)
        .map(|o| o.creature)
        .collect();
    by_power(g, &mut forced);
    let mut remembered: Vec<_> = c
        .attacker_options
        .iter()
        .map(|o| o.creature)
        .filter(|id| !forced.contains(id) && memory.attackers.contains(id))
        .collect();
    by_power(g, &mut remembered);
    forced.extend(remembered);
    forced
}

// GlobalAttackRestrictions: a limit on all attackers (Silent Arbiter)
// takes precedence over a limit on attackers of the defender (Crawlspace).
pub(super) fn limit(g: &GameState, defender: PlayerId) -> Option<usize> {
    let all = || {
        g.battlefield
            .iter()
            .copied()
            .filter(|&id| !g.is_phased_out(id))
            .flat_map(|id| statics(g, id))
    };
    all()
        .filter_map(|s| s.max_creatures_can_attack_each_combat())
        .min()
        .or_else(|| {
            permanents(g, defender)
                .flat_map(|id| statics(g, id))
                .filter_map(|s| s.max_creatures_can_attack_you_each_combat())
                .min()
        })
}

// Triggers of a player's permanents that fire when a creature attacks
// alone: exalted (+1/+1 for the attacker) and grants of double strike
// (Rafiq of the Many) or lifelink (Battlegrace Angel).
#[derive(Default)]
pub(super) struct Alone {
    pub exalted: i32,
    pub double_strike: bool,
    pub lifelink: bool,
}

pub(super) fn alone(g: &GameState, p: PlayerId) -> Alone {
    use ironsmith::effects::{ModifyPowerToughnessEffect, continuous::ApplyContinuousEffect};
    use ironsmith_core::trigger_model::TriggerKind;
    let mut out = Alone::default();
    for id in permanents(g, p) {
        for a in g.current_abilities(id).unwrap_or_default() {
            let AbilityKind::Triggered(t) = &a.kind else {
                continue;
            };
            if !t
                .trigger
                .compiled_model()
                .is_some_and(|m| matches!(m.kind, TriggerKind::AttacksAlone { .. }))
            {
                continue;
            }
            for e in t
                .effects
                .segments
                .iter()
                .flat_map(|s| &s.default_effects)
                .map(cards::instruction)
            {
                if let Some(x) = e.downcast_ref::<ModifyPowerToughnessEffect>()
                    && x.power.constant_integer() == Some(1)
                    && x.toughness.constant_integer() == Some(1)
                {
                    out.exalted += 1;
                }
                if let Some(x) = e.downcast_ref::<ApplyContinuousEffect>()
                    && let Some(ironsmith::Modification::AddAbility(grant)) = &x.modification
                {
                    out.double_strike |= grant.id() == Key::DoubleStrike;
                    out.lifelink |= grant.id() == Key::Lifelink;
                }
            }
        }
    }
    out
}

fn evasive(g: &GameState, id: ObjectId) -> bool {
    [
        Key::Flying,
        Key::Shadow,
        Key::Horsemanship,
        Key::Fear,
        Key::Intimidate,
        Key::Skulk,
        Key::Protection,
    ]
    .into_iter()
    .any(|k| g.object_has_static_ability_id(id, k))
}

fn blockers(g: &GameState, foe: PlayerId) -> Vec<ObjectId> {
    permanents(g, foe)
        .filter(|&id| {
            g.calculated_card_types(id).contains(&CardType::Creature)
                && !g.is_tapped(id)
                && g.can_block(id)
        })
        .collect()
}

// doAssault drops the attackers whose tax exceeds the mana left, paying
// first for unblockable attackers and then tramplers. The categorized
// order puts evasive attackers first (COMBAT_ASSAULT_ATTACK_EVASION_PREDICTION).
pub(super) fn unaffordable(
    g: &GameState,
    p: PlayerId,
    foe: PlayerId,
    ids: &[ObjectId],
) -> Vec<ObjectId> {
    let mut order = ids.to_vec();
    by_power(g, &mut order);
    order.sort_by_key(|&id| !evasive(g, id));
    let mut costs: Vec<(ObjectId, u32)> = order
        .iter()
        .map(|&id| (id, tax(g, id, foe)))
        .filter(|&(_, c)| c > 0)
        .collect();
    let mut free = free_mana(g, p, &[]);
    if costs.iter().map(|&(_, c)| c).sum::<u32>() <= free {
        return vec![];
    }
    // accountedBlockers: with COMBAT_ASSAULT_ATTACK_EVASION_PREDICTION (set
    // in every profile) each blockable attacker that is paid for uses up
    // its potential best blockers, so a later attacker may get through.
    let mut accounted = blockers(g, foe);
    let trample = |id: ObjectId| g.object_has_static_ability_id(id, Key::Trample);
    let mut dropped = vec![];
    let mut queue: std::collections::VecDeque<_> = order.into();
    while let Some(id) = queue.pop_front() {
        let cost = costs.iter().find(|(x, _)| *x == id).map_or(0, |&(_, c)| c);
        if cost > free {
            dropped.push(id);
            costs.retain(|(x, _)| *x != id);
            continue;
        }
        let mut legal: Vec<_> = accounted
            .iter()
            .copied()
            .filter(|&b| combat::legal_block(g, id, b))
            .collect();
        let (min, max) = g.object(id).map_or((1, None), |o| {
            (
                ironsmith::rules::combat::minimum_blockers_with_game(o, g),
                ironsmith::rules::combat::maximum_blockers(o, g),
            )
        });
        // CombatUtil.canBeBlocked asks canAttackerBeBlockedWithAmount for
        // the number of legal blockers.
        let n = legal.len();
        let unblockable = n == 0 || n < min || max.is_some_and(|m| n > m);
        if !unblockable {
            if cost > 0 && !trample(id) && costs.iter().any(|&(x, _)| trample(x)) {
                queue.push_back(id);
                continue;
            }
            // getPotentialBestBlockers: the minimum number of legal
            // blockers, strongest first.
            by_power(g, &mut legal);
            legal.truncate(min);
            accounted.retain(|b| !legal.contains(b));
        }
        free -= cost;
        costs.retain(|(x, _)| *x != id);
    }
    dropped
}

// isEffectiveAttacker for damage dealt if unblocked. Before the first
// declaration, an attacker whose damage equals the exalted count is only
// effective alone or at aggression 6. Java compares the unmodified damage,
// so this applies to any attacker with exactly that much power.
pub(super) fn effective(
    damage: i32,
    exalted: i32,
    first: bool,
    candidates: usize,
    aggression6: bool,
) -> bool {
    if damage > 0
        && (!(first && exalted > 0 && damage == exalted) || candidates == 1 || aggression6)
    {
        return true;
    }
    candidates == 1 && exalted > 0
}

// shouldAttack at aggression 6 ("expecting to at least kill a creature of
// equal value or not be blocked"), including isEffectiveAttacker.
#[allow(clippy::too_many_arguments)]
fn exalted_attack(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    a: &Body,
    defenders: &[(ObjectId, Body)],
    exalted: i32,
    candidates: usize,
    declared: &[ObjectId],
    parity: bool,
    memory: &mut Memory,
) -> bool {
    if !attack_hazards::effective(g, p, id, a, exalted, declared, candidates, true) {
        return false;
    }
    let Some(foe) = defenders
        .first()
        .and_then(|(b, _)| g.current_controller(*b))
    else {
        // No opposing creature: nothing can block.
        return true;
    };
    // AiAttackController.blockers: the opposing creatures that can block.
    let blockers: Vec<_> = defenders
        .iter()
        .filter(|(b, _)| !g.is_tapped(*b) && g.can_block(*b))
        .collect();
    let valid: Vec<_> = blockers
        .iter()
        .filter(|(b, _)| combat::legal_block(g, id, *b))
        .copied()
        .collect();
    let has_attack_effect = attack_hazards::has_attack_effect(g, id);
    let has_combat_effect = a.wither || a.lifelink || combat_hints::combat_effect(g, id);
    let toughness: i32 = valid.iter().map(|(_, b)| b.life).sum();
    let trample_over = a.trample && a.power > toughness;
    let dangerous = valid.iter().any(|(_, b)| b.lifelink || b.wither);
    let defense: i32 = valid.iter().map(|(_, b)| b.power).sum();
    let avoid = memory.profile.settings().avoid_certain_block;
    let (mut worthless, mut kill_all, mut kill_dangerous) = (true, true, true);
    let mut possible = 0;
    for (blocker, b) in &valid {
        if !(worthless || kill_dangerous || possible < 2) {
            continue;
        }
        possible += 1;
        let trade = combat::exchange(a, &[b]);
        if worthless && trade.killed && b.value <= a.value {
            worthless = false;
        }
        if kill_dangerous && trade.cost == 0 {
            kill_all = false;
            if b.wither || b.lifelink || combat_hints::block_effect(g, *blocker) {
                kill_dangerous = false;
            }
            // Attacking too recklessly: a certain chump attack, or a
            // pointless one that adds nothing to the attack.
            if kill_dangerous
                && (defense >= a.life
                    || avoid
                        && !has_combat_effect
                        && !has_attack_effect
                        && (candidates <= blockers.len() || a.power <= 0))
            {
                kill_dangerous = false;
            }
        }
    }
    // ComputerUtilCard.canBeBlockedProfitably, always asked here because
    // canBeKilled starts false.
    let profitable = combat::profitable_group(
        g,
        foe,
        id,
        a,
        valid.iter().map(|(b, body)| (*b, body)).collect(),
        parity,
        memory,
    );
    let (min, max) = g.object(id).map_or((1, None), |o| {
        (
            ironsmith::rules::combat::minimum_blockers_with_game(o, g),
            ironsmith::rules::combat::maximum_blockers(o, g),
        )
    });
    let with = |n: usize| n >= min.max(1) && max.is_none_or(|m| n <= m);
    let can_be_blocked = possible > 2 || (possible >= 1 && with(1)) || (possible == 2 && with(2));
    if kill_all && worthless && a.cant_block {
        return true;
    }
    // canTrampleOverDefenders compares net combat damage, not doubled.
    if !profitable && !dangerous && trample_over {
        return true;
    }
    (kill_all && worthless) || !can_be_blocked
}

// The exalted attack (declareAttackers 999-1027) and the attack limit
// (1029-1042). Both use aggression 6 in descending power order.
#[allow(clippy::too_many_arguments)]
pub(super) fn exalted_or_limited(
    g: &GameState,
    p: PlayerId,
    army: &[(ObjectId, Body)],
    defenders: &[(ObjectId, Body)],
    forced: &[ObjectId],
    max: Option<usize>,
    parity: bool,
    memory: &mut Memory,
) -> Option<Vec<ObjectId>> {
    let ours = alone(g, p);
    let mut order: Vec<_> = army.iter().map(|(id, _)| *id).collect();
    by_power(g, &mut order);
    let unit = |id: ObjectId| &army.iter().find(|(x, _)| *x == id).unwrap().1;
    let n = army.len();
    if forced.is_empty() && (ours.exalted > 2 || ours.double_strike || ours.lifelink) {
        for &id in &order {
            if exalted_attack(
                g,
                p,
                id,
                unit(id),
                defenders,
                ours.exalted,
                n,
                &[],
                parity,
                memory,
            ) {
                return Some(vec![id]);
            }
        }
    }
    let max = max?;
    let mut out = forced.to_vec();
    for &id in &order {
        if out.len() >= max {
            break;
        }
        if !out.contains(&id)
            && exalted_attack(
                g,
                p,
                id,
                unit(id),
                defenders,
                ours.exalted,
                n,
                &out,
                parity,
                memory,
            )
        {
            out.push(id);
        }
    }
    Some(out)
}

// The assault path stops adding attackers at the limit.
pub(super) fn truncate(g: &GameState, out: &mut Vec<AttackerDeclaration>, max: usize) {
    if out.len() <= max {
        return;
    }
    let mut order: Vec<_> = out.iter().map(|a| a.creature).collect();
    by_power(g, &mut order);
    order.truncate(max);
    out.retain(|a| order.contains(&a.creature));
}

fn band_evasive(g: &GameState, id: ObjectId) -> bool {
    [Key::Flying, Key::Horsemanship, Key::Shadow, Key::Landwalk]
        .into_iter()
        .any(|k| g.object_has_static_ability_id(id, k))
}

// reinforceWithBanding: creatures with banding that are not needed as
// blockers join the band of the best attacker, up to the attack limit.
// A creature with no power only joins an attacker without a band. The
// bands are kept in memory because the declaration has no band field.
pub(super) fn reinforce(
    g: &GameState,
    c: &AttackersContext,
    foe: PlayerId,
    out: &mut Vec<AttackerDeclaration>,
    memory: &mut Memory,
) {
    memory.bands.clear();
    if out.is_empty() {
        return;
    }
    let global = g
        .battlefield
        .iter()
        .copied()
        .filter(|&id| !g.is_phased_out(id))
        .flat_map(|id| statics(g, id))
        .filter_map(|s| s.max_creatures_can_attack_each_combat())
        .min();
    if global.is_some_and(|max| max >= out.len()) {
        return;
    }
    let banders: Vec<_> = c
        .attacker_options
        .iter()
        .map(|o| o.creature)
        .filter(|&id| {
            !out.iter().any(|a| a.creature == id)
                && (g.object_has_static_ability_id(id, Key::Banding)
                    || g.object_has_static_ability_id(id, Key::BandsWithOther))
        })
        .collect();
    if banders.is_empty() {
        return;
    }
    let mut potential: Vec<_> = out.iter().map(|a| (a.creature, true)).collect();
    potential.extend(banders.iter().map(|&id| (id, false)));
    let (_, freed) = forecast::Forecast::new(g, c.player).hold_back_with(&potential, memory);
    let value = |id: ObjectId| body(g, id).value;
    let best = |ids: &[ObjectId]| {
        let mut best: Option<ObjectId> = None;
        for &id in ids {
            if best.is_none_or(|b| value(id) > value(b)) {
                best = Some(id);
            }
        }
        best
    };
    for bander in freed {
        let mut attackers: Vec<_> = out.iter().map(|a| a.creature).collect();
        if g.calculated_power(bander).unwrap_or(0) <= 0 {
            attackers.retain(|id| !memory.bands.iter().any(|band| band.contains(id)));
        }
        let top = best(&attackers);
        let partner = if !band_evasive(g, bander) && top.is_some_and(|t| band_evasive(g, t)) {
            let plain: Vec<_> = attackers
                .into_iter()
                .filter(|&id| !band_evasive(g, id))
                .collect();
            best(&plain)
        } else {
            top
        };
        let Some(partner) = partner else {
            continue;
        };
        let Some(target) = out
            .iter()
            .find(|a| a.creature == partner)
            .map(|a| a.target.clone())
        else {
            continue;
        };
        let defender =
            ironsmith::combat_state::defending_player_for_attack_target(g, &target).unwrap_or(foe);
        let max = global.or_else(|| limit(g, defender));
        if max.is_some_and(|max| max <= out.len()) {
            continue;
        }
        if !c
            .attacker_options
            .iter()
            .any(|o| o.creature == bander && o.valid_targets.contains(&target))
        {
            continue;
        }
        out.push(AttackerDeclaration {
            creature: bander,
            target,
        });
        match memory.bands.iter_mut().find(|band| band.contains(&partner)) {
            Some(band) => band.push(bander),
            None => memory.bands.push(vec![partner, bander]),
        }
    }
}
