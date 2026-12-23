//! Reader: a move scorer that never looks at card names. Each legal item is
//! described by what it does (kind, zone, characteristics) and by hashed words
//! of the rules text of the cards it touches, so it can score menus whose
//! cards no network has seen. `train_reader.py` fits it from Basilisk's scores,
//! Ace's rollout values and the pilot's moves; the hashing here and there must
//! stay identical.
use super::{GameState, Item, ObjectId, PlayerId};
use ironsmith::{CardType, game_state::Target};
use std::collections::BTreeMap;

pub(super) const TEXT: usize = 256;
pub(super) const ITEM: usize = 48;
const HIDDEN: [usize; 2] = [128, 64];

/// The text the reader hashes for a card: mana cost, type line and the
/// compiler's canonical rules text. Native runs and the browser both have it.
pub(crate) fn card_text(def: &super::CardDefinition) -> String {
    let c = &def.card;
    let cost = c.mana_cost.as_ref().map(|m| m.to_oracle()).unwrap_or_default();
    let mut types: Vec<String> = c.supertypes.iter().map(|t| format!("{t:?}")).collect();
    types.extend(c.card_types.iter().map(|t| format!("{t:?}")));
    let subtypes: Vec<String> = c.subtypes.iter().map(|t| format!("{t:?}")).collect();
    let mut line = types.join(" ");
    if !subtypes.is_empty() {
        line = format!("{line} — {}", subtypes.join(" "));
    }
    format!("Mana cost: {cost}\nType: {line}\n{}", def.canonical_text)
}

/// Text features for every card in the decks, by name.
pub(crate) fn deck_texts<'a>(
    defs: impl IntoIterator<Item = &'a super::CardDefinition>,
) -> BTreeMap<String, Vec<f32>> {
    defs.into_iter()
        .map(|d| (d.name().to_owned(), text_features(d.name(), &card_text(d))))
        .collect()
}

/// Hashed unigrams and bigrams of a card's source text ("Mana cost: ...
/// Type: ... rules"). The card's own name becomes "~". L2-normalized.
pub(super) fn text_features(name: &str, text: &str) -> Vec<f32> {
    let text = if name.is_empty() { text.to_owned() } else { text.replace(name, "~") };
    let lower = text.to_lowercase();
    let mut tokens = Vec::new();
    let mut cur = String::new();
    for c in lower.chars() {
        if c.is_alphanumeric() || "{}/+-'~".contains(c) {
            cur.push(c);
        } else if !cur.is_empty() {
            tokens.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        tokens.push(cur);
    }
    let mut out = vec![0f32; TEXT];
    let mut add = |s: &str| {
        let h = fnv(s.as_bytes());
        let sign = if h >> 63 == 1 { -1. } else { 1. };
        out[(h % TEXT as u64) as usize] += sign;
    };
    for (i, t) in tokens.iter().enumerate() {
        add(t);
        if let Some(next) = tokens.get(i + 1) {
            add(&format!("{t} {next}"));
        }
    }
    let norm = out.iter().map(|v| v * v).sum::<f32>().sqrt();
    if norm > 0. {
        out.iter_mut().for_each(|v| *v /= norm);
    }
    out
}

fn fnv(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// Names of the cards an item touches: the object it acts on, and the menu
/// source (spell or ability) or, for a block, the attacker.
pub(super) fn touched(
    g: &GameState,
    source: Option<ObjectId>,
    item: Item,
) -> (Option<ObjectId>, Option<ObjectId>) {
    let obj = match item {
        Item::Land(id)
        | Item::LandBack(id)
        | Item::Cast(id)
        | Item::CastVia(id, _)
        | Item::Activate(id, _)
        | Item::Card(id)
        | Item::Attack(id, _)
        | Item::Block(id, _) => Some(id),
        Item::Target(Target::Object(id)) => Some(id),
        _ => None,
    };
    let other = match item {
        Item::Block(_, attacker) => attacker,
        Item::Land(_) | Item::LandBack(_) | Item::Cast(_) | Item::CastVia(..) | Item::Attack(..) => None,
        _ => source,
    };
    let known = |id: Option<ObjectId>| id.filter(|&id| !g.is_face_down(id) && g.object(id).is_some());
    (known(obj), known(other))
}

pub(super) fn item_features(
    g: &GameState,
    p: PlayerId,
    source: Option<ObjectId>,
    items: &[Item],
    base: usize,
    i: usize,
) -> [f32; ITEM] {
    let mut x = [0f32; ITEM];
    let item = items[i];
    let kind = match item {
        Item::Pass => 0,
        Item::Done => 1,
        Item::Land(_) => 2,
        Item::LandBack(_) => 3,
        Item::Cast(_) => 4,
        Item::CastVia(_, w) => {
            x[25] = f32::from(w) / 8.;
            5
        }
        Item::Activate(_, k) => {
            x[22] = k as f32 / 8.;
            6
        }
        Item::Target(Target::Object(_)) => 7,
        Item::Target(Target::Player(q)) => {
            if q == p {
                8
            } else {
                9
            }
        }
        Item::Card(_) => 10,
        Item::Mode(k) => {
            x[23] = k as f32 / 16.;
            11
        }
        Item::Yes(true) => 12,
        Item::Yes(false) => 13,
        Item::Number(n) => {
            x[24] = n as f32 / 16.;
            14
        }
        Item::Attack(_, true) => 15,
        Item::Attack(_, false) => 16,
        Item::Block(_, Some(_)) => 17,
        Item::Block(_, None) => 18,
    };
    x[kind] = 1.;
    x[19] = f32::from(u8::from(i == base));
    x[20] = i as f32 / items.len().max(1) as f32;
    x[21] = items.len() as f32 / 32.;
    let (obj, _) = touched(g, source, item);
    if let Some(id) = obj
        && let Some(o) = g.object(id)
    {
        let mine = g.controller_of(o) == p;
        x[26] = f32::from(u8::from(mine));
        x[27] = f32::from(u8::from(!mine));
        let zone = if g.battlefield.contains(&id) {
            1
        } else if g.players.iter().any(|s| s.hand.contains(&id)) {
            0
        } else if g.players.iter().any(|s| s.graveyard.contains(&id)) {
            2
        } else if g.stack.iter().any(|s| s.object_id == id) {
            3
        } else if g.exile.contains(&id) {
            4
        } else {
            5
        };
        x[28 + zone] = 1.;
        let field = zone == 1;
        x[34] = f32::from(u8::from(field && g.is_tapped(id)));
        for (k, ty) in [
            CardType::Creature,
            CardType::Land,
            CardType::Instant,
            CardType::Sorcery,
            CardType::Artifact,
            CardType::Enchantment,
            CardType::Planeswalker,
        ]
        .iter()
        .enumerate()
        {
            x[35 + k] = f32::from(u8::from(o.card_types.contains(ty)));
        }
        let (pw, th) = if field {
            (g.calculated_power(id), g.calculated_toughness(id))
        } else {
            (o.power(), o.toughness())
        };
        x[42] = pw.unwrap_or(0) as f32 / 10.;
        x[43] = th.unwrap_or(0) as f32 / 10.;
        x[44] = o.mana_cost.as_ref().map_or(0, |c| c.mana_value()) as f32 / 10.;
        x[45] = f32::from(u8::from(o.token_creation_method.is_some()));
        x[46] = if field { g.damage_on(id) as f32 / 10. } else { 0. };
        x[47] = f32::from(u8::from(field && g.is_summoning_sick(id)));
    }
    x
}

struct Layer {
    w: Vec<f32>,
    b: Vec<f32>,
    inputs: usize,
}

impl Layer {
    fn load(p: &mut &[f32], inputs: usize, outputs: usize) -> Option<Self> {
        if p.len() < inputs * outputs + outputs {
            return None;
        }
        let w = p[..inputs * outputs].to_vec();
        let b = p[inputs * outputs..inputs * outputs + outputs].to_vec();
        *p = &p[inputs * outputs + outputs..];
        Some(Self { w, b, inputs })
    }
    fn apply(&self, x: &[f32], silu: bool) -> Vec<f32> {
        self.b
            .iter()
            .enumerate()
            .map(|(o, &b)| {
                let row = &self.w[o * self.inputs..(o + 1) * self.inputs];
                let z = b + row.iter().zip(x).map(|(w, v)| w * v).sum::<f32>();
                if silu { z / (1. + (-z).exp()) } else { z }
            })
            .collect()
    }
}

pub(crate) struct Reader {
    state: usize,
    layers: [Layer; 3],
}

impl Reader {
    /// The reader IronSmith ships with (`ironsmith-duel-ai/reader.bin`,
    /// fitted by train_reader.py; README "Reader").
    pub(super) fn shipped() -> Option<&'static Self> {
        static MODEL: std::sync::OnceLock<Option<Reader>> = std::sync::OnceLock::new();
        MODEL
            .get_or_init(|| Self::parse(include_bytes!("../../../../ironsmith-duel-ai/reader.bin")).ok())
            .as_ref()
    }

    /// `ISREADR1`, state width (u32), then little-endian f32 parameters.
    pub(super) fn load(path: &str) -> Result<Self, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
        Self::parse(&bytes)
    }

    pub(super) fn parse(bytes: &[u8]) -> Result<Self, String> {
        let rest = bytes.strip_prefix(b"ISREADR1").ok_or("wrong reader format")?;
        if rest.len() < 4 {
            return Err("short reader".into());
        }
        let state = u32::from_le_bytes(rest[..4].try_into().unwrap()) as usize;
        let floats: Vec<f32> = rest[4..]
            .chunks_exact(4)
            .map(|c| f32::from_le_bytes(c.try_into().unwrap()))
            .collect();
        let width = state + ITEM + 2 * TEXT;
        let mut p = &floats[..];
        let layers = [
            Layer::load(&mut p, width, HIDDEN[0]).ok_or("short reader")?,
            Layer::load(&mut p, HIDDEN[0], HIDDEN[1]).ok_or("short reader")?,
            Layer::load(&mut p, HIDDEN[1], 1).ok_or("short reader")?,
        ];
        if !p.is_empty() {
            return Err("reader has trailing parameters".into());
        }
        Ok(Self { state, layers })
    }

    fn text<'t>(
        texts: &'t BTreeMap<String, Vec<f32>>,
        g: &GameState,
        id: Option<ObjectId>,
    ) -> Option<&'t [f32]> {
        texts.get(g.object(id?)?.name.as_str()).map(Vec::as_slice)
    }

    /// One logit per item.
    pub(super) fn score(
        &self,
        g: &GameState,
        p: PlayerId,
        source: Option<ObjectId>,
        items: &[Item],
        base: usize,
        state: &[f32],
        texts: &BTreeMap<String, Vec<f32>>,
    ) -> Option<Vec<f32>> {
        if state.len() != self.state {
            return None;
        }
        let zero = [0f32; TEXT];
        Some(
            (0..items.len())
                .map(|i| {
                    let (obj, other) = touched(g, source, items[i]);
                    let mut x = Vec::with_capacity(self.state + ITEM + 2 * TEXT);
                    x.extend_from_slice(state);
                    x.extend_from_slice(&item_features(g, p, source, items, base, i));
                    x.extend_from_slice(Self::text(texts, g, obj).unwrap_or(&zero));
                    x.extend_from_slice(Self::text(texts, g, other).unwrap_or(&zero));
                    let h = self.layers[0].apply(&x, true);
                    let h = self.layers[1].apply(&h, true);
                    self.layers[2].apply(&h, false)[0]
                })
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shipped_reader_loads() {
        assert!(Reader::shipped().is_some(), "ironsmith-duel-ai/reader.bin must parse");
    }

    // train_reader.py hash "Lightning Bolt" "<same text>" prints these.
    #[test]
    fn text_hash_matches_trainer() {
        let x = text_features(
            "Lightning Bolt",
            "Mana cost: {R}\nType: Instant\nLightning Bolt deals 3 damage to any target.",
        );
        let expected: &[(usize, f32)] = &[
            (9, -0.2), (45, -0.2), (58, -0.2), (69, -0.2), (82, 0.2), (95, -0.2),
            (98, -0.2), (99, -0.2), (102, -0.2), (106, 0.4), (116, -0.2), (120, 0.2),
            (127, -0.2), (140, 0.2), (148, -0.2), (161, -0.2), (164, 0.2), (192, 0.2),
            (205, -0.2), (216, -0.2), (232, 0.2), (253, 0.2),
        ];
        let nonzero: Vec<usize> = (0..TEXT).filter(|&i| x[i] != 0.).collect();
        assert_eq!(nonzero, expected.iter().map(|e| e.0).collect::<Vec<_>>());
        for &(i, v) in expected {
            assert!((x[i] - v).abs() < 1e-6, "{i}: {} != {v}", x[i]);
        }
    }
}
