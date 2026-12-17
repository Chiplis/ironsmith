// SPDX-License-Identifier: GPL-3.0-or-later
//! BecomesBlockedAi, MustBlockAi, ClashAi, BranchAi (BranchCounter and
//! TgtAttacker), VentureAi, LearnAi and RestartGameAi. Forge selects these
//! by API and AILogic$; the port recognizes them from compiled instructions.
use super::*;
use ironsmith::{
    Effect, PlayerFilter,
    effect::Restriction,
    effects::{CantEffect, ClashEffect, CounterEffect, MayEffect, UnlessPaysEffect},
    resolution::ResolutionProgram,
};
use ironsmith_core::{effect_capabilities::EffectKind as K, value_model::Condition};

fn walk(e: &Effect, test: &mut dyn FnMut(&Effect) -> bool, depth: u8) -> bool {
    if depth > 32 {
        return false;
    }
    let inner = cards::instruction(e);
    if test(inner) {
        return true;
    }
    let mut found = false;
    inner.visit_child_effects(&mut |child| found = found || walk(child, test, depth + 1));
    found
}

fn any(program: &ResolutionProgram, mut test: impl FnMut(&Effect) -> bool) -> bool {
    program.segments.iter().any(|s| {
        s.default_effects
            .iter()
            .chain(
                s.self_replacements
                    .iter()
                    .flat_map(|b| &b.replacement_effects),
            )
            .any(|e| walk(e, &mut test, 0))
    })
}

// The program's head instruction: Forge picks the handler by the top-level
// API only, so a venture or lure in a sub-ability doesn't select it. The
// compiled program splits a Forge instruction's targeting into a leading
// target selection (optional for "you may"), and wraps the action in the
// matching May/If, so the head is the first action past those.
fn head(program: &ResolutionProgram) -> Option<&Effect> {
    program
        .segments
        .first()?
        .default_effects
        .iter()
        .map(cards::instruction)
        .find(|e| !selects(e, 0))
}

fn selects(e: &Effect, depth: u8) -> bool {
    if kind(e, K::TargetOnlyEffect) {
        return true;
    }
    if depth > 8 || !kind(e, K::MayEffect) {
        return false;
    }
    let (mut all, mut seen) = (true, false);
    e.visit_child_effects(&mut |c| {
        seen = true;
        all = all && selects(cards::instruction(c), depth + 1);
    });
    seen && all
}

// Tests the action under the May/If wrappers: their first child past the
// target selection (Provoke compiles to "you may [target, must block]").
fn leads(e: &Effect, test: &mut dyn FnMut(&Effect) -> bool, depth: u8) -> bool {
    if depth > 8 || !(kind(e, K::MayEffect) || kind(e, K::IfEffect)) {
        return test(e);
    }
    let (mut first, mut found) = (true, false);
    e.visit_child_effects(&mut |c| {
        let c = cards::instruction(c);
        if first && !selects(c, 0) {
            first = false;
            found = leads(c, test, depth + 1);
        }
    });
    found
}

fn head_is(program: &ResolutionProgram, mut test: impl FnMut(&Effect) -> bool) -> bool {
    head(program).is_some_and(|e| leads(e, &mut test, 0))
}

// Every program of an object: its spell, then activated and triggered abilities.
fn programs(o: &Object) -> impl Iterator<Item = (&ResolutionProgram, bool)> {
    o.spell_effect
        .iter()
        .map(|p| (&**p, false))
        .chain(o.abilities.iter().filter_map(|a| match &a.kind {
            AbilityKind::Activated(act) => Some((&act.effects, false)),
            AbilityKind::Triggered(t) => Some((&t.effects, true)),
            _ => None,
        }))
}

fn kind(e: &Effect, k: K) -> bool {
    e.0.effect_kind() == k
}

fn creature(g: &GameState, id: ObjectId) -> bool {
    g.calculated_card_types(id).contains(&CardType::Creature)
}

// ComputerUtilCard.getBestCreatureAI keeps the first of equal values.
fn best(g: &GameState, ids: impl IntoIterator<Item = ObjectId>) -> Option<ObjectId> {
    let mut chosen: Option<(ObjectId, i32)> = None;
    for id in ids {
        let v = body(g, id).value;
        if chosen.is_none_or(|(_, best)| v > best) {
            chosen = Some((id, v));
        }
    }
    chosen.map(|(id, _)| id)
}

// ComputerUtilCard.getWorstCreatureAI keeps the first of equal values.
fn worst(g: &GameState, ids: impl IntoIterator<Item = ObjectId>) -> Option<ObjectId> {
    let mut chosen: Option<(ObjectId, i32)> = None;
    for id in ids {
        let v = body(g, id).value;
        if chosen.is_none_or(|(_, low)| v < low) {
            chosen = Some((id, v));
        }
    }
    chosen.map(|(id, _)| id)
}

fn objects(targets: &[Target]) -> impl Iterator<Item = ObjectId> + '_ {
    targets.iter().filter_map(|t| match t {
        Target::Object(id) => Some(*id),
        _ => None,
    })
}

fn single(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
) -> Option<Vec<Target>> {
    let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
        g,
        program,
        p,
        Some(id),
        None,
    );
    let [req] = reqs.as_slice() else { return None };
    Some(req.legal_targets.clone())
}

/// Dispatch for the handlers decided when a spell or ability is considered.
pub(super) fn score(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    activation: Option<&ironsmith::ability::ActivatedAbility>,
    plan: &mut Plan,
    memory: &mut Memory,
) -> Option<i32> {
    if head_is(program, |e| kind(e, K::BecomeBlockedEffect)) {
        return Some(becomes_blocked(g, p, id, program, plan));
    }
    if lure(program) {
        return Some(must_block(g, p, id, program, plan, memory));
    }
    if let Some(willing) = branch_counter(g, p, id, program) {
        return (!willing).then_some(0);
    }
    if let Some(filter) = restart(program) {
        let willing =
            forecast::Forecast::new(g, p).lethal(memory, &[]) || returning(g, id, filter) > 20;
        return Some(if willing { 450 } else { 0 });
    }
    if head_is(program, |e| kind(e, K::VentureIntoDungeonEffect)) {
        return venture(g, p, id, activation).map(|w| if w { 450 } else { 0 });
    }
    None
}

// BecomesBlockedAi.canPlay: the opponent's declare blockers step and the
// best opposing attacker without trample.
fn becomes_blocked(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    plan: &mut Plan,
) -> i32 {
    if g.turn.step != Some(Step::DeclareBlockers) || !g.are_opponents(p, g.turn.active_player) {
        return 0;
    }
    let Some(legal) = single(g, p, id, program) else {
        return 0;
    };
    let list = objects(&legal).filter(|&t| {
        g.current_controller(t)
            .is_some_and(|c| g.are_opponents(p, c))
            && !g.object_has_static_ability_id(t, Key::Trample)
    });
    let Some(choice) = best(g, list) else {
        return 0;
    };
    plan.announcement.targets = Some(vec![Target::Object(choice)]);
    600
}

// A restriction making a creature block the source of the instruction.
fn lures(e: &Effect) -> bool {
    e.downcast_ref::<CantEffect>().is_some_and(|c| {
        matches!(&c.restriction, Restriction::MustBlockSpecificAttacker { attacker, .. } if attacker.source)
    })
}

fn lure(program: &ResolutionProgram) -> bool {
    head_is(program, lures)
}

// AILogic$ AllowNonLethal: the source damages creatures with counters or
// punishes the blocker through its own combat damage trigger.
fn allow_nonlethal(g: &GameState, id: ObjectId) -> bool {
    if g.object_has_static_ability_id(id, Key::Infect)
        || g.object_has_static_ability_id(id, Key::Wither)
    {
        return true;
    }
    g.object(id).is_some_and(|o| {
        o.abilities.iter().any(|a| match &a.kind {
            AbilityKind::Triggered(t) => t.trigger.compiled_model().is_some_and(|m| {
                matches!(&m.kind, ironsmith_core::trigger_model::TriggerKind::ThisDealsCombatDamageTo { filter }
                    if filter.card_types.contains(&CardType::Creature))
            }),
            _ => false,
        })
    })
}

// MustBlockAi.determineBlockerFromList.
fn good_blockers(
    g: &GameState,
    attacker: ObjectId,
    options: impl IntoIterator<Item = ObjectId>,
    only_lethal: bool,
    test_tapped: bool,
) -> Vec<ObjectId> {
    options
        .into_iter()
        .filter(|&c| {
            if !creature(g, c) {
                return false;
            }
            let can_block = if test_tapped && g.is_tapped(c) {
                let mut trial = g.clone();
                trial.untap(c);
                combat::legal_block(&trial, attacker, c)
            } else {
                combat::legal_block(g, attacker, c)
            };
            if !can_block {
                return false;
            }
            let pair = combat_predict::Pair::new(g, attacker, Some(c));
            !pair.can_destroy_attacker(false) && (!only_lethal || pair.can_destroy_blocker(false))
        })
        .collect()
}

fn defender(g: &GameState, attacker: ObjectId) -> Option<PlayerId> {
    use ironsmith::combat_state::AttackTarget as A;
    let info = g
        .combat
        .as_ref()?
        .attackers
        .iter()
        .find(|a| a.creature == attacker)?;
    match info.target {
        A::Player(q) => Some(q),
        A::Planeswalker(id) | A::Battle(id) => g.current_controller(id),
        _ => None,
    }
}

// MustBlockAi.canPlay: while the source attacks, once per turn.
fn must_block(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    plan: &mut Plan,
    memory: &Memory,
) -> i32 {
    let Some(q) = defender(g, id) else { return 0 };
    let Some(o) = g.object(id) else { return 0 };
    let stable = o.stable_id.object_id();
    let used = memory.activations.iter().any(|&(source, index)| {
        source == stable
            && g.current_ability(id, index).is_some_and(
                |a| matches!(&a.kind, AbilityKind::Activated(act) if lure(&act.effects)),
            )
    });
    if used {
        return 0;
    }
    let Some(legal) = single(g, p, id, program) else {
        return 0;
    };
    let list = objects(&legal).filter(|&t| g.current_controller(t) == Some(q));
    let good = good_blockers(g, id, list, !allow_nonlethal(g, id), false);
    let Some(choice) = best(g, good) else {
        return 0;
    };
    plan.announcement.targets = Some(vec![Target::Object(choice)]);
    600
}

// A triggered "target creature blocks it" of the source. The Provoke
// keyword also untaps the creature, after an optional choice.
fn lure_trigger(o: &Object) -> Option<(bool, bool)> {
    o.abilities.iter().find_map(|a| {
        let AbilityKind::Triggered(t) = &a.kind else {
            return None;
        };
        if !lure(&t.effects) {
            return None;
        }
        let optional = any(&t.effects, |e| {
            e.downcast_ref::<MayEffect>().is_some_and(|m| {
                m.effects
                    .iter()
                    .any(|x| walk(x, &mut |y| lures(y) || kind(y, K::TargetOnlyEffect), 0))
            })
        });
        let untaps = any(&t.effects, |e| kind(e, K::UntapEffect));
        Some((optional, untaps))
    })
}

// MustBlockAi.doTriggerNoCost: the blocker against the weakest opponent.
fn trigger_blocker(
    g: &GameState,
    p: PlayerId,
    source: ObjectId,
    legal: &[Target],
    mandatory: bool,
) -> Option<ObjectId> {
    let q = weakest(g, p).id;
    let list: Vec<_> = objects(legal)
        .filter(|&t| g.current_controller(t) == Some(q))
        .collect();
    let mut good = good_blockers(g, source, list, true, true);
    if good.is_empty() && mandatory {
        good = objects(legal).collect();
    }
    best(g, good)
}

fn provoke_confirm(g: &GameState, p: PlayerId, source: ObjectId) -> Option<bool> {
    let o = g.object(source)?;
    let (optional, untaps) = lure_trigger(o)?;
    if !optional {
        return None;
    }
    let q = weakest(g, p).id;
    let legal: Vec<_> = g
        .battlefield
        .iter()
        .copied()
        .filter(|&t| g.current_controller(t) == Some(q) && creature(g, t))
        .map(Target::Object)
        .collect();
    let Some(blocker) = trigger_blocker(g, p, source, &legal, false) else {
        return Some(false);
    };
    if untaps
        && g.is_tapped(blocker)
        && g.turn.active_player == p
        && let Some(d) = defender(g, source)
        && g.can_lose_life(d)
        && g.can_lose_game(d)
        && combat_predict::life_that_would_remain(g, d) <= 0
    {
        return Some(false);
    }
    Some(true)
}

fn has_clash(o: &Object) -> bool {
    programs(o).any(|(program, _)| any(program, |e| e.downcast_ref::<ClashEffect>().is_some()))
}

// ClashAi.selectTarget for a creature: our best, else the worst opposing.
fn clash_target(g: &GameState, p: PlayerId, legal: &[Target]) -> Option<ObjectId> {
    if !objects(legal).all(|t| creature(g, t)) {
        return None;
    }
    let field = |mine: bool| {
        g.battlefield.iter().copied().filter(move |&t| {
            creature(g, t)
                && g.current_controller(t)
                    .is_some_and(|c| if mine { c == p } else { g.are_opponents(p, c) })
        })
    };
    let ours: Vec<_> = field(true).collect();
    if ours.is_empty() {
        worst(g, field(false))
    } else {
        best(g, ours)
    }
}

// The branch on whether the target attacks a battle (AILogic$ TgtAttacker).
fn battle_branch(o: &Object) -> bool {
    o.abilities.iter().any(|a| match &a.kind {
        AbilityKind::Triggered(t) => t.effects.segments.iter().any(|s| {
            s.self_replacements.iter().any(|b| {
                matches!(&b.condition, Condition::TaggedObjectMatches(_, f) if f.attacking_battle)
            })
        }),
        _ => false,
    })
}

/// BranchAi TgtAttacker: our best attacker, preferring one attacking a battle.
pub(super) fn tgt_attacker(g: &GameState, p: PlayerId) -> Option<ObjectId> {
    use ironsmith::combat_state::AttackTarget as A;
    let combat = g.combat.as_ref()?;
    if g.turn.active_player != p {
        return None;
    }
    let battle: Vec<_> = combat
        .attackers
        .iter()
        .filter(|a| matches!(a.target, A::Battle(_)))
        .map(|a| a.creature)
        .collect();
    if battle.is_empty() {
        best(g, combat.attackers.iter().map(|a| a.creature))
    } else {
        best(g, battle)
    }
}

/// Trigger targets of MustBlockAi, ClashAi and BranchAi TgtAttacker.
pub(super) fn targets(g: &GameState, c: &TargetsContext) -> Option<Vec<Target>> {
    let [req] = c.requirements.as_slice() else {
        return None;
    };
    let o = g.object(c.source)?;
    let p = c.player;
    let choice = if let Some((optional, _)) = lure_trigger(o) {
        trigger_blocker(
            g,
            p,
            c.source,
            &req.legal_targets,
            !optional && req.min_targets > 0,
        )
    } else if has_clash(o) {
        clash_target(g, p, &req.legal_targets)
    } else if battle_branch(o) {
        tgt_attacker(g, p)
    } else {
        return None;
    }?;
    let answer = vec![Target::Object(choice)];
    ironsmith::targeting::validate_flat_target_assignment(&c.requirements, &answer)
        .then_some(answer)
}

// SpecialAiLogic.doBranchCounterspellLogic: a counter with an unless cost
// and a self-replacement that counters unconditionally. Some(false) when
// the top spell can't be targeted or its controller can pay; Some(true)
// leaves the decision to CounterAi.
fn branch_counter(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
) -> Option<bool> {
    let [segment] = program.segments.as_slice() else {
        return None;
    };
    let unless = segment.default_effects.iter().find_map(|e| {
        let mut found = None;
        walk(
            e,
            &mut |x| {
                if let Some(u) = x.downcast_ref::<UnlessPaysEffect>()
                    && u.effects.iter().any(|y| {
                        cards::instruction(y)
                            .downcast_ref::<CounterEffect>()
                            .is_some()
                    })
                {
                    found = Some(u.clone());
                    return true;
                }
                false
            },
            0,
        );
        found
    })?;
    let upgrade = segment.self_replacements.iter().find(|b| {
        b.replacement_effects
            .iter()
            .any(|e| walk(e, &mut |x| x.downcast_ref::<CounterEffect>().is_some(), 0))
            && !b.replacement_effects.iter().any(|e| {
                walk(
                    e,
                    &mut |x| x.downcast_ref::<UnlessPaysEffect>().is_some(),
                    0,
                )
            })
    })?;
    let top = g.stack.last()?;
    let legal = single(g, p, id, program).unwrap_or_default();
    if !legal.contains(&Target::Object(top.object_id)) {
        return Some(false);
    }
    let met = match &upgrade.condition {
        Condition::PlayerHasPoisonCountersOrMore {
            player: PlayerFilter::ControllerOf(_),
            count,
        } => g.players[top.controller.index()].poison_counters as i64 >= i64::from(*count),
        other => ironsmith::condition_eval::evaluate_condition_cast_time(g, other, p, id),
    };
    if met {
        return Some(true);
    }
    let costs = unless.cost.costs();
    if !costs.iter().all(|c| c.is_mana_cost()) {
        return Some(true);
    }
    let pay: u32 = costs
        .iter()
        .filter_map(|c| c.mana_cost_ref())
        .map(|m| m.mana_value())
        .sum();
    Some(pay != 0 && pay as i32 > available(g, top.controller))
}

// ComputerUtilMana.getAvailableManaEstimate with untapped sources only.
fn available(g: &GameState, p: PlayerId) -> i32 {
    let (mut mana, mut paid, mut free) = (0, 0, false);
    for &id in &g.battlefield {
        let Some(o) = g.object(id) else { continue };
        if g.controller_of(o) != p
            || g.is_phased_out(id)
            || (!o.is_land() && !o.abilities.iter().any(|a| a.is_mana_ability()))
        {
            continue;
        }
        let src = production::Production::from(
            o,
            &cards::features(o),
            g.is_tapped(id) || (o.is_creature() && g.is_summoning_sick(id)),
        );
        mana += src.estimate;
        paid += src.paid;
        free |= src.free;
    }
    if !free && paid > 0 {
        mana -= paid;
    }
    mana + g.players[p.index()].mana_pool.total() as i32
}

// The cards a restart leaves in exile to return under our control.
fn restart(program: &ResolutionProgram) -> Option<&ironsmith::filter::ObjectFilter> {
    let r = head(program)?.downcast_ref::<ironsmith::effects::RestartGameEffect>()?;
    match r.cards_left_in_exile.as_ref()? {
        ironsmith::ChooseSpec::All(f) => Some(f),
        _ => None,
    }
}

// ComputerUtilCard.evaluatePermanentList of the cards exiled with the source.
fn returning(g: &GameState, id: ObjectId, filter: &ironsmith::filter::ObjectFilter) -> i32 {
    g.get_exiled_with_source_links(id)
        .iter()
        .filter_map(|&x| g.object(x))
        .filter(|o| {
            o.zone == Zone::Exile
                && filter.card_types.iter().any(|t| o.card_types.contains(t))
                && !filter
                    .excluded_subtypes
                    .iter()
                    .any(|s| o.subtypes.contains(s))
        })
        .map(|o| mana_value(o) + 1)
        .sum()
}

// VentureAi.canPlay: with a mana or tap cost, sorcery speed waits for our
// second main phase and instant speed for the end step before our turn.
fn venture(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    activation: Option<&ironsmith::ability::ActivatedAbility>,
) -> Option<bool> {
    let o = g.object(id)?;
    let sorcery = match activation {
        Some(act) => {
            let costs = act.mana_cost.costs();
            if !costs.iter().any(|c| c.is_mana_cost() || c.requires_tap()) {
                return None;
            }
            act.timing == ironsmith::ability::ActivationTiming::SorcerySpeed
        }
        None => {
            if o.mana_cost.as_ref().is_none_or(|m| m.mana_value() == 0) {
                return None;
            }
            !o.card_types.contains(&CardType::Instant) && !o.has_static_ability_id(Key::Flash)
        }
    };
    Some(if sorcery {
        g.turn.active_player == p && g.turn.phase == Phase::NextMain
    } else {
        g.turn.step == Some(Step::End)
            && g.turn_store
                .extra_turns
                .last()
                .copied()
                .or_else(|| g.next_player_in_game_after(g.turn.active_player))
                == Some(p)
    })
}

fn learns(o: &Object) -> bool {
    programs(o).any(|(program, _)| any(program, |e| kind(e, K::LearnEffect)))
}

fn lessons(g: &GameState, p: PlayerId) -> Vec<ObjectId> {
    g.objects_in_zone(Zone::OutsideGame)
        .into_iter()
        .filter(|&id| {
            g.object(id)
                .is_some_and(|o| o.owner == p && o.subtypes.contains(&ironsmith::Subtype::Lesson))
        })
        .collect()
}

/// LearnAi.chooseCardToLearn asked as IronSmith's discard prompt, then
/// Provoke's optional trigger.
pub(super) fn confirm(g: &GameState, c: &BooleanContext) -> Option<bool> {
    let source = c.source?;
    let o = g.object(source)?;
    if learns(o) {
        let p = c.player;
        let hand = g.players[p.index()].hand.iter().any(|&id| id != source);
        return Some(lessons(g, p).is_empty() && hand);
    }
    provoke_confirm(g, c.player, source)
}

/// The Lesson chosen by LearnAi: getBestAI over the sideboard.
pub(super) fn lesson(
    g: &GameState,
    c: &SelectObjectsContext,
    memory: &mut Memory,
) -> Option<Vec<ObjectId>> {
    let o = g.object(c.source?)?;
    if !learns(o) {
        return None;
    }
    let ids: Vec<_> = c
        .candidates
        .iter()
        .filter(|x| x.legal)
        .map(|x| x.id)
        .collect();
    if ids.is_empty()
        || !ids
            .iter()
            .all(|&id| g.object(id).is_some_and(|x| x.zone == Zone::OutsideGame))
    {
        return None;
    }
    evaluate::best(g, &ids, memory).map(|id| vec![id])
}

// Tomb of Annihilation's entry room makes every player lose life.
fn deadly(name: &str) -> bool {
    let Some(d) = ironsmith::dungeon::lookup_dungeon(name) else {
        return false;
    };
    let program = &d.first_room().ability.effects;
    any(program, |e| {
        e.downcast_ref::<ironsmith::effects::LoseLifeEffect>()
            .is_some_and(|l| {
                matches!(
                    l.player.base(),
                    ironsmith::ChooseSpec::Player(PlayerFilter::Any)
                        | ironsmith::ChooseSpec::EachPlayer(PlayerFilter::Any)
                )
            })
            || kind(e, K::ForPlayersEffect) && any_lose(e)
    })
}

fn any_lose(e: &Effect) -> bool {
    walk(e, &mut |x| kind(x, K::LoseLifeEffect), 0)
}

/// VentureAi.chooseCardFace and chooseSingleSpellAbility.
pub(super) fn option(
    g: &GameState,
    c: &SelectOptionsContext,
    memory: &mut Memory,
) -> Option<usize> {
    if c.min != 1 || c.max != 1 {
        return None;
    }
    let p = c.player;
    let legal: Vec<_> = c.options.iter().filter(|o| o.legal).collect();
    if legal.len() < 2 {
        return None;
    }
    let names = ironsmith::dungeon::registered_dungeon_names();
    if legal.iter().all(|o| names.contains(&o.description)) {
        let life = g.players[p.index()].life;
        let mut faces = legal.clone();
        if life <= memory.profile.settings().danger.0
            && g.can_lose_game(p)
            && !(life > 1 && weakest(g, p).life == 1)
        {
            faces.retain(|o| !deadly(&o.description));
        }
        return pick(&faces, memory);
    }
    // canPlaySa draws from the shared random source, as in Forge.
    let bits = viable_rooms(g, c, memory)?;
    let viable: Vec<_> = legal
        .iter()
        .zip(&bits)
        .filter(|(_, v)| **v)
        .map(|(o, _)| *o)
        .collect();
    pick(if viable.is_empty() { &legal } else { &viable }, memory)
}

/// AiController.canPlaySa of each offered room of our active dungeon.
pub(super) fn viable_rooms(
    g: &GameState,
    c: &SelectOptionsContext,
    memory: &mut Memory,
) -> Option<Vec<bool>> {
    let p = c.player;
    let progress = g.active_dungeon(p)?;
    let dungeon = ironsmith::dungeon::lookup_dungeon(&progress.dungeon_name)?;
    let source = c.source.unwrap_or(ObjectId::from_raw(0));
    c.options
        .iter()
        .filter(|o| o.legal)
        .map(|o| {
            let room = dungeon.room(&o.description)?;
            counter_pump(g, p, source, &room.ability.effects, memory);
            Some(
                spell::program_score(g, p, source, &room.ability.effects, false, None, memory).0
                    > 0,
            )
        })
        .collect()
}

// CountersPutAi's target loop for a triggered +1/+1 counter, which is not
// sorcery speed: shouldPumpCard on each of our targetable creatures until
// one accepts. The generic target follows, so only its rolls matter here.
fn counter_pump(
    g: &GameState,
    p: PlayerId,
    source: ObjectId,
    program: &ResolutionProgram,
    memory: &mut Memory,
) {
    let counters = any(program, |e| {
        e.downcast_ref::<ironsmith::effects::PutCountersEffect>()
            .is_some_and(|x| x.counter_type == ironsmith::object::CounterType::PlusOnePlusOne)
    });
    if !counters {
        return;
    }
    let Some(legal) = single(g, p, source, program) else {
        return;
    };
    let mut plan = Plan::from_program(program);
    plan.boost = Some((1, 1));
    // After combat no attack or block can improve: shouldPumpCard only
    // draws for holding the trick and for its zero chance.
    let after_combat = matches!(g.turn.phase, Phase::NextMain | Phase::Ending);
    for unit in objects(&legal) {
        if g.current_controller(unit) != Some(p) || !creature(g, unit) {
            continue;
        }
        if after_combat {
            if body(g, unit).life + 1 > 0 {
                memory.percent_roll();
                memory.fraction();
            }
        } else if spell::should_pump(g, p, source, unit, &plan, memory) {
            break;
        }
    }
}

// Aggregates.random.
fn pick(options: &[&SelectableOption], memory: &mut Memory) -> Option<usize> {
    match options {
        [] => None,
        [only] => Some(only.index),
        _ => Some(options[memory.roll(options.len() as u64) as usize].index),
    }
}
