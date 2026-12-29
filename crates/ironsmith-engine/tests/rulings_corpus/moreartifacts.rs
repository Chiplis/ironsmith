//! Artifact activations and effects that survive a source leaving play.
use super::myriad::{act, fund};
use super::*;
use Target::{Object as O, Player as P};
use Zone::{Battlefield as BF, Exile, Graveyard as GY, Hand, Library};
use ironsmith::{
    AbilityKind,
    CardType::*,
    Color,
    CounterType::{Charge, Divinity, Knowledge, Plague, Soul},
    DecisionMaker, LegalAction, ManaCost,
    ManaSymbol::*,
    ObjectKind, StackEntry, StaticAbility, Step, Target, TriggerQueue, Until,
    ability::ActivatedAbilityRuntimeExt,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::{
        SelectFirstDecisionMaker as First,
        calculate_effective_mana_cost_with_chosen_targets as quote,
    },
    decisions::context::{ColorsContext, NumberContext, SelectOptionsContext, TargetsContext},
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    special_actions::perform_activate_mana_ability,
    turn::execute_untap_step_with,
};
fn real(name: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":name.to_lowercase().replace(',',"").replace(' ',"-"),"faces":[name]})).remove(0)
}
fn put(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    g.create_object_from_definition(d, A, BF)
}
fn sample(t: CardType) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Test object")
        .card_types(vec![t])
        .power_toughness(PowerToughness::fixed(2, 4))
        .mana_cost(ManaCost::from_generic(3))
        .build()
}
fn fill(g: &mut GameState, p: PlayerId, n: usize) {
    for _ in 0..n {
        g.create_object_from_definition(&sample(Creature), p, Library);
    }
}
fn steal(g: &mut GameState, s: ObjectId, recipient: PlayerId) {
    let id = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(
            id,
            recipient,
            EffectTarget::Specific(s),
            Modification::ChangeController(recipient),
        )
        .until(Until::Forever),
    );
    g.refresh_continuous_state().unwrap();
    assert_eq!(g.current_controller(s), Some(recipient));
}
fn sba(g: &mut GameState) {
    ironsmith::rules::state_based::apply_state_based_actions_with(g, &mut First).unwrap();
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn trigger(g: &mut GameState, id: ObjectId, step: Option<Step>) {
    let mut q = TriggerQueue::new();
    if let Some(t) = step {
        g.turn.phase = if t == Step::End {
            Phase::Ending
        } else {
            Phase::Beginning
        };
        g.turn.step = Some(t);
        ironsmith::generate_and_queue_step_triggers(g, &mut q);
    } else {
        try_drain_pending_trigger_events(g, &mut q).unwrap();
    }
    q.entries.retain(|e| e.source == id);
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
struct Pick {
    target: Option<Target>,
    x: u32,
}
impl DecisionMaker for Pick {
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if let Some(t) = self.target.clone() {
            assert!(c.requirements.iter().any(|r| r.legal_targets.contains(&t)));
            vec![t]
        } else {
            First.decide_targets(g, c)
        }
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        if c.is_x_value { self.x } else { c.min }
    }
}
fn action(g: &GameState, s: ObjectId, n: usize) -> LegalAction {
    let i = g
        .current_abilities(s)
        .unwrap()
        .iter()
        .enumerate()
        .filter(|(_, a)| matches!(a.kind, AbilityKind::Activated(_)))
        .nth(n)
        .unwrap()
        .0;
    LegalAction::ActivateAbility {
        source: s,
        ability_index: i,
    }
}
fn offered(g: &GameState, s: ObjectId, n: usize) -> bool {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .contains(&action(g, s, n))
}
fn activate(g: &mut GameState, s: ObjectId, n: usize, t: Option<Target>, x: u32) {
    g.turn.priority_player = Some(A);
    assert!(offered(g, s, n), "activation {n} unavailable");
    let a = action(g, s, n);
    act(g, A, a, &mut Pick { target: t, x }).unwrap();
    assert_eq!(g.stack.last().unwrap().object_id, s);
}
fn aeon(c: &Case) {
    for count in [2usize, 4] {
        let mut g = GameState::new((0..count).map(|i| i.to_string()).collect(), 20);
        g.turn.active_player = A;
        g.turn.phase = Phase::FirstMain;
        g.turn.step = None;
        g.turn.priority_player = Some(A);
        g.turn.turn_number = 2;
        for reverse in [true, false] {
            let id = put(&mut g, &c.def);
            let key = g.object(id).unwrap().stable_id;
            activate(&mut g, id, 0, None, 0);
            assert!(g.exile.contains(&g.find_object_by_stable_id(key).unwrap()));
            resolve(&mut g);
            let order: Vec<_> = (0..count).map(|n| PlayerId(n as u8)).collect();
            for (i, &p) in order.iter().enumerate() {
                let next = if reverse {
                    (i + count - 1) % count
                } else {
                    (i + 1) % count
                };
                assert_eq!(g.next_player_in_game_after(p), Some(order[next]));
            }
        }
    }
}
fn elixir(c: &Case) {
    for route in 0..5 {
        let g = &mut game();
        let owner = if route == 4 { B } else { A };
        let s = g.create_object_from_definition(&c.def, owner, BF);
        if owner == B {
            steal(g, s, A);
        }
        let key = g.object(s).unwrap().stable_id;
        for p in [A, B] {
            fill(g, p, 2);
            g.create_object_from_definition(&sample(Creature), p, GY);
        }
        fund(g, "2");
        activate(g, s, 0, None, 0);
        assert!(g.is_tapped(s) && g.battlefield.contains(&s));
        assert_eq!(g.player(A).unwrap().life, 20);
        match route {
            1 => {
                g.untap(s);
                fund(g, "2");
                activate(g, s, 0, None, 0);
                assert_eq!(g.stack.len(), 2);
                resolve(g);
            }
            2 => {
                g.move_object_by_effect(s, GY).unwrap();
            }
            3 => {
                g.move_object_by_effect(s, Exile).unwrap();
            }
            _ => (),
        }
        resolve(g);
        let after = g.find_object_by_stable_id(key).unwrap();
        assert_eq!(g.player(A).unwrap().life, if route == 1 { 30 } else { 25 });
        assert!(g.player(A).unwrap().graveyard.is_empty());
        assert_eq!(g.player(B).unwrap().graveyard.len(), 1);
        if route == 3 {
            assert!(g.exile.contains(&after));
        } else {
            assert!(g.player(owner).unwrap().library.contains(&after));
        }
        assert_eq!(
            g.player(A).unwrap().library.len(),
            if route >= 3 { 3 } else { 4 }
        );
        if owner == B {
            let shuffled: Vec<_> = g
                .turn_store
                .turn_history
                .event_records
                .iter()
                .filter_map(|e| {
                    e.event
                        .downcast::<ironsmith::events::other::ShuffleLibraryEvent>()
                })
                .map(|e| (e.player, e.shuffler))
                .collect();
            assert!(
                shuffled.contains(&(A, A)) && shuffled.contains(&(B, A)),
                "{shuffled:?}"
            );
        }
    }
}
fn folio(c: &Case) {
    for x in [1, 3] {
        let g = &mut game();
        for p in [A, B] {
            fill(g, p, 6);
        }
        let s = put(g, &c.def);
        fund(g, &(2 * x).to_string());
        activate(g, s, 0, None, x);
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        assert_eq!(g.stack[0].x_value, Some(x));
        resolve(g);
        for p in [A, B] {
            assert_eq!(g.player(p).unwrap().hand.len(), x as usize);
        }
        fund(g, "2u");
        g.turn.priority_player = Some(A);
        assert!(!offered(g, s, 1));
        g.untap(s);
        activate(g, s, 1, None, 0);
        resolve(g);
        assert_eq!(g.player(B).unwrap().graveyard.len(), x as usize);
    }
}
fn last(c: &Case) {
    for n in [1, 3] {
        let g = &mut game();
        fill(g, A, 6);
        let s = put(g, &c.def);
        let kind = match c.id {
            44960 => Soul,
            67119 => Knowledge,
            _ => Charge,
        };
        g.add_counters(s, kind.clone(), n).unwrap();
        match c.id {
            14476 | 27908 => {
                if c.id == 14476 {
                    fund(g, "1");
                }
                activate(g, s, usize::from(c.id == 14476), None, 0);
                assert!(!g.battlefield.contains(&s));
                resolve(g);
                if c.id == 14476 {
                    assert_eq!(g.player(A).unwrap().hand.len(), n as usize);
                } else {
                    assert_eq!(g.player(A).unwrap().life, 20 + n as i32);
                }
            }
            67119 => {
                trigger(g, s, Some(Step::Upkeep));
                assert_eq!(g.stack.len(), 1);
                g.move_object_by_effect(s, Exile).unwrap();
                resolve(g);
                assert_eq!(g.player(A).unwrap().hand.len(), n as usize);
            }
            _ => {
                let cmd = g.create_object_from_definition(
                    &real("Isamaru, Hound of Konda"),
                    A,
                    Zone::Command,
                );
                g.set_commander(cmd);
                g.player_mut(A).unwrap().add_commander(cmd);
                activate(g, s, 0, None, 0);
                assert_eq!(g.counter_count(s, Soul), n + 1);
                g.move_object_by_effect(s, Exile).unwrap();
                struct Keep;
                impl DecisionMaker for Keep {
                    fn decide_boolean(
                        &mut self,
                        _: &GameState,
                        c: &ironsmith::decisions::context::BooleanContext,
                    ) -> bool {
                        !c.description.contains("command zone") && c.can_accept
                    }
                }
                resolve_stack_entry_with(g, &mut Keep)
                    .unwrap()
                    .expect_complete();
                assert_eq!(g.player(A).unwrap().life, 20 - 3 * (n as i32 + 1));
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
            }
        }
    }
}
fn launcher(c: &Case) {
    for counter in [false, true] {
        let g = &mut game();
        let s = put(g, &c.def);
        g.establish_turn_start_continuous_control();
        let key = g.object(s).unwrap().stable_id;
        fund(g, "2");
        activate(g, s, 0, Some(P(B)), 0);
        assert!(!g.is_tapped(s));
        if counter {
            let t = g.stack[0].target_id();
            let stifle = g.create_object_from_definition(&real("Stifle"), A, Zone::Stack);
            g.push_to_stack(StackEntry::new(stifle, A).with_targets(vec![O(t)]));
            resolve(g);
            assert!(g.stack.is_empty());
        } else {
            fund(g, "2");
            activate(g, s, 0, Some(P(A)), 0);
            assert_eq!(g.stack.len(), 2);
            resolve(g);
            resolve(g);
        }
        for p in [A, B] {
            assert_eq!(g.player(p).unwrap().life, if counter { 20 } else { 19 });
        }
        assert!(g.battlefield.contains(&s));
        trigger(g, s, Some(Step::End));
        assert_eq!(g.stack.is_empty(), counter);
        while !g.stack.is_empty() {
            resolve(g);
        }
        assert_eq!(g.battlefield.contains(&s), counter);
        if !counter {
            assert!(
                g.player(A)
                    .unwrap()
                    .graveyard
                    .contains(&g.find_object_by_stable_id(key).unwrap())
            );
        }
    }
}
fn stylus(c: &Case) {
    for token in [false, true] {
        let g = &mut game();
        let s = put(g, &c.def);
        fill(g, A, 2);
        let a = put(g, &sample(Creature));
        let b = g.create_object_from_definition(&sample(Creature), B, BF);
        if token {
            for id in [a, b] {
                g.object_mut(id).unwrap().kind = ObjectKind::Token;
            }
        }
        let k = g.object(a).unwrap().stable_id;
        steal(g, a, B);
        steal(g, b, A);
        assert_eq!(g.object(a).unwrap().owner, A);
        struct Owner(ObjectId, ObjectId);
        impl DecisionMaker for Owner {
            fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
                let choices = &c.requirements[0].legal_targets;
                assert!(choices.contains(&O(self.0)) && !choices.contains(&O(self.1)));
                vec![O(self.0)]
            }
        }
        let ability = action(g, s, 0);
        act(g, A, ability, &mut Owner(a, b)).unwrap();
        resolve(g);
        let after = g.find_object_by_stable_id(k).unwrap();
        assert_eq!(g.player(A).unwrap().library[0], after);
        sba(g);
        assert_eq!(
            g.player(A).unwrap().library.len(),
            if token { 2 } else { 3 }
        );
        assert!(g.battlefield.contains(&b));
    }
}
fn divine(c: &Case) {
    let g = &mut game();
    let s = put(g, &c.def);
    let recipient = match c.id {
        66465 => real("Myojin of Cleansing Fire"),
        66467 => c.def.clone(),
        _ => sample(Artifact),
    };
    let id = if c.id == 66467 {
        g.create_object_from_definition(&recipient, B, BF)
    } else {
        put(g, &recipient)
    };
    let other = creature(g, "Unmarked", 2, 3);
    assert_eq!(g.counter_count(id, Divinity), 0);
    fund(g, "4");
    activate(g, s, 0, Some(O(id)), 0);
    resolve(g);
    assert_eq!(g.counter_count(id, Divinity), 1);
    assert!(g.object_has_ability(id, &StaticAbility::indestructible()));
    assert!(!g.object_has_ability(other, &StaticAbility::indestructible()));
    if c.id == 66465 {
        activate(g, id, 0, None, 0);
        assert_eq!(g.counter_count(id, Divinity), 0);
        resolve(g);
        assert!(!g.battlefield.contains(&other));
    } else {
        g.move_object_by_effect(s, Exile).unwrap();
        g.refresh_continuous_state().unwrap();
        assert_eq!(g.counter_count(id, Divinity), 1);
        assert_eq!(
            g.object_has_ability(id, &StaticAbility::indestructible()),
            c.id == 66467
        );
    }
}
struct TypeChoice(&'static str);
impl DecisionMaker for TypeChoice {
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(o) = c
            .options
            .iter()
            .find(|o| o.legal && o.description.eq_ignore_ascii_case(self.0))
        {
            vec![o.index]
        } else {
            First.decide_options(g, c)
        }
    }
    fn decide_objects(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::SelectObjectsContext,
    ) -> Vec<ObjectId> {
        First.decide_objects(g, c)
    }
}
fn matrix(c: &Case) {
    for alt in [false, true] {
        let g = &mut game();
        put(g, &c.def);
        if c.id == 62511 && alt {
            put(g, &c.def);
        }
        let mut d = sample(Creature);
        d.card.card_types.push(Artifact);
        let multi = put(g, &d);
        let a = if c.id == 62952 && alt {
            put(g, &real("Mana Vault"))
        } else {
            put(g, &sample(Artifact))
        };
        let b = put(g, &sample(Creature));
        let land = put(g, &sample(Land));
        let ids = [a, b, multi, land];
        for x in ids {
            g.tap(x);
        }
        if c.id == 62953 && alt {
            put(g, &real("Imi Statue"));
        }
        g.turn.phase = Phase::Beginning;
        g.turn.step = Some(Step::Untap);
        let creatures = c.id == 62954 && alt;
        execute_untap_step_with(
            g,
            &mut TypeChoice(if creatures { "Creature" } else { "Artifact" }),
        )
        .unwrap();
        let untapped = ids.iter().filter(|&&i| !g.is_tapped(i)).count();
        match c.id {
            62511 => assert_eq!(untapped, 2),
            62953 if alt => {
                assert_eq!(untapped, 1);
                assert_ne!(g.is_tapped(multi), g.is_tapped(a));
            }
            _ => {
                assert!(!g.is_tapped(multi));
                assert_eq!(g.is_tapped(b), !creatures);
                assert_eq!(g.is_tapped(a), creatures || (c.id == 62952 && alt));
                assert!(g.is_tapped(land));
            }
        }
    }
}
fn price(c: &Case) {
    for owner in [A, B] {
        let g = &mut game();
        g.create_object_from_definition(&c.def, owner, BF);
        for p in [A, B] {
            for t in [Creature, Instant] {
                let id = g.create_object_from_definition(&sample(t), p, Hand);
                let o = g.object(id).unwrap();
                let base = o.mana_cost_owned().unwrap();
                let cost = quote(g, p, o, &base, &[]);
                let n = if c.id == 61468 {
                    4
                } else if owner == p && t == Creature {
                    1
                } else {
                    3
                };
                assert_eq!(cost.generic_mana_total(), n);
            }
        }
    }
}
fn memory(c: &Case) {
    for p in [A, B] {
        for use_it in [false, true] {
            let g = &mut game();
            put(g, &c.def);
            let mut d = real("Whispers of the Muse");
            d.card.mana_cost = Some(ManaCost::from_symbols(vec![Generic(3), Blue]));
            let id = g.create_object_from_definition(&d, p, Hand);
            if use_it {
                let o = g.object_mut(id).unwrap();
                o.optional_costs_paid = ironsmith::OptionalCostsPaid::from_costs(&o.optional_costs);
                o.optional_costs_paid.pay_times(0, 1);
            }
            let base = ManaCost::from_symbols(vec![Generic(if use_it { 8 } else { 3 }), Blue]);
            let price = quote(g, p, g.object(id).unwrap(), &base, &[]);
            assert_eq!(price.generic_mana_total(), if use_it { 6 } else { 3 });
            assert_eq!(
                price.reduce_generic(100),
                ManaCost::from_symbols(vec![Blue])
            );
        }
    }
}
fn tether(c: &Case) {
    for tapped in [false, true] {
        let g = &mut game();
        let s = put(g, &c.def);
        let x = g.create_object_from_definition(&sample(Creature), B, BF);
        if tapped {
            g.tap(x);
        }
        fund(g, if c.id == 16706 { "6" } else { "2" });
        let original = offered(g, s, 0);
        if c.id == 20985 && !original {
            // Distinguish a pre-announcement X=0 filter from the untap ruling.
            let zero = creature(g, "Zero", 0, 2);
            assert!(
                offered(g, s, 0),
                "no Lyre activation even with a zero-power creature"
            );
            activate(g, s, 0, Some(O(x)), 2);
            assert!(!g.is_tapped(zero));
        } else {
            activate(g, s, 0, Some(O(x)), if c.id == 16706 { 0 } else { 2 });
        }
        resolve(g);
        assert!(g.is_tapped(s) && g.is_tapped(x));
        g.untap(s);
        assert!(g.is_tapped(x));
        assert!(
            original,
            "Lyre offered only after adding a zero-power alternative"
        );
    }
}
fn coils(c: &Case) {
    for x in [0, 2] {
        let g = &mut game();
        let s = put(g, &c.def);
        let k = g.object(s).unwrap().stable_id;
        fund(g, &(x + 1).to_string());
        activate(g, s, 0, None, x);
        resolve(g);
        assert!(g.current_is_creature(s));
        assert_eq!(g.current_toughness(s), Some(x as i32));
        sba(g);
        assert_eq!(
            g.player(A)
                .unwrap()
                .graveyard
                .contains(&g.find_object_by_stable_id(k).unwrap()),
            x == 0
        );
    }
}
fn tap(g: &mut GameState, id: ObjectId, which: usize, dm: &mut dyn DecisionMaker) {
    g.remove_summoning_sickness(id);
    assert!(!g.is_tapped(id));
    let idx = g
        .current_abilities(id)
        .unwrap()
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match &a.kind {
            AbilityKind::Activated(a) if a.is_runtime_mana_ability(g, id, A) => Some(i),
            _ => None,
        })
        .nth(which)
        .expect("mana ability");
    let before = g.stack.len();
    perform_activate_mana_ability(g, A, id, idx, dm).unwrap();
    assert_eq!(g.stack.len(), before);
    if g.battlefield.contains(&id) {
        assert!(g.is_tapped(id));
    }
}
struct Colors {
    colors: Vec<Color>,
}
impl DecisionMaker for Colors {
    fn decide_colors(&mut self, g: &GameState, c: &ColorsContext) -> Vec<Color> {
        assert!(g.player(A).unwrap().hand.is_empty());
        self.colors.drain(..c.count as usize).collect()
    }
}
fn mana(c: &Case) {
    if c.id == 18001 {
        for symbol in [White, Blue, Black, Red, Green, Colorless] {
            let g = &mut game();
            let id = put(g, &c.def);
            g.player_mut(A).unwrap().mana_pool.add(symbol, 5);
            tap(g, id, 0, &mut First);
            assert_eq!(g.player(A).unwrap().mana_pool.amount(symbol), 4);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 4);
        }
    } else if c.id == 35255 || c.id == 35256 {
        for symbol in [White, Blue, Black, Red, Green, Colorless] {
            let g = &mut game();
            let id = put(g, &c.def);
            g.player_mut(A).unwrap().mana_pool.add(symbol, 1);
            activate(g, id, 0, None, 0);
            resolve(g);
            assert_eq!(g.counter_count(id, Charge), 1);
            g.remove_counters(id, Charge, 1, None, None).unwrap();
            g.add_counters(id, Charge, 1).unwrap();
            g.untap(id);
            tap(g, id, 0, &mut First);
            assert_eq!(g.player(A).unwrap().mana_pool.amount(symbol), 1);
            assert_eq!(g.counter_count(id, Charge), 0);
        }
        if c.id == 35255 {
            let g = &mut game();
            let id = put(g, &c.def);
            g.add_counters(id, Charge, 1).unwrap();
            tap(g, id, 0, &mut First);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            assert_eq!(g.counter_count(id, Charge), 0);
        }
    } else {
        for mixed in [false, true] {
            let g = &mut game();
            fill(g, A, 1);
            let s = put(g, &c.def);
            fund(g, "2");
            let mut dm = Colors {
                colors: vec![Color::Red, if mixed { Color::Blue } else { Color::Red }],
            };
            tap(g, s, 0, &mut dm);
            assert!(dm.colors.is_empty());
            let pool = &g.player(A).unwrap().mana_pool;
            assert_eq!((pool.red, pool.blue), if mixed { (1, 1) } else { (2, 0) });
            assert!(g.player(A).unwrap().hand.is_empty());
            let mut q = TriggerQueue::new();
            try_drain_pending_trigger_events(g, &mut q).unwrap();
            put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
            assert_eq!(g.stack.len(), 1);
            resolve(g);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
    }
}
fn boiler(c: &Case) {
    if c.id == 49275 {
        for n in [0, 1] {
            let g = &mut game();
            let s = put(g, &c.def);
            if n > 0 {
                g.add_counters(s, Plague, n).unwrap();
            }
            fund(g, "1bg");
            activate(g, s, 0, None, 0);
            assert_eq!(g.counter_count(s, Plague), n);
            let announced = g.stack[0].chosen_modes.clone();
            struct Remove;
            impl DecisionMaker for Remove {
                fn decide_options(
                    &mut self,
                    g: &GameState,
                    c: &SelectOptionsContext,
                ) -> Vec<usize> {
                    if let Some(o) = c
                        .options
                        .iter()
                        .find(|o| o.legal && o.description.to_lowercase().contains("remove"))
                    {
                        vec![o.index]
                    } else {
                        First.decide_options(g, c)
                    }
                }
                fn decide_boolean(
                    &mut self,
                    _: &GameState,
                    c: &ironsmith::decisions::context::BooleanContext,
                ) -> bool {
                    c.can_accept && c.description.to_lowercase().contains("remove")
                }
            }
            resolve_stack_entry_with(g, &mut Remove)
                .unwrap()
                .expect_complete();
            assert_eq!(g.counter_count(s, Plague), 1 - n, "announced {announced:?}");
            assert!(
                announced.as_ref().is_none_or(Vec::is_empty),
                "announced {announced:?}"
            );
        }
    } else {
        for remove in [false, true] {
            let g = &mut game();
            let s = put(g, &c.def);
            let a = put(g, &sample(Creature));
            let b = put(g, &sample(Land));
            g.add_counters(s, Plague, 3).unwrap();
            let (entries, active) = ironsmith::triggers::check_state_triggers(g, &[]);
            *g.effect_store.active_state_trigger_conditions = active;
            let mut q = TriggerQueue::new();
            for e in entries {
                if e.source == s {
                    q.add(e);
                }
            }
            put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
            assert_eq!(g.stack.len(), 1);
            assert!(g.battlefield.contains(&s));
            if remove {
                g.move_object_by_effect(s, Exile).unwrap();
            } else {
                g.remove_counters(s, Plague, 1, None, None).unwrap();
            }
            resolve(g);
            assert!(!g.battlefield.contains(&s));
            assert!(g.battlefield.contains(&b));
            assert_eq!(g.battlefield.contains(&a), remove);
            assert_eq!(
                g.player(A).unwrap().graveyard.len(),
                if remove { 0 } else { 2 }
            );
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "aeon" => aeon(c),
        "elixir" => elixir(c),
        "folio" => folio(c),
        "last" => last(c),
        "launcher" => launcher(c),
        "stylus" => stylus(c),
        "divinity" => divine(c),
        "matrix" => matrix(c),
        "price" => price(c),
        "memory" => memory(c),
        "tether" => tether(c),
        "coils" => coils(c),
        "mana" => mana(c),
        "boiler" => boiler(c),
        _ => unreachable!(),
    }
}
