// SPDX-License-Identifier: GPL-3.0-or-later
//! PlayAi, ComputerUtil.targetPlayableSpellCard (the ReplaySpell logic of
//! PumpAi, EffectAi and PlayAi), DiscoverAi.confirmAction, the Miracle
//! trigger of RevealAi and the InstantOrSorcery confirmation of
//! PeekAndRevealAi. The cards involved are recognized from compiled
//! effects: a granted flashback for a graveyard target, a cast of the
//! card exiled with the source, a face-down exile on entering (hideaway),
//! the miracle alternative cost and a reveal that a transform depends on.
use super::*;
use ironsmith::{
    ChooseSpec, Effect,
    ability::ActivatedAbility,
    costs::PaymentReason,
    effects::{
        CastTaggedEffect, ChooseObjectsEffect, ConditionalEffect, ExileEffect, GrantEffect,
        IfEffect, MayEffect, MoveToZoneEffect, RevealTaggedEffect, TransformEffect, WithIdEffect,
    },
    mana_payment::{ManaPaymentRequest, check_mana_payment},
    resolution::ResolutionProgram,
};
use ironsmith_core::grant_model::{DerivedAlternativeCast, Grantable};

const SOURCE_EXILED: &str = "__source_exiled__";

// Every instruction of a program, including the branches of optional,
// conditional and identified effects.
fn walk<'a>(effects: impl IntoIterator<Item = &'a Effect>, out: &mut Vec<&'a Effect>) {
    for e in effects {
        let e = cards::instruction(e);
        out.push(e);
        if let Some(may) = e.downcast_ref::<MayEffect>() {
            walk(&may.effects, out);
        } else if let Some(with) = e.downcast_ref::<WithIdEffect>() {
            walk(std::iter::once(&*with.effect), out);
        } else if let Some(branch) = e.downcast_ref::<IfEffect>() {
            walk(branch.then.iter().chain(&branch.else_), out);
        } else if let Some(branch) = e.downcast_ref::<ConditionalEffect>() {
            walk(branch.if_true.iter().chain(&branch.if_false), out);
        }
    }
}

fn instructions(program: &ResolutionProgram) -> Vec<&Effect> {
    let mut out = vec![];
    walk(
        program.segments.iter().flat_map(|s| &s.default_effects),
        &mut out,
    );
    out
}

/// The ReplaySpell logic: a grant of flashback or of permission to play
/// a target card in a graveyard (Snapcaster Mage).
pub(super) fn replay_grant(e: &Effect) -> bool {
    let Some(grant) = e.downcast_ref::<GrantEffect>() else {
        return false;
    };
    let playable = matches!(
        grant.grantable,
        Grantable::PlayFrom
            | Grantable::DerivedAlternativeCast(
                DerivedAlternativeCast::FlashbackFromCardManaCost { .. }
            )
    );
    playable
        && matches!(grant.target, ChooseSpec::Target(_))
        && matches!(grant.target.base(), ChooseSpec::Object(f) if f.zone == Some(Zone::Graveyard))
}

fn instant(o: &Object) -> bool {
    o.card_types.contains(&CardType::Instant)
}

fn payable(g: &GameState, p: PlayerId, id: ObjectId, cost: &ironsmith::ManaCost) -> bool {
    if cost.mana_value() == 0 && !cost.has_x() {
        return true;
    }
    let request = ManaPaymentRequest::new(p, id, PaymentReason::CastSpell, cost.clone())
        .with_spend_policy(g.mana_spend_policy_for_cast(p, Some(id)));
    check_mana_payment(g, &request).is_ok()
}

// ChangeZoneAllAi.doTriggerNoCost for a nontargeted move of every
// matching permanent: compare our creatures (or permanents) with theirs.
fn mass_move(g: &GameState, p: PlayerId, id: ObjectId, e: &Effect) -> Option<bool> {
    let mv = e.downcast_ref::<MoveToZoneEffect>()?;
    let ChooseSpec::All(filter) = mv.target.base() else {
        return None;
    };
    if filter.zone != Some(Zone::Battlefield) || mv.zone == Zone::Battlefield {
        return None;
    }
    use ironsmith::object::{AttachmentTarget, AuraAttachmentFilterRuntimeExt as _};
    let ctx = g.filter_context_for(p, Some(id));
    let filter = ironsmith_core::AuraAttachmentFilter::Object(filter.clone());
    let matching: Vec<_> = g
        .battlefield
        .iter()
        .copied()
        .filter(|&x| filter.matches_target(AttachmentTarget::Object(x), &ctx, g))
        .collect();
    let side = |ours: bool| {
        matching
            .iter()
            .copied()
            .filter(move |&x| {
                g.current_controller(x)
                    .is_some_and(|who| (who == p) == ours && (ours || g.are_opponents(p, who)))
            })
            .collect::<Vec<_>>()
    };
    let (mine, theirs) = (side(true), side(false));
    let creatures = mine
        .iter()
        .chain(&theirs)
        .all(|&x| g.calculated_card_types(x).contains(&CardType::Creature));
    let score = |list: &[ObjectId]| -> i32 {
        list.iter()
            .map(|&x| {
                if creatures {
                    body(g, x).value
                } else {
                    permanent(g, x)
                }
            })
            .sum()
    };
    Some(score(&mine) < score(&theirs))
}

/// doTriggerNoCost of a nonpermanent spell that the AI is not forced to
/// cast: every target needs a preferred legal choice.
fn trigger(g: &GameState, p: PlayerId, id: ObjectId, program: &ResolutionProgram) -> bool {
    for e in instructions(program) {
        if let Some(answer) = mass_move(g, p, id, e) {
            return answer;
        }
    }
    let plan = Plan::from_program(program);
    let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
        g,
        program,
        p,
        Some(id),
        None,
    );
    reqs.iter().enumerate().all(|(i, req)| {
        req.min_targets == 0
            || req
                .legal_targets
                .iter()
                .any(|&t| plan.target(g, p, t, i) > 0)
    })
}

/// AiController.canPlayFromEffectAI(spell, false, free).
fn from_effect(g: &GameState, p: PlayerId, id: ObjectId, memory: &mut Memory) -> bool {
    let Some(o) = g.object(id) else {
        return false;
    };
    if o.is_permanent() {
        // PermanentCreatureAi skips its flash hold for a cast from a play
        // effect; PermanentAi still waits for the second main phase.
        let main_one = g.turn.active_player == p && g.turn.phase == Phase::FirstMain;
        if main_one || o.has_static_ability_id(Key::Flash) {
            return spell::cast(g, p, id, o, &ironsmith::CastingMethod::Normal, memory).0 > 0;
        }
        return !permanent::duplicate(g, p, o)
            && (!o.is_creature() || g.calculated_toughness(id).is_none_or(|t| t > 0));
    }
    o.spell_effect
        .as_deref()
        .is_none_or(|program| trigger(g, p, id, program))
}

/// ComputerUtil.targetPlayableSpellCard. canPlaySa covers the timing of
/// the spell and canPayCost its mana cost.
pub(super) fn replay(
    g: &GameState,
    p: PlayerId,
    options: &[ObjectId],
    free: bool,
    mandatory: bool,
    memory: &mut Memory,
) -> Option<ObjectId> {
    let mut targets = vec![];
    for &id in options {
        let Some(o) = g.object(id) else { continue };
        let cost = o.mana_cost.as_deref();
        if free && cost.is_some_and(|c| c.has_x()) {
            continue;
        }
        if o.spell_effect.is_none() && !o.is_permanent() {
            continue;
        }
        let sorcery_speed = !instant(o) && !o.has_static_ability_id(Key::Flash);
        if sorcery_speed
            && (g.turn.active_player != p
                || !g.stack.is_empty()
                || !matches!(g.turn.phase, Phase::FirstMain | Phase::NextMain))
        {
            continue;
        }
        let (score, plan) = spell::cast(g, p, id, o, &ironsmith::CastingMethod::Normal, memory);
        if score <= 0 || plan.primary == Role::Counter && !memory.counter(g, p, id) {
            continue;
        }
        if !free && let Some(cost) = cost {
            if !payable(g, p, id, cost) {
                continue;
            }
            // canPayCost walks the payment: isManaSourceReserved rolls once
            // for each mana paid (every profile reserves for main 2).
            for _ in 0..cost.mana_value() {
                let _reserve = memory.percent_roll();
            }
        }
        targets.push(id);
    }
    if targets.is_empty() {
        if !mandatory || options.is_empty() {
            return None;
        }
        targets = options.to_vec();
    }
    evaluate::best(g, &targets, memory)
}

/// DiscoverAi.confirmAction: never a land, otherwise WillPlay with valid
/// targets. A declined card goes to the hand.
pub(super) fn discover(g: &GameState, p: PlayerId, id: ObjectId, memory: &mut Memory) -> bool {
    g.object(id).is_some_and(|o| !o.is_land()) && from_effect(g, p, id, memory)
}

/// RevealAi.doTriggerNoCost with MiracleCost: cast the revealed card for
/// its miracle cost when canPlayFromEffectAI agrees. doTrigger checks the
/// cost first.
pub(super) fn miracle(g: &GameState, p: PlayerId, id: ObjectId, memory: &mut Memory) -> bool {
    let Some(o) = g.object(id) else {
        return false;
    };
    let Some(cost) = o.alternative_casts.iter().find_map(|a| a.miracle_cost()) else {
        return false;
    };
    payable(g, p, id, cost) && from_effect(g, p, id, memory)
}

// The cards PlayAi may play for an activation of the source: the cards
// exiled with it. A spell-only cast leaves out lands.
fn linked(g: &GameState, source: ObjectId, lands: bool) -> Vec<ObjectId> {
    g.get_exiled_with_source_links(source)
        .iter()
        .copied()
        .filter(|&x| x != source && g.object(x).is_some_and(|o| lands || !o.is_land()))
        .collect()
}

struct PlayLinked<'a> {
    condition: Option<&'a ConditionalEffect>,
    lands: bool,
    /// WithoutManaCost: the play skips the card's mana cost.
    free: bool,
    /// A mana cost the play adds to the card's own.
    extra: Option<&'a ironsmith::ManaCost>,
}

fn play_linked(program: &ResolutionProgram) -> Option<PlayLinked<'_>> {
    let mut condition = None;
    let mut linked_choice = false;
    for e in program.segments.iter().flat_map(|s| &s.default_effects) {
        if let Some(branch) = cards::instruction(e).downcast_ref::<ConditionalEffect>() {
            condition = Some(branch);
        }
    }
    for e in instructions(program) {
        if let Some(choose) = e.downcast_ref::<ChooseObjectsEffect>() {
            linked_choice |= choose
                .filter
                .tagged_constraints
                .iter()
                .any(|t| t.tag.as_str() == SOURCE_EXILED);
        }
        if let Some(cast) = e.downcast_ref::<CastTaggedEffect>()
            && (cast.tag.as_str() == SOURCE_EXILED || linked_choice)
        {
            return Some(PlayLinked {
                condition,
                lands: cast.allow_land,
                free: cast.without_paying_mana_cost,
                extra: cast.additional_mana_cost.as_ref(),
            });
        }
    }
    None
}

fn activation(g: &GameState, source: ObjectId) -> Option<&ActivatedAbility> {
    g.object(source)?
        .abilities
        .iter()
        .find_map(|a| match &a.kind {
            AbilityKind::Activated(act) if play_linked(&act.effects).is_some() => Some(act),
            _ => None,
        })
}

// Hideaway exiles a card face down as the permanent enters.
fn hideaway(g: &GameState, source: ObjectId) -> bool {
    g.object(source).is_some_and(|o| {
        o.abilities.iter().any(|a| match &a.kind {
            AbilityKind::Triggered(t) => instructions(&t.effects)
                .iter()
                .any(|e| e.downcast_ref::<ExileEffect>().is_some_and(|x| x.face_down)),
            _ => false,
        })
    })
}

/// PlayAi.checkApiLogic for an activation that plays a card exiled with
/// its source (Mosswort Bridge, Isochron Scepter).
pub(super) fn score(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    activation: Option<&ActivatedAbility>,
) -> Option<i32> {
    activation?;
    let play = play_linked(program)?;
    // Don't use this as a response.
    if !g.stack.is_empty() {
        return Some(0);
    }
    let cards = linked(g, id, play.lands);
    if cards.is_empty() {
        return Some(0);
    }
    if let Some(condition) = play.condition {
        let ctx = ironsmith::condition_eval::ExternalEvaluationContext {
            controller: p,
            source: id,
            filter_source: Some(id),
            ..Default::default()
        };
        if !ironsmith::condition_eval::evaluate_condition_external(g, &condition.condition, &ctx) {
            return Some(0);
        }
    }
    if hideaway(g, id) {
        // The AI is not very good at playing nonpermanent spells this way.
        let hidden = g.object(cards[0])?;
        if !hidden.is_permanent() || hidden.is_land() {
            return Some(0);
        }
    }
    Some(400)
}

/// PlayAi.chooseSingleCard for an optional play: lands pass. With
/// WithoutManaCost, X spells other than permanents are excluded. The rest
/// need canPlayFromEffectAI with valid targets and canPayCost. Then
/// getBestAI.
fn choose(
    g: &GameState,
    p: PlayerId,
    options: &[ObjectId],
    play: &PlayLinked<'_>,
    memory: &mut Memory,
) -> Option<ObjectId> {
    let chosen: Vec<_> = options
        .iter()
        .copied()
        .filter(|&id| {
            let Some(o) = g.object(id) else { return false };
            if o.is_land() {
                return true;
            }
            if play.free && !o.is_permanent() && o.mana_cost.as_deref().is_some_and(|c| c.has_x()) {
                return false;
            }
            if !from_effect(g, p, id, memory) {
                return false;
            }
            if play.free {
                return play.extra.is_none_or(|extra| payable(g, p, id, extra));
            }
            // canPayCost of the card's own mana cost plus any added cost.
            let mut cost = o.mana_cost.as_deref().cloned().unwrap_or_default();
            if let Some(extra) = play.extra {
                cost = cost.combined_with(extra);
            }
            if !payable(g, p, id, &cost) {
                return false;
            }
            for _ in 0..cost.mana_value() {
                let _reserve = memory.percent_roll();
            }
            true
        })
        .collect();
    evaluate::best(g, &chosen, memory)
}

// PeekAndRevealAi.confirmAction with InstantOrSorcery: reveal the top card
// only when the transform that follows the reveal would happen.
fn reveal(g: &GameState, p: PlayerId, source: ObjectId) -> Option<bool> {
    let o = g.object(source)?;
    let wanted = o.abilities.iter().find_map(|a| {
        let AbilityKind::Triggered(t) = &a.kind else {
            return None;
        };
        let list = instructions(&t.effects);
        let reveals = list.iter().any(|e| {
            e.downcast_ref::<MayEffect>().is_some_and(|may| {
                may.effects.iter().any(|x| {
                    cards::instruction(x)
                        .downcast_ref::<RevealTaggedEffect>()
                        .is_some()
                })
            })
        });
        list.iter().find_map(|e| {
            let branch = e.downcast_ref::<IfEffect>()?;
            let ironsmith_core::EffectPredicate::PriorEffectResult(result) = &branch.predicate
            else {
                return None;
            };
            let transform = branch.then.iter().any(|x| {
                cards::instruction(x)
                    .downcast_ref::<TransformEffect>()
                    .is_some_and(|t| matches!(t.target.base(), ChooseSpec::Source))
            });
            (reveals && transform && !result.negated && !result.filter.card_types.is_empty())
                .then(|| result.filter.card_types.clone())
        })
    })?;
    let top = g.players[p.index()]
        .library
        .last()
        .and_then(|&x| g.object(x))?;
    Some(wanted.iter().any(|t| top.card_types.contains(t)))
}

/// Confirmations for the prompts of these effects.
pub(super) fn confirm(g: &GameState, c: &BooleanContext, memory: &mut Memory) -> Option<bool> {
    let id = c.source?;
    let p = c.player;
    let card = g.object(id)?;
    if c.description.starts_with("Cast ") {
        if c.description.contains(" for its miracle cost") && card.zone == Zone::Hand {
            return Some(miracle(g, p, id, memory));
        }
        if c.description.ends_with(" without paying its mana cost?") && card.zone == Zone::Exile {
            return Some(discover(g, p, id, memory));
        }
    }
    if let Some(act) = activation(g, id) {
        // PlayAi.confirmAction accepts. An optional play without a
        // castable card chooses none. A source with nothing exiled with it
        // is not prompting for its play (Isochron Scepter's imprint).
        let play = play_linked(&act.effects)?;
        let cards = linked(g, id, play.lands);
        if !cards.is_empty() {
            return Some(choose(g, p, &cards, &play, memory).is_some());
        }
    }
    reveal(g, p, id)
}

/// The Miracle reveal as the card is drawn.
pub(super) fn reveal_miracle(
    g: &GameState,
    c: &SelectOptionsContext,
    memory: &mut Memory,
) -> Option<Vec<usize>> {
    if c.description != "Choose a Miracle reveal" {
        return None;
    }
    let id = c.source?;
    let index = if miracle(g, c.player, id, memory) {
        c.options.iter().find(|o| o.legal && o.index != 0)?.index
    } else {
        0
    };
    Some(vec![index])
}

/// The card chosen for an activation that plays a linked exiled card.
pub(super) fn objects(
    g: &GameState,
    c: &SelectObjectsContext,
    memory: &mut Memory,
) -> Option<Vec<ObjectId>> {
    let source = c.source?;
    let play = play_linked(&activation(g, source)?.effects)?;
    let options: Vec<_> = c
        .candidates
        .iter()
        .filter(|x| x.legal)
        .map(|x| x.id)
        .collect();
    // Only a choice among the cards exiled with the source belongs to the
    // play (Isochron Scepter's imprint offers hand cards instead).
    let cards = linked(g, source, true);
    if options.is_empty() || options.iter().any(|x| !cards.contains(x)) {
        return None;
    }
    match choose(g, c.player, &options, &play, memory) {
        Some(id) => Some(vec![id]),
        None if c.min == 0 => Some(vec![]),
        None => None,
    }
}

/// The ReplaySpell target of a trigger granting a graveyard card a way
/// to be cast.
pub(super) fn targets(
    g: &GameState,
    c: &TargetsContext,
    memory: &mut Memory,
) -> Option<Vec<Target>> {
    let [req] = c.requirements.as_slice() else {
        return None;
    };
    let options: Vec<_> = req
        .legal_targets
        .iter()
        .filter_map(|t| match t {
            Target::Object(id) => Some(*id),
            Target::Player(_) => None,
        })
        .collect();
    Some(
        replay(g, c.player, &options, false, req.min_targets > 0, memory)
            .map(Target::Object)
            .into_iter()
            .collect(),
    )
}
