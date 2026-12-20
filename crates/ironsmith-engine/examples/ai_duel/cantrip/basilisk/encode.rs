//! Project the active player's observation onto flat V4 columns. This module
//! uses only explicitly known library positions and revealed hands. References can only
//! resolve into this projection, including during hypothetical decisions.
use super::{GameState, Item, ObjectId, Observation, PlayerId, Sequence, Step, net::Input};
use ironsmith::{
    CardType,
    game_state::{Phase, Target},
    object::{AttachmentTarget, CounterType},
};
use ironsmith_core::StaticAbilityId as K;
use serde_json::{Value, json};
use sha2::{Digest, Sha512};
use std::{collections::BTreeMap, sync::OnceLock};

fn flag(x: bool) -> f32 {
    u8::from(x) as f32
}
#[path = "canonical.rs"]
mod canonical;
fn registry() -> &'static [(String, Vec<u16>)] {
    static DATA: OnceLock<Vec<(String, Vec<u16>)>> = OnceLock::new();
    DATA.get_or_init(|| {
        serde_json::from_str(include_str!("cards.json")).expect("pinned card registry")
    })
}
fn card_id(name: &str, token: bool) -> Option<usize> {
    static CARDS: OnceLock<BTreeMap<String, usize>> = OnceLock::new();
    let cards = CARDS.get_or_init(|| {
        registry()
            .iter()
            .enumerate()
            .map(|(i, (name, _))| (name.clone(), i))
            .collect()
    });
    if token && let Some(&id) = cards.get(&format!("{name} Token")) {
        return Some(id);
    }
    cards
        .get(match name {
            "Vector Glider" => "The Modern Age",
            "Roost Seek" => "Sagu Wildling",
            _ => name,
        })
        .copied()
}

const ROOMS: [&str; 9] = [
    "Secret Entrance",
    "Forge",
    "Lost Well",
    "Trap",
    "Arena",
    "Stash",
    "Archives",
    "Catacombs",
    "Throne of the Dead Three",
];
fn state(g: &GameState, p: PlayerId, items: &[Item], obs: Observation) -> Vec<f32> {
    let mut x = vec![0.; 219];
    let phase = match g.turn.step {
        Some(Step::Untap) => 0,
        Some(Step::Upkeep) => 1,
        Some(Step::Draw) => 2,
        Some(Step::BeginCombat) => 4,
        Some(Step::DeclareAttackers) => 5,
        Some(Step::DeclareBlockers) => 6,
        Some(Step::CombatDamage) => 7,
        Some(Step::EndCombat) => 8,
        Some(Step::End) => 10,
        Some(Step::Cleanup) => 11,
        None if g.turn.phase == Phase::NextMain => 9,
        None => 3,
    };
    x[phase] = 1.;
    x[12 + usize::from(g.turn.active_player != p)] = 1.;
    let priority = match items.first() {
        Some(Item::Block(..)) => g.turn.active_player,
        Some(Item::Mode(_) | Item::Target(_) | Item::Yes(_)) => g.turn.priority_player.unwrap_or(p),
        _ => p,
    };
    x[15 + usize::from(priority != p)] = 1.;
    x[18 + g.initiative().map_or(2, |seat| usize::from(seat != p))] = 1.;
    for side in 0..2 {
        let u = &g.players[p.index() ^ side];
        let m = &u.mana_pool;
        let s = &mut x[21 + 19 * side..];
        s[0] = u.life as f32 / 20.;
        for (v, n) in
            s[1..7]
                .iter_mut()
                .zip([m.white, m.blue, m.black, m.red, m.green, m.colorless])
        {
            *v = n as f32 / 10.;
        }
        s[7] = u.hand.len() as f32 / 16.;
        s[8] = u.library.len() as f32 / 64.;
        s[9] = flag(u.has_lost);
        s[11] = flag(u.attempted_draw_from_empty_library);
        if let Some(d) = g.active_dungeon(u.id) {
            s[14] = 1.;
            if d.dungeon_name == "Undercity" {
                s[15] = 1. / 32.;
                if let Some(i) = ROOMS.iter().position(|&name| name == d.room_name) {
                    s[16] = 1.;
                    s[17] = (i + 1) as f32 / 32.;
                }
            }
        }
        s[18] = g.completed_dungeons(u.id).len() as f32 / 8.;
        s[10] = u.lands_played_this_turn as f32 / 4.;
        s[12] = g.turn_store.turn_history.cards_drawn_by_player(u.id) as f32 / 8.;
        // The reference deal counts opening cards as first-turn draws.
        if g.turn.turn_number == 1 {
            s[12] += g
                .turn_store
                .hand_sizes_at_turn_start
                .get(&u.id)
                .copied()
                .unwrap_or(0) as f32
                / 8.;
        }
        s[13] = g.turn_store.turn_history.spells_cast_by_player(u.id) as f32 / 8.;
    }
    if let Some(c) = &g.combat {
        x[59] = flag(c.last_attack_declaration_step_players.is_some() || !c.attackers.is_empty());
        x[60] = flag(c.block_declaration_complete);
        x[61] = c.attackers.len() as f32 / 16.;
        x[62] = c.blockers.values().map(Vec::len).sum::<usize>() as f32 / 32.;
    }
    x[63] = g.stack.len() as f32 / 32.;
    x[73] = flag(obs.passed);
    x[74] = flag(!g.stack.is_empty());
    x[75] = x[74];
    x[79] = 1.;
    let kind = match items.first() {
        Some(Item::Attack(..)) => 1,
        Some(Item::Block(..)) => 2,
        _ => 0,
    };
    let pending = match items.first() {
        Some(Item::Target(_) | Item::Mode(_)) if obs.activation.is_some() => 2,
        Some(Item::Target(_) | Item::Mode(_)) if obs.cast.is_some() => 1,
        Some(Item::Target(_) | Item::Mode(_) | Item::Yes(_)) => 7,
        _ => 0,
    };
    x[80 + pending] = 1.;
    if pending > 0 {
        x[89 + pending] = 1.;
    }
    x[98 + usize::from(kind == 2)] = 1.;
    x[112] = flag(kind == 2);
    x[115 + kind] = 1.;
    x[118] = flag(kind != 0);
    // The kernel retains spent combat priority across turn boundaries.
    if g.turn.turn_number > 1 || phase >= 7 {
        x[103] = 1.;
        x[104] = 1.;
    }
    if kind != 0 {
        x[73] = 0.;
        x[103] = 1.;
        x[104] = 1.;
    }
    if matches!(phase, 5 | 6) && kind == 0 {
        x[103] = 1.;
        x[104] = x[73];
    }
    if x[74] != 0. {
        x[105] = 1.;
        x[107] = 1.;
    }
    x
}

struct View {
    input: Input,
    ids: BTreeMap<ObjectId, usize>,
}
impl View {
    fn add(
        &mut self,
        g: &GameState,
        p: PlayerId,
        id: ObjectId,
        group: usize,
        order: usize,
    ) -> Option<()> {
        if self.ids.contains_key(&id) {
            return Some(());
        }
        if g.is_face_down(id) {
            return None;
        }
        let o = g.object(id)?;
        let controller = if group == 0 { p } else { g.controller_of(o) };
        let zone = match group {
            0 | 17 | 18 => 1,
            1 | 2 => 2,
            3 | 4 => 3,
            5 => 5,
            6 => 4,
            15 | 16 => 0,
            _ => return None,
        };
        let token = o.token_creation_method.is_some();
        let card = card_id(o.name.as_str(), token);
        let mut row = [0.; 98];
        row[usize::from(o.owner != p)] = 1.;
        row[3 + usize::from(controller != p)] = 1.;
        row[6 + zone] = 1.;
        row[22] = 1.;
        row[34] = 1.;
        row[match group {
            6 => 86,
            15 | 16 => 94,
            17 | 18 => 95,
            _ => 85,
        }] = 1.;
        row[97] = order as f32 / 64.;
        // Hand and stack entries carry a stable reference only.
        if (1..=5).contains(&group) {
            let field = group == 1 || group == 2;
            let chars = if field {
                g.calculated_characteristics_arc(id)
            } else {
                None
            };
            row[13] = flag(g.is_tapped(id));
            row[14] = flag(field && g.is_summoning_sick(id));
            row[15] = g.damage_on(id) as f32 / 20.;
            for (offset, key) in [
                (16, CounterType::PlusOnePlusOne),
                (17, CounterType::MinusOneMinusOne),
                (18, CounterType::MinusZeroMinusOne),
                (19, CounterType::Stun),
                (20, CounterType::Lore),
            ] {
                row[offset] = o.counters.get(&key).copied().unwrap_or(0) as f32 / 10.;
            }
            row[21] = o.attachments.len() as f32 / 8.;
            row[25] = flag(token);
            row[26] = flag(o.name.as_str() == "Vector Glider") / 8.;
            if field {
                if let Some(color) = g.chosen_color(id) {
                    row[27] = 1.;
                    for (i, &c) in ironsmith::Color::ALL.iter().enumerate() {
                        row[28 + i] = flag(c == color);
                    }
                }
                let mut indices = [0; 2];
                for (i, ability) in o.abilities.iter().enumerate() {
                    if !matches!(ability.kind, ironsmith::ability::AbilityKind::Activated(_)) {
                        continue;
                    }
                    let j = usize::from(!ability.is_mana_ability());
                    let uses = g.ability_activation_count_this_turn(id, i);
                    if uses > 0 {
                        row[37] += 1. / 8.;
                        row[38] += uses as f32 / 16.;
                        row[39] = row[39].max(indices[j] as f32 / 16.);
                        row[40 + j] += uses as f32 / 16.;
                    }
                    indices[j] += 1;
                }
                let goaders = g.active_goaders_for(id);
                row[43] = goaders.len() as f32 / 2.;
                row[44] = flag(goaders.contains(&p));
                row[45] = flag(goaders.iter().any(|&s| s != p));
                row[34] = 0.;
                let new = g
                    .turn_store
                    .turn_history
                    .object_entered_battlefield_controller_this_turn(o.stable_id)
                    .is_some();
                row[if new { 35 } else { 36 }] = 1.;
            }
            for (i, ty) in [
                CardType::Land,
                CardType::Creature,
                CardType::Instant,
                CardType::Sorcery,
                CardType::Artifact,
                CardType::Enchantment,
            ]
            .iter()
            .enumerate()
            {
                row[46 + i] = flag(
                    chars
                        .as_ref()
                        .map_or_else(|| o.card_types.contains(ty), |c| c.card_types.contains(ty)),
                );
            }
            row[52] = o.power().unwrap_or(0) as f32 / 20.;
            row[53] = o.toughness().unwrap_or(0) as f32 / 20.;
            row[54] = if field {
                g.calculated_power(id).unwrap_or(0) as f32 / 20.
            } else {
                row[52]
            };
            row[55] = if field {
                g.calculated_toughness(id).unwrap_or(0) as f32 / 20.
            } else {
                row[53]
            };
            for (i, &color) in ironsmith::Color::ALL.iter().enumerate() {
                row[56 + i] = flag(
                    chars
                        .as_ref()
                        .map_or_else(|| o.colors(), |c| c.colors)
                        .contains(color),
                );
            }
            row[62] = chars
                .as_ref()
                .map_or(o.subtypes.len(), |c| c.subtypes.len()) as f32
                / 16.;
            for (i, k) in [
                K::Flying,
                K::Reach,
                K::Haste,
                K::Vigilance,
                K::Trample,
                K::FirstStrike,
                K::DoubleStrike,
                K::Deathtouch,
                K::Menace,
                K::Defender,
                K::Lifelink,
                K::Hexproof,
                K::Indestructible,
            ]
            .into_iter()
            .enumerate()
            {
                row[63 + i] = flag(chars.as_ref().map_or_else(
                    || o.has_static_ability_id(k),
                    |c| {
                        c.static_abilities
                            .iter()
                            .any(|a| a.id() == k && a.is_active(g, id))
                    },
                ));
            }
            if row[47] != 0. {
                row[78] = if field {
                    ironsmith::rules::combat::minimum_blockers_with_game(o, g) as f32 / 8.
                } else if row[71] != 0. {
                    0.25
                } else {
                    0.125
                };
            }
        }
        self.ids.insert(id, self.input.nodes.len());
        self.input
            .nodes
            .push((row, card.map_or(0, |c| c + 1), group));
        Some(())
    }
    fn edge(&mut self, a: ObjectId, b: ObjectId, role: usize, i: usize, j: usize, blocked: bool) {
        if let (Some(&a), Some(&b)) = (self.ids.get(&a), self.ids.get(&b)) {
            let mut row = [0.; 41];
            row[role] = 1.;
            row[14] = i as f32 / 64.;
            row[15] = j as f32 / 64.;
            row[17] = flag(blocked);
            self.input.edges.push((row, a, b));
        }
    }
    fn new(
        g: &GameState,
        p: PlayerId,
        source: Option<ObjectId>,
        items: &[Item],
        obs: Observation,
        seq: Option<Sequence>,
    ) -> Option<Self> {
        if g.players.len() != 2 || p.index() >= 2 {
            return None;
        }
        let mut v = Self {
            input: Input {
                state: state(g, p, items, obs),
                ..Default::default()
            },
            ids: BTreeMap::new(),
        };
        for (i, &id) in g.players[p.index()].hand.iter().enumerate() {
            v.add(g, p, id, 0, i)?;
        }
        for side in 0..2 {
            let owner = g.players[p.index() ^ side].id;
            let mut known: Vec<_> = g
                .known_library_positions(p, owner)
                .into_iter()
                .filter_map(|(id, (first, last))| (first == last).then_some((first, id)))
                .collect();
            known.sort_unstable();
            v.input.state[68 + side] = known.len() as f32 / 16.;
            for (pos, id) in known {
                v.add(g, p, id, 15 + side, pos)?;
                v.edge(id, id, 9, side, pos, false);
                v.input.edges.last_mut()?.0[17 + side] = 1.;
            }
        }
        let opp = &g.players[p.index() ^ 1];
        let mut known: Vec<_> = if g.hand_revealed_by_effect(opp.id) {
            opp.hand.to_vec()
        } else {
            g.individually_revealed_hand_cards(opp.id).collect()
        };
        known.sort_by_key(|&id| g.object(id).and_then(|o| card_id(o.name.as_str(), false)));
        known.dedup();
        v.input.state[71] = known.len() as f32 / 16.;
        for (i, id) in known.into_iter().enumerate() {
            v.add(g, p, id, 18, i)?;
            v.edge(id, id, 10, 1, i, false);
            v.input.edges.last_mut()?.0[18] = 1.;
        }
        for side in 0..2 {
            let mut index = 0;
            for &id in &g.battlefield {
                if g.is_face_down(id) {
                    return None;
                }
                if usize::from(g.controller_of(g.object(id)?) != p) == side {
                    v.add(g, p, id, 1 + side, index)?;
                    index += 1;
                }
            }
        }
        for side in 0..2 {
            for (i, &id) in g.players[p.index() ^ side].graveyard.iter().enumerate() {
                v.add(g, p, id, 3 + side, i)?;
            }
        }
        for (i, &id) in g.exile.iter().enumerate() {
            if !g.is_face_down(id) {
                v.add(g, p, id, 5, i)?;
            }
        }
        for (i, entry) in g.stack.iter().enumerate() {
            let id = entry.object_id;
            if g.object(id).is_some_and(|o| o.zone == crate::Zone::Stack) {
                v.add(g, p, id, 6, i)?;
            }
        }
        if let Some(id) = obs.cast.or(source)
            && !v.ids.contains_key(&id)
            && g.object(id).is_some_and(|o| o.zone == crate::Zone::Stack)
        {
            v.add(g, p, id, 6, g.stack.len())?;
            v.input.state[63] += 1. / 32.;
            v.input.state[74] = 1.;
            v.input.state[75] = 1.;
            v.input.state[105] = 1.;
            v.input.state[107] = 1.;
        }
        let mut attachments = 0;
        for &id in &g.battlefield {
            if let Some(AttachmentTarget::Object(target)) = g.object(id)?.attached_to {
                v.edge(target, id, 0, attachments, 0, false);
                v.edge(id, target, 11, attachments, 0, false);
                attachments += 1;
            }
        }
        v.input.state[66] = attachments as f32 / 32.;
        let mut linked = vec![];
        for (&src, ids) in g.exiled_with_source_entries() {
            if let Some(&b) = v.ids.get(&src) {
                for &id in ids {
                    if let Some(&a) = v.ids.get(&id)
                        && v.input.nodes[a].2 == 5
                    {
                        linked.push((a, b, id, src))
                    }
                }
            }
        }
        linked.sort_unstable();
        v.input.state[67] = linked.len() as f32 / 32.;
        for (i, (_, _, id, src)) in linked.into_iter().enumerate() {
            v.edge(id, src, 12, attachments + i, 0, false);
        }
        for (i, entry) in g.stack.iter().enumerate() {
            for (j, t) in entry.targets.iter().enumerate() {
                if let Target::Object(id) = *t {
                    v.edge(entry.object_id, id, 1, i, j, false);
                }
            }
        }
        if let Some(c) = &g.combat {
            for (i, a) in c.attackers.iter().enumerate() {
                let id = a.creature;
                v.edge(id, id, 2, i, 0, c.blocked_attackers.contains(&id));
                if let Some(bs) = c.blockers.get(&id) {
                    for (j, &b) in bs.iter().enumerate() {
                        v.edge(id, b, 3, i, j, false);
                    }
                }
            }
        }
        v.context(g, source, items, obs, seq);
        if let Some(bytes) = v.snapshot(g, p, obs, seq) {
            digest(b"observation-state", &bytes, &mut v.input.state[123..]);
        }
        Some(v)
    }
    fn context(
        &mut self,
        g: &GameState,
        source: Option<ObjectId>,
        items: &[Item],
        obs: Observation,
        seq: Option<Sequence>,
    ) {
        let state = &self.input.state;
        let pending = if state[90] != 0. {
            Some((obs.cast.or(source), 0))
        } else if state[91] != 0. {
            Some((obs.activation.or(source), 4))
        } else if state[96] != 0. {
            Some((source, 16))
        } else {
            None
        };
        if let Some((Some(id), role)) = pending {
            self.edge(id, id, 7, 0, role, false);
            let mut n = 1;
            if let Some(s) = seq {
                for &item in s.prior {
                    if let Item::Target(Target::Object(t)) = item {
                        self.edge(t, t, 7, n, role + 1, false);
                        n += 1;
                    }
                }
            }
            if role == 16 {
                for &item in items {
                    if let Item::Target(Target::Object(t)) = item {
                        self.edge(t, t, 7, n, 18, false);
                        n += 1;
                    }
                }
            }
        }
        self.effects(g);
        let Some(s) = seq else { return };
        let mut refs = vec![];
        let mut selected = vec![];
        let mut candidates = vec![];
        let current = match items.first() {
            Some(&Item::Attack(id, _)) => {
                candidates.extend(s.offered.iter().filter_map(|i| {
                    if let Item::Attack(a, _) = i {
                        Some(*a)
                    } else {
                        None
                    }
                }));
                selected.extend(s.prior.iter().filter_map(|i| {
                    if let Item::Attack(a, true) = i {
                        Some(*a)
                    } else {
                        None
                    }
                }));
                id
            }
            Some(Item::Block(_, None)) => {
                let Some(&Item::Block(id, Some(current))) = items.get(1) else {
                    return;
                };
                refs.push((current, 21));
                let mut previous = vec![];
                for &item in s.prior {
                    if let Item::Block(b, Some(a)) = item {
                        if a == current {
                            selected.push(b)
                        } else {
                            refs.extend([(a, 22), (b, 23)]);
                            previous.push(b);
                        }
                    }
                }
                let mut after = false;
                let mut last = None;
                for &item in s.offered {
                    if let Item::Block(b, Some(a)) = item {
                        if a == current {
                            after = true;
                            if !previous.contains(&b) {
                                candidates.push(b);
                            }
                        } else if after && !previous.contains(&b) {
                            if last != Some(a) {
                                refs.push((a, 24));
                                last = Some(a);
                            }
                            refs.push((b, 25));
                        }
                    }
                }
                refs.push((current, 28));
                id
            }
            _ => return,
        };
        let Some(i) = candidates.iter().position(|&x| x == current) else {
            return;
        };
        let row = &mut self.input.state;
        row[119] = i as f32 / 32.;
        row[120] = candidates.len() as f32 / 32.;
        row[121] = selected.len() as f32 / 32.;
        row[122] = (candidates.len() - 1 - i) as f32 / 32.;
        refs.extend(selected.into_iter().map(|id| (id, 29)));
        refs.push((current, 30));
        refs.extend(candidates[i + 1..].iter().map(|&id| (id, 31)));
        for (order, (id, role)) in refs.into_iter().enumerate() {
            self.edge(id, id, 8, order, role, false);
        }
    }
    fn effects(&mut self, g: &GameState) {
        use ironsmith::continuous::{EffectTarget, Modification};
        for effect in g.effect_store.continuous_effects.effects() {
            let target = match effect.applies_to {
                EffectTarget::Specific(id) => id,
                EffectTarget::Source => effect.source,
                _ => continue,
            };
            if !self.ids.contains_key(&target) {
                continue;
            }
            let Modification::ModifyPowerToughness { power, toughness } = effect.modification
            else {
                continue;
            };
            if !matches!(effect.duration, ironsmith::effect::Until::EndOfTurn) {
                continue;
            }
            let order = (self.input.state[64] * 32.) as usize;
            self.input.state[64] += 1. / 32.;
            self.edge(target, target, 4, order, 0, false);
            let edge = &mut self.input.edges.last_mut().unwrap().0;
            edge[17] = 2. / 16.;
            edge[18] = power as f32 / 20.;
            edge[19] = toughness as f32 / 20.;
            edge[21] = 1.;
            edge[28] = 1.;
        }
    }

    fn stable(&self, id: ObjectId) -> Option<Value> {
        let (row, token, group) = self.input.nodes.get(*self.ids.get(&id)?)?;
        let card = token.checked_sub(1)?;
        let zone = [
            "Hand",
            "Battlefield",
            "Battlefield",
            "Graveyard",
            "Graveyard",
            "Exile",
            "Stack",
        ]
        .get(*group)?;
        Some(json!({
            "card_db_id": card,
            "owner": relative(row[1] != 0.),
            "controller": relative(row[4] != 0.),
            "zone": zone
        }))
    }
    fn snapshot(
        &self,
        g: &GameState,
        p: PlayerId,
        obs: Observation,
        seq: Option<Sequence>,
    ) -> Option<Vec<u8>> {
        use ironsmith::{CastingMethod, object::ObjectKind};
        let x = &self.input.state;
        if x[80] + x[81] + x[82] == 0. {
            return None;
        }
        let target = |t: Target| {
            Some(match t {
                Target::Player(owner) => {
                    json!({"target_kind":"player","player":relative(owner!=p)})
                }
                Target::Object(id) => json!({"target_kind":"object","object":self.stable(id)?}),
            })
        };
        let mut stack = vec![];
        for entry in &g.stack {
            let kind = if !entry.is_ability {
                "spell"
            } else if entry.triggering_event.is_some() || entry.trigger_identity.is_some() {
                "triggered_ability"
            } else {
                "activated_ability"
            };
            let method = if entry.is_ability {
                None
            } else {
                Some(match entry.casting_method {
                    CastingMethod::Normal => "normal",
                    CastingMethod::GrantedFlashback => "flashback",
                    _ => return None,
                })
            };
            let targets = entry
                .targets
                .iter()
                .copied()
                .map(target)
                .collect::<Option<Vec<_>>>()?;
            let copy = matches!(g.object(entry.object_id)?.kind, ObjectKind::SpellCopy);
            let mode = entry.chosen_modes.as_deref().unwrap_or_default();
            if mode.len() > 1 {
                return None;
            }
            stack.push(json!({
                "cast_method": method,
                "controller": relative(entry.controller != p),
                "face_index": 0,
                "is_copy": copy,
                "is_flashback": method==Some("flashback"),
                "kicked": entry.optional_costs_paid.was_kicked(),
                "madness_offer": false,
                "mode_chosen": mode.first().copied().unwrap_or(0),
                "paid_cost_refs": [],
                "source": self.stable(entry.object_id)?,
                "stack_item_kind": kind,
                "targets": targets,
                "x_value": entry.x_value.unwrap_or(0)
            }));
        }
        let mut cast = Value::Null;
        let mut activation = Value::Null;
        if x[81] != 0. || x[82] != 0. {
            let targets = seq
                .map_or(&[][..], |s| s.prior)
                .iter()
                .filter_map(|i| match i {
                    Item::Target(t) => Some(target(*t)),
                    _ => None,
                })
                .collect::<Option<Vec<_>>>()?;
            if x[81] != 0. {
                let id = obs.cast?;
                let source = self.stable(id)?;
                if obs.origin != Some(crate::Zone::Hand) || source["zone"] != "Stack" {
                    return None;
                }
                if !g.stack.iter().any(|e| e.object_id == id) {
                    stack.push(json!({
                        "cast_method": "normal",
                        "controller": "self",
                        "face_index": 0,
                        "is_copy": false,
                        "is_flashback": false,
                        "kicked": false,
                        "madness_offer": false,
                        "mode_chosen": 0,
                        "paid_cost_refs": [],
                        "source": source,
                        "stack_item_kind": "spell",
                        "targets": [],
                        "x_value": 0
                    }));
                }
                cast = json!({
                    "additional_cost_discarded": [],
                    "cast_mode": "Normal",
                    "chosen_targets": targets,
                    "controller": "self",
                    "is_flashback": false,
                    "kicked": false,
                    "mode_chosen": 0,
                    "origin_zone": "Hand",
                    "sacrifice_chosen": [],
                    "source": source
                });
            } else {
                activation = json!({
                    "ability_index": obs.ability,
                    "chosen_targets": targets,
                    "controller": "self",
                    "cost_discard_paid": null,
                    "source": self.stable(obs.activation?)?
                });
            }
        }
        canonical::bytes(&self.input, stack, cast, activation)
    }
    fn reference(&mut self, id: ObjectId, role: usize, x: &mut [f32; 195]) -> Option<Value> {
        let node = *self.ids.get(&id)?;
        let (r, _, _) = &self.input.nodes[node];
        let mut row = [0.; 25];
        row[role] = 1.;
        row[10..23].copy_from_slice(&r[..13]);
        if role == 0 || role == 3 {
            x[30..43].copy_from_slice(&r[..13]);
        }
        self.input.refs.push((row, self.input.actions.len(), node));
        self.stable(id)
    }
    fn action(
        &mut self,
        p: PlayerId,
        source: Option<ObjectId>,
        choice: Item,
        count: usize,
        decline: bool,
        seq: Option<Sequence>,
    ) -> Option<()> {
        let mut x = [0.; 195];
        x[27] = 1.;
        x[32] = 1.;
        x[35] = 1.;
        x[47] = 1.;
        x[83] = 1.;
        x[85] = 1.;
        x[96] = 1.;
        let mut a = json!({"actor":"self"});
        let (k, name) = match choice {
            Item::Pass => (0, "pass"),
            Item::Land(id) | Item::Cast(id) | Item::CastVia(id, _) | Item::Activate(id, _) => {
                a["source"] = self.reference(id, 0, &mut x)?;
                match choice {
                    Item::Land(_) => (1, "play_land"),
                    Item::Activate(_, i) => {
                        a["ability_index"] = json!(i);
                        x[48] = i as f32 / 8.;
                        (4, "activate_ability")
                    }
                    _ => (2, "cast_spell"),
                }
            }
            Item::Attack(id, include) => {
                a["attacker"] = self.reference(id, 3, &mut x)?;
                a["include"] = json!(include);
                (24, "choose_attacker_inclusion")
            }
            Item::Block(id, Some(attacker)) => {
                a["attacker"] = self.reference(attacker, 3, &mut x)?;
                a["blocker"] = self.reference(id, 4, &mut x)?;
                a["include"] = json!(!decline);
                (25, "choose_blocker_inclusion")
            }
            Item::Target(t) => {
                a["source"] = self.reference(source?, 0, &mut x)?;
                if self.input.state[96] != 0. {
                    a["selected_count"] = json!(seq.map_or(0, |s| s.prior.len()));
                    a["min_targets"] = json!(seq.map_or(1, |s| s.min));
                    a["max_targets"] = json!(seq.map_or(1, |s| s.max));
                    x[63] = seq.map_or(0, |s| s.prior.len()) as f32 / 16.;
                    x[64] = seq.map_or(1, |s| s.min) as f32 / 16.;
                    x[65] = seq.map_or(1, |s| s.max) as f32 / 16.;
                } else {
                    let remaining = seq.map_or(1, |s| s.max.saturating_sub(s.prior.len()));
                    a["remaining"] = json!(remaining);
                    x[49] = remaining as f32 / 8.;
                }
                a["target"] = match t {
                    Target::Object(id) => {
                        x[44] = 1.;
                        json!({"target_kind":"object","object":self.reference(id,5,&mut x)?})
                    }
                    Target::Player(id) => {
                        x[43] = 1.;
                        x[47] = 0.;
                        x[45 + usize::from(id != p)] = 1.;
                        json!({"target_kind":"player","player":relative(id!=p)})
                    }
                };
                if self.input.state[96] != 0. {
                    (12, "choose_effect_target")
                } else {
                    (6, "choose_target")
                }
            }
            Item::Mode(i) => {
                a["source"] = self.reference(source?, 0, &mut x)?;
                if self.input.state[96] != 0. {
                    x[52] = i as f32 / 16.;
                    x[53] = count as f32 / 16.;
                    a["option_index"] = json!(i);
                    a["option_count"] = json!(count);
                    (11, "choose_effect_option")
                } else {
                    x[50] = i as f32 / 8.;
                    x[51] = count as f32 / 8.;
                    a["mode_index"] = json!(i);
                    a["mode_count"] = json!(count);
                    (10, "choose_spell_mode")
                }
            }
            Item::Yes(yes) => {
                a["source"] = self.reference(source?, 0, &mut x)?;
                a["value"] = json!(yes);
                x[69] = flag(yes);
                (16, "choose_effect_boolean")
            }
            _ => return None,
        };
        x[k] = 1.;
        a["action_kind"] = json!(name);
        let mut doc = json!({"semantic":a});
        doc.sort_all_objects();
        digest(
            b"legal-action",
            &serde_json::to_vec(&doc).ok()?,
            &mut x[99..],
        );
        self.input.actions.push(x);
        Some(())
    }
}

fn relative(opponent: bool) -> &'static str {
    if opponent { "opponent" } else { "self" }
}

// "include" lives only in the action digest. In particular, omitting the
// digest would make attack and stay back identical to the network.
fn digest(namespace: &[u8], bytes: &[u8], out: &mut [f32]) {
    for (i, chunk) in out.chunks_exact_mut(16).enumerate() {
        let hash = Sha512::new()
            .chain_update(namespace)
            .chain_update((i as u32).to_le_bytes())
            .chain_update(bytes)
            .finalize();
        for (v, b) in chunk.iter_mut().zip(hash.chunks_exact(4)) {
            *v = (f64::from(u32::from_le_bytes(b.try_into().unwrap())) / f64::from(u32::MAX) * 2.
                - 1.) as f32;
        }
    }
}

pub(super) fn project(
    g: &GameState,
    p: PlayerId,
    source: Option<ObjectId>,
    items: &[Item],
    obs: Observation,
    seq: Option<Sequence>,
    actions: bool,
) -> Option<Input> {
    let mut v = View::new(g, p, source, items, obs, seq)?;
    if !actions {
        return Some(v.input);
    }
    let source = if v.input.state[90] != 0. {
        obs.cast.or(source)
    } else if v.input.state[91] != 0. {
        obs.activation.or(source)
    } else {
        source
    };
    for &item in items {
        if matches!(item, Item::Block(_, None)) {
            continue;
        }
        if matches!(item, Item::Block(_, Some(_))) {
            v.action(p, source, item, items.len(), true, seq)?;
        }
        v.action(p, source, item, items.len(), false, seq)?;
    }
    Some(v.input)
}
