//! Optional supervised self-play trace. Only the label reads the opposing hand.
//! Use local card references within a menu, never engine object IDs as features.
use super::super::{GameState, Item, ObjectId, PlayerId, reader};
use ironsmith::CardType;
use serde_json::{Value, json};

pub(super) fn position(
    g: &GameState,
    actor: PlayerId,
    source: Option<ObjectId>,
    items: &[Item],
    state: &[f32],
    full: bool,
) -> Option<Value> {
    let seat = actor.index();
    let mut ids = Vec::new();
    let mut cards = Vec::new();
    // Keep public zone order, with no dependence on library order or opposing hand.
    let mut add = |id, zone| {
        if g.is_face_down(id) || ids.contains(&id) {
            return;
        }
        let Some(o) = g.object(id) else { return };
        let f = reader::item_features(g, actor, None, &[Item::Card(id)], 0, 0);
        cards.push(json!([zone, o.name.as_str(), &f[26..]]));
        ids.push(id);
    };
    for &id in &g.players[seat].hand {
        add(id, 1);
    }
    for &id in &g.battlefield {
        add(id, 2);
    }
    for entry in &g.stack {
        add(entry.object_id, 3);
    }
    for &id in &g.exile {
        add(id, 4);
    }
    for player in [seat, seat ^ 1] {
        for &id in &g.players[player].graveyard {
            add(id, 5);
        }
    }
    let locate = |id: Option<ObjectId>| match id {
        None => Some(0),
        Some(id) => ids
            .iter()
            .position(|&card| card == id)
            .map(|i| i + 1)
            .or_else(|| full.then_some(0)),
    };
    let mut actions = Vec::new();
    for (i, &item) in items.iter().enumerate() {
        let (obj, other) = reader::touched(g, source, item);
        // Skip unsupported references instead of exposing a hidden object's properties.
        let refs = [locate(obj)?, locate(other)?];
        let mut features = reader::item_features(g, actor, source, items, 0, i);
        if full
            && (locate(obj) == Some(0) && obj.is_some()
                || locate(other) == Some(0) && other.is_some())
        {
            features[26..].fill(0.);
        }
        features[19] = 0.; // No teacher choice marker.
        actions.push(json!([refs, features.as_slice()]));
    }
    Some(
        json!({"seat":seat,"turn":g.turn.turn_number,"phase":format!("{:?}/{:?}",g.turn.phase,g.turn.step),
        "state":state,"cards":cards,"actions":actions}),
    )
}

pub(super) fn labels(g: &GameState, seat: usize) -> Option<[bool; 5]> {
    let mut labels = [false; 5];
    for &id in &g.players[seat ^ 1].hand {
        let obj = g.object(id)?;
        for (present, ty) in labels.iter_mut().zip([
            CardType::Land,
            CardType::Creature,
            CardType::Instant,
            CardType::Sorcery,
            CardType::Enchantment,
        ]) {
            *present |= obj.card_types.contains(&ty);
        }
    }
    Some(labels)
}

#[cfg(unix)]
pub(super) fn infer(log: &mut super::Examples, row: &Value, count: usize) -> Option<usize> {
    use std::io::{Read, Write};
    use std::os::unix::net::UnixStream;
    let seed = log.seed;
    let stream = log.socket.get_or_insert_with(|| {
        let s = UnixStream::connect(std::env::var_os("IRONSMITH_TRANSFORMER_SOCKET").unwrap())
            .expect("connect to transformer");
        s.set_read_timeout(Some(std::time::Duration::from_secs(120)))
            .unwrap();
        s
    });
    let mut request = serde_json::to_vec(&(seed, row)).unwrap();
    request.push(b'\n');
    stream.write_all(&request).expect("send observation");
    let mut reply = [0; 1];
    stream
        .read_exact(&mut reply)
        .expect("receive transformer action");
    match reply[0] as usize {
        255 => None,
        i if i < count => Some(i),
        _ => panic!("invalid transformer action"),
    }
}

pub(super) fn scratch(
    g: &GameState,
    p: PlayerId,
    source: Option<ObjectId>,
    items: &[Item],
    seq: Option<crate::port::Sequence<'_>>,
) -> Value {
    use ironsmith_core::StaticAbilityId as K;
    let mut state = vec![
        u8::from(g.turn.active_player == p) as f32,
        g.turn.turn_number as f32 / 40.,
    ];
    for i in [p.index(), p.index() ^ 1] {
        let a = &g.players[i];
        let m = &a.mana_pool;
        state.extend([
            a.life as f32 / 20.,
            a.hand.len() as f32 / 7.,
            a.library.len() as f32 / 60.,
            a.lands_played_this_turn as f32,
        ]);
        state
            .extend([m.white, m.blue, m.black, m.red, m.green, m.colorless].map(|v| v as f32 / 8.));
    }
    let mut row = position(g, p, source, items, &state, true).unwrap();
    let mut ids = vec![];
    for id in g.players[p.index()]
        .hand
        .iter()
        .chain(g.battlefield.iter())
        .copied()
        .chain(g.stack.iter().map(|e| e.object_id))
        .chain(g.exile.iter().copied())
        .chain(
            [p.index(), p.index() ^ 1]
                .into_iter()
                .flat_map(|i| g.players[i].graveyard.iter().copied()),
        )
    {
        if !g.is_face_down(id) && g.object(id).is_some() && !ids.contains(&id) {
            ids.push(id);
        }
    }
    assert_eq!(ids.len(), row["cards"].as_array().unwrap().len());
    for (i, &id) in ids.iter().enumerate() {
        let mut flags = vec![];
        for k in [
            K::Flying,
            K::Reach,
            K::FirstStrike,
            K::DoubleStrike,
            K::Deathtouch,
            K::Lifelink,
            K::Trample,
            K::Vigilance,
            K::Haste,
            K::Menace,
            K::Shadow,
        ] {
            flags.push(u8::from(g.current_has_static_ability_id(id, k)));
        }
        let prior = seq.map_or(&[][..], |s| s.prior);
        flags.push(u8::from(
            prior
                .iter()
                .any(|&x| reader::touched(g, None, x).0 == Some(id)),
        ));
        flags.push(u8::from(
            g.combat
                .as_ref()
                .is_some_and(|c| c.attackers.iter().any(|a| a.creature == id)),
        ));
        flags.push(u8::from(source == Some(id)));
        let link = prior
            .iter()
            .find_map(|&x| match x {
                Item::Block(b, a) if b == id => a,
                _ => None,
            })
            .or_else(|| {
                g.combat
                    .as_ref()?
                    .blockers
                    .iter()
                    .find_map(|(&a, bs)| bs.contains(&id).then_some(a))
            });
        row["cards"][i].as_array_mut().unwrap().extend([
            json!(flags),
            json!(
                ids.iter()
                    .position(|&x| Some(x) == link)
                    .map_or(0, |j| j + 1)
            ),
        ]);
    }
    row
}
