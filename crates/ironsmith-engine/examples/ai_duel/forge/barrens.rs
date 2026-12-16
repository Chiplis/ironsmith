// SPDX-License-Identifier: GPL-3.0-or-later
//! SpecialCardAi.CrawlingBarrens, CountersPutAi and AnimateAi.
use super::*;
use ironsmith::{
    ChooseSpec, Modification, Until,
    ability::ActivatedAbility,
    card::PtValue,
    combat_state::AttackTarget,
    effects::{MayEffect, PutCountersEffect, continuous::ApplyContinuousEffect},
    object::CounterType,
};

pub(super) fn matches(act: &ActivatedAbility) -> bool {
    let [part] = act.effects.segments.as_slice() else {
        return false;
    };
    let [counters, may] = part.default_effects.as_slice() else {
        return false;
    };
    let Some(put) = cards::instruction(counters).downcast_ref::<PutCountersEffect>() else {
        return false;
    };
    if put.counter_type != CounterType::PlusOnePlusOne
        || put.amount.constant_integer() != Some(2)
        || !matches!(put.target.base(), ChooseSpec::Source)
    {
        return false;
    }
    let Some(may) = cards::instruction(may).downcast_ref::<MayEffect>() else {
        return false;
    };
    let [animation] = may.effects.as_slice() else {
        return false;
    };
    cards::instruction(animation).downcast_ref::<ApplyContinuousEffect>().is_some_and(|a|
        a.until==Until::EndOfTurn && matches!(&a.modification,Some(Modification::AddCardTypes(types)) if types.contains(&CardType::Creature))
        && a.additional_modifications.iter().any(|m|matches!(m,Modification::SetPowerToughness{..})))
}

pub(super) fn before_main2(g: &GameState) -> bool {
    matches!(
        g.turn.phase,
        Phase::Beginning | Phase::FirstMain | Phase::Combat
    )
}

pub(super) fn confirm(g: &GameState, id: ObjectId) -> Option<bool> {
    g.current_abilities(id)?
        .iter()
        .any(|a| matches!(&a.kind,AbilityKind::Activated(a) if matches(a)))
        .then(|| before_main2(g))
}

fn useful(g: &GameState, p: PlayerId, id: ObjectId, memory: &mut Memory) -> bool {
    let attack = g.turn.active_player == p && g.turn.phase == Phase::FirstMain;
    let defend = g.combat.as_ref().is_some_and(|c| {
        c.attackers
            .iter()
            .any(|a| a.target == AttackTarget::Player(p))
    });
    if g.is_tapped(id) || !(attack || defend) {
        return false;
    }
    // Simulate only the public change to the land and the two counters.
    let mut trial = simulation::observation(g, p);
    let Some(copy) = trial.object_mut(id) else {
        return false;
    };
    if !copy.card_types.contains(&CardType::Creature) {
        copy.card_types.push(CardType::Creature);
    }
    if !copy.subtypes.contains(&ironsmith::Subtype::Elemental) {
        copy.subtypes.push(ironsmith::Subtype::Elemental);
    }
    copy.base_power = Some(PtValue::Fixed(0));
    copy.base_toughness = Some(PtValue::Fixed(0));
    if g.can_have_counter_type_placed(id, CounterType::PlusOnePlusOne) {
        trial.add_counters(id, CounterType::PlusOnePlusOne, 2);
    }
    if attack {
        if !trial
            .object(id)
            .is_some_and(|o| ironsmith::rules::combat::can_attack(o, &trial))
        {
            return false;
        }
        let Some(foe) = multiplayer::preferred(&trial, p, true, memory) else {
            return false;
        };
        let menu = AttackersContext::new(
            p,
            vec![AttackerOptionContext {
                creature: id,
                creature_name: String::new(),
                must_attack: false,
                valid_targets: vec![AttackTarget::Player(foe)],
            }],
        );
        return !combat::declare(&trial, &menu, foe, None, memory).is_empty();
    }
    let options = trial
        .combat
        .iter()
        .flat_map(|c| &c.attackers)
        .map(|a| {
            let attacker = a.creature;
            let valid_blockers = trial
                .battlefield
                .iter()
                .copied()
                .filter(|&b| {
                    trial.current_controller(b) == Some(p)
                        && !trial.is_tapped(b)
                        && trial.can_block(b)
                        && trial.calculated_card_types(b).contains(&CardType::Creature)
                        && combat::legal_block(&trial, attacker, b)
                })
                .map(|b| (b, String::new()))
                .collect();
            BlockerOptionContext {
                attacker,
                attacker_name: String::new(),
                valid_blockers,
                min_blockers: trial
                    .object(attacker)
                    .map_or(1, |o| {
                        ironsmith::rules::combat::minimum_blockers_with_game(o, &trial)
                    })
                    .max(1),
            }
        })
        .collect();
    combat::blockers(&trial, &BlockersContext::new(p, options), memory)
        .iter()
        .any(|b| b.blocker == id)
}

pub(super) fn activate(g: &GameState, p: PlayerId, id: ObjectId, memory: &mut Memory) -> bool {
    if before_main2(g) {
        if !memory.held.contains(&id) && useful(g, p, id, memory) {
            memory.held.push(id);
        }
        return false;
    }
    g.turn.step == Some(Step::End)
        && g.turn_store
            .extra_turns
            .last()
            .copied()
            .or_else(|| g.next_player_in_game_after(g.turn.active_player))
            == Some(p)
}
