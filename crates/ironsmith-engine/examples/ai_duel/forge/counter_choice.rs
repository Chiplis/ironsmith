// SPDX-License-Identifier: GPL-3.0-or-later
//! CountersPutAi, CountersRemoveAi and CountersPutOrRemoveAi.
use super::*;
use ironsmith::{ConditionExpr, object::CounterType as C};
use ironsmith_core::trigger_model::TriggerKind;

// Undying, persist and the vanishing creature that copies itself
// compile to a dies trigger with an intervening counter condition.
fn dies_without(o: &Object, k: C) -> bool {
    o.abilities.iter().any(|a|{
        let AbilityKind::Triggered(t)=&a.kind else {return false};
        matches!(t.intervening_if.as_ref(),Some(ConditionExpr::Not(inner))
            if matches!(inner.as_ref(),ConditionExpr::TriggeringObjectHadCounters{counter_type,min_count:1} if *counter_type==k))
    })
}

fn stores_mana(o: &Object, k: C) -> bool {
    o.abilities.iter().any(|a|{
        let AbilityKind::Activated(a)=&a.kind else {return false};
        a.mana_output.is_some() && a.mana_cost.costs().iter().any(|cost|{
            matches!(cost.compiled_model(), Some(ironsmith_core::Cost::RemoveCounters{counter_type,..}) if *counter_type==k) ||
            cost.effect_ref().and_then(|e|cards::instruction(e).downcast_ref::<ironsmith_core::RemoveCountersEffect>()).is_some_and(|r|r.counter_type==k)
        })
    })
}

pub(super) fn negative(g: &GameState, id: ObjectId, k: &C) -> bool {
    match k {
        C::Ice => !g.object(id).is_some_and(|o| stores_mana(o, *k)),
        C::Depletion => g.object_has_static_ability_id(id, Key::DoesntUntap),
        C::Time => g
            .object(id)
            .is_some_and(|o| o.zone != Zone::Battlefield || dies_without(o, *k)),
        C::Named(n) if n.as_str() == "blaze" => {
            g.calculated_card_types(id).contains(&CardType::Land)
        }
        C::Wage => true,
        _ => choices::adverse(k),
    }
}

fn useless(g: &GameState, id: ObjectId, k: C) -> bool {
    let keyword = match k {
        C::Awakening | C::Manifestation | C::Petrification | C::Training => return true,
        C::Named(n) if n.as_str() == "ghostform" => return true,
        C::Quest => return g.counter_count(id, k) > 0,
        C::Flying => Key::Flying,
        C::Deathtouch => Key::Deathtouch,
        C::DoubleStrike => Key::DoubleStrike,
        C::FirstStrike => Key::FirstStrike,
        C::Haste => Key::Haste,
        C::Hexproof => Key::Hexproof,
        C::Indestructible => Key::Indestructible,
        C::Lifelink => Key::Lifelink,
        C::Menace => Key::Menace,
        C::Reach => Key::Reach,
        C::Trample => Key::Trample,
        C::Vigilance => Key::Vigilance,
        _ => return false,
    };
    g.object_has_static_ability_id(id, keyword)
}

#[derive(Clone, Copy)]
enum Task {
    Put,
    Remove,
    Either,
}

fn priority(g: &GameState, p: PlayerId, target: Target, k: C, task: Task) -> u8 {
    use Task::*;
    let id = match target {
        Target::Player(q) => {
            let enemy = g.are_opponents(p, q);
            let want = match task {
                Put => k == if enemy { C::Poison } else { C::Experience },
                Remove | Either => (k == C::Poison) != enemy,
            };
            return u8::from(!want);
        }
        Target::Object(id) => id,
    };
    let Some(o) = g.object(id) else { return 4 };
    let enemy = g.are_opponents(p, g.controller_of(o));
    if k == C::Loyalty
        && (matches!(task, Either) || matches!(task, Remove) && enemy)
        && g.calculated_card_types(id)
            .contains(&CardType::Planeswalker)
    {
        return 0;
    }
    let bad = negative(g, id, &k);
    match task {
        Put if enemy => {
            if k == C::MinusOneMinusOne && !dies_without(o, C::PlusOnePlusOne) {
                0
            } else if bad {
                1
            } else {
                2
            }
        }
        Put => u8::from(bad || useless(g, id, k)),
        Remove if enemy => {
            if bad {
                2
            } else {
                1
            }
        }
        Remove => {
            if k == C::MinusOneMinusOne && dies_without(o, k) {
                0
            } else if k == C::PlusOnePlusOne && dies_without(o, k) {
                1
            } else if bad {
                2
            } else {
                3
            }
        }
        Either => {
            if enemy
                && matches!(k, C::PlusOnePlusOne | C::MinusOneMinusOne)
                && g.calculated_characteristics(id).is_some_and(|c| {
                    c.card_types.contains(&CardType::Creature)
                        && c.base_toughness.is_some_and(|n| n <= 0)
                })
            {
                return if k == C::PlusOnePlusOne { 1 } else { 2 };
            }
            if !enemy {
                if k==C::Ice && o.is_land() && o.abilities.iter().any(|a|matches!(&a.kind,AbilityKind::Triggered(t)
                    if matches!(t.trigger.compiled_model().map(|m|&m.kind),Some(TriggerKind::StateBased{..}))))
                    && !g.battlefield.iter().any(|&id|g.object(id).is_some_and(|t|g.controller_of(t)==p && t.name.as_str()=="Marit Lage")){return 1}
                if k == C::PlusOnePlusOne && dies_without(o, k) {
                    return 2;
                }
                if k == C::MinusOneMinusOne && dies_without(o, k) {
                    return 3;
                }
            }
            if bad { 5 } else { 4 }
        }
    }
}

pub(super) fn remove(g: &GameState, c: &CountersContext) -> Option<Vec<(C, u32)>> {
    let mut menu = c.clone();
    menu.available_counters
        .sort_by_key(|&(k, _)| priority(g, c.player, c.target, k, Task::Remove));
    fallback::counters(&menu)
}

pub(super) fn option(g: &GameState, c: &SelectOptionsContext) -> Option<usize> {
    let (target, kinds, task) = match c.counter_choice.as_ref()? {
        CounterChoice::Put { target, kinds } => (*target, kinds, Task::Put),
        CounterChoice::PutOrRemove { target, kinds } => {
            (Target::Object(*target), kinds, Task::Either)
        }
        CounterChoice::Adjust {
            target,
            kind,
            alternative,
        } => {
            let o = g.object(*target)?;
            let put = if let Some(other) = alternative {
                let rank = |k| priority(g, c.player, Target::Object(*target), k, Task::Put);
                rank(*kind) <= rank(*other)
            } else {
                let enemy = g.are_opponents(c.player, g.controller_of(o));
                negative(g, *target, kind) == enemy && (enemy || !dies_without(o, *kind))
            };
            return c
                .options
                .iter()
                .filter(|o| o.legal)
                .min_by_key(|o| o.index != usize::from(!put))
                .map(|o| o.index);
        }
    };
    c.options
        .iter()
        .filter(|o| o.legal)
        .filter_map(|o| Some((o.index, *kinds.get(o.index)?)))
        .min_by_key(|&(_, k)| priority(g, c.player, target, k, task))
        .map(|(i, _)| i)
}

// The order of the target list is the tie breaker in the Java stable sort.
pub(super) fn multiply(
    g: &GameState,
    p: PlayerId,
    fixed: Option<C>,
    targets: &[Target],
    max: usize,
) -> Vec<Target> {
    let mut selected = Vec::new();
    for k in [
        C::Loyalty,
        C::PlusOnePlusOne,
        C::Charge,
        C::MinusOneMinusOne,
    ] {
        if fixed.is_some_and(|f| f != k) || selected.len() >= max {
            continue;
        }
        let mut candidates: Vec<_> = targets
            .iter()
            .copied()
            .filter(|t| {
                let Target::Object(id) = *t else { return false };
                let Some(who) = g.current_controller(id) else {
                    return false;
                };
                let eligible = if k == C::MinusOneMinusOne {
                    g.are_opponents(p, who)
                } else {
                    who == p
                };
                eligible
                    && !selected.contains(t)
                    && g.counter_count(id, k) > 0
                    && (fixed.is_none() || g.can_have_counter_type_placed(id, k))
            })
            .collect();
        candidates.sort_by_key(|t| {
            std::cmp::Reverse(match t {
                Target::Object(id) => g.counter_count(*id, k),
                _ => 0,
            })
        });
        selected.extend(candidates.into_iter().take(max - selected.len()));
    }
    selected
}

pub(super) fn adjust(
    g: &GameState,
    p: PlayerId,
    fixed: Option<C>,
    targets: &[Target],
    remove_all: bool,
) -> Option<Target> {
    let ids = targets.iter().filter_map(|&t| match t {
        Target::Object(id) if g.object(id)?.counters.values().any(|&n| n > 0) => Some(id),
        _ => None,
    });
    let own = |id| g.current_controller(id) == Some(p);
    let enemy = |id| {
        g.current_controller(id)
            .is_some_and(|q| g.are_opponents(p, q))
    };
    let best = |test: &dyn Fn(ObjectId) -> bool| {
        ids.clone()
            .filter(|&id| test(id))
            .min_by_key(|&id| std::cmp::Reverse(permanent(g, id)))
    };
    if let Some(k) = fixed {
        return best(&|id| g.counter_count(id, k) > 0).map(Target::Object);
    }
    // Ice on Dark Depths matters even when removing a single counter.
    if !g
        .battlefield
        .iter()
        .any(|&id| own(id) && g.object(id).is_some_and(|o| o.name == "Marit Lage"))
        && let Some(id) = ids.clone().find(|&id| {
            g.counter_count(id, C::Ice) >= if remove_all { 3 } else { 1 }
                && (!remove_all || own(id))
                && g.object(id).is_some_and(|o| o.name == "Dark Depths")
        })
    {
        return Some(Target::Object(id));
    }
    let walker = best(&|id| {
        let n = g.counter_count(id, C::Loyalty);
        enemy(id)
            && g.calculated_card_types(id)
                .contains(&CardType::Planeswalker)
            && if remove_all { n >= 5 } else { n == 1 }
    });
    if remove_all || walker.is_some() {
        return walker.map(Target::Object);
    }
    let minus = |id| own(id) && g.counter_count(id, C::MinusOneMinusOne) > 0;
    if let Some(id) = best(&|id| {
        minus(id)
            && g.object(id)
                .is_some_and(|o| dies_without(o, C::MinusOneMinusOne))
    })
    .or_else(|| best(&minus))
    .or_else(|| best(&|id| own(id) && g.counter_count(id, C::PlusOnePlusOne) > 0))
    {
        return Some(Target::Object(id));
    }
    // CountersPutOrRemoveAi tests only the best opposing permanent.
    let id = best(&enemy)?;
    g.object(id)?
        .counters
        .iter()
        .any(|(k, &n)| n > 0 && (!negative(g, id, k) || n == 1 && !useless(g, id, *k)))
        .then_some(Target::Object(id))
}

// CountersMoveAi.moveTgtAI treats an ability that takes a counter onto
// its source differently from one that gives a counter away.
#[derive(Debug, Copy, Clone)]
pub(super) enum Movement {
    Give(C),
    Take(C),
    TwoTargets,
}

impl Movement {
    pub(super) fn inspect(effect: &ironsmith::Effect) -> Option<Self> {
        use ironsmith::ChooseSpec;
        if let Some(m) = effect.downcast_ref::<ironsmith_core::MoveCountersEffect>() {
            return Some(if matches!(m.from.base(), ChooseSpec::Source) {
                Self::Give(m.counter_type)
            } else if matches!(m.to.base(), ChooseSpec::Source) {
                Self::Take(m.counter_type)
            } else {
                Self::TwoTargets
            });
        }
        (effect
            .downcast_ref::<ironsmith_core::MoveAllCountersEffect>()
            .is_some_and(|m| m.remove_from_source)
            || effect
                .downcast_ref::<ironsmith_core::MoveOneCounterEffect>()
                .is_some())
        .then_some(Self::TwoTargets)
    }

    pub(super) fn target(
        self,
        g: &GameState,
        p: PlayerId,
        source: ObjectId,
        legal: &[Target],
        memory: &mut Memory,
    ) -> Option<ObjectId> {
        let next = g
            .turn_store
            .extra_turns
            .last()
            .copied()
            .or_else(|| g.next_player_in_game_after(g.turn.active_player));
        if g.turn.step != Some(Step::End) || next != Some(p) {
            return None;
        }
        let candidates = || {
            g.battlefield.iter().copied().filter(|&id| {
                legal.contains(&Target::Object(id))
                    && g.calculated_card_types(id).contains(&CardType::Creature)
            })
        };
        let enemy = |id| {
            g.current_controller(id)
                .is_some_and(|q| g.are_opponents(p, q))
        };
        let recurs = |id, k| g.object(id).is_some_and(|o| dies_without(o, k));
        let target = match self {
            // The reference declines a move which needs to choose both ends.
            Self::TwoTargets => return None,
            Self::Take(k) => {
                if !g.can_have_counter_type_placed(source, k) {
                    return None;
                }
                let donors =
                    || candidates().filter(|&id| id != source && g.counter_count(id, k) > 0);
                // Steal an opponent's counter first. Avoid taking the
                // last counter off an undying creature if there's a choice.
                donors()
                    .filter(|&id| enemy(id))
                    .min_by_key(|&id| {
                        let last = k == C::PlusOnePlusOne
                            && g.counter_count(id, k) == 1
                            && recurs(id, k)
                            && g.object(id)
                                .is_some_and(|o| o.kind != ironsmith::object::ObjectKind::Token);
                        (
                            equipment::useless(g, id) || last,
                            std::cmp::Reverse(body(g, id).value),
                        )
                    })
                    .or_else(|| {
                        donors().filter(|&id| !enemy(id)).min_by_key(|&id| {
                            (
                                !equipment::useless(g, id) && !recurs(id, k),
                                body(g, id).value,
                            )
                        })
                    })
            }
            Self::Give(k) => {
                if g.counter_count(source, k) == 0 {
                    return None;
                }
                let bad = negative(g, source, &k);
                candidates()
                    .filter(|&id| {
                        if bad {
                            enemy(id)
                        } else {
                            g.current_controller(id) == Some(p)
                        }
                    })
                    .min_by_key(|&id| {
                        let penalize = !bad
                            && (equipment::useless(g, id)
                                || !g.can_have_counter_type_placed(id, k)
                                || k == C::PlusOnePlusOne && recurs(id, k));
                        (penalize, std::cmp::Reverse(body(g, id).value))
                    })
            }
        }?;
        (memory.fraction() < 0.8).then_some(target)
    }
}
