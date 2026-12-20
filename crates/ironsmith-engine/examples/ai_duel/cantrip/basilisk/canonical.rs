//! Actor-relative mtg-kernel V7 JSON. Reuse the visible graph to avoid
//! reading any additional game information for the state fingerprint.
//! Return None for unsupported records rather than hashing engine IDs.
use super::{Input, Value, json, registry, relative};
const COLORS: [&str; 6] = ["W", "U", "B", "R", "G", "C"];
const PHASES: [&str; 12] = [
    "untap",
    "upkeep",
    "draw",
    "main1",
    "begin_combat",
    "declare_attackers",
    "declare_blockers",
    "combat_damage",
    "end_combat",
    "main2",
    "end",
    "cleanup",
];

fn integer(x: f32, scale: f32) -> i32 {
    (x * scale).round() as i32
}
fn seat(x: &[f32]) -> Option<&'static str> {
    if x[0] != 0. {
        Some("self")
    } else if x[1] != 0. {
        Some("opponent")
    } else {
        None
    }
}
fn status(x: &[f32]) -> Value {
    let dungeon = json!({
        "completed_dungeons": vec![1;integer(x[18], 8.) as usize],
        "dungeon_id": (x[14] != 0.).then(||integer(x[15], 32.)),
        "room_id": (x[16] != 0.).then(||integer(x[17], 32.))
    });
    json!({
        "draws_this_turn": integer(x[12], 8.),
        "drew_from_empty": x[11] != 0.,
        "dungeon": dungeon,
        "has_lost": x[9] != 0.,
        "lands_played_this_turn": integer(x[10], 4.),
        "spells_cast_this_turn": integer(x[13], 8.)
    })
}
fn bits(x: &[f32]) -> u32 {
    x.iter()
        .enumerate()
        .fold(0, |a, (i, &v)| a | (u32::from(v != 0.) << i))
}
fn flags(names: &[&str], x: &[f32]) -> Value {
    Value::Object(
        names
            .iter()
            .zip(x)
            .map(|(&k, &v)| (k.to_owned(), Value::Bool(v != 0.)))
            .collect(),
    )
}
fn public(r: &[f32; 98], card: usize, stable: Value) -> Option<Value> {
    let subtypes = &registry().get(card)?.1;
    if integer(r[62], 16.) != subtypes.len() as i32 || r[26] != 0. || r[37] > 0.125 || r[21] != 0. {
        return None;
    }
    let mut keywords = flags(
        &[
            "flying",
            "reach",
            "haste",
            "vigilance",
            "trample",
            "first_strike",
            "double_strike",
            "deathtouch",
            "menace",
            "defender",
            "lifelink",
            "hexproof",
            "indestructible",
            "protection_from_monocolored",
        ],
        &r[63..],
    );
    keywords["ward_generic"] = json!(integer(r[77], 16.));
    keywords["minimum_blockers"] = json!(integer(r[78], 8.));
    keywords["landwalk_mask"] = json!(bits(&r[79..85]));
    let types = flags(
        &[
            "land",
            "creature",
            "instant",
            "sorcery",
            "artifact",
            "enchantment",
        ],
        &r[46..],
    );
    let pt = |i: usize| (r[47] != 0.).then(|| integer(r[i], 20.));
    let characteristics = json!({
        "base_power": pt(52),
        "base_toughness": pt(53),
        "effective_color_mask": bits(&r[56..62]),
        "effective_keywords": keywords,
        "effective_power": pt(54),
        "effective_subtype_ids": subtypes,
        "effective_toughness": pt(55),
        "type_flags": types
    });
    let counters = json!({
        "lore": integer(r[20], 10.),
        "minus0_minus1": integer(r[18], 10.),
        "minus1_minus1": integer(r[17], 10.),
        "plus1_plus1": integer(r[16], 10.),
        "stun": integer(r[19], 10.)
    });
    let mut uses = vec![];
    if r[37] != 0. {
        uses.push(json!({
            "ability_index": integer(r[39], 16.),
            "ability_kind": if r[40] != 0. { "mana" } else { "activated" },
            "uses": integer(r[38], 16.)
        }));
    }
    let entered = if r[35] != 0. {
        Some("this_turn")
    } else if r[36] != 0. {
        Some("earlier_turn")
    } else {
        None
    };
    if r[43] != 0. {
        return None;
    }
    Some(json!({
        "ability_uses_this_turn": uses,
        "attachments": [],
        "characteristics": characteristics,
        "chosen_color": r[28..34].iter().position(|&v|v != 0.).map(|i|COLORS[i]),
        "counters": counters,
        "damage": integer(r[15], 20.),
        "entered_battlefield_turn": entered,
        "face_index": 0,
        "goaded_by": [],
        "is_token": r[25] != 0.,
        "plotted_turn": null,
        "skip_next_untap": r[42] != 0.,
        "stable": stable,
        "summoning_sick": r[14] != 0.,
        "tapped": r[13] != 0.
    }))
}
fn combat(input: &Input, refs: &[Value]) -> Option<(Value, Value, Value)> {
    let x = &input.state;
    let mut attackers = vec![];
    let mut blocked: Vec<(usize, Vec<&Value>)> = vec![];
    let mut selected = vec![];
    let mut remaining = vec![];
    let mut candidate = None;
    let mut attacker = None;
    let mut accumulated = vec![];
    let mut future: Vec<(&Value, Vec<&Value>)> = vec![];
    let mut last = None;
    for &(ref e, a, b) in &input.edges {
        if e[2] != 0. {
            attackers.push(&refs[a]);
        }
        if e[3] != 0. {
            if blocked.last().is_none_or(|(id, _)| *id != a) {
                blocked.push((a, vec![]));
            }
            blocked.last_mut()?.1.push(&refs[b]);
        }
        if e[8] != 0. {
            match integer(e[15], 64.) {
                21 | 28 => attacker = Some(&refs[a]),
                22 => last = Some(&refs[a]),
                23 => accumulated.push((last.take()?, &refs[a])),
                24 => future.push((&refs[a], vec![])),
                25 => future.last_mut()?.1.push(&refs[a]),
                29 => selected.push(&refs[a]),
                30 => candidate = Some(&refs[a]),
                31 => remaining.push(&refs[a]),
                _ => return None,
            }
        }
    }
    let blockers: Vec<_> = blocked
        .into_iter()
        .map(|(id, bs)| (&refs[id], bs))
        .collect();
    let combat = json!({
        "attacker_to_ordered_blockers": blockers,
        "attackers_declared": x[59] != 0.,
        "blockers_declared": x[60] != 0.,
        "ordered_attackers": attackers
    });
    let private = if x[112] != 0. {
        json!({
            "accumulated": accumulated,
            "current_attacker": attacker?,
            "remaining": future
        })
    } else {
        Value::Null
    };
    let selection = if x[118] != 0. {
        json!({
            "attacker": attacker,
            "candidate_count": integer(x[120], 32.),
            "candidate_index": integer(x[119], 32.),
            "current_candidate": candidate?,
            "remaining_after_current": remaining,
            "selected": selected
        })
    } else {
        Value::Null
    };
    let policy = json!({
        "current_stage": if x[116] != 0. { "attacker_inclusion" } else if x[117] != 0. { "blocker_inclusion" } else { "surface" },
        "private_combat_selection": selection
    });
    Some((combat, private, policy))
}
pub(super) fn bytes(
    input: &Input,
    stack: Vec<Value>,
    cast: Value,
    activation: Value,
) -> Option<Vec<u8>> {
    let x = &input.state;
    // The head and graph are lossy for arbitrary stack programs, pending
    // costs, continuous effects and permissions. Keep those rows neutral.
    if integer(x[63], 32.) != stack.len() as i32
        || x[64..68].iter().any(|&v| v != 0.)
        || x[80] + x[81] + x[82] == 0.
        || x[97] != 0.
        || x[111] != 0.
        || x[113] != 0.
        || x[114] != 0.
    {
        return None;
    }
    let mut zones: [Vec<Value>; 6] = Default::default();
    let mut library: [Vec<Value>; 2] = Default::default();
    let mut hands: [Vec<Value>; 2] = Default::default();
    let mut refs = Vec::with_capacity(input.nodes.len());
    for &(ref row, token, group) in &input.nodes {
        let card = token.checked_sub(1)?;
        let zone = [
            "Library",
            "Hand",
            "Battlefield",
            "Graveyard",
            "Stack",
            "Exile",
            "Command",
        ][row[6..13].iter().position(|&v| v != 0.)?];
        let stable = json!({
            "card_db_id": card,
            "controller": relative(row[4] != 0.),
            "owner": relative(row[1] != 0.),
            "zone": zone
        });
        refs.push(stable.clone());
        match group {
            0 => zones[0].push(json!({"stable":stable})),
            1..=5 => zones[group].push(public(row, card, stable)?),
            6 => {}
            15 | 16 => library[group - 15]
                .push(json!({"card":{"stable":stable},"position":integer(row[97],64.)})),
            17 | 18 => hands[group - 17].push(json!({"stable":stable})),
            _ => return None,
        }
    }
    let (combat, private, policy) = combat(input, &refs)?;
    let engine = json!({
        "current_stage": if x[81] != 0. { "pending_cast" } else if x[82] != 0. { "pending_activation" } else { "priority" },
        "last_mana_ability_activator_since_priority_boundary": seat(&x[77..]),
        "mana_activity_since_priority_boundary": x[76] != 0.,
        "pending_activation": activation,
        "pending_cast": cast,
        "pending_discard": null,
        "pending_effect": null,
        "pending_optional_cost": null,
        "pending_optional_cost_sacrifice": null,
        "pending_spell_copy": null,
        "pending_triggers": [],
        "priority_passes": [x[72] != 0., x[73] != 0.],
        "stack_activity_since_priority_boundary": x[75] != 0.,
        "stack_nonempty": x[74] != 0.
    });
    let surface = json!({
        "combat_priority_rearmed_by_mana_activity": x[106] != 0.,
        "combat_priority_rearmed_by_stack_activity": x[105] != 0.,
        "combat_priority_spent": [x[103] != 0., x[104] != 0.],
        "current_stage": if x[112] != 0. { "declare_blockers_for_attacker" } else { "priority" },
        "madness_cast_reprompt_source": null,
        "mana_activity_since_last_stack_change": x[110] != 0.,
        "mana_activity_since_round_open": x[108] != 0.,
        "private_blockers": private,
        "private_discard": null,
        "private_optional_cost": null,
        "stack_grew_since_round_open": x[107] != 0.,
        "stack_length_changed_since_observed": x[109] != 0.
    });
    let [hand, a, b, c, d, exile] = zones;
    let mana = |start: usize| {
        x[start..start + 6]
            .iter()
            .map(|&v| integer(v, 10.))
            .collect::<Vec<_>>()
    };
    let mut projection = json!({
        "active_player": seat(&x[12..])?,
        "combat": combat,
        "continuous_effects": [],
        "engine_context": engine,
        "exile_play_permissions": [],
        "hand_counts": [integer(x[28], 16.), integer(x[47], 16.)],
        "initiative": seat(&x[18..]),
        "library_counts": [integer(x[29], 64.), integer(x[48], 64.)],
        "life_totals": [integer(x[21], 20.), integer(x[40], 20.)],
        "mana_pools": [mana(22), mana(41)],
        "object_relations": [],
        "phase": PHASES[x[..12].iter().position(|&v|v != 0.)?],
        "player_status": [status(&x[21..]), status(&x[40..])],
        "policy_surface_context": policy,
        "priority_player": seat(&x[15..])?,
        "stack": stack,
        "surface_context": surface
    });
    projection["battlefield"] = Value::Array(vec![Value::Array(a), Value::Array(b)]);
    projection["graveyards"] = Value::Array(vec![Value::Array(c), Value::Array(d)]);
    projection["exile"] = Value::Array(exile);
    let mut root = json!({
        "acting_player": "self",
        "extensions": {
            "decision_local_library": null,
            "finalized_chosen_creature_costs": [],
            "historical_public_sources": [],
            "pending_cast_object_cost": null,
            "pending_chosen_creature_cost": null
        },
        "known_hand_cards": hands,
        "known_library_cards": library
    });
    root["own_hand"] = Value::Array(hand);
    root["projection"] = projection;
    root.sort_all_objects();
    serde_json::to_vec(&root).ok()
}
