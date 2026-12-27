//! Printed flashback. Costs and timing expectations come from the Oracle fixture,
//! not the engine's choice of casting method or its calculated cost.
use super::*;
use ironsmith::decision::{GameProgress, SelectFirstDecisionMaker};
use ironsmith::game_loop::{
    apply_decision_context_with_dm, apply_priority_response_with_dm, resolve_stack_entry_with,
};
use ironsmith::{
    CastingMethod, ChooseSpec, Effect, LegalAction, ManaCost, ManaSymbol, PriorityLoopState,
    PriorityResponse, StackEntry, TriggerQueue,
};

fn support(g: &mut GameState, library: bool) -> ObjectId {
    // Keep the original target set legal for creature, permanent, player,
    // graveyard and artifact/enchantment removal spells alike.
    let body = CardDefinitionBuilder::new(CardId::new(), "Practice construct")
        .card_types(vec![CardType::Artifact, CardType::Creature])
        .mana_cost(ManaCost::new())
        .power_toughness(PowerToughness::fixed(2, 2))
        .build();
    let source = g.create_object_from_definition(&body, A, Zone::Battlefield);
    for owner in [A, B] {
        g.create_object_from_definition(&body, owner, Zone::Battlefield);
        g.create_object_from_definition(&body, owner, Zone::Graveyard);
        if library {
            for _ in 0..8 {
                g.create_object_from_definition(&body, owner, Zone::Library);
            }
        }
    }
    g.create_object_from_definition(&body, B, Zone::Battlefield);
    for ty in [CardType::Land, CardType::Enchantment, CardType::Sorcery] {
        let d = CardDefinitionBuilder::new(CardId::new(), "Other target")
            .card_types(vec![ty])
            .mana_cost(ManaCost::new())
            .build();
        let zone = if ty == CardType::Sorcery {
            Zone::Graveyard
        } else {
            Zone::Battlefield
        };
        g.create_object_from_definition(&d, A, zone);
    }
    source
}

fn offer(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g,A).unwrap().into_iter().find(|a| matches!(
        a, LegalAction::CastSpell{spell_id,from_zone:Zone::Graveyard,casting_method:CastingMethod::Alternative(_)} if *spell_id==id))
}

fn cast(g: &mut GameState, id: ObjectId) -> ObjectId {
    let stable = g.object(id).unwrap().stable_id;
    let action = offer(g, id).expect("flashback offered at the printed cost");
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut queue = TriggerQueue::new();
    let dm = &mut SelectFirstDecisionMaker;
    let mut progress = apply_priority_response_with_dm(
        g,
        &mut queue,
        &mut state,
        &PriorityResponse::PriorityAction(action),
        dm,
    )
    .unwrap();
    for _ in 0..32 {
        if state.pending_cast.is_none() && state.pending_method_selection.is_none() {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = progress else {
            panic!("flashback stopped before payment")
        };
        progress = if let ironsmith::decisions::context::DecisionContext::Distribute(dist) = &ctx {
            // SelectFirstDecisionMaker supplies no distribution. Announce the full
            // amount, assigning at least the minimum to every chosen target.
            let mut amounts: Vec<_> = dist
                .targets
                .iter()
                .map(|choice| (choice.target, dist.min_per_target))
                .collect();
            let rest = dist.total - amounts.len() as u32 * dist.min_per_target;
            amounts[0].1 += rest;
            apply_priority_response_with_dm(
                g,
                &mut queue,
                &mut state,
                &PriorityResponse::Distribution(amounts),
                dm,
            )
        } else {
            apply_decision_context_with_dm(g, &mut queue, &mut state, &ctx, dm)
        }
        .unwrap();
    }
    assert!(state.pending_cast.is_none() && state.pending_method_selection.is_none());
    let spell = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.object(spell).unwrap().zone, Zone::Stack);
    assert_eq!(g.stack.last().unwrap().object_id, spell);
    assert_eq!(
        g.player(A).unwrap().mana_pool.total(),
        0,
        "exact flashback cost"
    );
    spell
}

fn redirect(mut g: GameState, source: ObjectId, spell: ObjectId, counter: bool) -> Zone {
    let stable = g.object(spell).unwrap().stable_id;
    let effect = if counter {
        Effect::counter(ChooseSpec::SpecificObject(spell))
    } else {
        Effect::move_to_zone(ChooseSpec::SpecificObject(spell), Zone::Hand, false)
    };
    g.push_to_stack(StackEntry::ability(source, A, vec![effect]));
    ironsmith::game_loop::resolve_stack_entry(&mut g).unwrap();
    let result = g.find_object_by_stable_id(stable).unwrap();
    assert!(g.stack.is_empty(), "stack did not clear, counter={counter}");
    g.object(result).unwrap().zone
}

fn after_mill(g: &mut GameState, source: ObjectId, c: &Case) -> ObjectId {
    let id = g.create_object_from_definition(&c.def, A, Zone::Library);
    let stable = g.object(id).unwrap().stable_id;
    assert!(offer(g, id).is_none());
    g.push_to_stack(StackEntry::ability(source, A, vec![Effect::mill(1)]));
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut queue = TriggerQueue::new();
    for who in [A, B] {
        assert_eq!(g.turn.priority_player, Some(who));
        apply_priority_response_with_dm(
            g,
            &mut queue,
            &mut state,
            &PriorityResponse::PriorityAction(LegalAction::PassPriority),
            &mut SelectFirstDecisionMaker,
        )
        .unwrap();
    }
    assert!(g.stack.is_empty());
    assert_eq!(
        g.turn.priority_player,
        Some(A),
        "active player gets priority first"
    );
    let milled = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.object(milled).unwrap().zone, Zone::Graveyard);
    milled
}

pub(super) fn run(c: &Case) {
    let mut parts = c.scenario.split(':');
    let rule = parts.next().unwrap();
    let instant = parts.next() == Some("i");
    let cost = parts.next().unwrap();
    let mut g = game();
    let source = support(&mut g, rule == "exit");
    let mut mana = cost.bytes().map(|symbol| match symbol {
        b'W' => ManaSymbol::White,
        b'U' => ManaSymbol::Blue,
        b'B' => ManaSymbol::Black,
        b'R' => ManaSymbol::Red,
        b'G' => ManaSymbol::Green,
        b'C' => ManaSymbol::Colorless,
        _ => panic!("unsupported fixture pip"),
    });
    let last = mana.next_back().unwrap();
    for pip in mana {
        g.player_mut(A).unwrap().mana_pool.add(pip, 1);
    }
    if rule == "priority" {
        g.player_mut(A).unwrap().mana_pool.add(last, 1);
        let id = after_mill(&mut g, source, c);
        cast(&mut g, id);
    } else {
        let id = g.create_object_from_definition(&c.def, A, Zone::Graveyard);
        assert!(offer(&g, id).is_none(), "one mana short");
        g.player_mut(A).unwrap().mana_pool.add(last, 1);
        match rule {
            "timing" => {
                assert!(offer(&g, id).is_some(), "uncontested first main");
                g.turn.active_player = B;
                assert_eq!(offer(&g, id).is_some(), instant, "other player's turn");
                g.turn.active_player = A;
                g.turn.phase = Phase::Beginning;
                g.turn.step = Some(ironsmith::Step::Upkeep);
                assert_eq!(offer(&g, id).is_some(), instant, "upkeep");
                g.turn.phase = Phase::FirstMain;
                g.turn.step = None;
                g.push_to_stack(StackEntry::ability(source, A, vec![Effect::gain_life(1)]));
                assert_eq!(offer(&g, id).is_some(), instant, "nonempty stack");
            }
            "uncast" => {
                cast(&mut g, id);
            }
            "payment" | "exit" => {
                // Merely having flashback printed on a spell is not enough.
                let mut normal = g.clone();
                let printed = normal.create_object_from_definition(&c.def, A, Zone::Stack);
                normal.push_to_stack(StackEntry::new(printed, A));
                assert_eq!(redirect(normal.clone(), source, printed, false), Zone::Hand);
                assert_eq!(redirect(normal, source, printed, true), Zone::Graveyard);
                let spell = cast(&mut g, id);
                let destinations = [
                    redirect(g.clone(), source, spell, true),
                    redirect(g.clone(), source, spell, false),
                ];
                if rule == "exit" {
                    let stable = g.object(spell).unwrap().stable_id;
                    resolve_stack_entry_with(&mut g, &mut SelectFirstDecisionMaker)
                        .unwrap()
                        .expect_complete();
                    let result = g.find_object_by_stable_id(stable).unwrap();
                    assert_eq!(
                        g.object(result).unwrap().zone,
                        Zone::Exile,
                        "completed resolution"
                    );
                }
                assert_eq!(
                    destinations,
                    [Zone::Exile; 2],
                    "flashback destination after [counter, return to hand]"
                );
            }
            _ => panic!("unknown flashback scenario"),
        }
    }
}
