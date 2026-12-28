//! Exercise cast announcements and then distinguish the effects of resolution
//! from the resources already spent while casting.
use super::myriad::{act, fund};
use super::*;
use Zone::{Battlefield as BF, Graveyard as GY, Hand, Library};
use ironsmith::{
    Ability, AbilityKind, ChooseSpec, DecisionMaker, Effect, LegalAction, ManaCost, ObjectFilter,
    PriorityLoopState, PriorityResponse, StackEntry, StaticAbility, Subtype, Supertype, Target,
    TotalCost, TriggerQueue, UnifiedObjectSnapshot, Value, compute_legal_actions,
    costs::Cost,
    decision::{GameProgress, SelectFirstDecisionMaker as First},
    decisions::context::{
        BooleanContext, DecisionContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    game_loop::{
        CastStage, apply_decision_context_with_dm as answer,
        apply_priority_response_with_dm as respond, put_triggers_on_stack_with_dm,
        resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    static_abilities::{CostIncrease, CostReduction},
};
fn named(route: &str, name: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":route,"faces":[name]})).remove(0)
}
fn body() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Test creature")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 8))
        .mana_cost(ManaCost::from_generic(2))
        .build()
}
fn put(g: &mut GameState, d: &CardDefinition, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, A, z)
}
fn fill(g: &mut GameState, n: usize) {
    for _ in 0..n {
        put(g, &body(), GY);
    }
}
fn offered(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn triggers(g: &mut GameState, s: ObjectId) -> usize {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|e| e.source == s);
    let n = q.entries.len();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
    n
}
fn ability(g: &mut GameState, s: ObjectId, trigger: bool, targets: Vec<Target>) {
    let (i, program) = g
        .current_abilities(s)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Triggered(t) if trigger => Some((i, t.effects)),
            AbilityKind::Activated(t) if !trigger => Some((i, t.effects)),
            _ => None,
        })
        .last()
        .unwrap();
    let o = g.object(s).unwrap();
    g.push_to_stack(
        StackEntry::ability(s, A, program)
            .with_ability_index(i)
            .with_source_info(o.stable_id, o.name.to_string())
            .with_targets(targets),
    );
    resolve(g);
}
fn counter(g: &mut GameState, id: ObjectId) {
    let src = g.new_object_id();
    g.push_to_stack(StackEntry::ability(
        src,
        B,
        vec![Effect::counter(ChooseSpec::SpecificObject(id))],
    ));
    resolve(g);
    assert!(g.stack.is_empty());
}
#[derive(Default)]
struct Pay {
    targets: Vec<Target>,
    flying: bool,
    asked: bool,
}
impl DecisionMaker for Pay {
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if self.targets.is_empty() {
            First.decide_targets(g, c)
        } else {
            self.targets.clone()
        }
    }
    fn decide_boolean(&mut self, _: &GameState, b: &BooleanContext) -> bool {
        b.can_accept
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(o) = c.options.iter().find(|o| {
            o.legal
                && o.description.to_lowercase().contains(if self.flying {
                    "flying"
                } else {
                    "+1/+1"
                })
        }) {
            self.asked = true;
            return vec![o.index];
        }
        First.decide_options(g, c)
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        First.decide_objects(g, c)
    }
}
// Submit optional costs explicitly rather than letting the default player
// decline them. A rejected payment and a legal cast without it are distinct.
fn attempt(
    g: &mut GameState,
    id: ObjectId,
    optional: bool,
    targets: Vec<Target>,
) -> Result<ObjectId, String> {
    let key = g.object(id).unwrap().stable_id;
    let a = offered(g, id).ok_or("spell not offered")?;
    let mut dm = Pay {
        targets,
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
    .map_err(|e| format!("{e:?}"))?;
    for _ in 0..32 {
        if state.pending_cast.is_none()
            && state.pending_method_selection.is_none()
            && state.pending_activation.is_none()
            && state.pending_mana_ability.is_none()
        {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = progress else {
            panic!("cast stalled")
        };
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
        .map_err(|e| format!("{e:?}"))?;
    }
    assert!(state.pending_cast.is_none() && state.pending_method_selection.is_none());
    let spell = g.find_object_by_stable_id(key).unwrap();
    if g.object(spell).unwrap().zone == Hand && optional && g.stack.is_empty() {
        return Err("optional payment declined and cast cancelled".into());
    }
    assert_eq!(g.object(spell).unwrap().zone, Zone::Stack);
    Ok(spell)
}
fn cast(g: &mut GameState, id: ObjectId, opt: bool, targets: Vec<Target>) -> ObjectId {
    // Escape, timing and other payment markers may occupy slot zero on
    // spells with no printed optional costs. Only inspect an actual option.
    let has_option = !g.object(id).unwrap().optional_costs.is_empty();
    assert!(!opt || has_option);
    let spell = attempt(g, id, opt, targets).unwrap();
    if has_option {
        assert_eq!(
            g.object(spell).unwrap().optional_costs_paid.times_paid(0),
            u32::from(opt)
        );
    }
    spell
}
fn modifier(g: &mut GameState, tax: bool, n: i32) {
    let a = if tax {
        StaticAbility::new(CostIncrease::new(ObjectFilter::default(), Value::Fixed(n)))
    } else {
        StaticAbility::new(CostReduction::new(ObjectFilter::default(), Value::Fixed(n)))
    };
    let d = CardDefinitionBuilder::new(CardId::new(), "Modifier")
        .card_types(vec![CardType::Enchantment])
        .with_ability(Ability::static_ability(a))
        .build();
    g.create_object_from_definition(&d, B, BF);
}
fn grant(c: &Case) {
    let quoted = c.scenario == "quoted";
    let locker = c.id == 67023;
    let park = matches!(c.id, 74791 | 74795);
    let desdemona = matches!(c.id, 16671 | 16674);
    let dial = matches!(c.id, 12757 | 12760);
    let n = if desdemona {
        2
    } else if locker {
        4
    } else {
        3
    };
    for second in [false, true] {
        let g = &mut game();
        let source = put(g, if park { &c.faces[1] } else { &c.def }, BF);
        let mut d = body();
        d.card.supertypes.push(Supertype::Legendary);
        d.card.subtypes.push(Subtype::Dinosaur);
        if matches!(c.id, 67141 | 67145) {
            d.card.card_types.push(CardType::Enchantment);
        }
        let mut payment = None;
        if !quoted {
            let mut donor = body();
            donor.card.subtypes.push(Subtype::Elf);
            let x = put(g, &donor, if second { BF } else { Hand });
            payment = Some(g.object(x).unwrap().stable_id);
            d.additional_cost = TotalCost::from_cost(if second {
                Cost::sacrifice(ObjectFilter::creature().with_subtype(Subtype::Elf))
            } else {
                Cost::discard(1, None)
            });
        }
        let id = put(g, &d, GY);
        fill(g, if quoted { n } else { n - 1 });
        if dial || desdemona {
            ability(g, source, desdemona, vec![Target::Object(id)]);
        } else if locker {
            ability(g, source, false, vec![]);
        }
        if quoted {
            modifier(g, true, 2);
            if second {
                modifier(g, false, 3);
            }
        }
        g.refresh_continuous_state().unwrap();
        let mana = if locker {
            if second { "2b" } else { "5b" }
        } else if quoted {
            if second { "1" } else { "4" }
        } else {
            "2"
        };
        fund(g, mana);
        if !quoted {
            let mut short = g.clone();
            let victim = short
                .player(A)
                .unwrap()
                .graveyard
                .iter()
                .copied()
                .find(|&x| x != id)
                .unwrap();
            short.move_object_by_effect(victim, Zone::Exile).unwrap();
            assert!(offered(&short, id).is_none());
            let mut enough = g.clone();
            fill(&mut enough, 1);
            assert!(
                offered(&enough, id).is_some(),
                "grant unavailable even with all exile cards already in graveyard"
            );
        }
        let a = offered(g, id).expect("granted escape is payable");
        act(g, A, a, &mut First).unwrap();
        let spell = g.stack[0].object_id;
        assert_eq!(
            UnifiedObjectSnapshot::from_object(g.object(spell).unwrap(), g).mana_value(),
            2
        );
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        assert_eq!(g.exile.len(), n);
        if let Some(key) = payment {
            assert!(g.exile.contains(&g.find_object_by_stable_id(key).unwrap()));
        }
    }
}
fn titan(c: &Case) {
    let (ordinary, escaped) = match c.id {
        37651 | 37652 => ("br", "bbrr"),
        48808 | 48809 => ("1rw", "rrww"),
        _ => ("1gu", "gguu"),
    };
    for route in 0..3 {
        let g = &mut game();
        put(g, &body(), Library);
        let x = put(g, &c.def, if route == 2 { GY } else { Hand });
        let key = g.object(x).unwrap().stable_id;
        if route == 0 {
            g.move_object_by_effect(x, BF).unwrap();
        } else {
            if route == 2 {
                fill(g, 5);
            }
            fund(g, if route == 2 { escaped } else { ordinary });
            let spell = cast(g, x, false, vec![]);
            assert_eq!(g.exile.len(), if route == 2 { 5 } else { 0 });
            assert_eq!(
                g.object(spell)
                    .unwrap()
                    .optional_costs_paid
                    .was_paid_label("Escape"),
                route == 2
            );
            resolve(g);
        }
        let s = g.find_object_by_stable_id(key).unwrap();
        assert!(g.battlefield.contains(&s));
        let mut q = TriggerQueue::new();
        try_drain_pending_trigger_events(g, &mut q).unwrap();
        q.entries.retain(|e| e.source == s);
        let n = q.entries.len();
        put_triggers_on_stack_with_dm(
            g,
            &mut q,
            &mut Pay {
                targets: vec![Target::Player(B)],
                ..Default::default()
            },
        )
        .unwrap();
        assert!(n >= 1 && n <= 2);
        while !g.stack.is_empty() {
            resolve(g);
        }
        assert_eq!(g.battlefield.contains(&s), route == 2, "route {route}");
        if route != 2 {
            assert!(
                g.player(A)
                    .unwrap()
                    .graveyard
                    .contains(&g.find_object_by_stable_id(key).unwrap())
            );
        }
        match c.id {
            37652 => assert_eq!(g.player(B).unwrap().life, 17),
            48809 => {
                assert_eq!(g.player(A).unwrap().life, 23);
                assert_eq!(g.player(B).unwrap().life, 17);
            }
            71780 => {
                assert_eq!(g.player(A).unwrap().life, 23);
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
            }
            _ => (),
        }
    }
}
fn escape(c: &Case) {
    match c.id {
        11811 => {
            for own in [false, true] {
                let g = &mut game();
                let x = put(g, &c.def, GY);
                fill(g, 5);
                let victim = if own {
                    g.player(A).unwrap().graveyard[1]
                } else {
                    g.create_object_from_definition(&body(), B, GY)
                };
                let key = g.object(victim).unwrap().stable_id;
                fund(g, "3b");
                cast(g, x, false, vec![Target::Object(victim)]);
                assert_eq!(
                    g.exile.contains(&g.find_object_by_stable_id(key).unwrap()),
                    own
                );
                resolve(g);
                assert_eq!(g.player(A).unwrap().life, if own { 20 } else { 23 });
                assert_eq!(g.exile.len(), if own { 5 } else { 6 });
            }
        }
        25226 | 68841 => {
            let g = &mut game();
            let x = put(g, &c.def, GY);
            let key = g.object(x).unwrap().stable_id;
            for round in 1..=2 {
                let id = g.find_object_by_stable_id(key).unwrap();
                assert!(g.player(A).unwrap().graveyard.contains(&id));
                g.turn.priority_player = Some(A);
                let targets = if c.id == 25226 {
                    fund(g, "3bb");
                    vec![Target::Object(g.create_object_from_definition(
                        &body(),
                        B,
                        GY,
                    ))]
                } else {
                    fund(g, "4b");
                    vec![]
                };
                assert!(offered(g, id).is_none());
                fill(g, 5);
                let spell = cast(g, id, false, targets);
                assert_eq!(g.stack.last().unwrap().object_id, spell);
                assert_eq!(g.exile.len(), 5 * round);
                resolve(g);
                if c.id == 25226 {
                    // Taking the initiative triggers a venture before the
                    // player can cast the sorcery again.
                    let mut q = TriggerQueue::new();
                    try_drain_pending_trigger_events(g, &mut q).unwrap();
                    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
                    while !g.stack.is_empty() {
                        assert!(g.stack.last().unwrap().is_ability);
                        resolve(g);
                    }
                }
                if c.id == 68841 {
                    let y = g.find_object_by_stable_id(key).unwrap();
                    assert!(g.battlefield.contains(&y));
                    g.move_object_by_effect(y, GY).unwrap();
                }
                let after = g.find_object_by_stable_id(key).unwrap();
                assert_eq!(
                    g.object(after).unwrap().zone,
                    GY,
                    "after escape round {round}"
                );
            }
        }
        68842 => {
            for flying in [false, true] {
                let g = &mut game();
                let x = put(g, &c.def, GY);
                let key = g.object(x).unwrap().stable_id;
                fill(g, 5);
                fund(g, "4b");
                let a = offered(g, x).unwrap();
                let mut dm = Pay {
                    flying,
                    ..Default::default()
                };
                act(g, A, a, &mut dm).unwrap();
                assert!(!dm.asked);
                resolve_stack_entry_with(g, &mut dm)
                    .unwrap()
                    .expect_complete();
                assert!(dm.asked);
                let y = g.find_object_by_stable_id(key).unwrap();
                assert_eq!(g.counter_count(y, CounterType::Flying), u32::from(flying));
                assert_eq!(
                    g.counter_count(y, CounterType::PlusOnePlusOne),
                    u32::from(!flying)
                );
            }
        }
        _ => unreachable!(),
    }
}
fn kicker(c: &Case) {
    for opt in [false, true] {
        let g = &mut game();
        let id = put(g, &c.def, if c.id == 59805 { GY } else { Hand });
        match c.id {
            7111 => {
                let mut d = body();
                d.card.subtypes.push(Subtype::Vampire);
                let donor = put(g, &d, BF);
                fund(g, "4bb");
                cast(g, id, opt, vec![Target::Player(B)]);
                assert_eq!(g.is_tapped(donor), opt);
                resolve(g);
                assert_eq!(g.player(B).unwrap().life, 10);
                assert_eq!(g.player(A).unwrap().life, if opt { 30 } else { 20 });
            }
            27574 => {
                let mut d = body();
                d.card.subtypes.push(Subtype::Goblin);
                fund(g, "3r");
                assert!(offered(g, id).is_none());
                let donor = put(g, &d, BF);
                let mut ts = vec![Target::Object(donor)];
                if opt {
                    ts.push(Target::Player(B));
                }
                cast(g, id, opt, ts);
                assert_eq!(g.battlefield.contains(&donor), !opt);
                resolve(g);
                assert_eq!(g.player(B).unwrap().life, if opt { 16 } else { 20 });
                if !opt {
                    assert_eq!(g.damage_on(donor), 4);
                }
            }
            40273 | 55300 => {
                let river = c.id == 55300;
                let x = put(g, &body(), BF);
                let y = put(g, &body(), BF);
                let mut ts = vec![Target::Object(x)];
                if opt {
                    ts.push(Target::Object(y));
                }
                let land = CardDefinitionBuilder::new(CardId::new(), "Land")
                    .card_types(vec![CardType::Land])
                    .build();
                for _ in 0..if river { 1 } else { 2 } {
                    put(g, &land, BF);
                }
                fund(g, if river { "2u" } else { "3r" });
                cast(g, id, opt, ts.clone());
                assert_eq!(g.stack[0].targets, ts);
                assert_eq!(
                    g.player(A).unwrap().graveyard.len(),
                    if opt { if river { 1 } else { 2 } } else { 0 }
                );
                resolve(g);
                if river {
                    assert!(!g.battlefield.contains(&x));
                    assert_eq!(g.battlefield.contains(&y), !opt);
                } else {
                    assert_eq!(g.damage_on(x), 3);
                    assert_eq!(g.damage_on(y), if opt { 3 } else { 0 });
                }
            }
            54281 => {
                let x = put(g, &body(), BF);
                fund(g, if opt { "7uu" } else { "2uu" });
                cast(g, id, opt, vec![Target::Object(x)]);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
                resolve(g);
                assert_eq!(g.battlefield.len(), if opt { 6 } else { 2 });
            }
            59805 => {
                let key = g.object(id).unwrap().stable_id;
                fund(g, if opt { "3bb" } else { "1b" });
                assert!(offered(g, id).is_none());
                let land = put(g, &named("forest", "Forest"), Hand);
                g.move_object_by_effect(land, BF).unwrap();
                assert_eq!(triggers(g, id), 1);
                resolve(g);
                g.turn.priority_player = Some(A);
                g.turn.phase = Phase::Combat;
                assert!(offered(g, id).is_none());
                g.turn.phase = Phase::FirstMain;
                cast(g, id, opt, vec![]);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
                resolve(g);
                assert_eq!(
                    g.counter_count(
                        g.find_object_by_stable_id(key).unwrap(),
                        CounterType::PlusOnePlusOne
                    ),
                    if opt { 2 } else { 0 }
                );
            }
            _ => unreachable!(),
        }
    }
}
fn buyback(c: &Case) {
    for opt in [false, true] {
        let g = &mut game();
        let whispers = named("whispers-of-the-muse", "Whispers of the Muse");
        match c.id {
            24544 | 59950 => {
                let id = put(g, &c.def, Hand);
                let key = g.object(id).unwrap().stable_id;
                let target = if c.id == 24544 {
                    if opt {
                        put(g, &body(), Hand);
                    }
                    fund(g, "3r");
                    put(g, &named("forest", "Forest"), BF)
                } else {
                    put(g, &named("platinum-angel", "Platinum Angel"), BF);
                    g.player_mut(A).unwrap().life = if opt { 4 } else { 3 };
                    fund(g, "2bb");
                    put(g, &body(), BF)
                };
                let ts = vec![Target::Object(target)];
                let mut normal = g.clone();
                cast(&mut normal, id, false, ts.clone());
                if opt {
                    cast(g, id, true, ts);
                    assert_eq!(
                        g.player(A).unwrap().life,
                        if c.id == 24544 { 17 } else { 0 }
                    );
                    if c.id == 24544 {
                        assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
                    }
                    resolve(g);
                    assert!(
                        g.player(A)
                            .unwrap()
                            .hand
                            .contains(&g.find_object_by_stable_id(key).unwrap())
                    );
                } else {
                    if let Ok(s) = attempt(g, id, true, ts) {
                        assert_eq!(g.object(s).unwrap().optional_costs_paid.times_paid(0), 0);
                        assert_eq!(
                            g.player(A).unwrap().life,
                            if c.id == 24544 { 20 } else { 3 }
                        );
                    }
                }
            }
            41582 => {
                if opt {
                    put(g, &c.def, BF);
                }
                let mut d = whispers;
                let custom = CardDefinitionBuilder::new(CardId::new(), "Colored buyback")
                    .buyback_mana(ManaCost::from_symbols(vec![
                        ironsmith::ManaSymbol::Generic(3),
                        ironsmith::ManaSymbol::Red,
                    ]))
                    .build();
                d.optional_costs = custom.optional_costs;
                let id = put(g, &d, Hand);
                let key = g.object(id).unwrap().stable_id;
                put(g, &body(), Library);
                let mut wrong = g.clone();
                fund(&mut wrong, if opt { "2u" } else { "4u" });
                if let Ok(s) = attempt(&mut wrong, id, true, vec![]) {
                    assert_eq!(
                        wrong.object(s).unwrap().optional_costs_paid.times_paid(0),
                        0
                    );
                }
                fund(g, if opt { "1ru" } else { "3ru" });
                cast(g, id, true, vec![]);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
                resolve(g);
                assert!(
                    g.player(A)
                        .unwrap()
                        .hand
                        .contains(&g.find_object_by_stable_id(key).unwrap())
                );
            }
            20814 | 12491 | 36573 => {
                let source = if c.id == 12491 {
                    g.create_object_from_definition(&c.def, B, Zone::Stack)
                } else {
                    put(g, &c.def, BF)
                };
                let id = put(g, &whispers, if c.id == 36573 { GY } else { Hand });
                let key = g.object(id).unwrap().stable_id;
                for p in [A, B] {
                    g.create_object_from_definition(&body(), p, Library);
                }
                fund(g, if opt { "5u" } else { "u" });
                let spell = cast(g, id, opt, vec![]);
                if c.id == 12491 {
                    g.push_to_stack(
                        StackEntry::new(source, B).with_targets(vec![Target::Object(spell)]),
                    );
                    resolve(g);
                    assert_eq!(g.stack[0].controller, B);
                }
                if c.id == 36573 && opt {
                    // Both Kess and buyback replace the stack-to-graveyard move.
                    // Choose buyback first so Kess no longer applies.
                    struct ChooseHand;
                    impl DecisionMaker for ChooseHand {
                        fn decide_options(
                            &mut self,
                            g: &GameState,
                            ctx: &SelectOptionsContext,
                        ) -> Vec<usize> {
                            if let Some(o) = ctx
                                .options
                                .iter()
                                .find(|o| o.legal && o.description.to_lowercase().contains("hand"))
                            {
                                return vec![o.index];
                            }
                            First.decide_options(g, ctx)
                        }
                    }
                    resolve_stack_entry_with(g, &mut ChooseHand)
                        .unwrap()
                        .expect_complete();
                    g.refresh_continuous_state().unwrap();
                } else {
                    resolve(g);
                }
                let x = g.find_object_by_stable_id(key).unwrap();
                assert_eq!(g.player(A).unwrap().hand.contains(&x), opt);
                if c.id == 20814 {
                    assert_eq!(triggers(g, source), usize::from(!opt));
                    if !opt {
                        resolve(g);
                    }
                    assert_eq!(g.battlefield.contains(&source), opt);
                }
                if c.id == 36573 {
                    if opt {
                        let y = g.move_object_by_effect(x, GY).unwrap();
                        assert!(g.player(A).unwrap().graveyard.contains(&y));
                    } else {
                        assert!(g.exile.contains(&x));
                    }
                }
            }
            _ => unreachable!(),
        }
    }
}
fn madness(c: &Case) {
    for moved in [false, true] {
        let g = &mut game();
        let x = g.create_object_from_definition(&body(), B, BF);
        let y = g.create_object_from_definition(&body(), B, BF);
        let id = put(g, &c.def, Hand);
        let discard = put(g, &named("reckless-wurm", "Reckless Wurm"), Hand);
        let key = g.object(discard).unwrap().stable_id;
        if c.id == 55358 {
            fund(g, "6br");
            let donor = if moved {
                Some(put(g, &body(), BF))
            } else {
                None
            };
            if let Some(sac) = donor {
                cast(g, id, false, vec![Target::Object(x), Target::Object(y)]);
                assert!(!g.battlefield.contains(&sac));
                assert!(g.exile.contains(&g.find_object_by_stable_id(key).unwrap()));
                assert_eq!(g.stack.iter().filter(|e| !e.is_ability).count(), 1);
            } else {
                assert!(offered(g, id).is_none());
            }
        } else {
            fund(g, "2r");
            let spell = cast(g, id, false, vec![Target::Object(x)]);
            // The madness trigger from paying the cost is above Wrath.
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.stack[0].object_id, spell);
            assert!(g.stack[1].is_ability);
            let exile = g.find_object_by_stable_id(key).unwrap();
            assert!(g.exile.contains(&exile));
            if moved {
                g.move_object_by_effect(exile, GY).unwrap();
            }
            resolve(g);
            assert_eq!(g.stack.last().unwrap().object_id, spell);
            resolve(g);
            assert_eq!(g.damage_on(x), 5);
            assert_eq!(g.damage_on(y), 0);
        }
    }
}
fn payment(c: &Case) {
    let g = &mut game();
    match c.id {
        29256 => {
            let id = put(g, &c.def, Hand);
            fund(g, "ww");
            let mut paid = vec![];
            for ty in [
                CardType::Artifact,
                CardType::Land,
                CardType::Creature,
                CardType::Creature,
            ] {
                let mut d = body();
                d.card.card_types = vec![ty].into();
                paid.push(put(g, &d, BF));
                if paid.len() == 3 {
                    assert!(offered(g, id).is_none());
                }
            }
            cast(g, id, false, vec![]);
            assert!(paid.iter().all(|&i| g.is_tapped(i)));
        }
        51294 => {
            let s = put(g, &c.def, BF);
            let mut d = body();
            d.additional_cost = TotalCost::from_cost(Cost::life(3));
            let x = put(g, &d, Hand);
            let key = g.object(x).unwrap().stable_id;
            fund(g, "4");
            let a = compute_legal_actions(g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==s))
                .unwrap();
            act(g, A, a, &mut First).unwrap();
            resolve(g);
            assert!(
                g.battlefield
                    .contains(&g.find_object_by_stable_id(key).unwrap())
            );
            assert_eq!(g.player(A).unwrap().life, 20);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        }
        48938 => {
            let x = put(g, &body(), BF);
            let y = put(g, &body(), BF);
            let id = put(g, &c.def, Hand);
            fund(g, "2br");
            let s = cast(g, id, false, vec![Target::Object(x), Target::Object(y)]);
            assert_eq!(g.player(A).unwrap().life, 14);
            let mut h = g.clone();
            counter(&mut h, s);
            assert_eq!(h.player(A).unwrap().life, 14);
            g.move_object_by_effect(x, Hand).unwrap();
            resolve(g);
            assert!(!g.battlefield.contains(&y));
            assert_eq!(g.player(A).unwrap().life, 14);
        }
        7899 | 20970 => {
            let id = put(g, &c.def, Hand);
            let land = put(g, &named("forest", "Forest"), BF);
            let x = put(g, &body(), BF);
            fund(g, if c.id == 7899 { "b" } else { "2g" });
            let s = cast(
                g,
                id,
                false,
                if c.id == 7899 {
                    vec![Target::Object(x)]
                } else {
                    vec![]
                },
            );
            assert!(g.battlefield.contains(&land));
            assert_eq!(g.player(A).unwrap().life, 20);
            let mut h = g.clone();
            counter(&mut h, s);
            assert!(h.battlefield.contains(&land));
            assert_eq!(h.player(A).unwrap().life, 20);
            resolve(g);
            if c.id == 7899 {
                assert_eq!(g.player(A).unwrap().life, 18);
            } else {
                assert!(!g.battlefield.contains(&land));
            }
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "granted" | "quoted" => grant(c),
        "escape" => escape(c),
        "titan" => titan(c),
        "kicker" => kicker(c),
        "buyback" => buyback(c),
        "payment" => payment(c),
        "madness" => madness(c),
        _ => unreachable!(),
    }
}
