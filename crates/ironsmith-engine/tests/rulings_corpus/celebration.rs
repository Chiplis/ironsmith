//! Real entry events, before/after controls, and simultaneous token batches.
use super::*;
use ironsmith::{
    Ability, AttackTarget, AttackerDeclaration, ChooseSpec, CombatState, DecisionMaker, Effect,
    EffectContext, EffectExecutor, ObjectFilter, ObjectKind, OptionalCostsPaid, StackEntry,
    StaticAbility, Step, Subtype, Target, TriggerQueue,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, SelectObjectsContext, TargetsContext},
    effects::CopySpellEffect,
    events::MarkersChangedEvent,
    game_loop::{
        generate_and_queue_step_triggers, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    triggers::Trigger,
};
const P: CounterType = CounterType::PlusOnePlusOne;
fn body() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Ally")
        .card_types(vec![CardType::Creature])
        .subtypes(vec![Subtype::Ally])
        .power_toughness(PowerToughness::fixed(2, 3))
        .build()
}
fn simple(t: CardType) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Test")
        .card_types(vec![t])
        .build()
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn gather(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn count(q: &TriggerQueue, id: ObjectId) -> usize {
    q.entries.iter().filter(|e| e.source == id).count()
}
fn stack(g: &mut GameState, mut q: TriggerQueue) {
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn enter(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    let id = g.create_object_from_definition(d, p, Zone::Stack);
    let stable = g.object(id).unwrap().stable_id;
    g.push_to_stack(StackEntry::new(id, p));
    resolve(g);
    let id = g.find_object_by_stable_id(stable).unwrap();
    assert!(g.battlefield.contains(&id));
    id
}
fn entry_counters(g: &GameState, id: ObjectId) -> u32 {
    g.turn_store
        .turn_history
        .entered_battlefield_snapshots_this_turn()
        .iter()
        .find(|s| s.object_id == id)
        .expect("entry snapshot")
        .counter_count(P)
}
fn return_all(g: &mut GameState, dm: &mut impl DecisionMaker) {
    let effect = Effect::move_to_zone(
        ChooseSpec::All(ObjectFilter::permanent_card().in_zone(Zone::Graveyard)),
        Zone::Battlefield,
        false,
    );
    let src = g.new_object_id();
    g.push_to_stack(StackEntry::ability(src, A, vec![effect]));
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
}
fn declare(g: &mut GameState, ids: &[ObjectId], target: AttackTarget) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    let mut q = TriggerQueue::new();
    let mut combat = CombatState::default();
    let ds = ids
        .iter()
        .map(|&creature| {
            g.remove_summoning_sickness(creature);
            AttackerDeclaration {
                creature,
                target: target.clone(),
            }
        })
        .collect::<Vec<_>>();
    g.refresh_continuous_state().unwrap();
    ironsmith::apply_attacker_declarations(g, &mut combat, &mut q, &ds).unwrap();
    g.combat = Some(combat);
    ironsmith::put_triggers_on_stack(g, &mut q).unwrap();
}
fn party(c: &Case, key: &str) {
    for &n in if key == "limit" {
        &[1, 2, 4][..]
    } else {
        &[1, 2][..]
    } {
        let mut g = game();
        let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let friend = creature(&mut g, "Bystander", 1, 3);
        g.create_object_from_definition(&body(), A, Zone::Library);
        let power = g.current_power(id);
        let tough = g.current_toughness(id);
        enter(&mut g, &simple(CardType::Artifact), B);
        let land = g.create_object_from_definition(&simple(CardType::Land), A, Zone::Hand);
        g.move_object_by_effect(land, Zone::Battlefield).unwrap();
        for _ in 0..n {
            let x = enter(&mut g, &simple(CardType::Artifact), A);
            if key == "gone" {
                g.move_object_by_effect(x, Zone::Exile).unwrap();
            }
        }
        let _ = gather(&mut g);
        let on = n >= 2;
        let inc = i32::from(on);
        match c.name.as_str() {
            "Armory Mice" => assert_eq!(g.current_toughness(id), Some(tough.unwrap() + 2 * inc)),
            "Gallant Pie-Wielder" => assert_eq!(
                g.object_has_ability(id, &StaticAbility::double_strike()),
                on
            ),
            "Goddric, Cloaked Reveler" => {
                assert_eq!(g.current_power(id), Some(3 + inc));
                assert_eq!(g.current_toughness(id), Some(3 + inc));
                assert_eq!(g.object_has_ability(id, &StaticAbility::flying()), on);
            }
            "Grand Ball Guest" | "Tuinvale Guide" => {
                let guest = c.name == "Grand Ball Guest";
                assert_eq!(g.current_power(id), Some(power.unwrap() + inc));
                assert_eq!(
                    g.current_toughness(id),
                    Some(tough.unwrap() + if guest { inc } else { 0 })
                );
                let ability = if guest {
                    StaticAbility::trample()
                } else {
                    StaticAbility::lifelink()
                };
                assert_eq!(g.object_has_ability(id, &ability), on);
            }
            _ => {
                if c.name == "Ash, Party Crasher" {
                    declare(&mut g, &[id], AttackTarget::Player(B));
                } else {
                    let end = c.name == "Lady of Laughter";
                    g.turn.phase = if end { Phase::Ending } else { Phase::Combat };
                    g.turn.step = Some(if end { Step::End } else { Step::BeginCombat });
                    let mut q = TriggerQueue::new();
                    generate_and_queue_step_triggers(&mut g, &mut q);
                    assert_eq!(count(&q, id), usize::from(on));
                    stack(&mut g, q);
                }
                assert_eq!(g.stack.len(), usize::from(on));
                if !on {
                    continue;
                }
                let target = g.stack.last().unwrap().targets.first().copied();
                let chosen = if let Some(Target::Object(x)) = target {
                    x
                } else {
                    friend
                };
                let before = g.current_power(chosen).unwrap();
                resolve(&mut g);
                match c.name.as_str() {
                    "Lady of Laughter" => assert_eq!(g.player(A).unwrap().hand.len(), 1),
                    "Ash, Party Crasher" | "Pests of Honor" => {
                        assert_eq!(g.counter_count(id, P), 1)
                    }
                    "Bespoke Battlegarb" => assert_eq!(
                        g.object(id).unwrap().attached_to,
                        Some(AttachmentTarget::Object(chosen))
                    ),
                    "Belligerent of the Ball" | "Raging Battle Mouse" => {
                        assert_eq!(g.current_power(chosen), Some(before + 1));
                        if c.name == "Belligerent of the Ball" {
                            assert!(g.object_has_ability(chosen, &StaticAbility::menace()));
                        }
                    }
                    _ => panic!(),
                }
            }
        }
    }
}
struct Tribute {
    pay: bool,
    asked: Vec<PlayerId>,
    enemy: ObjectId,
}
impl DecisionMaker for Tribute {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.asked.push(c.player);
        self.pay
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if c.requirements
            .iter()
            .any(|r| r.legal_targets.contains(&Target::Object(self.enemy)))
        {
            vec![Target::Object(self.enemy)]
        } else {
            First.decide_targets(g, c)
        }
    }
}
fn tribute(c: &Case, n: u32, key: &str) {
    for pay in [false, true] {
        let mut g = game();
        let enemy = g.create_object_from_definition(&body(), B, Zone::Battlefield);
        let relic =
            g.create_object_from_definition(&simple(CardType::Artifact), B, Zone::Battlefield);
        let spell = g.create_object_from_definition(&c.def, A, Zone::Stack);
        let stable = g.object(spell).unwrap().stable_id;
        let placers = if key == "placer" {
            Some(
                [
                    ironsmith::PlayerFilter::You,
                    ironsmith::PlayerFilter::Opponent,
                ]
                .map(|player| {
                    observe(
                        &mut g,
                        Trigger::new(
                            ironsmith::triggers::counters::CounterPutOnTrigger::new(
                                ObjectFilter::creature(),
                            )
                            .counter_type(P)
                            .source_controller(player),
                        ),
                    )
                }),
            )
        } else {
            None
        };
        let mut dm = Tribute {
            pay,
            asked: vec![],
            enemy,
        };
        g.push_to_stack(StackEntry::new(spell, A));
        assert!(g.stack[0].targets.is_empty());
        resolve_stack_entry_with(&mut g, &mut dm)
            .unwrap()
            .expect_complete();
        let id = g.find_object_by_stable_id(stable).unwrap();
        assert!(g.battlefield.contains(&id));
        assert_eq!(dm.asked, vec![B]);
        let expected = if pay { n } else { 0 };
        assert_eq!(g.counter_count(id, P), expected);
        assert_eq!(entry_counters(&g, id), expected);
        let mut q = gather(&mut g);
        assert_eq!(count(&q, id), usize::from(!pay));
        if pay {
            if let Some([alice, bob]) = placers {
                assert_eq!(
                    count(&q, alice),
                    0,
                    "controller of entering creature did not pay tribute"
                );
                assert!(
                    count(&q, bob) > 0,
                    "the opponent who accepted tribute placed the counters"
                );
                let marker = g
                    .turn_store
                    .turn_history
                    .event_records
                    .iter()
                    .filter_map(|r| r.event.downcast::<MarkersChangedEvent>())
                    .find(|e| e.object() == Some(id) && e.amount == n)
                    .expect("tribute placement visible to triggers");
                assert_eq!(marker.source_controller, Some(B));
            }
            continue;
        }
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
        assert_eq!(g.stack.len(), 1);
        if key == "target" {
            assert_eq!(g.stack.last().unwrap().targets.len(), 1);
        }
        if key == "gone" {
            g.move_object_by_effect(id, Zone::Exile).unwrap();
            resolve(&mut g);
            assert!(g.stack.is_empty());
            match c.name.as_str() {
                "Pharagax Giant" => assert_eq!(g.player(B).unwrap().life, 15),
                "Ornitharch" => assert_eq!(
                    g.battlefield
                        .iter()
                        .filter(|x| g.object(**x).unwrap().kind == ObjectKind::Token)
                        .count(),
                    2
                ),
                "Snake of the Golden Grove" => assert_eq!(g.player(A).unwrap().life, 24),
                "Shrike Harpy" => assert!(!g.battlefield.contains(&enemy)),
                "Nessian Demolok" => assert!(!g.battlefield.contains(&relic)),
                "Siren of the Fanged Coast" => assert_eq!(g.current_controller(enemy), Some(A)),
                _ => assert!(!g.battlefield.contains(&id)),
            }
        }
    }
}
fn observe(g: &mut GameState, trigger: Trigger) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Observer")
        .card_types(vec![CardType::Enchantment])
        .with_trigger(trigger, vec![Effect::gain_life(1)])
        .build();
    g.create_object_from_definition(&d, A, Zone::Battlefield)
}
fn ravenous(c: &Case, key: &str) {
    for x in [3u32, 5] {
        let mut g = game();
        let double = key == "x" && x == 3;
        if double {
            let d = CardDefinitionBuilder::new(CardId::new(), "Doubler")
                .card_types(vec![CardType::Enchantment])
                .with_ability(Ability::static_ability(
                    StaticAbility::double_counters_replacement(
                        ObjectFilter::creature(),
                        Some(P),
                        "Double +1/+1 counters".into(),
                    ),
                ))
                .build();
            g.create_object_from_definition(&d, A, Zone::Battlefield);
        }
        g.create_object_from_definition(&simple(CardType::Instant), A, Zone::Library);
        let base = match c.name.as_str() {
            "Broodlord" | "Tyrant Guard" => 3,
            "Exocrine" | "Mawloc" => 2,
            "Hormagaunt Horde" | "Jacked Rabbit" => 1,
            _ => 0,
        };
        let n = if double { 2 * x } else { x };
        let observer = |g: &mut GameState, p| {
            observe(
                g,
                Trigger::enters_battlefield(
                    ObjectFilter::creature().with_power(ironsmith::Comparison::Equal(p)),
                    None,
                ),
            )
        };
        let boosted = observer(&mut g, base + n as i32);
        let printed = observer(&mut g, base);
        let spell = g.create_object_from_definition(&c.def, A, Zone::Stack);
        // The cast pipeline sets X on both the object (entry replacement)
        // and stack entry (spell and copies).
        g.object_mut(spell).unwrap().x_value = Some(x);
        g.push_to_stack(StackEntry::new(spell, A).with_x(x));
        if key == "copy" {
            let mut ctx = EffectContext::new_default(g.new_object_id(), A);
            CopySpellEffect::single(ChooseSpec::SpecificObject(spell))
                .execute(&mut g, &mut ctx)
                .unwrap();
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.stack.last().unwrap().x_value, Some(x));
        }
        resolve(&mut g);
        let id = *g
            .battlefield
            .iter()
            .find(|id| g.object(**id).unwrap().name == c.def.card.name)
            .unwrap();
        assert_eq!(
            g.object(id).unwrap().kind == ObjectKind::Token,
            key == "copy"
        );
        assert_eq!(g.counter_count(id, P), n);
        assert_eq!(entry_counters(&g, id), n);
        let mut q = gather(&mut g);
        assert_eq!((count(&q, boosted), count(&q, printed)), (1, 0));
        if key == "x" {
            // Keep the card's own abilities. The two observers above only
            // measure power on entry, and are not part of this draw test.
            q.entries.retain(|e| e.source == id);
            stack(&mut g, q);
            for _ in 0..5 {
                if g.stack.is_empty() {
                    break;
                }
                resolve(&mut g);
            }
            assert!(g.stack.is_empty());
            assert_eq!(g.player(A).unwrap().hand.len(), usize::from(x >= 5));
        }
    }
}
struct Devour {
    food: Vec<ObjectId>,
    eat: bool,
}
impl DecisionMaker for Devour {
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let legal = c
            .candidates
            .iter()
            .filter(|x| x.legal)
            .map(|x| x.id)
            .collect::<Vec<_>>();
        assert!(
            legal.iter().all(|x| self.food.contains(x)),
            "devour offered an entrant"
        );
        if self.eat { legal } else { vec![] }
    }
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        self.eat
    }
}
fn devour(d: &CardDefinition, n: u32, batch: bool) {
    for eat in [false, true] {
        let mut g = game();
        let food = vec![
            creature(&mut g, "Older", 1, 2),
            creature(&mut g, "Newer", 1, 2),
        ];
        let mut dm = Devour { food, eat };
        let mut ids = vec![];
        if batch {
            for def in [d, d, &body()] {
                let x = g.create_object_from_definition(def, A, Zone::Graveyard);
                ids.push(g.object(x).unwrap().stable_id);
            }
            return_all(&mut g, &mut dm);
        } else {
            let spell = g.create_object_from_definition(d, A, Zone::Stack);
            ids.push(g.object(spell).unwrap().stable_id);
            g.push_to_stack(StackEntry::new(spell, A));
            assert!(dm.food.iter().all(|x| g.battlefield.contains(x)));
            resolve_stack_entry_with(&mut g, &mut dm)
                .unwrap()
                .expect_complete();
        }
        let mut total = 0;
        for stable in ids {
            let id = g.find_object_by_stable_id(stable).unwrap();
            assert!(g.battlefield.contains(&id));
            total += entry_counters(&g, id);
        }
        assert_eq!(total, if eat { n * 2 } else { 0 });
        assert_eq!(
            g.player(A).unwrap().graveyard.len(),
            if eat { 2 } else { 0 }
        );
    }
}
fn simultaneous(c: &Case, key: &str) {
    for n in [1, 3] {
        let mut g = game();
        let witness = observe(
            &mut g,
            Trigger::enters_battlefield(ObjectFilter::creature(), None),
        );
        let x = g.create_object_from_definition(&c.def, A, Zone::Graveyard);
        let stable = g.object(x).unwrap().stable_id;
        for _ in 0..n {
            g.create_object_from_definition(&body(), A, Zone::Graveyard);
        }
        return_all(&mut g, &mut First);
        let id = g.find_object_by_stable_id(stable).unwrap();
        assert!(g.battlefield.contains(&id));
        assert!(g.player(A).unwrap().graveyard.is_empty());
        let q = gather(&mut g);
        let is_body = usize::from(c.def.card.card_types.contains(&CardType::Creature));
        assert_eq!(
            count(&q, witness),
            if key == "suppress" { 0 } else { n + is_body }
        );
        match key {
            "all" => assert_eq!(count(&q, id), n + 1),
            "others" | "leyline" => assert_eq!(count(&q, id), n),
            "suppress" => {
                g.move_object_by_effect(id, Zone::Exile).unwrap();
                enter(&mut g, &body(), A);
                assert_eq!(count(&gather(&mut g), witness), 1);
            }
            "renata" => {
                assert!(g.battlefield.iter().all(|x| g.counter_count(*x, P) == 0));
                let later = enter(&mut g, &body(), A);
                assert_eq!(g.counter_count(later, P), 1);
            }
            _ => panic!(),
        }
    }
}
fn squad(c: &Case) {
    let i = c
        .def
        .optional_costs
        .iter()
        .position(|x| x.kind == ironsmith_core::OptionalCostKind::Squad)
        .unwrap();
    for blank in [false, true] {
        let mut g = game();
        if blank {
            let d = CardDefinitionBuilder::new(CardId::new(), "Blank")
                .card_types(vec![CardType::Artifact])
                .with_ability(Ability::static_ability(
                    StaticAbility::remove_all_abilities(ObjectFilter::enchantment()),
                ))
                .build();
            g.create_object_from_definition(&d, B, Zone::Battlefield);
        }
        let spell = g.create_object_from_definition(&c.def, A, Zone::Stack);
        let stable = g.object(spell).unwrap().stable_id;
        let mut paid = OptionalCostsPaid::from_costs(&c.def.optional_costs);
        paid.pay_times(i, 2);
        g.object_mut(spell).unwrap().optional_costs_paid = paid.clone();
        g.push_to_stack(StackEntry::new(spell, A).with_optional_costs_paid(paid));
        resolve(&mut g);
        let id = g.find_object_by_stable_id(stable).unwrap();
        assert!(g.battlefield.contains(&id));
        let q = gather(&mut g);
        assert_eq!(count(&q, id), usize::from(!blank));
        if !blank {
            stack(&mut g, q);
            resolve(&mut g);
            assert_eq!(g.battlefield.len(), 3);
        }
    }
}
fn tokens(c: &Case, key: &str) {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into(), "D".into()], 20);
    g.turn.active_player = A;
    g.turn.turn_number = 2;
    g.turn.priority_player = Some(A);
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    let mut filter = ObjectFilter::creature().token();
    if key == "ranks" {
        filter = filter.with_subtype(Subtype::Ally);
    }
    let each = observe(&mut g, Trigger::enters_battlefield(filter.clone(), None));
    let batch = observe(
        &mut g,
        Trigger::enters_battlefield_one_or_more(filter, None),
    );
    let mut size = 2;
    let id = g.create_object_from_definition(
        &c.def,
        A,
        if matches!(key, "ranks" | "legion") {
            Zone::Stack
        } else {
            Zone::Battlefield
        },
    );
    let batches = if c.name == "Scurry of Squirrels" {
        2
    } else {
        1
    };
    match key {
        "ranks" => g.push_to_stack(StackEntry::new(id, A)),
        "legion" => {
            for _ in 0..3 {
                g.create_object_from_definition(&body(), B, Zone::Battlefield);
            }
            size = 3;
            g.push_to_stack(StackEntry::new(id, A).with_targets(vec![Target::Player(B)]));
        }
        "warlord" => {
            let allies = [id, enter(&mut g, &body(), A), enter(&mut g, &body(), A)];
            let q = gather(&mut g);
            assert_eq!(count(&q, id), 2);
            stack(&mut g, q);
            resolve(&mut g);
            resolve(&mut g);
            for x in allies {
                assert_eq!(g.counter_count(x, P), 2);
            }
            return;
        }
        _ => {
            let attacker = if key == "blade" {
                let x = creature(&mut g, "Replica", 3, 3);
                assert!(g.attach_object_to_target(id, AttachmentTarget::Object(x)));
                x
            } else {
                id
            };
            if key == "surfer" {
                size = 3;
            }
            declare(&mut g, &[attacker], AttackTarget::Player(B));
        }
    }
    for _ in 0..6 {
        if g.stack.is_empty() {
            break;
        }
        resolve(&mut g);
    }
    assert!(g.stack.is_empty());
    let q = gather(&mut g);
    assert_eq!(count(&q, each), size * batches);
    assert_eq!(count(&q, batch), batches);
}
fn offspring(c: &Case) {
    let mut g = game();
    let price = c
        .def
        .optional_costs
        .iter()
        .position(|x| x.kind == ironsmith_core::OptionalCostKind::Offspring)
        .unwrap();
    let spell = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let stable = g.object(spell).unwrap().stable_id;
    let mut paid = OptionalCostsPaid::from_costs(&c.def.optional_costs);
    paid.pay_times(price, 1);
    g.object_mut(spell).unwrap().optional_costs_paid = paid.clone();
    g.push_to_stack(StackEntry::new(spell, A).with_optional_costs_paid(paid));
    resolve(&mut g);
    let id = g.find_object_by_stable_id(stable).unwrap();
    let q = gather(&mut g);
    let etb = matches!(
        c.name.as_str(),
        "Finch Formation"
            | "Intrepid Rabbit"
            | "Bushy Bodyguard"
            | "Splash Lasher"
            | "Thornplate Intimidator"
            | "Thundertrap Trainer"
    );
    assert_eq!(count(&q, id), 1 + usize::from(etb));
    stack(&mut g, q);
    for _ in 0..3 {
        if g.stack.is_empty() {
            break;
        }
        resolve(&mut g);
    }
    let copy = *g
        .battlefield
        .iter()
        .find(|x| g.object(**x).unwrap().kind == ObjectKind::Token)
        .unwrap();
    assert_eq!(g.object(copy).unwrap().name, c.def.card.name);
    let mut q = gather(&mut g);
    if etb {
        assert_eq!(count(&q, copy), 1);
        assert_eq!(count(&q, id), 0);
    } else {
        match c.name.as_str() {
            "Agate Instigator" => {
                assert_eq!(count(&q, id), 1);
                assert_eq!(count(&q, copy), 0);
                stack(&mut g, q);
                resolve(&mut g);
                assert_eq!(g.player(B).unwrap().life, 19);
                return;
            }
            "Iridescent Vinelasher" => {
                let land = g.create_object_from_definition(&simple(CardType::Land), A, Zone::Hand);
                g.move_object_by_effect(land, Zone::Battlefield).unwrap();
                q = gather(&mut g);
            }
            "Manifold Mouse" | "Darkstar Augur" => {
                if c.name == "Manifold Mouse" {
                    g.turn.phase = Phase::Combat;
                    g.turn.step = Some(Step::BeginCombat);
                } else {
                    g.turn.phase = Phase::Beginning;
                    g.turn.step = Some(Step::Upkeep);
                }
                generate_and_queue_step_triggers(&mut g, &mut q);
            }
            "Starscape Cleric" => {
                g.push_to_stack(StackEntry::ability(id, A, vec![Effect::gain_life(1)]));
                resolve(&mut g);
                q = gather(&mut g);
            }
            "Steampath Charger" => {
                g.mark_damage(id, 10);
                g.mark_damage(copy, 10);
                ironsmith::game_loop::check_and_apply_sbas(&mut g, &mut q).unwrap();
                try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            }
            "Steelburr Champion" | "Coruscation Mage" => {
                let p = if c.name == "Steelburr Champion" { B } else { A };
                let instant =
                    g.create_object_from_definition(&simple(CardType::Instant), p, Zone::Stack);
                g.push_to_stack(StackEntry::new(instant, p));
                let ev = ironsmith::triggers::TriggerEvent::new(
                    ironsmith::events::SpellCastEvent::from_completed_cast(
                        instant,
                        p,
                        Zone::Hand,
                        &g,
                    ),
                    Default::default(),
                );
                let entries = ironsmith::check_triggers(&g, &ev);
                for x in [id, copy] {
                    assert_eq!(entries.iter().filter(|e| e.source == x).count(), 1);
                }
                return;
            }
            _ => panic!(),
        }
        assert_eq!((count(&q, id), count(&q, copy)), (1, 1));
    }
}

pub(super) fn run(c: &Case) {
    let p: Vec<_> = c.scenario.split(':').collect();
    match p.as_slice() {
        ["party", key] => party(c, key),
        ["tribute", n, key] => tribute(c, n.parse().unwrap(), key),
        ["ravenous", key] => ravenous(c, key),
        ["devour", n, key] => devour(&c.def, n.parse().unwrap(), *key == "batch"),
        ["squad"] => squad(c),
        ["offspring"] => offspring(c),
        [key @ ("ranks" | "legion" | "warlord" | "myriad" | "blade" | "surfer")] => tokens(c, key),
        [key] => simultaneous(c, key),
        _ => panic!(),
    }
}
