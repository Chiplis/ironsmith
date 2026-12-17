// SPDX-License-Identifier: GPL-3.0-or-later
//! DamageDealAi target selection for spells: planeswalkers, divided and
//! evenly split damage, and player-or-planeswalker charm modes. Single
//! targets without an opposing planeswalker keep the general burn path.
//! Also DamageAllAi for activated damage to each creature and player, and
//! damageChooseNontargeted for an activation that damages its source.
use super::*;
use ironsmith::{
    Value,
    effects::{DamageDistributionMode as Distribution, DealDistributedDamageEffect},
    object::CounterType,
};
#[path = "damage_logic.rs"]
pub(super) mod logic;

// The static target kinds of TargetRestrictions. Forge asks about the
// restriction, not about the candidates currently on the battlefield.
#[derive(Clone, Copy, Default)]
struct Kinds {
    creature: bool,
    player: bool,
    walker: bool,
}

fn kinds(spec: &ChooseSpec) -> Kinds {
    let objects = |f: &ironsmith::ObjectFilter| {
        let any = f.card_types.is_empty();
        (
            any || f.card_types.contains(&CardType::Creature),
            any || f.card_types.contains(&CardType::Planeswalker),
        )
    };
    match spec.base() {
        ChooseSpec::AnyTarget | ChooseSpec::AnyOtherTarget => Kinds {
            creature: true,
            player: true,
            walker: true,
        },
        ChooseSpec::PlayerOrPlaneswalker(_) | ChooseSpec::AttackedPlayerOrPlaneswalker => Kinds {
            creature: false,
            player: true,
            walker: true,
        },
        ChooseSpec::Player(_) => Kinds {
            player: true,
            ..Kinds::default()
        },
        ChooseSpec::Object(f) => {
            let (creature, walker) = objects(f);
            Kinds {
                creature,
                walker,
                player: false,
            }
        }
        ChooseSpec::ObjectOrPlayer(f, _) => {
            let (creature, walker) = objects(f);
            Kinds {
                creature,
                walker,
                player: true,
            }
        }
        _ => Kinds::default(),
    }
}

// ComputerUtilCard.getBestPlaneswalkerToDamage ranks only planeswalkers
// with an ultimate. A compiled planeswalker's ultimate is its largest
// loyalty payment above the printed loyalty.
fn ultimate(g: &GameState, id: ObjectId) -> Option<u32> {
    let o = g.object(id)?;
    let abilities = g.current_abilities(id);
    abilities
        .as_deref()
        .unwrap_or(&o.abilities)
        .iter()
        .filter_map(|a| {
            let AbilityKind::Activated(ability) = &a.kind else {
                return None;
            };
            if !ability.is_loyalty_ability {
                return None;
            }
            ability.mana_cost.costs().iter().find_map(|c| {
                if let Some(ironsmith_core::Cost::RemoveCounters {
                    counter_type: CounterType::Loyalty,
                    count,
                }) = c.compiled_model()
                {
                    return Some(*count);
                }
                let effect = cards::instruction(c.effect_ref()?)
                    .downcast_ref::<ironsmith_core::RemoveCountersEffect>()?;
                if effect.counter_type != CounterType::Loyalty {
                    return None;
                }
                effect.count.constant_integer()?.try_into().ok()
            })
        })
        .max()
        .filter(|cost| *cost > o.base_loyalty.unwrap_or_default())
}

fn walker(g: &GameState, id: ObjectId) -> bool {
    g.calculated_card_types(id)
        .contains(&CardType::Planeswalker)
}

fn loyalty(g: &GameState, id: ObjectId) -> i32 {
    g.counter_count(id, CounterType::Loyalty) as i32
}

// ComputerUtilCombat.getEnoughDamageToKill without prevention effects.
fn lethal(g: &GameState, id: ObjectId) -> i32 {
    if walker(g, id) && !g.calculated_card_types(id).contains(&CardType::Creature) {
        return loyalty(g, id);
    }
    let b = body(g, id);
    if b.protected { i32::MAX } else { b.life.max(0) }
}

struct Burn<'a, 'b> {
    t: &'b timing::Timing<'a>,
    legal: &'b [Target],
    kinds: Kinds,
    enemy: PlayerId,
    spell: bool,
    sorcery: bool,
}

impl Burn<'_, '_> {
    // DamageAiBase.shouldTgtP for an opponent without damage triggers.
    fn should_target_player(&self, chosen: &[Target], damage: i32, memory: &mut Memory) -> bool {
        let g = self.t.g;
        let p = self.t.p;
        let enemy = weakest(g, p);
        if !self.legal.contains(&Target::Player(enemy.id))
            || chosen.contains(&Target::Player(enemy.id))
            || !g.can_lose_life(enemy.id)
            || damage <= 0
        {
            return false;
        }
        if enemy.life - damage < 5 {
            return true;
        }
        if !self.spell {
            return false;
        }
        let me = &g.players[p.index()];
        let own = g.turn.active_player == p;
        let end = g.turn.step == Some(Step::End);
        let main2 = g.turn.phase == Phase::NextMain;
        if (end || main2) && own && me.hand.len() as i32 > me.max_hand_size {
            return true;
        }
        if me.hand.len() <= 2 {
            return false;
        }
        let mut value = if self.sorcery {
            if own && main2 {
                damage as f32 / enemy.life.max(1) as f32
            } else {
                0.0
            }
        } else if g.turn.active_player == enemy.id && end {
            1.5 * damage as f32 / enemy.life.max(1) as f32
        } else {
            0.0
        };
        if value > 0.0 {
            for _ in 3..me.hand.len() {
                value *= 1.1;
            }
        }
        value >= 0.2 && memory.fraction() < value
    }

    fn candidates(&self, chosen: &[Target]) -> Vec<ObjectId> {
        let g = self.t.g;
        self.legal
            .iter()
            .filter_map(|t| match *t {
                Target::Object(id) if !chosen.contains(t) => Some(id),
                _ => None,
            })
            .filter(|&id| {
                g.current_controller(id) == Some(self.enemy) && g.battlefield.contains(&id)
            })
            .collect()
    }

    // dealDamageChooseTgtPW without a mandatory fallback.
    fn walker_target(&self, chosen: &[Target], damage: i32) -> Option<ObjectId> {
        let g = self.t.g;
        let walkers: Vec<_> = self
            .candidates(chosen)
            .into_iter()
            .filter(|&id| walker(g, id))
            .collect();
        let killable: Vec<_> = walkers
            .iter()
            .copied()
            .filter(|&id| lethal(g, id) <= damage && !body(g, id).shield)
            .collect();
        if let Some(best) = most_expensive_walker(g, &killable) {
            return Some(best);
        }
        let mut best = None;
        let mut score = 0;
        for id in walkers {
            let Some(cost) = ultimate(g, id) else {
                continue;
            };
            let current = loyalty(g, id);
            let mut value = current * 10;
            if cost as i32 - current <= 1 {
                value += 10_000;
            }
            if value > score {
                score = value;
                best = Some(id);
            }
        }
        best
    }

    // dealDamageChooseTgtC without a mandatory fallback.
    fn creature_target(
        &self,
        chosen: &[Target],
        damage: i32,
        memory: &mut Memory,
    ) -> Option<ObjectId> {
        let g = self.t.g;
        let killable: Vec<_> = self
            .candidates(chosen)
            .into_iter()
            .filter(|&id| {
                lethal(g, id) <= damage
                    && !body(g, id).shield
                    && !threat::dying(g, id, memory.profile, Role::Burn(damage))
            })
            .collect();
        if killable.is_empty() {
            return None;
        }
        if self.kinds.walker
            && let Some(best) = most_expensive_walker(g, &killable)
        {
            return Some(best);
        }
        if let [only] = killable.as_slice() {
            return Some(*only);
        }
        let creatures: Vec<_> = killable
            .into_iter()
            .filter(|&id| g.calculated_card_types(id).contains(&CardType::Creature))
            .collect();
        evaluate::best(g, &creatures, memory)
    }

    fn enemy_legal(&self) -> bool {
        self.legal.contains(&Target::Player(self.enemy))
    }

    // DamageDealAi.damageChoosingTargets for an optional spell. Returns
    // the targets in selection order with each divided amount.
    fn choose(
        &self,
        mut damage: i32,
        min: usize,
        max: usize,
        divided: bool,
        evenly: bool,
        memory: &mut Memory,
    ) -> Option<Vec<(Target, i32)>> {
        let g = self.t.g;
        let p = self.t.p;
        if max == 0 {
            return None;
        }
        let enemy = Target::Player(self.enemy);
        let mut chosen: Vec<(Target, i32)> = vec![];
        let targets = |c: &[(Target, i32)]| c.iter().map(|(t, _)| *t).collect::<Vec<_>>();
        let add = |c: &mut Vec<(Target, i32)>, t: Target, n: i32| {
            if !c.iter().any(|(x, _)| *x == t) {
                c.push((t, n));
            }
        };
        let mut last = usize::MAX;
        while chosen.len() < max {
            if last == chosen.len() {
                break;
            }
            last = chosen.len();
            let tcs = targets(&chosen);
            if self.kinds.walker
                && let Some(c) = self.walker_target(&tcs, damage)
                && !self.should_target_player(&tcs, damage, memory)
            {
                let assigned = damage.min(lethal(g, c));
                add(
                    &mut chosen,
                    Target::Object(c),
                    if divided { assigned } else { 0 },
                );
                if divided {
                    damage -= assigned;
                    if damage <= 0 {
                        break;
                    }
                }
                continue;
            }
            let tcs = targets(&chosen);
            if self.kinds.creature && self.kinds.player {
                if self.should_target_player(&tcs, damage, memory) {
                    add(&mut chosen, enemy, if divided { damage } else { 0 });
                    if divided {
                        break;
                    }
                    continue;
                }
                if evenly {
                    let n = chosen.len() as i32;
                    damage = damage * n / (n + 1);
                }
                if let Some(c) = self.creature_target(&tcs, damage, memory) {
                    if !divided
                        && max == 1
                        && !self.t.removal(memory, c, damage, self.enemy_legal(), false)
                    {
                        return None;
                    }
                    let assigned = lethal(g, c);
                    add(
                        &mut chosen,
                        Target::Object(c),
                        if divided && assigned <= damage {
                            assigned
                        } else {
                            0
                        },
                    );
                    if divided {
                        damage -= assigned;
                        if damage <= 0 {
                            break;
                        }
                    }
                    continue;
                }
                if !chosen.is_empty() && self.enemy_legal() {
                    add(&mut chosen, enemy, if divided { damage } else { 0 });
                    if divided {
                        break;
                    }
                }
            } else if self.kinds.creature || self.kinds.walker {
                if let Some(c) = self.creature_target(&tcs, damage, memory) {
                    if max == 1 && !divided && !self.t.removal(memory, c, damage, false, false) {
                        return None;
                    }
                    add(&mut chosen, Target::Object(c), 0);
                    if divided {
                        let next = self.creature_target(&targets(&chosen), damage, memory);
                        let dump = next.is_some_and(|n| g.current_controller(n) == Some(p));
                        let assigned = if dump { damage } else { lethal(g, c) };
                        if let Some(last) = chosen.last_mut() {
                            last.1 = assigned.min(damage);
                        }
                        damage -= assigned;
                        if damage <= 0 {
                            break;
                        }
                    }
                    continue;
                }
            }
            let tcs = targets(&chosen);
            if self.enemy_legal() && chosen.len() < max {
                let next = g
                    .upcoming_turn_player()
                    .or_else(|| g.next_player_in_game_after(g.turn.active_player));
                let end = g.turn.step == Some(Step::End) && next == Some(p);
                let main2 = self.sorcery && g.turn.phase == Phase::NextMain;
                if (end || main2) && self.should_target_player(&tcs, damage, memory) {
                    add(&mut chosen, enemy, if divided { damage } else { 0 });
                    if divided {
                        break;
                    }
                }
            }
        }
        if chosen.len() < min || chosen.is_empty() {
            return None;
        }
        Some(chosen)
    }
}

// ComputerUtilCard.getBestPlaneswalkerAI keeps the first of the most
// expensive planeswalkers.
fn most_expensive_walker(g: &GameState, ids: &[ObjectId]) -> Option<ObjectId> {
    let mut best: Option<(i32, ObjectId)> = None;
    for &id in ids {
        if !walker(g, id) {
            continue;
        }
        let cost = g.object(id).map_or(0, mana_value);
        if best.is_none_or(|(v, _)| cost > v) {
            best = Some((cost, id));
        }
    }
    best.map(|(_, id)| id)
}

enum Shape {
    Single(i32),
    Divided(Value),
    Even(Value),
}

fn shape(effects: &[Effect]) -> Option<(Shape, ChooseSpec)> {
    fn find(e: &Effect, depth: u8) -> Option<(Shape, ChooseSpec)> {
        if depth > 8 {
            return None;
        }
        let e = cards::instruction(e);
        if let Some(d) = e.downcast_ref::<DealDamageEffect>() {
            return Some((
                Shape::Single(d.amount.constant_integer()? as i32),
                d.target.clone(),
            ));
        }
        if let Some(d) = e.downcast_ref::<DealDistributedDamageEffect>() {
            let amount = d.amount.unhinted().clone();
            return Some((
                match d.distribution {
                    Distribution::Chosen => Shape::Divided(amount),
                    Distribution::EvenRoundedDown => Shape::Even(amount),
                },
                d.target.clone(),
            ));
        }
        if let Some(t) = e.downcast_ref::<ironsmith::effects::TaggedEffect>() {
            return find(&t.effect, depth + 1);
        }
        None
    }
    let [one] = effects else { return None };
    find(one, 0)
}

// The effects of a resolution program, or of one mode of its modal choice.
fn branch(program: &ResolutionProgram, mode: Option<usize>) -> Option<Vec<Effect>> {
    let [segment] = program.segments.as_slice() else {
        return None;
    };
    let Some(i) = mode else {
        return Some(segment.default_effects.clone());
    };
    segment
        .default_effects
        .iter()
        .find_map(|e| Some(e.modal_effect_spec()?.modes.get(i)?.effects.clone()))
}

// Returns a score when DamageDealAi's own selection applies to this spell.
#[allow(clippy::too_many_arguments)]
pub(super) fn targeted(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    plan: &mut Plan,
    reqs: &[ironsmith::TargetRequirement],
    mode: Option<usize>,
    t: &timing::Timing,
    memory: &mut Memory,
) -> Option<i32> {
    let o = g.object(id)?;
    if o.zone == Zone::Battlefield {
        return None;
    }
    let [req] = reqs else { return None };
    if req.chooser.is_some() {
        return None;
    }
    let (shape, spec) = shape(&branch(program, mode)?)?;
    let kinds = kinds(&spec);
    let enemy = opponents(g, p)
        .filter(|q| req.legal_targets.contains(&Target::Player(q.id)))
        .min_by_key(|q| q.life)
        .map_or_else(|| weakest(g, p).id, |q| q.id);
    let sorcery = o.card_types.contains(&CardType::Sorcery);
    let burn = Burn {
        t,
        legal: &req.legal_targets,
        kinds,
        enemy,
        spell: mode.is_none(),
        sorcery,
    };
    let max = req.max_targets.unwrap_or(usize::MAX);
    match shape {
        // ChoiceBurn: a modal player-or-planeswalker burn goes to a player
        // only when shouldTgtP agrees and never considers planeswalkers.
        Shape::Single(n) if mode.is_some() => {
            if kinds.creature || !kinds.player {
                return None;
            }
            let _ = t.chain_roll(memory);
            if burn.should_target_player(&[], n, memory) {
                plan.prefer_player = Some(enemy);
                plan.announcement.targets = Some(vec![Target::Player(enemy)]);
                Some(if n >= g.players[enemy.index()].life {
                    40000
                } else {
                    550
                })
            } else {
                Some(0)
            }
        }
        Shape::Single(_) if mode.is_some() => None,
        Shape::Single(n) => {
            if !req.legal_targets.iter().any(|t| {
                matches!(*t, Target::Object(x) if walker(g, x)
                    && g.current_controller(x).is_some_and(|q| g.are_opponents(p, q)))
            }) {
                return None;
            }
            let mut reserve = 0;
            let bonus = t.chain_damage(memory, &req.legal_targets, &mut reserve);
            let chosen = burn.choose(n + bonus, req.min_targets, max, false, false, memory);
            finish(g, p, plan, chosen, None, memory, reserve, n)
        }
        Shape::Divided(ref amount) | Shape::Even(ref amount) => {
            let divided = matches!(shape, Shape::Divided(_));
            let amount = amount.clone();
            let damage = match &amount {
                Value::X => {
                    let x = choices::payable_x(g, p, id, 99, Some(memory))?;
                    let (chance, threshold) = memory.profile.settings().hold_x;
                    if memory.percent_roll() < chance {
                        // predictNextCombatsRemainingLife skips an opponent
                        // without potential attackers before any block draws.
                        let attackers = g.battlefield.iter().any(|&u| {
                            g.calculated_card_types(u).contains(&CardType::Creature)
                                && g.current_controller(u)
                                    .is_some_and(|q| g.are_opponents(p, q))
                        });
                        let in_danger = attackers && t.in_danger(memory);
                        if attackers {
                            let _after_blocks = memory.danger_threshold();
                        }
                        let lethal = kinds.player
                            && opponents(g, p)
                                .min_by_key(|q| q.life)
                                .is_some_and(|q| g.can_lose_game(q.id) && q.life <= x as i32);
                        if x < threshold
                            && g.turn.turn_number / 2 < threshold
                            && !in_danger
                            && !lethal
                        {
                            return Some(0);
                        }
                    }
                    plan.pay_x = Some(x);
                    x as i32
                }
                other => other.constant_integer()? as i32,
            };
            if damage <= 0 {
                return Some(0);
            }
            let _ = t.chain_roll(memory);
            let chosen = burn.choose(damage, req.min_targets, max, divided, !divided, memory);
            if let Some(list) = &chosen
                && matches!(amount, Value::X)
                && !divided
                && !list.iter().any(|(t, _)| matches!(t, Target::Player(_)))
            {
                // Pay only enough to kill the most fragile target.
                let need = list
                    .iter()
                    .filter_map(|(t, _)| match *t {
                        Target::Object(x) => Some(lethal(g, x)),
                        _ => None,
                    })
                    .fold(damage, i32::min);
                plan.pay_x = Some(need.max(0) as u32);
            }
            finish(g, p, plan, chosen, Some(divided), memory, 0, damage)
        }
    }
}

fn finish(
    g: &GameState,
    p: PlayerId,
    plan: &mut Plan,
    chosen: Option<Vec<(Target, i32)>>,
    divided: Option<bool>,
    memory: &mut Memory,
    reserve: usize,
    damage: i32,
) -> Option<i32> {
    let Some(chosen) = chosen else {
        return Some(0);
    };
    for _ in 0..reserve {
        memory.percent_roll();
    }
    let list: Vec<_> = chosen.iter().map(|(t, _)| *t).collect();
    if divided == Some(true) {
        plan.division = chosen.iter().map(|&(t, n)| (t, n.max(0) as u32)).collect();
    }
    plan.announcement.targets = Some(list.clone());
    let score = chosen
        .iter()
        .map(|&(t, n)| match t {
            Target::Player(who) if g.are_opponents(p, who) => {
                let hit = if divided == Some(true) { n } else { damage };
                if hit >= g.players[who.index()].life {
                    40000
                } else {
                    550
                }
            }
            Target::Object(id) => 250 + value(g, p, id),
            _ => 1,
        })
        .max()
        .unwrap_or(0);
    Some(score)
}

// "Whenever this is dealt damage, it deals that much damage to ...":
// Stuffy Doll, Boros Reckoner and Spitemare pass damage to a player or
// another target. Forge names these cards; the compiled trigger identifies
// them here. A creature that sends the damage back to its own controller
// (Jackal Pup) is not one of them.
pub(in crate::forge) fn reflects(o: &Object) -> bool {
    use ironsmith_core::trigger_model::TriggerKind;
    fn passes(e: &Effect, depth: u8) -> bool {
        let e = cards::instruction(e);
        if depth < 8
            && let Some(x) = e.downcast_ref::<ironsmith::effects::ExecuteWithSourceEffect>()
        {
            return passes(&x.effect, depth + 1);
        }
        e.downcast_ref::<DealDamageEffect>().is_some_and(|d| {
            matches!(
                d.amount.unhinted(),
                Value::EventValue(ironsmith_core::EventValueSpec::Amount)
            ) && !matches!(
                d.target.base(),
                ChooseSpec::Source
                    | ChooseSpec::SourceController
                    | ChooseSpec::SourceOwner
                    | ChooseSpec::Player(ironsmith::PlayerFilter::You)
                    | ChooseSpec::EachPlayer(ironsmith::PlayerFilter::You)
            )
        })
    }
    o.abilities.iter().any(|a| {
        let AbilityKind::Triggered(t) = &a.kind else {
            return false;
        };
        t.trigger.compiled_model().is_some_and(|model| {
            matches!(&model.kind, TriggerKind::IsDealtDamage { target, combat_only: false, .. }
            if match target.base() {
                ChooseSpec::Source => true,
                ChooseSpec::Object(f) => f.source,
                _ => false,
            })
        }) && t
            .effects
            .segments
            .iter()
            .flat_map(|s| &s.default_effects)
            .any(|e| passes(e, 0))
    })
}

// AILogic$ DmgAllCreaturesAndPlayers (Pestilence, Pyrohemia, Withering
// Wisps): exactly the sources with "At the beginning of the end step, if no
// creatures are on the battlefield, sacrifice this."
pub(in crate::forge) fn waits_for_end_step(o: &Object) -> bool {
    use ironsmith::{ConditionExpr as C, effects::ConditionalEffect};
    use ironsmith_core::trigger_model::TriggerKind;
    let empty = |c: &C| {
        matches!(c, C::ValueComparison {
            left,
            operator: ironsmith::effect::ValueComparisonOperator::Equal,
            right,
        } if right.constant_integer() == Some(0)
            && matches!(left.unhinted(), Value::Count(f)
                if f.card_types.as_slice() == [CardType::Creature]
                    && f.zone == Some(Zone::Battlefield)
                    && f.controller.is_none()))
    };
    let sacrifice = |e: &Effect| {
        let e = cards::instruction(e);
        e.downcast_ref::<ironsmith::effects::SacrificeTargetEffect>()
            .is_some_and(|s| matches!(s.target.base(), ChooseSpec::Source))
            || e.downcast_ref::<ironsmith::effects::SacrificeEffect>()
                .is_some_and(|s| s.filter.source)
    };
    o.abilities.iter().any(|a| {
        let AbilityKind::Triggered(t) = &a.kind else {
            return false;
        };
        let gated = t.intervening_if.as_ref().is_some_and(empty);
        t.trigger
            .compiled_model()
            .is_some_and(|m| matches!(m.kind, TriggerKind::BeginningOfEndStep { .. }))
            && t.effects
                .segments
                .iter()
                .flat_map(|s| &s.default_effects)
                .any(|e| {
                    gated && sacrifice(e)
                        || cards::instruction(e)
                            .downcast_ref::<ConditionalEffect>()
                            .is_some_and(|c| empty(&c.condition) && c.if_true.iter().any(sacrifice))
                })
    })
}

// Cost.isReusuableResource: mana and tapping the source.
fn reusable(act: &ironsmith::ability::ActivatedAbility) -> bool {
    act.mana_cost
        .costs()
        .iter()
        .all(|c| c.is_mana_cost() || c.requires_tap())
}

fn opponent_end_step(g: &GameState, p: PlayerId) -> bool {
    let next = g
        .upcoming_turn_player()
        .or_else(|| g.next_player_in_game_after(g.turn.active_player));
    g.turn.step == Some(Step::End) && next == Some(p)
}

// Activated damage without targets: DamageAllAi for damage to each
// creature and player, and DamageDealAi.damageChooseNontargeted for an
// ability that damages its own source.
pub(super) fn activation(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    act: &ironsmith::ability::ActivatedAbility,
    t: &timing::Timing,
    memory: &mut Memory,
) -> Option<i32> {
    if act.is_loyalty_ability {
        return None;
    }
    let effects = branch(program, None)?;
    let [one] = effects.as_slice() else {
        return None;
    };
    let e = cards::instruction(one);
    if let Some(d) = e.downcast_ref::<ironsmith_core::DealDamageToRecipientsEffect>() {
        let damage = d.amount.constant_integer()? as i32;
        let mut creatures = None;
        let (mut players, mut opponents_only) = (false, false);
        for r in &d.recipients {
            match r.base() {
                ChooseSpec::All(f) if f.card_types.as_slice() == [CardType::Creature] => {
                    creatures = Some(r.clone())
                }
                ChooseSpec::EachPlayer(ironsmith::PlayerFilter::Any) => players = true,
                ChooseSpec::EachPlayer(ironsmith::PlayerFilter::Opponent) => opponents_only = true,
                _ => return None,
            }
        }
        return Some(mass(
            g,
            p,
            id,
            creatures?,
            damage,
            players,
            opponents_only,
            act,
            memory,
        ));
    }
    let d = e.downcast_ref::<DealDamageEffect>()?;
    if !matches!(d.target.base(), ChooseSpec::Source) {
        return None;
    }
    let damage = d.amount.constant_integer()? as i32;
    if damage <= 0 {
        return Some(0);
    }
    let _ = t.chain_roll(memory);
    let o = g.object(id)?;
    let ours = g.current_controller(id) == Some(p);
    let mut urgent = false;
    if !g.object_has_static_ability_id(id, Key::Indestructible) && lethal(g, id) <= damage {
        if ours {
            return Some(0);
        }
        urgent = true;
    }
    // DamageDealAi treats damage to its own Stuffy Doll as positive.
    let positive = !ours ^ reflects(o);
    if !positive || !urgent && !(reusable(act) && opponent_end_step(g, p)) {
        return Some(0);
    }
    Some(600)
}

#[allow(clippy::too_many_arguments)]
fn mass(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    creatures: ChooseSpec,
    damage: i32,
    players: bool,
    opponents_only: bool,
    act: &ironsmith::ability::ActivatedAbility,
    memory: &mut Memory,
) -> i32 {
    use ironsmith::effects::{EffectContext, helpers::resolve_objects_from_spec};
    if !g.stack.is_empty() {
        return 0;
    }
    let me = g.players[p.index()].life;
    // determineOppToKill
    for d in 1..=damage {
        if players && me <= d {
            break;
        }
        if (players || opponents_only)
            && opponents(g, p).any(|q| g.can_lose_life(q.id) && q.life <= d)
        {
            return 1000;
        }
    }
    let mut decisions = ironsmith::decision::SelectFirstDecisionMaker;
    let context = EffectContext::new(id, p, &mut decisions);
    let Ok(hit) = resolve_objects_from_spec(g, &creatures, &context) else {
        return 0;
    };
    let foe = weakest(g, p);
    let killed = |who: PlayerId| -> i32 {
        hit.iter()
            .copied()
            .filter(|&u| {
                g.current_controller(u) == Some(who)
                    && !g.object_has_static_ability_id(u, Key::Indestructible)
                    && lethal(g, u) <= damage
            })
            .map(|u| body(g, u).value)
            .sum()
    };
    let mine_lost = hit.iter().any(|&u| {
        g.current_controller(u) == Some(p)
            && !g.object_has_static_ability_id(u, Key::Indestructible)
            && lethal(g, u) <= damage
    });
    if players && me <= damage {
        return 0;
    }
    let min_gain = if reusable(act) {
        if !mine_lost {
            // DmgAllCreaturesAndPlayers waits for any opponent's end step;
            // other repeatable sources that also hit every player check the
            // race in any phase.
            let ready = !g.object(id).is_some_and(waits_for_end_step)
                || g.turn.step == Some(Step::End) && g.turn.active_player != p;
            if players && damage > 0 && ready {
                let rounds = (foe.life + damage - 1) / damage;
                if me > damage * rounds && (foe.life < 10 || foe.life <= 2 * damage) {
                    return 600;
                }
            }
            10
        } else {
            100
        }
    } else {
        200
    };
    let _ = memory;
    if killed(foe.id) - killed(p) - min_gain > 0 {
        600
    } else {
        0
    }
}
