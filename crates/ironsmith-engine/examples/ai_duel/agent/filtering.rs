//! Score only options shown to the chooser. A prospective spell uses
//! the same encoder and heads as an ordinary spell in the priority menu.
use super::{Action, Agent, Board, Seat, body};
use crate::position::{self, Allocation, Network, Position};
use ironsmith::{
    GameState, ObjectId, PlayerId, Zone,
    decisions::context::{OrderContext, PartitionContext, SelectObjectsContext},
};
pub(super) fn net<'a>(a: &Agent<'a>, p: PlayerId) -> Option<&'a Network> {
    let Seat::Network(m) = a.seats[p.index()] else {
        return None;
    };
    m.planner.as_ref().filter(|n| {
        matches!(
            n.allocation(),
            Allocation::Filter | Allocation::Aim | Allocation::Variable
        )
    })
}
fn rank(
    a: &Agent<'_>,
    g: &GameState,
    p: PlayerId,
    ids: &[ObjectId],
    hand: bool,
) -> Option<Vec<(ObjectId, f32)>> {
    let model = net(a, p)?;
    if ids.is_empty() || ids.len() > 24 {
        return None;
    }
    let board = Board::observe(g, p);
    let mut supply = g
        .battlefield
        .iter()
        .filter(|&&id| {
            !g.is_face_down(id)
                && g.object(id)
                    .is_some_and(|o| o.is_land() && g.controller_of(o) == p)
        })
        .count();
    let mut need = 3;
    for &id in &g.players[p.index()].hand {
        let o = g.object(id)?;
        if o.is_land() {
            supply += 1;
        } else {
            need = need.max(body(g, id).cost.min(5) as usize);
        }
    }
    let mut rows = vec![];
    let mut scored = vec![];
    for &id in ids {
        let o = g.object(id)?;
        let b = body(g, id);
        let mut row = board
            .candidate(
                if o.is_land() {
                    Action::Land
                } else {
                    Action::Cast
                },
                b,
                None,
            )
            .to_vec();
        row.extend(position::encode(&crate::cards::features(o)));
        rows.push(row);
        let score = if o.is_land() {
            0.
        } else if b.cost as usize > supply + 2 {
            -1.
        } else {
            1.
        };
        scored.push((id, score));
    }
    // Position::read always uses the active seat's hand. Stay with
    // public mana and own cards when choosing on someone else's turn.
    if g.turn.active_player == p
        && let Some(view) = Position::read(g, &a.lists)
    {
        for row in &mut rows {
            row.extend_from_slice(&view.global);
            for list in view.tokens.iter().rev().take(2) {
                row.extend_from_slice(&list[16..26]);
            }
        }
        // A hypothetical cast here is a proxy for utility. These are not
        // action values supervised on discard, scry or surveil outcomes.
        let (heads, q) = model.guidance_with_value(&view, &rows)?;
        for (i, (_, score)) in scored.iter_mut().enumerate() {
            if rows[i][10] > 0. {
                *score += (heads.policy[i] + (heads.q[i] - q) / 0.08).clamp(-2., 2.) * 0.45;
            }
        }
    }
    // Value the second land most, then land drops toward spells in hand.
    // Count every additional copy at its marginal value so a multi-card
    // discard does not accidentally throw away both required land drops.
    let mut lands = 0;
    for (id, score) in &mut scored {
        if g.object(*id)?.is_land() {
            let count = if hand {
                supply.saturating_sub(lands + 1)
            } else {
                supply + lands
            };
            *score = if count < 2 {
                5.
            } else if count < need {
                1.25
            } else {
                -3.
            };
            lands += 1;
        }
    }
    scored.sort_by(|a, b| b.1.total_cmp(&a.1));
    Some(scored)
}
fn library(g: &GameState, p: PlayerId, items: &[(ObjectId, String)]) -> Option<Vec<ObjectId>> {
    items
        .iter()
        .map(|(id, name)| {
            let o = g.object(*id)?;
            (o.owner == p && o.zone == Zone::Library && o.name.as_str() == name).then_some(*id)
        })
        .collect()
}
pub(super) fn partition(
    a: &Agent<'_>,
    g: &GameState,
    c: &PartitionContext,
) -> Option<Vec<ObjectId>> {
    net(a, c.player)?;
    if c.primary_label != "top of library"
        || !matches!(
            c.secondary_label.as_str(),
            "bottom of library" | "graveyard"
        )
    {
        return None;
    }
    let ids = library(g, c.player, &c.cards)?;
    let ranked = rank(a, g, c.player, &ids, false)?;
    Some(
        ranked
            .into_iter()
            .filter(|v| v.1 < 0.)
            .map(|v| v.0)
            .collect(),
    )
}
pub(super) fn order(
    a: &Agent<'_>,
    g: &GameState,
    c: &OrderContext,
) -> Option<(Vec<ObjectId>, bool)> {
    net(a, c.player)?;
    let id = c.source?;
    if !c.private
        || c.description != "Reorder top of library"
        || g.is_face_down(id)
        || g.object(id)?.name != "Ponder"
    {
        return None;
    }
    let ids = library(g, c.player, &c.items)?;
    let ranked = rank(a, g, c.player, &ids, false)?;
    Some((ranked.iter().map(|v| v.0).collect(), ranked[0].1 < 0.))
}
pub(super) fn select(
    a: &Agent<'_>,
    g: &GameState,
    c: &SelectObjectsContext,
) -> Option<Vec<ObjectId>> {
    net(a, c.player)?;
    if c.aggregate_constraint.is_some()
        || c.private_search
        || c.cost_payment.is_some()
        || c.min == 0
        || c.max != Some(c.min)
    {
        return None;
    }
    let hand = if c.description.to_ascii_lowercase().contains("discard") {
        true
    } else {
        let src = c.source?;
        if g.is_face_down(src) {
            return None;
        }
        let o = g.object(src)?;
        if g.controller_of(o) != c.player || o.zone != Zone::Stack {
            return None;
        }
        match o.name.as_str() {
            "Brainstorm" => true,
            "Stock Up" | "Impulse" | "Consult the Star Charts" | "Memory Deluge" => false,
            _ => return None,
        }
    };
    let mut ids = vec![];
    for v in c.candidates.iter().filter(|v| v.legal) {
        let o = g.object(v.id)?;
        if o.owner != c.player
            || o.zone != if hand { Zone::Hand } else { Zone::Library }
            || o.name.as_str() != v.name
        {
            return None;
        }
        ids.push(v.id);
    }
    if ids.len() <= c.min {
        return None;
    }
    let mut rank = rank(a, g, c.player, &ids, hand)?;
    if hand {
        rank.reverse();
    }
    let choice: Vec<_> = rank.iter().take(c.min).map(|v| v.0).collect();
    (c.selection_satisfies_alternatives(&choice)
        && c.selection_satisfies_relation_filter(g, &choice))
    .then_some(choice)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        CardDefinitionBuilder, CardId, CardType, finishers::tests::test_model, policy::Model,
    };
    use ironsmith::{
        decision::DecisionMaker,
        decisions::context::{BooleanContext, SelectableObject},
    };
    fn model() -> Model {
        let mut model = test_model("combo", "line-v1");
        let mut data = position::tests::joint_fixture();
        data["allocation"] = "filter-v1".into();
        model.planner = Some(Network::parse(&data).unwrap());
        model
    }
    fn add(g: &mut GameState, p: PlayerId, name: &str, zone: Zone) -> ObjectId {
        let d = if name == "Island" {
            CardDefinitionBuilder::new(CardId::new(), name)
                .card_types(vec![CardType::Land])
                .build()
        } else {
            crate::curriculum::creature(name, (2, 2))
                .mana_cost(crate::curriculum::mana(if name == "Giant" { 8 } else { 2 }))
                .build()
        };
        g.create_object_from_definition(&d, p, zone)
    }
    #[test]
    fn filter_uses_only_the_offered_cards_and_the_choosers_hand() {
        let mut g = GameState::new(vec!["a".into(), "b".into()], 20);
        let p = g.turn.active_player;
        let foe = PlayerId::from_index((1 - p.index()) as u8);
        let m = model();
        let mut a = Agent::new([Seat::Network(&m); 2], 77, false);
        let cards =
            ["Giant", "Island", "Bear"].map(|n| (add(&mut g, p, n, Zone::Library), n.to_string()));
        let mut c = PartitionContext::scry(p, None, cards.to_vec());
        let want = vec![cards[0].0];
        assert_eq!(a.decide_partition(&g, &c), want);
        add(&mut g, foe, "Island", Zone::Hand);
        add(&mut g, p, "Giant", Zone::Library);
        assert_eq!(a.decide_partition(&g, &c), want);
        g.turn.active_player = foe;
        assert_eq!(a.decide_partition(&g, &c), want);
        c.cards[0].1 = "Hidden".into();
        assert!(partition(&a, &g, &c).is_none());
        c.cards[0] = (add(&mut g, foe, "Island", Zone::Library), "Island".into());
        assert!(partition(&a, &g, &c).is_none());
    }
    #[test]
    fn ponder_finds_middle_land_and_attaches_shuffle_to_its_own_source() {
        let mut g = GameState::new(vec!["a".into(), "b".into()], 20);
        let p = g.turn.active_player;
        let m = model();
        let mut a = Agent::new([Seat::Network(&m); 2], 77, false);
        let src = add(&mut g, p, "Ponder", Zone::Stack);
        let cards =
            ["Giant", "Island", "Bear"].map(|n| (add(&mut g, p, n, Zone::Library), n.to_string()));
        let c = OrderContext::new(p, Some(src), "Reorder top of library", cards.to_vec())
            .with_private_options(true);
        assert_eq!(a.decide_order(&g, &c)[0], cards[1].0);
        assert!(!a.decide_boolean(
            &g,
            &BooleanContext::new(p, Some(src), "Shuffle your library")
        ));
        assert!(a.ponder[p.index()].is_none());
        let mut hidden = c;
        hidden.private = false;
        assert!(order(&a, &g, &hidden).is_none());
    }
    #[test]
    fn discard_preserves_two_lands_and_checks_the_complete_menu() {
        let mut g = GameState::new(vec!["a".into(), "b".into()], 20);
        let p = g.turn.active_player;
        let m = model();
        let a = Agent::new([Seat::Network(&m); 2], 77, false);
        let cards = ["Island", "Giant", "Bear", "Island"]
            .map(|n| SelectableObject::new(add(&mut g, p, n, Zone::Hand), n.to_string()));
        let mut c = SelectObjectsContext::new(
            p,
            None,
            "Choose 2 cards to discard",
            cards.to_vec(),
            2,
            Some(2),
        );
        let ids = select(&a, &g, &c).unwrap();
        assert_eq!(ids, vec![cards[1].id, cards[2].id]);
        c.candidates[1].legal = false;
        assert!(!select(&a, &g, &c).unwrap().contains(&cards[1].id));
        c.private_search = true;
        assert!(select(&a, &g, &c).is_none());
        let old = test_model("combo", "line-v1");
        assert!(net(&Agent::new([Seat::Network(&old); 2], 77, false), p).is_none());
    }
}
