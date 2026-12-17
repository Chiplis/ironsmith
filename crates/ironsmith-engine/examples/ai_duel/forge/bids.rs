// SPDX-License-Identifier: GPL-3.0-or-later
//! AiController.chooseNumber. Number prompts do not carry a SpellAbility.
//! Recover the relevant instruction and its payoff from the compiled program.
use super::*;
use ironsmith::effects::{ChooseNumberEffect, ChoosePlayerOptionEffect};
use ironsmith_core::effect_capabilities::EffectKind as K;

#[derive(Default)]
struct Instructions {
    kinds: Vec<K>,
    secret_min: Option<u32>,
    draw: bool,
    life_draw: bool,
    secret_three: bool,
    discard_up_to_three: bool,
}

impl Instructions {
    fn visit(&mut self, e: &ironsmith::Effect, depth: usize) {
        if depth >= 32 {
            return;
        }
        self.kinds.push(e.0.effect_kind());
        if let Some(x) = e.downcast_ref::<ChoosePlayerOptionEffect>()
            && x.secret
            && let Some(n) = &x.number
        {
            self.secret_min = Some(n.min);
        }
        if let Some(n) = e.downcast_ref::<ChooseNumberEffect>() {
            self.draw |= n.draw_count_choice;
        }
        // "Each player may draw up to N cards" asks each participant.
        if let Some(x) = e.downcast_ref::<ChoosePlayerOptionEffect>() {
            self.draw |= x.draw_count_choice && x.number.is_some();
        }
        if let Some(pay) = e.downcast_ref::<ironsmith::effects::PayManaEffect>() {
            self.life_draw |= pay.cost.has_x()
                && matches!(
                    pay.x_maximum.as_ref().map(|x| x.unhinted()),
                    Some(ironsmith::Value::EventValue(
                        ironsmith_core::EventValueSpec::LifeAmount
                    ))
                );
        }
        if let Some(n) = e.downcast_ref::<ironsmith::effects::SecretChoiceEffect>() {
            self.secret_three |= n.options == ["1", "2", "3"];
        }
        if let Some(d) = e.downcast_ref::<ironsmith::effects::DiscardEffect>() {
            self.discard_up_to_three |= d.any_number && d.count.constant_integer() == Some(3);
        }
        e.visit_child_effects(&mut |child| self.visit(child, depth + 1));
    }

    fn from_program(program: &ironsmith::resolution::ResolutionProgram) -> Self {
        let mut instructions = Self::default();
        for segment in &program.segments {
            for effect in &segment.default_effects {
                instructions.visit(effect, 0);
            }
        }
        instructions
    }
    fn triggers(o: &Object) -> impl Iterator<Item = Self> + '_ {
        o.abilities.iter().filter_map(|a| match &a.kind {
            AbilityKind::Triggered(t) => Some(Self::from_program(&t.effects)),
            _ => None,
        })
    }
    fn well(&self) -> bool {
        self.life_draw && self.kinds.contains(&K::DrawCardsEffect)
    }
}

pub(super) fn choose(g: &GameState, c: &NumberContext, memory: &mut Memory) -> Option<u32> {
    if c.is_x_value
        && let Some(n) = c.source.and_then(|id| power_leak(g, id))
    {
        return Some(c.max.min(n));
    }
    let o = g.object(c.source?)?;
    let instructions = if o.zone == Zone::Battlefield {
        Instructions::triggers(o).find(|x| {
            if c.is_x_value {
                x.well()
            } else {
                x.secret_min.is_some() || x.kinds.contains(&K::ChooseNumberEffect)
            }
        })?
    } else {
        if c.is_x_value {
            return None;
        }
        Instructions::from_program(o.spell_effect.as_deref()?)
    };
    let has = |kind| instructions.kinds.contains(&kind);
    let p = c.player;
    let me = &g.players[p.index()];
    let life = me.life.max(0) as u32;
    let permanents = |player| {
        g.battlefield
            .iter()
            .copied()
            .filter(move |&id| !g.is_phased_out(id) && g.current_controller(id) == Some(player))
    };
    // AiController.chooseNumber GainLife (Truce): life for each card not
    // drawn. Take the life at less than 5 life or with a full hand.
    if instructions.draw && has(K::DrawCardsEffect) && has(K::GainLifeEffect) {
        let full = me.max_hand_size >= 0 && me.hand.len() as i64 >= i64::from(me.max_hand_size);
        return Some(if me.life < 5 || full { c.min } else { c.max });
    }
    if instructions.well() || instructions.draw && has(K::DrawCardsEffect) {
        let library = me.library.len() as u32;
        if library >= c.max && spell::threat::wins_from_empty_library(g, p) {
            return Some(c.max);
        }
        let limit = if me.max_hand_size < 0 {
            u32::MAX
        } else {
            (me.max_hand_size as u32 + 2).saturating_sub(me.hand.len() as u32)
        };
        return Some(library.min(limit));
    }
    if let Some(min) = instructions.secret_min {
        if min == 0 && has(K::LoseLifeEffect) && has(K::PutCountersEffect) {
            return Some(memory.roll(3) as u32);
        }
        let foe = weakest(g, p).life.max(0) as u32;
        if min == 0
            && has(K::DealDamageEffect)
            && has(K::DiscardHandEffect)
            && has(K::DrawCardsEffect)
        {
            let bid = memory.roll((life / 3).max(foe).max(1) as u64) as u32 + 1;
            return Some(bid.min(life.saturating_sub(1)));
        }
        if min == 1 && has(K::LoseLifeEffect) {
            // Java nextInt(0) is undefined at one or two life.
            return Some(memory.roll((life / 3).min(foe).max(1) as u64) as u32 + 1);
        }
    }
    if has(K::PayAnyLifeEffect) {
        if has(K::RepeatProcessEffect) && has(K::CreateTokenEffect) {
            return Some(if life < 5 {
                c.min
            } else {
                memory.roll((life - 5).max(1) as u64) as u32
            });
        }
        if has(K::LookAtTopCardsEffect) {
            let n = memory.roll(c.max.min(4) as u64) as u32 + 1;
            return Some(if life < n + 5 { c.min } else { n });
        }
    }
    if !has(K::ChooseNumberEffect) {
        return None;
    }
    if has(K::SacrificePlayerEffect) && has(K::LoseLifeEffect) {
        return Some(life.saturating_sub(1).min(permanents(p).count() as u32));
    }
    if has(K::SacrificePlayerEffect) || has(K::DestroyEffect) {
        return opponents(g, p)
            .map(|op| {
                permanents(op.id)
                    .filter(|&id| g.calculated_card_types(id).contains(&CardType::Creature))
                    .count() as u32
            })
            .max();
    }
    if has(K::FlipCoinEffect) {
        return Some(c.max);
    }
    None
}

pub(super) fn secret(g: &GameState, c: &SelectOptionsContext, m: &mut Memory) -> Option<usize> {
    if c.min != 1 || c.max != 1 || c.options.len() != 3 || !c.options.iter().all(|v| v.legal) {
        return None;
    }
    let o = g.object(c.source?)?;
    if o.zone == Zone::Battlefield
        && o.abilities.iter().any(|a| {
            matches!(&a.kind,
        AbilityKind::Activated(act) if Instructions::from_program(&act.effects).secret_three)
        })
    {
        let n = m.roll(3) as usize;
        return Some(c.options[n].index);
    }
    None
}

fn discard(ins: &Instructions) -> bool {
    ins.discard_up_to_three
        && ins.kinds.contains(&K::DealDamageEffect)
        && ins.kinds.contains(&K::ForPlayersEffect)
}

pub(super) fn discard_count(g: &GameState, c: &SelectObjectsContext) -> Option<usize> {
    if c.min != 0 || c.max? > 3 || c.aggregate_constraint.is_some() {
        return None;
    }
    let me = &g.players[c.player.index()];
    if !c.candidates.iter().all(|x| me.hand.contains(&x.id)) {
        return None;
    }
    let o = g.object(c.source?)?;
    let ins = Instructions::from_program(o.spell_effect.as_deref()?);
    discard(&ins).then(|| {
        if me.life > 5 {
            0
        } else {
            c.max
                .unwrap()
                .min(c.candidates.iter().filter(|v| v.legal).count())
        }
    })
}

pub(super) fn confirm(g: &GameState, c: &BooleanContext, m: &mut Memory) -> Option<bool> {
    if let Some(answer) = raise(g, c) {
        return Some(answer);
    }
    let source = c.source?;
    // Paying nothing is the same as declining the payment.
    if power_leak(g, source).is_some() {
        return Some(crate::interaction::mana_up(g, c.player.index()) > 0);
    }
    let o = g.object(source)?;
    if o.zone == Zone::Battlefield {
        return Instructions::triggers(o).any(|i| i.well()).then_some(true);
    }
    let ins = Instructions::from_program(o.spell_effect.as_deref()?);
    let me = &g.players[c.player.index()];
    if discard(&ins) {
        return Some(me.life <= 5 && !me.hand.is_empty());
    }
    // Forge chooses a repeat count only once. IronSmith asks after each draw.
    if ins.draw && ins.kinds.contains(&K::RepeatProcessPromptEffect) {
        let times = match m.repeat_draw {
            Some((id, left)) if id == source => left,
            _ => {
                (me.max_hand_size
                    .saturating_add(m.roll(3) as i32)
                    .saturating_sub(me.hand.len() as i32)
                    .max(0) as u32)
                    / 2
            }
        };
        m.repeat_draw = times.checked_sub(1).map(|left| (source, left));
        return Some(times > 0);
    }
    None
}

// ChooseNumberAi.checkApiLogic is separate from choosing the amount as
// the spell resolves. Only handle programs led by a number instruction.
pub(super) fn willing(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ironsmith::resolution::ResolutionProgram,
    plan: &mut Plan,
    m: &mut Memory,
) -> Option<bool> {
    if let Some(play) = bid_life(g, p, id, program, plan, m) {
        return Some(play);
    }
    let first = program
        .segments
        .iter()
        .flat_map(|s| &s.default_effects)
        .map(cards::instruction)
        .find(|e| e.0.effect_kind() != K::TargetOnlyEffect)?;
    if first
        .downcast_ref::<ChoosePlayerOptionEffect>()
        .is_some_and(|n| n.secret && n.number.is_some())
    {
        let effects = Instructions::from_program(program);
        return Some(
            effects.kinds.contains(&K::LoseLifeEffect)
                || effects.kinds.contains(&K::DiscardHandEffect),
        );
    }
    let n = first.downcast_ref::<ChooseNumberEffect>()?;
    let effects = Instructions::from_program(program);
    let has = |k| effects.kinds.contains(&k);
    if has(K::SacrificePlayerEffect) && has(K::LoseLifeEffect) {
        let Some(foe) = multiplayer::preferred(g, p, false, m) else {
            return Some(false);
        };
        let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
            g,
            program,
            p,
            Some(id),
            None,
        );
        let answer = vec![Target::Player(foe)];
        if !matches!(reqs.as_slice(),[req] if req.legal_targets.contains(&answer[0])) {
            return Some(false);
        }
        plan.announcement.targets = Some(answer);
        return Some(true);
    }
    if !has(K::SacrificePlayerEffect) && !has(K::DestroyEffect) {
        return None;
    }
    let limit = n.max? as usize;
    let army = |who| {
        g.battlefield.iter().copied().filter(move |&i| {
            !g.is_phased_out(i)
                && g.current_controller(i) == Some(who)
                && g.calculated_card_types(i).contains(&CardType::Creature)
        })
    };
    // Keep the first opponent in turn order on ties.
    let (size, foe) = opponents(g, p)
        .map(|q| (army(q.id).count(), q.id))
        .min_by_key(|&(num, _)| std::cmp::Reverse(num))?;
    if size == 0 {
        return Some(false);
    }
    let count = army(p).count();
    if count <= size + 2 && count >= size.min(limit) {
        return Some(false);
    }
    let value = |who| army(who).map(|x| i64::from(body(g, x).value)).sum::<i64>();
    Some(
        g.turn_store.turn_history.player_lost_life_this_turn(p)
            || g.turn_store
                .previous_turn_history
                .player_lost_life_this_turn(p)
            || value(p) <= value(foe),
    )
}

// BidLifeAi.checkApiLogic: a targeted auction takes the best creature of
// the preferred defender, or the opposing counterable spell on top of the
// stack. An untargeted auction is always played.
fn bid_life(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ironsmith::resolution::ResolutionProgram,
    plan: &mut Plan,
    m: &mut Memory,
) -> Option<bool> {
    program
        .segments
        .iter()
        .flat_map(|s| &s.default_effects)
        .map(cards::instruction)
        .find_map(|e| e.downcast_ref::<ironsmith::effects::BidLifeEffect>())
        .is_some()
        .then_some(())?;
    let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
        g,
        program,
        p,
        Some(id),
        None,
    );
    let req = match reqs.as_slice() {
        [] => return Some(true),
        [req] => req,
        _ => return Some(false),
    };
    let on_stack = matches!(req.spec.base(), ironsmith::ChooseSpec::Object(f)
        if f.zone == Some(Zone::Stack) || f.stack_kind.is_some());
    let answer = if on_stack {
        let Some(top) = g.stack.last() else {
            return Some(false);
        };
        if top.controller == p || !g.can_be_countered(top.object_id) {
            return Some(false);
        }
        Target::Object(top.object_id)
    } else {
        let Some(foe) = multiplayer::preferred(g, p, false, m) else {
            return Some(false);
        };
        let list: Vec<_> = g
            .battlefield
            .iter()
            .copied()
            .filter(|&o| {
                g.current_controller(o) == Some(foe)
                    && req.legal_targets.contains(&Target::Object(o))
            })
            .collect();
        let Some(best) = best_creature(g, &list) else {
            return Some(false);
        };
        Target::Object(best)
    };
    if !req.legal_targets.contains(&answer) {
        return Some(false);
    }
    plan.announcement.targets = Some(vec![answer]);
    // The countering prize doesn't make the auction a CounterAi spell.
    if plan.primary == Role::Counter {
        plan.primary = Role::Other;
    }
    Some(true)
}

// ComputerUtilCard.getBestCreatureAI: a single card is returned as is,
// otherwise the first creature of the highest evaluation.
fn best_creature(g: &GameState, ids: &[ObjectId]) -> Option<ObjectId> {
    if let [one] = ids {
        return Some(*one);
    }
    let mut best: Option<(ObjectId, i32)> = None;
    for &id in ids
        .iter()
        .filter(|&&id| g.calculated_card_types(id).contains(&CardType::Creature))
    {
        let v = body(g, id).value;
        if best.is_none_or(|(_, b)| v > b) {
            best = Some((id, v));
        }
    }
    best.map(|(id, _)| id)
}

// AiController.confirmBidAction: raise while the bid is below AIBidMax and
// leaves more than 5 life. The scripts set AIBidMax 10 for the auction whose
// prize draws cards (Pain's Reward) and 8 for the others.
fn raise(g: &GameState, c: &BooleanContext) -> Option<bool> {
    let bid: u32 = c
        .description
        .strip_prefix("Top the high bid of ")?
        .strip_suffix(" life?")?
        .parse()
        .ok()?;
    let o = g.object(c.source?)?;
    let program = o.spell_effect.as_deref()?;
    let auction = program
        .segments
        .iter()
        .flat_map(|s| &s.default_effects)
        .map(cards::instruction)
        .find_map(|e| e.downcast_ref::<ironsmith::effects::BidLifeEffect>())?;
    let draws = auction.winner_effects.iter().any(|e| {
        let mut found = Instructions::default();
        found.visit(e, 0);
        found.kinds.contains(&K::DrawCardsEffect)
    });
    let max = if draws { 10 } else { 8 };
    let life = i64::from(g.players[c.player.index()].life);
    Some(bid < max && life > i64::from(bid) + 5)
}

// PlayerControllerAi.announceRequirements for PowerLeakMaxMana.N: the
// enchanted permanent's controller may pay any amount of mana to prevent N
// damage, and pays the mana left over up to N.
fn power_leak(g: &GameState, id: ObjectId) -> Option<u32> {
    use ironsmith::effects::{DealDamageEffect, MayEffect, PayManaEffect};
    let o = g.object(id)?;
    o.abilities.iter().find_map(|a| {
        let AbilityKind::Triggered(t) = &a.kind else {
            return None;
        };
        let mut effects = t
            .effects
            .segments
            .iter()
            .flat_map(|s| &s.default_effects)
            .map(cards::instruction);
        let may = effects.next()?.downcast_ref::<MayEffect>()?;
        let [pay] = may.effects.as_slice() else {
            return None;
        };
        let pay = cards::instruction(pay).downcast_ref::<PayManaEffect>()?;
        if !pay.cost.has_x() || pay.x_value.is_some() || !pay.independent_x_choice {
            return None;
        }
        let rest: Vec<_> = effects.collect();
        let prevents = rest
            .iter()
            .any(|e| e.0.effect_kind() == K::PreventNextTimeDamageEffect);
        let damage = rest
            .iter()
            .find_map(|e| e.downcast_ref::<DealDamageEffect>())?;
        let n = damage.amount.constant_integer()?;
        (prevents && n > 0).then_some(n as u32)
    })
}
