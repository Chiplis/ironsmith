//! Open decklists, hidden hands. No hidden-zone enumeration except the
//! acting seat's own hand. All exiled cards are face up in these fixtures.
use crate::cards::{self, Trick};
use crate::{
    CardDefinition, CardDefinitionBuilder, CardId, CardType, ChooseSpec, Effect, GameState,
    PlayerId, Zone, advanced,
    curriculum::mana,
    mechanics::{Counts, has},
};
use ironsmith::{
    ObjectId,
    decision::LegalAction,
    decisions::context::PriorityContext,
    game_state::{Step, Target},
};
use ironsmith_core::{StaticAbilityId as Key, Until};
use std::{collections::BTreeMap, rc::Rc};

pub const PUMP: &str = "Surge";
pub const BURN: &str = "Flare";
pub fn deck(fast: bool) -> Vec<CardDefinition> {
    let mut cards = advanced::extended(fast);
    let spell = |name: &str, cost, effect| {
        CardDefinitionBuilder::new(CardId::new(), name)
            .card_types(vec![CardType::Instant])
            .mana_cost(mana(cost))
            .with_spell_effect(vec![effect])
            .build()
    };
    let pump = spell(
        PUMP,
        1,
        Effect::pump(3, 3, ChooseSpec::target_creature(), Until::EndOfTurn),
    );
    let burn = spell(
        BURN,
        2,
        Effect::deal_damage(3, ChooseSpec::target_creature()),
    );
    // Keep one copy of each earlier ability and both sorcery routes.
    let boosts = if fast { 4 } else { 2 };
    for (j, i) in [22, 30, 36, 37, 38, 39].into_iter().enumerate() {
        cards[i] = if j < boosts {
            pump.clone()
        } else {
            burn.clone()
        };
    }
    cards
}

pub type List = BTreeMap<String, usize>;
#[derive(Default, Clone, Debug, PartialEq)]
pub struct Lists {
    counts: Rc<[List; 2]>,
    profiles: Rc<[BTreeMap<String, (cards::Features, Option<Trick>)>; 2]>,
}
impl Lists {
    pub fn new(decks: [&[CardDefinition]; 2]) -> Self {
        let profiles = decks.map(|deck| {
            let mut profiles = BTreeMap::new();
            for d in deck {
                profiles.entry(d.name().to_owned()).or_insert_with(|| {
                    let o = cards::face(d);
                    (cards::features(&o), cards::trick(&o))
                });
            }
            profiles
        });
        let counts = decks.map(|deck| {
            let mut list = List::new();
            for card in deck {
                *list.entry(card.name().to_string()).or_default() += 1;
            }
            list
        });
        Self {
            counts: Rc::new(counts),
            profiles: Rc::new(profiles),
        }
    }
    pub fn starting(&self) -> &[List; 2] {
        &self.counts
    }
    pub fn profiles(&self, seat: usize) -> impl Iterator<Item = (&str, usize, &cards::Features)> {
        self.profiles[seat]
            .iter()
            .map(move |(name, (features, _))| (name.as_str(), self.counts[seat][name], features))
    }
    pub fn interactive(&self) -> bool {
        self.profiles
            .iter()
            .any(|d| d.values().any(|(_, role)| role.is_some()))
    }
    pub fn unseen(&self, g: &GameState, seat: usize) -> List {
        let mut counts = self.counts[seat].clone();
        let public = g
            .battlefield
            .iter()
            .chain(g.exile.iter())
            .chain(g.command_zone.iter())
            .chain(g.players[seat].graveyard.iter())
            .chain(
                g.stack
                    .iter()
                    .filter(|s| s.ability_id.is_none())
                    .map(|s| &s.object_id),
            );
        for &id in public {
            if g.is_face_down(id) {
                continue;
            }
            let Some(o) = g.object(id) else { continue };
            if o.owner.index() == seat
                && let Some(n) = counts.get_mut(o.name.as_str())
            {
                *n = n.saturating_sub(1);
            }
        }
        counts
    }
}

// Exact sampling without replacement under a uniform unknown-hand prior.
// Spending choices can bias that prior in real games.
fn miss(total: usize, copies: usize, draws: usize) -> f32 {
    (0..draws.min(total)).fold(1., |p, i| {
        p * (total - i).saturating_sub(copies) as f32 / (total - i) as f32
    })
}
pub fn mana_up(g: &GameState, seat: usize) -> usize {
    g.battlefield
        .iter()
        .filter(|&&id| {
            let o = g.object(id).unwrap();
            o.is_land() && g.controller_of(o).index() == seat && !g.is_tapped(id)
        })
        .count()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Belief {
    // Distribution over no answer, pump only, burn only, either.
    pub probabilities: [f32; 4],
    pub pump: bool,
    pub burn: bool,
}
impl Belief {
    pub fn odds(g: &GameState, lists: &Lists, foe: usize, mana: usize) -> [f32; 4] {
        let list = lists.unseen(g, foe);
        let n = list.values().sum();
        let h = g.players[foe].hand.len();

        let count = |role: Trick, cost| {
            if mana >= cost {
                lists.profiles[foe]
                    .iter()
                    .filter(|(_, (_, r))| *r == Some(role))
                    .map(|(name, _)| list[name])
                    .sum::<usize>()
            } else {
                0
            }
        };
        let (p, b) = (count(Trick::Pump, 1), count(Trick::Burn, 2));
        let (no_p, no_b, none) = (miss(n, p, h), miss(n, b, h), miss(n, p + b, h));
        [
            none,
            no_b - none,
            no_p - none,
            (1. - no_p - no_b + none).max(0.),
        ]
    }
    pub fn new(g: &GameState, lists: &Lists, actor: PlayerId) -> Self {
        let me = actor.index();
        let own = mana_up(g, me);
        let ready = |role: Trick, cost| {
            own >= cost
                && g.players[me]
                    .hand
                    .iter()
                    .any(|&id| cards::trick(g.object(id).unwrap()) == Some(role))
        };
        Self {
            probabilities: Self::odds(g, lists, me ^ 1, mana_up(g, me ^ 1)),
            pump: ready(Trick::Pump, 1),
            burn: ready(Trick::Burn, 2),
        }
    }
}

pub fn instant(g: &GameState, a: &LegalAction) -> bool {
    matches!(a,LegalAction::CastSpell{spell_id,..} if g.object(*spell_id).and_then(cards::trick).is_some())
}
fn hp(g: &GameState, id: ObjectId) -> i32 {
    g.calculated_toughness(id).unwrap_or(0) - g.damage_on(id) as i32
}
fn power(g: &GameState, id: ObjectId) -> i32 {
    g.calculated_power(id).unwrap_or(0).max(0)
}

// Only choose a line from legal spells. Its target is checked against the
// engine's actual target menu when it asks for the declaration.
pub fn priority(
    g: &GameState,
    ctx: &PriorityContext,
    events: &mut Counts,
) -> Option<(LegalAction, ObjectId)> {
    let find = |key: Trick| {
        ctx.actions.iter().find(|a| match a {
            LegalAction::CastSpell {
                spell_id,
                from_zone: Zone::Hand,
                ..
            } => g.object(*spell_id).and_then(cards::trick) == Some(key),
            _ => false,
        })
    };
    let pump = find(Trick::Pump);
    let burn = find(Trick::Burn);
    if pump.is_none() && burn.is_none() {
        return None;
    }
    let me = ctx.player;
    let friendly = |id| g.controller_of(g.object(id).unwrap()) == me;
    let alive = |id| g.battlefield.contains(&id);
    let can_kill = |id| !has(g, id, Key::Indestructible) && hp(g, id) <= 3;
    let mut choose = |spell: &LegalAction, id, event| {
        *events.entry(event).or_default() += 1;
        let key = match spell {
            LegalAction::CastSpell { spell_id, .. }
                if g.object(*spell_id).and_then(cards::trick) == Some(Trick::Pump) =>
            {
                "surge_casts"
            }
            _ => "flare_casts",
        };
        *events.entry(key).or_default() += 1;
        Some((spell.clone(), id))
    };
    if let Some(top) = g.stack.last() {
        if top.controller == me {
            return None;
        }
        let [Target::Object(id)] = top.targets.as_slice() else {
            return None;
        };
        let id = *id;
        if !alive(id) {
            return None;
        }
        let source = g.object(top.object_id)?;
        if let Some(p) = pump
            && friendly(id)
            && cards::direct_damage(source) == Some(3)
            && can_kill(id)
            && hp(g, id) > 0
        {
            return choose(p, id, "save_response");
        }
        if let Some(b) = burn
            && !friendly(id)
            && cards::trick(source) == Some(Trick::Pump)
            && can_kill(id)
        {
            return choose(b, id, "removal_response");
        }
        return None;
    }
    let defending = g.turn.active_player != me;
    // Let the active player expose combat plans before spending removal.
    if defending
        && g.turn.step == Some(Step::End)
        && let Some(b) = burn
        && let Some(id) = g
            .battlefield
            .iter()
            .copied()
            .filter(|&id| g.object(id).unwrap().is_creature() && !friendly(id) && can_kill(id))
            .max_by_key(|&id| power(g, id))
    {
        return choose(b, id, "end_step_removal");
    }
    if g.turn.step != Some(Step::DeclareBlockers) {
        return None;
    }
    let c = g.combat.as_ref()?;
    let mut best = None;
    let mut score = 0;
    let mut propose = |s, i, action, event| {
        if s > score {
            score = s;
            best = Some((action, i, event));
        }
    };
    let mut damage = 0;
    let mut finisher = None;
    for a in &c.attackers {
        let id = a.creature;
        if !alive(id) {
            continue;
        }
        let blockers: Vec<_> = c
            .blockers
            .get(&id)
            .into_iter()
            .flatten()
            .copied()
            .filter(|&b| alive(b))
            .collect();
        let hits = if has(g, id, Key::DoubleStrike) { 2 } else { 1 };
        let p = power(g, id);
        if blockers.is_empty() && (!c.blocked_attackers.contains(&id) || has(g, id, Key::Trample)) {
            damage += hits * p;
            if !defending
                && let Some(t) = pump
                && finisher.is_none_or(|(n, _, _)| hits > n)
            {
                finisher = Some((hits, t, id));
            }
        }
        if defending
            && let Some(b) = burn
            && can_kill(id)
            && p > 0
        {
            propose(4 + hits * p, id, b, "combat_removal");
        }
        for &blocker in &blockers {
            let (unit, enemy) = if defending {
                (blocker, id)
            } else {
                (id, blocker)
            };
            if !defending
                && let Some(b) = burn
                && can_kill(blocker)
                && (power(g, blocker) >= hp(g, id)
                    || has(g, blocker, Key::Deathtouch)
                    || has(g, id, Key::Trample))
            {
                propose(4 + power(g, blocker), blocker, b, "combat_removal");
            }
            if let Some(t) = pump {
                let incoming = power(g, enemy);
                let saves = incoming >= hp(g, unit)
                    && incoming < hp(g, unit) + 3
                    && !has(g, enemy, Key::Deathtouch)
                    && !has(g, unit, Key::Indestructible);
                let kills = power(g, unit) < hp(g, enemy)
                    && power(g, unit) + 3 >= hp(g, enemy)
                    && !has(g, enemy, Key::Indestructible);
                if saves || kills {
                    propose(
                        5 + 3 * i32::from(saves) + 2 * i32::from(kills),
                        unit,
                        t,
                        "combat_trick",
                    );
                }
            }
        }
    }
    let life = g.players[me.index() ^ 1].life;
    if let Some((hits, t, id)) = finisher
        && damage < life
        && damage + hits * 3 >= life
    {
        return choose(t, id, "pump_lethal_attempt");
    }
    best.and_then(|(a, id, event)| choose(a, id, event))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_unordered_lists_follow_the_dealt_seats() {
        let decks = [deck(true), deck(false)];
        for seed in 0..4 {
            let (g, lists) = crate::deal(seed, &decks);
            for seat in 0..2 {
                let d = &lists.starting()[seat];
                assert_eq!(d.values().sum::<usize>(), 40);
                assert_eq!(d[PUMP], if seat == seed as usize % 2 { 4 } else { 2 });
                assert_eq!(d[BURN] + d[PUMP], 6);
                assert_eq!(&lists.unseen(&g, seat), d);
                assert_eq!(g.players[seat].hand.len(), 7);
            }
        }
        let mut reversed = decks.clone();
        reversed[0].reverse();
        reversed[1].reverse();
        assert_eq!(crate::deal(0, &decks).1, crate::deal(0, &reversed).1);
    }

    #[test]
    fn hand_odds_condition_on_public_cards_and_mana() {
        let cards = deck(true);
        let mut g = GameState::new(vec!["a".into(), "b".into()], 20);
        let [a, b] = [0, 1].map(PlayerId::from_index);
        // Two lands, two pumps, a burn and two ordinary creatures.
        let sample = [0, 0, 22, 22, 39, 23, 25].map(|i| cards[i].clone());
        let lists = Lists::new([&cards, &sample]);
        for i in [23, 25] {
            g.create_object_from_definition(&cards[i], b, Zone::Hand);
        }
        for i in [22, 22, 39] {
            g.create_object_from_definition(&cards[i], b, Zone::Graveyard);
        }
        // The immutable list still includes every spent copy.
        assert_eq!(lists.unseen(&g, 1)[PUMP], 0);
        assert_eq!(lists.unseen(&g, 1)[BURN], 0);
        assert_eq!(lists.starting()[1][PUMP], 2);
        let mut g = GameState::new(vec!["a".into(), "b".into()], 20);
        for i in [23, 25] {
            g.create_object_from_definition(&cards[i], b, Zone::Hand);
        }
        g.create_object_from_definition(&cards[22], b, Zone::Graveyard);
        for i in [22, 39] {
            g.create_object_from_definition(&cards[i], b, Zone::Library);
        }
        let belief = |g: &GameState| Belief::new(g, &lists, a).probabilities;
        assert_eq!(belief(&g), [1., 0., 0., 0.]);
        g.create_object_from_definition(&cards[0], b, Zone::Battlefield);
        assert_eq!(belief(&g)[2], 0.);
        g.create_object_from_definition(&cards[0], b, Zone::Battlefield);
        // Six equally likely two-card hands from P,B,X,Y.
        for (p, k) in belief(&g).iter().zip([1., 2., 2., 1.]) {
            assert!((p - k / 6_f32).abs() < 1e-6);
        }
        assert_eq!(lists.starting()[1][PUMP], 2);
    }
}
