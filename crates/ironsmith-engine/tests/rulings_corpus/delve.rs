//! Spend receipts, cast announcements and combining casting prices.
use super::*;
use ironsmith::costs::CostContext;
use ironsmith::decision::{
    GameProgress, SelectFirstDecisionMaker, calculate_delve_effective_cost,
    calculate_delve_exile_count, spell_mana_cost_for_cast,
};
use ironsmith::effect::Value;
use ironsmith::effects::{CopySpellEffect, CreateTokenCopyEffect, resolve_value};
use ironsmith::game_loop::{
    CastStage, GameLoopError, PendingCast, apply_decision_context_with_dm as answer,
    apply_priority_response_with_dm as respond, resolve_stack_entry,
};
use ironsmith::{
    CastingMethod, ChooseSpec, EffectContext, EffectExecutor, LegalAction, ManaCost, ManaSymbol,
    ObjectKind, OptionalCostsPaid, PriorityLoopState, PriorityResponse, StackEntry, Subtype,
    TotalCost, TriggerQueue,
};
use ironsmith_core::OptionalCostKind::{Bargain, Casualty};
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

fn shared(name: &str, route: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":route,"faces":[name]})).remove(0)
}

fn delve(c: &Case) {
    let flash = c.scenario == "delve_flashback";
    let mut def = c.def.clone();
    let (method, zone) = if flash {
        def.alternative_casts = CardDefinitionBuilder::new(CardId::new(), "Granted price")
            .flashback(ManaCost::from_symbols(vec![ManaSymbol::Blue]).add_generic(2))
            .build()
            .alternative_casts;
        def.additional_cost = TotalCost::mana(ManaCost::from_generic(1));
        (CastingMethod::Alternative(0), Zone::Graveyard)
    } else {
        (CastingMethod::Normal, Zone::Hand)
    };
    let mut g = game();
    let id = g.create_object_from_definition(&def, A, Zone::Stack);
    let mut price = spell_mana_cost_for_cast(&g, A, g.object(id).unwrap(), &method, zone).unwrap();
    if flash {
        assert_eq!(price.generic_mana_total(), 3);
        assert_eq!(price.mana_value(), 4);
    } else {
        // Include a generic tax so even an X-only generic component at X=0 has a payable generic portion.
        price = price.add_generic(1);
    }
    let limit = price.generic_mana_total();
    let fodder = CardDefinitionBuilder::new(CardId::new(), "Fodder")
        .card_types(vec![CardType::Land])
        .build();
    g.create_object_from_definition(&fodder, B, Zone::Graveyard);
    for available in 0..=limit + 1 {
        let count = calculate_delve_exile_count(&g, A, g.object(id).unwrap(), &price);
        assert_eq!(count, available.min(limit));
        let rest = calculate_delve_effective_cost(&price, count);
        assert_eq!(rest.generic_mana_total(), limit - count);
        assert_eq!(rest.mana_value(), price.mana_value() - count);
        assert!(rest.mana_value() > 0);
        g.create_object_from_definition(&fodder, A, Zone::Graveyard);
    }
}

fn reject(c: &Case) {
    let splice = c.scenario.starts_with("splice");
    let mut g = game();
    let host = CardDefinitionBuilder::new(CardId::new(), "Arcane host")
        .card_types(vec![CardType::Instant])
        .subtypes(vec![Subtype::Arcane])
        .build();
    let def = if c.scenario == "splice_once" {
        &host
    } else {
        &c.def
    };
    let spell = g.create_object_from_definition(def, A, Zone::Stack);
    let (stage, response, reason) = if splice {
        let ids = if c.scenario == "splice_once" {
            let hand = g.create_object_from_definition(&c.def, A, Zone::Hand);
            vec![hand, hand]
        } else {
            vec![spell]
        };
        (
            CastStage::ChoosingSplices,
            PriorityResponse::SpliceCards(ids),
            "distinct card",
        )
    } else {
        let kind = if c.scenario == "casualty_once" {
            Casualty
        } else {
            Bargain
        };
        let i = def
            .optional_costs
            .iter()
            .position(|p| p.kind == kind)
            .unwrap();
        (
            CastStage::ChoosingOptionalCosts,
            PriorityResponse::OptionalCosts(vec![(i, 1), (i, 1)]),
            "nonrepeatable optional cost",
        )
    };
    let mut state = PriorityLoopState::new(g.players_in_game());
    state.pending_cast = Some(PendingCast::new(
        spell,
        Zone::Hand,
        A,
        Default::default(),
        stage,
        None,
        vec![],
        CastingMethod::Normal,
        OptionalCostsPaid::from_costs(&def.optional_costs),
        None,
        spell,
    ));
    let result = respond(
        &mut g,
        &mut TriggerQueue::new(),
        &mut state,
        &response,
        &mut SelectFirstDecisionMaker,
    );
    assert!(
        matches!(&result,Err(GameLoopError::ActionCancelled(message)) if message.contains(reason)),
        "{result:?}"
    );
}

fn copy(g: &mut GameState, spell: ObjectId) -> ObjectId {
    let mut ctx = EffectContext::new_default(g.new_object_id(), A);
    CopySpellEffect::single(ChooseSpec::SpecificObject(spell))
        .execute(g, &mut ctx)
        .unwrap();
    assert_eq!(g.stack.len(), 2);
    let id = g.stack.last().unwrap().object_id;
    assert_ne!(id, spell);
    id
}

fn bargain(c: &Case) {
    let i = c
        .def
        .optional_costs
        .iter()
        .position(|p| p.kind == Bargain)
        .unwrap();
    if c.scenario == "sacrifice" {
        let price = c.def.optional_costs[i].cost.costs();
        assert_eq!(price.len(), 1);
        for (ty, token) in [
            (CardType::Artifact, false),
            (CardType::Enchantment, false),
            (CardType::Creature, true),
            (CardType::Creature, false),
        ] {
            let mut g = game();
            let spell = g.create_object_from_definition(&c.def, A, Zone::Stack);
            let mut dm = SelectFirstDecisionMaker;
            let ctx = CostContext::new(spell, A, &mut dm);
            let fodder = CardDefinitionBuilder::new(CardId::new(), "Offering")
                .card_types(vec![ty])
                .build();
            g.create_object_from_definition(&fodder, B, Zone::Battlefield);
            assert!(price[0].can_pay(&g, &ctx).is_err());
            if token {
                g.create_token_object_from_definition(&fodder, A, Zone::Battlefield);
            } else {
                g.create_object_from_definition(&fodder, A, Zone::Battlefield);
            }
            assert_eq!(
                price[0].can_pay(&g, &ctx).is_ok(),
                token || ty != CardType::Creature
            );
        }
    } else {
        for n in [0, 1] {
            let mut g = game();
            let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
            let mut paid = OptionalCostsPaid::from_costs(&c.def.optional_costs);
            paid.pay_times(i, n);
            g.object_mut(id).unwrap().optional_costs_paid = paid.clone();
            g.stack
                .push(StackEntry::new(id, A).with_optional_costs_paid(paid));
            assert_eq!(
                g.stack[0].optional_costs_paid.was_paid_label("Bargain"),
                n == 1
            );
            if c.scenario == "bargain_copy" {
                copy(&mut g, id);
                assert_eq!(
                    g.stack
                        .last()
                        .unwrap()
                        .optional_costs_paid
                        .was_paid_label("Bargain"),
                    n == 1
                );
                let body = creature(&mut g, "Bargained permanent", 2, 3);
                g.object_mut(body).unwrap().optional_costs_paid =
                    g.stack[0].optional_costs_paid.clone();
                let mut ctx = EffectContext::new_default(g.new_object_id(), A);
                CreateTokenCopyEffect::one(ChooseSpec::SpecificObject(body))
                    .execute(&mut g, &mut ctx)
                    .unwrap();
                let token = g
                    .battlefield
                    .iter()
                    .filter_map(|id| g.object(*id))
                    .find(|o| o.kind == ObjectKind::Token)
                    .unwrap();
                assert!(!token.optional_costs_paid.was_paid_label("Bargain"));
            }
        }
    }
}

fn spent(g: &GameState, id: ObjectId) -> i32 {
    resolve_value(
        g,
        &Value::ColorsOfManaSpentToCastThisSpell,
        &EffectContext::new_default(id, A),
    )
    .unwrap()
}

fn colors(c: &Case) {
    use ManaSymbol::*;
    let mut g = game();
    if c.name == "Choreographed Sparks" && c.scenario == "copy_colors" {
        // Sparks cannot itself be copied. Use its first mode to copy a
        // converge spell whose damage makes the spent-color count observable.
        let body = creature(&mut g, "Witness", 1, 8);
        let flames = shared("Radiant Flames", "radiant-flames");
        let hand = g.create_object_from_definition(&flames, A, Zone::Hand);
        for symbol in [Red, Green, Blue] {
            g.player_mut(A).unwrap().mana_pool.add(symbol, 1);
        }
        let action = offers(&g, hand).into_iter().next().unwrap();
        let original = cast(&mut g, hand, action);
        assert_eq!(spent(&g, original), 3);
        let sparks = g.create_object_from_definition(&c.def, A, Zone::Stack);
        g.push_to_stack(
            StackEntry::new(sparks, A)
                .with_chosen_modes(Some(vec![0]))
                .with_targets(vec![ironsmith::Target::Object(original)]),
        );
        resolve_stack_entry(&mut g).unwrap();
        assert_eq!(g.stack.len(), 2);
        let duplicate = g.stack[1].object_id;
        assert_ne!(duplicate, original);
        assert_eq!(g.object(duplicate).unwrap().kind, ObjectKind::SpellCopy);
        assert_eq!(spent(&g, duplicate), 0);
        assert_eq!(spent(&g, original), 3);
        resolve_stack_entry(&mut g).unwrap();
        assert_eq!(g.damage_on(body), 0);
        resolve_stack_entry(&mut g).unwrap();
        assert_eq!(g.damage_on(body), 3);
        return;
    }
    let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
    g.stack.push(StackEntry::new(id, A));
    assert_eq!(spent(&g, id), 0);
    for (symbol, n) in [
        (Colorless, 0),
        (Green, 1),
        (Green, 1),
        (Blue, 2),
        (Black, 3),
        (Red, 4),
        (White, 5),
        (Colorless, 5),
    ] {
        g.object_mut(id).unwrap().mana_spent_to_cast.add(symbol, 1);
        assert_eq!(spent(&g, id), n);
    }
    if c.scenario == "copy_colors" {
        let duplicate = copy(&mut g, id);
        assert_eq!(spent(&g, duplicate), 0);
        assert_eq!(spent(&g, id), 5);
    }
}

fn payment(s: &str) {
    use ManaSymbol::*;
    let snow = s == "shared:snow";
    let mut def = if snow {
        shared("Graven Lore", "graven-lore")
    } else {
        shared("Radiant Flames", "radiant-flames")
    };
    let mut g = game();
    let body = creature(&mut g, "Witness", 1, 8);
    let (pool, expected) = match s {
        "shared:snow" => (vec![Blue, Blue, Colorless, Colorless, Colorless], 5),
        "shared:tax" => {
            def.additional_cost = TotalCost::mana(ManaCost::from_generic(1));
            (vec![Red, Blue, Green, White], 4)
        }
        _ => {
            g.create_object_from_definition(
                &shared("Helm of Awakening", "helm-of-awakening"),
                A,
                Zone::Battlefield,
            );
            (vec![Red, Blue, Green, White], 2)
        }
    };
    let left = pool.len() as u32 - expected;
    for symbol in pool {
        g.player_mut(A).unwrap().mana_pool.add(symbol, 1);
    }
    let hand = g.create_object_from_definition(&def, A, Zone::Hand);
    let action = offers(&g, hand).into_iter().next().unwrap();
    let spell = cast(&mut g, hand, action);
    assert_eq!(g.player(A).unwrap().mana_pool.total() as u32, left);
    if snow {
        let value = Value::ManaSymbolSpentToCastThisSpell {
            symbol: Snow,
            reference: Default::default(),
        };
        let ctx = EffectContext::new_default(spell, A);
        assert_eq!(resolve_value(&g, &value, &ctx).unwrap(), 0);
        g.object_mut(spell)
            .unwrap()
            .snow_mana_spent_to_cast
            .add(Blue, 2);
        assert_eq!(resolve_value(&g, &value, &ctx).unwrap(), 2);
    } else {
        assert_eq!(spent(&g, spell), expected as i32);
        resolve_stack_entry(&mut g).unwrap();
        assert_eq!(g.damage_on(body) as u32, expected);
    }
}

fn double_kick(c: &Case) {
    let red = c.name == "Comet Storm";
    let mut g = game();
    let bodies = [
        creature(&mut g, "First", 1, 6),
        creature(&mut g, "Second", 1, 6),
        creature(&mut g, "Third", 1, 6),
    ];
    let pool = &mut g.player_mut(A).unwrap().mana_pool;
    pool.add(
        if red {
            ManaSymbol::Red
        } else {
            ManaSymbol::Green
        },
        2,
    );
    pool.add(ManaSymbol::Colorless, 6);
    let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let i = c
        .def
        .optional_costs
        .iter()
        .position(|p| p.kind == ironsmith_core::OptionalCostKind::Multikicker)
        .unwrap();
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut q = TriggerQueue::new();
    let mut dm = SelectFirstDecisionMaker;
    let action = offers(&g, id).into_iter().next().unwrap();
    let mut progress = respond(
        &mut g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(action),
        &mut dm,
    )
    .unwrap();
    for _ in 0..24 {
        let Some(p) = state.pending_cast.as_ref() else {
            break;
        };
        let response = match p.stage {
            CastStage::ChoosingOptionalCosts => PriorityResponse::OptionalCosts(vec![(i, 2)]),
            CastStage::ChoosingX => PriorityResponse::XValue(4),
            CastStage::ChoosingTargets => {
                PriorityResponse::Targets(bodies.map(ironsmith::Target::Object).to_vec())
            }
            _ => {
                let GameProgress::NeedsDecisionCtx(ctx) = progress else {
                    panic!("missing decision")
                };
                progress = answer(&mut g, &mut q, &mut state, &ctx, &mut dm).unwrap();
                continue;
            }
        };
        progress = respond(&mut g, &mut q, &mut state, &response, &mut dm).unwrap();
    }
    assert!(state.pending_cast.is_none());
    assert_eq!(g.stack.last().unwrap().optional_costs_paid.times_paid(i), 2);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    resolve_stack_entry(&mut g).unwrap();
    for body in bodies {
        if red {
            assert_eq!(g.damage_on(body), 4);
        } else {
            assert_eq!(g.counter_count(body, CounterType::PlusOnePlusOne), 4);
        }
    }
}

pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "double_kick" => double_kick(c),
        "shared:once" | "shared:uncast" => {
            let def = if c.scenario == "shared:once" {
                shared("Ana Battlemage", "ana-battlemage")
            } else {
                shared("Academy Drake", "academy-drake")
            };
            super::kicker::run(&Case {
                id: c.id,
                scenario: c.scenario[7..].into(),
                name: def.card.name.clone(),
                comment: c.comment.clone(),
                subject: Subject {
                    faces: vec![def.clone()],
                    def,
                },
                accessed: Default::default(),
            });
        }
        "delve_limit" | "delve_flashback" => delve(c),
        "splice_self" | "splice_once" | "bargain_once" | "casualty_once" => reject(c),
        "sacrifice" | "bargained" | "bargain_copy" => bargain(c),
        "no_colors" | "five_colors" | "copy_colors" => colors(c),
        "shared:snow" | "shared:tax" | "shared:reduction" => payment(&c.scenario),
        _ => panic!("unknown scenario"),
    }
}
