// SPDX-License-Identifier: GPL-3.0-or-later
//! Strategies from SpecialCardAi selected by compiled mechanics.
use super::*;
use ironsmith::{Color, object::CounterType};

// ForceOfWill.consider counts the source as one blue card. The second
// one must have mana value 3 or less. This check is specific to the
// exile-from-hand price, and must never suppress the normal cast.
pub(super) fn pitch(g: &GameState, p: PlayerId, source: ObjectId, alternate: bool) -> bool {
    !alternate
        || g.players[p.index()].hand.iter().copied().any(|id| {
            id != source
                && g.object(id)
                    .is_some_and(|o| o.colors().contains(Color::Blue) && mana_value(o) <= 3)
        })
}

// TheOneRing.consider checks the next upkeep and the number of cards
// the new burden counter would put into hand.
pub(super) fn burden(g: &GameState, p: PlayerId, id: ObjectId, profile: Profile) -> bool {
    if !g.can_lose_life(p) || !g.can_lose_game(p) {
        return true;
    }
    let player = &g.players[p.index()];
    let draw = 1 + i64::from(g.counter_count(id, CounterType::Named("burden".into())));
    i64::from(player.life) > draw
        && player.life > profile.settings().danger.0
        && (player.max_hand_size < 0
            || player.hand.len() as i64 + draw <= i64::from(player.max_hand_size))
}

use ironsmith::Effect;
use ironsmith_core::effect_capabilities::EffectKind as K;

// These strategies need the order of the instructions, not just the role of
// the leading one. A modal branch gets its own independent sequence.
#[derive(Default, Clone, Copy, Debug, PartialEq)]
pub(super) enum Sequence {
    #[default]
    Other,
    ShuffleHand,
    DrawSeven,
    Exile,
    Blink,
    NoncreatureRemoval,
    DiscardPair,
    Donate,
    ChainOfAcid,
    ChainOfSmog,
    TapFighter,
    OpponentChoosesFighter,
    Arena,
    CageChoice,
    CageExile,
    Cage,
    ExileLand,
    GraveExile,
    GraveLife,
    Scarab,
    Scavenger,
    CombatTribute,
    TributeSacrifice,
    TributeTap,
    Demon,
    Sacrifice,
    Reanimate,
    ConditionalDrain,
    NonbasicDamage,
    ExileTopDown,
    DelayedHand,
    SpellShield,
    BlueShield,
    BlackShield,
    Veil,
    Scry,
    ScryDraw,
    ChoosePlayer,
    Bounce,
    MultipleChoice,
    PlayGraveyard,
    Replay,
    // ReplaySpell: a graveyard target gains a way to be cast.
    ReplaySpell,
    FindGate,
    FindThree,
    RevealThree,
    OpponentPicks,
    Intuition,
    Survival,
    GateWin,
    ReplaceLand,
    LargerCreatures,
    NameCard,
    RandomHand,
    Scroll,
}
impl Sequence {
    pub fn observe(&mut self, e: &Effect, r: Role) {
        use Sequence::*;
        *self = match (*self, e.0.effect_kind()) {
            (state, K::CantEffect) => shield(state, e),
            (Other, K::ApplyContinuousEffect) if donate::transfer(e)=>Donate,
            (Other,K::DestroyEffect) if e.downcast_ref::<ironsmith::effects::DestroyEffect>().is_some_and(|x|
                matches!(x.spec.base(),ironsmith::ChooseSpec::Object(f) if f.excluded_card_types.as_slice()==[CardType::Creature])) => NoncreatureRemoval,
            (Other,K::DiscardEffect) if e.downcast_ref::<ironsmith::effects::DiscardEffect>().and_then(|x|x.count.constant_integer())==Some(2)=>DiscardPair,
            (s @ (NoncreatureRemoval|DiscardPair),K::CopySpellEffect)
                if e.downcast_ref::<ironsmith::effects::CopySpellEffect>().is_some_and(|x|matches!(x.target.base(),ironsmith::ChooseSpec::Source)) =>
                if s==NoncreatureRemoval {ChainOfAcid} else {ChainOfSmog},
            (Other, K::GrantBySpecEffect)
                if e.downcast_ref::<ironsmith::effects::GrantBySpecEffect>()
                    .is_some_and(|x| {
                        x.spec.zone == Zone::Graveyard
                            && matches!(x.spec.grantable, ironsmith::grant::Grantable::PlayFrom)
                            && x.player == ironsmith::PlayerFilter::You
                    }) =>
            {
                PlayGraveyard
            }
            (PlayGraveyard, K::ExileInsteadOfGraveyardEffect) => Replay,
            (Other, K::GrantEffect) if play::replay_grant(e) => ReplaySpell,
            (Other, K::ChooseObjectsEffect)
                if e.downcast_ref::<ironsmith::effects::ChooseObjectsEffect>()
                    .is_some_and(|x| {
                        x.is_search
                            && x.zone == Some(Zone::Library)
                            && x.filter.subtypes.contains(&ironsmith::Subtype::Gate)
                    }) =>
            {
                FindGate
            }
            (FindGate, K::WinTheGameEffect) => GateWin,
            (Other,K::ChooseObjectsEffect)
                if e.downcast_ref::<ironsmith::effects::ChooseObjectsEffect>()
                    .is_some_and(|x| x.is_search && x.zone==Some(Zone::Library)
                        && x.count.min==3 && x.count.max==Some(3)
                        && x.chooser==ironsmith::PlayerFilter::You) => FindThree,
            (FindThree,K::RevealTaggedEffect)=>RevealThree,
            (RevealThree,K::ChooseObjectsEffect)
                if e.downcast_ref::<ironsmith::effects::ChooseObjectsEffect>()
                    .is_some_and(|x| x.zone==Some(Zone::Library)
                        && x.count.max==Some(1) && !x.filter.tagged_constraints.is_empty()
                        && matches!(&x.chooser,ironsmith::PlayerFilter::Target(who) if **who==ironsmith::PlayerFilter::Opponent))=>OpponentPicks,
            (OpponentPicks,K::MoveToZoneEffect)
                if e.downcast_ref::<ironsmith::effects::MoveToZoneEffect>()
                    .is_some_and(|x| x.zone==Zone::Hand)=>Intuition,
            (Other, K::ChooseCardNameEffect) => NameCard,
            (NameCard, K::ChooseObjectsEffect)
                if e.downcast_ref::<ironsmith::effects::ChooseObjectsEffect>()
                    .is_some_and(|x| x.count.random && x.zone == Some(Zone::Hand)) =>
            {
                RandomHand
            }
            (RandomHand, K::DealDamageEffect) => Scroll,
            (Other, K::ChooseObjectsEffect)
                if e.downcast_ref::<ironsmith::effects::ChooseObjectsEffect>()
                    .is_some_and(|x| {
                        x.is_search
                            && x.zone == Some(Zone::Library)
                            && x.filter.card_types.contains(&CardType::Land)
                            && x.filter.supertypes.contains(&ironsmith::Supertype::Basic)
                            && matches!(x.chooser, ironsmith::PlayerFilter::ControllerOf(_))
                    }) =>
            {
                ReplaceLand
            }
            (Other, K::ScryEffect) => Scry,
            (Scry, K::DrawCardsEffect) => ScryDraw,
            (ScryDraw, K::ChoosePlayerEffect) => ChoosePlayer,
            (ChoosePlayer, K::ReturnToHandEffect) => Bounce,
            (Bounce, K::CreateTokenEffect) => MultipleChoice,
            (Other, K::ShuffleHandAndGraveyardIntoLibraryEffect) => ShuffleHand,
            (ShuffleHand, K::DrawCardsEffect)
                if e.downcast_ref::<ironsmith::effects::DrawCardsEffect>()
                    .and_then(|x| x.count.constant_integer())
                    == Some(7) =>
            {
                DrawSeven
            }
            (Other,K::ConditionalEffect) if backlash::conditional(e)=>ConditionalDrain,
            (Other, K::DealDamageEffect) if nonbasic_damage(e) => NonbasicDamage,
            (Other, K::ExileTopOfLibraryEffect)
                if e.downcast_ref::<ironsmith::effects::ExileTopOfLibraryEffect>()
                    .is_some_and(|x| {
                        x.face_down
                            && x.player == ironsmith::PlayerFilter::You
                            && x.count.constant_integer() == Some(1)
                    }) =>
            {
                ExileTopDown
            }
            (ExileTopDown, K::ScheduleDelayedTriggerEffect)
                if e.downcast_ref::<ironsmith::effects::ScheduleDelayedTriggerEffect>()
                    .is_some_and(|delayed| {
                        delayed
                            .effects
                            .segments
                            .iter()
                            .flat_map(|s| &s.default_effects)
                            .any(|child| {
                                cards::instruction(child)
                                    .downcast_ref::<ironsmith::effects::MoveToZoneEffect>()
                                    .is_some_and(|mv| mv.zone == Zone::Hand)
                            })
                    }) =>
            {
                DelayedHand
            }
            (Other,K::ChooseObjectsEffect)
                if e.downcast_ref::<ironsmith::effects::ChooseObjectsEffect>()
                    .is_some_and(|x|x.zone==Some(Zone::Hand)&&x.additional_zones.contains(&Zone::Graveyard)
                         && x.count.max==Some(1)&&x.filter.card_types.contains(&CardType::Creature)
                         && x.filter.card_types.contains(&CardType::Artifact))=>CageChoice,
            (CageChoice,K::ExileEffect)=>CageExile,
            (CageExile,K::PutCountersEffect) if e.downcast_ref::<ironsmith::effects::PutCountersEffect>()
                .is_some_and(|x|x.counter_type==CounterType::Named("cage".into()))=>Cage,
            (Other,K::ForPlayersEffect)
                if e.downcast_ref::<ironsmith::effects::ForPlayersEffect>()
                    .is_some_and(|x|x.filter==ironsmith::PlayerFilter::Opponent && offers_sacrifice(x))=>CombatTribute,
            (CombatTribute,K::SacrificePlayerEffect)=>TributeSacrifice,
            (TributeSacrifice,K::TapEffect) if e.downcast_ref::<ironsmith::effects::TapEffect>()
                .is_some_and(|x|matches!(x.target.base(),ironsmith::ChooseSpec::Source))=>TributeTap,
            (TributeTap,K::PutCountersEffect) if e.downcast_ref::<ironsmith::effects::PutCountersEffect>()
                .is_some_and(|x|x.counter_type==CounterType::PlusOnePlusOne && matches!(x.target.base(),ironsmith::ChooseSpec::Source))=>Demon,
            (Other,K::TapEffect)
                if e.downcast_ref::<ironsmith::effects::TapEffect>().is_some_and(|x|matches!(x.target.base(),ironsmith::ChooseSpec::Object(f)
                    if f.controller==Some(ironsmith::PlayerFilter::You)&&f.card_types.contains(&CardType::Creature)))=>TapFighter,
            (TapFighter,K::TargetOnlyEffect)
                if e.downcast_ref::<ironsmith::effects::TargetOnlyEffect>().is_some_and(|x|x.chooser==Some(ironsmith::PlayerFilter::Opponent))=>OpponentChoosesFighter,
            (OpponentChoosesFighter,K::FightEffect)=>Arena,
            (Other, K::ExileEffect) => match e
                .downcast_ref::<ironsmith::effects::ExileEffect>()
                .map(|x| x.spec.base())
            {
                Some(ironsmith::ChooseSpec::Object(f)) if f.zone == Some(Zone::Graveyard) => {
                    GraveExile
                }
                Some(ironsmith::ChooseSpec::Object(f))
                    if f.controller == Some(ironsmith::PlayerFilter::You)
                        && f.card_types.as_slice() == [CardType::Land] =>
                {
                    ExileLand
                }
                _ => Exile,
            },
            (Exile,K::MoveToZoneEffect) if blink::is_return(e)=>Blink,
            (Exile,K::ScheduleDelayedTriggerEffect) if e.downcast_ref::<ironsmith::effects::ScheduleDelayedTriggerEffect>()
                .is_some_and(|delayed|delayed.effects.segments.iter().flat_map(|s|&s.default_effects)
                    .any(|child|blink::is_return(cards::instruction(child))))=>Blink,
            (GraveExile,K::CreateTokenCopyEffect) if e.downcast_ref::<ironsmith::effects::CreateTokenCopyEffect>()
                .is_some_and(|x|x.set_base_power_toughness==Some((4,4))
                    &&x.set_subtypes.as_deref()==Some(&[ironsmith::Subtype::Zombie])
                    &&x.controller==ironsmith::PlayerFilter::You)=>Scarab,
            (GraveExile, K::GainLifeEffect)
                if e.downcast_ref::<ironsmith::effects::GainLifeEffect>()
                    .and_then(|x| x.amount.constant_integer())
                    == Some(2) =>
            {
                GraveLife
            }
            (GraveLife, K::ApplyContinuousEffect) => Scavenger,
            (Other, _) if r == Role::Exile => Exile,
            (
                Exile,
                K::SacrificePlayerEffect | K::SacrificeTargetEffect | K::EachPlayerSacrificesEffect,
            ) => Sacrifice,
            (Sacrifice, _) if r == Role::Return => Reanimate,
            _ => *self,
        }
    }
    pub fn consider(self, g: &GameState, p: PlayerId) -> Option<bool> {
        match self {
            // Timetwister uses the largest opposing hand, including seats
            // other than the opponent with least life.
            Self::DrawSeven => {
                let hand = g.players[p.index()].hand.len();
                Some(hand < 3 || opponents(g, p).any(|o| o.hand.len() > hand + 3))
            }
            Self::Reanimate => Some(reanimate(g, p)),
            // ChangeZoneAi.hiddenOriginPlayDrawbackAI tries to target
            // itself for a non-curse search. Intuition's second choice
            // explicitly requires an opponent. The reference declines
            // the voluntary cast even when it has computed a valid pile.
            Self::Intuition => Some(false),
            _ => None,
        }
    }
}

fn reanimate(g: &GameState, p: PlayerId) -> bool {
    // LivingDeath.consider avoids interfering with an already suspended
    // reanimation spell. Identify that pending spell by its compiled program.
    if g.exile.iter().any(|&id| {
        !g.is_face_down(id)
            && g.counter_count(id, CounterType::Time) > 0
            && g.object(id).is_some_and(|o| {
                o.owner == p
                    && o.spell_effect.as_deref().is_some_and(|prog| {
                        Plan::from_program(prog).strategy == Sequence::Reanimate
                    })
            })
    }) {
        return false;
    }
    let strength = |who: PlayerId| {
        let board = g
            .battlefield
            .iter()
            .copied()
            .filter(|&id| {
                g.current_controller(id) == Some(who)
                    && g.calculated_card_types(id).contains(&CardType::Creature)
            })
            .map(|id| i64::from(permanent(g, id)))
            .sum::<i64>();
        let grave = g.players[who.index()]
            .graveyard
            .iter()
            .copied()
            .filter(|&id| g.object(id).is_some_and(|o| o.is_creature()))
            .map(|id| i64::from(body(g, id).value))
            .sum::<i64>();
        (board, grave)
    };
    let (board, grave) = strength(p);
    if grave == 0 {
        return false;
    }
    // Forge takes two independent maxima, even when they belong to
    // different opponents.
    let (their_board, their_grave) = opponents(g, p)
        .map(|o| strength(o.id))
        .fold((0, 0), |(a, b), (c, d)| (a.max(c), b.max(d)));
    grave - board > their_grave - their_board + 320
}

pub(super) fn activation(
    g: &GameState,
    p: PlayerId,
    source: ObjectId,
    act: &ironsmith::ability::ActivatedAbility,
    plan: &Plan,
    score: i32,
) -> i32 {
    if plan.strategy == Sequence::Scroll {
        let hand = &g.players[p.index()].hand;
        return if common_name(g, p).is_some_and(|(_, n)| n == hand.len()) {
            600
        } else {
            0
        };
    }
    let role = plan.primary;
    let costs = act.mana_cost.costs();
    if plan.strategy == Sequence::DelayedHand
        && costs.len() == 1
        && costs[0].life_amount() == Some(1)
    {
        return if delayed_hand(g, p, source) { 200 } else { 0 };
    }
    // NullBrooch.consider: keep a hand with multiple cards unless forced
    // to empty it. This is distinct from countering by discarding one card.
    if role == Role::Counter
        && costs.iter().any(|cost| {
            cost.effect_ref()
                .is_some_and(|e| cards::instruction(e).0.effect_kind() == K::DiscardHandEffect)
        })
        && g.players[p.index()].hand.len() > 1
    {
        return 0;
    }
    // YawgmothsBargain.consider: drawing at the opponent's end step after
    // a turn with no playable cards gets a separate hand-size threshold.
    if role == Role::Draw && costs.len() == 1 && costs[0].life_amount() == Some(1) {
        let player = &g.players[p.index()];
        // DrawAi.checkPhaseRestrictions still applies before main 2.
        if player.library.is_empty() || !matches!(g.turn.phase, Phase::NextMain | Phase::Ending) {
            return 0;
        }
        let vise = vise(g);
        let stalled = g.turn.step == Some(Step::End)
            && g.next_player_in_game_after(g.turn.active_player) == Some(p)
            && g.turn_store.turn_history.spells_cast_by_player(p) == 0
            && g.last_turn_history_for_player(p).is_none_or(|h| {
                h.spells_cast_by_player(p) == 0 && h.lands_entered_under_controller(p) == 0
            });
        let hand = player.hand.len() as i64;
        let limit = i64::from(player.max_hand_size);
        let use_now = if stalled {
            if vise { hand < limit } else { hand == limit }
        } else {
            !(vise && hand + 1 > 4)
                && g.turn.active_player == p
                && (limit < 0 || hand < limit)
        };
        return if use_now { score.max(200) } else { 0 };
    }
    score
}

// "Any opponent may sacrifice a creature": every opponent decides for
// themselves, and the accepted sacrifices happen together.
fn offers_sacrifice(offer: &ironsmith::effects::ForPlayersEffect) -> bool {
    let [action] = offer.effects.as_slice() else {
        return false;
    };
    cards::instruction(action)
        .downcast_ref::<ironsmith::effects::MayEffect>()
        .and_then(|may| may.effects.last())
        .is_some_and(|e| cards::instruction(e).0.effect_kind() == K::SacrificePlayerEffect)
}

fn nonbasic_damage(e: &Effect) -> bool {
    use ironsmith::{PlayerFilter, Supertype, Value};
    let Some(d) = e.downcast_ref::<ironsmith::effects::DealDamageEffect>() else {
        return false;
    };
    if !matches!(
        d.target,
        ironsmith::ChooseSpec::Player(PlayerFilter::IteratedPlayer)
    ) {
        return false;
    }
    let filter = match d.amount.unhinted() {
        Value::Scaled(count, 2) => match count.unhinted() {
            Value::Count(f) => f,
            _ => return false,
        },
        Value::CountScaled(f, 2) => f,
        _ => return false,
    };
    filter.zone == Some(Zone::Battlefield)
        && filter.controller == Some(PlayerFilter::IteratedPlayer)
        && filter.card_types.contains(&CardType::Land)
        && filter.excluded_supertypes.contains(&Supertype::Basic)
}

// SpecialCardAi.PriceOfProgress compares nonbasic lands as a fraction
// of life. The denominator for opponents is the table minimum even
// when the current opponent has more life.
pub(super) fn price(g: &GameState, p: PlayerId) -> bool {
    if g.turn.turn_number < 10 {
        return false;
    }
    let nonbasics = |who| {
        g.battlefield
            .iter()
            .filter(|&&id| {
                g.current_controller(id) == Some(who)
                    && !g.is_phased_out(id)
                    && g.calculated_card_types(id).contains(&CardType::Land)
                    && !g.current_has_supertype(id, ironsmith::Supertype::Basic)
            })
            .count() as i32
    };
    let mine = nonbasics(p);
    let ratio = mine as f64 / f64::from(g.players[p.index()].life);
    let lowest = f64::from(weakest(g, p).life);
    let mut willing = true;
    for opponent in opponents(g, p) {
        let theirs = nonbasics(opponent.id);
        if theirs == 0 {
            willing = false;
            continue;
        }
        if opponent.life <= 2 * theirs {
            return true;
        }
        let other = theirs as f64 / lowest;
        if ratio > other || (ratio == other && mine > theirs) {
            willing = false;
        }
    }
    willing
}

// SpecialCardAi.Necropotence counts pending face-down cards as part
// of the eventual hand. No face-down card identity is read.
fn delayed_hand(g: &GameState, p: PlayerId, source: ObjectId) -> bool {
    let me = &g.players[p.index()];
    if me.library.is_empty() || !g.stack.is_empty() {
        return false;
    }
    // Prefer an existing pay-1-life draw permanent (Yawgmoth's Bargain).
    if g.battlefield.iter().any(|&id| {
        id != source
            && !g.is_phased_out(id)
            && g.current_controller(id) == Some(p)
            && g.object(id).is_some_and(life_draw)
    }) {
        return false;
    }
    let vise = vise(g);
    let reserved = g
        .get_exiled_with_source_links(source)
        .iter()
        .filter(|&&id| g.exile.contains(&id) && g.is_face_down(id))
        .count();
    let hand = (me.hand.len() + reserved) as i64;
    let limit = i64::from(me.max_hand_size);
    if g.turn.phase != Phase::NextMain {
        return false;
    }
    if g.next_player_in_game_after(g.turn.active_player) == Some(p)
        && g.turn_store.turn_history.spells_cast_by_player(p) == 0
        && g.last_turn_history_for_player(p).is_none_or(|h| {
            h.spells_cast_by_player(p) == 0 && h.lands_entered_under_controller(p) == 0
        })
    {
        return if vise { hand < limit } else { hand == limit };
    }
    !(vise && hand >= 4) && g.turn.active_player == p && (limit < 0 || hand < limit)
}

// An activated ability whose only cost is 1 life and whose effect is a draw.
fn life_draw(o: &Object) -> bool {
    o.abilities.iter().any(|a| {
        let AbilityKind::Activated(act) = &a.kind else {
            return false;
        };
        let costs = act.mana_cost.costs();
        costs.len() == 1
            && costs[0].life_amount() == Some(1)
            && Plan::from_program(&act.effects).primary == Role::Draw
    })
}

// SpecialCardAi checks for a Black Vise anywhere on the battlefield: an
// upkeep trigger dealing damage equal to cards in hand minus four.
fn vise(g: &GameState) -> bool {
    use ironsmith::Value;
    use ironsmith_core::trigger_model::TriggerKind;
    g.battlefield.iter().any(|&id| {
        !g.is_phased_out(id)
            && g.object(id).is_some_and(|o| {
                o.abilities.iter().any(|a| {
                    let AbilityKind::Triggered(t) = &a.kind else {
                        return false;
                    };
                    matches!(
                        t.trigger.compiled_model().map(|m| &m.kind),
                        Some(TriggerKind::BeginningOfUpkeep { .. })
                    ) && t
                        .effects
                        .segments
                        .iter()
                        .flat_map(|s| &s.default_effects)
                        .any(|e| {
                            cards::instruction(e)
                                .downcast_ref::<ironsmith::effects::DealDamageEffect>()
                                .is_some_and(|d| match d.amount.unhinted() {
                                    Value::Add(a, b) => {
                                        matches!(a.unhinted(), Value::Count(f) if f.zone == Some(Zone::Hand))
                                            && matches!(b.unhinted(), Value::Fixed(-4))
                                    }
                                    _ => false,
                                })
                        })
                })
            })
    })
}

fn shield(state: Sequence, e: &Effect) -> Sequence {
    use Sequence::*;
    use ironsmith::{PlayerFilter::You, effect::Restriction};
    let Some(cant) = e.downcast_ref::<ironsmith_core::CantEffect>() else {
        return state;
    };
    match &cant.restriction {
        Restriction::BeCountered(f) if f.controller == Some(You) => SpellShield,
        Restriction::PlayerHexproofFrom(You, f)
            if matches!(state, SpellShield | BlueShield | BlackShield | Veil) =>
        {
            let blue = matches!(state, BlueShield | Veil)
                || f.colors.is_some_and(|c| c.contains(Color::Blue));
            let black = matches!(state, BlackShield | Veil)
                || f.colors.is_some_and(|c| c.contains(Color::Black));
            match (blue, black) {
                (true, true) => Veil,
                (true, false) => BlueShield,
                (false, true) => BlackShield,
                _ => state,
            }
        }
        _ => state,
    }
}

// SpecialCardAi.VeilOfSummer responds to any opposing counter targeting
// our spell, or to a blue or black targeted threat to us or our cards.
pub(super) fn protect(g: &GameState, p: PlayerId) -> bool {
    let Some(top) = g.stack.last() else {
        return false;
    };
    if !g.are_opponents(p, top.controller)
        || top.targets.is_empty()
        || g.is_face_down(top.object_id)
    {
        return false;
    }
    let Some(o) = g.object(top.object_id) else {
        return false;
    };
    if o.spell_effect
        .as_deref()
        .is_some_and(|prog| Plan::from_program(prog).primary == Role::Counter)
    {
        return top
            .targets
            .iter()
            .find_map(|t| match t {
                Target::Object(id) => g
                    .stack
                    .iter()
                    .find(|s| s.ability_id.is_none() && s.object_id == *id),
                _ => None,
            })
            .is_some_and(|s| s.controller == p);
    }
    (o.colors().contains(Color::Blue) || o.colors().contains(Color::Black))
        && top.targets.iter().any(|t| match *t {
            Target::Player(who) => who == p,
            Target::Object(id) => g.current_controller(id) == Some(p),
        })
}

// SpecialCardAi.PhyrexianDreadnought. Recognize a triggered sacrifice
// unless a group of creatures with a minimum total power is sacrificed.
// The amount comes from the compiled cost, including on renamed cards.
pub(super) fn sacrifice_threshold(o: &Object) -> Option<i64> {
    use ironsmith::{
        effect::ChoiceAggregateMetric,
        effects::{ChooseObjectsEffect, UnlessPaysEffect},
    };
    o.abilities.iter().find_map(|a| {
        let AbilityKind::Triggered(t) = &a.kind else {
            return None;
        };
        t.effects
            .segments
            .iter()
            .flat_map(|s| &s.default_effects)
            .find_map(|e| {
                let pay = cards::instruction(e).downcast_ref::<UnlessPaysEffect>()?;
                if !pay.effects.iter().any(|e| {
                    matches!(
                        cards::instruction(e).0.effect_kind(),
                        K::SacrificeTargetEffect | K::SacrificePlayerEffect
                    )
                }) || !pay
                    .cost
                    .costs()
                    .iter()
                    .filter_map(|c| c.effect_ref())
                    .any(|e| cards::instruction(e).0.effect_kind() == K::SacrificePlayerEffect)
                {
                    return None;
                }
                pay.cost
                    .costs()
                    .iter()
                    .filter_map(|c| c.effect_ref())
                    .find_map(|e| {
                        let choice = cards::instruction(e).downcast_ref::<ChooseObjectsEffect>()?;
                        let constraint = choice.aggregate_constraint.as_ref()?;
                        if constraint.metric != ChoiceAggregateMetric::Power
                            || !choice.filter.card_types.contains(&CardType::Creature)
                        {
                            return None;
                        }
                        constraint
                            .minimum
                            .as_ref()?
                            .constant_integer()
                            .filter(|v| *v > 0)
                    })
            })
    })
}

pub(super) fn sacrifice_group(
    g: &GameState,
    player: PlayerId,
    source: &Object,
    ids: impl Iterator<Item = ObjectId>,
    mut needed: i64,
) -> Option<Vec<ObjectId>> {
    let mut options = Vec::new();
    for id in ids {
        let Some(o) = g.object(id) else { continue };
        if g.current_controller(id) != Some(player)
            || !g.battlefield.contains(&id)
            || g.is_phased_out(id)
            || !g.calculated_card_types(id).contains(&CardType::Creature)
            || (!g.is_face_down(id) && o.name == source.name)
        {
            continue;
        }
        let unit = body(g, id);
        if unit.power > 0 {
            options.push((id, unit));
        }
    }
    options.sort_by_key(|(_, unit)| unit.value);
    let mut result = vec![];
    for (id, unit) in options {
        result.push(id);
        needed -= i64::from(unit.power);
        if needed <= 0 {
            return Some(result);
        }
    }
    None
}

pub(super) fn weakest_body(g: &GameState, player: PlayerId) -> Option<i32> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&id| {
            g.current_controller(id) == Some(player)
                && !g.is_phased_out(id)
                && g.calculated_card_types(id).contains(&CardType::Creature)
        })
        .map(|id| body(g, id).value)
        .min()
}

// SpecialCardAi.MultipleChoice checks whether an opponent could
// simply return a cheap creature before committing to the higher X.
pub(super) fn multiple_choice(g: &GameState, p: PlayerId, max: u32) -> u32 {
    let draw = max >= 1 && g.players[p.index()].library.len() >= 3;
    let bounce = max >= 2
        && opponents(g, p)
            .filter_map(|o| weakest_body(g, o.id))
            .min()
            .is_some_and(|v| v > 210);
    match max {
        4.. if draw && bounce => 4,
        3.. => 3,
        _ if bounce => 2,
        _ => u32::from(draw),
    }
}

// YawgmothsWill.consider calls getAllPossibleAbilities before changing the
// zone on its copy. A normal hand-only spell has already been filtered out.
pub(super) fn replay(g: &GameState, p: PlayerId, source: ObjectId, memory: &mut Memory) -> bool {
    use ironsmith::{
        costs::PaymentReason,
        mana_payment::{ManaPaymentRequest, check_mana_payment},
    };
    let Some(origin) = g.object(source) else {
        return false;
    };
    if g.turn.active_player != p {
        return false;
    }
    let reserve = mana_value(origin) as u32 + 2;
    let grants = &g.effect_store.grant_registry;
    let mut halves = 0;
    for &id in &g.players[p.index()].graveyard {
        let Some(o) = g.object(id) else { continue };
        if o.is_land() || g.is_face_down(id) || (!o.is_permanent() && o.name == origin.name) {
            continue;
        }
        let normal = grants.card_can_play_from_zone(g, id, Zone::Graveyard, p);
        let other = grants.granted_alternative_casts_for_card(g, id, Zone::Graveyard, p);
        let alternatives = o
            .alternative_casts
            .iter()
            .filter(|m| m.cast_from_zone() == Zone::Graveyard)
            .chain(other.iter().map(|grant| &grant.method));
        if !normal && alternatives.clone().next().is_none() {
            continue;
        }
        if let Some(program) = o.spell_effect.as_deref() {
            let next = Plan::from_program(program);
            if next.primary == Role::Counter || next.strategy == Sequence::Replay {
                continue;
            }
        }
        if spell::cast(g, p, id, o, &ironsmith::CastingMethod::Normal, memory).0 <= 0 {
            continue;
        }
        let costs = o
            .mana_cost
            .as_deref()
            .filter(|_| normal)
            .into_iter()
            .chain(alternatives.filter_map(|m| m.mana_cost().or(o.mana_cost.as_deref())));
        for cost in costs {
            if cost.has_x() || cost.mana_value() != 0 {
                let request = ManaPaymentRequest::new(
                    p,
                    id,
                    PaymentReason::CastSpell,
                    cost.add_generic(reserve),
                )
                .with_spend_policy(g.mana_spend_policy_for_cast(p, Some(id)));
                if check_mana_payment(g, &request).is_err() {
                    continue;
                }
            }
            halves += if o.card_types.contains(&CardType::Instant)
                || o.card_types.contains(&CardType::Sorcery)
            {
                1
            } else {
                2
            };
        }
    }
    halves >= 6
}

// Maze's End checks for a Gate in the library before activating. Count
// registered copies still unaccounted for, without inspecting hidden cards.
pub(super) fn gate_search(g: &GameState, p: PlayerId, memory: &Memory) -> bool {
    if g.turn.step != Some(Step::End)
        || g.turn_store
            .extra_turns
            .last()
            .copied()
            .or_else(|| g.next_player_in_game_after(g.turn.active_player))
            != Some(p)
    {
        return false;
    }
    let me = &g.players[p.index()];
    if me.library.is_empty() {
        return false;
    }
    let known = me
        .hand
        .iter()
        .chain(me.graveyard.iter())
        .chain(g.battlefield.iter())
        .chain(g.exile.iter())
        .chain(g.command_zone.iter())
        .filter(|&&id| {
            !g.is_face_down(id)
                && g.object(id).is_some_and(|o| {
                    o.owner == p
                        && o.kind != ironsmith::object::ObjectKind::Token
                        && o.has_subtype(ironsmith::Subtype::Gate)
                })
        })
        .count();
    memory.starting_gates.is_some_and(|n| n > known)
}

pub(super) fn gate_choice(
    g: &GameState,
    c: &SelectObjectsContext,
    memory: &mut Memory,
) -> Option<ObjectId> {
    let mut gates = Vec::new();
    for option in c.candidates.iter().filter(|v| v.legal) {
        let Some(o) = g.object(option.id) else {
            continue;
        };
        if o.owner != c.player
            || o.zone != Zone::Library
            || option.name != o.name.as_str()
            || !o.has_subtype(ironsmith::Subtype::Gate)
        {
            continue;
        }
        let duplicate = g.battlefield.iter().any(|&id| {
            !g.is_face_down(id)
                && !g.is_phased_out(id)
                && g.current_controller(id) == Some(c.player)
                && g.object(id).is_some_and(|other| {
                    other.has_subtype(ironsmith::Subtype::Gate) && o.name == other.name
                })
        });
        if !duplicate {
            return Some(option.id);
        }
        gates.push(option.id);
    }
    match gates.as_slice() {
        [] => None,
        [only] => Some(*only),
        _ => Some(gates[memory.roll(gates.len() as u64) as usize]),
    }
}

// CursedScroll.chooseCard keeps the first name on tied counts.
pub(super) fn common_name(g: &GameState, p: PlayerId) -> Option<(&str, usize)> {
    let hand = &g.players[p.index()].hand;
    let mut counts = std::collections::HashMap::new();
    for &id in hand {
        if let Some(o) = g.object(id) {
            *counts.entry(o.name.as_str()).or_insert(0usize) += 1;
        }
    }
    let mut best = None;
    for &id in hand {
        let name = g.object(id)?.name.as_str();
        let count = counts[name];
        if best.is_none_or(|(_, n)| count > n) {
            best = Some((name, count))
        }
    }
    best
}

// FellTheMighty chooses the weakest by power before checking legality.
// It won't substitute the next creature if the weakest has shroud.
pub(super) fn smaller_target(g: &GameState, p: PlayerId) -> Option<ObjectId> {
    let creatures = || {
        g.battlefield.iter().copied().filter(|&id| {
            !g.is_phased_out(id) && g.calculated_card_types(id).contains(&CardType::Creature)
        })
    };
    let ours = creatures()
        .filter(|&id| g.current_controller(id) == Some(p))
        .map(|id| (id, body(g, id).power))
        .min_by_key(|&(_, power)| power)?;
    let total = creatures()
        .filter(|&id| {
            g.current_controller(id)
                .is_some_and(|who| g.are_opponents(p, who))
        })
        .map(|id| body(g, id))
        .filter(|unit| unit.power > ours.1)
        .map(|unit| i64::from(unit.value))
        .sum::<i64>();
    (total > 200).then_some(ours.0)
}

// Priority can pass again before resolution, clearing the original intent.
// Use the stack program if present and otherwise recover an unambiguous
// non-mana activation from the source that issued the prompt.
pub(super) fn activation_matches(
    g: &GameState,
    id: ObjectId,
    memory: &Memory,
    strategy: Sequence,
) -> bool {
    if Plan::current(g, id, memory).strategy == strategy {
        return true;
    }
    let Some(o) = g.object(id) else { return false };
    if g.is_face_down(id)
        || g.stack
            .iter()
            .any(|s| s.object_id == id || s.ability_id == Some(id))
    {
        return false;
    }
    let mut acts = o.abilities.iter().filter_map(|a| match &a.kind {
        AbilityKind::Activated(act) if !a.is_mana_ability() => Some(act),
        _ => None,
    });
    acts.next()
        .is_some_and(|act| Plan::from_program(&act.effects).strategy == strategy)
        && acts.next().is_none()
}

// PithingNeedle.chooseCard uses the restriction on the chosen name.
// Do not apply this ranking to every prompt for a card name.
pub(super) fn limits_named_abilities(o: &Object) -> bool {
    o.abilities.iter().any(|a| {
        let AbilityKind::Static(s) = &a.kind else {
            return false;
        };
        matches!(s.rule_restriction_parts(),
            Some((ironsmith::effect::Restriction::ActivateNonManaAbilitiesOf(filter),_,_))
            if filter.name.as_deref()==Some("{chosen name}"))
    })
}

pub(super) fn activated_threat(
    g: &GameState,
    c: &TextInputContext,
    memory: &mut Memory,
) -> Option<String> {
    let opponents: Vec<_> = opponents(g, c.player).map(|p| p.id).collect();
    for board in [true, false] {
        let mut candidates = Vec::new();
        for &who in &opponents {
            let mut inspect = |id: ObjectId| {
                if g.is_face_down(id) || g.is_phased_out(id) {
                    return;
                }
                let Some(o) = g.object(id) else { return };
                let usable = |a: &ironsmith::Ability| {
                    matches!(a.kind, AbilityKind::Activated(_)) && !a.is_mana_ability()
                };
                let relevant = if board {
                    g.current_controller(id) == Some(who)
                        && g.current_abilities(id)
                            .is_some_and(|v| v.iter().any(usable))
                } else {
                    o.owner == who && o.abilities.iter().any(usable)
                };
                if relevant && c.allows_card_name(g, o.name.as_str()) {
                    let rank = if o.card_types.contains(&CardType::Planeswalker) {
                        (2, mana_value(o))
                    } else if o.is_creature() {
                        (1, body(g, id).value)
                    } else {
                        (0, 0)
                    };
                    candidates.push((rank, o.name.to_string()));
                }
            };
            if board {
                for &id in &g.battlefield {
                    inspect(id)
                }
            } else {
                for &id in g.players[who.index()]
                    .graveyard
                    .iter()
                    .chain(g.exile.iter())
                {
                    inspect(id)
                }
            }
        }
        if let Some(&best) = candidates.iter().map(|(rank, _)| rank).max() {
            // Collections.shuffle in the noncreature fallback uses an
            // independent, unseeded Java source. Keep replay deterministic.
            let index = if best.0 == 0 && candidates.len() > 1 {
                Memory::new(memory.sequence).roll(candidates.len() as u64) as usize
            } else {
                0
            };
            return candidates
                .into_iter()
                .filter(|(rank, _)| *rank == best)
                .nth(index)
                .map(|(_, name)| name);
        }
    }
    let fallback = "Liliana of the Veil";
    c.allows_card_name(g, fallback).then(|| fallback.to_owned())
}

// SpecialAiLogic.preferHasteForRiot. The compiler emits the counter mode
// first and the haste mode second, both for printed and granted riot.
pub(super) fn riot(g: &GameState, c: &SelectOptionsContext) -> Option<usize> {
    use ironsmith::ability::{PresentationKeyword, PresentationLabel};
    if c.min != 1 || c.max != 1 || c.options.len() != 2 {
        return None;
    }
    let id = c.source?;
    let card = g.object(id)?;
    if !card.abilities.iter().any(|a| {
        let AbilityKind::Static(s) = &a.kind else {
            return false;
        };
        matches!(
            s.compiled_model().map(|m| &m.payload),
            Some(
                ironsmith_core::StaticAbilityPayload::AsEntersEffectProgram {
                    presentation_label: Some(PresentationLabel::Keyword(PresentationKeyword::Riot)),
                    ..
                }
            )
        )
    }) {
        return None;
    }
    let before = matches!(g.turn.phase, Phase::Beginning | Phase::FirstMain)
        || g.turn.step == Some(Step::BeginCombat);
    let haste = !g.can_have_counter_type_placed(id, CounterType::PlusOnePlusOne)
        || (g.turn.active_player == c.player
            && before
            && !g.object_has_static_ability_id(id, Key::Haste)
            && opponents(g, c.player)
                .any(|op| op.life < g.calculated_power(id).or_else(|| card.power()).unwrap_or(0)));
    c.options
        .iter()
        .find(|opt| opt.legal && opt.index == usize::from(haste))
        .map(|opt| opt.index)
}
