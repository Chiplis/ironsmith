//! Evoke casts and the stack windows surrounding triggered abilities.
use super::*;
use ironsmith::{
    Ability, AbilityKind, CastingMethod, ChooseSpec, Effect, EffectContext, LegalAction, ManaCost,
    ManaSymbol, ObjectFilter, PlayerFilter, PriorityLoopState, PriorityResponse, StackEntry,
    StaticAbility, Step, Subtype, Supertype, Target, TriggerEvent, TriggerQueue,
    UnifiedObjectSnapshot, Value, compute_legal_actions,
    decision::{
        GameProgress, SelectFirstDecisionMaker as First,
        calculate_effective_mana_cost_for_casting_method as quote, spell_mana_cost_for_cast,
    },
    events::{BecomesTargetedEvent, SpellCastEvent},
    execute_effect,
    game_loop::{
        CastStage, apply_decision_context_with_dm, apply_priority_response_with_dm,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    static_abilities::{CostIncrease, CostReduction},
    triggers::Trigger,
};
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn stack(g: &mut GameState, q: &mut TriggerQueue) {
    put_triggers_on_stack_with_dm(g, q, &mut First).unwrap();
}
fn probe(ty: CardType) -> CardDefinition {
    let d = CardDefinitionBuilder::new(CardId::new(), "Marker")
        .card_types(vec![ty])
        .mana_cost(ManaCost::from_generic(0));
    if ty == CardType::Creature {
        d.power_toughness(PowerToughness::fixed(2, 5)).build()
    } else {
        d.build()
    }
}
fn response(g: &mut GameState) {
    g.turn.priority_player = Some(A);
    let d = probe(CardType::Instant);
    let card = g.create_object_from_definition(&d, A, Zone::Hand);
    assert!(
        compute_legal_actions(g, A)
            .unwrap()
            .iter()
            .any(|act| matches!(act,LegalAction::CastSpell{spell_id,..} if *spell_id==card))
    );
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
    announce_with_queue(g, a);
    assert_eq!(g.stack.len(), 1);
}
fn announce_with_queue(g: &mut GameState, a: LegalAction) -> TriggerQueue {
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
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    q
}

// Resolve pending triggers at their own priority windows. Otherwise entry
// triggers join the delayed trigger and the original's blitz draw can be
// mistaken for a draw caused by the copy.

fn modifier(g: &mut GameState, tax: bool, amount: i32) {
    let amount = Value::Fixed(amount);
    let ability = if tax {
        StaticAbility::new(CostIncrease::new(ObjectFilter::default(), amount))
    } else {
        StaticAbility::new(CostReduction::new(ObjectFilter::default(), amount))
    };
    let d = CardDefinitionBuilder::new(CardId::new(), if tax { "Tax" } else { "Discount" })
        .card_types(vec![CardType::Enchantment])
        .with_ability(Ability::static_ability(ability))
        .build();
    g.create_object_from_definition(&d, B, Zone::Battlefield);
}
fn costs(c: &Case) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, A));
    let route = c.def.alternative_casts.first().unwrap();
    let method = CastingMethod::Alternative(0);
    g.object_mut(id).unwrap().cast_alternative_method = Some(Box::new(route.clone()));
    let price = spell_mana_cost_for_cast(&g, A, g.object(id).unwrap(), &method, Zone::Hand)
        .unwrap_or_else(ManaCost::new);
    let value = c.def.card.mana_cost.as_ref().unwrap().mana_value();
    for n in [0, 2, 1] {
        if n != 0 {
            modifier(&mut g, n == 2, n);
        }
        let actual = quote(&g, A, g.object(id).unwrap(), &price, &method);
        assert_eq!(
            actual.generic_mana_total(),
            price.generic_mana_total() + n as u32
        );
        assert_eq!(
            UnifiedObjectSnapshot::from_object_id(&g, id)
                .unwrap()
                .mana_value(),
            value
        );
    }
}
fn evoke(c: &Case, mode: &str, cost: &str) {
    let mut g = game();
    let card = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let stable = g.object(card).unwrap().stable_id;
    let mana = c.def.card.mana_cost.as_ref().unwrap().mana_value();
    let helper = creature(&mut g, "Ally", 2, 7);
    if mode == "free" {
        let free = Effect::may_cast_matching_spell_without_paying_mana_cost(
            PlayerFilter::You,
            // A hand-zone grant on the single card in hand.
            ObjectFilter::default(),
            Zone::Hand,
        );
        execute_effect(
            &mut g,
            &free,
            &mut EffectContext::new(helper, A, &mut First),
        )
        .unwrap();
        assert_eq!(g.stack.len(), 1);
        resolve(&mut g);
        assert!(
            g.battlefield
                .contains(&g.find_object_by_stable_id(stable).unwrap())
        );
        assert!(pending(&mut g).entries.is_empty());
    } else {
        let mut natural = g.clone();
        let _ = natural
            .move_object_with_etb_processing(card, Zone::Battlefield)
            .unwrap();
        let normal = natural.find_object_by_stable_id(stable).unwrap();
        assert!(natural.battlefield.contains(&normal));
        if mode != "order" {
            assert!(
                !pending(&mut natural)
                    .entries
                    .iter()
                    .any(|e| e.source == normal)
            );
        }
        if cost == "pitch" {
            g.create_object_from_definition(&c.def, A, Zone::Hand);
        } else {
            fund(&mut g, cost);
        }
        if mode == "timing" {
            g.turn.active_player = B;
            let flash = matches!(c.name.as_str(), "Offalsnout");
            assert_eq!(alternate(&g, card).is_some(), flash);
            g.turn.active_player = A;
        }
        if mode == "reduced" {
            let generic = cost
                .split('}')
                .next()
                .unwrap()
                .trim_start_matches('{')
                .parse::<u32>()
                .unwrap_or(0);
            if generic > 0 {
                modifier(&mut g, false, generic as i32);
                g.player_mut(A).unwrap().mana_pool = Default::default();
                fund(&mut g, cost.split_once('}').unwrap().1);
            }
        }
        let a = alternate(&g, card).expect("evoke offered");
        announce(&mut g, a);
        let spell = g.stack[0].object_id;
        assert_eq!(
            UnifiedObjectSnapshot::from_object_id(&g, spell)
                .unwrap()
                .mana_value(),
            mana
        );
        if mode == "order" {
            for ty in [
                CardType::Land,
                CardType::Artifact,
                CardType::Enchantment,
                CardType::Creature,
            ] {
                g.create_object_from_definition(&probe(ty), B, Zone::Battlefield);
            }
            g.create_object_from_definition(&probe(CardType::Creature), A, Zone::Graveyard);
            for _ in 0..4 {
                g.create_object_from_definition(&probe(CardType::Land), A, Zone::Library);
            }
            resolve(&mut g);
            let id = g.find_object_by_stable_id(stable).unwrap();
            let mut q = pending(&mut g);
            q.entries.retain(|e| e.source == id);
            assert_eq!(q.entries.len(), 2, "sacrifice plus ordinary entry");
            let mut survived = vec![];
            for order in [[0, 1], [1, 0]] {
                let mut h = g.clone();
                for i in order {
                    let mut single = TriggerQueue::new();
                    single.add(q.entries[i].clone());
                    stack(&mut h, &mut single);
                }
                assert_eq!(h.stack.len(), 2);
                resolve(&mut h);
                assert_eq!(h.stack.len(), 1);
                survived.push(h.battlefield.contains(&id));
                response(&mut h);
                resolve(&mut h);
                assert!(!h.battlefield.contains(&id));
            }
            assert_ne!(survived[0], survived[1]);
        } else {
            for change in if mode == "control" {
                vec![1, 2]
            } else {
                vec![0]
            } {
                let mut h = g.clone();
                if change == 1 {
                    // Let an actual spell perform the change, preserving the
                    // distinction between owner, caster and controller.
                    thread_local! {static STEAL:CardDefinition=super::subject(&json!({"route":"aethersnatch","faces":["Aethersnatch"]})).remove(0);}
                    let response =
                        STEAL.with(|d| h.create_object_from_definition(d, B, Zone::Stack));
                    h.push_to_stack(
                        StackEntry::new(response, B).with_targets(vec![Target::Object(spell)]),
                    );
                    resolve(&mut h);
                    assert_eq!(h.stack.last().unwrap().controller, B);
                    assert_eq!(h.current_controller(spell), Some(B));
                }
                resolve(&mut h);
                let id = h.find_object_by_stable_id(stable).unwrap();
                assert_eq!(
                    h.current_controller(id),
                    Some(if change == 1 { B } else { A })
                );
                let mut q = pending(&mut h);
                q.entries.retain(|e| e.source == id);
                assert_eq!(q.entries.len(), 1);
                stack(&mut h, &mut q);
                if change == 2 {
                    h.set_current_controller(id, B).unwrap();
                    assert_eq!(h.current_controller(id), Some(B));
                }
                response(&mut h);
                resolve(&mut h);
                assert_eq!(
                    h.object(h.find_object_by_stable_id(stable).unwrap())
                        .unwrap()
                        .zone,
                    Zone::Graveyard
                );
                if mode == "control" {
                    let leaves = pending(&mut h);
                    assert_eq!(leaves.entries.len(), 1);
                    assert_eq!(leaves.entries[0].controller, B);
                }
            }
        }
    }
}
fn recruit(c: &Case) {
    for nonland in [false, true] {
        let mut g = game();
        let draw = probe(if nonland {
            CardType::Creature
        } else {
            CardType::Land
        });
        g.create_object_from_definition(&draw, A, Zone::Library);
        if c.id == 61089 {
            let target = g.create_object_from_definition(&probe(CardType::Instant), B, Zone::Stack);
            g.push_to_stack(StackEntry::new(target, B));
            let src = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.push_to_stack(StackEntry::new(src, A).with_targets(vec![Target::Object(target)]));
        } else {
            let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            let program = c
                .def
                .abilities
                .iter()
                .filter_map(|a| match &a.kind {
                    AbilityKind::Triggered(t) => Some(t.effects.clone()),
                    _ => None,
                })
                .nth(usize::from(c.id == 10397))
                .expect("recruit trigger");
            g.push_to_stack(StackEntry::ability(src, A, program));
        }
        assert_eq!(g.player(A).unwrap().library.len(), 1);
        assert!(g.player(A).unwrap().graveyard.is_empty());
        resolve(&mut g);
        assert!(g.stack.is_empty());
        assert!(g.player(A).unwrap().library.is_empty() && g.player(A).unwrap().hand.is_empty());
        assert_eq!(
            g.player(A).unwrap().graveyard.len(),
            1 + usize::from(c.id == 61089)
        );
        assert_eq!(
            g.battlefield
                .iter()
                .filter(
                    |&&x| g.object(x).unwrap().kind == ironsmith::object::ObjectKind::Token
                        && g.current_has_subtype(x, Subtype::Soldier)
                        && g.current_has_subtype(x, Subtype::Human)
                )
                .count(),
            usize::from(nonland)
        );
    }
}
fn entry(c: &Case) {
    for enabled in [false, true] {
        let mut g = game();
        let observer = CardDefinitionBuilder::new(CardId::new(), "Observer")
            .card_types(vec![CardType::Creature])
            .supertypes(vec![Supertype::Legendary])
            .subtypes(vec![
                Subtype::Wolf,
                Subtype::Dwarf,
                Subtype::Ally,
                Subtype::Ninja,
                Subtype::Elemental,
            ])
            .power_toughness(PowerToughness::fixed(2, 3))
            .with_ability(Ability::triggered(
                Trigger::enters_battlefield(ObjectFilter::creature(), None),
                vec![Effect::gain_life(1)],
            ))
            .build();
        let id = g.create_object_from_definition(&observer, A, Zone::Battlefield);
        if enabled {
            let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            if c.id == 6236 {
                g.grant_enduring_story(A);
            }
            if c.id == 75741 {
                assert!(
                    g.attach_object_to_target(src, ironsmith::object::AttachmentTarget::Object(id))
                );
            }
        }
        let card = g.create_object_from_definition(&probe(CardType::Creature), A, Zone::Hand);
        g.refresh_continuous_state().unwrap();
        pending(&mut g);
        let commit = g
            .move_object_with_etb_processing(card, Zone::Battlefield)
            .unwrap();
        assert!(!commit.pending && commit.programs.is_empty());
        let mut q = pending(&mut g);
        q.entries.retain(|e| e.source == id);
        let n = if !enabled {
            1
        } else if matches!(c.id, 17934 | 31907 | 68877 | 69225) {
            0
        } else {
            2
        };
        assert_eq!(q.entries.len(), n);
        stack(&mut g, &mut q);
        for _ in 0..n {
            resolve(&mut g);
        }
        assert_eq!(g.player(A).unwrap().life, 20 + n as i32);
    }
}
fn controller(c: &Case) -> CardDefinition {
    if c.scenario.starts_with("shared:") {
        super::subject(&json!({"route":"disallow","faces":["Disallow"]})).remove(0)
    } else if c.name.starts_with("Emerald Dragon") {
        c.faces[1].clone()
    } else {
        c.faces[0].clone()
    }
}
fn counter(c: &Case) {
    let d = controller(c);
    let mut g = game();
    g.turn.active_player = B;
    let delayed = c.scenario.ends_with("delayed");
    if delayed {
        let pact =
            super::subject(&json!({"route":"pact-of-the-titan","faces":["Pact of the Titan"]}));
        let p = g.create_object_from_definition(&pact[0], B, Zone::Stack);
        g.push_to_stack(StackEntry::new(p, B));
        resolve(&mut g);
        g.next_turn();
        g.next_turn();
    } else {
        let source = CardDefinitionBuilder::new(CardId::new(), "Witness")
            .card_types(vec![CardType::Enchantment])
            .with_ability(Ability::triggered(
                Trigger::beginning_of_upkeep(PlayerFilter::You),
                vec![Effect::gain_life(3)],
            ))
            .with_tap_ability(vec![Effect::gain_life(2)])
            .build();
        g.create_object_from_definition(&source, B, Zone::Battlefield);
    }
    let at_upkeep = |g: &mut GameState| {
        g.turn.phase = Phase::Beginning;
        g.turn.step = Some(Step::Upkeep);
        let mut q = TriggerQueue::new();
        ironsmith::generate_and_queue_step_triggers(g, &mut q);
        q
    };
    let mut q = at_upkeep(&mut g);
    assert_eq!(q.entries.len(), 1);
    stack(&mut g, &mut q);
    let target = g.stack[0].target_id();
    if !delayed {
        let mut control = g.clone();
        resolve(&mut control);
        assert_eq!(control.player(B).unwrap().life, 23);
    }
    let cast = g.create_object_from_definition(&d, A, Zone::Stack);
    let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
        &g,
        d.spell_effect.as_ref().unwrap(),
        A,
        Some(cast),
        None,
    );
    assert!(
        req.iter()
            .any(|r| r.legal_targets.contains(&Target::Object(target))),
        "live ability must be a legal target"
    );
    let mut answer = StackEntry::new(cast, A).with_targets(vec![Target::Object(target)]);
    answer.target_assignments =
        ironsmith::game_loop::build_target_assignments(&req, &answer.targets, 0).unwrap();
    g.push_to_stack(answer);
    resolve(&mut g);
    assert!(g.stack.is_empty());
    assert_eq!(g.player(B).unwrap().life, 20);
    g.next_turn();
    g.next_turn();
    assert_eq!(at_upkeep(&mut g).entries.len(), usize::from(!delayed));
}
fn wizard(c: &Case) {
    let mut g = game();
    let d = if c.id == 44167 {
        c.def.clone()
    } else {
        super::subject(&json!({"route":"mysidian-elder","faces":["Mysidian Elder"]})).remove(0)
    };
    let card = g.create_object_from_definition(&d, A, Zone::Hand);
    let commit = g
        .move_object_with_etb_processing(card, Zone::Battlefield)
        .unwrap();
    assert!(!commit.pending && commit.programs.is_empty());
    let mut q = pending(&mut g);
    stack(&mut g, &mut q);
    resolve(&mut g);
    let wizard = *g
        .battlefield
        .iter()
        .find(|&&x| {
            g.current_has_subtype(x, Subtype::Wizard)
                && g.object(x).unwrap().kind == ironsmith::ObjectKind::Token
        })
        .unwrap();
    let spell = g.create_object_from_definition(&probe(CardType::Instant), A, Zone::Stack);
    g.push_to_stack(StackEntry::new(spell, A));
    let event = TriggerEvent::new_with_provenance(
        SpellCastEvent::from_completed_cast(spell, A, Zone::Hand, &g),
        Default::default(),
    );
    g.queue_trigger_event(event.provenance(), event);
    let mut q = pending(&mut g);
    q.entries.retain(|e| e.source == wizard);
    assert_eq!(q.entries.len(), 1);
    stack(&mut g, &mut q);
    for remove in [false, true] {
        let mut h = g.clone();
        if remove {
            remove_spell(&mut h, spell);
        }
        resolve(&mut h);
        assert_eq!(h.player(B).unwrap().life, 19);
        assert_eq!(h.stack.len(), usize::from(!remove));
    }
}
fn remove_spell(g: &mut GameState, id: ObjectId) {
    let source = g.new_object_id();
    g.push_to_stack(StackEntry::ability(
        source,
        B,
        vec![Effect::counter(ChooseSpec::SpecificObject(id))],
    ));
    resolve(g);
    assert!(!g.stack.iter().any(|e| e.object_id == id));
}
fn valiant(c: &Case, g: &mut GameState, observer: ObjectId) {
    // Announce a real spell so the engine captures the first-target history.
    // A noncreature spell also triggers Emberheart Challenger's prowess.
    let d = CardDefinitionBuilder::new(CardId::new(), "Tap witness")
        .card_types(vec![CardType::Instant])
        .mana_cost(ManaCost::new())
        .with_spell_effect(vec![Effect::tap(ChooseSpec::target(ChooseSpec::Object(
            ObjectFilter::specific(observer).in_zone(Zone::Battlefield),
        )))])
        .build();
    let hand = g.create_object_from_definition(&d, A, Zone::Hand);
    let action = compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==hand))
        .unwrap();
    let mut q = announce_with_queue(g, action);
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    stack(g, &mut q);
    let n = if c.id == 20264 { 2 } else { 1 };
    let cause = g.stack[0].object_id;
    assert_eq!(g.stack[0].targets, vec![Target::Object(observer)]);
    assert_eq!(g.stack.len(), n + 1);
    assert!(
        g.stack[1..]
            .iter()
            .all(|t| t.is_ability && t.object_id == observer)
    );
    for remove in [false, true] {
        let mut h = g.clone();
        if remove {
            remove_spell(&mut h, cause);
        }
        for _ in 0..n {
            resolve(&mut h);
        }
        assert_eq!(h.stack.len(), usize::from(!remove));
        if c.id == 20264 {
            assert_eq!(h.exile.len(), 1);
        } else if c.id == 44153 {
            assert!(!h.battlefield.contains(&observer));
            assert_eq!(
                h.battlefield
                    .iter()
                    .filter(|&&id| h.current_has_subtype(id, Subtype::Construct))
                    .count(),
                4
            );
        } else {
            assert_eq!(h.counter_count(observer, CounterType::PlusOnePlusOne), 1);
        }
        if !remove {
            assert_eq!(h.stack[0].object_id, cause);
            if c.id != 44153 {
                assert!(!h.is_tapped(observer));
                resolve(&mut h);
                assert!(h.is_tapped(observer));
            }
        }
    }
}
fn before(c: &Case) {
    let mut g = game();
    let d = if c.id == 30725 { &c.faces[1] } else { &c.def };
    let observer = g.create_object_from_definition(d, A, Zone::Battlefield);
    let other = creature(&mut g, "Companion", 2, 3);
    g.create_object_from_definition(&probe(CardType::Creature), B, Zone::Battlefield);
    for p in [A, B] {
        for _ in 0..6 {
            g.create_object_from_definition(&probe(CardType::Land), p, Zone::Library);
        }
    }
    if matches!(c.id, 20264 | 30235 | 57365 | 44153) {
        return valiant(c, &mut g, observer);
    }
    let who = if matches!(
        c.id,
        1816 | 5533
            | 9245
            | 30724
            | 30725
            | 40234
            | 42342
            | 43174
            | 45118
            | 47740
            | 47741
            | 48265
            | 49559
            | 58195
            | 65569
            | 65572
            | 74259
    ) {
        B
    } else {
        A
    };
    if matches!(c.id, 8648 | 27044) {
        g.turn.active_player = B;
    }
    if matches!(c.id, 6966 | 71533) {
        g.tap(observer);
        g.remove_summoning_sickness(observer);
    }
    let spell = match c.id {
        19515 | 25897 => {
            let f = super::subject(
                &json!({"route":"bonecrusher-giant-stomp","faces":["Bonecrusher Giant","Stomp"]}),
            );
            for face in &f {
                g.register_linked_face_definition(face);
            }
            f[0].clone()
        }
        16170 | 76037 => CardDefinitionBuilder::new(CardId::new(), "Knight")
            .card_types(vec![CardType::Creature])
            .subtypes(vec![Subtype::Knight, Subtype::Merfolk])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build(),
        _ => CardDefinitionBuilder::new(CardId::new(), "Cause")
            .card_types(vec![CardType::Instant])
            .mana_cost(if c.id == 49559 {
                ManaCost::from_generic(0)
            } else {
                ManaCost::from_symbols(vec![match c.id {
                    2336 => ManaSymbol::White,
                    16467 => ManaSymbol::Black,
                    18169 => ManaSymbol::Red,
                    _ => ManaSymbol::Blue,
                }])
            })
            .build(),
    };
    let cause = g.create_object_from_definition(&spell, who, Zone::Stack);
    let target = if matches!(c.id, 57153 | 58195) {
        other
    } else {
        observer
    };
    let targeted = c.scenario == "target" || c.id == 2391;
    g.push_to_stack(StackEntry::new(cause, who).with_targets(if targeted {
        vec![Target::Object(target)]
    } else {
        vec![]
    }));
    let event = TriggerEvent::new_with_provenance(
        SpellCastEvent::from_completed_cast(cause, who, Zone::Hand, &g),
        Default::default(),
    );
    g.queue_trigger_event(event.provenance(), event);
    if targeted {
        let e = TriggerEvent::new_with_provenance(
            BecomesTargetedEvent::from_stack_entry(Target::Object(target), &g.stack[0]),
            Default::default(),
        );
        g.queue_trigger_event(e.provenance(), e);
    }
    let mut q = pending(&mut g);
    q.entries.retain(|e| e.source == observer);
    assert_eq!(q.entries.len(), 1, "trigger from the named observer");
    stack(&mut g, &mut q);
    assert_eq!(g.stack.len(), 2);
    assert_eq!(g.stack[0].object_id, cause);
    assert_eq!(g.stack[1].object_id, observer);
    for remove in [false, true] {
        let mut h = g.clone();
        if remove {
            remove_spell(&mut h, cause);
        }
        resolve(&mut h);
        assert_eq!(h.stack.len(), usize::from(!remove));
        if !remove {
            assert_eq!(h.stack[0].object_id, cause);
            response(&mut h);
        }
        match c.id {
            6966 | 71533 => assert!(!h.is_tapped(observer)),
            8648 | 43174 | 66019 => {
                assert_eq!(h.counter_count(observer, CounterType::PlusOnePlusOne), 1)
            }
            28164 | 59687 => assert!(!h.battlefield.contains(&observer)),
            2336 | 16467 | 18169 | 27811 => assert_eq!(h.player(A).unwrap().life, 21),
            40234 => assert_eq!(h.player(B).unwrap().life, 19),
            42342 => assert_eq!(h.player(B).unwrap().life, 18),
            1816 | 5533 | 19515 | 27044 | 27495 | 30724 | 45118 | 45595 | 49559 | 57153 | 58195
            | 74959 => assert_eq!(h.player(A).unwrap().hand.len(), 1 + usize::from(!remove)),
            30725 | 60702 | 74259 => {
                assert_eq!(h.player(A).unwrap().hand.len(), 2 + usize::from(!remove))
            }
            _ => {}
        }
    }
}
fn sacrifice_later(c: &Case) {
    let mut g = game();
    let arms = c.id == 3555;
    let raid = c.id == 32616;
    let zone = if arms {
        Zone::Hand
    } else if raid {
        Zone::Library
    } else {
        Zone::Graveyard
    };
    let subject = g.create_object_from_definition(
        &probe(if arms {
            CardType::Artifact
        } else {
            CardType::Creature
        }),
        A,
        zone,
    );
    let stable = g.object(subject).unwrap().stable_id;
    if arms || raid {
        if raid {
            g.turn.phase = Phase::Ending;
            g.turn.step = Some(Step::End);
        }
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let program = c
            .def
            .abilities
            .iter()
            .find_map(|a| match &a.kind {
                AbilityKind::Activated(a) => Some(a.effects.clone()),
                _ => None,
            })
            .unwrap();
        g.push_to_stack(StackEntry::ability(src, A, program));
    } else {
        g.turn.active_player = B;
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareBlockers);
        let spell = g.create_object_from_definition(&c.def, A, Zone::Stack);
        g.push_to_stack(
            StackEntry::new(spell, A)
                .with_x(1)
                .with_targets(vec![Target::Object(subject)]),
        );
    }
    resolve(&mut g);
    let id = g.find_object_by_stable_id(stable).unwrap();
    assert!(g.battlefield.contains(&id));
    if raid {
        g.next_turn();
        assert!(g.battlefield.contains(&id));
    }
    for mode in 0..if arms { 3 } else { 2 } {
        let mut h = g.clone();
        if mode == 1 {
            h.set_current_controller(id, B).unwrap();
        }
        if mode == 2 {
            let ex = h.move_object_by_effect(id, Zone::Exile).unwrap();
            h.move_object_by_effect(ex, Zone::Battlefield).unwrap();
        }
        h.turn.phase = Phase::Ending;
        h.turn.step = Some(Step::End);
        let mut q = TriggerQueue::new();
        ironsmith::generate_and_queue_step_triggers(&mut h, &mut q);
        if mode == 0 {
            assert_eq!(q.entries.len(), 1);
        }
        stack(&mut h, &mut q);
        while !h.stack.is_empty() {
            resolve(&mut h);
        }
        let current = h.find_object_by_stable_id(stable).unwrap();
        assert_eq!(
            h.object(current).unwrap().zone,
            if mode == 0 {
                Zone::Graveyard
            } else {
                Zone::Battlefield
            }
        );
        if mode == 1 {
            h.set_current_controller(current, A).unwrap();
            h.next_turn();
            h.turn.phase = Phase::Ending;
            h.turn.step = Some(Step::End);
            ironsmith::generate_and_queue_step_triggers(&mut h, &mut q);
            assert!(q.entries.is_empty());
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "quote" => costs(c),
        "sacrifice_later" => sacrifice_later(c),
        "recruit" => recruit(c),
        "entry" => entry(c),
        "shared:recognize" | "counter" | "delayed" | "shared:delayed" => counter(c),
        "cast" | "target" => before(c),
        "wizard" | "shared:wizard" => wizard(c),
        k => {
            let (mode, cost) = k.split_once(':').unwrap();
            evoke(c, mode, cost);
        }
    }
}
