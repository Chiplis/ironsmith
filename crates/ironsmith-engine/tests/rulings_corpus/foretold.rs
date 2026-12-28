//! Alternate prices are paid through the priority loop. Mana budgets are
//! derived from the printed price, independently of the runtime definition.
use super::*;
use ironsmith::{
    AttackTarget, CastingMethod, ChooseSpec, CombatState, DecisionMaker, Effect, EffectContext,
    EffectExecutor, LegalAction, ManaCost, ManaSymbol, OptionalCost, PriorityLoopState,
    PriorityResponse, StackEntry, Step, Subtype, Target, TotalCost, TriggerQueue,
    combat_state::declare_attackers,
    compute_legal_actions,
    costs::Cost,
    decision::{GameProgress, SelectFirstDecisionMaker as First},
    decisions::context::{BooleanContext, NumberContext, SelectOptionsContext, TargetsContext},
    effects::CreateTokenCopyEffect,
    game_loop::{
        CastStage, advance_priority_with_dm, apply_decision_context_with_dm,
        apply_priority_response_with_dm, put_triggers_on_stack, resolve_stack_entry,
    },
    static_abilities::StaticAbilityId,
};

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

fn announce(g: &mut GameState, a: LegalAction, kicker: bool) {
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
        // A generic number chooser may maximize an unbounded X prompt.
        // The foretell fixture budgets exactly one mana for each X.
        progress = if matches!(&ctx, ironsmith::decisions::context::DecisionContext::Number(n) if n.is_x_value) {
            apply_priority_response_with_dm(g, &mut q, &mut state, &PriorityResponse::XValue(1), dm)
        } else if let Some(options) = &state.pending_method_selection {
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
            let choice = if kicker { vec![(0, 1)] } else { vec![] };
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
fn settle(g: &mut GameState) {
    for _ in 0..16 {
        let mut q = TriggerQueue::new();
        ironsmith::game_loop::try_drain_pending_trigger_events(g, &mut q).unwrap();
        put_triggers_on_stack(g, &mut q).unwrap();
        if g.stack.is_empty() {
            return;
        }
        resolve_stack_entry(g).unwrap();
    }
    panic!("triggers did not settle")
}

fn temporary(c: &Case, word: &str, k: &str, cost: &str) {
    let mut g = game();
    let src = creature(&mut g, "Responder", 1, 4);
    let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let stable = g.object(id).unwrap().stable_id;
    fund(&mut g, cost);
    if k == "response" {
        g.turn.active_player = B;
        assert!(alternate(&g, id).is_none());
        g.turn.active_player = A;
        let mut busy = g.clone();
        busy.push_to_stack(StackEntry::ability(src, B, vec![Effect::gain_life(1)]));
        assert!(alternate(&busy, id).is_none());
    }
    let action = alternate(&g, id).expect("printed temporary price available");
    announce(&mut g, action, false);
    let spell = g.stack[0].object_id;
    assert!(!g.stack[0].is_ability);
    assert_eq!(g.object(spell).unwrap().stable_id, stable);
    if k == "response" {
        g.push_to_stack(StackEntry::ability(
            src,
            B,
            vec![Effect::counter(ChooseSpec::SpecificObject(spell))],
        ));
        resolve_stack_entry(&mut g).unwrap();
        assert!(g.stack.is_empty());
        assert_eq!(
            g.object(g.find_object_by_stable_id(stable).unwrap())
                .unwrap()
                .zone,
            Zone::Graveyard
        );
        return;
    }
    resolve_stack_entry(&mut g).unwrap();
    let body = g.find_object_by_stable_id(stable).unwrap();
    assert!(g.battlefield.contains(&body));
    assert!(g.current_has_static_ability_id(body, StaticAbilityId::Haste));
    if k == "optional" {
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        assert!(
            declare_attackers(
                &mut g.clone(),
                &mut CombatState::default(),
                vec![(body, AttackTarget::Player(B))]
            )
            .is_ok()
        );
        assert!(declare_attackers(&mut g, &mut CombatState::default(), vec![]).is_ok());
        return;
    }
    settle(&mut g);
    let token = if k == "copy" {
        let before = g.battlefield.clone();
        CreateTokenCopyEffect::one(ChooseSpec::SpecificObject(body))
            .execute(&mut g, &mut EffectContext::new_default(src, A))
            .unwrap();
        let copy = *g
            .battlefield
            .iter()
            .find(|id| !before.contains(id))
            .unwrap();
        settle(&mut g);
        assert_eq!(g.current_name(copy), g.current_name(body));
        assert!(!g.current_has_static_ability_id(copy, StaticAbilityId::Haste));
        Some(copy)
    } else {
        None
    };
    g.turn.phase = Phase::Ending;
    g.turn.step = Some(Step::End);
    let event = ironsmith::triggers::generate_step_trigger_events(&g).unwrap();
    let mut q = TriggerQueue::new();
    for t in ironsmith::triggers::check_delayed_triggers(&mut g, &event) {
        q.add(t);
    }
    put_triggers_on_stack(&mut g, &mut q).unwrap();
    assert_eq!(g.stack.len(), 1, "next end-step trigger");
    if k == "departure" {
        for zone in [Zone::Exile, Zone::Graveyard] {
            let mut departed = g.clone();
            departed.move_object_by_effect(body, zone).unwrap();
            let moved = departed.find_object_by_stable_id(stable).unwrap();
            resolve_stack_entry(&mut departed).unwrap();
            assert_eq!(departed.find_object_by_stable_id(stable), Some(moved));
            assert_eq!(departed.object(moved).unwrap().zone, zone);
        }
    }
    let control = CardDefinitionBuilder::new(CardId::new(), "Draw control")
        .card_types(vec![CardType::Land])
        .build();
    let before = g.player(A).unwrap().hand.len();
    if token.is_some() && word == "blitz" {
        for _ in 0..2 {
            g.create_object_from_definition(&control, A, Zone::Library);
        }
    }
    resolve_stack_entry(&mut g).unwrap();
    settle(&mut g);
    let moved = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(
        g.object(moved).unwrap().zone,
        if word == "dash" {
            Zone::Hand
        } else {
            Zone::Graveyard
        }
    );
    if let Some(token) = token {
        assert!(g.battlefield.contains(&token));
        if word == "blitz" {
            let size = g.player(A).unwrap().hand.len();
            assert_eq!(size, before + 1, "original blitz death should draw");
            g.move_object_by_effect(token, Zone::Graveyard).unwrap();
            settle(&mut g);
            assert_eq!(g.player(A).unwrap().hand.len(), size);
        }
    }
}

fn spectacle(c: &Case, k: &str, cost: &str) {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    let src = creature(&mut g, "Life change", 1, 2);
    let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
    fund(&mut g, cost);
    assert!(alternate(&g, id).is_none());
    let change = |g: &mut GameState, p, e| {
        g.push_to_stack(StackEntry::ability(src, p, vec![e]));
        resolve_stack_entry(g).unwrap();
    };
    change(&mut g, A, Effect::lose_life(1));
    assert!(alternate(&g, id).is_none());
    change(&mut g, B, Effect::lose_life(1));
    assert!(alternate(&g, id).is_some());
    match k {
        "amount" => {
            let mut one = g.clone();
            let action = alternate(&one, id).unwrap();
            announce(&mut one, action, false);
            change(&mut g, PlayerId(2), Effect::lose_life(5));
        }
        "left" => {
            assert!(g.leave_game(B).unwrap());
            assert_eq!(g.turn.active_player, A);
            assert_eq!(g.turn.priority_player, Some(A));
            assert!(g.player(PlayerId(2)).unwrap().is_in_game());
            assert!(g.turn_store.turn_history.player_lost_life_this_turn(B));
        }
        "recovered" => {
            change(&mut g, B, Effect::gain_life(2));
            assert_eq!(g.player(B).unwrap().life, 21);
        }
        _ => {
            g.turn.active_player = B;
            assert_eq!(alternate(&g, id).is_some(), k == "instant");
            g.turn.active_player = A;
        }
    }
    let action = alternate(&g, id).expect("opponent lost life this turn");
    announce(&mut g, action, false);
    assert_eq!(
        g.current_name(g.stack[0].object_id).as_deref(),
        Some(c.name.as_str())
    );
}

struct Draw {
    first: ironsmith::ids::StableId,
    reveal: bool,
    accept: bool,
    reveals: usize,
    offers: usize,
}
impl DecisionMaker for Draw {
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if c.description == "Choose a Miracle reveal" {
            let drawn = g.object(c.source.unwrap()).unwrap();
            assert_eq!(drawn.stable_id, self.first);
            assert_eq!(drawn.zone, Zone::Hand);
            self.reveals += 1;
            vec![usize::from(self.reveal)]
        } else {
            First.decide_options(g, c)
        }
    }
    fn decide_boolean(&mut self, g: &GameState, c: &BooleanContext) -> bool {
        if c.description.to_lowercase().contains("miracle cost") {
            assert_eq!(g.object(c.source.unwrap()).unwrap().stable_id, self.first);
            self.offers += 1;
            self.accept
        } else {
            First.decide_boolean(g, c)
        }
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        c.min
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        First.decide_targets(g, c)
    }
}
fn one(g: &mut GameState, q: &mut TriggerQueue, dm: &mut Draw) {
    let mut state = PriorityLoopState::new(g.players_in_game());
    for _ in 0..g.players_in_game() {
        apply_priority_response_with_dm(
            g,
            q,
            &mut state,
            &PriorityResponse::PriorityAction(LegalAction::PassPriority),
            dm,
        )
        .unwrap();
    }
    advance_priority_with_dm(g, q, dm).unwrap();
}
fn miracle(c: &Case, k: &str, cost: &str, active: PlayerId) {
    let mut g = game();
    g.turn.active_player = active;
    g.turn.priority_player = Some(active);
    let src = creature(&mut g, "Draw source", 2, 2);
    if k == "draw" {
        static WATCH: std::sync::OnceLock<CardDefinition> = std::sync::OnceLock::new();
        let d = WATCH.get_or_init(|| {
            ironsmith_compiler_runtime::compile_to_runtime_definition(
                "Draw observer",
                "Type: Enchantment\nWhenever you draw a card, you gain 1 life.",
                false,
            )
            .unwrap()
        });
        g.create_object_from_definition(d, A, Zone::Battlefield);
    }
    let n = if k == "three" { 3 } else { 1 };
    let mut ids = Vec::new();
    for _ in 0..n {
        let id = g.create_object_from_definition(&c.def, A, Zone::Library);
        ids.push(g.object(id).unwrap().stable_id);
    }
    let first = *ids.last().unwrap();
    let mut dm = Draw {
        first,
        reveal: !matches!(k, "hidden" | "draw"),
        accept: matches!(k, "both" | "opponent" | "gone"),
        reveals: 0,
        offers: 0,
    };
    fund(&mut g, cost);
    let mut q = TriggerQueue::new();
    g.push_to_stack(StackEntry::ability(src, A, vec![Effect::draw(n)]));
    one(&mut g, &mut q, &mut dm);
    assert_eq!(g.player(A).unwrap().hand.len(), n as usize);
    assert_eq!(dm.reveals, 1, "only first card can be revealed");
    let drawn = g.find_object_by_stable_id(first).unwrap();
    assert_eq!(g.object(drawn).unwrap().zone, Zone::Hand);
    if k == "draw" {
        assert_eq!(g.stack.len(), 1, "draw watcher only");
        one(&mut g, &mut q, &mut dm);
        assert_eq!(g.player(A).unwrap().life, 21);
    }
    assert_eq!(g.stack.len(), usize::from(dm.reveal));
    if dm.reveal {
        assert!(g.stack[0].is_ability);
        assert_eq!(g.stack[0].object_id, drawn);
        if k == "gone" {
            g.move_object_by_effect(drawn, Zone::Exile).unwrap();
        }
        one(&mut g, &mut q, &mut dm);
    }
    let now = g.find_object_by_stable_id(first).unwrap();
    if k == "gone" {
        assert_eq!(g.object(now).unwrap().zone, Zone::Exile);
        assert!(g.stack.is_empty());
    } else if dm.accept {
        assert_eq!(dm.offers, 1);
        assert_eq!(g.stack.len(), 1);
        assert_eq!(g.stack[0].object_id, now);
        assert!(!g.stack[0].is_ability);
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    } else {
        assert_eq!(dm.offers, usize::from(dm.reveal));
        assert!(g.stack.is_empty());
        g.turn.active_player = A;
        g.turn.priority_player = Some(A);
        for key in ids {
            let id = g.find_object_by_stable_id(key).unwrap();
            assert!(g.player(A).unwrap().hand.contains(&id));
            assert!(!g.miracle_cast_is_authorized(id));
            assert!(alternate(&g, id).is_none(), "no delayed miracle cast");
        }
    }
}

fn foretell(c: &Case, cost: &str) {
    let mut g = game();
    let donor = CardDefinitionBuilder::new(CardId::new(), "Reserve")
        .card_types(vec![CardType::Artifact, CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 2))
        .mana_cost(ManaCost::from_generic(1))
        .build();
    for owner in [A, B] {
        g.create_object_from_definition(&donor, owner, Zone::Battlefield);
        g.create_object_from_definition(&donor, owner, Zone::Graveyard);
    }
    let mut d = c.def.clone();
    d.additional_cost = TotalCost::from_cost(Cost::life(3));
    d.optional_costs
        .push(OptionalCost::kicker(TotalCost::from_cost(Cost::life(2))));
    d.alternative_casts.extend(
        CardDefinitionBuilder::new(CardId::new(), "Price")
            .overload(ManaCost::new())
            .build()
            .alternative_casts,
    );
    let id = g.create_object_from_definition(&d, A, Zone::Hand);
    fund(&mut g, "{2}");
    ironsmith::special_actions::perform(
        ironsmith::SpecialAction::Foretell { card_id: id },
        &mut g,
        A,
        &mut First,
    )
    .unwrap();
    let ex = g.exile[0];
    g.turn.turn_number += 1;
    fund(&mut g, &cost.replace("{X}", "{1}"));
    g.player_mut(A).unwrap().life = 2;
    assert!(alternate(&g, ex).is_none());
    g.player_mut(A).unwrap().life = 20;
    let a = alternate(&g, ex).expect("foretell with extra cost");
    for kick in [false, true] {
        let mut test = g.clone();
        announce(&mut test, a.clone(), kick);
        if cost.contains("{X}") {
            assert_eq!(
                test.object(test.stack[0].object_id).unwrap().x_value,
                Some(1)
            );
        }
        assert_eq!(test.stack[0].optional_costs_paid.was_kicked(), kick);
        assert_eq!(test.player(A).unwrap().life, if kick { 15 } else { 17 });
        assert!(!matches!(
            test.object(test.stack[0].object_id)
                .unwrap()
                .cast_alternative_method_owned(),
            Some(ironsmith::AlternativeCastingMethod::Overload { .. })
        ));
    }
}

fn encore(c: &Case, k: &str, cost: &str) {
    let mut g = game();
    fund(&mut g, cost);
    let action = |g: &GameState, id| {
        compute_legal_actions(g, A)
            .unwrap()
            .into_iter()
            .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==id))
    };
    let id = if k == "cost" {
        g.create_object_from_definition(&c.def, A, Zone::Graveyard)
    } else {
        let d = CardDefinitionBuilder::new(CardId::new(), "Outlaw construct")
            .card_types(vec![CardType::Artifact, CardType::Creature])
            .subtypes(vec![Subtype::Rogue])
            .power_toughness(PowerToughness::fixed(1, 1))
            .mana_cost(ManaCost::from_generic(2))
            .build();
        let id = g.create_object_from_definition(&d, A, Zone::Graveyard);
        assert!(action(&g, id).is_none());
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        if k == "self" {
            let mut gone = g.clone();
            gone.move_object_by_effect(src, Zone::Graveyard).unwrap();
            gone.player_mut(A).unwrap().mana_pool.colorless = 6;
            gone.player_mut(A).unwrap().mana_pool.black = 2;
            assert!(action(&gone, id).is_none());
            assert!(action(&gone, *gone.player(A).unwrap().graveyard.last().unwrap()).is_none());
        }
        id
    };
    let key = g.object(id).unwrap().stable_id;
    let a = action(&g, id).expect("encore activation");
    announce(&mut g, a, false);
    assert!(g.stack[0].is_ability);
    assert_eq!(
        g.object(g.find_object_by_stable_id(key).unwrap())
            .unwrap()
            .zone,
        Zone::Exile
    );
}
pub(super) fn run(c: &Case) {
    let mut it = c.scenario.split(':');
    let (word, k, cost) = (it.next().unwrap(), it.next().unwrap(), it.next().unwrap());
    match word {
        "dash" | "blitz" => temporary(c, word, k, cost),
        "spectacle" => spectacle(c, k, cost),
        "miracle" => {
            if k == "both" {
                miracle(c, k, cost, A);
            }
            miracle(c, k, cost, B);
        }
        "foretell" => foretell(c, cost),
        "encore" => encore(c, k, cost),
        _ => panic!("unhandled price"),
    }
}
