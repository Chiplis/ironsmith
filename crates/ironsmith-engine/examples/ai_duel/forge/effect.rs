// SPDX-License-Identifier: GPL-3.0-or-later
//! EffectAi.checkApiLogic. Forge selects the logic with an AILogic$ hint on
//! the card script; the port recognizes each logic from the compiled effect
//! that the script's Effect describes. See NOTICE.md.
use super::*;
use ironsmith::{
    ChooseSpec, Effect, PlayerFilter, Until, ability::ActivatedAbility, continuous::EffectTarget,
    effects::continuous::ApplyContinuousEffect, game_state::StackEntry,
    resolution::ResolutionProgram,
};
use ironsmith_core::{
    CantEffect, Restriction, RestrictionDurationSurface, effect_capabilities::EffectKind as K,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Logic {
    // "Your opponents can't cast spells this turn" (Silence, Orim's Chant).
    BeginningOfOppTurn,
    // Creatures and lands of an opponent don't untap (Exhaustion).
    KeepOppCreatsLandsTapped,
    // Additional loyalty activations this turn (The Chain Veil).
    ChainVeil,
    // Restrictions for the turn ahead of a damage instruction (Skullcrack).
    Burn,
    // Creatures entering without being cast are exiled (Hallowed Moonlight).
    NonCastCreature,
    // A spell's next damage to you is dealt to its controller (Aegis of Honor).
    RedirectSpellDamageFromPlayer,
    // Opponents can't gain life this turn (Roiling Vortex).
    NoGain,
    // Creatures can't block unless their controller pays (War Cadence).
    RestrictBlocking,
    // Creatures can't attack this turn and next turn (Peace Talks).
    PeaceTalks,
    // An emblem whose only ability gives the creatures you control +1/+1
    // (Gideon, Ally of Zendikar).
    NeedCreatures(usize),
    // Any other anthem emblem (Sorin, Lord of Innistrad, Elspeth, Sun's
    // Champion, Vivien Reid): their scripts all use AILogic$ Always.
    Always,
    // Effect scripts without an AILogic$, which checkApiLogic refuses:
    // other "doesn't untap" restrictions (Misstep, Mana Vapors) and
    // opponents' narrower spell bans (Ranger-Captain of Eos, Mandate of
    // Peace, Permission Denied).
    NoLogic,
}

// The top-level instructions in order, looking through sequences, tags
// and target declarations.
fn instructions(program: &ResolutionProgram) -> Vec<&Effect> {
    fn walk<'a>(e: &'a Effect, out: &mut Vec<&'a Effect>, depth: u8) {
        if depth >= 16 {
            return;
        }
        let e = cards::instruction(e);
        match e.0.effect_kind() {
            K::TargetOnlyEffect => {}
            K::SequenceEffect => {
                if let Some(seq) = e.downcast_ref::<ironsmith::effects::SequenceEffect>() {
                    for child in &seq.effects {
                        walk(child, out, depth + 1);
                    }
                }
            }
            _ => out.push(e),
        }
    }
    let mut out = vec![];
    for segment in &program.segments {
        for e in &segment.default_effects {
            walk(e, &mut out, 0);
        }
    }
    out
}

fn cant(e: &Effect) -> Option<&CantEffect> {
    e.downcast_ref::<CantEffect>()
}

fn opponent_filter(f: &PlayerFilter) -> bool {
    matches!(f, PlayerFilter::Opponent | PlayerFilter::Target(_))
}

fn damage(e: &Effect) -> bool {
    matches!(
        e.0.effect_kind(),
        K::DealDamageEffect
            | K::DealDamageEachEffect
            | K::DealDistributedDamageEffect
            | K::DealDamageToRecipientsEffect
    )
}

pub(super) fn inspect(program: &ResolutionProgram) -> Option<Logic> {
    let list = instructions(program);
    let first = *list.first()?;
    if let Some(c) = cant(first) {
        let today = c.duration == Until::EndOfTurn;
        return match &c.restriction {
            // Silence and Orim's Chant stop every spell. A narrower spell
            // filter (Ranger-Captain of Eos) has no AILogic in Forge.
            Restriction::CastSpellsMatching(who, _)
            | Restriction::ActivateNonManaAbilities(who)
                if opponent_filter(who)
                    && matches!(&c.restriction, Restriction::CastSpellsMatching(_, f)
                        if *f == ironsmith::ObjectFilter::default())
                        | matches!(c.restriction, Restriction::ActivateNonManaAbilities(_))
                    && today
                    && c.duration_surface == RestrictionDurationSurface::Default
                    && list.len() == 1 =>
            {
                Some(Logic::BeginningOfOppTurn)
            }
            // Creatures and lands both (Exhaustion). Misstep and Mana
            // Vapors hold only one of them and have no AILogic.
            Restriction::Untap(filter)
                if filter.card_types.contains(&CardType::Creature)
                    && filter.card_types.contains(&CardType::Land) =>
            {
                Some(Logic::KeepOppCreatsLandsTapped)
            }
            Restriction::Untap(_) => Some(Logic::NoLogic),
            Restriction::CastSpellsMatching(who, f)
                if opponent_filter(who) && *f != ironsmith::ObjectFilter::default() =>
            {
                Some(Logic::NoLogic)
            }
            Restriction::Attack(_)
                if c.duration_surface == RestrictionDurationSurface::ThisTurnAndNextTurn =>
            {
                Some(Logic::PeaceTalks)
            }
            Restriction::GainLife(who) if *who == PlayerFilter::Opponent && list.len() == 1 => {
                Some(Logic::NoGain)
            }
            _ if list.iter().skip(1).any(|e| damage(e))
                && list.iter().take_while(|e| cant(e).is_some()).count() + 1 == list.len() =>
            {
                Some(Logic::Burn)
            }
            _ => None,
        };
    }
    match first.0.effect_kind() {
        K::GrantLoyaltyActivationAllowanceEffect => Some(Logic::ChainVeil),
        K::RegisterFutureZoneReplacementEffect => {
            let r = first.downcast_ref::<ironsmith_core::RegisterFutureZoneReplacementEffect>()?;
            (r.to_zone == Some(Zone::Battlefield)
                && r.replacement_zone == Zone::Exile
                && r.filter.card_types.contains(&CardType::Creature)
                && r.filter.not_cast)
                .then_some(Logic::NonCastCreature)
        }
        K::RedirectNextTimeDamageToSourceEffect => {
            let r =
                first.downcast_ref::<ironsmith::effects::RedirectNextTimeDamageToSourceEffect>()?;
            (r.destination
                == ironsmith::effects::RedirectNextTimeDamageDestination::SourceController)
                .then_some(Logic::RedirectSpellDamageFromPlayer)
        }
        K::ApplyContinuousEffect => {
            let a = first.downcast_ref::<ApplyContinuousEffect>()?;
            (matches!(a.target, EffectTarget::Filter(_))
                && a.target_spec.is_none()
                && a.until == Until::EndOfTurn
                && matches!(&a.modification, Some(ironsmith::Modification::AddAbility(s)) if s.id() == Key::BlockCost))
                .then_some(Logic::RestrictBlocking)
        }
        K::CreateEmblemEffect => {
            let emblem = first.downcast_ref::<ironsmith::effects::CreateEmblemEffect>()?;
            let abilities = &emblem.emblem.abilities;
            fn anthem(a: &ironsmith::ability::Ability) -> Option<&ironsmith_core::Anthem> {
                match &a.kind {
                    AbilityKind::Static(s) => s.anthem_payload(),
                    _ => None,
                }
            }
            if !abilities.iter().any(|a| anthem(a).is_some()) {
                return None;
            }
            // NeedCreatures:3 is Gideon's script hint; it has no compiled
            // counterpart, so the threshold is fixed for his exact shape.
            let gideon = matches!(abilities.as_slice(), [a] if anthem(a).is_some_and(|x| {
                use ironsmith_core::AnthemValue::Fixed;
                x.power == Fixed(1) && x.toughness == Fixed(1) && x.condition.is_none()
            }));
            Some(if gideon {
                Logic::NeedCreatures(3)
            } else {
                Logic::Always
            })
        }
        _ => None,
    }
}

fn creatures(g: &GameState, who: PlayerId) -> impl Iterator<Item = ObjectId> + '_ {
    g.battlefield.iter().copied().filter(move |&id| {
        g.current_controller(id) == Some(who)
            && !g.is_phased_out(id)
            && g.calculated_card_types(id).contains(&CardType::Creature)
    })
}

fn attacking(g: &GameState, id: ObjectId) -> bool {
    g.combat
        .as_ref()
        .is_some_and(|c| c.attackers.iter().any(|a| a.creature == id))
}

// CombatUtil.canAttack. A declared attacker still counts as able.
fn can_attack(g: &GameState, id: ObjectId) -> bool {
    let Some(o) = g.object(id) else { return false };
    (attacking(g, id) || !g.is_tapped(id))
        && g.can_attack(id)
        && !o.has_static_ability_id(Key::Defender)
        && !o.has_static_ability_id(Key::CantAttack)
        && (!g.is_summoning_sick(id) || o.has_static_ability_id(Key::Haste))
}

// Player.getStrongestOpponent keeps the first of equal life totals.
fn strongest(g: &GameState, p: PlayerId) -> Option<PlayerId> {
    let mut best: Option<&ironsmith::Player> = None;
    for o in multiplayer::opponents(g, p) {
        if best.is_none_or(|b| o.life > b.life) {
            best = Some(o);
        }
    }
    best.map(|o| o.id)
}

fn entry_program<'a>(g: &'a GameState, s: &'a StackEntry) -> Option<&'a ResolutionProgram> {
    s.ability_effects
        .as_ref()
        .or_else(|| g.object(s.object_id)?.spell_effect.as_deref())
}

// Visit every instruction of a program, including nested ones.
fn any_effect(program: &ResolutionProgram, test: &mut dyn FnMut(&Effect) -> bool) -> bool {
    fn walk(e: &Effect, test: &mut dyn FnMut(&Effect) -> bool, found: &mut bool, depth: u8) {
        if *found || depth >= 32 {
            return;
        }
        let e = cards::instruction(e);
        if test(e) {
            *found = true;
            return;
        }
        e.visit_child_effects(&mut |child| walk(child, test, found, depth + 1));
    }
    let mut found = false;
    for segment in &program.segments {
        for e in &segment.default_effects {
            walk(e, test, &mut found, 0);
        }
    }
    found
}

// The ChangeZone check reads ChangeType$ Creature: an opposing spell that
// puts a creature onto the battlefield.
fn reanimates(e: &Effect) -> bool {
    let Some(mv) = e.downcast_ref::<ironsmith::effects::MoveToZoneEffect>() else {
        return false;
    };
    mv.zone == Zone::Battlefield
        && matches!(mv.target.base(), ChooseSpec::Object(f) | ChooseSpec::All(f)
            if f.card_types.contains(&CardType::Creature))
}

// Restrict a player-targeting Effect to an opponent, or to the AI itself.
fn target_player(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    opponent: bool,
    plan: &mut Plan,
) -> Option<bool> {
    let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
        g,
        program,
        p,
        Some(id),
        None,
    );
    let [req] = reqs.as_slice() else {
        return None;
    };
    if !req
        .legal_targets
        .iter()
        .any(|t| matches!(t, Target::Player(_)))
    {
        return None;
    }
    let choice = if opponent {
        multiplayer::opponents(g, p)
            .map(|o| Target::Player(o.id))
            .find(|t| req.legal_targets.contains(t))
    } else {
        Some(Target::Player(p)).filter(|t| req.legal_targets.contains(t))
    };
    let Some(choice) = choice else {
        return Some(false);
    };
    plan.announcement.targets = Some(vec![choice]);
    Some(true)
}

const WILLING: i32 = 500;

// chkDrawbackWithSubs for the instructions after the logic's own. Only a
// draw for you is read (DrawAi.targetAI, untargeted, as a drawback).
fn drawbacks(g: &GameState, p: PlayerId, rest: &[&Effect]) -> bool {
    let me = &g.players[p.index()];
    rest.iter().all(|e| {
        let Some(draw) = e.downcast_ref::<ironsmith::effects::DrawCardsEffect>() else {
            return true;
        };
        if draw.player != PlayerFilter::You {
            return true;
        }
        let Some(n) = draw.count.constant_integer() else {
            return true;
        };
        if n >= me.library.len() as i64 - 3 {
            return spell::threat::wins_from_empty_library(g, p) && g.can_win_game(p);
        }
        me.max_hand_size < 0 || me.hand.len() <= me.max_hand_size as usize
    })
}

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
    let logic = inspect(program)?;
    let score = logic_score(g, p, id, program, logic, instant, activation, plan, memory)?;
    // Burn hands its subability to the damage AI, which checks the rest.
    if score > 0 && logic != Logic::Burn && !drawbacks(g, p, &instructions(program)[1..]) {
        return Some(0);
    }
    Some(score)
}

fn logic_score(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    logic: Logic,
    instant: bool,
    activation: Option<&ActivatedAbility>,
    plan: &mut Plan,
    memory: &mut Memory,
) -> Option<i32> {
    let will = |b: bool| Some(if b { WILLING } else { 0 });
    // checkApiLogic draws randomReturn before reading the logic.
    let mut random = memory.fraction() <= 0.6667;
    let own = g.turn.active_player == p;
    match logic {
        Logic::BeginningOfOppTurn => {
            if own
                || !g.are_opponents(p, g.turn.active_player)
                || !matches!(g.turn.step, Some(Step::Untap | Step::Upkeep | Step::Draw))
            {
                return will(false);
            }
            random = true;
        }
        Logic::KeepOppCreatsLandsTapped => {
            for opp in multiplayer::opponents(g, p) {
                let (mut total, mut tapped) = (0, 0);
                for &x in &g.battlefield {
                    let types = g.calculated_card_types(x);
                    if g.current_controller(x) == Some(opp.id)
                        && (types.contains(&CardType::Land) || types.contains(&CardType::Creature))
                    {
                        total += 1;
                        tapped += usize::from(g.is_tapped(x));
                    }
                }
                if tapped < 3 && tapped != total {
                    return will(false);
                }
                random = true;
            }
        }
        Logic::RestrictBlocking => {
            if !own
                || !matches!(
                    g.turn.step,
                    Some(Step::BeginCombat | Step::DeclareAttackers)
                )
            {
                return will(false);
            }
            if let Some(act) = activation
                && let Some(cost) = act
                    .mana_cost
                    .costs()
                    .iter()
                    .filter_map(|c| c.mana_cost_ref())
                    .find(|c| c.has_x())
            {
                use ironsmith::{costs::PaymentReason, mana_payment::ManaPaymentRequest};
                // determineLeftoverMana / 2, leaving mana for main 2.
                let request =
                    ManaPaymentRequest::new(p, id, PaymentReason::ActivateAbility, cost.clone());
                let x = choices::maximum_x(g, request, 99, None) / 2;
                if x == 0 {
                    return will(false);
                }
                plan.pay_x = Some(x);
            }
            let Some(opp) = strongest(g, p) else {
                return will(false);
            };
            let blockers = creatures(g, opp).filter(|&b| !g.is_tapped(b)).count();
            if blockers == 0 {
                return will(false);
            }
            let life = g.players[opp.index()].life;
            let mut damage = 0;
            let mut current = 0;
            for c in creatures(g, p) {
                if can_attack(g, c) && blockers > 1 {
                    damage += g.calculated_power(c).unwrap_or(0);
                    if damage >= life {
                        return will(true);
                    }
                }
                current += usize::from(attacking(g, c));
            }
            return will(current > blockers);
        }
        Logic::ChainVeil => {
            let walkers = g.battlefield.iter().any(|&x| {
                g.current_controller(x) == Some(p)
                    && g.calculated_card_types(x).contains(&CardType::Planeswalker)
            });
            if !own || g.turn.phase != Phase::NextMain || !walkers {
                return will(false);
            }
            random = true;
        }
        Logic::Always => random = true,
        Logic::NoLogic => return will(false),
        Logic::NeedCreatures(n) => {
            let count = creatures(g, p).count();
            return will(count > 0 && count >= n);
        }
        Logic::NonCastCreature => {
            let top = g.stack.last();
            return will(top.is_some_and(|s| {
                g.are_opponents(p, s.controller)
                    && entry_program(g, s).is_some_and(|prog| any_effect(prog, &mut reanimates))
            }));
        }
        Logic::RedirectSpellDamageFromPlayer => {
            if g.stack.is_empty() {
                return will(false);
            }
            // Only spells, and only the leading DealDamage instruction.
            random = g.stack.iter().any(|s| {
                s.ability_id.is_none()
                    && s.targets.contains(&Target::Player(p))
                    && entry_program(g, s).is_some_and(|prog| {
                        instructions(prog)
                            .first()
                            .is_some_and(|e| e.0.effect_kind() == K::DealDamageEffect)
                    })
            });
        }
        Logic::NoGain => {
            if let Some(top) = g.stack.last()
                && g.are_opponents(p, top.controller)
                && g.can_gain_life(top.controller)
                && let Some(prog) = entry_program(g, top)
                && any_effect(prog, &mut |e| {
                    e.downcast_ref::<ironsmith::effects::GainLifeEffect>()
                        .is_some_and(|gain| {
                            matches!(
                                gain.player.base(),
                                ChooseSpec::Player(PlayerFilter::You)
                                    | ChooseSpec::SourceController
                            ) || top.targets.contains(&Target::Player(top.controller))
                        })
                })
            {
                return will(true);
            }
            return will(false);
        }
        Logic::PeaceTalks => {
            let next = g.next_player_in_game_after(p);
            if next.is_none_or(|n| creatures(g, n).next().is_none()) {
                return will(false);
            }
            return will(g.turn.phase == Phase::NextMain && random);
        }
        Logic::Burn => {
            // SpellApiToAi for the damage subability. The restrictions
            // ahead of it have no target, so the remaining segments keep
            // the target requirements of the whole spell.
            let mut sub = program.clone();
            sub.segments.retain(|segment| {
                !segment
                    .default_effects
                    .iter()
                    .all(|e| cant(cards::instruction(e)).is_some())
            });
            let (score, chosen) = spell::program_score(g, p, id, &sub, instant, activation, memory);
            *plan = chosen;
            return Some(score);
        }
    }
    if let Some(target) = target_player(
        g,
        p,
        id,
        program,
        matches!(
            logic,
            Logic::BeginningOfOppTurn | Logic::KeepOppCreatsLandsTapped
        ),
        plan,
    ) && !target
    {
        return will(false);
    }
    will(random)
}
