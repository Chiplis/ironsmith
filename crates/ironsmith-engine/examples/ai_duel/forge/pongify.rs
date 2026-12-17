// SPDX-License-Identifier: GPL-3.0-or-later
//! SpecialAiLogic.doPongifyLogic and the Polymorph logic of DestroyAi and
//! ChangeZoneAi. Both shapes are read from the compiled program: removal of
//! a target followed by an instruction for that target's controller, either
//! a token (Pongify, Rapid Hybridization, Crib Swap, Resculpt, Ravenform)
//! or a reveal until a creature card that enters the battlefield (Polymorph,
//! Proteus Staff).
use super::*;
use ironsmith::{
    ChooseSpec, Effect, PlayerFilter,
    cards::CardDefinition,
    effects::{
        ConsultTopOfLibraryEffect, CreateTokenEffect, DestroyEffect, DestroyNoRegenerationEffect,
        ExileEffect, MoveToZoneEffect, TaggedEffect,
    },
    object::AttachmentTarget,
    resolution::ResolutionProgram,
};
use ironsmith_core::ObjectRef;

#[derive(Clone)]
enum Logic {
    // The controller of the removed permanent creates this token.
    Pongify(Box<CardDefinition>),
    // The controller of the removed permanent reveals until a creature.
    Polymorph,
}

struct Shape {
    logic: Logic,
    destroy: bool,
}

// The first tag wrapping an instruction.
fn tagged(mut e: &Effect) -> Option<&TaggedEffect> {
    for _ in 0..32 {
        if let Some(t) = e.downcast_ref::<TaggedEffect>() {
            return Some(t);
        }
        e = e.transparent_child_effect()?;
    }
    None
}

// The removal instruction of a target and the tag naming its result.
// Forge reserves both logics for removal of particular card types: a
// permanent-wide Beast Within or Generous Gift keeps the ordinary
// DestroyAi with its AITgts preference. The third value marks exile.
fn removal(e: &Effect) -> Option<(&str, bool, bool)> {
    let tagged = tagged(e)?;
    let inner = cards::instruction(&tagged.effect);
    let (spec, destroy, exile) = if let Some(d) = inner.downcast_ref::<DestroyEffect>() {
        (&d.spec, true, false)
    } else if let Some(d) = inner.downcast_ref::<DestroyNoRegenerationEffect>() {
        (&d.spec, true, false)
    } else if let Some(x) = inner.downcast_ref::<ExileEffect>() {
        (&x.spec, false, true)
    } else if let Some(m) = inner.downcast_ref::<MoveToZoneEffect>()
        && m.zone != Zone::Battlefield
    {
        (&m.target, false, m.zone == Zone::Exile)
    } else {
        return None;
    };
    let ChooseSpec::Object(filter) = spec.base() else {
        return None;
    };
    (spec.is_target() && filter.card_types.contains(&CardType::Creature))
        .then(|| (tagged.tag.as_str(), destroy, exile))
}

fn controller_of(f: &PlayerFilter, tag: &str) -> bool {
    matches!(f, PlayerFilter::ControllerOf(ObjectRef::Tagged(t))
        | PlayerFilter::AliasedControllerOf(ObjectRef::Tagged(t)) if t.as_str() == tag)
}

fn shape(program: &ResolutionProgram) -> Option<Shape> {
    // Crib Swap compiles the token to a second segment.
    if program
        .segments
        .iter()
        .any(|s| !s.self_replacements.is_empty())
    {
        return None;
    }
    let effects: Vec<&Effect> = program
        .segments
        .iter()
        .flat_map(|s| &s.default_effects)
        .collect();
    let [first, rest @ ..] = effects.as_slice() else {
        return None;
    };
    let (tag, destroy, exile) = removal(first)?;
    let next = cards::instruction(rest.first()?);

    // A noncreature token (Fateful Absence's Clue) is ordinary removal.
    if let Some(t) = next.downcast_ref::<CreateTokenEffect>()
        && controller_of(&t.controller, tag)
        && cards::face(&t.token).is_creature()
    {
        return Some(Shape {
            logic: Logic::Pongify(Box::new(t.token.clone())),
            destroy,
        });
    }
    // AILogic$ Polymorph is on Polymorph (destroy) and Proteus Staff (to
    // the library) only: the exile form (Transmogrify, Blessed
    // Reincarnation) keeps the ordinary ChangeZoneAi.
    if !exile
        && let Some(c) = next.downcast_ref::<ConsultTopOfLibraryEffect>()
        && controller_of(&c.player, tag)
        && c.filter.card_types.contains(&CardType::Creature)
        && rest.iter().skip(1).any(|&e| {
            cards::instruction(e)
                .downcast_ref::<MoveToZoneEffect>()
                .is_some_and(|m| {
                    m.zone == Zone::Battlefield
                        && matches!(m.target.base(), ChooseSpec::Tagged(t) if *t == c.match_tag)
                })
        })
    {
        return Some(Shape {
            logic: Logic::Polymorph,
            destroy,
        });
    }
    None
}

fn creature(g: &GameState, id: ObjectId) -> bool {
    g.calculated_card_types(id).contains(&CardType::Creature)
}

// TokenAi.spawnToken: the token as its controller would create it.
fn token_value(g: &GameState, token: &CardDefinition, who: PlayerId) -> Option<i32> {
    let mut trial = g.clone();
    let id = trial.create_token_object_from_definition(token, who, Zone::Battlefield);
    if !creature(&trial, id) || trial.calculated_toughness(id).unwrap_or(0) < 1 {
        return None;
    }
    Some(body(&trial, id).value)
}

// ComputerUtilCard.getMostExpensivePermanentAI keeps the last tie.
fn most_expensive(g: &GameState, ids: &[ObjectId]) -> Option<ObjectId> {
    let mut biggest = None;
    let mut big = -1;
    for &id in ids {
        let Some(o) = g.object(id) else { continue };
        let mut cmc = mana_value(o);
        let owner = g.current_controller(id);
        for &a in &g.battlefield {
            let Some(aura) = g.object(a) else { continue };
            if aura.aura_attach_filter.is_some()
                && aura.attached_to == Some(AttachmentTarget::Object(id))
                && g.current_controller(a) == owner
            {
                cmc += mana_value(aura) + 1;
            }
        }
        if cmc >= big {
            big = cmc;
            biggest = Some(id);
        }
    }
    biggest
}

// "This creature can't attack or block." compiles to one rule restriction
// of the object itself.
fn cant_attack_or_block(g: &GameState, id: ObjectId) -> bool {
    use ironsmith::effect::Restriction as R;
    let current = g.current_abilities(id);
    let Some(abilities) = current.as_deref() else {
        return false;
    };
    abilities.iter().any(|a| {
        let AbilityKind::Static(s) = &a.kind else {
            return false;
        };
        let Some(ironsmith_core::StaticAbilityPayload::RuleRestriction {
            restriction,
            additional_restrictions,
            ..
        }) = s.compiled_model().map(|m| &m.payload)
        else {
            return false;
        };
        let all: Vec<_> = std::iter::once(restriction)
            .chain(additional_restrictions)
            .collect();
        all.iter()
            .any(|r| matches!(r, R::AttackOrBlock(f) if f.is_source_only()))
            || (all
                .iter()
                .any(|r| matches!(r, R::Attack(f) if f.is_source_only()))
                && all
                    .iter()
                    .any(|r| matches!(r, R::Block(f) if f.is_source_only())))
    })
}

// ComputerUtilCard.isUselessCreature.
fn useless(g: &GameState, p: PlayerId, id: ObjectId) -> bool {
    let Some(o) = g.object(id) else { return true };
    creature(g, id)
        && ((g.object_has_static_ability_id(id, Key::CantAttack)
            && g.object_has_static_ability_id(id, Key::CantBlock))
            || cant_attack_or_block(g, id)
            || (g.is_tapped(id) && g.object_has_static_ability_id(id, Key::DoesntUntap))
            || (o.owner == p
                && g.current_controller(id)
                    .is_some_and(|c| g.are_opponents(p, c))))
}

// ComputerUtilCard.getWorstCreatureAI keeps the first minimum.
fn worst_creature(g: &GameState, ids: &[ObjectId]) -> Option<ObjectId> {
    if let [only] = ids {
        return Some(*only);
    }
    let mut worst: Option<(ObjectId, i32)> = None;
    for &id in ids.iter().filter(|&&id| creature(g, id)) {
        let v = body(g, id).value;
        if worst.is_none_or(|(_, w)| v < w) {
            worst = Some((id, v));
        }
    }
    worst.map(|(id, _)| id)
}

fn before_blockers(g: &GameState) -> bool {
    match g.turn.phase {
        Phase::Beginning | Phase::FirstMain => true,
        Phase::Combat => matches!(
            g.turn.step,
            None | Some(Step::BeginCombat | Step::DeclareAttackers)
        ),
        _ => false,
    }
}

fn after_combat(g: &GameState) -> bool {
    matches!(g.turn.phase, Phase::NextMain | Phase::Ending)
}

fn pongify(
    g: &GameState,
    p: PlayerId,
    targetable: &[ObjectId],
    token: &CardDefinition,
    destroy: bool,
) -> Option<ObjectId> {
    let own = g.turn.active_player == p;
    let opp: Vec<_> = targetable
        .iter()
        .copied()
        .filter(|&x| {
            g.current_controller(x)
                .is_some_and(|c| g.are_opponents(p, c))
                && !(destroy && g.object_has_static_ability_id(x, Key::Indestructible))
        })
        .collect();
    let mut choice = most_expensive(g, &opp);
    if let Some(c) = choice {
        let controller = g.current_controller(c)?;
        let Some(made) = token_value(g, token, controller) else {
            return Some(c);
        };
        if g.calculated_card_types(c).contains(&CardType::Planeswalker) {
            let loyalty = g
                .counter_count(c, ironsmith::object::CounterType::Loyalty)
                .min(10000) as i32;
            return (loyalty * 35 > made).then_some(c);
        }
        let surprise = (!creature(g, c) || g.is_tapped(c)) && before_blockers(g) && own;
        if surprise || f64::from(body(g, c).value) < 1.5 * f64::from(made) {
            choice = None;
        }
    }
    if choice.is_some() {
        return choice;
    }
    // See if we have anything we can upgrade.
    let mine: Vec<_> = targetable
        .iter()
        .copied()
        .filter(|&x| g.current_controller(x) == Some(p))
        .collect();
    let made = token_value(g, token, p);
    let mut best = None;
    if destroy {
        best = mine
            .iter()
            .copied()
            .find(|&x| g.object_has_static_ability_id(x, Key::Indestructible));
    }
    if best.is_none() {
        let upgrades: Vec<_> = mine
            .iter()
            .copied()
            .filter(|&x| {
                creature(g, x)
                    && (useless(g, p, x)
                        // A noncreature token evaluates to zero.
                        || i64::from(made.unwrap_or(0)) > 2 * i64::from(body(g, x).value))
            })
            .collect();
        best = worst_creature(g, &upgrades);
    }
    best.filter(|&x| useless(g, p, x) || after_combat(g) || !own)
}

fn polymorph(
    g: &GameState,
    p: PlayerId,
    targetable: &[ObjectId],
    destroy: bool,
) -> Option<ObjectId> {
    let list: Vec<_> = targetable
        .iter()
        .copied()
        .filter(|&x| g.current_controller(x) == Some(p))
        .collect();
    if destroy
        && let Some(&x) = list
            .iter()
            .find(|&&x| g.object_has_static_ability_id(x, Key::Indestructible))
    {
        return Some(x);
    }
    let worst = tribute::worst(g, &list)?;
    if creature(g, worst) {
        if body(g, worst).value >= 200 {
            return None;
        }
    } else if g.object(worst).map_or(0, mana_value) > 1 {
        return None;
    }
    Some(worst)
}

/// The Pongify and Polymorph logics of DestroyAi and ChangeZoneAi. The
/// logic chooses the target itself; the token sub-ability always accepts.
pub(super) fn score(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    plan: &mut Plan,
) -> Option<i32> {
    let shape = shape(program)?;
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
    if req.chooser.is_some() || req.max_targets == Some(0) {
        return None;
    }
    let targetable: Vec<_> = g
        .battlefield
        .iter()
        .copied()
        .filter(|&x| req.legal_targets.contains(&Target::Object(x)))
        .collect();
    let choice = match &shape.logic {
        Logic::Pongify(token) => pongify(g, p, &targetable, token, shape.destroy),
        Logic::Polymorph => polymorph(g, p, &targetable, shape.destroy),
    };
    let Some(target) = choice else {
        return Some(0);
    };
    plan.announcement.targets = Some(vec![Target::Object(target)]);
    Some(400)
}
