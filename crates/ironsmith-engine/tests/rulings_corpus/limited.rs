//! Three-round draft state. Each card ID is obtained from the active pack.
//! Submitted picks must go through the engine's validation and pass logic.
use super::*;
use ironsmith::{ColorSet, ConspiracyDraftState as Draft, DraftSelection as Pick, Supertype};

pub(super) fn basic() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Forest")
        .card_types(vec![CardType::Land])
        .supertypes(vec![Supertype::Basic])
        .subtypes(vec![ironsmith::Subtype::Forest])
        .build()
}
pub(super) fn start(first: Vec<CardDefinition>, other: Vec<CardDefinition>) -> Draft {
    let rest = vec![basic()];
    Draft::new(
        vec![A, B],
        vec![
            (A, vec![first, rest.clone(), rest.clone()]),
            (B, vec![other, rest.clone(), rest]),
        ],
    )
    .unwrap()
}
pub(super) fn pick(d: &Draft, p: PlayerId) -> Pick {
    Pick {
        player: p,
        card_ids: vec![d.current_pack_view(p, p)[0].id],
        ..Default::default()
    }
}
pub(super) fn step(d: &mut Draft) {
    let picks = [A, B]
        .into_iter()
        .filter(|&p| !d.current_pack_view(p, p).is_empty())
        .map(|p| pick(d, p))
        .collect();
    d.draft_step(picks).unwrap();
}
fn pool(c: &Case) {
    let limit = c
        .scenario
        .strip_prefix("limit:")
        .map(|n| n.parse::<usize>().unwrap());
    let n = limit
        .map(|x| x + 1)
        .unwrap_or(if c.scenario == "basic" { 1 } else { 5 });
    let mut draft = start(vec![c.def.clone(); n], vec![c.def.clone(); n]);
    for _ in 0..n + 2 {
        step(&mut draft);
    }
    assert!(draft.is_complete());
    let pool = draft.card_pool(A).unwrap();
    assert_eq!(pool.iter().filter(|d| d.name() == c.name).count(), n);
    let deck = |copies| {
        let mut d = vec![c.def.clone(); copies];
        d.resize(40, basic());
        d
    };
    draft
        .validate_deck(A, &deck(0))
        .expect("outside Forest allowed");
    draft
        .validate_deck(A, &deck(limit.unwrap_or(n)))
        .expect("permitted copies in pool");
    assert!(
        draft
            .validate_deck(A, &deck(limit.unwrap_or(n) + 1))
            .is_err(),
        "accepted an extra copy of {}",
        c.name
    );
}
fn note(c: &Case) {
    let mut g = game();
    let mut ids = vec![];
    for colors in ["black, green", "red, blue", "black, green"] {
        let x = g.create_object_from_definition(&c.def, A, Zone::Library);
        assert!(g.record_deck_construction_note(x, "green, green").is_err());
        g.record_deck_construction_note(x, colors).unwrap();
        ids.push(g.move_object_by_effect(x, Zone::Battlefield).unwrap());
    }
    for (i, id) in ids.into_iter().enumerate() {
        let pair = if i == 1 {
            ColorSet::RED.union(ColorSet::BLUE)
        } else {
            ColorSet::BLACK.union(ColorSet::GREEN)
        };
        assert_eq!(g.deck_construction_chosen_colors(id), pair);
        if c.id == 14376 {
            assert_eq!(g.object(id).unwrap().color_identity(), pair);
        }
        if c.id == 14378 {
            assert_eq!(g.current_colors(id), Some(ColorSet::COLORLESS));
        }
    }
}
fn choices(c: &Case) {
    let mut d = start(vec![c.def.clone()], vec![basic()]);
    let mut p = pick(&d, A);
    p.public_notes
        .insert(p.card_ids[0], "red, black, red".into());
    assert!(d.draft_step(vec![p.clone(), pick(&d, B)]).is_err());
    p.public_notes
        .insert(p.card_ids[0], "red, black, green".into());
    d.draft_step(vec![p, pick(&d, B)]).unwrap();
    assert_eq!(
        d.draft_chosen_colors(A, &c.name),
        ColorSet::RED.union(ColorSet::BLACK).union(ColorSet::GREEN)
    );
}
fn exchange(c: &Case) {
    let multi = matches!(c.scenario.as_str(), "extra" | "operative");
    let mut d = start(vec![c.def.clone(); 5], vec![c.def.clone(); 5]);
    step(&mut d);
    if multi {
        step(&mut d);
    }
    let mut p = pick(&d, A);
    let pack = d.current_pack_view(A, A);
    let mine = d.drafted_view(B, A);
    assert!(mine.iter().all(|x| x.face_up));
    p.card_ids = pack
        .iter()
        .take(if multi { 3 } else { 2 })
        .rev()
        .map(|x| x.id)
        .collect();
    if c.scenario != "operative" {
        p.exchange_face_up = Some(mine[0].id);
    }
    d.draft_step(vec![p.clone(), pick(&d, B)])
        .expect("additional picks in one pack");
    let drafted = d.drafted_view(A, A);
    let received = drafted
        .iter()
        .filter(|x| p.card_ids.contains(&x.id))
        .map(|x| x.id)
        .collect::<Vec<_>>();
    assert_eq!(received, p.card_ids);
    if c.scenario != "operative" {
        let passed = d.current_pack_view(B, B);
        assert!(mine.iter().all(|x| passed.iter().any(|v| v.id == x.id)));
    }
}
fn random(c: &Case) {
    // A single remaining card makes the identity of the first random pick
    // deterministic. Run through the next round with both clocks active.
    let second = if c.id == 3108 { basic() } else { c.def.clone() };
    let mut d = Draft::new(
        vec![A, B],
        vec![
            (
                A,
                vec![
                    vec![c.def.clone(), basic()],
                    vec![basic(); 5],
                    vec![basic()],
                ],
            ),
            (
                B,
                vec![vec![basic(), second], vec![basic(); 5], vec![basic()]],
            ),
        ],
    )
    .unwrap();
    step(&mut d);
    assert!(d.drafted_view(B, A)[0].face_up);
    assert!(
        d.current_pack_view(A, A).iter().all(|x| x.name.is_none()),
        "face-up demon exposed cards before random pick"
    );
    step(&mut d);
    if c.id != 3108 {
        let viewed = d.drafted_view(B, A);
        assert!(viewed[1].face_up);
        assert_eq!(viewed[1].name.as_deref(), Some(c.name.as_str()));
        if c.id == 3106 {
            return;
        }
    }
    for _ in 0..2 {
        assert!(d.current_pack_view(A, A).iter().all(|v| v.name.is_none()));
        step(&mut d);
    }
    assert!(!d.drafted_view(B, A)[0].face_up);
    if c.id == 3107 {
        assert!(d.drafted_view(B, A)[1].face_up);
        step(&mut d);
        assert!(!d.drafted_view(B, A)[1].face_up);
    }
    assert!(d.current_pack_view(A, A).iter().all(|x| x.name.is_some()));
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "pool" | "basic" | "limit:7" | "limit:9" => pool(c),
        "copies" | "identity" | "colorless" | "note" => note(c),
        "colors" => choices(c),
        "exchange" | "order" | "extra" | "operative" => exchange(c),
        "random" | "multiple" | "down" => random(c),
        "next" => {
            let mut d = start(vec![c.def.clone()], vec![basic()]);
            step(&mut d);
            assert_eq!(d.round(), 2);
            step(&mut d);
            step(&mut d);
            let mut g = game();
            g.record_conspiracy_draft_choices(&d);
            assert!(g.draft_noted_name_matches(A, &c.name, "Forest"));
        }
        "last" => {
            // Ordinary picks first. The remaining cards should both be routed
            // to the sole Dredger owner, including their own last card.
            let mut d = start(vec![c.def.clone(), basic(), basic()], vec![basic(); 3]);
            step(&mut d);
            let mine = d.current_pack_view(A, A)[1].id;
            let other = d.current_pack_view(B, B)[1].id;
            step(&mut d);
            assert!(
                d.current_pack_view(B, B).is_empty(),
                "Dredger's last card passed to a non-owner"
            );
            for _ in 0..2 {
                if d.round() == 1 {
                    step(&mut d);
                }
            }
            for id in [mine, other] {
                assert!(d.drafted_view(A, A).iter().any(|x| x.id == id));
            }
        }
        "whole" => {
            let mut d = start(vec![c.def.clone(), basic(), basic()], vec![basic(); 3]);
            step(&mut d);
            let mut p = pick(&d, A);
            let cards = d.current_pack_view(A, A);
            p.card_ids = cards.iter().rev().map(|x| x.id).collect();
            d.draft_step(vec![p.clone(), pick(&d, B)])
                .expect("draft both remaining cards");
            assert_eq!(
                d.drafted_view(A, A)[1..]
                    .iter()
                    .map(|x| x.id)
                    .collect::<Vec<_>>(),
                p.card_ids
            );
        }
        _ => unreachable!(),
    }
}
