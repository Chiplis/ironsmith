//! Play to a draft decision using the real card. Where ConspiracyDraftState
//! has no input for an action, stop at the unsupported step.
//! Never infer a successful trade, reveal or removal from the printed rule.
use super::limited::{basic, pick, start, step};
use super::*;
use ironsmith::{AbilityKind, ConspiracyDraftState as Draft, DraftSelection, DraftStepActions};
use ironsmith_core::DraftAction::*;
fn named(name: &str) -> CardDefinition {
    subject(&json!({"route":name.to_ascii_lowercase().replace(' ',"-"),"faces":[name]})).remove(0)
}
fn tracker(c: &Case) {
    let third = PlayerId(2);
    let packs = |first: Vec<CardDefinition>| vec![first, vec![basic()], vec![basic()]];
    let mut d = Draft::new(
        vec![A, B, third],
        vec![
            (A, packs(vec![basic(); 2])),
            (B, packs(vec![basic(); 2])),
            (third, packs(vec![basic(), c.def.clone()])),
        ],
    )
    .unwrap();
    for _ in 0..4 {
        let all = [A, B, third].map(|p| pick(&d, p));
        d.draft_step(all.to_vec()).unwrap();
    }
    assert!(d.is_complete());
    let mut g = game();
    g.record_conspiracy_draft_choices(&d);
    assert_eq!(g.draft_noted_players(A, &c.name), &[third]);
    assert!(g.player(third).is_none());
    let card = d
        .card_pool(A)
        .unwrap()
        .into_iter()
        .find(|x| x.name() == c.name)
        .unwrap();
    let id = g.create_object_from_definition(&card, A, Zone::Battlefield);
    g.remove_summoning_sickness(id);
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(ironsmith::Step::DeclareAttackers);
    assert!(super::myriad::attacks(&g, &[(id, B)]));
}
fn finish(d: &mut Draft) {
    for _ in 0..16 {
        if d.is_complete() {
            return;
        }
        step(d);
    }
    panic!("draft did not finish");
}

fn spy(c: &Case) {
    if c.id == 12199 {
        let mut d = start(
            vec![named("Cogwork Librarian"), basic(), basic()],
            vec![basic(), c.def.clone(), named("Lightning Bolt"), basic()],
        );
        step(&mut d);
        let librarian = d.drafted_view(A, A)[0].id;
        let pack = d.current_pack_view(A, A);
        let source = pack[0].id;
        let mut control = d.clone();
        step(&mut control);
        step(&mut control);
        assert_eq!(control.look_at_next_pick(A, source), Some("Lightning Bolt"));
        let mut two = pick(&d, A);
        two.exchange_face_up = Some(librarian);
        two.card_ids.push(pack[1].id);
        d.draft_step(vec![two, pick(&d, B)]).unwrap();
        assert_eq!(
            d.drafted_view(A, A)
                .iter()
                .map(|v| v.id)
                .collect::<Vec<_>>(),
            [source, pack[1].id]
        );
        assert!(d.current_pack_view(B, B).iter().any(|v| v.id == librarian));
        assert_eq!(d.look_at_next_pick(A, source), None);
        step(&mut d);
        assert!(d.drafted_view(B, B).iter().any(|v| v.id == pack[2].id));
        assert_eq!(
            d.look_at_next_pick(A, source),
            None,
            "self-pick consumed the look"
        );
        return;
    }
    assert_eq!(c.id, 12200);
    let mut d = start(
        vec![c.def.clone(), basic(), named("Lightning Bolt")],
        vec![named("Cogwork Grinder"), basic()],
    );
    step(&mut d);
    let spy = d.drafted_view(A, A)[0].id;
    let grinder = d.drafted_view(B, B)[0].id;
    let pack = d.current_pack_view(B, B);
    let target = pack[1].id;
    let mut remove = pick(&d, B);
    remove.card_ids = vec![target];
    let picks = vec![pick(&d, A), remove];
    let mut actions = DraftStepActions::default();
    actions.remove_face_down.insert((B, target), spy);
    assert!(
        d.draft_step_with_actions(picks.clone(), actions.clone())
            .is_err()
    );
    assert_eq!(d.current_pack_view(B, B), pack);
    assert_eq!(d.look_at_next_pick(A, spy), None);
    actions.remove_face_down.insert((B, target), grinder);
    d.draft_step_with_actions(picks, actions).unwrap();
    assert_eq!(d.look_at_next_pick(A, spy), Some("Lightning Bolt"));
    assert_eq!(d.look_at_next_pick(B, spy), None);
    assert_eq!(d.revealed_pick(spy), None);
    assert_eq!(d.drafted_view(B, B).len(), 1);
    finish(&mut d);
    for player in [A, B] {
        assert!(
            d.card_pool(player)
                .unwrap()
                .iter()
                .all(|x| x.name() != "Lightning Bolt")
        );
    }
    let mut g = game();
    g.record_conspiracy_draft_choices(&d);
    assert_eq!(g.draft_removed_card_count(B, "Cogwork Grinder"), 1);
    assert_eq!(g.draft_removed_card_count(A, "Cogwork Grinder"), 0);
}

fn supply(source: u64, cards: Vec<CardDefinition>) -> DraftStepActions {
    let mut actions = DraftStepActions::default();
    actions.additional_boosters.insert((A, source), cards);
    actions
}

fn booster(c: &Case) {
    if c.id == 39599 {
        let mut d = start(
            vec![named("Agent of Acquisitions"), basic(), basic()],
            vec![basic(), c.def.clone(), named("Lightning Bolt")],
        );
        step(&mut d);
        let mut all = pick(&d, A);
        let pack = d.current_pack_view(A, A);
        all.card_ids.push(pack[1].id);
        d.draft_step_with_actions(
            vec![all, pick(&d, B)],
            supply(pack[0].id, vec![named("Island"), named("Mountain")]),
        )
        .unwrap();
        let pile = d.drafted_view(A, A);
        assert!(!pile[0].face_up);
        assert_eq!([pile[1].id, pile[2].id], [pack[0].id, pack[1].id]);
        let extra = d.inspect_opened_pack(A);
        assert_eq!(extra[0].name.as_deref(), Some("Island"));
        assert_eq!(extra[1].name.as_deref(), Some("Mountain"));
        assert!(d.current_pack_view(A, A).is_empty());
        let illegal = DraftSelection {
            player: A,
            card_ids: vec![extra[0].id],
            ..Default::default()
        };
        assert!(d.draft_step(vec![illegal]).is_err());
        assert_eq!(d.inspect_opened_pack(A), extra);
        step(&mut d);
        assert_eq!(d.current_pack_view(B, B), extra);
        assert!(d.inspect_opened_pack(A).is_empty());
        finish(&mut d);
        for card in extra {
            assert!(d.drafted_view(B, B).iter().any(|v| v.id == card.id));
            assert!(!d.drafted_view(A, A).iter().any(|v| v.id == card.id));
        }
        // If both seats use the Agent, no one may take the added pack.
        let agent = named("Agent of Acquisitions");
        let mut d = start(
            vec![agent.clone(), basic(), basic()],
            vec![agent, c.def.clone(), basic()],
        );
        step(&mut d);
        let both = [A, B].map(|player| DraftSelection {
            player,
            card_ids: d
                .current_pack_view(player, player)
                .iter()
                .map(|v| v.id)
                .collect(),
            ..Default::default()
        });
        let source = both[0].card_ids[0];
        d.draft_step_with_actions(both.to_vec(), supply(source, vec![named("Mountain")]))
            .unwrap();
        assert_eq!(
            d.inspect_opened_pack(A)[0].name.as_deref(),
            Some("Mountain")
        );
        step(&mut d);
        assert_eq!(d.round(), 2);
        finish(&mut d);
        for player in [A, B] {
            assert_eq!(d.card_pool(player).unwrap().len(), 5);
            assert!(
                d.card_pool(player)
                    .unwrap()
                    .iter()
                    .all(|card| card.name() != "Mountain")
            );
        }
        return;
    }
    if c.id == 39601 {
        return booster_order(c);
    }
    let mut d = start(vec![c.def.clone(), basic()], vec![basic(), basic()]);
    let picks = vec![pick(&d, A), pick(&d, B)];
    let source = picks[0].card_ids[0];
    if c.id == 39600 {
        let mut decline = d.clone();
        finish(&mut decline);
        assert_eq!(decline.card_pool(A).unwrap().len(), 4);
        assert!(
            d.draft_step_with_actions(picks.clone(), supply(source, vec![]))
                .is_err()
        );
        assert!(
            d.draft_step_with_actions(picks.clone(), supply(picks[1].card_ids[0], vec![basic()]))
                .is_err()
        );
        assert_eq!(pick(&d, A).card_ids, vec![source]);
        d.draft_step_with_actions(picks, supply(source, vec![named("Lightning Bolt")]))
            .unwrap();
        assert_eq!(
            d.current_pack_view(A, A)[0].name.as_deref(),
            Some("Lightning Bolt")
        );
        finish(&mut d);
        assert_eq!(
            d.card_pool(A)
                .unwrap()
                .iter()
                .filter(|x| x.name() == "Lightning Bolt")
                .count(),
            1
        );
    } else {
        assert_eq!(c.id, 39598);
        d.draft_step_with_actions(picks, supply(source, vec![basic()]))
            .unwrap();
        finish(&mut d);
        assert_eq!(d.card_pool(A).unwrap().len(), 5);
        assert_eq!(d.card_pool(B).unwrap().len(), 4);
    }
}

fn booster_order(c: &Case) {
    let third = PlayerId(2);
    for (round, forward, backward) in [(1, B, third), (2, third, B)] {
        let seats = [A, B, third];
        let packs = seats
            .into_iter()
            .map(|p| {
                let mut rounds = vec![vec![basic()]; 3];
                rounds[round - 1] = vec![if p == A { c.def.clone() } else { basic() }, basic()];
                (p, rounds)
            })
            .collect();
        let mut d = Draft::new(seats.to_vec(), packs).unwrap();
        let choose = |d: &Draft| {
            seats
                .into_iter()
                .filter(|&p| !d.current_pack_view(p, p).is_empty())
                .map(|p| pick(d, p))
                .collect::<Vec<_>>()
        };
        if round == 2 {
            d.draft_step(choose(&d)).unwrap();
        }
        let original = d.current_pack_view(A, A);
        let incoming = d.current_pack_view(backward, backward);
        d.draft_step_with_actions(choose(&d), supply(original[0].id, vec![basic(); 5]))
            .unwrap();
        assert_eq!(d.current_pack_view(forward, forward), original[1..]);
        let extra = d.current_pack_view(A, A);
        assert_eq!(extra.len(), 5);
        assert!(
            d.current_pack_view(forward, A)
                .iter()
                .all(|v| v.name.is_none())
        );
        d.draft_step(choose(&d)).unwrap();
        assert_eq!(d.current_pack_view(A, A), incoming[1..]);
        assert_eq!(d.current_pack_view(forward, forward), extra[1..]);
        d.draft_step(choose(&d)).unwrap();
        assert_eq!(d.round() as usize, round);
        assert_eq!(d.current_pack_view(backward, backward), extra[2..]);
        assert!(d.current_pack_view(A, A).is_empty());
        assert!(d.current_pack_view(forward, forward).is_empty());
        for _ in 0..5 {
            if !d.is_complete() {
                d.draft_step(choose(&d)).unwrap();
            }
        }
        assert!(d.is_complete());
        assert_eq!(
            seats
                .into_iter()
                .map(|p| d.card_pool(p).unwrap().len())
                .sum::<usize>(),
            17
        );
    }
}

fn guess(c: &Case) {
    for (early, name, correct) in [(true, "Forest", 0), (false, "Lightning Bolt", 1)] {
        let mut d = start(
            vec![c.def.clone(), basic(), named("Lightning Bolt")],
            vec![basic()],
        );
        let source = pick(&d, A).card_ids[0];
        let mut actions = DraftStepActions::default();
        actions.guesses.insert((A, source), name.to_owned());
        let first = vec![pick(&d, A), pick(&d, B)];
        if early {
            d.draft_step_with_actions(first, actions.clone()).unwrap();
        } else {
            d.draft_step(first).unwrap();
        }
        assert_eq!(d.revealed_pick(source), None);
        let mut sealed = pick(&d, B);
        sealed.card_ids = vec![d.current_pack_view(B, B)[1].id];
        assert!(d.current_pack_view(A, B).iter().all(|v| v.name.is_none()));
        if early {
            actions.guesses.insert((A, source), "Lightning Bolt".into());
            assert!(
                d.draft_step_with_actions(vec![sealed.clone()], actions)
                    .is_err()
            );
            assert_eq!(d.revealed_pick(source), None);
            d.draft_step(vec![sealed]).unwrap();
        } else {
            assert!(d.draft_step(vec![sealed.clone()]).is_err());
            assert_eq!(d.revealed_pick(source), None);
            assert_eq!(d.drafted_view(A, B).len(), 1);
            d.draft_step_with_actions(vec![sealed], actions).unwrap();
        }
        assert_eq!(d.revealed_pick(source), Some((name, "Lightning Bolt")));
        finish(&mut d);
        let mut g = game();
        g.record_conspiracy_draft_choices(&d);
        g.record_conspiracy_draft_choices(&d);
        assert_eq!(g.draft_correct_guess_count(A, &c.name), correct);
        assert_eq!(g.draft_correct_guess_count(B, &c.name), 0);
    }
}

pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "spy" => return spy(c),
        "booster" => return booster(c),
        "guess" => return guess(c),
        _ => {}
    }
    if c.scenario == "absent" {
        return tracker(c);
    }
    let action = match c.name.as_str() {
        "Animus of Predation" => RemoveDraftedCardFaceUp,
        "Canal Dredger" => ReceiveLastCards,
        "Cogwork Grinder" => RemoveDraftedCardFaceDown,
        "Deal Broker" => PostDraftTradeOffer,
        "Illusionary Informant" => LookAtNextCardDraftedByChosenPlayer,
        "Spire Phantasm" => GuessNextDraftedCardName,
        "Whispergear Sneak" => LookAtUnwatchedBoosterPack,
        _ => unreachable!(),
    };
    let mut mine = vec![c.def.clone(), basic()];
    let mut other = vec![basic(), basic()];
    match c.id {
        61716 => {
            mine.pop();
            other.pop();
        }
        9562 | 15835 => other[0] = c.def.clone(),
        9564 | 15838 => other[0] = named("Cogwork Grinder"),
        15833 | 15834 => other[1] = named("Cogwork Tracker"),
        2488 => other[1] = named("Cogwork Tracker"),
        12194 => {
            mine.insert(0, basic());
            other.insert(1, c.def.clone());
            other.push(basic());
        }
        _ => {}
    }
    let mut d = start(mine, other);
    if c.id == 12194 {
        step(&mut d);
    }
    let p = pick(&d, A);
    let id = p.card_ids[0];
    d.draft_step(vec![p, pick(&d, B)])
        .expect("ordinary pick before action");
    let selected = d
        .drafted_view(A, A)
        .into_iter()
        .find(|x| x.id == id)
        .unwrap();
    assert_eq!(selected.name.as_deref(), Some(c.name.as_str()));
    if c.id == 61716 {
        assert_eq!(d.round(), 2);
        assert!(selected.public_note.is_none());
        step(&mut d);
        assert!(d.drafted_view(B, A)[1].name.is_none());
        return;
    }
    if c.name == "Deal Broker" {
        for _ in 0..3 {
            step(&mut d);
        }
        assert!(d.is_complete());
        assert_eq!(d.card_pool(B).unwrap().len(), 4);
        assert!(d.card_pool(A).unwrap().iter().any(|x| x.name() == c.name));
        if matches!(c.id, 15833 | 15834) {
            assert!(d.drafted_view(A, A)[1].public_note.is_some());
        }
    }
    assert!(
        c.def.abilities.iter().any(|a| match &a.kind {
            AbilityKind::Static(s) => s
                .draft_rule()
                .is_some_and(|r| r.draft_actions().any(|x| x == action)),
            _ => false,
        }),
        "catalog lacks draft instruction {action:?}"
    );
    assert!(c.scenario.starts_with("unsupported:"));
}
