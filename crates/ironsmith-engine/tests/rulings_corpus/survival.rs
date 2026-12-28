//! Compare different main phase ordinals and the state of the same object at
//! trigger time, at resolution, and immediately before a zone change.
use super::*;
use ironsmith::{
    ChooseSpec, DecisionMaker, Effect, EffectContext, EffectExecutor, ManaSymbol, PlayerFilter,
    StackEntry, Step, Subtype, Supertype, Target, TriggerQueue,
    decisions::context::{BooleanContext, SelectObjectsContext, TargetsContext, ViewCardsContext},
    effects::{GainLifeEffect, LoseLifeEffect},
    game_loop::{
        add_lore_counters_and_check_chapters, put_triggers_on_stack_with_dm,
        resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    static_abilities::StaticAbilityId as K,
};
#[derive(Default)]
struct Pick {
    answers: usize,
    seen: Vec<ObjectId>,
    public: Vec<ObjectId>,
    decline: bool,
}
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        self.answers += 1;
        self.answers == 1 || !self.decline
    }
    fn view_cards(
        &mut self,
        _: &GameState,
        p: PlayerId,
        cards: &[ObjectId],
        view: &ViewCardsContext,
    ) {
        if p == B && view.public {
            self.public.extend_from_slice(cards);
        }
        if p == A {
            self.seen.extend_from_slice(cards);
        }
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|o| o.legal)
            .take(1)
            .map(|o| o.id)
            .collect()
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        c.requirements
            .iter()
            .flat_map(|r| r.legal_targets.iter().take(r.min_targets.max(1)).copied())
            .collect()
    }
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut Pick::default())
        .unwrap()
        .expect_complete();
}
fn stack(g: &mut GameState, q: &mut TriggerQueue) {
    put_triggers_on_stack_with_dm(g, q, &mut Pick::default()).unwrap();
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn step(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
fn upkeep(g: &mut GameState) -> TriggerQueue {
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Upkeep);
    g.mark_upkeep_began(g.turn.active_player);
    g.turn_store.upkeep_steps_started_this_turn += 1;
    step(g)
}
fn main_phase(g: &mut GameState, id: ObjectId) -> TriggerQueue {
    g.turn.phase = if g.turn_store.main_phases_started_this_turn == 0 {
        Phase::FirstMain
    } else {
        Phase::NextMain
    };
    g.turn.step = None;
    g.mark_main_phase_started();
    let mut q = step(g);
    q.entries.retain(|e| e.source == id);
    q
}
fn marker(ty: CardType) -> CardDefinition {
    let b = CardDefinitionBuilder::new(CardId::new(), "Marker").card_types(vec![ty]);
    if ty == CardType::Creature {
        b.power_toughness(PowerToughness::fixed(2, 3)).build()
    } else {
        b.build()
    }
}
fn land(g: &mut GameState, z: Zone) -> ObjectId {
    g.create_object_from_definition(&marker(CardType::Land), A, z)
}
fn survival(c: &Case) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let subject = c.name.as_str();
    let field = land(&mut g, Zone::Battlefield);
    let body = marker(CardType::Creature);
    if subject == "Kona, Rescue Beastie" {
        g.create_object_from_definition(&body, A, Zone::Hand);
    }
    if subject == "Savior of the Small" {
        g.create_object_from_definition(&body, A, Zone::Graveyard);
    }
    for _ in 0..7 {
        if subject == "Rip, Spawn Hunter" || c.scenario == "empty" {
            g.create_object_from_definition(&body, A, Zone::Library);
        } else {
            land(&mut g, Zone::Library);
        }
    }
    g.tap(id);
    assert!(main_phase(&mut g, id).entries.is_empty());
    let mut late = g.clone();
    late.untap(id);
    assert!(main_phase(&mut late, id).entries.is_empty());
    late.tap(id);
    assert!(pending(&mut late).entries.is_empty());
    let mut q = main_phase(&mut g, id);
    assert_eq!(q.entries.len(), 1);
    stack(&mut g, &mut q);
    assert_eq!(g.stack.len(), 1);
    let mut later = g.clone();
    for _ in 0..2 {
        assert!(main_phase(&mut later, id).entries.is_empty());
    }
    let before_hand = g.player(A).unwrap().hand.len();
    // Departure is a distinct LKI ruling. Keep the timing, live-source
    // and duration cases independently observable even if LKI is broken.
    let departure = c.comment.contains("leaves the battlefield before") || c.id == 54129;
    for (tapped, removed) in [(false, false), (true, false), (false, true), (true, true)] {
        if removed && !departure {
            continue;
        }
        let mut h = g.clone();
        if !tapped {
            h.untap(id);
        }
        if subject == "Rip, Spawn Hunter" {
            h.add_counters(id, CounterType::PlusOnePlusOne, 1).unwrap();
        }
        let power = h.current_power(id).unwrap();
        if removed {
            h.move_object_by_effect(id, Zone::Exile).unwrap();
        }
        let before = h.battlefield.len();
        let mut dm = Pick::default();
        resolve_stack_entry_with(&mut h, &mut dm)
            .unwrap()
            .expect_complete();
        let n = usize::from(tapped);
        let player = h.player(A).unwrap();
        match subject {
            "Acrobatic Cheerleader" | "Reluctant Role Model" => {
                if removed {
                    assert_eq!(h.battlefield.len(), before);
                    assert_eq!(
                        h.object(field)
                            .unwrap()
                            .counters
                            .counts()
                            .values()
                            .sum::<u32>(),
                        0
                    );
                } else {
                    assert_eq!(
                        h.object(id)
                            .unwrap()
                            .counters
                            .counts()
                            .values()
                            .sum::<u32>(),
                        n as u32
                    );
                }
            }
            "Cautious Survivor" => assert_eq!(player.life, 20 + 2 * n as i32),
            "Cynical Loner" => assert_eq!(player.graveyard.len(), n),
            "Defiant Survivor" => {
                assert_eq!(player.graveyard.len(), n);
                assert_eq!(
                    h.battlefield
                        .iter()
                        .filter(|&&x| h.is_manifested(x))
                        .count(),
                    n
                );
            }
            "Glimmer Seeker" => assert_eq!(
                h.battlefield
                    .iter()
                    .filter(|&&x| h.current_has_subtype(x, Subtype::Glimmer))
                    .count(),
                n
            ),
            "House Cartographer" if c.scenario == "empty" => {
                assert_eq!(player.hand.len(), 0);
                assert_eq!(player.library.len(), 7);
            }
            "House Cartographer" | "Savior of the Small" => assert_eq!(player.hand.len(), n),
            "Kona, Rescue Beastie" => {
                assert_eq!(player.hand.len(), before_hand - n);
                assert_eq!(h.battlefield.len(), before + n);
            }
            "Rip, Spawn Hunter" => {
                assert_eq!(player.hand.len(), n);
                if c.scenario == "rip" {
                    let reveal = dm.public.len();
                    assert_eq!(reveal, n * power as usize);
                }
            }
            "Rootwise Survivor" => {
                assert_eq!(h.current_is_creature(field), tapped);
                assert_eq!(
                    h.counter_count(field, CounterType::PlusOnePlusOne),
                    3 * n as u32
                );
                if tapped {
                    h.next_turn();
                    h.refresh_continuous_state().unwrap();
                    assert!(h.current_is_creature(field));
                }
            }
            _ => unreachable!(),
        }
    }
}
fn once(c: &Case) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    g.tap(id);
    main_phase(&mut g, id);
    let mut q = main_phase(&mut g, id);
    assert_eq!(q.entries.len(), 1);
    stack(&mut g, &mut q);
    let src = g.new_object_id();
    let target_id = g.stack[0].target_id();
    g.push_to_stack(
        StackEntry::ability(
            src,
            B,
            vec![Effect::counter_activated_or_triggered_ability()],
        )
        .with_targets(vec![Target::Object(target_id)]),
    );
    resolve(&mut g);
    assert!(g.stack.is_empty());
    g.next_turn();
    g.next_turn();
    g.tap(id);
    main_phase(&mut g, id);
    assert!(main_phase(&mut g, id).entries.is_empty());
    let e = g.move_object_by_effect(id, Zone::Exile).unwrap();
    let new = g.move_object_by_effect(e, Zone::Battlefield).unwrap();
    g.next_turn();
    g.next_turn();
    g.tap(new);
    main_phase(&mut g, new);
    assert_eq!(main_phase(&mut g, new).entries.len(), 1);
}
fn kinship(c: &Case) {
    for matched in [false, true] {
        let mut g = game();
        let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let other = marker(CardType::Land);
        let top = g.create_object_from_definition(
            if matched { &c.def } else { &other },
            A,
            Zone::Library,
        );
        let mut q = upkeep(&mut g);
        assert_eq!(q.entries.len(), 1);
        assert_eq!(q.entries[0].source, id);
        stack(&mut g, &mut q);
        let mut look = Pick {
            decline: true,
            ..Default::default()
        };
        resolve_stack_entry_with(&mut g, &mut look)
            .unwrap()
            .expect_complete();
        assert_eq!(look.answers, 1 + usize::from(matched));
        assert_eq!(look.seen, vec![top]);
        assert_eq!(g.player(A).unwrap().library.last(), Some(&top));
        assert!(g.public_card_reveals().next().is_none());
    }
}
fn story(c: &Case) {
    let mut g = game();
    let legend = CardDefinitionBuilder::new(CardId::new(), "Legend")
        .card_types(vec![CardType::Artifact])
        .supertypes(vec![Supertype::Legendary])
        .build();
    let art = marker(CardType::Artifact);
    let first = g.create_object_from_definition(&legend, A, Zone::Battlefield);
    let second = g.create_object_from_definition(&art, A, Zone::Battlefield);
    let third = g.create_object_from_definition(&art, A, Zone::Battlefield);
    g.refresh_continuous_state().unwrap();
    assert!(!g.has_enduring_story(A));
    g.move_object_by_effect(third, Zone::Exile).unwrap();
    if c.id == 6229 {
        let hand = g.create_object_from_definition(&c.def, A, Zone::Hand);
        let stable = g.object(hand).unwrap().stable_id;
        let entry = g
            .move_object_with_etb_processing(hand, Zone::Battlefield)
            .unwrap();
        assert!(!entry.pending && entry.programs.is_empty());
        let ironsmith::events::processing::EventOutcome::Proceed(result) = entry.original else {
            panic!("Bifur did not enter")
        };
        g.refresh_continuous_state().unwrap();
        let id = g.find_object_by_stable_id(stable).unwrap();
        assert_eq!(result.new_id, id);
        assert!(g.has_enduring_story(A));
        assert_eq!(
            pending(&mut g)
                .entries
                .iter()
                .filter(|e| e.source == id)
                .count(),
            2
        );
    } else {
        g.move_object_by_effect(second, Zone::Exile).unwrap();
        let storied = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        g.refresh_continuous_state().unwrap();
        assert!(!g.has_enduring_story(A));
        let duplicate = g.create_object_from_definition(&legend, A, Zone::Battlefield);
        g.refresh_continuous_state().unwrap();
        assert!(g.has_enduring_story(A) && !g.has_enduring_story(B));
        assert!(g.stack.is_empty());
        // The general SBA helper explicitly excludes legend decisions.
        assert_eq!(
            ironsmith::rules::state_based::get_legend_rule_specs(&g).len(),
            1
        );
        ironsmith::rules::state_based::apply_legend_rule_choice(&mut g, first).unwrap();
        assert_ne!(
            g.battlefield.contains(&first),
            g.battlefield.contains(&duplicate)
        );
        assert!(g.has_enduring_story(A));
        g.move_object_by_effect(storied, Zone::Exile).unwrap();
        g.next_turn();
        assert!(g.has_enduring_story(A));
    }
}

fn saga(c: &Case) {
    let mut g = game();
    let d = if c.id == 21366 { &c.faces[1] } else { &c.def };
    let id = g.create_object_from_definition(d, A, Zone::Battlefield);
    assert!(g.current_is_creature(id) && g.current_has_subtype(id, Subtype::Saga));
    let by_text: &[K] = match c.id {
        63729 => &[K::Menace],
        63739 | 63907 | 63946 => &[K::Flying],
        63779 => &[K::Flying, K::Haste],
        63835 => &[K::Flying, K::Lifelink],
        63851 => &[K::FirstStrike],
        63861 => &[K::Indestructible],
        63871 => &[K::Trample, K::Haste],
        63896 => &[K::Haste],
        63935 => &[K::Reach, K::Trample],
        63957 => &[K::Vigilance],
        _ => &[],
    };
    let last = match c.id {
        63729 | 63739 | 63760 | 63779 | 63780 | 63790 | 63824 | 63825 | 63835 | 63946 | 63957 => 4,
        63861 => 5,
        _ => 3,
    };
    for n in 1..=last {
        let mut q = TriggerQueue::new();
        add_lore_counters_and_check_chapters(&mut g, id, 1, &mut q).unwrap();
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        assert_eq!(g.counter_count(id, CounterType::Lore), n);
        assert_eq!(q.entries.len(), 1);
        assert!(
            q.entries[0]
                .ability
                .trigger
                .saga_chapters()
                .unwrap()
                .contains(&n)
        );
        for &keyword in by_text {
            assert!(g.current_has_static_ability_id(id, keyword));
        }
        if c.id == 63880 {
            assert_eq!(
                ironsmith::targeting::get_ward_cost(&g, id, B)
                    .unwrap()
                    .cost
                    .mana_cost()
                    .unwrap()
                    .mana_value(),
                2
            );
        }
        if c.scenario == "mana"
            && match c.id {
                21366 => n == 2,
                63780 => n >= 2,
                _ => n >= 3,
            }
        {
            stack(&mut g, &mut q);
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            if c.id == 63825 {
                let mut paid = g.clone();
                resolve(&mut paid);
                assert_eq!(paid.player(A).unwrap().mana_pool.total(), 1);
            }
            let response = CardDefinitionBuilder::new(CardId::new(), "Counter ability")
                .card_types(vec![CardType::Instant])
                .with_spell_effect(vec![Effect::counter_activated_or_triggered_ability()])
                .build();
            let target = g.stack[0].target_id();
            let x = g.create_object_from_definition(&response, B, Zone::Stack);
            g.push_to_stack(StackEntry::new(x, B).with_targets(vec![Target::Object(target)]));
            resolve(&mut g);
            assert!(g.stack.is_empty());
        }
    }
}
fn life(g: &mut GameState, who: PlayerId, n: i32) {
    let mut ctx = EffectContext::new_default(g.new_object_id(), who);
    let out = if n > 0 {
        GainLifeEffect::you(n).execute(g, &mut ctx)
    } else {
        LoseLifeEffect::new(-n, ChooseSpec::Player(PlayerFilter::You)).execute(g, &mut ctx)
    }
    .unwrap();
    for event in out.events {
        g.queue_trigger_event(event.provenance(), event);
    }
    pending(g);
}
fn phases(c: &Case) {
    let mut g = if matches!(c.id, 24480 | 44836) {
        let mut h = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
        h.turn.active_player = A;
        h
    } else {
        game()
    };
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    if c.scenario == "pre" {
        if c.id == 1834 {
            g.add_counters(id, CounterType::Charge, 2).unwrap();
        }
        let mut q = main_phase(&mut g, id);
        assert_eq!(q.entries.len(), 1);
        stack(&mut g, &mut q);
        resolve(&mut g);
        assert_eq!(
            g.player(A).unwrap().mana_pool.total(),
            if c.id == 1834 { 2 } else { 1 }
        );
        for _ in 0..3 {
            assert!(main_phase(&mut g, id).entries.is_empty());
        }
    } else if c.scenario == "gain" {
        for n in [0, 1, 2, 3, 7] {
            let mut h = g.clone();
            if c.id == 60844 {
                h.move_object_by_effect(id, Zone::Exile).unwrap();
            }
            if n > 0 {
                life(&mut h, A, n);
            }
            let src = if c.id == 60844 {
                h.create_object_from_definition(&c.def, A, Zone::Battlefield)
            } else {
                id
            };
            assert!(main_phase(&mut h, src).entries.is_empty());
            assert_eq!(
                main_phase(&mut h, src).entries.len(),
                usize::from(n >= if c.id == 56607 { 2 } else { 3 })
            );
        }
    } else {
        if c.name == "Shadow of the Second Sun" {
            assert!(g.attach_object_to_target(id, AttachmentTarget::Player(A)));
        }
        if c.id == 5893 {
            g.turn.active_player = B;
            g.turn.priority_player = Some(B);
        }
        assert!(main_phase(&mut g, id).entries.is_empty());
        life(&mut g, B, -2);
        if c.id == 44840 {
            life(&mut g, B, 8);
            assert_eq!(g.player(B).unwrap().life, 26);
        }
        if matches!(c.id, 24480 | 44836) {
            g.mark_player_lost(B).unwrap();
        }
        if matches!(c.id, 24481 | 44837) {
            let mut absent = g.clone();
            absent.move_object_by_effect(id, Zone::Exile).unwrap();
            assert!(main_phase(&mut absent, id).entries.is_empty());
        }
        for _ in 0..4 {
            land(&mut g, Zone::Library);
        }
        for i in 0..3 {
            let mut q = main_phase(&mut g, id);
            assert_eq!(q.entries.len(), 1);
            if i == 0 {
                stack(&mut g, &mut q);
                resolve(&mut g);
                if c.name == "Neheb, the Eternal" || c.name == "Belbe, Corrupted Observer" {
                    assert_eq!(g.player(g.turn.active_player).unwrap().mana_pool.total(), 2);
                }
                if c.name == "Florian, Voldaren Scion" {
                    assert_eq!(g.player(A).unwrap().library.len(), 3);
                }
            }
        }
    }
}
fn earlier(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        if yes {
            if c.id == 46345 {
                life(&mut g, A, 2);
            } else {
                let victim = creature(&mut g, "Original", 1, 1);
                let source = g.new_object_id();
                g.push_to_stack(StackEntry::ability(
                    source,
                    B,
                    vec![Effect::destroy(ChooseSpec::SpecificObject(victim))],
                ));
                resolve(&mut g);
                pending(&mut g);
            }
        }
        let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        g.turn.phase = Phase::Ending;
        g.turn.step = Some(Step::End);
        assert_eq!(
            step(&mut g)
                .entries
                .iter()
                .filter(|e| e.source == id)
                .count(),
            usize::from(yes)
        );
    }
}
fn pact(c: &Case) {
    for success in [false, true] {
        let mut g = game();
        let mut targets = vec![];
        if matches!(c.id, 47702 | 47703) {
            let d = CardDefinitionBuilder::new(CardId::new(), "Uncounterable")
                .card_types(vec![CardType::Instant])
                .with_ability(ironsmith::Ability::static_ability(
                    ironsmith::StaticAbility::uncounterable(),
                ))
                .build();
            let target = g.create_object_from_definition(&d, B, Zone::Stack);
            g.push_to_stack(StackEntry::new(target, B));
            targets.push(Target::Object(target));
        }
        let src = g.create_object_from_definition(&c.def, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(src, A).with_targets(targets));
        if !success {
            let counter = g.new_object_id();
            g.push_to_stack(StackEntry::ability(
                counter,
                B,
                vec![Effect::counter(ChooseSpec::SpecificObject(src))],
            ));
        }
        resolve(&mut g);
        if matches!(c.id, 47702 | 47703) {
            assert_eq!(g.stack.len(), 1);
            resolve(&mut g);
        }
        if success && c.id == 47709 {
            let giant = g.battlefield.as_slice()[0];
            g.move_object_by_effect(giant, Zone::Graveyard).unwrap();
        }
        g.next_turn();
        g.next_turn();
        g.turn.phase = Phase::Beginning;
        g.turn.step = Some(Step::Upkeep);
        let event = ironsmith::triggers::generate_step_trigger_events(&g).unwrap();
        assert_eq!(
            ironsmith::triggers::check_delayed_triggers(&mut g, &event).len(),
            usize::from(success)
        );
    }
}
fn extra(c: &Case) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    if c.scenario == "echo" {
        assert_eq!(upkeep(&mut g).entries.len(), 1);
        assert!(upkeep(&mut g).entries.is_empty());
        g.set_current_controller(id, B).unwrap();
        g.set_current_controller(id, A).unwrap();
        assert_eq!(upkeep(&mut g).entries.len(), 1);
    } else if c.scenario == "remora" {
        for n in 1..=3 {
            let mut q = upkeep(&mut g);
            assert_eq!(q.entries.len(), 1);
            stack(&mut g, &mut q);
            g.player_mut(A)
                .unwrap()
                .mana_pool
                .add(ManaSymbol::Colorless, n);
            resolve(&mut g);
            assert!(g.battlefield.contains(&id));
            assert_eq!(g.counter_count(id, CounterType::Age), n);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        }
    } else if c.scenario == "etb" {
        let src = g.create_object_from_definition(&c.def, B, Zone::Hand);
        let stable = g.object(src).unwrap().stable_id;
        let entry = g
            .move_object_with_etb_processing(src, Zone::Battlefield)
            .unwrap();
        assert!(!entry.pending && entry.programs.is_empty());
        let ironsmith::events::processing::EventOutcome::Proceed(result) = entry.original else {
            panic!("Ally did not enter")
        };
        let ally = g.find_object_by_stable_id(stable).unwrap();
        assert_eq!(result.new_id, ally);
        assert_eq!(g.counter_count(ally, CounterType::PlusOnePlusOne), 0);
        let mut q = pending(&mut g);
        stack(&mut g, &mut q);
        resolve(&mut g);
        assert_eq!(g.counter_count(ally, CounterType::PlusOnePlusOne), 1);
    } else {
        g.move_object_by_effect(id, Zone::Exile).unwrap();
        let n = if c.id == 47918 { 2 } else { 1 };
        for _ in 0..n {
            let spell = g.create_object_from_definition(&c.def, A, Zone::Stack);
            let stable = g.object(spell).unwrap().stable_id;
            g.push_to_stack(StackEntry::new(spell, A).with_targets(vec![Target::Player(A)]));
            resolve(&mut g);
            let aura = g.find_object_by_stable_id(stable).unwrap();
            assert_eq!(
                g.object(aura).unwrap().attached_to,
                Some(AttachmentTarget::Player(A))
            );
        }
        let defs =
            super::subject(&json!({"route":"orcish-hellraiser","faces":["Orcish Hellraiser"]}));
        let echo = g.create_object_from_definition(&defs[0], A, Zone::Battlefield);
        let defs = super::subject(&json!({"route":"verdant-force","faces":["Verdant Force"]}));
        let witness = g.create_object_from_definition(&defs[0], A, Zone::Battlefield);
        let mut q = upkeep(&mut g);
        assert_eq!(q.entries.len(), n + 2);
        q.entries
            .retain(|e| e.source != echo && e.source != witness);
        stack(&mut g, &mut q);
        for _ in 0..n {
            resolve(&mut g);
        }
        assert_eq!(
            g.turn_store
                .added_steps
                .iter()
                .filter(|s| s.step == Step::Upkeep)
                .count(),
            n
        );
        for _ in 0..n {
            let q = upkeep(&mut g);
            assert_eq!(q.entries.len(), 1);
            assert_eq!(q.entries[0].source, witness);
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "survival" | "empty" | "permanent" | "rip" => survival(c),
        "once" => once(c),
        "kinship" => kinship(c),
        "story" => story(c),
        "saga" | "mana" => saga(c),
        "pre" | "post" | "gain" => phases(c),
        "earlier" => earlier(c),
        "pact" => pact(c),
        "echo" | "remora" | "haze" | "etb" => extra(c),
        _ => unreachable!(),
    }
}
