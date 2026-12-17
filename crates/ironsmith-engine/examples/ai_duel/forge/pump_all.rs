// SPDX-License-Identifier: GPL-3.0-or-later
//! PumpAllAi for mass pumps and curses. The shape comes from compiled
//! instructions: a continuous power and toughness change applied to a
//! filtered set of permanents, the keywords granted to the same set, a
//! targeted player who controls the affected creatures, and an untap of
//! the pumped creatures (UntapCombatTrick). A negative change is a curse.
//! See NOTICE.md.
use super::*;
use ironsmith::continuous::EffectTarget;
use ironsmith::effects::continuous::ApplyContinuousEffect;
use ironsmith::{Modification, ObjectFilter};

struct Shape {
    filter: ObjectFilter,
    // The continuous changes applied to the filtered set.
    pumps: Vec<ApplyContinuousEffect>,
    grants: Vec<Key>,
    // ValidTgts$ Player: the affected creatures belong to a target player.
    player: bool,
    // AILogic$ UntapCombatTrick: the pumped creatures are untapped.
    untap: bool,
}

#[derive(Default)]
struct Reader {
    filter: Option<ObjectFilter>,
    pumps: Vec<ApplyContinuousEffect>,
    grants: Vec<Key>,
    player: bool,
    untap: bool,
}

impl Reader {
    fn visit(&mut self, e: &Effect, depth: u8) {
        if depth >= 32 {
            return;
        }
        let e = cards::instruction(e);
        if let Some(t) = e.downcast_ref::<ironsmith::effects::TargetOnlyEffect>()
            && matches!(t.target.base(), ChooseSpec::Player(_))
            && t.target.is_target()
        {
            self.player = true;
        }
        if let Some(x) = e.downcast_ref::<ApplyContinuousEffect>()
            && let EffectTarget::Filter(filter) = &x.target
            && x.target_spec.is_none()
        {
            if self.filter.is_none() {
                self.filter = Some(filter.clone());
            }
            self.pumps.push(x.clone());
            match &x.modification {
                Some(Modification::AddAbility(grant)) => self.grants.push(grant.id()),
                Some(Modification::AddAbilityGeneric(a)) => {
                    if let AbilityKind::Static(s) = &a.kind {
                        self.grants.push(s.id());
                    }
                }
                _ => (),
            }
        }
        if let Some(all) = e.downcast_ref::<ironsmith::effects::ModifyPowerToughnessAllEffect>()
            && self.filter.is_none()
        {
            self.filter = Some(all.filter.clone());
        }
        // Only an untap of the pumped set itself: the objects tagged by
        // the pump ("Untap them") or the same filter. "Untap all lands you
        // control" after a mass pump is not UntapCombatTrick.
        if let Some(u) = e.downcast_ref::<ironsmith::effects::UntapEffect>()
            && let Some(pumped) = &self.filter
            && match u.target.base() {
                ChooseSpec::Tagged(_) => true,
                ChooseSpec::All(f) => {
                    f == pumped
                        || !f.tagged_constraints.is_empty()
                            && f.tagged_constraints.iter().all(|t| {
                                matches!(
                                    t.relation,
                                    ironsmith::target::TaggedOpbjectRelation::IsTaggedObject
                                )
                            })
                }
                _ => false,
            }
        {
            self.untap = true;
        }
        e.visit_child_effects(&mut |child| self.visit(child, depth + 1));
    }
}

fn read(program: &ResolutionProgram) -> Option<Shape> {
    let mut r = Reader::default();
    for e in program.segments.iter().flat_map(|s| &s.default_effects) {
        r.visit(e, 0);
    }
    Some(Shape {
        filter: r.filter?,
        pumps: r.pumps,
        grants: r.grants,
        player: r.player,
        untap: r.untap,
    })
}

// Player.getStrongestOpponent keeps the first of equal life totals.
fn strongest(g: &GameState, p: PlayerId) -> Option<PlayerId> {
    let mut best: Option<&ironsmith::Player> = None;
    for o in opponents(g, p) {
        if best.is_none_or(|b| o.life > b.life) {
            best = Some(o);
        }
    }
    best.map(|o| o.id)
}

fn creature(g: &GameState, id: ObjectId) -> bool {
    g.calculated_card_types(id).contains(&CardType::Creature)
}

fn attacking(g: &GameState, id: ObjectId) -> bool {
    g.combat
        .as_ref()
        .is_some_and(|c| c.attackers.iter().any(|a| a.creature == id))
}

// ComputerUtilCombat.getDamageToKill without prevention.
fn damage_to_kill(g: &GameState, id: ObjectId) -> i32 {
    g.calculated_toughness(id).unwrap_or(0) - g.damage_on(id).min(10_000) as i32
}

// The -X/-X filter: creatures that die to the toughness reduction.
fn dies(g: &GameState, id: ObjectId, toughness: i32) -> bool {
    g.calculated_toughness(id).unwrap_or(0) <= -toughness
        || damage_to_kill(g, id) <= -toughness
            && !g.object_has_static_ability_id(id, Key::Indestructible)
}

// ComputerUtil.activateForCost for the sacrifice of a threatened
// permanent. Spells without a sacrifice or tap cost never qualify.
fn activate_for_cost(g: &GameState, id: ObjectId, parts: &[costs::Part]) -> bool {
    parts.iter().any(|part| {
        matches!(part, costs::Part::SacrificeSelf) && threat::on_board(g, id, Role::Save)
    })
}

/// PumpAllAi.checkApiLogic for a mass power and toughness change. Returns
/// None for other programs.
#[allow(clippy::too_many_arguments)]
pub(super) fn score(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    instant: bool,
    act: Option<&ironsmith::ability::ActivatedAbility>,
    plan: &mut Plan,
    memory: &mut Memory,
) -> Option<i32> {
    if !plan.mass || !plan.modes.is_empty() || !matches!(plan.primary, Role::Pump | Role::Shrink) {
        return None;
    }
    let (power, toughness) = plan.boost?;
    let shape = read(program)?;
    let curse = power < 0 || toughness < 0;
    let own = g.turn.active_player == p;
    let step = g.turn.step.filter(|_| g.turn.phase == Phase::Combat);
    if shape.untap
        && !(own && step == Some(Step::DeclareBlockers)
            || !own && step == Some(Step::DeclareAttackers))
    {
        return Some(0);
    }
    // The AIPreference sacrifice check, approximated by any sacrifice
    // part of the activation cost.
    let parts = act
        .map(|a| costs::components(a.mana_cost.costs()))
        .unwrap_or_default();
    if parts
        .iter()
        .any(|x| matches!(x, costs::Part::Sacrifice(..)))
        && !costs::sacrifice_ok(g, p, id, &parts, true, memory)
    {
        return Some(0);
    }
    let opp = strongest(g, p);
    if shape.player {
        let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
            g,
            program,
            p,
            Some(id),
            None,
        );
        let legal = |who: PlayerId| {
            reqs.iter()
                .any(|r| r.legal_targets.contains(&Target::Player(who)))
        };
        let chosen = match opp {
            Some(q) if curse && legal(q) => Some(q),
            _ if !curse && legal(p) => Some(p),
            _ => None,
        };
        let Some(who) = chosen else { return Some(0) };
        plan.announcement.targets = Some(vec![Target::Player(who)]);
        plan.prefer_player = Some(who);
        return Some(PLAY);
    }
    let mut decisions = ironsmith::decision::SelectFirstDecisionMaker;
    let context = EffectContext::new(id, p, &mut decisions);
    let hits = resolve_objects_from_spec(g, &ChooseSpec::All(shape.filter.clone()), &context)
        .unwrap_or_default();
    let valid: Vec<ObjectId> = g
        .battlefield
        .iter()
        .copied()
        .filter(|b| hits.contains(b))
        .collect();
    let mut comp: Vec<_> = valid
        .iter()
        .copied()
        .filter(|&b| g.current_controller(b) == Some(p))
        .collect();
    let mut human: Vec<_> = valid
        .iter()
        .copied()
        .filter(|&b| opp.is_some() && g.current_controller(b) == opp)
        .collect();
    let play = |yes: bool| Some(if yes { PLAY } else { 0 });
    if curse {
        if toughness < 0 {
            comp.retain(|&c| dies(g, c, toughness));
            human.retain(|&c| dies(g, c, toughness));
        } else if power < 0 {
            // -X/-0 during the opponent's declare attackers and blockers.
            if own || !matches!(step, Some(Step::DeclareAttackers | Step::DeclareBlockers)) {
                return Some(0);
            }
            let unblocked = |c: ObjectId| {
                g.combat
                    .as_ref()
                    .is_some_and(|x| !x.blocked_attackers.contains(&c))
            };
            let mut total = 0;
            for &c in &human {
                if !attacking(g, c) {
                    continue;
                }
                let n = g.calculated_power(c).unwrap_or(0).min(-power);
                total += n;
                if step == Some(Step::DeclareBlockers) && unblocked(c) {
                    if permanent::danger_before_damage(g, p, memory) {
                        return Some(PLAY);
                    }
                    total += n;
                }
                if total >= -2 * power {
                    return Some(PLAY);
                }
            }
            return Some(0);
        }
        if comp.is_empty() && activate_for_cost(g, id, &parts) {
            return Some(PLAY);
        }
        let value = |list: &[ObjectId]| list.iter().map(|&c| body(g, c).value).sum::<i32>();
        return play(value(&comp) + 200 < value(&human));
    }
    if !g.stack.is_empty() {
        // pumpAgainstRemoval: the top of the stack threatens one of ours.
        let mut saviour = plan.clone();
        saviour.grant = shape
            .grants
            .iter()
            .copied()
            .find(|k| matches!(k, Key::Indestructible | Key::Hexproof | Key::Shroud))
            .or(plan.grant);
        return play(comp.iter().any(|&c| threat::saves(g, c, &saviour)));
    }
    let timing = timing::Timing { g, p, id, instant };
    for &c in &comp {
        if creature(g, c) && should_pump(g, p, c, &timing, &shape, plan, &parts, memory) {
            return Some(PLAY);
        }
    }
    Some(0)
}

const PLAY: i32 = 600;

// ComputerUtilCard.shouldPumpCard for one creature of a mass pump.
#[allow(clippy::too_many_arguments)]
fn should_pump(
    g: &GameState,
    p: PlayerId,
    c: ObjectId,
    timing: &timing::Timing,
    shape: &Shape,
    plan: &Plan,
    parts: &[costs::Part],
    memory: &mut Memory,
) -> bool {
    let (_, toughness) = plan.boost.unwrap_or_default();
    if g.calculated_toughness(c).unwrap_or(0) + toughness <= 0 {
        return false;
    }
    // The host sacrificed to pay for the pump gains nothing from it.
    if c == timing.id
        && parts
            .iter()
            .any(|x| matches!(x, costs::Part::SacrificeSelf))
    {
        return false;
    }
    let own = g.turn.active_player == p;
    let step = g.turn.step.filter(|_| g.turn.phase == Phase::Combat);
    let before_attacks = matches!(g.turn.phase, Phase::Beginning | Phase::FirstMain)
        || step == Some(Step::BeginCombat);
    if own && before_attacks {
        return before_attack(g, p, c, timing, shape, plan, memory);
    }
    if step == Some(Step::DeclareBlockers) {
        // An untapped attacker adds a full point of chance, which
        // always passes the final roll.
        if shape.untap && own && g.is_tapped(c) {
            return true;
        }
        return trick::after_blocks(g, p, c, plan, memory);
    }
    let chance = if shape.untap && !own && step == Some(Step::DeclareAttackers) && g.is_tapped(c) {
        0.5
    } else {
        0.0
    };
    trick::consider(memory, plan, chance)
}

// The creatures able to attack this turn.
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

// AiController.getPredictedCombat: one declaration of every ready
// creature, shared within the priority decision.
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

// ComputerUtilCard.getPumpedCreature on a private copy: the pump
// applies to this creature alone.
fn pumped(g: &GameState, p: PlayerId, id: ObjectId, c: ObjectId, shape: &Shape) -> GameState {
    let mut trial = g.clone();
    for pump in &shape.pumps {
        let mut one = pump.clone();
        one.target = EffectTarget::Specific(c);
        let mut chooser = ironsmith::decision::SelectFirstDecisionMaker;
        let mut ctx = EffectContext::new(id, p, &mut chooser);
        let _ = ironsmith::effects::execute_effect(&mut trial, &Effect::new(one), &mut ctx);
    }
    trial
}

// ComputerUtilCard.doesSpecifiedCreatureAttackAI: the pumped creature
// is the only candidate. The others stay home as potential blockers.
fn specified_attacks(trial: &GameState, p: PlayerId, c: ObjectId, memory: &mut Memory) -> bool {
    ready(trial, p).contains(&c) && declared(trial, p, &[c], memory).contains(&c)
}

// CardPredicates.possibleBlockers among the weakest opponent's creatures.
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

// The non-combat haste chance: an activated ability with a tap cost
// whose mana part we can pay.
fn tapper(g: &GameState, p: PlayerId, c: ObjectId) -> bool {
    g.current_abilities(c).is_some_and(|abilities| {
        abilities.iter().any(|a| {
            let AbilityKind::Activated(act) = &a.kind else {
                return false;
            };
            let parts = costs::components(act.mana_cost.costs());
            parts.iter().any(|x| matches!(x, costs::Part::Tap))
                && parts.iter().all(|x| {
                    !matches!(x, costs::Part::Mana(_))
                        || costs::affordable(g, p, c, std::slice::from_ref(x))
                })
        })
    })
}

// shouldPumpCard before our declare attackers step.
fn before_attack(
    g: &GameState,
    p: PlayerId,
    c: ObjectId,
    timing: &timing::Timing,
    shape: &Shape,
    plan: &Plan,
    memory: &mut Memory,
) -> bool {
    let (power, _) = plan.boost.unwrap_or_default();
    let attacks = predicted(g, p, c, memory);
    if !timing.instant && power > 0 && attacks {
        return true;
    }
    let foe = weakest(g, p);
    let (foe, life) = (foe.id, foe.life);
    let mut chance = 0.0;
    if life > 0 {
        let trial = pumped(g, p, timing.id, c, shape);
        let damage = body(&trial, c).damage() as f32 / life as f32;
        // 1. Become an attacker.
        if !attacks && specified_attacks(&trial, p, c, memory) {
            let mut threat = if blockable(g, foe, c) {
                damage
            } else {
                2.0 * damage
            };
            // A 0-power host is overvalued: it may be pumped further.
            if c == timing.id && g.calculated_power(c).unwrap_or(0) == 0 && power > 0 {
                threat *= 4.0;
            }
            chance += threat;
        }
        // 2. Haste for a summoning sick, untapped creature.
        if shape.grants.contains(&Key::Haste)
            && g.is_summoning_sick(c)
            && !g.object_has_static_ability_id(c, Key::Haste)
            && !g.is_tapped(c)
        {
            if tapper(g, p, c) {
                chance += 0.5;
            }
            if specified_attacks(&trial, p, c, memory) {
                chance += 0.5 + 0.5 * damage;
            }
        }
        // 3. Evasion.
        if blockable(g, foe, c)
            && !blockable(&trial, foe, c)
            && specified_attacks(&trial, p, c, memory)
        {
            chance += 0.5 * damage;
        }
    }
    trick::consider(memory, plan, chance)
}

/// PumpAllAi.doTriggerNoCost: an optional untargeted boost limited to our
/// own creatures is always accepted. Other triggers use checkApiLogic.
#[cfg(test)]
pub(in crate::forge) fn trigger_shortcut(program: &ResolutionProgram) -> bool {
    let plan = Plan::from_program(program);
    read(program).is_some_and(|shape| {
        !shape.player
            // ValidCards$ ...YouCtrl.
            && shape.filter.controller == Some(ironsmith::PlayerFilter::You)
            && plan
                .boost
                .is_some_and(|(power, toughness)| power >= 0 && toughness >= 0)
    })
}
