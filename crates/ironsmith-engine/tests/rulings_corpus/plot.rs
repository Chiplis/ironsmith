//! Plot (CR 702.170) and temporary permission to play cards in exile.
//! Shared tests exercise the rules common to several cards at the point
//! where the permission is granted, independent of how it was earned.
use super::*;
use ironsmith::decision::{GameProgress, SelectFirstDecisionMaker};
use ironsmith::game_loop::{
    CastStage, apply_decision_context_with_dm, apply_priority_response_with_dm, resolve_stack_entry,
};
use ironsmith::special_actions::perform;
use ironsmith::{
    Effect, LegalAction, ManaSymbol, PriorityLoopState, PriorityResponse, SpecialAction,
    StackEntry, TriggerQueue, compute_legal_actions,
};
use std::sync::OnceLock;

fn printed(name: &str, block: &str) -> CardDefinition {
    ironsmith_compiler_runtime::compile_to_runtime_definition(name, block, false).unwrap()
}

fn offer(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    compute_legal_actions(g, A).unwrap().into_iter().find(
        |a| matches!(a,LegalAction::CastSpell{spell_id,from_zone:Zone::Exile,..} if *spell_id==id),
    )
}

fn cast(g: &mut GameState, id: ObjectId, kick: bool) {
    let stable = g.object(id).unwrap().stable_id;
    let action = offer(g, id).expect("cast from exile");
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
    for _ in 0..24 {
        if state.pending_cast.is_none() && state.pending_method_selection.is_none() {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = progress else {
            panic!("cast interrupted")
        };
        if let ironsmith::decisions::context::DecisionContext::Number(n) = &ctx
            && n.is_x_value
            && n.max > 0
        {
            // Probe the advertised choice without ever selecting u32::MAX.
            progress = apply_priority_response_with_dm(
                g,
                &mut queue,
                &mut state,
                &PriorityResponse::XValue(1),
                dm,
            )
            .expect("plotted spell offered an illegal X and rejected it only after selection");
            continue;
        }
        progress = if state
            .pending_cast
            .as_ref()
            .is_some_and(|p| p.stage == CastStage::ChoosingOptionalCosts)
        {
            let selected = if kick { vec![(0, 1)] } else { vec![] };
            apply_priority_response_with_dm(
                g,
                &mut queue,
                &mut state,
                &PriorityResponse::OptionalCosts(selected),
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
    assert!(!g.exile.contains(&id));
    assert!(offer(g, id).is_none());
}

fn action(c: &Case, shared: bool, window: bool, price: &str) {
    static PALADIN: OnceLock<CardDefinition> = OnceLock::new();
    let d = if shared {
        PALADIN.get_or_init(||printed("Spinewoods Paladin","Mana cost: {4}{G}\nType: Creature — Human Knight\nPower/Toughness: 5/4\nTrample\nWhen this creature enters, you gain 3 life.\nPlot {3}{G}"))
    } else {
        &c.def
    };
    let mut g = game();
    let card_id = g.create_object_from_definition(d, A, Zone::Hand);
    let action = SpecialAction::Plot { card_id };
    let legal = |g: &GameState| {
        compute_legal_actions(g, A)
            .unwrap()
            .contains(&LegalAction::SpecialAction(action.clone()))
    };
    assert!(!legal(&g), "unfunded plot");
    for pip in price.split('}').filter(|s| !s.is_empty()) {
        let (color, n) = match &pip[1..] {
            "W" => (ManaSymbol::White, 1),
            "U" => (ManaSymbol::Blue, 1),
            "B" => (ManaSymbol::Black, 1),
            "R" => (ManaSymbol::Red, 1),
            "G" => (ManaSymbol::Green, 1),
            n => (ManaSymbol::Colorless, n.parse().unwrap()),
        };
        g.player_mut(A).unwrap().mana_pool.add(color, n);
    }
    if window {
        g.turn.active_player = B;
        assert!(!legal(&g));
        g.turn.active_player = A;
        g.turn.phase = Phase::Beginning;
        assert!(!legal(&g));
        g.turn.phase = Phase::FirstMain;
        let mut busy = g.clone();
        let source = creature(&mut busy, "Responder", 1, 1);
        busy.push_to_stack(StackEntry::ability(source, A, vec![Effect::gain_life(1)]));
        assert!(!legal(&busy));
    }
    assert!(legal(&g), "printed plot price");
    perform(action, &mut g, A, &mut SelectFirstDecisionMaker).unwrap();
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    assert!(g.player(A).unwrap().hand.is_empty());
    assert!(g.stack.is_empty());
    assert_eq!(g.turn.priority_player, Some(A));
    assert_eq!(g.exile.len(), 1);
    let id = g.exile[0];
    assert!(!g.is_face_down(id) && g.is_plotted_by(id, A));
    assert!(offer(&g, id).is_none());
}

fn free(kind: &str) {
    static SERPENT: OnceLock<CardDefinition> = OnceLock::new();
    static TITAN: OnceLock<CardDefinition> = OnceLock::new();
    static DRAW: OnceLock<CardDefinition> = OnceLock::new();
    let d=match kind {
        "x"=>SERPENT.get_or_init(||printed("Stonecoil Serpent","Mana cost: {X}\nType: Artifact Creature — Snake\nPower/Toughness: 0/0\nReach, trample, protection from multicolored\nThis creature enters with X +1/+1 counters on it.")),
        "prices"=>TITAN.get_or_init(||printed("Kavu Titan","Mana cost: {1}{G}\nType: Creature — Kavu\nPower/Toughness: 2/2\nKicker {2}{G}\nIf this creature was kicked, it enters with three +1/+1 counters on it and with trample.")),
        _=>DRAW.get_or_init(||printed("Opt","Mana cost: {U}\nType: Instant\nScry 1.\nDraw a card.")),
    };
    let mut g = game();
    let id = g.create_object_from_definition(d, A, Zone::Exile);
    g.set_plotted(id, A);
    assert!(offer(&g, id).is_none());
    g.turn.turn_number += 1;
    g.turn.active_player = B;
    assert!(
        offer(&g, id).is_none(),
        "plot still requires sorcery timing"
    );
    g.turn.active_player = A;
    assert!(offer(&g, id).is_some());
    let mut busy = g.clone();
    let body = creature(&mut busy, "Responder", 1, 1);
    busy.push_to_stack(StackEntry::ability(body, A, vec![Effect::gain_life(1)]));
    assert!(offer(&busy, id).is_none());
    if kind == "prices" {
        let mut normal = g.clone();
        cast(&mut normal, id, false);
        assert!(
            !normal
                .stack
                .last()
                .unwrap()
                .optional_costs_paid
                .was_kicked()
        );
        g.player_mut(A).unwrap().mana_pool.green = 3;
        cast(&mut g, id, true);
        assert!(g.stack.last().unwrap().optional_costs_paid.was_kicked());
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        // A hypothetical mandatory surcharge on the same spell cannot be waived.
        let mut taxed = d.clone();
        taxed.additional_cost = ironsmith::TotalCost::from_cost(ironsmith::costs::Cost::life(3));
        let mut g = game();
        let id = g.create_object_from_definition(&taxed, A, Zone::Exile);
        g.set_plotted_on_turn(id, A, 1);
        g.player_mut(A).unwrap().life = 2;
        assert!(offer(&g, id).is_none());
        g.player_mut(A).unwrap().life = 20;
        cast(&mut g, id, false);
        assert_eq!(g.player(A).unwrap().life, 17);
    } else {
        g.player_mut(A).unwrap().mana_pool.colorless = 6;
        cast(&mut g, id, false);
        assert_eq!(
            g.stack.last().unwrap().x_value.unwrap_or(0),
            0,
            "a plotted spell reached the stack with positive X"
        );
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 6);
    }
}

fn next(g: &mut GameState) {
    ironsmith::turn::execute_cleanup_step(g);
    g.next_turn();
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g.turn.priority_player = Some(A);
    g.player_mut(A).unwrap().mana_pool.blue = 3;
}

fn permission(c: &Case, shared: bool, kind: &str, long: bool) {
    static NOW: OnceLock<CardDefinition> = OnceLock::new();
    static LATER: OnceLock<CardDefinition> = OnceLock::new();
    static SPELL: OnceLock<CardDefinition> = OnceLock::new();
    let d = if !shared {
        &c.def
    } else if long {
        LATER.get_or_init(||printed("Reckless Impulse","Mana cost: {1}{R}\nType: Sorcery\nExile the top two cards of your library. Until the end of your next turn, you may play those cards."))
    } else {
        NOW.get_or_init(||printed("Act on Impulse","Mana cost: {2}{R}\nType: Sorcery\nExile the top three cards of your library. Until end of turn, you may play those cards."))
    };
    let spell = SPELL.get_or_init(|| {
        printed(
            "Divination",
            "Mana cost: {2}{U}\nType: Sorcery\nDraw two cards.",
        )
    });
    let land = CardDefinitionBuilder::new(CardId::new(), "Wastes")
        .card_types(vec![CardType::Land])
        .build();
    let mut g = game();
    let id = g.create_object_from_definition(d, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, A));
    g.create_object_from_definition(spell, A, Zone::Library);
    g.create_object_from_definition(&land, A, Zone::Library);
    resolve_stack_entry(&mut g).unwrap();
    assert_eq!(g.exile.len(), 2);
    let spell = *g
        .exile
        .iter()
        .find(|&&id| !g.object(id).unwrap().is_land())
        .unwrap();
    let land = *g
        .exile
        .iter()
        .find(|&&id| g.object(id).unwrap().is_land())
        .unwrap();
    let play = |g: &GameState| {
        compute_legal_actions(g, A)
            .unwrap()
            .contains(&LegalAction::PlayLand { land_id: land })
    };
    assert!(play(&g));
    assert!(
        offer(&g, spell).is_none(),
        "ordinary cast still requires mana"
    );
    g.player_mut(A).unwrap().mana_pool.blue = 3;
    assert!(offer(&g, spell).is_some());
    if kind == "once" {
        cast(&mut g, spell, false);
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        assert_eq!(g.stack.len(), 1);
        assert_eq!(g.exile.len(), 1);
    } else {
        let mut busy = g.clone();
        let source = creature(&mut busy, "Responder", 1, 1);
        busy.push_to_stack(StackEntry::ability(source, A, vec![Effect::gain_life(1)]));
        assert!(!play(&busy) && offer(&busy, spell).is_none());
        g.player_mut(A).unwrap().lands_played_this_turn = 2;
        assert!(!play(&g));
        next(&mut g);
        assert!(!play(&g) && offer(&g, spell).is_none());
        next(&mut g);
        assert_eq!(play(&g), long);
        assert_eq!(offer(&g, spell).is_some(), long);
        if long {
            next(&mut g);
            next(&mut g);
        }
        assert!(!play(&g) && offer(&g, spell).is_none());
        assert!(g.exile.contains(&spell) && g.exile.contains(&land));
    }
}

pub(super) fn run(c: &Case) {
    let shared = c.scenario.starts_with("shared:");
    let key = c.scenario.strip_prefix("shared:").unwrap_or(&c.scenario);
    let (kind, arg) = key.split_once(':').unwrap_or((key, ""));
    match kind {
        "action" | "window" => action(c, shared, kind == "window", arg),
        "x" | "prices" | "instant" | "later" => free(kind),
        "timing" | "once" | "expire" => permission(c, shared, kind, arg == "next"),
        _ => panic!("unknown plot scenario {key}"),
    }
}
