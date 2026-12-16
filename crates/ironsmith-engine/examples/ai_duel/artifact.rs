//! Development plans for artifact decks. Only the starting list, the
//! pilot's known hand, public resources and offered actions are inputs.
use crate::{CardType, GameState, PlayerId, Seat, interaction::List};
use ironsmith::ObjectId;

const EMISSARY: &str = "Pinnacle Emissary";
const CANNONEER: &str = "Kappa Cannoneer";
const EMRY: &str = "Emry, Lurker of the Loch";
const OPAL: &str = "Mox Opal";
const FACTORY: &str = "Weapons Manufacturing";
const FAMILIAR: &str = "Refurbished Familiar";
const FOUNTAIN: &str = "Blood Fountain";
const DRAW: &str = "Thoughtcast";
const MONITOR: &str = "Utrom Monitor";
const ENFORCER: &str = "Myr Enforcer";
const BAUBLE: &str = "Mishra's Bauble";

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Plan {
    #[default]
    Off,
    Open,
    Sequence,
    Both,
    Price,
    Selective,
}
impl Plan {
    pub fn parse(v: Option<&serde_json::Value>) -> Result<Self, String> {
        match v {
            None => Ok(Self::Off),
            Some(s) if s == "open-v1" => Ok(Self::Open),
            Some(s) if s == "sequence-v1" => Ok(Self::Sequence),
            Some(s) if s == "both-v1" => Ok(Self::Both),
            Some(s) if s == "price-v1" => Ok(Self::Price),
            Some(s) if s == "selective-v1" => Ok(Self::Selective),
            _ => Err("unknown artifact policy".into()),
        }
    }
    pub fn opening(self) -> bool {
        matches!(
            self,
            Self::Open | Self::Both | Self::Price | Self::Selective
        )
    }
    pub fn reserve(self) -> bool {
        matches!(self, Self::Price | Self::Selective)
    }
    pub fn sequence(self) -> bool {
        matches!(self, Self::Sequence | Self::Both)
    }
}
pub fn supported(list: &List) -> bool {
    let count = |n: &str| list.get(n).copied().unwrap_or(0);
    list.values().sum::<usize>() == 60
        && ((count(EMISSARY) >= 3 && count(OPAL) >= 3)
            || (count(DRAW) >= 2 && count(ENFORCER) + count(FAMILIAR) >= 4))
}
pub fn plan(policy: Seat<'_>, list: &List) -> Plan {
    match policy {
        Seat::Network(m) if m.artifact != Plan::Off && supported(list) => m.artifact,
        _ => Plan::Off,
    }
}
fn visible(g: &GameState, id: ObjectId) -> Option<&ironsmith::Object> {
    if g.is_face_down(id) {
        return None;
    }
    g.object(id)
}
fn artifact(o: &ironsmith::Object) -> bool {
    o.card_types.contains(&CardType::Artifact)
}
fn cost(o: &ironsmith::Object) -> usize {
    o.mana_cost.as_ref().map_or(99, |m| m.mana_value() as usize)
}
const BLUE: u8 = 2;
const BLACK: u8 = 4;
const RED: u8 = 8;
fn colors(o: &ironsmith::Object) -> u8 {
    match o.name.as_str() {
        "Island" | "Seat of the Synod" => BLUE,
        "Swamp" | "Vault of Whispers" => BLACK,
        "Mountain" | "Great Furnace" => RED,
        "Fiery Islet" | "Shivan Reef" | "Steam Vents" | "Spirebluff Canal"
        | "Silverbluff Bridge" => BLUE | RED,
        "Drossforge Bridge" => RED | BLACK,
        "Mistvault Bridge" | "Contaminated Aquifer" => BLUE | BLACK,
        "Goldmire Bridge" => 1 | BLACK,
        "Razortide Bridge" | "Idyllic Beachfront" => 1 | BLUE,
        "Urza's Saga" => 0,
        _ => {
            let f = crate::cards::features(o);
            ["White", "Blue", "Black", "Red", "Green"]
                .iter()
                .enumerate()
                .fold(0, |m, (i, c)| {
                    if f.contains_key(&format!("intrinsic.output.{c}"))
                        || f.contains_key(&format!("activated.output.{c}"))
                    {
                        m | (1 << i)
                    } else {
                        m
                    }
                })
        }
    }
}
/// Rescue a narrow class of one-land sevens the ordinary curve checks
/// underrate. Price the visible artifacts across two untap steps without
/// assuming a second land or counting an inactive Mox as a source.
pub fn develops(g: &GameState, p: PlayerId) -> bool {
    let ids = &g.players[p.index()].hand;
    if ids.len() != 7 {
        return false;
    }
    let hand = ids
        .iter()
        .filter_map(|&id| visible(g, id))
        .collect::<Vec<_>>();
    if hand.len() != 7 {
        return false;
    }
    let mut lands = hand.iter().filter(|o| o.is_land());
    let Some(land) = lands.next() else {
        return false;
    };
    if lands.next().is_some() {
        return false;
    }
    let has = |n: &str| hand.iter().any(|o| o.name.as_str() == n);
    let free = hand
        .iter()
        .filter(|o| artifact(o) && !o.is_land() && cost(o) == 0 && o.name.as_str() != OPAL)
        .count()
        + usize::from(has(OPAL));
    let table = free + usize::from(artifact(land));
    let opal = has(OPAL) && table >= 3;
    let channels = if opal { 31 } else { colors(land) };
    let mana = 1 + usize::from(opal);
    let blue = channels & BLUE != 0;
    let red = channels & RED != 0;
    let black = channels & BLACK != 0;
    let warp = has(EMISSARY) && (blue || red) && free >= 2;
    let emry = has(EMRY) && blue && table + mana >= 3;
    let factory = has(FACTORY) && red && ((opal && free >= 4) || (free >= 2 && has(BAUBLE)));
    // Fountain leaves two artifacts for next turn. A tapped bridge cannot
    // pay for the Fountain on turn one. Do not consume its own mana twice.
    let fountain = has(FOUNTAIN) && black && !land.name.as_str().ends_with(" Bridge");
    let future = table + if fountain { 2 } else { 0 };
    let reduced = (has(FAMILIAR) && black && future + mana >= 4)
        || ((has(DRAW) || has(MONITOR)) && blue && future + mana >= 5)
        || (has(ENFORCER) && future + mana >= 7);
    // An untapped nonland artifact can help improvise. Never count the
    // same Opal or artifact land as both a mana and an improvise payment.
    let kappa = has(CANNONEER) && blue && free + 1 >= 6;
    warp || emry || factory || reduced || kappa
}

use crate::Zone;
use ironsmith::{
    AlternativeCastingMethod, CastingMethod, decision::LegalAction, game_state::Phase,
};

#[derive(Clone, Default)]
struct Table {
    mana: Vec<u8>,
    artifacts: usize,
    spare: usize,
    opal: bool,
    ready: bool,
    land: bool,
    drones: i32,
    factory: i32,
    turtles: i32,
    emry: bool,
}
impl Table {
    fn observe(g: &GameState, p: PlayerId) -> Self {
        let mut t = Self::default();
        let pool = &g.players[p.index()].mana_pool;
        for (n, mask) in [
            (pool.white, 1),
            (pool.blue, BLUE),
            (pool.black, BLACK),
            (pool.red, RED),
            (pool.green, 16),
        ] {
            t.mana.extend(std::iter::repeat_n(mask, n as usize));
        }
        t.mana.resize(pool.total() as usize, 0);
        for &id in &g.battlefield {
            let Some(o) = visible(g, id) else { continue };
            if g.controller_of(o) != p {
                continue;
            }
            let up = !g.is_tapped(id);
            if artifact(o) {
                t.artifacts += 1;
                if up && !o.is_land() && o.name.as_str() != OPAL {
                    t.spare += 1;
                }
            }
            if o.is_land() && up {
                t.mana.push(colors(o));
            }
            match o.name.as_str() {
                OPAL => {
                    t.opal = true;
                    t.ready = up;
                }
                EMISSARY => t.drones += 1,
                FACTORY => t.factory += 1,
                CANNONEER => t.turtles += 1,
                EMRY => t.emry = true,
                _ => {}
            }
        }
        t
    }
    fn discount(&self, name: &str) -> usize {
        match name {
            CANNONEER => self.spare.min(5),
            EMRY => self.artifacts.min(2),
            FAMILIAR => self.artifacts.min(3),
            ENFORCER => self.artifacts.min(7),
            DRAW | MONITOR | "Frogmite" => self.artifacts.min(4),
            _ => 0,
        }
    }
    fn pay(&mut self, pips: &[u8], total: usize) -> bool {
        let metalcraft = self.ready && self.artifacts >= 3;
        if self.mana.len() + usize::from(metalcraft) < total {
            return false;
        }
        for &mask in pips {
            if let Some((i, _)) = self
                .mana
                .iter()
                .enumerate()
                .filter(|(_, s)| **s & mask != 0)
                .min_by_key(|(_, s)| s.count_ones())
            {
                self.mana.swap_remove(i);
            } else if self.ready && metalcraft {
                self.ready = false;
            } else {
                return false;
            }
        }
        for _ in pips.len()..total {
            if let Some((i, _)) = self
                .mana
                .iter()
                .enumerate()
                .min_by_key(|(_, s)| s.count_ones())
            {
                self.mana.swap_remove(i);
            } else if self.ready && metalcraft {
                self.ready = false;
            } else {
                return false;
            }
        }
        true
    }
}

#[derive(Clone, Copy)]
struct Step<'a> {
    name: &'a str,
    id: ObjectId,
    artifact: bool,
    land: bool,
    warp: bool,
    price: usize,
    source: u8,
}
impl<'a> Step<'a> {
    fn new(g: &'a GameState, id: ObjectId, warp: bool) -> Option<Self> {
        let o = visible(g, id)?;
        let name = o.name.as_str();
        let land = o.is_land();
        let price = cost(o);
        let artifact = artifact(o);
        if !land
            && !(artifact && price == 0)
            && !matches!(
                name,
                EMISSARY
                    | FACTORY
                    | CANNONEER
                    | EMRY
                    | FAMILIAR
                    | MONITOR
                    | DRAW
                    | ENFORCER
                    | FOUNTAIN
                    | "Frogmite"
                    | "Baleful Strix"
                    | "Giant's Boulder"
                    | "Ichor Wellspring"
                    | "Lembas"
                    | "Nihil Spellbomb"
                    | "Soul-Guide Lantern"
                    | "Cryogen Relic"
                    | "Shadowspear"
                    | "Skateboard"
                    | "Experimental Synthesizer"
                    | "Cranial Plating"
                    | "Arcbound Ravager"
            )
        {
            return None;
        }
        Some(Self {
            name,
            id,
            artifact,
            land,
            warp,
            price,
            source: if land { colors(o) } else { 0 },
        })
    }
    fn advance(&self, t: &mut Table) -> Option<i32> {
        let n = self.name;
        if self.land {
            if t.land {
                return None;
            }
            t.land = true;
            let slow = n.ends_with(" Bridge")
                || matches!(
                    n,
                    "Contaminated Aquifer" | "Bojuka Bog" | "Idyllic Beachfront" | "Lonely Arroyo"
                );
            if !slow {
                t.mana.push(self.source);
            }
            if self.artifact {
                t.artifacts += 1;
            }
            return Some(
                30 + if slow { 2 } else { 0 }
                    + if self.artifact { 4 } else { 0 }
                    + if n == "Urza's Saga" { 3 } else { 0 },
            );
        }
        if (n == OPAL && t.opal) || (n == EMRY && t.emry) {
            return None;
        }
        let pips: &[u8] = match n {
            EMISSARY if self.warp => &[RED | BLUE],
            EMISSARY => &[BLUE, RED],
            EMRY | CANNONEER | DRAW | MONITOR | "Cryogen Relic" => &[BLUE],
            "Baleful Strix" => &[BLUE, BLACK],
            FACTORY | "Experimental Synthesizer" => &[RED],
            FAMILIAR | FOUNTAIN => &[BLACK],
            _ => &[],
        };
        let discount = t.discount(n);
        let total = if self.warp {
            1
        } else {
            self.price.saturating_sub(discount).max(pips.len())
        };
        if !t.pay(pips, total) {
            return None;
        }
        if n == CANNONEER {
            t.spare -= discount;
        }
        let mut score = match n {
            CANNONEER => 96,
            EMISSARY if self.warp => -5,
            EMISSARY => 48,
            FACTORY => 28,
            EMRY => 35,
            DRAW => 45,
            FAMILIAR => 54,
            MONITOR => 53,
            ENFORCER => 51,
            "Baleful Strix" => 46,
            "Frogmite" => 26,
            "Arcbound Ravager" | "Cranial Plating" => 28,
            "Cryogen Relic" | "Ichor Wellspring" | "Lembas" => 21,
            FOUNTAIN => 22,
            OPAL | BAUBLE => 10,
            _ => 6,
        };
        if self.artifact {
            let additions = 1 + t.drones + t.factory + i32::from(n == FOUNTAIN);
            score += t.drones * 24 + t.factory * 13 + t.turtles * additions * 10;
            t.artifacts += additions as usize;
            t.spare += additions as usize - usize::from(n == OPAL);
        }
        match n {
            OPAL => {
                t.opal = true;
                t.ready = true;
            }
            EMISSARY => t.drones += 1,
            FACTORY => t.factory += 1,
            CANNONEER => t.turtles += 1,
            EMRY => t.emry = true,
            _ => {}
        }
        Some(score)
    }
    fn offered(&self, a: &LegalAction, g: &GameState) -> bool {
        match a {
            LegalAction::PlayLand { land_id } => self.land && *land_id == self.id,
            LegalAction::CastSpell {
                spell_id,
                from_zone: Zone::Hand,
                casting_method,
            } if *spell_id == self.id && !self.land => match casting_method {
                CastingMethod::Normal => !self.warp,
                CastingMethod::Alternative(k) if self.warp => g
                    .object(self.id)
                    .and_then(|o| o.alternative_casts.get(*k))
                    .is_some_and(|m| matches!(m, AlternativeCastingMethod::Warp { .. })),
                _ => false,
            },
            _ => false,
        }
    }
}

pub fn priority<'a>(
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
    let hand = &g.players[p.index()].hand;
    if hand.len() > 16 {
        return None;
    }
    let mut steps = Vec::new();
    for &id in hand {
        if let Some(s) = Step::new(g, id, false) {
            steps.push(s);
            if s.name == EMISSARY
                && g.object(id)?
                    .alternative_casts
                    .iter()
                    .any(|x| matches!(x, AlternativeCastingMethod::Warp { .. }))
            {
                steps.push(Step { warp: true, ..s });
            }
        }
    }
    let roots = steps
        .iter()
        .map(|s| actions.clone().find(|a| s.offered(a, g)))
        .collect::<Vec<_>>();
    if roots.iter().all(Option::is_none) {
        return None;
    }
    // Only the first action is executed. Future actions are estimates of
    // development after resolution. Rebuild the tree on every actual menu.
    let mut beam = vec![(0i32, 0u32, 0usize, Table::observe(g, p))];
    let mut best = (0, 0);
    let masks = steps
        .iter()
        .map(|s| {
            steps
                .iter()
                .enumerate()
                .filter(|(_, x)| s.id == x.id)
                .fold(0u32, |bits, (j, _)| bits | (1 << j))
        })
        .collect::<Vec<_>>();
    for depth in 0..5 {
        let mut next = vec![];
        for (score, used, first, table) in &beam {
            for (i, s) in steps.iter().enumerate() {
                if used & (1 << i) != 0 || (depth == 0 && roots[i].is_none()) {
                    continue;
                }
                let mut t = table.clone();
                if let Some(v) = s.advance(&mut t) {
                    let total = score + v * (12 - depth);
                    let root = if depth == 0 { i } else { *first };
                    if total > best.0 {
                        best = (total, root);
                    }
                    next.push((total, used | masks[i], root, t));
                }
            }
        }
        if next.is_empty() {
            break;
        }
        next.sort_by_key(|s| std::cmp::Reverse(s.0));
        next.truncate(16);
        beam = next;
    }
    if best.0 <= 0 {
        return None;
    }
    let s = steps[best.1];
    let tag = if s.land {
        "artifact_land"
    } else if s.warp {
        "artifact_warp"
    } else if matches!(
        s.name,
        CANNONEER | EMRY | MONITOR | DRAW | ENFORCER | FAMILIAR | "Frogmite"
    ) {
        "artifact_payoff"
    } else {
        "artifact_setup"
    };
    Some((roots[best.1]?, tag))
}

// Do not let an unaffordable normal announcement consume an attempt
// before this turn's artifact deployment. Leave alternate methods,
// additional zones and engine-proven prices alone.
pub struct Reserve(Table);
impl Reserve {
    pub fn new(g: &GameState, p: PlayerId) -> Self {
        Self(Table::observe(g, p))
    }
    pub fn hold(&self, g: &GameState, p: PlayerId, a: &LegalAction) -> bool {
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
        let Some(o) = visible(g, *spell_id) else {
            return false;
        };
        if !matches!(
            o.name.as_str(),
            CANNONEER
                | EMRY
                | EMISSARY
                | FACTORY
                | ENFORCER
                | DRAW
                | FAMILIAR
                | MONITOR
                | "Salvage Titan"
                | "Frogmite"
        ) {
            return false;
        }
        let t = &self.0;
        let available = t.mana.len() + usize::from(t.ready && t.artifacts >= 3);
        available + t.discount(o.name.as_str()) < cost(o)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Subtype,
        finishers::tests::{compile, land, puzzle},
    };

    #[test]
    fn only_recognized_complete_lists_enable_the_plan() {
        let mut list = List::from([
            (DRAW.to_owned(), 2),
            (ENFORCER.to_owned(), 4),
            ("Island".to_owned(), 54),
        ]);
        assert!(supported(&list));
        *list.get_mut(DRAW).unwrap() -= 1;
        assert!(!supported(&list));
        *list.get_mut("Island").unwrap() += 1;
        assert!(!supported(&list));
        assert!(Plan::parse(None).unwrap() == Plan::Off);
        assert!(Plan::parse(Some(&serde_json::json!("typo"))).is_err());
    }

    #[test]
    fn opal_only_contributes_once_after_metalcraft() {
        let mut t = Table {
            ready: true,
            opal: true,
            artifacts: 2,
            spare: 2,
            ..Default::default()
        };
        assert!(!t.pay(&[BLUE], 1));
        t.artifacts += 1;
        assert!(t.pay(&[BLUE], 1));
        assert!(!t.pay(&[BLACK], 1));
        assert_eq!(t.discount(CANNONEER), 2);
        assert_eq!(t.discount(EMRY), 2);
        assert_eq!(t.discount(DRAW), 3);
    }

    #[test]
    fn one_land_hand_needs_matching_color_and_discount() {
        let p = PlayerId::from_index(0);
        let free = compile(BAUBLE, "Mana cost: {0}\nType: Artifact");
        let draw = compile(DRAW, "Mana cost: {4}{U}\nType: Sorcery\nDraw two cards.");
        let mut h = vec![free; 4];
        h.extend([draw.clone(), draw.clone(), land("Island", Subtype::Island)]);
        let (mut game, _) = puzzle(&h, &[], &[]);
        assert!(develops(&game, p));
        game.create_object_from_definition(&draw, PlayerId::from_index(1), Zone::Hand);
        assert!(develops(&game, p));
        h[6] = land("Forest", Subtype::Forest);
        assert!(!develops(&puzzle(&h, &[], &[]).0, p));
        h[6] = land("Island", Subtype::Island);
        h[0] = draw;
        assert!(!develops(&puzzle(&h, &[], &[]).0, p));
        h.pop();
        assert!(!develops(&puzzle(&h, &[], &[]).0, p));
    }

    #[test]
    fn never_substitutes_unoffered_actions_or_reserves_alternative_costs() {
        let p = PlayerId::from_index(0);
        let cards = [
            land("Island", Subtype::Island),
            compile(DRAW, "Mana cost: {4}{U}\nType: Sorcery\nDraw two cards."),
        ];
        let (mut g, _) = puzzle(&cards, &[], &[]);
        g.turn.phase = Phase::FirstMain;
        g.turn.active_player = p;
        let id = g.players[p.index()].hand[1];
        let cast = |casting_method| LegalAction::CastSpell {
            spell_id: id,
            from_zone: Zone::Hand,
            casting_method,
        };
        let r = Reserve::new(&g, p);
        assert!(r.hold(&g, p, &cast(CastingMethod::Normal)));
        assert!(!r.hold(&g, p, &cast(CastingMethod::Alternative(0))));
        let menu = [
            cast(CastingMethod::Normal),
            LegalAction::PlayLand {
                land_id: g.players[p.index()].hand[0],
            },
        ];
        assert!(priority(&g, p, menu[..1].iter()).is_none());
        let (action, tag) = priority(&g, p, menu.iter()).unwrap();
        assert_eq!(tag, "artifact_land");
        assert!(std::ptr::eq(action, &menu[1]));
    }
}
