// SPDX-License-Identifier: GPL-3.0-or-later
//! AiController.chooseSingleReplacementEffect and aiShouldRun, through
//! PlayerControllerAi.confirmReplacementEffect. IronSmith offers competing
//! replacements, and the decline of each optional one, as one menu, so a
//! declined optional replacement is the "Do not apply" option of its source.
use super::*;
use ironsmith::effects::{DrawCardsEffect, LoseLifeEffect, WinTheGameEffect};
use ironsmith_core::{ReplacedEventSpec, StaticAbilityPayload};

const PROMPT: &str = "Choose which replacement effect to apply";
const DECLINE: &str = "Do not apply ";

// The GainLife AILogic$ values in the order chooseSingleReplacementEffect
// prefers them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Gain {
    NoLife,
    LoseLife,
    LichDraw,
    DoubleLife,
}

fn statics(g: &GameState, id: ObjectId) -> Vec<ironsmith::ability::Ability> {
    g.current_abilities(id).unwrap_or_default()
}

fn any_payload(
    g: &GameState,
    id: ObjectId,
    mut f: impl FnMut(&ironsmith::static_abilities::CompiledStaticAbility) -> bool,
) -> bool {
    statics(g, id).iter().any(|a| match &a.kind {
        AbilityKind::Static(s) => s.compiled_model().is_some_and(&mut f),
        _ => false,
    })
}

// The AILogic$ of a life gain replacement, from its compiled program: no
// replacement program prevents the gain (Sulfuric Vortex), a loss of that
// much life (Tainted Remedy, Rain of Gore), draws (Lich, Nefarious Lich),
// and a larger gain (Rhox Faithmender, Leyline of Hope).
fn gain(g: &GameState, id: ObjectId) -> Option<Gain> {
    let mut kind = None;
    any_payload(g, id, |m| {
        kind = match &m.payload {
            StaticAbilityPayload::EventReplacementWithEffects {
                event: ReplacedEventSpec::LifeGain { .. },
                replacement_effects,
                optional: false,
                ..
            } => match replacement_effects.as_slice() {
                [] => Some(Gain::NoLife),
                [e] if e.downcast_ref::<LoseLifeEffect>().is_some() => Some(Gain::LoseLife),
                [e] if e.downcast_ref::<DrawCardsEffect>().is_some() => Some(Gain::LichDraw),
                _ => None,
            },
            StaticAbilityPayload::DoubleLifeChangeReplacement { loss: false, .. } => {
                Some(Gain::DoubleLife)
            }
            StaticAbilityPayload::AddLifeGainReplacement {
                loss: false,
                additional,
                ..
            } if *additional > 0 => Some(Gain::DoubleLife),
            _ => None,
        };
        kind.is_some()
    });
    kind
}

// A draw replacement whose program wins the game (ApiType.WinsGame).
fn wins(g: &GameState, id: ObjectId) -> bool {
    let win = |effects: &[ironsmith::effect::Effect]| {
        effects
            .iter()
            .any(|e| e.downcast_ref::<WinTheGameEffect>().is_some())
    };
    any_payload(g, id, |m| match &m.payload {
        StaticAbilityPayload::ConditionalDrawReplacement {
            replacement_effects,
            ..
        }
        | StaticAbilityPayload::DrawReplacementWithEffects {
            replacement_effects,
            ..
        } => win(replacement_effects),
        _ => false,
    })
}

// aiShouldRun for the optional replacements it recognizes. Dredge applies
// with more than eight cards in the library or with a permanent that wins
// the game on a draw from an empty library (Laboratory Maniac). Obstinate
// Familiar's AICheckSVar (its library count EQ0) is recognized from an
// optional draw replacement without a program: the draw is skipped only
// from an empty library.
fn should_run(g: &GameState, p: PlayerId, id: ObjectId) -> Option<bool> {
    let library = g.players[p.index()].library.len();
    let mut answer = None;
    any_payload(g, id, |m| {
        answer = match &m.payload {
            StaticAbilityPayload::Dredge(_) => {
                Some(library > 8 || spell::threat::wins_from_empty_library(g, p))
            }
            StaticAbilityPayload::ConditionalDrawReplacement {
                replacement_effects,
                optional: true,
                ..
            } if replacement_effects.is_empty() => Some(library == 0),
            _ => None,
        };
        answer.is_some()
    });
    answer
}

// The index of the chosen option, or None when the menu is not a
// replacement choice or the choice depends on logic that is not ported.
pub(super) fn option(g: &GameState, c: &SelectOptionsContext) -> Option<usize> {
    if c.description != PROMPT || c.max != 1 {
        return None;
    }
    let declines = |o: &&SelectableOption| o.description.starts_with(DECLINE);
    let offered: Vec<_> = c
        .options
        .iter()
        .filter(|o| o.legal && !declines(o))
        .collect();
    // ReplacementType.GainLife: Iterator::min_by_key keeps the first of equals.
    if let Some((_, o)) = offered
        .iter()
        .filter_map(|o| Some((gain(g, o.object_id?)?, o)))
        .min_by_key(|(kind, _)| *kind)
    {
        return Some(o.index);
    }
    // ReplacementType.Draw prefers a game win; otherwise Java takes the
    // first effect of its list.
    let first = offered
        .iter()
        .find(|o| o.object_id.is_some_and(|id| wins(g, id)))
        .or(offered.first())?;
    let id = first.object_id?;
    let decline = c
        .options
        .iter()
        .filter(|o| o.legal)
        .find(|o| declines(o) && o.object_id == Some(id));
    let Some(decline) = decline else {
        // A mandatory first effect is applied when the menu is recognized as
        // ReplacementType.Draw; other menus keep their own handlers.
        let draw = |o: &&&SelectableOption| {
            o.object_id
                .is_some_and(|id| wins(g, id) || should_run(g, c.player, id).is_some())
        };
        return offered.iter().any(|o| draw(&o)).then_some(first.index);
    };
    Some(if should_run(g, c.player, id)? {
        first.index
    } else {
        decline.index
    })
}
