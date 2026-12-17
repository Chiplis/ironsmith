// SPDX-License-Identifier: GPL-3.0-or-later
//! TapAi, TapAiBase and TapAllAi: the play window, the preferred targets
//! and the comparison of affected permanents. ComputerUtil.activateForCost
//! reads the AITapDown hint from upkeep and end step triggers that count
//! untapped lands. The shape is read from the compiled program. Other
//! programs keep the general strategy. See NOTICE.md.
use super::*;
use ironsmith::{
    ObjectFilter, Value,
    ability::{ActivatedAbility, ActivationTiming},
    effects::{
        DealDamageEffect, EffectContext, ResolvedTarget, SequenceEffect, TagMatchingObjectsEffect,
        TapEffect, TargetOnlyEffect,
    },
    triggers::{
        BecomesTargetedTrigger, BeginningOfDrawStepTrigger, BeginningOfEndStepTrigger,
        BeginningOfUpkeepTrigger,
    },
};
use ironsmith_core::TurnHistoryCount;

enum Shape {
    // TapAiBase targeting.
    Targeted,
    // TapAi with Defined: the tapped objects are fixed by the effect.
    Defined(ChooseSpec),
    // TapAllAi. `player` records a targeted player.
    All { filter: ObjectFilter, player: bool },
}

#[derive(Default)]
struct Reader {
    taps: Vec<ChooseSpec>,
    tagged: Option<ObjectFilter>,
    player: bool,
}

impl Reader {
    fn visit(&mut self, e: &Effect, depth: u8) -> Option<()> {
        if depth >= 32 {
            return None;
        }
        let e = cards::instruction(e);
        if let Some(seq) = e.downcast_ref::<SequenceEffect>() {
            for child in &seq.effects {
                self.visit(child, depth + 1)?;
            }
        } else if let Some(t) = e.downcast_ref::<TargetOnlyEffect>() {
            if !t.target.is_target()
                || t.chooser.is_some()
                || !matches!(t.target.base(), ChooseSpec::Player(_))
            {
                return None;
            }
            self.player = true;
        } else if let Some(t) = e.downcast_ref::<TagMatchingObjectsEffect>() {
            if self.tagged.is_some() {
                return None;
            }
            self.tagged = Some(t.filter.clone());
        } else if let Some(t) = e.downcast_ref::<TapEffect>() {
            if t.actor.is_some() {
                return None;
            }
            self.taps.push(t.target.clone());
        } else {
            return None;
        }
        Some(())
    }
}

fn read(program: &ResolutionProgram) -> Option<Shape> {
    let [segment] = program.segments.as_slice() else {
        return None;
    };
    if !segment.self_replacements.is_empty() {
        return None;
    }
    let mut r = Reader::default();
    for e in &segment.default_effects {
        r.visit(e, 0)?;
    }
    let [spec] = r.taps.as_slice() else {
        return None;
    };
    if spec.is_target() {
        return (!r.player && r.tagged.is_none()).then_some(Shape::Targeted);
    }
    let filter = match (spec.base(), r.tagged) {
        (ChooseSpec::All(filter), _) => filter.clone(),
        (ChooseSpec::Tagged(_), Some(filter)) => filter,
        (ChooseSpec::Source | ChooseSpec::SpecificObject(_), None) if !r.player => {
            return Some(Shape::Defined(spec.clone()));
        }
        _ => return None,
    };
    Some(Shape::All {
        filter,
        player: r.player,
    })
}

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
const BEGIN_COMBAT: u8 = 4;
const DECLARE_ATTACKERS: u8 = 5;
const DECLARE_BLOCKERS: u8 = 6;

fn ready(g: &GameState, id: ObjectId) -> bool {
    g.calculated_card_types(id).contains(&CardType::Creature)
        && !g.is_tapped(id)
        && g.can_attack(id)
        && g.object(id).is_some_and(|o| {
            !o.has_static_ability_id(Key::Defender)
                && !o.has_static_ability_id(Key::CantAttack)
                && (!g.is_summoning_sick(id) || o.has_static_ability_id(Key::Haste))
        })
}

fn creature(g: &GameState, id: ObjectId) -> bool {
    g.calculated_card_types(id).contains(&CardType::Creature)
}

// An activated ability, including a mana ability, with a tap cost.
fn has_tap_ability(g: &GameState, id: ObjectId) -> bool {
    let tap = |a: &ironsmith::Ability| {
        matches!(&a.kind, AbilityKind::Activated(act)
            if act.mana_cost.costs().iter().any(|c| c.requires_tap()))
    };
    g.current_abilities(id)
        .is_some_and(|all| all.iter().any(tap))
        || g.object(id).is_some_and(|o| {
            o.is_land()
                && o.subtypes
                    .iter()
                    .any(|&t| ironsmith::Ability::basic_land_mana(t).is_some_and(|a| tap(&a)))
        })
}

// Card.getSVar("Targeting") == "Dies": the permanent is sacrificed when
// it becomes the target of a spell or ability.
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

// A filter that a phase trigger reads to punish untapped permanents.
fn untapped_filter(e: &Effect, out: &mut Vec<ObjectFilter>, lands: &mut bool, depth: u8) {
    if depth >= 32 {
        return;
    }
    let inner = cards::instruction(e);
    if let Some(d) = inner.downcast_ref::<DealDamageEffect>() {
        match d.amount.unhinted() {
            Value::Count(filter) if filter.untapped => out.push(filter.clone()),
            Value::TurnHistoryCount(TurnHistoryCount::UntappedLandsAtTurnStart(_)) => *lands = true,
            _ => {}
        }
    }
    if let Some(t) = inner.downcast_ref::<TapEffect>()
        && let ChooseSpec::All(filter) = t.target.base()
        && filter.untapped
    {
        out.push(filter.clone());
    }
    inner.visit_child_effects(&mut |child| untapped_filter(child, out, lands, depth + 1));
}

// SVar AITapDown: a continuous effect grants it to the permanents whose
// untapped status an upkeep, draw or end step trigger punishes.
fn tap_down(g: &GameState, host: ObjectId) -> bool {
    let Some(o) = g.object(host) else {
        return false;
    };
    let types = g.calculated_card_types(host);
    g.battlefield.iter().any(|&id| {
        g.current_abilities(id).is_some_and(|all| {
            all.iter().any(|a| {
                let AbilityKind::Triggered(t) = &a.kind else {
                    return false;
                };
                if t.trigger
                    .downcast_ref::<BeginningOfUpkeepTrigger>()
                    .is_none()
                    && t.trigger
                        .downcast_ref::<BeginningOfEndStepTrigger>()
                        .is_none()
                    && t.trigger
                        .downcast_ref::<BeginningOfDrawStepTrigger>()
                        .is_none()
                {
                    return false;
                }
                let mut filters = vec![];
                let mut lands = false;
                for s in &t.effects.segments {
                    for e in &s.default_effects {
                        untapped_filter(e, &mut filters, &mut lands, 0);
                    }
                }
                lands && types.contains(&CardType::Land)
                    || filters.iter().any(|f| {
                        f.card_types.iter().all(|c| types.contains(c))
                            && (f.subtypes.is_empty()
                                || f.subtypes.iter().any(|s| o.subtypes.contains(s)))
                    })
            })
        })
    })
}

// ComputerUtil.activateForCost for a tap cost with the AITapDown hint.
fn activate_for_cost(g: &GameState, id: ObjectId, act: Option<&ActivatedAbility>) -> bool {
    act.is_some_and(|a| a.mana_cost.costs().iter().any(|c| c.requires_tap())) && tap_down(g, id)
}

// ComputerUtilCard.getMostExpensivePermanentAI keeps the last of equal
// value, counting the auras its controller attached to it.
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

fn best_creature(g: &GameState, list: &[ObjectId], memory: &mut Memory) -> Option<ObjectId> {
    let units: Vec<_> = list.iter().copied().filter(|&x| creature(g, x)).collect();
    if units.is_empty() {
        return None;
    }
    evaluate::best(g, &units, memory)
}

struct Choice<'a> {
    g: &'a GameState,
    p: PlayerId,
    id: ObjectId,
    min: usize,
    max: usize,
    x_paid: bool,
}

impl Choice<'_> {
    // ComputerUtil.shouldCastLessThanMax.
    fn less_than_max(&self, memory: &mut Memory) -> bool {
        self.x_paid
            || (timing::Timing {
                g: self.g,
                p: self.p,
                id: self.id,
                instant: true,
            })
            .in_danger(memory)
    }

    // TapAiBase.tapPrefTargeting without a triggered source.
    fn preferred(
        &self,
        legal: &[Target],
        act: Option<&ActivatedAbility>,
        memory: &mut Memory,
    ) -> Option<Vec<ObjectId>> {
        let g = self.g;
        let p = self.p;
        let targetable: Vec<ObjectId> = opponents(g, p)
            .flat_map(|q| {
                g.battlefield
                    .iter()
                    .copied()
                    .filter(move |&x| g.current_controller(x) == Some(q.id))
            })
            .filter(|&x| legal.contains(&Target::Object(x)))
            .filter(|&x| creature(g, x) || has_tap_ability(g, x))
            .collect();
        let mut list: Vec<_> = targetable
            .iter()
            .copied()
            .filter(|&x| !g.is_tapped(x))
            .collect();
        if list.is_empty() && activate_for_cost(g, self.id, act) {
            list = targetable;
        }
        // Exclude permanents already targeted by a tap on the stack.
        list.retain(|&x| {
            !g.stack.iter().any(|s| {
                s.targets.contains(&Target::Object(x))
                    && threat::on_stack(g, s).is_some_and(|plan| plan.primary == Role::Tap)
            })
        });
        if list.is_empty() {
            return None;
        }
        let own = g.turn.active_player == p;
        let phase = rank(g);
        let mut chosen = vec![];
        let mut good = false;
        while chosen.len() < self.max {
            let short = chosen.len() < self.min || self.min == 0 && chosen.is_empty();
            if list.is_empty() {
                if short || !good && !self.less_than_max(memory) {
                    return None;
                }
                break;
            }
            let opp = multiplayer::preferred(g, p, false, memory);
            let killed: Vec<_> = list
                .iter()
                .copied()
                .filter(|&x| dies_when_targeted(g, x))
                .collect();
            let choice = if let Some(prime) = best_creature(g, &killed, memory) {
                good = true;
                Some(prime)
            } else if own && phase < DECLARE_BLOCKERS {
                let attackers: Vec<_> = g
                    .battlefield
                    .iter()
                    .copied()
                    .filter(|&x| x != self.id && g.current_controller(x) == Some(p) && ready(g, x))
                    .collect();
                let blockers: Vec<_> = list
                    .iter()
                    .copied()
                    .filter(|&b| {
                        creature(g, b)
                            && !g.is_tapped(b)
                            && g.can_block(b)
                            && attackers.iter().any(|&a| combat::legal_block(g, a, b))
                    })
                    .collect();
                if !attackers.is_empty() && !blockers.is_empty() {
                    best_creature(g, &blockers, memory)
                } else {
                    // castSpellInMain1 reads SVars (PlayMain1, BuffedBy) and
                    // Pump, PumpAll or Encode subabilities, absent here.
                    None
                }
            } else if opp.is_some_and(|o| g.turn.active_player == o) && phase < DECLARE_ATTACKERS {
                if list.iter().any(|&x| creature(g, x)) {
                    let units: Vec<_> = list.iter().copied().filter(|&x| ready(g, x)).collect();
                    best_creature(g, &units, memory)
                } else {
                    most_expensive(g, &list)
                }
            } else {
                most_expensive(g, &list)
            };
            let Some(choice) = choice else {
                if short || !self.less_than_max(memory) {
                    return None;
                }
                break;
            };
            list.retain(|&x| x != choice);
            chosen.push(choice);
        }
        (!chosen.is_empty()).then_some(chosen)
    }
}

fn opponent_window(g: &GameState, p: PlayerId) -> bool {
    g.are_opponents(p, g.turn.active_player) && rank(g) < DECLARE_ATTACKERS
}

// TapAi.checkApiLogic before the AILogic and targeting checks.
fn window(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    act: Option<&ActivatedAbility>,
    memory: &Memory,
) -> bool {
    if opponent_window(g, p) {
        return true;
    }
    if g.turn.active_player == p {
        let sorcery = match act {
            Some(a) => a.timing == ActivationTiming::SorcerySpeed,
            None => g.object(id).is_some_and(|o| {
                !o.card_types.contains(&CardType::Instant) && !o.has_static_ability_id(Key::Flash)
            }),
        };
        let phase = rank(g);
        if sorcery && phase < BEGIN_COMBAT {
            return true;
        }
        return phase < DECLARE_BLOCKERS && memory.profile.settings().aggro;
    }
    // SpellAbilityAi.playReusable. A spell without buyback never qualifies.
    act.is_some_and(|a| costs::reusable(g, p, id, a))
}

// TapAllAi.checkApiLogic.
fn all(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    filter: &ObjectFilter,
    player: bool,
    plan: &mut Plan,
) -> i32 {
    if rank(g) > BEGIN_COMBAT {
        return 0;
    }
    // Player.getStrongestOpponent keeps the first of the highest life.
    let Some(opp) = opponents(g, p)
        .min_by_key(|q| std::cmp::Reverse(q.life))
        .map(|q| q.id)
    else {
        return 0;
    };
    let mut decisions = ironsmith::decision::SelectFirstDecisionMaker;
    let mut context = EffectContext::new(id, p, &mut decisions);
    if player {
        context = context.with_targets(vec![ResolvedTarget::Player(opp)]);
    }
    let Ok(hits) = resolve_objects_from_spec(g, &ChooseSpec::All(filter.clone()), &context) else {
        return 0;
    };
    let hits: Vec<_> = hits
        .into_iter()
        .filter(|&x| {
            g.battlefield.contains(&x)
                && !g.is_tapped(x)
                && (!player || g.current_controller(x) == Some(opp))
        })
        .collect();
    let theirs = hits
        .iter()
        .filter(|&&x| g.current_controller(x) == Some(opp))
        .count();
    let ours = hits
        .iter()
        .filter(|&&x| g.current_controller(x) == Some(p))
        .count();
    if hits.is_empty() || theirs <= ours {
        return 0;
    }
    if g.turn.active_player == p
        && !g
            .battlefield
            .iter()
            .any(|&x| g.current_controller(x) == Some(p) && ready(g, x))
    {
        return 0;
    }
    if player {
        plan.announcement.targets = Some(vec![Target::Player(opp)]);
    }
    500
}

/// TapAi, TapAiBase and TapAllAi for a program that only taps.
pub(super) fn score(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    act: Option<&ActivatedAbility>,
    plan: &mut Plan,
    memory: &mut Memory,
) -> Option<i32> {
    if plan.tap_or_untap || !plan.modes.is_empty() || plan.strategy != special::Sequence::Other {
        return None;
    }
    // Timing::reusable handles an ability whose only cost is the tap.
    if let Some(a) = act
        && let [only] = a.mana_cost.costs()
        && only.requires_tap()
    {
        return None;
    }
    let shape = read(program)?;
    if let Shape::All { filter, player } = &shape {
        return Some(all(g, p, id, filter, *player, plan));
    }
    if !window(g, p, id, act, memory) {
        return Some(0);
    }
    match shape {
        Shape::Targeted => {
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
            if req.chooser.is_some() {
                return None;
            }
            let mut min = req.min_targets;
            let mut max = req.max_targets.unwrap_or(req.legal_targets.len());
            let mut x_paid = false;
            // TargetMin$ X with Count$xPaid: pay the maximum X first.
            if let Some(cost) = g.object(id).and_then(|o| o.mana_cost.as_deref())
                && act.is_none()
                && cost.has_x()
                && program_x_targets(program)
            {
                let x = choices::payable_x(g, p, id, req.legal_targets.len() as u32, Some(memory))
                    .unwrap_or(0);
                plan.pay_x = Some(x);
                plan.announcement.x = Some(x);
                (min, max) = (x as usize, x as usize);
                x_paid = x > 0;
            }
            let chooser = Choice {
                g,
                p,
                id,
                min,
                max,
                x_paid,
            };
            let Some(chosen) = chooser.preferred(&req.legal_targets, act, memory) else {
                return Some(0);
            };
            plan.announcement.targets = Some(chosen.into_iter().map(Target::Object).collect());
            Some(500)
        }
        Shape::Defined(spec) => {
            let mut decisions = ironsmith::decision::SelectFirstDecisionMaker;
            let context = EffectContext::new(id, p, &mut decisions);
            let tapped = resolve_objects_from_spec(g, &spec, &context).unwrap_or_default();
            let value: i32 = tapped
                .iter()
                .filter(|&&x| g.battlefield.contains(&x) && !g.is_tapped(x))
                .map(|&x| body(g, x).value.max(1))
                .sum();
            Some(if value > 0 { 500 } else { 0 })
        }
        Shape::All { .. } => None,
    }
}

// The target count of the tap is the X paid for the spell.
fn program_x_targets(program: &ResolutionProgram) -> bool {
    program.segments.iter().any(|s| {
        s.default_effects.iter().any(|e| {
            cards::instruction(e)
                .downcast_ref::<TapEffect>()
                .is_some_and(|t| t.target.count().dynamic_x)
        })
    })
}
