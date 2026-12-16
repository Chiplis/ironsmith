//! Counterfactual training trajectories. This collector never serves a live
//! decision. The reference game uses exactly the boundary collector's policy.
use super::{FLOW, Node, Rng, port::Item};
use serde_json::{Value, json};

#[derive(Clone)]
struct Change {
    index: usize,
    seat: usize,
    menu: Vec<Item>,
    base: usize,
    other: usize,
}

#[derive(Default)]
pub(super) struct Intervention {
    root_only: bool,
    bulk: bool,
    pub(super) blobs: Option<Vec<Vec<u8>>>,
    rows: Vec<Value>,
    candidates: Vec<Change>,
    apply: Option<Change>,
    applied: bool,
}

fn family(item: Item) -> &'static str {
    use Item::*;
    match item {
        Cast(..) | CastVia(..) => "cast",
        Land(..) | LandBack(..) => "land",
        Activate(..) => "activate",
        Pass => "pass",
        Target(..) => "target",
        Block(..) => "block",
        Attack(..) => "attack",
        Yes(..) => "may",
        Mode(..) => "mode",
        Card(..) | Done => "card",
        Number(..) => "number",
    }
}

impl Intervention {
    pub(super) fn finished(&self) -> bool {
        self.root_only && self.applied
    }

    pub(super) fn visit(
        &mut self,
        seat: usize,
        items: &[Item],
        base: usize,
        mut view: Value,
    ) -> usize {
        let index = self.rows.len();
        view["base"] = json!(base);
        self.rows.push(view);
        if self.bulk {
            return base;
        }
        if let Some(change) = &self.apply {
            if change.index == index
                && change.seat == seat
                && change.menu == items
                && change.base == base
            {
                self.applied = true;
                return change.other;
            }
            return base;
        }
        if items.len() > 32 {
            return base;
        }
        for (other, &item) in items.iter().enumerate() {
            if other == base
                || matches!(item, Item::Number(_))
                || matches!(item, Item::Pass) && family(items[base]) == "land"
            {
                continue;
            }
            self.candidates.push(Change {
                index,
                seat,
                menu: items.to_vec(),
                base,
                other,
            });
        }
        base
    }
}

// Run through exactly one turn. Always clear the hook before returning,
// including when a payment or continuation fails.
fn step(node: &mut Node<'_>, change: Option<Change>) -> Result<Intervention, String> {
    step_mode(node, change, false, None, false)
}

fn step_mode(
    node: &mut Node<'_>,
    change: Option<Change>,
    root_only: bool,
    blobs: Option<Vec<Vec<u8>>>,
    bulk: bool,
) -> Result<Intervention, String> {
    let turn = node.d.game.turn.turn_number;
    FLOW.with(|f| {
        f.borrow_mut().intervention = Some(Intervention {
            root_only,
            blobs,
            bulk,
            apply: change,
            ..Default::default()
        })
    });
    let result = node.advance_to(None, 0, Some(u64::from(turn)));
    let events = FLOW.with(|f| f.borrow_mut().intervention.take().unwrap());
    result?;
    if events.apply.is_some() && !events.applied {
        return Err("training menu did not replay".into());
    }
    if node.row["censored"] == true && node.d.game.turn.turn_number <= turn {
        return Err("nonadvancing training turn".into());
    }
    Ok(events)
}

fn alternative(mut node: Node<'_>, change: Change) -> Value {
    let origin = node.d.game.turn.turn_number;
    let mut record = json!({
        "turn":origin, "seat":change.seat, "index":change.index, "base":change.base, "other":change.other,
        "actions":[family(change.menu[change.base]),family(change.menu[change.other])]
    });
    let mut turns = Vec::new();
    let mut rows = Vec::new();
    let end = (|| -> Result<Value, String> {
        let start = change.index;
        // The prefix is shared. Retain the original observation at the
        // intervention to verify alignment before assigning any labels.
        rows.extend(step(&mut node, Some(change))?.rows.into_iter().skip(start));
        while node.row["censored"] == true {
            let next = node.d.game.turn.turn_number;
            let views = [node.projection(0)?, node.projection(1)?];
            turns.push(json!({"turn":next,"x":[views[0]["x"],views[1]["x"]]}));
            rows.extend(step(&mut node, None)?.rows);
        }
        Ok(node.row)
    })()
    .unwrap_or_else(|e| json!({"error":e}));
    if end.get("winner").is_some() {
        record["rows"] = Value::Array(rows);
        record["turns"] = Value::Array(turns);
    }
    record["end"] = end;
    record
}

pub(super) fn collect(mut node: Node<'_>, seed: u64, pair: [usize; 2]) -> Value {
    let mut rng = Rng(seed ^ 0x2089_5024_7e99_3191);
    let mut saved = Vec::new();
    let mut eligible = 0;
    let mut turns = Vec::new();
    let mut rows = Vec::new();
    let end = (|| -> Result<Value, String> {
        loop {
            let start = node.clone();
            let mut study = step(&mut node, None)?;
            rows.append(&mut study.rows);
            if !study.candidates.is_empty() {
                // One alternative per turn, with the same probability of
                // retaining each eligible turn regardless of eventual winner.
                eligible += 1;
                let pick = rng.next() as usize % study.candidates.len();
                let change = study.candidates.swap_remove(pick);
                if saved.len() < 6 {
                    saved.push((start, change));
                } else {
                    let slot = rng.next() as usize % eligible;
                    if slot < saved.len() {
                        saved[slot] = (start, change);
                    }
                }
            }
            if node.row["censored"] != true {
                return Ok(node.row);
            }
            let views = [node.projection(0)?, node.projection(1)?];
            turns.push(
                json!({"turn":node.d.game.turn.turn_number,"x":[views[0]["x"],views[1]["x"]]}),
            );
        }
    })()
    .unwrap_or_else(|e| json!({"error":e}));
    let branches: Vec<Value> = if end.get("winner").is_some() {
        saved
            .into_iter()
            .map(|(start, change)| alternative(start, change))
            .collect()
    } else {
        Vec::new()
    };
    let mut game = json!({"seed":seed,"pair":pair,"end":end});
    game["turns"] = Value::Array(turns);
    game["rows"] = Value::Array(rows);
    game["branches"] = Value::Array(branches);
    game
}

// The header references compact Cantrip bytes by index.
fn frame(meta: Value, blobs: &[Vec<u8>]) -> Result<(), String> {
    use std::io::Write;
    let mut out = std::io::stdout().lock();
    let header =
        serde_json::to_vec(&json!({"count":blobs.len(),"data":meta})).map_err(|e| e.to_string())?;
    for item in std::iter::once(&header).chain(blobs) {
        let n = u32::try_from(item.len()).map_err(|_| "training block too large")?;
        out.write_all(&n.to_le_bytes())
            .and_then(|_| out.write_all(&item))
            .map_err(|e| e.to_string())?;
    }
    out.flush().map_err(|e| e.to_string())
}

fn boundary(node: &Node<'_>, blobs: &mut Vec<Vec<u8>>) -> Result<Value, String> {
    let left = node.projection_into(0, Some(blobs))?;
    let right = node.projection_into(1, Some(blobs))?;
    Ok(json!([
        node.d.game.turn.turn_number,
        [left["x"], right["x"]]
    ]))
}

/// Single teacher trajectory. No cloned turn roots or alternate menus.
pub(super) fn bulk(mut node: Node<'_>, seed: u64, pair: [usize; 2]) -> Result<(), String> {
    let mut blobs = Vec::new();
    let mut rows = Vec::new();
    let mut turns = Vec::new();
    let result = (|| -> Result<Value, String> {
        loop {
            let mut events = step_mode(
                &mut node,
                None,
                false,
                Some(std::mem::take(&mut blobs)),
                true,
            )?;
            blobs = events.blobs.take().unwrap();
            rows.append(&mut events.rows);
            if node.row["censored"] != true {
                return Ok(node.row);
            }
            turns.push(boundary(&node, &mut blobs)?);
        }
    })();
    match result {
        Err(error) => frame(json!({"seed":seed,"pair":pair,"end":{"error":error}}), &[]),
        Ok(end) => frame(
            json!({"seed":seed,"pair":pair,"end":end,"rows":rows,"turns":turns}),
            &blobs,
        ),
    }
}

pub(super) fn active(mut teacher: Node<'_>, seed: u64, pair: [usize; 2]) -> Result<(), String> {
    let mut checkpoints = Vec::new();
    let mut choices = Vec::new();
    let mut roots = Vec::new();
    let mut blobs = Vec::new();
    let mut boundaries = Vec::new();
    let mut offset = 0;
    let result = (|| -> Result<Value, String> {
        loop {
            let origin = teacher.clone();
            let events = step_mode(&mut teacher, None, false, Some(Vec::new()), false)?;
            let mut rows = events.rows;
            let mut menus = vec![Vec::new(); rows.len()];
            for c in events.candidates {
                if c.menu[c.base] == c.menu[c.other] || c.menu[..c.other].contains(&c.menu[c.other])
                {
                    continue;
                }
                menus[c.index].push(json!([
                    choices.len(),
                    c.other,
                    family(c.menu[c.base]),
                    family(c.menu[c.other])
                ]));
                choices.push((checkpoints.len(), c));
            }
            if menus.iter().any(|m| !m.is_empty()) {
                checkpoints.push(origin);
            }
            for ((mut row, menu), raw) in rows.drain(..).zip(menus).zip(events.blobs.unwrap()) {
                if !menu.is_empty() {
                    row["x"] = json!(blobs.len());
                    blobs.push(raw);
                    row["index"] = json!(offset);
                    row["options"] = Value::Array(menu);
                    roots.push(row);
                }
                offset += 1;
            }
            if teacher.row["censored"] != true {
                return Ok(teacher.row.clone());
            }
            boundaries.push(boundary(&teacher, &mut blobs)?);
        }
    })()
    .unwrap_or_else(|error| json!({"error":error}));
    if result.get("error").is_some() {
        return frame(json!({"seed":seed,"pair":pair,"end":result}), &[]);
    }
    let mut live = std::collections::BTreeMap::new();
    let mut started = std::collections::BTreeSet::new();
    // Save a root identifier per menu to check replay before advancing.
    let mut identity = vec![0; choices.len()];
    for r in &roots {
        for item in r["options"].as_array().unwrap() {
            let i = item[0].as_u64().unwrap() as usize;
            identity[i] = r["x"].as_u64().unwrap() as usize;
        }
    }
    let mut header = json!({"seed":seed,"pair":pair,"end":result,"turns":boundaries});
    header["roots"] = Value::Array(roots);
    frame(header, &blobs)?;
    loop {
        let mut line = String::new();
        if std::io::stdin()
            .read_line(&mut line)
            .map_err(|e| e.to_string())?
            == 0
        {
            return Err("missing collector command".into());
        }
        let (depth, ids): (u32, Vec<usize>) =
            serde_json::from_str(&line).map_err(|e| e.to_string())?;
        if depth == 0 {
            return Ok(());
        }
        if !matches!(depth, 1 | 3 | 152) || ids.len() > 128 {
            return Err("invalid active depth or width".into());
        }
        let mut reply = Vec::new();
        let mut payloads = Vec::new();
        for id in ids {
            let (turn, c) = choices.get(id).ok_or("unknown alternative")?;
            let origin = &checkpoints[*turn];
            let first = origin.d.game.turn.turn_number;
            let branch = (|| -> Result<Value, String> {
                let mut node = if started.insert(id) {
                    let mut node = origin.clone();
                    let replay =
                        step_mode(&mut node, Some(c.clone()), true, Some(Vec::new()), false)?;
                    if replay.blobs.unwrap().get(c.index) != Some(&blobs[identity[id]]) {
                        return Err("different active root".into());
                    }
                    node
                } else {
                    let (previous, node) = live.remove(&id).ok_or("no live continuation")?;
                    if previous >= depth {
                        return Err("nonincreasing depth".into());
                    }
                    node
                };
                while node.row["censored"] == true
                    && (depth == 152 || node.d.game.turn.turn_number < first + depth)
                {
                    let now = node.d.game.turn.turn_number;
                    node.advance_to(None, 0, Some(u64::from(now)))?;
                    if node.row["censored"] == true && node.d.game.turn.turn_number <= now {
                        return Err("nonadvancing fork".into());
                    }
                }
                if node.row["censored"] != true {
                    return Ok(node.row);
                }
                let view = node.projection_into(c.seat as u8, Some(&mut payloads))?;
                live.insert(id, (depth, node));
                Ok(json!({"turn":view["turn"],"x":view["x"]}))
            })()
            .unwrap_or_else(|error| json!({"error":error}));
            reply.push(json!([id, branch]));
        }
        frame(Value::Array(reply), &payloads)?;
    }
}
