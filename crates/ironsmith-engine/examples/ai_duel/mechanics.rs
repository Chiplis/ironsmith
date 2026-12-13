//! Adapter between legal duel decisions and the specialist trained on small
//! tactical menus. Never compare logits across the two different networks.
use crate::{
    Agent, CardDefinition, CardDefinitionBuilder, CardId, CardType, ChooseSpec, Effect, GameState,
    PlayerId, Seat, Zone,
    curriculum::{self, Body, Play, Spell, block_row, cast_row, creature, mana},
    policy::Dense,
};
use ironsmith::{
    AlternativeCastingMethod as Method, CastingMethod, ObjectId,
    costs::Cost,
    decision::{BlockerDeclaration as Block, LegalAction},
    decisions::context::{BlockersContext, SelectObjectsContext},
};
use ironsmith_core::StaticAbilityId as Key;
use std::collections::BTreeMap;

pub type Counts = BTreeMap<&'static str, u64>;
fn count(stats: &mut Counts, key: &'static str) {
    *stats.entry(key).or_default() += 1;
}
const LIFE_PRICE: u32 = 2;
const BURN: i32 = 3;

// Preserve the 40-card shell and mana base. All burn still deals MV + 1.
// The list deliberately has no responses during combat or continuous buffs.
pub fn deck(fast: bool) -> Vec<CardDefinition> {
    let mut cards = crate::spell_deck(fast);
    for i in [21, 22, 29, 30] {
        let (name, method) = if i < 29 {
            (
                "Blood spark",
                Method::alternative_cost("Pay life", Some(mana(1)), vec![Cost::life(LIFE_PRICE)]),
            )
        } else {
            ("Beam spark", curriculum::beam_method())
        };
        cards[i] = CardDefinitionBuilder::new(CardId::new(), name)
            .card_types(vec![CardType::Sorcery])
            .mana_cost(mana(2))
            .alternative_cast(method)
            .with_spell_effect(vec![Effect::deal_damage(BURN, ChooseSpec::AnyTarget)])
            .build();
    }
    let traveler = creature("Traveler", (4, 2))
        .mana_cost(mana(4))
        .haste()
        .warp(mana(2))
        .build();
    cards[35..38].fill(traveler);
    for (i, unit, cost) in [
        (17, creature("Viper", (1, 1)).deathtouch(), 1),
        (19, creature("Scout", (1, 2)).reach(), 1),
        (23, creature("Glider", (2, 1)).flying(), 2),
        (25, creature("Guard", (2, 2)).vigilance(), 2),
        (27, creature("Healer", (2, 2)).lifelink(), 3),
        (31, creature("Charger", (4, 3)).trample(), 3),
        (33, creature("Basilisk", (3, 3)).deathtouch().trample(), 4),
    ] {
        cards[i..i + 2].fill(unit.mana_cost(mana(cost)).build());
    }
    cards
}

pub fn has(g: &GameState, id: ObjectId, key: Key) -> bool {
    g.object(id).is_some_and(|o| o.has_static_ability_id(key))
}

fn stats(g: &GameState, id: ObjectId) -> Body {
    let o = g.object(id).unwrap();
    (
        o.power().unwrap_or_default(),
        o.toughness().unwrap_or_default() - g.damage_on(id) as i32,
    )
}

pub fn net(seat: Seat<'_>) -> Option<&Dense> {
    if let Seat::Network(m) = seat {
        m.mechanics.as_ref()
    } else {
        None
    }
}

fn life(g: &GameState, p: PlayerId) -> (i32, i32) {
    // The tactical head was trained on life totals 1..12.
    (
        g.players[p.index()].life.min(12),
        g.players[p.index() ^ 1].life.min(12),
    )
}

fn beam_score(net: &Dense, g: &GameState, p: PlayerId, id: Option<ObjectId>) -> f32 {
    let (mine, theirs) = life(g, p);
    let body = id.map(|v| stats(g, v)).unwrap_or_default();
    // Only the proposed return is encoded. The second slot in the original
    // two-creature fixture does not constrain live menu size.
    net.score(&cast_row(
        Spell::Beam([body; 2]),
        2,
        mine,
        theirs,
        BURN,
        if id.is_some() {
            Play::Return(0)
        } else {
            Play::Wait
        },
    ))
}

pub fn beam_payment(
    agent: &mut Agent<'_>,
    g: &GameState,
    c: &SelectObjectsContext,
) -> Option<ObjectId> {
    if c.min != 1
        || c.max == Some(0)
        || c.aggregate_constraint.is_some()
        || c.relation_filter.is_some()
        || !c.alternatives.is_empty()
        || !c.source.and_then(|id| g.object(id)).is_some_and(|o| {
            o.alternative_casts
                .iter()
                .any(|a| matches!(a, Method::BeamMeUp { .. }))
        })
    {
        return None;
    }
    let legal = || c.candidates.iter().filter(|v| v.legal).map(|v| v.id);
    if !legal()
        .all(|id| g.battlefield.contains(&id) && g.object(id).is_some_and(|o| o.is_creature()))
    {
        return None;
    }
    let first = legal().next()?;
    let i = c.player.index();
    count(&mut agent.events[i], "beam_payments");
    let Some(n) = net(agent.seats[i]) else {
        return Some(first);
    };
    if legal().count() > 1 {
        count(&mut agent.events[i], "ranked_returns");
    }
    legal().max_by(|&a, &b| {
        beam_score(n, g, c.player, Some(a)).total_cmp(&beam_score(n, g, c.player, Some(b)))
    })
}

// Gate the routes offered for one card, then let the ordinary duel network
// rank the remaining cards, pass and land plays. Never synthesize a cast.
pub fn allow(
    agent: &mut Agent<'_>,
    g: &GameState,
    p: PlayerId,
    actions: &[LegalAction],
    action: &LegalAction,
) -> bool {
    let LegalAction::CastSpell {
        spell_id,
        from_zone,
        casting_method,
    } = action
    else {
        return true;
    };
    let Some(method) = g
        .object(*spell_id)
        .and_then(|o| o.alternative_casts.first())
    else {
        return true;
    };
    let alt = matches!(casting_method, CastingMethod::Alternative(0));
    if !alt && *from_zone != Zone::Exile {
        return true;
    }
    // Both policies use the normal price when available. There is no
    // benefit to paying the last point of life before the spell resolves.
    let full_price = |a: &LegalAction| {
        matches!(a,LegalAction::CastSpell {
        spell_id:id,casting_method:CastingMethod::Normal,..
    } if id==spell_id)
    };
    if alt && actions.iter().any(full_price) {
        return false;
    }
    let i = p.index();
    let (mine, theirs) = life(g, p);
    if matches!(method, Method::Composed { .. }) && mine <= LIFE_PRICE as i32 {
        return false;
    }
    let Some(n) = net(agent.seats[i]) else {
        return true;
    };
    count(&mut agent.events[i], "ranked_casts");
    let lands = g
        .battlefield
        .iter()
        .filter(|&&id| {
            let o = g.object(id).unwrap();
            o.is_land() && g.controller_of(o) == p && !g.is_tapped(id)
        })
        .count()
        .min(4) as u32;
    let (spell, act) = match method {
        Method::BeamMeUp { .. } => {
            let wait = beam_score(n, g, p, None);
            return g.battlefield.iter().any(|&id| {
                let o = g.object(id).unwrap();
                o.is_creature() && g.controller_of(o) == p && beam_score(n, g, p, Some(id)) >= wait
            });
        }
        Method::Composed { .. } => (Spell::Life(LIFE_PRICE), Play::Alternative),
        Method::Warp { .. } if *from_zone == Zone::Exile => {
            (Spell::Recast(stats(g, *spell_id)), Play::Normal)
        }
        Method::Warp { .. } => (Spell::Warp(stats(g, *spell_id)), Play::Alternative),
        _ => return true,
    };
    // The Warp lessons compared with a two-mana creature. If there is
    // no such play here, omit that alternative from the comparison.
    let rival = if matches!(spell, Spell::Life(_)) {
        None
    } else {
        actions
            .iter()
            .filter_map(|a| {
                let LegalAction::CastSpell {
                    spell_id: other,
                    casting_method: CastingMethod::Normal,
                    ..
                } = a
                else {
                    return None;
                };
                let o = g.object(*other)?;
                (other != spell_id && o.is_creature() && o.mana_cost.as_ref()?.mana_value() == 2)
                    .then(|| o.power().unwrap_or_default())
            })
            .max()
    };
    let amount = match spell {
        Spell::Life(_) => BURN,
        _ => rival.unwrap_or(1),
    };
    let score = |play| n.score(&cast_row(spell, lands, mine, theirs, amount, play));
    score(act) >= score(Play::Wait) && (rival.is_none() || score(act) >= score(Play::Other))
}

pub fn record_cast(events: &mut Counts, g: &GameState, action: &LegalAction) {
    if let LegalAction::CastSpell {
        spell_id,
        from_zone,
        casting_method,
        ..
    } = action
    {
        let key = match (
            g.object(*spell_id)
                .and_then(|o| o.alternative_casts.first()),
            from_zone,
            casting_method,
        ) {
            (Some(Method::BeamMeUp { .. }), Zone::Graveyard, _) => "beam",
            (Some(Method::Warp { .. }), Zone::Exile, _) => "recast",
            (Some(Method::Warp { .. }), _, CastingMethod::Alternative(_)) => "warp",
            (Some(Method::Composed { .. }), _, CastingMethod::Alternative(_)) => "life",
            _ => return,
        };
        count(events, key)
    }
}

pub fn attacks(
    events: &mut Counts,
    g: &GameState,
    plan: &[ironsmith::decision::AttackerDeclaration],
) {
    for a in plan {
        for (key, name) in [
            (Key::Flying, "flying_attacks"),
            (Key::Shadow, "shadow_attacks"),
            (Key::Horsemanship, "horsemanship_attacks"),
            (Key::Menace, "menace_attacks"),
            (Key::Indestructible, "indestructible_attacks"),
            (Key::FirstStrike, "first_strike_attacks"),
            (Key::DoubleStrike, "double_strike_attacks"),
            (Key::Vigilance, "vigilance_attacks"),
            (Key::Lifelink, "lifelink_attacks"),
            (Key::Haste, "haste_attacks"),
            (Key::Trample, "trample_attacks"),
            (Key::Deathtouch, "deathtouch_attacks"),
        ] {
            if has(g, a.creature, key) {
                count(events, name)
            }
        }
    }
}

// Refine a joint plan one attack at a time. Reserve all other assignments
// and approximate remaining life by subtracting other unblocked threats.
pub fn refine(
    g: &GameState,
    c: &BlockersContext,
    mut plan: Vec<Block>,
    net: &Dense,
    events: &mut Counts,
) -> Vec<Block> {
    for opt in &c.blocker_options {
        let id = opt.attacker;
        let touch = has(g, id, Key::Deathtouch);
        let trample = has(g, id, Key::Trample);
        let unit = stats(g, id);
        let available: Vec<_> = opt
            .valid_blockers
            .iter()
            .map(|v| v.0)
            .filter(|&b| !plan.iter().any(|p| p.blocker == b && p.blocking != id))
            .collect();
        if available.is_empty()
            || opt.min_blockers > 2
            || (!touch && !trample && available.len() < 2)
        {
            continue;
        }
        let reserved: i32 = c
            .blocker_options
            .iter()
            .filter(|a| a.attacker != id && !plan.iter().any(|p| p.blocking == a.attacker))
            .map(|a| stats(g, a.attacker).0)
            .sum();
        let life = (g.players[c.player.index()].life - reserved).clamp(1, 12);
        // For these fixtures one damage from a deathtouch blocker
        // suffices. Encode the reduced lethal threshold for that subset.
        let score = |ids: &[ObjectId]| {
            let unit = if ids.iter().any(|&b| has(g, b, Key::Deathtouch)) {
                (unit.0, 1)
            } else {
                unit
            };
            let mut bodies = [(0, 0); 2];
            for (v, &b) in bodies.iter_mut().zip(ids) {
                *v = stats(g, b)
            }
            net.score(&block_row(
                unit,
                &bodies,
                life,
                touch,
                trample,
                (1 << ids.len()) - 1,
            ))
        };
        let mut best = vec![];
        let mut value = score(&[]);
        let mut consider = |ids: &[ObjectId]| {
            let s = score(ids);
            if s > value {
                value = s;
                best = ids.to_vec();
            }
        };
        for (j, &a) in available.iter().enumerate() {
            if opt.min_blockers <= 1 {
                consider(&[a]);
            }
            for &b in &available[j + 1..] {
                consider(&[a, b]);
            }
        }
        count(events, "ranked_blocks");
        // Preserve the coordinated ranker on ordinary single blocks.
        if !touch && !trample && best.len() < 2 {
            continue;
        }
        if best.len() == 2 && opt.min_blockers == 2 {
            count(events, "menace_pairs");
        }
        if best.len() == 2 {
            count(events, "double_blocks");
        }
        if plan
            .iter()
            .filter(|p| p.blocking == id)
            .map(|p| p.blocker)
            .ne(best.iter().copied())
        {
            count(events, "changed_blocks");
            plan.retain(|p| p.blocking != id);
            plan.extend(best.into_iter().map(|blocker| Block {
                blocker,
                blocking: id,
            }));
        }
    }
    plan
}

#[cfg(test)]
mod tests {
    use super::*;
    use ironsmith::decisions::context::BlockerOptionContext;
    use serde_json::json;

    // Score exactly the number of blockers. This makes the reservation
    // check independent of a checkpoint and of floating point tie-breaking.
    fn eager() -> Dense {
        let mut input = [[0.; curriculum::FEATURES]; 32];
        input[0][6] = 1.;
        let data = json!({"schema":curriculum::SCHEMA,"input":input,"bias":([0.;32]),
        "output":([1.;32]), "checks":[[([0.;curriculum::FEATURES]),0.]]});
        Dense::parse(&data, curriculum::SCHEMA).unwrap()
    }

    #[test]
    fn refinement_respects_eligibility_and_reserves_other_assignments() {
        let [a, b] = [0, 1].map(PlayerId::from_index);
        let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
        let cards = deck(true);
        let [first, second] =
            [31, 33].map(|i| g.create_object_from_definition(&cards[i], a, Zone::Battlefield));
        let [left, right, busy] =
            [23, 25, 27].map(|i| g.create_object_from_definition(&cards[i], b, Zone::Battlefield));
        let ctx = BlockersContext::new(
            b,
            [first, second]
                .map(|attacker| BlockerOptionContext {
                    attacker,
                    attacker_name: String::new(),
                    valid_blockers: vec![
                        (busy, String::new()),
                        (left, String::new()),
                        (right, String::new()),
                    ],
                    min_blockers: 1,
                })
                .to_vec(),
        );
        let base = vec![Block {
            blocker: busy,
            blocking: second,
        }];
        let result = refine(&g, &ctx, base, &eager(), &mut Counts::new());
        assert_eq!(result.len(), 3);
        for (blocker, blocking) in [(left, first), (right, first), (busy, second)] {
            assert!(result.contains(&Block { blocker, blocking }));
        }
    }

    #[test]
    fn no_single_block_against_menace() {
        let [a, b] = [0, 1].map(PlayerId::from_index);
        let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
        let cards = crate::advanced::deck(true);
        let attacker = g.create_object_from_definition(&cards[20], a, Zone::Battlefield);
        let ids =
            [23, 25].map(|i| g.create_object_from_definition(&cards[i], b, Zone::Battlefield));
        for n in 1..=2 {
            let ctx = BlockersContext::new(
                b,
                vec![BlockerOptionContext {
                    attacker,
                    attacker_name: String::new(),
                    valid_blockers: ids[..n].iter().map(|&id| (id, String::new())).collect(),
                    min_blockers: 2,
                }],
            );
            let selected = refine(&g, &ctx, vec![], &eager(), &mut Counts::new());
            assert_eq!(selected.len(), if n == 1 { 0 } else { 2 });
        }
    }

    #[test]
    fn shared_adapter_never_pays_lethal_life() {
        let a = PlayerId::from_index(0);
        let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
        let id = g.create_object_from_definition(&deck(true)[21], a, Zone::Hand);
        let alt = LegalAction::CastSpell {
            spell_id: id,
            from_zone: Zone::Hand,
            casting_method: CastingMethod::Alternative(0),
        };
        let normal = LegalAction::CastSpell {
            spell_id: id,
            from_zone: Zone::Hand,
            casting_method: CastingMethod::Normal,
        };
        let mut agent = Agent::new([Seat::Teacher; 2], 0, false);
        let only = std::slice::from_ref(&alt);
        assert!(allow(&mut agent, &g, a, only, &alt));
        assert!(!allow(&mut agent, &g, a, &[normal, alt.clone()], &alt));
        g.players[0].life = LIFE_PRICE as i32;
        assert!(!allow(&mut agent, &g, a, only, &alt));
    }
}
