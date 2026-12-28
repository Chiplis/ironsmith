//! Announce spells and abilities through the priority loop. Each decision
//! before the price is paid belongs to the actor, without an intervening pass.
use super::*;
use ironsmith::{
    DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol, PriorityLoopState, PriorityResponse,
    StackEntry, Step, Subtype, Target, TriggerQueue, compute_legal_actions,
    decision::{GameProgress, SelectFirstDecisionMaker},
    decisions::context::{
        BooleanContext, DecisionContext, SelectObjectsContext, SelectOptionsContext,
        TargetsContext, ViewCardsContext,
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
fn cast(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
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
    seen: Vec<ObjectId>,
    target: Option<ObjectId>,
}
impl DecisionMaker for Pay {
    fn view_cards(
        &mut self,
        _: &GameState,
        p: PlayerId,
        cards: &[ObjectId],
        ctx: &ViewCardsContext,
    ) {
        if ctx.public && p == B {
            self.seen.extend_from_slice(cards);
        }
    }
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
        } else if let DecisionContext::HybridChoice(choice) = &ctx
            && let Some(pip) = choice.options.iter().find(|p| {
                matches!(p.symbol, ManaSymbol::White | ManaSymbol::Blue | ManaSymbol::Black
                    | ManaSymbol::Red | ManaSymbol::Green)
                    && g.player(A).unwrap().mana_pool.amount(p.symbol) > 0
            })
        {
            // Prefer the funded colored side over a two-generic default.
            respond(g, &mut q, &mut state, &PriorityResponse::HybridChoice(pip.index), &mut dm)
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
fn ability(g: &GameState, s: ObjectId, trig: bool, index: usize) -> StackEntry {
    let (i, p) = g
        .current_abilities(s)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Triggered(t) if trig => Some((i, t.effects)),
            AbilityKind::Activated(a) if !trig => Some((i, a.effects)),
            _ => None,
        })
        .nth(index)
        .unwrap();
    let o = g.object(s).unwrap();
    StackEntry::ability(s, A, p)
        .with_ability_index(i)
        .with_source_info(o.stable_id, o.name.to_string())
}
fn shared(name: &str, route: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":route,"faces":[name]})).remove(0)
}
fn use_it(g: &mut GameState, s: ObjectId, trig: bool, i: usize) {
    let e = ability(g, s, trig, i);
    g.push_to_stack(e);
    ironsmith::game_loop::resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
use ironsmith::{
    AbilityKind,
    CardType::{Artifact, Creature, Enchantment, Land},
    CounterType::{Loyalty, MinusOneMinusOne as MINUS, PlusOnePlusOne as PLUS},
    decision::SelectFirstDecisionMaker as First,
    object::AttachmentTarget,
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
fn elspeth() -> CardDefinition {
    shared("Elspeth, Sun's Champion", "elspeth-sun-s-champion")
}
fn loyalty(c: &Case) {
    if matches!(c.id, 9917..=9920 | 19587 | 19588) {
        for (d, ic, delta) in [
            (elspeth(), 0, 1),
            (elspeth(), 1, -3),
            (shared("Chandra, Pyromaster", "chandra-pyromaster"), 1, 0),
            (shared("Liliana of the Veil", "liliana-of-the-veil"), 2, -6),
        ] {
            let mut g = game();
            let s = g.create_object_from_definition(&d, A, Zone::Battlefield);
            let n = if c.id == 9920 && delta == -3 { 2 } else { 10 };
            let initial = g.counter_count(s, Loyalty);
            if initial < n {
                g.add_counters(s, Loyalty, n - initial).unwrap();
            } else if initial > n {
                g.remove_counters(s, Loyalty, initial - n, None, None)
                    .unwrap();
            }
            let mut change = delta;
            match c.id {
                19587 | 19588 => {
                    g.create_object_from_definition(&c.def, B, Zone::Battlefield);
                    assert!(at(&g, s, ic).is_none());
                    fund(&mut g, "C");
                }
                _ => {
                    live(&mut g, c);
                    change += 1;
                    if c.id == 9919 {
                        let mut copy = c.def.clone();
                        copy.card.supertypes.clear();
                        g.create_object_from_definition(&copy, A, Zone::Battlefield);
                        change += 1;
                    }
                    if c.id == 9918 {
                        witness(
                            &mut g,
                            "Vorinclex, Monstrous Raider",
                            "vorinclex-monstrous-raider",
                        );
                        if change > 0 {
                            change *= 2;
                        }
                    }
                }
            }
            assert_eq!(g.counter_count(s, Loyalty), n);
            choose(&mut g, s, ic);
            assert_eq!(g.counter_count(s, Loyalty) as i32, n as i32 + change);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        }
        return;
    }
    let mut g = game();
    if c.id == 18006 {
        live(&mut g, c);
        let x = enter(&mut g, &elspeth());
        assert_eq!(g.counter_count(x, Loyalty), 8);
        choose(&mut g, x, 0);
        assert_eq!(g.counter_count(x, Loyalty), 9);
        return;
    }
    if c.id == 67607 || c.id == 1326 {
        let x = enter(&mut g, &c.def);
        let n = g.counter_count(x, Loyalty);
        if c.id == 67607 {
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::BeginCombat);
        }
        choose(&mut g, x, 0);
        assert!(g.stack[0].targets.is_empty());
        assert_eq!(g.counter_count(x, Loyalty), n + 1);
        resolve(&mut g);
        assert!(actions(&g, x).is_empty());
        return;
    }
    let x = enter(&mut g, &elspeth());
    if c.id == 30200 {
        let ship = live(&mut g, c);
        choose(&mut g, x, 0);
        let n = g.counter_count(x, Loyalty);
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::BeginCombat);
        act(&mut g, ship);
        assert_eq!(g.counter_count(x, Loyalty), n - 1);
        assert_eq!(g.loyalty_activations_this_turn(x), 1);
        resolve(&mut g);
        assert!(g.current_has_card_type(ship, Creature));
        return;
    }
    let tef = matches!(c.id, 65674 | 65675);
    if tef {
        let t = live(&mut g, c);
        use_it(&mut g, t, false, 2);
        g.turn.active_player = B;
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::BeginCombat);
    }
    let n = if c.id == 65674 {
        1
    } else if c.id == 66654 {
        3
    } else {
        2
    };
    if c.id == 71796 {
        for _ in 0..2 {
            let s = live(&mut g, c);
            use_it(&mut g, s, true, 2);
        }
    } else if n > 1 {
        let v = if tef {
            witness(&mut g, "The Chain Veil", "the-chain-veil")
        } else {
            live(&mut g, c)
        };
        for _ in 1..n {
            g.untap(v);
            fund(&mut g, "CCCC");
            act(&mut g, v);
            resolve(&mut g);
        }
    }
    for i in 0..n {
        choose(&mut g, x, usize::from(c.id == 66656 && i == 1));
        if !tef {
            assert!(actions(&g, x).is_empty());
        }
        resolve(&mut g);
    }
    assert!(actions(&g, x).is_empty());
    assert_eq!(g.loyalty_activations_this_turn(x), n);
}
fn zone(c: &Case, k: &str) {
    let want = match k {
        "bfield" => Zone::Battlefield,
        "hand" => Zone::Hand,
        _ => Zone::Graveyard,
    };
    for z in [Zone::Hand, Zone::Graveyard, Zone::Battlefield, Zone::Exile] {
        let mut g = game();
        let x = g.create_object_from_definition(&c.def, A, z);
        if z == Zone::Battlefield {
            g.remove_summoning_sickness(x);
        }
        let mana = match c.id {
            3019 => "CCUU",
            5048 => "BBB",
            7917 => "CU",
            21575 => "CUR",
            24717 => "CCW",
            24959 => "B",
            28475 => "CCCCCBB",
            34605 => "CCCCW",
            43270 => "CCCCR",
            606 => "CCU",
            10676 => "CCCCCBB",
            19294 => "CCG",
            21725 => "CWW",
            24017 => "CRRR",
            26307 => "CCCU",
            26576 => "CCB",
            30039 | 71087 => "CB",
            37705 => "CCCC",
            62820 | 73986 => "CU",
            _ => "",
        };
        fund(&mut g, mana);
        for _ in 0..3 {
            g.create_object_from_definition(&body(vec![]), A, Zone::Hand);
        }
        match c.id {
            10247 => {
                g.create_object_from_definition(
                    &simple(Artifact, vec![Subtype::Food]),
                    A,
                    Zone::Battlefield,
                );
            }
            25877 | 15935 => {
                for _ in 0..3 {
                    g.create_object_from_definition(
                        &body(vec![if c.id == 15935 {
                            Subtype::Vampire
                        } else {
                            Subtype::Cleric
                        }]),
                        A,
                        Zone::Battlefield,
                    );
                }
            }
            19294 => {
                extra(&mut g, Land);
            }
            71087 | 37705 => {
                g.turn.phase = Phase::Beginning;
                g.turn.step = Some(Step::Upkeep);
                for _ in 0..3 {
                    extra(&mut g, Artifact);
                }
            }
            24717 => {
                let y = creature(&mut g, "Host", 2, 2);
                if z == Zone::Battlefield {
                    g.attach_object_to_target(x, AttachmentTarget::Object(y));
                }
            }
            28475 | 22436 => {
                g.create_object_from_definition(&body(vec![]), A, Zone::Graveyard);
            }
            _ => {}
        }
        let legal = if c.id == 3019 || c.id == 10676 {
            at(&g, x, 1).is_some()
        } else if c.id == 71087 && z == Zone::Hand {
            at(&g, x, 0).is_some()
        } else {
            !actions(&g, x).is_empty()
        };
        assert_eq!(legal, z == want, "zone {z:?}");
        if z == want {
            if c.id == 3019 || c.id == 10676 {
                choose(&mut g, x, 1);
            } else {
                act(&mut g, x);
            }
            assert_eq!(g.stack.len(), 1);
        }
    }
}
fn attacker(g: &mut GameState, x: ObjectId, p: PlayerId) {
    let mut combat = ironsmith::CombatState::default();
    combat.attackers.push(ironsmith::AttackerInfo {
        creature: x,
        target: AttackTarget::Player(p),
    });
    g.combat = Some(combat);
}
use ironsmith::AttackTarget;
fn single(c: &Case) {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    let x = if c.id == 39392 {
        g.create_object_from_definition(&c.def, A, Zone::Graveyard)
    } else {
        live(&mut g, c)
    };
    let n = match c.id {
        39392 => 5,
        50777 => 3,
        _ => 2,
    };
    match c.id {
        39392 => fund(&mut g, "UB"),
        15763 => fund(&mut g, "CB"),
        45913 => {
            extra(&mut g, Artifact);
        }
        50777 => {
            g.create_object_from_definition(&body(vec![]), A, Zone::Graveyard);
        }
        _ => {
            let z = creature(&mut g, "Attacker", 2, 2);
            attacker(&mut g, z, B);
        }
    }
    let d = body(vec![]);
    for _ in 1..n {
        g.create_object_from_definition(&d, B, Zone::Graveyard);
    }
    g.create_object_from_definition(&d, PlayerId(2), Zone::Graveyard);
    assert!(actions(&g, x).is_empty());
    g.create_object_from_definition(&d, B, Zone::Graveyard);
    assert!(!actions(&g, x).is_empty());
}
fn grave(c: &Case) {
    let mut g = game();
    let x = g.create_object_from_definition(
        &c.def,
        A,
        if matches!(c.id, 56512 | 57511) {
            Zone::Battlefield
        } else {
            Zone::Graveyard
        },
    );
    let key = g.object(x).unwrap().stable_id;
    match c.id {
        7322 => {
            fund(&mut g, "CB");
            assert!(actions(&g, x).is_empty());
            let a = g.move_object_by_effect(x, Zone::Battlefield).unwrap();
            g.remove_summoning_sickness(a);
            assert!(actions(&g, a).is_empty());
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::DeclareAttackers);
            ironsmith::combat_state::declare_attackers(
                &mut g,
                &mut ironsmith::CombatState::default(),
                vec![(a, AttackTarget::Player(B))],
            )
            .unwrap();
            let x = g.move_object_by_effect(a, Zone::Graveyard).unwrap();
            g.turn.phase = Phase::Ending;
            g.turn.step = Some(Step::End);
            g.turn.priority_player = Some(A);
            act(&mut g, x);
            resolve(&mut g);
            assert!(
                g.battlefield
                    .contains(&g.find_object_by_stable_id(key).unwrap())
            );
        }
        54945 => {
            fund(&mut g, "CCBG");
            for _ in 0..4 {
                g.create_object_from_definition(&body(vec![]), A, Zone::Library);
            }
            act(&mut g, x);
            assert_eq!(g.player(A).unwrap().graveyard.len(), 5);
            assert!(g.player(A).unwrap().library.is_empty());
        }
        55791 | 41899 => {
            for _ in 0..2 {
                g.create_object_from_definition(
                    &simple(Artifact, vec![]),
                    A,
                    if c.id == 55791 {
                        Zone::Graveyard
                    } else {
                        Zone::Battlefield
                    },
                );
            }
            let mut h = g.clone();
            let other = h.move_object_by_effect(x, Zone::Hand).unwrap();
            h.create_object_from_definition(&simple(Artifact, vec![]), A, Zone::Graveyard);
            assert!(actions(&h, other).is_empty());
            act(&mut g, x);
            resolve(&mut g);
            let new = g.find_object_by_stable_id(key).unwrap();
            if c.id == 55791 {
                assert!(g.exile.contains(&new));
                assert_eq!(g.exile.len(), 3);
            } else {
                assert!(g.player(A).unwrap().hand.contains(&new));
                assert!(g.battlefield.is_empty());
            }
        }
        56512 => {
            fund(&mut g, "CCB");
            assert!(actions(&g, x).is_empty());
            g.create_object_from_definition(&body(vec![Subtype::Elf]), A, Zone::Graveyard);
            act(&mut g, x);
            assert_eq!(g.exile.len(), 1);
        }
        70493 => {
            fund(&mut g, "CB");
            assert!(actions(&g, x).is_empty());
            creature(&mut g, "Offering", 1, 1);
            act(&mut g, x);
            assert!(g.battlefield.is_empty());
            resolve(&mut g);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
        72006 => {
            fund(&mut g, "CCCWW");
            act(&mut g, x);
            assert!(g.exile.contains(&g.find_object_by_stable_id(key).unwrap()));
            assert!(g.player(A).unwrap().graveyard.is_empty());
        }
        57511 => {
            let y = g.create_object_from_definition(&c.def, A, Zone::Graveyard);
            assert!(actions(&g, y).is_empty());
            act(&mut g, x);
            let a = creature(&mut g, "Early", 2, 2);
            resolve(&mut g);
            let b = creature(&mut g, "Late", 2, 2);
            for id in [a, b] {
                assert_eq!(
                    g.current_has_static_ability_id(
                        id,
                        ironsmith::static_abilities::StaticAbilityId::Indestructible
                    ),
                    id == a
                );
            }
        }
        _ => unreachable!(),
    }
}
fn life(c: &Case) {
    let mut g = game();
    if c.id == 2291 {
        let s = witness(&mut g, "Atog", "atog");
        let mut d = body(vec![]);
        d.card.card_types.push(Artifact);
        g.create_object_from_definition(&d, A, Zone::Battlefield);
        assert!(!actions(&g, s).is_empty());
        live(&mut g, c);
        assert!(actions(&g, s).is_empty());
        let a = extra(&mut g, Artifact);
        act(&mut g, s);
        assert!(!g.battlefield.contains(&a));
        return;
    }
    let s = witness(&mut g, "Griselbrand", "griselbrand");
    let f = g.create_object_from_definition(&shared("Fling", "fling"), A, Zone::Hand);
    fund(&mut g, "CR");
    assert!(cast(&g, f).is_some());
    assert!(!actions(&g, s).is_empty());
    live(&mut g, c);
    assert!(actions(&g, s).is_empty());
    assert_eq!(cast(&g, f).is_some(), c.id == 36038);
}
fn currency(c: &Case) {
    let mut g = game();
    let x = live(&mut g, c);
    match c.id {
        16327 | 57820 | 75589 | 40344 | 7656 => {
            let (pip, kind) = match c.id {
                16327 => ("B", MINUS),
                57820 => ("U", CounterType::Oil),
                75589 => ("C", CounterType::Wish),
                40344 => ("", CounterType::Eon),
                _ => ("", PLUS),
            };
            fund(&mut g, pip);
            let current = g.counter_count(x, kind.clone());
            if current > 0 {
                g.remove_counters(x, kind.clone(), current, None, None)
                    .unwrap();
            }
            assert!(actions(&g, x).is_empty());
            let n = if c.id == 7656 { 3 } else { 1 };
            g.add_counters(x, kind.clone(), n).unwrap();
            act(&mut g, x);
            if c.id == 40344 {
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
            } else {
                assert_eq!(g.counter_count(x, kind), n - 1);
            }
        }
        16883 => {
            g.tap(x);
            let z = witness(&mut g, "Solemnity", "solemnity");
            assert!(actions(&g, x).is_empty());
            g.move_object_by_effect(z, Zone::Exile).unwrap();
            witness(&mut g, "Vizier of Remedies", "vizier-of-remedies");
            act(&mut g, x);
            assert_eq!(g.counter_count(x, MINUS), 0);
            resolve(&mut g);
            assert!(!g.is_tapped(x));
        }
        44963 => {
            let y = g.create_object_from_definition(&body(vec![]), A, Zone::Command);
            g.set_commander(y);
            g.player_mut(A).unwrap().add_commander(y);
            act(&mut g, x);
            assert_eq!(g.counter_count(x, CounterType::Soul), 1);
            g.add_counters(x, CounterType::Soul, 1).unwrap();
            resolve(&mut g);
            assert_eq!(g.player(A).unwrap().life, 14);
        }
        70987..=70989 => {
            let a = creature(&mut g, "Host", 2, 2);
            assert!(g.attach_object_to_target(x, AttachmentTarget::Object(a)));
            fund(&mut g, "CCC");
            g.set_summoning_sick(a);
            g.tap(a);
            assert!(actions(&g, a).is_empty());
            g.remove_summoning_sickness(a);
            g.untap(a);
            assert!(actions(&g, a).is_empty());
            g.tap(a);
            act(&mut g, a);
            assert!(!g.is_tapped(a));
            assert_eq!(g.current_power(a), Some(2));
            resolve(&mut g);
            assert_eq!(g.current_power(a), Some(4));
        }
        73844 => {
            g.add_counters(x, CounterType::Pin, 2).unwrap();
            fund(&mut g, "CCCC");
            act(&mut g, x);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            g.add_counters(x, CounterType::Pin, 1).unwrap();
            resolve(&mut g);
            assert_eq!(g.player(B).unwrap().life, 17);
        }
        74131 => {
            fund(&mut g, "BB");
            let n = g.current_toughness(x).unwrap() as u32;
            if n > 1 {
                g.add_counters(x, MINUS, n - 1).unwrap();
            }
            act(&mut g, x);
            assert_eq!(g.stack.len(), 1);
            ironsmith::game_loop::check_and_apply_sbas(&mut g, &mut TriggerQueue::new()).unwrap();
            assert!(!g.battlefield.contains(&x));
            assert!(actions(&g, x).is_empty());
        }
        _ => unreachable!(),
    }
}
fn discard(c: &Case) {
    let mut g = game();
    let s = live(&mut g, c);
    let n = if matches!(c.id, 50779 | 69715 | 39650) {
        2
    } else {
        1
    };
    for _ in 0..n {
        if c.id != 39650 {
            assert!(actions(&g, s).is_empty() || c.id == 69715);
        }
        g.create_object_from_definition(&body(vec![]), A, Zone::Hand);
    }
    if c.id == 39650 {
        fund(&mut g, "CCCC");
        assert!(actions(&g, s).is_empty());
        fund(&mut g, "C");
        for _ in 0..3 {
            g.create_object_from_definition(&body(vec![]), A, Zone::Library);
        }
        act(&mut g, s);
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        resolve(&mut g);
        assert_eq!(g.player(A).unwrap().hand.len(), 5);
        return;
    }
    act(&mut g, s);
    if c.id == 69715 {
        resolve(&mut g);
        act(&mut g, s);
    }
    assert!(g.player(A).unwrap().hand.is_empty());
    assert_eq!(g.player(A).unwrap().graveyard.len(), n);
    assert_eq!(g.stack.len(), 1);
}
fn tap(c: &Case) {
    let mut g = game();
    let s = live(&mut g, c);
    match c.id {
        3737 => {
            fund(&mut g, "B");
            let x =
                g.create_object_from_definition(&body(vec![Subtype::Knight]), A, Zone::Battlefield);
            g.set_summoning_sick(x);
            let t = creature(&mut g, "Small", 1, 1);
            g.set_summoning_sick(s);
            assert!(actions(&g, s).is_empty());
            g.remove_summoning_sickness(s);
            let a = activate(&g, s);
            perform_aimed(&mut g, a, false, Some(t));
            assert!(g.is_tapped(s));
            assert!(g.is_tapped(x));
        }
        69318 => {
            let x = creature(&mut g, "New", 2, 2);
            g.set_summoning_sick(x);
            g.set_summoning_sick(s);
            assert!(actions(&g, s).is_empty());
            g.remove_summoning_sickness(s);
            act(&mut g, s);
            assert!(g.is_tapped(s) && g.is_tapped(x));
        }
        13804 => {
            let mut d = body(vec![]);
            d.card.mana_cost = Some(ManaCost::from_symbols(vec![ManaSymbol::Blue]));
            for _ in 0..2 {
                let y = g.create_object_from_definition(&d, A, Zone::Battlefield);
                g.tap(y);
            }
            g.tap(s);
            fund(&mut g, "UU");
            act(&mut g, s);
            assert!(g.battlefield.iter().all(|&x| !g.is_tapped(x)));
        }
        29696 => {
            let d = CardDefinitionBuilder::new(CardId::new(), "Mana creature")
                .card_types(vec![Creature])
                .power_toughness(PowerToughness::fixed(1, 1))
                .taps_for(ManaSymbol::White)
                .build();
            let p = g.create_object_from_definition(&d, A, Zone::Battlefield);
            g.remove_summoning_sickness(p);
            act(&mut g, s);
            assert!(g.is_tapped(s));
            assert!(!g.is_tapped(p));
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            resolve(&mut g);
            assert_eq!(g.battlefield.len(), 3);
        }
        _ => {
            for tax in [false, true] {
                let mut h = g.clone();
                if tax {
                    witness(&mut h, "Suppression Field", "suppression-field");
                }
                let required = if tax { 6 } else { 4 };
                let mut xs = vec![];
                for _ in 0..required {
                    assert!(actions(&h, s).is_empty());
                    let x = creature(&mut h, "New", 1, 1);
                    h.set_summoning_sick(x);
                    xs.push(x);
                }
                xs.push(creature(&mut h, "Extra", 1, 1));
                act(&mut h, s);
                assert_eq!(xs.iter().filter(|&&id| h.is_tapped(id)).count(), required);
            }
        }
    }
    assert!(matches!(c.id, 30409 | 30410 | 29696) || g.stack.len() == 1);
}
fn paid(c: &Case) {
    let mut g = game();
    let s = live(&mut g, c);
    match c.id {
        4797 => {
            creature(&mut g, "First", 1, 1);
            creature(&mut g, "Second", 1, 1);
            act(&mut g, s);
            assert!(!g.player(A).unwrap().graveyard.is_empty());
            resolve(&mut g);
            assert_eq!(g.player(A).unwrap().life, 20);
            assert_eq!(g.player(B).unwrap().life, 20);
        }
        27727 => {
            fund(&mut g, "CRCR");
            let d = shared("Snow-Covered Mountain", "snow-covered-mountain");
            for p in [A, B] {
                g.create_object_from_definition(&d, p, Zone::Battlefield);
            }
            act(&mut g, s);
            resolve(&mut g);
            assert!(actions(&g, s).is_empty());
            g.set_current_controller(s, B).unwrap();
            g.turn.priority_player = Some(B);
            g.player_mut(B).unwrap().mana_pool.add(ManaSymbol::Red, 2);
            assert!(
                !compute_legal_actions(&g, B)
                    .unwrap()
                    .iter()
                    .any(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==s))
            );
        }
        41206 => {
            fund(&mut g, "U");
            act(&mut g, s);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
            assert!(!g.battlefield.contains(&s));
            assert_eq!(g.stack.len(), 1);
        }
        59547 => {
            for i in 0..2 {
                let mut h = g.clone();
                let bat = h.create_object_from_definition(
                    &body(vec![Subtype::Bat]),
                    A,
                    Zone::Battlefield,
                );
                fund(&mut h, "CCCBB");
                choose(&mut h, s, i);
                assert!(!h.battlefield.contains(&bat));
            }
        }
        _ => {
            let t = if c.id == 57071 {
                extra(&mut g, Artifact)
            } else {
                g.create_object_from_definition(&body(vec![]), B, Zone::Battlefield)
            };
            if c.id == 60939 {
                fund(&mut g, "W");
                attacker(&mut g, t, A);
            }
            let a = activate(&g, s);
            perform_aimed(&mut g, a, false, Some(t));
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
            assert!(!g.battlefield.contains(&s));
            assert!(g.battlefield.contains(&t));
            resolve(&mut g);
            assert!(!g.battlefield.contains(&t));
        }
    }
}
fn more(c: &Case) {
    let mut g = game();
    let s = live(&mut g, c);
    match c.id {
        1158 => {
            for _ in 0..2 {
                fund(&mut g, "CCCRR");
                act(&mut g, s);
                resolve(&mut g);
            }
            assert!(actions(&g, s).is_empty());
        }
        1590 | 1591 => {
            g.tap(s);
            g.set_summoning_sick(s);
            let a =
                g.create_object_from_definition(&body(vec![Subtype::Wall]), A, Zone::Battlefield);
            fund(&mut g, "RR");
            act(&mut g, s);
            resolve(&mut g);
            assert!(g.is_tapped(a));
            g.move_object_by_effect(a, Zone::Exile).unwrap();
            let b =
                g.create_object_from_definition(&body(vec![Subtype::Wall]), A, Zone::Battlefield);
            act(&mut g, s);
            resolve(&mut g);
            assert!(g.is_tapped(b));
        }
        4934 | 44675 => {
            fund(&mut g, "CW");
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::DeclareBlockers);
            assert!(!actions(&g, s).is_empty());
            g.turn.active_player = B;
            assert_eq!(!actions(&g, s).is_empty(), c.id == 4934);
        }
        28887 => {
            g.player_mut(A).unwrap().life = 6;
            assert!(actions(&g, s).is_empty());
            g.player_mut(A).unwrap().life = 7;
            act(&mut g, s);
            assert_eq!(g.player(A).unwrap().life, 0);
        }
        32459 | 74941 => {
            let zone = if c.id == 32459 {
                Zone::Graveyard
            } else {
                Zone::Library
            };
            fund(&mut g, "CC");
            for _ in 0..2 {
                assert!(actions(&g, s).is_empty());
                g.create_object_from_definition(&body(vec![]), A, zone);
            }
            act(&mut g, s);
            assert_eq!(g.exile.len(), 2);
        }
        76382 => {
            g.create_object_from_definition(&body(vec![]), A, Zone::Library);
            creature(&mut g, "Cost", 1, 1);
            let mut h = g.clone();
            let t = h.create_object_from_definition(&body(vec![]), B, Zone::Battlefield);
            let a = activate(&h, s);
            perform_aimed(&mut h, a, false, Some(t));
            h.move_object_by_effect(t, Zone::Exile).unwrap();
            resolve(&mut h);
            assert!(h.player(A).unwrap().hand.is_empty());
            act(&mut g, s);
            assert!(g.stack[0].targets.is_empty());
            assert_eq!(g.player(A).unwrap().life, 19);
            resolve(&mut g);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
        _ => unreachable!(),
    }
}
fn reduce(c: &Case) {
    use ManaSymbol::{Blue, Generic, Snow};
    use ironsmith::{TotalCost, costs::Cost};
    let mut g = game();
    let s = if c.id == 68821 {
        g.create_object_from_definition(&c.def, B, Zone::Battlefield)
    } else {
        live(&mut g, c)
    };
    match c.id {
        18213 | 18214 | 44868 | 55955 | 57059 => {
            for _ in 0..7 {
                match c.id {
                    18213 | 18214 => {
                        g.mark_creature_attacked_this_turn(s);
                        g.create_object_from_definition(
                            &body(vec![Subtype::Dragon]),
                            A,
                            Zone::Battlefield,
                        );
                    }
                    44868 => {
                        g.create_object_from_definition(&body(vec![]), A, Zone::Graveyard);
                    }
                    55955 => {
                        g.create_object_from_definition(
                            &simple(Enchantment, vec![Subtype::Shrine]),
                            A,
                            Zone::Battlefield,
                        );
                    }
                    _ => {
                        for t in [
                            Subtype::Wizard,
                            Subtype::Warrior,
                            Subtype::Rogue,
                            Subtype::Cleric,
                        ] {
                            g.create_object_from_definition(&body(vec![t]), A, Zone::Battlefield);
                        }
                        break;
                    }
                }
            }
            creature(&mut g, "Target", 2, 2);
            assert!(actions(&g, s).is_empty());
            fund(
                &mut g,
                match c.id {
                    18213 | 18214 => "R",
                    44868 => "GG",
                    55955 => "W",
                    _ => "U",
                },
            );
            act(&mut g, s);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            assert_eq!(g.stack.len(), 1);
        }
        57931 => {
            let t = g.create_object_from_definition(
                &shared("Jack-o'-Lantern", "jack-o-lantern"),
                A,
                Zone::Graveyard,
            );
            let k = g.object(t).unwrap().stable_id;
            for v in 2..=5 {
                let d = CardDefinitionBuilder::new(CardId::new(), "Price")
                    .card_types(vec![Artifact])
                    .mana_cost(ManaCost::from_generic(v))
                    .build();
                g.create_object_from_definition(&d, A, Zone::Graveyard);
            }
            fund(&mut g, "C");
            act(&mut g, s);
            assert!(g.exile.contains(&g.find_object_by_stable_id(k).unwrap()));
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        }
        65538 => {
            witness(&mut g, "Training Grounds", "training-grounds");
            witness(&mut g, "Suppression Field", "suppression-field");
            for price in ["UBRG", "CCBRG", "CCCCCCCC"] {
                let mut h = g.clone();
                fund(&mut h, price);
                act(&mut h, s);
                assert_eq!(h.stack.len(), 1, "completed Tazri activation for {price}");
                assert_eq!(
                    h.player(A).unwrap().mana_pool.total(),
                    0,
                    "Tazri payment {price}"
                );
            }
        }
        66337 | 66338 => {
            let d = CardDefinitionBuilder::new(CardId::new(), "Machine")
                .card_types(vec![Artifact])
                .with_activated(
                    TotalCost::mana(ManaCost::from_generic(3)),
                    vec![Effect::gain_life(1)],
                )
                .build();
            let x = g.create_object_from_definition(&d, A, Zone::Battlefield);
            let rock = CardDefinitionBuilder::new(CardId::new(), "Stone")
                .card_types(vec![Artifact])
                .taps_for(ManaSymbol::Colorless)
                .build();
            let y = g.create_object_from_definition(&rock, A, Zone::Battlefield);
            if c.id == 66337 {
                act(&mut g, x);
                assert!(g.is_tapped(y));
                assert_eq!(g.stack.len(), 1);
            } else {
                let a = abilities(&g, y).into_iter().next().unwrap();
                perform(&mut g, a, false);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 1);
            }
            assert!(actions(&g, x).is_empty());
            fund(&mut g, if c.id == 66337 { "CCC" } else { "CC" });
            act(&mut g, x);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        }
        68821 => {
            let d = CardDefinitionBuilder::new(CardId::new(), "Tapper")
                .card_types(vec![Artifact])
                .with_activated(
                    TotalCost::from_costs(vec![Cost::tap()]),
                    vec![Effect::gain_life(1)],
                )
                .build();
            let x = g.create_object_from_definition(&d, A, Zone::Battlefield);
            assert!(!actions(&g, x).is_empty());
            g.turn.active_player = B;
            assert!(actions(&g, x).is_empty());
            fund(&mut g, "C");
            act(&mut g, x);
            assert!(g.is_tapped(x));
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        }
        69391 => {
            use ironsmith::decision::{
                ActivationCostAbility, calculate_effective_activation_total_cost_for_ability,
            };
            let cost = TotalCost::from_costs(vec![
                Cost::mana(ManaCost::from_symbols(vec![Generic(2), Blue, Snow])),
                Cost::tap(),
            ]);
            let d = CardDefinitionBuilder::new(CardId::new(), "Snow")
                .card_types(vec![Creature])
                .power_toughness(PowerToughness::fixed(1, 1))
                .with_activated(cost.clone(), vec![Effect::gain_life(1)])
                .build();
            let x = g.create_object_from_definition(&d, A, Zone::Battlefield);
            let facts = ActivationCostAbility::at(&g, A, x, 0).unwrap();
            let adjusted = calculate_effective_activation_total_cost_for_ability(
                &g,
                A,
                x,
                &cost,
                &[],
                Some(&facts),
            );
            assert_eq!(
                adjusted.mana_cost().unwrap(),
                &ManaCost::from_symbols(vec![Blue, Snow])
            );
            assert_eq!(adjusted.costs().len(), 2);
        }
        49777 | 49778 => {
            let price = if c.id == 49777 {
                TotalCost::free()
            } else {
                TotalCost::mana(ManaCost::from_symbols(vec![Generic(1), Blue, Blue]))
            };
            let d = CardDefinitionBuilder::new(CardId::new(), "Equipped")
                .card_types(vec![Artifact])
                .with_activated(price, vec![Effect::gain_life(1)])
                .build();
            let x = g.create_object_from_definition(&d, A, Zone::Battlefield);
            assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
            if c.id == 49778 {
                fund(&mut g, "U");
                assert!(actions(&g, x).is_empty());
                fund(&mut g, "U");
            }
            act(&mut g, x);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.id {
        1326 => loyalty(c),
        76314 => life(c),
        2412 => paid(c),
        50779 => discard(c),
        70987 | 7656 | 75589 => currency(c),
        _ => match c.scenario.as_str() {
            "loyalty" => loyalty(c),
            "life" => life(c),
            "grave" => grave(c),
            "currency" => currency(c),
            "discard" => discard(c),
            "tap" => tap(c),
            "paid" => paid(c),
            "reduce" => reduce(c),
            "single" => single(c),
            "more" => more(c),
            k @ ("bfield" | "yard" | "hand") => zone(c, k),
            _ => unreachable!(),
        },
    }
}
