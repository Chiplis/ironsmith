// SPDX-License-Identifier: GPL-3.0-or-later
//! ChoosePlayerAi and ComputerUtil.evaluateBoardPosition.
use super::*;
use ironsmith::{
    ConditionExpr, PlayerFilter as P, Value,
    effects::{ConditionalEffect, DealDamageEffect},
    object::CounterType,
};
use ironsmith_core::StaticAbilityPayload as S;
use std::cmp::Reverse;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Preference {
    SelfFirst,
    Protect,
    Curse,
    Ally,
    Hand,
    Fewest,
}

fn hand_size(v: &Value) -> bool {
    match v.unhinted() {
        Value::Add(l, r) => hand_size(l) || hand_size(r),
        Value::Scaled(x, _) => hand_size(x),
        Value::Count(f) => f.zone == Some(Zone::Hand) && f.owner == Some(P::ChosenPlayer),
        Value::CardsInHand(P::ChosenPlayer) => true,
        _ => false,
    }
}

fn preference(g: &GameState, c: &SelectOptionsContext) -> Preference {
    use Preference::*;
    let Some(o) = c.source.and_then(|id| g.object(id)) else {
        return SelfFirst;
    };
    if o.card_types.contains(&CardType::Battle)
        && c.description == "Choose a player to protect this battle"
    {
        return Protect;
    }
    if o.card_types.contains(&CardType::Scheme) && g.are_opponents(g.controller_of(o), c.player) {
        return Ally;
    }
    let mut fallback = SelfFirst;
    for a in o.abilities.iter() {
        match &a.kind {
            AbilityKind::Static(s) => match s.compiled_model().map(|m| &m.payload) {
                Some(S::ChoosePlayerAsEnters {
                    filter: P::Opponent,
                    ..
                }) => fallback = Curse,
                Some(S::SetMaximumHandSize {
                    player: P::ChosenPlayer,
                    ..
                }) => return Hand,
                Some(S::EntersWithCountersValue {
                    counter: CounterType::MinusOneMinusOne,
                    count,
                }) if matches!(count.unhinted(), Value::Count(f) if f.controller==Some(P::IteratedPlayer)&&f.card_types.contains(&CardType::Creature)) =>
                {
                    return Fewest;
                }
                _ => {}
            },
            AbilityKind::Triggered(t) => {
                for e in t
                    .effects
                    .segments
                    .iter()
                    .flat_map(|s| &s.default_effects)
                    .map(cards::instruction)
                {
                    if e.downcast_ref::<DealDamageEffect>()
                        .is_some_and(|d| hand_size(&d.amount))
                        || e.downcast_ref::<ConditionalEffect>().is_some_and(|x| {
                            matches!(
                                x.condition,
                                ConditionExpr::PlayerHasMoreCardsInHandThanYou { .. }
                            )
                        })
                    {
                        return Hand;
                    }
                    if e.downcast_ref::<ironsmith::effects::ChoosePlayerEffect>()
                        .is_some_and(|x| x.filter == P::Opponent)
                    {
                        fallback = Curse
                    }
                }
            }
            _ => {}
        }
    }
    fallback
}

fn field(g: &GameState, p: PlayerId) -> impl Iterator<Item = ObjectId> + '_ {
    g.battlefield
        .iter()
        .copied()
        .filter(move |&id| !g.is_phased_out(id) && g.current_controller(id) == Some(p))
}

fn board(g: &GameState, p: &ironsmith::Player) -> i64 {
    let mut score = i64::from(p.life) * 3;
    for id in field(g, p.id) {
        let mut value = body(g, id).value;
        if g.calculated_card_types(id).contains(&CardType::Land) {
            score += 2;
            // CreatureEvaluator counts Forge's play-land action. For a
            // basic subtype the engine can also supply mana implicitly.
            value += 10;
            use ironsmith::Subtype::*;
            if g.calculated_subtypes(id)
                .iter()
                .any(|s| matches!(s, Plains | Island | Swamp | Mountain | Forest))
                && !g
                    .current_abilities(id)
                    .is_some_and(|abilities| abilities.iter().any(|a| a.is_mana_ability()))
            {
                value += 20;
            }
        }
        score += i64::from(value / 3);
    }
    if p.library.len() < 3 {
        score /= 5
    }
    score.max(0)
}

pub(super) fn choose(g: &GameState, c: &SelectOptionsContext, rule: Preference) -> Option<usize> {
    use Preference::*;
    let mut legal = c
        .options
        .iter()
        .filter(|o| o.legal)
        .filter_map(|o| Some((o.index, g.player(*c.player_choices.get(o.index)?)?)));
    let first = legal.clone().next()?;
    let pick = match rule {
        SelfFirst => legal.find(|(_, q)| q.id == c.player),
        Protect => legal.min_by_key(|(_, q)| q.life),
        Curse => legal.find(|(_, q)| g.are_opponents(c.player, q.id)),
        Ally => legal
            .filter(|(_, q)| !g.are_opponents(c.player, q.id))
            .min_by_key(|(_, q)| Reverse(board(g, q))),
        // These two Java loops replace the previous choice on ties.
        Hand => legal.max_by_key(|(_, q)| q.hand.len()),
        Fewest => legal.max_by_key(|(_, q)| {
            Reverse(
                field(g, q.id)
                    .filter(|&id| g.calculated_card_types(id).contains(&CardType::Creature))
                    .count(),
            )
        }),
    };
    Some(pick.unwrap_or(first).0)
}

pub(super) fn option(g: &GameState, c: &SelectOptionsContext) -> Option<usize> {
    if c.max != 1 || c.player_choices.is_empty() {
        return None;
    }
    choose(g, c, preference(g, c))
}

// ChangeCombatantsAi. A subability on the attacking creature permits
// the player under attack to redirect it. A standalone optional trigger
// to reselect a defender is declined.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Reselect {
    Attacker,
    Trigger,
}

impl Reselect {
    pub(super) fn inspect(effect: &ironsmith::effects::ReselectAttackTargetEffect) -> Option<Self> {
        if effect.enters_combat
            || effect.attacked_player.is_some()
            || effect.among_attacked_by.is_some()
        {
            return None;
        }
        Some(
            if effect.players_only && matches!(effect.target.base(), ironsmith::ChooseSpec::Source)
            {
                Self::Attacker
            } else {
                Self::Trigger
            },
        )
    }

    pub(super) fn willing(
        self,
        g: &GameState,
        p: PlayerId,
        source: ObjectId,
        mandatory: bool,
    ) -> bool {
        mandatory
            || self == Self::Attacker
                && opponents(g, p).any(|q| Some(q.id) != g.current_controller(source))
    }
}

pub(super) fn defender(g: &GameState, c: &SelectOptionsContext) -> Option<usize> {
    let controller = c.source.and_then(|source| g.current_controller(source));
    c.options
        .iter()
        .filter(|o| o.legal)
        .filter_map(|o| {
            let ironsmith::combat_state::AttackTarget::Player(q) =
                c.reselect_targets.get(o.index)?
            else {
                return None;
            };
            if Some(*q) == controller || !g.are_opponents(c.player, *q) {
                return None;
            }
            Some((g.player(*q)?.life, o.index))
        })
        .min_by_key(|&(life, _)| life)
        .map(|(_, index)| index)
}

// ClashAi.chooseSinglePlayer: an opponent with an empty library, else one
// whose top card has a lower mana value than our own known top card.
// Forge reads the opponent's top card directly; the port requires it to be
// publicly revealed.
pub(super) fn clash(g: &GameState, c: &SelectOptionsContext, memory: &Memory) -> Option<usize> {
    use ironsmith::effects::{ClashEffect, ClashOpponentMode};
    let o = c.source.and_then(|id| g.object(id))?;
    let any = |program: &ironsmith::resolution::ResolutionProgram| {
        fn walk(e: &ironsmith::Effect, depth: u8) -> bool {
            let e = cards::instruction(e);
            if e.downcast_ref::<ClashEffect>()
                .is_some_and(|x| x.opponent_mode == ClashOpponentMode::AnyOpponent)
            {
                return true;
            }
            let mut found = false;
            if depth < 32 {
                e.visit_child_effects(&mut |child| found = found || walk(child, depth + 1));
            }
            found
        }
        program
            .segments
            .iter()
            .flat_map(|s| &s.default_effects)
            .any(|e| walk(e, 0))
    };
    let clashes = o.spell_effect.as_deref().is_some_and(any)
        || o.abilities.iter().any(|a| match &a.kind {
            AbilityKind::Activated(act) => any(&act.effects),
            AbilityKind::Triggered(t) => any(&t.effects),
            _ => false,
        });
    if !clashes || c.max != 1 {
        return None;
    }
    let p = c.player;
    let seats: Vec<_> = g
        .players
        .iter()
        .filter(|q| q.is_in_game() && g.are_opponents(p, q.id))
        .map(|q| q.id)
        .collect();
    if seats.len() != c.options.len() {
        return None;
    }
    let legal: Vec<_> = c.options.iter().filter(|x| x.legal).map(|x| (x.index, seats[x.index])).collect();
    if let Some(&(i, _)) = legal.iter().find(|(_, q)| g.players[q.index()].library.is_empty()) {
        return Some(i);
    }
    let known = |q: PlayerId| {
        let top = *g.players[q.index()].library.last()?;
        let seen = g.is_publicly_revealed_hidden_card(top)
            || g.known_library_positions(p, q).get(&top) == Some(&(0, 0))
            || q == p
                && memory
                    .revealed_top
                    .is_some_and(|(_, id, revision)| id == top && revision == g.library_top_revision(p));
        seen.then(|| g.object(top).map_or(0, mana_value))
    };
    if let Some(mine) = known(p) {
        for &(i, q) in &legal {
            if known(q).is_some_and(|theirs| mine > theirs) {
                return Some(i);
            }
        }
    }
    legal.first().map(|&(i, _)| i)
}
