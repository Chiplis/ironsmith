// SPDX-License-Identifier: GPL-3.0-or-later
//! PlayerControllerAi coin and die decisions. IronSmith rolls the dice and
//! coins. Only choices made by the player advance the controller's RNG.
use super::*;
use ironsmith::{
    ChooseSpec,
    effects::{
        DealDamageEffect, FlipCoinEffect, IfEffect, PhaseOutEffect, RepeatProcessPromptEffect,
        RollDieEffect,
        continuous::{ApplyContinuousEffect, RuntimeModification},
    },
};
use ironsmith_core::effect::EffectPredicate;

pub(super) fn confirm(g: &GameState, c: &BooleanContext) -> Option<bool> {
    if !c.description.contains(" (rolled ") && !c.description.starts_with("Die result ") {
        return repeat_roll(g, c);
    }
    let src = g.object(c.source?)?;
    src.abilities.iter().find_map(|a| {
        let AbilityKind::Static(s) = &a.kind else {
            return None;
        };
        let spec = s.die_roll_result_adjustment_spec()?;
        // Forge always selects a swap but skips paid rerolls and adjustments.
        Some(spec.exchange_with_source_base_pt)
    })
}

pub(super) fn option(c: &SelectOptionsContext, m: &mut Memory) -> Option<usize> {
    if c.min != 1 || c.max != 1 || c.options.is_empty() {
        return None;
    }
    let legal = || c.options.iter().filter(|o| o.legal);
    if let [a, b] = c.options.as_slice() {
        let pair = [a.description.as_str(), b.description.as_str()];
        if matches!(pair, ["Heads", "Tails"] | ["Tails", "Heads"]) {
            if !a.legal || !b.legal {
                return legal().next().map(|o| o.index);
            }
            let heads = m.bits(1) != 0;
            return Some(if (pair[0] == "Heads") == heads {
                a.index
            } else {
                b.index
            });
        }
        if pair
            .iter()
            .all(|s| s.starts_with("Keep Heads (") || s.starts_with("Keep Tails ("))
        {
            // FlipCoinEffect passes BOTH_CHOICES and call=true when both
            // faces occur, even with NoCall. Its true result means Heads.
            // Equal faces can have different individual calls in IronSmith.
            return legal()
                .min_by_key(|o| {
                    (
                        !o.description.starts_with("Keep Heads ("),
                        !o.description.ends_with("(win)"),
                    )
                })
                .map(|o| o.index);
        }
    }
    if !c.options.iter().all(|o| {
        let s = o.description.as_str();
        (s.starts_with("Ignore die ") && s.contains(" (rolled "))
            || (s.starts_with("Die ") && s.contains(" (result "))
            || matches!(
                s,
                "Exchange with base power" | "Exchange with base toughness"
            )
    }) {
        return None;
    }
    let count = legal().count();
    let index = if count > 1 {
        m.roll(count as u64) as usize
    } else {
        0
    };
    legal().nth(index).map(|o| o.index)
}

// FlipACoinAi and RollDiceAi read their AILogic from the card script.
// IronSmith recognizes the logic from the compiled flip or roll and the
// effects of its results.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Flip {
    // Frenetic Efreet: winning phases the source out.
    PhaseOut,
    // Goblin Bangchuckers: winning deals damage to any target.
    Bangchuckers,
    // Orcish Captain: the flip modifies a target creature.
    KillOrcs,
}

fn instructions(
    program: &ironsmith::resolution::ResolutionProgram,
) -> impl Iterator<Item = &ironsmith::Effect> {
    program
        .segments
        .iter()
        .flat_map(|s| &s.default_effects)
        .map(cards::instruction)
}

fn flip(program: &ironsmith::resolution::ResolutionProgram) -> Option<Flip> {
    let mut effects = instructions(program).filter(|e| {
        e.0.effect_kind() != ironsmith_core::effect_capabilities::EffectKind::TargetOnlyEffect
    });
    let coin = effects.next()?.downcast_ref::<FlipCoinEffect>()?;
    if coin.count != 1 || coin.count_value.is_some() {
        return None;
    }
    let (mut won, mut lost) = (vec![], vec![]);
    for e in effects {
        let branch = e.downcast_ref::<IfEffect>()?;
        let list = match branch.predicate {
            EffectPredicate::Happened => &mut won,
            EffectPredicate::DidNotHappen => &mut lost,
            _ => return None,
        };
        list.extend(branch.then.iter().map(cards::instruction));
    }
    let [win] = won.as_slice() else {
        return None;
    };
    if win
        .downcast_ref::<PhaseOutEffect>()
        .is_some_and(|x| matches!(x.spec.base(), ChooseSpec::Source))
    {
        return Some(Flip::PhaseOut);
    }
    let damages_source = |e: &&ironsmith::Effect| {
        e.downcast_ref::<DealDamageEffect>()
            .is_some_and(|d| matches!(d.target.base(), ChooseSpec::Source))
    };
    if win
        .downcast_ref::<DealDamageEffect>()
        .is_some_and(|d| matches!(d.target.base(), ChooseSpec::AnyTarget))
        && lost.iter().any(damages_source)
    {
        return Some(Flip::Bangchuckers);
    }
    let targeted = |e: &&ironsmith::Effect| {
        e.downcast_ref::<ApplyContinuousEffect>()
            .and_then(|a| a.target_spec.as_ref())
            .is_some_and(|t| !matches!(t.base(), ChooseSpec::Source))
    };
    (targeted(win) && lost.iter().all(targeted)).then_some(Flip::KillOrcs)
}

fn activated(
    g: &GameState,
    id: ObjectId,
    shape: impl Fn(&ironsmith::resolution::ResolutionProgram) -> bool,
) -> Option<&ironsmith::resolution::ResolutionProgram> {
    let source = g.object(id)?;
    if source.zone != Zone::Battlefield {
        return None;
    }
    source.abilities.iter().find_map(|a| match &a.kind {
        AbilityKind::Activated(act) if !act.is_mana_ability() && shape(&act.effects) => {
            Some(&act.effects)
        }
        _ => None,
    })
}

/// FlipACoinAi.checkApiLogic. None leaves the default, which plays any flip
/// with a legal number of targets.
pub(super) fn flip_willing(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    announcement: &mut Option<Vec<Target>>,
) -> Option<bool> {
    let program = activated(g, id, |x| flip(x).is_some())?;
    let logic = flip(program)?;
    if logic == Flip::PhaseOut {
        // predictThreatenedObjects with a FlipACoin saviour considers
        // lethal damage on the stack, not destruction.
        return Some(spell::threat::on_board(g, id, Role::Burn(0)));
    }
    // Bangchuckers and KillOrcs wait for an end step.
    if g.turn.phase != Phase::Ending {
        return Some(false);
    }
    let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
        g,
        program,
        p,
        Some(id),
        None,
    );
    let [req] = reqs.as_slice() else {
        return Some(false);
    };
    let legal = |t: &Target| req.legal_targets.contains(t);
    let foes: Vec<_> = opponents(g, p).map(|o| o.id).collect();
    if logic == Flip::Bangchuckers
        && let Some(&o) = foes
            .iter()
            .find(|&&o| legal(&Target::Player(o)) && g.can_lose_life(o) && g.can_lose_game(o))
    {
        *announcement = Some(vec![Target::Player(o)]);
        return Some(true);
    }
    // ai.getOpponents().getCreaturesInPlay(), opponents in turn order.
    let creature = foes.iter().find_map(|&o| {
        g.battlefield.iter().copied().find(|&c| {
            !g.is_phased_out(c)
                && g.current_controller(c) == Some(o)
                && g.calculated_card_types(c).contains(&CardType::Creature)
                && legal(&Target::Object(c))
        })
    });
    *announcement = creature.map(|c| vec![Target::Object(c)]);
    Some(creature.is_some())
}

/// RollDiceAi.checkApiLogic for an activated roll without a recognized
/// logic: a cost with mana or {T} waits for the end step before our turn,
/// and any other cost (sacrifice, loyalty, tapping another permanent) is
/// always paid. Spells keep the shared timing gate.
pub(super) fn roll_by_cost(
    g: &GameState,
    p: PlayerId,
    act: &ironsmith::ability::ActivatedAbility,
) -> Option<bool> {
    let program = &act.effects;
    if !instructions(program)
        .next()
        .is_some_and(|e| e.downcast_ref::<RollDieEffect>().is_some())
        || combat_roll(program)
    {
        return None;
    }
    let paid = act.mana_cost.costs().iter().any(|c| {
        c.mana_cost_ref().is_some() || c.dynamic_mana_cost_ref().is_some() || c.requires_tap()
    });
    Some(
        !paid
            || g.turn.step == Some(Step::End)
                && g.next_player_in_game_after(g.turn.active_player) == Some(p),
    )
}

// RollDiceAi's Combat logic, recognized by a roll that pumps the source
// by its result (Ground Pounder).
fn combat_roll(program: &ironsmith::resolution::ResolutionProgram) -> bool {
    let mut effects = instructions(program);
    effects
        .next()
        .is_some_and(|e| e.downcast_ref::<RollDieEffect>().is_some())
        && effects.any(|e| {
            e.downcast_ref::<ApplyContinuousEffect>().is_some_and(|a| {
                a.target_spec
                    .as_ref()
                    .is_some_and(|t| matches!(t.base(), ChooseSpec::Source))
                    && a.runtime_modifications.iter().any(|m| {
                        matches!(m, RuntimeModification::ModifyPowerToughness { power, .. }
                            if matches!(power.unhinted(), ironsmith::Value::EffectValue(_)))
                    })
            })
        })
}

/// RollDiceAi.checkApiLogic for the Combat logic: the source is attacking
/// unblocked or blocking.
pub(super) fn roll_willing(g: &GameState, id: ObjectId) -> Option<bool> {
    activated(g, id, combat_roll)?;
    let Some(c) = g.combat.as_ref().filter(|_| g.turn.phase == Phase::Combat) else {
        return Some(false);
    };
    let attacking = c.attackers.iter().any(|a| a.creature == id);
    let blocked =
        c.blocked_attackers.contains(&id) || c.blockers.get(&id).is_some_and(|b| !b.is_empty());
    let unblocked = c.block_declaration_complete && !blocked;
    let blocking = c.blockers.values().any(|b| b.contains(&id));
    Some(attacking && unblocked || blocking)
}

/// RepeatAi.confirmAction declines an optional repeat. Delina, Wild Mage's
/// trigger offers another roll.
fn repeat_roll(g: &GameState, c: &BooleanContext) -> Option<bool> {
    let o = g.object(c.source?)?;
    o.abilities
        .iter()
        .any(|a| match &a.kind {
            AbilityKind::Triggered(t) => repeats_roll(&t.effects),
            _ => false,
        })
        .then_some(false)
}

fn repeats_roll(program: &ironsmith::resolution::ResolutionProgram) -> bool {
    fn visit(e: &ironsmith::Effect, inside: bool, depth: usize) -> bool {
        if depth > 32 {
            return false;
        }
        if inside && e.downcast_ref::<RollDieEffect>().is_some() {
            return true;
        }
        let inside = inside
            || e.downcast_ref::<ironsmith::effects::RepeatProcessEffect>()
                .is_some();
        let mut found = false;
        e.visit_child_effects(&mut |child| found |= visit(child, inside, depth + 1));
        found
    }
    let prompt = |e: &ironsmith::Effect| {
        fn has(e: &ironsmith::Effect, depth: usize) -> bool {
            if depth > 32 {
                return false;
            }
            if e.downcast_ref::<RepeatProcessPromptEffect>().is_some() {
                return true;
            }
            let mut found = false;
            e.visit_child_effects(&mut |child| found |= has(child, depth + 1));
            found
        }
        has(e, 0)
    };
    let all = || program.segments.iter().flat_map(|s| &s.default_effects);
    all().any(|e| visit(e, false, 0)) && all().any(prompt)
}
