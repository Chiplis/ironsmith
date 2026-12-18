// SPDX-License-Identifier: GPL-3.0-or-later
//! The shared SpellAbilityAi gates and the ComputerUtilCost checks behind
//! willPayCosts and willPayUnlessCost. Costs are read from the compiled cost
//! components and from the instructions of an unless clause. See NOTICE.md.
use super::*;
use ironsmith::effects::{ChooseObjectsEffect, PayLifeEffect, PutCountersEffect};
use ironsmith::{
    ChooseSpec, Effect, ManaCost, ObjectFilter, TotalCost,
    costs::{Cost, PaymentReason},
    effects::{EffectContext, helpers::resolve_objects_from_spec},
    mana_payment::{ManaPaymentRequest, check_mana_payment},
    object::CounterType,
};
use ironsmith_core::{RemoveCountersEffect, effect_capabilities::EffectKind as K};

/// One cost part in the terms of Forge's CostPart classes.
#[derive(Clone, Debug)]
pub(super) enum Part<'a> {
    Mana(&'a ManaCost),
    Tap,
    Life(u32),
    SacrificeSelf,
    Sacrifice(&'a ObjectFilter, u32),
    Discard(u32, Option<CardType>),
    RemoveCounter(CounterType, u32),
    PutCounter(CounterType),
    TapOther(&'a ObjectFilter, u32),
    Damage(u32),
    Other,
}

fn amount(v: &ironsmith::effect::Value) -> u32 {
    v.constant_integer().map_or(1, |n| n.clamp(0, 10000) as u32)
}

// The one card type of a hand-card filter with no other restriction.
fn plain_type(f: &ObjectFilter) -> Option<CardType> {
    let mut rest = (**f).clone();
    rest.zone = None;
    rest.owner = None;
    rest.controller = None;
    let kinds = std::mem::take(&mut rest.card_types);
    (kinds.len() == 1 && rest == ironsmith_core::filter_model::ObjectFilterFields::default())
        .then(|| kinds[0])
}

/// Read one instruction of a cost or of an unless alternative.
pub(super) fn effect_part(e: &Effect) -> Part<'_> {
    use ironsmith::effects::{DiscardEffect, SacrificeEffect, SacrificeTargetEffect};
    let e = cards::instruction(e);
    if let Some(pay) = e.downcast_ref::<PayLifeEffect>() {
        return pay
            .amount
            .constant_integer()
            .map_or(Part::Other, |n| Part::Life(n.clamp(0, 10000) as u32));
    }
    if let Some(sac) = e.downcast_ref::<SacrificeEffect>() {
        return Part::Sacrifice(&sac.filter, amount(&sac.count));
    }
    if e.downcast_ref::<SacrificeTargetEffect>()
        .is_some_and(|s| matches!(s.target, ChooseSpec::Source))
    {
        return Part::SacrificeSelf;
    }
    if let Some(d) = e.downcast_ref::<DiscardEffect>() {
        if d.random || d.any_number {
            return Part::Other;
        }
        return match &d.card_filter {
            None => Part::Discard(amount(&d.count), None),
            // CostDiscard with a type, as Scorched Earth's "discard X land
            // cards": checkDiscardCost asks about the cards of that type.
            Some(f) => plain_type(f).map_or(Part::Other, |k| Part::Discard(amount(&d.count), Some(k))),
        };
    }
    if let Some(r) = e.downcast_ref::<RemoveCountersEffect>()
        && matches!(r.target, ChooseSpec::Source)
    {
        return Part::RemoveCounter(r.counter_type, amount(&r.count));
    }
    // Damage dealt to the paying player, as in "unless that player has this
    // deal 3 damage to them".
    if let Some(d) = e.downcast_ref::<ironsmith::DealDamageEffect>()
        && matches!(
            d.target.base(),
            ChooseSpec::Player(
                ironsmith::PlayerFilter::You | ironsmith::PlayerFilter::IteratedPlayer
            ) | ChooseSpec::SourceController
        )
    {
        return d
            .amount
            .constant_integer()
            .map_or(Part::Other, |n| Part::Damage(n.clamp(0, 10000) as u32));
    }
    if let Some(put) = e.downcast_ref::<PutCountersEffect>()
        && matches!(put.target, ChooseSpec::Source)
    {
        return Part::PutCounter(put.counter_type);
    }
    Part::Other
}

/// The parts of a compiled total cost. A choice between costs belongs to
/// ChooseGenericAi and returns None.
pub(super) fn parts(cost: &TotalCost) -> Option<Vec<Part<'_>>> {
    let ironsmith_core::TotalCostKind::All(_) = cost.kind() else {
        return None;
    };
    Some(components(cost.costs()))
}

pub(super) fn components(costs: &[Cost]) -> Vec<Part<'_>> {
    let mut out = vec![];
    let mut chosen: Option<(&ObjectFilter, u32)> = None;
    for c in costs {
        if let Some(m) = c.mana_cost_ref() {
            out.push(Part::Mana(m));
            continue;
        }
        if c.requires_tap() {
            out.push(Part::Tap);
            continue;
        }
        let Some(e) = c.effect_ref() else {
            out.push(Part::Other);
            continue;
        };
        let inner = cards::instruction(e);
        // "Tap an untapped creature you control" chooses the creatures, then
        // taps the chosen group.
        if let Some(choose) = inner.downcast_ref::<ChooseObjectsEffect>() {
            chosen = Some((&choose.filter, choose.count.min.max(1) as u32));
            continue;
        }
        if inner.0.effect_kind() == K::TapEffect
            && let Some((filter, n)) = chosen.take()
        {
            out.push(Part::TapOther(filter, n));
            continue;
        }
        out.push(effect_part(e));
    }
    out
}

fn objects(g: &GameState, p: PlayerId, source: ObjectId, filter: &ObjectFilter) -> Vec<ObjectId> {
    let mut decisions = ironsmith::decision::SelectFirstDecisionMaker;
    let ctx = EffectContext::new(source, p, &mut decisions);
    resolve_objects_from_spec(g, &ChooseSpec::All(filter.clone()), &ctx).unwrap_or_default()
}

fn creature(g: &GameState, id: ObjectId) -> bool {
    g.calculated_card_types(id).contains(&CardType::Creature)
}

fn next_turn(g: &GameState) -> Option<PlayerId> {
    g.upcoming_turn_player()
        .or_else(|| g.next_player_in_game_after(g.turn.active_player))
}

// ComputerUtilCombat.lifeInSeriousDanger during declare blockers.
fn about_to_die(g: &GameState, p: PlayerId) -> bool {
    g.turn.step == Some(Step::DeclareBlockers) && permanent::incoming(g, p).1
}

/// ComputerUtilCost.checkLifeCost. AILifeThreshold is authored and absent.
pub(super) fn life_ok(g: &GameState, p: PlayerId, amount: u32, remaining: i32) -> bool {
    i64::from(g.players[p.index()].life) - i64::from(amount) >= i64::from(remaining)
        || !g.can_lose_game(p)
}

/// ComputerUtilCost.checkDamageCost with an unprevented amount.
pub(super) fn damage_ok(g: &GameState, p: PlayerId, amount: u32, remaining: i32) -> bool {
    amount == 0
        || i64::from(g.players[p.index()].life) - i64::from(amount) >= i64::from(remaining)
        || !g.can_lose_game(p)
        || !g.can_lose_life(p)
}

fn lands_producing_mana(g: &GameState, p: PlayerId) -> usize {
    g.battlefield
        .iter()
        .filter(|&&id| {
            g.current_controller(id) == Some(p)
                && !g.is_phased_out(id)
                && g.calculated_card_types(id).contains(&CardType::Land)
                && g.object(id).is_some_and(|o| {
                    o.abilities.iter().any(|a| a.is_mana_ability())
                        || g.calculated_subtypes(id)
                            .iter()
                            .any(|&kind| ironsmith::Ability::basic_land_mana(kind).is_some())
                })
        })
        .count()
}

fn is_land(g: &GameState, id: ObjectId) -> bool {
    g.object(id).is_some_and(|o| o.is_land())
}

// ComputerUtil.getCardPreference for "DiscardCost" without authored
// DiscardMe hints.
fn discard_preference(g: &GameState, p: PlayerId, list: &[ObjectId]) -> bool {
    let lands = list.iter().filter(|&&id| is_land(g, id)).count();
    if lands > 0 {
        let in_play = lands_producing_mana(g, p);
        let highest = g.players[p.index()]
            .hand
            .iter()
            .filter_map(|&id| g.object(id).filter(|o| !o.is_land()))
            .map(mana_value)
            .max()
            .unwrap_or(0)
            .max(6) as usize;
        if in_play >= highest || (in_play + lands > 6 && lands > 1) {
            return true;
        }
    }
    about_to_die(g, p) && !list.is_empty()
}

/// ComputerUtilCost.checkDiscardCost.
pub(super) fn discard_ok(g: &GameState, p: PlayerId, parts: &[Part]) -> bool {
    let player = &g.players[p.index()];
    let mut hand = player.hand.clone();
    for part in parts {
        let Part::Discard(n, kind) = part else {
            continue;
        };
        let mut list: Vec<_> = hand
            .iter()
            .copied()
            .filter(|&id| kind.is_none_or(|k| g.calculated_card_types(id).contains(&k)))
            .collect();
        if list.len() as i32 > player.max_hand_size {
            continue;
        }
        for _ in 0..*n {
            if !discard_preference(g, p, &list) {
                return false;
            }
            // Any member of the list satisfies the next question equally
            // unless lands decide it, so remove a land first when chosen.
            let pick = list.iter().position(|&id| is_land(g, id)).unwrap_or(0);
            let id = list.remove(pick);
            hand.retain(|&x| x != id);
        }
    }
    true
}

// ComputerUtil.getCardPreference for "SacCost" without authored SacMe
// hints: the profile's default preference, then threatened permanents,
// then lands, then anything when about to die.
fn sacrifice_preference(g: &GameState, p: PlayerId, m: &Memory, list: &[ObjectId]) -> bool {
    if tribute::preference(g, m, list).is_some() {
        return true;
    }
    let lands = list.iter().filter(|&&id| is_land(g, id)).count();
    if lands > 0 {
        let player = &g.players[p.index()];
        let in_hand = player
            .hand
            .iter()
            .filter(|&&id| is_land(g, id))
            .count()
            .min(2);
        let highest = player
            .hand
            .iter()
            .chain(player.library.iter())
            .filter_map(|&id| g.object(id).filter(|o| !o.is_land()))
            .map(mana_value)
            .max()
            .unwrap_or(0)
            .max(6) as usize;
        if lands + in_hand >= highest {
            return true;
        }
    }
    about_to_die(g, p) && !list.is_empty()
}

/// ComputerUtilCost.checkSacrificeCost.
pub(super) fn sacrifice_ok(
    g: &GameState,
    p: PlayerId,
    source: ObjectId,
    parts: &[Part],
    important: bool,
    m: &Memory,
) -> bool {
    for part in parts {
        match part {
            Part::SacrificeSelf => {
                if !important {
                    return false;
                }
                let enchanted = g.battlefield.iter().any(|&aura| {
                    g.current_controller(aura) == Some(p)
                        && g.object(aura).is_some_and(|o| {
                            o.aura_attach_filter.is_some()
                                && matches!(o.attached_to, Some(ironsmith::object::AttachmentTarget::Object(x)) if x == source)
                        })
                });
                if enchanted {
                    return false;
                }
                if creature(g, source) {
                    let before_next_turn = g.turn.step == Some(Step::End)
                        && next_turn(g) == Some(p)
                        && body(g, source).value <= 150;
                    let in_danger = spell::threat::on_board(g, source, Role::Save);
                    let threshold = m.profile.settings().danger.0;
                    let ai_danger = g.players[p.index()].life <= threshold
                        && g.can_lose_life(p)
                        && g.can_lose_game(p);
                    if in_danger {
                        return true;
                    } else if ai_danger || !before_next_turn {
                        return false;
                    }
                }
            }
            Part::Sacrifice(filter, n) => {
                let mut list: Vec<_> = objects(g, p, source, filter)
                    .into_iter()
                    .filter(|&id| {
                        g.current_controller(id) == Some(p)
                            && g.battlefield.contains(&id)
                            && !g.is_phased_out(id)
                    })
                    .collect();
                for _ in 0..*n {
                    if !sacrifice_preference(g, p, m, &list) {
                        return false;
                    }
                    let pick = tribute::preference(g, m, &list)
                        .and_then(|id| list.iter().position(|&x| x == id))
                        .unwrap_or(0);
                    list.remove(pick);
                }
            }
            _ => (),
        }
    }
    true
}

// Undying compiles to a dies trigger with an intervening +1/+1 counter test.
fn undying(o: &Object) -> bool {
    use ironsmith::ConditionExpr as C;
    o.abilities.iter().any(|a| {
        let AbilityKind::Triggered(t) = &a.kind else {
            return false;
        };
        matches!(t.intervening_if.as_ref(), Some(C::Not(inner))
            if matches!(inner.as_ref(), C::TriggeringObjectHadCounters { counter_type, min_count: 1 }
                if *counter_type == CounterType::PlusOnePlusOne))
    })
}

/// ComputerUtilCost.checkRemoveCounterCost for counters on the source.
pub(super) fn counters_ok(g: &GameState, source: ObjectId, parts: &[Part]) -> bool {
    for part in parts {
        let Part::RemoveCounter(kind, n) = part else {
            continue;
        };
        let have = g.counter_count(source, *kind);
        if have == 0 || (*kind != CounterType::Loyalty && have < *n) {
            return false;
        }
        if *kind == CounterType::PlusOnePlusOne
            && body(g, source).life <= 1
            && !g.object(source).is_some_and(undying)
        {
            return false;
        }
    }
    true
}

/// ComputerUtilCost.checkAddM1M1CounterCost.
pub(super) fn m1m1_ok(parts: &[Part]) -> bool {
    !parts
        .iter()
        .any(|p| matches!(p, Part::PutCounter(CounterType::MinusOneMinusOne)))
}

/// ComputerUtilCost.checkTapTypeCost outside of crewing, with no sources
/// already committed to other payments.
pub(super) fn tap_type_ok(g: &GameState, p: PlayerId, source: ObjectId, parts: &[Part]) -> bool {
    let taps_source = parts.iter().any(|x| matches!(x, Part::Tap));
    parts.iter().all(|part| {
        let Part::TapOther(filter, n) = part else {
            return true;
        };
        objects(g, p, source, filter)
            .into_iter()
            .filter(|&id| {
                g.current_controller(id) == Some(p)
                    && g.battlefield.contains(&id)
                    && !g.is_tapped(id)
                    && !(taps_source && id == source)
            })
            .count()
            >= *n as usize
    })
}

fn total_life(parts: &[Part]) -> Option<u32> {
    parts
        .iter()
        .filter_map(|x| match x {
            Part::Life(n) => Some(*n),
            _ => None,
        })
        .reduce(u32::saturating_add)
}

/// SpellAbilityAi.willPayCosts: life above four, then discard, sacrifice
/// and counter removal.
pub(super) fn acceptable(
    g: &GameState,
    p: PlayerId,
    source: ObjectId,
    parts: &[Part],
    m: &Memory,
) -> bool {
    total_life(parts).is_none_or(|n| life_ok(g, p, n, 4))
        && discard_ok(g, p, parts)
        && sacrifice_ok(g, p, source, parts, true, m)
        && counters_ok(g, source, parts)
}

/// The total life payment of an activation.
pub(super) fn life_total(act: &ironsmith::ability::ActivatedAbility) -> Option<u32> {
    total_life(&components(act.mana_cost.costs()))
}

/// SpellAbilityAi.canPlayWithoutRestrict after the handler accepted an
/// activation: the default checkApiLogic roll for an unrecognized effect,
/// then willPayCosts. Handlers that replace willPayCosts (ChangeZoneAi,
/// DrawAi, LifeGainAi, LifeLoseAi, CountersPutAi and UntapAi) and recognized
/// card strategies keep their own checks, as does a payment that a handler
/// has already chosen.
pub(super) fn activation(
    g: &GameState,
    p: PlayerId,
    source: ObjectId,
    act: &ironsmith::ability::ActivatedAbility,
    plan: &spell::Plan,
    times: usize,
    m: &mut Memory,
) -> bool {
    let parts = components(act.mana_cost.costs());
    // AiController.canPlayAndPayFor rejects a tap cost without the
    // creatures to tap.
    if !tap_type_ok(g, p, source, &parts) {
        return false;
    }
    if own_checks(plan) {
        return true;
    }
    match plan.primary {
        // UntapAi.willPayCosts.
        Role::Untap => m1m1_ok(&parts) && discard_ok(g, p, &parts),
        _ => (plan.kind.is_some() || repeat(m, times)) && acceptable(g, p, source, &parts, m),
    }
}

// A recognized strategy, a payment chosen by the handler, or a handler
// that replaces willPayCosts with its own version.
fn own_checks(plan: &spell::Plan) -> bool {
    plan.strategy != special::Sequence::Other
        || plan.sacrifice.is_some()
        || plan.discard.is_some()
        || matches!(
            plan.primary,
            Role::Return
                | Role::Bounce
                | Role::Exile
                | Role::Tutor
                | Role::Draw
                | Role::Life
                | Role::Drain
                | Role::Grow
        )
}

/// willPayCosts for the additional costs of a spell with a resolution
/// program.
pub(super) fn spell(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    o: &Object,
    program: &ironsmith::resolution::ResolutionProgram,
    m: &Memory,
) -> bool {
    let Some(parts) = parts(&o.additional_cost) else {
        return true;
    };
    if parts.is_empty() {
        return true;
    }
    let plan = spell::Plan::from_program(program);
    if own_checks(&plan) {
        return true;
    }
    match plan.primary {
        Role::Untap => m1m1_ok(&parts) && discard_ok(g, p, &parts),
        _ => acceptable(g, p, id, &parts, m),
    }
}

/// SpellAbilityAi.willPayUnlessCost for an unpaid offer. Forge never pays
/// for its own ability when other players could pay instead.
pub(super) fn will_pay_unless(
    g: &GameState,
    p: PlayerId,
    source: ObjectId,
    mine: bool,
    several: bool,
    parts: &[Part],
    m: &Memory,
) -> bool {
    if several && mine {
        return false;
    }
    let damage = parts.iter().all(|x| match x {
        Part::Damage(n) => damage_ok(g, p, *n, 4),
        _ => true,
    });
    total_life(parts).is_none_or(|n| life_ok(g, p, n, 4))
        && damage
        && (mine || sacrifice_ok(g, p, source, parts, true, m))
        && (mine || discard_ok(g, p, parts) || payment::ward_discard_ok(g, p, source, parts))
}

/// ComputerUtilCost.canPayCost for the parts of an offer.
pub(super) fn affordable(g: &GameState, p: PlayerId, source: ObjectId, parts: &[Part]) -> bool {
    let player = &g.players[p.index()];
    parts.iter().all(|part| match part {
        Part::Mana(cost) => {
            let request =
                ManaPaymentRequest::new(p, source, PaymentReason::Effect, (*cost).clone())
                    .with_spend_policy(g.mana_spend_policy_for_reason(
                        p,
                        Some(source),
                        PaymentReason::Effect,
                    ));
            check_mana_payment(g, &request).is_ok()
        }
        Part::Life(n) => i64::from(player.life) >= i64::from(*n) && g.can_lose_life(p),
        Part::Sacrifice(filter, n) => {
            objects(g, p, source, filter)
                .into_iter()
                .filter(|&id| g.current_controller(id) == Some(p) && g.can_be_sacrificed(id))
                .count()
                >= *n as usize
        }
        Part::Discard(n, kind) => {
            player
                .hand
                .iter()
                .filter(|&&id| kind.is_none_or(|k| g.calculated_card_types(id).contains(&k)))
                .count()
                >= *n as usize
        }
        Part::Damage(_) => true,
        _ => false,
    })
}

/// ComputerUtil.preventRunAwayActivations and the default checkApiLogic,
/// in the order of SpellAbilityAi.canPlayWithoutRestrict. Both consume
/// MyRandom only when the ability has already been activated.
pub(super) fn repeat(m: &mut Memory, times: usize) -> bool {
    if times >= 10 && f64::from(m.fraction()) >= 0.95f64.powi(times.min(1000) as i32) {
        return false;
    }
    times == 0 || m.fraction() < 0.8
}

/// The AILogic branch of canPlayWithoutRestrict. Logic other than "Once"
/// stops after one activation per turn. AlwaysOnDiscard waives the handler's
/// phase restriction at the AI's own end step with too many cards in hand.
// Exercised by the reference comparison. No compiled shape selects it yet.
#[cfg_attr(not(test), allow(dead_code))]
pub(super) fn logic(
    g: &GameState,
    p: PlayerId,
    times: usize,
    always_on_discard: bool,
    phases: bool,
) -> bool {
    times == 0 && (phases || always_on_discard && discarding(g, p))
}

/// The end step of a player who will discard down to the maximum hand size.
#[cfg_attr(not(test), allow(dead_code))]
pub(super) fn discarding(g: &GameState, p: PlayerId) -> bool {
    let player = &g.players[p.index()];
    g.turn.step == Some(Step::End)
        && g.turn.active_player == p
        && player.max_hand_size >= 0
        && player.hand.len() as i32 > player.max_hand_size
}

/// SpellAbilityAi.playReusable for an activated ability on the battlefield.
// Exercised by the reference comparison. No compiled shape selects it yet.
#[cfg_attr(not(test), allow(dead_code))]
pub(super) fn reusable(
    g: &GameState,
    p: PlayerId,
    source: ObjectId,
    act: &ironsmith::ability::ActivatedAbility,
) -> bool {
    let parts = components(act.mana_cost.costs());
    if !parts.iter().all(|x| match x {
        Part::Mana(_) | Part::Tap | Part::TapOther(..) => true,
        Part::PutCounter(k) => *k != CounterType::MinusOneMinusOne,
        _ => false,
    }) {
        return false;
    }
    // ComputerUtil.playImmediately.
    if spell::threat::on_board(g, source, Role::Save) {
        return true;
    }
    let loyalty = parts
        .iter()
        .any(|x| matches!(x, Part::PutCounter(CounterType::Loyalty)));
    if loyalty && g.turn.active_player == p && g.turn.phase == Phase::NextMain {
        return true;
    }
    g.turn.step == Some(Step::End) && next_turn(g) == Some(p)
}

/// SpellAbilityAi.doTriggerNoCost for a mandatory ability that the AI
/// declined: target an opponent, then an ally, then itself.
// Exercised by the reference comparison. No compiled shape selects it yet.
#[cfg_attr(not(test), allow(dead_code))]
pub(super) fn mandatory_player(g: &GameState, p: PlayerId, legal: &[PlayerId]) -> Option<PlayerId> {
    let opponents = legal.iter().copied().filter(|&q| g.are_opponents(p, q));
    let allies = legal
        .iter()
        .copied()
        .filter(|&q| q != p && !g.are_opponents(p, q));
    opponents
        .chain(allies)
        .chain(legal.iter().copied().filter(|&q| q == p))
        .next()
}

// Consequences whose Forge handlers inherit willPayUnlessCost unchanged.
fn base_consequence(e: &Effect) -> bool {
    matches!(
        cards::instruction(e).0.effect_kind(),
        K::GainLifeEffect
            | K::PutCountersEffect
            | K::ApplyContinuousEffect
            | K::MillEffect
            | K::ScryEffect
            | K::SurveilEffect
    )
}

// An unless clause: a payment ("unless any player pays {1}") or an
// alternative action ("unless that player discards a card").
enum Offer<'a> {
    Pays(&'a ironsmith::effects::UnlessPaysEffect),
    Action(&'a ironsmith::effects::UnlessActionEffect),
}

fn find_unless<'a>(e: &'a Effect, depth: u8, out: &mut Vec<Offer<'a>>) {
    if depth > 16 {
        return;
    }
    let e = cards::instruction(e);
    if let Some(u) = e.downcast_ref::<ironsmith::effects::UnlessPaysEffect>() {
        out.push(Offer::Pays(u));
        return;
    }
    if let Some(u) = e.downcast_ref::<ironsmith::effects::UnlessActionEffect>() {
        out.push(Offer::Action(u));
        return;
    }
    if let Some(each) = e.downcast_ref::<ironsmith::effects::ForPlayersEffect>() {
        for child in &each.effects {
            find_unless(child, depth + 1, out);
        }
    }
    if let Some(seq) = e.downcast_ref::<ironsmith::effects::SequenceEffect>() {
        for child in &seq.effects {
            find_unless(child, depth + 1, out);
        }
    }
}

// Every unless clause a source can offer, from its spell and abilities.
fn all_offers(o: &Object) -> Vec<Offer<'_>> {
    let mut out = vec![];
    let programs = o
        .spell_effect
        .iter()
        .map(|p| &**p)
        .chain(o.abilities.iter().filter_map(|a| match &a.kind {
            AbilityKind::Activated(act) => Some(&act.effects),
            AbilityKind::Triggered(t) => Some(&t.effects),
            _ => None,
        }));
    for program in programs {
        for e in program.segments.iter().flat_map(|s| &s.default_effects) {
            find_unless(e, 0, &mut out);
        }
    }
    out
}

/// The unless payments a source can offer, from its spell and abilities.
pub(super) fn offers(o: &Object) -> Vec<&ironsmith::effects::UnlessPaysEffect> {
    all_offers(o)
        .into_iter()
        .filter_map(|x| match x {
            Offer::Pays(u) => Some(u),
            Offer::Action(_) => None,
        })
        .collect()
}

// The prompt IronSmith shows for an unless action (unless_action.rs).
const ACTION_PROMPT: &str = "Perform alternative action to prevent effect?";

/// PlayerControllerAi.payCostToPreventEffect for an IronSmith offer to pay
/// an unless cost. Returns None for offers handled elsewhere.
pub(super) fn unless(g: &GameState, c: &BooleanContext, m: &Memory) -> Option<bool> {
    let source = c.source?;
    let o = g.object(source)?;
    let (effects, parts, player) = if c.description == ACTION_PROMPT {
        // The prompt does not name the action: answer only when the source
        // offers exactly one.
        let mut actions = all_offers(o).into_iter().filter_map(|x| match x {
            Offer::Action(u) => Some(u),
            Offer::Pays(_) => None,
        });
        let offer = actions.next()?;
        if actions.next().is_some() || offer.alternative.is_empty() {
            return None;
        }
        let parts = offer.alternative.iter().map(effect_part).collect::<Vec<_>>();
        (&offer.effects, parts, &offer.player)
    } else {
        let prompt = c.description.strip_suffix(" to prevent effect?")?;
        let offer = offers(o).into_iter().find(|u| u.cost.display() == prompt)?;
        (&offer.effects, parts(&offer.cost)?, &offer.player)
    };
    if !effects
        .iter()
        .filter(|e| cards::instruction(e).0.effect_kind() != K::TargetOnlyEffect)
        .all(base_consequence)
        && !spell::sacrifice::unless_consequences(effects)
    {
        return None;
    }
    if parts.iter().any(|x| matches!(x, Part::Other)) {
        return None;
    }
    let p = c.player;
    let mine = g.controller_of(o) == p;
    let several = matches!(player, ironsmith::PlayerFilter::Any);
    if spell::sacrifice::refuses_unless(g, p, g.controller_of(o), several, effects) {
        return Some(false);
    }
    Some(
        will_pay_unless(g, p, source, mine, several, &parts, m) && affordable(g, p, source, &parts),
    )
}
