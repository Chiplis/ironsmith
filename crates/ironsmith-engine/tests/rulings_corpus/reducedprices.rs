//! Alternate prices are paid through the priority loop. Mana budgets are
//! derived from the printed price, independently of the runtime definition.
use super::*;
use ironsmith::{
    AttackTarget, ChooseSpec, CombatState, Effect, EffectContext, EffectExecutor, LegalAction,
    ManaCost, ManaSymbol, PriorityLoopState, PriorityResponse, StackEntry, Step, Subtype, Target,
    TotalCost, TriggerQueue,
    combat_state::declare_attackers,
    compute_legal_actions,
    decision::{GameProgress, SelectFirstDecisionMaker as First},
    effects::CreateTokenCopyEffect,
    game_loop::{
        CastStage, apply_decision_context_with_dm, apply_priority_response_with_dm,
        put_triggers_on_stack, resolve_stack_entry,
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
        spell_id,casting_method,..} if *spell_id==id && (casting_method.is_alternative()
            || matches!(casting_method.without_exact_permission(),
                ironsmith::CastingMethod::PlayFrom { use_alternative: Some(_), .. })))
    })
}

fn announce(g: &mut GameState, a: LegalAction, kicker: bool) {
    pay(g, a, kicker, 1, 0);
}
fn pay(g: &mut GameState, a: LegalAction, kicker: bool, x: u32, hook: usize) {
    let mut changed = false;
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
        assert_eq!(ctx.player(), A);
        assert_ne!(g.turn.priority_player, Some(B));
        if hook != 0
            && !changed
            && state.pending_cast.as_ref().is_some_and(|p| {
                p.mana_cost_to_pay.is_some()
                    && matches!(
                        p.stage,
                        CastStage::PayingMana
                            | CastStage::ProcessingCosts
                            | CastStage::ChoosingNextCost
                    )
            })
        {
            if hook == 55684 {
                let id = *g.battlefield.last().unwrap();
                g.move_object_by_effect(id, Zone::Graveyard).unwrap();
            } else {
                g.player_mut(PlayerId(2)).unwrap().has_lost = true;
            }
            changed = true;
        }
        progress = if matches!(&ctx, ironsmith::decisions::context::DecisionContext::Number(n) if n.is_x_value) {
            apply_priority_response_with_dm(g, &mut q, &mut state, &PriorityResponse::XValue(x), dm)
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
    if hook != 0 {
        assert!(changed, "expected a mana payment window");
    }
    // Voracious Reader has prowess. Keep the trigger above the X spell.
    if x == 2
        && g.stack.len() == 2
        && g.object(g.stack[1].object_id)
            .is_some_and(|o| o.name.as_str() == "Voracious Reader")
    {
        assert!(g.stack[1].is_ability);
        resolve_stack_entry(g).unwrap();
    }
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
    let d = probe(vec![Creature], vec![], vec![Generic(4)]);
    let id = g.create_object_from_definition(&d, A, Zone::Hand);
    fund(&mut g, cost);
    assert!(alternate(&g, id).is_none());
    g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let stable = g.object(id).unwrap().stable_id;

    if k == "response" {
        g.turn.active_player = B;
        assert!(alternate(&g, id).is_none());
        g.turn.active_player = A;
        let mut busy = g.clone();
        busy.push_to_stack(StackEntry::ability(src, B, vec![Effect::gain_life(1)]));
        assert!(alternate(&busy, id).is_none());
    }
    g.refresh_continuous_state().unwrap();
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
    if k == "death" {
        g.create_object_from_definition(&d, A, Zone::Library);
        g.push_to_stack(StackEntry::ability(
            src,
            B,
            vec![Effect::destroy(ChooseSpec::SpecificObject(body))],
        ));
        resolve_stack_entry(&mut g).unwrap();
        settle(&mut g);
        assert_eq!(g.player(A).unwrap().hand.len(), 1);
        return;
    }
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
    if word == "blitz" {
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
fn offers(g: &GameState, id: ObjectId) -> Vec<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
        .collect()
}
fn ability(g: &GameState, s: ObjectId, trig: bool, index: usize) -> StackEntry {
    let (i, p) = g
        .current_abilities(s)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Triggered(t) if trig => Some((i, t.effects)),
            AbilityKind::Activated(a) if !trig => Some((i, a.effects)),
            _ => None,
        })
        .nth(index)
        .unwrap();
    let o = g.object(s).unwrap();
    StackEntry::ability(s, A, p)
        .with_ability_index(i)
        .with_source_info(o.stable_id, o.name.to_string())
}
fn attack(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let mut combat = CombatState::default();
    let mut q = TriggerQueue::new();
    let list: Vec<_> = ids
        .iter()
        .map(|&creature| {
            g.remove_summoning_sickness(creature);
            AttackerDeclaration {
                creature,
                target: AttackTarget::Player(B),
            }
        })
        .collect();
    apply_attacker_declarations(g, &mut combat, &mut q, &list).unwrap();
    g.combat = Some(combat);
    q
}
use CardType::{Artifact, Creature, Enchantment, Instant, Sorcery};
use ManaSymbol::{Black, Blue, Generic, Green, Red, White, X};
use ironsmith::{
    Ability, AbilityKind, AttackerDeclaration, ObjectFilter, StaticAbility, UnifiedObjectSnapshot,
    Value, apply_attacker_declarations,
    decision::calculate_effective_mana_cost,
    static_abilities::{CostIncrease, CostReduction},
};
fn probe(types: Vec<CardType>, sub: Vec<Subtype>, pips: Vec<ManaSymbol>) -> CardDefinition {
    let mut b = CardDefinitionBuilder::new(CardId::new(), "Cost probe")
        .subtypes(sub)
        .mana_cost(ManaCost::from_symbols(pips));
    if types.contains(&Creature) {
        b = b.power_toughness(PowerToughness::fixed(2, 2));
    }
    if types.contains(&Instant) || types.contains(&Sorcery) {
        b = b.with_spell_effect(vec![Effect::gain_life(1)]);
    }
    b.card_types(types).build()
}
fn shared(name: &str, route: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":route,"faces":[name]})).remove(0)
}
fn use_it(g: &mut GameState, s: ObjectId, trig: bool, i: usize) {
    let e = ability(g, s, trig, i);
    g.push_to_stack(e);
    ironsmith::game_loop::resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn base(g: &GameState, id: ObjectId) -> ManaCost {
    g.object(id).unwrap().mana_cost_owned().unwrap()
}
fn calc(g: &GameState, id: ObjectId) -> ManaCost {
    calculate_effective_mana_cost(g, A, g.object(id).unwrap(), &base(g, id))
}
fn cost(g: &mut GameState, ty: Vec<CardType>, pips: Vec<ManaSymbol>) -> ObjectId {
    g.create_object_from_definition(&probe(ty, vec![], pips), A, Zone::Hand)
}
fn normal(g: &GameState, id: ObjectId) -> LegalAction {
    offers(g, id).into_iter().next().expect("cast offered")
}
fn play(g: &mut GameState, id: ObjectId, x: u32, hook: usize) -> ObjectId {
    let a = normal(g, id);
    pay(g, a, false, x, hook);
    g.stack[0].object_id
}
fn imprint(c: &Case) {
    let types = match c.id {
        57545 => vec![
            vec![Artifact],
            vec![CardType::Battle],
            vec![Creature],
            vec![Enchantment],
            vec![Instant],
            vec![CardType::Kindred],
            vec![CardType::Planeswalker],
            vec![Sorcery],
        ],
        57546 => vec![vec![Sorcery]],
        _ => vec![vec![Artifact, Creature]],
    };
    for ts in types {
        let mut g = game();
        let anvil = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let card = cost(&mut g, ts.clone(), vec![Generic(1)]);
        let k = g.object(card).unwrap().stable_id;
        use_it(&mut g, anvil, true, 0);
        assert!(g.exile.contains(&g.find_object_by_stable_id(k).unwrap()));
        let other = cost(
            &mut g,
            if ts.contains(&Instant) {
                vec![Sorcery]
            } else {
                vec![Instant]
            },
            vec![Generic(3)],
        );
        assert_eq!(calc(&g, other).generic_mana_total(), 3);
        let id = cost(&mut g, ts, vec![Generic(3), Blue]);
        assert_eq!(calc(&g, id), ManaCost::from_symbols(vec![Generic(1), Blue]));
        match c.id {
            57546 => {
                let x = g.create_object_from_definition(&shared("Blaze", "blaze"), A, Zone::Hand);
                fund(&mut g, "{3}{R}");
                let s = play(&mut g, x, 5, 0);
                assert_eq!(g.object(s).unwrap().x_value, Some(5));
            }
            57547 | 57548 => {
                let x = cost(&mut g, vec![Creature], vec![Generic(1), Blue]);
                assert_eq!(calc(&g, x), ManaCost::from_symbols(vec![Blue]));
                modifier(&mut g, true, 1);
                assert_eq!(calc(&g, x), ManaCost::from_symbols(vec![Blue]));
                modifier(&mut g, true, 1);
                assert_eq!(calc(&g, x).generic_mana_total(), 1);
            }
            57549 => {
                fund(&mut g, "{1}{U}");
                play(&mut g, id, 1, 0);
            }
            _ => {}
        }
    }
}
// Raw life setters omit the event history consumed by turn-dependent costs.
fn life(g: &mut GameState, p: PlayerId, delta: i32) {
    let src = g.new_object_id();
    let e = if delta > 0 {
        Effect::gain_life(delta)
    } else {
        Effect::lose_life(-delta)
    };
    g.push_to_stack(StackEntry::ability(src, p, vec![e]));
    resolve_stack_entry(g).unwrap();
}
fn multi() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 2;
    g
}
fn rakdos(c: &Case) {
    let mut g = multi();
    let lord = g.create_object_from_definition(&c.def, A, Zone::Hand);
    fund(&mut g, "{B}{B}{R}{R}");
    assert!(offers(&g, lord).is_empty());
    if c.id == 51720 {
        let src = creature(&mut g, "Cheat", 1, 1);
        g.push_to_stack(StackEntry::ability(
            src,
            A,
            vec![Effect::put_onto_battlefield(
                ChooseSpec::SpecificObject(lord),
                false,
                ironsmith::PlayerFilter::You,
            )],
        ));
        resolve_stack_entry(&mut g).unwrap();
        assert_eq!(g.battlefield.len(), 2);
        return;
    }
    life(&mut g, B, -5);
    life(&mut g, B, 10);
    if c.id == 51718 {
        g.player_mut(B).unwrap().has_lost = true;
    }
    assert_eq!(g.player(B).unwrap().life, 25);
    if c.id == 51723 {
        modifier(&mut g, true, 2);
        assert_eq!(calc(&g, lord).generic_mana_total(), 2);
        assert!(offers(&g, lord).is_empty());
        fund(&mut g, "{2}");
    }
    let stable = g.object(lord).unwrap().stable_id;
    play(&mut g, lord, 1, 0);
    resolve_stack_entry(&mut g).unwrap();
    assert!(
        g.battlefield
            .contains(&g.find_object_by_stable_id(stable).unwrap())
    );
    let x = cost(&mut g, vec![Creature], vec![Generic(6), Red]);
    assert_eq!(
        calc(&g, x).generic_mana_total(),
        if c.id == 51723 { 3 } else { 1 }
    );
    let y = cost(&mut g, vec![Creature], vec![Generic(1), Red, Red]);
    modifier(&mut g, true, 2);
    assert_eq!(calc(&g, y), ManaCost::from_symbols(vec![Red, Red]));
}
fn ugin(c: &Case) {
    let mut g = game();
    let s = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    if c.id == 70821 {
        for n in 1..=3 {
            let x = cost(&mut g, vec![Artifact], vec![Generic(n)]);
            assert_eq!(calc(&g, x).mana_value(), u32::from(n).saturating_sub(2));
            assert_eq!(!offers(&g, x).is_empty(), n <= 2);
        }
        let id = cost(&mut g, vec![Artifact], vec![Generic(2), Green]);
        assert_eq!(calc(&g, id), base(&g, id));
        return;
    }
    if c.id == 70822 {
        let x = g.create_object_from_definition(&shared("Forest", "forest"), A, Zone::Battlefield);
        let id = creature(&mut g, "Colorless", 2, 2);
        let y = g.create_object_from_definition(
            &probe(vec![Creature], vec![], vec![Green]),
            A,
            Zone::Battlefield,
        );
        let e = ability(&g, s, false, 1);
        let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
            &g,
            e.ability_effects.as_ref().unwrap(),
            A,
            Some(s),
            None,
        );
        assert!(req[0].legal_targets.contains(&Target::Object(y)));
        for t in [x, id] {
            assert!(!req[0].legal_targets.contains(&Target::Object(t)));
        }
        return;
    }
    if c.id == 70823 {
        g.create_object_from_definition(
            &shared("Doubling Season", "doubling-season"),
            A,
            Zone::Battlefield,
        );
    }
    let mut pairs = vec![];
    for _ in 0..2 {
        let marker = g.create_object_from_definition(
            &probe(vec![Artifact], vec![], vec![Generic(3)]),
            A,
            Zone::Library,
        );
        let k = g.object(marker).unwrap().stable_id;
        let before = g.battlefield.clone();
        use_it(&mut g, s, false, 0);
        let spirits = g
            .battlefield
            .iter()
            .filter(|id| !before.contains(id))
            .copied()
            .collect::<Vec<_>>();
        assert_eq!(spirits.len(), if c.id == 70823 { 2 } else { 1 });
        assert!(g.exile.contains(&g.find_object_by_stable_id(k).unwrap()));
        pairs.push((k, spirits));
    }
    assert_eq!(g.exile.len(), 2);
    g.move_object_by_effect(s, Zone::Exile).unwrap();
    for (i, (k, tokens)) in pairs.into_iter().rev().enumerate() {
        for t in tokens {
            g.move_object_by_effect(t, Zone::Exile).unwrap();
            settle(&mut g);
            assert!(
                g.player(A)
                    .unwrap()
                    .hand
                    .contains(&g.find_object_by_stable_id(k).unwrap())
            );
            assert_eq!(g.player(A).unwrap().hand.len(), i + 1);
        }
    }
}
fn saheeli(c: &Case) {
    let mut g = game();
    let s = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    if c.id == 55656 {
        let e = ability(&g, s, false, 0);
        g.push_to_stack(e);
        let d = probe(vec![Artifact], vec![], vec![Generic(1)]);
        let x = g.create_object_from_definition(&d, A, Zone::Battlefield);
        g.create_object_from_definition(&d, A, Zone::Library);
        ironsmith::game_loop::resolve_stack_entry_with(&mut g, &mut First)
            .unwrap()
            .expect_complete();
        assert!(g.is_tapped(x));
        assert_eq!(g.player(A).unwrap().hand.len(), 1);
        return;
    }
    if matches!(c.id, 55657 | 55658) {
        let unit = g.create_object_from_definition(
            &probe(vec![Artifact, Creature], vec![], vec![Generic(3)]),
            A,
            Zone::Battlefield,
        );
        let x = cost(&mut g, vec![Artifact], vec![Generic(3), Blue]);
        let y = cost(&mut g, vec![Artifact], vec![Generic(1), Blue]);
        for n in 1..=2 {
            use_it(&mut g, s, false, 2);
            assert_eq!(g.current_power(unit), Some(2 + n));
            assert_eq!(g.current_toughness(unit), Some(2 + n));
            assert_eq!(calc(&g, x).generic_mana_total(), (3 - n) as u32);
            assert_eq!(calc(&g, y), ManaCost::from_symbols(vec![Blue]));
        }
        return;
    }
    for _ in 0..3 {
        g.create_object_from_definition(
            &probe(vec![Artifact], vec![], vec![Generic(1)]),
            A,
            Zone::Battlefield,
        );
    }
    use_it(&mut g, s, false, 1);
    let (n, hook) = match c.id {
        55684 => (4, 55684),
        55685 => {
            modifier(&mut g, true, 2);
            (2, 0)
        }
        _ => (1, 0),
    };
    let id = cost(&mut g, vec![Sorcery], vec![Generic(n), Blue]);
    fund(&mut g, if n == 1 { "{U}" } else { "{1}{U}" });
    g.refresh_continuous_state().unwrap();
    assert_eq!(
        calc(&g, id).generic_mana_total(),
        u32::from(n != 1),
        "three artifacts grant three affinity discount"
    );
    let spell = play(&mut g, id, 1, hook);
    assert_eq!(
        UnifiedObjectSnapshot::from_object_id(&g, spell)
            .unwrap()
            .mana_value(),
        u32::from(n) + 1
    );
}
fn undaunted(c: &Case) {
    let mut g = multi();
    creature(&mut g, "First", 1, 1);
    creature(&mut g, "Second", 1, 1);
    let (id, mana) = if matches!(c.id, 18995 | 18997) {
        let s = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let x = g.create_object_from_definition(
            &probe(vec![Creature], vec![], vec![Generic(6), Green]),
            A,
            Zone::Library,
        );
        let key = g.object(x).unwrap().stable_id;
        use_it(&mut g, s, true, 0);
        let grant = g.find_object_by_stable_id(key).unwrap();
        assert!(g.exile.contains(&grant));
        (grant, "{4}{G}")
    } else {
        let x = g.create_object_from_definition(&c.def, A, Zone::Hand);
        (
            x,
            match c.id {
                12087 => "{4}{U}",
                14877 => "{3}{B}",
                17535 => "{4}{R}",
                57366 => "{4}{G}",
                63567 => "{4}{W}",
                _ => unreachable!(),
            },
        )
    };
    let mv = base(&g, id).mana_value();
    fund(&mut g, mana);
    let mut early = g.clone();
    early.player_mut(PlayerId(2)).unwrap().has_lost = true;
    early.refresh_continuous_state().unwrap();
    assert!(
        offers(&early, id).is_empty(),
        "opponent eliminated before casting, quote {:?}",
        calc(&early, id)
    );
    let spell = play(&mut g, id, 1, if c.id == 18997 { 0 } else { c.id });
    assert_eq!(
        UnifiedObjectSnapshot::from_object_id(&g, spell)
            .unwrap()
            .mana_value(),
        mv
    );
}
fn maro(c: &Case) {
    let mut g = game();
    let m = g.create_object_from_definition(&shared("Maro", "maro"), A, Zone::Battlefield);
    for _ in 0..2 {
        cost(&mut g, vec![Artifact], vec![Generic(1)]);
    }
    let x = g.create_object_from_definition(&c.def, A, Zone::Hand);
    assert_eq!(g.current_power(m), Some(3));
    let mana = match c.id {
        26380 | 26382 => "{6}{W}",
        26385 | 26387 => "{6}{G}",
        67017 => "{5}{G}{G}",
        67364 => "{8}{G}",
        67461 => "{4}{G}{G}",
        _ => unreachable!(),
    };
    fund(&mut g, mana);
    play(&mut g, x, 1, 0);
    assert_eq!(g.current_power(m), Some(2));
    assert_eq!(g.current_toughness(m), Some(2));
}
fn floor(c: &Case) {
    let mut g = game();
    if c.id == 22328 {
        g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let id = cost(&mut g, vec![Creature], vec![Generic(4), Green, Green]);
        assert_eq!(calc(&g, id).generic_mana_total(), 4);
        life(&mut g, A, 9);
        assert_eq!(calc(&g, id), ManaCost::from_symbols(vec![Green, Green]));
        return;
    }
    let d = if c.id == 26111 {
        g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        shared("Bedlam Reveler", "bedlam-reveler")
    } else {
        c.def.clone()
    };
    let x = g.create_object_from_definition(&d, A, Zone::Hand);
    let initial = base(&g, x);
    match c.id {
        7126 | 15907 | 66530 => {
            let count = if c.id == 15907 { 2 } else { 10 };
            for i in 0..count {
                let def = probe(vec![Creature], vec![], vec![Generic(1)]);
                let b = if i % 2 == 0 {
                    g.create_object_from_definition(&def, A, Zone::Battlefield)
                } else {
                    g.create_token_object_from_definition(&def, A, Zone::Battlefield)
                };
                let k = g.object(b).unwrap().stable_id;
                g.push_to_stack(StackEntry::ability(
                    x,
                    A,
                    vec![Effect::sacrifice(ObjectFilter::creature(), 1)],
                ));
                resolve_stack_entry(&mut g).unwrap();
                if i % 2 == 0 {
                    let dead = g.find_object_by_stable_id(k).unwrap();
                    g.move_object_by_effect(dead, Zone::Exile).unwrap();
                }
            }
            if c.id == 15907 {
                assert_eq!(
                    calc(&g, x).generic_mana_total(),
                    initial.generic_mana_total() - 4
                );
                return;
            }
        }
        20235 | 75660 => {
            let attackers: Vec<_> = (0..6).map(|_| creature(&mut g, "Attacker", 2, 2)).collect();
            attack(&mut g, &attackers);
        }
        21594 => {
            modifier(&mut g, true, 2);
            for _ in 0..initial.generic_mana_total() + 2 {
                g.create_object_from_definition(
                    &probe(vec![Artifact], vec![], vec![Generic(1)]),
                    A,
                    Zone::Battlefield,
                );
            }
        }
        26111 => {
            assert_eq!(calc(&g, x).generic_mana_total(), 7);
            for _ in 0..7 {
                g.create_object_from_definition(
                    &probe(vec![Instant], vec![], vec![Blue]),
                    A,
                    Zone::Graveyard,
                );
            }
        }
        62091 => {
            life(&mut g, A, 12);
        }
        67120 => {
            g.create_object_from_definition(
                &probe(vec![Instant, Sorcery], vec![], vec![Blue]),
                A,
                Zone::Graveyard,
            );
            assert_eq!(
                calc(&g, x).generic_mana_total(),
                initial.generic_mana_total() - 1
            );
            return;
        }
        76360 => {
            for sub in [
                Subtype::Forest,
                Subtype::Mountain,
                Subtype::Plains,
                Subtype::Swamp,
                Subtype::Island,
            ] {
                g.create_object_from_definition(
                    &probe(vec![CardType::Land], vec![sub], vec![]),
                    A,
                    Zone::Battlefield,
                );
            }
            modifier(&mut g, false, 3);
        }
        _ => unreachable!(),
    }
    assert_eq!(
        calc(&g, x),
        initial.reduce_generic(initial.generic_mana_total())
    );
}
fn colored(c: &Case) {
    let mut g = game();
    if c.id == 49343 {
        let x = cost(&mut g, vec![Creature], vec![Generic(5), Blue]);
        for n in [5, 3, 1, 0] {
            assert_eq!(calc(&g, x).generic_mana_total(), n);
            g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        }
        return;
    }
    let (a, b, sub) = if c.id < 50000 {
        (White, Black, Subtype::Cleric)
    } else {
        (Black, Red, Subtype::Minotaur)
    };
    let mut d = probe(vec![Creature], vec![sub], vec![Generic(3), a, b, a, b]);
    let x = g.create_object_from_definition(&d, A, Zone::Hand);
    assert_eq!(calc(&g, x).mana_value(), 7);
    g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    assert_eq!(calc(&g, x).mana_value(), 5);
    if matches!(c.id, 19512 | 51559) {
        for symbol in [a, b] {
            d.card.mana_cost = Some(ManaCost::from_pips(vec![vec![symbol, Green]]));
            let y = g.create_object_from_definition(&d, A, Zone::Hand);
            assert!(!offers(&g, y).is_empty(), "choose reducible hybrid half");
        }
    }
    if matches!(c.id, 19513 | 51561) {
        let total = ManaCost::from_symbols(vec![Generic(2), a, b]);
        d.alternative_casts
            .push(ironsmith::AlternativeCastingMethod::alternative_cost(
                "Alternate",
                Some(total),
                vec![],
            ));
        let y = g.create_object_from_definition(&d, A, Zone::Hand);
        fund(&mut g, "{2}");
        let a = alternate(&g, y).unwrap();
        announce(&mut g, a, false);
    }
    g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    assert_eq!(calc(&g, x), ManaCost::from_generic(3));
}
fn variable(c: &Case) {
    let mut g = game();
    if matches!(c.id, 14657 | 14658) {
        g.create_object_from_definition(&c.faces[1], A, Zone::Battlefield);
    } else if matches!(c.id, 18277 | 70797) {
        modifier(&mut g, false, 2);
    } else {
        g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    }
    if c.id == 14657 {
        let x = cost(&mut g, vec![Instant], vec![Black]);
        modifier(&mut g, true, 2);
        assert_eq!(calc(&g, x), ManaCost::from_symbols(vec![Generic(1), Black]));
        return;
    }
    let (d, x, p) = match c.id {
        14658 => (probe(vec![Sorcery], vec![], vec![X, X, Black]), 2, "{3}{B}"),
        18277 => (c.def.clone(), 5, "{B}{B}{B}{B}{B}"),
        24997 => (probe(vec![Artifact], vec![], vec![X]), 5, "{4}"),
        25919 => (
            probe(vec![Creature], vec![Subtype::Hydra], vec![X, Green, Green]),
            6,
            "{2}{G}{G}",
        ),
        28111 => (shared("Hungering Hydra", "hungering-hydra"), 5, "{5}{G}"),
        70797 => {
            modifier(&mut g, true, 1);
            (c.def.clone(), 5, "{4}")
        }
        _ => unreachable!(),
    };
    let id = g.create_object_from_definition(&d, A, Zone::Hand);
    let key = g.object(id).unwrap().stable_id;
    fund(&mut g, p);
    let spell = play(&mut g, id, x, 0);
    assert_eq!(g.object(spell).unwrap().x_value, Some(x));
    if matches!(c.id, 70797 | 28111) {
        resolve_stack_entry(&mut g).unwrap();
        let b = g.find_object_by_stable_id(key).unwrap();
        assert_eq!(g.counter_count(b, CounterType::PlusOnePlusOne), x);
    }
}
fn active(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==id))
}
fn activated(c: &Case) {
    let mut g = game();
    let s = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    g.remove_summoning_sickness(s);
    match c.id {
        55045 | 75347 => {
            let color = if c.id == 55045 {
                life(&mut g, A, -6);
                Red
            } else {
                life(&mut g, A, 6);
                Blue
            };
            let id = cost(&mut g, vec![Instant], vec![Generic(3), color, color]);
            assert_eq!(calc(&g, id).generic_mana_total(), 3);
            use_it(&mut g, s, false, 0);
            assert_eq!(calc(&g, id), ManaCost::from_symbols(vec![color, color]));
        }
        69387 => {
            let src = g.create_object_from_definition(
                &shared("Drana, Kalastria Bloodchief", "drana-kalastria-bloodchief"),
                A,
                Zone::Battlefield,
            );
            fund(&mut g, "{3}{B}{B}");
            let a = active(&g, src).unwrap();
            pay(&mut g, a, false, 5, 0);
            assert_eq!(g.stack[0].x_value, Some(5));
        }
        69390 => {
            let d = CardDefinitionBuilder::new(CardId::new(), "User")
                .card_types(vec![Creature])
                .power_toughness(PowerToughness::fixed(2, 2))
                .with_activated(
                    TotalCost::mana(ManaCost::from_symbols(vec![Red])),
                    vec![Effect::gain_life(1)],
                )
                .build();
            let src = g.create_object_from_definition(&d, A, Zone::Battlefield);
            g.create_object_from_definition(
                &shared("Suppression Field", "suppression-field"),
                B,
                Zone::Battlefield,
            );
            fund(&mut g, "{R}");
            let a = active(&g, src).unwrap();
            g.move_object_by_effect(s, Zone::Exile).unwrap();
            assert!(active(&g, src).is_none());
            g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            announce(&mut g, a, false);
        }
        43082 => {
            // Exclude the District's own mana ability from the free-activation test.
            g.tap(s);
            for i in 0..4 {
                assert!(active(&g, s).is_none());
                let mut d = probe(
                    vec![if i % 2 == 0 {
                        Creature
                    } else {
                        CardType::Planeswalker
                    }],
                    vec![],
                    vec![Generic(1)],
                );
                if i == 0 {
                    d.card.card_types.push(CardType::Planeswalker);
                }
                d.card.supertypes.push(ironsmith::Supertype::Legendary);
                d.card.name = format!("Legend {i}");
                g.create_object_from_definition(&d, A, Zone::Battlefield);
            }
            let a = active(&g, s).unwrap();
            announce(&mut g, a, false);
            resolve_stack_entry(&mut g).unwrap();
            assert_eq!(g.current_power(s), Some(3));
        }
        5372 | 65251 => {
            if c.id == 5372 {
                let d = CardDefinitionBuilder::new(CardId::new(), "Large")
                    .card_types(vec![Creature])
                    .subtypes(vec![Subtype::Wurm])
                    .power_toughness(PowerToughness::fixed(10, 10))
                    .build();
                g.create_object_from_definition(&d, A, Zone::Battlefield);
            } else {
                for _ in 0..7 {
                    g.create_object_from_definition(
                        &probe(vec![Artifact], vec![], vec![Generic(1)]),
                        A,
                        Zone::Battlefield,
                    );
                }
            }
            assert!(active(&g, s).is_none());
            fund(&mut g, if c.id == 5372 { "{G}" } else { "{U}" });
            let a = active(&g, s).unwrap();
            announce(&mut g, a, false);
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "imprint" => imprint(c),
        "rakdos" => rakdos(c),
        "ugin" => ugin(c),
        "saheeli" => saheeli(c),
        "blitz" => temporary(
            c,
            "blitz",
            match c.id {
                30585 => "copy",
                30587 => "response",
                30588 => "departure",
                30589 => "death",
                30590 => "optional",
                _ => unreachable!(),
            },
            "{4}",
        ),
        "undaunted" => undaunted(c),
        "maro" => maro(c),
        "floor" => floor(c),
        "colored" => colored(c),
        "x" => variable(c),
        "activated" => activated(c),
        _ => unreachable!(),
    }
}
