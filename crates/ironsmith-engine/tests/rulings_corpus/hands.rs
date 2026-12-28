//! Distinguish individual draws, replaced draws, movement to hand and cleanup.
use super::*;
use ironsmith::{
    Ability, DecisionMaker, EffectContext, EffectExecutor, PlayerFilter, StaticAbility,
    TriggerQueue,
    decisions::context::SelectOptionsContext,
    effects::DrawCardsEffect,
    turn::{apply_cleanup_discard, get_cleanup_discard_spec},
};
#[derive(Default)]
struct Choices {
    dredge: Option<String>,
    reveal: bool,
    offered: Vec<usize>,
    used: usize,
}
impl DecisionMaker for Choices {
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(x) = c
            .options
            .iter()
            .find(|x| x.legal && x.description.starts_with("Reveal using Miracle"))
        {
            self.offered.push(g.player(A).unwrap().hand.len());
            return vec![if self.reveal { x.index } else { 0 }];
        }
        if let Some(s) = &self.dredge {
            if let Some(x) = c
                .options
                .iter()
                .find(|x| x.legal && x.description.contains(s) && !x.description.contains("Do not"))
            {
                self.used += 1;
                return vec![x.index];
            }
        }
        c.options
            .iter()
            .filter(|x| x.legal)
            .take(c.min)
            .map(|x| x.index)
            .collect()
    }
}
fn filler() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Blank")
        .card_types(vec![CardType::Artifact])
        .build()
}
fn stock(g: &mut GameState, p: PlayerId, n: usize) {
    for _ in 0..n {
        g.create_object_from_definition(&filler(), p, Zone::Library);
    }
}
fn draw(g: &mut GameState, p: PlayerId, n: i32, dm: &mut Choices) -> TriggerQueue {
    let source = g.new_object_id();
    let result = DrawCardsEffect::you(n)
        .execute(g, &mut EffectContext::new(source, p, dm))
        .unwrap();
    for e in result.events {
        g.queue_trigger_event(e.provenance(), e);
    }
    let mut q = TriggerQueue::new();
    ironsmith::game_loop::try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn dredge(c: &Case, key: &str, n: usize) {
    let mut g = game();
    let d = if c.name == "The Necrobloom" {
        g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        CardDefinitionBuilder::new(CardId::new(), "Dredge land")
            .card_types(vec![CardType::Land])
            .build()
    } else {
        c.def.clone()
    };
    let mut dm = Choices {
        dredge: Some(d.card.name.clone()),
        ..Default::default()
    };
    let id = g.create_object_from_definition(&d, A, Zone::Graveyard);
    let short = key == "short";
    let chain = key == "chain";
    let count = if short { n - 1 } else { 2 * n };
    stock(&mut g, A, count - usize::from(chain));
    if chain {
        g.create_object_from_definition(&d, A, Zone::Library);
    }
    if key == "once" || key == "main" {
        g.create_object_from_definition(&d, A, Zone::Graveyard);
    }
    g.refresh_continuous_state().unwrap();
    if key == "put" {
        let top = *g.player(A).unwrap().library.last().unwrap();
        g.move_object_by_effect(top, Zone::Hand).unwrap();
        assert!(g.player(A).unwrap().graveyard.contains(&id));
        assert_eq!(g.turn_store.turn_history.cards_drawn_by_player(A), 0);
        assert_eq!(g.player(A).unwrap().hand.len(), 1);
    }
    draw(&mut g, A, if chain { 2 } else { 1 }, &mut dm);
    let p = g.player(A).unwrap();
    if short {
        assert_eq!(dm.used, 0);
        assert!(p.graveyard.contains(&id));
        assert_eq!(p.library.len(), count.saturating_sub(1));
        assert_eq!(p.hand.len(), usize::from(count > 0));
    } else {
        let replaced = if chain { 2 } else { 1 };
        assert_eq!(g.turn_store.turn_history.cards_drawn_by_player(A), 0);
        assert_eq!(
            p.library.len(),
            count - n * replaced - usize::from(key == "put")
        );
        assert_eq!(
            p.hand
                .iter()
                .filter(|&&x| g.current_name(x).as_deref() == Some(d.card.name.as_str()))
                .count(),
            replaced
        );
        assert_eq!(
            p.graveyard.len(),
            n * replaced - usize::from(chain) + usize::from(key == "once" || key == "main")
        );
        assert!(g.stack.is_empty());
    }
}
fn miracle(c: &Case) {
    for active in [A, B] {
        for reveal in [false, true] {
            let mut g = game();
            g.turn.active_player = active;
            let pre = g.create_object_from_definition(&c.def, A, Zone::Library);
            g.move_object_by_effect(pre, Zone::Hand).unwrap();
            assert_eq!(g.turn_store.turn_history.cards_drawn_by_player(A), 0);
            for _ in 0..3 {
                g.create_object_from_definition(&c.def, A, Zone::Library);
            }
            let mut dm = Choices {
                reveal,
                ..Default::default()
            };
            draw(&mut g, A, 3, &mut dm);
            assert_eq!(
                dm.offered,
                [2],
                "only the first draw may be revealed, before subsequent draws"
            );
            assert_eq!(g.turn_store.turn_history.cards_drawn_by_player(A), 3);
            assert_eq!(g.player(A).unwrap().hand.len(), 4);
        }
    }
}
fn second(c: &Case, p: PlayerId) {
    for prior in 0..=2 {
        let mut g = game();
        let mut dm = Choices::default();
        stock(&mut g, p, 4);
        if prior > 0 {
            draw(&mut g, p, prior, &mut dm);
        }
        let src = g.create_object_from_definition(
            &c.def,
            A,
            if matches!(c.name.as_str(), "Dogged Detective" | "Wolfbat") {
                Zone::Graveyard
            } else {
                Zone::Battlefield
            },
        );
        let top = *g.player(p).unwrap().library.last().unwrap();
        g.move_object_by_effect(top, Zone::Hand).unwrap();
        assert_eq!(
            g.turn_store.turn_history.cards_drawn_by_player(p) as i32,
            prior
        );
        let q = draw(&mut g, p, 3 - prior, &mut dm);
        assert_eq!(g.turn_store.turn_history.cards_drawn_by_player(p), 3);
        assert_eq!(
            q.entries.iter().filter(|e| e.source == src).count(),
            usize::from(prior < 2),
            "prior draws {prior}"
        );
    }
}
fn discard(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    for _ in 0..7 {
        g.create_object_from_definition(&filler(), A, Zone::Hand);
    }
    assert!(
        ironsmith::compute_legal_actions(&g, A)
            .unwrap()
            .iter()
            .all(|a| matches!(a, ironsmith::LegalAction::PassPriority)),
        "discard watcher must not grant permission to discard an otherwise inert card"
    );
    g.turn.phase = Phase::Ending;
    g.turn.step = Some(ironsmith::Step::Cleanup);
    assert!(get_cleanup_discard_spec(&g).is_none());
    let extra = g.create_object_from_definition(&filler(), A, Zone::Hand);
    assert!(get_cleanup_discard_spec(&g).is_some());
    apply_cleanup_discard(&mut g, &[extra], &mut Choices::default()).unwrap();
    let mut q = TriggerQueue::new();
    ironsmith::game_loop::try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
    assert_eq!(q.entries.iter().filter(|e| e.source == src).count(), 1);
    assert!(get_cleanup_discard_spec(&g).is_none());
}
fn limits(c: &Case, key: &str, amount: i32) {
    for first in [false, true] {
        let mut g = game();
        let p = if key == "opponent" { B } else { A };
        let base = if key == "unlimited" || (key == "change" && amount > 0) {
            2
        } else {
            4
        };
        let rule = if key == "fixed" {
            StaticAbility::no_maximum_hand_size()
        } else {
            StaticAbility::set_maximum_hand_size(PlayerFilter::You, base)
        };
        let other = CardDefinitionBuilder::new(CardId::new(), "Limit")
            .card_types(vec![CardType::Artifact])
            .with_ability(Ability::static_ability(rule))
            .build();
        for subject in [first, !first] {
            if subject {
                g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            } else {
                g.create_object_from_definition(&other, p, Zone::Battlefield);
            }
            g.refresh_continuous_state().unwrap();
        }
        let limit = g.player(p).unwrap().max_hand_size;
        match (first, key) {
            (true, "fixed") | (false, "unlimited") => {
                assert!(limit > 100, "expected unlimited, got {limit}")
            }
            (true, _) => assert_eq!(limit, base as i32),
            (false, "fixed") => assert_eq!(limit, amount),
            (false, "opponent") => assert_eq!(limit, base as i32 - amount),
            _ => assert_eq!(limit, base as i32 + amount),
        }
    }
}
fn jin(c: &Case) {
    let mut g = game();
    g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    for _ in 0..8 {
        g.create_object_from_definition(&filler(), A, Zone::Hand);
    }
    let extra = g.create_object_from_definition(&filler(), B, Zone::Hand);
    g.refresh_continuous_state().unwrap();
    assert_eq!(g.player(A).unwrap().max_hand_size, 7);
    assert_eq!(g.player(B).unwrap().max_hand_size, 0);
    assert_eq!(get_cleanup_discard_spec(&g).unwrap().0, A);
    g.turn.active_player = B;
    assert_eq!(get_cleanup_discard_spec(&g).unwrap().0, B);
    apply_cleanup_discard(&mut g, &[extra], &mut Choices::default()).unwrap();
    assert!(g.player(B).unwrap().hand.is_empty());
    assert_eq!(g.player(A).unwrap().hand.len(), 8);
}
pub(super) fn run(c: &Case) {
    let parts: Vec<_> = c.scenario.split(':').collect();
    match parts.as_slice() {
        ["dredge", key, n] => dredge(c, key, n.parse().unwrap()),
        ["miracle"] => miracle(c),
        ["second", kind] => second(c, if *kind == "you" { A } else { B }),
        ["discard"] => discard(c),
        ["size", key, n] => limits(c, key, n.parse().unwrap()),
        ["size", key] => limits(c, key, 0),
        ["jin"] => jin(c),
        _ => panic!("unexpected hand scenario"),
    }
}
