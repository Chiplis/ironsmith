// SPDX-License-Identifier: GPL-3.0-or-later
//! PermanentCreatureAi.doAdvancedFlashLogic. Infer the two AmbushAI
//! settings from the combat effects on the flash creature.
use super::*;
use ironsmith::{
    ChooseSpec, ConditionExpr, PlayerFilter,
    effects::{ExileEffect, UntapEffect},
};
use ironsmith_core::{
    TurnHistoryCondition, effect_capabilities::EffectKind as K, trigger_model::TriggerKind,
};

#[derive(Clone, Copy, PartialEq)]
enum Window {
    Defense,
    Either,
}

fn effect(o: &Object) -> Option<Window> {
    for a in o.abilities.iter() {
        let AbilityKind::Triggered(t) = &a.kind else {
            continue;
        };
        let Some(trigger) = t.trigger.compiled_model() else {
            continue;
        };
        let effects = || {
            t.effects
                .segments
                .iter()
                .flat_map(|s| &s.default_effects)
                .map(cards::instruction)
        };
        match &trigger.kind {
            TriggerKind::DealsCombatDamageToPlayer {
                player: PlayerFilter::You,
                ..
            } if matches!(
                &t.intervening_if,
                Some(ConditionExpr::TurnHistory(
                    TurnHistoryCondition::SourceEnteredBattlefieldThisTurn { .. }
                ))
            ) && effects().any(|e| e.0.effect_kind() == K::ExileUntilEffect) =>
            {
                return Some(Window::Defense);
            }
            TriggerKind::ThisEntersBattlefield => {}
            TriggerKind::ZoneChange(z) if z.this && z.to == Some(Zone::Battlefield) => {}
            _ => continue,
        }
        let combat_choice = t.choices.iter().any(|spec| {
            matches!(spec.base(),ChooseSpec::Object(f)
            if f.any_of.iter().any(|q|q.attacking) && f.any_of.iter().any(|q|q.blocking))
        });
        for e in effects() {
            match e.0.effect_kind(){
                K::ExileEffect if e.downcast_ref::<ExileEffect>().is_some_and(|x|matches!(x.spec.base(),
                    ChooseSpec::All(f) if f.attacking && f.card_types.contains(&CardType::Creature)))=>return Some(Window::Defense),
                K::UntapEffect if e.downcast_ref::<UntapEffect>().is_some_and(|x|matches!(x.target.base(),
                    ChooseSpec::Object(f)|ChooseSpec::All(f) if f.controller==Some(PlayerFilter::You)
                        && f.card_types.as_slice()==[CardType::Creature]))=>return Some(Window::Either),
                K::RemoveFromCombatEffect|K::ExileUntilEffect if combat_choice=>return Some(Window::Either),
                K::PreventDamageEffect|K::PreventAllDamageEffect|K::PreventAllCombatDamageEffect|K::PreventAllCombatDamageFromEffect=>return Some(Window::Either),
                K::ApplyContinuousEffect if t.choices.iter().any(ChooseSpec::is_target)=>{
                    let plan=Plan::from_program(&t.effects);
                    if plan.grant==Some(Key::FirstStrike) || plan.boost.is_some_and(|(p,t)|p>=0 && t>=0 && p+t>0){
                        return Some(Window::Either)
                    }
                }
                _=>{}
            }
        }
    }
    None
}

pub(super) fn willing(g: &GameState, p: PlayerId, o: &Object, memory: &mut Memory) -> Option<bool> {
    let timing = effect(o)?;
    // All four profiles obey the combat timing hint 100% of the time.
    // The call to MyRandom.percentTrue still consumes a draw.
    memory.percent_roll();
    Some(
        g.combat.is_some()
            && ((g.are_opponents(p, g.turn.active_player)
                && g.turn.step == Some(Step::DeclareAttackers))
                || (timing == Window::Either
                    && g.turn.active_player == p
                    && g.turn.step == Some(Step::DeclareBlockers))),
    )
}
