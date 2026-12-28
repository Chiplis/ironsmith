//! Draws, direct moves to hand, reveal windows, and exhaustion at the next SBA.
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, CombatState, DecisionMaker, Effect, ManaCost,
    ManaSymbol, PlayerFilter, StackEntry, Step, Target, TriggerEvent, TriggerQueue,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, NumberContext, PartitionContext, SelectObjectsContext,
        SelectOptionsContext, TextInputContext, ViewCardsContext,
    },
    events::other::CardDiscardedEvent,
    events::{DamageEvent, DamageTarget, EventCause},
    game_loop::{
        apply_attacker_declarations_with_dm, generate_and_queue_step_triggers,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    ids::StableId,
    object::AttachmentTarget,
    triggers::Trigger,
};
const H: Zone = Zone::Hand;
const G: Zone = Zone::Graveyard;
const F: Zone = Zone::Battlefield;
const L: Zone = Zone::Library;
const X: Zone = Zone::Exile;
#[derive(Default)]
struct Choose {
    n: usize,
    seen: Vec<ObjectId>,
    parts: Vec<(PlayerId, usize)>,
    named: usize,
}
impl DecisionMaker for Choose {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.n > 0 && c.can_accept
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        (self.n as u32).clamp(c.min, c.max)
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|o| o.legal)
            .take(c.min.max(self.n).min(c.max.unwrap_or(usize::MAX)))
            .map(|o| o.id)
            .collect()
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(o) = c
            .options
            .iter()
            .find(|o| o.legal && o.description == "Confirm payment")
        {
            return vec![o.index];
        }
        First.decide_options(g, c)
    }
    fn decide_partition(&mut self, _: &GameState, c: &PartitionContext) -> Vec<ObjectId> {
        self.parts.push((c.player, c.cards.len()));
        vec![]
    }
    fn decide_text(&mut self, _: &GameState, _: &TextInputContext) -> String {
        self.named += 1;
        "Island".into()
    }
    fn view_cards(&mut self, _: &GameState, _: PlayerId, ids: &[ObjectId], _: &ViewCardsContext) {
        self.seen.extend(ids);
    }
}
fn choose(n: usize) -> Choose {
    Choose {
        n,
        ..Default::default()
    }
}
fn marker(g: &mut GameState, p: PlayerId, z: Zone, t: CardType) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Filler")
        .card_types(vec![t])
        .mana_cost(ManaCost::from_generic(1))
        .power_toughness(PowerToughness::fixed(2, 2))
        .build();
    g.create_object_from_definition(&d, p, z)
}
fn seed(g: &mut GameState, p: PlayerId, n: usize) {
    for _ in 0..n {
        marker(g, p, L, CardType::Instant);
    }
}
fn key(g: &GameState, i: ObjectId) -> StableId {
    g.object(i).unwrap().stable_id
}
fn zone(g: &GameState, s: StableId) -> Zone {
    g.object(g.find_object_by_stable_id(s).unwrap())
        .unwrap()
        .zone
}
fn done(g: &mut GameState, n: usize) -> Choose {
    let mut dm = choose(n);
    resolve_stack_entry_with(g, &mut dm)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
    dm
}
fn draws(g: &GameState, p: PlayerId) -> usize {
    g.turn_store.turn_history.cards_drawn_by_player(p) as usize
}
fn draws_effect(g: &mut GameState, p: PlayerId, e: Effect) {
    let src = g.new_object_id();
    g.push_to_stack(StackEntry::ability(src, p, vec![e]));
    done(g, 1);
}
fn sba(g: &mut GameState) {
    ironsmith::check_and_apply_sbas(g, &mut TriggerQueue::new()).unwrap();
}
fn exhaustion(g: &mut GameState, p: PlayerId) {
    sba(g);
    assert!(!g.player(p).unwrap().has_lost);
    assert!(g.player(p).unwrap().library.is_empty());
    draws_effect(g, p, Effect::draw(1));
    sba(g);
    assert!(g.player(p).unwrap().has_lost);
}
fn spell(g: &mut GameState, c: &Case, ts: Vec<Target>) -> ObjectId {
    let i = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let mut e = StackEntry::new(i, A).with_targets(ts);
    if matches!(c.id, 38981 | 7450) {
        g.object_mut(i).unwrap().x_value = Some(4);
        e = e.with_x(4);
    }
    g.push_to_stack(e);
    i
}
fn enter(g: &mut GameState, c: &Case) -> ObjectId {
    let i = g.create_object_from_definition(&c.def, A, F);
    g.refresh_continuous_state().unwrap();
    i
}
fn push(g: &mut GameState, c: &Case, ts: Vec<Target>) -> ObjectId {
    let z = match c.id {
        65171 | 73339 | 40404 | 47062 => G,
        26219 => Zone::Stack,
        _ => F,
    };
    let s = g.create_object_from_definition(&c.def, A, z);
    g.refresh_continuous_state().unwrap();
    let activated = matches!(
        c.id,
        47062 | 51786 | 73339 | 3890 | 48618 | 24614 | 40404 | 74878 | 7739 | 15269
    );
    let (i, p) = c
        .def
        .abilities
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match &a.kind {
            AbilityKind::Activated(a) if activated => Some((i, a.effects.clone())),
            AbilityKind::Triggered(a) if !activated => Some((i, a.effects.clone())),
            _ => None,
        })
        .nth(usize::from(c.id == 7739))
        .unwrap();
    let mut e = StackEntry::ability(s, A, p)
        .with_ability_index(i)
        .with_targets(ts);
    if c.id == 24614 {
        e = e.with_x(7);
    }
    if c.id == 26219 {
        g.object_mut(s).unwrap().x_value = Some(0);
        e = e.with_x(0);
    }
    g.push_to_stack(e);
    s
}
fn drain(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn stack(g: &mut GameState, mut q: TriggerQueue) {
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn step(g: &mut GameState, s: Step) {
    g.turn.phase = if s == Step::End {
        Phase::Ending
    } else {
        Phase::Beginning
    };
    g.turn.step = Some(s);
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    stack(g, q);
}
fn attack(g: &mut GameState, id: ObjectId, p: PlayerId, t: PlayerId) {
    g.turn.active_player = p;
    g.turn.priority_player = Some(p);
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.remove_summoning_sickness(id);
    g.refresh_continuous_state().unwrap();
    let mut combat = CombatState::default();
    let mut q = TriggerQueue::new();
    apply_attacker_declarations_with_dm(
        g,
        &mut combat,
        &mut q,
        &[AttackerDeclaration {
            creature: id,
            target: AttackTarget::Player(t),
        }],
        &mut First,
    )
    .unwrap();
    g.combat = Some(combat);
    stack(g, q);
}
fn hit(g: &mut GameState, c: &Case) {
    let s = enter(g, c);
    let event = TriggerEvent::new_with_provenance(
        DamageEvent::with_cause(
            s,
            DamageTarget::Player(B),
            4,
            true,
            EventCause::combat_damage(s),
        ),
        Default::default(),
    );
    let mut q = TriggerQueue::new();
    for tr in ironsmith::check_triggers(g, &event) {
        q.add(tr);
    }
    stack(g, q);
}
fn only(c: &Case) {
    let mut g = game();
    let i = marker(&mut g, A, L, CardType::Instant);
    let s = key(&g, i);
    match c.id {
        1368 => {
            enter(&mut g, c);
            let a = marker(&mut g, A, H, CardType::Artifact);
            g.move_object_by_effect(a, F).unwrap();
            step(&mut g, Step::End);
        }
        44365 => {
            spell(&mut g, c, vec![]);
        }
        _ => {
            g.players[0].mana_pool.add(ManaSymbol::Colorless, 1);
            push(&mut g, c, vec![]);
        }
    }
    done(&mut g, 1);
    assert_eq!(zone(&g, s), H);
    assert_eq!(draws(&g, A), 0);
    exhaustion(&mut g, A);
}
fn look(c: &Case) {
    let mut g = game();
    let b = vec![Target::Player(B)];
    match c.id {
        2142 | 16513 | 32629 | 52203 => {
            seed(&mut g, A, 8);
            if c.id == 52203 {
                // Use the entry event rather than selecting a trigger by index (echo).
                let x=g.create_object_from_definition(&c.def,A,H);
                g.move_object_by_effect(x,F).unwrap();
                let q=drain(&mut g);
                stack(&mut g,q);
                assert_eq!(g.stack.len(),1);
            } else {
                spell(&mut g, c, vec![]);
            }
            done(&mut g, 1);
            assert_eq!(draws(&g, A), 0);
            assert_eq!(g.players[0].hand.len(), if c.id == 2142 { 2 } else { 1 });
            if c.id == 2142 {
                assert_eq!(g.players[0].graveyard.len(), 6);
                assert!(
                    g.turn_store
                        .turn_history
                        .event_records
                        .iter()
                        .all(|r| r.event.downcast::<CardDiscardedEvent>().is_none())
                );
            }
        }
        3890 => {
            for n in 1..3 {
                let mut g = game();
                seed(&mut g, B, n);
                push(&mut g, c, b.clone());
                done(&mut g, 1);
                assert_eq!(g.players[1].library.len(), 1);
                assert_eq!(g.exile.len(), n - 1);
            }
        }
        6526 => {
            seed(&mut g, B, 5);
            let v = g.players[1].library.clone();
            let i = g.create_object_from_definition(&c.def, A, H);
            g.move_object_by_effect(i, F).unwrap();
            let q = drain(&mut g);
            stack(&mut g, q);
            let dm = done(&mut g, 2);
            assert!(v.iter().all(|i| dm.seen.contains(i)));
            assert_eq!(g.exile.len(), 2);
            assert!(g.exile.iter().all(|&i| g.is_face_down(i)));
        }
        48618 => {
            push(&mut g, c, b);
            let dm = done(&mut g, 1);
            assert_eq!(dm.named, 1);
            assert_eq!(draws(&g, B), 0);
            assert!(g.players[1].graveyard.is_empty());
            sba(&mut g);
            assert!(!g.players[1].has_lost);
        }
        50711 => {
            enter(&mut g, c);
            seed(&mut g, B, 1);
            draws_effect(&mut g, B, Effect::shuffle_library());
            let q = drain(&mut g);
            stack(&mut g, q);
            assert_eq!(g.stack.len(),1);
            let dm=done(&mut g, 1);
            assert_eq!(g.exile.len(), 1,"looked at {:?}, partition prompts {:?}",dm.seen,dm.parts);
            assert!(g.players[1].library.is_empty());
        }
        _ => {
            seed(&mut g, B, 2);
            let r = g.random_seed();
            spell(&mut g, c, b);
            let dm = done(&mut g, 1);
            assert_eq!(g.players[1].library.len(), 2);
            assert!(g.players[1].library.iter().all(|i| dm.seen.contains(i)));
            assert_ne!(r, g.random_seed());
            sba(&mut g);
            assert!(!g.players[1].has_lost);
        }
    }
}

fn exhaust(c: &Case) {
    if c.id == 7450 {
        let mut g = game();
        seed(&mut g, A, 4);
        let i = spell(&mut g, c, vec![Target::Player(A)]);
        let s = key(&g, i);
        done(&mut g, 1);
        assert_eq!(draws(&g, A), 4);
        assert_eq!(g.players[0].library.len(), 1);
        assert_eq!(zone(&g, s), L);
        return;
    }
    for both in [false, true] {
        let mut g = game();
        seed(&mut g, A, 6);
        seed(&mut g, B, if both { 4 } else { 7 });
        push(&mut g, c, vec![]);
        done(&mut g, 1);
        assert_eq!(draws(&g, A), 6);
        assert_eq!(draws(&g, B), if both { 4 } else { 7 });
        assert!(g.players.iter().all(|p| !p.has_lost));
        sba(&mut g);
        assert!(g.players[0].has_lost);
        assert_eq!(g.players[1].has_lost, both);
    }
}
fn limit(c: &Case) {
    let mut g = game();
    seed(&mut g, B, 10);
    enter(&mut g, c);
    if matches!(c.id, 38485 | 44555) {
        let mut h = g.clone();
        draws_effect(&mut h, B, Effect::may(vec![Effect::draw(2)]));
        assert_eq!(draws(&h, B), 0, "optional plural draw must be declined");
    }
    for n in 1..=2 {
        draws_effect(&mut g, B, Effect::draw(3));
        draws_effect(&mut g, B, Effect::draw(1));
        assert_eq!(g.players[1].hand.len(), n);
        g.next_turn();
        g.refresh_continuous_state().unwrap();
    }
}
fn small(c: &Case) {
    let mut g = game();
    let b = vec![Target::Player(B)];
    match c.id {
        12531 | 47378 => {
            let i = marker(&mut g, B, F, CardType::Creature);
            let s = key(&g, i);
            spell(&mut g, c, vec![Target::Object(i)]);
            done(&mut g, 1);
            assert_eq!(zone(&g, s), L);
            assert_eq!(g.players[1].library.len(), 1);
        }
        18485 => {
            seed(&mut g, A, 3);
            hit(&mut g, c);
            done(&mut g, 1);
            assert_eq!(g.exile.len(), 3);
            exhaustion(&mut g, A);
        }
        38981 => {
            seed(&mut g, A, 3);
            spell(&mut g, c, b);
            done(&mut g, 1);
            assert_eq!(g.players[0].graveyard.len(), 4);
            exhaustion(&mut g, A);
        }
        61936 | 68936 => {
            let n = if c.id == 61936 { 1 } else { 5 };
            seed(&mut g, A, n);
            if c.id == 61936 {
                marker(&mut g, A, G, CardType::Creature);
            }
            enter(&mut g, c);
            step(&mut g, Step::Upkeep);
            done(&mut g, 1);
            assert_eq!(g.players[0].graveyard.len(), n + usize::from(c.id == 61936));
            assert!(g.players[0].library.is_empty());
        }
        69022 => {
            seed(&mut g, B, 4);
            spell(&mut g, c, b);
            done(&mut g, 1);
            assert_eq!(g.players[1].graveyard.len(), 4);
            exhaustion(&mut g, B);
        }
        70879 => {
            seed(&mut g, B, 8);
            let s = enter(&mut g, c);
            attack(&mut g, s, A, B);
            done(&mut g, 1);
            assert_eq!(g.exile.len(), 8);
            exhaustion(&mut g, B);
        }
        74878 => {
            seed(&mut g, A, 1);
            push(&mut g, c, vec![]);
            done(&mut g, 1);
            assert_eq!(g.players[0].graveyard.len(), 1);
            assert!(g.players[1].graveyard.is_empty());
        }
        _ => unreachable!(),
    }
}
fn many(c: &Case) {
    let mut g = game();
    seed(&mut g, A, 8);
    match c.id {
        2496 => {
            push(&mut g, c, vec![]);
            done(&mut g, 1);
            assert_eq!(draws(&g, A), 3);
        }
        2583 => {
            for _ in 0..4 {
                marker(&mut g, B, L, CardType::Creature);
            }
            hit(&mut g, c);
            done(&mut g, 1);
            assert_eq!(g.players[1].graveyard.len(), 4);
            assert_eq!(draws(&g, A), 1);
        }
        3525 => {
            for n in [1, 3] {
                let i = creature(&mut g, "Bearer", 1, 1);
                g.add_counters(i, CounterType::PlusOnePlusOne, n).unwrap();
            }
            push(&mut g, c, vec![]);
            done(&mut g, 1);
            assert_eq!(draws(&g, A), 2);
        }
        5332 => {
            enter(&mut g, c);
            for _ in 0..3 {
                let i = creature(&mut g, "Returned", 1, 1);
                g.move_object_by_effect(i, H).unwrap();
            }
            step(&mut g, Step::End);
            done(&mut g, 1);
            assert_eq!(draws(&g, A), 1);
        }
        7739 => {
            enter(&mut g, c);
            push(&mut g, c, vec![]);
            done(&mut g, 1);
            assert_eq!(draws(&g, A), 1);
            assert_eq!(draws(&g, B), 0);
        }
        12384 => {
            enter(&mut g, c);
            for _ in 0..3 {
                creature(&mut g, "Large", 4, 4);
            }
            step(&mut g, Step::Upkeep);
            done(&mut g, 1);
            assert_eq!(draws(&g, A), 1);
        }
        15223 => {
            spell(&mut g, c, vec![]);
            done(&mut g, 1);
            assert_eq!(draws(&g, A), 2);
        }
        15269 | 36840 => {
            for n in 0..=2 {
                let mut h = g.clone();
                push(&mut h, c, vec![]);
                for _ in 0..2 {
                    marker(&mut h, A, H, CardType::Creature);
                }
                done(&mut h, n);
                assert_eq!(draws(&h, A), n);
                assert_eq!(h.players[0].graveyard.len(), n);
                assert!(
                    h.players[0]
                        .graveyard
                        .iter()
                        .all(|&i| h.object(i).unwrap().has_card_type(CardType::Creature))
                );
            }
        }
        19569 => {
            let i = marker(&mut g, A, G, CardType::Instant);
            let s = enter(&mut g, c);
            let id = key(&g, s);
            step(&mut g, Step::Upkeep);
            done(&mut g, 1);
            assert!(g.players[0].graveyard.contains(&i),"Egon in {:?}, exile count {}, cards drawn {}",zone(&g,id),g.exile.len(),draws(&g,A));
            assert_eq!(zone(&g, id), G);
            assert_eq!(draws(&g, A), 1);
        }
        27501 => {
            let s = enter(&mut g, c);
            let t = g.current_toughness(s).unwrap();
            for n in 1..=4 {
                draws_effect(&mut g, A, Effect::draw(1));
                assert_eq!(g.current_toughness(s), Some(t + if n == 1 { 0 } else { 2 }));
            }
        }
        34528 => {
            seed(&mut g, A, 13);
            seed(&mut g, B, 21);
            let s = enter(&mut g, c);
            let p = g.current_power(s).unwrap();
            let t = g.current_toughness(s).unwrap();
            for player in [A, B] {
                draws_effect(&mut g, player, Effect::draw(1));
                assert_eq!(
                    (g.current_power(s), g.current_toughness(s)),
                    (Some(p + 4), Some(t + 8))
                );
            }
        }
        48968 => {
            enter(&mut g, c);
            draws_effect(&mut g, A, Effect::draw(3));
            let q = drain(&mut g);
            stack(&mut g, q);
            assert_eq!(g.stack.len(), 3);
            for _ in 0..3 {
                done(&mut g, 0);
            }
            assert_eq!(g.players[0].life, 14);
        }
        49442 => {
            enter(&mut g, c);
            creature(&mut g, "One", 1, 1);
            let mut h = g.clone();
            step(&mut h, Step::End);
            assert!(h.stack.is_empty());
            let i = creature(&mut g, "Two", 1, 1);
            step(&mut g, Step::End);
            assert_eq!(g.stack.len(), 1);
            let mut yes = g.clone();
            done(&mut yes, 1);
            assert_eq!(draws(&yes, A), 1);
            g.move_object_by_effect(i, X).unwrap();
            done(&mut g, 1);
            assert_eq!(draws(&g, A), 0);
        }
        55529 => {
            let i = g.create_object_from_definition(&c.def, A, H);
            let id = key(&g, i);
            g.move_object_by_effect(i, F).unwrap();
            let mut q = drain(&mut g);
            ironsmith::check_and_apply_sbas(&mut g, &mut q).unwrap();
            assert_eq!(zone(&g, id), G);
            assert_eq!(draws(&g, A), 0);
            stack(&mut g, q);
            done(&mut g, 1);
            assert_eq!(draws(&g, A), 1);
            assert_eq!(zone(&g, id), G);
        }
        _ => unreachable!(),
    }
}

fn support(g: &mut GameState, p: PlayerId, z: Zone, name: &str, route: &str) -> ObjectId {
    let d = super::subject(&serde_json::json!({"route":route,"faces":[name]})).remove(0);
    g.create_object_from_definition(&d, p, z)
}
fn watch(g: &mut GameState, p: PlayerId) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Shuffle observer")
        .card_types(vec![CardType::Enchantment])
        .with_trigger(
            Trigger::player_shuffles_library(PlayerFilter::Specific(p), false, false),
            vec![Effect::gain_life(1)],
        )
        .build();
    g.create_object_from_definition(&d, A, F)
}
fn shuffle(c: &Case) {
    let mut g = game();
    seed(&mut g, A, 5);
    seed(&mut g, B, 5);
    let a = watch(&mut g, A);
    let b = watch(&mut g, B);
    match c.id {
        3104 | 6809 => {
            for _ in 0..2 {
                marker(&mut g, A, G, CardType::Creature);
            }
            let i = spell(
                &mut g,
                c,
                if c.id == 6809 {
                    vec![Target::Player(A)]
                } else {
                    vec![]
                },
            );
            let id = key(&g, i);
            done(&mut g, 1);
            assert_eq!(zone(&g, id), G);
            assert_eq!(g.players[0].library.len(), 7);
            assert_eq!(g.players[0].life, if c.id == 3104 { 24 } else { 20 });
        }
        10206 | 16872 => {
            let t = if c.id == 10206 {
                marker(&mut g, B, F, CardType::Artifact)
            } else {
                let t = marker(&mut g, B, Zone::Stack, CardType::Instant);
                g.push_to_stack(StackEntry::new(t, B));
                t
            };
            let id = key(&g, t);
            spell(&mut g, c, vec![Target::Object(t)]);
            done(&mut g, 1);
            assert_eq!(zone(&g, id), if c.id == 10206 { L } else { X });
        }
        26219 => {
            push(&mut g, c, vec![]);
            done(&mut g, 1);
            assert_eq!(g.players[0].library.len(), 5);
        }
        43578 => {
            for empty_library in [false, true] {
                let mut g = game();
                for _ in 0..3 {
                    marker(
                        &mut g,
                        A,
                        if empty_library { G } else { L },
                        CardType::Instant,
                    );
                }
                spell(&mut g, c, vec![]);
                done(&mut g, 1);
                assert_eq!(
                    g.players[0].library.len(),
                    if empty_library { 3 } else { 0 }
                );
                assert_eq!(
                    g.players[0].graveyard.len(),
                    if empty_library { 1 } else { 4 }
                );
            }
            return;
        }
        50712 => {
            let s = enter(&mut g, c);
            let i = support(
                &mut g,
                B,
                Zone::Stack,
                "Green Sun's Zenith",
                "green-sun-s-zenith",
            );
            g.object_mut(i).unwrap().x_value = Some(0);
            g.push_to_stack(StackEntry::new(i, B).with_x(0));
            done(&mut g, 0);
            let q = drain(&mut g);
            assert_eq!(q.entries.iter().filter(|e| e.source == s).count(), 2);
            return;
        }
        70153 => {
            let mut ts = vec![];
            for p in [A, A, B] {
                ts.push(Target::Object(marker(&mut g, p, G, CardType::Instant)));
            }
            spell(&mut g, c, ts);
            done(&mut g, 1);
            assert_eq!(g.players[0].library.len(), 7);
            assert_eq!(g.players[1].library.len(), 6);
        }
        _ => unreachable!(),
    }
    let q = drain(&mut g);
    assert_eq!(q.entries.iter().filter(|e| e.source == a).count(), 1);
    assert_eq!(
        q.entries.iter().filter(|e| e.source == b).count(),
        usize::from(matches!(c.id, 70153 | 10206))
    );
}
fn scry(c: &Case) {
    let mut g = game();
    seed(&mut g, A, 5);
    match c.id {
        42728 => {
            let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
            g.turn.active_player = B;
            g.turn.priority_player = Some(B);
            g.turn.turn_number = 2;
            g.turn.phase = Phase::FirstMain;
            seed(&mut g, A, 4);
            push(&mut g, c, vec![]);
            let dm = done(&mut g, 1);
            assert_eq!(dm.parts, vec![(A, 1)]);
            assert_eq!((g.players[1].life, g.players[2].life), (19, 19));
        }
        47834 => {
            let i = enter(&mut g, c);
            step(&mut g, Step::End);
            assert_eq!(g.stack[0].targets, vec![Target::Player(B)]);
            support(&mut g, B, F, "Leyline of Sanctity", "leyline-of-sanctity");
            g.refresh_continuous_state().unwrap();
            let dm = done(&mut g, 1);
            assert!(dm.parts.is_empty());
            assert!(g.object(i).unwrap().counters.is_empty());
            assert_eq!(g.players[0].library.len(), 5);
            assert_eq!(draws(&g, A), 0);
            assert!(g.players[0].graveyard.is_empty());
        }
        50673 => {
            seed(&mut g, B, 4);
            let i = marker(&mut g, B, F, CardType::Creature);
            let s = enter(&mut g, c);
            assert!(g.attach_object_to_target(s, AttachmentTarget::Object(i)));
            attack(&mut g, i, B, A);
            let dm = done(&mut g, 1);
            assert_eq!(dm.parts, vec![(A, 2)]);
        }
        74726 => {
            for n in [6, 7] {
                let mut h = g.clone();
                let i = enter(&mut h, c);
                h.add_counters(i, CounterType::Named("phyresis".into()), n)
                    .unwrap();
                h.refresh_continuous_state().unwrap();
                let x = creature(&mut h, "Witness", 1, 1);
                h.move_object_by_effect(x, G).unwrap();
                let q = drain(&mut h);
                stack(&mut h, q);
                h.move_object_by_effect(i, X).unwrap();
                let dm = done(&mut h, 1);
                assert_eq!(draws(&h, A), usize::from(n == 7));
                assert_eq!(dm.parts, if n == 6 { vec![(A, 1)] } else { vec![] });
            }
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "only" => only(c),
        "look" => look(c),
        "exhaust" => exhaust(c),
        "limit" => limit(c),
        "small" => small(c),
        "many" => many(c),
        "shuffle" => shuffle(c),
        "scry" => scry(c),
        _ => unreachable!(),
    }
}
