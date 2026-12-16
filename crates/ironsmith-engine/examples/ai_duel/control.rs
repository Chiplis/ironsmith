//! Draw-go decisions use the actor's hand, public permanents, the stack
//! and the open decklists. Only inspect a library card on a legal search menu.
use crate::{Agent, GameState, PlayerId, Seat, Zone};
use ironsmith::{
    ObjectId,
    decision::LegalAction,
    decisions::context::SelectObjectsContext,
    game_state::{Phase, Step},
};
const LORIEN: &str = "Lórien Revealed";
const AQUEDUCT: &str = "Dimir Aqueduct";
const MYSTIC: &str = "Murmuring Mystic";
const STRIX: &str = "Baleful Strix";
const COUNTER: &str = "Counterspell";
const PIERCE: &str = "Spell Pierce";
const FIRE: &str = "Campfire";
const THORN: &str = "Thorn of the Black Rose";
const PLUNDER: &str = "Plunder the Trollshaws";
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Plan {
    Off,
    Mana,
    Life,
    Hold,
}
impl Plan {
    pub fn parse(v: Option<&serde_json::Value>) -> Result<Self, String> {
        match v {
            None => Ok(Self::Off),
            Some(s) if s == "mana-v1" => Ok(Self::Mana),
            Some(s) if s == "life-v1" => Ok(Self::Life),
            Some(s) if s == "hold-v1" => Ok(Self::Hold),
            _ => Err("unknown control policy".into()),
        }
    }
}
fn shell(deck: &crate::interaction::List) -> bool {
    [LORIEN, COUNTER, STRIX]
        .iter()
        .all(|&n| deck.contains_key(n))
}
pub fn plan(a: &Agent<'_>, p: PlayerId) -> Plan {
    match a.seats[p.index()] {
        Seat::Network(m) if m.control != Plan::Off && shell(&a.lists.starting()[p.index()]) => {
            m.control
        }
        _ => Plan::Off,
    }
}
fn name(g: &GameState, id: ObjectId) -> Option<&str> {
    if g.is_face_down(id) {
        return None;
    }
    Some(g.object(id)?.name.as_str())
}
fn our_land(g: &GameState, p: PlayerId, id: ObjectId) -> bool {
    g.battlefield.contains(&id)
        && !g.is_face_down(id)
        && g.object(id)
            .is_some_and(|o| o.is_land() && g.controller_of(o) == p)
}
fn black(n: Option<&str>) -> bool {
    matches!(
        n,
        Some(
            "Swamp"
                | "Bojuka Bog"
                | "Contaminated Aquifer"
                | "Ice Tunnel"
                | AQUEDUCT
                | "Seething Landscape"
        )
    )
}
fn field(g: &GameState, p: PlayerId) -> (usize, bool) {
    let mut mana = 0;
    let mut dark = false;
    for &id in &g.battlefield {
        if our_land(g, p, id) {
            let n = name(g, id);
            mana += if n == Some(AQUEDUCT) { 2 } else { 1 };
            dark |= black(n);
        }
    }
    (mana, dark)
}
pub fn observe(a: &mut Agent<'_>, g: &GameState) {
    if !a.prompts.trace {
        return;
    }
    for seat in 0..2 {
        if !shell(&a.lists.starting()[seat]) {
            continue;
        }
        let p = PlayerId::from_index(seat as u8);
        let Ok(casts) = g
            .turn_store
            .turn_history
            .checked_spell_cast_history(&[p], None)
        else {
            a.events[seat].insert("missing_cast_history", 1);
            continue;
        };
        for (_, snapshot) in casts {
            if snapshot.face_down {
                continue;
            }
            let key = match snapshot.name.as_str() {
                MYSTIC => "cast_mystic",
                STRIX => "cast_strix",
                COUNTER => "cast_counterspell",
                PIERCE => "cast_pierce",
                "Cast Down" => "cast_down",
                "Cut Down" => "cut_down",
                "Snuff Out" => "cast_snuff",
                "Preordain" => "cast_preordain",
                LORIEN => "cast_lorien",
                FIRE => "cast_campfire",
                THORN => "cast_thorn",
                PLUNDER => "cast_plunder",
                _ => continue,
            };
            a.events[seat].entry(key).or_insert(1);
        }
    }
    let p = g.turn.active_player;
    if p.index() >= 2 || !shell(&a.lists.starting()[p.index()]) || g.turn.phase != Phase::FirstMain
    {
        return;
    }
    let (n, dark) = field(g, p);
    let t = u64::from(g.turn.turn_number).div_ceil(2);
    let ev = &mut a.events[p.index()];
    if n >= 4 {
        ev.entry("dimir_four").or_insert(t);
    }
    if dark {
        ev.entry("dimir_black").or_insert(t);
    }
}
pub fn object(g: &GameState, c: &SelectObjectsContext) -> Option<(ObjectId, &'static str)> {
    if c.max != Some(1) || c.min > 1 || c.aggregate_constraint.is_some() || c.cost_payment.is_some()
    {
        return None;
    }
    let src = c.source?;
    if !our_land(g, c.player, src)
        && !g.players[c.player.index()].hand.contains(&src)
        && !g
            .object(src)
            .is_some_and(|o| o.owner == c.player && matches!(o.zone, Zone::Stack | Zone::Graveyard))
    {
        return None;
    }
    let legal = |id| {
        c.selection_satisfies_alternatives(&[id]) && c.selection_satisfies_relation_filter(g, &[id])
    };
    let offers = c.candidates.iter().filter(|v| v.legal && legal(v.id));
    match name(g, src)? {
        AQUEDUCT if c.min == 1 && our_land(g, c.player, src) => offers
            .filter(|v| v.id != src && our_land(g, c.player, v.id))
            .max_by_key(|v| (g.is_tapped(v.id), name(g, v.id) == Some("Island")))
            .map(|v| (v.id, "aqueduct_return")),
        LORIEN if c.private_search || c.allow_partial_completion => {
            let need_black = !field(g, c.player).1;
            offers
                .filter(|v| {
                    g.object(v.id).is_some_and(|o| {
                        o.owner == c.player && o.zone == Zone::Library && o.is_land()
                    })
                })
                .max_by_key(|v| {
                    let n = name(g, v.id);
                    (black(n) == need_black, n == Some("Island"))
                })
                .map(|v| (v.id, "island_pick"))
        }
        _ => None,
    }
}
pub fn priority<'a>(
    a: &Agent<'_>,
    g: &GameState,
    p: PlayerId,
    actions: impl Iterator<Item = &'a LegalAction> + Clone,
) -> Option<(&'a LegalAction, &'static str)> {
    if !g.stack.is_empty() {
        return None;
    }
    let own = g.turn.active_player == p;
    let main = own && matches!(g.turn.phase, Phase::FirstMain | Phase::NextMain);
    let end = !own && g.turn.step == Some(Step::End);
    if !main && !end {
        return None;
    }
    if plan(a, p) >= Plan::Hold
        && end
        && g.players[p.index()].life > 5
        && g.players[p.index()].library.len() > 4
    {
        for act in actions.clone() {
            if let LegalAction::CastSpell { spell_id, .. } = *act
                && name(g, spell_id) == Some(PLUNDER)
            {
                return Some((act, "end_draw"));
            }
        }
    }
    if plan(a, p) >= Plan::Life && end {
        let recycle =
            g.players[p.index()].library.len() <= 4 && g.players[p.index()].graveyard.len() >= 5;
        for act in actions.clone() {
            let LegalAction::ActivateAbility {
                source,
                ability_index,
            } = *act
            else {
                continue;
            };
            if !g.battlefield.contains(&source)
                || name(g, source) != Some(FIRE)
                || g.is_tapped(source)
                || !g.object(source).is_some_and(|o| {
                    g.controller_of(o) == p && !a.used_sources.contains(&o.stable_id.object_id())
                })
            {
                continue;
            }
            let Some(ability) = g.current_ability(source, ability_index) else {
                continue;
            };
            let f = crate::cards::ability_features(&ability);
            if recycle && f.keys().any(|k| k.contains("Shuffle")) {
                return Some((act, "camp_recycle"));
            }
            if !recycle && f.keys().any(|k| k.ends_with(".GainLifeEffect")) {
                return Some((act, "camp_life"));
            }
        }
    }
    let hand = &g.players[p.index()].hand;
    let (n, dark) = field(g, p);
    if main && hand.iter().any(|&id| name(g, id) == Some(AQUEDUCT)) {
        // Play a usable land before the bounce land. The returned card can
        // supply the next land drop instead of replaying the same Aqueduct.
        if let Some(act) = actions.clone().find(
            |act| matches!(act,LegalAction::PlayLand{land_id} if name(g,*land_id)!=Some(AQUEDUCT)),
        ) {
            return Some((act, "aqueduct_wait"));
        }
    }
    if n == 0 || n >= 4 && dark || !hand.iter().any(|&id| name(g, id) == Some(LORIEN)) {
        return None;
    }
    let land = hand
        .iter()
        .any(|&id| g.object(id).is_some_and(|o| o.is_land()));
    if land && (dark || hand.iter().any(|&id| black(name(g, id)))) {
        return None;
    }
    for act in actions {
        if let LegalAction::ActivateAbility {
            source,
            ability_index,
        } = *act
            && hand.contains(&source)
            && name(g, source) == Some(LORIEN)
            && g.object(source)
                .is_some_and(|o| !a.used_sources.contains(&o.stable_id.object_id()))
            && g.current_ability(source, ability_index)
                .is_some_and(|v| !v.is_mana_ability())
        {
            return Some((act, "islandcycle"));
        }
    }
    None
}

// Hold flexible draw until the last opposing window if it would spend the
// mana needed for a response. Leave land development and removal available.
pub fn wait(g: &GameState, p: PlayerId, act: &LegalAction) -> bool {
    let LegalAction::CastSpell { spell_id, .. } = *act else {
        return false;
    };
    if !matches!(name(g, spell_id), Some(PLUNDER | "Brainstorm"))
        || g.players[p.index()].library.len() <= 4
        || g.turn.active_player != p && g.turn.step == Some(Step::End)
        || g.players[1 - p.index()].hand.is_empty()
    {
        return false;
    }
    let hand = &g.players[p.index()].hand;
    let mana = crate::interaction::mana_up(g, p.index());
    let cost = if name(g, spell_id) == Some("Brainstorm") {
        1
    } else if hand.contains(&spell_id) {
        2
    } else {
        4
    };
    let reserve = hand
        .iter()
        .map(|&id| match name(g, id) {
            Some(COUNTER | "Cast Down") => 2,
            Some(PIERCE | "Cut Down") => 1,
            _ => 0,
        })
        .max()
        .unwrap_or(0);
    let miss = g.turn.active_player == p
        && g.players[p.index()].lands_played_this_turn == 0
        && !hand
            .iter()
            .any(|&id| g.object(id).is_some_and(|o| o.is_land()));
    !miss && reserve > 0 && mana >= reserve && mana < cost + reserve
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        CardDefinition, Subtype,
        finishers::tests::{compile, land, puzzle, test_model},
        interaction::Lists,
    };
    use ironsmith::decisions::context::SelectableObject;
    fn def(n: &str) -> CardDefinition {
        compile(
            n,
            match n {
                LORIEN => {
                    "Mana cost: {3}{U}{U}\nType: Sorcery\nDraw three cards.\nIslandcycling {1} ({1}, Discard this card: Search your library for an Island card, reveal it, put it into your hand, then shuffle.)"
                }
                AQUEDUCT => {
                    "Type: Land\nThis land enters tapped.\nWhen this land enters, return a land you control to its owner's hand.\n{T}: Add {U}{B}."
                }
                FIRE => {
                    "Mana cost: {1}\nType: Artifact\n{1}, {T}: You gain 2 life.\n{2}, {T}, Exile this artifact: Put all commanders you own from the command zone and from your graveyard into your hand. Then shuffle your graveyard into your library."
                }
                PLUNDER => {
                    "Mana cost: {1}{U}\nType: Instant\nDraw a card. If this spell was cast from a graveyard, draw two cards instead.\nFlashback {3}{U} (You may cast this card from your graveyard for its flashback cost. Then exile it.)"
                }
                STRIX => {
                    "Mana cost: {U}{B}\nType: Artifact Creature — Bird\nPower/Toughness: 1/1\nFlying, deathtouch\nWhen this creature enters, draw a card."
                }
                COUNTER => "Mana cost: {U}{U}\nType: Instant\nCounter target spell.",
                MYSTIC => {
                    "Mana cost: {3}{U}\nType: Creature — Human Wizard\nPower/Toughness: 1/5\nWhenever you cast an instant or sorcery spell, create a 1/1 blue Bird Illusion creature token with flying."
                }
                "Contaminated Aquifer" => {
                    "Type: Land — Island Swamp\n({T}: Add {U} or {B}.)\nThis land enters tapped."
                }
                _ => panic!("missing {n}"),
            },
        )
    }
    fn agent(m: &crate::policy::Model) -> Agent<'_> {
        let mut a = Agent::new([Seat::Network(m); 2], 42, false);
        let d = [def(LORIEN), def(STRIX), def(COUNTER)];
        a.lists = Lists::new([&d, &d]);
        a
    }
    fn abilities(g: &GameState, id: ObjectId) -> Vec<LegalAction> {
        (0..g.object(id).unwrap().abilities.len())
            .map(|ability_index| LegalAction::ActivateAbility {
                source: id,
                ability_index,
            })
            .collect()
    }
    #[test]
    fn aqueduct_never_returns_itself_or_an_unoffered_land() {
        let island = land("Island", Subtype::Island);
        let (g, _) = puzzle(&[], &[def(AQUEDUCT), island], &[]);
        let [aq, basic] = [g.battlefield[0], g.battlefield[1]];
        let p = PlayerId::from_index(0);
        let mut c = SelectObjectsContext::new(
            p,
            Some(aq),
            "return a land",
            vec![SelectableObject::new(aq, AQUEDUCT.to_string())],
            1,
            Some(1),
        );
        assert!(object(&g, &c).is_none());
        c.candidates
            .push(SelectableObject::new(basic, "Island".to_string()));
        assert_eq!(object(&g, &c), Some((basic, "aqueduct_return")));
        c.candidates[1].legal = false;
        assert!(object(&g, &c).is_none());
    }
    #[test]
    fn islandcycling_preserves_the_draw_spell_when_developed() {
        let island = land("Island", Subtype::Island);
        let (mut g, _) = puzzle(&[def(LORIEN)], &[island.clone()], &[]);
        let [p, q] = [0, 1].map(PlayerId::from_index);
        g.turn.active_player = p;
        g.turn.phase = Phase::FirstMain;
        let m = test_model("control", "mana-v1");
        let a = agent(&m);
        let id = g.players[0].hand[0];
        let acts = abilities(&g, id);
        assert_eq!(
            priority(&a, &g, p, acts.iter()).map(|v| v.1),
            Some("islandcycle")
        );
        g.create_object_from_definition(&def(STRIX), q, Zone::Hand);
        assert_eq!(
            priority(&a, &g, p, acts.iter()).map(|v| v.1),
            Some("islandcycle")
        );
        let dual = def("Contaminated Aquifer");
        let blue = g.create_object_from_definition(&island, p, Zone::Library);
        let dark = g.create_object_from_definition(&dual, p, Zone::Library);
        let mut menu = SelectObjectsContext::new(
            p,
            Some(id),
            "search",
            vec![
                SelectableObject::new(blue, "Island".to_string()),
                SelectableObject::new(dark, "Aquifer".to_string()),
            ],
            0,
            Some(1),
        );
        menu.private_search = true;
        assert_eq!(object(&g, &menu), Some((dark, "island_pick")));
        menu.candidates[1].legal = false;
        assert_eq!(object(&g, &menu), Some((blue, "island_pick")));
        for d in [&dual, &island, &island] {
            g.create_object_from_definition(d, p, Zone::Battlefield);
        }
        assert!(priority(&a, &g, p, acts.iter()).is_none());
    }
    #[test]
    fn campfire_saves_the_graveyard_until_the_library_runs_low() {
        let island = land("Island", Subtype::Island);
        let (mut g, _) = puzzle(
            &[],
            &[def(FIRE), island.clone(), island.clone()],
            &vec![island; 5],
        );
        let [p, q] = [0, 1].map(PlayerId::from_index);
        let m = test_model("control", "life-v1");
        let a = agent(&m);
        let acts = abilities(&g, g.battlefield[0]);
        g.turn.active_player = q;
        g.turn.step = Some(Step::Upkeep);
        assert!(priority(&a, &g, p, acts.iter()).is_none());
        g.turn.step = Some(Step::End);
        assert_eq!(
            priority(&a, &g, p, acts.iter()).map(|v| v.1),
            Some("camp_life")
        );
        assert_eq!(g.draw_cards(p, 12).len(), 12);
        assert_eq!(
            priority(&a, &g, p, acts.iter()).map(|v| v.1),
            Some("camp_recycle")
        );
        assert!(priority(&a, &g, p, [LegalAction::PassPriority].iter()).is_none());
    }
    #[test]
    fn hold_draw_only_while_it_competes_with_a_counter() {
        let island = land("Island", Subtype::Island);
        let (mut g, _) = puzzle(
            &[def(PLUNDER), def(COUNTER)],
            &[island.clone(), island.clone()],
            &[],
        );
        let [p, q] = [0, 1].map(PlayerId::from_index);
        let act = LegalAction::CastSpell {
            spell_id: g.players[0].hand[0],
            from_zone: Zone::Hand,
            casting_method: ironsmith::CastingMethod::Normal,
        };
        g.turn.active_player = q;
        g.turn.step = Some(Step::Upkeep);
        assert!(!wait(&g, p, &act));
        g.create_object_from_definition(&island, q, Zone::Hand);
        assert!(wait(&g, p, &act));
        g.turn.step = Some(Step::End);
        assert!(!wait(&g, p, &act));
        let m = test_model("control", "hold-v1");
        let a = agent(&m);
        assert_eq!(
            priority(&a, &g, p, [act].iter()).map(|v| v.1),
            Some("end_draw")
        );
    }
}
