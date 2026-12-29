// SPDX-License-Identifier: GPL-3.0-or-later
//! Translate compiled resolution instructions to the questions Forge asks of
//! SpellAbilityAi. Effects in costs, grants and unrelated abilities are never
//! part of the resolving spell. See NOTICE.md.
use super::*;
#[path = "entrance.rs"]
pub(super) mod entrance;
#[path = "change_zone.rs"]
pub(super) mod change_zone;
#[path = "change_zone_all.rs"]
pub(super) mod change_zone_all;
#[path = "exchange.rs"]
mod exchange;
#[path = "source.rs"]
pub(super) mod source;
#[path = "pump.rs"]
mod pump;
#[path = "protect.rs"]
pub(super) mod protect;
#[path = "prevent.rs"]
pub(super) mod prevent;
#[path = "pump_all.rs"]
pub(super) mod pump_all;
#[path = "pump_logic.rs"]
pub(super) mod pump_logic;
#[path = "one_card.rs"]
pub(super) mod one_card;
#[path = "threat.rs"]
pub(super) mod threat;
#[path = "timing.rs"]
mod timing;
#[path = "destroy.rs"]
pub(super) mod destroy;
#[path = "damage.rs"]
mod damage;
#[path = "draw.rs"]
mod draw;
#[path = "tap.rs"]
mod tap;
#[path = "untap.rs"]
pub(super) mod untap;
#[path = "attach.rs"]
pub(super) mod attach;
#[path = "sacrifice.rs"]
pub(super) mod sacrifice;
#[path = "delayed.rs"]
pub(super) mod delayed;
pub(super) use damage::reflects;
#[cfg(test)]
pub(super) use damage::waits_for_end_step;
#[cfg(test)]
pub(super) use damage::logic::{monstrous, recognized as damage_logic};
use ironsmith::{
    ChooseSpec, Effect,
    effects::{DealDamageEffect, PutCountersEffect},
    effects::{EffectContext, helpers::resolve_objects_from_spec},
    object::CounterType,
    resolution::ResolutionProgram,
};
use ironsmith_core::effect_capabilities::EffectKind as K;

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Role {
    #[default]
    Other,
    Burn(i32),
    Destroy,
    Exile,
    Bounce,
    Steal,
    Counter,
    Discard,
    Drain,
    Mill,
    Tap,
    Shrink,
    Disrupt,
    Fight,
    Pump,
    Save,
    Untap,
    Draw,
    Life,
    Grow,
    Animate,
    Return,
    Token,
    Tutor,
    Dig,
    Ramp,
    Ritual,
    ExtraTurn,
    Fog,
    Copy,
    Donate,
    Win,
}

#[derive(Default, Clone, Debug)]
pub(super) struct Plan {
    pub primary: Role,
    pub(super) tribe: Option<tribe::Group>,
    pub(super) binary: Option<binary::Binary>,
    pub(super) piles: Option<piles::Piles>,
    pub announcement: simulation::Announcement,
    pub pay_x: Option<u32>,
    pub repeat_penalty: Option<i32>,
    pub generic: Option<generic::Policy>,
    pub discard: Option<ObjectId>,
    pub(super) sacrifice: Option<ObjectId>,
    pub(super) fighter_chooser: Option<PlayerId>,
    x_damage: bool,
    exchange_power: bool,
    prevention: Option<Box<ironsmith::prevention::DamageFilter>>,
    unpreventable: bool,
    pub(super) kind: Option<K>,
    pub(super) cipher: bool,
    pub(super) haunt: bool,
    pub(super) consult: Option<consult::Dig>,
    pub(super) reselect: Option<who::Reselect>,
    pub(super) self_transform: bool,
    pub(super) lost_keyword: Option<Key>,
    pub(super) suspect: Option<bool>,
    pub(super) skip_phase: bool,
    amount: Option<i32>,
    pub(super) boost: Option<(i32, i32)>,
    pub(super) doubles_power: bool,
    pub(super) berserk: bool,
    pub(super) grant: Option<Key>,
    counter: Option<CounterType>,
    movement: Option<counter_choice::Movement>,
    draws: bool,
    pub(super) strategy: special::Sequence,
    // The handler module that claimed this program, for decision tagging.
    pub(super) source: &'static str,
    self_mill: bool,
    self_loss: bool,
    temporary_control: bool,
    pub(super) forage: bool,
    airbend: bool,
    fight: bool,
    by_power: bool,
    each_player: bool,
    each_opponent: bool,
    tap_or_untap: bool,
    pub(super) blight: bool,
    pub(super) distributed_counters: bool,
    // DamageDealAi's divided allocation, recorded with its targets.
    pub(super) division: Vec<(Target, u32)>,
    pub(super) reorder_top: bool,
    pub(super) dig: Option<library::Dig>,
    pub(super) shuffle: bool,
    goad_ally: bool,
    pub prefer_player: Option<PlayerId>,
    pub targets: Vec<Role>,
    pub exile_target: Option<Box<ChooseSpec>>,
    pub mass: bool,
    affected: Option<Box<ChooseSpec>>,
    pub modes: Vec<Plan>,
    mode_range: Option<(usize, usize)>,
    mode_points: Vec<u32>,
    pub chosen: Vec<usize>,
}

// Continuous effects with a filter keep the filter separately from
// target_spec. A non-targeting anthem can still be a temporary pump.
fn boost(e: &Effect) -> Option<(i32, i32, bool)> {
    use ironsmith::Modification as M;
    use ironsmith::effects::continuous::{ApplyContinuousEffect, RuntimeModification as R};
    let stat = |value: Option<i64>| value.unwrap_or(0).clamp(-10_000, 10_000) as i32;
    if let Some((_, p, t, until_end)) = cards::boost(e) {
        return Some((stat(p), stat(t), until_end));
    }
    let x = e.downcast_ref::<ApplyContinuousEffect>()?;
    let (p, t) = match (&x.modification, x.runtime_modifications.as_slice()) {
        (Some(M::ModifyPowerToughness { power, toughness }), _) => (*power, *toughness),
        (Some(M::ModifyPowerToughnessValue { power, toughness }), _)
        | (_, [R::ModifyPowerToughness { power, toughness }]) => (
            stat(power.constant_integer()),
            stat(toughness.constant_integer()),
        ),
        _ => return None,
    };
    Some((p, t, x.until == ironsmith::Until::EndOfTurn))
}

fn role(e: &Effect) -> Role {
    use Role::*;
    match e.0.effect_kind() {
        K::DealDamageEffect => Burn(
            e.downcast_ref::<DealDamageEffect>()
                .and_then(|x| x.amount.constant_integer())
                .unwrap_or(0)
                .clamp(0, 10000) as i32,
        ),
        K::DealDamageEachEffect => Burn(
            e.downcast_ref::<ironsmith_core::DealDamageEachEffect>()
                .and_then(|x| x.amount.constant_integer())
                .unwrap_or(0)
                .clamp(0, 10000) as i32,
        ),
        K::DealDamageBySourcesEffect
        | K::DealDistributedDamageEffect
        | K::DealDamageToRecipientsEffect => Burn(0),
        K::CounterEffect | K::CounterAbilityEffect | K::WardCounterEffect => Counter,
        K::MoveToZoneEffect => match e
            .downcast_ref::<ironsmith::effects::MoveToZoneEffect>()
            .map(|m| m.zone)
        {
            Some(Zone::Battlefield) => Return,
            Some(Zone::Hand) => Bounce,
            Some(Zone::Exile) => Exile,
            Some(Zone::Graveyard) => Disrupt,
            Some(Zone::Library) => Bounce,
            _ => Other,
        },
        K::DestroyEffect | K::DestroyNoRegenerationEffect => Destroy,
        K::ExileEffect | K::ExileUntilEffect | K::ExileThenGrantPlayEffect => Exile,
        K::ReturnToHandEffect
        | K::MoveToLibraryNthFromTopEffect
        | K::ShuffleObjectsIntoLibraryEffect => Bounce,
        K::GainControlEffect | K::ControlPlayerEffect => Steal,
        K::ExchangeLifeTotalsEffect => Drain,
        K::SetLifeTotalEffect => Life,
        K::ExchangeControlEffect | K::ExchangeValuesEffect | K::ExchangeZonesEffect | K::AuraSwapEffect => Donate,
        K::FightEffect => Fight,
        K::LoseLifeEffect | K::PoisonCountersEffect | K::LoseTheGameEffect => Drain,
        K::DiscardEffect | K::DiscardHandEffect => Discard,
        K::LookAtHandEffect if e.downcast_ref::<ironsmith::effects::LookAtHandEffect>().is_some_and(|x|x.reveal) => Discard,
        K::SkipScheduledEffect if e.downcast_ref::<ironsmith::effects::SkipScheduledEffect>().is_some_and(|x|x.kind==ironsmith_core::ScheduledSkipKind::Turn) => Disrupt,
        K::EarthbendEffect => Animate,
        K::ForEachCounterKindPutOrRemoveEffect => Grow,
        K::RemoveUpToAnyCountersEffect => Disrupt,
        K::MillEffect | K::FatesealEffect | K::ExileTopOfLibraryEffect => Mill,
        K::TapEffect
        | K::DetainEffect
        | K::GoadEffect
        | K::SuspectEffect => Tap,
        // RemoveFromCombatAi never plays the effect voluntarily.
        K::RemoveFromCombatEffect => Other,
        K::SacrificePlayerEffect
        | K::SacrificeTargetEffect
        | K::EachPlayerSacrificesEffect
        | K::RemoveCountersEffect
        | K::RemoveUpToCountersEffect
        | K::SkipDrawStepEffect
        | K::SkipCombatPhasesEffect
        | K::SkipTurnEffect
        | K::ActivateManaAbilityOfEachLandEffect
        | K::EmptyManaPoolEffect
        | K::UnattachObjectsEffect => Disrupt,
        K::PutCountersEffect
            if e.downcast_ref::<PutCountersEffect>().is_some_and(|a| {
                matches!(a.counter_type,CounterType::MinusOneMinusOne|CounterType::Stun|CounterType::Finality)
            }) =>
        {
            Shrink
        }
        K::ModifyPowerToughnessAllEffect => {
            match e.downcast_ref::<ironsmith::effects::ModifyPowerToughnessAllEffect>() {
                Some(x)
                    if x.power.constant_integer().unwrap_or(0) < 0
                        || x.toughness.constant_integer().unwrap_or(0) < 0 =>
                {
                    Shrink
                }
                Some(x) if x.duration == ironsmith::Until::EndOfTurn => Pump,
                _ => Grow,
            }
        }
        K::ApplyContinuousEffect if e.downcast_ref::<ironsmith::effects::continuous::ApplyContinuousEffect>()
            .is_some_and(|x| matches!(x.modification, Some(ironsmith::Modification::ChangeControllerToEffectController))
                || x.runtime_modifications.iter().any(|m| matches!(m,ironsmith::effects::continuous::RuntimeModification::ChangeControllerToEffectController))) => Steal,
        K::ModifyPowerToughnessEffect | K::ApplyContinuousEffect | K::ModifyPowerToughnessForEachEffect =>
            match boost(e) {
                Some((p,t,_)) if p < 0 || t < 0 => Shrink,
                Some((_,_,true)) => Pump,
                Some(_) => Grow,
                None => Save,
            },
        K::RegenerateEffect
        | K::PreventDamageEffect
        | K::PreventNextTimeDamageEffect
        | K::PreventAllDamageToTargetEffect
        | K::PhaseOutEffect
        | K::HealDamageEffect
        | K::RedirectNextDamageToTargetEffect => Save,
        K::PreventAllCombatDamageEffect | K::PreventAllDamageEffect | K::EndCombatPhaseEffect => {
            Fog
        }
        K::UntapEffect | K::PhaseInEffect | K::ClearDamageEffect => Untap,
        K::DrawCardsEffect | K::DrawForEachTaggedMatchingEffect => Draw,
        K::GainLifeEffect
        | K::EnergyCountersEffect
        | K::ExperienceCountersEffect
        | K::TicketCountersEffect => Life,
        K::PutCountersEffect
        | K::DoubleCountersEffect
        | K::PutCounterOfChosenKindEffect
        | K::AdaptEffect
        | K::SupportEffect
        | K::BolsterEffect
        | K::BackupEffect
        | K::MonstrosityEffect
        | K::EvolveEffect
        | K::ProliferateEffect
        | K::ExploreEffect
        | K::ConniveEffect
        | K::AttachToEffect
        | K::AttachObjectsEffect
        | K::ReconfigureEffect
        | K::SetClassLevelEffect => Grow,
        K::SetBasePowerToughnessEffect
        | K::TransformEffect
        | K::MeldEffect
        | K::TurnFaceUpEffect => Animate,
        K::ReturnFromGraveyardToHandEffect
        | K::ReturnFromGraveyardOrExileToBattlefieldEffect
        | K::ReturnAllToBattlefieldEffect
        | K::PutOntoBattlefieldEffect
        | K::UnearthEffect => Return,
        K::CreateTokenEffect
        | K::CreateTokenCopyEffect
        | K::CreateLinkedFaceTokenEffect
        | K::PopulateEffect
        | K::AmassEffect
        | K::IncubateEffect
        | K::ManifestDreadEffect
        | K::ManifestObjectsEffect
        | K::ManifestTopCardOfLibraryEffect
        | K::CreateEmblemEffect => Token,
        K::SearchLibraryEffect | K::SearchLibrarySlotsEffect | K::LearnEffect => Tutor,
        K::ScryEffect
        | K::SurveilEffect
        | K::ReorderLibraryTopEffect
        | K::LookAtTopCardsEffect
        | K::InvestigateEffect
        | K::SetDayNightEffect
        | K::RollDieEffect
        | K::FlipCoinEffect
        | K::ShuffleLibraryEffect
        | K::EndTurnEffect
        | K::DiscoverEffect
        | K::CascadeEffect
        | K::LookAtHandEffect
        | K::RevealTopEffect
        | K::MayCastMatchingSpellWithoutPayingManaCostEffect
        | K::VentureIntoDungeonEffect
        | K::TakeInitiativeEffect
        | K::BecomeMonarchEffect
        | K::RingTemptsYouEffect
        | K::OpenAttractionEffect => Dig,
        K::AdditionalLandPlaysEffect | K::DoubleManaPoolEffect => Ramp,
        K::ExtraTurnEffect
        | K::ExtraTurnAfterNextTurnEffect
        | K::AdditionalPhasesEffect
        | K::AdditionalStepsEffect => ExtraTurn,
        K::CopySpellEffect
        | K::CopySpellForEachTargetEffect
        | K::CopyFromDefinitionEffect
        | K::ChooseNewTargetsEffect
        | K::RetargetStackObjectEffect => Copy,
        K::WinTheGameEffect => Win,
        _ if e.mana_production().is_some() => Ritual,
        _ => Other,
    }
}

impl Plan {
    pub(super) fn attack_loss(&self) -> i32 {
        if self.each_opponent && self.kind == Some(K::LoseLifeEffect) {
            self.amount.unwrap_or(0)
        } else {
            0
        }
    }
    pub(super) fn counter_exception(&self, profile: Profile) -> bool {
        matches!(self.primary, Role::Burn(_) | Role::Destroy | Role::Counter)
            || matches!(
                self.kind,
                Some(
                    K::LoseLifeEffect
                        | K::SacrificeTargetEffect
                        | K::SacrificePlayerEffect
                        | K::EachPlayerSacrificesEffect
                )
            )
            || profile != Profile::Cautious && matches!(self.primary, Role::Pump | Role::Shrink)
    }
    pub fn from_program(program: &ResolutionProgram) -> Self {
        let mut plan = Self {
            dig: library::Dig::inspect(program),
            repeat_penalty: process::penalty(program),
            generic: generic::inspect(program),
            ..Self::default()
        };
        for segment in &program.segments {
            for e in &segment.default_effects {
                plan.visit(e, 0)
            }
        }
        plan
    }
    fn visit(&mut self, e: &Effect, depth: u8) {
        if depth >= 32 {
            return;
        }
        let e = fight::instruction(e, &mut self.by_power);
        self.self_transform |= e
            .downcast_ref::<ironsmith::effects::TransformEffect>()
            .is_some_and(|change| matches!(change.target.base(), ChooseSpec::Source));
        self.cipher |= e.0.effect_kind() == K::CipherEffect;
        self.haunt |= e.0.effect_kind() == K::HauntExileEffect;
        self.skip_phase |= attribute::skip(e);
        if matches!(
            e.0.effect_kind(),
            K::SuspectEffect | K::ClearSuspectedEffect
        ) {
            self.suspect = Some(e.0.effect_kind() == K::SuspectEffect);
        }
        if let Some(effect) = e.downcast_ref::<ironsmith::effects::ReselectAttackTargetEffect>() {
            self.reselect = who::Reselect::inspect(effect);
        }
        if self.consult.is_none() {
            self.consult = consult::Dig::inspect(e);
        }
        self.exchange_power |= exchange::power(e);
        if let Some(m) = counter_choice::Movement::inspect(e) {
            self.movement = Some(m);
        }
        binary::inspect(e, &mut self.binary);
        if let Some(f) = source::inspect(e) {
            self.prevention = Some(Box::new(f.clone()));
        }
        self.unpreventable |= e
            .downcast_ref::<DealDamageEffect>()
            .is_some_and(|d| d.unpreventable);
        piles::inspect(e, &mut self.piles);
        if let Some(effect) =
            e.downcast_ref::<ironsmith::effects::continuous::ApplyContinuousEffect>()
            && let [
                ironsmith::effects::continuous::RuntimeModification::ModifyPowerToughness {
                    power,
                    toughness,
                },
            ] = effect.runtime_modifications.as_slice()
            && let ironsmith::Value::PowerOf(s) = power.unhinted()
            && matches!(s.base(), ChooseSpec::Tagged(_))
            && effect
                .target_spec
                .as_ref()
                .is_some_and(|target| target.base() == s.base())
            && toughness.constant_integer() == Some(0)
            && effect.until == ironsmith::Until::EndOfTurn
        {
            self.doubles_power = true;
        }
        if self.doubles_power && self.grant == Some(Key::Trample)
            && let Some(delayed) = e.downcast_ref::<ironsmith::effects::ScheduleDelayedTriggerEffect>()
            && delayed.effects.iter().any(|child| {
                let Some(branch)=cards::instruction(child).downcast_ref::<ironsmith::effects::ConditionalEffect>() else{return false};
                matches!(&branch.condition,ironsmith::ConditionExpr::TaggedObjectMatches(_,f) if f.attacked_this_turn)
                    && branch.if_true.iter().any(|effect|cards::instruction(effect).0.effect_kind()==K::DestroyEffect)
            }) {
            self.berserk = true;
            self.primary = Role::Pump;
            self.boost = Some((0,0));
        }
        self.forage |= e
            .downcast_ref::<ironsmith_core::EmitKeywordActionEffect>()
            .is_some_and(|x| x.action == ironsmith_core::KeywordActionKind::Forage);
        self.airbend |= e
            .downcast_ref::<ironsmith_core::EmitKeywordActionEffect>()
            .is_some_and(|x| x.action == ironsmith_core::KeywordActionKind::Airbend);
        self.reorder_top |= e.0.effect_kind() == K::ReorderLibraryTopEffect;
        self.shuffle |= e.0.effect_kind() == K::ShuffleLibraryEffect;
        self.fight |= e
            .downcast_ref::<ironsmith::effects::FightEffect>()
            .is_some_and(|x| {
                x.creature2.is_target()
                    && (x.creature1.is_target()
                        || matches!(x.creature1.base(), ChooseSpec::Tagged(_)))
            });
        self.by_power |= e.downcast_ref::<DealDamageEffect>().is_some_and(|d|
            matches!(d.amount.unhinted(),ironsmith::Value::PowerOf(spec) if spec.is_target() || matches!(spec.base(),ChooseSpec::Tagged(_)))
            && d.target.is_target());
        if let Some(m) = e.modal_effect_spec() {
            if !m.spree
                && m.allowed_mode_counts.is_empty()
                && m.conditional_mode_range.is_none()
                && m.announced_modes.is_none()
                && let (Some(min), Some(max)) = (
                    m.min_modes.constant_integer(),
                    m.max_modes.constant_integer(),
                )
                && min >= 0
                && max >= min
                && max > 0
            {
                self.mode_range = Some((min as usize, max as usize));
                if m.mode_point_costs.iter().any(|&cost| cost > 1) {
                    self.mode_points = m.mode_point_costs.to_vec();
                }
            }
            for mode in m.modes {
                let mut branch = Self::default();
                for child in &mode.effects {
                    branch.visit(child, depth + 1)
                }
                self.modes.push(branch);
            }
            return;
        }
        // Endure picks counters or a Spirit on resolution, so it has no
        // announced modes, but either outcome can justify the spell.
        if let Some(menu) = e.downcast_ref::<ironsmith::effects::ChooseModeEffect>()
            && menu.endure
        {
            self.mode_range = Some((1, 1));
            for mode in &menu.modes {
                let mut branch = Self::default();
                for child in &mode.effects {
                    branch.visit(child, depth + 1)
                }
                self.modes.push(branch);
            }
            return;
        }
        if let Some(each) = e.downcast_ref::<ironsmith::effects::ForPlayersEffect>() {
            self.each_opponent |= each.filter == ironsmith::PlayerFilter::Opponent;
            self.each_player |= each.filter == ironsmith::PlayerFilter::Any;
        }
        if let Some(tag) = e.downcast_ref::<ironsmith::effects::TagMatchingObjectsEffect>()
            && self.primary == Role::Other
            && tag.zone.is_none_or(|zone| zone == Zone::Battlefield)
        {
            self.affected = Some(Box::new(ChooseSpec::All(tag.filter.clone())));
        }
        self.distributed_counters |= e
            .downcast_ref::<PutCountersEffect>()
            .is_some_and(|x| x.distributed);
        self.blight |= e.downcast_ref::<PutCountersEffect>().is_some_and(|x| {
            x.completion_action == Some(ironsmith_core::KeywordActionKind::Blight)
        });
        let r = role(e);
        tribe::Group::inspect(&mut self.tribe, e, r);
        self.draws |= r == Role::Draw;
        self.strategy.observe(e, r);
        if self.strategy == special::Sequence::Exile
            && let Some(effect) = e.downcast_ref::<ironsmith::effects::ExileEffect>()
            && effect.spec.is_target()
        {
            self.exile_target = Some(Box::new(effect.spec.clone()));
        }
        if r != Role::Other && self.primary == Role::Other {
            self.primary = r;
            self.temporary_control = r == Role::Steal
                && (e
                    .downcast_ref::<ironsmith::effects::continuous::ApplyContinuousEffect>()
                    .is_some_and(|x| x.until == ironsmith::Until::EndOfTurn)
                    || e.downcast_ref::<ironsmith::effects::GainControlEffect>()
                        .is_some_and(|x| x.duration == ironsmith::Until::EndOfTurn));
            self.kind = Some(e.0.effect_kind());
            self.lost_keyword = debuff::lost(e);
            self.x_damage = e
                .downcast_ref::<DealDamageEffect>()
                .is_some_and(|damage| matches!(damage.amount, ironsmith::Value::X));
            self.self_loss = e
                .downcast_ref::<ironsmith::effects::LoseLifeEffect>()
                .is_some_and(|x| {
                    matches!(
                        x.player.base(),
                        ChooseSpec::Player(ironsmith::PlayerFilter::You)
                    )
                });
            if self.each_player
                && let Some(s) = e.downcast_ref::<ironsmith_core::SacrificePlayerEffect>()
                && (s.count.constant_integer().is_none()
                    || s.count.constant_integer().is_some_and(|n| n >= 1000))
            {
                self.mass = true;
                self.affected = Some(Box::new(ChooseSpec::All(s.filter.clone())));
            }
            self.self_mill = e
                .downcast_ref::<ironsmith::effects::MillEffect>()
                .is_some_and(|x| x.player == ironsmith::PlayerFilter::You);
            self.grant = e
                .downcast_ref::<ironsmith::effects::continuous::ApplyContinuousEffect>()
                .and_then(|x| match &x.modification {
                    Some(ironsmith::Modification::AddAbility(grant)) => Some(grant.id()),
                    Some(ironsmith::Modification::AddAbilityGeneric(a)) => match &a.kind {
                        AbilityKind::Static(s) => Some(s.id()),
                        _ => None,
                    },
                    _ => None,
                });
            self.counter = e
                .downcast_ref::<PutCountersEffect>()
                .map(|x| x.counter_type)
                .or_else(|| {
                    e.downcast_ref::<ironsmith_core::RemoveCountersEffect>()
                        .map(|x| x.counter_type)
                });
            self.counter = self
                .counter
                .or_else(|| {
                    e.downcast_ref::<ironsmith_core::DoubleCountersEffect>()
                        .and_then(|x| x.counter_type)
                })
                .or_else(|| {
                    e.downcast_ref::<ironsmith::effects::ForEachCounterKindPutOrRemoveEffect>()
                        .and_then(|x| x.fixed_counter_type)
                });
            self.boost = boost(e).map(|(p, t, _)| (p, t));
            if let Some(x) =
                e.downcast_ref::<ironsmith::effects::continuous::ApplyContinuousEffect>()
                && let ironsmith::continuous::EffectTarget::Filter(filter) = &x.target
                && x.target_spec.is_none()
            {
                self.mass = true;
                self.affected = Some(Box::new(ChooseSpec::All(filter.clone())));
            }
            if let Some(all) = e.downcast_ref::<ironsmith::effects::ModifyPowerToughnessAllEffect>()
            {
                let stat = |x: Option<i64>| x.unwrap_or_default().clamp(-10000, 10000) as i32;
                self.boost = Some((
                    stat(all.power.constant_integer()),
                    stat(all.toughness.constant_integer()),
                ));
                self.affected = Some(Box::new(ChooseSpec::All(all.filter.clone())));
            }
            use ironsmith::effects::{
                DiscardEffect, DrawCardsEffect, GainLifeEffect, LoseLifeEffect, MillEffect,
            };
            self.amount = match e.0.effect_kind() {
                K::DrawCardsEffect => e
                    .downcast_ref::<DrawCardsEffect>()
                    .and_then(|x| x.count.constant_integer()),
                K::PutCountersEffect => e
                    .downcast_ref::<PutCountersEffect>()
                    .and_then(|x| x.amount.constant_integer()),
                K::MillEffect => e
                    .downcast_ref::<MillEffect>()
                    .and_then(|x| x.count.constant_integer()),
                K::DiscardEffect => e
                    .downcast_ref::<DiscardEffect>()
                    .and_then(|x| x.count.constant_integer()),
                K::SetLifeTotalEffect => e
                    .downcast_ref::<ironsmith::effects::life::SetLifeTotalEffect>()
                    .and_then(|x| x.amount.constant_integer()),
                K::GainLifeEffect => e
                    .downcast_ref::<GainLifeEffect>()
                    .and_then(|x| x.amount.constant_integer()),
                K::LoseLifeEffect => e
                    .downcast_ref::<LoseLifeEffect>()
                    .and_then(|x| x.amount.constant_integer()),
                _ => None,
            }
            .map(|n| n.clamp(0, 1_000_000) as i32);
        }
        // The compiler can first tag a filtered set, then tap that set.
        // The consumer has no target_selection_profile in this form.
        self.mass |= r == Role::Tap && self.affected.is_some();
        if let Some(profile) = e.target_selection_profile() {
            self.mass |= profile.spec.is_all();
            if profile.spec.is_target() {
                self.targets.push(r);
            }
        }
        // A board-wide action has no target prompt. Use the same filter as
        // resolution so one-sided and type-limited sweepers see the right board.
        if r.hostile() && self.affected.is_none() {
            let filter = match e.0.result_action_object_spec().map(ChooseSpec::base) {
                Some(ChooseSpec::All(filter)) => Some(filter),
                _ => e
                    .downcast_ref::<ironsmith_core::DealDamageEachEffect>()
                    .map(|e| &e.filter),
            };
            if let Some(filter) = filter {
                if r == Role::Destroy
                    && filter.card_types.contains(&CardType::Creature)
                    && let Some(ironsmith::Comparison::GreaterThanExpr(v)) = &filter.power
                    && matches!(v.as_ref(),ironsmith::Value::PowerOf(spec) if spec.is_target())
                {
                    self.strategy = special::Sequence::LargerCreatures;
                }
                self.mass = true;
                self.affected = Some(Box::new(ChooseSpec::All(filter.clone())));
            }
        }
        self.mass |= matches!(
            e.0.effect_kind(),
            K::EachPlayerSacrificesEffect
                | K::DealDamageEachEffect
                | K::ModifyPowerToughnessAllEffect
        );
        e.visit_child_effects(&mut |child| self.visit(child, depth + 1));
    }
    pub fn target(&self, g: &GameState, p: PlayerId, t: Target, index: usize) -> i32 {
        let role = self.at(index);
        if let Target::Object(id) = t {
            if self.kind == Some(K::GoadEffect) && self.goad_ally {
                return Role::Pump.target(g, p, t, index);
            }
            if let Some(counter) = self.counter {
                if self.kind == Some(K::RemoveCountersEffect) {
                    if g.counter_count(id, counter) == 0
                        || !g.can_have_counter_type_removed(id, counter)
                    {
                        return -100;
                    }
                } else if !g.can_have_counter_type_placed(id, counter) {
                    return -100;
                }
            }
            if self.grant.is_some() && role == Role::Save && !threatened(g, p, id) {
                return Role::Pump.target(g, p, t, index);
            }
        }
        role.target(g, p, t, index)
    }
    pub fn at(&self, index: usize) -> Role {
        let mut i = index;
        for &n in &self.chosen {
            if let Some(mode) = self.modes.get(n) {
                let count = mode.targets.len();
                if i < count {
                    return mode.at(i);
                }
                i -= count;
            }
        }
        self.targets
            .get(i)
            .copied()
            .filter(|r| *r != Role::Other)
            .unwrap_or(self.primary)
    }
    pub fn current(g: &GameState, id: ObjectId, memory: &Memory) -> Self {
        let object = g.object(id);
        if let Some((source, plan)) = &memory.intent
            && *source == object.map_or(id, |o| o.stable_id.object_id())
        {
            return plan.clone();
        }
        if let Some(entry) = g
            .stack
            .iter()
            .rev()
            .find(|s| s.ability_id == Some(id) || s.object_id == id)
            && let Some(program) = entry
                .ability_effects
                .as_ref()
                .or_else(|| object?.spell_effect.as_deref())
        {
            let mut plan = Self::from_program(program);
            plan.chosen = entry.chosen_modes.clone().unwrap_or_default();
            return plan;
        }
        let Some(o) = object else {
            return Self::default();
        };
        if o.zone == Zone::Battlefield {
            if let Some(t) = o.abilities.iter().find_map(|a| match &a.kind {
                AbilityKind::Triggered(t) => Some(t),
                _ => None,
            }) {
                return Self::from_program(&t.effects);
            }
        }
        o.spell_effect
            .as_ref()
            .map(|program| Self::from_program(program))
            .unwrap_or_default()
    }
}

pub(super) fn fighting(g: &GameState, id: ObjectId) -> bool {
    g.combat.as_ref().is_some_and(|c| {
        c.attackers.iter().any(|a| a.creature == id)
            || c.blockers.values().any(|bs| bs.contains(&id))
    })
}
fn threatened(g: &GameState, _p: PlayerId, id: ObjectId) -> bool {
    threat::on_board(g, id, Role::Other)
}

impl Role {
    pub fn hostile(self) -> bool {
        use Role::*;
        matches!(
            self,
            Burn(_)
                | Destroy
                | Exile
                | Bounce
                | Steal
                | Counter
                | Discard
                | Drain
                | Mill
                | Tap
                | Shrink
                | Disrupt
        )
    }
    pub fn target(self, g: &GameState, p: PlayerId, t: Target, index: usize) -> i32 {
        use Role::*;
        let hostile =
            self.hostile() || (self == Fight && index > 0) || (self == Donate && index > 0);
        match t {
            Target::Player(who) => {
                let player = &g.players[who.index()];
                if g.are_opponents(p, who) != hostile {
                    return -5000;
                }
                match self {
                    Burn(n) if n > 0 && n >= player.life => 40000,
                    Burn(n) if n > 0 && player.life.saturating_sub(n) < 5 => 30000,
                    Burn(_) => 45,
                    Discard if !player.hand.is_empty() => 230 + player.hand.len().min(200) as i32,
                    Drain if g.players.len() > 2 => 230 - player.life.clamp(0, 200),
                    Discard if player.hand.is_empty() => -100,
                    Draw if player.library.is_empty() => -5000,
                    Mill if player.library.len() < 4 => 5000,
                    Mill => 230 - player.library.len().min(200) as i32,
                    _ => 230,
                }
            }
            Target::Object(id) => {
                if let Some(s) = g
                    .stack
                    .iter()
                    .find(|s| s.ability_id.unwrap_or(s.object_id) == id)
                {
                    if self == Copy {
                        return if s.controller == p { 350 } else { 200 };
                    }
                    return if !g.are_opponents(p, s.controller) {
                        -5000
                    } else {
                        500 + g.object(id).map_or(0, mana_value)
                    };
                }
                let Some(o) = g.object(id) else { return -5000 };
                let ours = !g.are_opponents(p, g.controller_of(o));
                let v = value(g, p, id).max(1);
                if self == Bounce && ours && threatened(g, p, id) {
                    return v + 400;
                }
                if self == Bounce && ours {
                    return change_zone::unpreferred(g, id, v);
                }
                if ours == hostile {
                    return -3000 - v;
                }
                if !g.battlefield.contains(&id) {
                    return v;
                }
                match self {
                    Destroy if o.is_creature() && body(g, id).protected => -300,
                    Burn(n) if o.is_creature() => {
                        let b = body(g, id);
                        if b.protected || (n > 0 && b.life > n) {
                            -100
                        } else {
                            v
                        }
                    }
                    Tap if g.is_tapped(id) => -100,
                    Untap if !g.is_tapped(id) => -100,
                    Save if threatened(g, p, id) => v + 500,
                    Save | Pump if fighting(g, id) => v + 300,
                    Save if !threatened(g, p, id) => -100,
                    Grow if o.is_creature() => v + if !g.is_tapped(id) { 30 } else { 0 },
                    Donate if ours => 500 - v,
                    _ => v,
                }
            }
        }
    }
}

// Standalone instructions have their own Forge handlers. For a compound
// program, defer to the strategy for the consuming effect (a color, type
// or named card is often an input to that effect).
fn standalone(
    g: &GameState,
    p: PlayerId,
    program: &ResolutionProgram,
    memory: &mut Memory,
) -> Option<bool> {
    let [segment] = program.segments.as_slice() else {
        return None;
    };
    let [one] = segment.default_effects.as_slice() else {
        return None;
    };
    let e = cards::instruction(one);
    Some(match e.0.effect_kind(){
        K::ForEachObject if e.downcast_ref::<ironsmith_core::ForEachObject<Effect>>().is_some_and(|each|matches!(each.effects.as_slice(),[child] if cards::instruction(child).0.effect_kind()==K::RemoveCountersEffect))=>false,
        K::AscendEffect | K::ChoosePlayerEffect | K::ClashEffect | K::ReverseTurnOrderEffect
        | K::RingTemptsYouEffect | K::ReorderGraveyardEffect
        | K::CreateCardsEffect | K::VillainousChoiceEffect | K::RevealTopEffect => true,
        K::ChooseColorEffect | K::ChooseCardTypeEffect | K::ChooseCreatureTypeEffect
        | K::ChooseLandTypeEffect | K::ChooseNumberEffect | K::ChooseCardNameEffect
        | K::DrawTheGameEffect | K::EndCombatPhaseEffect => false,
        K::RollPlanarDieEffect => planar::willing(g,p,memory),
        // A bare PutCounter defined on a player supplies no card to the
        // Java handler. Triggered and compound gains still resolve normally.
        K::EnergyCountersEffect | K::ExperienceCountersEffect | K::TicketCountersEffect =>false,
        K::PlayerCountersEffect=>true,
        K::OpenAttractionEffect=>g.attraction_deck(p).is_some_and(|d|!d.is_empty()),
        K::RestartGameEffect=>forecast::Forecast::new(g,p).lethal(memory,&[]),
        K::RegenerateEffect if e.target_selection_profile().is_some_and(|t|t.spec.is_all())=>true,
        K::ChooseObjectsEffect=>true,
        K::MoveToZoneEffect if e.downcast_ref::<ironsmith::effects::MoveToZoneEffect>()
            .is_some_and(|mv|mv.zone==Zone::Hand && matches!(mv.target.base(),ChooseSpec::Object(f)|ChooseSpec::All(f) if f.zone==Some(Zone::Library))) => true,
        _=>return None
    })
}

// Look through the compiler's grouping nodes, but never promote a
// subeffect following another action to the main spell handler.
fn leading_effect(program: &ResolutionProgram) -> Option<&Effect> {
    fn first(e: &Effect, depth: u8) -> Option<&Effect> {
        if depth >= 32 {
            return None;
        }
        let e = cards::instruction(e);
        match e.0.effect_kind() {
            // Naming the affected set is not an action either.
            K::TargetOnlyEffect
            | K::TagTriggeringObjectEffect
            | K::TagMatchingObjectsEffect => None,
            K::ExecuteWithSourceEffect => first(
                &e.downcast_ref::<ironsmith::effects::ExecuteWithSourceEffect>()?
                    .effect,
                depth + 1,
            ),
            K::SequenceEffect => e
                .downcast_ref::<ironsmith::effects::SequenceEffect>()?
                .effects
                .iter()
                .find_map(|child| first(child, depth + 1)),
            _ => Some(e),
        }
    }
    program
        .segments
        .iter()
        .flat_map(|s| &s.default_effects)
        .find_map(|e| first(e, 0))
}

/// ComputerUtilCard.shouldPumpCard at instant speed, for small.rs.
pub(super) fn should_pump(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    unit: ObjectId,
    plan: &Plan,
    memory: &mut Memory,
) -> bool {
    timing::Timing { g, p, id, instant: true }.pump(memory, unit, plan)
}

// Record which handler claimed the program on its way out.
fn tag(source: &'static str, (score, mut plan): (i32, Plan)) -> (i32, Plan) {
    plan.source = source;
    (score, plan)
}

pub(super) fn program_score(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    instant: bool,
    activation: Option<&ironsmith::ability::ActivatedAbility>,
    memory: &mut Memory,
) -> (i32, Plan) {
    let mut plan = Plan::from_program(program);
    // Single-card logics: BeforeCombat, SurpriseBlock, PriorityOptionalCost, OwnMain2.
    if let Some(score) =
        one_card::score(g, p, id, program, instant, activation, &mut plan, memory)
    {
        return tag("one_card", (score, plan));
    }
    // BecomesBlockedAi, MustBlockAi, BranchCounter, RestartGameAi and VentureAi.
    if let Some(score) = small::score(g, p, id, program, activation, &mut plan, memory) {
        return tag("small", (score, plan));
    }
    // RollDiceAi's cost gate for activated rolls.
    if let Some(willing) = activation.and_then(|act| chance::roll_by_cost(g, p, act)) {
        return tag("chance", (if willing { 450 } else { 0 }, plan));
    }
    // DiscardAi with the DiscardUncastableAndExcess logic.
    if activation.is_none()
        && discard::Excess::read(program).is_some()
        && let Some(score) = discard::score(g, p, id, program, &mut plan, memory)
    {
        return tag("discard", (score, plan));
    }
    // SpecialAiLogic.doPongifyLogic, the Polymorph logic, and ChangeZoneAi's
    // SacAndUpgrade and SacAndRetFromGrave logics choose their own targets.
    if let Some(score) = pongify::score(g, p, id, program, &mut plan)
        .or_else(|| upgrade::score(g, p, id, program, activation, &mut plan))
    {
        return tag("pongify", (score, plan));
    }
    // ChangeZoneAllAi for graveyard, exile and hand origins.
    if let Some(score) = change_zone_all::score(g, p, id, program, activation, &mut plan, memory) {
        return tag("change_zone_all", (score, plan));
    }
    // SpecialAiLogic's Aristocrat logics for PumpAi and CountersPutAi.
    if let Some(act) = activation
        && let Some(willing) = aristocrat::activate(g, p, id, act, &mut plan, memory)
    {
        return tag("aristocrat", (if willing { 600 } else { 0 }, plan));
    }
    // PumpAi card logics (SwitchPT, Main1IfAble, PumpForTrample, SameName)
    // and the MoveCounter logic of CountersPutAi. Before pump.rs.
    if let Some(score) = pump_logic::score(g, p, id, program, activation, &mut plan, memory) {
        return tag("pump_logic", (score, plan));
    }
    // ProtectAi and ProtectAllAi, including the mass ProtectionAll veto.
    if let Some(score) = protect::score(g, p, id, program, activation, &mut plan, memory) {
        return tag("protect", (score, plan));
    }
    // DamagePreventAi, RegenerateAi and PhasesAi (Role::Save).
    if let Some(score) = prevent::score(g, p, id, program, activation, &mut plan, memory) {
        return tag("prevent", (score, plan));
    }
    // DelayedTriggerAi and ImmediateTriggerAi.
    if let Some(score) = delayed::score(g, p, id, program, activation, &mut plan, memory) {
        return tag("delayed", (score, plan));
    }
    // PlayAi: play a card exiled with the source.
    if let Some(score) = play::score(g, p, id, program, activation) {
        return tag("play", (score, plan));
    }
    // CountersPutAllAi, the charge counter logics and EndureAi.
    if let Some(score) = counters_all::score(g, p, id, program, activation, &mut plan, memory)
        .or_else(|| activation.and_then(|act| charge::best_cmc_activation(g, p, id, act, memory)))
        .or_else(|| activation.and_then(|act| endure::activate(g, p, id, act, &mut plan, memory)))
    {
        return tag("counters_all", (score, plan));
    }
    // SacrificeAi, SacrificeAllAi and DestroyAllAi's RaidingParty.
    if let Some(score) = sacrifice::score(g, p, id, program, &mut plan) {
        return tag("sacrifice", (score, plan));
    }
    // UntapAi, UntapAllAi and RemoveFromCombatAi.
    if let Some(score) = untap::score(g, p, id, program, activation, &mut plan, memory) {
        return tag("untap", (score, plan));
    }
    // DamageDealAi card logics (XLifeDrain, ProcRaid, Triskelion, ...).
    if let Some(score) =
        damage::logic::score(g, p, id, program, activation, &mut plan, memory)
    {
        return tag("damage_logic", (score, plan));
    }
    // EffectAi: restrictions, replacements and emblems from Effect$ scripts.
    if let Some(score) = effect::score(g, p, id, program, instant, activation, &mut plan, memory) {
        return tag("effect", (score, plan));
    }
    if tokens::manifests_from_hand(program) {
        return tag("tokens", (
            tokens::manifest_from_hand(g, p, activation, instant, memory),
            plan,
        ));
    }
    // CopyPermanentAi and targeted CloneAi.
    if let Some(score) = copy::score(g, p, id, program, &mut plan) {
        return tag("copy", (score, plan));
    }
    if let Some(score) = activation
        .and_then(|act| counter_choice::activation(g, p, id, act, &mut plan, memory))
    {
        return tag("counter_choice", (score, plan));
    }
    // ManaAi: rituals, counter batteries and ActivateOnce mana abilities.
    if (plan.primary == Role::Ritual || activation.is_some_and(|a| ritual::considered(g, id, a)))
        && let Some(score) = ritual::spell(g, p, id, program, activation, &mut plan, memory)
    {
        return tag("ritual", (score, plan));
    }
    if plan.kind == Some(K::RetargetStackObjectEffect) {
        return tag("magnet", (
            magnet::score(g, p, id, program, activation, &mut plan),
            plan,
        ));
    }
    // PumpAllAi: mass pumps and curses.
    if let Some(score) = pump_all::score(g, p, id, program, instant, activation, &mut plan, memory)
    {
        return tag("pump_all", (score, plan));
    }
    if let Some(score) =
        change_zone::score(g, p, id, program, instant, activation, &mut plan, memory)
    {
        return tag("change_zone", (score, plan));
    }
    // RepeatAi.MaxXAtOppEOT: a repeated mill until a creature card, before
    // DigUntilAi claims the same consultation.
    if let (Some(act), Some(first)) = (activation, leading_effect(program))
        && let Some(willing) = process::activate(g, p, id, act, first, &mut plan, memory)
    {
        return tag("process", (if willing { 750 } else { 0 }, plan));
    }
    // ScryAi, SurveilAi and DigAi selections that library::Dig leaves alone.
    if let Some(score) = scry::score(g, p, id, program, instant, activation, &mut plan, memory) {
        return tag("scry", (score, plan));
    }
    if activation.is_none()
        && let Some(score) = draw::spell(g, p, id, program, &mut plan, memory)
    {
        return tag("draw", (score, plan));
    }
    if let Some(score) = life::score(g, p, id, program, instant, activation, &mut plan, memory) {
        return tag("life", (score, plan));
    }
    if let Some(score) = tap::score(g, p, id, program, activation, &mut plan, memory) {
        return tag("tap", (score, plan));
    }
    let leading = leading_effect(program);
    if let Some(change) = plan.reselect {
        if leading.is_some_and(|e| e.0.effect_kind() == K::ReselectAttackTargetEffect) {
            return tag("who", (0, plan));
        }
        if change == who::Reselect::Attacker
            && plan.kind == Some(K::PutCountersEffect)
            && activation.is_some()
        {
            return tag("who", (
                if change.willing(g, p, id, false) {
                    750
                } else {
                    0
                },
                plan,
            ));
        }
    }
    if let Some(act) = activation
        && let Some(score) = damage::activation(
            g,
            p,
            id,
            program,
            act,
            &timing::Timing {
                g,
                p,
                id,
                instant: true,
            },
            memory,
        )
    {
        return tag("damage", (score, plan));
    }
    if let Some(act) = activation
        && let Some(score) = (timing::Timing {
            g,
            p,
            id,
            instant: true,
        })
        .reusable(act, &mut plan, memory)
    {
        return tag("timing.reusable", (score, plan));
    }
    if let (Some(first), Some(act)) = (leading, activation)
        && let Some(willing) = exchange::activation(g, p, id, first, act, &mut plan, memory)
    {
        return tag("exchange", (if willing { 750 } else { 0 }, plan));
    }
    if let Some(score) = library::peek(g, p, id, program, &mut plan, memory) {
        return tag("library", (score, plan));
    }
    if let Some(dig) = leading.and_then(consult::Dig::inspect)
        && plan.targets.is_empty()
        && let Some(will) = dig.cast(g, p, activation.is_some(), memory)
    {
        return tag("consult", (if will { 450 } else { 0 }, plan));
    }
    if activation.is_some() && leading.is_some_and(|e| e.0.effect_kind() == K::AuraSwapEffect) {
        return tag("equipment", (
            if equipment::aura_swap(g, p, id, memory) {
                450
            } else {
                0
            },
            plan,
        ));
    }
    if let Some(value) = state::score(g, p, id, program, &mut plan, memory) {
        return tag("state", (value, plan));
    }
    if let Some(value) = attribute::score(g, p, id, program, &mut plan, memory) {
        return tag("attribute", (value, plan));
    }
    if let Some(willing) = activation.and_then(|act| level::willing(g, p, id, act, memory)) {
        return tag("level", (if willing { 450 } else { 0 }, plan));
    }
    if activation.is_some()
        && program
            .segments
            .iter()
            .flat_map(|s| &s.default_effects)
            .any(|e| cards::instruction(e).0.effect_kind() == K::MeldEffect)
    {
        return tag("merge", (if merge::meld(g, p, id) { 450 } else { 0 }, plan));
    }
    // AssignGroupAi designates each friend or foe at resolution.
    // The following effects are conditional on those designations.
    if program
        .segments
        .iter()
        .flat_map(|s| &s.default_effects)
        .next()
        .is_some_and(|e| cards::instruction(e).0.effect_kind() == K::ChooseFriendsOrFoesEffect)
    {
        return tag("assign_group", (450, plan));
    }
    if let Some(movement) = plan.movement {
        let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
            g,
            program,
            p,
            Some(id),
            None,
        );
        if reqs.iter().map(|r| r.min_targets).sum::<usize>() >= 2
            || (reqs.is_empty()
                && matches!(movement, counter_choice::Movement::TwoTargets)
                && plan.modes.is_empty())
        {
            return tag("counter_choice", (0, plan));
        }
        if let [req] = reqs.as_slice()
            && req.max_targets == Some(1)
            && !matches!(movement, counter_choice::Movement::TwoTargets)
        {
            let Some(target) =
                activation.and_then(|_| movement.target(g, p, id, &req.legal_targets, memory))
            else {
                return tag("counter_choice", (0, plan));
            };
            plan.announcement.targets = Some(vec![Target::Object(target)]);
            return tag("counter_choice", (520, plan));
        }
    }
    if let Some(f) = plan.prevention.as_deref() {
        return tag("source", (
            if source::willing(g, p, id, f) {
                1100
            } else {
                0
            },
            plan,
        ));
    }
    if activation.is_none()
        && plan.primary == Role::Discard
        && let Some(score) = discard::score(g, p, id, program, &mut plan, memory)
    {
        return tag("discard", (score, plan));
    }
    if let Some(willing) = balance::willing(g, p, program, memory) {
        return tag("balance", (if willing { 450 } else { 0 }, plan));
    }
    // ChooseCardAi.checkAiLogic for a recognized AILogic.
    if let Some(willing) = choose_card::willing(g, p, program, memory) {
        return tag("choose_card", (if willing { 450 } else { 0 }, plan));
    }
    if let Some(willing) = standalone(g, p, program, memory) {
        return tag("standalone", (if willing { 450 } else { 0 }, plan));
    }
    if let Some(score) = piles::score(g, p, &mut plan, memory) {
        return tag("piles", (score, plan));
    }
    if let Some(group) = plan.tribe {
        return tag("tribe", (if group.willing(g, p, memory) { 500 } else { 0 }, plan));
    }
    if plan.reorder_top {
        let willing = library::rearrange(g, p, id, program, activation, &mut plan, memory);
        return tag("library", (if willing { 500 } else { 0 }, plan));
    }
    if let Some(choice) = plan.binary {
        return tag("binary", (if choice.willing(g, p, id) { 500 } else { 0 }, plan));
    }
    if let Some(play) = bids::willing(g, p, id, program, &mut plan, memory) {
        return tag("bids", (if play { 500 } else { 0 }, plan));
    }
    if let Some(play) = voting::willing(g, p, id, program) {
        return tag("voting", (if play { 500 } else { 0 }, plan));
    }
    if let Some(act) = activation.filter(|act| nyx::matches(act)) {
        return tag("nyx", (
            if nyx::activate(g, p, id, act, memory) {
                590
            } else {
                0
            },
            plan,
        ));
    }
    if plan.kind == Some(K::PreventAllCombatDamageEffect) && plan.targets.is_empty() {
        return tag("fog", (
            if fog::use_now(g, p, id, memory) {
                900
            } else {
                0
            },
            plan,
        ));
    }
    if activation.is_some_and(barrens::matches) {
        return tag("barrens", (
            if barrens::activate(g, p, id, memory) {
                525
            } else {
                0
            },
            plan,
        ));
    }
    // Role::Animate: AnimateAi for an activated animation into a creature.
    if let Some(act) = activation
        && let Some(score) = animate::score(g, p, id, act, &mut plan, memory)
    {
        return tag("animate", (score, plan));
    }
    if activation.is_some_and(pending::vat_copy) {
        return tag("pending", (
            if pending::copy_now(g, p, id, memory) {
                540
            } else {
                0
            },
            plan,
        ));
    }
    if activation.is_some_and(energy::matches) {
        return tag("energy", (
            if energy::pump(g, p, id, memory) {
                900
            } else {
                0
            },
            plan,
        ));
    }
    if let Some(act) = activation
        && let Some(score) = charge::activate(g, p, id, act, &mut plan, memory)
    {
        return tag("charge", (score, plan));
    }
    if let Some(act) = activation
        && let Some(score) = survival::activate(g, p, act, &mut plan, memory)
            .or_else(|| survival::shapeshift(g, p, id, act, &mut plan, memory))
    {
        return tag("survival", (score, plan));
    }
    if let Some(act) = activation
        && act.is_loyalty_ability
        && let Some(score) = loyalty::score(g, p, id, act, &mut plan)
    {
        return tag("loyalty", (score, plan));
    }
    if let Some(first) = leading
        && let Some(willing) = process::willing(g, p, id, first, program, &mut plan, memory)
    {
        return tag("process", (if willing { 750 } else { 0 }, plan));
    }
    // A loyalty ability may override the ordinary EachDamage policy
    // with a lethal-damage check for a particular creature type.
    if let Some(first) = leading
        && let Some(score) =
            (timing::Timing { g, p, id, instant }).player_effect(first, program, &mut plan, memory)
    {
        return tag("timing.player_effect", (score, plan));
    }
    if let Some(first) = leading
        && let Some(score) =
            (timing::Timing { g, p, id, instant }).animate_all(first, program, memory)
    {
        return tag("timing.animate_all", (score, plan));
    }
    if let Some(act) = activation
        && plan.kind == Some(K::ProliferateEffect)
    {
        let cost = act
            .mana_cost
            .costs()
            .iter()
            .filter_map(|c| c.mana_cost_ref())
            .map(|m| m.mana_value().min(10000) as i32)
            .sum();
        return tag("proliferate", (
            if proliferate::willing(g, p, cost) {
                500
            } else {
                0
            },
            plan,
        ));
    }
    if let Some(act) = activation
        && let Some(score) = equipment::equip(g, p, id, act, &mut plan, memory)
            .or_else(|| equipment::reattach(g, p, id, act, &mut plan, memory))
            .or_else(|| land_removal::consider(g, p, id, act, &mut plan, memory))
    {
        return tag("equipment", (score, plan));
    }
    if let Some(score) = destroy::score(g, p, id, program, instant, activation, &mut plan, memory) {
        return tag("destroy", (score, plan));
    }
    // BlightAi.checkApiLogic.
    if let Some(score) = blight::score(g, p, id, program, &mut plan) {
        return tag("blight", (score, plan));
    }
    if plan.kind == Some(K::AmassEffect)
        && let Some(score) = tokens::amass(g, p, program, memory)
    {
        return tag("tokens", (score, plan));
    }
    if plan.kind == Some(K::CreateTokenEffect)
        && plan.modes.is_empty()
        && let Some(score) =
            tokens::score(g, p, id, program, activation, instant, &mut plan, memory)
    {
        return tag("tokens", (score, plan));
    }
    if !chain::accepts_drawback(g, p, plan.strategy) {
        return tag("chain", (0, plan));
    }
    if plan.strategy == special::Sequence::LargerCreatures {
        if g.stack.is_empty()
            && let Some(target) = special::smaller_target(g, p)
        {
            let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                g,
                program,
                p,
                Some(id),
                None,
            );
            if let [req] = reqs.as_slice()
                && req.legal_targets.contains(&Target::Object(target))
            {
                plan.announcement.targets = Some(vec![Target::Object(target)]);
                return tag("special", (800, plan));
            }
        }
        return tag("special", (0, plan));
    }
    if plan.strategy == special::Sequence::Replay {
        return tag("special", (
            if g.stack.is_empty() && special::replay(g, p, id, memory) {
                800
            } else {
                0
            },
            plan,
        ));
    }
    if plan.strategy == special::Sequence::MultipleChoice
        && let Some(max) = payable_x(g, p, id, 99, Some(memory))
    {
        let x = special::multiple_choice(g, p, max);
        plan.pay_x = Some(x);
        return tag("special", (if x > 0 && g.stack.is_empty() { 600 } else { 0 }, plan));
    }
    if plan.draws && plan.strategy == special::Sequence::Veil {
        return tag("special", (if special::protect(g, p) { 1100 } else { 0 }, plan));
    }
    if plan.each_player && plan.strategy == special::Sequence::NonbasicDamage {
        return tag("special", (
            if g.stack.is_empty() && special::price(g, p) {
                850
            } else {
                0
            },
            plan,
        ));
    }
    if let Some(accept) = plan.strategy.consider(g, p) {
        return tag("special", (if accept && g.stack.is_empty() { 800 } else { 0 }, plan));
    }
    // MillAi, for the mill shapes it recognizes, on the program and
    // activation actually being evaluated.
    if plan.kind == Some(K::MillEffect)
        && let Some(score) = mill::score(g, p, id, program, activation, &mut plan, memory)
    {
        return tag("mill", (score, plan));
    }
    if !plan.modes.is_empty() {
        // The compiler expresses TapOrUntap as an actual modal choice.
        // TapOrUntapAi checks for a hostile tap target without TapAi's
        // narrower phase restriction.
        if let [first, second] = plan.modes.as_mut_slice()
            && first.primary == Role::Tap
            && second.primary == Role::Untap
            && first.kind == Some(K::TapEffect)
            && second.kind == Some(K::UntapEffect)
        {
            // TapOrUntapAllAi declines an untargeted mass choice.
            if plan.targets.is_empty() && first.targets.is_empty() && second.targets.is_empty() {
                return tag("charm", (0, plan));
            }
            first.tap_or_untap = true;
        }
        // CharmAi accepts the first willing modes in the shuffled
        // list. For minimums greater than one, chooseMultipleOptionsAi
        // stops as soon as the minimum is satisfied.
        if let Some((min, max)) = plan.mode_range
            && !plan.modes.iter().any(|branch| branch.tap_or_untap)
        {
            let mut order = (0..plan.modes.len()).collect::<Vec<_>>();
            if max < order.len() {
                memory.shuffle_modes(&mut order);
            }
            // CharmAi tests each option once, even for repeatable modes.
            // Pawprint reverses that order and spends the point limit.
            if !plan.mode_points.is_empty() {
                order.reverse();
            }
            let mut spent = 0;
            let mut best = 0;
            for index in order {
                let branch = &mut plan.modes[index];
                let value = score(g, p, id, program, branch, Some(index), instant, memory);
                let cost = plan.mode_points.get(index).copied().unwrap_or(1).max(1) as usize;
                if value <= 0 || cost > max - spent {
                    continue;
                }
                spent += cost;
                if let Some(who) = branch.prefer_player {
                    plan.prefer_player = Some(who);
                }
                best = best.max(value);
                plan.chosen.push(index);
                if plan.chosen.len() == if min > 1 { min } else { max } {
                    break;
                }
            }
            if plan.chosen.len() < min || plan.chosen.is_empty() {
                plan.chosen.clear();
                return tag("charm", (0, plan));
            }
            plan.chosen.sort_unstable();
            plan.announcement.modes = Some(plan.chosen.clone());
            return tag("charm", (best, plan));
        }
        let best = plan
            .modes
            .iter_mut()
            .enumerate()
            .map(|(i, branch)| {
                (
                    score(g, p, id, program, branch, Some(i), instant, memory),
                    i,
                )
            })
            .max_by_key(|(s, _)| *s);
        if let Some((s, i)) = best {
            plan.prefer_player = plan.modes[i].prefer_player;
            plan.chosen.push(i);
            return tag("charm", (s, plan));
        }
    }
    tag(
        "spell",
        (
        score(g, p, id, program, &mut plan, None, instant, memory),
        plan,
    ))
}

fn score(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    plan: &mut Plan,
    mode: Option<usize>,
    instant: bool,
    memory: &mut Memory,
) -> i32 {
    use Role::*;
    let own = g.turn.active_player == p;
    let ending = !own && g.turn.step == Some(Step::End);
    let blocked = g.turn.step == Some(Step::DeclareBlockers);
    let responding = !g.stack.is_empty();
    let theirs = g
        .stack
        .last()
        .is_some_and(|s| g.are_opponents(p, s.controller));
    let r = plan.primary;
    let modes = mode.map(|i| [i]);
    let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
        g,
        program,
        p,
        Some(id),
        modes.as_ref().map(|v| v.as_slice()),
    );
    if let Some(key) = plan.lost_keyword
        && let [req] = reqs.as_slice()
    {
        let sorcery = g
            .object(id)
            .is_some_and(|o| o.card_types.contains(&CardType::Sorcery));
        if (!sorcery
            && (responding
                || !matches!(
                    g.turn.step,
                    Some(Step::DeclareAttackers | Step::DeclareBlockers)
                )))
            || matches!(
                g.turn.step,
                Some(Step::CombatDamage | Step::EndCombat | Step::End | Step::Cleanup)
            )
            || g.turn.phase == Phase::NextMain
        {
            return 0;
        }
        let mut choices = debuff::preferred(g, p, &req.legal_targets, key, memory);
        choices.truncate(req.max_targets.unwrap_or(usize::MAX));
        if choices.len() < req.min_targets.max(1) {
            return 0;
        }
        plan.announcement.targets = Some(choices);
        return 400;
    }
    // A delegated requirement is intentionally empty until its chooser
    // is bound. Arena decides which opponent can choose safely first.
    if plan.strategy == special::Sequence::Arena {
        let [ours, theirs] = reqs.as_slice() else {
            return 0;
        };
        if let Some((unit, chooser)) = fight::arena(g, p, id, &ours.legal_targets, &theirs.spec) {
            plan.announcement.targets = Some(vec![Target::Object(unit)]);
            plan.fighter_chooser = Some(chooser);
            return 750;
        }
        return 0;
    }
    if reqs
        .iter()
        .any(|r| r.min_targets > 0 && r.legal_targets.is_empty())
    {
        return 0;
    }
    // When a branch has no candidates the engine can omit its
    // requirement. That does not turn targeted removal into a sweeper.
    if mode.is_some() && !plan.targets.is_empty() && reqs.is_empty() {
        return 0;
    }
    // PumpAi.pumpTgtAI: keyword curses, -X/-X curses and the highest
    // power selections.
    if mode.is_none()
        && let [req] = reqs.as_slice()
        && req.chooser.is_none()
        && req.max_targets == Some(1)
        && let Some(value) =
            pump::targeted(g, p, id, program, plan, &req.legal_targets, instant, memory)
    {
        return value;
    }
    if r == Steal
        && matches!(
            plan.kind,
            Some(K::GainControlEffect | K::ApplyContinuousEffect)
        )
        && let [req] = reqs.as_slice()
        && req.chooser.is_none()
        && req
            .legal_targets
            .iter()
            .all(|t| matches!(t, Target::Object(_)))
    {
        if plan.temporary_control
            && (matches!(g.turn.phase, Phase::NextMain | Phase::Ending)
                || matches!(
                    g.turn.step,
                    Some(Step::DeclareBlockers | Step::CombatDamage | Step::EndCombat)
                ))
        {
            return 0;
        }
        let mut legal = req.legal_targets.clone();
        let mut picked = vec![];
        let maximum = req.max_targets.unwrap_or(legal.len());
        while picked.len() < maximum {
            let Some(target) = exchange::gain(g, p, &legal, memory) else {
                break;
            };
            picked.push(Target::Object(target));
            legal.retain(|t| !picked.contains(t));
        }
        let Some(&Target::Object(best)) = picked.first() else {
            return 0;
        };
        if picked.len() < req.min_targets {
            return 0;
        }
        plan.announcement.targets = Some(picked);
        return 900 + permanent(g, best);
    }
    if plan.kind == Some(K::ExchangeLifeTotalsEffect)
        && let [req] = reqs.as_slice()
        && req.max_targets == Some(1)
    {
        plan.announcement.targets = exchange::life(g, p, &req.legal_targets).map(|t| vec![t]);
        return if plan.announcement.targets.is_some() {
            700
        } else {
            0
        };
    }
    if (plan.kind == Some(K::ExchangeControlEffect) || plan.exchange_power)
        && let Some((give, take)) = match reqs.as_slice() {
            [a] if a.min_targets == 2 && a.max_targets == Some(2) => Some((a,a)),
            [a,b] if a.min_targets == 1 && b.min_targets == 1 => Some((a,b)),
            _ => None,
        }
        && give.chooser.is_none() && take.chooser.is_none()
        && give.legal_targets.iter().chain(&take.legal_targets)
            .all(|t|matches!(t,Target::Object(id) if !plan.exchange_power || g.calculated_card_types(*id).contains(&CardType::Creature)))
    {
        plan.announcement.targets = exchange::pair(g,p,&give.legal_targets,&take.legal_targets,plan.exchange_power,memory);
        return if plan.announcement.targets.is_some() { 750 } else { 0 };
    }
    if plan.kind == Some(K::EarthbendEffect) {
        let [req] = reqs.as_slice() else { return 0 };
        let Some(land) = earth::target(g, p, &req.legal_targets) else {
            return 0;
        };
        plan.announcement.targets = Some(vec![Target::Object(land)]);
        return 600;
    }
    if plan.kind == Some(K::DoubleCountersEffect) {
        if plan
            .counter
            .is_some_and(|k| k != CounterType::PlusOnePlusOne)
            && (!matches!(g.turn.phase, Phase::NextMain | Phase::Ending) || own && instant)
        {
            return 0;
        }
        if let [req] = reqs.as_slice() {
            let targets = counter_choice::multiply(
                g,
                p,
                plan.counter,
                &req.legal_targets,
                req.max_targets.unwrap_or(usize::MAX),
            );
            if targets.is_empty() || targets.len() < req.min_targets {
                return 0;
            }
            plan.announcement.targets = Some(targets);
            return 600;
        }
        let useful = g.battlefield.iter().copied().any(|i| {
            g.current_controller(i) == Some(p)
                && !g.is_phased_out(i)
                && match plan.counter {
                    Some(k) => g.counter_count(i, k) > 0 && g.can_have_counter_type_placed(i, k),
                    None => g.object(i).is_some_and(|o| {
                        o.counters.values().any(|&n| n > 0)
                            && !o
                                .counters
                                .iter()
                                .any(|(k, &n)| n > 0 && counter_choice::negative(g, i, k))
                    }),
                }
        });
        return if useful { 600 } else { 0 };
    }
    if matches!(
        plan.kind,
        Some(K::ForEachCounterKindPutOrRemoveEffect | K::RemoveUpToAnyCountersEffect)
    ) && let [req] = reqs.as_slice()
    {
        let remove = plan.kind == Some(K::RemoveUpToAnyCountersEffect);
        if remove && !matches!(g.turn.phase, Phase::NextMain | Phase::Ending) {
            return 0;
        }
        let Some(target) = counter_choice::adjust(g, p, plan.counter, &req.legal_targets, remove)
        else {
            return 0;
        };
        plan.announcement.targets = Some(vec![target]);
        return 600;
    }
    if plan.airbend {
        let [req] = reqs.as_slice() else { return 0 };
        let Some(target) = blink::airbend(g, p, &req.legal_targets) else {
            return 0;
        };
        plan.announcement.targets = Some(vec![target]);
        return 800;
    }
    if plan.strategy == special::Sequence::ConditionalDrain {
        let [req] = reqs.as_slice() else { return 0 };
        let Some(target) = backlash::damage(g, p, &req.legal_targets) else {
            return 0;
        };
        plan.announcement.targets = Some(vec![Target::Object(target)]);
        return 700;
    }
    if plan.strategy == special::Sequence::Blink
        && let [req] = reqs.as_slice()
    {
        if let Some(target) = blink::target(g, p, id, &req.legal_targets, memory) {
            plan.announcement.targets = Some(vec![Target::Object(target)]);
            return 720;
        }
        return 0;
    }
    // IronSmith omits a role with no legal objects. A two-creature
    // fight still requires both participants.
    if plan.fight && reqs.len() < 2 {
        return 0;
    }
    if plan.by_power
        && let [first, second] = reqs.as_slice()
        && first.max_targets == Some(2)
        && second.min_targets == 1
    {
        plan.announcement.targets = fight::band(
            g,
            p,
            &first.legal_targets,
            &second.legal_targets,
            plan.boost.unwrap_or_default().0,
            first.min_targets == 2,
        );
        return if plan.announcement.targets.is_some() {
            750
        } else {
            0
        };
    }
    if (plan.fight || plan.by_power)
        && let [first, second] = reqs.as_slice()
        && first.min_targets == 1
        && second.min_targets == 1
    {
        let bonus = if plan.counter == Some(CounterType::PlusOnePlusOne) {
            let n = plan.amount.unwrap_or(0);
            (n, n)
        } else {
            name_exceptions::fight_bonus(g, p, id, program, plan.boost.unwrap_or_default())
        };
        plan.announcement.targets = fight::pair(
            g,
            p,
            &first.legal_targets,
            &second.legal_targets,
            bonus,
            plan.by_power,
            memory,
        );
        return if plan.announcement.targets.is_some() {
            750
        } else {
            0
        };
    }
    if plan.strategy == special::Sequence::Scarab {
        let [req] = reqs.as_slice() else { return 0 };
        if let Some(Some(card)) = exile::choice(g, p, id, plan, Some(&req.legal_targets)) {
            plan.announcement.targets = Some(vec![Target::Object(card)]);
            return 700;
        }
        return 0;
    }
    if plan.strategy == special::Sequence::Donate {
        let [who, what] = reqs.as_slice() else {
            return 0;
        };
        plan.announcement.targets = donate::targets(g, p, &who.legal_targets, &what.legal_targets);
        return if plan.announcement.targets.is_some() {
            850
        } else {
            0
        };
    }
    if plan.kind == Some(K::CopySpellEffect) && !reqs.is_empty() {
        let Some(top) = g.stack.last() else { return 0 };
        let Some(card) = g
            .object(top.object_id)
            .filter(|_| !g.is_face_down(top.object_id))
        else {
            return 0;
        };
        let (chance, margin) = memory.profile.settings().copy_own;
        let roll = memory.percent_roll();
        let enough = g.object(id).is_some_and(|source| {
            source.zone != Zone::Battlefield && mana_value(card) >= mana_value(source) + margin
        });
        if (!theirs && !enough && roll >= chance)
            || top.ability_id.is_some()
            || reqs.len() != 1
            || !reqs[0]
                .legal_targets
                .contains(&Target::Object(top.object_id))
        {
            return 0;
        }
        // CopySpellAbilityAi tests a fresh copy of the top spell with
        // targets cleared. No other object on the stack is a substitute.
        let Some(effects) = card.spell_effect.as_deref() else {
            return 0;
        };
        let copy = Plan::from_program(effects);
        if matches!(
            copy.kind,
            Some(K::CopySpellEffect | K::CopySpellForEachTargetEffect)
        ) || copy.primary == Ritual
            || leading_effect(effects).is_some_and(reads_mana_spent)
            || (copy.mass
                && matches!(copy.primary, Destroy | Bounce | Exile | Tap)
                && (top.controller == p || top.targets.is_empty()))
        {
            return 0;
        }
        let legal = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
            g,
            effects,
            p,
            Some(top.object_id),
            top.chosen_modes.as_deref(),
        );
        if legal.iter().enumerate().any(|(i, req)| {
            req.min_targets > 0
                && !req
                    .legal_targets
                    .iter()
                    .any(|&t| copy.target(g, p, t, i) > 0)
        }) {
            return 0;
        }
        plan.announcement.targets = Some(vec![Target::Object(top.object_id)]);
        return 1100;
    }
    if responding && !theirs && !matches!(r, Copy | Ritual) {
        return 0;
    }
    let timing = timing::Timing { g, p, id, instant };
    if responding
        && (r == Pump || r == Save && plan.grant.is_some())
        && let [req] = reqs.as_slice()
        && req.chooser.is_none()
    {
        let mut saved: Vec<_> = req
            .legal_targets
            .iter()
            .filter_map(|target| {
                let Target::Object(unit) = *target else {
                    return None;
                };
                (g.current_controller(unit) == Some(p) && threat::saves(g, unit, plan))
                    .then_some(unit)
            })
            .collect();
        saved.sort_by_key(|&unit| std::cmp::Reverse(body(g, unit).value));
        saved.truncate(req.max_targets.unwrap_or(saved.len()));
        if saved.is_empty() || saved.len() < req.min_targets {
            return 0;
        }
        plan.announcement.targets = Some(saved.into_iter().map(Target::Object).collect());
        return 1100;
    }
    if r == Pump && !responding && !pump::size_x(g, p, id, program, plan, memory) {
        return 0;
    }
    // A keyword-only pump reaches the same shouldPumpCard combat checks.
    let keyword_trick = r == Save
        && plan.grant.is_some()
        && plan.boost.is_none()
        && g.turn.step == Some(Step::DeclareBlockers);
    if (r == Pump && plan.boost.is_some() || keyword_trick)
        && instant
        && !responding
        && !plan.mass
        && let [req] = reqs.as_slice()
        && req.chooser.is_none()
    {
        let mut best = None;
        for &target in &req.legal_targets {
            let Target::Object(unit) = target else {
                continue;
            };
            if g.current_controller(unit) != Some(p)
                || !g.calculated_card_types(unit).contains(&CardType::Creature)
            {
                continue;
            }
            let use_now = match g.turn.step {
                None if plan.berserk && own && g.turn.phase == Phase::FirstMain => {
                    timing.pump(memory, unit, plan)
                }
                Some(Step::BeginCombat) if own => timing.pump(memory, unit, plan),
                // PumpAi still evaluates each friendly candidate during
                // these windows, even when damage cannot improve yet.
                Some(Step::BeginCombat | Step::DeclareAttackers) => {
                    trick::consider(memory, plan, 0.0)
                }
                Some(Step::DeclareBlockers) => trick::after_blocks(g, p, unit, plan, memory),
                _ => false,
            };
            if use_now {
                let cost = body(g, unit).value;
                if best.is_none_or(|(v, _)| cost > v) {
                    best = Some((cost, target));
                }
            }
        }
        let Some((value, target)) = best else {
            return 0;
        };
        plan.announcement.targets = Some(vec![target]);
        return 1000 + value;
    }
    if let Some(score) = damage::targeted(g, p, id, program, plan, &reqs, mode, &timing, memory) {
        return score;
    }
    if plan.x_damage
        && let Some(x) = payable_x(g, p, id, 99, Some(memory))
    {
        if x == 0 {
            return 0;
        }
        let (chance, threshold) = memory.profile.settings().hold_x;
        if memory.percent_roll() < chance {
            // ComputerUtil.aiLifeInDanger asks the block controller and
            // then evaluates the remaining damage with the profile threshold.
            let in_danger = timing.in_danger(memory);
            let _after_blocks = memory.danger_threshold();
            let lethal = reqs.iter().flat_map(|req| &req.legal_targets).any(|t| {
                matches!(*t,Target::Player(op) if g.are_opponents(p,op) && g.can_lose_life(op)
                    && g.can_lose_game(op) && g.players[op.index()].life<=x as i32)
            });
            if x < threshold && g.turn.turn_number / 2 < threshold && !in_danger && !lethal {
                return 0;
            }
        }
        // The counterfactual chain check also runs for variable damage.
        // Keep X separate from the fixed damage of a supporting spell.
        if let [req] = reqs.as_slice() {
            let _ = timing.chain_damage(memory, &req.legal_targets, &mut 0);
        }
        plan.pay_x = Some(x);
        plan.primary = Burn(x as i32);
        if let Some(first) = plan.targets.first_mut() {
            *first = plan.primary
        }
    }
    let mut reserve = 0;
    if let Burn(n) = r
        && n > 0
        && !plan.mass
        && reqs.len() == 1
        && mode.is_none()
    {
        let bonus = timing.chain_damage(memory, &reqs[0].legal_targets, &mut reserve);
        if bonus > 0 {
            // The effective damage is used for both candidate filtering and the
            // subsequent target prompt, including when neither spell kills alone.
            plan.primary = Burn(n + bonus);
            if let Some(first) = plan.targets.first_mut() {
                *first = plan.primary;
            }
        }
    }
    if plan.kind == Some(K::SetLifeTotalEffect)
        && let Some(amount) = plan.amount
    {
        let me = &g.players[p.index()];
        let prefer_self = amount > me.life
            && g.can_gain_life(p)
            && (me.life <= 10 || !opponents(g, p).any(|q| q.life > amount));
        if !prefer_self {
            plan.primary = Drain;
            plan.targets.fill(Drain);
        }
    }
    let r = plan.primary;
    if plan.kind == Some(K::GoadEffect)
        && let [req] = reqs.as_slice()
    {
        let Some(ally) = timing.goad(memory, &req.legal_targets) else {
            return 0;
        };
        plan.goad_ally = ally;
        return 500;
    }
    if plan.each_player
        && let Burn(n) = r
    {
        let safe = !g.can_lose_life(p) || g.players[p.index()].life > n;
        let lethal = opponents(g, p).any(|who| who.life <= n && g.can_lose_life(who.id));
        return if safe && lethal { 40000 } else { 0 };
    }
    let zone_removal = matches!(r, Bounce | Exile)
        && !plan.mass
        && matches!(
            plan.kind,
            Some(
                K::ExileEffect
                    | K::ReturnToHandEffect
                    | K::MoveToZoneEffect
                    | K::MoveToLibraryNthFromTopEffect
                    | K::ShuffleObjectsIntoLibraryEffect
            )
        );
    if zone_removal
        && let [req] = reqs.as_slice()
        && req.chooser.is_none()
        && req.min_targets <= 1
        && let Some(target) = blink::combat_rescue(g, p, &req.legal_targets)
    {
        plan.announcement.targets = Some(vec![target]);
        return 1100;
    }
    let urgent = if let [req] = reqs.as_slice()
        && req.chooser.is_none()
    {
        combat::urgent_removal(g, p, r, &req.legal_targets, memory.profile)
    } else {
        None
    };
    let mut best = 0;
    let mut best_target = None;
    let mut excluded_dying = false;
    let wait_for_combat = zone_removal
        && own
        && matches!(
            g.turn.phase,
            Phase::Beginning | Phase::FirstMain | Phase::Combat
        )
        && !g.battlefield.iter().any(|&unit| {
            g.current_controller(unit) == Some(p)
                && !g.is_phased_out(unit)
                && g.calculated_card_types(unit).contains(&CardType::Creature)
        });
    for (i, req) in reqs.iter().enumerate() {
        if req.chooser.is_some() {
            continue;
        }
        let role = plan.at(i);
        let mut top = -1;
        for &target in &req.legal_targets {
            if let Some(urgent) = &urgent
                && let Target::Object(id) = target
                && g.current_controller(id)
                    .is_some_and(|who| g.are_opponents(p, who))
                && !urgent.contains(&id)
            {
                continue;
            }
            if matches!(role, Destroy | Burn(_))
                && let Target::Object(id) = target
                && g.battlefield.contains(&id)
                && threat::dying(g, id, memory.profile, role)
            {
                excluded_dying = true;
                continue;
            }
            let mut worth = plan.target(g, p, target, i);
            if zone_removal
                && role == r
                && let Target::Object(unit) = target
                && g.battlefield.contains(&unit)
                && g.current_controller(unit)
                    .is_some_and(|q| g.are_opponents(p, q))
            {
                if wait_for_combat
                    || g.turn.phase == Phase::Combat
                        && (g.combat.is_some() || g.turn_store.combat_phases_started_this_turn > 0)
                        && !fighting(g, unit)
                {
                    continue;
                }
                if role == Bounce
                    && plan.kind == Some(K::ReturnToHandEffect)
                    && let Some(obj) = g.object(unit)
                {
                    if obj.kind == ironsmith::object::ObjectKind::Token {
                        worth += 60;
                    } else if !obj.is_land()
                        && mana_value(obj) == 0
                        && !g.battlefield.iter().any(|&a| {
                            g.object(a).is_some_and(|o| {
                                o.aura_attach_filter.is_some()
                                    && o.attached_to
                                        == Some(ironsmith::object::AttachmentTarget::Object(unit))
                                    && g.are_opponents(p, g.controller_of(o))
                            })
                        })
                    {
                        continue;
                    }
                }
            }
            if worth > top {
                top = worth;
                if top > best {
                    best_target = Some(target);
                }
            }
        }
        if top < 0 && req.min_targets > 0 && role != Other {
            return 0;
        }
        best = best.max(top);
    }
    if (urgent.is_some()
        || (zone_removal || excluded_dying) && reqs.len() == 1 && reqs[0].max_targets == Some(1))
        && let Some(target) = best_target
    {
        plan.announcement.targets = Some(vec![target]);
    }
    if let Burn(dmg) = r
        && !plan.mass
        && reqs.len() == 1
        && dmg > 0
    {
        // DamageDealAi selects the weakest targetable opponent, breaking
        // ties in turn order. Target prompts may enumerate seats differently.
        let victim = opponents(g, p)
            .filter(|who| reqs[0].legal_targets.contains(&Target::Player(who.id)))
            .min_by_key(|who| who.life);
        if let Some(score) = timing.burn(memory, dmg, victim, best_target, plan) {
            if score > 0 {
                for _ in 0..reserve {
                    memory.percent_roll();
                }
            }
            if score > 0
                && plan.prefer_player.is_none()
                && let Some(x) = plan.pay_x
                && let Some(Target::Object(target)) = best_target
                && g.object(target).is_some_and(|o| o.is_creature())
            {
                plan.pay_x = Some(x.min(body(g, target).life.max(1) as u32))
            }
            return score;
        }
    }
    if best >= 40000 {
        return best;
    }
    if plan.mass && r.hostile() {
        let mut balance = 0i64;
        let mut only_creatures = true;
        let mut permanent_balance = 0i64;
        let mut danger = 0;
        let mut decisions = ironsmith::decision::SelectFirstDecisionMaker;
        let context = EffectContext::new(id, p, &mut decisions);
        let hits = match &plan.affected {
            Some(spec) => match resolve_objects_from_spec(g, spec, &context) {
                Ok(objects) => Some(objects),
                Err(_) => return 0,
            },
            None => None,
        };
        for &i in &g.battlefield {
            let Some(o) = g.object(i) else { continue };
            let creature = g.calculated_card_types(i).contains(&CardType::Creature);
            if !hits
                .as_ref()
                .map_or(creature, |objects| objects.contains(&i))
            {
                continue;
            }
            let b = body(g, i);
            if r == Shrink && plan.boost.is_some_and(|(_, t)| b.life > -t) {
                continue;
            }
            if r == Tap && g.is_tapped(i) {
                continue;
            }
            if (b.protected || b.shield) && matches!(r, Destroy | Burn(_)) {
                continue;
            }
            if matches!(r, Burn(n) if n > 0 && b.life > n) {
                continue;
            }
            only_creatures &= creature;
            if creature
                && g.are_opponents(p, g.controller_of(o))
                && !o.has_static_ability_id(Key::Defender)
                && timing.unblocked(i)
            {
                danger += b.damage();
            }
            let worth = if creature { b.value } else { permanent(g, i) };
            let sign = if g.are_opponents(p, g.controller_of(o)) {
                1
            } else {
                -1
            };
            balance += i64::from(worth) * sign;
            permanent_balance += i64::from(mana_value(o) + 1) * sign;
        }
        // DestroyAllAi and DamageAllAi require a meaningful gain, except
        // when delaying a wipe until main two would lose the game.
        let sacrifice = plan.kind == Some(K::SacrificePlayerEffect);
        if sacrifice && own && g.turn.phase == Phase::FirstMain {
            return 0;
        }
        let creature_wipe = only_creatures && (sacrifice || matches!(r, Destroy | Burn(_)));
        if r == Tap {
            let before = matches!(g.turn.phase, Phase::Beginning | Phase::FirstMain)
                || g.turn.step == Some(Step::BeginCombat);
            return if before && balance > 0 && (!own || timing.can_attack()) {
                500
            } else {
                0
            };
        }
        if matches!(r, Bounce | Exile) {
            // ChangeZoneAllAi evaluates both lists on the same scale. A
            // single affected noncreature changes the scale for everyone.
            if only_creatures
                && g.turn.step == Some(Step::DeclareBlockers)
                && g.are_opponents(p, g.turn.active_player)
                && permanent::incoming(g, p).1
            {
                return 1200;
            }
            if own && g.turn.phase == Phase::FirstMain {
                return 0;
            }
            let settings = memory.profile.settings();
            let (hand, elsewhere) = if only_creatures {
                settings.bounce
            } else {
                balance = permanent_balance;
                settings.bounce_noncreature
            };
            let threshold = if r == Bounce { hand } else { elsewhere };
            return if balance > threshold { 1200 } else { 0 };
        }
        let margin = match r {
            _ if creature_wipe => 200,
            _ => 0,
        };
        let emergency = r == Destroy
            && (g.turn.phase == Phase::NextMain || g.turn.phase == Phase::Ending)
            && danger >= g.players[p.index()].life;
        return if balance > margin || emergency {
            1200
        } else {
            0
        };
    }
    if let Some(score) = timing.specialized(
        memory,
        plan,
        best_target,
        !reqs.is_empty(),
        reqs.iter().any(|r| {
            r.legal_targets
                .iter()
                .any(|t| matches!(t, Target::Player(who) if g.are_opponents(p,*who)))
        }),
    ) {
        return score;
    }
    let player = &g.players[p.index()];
    let foe = weakest(g, p);
    match r {
        Win => 30000,
        Counter if theirs && best > 0 => 10000 + best,
        Counter => 0,
        Save | Pump if (blocked || theirs) && best > 0 => 1000 + best,
        Save | Pump => 0,
        Fog if !own && blocked && g.combat.as_ref().is_some_and(|c| !c.attackers.is_empty()) => 900,
        Fog => 0,
        Copy if responding && best > 0 => 1000 + best,
        Copy if reqs.is_empty() => 100,
        Copy => 0,
        Destroy | Bounce | Exile | Steal | Shrink | Burn(_) if !reqs.is_empty() && best <= 0 => 0,
        Burn(_) if instant && best <= 45 && !ending => 0,
        Burn(_) | Destroy | Bounce | Exile | Steal | Shrink => {
            if instant && !own && !ending && !theirs && g.turn.phase != Phase::Combat {
                return 0;
            }
            if instant && own && !responding && g.turn.phase != Phase::FirstMain && !blocked {
                return 0;
            }
            250 + best
        }
        Tap if !own && g.turn.step == Some(Step::BeginCombat) => 500 + best,
        Tap if !own => 0,
        Untap if best <= 0 && !reqs.is_empty() => 0,
        Discard if foe.hand.is_empty() => 0,
        Discard => 600,
        Draw if player.library.is_empty() => 0,
        Draw | Dig if instant && !ending => 0,
        Draw | Dig | Tutor => 450,
        ExtraTurn => 1100,
        Ritual => ritual::spell(g, p, id, program, None, plan, memory).unwrap_or(0),
        Ramp => 510,
        Token | Grow | Animate | Return => {
            if responding {
                0
            } else {
                300 + best
            }
        }
        Life if player.life < 6 => 600,
        _ if instant && !ending => 0,
        _ if responding => 0,
        _ => 100 + best,
    }
}

// CopySpellAbilityAi refuses a spell whose root ability has
// ConditionManaSpent, or whose host has AINoCopy: mana spent to cast the
// original isn't copied. Only the leading effect counts, so a spell that
// checks mana spent in a later clause (Seed Spark, Dryad's Caress) is still
// copied. The conditions are "if {G} was spent" style gates (Firespout,
// Dawnglow Infusion); AINoCopy is recognized as a root value of the total
// mana spent (Memory Deluge's X). A count of one kind of mana, such as
// Graven Lore's {S}, isn't refused. The instruction model has no value
// visitor, so the variant names are read as mana_order.rs does.
fn reads_mana_spent(effect: &Effect) -> bool {
    const READS: [&str; 4] = [
        "ManaSpentToCastThisSpell",
        "ManaSpentToCastThisSpellAtLeast",
        "ColoredManaSpentToCastThisSpellAtLeast",
        "SnowManaOfAnySpellColorSpentToCastThisSpell",
    ];
    format!("{effect:?}")
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .any(|word| READS.contains(&word))
}

// AttachAi distinguishes curses from beneficial attachments. The compiler
// keeps the enchant restriction and continuous grants on the permanent.
pub(super) fn aura_role(o: &Object) -> Role {
    if o.has_static_ability_id(Key::ControlAttachedPermanent) {
        return Role::Steal;
    }
    let features = cards::features(o);
    // Enchanted creature restrictions can be represented as static
    // abilities granted to the creature instead of rules on the Aura.
    let disabling = o.abilities.iter().any(|ability| {
        use ironsmith::effect::Restriction as R;
        let AbilityKind::Static(source) = &ability.kind else {
            return false;
        };
        let Some(grant) = source.granted_inline_ability() else {
            return false;
        };
        let AbilityKind::Static(effect) = &grant.kind else {
            return false;
        };
        let Some(ironsmith_core::StaticAbilityPayload::RuleRestriction {
            restriction,
            additional_restrictions,
            ..
        }) = effect.compiled_model().map(|s| &s.payload)
        else {
            return false;
        };
        std::iter::once(restriction)
            .chain(additional_restrictions)
            .any(|r| {
                matches!(
                    r,
                    R::Attack(_)
                        | R::Block(_)
                        | R::AttackOrBlock(_)
                        | R::AttackBlockOrCrew(_)
                        | R::Untap(_)
                        | R::ActivateAbilitiesOf(_)
                        | R::ActivateNonManaAbilitiesOf(_)
                )
            })
    });
    if disabling
        || o.has_static_ability_id(Key::RuleRestriction)
        || ["CantAttack", "CantBlock", "DoesntUntap"]
            .iter()
            .any(|name| features.contains_key(&format!("static.grants.{name}")))
        || ["power", "toughness"].iter().any(|axis| {
            features
                .get(&format!("static.Anthem.{axis}"))
                .is_some_and(|&n| n < 0.0)
        })
    {
        Role::Shrink
    } else {
        Role::Grow
    }
}

pub(super) fn cast(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    o: &Object,
    method: &ironsmith::CastingMethod,
    memory: &mut Memory,
) -> (i32, Plan) {
    let mv = mana_value(o);
    let instant = o.card_types.contains(&CardType::Instant);
    if memory.profile.settings().preserve_buyback
        && !method.is_alternative()
        && optional::preserve(g, p, id, o)
        && !(timing::Timing { g, p, id, instant }).in_danger(memory)
    {
        return tag("optional", (0, Plan::default()));
    }
    if merge::is_mutate(o, method) {
        let mut plan = Plan::default();
        let Some(target) = merge::mutate(g, p, o) else {
            return tag("merge", (0, plan));
        };
        plan.announcement.targets = Some(vec![Target::Object(target)]);
        return tag("merge", (200 + 20 * mv, plan));
    }
    if o.is_permanent() && permanent::duplicate(g, p, o) {
        return tag("permanent", (0, Plan::default()));
    }
    if let Some(aura) = &o.aura_attach_filter {
        let role = aura_role(o);
        let targets =
            ironsmith::game_loop::compute_legal_targets(g, &aura.target_spec(), p, Some(id));
        let mut plan = Plan {
            primary: role,
            ..Plan::default()
        };
        if backlash::reflected(o) {
            let Some(target) = backlash::aura(g, p, &targets) else {
                return tag("backlash", (0, plan));
            };
            plan.announcement.targets = Some(vec![Target::Object(target)]);
            return tag("backlash", (250 + body(g, target).value, plan));
        }
        let chosen = match attach::aura(g, p, o, role, &targets, memory) {
            Some(choice) => choice.map(|t| match t {
                Target::Object(x) => (value(g, p, x).max(1), t),
                Target::Player(_) => (230, t),
            }),
            None => targets
                .into_iter()
                .map(|t| (role.target(g, p, t, 0), t))
                .min_by_key(|&(v, _)| std::cmp::Reverse(v)),
        };
        let Some((best, target)) = chosen else {
            return tag("attach", (0, plan));
        };
        let flash = o.has_static_ability_id(Key::Flash)
            || !g.stack.is_empty()
            || g.turn.active_player != p
            || !matches!(g.turn.phase, Phase::FirstMain | Phase::NextMain);
        if best <= 0
            || (flash
                && role == Role::Grow
                && matches!(target,Target::Object(x) if !timing::flash_aura(g,p,o,x,memory)))
        {
            return tag("attach", (0, plan));
        }
        plan.announcement.targets = Some(vec![target]);
        return tag("attach", (250 + best, plan));
    }
    if o.is_permanent() {
        let (before_combat, combat_bonus) = permanent::combat_timing(g, p, o);
        let before = g.turn.phase == Phase::FirstMain;
        if !o.is_creature()
            && (!g.stack.is_empty()
                || (g.turn.active_player != p
                    && !matches!(g.turn.step, Some(Step::End | Step::DeclareAttackers))))
        {
            return tag("permanent", (0, Plan::default()));
        }
        let flash = o.is_creature()
            && (o.has_static_ability_id(Key::Flash)
                || g.turn.active_player != p
                || !g.stack.is_empty()
                || !matches!(g.turn.phase, Phase::FirstMain | Phase::NextMain));
        let gate = permanent::phase(g, p, id, o, method, memory);
        if gate == Some(false)
            || gate.is_none()
                && o.is_creature()
                && !permanent::creature(g, p, id, o, before_combat, memory)
        {
            return tag("permanent", (0, Plan::default()));
        }
        let Some(pay_x) = permanent::api(g, p, id, o, method) else {
            return tag("permanent", (0, Plan::default()));
        };
        let defer = gate.is_none()
            && !flash
            && before
            && (mv > 0 || o.mana_cost.as_ref().is_some_and(|m| m.has_x()))
            && !before_combat
            && g.players[p.index()].mana_pool.total() == 0;
        return tag("permanent", (
            if defer {
                0
            } else {
                200 + 20 * mv + if combat_bonus { 300 } else { 0 }
            },
            Plan {
                pay_x,
                ..Plan::default()
            },
        ));
    }
    let Some(program) = &o.spell_effect else {
        return tag("spell", (if instant { 0 } else { 100 + mv }, Plan::default()));
    };
    if !costs::spell(g, p, id, o, program, memory) {
        return tag("costs", (0, Plan::default()));
    }
    let (mut score, plan) = program_score(g, p, id, program, instant, None, memory);
    // An alternate cost exiling another card from hand and paying life
    // trades an extra card for tempo. Infer the MinCMC.3 strategy from
    // those costs rather than the identity of the spell.
    if plan.primary == Role::Counter
        && mv >= 5
        && o.alternative_casts.iter().any(|a| {
            let costs = [a.total_cost(), a.additional_cost()];
            let life = costs
                .iter()
                .flatten()
                .any(|c| c.costs().iter().any(|x| x.life_amount().is_some()));
            let exile = costs
                .iter()
                .flatten()
                .any(|c| c.costs().iter().any(|x| x.is_exile_from_hand()));
            life && exile
        })
        && (g
            .stack
            .last()
            .and_then(|s| g.object(s.object_id))
            .is_some_and(|o| mana_value(o) < 3)
            || !special::pitch(g, p, id, method.is_alternative()))
    {
        score = 0
    }
    (if score > 0 { score + mv } else { 0 }, plan)
}
