//! Execute a repeatable venture line only through legal casts and room prompts.
//! The actor's hand and public board are sufficient. No draw order is consulted.
use crate::{Agent, GameState, PlayerId, Seat};
use ironsmith::{
    CastingMethod, Zone, decision::LegalAction, decisions::context::SelectOptionsContext,
};

const LICH: &str = "Acererak the Archlich";
const MINE: &str = "Lost Mine of Phandelver";
const TOMB: &str = "Tomb of Annihilation";

pub fn enabled(agent: &Agent<'_>, p: PlayerId) -> bool {
    matches!(agent.seats[p.index()],Seat::Network(m) if m.venture)
        && agent.lists.starting()[p.index()].contains_key(LICH)
}

fn live(g: &GameState, p: PlayerId) -> bool {
    !g.completed_dungeons(p).iter().any(|name| name == TOMB)
}

pub fn room(g: &GameState, c: &SelectOptionsContext) -> Option<usize> {
    if c.min != 1 || c.max != 1 || !live(g, c.player) {
        return None;
    }
    let wanted = match (c.description.as_str(), g.active_dungeon(c.player)) {
        ("Choose a dungeon", None) => MINE,
        ("Choose the next dungeon room", Some(d)) if d.dungeon_name == MINE => {
            match d.room_name.as_str() {
                "Cave Entrance" => "Mine Tunnels",
                "Mine Tunnels" | "Goblin Lair" => "Dark Pool",
                _ => return None,
            }
        }
        _ => return None,
    };
    c.options
        .iter()
        .find(|o| o.legal && o.max_count != Some(0) && o.description == wanted)
        .map(|o| o.index)
}

pub fn free(g: &GameState, p: PlayerId, a: &LegalAction) -> bool {
    let LegalAction::CastSpell {
        spell_id,
        from_zone: Zone::Hand,
        casting_method: CastingMethod::AlternativePrice { price, .. },
    } = a
    else {
        return false;
    };
    g.players[p.index()].hand.contains(spell_id)
        && g.object(*spell_id).is_some_and(|o| o.name == LICH)
        && g.battlefield.contains(&price.source)
        && !g.is_face_down(price.source)
        && g.object(price.source).is_some_and(|o| {
            o.name == "Aluren" || (o.name == "Omniscience" && g.controller_of(o) == p)
        })
}

use ironsmith::{ObjectId, decisions::context::SelectObjectsContext};
const SHOW: &str = "Show and Tell";
const OMNI: &str = "Omniscience";
const ALUREN: &str = "Aluren";
const ATRAXA: &str = "Atraxa, Grand Unifier";

fn own<'a>(g: &'a GameState, p: PlayerId, id: ObjectId) -> Option<&'a str> {
    if !g.players[p.index()].hand.contains(&id) {
        return None;
    }
    Some(g.object(id)?.name.as_str())
}
fn hand(g: &GameState, p: PlayerId, name: &str) -> bool {
    g.players[p.index()]
        .hand
        .iter()
        .any(|&id| own(g, p, id) == Some(name))
}

pub fn hold(g: &GameState, p: PlayerId, a: &LegalAction) -> bool {
    let LegalAction::CastSpell {
        spell_id,
        from_zone: Zone::Hand,
        ..
    } = a
    else {
        return false;
    };
    if !live(g, p) {
        return false;
    }
    match own(g, p, *spell_id) {
        Some(LICH) => {
            // Avoid spending mana on a creature that immediately bounces.
            // Stop before an unavoidable draw from an empty library.
            !free(g, p, a)
                || !g.can_venture_into_dungeon(p)
                || !g.stack.is_empty()
                || (g.players[p.index()].library.is_empty()
                    && g.active_dungeon(p)
                        .is_some_and(|d| d.dungeon_name == MINE && d.room_name == "Dark Pool"))
        }
        Some(SHOW) => ![ALUREN, OMNI, ATRAXA].iter().any(|name| hand(g, p, name)),
        _ => false,
    }
}

pub fn priority<'a>(
    g: &GameState,
    p: PlayerId,
    actions: impl Iterator<Item = &'a LegalAction> + Clone,
) -> Option<(&'a LegalAction, &'static str)> {
    if !g.stack.is_empty() || !live(g, p) || !hand(g, p, LICH) {
        return None;
    }
    if let Some(a) = actions.clone().find(|a| free(g, p, a)) {
        return Some((a, "venture_cast"));
    }
    let cast = |name| {
        actions.clone().find(
            |a| matches!(a,LegalAction::CastSpell{spell_id,..} if own(g,p,*spell_id)==Some(name)),
        )
    };
    if let Some(a) = cast(ALUREN) {
        return Some((a, "venture_install"));
    }
    if hand(g, p, ALUREN) || hand(g, p, OMNI) {
        return cast(SHOW).map(|a| (a, "venture_show"));
    }
    None
}

pub fn choose(g: &GameState, c: &SelectObjectsContext) -> Option<(Vec<ObjectId>, &'static str)> {
    let p = c.player;
    let src = c.source?;
    if !live(g, p)
        || g.is_face_down(src)
        || g.object(src)?.zone != Zone::Stack
        || c.cost_payment.is_some()
        || c.aggregate_constraint.is_some()
        || c.private_search
    {
        return None;
    }
    let source = g.object(src)?.name.as_str();
    let cards = || {
        c.candidates
            .iter()
            .filter(|o| o.legal)
            .filter_map(|o| Some((o.id, own(g, p, o.id)?)))
    };
    let (ids, tag) = match source {
        SHOW if c.max == Some(1) && c.min <= 1 && hand(g, p, LICH) => {
            let id = [OMNI, ALUREN]
                .iter()
                .find_map(|n| cards().find(|(_, name)| name == n).map(|v| v.0))?;
            (vec![id], "venture_put")
        }
        "Brainstorm"
            if c.min == 2
                && c.max == Some(2)
                && hand(g, p, LICH)
                && (hand(g, p, ALUREN) || hand(g, p, OMNI)) =>
        {
            let mut seen = std::collections::BTreeSet::new();
            let mut ranked: Vec<_> = cards()
                .map(|(id, name)| {
                    let priority = if !seen.insert(name) {
                        0
                    } else {
                        match name {
                            LICH | ALUREN => 5,
                            SHOW | OMNI => 4,
                            "Force of Will" | "Veil of Summer" => 3,
                            _ => 1,
                        }
                    };
                    (priority, id)
                })
                .collect();
            ranked.sort_by_key(|v| v.0);
            if ranked.len() < 2 || ranked[0].1 == ranked[1].1 {
                return None;
            }
            (vec![ranked[0].1, ranked[1].1], "venture_keep")
        }
        _ => return None,
    };
    (c.selection_satisfies_alternatives(&ids) && c.selection_satisfies_relation_filter(g, &ids))
        .then_some((ids, tag))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CardDefinitionBuilder, CardId, CardType, payment::Payments};
    use ironsmith::{
        alternative_cast::GrantSelection,
        decisions::context::{SelectableObject, SelectableOption},
        dungeon::ActiveDungeonProgress,
        grant_registry::GrantPermissionIdentity,
    };

    fn add(g: &mut GameState, p: PlayerId, name: &str, zone: Zone) -> ObjectId {
        let card = CardDefinitionBuilder::new(CardId::new(), name)
            .card_types(vec![CardType::Enchantment])
            .build();
        g.create_object_from_definition(&card, p, zone)
    }
    fn fixture() -> (GameState, PlayerId, LegalAction) {
        let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
        let p = PlayerId::from_index(0);
        let source = add(&mut g, p, ALUREN, Zone::Battlefield);
        let spell_id = add(&mut g, p, LICH, Zone::Hand);
        let action = LegalAction::CastSpell {
            spell_id,
            from_zone: Zone::Hand,
            casting_method: CastingMethod::AlternativePrice {
                origin: Box::new(CastingMethod::Normal),
                origin_permission: None,
                price: GrantSelection {
                    source,
                    index: 0,
                    identity: GrantPermissionIdentity::Stored(9),
                },
                prototype: None,
            },
        };
        (g, p, action)
    }

    #[test]
    fn stalls_and_unproductive_sequences_keep_their_limits() {
        for (damage, completed, enabled, limit) in [
            (false, false, true, 4),
            (false, true, true, 16),
            (true, false, true, 16),
            (true, true, false, 16),
            (true, true, true, 128),
        ] {
            let (mut g, p, action) = fixture();
            let mut payments = Payments::default();
            g.players[1].life = 200;
            for n in 0..=limit {
                if damage {
                    g.players[1].life -= 1;
                }
                if completed {
                    g.record_completed_dungeon(p, MINE);
                }
                assert_eq!(
                    payments.repeated_with_progress(&g, p, &action, enabled),
                    n == limit,
                    "{damage}/{completed}/{enabled} attempt {n}"
                );
            }
            assert_eq!(payments.cycle_breaks, 1);
            payments.reset();
            assert!(!payments.repeated_with_progress(&g, p, &action, enabled));
        }
    }

    #[test]
    fn progress_must_be_recent_and_empty_library_draw_is_avoided() {
        let (mut g, p, action) = fixture();
        let mut payments = Payments::default();
        for _ in 0..16 {
            g.players[1].life -= 1;
            g.record_completed_dungeon(p, MINE);
            assert!(!payments.repeated_with_progress(&g, p, &action, true));
        }
        for n in 0..8 {
            g.record_completed_dungeon(p, MINE);
            assert_eq!(
                payments.repeated_with_progress(&g, p, &action, true),
                n == 7
            );
        }
        g.set_active_dungeon(p, ActiveDungeonProgress::new(MINE, "Dark Pool"));
        assert!(hold(&g, p, &action));
        add(&mut g, p, "Forest", Zone::Library);
        assert!(!hold(&g, p, &action));
    }

    #[test]
    fn route_selects_legal_ids_only_and_respects_tomb_completion() {
        let (mut g, p, _) = fixture();
        let mut c = SelectOptionsContext::new(
            p,
            None,
            "Choose a dungeon",
            vec![
                SelectableOption::new(8, TOMB),
                SelectableOption::new(11, MINE),
            ],
            1,
            1,
        );
        assert_eq!(room(&g, &c), Some(11));
        c.options[1].legal = false;
        assert_eq!(room(&g, &c), None);
        c.description = "Choose the next dungeon room".into();
        c.options = vec![
            SelectableOption::new(2, "Fungi Cavern"),
            SelectableOption::new(9, "Dark Pool"),
        ];
        g.set_active_dungeon(p, ActiveDungeonProgress::new(MINE, "Mine Tunnels"));
        assert_eq!(room(&g, &c), Some(9));
        c.options[1].max_count = Some(0);
        assert_eq!(room(&g, &c), None);
        c.options[1].max_count = Some(1);
        g.record_completed_dungeon(p, TOMB);
        assert_eq!(room(&g, &c), None);
    }

    #[test]
    fn keep_pair_ignores_hidden_cards_and_intersection_with_other_players() {
        let (mut g, p, _) = fixture();
        let other = PlayerId::from_index(1);
        let source = add(&mut g, p, "Brainstorm", Zone::Stack);
        let aluren = add(&mut g, p, ALUREN, Zone::Hand);
        let a = add(&mut g, p, "Forest", Zone::Hand);
        let b = add(&mut g, p, "Island", Zone::Hand);
        let hidden = add(&mut g, other, OMNI, Zone::Hand);
        let mut options: Vec<_> = g.players[0]
            .hand
            .iter()
            .map(|&id| SelectableObject::new(id, "card"))
            .collect();
        options.insert(0, SelectableObject::new(hidden, "unknown"));
        let mut c = SelectObjectsContext::new(
            p,
            Some(source),
            "Choose card in your hand",
            options,
            2,
            Some(2),
        );
        assert_eq!(choose(&g, &c), Some((vec![a, b], "venture_keep")));
        let mut changed = g.clone();
        changed
            .move_object_by_game_rule(hidden, Zone::Library)
            .unwrap();
        add(&mut changed, other, "Forest", Zone::Hand);
        add(&mut changed, p, "Plains", Zone::Library);
        assert_eq!(choose(&g, &c), choose(&changed, &c));
        c.source = Some(add(&mut g, p, SHOW, Zone::Stack));
        c.min = 0;
        c.max = Some(1);
        assert_eq!(choose(&g, &c), Some((vec![aluren], "venture_put")));
        c.candidates
            .iter_mut()
            .find(|o| o.id == aluren)
            .unwrap()
            .legal = false;
        assert_eq!(choose(&g, &c), None);
    }
}
