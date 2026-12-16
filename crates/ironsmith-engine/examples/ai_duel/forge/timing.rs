// SPDX-License-Identifier: GPL-3.0-or-later
//! Forge's spell-specific play gates. A legal, payable action may still
//! be worth saving. These checks run before comparing willing actions.
use super::*;
use ironsmith::{object::ObjectKind, rules::combat::can_block};

pub(super) struct Timing<'a> {
    pub g: &'a GameState,
    pub p: PlayerId,
    pub id: ObjectId,
    pub instant: bool,
}

impl Timing<'_> {
    fn creatures(&self, ours: bool) -> impl Iterator<Item = ObjectId> + '_ {
        self.g.battlefield.iter().copied().filter(move |&id| {
            self.g.object(id).is_some_and(|o| {
                if ours {
                    self.g.controller_of(o) == self.p
                } else {
                    self.g.are_opponents(self.p, self.g.controller_of(o))
                }
            }) && self
                .g
                .calculated_card_types(id)
                .contains(&CardType::Creature)
        })
    }

    fn ready(&self, id: ObjectId) -> bool {
        let g = self.g;
        !g.is_tapped(id)
            && g.can_attack(id)
            && g.object(id).is_some_and(|o| {
                !o.has_static_ability_id(Key::Defender)
                    && !o.has_static_ability_id(Key::CantAttack)
                    && (!g.is_summoning_sick(id) || o.has_static_ability_id(Key::Haste))
            })
    }

    fn blocks(&self, attacker: ObjectId, blocker: ObjectId) -> bool {
        let g = self.g;
        !g.is_tapped(blocker)
            && g.can_block(blocker)
            && g.object(attacker)
                .zip(g.object(blocker))
                .is_some_and(|(a, b)| can_block(a, b, g))
    }

    // ComputerUtilCard.useRemovalNow asks the full attack controller to
    // make two declarations. Removing a possible blocker only changes the
    // opposing force considered for this attack, not the actual battlefield.
    fn clears_attack(&self, id: ObjectId, memory: &mut Memory) -> bool {
        let Some(foe) = multiplayer::preferred(self.g, self.p, true, memory) else {
            return false;
        };
        let ctx = AttackersContext::new(
            self.p,
            self.creatures(true)
                .filter(|&a| self.ready(a))
                .map(|creature| AttackerOptionContext {
                    creature,
                    creature_name: String::new(),
                    must_attack: false,
                    valid_targets: vec![ironsmith::combat_state::AttackTarget::Player(foe)],
                })
                .collect(),
        );
        let without = combat::declare(self.g, &ctx, foe, Some(id), memory);
        if without.is_empty() {
            return false;
        }
        let normal = combat::declare(self.g, &ctx, foe, None, memory);
        without.len() > normal.len()
    }

    // ComputerUtilCard.doesSpecifiedCreatureAttackAI evaluates the base
    // attacker and the hypothetical pumped one separately. The attacker
    // and defender make independent trade decisions in both simulations.
    fn attacks(&self, memory: &mut Memory, id: ObjectId, a: &evaluate::Body) -> bool {
        let g = self.g;
        let foe = weakest(g, self.p);
        let blockers: Vec<_> = self
            .creatures(false)
            .filter(|&b| g.current_controller(b) == Some(foe.id) && self.blocks(id, b))
            .map(|b| (b, body(g, b)))
            .collect();

        // AiAttackController.doAssault checks lethal trample damage
        // against every available blocker before rolling for aggression.
        // Use the virtual creature here, including a granted double strike.
        if a.trample
            && !a.infect
            && g.can_lose_game(foe.id)
            && a.damage()
                - blockers
                    .iter()
                    .map(|(_, b)| if a.touch { 1 } else { b.life })
                    .sum::<i32>()
                >= foe.life
        {
            return true;
        }
        let (aggressive, evasive_only) = combat::single_attack(g, self.p, foe.id, id, a, memory);

        // getPumpedCreature copies a card without assigning a new id.
        // The original is unavailable on the counterattack too.
        let exclude = [id];
        if forecast::Forecast::new(g, self.p)
            .lethal(memory, if a.vigilance { &[] } else { &exclude })
        {
            return false;
        }
        if blockers.len() < if a.menace { 2 } else { 1 } {
            return a.damage() > 0;
        }
        let mut dies_alone = false;
        let mut kills_each = true;
        let mut saved = 0;
        let mut toughness = 0;
        let mut dangerous = false;
        for (_, b) in &blockers {
            let combat = combat::exchange(a, &[b]);
            dies_alone |= combat.killed;
            kills_each &= combat.cost > 0;
            saved = saved.max(combat.saved);
            toughness += b.life;
            dangerous |= b.lifelink || b.infect;
        }
        // shouldAttack asks AiBlockController whether the defender would
        // actually spend a group of creatures to kill this attacker.
        let parity = self.creatures(false).count() >= self.creatures(true).count();
        let profitable = combat::profitable_group(
            g,
            foe.id,
            id,
            a,
            blockers.iter().map(|(id, b)| (*id, b)).collect(),
            parity,
            memory,
        );
        if a.damage() - saved >= foe.life {
            return true;
        }
        // canTrampleOverDefenders compares combat power to the sum of
        // toughness even for deathtouch and double strike.
        if a.trample && !profitable && !dangerous && a.power > toughness {
            return true;
        }
        if evasive_only && blockers.len() > 1 {
            return false;
        }
        a.damage() > 0
            && (kills_each && (aggressive || !dies_alone && !profitable)
                || a.lifelink && !dies_alone && !profitable)
    }

    fn predicted_attack(&self, m: &mut Memory, id: ObjectId, base: &evaluate::Body) -> bool {
        if m.predicted_attack.is_empty() {
            let ready: Vec<_> = self.creatures(true).filter(|&a| self.ready(a)).collect();
            if ready.len() > 1 {
                let Some(foe) = multiplayer::preferred(self.g, self.p, true, m) else {
                    return false;
                };
                let ctx = AttackersContext::new(
                    self.p,
                    ready
                        .iter()
                        .map(|&creature| AttackerOptionContext {
                            creature,
                            creature_name: String::new(),
                            must_attack: false,
                            valid_targets: vec![ironsmith::combat_state::AttackTarget::Player(foe)],
                        })
                        .collect(),
                );
                let attacking = combat::declare(self.g, &ctx, foe, None, m);
                m.predicted_attack.extend(
                    ready
                        .into_iter()
                        .map(|card| (card, attacking.iter().any(|d| d.creature == card))),
                );
            } else {
                let attacks = self.attacks(m, id, base);
                m.predicted_attack.push((id, attacks));
            }
        }
        m.predicted_attack
            .iter()
            .any(|&(card, attacks)| card == id && attacks)
    }

    pub(super) fn pump(&self, memory: &mut Memory, id: ObjectId, plan: &Plan) -> bool {
        let g = self.g;
        let enemy = weakest(g, self.p);
        let base = body(g, id);
        let (power, toughness) = plan.boost.unwrap_or_default();
        let power = if plan.doubles_power {
            base.power
        } else {
            power
        };
        let grant = plan.grant;
        let haste = grant == Some(Key::Haste) && g.is_summoning_sick(id) && !g.is_tapped(id);
        if (!self.ready(id) && !haste) || base.life + toughness <= 0 {
            return false;
        }
        let pumped = evaluate::projected_body(g, id, power, toughness, grant);
        // AiController shares the existing attack prediction within one
        // priority decision. Each virtual pumped copy is scored afresh.
        let already_attacks = !haste && self.predicted_attack(memory, id, &base);
        if already_attacks && power > 0 && !self.instant {
            return true;
        }
        // StaticAbilityCantAttackBlock adds the virtual attacker to a
        // set already containing the battlefield card with the same ID.
        // A projected Flying grant changes its evaluation but the
        // blocker restrictions still come from the live permanent.
        let enables = !already_attacks && self.attacks(memory, id, &pumped);
        let damage = pumped.damage() as f32 / enemy.life.max(1) as f32;
        let mut chance = if enables { damage } else { 0.0 };
        if enables && !self.creatures(false).any(|b| self.blocks(id, b)) {
            chance += damage;
        }
        let sources = if enables
            && self.instant
            && power > 0
            && base.power > 0
            && memory.profile.settings().hold_trick > 0
            && matches!(
                grant,
                None | Some(Key::Trample | Key::FirstStrike | Key::DoubleStrike)
            ) {
            trick::sources(g, self.p, self.id, memory)
        } else {
            None
        };
        if plan.berserk && memory.profile == Profile::Cautious {
            return false;
        }
        let hold = memory.percent_roll() < memory.profile.settings().hold_trick;
        if hold
            && let Some(sources) = sources
            && trick::hold(memory, id, sources)
        {
            return false;
        }
        memory.fraction() < chance
    }

    // GoadAi considers every targetable creature. In a duel it first
    // asks whether the AI would actually destroy it by blocking. The
    // choice can include our own creature on an unrestricted spell.
    pub(super) fn goad(&self, memory: &mut Memory, targets: &[Target]) -> Option<bool> {
        let g = self.g;
        let player = &g.players[self.p.index()];
        let mut best = None;
        for &t in targets {
            let Target::Object(id) = t else { continue };
            let Some(o) = g.object(id) else { continue };
            let a = body(g, id);
            if a.power <= 0 || o.has_static_ability_id(Key::Defender) || !g.can_attack(id) {
                continue;
            }
            let ours = g.controller_of(o) == self.p;
            let profitable = if g.players.len() > 2 {
                !ours
            } else {
                self.creatures(true).any(|b| {
                    if b != id && !self.blocks(id, b) || g.is_tapped(b) {
                        return false;
                    }
                    let defender = body(g, b);
                    let result = combat::exchange(&a, &[&defender]);
                    let margin = combat::trade_margin(player, memory.profile_for(player.id));
                    if result.killed
                        && (result.cost == 0 || defender.value.saturating_add(margin) < a.value)
                    {
                        return true;
                    }
                    let trade = defender.value <= a.value + 1 && defender.power <= a.power;
                    let consider = trade && memory.considers_trade(player, &a, &defender);
                    result.killed
                        && (consider || trade && memory.considers_trade(player, &a, &defender))
                })
            };
            if profitable && best.is_none_or(|(value, _)| a.value > value) {
                best = Some((a.value, ours));
            }
        }
        best.map(|(_, ours)| ours)
    }

    pub(super) fn can_attack(&self) -> bool {
        self.creatures(true).any(|id| self.ready(id))
    }

    pub(super) fn unblocked(&self, id: ObjectId) -> bool {
        !self.creatures(true).any(|i| self.blocks(id, i))
    }

    // ComputerUtilCard.useRemovalNow. Value efficient trades, threats, and
    // responses to an opposing spell targeting the same permanent.
    fn removal(
        &self,
        memory: &mut Memory,
        id: ObjectId,
        damage: i32,
        hits_player: bool,
        bounce: bool,
    ) -> bool {
        let g = self.g;
        let (Some(source), Some(target)) = (g.object(self.id), g.object(id)) else {
            return false;
        };
        if source.zone == Zone::Battlefield
            || g.controller_of(target) == self.p
            || g.stack.last().is_some_and(|s| {
                g.are_opponents(self.p, s.controller)
                    && s.ability_id.is_none()
                    && s.targets.contains(&Target::Object(id))
            })
        {
            return true;
        }
        let own = g.turn.active_player == self.p;
        let creature = g.calculated_card_types(id).contains(&CardType::Creature);
        if own && g.turn.phase == Phase::FirstMain && creature && self.clears_attack(id, memory) {
            return true;
        }
        let mut equipped = false;
        for &i in &g.battlefield {
            if let Some(attachment) = g.object(i)
                && attachment.attached_to == Some(ironsmith::object::AttachmentTarget::Object(id))
            {
                if attachment.aura_attach_filter.is_some() && attachment.owner != self.p {
                    return true;
                }
                equipped |= attachment.card_types.contains(&CardType::Artifact);
            }
        }
        let early = matches!(
            g.turn.phase,
            Phase::Beginning | Phase::FirstMain | Phase::Combat
        ) && g.turn.step != Some(Step::EndCombat);
        let cost = mana_value(source).max(1) as f32;
        let target_cost = mana_value(target) as f32;
        let mut tempo = 0.1 * target_cost / cost;
        if damage > 0 {
            let ratio = g.calculated_toughness(id).unwrap_or_default() as f32 / damage as f32;
            let burn = ratio * ratio * if hits_player { 0.5 } else { 1.0 };
            if burn >= 0.8 && early {
                return true;
            }
            tempo = tempo.max(burn);
        }
        if equipped {
            tempo *= 2.0;
        }
        if !self.instant {
            tempo *= 2.0;
        }
        if target.has_static_ability_id(Key::Indestructible) {
            tempo *= 2.0;
        }
        if bounce && target.kind != ObjectKind::Token {
            tempo *= 0.5
        }
        let lands = || {
            g.battlefield
                .iter()
                .filter(|&&i| {
                    g.object(i)
                        .is_some_and(|o| g.controller_of(o) != self.p && o.is_land())
                })
                .count() as f32
        };
        if target.is_land() {
            tempo += 0.5 / lands().max(1.0);
        }
        if !own && g.turn.step == Some(Step::End) {
            tempo *= 2.0;
        }
        if tempo >= 0.8 && early {
            return true;
        }
        let mut threat = 0.0;
        if creature {
            let b = body(g, id);
            threat += (b.value as f32 / 100.0 - 1.0) / cost;
            let life = g.players[self.p.index()].life;
            if life > 0 && g.can_attack(id) && !target.has_static_ability_id(Key::Defender) {
                threat += b.damage() as f32 / life as f32;
            }
            // ComputerUtilCard discounts threats after blockers. The
            // separate tempo checks can still fire until combat ends.
            if own && (!early || g.turn.step == Some(Step::CombatDamage))
                || !own
                    && !matches!(
                        g.turn.step,
                        Some(Step::BeginCombat | Step::DeclareAttackers | Step::DeclareBlockers)
                    )
            {
                threat *= 0.1;
            }
        } else if target.card_types.contains(&CardType::Planeswalker)
            || target.aura_attach_filter.is_none()
                && target.abilities.iter().any(|a| {
                    matches!(
                        a.kind,
                        AbilityKind::Activated(_) | AbilityKind::Triggered(_)
                    )
                })
        {
            threat = 1.0;
        }
        if target.abilities.iter().any(|a| a.is_mana_ability()) {
            threat += 0.5 * target_cost / lands().max(1.0);
        }
        let now = threat.max(tempo);
        now >= 0.2 && memory.fraction() < now
    }

    // DamageDealAi checks whether it can chain two spells before deciding
    // between a creature and the opponent. Its danger test projects blocks.
    pub(super) fn in_danger(&self, memory: &mut Memory) -> bool {
        let g = self.g;
        let mut incoming = 0;
        let mut trades = vec![];
        for attacker in self.creatures(false) {
            if !self.ready(attacker) {
                continue;
            }
            let a = body(g, attacker);
            let mut through = a.damage();
            for id in self.creatures(true).filter(|&i| self.blocks(attacker, i)) {
                let b = body(g, id);
                let trade = combat::exchange(&a, &[&b]);
                if trade.cost == 0 {
                    through = trade.through;
                    break;
                }
                if (!a.first && !a.double || b.first || b.double)
                    && b.value <= a.value + 1
                    && b.power <= a.power
                {
                    let _walker = memory.percent_roll();
                    let chance =
                        combat::trade_chance(&g.players[self.p.index()], memory.profile, &a, &b);
                    let accepts = memory.percent_roll() < chance;
                    if !trade.killed {
                        continue;
                    }
                    if accepts {
                        through = trade.through;
                        break;
                    }
                    trades.push((a.damage() - trade.through, chance));
                }
            }
            incoming += through;
        }
        let life = g.players[self.p.index()].life;
        let threshold = memory.danger_threshold();
        for (saved, chance) in trades {
            let _walker = memory.percent_roll();
            if memory.percent_roll() < chance {
                incoming -= saved;
            }
        }
        life.saturating_sub(incoming) < threshold.min(life)
    }

    // A tap as the only cost makes this ability reusable. DamageDealAi
    // can spend it to kill a creature without holding it as a removal
    // spell. TapAi instead asks which creatures could fight this turn.
    pub(super) fn reusable(
        &self,
        act: &ironsmith::ability::ActivatedAbility,
        plan: &mut Plan,
        memory: &mut Memory,
    ) -> Option<i32> {
        let (g, p, id) = (self.g, self.p, self.id);
        if !matches!(plan.kind, Some(K::TapEffect | K::DealDamageEffect))
            || plan.mass
            || plan.tap_or_untap
            || plan.x_damage
            || !matches!(plan.primary, Role::Tap | Role::Burn(1..))
        {
            return None;
        }
        let costs = act.mana_cost.costs();
        if costs.len() != 1 || !costs[0].requires_tap() {
            return None;
        }
        let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
            g,
            &act.effects,
            p,
            Some(id),
            None,
        );
        let [req] = reqs.as_slice() else { return None };
        if req.min_targets != 1 || req.max_targets != Some(1) || req.chooser.is_some() {
            return None;
        }
        let legal = &req.legal_targets;
        let next = g
            .upcoming_turn_player()
            .or_else(|| g.next_player_in_game_after(g.turn.active_player));
        let free = g.turn.step == Some(Step::End) && next == Some(p);
        let target = match plan.primary {
            Role::Tap => {
                if !legal.iter().all(|t| {
                    matches!(t, Target::Object(x)
                    if g.current_has_card_type(*x, CardType::Creature))
                }) {
                    return None;
                }
                let own = g.turn.active_player == p;
                let early = matches!(g.turn.phase, Phase::Beginning | Phase::FirstMain)
                    || g.turn.step == Some(Step::BeginCombat);
                let attack = own
                    && memory.profile.settings().aggro
                    && (early || g.turn.step == Some(Step::DeclareAttackers));
                let defend = g.are_opponents(p, g.turn.active_player) && early;
                if !(attack || defend || !own && free) {
                    return Some(0);
                }
                let mut units: Vec<_> = self
                    .creatures(false)
                    .filter(|&x| !g.is_tapped(x) && legal.contains(&Target::Object(x)))
                    .filter(|&x| {
                        !g.stack.iter().any(|s| {
                            s.targets.contains(&Target::Object(x))
                                && threat::on_stack(g, s)
                                    .is_some_and(|plan| plan.primary == Role::Tap)
                        })
                    })
                    .collect();
                if units.is_empty() {
                    return Some(0);
                }
                let opp = multiplayer::preferred(g, p, false, memory)?;
                if attack {
                    units.retain(|&x| {
                        self.creatures(true)
                            .any(|a| a != id && self.ready(a) && self.blocks(a, x))
                    });
                }
                let tap_attacker = defend && opp == g.turn.active_player;
                if tap_attacker {
                    units.retain(|&x| self.ready(x));
                }
                if attack || tap_attacker {
                    evaluate::best(g, &units, memory)
                } else {
                    // ComputerUtilCard.getMostExpensivePermanentAI keeps
                    // the last candidate of equal mana value.
                    units
                        .into_iter()
                        .max_by_key(|&x| g.object(x).map_or(0, mana_value))
                }
                .map(Target::Object)
            }
            Role::Burn(damage) => {
                let enemy = opponents(g, p)
                    .filter(|q| legal.contains(&Target::Player(q.id)))
                    .min_by_key(|q| q.life)?;
                let mut reserve = 0;
                let amount = damage.saturating_add(self.chain_damage(memory, legal, &mut reserve));
                let face = g.can_lose_life(enemy.id);
                let aim = if face && enemy.life.saturating_sub(amount) < 5 {
                    Some(Target::Player(enemy.id))
                } else {
                    self.creatures(false)
                        .filter(|&x| legal.contains(&Target::Object(x)))
                        .filter_map(|x| {
                            let unit = body(g, x);
                            (unit.life > 0
                                && unit.life <= amount
                                && !unit.protected
                                && !unit.shield)
                                .then_some((std::cmp::Reverse(unit.value), x))
                        })
                        .min_by_key(|&(v, _)| v)
                        .map(|(_, x)| Target::Object(x))
                        .or_else(|| (free && face).then_some(Target::Player(enemy.id)))
                };
                if aim.is_some() {
                    for _ in 0..reserve {
                        memory.percent_roll();
                    }
                }
                aim
            }
            _ => return None,
        };
        plan.announcement.targets = target.map(|t| vec![t]);
        Some(if target.is_some() { 750 } else { 0 })
    }

    pub(super) fn chain_damage(
        &self,
        memory: &mut Memory,
        targets: &[Target],
        reserve: &mut usize,
    ) -> i32 {
        let g = self.g;
        let in_combat = |memory: &mut Memory| {
            // lifeInDanger returns before drawing a threshold if there
            // is no combat. IronSmith opens the combat phase before it
            // stores the attackers, while phase-only probes open neither.
            if g.turn.active_player == self.p
                || g.turn.phase != Phase::Combat
                || g.combat.is_none() && g.turn_store.combat_phases_started_this_turn == 0
                || !g.can_lose_game(self.p)
            {
                return false;
            }
            let who = &g.players[self.p.index()];
            let (_, [damage, poison]) = permanent::incoming_damage(g, self.p);
            poison > 0
                && poison + who.poison_counters as i32 > 7
                && g.can_get_poison_counters(self.p)
                || who.life.saturating_sub(damage) < memory.danger_threshold().min(who.life)
        };
        let danger = memory.profile.settings().chain > 0
            && (in_combat(memory) || forecast::Forecast::new(g, self.p).lethal(memory, &[]));
        if memory.percent_roll()
            >= if danger {
                100
            } else {
                memory.profile.settings().chain
            }
        {
            return 0;
        }
        let Some(host) = g.object(self.id) else {
            return 0;
        };
        let free;
        let cost = if host.zone == Zone::Battlefield {
            // A tap activation does not repay the host's casting cost.
            free = ironsmith::ManaCost::from_symbols(Vec::new());
            &free
        } else if let Some(cost) = host.mana_cost.as_deref() {
            cost
        } else {
            return 0;
        };
        // DamageDealAi takes the first compatible partner in hand order.
        // Prove both costs together so a dual land cannot pay for both spells.
        for &other in &g.players[self.p.index()].hand {
            let Some(o) = g.object(other) else { continue };
            if other == self.id
                || !o.additional_cost.costs().is_empty()
                || !(o.card_types.contains(&CardType::Instant)
                    || g.turn.active_player == self.p
                        && g.stack.is_empty()
                        && matches!(g.turn.phase, Phase::FirstMain | Phase::NextMain))
            {
                continue;
            }
            let (Some(program), Some(second)) = (o.spell_effect.as_deref(), o.mana_cost.as_deref())
            else {
                continue;
            };
            let partner = Plan::from_program(program);
            let Role::Burn(extra) = partner.primary else {
                continue;
            };
            if extra <= 0 || partner.mass || second.has_x() {
                continue;
            }
            let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                g,
                program,
                self.p,
                Some(other),
                None,
            );
            if reqs.len() != 1 || !targets.iter().all(|t| reqs[0].legal_targets.contains(t)) {
                continue;
            }
            if let Some(sources) =
                ordering::payment(g, self.p, self.id, &cost.combined_with(second), memory)
            {
                // Reserve both payment plans if targeting succeeds.
                *reserve = sources;
                return extra;
            }
        }
        0
    }

    // AnimateAllAi infers no benefit from a generic mass animation.
    // Two policies opt in, identified by the compiled modifications.
    pub(super) fn animate_all(
        &self,
        first: &Effect,
        program: &ResolutionProgram,
        memory: &mut Memory,
    ) -> Option<i32> {
        use ironsmith::{
            Modification as M, PlayerFilter, Subtype,
            continuous::EffectTarget,
            effects::{SequenceEffect, continuous::ApplyContinuousEffect},
        };
        fn grants(e: &Effect, key: Key, depth: u8) -> bool {
            if depth >= 32 {
                return false;
            }
            let e = cards::instruction(e);
            if let Some(sequence) = e.downcast_ref::<SequenceEffect>() {
                return sequence.effects.iter().any(|x| grants(x, key, depth + 1));
            }
            e.downcast_ref::<ApplyContinuousEffect>().is_some_and(
                |effect| matches!(&effect.modification,Some(M::AddAbility(a)) if a.id()==key),
            )
        }
        let effect = first.downcast_ref::<ApplyContinuousEffect>()?;
        let EffectTarget::Filter(filter) = &effect.target else {
            return None;
        };
        if effect.until != ironsmith::Until::EndOfTurn
            || effect
                .target_spec
                .as_ref()
                .is_some_and(ChooseSpec::is_target)
            || program
                .segments
                .iter()
                .flat_map(|s| &s.default_effects)
                .any(|e| {
                    e.target_selection_profile()
                        .is_some_and(|t| t.spec.is_target())
                })
        {
            return None;
        }
        let ours = filter.controller == Some(PlayerFilter::You);
        let grant = |key| {
            program
                .segments
                .iter()
                .flat_map(|s| &s.default_effects)
                .any(|e| grants(e, key, 0))
        };
        let base = |m: &M, size: i64| {
            matches!(m,M::SetPowerToughness{power,toughness,..}
            if power.constant_integer()==Some(size) && toughness.constant_integer()==Some(size))
        };
        match effect.modification.as_ref()? {
            m @ M::SetPowerToughness { .. }
                if ours
                    && filter.card_types.as_slice() == [CardType::Creature]
                    && base(m, 10)
                    && grant(Key::Trample) =>
            {
                let attacks = self.g.turn.active_player == self.p
                    && matches!(self.g.turn.phase, Phase::Beginning | Phase::FirstMain)
                    && self.creatures(true).any(|id| {
                        self.ready(id) && self.predicted_attack(memory, id, &body(self.g, id))
                    });
                Some(if attacks { 750 } else { 0 })
            }
            M::SetCardTypes(kinds)
                if ours
                    && filter.card_types.as_slice() == [CardType::Planeswalker]
                    && kinds.contains(&CardType::Creature)
                    && effect.additional_modifications.iter().any(|m| base(m, 4))
                    && effect.additional_modifications.iter().any(
                        |m| matches!(m,M::AddSubtypes(kinds) if kinds.contains(&Subtype::Dragon)),
                    )
                    && grant(Key::Flying) =>
            {
                Some(750)
            }
            M::AddCardTypes(kinds) | M::SetCardTypes(kinds)
                if kinds.contains(&CardType::Creature) =>
            {
                Some(0)
            }
            M::SetPowerToughness { .. } | M::RemoveAbilityGeneric { .. } => Some(0),
            M::AddAbilityGeneric(ability) if matches!(ability.kind, AbilityKind::Activated(_)) => {
                Some(0)
            }
            _ => None,
        }
    }

    fn aim_burn(
        &self,
        memory: &mut Memory,
        damage: i32,
        enemy: &ironsmith::Player,
        retry: bool,
    ) -> bool {
        let g = self.g;
        let me = &g.players[self.p.index()];
        let own = g.turn.active_player == self.p;
        let main2 = own && g.turn.phase == Phase::NextMain;
        let end = g.turn.step == Some(Step::End);
        let mut aim = enemy.life.saturating_sub(damage) < 5
            || (own && (main2 || end) && me.hand.len() as i32 > me.max_hand_size);
        if !aim && me.hand.len() > 2 {
            let mut value = if !self.instant && main2 {
                1.0
            } else if self.instant && end {
                1.5
            } else {
                0.0
            };
            value *= damage as f32 / enemy.life.max(1) as f32;
            for _ in 3..me.hand.len() {
                value *= 1.1;
            }
            // DamageDealAi checks the player again when the creature
            // selection fails and it reaches the last targeting fallback.
            aim = value >= 0.2 && (memory.fraction() < value || retry && memory.fraction() < value);
        }
        aim
    }

    // ActivateAbilityAi checks the strongest opponent before checking
    // whether that seat has any lands. DrainManaAi checks the weakest.
    // DamageEachAi first restricts the opponent list to legal targets.
    pub(super) fn player_effect(
        &self,
        first: &Effect,
        program: &ResolutionProgram,
        plan: &mut Plan,
        memory: &mut Memory,
    ) -> Option<i32> {
        use ironsmith::{
            effects::{
                ActivateManaAbilityOfEachLandEffect, DealDamageBySourcesEffect,
                EmptyManaPoolEffect, ForEachObject, ForPlayersEffect,
            },
            filter::{FilterContext, PlayerFilterExt},
        };
        let Self { g, p, id, .. } = *self;
        let each = first.downcast_ref::<ForPlayersEffect>();
        let root = if let Some(each) = each {
            let [one] = each.effects.as_slice() else {
                return None;
            };
            cards::instruction(one)
        } else {
            first
        };
        let activate = root.downcast_ref::<ActivateManaAbilityOfEachLandEffect>();
        let drain = root.downcast_ref::<EmptyManaPoolEffect>();
        let pool = activate
            .map(|a| &a.player)
            .or_else(|| drain.map(|d| &d.player));
        let amount = if pool.is_some() {
            None
        } else if each.is_some() {
            return None;
        } else if let Some(deal) = root.downcast_ref::<DealDamageBySourcesEffect>() {
            if !matches!(
                deal.recipient_binding,
                ironsmith_core::DamageRecipientSetBinding::EachSource
            ) {
                return None;
            }
            deal.amount.constant_integer()
        } else {
            let loop_effect = root.downcast_ref::<ForEachObject>()?;
            let [one] = loop_effect.effects.as_slice() else {
                return None;
            };
            // instruction unwraps ExecuteWithSource and any intervening tag.
            cards::instruction(one)
                .downcast_ref::<DealDamageEffect>()?
                .amount
                .constant_integer()
        };
        let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
            g,
            program,
            p,
            Some(id),
            None,
        );
        if reqs.len() > 1 {
            return None;
        }
        let legal = |who| {
            reqs.first()
                .is_none_or(|r| r.legal_targets.contains(&Target::Player(who)))
        };
        let enemy = if activate.is_some() {
            opponents(g, p).min_by_key(|q| std::cmp::Reverse(q.life))
        } else {
            opponents(g, p)
                .filter(|q| drain.is_some() || legal(q.id))
                .min_by_key(|q| q.life)
        };
        let Some(q) = enemy.filter(|q| legal(q.id)) else {
            return Some(0);
        };
        if let Some(filter) = pool {
            if activate.is_some()
                && !g.battlefield.iter().any(|&land| {
                    g.current_controller(land) == Some(q.id)
                        && g.calculated_card_types(land).contains(&CardType::Land)
                })
            {
                return Some(0);
            }
            if reqs.is_empty() {
                let ctx = FilterContext::new(p)
                    .with_source(id)
                    .with_active_player(g.turn.active_player)
                    .with_opponents(opponents(g, p).map(|o| o.id).collect());
                return Some(
                    if each
                        .map_or(filter, |e| &e.filter)
                        .matches_player(q.id, &ctx)
                    {
                        750
                    } else {
                        0
                    },
                );
            }
        } else {
            if !g.can_lose_life(q.id) || !g.can_lose_game(q.id) {
                return Some(0);
            }
            if reqs.is_empty() {
                // shouldTgtP receives the source spell's own amount, not
                // the sum of damage the individual creatures would do.
                let damage = amount.unwrap_or(0).clamp(0, 10000) as i32;
                return Some(if damage > 0 && self.aim_burn(memory, damage, q, false) {
                    550
                } else {
                    0
                });
            }
        }
        plan.announcement.targets = Some(vec![Target::Player(q.id)]);
        Some(750)
    }

    pub(super) fn burn(
        &self,
        memory: &mut Memory,
        damage: i32,
        victim: Option<&ironsmith::Player>,
        best: Option<Target>,
        plan: &mut Plan,
    ) -> Option<i32> {
        let g = self.g;
        if g.object(self.id)
            .is_some_and(|o| o.zone == Zone::Battlefield)
        {
            return None;
        }
        if let Some(enemy) = victim.filter(|op| g.can_lose_life(op.id)) {
            let aim = self.aim_burn(
                memory,
                damage,
                enemy,
                !matches!(best, Some(Target::Object(_))),
            );
            if aim {
                plan.prefer_player = Some(enemy.id);
                return Some(if damage >= enemy.life { 40000 } else { 550 });
            }
        }
        if let Some(Target::Object(id)) = best {
            return Some(
                if self.removal(memory, id, damage, victim.is_some(), false) {
                    250 + value(g, self.p, id)
                } else {
                    0
                },
            );
        }
        Some(0)
    }

    pub(super) fn specialized(
        &self,
        memory: &mut Memory,
        plan: &Plan,
        best: Option<Target>,
        targeted: bool,
        targets_opponent: bool,
    ) -> Option<i32> {
        let g = self.g;
        let own = g.turn.active_player == self.p;
        let main1 = own && g.turn.phase == Phase::FirstMain;
        let after_combat = matches!(g.turn.phase, Phase::NextMain | Phase::Ending);
        let end = !own && g.turn.step == Some(Step::End);
        let player = &g.players[self.p.index()];
        let foe = weakest(g, self.p);
        let source = g.object(self.id)?;
        let amount = plan.amount.unwrap_or(1);
        let before_attack = matches!(g.turn.phase, Phase::Beginning | Phase::FirstMain)
            || g.turn.step == Some(Step::BeginCombat);
        let cast_early = main1
            && self.creatures(true).any(|i| {
                g.object(i)
                    .is_some_and(|o| o.has_static_ability_id(Key::Prowess))
                    && self.ready(i)
            });
        let later = after_combat || cast_early;
        let reusable = source.zone == Zone::Battlefield;
        let yes = match plan.kind? {
            // Forge assigns ControlPlayer to CannotPlayAi. Mandatory
            // triggered abilities still resolve through the choice menus.
            K::ControlPlayerEffect
            | K::DiscoverEffect
            | K::AdditionalPhasesEffect
            | K::EndTurnEffect
            | K::SkipTurnEffect
            | K::ShuffleLibraryEffect => false,
            K::BecomeMonarchEffect
            | K::TakeInitiativeEffect
            | K::FlipCoinEffect
            | K::LearnEffect
            | K::ExploreEffect => true,
            K::SkipScheduledEffect => false,
            K::LookAtHandEffect if plan.primary == Role::Discard => {
                !targeted || targets_opponent && best.is_some()
            }
            K::ForEachCounterKindPutOrRemoveEffect => {
                g.battlefield.iter().any(|&id| {
                    !g.is_phased_out(id)
                        && g.current_controller(id) == Some(self.p)
                        && g.counter_count(id, CounterType::Time) > 0
                }) || g.exile.iter().any(|&id| {
                    !g.is_face_down(id)
                        && g.object(id).is_some_and(|o| o.owner == self.p)
                        && g.counter_count(id, CounterType::Time) > 0
                })
            }
            K::EmptyManaPoolEffect => !targeted || targets_opponent,
            K::ConniveEffect => g.can_draw(self.p) && amount > 0,
            K::InvestigateEffect => {
                end && g.next_player_in_game_after(g.turn.active_player) == Some(self.p)
            }
            K::SetDayNightEffect | K::VentureIntoDungeonEffect | K::RollDieEffect => {
                if !reusable && mana_value(source) == 0 {
                    true
                } else if self.instant {
                    end && g.next_player_in_game_after(g.turn.active_player) == Some(self.p)
                } else {
                    plan.kind != Some(K::RollDieEffect) && own && g.turn.phase == Phase::NextMain
                }
            }
            K::ManifestTopCardOfLibraryEffect | K::ManifestDreadEffect => {
                // ManifestBaseAi also covers cloak. The identity of the top
                // card remains private until an effect allows us to see it.
                let ambush = !own && g.turn.step == Some(Step::DeclareAttackers);
                let window = if own {
                    !self.instant && later
                } else {
                    !before_attack
                };
                window
                    && tokens::manifest(g, self.p)
                    && (reusable || ambush || memory.fraction() < 0.8)
            }
            _ if plan.temporary_control
                && !before_attack
                && g.turn.step != Some(Step::DeclareAttackers) =>
            {
                false
            }
            _ if plan.primary == Role::Steal && targeted => matches!(best, Some(Target::Object(_))),
            K::PutCountersEffect
                if plan.draws && plan.counter == Some(CounterType::Named("burden".into())) =>
            {
                special::burden(g, self.p, self.id, memory.profile)
            }
            K::PutCountersEffect if targeted => {
                let Some(Target::Object(id)) = best else {
                    return Some(0);
                };
                amount > 0
                    && (later
                        || plan.counter.is_none_or(|k| {
                            matches!(
                                k,
                                CounterType::PlusOnePlusOne | CounterType::MinusOneMinusOne
                            )
                        }))
                    && (plan.primary == Role::Shrink
                        || !self.instant
                        || end
                        || fighting(g, id)
                        || threatened(g, self.p, id)
                        || reusable)
            }
            K::PutCountersEffect => self
                .creatures(true)
                .any(|id| g.can_have_counters_placed(id)),
            K::ProliferateEffect => proliferate::willing(g, self.p, mana_value(source)),
            K::MillEffect if plan.self_mill => self.instant && end && player.library.len() >= 10,
            K::LookAtTopCardsEffect if plan.dig.is_some() && !reusable => plan
                .dig
                .unwrap()
                .willing(g, self.p, self.instant, cast_early, memory),
            K::LookAtTopCardsEffect => {
                !player.library.is_empty()
                    && (!self.instant || end || reusable || player.hand.len() == 1 && !own)
            }
            K::SacrificePlayerEffect if targets_opponent => {
                self.creatures(false).any(|id| g.can_be_sacrificed(id))
            }
            K::UntapEffect if !targeted => self.creatures(true).any(|id| g.is_tapped(id)),
            K::ExchangeLifeTotalsEffect => {
                g.can_gain_life(self.p)
                    && g.can_lose_life(foe.id)
                    && foe.life
                        > player
                            .life
                            .saturating_add(if player.life < 5 { 0 } else { 8 })
            }
            K::SetLifeTotalEffect if !targeted => {
                later && amount > player.life && g.can_gain_life(self.p)
            }
            K::SetLifeTotalEffect => {
                later
                    && match best {
                        Some(Target::Player(id)) if id == self.p => {
                            amount > player.life && g.can_gain_life(id)
                        }
                        Some(Target::Player(id)) => {
                            amount < g.players[id.index()].life && g.can_lose_life(id)
                        }
                        _ => false,
                    }
            }
            K::PoisonCountersEffect => later && g.can_get_poison_counters(foe.id),
            K::LoseTheGameEffect if targeted => {
                matches!(best, Some(Target::Player(id)) if id != self.p)
            }
            K::DiscardHandEffect => later && (!targeted || !foe.hand.is_empty()),
            K::ExtraTurnEffect => {
                !plan.each_opponent && (!targeted || best == Some(Target::Player(self.p)))
            }
            K::DrawCardsEffect => {
                let hand = player.hand.len() as i32 - i32::from(source.zone == Zone::Hand);
                // DrawAi first looks for an opponent about to deck out. Its
                // voluntary play check declines a draw targeting an opponent.
                let decks_foe =
                    targets_opponent && amount >= foe.library.len() as i32 && g.can_draw(foe.id);
                later
                    && amount > 0
                    && !decks_foe
                    && g.can_draw(self.p)
                    && amount < player.library.len() as i32 - 3
                    && (!own || hand + amount <= player.max_hand_size)
                    && (own || targeted || hand <= player.max_hand_size)
            }
            K::MillEffect => later && amount > 0 && (!targeted || !foe.library.is_empty()),
            K::DiscardEffect if targeted || plan.each_opponent => {
                later && amount > 0 && opponents(g, self.p).any(|who| !who.hand.is_empty())
            }
            K::GainLifeEffect => {
                let critical =
                    permanent::danger_before_damage(g, self.p, memory) || player.life <= 5;
                let value = 0.9 * amount as f32 / player.life.max(1) as f32;
                let willing = amount > 0
                    && g.can_gain_life(self.p)
                    && (critical || later && (!self.instant || end))
                    && (!self.instant || reusable || value >= 0.2 && memory.fraction() < value);
                if willing && player.life > 5 {
                    // willPayCosts repeats the check, this time short-circuiting at five life.
                    let _ = permanent::danger_before_damage(g, self.p, memory);
                }
                willing
            }
            K::LoseLifeEffect => {
                amount > 0
                    && g.can_lose_life(foe.id)
                    && (!plan.self_loss && amount >= foe.life
                        || later && (!self.instant || reusable))
            }
            K::ScryEffect | K::SurveilEffect => {
                let timing = if own {
                    if !self.instant {
                        main1
                    } else {
                        g.turn.step == Some(Step::Upkeep)
                    }
                } else {
                    plan.kind == Some(K::ScryEffect) || end || reusable
                };
                timing
                    && !player.library.is_empty()
                    && (reusable || memory.fraction() <= if self.instant { 0.4 } else { 0.667 })
            }
            K::TapEffect if plan.tap_or_untap => best.is_some(),
            K::TapEffect => {
                if own {
                    main1 && !self.instant
                } else {
                    before_attack || reusable
                }
            }
            K::UntapEffect if targeted => {
                matches!(best,Some(Target::Object(id)) if g.is_tapped(id))
            }
            _ if matches!(plan.primary, Role::Destroy | Role::Exile | Role::Bounce) && targeted => {
                let Some(Target::Object(id)) = best else {
                    return None;
                };
                if !g.battlefield.contains(&id) {
                    return None;
                }
                return Some(
                    if self.removal(
                        memory,
                        id,
                        0,
                        false,
                        plan.primary == Role::Bounce && plan.kind == Some(K::ReturnToHandEffect),
                    ) {
                        250 + value(g, self.p, id)
                    } else {
                        0
                    },
                );
            }
            _ if plan.primary == Role::Shrink && plan.boost.is_some() && targeted => {
                let Some(Target::Object(id)) = best else {
                    return Some(0);
                };
                let (power, toughness) = plan.boost?;
                let victim = body(g, id);
                if toughness < 0 && g.calculated_toughness(id).is_some_and(|t| t <= -toughness)
                    || !victim.protected && victim.life <= -toughness
                {
                    self.removal(memory, id, -toughness, false, false)
                } else {
                    power < 0 && fighting(g, id) && g.turn.step == Some(Step::DeclareBlockers)
                }
            }
            _ if plan.primary == Role::Pump && main1 && !self.instant => {
                if targeted {
                    let Some(Target::Object(id)) = best else {
                        return Some(0);
                    };
                    self.pump(memory, id, plan)
                } else {
                    self.creatures(true).any(|id| self.pump(memory, id, plan))
                }
            }
            _ if plan.grant.is_some() && targeted && plan.primary == Role::Save => {
                let Some(Target::Object(id)) = best else {
                    return Some(0);
                };
                if threatened(g, self.p, id) || fighting(g, id) {
                    return None;
                }
                main1 && !self.instant && self.pump(memory, id, plan)
            }
            _ => return None,
        };
        Some(if yes {
            match plan.primary {
                Role::Discard => 600,
                Role::Tap => 500,
                Role::Life if player.life <= 5 => 600,
                Role::Drain if amount >= foe.life => 40000,
                _ => 450,
            }
        } else {
            0
        })
    }
}

// AttachAi.doAdvancedFlashAuraLogic selects the creature first. A stack
// response has to protect that same target. Both early and end step rolls
// are evaluated even if another reason is already sufficient.
pub(super) fn flash_aura(
    g: &GameState,
    p: PlayerId,
    aura: &Object,
    id: ObjectId,
    memory: &mut Memory,
) -> bool {
    let grants = cards::features(aura);
    let power = grants
        .get("static.Anthem.power")
        .copied()
        .unwrap_or_default() as i32;
    let toughness = grants
        .get("static.Anthem.toughness")
        .copied()
        .unwrap_or_default() as i32;
    if power <= 0 && toughness <= 0 && !grants.keys().any(|k| k.starts_with("static.grants.")) {
        return true;
    }
    if equipment::useless(g, id) {
        return false;
    }
    let target = body(g, id);
    let life = g
        .calculated_toughness(id)
        .unwrap_or(0)
        .saturating_add(toughness);
    if !target.protected
        && let Some(blockers) = g.combat.as_ref().and_then(|c| c.blockers.get(&id))
    {
        let mut total = 0i32;
        for &b in blockers {
            let other = body(g, b);
            if other.touch || g.object_has_static_ability_id(b, Key::Wither) {
                return false;
            }
            total = total.saturating_add(other.power);
        }
        if total > life {
            return false;
        }
    }
    let respond = g.stack.last().is_some_and(|entry| {
        if !g.are_opponents(p, entry.controller)
            || (!entry.targets.is_empty() && !entry.targets.contains(&Target::Object(id)))
        {
            return false;
        }
        let Some(program) = entry
            .ability_effects
            .as_ref()
            .or_else(|| g.object(entry.object_id)?.spell_effect.as_deref())
        else {
            return false;
        };
        let plan = Plan::from_program(program);
        match plan.primary {
            Role::Burn(n) => n < life,
            Role::Destroy => {
                !target.protected && grants.contains_key("static.grants.Indestructible")
            }
            Role::Shrink | Role::Pump => plan.boost.is_some_and(|(a, b)| {
                (b < 0 && toughness > 0 && life.saturating_add(b) > 0)
                    || (a < 0
                        && power > 0
                        && target.power.saturating_add(a).saturating_add(power) > 0)
            }),
            _ => false,
        }
    });
    if respond {
        memory.percent_roll();
    }
    let (early, eot) = memory.profile.settings().flash_aura;
    let early = memory.percent_roll() < early;
    let end = g.turn.step == Some(Step::End);
    let at_end = end && g.upcoming_turn_player() == Some(p) && memory.percent_roll() < eot;
    let me = &g.players[p.index()];
    if early
        || at_end
        || respond
        || me.mana_pool.total() > 0
        || permanent::incoming(g, p).1
        || (end
            && g.turn.active_player == p
            && me.max_hand_size >= 0
            && me.hand.len() as i32 > me.max_hand_size)
    {
        return true;
    }
    matches!(
        g.turn.step,
        Some(Step::DeclareBlockers | Step::CombatDamage | Step::EndCombat)
    ) && g.combat.as_ref().is_some_and(|c| {
        c.attackers.iter().any(|a| a.creature == id)
            || c.blockers.values().any(|block| block.contains(&id))
    })
}
