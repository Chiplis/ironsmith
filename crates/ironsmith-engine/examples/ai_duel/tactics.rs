//! Use the compiled spell and public state to rank legal tactical choices.
pub mod damage;
pub mod removal;
pub mod variable;
use crate::{
    Agent, Seat,
    cards::{self, Features},
    mechanics,
};
use ironsmith::{
    GameState, PlayerId, decision::LegalAction, decisions::context::TargetsContext,
    game_state::Target, targeting::validate_flat_target_assignment,
};
use ironsmith_core::StaticAbilityId as Key;

pub fn enabled(agent: &Agent<'_>, p: PlayerId) -> bool {
    matches!(agent.seats[p.index()],Seat::Network(m) if m.tactics)
}

// Pitch spells trade a second card for tempo. Avoid spending both on a
// blank trigger, or on a late mana rock with a developed opposing board.
pub fn guard(a: &Agent<'_>, p: PlayerId) -> bool {
    matches!(a.seats[p.index()],Seat::Network(m) if m.guard)
}
fn opponent_creature(g: &GameState, p: PlayerId, id: ironsmith::ObjectId) -> bool {
    g.battlefield.contains(&id)
        && !g.is_face_down(id)
        && g.object(id)
            .is_some_and(|o| o.is_creature() && g.controller_of(o) != p)
}
fn low_impact(spell: &str, lands: usize) -> bool {
    lands >= 3
        && matches!(
            spell,
            "Talisman of Resilience"
                | "Talisman of Dominance"
                | "Talisman of Progress"
                | "Mind Stone"
                | "Arcane Signet"
                | "Coldsteel Heart"
                | "Fellwar Stone"
        )
}
pub fn conserve(g: &GameState, p: PlayerId, act: &LegalAction) -> Option<&'static str> {
    let LegalAction::CastSpell {
        spell_id,
        casting_method: ironsmith::CastingMethod::Alternative(_),
        ..
    } = act
    else {
        return None;
    };
    if !g.players[p.index()].hand.contains(spell_id) {
        return None;
    }
    match g.object(*spell_id)?.name.as_str() {
        "Solitude" if !g.battlefield.iter().any(|&id| opponent_creature(g, p, id)) => {
            Some("save_solitude")
        }
        "Force of Negation" if g.stack.len() == 1 => {
            let top = g.stack.last()?;
            if top.controller == p || top.ability_id.is_some() || g.is_face_down(top.object_id) {
                return None;
            }
            let lands = g
                .battlefield
                .iter()
                .filter(|&&id| {
                    !g.is_face_down(id)
                        && g.object(id)
                            .is_some_and(|o| g.controller_of(o) == top.controller && o.is_land())
                })
                .count();
            low_impact(g.object(top.object_id)?.name.as_str(), lands).then_some("save_force")
        }
        _ => None,
    }
}
// An optional ETB can legally exile a friendly card. Decline if there
// is no legal opposing creature. Do not transfer this rule to mandatory prompts.
pub fn solitude(g: &GameState, c: &TargetsContext) -> Option<Vec<Target>> {
    let [req] = c.requirements.as_slice() else {
        return None;
    };
    if req.min_targets != 0
        || req.max_targets != Some(1)
        || g.is_face_down(c.source)
        || g.object(c.source)?.name.as_str() != "Solitude"
    {
        return None;
    }
    let best = req
        .legal_targets
        .iter()
        .copied()
        .filter_map(|t| {
            let Target::Object(id) = t else { return None };
            if !opponent_creature(g, c.player, id)
                || !validate_flat_target_assignment(&c.requirements, &[t])
            {
                return None;
            }
            let power = g.calculated_power(id).unwrap_or(0).max(0);
            let toughness = g.calculated_toughness(id).unwrap_or(0).max(0);
            Some(((power, toughness), t))
        })
        .max_by_key(|v| v.0);
    let result = best.map_or_else(Vec::new, |(_, t)| vec![t]);
    validate_flat_target_assignment(&c.requirements, &result).then_some(result)
}

#[derive(PartialEq, Eq, Clone, Copy, Debug)]
enum Intent {
    Counter,
    Remove,
    Exile,
    Burn(i32),
    Grow,
    Discard,
    Other,
}
fn intent(f: &Features) -> Intent {
    let spell = |suffix: &str| {
        f.keys()
            .any(|k| k.starts_with("spell.") && k.ends_with(suffix))
    };
    if let Some(&n) = f.get("direct_damage.amount") {
        return Intent::Burn(n as i32);
    }
    if !spell(".target") || spell(".modal") {
        return Intent::Other;
    }
    if spell(".CounterEffect") && spell(".zone.stack") {
        return Intent::Counter;
    }
    if spell(".zone.battlefield") {
        if spell(".DestroyEffect") {
            return Intent::Remove;
        }
        if spell(".ExileEffect") && !spell(".ReturnToBattlefieldEffect") {
            return Intent::Exile;
        }
        if f.iter()
            .any(|(k, &v)| k.starts_with("spell.") && k.ends_with(".stat_change.power") && v > 0.)
        {
            return Intent::Grow;
        }
    }
    if spell(".DiscardEffect") {
        return Intent::Discard;
    }
    Intent::Other
}

// Do not spend a counter on our own stack or aim single-target removal
// at our own board when the opponent has no matching permanents.
pub fn consider(g: &GameState, p: PlayerId, act: &LegalAction) -> bool {
    let LegalAction::CastSpell { spell_id, .. } = act else {
        return true;
    };
    let Some(o) = g.object(*spell_id) else {
        return false;
    };
    let f = cards::features(o);
    match intent(&f) {
        Intent::Counter => g
            .stack
            .last()
            .is_some_and(|s| s.controller != p && s.ability_id.is_none()),
        Intent::Remove | Intent::Exile | Intent::Grow => {
            let ally = intent(&f) == Intent::Grow;
            let creature = f
                .keys()
                .any(|k| k.starts_with("spell.") && k.ends_with(".type.creature"));
            g.battlefield.iter().any(|&id| {
                g.object(id).is_some_and(|x| {
                    (g.controller_of(x) == p) == ally && (!creature || x.is_creature())
                })
            })
        }
        Intent::Burn(_)
            if !f
                .keys()
                .any(|k| k.ends_with(".any_target") || k.contains(".player.")) =>
        {
            g.battlefield.iter().any(|&id| {
                g.object(id)
                    .is_some_and(|x| g.controller_of(x) != p && x.is_creature())
            })
        }
        _ => true,
    }
}

// Save a card for a higher-impact turn. Land counts are an estimate of
// tax payments, never a claim about mana abilities or cards in hand.
fn counter_cost(name: &str, pitch: bool, value: u32, spare: usize, minor: bool) -> Option<u32> {
    let tax = match name {
        "Daze" => 1,
        "Spell Pierce" => 2,
        "Metallic Rebuke" | "No More Lies" => 3,
        _ => 0,
    };
    if minor || (tax > 0 && spare >= tax) {
        return None;
    }
    // Spend a narrow answer before a flexible one, preserve pitch cards.
    let flexibility = match name {
        "Spell Snare" | "Mental Misstep" | "Dispel" | "Consign to Memory" => 0,
        _ if tax > 0 => 1,
        _ => 2,
    };
    Some(20 * u32::from(pitch) + 3 * flexibility + value.min(6))
}
fn counter_window<'a>(
    g: &GameState,
    p: PlayerId,
    acts: &[&'a LegalAction],
) -> Option<(&'a LegalAction, &'static str)> {
    let top = g.stack.last()?;
    if top.controller == p || top.ability_id.is_some() || g.is_face_down(top.object_id) {
        return None;
    }
    let spell = g.object(top.object_id)?;
    let foe = top.controller.index();
    let spare = crate::interaction::mana_up(g, foe) + g.players[foe].mana_pool.total() as usize;
    let minor = g.stack.len() == 1
        && g.players[p.index()].life > 6
        && matches!(
            spell.name.as_str(),
            "Ponder"
                | "Preordain"
                | "Brainstorm"
                | "Consider"
                | "Opt"
                | "Gitaxian Probe"
                | "Street Wraith"
                | "Wrenn's Resolve"
                | "Reckless Impulse"
                | "Manamorphose"
                | "Mishra's Bauble"
                | "Lorien Revealed"
        );
    let mut held = false;
    let mut best = None;
    for &a in acts {
        let LegalAction::CastSpell {
            spell_id,
            casting_method,
            ..
        } = a
        else {
            continue;
        };
        let Some(o) = g.object(*spell_id) else {
            continue;
        };
        let f = cards::features(o);
        match intent(&f) {
            Intent::Burn(n)
                if n >= g.players[foe].life
                    && f.contains_key("spell.DealDamageEffect.any_target") =>
            {
                return Some((a, "lethal_burn"));
            }
            Intent::Counter => {
                let pitch = matches!(casting_method, ironsmith::CastingMethod::Alternative(_));
                let value = o.mana_cost.as_ref().map_or(0, |m| m.mana_value() as u32);
                if let Some(cost) = counter_cost(o.name.as_str(), pitch, value, spare, minor) {
                    if best.is_none_or(|(s, _)| cost < s) {
                        best = Some((cost, a));
                    }
                } else {
                    held = true;
                }
            }
            _ => {}
        }
    }
    if let Some((_, a)) = best {
        return Some((a, "select_counter"));
    }
    if held {
        return acts
            .iter()
            .copied()
            .find(|a| matches!(a, LegalAction::PassPriority))
            .map(|a| (a, if minor { "save_counter" } else { "save_tax" }));
    }
    None
}
#[test]
fn counter_order_respects_tax_and_card_cost() {
    assert_eq!(counter_cost("Daze", true, 2, 1, false), None);
    assert_eq!(counter_cost("Force of Will", true, 5, 0, true), None);
    let hard = counter_cost("Counterspell", false, 2, 2, false).unwrap();
    assert!(hard < counter_cost("Force of Will", true, 5, 0, false).unwrap());
    assert!(counter_cost("Spell Pierce", false, 1, 1, false).unwrap() < hard);
}

pub fn reaction<'a>(
    reserve: bool,
    g: &GameState,
    p: PlayerId,
    acts: &[&'a LegalAction],
) -> Option<(&'a LegalAction, &'static str)> {
    if reserve && let Some(choice) = counter_window(g, p, acts) {
        return Some(choice);
    }
    let top = g.stack.last();
    let their_life = g.players[p.index() ^ 1].life;
    for &act in acts {
        let LegalAction::CastSpell { spell_id, .. } = act else {
            continue;
        };
        let Some(o) = g.object(*spell_id) else {
            continue;
        };
        let f = cards::features(o);
        match intent(&f) {
            Intent::Burn(n)
                if n >= their_life && f.contains_key("spell.DealDamageEffect.any_target") =>
            {
                return Some((act, "lethal_burn"));
            }
            Intent::Counter if top.is_some_and(|s| s.controller != p && s.ability_id.is_none()) => {
                return Some((act, "counter"));
            }
            _ => {}
        }
    }
    if top.is_some_and(|s| s.controller == p) {
        return acts
            .iter()
            .copied()
            .find(|a| matches!(a, LegalAction::PassPriority))
            .map(|a| (a, "hold_stack"));
    }
    None
}

pub fn target(g: &GameState, c: &TargetsContext) -> Option<(Target, &'static str)> {
    let [req] = c.requirements.as_slice() else {
        return None;
    };
    if req.min_targets != 1 || req.max_targets != Some(1) || g.is_face_down(c.source) {
        return None;
    }
    let goal = intent(&cards::features(g.object(c.source)?));
    if goal == Intent::Other {
        return None;
    }
    let me = c.player;
    let mut best = None;
    for &t in &req.legal_targets {
        if !validate_flat_target_assignment(&c.requirements, &[t]) {
            continue;
        }
        let (score, label) = match t {
            Target::Player(p) if p != me => match goal {
                Intent::Burn(n) if n >= g.players[p.index()].life => (100000, "lethal_target"),
                Intent::Burn(n) if n + 3 >= g.players[p.index()].life => (250, "burn_face"),
                Intent::Burn(_) => (20, "burn_face"),
                Intent::Discard => (100, "target_enemy"),
                _ => continue,
            },
            Target::Object(id) if goal == Intent::Counter => {
                let Some(i) = g
                    .stack
                    .iter()
                    .rposition(|e| e.object_id == id && e.controller != me)
                else {
                    continue;
                };
                (100 + i as i64, "target_enemy")
            }
            Target::Object(id) if g.battlefield.contains(&id) && !g.is_face_down(id) => {
                let Some(o) = g.object(id) else { continue };
                let friendly = g.controller_of(o) == me;
                if friendly != (goal == Intent::Grow) || goal == Intent::Discard {
                    continue;
                }
                let power = g.calculated_power(id).unwrap_or(0).max(0) as i64;
                let hp = g.calculated_toughness(id).unwrap_or(0) as i64 - g.damage_on(id) as i64;
                let value = 40
                    + power * 12
                    + hp.max(0) * 3
                    + o.mana_cost.as_ref().map_or(0, |v| v.mana_value() as i64) * 5;
                match goal {
                    Intent::Grow => (value, "target_friend"),
                    Intent::Exile => (value, "target_enemy"),
                    Intent::Remove | Intent::Burn(_)
                        if mechanics::has(g, id, Key::Indestructible) =>
                    {
                        continue;
                    }
                    Intent::Burn(n) if hp > n as i64 => (1, "target_enemy"),
                    Intent::Remove | Intent::Burn(_) => (value, "target_enemy"),
                    _ => continue,
                }
            }
            _ => continue,
        };
        if best.is_none_or(|(s, _, _)| score > s) {
            best = Some((score, t, label))
        }
    }
    best.map(|(_, t, k)| (t, k))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ironsmith::{Zone, decisions::context::TargetRequirementContext};
    #[test]
    fn burn_finds_middle_target_and_prioritizes_lethal() {
        let mut g = GameState::new(vec!["a".into(), "b".into()], 20);
        let [a, b] = [0, 1].map(PlayerId::from_index);
        let spell = ironsmith_compiler_runtime::compile_to_runtime_definition(
            "Sparks",
            "Mana cost: {R}\nType: Instant\nSparks deals 3 damage to any target.",
            false,
        )
        .unwrap();
        let source = g.create_object_from_definition(&spell, a, Zone::Stack);
        let add = |g: &mut GameState, p, body| {
            g.create_object_from_definition(
                &crate::curriculum::creature("Body", body).build(),
                p,
                Zone::Battlefield,
            )
        };
        let ally = add(&mut g, a, (10, 1));
        let danger = add(&mut g, b, (6, 3));
        let big = add(&mut g, b, (7, 6));
        let req = TargetRequirementContext::single(
            "target",
            vec![
                Target::Object(ally),
                Target::Object(danger),
                Target::Player(b),
                Target::Object(big),
            ],
        );
        let mut c = TargetsContext::new(a, source, "test", vec![req]);
        assert_eq!(target(&g, &c).unwrap().0, Target::Object(danger));
        g.players[1].life = 3;
        assert_eq!(target(&g, &c).unwrap().0, Target::Player(b));
        c.requirements[0].legal_targets = vec![Target::Object(ally)];
        assert!(target(&g, &c).is_none());
    }

    #[test]
    fn solitude_never_pitches_into_an_empty_board_or_exiles_our_own_creature() {
        let mut g = GameState::new(vec!["a".into(), "b".into()], 20);
        let [p, q] = [0, 1].map(PlayerId::from_index);
        let body = |n, pt| crate::curriculum::creature(n, pt).build();
        let solitude = body("Solitude", (3, 2));
        let id = g.create_object_from_definition(&solitude, p, Zone::Hand);
        let cast = LegalAction::CastSpell {
            spell_id: id,
            from_zone: Zone::Hand,
            casting_method: ironsmith::CastingMethod::Alternative(0),
        };
        assert_eq!(conserve(&g, p, &cast), Some("save_solitude"));
        let ally = g.create_object_from_definition(&body("Ally", (9, 9)), p, Zone::Battlefield);
        let enemy = g.create_object_from_definition(&body("Enemy", (4, 3)), q, Zone::Battlefield);
        assert_eq!(conserve(&g, p, &cast), None);
        let source = g.create_object_from_definition(&solitude, p, Zone::Battlefield);
        let mut req = TargetRequirementContext::single("creature", vec![Target::Object(ally)]);
        req.min_targets = 0;
        let mut c = TargetsContext::new(p, source, "test", vec![req]);
        assert_eq!(super::solitude(&g, &c), Some(vec![]));
        c.requirements[0].legal_targets.push(Target::Object(enemy));
        assert_eq!(super::solitude(&g, &c), Some(vec![Target::Object(enemy)]));
        c.requirements[0].min_targets = 1;
        assert!(super::solitude(&g, &c).is_none());
    }
    #[test]
    fn an_early_accelerator_and_a_real_threat_still_allow_force() {
        assert!(low_impact("Talisman of Resilience", 4));
        assert!(!low_impact("Talisman of Resilience", 1));
        assert!(!low_impact("Karn, the Great Creator", 5));
        assert!(!low_impact("Expedition Map", 5));
    }
}
