//! Scepter timing uses the actor's hand, open list, and face-up objects.
//! The original imprint has to remain linked to the current artifact.
use crate::{Agent, GameState, PlayerId, Seat, Zone};
use ironsmith::{
    ObjectId,
    decision::LegalAction,
    decisions::context::{
        BooleanContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    game_state::{Phase, Step, Target},
    targeting::validate_flat_target_assignment,
};
const SCEPTER: &str = "Isochron Scepter";
const CHANT: &str = "Orim's Chant";
const SILENCE: &str = "Silence";

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Plan {
    Off,
    Scepter,
    Upkeep,
    Draw,
    Finish,
    Bounce,
}
impl Plan {
    pub fn parse(v: Option<&serde_json::Value>) -> Result<Self, String> {
        match v {
            None => Ok(Self::Off),
            Some(v) => match v.as_str() {
                Some("chant-v1") => Ok(Self::Scepter),
                Some("upkeep-v1") => Ok(Self::Upkeep),
                Some("draw-v1") => Ok(Self::Draw),
                Some("finish-v1") => Ok(Self::Finish),
                Some("bounce-v1") => Ok(Self::Bounce),
                _ => Err("unknown prison policy".into()),
            },
        }
    }
}
fn plan(a: &Agent<'_>, p: PlayerId) -> Plan {
    match a.seats[p.index()] {
        Seat::Network(m) => m.prison,
        _ => Plan::Off,
    }
}
pub fn enabled(a: &Agent<'_>, p: PlayerId) -> bool {
    plan(a, p) >= Plan::Scepter && a.lists.starting()[p.index()].contains_key(SCEPTER)
}
fn name(g: &GameState, id: ObjectId) -> Option<&str> {
    if g.is_face_down(id) {
        return None;
    }
    Some(g.object(id)?.name.as_str())
}
fn stops(s: Option<&str>) -> bool {
    matches!(s, Some(CHANT | SILENCE))
}
fn ours(g: &GameState, p: PlayerId, id: ObjectId) -> bool {
    g.battlefield.contains(&id)
        && name(g, id) == Some(SCEPTER)
        && g.object(id).is_some_and(|o| g.controller_of(o) == p)
}
fn loaded(g: &GameState, p: PlayerId, id: ObjectId) -> bool {
    ours(g, p, id)
        && g.get_exiled_with_source_links(id).iter().any(|&link| {
            stops(name(g, link)) && g.object(link).is_some_and(|o| o.zone == Zone::Exile)
        })
}
fn upkeep(g: &GameState, p: PlayerId) -> bool {
    g.turn.active_player != p && g.turn.step == Some(Step::Upkeep)
}
pub fn imprint(g: &GameState, c: &SelectObjectsContext) -> Option<ObjectId> {
    if !ours(g, c.player, c.source?)
        || c.min > 1
        || c.max != Some(1)
        || c.cost_payment.is_some()
        || c.aggregate_constraint.is_some()
    {
        return None;
    }
    let hand = &g.players[c.player.index()].hand;
    c.candidates
        .iter()
        .filter(|v| {
            v.legal
                && hand.contains(&v.id)
                && stops(name(g, v.id))
                && c.selection_satisfies_alternatives(&[v.id])
                && c.selection_satisfies_relation_filter(g, &[v.id])
        })
        .max_by_key(|v| name(g, v.id) == Some(CHANT))
        .map(|v| v.id)
}
pub fn accept(g: &GameState, c: &BooleanContext) -> bool {
    c.can_accept && upkeep(g, c.player) && c.source.is_some_and(|id| loaded(g, c.player, id))
}
fn pressure(g: &GameState, p: PlayerId) -> bool {
    g.battlefield.iter().any(|&id| {
        !g.is_face_down(id)
            && !g.is_tapped(id)
            && g.object(id).is_some_and(|o| {
                g.controller_of(o) != p
                    && o.is_creature()
                    && g.calculated_power(id).unwrap_or(0) > 0
            })
    })
}
pub fn kicker(a: &Agent<'_>, g: &GameState, c: &SelectOptionsContext) -> Option<Vec<usize>> {
    let [option] = c.options.as_slice() else {
        return None;
    };
    if plan(a, c.player) < Plan::Upkeep
        || !upkeep(g, c.player)
        || c.min != 0
        || c.max != 1
        || name(g, c.source?) != Some(CHANT)
        || !c.description.starts_with("Choose optional costs")
        || !option.description.to_ascii_lowercase().contains("kicker")
    {
        return None;
    }
    Some(
        if option.legal && option.max_count != Some(0) && pressure(g, c.player) {
            vec![option.index]
        } else {
            vec![]
        },
    )
}
pub fn target(g: &GameState, c: &TargetsContext) -> Option<Target> {
    let [r] = c.requirements.as_slice() else {
        return None;
    };
    if name(g, c.source) != Some(CHANT) || r.min_targets != 1 || r.max_targets != Some(1) {
        return None;
    }
    let t = Target::Player(PlayerId::from_index((1 - c.player.index()) as u8));
    (r.legal_targets.contains(&t) && validate_flat_target_assignment(&c.requirements, &[t]))
        .then_some(t)
}
const NARSET: &str = "Narset, Parter of Veils";
const DAY: &str = "Day's Undoing";
const GEIER: &str = "Geier Reach Sanitarium";
fn control(g: &GameState, p: PlayerId, n: &str) -> bool {
    g.battlefield
        .iter()
        .any(|&id| name(g, id) == Some(n) && g.object(id).is_some_and(|o| g.controller_of(o) == p))
}
fn held(g: &GameState, p: PlayerId, n: &str) -> bool {
    g.players[p.index()]
        .hand
        .iter()
        .any(|&id| name(g, id) == Some(n))
}
// Restrict the search to the exact revealed options. No indexing into the
// library or preference for a card's position among unseen cards.
pub fn dig(a: &Agent<'_>, g: &GameState, c: &SelectObjectsContext) -> Option<ObjectId> {
    if plan(a, c.player) < Plan::Draw
        || name(g, c.source?) != Some(NARSET)
        || c.min > 1
        || c.max != Some(1)
        || c.aggregate_constraint.is_some()
        || c.cost_payment.is_some()
    {
        return None;
    }
    let p = c.player;
    let can_return = held(g, p, CHANT) || held(g, p, SILENCE);
    c.candidates
        .iter()
        .filter(|v| {
            v.legal
                && c.selection_satisfies_alternatives(&[v.id])
                && c.selection_satisfies_relation_filter(g, &[v.id])
        })
        .filter_map(|v| {
            let o = g.object(v.id)?;
            if o.owner != p || o.zone != Zone::Library {
                return None;
            }
            let n = name(g, v.id)?;
            let score = match n {
                DAY if control(g, p, NARSET) && !held(g, p, DAY) => 100,
                SCEPTER if can_return => 95,
                CHANT | SILENCE if held(g, p, SCEPTER) => 93,
                "Supreme Verdict" | "Wrath of the Skies" if pressure(g, p) => 88,
                SCEPTER => 80,
                CHANT => 78,
                "Counterspell" => 72,
                _ => 50,
            };
            Some((score, n, v.id))
        })
        .max_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)))
        .map(|v| v.2)
}
fn draw_plan<'a>(
    a: &Agent<'_>,
    g: &GameState,
    p: PlayerId,
    actions: impl Iterator<Item = &'a LegalAction>,
) -> Option<(&'a LegalAction, &'static str)> {
    let own = g.turn.active_player == p;
    let main = own && matches!(g.turn.phase, Phase::FirstMain | Phase::NextMain);
    let after_draw = !own
        && g.current_draw_step_context_for_player(g.turn.active_player)
            .1
            > 0;
    if !main && !after_draw {
        return None;
    }
    let narset = control(g, p, NARSET);
    let their_hand = g.players[1 - p.index()].hand.len();
    let available = crate::interaction::mana_up(g, p.index());
    let mut best = None;
    let mut rank = 0;
    for act in actions {
        let (value, event) = match *act {
            LegalAction::CastSpell { spell_id, .. } if main => match name(g, spell_id) {
                Some(DAY) if narset && their_hand >= 2 && available >= 3 => (100, "undoing"),
                Some(NARSET) if !narset && available >= 3 => (80, "narset_cast"),
                _ => continue,
            },
            LegalAction::ActivateAbility {
                source,
                ability_index,
            } if narset && g.battlefield.contains(&source) => {
                let o = g.object(source)?;
                if g.controller_of(o) != p
                    || a.used_sources.contains(&o.stable_id.object_id())
                    || g.current_ability(source, ability_index)?.is_mana_ability()
                {
                    continue;
                }
                match name(g, source) {
                    Some(NARSET) if main => (70, "narset_dig"),
                    Some(GEIER)
                        if after_draw
                            && their_hand > 0
                            && available >= 3
                            && !g.is_tapped(source) =>
                    {
                        (90, "sanitarium")
                    }
                    _ => continue,
                }
            }
            _ => continue,
        };
        if value > rank {
            best = Some((act, event));
            rank = value;
        }
    }
    best
}

const TEFERI: &str = "Teferi, Time Raveler";

// A soft lock cannot end the game if a public hate card also shuts down our
// clock. Evaluate prospective targets again on the engine's actual menu.
fn bounce_score(g: &GameState, p: PlayerId, id: ObjectId) -> Option<i32> {
    if !g.battlefield.contains(&id) || g.is_face_down(id) {
        return None;
    }
    let o = g.object(id)?;
    if g.controller_of(o) == p {
        return None;
    }
    if matches!(name(g, id), Some("Blood Moon" | "Magus of the Moon")) {
        return Some(1000);
    }
    if !o.is_creature() {
        return None;
    }
    let power = g.calculated_power(id)?.max(0);
    let toughness = g.calculated_toughness(id).unwrap_or_default().max(0);
    Some(power.min(50) * 10 + toughness.min(9))
}
pub fn bounce_target(a: &Agent<'_>, g: &GameState, c: &TargetsContext) -> Option<Vec<Target>> {
    let [req] = c.requirements.as_slice() else {
        return None;
    };
    if plan(a, c.player) < Plan::Bounce
        || name(g, c.source) != Some(TEFERI)
        || req.min_targets != 0
        || req.max_targets != Some(1)
    {
        return None;
    }
    let best = req
        .legal_targets
        .iter()
        .copied()
        .filter_map(|t| {
            let Target::Object(id) = t else { return None };
            let score = bounce_score(g, c.player, id)?;
            validate_flat_target_assignment(&c.requirements, &[t]).then_some((score, t))
        })
        .max_by_key(|v| v.0);
    let choice = best.map_or_else(Vec::new, |(_, t)| vec![t]);
    validate_flat_target_assignment(&c.requirements, &choice).then_some(choice)
}
fn bounce<'a>(
    a: &Agent<'_>,
    g: &GameState,
    p: PlayerId,
    actions: impl Iterator<Item = &'a LegalAction>,
) -> Option<(&'a LegalAction, &'static str)> {
    if g.turn.active_player != p
        || !matches!(g.turn.phase, Phase::FirstMain | Phase::NextMain)
        || g.players[p.index()].library.len() <= 1
        || !g
            .battlefield
            .iter()
            .any(|&id| bounce_score(g, p, id).is_some_and(|v| v >= 10))
    {
        return None;
    }
    let present = control(g, p, TEFERI);
    for act in actions {
        match *act {
            LegalAction::CastSpell { spell_id, .. }
                if !present && name(g, spell_id) == Some(TEFERI) && allow(a, g, p, act) =>
            {
                return Some((act, "teferi_cast"));
            }
            LegalAction::ActivateAbility {
                source,
                ability_index,
            } if present
                && name(g, source) == Some(TEFERI)
                && g.battlefield.contains(&source)
                && g.object(source).is_some_and(|o| {
                    g.controller_of(o) == p && !a.used_sources.contains(&o.stable_id.object_id())
                })
                && g.current_ability(source, ability_index)
                    .is_some_and(|ability| {
                        crate::cards::ability_features(&ability)
                            .keys()
                            .any(|k| k.ends_with(".DrawCardsEffect"))
                    }) =>
            {
                return Some((act, "teferi_bounce"));
            }
            _ => {}
        }
    }
    None
}

const HALL: &str = "Hall of Storm Giants";
// Keep the attacker untapped. Estimate the six other sources and, where
// possible, two more for the opponent's upkeep. Payment remains authoritative.
fn finish<'a>(
    a: &Agent<'_>,
    g: &GameState,
    p: PlayerId,
    actions: impl Iterator<Item = &'a LegalAction>,
) -> Option<(&'a LegalAction, &'static str)> {
    if g.turn.active_player != p || g.turn.phase != Phase::FirstMain || !control(g, p, HALL) {
        return None;
    }
    let mut open = true;
    let mut animated = false;
    let mut reserve = 0;
    for &id in &g.battlefield {
        if g.is_face_down(id) {
            open = false;
            continue;
        }
        let Some(o) = g.object(id) else { continue };
        if g.controller_of(o) == p {
            if name(g, id) == Some(HALL)
                && o.is_land()
                && g.calculated_power(id).is_some_and(|x| x >= 7)
                && !g.is_tapped(id)
            {
                animated = true;
            }
            if loaded(g, p, id) && !g.is_tapped(id) {
                reserve = 2;
            }
        } else if o.is_creature() && !g.is_tapped(id) {
            open = false;
        }
    }
    if !open {
        return None;
    }
    if animated {
        return actions
            .into_iter()
            .find(|a| matches!(a, LegalAction::PassPriority))
            .map(|act| (act, "hall_combat"));
    }
    if g.players[1 - p.index()].life <= 7 {
        reserve = 0;
    }
    if crate::interaction::mana_up(g, p.index()) < 7 + reserve {
        return None;
    }
    for act in actions {
        if let LegalAction::ActivateAbility {
            source,
            ability_index,
        } = *act
            && g.battlefield.contains(&source)
            && name(g, source) == Some(HALL)
            && !g.is_tapped(source)
            && !g.is_summoning_sick(source)
            && let Some(o) = g.object(source)
            && g.controller_of(o) == p
            && !a.used_sources.contains(&o.stable_id.object_id())
            && g.current_ability(source, ability_index)
                .is_some_and(|v| !v.is_mana_ability())
        {
            return Some((act, "hall_animate"));
        }
    }
    None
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
    let hand = &g.players[p.index()].hand;
    if plan(a, p) >= Plan::Bounce
        && let Some(choice) = bounce(a, g, p, actions.clone())
    {
        return Some(choice);
    }
    if plan(a, p) >= Plan::Finish
        && let Some(choice) = finish(a, g, p, actions.clone())
    {
        return Some(choice);
    }
    if plan(a, p) >= Plan::Draw
        && let Some(choice) = draw_plan(a, g, p, actions.clone())
    {
        return Some(choice);
    }
    let ready = hand.iter().any(|&id| stops(name(g, id)));
    let main =
        g.turn.active_player == p && matches!(g.turn.phase, Phase::FirstMain | Phase::NextMain);
    let can_start = upkeep(g, p) && g.can_cast_spells(g.turn.active_player);
    if !main && !can_start {
        return None;
    }
    let mut from_hand = None;
    let one_shot = can_start
        && plan(a, p) >= Plan::Upkeep
        && ready
        && (!hand.iter().any(|&id| name(g, id) == Some(SCEPTER))
            || hand.iter().filter(|&&id| stops(name(g, id))).count() > 1)
        && (g.turn.turn_number >= 4 || pressure(g, p));
    for act in actions {
        match *act {
            LegalAction::CastSpell { spell_id, .. }
                if main && ready && name(g, spell_id) == Some(SCEPTER) =>
            {
                return Some((act, "scepter_cast"));
            }
            LegalAction::CastSpell { spell_id, .. }
                if one_shot && hand.contains(&spell_id) && stops(name(g, spell_id)) =>
            {
                if from_hand.is_none() || name(g, spell_id) == Some(CHANT) {
                    from_hand = Some((act, "hand_chant"));
                }
            }
            LegalAction::ActivateAbility {
                source,
                ability_index,
            } if can_start
                && loaded(g, p, source)
                && !g.is_tapped(source)
                && !g.current_ability(source, ability_index)?.is_mana_ability()
                && !a
                    .used_sources
                    .contains(&g.object(source)?.stable_id.object_id()) =>
            {
                return Some((act, "scepter_activate"));
            }
            _ => {}
        }
    }
    from_hand
}
pub fn allow(a: &Agent<'_>, g: &GameState, p: PlayerId, act: &LegalAction) -> bool {
    let LegalAction::CastSpell { spell_id, .. } = *act else {
        return true;
    };
    let hand = &g.players[p.index()].hand;
    if !hand.contains(&spell_id) {
        return true;
    }
    if plan(a, p) >= Plan::Draw
        && (name(g, spell_id) == Some(DAY)
            || (name(g, spell_id) == Some(NARSET) && control(g, p, NARSET)))
    {
        return false;
    }
    if stops(name(g, spell_id)) || name(g, spell_id) == Some(SCEPTER) {
        return false;
    }
    if g.turn.active_player == p
        && g.stack.is_empty()
        && g.battlefield
            .iter()
            .any(|&id| loaded(g, p, id) && !g.is_tapped(id))
    {
        let cost = g
            .object(spell_id)
            .and_then(|o| o.mana_cost.as_ref())
            .map_or(0, |c| c.mana_value() as usize);
        if cost > 0 && crate::interaction::mana_up(g, p.index()) < cost + 2 {
            return false;
        }
    }
    true
}
pub fn observe(a: &mut Agent<'_>, g: &GameState) {
    if !a.prompts.trace {
        return;
    }
    let active = g.turn.active_player;
    let seat = 1 - active.index();
    if !a.lists.starting()[seat].contains_key(SCEPTER) {
        return;
    }
    let p = PlayerId::from_index(seat as u8);
    let loaded_now = g.battlefield.iter().any(|&id| loaded(g, p, id));
    if loaded_now {
        a.events[seat].entry("scepter_loaded").or_insert(1);
    }
    if !g.can_cast_spells(active) && g.turn.step == Some(Step::Upkeep) {
        let turn = u64::from(g.turn.turn_number);
        if a.events[seat].get("silenced_last") != Some(&turn) {
            a.events[seat].insert("silenced_last", turn);
            *a.events[seat].entry("silenced_turns").or_default() += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Subtype,
        finishers::tests::{compile, land, puzzle, test_model},
        interaction::Lists,
    };
    #[test]
    fn keeps_the_imprint_and_repeats_the_lock() {
        let s = compile(
            SCEPTER,
            "Mana cost: {2}\nType: Artifact\nImprint — When this artifact enters, you may exile an instant card with mana value 2 or less from your hand.\n{2}, {T}: You may copy the exiled card. If you do, you may cast the copy without paying its mana cost.",
        );
        let chant = compile(
            CHANT,
            "Mana cost: {W}\nType: Instant\nKicker {W} (You may pay an additional {W} as you cast this spell.)\nTarget player can't cast spells this turn. If this spell was kicked, creatures can't attack this turn.",
        );
        let land = land("Plains", Subtype::Plains);
        let (mut g, decks) = puzzle(&[s, chant], &vec![land; 5], &[]);
        g.players[1].life = 9;
        g.create_object_from_definition(
            &crate::curriculum::creature("Clock", (3, 3)).build(),
            PlayerId::from_index(0),
            Zone::Battlefield,
        );
        let m = test_model("prison", "chant-v1");
        let mut a = Agent::new([Seat::Network(&m); 2], 42, false);
        a.spells = true;
        a.prompts.trace = true;
        a.planner.load([&decks[0], &decks[1]]);
        let result = crate::duel::play((g, Lists::new([&decks[0], &decks[1]])), &mut a);
        assert!(
            matches!(result, Ok(Some(0))),
            "{result:?} {:?}",
            a.events[0]
        );
        assert!(
            a.events[0].get("silenced_turns").copied().unwrap_or(0) >= 2,
            "{:?}",
            a.events[0]
        );
        assert_eq!(a.events[0].get("scepter_loaded"), Some(&1));
    }

    #[test]
    fn kicks_from_hand_to_prevent_lethal() {
        let chant = compile(
            CHANT,
            "Mana cost: {W}\nType: Instant\nKicker {W} (You may pay an additional {W} as you cast this spell.)\nTarget player can't cast spells this turn. If this spell was kicked, creatures can't attack this turn.",
        );
        let land = land("Plains", Subtype::Plains);
        let (mut g, mut decks) = puzzle(&[chant], &[land.clone(), land], &[]);
        let p = PlayerId::from_index(0);
        let foe = PlayerId::from_index(1);
        let s = compile(SCEPTER, "Mana cost: {2}\nType: Artifact");
        decks[0].push(s.clone());
        g.create_object_from_definition(&s, p, Zone::Library);
        g.players[0].life = 1;
        g.players[1].life = 4;
        let clock = compile(
            "Flier",
            "Mana cost: {2}\nType: Creature — Bird\nPower/Toughness: 2/1\nFlying",
        );
        g.create_object_from_definition(&clock, p, Zone::Battlefield);
        g.create_object_from_definition(
            &crate::curriculum::creature("Danger", (4, 4)).build(),
            foe,
            Zone::Battlefield,
        );
        let m = test_model("prison", "upkeep-v1");
        let mut a = Agent::new([Seat::Network(&m); 2], 42, false);
        a.spells = true;
        a.prompts.trace = true;
        a.planner.load([&decks[0], &decks[1]]);
        let result = crate::duel::play((g, Lists::new([&decks[0], &decks[1]])), &mut a);
        assert_eq!(
            a.events[0].get("chant_kick"),
            Some(&1),
            "{result:?} {:?}",
            a.events[0]
        );
        assert!(
            matches!(result, Ok(Some(0))) && a.prompts.turn <= 5,
            "{result:?} turn {} {:?}",
            a.prompts.turn,
            a.events[0]
        );
    }

    #[test]
    fn sanitarium_waits_for_completed_opposing_draw() {
        let land = land("Island", Subtype::Island);
        let narset = compile(
            NARSET,
            "Mana cost: {1}{U}{U}\nType: Legendary Planeswalker — Narset\nLoyalty: 5\nEach opponent can't draw more than one card each turn.",
        );
        let sanitizer = compile(
            GEIER,
            "Type: Legendary Land\n{T}: Add {C}.\n{2}, {T}: Each player draws a card, then discards a card.",
        );
        let (mut g, _) = puzzle(&[], &[land.clone(), land.clone(), narset], &[]);
        let p = PlayerId::from_index(0);
        let foe = PlayerId::from_index(1);
        let id = g.create_object_from_definition(&sanitizer, p, Zone::Battlefield);
        let actions = (0..g.object(id).unwrap().abilities.len())
            .map(|ability_index| LegalAction::ActivateAbility {
                source: id,
                ability_index,
            })
            .collect::<Vec<_>>();
        let m = test_model("prison", "draw-v1");
        let a = Agent::new([Seat::Network(&m); 2], 1, false);
        g.turn.active_player = foe;
        g.turn.phase = Phase::Beginning;
        g.turn.step = Some(Step::Draw);
        g.create_object_from_definition(&land, foe, Zone::Hand);
        assert!(draw_plan(&a, &g, p, actions.iter()).is_none());
        g.record_cards_drawn_in_current_draw_step(foe, 1);
        assert_eq!(
            draw_plan(&a, &g, p, actions.iter()).map(|t| t.1),
            Some("sanitarium")
        );
    }

    #[test]
    fn hall_finishes_an_open_board() {
        let h = compile(
            HALL,
            "Type: Land\nIf you control two or more other lands, this land enters tapped.\n{T}: Add {U}.\n{5}{U}: Until end of turn, this land becomes a 7/7 blue Giant creature with ward {3}. It's still a land. (Whenever it becomes the target of a spell or ability an opponent controls, counter it unless that player pays {3}.)",
        );
        let mut lands = vec![land("Island", Subtype::Island); 6];
        lands.push(h);
        let (mut g, mut decks) = puzzle(&[], &lands, &[]);
        g.players[1].life = 7;
        let s = compile(SCEPTER, "Mana cost: {2}\nType: Artifact");
        decks[0].push(s.clone());
        g.create_object_from_definition(&s, PlayerId::from_index(0), Zone::Library);
        let m = test_model("prison", "finish-v1");
        let mut a = Agent::new([Seat::Network(&m); 2], 42, false);
        a.spells = true;
        a.prompts.trace = true;
        a.planner.load([&decks[0], &decks[1]]);
        let result = crate::duel::play((g, Lists::new([&decks[0], &decks[1]])), &mut a);
        assert!(
            matches!(result, Ok(Some(0))) && a.prompts.turn == 1,
            "{result:?} turn {} {:?}",
            a.prompts.turn,
            a.events[0]
        );
        assert_eq!(a.events[0].get("hall_animate"), Some(&1));
    }
    #[test]
    fn undoing_refills_our_hand_and_denies_theirs() {
        let day = compile(
            DAY,
            "Mana cost: {2}{U}\nType: Sorcery\nEach player shuffles their hand and graveyard into their library, then draws seven cards. If it's your turn, end the turn. (Exile all spells and abilities from the stack, including this card. Discard down to your maximum hand size. Damage wears off, and \"this turn\" and \"until end of turn\" effects end.)",
        );
        let narset = compile(
            NARSET,
            "Mana cost: {1}{U}{U}\nType: Legendary Planeswalker — Narset\nLoyalty: 5\nEach opponent can't draw more than one card each turn.",
        );
        let island = land("Island", Subtype::Island);
        let (mut g, mut decks) = puzzle(
            &[day],
            &[island.clone(), island.clone(), island.clone(), narset],
            &[],
        );
        let p = PlayerId::from_index(0);
        let foe = PlayerId::from_index(1);
        let s = compile(SCEPTER, "Mana cost: {2}\nType: Artifact");
        decks[0].push(s.clone());
        g.create_object_from_definition(&s, p, Zone::Library);
        for _ in 0..4 {
            decks[1].push(island.clone());
            g.create_object_from_definition(&island, foe, Zone::Hand);
        }
        let m = test_model("prison", "draw-v1");
        let mut a = Agent::new([Seat::Network(&m); 2], 42, false);
        a.spells = true;
        a.prompts.trace = true;
        a.planner.load([&decks[0], &decks[1]]);
        a.lists = Lists::new([&decks[0], &decks[1]]);
        let mut duel = crate::duel::Duel::new(g);
        for _ in 0..150 {
            if duel.game.turn.active_player == foe {
                break;
            }
            assert!(duel.step(&mut a, true).unwrap().is_none());
        }
        assert_eq!(duel.game.turn.active_player, foe);
        assert_eq!(a.events[0].get("undoing"), Some(&1));
        assert_eq!(duel.game.players[0].hand.len(), 7);
        assert_eq!(duel.game.players[1].hand.len(), 1);
    }
    #[test]
    fn teferi_can_unlock_hall_before_combat() {
        let h = compile(
            HALL,
            "Type: Land\nIf you control two or more other lands, this land enters tapped.\n{T}: Add {U}.\n{5}{U}: Until end of turn, this land becomes a 7/7 blue Giant creature with ward {3}. It's still a land. (Whenever it becomes the target of a spell or ability an opponent controls, counter it unless that player pays {3}.)",
        );
        let t = compile(
            TEFERI,
            "Mana cost: {1}{W}{U}\nType: Legendary Planeswalker — Teferi\nLoyalty: 4\nEach opponent can cast spells only any time they could cast a sorcery.\n+1: Until your next turn, you may cast sorcery spells as though they had flash.\n−3: Return up to one target artifact, creature, or enchantment to its owner's hand. Draw a card.",
        );
        let moon = compile(
            "Blood Moon",
            "Mana cost: {2}{R}\nType: Enchantment\nNonbasic lands are Mountains.",
        );
        let mut lands = vec![land("Island", Subtype::Island); 6];
        lands.extend([h, t]);
        let (mut g, mut decks) = puzzle(&[], &lands, &[]);
        g.players[1].life = 7;
        let s = compile(SCEPTER, "Mana cost: {2}\nType: Artifact");
        g.create_object_from_definition(&s, PlayerId::from_index(0), Zone::Library);
        decks[0].push(s);
        g.create_object_from_definition(&moon, PlayerId::from_index(1), Zone::Battlefield);
        decks[1].push(moon);
        let m = test_model("prison", "bounce-v1");
        let mut a = Agent::new([Seat::Network(&m); 2], 42, false);
        a.spells = true;
        a.prompts.trace = true;
        a.planner.load([&decks[0], &decks[1]]);
        let result = crate::duel::play((g, Lists::new([&decks[0], &decks[1]])), &mut a);
        assert!(
            matches!(result, Ok(Some(0))) && a.prompts.turn == 1,
            "{result:?} turn {} {:?}",
            a.prompts.turn,
            a.events[0]
        );
        for ev in ["teferi_bounce", "teferi_target", "hall_animate"] {
            assert_eq!(a.events[0].get(ev), Some(&1), "{ev}");
        }
    }
    #[test]
    fn teferi_uses_only_public_enemies_and_offered_targets() {
        use ironsmith::decisions::context::TargetRequirementContext;
        let (mut g, _) = puzzle(&[], &[], &[]);
        let [p, q] = [0, 1].map(PlayerId::from_index);
        let t=g.create_object_from_definition(&compile(TEFERI,"Mana cost: {1}{W}{U}\nType: Legendary Planeswalker — Teferi\nLoyalty: 4\nEach opponent can cast spells only any time they could cast a sorcery.\n+1: Until your next turn, you may cast sorcery spells as though they had flash.\n−3: Return up to one target artifact, creature, or enchantment to its owner's hand. Draw a card."),p,Zone::Battlefield);
        let moon = compile(
            "Blood Moon",
            "Mana cost: {2}{R}\nType: Enchantment\nNonbasic lands are Mountains.",
        );
        let ally = g.create_object_from_definition(&moon, p, Zone::Battlefield);
        let foe = g.create_object_from_definition(&moon, q, Zone::Battlefield);
        let enemy = g.create_object_from_definition(
            &crate::curriculum::creature("Clock", (3, 3)).build(),
            q,
            Zone::Battlefield,
        );
        let mut req = TargetRequirementContext::single("target", vec![Target::Object(ally)]);
        req.min_targets = 0;
        let mut c = TargetsContext::new(p, t, "test", vec![req]);
        let m = test_model("prison", "bounce-v1");
        let a = Agent::new([Seat::Network(&m); 2], 42, false);
        assert_eq!(bounce_target(&a, &g, &c), Some(vec![]));
        c.requirements[0].legal_targets.push(Target::Object(enemy));
        assert_eq!(bounce_target(&a, &g, &c), Some(vec![Target::Object(enemy)]));
        c.requirements[0].legal_targets.push(Target::Object(foe));
        assert_eq!(bounce_target(&a, &g, &c), Some(vec![Target::Object(foe)]));
        let old = test_model("prison", "finish-v1");
        assert_eq!(
            bounce_target(&Agent::new([Seat::Network(&old); 2], 42, false), &g, &c),
            None
        );
        c.requirements[0].min_targets = 1;
        assert!(bounce_target(&a, &g, &c).is_none());
    }
}
