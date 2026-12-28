use super::*;
use ManaSymbol::{Black, Blue, Colorless, Generic, Green, Red, White};
use ironsmith::{
    AlternativeCastingMethod, AttackTarget, AttackerInfo, CastingMethod, CombatState, LegalAction,
    ManaCost, ManaSymbol, Step,
    costs::PaymentReason,
    decision::{SelectFirstDecisionMaker, spell_mana_cost_for_cast},
    mana_payment::{
        ManaPaymentExecution, ManaPaymentFailure, ManaPaymentRequest, execute_mana_payment_plan,
        plan_first_mana_payment,
    },
};

fn pay(g: &mut GameState, r: &ManaPaymentRequest) {
    let plan = plan_first_mana_payment(g, r).expect("payment should be possible");
    assert_eq!(
        execute_mana_payment_plan(g, r, &plan, &mut SelectFirstDecisionMaker).unwrap(),
        ManaPaymentExecution::Paid
    );
}
fn denied(g: &GameState, r: &ManaPaymentRequest) {
    assert!(
        matches!(
            plan_first_mana_payment(g, r),
            Err(ManaPaymentFailure::NoLegalPlan)
        ),
        "unexpected payment plan: {:?}",
        plan_first_mana_payment(g, r)
    );
}

fn helper(g: &mut GameState, artifact: bool, mana: bool) -> ObjectId {
    let mut d = CardDefinitionBuilder::new(CardId::new(), "Red and blue helper")
        .card_types(vec![if artifact {
            CardType::Artifact
        } else {
            CardType::Creature
        }])
        .mana_cost(ManaCost::from_symbols(vec![Red, Blue]))
        .power_toughness(PowerToughness::fixed(2, 2));
    if mana {
        d = d.taps_for(Colorless);
    }
    let id = g.create_object_from_definition(&d.build(), A, Zone::Battlefield);
    if mana {
        g.remove_summoning_sickness(id);
    } else {
        g.set_summoning_sick(id);
    }
    id
}
use ironsmith::{
    Ability, ObjectFilter, PriorityLoopState, PriorityResponse, StackEntry, StaticAbility, Subtype,
    Supertype, TotalCost, TriggerQueue, UnifiedObjectSnapshot, Value,
    decision::{GameProgress, calculate_effective_mana_cost},
    decisions::context::DecisionContext,
    game_loop::{
        apply_decision_context_with_dm as answer, apply_priority_response_with_dm as respond,
        resolve_stack_entry,
    },
    static_abilities::{CostIncrease, CostReduction},
};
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
fn action(g: &mut GameState, a: LegalAction) {
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut q = TriggerQueue::new();
    let mut dm = SelectFirstDecisionMaker;
    let mut p = respond(
        g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(a),
        &mut dm,
    )
    .unwrap();
    for _ in 0..36 {
        if state.pending_cast.is_none()
            && state.pending_method_selection.is_none()
            && state.pending_activation.is_none()
        {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = p else {
            panic!("action interrupted")
        };
        p = if matches!(&ctx,DecisionContext::Number(n) if n.is_x_value) {
            respond(g, &mut q, &mut state, &PriorityResponse::XValue(1), &mut dm)
        } else {
            answer(g, &mut q, &mut state, &ctx, &mut dm)
        }
        .unwrap();
    }
    assert!(
        state.pending_cast.is_none()
            && state.pending_method_selection.is_none()
            && state.pending_activation.is_none()
    );
}
fn grant(c: &Case, k: &str) {
    let name = c.name.split(" // ").next().unwrap();
    let artifact = matches!(name, "Inspiring Statuary" | "Archway of Innovation");
    let mut g = game();
    let temporary = matches!(name, "Archway of Innovation" | "Wand of the Worldsoul");
    let inherent = name == "Hogaak, Arisen Necropolis";
    let mut grant_id = None;
    if !inherent {
        let origin = if name == "Invasion of Segovia" {
            c.faces.last().unwrap()
        } else {
            &c.def
        };
        let id = g.create_object_from_definition(origin, A, Zone::Battlefield);
        grant_id = Some(id);
        if temporary {
            g.untap(id);
            if artifact {
                fund(&mut g, "U");
            }
            let activate = ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==id))
                .unwrap();
            action(&mut g, activate);
            resolve_stack_entry(&mut g).unwrap();
        }
        g.tap(id);
    }
    let types = match name {
        "Chief Engineer" | "Peri Brown" => CardType::Artifact,
        "Dazzling Theater" | "Eirdu, Carrier of Dawn" | "We Ride at Dawn" => CardType::Creature,
        _ => CardType::Instant,
    };
    let probe = CardDefinitionBuilder::new(CardId::new(), "Payment probe")
        .card_types(vec![types])
        .supertypes(vec![Supertype::Legendary])
        .mana_cost(ManaCost::from_symbols(if k == "x" {
            vec![ManaSymbol::X]
        } else {
            vec![Red, Blue]
        }));
    let mut d = if inherent {
        c.def.clone()
    } else if k == "double" {
        if artifact {
            probe.improvise().build()
        } else {
            probe.convoke().build()
        }
    } else {
        probe.build()
    };
    let method = CastingMethod::Alternative(d.alternative_casts.len());
    d.alternative_casts
        .push(AlternativeCastingMethod::alternative_cost(
            "Alternate",
            Some(ManaCost::from_generic(1)),
            vec![],
        ));
    // Pending next-spell abilities attach on proposal (601.2a), before
    // the alternative cost is calculated and paid.
    let from = if name == "Party Thrasher" {
        Zone::Exile
    } else {
        Zone::Hand
    };
    let card = g.create_object_from_definition(&d, A, from);
    let source = if temporary {
        let proposed = g.move_object_by_effect(card, Zone::Stack).unwrap();
        g.apply_temporary_spell_ability_grants_for_cast_proposal(proposed, A);
        g.refresh_continuous_state().unwrap();
        proposed
    } else {
        card
    };
    let obj = g.object(source).unwrap();
    if artifact {
        assert!(ironsmith::decision::spell_has_improvise(&g, obj));
    } else {
        assert!(ironsmith::decision::spell_has_convoke(&g, obj));
    }
    let printed = obj.mana_cost_owned().unwrap();
    let mut price = spell_mana_cost_for_cast(&g, A, obj, &method, from).unwrap();
    let expected = if inherent {
        ManaCost::from_generic(1)
            .with_spending_restriction(ironsmith::mana::ManaSpendingRestriction::NoMana)
    } else {
        ManaCost::from_generic(1)
    };
    assert_eq!(price, expected);
    if k == "x" || k == "tax" {
        if k == "x" {
            price = printed.clone();
        } else {
            price = price.add_generic(1);
        }
        modifier(&mut g, true, 1);
        let quote =
            |g: &GameState| calculate_effective_mana_cost(g, A, g.object(source).unwrap(), &price);
        assert_eq!(
            quote(&g).generic_mana_total(),
            price.generic_mana_total() + 1
        );
        modifier(&mut g, false, if k == "tax" { 2 } else { 1 });
        price = quote(&g);
    }
    let mut request = ManaPaymentRequest::new(A, source, PaymentReason::CastSpell, price);
    if k == "x" {
        request.x_value = 1;
    }
    denied(&g, &request);
    let id = helper(&mut g, artifact, k == "mana");
    if k == "remove" {
        let mut removed = g.clone();
        removed
            .move_object_by_effect(grant_id.unwrap(), Zone::Graveyard)
            .unwrap();
        denied(&removed, &request);
    }
    if k == "sick" {
        assert!(g.is_summoning_sick(id));
    }
    if matches!(k, "mana" | "colors" | "double" | "x") {
        let mut double = request.clone();
        double.cost = double.cost.add_generic(1);
        denied(&g, &double);
    }
    if k == "mana" {
        if !artifact {
            // This helper taps for colorless mana. Only convoke can cover red.
            request.cost = ManaCost::from_symbols(vec![Red]);
        }
        let mut tapped = g.clone();
        tapped.tap(id);
        denied(&tapped, &request);
    }
    if k == "colors" {
        for pip in [Red, Blue] {
            let mut colored = request.clone();
            colored.cost = ManaCost::from_symbols(vec![pip]);
            let mut fork = g.clone();
            pay(&mut fork, &colored);
            assert!(fork.is_tapped(id));
        }
    }
    if k == "combat" {
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        g.remove_summoning_sickness(id);
        let mut combat = CombatState::default();
        combat.attackers.push(AttackerInfo {
            creature: id,
            target: AttackTarget::Player(B),
        });
        g.combat = Some(combat);
    }
    if k == "casting_only" {
        let mut resolution = request.clone();
        resolution.reason = PaymentReason::Effect;
        denied(&g, &resolution);
    }
    if k == "colors" || k == "generic_only" {
        for pip in [White, Blue, Black, Red, Green, Colorless] {
            if artifact || !matches!(pip, Blue | Red) {
                let mut specific = request.clone();
                specific.cost = ManaCost::from_symbols(vec![pip]);
                denied(&g, &specific);
            }
        }
    }
    pay(&mut g, &request);
    assert!(g.is_tapped(id));
    if k == "combat" {
        assert!(
            g.combat
                .as_ref()
                .unwrap()
                .attackers
                .iter()
                .any(|a| a.creature == id && a.target == AttackTarget::Player(B))
        );
    }
    assert_eq!(
        g.object(source).unwrap().mana_cost_owned().unwrap(),
        printed
    );
    assert_eq!(
        UnifiedObjectSnapshot::from_object_id(&g, source)
            .unwrap()
            .mana_value(),
        printed.mana_value()
    );
}
fn sacrifice(c: &Case, pip: &str) {
    let mut g = game();
    let mut d = CardDefinitionBuilder::new(CardId::new(), "Sacrifice for a spell")
        .card_types(vec![CardType::Instant])
        .mana_cost(ManaCost::from_symbols(vec![
            Generic(1),
            match pip {
                "U" => Blue,
                "B" => Black,
                "G" => Green,
                _ => Red,
            },
        ]))
        .build();
    let test = if c.name == "Helm of Awakening" {
        ObjectFilter::artifact()
    } else {
        ObjectFilter::creature()
    };
    d.additional_cost = TotalCost::from_cost(ironsmith::costs::Cost::sacrifice(test));
    let id = g.create_object_from_definition(&d, A, Zone::Hand);
    let quote = |g: &GameState| {
        let o = g.object(id).unwrap();
        calculate_effective_mana_cost(g, A, o, &o.mana_cost_owned().unwrap()).generic_mana_total()
    };
    assert_eq!(quote(&g), 1);
    g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    assert_eq!(quote(&g), 0);
    fund(&mut g, pip);
    let cast = offers(&g, id).into_iter().next().unwrap();
    action(&mut g, cast);
    assert_eq!(g.stack.len(), 1);
    assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
}
fn triggered(g: &GameState, grant: ObjectId, spell: ObjectId) -> usize {
    let e = ironsmith::triggers::TriggerEvent::new(
        ironsmith::events::SpellCastEvent::from_completed_cast(spell, A, Zone::Hand, g),
        Default::default(),
    );
    ironsmith::check_triggers(g, &e)
        .iter()
        .filter(|t| t.source == grant)
        .count()
}
fn watch(c: &Case) {
    let monument = c.scenario == "monument";
    let matching = match c.name.as_str() {
        "Hazoret's Monument" => Red,
        "Kefnet's Monument" => Blue,
        "Bontu's Monument" => Black,
        "Oketra's Monument" => White,
        _ => Green,
    };
    for (is_creature, yes) in [(true, true), (true, false), (false, true)] {
        let mut g = game();
        let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let mut probe = CardDefinitionBuilder::new(CardId::new(), "Trigger probe")
            .card_types(vec![if is_creature {
                CardType::Creature
            } else {
                CardType::Instant
            }])
            .mana_cost(ManaCost::from_symbols(vec![
                Generic(2),
                if yes {
                    matching
                } else if matching == Red {
                    Green
                } else {
                    Red
                },
            ]));
        if !monument && yes {
            probe = probe.convoke();
        }
        let spell = g.create_object_from_definition(&probe.build(), A, Zone::Stack);
        g.push_to_stack(StackEntry::new(spell, A));
        let o = g.object(spell).unwrap();
        if monument {
            let cost = calculate_effective_mana_cost(&g, A, o, &o.mana_cost_owned().unwrap());
            assert_eq!(
                cost.generic_mana_total(),
                if yes && is_creature { 1 } else { 2 }
            );
        }
        if !monument {
            // One convoke spell spends only pooled mana. The other needs a creature.
            g.tap(id);
            let cost = g.object(spell).unwrap().mana_cost_owned().unwrap();
            let by_tap = yes && is_creature;
            let assistant = helper(&mut g, false, false);
            if !by_tap {
                g.tap(assistant);
            }
            fund(
                &mut g,
                if by_tap {
                    "GC"
                } else if yes {
                    "GCC"
                } else {
                    "RCC"
                },
            );
            pay(
                &mut g,
                &ManaPaymentRequest::new(A, spell, PaymentReason::CastSpell, cost),
            );
            assert!(g.is_tapped(assistant));
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        }
        assert_eq!(
            triggered(&g, id, spell),
            usize::from(if monument { is_creature } else { yes })
        );
    }
}
fn reduction(c: &Case) {
    use Subtype::*;
    let (ty, sub, amount) = match c.name.as_str() {
        "Ballyrush Banneret" => (CardType::Creature, vec![Kithkin, Soldier], 1),
        "Bosk Banneret" => (CardType::Creature, vec![Treefolk, Shaman], 1),
        "Brighthearth Banneret" => (CardType::Creature, vec![Elemental, Warrior], 1),
        "Frogtosser Banneret" => (CardType::Creature, vec![Goblin, Rogue], 1),
        "Stonybrook Banneret" => (CardType::Creature, vec![Merfolk, Wizard], 1),
        "Arcane Melee" => (CardType::Instant, vec![], 2),
        "Conduit of Ruin" => (CardType::Creature, vec![], 2),
        "Herald of the Pantheon" => (CardType::Enchantment, vec![], 1),
        "Jace's Sanctum" => (CardType::Instant, vec![], 1),
        _ => panic!(),
    };
    let mut g = game();
    let printed = ManaCost::from_symbols(vec![Generic(4), Blue]);
    let mut d = CardDefinitionBuilder::new(CardId::new(), "Discount probe")
        .card_types(vec![ty])
        .subtypes(sub)
        .mana_cost(printed.clone())
        .build();
    d.alternative_casts
        .push(AlternativeCastingMethod::alternative_cost(
            "Alternate",
            Some(ManaCost::from_symbols(vec![Blue])),
            vec![],
        ));
    let source = g.create_object_from_definition(&d, A, Zone::Hand);
    let quote = |g: &GameState, cost: &ManaCost| {
        calculate_effective_mana_cost(g, A, g.object(source).unwrap(), cost)
    };
    assert_eq!(quote(&g, &printed).generic_mana_total(), 4);
    g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    assert_eq!(quote(&g, &printed).generic_mana_total(), 4 - amount);
    let alt = spell_mana_cost_for_cast(
        &g,
        A,
        g.object(source).unwrap(),
        &CastingMethod::Alternative(0),
        Zone::Hand,
    )
    .unwrap();
    assert_eq!(quote(&g, &alt).mana_value(), 1);
    assert_eq!(quote(&g, &alt.add_generic(amount)).mana_value(), 1);
    modifier(&mut g, true, 1);
    assert_eq!(quote(&g, &alt.add_generic(amount)).mana_value(), 2);
    assert_eq!(
        g.object(source).unwrap().mana_cost_owned().unwrap(),
        printed
    );
    assert_eq!(
        UnifiedObjectSnapshot::from_object_id(&g, source)
            .unwrap()
            .mana_value(),
        5
    );
}
fn self_reduction(c: &Case) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let printed = g.object(id).unwrap().mana_cost_owned().unwrap();
    let quote =
        |g: &GameState| calculate_effective_mana_cost(g, A, g.object(id).unwrap(), &printed);
    assert_eq!(quote(&g), printed);
    let (ty, zone) = match c.name.as_str() {
        "The Cauldron of Eternity" => (CardType::Creature, Zone::Graveyard),
        "The Magic Mirror" => (CardType::Instant, Zone::Graveyard),
        _ => (CardType::Creature, Zone::Battlefield),
    };
    let support = CardDefinitionBuilder::new(CardId::new(), "Discount support")
        .card_types(vec![ty])
        .subtypes(vec![Subtype::Knight])
        .flying()
        .power_toughness(PowerToughness::fixed(2, 2))
        .mana_cost(ManaCost::from_symbols(vec![White, Black]))
        .build();
    for _ in 0..=printed.generic_mana_total() {
        g.create_object_from_definition(&support, A, zone);
    }
    let colored = ManaCost::from_symbols(
        printed
            .pips()
            .iter()
            .filter(|p| !matches!(p[0], Generic(_)))
            .map(|p| p[0])
            .collect(),
    );
    assert_eq!(quote(&g), colored);
}
fn limit(c: &Case) {
    for surcharge in [0, 1] {
        let mut g = game();
        let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
        let printed = g.object(id).unwrap().mana_cost_owned().unwrap();
        let cost = printed.add_generic(surcharge);
        let floor = c.scenario == "floor";
        let n = if floor {
            cost.generic_mana_total()
        } else {
            cost.mana_value()
        };
        let helper = CardDefinitionBuilder::new(CardId::new(), "Assistant")
            .card_types(vec![if floor {
                CardType::Artifact
            } else {
                CardType::Creature
            }])
            .mana_cost(ManaCost::from_symbols(vec![Red, Blue, Green, White, Black]))
            .build();
        let ids: Vec<_> = (0..=n)
            .map(|_| g.create_object_from_definition(&helper, A, Zone::Battlefield))
            .collect();
        let r = ManaPaymentRequest::new(A, id, PaymentReason::CastSpell, cost);
        if floor {
            denied(&g, &r);
            fund(
                &mut g,
                if c.name == "Bottle-Cap Blast" {
                    "R"
                } else {
                    "UU"
                },
            );
        }
        pay(&mut g, &r);
        assert_eq!(ids.iter().filter(|&&x| g.is_tapped(x)).count(), n as usize);
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        assert_eq!(
            UnifiedObjectSnapshot::from_object_id(&g, id)
                .unwrap()
                .mana_value(),
            printed.mana_value()
        );
        assert_eq!(g.object(id).unwrap().mana_cost_owned().unwrap(), printed);
    }
}
fn mandatory(c: &Case, pip: &str) {
    use ironsmith::ColorSet;
    let (symbol, color) = match pip {
        "U" => (Blue, ColorSet::BLUE),
        "B" => (Black, ColorSet::BLACK),
        "G" => (Green, ColorSet::GREEN),
        "R" => (Red, ColorSet::RED),
        _ => unreachable!(),
    };
    // A color indicator allows testing a colored spell with no colored cost.
    for colored in [false, true] {
        for copies in 0..=3 {
            let mut g = game();
            for _ in 0..copies {
                g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            }
            let mut symbols = vec![Generic(2)];
            if colored {
                symbols.push(symbol);
            }
            let spell = CardDefinitionBuilder::new(CardId::new(), "Measured price")
                .card_types(vec![CardType::Instant])
                .color_indicator(color)
                .mana_cost(ManaCost::from_symbols(symbols))
                .build();
            let id = g.create_object_from_definition(&spell, A, Zone::Hand);
            let generic = 2usize.saturating_sub(copies);
            if generic > 0 || colored {
                assert!(offers(&g, id).is_empty());
            } else {
                assert_eq!(offers(&g, id).len(), 1);
            }
            fund(&mut g, "CC");
            if colored {
                assert!(offers(&g, id).is_empty(), "colored symbol was reduced");
                fund(&mut g, pip);
            }
            let mut choices = offers(&g, id);
            assert_eq!(choices.len(), 1, "expected one mandatory price");
            action(&mut g, choices.pop().unwrap());
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.player(A).unwrap().mana_pool.total() as usize, 2 - generic);
        }
    }
}
pub(super) fn run(c: &Case) {
    let (k, p) = c.scenario.split_once(':').unwrap_or((&c.scenario, ""));
    match k {
        "grant" => grant(c, p),
        "trigger" | "monument" => watch(c),
        "sacrifice" => sacrifice(c, p),
        "mandatory" => mandatory(c, p),
        "banneret" | "discount" => reduction(c),
        "self" => self_reduction(c),
        "limit" | "floor" => limit(c),
        _ => panic!(),
    }
}
