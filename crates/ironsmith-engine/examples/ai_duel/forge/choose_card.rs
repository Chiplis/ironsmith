// SPDX-License-Identifier: GPL-3.0-or-later
//! ChooseCardAi: the validity gates of checkAiLogic and the card logics of
//! chooseSingleCard, and ReplaceDamageAi.chooseSingleCard. Forge selects a
//! logic by its AILogic$ parameter; the port recognizes it from the compiled
//! instruction that consumes the chosen card.
use super::*;
use ironsmith::{
    ChooseSpec, Effect, PlayerFilter,
    effect::{ChoiceAggregateMetric, Restriction},
    effects::{
        CantEffect, ChooseObjectsEffect, DestroyEffect, PutCountersEffect, TagMatchingObjectsEffect,
        TapEffect,
    },
    filter::ObjectFilter,
    object::CounterType,
    resolution::ResolutionProgram,
};
use ironsmith_core::{TaggedOpbjectRelation as R, effect_capabilities::EffectKind as K};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Logic {
    /// Keep one creature and destroy the rest.
    Duneblast,
    /// Keep creatures with a total power limit, sacrifice the rest.
    NegativePowerFirst,
    /// The opponent keeps one creature able to block.
    BestBlocker,
    /// Each player chooses a creature the caster doesn't control to destroy.
    OppPreferred,
    /// Tap a number of your own untapped permanents.
    TangleWire,
    /// Each player may grow a creature in exchange for not attacking.
    OrzhovAdvokist,
    /// Each player picks a card in hand; the cheapest creature enters.
    LowestCmcCreature,
    /// Keep one card in hand and discard the rest.
    AtLeast2,
    /// Mark an artifact the source depends on.
    Phylactery,
}

fn walk(e: &Effect, out: &mut Vec<Effect>, depth: u8) {
    if depth > 24 {
        return;
    }
    let e = cards::instruction(e);
    out.push(e.clone());
    e.visit_child_effects(&mut |child| walk(child, out, depth + 1));
}

fn flatten(program: &ResolutionProgram) -> Vec<Effect> {
    let mut out = vec![];
    for e in program.segments.iter().flat_map(|s| &s.default_effects) {
        walk(e, &mut out, 0);
    }
    out
}

fn programs(o: &Object) -> Vec<&ResolutionProgram> {
    let mut out: Vec<&ResolutionProgram> = o.spell_effect.as_deref().into_iter().collect();
    for a in o.abilities.iter() {
        match &a.kind {
            AbilityKind::Triggered(t) => out.push(&t.effects),
            AbilityKind::Activated(act) => out.push(&act.effects),
            AbilityKind::Static(s) => {
                if let Some(ironsmith_core::StaticAbilityPayload::AsEntersEffectProgram {
                    program,
                    ..
                }) = s.compiled_model().map(|m| &m.payload)
                {
                    out.push(program);
                }
            }
        }
    }
    out
}

// Some(true): the filter selects the chosen objects, Some(false): the rest.
fn refers(f: &ObjectFilter, tag: &ironsmith::tag::TagKey) -> Option<bool> {
    f.tagged_constraints
        .iter()
        .find(|t| &t.tag == tag)
        .and_then(|t| match t.relation {
            R::IsTaggedObject => Some(true),
            R::IsNotTaggedObject => Some(false),
            _ => None,
        })
}

// A tagged spec reads the filter of the earlier instruction that tagged its
// objects ("then destroy the rest" tags the unchosen objects first).
fn spec_refers(
    spec: &ChooseSpec,
    tag: &ironsmith::tag::TagKey,
    earlier: &[Effect],
) -> Option<bool> {
    match spec.base() {
        ChooseSpec::All(f) | ChooseSpec::Object(f) => refers(f, tag),
        ChooseSpec::Tagged(t) => earlier
            .iter()
            .rev()
            .filter_map(|e| e.downcast_ref::<TagMatchingObjectsEffect>())
            .find(|m| &m.tag == t)
            .and_then(|m| refers(&m.filter, tag)),
        _ => None,
    }
}

/// The logic for one program and the choice it makes.
fn classify(program: &ResolutionProgram) -> Option<(Logic, ChooseObjectsEffect)> {
    let all = flatten(program);
    let index = all
        .iter()
        .position(|e| e.0.effect_kind() == K::ChooseObjectsEffect)?;
    let choice = all[index].downcast_ref::<ChooseObjectsEffect>()?.clone();
    let rest = &all[index + 1..];
    let tag = &choice.tag;
    let has = |k: K| rest.iter().any(|e| e.0.effect_kind() == k);
    let in_hand = choice.zone == Some(Zone::Hand) || choice.filter.zone == Some(Zone::Hand);
    if in_hand {
        if has(K::ReturnAllToBattlefieldEffect) {
            return Some((Logic::LowestCmcCreature, choice.clone()));
        }
        if has(K::DiscardEffect) {
            return Some((Logic::AtLeast2, choice));
        }
        return None;
    }
    if choice
        .aggregate_constraint
        .as_ref()
        // An upper limit ("total power N or less"), not a sacrifice cost
        // needing a minimum total power (Phyrexian Dreadnought's).
        .is_some_and(|a| a.metric == ChoiceAggregateMetric::Power && a.minimum.is_none())
        && (has(K::SacrificePlayerEffect) || has(K::SacrificeTargetEffect))
    {
        return Some((Logic::NegativePowerFirst, choice));
    }
    for (i, e) in rest.iter().enumerate() {
        if let Some(d) = e.downcast_ref::<DestroyEffect>() {
            match spec_refers(&d.spec, tag, &rest[..i]) {
                Some(false) if choice.chooser == PlayerFilter::You => {
                    return Some((Logic::Duneblast, choice));
                }
                Some(true)
                    if choice.chooser == PlayerFilter::IteratedPlayer
                        && choice.filter.controller == Some(PlayerFilter::NotYou) =>
                {
                    return Some((Logic::OppPreferred, choice));
                }
                _ => (),
            }
        }
        if let Some(c) = e.downcast_ref::<CantEffect>()
            && let Restriction::Block(f) = &c.restriction
            && refers(f, tag) == Some(false)
            && matches!(choice.chooser, PlayerFilter::Target(_))
        {
            return Some((Logic::BestBlocker, choice));
        }
        if let Some(t) = e.downcast_ref::<TapEffect>()
            && spec_refers(&t.target, tag, &rest[..i]) == Some(true)
        {
            return Some((Logic::TangleWire, choice));
        }
        if let Some(put) = e.downcast_ref::<PutCountersEffect>() {
            if put.counter_type == CounterType::Phylactery
                && choice.filter.card_types.contains(&CardType::Artifact)
            {
                return Some((Logic::Phylactery, choice));
            }
            if put.counter_type == CounterType::PlusOnePlusOne
                && choice.chooser == PlayerFilter::IteratedPlayer
                && rest.iter().any(|e| {
                    e.downcast_ref::<CantEffect>().is_some_and(|c| {
                        matches!(
                            c.restriction,
                            Restriction::AttackPlayerOrPlaneswalkersControlledBy { .. }
                        )
                    })
                })
            {
                return Some((Logic::OrzhovAdvokist, choice));
            }
        }
    }
    None
}

pub(super) fn logic(o: &Object) -> Option<Logic> {
    programs(o)
        .into_iter()
        .find_map(|p| classify(p).map(|(l, _)| l))
}

fn creatures(g: &GameState, p: PlayerId) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&id| {
            g.current_controller(id) == Some(p)
                && g.calculated_card_types(id).contains(&CardType::Creature)
        })
        .collect()
}

fn is_creature(g: &GameState, id: ObjectId) -> bool {
    if g.battlefield.contains(&id) {
        g.calculated_card_types(id).contains(&CardType::Creature)
    } else {
        g.object(id).is_some_and(|o| o.is_creature())
    }
}

// ComputerUtilCard.getBestCreatureAI: a single card is returned as is,
// otherwise the first creature of the highest evaluation.
fn best_creature(g: &GameState, ids: &[ObjectId]) -> Option<ObjectId> {
    if let [one] = ids {
        return Some(*one);
    }
    let mut best: Option<(ObjectId, i32)> = None;
    for &id in ids.iter().filter(|&&id| is_creature(g, id)) {
        let v = body(g, id).value;
        if best.is_none_or(|(_, b)| v > b) {
            best = Some((id, v));
        }
    }
    best.map(|(id, _)| id)
}

fn has(g: &GameState, id: ObjectId, k: Key) -> bool {
    g.object_has_static_ability_id(id, k)
}

fn power(g: &GameState, id: ObjectId) -> i32 {
    g.calculated_power(id).unwrap_or_default()
}

fn indestructible(g: &GameState, id: ObjectId) -> bool {
    has(g, id, Key::Indestructible)
}

fn tap_ability(g: &GameState, id: ObjectId) -> bool {
    g.current_abilities(id).is_some_and(|list| {
        list.iter().any(|a| {
            matches!(&a.kind, AbilityKind::Activated(act)
                if act.mana_cost.costs().iter().any(|c| c.requires_tap()))
        })
    })
}

// ComputerUtilCombat.damageIfUnblocked without a combat.
fn unblocked_damage(g: &GameState, attacker: ObjectId, p: PlayerId) -> i32 {
    if !g.can_lose_life(p) || has(g, attacker, Key::Infect) {
        return 0;
    }
    let damage = evaluate::combat_power(g, attacker)
        + combat_predict::Pair::new(g, attacker, None).attacker_power_bonus(false);
    let double = has(g, attacker, Key::DoubleStrike);
    damage.max(0) * (1 + i32::from(double))
}

/// checkAiLogic and checkApiLogic for a spell or ability whose program
/// starts with a recognized choice. None leaves other programs alone.
pub(super) fn willing(
    g: &GameState,
    p: PlayerId,
    program: &ResolutionProgram,
    memory: &mut Memory,
) -> Option<bool> {
    let (logic, _) = classify(program)?;
    Some(match logic {
        Logic::Duneblast => {
            let defender = multiplayer::preferred(g, p, false, memory).unwrap_or(p);
            let mut mine: Vec<_> = creatures(g, p)
                .into_iter()
                .filter(|&id| !indestructible(g, id))
                .collect();
            let theirs: Vec<_> = creatures(g, defender)
                .into_iter()
                .filter(|&id| !indestructible(g, id))
                .collect();
            let damage: i32 = theirs.iter().map(|&a| unblocked_damage(g, a, p)).sum();
            let wrath = mine.is_empty() && damage >= g.players[p.index()].life;
            if let Some(keep) = best_creature(g, &mine) {
                mine.retain(|&id| id != keep);
            }
            let sum = |ids: &[ObjectId]| ids.iter().map(|&id| body(g, id).value).sum::<i32>();
            (wrath || sum(&mine) + 200 < sum(&theirs)) && sweep(g, p, memory)
        }
        // The choices name the targeted player, who is chosen only after
        // checkAiLogic counts them, so the count is always zero.
        Logic::BestBlocker => false,
        // checkAiLogic needs a creature to choose, but DestroyAi then
        // refuses to destroy the chosen cards: none are chosen before the
        // spell resolves.
        Logic::OppPreferred => false,
        Logic::AtLeast2 => opponents(g, p).map(|o| o.hand.len()).sum::<usize>() >= 2,
        _ => true,
    })
}

// DestroyAllAi.doMassRemovalLogic for the follow-up "destroy the rest".
// Nothing is chosen yet, so every creature counts. The comparison of the
// next turn's attack after the first main phase is not ported: it refuses.
fn sweep(g: &GameState, p: PlayerId, memory: &mut Memory) -> bool {
    let threshold = 200 / opponents(g, p).count().max(1) as i32;
    let doomed = |who: PlayerId| -> Vec<ObjectId> {
        creatures(g, who)
            .into_iter()
            .filter(|&id| !indestructible(g, id) && g.counter_count(id, CounterType::Shield) == 0)
            .collect()
    };
    let sum = |ids: &[ObjectId]| ids.iter().map(|&id| body(g, id).value).sum::<i32>();
    let permanents = |ids: &[ObjectId]| {
        ids.iter()
            .filter_map(|&id| g.object(id))
            .map(|o| mana_value(o) + 1)
            .sum::<i32>()
    };
    let Some(opponent) = opponents(g, p).next().map(|o| o.id) else {
        return false;
    };
    let theirs = doomed(opponent);
    let ours = doomed(p);
    if theirs.is_empty() {
        return false;
    }
    if g.turn.step == Some(Step::DeclareBlockers) && g.combat.is_some() {
        if combat_predict::life_in_serious_danger(g, p) {
            return true;
        }
        if combat_predict::life_in_danger(g, p, memory)
            && permanents(&ours) - 6 >= permanents(&theirs)
        {
            return true;
        }
    }
    sum(&ours) + threshold < sum(&theirs)
}

/// The may prompt of OrzhovAdvokist: only the activating player, or one
/// whose preferred defender is someone else, takes the counters.
pub(super) fn confirm(g: &GameState, c: &BooleanContext, memory: &mut Memory) -> Option<bool> {
    let source = g.object(c.source?)?;
    if logic(source)? != Logic::OrzhovAdvokist {
        return None;
    }
    let activator = g.controller_of(source);
    Some(
        c.player == activator
            || (opponents(g, c.player).count() > 1
                && multiplayer::preferred(g, c.player, false, memory) != Some(activator)),
    )
}

/// ChooseCardAi.chooseSingleCard, repeated for each card of the selection
/// as AiController.chooseCardsForEffect does.
pub(super) fn choose(
    g: &GameState,
    c: &SelectObjectsContext,
    memory: &mut Memory,
) -> Option<Vec<ObjectId>> {
    let source = g.object(c.source?)?;
    let logic = logic(source)?;
    let ai = c.player;
    let mut options: Vec<ObjectId> = c
        .candidates
        .iter()
        .filter(|v| v.legal)
        .map(|v| v.id)
        .collect();
    // A selection of every candidate ("the rest") leaves nothing to decide.
    if c.min >= options.len() && options.len() > 1 || options.is_empty() {
        return None;
    }
    let max = c.max.unwrap_or(options.len()).min(options.len());
    let mut chosen = vec![];
    if logic == Logic::NegativePowerFirst {
        chosen = total_power(g, c, ai)?;
    } else {
        while chosen.len() < max {
            let Some(pick) = single(g, ai, source, logic, &options, memory) else {
                break;
            };
            // Forge collects into a CardCollection, which drops a repeat
            // (Duneblast's best creature ignores the remaining options).
            if chosen.contains(&pick) {
                break;
            }
            chosen.push(pick);
            options.retain(|&id| id != pick);
        }
    }
    if chosen.len() < c.min || !c.selection_satisfies_relation_filter(g, &chosen) {
        return None;
    }
    Some(chosen)
}

fn single(
    g: &GameState,
    ai: PlayerId,
    source: &Object,
    logic: Logic,
    options: &[ObjectId],
    memory: &mut Memory,
) -> Option<ObjectId> {
    if options.is_empty() {
        return None;
    }
    match logic {
        Logic::Duneblast => {
            let mine: Vec<_> = creatures(g, ai)
                .into_iter()
                .filter(|&id| !indestructible(g, id))
                .collect();
            best_creature(g, &mine)
        }
        Logic::BestBlocker => {
            let untapped: Vec<_> = options
                .iter()
                .copied()
                .filter(|&id| !g.is_tapped(id))
                .collect();
            best_creature(
                g,
                if untapped.is_empty() {
                    options
                } else {
                    &untapped
                },
            )
        }
        Logic::OppPreferred => {
            let theirs: Vec<_> = options
                .iter()
                .copied()
                .filter(|&id| {
                    g.current_controller(id)
                        .is_some_and(|c| g.are_opponents(ai, c))
                })
                .collect();
            if !theirs.is_empty() {
                return evaluate::best(g, &theirs, memory);
            }
            let mine: Vec<_> = options
                .iter()
                .copied()
                .filter(|&id| g.current_controller(id) == Some(ai))
                .collect();
            tribute::worst(g, &mine)
        }
        Logic::TangleWire => options
            .iter()
            .copied()
            .find(|&id| !is_creature(g, id) && !tap_ability(g, id))
            .or_else(|| tribute::worst(g, options)),
        Logic::OrzhovAdvokist => {
            let activator = g.controller_of(source);
            (ai == activator
                || (opponents(g, ai).count() > 1
                    && multiplayer::preferred(g, ai, false, memory) != Some(activator)))
            .then(|| evaluate::best(g, options, memory))
            .flatten()
        }
        Logic::LowestCmcCreature => {
            let creats: Vec<_> = options
                .iter()
                .copied()
                // CardLists.filterToughness keeps toughness at most 1,
                // despite its parameter name.
                .filter(|&id| {
                    is_creature(g, id)
                        && g.object(id)
                            .is_some_and(|o| o.toughness().unwrap_or(0) <= 1)
                })
                .collect();
            if creats.is_empty() {
                return tribute::worst(g, options);
            }
            // sortByCmcDesc is stable; reversing it keeps the last of the
            // lowest mana value first.
            creats
                .iter()
                .rev()
                .copied()
                .min_by_key(|&id| g.object(id).map_or(0, mana_value))
        }
        Logic::AtLeast2 => evaluate::best(g, options, memory),
        Logic::Phylactery => {
            let artifacts: Vec<_> = g
                .battlefield
                .iter()
                .copied()
                .filter(|&id| {
                    g.current_controller(id) == Some(ai)
                        && g.calculated_card_types(id).contains(&CardType::Artifact)
                })
                .collect();
            let of = |f: &dyn Fn(ObjectId) -> bool| -> Vec<ObjectId> {
                artifacts.iter().copied().filter(|&id| f(id)).collect()
            };
            let sturdy = of(&|id| indestructible(g, id));
            let other = of(&|id| !is_creature(g, id));
            let creatures = of(&|id| is_creature(g, id));
            if !sturdy.is_empty() {
                tribute::worst(g, &sturdy)
            } else if !other.is_empty() {
                tribute::worst(g, &other)
            } else if !creatures.is_empty() {
                evaluate::best(g, &creatures, memory)
            } else {
                None
            }
        }
        Logic::NegativePowerFirst => None,
    }
}

// ChooseCardEffect's WithTotalPower loop with NegativePowerFirst: pick
// while any creature still fits under the limit.
fn total_power(g: &GameState, c: &SelectObjectsContext, ai: PlayerId) -> Option<Vec<ObjectId>> {
    let bounds = c.aggregate_constraint.as_ref()?;
    let limit = i32::try_from(bounds.maximum.constant_integer()?).ok()?;
    let all: Vec<_> = c
        .candidates
        .iter()
        .filter(|v| v.legal && g.current_controller(v.id) == Some(ai))
        .map(|v| v.id)
        .collect();
    let mut negative: Vec<_> = creatures(g, ai)
        .into_iter()
        .filter(|&id| power(g, id) <= -1)
        .collect();
    let sum = |ids: &[ObjectId]| ids.iter().map(|&id| power(g, id)).sum::<i32>();
    let mut chosen: Vec<ObjectId> = vec![];
    let mut total = 0;
    loop {
        let slack = limit - total - sum(&negative);
        let pool: Vec<_> = creatures(g, ai)
            .into_iter()
            .filter(|&id| power(g, id) <= slack && !chosen.contains(&id))
            .collect();
        if pool.is_empty() {
            break;
        }
        let mut lowest: Option<(ObjectId, i32)> = None;
        for &id in &pool {
            let v = power(g, id);
            if lowest.is_none_or(|(_, b)| v < b) {
                lowest = Some((id, v));
            }
        }
        let pick = match lowest {
            Some((id, v)) if v <= 0 => id,
            _ => best_creature(g, &pool)?,
        };
        if !all.contains(&pick) {
            return None;
        }
        total += power(g, pick);
        chosen.push(pick);
        negative.retain(|&id| id != pick);
    }
    Some(chosen)
}

/// ReplaceDamageAi.chooseSingleCard: the damage source a prevention shield
/// applies to first. Infect, then a commander, then lifelink, else the best.
/// Its MustBeBlocked SVar is authored per card and has no compiled form.
#[cfg_attr(not(test), allow(dead_code))]
pub(super) fn prevention_source(
    g: &GameState,
    sources: &[ObjectId],
    memory: &mut Memory,
) -> Option<ObjectId> {
    for &id in sources {
        if has(g, id, Key::Infect) || g.is_commander(id) || has(g, id, Key::Lifelink) {
            return Some(id);
        }
    }
    evaluate::best(g, sources, memory)
}
