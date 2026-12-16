//! Use only our own hand, visible permanents, open lists and explicitly offered searches.
use crate::{Agent, GameState, PlayerId, Seat, Zone};
use ironsmith::{
    ObjectId, decision::LegalAction, decisions::context::SelectObjectsContext, game_state::Phase,
};

const PIECES: [&str; 3] = ["Urza's Mine", "Urza's Power Plant", "Urza's Tower"];
const MAP: &str = "Expedition Map";
fn bit(name: &str) -> u8 {
    PIECES.iter().position(|&k| k == name).map_or(0, |i| 1 << i)
}
fn piece(g: &GameState, id: ObjectId) -> u8 {
    if g.is_face_down(id) {
        return 0;
    }
    g.object(id).map_or(0, |o| bit(o.name.as_str()))
}
fn field(g: &GameState, p: PlayerId) -> u8 {
    g.battlefield
        .iter()
        .filter(|&&id| !g.is_face_down(id) && g.object(id).is_some_and(|o| g.controller_of(o) == p))
        .fold(0, |m, &id| m | piece(g, id))
}
fn held(g: &GameState, p: PlayerId) -> u8 {
    g.players[p.index()]
        .hand
        .iter()
        .fold(0, |m, &id| m | piece(g, id))
}
fn supported(a: &Agent<'_>, p: PlayerId) -> bool {
    let deck = &a.lists.starting()[p.index()];
    PIECES.iter().all(|&k| deck.contains_key(k))
}
pub fn enabled(a: &Agent<'_>, p: PlayerId) -> bool {
    matches!(a.seats[p.index()],Seat::Network(m) if m.ramp) && supported(a, p)
}

// Planar Nexus has every nonbasic land type. A single Nexus can supply
// both conditions of Urza's Tower, but a second Nexus is not a second Tower.
const NEXUS: &str = "Planar Nexus";
const TOWER: &str = "Urza's Tower";
fn nexus_list(a: &Agent<'_>, p: PlayerId) -> bool {
    let deck = &a.lists.starting()[p.index()];
    deck.contains_key(NEXUS) && deck.contains_key(TOWER)
}
pub fn nexus_enabled(a: &Agent<'_>, p: PlayerId) -> bool {
    matches!(a.seats[p.index()],Seat::Network(m)if m.nexus) && nexus_list(a, p)
}
fn nexus_bit(g: &GameState, id: ObjectId) -> u8 {
    if g.is_face_down(id) {
        return 0;
    }
    match g.object(id).map(|o| o.name.as_str()) {
        Some(NEXUS) => 1,
        Some(TOWER) => 2,
        _ => 0,
    }
}
fn nexus_field(g: &GameState, p: PlayerId) -> u8 {
    g.battlefield
        .iter()
        .filter(|&&id| !g.is_face_down(id) && g.object(id).is_some_and(|o| g.controller_of(o) == p))
        .fold(0, |m, &id| m | nexus_bit(g, id))
}
fn nexus_known(g: &GameState, p: PlayerId, board: u8) -> u8 {
    g.players[p.index()]
        .hand
        .iter()
        .fold(board, |m, &id| m | nexus_bit(g, id))
}
pub fn nexus_land<'a>(
    g: &GameState,
    p: PlayerId,
    actions: impl Iterator<Item = &'a LegalAction>,
) -> Option<&'a LegalAction> {
    if p != g.turn.active_player
        || !g.stack.is_empty()
        || !matches!(g.turn.phase, Phase::FirstMain | Phase::NextMain)
    {
        return None;
    }
    let board = nexus_field(g, p);
    if nexus_known(g, p, board) != 3 {
        return None;
    }
    // Lead on Tower. Once online, additional Towers each make three.
    let target = if board == 2 { 1 } else { 2 };
    actions
        .into_iter()
        .find(|act| matches!(act,LegalAction::PlayLand{land_id}if nexus_bit(g,*land_id)==target))
}
pub fn nexus_search(g: &GameState, c: &SelectObjectsContext) -> Option<ObjectId> {
    if c.min > 1
        || c.max != Some(1)
        || c.aggregate_constraint.is_some()
        || c.cost_payment.is_some()
        || !(c.private_search || c.allow_partial_completion)
    {
        return None;
    }
    let needed = match nexus_known(g, c.player, nexus_field(g, c.player)) {
        1 => 2,
        2 => 1,
        _ => return None,
    };
    let mut answer = None;
    // Only consider identities offered in an explicit land search prompt.
    for item in c.candidates.iter().filter(|v| v.legal) {
        let id = item.id;
        let o = g.object(id)?;
        if o.owner != c.player || o.zone != Zone::Library || !o.is_land() {
            return None;
        }
        if nexus_bit(g, id) == needed
            && c.selection_satisfies_alternatives(&[id])
            && c.selection_satisfies_relation_filter(g, &[id])
        {
            answer = Some(id);
        }
    }
    answer
}

// Record the first observed public milestone for either policy. Turn numbers
// here count the pilot's own turns in normal alternating two-player games.
pub fn observe(a: &mut Agent<'_>, g: &GameState, p: PlayerId) {
    if !a.prompts.trace || g.turn.active_player != p {
        return;
    }
    if nexus_list(a, p) {
        let turn = (g.turn.turn_number as u64).div_ceil(2);
        let ev = &mut a.events[p.index()];
        if !ev.contains_key("nexus_pair_turn") && nexus_field(g, p) == 3 {
            ev.insert("nexus_pair_turn", turn);
        }
        if !ev.contains_key("nexus_payoff_turn")
            && g.battlefield.iter().any(|&id| {
                !g.is_face_down(id)
                    && g.object(id).is_some_and(|o| {
                        g.controller_of(o) == p
                            && matches!(
                                o.name.as_str(),
                                "Karn, the Great Creator"
                                    | "The One Ring"
                                    | "Mystic Forge"
                                    | "Ugin, Eye of the Storms"
                                    | "Trinisphere"
                            )
                    })
            })
        {
            ev.insert("nexus_payoff_turn", turn);
        }
    }
    if !supported(a, p) {
        return;
    }
    let ev = &mut a.events[p.index()];
    let turn = (g.turn.turn_number as u64).div_ceil(2);
    if !ev.contains_key("trio_turn") && field(g, p) == 7 {
        ev.insert("trio_turn", turn);
    }
    // A spell can resolve without another priority prompt. Track visible
    // payoffs instead of assuming the bot must have seen the stack.
    if !ev.contains_key("large_permanent_turn")
        && g.battlefield.iter().any(|&id| {
            !g.is_face_down(id)
                && g.object(id).is_some_and(|o| {
                    g.controller_of(o) == p
                        && o.mana_cost.as_ref().is_some_and(|m| m.mana_value() >= 6)
                })
        })
    {
        ev.insert("large_permanent_turn", turn);
    }
}

pub fn search(g: &GameState, c: &SelectObjectsContext) -> Option<ObjectId> {
    if c.min > 1
        || c.max != Some(1)
        || c.aggregate_constraint.is_some()
        || c.cost_payment.is_some()
        || !(c.private_search || c.allow_partial_completion)
    {
        return None;
    }
    let known = field(g, c.player) | held(g, c.player);
    if known == 7 {
        return None;
    }
    let mut best = None;
    for item in c.candidates.iter().filter(|v| v.legal) {
        let id = item.id;
        let o = g.object(id)?;
        if o.owner != c.player || o.zone != Zone::Library || !o.is_land() {
            return None;
        }
        let b = piece(g, id);
        if b != 0
            && b & known == 0
            && c.selection_satisfies_alternatives(&[id])
            && c.selection_satisfies_relation_filter(g, &[id])
            && best.is_none_or(|(k, _)| b > k)
        {
            best = Some((b, id));
        }
    }
    best.map(|(_, id)| id)
}

pub fn priority<'a>(
    a: &Agent<'_>,
    g: &GameState,
    p: PlayerId,
    actions: impl Iterator<Item = &'a LegalAction>,
) -> Option<(&'a LegalAction, &'static str)> {
    if p != g.turn.active_player
        || !g.stack.is_empty()
        || !matches!(g.turn.phase, Phase::FirstMain | Phase::NextMain)
    {
        return None;
    }
    let board = field(g, p);
    if board == 7 {
        return None;
    }
    let known = board | held(g, p);
    let mut play = None;
    let mut cast = None;
    let mut activate = None;
    for act in actions {
        match *act {
            LegalAction::PlayLand { land_id } => {
                let b = piece(g, land_id);
                if b != 0 && b & board == 0 && play.is_none_or(|(k, _)| b < k) {
                    play = Some((b, act));
                }
            }
            LegalAction::CastSpell {
                spell_id,
                from_zone: Zone::Hand,
                ..
            } if known != 7 && g.object(spell_id)?.name.as_str() == MAP => {
                cast = Some(act);
            }
            LegalAction::ActivateAbility { source, .. }
                if known != 7 && !g.is_face_down(source) && g.battlefield.contains(&source) =>
            {
                let o = g.object(source)?;
                if o.name.as_str() == MAP
                    && crate::interaction::mana_up(g, p.index())
                        + g.players[p.index()].mana_pool.total() as usize
                        >= 2
                    && g.controller_of(o) == p
                    && !a.used_sources.contains(&o.stable_id.object_id())
                    && !g.players[p.index()].library.is_empty()
                {
                    activate = Some(act);
                }
            }
            _ => {}
        }
    }
    if let Some((_, act)) = play {
        return Some((act, "trio_land"));
    }
    // If two pieces are out, use the Map before committing a redundant land.
    if let Some(act) = activate {
        return Some((act, "trio_activate"));
    }
    cast.map(|act| (act, "trio_cast"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CardDefinition, Model, interaction::Lists};
    use ironsmith::decisions::context::SelectableObject;
    use serde_json::json;
    fn model() -> Model {
        let mut data: serde_json::Value =
            serde_json::from_slice(include_bytes!("../../../ironsmith-duel-ai/duel-v18.json"))
                .unwrap();
        data["planner"] = serde_json::from_slice(include_bytes!(
            "../../../ironsmith-duel-ai/duel-v24-planner.json"
        ))
        .unwrap();
        let pilot: serde_json::Value = serde_json::from_slice(include_bytes!(
            "../../../ironsmith-duel-ai/duel-v27-pilot.json"
        ))
        .unwrap();
        for k in ["opening", "impact", "sequences"] {
            data[k] = pilot[k].clone();
        }
        data["ramp"] = json!("trio-v1");
        Model::parse(&data).unwrap()
    }
    fn compile(name: &str, text: &str) -> CardDefinition {
        ironsmith_compiler_runtime::compile_to_runtime_definition(name, text, false).unwrap()
    }
    fn pieces() -> [CardDefinition; 3] {
        [
            compile(
                PIECES[0],
                "Type: Land — Urza's Mine\n{T}: Add {C}. If you control an Urza's Power-Plant and an Urza's Tower, add {C}{C} instead.",
            ),
            compile(
                PIECES[1],
                "Type: Land — Urza's Power-Plant\n{T}: Add {C}. If you control an Urza's Mine and an Urza's Tower, add {C}{C} instead.",
            ),
            compile(
                PIECES[2],
                "Type: Land — Urza's Tower\n{T}: Add {C}. If you control an Urza's Mine and an Urza's Power-Plant, add {C}{C}{C} instead.",
            ),
        ]
    }

    #[test]
    fn hidden_cards_and_order_do_not_change_land_selection() {
        let [mine, plant, tower] = pieces();
        let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
        let p = PlayerId::from_index(0);
        g.create_object_from_definition(&plant, p, Zone::Battlefield);
        g.create_object_from_definition(&tower, p, Zone::Hand);
        let options = [&tower, &plant, &mine].map(|def| {
            SelectableObject::new(
                g.create_object_from_definition(def, p, Zone::Library),
                def.name().to_owned(),
            )
        });
        let missing = options[2].id;
        let mut c =
            SelectObjectsContext::new(p, None, "Select a land", options.to_vec(), 0, Some(1));
        assert_eq!(search(&g, &c), None);
        c.private_search = true;
        assert_eq!(search(&g, &c), Some(missing));
        c.candidates.reverse();
        g.create_object_from_definition(&mine, PlayerId::from_index(1), Zone::Hand);
        g.create_object_from_definition(&mine, p, Zone::Library);
        assert_eq!(search(&g, &c), Some(missing));
        c.candidates[0].legal = false;
        assert_eq!(search(&g, &c), None);
    }

    fn nexus() -> CardDefinition {
        compile(
            NEXUS,
            "Type: Land\nThis land is every nonbasic land type.\n{T}: Add {C}.\n{1}, {T}: Add one mana of any color.",
        )
    }
    #[test]
    fn nexus_uses_only_ours_and_offered_options() {
        let [mine, _, tower] = pieces();
        let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
        let p = PlayerId::from_index(0);
        let q = PlayerId::from_index(1);
        g.turn.phase = Phase::FirstMain;
        g.turn.active_player = p;
        let t = g.create_object_from_definition(&tower, p, Zone::Hand);
        let a = LegalAction::PlayLand { land_id: t };
        for zone in [Zone::Hand, Zone::Battlefield, Zone::Library] {
            g.create_object_from_definition(&nexus(), q, zone);
        }
        let n = g.create_object_from_definition(&nexus(), p, Zone::Library);
        assert!(nexus_land(&g, p, [&a].into_iter()).is_none());
        let mut c = SelectObjectsContext::new(
            p,
            None,
            "Find a land",
            vec![SelectableObject::new(n, NEXUS.to_owned())],
            0,
            Some(1),
        );
        assert_eq!(nexus_search(&g, &c), None);
        c.private_search = true;
        assert_eq!(nexus_search(&g, &c), Some(n));
        c.candidates[0].legal = false;
        assert_eq!(nexus_search(&g, &c), None);
        g.create_object_from_definition(&tower, p, Zone::Battlefield);
        let m = g.create_object_from_definition(&mine, p, Zone::Hand);
        let b = LegalAction::PlayLand { land_id: m };
        let id = g.create_object_from_definition(&nexus(), p, Zone::Hand);
        let d = LegalAction::PlayLand { land_id: id };
        assert!(nexus_land(&g, p, [&a, &b].into_iter()).is_none());
        assert_eq!(nexus_land(&g, p, [&a, &b, &d].into_iter()), Some(&d));
        assert_eq!(nexus_land(&g, p, [&d, &a, &b].into_iter()), Some(&d));
    }
    #[test]
    fn nexus_and_tower_pay_four_on_turn_two() {
        let [mine, plant, tower] = pieces();
        let payoff = compile(
            "Sprinter",
            "Mana cost: {4}\nType: Artifact Creature — Construct\nPower/Toughness: 4/4\nHaste",
        );
        let blank = compile("Wastes", "Type: Basic Land\n{T}: Add {C}.");
        let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
        let p = PlayerId::from_index(0);
        g.players[1].life = 4;
        let mut decks = [vec![], vec![]];
        for (seat, deck) in decks.iter_mut().enumerate() {
            for _ in 0..20 {
                g.create_object_from_definition(
                    &blank,
                    PlayerId::from_index(seat as u8),
                    Zone::Library,
                );
                deck.push(blank.clone());
            }
        }
        for face in [&mine, &plant, &tower, &nexus(), &payoff, &blank, &blank] {
            g.create_object_from_definition(face, p, Zone::Hand);
            decks[0].push(face.clone());
        }
        let mut m = model();
        m.nexus = true;
        let mut a = Agent::new([Seat::Network(&m); 2], 17, false);
        a.spells = true;
        a.planner.load([&decks[0], &decks[1]]);
        a.prompts.trace = true;
        let result = crate::duel::play((g, Lists::new([&decks[0], &decks[1]])), &mut a);
        assert!(
            matches!(result, Ok(Some(0))) && a.prompts.turn == 3,
            "{result:?} turn {} {:?}",
            a.prompts.turn,
            a.events[0]
        );
        assert_eq!(a.events[0].get("nexus_pair_turn"), Some(&2));
    }

    #[test]
    fn map_can_assemble_seven_mana_on_the_third_turn() {
        let [mine, plant, tower] = pieces();
        let map = compile(
            MAP,
            "Mana cost: {1}\nType: Artifact\n{2}, {T}, Sacrifice this artifact: Search your library for a land card, reveal it, put it into your hand, then shuffle.",
        );
        let payoff = compile(
            "Sprinter",
            "Mana cost: {7}\nType: Artifact Creature — Construct\nPower/Toughness: 7/7\nHaste",
        );
        let blank = compile("Wastes", "Type: Basic Land\n{T}: Add {C}.");
        let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
        let p = PlayerId::from_index(0);
        g.players[1].life = 7;
        let mut decks = [vec![], vec![]];
        for (seat, deck) in decks.iter_mut().enumerate() {
            for n in 0..20 {
                let face = if seat == 0 && n == 10 { &tower } else { &blank };
                g.create_object_from_definition(
                    face,
                    PlayerId::from_index(seat as u8),
                    Zone::Library,
                );
                deck.push(face.clone());
            }
        }
        for face in [&blank, &mine, &plant, &map, &payoff, &blank, &blank] {
            g.create_object_from_definition(face, p, Zone::Hand);
            decks[0].push(face.clone());
        }
        let m = model();
        let mut a = Agent::new([Seat::Network(&m); 2], 17, false);
        a.spells = true;
        a.planner.load([&decks[0], &decks[1]]);
        a.prompts.trace = true;
        let result = crate::duel::play((g, Lists::new([&decks[0], &decks[1]])), &mut a);
        assert!(
            matches!(result, Ok(Some(0))) && a.prompts.turn == 5,
            "{result:?} turn {} {:?}",
            a.prompts.turn,
            a.events[0]
        );
        for k in ["trio_cast", "trio_activate", "trio_search"] {
            assert_eq!(a.events[0].get(k), Some(&1));
        }
        assert_eq!(a.events[0].get("trio_turn"), Some(&3));
        assert_eq!(a.events[0].get("large_permanent_turn"), Some(&3));
    }
}
