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
