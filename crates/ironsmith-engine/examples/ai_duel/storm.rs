//! Experimental red ritual policies. Decisions are restricted to the actor's
//! hand, legal actions, public information and the two open starting lists.
use crate::{Agent, GameState, PlayerId, Seat, Zone};
use ironsmith::{ObjectId, color::Color, decisions::context::ColorsContext};
const SEIZE: &str = "Seize the Storm";
const SONG: &str = "Seething Song";
const RITUAL: &str = "Desperate Ritual";
const HASTE: &str = "First Day of Class";
const MORPH: &str = "Manamorphose";
const GOBLIN: &str = "Goblin Anarchomancer";
const FAMILIAR: &str = "Thornscape Familiar";
const GLIMPSE: &str = "Glimpse the Impossible";
const CROSS: &str = "Crossover Collaboration";
const IMPULSE: &str = "Reckless Impulse";
const RESOLVE: &str = "Wrenn's Resolve";
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Plan {
    Off,
    Colors,
    Chain,
    Surge,
    Reserve,
}
impl Plan {
    pub fn parse(v: Option<&serde_json::Value>) -> Result<Self, String> {
        match v {
            None => Ok(Self::Off),
            Some(v) if v == "colors-v1" => Ok(Self::Colors),
            Some(v) if v == "chain-v1" => Ok(Self::Chain),
            Some(v) if v == "surge-v1" => Ok(Self::Surge),
            Some(v) if v == "reserve-v1" => Ok(Self::Reserve),
            _ => Err("unknown storm policy".into()),
        }
    }
}
fn shell(a: &Agent<'_>, p: PlayerId) -> bool {
    let d = &a.lists.starting()[p.index()];
    [SEIZE, SONG, MORPH].iter().all(|n| d.contains_key(*n))
}
pub fn plan(a: &Agent<'_>, p: PlayerId) -> Plan {
    match a.seats[p.index()] {
        Seat::Network(m) if m.storm != Plan::Off && shell(a, p) => m.storm,
        _ => Plan::Off,
    }
}
fn name(g: &GameState, id: ObjectId) -> Option<&str> {
    if g.is_face_down(id) {
        return None;
    }
    Some(g.object(id)?.name.as_str())
}
pub fn colors(g: &GameState, c: &ColorsContext) -> Option<Vec<Color>> {
    let id = c.source?;
    if c.count != 2
        || c.distinct_colors
        || !g.object(id).is_some_and(|o| {
            o.owner == c.player && matches!(o.zone, Zone::Stack | Zone::Graveyard | Zone::Exile)
        })
        || name(g, id) != Some(MORPH)
    {
        return None;
    }
    let has = |color| {
        c.available_colors
            .as_ref()
            .is_none_or(|v| v.contains(&color))
    };
    if !has(Color::Red) {
        return None;
    }
    let green = !c.same_color
        && has(Color::Green)
        && g.players[c.player.index()]
            .hand
            .iter()
            .any(|&v| matches!(name(g, v), Some(GOBLIN | FAMILIAR)));
    Some(vec![
        Color::Red,
        if green { Color::Green } else { Color::Red },
    ])
}
pub fn observe(a: &mut Agent<'_>, g: &GameState) {
    if !a.prompts.trace {
        return;
    }
    for s in 0..2 {
        let p = PlayerId::from_index(s as u8);
        if !shell(a, p) {
            continue;
        }
        let Ok(casts) = g
            .turn_store
            .turn_history
            .checked_spell_cast_history(&[p], None)
        else {
            a.events[s].insert("missing_cast_history", 1);
            continue;
        };
        let mut first = false;
        let ev = &mut a.events[s];
        let mut n = 0;
        for (_, o) in casts {
            if o.face_down {
                continue;
            }
            n += 1;
            let key = match o.name.as_str() {
                SEIZE => {
                    if first {
                        ev.insert("ruby_haste_pair", 1);
                    }
                    ev.entry("ruby_first_token_spell")
                        .or_insert(u64::from(g.turn.turn_number).div_ceil(2));
                    "ruby_seize"
                }
                HASTE => {
                    first = true;
                    "ruby_class"
                }
                SONG => "ruby_song",
                RITUAL => "ruby_ritual",
                MORPH => "ruby_morph",
                GOBLIN => "ruby_goblin",
                FAMILIAR => "ruby_familiar",
                GLIMPSE => "ruby_glimpse",
                CROSS => "ruby_cross",
                IMPULSE => "ruby_impulse",
                RESOLVE => "ruby_resolve",
                _ => continue,
            };
            ev.insert(key, 1);
        }
        let peak = ev.entry("ruby_peak").or_default();
        *peak = (*peak).max(n);
        if g.battlefield.iter().any(|&id| {
            g.object(id).is_some_and(|o| g.controller_of(o) == p)
                && name(g, id) == Some("Elemental Token")
        }) {
            ev.insert("ruby_elemental", 1);
        }
    }
}

use ironsmith::{decision::LegalAction, game_state::Phase};
pub fn hold(g: &GameState, p: PlayerId, act: &LegalAction) -> bool {
    let LegalAction::CastSpell { spell_id, .. } = *act else {
        return false;
    };
    let main = g.stack.is_empty()
        && g.turn.active_player == p
        && matches!(g.turn.phase, Phase::FirstMain | Phase::NextMain);
    match name(g, spell_id) {
        Some(HASTE) => !main || g.turn.phase != Phase::FirstMain,
        Some(
            SONG | RITUAL | MORPH | CROSS | "Laughing Mad" | "Big Score" | "Electric Revelation",
        ) => !main,
        _ => false,
    }
}

// Estimate only from visible resources. The offered actions and the engine's
// actual mana payment remain authoritative, e.g. for restricted mana.
#[derive(Default)]
struct Board {
    mana: u64,
    red: u64,
    green: u64,
    discounts: u64,
    fuel: u64,
}
impl Board {
    fn read(g: &GameState, p: PlayerId) -> Self {
        let pl = &g.players[p.index()];
        let mut b = Self {
            mana: pl.mana_pool.total() as u64,
            red: pl.mana_pool.red,
            green: pl.mana_pool.green,
            ..Self::default()
        };
        for &id in &g.battlefield {
            if !g.object(id).is_some_and(|o| g.controller_of(o) == p) || g.is_face_down(id) {
                continue;
            }
            let n = name(g, id);
            if matches!(n, Some(GOBLIN | FAMILIAR)) {
                b.discounts += 1
            }
            if g.is_tapped(id) {
                continue;
            }
            let (r, u, c) = match n {
                Some("Mountain" | "Geothermal Crevice") => (1, 0, 0),
                Some("Sandstone Needle") => (2, 0, 0),
                Some("Hickory Woodlot") => (0, 2, 0),
                Some("Gruul Turf") => (1, 1, 0),
                Some("Treasure Token") => (1, 0, 0),
                Some("Eldrazi Spawn Token") => (0, 0, 1),
                _ => continue,
            };
            b.mana += r + u + c;
            b.red += r;
            b.green += u;
        }
        b.fuel = pl
            .graveyard
            .iter()
            .filter(|&&id| {
                !g.is_face_down(id)
                    && g.object(id).is_some_and(|o| {
                        o.card_types.iter().any(|k| {
                            matches!(k, crate::CardType::Instant | crate::CardType::Sorcery)
                        })
                    })
            })
            .count() as u64;
        b
    }
    fn cost(&self, printed: u64) -> u64 {
        printed.saturating_sub(self.discounts).max(1)
    }
}
pub fn line<'a>(
    g: &GameState,
    p: PlayerId,
    actions: impl Iterator<Item = &'a LegalAction>,
) -> Option<(&'a LegalAction, &'static str)> {
    if !g.stack.is_empty()
        || g.turn.active_player != p
        || !matches!(g.turn.phase, Phase::FirstMain | Phase::NextMain)
    {
        return None;
    }
    let b = Board::read(g, p);
    let mut lands = Vec::new();
    let mut spells = Vec::new();
    for act in actions {
        match *act {
            LegalAction::PlayLand { land_id } => {
                if let Some(n) = name(g, land_id) {
                    lands.push((n, act))
                }
            }
            LegalAction::CastSpell {
                spell_id,
                from_zone,
                ..
            } => {
                if let Some(n) = name(g, spell_id) {
                    spells.push((n, from_zone, act))
                }
            }
            _ => {}
        }
    }
    let find = |wanted: &str| {
        spells
            .iter()
            .filter(|(n, _, _)| *n == wanted)
            .max_by_key(|(_, zone, _)| match zone {
                Zone::Exile => 3,
                Zone::Hand => 2,
                _ => 1,
            })
            .map(|&(_, zone, a)| (zone, a))
    };
    let reducer = find(GOBLIN).is_some() || find(FAMILIAR).is_some();
    if let Some(&(_, a)) = lands.iter().max_by_key(|&&(n, _)| match n {
        "Hickory Woodlot" if b.green == 0 && b.red > 0 && reducer => 10,
        "Mountain" if b.mana >= 1 && b.red == 0 => 9,
        "Sandstone Needle" => 8,
        "Geothermal Crevice" => 6,
        "Mountain" => 5,
        "Hickory Woodlot" => 4,
        "Gruul Turf" => 1,
        _ => 0,
    }) {
        return Some((a, "ruby_land"));
    }
    let pick = |n: &str| find(n).map(|(_, a)| a);
    if b.green > 0 && b.mana >= 2 && b.discounts < 2 {
        if b.red > 0
            && let Some(a) = pick(GOBLIN)
        {
            return Some((a, "ruby_discount"));
        }
        if let Some(a) = pick(FAMILIAR) {
            return Some((a, "ruby_discount"));
        }
    }
    if b.mana >= b.cost(2)
        && b.red + b.green > 0
        && g.players[p.index()].library.len() > 2
        && let Some(a) = pick(MORPH)
    {
        return Some((a, "ruby_filter"));
    }
    if b.red == 0 {
        return None;
    }
    let payoff = find(SEIZE);
    let cost = b.cost(if matches!(payoff, Some((Zone::Graveyard, _))) {
        7
    } else {
        5
    });
    let first = g.turn.phase == Phase::FirstMain;
    let want_haste = first && pick(HASTE).is_some() && payoff.is_some();
    let draw = [
        GLIMPSE,
        IMPULSE,
        RESOLVE,
        CROSS,
        "Big Score",
        "Laughing Mad",
        "Electric Revelation",
        "Highway Robbery",
        "Pirate's Pillage",
        "Twinned Vision",
    ]
    .into_iter()
    .find_map(|n| find(n).map(|(z, a)| (n, z, a)));
    let spend = cost + if want_haste { b.cost(2) } else { 0 };
    if (draw.is_some() || payoff.is_some() && b.mana < spend + cost) && b.mana < 15 {
        for (n, m) in [(SONG, 3), (RITUAL, 2)] {
            if b.mana >= b.cost(m)
                && let Some(a) = pick(n)
            {
                return Some((a, "ruby_boost"));
            }
        }
    }
    if let Some((_, a)) = payoff
        && b.mana >= cost
        && b.fuel >= 2
    {
        if want_haste
            && b.red >= 2
            && b.mana >= spend
            && let Some(act) = pick(HASTE)
        {
            return Some((act, "ruby_haste"));
        }
        return Some((a, "ruby_payoff"));
    }
    if let Some((_, _, a)) = draw
        && g.players[p.index()].library.len() > 3
    {
        return Some((a, "ruby_dig"));
    }
    None
}

// Keep the payoff, one haste enabler and recurring mana sources in hand.
// Rank only a mandatory, single discard from the actor's own hand.
pub fn discard(
    g: &GameState,
    c: &ironsmith::decisions::context::SelectObjectsContext,
) -> Option<ObjectId> {
    if c.min != 1
        || c.max != Some(1)
        || c.aggregate_constraint.is_some()
        || !c.description.to_ascii_lowercase().contains("discard")
    {
        return None;
    }
    let p = c.player;
    let hand = &g.players[p.index()].hand;
    let b = Board::read(g, p);
    let lands = hand
        .iter()
        .filter(|&&id| g.object(id).is_some_and(|o| o.is_land()))
        .count();
    let field = g
        .battlefield
        .iter()
        .filter(|&&id| {
            !g.is_face_down(id)
                && g.object(id)
                    .is_some_and(|o| o.is_land() && g.controller_of(o) == p)
        })
        .count();
    let mut options = vec![];
    for v in c.candidates.iter().filter(|v| v.legal) {
        let id = v.id;
        if !hand.contains(&id)
            || !g
                .object(id)
                .is_some_and(|o| o.owner == p && o.zone == Zone::Hand)
        {
            return None;
        }
        if !c.selection_satisfies_alternatives(&[id])
            || !c.selection_satisfies_relation_filter(g, &[id])
        {
            continue;
        }
        let n = name(g, id)?;
        let extra = hand.iter().any(|&k| id != k && name(g, k) == Some(n));
        let score = match n {
            _ if g.object(id)?.is_land() && (lands + field > 3 || b.mana >= 5) => 100,
            HASTE if extra => 94,
            GOBLIN | FAMILIAR if b.discounts >= 2 => 90,
            "Electric Revelation" | "Laughing Mad" => 80,
            _ if g.object(id)?.is_land() && lands >= 2 => 75,
            SEIZE if extra => 65,
            GOBLIN | FAMILIAR if b.discounts >= 1 => 60,
            "Big Score" | "Pirate's Pillage" => 55,
            HASTE => 35,
            SONG | MORPH => 15,
            SEIZE => 0,
            _ => 45,
        };
        options.push((score, id));
    }
    options.into_iter().max_by_key(|v| v.0).map(|v| v.1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        CardDefinitionBuilder, CardId, CardType, Subtype,
        finishers::tests::{land, puzzle, test_model},
        interaction::Lists,
    };
    use ironsmith::decisions::context::{SelectObjectsContext, SelectableObject};
    fn add(g: &mut GameState, p: PlayerId, n: &str, z: Zone) -> ObjectId {
        let d = CardDefinitionBuilder::new(CardId::new(), n)
            .card_types(vec![CardType::Sorcery])
            .build();
        g.create_object_from_definition(&d, p, z)
    }
    fn cast(id: ObjectId) -> LegalAction {
        LegalAction::CastSpell {
            spell_id: id,
            from_zone: Zone::Hand,
            casting_method: ironsmith::CastingMethod::Normal,
        }
    }
    fn setup() -> (GameState, PlayerId) {
        let (mut g, _) = puzzle(&[], &[], &[]);
        let p = PlayerId::from_index(0);
        g.turn.active_player = p;
        g.turn.phase = Phase::FirstMain;
        (g, p)
    }
    #[test]
    fn keep_rituals_out_of_upkeep_and_haste_before_combat() {
        let (mut g, p) = setup();
        let ritual = cast(add(&mut g, p, RITUAL, Zone::Hand));
        let haste = cast(add(&mut g, p, HASTE, Zone::Hand));
        assert!(!hold(&g, p, &ritual) && !hold(&g, p, &haste));
        g.turn.phase = Phase::NextMain;
        assert!(!hold(&g, p, &ritual) && hold(&g, p, &haste));
        g.turn.phase = Phase::Beginning;
        assert!(hold(&g, p, &ritual));
        g.turn.phase = Phase::FirstMain;
        g.turn.active_player = PlayerId::from_index(1);
        assert!(hold(&g, p, &ritual));
        assert!(!hold(&g, p, &LegalAction::PassPriority));
    }
    #[test]
    fn manamorphose_obeys_palette_and_only_uses_own_hand() {
        let (mut g, p) = setup();
        let q = PlayerId::from_index(1);
        let id = add(&mut g, p, MORPH, Zone::Stack);
        let mut c = ColorsContext::any_color(p, Some(id), 2, false, false);
        add(&mut g, q, GOBLIN, Zone::Hand);
        add(&mut g, p, FAMILIAR, Zone::Library);
        assert_eq!(colors(&g, &c), Some(vec![Color::Red; 2]));
        add(&mut g, p, GOBLIN, Zone::Hand);
        assert_eq!(colors(&g, &c), Some(vec![Color::Red, Color::Green]));
        c.same_color = true;
        assert_eq!(colors(&g, &c), Some(vec![Color::Red; 2]));
        c.same_color = false;
        c.available_colors = Some(vec![Color::Blue]);
        assert_eq!(colors(&g, &c), None);
        c.available_colors = None;
        c.distinct_colors = true;
        assert_eq!(colors(&g, &c), None);
        c.distinct_colors = false;
        c.source = Some(add(&mut g, q, MORPH, Zone::Hand));
        assert_eq!(colors(&g, &c), None);
    }
    #[test]
    fn reserve_mana_for_the_payoff_before_granting_haste() {
        let (mut g, p) = setup();
        let song = cast(add(&mut g, p, SONG, Zone::Hand));
        let storm = cast(add(&mut g, p, SEIZE, Zone::Hand));
        let class = cast(add(&mut g, p, HASTE, Zone::Hand));
        for n in [MORPH, GLIMPSE] {
            add(&mut g, p, n, Zone::Graveyard);
        }
        let choices = [storm.clone(), class.clone()];
        g.players[0].mana_pool.red = 5;
        assert_eq!(line(&g, p, choices.iter()), Some((&storm, "ruby_payoff")));
        assert_eq!(
            line(&g, p, choices.iter().chain([&song])),
            Some((&song, "ruby_boost"))
        );
        g.players[0].mana_pool.red = 7;
        assert_eq!(line(&g, p, choices.iter()), Some((&class, "ruby_haste")));
        g.players[0].mana_pool.red = 5;
        add(&mut g, p, FAMILIAR, Zone::Battlefield);
        assert_eq!(line(&g, p, choices.iter()), Some((&class, "ruby_haste")));
        g.turn.phase = Phase::NextMain;
        assert_eq!(line(&g, p, choices.iter()), Some((&storm, "ruby_payoff")));
    }
    #[test]
    fn discard_never_picks_unoffered_or_enemy_cards() {
        let (mut g, p) = setup();
        let mountain = land("Mountain", Subtype::Mountain);
        let id = g.create_object_from_definition(&mountain, p, Zone::Hand);
        let seize = add(&mut g, p, SEIZE, Zone::Hand);
        let options = [id, seize]
            .into_iter()
            .map(|v| SelectableObject::new(v, "choice"))
            .collect();
        let mut c =
            SelectObjectsContext::new(p, None, "choose one to discard", options, 1, Some(1));
        g.players[0].mana_pool.red = 7;
        assert_eq!(discard(&g, &c), Some(id));
        c.candidates[0].legal = false;
        assert_eq!(discard(&g, &c), Some(seize));
        c.candidates[0].legal = true;
        c.candidates[0].id = add(&mut g, PlayerId::from_index(1), MORPH, Zone::Hand);
        assert_eq!(discard(&g, &c), None);
    }
    #[test]
    fn require_the_starting_list_and_a_recognized_version() {
        let model = test_model("storm", "surge-v1");
        let mut a = Agent::new([Seat::Network(&model); 2], 42, false);
        let defs = [SEIZE, SONG, MORPH].map(|n| {
            CardDefinitionBuilder::new(CardId::new(), n)
                .card_types(vec![CardType::Sorcery])
                .build()
        });
        a.lists = Lists::new([&defs, &defs[..2]]);
        assert!(plan(&a, PlayerId::from_index(0)) == Plan::Surge);
        assert!(plan(&a, PlayerId::from_index(1)) == Plan::Off);
        assert!(Plan::parse(Some(&serde_json::json!("unknown"))).is_err());
    }
}
