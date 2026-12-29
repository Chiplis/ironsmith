//! History accumulated before a permanent enters and checked at trigger and resolution.
use super::*;
use CounterType::PlusOnePlusOne as Plus;
use ironsmith::{
    AbilityKind,
    CardType::*,
    ChooseSpec, DecisionMaker, Effect, LegalAction, ManaCost, StackEntry, Step, Subtype, Target,
    TriggerQueue, compute_legal_actions,
    decisions::context::{BooleanContext, OrderContext, SelectObjectsContext, TargetsContext},
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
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
use Zone::Battlefield as BF;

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
fn next(g: &mut GameState) {
    ironsmith::turn::execute_cleanup_step(g);
    g.next_turn();
}
fn leave(g: &mut GameState, id: ObjectId, z: Zone) -> ObjectId {
    g.move_object_by_effect(id, z).unwrap()
}
fn setup(c: &Case) -> (GameState, ObjectId) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, BF);
    (g, id)
}
fn trigger(g: &mut GameState, s: ObjectId, n: usize) {
    let q = pending(g, s);
    assert_eq!(q.entries.len(), n, "initial trigger");
    stack(g, q);
    assert_eq!(g.stack.len(), n);
    for _ in 0..n {
        resolve(g, true);
    }
}
fn supply(g: &mut GameState, p: PlayerId, n: usize) {
    for _ in 0..n {
        g.create_object_from_definition(&body(), p, Zone::Library);
    }
}
fn etb(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    let x = g.create_object_from_definition(d, A, Zone::Hand);
    let key = g.object(x).unwrap().stable_id;
    let receipt = g
        .move_object_with_etb_processing_with_dm(x, BF, &mut First)
        .unwrap();
    assert!(!receipt.pending && receipt.programs.is_empty());
    let t = g.find_object_by_stable_id(key).unwrap();
    assert_eq!(receipt.original.into_result().unwrap().new_id, t);
    assert!(g.battlefield.contains(&t));
    t
}
fn expect(g: &mut GameState, q: TriggerQueue, n: usize) {
    stack(g, q);
    assert_eq!(g.stack.len(), n);
    for _ in 0..n {
        resolve(g, true);
    }
}
fn upkeep(g: &mut GameState, p: PlayerId, n: usize) {
    let q = part(g, p, Step::Upkeep);
    expect(g, q, n);
}
fn activation(g: &GameState, p: PlayerId, s: ObjectId) -> Option<LegalAction> {
    compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==s))
}
fn activate(g: &mut GameState, p: PlayerId, s: ObjectId) {
    let a = activation(g, p, s).expect("legal activation");
    act(g, p, a, &mut Pay::default()).unwrap();
    resolve(g, true);
}
use super::myriad::act;
use ironsmith::{
    decision::SelectFirstDecisionMaker as First, static_abilities::StaticAbilityId as K,
};
fn draw(g: &mut GameState, p: PlayerId, n: i32) {
    let x = creature(g, "Dealer", 1, 1);
    supply(g, p, n as usize);
    pop(g, StackEntry::ability(x, p, vec![Effect::draw(n)]));
}
fn combat(g: &mut GameState) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::BeginCombat);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
fn draw_history(c: &Case) {
    for n in [1, 2, 3] {
        let mut g = game();
        let p = if matches!(c.id, 38487 | 44556 | 43293) {
            B
        } else {
            A
        };
        draw(&mut g, p, n);
        assert_eq!(g.player(p).unwrap().hand.len(), n as usize);
        if c.id == 43293 {
            for _ in 0..3 {
                etb(&mut g, &artifact());
            }
            supply(&mut g, B, 5);
            cast(&mut g, &c.def, vec![]);
            assert_eq!(g.player(B).unwrap().life, 20 - 2 * n);
            continue;
        }
        let s = g.create_object_from_definition(&c.def, A, BF);
        match c.id {
            69711 => {
                for k in [K::Deathtouch, K::Lifelink] {
                    assert_eq!(g.current_has_static_ability_id(s, k), n >= 2);
                }
                next(&mut g);
                assert!(!g.current_has_static_ability_id(s, K::Deathtouch));
            }
            50378 => {
                let t = *g.battlefield.iter().find(|&&x| x != s).unwrap();
                let q = combat(&mut g);
                expect(&mut g, q, usize::from(n > 1));
                assert_eq!(g.counter_count(t, Plus), (n - 1) as u32);
            }
            _ => {
                draw(&mut g, p, 2);
                assert_eq!(g.player(p).unwrap().hand.len(), n as usize);
                next(&mut g);
                draw(&mut g, p, 2);
                assert_eq!(g.player(p).unwrap().hand.len(), n as usize + 1);
            }
        }
    }
}
fn sponge(c: &Case) {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    draw(&mut g, B, 3);
    draw(&mut g, PlayerId(2), 2);
    assert_eq!(g.player(B).unwrap().hand.len(), 3);
    assert_eq!(g.player(PlayerId(2)).unwrap().hand.len(), 2);
    let mut before = g.clone();
    let still_here = etb(&mut before, &c.def);
    assert_eq!(
        before.counter_count(still_here, Plus),
        3,
        "all opponents still in game"
    );
    g.leave_game(B).unwrap();
    let s = etb(&mut g, &c.def);
    assert_eq!(g.counter_count(s, Plus), 3);
}
fn artifact() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Relic")
        .card_types(vec![Artifact])
        .build()
}
fn entry(c: &Case) {
    let mut g = game();
    match c.id {
        57626..=57628 => {
            let t = creature(&mut g, "Witness", 1, 1);
            for _ in 0..if c.id == 57628 { 2 } else { 1 } {
                let a = etb(&mut g, &artifact());
                leave(&mut g, a, Zone::Graveyard);
            }
            let s = etb(&mut g, &c.def);
            assert_eq!(g.current_power(t), Some(3));
            leave(&mut g, s, Zone::Exile);
            assert_eq!(g.current_power(t), Some(1));
        }
        64733 | 64734 => {
            let mut s = etb(&mut g, &c.def);
            assert!(!g.current_has_static_ability_id(s, K::FirstStrike));
            if c.id == 64733 {
                let x = leave(&mut g, s, Zone::Exile);
                let old = s;
                s = leave(&mut g, x, BF);
                assert_ne!(s, old);
                g.refresh_continuous_state().unwrap();
            } else {
                let mut d = body();
                d.card.subtypes = vec![Subtype::Knight];
                let x = etb(&mut g, &d);
                leave(&mut g, x, Zone::Exile);
            }
            assert!(g.current_has_static_ability_id(s, K::FirstStrike));
            next(&mut g);
            assert!(!g.current_has_static_ability_id(s, K::FirstStrike));
        }
        29464 => {
            let chef = etb(&mut g, &c.def);
            assert!(pending(&mut g, chef).entries.is_empty());
            next(&mut g);
            next(&mut g);
            for _ in 0..2 {
                let t = etb(&mut g, &body());
                // Complete entry observations before the creature leaves.
                assert!(pending(&mut g, chef).entries.is_empty());
                leave(&mut g, t, Zone::Graveyard);
                assert!(pending(&mut g, chef).entries.is_empty());
            }
            pop(&mut g, StackEntry::ability(chef, A, vec![Effect::create_tokens(body(), 1)]));
            assert!(pending(&mut g, chef).entries.is_empty());
            assert_eq!(g.battlefield.len(), 2);
            assert_eq!(g.player(A).unwrap().graveyard.len(), 2);
            end(&mut g, 1);
            resolve(&mut g, true);
            let foods = g.battlefield.iter().filter(|&&id| g.current_has_subtype(id, Subtype::Food)).count();
            assert_eq!(foods, 2, "only the two departed nontoken creatures should count");
            assert_eq!(g.battlefield.len(), 4);
        }
        5942 | 55482 => {
            let s = etb(&mut g, &c.def);
            next(&mut g);
            let base = g.current_power(s).unwrap();
            let t = etb(&mut g, &body());
            leave(&mut g, t, Zone::Exile);
            if c.id == 55482 {
                assert_eq!(g.current_power(s), Some(base + 2));
            } else {
                for k in [K::Trample, K::Indestructible] {
                    assert!(g.current_has_static_ability_id(s, k));
                }
            }
            next(&mut g);
            assert_eq!(g.current_power(s), Some(base));
            assert!(!g.current_has_static_ability_id(s, K::Indestructible));
        }
        _ => unreachable!(),
    }
}
fn counters(c: &Case) {
    for placed in [false, true] {
        let (mut g, s) = setup(c);
        let t = creature(&mut g, "Host", 2, 2);
        if placed {
            pop(
                &mut g,
                StackEntry::ability(
                    s,
                    A,
                    vec![Effect::plus_one_counters(1, ChooseSpec::SpecificObject(t))],
                ),
            );
            assert_eq!(g.counter_count(t, Plus), 1);
            g.remove_counters(t, Plus, 1, None, None).unwrap();
        }
        leave(&mut g, t, Zone::Exile);
        for k in [K::Trample, K::Lifelink] {
            assert_eq!(g.current_has_static_ability_id(s, k), placed);
        }
    }
}
fn grave(c: &Case) {
    let mut g = game();
    match c.id {
        25065 => {
            for _ in 0..3 {
                let s = g.create_object_from_definition(&c.def, A, BF);
                assert!(g.attach_object_to_target(s, AttachmentTarget::Player(B)));
            }
            supply(&mut g, B, 8);
            let t = g.create_object_from_definition(&body(), B, BF);
            leave(&mut g, t, Zone::Graveyard);
            end(&mut g, 3);
            for n in [2, 4, 8] {
                resolve(&mut g, true);
                assert_eq!(g.player(B).unwrap().graveyard.len(), n);
            }
        }
        25114 => {
            let x = g.create_token_object_from_definition(&body(), A, BF);
            let y = creature(&mut g, "Borrowed", 2, 2);
            g.set_current_controller(y, B).unwrap();
            let z = g.create_object_from_definition(&body(), B, BF);
            for t in [x, y, z] {
                leave(&mut g, t, Zone::Graveyard);
            }
            cast(&mut g, &c.def, vec![]);
            assert_eq!(g.battlefield.len(), 2);
        }
        7769 => {
            let s = etb(&mut g, &c.def);
            g.remove_summoning_sickness(s);
            let mut x = g.create_object_from_definition(&body(), A, Zone::Graveyard);
            for n in 1..=3 {
                x = leave(&mut g, x, Zone::Hand);
                assert_eq!(activation(&g, A, s).is_some(), n == 3);
                x = leave(&mut g, x, Zone::Graveyard);
            }
        }
        _ => unreachable!(),
    }
}
fn conditions(c: &Case) {
    if c.id == 61753 {
        let (mut g, _) = setup(c);
        g.create_object_from_definition(&c.def, A, BF);
        upkeep(&mut g, A, 2);
        assert_eq!(g.battlefield.len(), 3);
        next(&mut g);
        next(&mut g);
        upkeep(&mut g, A, 0);
    } else {
        for timing in 0..=2 {
            let (mut g, s) = setup(c);
            let mut goblin = body();
            goblin.card.subtypes = vec![Subtype::Goblin];
            if timing == 0 {
                etb(&mut g, &goblin);
            }
            end(&mut g, usize::from(timing != 0));
            if timing == 1 {
                etb(&mut g, &goblin);
            }
            if timing != 0 {
                resolve(&mut g, true);
            }
            assert_eq!(g.battlefield.contains(&s), timing != 2);
        }
    }
}
use ironsmith::ColorSet;
fn free(g: &mut GameState, p: PlayerId, unit: bool, color: ColorSet) {
    let d = CardDefinitionBuilder::new(CardId::new(), "Probe")
        .mana_cost(ManaCost::new())
        .color_indicator(color);
    let d = if unit {
        d.card_types(vec![Creature])
            .power_toughness(PowerToughness::fixed(1, 1))
            .flash()
    } else {
        d.card_types(vec![Instant])
            .with_spell_effect(vec![Effect::gain_life(1)])
    }
    .build();
    let x = g.create_object_from_definition(&d, p, Zone::Hand);
    g.turn.priority_player = Some(p);
    let a = compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==x))
        .unwrap();
    act(g, p, a, &mut Pay::default()).unwrap();
}
fn negate(g: &mut GameState, s: ObjectId) {
    let x = g.stack.last().unwrap().object_id;
    pop(
        g,
        StackEntry::ability(s, A, vec![Effect::counter(ChooseSpec::SpecificObject(x))]),
    );
    assert!(!g.stack.iter().any(|e| e.object_id == x));
}
fn casts(c: &Case) {
    for prior in [false, true] {
        let mut g = game();
        if prior {
            free(
                &mut g,
                A,
                false,
                match c.id {
                    31595 => ColorSet::RED,
                    60918 => ColorSet::BLACK,
                    _ => ColorSet::BLUE,
                },
            );
            resolve(&mut g, true);
        }
        match c.id {
            18501 => {
                supply(&mut g, A, 1);
                let s = etb(&mut g, &c.def);
                trigger(&mut g, s, 1);
                assert_eq!(g.player(A).unwrap().hand.len(), usize::from(prior));
            }
            31595 => {
                let s = etb(&mut g, &c.def);
                assert_eq!(
                    g.counter_count(s, CounterType::MinusOneMinusOne),
                    if prior { 0 } else { 2 }
                );
            }
            60918 => {
                let x = g.create_object_from_definition(&body(), B, BF);
                cast(&mut g, &c.def, vec![Target::Object(x)]);
                assert!(!g.battlefield.contains(&x));
                assert_eq!(g.player(B).unwrap().life, if prior { 17 } else { 20 });
            }
            9382 => {
                let x = creature(&mut g, "Host", 2, 2);
                free(&mut g, A, false, ColorSet::RED);
                resolve(&mut g, true);
                let s = g.create_object_from_definition(&c.def, A, BF);
                assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
                next(&mut g);
                upkeep(&mut g, B, usize::from(prior));
                assert_eq!(g.battlefield.contains(&s), !prior);
            }
            21312 | 22394 => {
                let s = etb(&mut g, &c.def);
                free(&mut g, A, true, ColorSet::GREEN);
                negate(&mut g, s);
                if c.id == 21312 {
                    supply(&mut g, A, 1);
                    let q = combat(&mut g);
                    expect(&mut g, q, usize::from(prior));
                    if !prior {
                        free(&mut g, A, false, ColorSet::BLUE);
                        resolve(&mut g, true);
                        assert!(g.stack.is_empty());
                    }
                    assert_eq!(g.counter_count(s, Plus), 2 * u32::from(prior));
                } else {
                    end(&mut g, usize::from(prior));
                    if prior {
                        resolve(&mut g, true);
                    }
                    assert_eq!(g.battlefield.len(), 1 + 3 * usize::from(prior));
                }
            }
            76257 => {
                let s = etb(&mut g, &c.def);
                g.remove_summoning_sickness(s);
                free(&mut g, A, false, ColorSet::BLUE);
                assert_eq!(activation(&g, A, s).is_some(), prior);
                negate(&mut g, s);
                assert_eq!(activation(&g, A, s).is_some(), prior);
            }
            47724 | 54602 | 40249 => {
                etb(&mut g, &c.def);
                let life = g.player(A).unwrap().life;
                free(&mut g, A, false, ColorSet::WHITE);
                assert_eq!(g.stack.len(), if prior && c.id != 40249 { 1 } else { 2 });
                if g.stack.len() == 2 {
                    resolve(&mut g, true);
                }
                match c.id {
                    40249 => assert_eq!(g.player(A).unwrap().life, life - 1 - i32::from(prior)),
                    47724 => assert_eq!(g.battlefield.len(), if prior { 1 } else { 2 }),
                    _ => assert_eq!(
                        g.player(A).unwrap().mana_pool.total(),
                        if prior { 0 } else { 2 }
                    ),
                }
            }
            _ => unreachable!(),
        }
    }
}
fn predator(c: &Case) {
    for timing in 0..3 {
        let (mut g, s) = setup(c);
        next(&mut g);
        g.turn.phase = Phase::FirstMain;
        g.turn.step = None;
        let y = g.create_object_from_definition(&body(), B, Zone::Hand);
        leave(&mut g, y, BF);
        if timing == 0 {
            free(&mut g, B, true, ColorSet::GREEN);
            negate(&mut g, s);
        }
        end(&mut g, usize::from(timing != 0));
        if timing == 1 {
            free(&mut g, B, true, ColorSet::GREEN);
            negate(&mut g, s);
        }
        if timing != 0 {
            resolve(&mut g, true);
        }
        assert_eq!(g.battlefield.len(), if timing == 2 { 3 } else { 2 });
    }
}
fn quote(g: &GameState, x: ObjectId) -> u32 {
    let o = g.object(x).unwrap();
    ironsmith::decision::calculate_effective_mana_cost(g, A, o, o.mana_cost.as_ref().unwrap())
        .mana_value()
}
fn history(c: &Case) {
    let mut g = game();
    let t = creature(&mut g, "Source", 2, 2);
    match c.id {
        66531 => {
            let s = g.create_object_from_definition(&c.def, A, Zone::Hand);
            let mut cost = quote(&g, s);
            for p in [A, B] {
                let x = g.create_object_from_definition(&artifact(), p, BF);
                pop(
                    &mut g,
                    StackEntry::ability(x, p, vec![Effect::sacrifice_source()]),
                );
                assert_eq!(quote(&g, s), cost - 1);
                cost -= 1;
            }
        }
        10761 => {
            let s = g.create_object_from_definition(&c.def, A, Zone::Hand);
            assert_eq!(quote(&g, s), 6);
            pop(
                &mut g,
                StackEntry::ability(
                    t,
                    A,
                    vec![Effect::deal_damage(5, ChooseSpec::SpecificPlayer(B))],
                ),
            );
            pop(
                &mut g,
                StackEntry::ability(t, B, vec![Effect::gain_life(3)]),
            );
            assert_eq!(g.player(B).unwrap().life, 18);
            assert_eq!(quote(&g, s), 1);
        }
        56430 => {
            let s = etb(&mut g, &c.def);
            let mut positive = g.clone();
            pop(
                &mut positive,
                StackEntry::ability(t, A, vec![Effect::sacrifice_source()]),
            );
            end(&mut positive, 1);
            end(&mut g, 0);
            pop(
                &mut g,
                StackEntry::ability(t, A, vec![Effect::sacrifice_source()]),
            );
            assert!(pending(&mut g, s).entries.is_empty());
        }
        _ => {
            pop(
                &mut g,
                StackEntry::ability(t, A, vec![Effect::gain_life(3), Effect::lose_life(3)]),
            );
            assert_eq!(g.player(A).unwrap().life, 20);
            let s = etb(&mut g, if c.id == 60846 { &c.faces[1] } else { &c.def });
            match c.id {
                355 => {
                    let e = ability(&g, s, false, true);
                    pop(&mut g, e);
                    assert_eq!(g.player(A).unwrap().mana_pool.total(), 3);
                }
                60846 => {
                    let effects = g
                        .current_abilities(s)
                        .unwrap()
                        .into_iter()
                        .filter_map(|a| {
                            if let AbilityKind::Activated(a) = a.kind {
                                Some(a.effects)
                            } else {
                                None
                            }
                        })
                        .nth(1)
                        .unwrap();
                    pop(
                        &mut g,
                        StackEntry::ability(s, A, effects).with_targets(vec![Target::Player(B)]),
                    );
                    assert_eq!(g.player(B).unwrap().life, 17);
                }
                55046 => {
                    let mut d = body();
                    d.card.mana_cost = Some(ManaCost::from_symbols(vec![
                        ironsmith::ManaSymbol::Generic(4),
                        ironsmith::ManaSymbol::Red,
                    ]));
                    let x = g.create_object_from_definition(&d, A, Zone::Hand);
                    assert_eq!(quote(&g, x), 5);
                    g.remove_summoning_sickness(s);
                    activate(&mut g, A, s);
                    assert_eq!(quote(&g, x), 2);
                }
                _ => unreachable!(),
            }
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "draw_history" => draw_history(c),
        "sponge" => sponge(c),
        "entry" => entry(c),
        "counters" => counters(c),
        "grave" => grave(c),
        "conditions" => conditions(c),
        "casts" => casts(c),
        "predator" => predator(c),
        "history" => history(c),
        _ => unreachable!(),
    }
}
