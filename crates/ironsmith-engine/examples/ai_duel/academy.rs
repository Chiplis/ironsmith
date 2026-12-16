//! Optional cast-order specialist. Only scores the existing filtered menu.
//! The native counterfactual teacher attaches a trace. Live games never do.
use crate::{Agent, GameState, PlayerId, Seat, cards, interaction::mana_up, policy::Dense};
use ironsmith::{
    AbilityKind, CardType, Object, ObjectFilter, PlayerFilter, Zone,
    decision::LegalAction,
    game_state::{Phase, Step},
    triggers::SpellCastTrigger,
};
use ironsmith_core::StaticAbilityId as Key;
use serde_json::Value;

pub const SCHEMA: &str = "ironsmith-cast-order-v1";
pub const N: usize = 32;
pub type Row = [f32; N];
pub struct Head {
    stage: u64,
    net: Dense,
    margin: f32,
    pub human: Option<crate::opening::HumanHead>,
}
impl Head {
    pub fn parse(v: &Value) -> Result<Self, String> {
        let stage = v["stage"]
            .as_u64()
            .filter(|i| (116..=120).contains(i))
            .ok_or("unknown academy stage")?;
        let margin = v["margin"]
            .as_f64()
            .filter(|x| (0.0..=10.0).contains(x))
            .ok_or("invalid academy margin")? as f32;
        let human = v
            .get("human")
            .map(crate::opening::HumanHead::parse)
            .transpose()?;
        if human.is_some() != (stage == 120) {
            return Err("v120 requires human first-seven head".into());
        }
        Ok(Self {
            stage,
            net: Dense::parse(v, SCHEMA)?,
            margin,
            human,
        })
    }
}
#[derive(Clone, Default)]
pub struct Trace {
    pub teach: bool,
    pub prefix: Vec<usize>,
    pub path: Vec<(Vec<Row>, usize)>,
}

// Describe event and payoff separately. A second-spell trigger is live only
// on the relevant ordinal. Never inspect face-down objects or hidden zones.
#[derive(Default, Clone, Copy)]
struct Source {
    prowess: i32,
    noncreature: i32,
    spells: i32,
    second: i32,
}
impl Source {
    fn read(o: &Object) -> Self {
        let mut s = Self::default();
        for a in o.abilities.iter() {
            let AbilityKind::Triggered(t) = &a.kind else {
                continue;
            };
            let Some(c) = t.trigger.downcast_ref::<SpellCastTrigger>() else {
                continue;
            };
            if c.caster != PlayerFilter::You
                || c.from_not_hand
                || c.same_name_card_in_zone.is_some()
                || c.mana_source_filter.is_some()
            {
                continue;
            }
            if t.effects.keyword.as_deref() == Some("prowess") {
                s.prowess += 1;
            } else if c.exact_spells_this_turn == Some(2) && c.filter.is_none() {
                s.second += 1;
            } else if c.exact_spells_this_turn.is_none() && c.min_spells_this_turn.is_none() {
                if c.filter.as_ref() == Some(&ObjectFilter::noncreature_spell()) {
                    s.noncreature += 1;
                }
                if c.filter.as_ref() == Some(&ObjectFilter::instant_or_sorcery()) {
                    s.spells += 1;
                }
            }
        }
        s
    }
    fn count(self) -> i32 {
        self.prowess + self.noncreature + self.spells + self.second
    }
    fn fires(self, o: &Object, n: usize) -> i32 {
        i32::from(!o.is_creature()) * (self.prowess + self.noncreature)
            + i32::from(spell(o)) * self.spells
            + i32::from(n == 1) * self.second
    }
}
pub fn payoff(o: &Object) -> bool {
    Source::read(o).count() > 0
}
fn spell(o: &Object) -> bool {
    o.card_types
        .iter()
        .any(|t| matches!(t, CardType::Instant | CardType::Sorcery))
}
fn cost(o: &Object) -> usize {
    o.mana_cost.as_ref().map_or(0, |m| m.mana_value() as usize)
}
fn flag(v: bool) -> f32 {
    u8::from(v) as f32
}

fn menu(g: &GameState, p: PlayerId, actions: &[&LegalAction], stage: u64) -> Option<Vec<Row>> {
    let combat = g.turn.step == Some(Step::DeclareBlockers);
    if g.turn.active_player != p
        || !g.stack.is_empty()
        || !(g.turn.phase == Phase::FirstMain || combat)
        || actions.len() < 2
        || actions.len() > 12
    {
        return None;
    }
    let mut opts = vec![];
    for a in actions {
        match a {
            LegalAction::PassPriority => opts.push(None),
            LegalAction::CastSpell {
                spell_id,
                from_zone: Zone::Hand,
                casting_method: ironsmith::CastingMethod::Normal,
            } if g.players[p.index()].hand.contains(spell_id) => {
                let o = g.object(*spell_id)?;
                opts.push(Some((o, Source::read(o))));
            }
            _ => return None,
        }
    }
    if !opts.iter().any(Option::is_none) {
        return None;
    }
    let mut sources = Vec::new();
    let mut defenders = 0;
    let mut attack = 0;
    let mut strikes = 0;
    let mut trample = 0;
    for &id in &g.battlefield {
        if g.is_face_down(id) {
            continue;
        }
        let o = g.object(id)?;
        if g.controller_of(o) != p {
            if o.is_creature() && !g.is_tapped(id) {
                defenders += 1;
            }
            continue;
        }
        let ready = if combat {
            g.combat
                .as_ref()
                .is_some_and(|c| c.attackers.iter().any(|a| a.creature == id))
        } else {
            !g.is_tapped(id) && (!g.is_summoning_sick(id) || o.has_static_ability_id(Key::Haste))
        };
        let src = Source::read(o);
        if src.count() > 0 {
            sources.push((src, ready));
        }
        if ready && o.is_creature() {
            let double = i32::from(o.has_static_ability_id(Key::DoubleStrike));
            attack += g.calculated_power(id).unwrap_or(0).max(0) * (1 + double);
            strikes += double;
            trample += i32::from(o.has_static_ability_id(Key::Trample));
        }
    }
    let prowess = sources.iter().map(|(s, _)| s.prowess).sum::<i32>();
    let other = sources
        .iter()
        .map(|(s, _)| s.count() - s.prowess)
        .sum::<i32>();
    if prowess == 0
        && !opts.iter().flatten().any(|(_, s)| s.prowess > 0)
        && (stage < 118 || (other == 0 && !opts.iter().flatten().any(|(_, s)| s.count() > 0)))
    {
        return None;
    }
    if stage == 116 && (combat || opts.len() < 3) {
        return None;
    }
    let mana = mana_up(g, p.index());
    let n = g.turn_store.turn_history.spells_cast_by_player(p) as usize;
    let life = g.players[p.index() ^ 1].life;
    let rows = opts
        .iter()
        .enumerate()
        .map(|(i, opt)| {
            let mut x = [0.; N];
            x[..12].copy_from_slice(&[
                flag(combat),
                mana.min(8) as f32,
                n.min(3) as f32,
                life.clamp(0, 20) as f32 / 4.,
                attack.min(20) as f32 / 4.,
                defenders as f32,
                prowess as f32,
                other as f32,
                strikes as f32,
                trample as f32,
                opts.len() as f32,
                flag(opt.is_none()),
            ]);
            if let Some((o, s)) = opt {
                let mv = cost(o);
                let haste = o.has_static_ability_id(Key::Haste);
                let dmg = cards::direct_damage(o).unwrap_or(0);
                let mut triggers = 0;
                let mut boosts = 0;
                for &(src, ready) in &sources {
                    triggers += src.fires(o, n);
                    if ready && !o.is_creature() {
                        boosts += src.prowess;
                    }
                }
                let mut follow = 0;
                let mut missed = 0;
                let mut chain = 0;
                for (j, alt) in opts.iter().enumerate() {
                    if i == j {
                        continue;
                    }
                    if let Some((other, src)) = alt
                        && mv + cost(other) <= mana
                    {
                        follow += s.fires(other, n + 1);
                        missed += src.fires(o, n + 1);
                        chain += 1;
                    }
                }
                x[12..].copy_from_slice(&[
                    mv.min(8) as f32,
                    flag(o.is_creature()),
                    flag(haste),
                    flag(o.card_types.contains(&CardType::Instant)),
                    flag(spell(o)),
                    dmg as f32,
                    s.prowess as f32,
                    s.noncreature as f32,
                    s.spells as f32,
                    s.second as f32,
                    triggers as f32,
                    boosts as f32,
                    follow as f32,
                    missed as f32,
                    chain as f32,
                    flag(attack + boosts + dmg >= life),
                    flag(dmg >= life),
                    flag(mv == 0),
                    o.power().unwrap_or(0) as f32,
                    flag(o.card_types.contains(&CardType::Artifact)),
                ]);
            }
            x
        })
        .collect();
    Some(rows)
}
pub fn choose(
    a: &mut Agent<'_>,
    g: &GameState,
    p: PlayerId,
    actions: &[&LegalAction],
    base: usize,
) -> usize {
    let Seat::Network(m) = a.seats[p.index()] else {
        return base;
    };
    let trace = a.lesson.is_some() && p.index() == 0;
    let head = m.academy.as_ref();
    if !trace && head.is_none() {
        return base;
    }
    // Do not spend a combat instant in upkeep before deploying the
    // creature, or between a deliberate main-phase pass and blocks.
    let training = a.lesson.as_ref().is_some_and(|t| t.teach) && trace;
    if (training || head.is_some_and(|h| h.stage >= 117))
        && g.turn.active_player == p
        && g.stack.is_empty()
        && matches!(
            g.turn.step,
            Some(Step::Upkeep | Step::Draw | Step::BeginCombat | Step::DeclareAttackers)
        )
        && let LegalAction::CastSpell {
            spell_id,
            from_zone: Zone::Hand,
            ..
        } = actions[base]
        && let Some(o) = g.object(*spell_id)
        && !o.is_creature()
        && cards::direct_damage(o).unwrap_or(0) < g.players[p.index() ^ 1].life
        && let Some(pass) = actions
            .iter()
            .position(|a| matches!(a, LegalAction::PassPriority))
    {
        let eligible = |o: &Object| {
            let s = Source::read(o);
            s.prowess > 0 || ((training || head.is_some_and(|h| h.stage >= 118)) && s.count() > 0)
        };
        if g.battlefield.iter().any(|&id| {
            !g.is_face_down(id)
                && g.object(id)
                    .is_some_and(|c| g.controller_of(c) == p && eligible(c))
        }) || (matches!(g.turn.step, Some(Step::Upkeep | Step::Draw))
            && g.players[p.index()].hand.iter().any(|&id| {
                g.object(id)
                    .is_some_and(|c| eligible(c) && cost(c) <= mana_up(g, p.index()))
            }))
        {
            *a.events[p.index()].entry("academy_wait").or_default() += 1;
            return pass;
        }
    }
    let Some(rows) = menu(g, p, actions, if trace { 120 } else { head.unwrap().stage }) else {
        return base;
    };
    let mut pick = base;
    if let Some(h) = head
        && (h.stage > 116 || (rows.len() > 2 && rows[0][0] == 0.))
        && (h.stage >= 118 || rows.iter().any(|r| r[6] + r[18] > 0.))
    {
        let mut best = h.net.score(&rows[base]) + h.margin;
        for (i, r) in rows.iter().enumerate() {
            let score = h.net.score(r);
            if score > best && i != base && !(h.stage == 116 && (r[11] > 0. || rows[base][11] > 0.))
            {
                best = score;
                pick = i;
            }
        }
        *a.events[p.index()]
            .entry(if pick == base {
                "academy_keep"
            } else {
                "academy_change"
            })
            .or_default() += 1;
    }
    if trace && let Some(t) = a.lesson.as_mut() {
        if let Some(&i) = t.prefix.get(t.path.len()) {
            pick = i;
        }
        t.path.push((rows, pick));
    }
    pick
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CardDefinitionBuilder, CardId, curriculum};
    use ironsmith::CastingMethod;
    fn cast(id: ironsmith::ObjectId) -> LegalAction {
        LegalAction::CastSpell {
            spell_id: id,
            casting_method: CastingMethod::Normal,
            from_zone: Zone::Hand,
        }
    }
    #[test]
    fn trigger_is_compiled_and_order_sensitive_without_using_the_other_hand() {
        let mut g = GameState::new(vec!["a".into(), "b".into()], 20);
        let [p, q] = [0, 1].map(PlayerId::from_index);
        g.turn.phase = Phase::FirstMain;
        g.turn.step = None;
        let body = curriculum::creature("Different name", (1, 2))
            .haste()
            .prowess()
            .build();
        let rock = CardDefinitionBuilder::new(CardId::new(), "Rock")
            .card_types(vec![CardType::Artifact])
            .build();
        let unit = cast(g.create_object_from_definition(&body, p, Zone::Hand));
        let stone = cast(g.create_object_from_definition(&rock, p, Zone::Hand));
        let actions = [&LegalAction::PassPriority, &unit, &stone];
        let before = menu(&g, p, &actions, 120).unwrap();
        assert_eq!(before[1][24], 1.);
        assert_eq!(before[2][25], 1.);
        assert_eq!(before[2][22], 0.);
        g.create_object_from_definition(&body, q, Zone::Hand);
        g.create_object_from_definition(&rock, q, Zone::Library);
        assert_eq!(menu(&g, p, &actions, 120).unwrap(), before);
        for _ in 0..2 {
            g.create_object_from_definition(&body, p, Zone::Battlefield);
        }
        let after = menu(&g, p, &actions, 120).unwrap();
        assert_eq!(after[2][22], 2.);
        assert_eq!(after[1][22], 0.);
        assert!(menu(&g, q, &actions, 120).is_none());
        g.turn.phase = Phase::NextMain;
        assert!(menu(&g, p, &actions, 120).is_none());
    }
    #[test]
    fn reject_unknown_and_incomplete_stages() {
        for stage in [115, 116, 120, 121] {
            assert!(Head::parse(&serde_json::json!({"stage":stage,"margin":0.45})).is_err());
        }
    }
}
