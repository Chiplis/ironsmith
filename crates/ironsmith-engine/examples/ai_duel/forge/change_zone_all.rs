// SPDX-License-Identifier: GPL-3.0-or-later
//! ChangeZoneAllAi for mass changes that do not start on the battlefield.
//! Mass bounce and exile from the battlefield stay with the wipe policy in
//! spell.rs, Timetwister and LivingDeath with special.rs. The AILogic
//! values are read from the compiled instructions:
//! ExileGraveyards is an untargeted exile of every card in every
//! graveyard. DiscardAllAndRetExiled returns all cards exiled with the
//! source to their owners' hands; noDiscard is an activation without a
//! discard cost, and every such card in Forge uses minAdv2.
//! ManifestCreatsFromGraveyard exiles a targeted player's creature cards
//! and manifests them. RetDiscardedThisTurn returns the cards we cycled
//! or discarded this turn. See NOTICE.md.
use super::*;
use ironsmith::effects::MayEffect;
use ironsmith::{
    ObjectFilter, PlayerFilter,
    ability::ActivatedAbility,
    effects::{
        BattlefieldController, ExecuteWithSourceEffect, ExileEffect, ForPlayersEffect,
        ManifestObjectsEffect, MoveToZoneEffect, ReturnAllToBattlefieldEffect, ReturnToHandEffect,
        SequenceEffect, ShuffleGraveyardIntoLibraryEffect, ShuffleObjectsIntoLibraryEffect,
        TaggedEffect, WithIdEffect,
    },
};

const PLAY: i32 = 600;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Dest {
    Exile,
    Hand,
    Library,
    Battlefield { control: bool },
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Logic {
    Generic,
    ExileGraveyards,
    RetExiled,
    Manifest,
    RetDiscarded,
    // ChangeType$ Card.YouOwn from our graveyard to our library.
    OwnGraveyard,
}

struct Shape {
    origin: Zone,
    to: Dest,
    filter: Option<ObjectFilter>,
    targeted: bool,
    logic: Logic,
}

// The instructions of a program in order, through the compiler's
// grouping nodes. Target declarations are omitted.
fn instructions(program: &ResolutionProgram) -> Vec<&Effect> {
    flatten(program.segments.iter().flat_map(|s| &s.default_effects))
}

fn flatten<'a>(effects: impl IntoIterator<Item = &'a Effect>) -> Vec<&'a Effect> {
    fn walk<'a>(e: &'a Effect, out: &mut Vec<&'a Effect>, depth: u8) {
        if depth > 16 {
            return;
        }
        let e = cards::instruction(e);
        if let Some(t) = e.downcast_ref::<TaggedEffect>() {
            return walk(&t.effect, out, depth + 1);
        }
        if let Some(w) = e.downcast_ref::<WithIdEffect>() {
            return walk(&w.effect, out, depth + 1);
        }
        if let Some(x) = e.downcast_ref::<ExecuteWithSourceEffect>() {
            return walk(&x.effect, out, depth + 1);
        }
        if let Some(s) = e.downcast_ref::<SequenceEffect>() {
            for child in &s.effects {
                walk(child, out, depth + 1);
            }
            return;
        }
        // "Each player ..." over a single instruction.
        if let Some(f) = e.downcast_ref::<ForPlayersEffect>()
            && let [child] = f.effects.as_slice()
            && matches!(f.filter, PlayerFilter::Any)
        {
            return walk(child, out, depth + 1);
        }
        if e.0.effect_kind() == ironsmith_core::effect_capabilities::EffectKind::TargetOnlyEffect {
            return;
        }
        out.push(e);
    }
    let mut out = vec![];
    for e in effects {
        walk(e, &mut out, 0);
    }
    out
}

fn all(spec: &ChooseSpec) -> Option<&ObjectFilter> {
    match spec.base() {
        ChooseSpec::All(f) => Some(f),
        _ => None,
    }
}

fn targeted(f: &ObjectFilter) -> bool {
    matches!(f.owner, Some(PlayerFilter::Target(_)))
        || matches!(f.controller, Some(PlayerFilter::Target(_)))
}

fn exiled_with_source(f: &ObjectFilter) -> bool {
    f.zone == Some(Zone::Exile)
        && f.tagged_constraints
            .iter()
            .any(|t| t.tag.as_str() == "__source_exiled__")
}

fn shape(list: &[&Effect]) -> Option<Shape> {
    let first = *list.first()?;
    let shape = |origin, to, filter: &ObjectFilter, logic| Shape {
        origin,
        to,
        targeted: targeted(filter),
        filter: Some(filter.clone()),
        logic,
    };
    if let Some(x) = first.downcast_ref::<ExileEffect>() {
        let f = all(&x.spec)?;
        if f.zone != Some(Zone::Graveyard) {
            return None;
        }
        let manifest = list.get(1).is_some_and(|next| {
            next.downcast_ref::<ManifestObjectsEffect>()
                .is_some_and(|m| m.controller == PlayerFilter::You)
        });
        let logic = if manifest && targeted(f) {
            Logic::Manifest
        } else if !targeted(f)
            && f.owner.is_none()
            && f.controller.is_none()
            && f.card_types.is_empty()
        {
            Logic::ExileGraveyards
        } else {
            Logic::Generic
        };
        return Some(shape(Zone::Graveyard, Dest::Exile, f, logic));
    }
    if let Some(x) = first.downcast_ref::<ReturnToHandEffect>() {
        let f = all(&x.spec)?;
        return match f.zone {
            Some(Zone::Exile) if exiled_with_source(f) => {
                Some(shape(Zone::Exile, Dest::Hand, f, Logic::RetExiled))
            }
            Some(Zone::Graveyard) => {
                let logic = if f.discarded_or_cycled_this_turn_by.is_some() {
                    Logic::RetDiscarded
                } else {
                    Logic::Generic
                };
                Some(shape(Zone::Graveyard, Dest::Hand, f, logic))
            }
            _ => None,
        };
    }
    if let Some(x) = first.downcast_ref::<MoveToZoneEffect>() {
        let f = all(&x.target)?;
        if x.zone == Zone::Hand && exiled_with_source(f) {
            return Some(shape(Zone::Exile, Dest::Hand, f, Logic::RetExiled));
        }
        return None;
    }
    if let Some(x) = first.downcast_ref::<ReturnAllToBattlefieldEffect>() {
        if x.filter.zone != Some(Zone::Graveyard) {
            return None;
        }
        let control = x.battlefield_controller == BattlefieldController::You;
        return Some(shape(
            Zone::Graveyard,
            Dest::Battlefield { control },
            &x.filter,
            Logic::Generic,
        ));
    }
    if let Some(x) = first.downcast_ref::<ShuffleGraveyardIntoLibraryEffect>() {
        let (targeted, logic) = match x.player {
            PlayerFilter::You => (false, Logic::OwnGraveyard),
            PlayerFilter::Target(_) => (true, Logic::Generic),
            _ => (false, Logic::Generic),
        };
        return Some(Shape {
            origin: Zone::Graveyard,
            to: Dest::Library,
            filter: None,
            targeted,
            logic,
        });
    }
    if let Some(x) = first.downcast_ref::<ShuffleObjectsIntoLibraryEffect>() {
        let f = all(&x.target)?;
        if f.zone != Some(Zone::Hand) {
            return None;
        }
        let mut s = shape(Zone::Hand, Dest::Library, f, Logic::Generic);
        s.targeted |= matches!(x.player, PlayerFilter::Target(_));
        return Some(s);
    }
    None
}

// AbilityUtils.filterListByType on one player's cards in a zone, from
// the perspective of `me`. An owner or controller relation to `me`
// (YouOwn, YouCtrl) selects the player; the rest of the compiled filter
// (types, colors, subtypes, mana value, ...) selects the cards.
fn cards_in(
    g: &GameState,
    me: PlayerId,
    source: ObjectId,
    who: PlayerId,
    zone: Zone,
    filter: Option<&ObjectFilter>,
) -> Vec<ObjectId> {
    use ironsmith::object::{AttachmentTarget, AuraAttachmentFilterRuntimeExt as _};
    let related = |relation: &Option<PlayerFilter>| match relation {
        Some(PlayerFilter::You) => who == me,
        Some(PlayerFilter::Opponent) => g.are_opponents(me, who),
        _ => true,
    };
    if filter.is_some_and(|f| !related(&f.owner) || !related(&f.controller)) {
        return vec![];
    }
    let player = &g.players[who.index()];
    let list = match zone {
        Zone::Graveyard => &player.graveyard,
        Zone::Hand => &player.hand,
        _ => return vec![],
    };
    let filter = filter.map(|f| {
        let mut f = f.clone();
        f.owner = None;
        f.controller = None;
        f.zone = Some(zone);
        ironsmith_core::AuraAttachmentFilter::Object(f)
    });
    let ctx = g.filter_context_for(me, Some(source));
    list.iter()
        .copied()
        .filter(|&id| {
            g.object(id).is_some()
                && filter
                    .as_ref()
                    .is_none_or(|f| f.matches_target(AttachmentTarget::Object(id), &ctx, g))
        })
        .collect()
}

fn creatures_only(g: &GameState, ids: &[ObjectId]) -> bool {
    ids.iter()
        .all(|&id| g.object(id).is_some_and(|o| o.is_creature()))
}

// ComputerUtilCard.evaluateCreatureList.
fn creature_list(g: &GameState, ids: &[ObjectId]) -> i64 {
    ids.iter().map(|&id| i64::from(body(g, id).value)).sum()
}

// ComputerUtilCard.evaluatePermanentList: mana value plus one per card.
fn permanent_list(g: &GameState, ids: &[ObjectId]) -> i64 {
    ids.iter()
        .filter_map(|&id| g.object(id))
        .map(|o| i64::from(mana_value(o)) + 1)
        .sum()
}

// The player comparison of AiPlayerPredicates.compareByZoneValue.
fn zone_value(g: &GameState, a: &[ObjectId], b: &[ObjectId]) -> (i64, i64) {
    if creatures_only(g, a) && creatures_only(g, b) {
        (creature_list(g, a), creature_list(g, b))
    } else {
        (permanent_list(g, a), permanent_list(g, b))
    }
}

// Player.hasDelirium and Player.hasThreshold.
fn delirium_or_threshold(g: &GameState, who: PlayerId) -> bool {
    let grave = &g.players[who.index()].graveyard;
    let mut types: Vec<CardType> = vec![];
    for o in grave.iter().filter_map(|&id| g.object(id)) {
        for t in &o.card_types {
            if !types.contains(t) {
                types.push(*t);
            }
        }
    }
    types.len() >= 4 || grave.len() >= 7
}

// ComputerUtil.isPlayingReanimator reads the IsReanimatorCard hint of the
// cards in hand. IronSmith recognizes the compiled reanimation spells.
fn reanimator(g: &GameState, p: PlayerId) -> bool {
    g.players[p.index()].hand.iter().any(|&id| {
        g.object(id).is_some_and(|o| {
            o.spell_effect.as_deref().is_some_and(|prog| {
                Plan::from_program(prog).strategy == special::Sequence::Reanimate
                    || instructions(prog).first().is_some_and(|e| {
                        e.downcast_ref::<ReturnAllToBattlefieldEffect>()
                            .is_some_and(|r| r.filter.zone == Some(Zone::Graveyard))
                    })
            })
        })
    })
}

fn activations(g: &GameState, id: ObjectId, act: &ActivatedAbility) -> i32 {
    g.current_abilities(id).map_or(0, |abilities| {
        abilities
            .iter()
            .enumerate()
            .filter(
                |(_, a)| matches!(&a.kind, AbilityKind::Activated(x) if x.effects == act.effects),
            )
            .map(|(i, _)| g.ability_activation_count_this_turn(id, i) as i32)
            .sum()
    })
}

fn discards(act: &ActivatedAbility) -> bool {
    use ironsmith_core::effect_capabilities::EffectKind as K;
    act.mana_cost.costs().iter().any(|cost| {
        cost.effect_ref().is_some_and(|e| {
            matches!(
                cards::instruction(e).0.effect_kind(),
                K::DiscardHandEffect | K::DiscardEffect
            )
        })
    })
}

fn opposing(g: &GameState, p: PlayerId) -> Vec<PlayerId> {
    opponents(g, p).map(|o| o.id).collect()
}

/// ChangeZoneAllAi.canPlayAI for the recognized origins.
#[allow(clippy::too_many_arguments)]
pub(super) fn score(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    activation: Option<&ActivatedAbility>,
    plan: &mut Plan,
    memory: &mut Memory,
) -> Option<i32> {
    if !matches!(
        plan.strategy,
        special::Sequence::Other | special::Sequence::GraveExile | special::Sequence::Exile
    ) || !plan.modes.is_empty()
        || activation.is_some_and(|act| act.is_loyalty_ability)
    {
        return None;
    }
    let shape = shape(&instructions(program))?;
    let will = |b: bool| Some(if b { PLAY } else { 0 });
    // Prevent run-away activations: the first activation always passes.
    let times = activation.map_or(0, |act| activations(g, id, act));
    let chance = f64::from(memory.fraction()) <= 0.6667f64.powi(times);
    let filter = shape.filter.as_ref();
    let foes = opposing(g, p);
    let theirs: Vec<ObjectId> = foes
        .iter()
        .flat_map(|&o| cards_in(g, p, id, o, shape.origin, filter))
        .collect();
    let ours = cards_in(g, p, id, p, shape.origin, filter);
    let reqs = || {
        ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
            g,
            program,
            p,
            Some(id),
            None,
        )
    };
    let can_target = |who: PlayerId| {
        reqs()
            .iter()
            .any(|r| r.legal_targets.contains(&Target::Player(who)))
    };
    match shape.logic {
        Logic::ExileGraveyards => {
            return will(foes.iter().any(|&o| {
                delirium_or_threshold(g, o)
                    || cards_in(g, p, id, o, Zone::Graveyard, None)
                        .iter()
                        .filter(|&&c| g.object(c).is_some_and(|x| x.is_creature()))
                        .count()
                        >= 5
            }));
        }
        Logic::RetDiscarded => {
            return will(
                g.turn_store.turn_history.cards_discarded_by_player(p) > 0
                    && g.turn.step == Some(Step::End),
            );
        }
        Logic::Manifest => {
            // The first player, opponents before us, with at least two
            // creature cards in their graveyard.
            for who in foes.iter().copied().chain([p]) {
                let creatures = cards_in(g, p, id, who, Zone::Graveyard, None)
                    .iter()
                    .filter(|&&c| g.object(c).is_some_and(|x| x.is_creature()))
                    .count();
                if can_target(who) && creatures > 1 {
                    plan.announcement.targets = Some(vec![Target::Player(who)]);
                    return will(true);
                }
            }
            return will(false);
        }
        Logic::RetExiled => {
            let spec = match shape.filter.as_ref() {
                Some(f) => ChooseSpec::All(f.clone()),
                None => return None,
            };
            let mut decisions = ironsmith::decision::SelectFirstDecisionMaker;
            let context = ironsmith::effects::EffectContext::new(id, p, &mut decisions);
            let exiled = ironsmith::effects::helpers::resolve_objects_from_spec(g, &spec, &context)
                .unwrap_or_default()
                .into_iter()
                .filter(|&c| {
                    g.object(c)
                        .is_some_and(|o| o.owner == p && o.zone == Zone::Exile)
                })
                .count() as i64;
            let hand = g.players[p.index()].hand.len() as i64;
            let no_discard = !activation.is_some_and(discards);
            let min_adv = 2;
            let max = i64::from(g.players[p.index()].max_hand_size);
            return will(hand + min_adv - 1 < exiled || (!no_discard && max >= 0 && exiled >= max));
        }
        Logic::OwnGraveyard => {
            let player = &g.players[p.index()];
            return will(player.graveyard.len() > player.library.len() && !reanimator(g, p));
        }
        Logic::Generic => (),
    }
    match shape.origin {
        Zone::Hand => {
            if shape.targeted {
                // compareByZoneSize on the origin zone.
                // Collections.max keeps the first of equal elements.
                let Some(target) =
                    foes.iter()
                        .copied()
                        .filter(|&o| can_target(o))
                        .reduce(|a, b| {
                            if g.players[b.index()].hand.len() > g.players[a.index()].hand.len() {
                                b
                            } else {
                                a
                            }
                        })
                else {
                    return will(false);
                };
                if g.players[target.index()].hand.is_empty() {
                    return will(false);
                }
                plan.announcement.targets = Some(vec![Target::Player(target)]);
            } else {
                return will(true);
            }
        }
        Zone::Graveyard if shape.targeted => {
            let Some(target) = foes
                .iter()
                .copied()
                .filter(|&o| can_target(o))
                .reduce(|a, b| {
                    let (va, vb) = zone_value(
                        g,
                        &cards_in(g, p, id, a, Zone::Graveyard, filter),
                        &cards_in(g, p, id, b, Zone::Graveyard, filter),
                    );
                    // Collections.max keeps the first of equal elements.
                    if vb > va { b } else { a }
                })
            else {
                return will(false);
            };
            if cards_in(g, p, id, target, Zone::Graveyard, filter).is_empty() {
                return will(false);
            }
            // The compared lists below still include every opponent.
            plan.announcement.targets = Some(vec![Target::Player(target)]);
        }
        _ => (),
    }
    if let Dest::Battlefield { control } = shape.to {
        let creatures = creatures_only(g, &theirs) && creatures_only(g, &ours);
        let refuse = if control {
            if creatures {
                creature_list(g, &ours) + creature_list(g, &theirs) < 400
            } else {
                permanent_list(g, &ours) + permanent_list(g, &theirs) < 6
            }
        } else if creatures {
            creature_list(g, &ours) <= creature_list(g, &theirs) + 100
        } else {
            permanent_list(g, &ours) <= permanent_list(g, &theirs) + 2
        };
        if refuse {
            return will(false);
        }
    }
    will(memory.fraction() < 0.8 && chance)
}

// The optional part of a triggered ability, from the stack entry or else
// the source's first triggered ability.
fn optional_trigger(g: &GameState, id: ObjectId) -> Option<Vec<Effect>> {
    let program = match g
        .stack
        .iter()
        .rev()
        .find(|s| s.ability_id == Some(id) || s.object_id == id)
    {
        Some(entry) => entry.ability_effects.clone()?,
        None => g.object(id)?.abilities.iter().find_map(|a| match &a.kind {
            AbilityKind::Triggered(t) => Some(t.effects.clone()),
            _ => None,
        })?,
    };
    let first = instructions(&program).first().copied()?;
    Some(first.downcast_ref::<MayEffect>()?.effects.clone())
}

/// ChangeZoneAllAi.doTriggerNoCost for an optional trigger that does not
/// start on the battlefield.
pub(in crate::forge) fn confirm(g: &GameState, p: PlayerId, id: ObjectId) -> Option<bool> {
    let effects = optional_trigger(g, id)?;
    let shape = shape(&flatten(&effects))?;
    if !matches!(shape.origin, Zone::Graveyard | Zone::Hand) {
        return None;
    }
    let filter = shape.filter.as_ref();
    let foes = opposing(g, p);
    let theirs: Vec<ObjectId> = foes
        .iter()
        .flat_map(|&o| cards_in(g, p, id, o, shape.origin, filter))
        .collect();
    let ours = cards_in(g, p, id, p, shape.origin, filter);
    if shape.targeted {
        // The best targetable opponent by compareByZoneSize or
        // compareByZoneValue must have cards in the origin zone. With no
        // targetable opponent the optional trigger has no valid target
        // yet, so Forge answers CantPlaySa.
        let program = ResolutionProgram::from(effects.clone());
        let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
            g,
            &program,
            p,
            Some(id),
            None,
        );
        let can_target = |who: PlayerId| {
            reqs.iter()
                .any(|r| r.legal_targets.contains(&Target::Player(who)))
        };
        let best = foes
            .iter()
            .copied()
            .filter(|&o| can_target(o))
            .reduce(|a, b| {
                let (va, vb) = if shape.origin == Zone::Hand {
                    (
                        g.players[a.index()].hand.len() as i64,
                        g.players[b.index()].hand.len() as i64,
                    )
                } else {
                    zone_value(
                        g,
                        &cards_in(g, p, id, a, shape.origin, filter),
                        &cards_in(g, p, id, b, shape.origin, filter),
                    )
                };
                if vb > va { b } else { a }
            });
        let Some(best) = best else { return Some(false) };
        let player = &g.players[best.index()];
        let zone = if shape.origin == Zone::Hand {
            &player.hand
        } else {
            &player.graveyard
        };
        if zone.is_empty() {
            return Some(false);
        }
    }
    let Dest::Battlefield { control } = shape.to else {
        return Some(true);
    };
    let creatures = creatures_only(g, &theirs) && creatures_only(g, &ours);
    Some(match (control, creatures) {
        (true, true) => creature_list(g, &ours) + creature_list(g, &theirs) >= 1,
        (true, false) => permanent_list(g, &ours) + permanent_list(g, &theirs) >= 1,
        (false, true) => creature_list(g, &ours) > creature_list(g, &theirs),
        (false, false) => permanent_list(g, &ours) > permanent_list(g, &theirs),
    })
}
