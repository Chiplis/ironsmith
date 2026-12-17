// SPDX-License-Identifier: GPL-3.0-or-later
//! ScryAi and SurveilAi: phase restrictions, BestOpportunity, the X scry,
//! targeted scry and the life cost of a surveil activation.
use super::*;
use ironsmith::{
    PlayerFilter, Value,
    ability::ActivatedAbility,
    effects::{ScryEffect, SurveilEffect},
    resolution::ResolutionProgram,
};
use ironsmith_core::effect_capabilities::EffectKind as K;

#[derive(Clone, Copy, PartialEq)]
enum Api {
    Scry,
    Surveil,
}

struct Look<'a> {
    api: Api,
    count: &'a Value,
    player: &'a PlayerFilter,
    // Instructions after the scry or surveil.
    rest: Vec<&'a ironsmith::Effect>,
}

fn flatten<'a>(e: &'a ironsmith::Effect, out: &mut Vec<&'a ironsmith::Effect>, depth: u8) {
    let e = cards::instruction(e);
    if depth < 32
        && let Some(seq) = e.downcast_ref::<ironsmith::effects::SequenceEffect>()
    {
        for child in &seq.effects {
            flatten(child, out, depth + 1);
        }
    } else {
        out.push(e);
    }
}

fn look(program: &ResolutionProgram) -> Option<Look<'_>> {
    let mut all = vec![];
    for e in program.segments.iter().flat_map(|s| &s.default_effects) {
        flatten(e, &mut all, 0);
    }
    let mut effects = all
        .into_iter()
        .skip_while(|e| e.0.effect_kind() == K::TargetOnlyEffect);
    let first = effects.next()?;
    let (api, count, player) = if let Some(s) = first.downcast_ref::<ScryEffect>() {
        (Api::Scry, &s.count, &s.player)
    } else if let Some(s) = first.downcast_ref::<SurveilEffect>() {
        (Api::Surveil, &s.count, &s.player)
    } else {
        return None;
    };
    Some(Look {
        api,
        count,
        player,
        rest: effects.collect(),
    })
}

/// A spell or ability whose primary effect is a scry, as ApiType.Scry.
pub(super) fn is_scry(program: &ResolutionProgram) -> bool {
    look(program).is_some_and(|l| l.api == Api::Scry)
}

// Cost.isReusuableResource: tap, untap and mana costs and added counters
// other than -1/-1, on an ability.
fn reusable(act: &ActivatedAbility) -> bool {
    act.mana_cost.costs().iter().all(|c| {
        c.requires_tap()
            || c.mana_cost_ref().is_some()
            || c.effect_ref().is_some_and(|e| {
                cards::instruction(e)
                    .downcast_ref::<ironsmith::effects::PutCountersEffect>()
                    .is_some_and(|p| {
                        p.counter_type != ironsmith::object::CounterType::MinusOneMinusOne
                    })
            })
    })
}

fn has_mana(act: &ActivatedAbility) -> bool {
    act.mana_cost
        .costs()
        .iter()
        .any(|c| c.mana_cost_ref().is_some())
}

fn taps(act: &ActivatedAbility) -> bool {
    act.mana_cost.costs().iter().any(|c| c.requires_tap())
}

// ComputerUtilMana.hasEnoughManaSourcesToCast, counting each mana source
// as one mana. The payment walk rolls isManaSourceReserved once for each
// mana it pays, so a card rolls for its mana value or every source.
fn castable(g: &GameState, p: PlayerId, o: &Object, memory: &mut Memory) -> bool {
    let sources = g
        .battlefield
        .iter()
        .filter(|&&s| {
            g.current_controller(s) == Some(p)
                && g.object(s).is_some_and(|x| {
                    production::Production::from(x, &cards::features(x), false).maximum > 0
                })
        })
        .count() as i32;
    let value = mana_value(o);
    for _ in 0..value.min(sources) {
        let _reserve = memory.percent_roll();
    }
    value <= sources
}

fn best_opportunity(source: &Object, look: &Look, act: Option<&ActivatedAbility>) -> bool {
    match act {
        // An activation whose only effect is the scry, paid with mana and
        // by sacrificing its source (the Omen cycle).
        Some(a) => {
            look.rest.is_empty()
                && !taps(a)
                && has_mana(a)
                && a.mana_cost.costs().iter().any(|c| c.is_sacrifice_self())
        }
        // An instant that scries, then draws at least as many cards
        // (Glimmer of Genius, Behold the Multiverse).
        None => {
            let Some(scried) = look.count.constant_integer() else {
                return false;
            };
            source.card_types.contains(&CardType::Instant)
                && look.rest.first().is_some_and(|e| {
                    e.downcast_ref::<ironsmith::effects::DrawCardsEffect>()
                        .and_then(|d| d.count.constant_integer())
                        .is_some_and(|n| n >= scried && n > 1)
                })
                && !look
                    .rest
                    .iter()
                    .any(|e| matches!(e.0.effect_kind(), K::LoseLifeEffect | K::DiscardEffect))
        }
    }
}

// The player's next turn follows this end step.
fn before_our_turn(g: &GameState, p: PlayerId) -> bool {
    let next = g
        .turn_store
        .extra_turns
        .last()
        .copied()
        .or_else(|| g.next_player_in_game_after(g.turn.active_player));
    g.turn.step == Some(Step::End) && next == Some(p)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn score(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    instant: bool,
    activation: Option<&ActivatedAbility>,
    plan: &mut Plan,
    memory: &mut Memory,
) -> Option<i32> {
    if let Some(score) = dig_until(g, p, id, program, plan, memory) {
        return Some(score);
    }
    if let Some(score) = dig(g, p, id, program, instant, activation, plan, memory) {
        return Some(score);
    }
    let look = look(program)?;
    // Brain in a Jar keeps its own logic in charge.rs.
    if activation.is_some_and(charge::matches) {
        return None;
    }
    let source = g.object(id)?;
    let own = g.turn.active_player == p;
    let sorcery = match activation {
        Some(a) => {
            a.is_loyalty_ability || a.timing == ironsmith::ability::ActivationTiming::SorcerySpeed
        }
        None => {
            !instant
                && !source.card_types.contains(&CardType::Instant)
                && !source.has_static_ability_id(Key::Flash)
        }
    };
    let walker = activation.is_some_and(|a| a.is_loyalty_ability);
    let creature =
        g.calculated_card_types(id).contains(&CardType::Creature) || source.is_creature();
    let end = before_our_turn(g, p);
    // checkPhaseRestrictions.
    let phase = if activation.is_some_and(|a| taps(a) && (has_mana(a) || creature) && !sorcery) {
        end
    } else if look.api == Api::Surveil && activation.is_none() && !source.is_permanent() && !sorcery
    {
        end
    } else if look.api == Api::Scry && best_opportunity(source, &look, activation) {
        // Every nonland hand card with a mana cost walks its payment, the
        // scry spell itself included.
        let mut other = false;
        for &card in &g.players[p.index()].hand {
            let Some(o) = g.object(card) else { continue };
            if o.is_land() || o.mana_cost.as_ref().is_none_or(|m| m.mana_value() == 0) {
                continue;
            }
            if castable(g, p, o, memory) && !o.spell_effect.as_deref().is_some_and(is_scry) {
                other = true;
            }
        }
        (!other && own && !matches!(g.turn.phase, Phase::Beginning)) || end
    } else if own {
        if sorcery {
            g.turn.phase == Phase::FirstMain || walker
        } else {
            g.turn.step == Some(Step::Upkeep)
        }
    } else {
        true
    };
    if !phase {
        return Some(0);
    }
    let me = &g.players[p.index()];
    if me.library.is_empty() {
        return Some(0);
    }
    // SurveilAi: only pay life above SURVEIL_LIFEPERC_AFTER_PAYING_LIFE.
    if look.api == Api::Surveil
        && let Some(life) = activation.and_then(costs::life_total)
        && !costs::life_ok(
            g,
            p,
            life,
            me.starting_life * memory.profile.settings().surveil_life / 100,
        )
    {
        return Some(0);
    }
    let mut yes = memory.fraction() <= if sorcery { 0.667 } else { 0.4 };
    // playReusable.
    if let Some(a) = activation
        && reusable(a)
        && (walker && g.turn.phase == Phase::NextMain && own || end)
    {
        yes = true;
    }
    // A targeted scry chooses us, then a teammate.
    let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
        g,
        program,
        p,
        Some(id),
        None,
    );
    if look.api == Api::Scry
        && let [req] = reqs.as_slice()
        && matches!(look.player, PlayerFilter::Target(_))
    {
        let who = std::iter::once(p)
            .chain(
                g.players
                    .iter()
                    .map(|q| q.id)
                    .filter(|&q| q != p && !g.are_opponents(p, q)),
            )
            .find(|&q| req.legal_targets.contains(&Target::Player(q)));
        yes = who.is_some();
        plan.announcement.targets = who.map(|q| vec![Target::Player(q)]);
    }
    if look.api == Api::Scry && matches!(look.count.unhinted(), Value::X) && activation.is_none() {
        let x = payable_x(g, p, id, 99, Some(memory)).unwrap_or(0);
        if x == 0 {
            return Some(0);
        }
        plan.pay_x = Some(x);
    }
    Some(if yes { 450 } else { 0 })
}

// DigUntilAi.checkApiLogic for a dig through a target opponent's library
// (Mind Funeral): target the preferred defender, and refuse an empty
// library.
fn dig_until(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    plan: &mut Plan,
    memory: &mut Memory,
) -> Option<i32> {
    let mut all = vec![];
    for e in program.segments.iter().flat_map(|s| &s.default_effects) {
        flatten(e, &mut all, 0);
    }
    let consult = all
        .into_iter()
        .find(|e| e.0.effect_kind() != K::TargetOnlyEffect)?
        .downcast_ref::<ironsmith_core::ConsultTopOfLibraryEffect>()?;
    if !matches!(consult.player, PlayerFilter::Target(_)) {
        return None;
    }
    let opp = multiplayer::preferred(g, p, false, memory)?;
    let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
        g,
        program,
        p,
        Some(id),
        None,
    );
    if !reqs
        .first()
        .is_some_and(|r| r.legal_targets.contains(&Target::Player(opp)))
    {
        return Some(0);
    }
    plan.announcement.targets = Some(vec![Target::Player(opp)]);
    Some(if g.players[opp.index()].library.is_empty() {
        0
    } else {
        450
    })
}

#[derive(Default)]
struct Selection {
    choices: u8,
    any: bool,
    x_count: bool,
    hand: bool,
    field: bool,
    exile: bool,
    grave: bool,
}

impl Selection {
    fn visit(&mut self, e: &ironsmith::Effect, depth: u8) {
        if depth >= 32 {
            return;
        }
        let e = cards::instruction(e);
        if let Some(c) = e.downcast_ref::<ironsmith::effects::ChooseObjectsEffect>() {
            self.choices = self.choices.saturating_add(1);
            self.any |= c.count.max.is_none() && c.count_value.is_none();
            self.x_count |= c.count.dynamic_x
                || c.count_value
                    .as_ref()
                    .is_some_and(|v| matches!(v.unhinted(), Value::X));
        } else if let Some(m) = e.downcast_ref::<ironsmith::effects::MoveToZoneEffect>() {
            self.hand |= m.zone == Zone::Hand;
            self.field |= m.zone == Zone::Battlefield;
            self.grave |= m.zone == Zone::Graveyard;
        } else if e
            .downcast_ref::<ironsmith::effects::ExileEffect>()
            .is_some()
        {
            self.exile = true;
        }
        e.visit_child_effects(&mut |c| self.visit(c, depth + 1));
    }
}

// DigAi.checkApiLogic for the selections library::Dig leaves alone: an X
// count, a destination other than the hand, or any number of cards kept
// privately in the hand (Lead the Stampede, whose script names no
// destination).
#[allow(clippy::too_many_arguments)]
fn dig(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    instant: bool,
    activation: Option<&ActivatedAbility>,
    plan: &mut Plan,
    memory: &mut Memory,
) -> Option<i32> {
    let mut effects = program.segments.iter().flat_map(|s| &s.default_effects);
    let look = cards::instruction(effects.next()?)
        .downcast_ref::<ironsmith_core::LookAtTopCardsEffect>()?;
    if look.player != PlayerFilter::You || look.viewer != PlayerFilter::You {
        return None;
    }
    let mut sel = Selection::default();
    for e in effects {
        sel.visit(e, 0);
    }
    let x_depth = matches!(look.count.unhinted(), Value::X);
    let implicit = sel.any && sel.hand && !look.reveal && !sel.field && !sel.exile;
    if sel.choices != 1 || !(x_depth || sel.x_count || sel.field || sel.exile || implicit) {
        return None;
    }
    let _ = multiplayer::preferred(g, p, false, memory);
    let library = g.players[p.index()].library.len();
    if library == 0 {
        return Some(0);
    }
    // DestinationZone2 Graveyard: an unpaid X digs no cards yet.
    let depth = look.count.constant_integer().unwrap_or(0).max(0) as usize;
    if sel.grave && library <= depth + 2 {
        return Some(0);
    }
    let own = g.turn.active_player == p;
    let main1 = own && g.turn.phase == Phase::FirstMain;
    // ComputerUtil.castSpellInMain1 for a prowess attacker.
    let cast_early = main1
        && g.battlefield.iter().any(|&c| {
            g.current_controller(c) == Some(p)
                && !g.is_tapped(c)
                && g.can_attack(c)
                && g.object(c).is_some_and(|o| {
                    o.is_creature()
                        && o.has_static_ability_id(Key::Prowess)
                        && (!g.is_summoning_sick(c) || o.has_static_ability_id(Key::Haste))
                })
        });
    if implicit
        && matches!(
            g.turn.phase,
            Phase::Beginning | Phase::FirstMain | Phase::Combat
        )
        && !cast_early
    {
        return Some(0);
    }
    if x_depth || sel.x_count {
        let x = payable_x(g, p, id, 99, Some(memory)).unwrap_or(0);
        if x <= 0 {
            return Some(0);
        }
        plan.pay_x = Some(x);
    }
    let walker = activation.is_some_and(|a| a.is_loyalty_ability);
    let end = before_our_turn(g, p);
    if activation.is_some_and(reusable) && (walker && own && g.turn.phase == Phase::NextMain || end)
    {
        return Some(450);
    }
    let source = g.object(id)?;
    let sorcery = match activation {
        Some(a) => walker || a.timing == ironsmith::ability::ActivationTiming::SorcerySpeed,
        None => {
            !instant
                && !source.card_types.contains(&CardType::Instant)
                && !source.has_static_ability_id(Key::Flash)
        }
    };
    let next = g
        .turn_store
        .extra_turns
        .last()
        .copied()
        .or_else(|| g.next_player_in_game_after(g.turn.active_player));
    let before_draw = g.turn.phase == Phase::Beginning && g.turn.step != Some(Step::Draw);
    if (next != Some(p) || g.turn.phase != Phase::Ending)
        && !sorcery
        && (g.players[p.index()].hand.len() > 1 || before_draw)
    {
        return Some(0);
    }
    Some(450)
}
