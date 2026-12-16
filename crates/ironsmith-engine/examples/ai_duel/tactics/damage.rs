//! Complement the one-instruction damage policy with compiled target roles.
//! Never transfer a damage preference to a separate draw or return role.
use super::*;
use crate::position::Allocation;
use ironsmith::game_state::Step;
pub fn enabled(a: &Agent<'_>, p: PlayerId) -> bool {
    matches!(a.seats[p.index()],Seat::Network(m)if m.planner.as_ref().is_some_and(|n|matches!(n.allocation(),Allocation::Aim|Allocation::Variable)))
}
fn amount(f: &Features) -> Option<i32> {
    // A triggered damage ability on a permanent is not a spell target.
    // Leave the original dedicated policy in charge of unconditional burn.
    if super::intent(f) != Intent::Other
        || f.keys()
            .any(|k| k.starts_with("spell.") && k.ends_with(".modal"))
    {
        return None;
    }
    for k in ["spell.DealDamageEffect", "spell.child.DealDamageEffect"] {
        if f.contains_key(&format!("{k}.target")) {
            return Some(
                f.get(&format!("{k}.amount"))
                    .copied()
                    .unwrap_or(0.)
                    .clamp(0., 1000.) as i32,
            );
        }
    }
    None
}
pub fn allow(g: &GameState, p: PlayerId, act: &LegalAction) -> bool {
    let LegalAction::CastSpell { spell_id, .. } = act else {
        return true;
    };
    if g.is_face_down(*spell_id) {
        return true;
    }
    let Some(o) = g.object(*spell_id) else {
        return true;
    };
    match o.name.as_str() {
        "Settle the Wreckage" => {
            return g.turn.active_player != p
                && matches!(
                    g.turn.step,
                    Some(Step::DeclareAttackers | Step::DeclareBlockers)
                )
                && g.combat.as_ref().is_some_and(|c| !c.attackers.is_empty());
        }
        "Together as One" | "Jeskai Revelation" => return true,
        _ => {}
    }
    let f = cards::features(o);
    let creature_only = |k: &str| {
        f.contains_key(&format!("{k}.type.creature")) && !f.contains_key(&format!("{k}.any_target"))
    };
    if (amount(&f).is_some()
        && (creature_only("spell.DealDamageEffect")
            || creature_only("spell.child.DealDamageEffect")))
        || (f.contains_key("spell.DestroyNoRegenerationEffect.target")
            && creature_only("spell.DestroyNoRegenerationEffect"))
        || o.name == "Sleep of the Dead"
    {
        return g
            .battlefield
            .iter()
            .any(|&id| super::opponent_creature(g, p, id));
    }
    true
}
pub(super) fn priority(g: &GameState, p: PlayerId, t: Target, n: i32) -> Option<i64> {
    match t {
        Target::Player(q) if p != q => Some(if n > 0 && g.players[q.index()].life <= n {
            100000
        } else {
            20
        }),
        Target::Object(id) if !g.is_face_down(id) && g.battlefield.contains(&id) => {
            let o = g.object(id)?;
            if g.controller_of(o) == p {
                return None;
            }
            let power = i64::from(g.calculated_power(id).unwrap_or(0).clamp(0, 1000));
            let hp =
                i64::from(g.calculated_toughness(id).unwrap_or(0)) - i64::from(g.damage_on(id));
            let value =
                30 + 10 * power + i64::from(o.mana_cost.as_ref().map_or(0, |c| c.mana_value()));
            if n > 0 && (hp > i64::from(n) || mechanics::has(g, id, Key::Indestructible)) {
                Some(1)
            } else {
                Some(value)
            }
        }
        _ => None,
    }
}
pub fn choose(g: &GameState, c: &TargetsContext) -> Option<Vec<Target>> {
    if g.is_face_down(c.source)
        || c.requirements
            .iter()
            .any(|r| r.min_targets != 1 || r.max_targets != Some(1))
    {
        return None;
    }
    let source = g.object(c.source)?;
    if g.controller_of(source) != c.player || source.zone != ironsmith::Zone::Stack {
        return None;
    }
    let p = c.player;
    let valid = |ts: &[Target]| validate_flat_target_assignment(&c.requirements, ts);
    match c.requirements.as_slice() {
        [first, second]
            if matches!(
                source.name.as_str(),
                "Together as One" | "Jeskai Revelation"
            ) =>
        {
            let draw = source.name == "Together as One";
            let mut best = None;
            for &a in &first.legal_targets {
                let first_value = if draw {
                    if a != Target::Player(p) {
                        continue;
                    }
                    0
                } else if let Target::Object(id) = a
                    && g.stack
                        .iter()
                        .any(|s| s.object_id == id && s.controller != p)
                {
                    1000
                } else {
                    priority(g, p, a, 0).unwrap_or(-100)
                };
                for &b in &second.legal_targets {
                    if a == b || !valid(&[a, b]) {
                        continue;
                    }
                    let Some(damage) = priority(g, p, b, if draw { 0 } else { 4 }) else {
                        continue;
                    };
                    let score = first_value + damage;
                    if best.as_ref().is_none_or(|(s, _)| score > *s) {
                        best = Some((score, vec![a, b]));
                    }
                }
            }
            best.map(|v| v.1)
        }
        [req] => {
            let n = match source.name.as_str() {
                "Settle the Wreckage" | "Sleep of the Dead" => 0,
                _ => {
                    let f = cards::features(source);
                    if f.contains_key("spell.DestroyNoRegenerationEffect.target") {
                        0
                    } else {
                        amount(&f)?
                    }
                }
            };
            req.legal_targets
                .iter()
                .filter_map(|&t| {
                    let score = priority(g, p, t, n)?;
                    valid(&[t]).then_some((score, t))
                })
                .max_by_key(|v| v.0)
                .map(|v| vec![v.1])
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::finishers::tests::compile;
    use ironsmith::{Zone, decisions::context::TargetRequirementContext as Requirement};
    #[test]
    fn multi_effect_damage_targets_the_opponent_even_when_the_first_option_is_self() {
        let mut g = GameState::new(vec!["a".into(), "b".into()], 20);
        let [p, q] = [0, 1].map(PlayerId::from_index);
        for (name, text) in [
            (
                "Lightning Helix",
                "Mana cost: {R}{W}\nType: Instant\nLightning Helix deals 3 damage to any target and you gain 3 life.",
            ),
            (
                "Galvanic Blast",
                "Mana cost: {R}\nType: Instant\nGalvanic Blast deals 2 damage to any target.\nMetalcraft — Galvanic Blast deals 4 damage instead if you control three or more artifacts.",
            ),
            (
                "Rite of Consumption",
                "Mana cost: {1}{B}\nType: Sorcery\nAs an additional cost to cast this spell, sacrifice a creature.\nRite of Consumption deals damage equal to the sacrificed creature's power to target player or planeswalker. You gain life equal to the damage dealt this way.",
            ),
        ] {
            let source = g.create_object_from_definition(&compile(name, text), p, Zone::Stack);
            let req = Requirement::single("target", vec![Target::Player(p), Target::Player(q)]);
            let mut c = TargetsContext::new(p, source, "cast", vec![req]);
            assert_eq!(choose(&g, &c), Some(vec![Target::Player(q)]), "{name}");
            c.requirements[0].legal_targets.pop();
            assert!(choose(&g, &c).is_none());
        }
    }
    #[test]
    fn two_roles_distinguish_the_draw_or_bounce_from_damage() {
        let mut g = GameState::new(vec!["a".into(), "b".into()], 20);
        let [p, q] = [0, 1].map(PlayerId::from_index);
        let d = crate::curriculum::creature("Body", (4, 4)).build();
        let ally = Target::Object(g.create_object_from_definition(&d, p, Zone::Battlefield));
        let foe = Target::Object(g.create_object_from_definition(&d, q, Zone::Battlefield));
        for (name, first, want) in [
            (
                "Together as One",
                vec![Target::Player(q), Target::Player(p)],
                Target::Player(p),
            ),
            ("Jeskai Revelation", vec![ally, foe], foe),
        ] {
            let source = g.create_object_from_definition(
                &compile(name, "Mana cost: {R}\nType: Instant\nDraw a card."),
                p,
                Zone::Stack,
            );
            let c = TargetsContext::new(
                p,
                source,
                "cast",
                vec![
                    Requirement::single("first", first),
                    Requirement::single("damage", vec![Target::Player(p), Target::Player(q)]),
                ],
            );
            assert_eq!(choose(&g, &c), Some(vec![want, Target::Player(q)]));
        }
    }
    #[test]
    fn creature_damage_waits_for_an_opposing_creature() {
        let mut g = GameState::new(vec!["a".into(), "b".into()], 20);
        let [p, q] = [0, 1].map(PlayerId::from_index);
        let d = crate::curriculum::creature("Body", (2, 2)).build();
        g.create_object_from_definition(&d, p, Zone::Battlefield);
        let spell = compile(
            "Firebending Lesson",
            "Mana cost: {R}\nType: Instant — Lesson\nKicker {4}\nFirebending Lesson deals 2 damage to target creature. If this spell was kicked, it deals 5 damage to that creature instead.",
        );
        let spell_id = g.create_object_from_definition(&spell, p, Zone::Hand);
        let a = LegalAction::CastSpell {
            spell_id,
            from_zone: Zone::Hand,
            casting_method: ironsmith::CastingMethod::Normal,
        };
        assert!(!allow(&g, p, &a));
        g.create_object_from_definition(&d, q, Zone::Battlefield);
        assert!(allow(&g, p, &a));
    }
}
