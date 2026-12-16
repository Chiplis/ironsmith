//! Experimental v28. Reserve the library-exile spell for the Oracle
//! trigger, and sequence impulse draw and rituals into a trampling threat.
use crate::{Agent, GameState, PlayerId, Seat, Zone};
use ironsmith::{
    ObjectId,
    decision::LegalAction,
    decisions::context::{SelectObjectsContext, TextInputContext},
    game_state::Phase,
};

const ORACLE: &str = "Thassa's Oracle";
const CONSULT: &str = "Demonic Consultation";
const STORM: &str = "Seize the Storm";
const HASTE: &str = "First Day of Class";
pub fn enabled(a: &Agent<'_>, p: PlayerId) -> bool {
    matches!(a.seats[p.index()],Seat::Network(m) if m.finishers)
}
fn card(g: &GameState, id: ObjectId) -> Option<&str> {
    if g.is_face_down(id) {
        return None;
    }
    Some(g.object(id)?.name.as_str())
}
fn hand(g: &GameState, p: PlayerId, name: &str) -> bool {
    g.players[p.index()]
        .hand
        .iter()
        .any(|&id| card(g, id) == Some(name))
}
fn trigger(g: &GameState, p: PlayerId) -> bool {
    g.stack.iter().any(|e| {
        e.controller == p && e.ability_id.is_some() && card(g, e.object_id) == Some(ORACLE)
    })
}
fn has_oracle(a: &Agent<'_>, p: PlayerId) -> bool {
    a.lists.starting()[p.index()].contains_key(ORACLE)
}
pub fn answer(a: &Agent<'_>, g: &GameState, c: &TextInputContext) -> Option<String> {
    if card(g, c.source?) != Some(CONSULT) || !trigger(g, c.player) {
        return None;
    }
    let deck = &a.lists.starting()[c.player.index()];
    if deck.is_empty() {
        return None;
    }
    // Only name cards absent from the public starting list. Never inspect
    // even the actor's own hidden library to choose a name.
    [
        "Plains",
        "Forest",
        "Mountain",
        "Swamp",
        "Island",
        "Grizzly Bears",
        "Llanowar Elves",
        "Lightning Bolt",
        "Serra Angel",
    ]
    .into_iter()
    .find(|s| !deck.contains_key(*s) && c.allows_card_name(g, s))
    .map(str::to_owned)
}
fn fuel(g: &GameState, p: PlayerId) -> usize {
    g.players[p.index()]
        .graveyard
        .iter()
        .filter(|&&k| {
            g.object(k).is_some_and(|o| {
                o.card_types.contains(&crate::CardType::Instant)
                    || o.card_types.contains(&crate::CardType::Sorcery)
            })
        })
        .count()
}
fn mana(g: &GameState, p: PlayerId) -> usize {
    crate::interaction::mana_up(g, p.index()) + g.players[p.index()].mana_pool.total() as usize
}
pub fn allow(a: &Agent<'_>, g: &GameState, p: PlayerId, action: &LegalAction) -> bool {
    let LegalAction::CastSpell { spell_id, .. } = *action else {
        return true;
    };
    match card(g, spell_id) {
        Some(CONSULT) if has_oracle(a, p) => false, // planned only in response to the trigger
        Some(ORACLE) if hand(g, p, CONSULT) && g.players[p.index()].library.len() > 2 => {
            mana(g, p) >= 3
        }
        Some("Doomsday") if hand(g, p, CONSULT) && hand(g, p, ORACLE) => false,
        Some(STORM) if fuel(g, p) == 0 => false,
        Some("Seething Song" | "Desperate Ritual")
            if a.lists.starting()[p.index()].contains_key(STORM) =>
        {
            false
        }
        _ => true,
    }
}

pub fn priority<'a>(
    a: &Agent<'_>,
    g: &GameState,
    p: PlayerId,
    legal: impl Iterator<Item = &'a LegalAction>,
) -> Option<(LegalAction, &'static str)> {
    let mine = &a.lists.starting()[p.index()];
    if !mine.contains_key(ORACLE) && !mine.contains_key(STORM) {
        return None;
    }
    let casts: Vec<_> = legal
        .filter_map(|action| {
            let LegalAction::CastSpell { spell_id, .. } = *action else {
                return None;
            };
            Some((card(g, spell_id)?, action))
        })
        .collect();
    let find = |wanted: &str| {
        casts
            .iter()
            .find(|(s, _)| *s == wanted)
            .map(|(_, act)| (*act).clone())
    };
    if !g.stack.is_empty() {
        if g.stack.last().is_some_and(|e| {
            e.controller == p && e.ability_id.is_some() && card(g, e.object_id) == Some(ORACLE)
        }) && g.players[p.index()].library.len() > 2
        {
            return find(CONSULT).map(|act| (act, "oracle_response"));
        }
        return None;
    }
    if g.turn.active_player != p || !matches!(g.turn.phase, Phase::FirstMain | Phase::NextMain) {
        return None;
    }
    let available = mana(g, p);
    if hand(g, p, CONSULT)
        && available >= 3
        && let Some(act) = find(ORACLE)
    {
        return Some((act, "oracle_pair"));
    }
    if !mine.contains_key(STORM) {
        return None;
    }
    let spells = fuel(g, p);
    let storm = find(STORM);
    if g.turn.phase == Phase::FirstMain
        && spells >= 2
        && hand(g, p, STORM)
        && available >= 7
        && let Some(act) = find(HASTE)
    {
        return Some((act, "storm_haste"));
    }
    if spells >= 2
        && let Some(act) = storm
    {
        return Some((act, "storm_token"));
    }
    // A ritual converting mana into a larger spell needs a follow-up.
    let target = if hand(g, p, STORM) && spells >= 1 {
        5
    } else if hand(g, p, "Glimpse the Impossible") || hand(g, p, "Crossover Collaboration") {
        3
    } else {
        0
    };
    if available < target {
        for (ritual, net) in [("Seething Song", 2), ("Desperate Ritual", 1)] {
            if let Some(act) = find(ritual)
                && (available + net >= target
                    || (ritual == "Desperate Ritual"
                        && hand(g, p, "Seething Song")
                        && available + net >= 3))
            {
                return Some((act, "storm_ritual"));
            }
        }
    }
    for draw in [
        "Manamorphose",
        "Glimpse the Impossible",
        "Wrenn's Resolve",
        "Reckless Impulse",
        "Crossover Collaboration",
    ] {
        if let Some(act) = find(draw) {
            return Some((act, "storm_draw"));
        }
    }
    None
}

// The tutor chooses only among the cards actually revealed to its controller.
pub fn pile(g: &GameState, c: &SelectObjectsContext) -> Option<Vec<ObjectId>> {
    if card(g, c.source?) != Some("Doomsday")
        || c.min != 5
        || c.max != Some(5)
        || c.cost_payment.is_some()
        || c.aggregate_constraint.is_some()
    {
        return None;
    }
    let mut cards = vec![];
    for v in c.candidates.iter().filter(|v| v.legal) {
        let o = g.object(v.id)?;
        if o.owner != c.player || !matches!(o.zone, Zone::Library | Zone::Graveyard) {
            return None;
        }
        let label = card(g, v.id)?;
        let score = match label {
            ORACLE if !hand(g, c.player, ORACLE) => 100,
            CONSULT => 90,
            "Ancestral Recall" | "Black Lotus" => 80,
            "Gitaxian Probe" | "Street Wraith" => 65,
            "Ponder" | "Preordain" | "Brainstorm" => 60,
            "Island" | "Underground Sea" | "Mox Sapphire" => 40,
            _ => 1,
        };
        cards.push((score, label, v.id));
    }
    cards.sort_by_key(|&(score, label, _)| (std::cmp::Reverse(score), label));
    let mut chosen = vec![];
    for distinct in [true, false] {
        for &(_, label, id) in &cards {
            if chosen.len() == 5 {
                break;
            }
            if chosen.contains(&id) || distinct && chosen.iter().any(|&k| card(g, k) == Some(label))
            {
                continue;
            }
            chosen.push(id);
        }
    }
    (chosen.len() == 5
        && c.selection_satisfies_alternatives(&chosen)
        && c.selection_satisfies_relation_filter(g, &chosen))
    .then_some(chosen)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{
        CardDefinition, CardDefinitionBuilder as Builder, CardId, CardType, Model, Subtype,
        interaction::Lists,
    };
    use serde_json::json;
    fn model() -> Model {
        test_model("finishers", "finishers-v1")
    }
    pub(crate) fn test_model(key: &str, kind: &str) -> Model {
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
        data[key] = json!(kind);
        Model::parse(&data).unwrap()
    }
    pub(crate) fn compile(name: &str, text: &str) -> CardDefinition {
        ironsmith_compiler_runtime::compile_to_runtime_definition(name, text, false).unwrap()
    }
    pub(crate) fn land(title: &str, t: Subtype) -> CardDefinition {
        Builder::new(CardId::new(), title)
            .card_types(vec![CardType::Land])
            .subtypes(vec![t])
            .build()
    }
    fn oracle() -> CardDefinition {
        compile(
            ORACLE,
            "Mana cost: {U}{U}\nType: Creature — Merfolk Wizard\nPower/Toughness: 1/3\nWhen this creature enters, look at the top X cards of your library, where X is your devotion to blue. Put up to one of them on top of your library and the rest on the bottom of your library in a random order. If X is greater than or equal to the number of cards in your library, you win the game.",
        )
    }
    fn consult() -> CardDefinition {
        compile(
            CONSULT,
            "Mana cost: {B}\nType: Instant\nChoose a card name. Exile the top six cards of your library, then reveal cards from the top of your library until you reveal a card with the chosen name. Put that card into your hand and exile all other cards revealed this way.",
        )
    }
    pub(crate) fn puzzle(
        cards: &[CardDefinition],
        lands: &[CardDefinition],
        grave: &[CardDefinition],
    ) -> (GameState, [Vec<CardDefinition>; 2]) {
        let p = PlayerId::from_index(0);
        let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
        let mut decks = [vec![], vec![]];
        for (i, deck) in decks.iter_mut().enumerate() {
            let basic = land("Forest", Subtype::Forest);
            for _ in 0..16 {
                g.create_object_from_definition(
                    &basic,
                    PlayerId::from_index(i as u8),
                    Zone::Library,
                );
                deck.push(basic.clone());
            }
        }
        for (defs, zone) in [
            (cards, Zone::Hand),
            (lands, Zone::Battlefield),
            (grave, Zone::Graveyard),
        ] {
            for d in defs {
                g.create_object_from_definition(d, p, zone);
                decks[0].push(d.clone());
            }
        }
        (g, decks)
    }
    #[test]
    fn consultation_waits_for_oracle_then_wins() {
        let (g, d) = puzzle(
            &[consult(), oracle()],
            &[
                land("Island", Subtype::Island),
                land("Island", Subtype::Island),
                land("Swamp", Subtype::Swamp),
            ],
            &[],
        );
        let m = model();
        let mut a = Agent::new([Seat::Network(&m); 2], 17, false);
        a.spells = true;
        a.planner.load([&d[0], &d[1]]);
        a.prompts.trace = true;
        let result = crate::duel::play((g, Lists::new([&d[0], &d[1]])), &mut a);
        assert!(
            matches!(result, Ok(Some(0))) && a.prompts.turn == 1,
            "{result:?} turn {} {:?}",
            a.prompts.turn,
            a.events[0]
        );
        for k in ["oracle_pair", "oracle_response", "oracle_name"] {
            assert_eq!(a.events[0].get(k), Some(&1));
        }
    }
    #[test]
    fn rituals_fund_seize_the_storm() {
        let song = compile(
            "Seething Song",
            "Mana cost: {2}{R}\nType: Instant\nAdd {R}{R}{R}{R}{R}.",
        );
        let seize = compile(
            STORM,
            "Mana cost: {4}{R}\nType: Sorcery\nCreate a red Elemental creature token with trample and \"This token's power and toughness are each equal to the number of instant and sorcery cards in your graveyard plus the number of cards with flashback you own in exile.\"\nFlashback {6}{R}",
        );
        let (g, d) = puzzle(
            &[song.clone(), seize],
            &vec![land("Mountain", Subtype::Mountain); 3],
            &vec![song; 4],
        );
        let m = model();
        let mut a = Agent::new([Seat::Network(&m); 2], 14, false);
        a.spells = true;
        a.planner.load([&d[0], &d[1]]);
        a.prompts.trace = true;
        let result = crate::duel::play((g, Lists::new([&d[0], &d[1]])), &mut a);
        assert!(
            matches!(result, Ok(Some(0))),
            "{result:?} {:?}",
            a.events[0]
        );
        for k in ["storm_ritual", "storm_token"] {
            assert!(a.events[0].contains_key(k), "{:?}", a.events[0]);
        }
    }
}
