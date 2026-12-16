// SPDX-License-Identifier: GPL-3.0-or-later
//! ChooseGenericAi. The compiler represents the choice as a mode, an
//! enumerated selection, or a "may" followed by a result-dependent branch.
use super::*;
use ironsmith::{
    ChooseSpec, Effect, PlayerFilter as P, Subtype, Value,
    effects::{
        ChooseCardTypeEffect, ChooseModeEffect, ChooseNamedOptionEffect, ConditionalEffect,
        CreateTokenEffect, DealDamageEffect, DrawCardsEffect, ForPlayersEffect, IfEffect,
        MayEffect, MillEffect, MoveToZoneEffect, PhaseOutEffect, RevealTopEffect, SequenceEffect,
    },
    resolution::ResolutionProgram,
};
use ironsmith_core::{effect::EffectPredicate, effect_capabilities::EffectKind as K};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Policy {
    Provision,
    PhaseOut,
    Skip,
    DrawOrMill,
    Revealed,
}

fn only(effects: &[Effect]) -> Option<&Effect> {
    let [e] = effects else { return None };
    Some(cards::instruction(e))
}

pub(super) fn inspect(program: &ResolutionProgram) -> Option<Policy> {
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
            _ => None,
        }
    }
}
