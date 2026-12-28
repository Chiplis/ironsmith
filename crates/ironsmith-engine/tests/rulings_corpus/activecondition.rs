//! Exercise conditions before announcement, after paying costs, and at resolution.
use super::*;
use ironsmith::{
    DecisionMaker, LegalAction, ManaCost, ManaSymbol, PriorityLoopState, PriorityResponse,
    StackEntry, Step, Subtype, Target, TriggerQueue, compute_legal_actions,
    decision::{GameProgress, SelectFirstDecisionMaker},
    decisions::context::{
        BooleanContext, DecisionContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    game_loop::{
        CastStage, apply_decision_context_with_dm as answer,
        apply_priority_response_with_dm as respond, resolve_stack_entry_with,
    },
};
fn symbol(p: u8) -> ManaSymbol {
    use ManaSymbol::*;
    match p {
        b'C' => Colorless,
        b'U' => Blue,
        b'R' => Red,
        b'B' => Black,
        b'G' => Green,
        b'W' => White,
        _ => panic!("invalid color"),
    }
}
fn fund(g: &mut GameState, pips: &str) {
    for p in pips.bytes() {
        g.player_mut(A).unwrap().mana_pool.add(symbol(p), 1);
    }
}
fn body(types: Vec<Subtype>) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Subject")
        .card_types(vec![CardType::Creature])
        .subtypes(types)
        .power_toughness(PowerToughness::fixed(3, 3))
        .mana_cost(ManaCost::from_generic(1))
        .build()
}
fn abilities(g: &GameState, id: ObjectId) -> Vec<LegalAction> {
    compute_legal_actions(g,A).unwrap().into_iter().filter(|a|matches!(a,LegalAction::ActivateAbility{source,..}|LegalAction::ActivateManaAbility{source,..} if *source==id)).collect()
}
fn activate(g: &GameState, id: ObjectId) -> LegalAction {
    abilities(g, id)
        .into_iter()
        .find(|a| matches!(a, LegalAction::ActivateAbility { .. }))
        .expect("ordinary activation")
}

#[derive(Default)]
struct Pay {
    target: Option<ObjectId>,
}
impl DecisionMaker for Pay {
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if c.requirements.len() == 1 {
            let r = &c.requirements[0];
            if let Some(id) = self.target {
                assert!(r.legal_targets.contains(&Target::Object(id)));
                return vec![Target::Object(id)];
            }
            if r.min_targets == 0 {
                return vec![];
            }
            if r.legal_targets.contains(&Target::Player(B)) {
                return vec![Target::Player(B)];
            }
        }
        SelectFirstDecisionMaker.decide_targets(g, c)
    }
    fn decide_boolean(&mut self, g: &GameState, c: &BooleanContext) -> bool {
        SelectFirstDecisionMaker.decide_boolean(g, c)
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if c.max == Some(3) && c.min == 0 {
            return c
                .candidates
                .iter()
                .filter(|o| o.legal)
                .take(3)
                .map(|o| o.id)
                .collect();
        }
        SelectFirstDecisionMaker.decide_objects(g, c)
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        SelectFirstDecisionMaker.decide_options(g, c)
    }
}
fn perform(g: &mut GameState, a: LegalAction, optional: bool) -> Pay {
    perform_aimed(g, a, optional, None)
}
fn perform_aimed(
    g: &mut GameState,
    a: LegalAction,
    optional: bool,
    target: Option<ObjectId>,
) -> Pay {
    let mut dm = Pay {
        target,
        ..Default::default()
    };
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut q = TriggerQueue::new();
    let mut progress = respond(
        g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(a),
        &mut dm,
    )
    .unwrap();
    for _ in 0..32 {
        if state.pending_cast.is_none()
            && state.pending_method_selection.is_none()
            && state.pending_activation.is_none()
            && state.pending_mana_ability.is_none()
        {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = progress else {
            panic!("announcement stalled")
        };
        assert_eq!(ctx.player(), A);
        assert_ne!(g.turn.priority_player, Some(B));
        progress = if state
            .pending_cast
            .as_ref()
            .is_some_and(|p| p.stage == CastStage::ChoosingOptionalCosts)
        {
            let costs = if optional { vec![(0, 1)] } else { vec![] };
            respond(
                g,
                &mut q,
                &mut state,
                &PriorityResponse::OptionalCosts(costs),
                &mut dm,
            )
        } else if matches!(&ctx,DecisionContext::Number(n) if n.is_x_value) {
            respond(g, &mut q, &mut state, &PriorityResponse::XValue(1), &mut dm)
        } else {
            answer(g, &mut q, &mut state, &ctx, &mut dm)
        }
        .unwrap();
    }
    assert!(
        state.pending_cast.is_none()
            && state.pending_method_selection.is_none()
            && state.pending_activation.is_none()
            && state.pending_mana_ability.is_none()
    );
    dm
}
fn shared(name: &str, route: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":route,"faces":[name]})).remove(0)
}
use ironsmith::{
    AbilityKind,
    CardType::{Artifact, Land},
    CounterType::{Loyalty, PlusOnePlusOne as PLUS},
    decision::SelectFirstDecisionMaker as First,
};
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn actions(g: &GameState, x: ObjectId) -> Vec<LegalAction> {
    abilities(g, x)
        .into_iter()
        .filter(|a| matches!(a, LegalAction::ActivateAbility { .. }))
        .collect()
}
fn act(g: &mut GameState, x: ObjectId) {
    let a = activate(g, x);
    perform(g, a, false);
}
fn simple(t: CardType, sub: Vec<Subtype>) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Fixture")
        .card_types(vec![t])
        .subtypes(sub)
        .build()
}
fn live(g: &mut GameState, c: &Case) -> ObjectId {
    let x = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    g.remove_summoning_sickness(x);
    x
}
fn extra(g: &mut GameState, t: CardType) -> ObjectId {
    g.create_object_from_definition(&simple(t, vec![]), A, Zone::Battlefield)
}
fn witness(g: &mut GameState, name: &str, route: &str) -> ObjectId {
    g.create_object_from_definition(&shared(name, route), A, Zone::Battlefield)
}
fn enter(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    let x = g.create_object_from_definition(d, A, Zone::Stack);
    let key = g.object(x).unwrap().stable_id;
    g.push_to_stack(StackEntry::new(x, A));
    resolve(g);
    let id = g.find_object_by_stable_id(key).unwrap();
    assert!(g.battlefield.contains(&id));
    id
}
fn at(g: &GameState, x: ObjectId, index: usize) -> Option<LegalAction> {
    let i = g
        .current_abilities(x)
        .unwrap()
        .iter()
        .enumerate()
        .filter_map(|(i, a)| matches!(a.kind, AbilityKind::Activated(_)).then_some(i))
        .nth(index)
        .unwrap();
    actions(g, x)
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{ability_index,..} if *ability_index==i))
}
fn choose(g: &mut GameState, x: ObjectId, i: usize) {
    let a = at(g, x, i).expect("specified activation legal");
    perform(g, a, false);
}
fn attacker(g: &mut GameState, x: ObjectId, p: PlayerId) {
    let mut combat = ironsmith::CombatState::default();
    combat.attackers.push(ironsmith::AttackerInfo {
        creature: x,
        target: AttackTarget::Player(p),
    });
    g.combat = Some(combat);
}
use Zone::{Battlefield as F, Exile as X, Graveyard as G, Hand as H, Library as L};
use ironsmith::AttackTarget;
use ironsmith::StaticAbility;
fn aimed(g: &mut GameState, x: ObjectId, y: ObjectId) {
    let a = activate(g, x);
    perform_aimed(g, a, false, Some(y));
}
fn gone(g: &mut GameState, y: ObjectId) {
    g.move_object_by_effect(y, X).unwrap();
}
fn put(g: &mut GameState, z: Zone) -> ObjectId {
    g.create_object_from_definition(&body(vec![]), A, z)
}
fn locked(c: &Case) {
    let mut g = game();
    let x = if c.id == 12175 {
        g.create_object_from_definition(&c.def, A, G)
    } else {
        live(&mut g, c)
    };
    match c.id {
        4680 => {
            creature(&mut g, "Cost", 2, 2);
            let y = extra(&mut g, Artifact);
            fund(&mut g, "CWB");
            g.player_mut(A).unwrap().life = 29;
            assert!(at(&g, x, 1).is_none());
            g.player_mut(A).unwrap().life = 30;
            let a = at(&g, x, 1).unwrap();
            perform_aimed(&mut g, a, false, Some(y));
            g.player_mut(A).unwrap().life = 20;
            resolve(&mut g);
            assert_eq!(g.exile.len(), 1);
            assert!(!g.battlefield.contains(&y));
        }
        7319 | 28689 | 37065 => {
            let k = c.id == 37065;
            let y = if k {
                fund(&mut g, "CC");
                let id = g.create_object_from_definition(&shared("Opt", "opt"), A, Zone::Stack);
                g.push_to_stack(StackEntry::new(id, A));
                id
            } else {
                creature(&mut g, "Target", 3, 7)
            };
            let n = ((if k { 3 } else { 4 }) - g.current_power(x).unwrap()) as u32;
            assert!(at(&g, x, usize::from(k)).is_none());
            g.add_counters(x, PLUS, n).unwrap();
            let a = at(&g, x, usize::from(k)).unwrap();
            perform_aimed(&mut g, a, false, Some(y));
            g.remove_counters(x, PLUS, n, None, None).unwrap();
            resolve(&mut g);
            match c.id {
                7319 => assert_eq!(g.damage_on(y), 4),
                28689 => assert_eq!(g.current_power(y), Some(7)),
                _ => {
                    assert_eq!(g.stack.len(), 2);
                    assert_ne!(g.stack[1].object_id, y);
                }
            }
        }
        7741 | 8238 | 28991 => {
            fund(
                &mut g,
                match c.id {
                    7741 => "CCC",
                    8238 => "CCCCCCCC",
                    _ => "G",
                },
            );
            put(&mut g, L);
            assert!(actions(&g, x).is_empty());
            let p = g.current_power(x);
            let y = match c.id {
                7741 => creature(&mut g, "Strong", 4, 4),
                8238 => g.create_object_from_definition(
                    &simple(CardType::Planeswalker, vec![Subtype::Oko]),
                    A,
                    F,
                ),
                _ => g.create_object_from_definition(&shared("Serra Angel", "serra-angel"), B, F),
            };
            if c.id == 8238 {
                g.add_counters(y, Loyalty, 3).unwrap();
            }
            act(&mut g, x);
            gone(&mut g, y);
            resolve(&mut g);
            match c.id {
                7741 => assert_eq!(g.players[0].hand.len(), 1),
                8238 => assert_eq!(g.current_power(x), Some(10)),
                _ => {
                    assert_eq!(g.current_power(x), Some(p.unwrap() + 1));
                    assert!(g.object_has_ability(x, &StaticAbility::flying()));
                }
            }
        }
        12175 => {
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(Step::Upkeep);
            extra(&mut g, Land);
            let b = extra(&mut g, Land);
            assert!(actions(&g, x).is_empty());
            gone(&mut g, b);
            g.create_object_from_definition(&simple(Land, vec![Subtype::Swamp]), A, F);
            act(&mut g, x);
            assert!(g.battlefield.is_empty());
            resolve(&mut g);
            assert_eq!(g.battlefield.len(), 1);
            assert_eq!(g.current_name(g.battlefield[0]).unwrap(), c.name);
        }
        5607 | 44482 | 58066 | 72983 => {
            let p = g.current_power(x);
            let y = creature(&mut g, "Attack", 2, 3);
            if c.id == 72983 {
                attacker(&mut g, y, B);
            }
            fund(
                &mut g,
                match c.id {
                    58066 => "CCCCB",
                    44482 => "GW",
                    _ => "",
                },
            );
            for _ in 1..if c.id == 58066 { 4 } else { 7 } {
                put(&mut g, G);
            }
            assert!(actions(&g, x).is_empty());
            let z = put(&mut g, G);
            if c.id == 72983 {
                aimed(&mut g, x, y)
            } else {
                act(&mut g, x)
            }
            if c.id == 5607 {
                assert_eq!(g.players[0].graveyard.len(), 4)
            } else {
                gone(&mut g, z);
            }
            resolve(&mut g);
            match c.id {
                5607 => assert_eq!(g.current_power(x), Some(p.unwrap() + 3)),
                44482 => assert_eq!(g.current_power(x), Some(4)),
                58066 => assert_eq!((g.players[0].life, g.players[1].life), (22, 18)),
                _ => assert_eq!(g.current_power(y), Some(5)),
            }
        }
        65568 => {
            fund(&mut g, "C");
            let d = simple(Land, vec![]);
            let y = g.create_object_from_definition(&d, B, F);
            for _ in 0..2 {
                g.create_object_from_definition(&d, B, F);
            }
            assert!(actions(&g, x).is_empty());
            let z = g.create_object_from_definition(&d, B, F);
            aimed(&mut g, x, y);
            gone(&mut g, z);
            resolve(&mut g);
            assert_eq!(g.players[1].graveyard.len(), 1);
        }
        42928 => {
            fund(&mut g, "W");
            let y = put(&mut g, G);
            put(&mut g, L);
            witness(&mut g, "Soul Warden", "soul-warden");
            assert!(actions(&g, x).is_empty());
            let z = witness(&mut g, "Soul Warden", "soul-warden");
            aimed(&mut g, x, y);
            gone(&mut g, z);
            resolve(&mut g);
            assert!(g.players[0].graveyard.is_empty());
            assert_eq!(g.players[0].library.len(), 2);
        }
        34250 | 41896 | 71213 => {
            let (n, m) = match c.id {
                34250 => (3, "CCCC"),
                41896 => (6, "CCCUU"),
                _ => (2, "CB"),
            };
            fund(&mut g, m);
            let y = creature(&mut g, "Target", 2, 4);
            g.create_object_from_definition(&simple(Artifact, vec![]), A, L);
            g.create_object_from_definition(&simple(CardType::Instant, vec![]), A, G);
            for _ in 1..n {
                extra(&mut g, Artifact);
            }
            assert!(actions(&g, x).is_empty());
            let z = extra(&mut g, Artifact);
            act(&mut g, x);
            gone(&mut g, z);
            let mut dm = Take;
            resolve_stack_entry_with(&mut g, &mut dm)
                .unwrap()
                .expect_complete();
            if c.id == 71213 {
                assert!(!g.battlefield.contains(&y));
            } else {
                assert_eq!(g.players[0].hand.len(), 1);
            }
        }
        _ => unreachable!(),
    }
}
struct Take;
impl DecisionMaker for Take {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|o| o.legal)
            .take(c.max.unwrap_or(1))
            .map(|o| o.id)
            .collect()
    }
}
fn keeper(c: &Case) {
    let mut g = game();
    let x = live(&mut g, c);
    fund(
        &mut g,
        match c.id {
            36353 => "G",
            36355 => "B",
            36357 => "R",
            36362 => "W",
            _ => "U",
        },
    );
    let y = g.create_object_from_definition(&body(vec![]), B, F);
    put(&mut g, L);
    if c.id == 36355 {
        put(&mut g, G);
    }
    assert!(actions(&g, x).is_empty());
    match c.id {
        36353 | 36355 | 36364 => {
            let z = match c.id {
                36353 => g.create_object_from_definition(&body(vec![]), B, F),
                36355 => put(&mut g, G),
                _ => {
                    for _ in 0..2 {
                        g.create_object_from_definition(&body(vec![]), B, H);
                    }
                    g.players[1].hand[0]
                }
            };
            act(&mut g, x);
            if c.id == 36355 {
                let mut control = g.clone();
                resolve(&mut control);
                assert!(
                    !control.battlefield.contains(&y),
                    "unchanged graveyard control"
                );
            }
            gone(&mut g, z);
            resolve(&mut g);
            match c.id {
                36353 => assert_eq!(g.battlefield.len(), 3),
                36355 => assert!(!g.battlefield.contains(&y)),
                _ => assert_eq!(g.players[0].hand.len(), 1),
            }
        }
        _ => {
            g.player_mut(B).unwrap().life = 21;
            act(&mut g, x);
            g.player_mut(B).unwrap().life = 20;
            resolve(&mut g);
            assert_eq!(
                (g.players[0].life, g.players[1].life),
                if c.id == 36357 { (20, 18) } else { (23, 20) }
            );
        }
    }
}
fn snapshot(c: &Case) {
    let mut g = game();
    let x = live(&mut g, c);
    fund(
        &mut g,
        match c.id {
            5531 => "CR",
            7032 => "",
            57507 => "CW",
            32222 => "CC",
            _ => "CCCCCCCC",
        },
    );
    match c.id {
        32222 => {
            put(&mut g, L);
            let first = put(&mut g, H);
            act(&mut g, x);
            gone(&mut g, first);
            resolve(&mut g);
            assert_eq!(g.players[0].hand.len(), 1);
            g.move_object_by_effect(g.players[0].hand[0], L).unwrap();
            fund(&mut g, "CC");
            act(&mut g, x);
            put(&mut g, H);
            resolve(&mut g);
            assert_eq!(g.players[0].library.len(), 1);
        }
        57507 => {
            act(&mut g, x);
            assert!(g.battlefield.is_empty());
            resolve(&mut g);
            assert_eq!(g.players[0].graveyard.len(), 1);
        }
        _ => {
            let d = body(vec![if c.id == 5531 {
                Subtype::Goblin
            } else {
                Subtype::Spirit
            }]);
            act(&mut g, x);
            let y = g.create_object_from_definition(&d, A, F);
            attacker(&mut g, y, B);
            resolve(&mut g);
            let z = g.create_object_from_definition(&d, A, F);
            attacker(&mut g, z, B);
            if c.id == 25326 {
                assert!(g.object_has_ability(y, &StaticAbility::flying()));
                assert!(!g.object_has_ability(z, &StaticAbility::flying()));
            } else {
                assert_eq!(g.current_power(y), Some(if c.id == 38130 { 6 } else { 4 }));
                assert_eq!(g.current_power(z), Some(3));
            }
        }
    }
}
fn repeat(c: &Case) {
    let mut g = game();
    let x = match c.id {
        9910 | 11411 => g.create_object_from_definition(&c.def, A, G),
        66248 => g.create_object_from_definition(&c.def, A, H),
        _ => live(&mut g, c),
    };
    match c.id {
        928 | 74475 | 24542 => {
            let n = if c.id == 24542 {
                g.current_toughness(x).unwrap()
            } else {
                g.current_power(x).unwrap() + 1
            };
            for i in 0..n {
                fund(
                    &mut g,
                    match c.id {
                        928 => "C",
                        74475 => "U",
                        _ => "R",
                    },
                );
                choose(
                    &mut g,
                    x,
                    match c.id {
                        928 => 3,
                        74475 => 1,
                        _ => 0,
                    },
                );
                resolve(&mut g);
                ironsmith::apply_state_based_actions(&mut g).unwrap();
                if i + 1 < n {
                    assert!(g.battlefield.contains(&x));
                }
            }
            if c.id == 24542 {
                assert_eq!(g.players[0].graveyard.len(), 1)
            } else {
                assert_eq!(g.current_power(x), Some(-1));
            }
        }
        9910 | 11411 | 27594 | 48568 | 50982 | 68038 => {
            let y = creature(&mut g, "Host", 2, 5);
            for _ in 0..2 {
                fund(
                    &mut g,
                    match c.id {
                        9910 => "CCBB",
                        11411 => "CW",
                        48568 => "B",
                        50982 => "R",
                        _ => "CC",
                    },
                );
                if matches!(c.id, 9910 | 68038) {
                    aimed(&mut g, x, y)
                } else {
                    act(&mut g, x)
                }
            }
            assert_eq!(g.stack.len(), 2);
            if c.id == 9910 {
                assert!(g.players[0].graveyard.contains(&x));
            }
            for i in 1..=2 {
                resolve(&mut g);
                match c.id {
                    9910 => assert_eq!(g.exile.len(), 2),
                    11411 => {
                        assert_eq!(g.battlefield.len(), 2);
                        assert!(g.turn_store.skip_next_turn.pending(A) == i as u32);
                    }
                    27594 => {
                        assert_eq!(g.players[1].life, 20 - i);
                        assert_eq!(g.players[0].graveyard.len(), 1);
                    }
                    68038 => {
                        assert_eq!(g.current_power(y), Some(3));
                        assert!(g.current_card_types(y).unwrap().contains(&Artifact));
                    }
                    _ => {
                        assert_eq!(g.players[0].life, 20 - i);
                        assert_eq!(g.damage_on(y) as i32, i);
                    }
                }
            }
        }
        39410 | 46643 | 69703 | 66248 => {
            let y = creature(&mut g, "Host", 2, 3);
            for i in 1..=2 {
                match c.id {
                    39410 => fund(&mut g, "CCCC"),
                    46643 => {
                        put(&mut g, H);
                    }
                    69703 => {
                        extra(&mut g, Land);
                    }
                    _ => fund(&mut g, "B"),
                }
                if c.id == 66248 {
                    aimed(&mut g, x, y)
                } else {
                    act(&mut g, x)
                }
                resolve(&mut g);
                match c.id {
                    66248 => {
                        assert_eq!(g.counter_count(y, CounterType::Prey), i);
                        assert!(g.players[0].hand.contains(&x));
                    }
                    69703 => {
                        assert!(!g.is_tapped(x));
                        assert!(g.object_has_ability(x, &StaticAbility::hexproof()));
                        assert_eq!(g.players[0].hand.len(), i as usize);
                    }
                    _ => {
                        assert!(g.object_has_ability(x, &StaticAbility::flying()));
                        if c.id == 39410 {
                            assert_eq!(g.current_power(x), Some(2 * i as i32));
                        } else {
                            assert_eq!(g.players[0].graveyard.len(), i as usize);
                        }
                    }
                }
            }
        }
        69817 | 74041 | 42299 => {
            put(&mut g, L);
            let (n, d, k) = match c.id {
                69817 => (2, 2, 1),
                74041 => (3, 1, 2),
                _ => (4, 2, 1),
            };
            g.add_counters(x, PLUS, n).unwrap();
            g.mark_damage(x, d);
            for _ in 0..k {
                act(&mut g, x);
                ironsmith::apply_state_based_actions(&mut g).unwrap();
            }
            assert_eq!(g.players[0].graveyard.len(), 1);
            assert!(actions(&g, x).is_empty());
            assert!(g.players[0].hand.is_empty());
            for _ in 0..k {
                resolve(&mut g);
            }
            if c.id == 42299 {
                assert_eq!(g.players[0].hand.len(), 1);
            } else {
                assert_eq!(g.players[1].life, 20 - k);
            }
        }
        _ => unreachable!(),
    }
}
fn earlier(c: &Case) {
    let mut g = game();
    if matches!(c.id, 11735 | 72562 | 76763) {
        for ok in [false, true] {
            let mut h = game();
            if ok {
                let y = enter(&mut h, &body(vec![Subtype::Angel]));
                h.mark_damage(y, 4);
                ironsmith::apply_state_based_actions(&mut h).unwrap();
                assert!(!h.battlefield.contains(&y));
            }
            let x = if c.id == 11735 {
                h.create_object_from_definition(&c.def, A, G)
            } else {
                live(&mut h, c)
            };
            assert_eq!(!actions(&h, x).is_empty(), ok);
            if ok {
                let target = h.create_object_from_definition(&body(vec![]), B, F);
                if c.id == 76763 {
                    aimed(&mut h, x, target);
                } else {
                    act(&mut h, x);
                }
                resolve(&mut h);
                match c.id {
                    11735 => assert_eq!(h.players[0].hand.len(), 1),
                    72562 => assert_eq!(h.players[1].life, 19),
                    _ => assert!(h.is_tapped(target)),
                }
            }
        }
        return;
    }
    let x = live(&mut g, c);
    match c.id {
        4229 => {
            g.tap(x);
            g.create_object_from_definition(&body(vec![Subtype::Dinosaur]), A, G);
            act(&mut g, x);
            assert!(!g.battlefield.contains(&x));
            resolve(&mut g);
            assert_eq!(g.players[0].hand.len(), 1);
        }
        48852 => {
            fund(&mut g, "C");
            let a = extra(&mut g, Artifact);
            act(&mut g, x);
            assert!(!g.battlefield.contains(&a));
            assert_eq!(g.players[0].life, 20);
            resolve(&mut g);
            assert_eq!(g.players[0].life, 21);
        }
        75584 => {
            let y = creature(&mut g, "Target", 2, 2);
            g.tap(y);
            for _ in 0..2 {
                g.create_object_from_definition(&body(vec![Subtype::Elf]), A, F);
            }
            aimed(&mut g, x, y);
            assert_eq!(g.players[0].hand.len(), 1);
            assert!(g.is_tapped(y));
            resolve(&mut g);
            assert!(!g.is_tapped(y));
            assert!(actions(&g, x).is_empty());
        }
        1304 => {
            act(&mut g, x);
            assert!(g.battlefield.is_empty());
            resolve(&mut g);
            assert_eq!(
                g.turn_store
                    .turn_history
                    .permanents_left_battlefield_under_controller(A),
                1
            );
        }
        13161 => {
            g.add_counters(x, CounterType::Named("point".into()), 5)
                .unwrap();
            ironsmith::apply_state_based_actions(&mut g).unwrap();
            assert!(g.battlefield.contains(&x));
            assert_eq!(g.battlefield.len(), 1);
            put(&mut g, L);
            fund(&mut g, "CC");
            act(&mut g, x);
            resolve(&mut g);
            assert!(!g.battlefield.contains(&x));
            assert_eq!(g.battlefield.len(), 1);
            let token = g.battlefield[0];
            assert_eq!(g.object(token).unwrap().kind, ironsmith::ObjectKind::Token);
            assert!(g.current_has_subtype(token, Subtype::Treasure));
        }
        29009 => {
            fund(&mut g, "CCCGW");
            let y = enter(&mut g, &body(vec![]));
            assert!(actions(&g, x).is_empty());
            let z = enter(&mut g, &body(vec![]));
            act(&mut g, x);
            assert!(g.is_tapped(y) && g.is_tapped(z));
            resolve(&mut g);
            assert!(
                g.battlefield
                    .iter()
                    .any(|&id| g.current_power(id) == Some(8))
            );
        }
        _ => unreachable!(),
    }
}
fn blue(g: &mut GameState, x: ObjectId) {
    fund(g, "U");
    choose(g, x, 0);
    resolve(g);
    fund(g, "CCU");
    choose(g, x, 1);
    resolve(g);
    assert_eq!(g.current_power(x), Some(5));
}
fn limit(c: &Case) {
    let mut g = game();
    let x = live(&mut g, c);
    for _ in 0..6 {
        put(&mut g, L);
    }
    blue(&mut g, x);
    fund(&mut g, "CCCCUU");
    choose(&mut g, x, 2);
    resolve(&mut g);
    assert_eq!(g.players[0].hand.len(), 3);
    if c.id == 64264 {
        let t = g.move_object_by_effect(x, X).unwrap();
        let y = g.move_object_by_effect(t, F).unwrap();
        blue(&mut g, y);
        fund(&mut g, "CCCCUU");
        choose(&mut g, y, 2);
        resolve(&mut g);
        assert_eq!(g.players[0].hand.len(), 6);
    } else {
        g.next_turn();
        g.next_turn();
        g.turn.active_player = A;
        g.turn.priority_player = Some(A);
        g.turn.phase = Phase::FirstMain;
        g.turn.step = None;
        fund(&mut g, "CCCCUU");
        assert!(at(&g, x, 1).is_some());
        assert!(at(&g, x, 2).is_none());
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "locked" => locked(c),
        "keeper" => keeper(c),
        "snapshot" => snapshot(c),
        "repeat" => repeat(c),
        "earlier" => earlier(c),
        "limit" => limit(c),
        _ => unreachable!(),
    }
}
