// SPDX-License-Identifier: GPL-3.0-or-later
//! AiController.checkCurseEffects and canPlaySpellOrLandBasic with
//! ComputerUtil.getDamageForPlaying and getDamageFromETB, the
//! NonStackingEffect hint and the Chalice of the Void choice of
//! PermanentAi. Forge reads the AICurseEffect and NonStackingEffect script
//! hints. The port recognizes the same shapes from compiled triggers and
//! statics:
//!
//! * ChaliceOfTheVoid and CounterEnchantment: a cast trigger that
//!   counters the spell unconditionally, when its filter matches the spell.
//! * BazaarOfWonders: a cast trigger that counters the spell if a card
//!   with the same name is somewhere. Like Forge, it checks graveyards and
//!   the curse permanents themselves, not every permanent.
//! * DestroyCreature: an entry trigger of another object that destroys the
//!   entering creature.
//! * NonActive: a mana trigger that destroys a land tapped outside its
//!   controller's turn. Forge then refuses everything off our turn.
use super::*;
use ironsmith::{
    ChooseSpec, ObjectFilter, PlayerFilter, TaggedOpbjectRelation,
    ability::TriggeredAbility,
    effects::{
        ConditionalEffect, CounterEffect, DealDamageEffect, DestroyEffect, ExecuteWithSourceEffect,
        LoseLifeEffect, SequenceEffect, TaggedEffect, UnlessActionEffect,
    },
    object::{AttachmentTarget, AuraAttachmentFilterRuntimeExt as _, CounterType},
};
use ironsmith_core::{
    AuraAttachmentFilter,
    anthem_model::AnthemCountExpression,
    effect_capabilities::EffectKind as K,
    trigger_model::TriggerKind,
    value_model::{Condition, TurnHistoryCondition},
};

fn triggers(o: &Object) -> impl Iterator<Item = &TriggeredAbility> {
    o.abilities.iter().filter_map(|a| match &a.kind {
        AbilityKind::Triggered(t) => Some(t),
        _ => None,
    })
}

// The instructions of a trigger, skipping the tag of the triggering object.
fn walk<'a>(e: &'a ironsmith::Effect, out: &mut Vec<&'a ironsmith::Effect>, depth: u8) {
    if depth > 12 {
        return;
    }
    let e = cards::instruction(e);
    if let Some(t) = e.downcast_ref::<TaggedEffect>() {
        walk(&t.effect, out, depth + 1);
    } else if let Some(s) = e.downcast_ref::<SequenceEffect>() {
        for x in &s.effects {
            walk(x, out, depth + 1);
        }
    } else if let Some(x) = e.downcast_ref::<ExecuteWithSourceEffect>() {
        walk(&x.effect, out, depth + 1);
    } else if e.0.effect_kind() != K::TagTriggeringObjectEffect {
        out.push(e);
    }
}

fn effects(t: &TriggeredAbility) -> Vec<&ironsmith::Effect> {
    let mut out = vec![];
    for e in t.effects.segments.iter().flat_map(|s| &s.default_effects) {
        walk(e, &mut out, 0);
    }
    out
}

fn tagged(spec: &ChooseSpec) -> bool {
    matches!(spec.base(), ChooseSpec::Tagged(_))
}

// The filter of a cast trigger, evaluated for the spell while it is still
// in hand. Forge's ValidCard does not involve the stack either.
fn matches(g: &GameState, source: ObjectId, filter: &ObjectFilter, id: ObjectId) -> bool {
    let mut filter = filter.clone();
    filter.zone = None;
    filter.stack_kind = None;
    let Some(controller) = g.current_controller(source) else {
        return false;
    };
    let ctx = g.filter_context_for(controller, Some(source));
    AuraAttachmentFilter::Object(filter).matches_target(AttachmentTarget::Object(id), &ctx, g)
}

fn caster(g: &GameState, source: ObjectId, who: &PlayerFilter, p: PlayerId) -> bool {
    let Some(controller) = g.current_controller(source) else {
        return false;
    };
    match who {
        PlayerFilter::Any => true,
        PlayerFilter::You => controller == p,
        PlayerFilter::Opponent => g.are_opponents(controller, p),
        PlayerFilter::NotYou => controller != p,
        _ => false,
    }
}

// Whether a spell cast by `p` triggers `t` of `source`. Turn and count
// qualifications are left out, as Forge's requirementsCheck would test.
fn cast_trigger(
    g: &GameState,
    source: ObjectId,
    t: &TriggeredAbility,
    p: PlayerId,
    id: ObjectId,
) -> bool {
    let Some(model) = t.trigger.compiled_model() else {
        return false;
    };
    let (filter, who) = match &model.kind {
        TriggerKind::SpellCast { filter, caster } => (filter, caster),
        TriggerKind::SpellCastQualified {
            filter,
            caster,
            mana_source_filter: None,
            timing: None,
            during_turn: None,
            min_spells_this_turn: None,
            exact_spells_this_turn: None,
            from_not_hand: false,
        } => (filter, caster),
        _ => return false,
    };
    t.intervening_if.is_none()
        && caster(g, source, who, p)
        && filter.as_ref().is_none_or(|f| matches(g, source, f, id))
}

// An entry trigger of another object that `id` would set off.
fn entry_trigger(g: &GameState, source: ObjectId, t: &TriggeredAbility, id: ObjectId) -> bool {
    let Some(model) = t.trigger.compiled_model() else {
        return false;
    };
    let TriggerKind::ZoneChange(z) = &model.kind else {
        return false;
    };
    !z.this
        && z.to == Some(Zone::Battlefield)
        && z.from.is_none()
        && z.from_zones.is_none()
        && t.intervening_if.is_none()
        && z.filter.as_ref().is_none_or(|f| matches(g, source, f, id))
}

// Bazaar of Wonders counters a spell sharing a name with a card that a
// condition counts.
fn same_name(c: &Condition) -> bool {
    match c {
        Condition::Or(a, b) => same_name(a) || same_name(b),
        Condition::CountComparison {
            count: AnthemCountExpression::MatchingFilter(f),
            ..
        } => f
            .tagged_constraints
            .iter()
            .any(|t| t.relation == TaggedOpbjectRelation::SameNameAsTagged),
        _ => false,
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Curse {
    Counter,
    SameName,
    DestroyEntering,
    NonActive,
}

fn curses<'a>(o: &'a Object) -> impl Iterator<Item = (Curse, &'a TriggeredAbility)> {
    triggers(o).filter_map(|t| {
        let model = t.trigger.compiled_model()?;
        let list = effects(t);
        let first = list.first()?;
        let kind = match &model.kind {
            TriggerKind::SpellCast { .. } | TriggerKind::SpellCastQualified { .. } => {
                if first
                    .downcast_ref::<CounterEffect>()
                    .is_some_and(|c| tagged(&c.target))
                {
                    Curse::Counter
                } else if first.downcast_ref::<ConditionalEffect>().is_some_and(|c| {
                    same_name(&c.condition)
                        && c.if_false.is_empty()
                        && c.if_true.iter().any(|e| {
                            cards::instruction(e)
                                .downcast_ref::<CounterEffect>()
                                .is_some_and(|c| tagged(&c.target))
                        })
                }) {
                    Curse::SameName
                } else {
                    return None;
                }
            }
            TriggerKind::ZoneChange(z)
                if !z.this
                    && z.to == Some(Zone::Battlefield)
                    && first
                        .downcast_ref::<DestroyEffect>()
                        .is_some_and(|d| tagged(&d.spec)) =>
            {
                Curse::DestroyEntering
            }
            TriggerKind::PlayerTapsForMana { .. }
                if matches!(&t.intervening_if, Some(Condition::Not(c))
                    if matches!(**c, Condition::TurnHistory(
                        TurnHistoryCondition::TriggeringPlayersTurn { .. })))
                    && first
                        .downcast_ref::<DestroyEffect>()
                        .is_some_and(|d| tagged(&d.spec)) =>
            {
                Curse::NonActive
            }
            _ => return None,
        };
        Some((kind, t))
    })
}

fn battlefield(g: &GameState) -> impl Iterator<Item = (ObjectId, &Object)> {
    g.battlefield
        .iter()
        .filter(|&&x| !g.is_phased_out(x))
        .filter_map(|&x| Some((x, g.object(x)?)))
}

/// AiController.checkCurseEffects for a spell or an activated ability.
fn cursed(g: &GameState, p: PlayerId, action: &LegalAction) -> bool {
    use LegalAction::*;
    let spell = match *action {
        CastSpell { spell_id, .. } => Some(spell_id),
        ActivateAbility { .. } => None,
        _ => return false,
    };
    let other_turn = g.turn.active_player != p;
    for (source, holder) in battlefield(g) {
        for (curse, t) in curses(holder) {
            if curse == Curse::NonActive {
                if other_turn {
                    return true;
                }
                continue;
            }
            let Some(id) = spell else { continue };
            let Some(o) = g.object(id) else { continue };
            let counterable = !o.has_static_ability_id(Key::CantBeCountered);
            let refused = match curse {
                Curse::Counter => counterable && cast_trigger(g, source, t, p, id),
                Curse::SameName => {
                    counterable
                        && (g.players.iter().any(|who| {
                            who.graveyard
                                .iter()
                                .any(|&x| g.object(x).is_some_and(|c| c.name == o.name))
                        }) || battlefield(g).any(|(_, c)| {
                            c.name == o.name
                                && c.kind != ironsmith::ObjectKind::Token
                                && curses(c).next().is_some()
                        }))
                }
                Curse::DestroyEntering => {
                    o.is_creature()
                        && !o.has_static_ability_id(Key::Indestructible)
                        && entry_trigger(g, source, t, id)
                }
                Curse::NonActive => false,
            };
            if refused {
                return true;
            }
        }
    }
    false
}

// The damage or life loss of a trigger's first instruction to the player
// who caused it. Forge only reads constant amounts of the main ability.
fn punishment(t: &TriggeredAbility, cast: bool) -> i32 {
    let list = effects(t);
    let Some(mut first) = list.first().copied() else {
        return 0;
    };
    // Painful Quandary's discard is an UnlessCost in Forge, which still
    // counts the life loss.
    if let Some(unless) = first.downcast_ref::<UnlessActionEffect>()
        && let Some(e) = unless.effects.first()
    {
        first = cards::instruction(e);
    }
    let culprit = |spec: &ChooseSpec| match spec.base() {
        ChooseSpec::Player(PlayerFilter::IteratedPlayer) => cast,
        ChooseSpec::Player(
            PlayerFilter::ControllerOf(_) | PlayerFilter::AliasedControllerOf(_),
        ) => true,
        _ => false,
    };
    let amount = if let Some(d) = first.downcast_ref::<DealDamageEffect>()
        && culprit(&d.target)
    {
        d.amount.constant_integer()
    } else if let Some(l) = first.downcast_ref::<LoseLifeEffect>()
        && culprit(&l.player)
    {
        l.amount.constant_integer()
    } else {
        None
    };
    amount.map_or(0, |n| n.clamp(0, i32::MAX as i64) as i32)
}

/// ComputerUtil.getDamageForPlaying and getDamageFromETB, compared with
/// our life as canPlaySpellOrLandBasic does.
fn lethal(g: &GameState, p: PlayerId, id: ObjectId, o: &Object, land: bool) -> bool {
    let life = g.players[p.index()].life;
    let mut damage = 0;
    if !land && g.can_lose_game(p) && g.can_lose_life(p) {
        for (source, holder) in battlefield(g) {
            for t in triggers(holder) {
                if cast_trigger(g, source, t, p, id) {
                    damage += punishment(t, true);
                }
            }
        }
        if damage >= life {
            return true;
        }
    }
    if o.is_permanent() {
        for (source, holder) in battlefield(g) {
            for t in triggers(holder) {
                if entry_trigger(g, source, t, id) {
                    damage += punishment(t, false);
                }
            }
        }
        if damage >= life {
            return true;
        }
    }
    false
}

/// The checks of canPlaySa and canPlaySpellOrLandBasic ported here.
/// Returns whether to drop an offered action.
pub(super) fn refuses(g: &GameState, p: PlayerId, action: &LegalAction) -> bool {
    use LegalAction::*;
    if cursed(g, p, action) {
        return true;
    }
    let (id, land) = match *action {
        CastSpell { spell_id, .. } => (spell_id, false),
        PlayLand { land_id } | PlayLandBackFace { land_id } => (land_id, true),
        _ => return false,
    };
    let Some(o) = g.object(id) else { return false };
    if g.is_face_down(id) {
        return false;
    }
    if lethal(g, p, id, o, land) {
        return true;
    }
    !land && chalice(g, p, id, o).is_some_and(|x| x.is_none())
}

// Chalice of the Void: it enters with X charge counters and counters
// spells whose mana value equals its charge counters.
fn is_chalice(o: &Object) -> bool {
    let charges = o
        .abilities
        .iter()
        .any(|a| matches!(&a.kind, AbilityKind::Static(s) if s.id() == Key::EnterWithCounters));
    charges
        && o.mana_cost.as_ref().is_some_and(|c| c.has_x())
        && curses(o).any(|(curse, t)| {
            curse == Curse::Counter
                && t.trigger.compiled_model().is_some_and(|m| {
                    matches!(&m.kind,
                        TriggerKind::SpellCast { filter: Some(f), .. }
                        | TriggerKind::SpellCastQualified { filter: Some(f), .. }
                        if f.mana_value_eq_counters_on_source == Some(CounterType::Charge))
                })
        })
}

/// PermanentAi's choice of X for Chalice of the Void: the first value
/// that no Chalice already covers and that hits more than three opposing
/// cards outside their hand, at least twice as many as ours. Forge also
/// counts the libraries, which are hidden here and left out. Returns
/// None for a spell that is not a Chalice, Some(None) to decline.
pub(super) fn chalice(g: &GameState, p: PlayerId, id: ObjectId, o: &Object) -> Option<Option<u32>> {
    if !is_chalice(o) {
        return None;
    }
    let max = choices::payable_x(g, p, id, 99, None).unwrap_or(0);
    // PermanentAi returns CantAffordX before the Chalice block when no X
    // above zero is payable.
    if max == 0 {
        return Some(None);
    }
    let q = opponents(g, p).max_by_key(|q| q.life).map(|q| q.id)?;
    let public = |who: PlayerId, value: u32| {
        g.battlefield
            .iter()
            .chain(g.players.iter().flat_map(|x| x.graveyard.iter()))
            .chain(g.exile.iter())
            .filter_map(|&x| g.object(x))
            .filter(|c| c.owner == who)
            // Forge's CardState.manaCost defaults to ManaCost.NO_COST and is
            // never null, so tokens and costless cards count at mana value 0.
            .filter(|c| mana_value(c) == value as i32)
            // NON_LANDS applies to both players at 0; the Chalice name filter
            // only to our own cards.
            .filter(|c| value > 0 || (!c.is_land() && (who != p || c.name != o.name)))
            .count()
    };
    for x in 0..=max {
        let covered = battlefield(g)
            .any(|(c, other)| other.name == o.name && g.counter_count(c, CounterType::Charge) == x);
        if covered {
            continue;
        }
        let theirs = public(q, x);
        if theirs > 3 && theirs >= public(p, x) * 2 {
            return Some(Some(x));
        }
    }
    Some(None)
}

/// The NonStackingEffect hint: a noncreature permanent whose only
/// abilities are rules for players, which a second copy does not repeat.
/// Forge assumes a copy enchanted by an opponent's Aura is disabled.
pub(super) fn non_stacking(g: &GameState, p: PlayerId, o: &Object) -> bool {
    use Key::*;
    if o.is_creature() {
        return false;
    }
    let mut rules = 0;
    for a in o.abilities.iter() {
        let AbilityKind::Static(s) = &a.kind else {
            return false;
        };
        match s.id() {
            PregameAction | SourceLineKeywordGroup | SourceLineStaticGroup => {}
            RuleRestriction
            | YouCantLoseGame
            | OpponentsCantWinGame
            | PlayersCantGainLife
            | PlayersCantSearch
            | DamageCantBePrevented
            | YourLifeTotalCantChange
            | PermanentsCantBeSacrificed
            | OpponentsCantCastSpells
            | OpponentsCantDrawExtraCards
            | PlayersCantCycle
            | PlayersSkipUpkeep
            | PlayerSkipsDrawStep
            | PlayersSkipUntapStep
            | PlayersSkipExtraTurns => rules += 1,
            _ => return false,
        }
    }
    rules > 0
        && battlefield(g).any(|(x, other)| {
            g.current_controller(x) == Some(p)
                && other.name == o.name
                && !g.battlefield.iter().any(|&aura| {
                    g.object(aura)
                        .is_some_and(|a| a.attached_to == Some(AttachmentTarget::Object(x)))
                        && g.current_controller(aura).is_some_and(|c| c != p)
                })
        })
}

/// The X of a chosen Chalice, which PermanentAi sets before casting.
pub(super) fn announce(
    g: &GameState,
    p: PlayerId,
    chosen: Option<&LegalAction>,
    intent: &mut Option<(ObjectId, Plan)>,
) {
    let Some(&LegalAction::CastSpell { spell_id, .. }) = chosen else {
        return;
    };
    let Some(o) = g.object(spell_id) else { return };
    if let Some(Some(x)) = chalice(g, p, spell_id, o)
        && let Some((_, plan)) = intent
    {
        plan.announcement.x = Some(x);
    }
}

/// ComputerUtilCard.checkNeedsToPlayReqs. Forge scripts NeedsToPlay on
/// noncreature permanents whose mandatory entry trigger needs a target,
/// such as Equipment attaching to a creature we control. Hold the spell
/// until the trigger has one.
pub(super) fn missing_target(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    o: &Object,
    t: &TriggeredAbility,
) -> bool {
    if o.is_creature() || t.intervening_if.is_some() {
        return false;
    }
    if effects(t)
        .first()
        .is_some_and(|e| e.0.effect_kind() == K::MayEffect)
    {
        return false;
    }
    ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
        g,
        &t.effects,
        p,
        Some(id),
        None,
    )
    .iter()
    .any(|req| req.min_targets > 0 && req.legal_targets.len() < req.min_targets)
}
