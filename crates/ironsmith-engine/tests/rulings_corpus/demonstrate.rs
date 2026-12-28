//! Observe the two independent spell copies and the original on the stack.
//! For rebound, actually resolve the printed spell and its delayed recast.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    Ability, CastingMethod, ColorSet, DecisionMaker, LegalAction, ManaCost, OptionalCostsPaid,
    StackEntry, StaticAbility, Step, Target, TriggerQueue, check_triggers, compute_legal_actions,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, NumberContext, SelectObjectsContext, TargetsContext},
    events::SpellCastEvent,
    game_loop::{
        build_target_assignments,
        extract_target_requirements_from_program_with_modes as requirements,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, validate_stack_entry_targets,
    },
    generate_step_trigger_events,
    triggers::{TriggerEvent, check_delayed_triggers},
};
fn card(name: &str) -> CardDefinition {
    subject(&json!({"route":name.to_lowercase().replace([' ', '\''],"-"),"faces":[name]})).remove(0)
}
fn body() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Test creature")
        .card_types(vec![CardType::Creature, CardType::Artifact])
        .power_toughness(PowerToughness::fixed(2, 6))
        .build()
}
struct Choose(bool);
impl DecisionMaker for Choose {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        let yes = self.0;
        self.0 = false;
        yes && c.can_accept
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        c.requirements
            .iter()
            .flat_map(|r| r.legal_targets.iter().copied().take(r.min_targets))
            .collect()
    }
    fn decide_number(&mut self, _: &GameState, _: &NumberContext) -> u32 {
        1
    }
}
fn resolve(g: &mut GameState, yes: bool) {
    resolve_stack_entry_with(g, &mut Choose(yes))
        .unwrap()
        .expect_complete();
}
fn put(g: &mut GameState, mut entry: StackEntry, d: &CardDefinition, ts: Vec<Target>) {
    if !ts.is_empty() {
        let req = requirements(
            g,
            d.spell_effect.as_ref().unwrap(),
            A,
            Some(entry.object_id),
            entry.chosen_modes.as_deref(),
        );
        entry.target_assignments = build_target_assignments(&req, &ts, 0).unwrap();
        entry.targets = ts;
    }
    g.push_to_stack(entry);
    assert!(
        !validate_stack_entry_targets(g, g.stack.last().unwrap())
            .unwrap()
            .2
    );
}
fn copies(c: &Case) {
    let mut g = game();
    let outside = c.name == "The Twelfth Doctor";
    let granted = outside || c.name == "Silverquill Lecturer";
    let d = if granted {
        g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        CardDefinitionBuilder::new(CardId::new(), "Kicked creature")
            .card_types(vec![CardType::Creature])
            .mana_cost(ManaCost::from_symbols(vec![ironsmith::ManaSymbol::X]))
            .power_toughness(PowerToughness::fixed(2, 2))
            .kicker_mana(ManaCost::from_generic(1))
            .build()
    } else {
        c.def.clone()
    };
    let id = g.create_object_from_definition(&d, A, Zone::Stack);
    let mut entry = StackEntry::new(id, A);
    if outside {
        // The grant inspects the live stack entry as well as the cast event.
        // A Normal method would describe a cast from hand.
        let source = creature(&mut g, "Permission source", 1, 1);
        entry.casting_method = CastingMethod::PlayFrom {
            source,
            zone: Zone::Exile,
            use_alternative: None,
        };
    }
    if granted {
        let mut paid = OptionalCostsPaid::from_costs(&d.optional_costs);
        paid.pay_times(0, 1);
        g.object_mut(id).unwrap().optional_costs_paid = paid.clone();
        entry = entry.with_optional_costs_paid(paid).with_x(2);
    }
    let ts = match c.name.as_str() {
        "Healing Technique" => vec![Target::Object(g.create_object_from_definition(
            &body(),
            A,
            Zone::Graveyard,
        ))],
        "Excavation Technique" | "Transforming Flourish" => vec![Target::Object(
            g.create_object_from_definition(&body(), B, Zone::Battlefield),
        )],
        "Replication Technique" => vec![Target::Object(creature(&mut g, "Original", 1, 3))],
        _ => vec![],
    };
    put(&mut g, entry, &d, ts.clone());
    if outside {
        // Keyword grants attach at proposal, before recording the cast.
        g.apply_temporary_spell_ability_grants_for_cast_proposal(id, A);
    }
    let cast = g.stack[0].clone();
    g.record_resolving_spell_lki(&cast);
    let event = TriggerEvent::new(
        SpellCastEvent::from_completed_cast(
            id,
            A,
            if outside { Zone::Exile } else { Zone::Hand },
            &g,
        ),
        Default::default(),
    );
    // Cast ordinal predicates match the event's stack snapshot.
    let snapshot = ironsmith::UnifiedObjectSnapshot::from_object_id(&g, id);
    g.turn_store
        .turn_history
        .record_event(&event, snapshot, None);
    let mut q = TriggerQueue::new();
    q.entries.extend(check_triggers(&g, &event));
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
    assert_eq!(g.stack.len(), 2);
    assert!(g.stack[1].is_ability);
    let mut decline = g.clone();
    resolve(&mut decline, false);
    assert_eq!(decline.stack.len(), 1);
    assert_eq!(decline.stack[0].object_id, id);
    resolve(&mut g, true);
    assert_eq!(g.stack.len(), 3);
    assert_eq!(g.stack[0].object_id, id);
    assert_ne!(g.stack[1].object_id, id);
    assert_ne!(g.stack[2].object_id, g.stack[1].object_id);
    for (e, p) in g.stack.iter().zip([A, A, B]) {
        assert_eq!(e.controller, p);
        assert!(!e.is_ability);
        assert_eq!(e.targets, ts);
        if granted {
            assert!(e.optional_costs_paid.was_kicked());
            assert_eq!(e.x_value, Some(2));
        }
    }
    for p in [B, A, A] {
        assert_eq!(g.stack.last().unwrap().controller, p);
        resolve(&mut g, false);
    }
    assert!(g.stack.is_empty());
}
fn mill(c: &Case) {
    struct Pick(ObjectId, bool);
    impl DecisionMaker for Pick {
        fn decide_objects(&mut self, g: &GameState, ctx: &SelectObjectsContext) -> Vec<ObjectId> {
            assert!(g.player(A).unwrap().library.is_empty());
            let candidates = ctx
                .candidates
                .iter()
                .filter(|x| x.legal)
                .map(|x| x.id)
                .collect::<Vec<_>>();
            assert_eq!(candidates.len(), 6);
            assert!(candidates.contains(&self.0));
            self.1 = true;
            vec![self.0]
        }
    }
    let mut g = game();
    let old = g.create_object_from_definition(&body(), A, Zone::Graveyard);
    let key = g.object(old).unwrap().stable_id;
    for _ in 0..5 {
        g.create_object_from_definition(&body(), A, Zone::Library);
    }
    let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, A));
    let mut dm = Pick(old, false);
    resolve_stack_entry_with(&mut g, &mut dm)
        .unwrap()
        .expect_complete();
    assert!(dm.1);
    assert!(
        g.battlefield
            .contains(&g.find_object_by_stable_id(key).unwrap())
    );
}
fn upkeep(c: &Case) {
    let mut g = game();
    let d = if c.name == "Cast Through Time" {
        g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        card("Divination")
    } else {
        c.def.clone()
    };
    for p in [A, B] {
        for _ in 0..9 {
            g.create_object_from_definition(&body(), p, Zone::Library);
        }
    }
    let own = g.create_object_from_definition(&body(), A, Zone::Battlefield);
    let opp = g.create_object_from_definition(&body(), B, Zone::Battlefield);
    let grave = g.create_object_from_definition(&body(), A, Zone::Graveyard);
    let ts = match c.name.as_str() {
        "Artful Maneuver" | "Center Soul" | "Emerge Unscathed" | "Distortion Strike"
        | "Prey's Vengeance" | "Taigam's Strike" | "Virulent Swipe" => vec![Target::Object(own)],
        "Blessed Reincarnation" | "Ojutai's Breath" | "Void Squall" => vec![Target::Object(opp)],
        "Profound Journey" => vec![Target::Object(grave)],
        "Staggershock" | "Consuming Vapors" | "Recurring Insight" => vec![Target::Player(B)],
        _ => vec![],
    };
    let mut keys = vec![];
    for (def, targets) in [(&d, ts), (&card("Ojutai's Summons"), vec![])] {
        let id = g.create_object_from_definition(def, A, Zone::Stack);
        let key = g.object(id).unwrap().stable_id;
        put(&mut g, StackEntry::new(id, A), def, targets);
        resolve(&mut g, false);
        assert!(g.exile.contains(&g.find_object_by_stable_id(key).unwrap()));
        keys.push(key);
    }
    for zone in [Zone::Battlefield, Zone::Graveyard] {
        g.create_object_from_definition(&body(), A, zone);
    }
    g.create_object_from_definition(&body(), B, Zone::Battlefield);
    g.turn.turn_number += 2;
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Upkeep);
    let event = generate_step_trigger_events(&g).unwrap();
    let triggers = check_delayed_triggers(&mut g, &event);
    assert_eq!(triggers.len(), 2);
    let mut top = vec![];
    for reverse in [false, true] {
        let mut trial = g.clone();
        let mut q = TriggerQueue::new();
        let mut order = triggers.clone();
        if reverse {
            order.reverse();
        }
        for t in order {
            q.add(t);
        }
        put_triggers_on_stack_with_dm(&mut trial, &mut q, &mut First).unwrap();
        assert_eq!(trial.stack.len(), 2);
        assert!(trial.stack.iter().all(|e| e.is_ability));
        let mut blocked = trial.clone();
        blocked.create_object_from_definition(&card("Rule of Law"), A, Zone::Battlefield);
        for board in [&mut trial, &mut blocked] {
            resolve(board, true);
            assert_eq!(board.stack.len(), 2);
            let e = &board.stack[1];
            assert!(!e.is_ability);
            let o = board.object(e.object_id).unwrap();
            assert!(keys.contains(&o.stable_id));
            assert_eq!(o.mana_spent_to_cast.total(), 0);
            if top.len() == usize::from(reverse) {
                top.push(o.stable_id);
            } else {
                assert_eq!(Some(&o.stable_id), top.last());
            }
            resolve(board, false);
            assert_eq!(board.stack.len(), 1);
            resolve(board, true);
        }
        assert!(
            blocked.stack.is_empty(),
            "Rule of Law forbids a second recast"
        );
        assert_eq!(trial.stack.len(), 1);
        let second = trial.object(trial.stack[0].object_id).unwrap().stable_id;
        assert!(keys.contains(&second));
        assert_ne!(second, *top.last().unwrap());
    }
    assert_ne!(top[0], top[1]);
}
fn overload(c: &Case, key: &str, price: &str) {
    let mut g = game();
    let a = g.create_object_from_definition(&body(), A, Zone::Battlefield);
    let b = g.create_object_from_definition(&body(), B, Zone::Battlefield);
    let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let offered = |g: &GameState| {
        compute_legal_actions(g,A).unwrap().into_iter().find(|a|
        matches!(a,LegalAction::CastSpell{spell_id,casting_method:CastingMethod::Alternative(_),..} if *spell_id==id))
    };
    if key == "price" {
        for (modifier, delta) in [("Helm of Awakening", -1), ("Sphere of Resistance", 1)] {
            let mut f = g.clone();
            f.create_object_from_definition(&card(modifier), B, Zone::Battlefield);
            let generic = price.chars().next().unwrap().to_digit(10).unwrap() as i32;
            fund(&mut f, &price[1..]);
            fund(&mut f, &(generic + delta - 1).to_string());
            assert!(offered(&f).is_none());
            fund(&mut f, "1");
            let action = offered(&f).expect("overload modified price");
            act(&mut f, A, action, &mut First).unwrap();
            assert_eq!(f.player(A).unwrap().mana_pool.total(), 0);
            assert!(f.stack[0].targets.is_empty());
        }
        return;
    }
    fund(&mut g, price);
    if key == "timing" {
        assert!(offered(&g).is_some());
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::BeginCombat);
        assert_eq!(offered(&g).is_some(), c.def.card.is_instant());
        return;
    }
    let d = CardDefinitionBuilder::new(CardId::new(), "Protected")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 6))
        .with_ability(Ability::static_ability(StaticAbility::protection(
            ironsmith::ability::ProtectionFrom::Color(ColorSet::RED),
        )))
        .build();
    let protected = g.create_object_from_definition(&d, B, Zone::Battlefield);
    let action = offered(&g).expect("overload");
    act(&mut g, A, action, &mut Choose(false)).unwrap();
    assert!(g.stack[0].targets.is_empty());
    resolve(&mut g, false);
    if key == "shield" {
        assert_eq!(g.damage_on(protected), 0);
        assert_eq!(
            g.damage_on(b),
            if c.name == "Mizzium Mortars" { 4 } else { 1 }
        );
        assert_eq!(g.damage_on(a), 0);
    } else {
        let (p, early, want) = match c.name.as_str() {
            "Chemister's Trick" => (B, b, 0),
            "Dragonshift" | "Dynacharge" => (A, a, 4),
            "Teleportal" => (A, a, 3),
            _ => unreachable!(),
        };
        let late = g.create_object_from_definition(&body(), p, Zone::Battlefield);
        assert_eq!(g.calculated_power(early), Some(want));
        assert_eq!(g.calculated_power(late), Some(2));
        if c.name == "Teleportal" {
            for id in [early, late] {
                assert!(
                    !ironsmith::can_block(g.object(id).unwrap(), g.object(b).unwrap(), &g),
                    "Teleportal failed for late entrant = {}",
                    id == late
                );
            }
        }
    }
}
fn illegal(c: &Case) {
    use Target::{Object, Player};
    let name = c.name.as_str();
    for all in [false, true] {
        let mut g = game();
        let d = CardDefinitionBuilder::new(CardId::new(), "Relic")
            .card_types(vec![
                CardType::Artifact,
                CardType::Enchantment,
                CardType::Creature,
            ])
            .power_toughness(PowerToughness::fixed(4, 7))
            .build();
        let x = g.create_object_from_definition(&d, A, Zone::Battlefield);
        let y = g.create_object_from_definition(&d, A, Zone::Battlefield);
        g.tap(x);
        g.tap(y);
        let (m, ts) = match name {
            "Blessed Alliance" => (vec![1], vec![Object(x), Object(y)]),
            "Borrowed Hostility" | "Borrowed Malevolence" | "Collective Effort" => {
                (vec![0, 1], vec![Object(x), Object(y)])
            }
            "Collective Brutality" | "Collective Defiance" if all => (vec![1], vec![Object(x)]),
            "Collective Brutality" | "Collective Defiance" => {
                (vec![1, 2], vec![Object(x), Player(B)])
            }
            "Savage Alliance" if all => (vec![1], vec![Object(x)]),
            "Savage Alliance" => (vec![0, 1], vec![Player(A), Object(x)]),
            "Cosmium Confluence" => (vec![2, 2, 2], vec![Object(x), Object(y), Object(x)]),
            "Fiery Confluence" => (vec![1, 2, 2], vec![Object(x), Object(y)]),
            "Righteous Confluence" => (vec![1, 1, 2], vec![Object(x), Object(y)]),
            "Moment of Reckoning" => (vec![0, 0], vec![Object(x), Object(y)]),
            "Eldrazi Confluence" => (vec![0, 0, 2], vec![Object(x), Object(y)]),
            "Wretched Confluence" => (vec![1, 1, 1], vec![Object(x), Object(y), Object(x)]),
            "Rootcast Apprenticeship" | "Verdant Confluence" => {
                (vec![0, 0, 0], vec![Object(x), Object(y), Object(x)])
            }
            _ => unreachable!(),
        };
        let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
        put(
            &mut g,
            StackEntry::new(id, A).with_chosen_modes(Some(m)),
            &c.def,
            ts,
        );
        g.move_object_by_effect(x, Zone::Exile).unwrap();
        if all {
            g.move_object_by_effect(y, Zone::Exile).unwrap();
        }
        assert_eq!(
            validate_stack_entry_targets(&g, &g.stack[0]).unwrap().2,
            all
        );
        resolve(&mut g, false);
        if all {
            assert!(g.battlefield.is_empty());
            assert_eq!(g.player(A).unwrap().life, 20);
            assert_eq!(g.player(B).unwrap().life, 20);
            continue;
        }
        match name {
            "Blessed Alliance" => assert!(!g.is_tapped(y)),
            "Borrowed Hostility" => {
                assert!(g.object_has_ability(y, &StaticAbility::first_strike()))
            }
            "Borrowed Malevolence" => assert_eq!(g.calculated_power(y), Some(3)),
            "Collective Brutality" => assert_eq!(g.player(B).unwrap().life, 18),
            "Collective Defiance" => assert_eq!(g.player(B).unwrap().life, 17),
            "Savage Alliance" => assert!(g.object_has_ability(y, &StaticAbility::trample())),
            "Cosmium Confluence" | "Collective Effort" | "Moment of Reckoning" => {
                assert!(!g.battlefield.contains(&y))
            }
            "Fiery Confluence" => {
                assert!(!g.battlefield.contains(&y));
                assert_eq!(g.player(B).unwrap().life, 18);
            }
            "Righteous Confluence" => {
                assert!(!g.battlefield.contains(&y));
                assert_eq!(g.player(A).unwrap().life, 25);
            }
            "Eldrazi Confluence" => {
                assert_eq!(g.calculated_power(y), Some(7));
                assert_eq!(g.battlefield.len(), 2);
            }
            "Wretched Confluence" => assert_eq!(g.calculated_power(y), Some(2)),
            _ => assert_eq!(g.counter_count(y, CounterType::PlusOnePlusOne), 2),
        }
    }
}
fn order(c: &Case) {
    use Target::{Object, Player};
    let mut g = game();
    let name = c.name.as_str();
    let watched = CardDefinitionBuilder::new(CardId::new(), "Watched")
        .card_types(vec![CardType::Artifact, CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 6))
        .with_trigger(
            ironsmith::triggers::Trigger::is_dealt_damage(ironsmith::ChooseSpec::Source),
            vec![ironsmith::Effect::gain_life(1)],
        )
        .build();
    let x = g.create_object_from_definition(&watched, A, Zone::Battlefield);
    let stable = g.object(x).unwrap().stable_id;
    let land = CardDefinitionBuilder::new(CardId::new(), "Tunnel")
        .card_types(vec![CardType::Land])
        .subtypes(vec![ironsmith::Subtype::Cave])
        .build();
    for _ in 0..4 {
        g.create_object_from_definition(&land, A, Zone::Library);
    }
    let relic = CardDefinitionBuilder::new(CardId::new(), "Shield")
        .card_types(vec![CardType::Artifact])
        .with_ability(Ability::static_ability(StaticAbility::indestructible()))
        .build();
    let y = g.create_object_from_definition(&relic, A, Zone::Battlefield);
    let (m, ts) = match name {
        "Season of Gathering" => (vec![0, 2], vec![]),
        "Season of Loss" => (vec![0, 1], vec![]),
        "Season of Weaving" => (vec![1, 2], vec![]),
        "Cosmium Confluence" => (vec![0, 1, 1], vec![]),
        "Collective Resistance" => (vec![0, 2], vec![Object(x), Object(x)]),
        "Eldrazi Confluence" => (vec![0, 1, 2], vec![Object(x), Object(x)]),
        "Fiery Confluence" => (vec![0, 2, 2], vec![Object(x), Object(y)]),
        "Unite the Coalition" => (
            vec![0, 1, 1, 1, 4],
            vec![Object(x), Player(A), Player(A), Player(A), Object(x)],
        ),
        _ => unreachable!(),
    };
    let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
    put(
        &mut g,
        StackEntry::new(id, A).with_chosen_modes(Some(m)),
        &c.def,
        ts,
    );
    resolve_stack_entry_with(&mut g, &mut First)
        .unwrap()
        .expect_complete();
    match name {
        "Season of Gathering" => assert_eq!(g.player(A).unwrap().hand.len(), 3),
        "Season of Loss" => assert_eq!(g.player(A).unwrap().hand.len(), 1),
        "Season of Weaving" => {
            assert!(
                g.player(A)
                    .unwrap()
                    .hand
                    .contains(&g.find_object_by_stable_id(stable).unwrap())
            );
            assert_eq!(g.battlefield.len(), 1);
            assert_eq!(
                g.object(g.battlefield[0]).unwrap().kind,
                ironsmith::ObjectKind::Token
            );
        }
        "Cosmium Confluence" => {
            let cave = *g
                .battlefield
                .iter()
                .find(|&&id| g.object(id).unwrap().name == "Tunnel")
                .unwrap();
            assert_eq!(g.counter_count(cave, CounterType::PlusOnePlusOne), 6);
        }
        "Collective Resistance" => assert!(
            g.player(A)
                .unwrap()
                .graveyard
                .contains(&g.find_object_by_stable_id(stable).unwrap())
        ),
        "Eldrazi Confluence" => {
            let now = g.find_object_by_stable_id(stable).unwrap();
            assert_ne!(now, x);
            assert!(g.is_tapped(now));
            assert_eq!(g.calculated_power(now), Some(2));
            assert_eq!(g.battlefield.len(), 3);
        }
        "Fiery Confluence" => {
            assert!(!g.battlefield.contains(&x));
            let mut q = TriggerQueue::new();
            ironsmith::game_loop::try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            assert_eq!(
                q.entries.iter().filter(|t| t.source == x).count(),
                1,
                "damage precedes destruction"
            );
        }
        "Unite the Coalition" => {
            let now = g.find_object_by_stable_id(stable).unwrap();
            assert!(
                g.is_phased_out(x),
                "after phase, draw ×3, destroy: zone {:?}, cards drawn {}",
                g.object(now).unwrap().zone,
                g.player(A).unwrap().hand.len()
            );
            assert_eq!(g.player(A).unwrap().hand.len(), 3);
        }
        _ => unreachable!(),
    }
}
fn discount(c: &Case) {
    use Target::{Object, Player};
    use ironsmith::{
        PriorityLoopState, PriorityResponse,
        decision::GameProgress,
        decisions::context::DecisionContext,
        game_loop::{
            apply_decision_context_with_dm as automatic, apply_priority_response_with_dm as answer,
        },
    };
    for less in [false, true] {
        let mut g = game();
        if less {
            g.create_object_from_definition(&card("Helm of Awakening"), B, Zone::Battlefield);
        }
        let x = creature(&mut g, "Subject", 2, 6);
        let (generic, colored, targets) = match c.name.as_str() {
            "Blessed Alliance" => (3, "w", vec![Player(A), Object(x)]),
            "Borrowed Grace" => (3, "ww", vec![]),
            "Borrowed Hostility" => (3, "r", vec![Object(x), Object(x)]),
            "Borrowed Malevolence" => (2, "b", vec![Object(x), Object(x)]),
            "Collective Defiance" => (2, "rr", vec![Player(B), Object(x)]),
            "Savage Alliance" => (3, "r", vec![Player(A), Object(x)]),
            _ => unreachable!(),
        };
        fund(&mut g, colored);
        fund(&mut g, &generic.to_string());
        let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
        let a = compute_legal_actions(&g, A)
            .unwrap()
            .into_iter()
            .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id))
            .unwrap();
        let mut state = PriorityLoopState::new(g.players_in_game());
        let mut q = TriggerQueue::new();
        let mut progress = answer(
            &mut g,
            &mut q,
            &mut state,
            &PriorityResponse::PriorityAction(a),
            &mut First,
        )
        .unwrap();
        for _ in 0..24 {
            if state.pending_cast.is_none() && state.pending_method_selection.is_none() {
                break;
            }
            let GameProgress::NeedsDecisionCtx(ctx) = progress else {
                panic!("announcement interrupted")
            };
            let reply = match &ctx {
                DecisionContext::Modes(_) => Some(PriorityResponse::Modes(vec![0, 1])),
                DecisionContext::Targets(_) => Some(PriorityResponse::Targets(targets.clone())),
                _ => None,
            };
            progress = if let Some(r) = reply {
                answer(&mut g, &mut q, &mut state, &r, &mut First)
            } else {
                automatic(&mut g, &mut q, &mut state, &ctx, &mut First)
            }
            .unwrap();
        }
        assert_eq!(g.stack[0].chosen_modes, Some(vec![0, 1]));
        assert_eq!(g.player(A).unwrap().mana_pool.total(), u32::from(less));
    }
}
pub(super) fn run(c: &Case) {
    let (key, price) = c.scenario.split_once(':').unwrap_or((&c.scenario, ""));
    match key {
        "upkeep" => upkeep(c),
        "copies" => copies(c),
        "mill" => mill(c),
        "illegal" => illegal(c),
        "order" => order(c),
        "discount" => discount(c),
        "shield" | "timing" | "price" | "snapshot" => overload(c, key, price),
        _ => unreachable!(),
    }
}
