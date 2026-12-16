// SPDX-License-Identifier: GPL-3.0-or-later
//! PermanentAi and PermanentCreatureAi. The engine decides which
//! permissions allow casting, including temporary grants of flash.
use super::*;
use ironsmith::{Supertype, combat_state::AttackTarget};

pub(super) fn entry_trigger(o: &Object) -> bool {
    o.abilities.iter().any(|a| {
        let AbilityKind::Triggered(t) = &a.kind else {
            return false;
        };
        entrance::enters(t)
    })
}

pub(super) fn duplicate(g: &GameState, p: PlayerId, o: &Object) -> bool {
    let world = o.supertypes.contains(&Supertype::World);
    (world || o.is_legendary())
        && g.battlefield.iter().any(|&id| {
            g.current_controller(id) == Some(p)
                && !g.is_phased_out(id)
                && ((o.is_legendary() && g.object(id).is_some_and(|other| other.name == o.name))
                    || (world && g.current_has_supertype(id, Supertype::World)))
        })
}

pub(super) fn incoming_damage(g: &GameState, p: PlayerId) -> (usize, [i32; 2]) {
    let Some(combat) = g.combat.as_ref() else {
        return (0, [0; 2]);
    };
    let mut count = 0;
    let mut amount = [0i32; 2];
    for attack in &combat.attackers {
        if !matches!(attack.target,AttackTarget::Player(who) if who==p) {
            continue;
        }
        count += 1;
        let a = body(g, attack.creature);
        let blockers: Vec<_> = combat
            .blockers
            .get(&attack.creature)
            .into_iter()
            .flatten()
            .filter(|&&b| g.object(b).is_some_and(|o| o.zone == Zone::Battlefield))
            .map(|&b| body(g, b))
            .collect();
        // ComputerUtilCombat.lifeThatWouldRemain checks getBlockers(),
        // even after combat damage removed the last blocker. This is
        // Forge's risk estimate, independent of damage assignment rules.
        let group = blockers.iter().collect::<Vec<_>>();
        amount[usize::from(a.infect)] += combat::exchange(&a, &group).through;
    }
    (count, amount)
}

// LifeGainAi consults ComputerUtilCombat.lifeInDanger even before the
// opponent has declared attackers. A combat with no attackers still
// consumes the profile's threshold rolls.
pub(super) fn danger_before_damage(g: &GameState, p: PlayerId, memory: &mut Memory) -> bool {
    if g.turn.active_player == p
        || !g.can_lose_game(p)
        || !matches!(
            g.turn.step,
            Some(Step::BeginCombat | Step::DeclareAttackers | Step::DeclareBlockers)
        )
        || (g.combat.is_none() && g.turn_store.combat_phases_started_this_turn == 0)
    {
        return false;
    }
    let (_, [damage, poison]) = incoming_damage(g, p);
    let who = &g.players[p.index()];
    let counters = who.poison_counters as i32;
    if g.can_get_poison_counters(p) && poison + counters > counters.max(7) {
        return true;
    }
    let threshold = memory.danger_threshold().min(who.life);
    g.can_lose_life(p) && who.life.saturating_sub(damage) < threshold
}

pub(super) fn incoming(g: &GameState, p: PlayerId) -> (usize, bool) {
    let (count, amount) = incoming_damage(g, p);
    let who = &g.players[p.index()];
    (
        count,
        g.can_lose_game(p)
            && ((g.can_lose_life(p) && amount[0] >= who.life)
                || (g.can_get_poison_counters(p) && amount[1] + who.poison_counters as i32 >= 10)),
    )
}

pub(super) fn creature(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    o: &Object,
    main_one: bool,
    memory: &mut Memory,
) -> bool {
    let own = g.turn.active_player == p;
    let me = &g.players[p.index()];
    let etb = entry_trigger(o);
    // A 0/0 may be useful if it brings a trigger or has a replacement
    // effect changing how it enters. Leave variable characteristics alone.
    if !etb
        && o.abilities
            .iter()
            .all(|a| matches!(&a.kind,AbilityKind::Static(s) if s.id()==Key::Flash))
        && !o.mana_cost.as_ref().is_some_and(|m| m.has_x())
        && g.calculated_toughness(id).is_some_and(|t| t <= 0)
    {
        return false;
    }
    let explicit = o.has_static_ability_id(Key::Flash);
    if !explicit
        && own
        && g.stack.is_empty()
        && matches!(g.turn.phase, Phase::FirstMain | Phase::NextMain)
    {
        return true;
    }
    let end = g.turn.step == Some(Step::End);
    let (attacking, lethal) = incoming(g, p);
    if me.mana_pool.total() > 0
        || lethal
        || (own && end && me.max_hand_size >= 0 && me.hand.len() as i32 > me.max_hand_size)
    {
        return true;
    }
    let past_upkeep = own && g.turn.phase != Phase::Beginning;
    if g.is_commander_object(id) && past_upkeep
        || own && g.turn.phase == Phase::FirstMain && main_one
    {
        return true;
    }
    if let Some(willing) = ambush::willing(g, p, o, memory) {
        return willing;
    }
    let enemy = g.are_opponents(p, g.turn.active_player);
    if enemy && g.turn.step == Some(Step::DeclareAttackers) && attacking > 0 {
        let blockers = g
            .battlefield
            .iter()
            .filter(|&&b| {
                g.current_controller(b) == Some(p)
                    && !g.is_tapped(b)
                    && g.can_block(b)
                    && g.calculated_card_types(b).contains(&CardType::Creature)
            })
            .count();
        if attacking > blockers {
            // All four profiles have a 100 percent chance of adding a
            // valuable blocker, but the test still advances the stream.
            memory.percent_roll();
            return true;
        }
    }
    if etb {
        memory.percent_roll();
        return past_upkeep
            || enemy
            || memory.percent_roll() < memory.profile.settings().flash_early;
    }
    end && g
        .upcoming_turn_player()
        .or_else(|| g.next_player_in_game_after(g.turn.active_player))
        == Some(p)
}

/// ComputerUtil.castPermanentInMain1 is shared by spell selection and
/// AttachAi's prediction. The second result is the immediate combat bonus.
pub(super) fn combat_timing(g: &GameState, p: PlayerId, o: &Object) -> (bool, bool) {
    let haste = o.has_static_ability_id(Key::Haste);
    let combat_buff = o
        .abilities
        .iter()
        .any(|a| matches!(&a.kind,AbilityKind::Static(s) if s.anthem_payload().is_some()));
    let can_attack_now = haste && !o.has_static_ability_id(Key::Defender);
    let enables_attack = combat_buff || o.has_subtype(ironsmith::Subtype::Equipment);
    let combat_synergy = g.battlefield.iter().any(|&x| {
        g.current_controller(x) == Some(p)
            && ((!o.is_creature() && g.object_has_static_ability_id(x, Key::Prowess))
                || (enables_attack
                    && g.calculated_card_types(x).contains(&CardType::Creature)
                    && !g.is_tapped(x)
                    && !g.is_summoning_sick(x)))
    });
    (can_attack_now || combat_synergy, haste || combat_buff)
}
