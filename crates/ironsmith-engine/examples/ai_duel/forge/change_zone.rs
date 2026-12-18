// SPDX-License-Identifier: GPL-3.0-or-later
//! ChangeZoneAi known- and hidden-origin decisions that are not specialized
//! by blink.rs, exile.rs or special.rs: graveyard retrieval targets,
//! library searches, putting a creature from hand onto the battlefield,
//! and the card chosen when a hidden-origin change resolves. See NOTICE.md.
use super::*;
use ironsmith::{
    ChooseSpec, Supertype,
    ability::ActivatedAbility,
    effects::{
        ChooseObjectsEffect, MayEffect, MoveToZoneEffect, ReturnFromGraveyardToHandEffect,
        ReturnToHandEffect, ScheduleDelayedTriggerEffect, SearchLibraryEffect, SequenceEffect,
        continuous::ApplyContinuousEffect,
    },
    object::ObjectKind,
};

/// The compiled form of a ChangeZone ability, read from its first instruction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Change {
    /// A targeted card in a graveyard moves to the battlefield or a hand.
    Grave { to: Zone },
    /// The controller searches their library (hidden origin).
    Search { to: Zone, basic: bool },
    /// A creature card from hand enters the battlefield. `attack_only` is set
    /// when the arrival gains haste and leaves at the next end step, the
    /// compiled form of AILogic$ BeforeCombat (Sneak Attack).
    FromHand { attack_only: bool },
    /// "Return a permanent you control to its owner's hand" without a
    /// target. A mandatory return that may include the source, on the
    /// source's own entry trigger, is AILogic$ NeverBounceItself (Kor
    /// Skyfisher, Karoo lands); an optional return of another permanent is
    /// AILogic$ BounceOwnTrigger. `rider` is set when the ability continues
    /// after the return, the compiled form of a SubAbility (First Responder).
    OwnBounce {
        mandatory: bool,
        other: bool,
        rider: bool,
    },
}

fn first(program: &ResolutionProgram) -> Option<&Effect> {
    program
        .segments
        .first()?
        .default_effects
        .first()
        .map(cards::instruction)
}

fn grave_target(spec: &ChooseSpec) -> bool {
    spec.is_target()
        && matches!(spec.base(), ChooseSpec::Object(f) if f.zone == Some(Zone::Graveyard))
}

// Haste plus a delayed sacrifice or exile at the next end step: the
// arrival is only useful in this turn's combat.
fn attack_only(program: &ResolutionProgram) -> bool {
    let effects: Vec<_> = program
        .segments
        .iter()
        .flat_map(|s| &s.default_effects)
        .map(cards::instruction)
        .collect();
    let haste = effects.iter().any(|e| {
        e.downcast_ref::<ApplyContinuousEffect>()
            .is_some_and(|x| match &x.modification {
                Some(ironsmith::Modification::AddAbility(grant)) => grant.id() == Key::Haste,
                _ => false,
            })
    });
    let leaves = effects.iter().any(|e| {
        e.downcast_ref::<ScheduleDelayedTriggerEffect>()
            .is_some_and(|d| {
                d.effects
                    .segments
                    .iter()
                    .flat_map(|s| &s.default_effects)
                    .any(|child| {
                        matches!(
                            cards::instruction(child).0.effect_kind(),
                            K::SacrificeTargetEffect | K::ExileEffect | K::MoveToZoneEffect
                        )
                    })
            })
    });
    haste && leaves
}

pub(super) fn shape(program: &ResolutionProgram) -> Option<Change> {
    let e = first(program)?;
    if let Some(m) = e.downcast_ref::<MoveToZoneEffect>()
        && matches!(m.zone, Zone::Battlefield | Zone::Hand)
        && grave_target(&m.target)
    {
        return Some(Change::Grave { to: m.zone });
    }
    if let Some(r) = e.downcast_ref::<ReturnFromGraveyardToHandEffect>()
        && grave_target(&r.target)
    {
        return Some(Change::Grave { to: Zone::Hand });
    }
    if let Some(s) = e.downcast_ref::<SearchLibraryEffect>()
        && s.player == ironsmith::PlayerFilter::You
        && s.chooser == ironsmith::PlayerFilter::You
    {
        return Some(Change::Search {
            to: s.destination,
            basic: s.filter.supertypes.contains(&Supertype::Basic)
                || (!s.filter.subtypes.is_empty()
                    && s.filter.subtypes.iter().all(|t| {
                        use ironsmith::Subtype::*;
                        matches!(t, Plains | Island | Swamp | Mountain | Forest)
                    })),
        });
    }
    let later = has_rider(program);
    if let Some((mandatory, other)) = own_return(e) {
        return Some(Change::OwnBounce {
            mandatory,
            other,
            rider: later,
        });
    }
    // "You may return another permanent you control", possibly followed
    // by more instructions inside the optional part.
    if let Some(may) = e.downcast_ref::<MayEffect>()
        && let Some(inner) = may.effects.first()
    {
        let inner = cards::instruction(inner);
        let (head, more) = match inner.downcast_ref::<SequenceEffect>() {
            Some(seq) => (
                seq.effects.first().map(cards::instruction),
                seq.effects.len() > 1,
            ),
            None => (Some(inner), false),
        };
        if let Some((_, other)) = head.and_then(own_return) {
            return Some(Change::OwnBounce {
                mandatory: false,
                other,
                rider: later || more || may.effects.len() > 1,
            });
        }
    }
    if let Some(may) = e.downcast_ref::<MayEffect>()
        && let [choose, put, ..] = may.effects.as_slice()
        && let Some(choose) = cards::instruction(choose).downcast_ref::<ChooseObjectsEffect>()
        && choose.zone == Some(Zone::Hand)
        && cards::instruction(put)
            .downcast_ref::<MoveToZoneEffect>()
            .is_some_and(|m| m.zone == Zone::Battlefield)
    {
        return Some(Change::FromHand {
            attack_only: attack_only(program),
        });
    }
    None
}

// The Defined$ Self retrieval of a known-origin change to the battlefield:
// the source is chosen from its zone, then that choice moves onto the
// battlefield ("return this card from your graveyard to the battlefield").
fn returns_source(program: &ResolutionProgram) -> bool {
    let mut effects = program
        .segments
        .iter()
        .flat_map(|s| &s.default_effects)
        .map(cards::instruction);
    let Some(head) = effects.next() else {
        return false;
    };
    if head
        .downcast_ref::<ironsmith::effects::ReturnFromGraveyardOrExileToBattlefieldEffect>()
        .is_some()
    {
        return true;
    }
    let to_battlefield = |e: &Effect, spec: &dyn Fn(&ChooseSpec) -> bool| {
        e.downcast_ref::<MoveToZoneEffect>()
            .is_some_and(|m| m.zone == Zone::Battlefield && spec(strip(&m.target)))
    };
    if to_battlefield(head, &|t| matches!(t, ChooseSpec::Source)) {
        return true;
    }
    let Some(choose) = head.downcast_ref::<ChooseObjectsEffect>() else {
        return false;
    };
    choose.filter.source
        && choose.filter.zone.is_some_and(|z| z != Zone::Battlefield)
        && effects.next().is_some_and(|e| {
            to_battlefield(e, &|t| matches!(t, ChooseSpec::Tagged(tag) if *tag == choose.tag))
        })
}

// The ChangeType of a FromHand change: the filter of its hand choice.
fn hand_filter(program: &ResolutionProgram) -> Option<&ironsmith::ObjectFilter> {
    let may = first(program)?.downcast_ref::<MayEffect>()?;
    let choose = cards::instruction(may.effects.first()?).downcast_ref::<ChooseObjectsEffect>()?;
    Some(&choose.filter)
}

// A legendary card whose name is already on our battlefield
// (Player.isCardInPlay).
fn legend_in_play(g: &GameState, p: PlayerId, id: ObjectId) -> bool {
    g.object(id).is_some_and(|o| {
        o.supertypes.contains(&Supertype::Legendary)
            && g.battlefield.iter().any(|&b| {
                g.current_controller(b) == Some(p)
                    && g.object(b).is_some_and(|other| other.name == o.name)
            })
    })
}

// An untargeted return of one permanent we control: (mandatory, other).
fn own_return(e: &Effect) -> Option<(bool, bool)> {
    let e = cards::instruction(e);
    let e = match e.downcast_ref::<ironsmith::effects::TaggedEffect>() {
        Some(t) => cards::instruction(&t.effect),
        None => e,
    };
    let r = e.downcast_ref::<ReturnToHandEffect>()?;
    if r.spec.is_target() {
        return None;
    }
    let ChooseSpec::Object(f) = r.spec.base() else {
        return None;
    };
    if f.zone != Some(Zone::Battlefield) || f.controller != Some(ironsmith::PlayerFilter::You) {
        return None;
    }
    match strip(&r.spec) {
        ChooseSpec::WithCount(_, count) if count.max == Some(1) => Some((count.min > 0, f.other)),
        ChooseSpec::Object(_) => Some((true, f.other)),
        _ => None,
    }
}

// Whether a program continues after its first instruction, the compiled
// form of a SubAbility (First Responder's counters after the return).
fn has_rider(program: &ResolutionProgram) -> bool {
    program
        .segments
        .iter()
        .map(|s| s.default_effects.len())
        .sum::<usize>()
        > 1
}

fn strip(spec: &ChooseSpec) -> &ChooseSpec {
    match spec {
        ChooseSpec::SurfaceHinted { spec, .. } => strip(spec),
        other => other,
    }
}

fn before_main2(g: &GameState) -> bool {
    matches!(
        g.turn.phase,
        Phase::Beginning | Phase::FirstMain | Phase::Combat
    )
}

fn before_combat_end(g: &GameState) -> bool {
    before_main2(g) && g.turn.step != Some(Step::EndCombat)
}

fn lands_of(g: &GameState, who: PlayerId) -> usize {
    g.battlefield
        .iter()
        .filter(|&&id| {
            g.current_controller(id) == Some(who)
                && g.calculated_card_types(id).contains(&CardType::Land)
        })
        .count()
}

// Collections.shuffle(list, MyRandom.getRandom()).
fn shuffle(ids: &mut [ObjectId], memory: &mut Memory) {
    for i in (2..=ids.len()).rev() {
        let j = memory.roll(i as u64) as usize;
        ids.swap(i - 1, j);
    }
}

fn cmc(g: &GameState, id: ObjectId) -> i32 {
    g.object(id).map_or(0, mana_value)
}

fn creature(g: &GameState, id: ObjectId) -> bool {
    g.object(id).is_some_and(|o| {
        if g.battlefield.contains(&id) {
            g.calculated_card_types(id).contains(&CardType::Creature)
        } else {
            o.is_creature()
        }
    })
}

fn land(g: &GameState, id: ObjectId) -> bool {
    g.object(id).is_some_and(|o| o.is_land())
}

// ComputerUtilMana.hasEnoughManaSourcesToCast, estimated from the number
// of untapped mana sources rather than an exact payment.
fn castable(g: &GameState, p: PlayerId, id: ObjectId) -> bool {
    let Some(o) = g.object(id) else { return false };
    if o.is_land() {
        return false;
    }
    let sources = g
        .battlefield
        .iter()
        .filter(|&&s| {
            g.current_controller(s) == Some(p)
                && !g.is_tapped(s)
                && g.object(s).is_some_and(|x| {
                    production::Production::from(x, &cards::features(x), false).maximum > 0
                })
        })
        .count() as i32;
    mana_value(o) <= sources
}

// ComputerUtilCard.getMostExpensivePermanentAI keeps the last tie.
fn most_expensive(g: &GameState, ids: &[ObjectId]) -> Option<ObjectId> {
    ids.iter().copied().max_by_key(|&id| cmc(g, id))
}

fn best_creature(g: &GameState, ids: &[ObjectId]) -> Option<ObjectId> {
    if let [only] = ids {
        return Some(*only);
    }
    ids.iter()
        .copied()
        .filter(|&id| creature(g, id))
        .min_by_key(|&id| std::cmp::Reverse(body(g, id).value))
}

// ChangeZoneAi.chooseCreature.
fn choose_creature(
    g: &GameState,
    p: PlayerId,
    ids: &[ObjectId],
    memory: &mut Memory,
) -> Option<ObjectId> {
    if ids.is_empty() {
        return None;
    }
    if forecast::Forecast::new(g, p).in_danger(memory) {
        let mut sorted = ids.to_vec();
        sorted.sort_by_key(|&id| std::cmp::Reverse(body(g, id).value));
        return sorted.into_iter().find(|&id| castable(g, p, id));
    }
    best_creature(g, ids)
}

// The fallback after chooseCreature in both the targeted and hidden paths.
fn best_nonland(
    g: &GameState,
    p: PlayerId,
    nonlands: &[ObjectId],
    memory: &mut Memory,
) -> Option<ObjectId> {
    if g.players[p.index()].life <= 5 {
        let mut sorted = nonlands.to_vec();
        sorted.sort_by_key(|&id| std::cmp::Reverse(cmc(g, id)));
        return sorted.into_iter().find(|&id| castable(g, p, id));
    }
    if nonlands.is_empty() {
        return None;
    }
    evaluate::best(g, nonlands, memory)
}

// ChangeZoneAi.basicManaFixing.
fn basic_fixing(g: &GameState, p: PlayerId, list: &[ObjectId]) -> Option<ObjectId> {
    use ironsmith::Subtype::{Forest, Island, Mountain, Plains, Swamp};
    let me = &g.players[p.index()];
    let combined: Vec<ObjectId> = g
        .battlefield
        .iter()
        .copied()
        .filter(|&id| g.current_controller(id) == Some(p))
        .chain(me.hand.iter().copied())
        .collect();
    let has = |id: ObjectId, kind| {
        g.object(id).is_some_and(|o| {
            if g.battlefield.contains(&id) {
                g.calculated_subtypes(id).contains(&kind)
            } else {
                o.subtypes.contains(&kind)
            }
        })
    };
    let mut min = usize::MAX;
    let mut kind = None;
    for basic in [Plains, Island, Swamp, Mountain, Forest] {
        if !list.iter().any(|&id| has(id, basic)) {
            continue;
        }
        let n = combined.iter().filter(|&&id| has(id, basic)).count();
        if n < min {
            min = n;
            kind = Some(basic);
        }
    }
    let mut result: Vec<ObjectId> = match kind {
        Some(k) => list.iter().copied().filter(|&id| has(id, k)).collect(),
        None => list.to_vec(),
    };
    let nonbasic: Vec<_> = result
        .iter()
        .copied()
        .filter(|&id| {
            land(g, id)
                && !g
                    .object(id)
                    .is_some_and(|o| o.supertypes.contains(&Supertype::Basic))
        })
        .collect();
    if !nonbasic.is_empty() {
        result = nonbasic;
    }
    result.first().copied()
}

// ComputerUtilCard.useRemovalNow for a card leaving a graveyard (or any
// zone) as the single target of a spell.
#[allow(clippy::too_many_arguments)]
fn use_now(
    g: &GameState,
    p: PlayerId,
    host: ObjectId,
    spell: bool,
    sorcery: bool,
    c: ObjectId,
    destination: Zone,
    memory: &mut Memory,
) -> bool {
    if !spell {
        return true;
    }
    let Some(target) = g.object(c) else {
        return false;
    };
    let own = g.turn.active_player == p;
    let is_creature = creature(g, c);
    if own && g.turn.phase == Phase::FirstMain && is_creature && clears_attack(g, p, c, memory) {
        return true;
    }
    let on_field = g.battlefield.contains(&c);
    if on_field
        && g.battlefield.iter().any(|&a| {
            g.object(a).is_some_and(|x| {
                x.aura_attach_filter.is_some()
                    && x.attached_to == Some(ironsmith::object::AttachmentTarget::Object(c))
            })
        })
        && !g.battlefield.iter().any(|&a| {
            g.object(a).is_some_and(|x| {
                x.aura_attach_filter.is_some()
                    && x.attached_to == Some(ironsmith::object::AttachmentTarget::Object(c))
                    && x.owner == p
            })
        })
    {
        return true;
    }
    if g.stack.last().is_some_and(|s| {
        g.are_opponents(p, s.controller)
            && s.ability_id.is_none()
            && s.targets.contains(&Target::Object(c))
    }) {
        return true;
    }
    let cost = cmc(g, host) as f32;
    let target_cost = cmc(g, c) as f32;
    let mut tempo = 0.1 * target_cost / cost;
    if sorcery {
        tempo *= 2.0;
    }
    // Card.canBeDestroyed is false outside the battlefield.
    if !on_field || target.has_static_ability_id(Key::Indestructible) {
        tempo *= 2.0;
    }
    if destination == Zone::Hand && target.kind != ObjectKind::Token {
        tempo /= 2.0;
    }
    // Otherwise Player.getStrongestOpponent: the highest life, keeping
    // the first in turn order on a tie (Collections.max).
    let opp = if g.are_opponents(p, g.turn.active_player) {
        g.turn.active_player
    } else {
        multiplayer::opponents(g, p)
            .fold(None::<&ironsmith::Player>, |best, o| match best {
                Some(b) if b.life >= o.life => Some(b),
                _ => Some(o),
            })
            .map_or(p, |o| o.id)
    };
    let opp_lands = lands_of(g, opp) as f32;
    if target.is_land() {
        tempo += 0.5 / opp_lands;
    }
    if !own && g.turn.step == Some(Step::End) {
        tempo *= 2.0;
    }
    if tempo >= 0.8 && before_combat_end(g) {
        return true;
    }
    let mut threat = 0.0f32;
    if is_creature {
        let b = body(g, c);
        threat += (-1.0 + b.value as f32 / 100.0) / cost;
        let life = g.players[p.index()].life;
        if life > 0
            && !target.has_static_ability_id(Key::Defender)
            && !target.has_static_ability_id(Key::CantAttack)
        {
            threat += b.damage() as f32 / life as f32;
        }
        let after_blocks = matches!(g.turn.phase, Phase::NextMain | Phase::Ending)
            || matches!(g.turn.step, Some(Step::CombatDamage | Step::EndCombat));
        let before_combat = matches!(g.turn.phase, Phase::Beginning | Phase::FirstMain);
        if own && after_blocks || !own && (before_combat || after_blocks) {
            threat *= 0.1;
        }
    } else if target.card_types.contains(&CardType::Planeswalker) {
        threat = 1.0;
    }
    if target.abilities.iter().any(|a| a.is_mana_ability()) {
        threat += 0.5 * target_cost / opp_lands;
    }
    let now = threat.max(tempo);
    now >= 0.2 && memory.fraction() < now
}

// The first interrupt of useRemovalNow compares two attack declarations,
// one ignoring the candidate as a blocker.
fn clears_attack(g: &GameState, p: PlayerId, id: ObjectId, memory: &mut Memory) -> bool {
    let Some(foe) = multiplayer::preferred(g, p, true, memory) else {
        return false;
    };
    let ready = |a: ObjectId| {
        g.current_controller(a) == Some(p)
            && g.calculated_card_types(a).contains(&CardType::Creature)
            && !g.is_tapped(a)
            && g.can_attack(a)
            && g.object(a).is_some_and(|o| {
                !o.has_static_ability_id(Key::Defender)
                    && !o.has_static_ability_id(Key::CantAttack)
                    && (!g.is_summoning_sick(a) || o.has_static_ability_id(Key::Haste))
            })
    };
    let ctx = AttackersContext::new(
        p,
        g.battlefield
            .iter()
            .copied()
            .filter(|&a| ready(a))
            .map(|creature| AttackerOptionContext {
                creature,
                creature_name: String::new(),
                must_attack: false,
                valid_targets: vec![ironsmith::combat_state::AttackTarget::Player(foe)],
            })
            .collect(),
    );
    let without = combat::declare(g, &ctx, foe, Some(id), memory);
    if without.is_empty() {
        return false;
    }
    let normal = combat::declare(g, &ctx, foe, None, memory);
    without.len() > normal.len()
}

// Java lists cards in a zone by player in seat order, then zone order.
fn seat_order(g: &GameState, ids: &mut [ObjectId]) {
    let position = |id: ObjectId| {
        let Some(o) = g.object(id) else {
            return (usize::MAX, usize::MAX);
        };
        let me = &g.players[o.owner.index()];
        let zone: &[ObjectId] = match o.zone {
            Zone::Graveyard => &me.graveyard,
            Zone::Hand => &me.hand,
            Zone::Library => &me.library,
            _ => &[],
        };
        (
            o.owner.index(),
            zone.iter().position(|&x| x == id).unwrap_or(usize::MAX),
        )
    };
    ids.sort_by_key(|&id| position(id));
}

/// SpellAbilityAi.canPlayAI for the ChangeZone shapes above. None defers
/// to the general strategy.
#[allow(clippy::too_many_arguments)]
pub(super) fn score(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    instant: bool,
    activation: Option<&ActivatedAbility>,
    plan: &mut Plan,
    memory: &mut Memory,
) -> Option<i32> {
    // Loyalty abilities keep the planeswalker policy in loyalty.rs.
    if plan.strategy != special::Sequence::Other
        || !plan.modes.is_empty()
        || activation.is_some_and(|act| act.is_loyalty_ability)
    {
        return None;
    }
    // knownOriginCanPlayAI: an untargeted return of the source itself to
    // the battlefield (Reassembling Skeleton) is not played when the
    // card can't enter from its zone (ComputerUtil.isETBprevented).
    if returns_source(program) && etb_prevented::prevented(g, id) {
        return Some(0);
    }
    match shape(program)? {
        Change::Grave { to } => grave(g, p, id, program, instant, activation, to, plan, memory),
        Change::Search { to, .. } => {
            let library = &g.players[p.index()].library;
            if library.is_empty() {
                return Some(0);
            }
            // Don't fetch to the top of the library or graveyard before
            // the second main phase. Only tutor in the first main phase
            // when the hand is almost empty.
            if before_main2(g) {
                if !matches!(to, Zone::Battlefield | Zone::Hand) {
                    return Some(0);
                }
                if to == Zone::Hand && g.players[p.index()].hand.len() > 1 {
                    return Some(0);
                }
            }
            None
        }
        Change::FromHand { attack_only } => {
            if attack_only
                && !(matches!(g.turn.phase, Phase::Beginning | Phase::FirstMain)
                    || g.turn.step == Some(Step::BeginCombat))
            {
                return Some(0);
            }
            // hiddenOriginCanPlayAI: some card in hand passes ChangeType
            // and is not a legendary card already in play under our control.
            use ironsmith::object::{AttachmentTarget, AuraAttachmentFilterRuntimeExt as _};
            let filter =
                ironsmith_core::AuraAttachmentFilter::Object(hand_filter(program)?.clone());
            let ctx = g.filter_context_for(p, Some(id));
            let any = g.players[p.index()].hand.iter().any(|&c| {
                c != id
                    && filter.matches_target(AttachmentTarget::Object(c), &ctx, g)
                    && !legend_in_play(g, p, c)
            });
            if !any {
                return Some(0);
            }
            None
        }
        Change::OwnBounce { .. } => None,
    }
}

// knownOriginCanPlayAI and isPreferredTarget for a card in a graveyard.
#[allow(clippy::too_many_arguments)]
fn grave(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    instant: bool,
    activation: Option<&ActivatedAbility>,
    to: Zone,
    plan: &mut Plan,
    memory: &mut Memory,
) -> Option<i32> {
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
    if req.max_targets != Some(1) {
        return None;
    }
    let hand = g.players[p.index()].hand.len();
    let own = g.turn.active_player == p;
    // checkPhaseRestrictions: don't return a card to a hand full of
    // good cards.
    if to == Zone::Hand {
        let max = g.players[p.index()].max_hand_size;
        if g.turn.phase == Phase::Beginning
            || (before_main2(g) && hand > 1)
            || (own && max >= 0 && hand >= max as usize)
        {
            return Some(0);
        }
    }
    let source = g.object(id)?;
    let mut list: Vec<ObjectId> = req
        .legal_targets
        .iter()
        .filter_map(|t| match t {
            Target::Object(x) => Some(*x),
            _ => None,
        })
        .filter(|&x| x != id)
        .collect();
    if source.zone == Zone::Hand {
        list.retain(|&x| g.object(x).is_some_and(|o| o.name != source.name));
    }
    if to == Zone::Hand {
        list.retain(|&x| g.object(x).is_some_and(|o| o.owner == p));
    }
    seat_order(g, &mut list);
    if list.len() < req.min_targets.max(1) {
        return Some(0);
    }
    let choice = if to == Zone::Battlefield {
        let choice = most_expensive(g, &list)?;
        let sorcery = activation.is_none() && !instant;
        if !use_now(g, p, id, activation.is_none(), sorcery, choice, to, memory) {
            return Some(0);
        }
        choice
    } else {
        let nonlands: Vec<_> = list.iter().copied().filter(|&x| !land(g, x)).collect();
        let creatures: Vec<_> = nonlands
            .iter()
            .copied()
            .filter(|&x| creature(g, x))
            .collect();
        match choose_creature(g, p, &creatures, memory)
            .or_else(|| best_nonland(g, p, &nonlands, memory))
        {
            Some(x) => x,
            None => {
                let mut shuffled = list.clone();
                shuffle(&mut shuffled, memory);
                shuffled[0]
            }
        }
    };
    plan.announcement.targets = Some(vec![Target::Object(choice)]);
    Some(450)
}

/// ChangeZoneAi.isUnpreferredTarget: a forced bounce among our own
/// permanents takes the best creature, rating tokens 60 points higher
/// (getBestCreatureToBounceAI). It is never chosen voluntarily.
pub(super) fn unpreferred(g: &GameState, id: ObjectId, value: i32) -> i32 {
    let token = g.object(id).is_some_and(|o| o.kind == ObjectKind::Token);
    -3000 + value + if token { 60 } else { 0 }
}

// The programs a choice for `source` may come from, each flagged when it
// is a trigger of the source that fires as the source itself enters.
fn programs(g: &GameState, source: ObjectId) -> Vec<(&ResolutionProgram, bool)> {
    let mut out = Vec::new();
    let object = g.object(source);
    let self_etb = |program: &ResolutionProgram| {
        object.is_some_and(|o| {
            o.abilities.iter().any(|a| {
                matches!(&a.kind, AbilityKind::Triggered(t) if entrance::enters(t) && t.effects == *program)
            })
        })
    };
    if let Some(entry) = g
        .stack
        .iter()
        .rev()
        .find(|s| s.ability_id == Some(source) || s.object_id == source)
        && let Some(program) = entry
            .ability_effects
            .as_ref()
            .or_else(|| object.and_then(|o| o.spell_effect.as_deref()))
    {
        out.push((program, self_etb(program)));
    }
    if let Some(o) = object {
        if let Some(program) = o.spell_effect.as_deref() {
            out.push((program, false));
        }
        for a in o.abilities.iter() {
            match &a.kind {
                AbilityKind::Triggered(t) => out.push((&t.effects, entrance::enters(t))),
                AbilityKind::Activated(act) => out.push((&act.effects, false)),
                _ => {}
            }
        }
    }
    out
}

/// ChangeZoneAi.chooseCardToHiddenOriginChangeZone for the single card
/// chosen when a hidden-origin change resolves.
pub(in crate::forge) fn choose(
    g: &GameState,
    c: &SelectObjectsContext,
    memory: &mut Memory,
) -> Option<Vec<ObjectId>> {
    if c.max != Some(1) || c.aggregate_constraint.is_some() || c.cost_payment.is_some() {
        return None;
    }
    let source = c.source?;
    let p = c.player;
    let mut fetch: Vec<ObjectId> = Vec::new();
    for item in c.candidates.iter().filter(|v| v.legal) {
        if !fetch.contains(&item.id) {
            fetch.push(item.id);
        }
    }
    let zones: Vec<Zone> = fetch
        .iter()
        .filter_map(|&x| g.object(x).map(|o| o.zone))
        .collect();
    let all_in = |z: Zone| !zones.is_empty() && zones.iter().all(|&x| x == z);
    let (change, self_etb) = programs(g, source).into_iter().find_map(|(program, etb)| {
        let change = shape(program)?;
        let fits = match change {
            Change::Search { .. } => all_in(Zone::Library),
            Change::FromHand { .. } => all_in(Zone::Hand),
            Change::OwnBounce { .. } => {
                all_in(Zone::Battlefield)
                    && fetch.iter().all(|&x| g.current_controller(x) == Some(p))
            }
            Change::Grave { .. } => false,
        };
        fits.then_some((change, etb))
    })?;
    let (origin, destination) = match change {
        Change::Search { to, .. } => (Zone::Library, to),
        Change::FromHand { .. } => (Zone::Hand, Zone::Battlefield),
        Change::OwnBounce { .. } => (Zone::Battlefield, Zone::Hand),
        Change::Grave { .. } => return None,
    };
    if let Change::OwnBounce {
        mandatory,
        other,
        rider,
    } = change
    {
        if !other && self_etb {
            // NeverBounceItself: only on the source's own entry trigger
            // (Karoo lands, Kor Skyfisher). An upkeep return such as
            // Roaring Primadox keeps the source as a candidate.
            if fetch.contains(&source) && (fetch.len() > 1 || !mandatory) {
                fetch.retain(|&x| x != source);
            }
        } else if other && !mandatory {
            // BounceOwnTrigger: an entering permanent we own, else the
            // worst one when the trigger has a further benefit.
            let own: Vec<_> = fetch
                .iter()
                .copied()
                .filter(|&x| {
                    g.object(x)
                        .is_some_and(|o| o.kind != ObjectKind::Token && o.owner == p)
                })
                .collect();
            let entering: Vec<_> = own
                .iter()
                .copied()
                .filter(|&x| {
                    g.object(x).is_some_and(|o| {
                        o.abilities.iter().any(
                            |a| matches!(&a.kind, AbilityKind::Triggered(t) if entrance::enters(t)),
                        )
                    })
                })
                .collect();
            let pick = if !entering.is_empty() {
                evaluate::best(g, &entering, memory)
            } else if !own.is_empty() && rider {
                tribute::worst(g, &own)
            } else {
                None
            };
            return Some(pick.into_iter().collect());
        }
    }
    if fetch.is_empty() {
        return None;
    }
    shuffle(&mut fetch, memory);
    let first = fetch[0];
    if destination == Zone::Battlefield {
        fetch.retain(|&x| {
            g.object(x).is_none_or(|o| {
                !o.supertypes.contains(&Supertype::Legendary)
                    || !g.battlefield.iter().any(|&b| {
                        g.current_controller(b) == Some(p)
                            && g.object(b).is_some_and(|other| other.name == o.name)
                    })
            })
        });
    }
    let mut pick = None;
    if destination == Zone::Exile || origin == Zone::Battlefield {
        // Bouncing or exiling our own permanents: the worst one.
        pick = tribute::worst(g, &fetch);
    } else if origin == Zone::Library && matches!(change, Change::Search { basic: true, .. }) {
        pick = basic_fixing(g, p, &fetch);
    } else if destination == Zone::Hand && fetch.iter().all(|&x| creature(g, x)) {
        pick = choose_creature(g, p, &fetch, memory);
    } else if matches!(destination, Zone::Battlefield | Zone::Graveyard) {
        pick = if fetch.is_empty() {
            None
        } else {
            evaluate::best(g, &fetch, memory)
        };
    } else {
        let name = g.object(source).map(|o| o.name.clone());
        let renamed: Vec<_> = fetch
            .iter()
            .copied()
            .filter(|&x| g.object(x).map(|o| o.name.clone()) != name)
            .collect();
        if origin == Zone::Library && !renamed.is_empty() {
            fetch = renamed;
        }
        let me = &g.players[p.index()];
        if !me.hand.iter().any(|&x| land(g, x)) && lands_of(g, p) < 4 {
            let can_cast = me.hand.iter().any(|&x| x != source && castable(g, p, x));
            if !can_cast {
                pick = basic_fixing(g, p, &fetch);
            }
        }
        if pick.is_none() {
            if fetch.iter().all(|&x| land(g, x)) {
                pick = land_removal::choose(g, &fetch, memory);
            } else {
                fetch.retain(|&x| !land(g, x));
                let creatures: Vec<_> = fetch.iter().copied().filter(|&x| creature(g, x)).collect();
                pick = choose_creature(g, p, &creatures, memory);
            }
        }
        if pick.is_none() {
            pick = best_nonland(g, p, &fetch, memory);
        }
    }
    Some(vec![pick.unwrap_or(first)])
}
