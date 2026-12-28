//! Distinguish beginning-of-upkeep conditions, responses and resolution.
use super::myriad::{act, fund};
use super::*;
use CounterType::{Age, MinusOneMinusOne as Minus, PlusOnePlusOne as Plus};
use ironsmith::{
    Ability, AbilityKind,
    CardType::*,
    ChooseSpec, DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol, PlayerFilter, StackEntry,
    StaticAbility, Step, Subtype, Target, TriggerQueue, compute_legal_actions,
    decision::SelectFirstDecisionMaker as First,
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
fn upkeep(g: &mut GameState, p: PlayerId, id: ObjectId) {
    let mut q = part(g, p, Step::Upkeep);
    q.entries.retain(|e| e.source == id);
    stack(g, q);
}
fn pending(g: &mut GameState, id: ObjectId) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|e| e.source == id);
    q
}
fn give(g: &mut GameState, id: ObjectId, k: CounterType, n: u32) {
    if n > 0 {
        g.add_counters(id, k, n).unwrap();
    }
}
fn insert(g: &mut GameState, p: PlayerId, ty: CardType, z: Zone, n: usize) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![ty])
        .power_toughness(PowerToughness::fixed(2, 3))
        .mana_cost(ManaCost::from_generic(1))
        .build();
    let mut id = None;
    for _ in 0..n {
        id = Some(g.create_object_from_definition(&d, p, z));
    }
    id.unwrap()
}
fn typed(g: &mut GameState, p: PlayerId, t: CardType, sub: Subtype, z: Zone) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![t])
        .subtypes(vec![sub])
        .power_toughness(PowerToughness::fixed(2, 3))
        .build();
    g.create_object_from_definition(&d, p, z)
}
fn named(route: &str, name: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":route,"faces":[name]})).remove(0)
}
fn ability(g: &mut GameState, c: &Case, id: ObjectId, ts: Vec<Target>) {
    let e = c
        .def
        .abilities
        .iter()
        .find_map(|a| match &a.kind {
            AbilityKind::Activated(a) => Some(a.effects.clone()),
            _ => None,
        })
        .unwrap();
    g.push_to_stack(StackEntry::ability(id, A, e).with_targets(ts));
    resolve(g, true);
}
fn transfer(c: &Case) {
    let mut g = game();
    let src = creature(&mut g, "Donor", 2, 3);
    let to = creature(&mut g, "Recipient", 1, 2);
    give(&mut g, src, Age, 1);
    let ts = vec![Target::Object(src), Target::Object(to)];
    if c.id == 38300 {
        let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        struct Move(Vec<Target>);
        impl DecisionMaker for Move {
            fn decide_targets(&mut self, _: &GameState, _: &TargetsContext) -> Vec<Target> {
                self.0.clone()
            }
            fn decide_counters(
                &mut self,
                _: &GameState,
                c: &ironsmith::decisions::context::CountersContext,
            ) -> Vec<(CounterType, u32)> {
                assert_eq!(c.target, self.0[0]);
                assert!(c.available_counters.iter().any(|&(kind, n)| kind == Age && n > 0));
                vec![(Age, 1)]
            }
        }
        g.remove_summoning_sickness(id);
        g.tap(id);
        fund(&mut g, "u");
        let action = compute_legal_actions(&g, A)
            .unwrap()
            .into_iter()
            .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==id))
            .unwrap();
        act(&mut g, A, action, &mut Move(ts.clone())).unwrap();
        assert_eq!(g.stack[0].targets, ts);
        resolve_stack_entry_with(&mut g, &mut Move(ts)).unwrap().expect_complete();
    } else {
        let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(s, A).with_targets(ts));
        resolve(&mut g, true);
    }
    assert_eq!(g.counter_count(src, Age), 0);
    assert_eq!(g.counter_count(to, Age), 1);
    upkeep(&mut g, A, to);
    assert!(g.stack.is_empty());
    assert_eq!(g.current_power(to), Some(1));
    assert!(g.battlefield.contains(&to));
}
fn multiple(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let id = if matches!(c.id, 8439 | 40599) {
        let d = named("mwonvuli-ooze", "Mwonvuli Ooze");
        g.create_object_from_definition(&d, A, Zone::Battlefield)
    } else {
        let d = CardDefinitionBuilder::new(CardId::new(), "Black creature")
            .card_types(vec![Creature])
            .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Black]]))
            .power_toughness(PowerToughness::fixed(2, 4))
            .build();
        let id = if c.id == 18535 {
            let grave = g.create_object_from_definition(&d, A, Zone::Graveyard);
            let key = g.object(grave).unwrap().stable_id;
            ability(&mut g, c, src, vec![Target::Object(grave)]);
            g.find_object_by_stable_id(key).unwrap()
        } else {
            g.create_object_from_definition(&d, A, Zone::Battlefield)
        };
        let chains = g.create_object_from_definition(
            &named("mana-chains", "Mana Chains"),
            A,
            Zone::Battlefield,
        );
        assert!(g.attach_object_to_target(chains, AttachmentTarget::Object(id)));
        id
    };
    if matches!(c.id, 16050 | 40599) {
        assert!(g.attach_object_to_target(src, AttachmentTarget::Object(id)));
    }
    let mut q = part(&mut g, A, Step::Upkeep);
    q.entries.retain(|e| e.source == id);
    assert_eq!(q.entries.len(), 2);
    let mut payments = vec![];
    for last in [false, true] {
        let mut h = g.clone();
        let mut triggers = q.clone();
        put_triggers_on_stack_with_dm(&mut h, &mut triggers, &mut Pay { last, no: false }).unwrap();
        fund(&mut h, "6");
        for n in 1..=2 {
            resolve(&mut h, true);
            assert_eq!(h.counter_count(id, Age), n);
        }
        payments.push((
            6 - h.player(A).unwrap().mana_pool.total(),
            20 - h.player(A).unwrap().life,
        ));
    }
    payments.sort();
    if c.id == 16050 {
        assert_eq!(payments, [(1, 2), (2, 1)]);
    } else {
        assert_eq!(payments, [(4, 0), (5, 0)]);
    }
}
fn age(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let id = if matches!(c.id, 60609 | 64047) {
        let x = g.create_object_from_definition(
            &named("mwonvuli-ooze", "Mwonvuli Ooze"),
            A,
            Zone::Battlefield,
        );
        if c.id == 64047 {
            let e = c
                .def
                .abilities
                .iter()
                .find_map(|a| {
                    if let AbilityKind::Triggered(t) = &a.kind {
                        Some(t.effects.clone())
                    } else {
                        None
                    }
                })
                .unwrap();
            g.push_to_stack(
                StackEntry::ability(src, A, e)
                    .with_targets(vec![Target::Object(x)])
                    .with_chosen_modes(Some(vec![0])),
            );
            resolve(&mut g, true);
        }
        g.refresh_continuous_state().unwrap();
        x
    } else {
        src
    };
    if c.id == 69010 {
        insert(&mut g, A, Creature, Zone::Graveyard, 1);
        insert(&mut g, B, Creature, Zone::Graveyard, 1);
        let mut q = part(&mut g, A, Step::Upkeep);
        q.entries.retain(|e| e.source == id);
        assert_eq!(q.entries.len(), 2);
        let mut outcomes = vec![];
        for last in [false, true] {
            let mut h = g.clone();
            let mut copy = q.clone();
            put_triggers_on_stack_with_dm(&mut h, &mut copy, &mut Pay { last, no: false }).unwrap();
            fund(&mut h, "1b");
            resolve(&mut h, true);
            outcomes.push((h.counter_count(id, Age), h.battlefield.len()));
            resolve(&mut h, true);
            assert_eq!(h.counter_count(id, Age), 1);
            assert_eq!(h.battlefield.len(), 3);
        }
        outcomes.sort();
        assert_eq!(outcomes, [(0, 3), (1, 1)]);
        return;
    }
    if c.id == 35657 {
        for p in [A, B] {
            insert(&mut g, p, Instant, Zone::Graveyard, 2);
        }
    }
    if c.id == 67960 {
        insert(&mut g, A, Instant, Zone::Library, 5);
    }
    if c.id == 30874 {
        for n in [1, 2, 3] {
            let d = CardDefinitionBuilder::new(CardId::new(), format!("Cost {n}"))
                .card_types(vec![Creature])
                .mana_cost(ManaCost::from_generic(n))
                .power_toughness(PowerToughness::fixed(n as i32, 2))
                .build();
            g.create_object_from_definition(&d, A, Zone::Library);
        }
    }
    if c.id == 50722 {
        insert(&mut g, A, Instant, Zone::Library, 6);
    }
    let initial = if matches!(
        c.id,
        60609 | 64047 | 74552 | 74553 | 30199 | 44081 | 44082 | 8154 | 8155
    ) {
        0
    } else {
        1
    };
    give(&mut g, id, Age, initial);
    upkeep(&mut g, A, id);
    assert_eq!(g.stack.len(), 1);
    assert_eq!(g.counter_count(id, Age), initial);
    assert!(g.stack[0].targets.is_empty());
    match c.id {
        60609 | 64047 => {
            resolve(&mut g, true);
            assert!(g.battlefield.contains(&id));
            assert_eq!(g.counter_count(id, Age), 0);
        }
        8154 | 8155 => {
            resolve(&mut g, true);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 1);
            g.empty_mana_pools().unwrap();
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            g.next_turn();
            g.next_turn();
            upkeep(&mut g, A, id);
            resolve(&mut g, true);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 2);
        }
        30634..=30636 => {
            for n in [1, 2] {
                let mut h = g.clone();
                insert(&mut h, B, Land, Zone::Battlefield, n);
                resolve(&mut h, true);
                assert_eq!(h.battlefield.contains(&id), n == 2);
                assert_eq!(
                    h.battlefield
                        .iter()
                        .filter(|&&x| x != id && h.current_controller(x) == Some(A))
                        .count(),
                    if n == 2 { 2 } else { 0 }
                );
            }
        }
        30874 => {
            fund(&mut g, "2");
            resolve(&mut g, true);
            let q = pending(&mut g, id);
            stack(&mut g, q);
            assert_eq!(g.stack.len(), 1);
            resolve(&mut g, true);
            assert_eq!(g.battlefield.len(), 2);
            assert!(
                g.battlefield
                    .iter()
                    .any(|&x| g.object(x).unwrap().name == "Cost 2")
            );
        }
        35657 => {
            resolve(&mut g, true);
            assert!(g.battlefield.contains(&id));
            for p in [A, B] {
                assert_eq!(g.player(p).unwrap().library.len(), 2);
                assert!(g.player(p).unwrap().graveyard.is_empty());
            }
        }
        36081 => {
            for yes in [false, true] {
                let mut h = g.clone();
                resolve(&mut h, yes);
                assert_eq!(pending(&mut h, id).entries.len(), if yes { 2 } else { 0 });
                assert_eq!(h.battlefield.contains(&id), yes);
            }
        }
        44081 | 44082 | 30199 => {
            if c.id != 30199 {
                assert_eq!(g.current_power(id), Some(1));
            }
            fund(&mut g, "2");
            resolve(&mut g, true);
            assert_eq!(g.counter_count(id, Age), 1);
            if c.id != 30199 {
                assert_eq!(g.current_power(id), Some(3));
            }
            g.next_turn();
            g.next_turn();
            upkeep(&mut g, A, id);
            if c.id != 30199 {
                assert_eq!(g.current_power(id), Some(3));
            }
            let observer = (c.id == 44082).then(|| {
                g.create_object_from_definition(
                    &named("proper-burial", "Proper Burial"),
                    A,
                    Zone::Battlefield,
                )
            });
            resolve(&mut g, false);
            assert!(!g.battlefield.contains(&id));
            if let Some(observer) = observer {
                let q = pending(&mut g, observer);
                stack(&mut g, q);
                assert_eq!(g.stack.len(), 1);
                resolve(&mut g, true);
                assert_eq!(g.player(A).unwrap().life, 25, "two age counters at death");
            }
            if c.id == 30199 {
                let q = pending(&mut g, id);
                stack(&mut g, q);
                assert_eq!(g.stack.len(), 1);
                g.stack[0].targets = vec![Target::Player(B)];
                resolve(&mut g, true);
                assert_eq!(g.player(B).unwrap().life, 18);
            }
        }
        48957 => {
            for n in [0, 2] {
                let mut h = g.clone();
                if n > 0 {
                    insert(&mut h, A, Creature, Zone::Battlefield, n);
                }
                resolve_stack_entry_with(
                    &mut h,
                    &mut Pay {
                        no: false,
                        last: true,
                    },
                )
                .unwrap()
                .expect_complete();
                assert_eq!(h.battlefield.len(), if n == 0 { 0 } else { 1 });
                assert_eq!(
                    h.player(A).unwrap().graveyard.len(),
                    if n == 0 { 1 } else { 2 }
                );
            }
        }
        50722 | 50723 => {
            insert(&mut g, B, Instant, Zone::Library, 4);
            let thief = named("notion-thief", "Notion Thief");
            g.create_object_from_definition(&thief, B, Zone::Battlefield);
            resolve(&mut g, true);
            assert!(g.battlefield.contains(&id));
            assert_eq!(g.player(B).unwrap().hand.len(), 2);
            assert_eq!(g.player(A).unwrap().hand.len(), 0);
        }
        58390 | 58391 => {
            let mut h = g.clone();
            resolve(&mut h, true);
            assert!(!h.battlefield.contains(&id));
            let d = CardDefinitionBuilder::new(CardId::new(), "Protected")
                .card_types(vec![Creature])
                .power_toughness(PowerToughness::fixed(1, 1))
                .with_ability(Ability::static_ability(StaticAbility::shroud()))
                .build();
            let target = g.create_object_from_definition(&d, B, Zone::Battlefield);
            resolve(&mut g, true);
            assert!(g.battlefield.contains(&id));
            assert_eq!(g.counter_count(target, Plus), 2);
        }
        67960 => {
            resolve(&mut g, false);
            assert!(!g.battlefield.contains(&id));
            assert_eq!(g.player(A).unwrap().library.len(), 5);
            let mut q = TriggerQueue::new();
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            stack(&mut g, q);
            assert_eq!(g.stack.len(), 1);
            resolve(&mut g, true);
            assert_eq!(g.exile.len(), 5);
        }
        74071 => {
            resolve(&mut g, true);
            assert_eq!(g.player(B).unwrap().life, 22);
            assert!(g.battlefield.contains(&id));
            struct Split(bool);
            impl DecisionMaker for Split {
                fn decide_boolean(&mut self, _: &GameState, ctx: &BooleanContext) -> bool {
                    ctx.can_accept
                }
                fn decide_options(
                    &mut self,
                    g: &GameState,
                    ctx: &ironsmith::decisions::context::SelectOptionsContext,
                ) -> Vec<usize> {
                    if ctx.options.len() == 2 && ctx.options.iter().all(|o| o.legal) {
                        let next = usize::from(self.0);
                        self.0 = !self.0;
                        vec![ctx.options[next].index]
                    } else {
                        First.decide_options(g, ctx)
                    }
                }
            }
            let mut h = GameState::new(vec!["Alice".into(), "Bob".into(), "Charlie".into()], 20);
            let wall = h.create_object_from_definition(&c.def, A, Zone::Battlefield);
            give(&mut h, wall, Age, 1);
            upkeep(&mut h, A, wall);
            resolve_stack_entry_with(&mut h, &mut Split(false))
                .unwrap()
                .expect_complete();
            assert!(h.battlefield.contains(&wall));
            for opponent in [B, PlayerId::from_index(2)] {
                assert_eq!(
                    h.player(opponent).unwrap().life,
                    21,
                    "split the two payments"
                );
            }
        }
        74552 | 74553 => {
            let zero = creature(&mut g, "Free", 2, 2);
            let one = insert(&mut g, A, Creature, Zone::Battlefield, 1);
            fund(&mut g, "1");
            let pay = c.id == 74552;
            resolve(&mut g, pay);
            assert_eq!(g.battlefield.contains(&id), pay);
            let q = part(&mut g, A, Step::Draw);
            stack(&mut g, q);
            assert_eq!(g.stack.len(), usize::from(pay));
            if pay {
                resolve(&mut g, true);
            }
            assert!(g.battlefield.contains(&zero));
            assert_ne!(g.battlefield.contains(&one), pay);
        }
        _ => unreachable!(),
    }
}
fn hand(c: &Case) {
    let (p, who, limit, valid, damage) = match c.id {
        15141 => (A, A, 6, 7, 0),
        15540 => (B, B, 1, 2, 2),
        26425 => (A, A, 0, 1, 0),
        30500 | 33698 => (B, B, 2, 3, 2),
        31301 => (A, A, 0, 1, 2),
        32431 => (A, A, 1, 0, 0),
        38118 => (B, B, 2, 3, 3),
        51260 => (B, B, 0, 1, 5),
        52952 => (A, B, 0, 1, 0),
        56458 => (A, A, 3, 4, 1),
        58780 => (B, B, 1, 2, 3),
        68335 => (A, A, 5, 4, 1),
        69812 => (A, A, 13, 12, 0),
        _ => unreachable!(),
    };
    for before in [false, true] {
        let mut g = game();
        let d = if c.id == 33698 {
            c.faces.last().unwrap()
        } else {
            &c.def
        };
        let id = g.create_object_from_definition(
            d,
            A,
            if c.id == 52952 {
                Zone::Graveyard
            } else {
                Zone::Battlefield
            },
        );
        if c.id == 51260 {
            give(&mut g, id, CounterType::Quest, 2);
        }
        let n = if before { limit } else { valid };
        if n > 0 {
            insert(&mut g, who, Instant, Zone::Hand, n);
        }
        insert(&mut g, who, Land, Zone::Library, 10);
        upkeep(&mut g, p, id);
        assert_eq!(g.stack.len(), usize::from(before));
        if !before {
            continue;
        }
        for changed in [false, true] {
            let mut h = g.clone();
            if changed {
                if limit > valid {
                    let x = h.player(who).unwrap().hand[0];
                    h.move_object_by_effect(x, Zone::Exile).unwrap();
                } else {
                    insert(&mut h, who, Instant, Zone::Hand, 1);
                }
            }
            resolve(&mut h, true);
            match c.id {
                15141 => {
                    assert_eq!(
                        h.player(A).unwrap().library.len(),
                        if changed { 10 } else { 9 }
                    );
                }
                26425 => assert_eq!(h.player(A).unwrap().hand.len(), if changed { 1 } else { 3 }),
                32431 => assert_eq!(h.battlefield.contains(&id), changed),
                52952 => assert_eq!(h.player(A).unwrap().hand.len(), usize::from(!changed)),
                69812 => assert_eq!(h.player(B).unwrap().has_lost, !changed),
                _ => assert_eq!(
                    h.player(B).unwrap().life,
                    if changed { 20 } else { 20 - damage }
                ),
            }
        }
    }
}
fn life(c: &Case) {
    let (p, yes, no) = match c.id {
        3423 | 57223 => (A, 5, 6),
        14385 => (B, 10, 11),
        23233 => (A, 40, 39),
        44672 => (A, 1, 2),
        66218 => (A, 50, 49),
        75126 => (B, 21, 20),
        _ => unreachable!(),
    };
    for valid in [false, true] {
        let mut g = game();
        for f in &c.faces {
            g.register_linked_face_definition(f);
        }
        let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        if c.id == 14385 {
            g.player_mut(A).unwrap().life = 10;
        }
        g.player_mut(p).unwrap().life = if valid { yes } else { no };
        upkeep(&mut g, A, id);
        assert_eq!(g.stack.len(), usize::from(valid));
        if !valid {
            continue;
        }
        for response in [false, true] {
            let mut h = g.clone();
            if response {
                h.player_mut(p).unwrap().life = no;
            }
            resolve(&mut h, true);
            match c.id {
                3423 | 14385 => assert_eq!(h.transform_count(id), u64::from(!response)),
                57223 => assert_eq!(h.turn_store.extra_turns.len(), usize::from(!response)),
                75126 => assert_eq!(h.current_controller(id), Some(if response { A } else { B })),
                _ => assert_eq!(h.player(B).unwrap().has_lost, !response),
            }
        }
    }
}
fn condition(c: &Case) {
    for valid in [true, false] {
        let mut g = game();
        for f in &c.faces {
            g.register_linked_face_definition(f);
        }
        let id = g.create_object_from_definition(
            &c.def,
            A,
            if c.id == 44949 {
                Zone::Graveyard
            } else {
                Zone::Battlefield
            },
        );
        let mut counter = None;
        let mut extra = None;
        let mut remove = |g: &mut GameState, p, t, z, n| {
            let k = n - usize::from(!valid);
            if k != 0 {
                extra = Some(insert(g, p, t, z, k));
            }
        };
        match c.id {
            5591 => remove(&mut g, A, Instant, Zone::Library, 200),
            6392 => {
                if valid {
                    let v = creature(&mut g, "Leader", 2, 3);
                    g.set_as_commander(v, A);
                    extra = Some(v);
                }
            }
            14660 => remove(&mut g, A, Instant, Zone::Graveyard, 3),
            16217 => remove(&mut g, B, Creature, Zone::Battlefield, 3),
            18523 => {
                if valid {
                    let v = g.create_object_from_definition(
                        &named("pacifism", "Pacifism"),
                        A,
                        Zone::Battlefield,
                    );
                    assert!(g.attach_object_to_target(v, AttachmentTarget::Object(id)));
                    extra = Some(v);
                }
            }
            20410 => {
                insert(&mut g, A, Creature, Zone::Graveyard, 1);
                for _ in 0..if valid { 7 } else { 6 } {
                    extra = Some(typed(&mut g, A, Land, Subtype::Plains, Zone::Battlefield));
                }
            }
            21072 => remove(&mut g, A, Creature, Zone::Battlefield, 20),
            28688 | 54328 => {
                insert(&mut g, B, Land, Zone::Battlefield, 1);
                remove(&mut g, A, Land, Zone::Battlefield, 2);
            }
            30471 => counter = Some((CounterType::Tower, 100)),
            32538 => remove(&mut g, A, Land, Zone::Battlefield, 7),
            40596 => counter = Some((CounterType::Charge, 0)),
            40685 => {
                insert(&mut g, B, Land, Zone::Library, 6);
                for t in [Creature, Instant, Land] {
                    insert(&mut g, A, t, Zone::Graveyard, 1);
                }
                if valid {
                    extra = Some(insert(&mut g, A, Artifact, Zone::Graveyard, 1));
                }
            }
            40853 => {
                let devotion = 7 - c
                    .def
                    .card
                    .mana_cost
                    .as_ref()
                    .unwrap()
                    .pips()
                    .iter()
                    .filter(|pip| {
                        pip.contains(&ManaSymbol::White) || pip.contains(&ManaSymbol::Black)
                    })
                    .count();
                for _ in 0..devotion - usize::from(!valid) {
                    let d = CardDefinitionBuilder::new(CardId::new(), "White")
                        .card_types(vec![Enchantment])
                        .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::White]]))
                        .build();
                    extra = Some(g.create_object_from_definition(&d, A, Zone::Battlefield));
                }
            }
            44949 => {
                if !valid {
                    insert(&mut g, A, Creature, Zone::Graveyard, 1);
                }
            }
            46965 => {
                if !valid {
                    typed(&mut g, A, Creature, Subtype::Snake, Zone::Battlefield);
                }
            }
            47582 => remove(&mut g, A, Creature, Zone::Graveyard, 4),
            47711 => {
                insert(&mut g, A, Land, Zone::Library, 1);
                insert(&mut g, B, Artifact, Zone::Battlefield, 1);
                remove(&mut g, A, Artifact, Zone::Battlefield, 1);
            }
            48277 => counter = Some((CounterType::Named("peace".into()), 12)),
            56177 => counter = Some((Plus, 1)),
            56948 => remove(&mut g, A, Land, Zone::Battlefield, 5),
            57809 => counter = Some((CounterType::Named("arrowhead".into()), 0)),
            59318 => counter = Some((CounterType::Growth, 20)),
            67858 => remove(&mut g, A, Artifact, Zone::Battlefield, 1),
            _ => unreachable!(),
        }
        if let Some((k, n)) = &counter {
            give(
                &mut g,
                id,
                k.clone(),
                if valid {
                    *n
                } else if *n == 0 {
                    1
                } else {
                    *n - 1
                },
            );
        }
        let p = if c.id == 40685 { B } else { A };
        upkeep(&mut g, p, id);
        assert_eq!(g.stack.len(), usize::from(valid), "threshold at upkeep");
        if !valid {
            continue;
        }
        for response in [false, true] {
            let mut h = g.clone();
            if response {
                if c.id == 44949 {
                    insert(&mut h, A, Creature, Zone::Graveyard, 1);
                } else if c.id == 46965 {
                    typed(&mut h, A, Creature, Subtype::Snake, Zone::Battlefield);
                } else if let Some((k, n)) = &counter {
                    if *n == 0 {
                        give(&mut h, id, k.clone(), 1);
                    } else {
                        h.remove_counters(id, k.clone(), 1, None, None).unwrap();
                    }
                } else if let Some(v) = extra {
                    h.move_object_by_effect(v, Zone::Exile).unwrap();
                } else {
                    panic!("missing response")
                }
            }
            let before = h.battlefield.len();
            resolve(&mut h, true);
            match c.id {
                5591 | 21072 | 30471 | 48277 | 59318 => {
                    assert_eq!(h.player(B).unwrap().has_lost, !response)
                }
                6392 | 18523 | 20410 | 28688 | 40853 | 44949 | 46965 | 67858 => {
                    assert_eq!(h.battlefield.len(), before + usize::from(!response))
                }
                14660 => assert_eq!(h.transform_count(id), u64::from(!response)),
                16217 | 32538 | 40596 | 57809 => assert_eq!(h.battlefield.contains(&id), response),
                40685 => assert_eq!(
                    h.player(B).unwrap().graveyard.len(),
                    if response { 0 } else { 3 }
                ),
                47582 | 47711 => {
                    assert_eq!(h.player(A).unwrap().hand.len(), usize::from(!response))
                }
                54328 => assert_eq!(h.player(A).unwrap().life, if response { 20 } else { 18 }),
                56177 => assert_eq!(h.counter_count(id, Plus), 0),
                56948 => assert_eq!(h.counter_count(id, Plus), if response { 0 } else { 4 }),
                _ => unreachable!(),
            }
        }
    }
}
fn timing(c: &Case) {
    let mut g = game();
    let id = g.create_object_from_definition(
        &c.def,
        A,
        if c.id == 58216 {
            Zone::Graveyard
        } else {
            Zone::Battlefield
        },
    );
    g.remove_summoning_sickness(id);
    if matches!(c.id, 34522 | 40961) {
        // Keep the independent sacrifice-if-no-Islands state trigger off the stack.
        typed(&mut g, A, Land, Subtype::Island, Zone::Battlefield);
    }
    if matches!(c.id, 8300 | 34522) {
        g.tap(id);
        upkeep(&mut g, A, id);
        assert_eq!(g.stack.len(), 1);
        fund(&mut g, if c.id == 8300 { "1" } else { "uuu" });
        resolve(&mut g, true);
        assert!(!g.is_tapped(id));
        g.tap(id);
        assert!(pending(&mut g, id).entries.is_empty());
        return;
    }
    insert(&mut g, A, Creature, Zone::Battlefield, 2);
    insert(&mut g, A, Land, Zone::Battlefield, 2);
    let dead = insert(&mut g, A, Creature, Zone::Graveyard, 1);
    let key = g.object(dead).unwrap().stable_id;
    if !matches!(c.id, 30485 | 19109 | 58216) {
        g.tap(id);
    }
    fund(
        &mut g,
        match c.id {
            12403 => "9",
            19109 => "2",
            40961 => "uu",
            58216 => "rrr",
            _ => "",
        },
    );
    let offer = |h: &GameState| {
        compute_legal_actions(h, A)
            .unwrap()
            .into_iter()
            .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==id))
    };
    assert!(offer(&g).is_none());
    for p in [B, A] {
        let mut h = g.clone();
        upkeep(&mut h, p, id);
        h.turn.priority_player = Some(A);
        assert!(h.stack.is_empty());
        assert_eq!(offer(&h).is_some(), p == A || c.id == 19109);
        if p == B {
            continue;
        }
        if matches!(c.id, 6525 | 40961 | 12403) {
            for _ in 0..2 {
                if c.id == 12403 {
                    fund(&mut h, "9");
                }
                if c.id == 40961 {
                    fund(&mut h, "uu");
                }
                let a = offer(&h).unwrap();
                // Preserve the untapper by sacrificing one of the later witnesses.
                act(
                    &mut h,
                    A,
                    a,
                    &mut Pay {
                        last: true,
                        no: false,
                    },
                )
                .unwrap();
                assert!(h.battlefield.contains(&id));
                resolve(&mut h, true);
                assert!(!h.is_tapped(id));
                h.tap(id);
            }
        }
        if c.id == 30485 {
            ability(&mut h, c, id, vec![Target::Object(dead)]);
            let new = h.find_object_by_stable_id(key).unwrap();
            assert!(h.battlefield.contains(&new));
            assert!(h.is_summoning_sick(new));
        }
        if c.id == 58216 {
            let a = offer(&h).unwrap();
            act(&mut h, A, a, &mut First).unwrap();
            resolve(&mut h, true);
            assert!(
                h.player(A)
                    .unwrap()
                    .hand
                    .iter()
                    .any(|&x| h.object(x).unwrap().name == c.name)
            );
        }
    }
}
fn attached(c: &Case) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let v = insert(&mut g, B, Creature, Zone::Battlefield, 1);
    let gear = matches!(c.id, 3679 | 3680);
    let recipient = if gear {
        typed(&mut g, B, Artifact, Subtype::Equipment, Zone::Battlefield)
    } else {
        v
    };
    assert!(g.attach_object_to_target(id, AttachmentTarget::Object(recipient)));
    if gear {
        let mut h = g.clone();
        upkeep(&mut h, A, id);
        assert!(h.stack.is_empty());
        assert!(g.attach_object_to_target(recipient, AttachmentTarget::Object(v)));
    }
    if c.id == 13052 {
        let second = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        assert!(g.attach_object_to_target(second, AttachmentTarget::Object(v)));
    }
    let granted = matches!(c.id, 13052 | 32914 | 32915 | 44780);
    let source = if granted { v } else { id };
    let both = matches!(c.id, 44502 | 44503);
    let mut h = g.clone();
    upkeep(&mut h, if granted { A } else { B }, source);
    assert_eq!(h.stack.len(), usize::from(both));
    if both {
        let mut h = g.clone();
        h.tap(v);
        upkeep(&mut h, A, id);
        assert!(h.stack.is_empty());
        if c.id == 44502 {
            g.tap(v);
            g.next_turn();
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(Step::Untap);
            ironsmith::turn::execute_untap_step(&mut g);
            assert!(!g.is_tapped(v));
        }
    }
    upkeep(&mut g, if granted || c.id == 44502 { B } else { A }, source);
    assert_eq!(g.stack.len(), if c.id == 13052 { 2 } else { 1 });
    if gear {
        let mut h = g.clone();
        h.detach_object_from_current_target(recipient);
        resolve(&mut h, true);
        assert!(h.battlefield.contains(&v));
    }
    if c.id == 32915 {
        g.move_object_by_effect(id, Zone::Graveyard).unwrap();
    }
    while !g.stack.is_empty() {
        resolve(&mut g, true);
    }
    match c.id {
        13052 => assert_eq!(g.counter_count(v, Minus), 2),
        44502 | 44503 => assert!(g.is_tapped(v)),
        52684 => assert_eq!(g.player(A).unwrap().life, 21),
        _ => assert!(!g.battlefield.contains(&v)),
    }
}
fn order(c: &Case) {
    let mut g = game();
    let id = g.create_object_from_definition(
        &c.def,
        if c.id == 8166 { B } else { A },
        Zone::Battlefield,
    );
    match c.id {
        4056 => {
            g.create_object_from_definition(&c.def, B, Zone::Battlefield);
            for p in [A, B] {
                insert(&mut g, p, Land, Zone::Library, 2);
            }
            let q = part(&mut g, B, Step::Upkeep);
            stack(&mut g, q);
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.stack[1].object_id, id);
            resolve(&mut g, true);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
            assert!(g.player(B).unwrap().hand.is_empty());
            resolve(&mut g, true);
            assert_eq!(g.player(B).unwrap().hand.len(), 1);
        }
        8166 => {
            let d = named("verdant-force", "Verdant Force");
            let s = g.create_object_from_definition(&d, A, Zone::Battlefield);
            let q = part(&mut g, A, Step::Upkeep);
            stack(&mut g, q);
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.stack[1].object_id, id);
            resolve(&mut g, true);
            assert!(!g.battlefield.contains(&s));
            resolve(&mut g, true);
            assert_eq!(g.battlefield.len(), 2);
        }
        8168 => {
            let d = CardDefinitionBuilder::new(CardId::new(), "Clock")
                .card_types(vec![Artifact])
                .with_trigger(
                    Trigger::beginning_of_upkeep(PlayerFilter::You),
                    vec![Effect::gain_life(1)],
                )
                .build();
            let card = g.create_object_from_definition(&d, A, Zone::Hand);
            let key = g.object(card).unwrap().stable_id;
            upkeep(&mut g, A, id);
            resolve(&mut g, true);
            let s = g.find_object_by_stable_id(key).unwrap();
            assert!(g.battlefield.contains(&s));
            assert!(pending(&mut g, s).entries.is_empty());
            g.next_turn();
            g.next_turn();
            upkeep(&mut g, A, s);
            assert_eq!(g.stack.len(), 1);
        }
        _ => {
            for p in [A, B] {
                let mut h = g.clone();
                upkeep(&mut h, p, id);
                assert_eq!(h.stack.len(), 1);
                assert_eq!(h.stack[0].controller, A);
                if c.id == 40318 {
                    assert_eq!(h.stack[0].targets.len(), 1);
                } else {
                    resolve(&mut h, true);
                    assert_eq!(h.battlefield.len(), 2);
                }
            }
        }
    }
}
fn pay(c: &Case) {
    for option in [false, true] {
        let mut g = game();
        let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        if c.id == 14114 {
            give(&mut g, id, Plus, 4);
        }
        if c.id == 74516 {
            g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            for _ in 0..if option { 2 } else { 1 } {
                typed(&mut g, A, Land, Subtype::Island, Zone::Battlefield);
            }
            let q = part(&mut g, A, Step::Upkeep);
            stack(&mut g, q);
            assert_eq!(g.stack.len(), 2);
            resolve(&mut g, true);
            resolve(&mut g, true);
            assert_eq!(g.player(A).unwrap().hand.len(), if option { 2 } else { 1 });
            assert_eq!(g.battlefield.len(), if option { 2 } else { 1 });
            continue;
        }
        upkeep(&mut g, A, id);
        assert_eq!(g.stack.len(), 1);
        match c.id {
            8466 => {
                fund(&mut g, "bb");
                resolve(&mut g, option);
                let q = part(&mut g, A, Step::End);
                stack(&mut g, q);
                assert_eq!(g.stack.len(), usize::from(option));
                if option {
                    resolve(&mut g, true);
                    assert_eq!(g.battlefield.len(), 2);
                }
            }
            13473 | 42405 => {
                if option {
                    let e = if c.id == 13473 {
                        Effect::regenerate(
                            ChooseSpec::SpecificObject(id),
                            ironsmith::Until::EndOfTurn,
                        )
                    } else {
                        Effect::prevent_all_damage(ironsmith::Until::EndOfTurn)
                    };
                    g.push_to_stack(StackEntry::ability(id, A, vec![e]));
                    resolve(&mut g, true);
                }
                resolve(&mut g, false);
                assert_eq!(
                    g.player(A).unwrap().life,
                    if option {
                        20
                    } else if c.id == 13473 {
                        13
                    } else {
                        15
                    }
                );
                if c.id == 42405 {
                    assert_ne!(g.is_tapped(id), option);
                } else {
                    assert_eq!(g.battlefield.contains(&id), option);
                }
            }
            14114 => {
                resolve(&mut g, option);
                assert_ne!(g.battlefield.contains(&id), option);
            }
            55472 => {
                if option {
                    ability(&mut g, c, id, vec![]);
                    assert_eq!(g.battlefield.len(), 2);
                }
                resolve(&mut g, true);
                assert_eq!(g.battlefield.contains(&id), option);
                assert_eq!(g.battlefield.len(), usize::from(option));
            }
            60630 => {
                insert(&mut g, A, Land, Zone::Library, 3);
                insert(&mut g, A, Instant, Zone::Hand, 1);
                resolve(&mut g, option);
                assert_eq!(g.battlefield.contains(&id), option);
                if !option {
                    g.turn.step = Some(Step::Draw);
                    ironsmith::turn::execute_draw_step(&mut g).unwrap();
                    assert_eq!(g.player(A).unwrap().hand.len(), 2);
                }
            }
            _ => unreachable!(),
        }
    }
}
fn late(c: &Case) {
    for early in [false, true] {
        let mut g = game();
        let z = match c.id {
            23951 => {
                if early {
                    Zone::Battlefield
                } else {
                    Zone::Graveyard
                }
            }
            46654 => Zone::Command,
            2267 | 58420 => Zone::Battlefield,
            _ => {
                if early {
                    Zone::Graveyard
                } else {
                    Zone::Hand
                }
            }
        };
        let id = g.create_object_from_definition(&c.def, A, z);
        if c.id == 46654 {
            g.turn.turn_number = 1;
            g.set_as_commander(id, A);
            upkeep(&mut g, if early { A } else { B }, id);
            assert_eq!(g.stack.len(), usize::from(early));
            if early {
                resolve(&mut g, true);
                assert_eq!(g.player(A).unwrap().life, 22);
            }
            continue;
        }
        if c.id == 23951 {
            upkeep(&mut g, A, id);
            assert_eq!(g.stack.len(), 1);
            let mut h = g.clone();
            resolve(&mut h, true);
            assert_eq!(h.player(A).unwrap().life, 21);
            g.move_object_by_effect(
                id,
                if early {
                    Zone::Graveyard
                } else {
                    Zone::Battlefield
                },
            )
            .unwrap();
            resolve(&mut g, true);
            assert_eq!(g.player(A).unwrap().life, 20);
            continue;
        }
        if c.id == 1469 {
            typed(&mut g, A, Land, Subtype::Swamp, Zone::Battlefield);
            insert(&mut g, A, Instant, Zone::Hand, 2);
        }
        if c.id == 44942 {
            for _ in 0..3 {
                g.create_object_from_definition(&c.def, A, Zone::Graveyard);
            }
            let q = part(&mut g, A, Step::Upkeep);
            stack(&mut g, q);
            assert_eq!(g.stack.len(), usize::from(early));
            if early {
                resolve(&mut g, true);
                assert_eq!(g.battlefield.len(), 1);
                let back = g.battlefield[0];
                g.move_object_by_effect(back, Zone::Graveyard).unwrap();
                assert!(pending(&mut g, id).entries.is_empty());
            }
            continue;
        }
        let corpse = if matches!(c.id, 2267 | 58420) {
            typed(
                &mut g,
                A,
                Creature,
                Subtype::Spirit,
                if early {
                    Zone::Graveyard
                } else {
                    Zone::Battlefield
                },
            )
        } else {
            id
        };
        upkeep(&mut g, A, id);
        assert_eq!(g.stack.len(), usize::from(early));
        if !early {
            g.move_object_by_effect(corpse, Zone::Graveyard).unwrap();
            assert!(pending(&mut g, id).entries.is_empty());
            continue;
        }
        resolve(&mut g, true);
        if c.id == 1469 {
            // Akuta replaces the sacrificed Swamp.
            assert_eq!(g.battlefield.len(), 1);
            assert_eq!(
                g.current_name(g.battlefield[0]).as_deref(),
                Some("Akuta, Born of Ash")
            );
        } else if c.id == 58420 {
            assert_eq!(g.battlefield.len(), 2);
        } else {
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
    }
}
fn target(c: &Case) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    if c.id == 58423 {
        upkeep(&mut g, B, id);
        assert_eq!(g.stack.len(), 1);
        assert!(g.stack[0].targets.is_empty());
        let late = insert(&mut g, B, Creature, Zone::Battlefield, 1);
        resolve(&mut g, true);
        assert!(!g.battlefield.contains(&late));
        return;
    }
    let x = creature(&mut g, "Mine", 3, 4);
    let y = insert(&mut g, B, Creature, Zone::Battlefield, 1);
    let mut h = g.clone();
    upkeep(&mut h, A, id);
    assert!(h.stack.is_empty());
    give(&mut g, x, Minus, 1);
    upkeep(&mut g, A, id);
    assert_eq!(g.stack.len(), 1);
    assert_eq!(g.stack[0].targets, vec![Target::Object(x)]);
    give(&mut g, y, Minus, 1);
    resolve(&mut g, true);
    assert!(!g.battlefield.contains(&x));
    assert!(g.battlefield.contains(&y));
}
fn choice(c: &Case) {
    for positive in [false, true] {
        let mut g = game();
        let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        match c.id {
            3165 | 3166 => {
                give(&mut g, id, CounterType::Oil, 1);
                if !positive {
                    g.remove_counters(id, CounterType::Oil, 1, None, None)
                        .unwrap();
                }
                assert!(g.player(A).unwrap().is_in_game());
                upkeep(&mut g, A, id);
                assert_eq!(g.stack.len(), 1);
                if c.id == 3165 {
                    g.move_object_by_effect(id, Zone::Exile).unwrap();
                }
                resolve(&mut g, true);
                assert_eq!(g.player(A).unwrap().has_lost, c.id == 3166 || !positive);
            }
            6536 => {
                upkeep(&mut g, A, id);
                assert_eq!(g.stack.len(), 1);
                if positive {
                    typed(&mut g, A, Artifact, Subtype::Treasure, Zone::Battlefield);
                }
                resolve(&mut g, true);
                assert_eq!(g.player(A).unwrap().life, if positive { 18 } else { 20 });
            }
            24805 | 54964 => {
                insert(&mut g, A, Land, Zone::Library, 5);
                if positive {
                    insert(&mut g, A, Instant, Zone::Hand, 1);
                }
                upkeep(&mut g, A, id);
                resolve(&mut g, true);
                let retained = usize::from(c.id == 24805 && positive);
                assert_eq!(g.player(A).unwrap().hand.len(), retained);
                assert_eq!(g.player(A).unwrap().graveyard.len(), usize::from(positive));
                g.turn.step = Some(Step::Draw);
                ironsmith::turn::execute_draw_step(&mut g).unwrap();
                assert_eq!(g.player(A).unwrap().hand.len(), 1 + retained);
            }
            42371 => {
                for t in [Instant, Creature, Land] {
                    insert(&mut g, A, t, Zone::Graveyard, 1);
                }
                upkeep(&mut g, A, id);
                assert_eq!(g.stack.len(), 1);
                if positive {
                    insert(&mut g, A, Artifact, Zone::Graveyard, 1);
                }
                resolve(&mut g, true);
                assert_eq!(g.player(A).unwrap().life, if positive { 20 } else { 16 });
            }
            71751 => {
                if positive {
                    insert(&mut g, A, Artifact, Zone::Battlefield, 1);
                }
                upkeep(&mut g, A, id);
                assert_eq!(g.stack.len(), usize::from(positive));
                if positive {
                    resolve(&mut g, true);
                    assert_eq!(g.player(A).unwrap().life, 19);
                }
            }
            _ => unreachable!(),
        }
    }
}
fn disable(c: &Case) {
    let mut g = game();
    let watch = CardDefinitionBuilder::new(CardId::new(), "Listener")
        .card_types(vec![Creature])
        .power_toughness(PowerToughness::fixed(2, 3))
        .with_trigger(
            Trigger::beginning_of_upkeep(PlayerFilter::You),
            vec![Effect::gain_life(3)],
        )
        .build();
    let subject = g.create_object_from_definition(&watch, A, Zone::Battlefield);
    insert(&mut g, B, Land, Zone::Library, 1);
    upkeep(&mut g, A, subject);
    assert_eq!(g.stack.len(), 1);
    let spell = g.create_object_from_definition(&c.def, B, Zone::Stack);
    let target = if c.id == 49611 {
        Target::Player(A)
    } else {
        Target::Object(subject)
    };
    g.push_to_stack(StackEntry::new(spell, B).with_targets(vec![target]));
    resolve(&mut g, true);
    assert!(
        g.current_abilities(subject)
            .unwrap()
            .iter()
            .all(|a| !matches!(&a.kind, AbilityKind::Triggered(_)))
    );
    assert_eq!(g.stack.len(), 1);
    resolve(&mut g, true);
    assert_eq!(g.player(A).unwrap().life, 23);
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "age" => age(c),
        "multiple" => multiple(c),
        "transfer" => transfer(c),
        "hand" => hand(c),
        "life" => life(c),
        "condition" => condition(c),
        "upkeep" => timing(c),
        "attached" => attached(c),
        "order" => order(c),
        "pay" => pay(c),
        "late" => late(c),
        "target" => target(c),
        "choice" => choice(c),
        "disable" => disable(c),
        _ => unreachable!(),
    }
}
