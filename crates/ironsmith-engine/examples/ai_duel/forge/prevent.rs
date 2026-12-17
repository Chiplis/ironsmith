// SPDX-License-Identifier: GPL-3.0-or-later
//! DamagePreventAi, RegenerateAi and PhasesAi, with the parts of
//! ComputerUtil.predictThreatenedObjects these saviours ask about. The
//! handlers read a single compiled prevention, regeneration or phase-out
//! instruction. See NOTICE.md.
use super::*;
use ironsmith::{
    ability::ActivatedAbility,
    decisions::context::{BooleanContext, SelectObjectsContext, TargetsContext},
    effects::{PhaseOutEffect, PreventDamageEffect, RegenerateEffect},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Api {
    Prevent,
    Regenerate,
    Phases,
}

#[derive(Clone, Debug)]
struct Shape {
    api: Api,
    spec: ChooseSpec,
}

impl Shape {
    fn targeted(&self) -> bool {
        self.spec.is_target()
    }
}

fn shape(e: &Effect) -> Option<Shape> {
    let e = cards::instruction(e);
    if let Some(x) = e.downcast_ref::<PreventDamageEffect>() {
        // Source-of-your-choice and divided shields have other handlers.
        if x.source_of_your_choice || x.divided || x.protect_you_and_permanents_you_control {
            return None;
        }
        return Some(Shape {
            api: Api::Prevent,
            spec: x.target.clone(),
        });
    }
    if let Some(x) = e.downcast_ref::<RegenerateEffect>() {
        return Some(Shape {
            api: Api::Regenerate,
            spec: x.target.clone(),
        });
    }
    let x = e.downcast_ref::<PhaseOutEffect>()?;
    Some(Shape {
        api: Api::Phases,
        spec: x.spec.clone(),
    })
}

// A program made of exactly one of these instructions.
fn read(program: &ResolutionProgram) -> Option<Shape> {
    let [segment] = program.segments.as_slice() else {
        return None;
    };
    let [one] = segment.default_effects.as_slice() else {
        return None;
    };
    shape(one)
}

fn creature(g: &GameState, id: ObjectId) -> bool {
    g.calculated_card_types(id).contains(&CardType::Creature)
}

fn declare_blockers(g: &GameState) -> bool {
    g.turn.phase == Phase::Combat && g.turn.step == Some(Step::DeclareBlockers)
}

fn attacking(g: &GameState, id: ObjectId) -> bool {
    g.combat
        .as_ref()
        .is_some_and(|c| c.attackers.iter().any(|a| a.creature == id))
}

fn blocking(g: &GameState, id: ObjectId) -> bool {
    g.combat
        .as_ref()
        .is_some_and(|c| c.blockers.values().any(|list| list.contains(&id)))
}

/// ComputerUtilCombat.combatantWouldBeDestroyed.
fn would_be_destroyed(g: &GameState, id: ObjectId) -> bool {
    if attacking(g, id) {
        return combat_predict::attacker_would_be_destroyed(g, id);
    }
    blocking(g, id) && combat_predict::blocker_would_be_destroyed(g, id)
}

fn regeneration_shields(g: &GameState, id: ObjectId) -> u32 {
    g.regeneration_shield_count(id)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Saviour {
    Prevent,
    Regenerate,
    // PhasesAi passes no saviour.
    Nothing,
}

/// ComputerUtil.predictThreatenedObjects for the stack, from the top.
/// `top` stops after the top object.
fn threatened(g: &GameState, saviour: Saviour, top: bool) -> Vec<Target> {
    let mut out = vec![];
    for entry in g.stack.iter().rev() {
        if let Some(plan) = threat::on_stack(g, entry) {
            let mut objects: Vec<(Target, Role)> = entry
                .targets
                .iter()
                .enumerate()
                .map(|(i, &t)| {
                    let r = plan.at(i);
                    (t, if r == Role::Other { plan.primary } else { r })
                })
                .collect();
            if objects.is_empty()
                && plan.mass
                && let Some(spec) = plan.affected.as_deref()
            {
                let mut choices = ironsmith::decision::SelectFirstDecisionMaker;
                let context = EffectContext::new(entry.object_id, entry.controller, &mut choices);
                if let Ok(list) = resolve_objects_from_spec(g, spec, &context) {
                    objects = list
                        .into_iter()
                        .map(|x| (Target::Object(x), plan.primary))
                        .collect();
                }
            }
            for (t, role) in objects {
                if hit(g, saviour, &plan, t, role) {
                    out.push(t);
                }
            }
        }
        if top {
            break;
        }
    }
    out
}

fn hit(g: &GameState, saviour: Saviour, plan: &Plan, t: Target, role: Role) -> bool {
    let Target::Object(c) = t else {
        // Damage that would reduce a player to 0 life.
        return match (role, t) {
            (Role::Burn(n), Target::Player(who)) => n > 0 && n >= g.players[who.index()].life,
            _ => false,
        };
    };
    let b = body(g, c);
    let shielded = b.protected || b.shield || regeneration_shields(g, c) > 0;
    match role {
        Role::Burn(n) => {
            !shielded
                && !(saviour == Saviour::Regenerate && !g.can_be_regenerated(c))
                && n > 0
                && n >= b.life
        }
        Role::Destroy => {
            let no_regen = plan.kind == Some(K::DestroyNoRegenerationEffect);
            match saviour {
                Saviour::Prevent => false,
                Saviour::Regenerate if no_regen => false,
                Saviour::Regenerate => !shielded && g.can_be_regenerated(c),
                Saviour::Nothing => !shielded,
            }
        }
        Role::Exile | Role::Steal => saviour == Saviour::Nothing,
        Role::Shrink if saviour == Saviour::Nothing => plan.boost.is_some_and(|(_, t)| {
            let dmg = -t;
            t < 0
                && (g.calculated_toughness(c).is_some_and(|n| n <= dmg)
                    || (!b.protected && regeneration_shields(g, c) == 0 && dmg >= b.life))
        }),
        _ => false,
    }
}

/// ComputerUtil.predictCreatureWillDieThisTurn.
fn will_die(g: &GameState, c: ObjectId, saviour: Saviour, profile: Profile) -> bool {
    let permission = profile != Profile::Experimental
        && g.stack
            .iter()
            .any(|s| threat::on_stack(g, s).is_some_and(|plan| plan.primary == Role::Counter));
    let spell = !permission && threatened(g, saviour, false).contains(&Target::Object(c));
    spell || (g.combat.is_some() && would_be_destroyed(g, c))
}

// CardLists.sortByEvaluateCreature: descending, stable.
fn by_value(g: &GameState, list: &mut [ObjectId]) {
    list.sort_by_key(|&id| std::cmp::Reverse(body(g, id).value));
}

// ComputerUtilCard.getBestCreatureAI keeps the first of equal values.
fn best_creature(g: &GameState, list: &[ObjectId]) -> Option<ObjectId> {
    list.iter()
        .copied()
        .filter(|&id| creature(g, id))
        .min_by_key(|&id| std::cmp::Reverse(body(g, id).value))
}

// ComputerUtilCard.getCheapestPermanentAI keeps the last of equal values.
fn cheapest(g: &GameState, list: &[ObjectId]) -> Option<ObjectId> {
    let mut best: Option<(ObjectId, u32)> = None;
    for &id in list {
        let cmc = g.object(id).map_or(0, |o| mana_value(o) as u32);
        if best.is_none_or(|(_, b)| cmc <= b) {
            best = Some((id, cmc));
        }
    }
    best.map(|(id, _)| id)
}

// Legal battlefield targets in battlefield order.
fn targetable(g: &GameState, legal: &[Target]) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&id| legal.contains(&Target::Object(id)))
        .collect()
}

fn ours(g: &GameState, p: PlayerId, list: &[ObjectId]) -> Vec<ObjectId> {
    list.iter()
        .copied()
        .filter(|&id| g.current_controller(id) == Some(p))
        .collect()
}

fn combat_damage_to(g: &GameState, a: ObjectId, p: PlayerId) -> i32 {
    let has = |key| g.object(a).is_some_and(|o| o.has_static_ability_id(key));
    if !g.can_lose_life(p) || has(Key::Infect) {
        return 0;
    }
    let damage = evaluate::combat_power(g, a)
        + combat_predict::Pair::new(g, a, None).attacker_power_bonus(false);
    damage.max(0) * (1 + i32::from(has(Key::DoubleStrike)))
}

/// ComputerUtilCombat.sumDamageIfUnblocked(attackers, ai, true) over
/// every attacker in combat.
fn unblocked_damage(g: &GameState, p: PlayerId) -> i32 {
    g.combat
        .iter()
        .flat_map(|c| &c.attackers)
        .map(|a| combat_damage_to(g, a.creature, p))
        .sum()
}

/// GameEntity.getPreventNextDamageTotalShields for a player.
fn prevention_shields(g: &GameState, p: PlayerId) -> i32 {
    g.effect_store
        .prevention_effects
        .get_shields_for_player(p)
        .iter()
        .filter_map(|s| s.amount_remaining)
        .map(|n| n.min(10_000) as i32)
        .sum()
}

fn would_lose_life(g: &GameState, p: PlayerId) -> bool {
    g.combat.is_some() && combat_predict::life_that_would_remain(g, p) < g.players[p.index()].life
}

/// Objects named by an untargeted instruction (Defined$).
fn defined(g: &GameState, p: PlayerId, id: ObjectId, spec: &ChooseSpec) -> Vec<Target> {
    match spec.base() {
        ChooseSpec::Source => vec![Target::Object(id)],
        ChooseSpec::SourceController | ChooseSpec::Player(ironsmith::PlayerFilter::You) => {
            vec![Target::Player(p)]
        }
        spec @ (ChooseSpec::All(_) | ChooseSpec::Object(_)) => {
            let mut choices = ironsmith::decision::SelectFirstDecisionMaker;
            let context = EffectContext::new(id, p, &mut choices);
            let found = resolve_objects_from_spec(g, spec, &context).unwrap_or_default();
            g.battlefield
                .iter()
                .copied()
                .filter(|x| found.contains(x))
                .map(Target::Object)
                .collect()
        }
        _ => vec![],
    }
}

/// DamagePreventAi.checkApiLogic.
fn prevent(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    shape: &Shape,
    legal: &[Target],
    ability: bool,
    memory: &mut Memory,
) -> Option<Vec<Target>> {
    if !shape.targeted() {
        let objects = defined(g, p, id, &shape.spec);
        if !g.stack.is_empty() {
            let threats = threatened(g, Saviour::Prevent, false);
            return objects.iter().any(|o| threats.contains(o)).then(Vec::new);
        }
        if !declare_blockers(g) {
            return None;
        }
        let mut flag = false;
        for o in objects {
            flag = flag
                || match o {
                    Target::Object(c) => would_be_destroyed(g, c),
                    Target::Player(who) => {
                        g.turn.active_player != who
                            && who == p
                            && ((would_lose_life(g, p) && ability)
                                || combat_predict::life_in_danger(g, p, memory))
                    }
                };
        }
        return flag.then(Vec::new);
    }
    let mut picks = vec![];
    if !g.stack.is_empty() {
        let threats = threatened(g, Saviour::Prevent, false);
        if threats.contains(&Target::Player(p)) && legal.contains(&Target::Player(p)) {
            picks.push(Target::Player(p));
        }
        let saved: Vec<_> = ours(g, p, &targetable(g, legal))
            .into_iter()
            .filter(|&c| threats.contains(&Target::Object(c)))
            .collect();
        if let Some(best) = best_creature(g, &saved) {
            picks.push(Target::Object(best));
        }
    } else if declare_blockers(g) {
        if legal.contains(&Target::Player(p))
            && would_lose_life(g, p)
            && (combat_predict::life_in_danger(g, p, memory) || ability)
            && unblocked_damage(g, p) > prevention_shields(g, p)
            && g.are_opponents(g.turn.active_player, p)
        {
            picks.push(Target::Player(p));
        } else {
            let mine = ours(g, p, &targetable(g, legal));
            if mine.is_empty() {
                return None;
            }
            let mut combatants: Vec<_> = mine.into_iter().filter(|&c| creature(g, c)).collect();
            by_value(g, &mut combatants);
            // canAddMoreTarget: a single target.
            if let Some(c) = combatants.into_iter().find(|&c| would_be_destroyed(g, c)) {
                picks.push(Target::Object(c));
            }
        }
    }
    (!picks.is_empty()).then_some(picks)
}

/// RegenerateAi.checkApiLogic.
fn regenerate(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    shape: &Shape,
    legal: &[Target],
    memory: &Memory,
) -> Option<Vec<Target>> {
    if shape.targeted() {
        let mine = ours(g, p, &targetable(g, legal));
        if mine.is_empty() {
            return None;
        }
        if !g.stack.is_empty() {
            let threats = threatened(g, Saviour::Regenerate, true);
            let saved: Vec<_> = mine
                .into_iter()
                .filter(|&c| {
                    threats.contains(&Target::Object(c)) && !combat_predict::can_regenerate(g, c)
                })
                .collect();
            return best_creature(g, &saved).map(|c| vec![Target::Object(c)]);
        }
        if declare_blockers(g) {
            let mut combatants: Vec<_> = mine.into_iter().filter(|&c| creature(g, c)).collect();
            by_value(g, &mut combatants);
            return combatants
                .into_iter()
                .find(|&c| regeneration_shields(g, c) == 0 && would_be_destroyed(g, c))
                .map(|c| vec![Target::Object(c)]);
        }
        return None;
    }
    let list: Vec<_> = defined(g, p, id, &shape.spec)
        .into_iter()
        .filter_map(|t| match t {
            Target::Object(c) => Some(c),
            Target::Player(_) => None,
        })
        .collect();
    if list.is_empty() {
        return None;
    }
    let needed = list.len().min(2);
    let saved = if declare_blockers(g) {
        let mut saved = 0;
        for &c in &list {
            if regeneration_shields(g, c) == 0
                && will_die(g, c, Saviour::Regenerate, memory.profile)
            {
                saved += 1;
            }
            if saved == needed {
                break;
            }
        }
        saved
    } else {
        let threats = threatened(g, Saviour::Regenerate, true);
        threats
            .iter()
            .filter(|t| matches!(t, Target::Object(c) if list.contains(c)))
            .count()
    };
    (saved >= needed).then(Vec::new)
}

/// PhasesAi.canPlay. phasesPrefTargeting always declines, so a targeted
/// phase-out is never played voluntarily.
fn phases(g: &GameState, id: ObjectId, shape: &Shape) -> bool {
    !shape.targeted()
        && matches!(shape.spec.base(), ChooseSpec::Source)
        && threatened(g, Saviour::Nothing, true).contains(&Target::Object(id))
}

/// Teferi's Protection: Forge scripts the phase-out of your permanents as a
/// sub-ability of an Effect whose static ability keeps your life total from
/// changing. EffectAi without an AILogic draws randomReturn and declines;
/// PhasesAi.chkDrawback would accept the untargeted phase-out.
fn effect_head(program: &ResolutionProgram) -> bool {
    let mut top = program
        .segments
        .iter()
        .flat_map(|s| &s.default_effects)
        .map(cards::instruction);
    let Some(first) = top.next() else {
        return false;
    };
    let first = first
        .downcast_ref::<ironsmith::effects::SequenceEffect>()
        .and_then(|seq| seq.effects.first())
        .map_or(first, cards::instruction);
    first
        .downcast_ref::<ironsmith_core::CantEffect>()
        .is_some_and(|c| {
            c.restriction
                == ironsmith_core::Restriction::ChangeLifeTotal(ironsmith::PlayerFilter::You)
        })
        && top.any(|e| {
            e.downcast_ref::<PhaseOutEffect>()
                .is_some_and(|x| matches!(x.spec.base(), ChooseSpec::All(_)))
        })
}

/// The three handlers for a program made of one such instruction.
#[allow(clippy::too_many_arguments)]
pub(super) fn score(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    activation: Option<&ActivatedAbility>,
    plan: &mut Plan,
    memory: &mut Memory,
) -> Option<i32> {
    if effect_head(program) {
        memory.fraction();
        return Some(0);
    }
    let shape = read(program)?;
    let legal = if shape.targeted() {
        let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
            g,
            program,
            p,
            Some(id),
            None,
        );
        let [req] = reqs.as_slice() else {
            return Some(0);
        };
        req.legal_targets.clone()
    } else {
        vec![]
    };
    let picks = match shape.api {
        Api::Prevent => prevent(g, p, id, &shape, &legal, activation.is_some(), memory),
        Api::Regenerate => regenerate(g, p, id, &shape, &legal, memory),
        Api::Phases => phases(g, id, &shape).then(Vec::new),
    };
    let Some(mut picks) = picks else {
        return Some(0);
    };
    // Forge can add the player and a creature to a single target.
    picks.truncate(1);
    if !picks.is_empty() {
        plan.announcement.targets = Some(picks);
    }
    Some(if g.stack.is_empty() { 1000 } else { 1100 })
}

fn shape_of(g: &GameState, source: ObjectId) -> Option<Shape> {
    g.current_abilities(source)?
        .iter()
        .find_map(|a| match &a.kind {
            AbilityKind::Triggered(t) => read(&t.effects),
            _ => None,
        })
}

/// PhasesAi.phasesUnpreferredTargeting: the best opposing permanent,
/// else the worst of all.
fn unpreferred(
    g: &GameState,
    p: PlayerId,
    list: &[ObjectId],
    memory: &mut Memory,
) -> Option<ObjectId> {
    let theirs: Vec<_> = list
        .iter()
        .copied()
        .filter(|&c| g.current_controller(c) != Some(p))
        .collect();
    if !theirs.is_empty() {
        return evaluate::best(g, &theirs, memory);
    }
    tribute::worst(g, list)
}

/// RegenerateAi.regenMandatoryTarget and
/// DamagePreventAi.preventDamageMandatoryTarget.
fn mandatory(
    g: &GameState,
    p: PlayerId,
    api: Api,
    all: &[ObjectId],
    must: bool,
) -> Option<ObjectId> {
    let mine = ours(g, p, all);
    if all.is_empty() || !must && mine.is_empty() {
        return None;
    }
    if mine.is_empty() {
        return cheapest(g, all);
    }
    let mut combatants: Vec<_> = mine.iter().copied().filter(|&c| creature(g, c)).collect();
    by_value(g, &mut combatants);
    let unshielded = |c: &ObjectId| api != Api::Regenerate || regeneration_shields(g, *c) == 0;
    if declare_blockers(g)
        && let Some(&c) = combatants
            .iter()
            .find(|c| unshielded(c) && would_be_destroyed(g, **c))
    {
        return Some(c);
    }
    if api == Api::Prevent {
        return combatants.first().copied();
    }
    if combatants.len() == mine.len() {
        return combatants
            .iter()
            .copied()
            .find(|c| unshielded(c))
            .or_else(|| combatants.first().copied());
    }
    // CardLists.sortByCmcDesc, stable.
    let mut list = mine;
    list.sort_by_key(|&c| std::cmp::Reverse(g.object(c).map_or(0, mana_value)));
    list.iter()
        .copied()
        .find(|c| unshielded(c))
        .or_else(|| list.first().copied())
}

/// doTriggerNoCost for a targeted trigger of the three handlers. A
/// minimum of one target is mandatory.
pub(in crate::forge) fn trigger(
    g: &GameState,
    c: &TargetsContext,
    memory: &mut Memory,
) -> Option<Vec<Target>> {
    let shape = shape_of(g, c.source)?;
    let [req] = c.requirements.as_slice() else {
        return None;
    };
    if !shape.targeted() {
        return None;
    }
    let must = req.min_targets > 0;
    let all = targetable(g, &req.legal_targets);
    let pick = match shape.api {
        Api::Phases => {
            if !must || all.is_empty() {
                return None;
            }
            unpreferred(g, c.player, &all, memory)
        }
        api => mandatory(g, c.player, api, &all, must),
    }?;
    Some(vec![Target::Object(pick)])
}

// A choice of any number of objects, then a phase-out of the chosen ones.
fn chosen_phase_out(effects: &[Effect]) -> bool {
    effects.windows(2).any(|pair| {
        let Some(choice) =
            cards::instruction(&pair[0]).downcast_ref::<ironsmith::effects::ChooseObjectsEffect>()
        else {
            return false;
        };
        cards::instruction(&pair[1])
            .downcast_ref::<PhaseOutEffect>()
            .is_some_and(|x| match x.spec.base() {
                ChooseSpec::All(filter) => filter
                    .tagged_constraints
                    .iter()
                    .any(|t| t.tag == choice.tag),
                ChooseSpec::Tagged(tag) => *tag == choice.tag,
                _ => false,
            })
    })
}

/// Some(true) for an optional phase-out of chosen objects ("you may have
/// any number of them phase out"), Some(false) for a required choice.
fn phase_choice(program: &ResolutionProgram) -> Option<bool> {
    let top: Vec<Effect> = program
        .segments
        .iter()
        .flat_map(|s| &s.default_effects)
        .cloned()
        .collect();
    if chosen_phase_out(&top) {
        return Some(false);
    }
    top.iter().find_map(|e| {
        cards::instruction(e)
            .downcast_ref::<ironsmith::effects::MayEffect>()
            .filter(|may| chosen_phase_out(&may.effects))
            .map(|_| true)
    })
}

fn resolving(g: &GameState, source: ObjectId) -> Option<&ResolutionProgram> {
    let entry = g
        .stack
        .iter()
        .rev()
        .find(|s| s.ability_id == Some(source) || s.object_id == source);
    entry
        .and_then(|s| s.ability_effects.as_ref())
        .or_else(|| g.object(source)?.spell_effect.as_deref())
}

/// PhasesAi.chooseSingleEntity with AILogic$ DontPhaseOut (Change of
/// Plans): an optional phase-out of your chosen creatures is declined.
pub(in crate::forge) fn confirm(g: &GameState, c: &BooleanContext) -> Option<bool> {
    let program = resolving(g, c.source?)?;
    (phase_choice(program)? && multiple_mays(program) == 1).then_some(false)
}

fn multiple_mays(program: &ResolutionProgram) -> usize {
    program
        .segments
        .iter()
        .flat_map(|s| &s.default_effects)
        .filter(|e| {
            cards::instruction(e)
                .downcast_ref::<ironsmith::effects::MayEffect>()
                .is_some()
        })
        .count()
}

/// AiController.chooseCardsForEffect for a phase-out of chosen objects:
/// the default chooseSingleEntity picks the first remaining option each
/// time, which selects all of them. DontPhaseOut selects none.
pub(in crate::forge) fn objects(g: &GameState, c: &SelectObjectsContext) -> Option<Vec<ObjectId>> {
    if c.min > 0 || c.cost_payment.is_some() {
        return None;
    }
    let optional = phase_choice(resolving(g, c.source?)?)?;
    if optional {
        return Some(vec![]);
    }
    let legal = c.candidates.iter().filter(|x| x.legal).map(|x| x.id);
    Some(legal.take(c.max.unwrap_or(usize::MAX)).collect())
}
