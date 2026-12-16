// SPDX-License-Identifier: GPL-3.0-or-later
//! Pairwise choices in FightAi.canFight and FightAi.shouldFight.
use super::evaluate::Body;
use super::*;
use ironsmith::{
    ChooseSpec, Effect, PlayerFilter, Value,
    effects::{DealDamageEffect, ExecuteWithSourceEffect},
};
use std::cmp::Reverse;

// ExecuteWithSource is transparent to ordinary effect classification,
// but its source determines who deals the damage in a one-sided fight.
pub(super) fn instruction<'a>(mut e: &'a Effect, by_power: &mut bool) -> &'a Effect {
    for _ in 0..32 {
        if e.downcast_ref::<ExecuteWithSourceEffect>().is_some() {
            *by_power |= power_damage(e);
        }
        let Some(inner) = e.transparent_child_effect() else {
            break;
        };
        e = inner;
    }
    e
}

fn power_damage(e: &Effect) -> bool {
    let Some(x) = e.downcast_ref::<ExecuteWithSourceEffect>() else {
        return false;
    };
    (matches!(x.source.base(),ChooseSpec::Object(f) if f.controller==Some(PlayerFilter::You))
        || matches!(x.source.base(),ChooseSpec::Tagged(_)))
        && cards::instruction(&x.effect).downcast_ref::<DealDamageEffect>().is_some_and(|d|
            matches!(d.amount.unhinted(),Value::PowerOf(s) if matches!(s.base(),ChooseSpec::Source)))
}

struct Fighter {
    id: ObjectId,
    mv: i32,
    body: Body,
    wither: bool,
}
impl Fighter {
    fn new(g: &GameState, id: ObjectId) -> Option<Self> {
        let o = g.object(id)?;
        let body = body(g, id);
        let wither = body.infect
            || g.current_abilities(id)
                .as_deref()
                .unwrap_or(&o.abilities)
                .iter()
                .any(|a| matches!(&a.kind,AbilityKind::Static(s) if s.id()==Key::Wither));
        Some(Self {
            id,
            mv: mana_value(o),
            body,
            wither,
        })
    }
    fn kills(&self, other: &Self, power: i32) -> bool {
        // Fight uses power once. Combat-only abilities such as first
        // strike and double strike do not change either damage event.
        let damage = self.body.power.saturating_add(power);
        if damage <= 0 {
            return false;
        }
        if other.body.protected || other.body.shield {
            return self.wither && damage >= other.body.life;
        }
        self.body.touch || damage >= other.body.life
    }
}

fn army(g: &GameState, who: PlayerId, allowed: &[Target]) -> Vec<Fighter> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&id| {
            allowed.contains(&Target::Object(id))
                && !g.is_phased_out(id)
                && g.current_controller(id) == Some(who)
                && g.calculated_card_types(id).contains(&CardType::Creature)
        })
        .filter_map(|id| Fighter::new(g, id))
        .collect()
}

pub(super) fn pair(
    g: &GameState,
    p: PlayerId,
    first: &[Target],
    second: &[Target],
    bonus: (i32, i32),
    one_sided: bool,
    memory: &mut Memory,
) -> Option<Vec<Target>> {
    let mut mine = army(g, p, first);
    let swapped = mine.is_empty();
    if swapped {
        mine = army(g, p, second);
    }
    if mine.is_empty() {
        return None;
    }
    let mut theirs: Vec<_> = opponents(g, p)
        .flat_map(|who| army(g, who.id, if swapped { first } else { second }))
        .collect();
    mine.sort_by_key(|f| Reverse(f.body.value));
    theirs.sort_by_key(|f| Reverse(f.body.value));
    for enemy in &theirs {
        for fighter in &mine {
            if fighter.kills(enemy, bonus.0)
                && (one_sided
                    || !enemy.kills(fighter, -bonus.1)
                    || (memory.roll(20) as i32) < enemy.mv - fighter.mv)
            {
                let mut targets = vec![Target::Object(fighter.id), Target::Object(enemy.id)];
                if swapped {
                    targets.reverse();
                }
                return Some(targets);
            }
        }
    }
    None
}

// SpecialCardAi.Arena. An opponent chooses the other participant.
// The first friendly creature that can defeat every possible choice
// of a single opponent without dying is acceptable.
pub(super) fn arena(
    g: &GameState,
    p: PlayerId,
    source: ObjectId,
    legal: &[Target],
    opposing: &ChooseSpec,
) -> Option<(ObjectId, PlayerId)> {
    let next = g
        .turn_store
        .extra_turns
        .last()
        .copied()
        .or_else(|| g.next_player_in_game_after(g.turn.active_player));
    if g.turn.step != Some(Step::End) || next != Some(p) {
        return None;
    }
    let own = army(g, p, legal);
    let ChooseSpec::Object(filter) = opposing.base() else {
        return None;
    };
    for opponent in opponents(g, p) {
        let mut filter = filter.clone();
        if filter.controller == Some(PlayerFilter::IteratedPlayer) {
            filter.controller = Some(PlayerFilter::Specific(opponent.id));
        }
        let spec = ChooseSpec::Target(Box::new(ChooseSpec::Object(filter)));
        let targets = ironsmith::game_loop::compute_legal_targets(g, &spec, p, Some(source));
        let fighters = army(g, opponent.id, &targets);
        if !fighters.is_empty()
            && let Some(unit) = own.iter().find(|unit| {
                fighters
                    .iter()
                    .all(|foe| !foe.kills(unit, 0) && unit.kills(foe, 0))
            })
        {
            return Some((unit.id, opponent.id));
        }
    }
    None
}
