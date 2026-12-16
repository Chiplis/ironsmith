// SPDX-License-Identifier: GPL-3.0-or-later
//! RollPlanarDiceAi and ComputerUtilAbility. The typed chaos trigger
//! determines the policy. Planar objects without a known benefit abstain.
use super::*;
use ironsmith::{Color, resolution::ResolutionProgram};
use ironsmith_core::{
    KeywordActionKind, effect_capabilities::EffectKind as K, trigger_model::TriggerKind,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Requirement {
    Any,
    Graveyard,
    BlueGraveyard,
    SmallHand,
    LargeHand,
    Creature,
    Enemy,
    Colors([Color; 3]),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mode {
    Always,
    Random(Option<u64>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Policy {
    pub require: Requirement,
    pub mode: Mode,
    pub first_main: bool,
    pub min_turn: Option<u32>,
    pub max_rolls: u32,
    pub low: bool,
}
pub(super) const NORMAL: Policy = Policy {
    require: Requirement::Any,
    mode: Mode::Always,
    first_main: false,
    min_turn: None,
    max_rolls: 1,
    low: false,
};
pub(super) const EARLY: Policy = Policy {
    first_main: true,
    ..NORMAL
};
pub(super) const REPEAT: Policy = Policy {
    low: true,
    max_rolls: 9,
    ..NORMAL
};

impl Policy {
    pub(super) fn roll(self, g: &GameState, p: PlayerId, rolls: u32, memory: &mut Memory) -> bool {
        let has = |player, colors: &[Color]| {
            g.battlefield.iter().copied().any(|id| {
                g.current_controller(id) == Some(player)
                    && !g.is_phased_out(id)
                    && g.calculated_card_types(id).contains(&CardType::Creature)
                    && (colors.is_empty()
                        || g.current_colors(id)
                            .is_some_and(|set| colors.iter().any(|&c| set.contains(c))))
            })
        };
        let player = &g.players[p.index()];
        use Requirement::*;
        let qualifies = match self.require {
            Any => true,
            Graveyard => !player.graveyard.is_empty(),
            BlueGraveyard => player.graveyard.iter().any(|&id| {
                g.current_colors(id)
                    .is_some_and(|set| set.contains(Color::Blue))
            }),
            SmallHand => player.hand.len() <= 2,
            LargeHand => player.hand.len() >= 2,
            Creature => has(p, &[]),
            Enemy => opponents(g, p).any(|opp| has(opp.id, &[])),
            Colors(colors) => has(p, &colors),
        };
        if !qualifies {
            return false;
        }
        let settings = memory.profile.settings();
        // Forge rolls chance before checking the phase, and hesitation
        // after checking the limit, even when the decision is already no.
        let willing = match self.mode {
            Mode::Always => true,
            Mode::Random(percent) => {
                memory.percent_roll() < percent.unwrap_or(settings.planar_chance)
            }
        };
        let hesitate = memory.percent_roll() < settings.planar_hesitation;
        willing
            && !hesitate
            && g.turn.turn_number >= self.min_turn.unwrap_or(settings.planar_turn)
            && (self.first_main || matches!(g.turn.phase, Phase::NextMain | Phase::Ending))
            && rolls < self.max_rolls
    }
}

fn policies(g: &GameState) -> impl Iterator<Item = Policy> + '_ {
    g.face_up_planar_objects()
        .iter()
        .filter_map(|&id| policy(g.object(id)?))
}

pub(super) fn policy(plane: &Object) -> Option<Policy> {
    plane.abilities.iter().find_map(|a| {
            let AbilityKind::Triggered(t) = &a.kind else {
                return None;
            };
            let chaos = matches!(
                t.trigger.compiled_model().map(|m| &m.kind),
                Some(TriggerKind::KeywordAction {
                    action: KeywordActionKind::ChaosEnsues,
                    ..
                })
            ) || t
                .trigger
                .downcast_ref::<ironsmith::triggers::KeywordActionTrigger>()
                .is_some_and(|q| q.action == ironsmith::events::KeywordActionKind::ChaosEnsues);
            if !chaos { return None; }
            let rule=classify(&t.effects)?;
            // Reanimating a creature from your own graveyard also
            // occurs on a plane whose upkeep trigger surveils. Forge
            // leaves that plane without a voluntary roll policy.
            if rule.min_turn==Some(3) && !rule.low && !rule.first_main
                && plane.abilities.iter().any(|a|matches!(&a.kind,AbilityKind::Triggered(other) if
                    other.effects.segments.iter().flat_map(|s|&s.default_effects).any(|e|cards::instruction(e).0.effect_kind()==K::SurveilEffect))){
                return None;
            }
            Some(rule)
    })
}
pub(super) fn low_priority(g: &GameState) -> bool {
    policies(g).any(|policy| policy.low)
}
pub(super) fn willing(g: &GameState, p: PlayerId, memory: &mut Memory) -> bool {
    let Some(rolls) = g.planar_die_roll_cost(p) else {
        return false;
    };
    policies(g).any(|policy| policy.roll(g, p, rolls, memory))
}

// Decode only the chaos ability. Other plane triggers belong to
// planeswalking, upkeep or the planar controller and can have opposing effects.
fn classify(program: &ResolutionProgram) -> Option<Policy> {
    use Requirement::*;
    use ironsmith::{
        ChooseSpec,
        effects::{PutCountersEffect, UntapEffect},
        object::CounterType,
    };
    let mut effects = program
        .segments
        .iter()
        .flat_map(|s| &s.default_effects)
        .map(cards::instruction);
    let first = effects.next()?;
    let require = |require| Some(Policy { require, ..NORMAL });
    let early = |require| Some(Policy { require, ..EARLY });
    let late_random = Policy {
        mode: Mode::Random(None),
        min_turn: Some(5),
        ..NORMAL
    };
    let early_third = Policy {
        min_turn: Some(3),
        ..EARLY
    };
    let mut kinds = Vec::new();
    let mut counter = None;
    fn collect(e: &ironsmith::Effect, kinds: &mut Vec<K>, counter: &mut Option<CounterType>) {
        let e = cards::instruction(e);
        let k = e.0.effect_kind();
        if !matches!(k, K::SequenceEffect) {
            kinds.push(k);
        }
        if let Some(put) = e.downcast_ref::<PutCountersEffect>() {
            *counter = Some(put.counter_type.clone());
        }
        e.visit_child_effects(&mut |x| collect(x, kinds, counter));
    }
    for e in std::iter::once(first).chain(effects) {
        collect(e, &mut kinds, &mut counter)
    }
    match kinds.as_slice() {
        [K::MayEffect, K::DestroyEffect] => Some(Policy {
            min_turn: Some(3),
            ..REPEAT
        }),
        [
            K::DestroyEffect,
            K::DestroyEffect,
            K::TagMatchingObjectsEffect,
        ] => require(Enemy),
        [
            K::ForPlayersEffect,
            K::ExileEffect,
            K::CreateTokenEffect,
            K::EmitKeywordActionEffect,
        ] => Some(late_random),
        [
            K::MayEffect,
            K::ChooseObjectsEffect,
            K::PutOntoBattlefieldEffect,
            K::ShuffleLibraryEffect,
        ] => Some(REPEAT),
        [K::GrantNextSpellCostReductionEffect] => Some(EARLY),
        [
            K::MayEffect,
            K::PayManaEffect,
            K::IfEffect,
            K::DealDamageEffect,
        ] => Some(NORMAL),
        [K::CreateTokenEffect] => {
            let token = first.downcast_ref::<ironsmith::effects::CreateTokenEffect>()?;
            let o = cards::face(&token.token);
            // The four repeatable token rewards are single creatures
            // with fixed stats. Multi-token and variable rewards abstain.
            (token.count.constant_integer() == Some(1)
                && !token.enters_tapped
                && o.is_creature()
                && !o.card_types.contains(&CardType::Artifact)
                && token.dynamic_power_toughness.is_none()
                && matches!(
                    (o.power(), o.toughness()),
                    (Some(0), Some(1))
                        | (Some(2), Some(2))
                        | (Some(5), Some(5))
                        | (Some(7), Some(7))
                ))
            .then_some(REPEAT)
        }
        [
            K::ApplyContinuousEffect,
            K::ApplyContinuousEffect,
            K::ForEachObject,
            K::ApplyContinuousEffect,
        ] => early(Creature),
        [K::ApplyContinuousEffect] => {
            let plan = Plan::from_program(program);
            match plan.grant {
                Some(Key::Indestructible) => Some(NORMAL),
                Some(Key::Flying|Key::Changeling) if first.target_selection_profile().is_some() => {
                    require(Creature)
                }
                Some(Key::Unblockable) => early(Creature),
                _ if first.target_selection_profile().is_some_and(|t|matches!(t.spec.base(),ChooseSpec::Object(f) if f.card_types.contains(&CardType::Land)))=>Some(NORMAL),
                _ => None,
            }
        }
        [K::MoveToZoneEffect] => {
            let mv = first.downcast_ref::<ironsmith::effects::MoveToZoneEffect>()?;
            let ChooseSpec::Object(f) = mv.target.base() else {
                return None;
            };
            match (f.zone, mv.zone, f.card_types.as_slice()) {
                (Some(Zone::Graveyard), Zone::Battlefield, [CardType::Creature]) => Some(Policy {
                    min_turn: Some(3),
                    ..if f.owner.is_some() { NORMAL } else { REPEAT }
                }),
                (Some(Zone::Battlefield), Zone::Library, []) => Some(NORMAL),
                (Some(Zone::Graveyard), Zone::Battlefield, types)
                    if types.contains(&CardType::Land) && types.contains(&CardType::Creature) =>
                {
                    require(Graveyard)
                }
                _ => None,
            }
        }
        [K::MayEffect, K::AddManaEffect] => Some(EARLY),
        [K::TargetOnlyEffect, K::MillEffect] => Some(REPEAT),
        [
            K::ForPlayersEffect,
            K::MayEffect,
            K::ReturnFromGraveyardToHandEffect,
        ] => require(BlueGraveyard),
        [
            K::TargetOnlyEffect,
            K::RevealTopEffect,
            K::ConditionalEffect,
            K::MayEffect,
            K::CastTaggedEffect,
        ] => Some(NORMAL),
        [K::ModifyPowerToughnessForEachEffect] => {
            require(Colors([Color::Red, Color::Green, Color::White]))
        }
        [K::ReturnFromGraveyardToHandEffect] => {
            let profile = first.target_selection_profile()?;
            let ChooseSpec::Object(f) = profile.spec.base() else {
                return None;
            };
            if f.card_types.is_empty()
                && f.excluded_card_types.is_empty()
                && !f.historic
                && f.colors.is_none()
            {
                require(Graveyard)
            } else {
                None
            }
        }
        [K::MayEffect, K::PutCountersEffect] if counter == Some(CounterType::Fate) => Some(NORMAL),
        [K::ApplyContinuousEffect, K::ApplyContinuousEffect] => {
            match Plan::from_program(program).boost {
                Some((1, 0)) => early(Creature),
                Some((0, 2)) => Some(early_third),
                _ => None,
            }
        }
        [K::TargetOnlyEffect, K::CantEffect] => early(Creature),
        [K::DealDamageEffect] => {
            match first
                .downcast_ref::<ironsmith::effects::DealDamageEffect>()?
                .amount
                .constant_integer()
            {
                Some(1) => Some(REPEAT),
                Some(3) => Some(NORMAL),
                _ => None,
            }
        }
        [K::ExtraTurnEffect] => Some(NORMAL),
        [K::ForPlayersEffect, K::ExileEffect] => Some(NORMAL),
        [K::RevealTopEffect, K::MayEffect, K::CastTaggedEffect] => Some(NORMAL),
        [K::MayEffect, K::SetLifeTotalEffect] => Some(NORMAL),
        [
            K::ScheduleDelayedTriggerEffect,
            K::AddManaOfLandProducedTypesEffect,
        ] => Some(Policy {
            min_turn: Some(1),
            ..EARLY
        }),
        [K::TargetOnlyEffect, K::LoseLifeEffect] => Some(REPEAT),
        [
            K::ForPlayersEffect,
            K::ChooseObjectsEffect,
            K::SacrificePlayerEffect,
        ] => (first
            .downcast_ref::<ironsmith::effects::ForPlayersEffect>()?
            .filter
            == ironsmith::PlayerFilter::NotYou)
            .then_some(REPEAT),
        [K::MayEffect, K::ChooseObjectsEffect, K::MoveToZoneEffect] => {
            let may = first.downcast_ref::<ironsmith::effects::MayEffect>()?;
            let choose = cards::instruction(may.effects.first()?)
                .downcast_ref::<ironsmith::effects::ChooseObjectsEffect>()?;
            (choose.filter.card_types == [CardType::Creature]).then_some(NORMAL)
        }
        [K::ForPlayersEffect, K::DiscardEffect] => Some(REPEAT),
        [
            K::TargetOnlyEffect,
            K::ConditionalEffect,
            K::MayEffect,
            K::DestroyEffect,
        ] => Some(NORMAL),
        [K::MayEffect, K::SearchLibraryEffect] => Some(NORMAL),
        [
            K::LookAtTopCardsEffect,
            K::RevealTaggedEffect,
            K::TagMatchingObjectsEffect,
            K::ForEachTaggedEffect,
            K::MoveToZoneEffect,
            K::PutTaggedRemainderOnLibraryBottomEffect,
        ] => Some(Policy {
            mode: Mode::Random(Some(20)),
            ..NORMAL
        }),
        [
            K::LookAtTopCardsEffect,
            K::RevealTaggedEffect,
            K::ForEachTaggedEffect,
            K::ConditionalEffect,
            K::MoveToZoneEffect,
            K::MoveToZoneEffect,
        ] => Some(Policy {
            mode: Mode::Random(None),
            ..NORMAL
        }),
        [K::ForPlayersEffect, K::MillEffect] => Some(Policy {
            mode: Mode::Random(Some(30)),
            ..NORMAL
        }),
        [K::CantEffect] => Some(REPEAT),
        [K::DiscardHandEffect] => Some(Policy {
            require: SmallHand,
            low: true,
            ..NORMAL
        }),
        [K::DestroyEffect] => early(Enemy),
        [K::PutCountersEffect, K::DrawCardsEffect] => Some(REPEAT),
        [K::DealDamageEachEffect] => Some(late_random),
        [K::PutCountersEffect, ..] => match counter? {
            CounterType::Divinity => require(Colors([Color::Green, Color::White, Color::Blue])),
            CounterType::PlusOnePlusOne
                if kinds.len() == 1
                    && !first
                        .downcast_ref::<PutCountersEffect>()
                        .is_some_and(|p| p.distributed || p.target.is_all()) =>
            {
                require(Creature)
            }
            CounterType::MinusOneMinusOne => require(Enemy),
            CounterType::Named(v) if v.as_str() == "shadow" => early(Creature),
            _ => None,
        },
        [K::ExileEffect, K::MoveToZoneEffect] => {
            let target = first.target_selection_profile()?.spec;
            if matches!(target.base(),ChooseSpec::Object(f) if f.controller.is_some()) {
                Some(early_third)
            } else {
                require(Creature)
            }
        }
        [K::CantEffect, K::CantEffect] => Some(NORMAL),
        [K::UntapEffect] => {
            let untap = first.downcast_ref::<UntapEffect>()?;
            match untap.target.base() {
                ChooseSpec::All(f) if f.card_types.contains(&CardType::Creature) => {
                    require(Creature)
                }
                ChooseSpec::All(f) if f.card_types.is_empty() => Some(REPEAT),
                _ => None,
            }
        }
        [K::MayEffect, K::GainLifeEffect] => Some(REPEAT),
        [K::GainLifeEffect] => require(LargeHand),
        [K::DrawCardsEffect] => Some(NORMAL),
        _ => None,
    }
}
