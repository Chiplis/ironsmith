// Compiled separately with the three pinned cantrip-obs source modules.
// No Cantrip dependency is linked into the IronSmith engine or example.
pub mod encode;
pub mod factor;
mod observation;
use factor::{FactoredAnswer, Machine, decompose};
pub use observation::*;
use serde_json::{Value, json};
use std::io::{self, BufRead, Write};

fn number(x: &Value) -> usize {
    x.as_u64().unwrap() as usize
}

fn visible(
    x: &Value,
    owner: u8,
    zone: ZoneObs,
    position: Option<u16>,
    attacking: bool,
) -> ObjectObs {
    // Creature, Land and Sorcery are bits 1, 4 and 6 in Cantrip's vocab.
    let kind = number(&x[0]);
    assert!(matches!(kind, 1 | 4 | 6));
    let forest = kind == 4;
    ObjectObs::Visible(Box::new(VisibleObs {
        place: Place {
            zone,
            player: if zone == ZoneObs::Battlefield {
                0
            } else {
                owner
            },
        },
        position,
        owner,
        controller: owner,
        name: forest.then(|| "Forest".into()),
        chars: CharsObs {
            types: 1 << kind,
            supertypes: forest as u8,
            colors: if forest { 0 } else { 16 },
            subtypes: vec![],
            power: x[2].as_i64().map(|v| v as i32),
            toughness: x[3].as_i64().map(|v| v as i32),
            keywords: 0,
            mana_value: number(&x[1]) as u32,
        },
        face_down: false,
        token: false,
        tapped: x[4].as_bool().unwrap(),
        damage: number(&x[6]) as u32,
        counters: vec![],
        attacking: attacking.then_some(Ref::Player(1 - owner)),
        blocked: false,
        blocking: vec![],
        sick: x[5].as_bool().unwrap(),
        attached: Ref::None,
        spell: None,
    }))
}

fn paths(sample: &Value, forest: u32) -> Vec<Vec<(usize, String)>> {
    let pos = &sample["position"];
    let seat = number(&sample["seat"]) as u8;
    let attack = sample["kind"] == 1;
    let active = if attack { seat } else { 1 - seat };
    let mut objects = vec![];
    let mut players = vec![];
    for owner in 0..2u8 {
        let p = &pos["players"][owner as usize];
        let library = number(&p["library"]) as u16;
        let hand = number(&p["hand"]) as u16;
        players.push(PlayerObs {
            life: p["life"].as_i64().unwrap() as i32,
            poison: 0,
            energy: 0,
            lost: false,
            lands_played: number(&p["lands"]) as u32,
            mulligans: 0,
            pool: [0; 6],
            snow_pool: [0; 6],
            hand,
            library,
            monarch: false,
            speed: None,
            library_known: vec![],
        });
        let hidden = |zone, position| ObjectObs::Hidden {
            place: Place {
                zone,
                player: owner,
            },
            owner,
            position,
            identity: None,
            face_down: false,
        };
        objects.extend((0..library).map(|i| hidden(ZoneObs::Library, Some(i))));
        let visible_hand = p["visible"].as_array().unwrap();
        assert_eq!(
            visible_hand.len(),
            if owner == seat { hand as usize } else { 0 }
        );
        if owner == seat {
            objects.extend(
                visible_hand
                    .iter()
                    .map(|x| visible(x, owner, ZoneObs::Hand, None, false)),
            );
        } else {
            objects.extend((0..hand).map(|_| hidden(ZoneObs::Hand, None)));
        }
        objects.extend(
            p["grave"]
                .as_array()
                .unwrap()
                .iter()
                .enumerate()
                .map(|(i, x)| visible(x, owner, ZoneObs::Graveyard, Some(i as u16), false)),
        );
    }
    let menu = &pos["menu"];
    let index = objects.len();
    let field = pos["field"].as_array().unwrap();
    let r = |x: &Value| {
        let id = number(x);
        assert!(id < field.len());
        Ref::Object((index + id) as u32)
    };
    for (i, x) in field.iter().enumerate() {
        let attacking = !attack && menu["attackers"].as_array().unwrap().contains(&json!(i));
        objects.push(visible(
            &x[1],
            number(&x[0]) as u8,
            ZoneObs::Battlefield,
            None,
            attacking,
        ));
    }
    let pairs = |x: &Value| {
        x.as_array()
            .unwrap()
            .iter()
            .map(|pair| (r(&pair[0]), r(&pair[1])))
            .collect::<Vec<_>>()
    };
    let kind = if attack {
        AskKind::DeclareAttackers {
            eligible: menu["eligible"].as_array().unwrap().iter().map(r).collect(),
            defenders: vec![Ref::Player(1 - seat)],
            requirements: vec![],
            most: 0,
            costs: vec![],
            can_pay: 0,
            max_attackers: vec![u32::MAX],
            barred: vec![],
            sacrifices: vec![],
            groups: vec![],
        }
    } else {
        let attackers: Vec<_> = menu["attackers"]
            .as_array()
            .unwrap()
            .iter()
            .map(r)
            .collect();
        let allowed = pairs(&menu["allowed"]);
        let mut eligible: Vec<_> = allowed.iter().map(|x| x.0).collect();
        eligible.sort_unstable();
        eligible.dedup();
        AskKind::DeclareBlockers {
            eligible,
            min_blockers: vec![1; attackers.len()],
            max_blockers: vec![1; attackers.len()],
            attackers,
            allowed,
            required: vec![],
            most: 0,
            capacities: vec![],
            groups: vec![],
        }
    };
    let ask = Ask {
        may_cancel: false,
        source: Ref::None,
        kind,
    };
    let obs = Observation {
        schema: SCHEMA_VERSION,
        mode: InfoMode::Hidden,
        seat,
        players,
        objects,
        turn: TurnObs {
            number: number(&pos["turn"]) as u32,
            active,
            step: if attack { 5 } else { 6 },
            priority: active,
            starting: 0,
        },
        request: Some(RequestObs {
            player: seat,
            kind: factor::kind_name(&ask.kind),
            candidates: vec![],
            ask: Some(ask.clone()),
        }),
        events: vec![],
        decklist: vec![],
        pools: vec![vec![], vec![]],
        seen: vec![vec![], vec![]],
    };
    let cards = |name: &str| if name == "Forest" { forest } else { 0 };
    menu["plans"]
        .as_array()
        .unwrap()
        .iter()
        .map(|plan| {
            let answer = if attack {
                FactoredAnswer::Attack(
                    plan.as_array()
                        .unwrap()
                        .iter()
                        .map(|x| (r(x), Ref::Player(1 - seat)))
                        .collect(),
                )
            } else {
                FactoredAnswer::Block(pairs(plan))
            };
            let mut machine = Machine::new(&ask, &[]);
            let mut path = vec![];
            for token in decompose(&ask, &[], &answer).expect("plan outside Cantrip mask") {
                let step = machine.step().unwrap();
                let pick = step.tokens.iter().position(|t| *t == token).unwrap();
                let e = encode::encode_machine(&obs, &machine, &cards);
                assert!(!e.cap_hit && e.legal[e.first_option + pick]);
                if step.mask.iter().filter(|&&x| x).count() > 1 {
                    let bytes = encode::to_compact(&e);
                    let mut hex = String::with_capacity(bytes.len() * 2);
                    for byte in bytes {
                        use std::fmt::Write;
                        write!(&mut hex, "{byte:02x}").unwrap();
                    }
                    path.push((pick, hex));
                }
                machine.choose(pick);
            }
            assert!(machine.answer().is_some());
            path
        })
        .collect()
}

fn main() {
    let forest: u32 = std::env::args().nth(1).unwrap().parse().unwrap();
    let mut out = io::BufWriter::new(io::stdout().lock());
    for line in io::stdin().lock().lines() {
        let mut game: Value = serde_json::from_str(&line.unwrap()).unwrap();
        assert_eq!(game["schema"], "ironsmith-combat-menus-v1");
        for sample in game["samples"].as_array_mut().unwrap() {
            let result = paths(sample, forest);
            assert_eq!(result.len(), sample["rows"].as_array().unwrap().len());
            sample.as_object_mut().unwrap().remove("position");
            sample["paths"] = json!(result);
        }
        writeln!(out, "{game}").unwrap();
    }
}
