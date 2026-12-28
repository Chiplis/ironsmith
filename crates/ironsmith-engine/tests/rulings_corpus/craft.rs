//! Shared probes exercise the named rules engine operation in isolation.
use super::*;
use ironsmith::{
    AbilityKind, DecisionMaker, EffectContext, EffectExecutor, LegalAction, ManaCost, ManaSymbol,
    StackEntry, StaticAbility, Step, Subtype, Target, TriggerQueue, Until,
    continuous::{EffectTarget, Modification},
    decisions::context::{BooleanContext, PriorityContext, SelectObjectsContext, TargetsContext},
    effects::{ApplyContinuousEffect, CollectEvidenceEffect, CostExecutableEffect},
    game_loop::{
        generate_and_queue_step_triggers, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
        run_priority_loop_with, try_drain_pending_trigger_events,
    },
    put_triggers_on_stack, resolve_stack_entry,
};
fn fixture(route: &str, name: &str) -> CardDefinition {
    super::subject(&json!({"route":route,"faces":[name]})).remove(0)
}
fn simple(ty: CardType, mv: u32) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Control")
        .card_types(vec![ty])
        .mana_cost(ManaCost::new().add_generic(mv))
        .build()
}
fn rad(c: &Case, key: &str) {
    let mut g = if key == "rad-team" {
        let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into(), "D".into()], 20);
        g.set_teams(vec![vec![A, B], vec![PlayerId(2), PlayerId(3)]])
            .unwrap();
        g.enable_shared_team_turns().unwrap();
        g.turn.active_player = A;
        g.turn.phase = Phase::FirstMain;
        g.turn.step = None;
        g
    } else {
        game()
    };
    let source = g.create_object_from_definition(&c.def, A, Zone::Hand);
    g.add_player_counters_with_source(A, CounterType::Rad, 2, Some(source), Some(A))
        .unwrap();
    assert_eq!(g.counter_count(source, CounterType::Rad), 0);
    g.move_object_by_effect(source, Zone::Exile).unwrap();
    let read = |g: &GameState, p| g.player(p).unwrap().counter_count(CounterType::Rad);
    assert_eq!((read(&g, A), read(&g, B)), (2, 0));
    let mut q = TriggerQueue::new();
    if key == "rad-team" {
        g.add_player_counters_with_source(PlayerId(2), CounterType::Rad, 1, None, None)
            .unwrap();
        generate_and_queue_step_triggers(&mut g, &mut q);
        assert_eq!(q.entries.len(), 1);
        assert_eq!(q.entries[0].controller, A);
        q.clear();
        g.add_player_counters_with_source(B, CounterType::Rad, 3, None, None)
            .unwrap();
        generate_and_queue_step_triggers(&mut g, &mut q);
        assert_eq!(q.entries.len(), 2);
        for p in [A, B] {
            assert_eq!(q.entries.iter().filter(|e| e.controller == p).count(), 1);
        }
    } else {
        if key == "rad-persist" {
            for (phase, step) in [
                (Phase::NextMain, None),
                (Phase::Ending, Some(Step::End)),
                (Phase::Ending, Some(Step::Cleanup)),
            ] {
                g.turn.phase = phase;
                g.turn.step = step;
                generate_and_queue_step_triggers(&mut g, &mut q);
                assert!(q.entries.is_empty());
                assert_eq!(read(&g, A), 2);
            }
            for _ in 0..2 {
                g.next_turn();
                assert_eq!(read(&g, A), 2);
            }
            assert_eq!(g.turn.active_player, A);
            g.turn.phase = Phase::FirstMain;
            g.turn.step = None;
        }
        g.create_object_from_definition(&c.def, A, Zone::Library);
        g.create_object_from_definition(&simple(CardType::Land, 0), A, Zone::Library);
        generate_and_queue_step_triggers(&mut g, &mut q);
        assert_eq!(q.entries.len(), 1);
        assert_eq!(q.entries[0].controller, A);
        assert!(g.object(q.entries[0].source).is_none());
        put_triggers_on_stack(&mut g, &mut q).unwrap();
        resolve_stack_entry(&mut g).unwrap();
        let loss = u32::from(!c.def.card.card_types.contains(&CardType::Land));
        assert_eq!(read(&g, A), 2 - loss);
        assert_eq!(g.player(A).unwrap().graveyard.len(), 2);
    }
}
#[derive(Default)]
struct Picks {
    activation: Option<LegalAction>,
    chosen: Vec<ObjectId>,
    target: Option<ObjectId>,
    accept: bool,
    offers: usize,
}
impl DecisionMaker for Picks {
    fn decide_priority(&mut self, _: &GameState, c: &PriorityContext) -> LegalAction {
        if c.player == A
            && let Some(a) = self.activation.take()
        {
            assert!(c.actions.contains(&a), "craft unavailable");
            return a;
        }
        LegalAction::PassPriority
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|x| x.legal && self.chosen.contains(&x.id))
            .map(|x| x.id)
            .collect()
    }
    fn decide_targets(&mut self, _: &GameState, _: &TargetsContext) -> Vec<Target> {
        vec![Target::Object(self.target.unwrap())]
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.offers += 1;
        self.accept && c.can_accept
    }
}
fn evidence(c: &Case, n: u32) {
    for total in [n - 1, n, n + 1] {
        let mut g = game();
        let source = g.create_object_from_definition(&c.def, A, Zone::Hand);
        let action = CollectEvidenceEffect::new(n as i32);
        let mut dm = Picks::default();
        for value in [1, total - 1] {
            dm.chosen.push(g.create_object_from_definition(
                &simple(CardType::Artifact, value),
                A,
                Zone::Graveyard,
            ));
        }
        g.create_object_from_definition(&simple(CardType::Artifact, n), B, Zone::Graveyard);
        assert_eq!(
            action.can_execute_as_cost(&g, source, A).is_ok(),
            total >= n
        );
        action
            .execute(&mut g, &mut EffectContext::new(source, A, &mut dm))
            .unwrap();
        assert_eq!(
            g.player(A).unwrap().graveyard.len(),
            if total < n { 2 } else { 0 }
        );
        assert_eq!(
            g.objects_in_zone(Zone::Exile).len(),
            if total < n { 0 } else { 2 }
        );
        assert_eq!(g.player(B).unwrap().graveyard.len(), 1);
    }
}
fn end(g: &mut GameState) -> TriggerQueue {
    g.turn.phase = Phase::Ending;
    g.turn.step = Some(Step::End);
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    q
}
fn descend(c: &Case, key: &str) {
    let def = if !c.scenario.starts_with("shared:") {
        c.def.clone()
    } else if key == "times" {
        fixture("the-mycotyrant", "The Mycotyrant")
    } else {
        fixture("stalactite-stalker", "Stalactite Stalker")
    };
    for n in [0, 1, 3] {
        let mut g = game();
        let mut id = None;
        if key != "late" {
            id = Some(g.create_object_from_definition(&def, A, Zone::Battlefield));
        }
        let card = simple(CardType::Artifact, 1);
        let instant = g.create_object_from_definition(&simple(CardType::Instant, 2), A, Zone::Hand);
        let opponent = g.create_object_from_definition(&card, B, Zone::Library);
        let token = g.create_token_object_from_definition(&card, A, Zone::Battlefield);
        for x in [instant, opponent, token] {
            g.move_object_by_effect(x, Zone::Graveyard).unwrap();
        }
        for zone in [Zone::Hand, Zone::Library, Zone::Battlefield]
            .into_iter()
            .take(n)
        {
            let x = g.create_object_from_definition(&card, A, zone);
            let moved = g.move_object_by_effect(x, Zone::Graveyard).unwrap();
            g.move_object_by_effect(moved, Zone::Exile).unwrap();
        }
        if key == "late" {
            g.turn.phase = Phase::NextMain;
            id = Some(g.create_object_from_definition(&def, A, Zone::Battlefield));
        }
        let id = id.unwrap();
        try_drain_pending_trigger_events(&mut g, &mut TriggerQueue::new()).unwrap();
        assert_eq!(
            g.turn_store
                .turn_history
                .player_descended_count_this_turn(A),
            n as u32
        );
        let mut q = end(&mut g);
        assert_eq!(
            q.entries.iter().filter(|e| e.source == id).count(),
            usize::from(n > 0 || key == "times")
        );
        if key == "times" {
            let before = g.battlefield.len();
            put_triggers_on_stack(&mut g, &mut q).unwrap();
            resolve_stack_entry(&mut g).unwrap();
            assert_eq!(g.battlefield.len(), before + n);
        } else if n == 0 {
            let late = g.create_object_from_definition(&card, A, Zone::Hand);
            g.move_object_by_effect(late, Zone::Graveyard).unwrap();
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            assert!(!q.entries.iter().any(|e| e.source == id));
        }
    }
}
fn enter(g: &mut GameState, d: &CardDefinition) -> (ObjectId, TriggerQueue) {
    let spell = g.create_object_from_definition(d, A, Zone::Stack);
    let key = g.object(spell).unwrap().stable_id;
    g.push_to_stack(StackEntry::new(spell, A));
    resolve_stack_entry(g).unwrap();
    let id = g.find_object_by_stable_id(key).unwrap();
    assert_eq!(g.object(id).unwrap().zone, Zone::Battlefield);
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    (id, q)
}
fn intervene(c: &Case) {
    let d = if c.name == "Coati Scavenger" {
        c.def.clone()
    } else {
        fixture("coati-scavenger", "Coati Scavenger")
    };
    for n in [3, 4, 5] {
        let mut g = game();
        let mut cards = vec![];
        for _ in 0..n {
            cards.push(g.create_object_from_definition(
                &simple(CardType::Artifact, 0),
                A,
                Zone::Graveyard,
            ));
        }
        g.create_object_from_definition(&simple(CardType::Instant, 1), A, Zone::Graveyard);
        let (_, mut q) = enter(&mut g, &d);
        assert_eq!(q.entries.len(), usize::from(n >= 4));
        if n >= 4 {
            let mut dm = Picks {
                target: Some(cards[0]),
                ..Default::default()
            };
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
            assert_eq!(g.stack.len(), 1);
            let key = g.object(cards[0]).unwrap().stable_id;
            g.move_object_by_effect(cards[1], Zone::Exile).unwrap();
            resolve_stack_entry(&mut g).unwrap();
            let id = g.find_object_by_stable_id(key).unwrap();
            assert_eq!(
                g.object(id).unwrap().zone,
                if n == 5 { Zone::Hand } else { Zone::Graveyard }
            );
        }
    }
}
fn boost(c: &Case) {
    for n in [3, 4, 7, 8] {
        let mut g = game();
        let id = if c.scenario == "shrink" {
            creature(&mut g, "Victim", 15, 15)
        } else {
            g.create_object_from_definition(&c.def, A, Zone::Battlefield)
        };
        let base = g.current_power(id).unwrap();
        for _ in 0..n {
            g.create_object_from_definition(&simple(CardType::Artifact, 1), A, Zone::Graveyard);
        }
        g.create_object_from_definition(&simple(CardType::Sorcery, 1), A, Zone::Graveyard);
        let delta = match c.name.as_str() {
            "Join the Dead" => {
                let spell = g.create_object_from_definition(&c.def, A, Zone::Stack);
                g.push_to_stack(StackEntry::new(spell, A).with_targets(vec![Target::Object(id)]));
                resolve_stack_entry(&mut g).unwrap();
                if n >= 4 { -10 } else { -5 }
            }
            "Didact Echo" => {
                assert_eq!(g.object_has_ability(id, &StaticAbility::flying()), n >= 4);
                0
            }
            "Echo of Dusk" => {
                assert_eq!(g.object_has_ability(id, &StaticAbility::lifelink()), n >= 4);
                i32::from(n >= 4)
            }
            "Akawalli, the Seething Tower" => {
                assert_eq!(g.object_has_ability(id, &StaticAbility::trample()), n >= 4);
                2 * (n / 4)
            }
            "Basking Capybara" => 3 * i32::from(n >= 4),
            "Frilled Cave-Wurm" => 2 * i32::from(n >= 4),
            _ => unreachable!(),
        };
        assert_eq!(g.current_power(id), Some(base + delta));
    }
}
fn forage(c: &Case) {
    for accept in [false, true] {
        let mut g = game();
        let food = CardDefinitionBuilder::new(CardId::new(), "Snack")
            .card_types(vec![CardType::Artifact])
            .subtypes(vec![Subtype::Food])
            .build();
        let meal = g.create_object_from_definition(&food, A, Zone::Battlefield);
        let target =
            g.create_object_from_definition(&simple(CardType::Artifact, 1), A, Zone::Graveyard);
        let key = g.object(target).unwrap().stable_id;
        let (id, mut q) = enter(&mut g, &c.def);
        let mut dm = Picks {
            accept,
            target: Some(target),
            chosen: vec![meal],
            ..Default::default()
        };
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
        assert_eq!(g.stack.len(), 1);
        assert!(g.stack[0].targets.is_empty());
        assert_eq!(dm.offers, 0);
        resolve_stack_entry_with(&mut g, &mut dm)
            .unwrap()
            .expect_complete();
        assert!(dm.offers > 0);
        assert_eq!(g.battlefield.contains(&meal), !accept);
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
        if c.scenario == "reflexive" && accept {
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.stack[0].targets, vec![Target::Object(target)]);
            assert_eq!(g.object(target).unwrap().zone, Zone::Graveyard);
            resolve_stack_entry(&mut g).unwrap();
            assert_eq!(
                g.object(g.find_object_by_stable_id(key).unwrap())
                    .unwrap()
                    .zone,
                Zone::Hand
            );
        } else {
            assert!(g.stack.is_empty());
            assert_eq!(
                g.counter_count(id, CounterType::PlusOnePlusOne),
                if accept { 2 } else { 0 }
            );
        }
    }
}
fn craft(c: &Case, tokens: bool, cost: &str) {
    let faces = if c.scenario.starts_with("shared:") {
        super::subject(
            &json!({"route":"saheeli-s-lattice","faces":["Saheeli's Lattice","Mastercraft Raptor"]}),
        )
    } else {
        c.faces.clone()
    };
    let mut g = game();
    for d in &faces {
        g.register_linked_face_definition(d);
    }
    let front = &faces[0];
    let id = g.create_object_from_definition(front, A, Zone::Battlefield);
    let key = g.object(id).unwrap().stable_id;
    let index=g.current_abilities(id).unwrap().iter().position(|a|matches!(&a.kind,AbilityKind::Activated(x) if x.keyword==Some(ironsmith_core::ActivatedAbilityKeyword::Craft))).unwrap();
    let material = match front.card.name.as_str() {
        "Kaslem's Stonetree" => CardDefinitionBuilder::new(CardId::new(), "Cave")
            .card_types(vec![CardType::Land])
            .subtypes(vec![Subtype::Cave])
            .build(),
        "Waterlogged Hulk" => CardDefinitionBuilder::new(CardId::new(), "Island")
            .card_types(vec![CardType::Land])
            .subtypes(vec![Subtype::Island])
            .build(),
        _ => CardDefinitionBuilder::new(CardId::new(), "Material")
            .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Red]))
            .card_types(vec![CardType::Artifact, CardType::Creature])
            .subtypes(vec![Subtype::Dinosaur])
            .power_toughness(PowerToughness::fixed(3, 3))
            .build(),
    };
    let mut dm = Picks {
        activation: Some(LegalAction::ActivateAbility {
            source: id,
            ability_index: index,
        }),
        ..Default::default()
    };
    let count = if front.card.name == "Visage of Dread" {
        2
    } else {
        1
    };
    for _ in 0..count {
        dm.chosen.push(if tokens {
            g.create_token_object_from_definition(&material, A, Zone::Battlefield)
        } else {
            g.create_object_from_definition(&material, A, Zone::Graveyard)
        });
    }
    for pip in cost.split(['{', '}']).filter(|x| !x.is_empty()) {
        let (color, n) = match pip {
            "w" => (ManaSymbol::White, 1),
            "u" => (ManaSymbol::Blue, 1),
            "b" => (ManaSymbol::Black, 1),
            "r" => (ManaSymbol::Red, 1),
            "g" => (ManaSymbol::Green, 1),
            _ => (ManaSymbol::Colorless, pip.parse().unwrap()),
        };
        g.player_mut(A).unwrap().mana_pool.add(color, n);
    }
    run_priority_loop_with(&mut g, &mut TriggerQueue::new(), &mut dm)
        .unwrap()
        .expect_complete();
    assert!(dm.activation.is_none());
    let back = g.find_object_by_stable_id(key).unwrap();
    // Both faces have */* determined by remaining exiled materials. With
    // only a token, the back dies to state-based actions before priority.
    if tokens
        && matches!(
            front.card.name.as_str(),
            "Altar of the Wretched" | "Sunbird Standard"
        )
    {
        assert_eq!(g.object(back).unwrap().zone, Zone::Graveyard);
        assert!(g.objects_in_zone(Zone::Exile).is_empty());
        assert!(dm.chosen.iter().all(|id| !g.battlefield.contains(id)));
        return;
    }
    assert_eq!(g.object(back).unwrap().zone, Zone::Battlefield);
    assert_eq!(g.current_name(back).unwrap(), faces[1].card.name);
    let raptor = front.card.name == "Saheeli's Lattice";
    if tokens {
        for id in dm.chosen {
            assert!(!g.battlefield.contains(&id));
        }
        assert!(g.objects_in_zone(Zone::Exile).is_empty());
        if raptor {
            assert_eq!(g.current_power(back), Some(0));
        }
    } else {
        let exiled = g.objects_in_zone(Zone::Exile);
        assert_eq!(exiled.len(), count);
        for x in &exiled {
            assert!(g.get_exiled_with_source_links(back).contains(x));
        }
        ApplyContinuousEffect::new(
            EffectTarget::Specific(back),
            Modification::ChangeController(B),
            Until::Forever,
        )
        .execute(&mut g, &mut EffectContext::new_default(back, A))
        .unwrap();
        g.refresh_continuous_state().unwrap();
        assert_eq!(g.current_controller(back), Some(B));
        if raptor {
            assert_eq!(g.current_power(back), Some(3));
        }
        for x in exiled {
            assert!(g.get_exiled_with_source_links(back).contains(&x));
            g.move_object_by_effect(x, Zone::Hand).unwrap();
            assert!(!g.get_exiled_with_source_links(back).contains(&x));
        }
        if raptor {
            assert_eq!(g.current_power(back), Some(0));
        }
    }
}
pub(super) fn run(c: &Case) {
    let mut parts = c.scenario.trim_start_matches("shared:").split(':');
    let key = parts.next().unwrap();
    match key {
        "rad-team" | "rad-player" | "rad-persist" => rad(c, key),
        "zones" | "times" | "late" | "once" => descend(c, key),
        "intervene" => intervene(c),
        "boost" | "shrink" => boost(c),
        "forage" | "reflexive" => forage(c),
        "craft-links" | "craft-tokens" => {
            craft(c, key == "craft-tokens", parts.next().unwrap_or("{4}{r}"))
        }
        "evidence" => {
            for n in parts.next().unwrap().split(',') {
                evidence(c, n.parse().unwrap());
            }
        }
        _ => unreachable!(),
    }
}
