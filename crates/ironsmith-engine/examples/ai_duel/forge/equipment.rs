// SPDX-License-Identifier: GPL-3.0-or-later
//! AttachAi.attachAIPumpPreference and the re-equip policy.
use super::*;
use ironsmith::{ability::ActivatedAbility, object::AttachmentTarget};
use std::cmp::Reverse;

// ZoneExchangeAi compares the most expensive Aura in hand before
// considering whether it can attach. A restricted, more expensive
// card can therefore prevent a swap with a cheaper legal one.
pub(super) fn aura_swap(g: &GameState, p: PlayerId, source: ObjectId, memory: &mut Memory) -> bool {
    use ironsmith::object::AuraAttachmentFilterRuntimeExt;
    let Some(aura) = g.object(source) else {
        return false;
    };
    if aura.owner != p || aura.zone != Zone::Battlefield || g.is_phased_out(source) {
        return false;
    }
    let Some(target @ AttachmentTarget::Object(host)) = aura.attached_to else {
        return false;
    };
    let auras = g.players[p.index()]
        .hand
        .iter()
        .copied()
        .filter(|&id| {
            g.object(id)
                .is_some_and(|o| o.has_subtype(ironsmith::Subtype::Aura))
        })
        .collect::<Vec<_>>();
    let Some(id) = evaluate::best(g, &auras, memory) else {
        return false;
    };
    let Some(card) = g.object(id) else {
        return false;
    };
    mana_value(card) > mana_value(aura)
        && !g.is_phased_out(host)
        && g.attachment_target_is_within_range(p, target, Some(id))
        && !ironsmith::targeting::has_protection_from_source(g, host, id)
        && card.aura_attach_filter_owned().is_some_and(|filter| {
            filter.matches_target(target, &g.filter_context_for(p, Some(id)), g)
        })
}

// At resolution ZoneExchangeAi inherits the default first-option
// choice. IronSmith has already filtered invalid attachments.
pub(super) fn swap_choice(
    g: &GameState,
    c: &SelectObjectsContext,
    m: &Memory,
) -> Option<Vec<ObjectId>> {
    use ironsmith_core::effect_capabilities::EffectKind as K;
    if c.cost_payment.is_some() || c.min != 0 || c.max != Some(1) {
        return None;
    }
    let source = c.source?;
    let o = g.object(source)?;
    if o.aura_attach_filter.is_none() || o.zone != Zone::Battlefield {
        return None;
    }
    let is_swap = |plan: Plan| plan.kind == Some(K::AuraSwapEffect);
    if !is_swap(Plan::current(g,source,m)) && !o.abilities.iter().any(|a| {
        matches!(&a.kind,AbilityKind::Activated(act) if is_swap(Plan::from_program(&act.effects)))
    }){
        return None;
    }
    let id = c.candidates.iter().find(|x| x.legal)?.id;
    (g.players[c.player.index()].hand.contains(&id)
        && g.object(id)
            .is_some_and(|card| card.has_subtype(ironsmith::Subtype::Aura))
        && c.selection_satisfies_relation_filter(g, &[id]))
    .then(|| vec![id])
}

pub(super) fn useless(g: &GameState, id: ObjectId) -> bool {
    (g.object_has_static_ability_id(id, Key::CantAttack)
        && g.object_has_static_ability_id(id, Key::CantBlock))
        || (g.is_tapped(id) && g.object_has_static_ability_id(id, Key::DoesntUntap))
}

pub(super) fn equip(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    act: &ActivatedAbility,
    plan: &mut Plan,
    memory: &mut Memory,
) -> Option<i32> {
    if let Some(score) = instant_reequip(g, p, id, act, plan) {
        return Some(score);
    }
    let score = preference(g, p, id, act, plan, memory)?;
    if score > 0
        && !memory.held.is_empty()
        && barrens::before_main2(g)
        && !can_move(g, p, id, act, memory)
    {
        return Some(0);
    }
    Some(score)
}

pub(super) fn preference(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    act: &ActivatedAbility,
    plan: &mut Plan,
    memory: &mut Memory,
) -> Option<i32> {
    if act.keyword != Some(ironsmith_core::ActivatedAbilityKeyword::Equip) {
        return None;
    }
    let source = g.object(id)?;
    let [choice] = act.choices.as_slice() else {
        return None;
    };
    let options = ironsmith::game_loop::compute_legal_targets(g, choice, p, Some(id));
    let features = cards::features(source);
    let power = features
        .get("static.Anthem.power")
        .copied()
        .unwrap_or_default() as i32;
    let toughness = features
        .get("static.Anthem.toughness")
        .copied()
        .unwrap_or_default() as i32;
    let grants = features.keys().any(|key| key.starts_with("static.grants."));
    // attachAIPumpPreference skips creatures equipped by a copy of a
    // NonStackingAttachEffect Equipment.
    let single = spell::attach::non_stacking(source);
    let best = options
        .into_iter()
        .filter_map(|t| {
            let Target::Object(x) = t else { return None };
            if g.current_controller(x) != Some(p)
                || useless(g, x)
                || single && spell::attach::attached_same_name(g, x, source)
            {
                return None;
            }
            let creature = body(g, x);
            if creature.life.saturating_add(toughness) <= 0
                || (!grants
                    && (creature.power.saturating_add(power) <= 0
                        || g.object_has_static_ability_id(x, Key::Defender)
                        || g.object_has_static_ability_id(x, Key::CantAttack)))
            {
                return None;
            }
            Some((x, creature.value))
        })
        .min_by_key(|&(_, v)| Reverse(v));
    let Some((candidate, value)) = best else {
        return Some(0);
    };
    if let Some(AttachmentTarget::Object(old)) = source.attached_to
        && g.current_controller(old) == Some(p)
    {
        let stranded = useless(g, old);
        let threshold = memory.profile.settings().equipment_gain;
        if old == candidate || !stranded && threshold.is_none() {
            return Some(0);
        }
        let urgent = stranded && memory.profile != Profile::Reckless;
        // AttachAi reserves before testing the movement threshold. Even
        // a declined move can change which sources are available later.
        if !urgent {
            reserve_main_two(g, p, memory);
        }
        if memory
            .activations
            .iter()
            .any(|&(source_id, _)| source_id == source.stable_id.object_id())
            || !urgent && threshold.is_some_and(|min| value - body(g, old).value < min)
        {
            return Some(0);
        }
    }
    plan.announcement.targets = Some(vec![Target::Object(candidate)]);
    Some(500)
}

// AiController.predictSpellToCastInMain2 examines ordinary permanents
// in spell order, skipping those it would cast before attackers.
fn reserve_main_two(g: &GameState, p: PlayerId, memory: &mut Memory) {
    use ironsmith::{
        costs::PaymentReason,
        mana_payment::{ManaPaymentRequest, plan_first_mana_payment},
    };
    if !memory.held.is_empty() || !barrens::before_main2(g) {
        return;
    }
    let spells: Vec<_> = g.players[p.index()]
        .hand
        .iter()
        .copied()
        .filter(|&id| {
            g.object(id).is_some_and(|o| {
                o.is_permanent()
                    && !o.is_land()
                    && o.aura_attach_filter.is_none()
                    && !g.is_face_down(id)
                    && !permanent::combat_timing(g, p, o).0
            })
        })
        .map(|spell_id| LegalAction::CastSpell {
            spell_id,
            from_zone: Zone::Hand,
            casting_method: ironsmith::CastingMethod::Normal,
        })
        .collect();
    let mut order = spells.iter().collect::<Vec<_>>();
    ordering::sort(g, p, &mut order, memory.profile);
    for action in order {
        let Some(id) = ordering::hand_spell(action) else {
            continue;
        };
        let Some(cost) = g.object(id).and_then(|o| o.mana_cost.as_deref()) else {
            continue;
        };
        let make_request = |mana| {
            ManaPaymentRequest::new(p, id, PaymentReason::CastSpell, mana)
                .with_spend_policy(g.mana_spend_policy_for_cast(p, Some(id)))
        };
        let mut request = make_request(cost.clone());
        let Ok(probe) = plan_first_mana_payment(g, &request) else {
            continue;
        };
        // On the reference side canPayCost remembers tapped sources for
        // this check. getManaSourcesToPayCost then uses the other sources.
        for step in &probe.mana_ability_steps {
            memory.percent_roll();
            request.preferences.excluded_sources.push(step.source);
        }
        let total = cost.mana_value();
        if total == 0 || total as usize > g.battlefield.len().saturating_mul(2) {
            return;
        }
        let mut held = Vec::new();
        let mut unpaid = total;
        // The second pass mutates the unpaid cost in place. In particular
        // a partial set of sources can cover the remaining generic shards.
        // Bound this loop by the mana the first payment actually needed.
        for removed in 0..=cost.generic_mana_total().min(total / 2) {
            if removed > 0 {
                let mut partial = make_request(cost.reduce_generic(removed));
                partial.preferences = request.preferences;
                request = partial;
            }
            if let Ok(plan) = plan_first_mana_payment(g, &request) {
                for step in &plan.mana_ability_steps {
                    memory.percent_roll();
                    if !held.contains(&step.source) {
                        held.push(step.source);
                    }
                }
                unpaid = removed;
                break;
            }
        }
        if held.len() >= unpaid as usize {
            memory.held = held;
        }
        return;
    }
}

fn can_move(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    act: &ActivatedAbility,
    memory: &Memory,
) -> bool {
    use ironsmith::{
        costs::PaymentReason,
        mana_payment::{ManaPaymentRequest, plan_first_mana_payment},
    };
    let Some(mana) = act.mana_cost.costs().iter().find_map(|c| c.mana_cost_ref()) else {
        return true;
    };
    let reason = PaymentReason::ActivateAbility;
    let mut req = ManaPaymentRequest::new(p, id, reason, mana.clone())
        .with_spend_policy(g.mana_spend_policy_for_reason(p, Some(id), reason));
    req.preferences
        .excluded_sources
        .extend_from_slice(&memory.held);
    plan_first_mana_payment(g, &req).is_ok()
}

// AttachAi.attachAICursePreference checks the value of the old creature
// before accepting the sacrifice required to move a disabling Aura.
pub(super) fn reattach(
    g: &GameState,
    p: PlayerId,
    source: ObjectId,
    act: &ActivatedAbility,
    plan: &mut Plan,
    memory: &Memory,
) -> Option<i32> {
    use ironsmith::effects::{EffectContext, helpers::resolve_objects_from_spec};
    use ironsmith_core::effect_capabilities::EffectKind as K;
    let aura = g.object(source)?;
    if aura.aura_attach_filter.is_none()
        || !matches!(plan.kind, Some(K::AttachToEffect | K::AttachObjectsEffect))
        || spell::aura_role(aura) != Role::Shrink
    {
        return None;
    }
    let filter = act
        .mana_cost
        .costs()
        .iter()
        .find_map(|cost| cost.sacrifice_filter())?;
    let Some(AttachmentTarget::Object(old)) = aura.attached_to else {
        return None;
    };
    let [choice] = act.choices.as_slice() else {
        return None;
    };
    let score = body(g, old).value;
    let min = score + memory.profile.settings().reattach_gain;
    let single = spell::attach::non_stacking(aura);
    let options = ironsmith::game_loop::compute_legal_targets(g, choice, p, Some(source));
    let Some(target) = options
        .into_iter()
        .filter_map(|t| {
            let Target::Object(id) = t else { return None };
            let object = g.object(id)?;
            if id == old
                || !g.are_opponents(p, g.controller_of(object))
                || !g.calculated_card_types(id).contains(&CardType::Creature)
                || !g.can_attack(id)
                || g.object_has_static_ability_id(id, Key::Defender)
                || g.object_has_static_ability_id(id, Key::CantAttack)
                || single && spell::attach::attached_same_name(g, id, aura)
            {
                return None;
            }
            let rating = body(g, id).value;
            (rating >= min).then_some((id, rating))
        })
        .min_by_key(|&(_, v)| Reverse(v))
    else {
        return Some(0);
    };
    let mut decisions = ironsmith::decision::SelectFirstDecisionMaker;
    let ctx = EffectContext::new(source, p, &mut decisions);
    let spec = ironsmith::ChooseSpec::All(filter.clone());
    let Ok(mut allowed) = resolve_objects_from_spec(g, &spec, &ctx) else {
        return Some(0);
    };
    allowed.retain(|&id| {
        id != source
            && g.current_controller(id) == Some(p)
            && g.battlefield.contains(&id)
            && !g.is_face_down(id)
            && g.can_be_sacrificed(id)
            && !g.player_cant_sacrifice_object_to_cast_or_activate(p, id)
    });
    let Some(pay) = tribute::reattach_payment(g, memory, &allowed) else {
        return Some(0);
    };
    plan.sacrifice = Some(pay);
    plan.announcement.targets = Some(vec![Target::Object(target.0)]);
    Some(500)
}

// AttachAi.attachAIInstantReequipPreference (InstantReequipPowerBuff).
// IronSmith recognizes an Equipment with a power bonus and a separate
// instant-speed ability that attaches it to a creature its controller
// controls. During our declare blockers step, when the equipped attacker
// is blocked, it moves to an unblocked attacker for lethal damage.
fn instant_reequip(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    act: &ActivatedAbility,
    plan: &mut Plan,
) -> Option<i32> {
    use ironsmith::combat_state::AttackTarget;
    use ironsmith_core::effect_capabilities::EffectKind as K;
    let source = g.object(id)?;
    let features = cards::features(source);
    if act.keyword.is_some()
        || !source.has_subtype(ironsmith::Subtype::Equipment)
        || !matches!(plan.kind, Some(K::AttachToEffect | K::AttachObjectsEffect))
        || !features
            .keys()
            .any(|k| k.starts_with("static.Anthem.power"))
    {
        return None;
    }
    let [choice] = act.choices.as_slice() else {
        return None;
    };
    let options = ironsmith::game_loop::compute_legal_targets(g, choice, p, Some(id));
    if options
        .iter()
        .any(|t| !matches!(t, Target::Object(x) if g.current_controller(*x) == Some(p)))
    {
        return None;
    }
    let Some(AttachmentTarget::Object(equipped)) = source.attached_to else {
        return Some(0);
    };
    let Some(combat) = g.combat.as_ref() else {
        return Some(0);
    };
    if g.turn.active_player != p
        || g.turn.step != Some(Step::DeclareBlockers)
        || !combat.attackers.iter().any(|a| a.creature == equipped)
        || !combat.blocked_attackers.contains(&equipped)
    {
        return Some(0);
    }
    let unblocked = |c: ObjectId| !combat.blocked_attackers.contains(&c);
    let damage: i32 = combat
        .attackers
        .iter()
        .filter(|a| unblocked(a.creature))
        .map(|a| evaluate::combat_power(g, a.creature).max(0))
        .sum();
    for a in &combat.attackers {
        let AttackTarget::Player(defender) = a.target else {
            continue;
        };
        if !unblocked(a.creature)
            || !options.contains(&Target::Object(a.creature))
            || spell::threat::on_board(g, a.creature, Role::Other)
            || evaluate::combat_power(g, a.creature) <= 0
        {
            continue;
        }
        // The bonus is the power the new creature gains from the move.
        let mut moved = g.clone();
        if !moved.attach_object_to_target(id, AttachmentTarget::Object(a.creature)) {
            continue;
        }
        let buff = moved.calculated_power(a.creature).unwrap_or_default()
            - g.calculated_power(a.creature).unwrap_or_default();
        if damage.saturating_add(buff) >= g.players[defender.index()].life {
            plan.announcement.targets = Some(vec![Target::Object(a.creature)]);
            return Some(500);
        }
    }
    Some(0)
}
