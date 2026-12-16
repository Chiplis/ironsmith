//! Score competing uses of a finite hand across three turns. Only the
//! training runner can attach a probe. No simulation is run during inference.
use crate::{
    Agent, GameState, PlayerId, Seat, academy::payoff, cards, interaction::mana_up, policy::Dense,
};
use ironsmith::{
    CardType, Object, Zone,
    decision::LegalAction,
    decisions::context::TargetsContext,
    game_state::{Phase, Step, Target},
    targeting::validate_flat_target_assignment,
};
use ironsmith_core::StaticAbilityId as Key;
use serde_json::Value;
pub const N: usize = 32;
pub const SCHEMA: &str = "ironsmith-horizon-v1";
pub type Row = [f32; N];
pub struct Head {
    rank: [Dense; 3],
    protect: bool,
    margin: [f32; 3],
}
impl Head {
    pub fn parse(v: &Value) -> Result<Self, String> {
        let margin: [f32; 3] =
            serde_json::from_value(v["margins"].clone()).map_err(|e| e.to_string())?;
        if !margin
            .iter()
            .all(|x| x.is_finite() && (0.0..=10.).contains(x))
        {
            return Err("invalid horizon margins".into());
        }
        let protect = match v.get("protect") {
            None => false,
            Some(x) if x == "race-v1" => true,
            _ => return Err("unknown horizon protection".into()),
        };
        Ok(Self {
            protect,
            rank: [
                Dense::parse(&v["resource"], SCHEMA)?,
                Dense::parse(&v["defense"], SCHEMA)?,
                Dense::parse(&v["target"], SCHEMA)?,
            ],
            margin,
        })
    }
}
#[derive(Clone)]
pub struct Probe {
    pub seat: usize,
    pub kind: usize,
    pub force: Option<usize>,
    pub first: Option<(Vec<Row>, usize)>,
}
fn active(a: &Agent<'_>, p: PlayerId, kind: usize) -> bool {
    crate::unified::active(a, p, kind)
        || matches!(a.seats[p.index()],Seat::Network(m) if m.horizon.is_some())
        || a.horizon
            .as_ref()
            .is_some_and(|t| t.seat == p.index() && t.kind == kind && t.first.is_none())
}
fn pick(
    a: &mut Agent<'_>,
    g: &GameState,
    p: PlayerId,
    kind: usize,
    rows: Vec<Row>,
    base: usize,
) -> usize {
    if crate::unified::active(a, p, kind) {
        return crate::unified::select(a, g, p, kind, rows, base);
    }
    let mut result = base;
    if let Seat::Network(m) = a.seats[p.index()]
        && let Some(head) = &m.horizon
    {
        let mut best = head.rank[kind].score(&rows[base]) + head.margin[kind];
        for (i, r) in rows.iter().enumerate() {
            let z = head.rank[kind].score(r);
            if z > best {
                best = z;
                result = i;
            }
        }
        let key = if result == base {
            "horizon_keep"
        } else {
            ["horizon_resource", "horizon_defense", "horizon_target"][kind]
        };
        *a.events[p.index()].entry(key).or_default() += 1;
    }
    if let Some(t) = a.horizon.as_mut()
        && t.seat == p.index()
        && t.kind == kind
        && t.first.is_none()
    {
        result = t.force.unwrap_or(result);
        t.first = Some((rows, result));
    }
    result
}
fn flag(b: bool) -> f32 {
    u8::from(b) as f32
}
fn cost(o: &Object) -> usize {
    o.mana_cost.as_ref().map_or(0, |c| c.mana_value() as usize)
}
pub(crate) fn state(g: &GameState, p: PlayerId, kind: usize) -> Row {
    let mut x = [0.; N];
    x[kind] = 1.;
    let me = p.index();
    let q = me ^ 1;
    x[3] = g.players[me].life.clamp(0, 20) as f32 / 5.;
    x[4] = g.players[q].life.clamp(0, 20) as f32 / 5.;
    x[5] = mana_up(g, me).min(8) as f32;
    x[6] = mana_up(g, q).min(8) as f32;
    x[7] = g.players[me].hand.len().min(8) as f32;
    x[8] = g.players[q].hand.len().min(8) as f32;
    for &id in &g.battlefield {
        if g.is_face_down(id) {
            continue;
        }
        let Some(o) = g.object(id) else { continue };
        let i = if g.controller_of(o) == p { 9 } else { 12 };
        if o.is_creature() {
            x[i] += 1.;
            x[i + 1] += g.calculated_power(id).unwrap_or(0).clamp(0, 10) as f32 / 3.;
        }
        if payoff(o) {
            x[i + 2] += 1.;
        }
    }
    x[15] = flag(matches!(
        g.turn.step,
        Some(Step::BeginCombat | Step::DeclareAttackers | Step::DeclareBlockers)
    ));
    x[16] = flag(!g.stack.is_empty());
    x[17] = flag(g.turn.active_player == p);
    x
}
// Near lethal, the one-turn specialist has better supervision. Estimate
// reach optimistically, ignoring blockers and color constraints. Never use
// the opponent's cards in hand for either side of the estimate.
fn protect(a: &Agent<'_>, g: &GameState, p: PlayerId) -> bool {
    if !matches!(a.seats[p.index()],Seat::Network(m) if m.horizon.as_ref().is_some_and(|h|h.protect))
    {
        return false;
    }
    within_reach(g, p)
}
fn within_reach(g: &GameState, p: PlayerId) -> bool {
    let mut power = 0i64;
    let mut payoffs = 0i64;
    let mut casts = 0i64;
    for &id in &g.battlefield {
        if !g.is_face_down(id)
            && let Some(o) = g.object(id)
            && g.controller_of(o) == p
            && o.is_creature()
        {
            let hits = 1 + i64::from(o.has_static_ability_id(Key::DoubleStrike));
            power += hits * i64::from(g.calculated_power(id).unwrap_or(0).max(0));
            payoffs += hits * i64::from(payoff(o));
        }
    }
    for &id in &g.players[p.index()].hand {
        if let Some(o) = g.object(id) {
            if o.is_creature() && o.has_static_ability_id(Key::Haste) {
                power += i64::from(o.power().unwrap_or(0).max(0));
                payoffs += i64::from(payoff(o));
            } else if !o.is_land() && !o.is_creature() {
                casts += 1;
                power += i64::from(cards::direct_damage(o).unwrap_or(0));
            }
        }
    }
    let life = i64::from(g.players[p.index() ^ 1].life);
    life <= power + payoffs * casts
}
// One row per legal action. The first head considers the mana left for
// another threat or interaction. Defense can spend now or wait for a target.
pub fn choose(
    a: &mut Agent<'_>,
    g: &GameState,
    p: PlayerId,
    actions: &[&LegalAction],
    base: usize,
) -> Option<usize> {
    let kind = usize::from(p != g.turn.active_player);
    if !active(a, p, kind) {
        return None;
    }
    if actions.len() < 2 || actions.len() > 8 || !g.stack.is_empty() {
        return None;
    }
    let mut options = vec![];
    let mut complex = false;
    let mut engine = false;
    for act in actions {
        match act {
            LegalAction::PassPriority => options.push(None),
            LegalAction::CastSpell {
                spell_id,
                from_zone: Zone::Hand,
                casting_method: ironsmith::CastingMethod::Normal,
            } if g.players[p.index()].hand.contains(spell_id) => {
                let o = g.object(*spell_id)?;
                let damage = cards::direct_damage(o).unwrap_or(0);
                if damage > 0 && damage >= g.players[p.index() ^ 1].life {
                    return Some(base);
                }
                let f = cards::features(o);
                let draw = f.contains_key("spell.DrawCardsEffect.amount");
                // The simulated menu doesn't represent modal, utility or token engines.
                // Keep the general planner in charge when these compete with a threat.
                if !o.is_creature() && damage == 0 && !draw {
                    complex = true;
                    engine |= !o.abilities.is_empty() || o.spell_effect.is_some();
                }
                options.push(Some((o, damage, draw)));
            }
            _ => return None,
        }
    }
    if !engine && protect(a, g, p) {
        return None;
    }
    if complex {
        return Some(base);
    }
    if kind == 0 && g.turn.phase != Phase::FirstMain {
        return None;
    }
    let x = state(g, p, kind);
    let unified = crate::unified::active(a, p, kind);
    if !unified && kind == 0 && x[11] == 0. && !options.iter().flatten().any(|(o, _, _)| payoff(o))
    {
        return None;
    }
    if kind == 1 && ((!unified && x[14] == 0.) || !options.iter().flatten().any(|(_, d, _)| *d > 0))
    {
        return None;
    }
    let rows = options
        .iter()
        .enumerate()
        .map(|(i, opt)| {
            let mut r = x;
            if let Some((o, d, draw)) = opt {
                r[19] = cost(o).min(8) as f32;
                r[20] = flag(o.is_creature());
                r[21] = flag(payoff(o));
                r[22] = flag(o.has_static_ability_id(Key::Haste));
                r[23] = flag(o.card_types.contains(&CardType::Instant));
                r[24] = *d as f32;
                r[25] = flag(*draw);
                r[26] = o.power().unwrap_or(0) as f32;
                r[27] = o.toughness().unwrap_or(0) as f32;
                r[28] = (r[5] - r[19]).max(0.);
                for (j, alt) in options.iter().enumerate() {
                    if i != j
                        && let Some((c, n, _)) = alt
                        && cost(c) as f32 <= r[28]
                    {
                        r[29] += flag(payoff(c));
                        r[30] += flag(*n > 0);
                        r[31] += flag(!c.is_creature());
                    }
                }
            } else {
                r[18] = 1.;
            }
            r
        })
        .collect();
    Some(pick(a, g, p, kind, rows, base))
}
pub fn target(a: &mut Agent<'_>, g: &GameState, c: &TargetsContext, ts: &mut [Target]) {
    let p = c.player;
    if !active(a, p, 2) || g.is_face_down(c.source) || protect(a, g, p) {
        return;
    }
    let ([req], [old]) = (c.requirements.as_slice(), ts) else {
        return;
    };
    if req.min_targets != 1 || req.max_targets != Some(1) {
        return;
    }
    let Some(o) = g.object(c.source) else { return };
    if g.controller_of(o) != p || o.zone != Zone::Stack {
        return;
    }
    let Some(d) = cards::direct_damage(o) else {
        return;
    };
    if d >= g.players[p.index() ^ 1].life
        && req
            .legal_targets
            .contains(&Target::Player(g.players[p.index() ^ 1].id))
    {
        return;
    }
    let x = state(g, p, 2);
    if !crate::unified::active(a, p, 2) && x[14] == 0. {
        return;
    }
    let mut choices = vec![];
    let mut rows = vec![];
    for &t in &req.legal_targets {
        if !validate_flat_target_assignment(&c.requirements, &[t]) {
            continue;
        }
        let mut r = x;
        r[24] = d as f32;
        match t {
            Target::Player(q) if q != p => r[18] = 1.,
            Target::Object(id) if g.battlefield.contains(&id) && !g.is_face_down(id) => {
                let Some(unit) = g.object(id) else { continue };
                let hp = g.calculated_toughness(id).unwrap_or(0) - g.damage_on(id) as i32;
                if !unit.is_creature()
                    || g.controller_of(unit) == p
                    || hp > d
                    || unit.has_static_ability_id(Key::Indestructible)
                {
                    continue;
                }
                r[19] = cost(unit) as f32;
                r[20] = 1.;
                r[21] = flag(payoff(unit));
                r[22] = flag(g.is_tapped(id));
                r[23] = flag(
                    g.combat
                        .as_ref()
                        .is_some_and(|c| c.attackers.iter().any(|u| u.creature == id)),
                );
                r[26] = g.calculated_power(id).unwrap_or(0) as f32;
                r[27] = hp as f32;
            }
            _ => continue,
        }
        rows.push(r);
        choices.push(t)
    }
    if (2..=8).contains(&rows.len())
        && let Some(base) = choices.iter().position(|v| v == old)
    {
        *old = choices[pick(a, g, p, 2, rows, base)];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Agent, CardDefinitionBuilder, CardId, ChooseSpec, Effect, curriculum};
    use ironsmith::decisions::context::TargetRequirementContext as Requirement;

    #[test]
    fn observations_ignore_opposing_identity_and_library_order() {
        let [p, q] = [0, 1].map(PlayerId::from_index);
        let scenario = |swap: bool| {
            let mut g = GameState::new(vec!["a".into(), "b".into()], 20);
            let x = curriculum::creature("Known", (1, 2)).prowess().build();
            let y = curriculum::creature("Other", (9, 9)).build();
            g.create_object_from_definition(&x, q, Zone::Battlefield);
            g.create_object_from_definition(if swap { &x } else { &y }, q, Zone::Hand);
            for c in if swap { [&x, &y] } else { [&y, &x] } {
                g.create_object_from_definition(c, q, Zone::Library);
            }
            state(&g, p, 2)
        };
        assert_eq!(scenario(false), scenario(true));
        assert_eq!(scenario(true)[14], 1.);
    }
    #[test]
    fn defense_probe_excises_friends_and_indestructible_and_protects_lethal() {
        let [p, q] = [0, 1].map(PlayerId::from_index);
        let mut g = GameState::new(vec!["a".into(), "b".into()], 20);
        let source = g.create_object_from_definition(
            &CardDefinitionBuilder::new(CardId::new(), "Bolt")
                .card_types(vec![CardType::Instant])
                .with_spell_effect(vec![Effect::deal_damage(3, ChooseSpec::AnyTarget)])
                .build(),
            p,
            Zone::Stack,
        );
        let make = |name| curriculum::creature(name, (2, 2)).prowess();
        let foe = g.create_object_from_definition(&make("Enemy").build(), q, Zone::Battlefield);
        let friend = g.create_object_from_definition(&make("Friend").build(), p, Zone::Battlefield);
        let tough = g.create_object_from_definition(
            &make("Tough").indestructible().build(),
            q,
            Zone::Battlefield,
        );
        let c = TargetsContext::new(
            p,
            source,
            "damage",
            vec![Requirement::single(
                "target",
                vec![
                    Target::Player(q),
                    Target::Object(friend),
                    Target::Object(tough),
                    Target::Object(foe),
                ],
            )],
        );
        let mut a = Agent::new([Seat::Teacher; 2], 1, false);
        a.horizon = Some(Box::new(Probe {
            seat: 0,
            kind: 2,
            force: Some(1),
            first: None,
        }));
        let mut ts = [Target::Player(q)];
        g.players[1].life = 3;
        target(&mut a, &g, &c, &mut ts);
        assert_eq!(ts, [Target::Player(q)]);
        assert!(a.horizon.as_ref().unwrap().first.is_none());
        g.players[1].life = 4;
        target(&mut a, &g, &c, &mut ts);
        assert_eq!(ts, [Target::Object(foe)]);
        assert_eq!(a.horizon.unwrap().first.unwrap().0.len(), 2);
    }
    #[test]
    fn protection_counts_haste_burn_and_cast_triggers() {
        let p = PlayerId::from_index(0);
        let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
        let haste = curriculum::creature("Runner", (1, 2))
            .haste()
            .prowess()
            .build();
        let bolt = CardDefinitionBuilder::new(CardId::new(), "Spark")
            .card_types(vec![CardType::Instant])
            .with_spell_effect(vec![Effect::deal_damage(3, ChooseSpec::AnyTarget)])
            .build();
        g.create_object_from_definition(&haste, p, Zone::Hand);
        g.create_object_from_definition(&bolt, p, Zone::Hand);
        g.players[1].life = 5;
        assert!(within_reach(&g, p));
        g.players[1].life = 6;
        assert!(!within_reach(&g, p));
    }
    #[test]
    fn rejects_unchecked_head_or_invalid_margin() {
        for margins in [
            serde_json::json!([-1, 1, 1]),
            serde_json::json!([1, 1]),
            serde_json::json!([1, 1, 1]),
        ] {
            assert!(Head::parse(&serde_json::json!({"margins":margins})).is_err());
        }
    }
}
