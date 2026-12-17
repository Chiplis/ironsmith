// SPDX-License-Identifier: GPL-3.0-or-later
//! PumpAi and PumpAiBase for targeted pumps and curses. The shapes come
//! from compiled instructions: a keyword restriction on the target, a
//! negative toughness modification, or a power boost lasting while the source
//! stays tapped. See NOTICE.md.
use super::*;
use ironsmith::effect::Restriction as R;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Curse {
    Attack,
    Block,
    AttackOrBlock,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shape {
    // KW$ curses: "can't attack", "can't block" and detain. The flag
    // marks the UntilYourNextTurn duration.
    Keyword(Curse, bool),
    // IsCurse with NumDef$ -X.
    Shrink(i32),
    // AILogic$ ContinuousBonus chooses our creature with the greatest
    // power. The value is the toughness change.
    Highest(i32),
}

fn restriction(e: &Effect) -> Option<(Curse, bool)> {
    let cant = e.downcast_ref::<ironsmith_core::CantEffect>()?;
    let next = matches!(
        cant.duration,
        ironsmith::Until::YourNextTurn | ironsmith::Until::YourNextTurnEnd
    );
    let (kind, filter) = match &cant.restriction {
        R::Attack(f) => (Curse::Attack, f),
        R::Block(f) => (Curse::Block, f),
        R::AttackOrBlock(f) => (Curse::AttackOrBlock, f),
        _ => return None,
    };
    (!filter.tagged_constraints.is_empty()).then_some((kind, next))
}

// A continuous boost that lasts while the source remains tapped is
// Zelyon Sword's ContinuousBonus. HighestPower (Wall of Reverence) is a
// triggered ability and is not chosen here: a spell that only reads the
// target's power (Soul's Grace) has no AILogic and stays an ordinary pump.
fn highest(e: &Effect) -> Option<i32> {
    use ironsmith::effects::continuous::{ApplyContinuousEffect, RuntimeModification as M};
    if let Some(x) = e.downcast_ref::<ApplyContinuousEffect>()
        && x.until == ironsmith::Until::SourceUntaps
        && let [M::ModifyPowerToughness { toughness, .. }] = x.runtime_modifications.as_slice()
    {
        return Some(toughness.constant_integer().unwrap_or(0) as i32);
    }
    None
}

fn shape(program: &ResolutionProgram, plan: &Plan) -> Option<Shape> {
    let effects: Vec<_> = program
        .segments
        .iter()
        .flat_map(|s| &s.default_effects)
        .map(cards::instruction)
        .collect();
    let rest = match effects.as_slice() {
        [first, rest @ ..] if first.0.effect_kind() == K::TargetOnlyEffect => rest,
        all => all,
    };
    match rest {
        [one] if one.0.effect_kind() == K::DetainEffect => {
            Some(Shape::Keyword(Curse::AttackOrBlock, true))
        }
        [one] => {
            if let Some((kind, next)) = restriction(one) {
                return Some(Shape::Keyword(kind, next));
            }
            if let Some(toughness) = highest(one) {
                return Some(Shape::Highest(toughness));
            }
            match (plan.primary, plan.kind, plan.boost) {
                (
                    Role::Shrink,
                    Some(K::ApplyContinuousEffect | K::ModifyPowerToughnessEffect),
                    Some((_, t)),
                ) if t < 0 => Some(Shape::Shrink(t)),
                _ => None,
            }
        }
        _ => None,
    }
}

// PhaseType.isAfter(COMBAT_DECLARE_BLOCKERS)
fn after_blocks(g: &GameState) -> bool {
    matches!(g.turn.phase, Phase::NextMain | Phase::Ending)
        || matches!(g.turn.step, Some(Step::CombatDamage | Step::EndCombat))
}

fn after_attacks(g: &GameState) -> bool {
    after_blocks(g) || g.turn.step == Some(Step::DeclareBlockers)
}

fn before_main1(g: &GameState) -> bool {
    g.turn.phase == Phase::Beginning
}

fn creature(g: &GameState, id: ObjectId) -> bool {
    g.calculated_card_types(id).contains(&CardType::Creature)
}

fn attacking(g: &GameState, id: ObjectId) -> bool {
    g.combat
        .as_ref()
        .is_some_and(|c| c.attackers.iter().any(|a| a.creature == id))
}

// CombatUtil.canAttack. A declared attacker still counts as able.
fn can_attack(g: &GameState, id: ObjectId) -> bool {
    let Some(o) = g.object(id) else { return false };
    creature(g, id)
        && (attacking(g, id) || !g.is_tapped(id))
        && g.can_attack(id)
        && !o.has_static_ability_id(Key::Defender)
        && !o.has_static_ability_id(Key::CantAttack)
        && (!g.is_summoning_sick(id) || o.has_static_ability_id(Key::Haste))
}

// CombatUtil.canBlock(attacker, blocker) without a combat.
fn can_block(g: &GameState, attacker: ObjectId, blocker: ObjectId, next_turn: bool) -> bool {
    (next_turn || !g.is_tapped(blocker))
        && g.object(blocker)
            .is_some_and(|o| !o.has_static_ability_id(Key::CantBlock))
        && combat::legal_block(g, attacker, blocker)
}

// PumpAiBase.isUsefulCurseKeyword
fn useful_curse(
    g: &GameState,
    p: PlayerId,
    source: ObjectId,
    card: ObjectId,
    kind: Curse,
    next: bool,
) -> bool {
    let Some(o) = g.object(card) else {
        return false;
    };
    let own = g.turn.active_player == p;
    let controller = g.controller_of(o);
    let damage = evaluate::combat_power(g, card) > 0;
    let tapped_source = g
        .object(source)
        .is_some_and(|s| s.zone == Zone::Battlefield);
    let blocks_ours = |defender_only: bool| {
        g.battlefield.iter().any(|&a| {
            g.current_controller(a) == Some(p)
                && creature(g, a)
                && !(a == source && tapped_source && !attacking(g, a))
                && (attacking(g, a)
                    && (!defender_only
                        || g.combat.as_ref().is_some_and(|c| {
                            c.attackers.iter().any(|x| {
                                x.creature == a
                                    && x.target
                                        == ironsmith::combat_state::AttackTarget::Player(controller)
                            })
                        }))
                    || can_attack(g, a))
                && can_block(g, a, card, false)
        })
    };
    match kind {
        Curse::Attack if o.has_static_ability_id(Key::CantAttack) => false,
        Curse::Block if o.has_static_ability_id(Key::CantBlock) => false,
        Curse::Attack => {
            g.turn.active_player == controller && can_attack(g, card) && damage && !after_attacks(g)
        }
        Curse::AttackOrBlock if next => {
            can_attack(g, card) || !o.has_static_ability_id(Key::CantBlock) && creature(g, card)
        }
        Curse::AttackOrBlock if !own => damage && !after_attacks(g) && can_attack(g, card),
        Curse::AttackOrBlock => !after_blocks(g) && !before_main1(g) && blocks_ours(false),
        Curse::Block => own && !after_blocks(g) && !before_main1(g) && blocks_ours(true),
    }
}

// ComputerUtilCard.prioritizeCreaturesWorthRemovingNow for a temporary
// restriction: only untapped creatures that none of ours could block.
fn worth_removing_now(
    g: &GameState,
    p: PlayerId,
    list: Vec<ObjectId>,
    profile: Profile,
) -> Vec<ObjectId> {
    let Some((limit, only_danger)) = profile.settings().priority_removal else {
        return list;
    };
    let list: Vec<_> = list.into_iter().filter(|&id| !g.is_tapped(id)).collect();
    let life = g.players[p.index()].life;
    let ours: Vec<_> = g
        .battlefield
        .iter()
        .copied()
        .filter(|&b| g.current_controller(b) == Some(p) && creature(g, b))
        .collect();
    let priority: Vec<_> = list
        .iter()
        .copied()
        .filter(|&atk| {
            let useless = g.object(atk).is_some_and(|o| {
                o.has_static_ability_id(Key::CantAttack) && o.has_static_ability_id(Key::CantBlock)
            });
            !useless
                && !ours.iter().any(|&b| can_block(g, atk, b, true))
                && (!only_danger || body(g, atk).damage() >= life.saturating_sub(5))
        })
        .collect();
    if !priority.is_empty() && priority.len() <= limit {
        priority
    } else {
        list
    }
}

// ComputerUtilCard.getBestCreatureAI keeps the first of equal values.
fn best(g: &GameState, list: &[ObjectId]) -> Option<ObjectId> {
    let mut top: Option<(i32, ObjectId)> = None;
    for &id in list {
        let v = body(g, id).value;
        if top.is_none_or(|(b, _)| v > b) {
            top = Some((v, id));
        }
    }
    top.map(|(_, id)| id)
}

/// PumpAi.pumpTgtAI for a single target: keyword curses, -X/-X curses and the
/// ContinuousBonus highest power selection. Returns None for other pumps, which keep the
/// ordinary trick and rescue analysis.
pub(super) fn targeted(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    plan: &mut Plan,
    targets: &[Target],
    instant: bool,
    memory: &mut Memory,
) -> Option<i32> {
    if !g.stack.is_empty()
        || plan.mass
        || !plan.modes.is_empty()
        || !targets.iter().all(|t| matches!(t, Target::Object(_)))
    {
        return None;
    }
    let shape = shape(program, plan)?;
    // Legal targets in battlefield order, as CardLists keeps them.
    let legal: Vec<ObjectId> = g
        .battlefield
        .iter()
        .copied()
        .filter(|&b| targets.contains(&Target::Object(b)))
        .collect();
    let next = matches!(shape, Shape::Keyword(_, true));
    if after_blocks(g) && !matches!(shape, Shape::Shrink(_)) && !next {
        return Some(0);
    }
    let theirs = |b: ObjectId| {
        g.current_controller(b)
            .is_some_and(|q| g.are_opponents(p, q))
    };
    let target = match shape {
        Shape::Highest(toughness) => {
            let mut list: Vec<_> = legal
                .iter()
                .copied()
                .filter(|&b| creature(g, b) && g.current_controller(b) == Some(p))
                .filter(|&b| g.calculated_toughness(b).unwrap_or(0) + toughness > 0)
                .collect();
            list.sort_by_key(|&b| std::cmp::Reverse(evaluate::combat_power(g, b)));
            list.first().copied()
        }
        Shape::Keyword(kind, next) => {
            let mut list: Vec<_> = legal.iter().copied().filter(|&b| theirs(b)).collect();
            if kind != Curse::Block && list.iter().all(|&b| creature(g, b)) {
                list = worth_removing_now(g, p, list, memory.profile);
            }
            list.retain(|&b| useful_curse(g, p, id, b, kind, next));
            best(g, &list)
        }
        Shape::Shrink(toughness) => {
            let list: Vec<_> = legal
                .iter()
                .copied()
                .filter(|&b| theirs(b) && creature(g, b))
                .filter(|&b| {
                    let t = g.calculated_toughness(b).unwrap_or(0);
                    let left = t - g.damage_on(b).min(10_000) as i32;
                    t <= -toughness
                        || left <= -toughness
                            && !g.object_has_static_ability_id(b, Key::Indestructible)
                })
                .collect();
            let chosen = best(g, &list);
            if let Some(c) = chosen
                && !(timing::Timing { g, p, id, instant })
                    .removal(memory, c, -toughness, false, false)
            {
                return Some(0);
            }
            chosen
        }
    };
    let Some(target) = target else { return Some(0) };
    plan.announcement.targets = Some(vec![Target::Object(target)]);
    Some(match shape {
        Shape::Shrink(_) => 250 + value(g, p, target),
        _ => 450,
    })
}

/// PayX: PumpAi pays the maximum X for +X/+X before checking targets.
/// Returns false when no X can be paid.
pub(super) fn size_x(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    plan: &mut Plan,
    memory: &mut Memory,
) -> bool {
    use ironsmith::effects::continuous::{ApplyContinuousEffect, RuntimeModification as M};
    let mut axes = None;
    for e in program.segments.iter().flat_map(|s| &s.default_effects) {
        let e = cards::instruction(e);
        if let Some(x) = e.downcast_ref::<ApplyContinuousEffect>()
            && let [M::ModifyPowerToughness { power, toughness }] =
                x.runtime_modifications.as_slice()
        {
            let is_x = |v: &ironsmith::Value| matches!(v.unhinted(), ironsmith::Value::X);
            if is_x(power) || is_x(toughness) {
                axes = Some((
                    is_x(power)
                        .then_some(0)
                        .or(power.constant_integer().map(|n| n as i32)),
                    is_x(toughness)
                        .then_some(0)
                        .or(toughness.constant_integer().map(|n| n as i32)),
                    is_x(power),
                    is_x(toughness),
                ));
            }
        }
    }
    let Some((power, toughness, px, tx)) = axes else {
        return true;
    };
    let Some(x) = payable_x(g, p, id, 99, Some(memory)) else {
        return true;
    };
    if x == 0 {
        return false;
    }
    let n = x.min(10_000) as i32;
    plan.pay_x = Some(x);
    plan.boost = Some((
        if px { n } else { power.unwrap_or(0) },
        if tx { n } else { toughness.unwrap_or(0) },
    ));
    true
}
