// SPDX-License-Identifier: GPL-3.0-or-later
//! UntapAi, UntapAllAi, RemoveFromCombatAi and the UntapOrLeaveTapped
//! choice of PlayerControllerAi. The card logics are read from the compiled
//! program: PoolExtraMana is a tap-only ability that untaps one target land,
//! PreventCombatDamage untaps an attacking creature and prevents its combat
//! damage, and RemoveBestAttacker untaps an opposing attacker and removes it
//! from combat. Other programs keep the general strategy. See NOTICE.md.
use super::*;
use ironsmith::{
    ObjectFilter, PlayerFilter,
    ability::ActivatedAbility,
    continuous::EffectTarget,
    effects::{
        EffectContext, MayEffect, SequenceEffect, TagMatchingObjectsEffect, TargetOnlyEffect,
        UntapEffect,
    },
    triggers::BecomesTargetedTrigger,
};

// Forge's PhaseType order within a turn.
fn rank(g: &GameState) -> u8 {
    match (g.turn.phase, g.turn.step) {
        (Phase::Beginning, Some(Step::Untap)) => 0,
        (Phase::Beginning, Some(Step::Draw)) => 2,
        (Phase::Beginning, _) => 1,
        (Phase::FirstMain, _) => 3,
        (Phase::Combat, Some(Step::DeclareAttackers)) => 5,
        (Phase::Combat, Some(Step::DeclareBlockers)) => 6,
        (Phase::Combat, Some(Step::CombatDamage)) => 8,
        (Phase::Combat, Some(Step::EndCombat)) => 9,
        (Phase::Combat, _) => 4,
        (Phase::NextMain, _) => 10,
        (Phase::Ending, Some(Step::Cleanup)) => 12,
        (Phase::Ending, _) => 11,
    }
}
const DECLARE_BLOCKERS: u8 = 6;
const END_COMBAT: u8 = 9;

// The instructions that follow the untap, as Forge's subabilities.
#[derive(Default)]
struct Read<'a> {
    untap: Option<&'a UntapEffect>,
    tagged: Option<ObjectFilter>,
    remove: bool,
    prevent: bool,
    phase: bool,
    // An effect before the untap or an unrecognized subability.
    other: bool,
}

impl<'a> Read<'a> {
    fn visit(&mut self, e: &'a Effect, depth: u8) {
        if depth >= 32 {
            self.other = true;
            return;
        }
        let e = cards::instruction(e);
        if let Some(seq) = e.downcast_ref::<SequenceEffect>() {
            for child in &seq.effects {
                self.visit(child, depth + 1);
            }
            return;
        }
        if let Some(may) = e.downcast_ref::<MayEffect>() {
            for child in &may.effects {
                self.visit(child, depth + 1);
            }
            return;
        }
        if e.downcast_ref::<TargetOnlyEffect>().is_some()
            || e.0.effect_kind() == K::TagTriggeringObjectEffect
        {
            return;
        }
        if let Some(t) = e.downcast_ref::<TagMatchingObjectsEffect>() {
            if self.tagged.is_some() {
                self.other = true;
            }
            self.tagged = Some(t.filter.clone());
            return;
        }
        if let Some(u) = e.downcast_ref::<UntapEffect>() {
            if self.untap.is_some() || u.actor.as_ref().is_some_and(|a| *a != PlayerFilter::You) {
                self.other = true;
            }
            self.untap = Some(u);
            return;
        }
        if self.untap.is_none() {
            self.other = true;
            return;
        }
        match e.0.effect_kind() {
            K::RemoveFromCombatEffect => self.remove = true,
            K::AdditionalPhasesEffect => self.phase = true,
            K::PreventDamageEffect
            | K::PreventAllDamageToTargetEffect
            | K::PreventAllCombatDamageEffect
            | K::PreventAllDamageEffect => self.prevent = true,
            _ => self.other = true,
        }
    }
}

fn read(program: &ResolutionProgram) -> Option<Read<'_>> {
    let mut r = Read::default();
    for segment in &program.segments {
        if !segment.self_replacements.is_empty() {
            return None;
        }
        for e in &segment.default_effects {
            r.visit(e, 0);
        }
    }
    (!r.other && r.untap.is_some()).then_some(r)
}

// The first non-wrapper instruction is a removal from combat.
fn removes_from_combat(program: &ResolutionProgram) -> bool {
    program
        .segments
        .first()
        .and_then(|s| s.default_effects.first())
        .is_some_and(|e| cards::instruction(e).0.effect_kind() == K::RemoveFromCombatEffect)
}

fn object_filter(spec: &ChooseSpec) -> Option<&ObjectFilter> {
    match spec.base() {
        ChooseSpec::Object(f) | ChooseSpec::All(f) => Some(f),
        _ => None,
    }
}

// SpellAbility.isCurse: the target is restricted to opposing permanents.
fn curse(spec: &ChooseSpec) -> bool {
    object_filter(spec).is_some_and(|f| f.controller == Some(PlayerFilter::Opponent))
}

fn only_tap(act: Option<&ActivatedAbility>) -> bool {
    act.is_some_and(|a| matches!(a.mana_cost.costs(), [only] if only.requires_tap()))
}

fn has_mana_cost(g: &GameState, id: ObjectId, act: Option<&ActivatedAbility>) -> bool {
    match act {
        Some(a) => a
            .mana_cost
            .costs()
            .iter()
            .any(|c| c.mana_cost_ref().is_some()),
        None => g.object(id).is_some_and(|o| o.mana_cost.is_some()),
    }
}

// The target filter allows only lands.
fn land_filter(spec: &ChooseSpec) -> bool {
    object_filter(spec).is_some_and(|f| {
        f.card_types == [CardType::Land]
            || f.card_types.is_empty()
                && !f.subtypes.is_empty()
                && f.subtypes.iter().all(|s| s.is_land_subtype())
    })
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Logic {
    Plain,
    PoolExtraMana,
    PreventCombatDamage,
    RemoveBestAttacker,
}

fn logic(r: &Read, act: Option<&ActivatedAbility>) -> Logic {
    let spec = &r.untap.unwrap().target;
    let single = spec.count().max == Some(1) && spec.count().min == 1;
    if r.remove && curse(spec) {
        Logic::RemoveBestAttacker
    } else if r.prevent && object_filter(spec).is_some_and(|f| f.attacking) && !curse(spec) {
        Logic::PreventCombatDamage
    } else if only_tap(act) && single && !r.remove && !r.prevent && !r.phase && land_filter(spec) {
        Logic::PoolExtraMana
    } else {
        Logic::Plain
    }
}

fn creature(g: &GameState, id: ObjectId) -> bool {
    g.calculated_card_types(id).contains(&CardType::Creature)
}

// Card.getSVar("Targeting") == "Dies".
fn dies_when_targeted(g: &GameState, id: ObjectId) -> bool {
    g.current_abilities(id).is_some_and(|all| {
        all.iter().any(|a| {
            let AbilityKind::Triggered(t) = &a.kind else {
                return false;
            };
            t.trigger.downcast_ref::<BecomesTargetedTrigger>().is_some()
                && t.effects.segments.iter().any(|s| {
                    s.default_effects
                        .iter()
                        .any(|e| cards::instruction(e).0.effect_kind() == K::SacrificeTargetEffect)
                })
        })
    })
}

// Card.canUntap(controller, true) is false: the permanent stays tapped
// during its controller's next untap step.
fn no_auto_untap(g: &GameState, id: ObjectId) -> bool {
    let Some(controller) = g.current_controller(id) else {
        return false;
    };
    !g.can_untap_during_step(id, controller)
        || g.current_characteristics(id).is_some_and(|chars| {
            chars
                .static_abilities
                .iter()
                .any(|s| s.affects_untap() && s.is_active(g, id))
        })
}

// ComputerUtilCard.getMostExpensivePermanentAI keeps the last of equal
// value, counting the Auras its controller attached to it.
fn most_expensive(g: &GameState, list: &[ObjectId]) -> Option<ObjectId> {
    let mut best = None;
    let mut top = -1;
    for &id in list {
        let Some(o) = g.object(id) else { continue };
        let auras: i32 = g
            .battlefield
            .iter()
            .filter_map(|&a| {
                let aura = g.object(a)?;
                (aura.aura_attach_filter.is_some()
                    && aura.attached_to == Some(ironsmith::object::AttachmentTarget::Object(id))
                    && g.current_controller(a) == g.current_controller(id))
                .then(|| mana_value(aura) + 1)
            })
            .sum();
        let cmc = mana_value(o) + auras;
        if cmc >= top {
            top = cmc;
            best = Some(id);
        }
    }
    best
}

// An untap ability paid only by tapping that could untap `source`
// (Kiora's Follower untapping another Kiora's Follower).
fn mutual_untapper(g: &GameState, id: ObjectId, source: ObjectId) -> bool {
    let Some(controller) = g.current_controller(id) else {
        return false;
    };
    g.current_abilities(id).is_some_and(|all| {
        all.iter().any(|a| {
            let AbilityKind::Activated(act) = &a.kind else {
                return false;
            };
            only_tap(Some(act))
                && read(&act.effects).is_some_and(|r| r.untap.unwrap().target.is_target())
                && ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                    g,
                    &act.effects,
                    controller,
                    Some(id),
                    None,
                )
                .iter()
                .any(|req| req.legal_targets.contains(&Target::Object(source)))
        })
    })
}

struct Targeting<'a> {
    g: &'a GameState,
    p: PlayerId,
    id: ObjectId,
    act: Option<&'a ActivatedAbility>,
    curse: bool,
    remove_best: bool,
    trigger: bool,
    min: usize,
    max: usize,
}

impl Targeting<'_> {
    // UntapAi.untapPrefTargeting without a mandatory trigger. An empty
    // result accepts the ability without targets.
    fn preferred(&self, legal: &[Target], memory: &mut Memory) -> Option<Vec<ObjectId>> {
        let g = self.g;
        let p = self.p;
        let list: Vec<ObjectId> = g
            .battlefield
            .iter()
            .copied()
            .filter(|&x| {
                g.current_controller(x).is_some_and(|c| {
                    if self.curse {
                        g.are_opponents(p, c)
                    } else {
                        !g.are_opponents(p, c)
                    }
                })
            })
            .filter(|&x| legal.contains(&Target::Object(x)))
            .filter(|&x| {
                self.curse || g.current_controller(x) != Some(p) || !dies_when_targeted(g, x)
            })
            .collect();
        if list.is_empty() {
            return None;
        }
        let mut untap: Vec<ObjectId> = list
            .iter()
            .copied()
            .filter(|&x| self.remove_best || g.is_tapped(x))
            .filter(|&x| {
                let types = g.calculated_card_types(x);
                [CardType::Creature, CardType::Land, CardType::Artifact]
                    .iter()
                    .any(|t| types.contains(t))
            })
            .collect();
        if only_tap(self.act) {
            untap.retain(|&x| !mutual_untapper(g, x, self.id));
        }
        if !self.trigger {
            untap.retain(|&x| {
                !g.stack.iter().any(|s| {
                    s.targets.contains(&Target::Object(x))
                        && threat::on_stack(g, s).is_some_and(|plan| plan.primary == Role::Untap)
                })
            });
        }
        let mut chosen = vec![];
        while chosen.len() < self.max {
            let short = chosen.len() < self.min || chosen.is_empty();
            let choice = if untap.is_empty() {
                if short {
                    // ComputerUtil.activateForCost for a planeswalker's
                    // +loyalty ability in the second main phase.
                    let plus = self.act.is_some_and(|a| {
                        a.is_loyalty_ability
                            && g.turn.phase == Phase::NextMain
                            && costs::components(a.mana_cost.costs()).iter().any(|c| {
                                matches!(
                                    c,
                                    costs::Part::PutCounter(
                                        ironsmith::object::CounterType::Loyalty
                                    )
                                )
                            })
                    });
                    return plus.then(Vec::new);
                }
                break;
            } else {
                let stuck: Vec<_> = untap
                    .iter()
                    .copied()
                    .filter(|&x| no_auto_untap(g, x))
                    .collect();
                if !stuck.is_empty() {
                    evaluate::best(g, &stuck, memory)
                } else if untap.iter().all(|&x| creature(g, x)) {
                    evaluate::best(g, &untap, memory)
                } else if !has_mana_cost(g, self.id, self.act) || self.trigger {
                    most_expensive(g, &untap)
                } else {
                    None
                }
            };
            let Some(choice) = choice else {
                if short {
                    return None;
                }
                break;
            };
            untap.retain(|&x| x != choice);
            chosen.push(choice);
        }
        Some(chosen)
    }
}

// A permanent we control that adds mana, counted once.
fn mana_source(g: &GameState, id: ObjectId) -> bool {
    g.current_abilities(id).is_some_and(|all| {
        all.iter()
            .any(|a| matches!(&a.kind, AbilityKind::Activated(act) if act.mana_output.is_some()))
    }) || g.object(id).is_some_and(|o| {
        o.is_land()
            && o.subtypes
                .iter()
                .any(|&t| ironsmith::Ability::basic_land_mana(t).is_some())
    })
}

fn pool_extra_mana_ability(g: &GameState, id: ObjectId) -> bool {
    g.current_abilities(id).is_some_and(|all| {
        all.iter().any(|a| {
            let AbilityKind::Activated(act) = &a.kind else {
                return false;
            };
            read(&act.effects).is_some_and(|r| {
                r.untap.unwrap().target.is_target() && logic(&r, Some(act)) == Logic::PoolExtraMana
            })
        })
    })
}

enum Pool {
    No,
    Yes,
    // Tap this land for mana first, then untap it.
    Tap(ObjectId),
}

// UntapAi.doPoolExtraManaLogic. Mana sources each count as one mana of
// any color; ComputerUtilMana.hasEnoughManaSourcesToCast also counts tapped
// sources.
fn pool_extra_mana(g: &GameState, p: PlayerId, id: ObjectId, legal: &[Target]) -> Pool {
    if g.is_tapped(id) {
        return Pool::Yes;
    }
    let ours: Vec<ObjectId> = g
        .battlefield
        .iter()
        .copied()
        .filter(|&x| g.current_controller(x) == Some(p))
        .collect();
    let untappers = ours
        .iter()
        .filter(|&&x| !g.is_tapped(x) && pool_extra_mana_ability(g, x))
        .count() as i32;
    let sources: Vec<ObjectId> = ours
        .iter()
        .copied()
        .filter(|&x| mana_source(g, x))
        .collect();
    let all = sources.len() as i32;
    let untapped = sources.iter().filter(|&&x| !g.is_tapped(x)).count() as i32;
    if g.turn.active_player == p && g.turn.phase == Phase::NextMain {
        for &card in &g.players[p.index()].hand {
            let Some(o) = g.object(card) else { continue };
            if o.is_land() || !o.card_types.iter().any(|t| t.is_permanent_type()) {
                continue;
            }
            let Some(cost) = o.mana_cost.as_ref() else {
                continue;
            };
            let cmc = cost.mana_value().min(10000) as i32;
            if all >= cmc || untapped < cmc - untappers {
                continue;
            }
            let lands = |tapped: bool| {
                ours.iter().copied().find(|&x| {
                    g.object(x).is_some_and(|o| o.is_land())
                        && mana_source(g, x)
                        && g.is_tapped(x) == tapped
                        && legal.contains(&Target::Object(x))
                })
            };
            if lands(true).is_some() {
                return Pool::Yes;
            }
            return match lands(false) {
                Some(land) => Pool::Tap(land),
                None => Pool::No,
            };
        }
    }
    let next = g
        .upcoming_turn_player()
        .or_else(|| g.next_player_in_game_after(g.turn.active_player));
    if next == Some(p) && rank(g) >= DECLARE_BLOCKERS && rank(g) != 12 {
        Pool::Yes
    } else {
        Pool::No
    }
}

// ComputerUtilCombat.mostDangerousAttacker with abilities.
fn most_dangerous(g: &GameState, p: PlayerId, list: &[ObjectId]) -> Option<ObjectId> {
    let combat = g.combat.as_ref()?;
    let (mut damage_card, mut poison_card) = (None, None);
    let (mut damage_score, mut poison_score) = (0, 0);
    for &c in list {
        let b = body(g, c);
        let mut damage = if b.infect || !g.can_lose_life(p) {
            0
        } else {
            b.damage()
        };
        let mut poison = if b.infect { b.damage() } else { 0 };
        let blockers = combat.blockers.get(&c).map_or(&[][..], |v| v.as_slice());
        if !blockers.is_empty() || combat.blocked_attackers.contains(&c) {
            if !b.trample {
                continue;
            }
            let absorbed: i32 = blockers
                .iter()
                .map(|&x| g.calculated_toughness(x).unwrap_or(0))
                .sum();
            damage -= absorbed;
            poison -= absorbed;
        }
        if damage > damage_score {
            damage_score = damage;
            damage_card = Some(c);
        }
        if poison > poison_score {
            poison_score = poison;
            poison_card = Some(c);
        }
    }
    match (damage_card, poison_card) {
        (None, None) => None,
        (None, x) | (x, None) => x,
        (Some(d), Some(x)) => {
            let player = &g.players[p.index()];
            let life = f64::from(player.life) / f64::from(damage_score);
            let poison = f64::from(10 - player.poison_counters as i32) / f64::from(poison_score);
            Some(if life >= poison { d } else { x })
        }
    }
}

// UntapAi.doPreventCombatDamageLogic.
fn prevent_combat_damage(g: &GameState, p: PlayerId, legal: &[Target]) -> Option<ObjectId> {
    if !g.are_opponents(p, g.turn.active_player) {
        return None;
    }
    let combat = g.combat.as_ref()?;
    let list: Vec<ObjectId> = combat
        .attackers
        .iter()
        .map(|a| a.creature)
        .filter(|&x| legal.contains(&Target::Object(x)))
        .collect();
    if list.is_empty() || g.turn.step != Some(Step::DeclareBlockers) {
        return None;
    }
    most_dangerous(g, p, &list)
}

// RemoveFromCombatAi.chkDrawback for RemoveBestAttacker: we are among the
// defenders of the current combat.
fn defending(g: &GameState, p: PlayerId) -> bool {
    g.combat.is_some() && g.are_opponents(p, g.turn.active_player)
}

fn targeted(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    r: &Read,
    act: Option<&ActivatedAbility>,
    trigger: bool,
    plan: &mut Plan,
    memory: &mut Memory,
) -> bool {
    let spec = &r.untap.unwrap().target;
    let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
        g,
        program,
        p,
        Some(id),
        None,
    );
    let Some(req) = reqs.first() else {
        return false;
    };
    if req.chooser.is_some() {
        return false;
    }
    let legal = &req.legal_targets;
    let logic = logic(r, act);
    let mut chosen = None;
    match logic {
        Logic::PoolExtraMana => match pool_extra_mana(g, p, id, legal) {
            Pool::No => return false,
            Pool::Yes => {}
            // Java taps the land for mana before choosing it.
            Pool::Tap(land) => chosen = Some(vec![land]),
        },
        Logic::PreventCombatDamage => match prevent_combat_damage(g, p, legal) {
            Some(x) => chosen = Some(vec![x]),
            None => return false,
        },
        Logic::Plain | Logic::RemoveBestAttacker => {}
    }
    let chosen = match chosen {
        Some(c) => c,
        None => {
            let t = Targeting {
                g,
                p,
                id,
                act,
                curse: curse(spec),
                remove_best: logic == Logic::RemoveBestAttacker,
                trigger,
                min: req.min_targets,
                max: req.max_targets.unwrap_or(legal.len()),
            };
            match t.preferred(legal, memory) {
                Some(c) => c,
                None => return false,
            }
        }
    };
    // RemoveFromCombatAi.chkDrawback.
    if r.remove && !(logic == Logic::RemoveBestAttacker && defending(g, p)) {
        return false;
    }
    plan.announcement.targets = Some(chosen.into_iter().map(Target::Object).collect());
    true
}

// The Defined check: no defined card, or the first is our tapped card.
fn defined(g: &GameState, p: PlayerId, id: ObjectId, spec: &ChooseSpec) -> bool {
    let mut decisions = ironsmith::decision::SelectFirstDecisionMaker;
    let context = EffectContext::new(id, p, &mut decisions);
    let mut list = resolve_objects_from_spec(g, spec, &context).unwrap_or_default();
    // The triggering object of a trigger on this permanent is the
    // permanent itself, Forge's default Defined$ Self.
    if list.is_empty() && matches!(spec.base(), ChooseSpec::Tagged(_)) {
        list.push(id);
    }
    list.first()
        .is_none_or(|&x| g.is_tapped(x) && g.current_controller(x) == Some(p))
}

// UntapAllAi.canPlay.
fn all(g: &GameState, p: PlayerId, id: ObjectId, r: &Read, filter: ObjectFilter) -> bool {
    if !(r.remove || r.prevent || r.phase) {
        return false;
    }
    if r.phase && rank(g) < END_COMBAT {
        return false;
    }
    let mut decisions = ironsmith::decision::SelectFirstDecisionMaker;
    let context = EffectContext::new(id, p, &mut decisions);
    let list = resolve_objects_from_spec(g, &ChooseSpec::All(filter), &context).unwrap_or_default();
    // RemoveFromCombatAi.chkDrawback declines the subability.
    !r.remove
        && list.into_iter().any(|x| {
            g.battlefield.contains(&x)
                && g.is_tapped(x)
                && g.current_controller(x)
                    .is_some_and(|c| !g.are_opponents(p, c))
        })
}

/// UntapAi, UntapAllAi and RemoveFromCombatAi for a program led by an
/// untap or a removal from combat.
pub(super) fn score(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    act: Option<&ActivatedAbility>,
    plan: &mut Plan,
    memory: &mut Memory,
) -> Option<i32> {
    if plan.tap_or_untap || !plan.modes.is_empty() {
        return None;
    }
    // RemoveFromCombatAi.canPlay: only Gideon Jura, never voluntarily.
    if removes_from_combat(program) {
        return Some(0);
    }
    let r = read(program)?;
    let spec = r.untap.unwrap().target.clone();
    let willing = if spec.is_target() {
        targeted(g, p, id, program, &r, act, false, plan, memory)
    } else if let Some(filter) = match (spec.base(), &r.tagged) {
        (ChooseSpec::All(f), _) => Some(f.clone()),
        (ChooseSpec::Tagged(_), Some(f)) => Some(f.clone()),
        _ => None,
    } {
        all(g, p, id, &r, filter)
    } else {
        defined(g, p, id, &spec) && !r.remove
    };
    Some(if willing { 500 } else { 0 })
}

fn program_of(g: &GameState, id: ObjectId) -> Option<&ResolutionProgram> {
    if let Some(entry) = g
        .stack
        .iter()
        .rev()
        .find(|s| s.ability_id == Some(id) || s.object_id == id)
    {
        return entry.ability_effects.as_ref();
    }
    let o = g.object(id)?;
    if o.zone != Zone::Battlefield {
        return None;
    }
    o.abilities.iter().find_map(|a| match &a.kind {
        AbilityKind::Triggered(t) => Some(&t.effects),
        _ => None,
    })
}

/// UntapAi.doTriggerNoCost for an optional trigger, followed by the
/// drawbacks: RemoveFromCombatAi declines without RemoveBestAttacker.
pub(crate) fn confirm(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    memory: &mut Memory,
) -> Option<bool> {
    let program = program_of(g, id)?;
    let r = read(program)?;
    if r.prevent || r.phase || r.tagged.is_some() {
        return None;
    }
    let spec = r.untap.unwrap().target.clone();
    if spec.is_target() {
        let mut plan = Plan::default();
        return Some(targeted(
            g, p, id, program, &r, None, true, &mut plan, memory,
        ));
    }
    if matches!(spec.base(), ChooseSpec::All(_)) {
        return None;
    }
    Some(defined(g, p, id, &spec) && !r.remove)
}

/// PlayerControllerAi.chooseBinary for UntapOrLeaveTapped. The static
/// "You may choose not to untap" and an effect lasting for as long as the
/// source remains tapped give AIUntapPreference BetterTgtThanRemembered for
/// bonuses. A control change keeps Forge's default: stay tapped while the
/// creature remains.
pub(crate) fn untap_step(g: &GameState, c: &BooleanContext) -> Option<bool> {
    let id = c.source?;
    let o = g.object(id)?;
    if o.zone != Zone::Battlefield
        || !g.is_tapped(id)
        || !c.description.ends_with("during your untap step")
        || !g.current_characteristics(id).is_some_and(|chars| {
            chars
                .static_abilities
                .iter()
                .any(|s| s.id() == Key::MayChooseNotToUntapDuringUntapStep)
        })
    {
        return None;
    }
    // Forge's default is to untap unless a gain-control target is in play;
    // ControlGainEffect and PumpEffect (Duration$ UntilUntaps) record those
    // targets. Locks (Amber Prison's Effect), Animate and PumpAll record
    // none, so they keep the default. Pumps carry BetterTgtThanRemembered on
    // every scripted card but Tawnos's Weaponry (see NOTICE.md).
    use ironsmith::Modification as M;
    let p = c.player;
    let mut control = None;
    let mut bonus = None;
    for e in g.effect_store.continuous_effects.effects() {
        if e.source != id || e.duration != ironsmith::Until::SourceUntaps {
            continue;
        }
        let EffectTarget::Specific(x) = e.applies_to else {
            continue;
        };
        match e.modification {
            M::ChangeController(_) | M::ChangeControllerToEffectController => {
                control.get_or_insert(x);
            }
            M::ModifyPower(_)
            | M::ModifyToughness(_)
            | M::ModifyPowerToughness { .. }
            | M::ModifyPowerToughnessValue { .. }
            | M::AddAbility(_)
            | M::AddAbilityGeneric(_) => {
                bonus.get_or_insert(x);
            }
            _ => {}
        }
    }
    if let Some(rem) = control {
        return Some(!g.battlefield.contains(&rem));
    }
    let Some(rem) = bonus else {
        return Some(true);
    };
    if !g.battlefield.contains(&rem)
        || g.current_controller(rem)
            .is_some_and(|x| g.are_opponents(p, x))
    {
        return Some(true);
    }
    let threshold = body(g, rem).value + 30;
    Some(g.battlefield.iter().any(|&x| {
        x != rem
            && g.current_controller(x) == Some(p)
            && creature(g, x)
            && body(g, x).value > threshold
    }))
}
