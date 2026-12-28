//! Check each boundary separately from later actions during the step.
use super::*;
use ironsmith::{
    CastingMethod, ChooseSpec, DecisionMaker, Effect, EffectContext, EffectExecutor, LegalAction,
    ManaSymbol, PriorityLoopState, PriorityResponse, StackEntry, Step, Subtype, TriggerQueue,
    TurnAction, TurnRunner, TurnRunnerState, compute_legal_actions,
    decision::{GameProgress, SelectFirstDecisionMaker as First},
    decisions::context::BooleanContext,
    effects::GainLifeEffect,
    game_loop::{
        CastStage, apply_decision_context_with_dm, apply_priority_response_with_dm,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
};
struct Pay(bool);
impl DecisionMaker for Pay {
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        self.0
    }
}
fn resolve(g: &mut GameState, pay: bool) {
    resolve_stack_entry_with(g, &mut Pay(pay))
        .unwrap()
        .expect_complete();
}
fn stack(g: &mut GameState, q: &mut TriggerQueue) {
    put_triggers_on_stack_with_dm(g, q, &mut First).unwrap();
}
fn drain(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn boundary(g: &mut GameState, id: ObjectId, end: bool) -> TriggerQueue {
    if end {
        g.turn.phase = Phase::Ending;
        g.turn.step = Some(Step::End);
    } else {
        g.turn.phase = Phase::Beginning;
        g.turn.step = Some(Step::Upkeep);
        g.mark_upkeep_began(A);
    }
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q.entries.retain(|e| e.source == id);
    q
}
fn one(g: &mut GameState, id: ObjectId, end: bool) {
    let mut q = boundary(g, id, end);
    if g.object(id).unwrap().name == "Illusionary Presence" {
        assert_eq!(q.entries.len(), 2, "also grants landwalk");
        q.entries.retain(|e| {
            e.ability
                .effects
                .flattened_default_effects()
                .iter()
                .any(|effect| {
                    effect
                        .downcast_ref::<ironsmith::effects::CumulativeUpkeepEffect>()
                        .is_some()
                })
        });
    }
    assert_eq!(q.entries.len(), 1);
    stack(g, &mut q);
    assert_eq!(g.stack.len(), 1);
}
fn gain(g: &mut GameState, id: ObjectId, n: i32) {
    let out = GainLifeEffect::you(n)
        .execute(g, &mut EffectContext::new_default(id, A))
        .unwrap();
    for e in out.events {
        g.queue_trigger_event(e.provenance(), e);
    }
    drain(g);
}
fn destroy(g: &mut GameState, id: ObjectId) {
    let source = g.new_object_id();
    g.push_to_stack(StackEntry::ability(
        source,
        A,
        vec![Effect::destroy(ChooseSpec::SpecificObject(id))],
    ));
    resolve(g, true);
    assert!(!g.battlefield.contains(&id));
}
fn fund(g: &mut GameState, price: &str) {
    for part in price.split('}').filter(|s| !s.is_empty()) {
        let (symbol, n) = match &part[1..] {
            "W" => (ManaSymbol::White, 1),
            "U" => (ManaSymbol::Blue, 1),
            "B" => (ManaSymbol::Black, 1),
            "R" => (ManaSymbol::Red, 1),
            "G" => (ManaSymbol::Green, 1),
            "X" => continue,
            n => (ManaSymbol::Colorless, n.parse().unwrap()),
        };
        g.player_mut(A).unwrap().mana_pool.add(symbol, n);
    }
}
fn alternate(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    compute_legal_actions(g, A).unwrap().into_iter().find(|a| {
        matches!(a,LegalAction::CastSpell{
        spell_id,casting_method:CastingMethod::Alternative(_),..} if *spell_id==id)
    })
}

fn announce(g: &mut GameState, a: LegalAction) {
    let method = match &a {
        LegalAction::CastSpell { casting_method, .. } => Some(casting_method.clone()),
        _ => None,
    };
    let mut q = TriggerQueue::new();
    let mut state = PriorityLoopState::new(g.players_in_game());
    let dm = &mut First;
    let mut progress = apply_priority_response_with_dm(
        g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(a),
        dm,
    )
    .unwrap();
    for _ in 0..28 {
        if state.pending_method_selection.is_none()
            && state.pending_activation.is_none()
            && state.pending_cast.is_none()
        {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = progress else {
            panic!("interrupted alternative price")
        };
        progress = if let Some(options) = &state.pending_method_selection {
            let index = options
                .available_methods
                .iter()
                .position(|opt| Some(&opt.method) == method.as_ref())
                .unwrap();
            apply_priority_response_with_dm(
                g,
                &mut q,
                &mut state,
                &PriorityResponse::CastingMethodChoice(index),
                dm,
            )
        } else if state
            .pending_cast
            .as_ref()
            .is_some_and(|p| p.stage == CastStage::ChoosingOptionalCosts)
        {
            let choice = vec![];
            apply_priority_response_with_dm(
                g,
                &mut q,
                &mut state,
                &PriorityResponse::OptionalCosts(choice),
                dm,
            )
        } else {
            apply_decision_context_with_dm(g, &mut q, &mut state, &ctx, dm)
        }
        .unwrap();
    }
    assert!(
        state.pending_method_selection.is_none()
            && state.pending_activation.is_none()
            && state.pending_cast.is_none()
    );
    assert_eq!(g.stack.len(), 1);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
}

// Resolve pending triggers at their own priority windows. Otherwise entry
// triggers join the delayed trigger and the original's blitz draw can be
// mistaken for a draw caused by the copy.

fn blitz(c: &Case, cost: &str) {
    let mut g = game();
    let hand = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let stable = g.object(hand).unwrap().stable_id;
    fund(&mut g, cost);
    let a = alternate(&g, hand).unwrap();
    announce(&mut g, a);
    resolve(&mut g, true);
    let id = g.find_object_by_stable_id(stable).unwrap();
    assert!(g.battlefield.contains(&id));
    drain(&mut g);
    let d = CardDefinitionBuilder::new(CardId::new(), "Draw marker")
        .card_types(vec![CardType::Land])
        .build();
    g.create_object_from_definition(&d, A, Zone::Library);
    let mut exile = g.clone();
    exile.move_object_by_effect(id, Zone::Exile).unwrap();
    assert!(!drain(&mut exile).entries.iter().any(|e| e.source == id));
    destroy(&mut g, id);
    let mut q = drain(&mut g);
    q.entries.retain(|e| e.source == id);
    assert!(!q.entries.is_empty());
    stack(&mut g, &mut q);
    while !g.stack.is_empty() {
        resolve(&mut g, false);
    }
    assert_eq!(g.player(A).unwrap().hand.len(), 1);
}

fn payment(c: &Case, kind: &str, cost: &str) {
    let mut base = game();
    let src = base.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let echo = kind == "echo";
    let n = if echo { 1 } else { 2 };
    if !echo {
        base.add_counters(src, CounterType::Age, 1).unwrap();
    }
    if echo {
        let mut transferred = game();
        let id = transferred.create_object_from_definition(&c.def, B, Zone::Battlefield);
        transferred.mark_upkeep_began(A);
        transferred.set_current_controller(id, A).unwrap();
        one(&mut transferred, id, false);
    }
    for pay in [false, true] {
        let mut g = base.clone();
        if cost.starts_with('{') {
            for _ in 0..n {
                fund(&mut g, cost);
            }
        }
        if cost == "discard" {
            g.create_object_from_definition(&c.def, A, Zone::Hand);
        }
        if cost == "action" {
            let land = CardDefinitionBuilder::new(CardId::new(), "Land")
                .card_types(vec![CardType::Land])
                .build();
            for _ in 0..2 {
                g.create_object_from_definition(&land, A, Zone::Battlefield);
                g.create_object_from_definition(&land, A, Zone::Hand);
                g.create_object_from_definition(&c.def, B, Zone::Battlefield);
            }
        }
        let before = g.player(A).unwrap().mana_pool.total();
        one(&mut g, src, false);
        resolve(&mut g, pay);
        assert_eq!(g.battlefield.contains(&src), pay);
        if cost == "discard" {
            assert_eq!(
                g.player(A).unwrap().hand.len(),
                usize::from(!pay),
                "echo must discard a card"
            );
        }
        if !pay {
            assert!(
                g.player(A)
                    .unwrap()
                    .graveyard
                    .iter()
                    .any(|&x| g.object(x).unwrap().name.as_str() == c.def.card.name.as_str())
            );
        }
        if cost.starts_with('{') {
            assert_eq!(
                g.player(A).unwrap().mana_pool.total(),
                if pay { 0 } else { before }
            );
        }
        if cost == "life" {
            assert_eq!(g.player(A).unwrap().life, if pay { 18 } else { 20 });
        }
        if pay {
            if echo {
                assert!(boundary(&mut g, src, false).entries.is_empty());
            } else {
                assert_eq!(g.counter_count(src, CounterType::Age), 2);
            }
        }
    }
    if cost.starts_with('{') || cost == "discard" {
        if !echo {
            fund(&mut base, cost);
        }
        let before = base.player(A).unwrap().mana_pool.total();
        one(&mut base, src, false);
        resolve(&mut base, true);
        assert!(!base.battlefield.contains(&src));
        assert_eq!(base.player(A).unwrap().mana_pool.total(), before);
    }
}
fn optional(c: &Case) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    if c.name == "Vebulid" {
        // Direct creation bypasses its enters-with replacement.
        g.add_counters(id, CounterType::PlusOnePlusOne, 1).unwrap();
    }
    let recipient = if c.id == 61997 {
        creature(&mut g, "Host", 2, 3)
    } else {
        id
    };
    let count = |g: &GameState| {
        g.object(recipient)
            .unwrap()
            .counters
            .counts()
            .values()
            .sum::<u32>()
    };
    let initial = count(&g);
    if c.scenario == "storage" {
        g.untap(id);
        assert!(boundary(&mut g, id, false).entries.is_empty());
        g.tap(id);
        one(&mut g, id, false);
        let mut changed = g.clone();
        changed.untap(id);
        resolve(&mut changed, true);
        assert_eq!(count(&changed), initial);
        resolve(&mut g, true);
        assert_eq!(count(&g), initial + 1);
    } else {
        let mut q = boundary(&mut g, id, false);
        assert_eq!(q.entries.len(), if c.id == 60299 { 2 } else { 1 });
        // Smokestack also triggers a sacrifice for the active player.
        stack(&mut g, &mut q);
        let mut declined = g.clone();
        while !declined.stack.is_empty() {
            resolve(&mut declined, false);
        }
        assert_eq!(count(&declined), initial);
        assert!(drain(&mut declined).entries.is_empty());
        while !g.stack.is_empty() && count(&g) == initial {
            resolve(&mut g, true);
        }
        assert_eq!(count(&g), initial + 1);
    }
}
fn inspired(c: &Case, cost: Option<&str>) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let host = creature(&mut g, "Buddy", 2, 2);
    let d = CardDefinitionBuilder::new(CardId::new(), "Marker")
        .card_types(vec![CardType::Land])
        .build();
    for zone in [Zone::Library, Zone::Hand] {
        g.create_object_from_definition(&d, B, zone);
    }
    g.create_object_from_definition(&d, A, Zone::Library);
    g.tap(id);
    assert!(drain(&mut g).entries.is_empty());
    g.push_to_stack(StackEntry::ability(
        host,
        A,
        vec![Effect::untap(ChooseSpec::SpecificObject(id))],
    ));
    resolve(&mut g, true);
    let mut q = drain(&mut g);
    assert_eq!(q.entries.len(), 1);
    stack(&mut g, &mut q);
    g.move_object_by_effect(id, Zone::Exile).unwrap();
    if let Some(price) = cost {
        fund(&mut g, price);
        let mut declined = g.clone();
        resolve(&mut declined, false);
        assert_eq!(declined.battlefield.len(), 1);
        assert_eq!(
            declined.player(A).unwrap().mana_pool.total(),
            g.player(A).unwrap().mana_pool.total()
        );
        resolve(&mut g, true);
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        assert_eq!(g.battlefield.len(), if c.id == 27807 { 3 } else { 2 });
    } else {
        resolve(&mut g, true);
        match c.id {
            47179 => assert_eq!(g.player(A).unwrap().life, 22),
            47730 | 61522 => assert_eq!(g.player(A).unwrap().hand.len(), 1),
            57824 => assert_eq!(
                (g.player(A).unwrap().life, g.player(B).unwrap().life),
                (21, 19)
            ),
            59458 => assert_eq!(g.player(B).unwrap().graveyard.len(), 2),
            _ => unreachable!(),
        }
    }
}
fn day(c: &Case) {
    let mut g = game();
    for face in &c.faces {
        g.register_linked_face_definition(face);
    }
    // Stage both faces before applying the first designation, bypassing the
    // sequential as-enters check of two separate create_object calls.
    let night = creature(&mut g, "Second face", 2, 2);
    let day = creature(&mut g, "First face", 2, 2);
    g.object_mut(night)
        .unwrap()
        .apply_definition_face(&c.faces[1]);
    let mut alone = g.clone();
    alone.try_apply_day_nightbound_transformations().unwrap();
    assert!(alone.is_night());
    g.object_mut(day)
        .unwrap()
        .apply_definition_face(&c.faces[0]);
    assert!(!g.has_day_night());
    g.try_apply_day_nightbound_transformations().unwrap();
    assert!(g.is_daytime());
    for id in [night, day] {
        assert_eq!(
            g.current_name(id).as_deref(),
            Some(c.faces[0].card.name.as_str())
        );
    }
}
fn checks(c: &Case) {
    let mut g = game();
    let id = g.create_object_from_definition(
        &c.def,
        A,
        if matches!(c.id, 59294 | 62093) {
            Zone::Graveyard
        } else {
            Zone::Battlefield
        },
    );
    let end = !matches!(
        c.id,
        12382 | 29816 | 30521 | 38976 | 40959 | 43679 | 53665 | 36346 | 51193 | 59859
    );
    match c.scenario.as_str() {
        "death" => {
            let victim = creature(&mut g, "First", 1, 2);
            let late = creature(&mut g, "Second", 1, 2);
            let mut miss = g.clone();
            assert!(boundary(&mut miss, id, true).entries.is_empty());
            destroy(&mut miss, victim);
            assert!(!drain(&mut miss).entries.iter().any(|e| e.source == id));
            destroy(&mut g, victim);
            destroy(&mut g, late);
            drain(&mut g);
            assert_eq!(boundary(&mut g, id, true).entries.len(), 1);
        }
        "monarch" => {
            let p = if c.id == 51193 { B } else { A };
            g.set_monarch(Some(if p == A { B } else { A })).unwrap();
            assert!(boundary(&mut g, id, end).entries.is_empty());
            g.set_monarch(Some(p)).unwrap();
            assert_eq!(boundary(&mut g, id, end).entries.len(), 1);
        }
        "power" => {
            let min = if matches!(c.id, 12382 | 25454 | 31836) {
                4
            } else {
                5
            };
            if c.id == 31836 {
                g.set_class_level(id, 3);
            }
            let body = creature(&mut g, "Giant", min - 1, 6);
            assert!(boundary(&mut g.clone(), id, end).entries.is_empty());
            g.add_counters(body, CounterType::PlusOnePlusOne, 1)
                .unwrap();
            if c.id == 31836 {
                creature(&mut g, "Another", min, 6);
            }
            g.create_object_from_definition(&c.def, A, Zone::Library);
            one(&mut g, id, end);
            if min == 5 {
                let mut invalid = g.clone();
                invalid.move_object_by_effect(body, Zone::Exile).unwrap();
                resolve(&mut invalid, true);
                resolve(&mut g, true);
                let result = |g: &GameState| match c.id {
                    18764 => g.player(A).unwrap().hand.len() as i32,
                    22225 => 40 - g.player(A).unwrap().life - g.player(B).unwrap().life,
                    64181 => g.player(A).unwrap().life - 20,
                    _ => unreachable!(),
                };
                assert_eq!(result(&invalid), 0);
                assert!(result(&g) > 0);
            }
        }
        key if key.starts_with("gain:") => {
            let n = key[5..].parse::<i32>().unwrap();
            if n > 1 {
                gain(&mut g, id, n - 1);
            }
            let mut late = g.clone();
            assert!(boundary(&mut late, id, true).entries.is_empty());
            gain(&mut late, id, 1);
            assert!(late.stack.is_empty());
            gain(&mut g, id, 1);
            assert_eq!(boundary(&mut g, id, true).entries.len(), 1);
        }
        _ => unreachable!(),
    }
}
fn material(c: &Case, g: &mut GameState, valid: bool) {
    let (n, ty, subtype, zone) = match c.id {
        6389 => (3, CardType::Creature, None, Zone::Battlefield),
        29816 => (3, CardType::Creature, None, Zone::Battlefield),
        30521 => (20, CardType::Artifact, None, Zone::Battlefield),
        38976 => (
            4,
            CardType::Creature,
            Some(Subtype::Demon),
            Zone::Battlefield,
        ),
        40959 => (9, CardType::Land, None, Zone::Battlefield),
        43679 => (20, CardType::Creature, None, Zone::Graveyard),
        53665 => (
            10,
            CardType::Artifact,
            Some(Subtype::Treasure),
            Zone::Battlefield,
        ),
        9971 | 9972 => (1, CardType::Creature, None, Zone::Hand),
        9981 | 9982 => (3, CardType::Artifact, None, Zone::Battlefield),
        10019 | 10020 => (7, CardType::Land, None, Zone::Battlefield),
        10029 | 10030 => (
            3,
            CardType::Creature,
            Some(Subtype::Detective),
            Zone::Battlefield,
        ),
        10073 | 10074 => (15, CardType::Creature, None, Zone::Graveyard),
        10077 | 10078 => (
            1,
            CardType::Creature,
            Some(Subtype::Skeleton),
            Zone::Battlefield,
        ),
        10091 | 10092 => (4, CardType::Creature, None, Zone::Battlefield),
        10100 | 10101 => {
            let src = g.new_object_id();
            gain(g, src, if valid { 5 } else { 4 });
            return;
        }
        _ => unreachable!(),
    };
    let inverse = matches!(c.id, 9971 | 9972 | 10077 | 10078);
    for i in 0..(if valid != inverse { n } else { n - 1 }) {
        let mut builder =
            CardDefinitionBuilder::new(CardId::new(), format!("Witness {i}")).card_types(vec![ty]);
        if ty == CardType::Creature {
            builder = builder.power_toughness(PowerToughness::fixed(2, 3));
        }
        if let Some(st) = subtype {
            builder = builder.subtypes(vec![st]);
        }
        if c.id == 40959 {
            builder = builder.supertypes(vec![ironsmith::Supertype::Snow]);
        }
        let d = builder.build();
        let id = g.create_object_from_definition(if c.id == 6389 { &c.def } else { &d }, A, zone);
        if inverse && zone == Zone::Battlefield {
            assert!(g.set_suspected(id));
        }
    }
}
fn population(c: &Case) {
    let end = c.id == 6389 || c.scenario == "case";
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let mut invalid = g.clone();
    material(c, &mut invalid, false);
    assert!(boundary(&mut invalid, src, end).entries.is_empty());
    material(c, &mut g, true);
    let mut q = boundary(&mut g, src, end);
    assert_eq!(q.entries.len(), 1);
    if c.scenario == "case" {
        stack(&mut g, &mut q);
        assert!(!g.is_case_solved(src));
        if !matches!(c.id, 10100 | 10101) {
            let mut changed = g.clone();
            match c.id {
                9971 | 9972 | 10077 | 10078 => material(c, &mut changed, false),
                _ => {
                    let victim = if matches!(c.id, 10073 | 10074) {
                        changed.player(A).unwrap().graveyard[0]
                    } else {
                        changed.battlefield.as_slice()[1]
                    };
                    changed.move_object_by_effect(victim, Zone::Exile).unwrap();
                }
            }
            resolve(&mut changed, true);
            assert!(!changed.is_case_solved(src));
        }
        resolve(&mut g, true);
        assert!(g.is_case_solved(src));
        assert!(boundary(&mut g, src, true).entries.is_empty());
    }
}
fn timing(c: &Case) {
    let mut g = game();
    if c.scenario == "untap" {
        for n in 1..=2 {
            let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            assert!(g.set_face_down(id));
            fund(&mut g, "{5}{U}{U}");
            g.turn.priority_player = Some(A);
            ironsmith::special_actions::perform(
                ironsmith::SpecialAction::TurnFaceUp {
                    permanent_id: id,
                    method: ironsmith::special_actions::TurnFaceUpMethod::TurnFaceUpAbility,
                },
                &mut g,
                A,
                &mut First,
            )
            .unwrap();
            assert!(!g.is_face_down(id));
            let mut q = drain(&mut g);
            stack(&mut g, &mut q);
            resolve(&mut g, true);
            assert_eq!(g.pending_step_skips(B, Step::Untap), n);
        }
        assert!(g.consume_step_skip(B, Step::Untap));
        assert!(g.consume_step_skip(B, Step::Untap));
        assert!(!g.consume_step_skip(B, Step::Untap));
    } else {
        let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        g.turn.phase = Phase::Beginning;
        g.turn.step = Some(Step::Untap);
        if c.scenario == "skip" {
            if c.id == 47916 {
                assert!(
                    g.attach_object_to_target(id, ironsmith::object::AttachmentTarget::Player(A))
                );
                g.skip_next_step(A, Step::Upkeep);
            }
            if c.id == 26680 {
                let mut with_hand = g.clone();
                with_hand.create_object_from_definition(&c.def, A, Zone::Hand);
                with_hand.refresh_continuous_state().unwrap();
                assert!(!with_hand.player_skips_upkeep_step(A));
            }
            g.refresh_continuous_state().unwrap();
            let mut runner = TurnRunner::from_state_for_sync(TurnRunnerState::Upkeep);
            let mut q = TriggerQueue::new();
            assert!(matches!(
                runner.advance(&mut g, &mut q).unwrap(),
                TurnAction::Continue
            ));
            assert!(matches!(runner.state(), TurnRunnerState::Draw));
            assert!(q.entries.is_empty());
        } else if c.scenario == "choice" {
            one(&mut g, id, false);
            assert_eq!(g.draw_step_skip_offer(A).unwrap().0, id);
            assert!(!g.player_skips_draw_step(A));
        } else {
            g.create_object_from_definition(&c.def, A, Zone::Library);
            let mut miss = g.clone();
            miss.create_object_from_definition(&c.def, A, Zone::Hand);
            assert!(boundary(&mut miss, id, false).entries.is_empty());
            one(&mut g, id, false);
            let mut changed = g.clone();
            changed.create_object_from_definition(&c.def, A, Zone::Hand);
            resolve(&mut changed, true);
            assert_eq!(changed.player(A).unwrap().life, 20);
            resolve(&mut g, true);
            assert_eq!(g.player(A).unwrap().life, 19);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
            assert_eq!(g.turn.step, Some(Step::Upkeep));
        }
    }
}
pub(super) fn run(c: &Case) {
    let (key, cost) = c.scenario.split_once(':').unwrap_or((&c.scenario, ""));
    match key {
        "age" | "echo" => payment(c, key, cost),
        "storage" | "optional" => optional(c),
        "day" => day(c),
        "inspired" => inspired(c, Some(cost)),
        "inspired-no-cost" => inspired(c, None),
        "blitz" => blitz(c, cost),
        "case" | "population" => population(c),
        "death" | "gain" | "monarch" | "power" => checks(c),
        "skip" | "choice" | "untap" | "visitor" => timing(c),
        "unicorn" => {
            let mut g = game();
            let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            g.add_counters(id, CounterType::Age, 2).unwrap();
            if c.id == 53689 {
                one(&mut g, id, false);
                resolve(&mut g, false);
            } else {
                g.move_object_by_effect(id, Zone::Exile).unwrap();
            }
            assert!(!g.battlefield.contains(&id));
            let mut q = drain(&mut g);
            stack(&mut g, &mut q);
            resolve(&mut g, true);
            assert_eq!(
                g.player(A).unwrap().life,
                if c.id == 53689 { 23 } else { 22 }
            );
        }
        _ => unreachable!(),
    }
}
