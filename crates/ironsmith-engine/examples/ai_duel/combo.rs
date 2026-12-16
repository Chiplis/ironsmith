//! Score the pieces that remain together after a draw, keep or discard.
//! Only use the pilot's cards, public permanents and the actual chooser menu.
use crate::{Agent, GameState, PlayerId, Seat, Zone};
use ironsmith::{
    ObjectId,
    decisions::context::{OrderContext, SelectObjectsContext},
};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Plan {
    #[default]
    Off,
    Select,
    Opener,
    Both,
    Mana,
    Line,
    Complete,
}
impl Plan {
    pub fn parse(v: Option<&serde_json::Value>) -> Result<Self, String> {
        match v {
            None => Ok(Self::Off),
            Some(s) if s == "select-v1" => Ok(Self::Select),
            Some(s) if s == "opener-v1" => Ok(Self::Opener),
            Some(s) if s == "both-v1" => Ok(Self::Both),
            Some(s) if s == "mana-v1" => Ok(Self::Mana),
            Some(s) if s == "line-v1" => Ok(Self::Line),
            Some(s) if s == "complete-v1" => Ok(Self::Complete),
            _ => Err("unknown combo plan".into()),
        }
    }
    fn select(self) -> bool {
        matches!(
            self,
            Self::Select | Self::Both | Self::Line | Self::Complete
        )
    }
    pub fn opening(self) -> bool {
        matches!(self, Self::Opener | Self::Both | Self::Complete)
    }
}
const SHOW: &str = "Show and Tell";
const OMNI: &str = "Omniscience";
const SNEAK: &str = "Sneak Attack";
const LICH: &str = "Acererak the Archlich";
const ALUREN: &str = "Aluren";
pub fn plan(seat: Seat<'_>, list: &crate::interaction::List) -> Plan {
    match seat {
        Seat::Network(m)
            if m.combo != Plan::Off
                && list.get(SHOW).copied().unwrap_or(0) >= 3
                && [ALUREN, OMNI, SNEAK].iter().any(|n| list.contains_key(*n)) =>
        {
            m.combo
        }
        _ => Plan::Off,
    }
}
pub fn active(a: &Agent<'_>, p: PlayerId) -> bool {
    plan(a.seats[p.index()], &a.lists.starting()[p.index()]).select()
}

#[derive(Default, Clone, Copy)]
struct Pieces {
    mana: i32,
    lands: i32,
    blue: bool,
    green: i32,
    red: bool,
    fast: i32,
    show: i32,
    omni: i32,
    sneak: i32,
    aluren: i32,
    lich: i32,
    payoff: i32,
    power: i32,
    cantrip: i32,
    draw: i32,
    protect: i32,
}
impl Pieces {
    fn add(&mut self, g: &GameState, id: ObjectId, board: bool) {
        let Some(o) = g.object(id) else { return };
        let name = o.name.as_str();
        if o.is_land() {
            self.lands += 1;
            let double = matches!(name, "Ancient Tomb" | "City of Traitors");
            self.mana += if double { 2 } else { 1 };
            let fetch = matches!(
                name,
                "Misty Rainforest"
                    | "Polluted Delta"
                    | "Scalding Tarn"
                    | "Flooded Strand"
                    | "Wooded Foothills"
                    | "Windswept Heath"
            );
            self.blue |= fetch
                || matches!(
                    name,
                    "Island"
                        | "Snow-Covered Island"
                        | "Tropical Island"
                        | "Volcanic Island"
                        | "Thundering Falls"
                        | "Hedge Maze"
                        | "Underground Sea"
                );
            self.green += i32::from(
                fetch
                    || matches!(
                        name,
                        "Forest" | "Tropical Island" | "Hedge Maze" | "Boseiju, Who Endures"
                    ),
            );
            self.red |=
                fetch || matches!(name, "Mountain" | "Volcanic Island" | "Thundering Falls");
            return;
        }
        match name {
            "Lotus Petal" => {
                self.fast += 1;
                self.mana += 1;
                self.blue = true;
                self.red = true;
                self.green += 1;
            }
            SNEAK => self.sneak += 1,
            ALUREN => self.aluren += 1,
            OMNI => self.omni += 1,
            _ if board => (),
            SHOW => self.show += 1,
            LICH => self.lich += 1,
            "Simian Spirit Guide" => {
                self.fast += 1;
                self.mana += 1;
                self.red = true;
            }
            "Brainstorm" | "Ponder" | "Preordain" => self.cantrip += 1,
            "Stock Up" | "Impulse" | "Intuition" | "The One Ring" => self.draw += 1,
            "Force of Will" | "Daze" | "Veil of Summer" | "Spell Pierce" | "Flusterstorm" => {
                self.protect += 1
            }
            _ if o.is_creature()
                && o.mana_cost
                    .as_ref()
                    .is_some_and(|cost| cost.mana_value() >= 6) =>
            {
                self.payoff += 1;
                self.power = self.power.max(o.power().unwrap_or(0).clamp(0, 15));
            }
            _ => (),
        }
    }
    fn pair(&self) -> bool {
        self.show > 0 && (self.omni + self.payoff > 0 || self.aluren > 0 && self.lich > 0)
            || self.sneak > 0 && self.payoff > 0
            || self.aluren > 0 && self.lich > 0
    }
    fn score(self) -> i32 {
        let starter = (self.show + self.sneak + self.aluren).min(1);
        let finish = (self.omni + self.lich + self.payoff).min(1);
        let pair = i32::from(self.pair());
        let reach = self.mana.min(3) + i32::from(self.mana >= 4 && self.show == 0);
        // Saturation matters. Two redundant enablers cannot cover a missing payoff.
        35 * starter
            + 30 * finish
            + 44 * pair
            + 8 * self.show.min(1)
            + self.power
            + 12 * i32::from(self.lich > 0 && self.aluren > 0)
            + 9 * i32::from(self.show > 0 && self.omni > 0 && self.payoff + self.lich > 0)
            + 20 * i32::from(self.blue)
            + 16 * self.lands.min(1)
            + 17 * reach
            + 5 * i32::from(self.red && self.sneak > 0)
            + 4 * self.green.min(2) * self.aluren.min(1)
            + self.cantrip.min(1) * (17 - 10 * pair)
            + self.draw.min(1) * (12 - 8 * pair)
            + self.protect.min(1) * (8 + 9 * pair)
            + self.fast.min(1) * 6
            + 2 * (self.show.min(2) + self.payoff.min(2) + self.cantrip.min(2))
    }
}

fn hand(g: &GameState, p: PlayerId, skip: &[ObjectId]) -> Pieces {
    let mut s = Pieces::default();
    for &id in &g.battlefield {
        if !g.is_face_down(id) && g.object(id).is_some_and(|o| g.controller_of(o) == p) {
            s.add(g, id, true);
        }
    }
    for &id in &g.players[p.index()].hand {
        if !skip.contains(&id) {
            s.add(g, id, false);
        }
    }
    s
}

pub fn redraw(g: &GameState, p: PlayerId) -> bool {
    let s = hand(g, p, &[]);
    let fast = s.pair()
        && s.mana >= 3
        && (s.blue && s.show > 0 || s.green >= 2 && s.aluren > 0 || s.red && s.sneak > 0);
    let dig = s.blue
        && s.cantrip > 0
        && (s.show + s.sneak + s.aluren + s.lich + s.payoff + s.omni > 0 || s.cantrip >= 2);
    let slower = s.blue
        && s.mana >= 3
        && s.draw > 0
        && s.show + s.sneak + s.aluren + s.lich + s.payoff + s.omni > 0;
    !(s.lands >= 1 && (fast || dig || slower || s.mana >= 2 && s.blue && s.pair()))
}
pub fn bottom(g: &GameState, p: PlayerId, n: usize) -> Option<Vec<ObjectId>> {
    let ids = &g.players[p.index()].hand;
    if ids.len() != 7 || !(1..=2).contains(&n) {
        return None;
    }
    best(ids, n, |ids| hand(g, p, ids).score(), |_| true)
}

fn best(
    ids: &[ObjectId],
    n: usize,
    score: impl Fn(&[ObjectId]) -> i32,
    valid: impl Fn(&[ObjectId]) -> bool,
) -> Option<Vec<ObjectId>> {
    if !(1..=2).contains(&n) || ids.len() > 32 {
        return None;
    }
    let mut answer = None;
    let mut value = i32::MIN;
    let mut visit = |pick: &[ObjectId]| {
        if !valid(pick) {
            return;
        }
        let utility = score(pick);
        if utility > value {
            answer = Some(pick.to_vec());
            value = utility;
        }
    };
    for (i, &a) in ids.iter().enumerate() {
        if n == 1 {
            visit(&[a]);
        } else {
            for &b in &ids[i + 1..] {
                if a != b {
                    visit(&[a, b]);
                }
            }
        }
    }
    answer
}

pub fn select(g: &GameState, c: &SelectObjectsContext) -> Option<(Vec<ObjectId>, &'static str)> {
    let p = c.player;
    let source = c.source?;
    if g.is_face_down(source)
        || c.aggregate_constraint.is_some()
        || c.cost_payment.is_some()
        || c.private_search
        || c.max != Some(c.min)
    {
        return None;
    }
    let spell = g.object(source)?;
    if spell.zone != Zone::Stack || g.controller_of(spell) != p {
        return None;
    }
    let (keep, tag) = match (spell.name.as_str(), c.min) {
        ("Stock Up", 2) | ("Impulse", 1) => (true, "combo_dig"),
        ("Brainstorm", 2) => (false, "combo_return"),
        _ => return None,
    };
    let mut ids = vec![];
    for card in c.candidates.iter().filter(|v| v.legal) {
        let o = g.object(card.id)?;
        if o.owner != p
            || o.name.as_str() != card.name
            || o.zone != if keep { Zone::Library } else { Zone::Hand }
        {
            return None;
        }
        ids.push(card.id);
    }
    let base = hand(g, p, &[]);
    let chosen = best(
        &ids,
        c.min,
        |ids| {
            if !keep {
                return hand(g, p, ids).score();
            }
            let mut s = base;
            for &id in ids {
                s.add(g, id, false);
            }
            s.score()
        },
        |ids| {
            c.selection_satisfies_alternatives(ids) && c.selection_satisfies_relation_filter(g, ids)
        },
    )?;
    Some((chosen, tag))
}

pub fn order(g: &GameState, c: &OrderContext) -> Option<(Vec<ObjectId>, bool)> {
    let src = c.source?;
    let spell = g.object(src)?;
    let p = c.player;
    if !c.private
        || c.description != "Reorder top of library"
        || g.is_face_down(src)
        || spell.zone != Zone::Stack
        || g.controller_of(spell) != p
        || spell.name != "Ponder"
        || c.items.len() != 3
    {
        return None;
    }
    let base = hand(g, p, &[]);
    let mut ids = vec![];
    for (id, name) in &c.items {
        let o = g.object(*id)?;
        if o.owner != p || o.zone != Zone::Library || o.name.as_str() != name {
            return None;
        }
        let mut added = base;
        added.add(g, *id, false);
        ids.push((*id, added.score() - base.score()));
    }
    ids.sort_by_key(|(_, v)| std::cmp::Reverse(*v));
    Some((ids.iter().map(|v| v.0).collect(), ids[0].1 < 8))
}

use ironsmith::{CastingMethod, decision::LegalAction, game_state::Phase};

pub fn mana(a: &Agent<'_>, p: PlayerId) -> bool {
    matches!(
        plan(a.seats[p.index()], &a.lists.starting()[p.index()]),
        Plan::Mana | Plan::Line | Plan::Complete
    )
}

fn available(g: &GameState, p: PlayerId) -> Pieces {
    let mut s = Pieces::default();
    for &id in &g.battlefield {
        if !g.is_face_down(id)
            && !g.is_tapped(id)
            && g.object(id).is_some_and(|o| g.controller_of(o) == p)
        {
            s.add(g, id, true);
        }
    }
    let pool = &g.players[p.index()].mana_pool;
    s.mana += pool.total() as i32;
    s.blue |= pool.blue > 0;
    s.red |= pool.red > 0;
    s.green += pool.green as i32;
    s
}

// The bounded native menu can include unpayable normal casts. A failed
// announcement can consume the route before the pilot has made a land drop.
// Only hold known expensive normal routes, leaving free/alternate prices alone.
pub fn defer(g: &GameState, p: PlayerId, a: &LegalAction) -> bool {
    let LegalAction::CastSpell {
        spell_id,
        from_zone: Zone::Hand,
        casting_method: CastingMethod::Normal,
    } = a
    else {
        return false;
    };
    if !g.players[p.index()].hand.contains(spell_id) {
        return false;
    }
    let Some(o) = g.object(*spell_id) else {
        return false;
    };
    let cost = o.mana_cost.as_ref().map_or(0, |c| c.mana_value() as i32);
    if cost < 3 {
        return false;
    }
    let s = available(g, p);
    if s.omni > 0 {
        return false;
    }
    if o.name == "Simian Spirit Guide" && hand(g, p, &[]).pair() {
        return true;
    }
    let guide = g.players[p.index()]
        .hand
        .iter()
        .filter(|&&id| {
            g.object(id)
                .is_some_and(|o| o.name == "Simian Spirit Guide")
        })
        .count() as i32;
    (cost >= 6
        || matches!(
            o.name.as_str(),
            SHOW | SNEAK | ALUREN | "Stock Up" | "Intuition"
        ))
        && cost > s.mana + guide
}

pub fn develop<'a>(
    g: &GameState,
    p: PlayerId,
    actions: impl Iterator<Item = &'a LegalAction> + Clone,
) -> Option<(&'a LegalAction, &'static str)> {
    if g.turn.active_player != p
        || !matches!(g.turn.phase, Phase::FirstMain | Phase::NextMain)
        || !g.stack.is_empty()
    {
        return None;
    }
    let s = available(g, p);
    let h = hand(g, p, &[]);
    if s.omni > 0 || (s.aluren > 0 && h.lich > 0) {
        return None;
    }
    let cast = |label: &str| {
        actions.clone().find(|act|matches!(act,LegalAction::CastSpell{spell_id,from_zone:Zone::Hand,..} if g.players[p.index()].hand.contains(spell_id) && g.object(*spell_id).is_some_and(|o|o.name==label)))
    };
    let ready = h.show > 0 && (h.payoff + h.omni > 0 || h.aluren > 0 && h.lich > 0);
    if ready && s.mana >= 3 && s.blue && cast(SHOW).is_some() {
        return None;
    }
    if s.sneak > 0 && h.payoff > 0 && s.red {
        return None;
    }
    // Spend a two-mana land drop when it enables the line now. Otherwise
    // get a permanent colored source before risking City of Traitors.
    let land = actions
        .clone()
        .filter_map(|act| {
            let LegalAction::PlayLand { land_id } = *act else {
                return None;
            };
            if !g.players[p.index()].hand.contains(&land_id) {
                return None;
            }
            let o = g.object(land_id)?;
            let mut n = s;
            n.add(g, land_id, true);
            let value = 100 * i32::from(ready && n.mana >= 3 && n.blue)
                + 80 * i32::from(h.sneak > 0 && h.payoff > 0 && n.red && n.mana >= 4)
                + 80 * i32::from(h.aluren > 0 && h.lich > 0 && n.green >= 2 && n.mana >= 4)
                + 20 * i32::from(n.blue && !s.blue)
                + 10 * i32::from(n.red && !s.red && h.sneak > 0)
                + 8 * i32::from(n.green > s.green && h.aluren > 0)
                + 6 * i32::from(n.mana > s.mana + 1)
                - 7 * i32::from(o.name == "City of Traitors")
                - 15 * i32::from(matches!(o.name.as_str(), "Thundering Falls" | "Hedge Maze"));
            Some((value, act))
        })
        .max_by_key(|(value, _)| *value);
    if let Some((_, a)) = land {
        return Some((a, "combo_land"));
    }
    if let Some(a) = cast("Lotus Petal") {
        return Some((a, "combo_petal"));
    }
    if s.red
        && s.mana >= 4
        && h.payoff > 0
        && s.sneak == 0
        && let Some(a) = cast(SNEAK)
    {
        return Some((a, "combo_sneak"));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Agent, CardDefinitionBuilder, CardId, CardType, finishers::tests::test_model,
        interaction::Lists,
    };
    use ironsmith::{
        decision::DecisionMaker,
        decisions::context::{BooleanContext, SelectableObject},
    };

    fn setup() -> (GameState, PlayerId) {
        (
            GameState::new(vec!["a".into(), "b".into()], 20),
            PlayerId::from_index(0),
        )
    }
    fn add(g: &mut GameState, p: PlayerId, label: &str, zone: Zone) -> ObjectId {
        let d = match label {
            "Body" => crate::curriculum::creature(label, (8, 8))
                .mana_cost(crate::curriculum::mana(8))
                .build(),
            "Island" | "Ancient Tomb" | "City of Traitors" | "Mountain" => {
                CardDefinitionBuilder::new(CardId::new(), label)
                    .card_types(vec![CardType::Land])
                    .build()
            }
            _ => CardDefinitionBuilder::new(CardId::new(), label)
                .card_types(vec![CardType::Sorcery])
                .mana_cost(crate::curriculum::mana(3))
                .build(),
        };
        g.create_object_from_definition(&d, p, zone)
    }
    fn menu(g: &GameState, p: PlayerId, src: ObjectId, ids: &[ObjectId]) -> SelectObjectsContext {
        SelectObjectsContext::new(
            p,
            Some(src),
            "choose",
            ids.iter()
                .map(|&id| SelectableObject::new(id, g.object(id).unwrap().name.to_string()))
                .collect(),
            2,
            Some(2),
        )
    }

    #[test]
    fn complete_plan_adds_mulligans_without_changing_earlier_modes() {
        let full = Plan::parse(Some(&serde_json::json!("complete-v1"))).unwrap();
        assert!(full == Plan::Complete && full.opening() && full.select());
        assert!(Plan::Line.select() && !Plan::Line.opening());
        assert!(Plan::Both.select() && Plan::Both.opening());
        assert!(!Plan::Off.select() && !Plan::Off.opening());
        assert!(Plan::parse(Some(&serde_json::json!("complete"))).is_err());
    }

    #[test]
    fn brainstorm_keeps_a_complete_line_and_london_bottom_protects_it() {
        let (mut g, p) = setup();
        let src = add(&mut g, p, "Brainstorm", Zone::Stack);
        let ids = [
            SHOW,
            "Body",
            "Island",
            "Ancient Tomb",
            "Blank",
            "Blank",
            "Ponder",
        ]
        .map(|s| add(&mut g, p, s, Zone::Hand));
        let c = menu(&g, p, src, &ids);
        assert!(!redraw(&g, p));
        assert_eq!(bottom(&g, p, 2).unwrap(), ids[4..6]);
        assert_eq!(select(&g, &c).unwrap().0, ids[4..6]);
    }

    #[test]
    fn stock_up_uses_offered_pairs_and_ignores_unknowns() {
        let (mut g, p) = setup();
        let src = add(&mut g, p, "Stock Up", Zone::Stack);
        for name in ["Island", "Ancient Tomb"] {
            add(&mut g, p, name, Zone::Battlefield);
        }
        let ids = ["Ponder", SHOW, "Force of Will", "Body", "Blank"]
            .map(|name| add(&mut g, p, name, Zone::Library));
        let mut c = menu(&g, p, src, &ids);
        assert_eq!(select(&g, &c).unwrap().0, [ids[1], ids[3]]);
        let mut other = g.clone();
        add(&mut other, PlayerId::from_index(1), SHOW, Zone::Hand);
        add(&mut other, p, "Body", Zone::Library);
        assert_eq!(select(&g, &c), select(&other, &c));
        c.candidates[1].legal = false;
        assert!(!select(&g, &c).unwrap().0.contains(&ids[1]));
        c.candidates[3].name = "Unknown".into();
        assert!(select(&g, &c).is_none());
    }

    #[test]
    fn ponder_uses_the_exposed_menu_and_its_own_shuffle_prompt() {
        let (mut g, p) = setup();
        let src = add(&mut g, p, "Ponder", Zone::Stack);
        for s in ["Body", "Island", "Ancient Tomb"] {
            add(&mut g, p, s, Zone::Hand);
        }
        let items =
            ["Blank", SHOW, "Stock Up"].map(|s| (add(&mut g, p, s, Zone::Library), s.to_string()));
        let c = OrderContext::new(p, Some(src), "Reorder top of library", items.to_vec())
            .with_private_options(true);
        assert_eq!(order(&g, &c).unwrap().0[0], items[1].0);
        assert!(!order(&g, &c).unwrap().1);
        let list = [SHOW, SHOW, SHOW, SNEAK].map(|s| {
            CardDefinitionBuilder::new(CardId::new(), s)
                .card_types(vec![CardType::Sorcery])
                .build()
        });
        let policy = test_model("combo", "line-v1");
        let mut a = Agent::new([Seat::Network(&policy); 2], 100, false);
        a.lists = Lists::new([&list, &[]]);
        assert!(active(&a, p));
        assert!(!active(&a, PlayerId::from_index(1)));
        assert_eq!(a.decide_order(&g, &c)[0], items[1].0);
        let b = BooleanContext::new(p, Some(src), "Shuffle your library");
        assert!(!a.decide_boolean(&g, &b));
        assert_eq!(a.events[0]["combo_shuffle"], 1);
        a.decide_boolean(&g, &b);
        assert_eq!(a.events[0]["combo_shuffle"], 1);
        let mut concealed = c.clone();
        concealed.items[1].1 = "Unknown".into();
        assert!(order(&g, &concealed).is_none());
    }

    #[test]
    fn mana_plan_advances_the_cast_and_keeps_alternative_prices() {
        let (mut g, p) = setup();
        g.turn.phase = Phase::FirstMain;
        let spell_id = add(&mut g, p, SHOW, Zone::Hand);
        add(&mut g, p, "Body", Zone::Hand);
        add(&mut g, p, "Island", Zone::Battlefield);
        let land = add(&mut g, p, "Island", Zone::Hand);
        let sol = add(&mut g, p, "Ancient Tomb", Zone::Hand);
        let cast = |casting_method| LegalAction::CastSpell {
            spell_id,
            from_zone: Zone::Hand,
            casting_method,
        };
        let actions = [
            cast(CastingMethod::Normal),
            LegalAction::PlayLand { land_id: land },
            LegalAction::PlayLand { land_id: sol },
        ];
        assert!(defer(&g, p, &actions[0]));
        assert!(!defer(&g, p, &cast(CastingMethod::Alternative(0))));
        assert_eq!(develop(&g, p, actions.iter()).unwrap().0, &actions[2]);
        g.move_object_by_game_rule(sol, Zone::Battlefield).unwrap();
        assert!(!defer(&g, p, &actions[0]));
        assert!(develop(&g, p, actions[..2].iter()).is_none());
    }
}
