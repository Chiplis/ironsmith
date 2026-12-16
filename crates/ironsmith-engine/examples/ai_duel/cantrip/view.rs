//! Convert a seat's view to the pinned cantrip-obs schema. Local object IDs
//! are used only to resolve references within this observation.
use crate::{CardType, GameState, PlayerId, interaction::Lists, port::Item};
use cantrip_obs::{
    factor::{Step, Tok, Token},
    *,
};
use ironsmith::{
    ObjectId,
    game_state::{Phase, Step as S, Target},
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fmt::Write};

fn counts(list: &BTreeMap<String, usize>) -> Vec<Count> {
    list.iter()
        .filter(|(_, n)| **n > 0)
        .map(|(s, &n)| Count {
            name: s.clone(),
            count: n as u16,
        })
        .collect()
}
fn phase(g: &GameState) -> u8 {
    match g.turn.step {
        Some(S::Untap) => 0,
        Some(S::Upkeep) => 1,
        Some(S::Draw) => 2,
        Some(S::BeginCombat) => 4,
        Some(S::DeclareAttackers) => 5,
        Some(S::DeclareBlockers) => 6,
        Some(S::CombatDamage) => 7,
        Some(S::EndCombat) => 8,
        Some(S::End) => 10,
        Some(S::Cleanup) => 11,
        None => {
            if g.turn.phase == Phase::NextMain {
                9
            } else {
                3
            }
        }
    }
}
fn option(kind: u8, source: Ref) -> OptionObs {
    OptionObs {
        kind,
        source,
        index: 0,
        targets_required: 0,
        targets_optional: false,
        target_candidates: vec![],
        color_choices: 0,
        names_nothing: false,
        mana: None,
        restriction: None,
        snow: false,
        pay_snow: false,
        pays_nothing: false,
        granted_by: None,
        paid_by: None,
    }
}
fn request(items: &[Item], ids: &BTreeMap<ObjectId, u32>, seat: u8) -> Option<(AskKind, Step)> {
    use Item::*;
    let mut opts = vec![];
    let mut tokens = vec![];
    let mut refs = vec![];
    let object = |id| ids.get(&id).copied().map(Ref::Object);
    let opponent = Ref::Player(1 - seat);
    let mut attacker = Ref::None;
    for &item in items {
        let token = match item {
            Done => Token::new(Tok::Done),
            Pass => Token::new(Tok::Pass),
            CastVia(id, _) | LandBack(id) => {
                let source = object(id)?;
                let mut op = option(
                    if matches!(item, LandBack(_)) {
                        action::PLAY_LAND
                    } else {
                        action::CAST_SPELL
                    },
                    source,
                );
                op.index = if let CastVia(_, way) = item { way } else { 1 };
                let t = Token::of(Tok::Option, source, Ref::None, opts.len() as u32);
                opts.push(op);
                t
            }
            Activate(id, i) => {
                let source = object(id)?;
                let t = Token::of(Tok::Option, source, Ref::None, opts.len() as u32);
                let mut op = option(action::ACTIVATE_ABILITY, source);
                op.index = i as u8;
                opts.push(op);
                t
            }
            Cast(id) | Land(id) => {
                let source = object(id)?;
                let t = Token::of(Tok::Option, source, Ref::None, opts.len() as u32);
                opts.push(option(
                    if matches!(item, Cast(_)) {
                        action::CAST_SPELL
                    } else {
                        action::PLAY_LAND
                    },
                    source,
                ));
                t
            }
            Card(id) | Target(ironsmith::game_state::Target::Object(id)) => {
                let r = object(id)?;
                refs.push(r);
                Token::of(Tok::Pick, r, Ref::None, 0)
            }
            Target(ironsmith::game_state::Target::Player(p)) => {
                let r = Ref::Player(p.index() as u8);
                refs.push(r);
                Token::of(Tok::Pick, r, Ref::None, 0)
            }
            Number(n) => Token::of(Tok::X, Ref::None, Ref::None, n),
            Mode(n) => Token::of(Tok::Mode, Ref::None, Ref::None, n as u32),
            Yes(v) => Token::new(if v { Tok::Yes } else { Tok::No }),
            Attack(id, go) => {
                attacker = object(id)?;
                Token::of(
                    if go { Tok::Attack } else { Tok::Stay },
                    attacker,
                    if go { opponent } else { Ref::None },
                    0,
                )
            }
            Block(id, target) => {
                attacker = object(id)?;
                if let Some(t) = target {
                    let r = object(t)?;
                    refs.push(r);
                    Token::of(Tok::Block, attacker, r, refs.len() as u32 - 1)
                } else {
                    Token::of(Tok::NoBlock, attacker, Ref::None, 0)
                }
            }
        };
        tokens.push(token);
    }
    let kind = match items[0] {
        Done => return None,
        Pass | Cast(_) | Land(_) | Activate(..) | CastVia(..) | LandBack(_) => {
            AskKind::Priority { options: opts }
        }
        Card(_) => AskKind::ChooseCards {
            purpose: String::new(),
            cards: refs.clone(),
            eligible: refs,
            count: 1,
            up_to: false,
            total: None,
        },
        Target(_) => AskKind::ChooseTarget {
            purpose: String::new(),
            candidates: refs,
            optional: false,
            least: 1,
            count: 1,
            any_number: false,
            slot_player: None,
            total: None,
        },
        Mode(_) => AskKind::ChooseModes {
            labels: vec![],
            eligible: tokens.iter().map(|t| t.n as u8).collect(),
            count: 1,
            at_most: 1,
            affordable: vec![],
            additional_cost: false,
            repeat: false,
            pawprints: vec![],
        },
        Yes(_) => AskKind::May {
            purpose: String::new(),
            verb: String::new(),
        },
        Number(least) => AskKind::ChooseNumber {
            least,
            most: tokens.last()?.n,
        },
        Attack(..) => AskKind::DeclareAttackers {
            eligible: vec![attacker],
            defenders: vec![opponent],
            requirements: vec![],
            most: 0,
            costs: vec![],
            can_pay: 0,
            max_attackers: vec![u32::MAX],
            barred: vec![],
            sacrifices: vec![],
            groups: vec![],
        },
        Block(..) => AskKind::DeclareBlockers {
            eligible: vec![attacker],
            allowed: refs.iter().map(|&r| (attacker, r)).collect(),
            min_blockers: vec![1; refs.len()],
            max_blockers: vec![1; refs.len()],
            attackers: refs,
            required: vec![],
            most: 0,
            capacities: vec![],
            groups: vec![],
        },
    };
    Some((
        kind,
        Step {
            mask: vec![true; tokens.len()],
            tokens,
        },
    ))
}

pub fn encode(
    g: &GameState,
    l: &Lists,
    p: PlayerId,
    src: Option<ObjectId>,
    items: &[Item],
    names: &BTreeMap<String, u32>,
    labels: bool,
    details: Option<[u8; 2]>,
    sequence: Option<crate::port::Sequence<'_>>,
    full: bool,
) -> Option<Value> {
    encode_into(
        g, l, p, src, items, names, labels, details, sequence, full, None,
    )
}

/// The training collector owns a binary payload arena. Serving keeps
/// the original JSON encoding and does not share this buffer.
pub fn encode_into(
    g: &GameState,
    l: &Lists,
    p: PlayerId,
    src: Option<ObjectId>,
    items: &[Item],
    names: &BTreeMap<String, u32>,
    labels: bool,
    details: Option<[u8; 2]>,
    sequence: Option<crate::port::Sequence<'_>>,
    full: bool,
    blobs: Option<&mut Vec<Vec<u8>>>,
) -> Option<Value> {
    let seat = p.index() as u8;
    if g.players.len() != 2
        || g.battlefield
            .iter()
            .chain(&g.exile)
            .any(|&id| g.is_face_down(id))
    {
        return None;
    }
    let mut objects = vec![];
    let mut ids = BTreeMap::new();
    let mut players = vec![];
    let mut pools = vec![vec![], vec![]];
    let mut seen = vec![vec![], vec![]];
    let mut public = vec![];
    for (i, u) in g.players.iter().enumerate() {
        let j = i as u8;
        let m = &u.mana_pool;
        players.push(PlayerObs {
            life: u.life,
            poison: u.poison_counters,
            energy: u.energy_counters,
            lost: false,
            lands_played: u.lands_played_this_turn as u32,
            mulligans: details.unwrap_or_default()[i],
            pool: [m.white, m.blue, m.black, m.red, m.green, m.colorless].map(|v| v as u32),
            snow_pool: [0; 6],
            hand: u.hand.len() as u16,
            library: u.library.len() as u16,
            monarch: details.is_some() && g.monarch() == Some(u.id),
            speed: details.and(u.speed),
            library_known: vec![],
        });
        let mut unseen = l.unseen(g, i);
        let known = if details.is_some() {
            g.known_library_positions(p, u.id)
        } else {
            Default::default()
        };
        if full {
            let mut grouped: Vec<_> = known
                .iter()
                .filter_map(|(id, (lo, hi))| {
                    if lo == hi {
                        None
                    } else {
                        g.object(*id).map(|x| x.name.to_string())
                    }
                })
                .collect();
            grouped.sort();
            for name in &grouped {
                if let Some(qty) = unseen.get_mut(name) {
                    *qty = qty.saturating_sub(1)
                }
            }
            players[i].library_known = grouped;
        }
        let revealed: Vec<_> = if details.is_some() {
            g.individually_revealed_hand_cards(u.id).collect()
        } else {
            vec![]
        };
        let show = j == seat || g.hand_revealed_by_effect(u.id);
        for (zone, z) in [
            (ZoneObs::Hand, u.hand.as_slice()),
            (ZoneObs::Library, u.library.as_slice()),
            (ZoneObs::Graveyard, u.graveyard.as_slice()),
        ] {
            for (n, &id) in z.iter().enumerate() {
                let place = Place { zone, player: j };
                let pos = (zone != ZoneObs::Hand).then_some(n as u16);
                if zone == ZoneObs::Library || (zone == ZoneObs::Hand && !show) {
                    let visible = details.is_some()
                        && (g.is_publicly_revealed_hidden_card(id)
                            || (zone == ZoneObs::Hand && revealed.contains(&id))
                            || known.get(&id).is_some_and(|(lo, hi)| lo == hi));
                    let identity = if visible {
                        Some(g.object(id)?.name.to_string())
                    } else {
                        None
                    };
                    if let Some(name) = &identity
                        && let Some(n) = unseen.get_mut(name)
                    {
                        *n = n.saturating_sub(1)
                    }
                    objects.push(ObjectObs::Hidden {
                        place,
                        owner: j,
                        position: pos,
                        identity,
                        face_down: false,
                    });
                } else {
                    if zone == ZoneObs::Hand {
                        if let Some(n) = unseen.get_mut(g.object(id)?.name.as_str()) {
                            *n = n.saturating_sub(1)
                        }
                    }
                    public.push((id, place, pos))
                }
            }
        }
        if j != seat {
            pools[i] = counts(&unseen)
        }
        for (name, &n) in &l.starting()[i] {
            let k = n.saturating_sub(unseen.get(name).copied().unwrap_or(0));
            if k > 0 {
                seen[i].push(Count {
                    name: name.clone(),
                    count: k as u16,
                })
            }
        }
    }
    for (zone, z) in [
        (ZoneObs::Battlefield, &g.battlefield),
        (ZoneObs::Exile, &g.exile),
        (ZoneObs::Command, &g.command_zone),
    ] {
        for &id in z {
            public.push((id, Place { zone, player: 0 }, None))
        }
    }
    for (n, t) in g.stack.iter().enumerate() {
        public.push((
            t.object_id,
            Place {
                zone: ZoneObs::Stack,
                player: 0,
            },
            Some(n as u16),
        ))
    }
    for (n, (id, _, _)) in public.iter().enumerate() {
        ids.entry(*id).or_insert((objects.len() + n) as u32);
    }
    let pointer = |id: &ObjectId| ids.get(id).map(|&n| Ref::Object(n)).unwrap_or(Ref::None);
    for (id, place, position) in public {
        let o = g.object(id)?;
        let owner = o.owner.index() as u8;
        let controller = g.controller_of(o).index() as u8;
        let mut types = 0;
        for (i, t) in [
            CardType::Artifact,
            CardType::Creature,
            CardType::Enchantment,
            CardType::Instant,
            CardType::Land,
            CardType::Planeswalker,
            CardType::Sorcery,
            CardType::Battle,
        ]
        .iter()
        .enumerate()
        {
            if o.card_types.contains(t) {
                types |= 1 << i
            }
        }
        let colors = ironsmith::Color::ALL
            .iter()
            .enumerate()
            .fold(0, |acc, (i, &v)| {
                acc | ((o.colors().contains(v) as u8) << i)
            });
        let field = place.zone == ZoneObs::Battlefield;
        let chars = CharsObs {
            types,
            supertypes: if full {
                use ironsmith_core::Supertype as S;
                [S::Basic, S::Legendary, S::Snow, S::World]
                    .into_iter()
                    .enumerate()
                    .fold(0, |bits, (i, t)| bits | ((o.has_supertype(t) as u8) << i))
            } else {
                0
            },
            colors,
            subtypes: vec![],
            power: if field {
                g.calculated_power(id)
            } else {
                o.power()
            },
            toughness: if field {
                g.calculated_toughness(id)
            } else {
                o.toughness()
            },
            keywords: {
                use ironsmith_core::StaticAbilityId as K;
                [
                    K::Flying,
                    K::Haste,
                    K::Vigilance,
                    K::Trample,
                    K::FirstStrike,
                    K::DoubleStrike,
                    K::Deathtouch,
                    K::Lifelink,
                    K::Reach,
                    K::Defender,
                    K::Flash,
                    K::Hexproof,
                    K::Indestructible,
                    K::Menace,
                    K::Infect,
                    K::Shadow,
                    K::Shroud,
                ]
                .into_iter()
                .enumerate()
                .fold(0, |v, (i, k)| {
                    v | ((o.has_static_ability_id(k) as u128) << i)
                })
            },
            mana_value: o.mana_cost.as_ref().map_or(0, |c| c.mana_value() as u32),
        };
        let spell = if place.zone == ZoneObs::Stack {
            let t = &g.stack[position? as usize];
            Some(SpellObs {
                controller: t.controller.index() as u8,
                targets: t
                    .targets
                    .iter()
                    .map(|v| match v {
                        Target::Player(p) => Ref::Player(p.index() as u8),
                        Target::Object(id) => pointer(id),
                    })
                    .collect(),
                x: if details.is_some() {
                    t.x_value.unwrap_or(0)
                } else {
                    0
                },
            })
        } else {
            None
        };
        let attacking = g
            .combat
            .as_ref()
            .is_some_and(|c| c.attackers.iter().any(|z| z.creature == id))
            .then_some(Ref::Player(1 - controller));
        objects.push(ObjectObs::Visible(Box::new(VisibleObs {
            place,
            position,
            owner,
            controller,
            name: Some(o.name.to_string()),
            chars,
            face_down: false,
            token: o.token_creation_method.is_some(),
            tapped: g.is_tapped(id),
            damage: g.damage_on(id) as u32,
            counters: {
                use ironsmith::object::CounterType as C;
                [
                    (0, C::PlusOnePlusOne),
                    (1, C::MinusOneMinusOne),
                    (2, C::Loyalty),
                    (5, C::Stun),
                    (6, C::Charge),
                    (22, C::Shield),
                ]
                .into_iter()
                .filter_map(|(i, k)| o.counters.get(&k).map(|&v| (i, v as i32)))
                .collect()
            },
            attacking,
            blocked: g
                .combat
                .as_ref()
                .is_some_and(|c| c.blocked_attackers.contains(&id)),
            blocking: g
                .combat
                .iter()
                .flat_map(|c| c.blockers.iter())
                .filter(|(_, v)| v.contains(&id))
                .map(|(id, _)| pointer(id))
                .collect(),
            sick: field && g.is_summoning_sick(id),
            attached: o
                .attached_to
                .and_then(|v| v.object_id())
                .as_ref()
                .map(pointer)
                .unwrap_or(Ref::None),
            spell,
        })));
    }
    let (mut kind, step) = request(items, &ids, seat)?;
    let mut chosen = vec![];
    if let Some(seq) = sequence {
        let (whole, all) = request(seq.offered, &ids, seat)?;
        kind = whole;
        match &mut kind {
            AskKind::ChooseCards { count, up_to, .. } => {
                *count = seq.max as u32;
                *up_to = seq.min == 0
            }
            AskKind::ChooseTarget {
                optional,
                least,
                count,
                ..
            } => {
                *optional = seq.min == 0;
                *least = seq.min as u32;
                *count = seq.max as u32
            }
            AskKind::ChooseModes { count, at_most, .. } => {
                *count = seq.min as u8;
                *at_most = seq.max as u8
            }
            _ => return None,
        }
        for x in seq.prior {
            chosen.push(all.tokens[seq.offered.iter().position(|v| v == x)?].clone());
        }
    }
    let tag = factor::kind_name(&kind);
    let request = Some(RequestObs {
        player: seat,
        kind: tag.clone(),
        candidates: vec![],
        ask: Some(Ask {
            may_cancel: false,
            source: src.as_ref().map(pointer).unwrap_or(Ref::None),
            kind,
        }),
    });
    // Keep IronSmith choice indices stable. Use the upstream factor program when
    // both engines offer the same sub-step, even when the order differs.
    let mut native_step = false;
    let mut step = step;
    if details.is_some()
        && !matches!(items[0], Item::Number(_))
        && (full || !matches!(items[0], Item::Attack(..) | Item::Block(..)))
    {
        let mut machine = factor::Machine::new(request.as_ref()?.ask.as_ref()?, &[]);
        let follows = chosen.iter().all(|t| machine.choose_token(t.clone()));
        if follows && let Some(proposed) = machine.step() {
            let mapped: Option<Vec<_>> = step
                .tokens
                .iter()
                .map(|t| {
                    proposed
                        .legal()
                        .find(|&i| proposed.tokens[i] == *t)
                        .map(|i| proposed.tokens[i].clone())
                })
                .collect();
            if let Some(tokens) = mapped
                && tokens.len() == proposed.legal().count()
            {
                native_step = true;
                step.tokens = tokens;
            }
        }
    }
    let obs = Observation {
        schema: SCHEMA_VERSION,
        mode: InfoMode::Decklist,
        seat,
        turn: TurnObs {
            number: g.turn.turn_number,
            active: g.turn.active_player.index() as u8,
            priority: seat,
            step: phase(g),
            starting: 0,
        },
        players,
        objects,
        events: if details.is_some() {
            history(g, &ids)
        } else {
            vec![]
        },
        request,
        decklist: counts(&l.starting()[p.index()]),
        pools,
        seen,
    };
    let e = encode::encode(&obs, &step, &chosen, &[], &|s: &str| {
        names.get(s).copied().unwrap_or(0)
    });
    if e.cap_hit
        || e.options != items.len()
        || e.legal.iter().filter(|&&x| x).count() != items.len()
    {
        return None;
    }
    let raw = encode::to_compact(&e);
    let payload = if let Some(arena) = blobs {
        let index = arena.len();
        arena.push(raw);
        json!(index)
    } else {
        let mut payload = String::with_capacity(2 * raw.len());
        for byte in raw {
            write!(&mut payload, "{byte:02x}").unwrap()
        }
        Value::String(payload)
    };
    let mut row = json!({"x":payload,"actor":seat,"turn":g.turn.turn_number,"ask":tag,"life":[g.players[0].life,g.players[1].life]});
    // These are training targets only. Never put them on the inference wire.
    if details.is_some() {
        if sequence.is_some() {
            row["sequence"] = json!(chosen.len());
        }
        if items
            .iter()
            .any(|x| matches!(x, Item::CastVia(..) | Item::LandBack(..)))
        {
            row["alternative"] = json!(true);
        }
        row["events"] = json!(obs.events.len());
        row["factored"] = json!(native_step);
        row["activations"] = json!(
            items
                .iter()
                .filter(|x| matches!(x, Item::Activate(..)))
                .count()
        );
    }
    if labels {
        let hand = &g.players[1 - p.index()].hand;
        let truths = e
            .origin
            .iter()
            .enumerate()
            .filter_map(|(i, v)| match v {
                encode::Origin::PoolCard { player, name } if *player != seat => Some((
                    i,
                    hand.iter()
                        .any(|&id| g.object(id).is_some_and(|o| o.name == *name)),
                )),
                _ => None,
            })
            .collect::<Vec<_>>();
        row["truth"] = json!(truths)
    }
    Some(row)
}

// Only public event families. Resolve references through visible objects, never hidden IDs.
// Discriminants follow cantrip-api/src/event.rs at the same revision as the encoder.
fn history(g: &GameState, ids: &BTreeMap<ObjectId, u32>) -> Vec<EventObs> {
    use ironsmith::events::{
        DamageEvent, EventKind as K, LifeGainEvent, LifeLossEvent, ZoneChangeEvent,
    };
    use ironsmith::zone::Zone;
    let mut recent = Vec::new();
    for (ago, h) in [
        (0, &g.turn_store.turn_history),
        (1, &g.turn_store.previous_turn_history),
    ] {
        for rec in h.event_records.iter().rev() {
            let e = &rec.event;
            let kind = match e.kind() {
                K::SpellCast => 0,
                K::BecomesTargeted => 1,
                K::ZoneChange => 2,
                K::Damage => 3,
                K::BeginningOfUpkeep
                | K::BeginningOfDrawStep
                | K::BeginningOfCombat
                | K::BeginningOfEndStep
                | K::BeginningOfPrecombatMainPhase
                | K::BeginningOfPostcombatMainPhase => 4,
                K::CardDiscarded => 5,
                K::CreatureAttacked => 7,
                K::SearchLibrary => 9,
                K::CardsDrawn => 10,
                K::PlayerAttackDeclaration => 11,
                K::CreatureAttackedAndUnblocked => 12,
                K::CounterPlaced => 14,
                K::Transformed => 15,
                K::LifeGain | K::LifeLoss => 16,
                K::CardRevealed => 17,
                K::SpellCountered => 18,
                K::AbilityActivated => 19,
                K::AbilityTriggered => 22,
                K::CreatureBlocked => 24,
                K::SpellCopied => 25,
                K::MonarchChanged => 26,
                K::CoinFlipped => 27,
                K::DieRolled => 28,
                K::PermanentTapped => 29,
                K::ObjectBecameUnattached => 30,
                K::TurnedFaceUp => 43,
                K::DamagePrevented => 44,
                K::ManaSpent => 46,
                K::ObjectBecameAttached => 48,
                K::LandPlayed => 49,
                K::ShuffleLibrary => 54,
                K::PermanentPhasedOut => 56,
                K::ControlChanged => 61,
                K::EnterBattlefield => 62,
                K::PermanentUntapped => 64,
                _ => continue,
            };
            let player = e
                .player()
                .or_else(|| e.controller())
                .map(|p| p.index() as u8);
            let mut objects = vec![];
            for id in [e.object_id(), e.source_object()].into_iter().flatten() {
                if let Some(&idx) = ids.get(&id)
                    && !objects.contains(&Ref::Object(idx))
                {
                    objects.push(Ref::Object(idx))
                }
            }
            let place = |z| -> Option<Place> {
                let zone = match z {
                    Zone::Hand => ZoneObs::Hand,
                    Zone::Library => ZoneObs::Library,
                    Zone::Graveyard => ZoneObs::Graveyard,
                    Zone::Stack => ZoneObs::Stack,
                    Zone::Battlefield => ZoneObs::Battlefield,
                    Zone::Command => ZoneObs::Command,
                    Zone::Exile => ZoneObs::Exile,
                    _ => return None,
                };
                Some(Place {
                    zone,
                    player: player.unwrap_or(0),
                })
            };
            let mut from = None;
            let mut to = None;
            if let Some(z) = e.downcast::<ZoneChangeEvent>() {
                if matches!(z.from, Zone::Hand | Zone::Library)
                    && matches!(z.to, Zone::Hand | Zone::Library)
                {
                    continue;
                }
                from = place(z.from);
                to = place(z.to);
            }
            let amount = if let Some(x) = e.downcast::<DamageEvent>() {
                x.amount as i32
            } else if let Some(x) = e.downcast::<LifeGainEvent>() {
                x.amount as i32
            } else if let Some(x) = e.downcast::<LifeLossEvent>() {
                -(x.amount as i32)
            } else {
                0
            };
            recent.push(EventObs {
                turn: g.turn.turn_number.saturating_sub(ago),
                kind,
                player,
                objects,
                from,
                to,
                amount,
            });
            if recent.len() >= encode::MAX_EVENTS {
                break;
            }
        }
        if recent.len() >= encode::MAX_EVENTS {
            break;
        }
    }
    recent.reverse();
    recent
}
