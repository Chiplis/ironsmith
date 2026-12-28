//! Cast the printed emerge method, tracking the chosen sacrifice and payment.
//! Scavenge uses the full activation path and an intervening change to power.
use super::*;
use ironsmith::{
    Ability, AbilityKind, CastingMethod, Effect, LegalAction, ManaCost, ManaSymbol, ObjectFilter,
    OptionalCost, PlayerFilter, PriorityLoopState, PriorityResponse, StackEntry, StaticAbility,
    Target, TotalCost, TriggerQueue, UnifiedObjectSnapshot, Value,
    costs::Cost,
    decision::{GameProgress, SelectFirstDecisionMaker},
    decisions::context::DecisionContext,
    game_loop::{
        CastStage, apply_decision_context_with_dm as answer,
        apply_priority_response_with_dm as respond, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    static_abilities::CostReduction,
    triggers::Trigger,
};
fn fund(g: &mut GameState, mana: &str) {
    for pip in mana.trim_matches(['{', '}']).split("}{") {
        let pool = &mut g.player_mut(A).unwrap().mana_pool;
        match pip {
            "B" => pool.black += 1,
            "G" => pool.green += 1,
            "R" => pool.red += 1,
            "U" => pool.blue += 1,
            "W" => pool.white += 1,
            "C" => pool.colorless += 1,
            n => pool.colorless += n.parse::<u64>().unwrap(),
        }
    }
}
fn actions(g: &GameState, id: ObjectId) -> Vec<LegalAction> {
    ironsmith::compute_legal_actions(g,A).unwrap().into_iter().filter(|a|matches!(a,
        LegalAction::CastSpell{spell_id,..}|LegalAction::ActivateAbility{source:spell_id,..} if *spell_id==id)).collect()
}
fn play(g: &mut GameState, action: LegalAction, kick: bool) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    let mut state = PriorityLoopState::new(g.players_in_game());
    let dm = &mut SelectFirstDecisionMaker;
    let mut p = respond(
        g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(action.clone()),
        dm,
    )
    .unwrap();
    for _ in 0..32 {
        if state.pending_cast.is_none()
            && state.pending_activation.is_none()
            && state.pending_method_selection.is_none()
        {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = p else {
            panic!("incomplete payment")
        };
        assert!(
            !matches!(ctx, DecisionContext::Priority(_)),
            "priority during payment"
        );
        p = if let Some(methods) = &state.pending_method_selection {
            let LegalAction::CastSpell { casting_method, .. } = &action else {
                panic!("method for activation")
            };
            let i = methods
                .available_methods
                .iter()
                .position(|m| m.method == *casting_method)
                .unwrap();
            respond(
                g,
                &mut q,
                &mut state,
                &PriorityResponse::CastingMethodChoice(i),
                dm,
            )
        } else if state
            .pending_cast
            .as_ref()
            .is_some_and(|p| p.stage == CastStage::ChoosingOptionalCosts)
        {
            let payment = if kick { vec![(0, 1)] } else { vec![] };
            respond(
                g,
                &mut q,
                &mut state,
                &PriorityResponse::OptionalCosts(payment),
                dm,
            )
        } else if matches!(&ctx,DecisionContext::Number(n) if n.is_x_value) {
            respond(g, &mut q, &mut state, &PriorityResponse::XValue(0), dm)
        } else {
            answer(g, &mut q, &mut state, &ctx, dm)
        }
        .unwrap();
    }
    assert!(
        state.pending_cast.is_none()
            && state.pending_activation.is_none()
            && state.pending_method_selection.is_none()
    );
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn reduction() -> Ability {
    Ability::static_ability(StaticAbility::new(CostReduction::new(
        ObjectFilter::default().with_type(CardType::Creature),
        Value::Fixed(1),
    )))
}
fn emerge(c: &Case, k: &str, generic: u32, colored: &str, mv: u32) {
    let artifact = c.name == "Crabomination";
    let kind = if artifact {
        CardType::Artifact
    } else {
        CardType::Creature
    };
    let payment = match k {
        "large" => 12,
        "zero" => 0,
        "source" => 1,
        _ => 3,
    };
    let mut g = game();
    let mut d = c.def.clone();
    let additional = k == "additional";
    if additional {
        // Exercise a mandatory payment, a kicker and a distinct zero-price route.
        d.additional_cost = TotalCost::from_cost(Cost::life(2));
        d.optional_costs
            .push(OptionalCost::kicker(TotalCost::from_cost(Cost::life(1))));
        d.alternative_casts.extend(
            CardDefinitionBuilder::new(CardId::new(), "Separate method")
                .overload(ManaCost::new())
                .build()
                .alternative_casts,
        );
    }
    let index = c
        .def
        .alternative_casts
        .iter()
        .position(|a| a.sacrifice_reduces_generic_by_mana_value())
        .expect("emerge");
    let spell = g.create_object_from_definition(&d, A, Zone::Hand);
    let stable = g.object(spell).unwrap().stable_id;
    let action = LegalAction::CastSpell {
        spell_id: spell,
        from_zone: Zone::Hand,
        casting_method: CastingMethod::Alternative(index),
    };
    let mut m = CardDefinitionBuilder::new(CardId::new(), "Material")
        .card_types(vec![kind])
        .power_toughness(PowerToughness::fixed(2, 2));
    if k == "zero" {
        m = m.token();
    } else if matches!(k, "x" | "printed") {
        m = m.mana_cost(ManaCost::from_symbols(vec![
            ManaSymbol::X,
            ManaSymbol::Generic(3),
        ]));
    } else {
        m = m.mana_cost(ManaCost::from_generic(payment));
    }
    let watcher = || {
        Trigger::spell_cast(
            Some(ObjectFilter::default().with_type(CardType::Creature)),
            PlayerFilter::You,
        )
    };
    if k == "source" {
        m = m
            .with_ability(reduction())
            .with_ability(Ability::mana(
                TotalCost::from_cost(Cost::tap()),
                vec![ManaSymbol::Colorless],
            ))
            .with_trigger(watcher(), vec![Effect::gain_life(1)]);
    }
    let mut m = m.build();
    if k == "printed" {
        // The battlefield object's earlier alternative payment and kicker
        // must not replace or augment its printed mana value.
        m.optional_costs.push(OptionalCost::kicker(TotalCost::mana(
            ManaCost::from_generic(4),
        )));
        m.alternative_casts.extend(
            CardDefinitionBuilder::new(CardId::new(), "Other route")
                .overload(ManaCost::from_generic(1))
                .build()
                .alternative_casts,
        );
    }
    let material = if k == "zero" {
        g.create_token_object_from_definition(&m, A, Zone::Battlefield)
    } else {
        g.create_object_from_definition(&m, A, Zone::Battlefield)
    };
    if k == "printed" {
        let mut paid = ironsmith::OptionalCostsPaid::from_costs(&m.optional_costs);
        paid.pay_times(0, 1);
        let obj = g.object_mut(material).unwrap();
        obj.optional_costs_paid = paid;
        obj.cast_alternative_method = Some(Box::new(m.alternative_casts[0].clone()));
    }
    let identity = g.object(material).unwrap().stable_id;
    g.remove_summoning_sickness(material);
    let observer = CardDefinitionBuilder::new(CardId::new(), "Independent observer")
        .card_types(vec![CardType::Enchantment])
        .with_trigger(watcher(), vec![Effect::gain_life(2)])
        .build();
    let witness = g.create_object_from_definition(&observer, A, Zone::Battlefield);
    assert_eq!(
        UnifiedObjectSnapshot::from_object_id(&g, material)
            .unwrap()
            .mana_value(),
        payment
    );
    if k == "normal" {
        let mut normal = g.clone();
        fund(&mut normal, &d.card.mana_cost.as_ref().unwrap().to_oracle());
        let pay = LegalAction::CastSpell {
            spell_id: spell,
            from_zone: Zone::Hand,
            casting_method: CastingMethod::Normal,
        };
        assert!(actions(&normal, spell).contains(&pay));
        play(&mut normal, pay, false);
        let normal_id = normal.find_object_by_stable_id(stable).unwrap();
        assert_eq!(normal.object(normal_id).unwrap().zone, Zone::Stack);
        assert_eq!(
            UnifiedObjectSnapshot::from_object_id(&normal, normal_id)
                .unwrap()
                .mana_value(),
            mv
        );
        assert!(normal.battlefield.contains(&material));
        assert_eq!(normal.player(A).unwrap().mana_pool.total(), 0);
    }
    // Only the timing scenario supplies a discount and the last generic mana.
    let remaining = generic.saturating_sub(payment) - if k == "source" { 2 } else { 0 };
    g.player_mut(A).unwrap().mana_pool.colorless += u64::from(remaining);
    let mut short = g.clone();
    // Keep the total constant while replacing one colored pip with generic mana.
    let mut colors = colored
        .trim_matches(['{', '}'])
        .split("}{")
        .collect::<Vec<_>>();
    let lost = colors.pop().unwrap();
    assert_ne!(lost, "C");
    short.player_mut(A).unwrap().mana_pool.colorless += 1;
    for pip in colors {
        fund(&mut short, pip);
    }
    assert!(
        !actions(&short, spell).contains(&action),
        "color requirement waived"
    );
    fund(&mut g, colored);
    let mut wrong = g.clone();
    wrong.move_object_by_effect(material, Zone::Exile).unwrap();
    let wrong_type = if artifact {
        CardType::Creature
    } else {
        CardType::Artifact
    };
    let other = CardDefinitionBuilder::new(CardId::new(), "Wrong type")
        .card_types(vec![wrong_type])
        .mana_cost(ManaCost::from_generic(12))
        .power_toughness(PowerToughness::fixed(3, 3))
        .build();
    wrong.create_object_from_definition(&other, A, Zone::Battlefield);
    assert!(
        !actions(&wrong, spell).contains(&action),
        "wrong sacrifice type"
    );
    if additional {
        let mut poor = g.clone();
        poor.player_mut(A).unwrap().life = 1;
        assert!(
            !actions(&poor, spell).contains(&action),
            "mandatory cost ignored"
        );
    }
    assert!(
        actions(&g, spell).contains(&action),
        "emerge unavailable at the exact price"
    );
    let q = play(&mut g, action, additional);
    assert!(!g.battlefield.contains(&material));
    if k != "zero" {
        let new = g.find_object_by_stable_id(identity).unwrap();
        assert_eq!(g.object(new).unwrap().zone, Zone::Graveyard);
    }
    let id = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.object(id).unwrap().zone, Zone::Stack);
    assert_eq!(
        UnifiedObjectSnapshot::from_object_id(&g, id)
            .unwrap()
            .mana_value(),
        mv
    );
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    assert_eq!(g.player(A).unwrap().life, if additional { 17 } else { 20 });
    if k == "source" {
        assert!(!q.entries.iter().any(|t| t.source == material));
        assert!(
            q.entries.iter().any(|t| t.source == witness)
                || g.stack
                    .iter()
                    .any(|e| e.is_ability && e.object_id == witness)
        );
    }
}

fn scavenge_actions(g: &GameState, id: ObjectId) -> Vec<LegalAction> {
    actions(g, id)
        .into_iter()
        .filter(|a| matches!(a, LegalAction::ActivateAbility { .. }))
        .collect()
}
fn scavenge(c: &Case, price: &str, power: &str) {
    let mut g = game();
    let target = creature(&mut g, "Collector", 2, 2);
    let card = g.create_object_from_definition(&c.def, A, Zone::Graveyard);
    let identity = g.object(card).unwrap().stable_id;
    let material = CardDefinitionBuilder::new(CardId::new(), "Contributor")
        .card_types(vec![CardType::Creature])
        .mana_cost(ManaCost::from_generic(4))
        .power_toughness(PowerToughness::fixed(2, 2))
        .build();
    let mut contributing = vec![];
    let n = match c.name.as_str() {
        "Boneyard Mycodrax" => {
            for _ in 0..3 {
                contributing.push(g.create_object_from_definition(&material, A, Zone::Graveyard));
            }
            3
        }
        "Dodgy Jalopy" => {
            contributing.push(g.create_object_from_definition(&material, A, Zone::Battlefield));
            4
        }
        _ => power.parse::<u32>().unwrap(),
    };
    fund(&mut g, price);
    g.turn.phase = Phase::Combat;
    assert!(
        scavenge_actions(&g, card).is_empty(),
        "only at sorcery speed"
    );
    g.turn.phase = Phase::FirstMain;
    let options = scavenge_actions(&g, card);
    assert_eq!(options.len(), 1);
    play(&mut g, options[0].clone(), false);
    let exiled = g.find_object_by_stable_id(identity).unwrap();
    assert_eq!(g.object(exiled).unwrap().zone, Zone::Exile);
    assert!(!g.player(A).unwrap().graveyard.contains(&card));
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    assert_eq!(
        g.stack.last().unwrap().targets,
        vec![Target::Object(target)]
    );
    assert_eq!(g.counter_count(target, CounterType::PlusOnePlusOne), 0);
    for id in contributing {
        g.move_object_by_effect(id, Zone::Exile).unwrap();
    }
    resolve_stack_entry_with(&mut g, &mut SelectFirstDecisionMaker)
        .unwrap()
        .expect_complete();
    assert_eq!(g.counter_count(target, CounterType::PlusOnePlusOne), n);
}

fn grant(c: &Case, k: &str) {
    let mut g = game();
    creature(&mut g, "Collector", 3, 3);
    let d = if k == "multiple" {
        super::subject(&serde_json::json!({"route":"slitherhead","faces":["Slitherhead"]}))
            .remove(0)
    } else {
        CardDefinitionBuilder::new(CardId::new(), "Scavenge donor")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(4, 2))
            .mana_cost(ManaCost::from_symbols(vec![
                ManaSymbol::X,
                ManaSymbol::Generic(1),
                ManaSymbol::Green,
            ]))
            .overload(ManaCost::new())
            .build()
    };
    let grave = g.create_object_from_definition(&d, A, Zone::Graveyard);
    let identity = g.object(grave).unwrap().stable_id;
    let provider = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    if k == "discount" {
        let discount = CardDefinitionBuilder::new(CardId::new(), "Creature spell discount")
            .card_types(vec![CardType::Enchantment])
            .with_ability(reduction())
            .build();
        g.create_object_from_definition(&discount, A, Zone::Battlefield);
    }
    if k == "multiple" {
        assert_eq!(
            scavenge_actions(&g, grave).len(),
            1,
            "printed free scavenge"
        );
    } else {
        for mana in ["{2}", "{G}"] {
            let mut trial = g.clone();
            fund(&mut trial, mana);
            assert!(
                scavenge_actions(&trial, grave).is_empty(),
                "scavenge available for {mana}"
            );
        }
        fund(&mut g, "{1}");
    }
    fund(&mut g, "{G}");
    let options = scavenge_actions(&g, grave);
    assert_eq!(options.len(), if k == "multiple" { 2 } else { 1 });
    let mut spent = vec![];
    for action in options {
        let mut trial = g.clone();
        play(&mut trial, action, false);
        let exiled = trial.find_object_by_stable_id(identity).unwrap();
        assert_eq!(trial.object(exiled).unwrap().zone, Zone::Exile);
        let Target::Object(target) = trial.stack.last().unwrap().targets[0] else {
            panic!("target creature")
        };
        let before = trial.counter_count(target, CounterType::PlusOnePlusOne);
        spent.push(trial.player(A).unwrap().mana_pool.total());
        if target != provider {
            trial.move_object_by_effect(provider, Zone::Exile).unwrap();
        }
        resolve_stack_entry_with(&mut trial, &mut SelectFirstDecisionMaker)
            .unwrap()
            .expect_complete();
        assert_eq!(
            trial.counter_count(target, CounterType::PlusOnePlusOne),
            before + if k == "multiple" { 1 } else { 4 }
        );
        assert!(scavenge_actions(&trial, exiled).is_empty());
    }
    spent.sort();
    assert_eq!(spent, if k == "multiple" { vec![0, 1] } else { vec![0] });
}

fn snapcaster(c: &Case) {
    let mage =
        super::subject(&serde_json::json!({"route":"snapcaster-mage","faces":["Snapcaster Mage"]}))
            .remove(0);
    let program = mage
        .abilities
        .iter()
        .find_map(|a| match &a.kind {
            AbilityKind::Triggered(t) => Some(t.effects.clone()),
            _ => None,
        })
        .unwrap();
    for zero in [true, false] {
        let mut g = game();
        let src = g.create_object_from_definition(&mage, A, Zone::Battlefield);
        let mut d = c.def.clone();
        assert!(d.card.mana_cost.is_none());
        if zero {
            d.card.mana_cost = Some(ManaCost::from_generic(0));
        }
        let id = g.create_object_from_definition(&d, A, Zone::Graveyard);
        assert!(actions(&g, id).is_empty());
        g.push_to_stack(
            StackEntry::ability(src, A, program.clone()).with_targets(vec![Target::Object(id)]),
        );
        resolve_stack_entry_with(&mut g, &mut SelectFirstDecisionMaker)
            .unwrap()
            .expect_complete();
        let offered = actions(&g, id).iter().any(|a| {
            matches!(
                a,
                LegalAction::CastSpell {
                    from_zone: Zone::Graveyard,
                    ..
                }
            )
        });
        assert_eq!(offered, zero, "explicit zero cost = {zero}");
    }
}
pub(super) fn run(c: &Case) {
    let parts = c.scenario.split(':').collect::<Vec<_>>();
    match parts.as_slice() {
        ["snapcaster"] => snapcaster(c),
        ["scavenge", price, power] => scavenge(c, price, power),
        ["grant", k] => grant(c, k),
        [k, generic, colored, mv] => {
            emerge(c, k, generic.parse().unwrap(), colored, mv.parse().unwrap())
        }
        _ => unreachable!(),
    }
}
