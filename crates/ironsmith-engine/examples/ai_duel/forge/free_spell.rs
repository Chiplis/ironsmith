// SPDX-License-Identifier: GPL-3.0-or-later
//! The FreeSpellAI and PlayBeforeLandDrop hints of
//! ComputerUtilAbility.saEvaluator and AiController.chooseSpellAbilityToPlay.
//! Forge authors both by hand. The port reads them from compiled effects:
//! a card that gives mana back (untaps lands as it resolves or enters, or
//! adds mana as it enters) is free, and a card whose casting or entry asks
//! for a land card from hand is played before the land drop.
use super::*;
use ironsmith::{
    ChooseSpec, Effect, ObjectFilter,
    effects::{
        AddManaEffect, AddManaOfAnyColorEffect, AddManaOfAnyOneColorEffect, DiscardEffect,
        UntapEffect,
    },
    resolution::ResolutionProgram,
};

fn walk(e: &Effect, test: &mut dyn FnMut(&Effect) -> bool, depth: u8) -> bool {
    if depth > 32 {
        return false;
    }
    let inner = cards::instruction(e);
    if test(inner) {
        return true;
    }
    let mut found = false;
    inner.visit_child_effects(&mut |child| found = found || walk(child, test, depth + 1));
    found
}

fn any(program: &ResolutionProgram, mut test: impl FnMut(&Effect) -> bool) -> bool {
    program.segments.iter().any(|s| {
        s.default_effects
            .iter()
            .chain(
                s.self_replacements
                    .iter()
                    .flat_map(|b| &b.replacement_effects),
            )
            .any(|e| walk(e, &mut test, 0))
    })
}

fn lands(f: &ObjectFilter) -> bool {
    f.card_types.contains(&CardType::Land)
}

fn untaps_lands(e: &Effect) -> bool {
    e.downcast_ref::<UntapEffect>().is_some_and(
        |u| matches!(u.target.base(), ChooseSpec::Object(f) | ChooseSpec::All(f) if lands(f)),
    )
}

// Untap lands, or add at least one mana.
fn refund(e: &Effect) -> bool {
    if untaps_lands(e) {
        return true;
    }
    if let Some(add) = e.downcast_ref::<AddManaEffect>() {
        return !add.mana.is_empty();
    }
    e.downcast_ref::<AddManaOfAnyColorEffect>().is_some()
        || e.downcast_ref::<AddManaOfAnyOneColorEffect>().is_some()
}

/// FreeSpellAI: the spell untaps lands, or the permanent untaps lands or
/// adds mana when it enters (Frantic Search, Peregrine Drake, Treachery,
/// Burning-Tree Emissary, Priest of Urabrask, Hidden Herbalists).
pub(super) fn free_spell(o: &Object) -> bool {
    o.spell_effect
        .as_deref()
        .is_some_and(|program| any(program, untaps_lands))
        || o.is_permanent()
            && o.abilities.iter().any(|a| {
                matches!(&a.kind, AbilityKind::Triggered(t)
                    if entrance::enters(t) && any(&t.effects, refund))
            })
}

/// saEvaluator sorts a FreeSpellAI host first, after the zero-cost spells.
/// The bonus keeps that order within the bands of ordering::rank.
pub(super) fn bonus(o: &Object) -> i32 {
    if free_spell(o) { 1 << 20 } else { 0 }
}

fn discards_land(e: &Effect) -> bool {
    e.downcast_ref::<DiscardEffect>().is_some_and(|d| {
        d.player == ironsmith::PlayerFilter::You && d.card_filter.as_ref().is_some_and(lands)
    })
}

// Mox Diamond's entry replacement or Thundering Wurm's entry trigger.
fn entry_discards_land(o: &Object) -> bool {
    o.abilities.iter().any(|a| match &a.kind {
        AbilityKind::Static(s) => matches!(
            s.compiled_model().map(|m| &m.payload),
            Some(ironsmith_core::StaticAbilityPayload::DiscardOrRedirectReplacement {
                filter, ..
            }) if lands(filter)
        ),
        AbilityKind::Triggered(t) => entrance::enters(t) && any(&t.effects, discards_land),
        _ => false,
    })
}

/// PlayBeforeLandDrop: a land card from hand pays an additional cost
/// (Scorched Earth), the entry replacement (Mox Diamond) or an entry
/// trigger's unless cost (Thundering Wurm).
pub(super) fn play_before_land(o: &Object) -> bool {
    o.additional_cost
        .costs()
        .iter()
        .filter_map(|c| c.effect_ref())
        .any(|e| walk(e, &mut discards_land, 0))
        || entry_discards_land(o)
}

fn targeted(spec: &ChooseSpec) -> bool {
    match spec {
        ChooseSpec::Target(_) | ChooseSpec::Tagged(_) => true,
        ChooseSpec::SurfaceHinted { spec, .. }
        | ChooseSpec::WithCount(spec, _)
        | ChooseSpec::WithCountValue(spec, _, _) => targeted(spec),
        _ => false,
    }
}

// The first instruction, past sequences, as Forge's top-level API.
fn head(program: &ResolutionProgram) -> Option<&Effect> {
    let mut e = cards::instruction(program.segments.first()?.default_effects.first()?);
    for _ in 0..32 {
        let Some(seq) = e.downcast_ref::<ironsmith::effects::SequenceEffect>() else {
            break;
        };
        e = cards::instruction(seq.effects.first()?);
    }
    Some(e)
}

/// Refusals of AiController.canPlaySa for the permanents read here.
/// checkETBEffects runs an entry trigger as optional: UntapAi without a
/// target (an untap of all permanents is UntapAllAi) untaps its Defined cards, the card itself by default, and
/// refuses because that card is not tapped. So an untap-lands entry
/// (Cloud of Faeries, Peregrine Drake, Treachery) stops the cast. The
/// NeedsToPlayVar of Mox Diamond and Thundering Wurm needs a land card in
/// hand to discard.
pub(super) fn refuses(g: &GameState, p: PlayerId, id: ObjectId, o: &Object) -> bool {
    let untap = o.abilities.iter().any(|a| {
        matches!(&a.kind, AbilityKind::Triggered(t)
        if entrance::enters(t)
            && t.intervening_if.is_none()
            && head(&t.effects)
                .and_then(|e| e.downcast_ref::<UntapEffect>())
                .is_some_and(|u| {
                    !targeted(&u.target) && !matches!(u.target.base(), ChooseSpec::All(_))
                }))
    });
    untap
        || entry_discards_land(o)
            && !g.players[p.index()]
                .hand
                .iter()
                .any(|&card| card != id && g.object(card).is_some_and(|c| c.is_land()))
}

pub(super) fn early(g: &GameState, a: &LegalAction) -> bool {
    matches!(*a, LegalAction::CastSpell { spell_id, from_zone: Zone::Hand, .. }
        if !g.is_face_down(spell_id) && g.object(spell_id).is_some_and(play_before_land))
}

/// AiController.chooseSpellAbilityToPlay offers the PlayBeforeLandDrop
/// cards in hand to chooseSpellAbilityToPlayFromList before choosing a
/// land or any other play. The same priority choice runs on that list.
pub(super) fn before_land(
    g: &GameState,
    c: &PriorityContext,
    memory: &mut Memory,
    failed: &[LegalAction],
    actions: &[&LegalAction],
) -> Option<LegalAction> {
    if memory.before_land || !actions.iter().any(|a| early(g, a)) {
        return None;
    }
    let others: Vec<_> = actions
        .iter()
        .filter(|a| !early(g, a) && !matches!(a, LegalAction::PassPriority))
        .map(|&a| a.clone())
        .collect();
    // With nothing else to play the usual choice is the same.
    if others.is_empty() {
        return None;
    }
    let skip: Vec<_> = failed.iter().cloned().chain(others).collect();
    memory.before_land = true;
    let chosen = priority(g, c, || 0, memory, &skip);
    memory.before_land = false;
    match chosen {
        Some(a) if early(g, &a) => Some(a),
        _ => {
            memory.payment_rolls = None;
            None
        }
    }
}
