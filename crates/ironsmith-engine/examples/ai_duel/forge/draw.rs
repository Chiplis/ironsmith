// SPDX-License-Identifier: GPL-3.0-or-later
//! DrawAi for draw spells: the phase restriction, targetAI with the X
//! limits, the player choice and the life loss drawback. The shape is read
//! from the compiled program. Other programs keep the general strategy.
//! See NOTICE.md.
use super::*;
use ironsmith::{
    PlayerFilter, Value,
    effects::{DrawCardsEffect, ForPlayersEffect, LoseLifeEffect, SequenceEffect},
};

// A draw spell with optional "loses N life" and draws for other players.
struct Shape {
    count: Value,
    targeted: bool,
    // Life loss amount, and whether the drawing target loses it.
    loss: Option<(i32, bool)>,
    // Cards drawn by each other player (DrawAi.chkDrawback).
    others: Vec<i32>,
    // Cards we discard afterwards (DrawAi.canLoot).
    loot: Option<i32>,
}

impl Shape {
    fn read(program: &ResolutionProgram) -> Option<Self> {
        let [segment] = program.segments.as_slice() else {
            return None;
        };
        if !segment.self_replacements.is_empty() {
            return None;
        }
        let mut shape = None;
        for e in &segment.default_effects {
            Self::visit(e, &mut shape, 0)?;
        }
        shape
    }

    fn visit(e: &Effect, shape: &mut Option<Self>, depth: u8) -> Option<()> {
        if depth >= 32 {
            return None;
        }
        let e = cards::instruction(e);
        if let Some(seq) = e.downcast_ref::<SequenceEffect>() {
            for child in &seq.effects {
                Self::visit(child, shape, depth + 1)?;
            }
            return Some(());
        }
        match e.0.effect_kind() {
            K::TargetOnlyEffect => Some(()),
            K::DrawCardsEffect if shape.is_none() => {
                let draw = e.downcast_ref::<DrawCardsEffect>()?;
                let targeted = match &draw.player {
                    PlayerFilter::You => false,
                    PlayerFilter::Target(_) => true,
                    _ => return None,
                };
                *shape = Some(Self {
                    count: draw.count.clone(),
                    targeted,
                    loss: None,
                    others: vec![],
                    loot: None,
                });
                Some(())
            }
            K::LoseLifeEffect => {
                let current = shape.as_mut()?;
                let loss = e.downcast_ref::<LoseLifeEffect>()?;
                let amount = loss.amount.constant_integer()?.clamp(0, 10_000) as i32;
                let on_target = match loss.player.base() {
                    ChooseSpec::Player(PlayerFilter::You) => false,
                    ChooseSpec::Player(PlayerFilter::AliasedTarget(_)) if current.targeted => true,
                    _ => return None,
                };
                if current.loss.replace((amount, on_target)).is_some() {
                    return None;
                }
                Some(())
            }
            K::DiscardEffect => {
                let current = shape.as_mut()?;
                let n = discard::rider(e)?;
                current.loot.replace(n).is_none().then_some(())
            }
            K::ForPlayersEffect => {
                let current = shape.as_mut()?;
                let each = e.downcast_ref::<ForPlayersEffect>()?;
                if !matches!(each.filter, PlayerFilter::NotYou | PlayerFilter::Opponent) {
                    return None;
                }
                let [one] = each.effects.as_slice() else {
                    return None;
                };
                let draw = cards::instruction(one).downcast_ref::<DrawCardsEffect>()?;
                if draw.player != PlayerFilter::IteratedPlayer {
                    return None;
                }
                let n = draw.count.constant_integer()?.clamp(0, 10_000) as i32;
                current.others.push(n);
                Some(())
            }
            _ => None,
        }
    }
}

// Forge's PhaseType.isBefore(MAIN2), for either player's turn.
fn before_main2(g: &GameState) -> bool {
    !matches!(g.turn.phase, Phase::NextMain | Phase::Ending)
}

/// DrawAi.canPlayWithSubs for a draw spell cast from hand.
pub(super) fn spell(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    plan: &mut Plan,
    memory: &mut Memory,
) -> Option<i32> {
    let source = g.object(id)?;
    if source.zone == Zone::Battlefield || !plan.modes.is_empty() {
        return None;
    }
    let shape = Shape::read(program)?;
    let x_paid = matches!(shape.count.unhinted(), Value::X);
    let fixed = shape.count.constant_integer();
    if !x_paid && fixed.is_none() {
        return None;
    }
    // checkPhaseRestrictions: draws wait for main 2 unless castSpellInMain1.
    if before_main2(g) {
        return Some(0);
    }
    let me = &g.players[p.index()];
    let in_hand = source.zone == Zone::Hand;
    let spent = source
        .card_types
        .iter()
        .any(|t| matches!(t, CardType::Instant | CardType::Sorcery));
    let hand = me.hand.len() as i64 - i64::from(in_hand);
    let library = me.library.len() as i64;
    let max_hand = if me.max_hand_size < 0 {
        i64::from(i32::MAX)
    } else {
        i64::from(me.max_hand_size)
    };
    let own = g.turn.active_player == p;
    let maniac = spell::threat::wins_from_empty_library(g, p);
    let mut cards = i64::from(fixed.unwrap_or(0).clamp(0, 10_000));
    if x_paid {
        // getMaxXValue, then the safe draw ("try not to overdraw").
        cards = i64::from(payable_x(g, p, id, 99, Some(memory)).unwrap_or(0));
        let safe = (max_hand - hand).min(library - 3).abs() + i64::from(spent);
        cards = cards.min(safe);
    }
    let mut target = None;
    if shape.targeted {
        if cards == 0 {
            return Some(0);
        }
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
        let legal = |who| req.legal_targets.contains(&Target::Player(who));
        if !g.players.iter().any(|q| legal(q.id)) {
            return Some(0);
        }
        for q in opponents(g, p).filter(|q| legal(q.id)) {
            if !g.can_lose_game(q.id) || !g.can_draw(q.id) {
                continue;
            }
            // Milling the opponent, unless it would win instead.
            if cards >= q.library.len() as i64 {
                if spell::threat::wins_from_empty_library(g, q.id) {
                    continue;
                }
                // checkApiLogic declines a draw targeting an opponent.
                return Some(0);
            }
            if let Some((_, true)) = shape.loss
                && g.can_lose_life(q.id)
                && cards >= i64::from(q.life)
            {
                return Some(0);
            }
        }
        let mut self_target = legal(p) && g.can_draw(p);
        if self_target && g.can_lose_game(p) {
            if cards >= library - 3 {
                if x_paid {
                    cards = library - 1;
                    if cards <= 0 {
                        return Some(0);
                    }
                } else if !maniac {
                    self_target = false;
                }
            }
            if shape.loss.is_some() && g.can_lose_life(p) && cards >= i64::from(me.life) + 5 {
                if x_paid {
                    cards = cards.min(i64::from(me.life) - 5);
                    self_target &= cards > 0;
                } else {
                    self_target = false;
                }
            }
        }
        if !self_target {
            return Some(0);
        }
        if !maniac && hand + cards > max_hand && own {
            if !x_paid {
                return Some(0);
            }
            cards = max_hand - hand + i64::from(in_hand);
        }
        target = Some(p);
    } else {
        if cards == 0 || !g.can_draw(p) {
            return Some(0);
        }
        if cards >= library - 3 {
            if !(maniac && g.can_win_game(p)) {
                return Some(0);
            }
        } else if hand + cards > max_hand && ((own && !x_paid) || hand > max_hand) {
            return Some(0);
        }
    }
    // chkDrawback for the other players' draws: still our own library
    // and hand (DrawAi's TODO for a defined opponent).
    for &n in &shape.others {
        let whole = me.hand.len() as i64;
        if n as i64 >= library - 3 {
            if !(maniac && g.can_win_game(p)) {
                return Some(0);
            }
        } else if whole + n as i64 > max_hand && whole > max_hand {
            return Some(0);
        }
    }
    // LifeLoseAi.chkDrawback for the player who drew.
    if let Some((amount, on_target)) = shape.loss
        && (!on_target || target == Some(p))
        && amount > 0
        && amount + 3 > me.life
    {
        return Some(0);
    }
    if let Some(n) = shape.loot
        && !discard::can_loot(g, p, id, cards, n)
    {
        return Some(0);
    }
    if let Some(who) = target {
        plan.announcement.targets = Some(vec![Target::Player(who)]);
    }
    if x_paid {
        plan.pay_x = Some(cards.clamp(0, 99) as u32);
    }
    Some(450)
}
