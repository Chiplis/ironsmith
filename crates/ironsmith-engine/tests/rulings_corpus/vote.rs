//! Voting and multiplayer departures. Shared departure probes begin after
//! the cards were brought in, borrowed, or exiled by the named source.
use super::*;
use ironsmith::{
    AbilityKind, CastingMethod, ChooseSpec, DecisionMaker, Effect, LegalAction, StackEntry,
    TriggerEvent, TriggerQueue, Until, check_triggers, compute_legal_actions,
    decisions::context::{
        BooleanContext, PriorityContext, SelectObjectsContext, SelectOptionsContext,
    },
    effects::{MoveToZoneEffect, VoteOption, VoteResult},
    events::SpellCastEvent,
    game_loop::{put_triggers_on_stack, resolve_stack_entry_with},
    resolve_stack_entry,
};
const C: PlayerId = PlayerId(2);
const D: PlayerId = PlayerId(3);
fn table() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into(), "D".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 2;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn bear() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Ordinary creature")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 2))
        .build()
}

fn departure(c: &Case, mode: &str) {
    let mut g = table();
    let src = g.create_object_from_definition(
        &c.def,
        A,
        if c.def.card.is_instant() || c.def.card.is_sorcery() {
            Zone::Graveyard
        } else {
            Zone::Battlefield
        },
    );
    let d = bear();
    let owned = g.create_object_from_definition(&d, A, Zone::Battlefield);
    let remaining = g.create_object_from_definition(&d, B, Zone::Hand);
    let mut cases = vec![];
    match mode {
        "outside" => {
            for p in [A, B] {
                let card = g.create_object_from_definition(&d, p, Zone::OutsideGame);
                let id = g.move_object_by_effect(card, Zone::Hand).unwrap();
                assert_eq!(g.object(id).unwrap().zone, Zone::Hand);
                cases.push((
                    g.object(id).unwrap().stable_id,
                    (p == B).then_some(Zone::Hand),
                ));
            }
            ironsmith::turn::execute_cleanup_step(&mut g);
            for (stable, _) in &cases {
                assert!(g.find_object_by_stable_id(*stable).is_some());
            }
        }
        "one" | "many" | "hand" => {
            let zone = if mode == "hand" {
                Zone::Hand
            } else {
                Zone::Battlefield
            };
            for p in [B, C].into_iter().take(if mode == "many" { 2 } else { 1 }) {
                let id = g.create_object_from_definition(&d, p, Zone::Exile);
                g.add_exiled_with_source_link_returning_to(src, id, zone);
                g.mark_return_exiled_when_source_leaves(src);
                cases.push((g.object(id).unwrap().stable_id, Some(zone)));
            }
        }
        "exile" | "revert" => {
            let id = g.create_object_from_definition(&d, B, Zone::Battlefield);
            let zone = if mode == "exile" {
                g.stage_initial_controller_for_assembly(id, A);
                g.refresh_continuous_state().unwrap();
                Zone::Exile
            } else {
                let gain = Effect::gain_control_with_duration(
                    ChooseSpec::SpecificObject(id),
                    Until::Forever,
                );
                g.push_to_stack(StackEntry::ability(owned, A, vec![gain]));
                resolve_stack_entry(&mut g).unwrap();
                Zone::Battlefield
            };
            assert_eq!(g.current_controller(id), Some(A));
            cases.push((g.object(id).unwrap().stable_id, Some(zone)));
        }
        _ => panic!("unknown departure"),
    }
    let duration = matches!(mode, "one" | "many" | "hand");
    // Duration-end returns require an actual player decision channel, even
    // for creatures with no as-enters choices. SelectFirst opts out.
    struct ReturnChoices;
    impl DecisionMaker for ReturnChoices {
        fn answers_player_choices(&self) -> bool {
            true
        }
    }
    let finish = |game: &mut GameState| {
        ironsmith::game_loop::drain_pending_trigger_events_with_dm(
            game,
            &mut TriggerQueue::new(),
            &mut ReturnChoices,
        )
        .unwrap();
    };
    if duration {
        // Check that ordinary departure of the same source ends all these
        // exile durations before comparing it with the owner's departure.
        let mut control = g.clone();
        let move_source =
            MoveToZoneEffect::new(ChooseSpec::SpecificObject(src), Zone::Exile, false);
        control.push_to_stack(StackEntry::ability(
            owned,
            A,
            vec![Effect::new(move_source)],
        ));
        resolve_stack_entry(&mut control).unwrap();
        assert!(
            !control.battlefield.contains(&src),
            "control source must leave"
        );
        finish(&mut control);
        for &(stable, zone) in &cases {
            let id = control.find_object_by_stable_id(stable).unwrap();
            assert_eq!(
                Some(control.object(id).unwrap().zone),
                zone,
                "ordinary source departure"
            );
        }
    }
    assert!(g.leave_game(A).unwrap());
    if duration {
        finish(&mut g);
    }
    assert!(g.object(src).is_none() && g.object(owned).is_none());
    assert_eq!(g.object(remaining).unwrap().zone, Zone::Hand);
    assert!(g.stack.is_empty());
    for (stable, zone) in cases {
        let id = g.find_object_by_stable_id(stable);
        assert_eq!(id.map(|x| g.object(x).unwrap().zone), zone);
        if zone == Some(Zone::Battlefield) {
            let id = id.unwrap();
            assert_eq!(g.current_controller(id), Some(g.object(id).unwrap().owner));
        }
    }
}

fn dual(c: &Case) {
    for departed in 0..=2 {
        let mut g = table();
        for p in [C, D].into_iter().take(departed) {
            assert!(g.leave_game(p).unwrap());
        }
        let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
        let key = g.object(id).unwrap().stable_id;
        let src = creature(&mut g, "Put land onto battlefield", 1, 1);
        let m = MoveToZoneEffect::new(ChooseSpec::SpecificObject(id), Zone::Battlefield, false);
        g.push_to_stack(StackEntry::ability(src, A, vec![Effect::new(m)]));
        resolve_stack_entry(&mut g).unwrap();
        let entered = g.find_object_by_stable_id(key).unwrap();
        assert_eq!(g.object(entered).unwrap().zone, Zone::Battlefield);
        assert_eq!(g.is_tapped(entered), departed == 2);
    }
}

fn spectacle(c: &Case, mode: &str, cost: &str) {
    let mut g = table();
    let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
    g.create_object_from_definition(&bear(), B, Zone::Hand);
    for _ in 0..2 {
        g.create_object_from_definition(&bear(), A, Zone::Graveyard);
    }
    for pip in cost.split('}').filter(|s| !s.is_empty()) {
        let m = &mut g.player_mut(A).unwrap().mana_pool;
        match &pip[1..] {
            "B" => m.black += 1,
            "R" => m.red += 1,
            n => m.colorless += n.parse::<u64>().unwrap(),
        }
    }
    let offer = |g: &GameState| {
        compute_legal_actions(g,A).unwrap().iter().any(|a| matches!(a,
        LegalAction::CastSpell{spell_id,casting_method:CastingMethod::Alternative(_),..} if *spell_id==id))
    };
    assert!(!offer(&g));
    let lose = |g: &mut GameState, p, n| {
        assert_eq!(g.lose_life(p, n), n);
        g.turn_store.turn_history.record_event(
            &ironsmith::events::Event::life_loss(p, n, false).into_raw(),
            None,
            None,
        );
    };
    lose(&mut g, C, 1);
    assert!(offer(&g), "first loss must enable spectacle");
    match mode {
        "regain" => {
            g.gain_life(C, 2);
            assert_eq!(g.player(C).unwrap().life, 21);
        }
        "left" => assert!(g.leave_game(C).unwrap()),
        "timing" => g.turn.active_player = B,
        "amount" => lose(&mut g, B, 5),
        _ => unreachable!(),
    }
    // Body Count is an instant. Spectacle must preserve its normal
    // permission to be cast during another player's turn.
    assert_eq!(
        offer(&g),
        mode != "timing" || c.def.card.is_instant(),
        "spectacle after {mode}"
    );
    if mode == "amount" {
        let m = &mut g.player_mut(A).unwrap().mana_pool;
        if m.black > 0 {
            m.black -= 1;
        } else {
            m.red -= 1;
        }
        assert!(!offer(&g));
    }
}

#[derive(Default)]
struct Votes {
    accept: bool,
    secret: bool,
    voters: Vec<PlayerId>,
    choices: Vec<usize>,
    objects: Vec<ObjectId>,
}
impl DecisionMaker for Votes {
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        self.accept
    }
    fn decide_priority(&mut self, _: &GameState, _: &PriorityContext) -> LegalAction {
        panic!("priority during resolution")
    }
    fn decide_options(&mut self, _: &GameState, x: &SelectOptionsContext) -> Vec<usize> {
        let legal: Vec<_> = x
            .options
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.index)
            .collect();
        if let Some(b) = &x.ballot {
            assert_eq!(b.controller, A);
            assert_eq!(b.voter, x.player);
            assert_eq!((x.min, x.max), (1, 1));
            assert!(legal.len() >= 2);
            assert_eq!(
                b.prior.as_slice(),
                if self.secret {
                    &[][..]
                } else {
                    &self.choices[..]
                }
            );
            self.voters.push(x.player);
            self.choices.push(legal[0]);
        }
        legal.into_iter().take(x.min).collect()
    }
    fn decide_objects(&mut self, _: &GameState, x: &SelectObjectsContext) -> Vec<ObjectId> {
        let picks: Vec<_> = x
            .candidates
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.id)
            .take(x.min)
            .collect();
        if let Some(b) = &x.ballot {
            assert_eq!(b.voter, x.player);
            assert_eq!((x.min, x.max), (1, Some(1)));
            assert_eq!(
                b.prior.as_slice(),
                if self.secret {
                    &[][..]
                } else {
                    &self.objects[..]
                }
            );
            self.voters.push(x.player);
            self.objects.push(picks[0]);
        }
        picks
    }
}

fn extort(c: &Case) {
    for (accept, locked) in [(false, false), (true, false), (true, true)] {
        let mut g = table();
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        if locked {
            let lock = subject(&json!({"route":"platinum-emperion","faces":["Platinum Emperion"]}));
            g.create_object_from_definition(&lock[0], B, Zone::Battlefield);
        }
        g.player_mut(A).unwrap().mana_pool.white = 2;
        g.refresh_continuous_state().unwrap();
        let id = g.create_object_from_definition(&bear(), A, Zone::Stack);
        g.push_to_stack(StackEntry::new(id, A));
        let event = TriggerEvent::new_with_provenance(
            SpellCastEvent::from_completed_cast(id, A, Zone::Hand, &g),
            Default::default(),
        );
        let mut q = TriggerQueue::new();
        for t in check_triggers(&g, &event) {
            if t.source == src {
                q.add(t);
            }
        }
        assert_eq!(q.entries.len(), 1);
        put_triggers_on_stack(&mut g, &mut q).unwrap();
        assert_eq!(g.stack.len(), 2);
        assert!(g.stack[1].targets.is_empty());
        assert_eq!(g.player(A).unwrap().mana_pool.white, 2);
        resolve_stack_entry_with(
            &mut g,
            &mut Votes {
                accept,
                ..Default::default()
            },
        )
        .unwrap()
        .expect_complete();
        assert_eq!(g.player(A).unwrap().mana_pool.white, 2 - u64::from(accept));
        for p in [B, C, D] {
            assert_eq!(
                g.player(p).unwrap().life,
                20 - i32::from(accept && !(locked && p == B))
            );
        }
        assert_eq!(
            g.player(A).unwrap().life,
            20 + i32::from(accept) * (3 - i32::from(locked))
        );
    }
}

fn vote(c: &Case, mode: &str) {
    let mut g = table();
    let d = bear();
    for p in [A, B, C, D] {
        for _ in 0..4 {
            g.create_object_from_definition(&d, p, Zone::Battlefield);
            g.create_object_from_definition(&d, p, Zone::Library);
            g.create_object_from_definition(&d, p, Zone::Graveyard);
        }
    }
    let proxy;
    let def = if mode == "shared:absent" {
        proxy = subject(&json!({"route":"orchard-elemental","faces":["Orchard Elemental"]}));
        &proxy[0]
    } else {
        &c.def
    };
    let entry = if mode == "additional" {
        let src = g.create_object_from_definition(def, A, Zone::Battlefield);
        g.refresh_continuous_state().unwrap();
        StackEntry::ability(
            src,
            A,
            vec![Effect::vote(
                vec![
                    VoteOption::new("one", vec![Effect::gain_life(1)]),
                    VoteOption::new("two", vec![Effect::gain_life(2)]),
                ],
                0,
            )],
        )
    } else if def.card.is_instant() || def.card.is_sorcery() {
        let id = g.create_object_from_definition(def, A, Zone::Stack);
        StackEntry::new(id, A)
    } else {
        let src = g.create_object_from_definition(def, A, Zone::Battlefield);
        let ability = def
            .abilities
            .iter()
            .find_map(|a| match &a.kind {
                AbilityKind::Triggered(t) => Some(t.effects.clone()),
                _ => None,
            })
            .expect("voting trigger");
        StackEntry::ability(src, A, ability)
    };
    let source = entry.object_id;
    g.push_to_stack(entry);
    if mode.ends_with("absent") {
        g.move_object_by_effect(source, Zone::Graveyard).unwrap();
    }
    let mut dm = Votes {
        secret: mode == "secret",
        accept: mode == "additional" && !c.comment.starts_with("You must make"),
        ..Default::default()
    };
    let responder = creature(&mut g, "Responder", 1, 1);
    g.push_to_stack(StackEntry::ability(
        responder,
        B,
        vec![Effect::gain_life(1)],
    ));
    resolve_stack_entry_with(&mut g, &mut dm)
        .unwrap()
        .expect_complete();
    assert_eq!(g.player(B).unwrap().life, 21);
    assert!(dm.voters.is_empty());
    assert_eq!(g.stack.len(), 1);
    resolve_stack_entry_with(&mut g, &mut dm)
        .unwrap()
        .expect_complete();
    let extra = dm.accept || c.name == "Brago's Representative";
    let expected = if extra {
        vec![A, A, B, C, D]
    } else {
        vec![A, B, C, D]
    };
    assert_eq!(dm.voters, expected);
    if mode == "additional" {
        assert_eq!(g.player(A).unwrap().life, 20 + expected.len() as i32);
    }
}

fn ties() {
    for (counts, winners) in [([3, 1, 1], vec!["a"]), ([2, 2, 1], vec!["a", "b"])] {
        let result = VoteResult {
            option_counts: ["a", "b", "c"]
                .into_iter()
                .map(str::to_owned)
                .zip(counts)
                .collect(),
            total_votes: 5,
            ..Default::default()
        };
        for k in ["a", "b", "c"] {
            assert_eq!(
                result.option_gets_more_votes_or_tied(k),
                winners.contains(&k)
            );
            assert_eq!(
                result.option_gets_more_votes(k),
                winners.len() == 1 && winners.contains(&k)
            );
        }
    }
}

pub(super) fn run(c: &Case) {
    let key = c.scenario.as_str();
    match key {
        "extort" => extort(c),
        "dual" => dual(c),
        "shared:tie" => ties(),
        "vote" | "secret" | "absent" | "shared:absent" | "additional" => vote(c, key),
        _ if key.starts_with("spectacle:") => {
            let (mode, cost) = key[10..].split_once(':').unwrap();
            spectacle(c, mode, cost);
        }
        _ => departure(c, key.strip_prefix("shared:").unwrap()),
    }
}
