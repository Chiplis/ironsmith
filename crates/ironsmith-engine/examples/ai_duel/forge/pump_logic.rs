// SPDX-License-Identifier: GPL-3.0-or-later
//! PumpAi card logics recognized from compiled effects: SwitchPT, the
//! MoveCounter logic of CountersPutAi (Spikes), Main1IfAble, PumpForTrample,
//! SameName and the SacOneEach targets of an attack trigger. ReplaySpell
//! lives in play.rs and UntapCombatTrick in pump_all.rs. See NOTICE.md.
use super::*;
use ironsmith::continuous::EffectTarget;
use ironsmith::effects::ExileEffect;
use ironsmith::effects::continuous::ApplyContinuousEffect;
use ironsmith::{Modification, TaggedOpbjectRelation};
use ironsmith_core::{OptionalCostKind, value_model::Condition};

const PLAY: i32 = 600;

fn walk(e: &Effect, depth: u8, f: &mut dyn FnMut(&Effect)) {
    if depth >= 32 {
        return;
    }
    let e = cards::instruction(e);
    f(e);
    e.visit_child_effects(&mut |child| walk(child, depth + 1, f));
}

fn each(program: &ResolutionProgram, f: &mut dyn FnMut(&Effect)) {
    for segment in &program.segments {
        for e in &segment.default_effects {
            walk(e, 0, f);
        }
        for branch in &segment.self_replacements {
            for e in &branch.replacement_effects {
                walk(e, 0, f);
            }
        }
    }
}

fn creature(g: &GameState, id: ObjectId) -> bool {
    g.calculated_card_types(id).contains(&CardType::Creature)
}

/// The dispatch for the logics decided when the spell or ability is
/// considered. None leaves the program to the other handlers.
#[allow(clippy::too_many_arguments)]
pub(super) fn score(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    act: Option<&ironsmith::ability::ActivatedAbility>,
    plan: &mut Plan,
    memory: &mut Memory,
) -> Option<i32> {
    if let Some(act) = act {
        if switches(program) {
            return Some(switch_pt(g, p, id, plan));
        }
        if let Some(user) = move_counter(g, id, act) {
            return Some(spike(g, p, id, act, user, plan, memory));
        }
        if let Some(effect) = mass_trample(program, plan) {
            return Some(trample(g, p, id, &effect, plan, memory));
        }
        return None;
    }
    if same_name(program) {
        return Some(declaration(g, p, id, program, plan));
    }
    if main1_if_able(program) {
        return main1(g, p, id, program, plan, memory);
    }
    None
}

// ---- SwitchPT ----------------------------------------------------------

// "Switch this creature's power and toughness until end of turn."
fn switches(program: &ResolutionProgram) -> bool {
    let mut found = false;
    each(program, &mut |e| {
        found |= e.downcast_ref::<ApplyContinuousEffect>().is_some_and(|x| {
            matches!(x.target, EffectTarget::Source)
                && x.modification == Some(Modification::SwitchPowerToughness)
        });
    });
    found
}

fn activated_this_turn(
    g: &GameState,
    id: ObjectId,
    test: impl Fn(&ironsmith::ability::ActivatedAbility) -> bool,
) -> bool {
    g.current_abilities(id).is_some_and(|abilities| {
        abilities.iter().enumerate().any(|(i, a)| {
            matches!(&a.kind, AbilityKind::Activated(act) if test(act))
                && g.ability_activated_this_turn(id, i)
        })
    })
}

// PumpAi.checkAiLogic and checkPhaseRestrictions for SwitchPT, then the
// untargeted keyword path of checkApiLogic: the hidden switch keyword is
// always a useful keyword, so the switch is used whenever the phase
// allows it, except in our beginning of combat and declare attackers
// steps, where the switched creature has to attack. With a spell on
// the stack checkApiLogic asks canPumpAgainstRemoval instead.
fn switch_pt(g: &GameState, p: PlayerId, id: ObjectId, plan: &Plan) -> i32 {
    if activated_this_turn(g, id, |a| switches(&a.effects)) {
        return 0;
    }
    let Some(combat) = &g.combat else { return 0 };
    if g.turn.phase != Phase::Combat
        || matches!(
            g.turn.step,
            Some(Step::CombatDamage | Step::EndCombat) | None
        )
    {
        return 0;
    }
    if !g.stack.is_empty() {
        // canPumpAgainstRemoval for the untargeted Defined$ Self switch:
        // the switch has no NumDef and grants no saving keyword, so the
        // threatened creature is never predicted to be saved.
        return if threat::saves(g, id, plan) { PLAY } else { 0 };
    }
    let own = g.turn.active_player == p;
    if own
        && matches!(
            g.turn.step,
            Some(Step::BeginCombat | Step::DeclareAttackers)
        )
    {
        // doesSpecifiedCreatureAttackAI on the switched copy, approximated
        // by an attacking creature or a switch that raises its power.
        let attacking = combat.attackers.iter().any(|a| a.creature == id);
        let power = g.calculated_power(id).unwrap_or(0);
        let toughness = g.calculated_toughness(id).unwrap_or(0);
        if !(attacking || toughness > power && g.can_attack(id) && !g.is_tapped(id)) {
            return 0;
        }
    }
    PLAY
}

// ---- MoveCounter (CountersPutAi.doMoveCounterLogic) --------------------

fn removes_counter(a: &ironsmith::ability::ActivatedAbility) -> bool {
    costs::components(a.mana_cost.costs()).iter().any(|x| {
        matches!(
            x,
            costs::Part::RemoveCounter(ironsmith::object::CounterType::PlusOnePlusOne, _)
        )
    })
}

// An ability that removes a +1/+1 counter from its source to put one on
// target creature.
fn moves(a: &ironsmith::ability::ActivatedAbility) -> bool {
    use ironsmith::{effects::PutCountersEffect, object::CounterType};
    if !removes_counter(a) {
        return false;
    }
    let mut puts = false;
    each(&a.effects, &mut |e| {
        puts |= e
            .downcast_ref::<PutCountersEffect>()
            .is_some_and(|x| x.counter_type == CounterType::PlusOnePlusOne && x.target.is_target());
    });
    puts
}

// Some(true) when another ability of the source also spends +1/+1
// counters (AILogic$ MoveCounter.IsCounterUser).
fn move_counter(
    g: &GameState,
    id: ObjectId,
    act: &ironsmith::ability::ActivatedAbility,
) -> Option<bool> {
    if !moves(act) {
        return None;
    }
    let users = g
        .current_abilities(id)?
        .iter()
        .filter(|a| matches!(&a.kind, AbilityKind::Activated(a) if removes_counter(a)))
        .count();
    Some(users > 1)
}

// CreatureEvaluator.evaluateCreature(card, false, false).
fn value_without_stats(g: &GameState, id: ObjectId) -> i32 {
    let b = body(g, id);
    let cmc = g.object(id).map_or(0, |o| mana_value(o) as i32);
    let toughness = g.calculated_toughness(id).unwrap_or(0);
    b.value - 15 * evaluate::combat_power(g, id) - 10 * toughness - 5 * cmc
}

// ComputerUtilCombat.willKillAtLeastOne, approximated by the creatures
// that the destruction predictions say die in this combat.
fn kills_one(g: &GameState, id: ObjectId) -> bool {
    let Some(c) = &g.combat else { return false };
    if let Some(blockers) = c.blockers.get(&id) {
        return blockers
            .iter()
            .any(|&b| combat_predict::blocker_would_be_destroyed(g, b));
    }
    c.blockers
        .iter()
        .any(|(&a, list)| list.contains(&id) && combat_predict::attacker_would_be_destroyed(g, a))
}

fn endangered(g: &GameState, id: ObjectId, cushion: bool) -> bool {
    if threat::on_board(g, id, Role::Other) {
        return true;
    }
    let Some(c) = &g.combat else { return false };
    let blocked = c.blocked_attackers.contains(&id);
    let blocking = c.blockers.values().any(|list| list.contains(&id));
    let survives = cushion && kills_one(g, id);
    blocked && combat_predict::attacker_would_be_destroyed(g, id) && !survives
        || blocking && combat_predict::blocker_would_be_destroyed(g, id) && !survives
}

fn spike(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    act: &ironsmith::ability::ActivatedAbility,
    user: bool,
    plan: &mut Plan,
    memory: &mut Memory,
) -> i32 {
    if activated_this_turn(g, id, moves) {
        return 0;
    }
    let diff = if user { 450 } else { 1 };
    let threatened = endangered(g, id, true);
    let next = g
        .turn_store
        .extra_turns
        .last()
        .copied()
        .or_else(|| g.next_player_in_game_after(g.turn.active_player));
    if !(threatened || g.turn.step == Some(Step::End) && next == Some(p)) {
        return 0;
    }
    let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
        g,
        &act.effects,
        p,
        Some(id),
        None,
    );
    let [req] = reqs.as_slice() else { return 0 };
    let source = value_without_stats(g, id);
    let targets: Vec<_> = req
        .legal_targets
        .iter()
        .filter_map(|t| match *t {
            Target::Object(c) => Some(c),
            _ => None,
        })
        .filter(|&c| {
            c != id
                && g.current_controller(c) == Some(p)
                && creature(g, c)
                && !endangered(g, c, false)
                && (threatened || value_without_stats(g, c) > source + diff)
        })
        .collect();
    let Some(best) = evaluate::best(g, &targets, memory) else {
        return 0;
    };
    plan.announcement.targets = Some(vec![Target::Object(best)]);
    PLAY
}

// ---- PumpForTrample ----------------------------------------------------

// "All creatures gain trample [and haste] until end of turn": a keyword
// grant including trample on every creature, without a power change.
fn mass_trample(program: &ResolutionProgram, plan: &Plan) -> Option<ApplyContinuousEffect> {
    if plan.boost.is_some() {
        return None;
    }
    let mut found = None;
    let mut other = false;
    each(program, &mut |e| {
        let Some(x) = e.downcast_ref::<ApplyContinuousEffect>() else {
            return;
        };
        let EffectTarget::Filter(filter) = &x.target else {
            other = true;
            return;
        };
        let grants: Vec<_> = x
            .modification
            .iter()
            .chain(&x.additional_modifications)
            .collect();
        let trample = grants
            .iter()
            .any(|m| matches!(m, Modification::AddAbility(a) if a.id() == Key::Trample));
        let keywords = grants
            .iter()
            .all(|m| matches!(m, Modification::AddAbility(_)));
        if trample
            && keywords
            && filter.controller.is_none()
            && filter.card_types == [CardType::Creature]
        {
            found = Some(x.clone());
        } else {
            other = true;
        }
    });
    found.filter(|_| !other)
}

fn grants_haste(effect: &ApplyContinuousEffect) -> bool {
    effect
        .modification
        .iter()
        .chain(&effect.additional_modifications)
        .any(|m| matches!(m, Modification::AddAbility(a) if a.id() == Key::Haste))
}

fn attacking(g: &GameState, id: ObjectId) -> bool {
    g.combat
        .as_ref()
        .is_some_and(|c| c.attackers.iter().any(|a| a.creature == id))
}

fn ready(g: &GameState, p: PlayerId) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&id| {
            g.current_controller(id) == Some(p)
                && creature(g, id)
                && !g.is_tapped(id)
                && g.can_attack(id)
                && !g.object_has_static_ability_id(id, Key::Defender)
                && !g.object_has_static_ability_id(id, Key::CantAttack)
                && (!g.is_summoning_sick(id) || g.object_has_static_ability_id(id, Key::Haste))
        })
        .collect()
}

fn declared(
    g: &GameState,
    p: PlayerId,
    options: &[ObjectId],
    memory: &mut Memory,
) -> Vec<ObjectId> {
    let Some(foe) = multiplayer::preferred(g, p, true, memory) else {
        return vec![];
    };
    let ctx = AttackersContext::new(
        p,
        options
            .iter()
            .map(|&creature| AttackerOptionContext {
                creature,
                creature_name: String::new(),
                must_attack: false,
                valid_targets: vec![ironsmith::combat_state::AttackTarget::Player(foe)],
            })
            .collect(),
    );
    combat::declare(g, &ctx, foe, None, memory)
        .into_iter()
        .map(|d| d.creature)
        .collect()
}

// AiController.getPredictedCombat, shared within the priority decision.
fn predicted(g: &GameState, p: PlayerId, c: ObjectId, memory: &mut Memory) -> bool {
    if memory.predicted_attack.is_empty() {
        let ready = ready(g, p);
        let attacking = declared(g, p, &ready, memory);
        memory.predicted_attack.extend(
            ready
                .into_iter()
                .map(|card| (card, attacking.contains(&card))),
        );
    }
    memory
        .predicted_attack
        .iter()
        .any(|&(card, attacks)| card == c && attacks)
}

fn specified_attacks(trial: &GameState, p: PlayerId, c: ObjectId, memory: &mut Memory) -> bool {
    ready(trial, p).contains(&c) && declared(trial, p, &[c], memory).contains(&c)
}

fn blockable(g: &GameState, foe: PlayerId, c: ObjectId) -> bool {
    let Some(attacker) = g.object(c) else {
        return false;
    };
    g.battlefield.iter().any(|&b| {
        g.current_controller(b) == Some(foe)
            && creature(g, b)
            && !g.is_tapped(b)
            && g.can_block(b)
            && g.object(b)
                .is_some_and(|o| ironsmith::rules::combat::can_block(attacker, o, g))
    })
}

// ComputerUtilCard.getPumpedCreature: the grant applies to c alone.
fn pumped(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    c: ObjectId,
    effect: &ApplyContinuousEffect,
) -> GameState {
    let mut trial = g.clone();
    let mut one = effect.clone();
    one.target = EffectTarget::Specific(c);
    let mut chooser = ironsmith::decision::SelectFirstDecisionMaker;
    let mut ctx = EffectContext::new(id, p, &mut chooser);
    let _ = ironsmith::effects::execute_effect(&mut trial, &Effect::new(one), &mut ctx);
    trial
}

fn damage_to_kill(g: &GameState, id: ObjectId) -> i32 {
    g.calculated_toughness(id).unwrap_or(0) - g.damage_on(id).min(10_000) as i32
}

// PumpAllAi.checkApiLogic with ComputerUtilCard.shouldPumpCard for a
// keyword grant of trample (and haste). AILogic$ PumpForTrample accepts
// any increase of the damage dealt through blockers.
fn trample(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    effect: &ApplyContinuousEffect,
    plan: &Plan,
    memory: &mut Memory,
) -> i32 {
    let ours: Vec<_> = g
        .battlefield
        .iter()
        .copied()
        .filter(|&c| g.current_controller(c) == Some(p) && creature(g, c))
        .collect();
    if !g.stack.is_empty() {
        // pumpAgainstRemoval: a keyword grant saves nothing on its own.
        return if ours.iter().any(|&c| threat::saves(g, c, plan)) {
            PLAY
        } else {
            0
        };
    }
    for &c in &ours {
        if should_trample(g, p, id, c, effect, plan, memory) {
            return PLAY;
        }
    }
    0
}

fn should_trample(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    c: ObjectId,
    effect: &ApplyContinuousEffect,
    plan: &Plan,
    memory: &mut Memory,
) -> bool {
    if g.calculated_toughness(c).unwrap_or(0) <= 0 {
        return false;
    }
    let own = g.turn.active_player == p;
    let step = g.turn.step.filter(|_| g.turn.phase == Phase::Combat);
    let before = matches!(g.turn.phase, Phase::Beginning | Phase::FirstMain)
        || step == Some(Step::BeginCombat);
    let mut grant = plan.clone();
    grant.grant = Some(Key::Trample);
    if own && before {
        let foe = weakest(g, p);
        let (foe, life) = (foe.id, foe.life);
        let mut chance = 0.0;
        if life > 0 {
            let trial = pumped(g, p, id, c, effect);
            let damage = body(&trial, c).damage() as f32 / life as f32;
            // 1. Become an attacker.
            if !predicted(g, p, c, memory) && specified_attacks(&trial, p, c, memory) {
                chance += if blockable(&trial, foe, c) {
                    damage
                } else {
                    2.0 * damage
                };
            }
            // 2. Haste for a summoning sick creature.
            if grants_haste(effect) && g.is_summoning_sick(c) && !g.is_tapped(c) {
                let tapper = g.current_abilities(c).is_some_and(|abilities| {
                    abilities.iter().any(|a| {
                        matches!(&a.kind, AbilityKind::Activated(act)
                            if costs::components(act.mana_cost.costs())
                                .iter()
                                .any(|x| matches!(x, costs::Part::Tap)))
                    })
                });
                if tapper {
                    chance += 0.5;
                }
                if specified_attacks(&trial, p, c, memory) {
                    chance += 0.5 + 0.5 * damage;
                }
            }
            // 3. Evasion: trample never removes a blocker.
            if blockable(g, foe, c)
                && !blockable(&trial, foe, c)
                && specified_attacks(&trial, p, c, memory)
            {
                chance += 0.5 * damage;
            }
        }
        return trick::consider(memory, &grant, chance);
    }
    if step == Some(Step::DeclareBlockers) {
        if let Some(combat) = &g.combat
            && attacking(g, c)
            && combat.blocked_attackers.contains(&c)
            && !body(g, c).trample
        {
            let through = body(g, c).damage()
                - combat
                    .blockers
                    .get(&c)
                    .into_iter()
                    .flatten()
                    .map(|&b| damage_to_kill(g, b))
                    .sum::<i32>();
            if through > 0 {
                return true;
            }
        }
        return trick::after_blocks(g, p, c, &grant, memory);
    }
    trick::consider(memory, &grant, 0.0)
}

// ---- SameName (Declaration in Stone) ------------------------------------

// Exile target creature and every other creature with its name.
fn same_name(program: &ResolutionProgram) -> bool {
    let (mut target, mut named) = (false, false);
    each(program, &mut |e| {
        let Some(x) = e.downcast_ref::<ExileEffect>() else {
            return;
        };
        if x.spec.is_target() {
            target = true;
        } else if let ChooseSpec::All(f) = x.spec.base() {
            named |= f
                .tagged_constraints
                .iter()
                .any(|t| t.relation == TaggedOpbjectRelation::SameNameAsTagged);
        }
    });
    target && named
}

// PumpAi.doSameNameLogic: the opposing name with the greatest summed
// creature value, then the first targetable creature with that name.
// It is reached through pumpTgtAI, which refuses a cast spell after the
// declare blockers step (playImmediately only holds for triggers and
// copies).
fn declaration(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    plan: &mut Plan,
) -> i32 {
    let late = match g.turn.phase {
        Phase::Combat => matches!(g.turn.step, Some(Step::CombatDamage | Step::EndCombat)),
        Phase::NextMain | Phase::Ending => true,
        _ => false,
    };
    if late {
        return 0;
    }
    let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
        g,
        program,
        p,
        Some(id),
        None,
    );
    let [req] = reqs.as_slice() else { return 0 };
    let legal: Vec<_> = req
        .legal_targets
        .iter()
        .filter_map(|t| match *t {
            Target::Object(c) => Some(c),
            _ => None,
        })
        .collect();
    let mut best: Option<(i32, PlayerId, String)> = None;
    for opp in opponents(g, p) {
        let theirs: Vec<_> = g
            .battlefield
            .iter()
            .copied()
            .filter(|&c| g.current_controller(c) == Some(opp.id) && creature(g, c))
            .collect();
        let mut values: Vec<(String, i32)> = vec![];
        for &c in &theirs {
            let Some(o) = g.object(c) else { continue };
            let (name, v) = (o.name.to_string(), body(g, c).value);
            match values.iter_mut().find(|(n, _)| *n == name) {
                Some(entry) => entry.1 += v,
                None => values.push((name, v)),
            }
        }
        values.retain(|(name, _)| {
            legal.iter().any(|&c| {
                g.current_controller(c) == Some(opp.id)
                    && g.object(c).is_some_and(|o| o.name.to_string() == *name)
            })
        });
        let Some((name, v)) = values
            .into_iter()
            .reduce(|a, b| if b.1 > a.1 { b } else { a })
        else {
            continue;
        };
        if best.as_ref().is_none_or(|(bv, _, _)| v > *bv) {
            best = Some((v, opp.id, name));
        }
    }
    let Some((_, opp, name)) = best else { return 0 };
    let Some(target) = legal.iter().copied().find(|&c| {
        g.current_controller(c) == Some(opp)
            && g.object(c).is_some_and(|o| o.name.to_string() == name)
    }) else {
        return 0;
    };
    plan.announcement.targets = Some(vec![Target::Object(target)]);
    PLAY
}

// ---- Main1IfAble ---------------------------------------------------------

// A pump whose bonus grows when it is cast during our main phase.
fn main1_if_able(program: &ResolutionProgram) -> bool {
    let plan = Plan::from_program(program);
    plan.primary == Role::Pump
        && plan.boost.is_some()
        && program.segments.iter().any(|s| {
            s.self_replacements.iter().any(|b| {
                matches!(&b.condition, Condition::ThisSpellPaidLabel(label)
                    if label.kind == OptionalCostKind::CastDuringYourMainPhase)
            })
        })
}

// ComputerUtilCard.shouldPumpCard with main1Preferred: in our first main
// phase a creature that attacks anyway is pumped as at sorcery speed.
// Otherwise the instant evaluation applies, including holding the trick.
// Forge evaluates the smaller bonus because the spell was not cast yet.
// Other windows use the instant pump path.
fn main1(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    plan: &mut Plan,
    memory: &mut Memory,
) -> Option<i32> {
    if g.turn.active_player != p || g.turn.phase != Phase::FirstMain || !g.stack.is_empty() {
        return None;
    }
    let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
        g,
        program,
        p,
        Some(id),
        None,
    );
    let [req] = reqs.as_slice() else { return None };
    let timing = timing::Timing {
        g,
        p,
        id,
        instant: true,
    };
    let attacks = |memory: &Memory, unit: ObjectId| {
        memory
            .predicted_attack
            .iter()
            .any(|&(card, attacks)| card == unit && attacks)
    };
    let power = plan.boost.map_or(0, |(power, _)| power);
    let mut best: Option<(i32, Target)> = None;
    for &target in &req.legal_targets {
        let Target::Object(unit) = target else {
            continue;
        };
        if g.current_controller(unit) != Some(p) || !creature(g, unit) {
            continue;
        }
        // The attack prediction is shared within the decision. When it
        // has not run yet, the instant evaluation runs it first; its
        // remaining rolls then follow the already decided pump.
        let pump = power > 0 && attacks(memory, unit)
            || timing.pump(memory, unit, plan)
            || power > 0 && attacks(memory, unit);
        if pump {
            let v = body(g, unit).value;
            if best.is_none_or(|(b, _)| v > b) {
                best = Some((v, target));
            }
        }
    }
    let Some((value, target)) = best else {
        return Some(0);
    };
    plan.announcement.targets = Some(vec![target]);
    Some(1000 + value)
}

// ---- SacOneEach -----------------------------------------------------------

// "For each player, choose target permanent that player controls. Those
// players sacrifice those permanents."
fn sac_one_each_shape(program: &ResolutionProgram) -> bool {
    let (mut target, mut sacrifice) = (false, false);
    each(program, &mut |e| {
        target |= e
            .downcast_ref::<ironsmith::effects::TargetOnlyEffect>()
            .is_some_and(|t| t.target.is_target());
        sacrifice |= e.0.effect_kind()
            == ironsmith_core::effect_capabilities::EffectKind::SacrificePlayerEffect;
    });
    target && sacrifice
}

/// The targets of SacrificeAi.doSacOneEachLogic for a trigger whose
/// requirements each list the permanents of one player.
pub(in crate::forge) fn sac_one_each(
    g: &GameState,
    c: &TargetsContext,
    memory: &mut Memory,
) -> Option<Vec<Target>> {
    let o = g.object(c.source)?;
    let recognized = o
        .abilities
        .iter()
        .any(|a| matches!(&a.kind, AbilityKind::Triggered(t) if sac_one_each_shape(&t.effects)));
    if !recognized || c.requirements.is_empty() {
        return None;
    }
    let mut all = vec![];
    for req in &c.requirements {
        let mut owner = None;
        for t in &req.legal_targets {
            let Target::Object(id) = *t else { return None };
            let who = g.current_controller(id)?;
            if owner.is_some_and(|x| x != who) {
                return None;
            }
            owner = Some(who);
            all.push(id);
        }
    }
    let chosen = sacrifice::sac_one_each(g, c.player, c.source, &all, memory);
    let mut answer = vec![];
    for req in &c.requirements {
        if let Some(&id) = chosen
            .iter()
            .find(|&&x| req.legal_targets.contains(&Target::Object(x)))
        {
            answer.push(Target::Object(id));
        } else if req.min_targets > 0 {
            return None;
        }
    }
    Some(answer)
}
