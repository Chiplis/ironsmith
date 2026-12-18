// SPDX-License-Identifier: GPL-3.0-or-later
//! The AntiBuffedBy hint of ComputerUtil.castPermanentInMain1, and the
//! opposing-card branch of ComputerUtil.hasACardGivingHaste.
//!
//! Forge casts a permanent spell in our first main phase when a card on
//! the weakest opponent's battlefield names it in AntiBuffedBy: the card
//! is punished by our spell, or our creature profits from it, so the
//! attack that follows is better. The port reads the same relation from
//! the compiled abilities of each permanent that opponent controls:
//!
//! * A cast trigger for any player's or its opponents' spells (Straw
//!   Golem, Ogre Recluse, Drooling Ogre, Desecration Elemental, Ebon
//!   Drake, Blind Creeper) or an entry trigger for another object (Timid
//!   Drake, Wretched Anurid) whose unconditional instructions hurt the
//!   permanent or its controller: it sacrifices, taps or bounces itself,
//!   shrinks itself, hands itself to another player, sacrifices one of
//!   its controller's permanents or makes its controller lose life. The
//!   hint is the trigger's spell or object filter, every card without one.
//! * A static that lowers its own power for each object of a kind (Mogg
//!   Squad): that kind.
//! * A static of its own conditioned on no opponent controlling an object
//!   of a kind (Skittish Kavu, Kavu Runner): that kind.
//! * A grant of haste to every object of a kind, whoever controls it
//!   (Mass Hysteria, Concordant Crossroads, Heart Sliver, Reflex Sliver):
//!   that kind.
//! * A characteristic-defining power counting the cards in an opponent's
//!   hand (Adamaro, First to Desire): every card.
//!
//! hasACardGivingHaste(ai, true) also casts a creature without defender in
//! main 1 when any opponent controls a grant of haste to all creatures.
use super::*;
use ironsmith::{
    ChooseSpec, Effect, ObjectFilter, PlayerFilter, Value,
    ability::TriggeredAbility,
    effects::{
        LoseLifeEffect, ReturnToHandEffect, SacrificeTargetEffect, SequenceEffect, TapEffect,
        continuous::{ApplyContinuousEffect, RuntimeModification},
    },
    object::{AttachmentTarget, AuraAttachmentFilterRuntimeExt as _},
};
use ironsmith_core::{
    AnthemCountExpression, AnthemValue, AuraAttachmentFilter, SacrificePlayerEffect,
    StaticAbilityPayload as P, ValueComparisonOperator, trigger_model::TriggerKind,
    value_model::Condition,
};

// The kind of card an AntiBuffedBy hint names. None is every card.
type Hint = Option<ObjectFilter>;

/// castPermanentInMain1's AntiBuffedBy loop and the opposing branch of
/// hasACardGivingHaste for the card `o` that `p` holds.
pub(super) fn main1(g: &GameState, p: PlayerId, o: &Object) -> bool {
    let id = o.id;
    let foe = weakest(g, p).id;
    if foe != p
        && g.battlefield.iter().any(|&x| {
            g.current_controller(x) == Some(foe)
                && g.object(x).is_some_and(|holder| {
                    hints(holder)
                        .iter()
                        .any(|h| h.as_ref().is_none_or(|f| matches(g, x, f, id)))
                })
        })
    {
        return true;
    }
    o.is_creature()
        && !o.has_static_ability_id(Key::Defender)
        && g.battlefield.iter().any(|&x| {
            g.current_controller(x)
                .is_some_and(|c| g.are_opponents(p, c))
                && g.object(x).is_some_and(|holder| {
                    grants(holder).any(|(f, condition)| condition.is_none() && every_creature(f))
                })
        })
}

// The hints a permanent carries for its opponents' spells.
pub(super) fn hints(o: &Object) -> Vec<Hint> {
    let mut out = vec![];
    for a in o.abilities.iter() {
        match &a.kind {
            AbilityKind::Triggered(t) => out.extend(punished(t)),
            AbilityKind::Static(s) => {
                let Some(model) = s.compiled_model() else {
                    continue;
                };
                match &model.payload {
                    P::Anthem(anthem) if anthem.filter.is_none() => {
                        for v in [&anthem.power, &anthem.toughness] {
                            if let AnthemValue::PerCount {
                                multiplier,
                                count: AnthemCountExpression::MatchingFilter(f),
                            } = v
                                && *multiplier < 0
                                && f.controller.is_none()
                            {
                                out.push(Some(f.clone()));
                            }
                        }
                        out.extend(absent(anthem.condition.as_ref()));
                    }
                    P::GrantObjectAbilityForFilter(grant) => {
                        if grant.filter.source {
                            out.extend(absent(grant.condition.as_ref()));
                        } else if grant.condition.is_none()
                            && grant.filter.controller.is_none()
                            && haste(grant)
                        {
                            out.push(Some(grant.filter.clone()));
                        }
                    }
                    P::CharacteristicDefiningPt { power, .. }
                        if matches!(
                            power,
                            Value::MaxCardsInHand(PlayerFilter::Opponent)
                                | Value::CardsInHand(PlayerFilter::Opponent)
                        ) =>
                    {
                        out.push(None);
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    out
}

// "as long as no opponent controls a [kind]"
fn absent(condition: Option<&Condition>) -> Option<Hint> {
    match condition? {
        Condition::ValueComparison {
            left: Value::Count(f),
            operator: ValueComparisonOperator::Equal,
            right: Value::Fixed(0),
        } if f.controller == Some(PlayerFilter::Opponent) => Some(Some(f.clone())),
        _ => None,
    }
}

type Grant = ironsmith_core::GrantObjectAbilityForFilter<
    ironsmith::triggers::Trigger,
    Effect,
    ironsmith::costs::Cost,
    ironsmith::static_abilities::ThisSpellCostCondition,
>;

fn haste(grant: &Grant) -> bool {
    std::iter::once(&grant.ability)
        .chain(&grant.additional_abilities)
        .any(|m| matches!(&m.kind, ironsmith_core::AbilityKind::Static(k) if k.id() == Key::Haste))
}

fn grants(o: &Object) -> impl Iterator<Item = (&ObjectFilter, Option<&Condition>)> {
    o.abilities.iter().filter_map(|a| match &a.kind {
        AbilityKind::Static(s) => match &s.compiled_model()?.payload {
            P::GrantObjectAbilityForFilter(grant) if !grant.filter.source && haste(grant) => {
                Some((&grant.filter, grant.condition.as_ref()))
            }
            _ => None,
        },
        _ => None,
    })
}

// Forge's Affected$ Creature: every creature with no other qualifier.
fn every_creature(f: &ObjectFilter) -> bool {
    f.card_types == [CardType::Creature]
        && f.subtypes.is_empty()
        && f.controller.is_none()
        && f.colors.is_none()
        && !f.other
        && !f.source
}

// The hint of a cast or entry trigger that punishes the permanent's side.
fn punished(t: &TriggeredAbility) -> Option<Hint> {
    let model = t.trigger.compiled_model()?;
    let filter = match &model.kind {
        TriggerKind::SpellCast { filter, caster }
        | TriggerKind::SpellCastQualified { filter, caster, .. } => {
            if !matches!(
                caster,
                PlayerFilter::Any | PlayerFilter::Opponent | PlayerFilter::NotYou
            ) {
                return None;
            }
            filter.clone()
        }
        TriggerKind::ZoneChange(z)
            if !z.this && z.to == Some(Zone::Battlefield) && z.from.is_none() =>
        {
            Some(z.filter.clone()?)
        }
        _ => return None,
    };
    if t.intervening_if.is_some() {
        return None;
    }
    let mut effects = vec![];
    for e in t.effects.segments.iter().flat_map(|s| &s.default_effects) {
        flatten(e, &mut effects, 0);
    }
    effects.into_iter().any(hurts).then_some(filter)
}

fn flatten<'a>(e: &'a Effect, out: &mut Vec<&'a Effect>, depth: u8) {
    let e = cards::instruction(e);
    match e.downcast_ref::<SequenceEffect>() {
        Some(seq) if depth < 8 => seq.effects.iter().for_each(|x| flatten(x, out, depth + 1)),
        _ => out.push(e),
    }
}

fn source(spec: &ChooseSpec) -> bool {
    matches!(spec.base(), ChooseSpec::Source)
}

fn hurts(e: &Effect) -> bool {
    if let Some(x) = e.downcast_ref::<SacrificeTargetEffect>() {
        return source(&x.target);
    }
    if let Some(x) = e.downcast_ref::<SacrificePlayerEffect>() {
        return matches!(x.player, PlayerFilter::You);
    }
    if let Some(x) = e.downcast_ref::<TapEffect>() {
        return source(&x.target);
    }
    if let Some(x) = e.downcast_ref::<ReturnToHandEffect>() {
        return source(&x.spec);
    }
    if let Some(x) = e.downcast_ref::<LoseLifeEffect>() {
        return matches!(x.player.base(), ChooseSpec::Player(PlayerFilter::You));
    }
    if let Some(x) = e.downcast_ref::<ApplyContinuousEffect>() {
        return x.target_spec.as_ref().is_some_and(source)
            && x.runtime_modifications.iter().any(|m| match m {
                RuntimeModification::ChangeControllerToPlayer(_) => true,
                RuntimeModification::ModifyPowerToughness { power, toughness } => {
                    [power, toughness]
                        .iter()
                        .any(|v| matches!(v.unhinted(), Value::Fixed(n) if *n < 0))
                }
                _ => false,
            });
    }
    false
}

// The hint's filter for our card while it is still in hand, relative to
// the permanent that carries it, as Forge's isValid uses its controller.
fn matches(g: &GameState, holder: ObjectId, filter: &ObjectFilter, id: ObjectId) -> bool {
    let mut filter = filter.clone();
    filter.zone = None;
    filter.stack_kind = None;
    filter.other = false;
    let Some(controller) = g.current_controller(holder) else {
        return false;
    };
    let ctx = g.filter_context_for(controller, Some(holder));
    AuraAttachmentFilter::Object(filter).matches_target(AttachmentTarget::Object(id), &ctx, g)
}
