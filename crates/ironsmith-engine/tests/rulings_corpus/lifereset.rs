//! Isolate cast history, loss checkpoints, and changes to team life totals.
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerInfo,
    CardType::*,
    ChooseSpec, CombatState, DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol, StackEntry,
    Step, Subtype, Supertype, Target, TriggerQueue,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, SelectObjectsContext, SelectOptionsContext},
    game_loop::{
        execute_combat_damage_step, generate_and_queue_step_triggers,
        put_triggers_on_stack_with_dm, queue_combat_damage_triggers, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    rules::state_based::apply_state_based_actions_with,
    triggers::Trigger,
};
const D: PlayerId = PlayerId(3);
const C: PlayerId = PlayerId(2);
fn table(team: bool) -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into(), "D".into()], 20);
    if team {
        g.enable_two_headed_giant(vec![vec![A, B], vec![C, PlayerId(3)]])
            .unwrap();
    }
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 2;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn play(g: &mut GameState, e: StackEntry) {
    g.push_to_stack(e);
    resolve(g);
}
fn act(g: &mut GameState, p: PlayerId, es: Vec<Effect>) {
    let src = g.create_object_from_definition(&body(), p, Zone::Exile);
    play(g, StackEntry::ability(src, p, es));
}
fn cast(g: &mut GameState, d: &CardDefinition, p: PlayerId, targets: Vec<Target>) -> ObjectId {
    let id = g.create_object_from_definition(d, p, Zone::Stack);
    let stable = g.object(id).unwrap().stable_id;
    play(g, StackEntry::new(id, p).with_targets(targets));
    g.find_object_by_stable_id(stable).unwrap()
}
fn body() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Guard")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(4, 9))
        .build()
}
fn named(n: &str, r: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":r,"faces":[n]})).remove(0)
}
fn put(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    g.create_object_from_definition(d, p, Zone::Battlefield)
}
fn library(g: &mut GameState, p: PlayerId, n: usize) {
    let d = body();
    for _ in 0..n {
        g.create_object_from_definition(&d, p, Zone::Library);
    }
}
fn life(g: &GameState, p: PlayerId) -> i32 {
    g.player(p).unwrap().life
}
fn lost(g: &GameState, p: PlayerId) -> bool {
    g.player(p).unwrap().has_lost
}
fn sba(g: &mut GameState) {
    apply_state_based_actions_with(g, &mut First).unwrap();
}
fn drain(g: &mut GameState, id: ObjectId) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|e| e.source == id);
    q
}
fn ability(d: &CardDefinition, id: ObjectId, active: bool) -> StackEntry {
    let effects = d
        .abilities
        .iter()
        .filter_map(|a| match &a.kind {
            AbilityKind::Activated(x) if active && !x.is_mana_ability() => Some(x.effects.clone()),
            AbilityKind::Triggered(x) if !active => Some(x.effects.clone()),
            _ => None,
        })
        .last()
        .unwrap();
    StackEntry::ability(id, A, effects)
}
fn history(g: &GameState, p: PlayerId, gain: u32, loss: u32) {
    let h = &g.turn_store.turn_history;
    assert_eq!(
        (
            h.total_life_gained_for_players(&[p]),
            h.total_life_lost_for_players(&[p])
        ),
        (gain, loss)
    );
}
fn step(g: &mut GameState, upkeep: bool) -> TriggerQueue {
    g.turn.phase = if upkeep {
        Phase::Beginning
    } else {
        Phase::Ending
    };
    g.turn.step = Some(if upkeep { Step::Upkeep } else { Step::End });
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    q
}
fn queue(g: &mut GameState, mut q: TriggerQueue, id: ObjectId, n: usize) {
    q.entries.retain(|e| e.source == id);
    assert_eq!(q.entries.len(), n, "trigger count for {id:?}");
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
    assert_eq!(g.stack.len(), n);
}
fn phase(g: &mut GameState, id: ObjectId, upkeep: bool, n: usize) {
    let q = step(g, upkeep);
    queue(g, q, id, n);
}
fn pending(g: &mut GameState, id: ObjectId, n: usize) {
    let q = drain(g, id);
    queue(g, q, id, n);
}
fn poison(g: &mut GameState, p: PlayerId) {
    g.add_player_counters_with_source(p, CounterType::Poison, 10, None, None)
        .unwrap();
    assert_eq!(g.player(p).unwrap().poison_counters, 10);
}
struct Yes;
impl DecisionMaker for Yes {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|x| x.legal)
            .map(|x| x.id)
            .take(c.max.unwrap_or(usize::MAX))
            .collect()
    }
}
fn yes(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut Yes)
        .unwrap()
        .expect_complete();
}
fn real(g: &mut GameState, x: ObjectId, cost: &str) -> ObjectId {
    super::myriad::fund(g, cost);
    let a = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==x))
        .expect("castable");
    super::myriad::act(g, A, a, &mut First).unwrap();
    g.stack.last().unwrap().object_id
}
fn mirror(c: &Case) {
    if c.id == 38661 {
        for by in 0..3 {
            let mut g = table(true);
            let id = put(&mut g, &c.def, A);
            let ally = put(&mut g, &body(), B);
            library(&mut g, A, 9);
            if by == 0 {
                g.write_life_total(B, 0);
            } else if by == 1 {
                act(&mut g, B, vec![Effect::draw(1)]);
            } else {
                act(&mut g, B, vec![Effect::lose_the_game()]);
            }
            sba(&mut g);
            assert!(!lost(&g, A) && !lost(&g, B), "team loss scenario {by}");
            assert!(!g.battlefield.contains(&id));
            assert!(g.battlefield.contains(&ally));
            assert_eq!((life(&g, A), life(&g, B)), (20, 20));
            assert_eq!(g.player(A).unwrap().hand.len(), 7);
            assert!(g.player(B).unwrap().hand.is_empty());
        }
    } else if c.id == 38646 {
        for reason in 0..3 {
            let mut g = game();
            let m = put(&mut g, &c.def, A);
            library(&mut g, A, if reason == 1 { 5 } else { 9 });
            if reason == 0 {
                poison(&mut g, A);
            } else {
                if reason == 2 {
                    put(&mut g, &named("Sulfuric Vortex", "sulfuric-vortex"), B);
                }
                g.write_life_total(A, 0);
            }
            sba(&mut g);
            assert!(!g.battlefield.contains(&m));
            assert_eq!(
                g.player(A).unwrap().hand.len(),
                if reason == 1 { 6 } else { 7 }
            );
            if reason == 0 {
                assert_eq!(g.player(A).unwrap().poison_counters, 10);
            }
            if reason == 2 {
                assert_eq!(life(&g, A), 0);
            }
            sba(&mut g);
            assert!(lost(&g, A));
        }
    } else {
        let mut g = game();
        put(&mut g, &c.def, A);
        library(&mut g, A, 8);
        let witness = CardDefinitionBuilder::new(CardId::new(), "Observer")
            .card_types(vec![Artifact])
            .with_trigger(
                Trigger::this_leaves_battlefield(),
                vec![Effect::gain_life(3)],
            )
            .build();
        let id = put(&mut g, &witness, A);
        let own = g.create_token_object_from_definition(&body(), A, Zone::Battlefield);
        let other = g.create_token_object_from_definition(&body(), B, Zone::Battlefield);
        for (x, p) in [(own, B), (other, A)] {
            g.stage_initial_controller_for_assembly(x, p);
        }
        g.refresh_continuous_state().unwrap();
        assert_eq!(g.current_controller(own), Some(B));
        assert_eq!(g.current_controller(other), Some(A));
        g.write_life_total(A, 0);
        sba(&mut g);
        assert_eq!(life(&g, A), 20);
        assert_eq!(g.player(A).unwrap().hand.len(), 7);
        if c.id == 38660 {
            assert!(!g.battlefield.contains(&own));
            assert!(g.battlefield.contains(&other));
        } else {
            assert!(g.stack.is_empty());
            pending(&mut g, id, 1);
            resolve(&mut g);
            assert_eq!(life(&g, A), 23);
        }
    }
}
fn approach(c: &Case) {
    let mut g = game();
    library(&mut g, A, 10);
    if c.id == 2729 {
        put(&mut g, &named("Future Sight", "future-sight"), A);
    }
    let id = g.create_object_from_definition(
        &c.def,
        A,
        if c.id == 2729 {
            Zone::Library
        } else {
            Zone::Hand
        },
    );
    let key = g.object(id).unwrap().stable_id;
    let x = real(&mut g, id, "6w");
    assert!(!lost(&g, B));
    if c.id == 2726 {
        act(
            &mut g,
            A,
            vec![Effect::copy_spell(ChooseSpec::SpecificObject(x))],
        );
        assert_eq!(g.stack.len(), 2);
        resolve(&mut g);
        assert!(!lost(&g, B));
        assert_eq!(life(&g, A), 27);
    }
    if c.id == 2727 {
        act(
            &mut g,
            A,
            vec![Effect::counter(ChooseSpec::SpecificObject(x))],
        );
        assert_eq!(life(&g, A), 20);
    } else {
        resolve(&mut g);
        assert_eq!(life(&g, A), if c.id == 2726 { 34 } else { 27 });
        let next = g.find_object_by_stable_id(key).unwrap();
        assert_eq!(
            g.player(A).unwrap().library.iter().rev().nth(6),
            Some(&next)
        );
    }
    assert!(!lost(&g, B));
    assert!(g.stack.is_empty());
    g.next_turn();
    g.next_turn();
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g.turn.priority_player = Some(A);
    if c.id == 2729 {
        let top = g.create_object_from_definition(&c.def, A, Zone::Library);
        real(&mut g, top, "6w");
        resolve(&mut g);
        assert!(!lost(&g, B));
        assert_eq!(life(&g, A), 34);
    }
    let second = if c.id == 2725 {
        let current = g.find_object_by_stable_id(key).unwrap();
        g.move_object_by_effect(current, Zone::Hand).unwrap()
    } else {
        g.create_object_from_definition(&c.def, A, Zone::Hand)
    };
    let x = real(&mut g, second, "6w");
    assert!(!lost(&g, B));
    if c.id == 2730 {
        act(
            &mut g,
            A,
            vec![Effect::counter(ChooseSpec::SpecificObject(x))],
        );
    } else {
        resolve(&mut g);
    }
    assert_eq!(lost(&g, B), c.id != 2730);
}
fn happily(c: &Case) {
    // Exactly six types: enchantment, creature, land, artifact, sorcery, instant.
    for mode in 0..=7 {
        let mut g = game();
        let id = put(&mut g, &c.def, A);
        let mut colors = vec![
            ManaSymbol::White,
            ManaSymbol::Blue,
            ManaSymbol::Black,
            ManaSymbol::Red,
        ];
        if mode != 1 {
            colors.push(ManaSymbol::Green);
        }
        let mut creatures = vec![];
        for symbols in if mode == 2 {
            colors.into_iter().map(|s| vec![s]).collect::<Vec<_>>()
        } else {
            vec![colors]
        } {
            let d = CardDefinitionBuilder::new(CardId::new(), "Spectrum")
                .card_types(vec![Creature])
                .mana_cost(ManaCost::from_symbols(symbols))
                .power_toughness(PowerToughness::fixed(2, 2))
                .build();
            creatures.push(put(&mut g, &d, A));
        }
        let forest = put(&mut g, &named("Forest", "forest"), A);
        assert!(g.current_colors(forest).unwrap().is_empty());
        for ty in [Artifact, Sorcery] {
            let mut d = CardDefinitionBuilder::new(CardId::new(), "Relic")
                .card_types(vec![ty])
                .build();
            d.card.supertypes = vec![Supertype::Legendary];
            g.create_object_from_definition(&d, A, Zone::Graveyard);
        }
        if mode == 3 {
            let adventurer = super::subject(
                &json!({"route":"bonecrusher-giant-stomp","faces":["Bonecrusher Giant","Stomp"]}),
            );
            for d in &adventurer {
                g.register_linked_face_definition(d);
            }
            g.create_object_from_definition(&adventurer[0], A, Zone::Graveyard);
        }
        let instant = if mode != 3 {
            Some(g.create_object_from_definition(&named("Opt", "opt"), A, Zone::Graveyard))
        } else {
            None
        };
        if mode == 4 {
            g.write_life_total(A, 19);
        }
        let triggers = !matches!(mode, 1 | 3 | 4);
        phase(&mut g, id, true, usize::from(triggers));
        if triggers {
            match mode {
                5 => {
                    g.move_object_by_effect(instant.unwrap(), Zone::Exile)
                        .unwrap();
                }
                6 => {
                    g.move_object_by_effect(creatures[0], Zone::Exile).unwrap();
                }
                7 => act(&mut g, A, vec![Effect::lose_life(1)]),
                _ => {}
            }
            resolve(&mut g);
        }
        assert_eq!(lost(&g, B), matches!(mode, 0 | 2), "mode {mode}");
    }
}
fn check(c: &Case) {
    for mode in 0..3 {
        let mut g = game();
        let x = put(&mut g, &c.def, A);
        let win = match c.id {
            4709 => {
                g.add_counters(x, CounterType::Filibuster, if mode == 0 { 3 } else { 4 });
                if mode == 2 {
                    g.add_counters(x, CounterType::Filibuster, 1);
                    sba(&mut g);
                    assert!(!lost(&g, B));
                }
                phase(&mut g, x, true, 1);
                resolve(&mut g);
                mode != 0
            }
            38975 => {
                let mut last = x;
                for i in 0..4 {
                    let d = CardDefinitionBuilder::new(
                        CardId::new(),
                        &format!("Demon {}", if mode == 0 && i == 3 { 1 } else { i }),
                    )
                    .card_types(vec![Creature])
                    .subtypes(vec![Subtype::Demon])
                    .power_toughness(PowerToughness::fixed(2, 2))
                    .build();
                    last = put(&mut g, &d, A);
                }
                phase(&mut g, x, true, usize::from(mode != 0));
                if mode == 1 {
                    g.move_object_by_effect(last, Zone::Exile).unwrap();
                }
                if mode != 0 {
                    resolve(&mut g);
                }
                mode == 2
            }
            59319 | 59320 => {
                g.add_counters(x, CounterType::Growth, 20);
                phase(&mut g, x, true, 1);
                if mode == 0 {
                    g.remove_counters(x, CounterType::Growth, 1, None, None);
                }
                if c.id == 59319 && mode < 2 {
                    g.move_object_by_effect(x, Zone::Exile).unwrap();
                }
                resolve(&mut g);
                mode != 0
            }
            66425 => {
                library(&mut g, A, mode);
                let start = g.player(A).unwrap().library.clone();
                let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
                g.move_object_by_effect(x, Zone::Exile).unwrap();
                let oracle = g.move_object_by_effect(id, Zone::Battlefield).unwrap();
                pending(&mut g, oracle, 1);
                g.move_object_by_effect(oracle, Zone::Exile).unwrap();
                resolve(&mut g);
                assert_eq!(g.player(A).unwrap().library, start);
                mode == 0
            }
            41385 | 41388 => {
                let gate = |i: usize| {
                    CardDefinitionBuilder::new(CardId::new(), &format!("Gate {i}"))
                        .card_types(vec![Land])
                        .subtypes(vec![Subtype::Gate])
                        .build()
                };
                for i in 0..10 {
                    put(&mut g, &gate(if mode != 2 && i == 9 { 0 } else { i }), A);
                }
                if mode == 1 {
                    g.create_object_from_definition(&gate(9), A, Zone::Library);
                }
                sba(&mut g);
                assert!(!lost(&g, B));
                let e = ability(&c.def, x, true);
                g.move_object_by_effect(x, Zone::Hand).unwrap();
                g.push_to_stack(e);
                yes(&mut g);
                if mode == 1 {
                    assert!(g.player(A).unwrap().library.is_empty());
                }
                mode != 0
            }
            _ => unreachable!(),
        };
        assert_eq!(lost(&g, B), win, "mode {mode}");
    }
}
fn team(c: &Case) {
    let mut g = table(true);
    library(&mut g, A, 4);
    if c.id == 13582 {
        for hp in [5, 6] {
            let mut h = g.clone();
            h.write_life_total(B, hp);
            cast(&mut h, &c.def, A, vec![]);
            h.refresh_continuous_state().unwrap();
            assert_eq!(h.can_lose_game(B), hp > 5);
            assert_eq!(h.can_win_game(D), hp > 5);
            act(&mut h, B, vec![Effect::lose_the_game()]);
            assert_eq!(lost(&h, A), hp > 5);
        }
        return;
    }
    let id = put(&mut g, &c.def, A);
    match c.id {
        12021 => {
            let other = put(&mut g, &body(), A);
            assert!(g.attach_object_to_target(id, AttachmentTarget::Object(other)));
            g.refresh_continuous_state().unwrap();
            for p in [C, D] {
                assert!(!g.can_win_game(p));
            }
            for p in [A, B] {
                assert!(!g.can_lose_game(p));
            }
            act(&mut g, D, vec![Effect::win_the_game()]);
            assert!(!lost(&g, A) && !lost(&g, B));
        }
        22162 | 67001 => {
            g.write_life_total(A, 0);
            sba(&mut g);
            let hp = if c.id == 22162 { 30 } else { 1 };
            assert_eq!((life(&g, A), life(&g, B)), (hp, hp));
            history(&g, A, hp as u32, 0);
            history(&g, B, 0, 0);
            assert!(!lost(&g, B));
            assert!(!g.battlefield.contains(&id));
        }
        2863 => {
            g.write_life_total(B, 12);
            play(&mut g, ability(&c.def, id, false));
            assert_eq!((life(&g, A), life(&g, B)), (30, 30));
            let mut gain = [A, B].map(|p| {
                g.turn_store
                    .turn_history
                    .total_life_gained_for_players(&[p])
            });
            gain.sort();
            assert_eq!(gain, [0, 18]);
        }
        4661 => {
            g.write_life_total(B, 12);
            for p in [B, C] {
                let e = ability(&c.def, id, false)
                    .with_targets(vec![Target::Player(A), Target::Player(p)]);
                g.push_to_stack(e);
                yes(&mut g);
                assert_eq!(
                    [A, B, C, D].map(|x| life(&g, x)),
                    if p == B {
                        [12, 12, 30, 30]
                    } else {
                        [30, 30, 12, 12]
                    }
                );
            }
            history(&g, A, 18, 0);
            history(&g, B, 0, 0);
            history(&g, C, 0, 18);
            history(&g, D, 0, 0);
        }
        48800 => {
            g.write_life_total(A, 2);
            act(&mut g, B, vec![Effect::gain_life(2)]);
            assert_eq!(life(&g, A), 4);
            act(&mut g, A, vec![Effect::gain_life(2)]);
            assert_eq!(life(&g, B), 8);
        }
        _ => unreachable!(),
    }
}
fn set(c: &Case) {
    match c.id {
        4660 => {
            for leave in [false, true] {
                let mut g = table(false);
                let id = put(&mut g, &c.def, A);
                g.write_life_total(A, 7);
                g.push_to_stack(
                    ability(&c.def, id, false)
                        .with_targets(vec![Target::Player(A), Target::Player(B)]),
                );
                if leave {
                    g.concede_game(B).unwrap();
                }
                yes(&mut g);
                assert_eq!(life(&g, A), if leave { 7 } else { 20 });
                if !leave {
                    assert_eq!(life(&g, B), 7);
                }
            }
        }
        48797 | 50603 => {
            for hp in [4, 6, 30] {
                let mut g = game();
                g.write_life_total(A, hp);
                let target = if c.id == 48797 {
                    put(&mut g, &c.def, A);
                    act(&mut g, A, vec![Effect::set_life_total(10)]);
                    if hp <= 5 { 16 } else { 10 }
                } else {
                    cast(&mut g, &c.def, A, vec![]);
                    26
                };
                assert_eq!(life(&g, A), target);
                history(
                    &g,
                    A,
                    (target - hp).max(0) as u32,
                    (hp - target).max(0) as u32,
                );
            }
        }
        53721 | 53722 => {
            for swap in [false, true] {
                struct Pick(bool, bool);
                impl DecisionMaker for Pick {
                    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                        assert_eq!(c.player, A);
                        true
                    }
                    fn decide_options(
                        &mut self,
                        _: &GameState,
                        c: &SelectOptionsContext,
                    ) -> Vec<usize> {
                        assert_eq!(c.player, A);
                        let choices = c.options.iter().filter(|x| x.legal).collect::<Vec<_>>();
                        assert_eq!(choices.len(), 2);
                        let mut amounts = choices
                            .iter()
                            .map(|x| x.description.as_str())
                            .collect::<Vec<_>>();
                        amounts.sort();
                        assert_eq!(amounts, vec!["15 life", "5 life"]);
                        self.1 = true;
                        vec![
                            choices
                                .iter()
                                .find(|x| {
                                    x.description == if self.0 { "15 life" } else { "5 life" }
                                })
                                .unwrap()
                                .index,
                        ]
                    }
                }
                let mut g = game();
                let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
                g.push_to_stack(StackEntry::new(id, A));
                g.write_life_total(A, 5);
                g.write_life_total(B, 15);
                let mut dm = Pick(swap, false);
                resolve_stack_entry_with(&mut g, &mut dm)
                    .unwrap()
                    .expect_complete();
                assert!(dm.1);
                assert_eq!(
                    (life(&g, A), life(&g, B)),
                    if swap { (15, 5) } else { (5, 15) }
                );
            }
        }
        56758 => {
            let mut g = table(false);
            let id = put(&mut g, &c.def, A);
            g.write_life_total(C, 27);
            assert_eq!(
                (g.current_power(id), g.current_toughness(id)),
                (Some(-7), Some(-7))
            );
            for p in [A, B, C, D] {
                g.write_life_total(p, 15);
            }
            assert_eq!(g.current_power(id), Some(5));
        }
        64561 => {
            let mut g = game();
            for p in [A, B] {
                library(&mut g, p, 8);
            }
            g.write_life_total(A, 3);
            cast(&mut g, &c.def, A, vec![]);
            assert_eq!((life(&g, A), life(&g, B)), (7, 7));
            history(&g, A, 4, 0);
            history(&g, B, 0, 13);
        }
        _ => unreachable!(),
    }
}
fn replacements(c: &Case) {
    if c.id == 65091 {
        struct Pick(ObjectId, bool);
        impl DecisionMaker for Pick {
            fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
                assert_eq!(c.player, B);
                self.1 = true;
                vec![
                    c.options
                        .iter()
                        .find(|x| x.legal && x.object_id == Some(self.0))
                        .unwrap()
                        .index,
                ]
            }
        }
        for doubled in [false, true] {
            let mut g = game();
            let remedy = put(&mut g, &c.def, A);
            let archive = put(
                &mut g,
                &named("Alhammarret's Archive", "alhammarret-s-archive"),
                B,
            );
            let mut dm = Pick(if doubled { archive } else { remedy }, false);
            g.push_to_stack(StackEntry::ability(archive, B, vec![Effect::gain_life(3)]));
            resolve_stack_entry_with(&mut g, &mut dm)
                .unwrap()
                .expect_complete();
            assert!(dm.1);
            assert_eq!(life(&g, B), if doubled { 14 } else { 17 });
        }
    } else {
        struct ZonePick(usize, bool);
        impl DecisionMaker for ZonePick {
            fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
                assert_eq!(c.player, A);
                assert_eq!(c.options.len(), 2);
                self.1 = true;
                vec![self.0]
            }
        }
        for mode in 0..2 {
            let mut g = game();
            library(&mut g, A, 12);
            g.write_life_total(A, 4);
            let id = put(&mut g, &c.def, A);
            let x = if c.id == 22158 {
                id
            } else {
                let d = CardDefinitionBuilder::new(CardId::new(), "Fallen")
                    .card_types(vec![Creature])
                    .power_toughness(PowerToughness::fixed(1, 2))
                    .with_trigger(Trigger::this_dies(), vec![Effect::draw(1)])
                    .build();
                put(&mut g, &d, A)
            };
            let key = g.object(x).unwrap().stable_id;
            // The two lethally damaged objects are evaluated at one SBA checkpoint.
            let mut t = CombatState::default();
            for blocked in [false, true] {
                let attacker = creature_other(&mut g, 10);
                t.attackers.push(AttackerInfo {
                    creature: attacker,
                    target: AttackTarget::Player(A),
                });
                if blocked {
                    t.blockers.insert(attacker, vec![x]);
                    t.blocked_attackers.insert(attacker);
                }
            }
            g.turn.active_player = B;
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::CombatDamage);
            let _ = execute_combat_damage_step(&mut g, &t, false);
            assert!(life(&g, A) <= 0 && g.damage_on(x) >= g.current_toughness(x).unwrap() as u32);
            let actions = ironsmith::rules::state_based::check_state_based_actions(&g);
            assert!(actions.iter().any(|a|matches!(a,ironsmith::rules::state_based::StateBasedAction::ObjectDies(y) if *y==x)));
            assert!(actions.iter().any(|a|matches!(a,ironsmith::rules::state_based::StateBasedAction::PlayerLoses{player,..} if *player==A)));
            let mut dm = ZonePick(mode, false);
            apply_state_based_actions_with(&mut g, &mut dm).unwrap();
            assert!(
                dm.1,
                "controller must choose between conflicting destinations"
            );
            assert_eq!(life(&g, A), 20);
            assert!(!lost(&g, A));
            let z = g
                .object(g.find_object_by_stable_id(key).unwrap())
                .unwrap()
                .zone;
            if mode == 1 {
                assert_eq!(z, Zone::Graveyard);
            } else if c.id == 22158 {
                assert_eq!(z, Zone::Exile);
            } else {
                assert!(matches!(z, Zone::Hand | Zone::Library));
            }
            if c.id == 38652 {
                assert_eq!(drain(&mut g, x).entries.len(), mode);
            }
        }
    }
}
fn creature_other(g: &mut GameState, n: i32) -> ObjectId {
    let mut d = body();
    d.card.power_toughness = Some(PowerToughness::fixed(n, 10));
    put(g, &d, B)
}
fn deck(c: &Case) {
    if matches!(c.id, 34830 | 37815) {
        for active in [A, B] {
            let mut g = game();
            g.turn.active_player = active;
            g.turn.priority_player = Some(active);
            for p in [A, B] {
                let x = put(&mut g, &c.def, p);
                if c.id == 34830 {
                    g.add_counters(x, CounterType::Loyalty, 4);
                }
            }
            // A losing spell owner may leave the game with the spell.
            let spell = g.create_object_from_definition(
                &named("Vision Skeins", "vision-skeins"),
                A,
                Zone::Stack,
            );
            play(&mut g, StackEntry::new(spell, A));
            assert!(!lost(&g, active));
            assert!(lost(&g, if active == A { B } else { A }));
        }
    } else {
        for n in [2, 3] {
            let mut g = game();
            library(&mut g, A, n);
            match c.id {
                1905 => {
                    cast(&mut g, &c.def, A, vec![]);
                    assert_eq!(g.player(A).unwrap().hand.len(), n - 1);
                    assert_eq!(g.player(A).unwrap().library.len(), 1);
                }
                12443 => {
                    let id = cast(&mut g, &c.def, A, vec![]);
                    pending(&mut g, id, 1);
                    yes(&mut g);
                    assert_eq!(g.player(A).unwrap().hand.len(), n);
                }
                14219 => {
                    g.write_life_total(B, 5);
                    cast(&mut g, &c.def, A, vec![Target::Player(B)]);
                    assert_eq!((life(&g, A), life(&g, B)), (25, 0));
                    assert!(!lost(&g, B));
                }
                61531 => {
                    let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
                    g.object_mut(x).unwrap().x_value = Some(3);
                    play(&mut g, StackEntry::new(x, A).with_x(3));
                    assert_eq!(life(&g, A), 23);
                }
                _ => unreachable!(),
            }
            assert!(!lost(&g, A));
            sba(&mut g);
            assert_eq!(lost(&g, A), n < 3);
            assert_eq!(lost(&g, B), c.id == 14219);
        }
    }
}
fn prevent(c: &Case) {
    match c.id {
        30608 | 30609 => {
            let mut g = game();
            let id = put(&mut g, &c.def, A);
            g.refresh_continuous_state().unwrap();
            assert!(!g.can_lose_game(A) && !g.can_win_game(B));
            if c.id == 30609 {
                g.concede_game(A).unwrap();
                assert!(!g.player(A).unwrap().is_in_game());
            } else {
                g.write_life_total(A, -2);
                poison(&mut g, A);
                act(&mut g, A, vec![Effect::draw(1), Effect::lose_the_game()]);
                act(&mut g, B, vec![Effect::win_the_game()]);
                sba(&mut g);
                assert!(!lost(&g, A));
                g.move_object_by_effect(id, Zone::Exile).unwrap();
                sba(&mut g);
                assert!(lost(&g, A));
            }
        }
        48650 => {
            for cast_it in [true, false] {
                let mut g = game();
                let x = g.create_object_from_definition(&c.def, A, Zone::Hand);
                let id = if cast_it {
                    let k = g.object(x).unwrap().stable_id;
                    real(&mut g, x, "3bbbb");
                    resolve(&mut g);
                    g.find_object_by_stable_id(k).unwrap()
                } else {
                    g.move_object_by_effect(x, Zone::Battlefield).unwrap()
                };
                let mut q = drain(&mut g, id);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                while !g.stack.is_empty() {
                    resolve(&mut g);
                }
                assert_eq!(lost(&g, A), !cast_it);
            }
        }
        65490 => {
            for hp in [2, 3] {
                let mut g = game();
                let id = put(&mut g, &c.def, A);
                g.remove_summoning_sickness(id);
                g.write_life_total(A, hp);
                let a = ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==id));
                assert_eq!(a.is_some(), hp == 3);
                if let Some(a) = a {
                    super::myriad::act(&mut g, A, a, &mut First).unwrap();
                    assert_eq!(life(&g, A), 0);
                    sba(&mut g);
                    assert!(lost(&g, A));
                }
            }
        }
        _ => unreachable!(),
    }
}
fn damage(g: &mut GameState, t: &CombatState, id: ObjectId, first: bool) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::CombatDamage);
    let ev = execute_combat_damage_step(g, t, first);
    let mut q = TriggerQueue::new();
    queue_combat_damage_triggers(g, &ev, &mut q);
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|e| e.source == id);
    q
}
fn attack(t: &mut CombatState, id: ObjectId, p: PlayerId) {
    t.attackers.push(AttackerInfo {
        creature: id,
        target: AttackTarget::Player(p),
    });
}
fn battle(c: &Case) {
    match c.id {
        2264 | 2266 => {
            for mode in 0..3 {
                let mut g = table(c.id == 2266);
                let id = put(&mut g, &c.def, A);
                g.remove_summoning_sickness(id);
                let start = if c.id == 2266 { 30 } else { 20 };
                g.write_life_total(A, start + if mode == 0 { 14 } else { 15 });
                let mut t = CombatState::default();
                let mut q = TriggerQueue::new();
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::DeclareAttackers);
                ironsmith::apply_attacker_declarations(
                    &mut g,
                    &mut t,
                    &mut q,
                    &[ironsmith::AttackerDeclaration {
                        creature: id,
                        target: AttackTarget::Player(C),
                    }],
                )
                .unwrap();
                if mode == 1 {
                    g.move_object_by_effect(id, Zone::Graveyard).unwrap();
                }
                phase(&mut g, id, false, usize::from(mode == 2));
                if mode == 2 {
                    resolve(&mut g);
                }
                assert_eq!(lost(&g, C), mode == 2);
                assert_eq!(lost(&g, D), mode == 2 && c.id == 2266);
            }
        }
        2263 => {
            for first in [true, false] {
                let mut g = table(false);
                let id = put(&mut g, &c.def, A);
                let mut t = CombatState::default();
                let x = if first { id } else { put(&mut g, &body(), A) };
                let n = g.current_power(x).unwrap();
                g.write_life_total(B, n);
                attack(&mut t, x, B);
                let q = damage(&mut g, &t, id, first);
                assert_eq!(life(&g, B), 0);
                sba(&mut g);
                assert!(lost(&g, B));
                queue(&mut g, q, id, 1);
                resolve(&mut g);
                assert_eq!(life(&g, A), 20 + n);
                assert!(lost(&g, B));
                assert_eq!(life(&g, B), 0);
            }
        }
        63372 | 63373 => {
            let mut g = table(false);
            let id = put(&mut g, &c.def, A);
            let point = CounterType::Named("point".into());
            g.add_counters(id, point, 10);
            sba(&mut g);
            assert!(!lost(&g, B) && !lost(&g, C));
            let mut t = CombatState::default();
            for p in [B, C] {
                attack(&mut t, put(&mut g, &body(), A), p);
            }
            let q = damage(&mut g, &t, id, false);
            queue(&mut g, q, id, 2);
            resolve(&mut g);
            assert_eq!(g.counter_count(id, point), 0);
            assert_ne!(lost(&g, B), lost(&g, C));
            resolve(&mut g);
            assert_eq!(g.counter_count(id, point), 1);
            assert_ne!(lost(&g, B), lost(&g, C));
        }
        37087 | 61751 | 6760 => {
            for lethal in [false, true] {
                let mut g = game();
                g.turn.active_player = B;
                let id = put(&mut g, &c.def, A);
                let first = c.id == 37087;
                let blocker = if first {
                    id
                } else {
                    let k = put(&mut g, &body(), A);
                    assert!(g.attach_object_to_target(id, AttachmentTarget::Object(k)));
                    k
                };
                let mut d = body();
                if first {
                    d.abilities.push(ironsmith::Ability::static_ability(
                        ironsmith::StaticAbility::first_strike(),
                    ));
                }
                let mut t = CombatState::default();
                let x = put(&mut g, &d, B);
                attack(&mut t, x, A);
                t.blockers.insert(x, vec![blocker]);
                t.blocked_attackers.insert(x);
                attack(&mut t, put(&mut g, &d, B), A);
                let power = g.current_power(blocker).unwrap();
                g.write_life_total(A, if lethal { 4 } else { 5 });
                let q = damage(&mut g, &t, id, first);
                assert_eq!(q.entries.len(), 1);
                assert_eq!(life(&g, A), i32::from(!lethal));
                assert!(g.stack.is_empty());
                sba(&mut g);
                assert_eq!(lost(&g, A), lethal);
                if !lethal {
                    queue(&mut g, q, id, 1);
                    if c.id != 6760 {
                        resolve(&mut g);
                        assert_eq!(life(&g, A), 1 + power);
                    }
                }
            }
        }
        _ => unreachable!(),
    }
}
fn late(c: &Case) {
    if c.id == 14711 {
        let mut g = game();
        let id = put(&mut g, &c.def, A);
        assert!(g.attach_object_to_target(id, AttachmentTarget::Player(A)));
        library(&mut g, A, 1);
        g.write_life_total(A, 1);
        act(&mut g, A, vec![Effect::draw(1)]);
        pending(&mut g, id, 1);
        resolve(&mut g);
        sba(&mut g);
        history(&g, A, 2, 2);
        assert_eq!(life(&g, A), 1);
        assert!(!lost(&g, A));
        return;
    }
    for lethal in [false, true] {
        let mut g = game();
        let id = put(&mut g, &c.def, A);
        let mut n = 3;
        if c.id == 3468 {
            let x = put(&mut g, &body(), B);
            assert!(g.attach_object_to_target(id, AttachmentTarget::Object(x)));
            n = g.current_power(x).unwrap();
            g.write_life_total(A, n + i32::from(!lethal));
            play(
                &mut g,
                StackEntry::ability(
                    x,
                    B,
                    vec![Effect::deal_damage(n, ChooseSpec::SpecificPlayer(A))],
                ),
            );
        } else {
            g.write_life_total(A, n + i32::from(!lethal));
            cast(
                &mut g,
                &named("Lightning Bolt", "lightning-bolt"),
                A,
                vec![Target::Player(A)],
            );
        }
        let q = drain(&mut g, id);
        assert_eq!(q.entries.len(), 1);
        assert_eq!(life(&g, A), i32::from(!lethal));
        assert_eq!(g.counter_count(id, CounterType::Charge), 0);
        assert!(g.stack.is_empty());
        sba(&mut g);
        assert_eq!(lost(&g, A), lethal);
        if !lethal {
            queue(&mut g, q, id, 1);
            yes(&mut g);
            match c.id {
                2362 => assert_eq!(g.counter_count(id, CounterType::Charge), 3),
                15281 => assert_eq!(g.battlefield.len(), 4),
                _ => assert_eq!(life(&g, A), 1 + n),
            }
        }
    }
    if c.id == 65242 {
        let mut g = game();
        let id = put(&mut g, &c.def, A);
        let x = put(&mut g, &body(), B);
        for t in [Target::Object(x), Target::Player(B)] {
            cast(
                &mut g,
                &named("Lightning Bolt", "lightning-bolt"),
                A,
                vec![t],
            );
            pending(&mut g, id, 1);
            resolve(&mut g);
        }
        assert_eq!(life(&g, A), 26);
    }
}
pub(super) fn run(c: &Case) {
    if matches!(c.id, 22158 | 38652 | 65091) {
        return replacements(c);
    }
    match c.scenario.as_str() {
        "mirror" => mirror(c),
        "approach" => approach(c),
        "happily" => happily(c),
        "check" => check(c),
        "team" => team(c),
        "set" => set(c),
        "deck" => deck(c),
        "prevent" => prevent(c),
        "battle" => battle(c),
        "late" => late(c),
        _ => unreachable!(),
    }
}
