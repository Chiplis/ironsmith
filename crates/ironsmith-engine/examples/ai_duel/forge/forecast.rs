// SPDX-License-Identifier: GPL-3.0-or-later
//! ComputerUtil.predictNextCombatsRemainingLife and the defensive part of
//! AiAttackController.notNeededAsBlockers. Each enemy attacks separately.
//! The same forecast is used when saving mana or considering removal.
use super::*;
use combat::{BLOCK_PASSES, BlockPass, exchange, trade_chance};
use evaluate::Body;
use std::cmp::Reverse;

#[derive(Clone, Copy)]
enum Check {
    Lethal,
    Danger,
    Fog(usize),
}

struct Fighter {
    id: ObjectId,
    body: Body,
    value_without_mana: i32,
}
impl Fighter {
    fn new(g: &GameState, id: ObjectId) -> Self {
        let body = body(g, id);
        let value_without_mana = body.value - 5 * g.object(id).map_or(0, mana_value);
        Self {
            id,
            body,
            value_without_mana,
        }
    }
}

pub(super) struct Forecast<'a> {
    g: &'a GameState,
    p: PlayerId,
    defenders: Vec<Fighter>,
    enemies: Vec<Vec<Fighter>>,
}
impl<'a> Forecast<'a> {
    pub(super) fn new(g: &'a GameState, p: PlayerId) -> Self {
        let creatures = |who| {
            g.battlefield
                .iter()
                .copied()
                .filter(move |&id| {
                    g.current_controller(id) == Some(who)
                        && !g.is_phased_out(id)
                        && g.calculated_card_types(id).contains(&CardType::Creature)
                })
                .map(|id| Fighter::new(g, id))
        };
        let mut defenders: Vec<_> = creatures(p).collect();
        defenders.sort_by_key(|x| x.body.power);
        let enemies = opponents(g, p)
            .filter_map(|opp| {
                let this_turn = opp.id == g.turn.active_player
                    && matches!(g.turn.phase, Phase::Beginning | Phase::FirstMain);
                let mut army: Vec<_> = creatures(opp.id)
                    .filter(|a| {
                        !g.object_has_static_ability_id(a.id, Key::Defender)
                            && !g.object_has_static_ability_id(a.id, Key::CantAttack)
                            && (!this_turn
                                || (g.can_attack(a.id)
                                    && !g.is_tapped(a.id)
                                    && (!g.is_summoning_sick(a.id)
                                        || g.object_has_static_ability_id(a.id, Key::Haste))))
                    })
                    .collect();
                // Per-source damage floors and halved single poison.
                for a in &mut army {
                    a.body.traits.unblocked_cut =
                        combat_predict::unblocked_cut(g, p, a.id, &a.body);
                }
                let multiple = combat::multiple_defenders(g, opp.id);
                army.sort_by_key(|a| {
                    Reverse((a.body.power, if multiple { 0 } else { a.body.value }))
                });
                (!army.is_empty()).then_some(army)
            })
            .collect();
        Self {
            g,
            p,
            defenders,
            enemies,
        }
    }

    fn blocks(&self, a: &Fighter, b: &Fighter) -> bool {
        let g = self.g;
        !g.is_tapped(b.id)
            && g.can_block(b.id)
            && g.object(a.id)
                .zip(g.object(b.id))
                .is_some_and(|(a, b)| ironsmith::rules::combat::can_block(a, b, g))
    }

    // Try to free the most powerful creatures first. Once the next one
    // would expose lethal damage, keep it and the remaining blockers.
    // Returns the creatures to keep home and the notNeededAsBlockers list.
    pub(super) fn hold_back(
        &self,
        c: &AttackersContext,
        memory: &mut Memory,
    ) -> (Vec<ObjectId>, Vec<ObjectId>) {
        let potential: Vec<_> = c
            .attacker_options
            .iter()
            .map(|o| {
                (
                    o.creature,
                    o.must_attack || memory.attackers.contains(&o.creature),
                )
            })
            .collect();
        self.hold_back_with(&potential, memory)
    }

    // notNeededAsBlockers for (creature, already attacking) pairs. Returns
    // the creatures to keep home and the creatures freed to attack, in
    // Java's list order.
    pub(super) fn hold_back_with(
        &self,
        potential: &[(ObjectId, bool)],
        memory: &mut Memory,
    ) -> (Vec<ObjectId>, Vec<ObjectId>) {
        // notNeededAsBlockers starts with every potential attacker. The
        // ones that could block an opposing attacker are taken out, and the
        // attackers already committed to combat are appended: they cannot
        // defend the next attack without vigilance. Vigilant creatures that
        // could block are added back at the end.
        let mut excluded = vec![];
        let mut committed = vec![];
        let mut available = vec![];
        let mut vigilantes = vec![];
        for &(id, attacking) in potential {
            let Some(b) = self.defenders.iter().find(|b| b.id == id) else {
                continue;
            };
            let vigilant = b.body.vigilance;
            if attacking {
                if !vigilant {
                    committed.push(id);
                }
            } else if self
                .enemies
                .iter()
                .flatten()
                .any(|a| a.body.damage() > 0 && self.blocks(a, b))
            {
                if vigilant {
                    vigilantes.push(id);
                } else {
                    available.push(b);
                }
            } else {
                excluded.push(id);
            }
        }
        excluded.extend(committed);
        // Java's descending power sort is stable. Reversing the ascending
        // list swaps equal-power fliers and ground creatures.
        available.sort_by_key(|b| Reverse(b.body.power));
        let mut held = vec![];
        for (i, b) in available.iter().enumerate() {
            excluded.push(b.id);
            if self.lethal(memory, &excluded) {
                excluded.pop();
                held = available[i..].iter().map(|b| b.id).collect();
                break;
            }
        }
        excluded.extend(vigilantes);
        // Remove the creatures that were only included for the forecast.
        let mut freed: Vec<_> = excluded
            .into_iter()
            .filter(|id| {
                potential
                    .iter()
                    .any(|&(x, attacking)| x == *id && !attacking)
            })
            .collect();
        // notNeededAsBlockers 460-492: with no blocker needed, keep one
        // back when an opposing exalted attack could bring us within 3 life.
        // Rafiq of the Many's double strike doubles that attack.
        if held.is_empty() && !freed.is_empty() {
            let g = self.g;
            for opp in opponents(g, self.p) {
                let theirs = attack_rules::alone(g, opp.id);
                // AiAttackController.oppList keeps battlefield order.
                let lead = g.battlefield.iter().copied().find(|&id| {
                    g.current_controller(id) == Some(opp.id)
                        && !g.is_phased_out(id)
                        && g.calculated_card_types(id).contains(&CardType::Creature)
                });
                let (true, Some(lead)) = (theirs.exalted > 0, lead) else {
                    continue;
                };
                // ComputerUtilCombat.getAttack is the net combat damage,
                // not doubled for the lead creature's own double strike.
                let mut power = evaluate::combat_power(g, lead) + theirs.exalted;
                if theirs.double_strike {
                    power *= 2;
                }
                if g.players[self.p.index()].life - 3 <= power {
                    held.push(freed.remove(0));
                    break;
                }
            }
        }
        (held, freed)
    }

    pub(super) fn lethal(&self, memory: &mut Memory, excluded: &[ObjectId]) -> bool {
        self.g.can_lose_game(self.p)
            && self
                .enemies
                .iter()
                .any(|army| self.combat(army, excluded, memory, Check::Lethal))
    }

    // ComputerUtil.aiLifeInDanger(..., false, ...) checks the
    // profile threshold again *after* assigning all blocks.
    pub(super) fn in_danger(&self, memory: &mut Memory) -> bool {
        self.g.can_lose_game(self.p)
            && self
                .enemies
                .iter()
                .any(|army| self.combat(army, &[], memory, Check::Danger))
    }

    pub(super) fn needs_fog(&self, memory: &mut Memory, sources: usize) -> bool {
        self.g.can_lose_game(self.p)
            && self
                .enemies
                .iter()
                .any(|army| self.combat(army, &[], memory, Check::Fog(sources)))
    }

    fn combat(
        &self,
        army: &[Fighter],
        excluded: &[ObjectId],
        memory: &mut Memory,
        check: Check,
    ) -> bool {
        let g = self.g;
        let player = &g.players[self.p.index()];
        let settings = memory.profile.settings();
        let attacking = g
            .current_controller(army[0].id)
            .unwrap_or(g.turn.active_player);
        if combat::multiple_defenders(g, attacking) && g.can_lose_game(self.p) {
            memory.danger_threshold();
        }
        let parity = self.defenders.len()
            + usize::from(
                settings.trade_with_replacement
                    && player
                        .hand
                        .iter()
                        .any(|&id| g.object(id).is_some_and(|o| o.is_creature())),
            )
            >= g.battlefield
                .iter()
                .filter(|&&id| {
                    g.current_controller(id) == Some(attacking)
                        && !g.is_phased_out(id)
                        && g.calculated_card_types(id).contains(&CardType::Creature)
                })
                .count();
        let trade = |memory: &mut Memory, a: &Fighter, b: &Fighter| {
            let _walker = memory.percent_roll();
            b.value_without_mana <= a.value_without_mana + 1
                && b.body.power <= a.body.power
                && parity
                && memory.percent_roll() < trade_chance(player, memory.profile, &a.body, &b.body)
        };
        let margin = combat::trade_margin(player, memory.profile);
        // lifeInDanger excepts Worship and Elderscale Wurm life floors.
        let floor = combat_predict::life_floor_holds(g, self.p);
        let life_at_risk = |memory: &mut Memory, hits: [i32; 2]| {
            !floor
                && (hits[1] + player.poison_counters as i32 > 7
                    || (player.life.saturating_sub(hits[0])
                        < memory.danger_threshold().min(player.life)
                        && g.can_lose_life(self.p)))
        };
        let lethal = |hits: [i32; 2]| {
            (hits[0] >= player.life && g.can_lose_life(self.p))
                || (hits[1] + player.poison_counters as i32 >= 10
                    && g.can_get_poison_counters(self.p))
        };
        // AiBlockController.assignBlockers clears all blocks between
        // attempts. A retry may spend an otherwise safe blocker in a
        // trade or absorb damage before looking for a profitable kill.
        use BlockPass::*;
        let mut hits = [0; 2];
        let mut risk = false;
        for (attempt, steps) in BLOCK_PASSES.iter().enumerate() {
            let mut available: Vec<_> = self
                .defenders
                .iter()
                .filter(|b| !excluded.contains(&b.id))
                .collect();
            let mut left: Vec<_> = army.iter().collect();
            let mut blocked = Vec::new();
            hits = [0; 2];
            for a in army {
                hits[usize::from(a.body.infect)] += a.body.damage() - a.body.traits.unblocked_cut;
            }
            for &step in *steps {
                match step {
                    Assess => {
                        // A payable Fog stops the controller after good
                        // and gang blocks. ComputerUtil then checks danger.
                        if let Check::Fog(sources) = check {
                            for _ in 0..sources {
                                memory.percent_roll();
                            }
                            return life_at_risk(memory, hits);
                        }
                        risk = life_at_risk(memory, hits);
                        continue;
                    }
                    Retry | Trample => {
                        if risk {
                            risk = life_at_risk(memory, hits);
                        }
                        continue;
                    }
                    Chump if !risk => continue,
                    Safe if risk => continue,
                    EmergencyTrades => {
                        if risk {
                            risk = life_at_risk(memory, hits);
                        }
                        if !risk {
                            continue;
                        }
                    }
                    _ => (),
                }
                // makeGangBlocks can commit blocks and then return
                // before updating attackersLeft. Later passes remove
                // only attackers they blocked themselves.
                let already_blocked = blocked.len();
                let mut finished = true;
                for &a in &left {
                    if step == Chump && !life_at_risk(memory, hits) {
                        risk = false;
                        finished = false;
                        break;
                    }
                    if a.body.menace && !matches!(step, Gang | FirstStrike) {
                        continue;
                    }
                    let eligible = available.iter().copied().filter(|b| self.blocks(a, b));
                    let ids = match step {
                        FirstStrike => combat::strike_group(
                            &a.body,
                            if a.body.menace { 2 } else { 1 },
                            eligible.map(|b| (b.id, &b.body)),
                        ),
                        Gang => {
                            if a.body.protected {
                                continue;
                            }
                            let group: Vec<_> = eligible
                                .filter(|b| {
                                    (!(a.body.first || a.body.double)
                                        || b.body.first
                                        || b.body.double)
                                        && (risk
                                            || trade(memory, a, b)
                                            || b.body.value + margin < a.body.value)
                                })
                                .map(|b| (b.id, &b.body))
                                .collect();
                            if group.len() < 2 {
                                finished = false;
                                break;
                            }
                            combat::gang_block(
                                g,
                                &a.body,
                                if a.body.menace { 2 } else { 1 },
                                group,
                                risk,
                            )
                        }
                        Good | Safe => eligible
                            .filter_map(|b| {
                                let r = exchange(&a.body, &[&b.body]);
                                (r.cost == 0 || r.killed && a.body.value - r.cost > margin)
                                    .then_some((b, r))
                            })
                            .min_by_key(|(b, r)| (r.cost > 0, !r.killed, b.body.value))
                            .map(|(b, _)| vec![b.id])
                            .unwrap_or_default(),
                        Trade | EmergencyTrades => eligible
                            .filter(|b| exchange(&a.body, &[&b.body]).killed)
                            .min_by_key(|b| b.body.value)
                            .filter(|b| risk && life_at_risk(memory, hits) || trade(memory, a, b))
                            .map(|b| vec![b.id])
                            .unwrap_or_default(),
                        Chump => eligible
                            .min_by_key(|b| b.body.value)
                            .map(|b| vec![b.id])
                            .unwrap_or_default(),
                        _ => unreachable!(),
                    };
                    if ids.is_empty() {
                        continue;
                    }
                    if !blocked.contains(&a.id) {
                        let guards: Vec<_> = available
                            .iter()
                            .filter(|b| ids.contains(&b.id))
                            .map(|b| &b.body)
                            .collect();
                        hits[usize::from(a.body.infect)] -= exchange(&a.body, &guards).relief;
                        blocked.push(a.id);
                    }
                    available.retain(|b| !ids.contains(&b.id));
                }
                // makeChumpBlocks checks danger before testing for an
                // empty list. makeGangBlocks can return before replacing it.
                if step == Chump && finished {
                    risk = life_at_risk(memory, hits);
                }
                if step != Gang || finished {
                    left.retain(|a| !blocked[already_blocked..].contains(&a.id));
                }
            }
            if !risk || attempt == 1 && !lethal(hits) {
                break;
            }
        }
        if matches!(check, Check::Danger) {
            life_at_risk(memory, hits)
        } else {
            lethal(hits)
        }
    }
}
