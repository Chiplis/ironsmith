//! Compare casting now with leaving mana open. Training can intervene at
//! two consecutive eligible prompts. Live play only sees its own past choices.
use crate::{Agent, CardType, GameState, PlayerId, Seat, Zone, cards, policy::Dense};
use ironsmith::{
    ObjectId,
    decision::LegalAction,
    decisions::context::PriorityContext,
    game_state::{Phase, Step},
};
use serde_json::{Value, json};

pub const SCHEMA: &str = "ironsmith-defense-v1";
pub const N: usize = 64;
pub struct Head {
    net: Dense,
    margins: [f32; 3],
}
impl Head {
    pub fn parse(data: &Value) -> Result<Self, String> {
        let margins: [f32; 3] =
            serde_json::from_value(data["margins"].clone()).map_err(|e| e.to_string())?;
        if margins
            .iter()
            .any(|m| !m.is_finite() || !(0.0..=20.).contains(m))
        {
            return Err("invalid defense margins".into());
        }
        Ok(Self {
            net: Dense::parse(data, SCHEMA)?,
            margins,
        })
    }
}
#[derive(Clone, Default)]
pub struct State {
    ready: Vec<ObjectId>,
    hold: [Option<(u32, u8, i32)>; 2],
    previous: [Option<(u32, bool, usize)>; 2],
    pub probe: Option<(usize, u8)>,
    pub log: Vec<Value>,
    pub limit: Option<usize>,
    count: [usize; 2],
}
impl State {
    pub fn teacher(seat: usize, mask: u8) -> Box<Self> {
        Box::new(Self {
            probe: Some((seat, mask)),
            ..Self::default()
        })
    }
    pub fn clear(&mut self) {
        self.ready.clear()
    }
}
fn spell_id(action: &LegalAction) -> Option<ObjectId> {
    match *action {
        LegalAction::CastSpell {
            spell_id,
            from_zone: Zone::Hand,
            casting_method: ironsmith::CastingMethod::Normal,
        } => Some(spell_id),
        _ => None,
    }
}
fn active(m: Seat<'_>, s: &State, i: usize) -> bool {
    if let Some((p, _)) = s.probe {
        return i == p && s.log.len() < 2;
    }
    matches!(m,Seat::Network(m) if m.defense.is_some()) && s.limit.is_none_or(|n| s.count[i] < n)
}
// Called on the same filtered menu as the existing planner, so a rejected
// payment, an unavailable mode or an exhausted action cannot be reinstated.
pub fn prepare<'a>(
    s: &mut State,
    m: Seat<'_>,
    p: PlayerId,
    actions: impl Iterator<Item = &'a LegalAction>,
) {
    if active(m, s, p.index()) || s.hold[p.index()].is_some() {
        s.ready.extend(actions.filter_map(spell_id));
    }
}
fn answer(g: &GameState, p: PlayerId, id: ObjectId) -> Option<i32> {
    let o = g.object(id)?;
    if !o.card_types.contains(&CardType::Instant) {
        return None;
    }
    if let Some(n) = cards::direct_damage(o) {
        return (n < g.players[p.index() ^ 1].life).then_some(n);
    }
    let f = cards::features(o);
    if !f.contains_key("spell.DestroyEffect") && !f.contains_key("spell.ExileEffect") {
        return None;
    }
    if f.keys().any(|k| k.contains("ReturnToBattlefieldEffect")) {
        return None;
    }
    let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
        g,
        o.spell_effect.as_ref()?,
        p,
        Some(id),
        None,
    );
    let [r] = req.as_slice() else { return None };
    (r.min_targets==1&&r.max_targets==Some(1)&&r.legal_targets.iter().any(|t|matches!(t,ironsmith::game_state::Target::Object(x) if g.battlefield.contains(x)&& !g.is_face_down(*x)&&g.object(*x).is_some_and(|u|u.is_creature()&&g.controller_of(u)!=p)))).then_some(0)
}
fn flag(b: bool) -> f32 {
    u8::from(b) as f32
}
pub fn choose(
    a: &mut Agent<'_>,
    g: &GameState,
    c: &PriorityContext,
    base: &LegalAction,
) -> Option<LegalAction> {
    let s = a.defense.as_ref()?;
    let p = c.player;
    let i = p.index();
    let own = g.turn.active_player == p;
    if s.ready.is_empty()
        || !c.actions.contains(&LegalAction::PassPriority)
        || g.stack.last().is_some_and(|t| t.controller == p)
    {
        return None;
    }
    let turn = g.turn.turn_number;
    let window = match g.turn.step {
        Some(Step::DeclareAttackers | Step::DeclareBlockers) => 1,
        Some(Step::CombatDamage | Step::EndCombat | Step::End) => 2,
        _ if g.turn.phase == Phase::NextMain => 2,
        _ => 0,
    };
    let power = g
        .battlefield
        .iter()
        .copied()
        .filter(|&id| {
            !g.is_face_down(id)
                && g.object(id)
                    .is_some_and(|o| o.is_creature() && g.controller_of(o) != p)
        })
        .map(|id| g.calculated_power(id).unwrap_or(0).max(0))
        .sum::<i32>();
    // Passing one priority often repeats the same choice a step later.
    // Release the reservation on a new threat, combat window or turn.
    if let Some((t, until, before)) = s.hold[i] {
        if turn == t && window < until && power <= before && g.stack.is_empty() {
            if let Some(id) = spell_id(base)
                && s.ready.contains(&id)
                && (answer(g, p, id).is_some() || g.object(id).is_some_and(|o| o.is_creature()))
            {
                a.pending_instant[i] = None;
                return Some(LegalAction::PassPriority);
            }
            return None;
        }
        a.defense.as_mut()?.hold[i] = None;
    }
    let s = a.defense.as_ref()?;
    if !active(a.seats[i], s, i) {
        return None;
    }
    let pass = matches!(base, LegalAction::PassPriority);
    let id = if pass {
        // Only bring forward a previously deferred response on the opposing turn.
        if own {
            return None;
        }
        s.ready.iter().copied().find(|&id| {
            answer(g, p, id).is_some()
                && !crate::interaction::instant(
                    g,
                    &LegalAction::CastSpell {
                        spell_id: id,
                        from_zone: Zone::Hand,
                        casting_method: ironsmith::CastingMethod::Normal,
                    },
                )
        })?
    } else {
        let id = spell_id(base)?;
        if !s.ready.contains(&id) {
            return None;
        }
        id
    };
    let o = g.object(id)?;
    let immediate = answer(g, p, id);
    let kind = if immediate.is_some() {
        if pass { 1 } else { 0 }
    } else if own && o.is_creature() {
        2
    } else {
        return None;
    };
    let (response, dmg) = if let Some(n) = immediate {
        (id, n)
    } else {
        s.ready
            .iter()
            .find_map(|&v| answer(g, p, v).map(|n| (v, n)))?
    };
    let cost = |id| {
        g.object(id)
            .and_then(|v| v.mana_cost.as_ref())
            .map_or(0., |v| v.mana_value() as f32)
    };
    let available = crate::interaction::mana_up(g, i) as f32;
    if kind == 2 && available >= cost(id) + cost(response) {
        return None;
    }
    let mut incoming = 0;
    let mut largest = 0;
    let mut kill = 0;
    let mut attacks = 0;
    for &x in &g.battlefield {
        if g.is_face_down(x) {
            continue;
        }
        let Some(u) = g.object(x) else { continue };
        if g.controller_of(u) == p || !u.is_creature() {
            continue;
        }
        let pow = g.calculated_power(x).unwrap_or(0).max(0);
        let attacking = g
            .combat
            .as_ref()
            .is_some_and(|v| v.attackers.iter().any(|r| r.creature == x));
        if attacking {
            attacks += pow
        }
        if !g.is_tapped(x) || attacking {
            incoming += pow
        }
        largest = largest.max(pow);
        if dmg == 0 || g.calculated_toughness(x).unwrap_or(0) - g.damage_on(x) as i32 <= dmg {
            kill = kill.max(pow)
        }
    }
    if (largest == 0 && (pass || g.players[i ^ 1].hand.is_empty())) || (pass && kill == 0) {
        return None;
    }

    let prev = s.previous[i].filter(|(t, _, _)| turn.saturating_sub(*t) <= 2);
    let mut x = [0.; N];
    x[..18].copy_from_slice(&crate::horizon::state(g, p, kind)[..18]);
    x[18..34].copy_from_slice(&crate::unified::context(a, g, p));
    x[34..].copy_from_slice(&[
        cost(id),
        cost(response),
        dmg as f32,
        flag(dmg == 0),
        o.power().unwrap_or(0) as f32,
        o.toughness().unwrap_or(0) as f32,
        incoming as f32 / 3.,
        largest as f32,
        kill as f32,
        attacks as f32 / 3.,
        flag(incoming >= g.players[i].life),
        flag(attacks >= g.players[i].life),
        flag(g.turn.step == Some(Step::DeclareAttackers)),
        flag(g.turn.step == Some(Step::DeclareBlockers)),
        flag(g.turn.step == Some(Step::End)),
        flag(g.turn.phase == Phase::FirstMain),
        flag(g.turn.phase == Phase::NextMain),
        g.stack.len() as f32,
        flag(g.stack.last().is_some_and(|t| t.controller != p)),
        s.ready.len() as f32,
        available - cost(id),
        flag(prev.is_some()),
        flag(prev.is_some_and(|v| v.0 == turn)),
        flag(prev.is_some_and(|v| v.1)),
        flag(prev.is_some_and(|v| v.2 == 2)),
        flag(prev.is_some_and(|v| v.2 == 1)),
        flag(own && incoming >= g.players[i].life),
        flag(g.turn.phase == Phase::Beginning),
        flag(kill == largest),
        1.,
    ]);
    let x = x.map(|n| n.clamp(-8., 8.));
    let s = a.defense.as_mut()?;
    let change = if let Some((_, bits)) = s.probe {
        let flip = bits & (1 << s.log.len()) != 0;
        s.log
            .push(json!({"turn":turn,"x":x.as_slice(),"kind":kind,"flip":flip}));
        flip
    } else {
        let Seat::Network(m) = a.seats[i] else {
            return None;
        };
        let h = m.defense.as_ref()?;
        let flip = h.net.score(&x) > h.margins[kind];
        let key = if flip {
            ["def_wait", "def_respond", "def_reserve"][kind]
        } else {
            "def_keep"
        };
        *a.events[i].entry(key).or_default() += 1;
        if flip && prev.is_some() {
            *a.events[i].entry("def_follow").or_default() += 1;
        }
        flip
    };
    s.count[i] += 1;
    s.previous[i] = Some((turn, pass ^ change, kind));
    if !change {
        return None;
    }
    a.pending_instant[i] = None;
    if !pass {
        s.hold[i] = Some((turn, if own { 3 } else { window + 1 }, power));
    }
    if pass {
        c.actions.iter().find(|v| spell_id(v) == Some(id)).cloned()
    } else {
        Some(LegalAction::PassPriority)
    }
}
