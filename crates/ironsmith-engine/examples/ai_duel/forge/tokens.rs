// SPDX-License-Identifier: GPL-3.0-or-later
//! TokenAi.checkPhaseRestrictions and TokenAi.checkApiLogic.
use super::*;
use ironsmith::{
    ability::{ActivatedAbility, ActivationTiming},
    effects::CreateTokenEffect,
    resolution::ResolutionProgram,
};
use ironsmith_core::effect_capabilities::EffectKind;

pub(super) fn preview(memory: &mut Memory) {
    // TokenInfo.getProtoType calls TokenDb.getToken and getImageKey.
    // Both consume the Java generator even when the preview is discarded.
    memory.bits(32);
    memory.bits(31);
}

// AmassAi checks existing Armies first, then previews the Army token
// with the battlefield's continuous effects and counter restrictions.
pub(super) fn amass(
    g: &GameState,
    p: PlayerId,
    program: &ResolutionProgram,
    memory: &mut Memory,
) -> Option<i32> {
    use ironsmith::{Subtype, object::CounterType};
    let effect = program
        .segments
        .iter()
        .flat_map(|s| &s.default_effects)
        .find_map(|e| cards::instruction(e).downcast_ref::<ironsmith::effects::AmassEffect>())?;
    let kind = CounterType::PlusOnePlusOne;
    let mut armies = g
        .battlefield
        .iter()
        .copied()
        .filter(|&id| {
            !g.is_phased_out(id)
                && g.current_controller(id) == Some(p)
                && g.calculated_card_types(id).contains(&CardType::Creature)
                && g.calculated_subtypes(id).contains(&Subtype::Army)
        })
        .peekable();
    if armies.peek().is_some() {
        return Some(
            if armies.any(|id| g.can_have_counter_type_placed(id, kind)) {
                400
            } else {
                0
            },
        );
    }
    let n = effect.amount.constant_integer()?.clamp(0, 1_000_000) as u32;
    let mut token = None;
    for e in program.segments.iter().flat_map(|s| &s.default_effects) {
        let e = cards::instruction(e);
        if e.downcast_ref::<ironsmith::effects::AmassEffect>()
            .is_some()
        {
            e.visit_child_effects(&mut |e| {
                if let Some(t) = e.downcast_ref::<CreateTokenEffect>() {
                    token = Some(t.token.clone());
                }
            });
            break;
        }
    }
    preview(memory);
    let mut trial = simulation::observation(g, p);
    let id = trial.create_token_object_from_definition(&token?, p, Zone::Battlefield);
    if n > 0 && trial.can_have_counter_type_placed(id, kind) {
        trial.add_counters(id, kind, n);
    }
    Some(if trial.calculated_toughness(id).is_some_and(|n| n > 0) {
        400
    } else {
        0
    })
}

// CloakAi and ManifestAi evaluate the front face only if it is known.
pub(super) fn manifest(g: &GameState, p: PlayerId) -> bool {
    let pile = &g.players[p.index()].library;
    if pile.len() < 5 {
        return false;
    }
    let id = *pile.last().unwrap();
    if !simulation::visible_top(g, p, p)
        && !g.is_publicly_revealed_hidden_card(id)
        && g.known_library_positions(p, p).get(&id) != Some(&(0, 0))
    {
        return true;
    }
    let Some(o) = g.object(id) else { return false };
    o.is_permanent() && !o.mana_cost.as_ref().is_some_and(|m|m.has_x())
        && !(o.is_creature() && o.toughness().is_some_and(|t|t<=0))
        && !permanent::entry_trigger(o)
        && !o.abilities.iter().any(|a|matches!(&a.kind,AbilityKind::Static(s) if
            s.compiled_model().is_some_and(|m|matches!(&m.payload,ironsmith_core::StaticAbilityPayload::AsEntersEffectProgram{..}))))
}

pub(super) fn score(
    g: &GameState,
    p: PlayerId,
    program: &ResolutionProgram,
    act: Option<&ActivatedAbility>,
    instant: bool,
    memory: &mut Memory,
) -> Option<i32> {
    let mut token = None;
    let mut temporary = false;
    fn visit(
        e: &ironsmith::Effect,
        token: &mut Option<CreateTokenEffect>,
        temporary: &mut bool,
        depth: u8,
    ) {
        if depth >= 32 {
            return;
        }
        let e = cards::instruction(e);
        if token.is_none() {
            *token = e.downcast_ref::<CreateTokenEffect>().cloned();
        } else if e.0.effect_kind() == EffectKind::ScheduleDelayedTriggerEffect {
            *temporary = true;
        }
        e.visit_child_effects(&mut |child| visit(child, token, temporary, depth + 1));
    }
    for segment in &program.segments {
        for e in &segment.default_effects {
            visit(e, &mut token, &mut temporary, 0)
        }
    }
    let effect = token?;
    let face = cards::face(&effect.token);
    let creature = face.is_creature();
    let haste = face.has_static_ability_id(Key::Haste);
    let own = g.turn.active_player == p;
    let loyalty = act.is_some_and(|a| a.is_loyalty_ability);
    let slow = act.map_or(!instant, |a| {
        a.is_loyalty_ability || a.timing == ActivationTiming::SorcerySpeed
    });
    let early = matches!(g.turn.phase, Phase::Beginning | Phase::FirstMain)
        || g.turn.step == Some(Step::BeginCombat);
    let sacrifice = g.stack.last().is_some_and(|s| {
        g.are_opponents(p, s.controller)
            && !g.is_face_down(s.object_id)
            && s.ability_effects
                .as_ref()
                .or_else(|| g.object(s.object_id)?.spell_effect.as_deref())
                .is_some_and(|prog| {
                    matches!(
                        Plan::from_program(prog).kind,
                        Some(
                            EffectKind::SacrificePlayerEffect
                                | EffectKind::EachPlayerSacrificesEffect
                        )
                    )
                })
    });
    if !g.stack.is_empty() && !sacrifice {
        return Some(0);
    }
    preview(memory);
    if creature
        && effect.dynamic_power_toughness.is_none()
        && face.toughness().is_some_and(|t| t < 1)
        && !loyalty
    {
        return Some(0);
    }
    if !sacrifice
        && ((!haste
            && !loyalty
            && ((own
                && matches!(
                    g.turn.phase,
                    Phase::Beginning | Phase::FirstMain | Phase::Combat
                ))
                || (!slow && (own || early))))
            || (temporary && !(own && early)))
    {
        return Some(0);
    }
    preview(memory);
    if face.is_legendary()
        && g.battlefield.iter().copied().any(|x| {
            g.current_controller(x) == Some(p)
                && !g.is_face_down(x)
                && g.object(x).is_some_and(|o| o.name == face.name)
        })
    {
        return Some(0);
    }
    if loyalty {
        return Some(500);
    }
    if creature
        && !own
        && g.turn.step == Some(Step::DeclareAttackers)
        && let Some(combat) = &g.combat
        && !combat.attackers.is_empty()
    {
        // Use an actual token on a trial board so flying, reach, and
        // continuous effects are evaluated by the engine's blocking rules.
        let mut trial = g.clone();
        let token_id =
            trial.create_token_object_from_definition(&effect.token, p, Zone::Battlefield);
        let blocker = trial.object(token_id)?;
        let blocks = !effect.enters_tapped
            && combat.attackers.iter().any(|a| {
                trial.object(a.creature).is_some_and(|attacker| {
                    ironsmith::rules::combat::can_block(attacker, blocker, &trial)
                })
            });
        return Some(if blocks { 700 } else { 0 });
    }
    if memory.fraction() > memory.profile.settings().token_chance {
        return Some(0);
    }
    Some(300)
}
