//! Change a hand while an effect waits on the stack. Distinguish hands
//! emptied as a cost, optional empty discards, and effects counting actual cards.
use super::*;
use ironsmith::{
    AbilityKind, CounterType, DecisionMaker, LegalAction, ManaSymbol, PriorityLoopState,
    PriorityResponse, StackEntry, Step, Target, TriggerQueue,
    decision::{GameProgress, SelectFirstDecisionMaker as First},
    decisions::context::{BooleanContext, NumberContext, SelectObjectsContext},
    events::other::CardDiscardedEvent,
    game_loop::{
        apply_decision_context_with_dm as answer, apply_priority_response_with_dm as respond,
        generate_and_queue_step_triggers, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
    },
    turn::{apply_cleanup_discard, get_cleanup_discard_spec},
};
const H: Zone = Zone::Hand;
const L: Zone = Zone::Library;
const F: Zone = Zone::Battlefield;
const G: Zone = Zone::Graveyard;
const X: Zone = Zone::Exile;
struct Pick(bool);
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.0 && c.can_accept
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        if self.0 {
            c.max.min(2).max(c.min)
        } else {
            c.min
        }
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if c.min == 0 {
            return c
                .candidates
                .iter()
                .filter(|o| o.legal)
                .take(if self.0 { 2.min(c.max.unwrap_or(2)) } else { 0 })
                .map(|o| o.id)
                .collect();
        }
        First.decide_objects(g, c)
    }
}
fn make(g: &mut GameState, p: PlayerId, z: Zone, t: CardType) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Filler")
        .card_types(vec![t])
        .power_toughness(PowerToughness::fixed(2, 2))
        .build();
    g.create_object_from_definition(&d, p, z)
}
fn add(g: &mut GameState, p: PlayerId, z: Zone, n: usize) {
    for _ in 0..n {
        make(g, p, z, CardType::Sorcery);
    }
}
fn start() -> GameState {
    let mut g = game();
    for p in [A, B] {
        add(&mut g, p, L, 10);
    }
    g
}
fn hand(g: &GameState, p: PlayerId) -> usize {
    g.player(p).unwrap().hand.len()
}
fn draws(g: &GameState, p: PlayerId) -> usize {
    g.turn_store.turn_history.cards_drawn_by_player(p) as usize
}
fn discards(g: &GameState, p: PlayerId) -> usize {
    g.turn_store
        .turn_history
        .event_records
        .iter()
        .filter_map(|r| r.event.downcast::<CardDiscardedEvent>())
        .filter(|e| e.player == p)
        .count()
}
fn resolve(g: &mut GameState, yes: bool) {
    resolve_stack_entry_with(g, &mut Pick(yes))
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn spell(g: &mut GameState, c: &Case, targets: Vec<Target>) -> ObjectId {
    let d = if c.id == 69229 { &c.faces[1] } else { &c.def };
    let src = g.create_object_from_definition(d, A, Zone::Stack);
    let mut e = StackEntry::new(src, A).with_targets(targets);
    if matches!(c.id, 75321 | 35154 | 45277 | 45278 | 50428) {
        e = e.with_chosen_modes(Some(vec![usize::from(c.id == 50428)]));
    }
    if matches!(c.id, 52580 | 44726) {
        let x = if c.id == 52580 { 3 } else { 9 };
        g.object_mut(src).unwrap().x_value = Some(x);
        e = e.with_x(x);
    }
    g.push_to_stack(e);
    src
}
fn ability(g: &mut GameState, c: &Case, targets: Vec<Target>) -> ObjectId {
    let d = if matches!(c.id, 35314 | 65269) {
        &c.faces[1]
    } else {
        &c.def
    };
    let src = g.create_object_from_definition(d, A, if c.id == 55229 { X } else { F });
    g.refresh_continuous_state().unwrap();
    let activated = matches!(c.id, 10829 | 39580 | 39020 | 39023 | 43601 | 55229 | 65269);
    let mut entries = d
        .abilities
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match &a.kind {
            AbilityKind::Activated(a) if activated => Some((i, a.effects.clone())),
            AbilityKind::Triggered(a) if !activated => Some((i, a.effects.clone())),
            _ => None,
        });
    let (i, e) = match c.id {
        10829 => entries.nth(1),
        5839 | 12404 | 43601 | 65269 | 4998 => entries.next_back(),
        _ => entries.next(),
    }
    .unwrap();
    g.push_to_stack(
        StackEntry::ability(src, A, e)
            .with_ability_index(i)
            .with_targets(targets),
    );
    src
}
fn step(g: &mut GameState, s: Step) {
    g.turn.phase = if s == Step::Upkeep {
        Phase::Beginning
    } else {
        Phase::Ending
    };
    g.turn.step = Some(s);
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}

fn optional(c: &Case) {
    for yes in [false, true] {
        let mut g = start();
        if c.id == 32353 {
            add(&mut g, A, G, 7);
        }
        if matches!(c.id, 32353 | 33474) {
            spell(&mut g, c, vec![]);
        } else {
            ability(&mut g, c, vec![]);
        }
        add(&mut g, A, H, 2);
        assert_eq!(discards(&g, A), 0);
        resolve(&mut g, yes);
        let n = if yes { 2 } else { 0 };
        let bonus = usize::from(matches!(c.id, 8319 | 10399 | 12404 | 33474));
        assert_eq!(discards(&g, A), n);
        assert_eq!(draws(&g, A), n + bonus);
        assert_eq!(hand(&g, A), 2 + bonus);
        if c.id == 32353 {
            assert_eq!(g.battlefield.len(), 1);
        }
    }
}
fn opponent(c: &Case) {
    for n in [0usize, 1, 3] {
        let mut g = start();
        let mut exile = None;
        if matches!(c.id, 1196 | 18531 | 67980) {
            for _ in 0..n {
                make(&mut g, B, H, CardType::Land);
            }
            if c.id == 18531 {
                let id = make(&mut g, B, G, CardType::Creature);
                exile = Some(g.object(id).unwrap().stable_id);
            }
        } else {
            add(&mut g, B, H, n);
        }
        if c.id == 27546 {
            add(&mut g, B, G, 2);
        }
        let t = vec![Target::Player(B)];
        if c.id == 50714 {
            ability(&mut g, c, t);
        } else {
            spell(&mut g, c, t);
        }
        resolve(&mut g, true);
        let lost = match c.id {
            1196 | 18531 | 67980 => 0,
            43423 => n.saturating_sub(1),
            50714 => n.min(1),
            _ => n.min(2),
        };
        assert_eq!(hand(&g, B), n - lost);
        assert_eq!(discards(&g, B), lost);
        let cards = match c.id {
            50714 => 1,
            59698 => 2 - lost,
            _ => 0,
        };
        assert_eq!(draws(&g, A), cards);
        assert_eq!(
            g.players[0].life,
            match c.id {
                1196 => 19,
                67980 => 18,
                _ => 20,
            }
        );
        assert_eq!(g.players[1].life, if c.id == 41641 { 18 } else { 20 });
        if let Some(s) = exile {
            assert_eq!(
                g.object(g.find_object_by_stable_id(s).unwrap())
                    .unwrap()
                    .zone,
                X
            );
        }
        if c.id == 27546 {
            assert!(g.players[1].graveyard.is_empty());
            assert_eq!(g.exile.len(), 2 + lost);
        }
    }
}
fn stack_pending(g: &mut GameState) {
    let mut q = TriggerQueue::new();
    ironsmith::game_loop::try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
    assert_eq!(g.stack.len(), 1);
}
fn own(c: &Case) {
    let mut g = start();
    if c.id == 30704 {
        let id = g.create_object_from_definition(&c.def, A, H);
        super::myriad::fund(&mut g, "9");
        let a=ironsmith::compute_legal_actions(&g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::CastSpell{spell_id,casting_method:ironsmith::CastingMethod::Normal,..} if *spell_id==id)).unwrap();
        super::myriad::act(&mut g, A, a, &mut First).unwrap();
        assert_eq!(g.stack.len(), 2);
        assert_eq!(hand(&g, A), 0);
    } else if matches!(c.id, 7309 | 47844 | 10829) {
        let z = if c.id == 10829 { F } else { H };
        let i = g.create_object_from_definition(&c.def, A, z);
        if z == H {
            for m in [
                ManaSymbol::Colorless,
                if c.id == 7309 {
                    ManaSymbol::Red
                } else {
                    ManaSymbol::Black
                },
            ] {
                g.player_mut(A).unwrap().mana_pool.add(m, 1);
            }
            let action = ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==i))
                .expect("cast as last card");
            perform(&mut g, action);
            resolve(&mut g, true);
            let mut q = TriggerQueue::new();
            ironsmith::game_loop::try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        } else {
            let action=ironsmith::compute_legal_actions(&g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::ActivateAbility{source,ability_index:1} if *source==i)).expect("activate with empty hand");
            perform(&mut g, action);
        }
    } else if matches!(c.id, 23580 | 30300 | 32212 | 48182 | 57015 | 69229) {
        spell(&mut g, c, vec![]);
    } else {
        ability(&mut g, c, vec![]);
    }
    resolve(&mut g, true);
    let n = match c.id {
        7309 | 13854 | 47844 | 54965 => 0,
        5839 | 30704 | 32212 | 54163 => 3,
        57211 => 2,
        _ => 1,
    };
    assert_eq!((discards(&g, A), draws(&g, A), hand(&g, A)), (0, n, n));
    assert_eq!(g.players[0].life, if c.id == 30300 { 21 } else { 20 });
    assert_eq!(g.players[1].life, 20);
    if c.id == 48182 {
        assert_eq!(g.players[0].mana_pool.total(), 0);
    }
    if c.id == 32212 {
        let i = g.players[0].hand[0];
        g.move_object_by_effect(i, X).unwrap();
        step(&mut g, Step::End);
        resolve(&mut g, true);
        assert_eq!(discards(&g, A), 2);
        assert_eq!(hand(&g, A), 0);
    }
    if matches!(c.id, 54163 | 57211) {
        let mut g = start();
        add(&mut g, A, H, 1);
        ability(&mut g, c, vec![]);
        resolve(&mut g, true);
        assert_eq!((discards(&g, A), draws(&g, A)), (1, n));
    }
}
fn wheel(c: &Case) {
    let mut g = start();
    let rng = g.random_seed();
    match c.id {
        4998 => {
            ability(&mut g, c, vec![]);
            add(&mut g, A, H, 3);
            resolve(&mut g, true);
            assert_eq!((draws(&g, A), discards(&g, A)), (3, 3));
            assert!(g.stack.is_empty());
        }
        15348 => {
            add(&mut g, B, H, 1);
            spell(&mut g, c, vec![]);
            resolve(&mut g, true);
            assert_eq!((discards(&g, B), draws(&g, B), draws(&g, A)), (1, 0, 0));
        }
        34846 => {
            make(&mut g, A, F, CardType::Artifact);
            ability(&mut g, c, vec![]);
            resolve(&mut g, true);
            assert_eq!(draws(&g, A), 2);
        }
        39020 | 39023 => {
            for n in 0..=1 {
                let mut g = start();
                add(&mut g, B, H, n);
                ability(&mut g, c, vec![]);
                resolve(&mut g, false);
                assert_eq!(discards(&g, B), n);
                assert_eq!(g.players[1].life, if n == 0 { 17 } else { 20 });
                assert_eq!(g.players[0].life, 20);
            }
        }
        43292 => {
            spell(&mut g, c, vec![]);
            resolve(&mut g, true);
            assert_ne!(rng, g.random_seed());
            assert_eq!((draws(&g, A), draws(&g, B)), (0, 0));
        }
        48339 => {
            spell(&mut g, c, vec![]);
            for t in [CardType::Land, CardType::Artifact, CardType::Artifact] {
                make(&mut g, A, H, t);
            }
            resolve(&mut g, true);
            assert_eq!((discards(&g, A), draws(&g, A)), (3, 2));
        }
        _ => {
            if c.id == 55229 {
                ability(&mut g, c, vec![]);
            } else {
                spell(&mut g, c, vec![]);
            }
            resolve(&mut g, true);
            let n = if matches!(c.id, 52032 | 55229) { 7 } else { 5 };
            for p in [A, B] {
                assert_eq!((discards(&g, p), draws(&g, p)), (0, n));
            }
            assert_eq!(g.players[1].life, if c.id == 60461 { 15 } else { 20 });
        }
    }
}

fn measure(c: &Case) {
    let mut g = start();
    let b = vec![Target::Player(B)];
    match c.id {
        22929 | 41264 => {
            spell(&mut g, c, b);
            add(&mut g, A, H, 3);
            resolve(&mut g, true);
            if c.id == 22929 {
                assert_eq!(
                    (draws(&g, A), discards(&g, A), g.players[1].life),
                    (3, 3, 17)
                );
            } else {
                assert_eq!((draws(&g, A), g.players[1].life), (1, 16));
            }
        }
        35154 => {
            spell(&mut g, c, b);
            add(&mut g, B, H, 3);
            resolve(&mut g, true);
            assert_eq!(g.players[0].mana_pool.total(), 3);
        }
        45277 | 45278 => {
            let equal = creature(&mut g, "Equal", 2, 2);
            let higher = creature(&mut g, "Higher", 3, 3);
            spell(&mut g, c, vec![]);
            add(&mut g, A, H, 2);
            resolve(&mut g, true);
            assert!(g.battlefield.contains(&equal));
            assert!(!g.battlefield.contains(&higher));
            assert_eq!(g.exile.len(), 1);
        }
        50428 => {
            spell(&mut g, c, vec![]);
            add(&mut g, A, H, 3);
            resolve(&mut g, true);
            let demon = g.battlefield[0];
            add(&mut g, A, H, 2);
            g.refresh_continuous_state().unwrap();
            assert_eq!(
                (g.current_power(demon), g.current_toughness(demon)),
                (Some(3), Some(3))
            );
        }
        _ => {
            if c.id == 63044 {
                let id = g.create_object_from_definition(&c.def, A, F);
                super::myriad::fund(&mut g, "5rr");
                activate_id(&mut g, id);
                resolve(&mut g, true);
                assert_eq!(g.counter_count(id, CounterType::PlusOnePlusOne), 3);
                stack_pending(&mut g);
            } else {
                ability(&mut g, c, if c.id == 72950 { b } else { vec![] });
            }
            add(&mut g, B, H, 4);
            resolve(&mut g, true);
            assert_eq!(g.players[1].life, 16);
        }
    }
}
fn upkeep(c: &Case) {
    for n in [2usize, 3, 4, 6] {
        let mut g = start();
        let p = if matches!(c.id, 50004 | 59716) { B } else { A };
        let src = g.create_object_from_definition(&c.def, p, F);
        if matches!(c.id, 42361 | 26422) {
            g.create_object_from_definition(&c.def, p, F);
        }
        if c.id == 59716 {
            add(&mut g, A, H, 3);
        }
        g.record_turn_start_hand_sizes();
        step(&mut g, Step::Upkeep);
        if matches!(c.id, 42361 | 26422) {
            assert_eq!(g.stack.len(), 2);
            resolve(&mut g, true);
            resolve(&mut g, true);
            assert_eq!(draws(&g, A), if c.id == 42361 { 2 } else { 3 });
            assert_eq!(g.players[0].life, 20);
            break;
        }
        assert_eq!(g.stack.len(), 1);
        if c.id == 59716 {
            let i = g.players[0].hand[0];
            g.move_object_by_effect(i, X).unwrap();
            add(&mut g, A, H, n - 2);
        } else {
            add(&mut g, A, H, n);
        }
        resolve(&mut g, true);
        let delta = match c.id {
            24869 => {
                assert_eq!(hand(&g, A), n - 1);
                assert_eq!(g.exile.len(), 1);
                assert!(!g.is_tapped(src));
                0
            }
            34623 => n.saturating_sub(4) as i32,
            50004 => -(n as i32),
            59716 => {
                if matches!(n, 3 | 4) {
                    0
                } else {
                    -2
                }
            }
            63007 => -(4usize.saturating_sub(n) as i32),
            _ => unreachable!(),
        };
        assert_eq!(g.players[0].life, 20 + delta);
    }
}
fn cleanup(g: &mut GameState, n: usize) {
    g.turn.phase = Phase::Ending;
    g.turn.step = Some(Step::Cleanup);
    g.refresh_continuous_state().unwrap();
    let before = hand(g, A);
    assert_eq!(get_cleanup_discard_spec(g).is_some(), n != 0);
    if n > 0 {
        let cards: Vec<_> = g.players[0].hand.iter().take(n).copied().collect();
        apply_cleanup_discard(g, &cards, &mut First).unwrap();
        assert_eq!(hand(g, A), before - n);
        assert!(get_cleanup_discard_spec(g).is_none());
    }
}
fn support(g: &mut GameState, n: &str) -> ObjectId {
    let route = n.to_ascii_lowercase().replace(' ', "-");
    let d = super::subject(&serde_json::json!({"route":route,"faces":[n]})).remove(0);
    let i = g.create_object_from_definition(&d, A, F);
    g.refresh_continuous_state().unwrap();
    i
}
fn limits(c: &Case) {
    let mut g = start();
    match c.id {
        20932 => {
            spell(&mut g, c, vec![]);
            resolve(&mut g, true);
            assert_eq!(hand(&g, A), 9);
            cleanup(&mut g, 0);
            g.next_turn();
            g.next_turn();
            assert_eq!(g.turn.active_player, A);
            cleanup(&mut g, 2);
        }
        35314 => {
            for left in [false, true] {
                let mut g = start();
                let src = ability(&mut g, c, vec![]);
                add(&mut g, A, H, 5);
                if left {
                    g.move_object_by_effect(src, X).unwrap();
                }
                resolve(&mut g, true);
                assert_eq!(draws(&g, A), 5);
                cleanup(&mut g, if left { 3 } else { 0 });
            }
        }
        43601 => {
            add(&mut g, A, H, 2);
            ability(&mut g, c, vec![]);
            resolve(&mut g, true);
            assert_eq!(
                (draws(&g, A), hand(&g, A), g.players[0].library.len()),
                (0, 10, 2)
            );
            cleanup(&mut g, 0);
        }
        44726 => {
            step(&mut g, Step::End);
            g.players[0].life -= 9;
            spell(&mut g, c, vec![]);
            resolve(&mut g, true);
            assert_eq!(hand(&g, A), 9);
            cleanup(&mut g, 2);
        }
        45119 => {
            let src = g.create_object_from_definition(&c.def, A, F);
            add(&mut g, A, H, 12);
            activate_id(&mut g, src);
            resolve(&mut g, true);
            assert!(g.battlefield.is_empty());
            assert_eq!(hand(&g, A), 9);
            step(&mut g, Step::End);
            resolve(&mut g, true);
            assert_eq!(g.battlefield.len(), 1);
            cleanup(&mut g, 0);
        }
        65269 => {
            for first in [false, true] {
                let mut g = start();
                add(&mut g, A, H, 6);
                if first {
                    support(&mut g, "Necrodominance");
                }
                ability(&mut g, c, vec![]);
                resolve(&mut g, true);
                if !first {
                    support(&mut g, "Necrodominance");
                }
                assert_eq!(hand(&g, A), 11);
                cleanup(&mut g, if first { 0 } else { 6 });
            }
        }
        68716 => {
            for prior in [true, false] {
                let mut g = start();
                g.create_object_from_definition(&c.def, B, F);
                add(&mut g, A, H, 9);
                if prior {
                    let s = g.new_object_id();
                    g.push_to_stack(StackEntry::ability(
                        s,
                        A,
                        vec![ironsmith::Effect::discard(1)],
                    ));
                    resolve(&mut g, true);
                }
                step(&mut g, Step::End);
                assert_eq!(g.stack.len(), usize::from(prior));
                if prior {
                    resolve(&mut g, true);
                }
                cleanup(&mut g, if prior { 1 } else { 2 });
                assert_eq!(draws(&g, B), usize::from(prior));
            }
        }
        _ => unreachable!(),
    }
}

fn perform(g: &mut GameState, a: LegalAction) {
    let mut dm = First;
    let mut st = PriorityLoopState::new(g.players_in_game());
    let mut q = TriggerQueue::new();
    let mut result = respond(
        g,
        &mut q,
        &mut st,
        &PriorityResponse::PriorityAction(a),
        &mut dm,
    )
    .unwrap();
    for _ in 0..32 {
        if st.pending_cast.is_none()
            && st.pending_method_selection.is_none()
            && st.pending_activation.is_none()
            && st.pending_mana_ability.is_none()
        {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = result else {
            panic!("action stalled")
        };
        result = answer(g, &mut q, &mut st, &ctx, &mut dm).unwrap();
    }
    assert!(!g.stack.is_empty());
}
fn activate_id(g: &mut GameState, id: ObjectId) {
    let a = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==id))
        .next_back()
        .expect("expected legal activation");
    perform(g, a);
}
fn activate(c: &Case) {
    let mut g = start();
    for f in &c.faces {
        g.register_linked_face_definition(f);
    }
    let i = g.create_object_from_definition(&c.def, A, F);
    match c.id {
        57034 => {
            g.players[0].mana_pool.add(ManaSymbol::Colorless, 6);
            let j = g.create_object_from_definition(&c.def, A, F);
            activate_id(&mut g, i);
            activate_id(&mut g, j);
            assert_eq!(g.stack.len(), 2);
            resolve(&mut g, true);
            resolve(&mut g, true);
            assert_eq!(draws(&g, A), 2);
        }
        65401 => {
            g.players[0].mana_pool.add(ManaSymbol::Colorless, 2);
            activate_id(&mut g, i);
            resolve(&mut g, true);
            assert_eq!(
                g.current_name(g.battlefield[0]).as_deref(),
                Some("The Tomb of Aclazotz")
            );
            assert_eq!(discards(&g, A), 0);
        }
        _ => {
            g.players[0].mana_pool.add(ManaSymbol::Blue, 4);
            add(&mut g, A, H, 7);
            activate_id(&mut g, i);
            let card = g.players[0].hand[0];
            g.move_object_by_effect(card, X).unwrap();
            resolve(&mut g, true);
            if c.id == 35317 {
                assert_eq!(
                    g.current_name(g.battlefield[0]).as_deref(),
                    Some("The Great Synthesis")
                );
            } else {
                assert_eq!(draws(&g, A), 1);
            }
        }
    }
}
fn gorger(c: &Case) {
    for removed in [false, true] {
        let mut g = start();
        let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
        let k = g.object(id).unwrap().stable_id;
        g.push_to_stack(StackEntry::new(id, A));
        resolve(&mut g, true);
        let s = g.find_object_by_stable_id(k).unwrap();
        stack_pending(&mut g);
        add(&mut g, A, H, 3);
        if removed {
            g.move_object_by_effect(s, X).unwrap();
        }
        resolve(&mut g, false);
        assert_eq!(discards(&g, A), if removed { 0 } else { 3 });
        if !removed {
            assert_eq!(g.counter_count(s, CounterType::PlusOnePlusOne), 3);
        }
    }
}
fn recall(c: &Case) {
    for n in [0usize, 1, 2] {
        let mut g = start();
        add(&mut g, A, G, 4);
        add(&mut g, A, H, 3);
        spell(&mut g, c, vec![]);
        assert_eq!(hand(&g, A), 3);
        for _ in n..3 {
            let id = g.players[0].hand[0];
            g.move_object_by_effect(id, X).unwrap();
        }
        resolve(&mut g, true);
        assert_eq!(discards(&g, A), n);
        assert_eq!(hand(&g, A), n);
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "optional" => optional(c),
        "opponent" => opponent(c),
        "own" => own(c),
        "wheel" => wheel(c),
        "measure" => measure(c),
        "upkeep" => upkeep(c),
        "limits" => limits(c),
        "activate" => activate(c),
        "gorger" => gorger(c),
        "recall" => recall(c),
        _ => unreachable!(),
    }
}
