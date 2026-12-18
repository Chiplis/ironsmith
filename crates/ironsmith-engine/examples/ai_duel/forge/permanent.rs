// SPDX-License-Identifier: GPL-3.0-or-later
//! PermanentAi and PermanentCreatureAi. The engine decides which
//! permissions allow casting, including temporary grants of flash.
use super::*;
use ironsmith::{
    AlternativeCastingMethod as Alt, CastingMethod, ChooseSpec, ConditionExpr, Effect,
    PlayerFilter as P, Supertype, Value,
    combat_state::AttackTarget,
    costs::PaymentReason,
    effect::{Restriction, ValueComparisonOperator},
    effects::{
        AmassEffect, CreateTokenEffect, LoseLifeEffect, LoseTheGameEffect, ReturnToHandEffect,
        SacrificeEffect, SacrificeTargetEffect, SequenceEffect, ShuffleObjectsIntoLibraryEffect,
        UnlessPaysEffect,
    },
    mana_payment::{ManaPaymentRequest, check_mana_payment},
    resolution::ResolutionProgram,
};
use ironsmith_core::{EventCause, StaticAbilityPayload, trigger_model::TriggerKind};

pub(super) fn entry_trigger(o: &Object) -> bool {
    o.abilities.iter().any(|a| {
        let AbilityKind::Triggered(t) = &a.kind else {
            return false;
        };
        entrance::enters(t)
    })
}

pub(super) fn duplicate(g: &GameState, p: PlayerId, o: &Object) -> bool {
    if punishers::non_stacking(g, p, o) {
        return true;
    }
    let world = o.supertypes.contains(&Supertype::World);
    let mine = || {
        g.battlefield
            .iter()
            .copied()
            .filter(move |&id| g.current_controller(id) == Some(p) && !g.is_phased_out(id))
    };
    if world && mine().any(|id| g.current_has_supertype(id, Supertype::World)) {
        return true;
    }
    if !o.is_legendary() {
        return false;
    }
    let named: Vec<_> = mine()
        .filter(|&id| g.object(id).is_some_and(|other| other.name == o.name))
        .collect();
    // AILegendaryException TwoCopiesAllowed (Brothers Yamazaki) is read from
    // the card's own conditional legend rule exception. Card.ignoreLegendRule
    // also exempts the new copy while the copies in play have the exception.
    if o.abilities
        .iter()
        .any(|a| matches!(&a.kind, AbilityKind::Static(s) if legend_exception(s)))
    {
        return named.len() > 1
            && !named
                .iter()
                .any(|&id| g.object_has_static_ability_id(id, Key::LegendRuleDoesntApply));
    }
    !named.is_empty()
}

// A conditional exception reports the grant id but keeps the model id.
fn legend_exception(s: &ironsmith::static_abilities::StaticAbility) -> bool {
    s.id() == Key::LegendRuleDoesntApply
        || s.compiled_model()
            .is_some_and(|m| m.id == Some(Key::LegendRuleDoesntApply))
}

pub(super) fn incoming_damage(g: &GameState, p: PlayerId) -> (usize, [i32; 2]) {
    let Some(combat) = g.combat.as_ref() else {
        return (0, [0; 2]);
    };
    let mut count = 0;
    let mut amount = [0i32; 2];
    for attack in &combat.attackers {
        if !matches!(attack.target,AttackTarget::Player(who) if who==p) {
            continue;
        }
        count += 1;
        let a = body(g, attack.creature);
        let blockers: Vec<_> = combat
            .blockers
            .get(&attack.creature)
            .into_iter()
            .flatten()
            .filter(|&&b| g.object(b).is_some_and(|o| o.zone == Zone::Battlefield))
            .map(|&b| body(g, b))
            .collect();
        // ComputerUtilCombat.lifeThatWouldRemain checks getBlockers(),
        // even after combat damage removed the last blocker. This is
        // Forge's risk estimate, independent of damage assignment rules.
        let group = blockers.iter().collect::<Vec<_>>();
        amount[usize::from(a.infect)] += combat::exchange(&a, &group).through;
    }
    (count, amount)
}

// LifeGainAi consults ComputerUtilCombat.lifeInDanger even before the
// opponent has declared attackers. A combat with no attackers still
// consumes the profile's threshold rolls.
pub(super) fn danger_before_damage(g: &GameState, p: PlayerId, memory: &mut Memory) -> bool {
    if g.turn.active_player == p
        || !g.can_lose_game(p)
        || !matches!(
            g.turn.step,
            Some(Step::BeginCombat | Step::DeclareAttackers | Step::DeclareBlockers)
        )
        || (g.combat.is_none() && g.turn_store.combat_phases_started_this_turn == 0)
    {
        return false;
    }
    let (_, [damage, poison]) = incoming_damage(g, p);
    let who = &g.players[p.index()];
    let counters = who.poison_counters as i32;
    if g.can_get_poison_counters(p) && poison + counters > counters.max(7) {
        return true;
    }
    let threshold = memory.danger_threshold().min(who.life);
    g.can_lose_life(p) && who.life.saturating_sub(damage) < threshold
}

pub(super) fn incoming(g: &GameState, p: PlayerId) -> (usize, bool) {
    let (count, amount) = incoming_damage(g, p);
    let who = &g.players[p.index()];
    (
        count,
        g.can_lose_game(p)
            && ((g.can_lose_life(p) && amount[0] >= who.life)
                || (g.can_get_poison_counters(p) && amount[1] + who.poison_counters as i32 >= 10)),
    )
}

pub(super) fn creature(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    o: &Object,
    main_one: bool,
    memory: &mut Memory,
) -> bool {
    let own = g.turn.active_player == p;
    let me = &g.players[p.index()];
    let etb = entry_trigger(o);
    // A 0/0 may be useful if it brings a trigger or has a replacement
    // effect changing how it enters. Leave variable characteristics alone.
    if !etb
        && o.abilities
            .iter()
            .all(|a| matches!(&a.kind,AbilityKind::Static(s) if s.id()==Key::Flash))
        && !o.mana_cost.as_ref().is_some_and(|m| m.has_x())
        && g.calculated_toughness(id).is_some_and(|t| t <= 0)
    {
        return false;
    }
    let explicit = o.has_static_ability_id(Key::Flash);
    if !explicit
        && own
        && g.stack.is_empty()
        && matches!(g.turn.phase, Phase::FirstMain | Phase::NextMain)
    {
        return true;
    }
    let end = g.turn.step == Some(Step::End);
    let (attacking, lethal) = incoming(g, p);
    if me.mana_pool.total() > 0
        || lethal
        || (own && end && me.max_hand_size >= 0 && me.hand.len() as i32 > me.max_hand_size)
    {
        return true;
    }
    let past_upkeep = own && g.turn.phase != Phase::Beginning;
    if g.is_commander_object(id) && past_upkeep
        || own && g.turn.phase == Phase::FirstMain && main_one
    {
        return true;
    }
    if let Some(willing) = ambush::willing(g, p, o, memory) {
        return willing;
    }
    let enemy = g.are_opponents(p, g.turn.active_player);
    if enemy && g.turn.step == Some(Step::DeclareAttackers) && attacking > 0 {
        let blockers = g
            .battlefield
            .iter()
            .filter(|&&b| {
                g.current_controller(b) == Some(p)
                    && !g.is_tapped(b)
                    && g.can_block(b)
                    && g.calculated_card_types(b).contains(&CardType::Creature)
            })
            .count();
        if attacking > blockers {
            // All four profiles have a 100 percent chance of adding a
            // valuable blocker, but the test still advances the stream.
            memory.percent_roll();
            return true;
        }
    }
    if etb {
        memory.percent_roll();
        return past_upkeep
            || enemy
            || memory.percent_roll() < memory.profile.settings().flash_early;
    }
    end && g
        .upcoming_turn_player()
        .or_else(|| g.next_player_in_game_after(g.turn.active_player))
        == Some(p)
}

/// ComputerUtil.castPermanentInMain1 is shared by spell selection and
/// AttachAi's prediction. The second result is the immediate combat bonus.
pub(super) fn combat_timing(g: &GameState, p: PlayerId, o: &Object) -> (bool, bool) {
    let haste = o.has_static_ability_id(Key::Haste);
    // An anthem for other permanents with its own name (Brothers Yamazaki)
    // has no BuffedBy hint in Forge.
    let combat_buff = o.abilities.iter().any(|a| {
        matches!(&a.kind,AbilityKind::Static(s) if s.anthem_payload().is_some_and(|anthem| {
            !anthem.filter.as_ref().is_some_and(|f| f.name.is_some() || f.shares_name)
        }))
    });
    let can_attack_now = haste && !o.has_static_ability_id(Key::Defender);
    let enables_attack = combat_buff || o.has_subtype(ironsmith::Subtype::Equipment);
    let combat_synergy = g.battlefield.iter().any(|&x| {
        g.current_controller(x) == Some(p)
            && ((!o.is_creature() && g.object_has_static_ability_id(x, Key::Prowess))
                || (enables_attack
                    && g.calculated_card_types(x).contains(&CardType::Creature)
                    && !g.is_tapped(x)
                    && !g.is_summoning_sick(x)))
    });
    (
        can_attack_now || combat_synergy || anti_buffed::main1(g, p, o),
        haste || combat_buff,
    )
}

fn walk(e: &Effect, test: &mut dyn FnMut(&Effect) -> bool, depth: u8) -> bool {
    if depth > 32 {
        return false;
    }
    let inner = cards::instruction(e);
    if test(e) || !std::ptr::eq(inner, e) && test(inner) {
        return true;
    }
    let mut found = false;
    e.visit_child_effects(&mut |child| found = found || walk(child, test, depth + 1));
    found
}

fn any(program: &ResolutionProgram, mut test: impl FnMut(&Effect) -> bool) -> bool {
    program
        .segments
        .iter()
        .flat_map(|s| &s.default_effects)
        .any(|e| walk(e, &mut test, 0))
}

fn triggers(o: &Object) -> impl Iterator<Item = (&TriggerKind, &ResolutionProgram)> {
    o.abilities.iter().filter_map(|a| match &a.kind {
        AbilityKind::Triggered(t) => Some((&t.trigger.compiled_model()?.kind, &t.effects)),
        _ => None,
    })
}

fn statics(o: &Object) -> impl Iterator<Item = &ironsmith::static_abilities::StaticAbility> {
    o.abilities.iter().filter_map(|a| match &a.kind {
        AbilityKind::Static(s) => Some(s),
        _ => None,
    })
}

fn affordable(g: &GameState, p: PlayerId, id: ObjectId, cost: &ironsmith::ManaCost) -> bool {
    let request = ManaPaymentRequest::new(p, id, PaymentReason::CastSpell, cost.clone())
        .with_spend_policy(g.mana_spend_policy_for_cast(p, Some(id)));
    check_mana_payment(g, &request).is_ok()
}

fn sacrifices_self(e: &Effect) -> bool {
    e.downcast_ref::<SacrificeTargetEffect>()
        .is_some_and(|s| matches!(s.target.base(), ChooseSpec::Source))
}

// The unconditional instructions of a program: its default effects with
// sequences flattened. May, If, Unless and Otherwise branches don't count.
fn top_level(program: &ResolutionProgram) -> Vec<&Effect> {
    fn flatten<'a>(e: &'a Effect, out: &mut Vec<&'a Effect>, depth: u8) {
        let e = cards::instruction(e);
        match e.downcast_ref::<SequenceEffect>() {
            Some(seq) if depth < 8 => seq.effects.iter().for_each(|x| flatten(x, out, depth + 1)),
            _ => out.push(e),
        }
    }
    let mut out = vec![];
    for segment in &program.segments {
        if !segment.self_replacements.is_empty() {
            continue;
        }
        segment
            .default_effects
            .iter()
            .for_each(|e| flatten(e, &mut out, 0));
    }
    out
}

// The triggered abilities of a card with their intervening-if conditions.
fn triggered(o: &Object) -> impl Iterator<Item = &ironsmith::ability::TriggeredAbility> {
    o.abilities.iter().filter_map(|a| match &a.kind {
        AbilityKind::Triggered(t) => Some(t),
        _ => None,
    })
}

/// The EndOfTurnLeavePlay hint (Ball Lightning, Viashino Sandstalker,
/// Lightning Shrieker): an unconditional end step trigger that sacrifices
/// the permanent, returns it to its owner's hand or shuffles it into its
/// owner's library.
pub(super) fn leaves_at_end(o: &Object) -> bool {
    triggered(o).any(|t| {
        t.intervening_if.is_none()
            && t.trigger
                .compiled_model()
                .is_some_and(|m| matches!(m.kind, TriggerKind::BeginningOfEndStep { .. }))
            && top_level(&t.effects).into_iter().any(|e| {
                sacrifices_self(e)
                    || e.downcast_ref::<ReturnToHandEffect>()
                        .is_some_and(|r| matches!(r.spec.base(), ChooseSpec::Source))
                    || e.downcast_ref::<ShuffleObjectsIntoLibraryEffect>()
                        .is_some_and(|s| matches!(s.target.base(), ChooseSpec::Source))
            })
    })
}

fn alternative<'a>(o: &'a Object, method: &CastingMethod) -> Option<&'a Alt> {
    match method {
        CastingMethod::Alternative(i) => o.alternative_casts.get(*i),
        _ => None,
    }
}

/// PermanentCreatureAi.checkPhaseRestrictions for dash, blitz and
/// EndOfTurnLeavePlay. Some(false) refuses, Some(true) casts without the
/// flash and Main 1 checks (dash returns before them in Forge).
pub(super) fn phase(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    o: &Object,
    method: &CastingMethod,
    memory: &mut Memory,
) -> Option<bool> {
    let own = g.turn.active_player == p;
    let step = g.turn.step;
    let before_attackers = match g.turn.phase {
        Phase::Beginning | Phase::FirstMain => true,
        Phase::Combat => matches!(step, None | Some(Step::BeginCombat)),
        _ => false,
    };
    match alternative(o, method) {
        Some(Alt::Dash { .. }) => {
            if !own || !before_attackers {
                return Some(false);
            }
            // Dash only when the creature can't be cast normally.
            if o.mana_cost
                .as_deref()
                .is_some_and(|cost| affordable(g, p, id, cost))
            {
                return Some(false);
            }
            let mut trial = simulation::observation(g, p);
            let Some(dashed) = trial.move_object(
                id,
                Zone::Battlefield,
                EventCause::from_spell_resolution(id, p),
            ) else {
                return Some(false);
            };
            trial.remove_summoning_sickness(dashed);
            return Some(animate::attacks(&trial, p, dashed, memory));
        }
        Some(Alt::Blitz { .. })
            if matches!(
                g.turn.phase,
                Phase::Combat | Phase::NextMain | Phase::Ending
            ) =>
        {
            return Some(false);
        }
        _ => (),
    }
    let after_attackers = match g.turn.phase {
        Phase::Combat => !matches!(
            step,
            None | Some(Step::BeginCombat | Step::DeclareAttackers)
        ),
        Phase::NextMain | Phase::Ending => true,
        _ => false,
    };
    // PermanentCreatureAi only: noncreature permanents ignore the hint.
    if o.is_creature() && leaves_at_end(o) && (!own || after_attackers) {
        return Some(false);
    }
    None
}

fn converge(o: &Object) -> bool {
    statics(o).any(|s| {
        matches!(s.compiled_model().map(|m| &m.payload),
            Some(StaticAbilityPayload::EntersWithCountersValue { count, .. })
                if matches!(count.unhinted(), Value::ColorsOfManaSpentToCastThisSpell))
    })
}

// ComputerUtilMana.getConvergeCount pays X with new colors first. Raise X
// only while an untapped source adds a color the colored pips don't use.
fn converge_x(g: &GameState, p: PlayerId, id: ObjectId, cost: &ironsmith::ManaCost) -> u32 {
    use ironsmith::ManaSymbol as M;
    let mut colors = [false; 5];
    for &x in &g.battlefield {
        if g.current_controller(x) != Some(p) || g.is_phased_out(x) || g.is_tapped(x) {
            continue;
        }
        let Some(source) = g.object(x) else { continue };
        if !source.is_land() && !source.abilities.iter().any(|a| a.is_mana_ability()) {
            continue;
        }
        let made = production::Production::from(
            source,
            &cards::features(source),
            source.is_creature() && g.is_summoning_sick(x),
        );
        for (seen, &n) in colors.iter_mut().zip(&made.pips) {
            *seen |= n > 0;
        }
    }
    for pip in cost.pips() {
        let [symbol] = pip.as_slice() else { continue };
        let i = match symbol {
            M::White => 0,
            M::Blue => 1,
            M::Black => 2,
            M::Red => 3,
            M::Green => 4,
            _ => continue,
        };
        colors[i] = false;
    }
    let new = colors.iter().filter(|&&c| c).count() as u32;
    new.min(choices::payable_x(g, p, id, new, None).unwrap_or(0))
}

/// PermanentAi's multikicker count: as many kicks as are affordable on
/// top of the spell's mana cost, at most ten.
pub(super) fn kicks(g: &GameState, p: PlayerId, id: ObjectId, o: &Object) -> Option<u32> {
    use ironsmith_core::OptionalCostKind as Kind;
    let kicker = o
        .optional_costs
        .iter()
        .find(|opt| opt.kind == Kind::Multikicker)?;
    let extra = kicker.cost.mana_cost()?;
    let mut running = o.mana_cost.as_deref()?.clone();
    for n in 0..10 {
        running = running.combined_with(extra);
        if !affordable(g, p, id, &running) {
            return Some(n);
        }
    }
    Some(10)
}

// The mana costs of "sacrifice it unless you pay" upkeep triggers.
fn upkeep_cost(o: &Object) -> Option<ironsmith::ManaCost> {
    let mut total: Option<ironsmith::ManaCost> = None;
    for (kind, program) in triggers(o) {
        if !matches!(kind, TriggerKind::BeginningOfUpkeep { .. }) {
            continue;
        }
        any(program, |e| {
            if let Some(u) = e.downcast_ref::<UnlessPaysEffect>()
                && u.effects.iter().any(|x| {
                    walk(
                        x,
                        &mut |y| {
                            sacrifices_self(y) || y.downcast_ref::<SacrificeEffect>().is_some()
                        },
                        0,
                    )
                })
                && let Some(cost) = u.cost.mana_cost()
            {
                total = Some(match total.take() {
                    Some(sum) => sum.combined_with(cost),
                    None => cost.clone(),
                });
            }
            false
        });
    }
    total
}

/// The AICastPreference hints, read from the compiled card:
/// NeverCastIfLifeBelow from a recurring upkeep life loss (three upkeeps
/// of margin, Bitterblossom's 4) and from skipping draws for life
/// payments (Necropotence's 7), NeverCastIfLifeAbove 5 from surviving
/// at 0 life (Transcendence) and MaxControlledGlobally 1 for permanents
/// whose only effect is a grant to every creature (Mass Hysteria).
fn preferred(g: &GameState, p: PlayerId, o: &Object) -> bool {
    let life = g.players[p.index()].life;
    for (kind, program) in triggers(o) {
        if !matches!(kind, TriggerKind::BeginningOfUpkeep { player: P::You }) {
            continue;
        }
        // Bitterblossom and Dreadhorde Invasion: the same trigger pays for
        // a token or an amass. A plain upkeep life loss carries no hint.
        let effects = top_level(program);
        let mut loss = 0;
        for e in &effects {
            if let Some(l) = e.downcast_ref::<LoseLifeEffect>()
                && matches!(
                    l.player.base(),
                    ChooseSpec::Player(P::You) | ChooseSpec::SourceController
                )
                && let Value::Fixed(n) = l.amount.unhinted()
            {
                loss += n;
            }
        }
        let builds = effects.iter().any(|e| {
            e.downcast_ref::<CreateTokenEffect>().is_some()
                || e.downcast_ref::<AmassEffect>().is_some()
        });
        if builds && loss > 0 && life < 3 * loss + 1 {
            return false;
        }
    }
    // Necropotence and Yawgmoth's Bargain: draws replaced by life payments.
    let skips_draw = statics(o).any(|s| {
        matches!(
            s.compiled_model().map(|m| &m.payload),
            Some(StaticAbilityPayload::PlayerSkipsDrawStep { player: P::You })
        )
    });
    let pays_life = o.abilities.iter().any(|a| {
        matches!(&a.kind, AbilityKind::Activated(act)
            if act.mana_cost.costs().iter().any(|c| c.life_amount().is_some()))
    });
    if skips_draw && pays_life && life < 7 {
        return false;
    }
    // Transcendence: surviving at 0 life together with losing the game at
    // a high life total. Phyrexian Unlife and Lich have no such drawback.
    let loses_high = triggered(o).any(|t| {
        matches!(
            &t.intervening_if,
            Some(ConditionExpr::ValueComparison {
                left: Value::LifeTotal(P::You),
                operator: ValueComparisonOperator::GreaterThanOrEqual
                    | ValueComparisonOperator::GreaterThan,
                ..
            })
        ) && top_level(&t.effects).into_iter().any(|e| {
            e.downcast_ref::<LoseTheGameEffect>()
                .is_some_and(|l| matches!(l.player, P::You))
        })
    });
    if loses_high
        && statics(o).any(|s| {
            matches!(
                s.rule_restriction_parts(),
                Some((Restriction::LoseGameForZeroLife(P::You), _, _))
            )
        })
        && life > 5
    {
        return false;
    }
    let unique = !o.is_creature()
        && !o.abilities.is_empty()
        && statics(o).count() == o.abilities.len()
        && statics(o).all(|s| {
            matches!(s.compiled_model().map(|m| &m.payload),
                Some(StaticAbilityPayload::GrantObjectAbilityForFilter(grant))
                    if grant.filter.controller.is_none() && grant.condition.is_none())
        });
    !(unique
        && g.battlefield
            .iter()
            .any(|&x| !g.is_phased_out(x) && g.object(x).is_some_and(|other| other.name == o.name)))
}

// Only a nonpositive printed toughness or a static that can lower
// toughness needs the simulated entry.
fn shrinkable(g: &GameState, id: ObjectId) -> bool {
    g.calculated_toughness(id).is_none_or(|t| t <= 0)
        || g.battlefield.iter().any(|&x| {
            !g.is_phased_out(x)
                && g.object(x).is_some_and(|other| {
                    statics(other).any(|s| {
                        s.anthem_payload().is_some_and(
                        |a| !matches!(a.toughness, ironsmith_core::AnthemValue::Fixed(n) if n >= 0),
                    )
                    })
                })
        })
}

/// PermanentAi.checkApiLogic after the legend and world checks, and
/// PermanentCreatureAi's toughness check. None refuses the spell,
/// otherwise the X to pay for a converge spell.
pub(super) fn api(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    o: &Object,
    method: &CastingMethod,
) -> Option<Option<u32>> {
    let printed = o.mana_cost.as_deref();
    let mut x = None;
    match alternative(o, method).and_then(|alt| alt.total_cost()) {
        // A free alternative cost with an X in the card's cost.
        Some(total)
            if printed.is_some_and(|cost| cost.has_x())
                && total.costs().iter().all(|c| !c.is_mana_cost())
                || total
                    .mana_cost()
                    .is_some_and(|m| m.mana_value() == 0 && !m.has_x())
                    && printed.is_some_and(|cost| cost.has_x()) =>
        {
            return None;
        }
        Some(_) => (),
        None => {
            if let Some(cost) = printed
                && cost.has_x()
                && converge(o)
            {
                x = Some(converge_x(g, p, id, cost));
            }
            // Everflowing Chalice: never cast a {0} card without a kick.
            if printed.is_some_and(|cost| cost.mana_value() == 0 && !cost.has_x())
                && kicks(g, p, id, o) == Some(0)
            {
                return None;
            }
        }
    }
    if let Some(cost) = upkeep_cost(o)
        && !affordable(g, p, id, &cost)
    {
        return None;
    }
    if !preferred(g, p, o) {
        return None;
    }
    if o.is_creature()
        && !printed.is_some_and(|cost| cost.has_x())
        && !entry_trigger(o)
        && !o.has_static_ability_id(Key::EnterWithCounters)
        && shrinkable(g, id)
    {
        // ComputerUtilCard.applyStaticContPT on a copy entering under our control.
        let mut trial = simulation::observation(g, p);
        if let Some(copy) = trial.move_object(
            id,
            Zone::Battlefield,
            EventCause::from_spell_resolution(id, p),
        ) && trial.calculated_toughness(copy).is_some_and(|t| t <= 0)
        {
            return None;
        }
    }
    Some(x)
}
