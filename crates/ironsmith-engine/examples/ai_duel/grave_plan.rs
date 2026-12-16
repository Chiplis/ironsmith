//! Assemble the discard and return line from the open list and actor's hand.
//! Never inspect an opponent's hand or any part of a library.
use crate::{Agent, GameState, PlayerId, Seat, Zone};
use ironsmith::{
    ObjectId,
    decision::LegalAction,
    decisions::context::{SelectObjectsContext, TargetsContext},
    game_state::{Phase, Step, Target},
    targeting::validate_flat_target_assignment,
};
use ironsmith_core::Supertype;
// Successive checkpoints include the earlier decisions. The default is
// deliberately inert for existing networks and hand-authored opponents.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Plan {
    Off,
    Discard,
    Single,
    Flicker,
    Thought,
    Opener,
    Timing,
}
impl Plan {
    pub fn parse(value: Option<&serde_json::Value>) -> Result<Self, String> {
        match value {
            None => Ok(Self::Off),
            Some(v) => match v.as_str() {
                Some("discard-v1") => Ok(Self::Discard),
                Some("single-v1") => Ok(Self::Single),
                Some("flicker-v1") => Ok(Self::Flicker),
                Some("thought-v1") => Ok(Self::Thought),
                Some("opener-v1") => Ok(Self::Opener),
                Some("timing-v1") => Ok(Self::Timing),
                _ => Err("unknown graveyard plan".into()),
            },
        }
    }
}
fn plan(a: &Agent<'_>, p: PlayerId) -> Plan {
    match a.seats[p.index()] {
        Seat::Network(m) => m.grave_plan,
        _ => Plan::Off,
    }
}
const GORYO: &str = "Goryo's Vengeance";
const PERSIST: &str = "Persist";
const FROG: &str = "Psychic Frog";
// These masks are used only on this player's own opening cards. Build
// each mask before comparing potential London bottom selections.
const RETURN: u8 = 1;
const BODY: u8 = 2;
const OUTLET: u8 = 4;
const DIG: u8 = 8;
const DISRUPT: u8 = 16;
const VALUE: u8 = 32;
pub fn opener_role(g: &GameState, id: ObjectId) -> u8 {
    match name(g, id) {
        Some(GORYO) => RETURN,
        Some("Atraxa, Grand Unifier" | "Griselbrand" | "Koma, World-Eater") => BODY,
        Some(FROG) => OUTLET | VALUE,
        Some("Faithful Mending" | "Faithless Looting") => DIG | OUTLET,
        Some("Thoughtseize") => OUTLET | DISRUPT,
        Some("Fallaji Archaeologist" | "Quantum Riddler") => DIG,
        Some(
            "Prismatic Ending"
            | "Solitude"
            | "Fatal Push"
            | "Force of Negation"
            | "March of Otherworldly Light",
        ) => DISRUPT,
        _ => 0,
    }
}
pub fn keep(mask: u8, lands: usize) -> bool {
    let full = RETURN | BODY | OUTLET;
    (2..=4).contains(&lands)
        && (mask & full == full
            || mask & (DIG | VALUE) != 0
            || (mask & DISRUPT != 0 && mask & RETURN != 0))
}
pub fn retention(mask: u8, lands: usize) -> i32 {
    if lands < 2 {
        return -50;
    }
    let full = RETURN | BODY | OUTLET;
    i32::from(mask & full == full) * 80
        + i32::from(mask & RETURN != 0) * 12
        + i32::from(mask & BODY != 0) * 9
        + i32::from(mask & (DIG | VALUE) != 0) * 8
        + i32::from(mask & OUTLET != 0) * 6
}
fn supported(a: &Agent<'_>, p: PlayerId) -> bool {
    let deck = &a.lists.starting()[p.index()];
    [GORYO, PERSIST]
        .into_iter()
        .map(|k| deck.get(k).copied().unwrap_or(0))
        .sum::<usize>()
        >= 2
}
pub fn enabled(a: &Agent<'_>, p: PlayerId) -> bool {
    plan(a, p) >= Plan::Discard && supported(a, p)
}
fn name(g: &GameState, id: ObjectId) -> Option<&str> {
    if g.is_face_down(id) {
        return None;
    }
    Some(g.object(id)?.name.as_str())
}
fn has(g: &GameState, p: PlayerId, s: &str) -> bool {
    g.players[p.index()]
        .hand
        .iter()
        .any(|&id| name(g, id) == Some(s))
}
fn payload(g: &GameState, p: PlayerId, id: ObjectId, spell: &str) -> Option<i32> {
    let o = g.object(id)?;
    if g.is_face_down(id)
        || o.owner != p
        || !matches!(o.zone, Zone::Hand | Zone::Graveyard)
        || !o.is_creature()
    {
        return None;
    }
    if o.has_supertype(Supertype::Legendary) != (spell == GORYO) {
        return None;
    }
    let mv = o.mana_cost.as_ref()?.mana_value() as i32;
    if mv < 5 || o.toughness().is_some_and(|n| n <= 1 && spell == PERSIST) {
        return None;
    }
    let extra = match o.name.as_str() {
        "Atraxa, Grand Unifier" | "Archon of Cruelty" => 14,
        "Griselbrand" if g.players[p.index()].life > 7 => 10,
        _ => 0,
    };
    Some(mv + o.power().unwrap_or(0) + extra)
}
fn available(g: &GameState, p: PlayerId, spell: &str) -> bool {
    g.players[p.index()]
        .graveyard
        .iter()
        .any(|&id| payload(g, p, id, spell).is_some())
}
fn setup(a: &Agent<'_>, g: &GameState, p: PlayerId, id: ObjectId) -> Option<i32> {
    [GORYO, PERSIST]
        .into_iter()
        .filter(|s| a.lists.starting()[p.index()].contains_key(*s))
        .filter_map(|s| Some(payload(g, p, id, s)? + if has(g, p, s) { 50 } else { 0 }))
        .max()
}
// Track the physical card across zone changes until the upcoming own end
// step. The handle is private to this seat. Only use it on our battlefield.
pub fn blink_enabled(a: &Agent<'_>, p: PlayerId) -> bool {
    plan(a, p) >= Plan::Flicker && supported(a, p)
}
pub fn remember(a: &mut Agent<'_>, g: &GameState, c: &TargetsContext, t: Target) {
    if !blink_enabled(a, c.player) || name(g, c.source) != Some(GORYO) {
        return;
    }
    if let Target::Object(id) = t
        && let Some(o) = g.object(id)
    {
        a.temporary[c.player.index()] = Some((
            o.stable_id.object_id(),
            g.turn.turn_number + u32::from(g.turn.active_player != c.player),
        ));
    }
}
fn present(a: &Agent<'_>, g: &GameState, p: PlayerId) -> Option<ObjectId> {
    let (key, until) = a.temporary[p.index()]?;
    if g.turn.turn_number > until {
        return None;
    }
    g.battlefield.iter().copied().find(|&id| {
        !g.is_face_down(id)
            && g.object(id).is_some_and(|o| {
                o.stable_id.object_id() == key
                    && o.owner == p
                    && g.controller_of(o) == p
                    && o.is_creature()
            })
    })
}
pub fn blink_target(a: &Agent<'_>, g: &GameState, c: &TargetsContext) -> Option<Target> {
    if name(g, c.source) != Some("Ephemerate") {
        return None;
    }
    let [req] = c.requirements.as_slice() else {
        return None;
    };
    let t = Target::Object(present(a, g, c.player)?);
    (req.min_targets == 1
        && req.max_targets == Some(1)
        && req.legal_targets.contains(&t)
        && validate_flat_target_assignment(&c.requirements, &[t]))
    .then_some(t)
}
pub fn blink<'a>(
    a: &Agent<'_>,
    g: &GameState,
    p: PlayerId,
    actions: impl Iterator<Item = &'a LegalAction>,
) -> Option<(&'a LegalAction, &'static str)> {
    let id = present(a, g, p)?;
    let threat = g
        .stack
        .last()
        .is_some_and(|s| s.controller != p && s.targets.contains(&Target::Object(id)));
    if !threat
        && (!g.stack.is_empty()
            || g.turn.active_player != p
            || !matches!(g.turn.phase, Phase::FirstMain | Phase::NextMain))
    {
        return None;
    }
    let mut pass = None;
    let mut save = None;
    for act in actions {
        match act {
            LegalAction::PassPriority => pass = Some(act),
            LegalAction::CastSpell { spell_id, .. } if name(g, *spell_id) == Some("Ephemerate") => {
                save = Some(act)
            }
            _ => {}
        }
    }
    let save = save?;
    if threat {
        return Some((save, "blink_protect"));
    }
    if g.turn.phase == Phase::FirstMain {
        // Keep the creature's haste and reserve the payment until after combat.
        return pass.map(|act| (act, "hold_blink"));
    }
    Some((save, "blink_save"))
}

pub fn decline_splice(a: &Agent<'_>, g: &GameState, c: &SelectObjectsContext) -> bool {
    plan(a, c.player) >= Plan::Single
        && c.min == 0
        && c.cost_payment.is_none()
        && c.source.and_then(|id| name(g, id)) == Some(GORYO)
        && c.description.starts_with("Reveal cards to splice onto ")
}

// Spend two life and a disruption spell only with both pieces in hand.
// Do not do this for a speculative draw or if a return is already live.
fn self_setup(a: &Agent<'_>, g: &GameState, p: PlayerId) -> bool {
    if plan(a, p) < Plan::Thought || !enabled(a, p) || g.players[p.index()].life <= 5 {
        return false;
    }
    let held = |s: &str| has(g, p, s);
    if [GORYO, PERSIST]
        .iter()
        .any(|s| held(s) && available(g, p, s))
    {
        return false;
    }
    [GORYO, PERSIST].iter().any(|s| {
        held(s)
            && g.players[p.index()]
                .hand
                .iter()
                .any(|&id| payload(g, p, id, s).is_some())
    })
}
pub fn self_target(a: &Agent<'_>, g: &GameState, c: &TargetsContext) -> Option<Target> {
    let [req] = c.requirements.as_slice() else {
        return None;
    };
    let t = Target::Player(c.player);
    (name(g, c.source) == Some("Thoughtseize")
        && req.min_targets == 1
        && req.max_targets == Some(1)
        && req.legal_targets.contains(&t)
        && validate_flat_target_assignment(&c.requirements, &[t])
        && self_setup(a, g, c.player))
    .then_some(t)
}

pub fn discard(a: &Agent<'_>, g: &GameState, c: &SelectObjectsContext) -> Option<Vec<ObjectId>> {
    let p = c.player;
    if c.min == 0
        || c.max != Some(c.min)
        || c.aggregate_constraint.is_some()
        || !(c.description.to_ascii_lowercase().contains("discard")
            || (c.min == 1
                && c.source.and_then(|id| name(g, id)) == Some("Thoughtseize")
                && self_setup(a, g, p)))
    {
        return None;
    }
    let pl = &g.players[p.index()];
    let mut options = vec![];
    let lands = pl
        .hand
        .iter()
        .filter(|&&id| g.object(id).is_some_and(|o| o.is_land()))
        .count();
    let in_play = g
        .battlefield
        .iter()
        .filter(|&&id| {
            !g.is_face_down(id)
                && g.object(id)
                    .is_some_and(|o| o.is_land() && g.controller_of(o) == p)
        })
        .count();
    for v in c.candidates.iter().filter(|v| v.legal) {
        if !pl.hand.contains(&v.id) {
            return None;
        }
        let o = g.object(v.id)?;
        if o.owner != p || o.zone != Zone::Hand {
            return None;
        }
        let n = name(g, v.id)?;
        let weight = if let Some(value) = setup(a, g, p, v.id) {
            100 + value
        } else if o.is_land() {
            if in_play + lands >= 5 { 24 } else { -24 }
        } else {
            match n {
                GORYO | PERSIST => -100,
                "Ephemerate" | FROG => -15,
                "Faithless Looting" | "Faithful Mending" => 8,
                _ => o.mana_cost.as_ref().map_or(0, |m| m.mana_value() as i32),
            }
        };
        options.push((weight, n, v.id));
    }
    options.sort_by_key(|&(score, n, _)| (std::cmp::Reverse(score), n));
    if options.len() < c.min || options.first()?.0 < 100 {
        return None;
    }
    let ids: Vec<_> = options.iter().take(c.min).map(|t| t.2).collect();
    (c.selection_satisfies_alternatives(&ids) && c.selection_satisfies_relation_filter(g, &ids))
        .then_some(ids)
}
pub fn target(g: &GameState, c: &TargetsContext) -> Option<Target> {
    let s = name(g, c.source)?;
    let [req] = c.requirements.as_slice() else {
        return None;
    };
    if !matches!(s, GORYO | PERSIST) || req.min_targets != 1 || req.max_targets != Some(1) {
        return None;
    }
    req.legal_targets
        .iter()
        .filter_map(|&t| {
            let Target::Object(id) = t else { return None };
            if !validate_flat_target_assignment(&c.requirements, &[t])
                || g.object(id)?.zone != Zone::Graveyard
            {
                return None;
            }
            Some((payload(g, c.player, id, s)?, t))
        })
        .max_by_key(|x| x.0)
        .map(|x| x.1)
}
fn window(g: &GameState, p: PlayerId) -> bool {
    if g.turn.active_player == p {
        g.turn.phase == Phase::FirstMain
    } else {
        g.turn.step == Some(Step::End)
    }
}
// Generic instant ranking also runs at upkeep and before combat damage.
// Leave mana for the main phase and keep temporary attackers in combat.
// blink() still gets first refusal when removal targets the creature.
pub fn allow(a: &Agent<'_>, g: &GameState, p: PlayerId, action: &LegalAction) -> bool {
    let LegalAction::CastSpell { spell_id, .. } = action else {
        return true;
    };
    let card = name(g, *spell_id);
    if card == Some(GORYO) {
        return window(g, p);
    }
    if plan(a, p) < Plan::Timing || g.turn.active_player != p {
        return true;
    }
    match card {
        Some("Ephemerate") if present(a, g, p).is_some() => g.turn.phase == Phase::NextMain,
        Some("Faithful Mending" | "Ephemerate") if g.stack.is_empty() => {
            if g.turn.phase == Phase::Beginning {
                return false;
            }
            if g.turn.phase == Phase::Combat && present(a, g, p).is_some() {
                return false;
            }
            true
        }
        _ => true,
    }
}
pub fn priority<'a>(
    a: &Agent<'_>,
    g: &GameState,
    p: PlayerId,
    actions: impl Iterator<Item = &'a LegalAction>,
) -> Option<(&'a LegalAction, &'static str)> {
    if !g.stack.is_empty() || !window(g, p) {
        return None;
    }
    let mut best = None;
    let mut rank = 0;
    let payload_held = g.players[p.index()]
        .hand
        .iter()
        .any(|&id| setup(a, g, p, id).is_some());
    for act in actions {
        let (score, event) = match *act {
            LegalAction::CastSpell { spell_id, .. } => match name(g, spell_id) {
                Some("Thoughtseize") if payload_held && self_setup(a, g, p) => (40, "self_setup"),
                Some(GORYO) if available(g, p, GORYO) => (90, "return_haste"),
                Some(PERSIST) if available(g, p, PERSIST) => (90, "return_persist"),
                Some("Faithless Looting" | "Faithful Mending") if payload_held => {
                    (50, "loot_setup")
                }
                _ => continue,
            },
            LegalAction::ActivateAbility {
                source,
                ability_index,
            } if payload_held
                && g.battlefield.contains(&source)
                && name(g, source) == Some(FROG) =>
            {
                let o = g.object(source)?;
                if g.controller_of(o) != p || a.used_sources.contains(&o.stable_id.object_id()) {
                    continue;
                }
                let ability = g.current_ability(source, ability_index)?;
                if !crate::cards::ability_features(&ability).keys().any(|k| {
                    k.starts_with("activated.cost.") && k.to_lowercase().contains("discard")
                }) {
                    continue;
                }
                (70, "frog_setup")
            }
            _ => continue,
        };
        if score > rank {
            best = Some((act, event));
            rank = score;
        }
    }
    best
}

pub fn observe(a: &mut Agent<'_>, g: &GameState, p: PlayerId) {
    if !a.prompts.trace || !supported(a, p) {
        return;
    }
    let pl = &g.players[p.index()];
    let turn = (g.turn.turn_number as u64).div_ceil(2);
    if !a.events[p.index()].contains_key("grave_ready_turn")
        && pl.graveyard.iter().any(|&id| setup(a, g, p, id).is_some())
    {
        a.events[p.index()].insert("grave_ready_turn", turn);
    }
    if !a.events[p.index()].contains_key("large_body_turn")
        && g.battlefield.iter().any(|&id| {
            !g.is_face_down(id)
                && g.object(id).is_some_and(|o| {
                    g.controller_of(o) == p
                        && o.is_creature()
                        && o.mana_cost.as_ref().is_some_and(|m| m.mana_value() >= 7)
                })
        })
    {
        a.events[p.index()].insert("large_body_turn", turn);
    }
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
    #[test]
    fn checkpoints_are_opt_in_and_cumulative() {
        assert_eq!(Plan::parse(None), Ok(Plan::Off));
        for (name, expected) in [
            ("discard-v1", Plan::Discard),
            ("single-v1", Plan::Single),
            ("flicker-v1", Plan::Flicker),
            ("thought-v1", Plan::Thought),
            ("opener-v1", Plan::Opener),
            ("timing-v1", Plan::Timing),
        ] {
            assert_eq!(Plan::parse(Some(&serde_json::json!(name))), Ok(expected));
        }
        assert!(Plan::parse(Some(&serde_json::json!("other"))).is_err());
        assert!(Plan::parse(Some(&serde_json::Value::Null)).is_err());
    }
    fn body(legendary: bool) -> CardDefinition {
        let kind = if legendary { "Legendary " } else { "" };
        compile(
            if legendary { "Legend" } else { "Giant" },
            &format!("Mana cost: {{7}}\nType: {kind}Creature — Giant\nPower/Toughness: 7/7"),
        )
    }
    fn goryo() -> CardDefinition {
        compile(
            GORYO,
            "Mana cost: {1}{B}\nType: Instant — Arcane\nReturn target legendary creature card from your graveyard to the battlefield. That creature gains haste. Exile it at the beginning of the next end step.",
        )
    }
    #[test]
    fn discard_to_haste_wins_before_exile() {
        let loot = compile(
            "Faithless Looting",
            "Mana cost: {R}\nType: Sorcery\nDraw two cards, then discard two cards.",
        );
        let mut cards = vec![goryo(), loot, body(true), body(false)];
        let (mut g, mut lists) = puzzle(
            &cards,
            &[
                land("Swamp", Subtype::Swamp),
                land("Mountain", Subtype::Mountain),
                land("Forest", Subtype::Forest),
            ],
            &[],
        );
        g.players[1].life = 7;
        // The pilot's known list includes another copy below the draws.
        let extra = cards.remove(0);
        lists[0].push(extra.clone());
        g.create_object_from_definition(&extra, PlayerId::from_index(0), Zone::Library);
        let model = test_model("grave_plan", "discard-v1");
        let mut a = Agent::new([Seat::Network(&model); 2], 13, false);
        a.spells = true;
        a.prompts.trace = true;
        a.planner.load([&lists[0], &lists[1]]);
        let result = crate::duel::play((g, Lists::new([&lists[0], &lists[1]])), &mut a);
        assert!(
            matches!(result, Ok(Some(0))) && a.prompts.turn == 1,
            "{result:?} turn {} {:?}",
            a.prompts.turn,
            a.events[0]
        );
        for event in ["discard_setup", "return_target", "large_body_turn"] {
            assert_eq!(a.events[0].get(event), Some(&1), "{:?}", a.events[0]);
        }
    }
    #[test]
    fn discard_is_legal_and_does_not_inspect_an_opponents_hand() {
        let p = PlayerId::from_index(0);
        let card = goryo();
        let (mut g, decks) = puzzle(&[card.clone(), body(true), body(false)], &[], &[]);
        let mut a = Agent::new([Seat::Teacher; 2], 3, false);
        a.lists = Lists::new([&decks[0], &decks[1]]);
        let ids = g.players[0].hand.to_vec();
        let items = ids
            .iter()
            .map(|&id| SelectableObject::new(id, "Card".to_string()))
            .collect();
        let mut c =
            SelectObjectsContext::new(p, None, "Choose 1 card to discard", items, 1, Some(1));
        let expected = vec![ids[1]];
        assert_eq!(discard(&a, &g, &c), Some(expected.clone()));
        c.candidates.reverse();
        let opponent = g.create_object_from_definition(&card, PlayerId::from_index(1), Zone::Hand);
        assert_eq!(discard(&a, &g, &c), Some(expected));
        c.candidates[1].legal = false;
        assert_eq!(discard(&a, &g, &c), None);
        c.candidates
            .push(SelectableObject::new(opponent, "Unknown".to_string()));
        assert_eq!(discard(&a, &g, &c), None);
        assert!(payload(&g, p, ids[2], PERSIST).is_some());
        assert!(payload(&g, p, ids[1], PERSIST).is_none());
    }

    #[test]
    fn decline_unaffordable_splice_and_save_after_first_attack() {
        let arcane = compile(
            GORYO,
            "Mana cost: {1}{B}\nType: Instant — Arcane\nReturn target legendary creature card from your graveyard to the battlefield. That creature gains haste. Exile it at the beginning of the next end step.\nSplice onto Arcane {2}{B} (As you cast an Arcane spell, you may reveal this card from your hand and pay its splice cost. If you do, add this card's effects to that spell.)",
        );
        let blink = compile(
            "Ephemerate",
            "Mana cost: {W}\nType: Instant\nExile target creature you control, then return it to the battlefield under its owner's control.\nRebound (If you cast this spell from your hand, exile it as it resolves. At the beginning of your next upkeep, you may cast this card from exile without paying its mana cost.)",
        );
        let (mut g, decks) = puzzle(
            &[arcane.clone(), arcane, blink],
            &[
                land("Swamp", Subtype::Swamp),
                land("Forest", Subtype::Forest),
                land("Plains", Subtype::Plains),
            ],
            &[body(true)],
        );
        g.players[1].life = 14;
        let model = test_model("grave_plan", "flicker-v1");
        let mut a = Agent::new([Seat::Network(&model); 2], 17, false);
        a.spells = true;
        a.prompts.trace = true;
        a.planner.load([&decks[0], &decks[1]]);
        let result = crate::duel::play((g, Lists::new([&decks[0], &decks[1]])), &mut a);
        assert!(
            matches!(result, Ok(Some(0))) && a.prompts.turn <= 5,
            "{result:?} turn {} {:?}",
            a.prompts.turn,
            a.events[0]
        );
        for k in ["skip_splice", "return_target", "blink_save", "blink_target"] {
            assert_eq!(a.events[0].get(k), Some(&1), "{} {:?}", k, a.events[0]);
        }
        assert_eq!(a.payments.rejected, 0);
    }

    #[test]
    fn thoughtseize_self_needs_a_live_pair_and_life_to_spare() {
        let spell = compile(
            "Thoughtseize",
            "Mana cost: {B}\nType: Sorcery\nTarget player reveals their hand. You choose a nonland card from it. That player discards that card. You lose 2 life.",
        );
        let (mut g, decks) = puzzle(
            &[spell, goryo(), goryo(), body(true)],
            &[
                land("Swamp", Subtype::Swamp),
                land("Swamp", Subtype::Swamp),
                land("Forest", Subtype::Forest),
            ],
            &[],
        );
        let p = PlayerId::from_index(0);
        g.players[1].life = 7;
        let model = test_model("grave_plan", "thought-v1");
        let mut a = Agent::new([Seat::Network(&model); 2], 13, false);
        a.spells = true;
        a.prompts.trace = true;
        a.planner.load([&decks[0], &decks[1]]);
        a.lists = Lists::new([&decks[0], &decks[1]]);
        assert!(self_setup(&a, &g, p));
        let mut no_body = g.clone();
        no_body.players[0].hand.pop();
        assert!(!self_setup(&a, &no_body, p));
        g.players[0].life = 5;
        assert!(!self_setup(&a, &g, p));
        g.players[0].life = 20;
        let result = crate::duel::play((g, Lists::new([&decks[0], &decks[1]])), &mut a);
        assert!(
            matches!(result, Ok(Some(0))) && a.prompts.turn == 1,
            "{result:?} turn {} {:?}",
            a.prompts.turn,
            a.events[0]
        );
        for key in [
            "self_target",
            "discard_setup",
            "return_target",
            "large_body_turn",
        ] {
            assert_eq!(a.events[0].get(key), Some(&1), "{:?}", a.events[0]);
        }
    }

    #[test]
    fn combat_keeps_a_temporary_attacker_until_second_main() {
        let p = PlayerId::from_index(0);
        let blink = compile("Ephemerate", "Mana cost: {W}\nType: Instant\nDraw a card.");
        let (mut g, decks) = puzzle(&[blink, goryo(), goryo()], &[], &[]);
        let model = test_model("grave_plan", "timing-v1");
        let mut a = Agent::new([Seat::Network(&model); 2], 4, false);
        a.lists = Lists::new([&decks[0], &decks[1]]);
        let id = g.create_object_from_definition(&body(true), p, Zone::Battlefield);
        a.temporary[0] = Some((
            g.object(id).unwrap().stable_id.object_id(),
            g.turn.turn_number,
        ));
        let act = LegalAction::CastSpell {
            spell_id: g.players[0].hand[0],
            from_zone: Zone::Hand,
            casting_method: ironsmith::CastingMethod::Normal,
        };
        g.turn.phase = Phase::Combat;
        assert!(!allow(&a, &g, p, &act));
        g.turn.phase = Phase::NextMain;
        assert!(allow(&a, &g, p, &act));
    }
}
