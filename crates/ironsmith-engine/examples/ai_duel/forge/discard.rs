// SPDX-License-Identifier: GPL-3.0-or-later
//! DiscardAi.checkApiLogic and discardTargetAI for direct discard spells,
//! its chkDrawback for a discard after a draw, and the
//! AiController.getCardsToDiscard logics recognized from compiled shapes:
//! DiscardUncastableAndExcess, UnlessAtLife.N and Always, and
//! ComputerUtil.getCardsToDiscardFromOpponent. See NOTICE.md.
use super::*;
use ironsmith::{
    ChooseSpec, Effect, PlayerFilter, Value,
    effects::{
        ConditionalEffect, DiscardEffect, DrawCardsEffect, ForPlayersEffect, IfEffect,
        LoseLifeEffect, MayEffect, RepeatEffectsEffect, SequenceEffect, WithIdEffect,
    },
    resolution::ResolutionProgram,
};
use ironsmith_core::{EventCause, effect::EffectPredicate, effect_capabilities::EffectKind as K};

pub(super) fn score(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    plan: &mut Plan,
    memory: &mut Memory,
) -> Option<i32> {
    if let Some(shape) = Excess::read(program)
        && !g.object(id).is_some_and(|o| aftermath(g, o))
    {
        return excess(g, p, id, program, shape, plan, memory);
    }
    let mut effects = program
        .segments
        .iter()
        .flat_map(|s| &s.default_effects)
        .map(cards::instruction);
    let first = effects.next()?;
    let targeted = first.0.effect_kind() == K::TargetOnlyEffect;
    let discard = if targeted {
        effects.next()?.downcast_ref::<DiscardEffect>()?
    } else {
        let each = first.downcast_ref::<ForPlayersEffect>()?;
        if each.filter != ironsmith::PlayerFilter::Opponent {
            return None;
        }
        let [one] = each.effects.as_slice() else {
            return None;
        };
        cards::instruction(one).downcast_ref::<DiscardEffect>()?
    };
    if effects.next().is_some() || discard.any_number || discard.card_filter.is_some() {
        return None;
    }
    let mut selected = None;
    if targeted {
        let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
            g,
            program,
            p,
            Some(id),
            None,
        );
        let [req] = reqs.as_slice() else {
            return Some(0);
        };
        if req.max_targets != Some(1) || req.chooser.is_some() {
            return None;
        }
        let cause = EventCause::from_spell_resolution(id, p);
        let choices: Vec<_> = opponents(g, p)
            .filter(|op| {
                !op.hand.is_empty()
                    && g.can_discard_with_cause(op.id, &cause)
                    && req.legal_targets.contains(&Target::Player(op.id))
            })
            .map(|op| Target::Player(op.id))
            .collect();
        if choices.is_empty() {
            return Some(0);
        }
        // Collections.shuffle uses a separate stream from MyRandom.
        // Shuffling just the eligible opponents is also uniform.
        let mut order: Vec<_> = (0..choices.len()).collect();
        memory.shuffle_modes(&mut order);
        selected = Some(choices[order[0]]);
    } else if opponents(g, p).count() == 1 && multiplayer::weakest(g, p).hand.is_empty() {
        return Some(0);
    }
    match discard.count.unhinted() {
        ironsmith::Value::X => {
            // This cap is based on the weakest opponent even if another
            // seat was picked as the target. Forge checks it before timing.
            let max = payable_x(g, p, id, 99, Some(memory))?;
            let x = max.min(multiplayer::weakest(g, p).hand.len() as u32);
            if x == 0 {
                return Some(0);
            }
            plan.pay_x = Some(x);
        }
        n if n.constant_integer()? < 1 => return Some(0),
        _ => {}
    }
    if !matches!(g.turn.phase, Phase::NextMain | Phase::Ending) {
        return Some(0);
    }
    plan.announcement.targets = selected.map(|t| vec![t]);
    Some(600)
}

// AiController.getCardsToDiscard. Each pick changes the remaining
// candidates, including how many land drops they can provide.
pub(super) fn choose(g: &GameState, c: &SelectObjectsContext) -> Option<Vec<ObjectId>> {
    let always = always(g, c);
    let min = if always { 1 } else { c.min };
    if min == 0 || c.allow_partial_completion || !(always || c.description.ends_with(" to discard"))
    {
        return None;
    }
    let mut ids = vec![];
    for item in c.candidates.iter().filter(|item| item.legal) {
        if !g.players[c.player.index()].hand.contains(&item.id)
            || g.object(item.id)?.name.as_str() != item.name
            || g.is_face_down(item.id)
        {
            return None;
        }
        if !ids.contains(&item.id) {
            ids.push(item.id);
        }
    }
    if ids.len() <= min {
        return (always && !ids.is_empty()).then_some(ids);
    }
    let producing = g
        .battlefield
        .iter()
        .filter(|&&id| {
            g.current_controller(id) == Some(c.player)
                && g.calculated_card_types(id).contains(&CardType::Land)
                && g.object(id)
                    .is_some_and(|o| outputs(&cards::features(o)).contains(&true))
        })
        .count();
    let mut selected = Vec::new();
    let cmc = |id| g.object(id).map_or(0, mana_value);
    while selected.len() < min {
        let lands: Vec<_> = ids
            .iter()
            .copied()
            .filter(|&id| g.object(id).is_some_and(|o| o.is_land()))
            .collect();
        let n = lands.len();
        let pick = if n > 3
            || (n > 2 && producing > 0)
            || (n > 1 && producing > 2)
            || (n > 0 && producing > 5)
        {
            lands[0]
        } else {
            ids.sort_by_key(|&id| std::cmp::Reverse(cmc(id)));
            let available = producing + usize::from(n > 0);
            if cmc(*ids.first()?) > available as i32 {
                ids[0]
            } else {
                tribute::worst(g, &ids)?
            }
        };
        ids.retain(|&id| id != pick);
        selected.push(pick);
    }
    let mut menu = c.clone();
    menu.candidates.retain(|item| selected.contains(&item.id));
    fallback::objects(g, &menu)?;
    Some(selected)
}

// The hand choice of a "reveals their hand, you choose a card from it,
// that player discards that card" instruction pair (Duress, Thoughtseize):
// the cards of the source's ChooseObjects from a hand by its controller
// that the next instruction discards. Returns the choice's card filter.
fn opponent_choice(o: &Object) -> Option<&ironsmith::ObjectFilter> {
    use ironsmith_core::effect::ChooseObjectsEffect;
    let programs = o
        .spell_effect
        .iter()
        .map(|p| &**p)
        .chain(o.abilities.iter().filter_map(|a| match &a.kind {
            AbilityKind::Activated(t) => Some(&t.effects),
            AbilityKind::Triggered(t) => Some(&t.effects),
            _ => None,
        }));
    for program in programs {
        for list in program_lists(program) {
            for pair in list.windows(2) {
                let Some(choose) =
                    cards::instruction(&pair[0]).downcast_ref::<ChooseObjectsEffect>()
                else {
                    continue;
                };
                let chosen = discard_of(&pair[1])
                    .and_then(|(d, _)| d.card_filter.as_ref())
                    .is_some_and(|f| {
                        f.tagged_constraints.iter().any(|t| {
                            t.tag == choose.tag
                                && t.relation
                                    == ironsmith_core::TaggedOpbjectRelation::IsTaggedObject
                        })
                    });
                if choose.chooser == PlayerFilter::You
                    && choose.zone.or(choose.filter.zone) == Some(Zone::Hand)
                    && chosen
                {
                    return Some(&choose.filter);
                }
            }
        }
    }
    None
}

// ComputerUtil.getCardsToDiscardFromOpponent: we choose the cards an
// opponent discards from their revealed hand. Cards recognized as
// DiscardMeByOpp or DiscardMe are left out unless nothing else is valid.
// A single creature choice takes the best creature; otherwise the cards
// go by mana value, highest first.
pub(super) fn from_opponent(g: &GameState, c: &SelectObjectsContext) -> Option<Vec<ObjectId>> {
    if c.min == 0 || c.cost_payment.is_some() || c.allow_partial_completion {
        return None;
    }
    let filter = opponent_choice(g.object(c.source?)?)?;
    let mut valid = vec![];
    let mut discarder = None;
    for item in c.candidates.iter().filter(|item| item.legal) {
        let o = g.object(item.id)?;
        if o.zone != Zone::Hand || o.name.as_str() != item.name || g.is_face_down(item.id) {
            return None;
        }
        if discarder.replace(o.owner).is_some_and(|d| d != o.owner) {
            return None;
        }
        if !valid.contains(&item.id) {
            valid.push(item.id);
        }
    }
    if !g.are_opponents(c.player, discarder?) {
        return None;
    }
    let max = c.max.unwrap_or(valid.len()).min(valid.len());
    let mut good: Vec<_> = valid
        .iter()
        .copied()
        .filter(|&id| {
            g.object(id)
                .is_some_and(|o| !tribute::discard_me_by_opp(o) && tribute::discard_me(o).is_none())
        })
        .collect();
    if good.is_empty() {
        good = valid;
    }
    let creature = filter.card_types.contains(&CardType::Creature)
        && !filter.excluded_card_types.contains(&CardType::Creature);
    let chosen = if c.min == 1 && max == 1 && creature {
        let mut best: Option<(ObjectId, i32)> = None;
        for &id in &good {
            let v = body(g, id).value;
            if g.object(id).is_some_and(|o| o.is_creature()) && best.is_none_or(|(_, b)| v > b) {
                best = Some((id, v));
            }
        }
        vec![best?.0]
    } else {
        // Forge fills a shortfall of good cards at random, which is not
        // ported. The rules-text length order of equal mana values is not
        // either; those keep hand order.
        if good.len() < c.min {
            return None;
        }
        good.sort_by_key(|&id| std::cmp::Reverse(g.object(id).map_or(0, mana_value)));
        good.truncate(max);
        good
    };
    let mut menu = c.clone();
    menu.candidates.retain(|item| chosen.contains(&item.id));
    fallback::objects(g, &menu)?;
    Some(chosen)
}

// Every instruction list of a program, outermost first, so the patterns
// below can compare an instruction with the one that follows it.
fn lists<'a>(effects: &'a [Effect], out: &mut Vec<&'a [Effect]>, depth: u8) {
    if depth > 16 {
        return;
    }
    out.push(effects);
    for e in effects {
        let e = cards::instruction(e);
        if let Some(x) = e.downcast_ref::<SequenceEffect>() {
            lists(&x.effects, out, depth + 1);
        } else if let Some(x) = e.downcast_ref::<ConditionalEffect>() {
            lists(&x.if_true, out, depth + 1);
            lists(&x.if_false, out, depth + 1);
        } else if let Some(x) = e.downcast_ref::<ForPlayersEffect>() {
            lists(&x.effects, out, depth + 1);
        } else if let Some(x) = e.downcast_ref::<RepeatEffectsEffect>() {
            lists(&x.effects, out, depth + 1);
        } else if let Some(x) = e.downcast_ref::<MayEffect>() {
            lists(&x.effects, out, depth + 1);
        } else if let Some(x) = e.downcast_ref::<IfEffect>() {
            lists(&x.then, out, depth + 1);
            lists(&x.else_, out, depth + 1);
        }
    }
}

fn program_lists(program: &ResolutionProgram) -> Vec<&[Effect]> {
    let mut out = vec![];
    for segment in &program.segments {
        lists(&segment.default_effects, &mut out, 0);
    }
    out
}

// An instruction and the result id it records. cards::instruction looks
// through WithIdEffect, so the id is read on the way down.
fn with_id(mut e: &Effect) -> (Option<ironsmith_core::effect::EffectId>, &Effect) {
    let mut id = None;
    for _ in 0..32 {
        if let Some(w) = e.downcast_ref::<WithIdEffect>() {
            id = Some(w.id);
            e = &w.effect;
        } else if let Some(inner) = e.transparent_child_effect() {
            e = inner;
        } else {
            break;
        }
    }
    (id, e)
}

fn discard_of(e: &Effect) -> Option<(&DiscardEffect, Option<ironsmith_core::effect::EffectId>)> {
    let (id, e) = with_id(e);
    Some((e.downcast_ref::<DiscardEffect>()?, id))
}

/// The DiscardUncastableAndExcess spells (Illuminate History, Fervent
/// Mastery and Last Rites): a spell in which one player discards any number
/// of cards and then draws exactly that many, or after which a target
/// player reveals their hand to lose that many cards. The same words on a
/// triggered or activated ability (Cavalier of Flame) carry no AILogic.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Excess {
    // The discarding player is the caster rather than an opponent.
    own: bool,
    // Last Rites: the opposing discard targets a player with cards.
    targeted: bool,
}

impl Excess {
    pub(super) fn read(program: &ResolutionProgram) -> Option<Self> {
        let mut found = None;
        for list in program_lists(program) {
            for (i, e) in list.iter().enumerate() {
                let Some((d, id)) = discard_of(e) else {
                    continue;
                };
                if !d.any_number || d.random || d.card_filter.is_some() {
                    continue;
                }
                let own = match d.player {
                    PlayerFilter::You => true,
                    PlayerFilter::Opponent => false,
                    _ => continue,
                };
                let Some(next) = list.get(i + 1).map(cards::instruction) else {
                    continue;
                };
                let shape = if let Some(draw) = next.downcast_ref::<DrawCardsEffect>() {
                    let that_many = matches!(draw.count.unhinted(),
                        Value::EffectMetric { effect_id, metric: ironsmith_core::value_model::EffectMetric::Count, .. }
                            if Some(*effect_id) == id);
                    (that_many && draw.player == d.player).then_some(Self {
                        own,
                        targeted: false,
                    })
                } else if next.0.effect_kind() == K::LookAtHandEffect && own {
                    Some(Self {
                        own,
                        targeted: true,
                    })
                } else {
                    None
                };
                if shape.is_some() {
                    if found.is_some() {
                        return None;
                    }
                    found = shape;
                }
            }
        }
        found
    }
}

/// The Excess shape of one card face. An aftermath half (Chance of
/// Leave // Chance, CR 702.127a) carries the same words but Forge scripts
/// no AILogic on it, so it is a plain any-number discard.
pub(super) fn face(
    abilities: &[ironsmith::Ability],
    program: &ResolutionProgram,
) -> Option<Excess> {
    if graveyard_only(abilities) {
        return None;
    }
    Excess::read(program)
}

// "Cast this spell only from your graveyard", the restriction aftermath
// compiles to.
fn graveyard_only(abilities: &[ironsmith::Ability]) -> bool {
    abilities.iter().any(|a| {
        let AbilityKind::Static(s) = &a.kind else {
            return false;
        };
        s.this_spell_cast_restriction_kind().is_some_and(|k| {
            matches!(
                k.condition,
                Some(
                    ironsmith::static_abilities::ThisSpellCastCondition::Condition(
                        ironsmith_core::Condition::SourceIsInZone(Zone::Graveyard)
                    )
                )
            )
        })
    })
}

// Whether the Excess shape on this object, on its current face or on its
// linked half, belongs to an aftermath half.
fn aftermath(g: &GameState, o: &Object) -> bool {
    let excluded = |abilities: &[ironsmith::Ability], program: Option<&ResolutionProgram>| {
        program.is_some_and(|program| {
            Excess::read(program).is_some() && face(abilities, program).is_none()
        })
    };
    excluded(&o.abilities, o.spell_effect.as_deref())
        || g.linked_face_definition_by_name_or_id(o.other_face_name.as_deref(), o.other_face)
            .is_some_and(|d| excluded(&d.abilities, d.spell_effect.as_ref()))
}

// ComputerUtilMana.hasEnoughManaSourcesToCast for a card's spell, counting
// each mana source as one mana. getAvailableManaSources also lists the
// cards in hand with mana abilities, so lands in hand count. Each source
// tried rolls the mana
// reservation chance (isManaSourceReserved), which every profile sets to
// 100: a card rolls for its mana value or for every source.
fn castable(g: &GameState, p: PlayerId, o: &Object, memory: &mut Memory) -> bool {
    let produces =
        |x: &Object| production::Production::from(x, &cards::features(x), false).maximum > 0;
    let field = g
        .battlefield
        .iter()
        .filter(|&&s| g.current_controller(s) == Some(p) && g.object(s).is_some_and(produces))
        .count();
    let hand = g.players[p.index()]
        .hand
        .iter()
        .filter(|&&s| g.object(s).is_some_and(produces))
        .count();
    let sources = (field + hand) as i32;
    let value = mana_value(o);
    for _ in 0..value.min(sources) {
        let _reserve = memory.percent_roll();
    }
    value <= sources
}

// The hand walk of DiscardUncastableAndExcess. It returns the cards
// getCardsToDiscard selects and DiscardAi's count, which adds a creature
// we can't cast twice when it fits under the largest hand. Both compare
// with the largest hand of any player, including our own.
fn uncastable_and_excess(
    g: &GameState,
    p: PlayerId,
    source: Option<ObjectId>,
    memory: &mut Memory,
) -> (Vec<ObjectId>, usize) {
    let hand = &g.players[p.index()].hand;
    let lands = hand
        .iter()
        .filter(|&&id| g.object(id).is_some_and(|o| o.is_land()))
        .count();
    let largest = g.players.iter().map(|q| q.hand.len()).max().unwrap_or(0);
    let (mut chosen, mut count) = (Vec::new(), 0);
    for &id in hand {
        let Some(o) = g.object(id) else { continue };
        if Some(id) == source {
            continue;
        }
        let land = o.is_land();
        if o.card_types.contains(&CardType::Creature) && !castable(g, p, o, memory) {
            chosen.push(id);
            count += 1;
        }
        // A land has no spell to cast, so only five lands in hand make it
        // excess.
        if (land && lands >= 5) || (!land && !castable(g, p, o, memory)) {
            if chosen.len() < largest && !chosen.contains(&id) {
                chosen.push(id);
            }
            if count < largest {
                count += 1;
            }
        }
    }
    (chosen, count)
}

// DiscardAi.checkApiLogic for a DiscardUncastableAndExcess spell, then the
// chkDrawback of its draw (DrawAi.targetAI for zero cards) or of the
// targeted discard (discardTargetAI).
fn excess(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    shape: Excess,
    plan: &mut Plan,
    memory: &mut Memory,
) -> Option<i32> {
    if !shape.own {
        return None;
    }
    let (_, count) = uncastable_and_excess(g, p, Some(id), memory);
    if count == 0 || !matches!(g.turn.phase, Phase::NextMain | Phase::Ending) {
        return Some(0);
    }
    let me = &g.players[p.index()];
    if shape.targeted {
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
        let cause = EventCause::from_spell_resolution(id, p);
        let choices: Vec<_> = opponents(g, p)
            .filter(|op| {
                !op.hand.is_empty()
                    && g.can_discard_with_cause(op.id, &cause)
                    && req.legal_targets.contains(&Target::Player(op.id))
            })
            .map(|op| Target::Player(op.id))
            .collect();
        if choices.is_empty() {
            return Some(0);
        }
        let mut order: Vec<_> = (0..choices.len()).collect();
        memory.shuffle_modes(&mut order);
        plan.announcement.targets = Some(vec![choices[order[0]]]);
    } else {
        // The drawback is not a spell, so the hand still counts this card.
        let max_hand = if me.max_hand_size < 0 {
            usize::MAX
        } else {
            me.max_hand_size as usize
        };
        // DrawAi.targetAI for zero cards: near an empty library only a
        // Laboratory Maniac effect that can win keeps the spell.
        if me.library.len() <= 3 {
            if !(spell::threat::wins_from_empty_library(g, p) && g.can_win_game(p)) {
                return Some(0);
            }
        } else if me.hand.len() > max_hand {
            return Some(0);
        }
    }
    Some(600)
}

/// The cards to discard for a DiscardUncastableAndExcess spell, for its
/// caster or the opponent who discards (Fervent Mastery).
pub(super) fn any_number(
    g: &GameState,
    c: &SelectObjectsContext,
    memory: &mut Memory,
) -> Option<Vec<ObjectId>> {
    if c.min != 0 || !c.description.ends_with(" to discard") {
        return None;
    }
    let source = g.object(c.source?)?;
    if !source
        .card_types
        .iter()
        .any(|t| matches!(t, CardType::Instant | CardType::Sorcery))
    {
        return None;
    }
    Excess::read(source.spell_effect.as_deref()?)?;
    if aftermath(g, source) {
        return None;
    }
    let (chosen, _) = uncastable_and_excess(g, c.player, None, memory);
    let legal: Vec<_> = chosen
        .into_iter()
        .filter(|&id| c.candidates.iter().any(|x| x.legal && x.id == id))
        .take(c.max.unwrap_or(usize::MAX))
        .collect();
    let mut menu = c.clone();
    menu.candidates.retain(|item| legal.contains(&item.id));
    if !legal.is_empty() {
        fallback::objects(g, &menu)?;
    }
    Some(legal)
}

/// DrawAi.canLoot for "draw N cards, then discard M cards": DiscardAi's
/// chkDrawback accepts an untargeted discard, so the loot itself decides.
/// The count is that of a fixed discard by the drawing player.
pub(super) fn rider(e: &Effect) -> Option<i32> {
    let (d, _) = discard_of(e)?;
    if d.player != PlayerFilter::You || d.any_number || d.random || d.card_filter.is_some() {
        return None;
    }
    Some(d.count.constant_integer()?.clamp(0, 10_000) as i32)
}

pub(super) fn can_loot(g: &GameState, p: PlayerId, id: ObjectId, draw: i64, discard: i32) -> bool {
    let me = &g.players[p.index()];
    let spell = g.object(id).is_some_and(|o| o.zone == Zone::Hand);
    let hand = me.hand.len() as i64 - i64::from(spell);
    let discard = i64::from(discard);
    !(hand == 0 && draw == discard) && hand + draw >= discard
}

/// UnlessAtLife.N (Professor Onyx): "each opponent may discard a card;
/// each one who doesn't loses N life". getCardsToDiscard raises the
/// minimum to one card at or below twice that loss, Onyx's threshold.
/// Only a loop over the source controller's opponents qualifies, and only
/// for an opponent's prompt: "each player may discard ..." (The Death of
/// Gwen Stacy) is Forge's GenericChoice, not UnlessAtLife.
pub(super) fn confirm(g: &GameState, c: &BooleanContext) -> Option<bool> {
    if c.revealed_piles.is_some() || c.friend_candidate.is_some() {
        return None;
    }
    let source = g.object(c.source?)?;
    let controller = g.current_controller(source.id)?;
    if !opponents(g, controller).any(|op| op.id == c.player) {
        return None;
    }
    let loss = unless_at_life(&source.abilities)?;
    Some(g.players[c.player.index()].life <= 2 * loss)
}

/// The life loss N of an UnlessAtLife.N ability among these.
pub(super) fn unless_at_life(abilities: &[ironsmith::Ability]) -> Option<i32> {
    abilities.iter().find_map(|a| {
        let program = match &a.kind {
            AbilityKind::Activated(act) => &act.effects,
            AbilityKind::Triggered(t) => &t.effects,
            _ => return None,
        };
        program_lists(program).into_iter().find_map(opponent_loss)
    })
}

// The unless-loss pair directly inside a loop over each opponent.
fn opponent_loss(list: &[Effect]) -> Option<i32> {
    list.iter().find_map(|e| {
        let each = cards::instruction(e).downcast_ref::<ForPlayersEffect>()?;
        if each.filter != PlayerFilter::Opponent {
            return None;
        }
        unless_loss(&each.effects).or_else(|| {
            let [one] = each.effects.as_slice() else {
                return None;
            };
            unless_loss(
                &cards::instruction(one)
                    .downcast_ref::<SequenceEffect>()?
                    .effects,
            )
        })
    })
}

fn unless_loss(list: &[Effect]) -> Option<i32> {
    let [offer, refused] = list else { return None };
    let (Some(id), offer) = with_id(offer) else {
        return None;
    };
    let may = offer.downcast_ref::<MayEffect>()?;
    let [one] = may.effects.as_slice() else {
        return None;
    };
    let (d, _) = discard_of(one)?;
    let refused = cards::instruction(refused).downcast_ref::<IfEffect>()?;
    let [lose] = refused.then.as_slice() else {
        return None;
    };
    let lose = cards::instruction(lose).downcast_ref::<LoseLifeEffect>()?;
    (may.decider == Some(PlayerFilter::IteratedPlayer)
        && d.player == PlayerFilter::IteratedPlayer
        && d.count.constant_integer() == Some(1)
        && !d.any_number
        && !d.random
        && refused.condition == id
        && matches!(refused.predicate, EffectPredicate::DidNotHappen)
        && refused.else_.is_empty()
        && matches!(
            lose.player.base(),
            ChooseSpec::Player(PlayerFilter::IteratedPlayer)
        ))
    .then(|| {
        lose.amount
            .constant_integer()
            .map(|n| n.clamp(0, 10_000) as i32)
    })
    .flatten()
    .filter(|&n| n > 0)
}

// AILogic Always (Mox Diamond): an optional discard that replaces the
// source entering the battlefield raises the minimum to one card.
fn always(g: &GameState, c: &SelectObjectsContext) -> bool {
    c.min == 0
        && c.max == Some(1)
        && c.source
            .and_then(|id| g.object(id))
            .is_some_and(|o| o.has_static_ability_id(Key::DiscardOrRedirectReplacement))
}
