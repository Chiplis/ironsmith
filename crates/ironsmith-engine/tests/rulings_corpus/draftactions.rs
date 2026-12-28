//! Play to a draft decision using the real card. ConspiracyDraftState has
//! no input for most optional actions identified by DraftRule. Check for
//! their presence on the actual subject, then stop at the unsupported step.
//! Never infer a successful trade, reveal or removal from the printed rule.
use super::limited::{basic, pick, start, step};
use super::*;
use ironsmith::{AbilityKind, ConspiracyDraftState as Draft};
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
pub(super) fn run(c: &Case) {
    if c.scenario == "absent" {
        return tracker(c);
    }
    let action = match c.name.as_str() {
        "Animus of Predation" => RemoveDraftedCardFaceUp,
        "Canal Dredger" => ReceiveLastCards,
        "Cogwork Grinder" => RemoveDraftedCardFaceDown,
        "Cogwork Spy" => LookAtNextCardFromThisPack,
        "Deal Broker" => PostDraftTradeOffer,
        "Illusionary Informant" => LookAtNextCardDraftedByChosenPlayer,
        "Lore Seeker" => AddBoosterPack,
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
        9564 | 12200 | 15838 => other[0] = named("Cogwork Grinder"),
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
