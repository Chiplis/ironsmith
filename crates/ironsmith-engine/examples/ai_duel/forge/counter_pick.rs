// SPDX-License-Identifier: GPL-3.0-or-later
//! AiController.chooseCounterSpell with ComputerUtil.counterSpellRestriction,
//! getPossibleETBCounters, and the unless-cost check of CounterAi. Forge
//! reads script parameters (Cost$, UnlessCost$, ValidTgts$, TargetType$);
//! the port reads the same facts from the compiled counter instruction.
use super::*;
use ironsmith::{
    Effect,
    effects::{CounterAbilityEffect, CounterEffect, MayEffect, UnlessPaysEffect},
    resolution::ResolutionProgram,
};
use ironsmith_core::{
    effect_capabilities::EffectKind as K,
    filter_model::{ObjectFilter, ObjectFilterFields, StackObjectKind as S},
    target_model::ChooseSpec,
};

// The first counter instruction of a program and the unless payment
// wrapping it, if any: (pays, pure mana amount).
struct Found {
    target: Option<ChooseSpec>,
    ability_only: bool,
    unless: Option<Option<i32>>,
}

fn find(e: &Effect, unless: Option<Option<i32>>, depth: u8) -> Option<Found> {
    if depth > 16 {
        return None;
    }
    let e = cards::instruction(e);
    if let Some(c) = e.downcast_ref::<CounterEffect>() {
        return Some(Found {
            target: Some(c.target.clone()),
            ability_only: false,
            unless,
        });
    }
    if e.downcast_ref::<CounterAbilityEffect>().is_some() {
        return Some(Found {
            target: None,
            ability_only: true,
            unless,
        });
    }
    let unless = e
        .downcast_ref::<UnlessPaysEffect>()
        .map(unless_amount)
        .or(unless);
    let mut found = None;
    e.visit_child_effects(&mut |child| {
        if found.is_none() {
            found = find(child, unless, depth + 1);
        }
    });
    found
}

fn counter(program: &ResolutionProgram) -> Option<Found> {
    program
        .segments
        .iter()
        .flat_map(|s| &s.default_effects)
        .find_map(|e| find(e, None, 0))
}

// ComputerUtilMana.getAvailableManaSources(player, true).size(): untapped
// lands and other mana sources that can be activated now.
fn sources(g: &GameState, p: PlayerId) -> i32 {
    g.battlefield
        .iter()
        .filter(|&&id| {
            g.object(id).is_some_and(|o| {
                g.controller_of(o) == p
                    && !g.is_phased_out(id)
                    && !g.is_tapped(id)
                    && !(o.is_creature() && g.is_summoning_sick(id))
                    && (o.is_land() || o.abilities.iter().any(|a| a.is_mana_ability()))
            })
        })
        .count() as i32
}

// ComputerUtilMana.getAvailableManaEstimate with untapped sources only.
fn estimate(g: &GameState, p: PlayerId) -> i32 {
    let (mut mana, mut paid, mut free) = (0, 0, false);
    for &id in &g.battlefield {
        let Some(o) = g.object(id) else { continue };
        if g.controller_of(o) != p
            || g.is_phased_out(id)
            || (!o.is_land() && !o.abilities.iter().any(|a| a.is_mana_ability()))
        {
            continue;
        }
        let src = production::Production::from(
            o,
            &cards::features(o),
            g.is_tapped(id) || (o.is_creature() && g.is_summoning_sick(id)),
        );
        mana += src.estimate;
        paid += src.paid;
        free |= src.free;
    }
    if !free && paid > 0 {
        mana -= paid;
    }
    mana + g.players[p.index()].mana_pool.total() as i32
}

// A pure mana unless cost ("UnlessCost$ 3"); other unless costs end in '>'
// in Forge scripts and are not scored.
fn unless_amount(u: &UnlessPaysEffect) -> Option<i32> {
    let costs = u.cost.costs();
    if costs.is_empty() || !costs.iter().all(|c| c.is_mana_cost()) {
        return None;
    }
    let mana: Vec<_> = costs.iter().filter_map(|c| c.mana_cost_ref()).collect();
    if mana.iter().any(|m| m.has_x()) {
        return None;
    }
    Some(mana.iter().map(|m| m.mana_value() as i32).sum())
}

/// ComputerUtil.counterSpellRestriction for a counter action.
pub(super) fn restriction(g: &GameState, p: PlayerId, a: &LegalAction) -> i32 {
    match *a {
        LegalAction::CastSpell { spell_id, .. } => g
            .object(spell_id)
            .and_then(|o| o.spell_effect.as_deref())
            .map_or(0, |program| score(g, p, program, None)),
        LegalAction::ActivateAbility {
            source,
            ability_index,
        } => match g.current_ability(source, ability_index).map(|ab| ab.kind) {
            Some(AbilityKind::Activated(act)) => score(g, p, &act.effects, Some(&act)),
            _ => 0,
        },
        _ => 0,
    }
}

fn score(
    g: &GameState,
    p: PlayerId,
    program: &ResolutionProgram,
    act: Option<&ironsmith::ability::ActivatedAbility>,
) -> i32 {
    let Some(found) = counter(program) else {
        return 0;
    };
    let mut restrict = 0;
    // Null Brooch aid: a cost that discards the whole hand.
    if act.is_some_and(|act| {
        act.mana_cost.costs().iter().any(|cost| {
            cost.effect_ref()
                .is_some_and(|e| cards::instruction(e).0.effect_kind() == K::DiscardHandEffect)
        })
    }) {
        restrict -= 20 * g.players[p.index()].hand.len() as i32;
    }
    // Abilities before spells (card advantage).
    if act.is_some() {
        restrict += 40;
    }
    let filter = found.target.as_ref().and_then(|t| match t.base() {
        ChooseSpec::Object(f) | ChooseSpec::All(f) => Some(f),
        _ => None,
    });
    // TargetValidTargeting: a counter of spells or abilities that target X.
    if filter.is_some_and(validates_targeting) {
        restrict += 35;
    }
    // The unless payment is compared with the top spell controller's
    // untapped mana sources.
    if let Some(amount) = found.unless.flatten() {
        let usable = g.stack.last().map_or(0, |top| sources(g, top.controller));
        if amount > usable {
            restrict += 20 - 2 * amount;
        } else {
            restrict -= 10 - 2 * amount;
        }
    }
    // ValidTgts other than plain "Card": any characteristic restriction.
    if filter.is_some_and(narrow) {
        restrict += 10;
    }
    // TargetType entries: Spell, Activated, Triggered.
    let types = if found.ability_only {
        2
    } else {
        filter.map_or(1, kinds)
    };
    restrict - 5 * types
}

// "Spell, activated ability, or triggered ability" compiles to a union.
fn members(f: &ObjectFilter) -> Vec<&ObjectFilter> {
    if f.any_of.is_empty() {
        vec![f]
    } else {
        f.any_of.iter().collect()
    }
}

fn validates_targeting(f: &ObjectFilter) -> bool {
    std::iter::once(f)
        .chain(members(f))
        .any(|m| m.targets_player.is_some() || m.targets_object.is_some())
}

fn narrow(f: &ObjectFilter) -> bool {
    let plain = |m: &ObjectFilter| {
        let mut rest = (**m).clone();
        rest.zone = None;
        rest.stack_kind = None;
        rest.targets_player = None;
        rest.targets_object = None;
        rest.any_of = Vec::new();
        rest == ObjectFilterFields::default()
    };
    !plain(f) || members(f).into_iter().any(|m| !plain(m))
}

fn kinds(f: &ObjectFilter) -> i32 {
    members(f)
        .into_iter()
        .map(|m| match m.stack_kind {
            Some(S::SpellOrAbility) => 3,
            Some(S::Ability) => 2,
            _ => 1,
        })
        .sum()
}

/// CounterAi.checkApiLogic: a counter whose unless cost the top spell's
/// controller can pay is refused unless the ability is a reusable
/// resource (SpellAbilityAi.playReusable, end of the opponent's turn).
pub(super) fn affordable_unless(
    g: &GameState,
    p: PlayerId,
    program: &ResolutionProgram,
    spell: bool,
) -> bool {
    let Some(top) = g.stack.last() else {
        return false;
    };
    // A counter whose self-replacement upgrades it ("counter that spell
    // instead") is a Branch at the root, not a Counter: BranchAi's
    // doBranchCounterspellLogic owns its unless check (small.rs).
    if program
        .segments
        .iter()
        .any(|s| !s.self_replacements.is_empty())
    {
        return false;
    }
    let Some(amount) = counter(program).and_then(|f| f.unless).flatten() else {
        return false;
    };
    if amount == 0 {
        return true;
    }
    // Two-player approximation of phase.getNextTurn().equals(ai).
    let reusable = !spell && g.turn.step == Some(Step::End) && g.turn.active_player != p;
    amount <= estimate(g, top.controller) && !reusable
}

/// getPossibleETBCounters: a permanent spell whose entry trigger counters a
/// target spell or ability. Forge's checkETBEffectsPreparedCard compares
/// only the root API of the trigger's execute (exSA.getApi() == Counter),
/// whatever it counters and whether or not it carries an UnlessCost$ or an
/// OptionalDecider$; a counter nested under another root (draw, then
/// counter) is not an ETB counter.
pub(super) fn etb_counter(o: &Object) -> bool {
    o.is_permanent()
        && o.abilities.iter().any(|a| {
            let AbilityKind::Triggered(t) = &a.kind else {
                return false;
            };
            entrance::enters(t)
                && t.effects
                    .segments
                    .first()
                    .and_then(|s| s.default_effects.first())
                    .is_some_and(root_counter)
        })
}

// The Counter API at the root: the instruction itself, or the single
// consequence of an unless payment (Forge's UnlessCost$ parameter) or of an
// optional offer (Forge's OptionalDecider$ trigger parameter).
fn root_counter(e: &Effect) -> bool {
    let is_counter = |e: &Effect| {
        e.downcast_ref::<CounterAbilityEffect>().is_some() || {
            let e = cards::instruction(e);
            e.downcast_ref::<CounterEffect>().is_some()
                || e.downcast_ref::<CounterAbilityEffect>().is_some()
        }
    };
    if is_counter(e) {
        return true;
    }
    let e = cards::instruction(e);
    let children = if let Some(u) = e.downcast_ref::<UnlessPaysEffect>() {
        &u.effects
    } else if let Some(m) = e.downcast_ref::<MayEffect>() {
        &m.effects
    } else {
        return false;
    };
    children.first().is_some_and(is_counter)
}

/// ComputerUtilCost.checkDiscardCost for a "Discard your hand" cost: every
/// card in hand needs a discard preference (Null Brooch with one card).
pub(super) fn discard_hand_ok(
    g: &GameState,
    p: PlayerId,
    act: &ironsmith::ability::ActivatedAbility,
) -> bool {
    let discards_hand = act.mana_cost.costs().iter().any(|cost| {
        cost.effect_ref()
            .is_some_and(|e| cards::instruction(e).0.effect_kind() == K::DiscardHandEffect)
    });
    let n = g.players[p.index()].hand.len() as u32;
    !discards_hand || costs::discard_ok(g, p, &[costs::Part::Discard(n, None)])
}
