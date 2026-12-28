//! Announce X explicitly. In particular, a double X is one announcement
//! followed by two payments of the same value.
use super::myriad::fund;
use super::*;
use Zone::{Battlefield as BF, Graveyard as GY, Hand, Library};
use ironsmith::{
    AbilityKind,
    CardType::*,
    DecisionMaker, LegalAction, ManaCost, ManaSymbol,
    ManaSymbol::*,
    ObjectKind, PriorityLoopState, PriorityResponse, StackEntry, Target, TriggerQueue,
    UnifiedObjectSnapshot,
    ability::ActivatedAbilityRuntimeExt,
    compute_legal_actions,
    decision::{GameProgress, SelectFirstDecisionMaker as First},
    decisions::context::{DecisionContext, TargetsContext},
    game_loop::{
        apply_decision_context_with_dm as answer, apply_priority_response_with_dm as respond,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    special_actions::perform_activate_mana_ability,
};
fn card(t: CardType, cost: Vec<ManaSymbol>) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Test spell")
        .card_types(vec![t])
        .mana_cost(ManaCost::from_symbols(cost))
        .power_toughness(PowerToughness::fixed(1, 3))
        .build()
}
fn put(g: &mut GameState, d: &CardDefinition, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, A, z)
}
fn mv(g: &GameState, id: ObjectId) -> u32 {
    UnifiedObjectSnapshot::from_object_id(g, id)
        .unwrap()
        .mana_value()
}
fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&id| g.object(id).unwrap().kind == ObjectKind::Token)
        .collect()
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
struct Aim(Vec<Target>);
impl DecisionMaker for Aim {
    fn decide_distribute(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::DistributeContext,
    ) -> Vec<(Target, u32)> {
        if c.total == 0 {
            assert!(self.0.is_empty());
            return vec![];
        }
        assert_eq!(c.targets.len(), 1);
        assert_eq!(self.0, vec![c.targets[0].target]);
        vec![(self.0[0], c.total)]
    }

    fn decide_targets(&mut self, _: &GameState, _: &TargetsContext) -> Vec<Target> {
        self.0.clone()
    }
}
fn offered(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
}
fn announce(
    g: &mut GameState,
    action: LegalAction,
    x: u32,
    targets: Vec<Target>,
    hybrid: &[ManaSymbol],
) {
    let mut q = TriggerQueue::new();
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut dm = Aim(targets);
    let mut progress = respond(
        g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(action),
        &mut dm,
    )
    .unwrap();
    let mut choices = hybrid.iter();
    for _ in 0..48 {
        if state.pending_cast.is_none()
            && state.pending_activation.is_none()
            && state.pending_method_selection.is_none()
            && state.pending_mana_ability.is_none()
        {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = progress else {
            panic!("announcement interrupted")
        };
        progress = match &ctx {
            DecisionContext::Number(n) if n.is_x_value => {
                respond(g, &mut q, &mut state, &PriorityResponse::XValue(x), &mut dm)
            }
            DecisionContext::HybridChoice(h) if !hybrid.is_empty() => {
                let pip = choices.next().unwrap();
                let i = h.options.iter().find(|o| o.symbol == *pip).unwrap().index;
                respond(
                    g,
                    &mut q,
                    &mut state,
                    &PriorityResponse::HybridChoice(i),
                    &mut dm,
                )
            }
            _ => answer(g, &mut q, &mut state, &ctx, &mut dm),
        }
        .unwrap();
    }
    assert!(
        state.pending_cast.is_none()
            && state.pending_activation.is_none()
            && state.pending_method_selection.is_none()
    );
    assert!(choices.next().is_none());
    assert_eq!(
        g.player(A).unwrap().mana_pool.total(),
        0,
        "all supplied mana required for X={x}, stack X={:?}",
        g.stack.last().and_then(|e| e.x_value)
    );
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    if !q.entries.is_empty() {
        put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
    }
}
fn cast(g: &mut GameState, d: &CardDefinition, x: u32, mana: &str, ts: Vec<Target>) -> ObjectId {
    let id = put(g, d, Hand);
    let key = g.object(id).unwrap().stable_id;
    fund(g, mana);
    let a = offered(g, id)
        .unwrap_or_else(|| panic!("spell should be legal: {} X={x} with {mana}", d.card.name));
    announce(g, a, x, ts, &[]);
    let s = g.find_object_by_stable_id(key).unwrap();
    assert_eq!(g.object(s).unwrap().zone, Zone::Stack);
    let entry = g
        .stack
        .iter()
        .find(|e| e.object_id == s && !e.is_ability)
        .unwrap();
    assert_eq!(entry.x_value.unwrap_or(0), x);
    s
}
fn multiple(c: &Case) {
    for x in 1u32..=if c.id == 13800 { 2 } else { 3 } {
        let g = &mut game();
        let (extra, pips, base) = match c.id {
            7822 => (0, "r", 1),
            14381 | 74040 => (0, "", 0),
            16060 => (2, "ww", 4),
            20993 => (0, "www", 3),
            26137 => (0, "g", 1),
            13800 => (0, "rr", 2),
            _ => unreachable!(),
        };
        let n = if c.id == 13800 { 3 * x } else { 2 * x };
        let mut ts = vec![];
        if matches!(c.id, 7822 | 13800) {
            ts.push(Target::Player(B));
        }
        if c.id == 13800 && x == 2 {
            ts.push(Target::Player(A));
        }
        let s = cast(g, &c.def, x, &format!("{}{pips}", n + extra), ts);
        assert_eq!(mv(g, s), base + n);
        resolve(g);
        match c.id {
            14381 | 74040 => assert_eq!(
                g.counter_count(g.battlefield[0], CounterType::PlusOnePlusOne),
                x
            ),
            7822 => assert_eq!(g.player(B).unwrap().life, 20 - x as i32),
            13800 => {
                assert_eq!(g.player(B).unwrap().life, 20 - 5 * x as i32);
                assert_eq!(g.player(A).unwrap().life, if x == 2 { 10 } else { 20 });
            }
            _ => {
                let t = tokens(g);
                assert_eq!(t.len(), x as usize);
                let size = if c.id == 26137 { x as i32 } else { 4 };
                for id in t {
                    assert_eq!(
                        (g.current_power(id), g.current_toughness(id)),
                        (Some(size), Some(size))
                    );
                }
            }
        }
    }
}
fn zero(c: &Case) {
    for x in 0..=1 {
        let g = &mut game();
        let v = creature(g, "Target", 2, 8);
        let d = card(Creature, vec![Generic(1)]);
        let top = put(g, &d, Library);
        if c.id == 43905 {
            put(g, &d, Library);
        }
        let land = card(Land, vec![]);
        let mut ts = vec![];
        let cost = match c.id {
            18559 => {
                if x == 1 {
                    ts.push(Target::Object(v));
                }
                format!("{}b", 4 + x)
            }
            43905 => format!("{x}u"),
            71333 => {
                ts.push(Target::Object(v));
                format!("{x}ww")
            }
            13940 => {
                creature(g, "Ferocious", 4, 4);
                ts.push(Target::Player(B));
                format!("{x}r")
            }
            56685 => {
                let id = put(g, &land, BF);
                if x == 1 {
                    put(g, &land, Hand);
                    ts.push(Target::Object(id));
                }
                format!("{x}r")
            }
            12787 => {
                if x == 1 {
                    ts.push(Target::Player(B));
                }
                format!("{}r", 2 * x)
            }
            _ => unreachable!(),
        };
        let s = cast(g, &c.def, x, &cost, ts.clone());
        assert_eq!(g.stack.last().unwrap().targets, ts);
        let key = g.object(v).unwrap().stable_id;
        let cast_key = g.object(s).unwrap().stable_id;
        resolve(g);
        assert_eq!(
            g.object(g.find_object_by_stable_id(cast_key).unwrap())
                .unwrap()
                .zone,
            GY
        );
        match c.id {
            18559 => {
                assert_eq!(g.player(A).unwrap().hand.len(), x as usize);
                assert_eq!(g.battlefield.contains(&v), x == 0);
            }
            43905 => {
                assert_eq!(g.player(A).unwrap().hand.len(), x as usize);
                assert_eq!(g.battlefield.len(), 1);
            }
            71333 => {
                let lib = &g.player(A).unwrap().library;
                assert_eq!(lib.len(), 2);
                assert_eq!(
                    lib[1 - x as usize],
                    g.find_object_by_stable_id(key).unwrap()
                );
                assert_eq!(lib[x as usize], top);
            }
            13940 => assert_eq!(g.player(B).unwrap().life, 18 - x as i32),
            56685 => assert_eq!(g.battlefield.len(), 2 - x as usize),
            12787 => assert_eq!(g.player(B).unwrap().life, 20 - x as i32),
            _ => unreachable!(),
        }
    }
}
fn trigger(c: &Case) {
    for high in [false, true] {
        let g = &mut game();
        let src = put(g, &c.def, BF);
        let initial = g.current_power(src);
        let x = if high { 4 } else { 2 };
        let twice = matches!(c.id, 19869 | 76669);
        let instant = matches!(c.id, 41893 | 76609);
        let (d, mana, value) = if twice {
            (card(Creature, vec![X, X]), format!("{}", 2 * x), 2 * x)
        } else if instant {
            (card(Instant, vec![X, Blue]), format!("{x}u"), x + 1)
        } else {
            (card(Creature, vec![X]), x.to_string(), x)
        };
        let s = cast(g, &d, x, &mana, vec![]);
        assert_eq!(mv(g, s), value);
        let expected = match c.id {
            19592 => !high,
            21574 | 37493 => high,
            _ => true,
        };
        assert_eq!(g.stack.len(), 1 + usize::from(expected));
        if expected {
            assert_eq!(g.stack.last().unwrap().object_id, src);
            resolve(g);
        }
        let t = tokens(g);
        match c.id {
            19592 => assert_eq!(g.player(A).unwrap().life, if high { 20 } else { 18 }),
            19869 => assert_eq!(g.counter_count(src, CounterType::Charge), 2),
            21574 | 37493 | 76609 => assert_eq!(
                t.len(),
                if !high {
                    0
                } else if c.id == 37493 {
                    2
                } else {
                    1
                }
            ),
            41893 | 76669 => {
                assert_eq!(t.len(), 1);
                let n = if twice { x } else { value };
                assert_eq!(
                    (g.current_power(t[0]), g.current_toughness(t[0])),
                    (Some(n as i32), Some(n as i32))
                );
                if twice {
                    assert_eq!(g.counter_count(t[0], CounterType::PlusOnePlusOne), x);
                }
            }
            59623 => assert_eq!(g.current_power(src), Some(initial.unwrap() + value as i32)),
            66254 => assert_eq!(g.player(A).unwrap().life, 20 - value as i32),
            _ => unreachable!(),
        }
    }
}
fn price(c: &Case) {
    for high in [false, true] {
        let g = &mut game();
        if c.id == 39875 {
            let d = card(Creature, vec![Generic(2)]);
            let v = g.create_object_from_definition(&d, B, BF);
            for _ in 0..if high { 8 } else { 7 } {
                g.create_object_from_definition(&d, B, GY);
            }
            g.refresh_continuous_state().unwrap();
            assert_eq!(mv(g, v), 2);
            assert_eq!(
                g.player(B).unwrap().graveyard.len(),
                if high { 8 } else { 7 }
            );
            let s = cast(
                g,
                &c.def,
                2,
                if high { "uuu" } else { "2uuu" },
                vec![Target::Object(v)],
            );
            assert_eq!(mv(g, s), 5);
            resolve(g);
            assert_eq!(g.current_controller(v), Some(A));
        } else {
            g.create_object_from_definition(&c.def, if c.id == 52899 { B } else { A }, BF);
            let (d, x, cost, value) = match c.id {
                30629 => (
                    card(Creature, vec![X]),
                    if high { 5 } else { 1 },
                    if high { "4" } else { "" },
                    if high { 5 } else { 1 },
                ),
                52899 => (
                    super::subject(&serde_json::json!({"route":"increasing-confusion","faces":["Increasing Confusion"]})).remove(0),
                    if high { 3 } else { 2 },
                    if high { "5u" } else { "2u" },
                    if high { 4 } else { 3 },
                ),
                61268 => (
                    super::subject(&serde_json::json!({"route":"increasing-confusion","faces":["Increasing Confusion"]})).remove(0),
                    if high { 4 } else { 3 },
                    "3u",
                    if high { 5 } else { 4 },
                ),
                _ => unreachable!(),
            };
            let targets = if c.id == 30629 {
                vec![]
            } else {
                vec![Target::Player(B)]
            };
            g.refresh_continuous_state().unwrap();
            let s = cast(g, &d, x, cost, targets);
            assert_eq!(mv(g, s), value);
        }
    }
}
fn converge(c: &Case) {
    for i in 0..3 {
        let g = &mut game();
        let mut ts = vec![];
        let mut target = None;
        let (x, cost, n) = match c.id {
            59876 => [(0, "gu", 2), (3, "3gu", 2), (3, "wubrg", 5)][i],
            64577 => [(0, "uu", 1), (4, "4uu", 1), (4, "wuubrg", 5)][i],
            50244 => {
                let id = put(
                    g,
                    &card(Creature, vec![Generic(if i == 0 { 1 } else { 5 })]),
                    BF,
                );
                ts.push(Target::Object(id));
                target = Some(g.object(id).unwrap().stable_id);
                [(0, "w", 1), (4, "4w", 1), (4, "wubrg", 5)][i]
            }
            _ => unreachable!(),
        };
        cast(g, &c.def, x, cost, ts);
        resolve(g);
        match c.id {
            59876 => assert_eq!(
                g.counter_count(g.battlefield[0], CounterType::PlusOnePlusOne),
                n
            ),
            64577 => assert_eq!(tokens(g).len(), n as usize),
            _ => assert_eq!(
                g.exile
                    .contains(&g.find_object_by_stable_id(target.unwrap()).unwrap()),
                i != 1
            ),
        }
    }
}
fn activate(c: &Case) {
    for x in [0, 3] {
        let g = &mut game();
        let s = put(g, &c.def, BF);
        let charges = g.counter_count(s, CounterType::Charge);
        if c.id == 6677 {
            fund(g, &format!("{}", 2 * x));
        } else {
            put(g, &card(Creature, vec![Generic(4)]), Library);
            put(g, &card(Creature, vec![Generic(x as u8)]), Library);
            fund(g, &x.to_string());
        }
        let i = g.current_abilities(s).unwrap().iter().position(|a| matches!(&a.kind,AbilityKind::Activated(t) if !t.is_runtime_mana_ability(g,s,A))).unwrap();
        announce(
            g,
            LegalAction::ActivateAbility {
                source: s,
                ability_index: i,
            },
            x,
            vec![],
            &[],
        );
        assert!(g.is_tapped(s));
        resolve(g);
        if c.id == 6677 {
            assert_eq!(g.counter_count(s, CounterType::Charge), charges + x);
        } else {
            let h = &g.player(A).unwrap().hand;
            assert_eq!(h.len(), 1);
            assert_eq!(mv(g, h[0]), x);
        }
    }
}
fn hybrid(c: &Case) {
    for (cost, choices) in [
        ("gg", [Green, Green]),
        ("2g", [Generic(2), Green]),
        ("4", [Generic(2), Generic(2)]),
        ("gggg", [Generic(2), Generic(2)]),
        ("2gg", [Generic(2), Generic(2)]),
    ] {
        let g = &mut game();
        let id = put(g, &c.def, Hand);
        fund(g, cost);
        let a = offered(g, id).unwrap();
        announce(g, a, 0, vec![], &choices);
        assert_eq!(mv(g, g.stack[0].object_id), 4);
        resolve(g);
        assert_eq!(
            g.counter_count(g.battlefield[0], CounterType::PlusOnePlusOne),
            u32::from(cost != "4")
        );
    }
}
fn mana(c: &Case) {
    for k in 0..4 {
        let g = &mut game();
        let id = put(g, &c.def, BF);
        g.remove_summoning_sickness(id);
        if c.id == 69311 {
            if k & 1 != 0 {
                creature(g, "Mine Worker", 1, 3);
            }
            if k & 2 != 0 {
                creature(g, "Power Plant Worker", 4, 4);
            }
        }
        let i = g.current_abilities(id).unwrap().iter().position(|a| matches!(&a.kind,AbilityKind::Activated(t) if t.is_runtime_mana_ability(g,id,A))).unwrap();
        perform_activate_mana_ability(g, A, id, i, &mut First).unwrap();
        if c.id == 69311 {
            assert_eq!(
                g.player(A).unwrap().mana_pool.colorless,
                if k == 3 { 3 } else { 1 }
            );
        } else {
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 2);
            let plain = put(g, &card(Creature, vec![Green, Blue]), Hand);
            assert!(offered(g, plain).is_none());
            let d = card(Creature, vec![X, Green, Blue]);
            let s = cast(g, &d, k, &k.to_string(), vec![]);
            assert_eq!(mv(g, s), k + 2);
        }
    }
}
fn counter(c: &Case) {
    for high in [false, true] {
        let g = &mut game();
        if c.id == 5099 {
            let s = cast(
                g,
                &c.def,
                if high { 5 } else { 4 },
                if high { "5r" } else { "4r" },
                vec![Target::Player(B)],
            );
            g.turn.priority_player = Some(A);
            let d = super::subject(
                &serde_json::json!({"route":"counterspell","faces":["Counterspell"]}),
            )
            .remove(0);
            cast(g, &d, 0, "uu", vec![Target::Object(s)]);
            resolve(g);
            assert_eq!(g.stack.len(), usize::from(high));
            if high {
                resolve(g);
            }
            assert_eq!(g.player(B).unwrap().life, if high { 15 } else { 20 });
        } else {
            let blast = c.id == 61314;
            let (d, x) = if blast {
                (card(Instant, vec![X, Red, Red]), if high { 3 } else { 1 })
            } else {
                (card(Instant, vec![X, Blue]), u32::from(high))
            };
            let s = g.create_object_from_definition(&d, B, Zone::Stack);
            g.object_mut(s).unwrap().x_value = Some(x);
            g.push_to_stack(StackEntry::new(s, B).with_x(x));
            let id = put(g, &c.def, Hand);
            fund(
                g,
                if blast {
                    if high { "5u" } else { "3u" }
                } else {
                    "u"
                },
            );
            assert_eq!(mv(g, s), x + if blast { 2 } else { 1 });
            let a = offered(g, id);
            assert_eq!(a.is_some(), blast || !high, "X={x}, Blast={blast}");
            if let Some(a) = a {
                announce(
                    g,
                    a,
                    if blast { x + 2 } else { 0 },
                    vec![Target::Object(s)],
                    if c.id == 41647 { &[Blue] } else { &[] },
                );
                if blast {
                    assert_eq!(g.stack.last().unwrap().x_value, Some(x + 2));
                }
                resolve(g);
                assert!(g.stack.is_empty());
            }
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "multiple" => multiple(c),
        "zero" => zero(c),
        "trigger" => trigger(c),
        "price" => price(c),
        "converge" => converge(c),
        "activate" => activate(c),
        "hybrid" => hybrid(c),
        "mana" => mana(c),
        "counter" => counter(c),
        _ => unreachable!(),
    }
}
