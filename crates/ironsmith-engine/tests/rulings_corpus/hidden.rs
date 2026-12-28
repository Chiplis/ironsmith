//! Named morph casts and controlled interactions with face-down cards.
//! "order" tests observable identity and provenance, not physical table procedure.
use super::*;
use ironsmith::{
    CastingMethod, Effect, LegalAction, ManaCost, ManaSymbol, PlayerFilter, StackEntry, Target,
    decision::SelectFirstDecisionMaker as First,
    game_loop::resolve_stack_entry_with,
    special_actions::{SpecialAction, TurnFaceUpMethod as Method, can_perform, perform},
};

fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn pay(g: &mut GameState, symbols: &str) {
    for sym in symbols.chars() {
        let (kind, n) = match sym {
            'W' => (ManaSymbol::White, 1),
            'U' => (ManaSymbol::Blue, 1),
            'B' => (ManaSymbol::Black, 1),
            'R' => (ManaSymbol::Red, 1),
            'G' => (ManaSymbol::Green, 1),
            _ => (ManaSymbol::Colorless, sym.to_digit(10).unwrap()),
        };
        g.player_mut(A).unwrap().mana_pool.add(kind, n);
    }
}
fn action(id: ObjectId, method: Method) -> SpecialAction {
    SpecialAction::TurnFaceUp {
        permanent_id: id,
        method,
    }
}
fn cast_action(g: &GameState, card: ObjectId, method: &CastingMethod) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A).unwrap().into_iter().find(|action|
        matches!(action, LegalAction::CastSpell { spell_id, casting_method, .. } if *spell_id == card && casting_method == method))
}

fn spend(g: &mut GameState, card: ObjectId, method: CastingMethod) -> u32 {
    spend_with(
        g,
        card,
        method,
        &mut ironsmith::decision::SelectFirstDecisionMaker,
    )
}

fn spend_with(
    g: &mut GameState,
    card: ObjectId,
    method: CastingMethod,
    dm: &mut impl ironsmith::DecisionMaker,
) -> u32 {
    let stable = g.object(card).unwrap().stable_id;
    let before = g.player(A).unwrap().mana_pool.total();
    let action = cast_action(g, card, &method).expect("offered cast");
    let mut state = ironsmith::PriorityLoopState::new(g.players_in_game());
    let mut queue = ironsmith::TriggerQueue::new();
    let mut progress = ironsmith::game_loop::apply_priority_response_with_dm(
        g,
        &mut queue,
        &mut state,
        &ironsmith::PriorityResponse::PriorityAction(action),
        dm,
    )
    .unwrap();
    for _ in 0..16 {
        let paid = state.pending_cast.is_none() && state.pending_method_selection.is_none();
        if paid
            && g.find_object_by_stable_id(stable).is_some_and(|id| {
                g.stack
                    .iter()
                    .any(|entry| entry.object_id == id && !entry.is_ability)
            })
        {
            break;
        }
        let ironsmith::decision::GameProgress::NeedsDecisionCtx(ctx) = progress else {
            panic!("cast stopped before payment");
        };
        progress = if let Some(choice) = &state.pending_method_selection {
            let index = choice
                .available_methods
                .iter()
                .position(|c| c.method == method)
                .unwrap();
            ironsmith::game_loop::apply_priority_response_with_dm(
                g,
                &mut queue,
                &mut state,
                &ironsmith::PriorityResponse::CastingMethodChoice(index),
                dm,
            )
        } else {
            ironsmith::game_loop::apply_decision_context_with_dm(
                g, &mut queue, &mut state, &ctx, dm,
            )
        }
        .unwrap();
    }
    before - g.player(A).unwrap().mana_pool.total()
}
fn cast(c: &Case) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let stable = g.object(id).unwrap().stable_id;
    pay(&mut g, "2");
    assert!(cast_action(&g, id, &CastingMethod::FaceDown).is_none());
    pay(&mut g, "1");
    assert_eq!(spend(&mut g, id, CastingMethod::FaceDown), 3);
    let spell = g.find_object_by_stable_id(stable).unwrap();
    assert!(g.is_face_down(spell));
    assert_eq!(g.stack.last().unwrap().object_id, spell);
    let (kind, cost) = c.scenario.split_once(':').unwrap_or(("reveal", ""));
    let method = match kind {
        "disguise" => Method::DisguiseAbility,
        "megamorph" => Method::MegamorphAbility,
        "reveal" => Method::TurnFaceUpAbility,
        _ => unreachable!(),
    };
    if kind == "reveal" {
        // Each of the five reveal morphs is itself the required color.
        g.create_object_from_definition(&c.def, A, Zone::Hand);
    }
    pay(&mut g, cost);
    g.turn.priority_player = Some(A);
    assert!(can_perform(&action(spell, method.clone()), &g, A, &mut First).is_err());
    resolve(&mut g);
    let perm = g.find_object_by_stable_id(stable).unwrap();
    assert!(g.is_face_down(perm));
    assert_eq!(g.current_power(perm), Some(2));
    g.turn.priority_player = Some(A);
    perform(action(perm, method), &mut g, A, &mut First).unwrap();
    assert!(g.stack.is_empty() && !g.is_face_down(perm));
    assert_eq!(g.current_name(perm).as_deref(), Some(c.name.as_str()));
    // Bubble Smuggler adds its own four counters as it turns face up.
    let counters = match (kind, c.name.as_str()) {
        ("megamorph", _) => 1,
        ("disguise", "Bubble Smuggler") => 4,
        _ => 0,
    };
    assert_eq!(g.counter_count(perm, CounterType::PlusOnePlusOne), counters);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    if kind == "reveal" {
        assert_eq!(g.player(A).unwrap().hand.len(), 1);
    }
}

fn put(g: &mut GameState, source: ObjectId, d: &CardDefinition, cloak: bool) -> ObjectId {
    let id = g.create_object_from_definition(d, A, Zone::Library);
    let stable = g.object(id).unwrap().stable_id;
    let effect = if cloak {
        Effect::cloak_top_card_of_library(PlayerFilter::You)
    } else {
        Effect::manifest_top_card_of_library(PlayerFilter::You)
    };
    g.push_to_stack(StackEntry::ability(source, A, vec![effect]));
    resolve(g);
    let id = g.find_object_by_stable_id(stable).unwrap();
    assert!(g.battlefield.contains(&id) && g.is_face_down(id));
    assert_eq!(g.is_manifested(id), !cloak);
    assert_eq!(g.is_cloaked(id), cloak);
    assert!(!g.physical_card_viewable_by(id, B));
    assert!(g.physical_card_viewable_by(id, A));
    assert_eq!(
        (g.current_power(id), g.current_toughness(id)),
        (Some(2), Some(2))
    );
    assert!(g.current_subtypes(id).unwrap().is_empty());
    assert!(g.current_colors(id).unwrap().is_empty());
    assert!(g.object(id).unwrap().mana_cost.is_none());
    let name = g.current_name(id).unwrap();
    assert!(name.is_empty() || name == ironsmith::object::FACE_DOWN_DISPLAY_NAME);
    let ward = ironsmith::targeting::get_ward_cost(g, id, B);
    assert_eq!(ward.is_some(), cloak);
    if let Some(w) = ward {
        assert_eq!(w.cost.mana_cost().unwrap().mana_value(), 2);
    }
    id
}

fn front(c: &Case) {
    let mut g = game();
    let source = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let named = c.scenario.starts_with("dfc:");
    let dfc = c.scenario.contains("dfc");
    let cloak = c.scenario.ends_with("cloak");
    let defs = if named {
        c.faces.clone()
    } else if dfc {
        super::subject(
            &json!({"route":"delver-of-secrets-insectile-aberration","faces":["Delver of Secrets","Insectile Aberration"]}),
        )
    } else {
        vec![
            CardDefinitionBuilder::new(CardId::new(), "Scout")
                .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Blue]))
                .card_types(vec![CardType::Creature])
                .power_toughness(PowerToughness::fixed(3, 4))
                .build(),
        ]
    };
    for face in &defs {
        g.register_linked_face_definition(face);
    }
    let id = put(&mut g, source, &defs[0], cloak);
    if dfc {
        assert!(!g.transform_permanent(id).unwrap());
        assert!(g.is_face_down(id));
    }
    let a = action(id, Method::PrintedManaCost);
    g.turn.priority_player = Some(A);
    assert!(can_perform(&a, &g, A, &mut First).is_err());
    pay(&mut g, c.scenario.strip_prefix("dfc:").unwrap_or("U"));
    assert!(can_perform(&a, &g, A, &mut First).is_ok());
    perform(a, &mut g, A, &mut First).unwrap();
    assert!(!g.is_face_down(id) && g.stack.is_empty());
    assert_eq!(
        g.current_name(id).as_deref(),
        Some(defs[0].card.name.as_str())
    );
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    if dfc {
        // Resolve a single instruction affecting both permanents. The raw
        // orientation setter bypasses the effect's eligibility check.
        let ordinary = creature(&mut g, "Ordinary creature", 3, 4);
        let effect = ironsmith::effects::TurnFaceDownEffect::new(ironsmith::ChooseSpec::All(
            ironsmith::ObjectFilter::creature(),
        ));
        g.push_to_stack(StackEntry::ability(ordinary, A, vec![Effect::new(effect)]));
        resolve(&mut g);
        assert!(g.is_face_down(ordinary));
        assert!(!g.is_face_down(id));
        assert_eq!(
            g.current_name(id).as_deref(),
            Some(defs[0].card.name.as_str())
        );
        assert!(g.transform_permanent(id).unwrap());
        assert_eq!(
            g.current_name(id).as_deref(),
            Some(defs[1].card.name.as_str())
        );
    }
}

pub(super) fn run(c: &Case) {
    let mut g = game();
    let source = g.create_object_from_definition(&c.def, A, Zone::Hand);
    match c.scenario.as_str() {
        "shared:order" | "shared:nameless" => {
            let first = put(&mut g, source, &c.def, false);
            let second = put(&mut g, source, &c.def, true);
            let third = put(&mut g, source, &c.def, false);
            assert_ne!(
                g.object(first).unwrap().stable_id,
                g.object(third).unwrap().stable_id
            );
            g.tap(second);
            assert!(!g.is_tapped(first) && !g.is_tapped(third));
            assert_eq!(g.battlefield.as_slice(), &[first, second, third]);
            if c.scenario == "shared:nameless" {
                let d = super::subject(&json!({"route":"echoing-decay","faces":["Echoing Decay"]}));
                let id = g.create_object_from_definition(&d[0], A, Zone::Stack);
                g.push_to_stack(StackEntry::new(id, A).with_targets(vec![Target::Object(first)]));
                resolve(&mut g);
                assert_eq!(g.current_power(first), Some(0));
                assert_eq!(g.current_power(third), Some(2));
            } else {
                g.move_object_by_effect(first, Zone::Graveyard).unwrap();
                assert_eq!(g.battlefield.as_slice(), &[second, third]);
                assert!(g.is_cloaked(second) && g.is_manifested(third));
            }
        }
        "shared:exile" => {
            let id = g.create_object_from_definition(&c.def, A, Zone::Exile);
            assert!(g.set_face_down(id));
            assert!(!g.can_player_look_at_face_down_exiled_card(id, A));
            assert!(!g.can_player_look_at_face_down_exiled_card(id, B));
            g.grant_face_down_exile_view(id, B);
            assert!(g.can_player_look_at_face_down_exiled_card(id, B));
            assert!(!g.can_player_look_at_face_down_exiled_card(id, A));
        }
        "shared:owner" | "shared:control" => {
            let id = put(&mut g, source, &c.def, false);
            g.set_current_controller(id, B).unwrap();
            assert!(!g.physical_card_viewable_by(id, A));
            assert!(g.physical_card_viewable_by(id, B));
            if c.scenario == "shared:control" {
                let control = g.add_scoped_player_control(A, B, None);
                assert!(g.physical_card_viewable_by(id, A));
                g.remove_scoped_player_control(control);
                assert!(!g.physical_card_viewable_by(id, A));
            }
        }
        "shared:instant" => {
            for kind in [CardType::Instant, CardType::Sorcery] {
                let d = CardDefinitionBuilder::new(CardId::new(), "Spell")
                    .card_types(vec![kind])
                    .build();
                let id = put(&mut g, source, &d, false);
                let stable = g.object(id).unwrap().stable_id;
                assert!(!g.public_card_reveals().any(|r| r.stable_id == stable));
                assert!(!g.set_face_up(id).unwrap());
                assert!(g.is_face_down(id) && g.battlefield.contains(&id));
                assert!(g.public_card_reveals().any(|r| r.stable_id == stable));
            }
        }
        "shared:manifest" | "shared:cloak" | "shared:dfc" | "shared:dfc-cloak" => front(c),
        k if k.starts_with("dfc:") => front(c),
        _ => cast(c),
    }
}
