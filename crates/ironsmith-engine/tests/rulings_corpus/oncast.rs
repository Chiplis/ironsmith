//! Announce spells through the priority loop. Clone only after their triggers
//! reach the stack, so each branch starts with the same announced choices.
use super::myriad::fund;
use super::*;
use Target::{Object as O, Player as P};
use Zone::{Battlefield as BF, Graveyard as GY, Hand, Library};
use ironsmith::{
    ChooseSpec, ColorSet, DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol, ObjectFilter,
    ObjectKind, PlayerFilter, PriorityLoopState, PriorityResponse, StackEntry, StaticAbility, Step,
    Subtype, Supertype, Target, TriggerQueue,
    decision::{GameProgress, SelectFirstDecisionMaker as First},
    decisions::context::{BooleanContext, DecisionContext, TargetsContext},
    game_loop::{
        CastStage, apply_decision_context_with_dm as auto,
        apply_priority_response_with_dm as answer, put_triggers_on_stack_with_dm,
        resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
};
const PLUS: CounterType = CounterType::PlusOnePlusOne;
struct Pick(Vec<Target>, bool);
impl DecisionMaker for Pick {
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if !self.0.is_empty()
            && c.requirements.len() == self.0.len()
            && c.requirements
                .iter()
                .zip(&self.0)
                .all(|(r, t)| r.legal_targets.contains(t))
        {
            return std::mem::take(&mut self.0);
        }
        First.decide_targets(g, c)
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.1 && c.can_accept
    }
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn drain(g: &mut GameState, dm: &mut impl DecisionMaker) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, dm).unwrap();
}
fn real(n: &str) -> CardDefinition {
    super::subject(&json!({"route":n.to_lowercase().replace(' ',"-"),"faces":[n]})).remove(0)
}
fn body() -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(1, 7))
}
fn unit(g: &mut GameState, p: PlayerId) -> ObjectId {
    g.create_object_from_definition(&body().build(), p, Zone::Battlefield)
}
fn spell(e: Vec<Effect>) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Probe")
        .card_types(vec![CardType::Instant])
        .mana_cost(ManaCost::from_generic(0))
        .with_spell_effect(e)
        .build()
}
fn spec(t: Target, i: usize) -> ChooseSpec {
    ChooseSpec::target(match t {
        O(_) => ChooseSpec::Object(if i == 0 {
            ObjectFilter::creature()
        } else {
            ObjectFilter::creature().without_type(CardType::Land)
        }),
        P(_) => ChooseSpec::Player(PlayerFilter::Any),
    })
}
fn instruction(s: ChooseSpec) -> Effect {
    if matches!(s.base(), ChooseSpec::Player(_)) {
        Effect::gain_life_player(1, s)
    } else {
        Effect::tap(s)
    }
}
fn cast(g: &mut GameState, p: PlayerId, d: &CardDefinition, ts: Vec<Target>) -> ObjectId {
    let id = g.create_object_from_definition(d, p, Zone::Hand);
    g.turn.priority_player = Some(p);
    let a = ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id))
        .unwrap();
    let i = g.stack.len();
    let mut dm = Pick(ts.clone(), true);
    super::myriad::act(g, p, a, &mut dm).unwrap();
    drain(g, &mut dm);
    assert_eq!(g.stack[i].targets, ts);
    g.stack[i].object_id
}
fn cast_probe(g: &mut GameState, p: PlayerId, ts: Vec<Target>) -> ObjectId {
    let mut e: Vec<_> = ts
        .iter()
        .enumerate()
        .map(|(i, &t)| instruction(spec(t, i)))
        .collect();
    e.push(Effect::gain_life(2));
    cast(g, p, &spell(e), ts)
}
fn perform(g: &mut GameState, a: LegalAction, x: u32, kick: bool) {
    let mut q = TriggerQueue::new();
    let mut s = PriorityLoopState::new(g.players_in_game());
    let mut out = answer(
        g,
        &mut q,
        &mut s,
        &PriorityResponse::PriorityAction(a),
        &mut First,
    )
    .unwrap();
    for _ in 0..30 {
        if s.pending_activation.is_none()
            && s.pending_cast.is_none()
            && s.pending_method_selection.is_none()
        {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = out else {
            panic!("payment interrupted")
        };
        let response = if matches!(&ctx,DecisionContext::Number(n) if n.is_x_value) {
            Some(PriorityResponse::XValue(x))
        } else if s
            .pending_cast
            .as_ref()
            .is_some_and(|p| p.stage == CastStage::ChoosingOptionalCosts)
        {
            Some(PriorityResponse::OptionalCosts(if kick {
                vec![(0, 1)]
            } else {
                vec![]
            }))
        } else {
            None
        };
        out = if let Some(r) = response {
            answer(g, &mut q, &mut s, &r, &mut First)
        } else {
            auto(g, &mut q, &mut s, &ctx, &mut First)
        }
        .unwrap();
    }
    assert!(
        s.pending_activation.is_none()
            && s.pending_cast.is_none()
            && s.pending_method_selection.is_none()
    );
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn announce(g: &mut GameState, p: PlayerId, d: &CardDefinition, x: u32, kick: bool) -> ObjectId {
    let id = g.create_object_from_definition(d, p, Zone::Hand);
    let stable = g.object(id).unwrap().stable_id;
    g.turn.priority_player = Some(p);
    let action = ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
        .expect("payable spell");
    perform(g, action, x, kick);
    let id = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.object(id).unwrap().zone, Zone::Stack);
    id
}
fn cancel(g: &mut GameState, id: ObjectId) {
    let target = g
        .stack
        .iter()
        .find(|e| e.object_id == id)
        .unwrap()
        .target_id();
    let who = g.new_object_id();
    g.push_to_stack(StackEntry::ability(
        who,
        B,
        vec![Effect::counter(ChooseSpec::SpecificObject(target))],
    ));
    resolve(g);
    // The countered spell and its surviving on-cast trigger share a source.
    assert!(!g.stack.iter().any(|e| e.target_id() == target));
}
fn start(c: &Case) -> (GameState, ObjectId) {
    let mut g = game();
    for d in &c.faces {
        g.register_linked_face_definition(d);
    }
    let s = g.create_object_from_definition(&c.def, A, BF);
    (g, s)
}
fn cards(g: &mut GameState, p: PlayerId, z: Zone, n: usize) {
    let d = body().build();
    for _ in 0..n {
        g.create_object_from_definition(&d, p, z);
    }
}
fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&x| g.object(x).unwrap().kind == ObjectKind::Token)
        .collect()
}
fn check(g: &GameState, s: ObjectId, x: ObjectId, n: usize) {
    assert_eq!(g.stack.len(), n + 1);
    assert_eq!(g.stack[0].object_id, x);
    assert!(!g.stack[0].is_ability);
    for entry in &g.stack[1..] {
        assert!(entry.is_ability);
        assert_eq!(entry.object_id, s);
    }
}
fn own(c: &Case) {
    let mut g = game();
    for pip in c.def.card.mana_cost.as_ref().unwrap().pips() {
        let (kind, n) = match pip[0] {
            ManaSymbol::Generic(v) => (ManaSymbol::Colorless, u32::from(v)),
            ManaSymbol::X => continue,
            m => (m, 1),
        };
        g.player_mut(A).unwrap().mana_pool.add(kind, n);
    }
    let id = announce(&mut g, A, &c.def, 0, false);
    check(&g, id, id, 0);
    let key = g.object(id).unwrap().stable_id;
    resolve(&mut g);
    drain(&mut g, &mut First);
    let s = g.find_object_by_stable_id(key).unwrap();
    assert!(g.battlefield.contains(&s));
    for _ in 0..g.stack.len() {
        resolve(&mut g);
    }
    if c.id == 25576 {
        unit(&mut g, B);
    }
    let mut b = body().mana_cost(ManaCost::new());
    b = match c.id {
        17204 => b.subtypes(vec![Subtype::Zombie]),
        18683 | 25576 => b.color_indicator(ColorSet::BLUE),
        29783 => b.infect(),
        54096 => b.subtypes(vec![Subtype::Cat, Subtype::Dog]),
        66665 => b.supertypes(vec![Supertype::Legendary]),
        76038 => b.subtypes(vec![Subtype::Knight]),
        _ => b,
    };
    let x = cast(&mut g, A, &b.build(), vec![]);
    check(&g, s, x, if c.id == 54096 { 2 } else { 1 });
}
fn targeted(c: &Case) {
    let (mut g, s) = start(c);
    let p = if matches!(
        c.id,
        1817 | 7779 | 9246 | 36871 | 38550 | 42506 | 44154 | 46611 | 52315 | 65570 | 66022
    ) {
        B
    } else {
        A
    };
    let mut x = s;
    if matches!(c.id, 38550 | 25263 | 25268 | 25918) {
        x = unit(&mut g, A);
    }
    let mut ts = vec![O(x), O(x)];
    let mut other = None;
    match c.id {
        36871 => {
            let y = g.create_object_from_definition(
                &body().subtypes(vec![Subtype::Spirit]).build(),
                A,
                BF,
            );
            other = Some(y);
            ts[1] = O(y);
        }
        38384 | 38385 | 25918 => {
            let y = unit(&mut g, B);
            other = Some(y);
            ts = if c.id == 38384 {
                vec![O(s), O(y)]
            } else if c.id == 38385 {
                let z = unit(&mut g, B);
                vec![O(y), O(z)]
            } else {
                vec![O(x)]
            };
        }
        38550 => ts[1] = P(A),
        25263 | 25268 | 52315 | 2122 => ts.truncate(1),
        _ => {}
    }
    cards(&mut g, A, Library, 3);
    let id = if c.id == 52315 {
        g.turn.active_player = B;
        let pool = &mut g.player_mut(B).unwrap().mana_pool;
        pool.add(ManaSymbol::White, 1);
        pool.add(ManaSymbol::Colorless, 1);
        cast(&mut g, p, &real("Pacifism"), ts)
    } else {
        cast_probe(&mut g, p, ts)
    };
    let count = if matches!(c.id, 36871 | 38384) { 2 } else { 1 };
    check(&g, s, id, count);
    let before = g.current_power(s);
    for remove in [false, true] {
        let mut h = g.clone();
        if remove {
            cancel(&mut h, id);
        }
        let guest = if c.id == 2122 {
            Some(unit(&mut h, A))
        } else {
            None
        };
        for _ in 0..count {
            resolve(&mut h);
        }
        match c.id {
            1817 | 9246 | 46611 | 66022 | 52315 => assert_eq!(h.player(A).unwrap().hand.len(), 1),
            2122 => {
                let y = guest.unwrap();
                assert_eq!(h.current_power(y), Some(2));
                assert!(h.object_has_ability(y, &StaticAbility::trample()));
                let late = unit(&mut h, A);
                assert_eq!(h.current_power(late), Some(1));
                assert!(!h.object_has_ability(late, &StaticAbility::trample()));
            }
            7779 | 38550 => assert_eq!(h.player(B).unwrap().life, 18),
            25263 | 25268 => {
                let made = tokens(&h);
                assert_eq!(made.len(), 1);
                drain(&mut h, &mut First);
                assert_eq!(h.stack.len(), 1 + usize::from(!remove));
                assert_eq!(h.stack.last().unwrap().targets, vec![O(made[0])]);
                resolve(&mut h);
                assert!(h.is_tapped(made[0]));
                assert!(!h.is_tapped(x));
            }
            25918 => {
                let y = other.unwrap();
                assert_eq!(h.damage_on(s), 1);
                assert_eq!(h.damage_on(y), before.unwrap() as u32);
            }
            27952 => assert_eq!(tokens(&h).len(), 1),
            30749 | 30753 | 30757 | 30761 | 30781 => {
                assert_eq!(h.current_power(s), before.map(|v| v + 1))
            }
            36871 => assert!(h.is_phased_out(s) && h.is_phased_out(other.unwrap())),
            38384 => assert_eq!(h.counter_count(s, PLUS), 1),
            38385 => {
                // The last ability has a single optional damage recipient.
                let [O(recipient)] = g.stack[1].targets.as_slice() else {
                    panic!("missing damage recipient")
                };
                assert_eq!(h.damage_on(*recipient), before.unwrap() as u32);
            }
            42506 => assert_eq!(h.player(A).unwrap().hand.len(), 1),
            44154 => {
                assert!(!h.battlefield.contains(&s));
                assert_eq!(tokens(&h).len(), before.unwrap() as usize);
            }
            65570 => assert_eq!(h.player(B).unwrap().life, 17),
            _ => unreachable!(),
        }
        assert_eq!(h.stack.len(), usize::from(!remove));
        if !remove {
            assert_eq!(h.stack[0].object_id, id);
        }
    }
}
fn independent(c: &Case) {
    let mut g = game();
    let mut foe = None;
    let mut below = None;
    let mut first = None;
    let cost = match c.id {
        6070 => {
            foe = Some(unit(&mut g, B));
            "6u"
        }
        16409 | 16410 => {
            let z = g.create_object_from_definition(&c.def, A, GY);
            first = Some(g.object(z).unwrap().stable_id);
            if c.id == 16410 {
                let mut h = g.clone();
                let id = h.create_object_from_definition(&c.def, A, Hand);
                h.move_object_by_effect(id, BF).unwrap();
                drain(&mut h, &mut First);
                assert!(h.stack.is_empty());
                assert_eq!(h.player(A).unwrap().graveyard.len(), 1);
            }
            "bbbbb"
        }
        16593 => {
            foe = Some(unit(&mut g, B));
            cards(&mut g, A, Library, 3);
            cards(&mut g, B, Library, 3);
            "4uu"
        }
        16897 => {
            foe = Some(g.create_object_from_definition(
                &body().color_indicator(ColorSet::GREEN).build(),
                B,
                BF,
            ));
            "7"
        }
        20603 => "96",
        27445 => {
            unit(&mut g, A);
            unit(&mut g, B);
            "2brg"
        }
        30020 => {
            cards(&mut g, A, GY, 1);
            g.create_object_from_definition(
                &body()
                    .color_indicator(ColorSet::GREEN)
                    .mana_cost(ManaCost::from_generic(1))
                    .build(),
                A,
                Library,
            );
            "5gg"
        }
        30701 => {
            cards(&mut g, A, Hand, 1);
            cards(&mut g, A, Library, 3);
            "9"
        }
        31003 => {
            let x = unit(&mut g, B);
            g.tap(x);
            foe = Some(x);
            "6r"
        }
        31438 => {
            let x = cast(&mut g, B, &spell(vec![Effect::gain_life(1)]), vec![]);
            below = Some(x);
            "2u"
        }
        37508 => {
            for p in [A, B] {
                cards(&mut g, p, Hand, 2);
            }
            cards(&mut g, A, Library, 4);
            "9"
        }
        44059 => {
            g.player_mut(B).unwrap().poison_counters = 3;
            let x = unit(&mut g, B);
            g.add_counters(x, PLUS, 3).unwrap();
            foe = Some(x);
            "2b"
        }
        46630 => {
            cards(&mut g, A, Library, 2);
            "2bg"
        }
        61142 => {
            foe = Some(g.create_object_from_definition(&real("Island"), B, BF));
            g.create_object_from_definition(&real("Forest"), A, Library);
            "5g"
        }
        67787 => {
            foe = Some(g.create_object_from_definition(&real("Sol Ring"), B, BF));
            "2g"
        }
        70418 => {
            unit(&mut g, A);
            unit(&mut g, B);
            "8"
        }
        70880 => {
            unit(&mut g, A);
            unit(&mut g, B);
            "91"
        }
        70885 => {
            cards(&mut g, B, Library, 7);
            "91"
        }
        76144 => "2rg",
        76159 => {
            cards(&mut g, B, Hand, 1);
            "gggg"
        }
        _ => unreachable!(),
    };
    fund(&mut g, cost);
    let id = announce(
        &mut g,
        A,
        &c.def,
        match c.id {
            27445 => 1,
            46630 => 2,
            _ => 0,
        },
        matches!(c.id, 61142 | 16593),
    );
    let n = if c.id == 61142 { 2 } else { 1 };
    let offset = usize::from(below.is_some());
    assert_eq!(g.stack.len(), offset + 1 + n);
    assert_eq!(g.stack[offset].object_id, id);
    for t in &g.stack[offset + 1..] {
        assert_eq!(t.object_id, id);
        assert!(t.is_ability);
    }
    for remove in [false, true] {
        let mut h = g.clone();
        if remove {
            if c.id == 20603 {
                let temp = h.new_object_id();
                h.push_to_stack(StackEntry::ability(
                    temp,
                    B,
                    vec![Effect::move_to_zone(
                        ChooseSpec::SpecificObject(id),
                        Zone::Exile,
                        false,
                    )],
                ));
                resolve(&mut h);
                assert_eq!(h.stack.len(), 1);
            } else {
                cancel(&mut h, id);
            }
        }
        for _ in 0..n {
            resolve(&mut h);
        }
        assert_eq!(h.stack.len(), usize::from(!remove));
        if !remove {
            assert_eq!(h.stack[0].object_id, id);
        }
        match c.id {
            6070 => {
                let made = tokens(&h);
                assert_eq!(made.len(), 1);
                assert_eq!(h.current_power(made[0]), Some(1));
                assert!(h.current_has_subtype(made[0], Subtype::Eldrazi));
            }
            16409 | 16410 => {
                assert!(
                    h.battlefield
                        .contains(&h.find_object_by_stable_id(first.unwrap()).unwrap())
                );
                assert_eq!(h.battlefield.len(), 1 + usize::from(remove));
            }
            16593 => {
                assert!(!h.battlefield.contains(&foe.unwrap()));
                let p = g.stack[offset + 1]
                    .targets
                    .iter()
                    .find_map(|t| match t {
                        P(p) => Some(*p),
                        _ => None,
                    })
                    .expect("kicked draw mode target");
                assert_eq!(h.player(p).unwrap().library.len(), 1);
                assert_eq!(h.player(p).unwrap().hand.len(), 1 + usize::from(p == B));
            }
            16897 | 67787 => {
                assert!(!h.battlefield.contains(&foe.unwrap()));
                assert_eq!(h.exile.len(), 1);
            }
            20603 => assert_eq!(h.turn_store.extra_turns, vec![A]),
            27445 => assert!(h.battlefield.is_empty()),
            30020 => assert_eq!(h.battlefield.len(), 1),
            30701 => {
                assert_eq!(h.player(A).unwrap().hand.len(), 3);
                assert_eq!(h.exile.len(), 1);
            }
            31003 => {
                let x = foe.unwrap();
                assert_eq!(h.current_controller(x), Some(A));
                assert!(!h.is_tapped(x));
                assert!(h.object_has_ability(x, &StaticAbility::trample()));
            }
            31438 => assert_eq!(h.player(B).unwrap().graveyard.len(), 1),
            37508 => {
                assert_eq!(h.battlefield.len(), 4);
                assert!(h.battlefield.iter().all(|&x| h.is_face_down(x)));
                assert_eq!(h.player(A).unwrap().hand.len(), 4);
            }
            44059 => match g.stack[offset + 1].targets.as_slice() {
                [P(who)] => assert_eq!(h.player(*who).unwrap().poison_counters, 0),
                [O(y)] => {
                    assert_eq!(*y, foe.unwrap());
                    assert_eq!(h.counter_count(*y, PLUS), 0);
                }
                _ => panic!("expected one chosen counter recipient"),
            },
            46630 => {
                assert_eq!(h.player(A).unwrap().library.len(), 0);
                assert_eq!(
                    h.player(A).unwrap().graveyard.len(),
                    2 + usize::from(remove)
                );
            }
            61142 => {
                assert_eq!(h.exile.len(), 1);
                assert_eq!(h.battlefield.len(), 1);
                assert_eq!(h.current_name(h.battlefield[0]).as_deref(), Some("Forest"));
            }
            70418 => {
                assert_eq!(h.battlefield.len(), 2);
                for &x in &h.battlefield {
                    assert!(h.is_tapped(x));
                    assert_eq!(h.counter_count(x, CounterType::Stun), 1);
                }
            }
            70880 => {
                assert_eq!(h.exile.len(), 2);
                assert!(h.battlefield.is_empty());
            }
            70885 => {
                assert_eq!(h.exile.len(), 4);
                assert_eq!(h.player(B).unwrap().library.len(), 3);
            }
            76144 => assert_eq!(tokens(&h).len(), 2),
            76159 => {
                assert_eq!(h.battlefield.len(), 1);
                assert_eq!(h.current_controller(h.battlefield[0]), Some(B));
            }
            _ => unreachable!(),
        }
    }
}
fn free_counter(c: &Case) {
    let (mut g, s) = start(c);
    let d = real("Aetherflux Reservoir");
    let w = g.create_object_from_definition(&d, B, BF);
    let x = cast(&mut g, B, &spell(vec![Effect::gain_life(4)]), vec![]);
    assert_eq!(g.stack.len(), 3);
    assert_eq!(g.stack[0].object_id, x);
    for source in [s, w] {
        assert!(
            g.stack
                .iter()
                .any(|e| e.is_ability && e.object_id == source)
        );
    }
    resolve(&mut g);
    resolve(&mut g);
    assert!(g.stack.is_empty());
    assert_eq!(g.player(B).unwrap().life, 21);
    assert_eq!(g.player(B).unwrap().graveyard.len(), 1);
    assert_eq!(g.turn_store.turn_history.total_spells_cast_this_turn(), 1);
}
fn watch(c: &Case) {
    let (mut g, s) = start(c);
    if c.id == 43888 {
        cards(&mut g, A, Library, 1);
        let y = unit(&mut g, B);
        let id = cast_probe(&mut g, A, vec![O(y)]);
        check(&g, s, id, 0);
        let mut h = g.clone();
        cancel(&mut h, id);
        drain(&mut h, &mut First);
        assert_eq!(h.stack.len(), 1);
        assert_eq!(h.stack[0].object_id, s);
        resolve(&mut h);
        assert_eq!(h.player(A).unwrap().hand.len(), 1);
        g.move_object_by_effect(y, GY).unwrap();
        resolve(&mut g);
        drain(&mut g, &mut First);
        assert!(g.stack.is_empty());
        assert_eq!(g.player(A).unwrap().life, 20);
        assert!(g.player(A).unwrap().hand.is_empty());
        return;
    }
    if c.id == 45291 {
        for spell_cast in [false, true] {
            let mut h = g.clone();
            if spell_cast {
                let x = cast(&mut h, A, &spell(vec![Effect::gain_life(1)]), vec![]);
                cancel(&mut h, x);
            }
            h.turn.phase = Phase::Ending;
            h.turn.step = Some(Step::End);
            let mut q = TriggerQueue::new();
            ironsmith::generate_and_queue_step_triggers(&mut h, &mut q);
            assert_eq!(
                q.entries.iter().filter(|e| e.source == s).count(),
                usize::from(!spell_cast)
            );
        }
        return;
    }
    let p = if matches!(c.id, 865 | 30902 | 39939 | 39996 | 75659) {
        B
    } else {
        A
    };
    let d = match c.id {
        865 => {
            g.turn.active_player = B;
            body().mana_cost(ManaCost::new()).build()
        }
        2455 => {
            fund(&mut g, "1");
            body().mana_cost(ManaCost::from_generic(1)).build()
        }
        17032 => {
            fund(&mut g, "2");
            CardDefinitionBuilder::new(CardId::new(), "Cog")
                .card_types(vec![CardType::Artifact])
                .mana_cost(ManaCost::new())
                .build()
        }
        22222 => {
            cards(&mut g, A, GY, 1);
            spell(vec![Effect::gain_life(1)])
        }
        39996 => {
            cards(&mut g, A, Library, 1);
            spell(vec![Effect::gain_life(1)])
        }
        50977 | 75659 | 76160 => {
            let ms = match c.id {
                50977 => vec![ManaSymbol::Red, ManaSymbol::Green],
                75659 => vec![ManaSymbol::Blue],
                _ => vec![ManaSymbol::Green],
            };
            for &m in &ms {
                g.player_mut(p).unwrap().mana_pool.add(m, 1);
            }
            CardDefinitionBuilder::new(CardId::new(), "Colored")
                .card_types(vec![CardType::Instant])
                .mana_cost(ManaCost::from_symbols(ms))
                .with_spell_effect(vec![Effect::gain_life(4)])
                .build()
        }
        51420 => {
            fund(&mut g, "5");
            body().mana_cost(ManaCost::from_generic(5)).build()
        }
        _ => spell(vec![Effect::gain_life(1)]),
    };
    let x = cast(&mut g, p, &d, vec![]);
    let n = if c.id == 43372 { 2 } else { 1 };
    check(&g, s, x, n);
    if c.id == 2455 {
        assert_eq!(g.counter_count(s, PLUS), 0);
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    }
    if c.id == 22222 {
        assert_eq!(
            g.stack[1].targets,
            vec![O(g.player(A).unwrap().graveyard[0])]
        );
    }
    if c.id == 39939 {
        let second = cast(&mut g, B, &d, vec![]);
        assert_eq!(g.stack.len(), 4);
        assert_eq!(g.stack[2].object_id, second);
        for _ in 0..2 {
            resolve(&mut g);
            assert!(!g.battlefield.contains(&s));
        }
        assert!(g.stack.is_empty());
        assert_eq!(g.player(B).unwrap().graveyard.len(), 2);
        assert_eq!(g.player(B).unwrap().life, 20);
        return;
    }
    for remove in [false, true] {
        let mut h = g.clone();
        if remove {
            cancel(&mut h, x);
        }
        for _ in 0..n {
            resolve(&mut h);
        }
        assert_eq!(h.stack.len(), usize::from(!remove));
        if !remove {
            assert_eq!(h.stack[0].object_id, x);
        }
        match c.id {
            865 => assert_eq!(h.player(B).unwrap().life, 19),
            2455 | 75659 => assert_eq!(h.counter_count(s, PLUS), 1),
            17032 => {
                let made = tokens(&h);
                assert_eq!(made.len(), 1);
                assert_eq!(h.current_power(made[0]), Some(1));
            }
            22222 => assert_eq!(h.player(A).unwrap().hand.len(), 1),
            27997 => {
                if !remove {
                    resolve(&mut h);
                }
                assert_eq!(h.exile.len(), usize::from(!remove));
                assert_eq!(h.player(A).unwrap().graveyard.len(), usize::from(remove));
            }
            30902 => {
                assert!(h.current_is_creature(s));
                assert_eq!(h.current_power(s), Some(4));
            }
            32414 => assert!(!h.battlefield.contains(&s)),
            39996 => {
                assert_eq!(h.battlefield.len(), 2);
                assert!(h.player(A).unwrap().library.is_empty());
            }
            43372 => {
                assert_eq!(tokens(&h).len(), 1);
                assert_eq!(h.current_power(s), Some(3));
            }
            50977 => match g.stack[1].targets[0] {
                P(who) => assert_eq!(h.player(who).unwrap().life, 18),
                O(y) => assert_eq!(h.damage_on(y), 2),
            },
            51420 => assert_eq!(tokens(&h).len(), 1),
            76160 => assert_eq!(h.player(A).unwrap().life, 21),
            _ => unreachable!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "self" => own(c),
        "targets" => targeted(c),
        "independent" => independent(c),
        "counter" => free_counter(c),
        "watch" => watch(c),
        _ => unreachable!(),
    }
}
