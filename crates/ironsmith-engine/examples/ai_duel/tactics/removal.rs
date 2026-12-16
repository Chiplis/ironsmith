//! Screen hostile effects against the engine's actual target requirements.
//! A creature on the other side need not be a legal target for this spell.
use super::*;
use ironsmith::{ObjectId, Zone, decisions::context::SelectOptionsContext};

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Plan {
    Off,
    Hostile,
    Roles,
}

pub fn roles(a: &Agent<'_>, p: PlayerId) -> bool {
    matches!(a.seats[p.index()],Seat::Network(m) if m.removal==Plan::Roles)
}

pub fn enabled(a: &Agent<'_>, p: PlayerId) -> bool {
    matches!(a.seats[p.index()],Seat::Network(m) if m.removal!=Plan::Off)
}

// Restrict previews to spells with fixed hostile roles. In particular, keep
// blink, friendly land destruction, sacrifice outlets and combo bounce intact.
fn modes(name: &str) -> Option<usize> {
    match name {
        "Abrade" | "Suplex" => Some(2),
        "Snuff Out"
        | "Cast Down"
        | "Cut Down"
        | "Go for the Throat"
        | "Doom Blade"
        | "Fatal Push"
        | "Dismember"
        | "Tragic Slip"
        | "Infernal Grasp"
        | "Terminate"
        | "Swords to Plowshares"
        | "Path to Exile"
        | "Inevitable Defeat"
        | "Abrupt Decay"
        | "Assassin's Trophy"
        | "Skred"
        | "Firebending Lesson"
        | "Deem Inferior"
        | "Sleep of the Dead"
        | "Disfigure"
        | "Shoot the Sheriff"
        | "Destroy Evil"
        | "Get Lost"
        | "Unholy Heat"
        | "Galvanic Discharge"
        | "Deadly Rollick"
        | "Combustion Technique"
        | "Lightning Axe" => Some(1),
        _ => None,
    }
}

fn value(g: &GameState, p: PlayerId, t: Target, damage: Option<i32>) -> Option<i64> {
    let Target::Object(id) = t else { return None };
    if !g.battlefield.contains(&id) || g.is_face_down(id) {
        return None;
    }
    let o = g.object(id)?;
    if g.controller_of(o) == p {
        return None;
    }
    let power = g.calculated_power(id).unwrap_or(0).clamp(0, 1000);
    let hp = i64::from(g.calculated_toughness(id).unwrap_or(0)) - i64::from(g.damage_on(id));
    if damage.is_some_and(|d| hp > i64::from(d) || mechanics::has(g, id, Key::Indestructible)) {
        return Some(0);
    }
    Some(
        5 + 10 * i64::from(power)
            + 4 * i64::from(o.mana_cost.as_ref().map_or(0, |c| c.mana_value())),
    )
}

// None is an unsupported preview. Some(-1) means no opposing target.
fn preview(g: &GameState, p: PlayerId, id: ObjectId, mode: Option<usize>) -> Option<i64> {
    let o = g.object(id)?;
    let targets = if let Some(i) = mode {
        // Abrade and Suplex have the same two targets. Query each mode
        // separately even if the other mode has no targets at all.
        use ironsmith::{ChooseSpec, ObjectFilter};
        let spec = match i {
            0 => ChooseSpec::target_creature(),
            1 => ChooseSpec::target(ChooseSpec::Object(ObjectFilter::artifact())),
            _ => return None,
        };
        ironsmith::targeting::compute_legal_targets(g, &spec, p, Some(id))
    } else {
        let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
            g,
            o.spell_effect.as_ref()?,
            p,
            Some(id),
            None,
        );
        let [r] = reqs.as_slice() else { return None };
        if r.min_targets != 1
            || r.max_targets != Some(1)
            || r.chooser.is_some()
            || r.aggregate_constraint.is_some()
            || !r.legal_target_sets.is_empty()
        {
            return None;
        }
        r.legal_targets.clone()
    };
    let mut best = -1;
    for t in targets {
        let Target::Object(x) = t else { return None };
        if !g.battlefield.contains(&x) || g.is_face_down(x) {
            return None;
        }
        if let Some(score) = value(g, p, t, (mode == Some(0)).then_some(3)) {
            best = best.max(score)
        }
    }
    Some(best)
}

pub fn avoid(g: &GameState, p: PlayerId, action: &LegalAction) -> bool {
    let LegalAction::CastSpell { spell_id: id, .. } = *action else {
        return false;
    };
    if g.is_face_down(id) {
        return false;
    }
    let Some(o) = g.object(id) else { return false };
    match modes(&o.name) {
        Some(1) => preview(g, p, id, None) == Some(-1),
        Some(2) => (0..2).all(|i| preview(g, p, id, Some(i)) == Some(-1)),
        _ => false,
    }
}

pub fn mode(g: &GameState, c: &SelectOptionsContext) -> Option<usize> {
    let id = c.source?;
    if g.is_face_down(id)
        || c.min != 1
        || c.max != 1
        || !c.description.starts_with("Choose mode for ")
    {
        return None;
    }
    let o = g.object(id)?;
    if modes(&o.name) != Some(2) || g.controller_of(o) != c.player || o.zone != Zone::Stack {
        return None;
    }
    c.options
        .iter()
        .filter(|v| v.index < 2 && v.legal && v.max_count != Some(0))
        .filter_map(|v| Some((preview(g, c.player, id, Some(v.index))?, v.index)))
        .filter(|(s, _)| *s > 0)
        .max()
        .map(|(_, i)| i)
}

pub fn target(g: &GameState, c: &TargetsContext) -> Option<Target> {
    if g.is_face_down(c.source) {
        return None;
    }
    let o = g.object(c.source)?;
    let [r] = c.requirements.as_slice() else {
        return None;
    };
    if r.min_targets != 1 || r.max_targets != Some(1) || g.controller_of(o) != c.player {
        return None;
    }
    let player = matches!(
        o.name.as_str(),
        "Bojuka Bog"
            | "Rite of Consumption"
            | "Tormod's Crypt"
            | "Duress"
            | "Thoughtseize"
            | "Inquisition of Kozilek"
    );
    if !player && (o.zone != Zone::Stack || modes(&o.name).is_none()) {
        return None;
    }
    r.legal_targets
        .iter()
        .copied()
        .filter(|&t| validate_flat_target_assignment(&c.requirements, &[t]))
        .filter_map(|t| {
            if player {
                return matches!(t,Target::Player(q) if q!=c.player).then_some((1, t));
            }
            Some((value(g, c.player, t, None)?, t))
        })
        .max_by_key(|v| v.0)
        .map(|v| v.1)
}

// Only infer roles for a single, unambiguous effect. Leave modes, divided
// damage and sources with competing target roles to the previous policy.
fn trigger_damage(f: &Features) -> Option<i32> {
    if f.keys().any(|k| {
        k.ends_with(".modal")
            || k.ends_with(".divided")
            || k.ends_with(".target")
                && !matches!(
                    k.as_str(),
                    "triggered.choice.target"
                        | "triggered.MayEffect.target"
                        | "triggered.DealDamageEffect.target"
                        | "triggered.child.DealDamageEffect.target"
                )
    }) {
        return None;
    }
    for key in [
        "triggered.DealDamageEffect",
        "triggered.child.DealDamageEffect",
    ] {
        if f.get(&format!("{key}.target")) == Some(&1.)
            && f.contains_key(&format!("{key}.any_target"))
        {
            let n = *f.get(&format!("{key}.amount"))?;
            return (1.0..=100.0).contains(&n).then_some(n as i32);
        }
    }
    None
}

pub fn role_target(g: &GameState, c: &TargetsContext) -> Option<(Target, &'static str)> {
    let [r] = c.requirements.as_slice() else {
        return None;
    };
    if g.is_face_down(c.source) || r.min_targets != 1 || r.max_targets != Some(1) {
        return None;
    }
    let o = g.object(c.source)?;
    let p = c.player;
    if g.controller_of(o) != p {
        return None;
    }
    let legal =
        |t| r.legal_targets.contains(&t) && validate_flat_target_assignment(&c.requirements, &[t]);
    match o.zone {
        Zone::Battlefield => {
            let damage = trigger_damage(&cards::features(o))?;
            r.legal_targets
                .iter()
                .copied()
                .filter(|&t| legal(t))
                .filter_map(|t| Some((super::damage::priority(g, p, t, damage)?, t)))
                .max_by_key(|v| v.0)
                .map(|(_, t)| (t, "trigger_damage"))
        }
        Zone::Stack => {
            let f = cards::features(o);
            // A target-only instruction binds a player to a subsequent draw.
            // An additional effect such as discard would alter that incentive.
            if !f.contains_key("spell.TargetOnlyEffect.player.any")
                || !f.contains_key("spell.DrawCardsEffect.player.context")
                || f.keys().any(|k| {
                    k.starts_with("effect.")
                        && !matches!(
                            k.as_str(),
                            "effect.DrawCardsEffect" | "effect.TargetOnlyEffect"
                        )
                })
            {
                return None;
            }
            let n = *f.get("spell.DrawCardsEffect.amount")? as usize;
            if n == 0 || g.players.len() != 2 {
                return None;
            }
            let q = g.players[p.index() ^ 1].id;
            // Library size is public. No card identity or order is consulted.
            let target = if g.players[q.index()].library.len() < n
                || g.players[p.index()].library.len() < n
            {
                q
            } else {
                p
            };
            let t = Target::Player(target);
            legal(t).then_some((t, "direct_draw"))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::finishers::tests::compile;
    use ironsmith::decisions::context::{
        SelectableOption, TargetRequirementContext as Requirement,
    };

    fn cast(spell_id: ObjectId) -> LegalAction {
        LegalAction::CastSpell {
            spell_id,
            from_zone: Zone::Hand,
            casting_method: ironsmith::CastingMethod::Normal,
        }
    }
    #[test]
    fn ignores_unusable_enemy_creatures() {
        let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
        let [p, q] = [0, 1].map(PlayerId::from_index);
        let spell = compile(
            "Cut Down",
            "Mana cost: {B}\nType: Instant\nDestroy target creature with total power and toughness 5 or less.",
        );
        let a = cast(g.create_object_from_definition(&spell, p, Zone::Hand));
        let small = crate::curriculum::creature("Bird", (1, 1)).build();
        let large = crate::curriculum::creature("Bear", (4, 4)).build();
        g.create_object_from_definition(&small, p, Zone::Battlefield);
        g.create_object_from_definition(&large, q, Zone::Battlefield);
        assert!(avoid(&g, p, &a));
        g.create_object_from_definition(&small, q, Zone::Battlefield);
        assert!(!avoid(&g, p, &a));
    }

    #[test]
    fn select_artifact_mode_with_only_a_friendly_creature() {
        let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
        let [p, q] = [0, 1].map(PlayerId::from_index);
        let spell = compile(
            "Abrade",
            "Mana cost: {1}{R}\nType: Instant\nChoose one —\n• Abrade deals 3 damage to target creature.\n• Destroy target artifact.",
        );
        let small = crate::curriculum::creature("Bird", (1, 1)).build();
        g.create_object_from_definition(&small, p, Zone::Battlefield);
        let a = cast(g.create_object_from_definition(&spell, p, Zone::Hand));
        assert!(avoid(&g, p, &a));
        let rock = compile("Rock", "Mana cost: {2}\nType: Artifact\n{T}: Add {C}.");
        g.create_object_from_definition(&rock, q, Zone::Battlefield);
        assert!(!avoid(&g, p, &a));
        let id = g.create_object_from_definition(&spell, p, Zone::Stack);
        let mut ctx = SelectOptionsContext::new(
            p,
            Some(id),
            "Choose mode for Abrade",
            vec![
                SelectableOption::new(0, "damage"),
                SelectableOption::new(1, "destroy"),
            ],
            1,
            1,
        );
        assert_eq!(mode(&g, &ctx), Some(1));
        ctx.options[1].legal = false;
        assert_eq!(mode(&g, &ctx), None);
    }
    #[test]
    fn bog_targets_only_an_offered_opponent() {
        let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
        let [p, q] = [0, 1].map(PlayerId::from_index);
        let land = compile(
            "Bojuka Bog",
            "Type: Land\nThis land enters tapped.\nWhen this land enters, exile target player's graveyard.\n{T}: Add {B}.",
        );
        let source = g.create_object_from_definition(&land, p, Zone::Battlefield);
        let mut c = TargetsContext::new(
            p,
            source,
            "trigger",
            vec![Requirement::single(
                "player",
                vec![Target::Player(p), Target::Player(q)],
            )],
        );
        assert_eq!(target(&g, &c), Some(Target::Player(q)));
        c.requirements[0].legal_targets.pop();
        assert_eq!(target(&g, &c), None);
    }
    #[test]
    fn mandatory_damage_kills_a_threat_before_hitting_the_opposing_player() {
        let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
        let [p, q] = [0, 1].map(PlayerId::from_index);
        let d = compile(
            "Orcish Bowmasters",
            "Mana cost: {1}{B}\nType: Creature — Orc Archer\nPower/Toughness: 1/1\nFlash\nWhen this creature enters and whenever an opponent draws a card except the first one they draw in each of their draw steps, this creature deals 1 damage to any target. Then amass Orcs 1.",
        );
        let source = g.create_object_from_definition(&d, p, Zone::Battlefield);
        let bird = g.create_object_from_definition(
            &crate::curriculum::creature("Bird", (3, 1)).build(),
            q,
            Zone::Battlefield,
        );
        let mut c = TargetsContext::new(
            p,
            source,
            "trigger",
            vec![Requirement::single(
                "target",
                vec![
                    Target::Player(p),
                    Target::Object(source),
                    Target::Player(q),
                    Target::Object(bird),
                ],
            )],
        );
        assert_eq!(role_target(&g, &c).unwrap().0, Target::Object(bird));
        g.players[1].life = 1;
        assert_eq!(role_target(&g, &c).unwrap().0, Target::Player(q));
        c.requirements[0].legal_targets.truncate(2);
        assert!(role_target(&g, &c).is_none());
    }
    #[test]
    fn choose_draw_recipient_using_only_public_library_sizes() {
        let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
        let [p, q] = [0, 1].map(PlayerId::from_index);
        let d = compile(
            "Ancestral Recall",
            "Mana cost: {U}\nType: Instant\nTarget player draws three cards.",
        );
        let source = g.create_object_from_definition(&d, p, Zone::Stack);
        let c = TargetsContext::new(
            p,
            source,
            "cast",
            vec![Requirement::single(
                "player",
                vec![Target::Player(q), Target::Player(p)],
            )],
        );
        for _ in 0..3 {
            g.create_object_from_definition(&d, p, Zone::Library);
        }
        assert_eq!(role_target(&g, &c).unwrap().0, Target::Player(q));
        for _ in 0..3 {
            g.create_object_from_definition(&d, q, Zone::Library);
        }
        assert_eq!(role_target(&g, &c).unwrap().0, Target::Player(p));
    }
}
