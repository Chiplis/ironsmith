// SPDX-License-Identifier: GPL-3.0-or-later
//! ChooseGenericAi. The compiler represents the choice as a mode, an
//! enumerated selection, or a "may" followed by a result-dependent branch.
//! An as-enters choice whose options gate the permanent's abilities (the
//! SetChosenMode sieges) is read from the entering object.
use super::*;
use ironsmith::{
    ChooseSpec, Effect, PlayerFilter as P, Subtype, Value,
    effect::Condition,
    effects::{
        ChooseCardTypeEffect, ChooseModeEffect, ChooseNamedOptionEffect, ConditionalEffect,
        CreateTokenEffect, DealDamageEffect, DestroyEffect, DrawCardsEffect, ForPlayersEffect,
        IfEffect, LookAtHandEffect, MayEffect, MillEffect, MoveToZoneEffect, PhaseOutEffect,
        RegisterDamageCounterReplacementEffect, ReturnToHandEffect, RevealTopEffect,
        SequenceEffect, UnlessActionEffect,
    },
    resolution::ResolutionProgram,
};
use ironsmith_core::{
    effect::EffectPredicate, effect_capabilities::EffectKind as K, trigger_model::TriggerKind,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Policy {
    Provision,
    PhaseOut,
    Skip,
    DrawOrMill,
    Revealed,
    // SoulEcho: the opponent may make damage remove counters instead.
    Echo,
    // Random: an opponent guesses about a hidden hand (Liar's Pendulum),
    // or decides an unless choice that only benefits us (Decoy Gambit).
    Guess,
    Gambit,
    // BestOption: a chosen card type for a sweeper. The choices are
    // subabilities that Forge restricts to the battlefield, so a resolving
    // spell finds none willing and takes the first.
    Sweep,
}

fn only(effects: &[Effect]) -> Option<&Effect> {
    let [e] = effects else { return None };
    Some(cards::instruction(e))
}

pub(super) fn inspect(program: &ResolutionProgram) -> Option<Policy> {
    leading(program).or_else(|| nested(program))
}

fn visit(e: &Effect, depth: u8, f: &mut dyn FnMut(&Effect)) {
    if depth > 24 {
        return;
    }
    let e = cards::instruction(e);
    f(e);
    e.visit_child_effects(&mut |child| visit(child, depth + 1, f));
}

// BestOption: a chosen card type, then a sweeper of that type.
fn sweep(list: &[Effect]) -> bool {
    list.windows(2).any(|pair| {
        let menu = cards::instruction(&pair[0]).downcast_ref::<ChooseNamedOptionEffect>();
        let all = cards::instruction(&pair[1]).downcast_ref::<DestroyEffect>();
        menu.zip(all).is_some_and(|(menu, all)| {
            menu.chooser == P::You
                && menu.options.len() >= 2
                && menu.options.iter().all(|o| card_type(o).is_some())
                && matches!(all.spec.base(), ChooseSpec::All(_))
        })
    })
}

fn classify(e: &Effect) -> Option<Policy> {
    if let Some(may) = e.downcast_ref::<MayEffect>() {
        let echo = only(&may.effects)
            .and_then(|x| x.downcast_ref::<RegisterDamageCounterReplacementEffect>());
        return (matches!(may.decider.as_ref(), Some(P::Target(t)) if **t == P::Opponent)
            && echo.is_some_and(|r| {
                r.player == P::You && matches!(r.object.base(), ChooseSpec::Source)
            }))
        .then_some(Policy::Echo);
    }
    if let Some(menu) = e.downcast_ref::<ChooseModeEffect>() {
        if menu.modes.iter().any(|m| sweep(&m.effects)) {
            return Some(Policy::Sweep);
        }
        // Each guess reveals our hand and draws if the opponent was wrong.
        let opponent = matches!(menu.chooser.as_ref(), Some(P::Target(t)) if **t == P::Opponent);
        let guess = menu.modes.len() == 2
            && menu.modes.iter().all(|m| {
                let mut reveal = false;
                let mut draw = false;
                for x in &m.effects {
                    visit(x, 0, &mut |y| {
                        reveal |= y
                            .downcast_ref::<LookAtHandEffect>()
                            .is_some_and(|l| l.reveal);
                        draw |= y
                            .downcast_ref::<DrawCardsEffect>()
                            .is_some_and(|d| d.player == P::You);
                    });
                }
                reveal && draw
            });
        return (opponent && guess).then_some(Policy::Guess);
    }
    // The controller of a targeted creature returns it to hand unless that
    // player has us draw a card.
    let unless = e.downcast_ref::<UnlessActionEffect>()?;
    let bounce = only(&unless.effects)
        .and_then(|x| x.downcast_ref::<ReturnToHandEffect>())
        .is_some_and(|r| matches!(r.spec.base(), ChooseSpec::Tagged(_)));
    let draw = only(&unless.alternative)
        .and_then(|x| x.downcast_ref::<DrawCardsEffect>())
        .is_some_and(|d| d.player == P::You);
    (bounce && draw && matches!(unless.player, P::ControllerOf(_))).then_some(Policy::Gambit)
}

// The ChooseGenericAi logics that the compiler nests inside other
// instructions: a conditional upkeep branch, a mode, a player loop.
fn nested(program: &ResolutionProgram) -> Option<Policy> {
    let mut found = None;
    for segment in &program.segments {
        if sweep(&segment.default_effects) {
            return Some(Policy::Sweep);
        }
        for e in &segment.default_effects {
            visit(e, 0, &mut |x| {
                if found.is_none() {
                    found = classify(x);
                }
            });
        }
    }
    found
}

fn card_type(label: &str) -> Option<CardType> {
    [
        CardType::Artifact,
        CardType::Creature,
        CardType::Enchantment,
        CardType::Land,
        CardType::Planeswalker,
        CardType::Battle,
    ]
    .into_iter()
    .find(|t| format!("{t:?}").eq_ignore_ascii_case(label))
}

/// ChooseGenericAi for an as-enters choice whose options gate abilities of
/// the permanent (Choices$ with SetChosenMode$). The Fate Reforged sieges
/// name their preferred choice as AILogic$ Khans or Dragons. Dragons is
/// preferred by Citadel Siege and Palace Siege, the two whose Dragons
/// ability triggers at the beginning of a step or phase; the other sieges
/// prefer Khans. Other logics (Brotherhood, Mirran, Legion) don't match a
/// choice description, so Forge takes the first choice.
pub(super) fn enters(g: &GameState, c: &SelectOptionsContext) -> Option<usize> {
    if c.max != 1 || c.options.len() != 2 {
        return None;
    }
    let o = g.object(c.source?)?;
    let named = o.abilities.iter().find_map(|a| match &a.kind {
        AbilityKind::Static(rule) => rule
            .named_option_choice_as_enters()
            .filter(|n| !n.at_random && !n.each_player),
        _ => None,
    })?;
    if named.options.len() != 2
        || c.options
            .iter()
            .zip(&named.options)
            .any(|(a, b)| !a.description.eq_ignore_ascii_case(b))
    {
        return None;
    }
    let gated = |option: &str| {
        o.abilities
            .iter()
            .filter_map(|a| match &a.kind {
                AbilityKind::Triggered(t)
                    if matches!(&t.intervening_if,
                        Some(Condition::SourceChosenOption(x)) if x.eq_ignore_ascii_case(option)) =>
                {
                    Some(t)
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    // The siege shape: at least one triggered ability depends on the choice.
    if named.options.iter().all(|x| gated(x).is_empty()) {
        return None;
    }
    let pair = |a: &str, b: &str| {
        named.options[0].eq_ignore_ascii_case(a) && named.options[1].eq_ignore_ascii_case(b)
    };
    let index = if pair("khans", "dragons") {
        let dragons = gated(&named.options[1]).iter().any(|t| {
            matches!(
                t.trigger.compiled_model().map(|m| &m.kind),
                Some(
                    TriggerKind::BeginningOfUpkeep { .. }
                        | TriggerKind::BeginningOfDrawStep { .. }
                        | TriggerKind::BeginningOfCombat { .. }
                        | TriggerKind::BeginningOfEndStep { .. }
                        | TriggerKind::BeginningOfMainPhase { .. }
                        | TriggerKind::BeginningOfPrecombatMainPhase { .. }
                        | TriggerKind::BeginningOfPostcombatMainPhase { .. }
                )
            )
        });
        usize::from(dragons)
    } else {
        0
    };
    c.options.get(index).map(|o| o.index)
}

fn leading(program: &ResolutionProgram) -> Option<Policy> {
    use Policy::*;
    let mut instructions = program
        .segments
        .iter()
        .flat_map(|s| &s.default_effects)
        .map(cards::instruction);
    let first = instructions.next()?;
    match first.0.effect_kind() {
        K::ChooseModeEffect => {
            let menu = first.downcast_ref::<ChooseModeEffect>()?;
            if menu.chooser != Some(P::You)
                || menu.modes.len() != 2
                || instructions.next().is_some()
            {
                return None;
            }
            for (mode, subtype) in menu.modes.iter().zip([Subtype::Food, Subtype::Treasure]) {
                let token = only(&mode.effects)?.downcast_ref::<CreateTokenEffect>()?;
                if token.count.constant_integer() != Some(1)
                    || token.controller != P::You
                    || !cards::face(&token.token).has_subtype(subtype)
                {
                    return None;
                }
            }
            Some(Provision)
        }
        K::ChooseNamedOptionEffect => {
            let menu = first.downcast_ref::<ChooseNamedOptionEffect>()?;
            let draw = instructions.next()?.downcast_ref::<ConditionalEffect>()?;
            let main = only(&draw.if_false)?.downcast_ref::<ConditionalEffect>()?;
            (menu.chooser == P::IteratedPlayer
                && menu.options == ["draw step", "main phase", "combat phase"]
                && only(&draw.if_true)?.0.effect_kind() == K::SkipDrawStepEffect
                && only(&main.if_true)?.0.effect_kind() == K::SkipMainPhasesThisTurnEffect
                && only(&main.if_false)?.0.effect_kind() == K::SkipCombatPhasesThisTurnEffect)
                .then_some(Skip)
        }
        K::ChooseCardTypeEffect => {
            let menu = first.downcast_ref::<ChooseCardTypeEffect>()?;
            let phase = instructions.next()?.downcast_ref::<PhaseOutEffect>()?;
            let ChooseSpec::All(filter) = phase.spec.base() else {
                return None;
            };
            (menu.chooser == P::IteratedPlayer
                && filter.chosen_card_type
                && filter.nontoken
                && filter.excluded_subtypes.as_slice() == [Subtype::Aura])
            .then_some(PhaseOut)
        }
        K::TargetOnlyEffect => {
            let offer = instructions.next()?.downcast_ref::<MayEffect>()?;
            let draw = only(&offer.effects)?.downcast_ref::<DrawCardsEffect>()?;
            let no = instructions.next()?.downcast_ref::<IfEffect>()?;
            let sequence = only(&no.then)?.downcast_ref::<SequenceEffect>()?;
            let [mill, damage] = sequence.effects.as_slice() else {
                return None;
            };
            let mill = cards::instruction(mill).downcast_ref::<MillEffect>()?;
            let damage = cards::instruction(damage).downcast_ref::<DealDamageEffect>()?;
            (matches!(offer.decider.as_ref(),Some(P::Target(t)) if **t==P::Opponent)
                && draw.player == P::You
                && draw.count.constant_integer() == Some(3)
                && matches!(no.predicate, EffectPredicate::DidNotHappen)
                && mill.player == P::You
                && mill.count.constant_integer() == Some(3)
                && matches!(damage.amount.unhinted(), Value::TotalManaValue(_)))
            .then_some(DrawOrMill)
        }
        K::RevealTopEffect => {
            let reveal = first.downcast_ref::<RevealTopEffect>()?;
            let each = instructions.next()?.downcast_ref::<ForPlayersEffect>()?;
            let may = only(&each.effects)?.downcast_ref::<MayEffect>()?;
            let put = only(&may.effects)?.downcast_ref::<MoveToZoneEffect>()?;
            let yes = instructions.next()?.downcast_ref::<IfEffect>()?;
            let damage = only(&yes.then)?.downcast_ref::<DealDamageEffect>()?;
            let no = instructions.next()?.downcast_ref::<IfEffect>()?;
            let keep = only(&no.then)?.downcast_ref::<MoveToZoneEffect>()?;
            (reveal.player == P::You
                && each.filter == P::Opponent
                && each.stop_after_first_happened
                && may.decider == Some(P::IteratedPlayer)
                && put.zone == Zone::Graveyard
                && matches!(put.target.base(),ChooseSpec::Tagged(k) if Some(k)==reveal.tag.as_ref())
                && matches!(yes.predicate, EffectPredicate::Happened)
                && matches!(damage.amount.unhinted(), Value::ManaValueOf(_))
                && matches!(no.predicate, EffectPredicate::DidNotHappen)
                && keep.zone == Zone::Hand)
                .then_some(Revealed)
        }
        _ => None,
    }
}

impl Policy {
    pub(super) fn select(
        self,
        g: &GameState,
        c: &SelectOptionsContext,
        m: &mut Memory,
    ) -> Option<usize> {
        if c.max != 1 || c.options.iter().any(|o| !o.legal) {
            return None;
        }
        let p = c.player;
        let index = match self {
            Self::Provision if c.options.len() == 2 => {
                usize::from(!forecast::Forecast::new(g, p).in_danger(m))
            }
            Self::Skip if c.options.len() == 3 => {
                // With a pending draw skip Java returns no subability (its
                // lookup uses the internal name instead of the description).
                // The compiler requires a choice. Preserve the skipped phase.
                if g.pending_step_skips(p, Step::Draw) > 0 {
                    0
                } else if g.turn_store.skip_current_turn_combat_phases.contains(&p)
                    || g.turn_store.skip_next_combat_phases.contains(&p)
                    || g.turn_store.pending_combat_phase_skips.contains(&p)
                    || g.pending_step_skips(p, Step::BeginCombat) > 0
                {
                    2
                } else {
                    m.roll(3) as usize
                }
            }
            Self::PhaseOut if c.options.len() == 4 => {
                let mut candidates = [0; 2];
                for (slot, label) in candidates.iter_mut().zip(["Artifact", "Enchantment"]) {
                    *slot = c
                        .options
                        .iter()
                        .find(|o| o.description.eq_ignore_ascii_case(label))?
                        .index;
                }
                return Some(candidates[m.roll(2) as usize]);
            }
            // Aggregates.random over the choices.
            Self::Guess => m.roll(c.options.len() as u64) as usize,
            Self::Sweep => 0,
            _ => return None,
        };
        c.options.get(index).map(|o| o.index)
    }

    pub(super) fn accept(
        self,
        g: &GameState,
        p: PlayerId,
        source: ObjectId,
        m: &mut Memory,
    ) -> Option<bool> {
        let owner = g.current_controller(source)?;
        if !g.are_opponents(owner, p) {
            return None;
        }
        let life = g.players[p.index()].life;
        match self {
            Self::DrawOrMill => {
                let (mut amount, mut count) = (0i64, 0i64);
                for &id in g
                    .battlefield
                    .iter()
                    .chain(&g.players[owner.index()].graveyard)
                    .chain(&g.exile)
                {
                    let Some(card) = g.object(id) else { continue };
                    if g.is_face_down(id)
                        || (if card.zone == Zone::Battlefield {
                            g.current_controller(id) != Some(owner)
                        } else {
                            card.owner != owner
                        })
                    {
                        continue;
                    }
                    amount += i64::from(mana_value(card));
                    count += 1;
                }
                Some(if count < 5 {
                    life < 7
                } else {
                    i64::from(life) <= amount * 3 / count
                })
            }
            Self::Revealed => {
                let (src, id, revision) = m.revealed_top?;
                if src != source
                    || revision != g.library_top_revision(owner)
                    || g.players[owner.index()].library.last() != Some(&id)
                {
                    return None;
                }
                let damage = mana_value(g.object(id)?);
                Some(if damage == 0 {
                    true
                } else if life < damage + 3 {
                    false
                } else if life > damage + 15 {
                    true
                } else {
                    m.roll(2) == 0
                })
            }
            // RemoveCounters is the first choice: below 10 life it is taken,
            // otherwise either choice is taken at random.
            Self::Echo => Some(life_of(g, owner) < 10 || m.roll(2) == 0),
            // Diversion (no draw) is the first of the random choices.
            Self::Gambit => Some(m.roll(2) == 1),
            _ => None,
        }
    }
}

fn life_of(g: &GameState, p: PlayerId) -> i32 {
    g.players[p.index()].life
}
