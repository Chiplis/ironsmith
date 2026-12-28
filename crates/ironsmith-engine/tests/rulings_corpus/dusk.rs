//! End step conditions, delayed actions and skipped turns.
use super::*;
use CounterType::PlusOnePlusOne as Plus;
use ironsmith::{
    AbilityKind,
    CardType::*,
    ChooseSpec, DecisionMaker, Effect, LegalAction, ManaCost, PlayerFilter, StackEntry, Step,
    Subtype, Target, TriggerQueue, compute_legal_actions,
    decisions::context::{BooleanContext, OrderContext, SelectObjectsContext, TargetsContext},
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    triggers::Trigger,
};
#[derive(Default)]
struct Pay {
    no: bool,
    last: bool,
}
impl DecisionMaker for Pay {
    fn decide_boolean(&mut self, _: &GameState, b: &BooleanContext) -> bool {
        !self.no && b.can_accept
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let mut v: Vec<_> = c
            .candidates
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.id)
            .collect();
        if self.last {
            v.reverse();
        }
        v.truncate(if self.no { c.min } else { c.min.max(1) });
        v
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        c.requirements
            .iter()
            .flat_map(|r| r.legal_targets.iter().take(r.min_targets.max(1)).copied())
            .collect()
    }
    fn decide_order(&mut self, _: &GameState, c: &OrderContext) -> Vec<ObjectId> {
        let mut v: Vec<_> = c.items.iter().map(|o| o.0).collect();
        if self.last {
            v.reverse();
        }
        v
    }
}
fn resolve(g: &mut GameState, yes: bool) {
    resolve_stack_entry_with(
        g,
        &mut Pay {
            no: !yes,
            last: false,
        },
    )
    .unwrap()
    .expect_complete();
}
fn part(g: &mut GameState, p: PlayerId, step: Step) -> TriggerQueue {
    g.turn.active_player = p;
    g.turn.priority_player = Some(p);
    g.turn.phase = if step == Step::End {
        Phase::Ending
    } else {
        Phase::Beginning
    };
    g.turn.step = Some(step);
    if step == Step::Upkeep {
        g.mark_upkeep_began(p);
    }
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
fn stack(g: &mut GameState, mut q: TriggerQueue) {
    put_triggers_on_stack_with_dm(g, &mut q, &mut Pay::default()).unwrap();
}
fn pending(g: &mut GameState, id: ObjectId) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|e| e.source == id);
    q
}
fn named(route: &str, name: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":route,"faces":[name]})).remove(0)
}
fn skip(c: &Case) {
    let mut g = game();
    let hate = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let mut normal = g.clone();
    normal.next_turn();
    assert_eq!(normal.turn.active_player, B);
    assert!(!normal.player_has_begun_extra_turn_this_game(B));
    let src = creature(&mut g, "Turn source", 2, 2);
    g.push_to_stack(StackEntry::ability(
        src,
        A,
        vec![Effect::extra_turn_player(PlayerFilter::Specific(B))],
    ));
    resolve(&mut g, true);
    assert_eq!(g.turn_store.extra_turns, vec![B]);
    let mut h = g.clone();
    h.move_object_by_effect(hate, Zone::Hand).unwrap();
    h.next_turn();
    assert_eq!(h.turn.active_player, B);
    assert!(h.player_has_begun_extra_turn_this_game(B));
    g.next_turn();
    assert_eq!(g.turn.active_player, B);
    assert!(!g.player_has_begun_extra_turn_this_game(B));
    assert!(g.turn_store.extra_turns.is_empty());
}
fn ability(g: &GameState, id: ObjectId, triggered: bool, last: bool) -> StackEntry {
    let mut programs = g
        .current_abilities(id)
        .unwrap()
        .into_iter()
        .filter_map(|a| match a.kind {
            AbilityKind::Triggered(t) if triggered => Some(t.effects),
            AbilityKind::Activated(a) if !triggered => Some(a.effects),
            _ => None,
        });
    let program = if last {
        programs.last()
    } else {
        programs.next()
    }
    .unwrap();
    StackEntry::ability(id, A, program)
}
fn change(g: &mut GameState, id: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(id), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
use Zone::Battlefield as BF;
use ironsmith::{
    Supertype, TriggerEvent, TurnRunner, TurnRunnerState, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    events::SpellCastEvent,
};
fn pop(g: &mut GameState, e: StackEntry) {
    g.push_to_stack(e);
    resolve(g, true);
}
fn cast(g: &mut GameState, d: &CardDefinition, ts: Vec<Target>) {
    let s = g.create_object_from_definition(d, A, Zone::Stack);
    pop(g, StackEntry::new(s, A).with_targets(ts));
}
fn body() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Observer")
        .card_types(vec![Creature])
        .power_toughness(PowerToughness::fixed(1, 2))
        .build()
}
fn collect(g: &mut GameState) -> TriggerQueue {
    g.turn_store.end_steps_started_this_turn += 1;
    part(g, g.turn.active_player, Step::End)
}
fn end(g: &mut GameState, n: usize) {
    let q = collect(g);
    assert_eq!(q.entries.len(), n, "end-step triggers");
    stack(g, q);
    assert_eq!(g.stack.len(), n);
}
fn only(g: &mut GameState, id: ObjectId, n: usize) {
    let mut q = collect(g);
    q.entries.retain(|x| x.source == id);
    assert_eq!(q.entries.len(), n, "end-step trigger count");
    stack(g, q);
}
fn next(g: &mut GameState) {
    ironsmith::turn::execute_cleanup_step(g);
    g.next_turn();
}
fn leave(g: &mut GameState, id: ObjectId, z: Zone) -> ObjectId {
    g.move_object_by_effect(id, z).unwrap()
}
fn watch(c: &Case) {
    for n in 0..=3 {
        let mut g = game();
        let before = matches!(c.id, 74291 | 75028 | 58729);
        let mut id = if before {
            None
        } else {
            Some(g.create_object_from_definition(&c.def, A, BF))
        };
        let ours = matches!(
            c.id,
            8616 | 16538
                | 21441
                | 22803
                | 60382
                | 75028
                | 75029
                | 30948
                | 58729
                | 58730
                | 5329
                | 42165
                | 50128
                | 53010
        );
        let other = matches!(c.id, 75028 | 75029 | 8616);
        let sub = if c.id == 8616 {
            Subtype::Phyrexian
        } else {
            Subtype::Human
        };
        let mut d = body();
        d.card.subtypes = vec![sub];
        let gy = matches!(c.id, 50128 | 53010);
        let to = match c.id {
            5329 | 42165 => Zone::Hand,
            30948 | 58729 | 58730 | 50128 | 53010 => Zone::Exile,
            _ => Zone::Graveyard,
        };
        let from = if gy { Zone::Graveyard } else { BF };
        let mut batch = vec![];
        if ours {
            batch.push((d.clone(), B));
        }
        if other {
            batch.push((body(), A));
        }
        for _ in 0..n {
            batch.push((d.clone(), A));
        }
        for (d, p) in batch {
            let v = g.create_object_from_definition(&d, p, from);
            leave(&mut g, v, to);
        }
        if before {
            id = Some(g.create_object_from_definition(&c.def, A, BF));
        }
        let src = id.unwrap();
        creature(&mut g, "Permanent", 1, 2);
        for _ in 0..3 {
            g.create_object_from_definition(&d, A, Zone::Library);
        }
        let _ = pending(&mut g, src);
        only(&mut g, src, usize::from(n > 0));
        if n == 0 {
            let late = g.create_object_from_definition(&d, A, from);
            leave(&mut g, late, to);
            let _ = pending(&mut g, src);
            assert!(g.stack.is_empty());
            continue;
        }
        if matches!(
            c.id,
            21441
                | 22803
                | 5329
                | 42165
                | 50128
                | 9232
                | 74291
                | 74292
                | 16538
                | 75028
                | 75029
                | 53010
                | 30948
        ) {
            let size = g.battlefield.len();
            resolve(&mut g, true);
            match c.id {
                5329 | 42165 => assert_eq!(g.player(A).unwrap().hand.len(), n + 1),
                21441 | 22803 | 50128 => {
                    assert_eq!(g.player(A).unwrap().hand.len(), 1)
                }
                9232 => assert_eq!(g.counter_count(src, Plus), 1),
                74291 | 74292 => assert_eq!(g.player(B).unwrap().life, 19),
                _ => assert_eq!(g.battlefield.len(), size + 1),
            }
        }
    }
}
fn quiet(c: &Case) {
    for (owner, zone) in [(B, Zone::Hand), (A, Zone::Exile), (A, Zone::Hand)] {
        let mut g = game();
        let s = g.create_object_from_definition(&body(), owner, Zone::Stack);
        let event = TriggerEvent::new_with_provenance(
            SpellCastEvent::from_completed_cast(s, owner, zone, &g),
            Default::default(),
        );
        g.turn_store.turn_history.record_event(&event, None, None);
        leave(&mut g, s, Zone::Graveyard);
        let id = g.create_object_from_definition(&c.def, A, BF);
        let yes = owner != A || (zone != Zone::Hand && c.id != 45292);
        only(&mut g, id, usize::from(yes));
        if yes {
            // Cast a legal instant while the trigger is waiting, recording
            // both the cast event and the casting path used for hand spells.
            let mut h = g.clone();
            let d = CardDefinitionBuilder::new(CardId::new(), "Response")
                .card_types(vec![Instant])
                .mana_cost(ManaCost::from_pips(vec![vec![ironsmith::ManaSymbol::Blue]]))
                .with_spell_effect(vec![Effect::gain_life(1)])
                .build();
            let card = h.create_object_from_definition(&d, A, Zone::Hand);
            super::myriad::fund(&mut h, "u");
            h.turn.priority_player = Some(A);
            let a = compute_legal_actions(&h, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==card))
                .expect("instant response");
            super::myriad::act(
                &mut h,
                A,
                a,
                &mut ironsmith::decision::SelectFirstDecisionMaker,
            )
            .unwrap();
            assert_eq!(h.stack.len(), 2);
            resolve(&mut h, true);
            assert_eq!(h.player(A).unwrap().life, 21);
            h.create_object_from_definition(&body(), A, Zone::Library);
            resolve(&mut h, true);
            assert_eq!(h.player(A).unwrap().library.len(), 1);
            assert_eq!(h.battlefield.len(), 1);
            assert_eq!(h.counter_count(id, Plus), 0);
            assert_eq!(h.counter_count(id, CounterType::Flying), 0);
            if c.id == 20371 {
                assert!(!h.current_card_types(id).unwrap().contains(&Creature));
            }
            g.create_object_from_definition(&body(), A, Zone::Library);
            resolve(&mut g, true);
            match c.id {
                9651 | 35113 => assert!(g.player(A).unwrap().library.is_empty()),
                34244 => assert_eq!(g.counter_count(id, CounterType::Flying), 1),
                49832 => assert_eq!(g.counter_count(id, Plus), 1),
                20371 => assert!(g.current_card_types(id).unwrap().contains(&Creature)),
                _ => assert_eq!(g.battlefield.len(), 2),
            }
        }
    }
}
fn tapping(c: &Case) {
    for n in 0..=3 {
        let mut g = game();
        let id = g.create_object_from_definition(&c.def, A, BF);
        let mut vs = vec![];
        for i in 0..3 {
            let t = creature(&mut g, "Ally", 2, 2);
            vs.push(t);
            if i < n {
                g.tap(t);
            }
        }
        let enemy = g.create_object_from_definition(&body(), B, BF);
        g.tap(enemy);
        only(&mut g, id, usize::from(n >= 2));
        if n < 2 {
            for v in vs {
                g.tap(v);
            }
            assert!(g.stack.is_empty());
        } else {
            for respond in [false, true] {
                let mut h = g.clone();
                if respond {
                    for &v in &vs {
                        h.untap(v);
                    }
                }
                for _ in 0..2 {
                    h.create_object_from_definition(&body(), A, Zone::Library);
                }
                resolve(&mut h, true);
                match c.id {
                    24436 => assert_eq!(h.player(A).unwrap().life, if respond { 20 } else { 22 }),
                    25278 => assert_eq!(h.counter_count(id, Plus), u32::from(!respond)),
                    72358 => {
                        assert_eq!(h.player(A).unwrap().hand.len(), if respond { 0 } else { 2 })
                    }
                    64192 => assert_eq!(
                        h.battlefield
                            .iter()
                            .map(|&v| h.counter_count(v, Plus))
                            .sum::<u32>(),
                        u32::from(!respond)
                    ),
                    15609 => assert_eq!(h.counter_count(vs[0], Plus), u32::from(!respond)),
                    _ => unreachable!(),
                }
            }
        }
    }
}
fn threshold(c: &Case) {
    let limit = match c.id {
        1121 | 1122 => 3,
        29042 | 29043 => 4,
        _ => 1,
    };
    for n in 0..=limit + 1 {
        let mut g = game();
        for f in &c.faces {
            g.register_linked_face_definition(f);
        }
        let id = g.create_object_from_definition(&c.def, A, BF);
        let mut friends = vec![];
        for _ in 0..n {
            let t = if matches!(c.id, 1121 | 1122 | 29042) {
                let x = g.create_object_from_definition(&body(), B, BF);
                change(&mut g, x, Modification::ChangeController(A));
                x
            } else {
                creature(&mut g, "Ally", 1, 1)
            };
            friends.push(t);
        }
        for _ in 0..7 {
            g.create_object_from_definition(&body(), A, Zone::Library);
        }
        let ok = if c.id == 16504 { n == 1 } else { n >= limit };
        only(&mut g, id, usize::from(ok));
        if ok && c.id != 6438 {
            for respond in [false, true] {
                let mut h = g.clone();
                if respond {
                    for &v in &friends {
                        leave(&mut h, v, Zone::Exile);
                    }
                }
                resolve(&mut h, true);
                match c.id {
                    1121 | 1122 => {
                        assert_eq!(h.player(A).unwrap().hand.len(), if respond { 0 } else { 3 })
                    }
                    16504 => assert_eq!(h.battlefield.len(), if respond { 1 } else { 3 }),
                    _ => assert_eq!(h.current_card_types(id).unwrap().contains(&Land), !respond),
                }
            }
        }
    }
}
fn empty(c: &Case) {
    for initial in [false, true] {
        let mut g = game();
        let id = g.create_object_from_definition(&c.def, A, BF);
        let food = c.id == 9165;
        let mut d = body();
        if food {
            d.card.card_types = vec![Artifact];
            d.card.subtypes = vec![Subtype::Food];
        }
        let animate = matches!(c.id, 48570 | 50984);
        if animate {
            d.card.card_types = vec![Artifact];
        }
        let t = g.create_object_from_definition(&d, A, if initial { BF } else { Zone::Hand });
        if animate && initial {
            change(&mut g, t, Modification::AddCardTypes(vec![Creature]));
            assert!(g.current_card_types(t).unwrap().contains(&Creature));
        }
        only(&mut g, id, usize::from(!initial));
        if initial {
            if animate {
                ironsmith::turn::execute_cleanup_step(&mut g);
                assert!(!g.current_card_types(t).unwrap().contains(&Creature));
            } else {
                leave(&mut g, t, Zone::Graveyard);
            }
            assert!(g.battlefield.contains(&id));
            assert!(pending(&mut g, id).entries.is_empty());
        } else {
            for late in [false, true] {
                let mut h = g.clone();
                if late {
                    if food {
                        leave(&mut h, t, BF);
                    } else {
                        creature(&mut h, "Late", 1, 1);
                    }
                }
                resolve(&mut h, true);
                if food {
                    assert_eq!(h.battlefield.len(), 2);
                } else {
                    assert_eq!(h.battlefield.contains(&id), late);
                }
            }
        }
    }
}
fn death(c: &Case) {
    for late in [false, true] {
        let mut g = game();
        if late {
            end(&mut g, 0);
        }
        let id = g.create_object_from_definition(&c.def, A, BF);
        let tiana = matches!(c.id, 68474 | 68478);
        let betrayal = matches!(c.id, 28355 | 28357);
        let mut d = body();
        if tiana {
            d.card.card_types = vec![Artifact];
            d.card.subtypes = vec![Subtype::Equipment];
        }
        let other = g.create_object_from_definition(&d, if betrayal { B } else { A }, BF);
        let mut key = None;
        let num = if betrayal { 2 } else { 1 };
        let src = id;
        for i in 0..num {
            let victim = if i == 1 {
                g.create_object_from_definition(&d, B, BF)
            } else if tiana || betrayal {
                other
            } else {
                id
            };
            let corpse = leave(&mut g, victim, Zone::Graveyard);
            if i == 0 {
                key = Some(g.object(corpse).unwrap().stable_id);
            }
            let mut q = TriggerQueue::new();
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            q.entries.retain(|e| e.source == src || e.source == corpse);
            assert_eq!(q.entries.len(), 1);
            stack(&mut g, q);
            resolve(&mut g, true);
        }
        if c.id == 68478 {
            leave(&mut g, id, Zone::Exile);
        }
        let key = key.unwrap();
        let corpse = g.find_object_by_stable_id(key).unwrap();
        assert_eq!(g.object(corpse).unwrap().zone, Zone::Graveyard);
        if late {
            assert!(g.stack.is_empty());
            next(&mut g);
        }
        for moved in [false, true] {
            if moved && !matches!(c.id, 67098 | 67432) {
                continue;
            }
            let mut h = g.clone();
            if moved {
                let x = leave(&mut h, corpse, Zone::Exile);
                leave(&mut h, x, Zone::Graveyard);
            }
            end(&mut h, num);
            for _ in 0..num {
                resolve(&mut h, true);
            }
            let returned = h.find_object_by_stable_id(key).unwrap();
            if betrayal {
                assert_eq!(h.battlefield.len(), 3);
                assert_eq!(h.current_controller(returned).unwrap(), A);
                assert_eq!(h.counter_count(returned, Plus), 1);
            } else if c.id == 5752 {
                assert!(h.battlefield.is_empty());
            } else {
                assert_eq!(
                    h.object(returned).unwrap().zone,
                    if moved { Zone::Graveyard } else { Zone::Hand }
                );
                if c.id == 8791 {
                    assert_eq!(h.player(A).unwrap().life, 19);
                }
            }
        }
    }
}
fn flicker(c: &Case) {
    for late in [false, true] {
        let mut g = game();
        if late {
            end(&mut g, 0);
        }
        let me = matches!(c.id, 3386..=3388 | 62654);
        let spell = matches!(c.id, 38606 | 39488 | 47357);
        let id = g.create_object_from_definition(
            &c.def,
            if c.id == 3388 { B } else { A },
            if spell { Zone::Stack } else { BF },
        );
        if c.id == 3388 {
            g.set_current_controller(id, A).unwrap();
        }
        let mut d = body();
        if c.id == 57649 {
            d.card.card_types.push(Artifact);
        }
        if c.id == 38606 {
            d = CardDefinitionBuilder::new(CardId::new(), "Listener")
                .card_types(vec![Creature])
                .power_toughness(PowerToughness::fixed(2, 2))
                .with_trigger(
                    Trigger::beginning_of_end_step(PlayerFilter::Any),
                    vec![Effect::gain_life(1)],
                )
                .build();
        }
        let x = if me {
            id
        } else {
            g.create_object_from_definition(&d, A, BF)
        };
        let key = g.object(x).unwrap().stable_id;
        let mut artifacts = vec![];
        if matches!(c.id, 3386..=3388 | 7007) {
            let a = CardDefinitionBuilder::new(CardId::new(), "Snow")
                .card_types(vec![Artifact])
                .supertypes(vec![Supertype::Snow])
                .build();
            for _ in 0..3 {
                artifacts.push(g.create_object_from_definition(&a, A, BF));
            }
        }
        let mut e = if spell {
            StackEntry::new(id, A)
        } else {
            ability(&g, id, !me && c.id != 49349, false)
        };
        if c.id == 49349 {
            leave(&mut g, id, Zone::Exile);
        } else if !me {
            e = e.with_targets(vec![Target::Object(x)]);
        }
        pop(&mut g, e);
        let ex = g.find_object_by_stable_id(key).unwrap();
        assert_eq!(g.object(ex).unwrap().zone, Zone::Exile);
        if c.id == 3387 {
            for art in artifacts {
                leave(&mut g, art, Zone::Graveyard);
            }
        }
        if c.id == 57649 {
            leave(&mut g, id, Zone::Exile);
        }
        if late {
            next(&mut g);
            assert!(g.exile.contains(&ex));
        }
        end(&mut g, 1);
        resolve(&mut g, true);
        let back = g.find_object_by_stable_id(key).unwrap();
        assert!(g.battlefield.contains(&back));
        assert_eq!(g.current_controller(back).unwrap(), A);
        assert_eq!(
            g.counter_count(back, Plus),
            u32::from(matches!(c.id, 39488 | 47357))
        );
        if c.id == 3388 {
            next(&mut g);
            assert_eq!(g.current_controller(back).unwrap(), A);
        }
        if c.id == 38606 {
            assert!(g.stack.is_empty());
            next(&mut g);
            end(&mut g, 1);
            resolve(&mut g, true);
            assert_eq!(g.player(A).unwrap().life, 21);
        }
    }
}
fn reanimate(c: &Case) {
    let mut g = game();
    let mut d = body();
    d.card.supertypes = vec![Supertype::Legendary];
    d.card.mana_cost = Some(ManaCost::from_generic(2));
    let id =
        g.create_object_from_definition(&d, if c.id == 40103 { B } else { A }, Zone::Graveyard);
    let key = g.object(id).unwrap().stable_id;
    if c.id == 40103 {
        end(&mut g, 0);
    }
    let permanent = matches!(c.id, 15556 | 74891);
    let s = g.create_object_from_definition(&c.def, A, if permanent { BF } else { Zone::Stack });
    let mut e = if permanent {
        ability(&g, s, c.id == 15556, true)
    } else {
        StackEntry::new(s, A)
    };
    if !matches!(c.id, 13347 | 58118) {
        e = e.with_targets(vec![Target::Object(id)]);
    }
    if c.id == 49747 {
        e = e.with_x(2);
    }
    pop(&mut g, e);
    let x = g.find_object_by_stable_id(key).unwrap();
    assert!(g.battlefield.contains(&x));
    if c.id == 40103 {
        next(&mut g);
    }
    for respond in [false, true] {
        let mut h = g.clone();
        if respond && c.id != 74891 {
            let gone = leave(&mut h, x, Zone::Hand);
            leave(&mut h, gone, BF);
        }
        end(&mut h, 1);
        if respond && c.id == 74891 {
            let t = h.stack[0].target_id();
            cast(&mut h, &named("stifle", "Stifle"), vec![Target::Object(t)]);
            assert!(h.stack.is_empty());
            next(&mut h);
            end(&mut h, 0);
        } else {
            resolve(&mut h, true);
        }
        let result = h.find_object_by_stable_id(key).unwrap();
        assert_eq!(
            h.object(result).unwrap().zone,
            if respond {
                BF
            } else if c.id == 40103 {
                Zone::Graveyard
            } else {
                Zone::Exile
            }
        );
    }
}
fn timing(c: &Case) {
    let mut g = game();
    if c.id == 62898 {
        g.turn.active_player = B;
    } else {
        end(&mut g, 0);
    }
    let spell = matches!(c.id, 32287 | 62898);
    let s = g.create_object_from_definition(&c.def, A, if spell { Zone::Stack } else { BF });
    let mut e = if spell {
        StackEntry::new(s, A)
    } else {
        ability(&g, s, false, true)
    };
    let mut target = None;
    match c.id {
        32287 | 44761 => {
            for _ in 0..2 {
                g.create_object_from_definition(&body(), A, Zone::Library);
                if c.id == 32287 {
                    g.create_object_from_definition(&body(), A, Zone::Hand);
                }
            }
        }
        62879 => {
            let x = creature(&mut g, "Small", 1, 1);
            e = e.with_targets(vec![Target::Object(x)]);
            target = Some(x);
        }
        69460 => {
            leave(&mut g, s, Zone::Graveyard);
        }
        _ => {}
    }
    pop(&mut g, e);
    assert!(g.player(A).unwrap().hand.is_empty());
    let count = g.battlefield.len();
    match c.id {
        32287 => assert_eq!(g.exile.len(), 2),
        44761 => assert_eq!(g.exile.len(), 1),
        69460 => assert_eq!(count, 0),
        62898 => assert_eq!(count, 1),
        _ => assert_eq!(count, 2),
    }
    if c.id == 62898 {
        end(&mut g, 0);
    }
    next(&mut g);
    if c.id == 44761 {
        end(&mut g, 0);
        next(&mut g);
    }
    end(&mut g, 1);
    resolve(&mut g, true);
    match c.id {
        32287 => assert_eq!(g.player(A).unwrap().hand.len(), 3),
        44761 => assert_eq!(g.player(A).unwrap().hand.len(), 1),
        69460 => assert_eq!(g.battlefield.len(), 1),
        62879 => assert!(!g.battlefield.contains(&target.unwrap())),
        _ => assert_eq!(g.battlefield.len(), count - 1),
    }
}
fn extra(c: &Case) {
    for mode in 0..3 {
        let mut g = game();
        let t = creature(&mut g, "Anchor", 2, 2);
        cast(&mut g, &c.def, vec![]);
        assert_eq!(g.turn_store.extra_turns, vec![A]);
        if mode == 1 {
            pop(
                &mut g,
                StackEntry::ability(
                    t,
                    A,
                    vec![Effect::skip_turn_player(PlayerFilter::Specific(A))],
                ),
            );
        }
        end(&mut g, 0);
        next(&mut g);
        assert_eq!(g.turn.active_player, if mode == 1 { B } else { A });
        if mode == 0 {
            end(&mut g, 1);
            resolve(&mut g, true);
            assert!(g.player(A).unwrap().has_lost);
        } else {
            if mode == 2 {
                next(&mut g);
            }
            assert_eq!(g.turn.active_player, B);
            end(&mut g, 0);
            next(&mut g);
            end(&mut g, 0);
            assert!(!g.player(A).unwrap().has_lost);
        }
    }
}
fn cancel(c: &Case) {
    for begun in [false, true] {
        let mut g = game();
        let t = creature(&mut g, "Original", 2, 2);
        pop(
            &mut g,
            StackEntry::ability(
                t,
                A,
                vec![Effect::new(
                    ironsmith::effects::CreateTokenCopyEffect::one(ChooseSpec::SpecificObject(t))
                        .exile_at_next_end_step(true),
                )],
            ),
        );
        let token = *g.battlefield.iter().find(|&&x| x != t).unwrap();
        if begun || matches!(c.id, 62717 | 16178) {
            end(&mut g, 1);
            if matches!(c.id, 62717 | 16178) {
                let target = g.stack[0].target_id();
                let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
                let mut e = StackEntry::new(s, A).with_targets(vec![Target::Object(target)]);
                if c.id == 16178 {
                    e = e.with_chosen_modes(Some(vec![1]));
                }
                pop(&mut g, e);
                assert!(g.stack.is_empty());
                next(&mut g);
                end(&mut g, 0);
                assert!(g.battlefield.contains(&token));
                break;
            }
        }
        if c.id == 68637 {
            cast(&mut g, &c.def, vec![]);
        } else {
            let s = g.create_object_from_definition(&c.def, A, BF);
            let e = ability(&g, s, false, false);
            pop(&mut g, e);
        }
        assert!(g.turn_store.end_turn_procedure_pending);
        assert!(g.stack.is_empty());
        let mut runner = TurnRunner::from_state_for_sync(if begun {
            TurnRunnerState::EndStepPriority
        } else {
            TurnRunnerState::FirstMainPriority
        });
        runner.advance(&mut g, &mut TriggerQueue::new()).unwrap();
        assert_eq!(g.turn.step, Some(Step::Cleanup));
        assert!(g.battlefield.contains(&token));
        next(&mut g);
        end(&mut g, usize::from(!begun));
        if !begun {
            resolve(&mut g, true);
        }
        assert_eq!(g.battlefield.contains(&token), begun);
    }
}
fn double(c: &Case) {
    let mut g = game();
    let d = CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![Artifact])
        .with_trigger(
            Trigger::beginning_of_end_step(PlayerFilter::Any),
            vec![Effect::gain_life(1)],
        )
        .build();
    let _id = g.create_object_from_definition(&c.def, A, BF);
    let _t = creature(&mut g, "Flicker", 3, 3);
    let other = creature(&mut g, "Survivor", 2, 4);
    g.mark_damage(other, 1);
    if c.id != 76276 {
        g.create_object_from_definition(&d, A, BF);
    }
    let mut runner = TurnRunner::from_state_for_sync(TurnRunnerState::EndStep);
    for i in 1..=2 {
        let mut q = TriggerQueue::new();
        runner.advance(&mut g, &mut q).unwrap();
        assert_eq!(g.turn_store.end_steps_started_this_turn, i);
        assert_eq!(q.entries.len(), if i == 1 && c.id == 76276 { 1 } else { 2 });
        stack(&mut g, q);
        if i == 1 && c.id == 76276 {
            g.create_object_from_definition(&d, A, BF);
        }
        while !g.stack.is_empty() {
            resolve(&mut g, true);
        }
        assert_eq!(g.damage_on(other), 1);
        runner.advance(&mut g, &mut TriggerQueue::new()).unwrap();
    }
    assert_eq!(
        g.player(A).unwrap().life,
        if c.id == 76276 { 21 } else { 22 }
    );
    runner.advance(&mut g, &mut TriggerQueue::new()).unwrap();
    assert_eq!(g.turn.step, Some(Step::Cleanup));
}
use ironsmith::combat_state::{AttackTarget, AttackerInfo, CombatState};
fn fight(g: &mut GameState, a: ObjectId, b: ObjectId) {
    let mut t = CombatState::default();
    t.attackers.push(AttackerInfo {
        creature: a,
        target: AttackTarget::Player(B),
    });
    t.blockers.insert(a, vec![b]);
    t.blocked_attackers.insert(a);
    t.block_declaration_complete = true;
    g.combat = Some(t);
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::EndCombat);
}
fn combat(c: &Case) {
    let defender = matches!(c.id, 17602 | 23631 | 50786 | 54016 | 54415 | 75320);
    for departed in [false, true] {
        let mut g = game();
        let a = creature(&mut g, "Attacker", 2, 3);
        let b = g.create_object_from_definition(&body(), B, BF);
        let plain = creature(&mut g, "Inactive", 1, 1);
        g.tap(a);
        fight(&mut g, a, b);
        g.mark_damage(b, 1);
        g.mark_damage(a, 1);
        if c.id == 60085 {
            g.add_counters(a, CounterType::Flying, 1).unwrap();
        }
        if departed {
            leave(&mut g, if defender { a } else { b }, Zone::Graveyard);
        }
        let x = if defender { b } else { a };
        let before = g.battlefield.len();
        let activated = matches!(c.id, 32933 | 34585 | 37834 | 41384 | 54415);
        let s =
            g.create_object_from_definition(&c.def, A, if activated { BF } else { Zone::Stack });
        let mut e = if activated {
            ability(&g, s, false, matches!(c.id, 34585 | 37834 | 41384))
        } else {
            StackEntry::new(s, A)
        };
        match c.id {
            10434 | 20989 | 75446 => e = e.with_targets(vec![Target::Player(A)]),
            926 | 23630 | 23631 | 24554 | 69986 | 73706 => {}
            _ => e = e.with_targets(vec![Target::Object(x)]),
        }
        pop(&mut g, e);
        assert!(g.battlefield.contains(&plain));
        assert_eq!(g.current_power(plain), Some(1));
        match c.id {
            926 => assert_eq!(g.player(A).unwrap().hand.len(), 1),
            3629 | 3630 => assert_eq!(g.damage_on(a), 5),
            24554 => assert_eq!(g.battlefield.len(), before + 1),
            32933 => assert_eq!(g.current_power(a), Some(3)),
            34585 | 41384 => {
                assert!(!g.is_tapped(a));
                if !departed {
                    assert_eq!(g.damage_on(b), 1);
                }
            }
            37834 => assert!(
                !g.combat
                    .as_ref()
                    .unwrap()
                    .attackers
                    .iter()
                    .any(|v| v.creature == x)
            ),
            54016 => assert_eq!(g.current_power(b), Some(8)),
            54415 => assert_eq!(g.current_power(b), Some(0)),
            69986 | 73706 => assert_eq!(g.current_power(a), Some(4)),
            75320 => assert_eq!(g.counter_count(b, Plus), 2),
            74324 => assert_eq!(g.player(A).unwrap().library.len(), 1),
            _ => assert!(!g.battlefield.contains(&x)),
        }
    }
}
fn close(c: &Case) {
    for gone in [false, true] {
        let mut g = game();
        let id = g.create_object_from_definition(&c.def, if c.id == 74064 { B } else { A }, BF);
        let a = creature(&mut g, "Attacker", 3, 3);
        let b = g.create_object_from_definition(&body(), B, BF);
        if c.id == 37085 {
            fight(&mut g, id, b);
        } else {
            // Record which creature was blocked this combat, even after combat ends.
            let mut combat = CombatState::default();
            let mut q = TriggerQueue::new();
            g.turn.phase = Phase::Combat;
            g.mark_combat_phase_started();
            g.turn.step = Some(Step::DeclareAttackers);
            g.remove_summoning_sickness(a);
            ironsmith::apply_attacker_declarations(
                &mut g,
                &mut combat,
                &mut q,
                &[ironsmith::AttackerDeclaration {
                    creature: a,
                    target: AttackTarget::Player(B),
                }],
            )
            .unwrap();
            g.turn.step = Some(Step::DeclareBlockers);
            ironsmith::apply_blocker_declarations(
                &mut g,
                &mut combat,
                &mut q,
                &[ironsmith::decision::BlockerDeclaration {
                    blocker: if c.id == 74064 { id } else { b },
                    blocking: a,
                }],
                B,
            )
            .unwrap();
            g.combat = Some(combat);
            g.turn.step = Some(Step::EndCombat);
        }
        if c.id == 59128 {
            if gone {
                let mut q = TriggerQueue::new();
                ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
                assert!(q.entries.is_empty());
            } else {
                g.turn.step = Some(Step::DeclareBlockers);
            }
            let e = ability(&g, id, false, false).with_targets(vec![Target::Object(b)]);
            pop(&mut g, e);
            assert!(g.battlefield.contains(&b));
            if gone {
                g.combat = None;
                next(&mut g);
                assert!(g.battlefield.contains(&b));
                g.turn.phase = Phase::Combat;
                g.combat = Some(CombatState::default());
            }
            g.turn.step = Some(Step::EndCombat);
        } else if gone {
            leave(&mut g, id, Zone::Graveyard);
        }
        let mut q = TriggerQueue::new();
        ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
        let yes = c.id == 59128 || !gone;
        assert_eq!(q.entries.len(), usize::from(yes));
        stack(&mut g, q);
        if yes {
            resolve(&mut g, true);
        }
        assert_eq!(
            g.battlefield.contains(&if c.id == 74064 { a } else { b }),
            !yes
        );
    }
}
fn temporary(c: &Case) {
    for boost in [false, true] {
        let mut g = game();
        let id = g.create_object_from_definition(&c.def, A, BF);
        if matches!(c.id, 12831 | 66440) {
            let t = g.create_object_from_definition(&body(), B, BF);
            let key = g.object(t).unwrap().stable_id;
            if boost {
                change(&mut g, t, Modification::ChangeController(A));
            }
            only(&mut g, id, 1);
            if boost {
                assert_eq!(g.stack.len(), 1);
                resolve(&mut g, true);
            }
            ironsmith::turn::execute_cleanup_step(&mut g);
            let back = g.find_object_by_stable_id(key).unwrap();
            assert_eq!(back != t, boost);
            assert_eq!(
                g.current_controller(back).unwrap(),
                if boost { A } else { B }
            );
            continue;
        }
        let t = creature(&mut g, "Borrowed", 3, 4);
        if c.id != 74068 {
            assert!(g.attach_object_to_target(id, AttachmentTarget::Object(t)));
        }
        if boost {
            change(
                &mut g,
                t,
                Modification::ModifyPowerToughness {
                    power: 1,
                    toughness: 0,
                },
            );
        }
        if c.id == 74068 {
            let e = ability(&g, id, true, false).with_targets(vec![Target::Object(t)]);
            g.turn.phase = Phase::Ending;
            g.turn.step = Some(Step::End);
            pop(&mut g, e);
            assert_eq!(g.player(A).unwrap().life, if boost { 24 } else { 23 });
        } else {
            only(&mut g, id, usize::from(boost));
            if boost {
                for response in [false, true] {
                    let mut h = g.clone();
                    if response {
                        change(
                            &mut h,
                            t,
                            Modification::ModifyPowerToughness {
                                power: -1,
                                toughness: 0,
                            },
                        );
                    }
                    resolve(&mut h, true);
                    assert_eq!(h.battlefield.contains(&id), response);
                }
            }
        }
    }
}
fn counters(c: &Case) {
    for before in [false, true] {
        let mut g = game();
        let id = g.create_object_from_definition(&c.def, A, BF);
        let t = creature(&mut g, "Other", 2, 2);
        if c.id == 39920 {
            g.turn.active_player = B;
            g.add_counters(id, CounterType::Quest, 3).unwrap();
            super::myriad::fund(&mut g, "1w");
            let offered = |g: &GameState| {
                compute_legal_actions(g, A)
                    .unwrap()
                    .iter()
                    .any(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==id))
            };
            assert!(!offered(&g));
            only(&mut g, id, 1);
            resolve(&mut g, true);
            g.turn.priority_player = Some(A);
            assert!(offered(&g));
            let e = ability(&g, id, false, false);
            pop(&mut g, e);
            assert_eq!(g.battlefield.len(), 3);
            break;
        }
        let target = if c.id == 25007 { id } else { t };
        let put = |g: &mut GameState| {
            // Attribute the counter placement to the player, not a bare mutation.
            ironsmith::execute_effect(
                g,
                &Effect::put_counters(Plus, 1, ChooseSpec::SpecificObject(target)),
                &mut ironsmith::EffectContext::new_default(id, A),
            )
            .unwrap();
            assert_eq!(g.counter_count(target, Plus), 1);
            let _ = pending(g, id);
        };
        if before {
            put(&mut g);
        }
        only(&mut g, id, usize::from(before));
        if !before {
            put(&mut g);
            assert!(g.stack.is_empty());
        }
    }
}
fn entrants(c: &Case) {
    for n in 0..=2 {
        let mut g = game();
        let id = g.create_object_from_definition(&c.def, A, BF);
        if c.id == 60884 {
            if n > 0 {
                creature(&mut g, "Ours", 1, 2);
            }
            if n == 2 {
                g.create_object_from_definition(&body(), B, BF);
            }
            only(&mut g, id, usize::from(n < 2));
            if n == 1 {
                g.create_object_from_definition(&body(), B, BF);
                resolve(&mut g, true);
                assert!(g.battlefield.contains(&id));
            }
        } else {
            let mut d = body();
            if c.id == 76810 {
                d.card.card_types = vec![Land];
            }
            for i in 0..2 {
                let v = g.create_object_from_definition(&d, A, Zone::Hand);
                if i < n {
                    leave(&mut g, v, BF);
                } else {
                    g.create_object_from_definition(&d, A, BF);
                }
            }
            let _ = pending(&mut g, id);
            only(&mut g, id, usize::from(n > 0));
        }
    }
}

pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "watch" => watch(c),
        "quiet" => quiet(c),
        "tapping" => tapping(c),
        "threshold" => threshold(c),
        "empty" => empty(c),
        "death" => death(c),
        "flicker" => flicker(c),
        "reanimate" => reanimate(c),
        "timing" => timing(c),
        "extra" => extra(c),
        "cancel" => cancel(c),
        "skip" => skip(c),
        "double" => double(c),
        "combat" => combat(c),
        "close" => close(c),
        "temporary" => temporary(c),
        "counters" => counters(c),
        "entrants" => entrants(c),
        _ => unreachable!(),
    }
}
