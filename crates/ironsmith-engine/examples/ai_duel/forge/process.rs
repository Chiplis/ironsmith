// SPDX-License-Identifier: GPL-3.0-or-later
//! RepeatEachAi and RepeatAi. IronSmith lowers repetitions over players,
// objects and paid X into distinct typed instructions.
use super::*;
use ironsmith::{
    ChooseSpec, Effect, PlayerFilter as P, Subtype, Value,
    effects::{
        AttachObjectsEffect, ChooseObjectsEffect, ConditionalEffect, CreateTokenCopyEffect,
        ForEachObject, ForPlayersEffect, LoseLifeEffect, RepeatEffectsEffect,
    },
    effects::{EffectContext, helpers::resolve_objects_from_spec},
    object::{AttachmentTarget, ObjectKind},
    resolution::ResolutionProgram,
};
use ironsmith_core::effect_capabilities::EffectKind as K;

fn balance_lands(first: &Effect, program: &ResolutionProgram) -> bool {
    let Some(cond) = first.downcast_ref::<ConditionalEffect>() else {
        return false;
    };
    let [choose, rest] = cond.if_true.as_slice() else {
        return false;
    };
    let Some(keep) = cards::instruction(choose).downcast_ref::<ChooseObjectsEffect>() else {
        return false;
    };
    if keep.count.min != 5
        || keep.count.max != Some(5)
        || keep.filter.card_types.as_slice() != [CardType::Land]
        || keep.chooser != P::IteratedPlayer
        || cards::instruction(rest).0.effect_kind() != K::SacrificePlayerEffect
    {
        return false;
    }
    let mut effects = program.segments.iter().flat_map(|s| &s.default_effects);
    let Some(other) = effects
        .nth(1)
        .map(cards::instruction)
        .and_then(|e| e.downcast_ref::<ForPlayersEffect>())
    else {
        return false;
    };
    other.filter == P::Any
        && matches!(other.effects.as_slice(),[child] if cards::instruction(child).0.effect_kind()==K::ConditionalEffect)
}

// RepeatAi.MaxXAtOppEOT becomes a bounded consultation, not a
// RepeatEffectsEffect. Forge picks a defender before checking the phase.
pub(super) fn activate(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    act: &ironsmith::ability::ActivatedAbility,
    first: &Effect,
    plan: &mut Plan,
    m: &mut Memory,
) -> Option<bool> {
    use ironsmith::{costs::PaymentReason, mana_payment::ManaPaymentRequest};
    use ironsmith_core::{
        ConsultTopOfLibraryEffect, ConsultTopOfLibraryStopRule, LibraryConsultMode,
    };
    let consult = first.downcast_ref::<ConsultTopOfLibraryEffect>()?;
    if consult.mode != LibraryConsultMode::Mill
        || consult.stop_rule != ConsultTopOfLibraryStopRule::FirstMatch
        || !matches!(&consult.player,P::Target(t) if **t==P::Opponent)
        || !matches!(consult.max_exposed.as_ref()?.unhinted(), Value::X)
        || consult.filter.card_types.as_slice() != [CardType::Creature]
    {
        return None;
    }
    let costs = act.mana_cost.costs();
    let cost = costs
        .iter()
        .find_map(|cost| cost.mana_cost_ref())
        .filter(|cost| cost.has_x())?;
    let Some(who) = multiplayer::preferred(g, p, false, m) else {
        return Some(false);
    };
    let legal = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
        g,
        &act.effects,
        p,
        Some(id),
        None,
    );
    let [req] = legal.as_slice() else { return None };
    let target = Target::Player(who);
    if !req.legal_targets.contains(&target) {
        return Some(false);
    }
    plan.announcement.targets = Some(vec![target]);
    let next = g
        .upcoming_turn_player()
        .or_else(|| g.next_player_in_game_after(g.turn.active_player));
    if g.turn.step != Some(Step::End) || next != Some(p) {
        return Some(false);
    }
    let mut request = ManaPaymentRequest::new(p, id, PaymentReason::ActivateAbility, cost.clone())
        .with_spend_policy(g.mana_spend_policy(p, Some(id)));
    if costs.iter().any(|c| c.requires_tap()) {
        request.reserved_tap_sources.push(id);
    }
    let x = choices::maximum_x(g, request, 99, Some(m));
    plan.pay_x = Some(x);
    Some(x > 0)
}

pub(super) fn willing(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    first: &Effect,
    program: &ResolutionProgram,
    plan: &mut Plan,
    m: &mut Memory,
) -> Option<bool> {
    if let Some(repeat) = first.downcast_ref::<RepeatEffectsEffect>()
        && matches!(repeat.count.unhinted(), Value::X)
        && plan.targets.is_empty()
        && g.object(id)?.mana_cost.as_ref().is_some_and(|c| c.has_x())
    {
        let _ = multiplayer::preferred(g, p, false, m);
        let x = payable_x(g, p, id, 99, Some(m))?;
        plan.pay_x = Some(x);
        return Some(x > 0);
    }
    if let Some(attach) = first.downcast_ref::<AttachObjectsEffect>()
        && let ChooseSpec::All(filter) = attach.objects.base()
        && filter.controller == Some(P::You)
        && filter.subtypes.as_slice() == [Subtype::Equipment]
        && matches!(attach.target.base(), ChooseSpec::Source)
    {
        let mut decisions = ironsmith::decision::SelectFirstDecisionMaker;
        let ctx = EffectContext::new(id, p, &mut decisions);
        return Some(
            g.turn.active_player == p
                && g.turn.phase == Phase::FirstMain
                && resolve_objects_from_spec(g, &attach.objects, &ctx).is_ok_and(|ids| {
                    ids.into_iter()
                        .filter_map(|card| g.object(card))
                        .any(|o| o.attached_to != Some(AttachmentTarget::Object(id)))
                }),
        );
    }
    if let Some(each) = first.downcast_ref::<ForEachObject>()
        && each.filter.token
        && each.filter.controller.is_none()
        && each.filter.card_types.as_slice() == [CardType::Creature]
        && let [one] = each.effects.as_slice()
        && let Some(copy) = cards::instruction(one).downcast_ref::<CreateTokenCopyEffect>()
        && matches!(copy.target.base(), ChooseSpec::Iterated)
        && matches!(copy.controller, P::ControllerOf(_))
    {
        let mut own = 0;
        let mut opposing = 0;
        for &unit in &g.battlefield {
            if !g.object(unit).is_some_and(|o| o.kind == ObjectKind::Token) {
                continue;
            }
            if let Some(owner) = g.current_controller(unit) {
                if owner == p {
                    own += 1
                } else if g.are_opponents(p, owner)
                    && g.calculated_card_types(unit).contains(&CardType::Creature)
                {
                    opposing += 1
                }
            }
        }
        return Some(own > opposing);
    }
    let each = first.downcast_ref::<ForPlayersEffect>()?;
    if each.filter == P::Opponent
        && let [choose, exile] = each.effects.as_slice()
        && let Some(choose) = cards::instruction(choose).downcast_ref::<ChooseObjectsEffect>()
        && choose.zone == Some(Zone::Graveyard)
        && choose.chooser == P::IteratedPlayer
        && choose.count.min == 2
        && choose.count.max == Some(2)
        && cards::instruction(exile).0.effect_kind() == K::ExileEffect
    {
        return Some(false);
    }
    if each.filter != P::Any {
        return None;
    }
    let [one] = each.effects.as_slice() else {
        return None;
    };
    let one = cards::instruction(one);
    if balance_lands(one, program) {
        let lands = |who| {
            g.battlefield
                .iter()
                .filter(|&&id| {
                    g.current_controller(id) == Some(who)
                        && g.calculated_card_types(id).contains(&CardType::Land)
                })
                .count()
        };
        return Some(lands(p) < 5 && opponents(g, p).all(|q| lands(q.id) >= 4));
    }
    let loss = one.downcast_ref::<LoseLifeEffect>()?;
    if !matches!(loss.player.base(), ChooseSpec::Player(P::IteratedPlayer)) {
        return None;
    }
    let Value::Count(filter) = loss.amount.unhinted() else {
        return None;
    };
    if filter.zone != Some(Zone::Battlefield)
        || filter.controller != Some(P::IteratedPlayer)
        || !(filter.card_types.as_slice() == [CardType::Creature]
            || filter.subtypes.as_slice() == [Subtype::Swamp])
    {
        return None;
    }
    // AllPlayerLoseLife evaluates the rewritten YouCtrl count on
    // the original source in both checks, even inside the opponent loop.
    let mut mine = filter.clone();
    mine.controller = Some(P::You);
    let mut decisions = ironsmith::decision::SelectFirstDecisionMaker;
    let ctx = EffectContext::new(id, p, &mut decisions);
    let amount = resolve_objects_from_spec(g, &ChooseSpec::All(mine), &ctx)
        .ok()?
        .len();
    Some(
        (!g.can_lose_life(p)
            || amount.saturating_add(5) <= g.players[p.index()].life.max(0) as usize)
            && amount > 0
            && opponents(g, p).any(|q| g.can_lose_life(q.id)),
    )
}

// ChooseGenericAi.PayUnlessCost presents the two payments in order.
// IronSmith asks for a yes/no answer first, then supplies only payable
// alternatives. Both decisions must be recalculated on every repetition.
pub(super) fn penalty(program: &ResolutionProgram) -> Option<i32> {
    use ironsmith::effects::{DiscardEffect, SacrificeEffect, UnlessPaysEffect};
    let mut instructions = program.segments.iter().flat_map(|s| &s.default_effects);
    let repeat = cards::instruction(instructions.next()?).downcast_ref::<RepeatEffectsEffect>()?;
    if instructions.next().is_some() {
        return None;
    }
    let [each] = repeat.effects.as_slice() else {
        return None;
    };
    let each = cards::instruction(each).downcast_ref::<ForPlayersEffect>()?;
    let [offer] = each.effects.as_slice() else {
        return None;
    };
    let offer = cards::instruction(offer).downcast_ref::<UnlessPaysEffect>()?;
    let [loss] = offer.effects.as_slice() else {
        return None;
    };
    let loss = cards::instruction(loss).downcast_ref::<LoseLifeEffect>()?;
    if each.filter != P::Opponent
        || offer.player != P::IteratedPlayer
        || !matches!(loss.player.base(), ChooseSpec::Player(P::IteratedPlayer))
    {
        return None;
    }
    let ironsmith_core::TotalCostKind::OneOf(branches) = offer.cost.kind() else {
        return None;
    };
    let [first, second] = branches.as_slice() else {
        return None;
    };
    let ([a], [b]) = (first.costs(), second.costs()) else {
        return None;
    };
    let sac = cards::instruction(a.effect_ref()?).downcast_ref::<SacrificeEffect>()?;
    let discard = cards::instruction(b.effect_ref()?).downcast_ref::<DiscardEffect>()?;
    if sac.count.constant_integer() != Some(1)
        || sac.filter.excluded_card_types.as_slice() != [CardType::Land]
        || discard.count.constant_integer() != Some(1)
        || discard.card_filter.is_some()
    {
        return None;
    }
    loss.amount.constant_integer()?.try_into().ok()
}

pub(super) fn payment(g: &GameState, p: PlayerId, life_loss: i32, m: &Memory) -> Option<usize> {
    if !g.can_lose_life(p) || !g.can_lose_game(p) {
        return None;
    }
    let payer = &g.players[p.index()];
    let urgent = payer.life < life_loss.saturating_mul(2);
    let nonlands = g
        .battlefield
        .iter()
        .copied()
        .filter(|&id| {
            g.current_controller(id) == Some(p)
                && !g.calculated_card_types(id).contains(&CardType::Land)
                && g.can_be_sacrificed(id)
        })
        .collect::<Vec<_>>();
    if !nonlands.is_empty() && (urgent || tribute::preference(g, m, &nonlands).is_some()) {
        return Some(0);
    }
    (!payer.hand.is_empty() && (urgent || payer.hand.len() as i32 > payer.max_hand_size))
        .then_some(1)
}
