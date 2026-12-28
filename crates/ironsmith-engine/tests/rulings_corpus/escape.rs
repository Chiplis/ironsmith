//! Graveyard casting through normal priority actions, including real discard,
//! exile, life and sacrifice prices. "shared:" labels a representative card.
use super::*;
use ironsmith::decision::{GameProgress, SelectFirstDecisionMaker};
use ironsmith::game_loop::{
    apply_decision_context_with_dm as answer, apply_priority_response_with_dm as respond,
    resolve_stack_entry,
};
use ironsmith::grant_registry::{GrantSource, PlayFromConstraints};
use ironsmith::{
    CastingMethod, ChooseSpec, ColorSet, Effect, LegalAction, ManaSymbol, PriorityLoopState,
    PriorityResponse, StackEntry, Subtype, TotalCost, TriggerQueue, UnifiedObjectSnapshot,
};

fn offers(g: &GameState, id: ObjectId) -> Vec<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
        .collect()
}

fn cast(g: &mut GameState, id: ObjectId, action: LegalAction) -> ObjectId {
    let stable = g.object(id).unwrap().stable_id;
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut q = TriggerQueue::new();
    let mut dm = SelectFirstDecisionMaker;
    let mut progress = respond(
        g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(action),
        &mut dm,
    )
    .unwrap();
    for _ in 0..40 {
        if state.pending_cast.is_none() && state.pending_method_selection.is_none() {
            break;
        }
        let spell = g.find_object_by_stable_id(stable).unwrap();
        assert_eq!(
            g.object(spell).unwrap().zone,
            Zone::Stack,
            "already on stack during announcement"
        );
        let GameProgress::NeedsDecisionCtx(ctx) = progress else {
            panic!("cast did not complete")
        };
        progress = answer(g, &mut q, &mut state, &ctx, &mut dm).unwrap();
    }
    assert!(state.pending_cast.is_none() && state.pending_method_selection.is_none());
    let spell = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.stack.last().unwrap().object_id, spell);
    assert_eq!(g.object(spell).unwrap().zone, Zone::Stack);
    spell
}

fn pass_both(g: &mut GameState) {
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut q = TriggerQueue::new();
    g.turn.priority_player = Some(A);
    for player in [A, B] {
        assert_eq!(g.turn.priority_player, Some(player));
        respond(
            g,
            &mut q,
            &mut state,
            &PriorityResponse::PriorityAction(LegalAction::PassPriority),
            &mut SelectFirstDecisionMaker,
        )
        .unwrap();
    }
    assert!(g.stack.is_empty());
    assert_eq!(g.turn.priority_player, Some(A));
}

fn fund(g: &mut GameState, cost: &str) {
    use ManaSymbol::*;
    for pip in cost.bytes() {
        let mana = match pip {
            b'W' => White,
            b'U' => Blue,
            b'B' => Black,
            b'R' => Red,
            b'G' => Green,
            b'C' => Colorless,
            _ => panic!("unexpected mana"),
        };
        g.player_mut(A).unwrap().mana_pool.add(mana, 1);
    }
}

fn selected(g: &GameState, id: ObjectId) -> LegalAction {
    let actions = offers(g, id);
    assert_eq!(actions.len(), 1, "one cast route expected: {actions:?}");
    actions.into_iter().next().unwrap()
}

fn shared(name: &str, route: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":route,"faces":[name]})).remove(0)
}

pub(super) fn run(c: &Case) {
    let representative = c.scenario.starts_with("shared:");
    let mut parts = c.scenario.trim_start_matches("shared:").split(':');
    let kind = parts.next().unwrap();
    let rule = parts.next().unwrap();
    let instant = parts.next() == Some("i");
    let cost = parts.next().unwrap();
    let exile: usize = parts.next().unwrap_or("0").parse().unwrap();
    let mut def = if representative {
        match kind {
            "escape" => shared("Underworld Charger", "underworld-charger"),
            "jump" => shared("Radical Idea", "radical-idea"),
            "flash" if instant => shared("Think Twice", "think-twice"),
            "flash" => shared("Faithless Looting", "faithless-looting"),
            _ => panic!("unknown representative"),
        }
    } else {
        c.def.clone()
    };
    let mut g = game();
    if !representative {
        for face in &c.faces {
            g.register_linked_face_definition(face);
        }
    }
    if rule == "extra" {
        // A mandatory price remains payable with escape.
        def.additional_cost = TotalCost::from_cost(ironsmith::costs::Cost::life(3));
    }
    if rule == "choices" {
        // Add a second escape permission to the actual card. It costs the
        // same mana but exiles just one other card instead of the printed N.
        let other = CardDefinitionBuilder::new(CardId::new(), "Second permission")
            .escape(
                def.alternative_casts
                    .iter()
                    .find_map(|m| match m {
                        ironsmith::AlternativeCastingMethod::Escape {
                            cost: Some(cost), ..
                        } => Some(cost.clone()),
                        _ => None,
                    })
                    .unwrap(),
                1,
            )
            .build();
        def.alternative_casts.extend(other.alternative_casts);
    }
    let body = CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Creature, CardType::Artifact])
        .color_indicator(ColorSet::WHITE)
        .power_toughness(PowerToughness::fixed(3, 4))
        .build();
    let land = CardDefinitionBuilder::new(CardId::new(), "Discardable Mountain")
        .card_types(vec![CardType::Land])
        .subtypes(vec![Subtype::Mountain])
        .build();
    let source = g.create_object_from_definition(&body, A, Zone::Battlefield);
    for _ in 0..3 {
        g.create_object_from_definition(&body, A, Zone::Battlefield);
    }
    let enemy = g.create_object_from_definition(&body, B, Zone::Battlefield);
    g.tap(enemy);
    g.create_object_from_definition(&body, B, Zone::Graveyard);
    g.create_object_from_definition(&land, A, Zone::Battlefield);
    if kind != "escape" {
        g.create_object_from_definition(&body, A, Zone::Graveyard);
    }
    // Both cards cascade on cast. Supply a known miss so the trigger can
    // resolve normally without adding a second spell to the scenario.
    let cascade = matches!(c.name.as_str(), "Bloodbraid Challenger" | "Throes of Chaos");
    if rule != "priority" {
        for _ in 0..5 {
            g.create_object_from_definition(if cascade { &land } else { &body }, A, Zone::Library);
        }
    }
    fund(&mut g, cost);
    if rule == "exile" {
        fund(&mut g, "WWWWWUUUUUBBBBBRRRRRGGGGGCCCCCCCC");
        let id = g.create_object_from_definition(&def, A, Zone::Exile);
        assert!(offers(&g, id).is_empty());
        g.effect_store.grant_registry.grant_play_from_to_card(
            id,
            Zone::Exile,
            A,
            PlayFromConstraints::default(),
            GrantSource::Effect {
                source_id: source,
                expires_end_of_turn: 2,
            },
        );
        let action = selected(&g, id);
        let spell = cast(&mut g, id, action);
        assert_eq!(
            g.object(spell).unwrap().name,
            def.card.name,
            "only the front half"
        );
        return;
    }
    let id = if rule == "priority" {
        for _ in 0..exile {
            g.create_object_from_definition(&body, A, Zone::Graveyard);
        }
        let library = g.create_object_from_definition(&def, A, Zone::Library);
        let stable = g.object(library).unwrap().stable_id;
        g.push_to_stack(StackEntry::ability(source, A, vec![Effect::mill(1)]));
        pass_both(&mut g);
        g.find_object_by_stable_id(stable).unwrap()
    } else {
        g.create_object_from_definition(&def, A, Zone::Graveyard)
    };
    let stable = g.object(id).unwrap().stable_id;
    assert_eq!(g.object(id).unwrap().zone, Zone::Graveyard);
    if kind == "escape" && rule != "priority" {
        for _ in 1..exile {
            g.create_object_from_definition(&body, A, Zone::Graveyard);
        }
        if rule != "choices" {
            assert!(offers(&g, id).is_empty(), "one too few cards to exile");
        }
        g.create_object_from_definition(&body, A, Zone::Graveyard);
    }
    let discard = matches!(kind, "retrace" | "jump");
    if discard {
        assert!(offers(&g, id).is_empty(), "missing discard cost");
        if kind == "retrace" {
            let mut control = g.clone();
            control.create_object_from_definition(&body, A, Zone::Hand);
            assert!(offers(&control, id).is_empty(), "retrace requires a land");
        }
        g.create_object_from_definition(
            if kind == "retrace" { &land } else { &body },
            A,
            Zone::Hand,
        );
    }
    if rule == "choices" {
        let actions = offers(&g, id);
        assert_eq!(actions.len(), 2);
        let mut totals = vec![];
        for action in actions {
            let mut branch = g.clone();
            cast(&mut branch, id, action);
            assert_eq!(branch.player(A).unwrap().mana_pool.total(), 0);
            totals.push(branch.exile.len());
        }
        totals.sort_unstable();
        assert_eq!(totals, [1, exile]);
        return;
    }
    let action = selected(&g, id);
    if rule == "timing" {
        g.turn.active_player = B;
        assert_eq!(!offers(&g, id).is_empty(), instant, "opponent's turn");
        g.turn.active_player = A;
        g.push_to_stack(StackEntry::ability(source, A, vec![Effect::gain_life(1)]));
        assert_eq!(!offers(&g, id).is_empty(), instant, "non-empty stack");
        return;
    }
    if kind == "disturb" {
        let mut hand = g.clone();
        let front = hand.create_object_from_definition(&def, A, Zone::Hand);
        assert!(!offers(&hand, front).iter().any(|a| matches!(
            a,
            LegalAction::CastSpell {
                casting_method: CastingMethod::Alternative(_),
                ..
            }
        )));
    }
    let spell = cast(&mut g, id, action);
    if cascade && matches!(rule, "resolve" | "retry" | "again") {
        // Cascade and its source spell have the same object_id.
        if g.stack.last().is_some_and(|entry| entry.is_ability) {
            resolve_stack_entry(&mut g).unwrap();
        }
        let top = g.stack.last().expect("source spell still waiting");
        assert_eq!(top.object_id, spell);
        assert!(!top.is_ability);
    }
    assert_eq!(
        g.player(A).unwrap().mana_pool.total(),
        0,
        "exact independently budgeted price"
    );
    if discard {
        assert!(g.player(A).unwrap().hand.is_empty());
    }
    if kind == "nonmana" {
        match c.name.as_str() {
            "Lava Dart" | "Cabal Therapy" => assert_eq!(g.battlefield.len(), 5),
            "Dread Return" => assert_eq!(g.battlefield.len(), 3),
            "Battle Screech" | "Group Project" => assert_eq!(
                g.battlefield
                    .iter()
                    .filter(|id| g.current_controller(**id) == Some(A) && g.is_tapped(**id))
                    .count(),
                3
            ),
            _ => panic!("unknown nonmana price"),
        }
    }
    if kind == "life" || rule == "extra" {
        assert_eq!(g.player(A).unwrap().life, 17);
    }
    if kind == "escape" {
        assert_eq!(g.exile.len(), exile);
    }
    if matches!(kind, "disturb" | "aftermath") {
        assert_eq!(g.object(spell).unwrap().name, c.faces[1].card.name);
        if kind == "disturb" {
            assert_eq!(
                UnifiedObjectSnapshot::from_object_id(&g, spell)
                    .unwrap()
                    .mana_value(),
                def.card.mana_value()
            );
        }
    }
    if matches!(rule, "resolve" | "again") {
        if rule == "again" {
            pass_both(&mut g);
        } else {
            // Escape ETB triggers can be waiting above the empty spell stack.
            resolve_stack_entry(&mut g).unwrap();
        }
        let result = g.find_object_by_stable_id(stable).unwrap();
        if g.object(result).unwrap().is_permanent() {
            assert_eq!(g.object(result).unwrap().zone, Zone::Battlefield);
            let gy = g.move_object_by_effect(result, Zone::Graveyard).unwrap();
            assert_eq!(g.object(gy).unwrap().zone, Zone::Graveyard);
        } else {
            assert_eq!(g.object(result).unwrap().zone, Zone::Graveyard);
        }
    } else if matches!(rule, "retry" | "exit" | "payment" | "face" | "stack") {
        g.push_to_stack(StackEntry::ability(
            enemy,
            B,
            vec![Effect::counter(ChooseSpec::SpecificObject(spell))],
        ));
        resolve_stack_entry(&mut g).unwrap();
        let result = g.find_object_by_stable_id(stable).unwrap();
        let destination = if kind == "retrace" {
            Zone::Graveyard
        } else {
            Zone::Exile
        };
        assert_eq!(g.object(result).unwrap().zone, destination);
    }
    if kind == "retrace" && matches!(rule, "retry" | "again") {
        let gy = g.find_object_by_stable_id(stable).unwrap();
        g.create_object_from_definition(&land, A, Zone::Hand);
        fund(&mut g, cost);
        let action = selected(&g, gy);
        cast(&mut g, gy, action);
    }
}
