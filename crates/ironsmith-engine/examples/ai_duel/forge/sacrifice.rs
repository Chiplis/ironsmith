// SPDX-License-Identifier: GPL-3.0-or-later
//! SacrificeAi, SacrificeAllAi and the RaidingParty logic of DestroyAllAi.
//! The shape comes from compiled instructions: the players who sacrifice
//! (a target player, each player, each opponent or the controller), the
//! permanents they choose from, the amount, a sacrifice of everything that
//! matches a filter, damage equal to the sacrificed creature's power
//! (AILogic$ Lethal), tokens for each creature sacrificed (HellionEruption)
//! and lands that tapped creatures protect from a sweeper (RaidingParty).
//! Destroy$ True is a target player's choice that is then destroyed.
//! See NOTICE.md.
use super::*;
use ironsmith::effects::{
    ChooseObjectsEffect, DestroyEffect, DestroyNoRegenerationEffect, ForPlayersEffect, MayEffect,
    RepeatEffectsEffect, SequenceEffect, TapEffect, TargetOnlyEffect,
};
use ironsmith::{ObjectFilter, PlayerFilter};
use ironsmith_core::SacrificePlayerEffect;

/// Who sacrifices: Forge's ValidTgts$ Player and the Defined$ values.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Who {
    Target,
    Each,
    Opponents,
    You,
}

#[derive(Clone, Debug)]
struct Shape {
    who: Who,
    // SacValid$: the permanents chosen for the sacrifice.
    valid: ObjectFilter,
    // Amount$, absent for an X paid with the spell.
    amount: Option<u32>,
    // SacrificeAll: every matching permanent is sacrificed.
    all: bool,
    // AILogic$ Lethal: damage equal to the sacrificed creature's power.
    lethal: bool,
    // AILogic$ HellionEruption: a token for each creature sacrificed.
    hellion: bool,
    // Destroy$ True: the chosen permanents are destroyed, not sacrificed.
    destroy: bool,
}

// Destroy$ True: a target player chooses permanents they control and
// the chosen permanents are destroyed (Imperial Edict, Wei Assassins).
fn destroyed_choice(e: &Effect, c: &ChooseObjectsEffect) -> bool {
    let spec = e
        .downcast_ref::<DestroyEffect>()
        .map(|d| &d.spec)
        .or_else(|| {
            e.downcast_ref::<DestroyNoRegenerationEffect>()
                .map(|d| &d.spec)
        });
    matches!(
        c.chooser,
        PlayerFilter::Target(_) | PlayerFilter::AliasedTarget(_)
    ) && spec.is_some_and(|s| matches!(s.base(), ChooseSpec::Tagged(t) if *t == c.tag))
}

// Instructions that only wrap the sacrifice. Tags and identifiers are
// transparent to cards::instruction.
fn wrapped(e: &Effect) -> Option<Vec<&Effect>> {
    let s = cards::instruction(e).downcast_ref::<SequenceEffect>()?;
    Some(s.effects.iter().collect())
}

fn flatten<'a>(
    effects: impl IntoIterator<Item = &'a Effect>,
    depth: u8,
    out: &mut Vec<&'a Effect>,
) {
    for e in effects {
        if depth < 16
            && let Some(children) = wrapped(e)
        {
            flatten(children, depth + 1, out);
        } else {
            out.push(cards::instruction(e));
        }
    }
}

fn visit(e: &Effect, depth: u8, f: &mut dyn FnMut(&Effect)) {
    if depth > 24 {
        return;
    }
    let e = cards::instruction(e);
    f(e);
    e.visit_child_effects(&mut |child| visit(child, depth + 1, f));
}

fn each(program: &ResolutionProgram, f: &mut dyn FnMut(&Effect)) {
    for e in program.segments.iter().flat_map(|s| &s.default_effects) {
        visit(e, 0, f);
    }
}

fn lethal(program: &ResolutionProgram) -> bool {
    let mut found = false;
    each(program, &mut |e| {
        found |= e
            .downcast_ref::<ironsmith::DealDamageEffect>()
            .is_some_and(|d| {
                matches!(d.amount.unhinted(), ironsmith::Value::PowerOf(s)
                    if matches!(s.base(), ChooseSpec::Tagged(_)))
            });
    });
    found
}

// The sacrifice, in the order the instructions resolve. Player targets
// and the choice of the sacrificed permanents may precede it; anything
// else first makes the program a different API.
fn read(program: &ResolutionProgram) -> Option<Shape> {
    let mut top = vec![];
    flatten(
        program.segments.iter().flat_map(|s| &s.default_effects),
        0,
        &mut top,
    );
    let mut choice: Option<&ChooseObjectsEffect> = None;
    let mut each: Option<&PlayerFilter> = None;
    let mut list = top.clone();
    let mut index = 0;
    let found = loop {
        let e = *list.get(index)?;
        index += 1;
        if let Some(t) = e.downcast_ref::<TargetOnlyEffect>()
            && matches!(t.target.base(), ChooseSpec::Player(_))
        {
            continue;
        }
        if let Some(c) = e.downcast_ref::<ChooseObjectsEffect>() {
            choice = Some(c);
            continue;
        }
        if let Some(f) = e.downcast_ref::<ForPlayersEffect>()
            && each.is_none()
        {
            each = Some(&f.filter);
            let mut inner = vec![];
            flatten(f.effects.iter(), 0, &mut inner);
            list = inner;
            index = 0;
            continue;
        }
        if let Some(c) = choice
            && each.is_none()
            && destroyed_choice(e, c)
        {
            let amount = if c.count.dynamic_x {
                None
            } else {
                Some(u32::try_from(c.count.max?).ok()?)
            };
            return Some(Shape {
                who: Who::Target,
                valid: c.filter.clone(),
                amount,
                all: false,
                lethal: false,
                hellion: false,
                destroy: true,
            });
        }
        break e.downcast_ref::<SacrificePlayerEffect>()?;
    };
    let hellion = top
        .iter()
        .any(|e| e.0.effect_kind() == K::CreateTokenEffect);
    let who = match (&found.player, each) {
        (PlayerFilter::You, None) => Who::You,
        (PlayerFilter::IteratedPlayer, Some(PlayerFilter::Any)) => Who::Each,
        (PlayerFilter::IteratedPlayer, Some(PlayerFilter::Opponent)) => Who::Opponents,
        (PlayerFilter::Target(_) | PlayerFilter::AliasedTarget(_), None) => Who::Target,
        _ => return None,
    };
    if let Some(c) = choice {
        // The chosen permanents are the ones sacrificed, not those kept.
        if !found.filter.tagged_constraints.iter().any(|t| {
            use ironsmith_core::TaggedOpbjectRelation as R;
            t.tag == c.tag
                && matches!(
                    t.relation,
                    R::IsTaggedObject
                        | R::SameObjectId
                        | R::IsTaggedObjectSacrificedAsSourceEntered
                )
        }) {
            return None;
        }
        let amount = if c.count.dynamic_x {
            None
        } else {
            Some(u32::try_from(found.count.constant_integer()?).ok()?)
        };
        return Some(Shape {
            who,
            valid: c.filter.clone(),
            amount,
            all: false,
            lethal: lethal(program),
            hellion: false,
            destroy: false,
        });
    }
    // Sacrifice every permanent matching the counted filter.
    let ironsmith::Value::Count(filter) = &found.count else {
        return None;
    };
    (who == Who::You).then(|| Shape {
        who,
        valid: (**filter).clone().into(),
        amount: None,
        all: true,
        lethal: false,
        hellion,
        destroy: false,
    })
}

// CardLists.getValidCards on one player's battlefield.
fn valid(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    filter: &ObjectFilter,
    owner: PlayerId,
) -> Vec<ObjectId> {
    let mut f = filter.clone();
    f.controller = None;
    f.zone = Some(Zone::Battlefield);
    let mut decisions = ironsmith::decision::SelectFirstDecisionMaker;
    let ctx = EffectContext::new(id, p, &mut decisions);
    let all = resolve_objects_from_spec(g, &ChooseSpec::All(f), &ctx).unwrap_or_default();
    g.battlefield
        .iter()
        .copied()
        .filter(|x| all.contains(x) && g.current_controller(*x) == Some(owner))
        .collect()
}

fn sac_me(g: &GameState, id: ObjectId) -> Option<u8> {
    g.object(id).and_then(tribute::sac_me)
}

// Player.getStrongestOpponent and PlayerCollection.max: the first
// opponent with the highest life.
fn strongest<'a>(
    g: &'a GameState,
    p: PlayerId,
    legal: Option<&[PlayerId]>,
) -> Option<&'a ironsmith::Player> {
    let mut best: Option<&ironsmith::Player> = None;
    for o in opponents(g, p).filter(|o| legal.is_none_or(|l| l.contains(&o.id))) {
        if best.is_none_or(|b| o.life > b.life) {
            best = Some(o);
        }
    }
    best
}

fn lethal_creature(g: &GameState, p: PlayerId, id: ObjectId) -> bool {
    let power = g.calculated_power(id).unwrap_or_default();
    opponents(g, p).any(|op| g.can_lose_life(op.id) && g.can_lose_game(op.id) && power >= op.life)
        || g.battlefield.iter().any(|&other| {
            g.current_controller(other)
                .is_some_and(|q| g.are_opponents(p, q))
                && g.calculated_card_types(other).contains(&CardType::Creature)
                && !g.object_has_static_ability_id(other, Key::Indestructible)
                && power >= g.calculated_toughness(other).unwrap_or_default()
        })
}

struct Decision {
    yes: bool,
    target: Option<PlayerId>,
    x: Option<u32>,
}

// SacrificeAi.sacrificeTgtAI.
fn sacrifice(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    shape: &Shape,
    legal: &[PlayerId],
    trigger: bool,
    mandatory: bool,
) -> Decision {
    let mut d = Decision {
        yes: false,
        target: None,
        x: None,
    };
    if shape.who == Who::Target {
        let Some(opp) = strongest(g, p, Some(legal)) else {
            if mandatory && legal.contains(&p) {
                d.target = Some(p);
                d.yes = true;
            }
            return d;
        };
        d.target = Some(opp.id);
        if mandatory {
            d.yes = true;
            return d;
        }
        // Forge calculates the amount before choosing X, so X counts as 0.
        let amount = shape.amount.unwrap_or(0);
        let list = valid(g, p, id, &shape.valid, opp.id);
        if list.iter().any(|&c| sac_me(g, c).is_some_and(|n| n > 3)) {
            return d;
        }
        let list: Vec<_> = if shape.destroy {
            // The opponent may choose an indestructible permanent.
            if list
                .iter()
                .any(|&c| g.object_has_static_ability_id(c, Key::Indestructible))
            {
                return d;
            }
            list
        } else {
            list.into_iter()
                .filter(|&c| g.can_be_sacrificed(c))
                .collect()
        };
        if list.is_empty() {
            return d;
        }
        if shape.amount.is_none() {
            // The maximum affordable X. Forge's choice is limited by the
            // amount calculated before it, which is always 0.
            d.x = Some(payable_x(g, p, id, 99, None).unwrap_or(0));
        }
        if !trigger && (list.len() as u32) < amount.div_ceil(2) {
            return d;
        }
    }
    match shape.who {
        Who::Target | Who::Each => (),
        Who::Opponents if !trigger => (),
        Who::Opponents => {
            d.yes = true;
            return d;
        }
        Who::You => {
            for c in valid(g, p, id, &shape.valid, p) {
                if shape.lethal {
                    d.yes = sac_me(g, c).is_some() || lethal_creature(g, p, c);
                    return d;
                }
                if sac_me(g, c).is_some() || body(g, c).value <= 135 {
                    d.yes = true;
                    return d;
                }
            }
            return d;
        }
    }
    // Both players sacrifice: only when the strongest opponent has the
    // full amount.
    let amount = shape.amount.unwrap_or(0) as usize;
    d.yes =
        strongest(g, p, None).is_some_and(|o| valid(g, p, id, &shape.valid, o.id).len() >= amount);
    d
}

// The DestroyAllAi predicate: permanents that survive or want to die.
fn doomed(g: &GameState, id: ObjectId) -> bool {
    let b = body(g, id);
    !(g.object_has_static_ability_id(id, Key::Indestructible)
        || b.shield
        || sac_me(g, id).is_some())
}

/// The protected sweeper of Raiding Party: each player taps creatures
/// to choose lands that survive. The tapping filter, the lands saved per
/// creature and the destroyed lands come from the compiled instructions.
struct Party {
    savers: ObjectFilter,
    per: usize,
    lands: ObjectFilter,
}

fn party(program: &ResolutionProgram) -> Option<Party> {
    let (mut savers, mut per, mut lands) = (None, None, None);
    each(program, &mut |e| {
        if let Some(t) = e.downcast_ref::<TapEffect>()
            && let ChooseSpec::Object(f) = t.target.base()
            && f.untapped
            && f.card_types.contains(&CardType::Creature)
        {
            savers.get_or_insert_with(|| f.clone());
        }
        if let Some(r) = e.downcast_ref::<RepeatEffectsEffect>() {
            for child in &r.effects {
                if let Some(c) = cards::instruction(child).downcast_ref::<ChooseObjectsEffect>() {
                    per = c.count.max;
                }
            }
        }
        if let Some(d) = e.downcast_ref::<DestroyEffect>()
            && let ChooseSpec::All(f) = d.spec.base()
            && !f.subtypes.is_empty()
            && !f.tagged_constraints.is_empty()
        {
            lands.get_or_insert_with(|| f.clone());
        }
    });
    Some(Party {
        savers: savers?,
        per: per?,
        lands: lands?,
    })
}

fn untapped_savers(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    f: &ObjectFilter,
    owner: PlayerId,
) -> usize {
    let mut f = f.clone();
    f.untapped = false;
    valid(g, p, id, &f, owner)
        .into_iter()
        .filter(|&c| !g.is_tapped(c))
        .count()
}

fn creatures(g: &GameState, owner: PlayerId) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&c| {
            g.current_controller(c) == Some(owner)
                && g.calculated_card_types(c).contains(&CardType::Creature)
        })
        .collect()
}

fn creature_list(g: &GameState, ids: &[ObjectId]) -> i64 {
    ids.iter().map(|&c| i64::from(body(g, c).value)).sum()
}

fn permanent_list(g: &GameState, ids: &[ObjectId]) -> i64 {
    ids.iter()
        .filter_map(|&c| g.object(c))
        .map(|o| i64::from(mana_value(o) + 1))
        .sum()
}

// DestroyAllAi.doMassRemovalLogic with AILogic$ RaidingParty for a sweeper
// of lands only.
fn raiding(g: &GameState, p: PlayerId, id: ObjectId, party: &Party) -> bool {
    let Some(opponent) = opponents(g, p).next().map(|o| o.id) else {
        return false;
    };
    let threshold = 200 / opponents(g, p).count().max(1) as i64;
    let mut lands = party.lands.clone();
    lands.tagged_constraints.clear();
    let opplist: Vec<_> = valid(g, p, id, &lands, opponent)
        .into_iter()
        .filter(|&c| doomed(g, c))
        .collect();
    let ailist: Vec<_> = valid(g, p, id, &lands, p)
        .into_iter()
        .filter(|&c| doomed(g, c))
        .collect();
    if opplist.is_empty() {
        return false;
    }
    let ai_saves = (untapped_savers(g, p, id, &party.savers, p) * party.per).min(ailist.len());
    let opp_saves = opponents(g, p)
        .map(|o| untapped_savers(g, p, id, &party.savers, o.id))
        .sum::<usize>()
        * party.per;
    let opp_saves = opp_saves.min(opplist.len());
    if opp_saves < opplist.len() && ailist.len() - ai_saves < opplist.len() - opp_saves {
        return true;
    } else if ai_saves < ailist.len() && opplist.len() - opp_saves < ailist.len() - ai_saves {
        return false;
    }
    let only_lands = |ids: &[ObjectId]| {
        ids.iter()
            .all(|&c| g.calculated_card_types(c).contains(&CardType::Land))
    };
    if !(only_lands(&opplist) && only_lands(&ailist)) {
        return permanent_list(g, &ailist) + 3 < permanent_list(g, &opplist);
    }
    if tribute::land_recursion(g, p) && !tribute::land_recursion(g, opponent) {
        return true;
    }
    let theirs = creatures(g, opponent);
    if !theirs.is_empty()
        && creature_list(g, &creatures(g, p)) < creature_list(g, &theirs) + threshold
    {
        return false;
    }
    permanent_list(g, &ailist) <= permanent_list(g, &opplist) + 1
}

fn legal_players(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
) -> Option<Vec<PlayerId>> {
    let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
        g,
        program,
        p,
        Some(id),
        None,
    );
    match reqs.as_slice() {
        [] => Some(vec![]),
        [req] => req
            .legal_targets
            .iter()
            .map(|t| match t {
                Target::Player(q) => Some(*q),
                _ => None,
            })
            .collect(),
        _ => None,
    }
}

/// The handler decision for a spell or activation whose first
/// instruction is a sacrifice, or for Raiding Party's protected sweeper.
pub(super) fn score(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    plan: &mut Plan,
) -> Option<i32> {
    if !plan.modes.is_empty() {
        return None;
    }
    if let Some(party) = party(program) {
        return Some(if raiding(g, p, id, &party) { 500 } else { 0 });
    }
    let shape = read(program)?;
    if shape.all {
        // SacrificeAllAi: HellionEruption, then doMassRemovalLogic, which
        // needs opposing permanents among those sacrificed.
        let own = creatures(g, p);
        if shape.hellion && (own.len() < 5 || own.len() as i64 * 150 < creature_list(g, &own)) {
            return Some(0);
        }
        let ours = matches!(shape.valid.controller, Some(PlayerFilter::You));
        let hit = !ours
            && opponents(g, p).any(|o| {
                valid(g, p, id, &shape.valid, o.id)
                    .into_iter()
                    .any(|c| doomed(g, c))
            });
        return if hit { None } else { Some(0) };
    }
    let legal = legal_players(g, p, id, program)?;
    let d = sacrifice(g, p, id, &shape, &legal, false, false);
    if !d.yes {
        return Some(0);
    }
    if let Some(who) = d.target {
        plan.announcement.targets = Some(vec![Target::Player(who)]);
    }
    if let Some(x) = d.x {
        plan.pay_x = Some(x);
    }
    Some(500)
}

/// doTrigger for a sacrifice or sweeper trigger with no cost. A leading
/// "you may" makes the trigger optional.
// Exercised by the reference comparison. IronSmith asks the yes/no
// question of an optional trigger through choices::boolean.
#[cfg_attr(not(test), allow(dead_code))]
pub(in super::super) fn trigger(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    mandatory: bool,
    memory: &mut Memory,
) -> Option<bool> {
    if let Some(shape) = read(program) {
        if shape.all {
            return None;
        }
        let legal = legal_players(g, p, id, program)?;
        let d = sacrifice(g, p, id, &shape, &legal, true, mandatory);
        return Some(d.yes || mandatory);
    }
    // DestroyAllAi.doTriggerNoCost: mandatory sweeps always resolve, an
    // optional one uses doMassRemovalLogic.
    let first = program
        .segments
        .iter()
        .flat_map(|s| &s.default_effects)
        .map(cards::instruction)
        .next()?;
    let inner = first.downcast_ref::<MayEffect>();
    let sweep = inner.map_or(first, |m| {
        m.effects.first().map_or(first, cards::instruction)
    });
    if !matches!(
        sweep.0.effect_kind(),
        K::DestroyEffect | K::DestroyNoRegenerationEffect
    ) {
        return None;
    }
    if mandatory {
        return Some(true);
    }
    Some(program_score(g, p, id, program, false, None, memory).0 > 0)
}

/// SacrificeAi.doSacOneEachLogic: for each player, the target sacrificed
/// from the candidates that player controls. The best opposing permanent,
/// preferring those that can be sacrificed, and our worst permanent other
/// than the source, preferring cheap creatures and SacMe permanents.
// Exercised by the reference comparison. No compiled shape selects it yet.
#[cfg_attr(not(test), allow(dead_code))]
pub(in super::super) fn sac_one_each(
    g: &GameState,
    p: PlayerId,
    host: ObjectId,
    candidates: &[ObjectId],
    memory: &mut Memory,
) -> Vec<ObjectId> {
    let mut out = vec![];
    for who in &g.players {
        let targetable: Vec<_> = candidates
            .iter()
            .copied()
            .filter(|&c| g.current_controller(c) == Some(who.id))
            .collect();
        if targetable.is_empty() {
            continue;
        }
        let chosen = if g.are_opponents(p, who.id) {
            let priority: Vec<_> = targetable
                .iter()
                .copied()
                .filter(|&c| g.can_be_sacrificed(c))
                .collect();
            evaluate::best(
                g,
                if priority.is_empty() {
                    &targetable
                } else {
                    &priority
                },
                memory,
            )
        } else {
            let priority: Vec<_> = targetable
                .iter()
                .copied()
                .filter(|&c| {
                    g.can_be_sacrificed(c)
                        && c != host
                        && (sac_me(g, c).is_some()
                            || g.calculated_card_types(c).contains(&CardType::Creature)
                                && body(g, c).value <= 135)
                })
                .collect();
            if !priority.is_empty() {
                tribute::worst(g, &priority)
            } else {
                let rest: Vec<_> = targetable.iter().copied().filter(|&c| c != host).collect();
                if rest.is_empty() {
                    Some(host)
                } else {
                    worst_biased(g, &rest)
                }
            }
        };
        out.extend(chosen);
    }
    out
}

// getWorstPermanentAI with the enchantment, land and artifact biases.
fn worst_biased(g: &GameState, ids: &[ObjectId]) -> Option<ObjectId> {
    let of = |t: CardType| -> Vec<ObjectId> {
        ids.iter()
            .copied()
            .filter(|&c| g.calculated_card_types(c).contains(&t))
            .collect()
    };
    for t in [CardType::Enchantment, CardType::Artifact, CardType::Land] {
        let list = of(t);
        if !list.is_empty() {
            return exile::worst_noncreature(g, &list);
        }
    }
    tribute::worst(g, ids)
}

/// SacrificeAi.willPayUnlessCost: with several payers, the AI never pays
/// for an opponent's sacrifice (Icy Prison). The rest is the default.
pub(in super::super) fn refuses_unless(
    g: &GameState,
    payer: PlayerId,
    controller: PlayerId,
    several: bool,
    effects: &[Effect],
) -> bool {
    several && unless_consequences(effects) && g.are_opponents(controller, payer)
}

/// The consequences of an unless cost that SacrificeAi handles: the
/// choice of the sacrificed permanents and the sacrifice.
pub(in super::super) fn unless_consequences(effects: &[Effect]) -> bool {
    let kinds: Vec<_> = effects
        .iter()
        .map(|e| cards::instruction(e).0.effect_kind())
        .filter(|&k| k != K::TargetOnlyEffect)
        .collect();
    let sacrifice = |k: &K| matches!(k, K::SacrificePlayerEffect | K::SacrificeTargetEffect);
    kinds.iter().any(sacrifice)
        && kinds
            .iter()
            .all(|k| sacrifice(k) || *k == K::ChooseObjectsEffect)
}
