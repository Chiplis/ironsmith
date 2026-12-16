// SPDX-License-Identifier: GPL-3.0-or-later
//! VoteAi.canPlay and ComputerUtil.vote. Vote history comes from the current
//! resolution, so replaying a decision never counts a player's vote twice.
use super::*;
use ironsmith::{
    Color,
    effects::{VoteChoice, VoteEffect},
    object::{CounterType, ObjectKind},
    resolution::ResolutionProgram,
};

#[derive(PartialEq, Eq, Clone, Copy)]
enum Strategy {
    Judgment,
    Torture,
    Time,
    Death,
    Carnage,
    Grace,
    Feather,
    Sprout,
    Strength,
    Protection,
    Random,
}

fn vote(program: &ResolutionProgram) -> Option<&VoteEffect> {
    program
        .segments
        .iter()
        .flat_map(|s| &s.default_effects)
        .find_map(|e| cards::instruction(e).downcast_ref::<VoteEffect>())
}

fn source(g: &GameState, id: ObjectId) -> Option<&VoteEffect> {
    let o = g.object(id)?;
    if let Some(v) = g
        .stack
        .last()
        .filter(|s| s.object_id == id)
        .and_then(|s| s.ability_effects.as_ref())
        .and_then(vote)
    {
        return Some(v);
    }
    o.spell_effect.as_deref().and_then(vote).or_else(|| {
        o.abilities.iter().find_map(|a| match &a.kind {
            AbilityKind::Triggered(t) => vote(&t.effects),
            AbilityKind::Activated(t) => vote(&t.effects),
            _ => None,
        })
    })
}

fn strategy(v: &VoteEffect) -> Strategy {
    use Strategy::*;
    match &v.choice {
        VoteChoice::Objects { .. } => Judgment,
        VoteChoice::NamedOptions(options) => {
            // These are the actual named alternatives used to count votes.
            let names: Vec<_> = options
                .iter()
                .map(|x| x.name.to_ascii_lowercase())
                .collect();
            match names
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>()
                .as_slice()
            {
                ["death", "torture"] => Torture,
                ["time", "knowledge"] => Time,
                ["death", "taxes"] => Death,
                ["carnage", "homage"] => Carnage,
                ["grace", "condemnation"] => Grace,
                ["feather", "quill"] => Feather,
                ["sprout", "harvest"] => Sprout,
                ["strength", "numbers"] => Strength,
                ["blue", "black", "red", "green"] => Protection,
                _ => Random,
            }
        }
        _ => Random,
    }
}

pub(super) fn willing(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
) -> Option<bool> {
    let v = vote(program)?;
    Some(match strategy(v) {
        Strategy::Time => true,
        Strategy::Torture => !matches!(g.turn.phase, Phase::Beginning | Phase::FirstMain),
        Strategy::Judgment => {
            use ironsmith::effects::{EffectContext, helpers::resolve_objects_from_spec};
            let VoteChoice::Objects { filter, .. } = &v.choice else {
                return None;
            };
            let mut decisions = ironsmith::decision::SelectFirstDecisionMaker;
            let ctx = EffectContext::new(id, p, &mut decisions);
            let spec = ironsmith::ChooseSpec::All(filter.clone());
            resolve_objects_from_spec(g, &spec, &ctx).is_ok_and(|ids| !ids.is_empty())
        }
        _ => false,
    })
}

pub(super) fn object(g: &GameState, c: &SelectObjectsContext) -> Option<ObjectId> {
    let ballot = c.ballot.as_ref()?;
    if c.max != Some(1) || c.min > 1 || strategy(source(g, c.source?)?) != Strategy::Judgment {
        return None;
    }
    let ids: Vec<_> = c
        .candidates
        .iter()
        .filter(|x| x.legal)
        .map(|x| x.id)
        .collect();
    if let Some(id) = ballot.prior.first().filter(|id| ids.contains(id)) {
        return Some(*id);
    }
    let all_creatures = ids
        .iter()
        .all(|&id| g.calculated_card_types(id).contains(&CardType::Creature));
    if all_creatures {
        return ids
            .into_iter()
            .min_by_key(|&id| std::cmp::Reverse(body(g, id).value));
    }
    // getMostExpensivePermanentAI takes the last tie, counting allied Auras.
    ids.into_iter().max_by_key(|&id| {
        let bonus = g
            .battlefield
            .iter()
            .copied()
            .filter_map(|a| {
                let aura = g.object(a)?;
                (aura.attached_to == Some(ironsmith::object::AttachmentTarget::Object(id))
                    && aura.aura_attach_filter.is_some()
                    && g.current_controller(a) == g.current_controller(id)
                    && !g.is_phased_out(a))
                .then(|| mana_value(aura) + 1)
            })
            .sum::<i32>();
        g.object(id).map_or(0, mana_value) + bonus
    })
}

// Compare the marginal benefit of a counter against the soldier after
// applying the board's continuous effects. Earlier token votes cancel out.
fn numbers(
    g: &GameState,
    p: PlayerId,
    controller: PlayerId,
    id: ObjectId,
    v: &VoteEffect,
    prior: i32,
    m: &mut Memory,
) -> bool {
    fn token(e: &ironsmith::Effect, depth: usize) -> Option<ironsmith::cards::CardDefinition> {
        if depth > 32 {
            return None;
        }
        if let Some(t) = e.downcast_ref::<ironsmith::effects::CreateTokenEffect>() {
            return Some(t.token.clone());
        }
        let mut out = None;
        e.visit_child_effects(&mut |child| {
            if out.is_none() {
                out = token(child, depth + 1)
            }
        });
        out
    }
    let Some(def) = v
        .payloads
        .iter()
        .flat_map(|pay| pay.effects())
        .find_map(|e| token(e, 0))
    else {
        return false;
    };
    tokens::preview(m);
    let mut copy = simulation::observation(g, p);
    let unit = copy.create_token_object_from_definition(&def, controller, Zone::Battlefield);
    let soldier = body(&copy, unit);
    if copy.calculated_toughness(unit).unwrap_or(0) < 1 {
        return false;
    }
    let strength = |n| evaluate::projected_body(g, id, n, n, None).value;
    soldier.value + strength(prior) >= strength(prior + 1)
}

fn protection(g: &GameState, p: PlayerId) -> usize {
    let mut score = [0; 4];
    // Do not look through an opponent's face-down objects or private zones.
    for op in opponents(g, p) {
        for &id in g
            .battlefield
            .iter()
            .filter(|&&x| !g.is_phased_out(x) && g.current_controller(x) == Some(op.id))
            .chain(op.graveyard.iter())
        {
            if g.is_face_down(id) {
                continue;
            }
            if let Some(o) = g.object(id) {
                for (n, color) in
                    score
                        .iter_mut()
                        .zip([Color::Blue, Color::Black, Color::Red, Color::Green])
                {
                    *n += usize::from(o.colors().contains(color));
                }
            }
        }
    }
    (0..4).min_by_key(|&i| std::cmp::Reverse(score[i])).unwrap()
}

pub(super) fn option(g: &GameState, c: &SelectOptionsContext, m: &mut Memory) -> Option<usize> {
    if c.max != 1 || c.options.is_empty() {
        return None;
    }
    let id = c.source?;
    // Player votes use ask_choose_one, which offers the eligible players in
    // order and skips the question entirely when only one can be selected.
    if c.ballot.is_none() {
        if !c
            .options
            .iter()
            .all(|x| x.legal && g.players.iter().any(|p| x.description == p.name.as_str()))
        {
            return None;
        }
        let effect = source(g, id)?;
        if !matches!(effect.choice, VoteChoice::Players { .. }) {
            return None;
        }
        return Some(c.options[m.roll(c.options.len() as u64) as usize].index);
    }
    let ballot = c.ballot.as_ref()?;
    let effect = source(g, id)?;
    let VoteChoice::NamedOptions(options) = &effect.choice else {
        return None;
    };
    if options.len() != c.options.len() || c.max != 1 || c.min > 1 {
        return None;
    }
    let controller = ballot.controller;
    let p = c.player;
    let enemy = g.are_opponents(p, controller);
    let board = || {
        g.battlefield
            .iter()
            .copied()
            .filter(|&x| !g.is_phased_out(x))
    };
    let creatures =
        || board().filter(|&x| g.calculated_card_types(x).contains(&CardType::Creature));
    let own = |x| g.current_controller(x) == Some(p);
    let foe = |x| {
        g.current_controller(x)
            .is_some_and(|q| g.are_opponents(p, q))
    };
    let counters = || {
        g.battlefield.contains(&id)
            && g.can_have_counter_type_placed(id, CounterType::PlusOnePlusOne)
    };
    let prior = |i| ballot.prior.iter().filter(|&&n| n == i).count();
    let recipient = &g.players[controller.index()];
    let index = match strategy(effect) {
        Strategy::Torture => 1,
        Strategy::Time => 0,
        Strategy::Random => {
            let legal: Vec<_> = c.options.iter().filter(|o| o.legal).collect();
            if legal.is_empty() {
                return None;
            }
            return Some(legal[m.roll(legal.len() as u64) as usize].index);
        }
        Strategy::Protection => ballot
            .prior
            .first()
            .copied()
            .unwrap_or_else(|| protection(g, p)),
        Strategy::Grace => {
            let grave = |q: &ironsmith::Player| {
                q.graveyard
                    .iter()
                    .filter(|&&x| g.object(x).is_some_and(|o| o.is_creature()))
                    .count()
            };
            let ours = creatures().filter(|&x| own(x)).count() + grave(&g.players[p.index()]);
            let theirs =
                creatures().filter(|&x| foe(x)).count() + opponents(g, p).map(grave).sum::<usize>();
            usize::from(ours <= theirs)
        }
        Strategy::Carnage => {
            let cost = |x| g.object(x).map_or(0, mana_value) + 1;
            let ours = creatures().filter(|&x| own(x)).map(cost).sum::<i32>();
            let theirs = board()
                .filter(|&x| foe(x) && !g.calculated_card_types(x).contains(&CardType::Land))
                .map(cost)
                .sum::<i32>();
            usize::from(ours + 3 >= theirs)
        }
        Strategy::Death => {
            if !enemy {
                usize::from(!creatures().any(|x| {
                    g.current_controller(x)
                        .is_some_and(|q| g.are_opponents(q, controller))
                }))
            } else {
                let army: Vec<_> = creatures().filter(|&x| own(x)).collect();
                let expendable = army
                    .iter()
                    .filter(|&&x| {
                        m.sacrifice.contains(&x)
                            || g.object(x).is_some_and(|o| o.kind == ObjectKind::Token)
                    })
                    .count();
                usize::from(
                    army.len() > prior(0)
                        && (g.players[p.index()].hand.len() <= prior(1) || expendable < prior(0)),
                )
            }
        }
        Strategy::Feather => {
            if enemy && g.can_lose_game(controller) && prior(1) + 1 >= recipient.library.len() {
                usize::from(!board().any(|x| {
                    g.current_controller(x) == Some(controller)
                        && g.object(x).is_some_and(|o| o.name == "Laboratory Maniac")
                }))
            } else {
                usize::from(enemy == (counters() && recipient.hand.is_empty()))
            }
        }
        Strategy::Sprout => usize::from(enemy != (g.can_gain_life(controller) && !counters())),
        Strategy::Strength => usize::from(
            enemy != (!counters() || numbers(g, p, controller, id, effect, prior(0) as i32, m)),
        ),
        Strategy::Judgment => return None,
    };
    c.options.get(index).filter(|x| x.legal).map(|x| x.index)
}
