// SPDX-License-Identifier: GPL-3.0-or-later
//! ComputerUtil.getCardPreference and chooseSacrificeType.
use super::*;
use ironsmith::object::ObjectKind;
use ironsmith_core::effect_capabilities::EffectKind as K;

// SaviorOfOllenbock records a preference on the permanent, including
// the newly chosen graveyard card before the ability resolves. It survives
// the turn boundary, but never a zone change to a new object.
pub(super) fn remember(
    g: &GameState,
    p: PlayerId,
    source: ObjectId,
    target: ObjectId,
    m: &mut Memory,
) {
    if !g.players[p.index()].graveyard.contains(&target) {
        return;
    }
    let mut balance = body(g, target).value;
    for &id in g.get_exiled_with_source_links(source) {
        if !g.is_face_down(id)
            && let Some(o) = g.object(id).filter(|o| o.zone == Zone::Exile)
        {
            let value = body(g, id).value;
            balance += if o.owner == p { value } else { -value };
        }
    }
    m.sacrifice
        .retain(|&id| id != source && g.battlefield.contains(&id));
    if balance > 150 {
        m.sacrifice.push(source)
    }
}

pub(super) fn preference(g: &GameState, m: &Memory, ids: &[ObjectId]) -> Option<ObjectId> {
    // Forge walks SacMe priorities six to one. The default preference is
    // checked after an empty priority-six list, before priority five
    // (including the Savior). A land-recursion static puts the worst land
    // ahead of priority two.
    let p = ids.first().and_then(|&id| g.current_controller(id));
    for priority in (1..=6).rev() {
        if priority == 2
            && p.is_some_and(|p| land_recursion(g, p))
            && let Some(land) = exile::worst_land(g, &lands(g, ids))
        {
            return Some(land);
        }
        if let Some(id) = ids.iter().copied().find(|&id| {
            sac_level(g, m, id) == Some(priority)
                || (priority == 1 && spell::threat::on_board(g, id, Role::Save))
        }) {
            return Some(id);
        }
        if priority == 6
            && let Some(id) = default_preference(g, m, ids)
        {
            return Some(id);
        }
    }
    None
}

// SACRIFICE_DEFAULT_PREF: tokens, or cards within the profile's mana value
// range, but never a creature above the evaluation cap or a free artifact
// that produces mana. The lowest mana value wins, last among equals.
fn default_preference(g: &GameState, m: &Memory, ids: &[ObjectId]) -> Option<ObjectId> {
    let (max_cost, max_value) = m.profile.settings().sacrifice?;
    ids.iter()
        .copied()
        .rev()
        .filter_map(|id| {
            let o = g.object(id)?;
            if g.calculated_card_types(id).contains(&CardType::Creature)
                && body(g, id).value > max_value
            {
                return None;
            }
            let cheap = mana_value(o) <= max_cost && !free_mana_artifact(o);
            (o.kind == ObjectKind::Token || cheap).then_some((id, mana_value(o)))
        })
        .min_by_key(|(_, cost)| *cost)
        .map(|(id, _)| id)
}

// The sacrifice preference for moving a disabling Aura tries a token,
// a nonland costing at most two, then a basic land, in that order.
pub(super) fn reattach_payment(g: &GameState, m: &Memory, ids: &[ObjectId]) -> Option<ObjectId> {
    for group in 0..3 {
        let cards: Vec<_> = ids
            .iter()
            .copied()
            .filter(|&id| {
                g.object(id).is_some_and(|o| match group {
                    0 => o.kind == ObjectKind::Token,
                    1 => !o.is_land() && mana_value(o) <= 2,
                    _ => o.is_land() && o.has_supertype(ironsmith::Supertype::Basic),
                })
            })
            .collect();
        if !cards.is_empty() {
            return worst(g, &cards);
        }
    }
    preference(g, m, ids)
}

pub(super) fn worst(g: &GameState, ids: &[ObjectId]) -> Option<ObjectId> {
    let mut lands = 0;
    let mut other = Vec::new();
    let mut creatures = Vec::new();
    for &id in ids {
        let types = g.calculated_card_types(id);
        lands += usize::from(types.contains(&CardType::Land));
        if types.contains(&CardType::Enchantment) || types.contains(&CardType::Artifact) {
            other.push(id)
        }
        if types.contains(&CardType::Creature) {
            creatures.push(id)
        }
    }
    if lands > 6 || lands == ids.len() {
        return exile::worst_noncreature(g, ids);
    }
    if !other.is_empty() {
        return exile::worst_noncreature(g, &other);
    }
    creatures
        .into_iter()
        .min_by_key(|&id| body(g, id).value)
        .or_else(|| exile::worst_noncreature(g, ids))
}

pub(super) fn choose(g: &GameState, c: &SelectObjectsContext, m: &Memory) -> Option<Vec<ObjectId>> {
    if c.min == 0
        || c.allow_partial_completion
        || !(c.description.contains(" to sacrifice") || c.description.starts_with("Sacrifice "))
    {
        return None;
    }
    let mut ids = Vec::new();
    for item in c.candidates.iter().filter(|s| s.legal) {
        if g.current_controller(item.id) != Some(c.player)
            || !g.battlefield.contains(&item.id)
            || g.is_face_down(item.id)
        {
            return None;
        }
        if !ids.contains(&item.id) {
            ids.push(item.id)
        }
    }
    if ids.len() < c.min {
        return None;
    }
    // Sacrifice costs keep getCardPreference's ladder; only effects use
    // choosePermanentsToSacrifice's AILogic.
    let effect = c
        .source
        .filter(|_| c.cost_payment.is_none())
        .and_then(|id| g.object(id))
        .filter(|o| sacrifice_effect(o));
    let chosen = if let Some(o) = effect {
        to_sacrifice(g, c, m, effect_logic(o), ids)?
    } else {
        let mut chosen = Vec::new();
        while chosen.len() < c.min {
            let planned = c
                .source
                .and_then(|source| Plan::current(g, source, m).sacrifice)
                .filter(|id| ids.contains(id));
            let id = planned
                .or_else(|| c.source.and_then(|s| others_preference(g, s, &ids)))
                .or_else(|| preference(g, m, &ids))
                .or_else(|| worst(g, &ids))?;
            ids.retain(|&v| v != id);
            chosen.push(id);
        }
        chosen
    };
    let mut menu = c.clone();
    menu.candidates.retain(|i| chosen.contains(&i.id));
    fallback::objects(g, &menu)?;
    Some(chosen)
}

// LegendaryRuleAi discards all but one card using chooseCardToSacrifice.
// Unlike a cost payment, this does not use the cheap-token preference.
pub(super) fn legend(g: &GameState, c: &SelectObjectsContext, m: &Memory) -> Option<ObjectId> {
    use ironsmith::object::CounterType;
    if c.source.is_some()
        || c.min != 1
        || c.max != Some(1)
        || !c.description.ends_with(" (legend rule)")
    {
        return None;
    }
    let options: Vec<_> = c
        .candidates
        .iter()
        .filter(|o| o.legal)
        .map(|o| o.id)
        .collect();
    let mut left = options.clone();
    while left.len() > 1 {
        let id = left
            .iter()
            .copied()
            .find(|id| m.sacrifice.contains(id))
            .or_else(|| {
                if left
                    .iter()
                    .all(|&id| g.calculated_card_types(id).contains(&CardType::Creature))
                {
                    left.iter().copied().min_by_key(|&id| body(g, id).value)
                } else {
                    worst(g, &left)
                }
            })?;
        left.retain(|&v| v != id);
    }
    let mut keep = *left.first()?;
    // Recognize the countdown on a land from its compiled self-removal
    // ability. An ordinary land with an ice counter has no such incentive.
    let o = g.object(keep)?;
    let ice = o.is_land()
        && o.abilities.iter().any(|a| {
            let AbilityKind::Activated(act) = &a.kind else {
                return false;
            };
            act.effects.flattened_default_effects().iter().any(|e| {
                cards::instruction(e)
                    .downcast_ref::<ironsmith_core::RemoveCountersEffect>()
                    .is_some_and(|r| {
                        r.counter_type == CounterType::Ice
                            && matches!(r.target.base(), ironsmith::ChooseSpec::Source)
                    })
            })
        });
    if ice || g.counter_count(keep, CounterType::Ki) > 0 {
        for id in options {
            let better = if ice {
                g.counter_count(id, CounterType::Ice) < g.counter_count(keep, CounterType::Ice)
            } else {
                g.counter_count(id, CounterType::Ki) > g.counter_count(keep, CounterType::Ki)
            };
            if better {
                keep = id;
            }
        }
    }
    Some(keep)
}

// Forge authors SacMe and DiscardMe priorities on individual cards. The
// port derives them from compiled graveyard value instead: a card that
// returns itself to the battlefield or may be cast from the graveyard
// ranks third, one that returns to hand second. A discarded card with free
// madness ranks fifth and flashback first. Authored levels vary by card, so
// these are approximations.
#[derive(Clone, Copy, PartialEq)]
enum Recursion {
    Battlefield,
    Hand,
    Cast,
}

// Instructions, including optional, conditional and reflexive bodies.
fn walk<'a>(e: &'a ironsmith::Effect, out: &mut Vec<&'a ironsmith::Effect>) {
    use ironsmith::effects::{IfEffect, MayEffect, ReflexiveTriggerEffect};
    let e = cards::instruction(e);
    out.push(e);
    if let Some(may) = e.downcast_ref::<MayEffect>() {
        may.effects.iter().for_each(|x| walk(x, out));
    } else if let Some(r) = e.downcast_ref::<ReflexiveTriggerEffect>() {
        r.effects.iter().for_each(|x| walk(x, out));
    } else if let Some(i) = e.downcast_ref::<IfEffect>() {
        i.then.iter().chain(&i.else_).for_each(|x| walk(x, out));
    }
}

fn instructions(program: &ironsmith::resolution::ResolutionProgram) -> Vec<&ironsmith::Effect> {
    let mut out = vec![];
    for e in program.flattened_default_effects() {
        walk(e, &mut out);
    }
    out
}

fn is_source(spec: &ironsmith::ChooseSpec) -> bool {
    match spec.base() {
        ironsmith::ChooseSpec::Source => true,
        ironsmith::ChooseSpec::Object(f) => f.source,
        _ => false,
    }
}

// The filter of a static permission to play cards from a graveyard.
fn graveyard_permission(a: &ironsmith::Ability) -> Option<&ironsmith::ObjectFilter> {
    use ironsmith_core::StaticAbilityPayload as S;
    let AbilityKind::Static(s) = &a.kind else {
        return None;
    };
    let mut payload = &s.compiled_model()?.payload;
    if let S::Conditional { ability, .. } = payload {
        payload = &ability.payload;
    }
    let S::Grants(spec) = payload else {
        return None;
    };
    (matches!(
        spec.grantable,
        ironsmith_core::grant_model::Grantable::PlayFrom
    ) && spec.zone == Zone::Graveyard)
        .then_some(&spec.filter)
}

fn recursion(o: &Object) -> Option<Recursion> {
    use ironsmith::effects::MoveToZoneEffect;
    use ironsmith_core::{ReturnFromGraveyardToHandEffect, trigger_model::TriggerKind};
    for a in o.abilities.iter() {
        if graveyard_permission(a).is_some_and(|f| f.source) {
            return Some(Recursion::Cast);
        }
        let AbilityKind::Triggered(t) = &a.kind else {
            continue;
        };
        // Persist, undying and other self zone-change triggers are not hints.
        if matches!(t.trigger.compiled_model().map(|m| &m.kind), Some(TriggerKind::ZoneChange(z)) if z.this)
        {
            continue;
        }
        // "you may return this card from your graveyard" chooses the card
        // first and moves the chosen card (Bloodghast).
        let mut chosen = vec![];
        for e in instructions(&t.effects) {
            if let Some(x) = e.downcast_ref::<ironsmith_core::effect::ChooseObjectsEffect>()
                && x.filter.source
            {
                chosen.push(&x.tag);
            }
            let source = |spec: &ironsmith::ChooseSpec| {
                is_source(spec)
                    || matches!(spec.base(), ironsmith::ChooseSpec::Tagged(t) if chosen.contains(&t))
            };
            if e.downcast_ref::<MoveToZoneEffect>()
                .is_some_and(|x| x.zone == Zone::Battlefield && source(&x.target))
            {
                return Some(Recursion::Battlefield);
            }
            if e.downcast_ref::<ReturnFromGraveyardToHandEffect>()
                .is_some_and(|x| source(&x.target))
            {
                return Some(Recursion::Hand);
            }
        }
    }
    None
}

/// SacMe priority recognized from the permanent's graveyard value.
pub(super) fn sac_me(o: &Object) -> Option<u8> {
    match recursion(o)? {
        Recursion::Battlefield | Recursion::Cast => Some(3),
        Recursion::Hand => Some(2),
    }
}

// SaviorOfOllenbock replaces the card's SacMe level with five.
fn sac_level(g: &GameState, m: &Memory, id: ObjectId) -> Option<u8> {
    if m.sacrifice.contains(&id) {
        return Some(5);
    }
    sac_me(g.object(id)?)
}

/// DiscardMe priority recognized from the card's graveyard value.
pub(super) fn discard_me(o: &Object) -> Option<u8> {
    use ironsmith::AlternativeCastingMethod as A;
    let casts = || o.alternative_casts.iter();
    if casts().any(|m| {
        matches!(m, A::Madness { .. }) && m.mana_cost().is_some_and(|c| c.mana_value() == 0)
    }) {
        return Some(5);
    }
    match recursion(o) {
        Some(Recursion::Battlefield | Recursion::Cast) => return Some(3),
        Some(Recursion::Hand) => return Some(2),
        None => (),
    }
    casts()
        .any(|m| matches!(m, A::Flashback { .. }))
        .then_some(1)
}

/// DiscardMeByOpp recognized from what the card does when a spell or
/// ability an opponent controls makes us discard it: a replacement that
/// puts it onto the battlefield instead (Obstinate Baloth, Loxodon Smiter,
/// Wilt-Leaf Liege, Dodecapod, Nullhide Ferox) or a trigger on that discard
/// (Guerrilla Tactics, Psychic Purge, Metrognome, Quagnoth, Sand Golem).
pub(super) fn discard_me_by_opp(o: &Object) -> bool {
    use ironsmith_core::trigger_model::TriggerKind;
    o.abilities.iter().any(|a| match &a.kind {
        AbilityKind::Static(s) => s.id()
            == ironsmith_core::StaticAbilityId::OpponentEffectDiscardThisToBattlefieldReplacement,
        AbilityKind::Triggered(t) => matches!(
            t.trigger.compiled_model().map(|m| &m.kind),
            Some(TriggerKind::PlayerDiscardsCardCausedByController {
                player: ironsmith::PlayerFilter::You,
                filter: Some(f),
                controller: ironsmith::PlayerFilter::Opponent,
                ..
            }) if f.source
        ),
        _ => false,
    })
}

// The player who activated the source of a choice: the controller of its
// stack entry, else of the object.
pub(super) fn activator(g: &GameState, source: ObjectId) -> Option<PlayerId> {
    g.stack
        .iter()
        .rev()
        .find(|s| s.object_id == source)
        .map(|s| s.controller)
        .or_else(|| g.current_controller(source))
        .or_else(|| g.object(source).map(|o| o.initial_controller))
}

/// A permanent we control that lets us play lands from our graveyard,
/// such as Crucible of Worlds.
pub(super) fn land_recursion(g: &GameState, p: PlayerId) -> bool {
    g.battlefield.iter().any(|&id| {
        g.current_controller(id) == Some(p)
            && !g.is_face_down(id)
            && g.object(id).is_some_and(|o| {
                o.abilities.iter().any(|a| {
                    graveyard_permission(a).is_some_and(|f| {
                        f.card_types.contains(&CardType::Land)
                            && f.controller.is_none()
                            && !f.source
                    })
                })
            })
    })
}

/// A nontoken artifact with no mana value and a mana ability, such as a
/// Mox or Lotus Petal. `reusable` excludes abilities that sacrifice the
/// source.
pub(super) fn free_mana_artifact_with(o: &Object, reusable: bool) -> bool {
    o.kind != ObjectKind::Token
        && o.card_types.contains(&CardType::Artifact)
        && mana_value(o) == 0
        && o.abilities.iter().any(|a| {
            a.is_mana_ability()
                && (!reusable
                    || !matches!(&a.kind, AbilityKind::Activated(act)
                    if costs::parts(&act.mana_cost).is_some_and(|p| {
                        p.iter().any(|x| matches!(x, costs::Part::SacrificeSelf))
                    })))
        })
}

fn free_mana_artifact(o: &Object) -> bool {
    free_mana_artifact_with(o, false)
}

fn lands(g: &GameState, ids: &[ObjectId]) -> Vec<ObjectId> {
    ids.iter()
        .copied()
        .filter(|&id| g.calculated_card_types(id).contains(&CardType::Land))
        .collect()
}

// An authored AIPreference of "SacCost$Creature.Other" belongs to sources
// whose sacrifice ability improves the source itself, such as Carrion
// Feeder. It picks the worst of the other candidates before any SacMe hint.
fn others_preference(g: &GameState, source: ObjectId, ids: &[ObjectId]) -> Option<ObjectId> {
    use ironsmith::effects::{PutCountersEffect, continuous::ApplyContinuousEffect};
    let o = g.object(source)?;
    let improves_itself = o.abilities.iter().any(|a| {
        let AbilityKind::Activated(act) = &a.kind else {
            return false;
        };
        let Some(parts) = costs::parts(&act.mana_cost) else {
            return false;
        };
        let effects = instructions(&act.effects);
        parts
            .iter()
            .any(|x| matches!(x, costs::Part::Sacrifice(..)))
            && !effects.is_empty()
            && effects.iter().all(|e| {
                e.downcast_ref::<PutCountersEffect>()
                    .is_some_and(|x| is_source(&x.target))
                    || e.downcast_ref::<ApplyContinuousEffect>().is_some_and(|x| {
                        matches!(x.target, ironsmith::continuous::EffectTarget::Source)
                    })
            })
    });
    if !improves_itself {
        return None;
    }
    let others: Vec<_> = ids.iter().copied().filter(|&id| id != source).collect();
    worst(g, &others)
}

/// AILogic values of choosePermanentsToSacrifice, recognized from the
/// source's compiled abilities.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum EffectLogic {
    /// A creature whose own entry trigger demands a sacrifice keeps itself.
    ExceptSelf,
    /// Damage equal to the sacrificed creature's power follows.
    Lethal,
    /// A suspended curse is delayed by the sacrifice.
    OpponentOnly,
}

// A Sacrifice effect of the source (an ability or the spell itself), which
// Forge resolves through choosePermanentsToSacrifice.
fn sacrifice_effect(o: &Object) -> bool {
    let programs = o.abilities.iter().filter_map(|a| match &a.kind {
        AbilityKind::Triggered(t) => Some(&t.effects),
        AbilityKind::Activated(act) => Some(&act.effects),
        _ => None,
    });
    fn sacrifices(e: &ironsmith::Effect) -> bool {
        e.0.effect_kind() == K::SacrificePlayerEffect
            || e.downcast_ref::<ironsmith::effects::ForPlayersEffect>()
                .is_some_and(|f| f.effects.iter().any(|x| sacrifices(cards::instruction(x))))
    }
    programs
        .chain(o.spell_effect.as_deref())
        .any(|program| instructions(program).into_iter().any(sacrifices))
}

pub(super) fn effect_logic(o: &Object) -> Option<EffectLogic> {
    use ironsmith::effects::{IfEffect, MayEffect, PutCountersEffect};
    use ironsmith_core::trigger_model::TriggerKind;
    for a in o.abilities.iter() {
        let (program, entry) = match &a.kind {
            AbilityKind::Triggered(t) => (
                &t.effects,
                matches!(t.trigger.compiled_model().map(|m| &m.kind),
                    Some(TriggerKind::ZoneChange(z)) if z.this && z.to == Some(Zone::Battlefield)),
            ),
            AbilityKind::Activated(act) => (&act.effects, false),
            _ => continue,
        };
        let all = instructions(program);
        let sacrifice = all
            .iter()
            .any(|e| e.0.effect_kind() == K::SacrificePlayerEffect);
        if !sacrifice {
            continue;
        }
        let lethal = all.iter().any(|e| {
            e.downcast_ref::<ironsmith::DealDamageEffect>()
                .is_some_and(|d| {
                    matches!(d.amount.unhinted(), ironsmith::Value::PowerOf(s)
                    if matches!(s.base(), ironsmith::ChooseSpec::Tagged(_)))
                })
        });
        let top: Vec<_> = program
            .flattened_default_effects()
            .iter()
            .map(cards::instruction)
            .collect();
        // An optional sacrifice before "when you do" is ImmediateTriggerAi's
        // Cost$ Sac (AILogic SacForDamage): chooseSacrificeType ignores the
        // damage and takes the worst creature.
        let cost = matches!(top.as_slice(), [may, then]
            if may.downcast_ref::<MayEffect>().is_some()
                && then.0.effect_kind() == K::ReflexiveTriggerEffect);
        if lethal && !cost {
            return Some(EffectLogic::Lethal);
        }
        let delays = matches!(top.as_slice(), [may, then]
        if may.downcast_ref::<MayEffect>().is_some()
            && then.downcast_ref::<IfEffect>().is_some_and(|i| i.then.iter().any(|x| {
                cards::instruction(x).downcast_ref::<PutCountersEffect>().is_some_and(|p| {
                    p.counter_type == ironsmith::object::CounterType::Time && is_source(&p.target)
                })
            })));
        if delays {
            return Some(EffectLogic::OpponentOnly);
        }
        // Only the controller's own sacrifice ("sacrifice a creature"); an
        // each-player or opponent sacrifice (Fleshbag Marauder) is not
        // authored ExceptSelf.
        let own = all.iter().all(|e| {
            e.downcast_ref::<ironsmith_core::SacrificePlayerEffect>()
                .is_none_or(|s| s.player == ironsmith::PlayerFilter::You)
        });
        if entry && own {
            return Some(EffectLogic::ExceptSelf);
        }
    }
    None
}

/// The optional sacrifice that delays an OpponentOnly curse: Forge
/// declines when the curse is its own. Other prompts of the same source,
/// such as casting it from suspend, are left to the general rules.
pub(super) fn confirm(g: &GameState, c: &BooleanContext) -> Option<bool> {
    let o = g.object(c.source?)?;
    if effect_logic(o)? != EffectLogic::OpponentOnly
        || !c.description.to_ascii_lowercase().contains("sacrifice")
    {
        return None;
    }
    Some(g.controller_of(o) != c.player)
}

// ComputerUtil.choosePermanentsToSacrifice, with a recognized AILogic or none.
fn to_sacrifice(
    g: &GameState,
    c: &SelectObjectsContext,
    m: &Memory,
    logic: Option<EffectLogic>,
    mut remaining: Vec<ObjectId>,
) -> Option<Vec<ObjectId>> {
    let host = c.source?;
    let p = c.player;
    let amount = c.min;
    let mut chosen = vec![];
    if logic == Some(EffectLogic::Lethal) {
        for &id in &remaining {
            let power = g.calculated_power(id).unwrap_or_default();
            let lethal = opponents(g, p)
                .any(|op| g.can_lose_life(op.id) && g.can_lose_game(op.id) && power >= op.life)
                || g.battlefield.iter().any(|&other| {
                    g.current_controller(other)
                        .is_some_and(|q| g.are_opponents(p, q))
                        && g.calculated_card_types(other).contains(&CardType::Creature)
                        && !g.object_has_static_ability_id(other, Key::Indestructible)
                        && power >= g.calculated_toughness(other).unwrap_or_default()
                });
            if lethal || sac_level(g, m, id).is_some() {
                chosen.push(id);
                if chosen.len() == amount {
                    return Some(chosen);
                }
            }
        }
    }
    let max = remaining.len().min(amount);
    let removed = logic == Some(EffectLogic::ExceptSelf) && max < remaining.len() && {
        let before = remaining.len();
        remaining.retain(|&id| id != host);
        remaining.len() < before
    };
    for _ in 0..max {
        let Some(id) = card_to_sacrifice(g, m, &remaining) else {
            break;
        };
        remaining.retain(|&x| x != id);
        chosen.push(id);
    }
    if chosen.is_empty() && removed {
        chosen.push(host);
    }
    Some(chosen)
}

// ComputerUtil.chooseCardToSacrifice: SacMe priorities, then the worst card.
fn card_to_sacrifice(g: &GameState, m: &Memory, ids: &[ObjectId]) -> Option<ObjectId> {
    for priority in (1..=6).rev() {
        if let Some(id) = ids
            .iter()
            .copied()
            .find(|&id| sac_level(g, m, id) == Some(priority))
        {
            return Some(id);
        }
    }
    worst(g, ids)
}

/// The "good discards" loop of AiController.getCardsToDiscard, which asks
/// getCardPreference with DiscardCost. The rest follow discard::choose.
pub(super) fn discards(g: &GameState, c: &SelectObjectsContext) -> Option<Vec<ObjectId>> {
    if c.min == 0 || c.allow_partial_completion || !c.description.ends_with(" to discard") {
        return None;
    }
    let p = c.player;
    let mut ids = vec![];
    for item in c.candidates.iter().filter(|item| item.legal) {
        if !g.players[p.index()].hand.contains(&item.id)
            || g.object(item.id)?.name.as_str() != item.name
            || g.is_face_down(item.id)
        {
            return None;
        }
        if !ids.contains(&item.id) {
            ids.push(item.id);
        }
    }
    if ids.len() <= c.min {
        return None;
    }
    // A discard forced by an opponent's spell or ability takes the first
    // DiscardMeByOpp card before the DiscardCost preference.
    let forced = c
        .source
        .and_then(|s| activator(g, s))
        .is_some_and(|a| g.are_opponents(a, p));
    let mut chosen = vec![];
    while chosen.len() < c.min {
        let by_opp = || {
            ids.iter()
                .copied()
                .find(|&id| forced && g.object(id).is_some_and(discard_me_by_opp))
        };
        let Some(id) = by_opp()
            .or_else(|| discard_preference(g, p, &ids))
            .or_else(|| payment::ward_discard(g, c.source, &ids))
        else {
            break;
        };
        ids.retain(|&x| x != id);
        chosen.push(id);
    }
    if chosen.is_empty() {
        return None;
    }
    if chosen.len() < c.min {
        let mut rest = c.clone();
        rest.candidates.retain(|i| !chosen.contains(&i.id));
        rest.min -= chosen.len();
        rest.max = rest.max.map(|n| n - chosen.len());
        let more = if ids.len() <= rest.min {
            ids.clone()
        } else {
            discard::choose(g, &rest)?
        };
        chosen.extend(more);
    }
    let mut menu = c.clone();
    menu.candidates.retain(|i| chosen.contains(&i.id));
    fallback::objects(g, &menu)?;
    Some(chosen)
}

// getCardPreference with DiscardCost: DiscardMe priorities in hand order,
// lands at priority three under a land-recursion static, then surplus lands.
fn discard_preference(g: &GameState, p: PlayerId, ids: &[ObjectId]) -> Option<ObjectId> {
    let recursion = land_recursion(g, p);
    for priority in (1..=6).rev() {
        for &id in ids {
            let o = g.object(id)?;
            if priority == 3 && recursion && o.is_land() {
                return Some(id);
            }
            if discard_me(o) == Some(priority) {
                return Some(id);
            }
        }
    }
    let in_hand = lands(g, ids);
    if !in_hand.is_empty() {
        let in_play = g
            .battlefield
            .iter()
            .filter(|&&id| {
                g.current_controller(id) == Some(p)
                    && g.calculated_card_types(id).contains(&CardType::Land)
                    && g.object(id).is_some_and(library::supplies_mana)
            })
            .count();
        let highest = g.players[p.index()]
            .hand
            .iter()
            .filter_map(|&id| g.object(id).filter(|o| !o.is_land()))
            .map(mana_value)
            .max()
            .unwrap_or(0)
            .max(6) as usize;
        if in_play >= highest || (in_play + in_hand.len() > 6 && in_hand.len() > 1) {
            return exile::worst_land(g, &in_hand);
        }
    }
    None
}
