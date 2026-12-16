//! Jund Wildfire uses open lists, the actor's hand and visible permanents.
//! No library enumeration. The engine supplies the actual legal selections.
use crate::{Agent, GameState, PlayerId, Seat};
use ironsmith::{
    ObjectId,
    decision::LegalAction,
    decisions::context::{BooleanContext, SelectObjectsContext, TargetsContext},
    game_state::{Phase, Target},
    targeting::validate_flat_target_assignment,
};
use ironsmith_core::StaticAbilityId as Key;
const WILD: &str = "Cleansing Wildfire";
const WELL: &str = "Ichor Wellspring";
const BODY: &str = "Writhing Chrysalis";
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Plan {
    Off,
    Conserve,
    Bridge,
    Curve,
    Sweep,
    Timing,
}
impl Plan {
    pub fn parse(v: Option<&serde_json::Value>) -> Result<Self, String> {
        match v {
            None => Ok(Self::Off),
            Some(s) if s == "conserve-v1" => Ok(Self::Conserve),
            Some(s) if s == "bridge-v1" => Ok(Self::Bridge),
            Some(s) if s == "curve-v1" => Ok(Self::Curve),
            Some(s) if s == "sweep-v1" => Ok(Self::Sweep),
            Some(s) if s == "timing-v1" => Ok(Self::Timing),
            _ => Err("unknown wildfire policy".into()),
        }
    }
}
pub fn supported(deck: &crate::interaction::List) -> bool {
    deck.contains_key(WILD) && deck.contains_key(WELL) && deck.contains_key(BODY)
}
pub fn plan(a: &Agent<'_>, p: PlayerId) -> Plan {
    match a.seats[p.index()] {
        Seat::Network(m)
            if m.wildfire != Plan::Off && supported(&a.lists.starting()[p.index()]) =>
        {
            m.wildfire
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
fn ours(g: &GameState, p: PlayerId, id: ObjectId) -> bool {
    g.battlefield.contains(&id)
        && !g.is_face_down(id)
        && g.object(id).is_some_and(|o| g.controller_of(o) == p)
}
fn bridge(g: &GameState, p: PlayerId, id: ObjectId) -> bool {
    ours(g, p, id)
        && g.object(id).is_some_and(|o| o.is_land())
        && g.current_has_static_ability_id(id, Key::Indestructible)
}
pub fn observe(a: &mut Agent<'_>, g: &GameState, p: PlayerId) {
    if !a.prompts.trace || g.turn.active_player != p || !supported(&a.lists.starting()[p.index()]) {
        return;
    }
    let turn = u64::from(g.turn.turn_number).div_ceil(2);
    let mut lands = 0;
    let events = &mut a.events[p.index()];
    for &id in &g.battlefield {
        if !ours(g, p, id) {
            continue;
        }
        if g.object(id).is_some_and(|o| o.is_land()) {
            lands += 1;
        }
        match name(g, id) {
            Some(BODY) => {
                events.entry("chrysalis_turn").or_insert(turn);
            }
            Some("Refurbished Familiar") => {
                events.entry("familiar_turn").or_insert(turn);
            }
            _ => {}
        }
    }
    if lands >= 4 {
        events.entry("four_lands_turn").or_insert(turn);
    }
}
const OFFER: &str = "Fanatical Offering";
const INSIGHT: &str = "Eviscerator's Insight";
fn draw(n: Option<&str>) -> bool {
    matches!(n, Some(OFFER | INSIGHT))
}
// Preserve mana and threats. Ichor Wellspring replaces itself when sacrificed,
// unlike a land, and tokens can be converted with less opportunity cost.
fn expendable(g: &GameState, p: PlayerId, id: ObjectId) -> Option<u8> {
    if !ours(g, p, id) || g.object(id)?.is_land() {
        return None;
    }
    Some(match name(g, id)? {
        WELL => 100,
        "Map Token" | "Blood Token" => 85,
        "Lembas" => 75,
        "Nihil Spellbomb" => 65,
        "Eldrazi Spawn Token" => 60,
        "Blood Fountain" => 45,
        _ => return None,
    })
}
pub fn allow(g: &GameState, p: PlayerId, act: &LegalAction) -> bool {
    let LegalAction::CastSpell { spell_id, .. } = *act else {
        return true;
    };
    !draw(name(g, spell_id))
        || (g.players[p.index()].library.len() > 3
            && g.battlefield
                .iter()
                .any(|&id| expendable(g, p, id).is_some()))
}

fn payment(g: &GameState, c: &SelectObjectsContext) -> bool {
    c.min == 1
        && c.max == Some(1)
        && c.aggregate_constraint.is_none()
        && c.description.starts_with("Sacrifice ")
        && draw(c.source.and_then(|id| name(g, id)))
}
pub fn select(g: &GameState, c: &SelectObjectsContext) -> Option<ObjectId> {
    if !payment(g, c) {
        return None;
    }
    c.candidates
        .iter()
        .filter(|v| {
            v.legal
                && c.selection_satisfies_alternatives(&[v.id])
                && c.selection_satisfies_relation_filter(g, &[v.id])
        })
        .filter_map(|v| Some((expendable(g, c.player, v.id)?, v.id)))
        .max_by_key(|v| v.0)
        .map(|v| v.1)
}
pub fn observe_payment(
    a: &mut Agent<'_>,
    g: &GameState,
    c: &SelectObjectsContext,
    ids: &[ObjectId],
) {
    if !a.prompts.trace || !supported(&a.lists.starting()[c.player.index()]) || !payment(g, c) {
        return;
    }
    let [id] = ids else { return };
    if !ours(g, c.player, *id) {
        return;
    }
    let key = if g.object(*id).is_some_and(|o| o.is_land()) {
        "draw_sac_land"
    } else if name(g, *id) == Some(WELL) {
        "draw_sac_well"
    } else if expendable(g, c.player, *id).is_some() {
        "draw_sac_spare"
    } else {
        "draw_sac_other"
    };
    *a.events[c.player.index()].entry(key).or_default() += 1;
}
pub fn observe_target(a: &mut Agent<'_>, g: &GameState, c: &TargetsContext, ts: &[Target]) {
    if !a.prompts.trace
        || !supported(&a.lists.starting()[c.player.index()])
        || name(g, c.source) != Some(WILD)
    {
        return;
    }
    let [Target::Object(id)] = ts else { return };
    if !g.battlefield.contains(id) || g.is_face_down(*id) {
        return;
    }
    let key = if bridge(g, c.player, *id) {
        "wild_bridge"
    } else if ours(g, c.player, *id) {
        "wild_own_other"
    } else {
        "wild_enemy"
    };
    *a.events[c.player.index()].entry(key).or_default() += 1;
}

pub fn target(g: &GameState, c: &TargetsContext) -> Option<Target> {
    let [req] = c.requirements.as_slice() else {
        return None;
    };
    if name(g, c.source) != Some(WILD) || req.min_targets != 1 || req.max_targets != Some(1) {
        return None;
    }
    req.legal_targets.iter().copied().find(|t| {
        matches!(*t,Target::Object(id) if bridge(g,c.player,id))
            && validate_flat_target_assignment(&c.requirements, &[*t])
    })
}
pub fn search(g: &GameState, c: &BooleanContext) -> bool {
    c.can_accept
        && c.source.and_then(|id| name(g, id)) == Some(WILD)
        && c.description.to_ascii_lowercase().contains("search")
}
// Prefer the turn-two ramp and cantrip. Never fabricate an action when
// the casting cost cannot be paid or a prior attempt was rejected.
pub fn priority<'a>(
    g: &GameState,
    p: PlayerId,
    mut actions: impl Iterator<Item = &'a LegalAction>,
) -> Option<(&'a LegalAction, &'static str)> {
    if g.turn.active_player != p
        || !matches!(g.turn.phase, Phase::FirstMain | Phase::NextMain)
        || !g.stack.is_empty()
        || g.players[p.index()].library.len() < 3
        || !g.players[p.index()]
            .hand
            .iter()
            .any(|&id| name(g, id) == Some(WILD))
    {
        return None;
    }
    let ready = g.battlefield.iter().any(|&id| bridge(g, p, id));
    if !ready {
        return actions
            .find(|act| {
                let LegalAction::PlayLand { land_id } = act else {
                    return false;
                };
                matches!(
                    name(g, *land_id),
                    Some("Slagwoods Bridge" | "Drossforge Bridge" | "Darkmoss Bridge")
                )
            })
            .map(|a| (a, "wild_land"));
    }
    if crate::interaction::mana_up(g, p.index()) < 2 {
        return actions
            .into_iter()
            .find(|a| matches!(a, LegalAction::PlayLand { .. }))
            .map(|a| (a, "wild_land"));
    }
    actions
        .find(|act| {
            let LegalAction::CastSpell {
                spell_id,
                from_zone: ironsmith::Zone::Hand,
                ..
            } = act
            else {
                return false;
            };
            name(g, *spell_id) == Some(WILD)
        })
        .map(|a| (a, "wild_cast"))
}

const SHAMAN: &str = "Krark-Clan Shaman";
const TOXIN: &str = "Toxin Analysis";

// Count only visible ground creatures that would actually take lethal
// damage. The Shaman itself and our other ground creatures are part of
// the cost. Penalize spending the last artifact without a favorable trade.
fn sweep_value(g: &GameState, p: PlayerId, touch: bool) -> i32 {
    let mut net = 0;
    for &id in &g.battlefield {
        if g.is_face_down(id) {
            return i32::MIN;
        }
        let Some(o) = g.object(id) else { continue };
        if !o.is_creature()
            || g.current_has_static_ability_id(id, Key::Flying)
            || g.current_has_static_ability_id(id, Key::Indestructible)
        {
            continue;
        }
        let power = g.calculated_power(id).unwrap_or_default().clamp(0, 12);
        let hp = g.calculated_toughness(id).unwrap_or_default().clamp(0, 20);
        if !touch && hp.saturating_sub(g.damage_on(id).min(20) as i32) > 1 {
            continue;
        }
        let value = if power == 0 { 1 } else { 2 + power + hp.min(6) };
        if g.controller_of(o) == p {
            net -= value
        } else {
            net += value
        }
    }
    net
}
fn fodder(g: &GameState, p: PlayerId, id: ObjectId) -> Option<u8> {
    if !ours(g, p, id)
        || !g
            .object(id)?
            .card_types
            .contains(&crate::CardType::Artifact)
    {
        return None;
    }
    if name(g, id) == Some("Clue Token") {
        return Some(80);
    }
    expendable(g, p, id)
}
pub fn shaman_cost(mode: Plan, g: &GameState, c: &SelectObjectsContext) -> Option<ObjectId> {
    if c.min != 1
        || c.max != Some(1)
        || c.aggregate_constraint.is_some()
        || !(c.description.starts_with("Sacrifice ")
            || mode == Plan::Timing && c.description.to_ascii_lowercase().contains("sacrifice"))
        || name(g, c.source?) != Some(SHAMAN)
    {
        return None;
    }
    c.candidates
        .iter()
        .filter(|v| {
            v.legal
                && c.selection_satisfies_alternatives(&[v.id])
                && c.selection_satisfies_relation_filter(g, &[v.id])
        })
        .filter_map(|v| Some((fodder(g, c.player, v.id)?, v.id)))
        .max_by_key(|v| v.0)
        .map(|v| v.1)
}
pub fn toxin_target(g: &GameState, c: &TargetsContext) -> Option<Target> {
    let [r] = c.requirements.as_slice() else {
        return None;
    };
    if r.min_targets != 1
        || r.max_targets != Some(1)
        || name(g, c.source) != Some(TOXIN)
        || sweep_value(g, c.player, true) < 2
    {
        return None;
    }
    r.legal_targets.iter().copied().find(|t| {
        matches!(*t,Target::Object(id) if ours(g,c.player,id) && name(g,id)==Some(SHAMAN))
            && validate_flat_target_assignment(&c.requirements, &[*t])
    })
}
pub fn sweep<'a>(
    a: &Agent<'_>,
    g: &GameState,
    p: PlayerId,
    actions: impl Iterator<Item = &'a LegalAction> + Clone,
) -> Option<(&'a LegalAction, &'static str)> {
    use ironsmith::game_state::Step;
    if !g.stack.is_empty()
        || !(g.turn.active_player == p
            && (matches!(g.turn.phase, Phase::FirstMain | Phase::NextMain)
                || plan(a, p) == Plan::Timing && g.turn.step == Some(Step::Upkeep))
            || g.turn.active_player != p
                && matches!(
                    g.turn.step,
                    Some(Step::BeginCombat | Step::DeclareAttackers | Step::End)
                ))
    {
        return None;
    }
    let source = g.battlefield.iter().copied().find(|&id| {
        ours(g, p, id)
            && name(g, id) == Some(SHAMAN)
            && g.object(id)
                .is_some_and(|o| !a.used_sources.contains(&o.stable_id.object_id()))
    })?;
    let ready = g.current_has_static_ability_id(source, Key::Deathtouch);
    let have_artifact = g.battlefield.iter().any(|&id| fodder(g, p, id).is_some());
    let raw = sweep_value(g, p, ready);
    if !ready && (!have_artifact || raw < 2) && sweep_value(g, p, true) >= 2 {
        if let Some(act) = actions.clone().find(|act| {
            let LegalAction::CastSpell {
                spell_id,
                from_zone: ironsmith::Zone::Hand,
                ..
            } = act
            else {
                return false;
            };
            name(g, *spell_id) == Some(TOXIN)
        }) {
            return Some((act, "shaman_toxin"));
        }
    }
    if !have_artifact || raw < 2 {
        return None;
    }
    for act in actions {
        if let LegalAction::ActivateAbility {
            source: id,
            ability_index,
        } = *act
            && id == source
            && g.current_ability(id, ability_index)
                .is_some_and(|v| !v.is_mana_ability())
        {
            return Some((
                act,
                if ready {
                    "shaman_touch"
                } else {
                    "shaman_sweep"
                },
            ));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        CardDefinition, Subtype, Zone,
        finishers::tests::{compile, land, puzzle, test_model},
        interaction::Lists,
    };
    use ironsmith::decisions::context::{SelectableObject, TargetRequirementContext};
    fn spell(n: &str) -> CardDefinition {
        let raw = match n {
            WILD => {
                "Mana cost: {1}{R}\nType: Sorcery\nDestroy target land. Its controller may search their library for a basic land card, put it onto the battlefield tapped, then shuffle.\nDraw a card."
            }
            "Slagwoods Bridge" => {
                "Type: Artifact Land\nThis land enters tapped.\nIndestructible\n{T}: Add {R} or {G}."
            }
            WELL => {
                "Mana cost: {2}\nType: Artifact\nWhen this artifact enters or is put into a graveyard from the battlefield, draw a card."
            }
            SHAMAN => {
                "Mana cost: {R}\nType: Creature — Goblin Shaman\nPower/Toughness: 1/1\nSacrifice an artifact: This creature deals 1 damage to each creature without flying."
            }
            TOXIN => {
                "Mana cost: {B}\nType: Instant\nTarget creature gains deathtouch and lifelink until end of turn. Investigate. (Create a Clue token. It's an artifact with \"{2}, Sacrifice this token: Draw a card.\")"
            }
            OFFER => {
                "Mana cost: {1}{B}\nType: Instant\nAs an additional cost to cast this spell, sacrifice an artifact or creature.\nDraw two cards and create a Map token. (It's an artifact with \"{1}, {T}, Sacrifice this token: Target creature you control explores. Activate only as a sorcery.\")"
            }
            BODY => {
                "Mana cost: {2}{R}{G}\nType: Creature — Eldrazi Drone\nPower/Toughness: 2/3\nDevoid (This card has no color.)\nWhen you cast this spell, create two 0/1 colorless Eldrazi Spawn creature tokens with \"Sacrifice this token: Add {C}.\"\nReach\nWhenever you sacrifice another Eldrazi, put a +1/+1 counter on this creature."
            }
            _ => panic!("missing card"),
        };
        compile(n, raw)
    }
    #[test]
    fn protects_lands_and_only_uses_legal_sacrifices() {
        let (mut g, _) = puzzle(&[spell(OFFER)], &[spell("Slagwoods Bridge")], &[]);
        let [p, q] = [0, 1].map(PlayerId::from_index);
        let id = g.players[0].hand[0];
        let action = LegalAction::CastSpell {
            spell_id: id,
            from_zone: Zone::Hand,
            casting_method: ironsmith::CastingMethod::Normal,
        };
        assert!(!allow(&g, p, &action));
        g.create_object_from_definition(&spell(WELL), q, Zone::Hand);
        assert!(!allow(&g, p, &action));
        let bridge = g.battlefield[0];
        let well = g.create_object_from_definition(&spell(WELL), p, Zone::Battlefield);
        assert!(allow(&g, p, &action));
        let mut prompt = SelectObjectsContext::new(
            p,
            Some(id),
            "Sacrifice an artifact or creature",
            vec![
                SelectableObject::new(bridge, "Slagwoods Bridge".to_string()),
                SelectableObject::new(well, WELL.to_string()),
            ],
            1,
            Some(1),
        );
        assert_eq!(select(&g, &prompt), Some(well));
        prompt.candidates[1].legal = false;
        assert_eq!(select(&g, &prompt), None);
    }
    #[test]
    fn wildfire_needs_an_offered_own_indestructible_target() {
        let (mut g, _) = puzzle(&[spell(WILD)], &[land("Forest", Subtype::Forest)], &[]);
        let [p, q] = [0, 1].map(PlayerId::from_index);
        let source = g.players[0].hand[0];
        let bridge = spell("Slagwoods Bridge");
        let enemy = g.create_object_from_definition(&bridge, q, Zone::Battlefield);
        let own = g.create_object_from_definition(&bridge, p, Zone::Battlefield);
        let mut ctx = TargetsContext::new(
            p,
            source,
            "test",
            vec![TargetRequirementContext::single(
                "land",
                vec![Target::Object(g.battlefield[0]), Target::Object(enemy)],
            )],
        );
        assert_eq!(target(&g, &ctx), None);
        ctx.requirements[0].legal_targets.push(Target::Object(own));
        assert_eq!(target(&g, &ctx), Some(Target::Object(own)));
    }
    fn play(
        mut g: GameState,
        mut decks: [Vec<CardDefinition>; 2],
        k: &str,
    ) -> (u32, crate::mechanics::Counts) {
        for n in [WILD, WELL, BODY] {
            let card = spell(n);
            if decks[0].iter().all(|c| c.card.name.as_str() != n) {
                g.create_object_from_definition(&card, PlayerId::from_index(0), Zone::Library);
                decks[0].push(card);
            }
        }
        let m = test_model("wildfire", k);
        let mut a = Agent::new([Seat::Network(&m); 2], 42, false);
        a.spells = true;
        a.prompts.trace = true;
        a.planner.load([&decks[0], &decks[1]]);
        let result = crate::duel::play((g, Lists::new([&decks[0], &decks[1]])), &mut a);
        assert!(
            matches!(result, Ok(Some(0))),
            "{result:?} turn {} {:?}",
            a.prompts.turn,
            a.events[0]
        );
        (a.prompts.turn, a.events[0].clone())
    }
    #[test]
    fn shaman_sweeps_large_reach_defenders_then_flier_attacks() {
        let flyer = compile(
            "Flier",
            "Mana cost: {1}{U}\nType: Creature — Bird\nPower/Toughness: 2/2\nFlying",
        );
        let guard = compile(
            "Guard",
            "Mana cost: {3}{G}\nType: Creature — Spider\nPower/Toughness: 4/5\nReach",
        );
        let (mut g, mut d) = puzzle(
            &[spell(TOXIN)],
            &[
                land("Swamp", Subtype::Swamp),
                spell(SHAMAN),
                spell(WELL),
                flyer,
            ],
            &[],
        );
        let p = PlayerId::from_index(0);
        for _ in 0..2 {
            g.create_object_from_definition(&guard, PlayerId::from_index(1), Zone::Battlefield);
            d[1].push(guard.clone());
        }
        assert!(sweep_value(&g, p, false) < 2 && sweep_value(&g, p, true) >= 2);
        g.players[1].life = 2;
        let (turn, e) = play(g, d, "timing-v1");
        assert_eq!(turn, 1, "{e:?}");
        for k in [
            "shaman_toxin",
            "shaman_target",
            "shaman_touch",
            "shaman_sacrifice",
            "shaman_well",
        ] {
            assert_eq!(e.get(k), Some(&1), "{k} {e:?}");
        }
    }
    #[test]
    fn lethal_wildfire_turn_preserves_the_bridge_and_finds_a_basic() {
        let (mut g, d) = puzzle(
            &[spell(WILD)],
            &[
                land("Mountain", Subtype::Mountain),
                land("Forest", Subtype::Forest),
                spell("Slagwoods Bridge"),
                crate::curriculum::creature("Clock", (3, 3)).build(),
            ],
            &[],
        );
        g.players[1].life = 3;
        let (turn, e) = play(g, d, "bridge-v1");
        assert_eq!(turn, 1, "{e:?}");
        assert_eq!(e.get("wild_bridge"), Some(&1), "{e:?}");
        assert_eq!(e.get("four_lands_turn"), Some(&1), "{e:?}");
    }
}
