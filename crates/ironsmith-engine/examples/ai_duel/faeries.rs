//! Tempo policies. Only use public permanents and spells, the acting hand,
//! declared attackers, and choices explicitly offered to this player.
use crate::{Agent, GameState, PlayerId, Seat, Subtype};
use ironsmith::{
    ObjectId,
    combat_state::{AttackTarget, get_attack_target, is_unblocked},
    decision::LegalAction,
    decisions::context::{BooleanContext, SelectObjectsContext, TargetsContext},
    game_state::{Phase, Step, Target},
    targeting::validate_flat_target_assignment,
};
const SPRITE: &str = "Spellstutter Sprite";
const NINJA: &str = "Ninja of the Deep Hours";
const HACKER: &str = "Moon-Circuit Hacker";
const AMBUSH: &str = "Mukotai Ambusher";
const SEER: &str = "Faerie Seer";
const STRIX: &str = "Baleful Strix";
const MISCREANT: &str = "Faerie Miscreant";
const SNAP: &str = "Snap";
const INTRUDER: &str = "Brinebarrow Intruder";
const CAM: &str = "Sewer-veillance Cam";
const COUNTER: &str = "Counterspell";
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Plan {
    Off,
    Flash,
    Ninja,
    Develop,
    Reserve,
    Tempo,
}
impl Plan {
    pub fn parse(v: Option<&serde_json::Value>) -> Result<Self, String> {
        match v {
            None => Ok(Self::Off),
            Some(s) if s == "sprite-v1" => Ok(Self::Flash),
            Some(s) if s == "ninja-v1" => Ok(Self::Ninja),
            Some(s) if s == "develop-v1" => Ok(Self::Develop),
            Some(s) if s == "reserve-v1" => Ok(Self::Reserve),
            Some(s) if s == "tempo-v1" => Ok(Self::Tempo),
            _ => Err("unknown Faeries policy".into()),
        }
    }
}
fn shell(a: &Agent<'_>, p: PlayerId) -> bool {
    let deck = &a.lists.starting()[p.index()];
    [SPRITE, HACKER, NINJA, SEER]
        .iter()
        .all(|n| deck.contains_key(*n))
}
pub fn plan(a: &Agent<'_>, p: PlayerId) -> Plan {
    match a.seats[p.index()] {
        Seat::Network(m) if m.faeries != Plan::Off && shell(a, p) => m.faeries,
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
        && g.object(id)
            .is_some_and(|o| o.is_creature() && g.controller_of(o) == p)
}
fn count(g: &GameState, p: PlayerId) -> u32 {
    g.battlefield
        .iter()
        .filter(|&&id| ours(g, p, id) && g.calculated_subtypes(id).contains(&Subtype::Faerie))
        .count() as u32
}
fn responds(g: &GameState, p: PlayerId) -> bool {
    let Some(spell) = g.stack.last() else {
        return false;
    };
    if spell.ability_id.is_some() || spell.controller == p || g.is_face_down(spell.object_id) {
        return false;
    }
    g.object(spell.object_id)
        .is_some_and(|o| o.mana_cost.as_ref().map_or(0, |m| m.mana_value()) <= count(g, p) + 1)
}
pub fn target(g: &GameState, c: &TargetsContext) -> Option<Target> {
    let [req] = c.requirements.as_slice() else {
        return None;
    };
    let p = c.player;
    if req.min_targets != 1
        || req.max_targets != Some(1)
        || !ours(g, p, c.source)
        || name(g, c.source) != Some(SPRITE)
    {
        return None;
    }
    g.stack
        .iter()
        .rev()
        .filter(|v| v.controller != p && v.ability_id.is_none())
        .map(|v| Target::Object(v.object_id))
        .find(|&t| {
            req.legal_targets.contains(&t) && validate_flat_target_assignment(&c.requirements, &[t])
        })
}
fn before_damage(g: &GameState, p: PlayerId) -> bool {
    g.turn.active_player == p
        && g.turn.phase == Phase::Combat
        && g.turn.step == Some(Step::DeclareBlockers)
}
fn return_score(g: &GameState, p: PlayerId, id: ObjectId) -> Option<i32> {
    let combat = g.combat.as_ref()?;
    if !ours(g, p, id)
        || !is_unblocked(combat, id)
        || !matches!(get_attack_target(combat, id), Some(AttackTarget::Player(q)) if *q != p)
    {
        return None;
    }
    let value = match name(g, id)? {
        SPRITE => 12,
        STRIX => 11,
        SEER => 10,
        MISCREANT | INTRUDER => 9,
        NINJA | HACKER | AMBUSH => return None,
        _ => 5,
    };
    let power = g.calculated_power(id).unwrap_or(0);
    (power <= 2).then_some(value - power)
}
pub fn choose(g: &GameState, c: &SelectObjectsContext) -> Option<ObjectId> {
    if !before_damage(g, c.player)
        || c.min != 1
        || c.max != Some(1)
        || c.aggregate_constraint.is_some()
    {
        return None;
    }
    let id = c.source?;
    if !g.players[c.player.index()].hand.contains(&id)
        || !matches!(name(g, id), Some(NINJA | HACKER | AMBUSH))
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
        .filter_map(|v| Some((return_score(g, c.player, v.id)?, v.id)))
        .max_by_key(|t| t.0)
        .map(|v| v.1)
}
pub fn draw(g: &GameState, c: &BooleanContext) -> bool {
    let Some(id) = c.source else { return false };
    c.can_accept
        && ours(g, c.player, id)
        && matches!(name(g, id), Some(NINJA | HACKER))
        && g.players[c.player.index()].library.len() > 2
        && c.description.to_ascii_lowercase().contains("draw")
}
pub fn hold(mode: Plan, g: &GameState, p: PlayerId, act: &LegalAction) -> bool {
    let LegalAction::CastSpell { spell_id, .. } = *act else {
        return false;
    };
    if !g.players[p.index()].hand.contains(&spell_id) {
        return false;
    }
    if mode >= Plan::Reserve && conserve(g, p, spell_id) {
        return true;
    }
    if mode >= Plan::Tempo && wait_tempo(g, p, spell_id) {
        return true;
    }
    let main = g.turn.active_player == p && g.turn.phase == Phase::FirstMain;
    match name(g, spell_id) {
        Some(SPRITE) => !responds(g, p),
        Some(NINJA | HACKER | AMBUSH) if mode >= Plan::Ninja => {
            main && g
                .battlefield
                .iter()
                .any(|&id| ours(g, p, id) && !g.is_tapped(id))
        }
        Some(SNAP | INTRUDER | CAM) if mode == Plan::Develop => g.turn.phase == Phase::Beginning,
        _ => false,
    }
}
pub fn priority<'a>(
    a: &Agent<'_>,
    g: &GameState,
    p: PlayerId,
    actions: impl Iterator<Item = &'a LegalAction> + Clone,
) -> Option<(&'a LegalAction, &'static str)> {
    let mode = plan(a, p);
    let hand = &g.players[p.index()].hand;
    let cast = |n: &str| {
        actions.clone().find(|act| {
            let LegalAction::CastSpell { spell_id, .. } = act else {
                return false;
            };
            hand.contains(spell_id) && name(g, *spell_id) == Some(n)
        })
    };
    if !g.stack.is_empty() {
        if let Some(act) = cast(SPRITE)
            && responds(g, p)
        {
            return Some((act, "fae_response"));
        }
        return None;
    }
    if mode < Plan::Ninja {
        return None;
    }
    if before_damage(g, p)
        && g.battlefield
            .iter()
            .any(|&id| return_score(g, p, id).is_some())
    {
        for n in [NINJA, HACKER, AMBUSH] {
            if let Some(act) = actions.clone().find(|act| {
                let LegalAction::ActivateAbility { source, .. } = act else {
                    return false;
                };
                hand.contains(source)
                    && name(g, *source) == Some(n)
                    && g.object(*source)
                        .is_some_and(|o| !a.used_sources.contains(&o.stable_id.object_id()))
            }) {
                return Some((act, "fae_swap"));
            }
        }
    }
    if mode == Plan::Develop && g.turn.active_player == p && g.turn.phase == Phase::FirstMain {
        let can_attack = g
            .battlefield
            .iter()
            .any(|&id| ours(g, p, id) && !g.is_tapped(id));
        let ready = hand
            .iter()
            .any(|&id| matches!(name(g, id), Some(NINJA | HACKER | AMBUSH)));
        if !can_attack || !ready {
            for n in [SEER, MISCREANT, STRIX, "Augur of Bolas"] {
                if let Some(act) = cast(n) {
                    return Some((act, "fae_body"));
                }
            }
        }
    }
    None
}
pub fn observe(a: &mut Agent<'_>, g: &GameState) {
    if !a.prompts.trace {
        return;
    }
    for i in 0..2 {
        let p = PlayerId::from_index(i as u8);
        if !shell(a, p) {
            continue;
        }
        let ev = &mut a.events[i];
        let Ok(casts) = g
            .turn_store
            .turn_history
            .checked_spell_cast_history(&[p], None)
        else {
            ev.insert("missing_cast_history", 1);
            continue;
        };
        for (_, o) in casts {
            if o.face_down {
                continue;
            }
            let tag = match o.name.as_str() {
                SPRITE => "fae_sprite",
                SEER => "fae_seer",
                NINJA => "fae_ninja",
                HACKER => "fae_hacker",
                STRIX => "fae_strix",
                MISCREANT => "fae_miscreant",
                COUNTER => "fae_counter",
                SNAP => "fae_snap",
                CAM => "fae_cam",
                "Snuff Out" => "fae_snuff",
                "Cast Down" => "fae_down",
                "Brainstorm" => "fae_brain",
                "Of One Mind" => "fae_mind",
                _ => continue,
            };
            ev.insert(tag, 1);
        }
        let turn = u64::from(g.turn.turn_number).div_ceil(2);
        for &id in &g.battlefield {
            if !ours(g, p, id) {
                continue;
            }
            if matches!(name(g, id), Some(NINJA | HACKER | AMBUSH)) {
                ev.entry("fae_ninja_turn").or_insert(turn);
                if before_damage(g, p) && g.combat.as_ref().is_some_and(|v| is_unblocked(v, id)) {
                    ev.entry("fae_open_ninja").or_insert(turn);
                }
            }
            if matches!(name(g, id), Some(SEER | MISCREANT | SPRITE | STRIX)) {
                ev.entry("fae_flier_turn").or_insert(turn);
            }
        }
    }
}
// Keep enough mana to exchange a small attacker before combat damage.
// Once blockers are declared, the offered activated actions decide the line.
fn reserve(g: &GameState, p: PlayerId) -> u32 {
    if g.turn.active_player != p || !g.stack.is_empty() {
        return 0;
    }
    let pre = matches!(g.turn.phase, Phase::Beginning | Phase::FirstMain)
        || matches!(
            g.turn.step,
            Some(Step::BeginCombat | Step::DeclareAttackers)
        );
    if !pre {
        return 0;
    }
    let cost = g.players[p.index()]
        .hand
        .iter()
        .filter_map(|&id| match name(g, id) {
            Some(HACKER) => Some(1),
            Some(NINJA | AMBUSH) => Some(2),
            _ => None,
        })
        .min()
        .unwrap_or(0);
    if cost == 0 {
        return 0;
    }
    for &id in &g.battlefield {
        if !ours(g, p, id)
            || !matches!(
                name(g, id),
                Some(SEER | MISCREANT | SPRITE | STRIX | INTRUDER | "Harrier Strix")
            )
        {
            continue;
        }
        let ready = if g.turn.step == Some(Step::DeclareAttackers) {
            g.combat
                .as_ref()
                .is_some_and(|v| get_attack_target(v, id).is_some())
        } else {
            !g.is_tapped(id) && !g.is_summoning_sick(id) && g.can_attack(id)
        };
        if ready {
            return cost;
        }
    }
    0
}
fn conserve(g: &GameState, p: PlayerId, id: ObjectId) -> bool {
    let Some(n) = name(g, id) else { return false };
    if !matches!(
        n,
        SEER | STRIX
            | MISCREANT
            | CAM
            | INTRUDER
            | "Harrier Strix"
            | "Brainstorm"
            | "Augur of Bolas"
            | "Of One Mind"
            | "Thorn of the Black Rose"
            | "Lórien Revealed"
            | "Sunken City"
            | "Refurbished Familiar"
    ) {
        return false;
    }
    let needed = reserve(g, p);
    if needed == 0 {
        return false;
    }
    let cost = g
        .object(id)
        .and_then(|o| o.mana_cost.as_ref())
        .map_or(0, |m| m.mana_value());
    let supply = crate::interaction::mana_up(g, p.index()) as u64
        + g.players[p.index()].mana_pool.total() as u64;
    supply < u64::from(needed + cost)
}
fn oppose(g: &GameState, p: PlayerId, id: ObjectId) -> bool {
    g.battlefield.contains(&id)
        && !g.is_face_down(id)
        && g.object(id)
            .is_some_and(|o| o.is_creature() && g.controller_of(o) != p)
}
fn wait_tempo(g: &GameState, p: PlayerId, id: ObjectId) -> bool {
    let own = g.turn.active_player == p;
    match name(g, id) {
        Some("Sunken City") => {
            crate::interaction::mana_up(g, p.index()) < 4
                || g.battlefield.iter().filter(|&&i| ours(g, p, i)).count() < 2
        }
        Some(SNAP | "Cryoshatter") => {
            !g.battlefield.iter().any(|&id| oppose(g, p, id))
                || own && g.turn.phase == Phase::Beginning
        }
        Some(INTRUDER) if !own => {
            g.turn.step != Some(Step::DeclareAttackers) && g.turn.step != Some(Step::End)
        }
        Some(CAM) => {
            if own {
                g.turn.phase != Phase::FirstMain
                    || !g
                        .battlefield
                        .iter()
                        .any(|&id| oppose(g, p, id) && !g.is_tapped(id))
            } else {
                g.turn.step != Some(Step::BeginCombat)
            }
        }
        _ => false,
    }
}
pub fn disruptive_target(g: &GameState, c: &TargetsContext) -> Option<Target> {
    let [req] = c.requirements.as_slice() else {
        return None;
    };
    if req.min_targets > 1 || req.max_targets != Some(1) || g.is_face_down(c.source) {
        return None;
    }
    let p = c.player;
    let src = g.object(c.source)?;
    if src.owner != p
        || !(g.battlefield.contains(&c.source)
            || g.players[p.index()].hand.contains(&c.source)
            || src.zone == crate::Zone::Stack)
    {
        return None;
    }
    let n = src.name.as_str();
    if !matches!(n, SNAP | CAM | INTRUDER | "Cryoshatter" | "Harrier Strix") {
        return None;
    }
    req.legal_targets
        .iter()
        .copied()
        .filter_map(|t| {
            let Target::Object(id) = t else { return None };
            if !oppose(g, p, id) || !validate_flat_target_assignment(&c.requirements, &[t]) {
                return None;
            }
            if matches!(n, CAM | "Harrier Strix") && g.is_tapped(id) {
                return None;
            }
            let attacking = g
                .combat
                .as_ref()
                .is_some_and(|v| get_attack_target(v, id).is_some());
            let power = g.calculated_power(id).unwrap_or(0);
            Some(((attacking, power), t))
        })
        .max_by_key(|v| v.0)
        .map(|v| v.1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Zone,
        finishers::tests::{puzzle, test_model},
        interaction::Lists,
    };
    use ironsmith::decisions::context::{SelectableObject, TargetRequirementContext};
    fn setup() -> (GameState, PlayerId, PlayerId) {
        let (mut g, _) = puzzle(&[], &[], &[]);
        let [p, q] = [0, 1].map(PlayerId::from_index);
        g.turn.active_player = p;
        g.turn.phase = Phase::FirstMain;
        (g, p, q)
    }
    fn add(g: &mut GameState, p: PlayerId, n: &str, z: Zone) -> ObjectId {
        g.create_object_from_definition(&crate::curriculum::creature(n, (1, 1)).build(), p, z)
    }
    fn agent(m: &crate::policy::Model) -> Agent<'_> {
        let mut a = Agent::new([Seat::Network(m); 2], 42, false);
        let d =
            [SPRITE, NINJA, HACKER, SEER].map(|n| crate::curriculum::creature(n, (1, 1)).build());
        a.lists = Lists::new([&d, &d[..3]]);
        a
    }
    #[test]
    fn deck_gate_checks_the_acting_seat() {
        let m = test_model("faeries", "tempo-v1");
        let a = agent(&m);
        assert!(plan(&a, PlayerId::from_index(0)) == Plan::Tempo);
        assert!(plan(&a, PlayerId::from_index(1)) == Plan::Off);
        assert!(Plan::parse(None).unwrap() == Plan::Off);
        assert!(Plan::parse(Some(&serde_json::json!("other"))).is_err());
    }
    #[test]
    fn sprite_uses_only_public_spells_and_legal_targets() {
        let m = test_model("faeries", "ninja-v1");
        let a = agent(&m);
        for hidden in ["Island", "Lightning Bolt"] {
            let (mut g, p, q) = setup();
            add(&mut g, q, hidden, Zone::Hand);
            add(&mut g, p, hidden, Zone::Library);
            add(&mut g, q, hidden, Zone::Library);
            let id = add(&mut g, p, SPRITE, Zone::Hand);
            let acts = [LegalAction::CastSpell {
                spell_id: id,
                from_zone: Zone::Hand,
                casting_method: ironsmith::CastingMethod::Normal,
            }];
            assert!(hold(Plan::Flash, &g, p, &acts[0]));
            let spell = add(&mut g, q, "spell", Zone::Stack);
            g.stack
                .push(ironsmith::game_state::StackEntry::new(spell, q));
            assert!(!hold(Plan::Flash, &g, p, &acts[0]));
            assert_eq!(priority(&a, &g, p, acts.iter()).unwrap().1, "fae_response");
            let src = add(&mut g, p, SPRITE, Zone::Battlefield);
            let mut ctx = TargetsContext::new(
                p,
                src,
                "counter",
                vec![TargetRequirementContext::single(
                    "spell",
                    vec![Target::Object(spell)],
                )],
            );
            assert_eq!(target(&g, &ctx), Some(Target::Object(spell)));
            ctx.requirements[0].legal_targets.clear();
            assert_eq!(target(&g, &ctx), None);
            g.stack.last_mut().unwrap().controller = p;
            assert!(hold(Plan::Flash, &g, p, &acts[0]));
        }
    }
    #[test]
    fn exchange_requires_an_unblocked_attacker_before_damage() {
        let m = test_model("faeries", "ninja-v1");
        let a = agent(&m);
        let (mut g, p, q) = setup();
        let id = add(&mut g, p, SPRITE, Zone::Battlefield);
        let ninja = add(&mut g, p, HACKER, Zone::Hand);
        let acts = [LegalAction::ActivateAbility {
            source: ninja,
            ability_index: 0,
        }];
        let mut ctx = SelectObjectsContext::new(
            p,
            Some(ninja),
            "return",
            vec![SelectableObject::new(id, SPRITE)],
            1,
            Some(1),
        );
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareBlockers);
        let mut combat = ironsmith::CombatState::default();
        combat.attackers.push(ironsmith::AttackerInfo {
            creature: id,
            target: AttackTarget::Player(q),
        });
        g.combat = Some(combat);
        assert!(priority(&a, &g, p, acts.iter()).is_none());
        g.combat.as_mut().unwrap().block_declaration_complete = true;
        assert_eq!(priority(&a, &g, p, acts.iter()).unwrap().1, "fae_swap");
        assert_eq!(choose(&g, &ctx), Some(id));
        ctx.candidates[0].legal = false;
        assert_eq!(choose(&g, &ctx), None);
        g.combat.as_mut().unwrap().blocked_attackers.insert(id);
        assert!(priority(&a, &g, p, acts.iter()).is_none());
        g.combat.as_mut().unwrap().blocked_attackers.remove(&id);
        g.turn.step = Some(Step::CombatDamage);
        assert!(priority(&a, &g, p, acts.iter()).is_none());
    }
    #[test]
    fn disruption_avoids_friendly_or_tapped_targets() {
        let (mut g, p, q) = setup();
        let src = add(&mut g, p, CAM, Zone::Battlefield);
        let id = add(&mut g, q, "enemy", Zone::Battlefield);
        let c = TargetsContext::new(
            p,
            src,
            "tap",
            vec![TargetRequirementContext::single(
                "creature",
                vec![Target::Object(src), Target::Object(id)],
            )],
        );
        assert_eq!(disruptive_target(&g, &c), Some(Target::Object(id)));
        g.tap(id);
        assert_eq!(disruptive_target(&g, &c), None);
    }
}
