//! Madness Burn. Use the actor's hand, public battlefield, stack and legal menus.
//! The two starting lists are public. No inferred card receives a hidden identity.
use crate::{Agent, GameState, PlayerId, Seat, Zone};
use ironsmith::{
    ObjectId,
    decision::LegalAction,
    decisions::context::{SelectObjectsContext, TargetsContext},
    game_state::{Phase, Target},
    targeting::validate_flat_target_assignment,
};
use serde_json::{Value, json};

const BOLT: &str = "Lightning Bolt";
const DART: &str = "Lava Dart";
const FIRE: &str = "Fireblast";
const TEMPER: &str = "Fiery Temper";
const SNACK: &str = "Sneaky Snacker";
const LOOT: &str = "Faithless Looting";
const KESSIG: &str = "Kessig Flamebreather";
const SNIPE: &str = "Guttersnipe";
const GRAB: &str = "Grab the Prize";
const ROB: &str = "Highway Robbery";
const EPIC: &str = "Voldaren Epicure";
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Plan {
    Off,
    Discard,
    Reserve,
    Curve,
}
impl Plan {
    pub fn parse(v: Option<&Value>) -> Result<Self, String> {
        match v {
            None => Ok(Self::Off),
            Some(s) if s == "discard-v1" => Ok(Self::Discard),
            Some(s) if s == "reserve-v1" => Ok(Self::Reserve),
            Some(s) if s == "curve-v1" => Ok(Self::Curve),
            _ => Err("unknown burn policy".into()),
        }
    }
}
fn shell(a: &Agent<'_>, p: PlayerId) -> bool {
    let list = &a.lists.starting()[p.index()];
    [SNACK, LOOT, TEMPER, BOLT]
        .iter()
        .all(|n| list.contains_key(*n))
}
pub fn plan(a: &Agent<'_>, p: PlayerId) -> Plan {
    match a.seats[p.index()] {
        Seat::Network(m) if m.burn != Plan::Off && shell(a, p) => m.burn,
        _ => Plan::Off,
    }
}
fn name(g: &GameState, id: ObjectId) -> Option<&str> {
    if g.is_face_down(id) {
        return None;
    }
    Some(g.object(id)?.name.as_str())
}
fn ours(g: &GameState, p: PlayerId) -> impl Iterator<Item = ObjectId> + '_ {
    g.battlefield.iter().copied().filter(move |&id| {
        !g.is_face_down(id) && g.object(id).is_some_and(|o| g.controller_of(o) == p)
    })
}
fn land_count(g: &GameState, p: PlayerId) -> usize {
    ours(g, p)
        .filter(|&id| g.object(id).is_some_and(|o| o.is_land()))
        .count()
}
fn hand_count(g: &GameState, p: PlayerId, n: &str) -> usize {
    g.players[p.index()]
        .hand
        .iter()
        .filter(|&&id| name(g, id) == Some(n))
        .count()
}
fn pingers(g: &GameState, p: PlayerId) -> i32 {
    ours(g, p)
        .map(|id| match name(g, id) {
            Some(KESSIG) => 1,
            Some(SNIPE) => 2,
            _ => 0,
        })
        .sum()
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
                TEMPER => "burn_temper",
                SNIPE => "burn_snipe",
                KESSIG => "burn_kessig",
                FIRE => "burn_fire",
                BOLT => "burn_bolt",
                DART => "burn_dart",
                LOOT => "burn_loot",
                GRAB => "burn_grab",
                ROB => "burn_rob",
                EPIC => "burn_epic",
                _ => continue,
            };
            ev.insert(tag, 1);
        }
        let turn = u64::from(g.turn.turn_number).div_ceil(2);
        for id in ours(g, p) {
            let k = match name(g, id) {
                Some(SNACK) => "burn_snack_turn",
                Some(SNIPE | KESSIG) => "burn_ping_turn",
                _ => continue,
            };
            ev.entry(k).or_insert(turn);
        }
    }
}
pub fn hold(g: &GameState, p: PlayerId, act: &LegalAction) -> bool {
    let LegalAction::CastSpell {
        spell_id,
        from_zone,
        ..
    } = *act
    else {
        return false;
    };
    let Some(n) = name(g, spell_id) else {
        return false;
    };
    let main = g.turn.active_player == p
        && matches!(g.turn.phase, Phase::FirstMain | Phase::NextMain)
        && g.stack.is_empty();
    let lethal = |amount: i32| g.players[1 - p.index()].life <= amount + pingers(g, p);
    match n {
        FIRE if !lethal(4) => {
            !main || land_count(g, p) < 4 || crate::interaction::mana_up(g, p.index()) > 1
        }
        DART if from_zone == Zone::Graveyard && !lethal(1) => {
            !main || land_count(g, p) < 3 || pingers(g, p) == 0
        }
        BOLT | DART if !lethal(if n == BOLT { 3 } else { 1 }) => {
            g.turn.active_player == p && g.turn.phase == Phase::Beginning
        }
        _ => false,
    }
}
pub fn curve<'a>(
    g: &GameState,
    p: PlayerId,
    actions: impl Iterator<Item = &'a LegalAction> + Clone,
) -> Option<(&'a LegalAction, &'static str)> {
    if g.turn.active_player != p || g.turn.phase != Phase::FirstMain || !g.stack.is_empty() {
        return None;
    }
    if let Some(act) = actions
        .clone()
        .find(|a| matches!(a,LegalAction::PlayLand{land_id} if name(g,*land_id)==Some("Mountain")))
    {
        return Some((act, "burn_land"));
    }
    let mana =
        crate::interaction::mana_up(g, p.index()) + g.players[p.index()].mana_pool.total() as usize;
    for (n, cost) in [(SNIPE, 3), (KESSIG, 2), (EPIC, 1)] {
        if mana >= cost
            && let Some(a) = actions.clone().find(
                |a| matches!(a,LegalAction::CastSpell{spell_id,..}if name(g,*spell_id)==Some(n)),
            )
        {
            return Some((a, "burn_body"));
        }
    }
    if hand_count(g, p, SNACK) > 0 || mana >= 3 && hand_count(g, p, TEMPER) > 0 {
        for n in [GRAB, ROB, LOOT] {
            if let Some(a) = actions.clone().find(
                |a| matches!(a,LegalAction::CastSpell{spell_id,..}if name(g,*spell_id)==Some(n)),
            ) {
                return Some((a, "burn_outlet"));
            }
        }
    }
    None
}

fn ranked(g: &GameState, c: &SelectObjectsContext) -> Option<Vec<ObjectId>> {
    if !(1..=2).contains(&c.min)
        || c.max != Some(c.min)
        || c.aggregate_constraint.is_some()
        || !c.description.to_ascii_lowercase().contains("discard")
    {
        return None;
    }
    let p = c.player;
    let pl = &g.players[p.index()];
    let field = land_count(g, p);
    let land = pl
        .hand
        .iter()
        .filter(|&&id| g.object(id).is_some_and(|o| o.is_land()))
        .count();
    let mana = crate::interaction::mana_up(g, p.index()) + pl.mana_pool.red as usize;
    let mut scores = Vec::new();
    for v in c.candidates.iter().filter(|v| v.legal) {
        if !pl.hand.contains(&v.id) {
            return None;
        }
        let o = g.object(v.id)?;
        if o.owner != p || o.zone != Zone::Hand {
            return None;
        }
        let n = name(g, v.id)?;
        let score = match n {
            SNACK => 120,
            TEMPER if mana > 0 => 108,
            _ if o.is_land() && field + land > 3 => 90,
            DART if field >= 3 => 75,
            LOOT => 66,
            ROB | GRAB if hand_count(g, p, n) > 1 => 60,
            EPIC => 53,
            _ if o.is_land() && field + land <= 2 => 2,
            _ if o.is_land() => 20,
            BOLT | FIRE => 8,
            SNIPE | KESSIG => 12,
            _ => 40,
        };
        scores.push((score, v.id, o.is_land()));
    }
    scores.sort_by_key(|x| std::cmp::Reverse(x.0));
    let valid = |ids: &[ObjectId]| {
        c.selection_satisfies_alternatives(ids) && c.selection_satisfies_relation_filter(g, ids)
    };
    let mut best = None;
    for (i, &(u, id, l)) in scores.iter().enumerate() {
        if c.min == 1 {
            if valid(&[id]) {
                return Some(vec![id]);
            }
            continue;
        }
        for &(v, other, r) in &scores[i + 1..] {
            let score = u + v - if l && r && field + land <= 4 { 90 } else { 0 };
            if id != other
                && best.as_ref().is_none_or(|(prev, _)| score > *prev)
                && valid(&[id, other])
            {
                best = Some((score, vec![id, other]))
            }
        }
    }
    best.map(|(_, x)| x)
}
pub fn discard(
    a: &mut Agent<'_>,
    g: &GameState,
    c: &SelectObjectsContext,
    base: Vec<ObjectId>,
) -> Vec<ObjectId> {
    if plan(a, c.player) == Plan::Off {
        return base;
    }
    let Some(new) = ranked(g, c) else { return base };
    if revert(a, g, c, &new, &base) {
        return base;
    }
    let ev = &mut a.events[c.player.index()];
    for &id in &new {
        match name(g, id) {
            Some(SNACK) => {
                ev.insert("burn_pitch_snack", 1);
            }
            Some(TEMPER) => {
                ev.insert("burn_pitch_temper", 1);
            }
            _ => {}
        }
    }
    new
}

pub const SCHEMA: &str = "ironsmith-burn-delta-v1";
pub const WIDTH: usize = 24;
pub struct Head {
    net: crate::policy::Dense,
    margin: f32,
}
impl Head {
    pub fn parse(v: &Value) -> Result<Self, String> {
        let margin = v["margin"].as_f64().ok_or("missing burn margin")? as f32;
        if !margin.is_finite() || margin < 0. {
            return Err("bad burn margin".into());
        }
        Ok(Self {
            net: crate::policy::Dense::parse(v, SCHEMA)?,
            margin,
        })
    }
}
fn wants(a: &Agent<'_>, p: PlayerId) -> bool {
    a.prompts.burn || matches!(a.seats[p.index()],Seat::Network(m) if m.burn_head.is_some())
}
fn context(g: &GameState, p: PlayerId) -> [f32; WIDTH] {
    let i = p.index();
    let q = PlayerId::from_index((1 - i) as u8);
    let mut x = [0.; WIDTH];
    x[0] = g.players[i].life as f32 / 20.;
    x[1] = g.players[1 - i].life as f32 / 20.;
    x[2] = g.players[i].hand.len() as f32 / 7.;
    x[3] = g.players[1 - i].hand.len() as f32 / 7.;
    x[4] = g.turn.turn_number as f32 / 12.;
    x[5] = land_count(g, p) as f32 / 4.;
    x[6] = (crate::interaction::mana_up(g, i) as f32 + g.players[i].mana_pool.red as f32) / 4.;
    x[7] = pingers(g, p) as f32 / 2.;
    for (j, r) in [p, q].into_iter().enumerate() {
        x[8 + j] = ours(g, r)
            .filter(|&id| g.object(id).is_some_and(|o| o.is_creature()))
            .map(|id| g.calculated_power(id).unwrap_or_default().max(0) as f32 / 6.)
            .sum();
    }
    x[10] = [FIRE, BOLT, DART, TEMPER]
        .into_iter()
        .map(|n| hand_count(g, p, n) as f32 / 3.)
        .sum();
    x[11] = hand_count(g, p, "Mountain") as f32 / 3.;
    x
}
fn switch(a: &mut Agent<'_>, g: &GameState, p: PlayerId, kind: &str, mut x: [f32; WIDTH]) -> bool {
    for v in &mut x {
        *v = v.clamp(-3., 3.);
    }
    if a.prompts.burn {
        return a
            .prompts
            .record_strategy(json!({"p":p.index(),"kind":kind,"turn":g.turn.turn_number,"row":x}));
    }
    let Seat::Network(m) = a.seats[p.index()] else {
        return false;
    };
    let Some(head) = &m.burn_head else {
        return false;
    };
    let alt = head.net.score(&x) > head.margin;
    let ev = &mut a.events[p.index()];
    *ev.entry("burn_scored").or_default() += 1;
    if alt {
        *ev.entry(if kind == "burn_target" {
            "burn_redirect"
        } else {
            "burn_swap"
        })
        .or_default() += 1;
    }
    alt
}
fn revert(
    a: &mut Agent<'_>,
    g: &GameState,
    c: &SelectObjectsContext,
    new: &[ObjectId],
    old: &[ObjectId],
) -> bool {
    if !wants(a, c.player)
        || old.len() != new.len()
        || old.iter().all(|id| new.contains(id))
        || !old
            .iter()
            .all(|id| c.candidates.iter().any(|o| o.legal && o.id == *id))
        || old.len() == 2 && old[0] == old[1]
        || !c.selection_satisfies_alternatives(old)
        || !c.selection_satisfies_relation_filter(g, old)
    {
        return false;
    }
    let mut x = context(g, c.player);
    x[12] = 1.;
    for (side, ids) in [(1., new), (-1., old)] {
        for &id in ids {
            let k = match name(g, id) {
                Some(SNACK) => 13,
                Some(TEMPER) => 14,
                Some(KESSIG | SNIPE) => 15,
                Some(FIRE | BOLT) => 16,
                Some(LOOT | DART) => 17,
                _ if g.object(id).is_some_and(|o| o.is_land()) => 18,
                _ => continue,
            };
            x[k] += side;
        }
    }
    switch(a, g, c.player, "burn_discard", x)
}
pub fn target(a: &mut Agent<'_>, g: &GameState, c: &TargetsContext, original: &mut [Target]) {
    let p = c.player;
    if plan(a, p) == Plan::Off || !wants(a, p) || g.is_face_down(c.source) {
        return;
    }
    let ([req], [base]) = (c.requirements.as_slice(), original) else {
        return;
    };
    if req.min_targets != 1 || req.max_targets != Some(1) || !req.legal_targets.contains(base) {
        return;
    }
    let Some(card) = g.object(c.source) else {
        return;
    };
    if card.owner != p
        || !(matches!(
            card.zone,
            Zone::Stack | Zone::Graveyard | Zone::Exile | Zone::Battlefield
        ) || g.players[p.index()].hand.contains(&c.source))
    {
        return;
    }
    let amount = match card.name.as_str() {
        BOLT | TEMPER => 3,
        DART => 1,
        FIRE => 4,
        _ => return,
    };
    let q = PlayerId::from_index((1 - p.index()) as u8);
    let face = Target::Player(q);
    let valid = |t| {
        req.legal_targets.contains(&t) && validate_flat_target_assignment(&c.requirements, &[t])
    };
    if !valid(face) || !valid(*base) || amount >= g.players[q.index()].life {
        return;
    }
    let body = |id| {
        g.battlefield.contains(&id)
            && !g.is_face_down(id)
            && g.object(id)
                .is_some_and(|o| g.controller_of(o) == q && o.is_creature())
    };
    let hp = |id| g.calculated_toughness(id).unwrap_or(0) - g.damage_on(id) as i32;
    let power = |id| g.calculated_power(id).unwrap_or(0).max(0);
    let (id, alt) = match *base {
        Target::Object(id) if body(id) => (id, face),
        t if t == face => {
            let Some(id) = req
                .legal_targets
                .iter()
                .filter_map(|&t| match t {
                    Target::Object(id)
                        if body(id) && hp(id) > 0 && hp(id) <= amount && valid(t) =>
                    {
                        Some(id)
                    }
                    _ => None,
                })
                .max_by_key(|&id| power(id))
            else {
                return;
            };
            (id, Target::Object(id))
        }
        _ => return,
    };
    let mut x = context(g, p);
    x[19] = if alt == face { 1. } else { -1. };
    x[20] = amount as f32 / 4.;
    x[21] = power(id) as f32 / 4.;
    x[22] = hp(id) as f32 / 4.;
    x[23] = (hp(id) <= amount) as u8 as f32;
    if switch(a, g, p, "burn_target", x) {
        *base = alt
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        CardDefinitionBuilder, CardId, CardType, Subtype,
        finishers::tests::{land, puzzle, test_model},
        interaction::Lists,
    };
    use ironsmith::decisions::context::{SelectableObject, TargetRequirementContext};
    fn add(g: &mut GameState, p: PlayerId, n: &str, zone: Zone) -> ObjectId {
        let def = if n == "Mountain" {
            land(n, Subtype::Mountain)
        } else {
            CardDefinitionBuilder::new(CardId::new(), n)
                .card_types(vec![CardType::Instant])
                .build()
        };
        g.create_object_from_definition(&def, p, zone)
    }
    fn setup() -> (GameState, PlayerId, PlayerId) {
        let (mut g, _) = puzzle(&[], &[], &[]);
        let [p, q] = [0, 1].map(PlayerId::from_index);
        g.turn.active_player = p;
        g.turn.phase = Phase::FirstMain;
        (g, p, q)
    }
    fn agent(m: &crate::policy::Model) -> Agent<'_> {
        let mut a = Agent::new([Seat::Network(m); 2], 42, false);
        let d = [SNACK, TEMPER, LOOT, BOLT].map(|n| {
            CardDefinitionBuilder::new(CardId::new(), n)
                .card_types(vec![CardType::Instant])
                .build()
        });
        a.lists = Lists::new([&d, &d[..3]]);
        a.prompts.burn = true;
        a
    }
    fn cast(id: ObjectId, z: Zone) -> LegalAction {
        LegalAction::CastSpell {
            spell_id: id,
            from_zone: z,
            casting_method: ironsmith::CastingMethod::Normal,
        }
    }
    #[test]
    fn preserves_mountains_except_for_a_finishing_spell() {
        let (mut g, p, q) = setup();
        let f = cast(add(&mut g, p, FIRE, Zone::Hand), Zone::Hand);
        let d = cast(add(&mut g, p, DART, Zone::Graveyard), Zone::Graveyard);
        for _ in 0..2 {
            add(&mut g, p, "Mountain", Zone::Battlefield);
        }
        assert!(hold(&g, p, &f) && hold(&g, p, &d));
        g.players[1].life = 4;
        assert!(!hold(&g, p, &f) && hold(&g, p, &d));
        add(&mut g, p, KESSIG, Zone::Battlefield);
        g.players[q.index()].life = 2;
        assert!(!hold(&g, p, &d));
    }
    #[test]
    fn discard_validates_both_cards_and_keeps_last_land() {
        let (mut g, p, q) = setup();
        let cards = [SNIPE, SNACK, "Mountain", SNACK].map(|n| add(&mut g, p, n, Zone::Hand));
        let mut c = SelectObjectsContext::new(
            p,
            None,
            "choose 2 cards to discard",
            cards
                .iter()
                .map(|&id| SelectableObject::new(id, "card"))
                .collect(),
            2,
            Some(2),
        );
        assert_eq!(ranked(&g, &c), Some(vec![cards[1], cards[3]]));
        c.candidates[1].legal = false;
        assert_eq!(ranked(&g, &c), Some(vec![cards[3], cards[0]]));
        c.candidates[1].legal = true;
        c.candidates[1].id = add(&mut g, q, SNACK, Zone::Hand);
        assert!(ranked(&g, &c).is_none());
    }
    #[test]
    fn no_intervention_without_a_valid_competing_target() {
        let (mut g, p, q) = setup();
        let source = add(&mut g, p, BOLT, Zone::Stack);
        let victim = g.create_object_from_definition(
            &crate::curriculum::creature("enemy", (3, 2)).build(),
            q,
            Zone::Battlefield,
        );
        let model = test_model("burn", "curve-v1");
        let mut a = agent(&model);
        a.prompts.probe = 1;
        let face = Target::Player(q);
        let body = Target::Object(victim);
        let mut c = TargetsContext::new(
            p,
            source,
            "burn",
            vec![TargetRequirementContext::single("target", vec![face])],
        );
        let mut ans = [face];
        target(&mut a, &g, &c, &mut ans);
        assert!(a.prompts.menus.is_empty());
        c.requirements[0].legal_targets.push(body);
        g.players[1].life = 3;
        target(&mut a, &g, &c, &mut ans);
        assert_eq!(ans, [face]);
        assert!(a.prompts.menus.is_empty());
        g.players[1].life = 4;
        target(&mut a, &g, &c, &mut ans);
        assert_eq!(ans, [body]);
        target(&mut a, &g, &c, &mut ans);
        assert_eq!(ans, [body]);
        assert_eq!(a.prompts.menus[0]["alt"], true);
        assert_eq!(a.prompts.menus[1]["alt"], false);
    }
    #[test]
    fn paired_choices_are_blind_to_unseen_cards() {
        let m = test_model("burn", "curve-v1");
        let sample = |hidden: usize| {
            let (mut g, p, q) = setup();
            let mut a = agent(&m);
            assert!(plan(&a, q) == Plan::Off);
            let names = [TEMPER, "Mountain"];
            add(&mut g, q, names[hidden], Zone::Hand);
            add(&mut g, q, names[1 - hidden], Zone::Library);
            add(&mut g, p, names[hidden], Zone::Library);
            add(&mut g, p, names[1 - hidden], Zone::Library);
            let cards = [SNIPE, SNACK].map(|n| add(&mut g, p, n, Zone::Hand));
            let c = SelectObjectsContext::new(
                p,
                None,
                "Discard one",
                cards
                    .iter()
                    .map(|&id| SelectableObject::new(id, "card"))
                    .collect(),
                1,
                Some(1),
            );
            assert_eq!(discard(&mut a, &g, &c, vec![cards[0]]), vec![cards[1]]);
            a.prompts.menus
        };
        let menus = sample(0);
        assert_eq!(menus.len(), 1);
        assert_eq!(menus, sample(1));
    }
    #[test]
    fn curve_uses_legal_land_then_the_payoff() {
        let (mut g, p, _) = setup();
        for _ in 0..3 {
            add(&mut g, p, "Mountain", Zone::Battlefield);
        }
        let s = cast(add(&mut g, p, SNIPE, Zone::Hand), Zone::Hand);
        let k = cast(add(&mut g, p, KESSIG, Zone::Hand), Zone::Hand);
        let m = LegalAction::PlayLand {
            land_id: add(&mut g, p, "Mountain", Zone::Hand),
        };
        let acts = [k.clone(), s.clone(), m.clone()];
        assert_eq!(curve(&g, p, acts.iter()), Some((&m, "burn_land")));
        assert_eq!(curve(&g, p, acts[..2].iter()), Some((&s, "burn_body")));
        assert_eq!(curve(&g, p, acts[..1].iter()), Some((&k, "burn_body")));
    }
}
