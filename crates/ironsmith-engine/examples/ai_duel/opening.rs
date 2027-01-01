//! London mulligans using the pilot's own cards. The native game runner
//! shuffles on a separate stream per seat, outside the decision function.
use crate::{Agent, GameState, PlayerId, Rng, Seat, Zone, cards};
use ironsmith::{ObjectId, decisions::context::SelectObjectsContext};

pub fn enabled(a: &Agent<'_>, p: PlayerId) -> bool {
    matches!(a.seats[p.index()],Seat::Network(m) if m.opening)
}

#[derive(Clone, Copy, Default)]
struct Card {
    role: u8,
    land: bool,
    source: bool,
    cost: usize,
    colors: u8,
    threat: bool,
    sac_draw: bool,
    bridge: bool,
    wild: bool,
    draw: bool,
}

fn details(g: &GameState, id: ObjectId) -> Option<Card> {
    let o = g.object(id)?;
    let f = cards::features(o);
    let land = o.is_land();
    let cost = o
        .mana_cost
        .as_ref()
        .map(|v| v.mana_value() as usize)
        .unwrap_or(9);
    let mana = f
        .keys()
        .any(|s| s.starts_with("activated.output.") || s.contains("AddMana"));
    let source = land || (cost == 0 && mana);
    let any = f.contains_key("activated.AddManaOfAnyColorEffect");
    let colors = ["White", "Blue", "Black", "Red", "Green"]
        .iter()
        .enumerate()
        .fold(0, |a, (i, c)| {
            let found = if source {
                any || f.contains_key(&format!("intrinsic.output.{c}"))
                    || f.contains_key(&format!("activated.output.{c}"))
            } else {
                f.contains_key(&format!("mana.{c}"))
            };
            a | ((found as u8) << i)
        });
    Some(Card {
        sac_draw: matches!(
            o.name.as_str(),
            "Fanatical Offering" | "Eviscerator's Insight"
        ),
        bridge: land && o.has_static_ability_id(ironsmith_core::StaticAbilityId::Indestructible),
        wild: o.name.as_str() == "Cleansing Wildfire",
        threat: (o.is_creature() && cost <= 2) || o.name.as_str() == "Cori-Steel Cutter",
        role: crate::grave_plan::opener_role(g, id),
        land,
        source,
        cost,
        colors,
        draw: f
            .keys()
            .any(|k| k.starts_with("spell.") && k.ends_with("DrawCardsEffect")),
    })
}

// The first seven must have a plausible first two turns. Do not infer a
// future draw, and never use the order of a player's library. A source can
// pay at most one colored pip in the early-play check.
fn payable(pips: &[u8], sources: &[u8], used: u8) -> bool {
    let Some((&need, rest)) = pips.split_first() else {
        return true;
    };
    sources.iter().enumerate().any(|(i, &colors)| {
        let bit = 1u8 << i;
        used & bit == 0 && colors & need != 0 && payable(rest, sources, used | bit)
    })
}

fn development_keep(g: &GameState, hand: &[(ObjectId, Card)]) -> bool {
    let cards = hand.iter().map(|x| x.1).collect::<Vec<_>>();
    if hand.len() != 7 || !keep(&cards) {
        return keep(&cards);
    }
    let mut sources = Vec::new();
    let mut lands = 0;
    let mut artifacts = 0;
    let mut cycling = false;
    let mut double = false;
    for &(id, c) in hand {
        let Some(o) = g.object(id) else {
            return keep(&cards);
        };
        let name = o.name.as_str();
        if c.source {
            // A fetch or unrecognized producer may fix a color. A known
            // colorless land cannot. Tomb remains a single colored slot.
            let plain = matches!(
                name,
                "Ancient Tomb"
                    | "City of Traitors"
                    | "Wasteland"
                    | "Urza's Tower"
                    | "Urza's Mine"
                    | "Urza's Power Plant"
                    | "Mishra's Factory"
                    | "Eldrazi Temple"
                    | "Blinkmoth Nexus"
                    | "Darksteel Citadel"
            );
            double |= matches!(name, "Ancient Tomb" | "City of Traitors");
            sources.push(if c.colors == 0 && !plain {
                31
            } else {
                c.colors
            });
        }
        lands += usize::from(c.land);
        artifacts += usize::from(
            o.card_types.contains(&crate::CardType::Artifact) && (c.land || c.cost <= 1),
        );
        cycling |= matches!(
            name,
            "Lórien Revealed"
                | "Oliphaunt"
                | "Troll of Khazad-dûm"
                | "Generous Ent"
                | "Eagles of the North"
        );
    }
    if lands == 0 || lands >= 5 {
        return false;
    }
    let available = sources.len() + usize::from(double);
    let mut ready = 0;
    let mut dig = false;
    let mut threats = 0;
    let mut next = false;
    for &(id, c) in hand {
        if c.source || c.cost > 3 || (c.sac_draw && artifacts == 0) {
            continue;
        }
        let Some(o) = g.object(id) else {
            return keep(&cards);
        };
        let f = cards::features(o);
        let mut pips = Vec::new();
        for (i, color) in ["White", "Blue", "Black", "Red", "Green"]
            .iter()
            .enumerate()
        {
            let count = f.get(&format!("mana.{color}")).copied().unwrap_or(0.) as usize;
            for _ in 0..count.min(3) {
                pips.push(1 << i);
            }
        }
        if !payable(&pips, &sources, 0) {
            continue;
        }
        if c.cost == 3 && available >= 3 {
            next = true;
        }
        if c.cost <= available.min(2) {
            ready += 1;
            threats += usize::from(c.threat);
            dig |= c.draw
                || matches!(
                    o.name.as_str(),
                    "Ponder" | "Preordain" | "Consider" | "Ancient Stirrings" | "Expedition Map"
                );
        }
    }
    if available == 1 {
        return dig || cycling || (ready >= 3 && threats > 0);
    }
    ready > 0 || next || cycling
}

fn keep(cards: &[Card]) -> bool {
    if cards.len() <= 5 {
        return true;
    }
    let supply = cards.iter().filter(|c| c.source).count();
    let lands = cards.iter().filter(|c| c.land).count();
    let cheap = cards.iter().filter(|c| !c.source && c.cost <= 1).count();
    let filter = cards.iter().any(|c| c.draw && c.cost <= 1);
    if supply == 0 || lands >= cards.len() - 1 {
        return false;
    }
    if supply == 1 && !filter && cheap < 2 && (cards.len() == 7 || cheap == 0) {
        return false;
    }
    if cards.len() == 7 && lands == 5 && !cards.iter().any(|c| !c.source && (c.draw || c.cost >= 4))
    {
        return false;
    }
    true
}

// Stricter standards apply only to the first seven. A fetch land or
// unrecognized producer is treated as flexible to avoid false certainty.
fn curve_keep(cards: &[Card]) -> bool {
    if !keep(cards) {
        return false;
    }
    if cards.len() != 7 {
        return true;
    }
    let sources = cards.iter().filter(|c| c.source).count();
    let lands = cards.iter().filter(|c| c.land).count();
    let colors =
        cards.iter().filter(|c| c.source).fold(
            0,
            |mask, c| if c.colors == 0 { 31 } else { mask | c.colors },
        );
    let ready = |c: &&Card| !c.source && c.cost <= sources.min(2) && c.colors & !colors == 0;
    let early = cards.iter().filter(ready).count();
    let dig = cards.iter().filter(ready).any(|c| c.draw);
    if sources <= 1 {
        return dig && early >= 2;
    }
    if lands >= 5 {
        return dig;
    }
    if sources == 2 && early == 0 {
        return false;
    }
    if sources >= 3
        && early == 0
        && !cards
            .iter()
            .any(|c| !c.source && c.cost <= 3 && c.colors & !colors == 0)
    {
        return false;
    }
    true
}
#[test]
fn curve_needs_an_early_play_in_an_available_color() {
    let land = Card {
        source: true,
        land: true,
        colors: 1,
        ..Card::default()
    };
    let mut seven = [Card {
        cost: 3,
        colors: 1,
        ..Card::default()
    }; 7];
    seven[..2].fill(land);
    assert!(keep(&seven));
    assert!(!curve_keep(&seven));
    seven[2].cost = 2;
    seven[2].colors = 2;
    assert!(!curve_keep(&seven));
    seven[1].colors = 2;
    assert!(curve_keep(&seven));
}
// In red Prowess a pump or burn spell does not replace the first attacker.
// Count Cutter as a two-mana threat. A lone land needs either a one-drop
// or a cheap draw towards the second source. Fetches have no intrinsic color.
fn pressure(cards: &[Card]) -> bool {
    let lands = cards.iter().filter(|c| c.land).count();
    let red = cards
        .iter()
        .any(|c| c.land && (c.colors == 0 || c.colors & 8 != 0));
    let early = cards.iter().any(|c| c.threat && c.cost == 1);
    let draw = cards.iter().any(|c| {
        !c.source
            && c.draw
            && c.cost <= 1
            && (c.colors == 0
                || cards
                    .iter()
                    .any(|s| s.land && (s.colors == 0 || c.colors & !s.colors == 0)))
    });
    red && (1..=4).contains(&lands)
        && cards.iter().any(|c| c.threat)
        && (lands >= 2 || early || draw)
}
fn pressure_keep(cards: &[Card]) -> bool {
    keep(cards) && pressure(cards)
}
#[test]
fn prowess_needs_pressure_and_red_mana() {
    let red = Card {
        land: true,
        source: true,
        colors: 8,
        ..Default::default()
    };
    let mut hand = [Card {
        cost: 1,
        colors: 8,
        ..Default::default()
    }; 7];
    hand[0] = red;
    assert!(keep(&hand));
    assert!(!pressure_keep(&hand));
    hand[1].threat = true;
    assert!(pressure_keep(&hand));
    hand[0].colors = 2;
    assert!(!pressure_keep(&hand));
    hand[0] = red;
    hand[1].cost = 2;
    assert!(!pressure_keep(&hand));
    hand[2].draw = true;
    hand[2].colors = 2;
    assert!(!pressure_keep(&hand));
    hand[2].colors = 0;
    assert!(pressure_keep(&hand));
    hand[2..6].fill(red);
    assert!(!pressure_keep(&hand));
}

// Opening hands need early development. Treat a Landscape as flexible
// and avoid counting a sacrifice spell as a standalone two-drop.
fn jund_keep(cards: &[Card]) -> bool {
    let lands = cards.iter().filter(|c| c.land).count();
    let colors = cards.iter().filter(|c| c.land).fold(0, |mask, c| {
        mask | if c.colors == 0 { 31 } else { c.colors }
    });
    (2..=4).contains(&lands)
        && cards
            .iter()
            .any(|c| !c.source && c.cost <= 2 && !c.sac_draw && c.colors & !colors == 0)
}
fn jund_value(cards: &[Card]) -> i32 {
    let bridge = cards.iter().any(|c| c.bridge);
    let combo = bridge && cards.iter().any(|c| c.wild);
    36 * i32::from(jund_keep(cards)) + 14 * i32::from(combo) + 4 * i32::from(bridge)
}
#[test]
fn wildfire_seven_needs_mana_and_an_independent_play() {
    let mut cards = [Card {
        cost: 4,
        ..Default::default()
    }; 7];
    let land = Card {
        source: true,
        land: true,
        colors: 4,
        ..Default::default()
    };
    cards[0] = land;
    cards[1] = Card {
        cost: 2,
        sac_draw: true,
        ..Default::default()
    };
    cards[2] = land;
    assert!(!jund_keep(&cards));
    cards[3] = Card {
        cost: 2,
        wild: true,
        colors: 8,
        ..Default::default()
    };
    assert!(!jund_keep(&cards));
    cards[0].colors = 8;
    assert!(jund_keep(&cards));
    let score = jund_value(&cards);
    cards[0].bridge = true;
    assert!(jund_value(&cards) > score);
    cards[2] = Card::default();
    assert!(!jund_keep(&cards));
    cards[2] = land;
    cards[4..].fill(land);
    assert!(!jund_keep(&cards));
}

fn quality(cards: &[Card]) -> i32 {
    let n = cards.iter().filter(|c| c.source).count();
    let colors = cards
        .iter()
        .filter(|c| c.source)
        .fold(0, |bits, c| bits | c.colors);
    let mana = match n {
        0 => -100,
        1 => -25,
        2 => 20,
        3 => 22,
        4 => 6,
        _ => -10,
    };
    let mut value = mana + colors.count_ones() as i32 * 2;
    for c in cards.iter().filter(|c| !c.source) {
        value += if c.cost <= n {
            6
        } else if c.cost == n + 1 {
            3
        } else {
            0
        };
        value += i32::from(c.draw) * 4 + i32::from(c.cost <= 2) * 2;
        if colors != 0 && c.colors & !colors != 0 {
            value -= 4
        }
    }
    value
}

fn inspect(g: &GameState, p: PlayerId) -> Option<Vec<(ObjectId, Card)>> {
    let hand = &g.players[p.index()].hand;
    if hand.len() > 7 {
        return None;
    }
    hand.iter().map(|&id| Some((id, details(g, id)?))).collect()
}

// A control hand can spend its first turns interacting while looking for
// the combo. Count only cheap answers with an identifiable colored source.
fn early_answer(g: &GameState, p: PlayerId) -> bool {
    let hand = &g.players[p.index()].hand;
    let mut colors = 0;
    let mut lands = 0;
    for &id in hand {
        let Some(c) = details(g, id) else {
            return false;
        };
        if c.land {
            colors |= c.colors;
            lands += 1;
        }
    }
    if !(2..=4).contains(&lands) {
        return false;
    }
    hand.iter().any(|&id| {
        let Some(c) = details(g, id) else {
            return false;
        };
        let Some(o) = g.object(id) else { return false };
        if c.source || c.cost > 2 || c.colors == 0 || c.colors & !colors != 0 {
            return false;
        }
        let f = cards::features(o);
        // Do not claim a double-pip spell with only one known source.
        if ["White", "Blue", "Black", "Red", "Green"]
            .iter()
            .any(|k| f.get(&format!("mana.{k}")).is_some_and(|v| *v > 1.))
        {
            return false;
        }
        let has = |s: &str| f.keys().any(|k| k.starts_with("spell.") && k.ends_with(s));
        has(".target")
            && (has(".CounterEffect")
                || has(".ReturnToHandEffect")
                || has(".DestroyEffect")
                || has(".ExileEffect"))
    })
}

#[derive(Clone, Copy, Default)]
pub struct Plan {
    pub artifact: bool,
    pub combo: bool,
    pub human: Option<HumanHead>,
    pub cast_human: Option<HumanHead>,
    pub wildfire: bool,
    pub prowess: bool,
    pub reanimate: bool,
    pub development: bool,
    pub nexus: bool,
    pub redraw_value: Option<RedrawValue>,
    pub strict: bool,
    pub assembly: bool,
    pub interaction: bool,
}
impl Plan {
    pub fn new(policy: Seat<'_>, list: &crate::interaction::List) -> Self {
        match policy {
            Seat::Network(m) => Self {
                artifact: crate::artifact::plan(policy, list).opening(),
                combo: crate::combo::plan(policy, list).opening(),
                human: m.human_opening,
                cast_human: m.academy.as_ref().and_then(|h| h.human),
                wildfire: m.wildfire == crate::wildfire::Plan::Curve
                    && crate::wildfire::supported(list),
                prowess: m.prowess
                    && list.contains_key("Monastery Swiftspear")
                    && list.contains_key("Cori-Steel Cutter"),
                reanimate: m.grave_plan >= crate::grave_plan::Plan::Opener
                    && list.get("Goryo's Vengeance").copied().unwrap_or(0) >= 2
                    && list.contains_key("Atraxa, Grand Unifier"),
                development: m.development,
                nexus: m.nexus_opening
                    && [
                        "Urza's Tower",
                        "Planar Nexus",
                        "Ancient Tomb",
                        "Grim Monolith",
                        "The One Ring",
                    ]
                    .iter()
                    .all(|&name| list.get(name).copied().unwrap_or(0) >= 3),
                redraw_value: m.redraw_value,
                strict: m.curve,
                assembly: m.assembly && crate::assembly::supported(list),
                interaction: m.alternative_plan,
            },
            _ => Self::default(),
        }
    }
}
// Candidate-only first seven adjustment for the native benchmark.
pub(crate) fn mana_redraw(g: &GameState, p: PlayerId) -> Option<bool> {
    let hand = inspect(g, p)?;
    if hand.len() != 7 || hand.iter().any(|(id, _)| {
        g.object(*id).is_some_and(|o| matches!(o.name.as_str(),
            "Bazaar of Baghdad" | "Black Lotus" | "Ancient Tomb" | "Urza's Tower"
            | "Urza's Mine" | "Urza's Power Plant" | "Lion's Eye Diamond"))
    }) {
        return None;
    }
    let cards = hand.iter().map(|(_, c)| *c).collect::<Vec<_>>();
    let x = first_seven(&cards, g.turn.active_player == p);
    let cycle = hand.iter().any(|(id, _)| g.object(*id).is_some_and(|o|
        matches!(o.name.as_str(), "Lórien Revealed" | "Troll of Khazad-dûm" |
        "Oliphaunt" | "Generous Ent" | "Eagles of the North")));
    if x[1] == 1 && x[13] == 0 && !cycle && x[22] == 0 {
        // A single source needs actual early pressure or a way to find land.
        return Some(x[21] == 0 || x[20] < 2);
    }
    if x[2] + x[3] == 1 && x[20] >= 2 && x[21] + x[22] > 0 && x[23] == 0 {
        return Some(false);
    }
    if x[4] + x[5] == 1 && x[20] == 0 && x[25] == 0 {
        return Some(true);
    }
    None
}

// Reconsider only the first seven. Use the registered list to distinguish
// decks that need an enabler from those that can play an ordinary curve.
pub(crate) fn competitive_redraw(
    g: &GameState,
    p: PlayerId,
    lists: &crate::interaction::Lists,
) -> Option<bool> {
    let hand = inspect(g, p)?;
    if hand.len() != 7 {
        return None;
    }
    let deck = &lists.starting()[p.index()];
    let copies = |name: &str| deck.get(name).copied().unwrap_or_default();
    let has = |name: &str| {
        hand.iter()
            .any(|&(id, _)| g.object(id).is_some_and(|o| o.name.as_str() == name))
    };
    let any = |names: &[&str]| names.iter().any(|name| has(name));
    let sources = hand.iter().filter(|(_, c)| c.source).count();
    let lands = hand.iter().filter(|(_, c)| c.land).count();
    let filter = hand.iter().any(|(_, c)| c.draw && c.cost <= 1)
        || any(&[
            "Brainstorm",
            "Ponder",
            "Preordain",
            "Faithless Looting",
            "Careful Study",
        ]);
    if copies("Bazaar of Baghdad") >= 3
        && copies("Golgari Grave-Troll") + copies("Stinkweed Imp") + copies("Hollow One") >= 4
    {
        return Some(!has("Bazaar of Baghdad"));
    }
    if sources == 0 {
        return Some(true);
    }
    let tron = ["Urza's Tower", "Urza's Mine", "Urza's Power Plant"];
    if tron.iter().all(|name| copies(name) >= 3) {
        let pieces = tron.iter().filter(|name| has(name)).count();
        let search = any(&["Expedition Map", "Sylvan Scrying", "Ancient Stirrings"]);
        return Some(pieces + usize::from(search) < 2 && !filter);
    }
    if copies("Reanimate") + copies("Exhume") + copies("Animate Dead") >= 6 {
        let revive = any(&["Reanimate", "Exhume", "Animate Dead"]);
        let setup = any(&[
            "Entomb",
            "Faithless Looting",
            "Careful Study",
            "Putrid Imp",
            "Unmarked Grave",
        ]);
        return Some(!(revive && setup || filter));
    }
    if copies("Show and Tell") >= 3 {
        let cheat = any(&["Show and Tell", "Sneak Attack"]);
        let payoff = any(&[
            "Emrakul, the Aeons Torn",
            "Griselbrand",
            "Atraxa, Grand Unifier",
            "Omniscience",
        ]);
        return Some(!(cheat && payoff || filter));
    }
    if any(&["Ancestral Recall", "Black Lotus", "Time Walk"])
        && (1..=4).contains(&lands)
        && sources >= 2
    {
        return Some(false);
    }
    let cheap_bodies: usize = lists
        .profiles(p.index())
        .filter(|(_, _, f)| {
            f.contains_key("type.creature") && f.get("mana_value").copied().unwrap_or(0.) <= 2.
        })
        .map(|(_, n, _)| n)
        .sum();
    if cheap_bodies >= 16 && !filter {
        let early = hand
            .iter()
            .filter(|(_, c)| c.threat && c.cost <= sources)
            .count();
        if early == 0 || lands >= 4 && early < 2 {
            return Some(true);
        }
    }
    None
}

pub fn wants_redraw(g: &GameState, p: PlayerId, plan: Plan, first: bool) -> bool {
    if first && plan.combo && g.players[p.index()].hand.len() == 7 {
        return crate::combo::redraw(g, p);
    }
    if first && plan.artifact && crate::artifact::develops(g, p) {
        return false;
    }
    let assembly = plan.assembly && first;
    let strict = plan.strict && first;
    if assembly && let Some(redraw) = crate::assembly::redraw(g, p) {
        return redraw && !(plan.interaction && early_answer(g, p));
    }
    inspect(g, p).is_some_and(|v| {
        let cards = v.iter().map(|x| x.1).collect::<Vec<_>>();
        if first && plan.wildfire && cards.len() == 7 {
            return !jund_keep(&cards);
        }
        if first && plan.prowess && cards.len() == 7 {
            return !pressure_keep(&cards);
        }
        if first && plan.reanimate && cards.len() == 7 {
            let roles = cards.iter().fold(0, |bits, c| bits | c.role);
            return !crate::grave_plan::keep(roles, cards.iter().filter(|c| c.land).count());
        }
        if first
            && cards.len() == 7
            && let Some(head) = plan.human
        {
            return !head.accepts(&cards, g.turn.active_player == p);
        }
        if first
            && plan.nexus
            && cards.len() == 7
            && let Some(redraw) = nexus_redraw(g, &v)
        {
            return redraw;
        }
        if first && plan.development && cards.len() == 7 {
            let redraw = development_redraw(g, p, &v, &cards, plan.redraw_value);
            // Human Limited replays inform marginal hands only. Do not
            // override extreme land counts or other archetype openers.
            if (1..=4).contains(&cards.iter().filter(|c| c.land).count())
                && let Some(h) = plan.cast_human
                && g.players[p.index()]
                    .hand
                    .iter()
                    .any(|&id| g.object(id).is_some_and(crate::academy::payoff))
            {
                let prob = h.probability(first_seven(&cards, g.turn.active_player == p));
                if (prob - h.threshold).abs() > 0.22 {
                    return prob < h.threshold;
                }
            }
            return redraw;
        }
        if strict {
            !curve_keep(&cards)
        } else {
            !keep(&cards)
        }
    })
}

fn bottom(g: &GameState, p: PlayerId, n: usize, plan: Plan) -> Option<Vec<ObjectId>> {
    if plan.combo
        && let Some(cards) = crate::combo::bottom(g, p, n)
    {
        return Some(cards);
    }
    let hand = inspect(g, p)?;
    let mask = (0usize..1 << hand.len())
        .filter(|m| m.count_ones() as usize == n)
        .max_by_key(|m| {
            let bonus = if plan.prowess || plan.wildfire {
                let kept = hand
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| m & (1 << i) == 0)
                    .map(|(_, c)| c.1)
                    .collect::<Vec<_>>();
                if plan.wildfire {
                    jund_value(&kept)
                } else if pressure(&kept) {
                    40
                } else {
                    0
                }
            } else if plan.assembly {
                let mask = hand
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| m & (1 << i) == 0)
                    .fold(0, |bits, (_, c)| bits | crate::assembly::role(g, c.0));
                crate::assembly::retention(mask)
            } else if plan.reanimate {
                let (roles, lands) = hand
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| m & (1 << i) == 0)
                    .fold((0, 0), |(bits, n), (_, (id, c))| {
                        (
                            bits | crate::grave_plan::opener_role(g, *id),
                            n + usize::from(c.land),
                        )
                    });
                crate::grave_plan::retention(roles, lands)
            } else {
                0
            };
            bonus
                + quality(
                    &hand
                        .iter()
                        .enumerate()
                        .filter(|(i, _)| m & (1 << i) == 0)
                        .map(|(_, c)| c.1)
                        .collect::<Vec<_>>(),
                )
        })?;
    Some(
        hand.iter()
            .enumerate()
            .filter(|(i, _)| mask & (1 << i) != 0)
            .map(|(_, c)| c.0)
            .collect(),
    )
}

pub fn prompt(g: &GameState, c: &SelectObjectsContext, plan: Plan) -> Option<Vec<ObjectId>> {
    if c.source.is_some()
        || c.min == 0
        || c.max != Some(c.min)
        || c.description
            != format!(
                "Choose {} card(s) to put on the bottom of your library",
                c.min
            )
    {
        return None;
    }
    let ids = bottom(g, c.player, c.min, plan)?;
    (ids.iter()
        .all(|&id| c.candidates.iter().any(|x| x.legal && x.id == id))
        && c.selection_satisfies_alternatives(&ids)
        && c.selection_satisfies_relation_filter(g, &ids))
    .then_some(ids)
}

pub fn redraw(g: &mut GameState, p: PlayerId, seed: u64, plan: Plan) -> Result<usize, String> {
    redraw_with_first(g, p, seed, plan, None)
}

// The research player may supply its own first keep decision. All players
// share the London shuffle, bottom selection and second mulligan policy.
pub(crate) fn redraw_with_first(
    g: &mut GameState,
    p: PlayerId,
    seed: u64,
    plan: Plan,
    first: Option<bool>,
) -> Result<usize, String> {
    redraw_policy(g,p,seed,plan,first,|_,_,base|base)
}

pub(crate) fn redraw_policy(
    g:&mut GameState,p:PlayerId,seed:u64,plan:Plan,first:Option<bool>,
    mut pick:impl FnMut(&GameState,&[crate::port::Item],usize)->usize,
)->Result<usize,String>{
    use crate::port::Item;
    let mut rng = Rng(seed ^ 0x26bf12a438dda12a ^ ((p.index() as u64) << 62));
    let mut n = 0;
    while n < 2 {
        let redraw = if n == 0 {first.unwrap_or_else(||wants_redraw(g,p,plan,true))}
                     else {wants_redraw(g,p,plan,false)};
        if pick(g,&[Item::Yes(false),Item::Yes(true)],redraw as usize)==0 {break;}
        n += 1;
        let hand = g.players[p.index()].hand.to_vec();
        for id in hand {
            g.move_object_by_game_rule(id, Zone::Library)
                .ok_or("mulligan return failed")?;
        }
        let mut order = g.players[p.index()].library.to_vec();
        for i in (1..order.len()).rev() {
            order.swap(i, (rng.next() % (i as u64 + 1)) as usize);
        }
        if !g.set_player_library_order_with_audit(p, order, "test mulligan")
            || g.draw_cards(p, 7).len() != 7
        {
            return Err("mulligan shuffle failed".into());
        }
        let preferred = bottom(g,p,n,plan).ok_or("missing bottom selection")?;
        let mut cards:Vec<_> = g.players[p.index()].hand.iter().copied().map(Item::Card).collect();
        let mut selected=Vec::new();
        for id in preferred.into_iter().rev() {
            let base=cards.iter().position(|&v|v==Item::Card(id)).unwrap_or(0);
            let Item::Card(id)=cards.remove(pick(g,&cards,base)) else {unreachable!()};
            selected.push(id);
        }
        for id in selected {
            let card = g
                .move_object_by_game_rule(id, Zone::Library)
                .ok_or("bottom failed")?;
            if !g.move_library_card_to_bottom(p, card, "mulligan") {
                return Err("invalid bottom".into());
            }
        }
    }
    Ok(n)
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{deal_format, deck};
    #[test]
    fn avoids_flood_and_screw_but_preserves_cantrips_and_five() {
        let land = Card {
            land: true,
            source: true,
            ..Default::default()
        };
        let spell = Card {
            cost: 3,
            ..Default::default()
        };
        assert!(!keep(&[land; 7]));
        assert!(!keep(&[spell; 7]));
        assert!(keep(&[spell; 5]));
        let mut hand = [spell; 7];
        hand[0] = land;
        assert!(!keep(&hand));
        hand[1] = Card {
            cost: 1,
            draw: true,
            ..Default::default()
        };
        assert!(keep(&hand));
    }
    #[test]
    fn repeated_redraw_keeps_cards_and_opponents_deal() {
        let decks = [deck(true), deck(false)];
        let p = PlayerId::from_index(0);
        let mut seen = 0;
        for seed in 0..48 {
            let (mut g, _) = deal_format(seed, &decks, "modern");
            let mut other = g.clone();
            let original = g.players[1].clone();
            let names = |x: &GameState| {
                x.players[0]
                    .hand
                    .iter()
                    .chain(x.players[0].library.iter())
                    .map(|id| x.object(*id).unwrap().name.to_string())
                    .collect::<Vec<_>>()
            };
            let mut before = names(&g);
            before.sort();
            let n = redraw(&mut g, p, seed, Plan::default()).unwrap();
            assert_eq!(n, redraw(&mut other, p, seed, Plan::default()).unwrap());
            assert_eq!(names(&g), names(&other));
            assert_eq!(g.players[0].hand.len(), 7 - n);
            assert_eq!(g.players[1].hand, original.hand);
            assert_eq!(g.players[1].library, original.library);
            let mut after = names(&g);
            after.sort();
            assert_eq!(before, after);
            seen += n;
        }
        assert!(seen > 0);
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Default, PartialEq)]
pub struct Sample {
    pub kept: usize,
    pub strict: usize,
    pub reanimator: usize,
    pub prowess: usize,
    pub declined_by_lands: [usize; 8],
    pub kept_by_lands: [usize; 8],
    pub wildfire: usize,
    pub wildfire_by_lands: [usize; 8],
    pub prowess_by_lands: [usize; 8],
}
#[cfg(not(target_arch = "wasm32"))]
pub fn sample(g: &GameState, p: PlayerId, seed: u64, count: usize) -> Result<Sample, String> {
    let mut faces: Vec<_> = g.players[p.index()]
        .hand
        .iter()
        .map(|&id| details(g, id))
        .collect::<Option<_>>()
        .ok_or("invalid card")?;
    if faces.len() != 60 {
        return Err("expected all sixty faces".into());
    }
    let mut rng = Rng(seed);
    let mut result = Sample::default();
    for _ in 0..count {
        for i in 0..7 {
            let j = i + (rng.next() % (faces.len() - i) as u64) as usize;
            faces.swap(i, j);
        }
        let hand = &faces[..7];
        let roles = hand.iter().fold(0, |bits, c| bits | c.role);
        let lands = hand.iter().filter(|c| c.land).count();
        if jund_keep(hand) {
            result.wildfire += 1;
            result.wildfire_by_lands[lands] += 1;
        }
        if pressure_keep(hand) {
            result.prowess += 1;
            result.prowess_by_lands[lands] += 1;
        }
        result.reanimator += usize::from(crate::grave_plan::keep(roles, lands));
        if keep(hand) {
            result.kept += 1;
            result.kept_by_lands[lands] += 1;
            if curve_keep(hand) {
                result.strict += 1;
            } else {
                result.declined_by_lands[lands] += 1;
            }
        }
    }
    Ok(result)
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
fn opener_counts_match_repeated_sampling() {
    let p = PlayerId::from_index(0);
    let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
    let faces = crate::deck(true);
    assert!(sample(&g, p, 10, 1).is_err());
    for card in faces.iter().cycle().take(60) {
        g.create_object_from_definition(card, p, Zone::Hand);
    }
    let counts = sample(&g, p, 15, 1000).unwrap();
    assert_eq!(counts, sample(&g, p, 15, 1000).unwrap());
    assert!(counts.kept <= 1000);
    assert_eq!(counts.kept, counts.kept_by_lands.iter().sum::<usize>());
    assert_eq!(
        counts.prowess,
        counts.prowess_by_lands.iter().sum::<usize>()
    );
    assert!((0..8).all(|i| counts.kept_by_lands[i] >= counts.prowess_by_lands[i]));
    assert_eq!(
        counts.kept,
        counts.strict + counts.declined_by_lands.iter().sum::<usize>()
    );
}

#[test]
fn a_present_blue_answer_is_an_alternative_to_ramping() {
    let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
    let p = PlayerId::from_index(0);
    let def = |name, text| {
        ironsmith_compiler_runtime::compile_to_runtime_definition(name, text, false).unwrap()
    };
    let land = def("Island", "Type: Basic Land — Island");
    let blank = def("Wastes", "Type: Basic Land\n{T}: Add {C}.");
    let counter = def(
        "Answer",
        "Mana cost: {1}{U}\nType: Instant\nCounter target spell.",
    );
    let top = def(
        "Top",
        "Mana cost: {8}\nType: Creature — Construct\nPower/Toughness: 8/8",
    );
    for card in [&blank, &blank, &counter, &top, &top, &top] {
        g.create_object_from_definition(card, p, Zone::Hand);
    }
    let plain = Plan {
        assembly: true,
        ..Default::default()
    };
    let flexible = Plan {
        interaction: true,
        ..plain
    };
    let mut stranded = g.clone();
    stranded.create_object_from_definition(&blank, p, Zone::Hand);
    stranded.create_object_from_definition(&land, PlayerId::from_index(1), Zone::Hand);
    stranded.create_object_from_definition(&land, p, Zone::Library);
    assert!(wants_redraw(&stranded, p, flexible, true));
    g.create_object_from_definition(&land, p, Zone::Hand);
    assert!(wants_redraw(&g, p, plain, true));
    assert!(!wants_redraw(&g, p, flexible, true));
    assert!(!wants_redraw(&g, p, plain, false));
}

#[test]
fn london_preserves_the_line_and_rejects_an_idle_hand() {
    use crate::finishers::tests::{compile, land, puzzle};
    let p = PlayerId::from_index(0);
    let swamp = land("Swamp", crate::Subtype::Swamp);
    let body = compile(
        "Atraxa, Grand Unifier",
        "Mana cost: {7}\nType: Legendary Creature — Angel\nPower/Toughness: 7/7",
    );
    let spell = |name| compile(name, "Mana cost: {B}\nType: Instant\nDraw a card.");
    let blink = spell("Ephemerate");
    let (mut g, _) = puzzle(
        &[
            swamp.clone(),
            swamp.clone(),
            swamp.clone(),
            swamp.clone(),
            body.clone(),
            blink.clone(),
            blink.clone(),
        ],
        &[],
        &[],
    );
    let plan = Plan {
        reanimate: true,
        ..Default::default()
    };
    assert!(wants_redraw(&g, p, plan, true));
    assert!(!wants_redraw(&g, p, plan, false));
    g.create_object_from_definition(
        &spell("Goryo's Vengeance"),
        PlayerId::from_index(1),
        Zone::Hand,
    );
    assert!(wants_redraw(&g, p, plan, true));
    let (g, _) = puzzle(
        &[
            swamp.clone(),
            swamp,
            spell("Goryo's Vengeance"),
            body,
            spell("Thoughtseize"),
            blink.clone(),
            blink,
        ],
        &[],
        &[],
    );
    assert!(!wants_redraw(&g, p, plan, true));
    let cards = bottom(&g, p, 2, plan).unwrap();
    assert_eq!(cards.len(), 2);
    assert!(
        cards
            .iter()
            .all(|&id| g.object(id).unwrap().name.as_str() == "Ephemerate")
    );
}

// Linear classifier trained outside the engine on anonymous first-seven decisions.
// No deck identifiers, opponent, follow-up hand, player statistics or outcomes.
const N: usize = 32;
#[derive(Clone, Copy)]
pub struct HumanHead {
    weights: [f64; N],
    threshold: f64,
    veto_only: bool,
}
impl HumanHead {
    pub fn parse(data: &serde_json::Value) -> Result<Self, String> {
        if data.get("schema").and_then(|v| v.as_str()) != Some("first-seven-v1") {
            return Err("unknown first-seven schema".into());
        }
        let weights: [f64; N] =
            serde_json::from_value(data["weights"].clone()).map_err(|e| e.to_string())?;
        let threshold = data["threshold"].as_f64().ok_or("missing keep threshold")?;
        if !(0.0..1.0).contains(&threshold)
            || threshold == 0.0
            || weights.iter().any(|w| !w.is_finite() || w.abs() > 100.0)
        {
            return Err("invalid first-seven parameters".into());
        }
        Ok(Self {
            weights,
            threshold,
            veto_only: data["veto_only"]
                .as_bool()
                .ok_or("missing first-seven mode")?,
        })
    }
    fn probability(&self, features: [i32; N]) -> f64 {
        let score = self
            .weights
            .iter()
            .zip(features)
            .map(|(w, x)| w * f64::from(x))
            .sum::<f64>();
        1.0 / (1.0 + (-score).exp())
    }
    fn accepts(&self, hand: &[Card], play: bool) -> bool {
        (!self.veto_only || keep(hand))
            && self.probability(first_seven(hand, play)) >= self.threshold
    }
}

fn first_seven(hand: &[Card], play: bool) -> [i32; N] {
    let mut out = [0; N];
    let sources = hand.iter().filter(|c| c.source).count();
    let lands = hand.iter().filter(|c| c.land).count();
    let colors = hand
        .iter()
        .filter(|c| c.source)
        .fold(0, |m, c| m | c.colors);
    let flexible = hand.iter().any(|c| c.source && c.colors == 0);
    let mut needed = 0;
    out[lands] = 1;
    out[8] = play as i32;
    out[9] = (play && lands <= 2) as i32;
    out[10] = (play && lands >= 5) as i32;
    out[11] = colors.count_ones() as i32;
    out[12] = flexible as i32;
    out[13] = (sources - lands) as i32;
    for c in hand.iter().filter(|c| !c.source) {
        needed |= c.colors;
        let matched = flexible || c.colors & !colors == 0;
        let ready = c.cost <= sources && matched;
        out[14 + c.cost.saturating_sub(1).min(4)] += 1;
        out[19] += ready as i32;
        out[20] += (ready && c.cost <= 2) as i32;
        out[21] += (ready && c.threat) as i32;
        out[22] += (ready && c.draw) as i32;
        out[23] += (!matched && c.cost <= 3) as i32;
        out[24] += (matched && c.cost == sources + 1) as i32;
        out[25] += c.draw as i32;
    }
    out[26] = (needed & !colors).count_ones() as i32;
    out[27] = (out[19] == 0) as i32;
    out[28] = (out[20] == 0) as i32;
    out[29] = (lands <= 2 && out[19] == 0) as i32;
    out[30] = (lands >= 5 && out[22] > 0) as i32;
    out[31] = (out[19] >= 2) as i32;
    out
}

// Use exactly the same actor-only representation in training and at inference.
#[cfg(not(target_arch = "wasm32"))]
pub fn visible_seven(g: &GameState, p: PlayerId) -> Option<[i32; N]> {
    let v = inspect(g, p)?;
    (v.len() == 7).then(|| {
        first_seven(
            &v.into_iter().map(|x| x.1).collect::<Vec<_>>(),
            g.turn.active_player == p,
        )
    })
}

// Compile every distinct face once. Input rows contain only a play/draw bit
// and seven face indices. Training labels live in a different file.
#[cfg(not(target_arch = "wasm32"))]
pub fn human_probe(
    input: &serde_json::Value,
    model: &crate::policy::Model,
    mut writer: impl std::io::Write,
    compile: impl Fn(&str, &str) -> Result<crate::CardDefinition, String>,
) -> Result<(), String> {
    use serde_json::json;
    let cards = input["cards"].as_object().ok_or("expected cards")?;
    let mut names = cards.keys().collect::<Vec<_>>();
    names.sort();
    let mut table = Vec::new();
    for n in names {
        let def = compile(n, cards[n].as_str().ok_or("missing text")?)?;
        let mut game = GameState::new(vec!["pilot".into(), "foe".into()], 20);
        let p = PlayerId::from_index(0);
        let id = game.create_object_from_definition(&def, p, Zone::Hand);
        table.push(details(&game, id).ok_or("cannot extract opening features")?);
    }
    for row in input["hands"].as_array().ok_or("expected hands")? {
        let raw: [usize; 8] = serde_json::from_value(row.clone()).map_err(|e| e.to_string())?;
        if raw[0] > 1 {
            return Err("invalid play/draw".into());
        }
        let hand = raw[1..]
            .iter()
            .map(|&i| table.get(i).copied().ok_or("invalid face"))
            .collect::<Result<Vec<_>, _>>()?;
        let play = raw[0] == 1;
        let xs = first_seven(&hand, play);
        let head = model.human_opening;
        let accepted = head.map_or_else(|| keep(&hand), |h| h.accepts(&hand, play));
        writeln!(
            writer,
            "{}",
            json!([
                xs,
                keep(&hand),
                curve_keep(&hand),
                head.map(|h| h.probability(xs)),
                accepted
            ])
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod first_seven_tests {
    use super::*;
    #[test]
    fn invalid_classifier_parameters_are_rejected() {
        let mut v = serde_json::json!({"weights":[0.0],"veto_only":false,"threshold":0.5,"schema":"first-seven-v1"});
        assert!(HumanHead::parse(&v).is_err());
        v["weights"] = serde_json::json!(vec![0.; 32]);
        assert!(HumanHead::parse(&v).is_ok());
        for x in [0., 1., 2.] {
            v["threshold"] = serde_json::json!(x);
            assert!(HumanHead::parse(&v).is_err());
        }
        v["threshold"] = serde_json::json!(0.5);
        v["weights"][4] = serde_json::json!(1e10);
        assert!(HumanHead::parse(&v).is_err());
    }
    #[test]
    fn identical_visible_hands_agree_and_redraws_use_existing_rule() {
        let mut weights = [0.; 32];
        weights[8] = 2.;
        let plan = Plan {
            human: Some(HumanHead {
                weights,
                threshold: 0.75,
                veto_only: false,
            }),
            ..Default::default()
        };
        let [p, q] = [0, 1].map(PlayerId::from_index);
        let deck = crate::deck(true);
        for i in 0..2 {
            let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
            for c in deck.iter().take(7) {
                g.create_object_from_definition(c, p, Zone::Hand);
            }
            for (j, c) in deck.iter().cycle().skip(8 * i).take(10).enumerate() {
                g.create_object_from_definition(
                    c,
                    q,
                    if j < 7 { Zone::Hand } else { Zone::Library },
                );
                g.create_object_from_definition(c, p, Zone::Library);
            }
            g.turn.active_player = p;
            assert!(!wants_redraw(&g, p, plan, true));
            g.turn.active_player = q;
            assert!(wants_redraw(&g, p, plan, true));
            assert_eq!(
                wants_redraw(&g, p, plan, false),
                wants_redraw(&g, p, Plan::default(), false)
            );
        }
    }
    #[test]
    fn classifier_is_permutation_invariant_and_checks_mana() {
        let mut cards = [Card {
            colors: 1,
            cost: 2,
            threat: true,
            ..Default::default()
        }; 7];
        cards[..2].fill(Card {
            source: true,
            land: true,
            colors: 2,
            ..Default::default()
        });
        let xs = first_seven(&cards, false);
        assert_eq!(xs[2], 1);
        assert_eq!(xs[19], 0);
        cards[0].colors = 1;
        let xs = first_seven(&cards, false);
        assert_eq!(xs[19], 5);
        cards.reverse();
        assert_eq!(xs, first_seven(&cards, false));
        let veto = HumanHead {
            weights: [0.; 32],
            veto_only: true,
            threshold: 0.4,
        };
        assert!(!veto.accepts(&[Card::default(); 7], false));
    }
}

// Signed expected change from replacing a baseline keep with a redraw.
// This gate can only cancel the extra first-hand redraw proposed by
// development-v1. It never changes subsequent mulligans or bottoming.
#[derive(Clone, Copy)]
pub struct RedrawValue {
    bias: f64,
    weights: [f64; N],
}

impl RedrawValue {
    pub fn parse(v: &serde_json::Value) -> Result<Self, String> {
        if v["schema"] != "redraw-difference-v1" {
            return Err("unknown redraw value schema".into());
        }
        let bias = v["bias"].as_f64().ok_or("need redraw bias")?;
        let weights: [f64; N] =
            serde_json::from_value(v["weights"].clone()).map_err(|e| e.to_string())?;
        if weights
            .iter()
            .chain([&bias])
            .any(|w| !w.is_finite() || w.abs() > 5.0)
        {
            return Err("invalid redraw coefficient".into());
        }
        Ok(Self { bias, weights })
    }
    fn prefers_redraw(&self, x: [i32; N]) -> bool {
        self.weights
            .iter()
            .zip(x)
            .fold(self.bias, |s, (a, b)| s + a * f64::from(b))
            > 0.
    }
}

// Opening-seven override only for colorless Nexus shells. Recognize mana
// already in hand and avoid treating a Key without a rock as acceleration.
fn nexus_redraw(g: &GameState, hand: &[(ObjectId, Card)]) -> Option<bool> {
    let names = hand
        .iter()
        .map(|(id, _)| g.object(*id).map(|o| o.name.as_str()))
        .collect::<Option<Vec<_>>>()?;
    let lands = hand.iter().filter(|(_, c)| c.land).count();
    let sources = hand.iter().filter(|(_, c)| c.source).count();
    nexus_decision(&names, lands, sources)
}
fn nexus_decision(names: &[&str], lands: usize, sources: usize) -> Option<bool> {
    if names.len() != 7 || !(1..=2).contains(&lands) {
        return None;
    }
    let has = |s: &str| names.contains(&s);
    let pair = has("Planar Nexus") && has("Urza's Tower");
    let dual = names
        .iter()
        .filter(|&&s| matches!(s, "Ancient Tomb" | "City of Traitors"))
        .count();
    let available = sources + dual + 2 * usize::from(pair);
    let rock = available >= 2 && has("Grim Monolith");
    let four = has("The One Ring") || has("Karn, the Great Creator") || has("Mystic Forge");
    // Tomb can cast Monolith on turn one and untap next turn.
    if (four && (available >= 4 || (rock && dual > 0)))
        || (has("Trinisphere") && (available >= 3 || rock))
    {
        return Some(false);
    }
    if rock
        || available >= 3
        || has("Giant's Boulder")
        || (available >= 2 && (has("Chalice of the Void") || has("Expedition Map")))
    {
        return None;
    }
    Some(true)
}

#[test]
fn nexus_hand_needs_real_mana_or_a_way_to_find_it() {
    let mut hand = [
        "Planar Nexus",
        "Urza's Tower",
        "The One Ring",
        "Manifold Key",
        "Voltaic Key",
        "Karn, the Great Creator",
        "Ugin, Eye of the Storms",
    ];
    assert_eq!(nexus_decision(&hand, 2, 2), Some(false));
    hand[0] = "Urza's Mine";
    assert_eq!(nexus_decision(&hand, 2, 2), Some(true));
    hand[3] = "Expedition Map";
    assert_eq!(nexus_decision(&hand, 2, 2), None);
    hand[0] = "Ancient Tomb";
    hand[1] = "Grim Monolith";
    assert_eq!(nexus_decision(&hand, 1, 1), Some(false));
    hand.reverse();
    assert_eq!(nexus_decision(&hand, 1, 1), Some(false));
    assert_eq!(nexus_decision(&hand[..6], 1, 1), None);
}

fn development_redraw(
    g: &GameState,
    p: PlayerId,
    hand: &[(ObjectId, Card)],
    cards: &[Card],
    head: Option<RedrawValue>,
) -> bool {
    if !keep(cards) {
        return true;
    }
    if development_keep(g, hand) {
        return false;
    }
    head.is_none_or(|v| v.prefers_redraw(first_seven(cards, g.turn.active_player == p)))
}

#[cfg(test)]
mod development_tests {
    use super::*;
    #[test]
    fn early_threat_requirement_depends_on_registered_curve() {
        use crate::finishers::tests::{compile, land, puzzle};
        let p = PlayerId::from_index(0);
        let forest = land("Forest", crate::Subtype::Forest);
        let large = compile("Large", "Mana cost: {6}\nType: Creature — Beast\nPower/Toughness: 6/6");
        let small = compile("Small", "Mana cost: {G}\nType: Creature — Beast\nPower/Toughness: 1/1");
        let mut hand = vec![forest.clone(); 3];
        hand.extend(vec![large; 4]);
        let (g, _) = puzzle(&hand, &[], &[]);
        let mut deck = hand.clone();
        deck.extend(vec![small.clone(); 16]);
        let lists = crate::interaction::Lists::new([&deck, &[]]);
        assert_eq!(competitive_redraw(&g, p, &lists), Some(true));
        deck.pop();
        let slower = crate::interaction::Lists::new([&deck, &[]]);
        assert_eq!(competitive_redraw(&g, p, &slower), None);
        hand[6] = small;
        let (ready, _) = puzzle(&hand, &[], &[]);
        assert_eq!(competitive_redraw(&ready, p, &lists), None);
    }

    #[test]
    fn redraw_value_rejects_invalid_and_tied_predictions() {
        let mut v = serde_json::json!({"schema":"redraw-difference-v1","bias":0,"weights":[1]});
        assert!(RedrawValue::parse(&v).is_err());
        v["weights"] = serde_json::json!(vec![0.; N]);
        v["weights"][8] = serde_json::json!(0.5);
        let head = RedrawValue::parse(&v).unwrap();
        let mut x = [0; N];
        assert!(!head.prefers_redraw(x));
        x[8] = 1;
        assert!(head.prefers_redraw(x));
        v["bias"] = serde_json::json!(6);
        assert!(RedrawValue::parse(&v).is_err());
    }
    #[test]
    fn two_colors_require_separate_sources_and_allow_reassignment() {
        assert!(!payable(&[2, 2], &[2, 4], 0));
        assert!(!payable(&[2, 4], &[6, 0], 0));
        assert!(payable(&[2, 4], &[6, 2], 0));
        assert!(payable(&[2, 2], &[6, 2], 0));
        assert!(payable(&[], &[], 0));
    }
    #[test]
    fn color_stranded_seven_changes_only_the_first_mulligan() {
        use crate::finishers::tests::{compile, land, puzzle};
        let p = PlayerId::from_index(0);
        let swamp = land("Swamp", crate::Subtype::Swamp);
        let island = land("Island", crate::Subtype::Island);
        let answer = compile(
            "Double Blue",
            "Mana cost: {U}{U}\nType: Instant\nCounter target spell.",
        );
        let expensive = compile(
            "Large",
            "Mana cost: {6}\nType: Creature — Beast\nPower/Toughness: 6/6",
        );
        let (mut g, _) = puzzle(
            &[
                island.clone(),
                swamp,
                answer,
                expensive.clone(),
                expensive.clone(),
                expensive.clone(),
                expensive,
            ],
            &[],
            &[],
        );
        let plan = Plan {
            development: true,
            ..Default::default()
        };
        assert!(!wants_redraw(&g, p, Plan::default(), true));
        assert!(wants_redraw(&g, p, plan, true));
        assert!(!wants_redraw(&g, p, plan, false));
        let cancel = Plan {
            redraw_value: Some(RedrawValue {
                bias: -1.,
                weights: [0.; N],
            }),
            ..plan
        };
        assert!(!wants_redraw(&g, p, cancel, true));
        assert_eq!(visible_seven(&g, p).unwrap()[8], 1);
        g.create_object_from_definition(&island, p, Zone::Library);
        g.create_object_from_definition(&island, PlayerId::from_index(1), Zone::Hand);
        assert!(wants_redraw(&g, p, plan, true));
        let id = g.players[p.index()]
            .hand
            .iter()
            .copied()
            .find(|&id| g.object(id).unwrap().name.as_str() == "Swamp")
            .unwrap();
        g.move_object_by_game_rule(id, Zone::Graveyard).unwrap();
        g.create_object_from_definition(&island, p, Zone::Hand);
        assert!(!wants_redraw(&g, p, plan, true));
    }
}

pub(crate) fn scratch_redraw(
    g: &mut GameState,
    p: PlayerId,
    seed: u64,
    mut pick: impl FnMut(&GameState, &[crate::port::Item]) -> usize,
) -> Result<usize, String> {
    use crate::port::Item;
    let mut rng = Rng(seed ^ 0x26bf12a438dda12a ^ ((p.index() as u64) << 62));
    let mut n = 0;
    while n < 7 {
        if pick(g, &[Item::Yes(false), Item::Yes(true)]) == 0 {
            break;
        }
        n += 1;
        let hand = g.players[p.index()].hand.to_vec();
        for id in hand {
            g.move_object_by_game_rule(id, Zone::Library)
                .ok_or("mulligan return failed")?;
        }
        let mut order = g.players[p.index()].library.to_vec();
        for i in (1..order.len()).rev() {
            order.swap(i, (rng.next() % (i as u64 + 1)) as usize);
        }
        if !g.set_player_library_order_with_audit(p, order, "test mulligan")
            || g.draw_cards(p, 7).len() != 7
        {
            return Err("mulligan shuffle failed".into());
        }
    }
    if n > 0 {
        let mut cards: Vec<_> = g.players[p.index()]
            .hand
            .iter()
            .copied()
            .map(Item::Card)
            .collect();
        let mut selected = Vec::new();
        for _ in 0..n {
            let i = if cards.len() == 1 { 0 } else { pick(g, &cards) };
            let Item::Card(id) = cards.remove(i) else {
                unreachable!()
            };
            selected.push(id);
        }
        for id in selected {
            let card = g
                .move_object_by_game_rule(id, Zone::Library)
                .ok_or("bottom failed")?;
            if !g.move_library_card_to_bottom(p, card, "mulligan") {
                return Err("invalid bottom".into());
            }
        }
    }
    Ok(n)
}
