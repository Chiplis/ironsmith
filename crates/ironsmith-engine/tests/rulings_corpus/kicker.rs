//! Exercise cast facts separately from the unrelated targeting, mana, and
//! nonmana payments of each spell. The announcement tests use the actual
//! priority handler. Other fixtures begin with a completed payment receipt.
use super::*;
use ironsmith::alternative_cast::CastingMethod;
use ironsmith::decision::SelectFirstDecisionMaker;
use ironsmith::effects::{CopySpellEffect, CreateTokenCopyEffect};
use ironsmith::events::SpellCastEvent;
use ironsmith::game_loop::{
    CastStage, GameLoopError, PendingCast, PriorityLoopState, PriorityResponse,
    apply_priority_response_with_dm, resolve_stack_entry,
};
use ironsmith::triggers::TriggerEvent;
use ironsmith::{
    ChooseSpec, EffectContext, EffectExecutor, ObjectKind, OptionalCostsPaid, StackEntry,
    TriggerQueue, check_triggers,
};
use ironsmith_core::OptionalCostKind::{Kicker, Multikicker};

fn prices(def: &CardDefinition) -> Vec<usize> {
    let slots: Vec<_> = def
        .optional_costs
        .iter()
        .enumerate()
        .filter_map(|(i, cost)| matches!(cost.kind, Kicker | Multikicker).then_some(i))
        .collect();
    assert!(
        !slots.is_empty(),
        "no compiled kicker cost for {}",
        def.card.name
    );
    slots
}

fn announced(g: &mut GameState, def: &CardDefinition, index: usize, times: u32) -> ObjectId {
    let id = g.create_object_from_definition(def, A, Zone::Stack);
    let mut paid = OptionalCostsPaid::from_costs(&def.optional_costs);
    paid.pay_times(index, times);
    g.object_mut(id).unwrap().optional_costs_paid = paid.clone();
    let mut entry = StackEntry::new(id, A).with_optional_costs_paid(paid);
    if def.optional_costs[index]
        .cost
        .mana_cost()
        .is_some_and(|m| m.has_x())
        && times > 0
    {
        entry.x_value = Some(1);
    }
    g.stack.push(entry);
    id
}

fn cannot_repeat(def: &CardDefinition) {
    for i in prices(def) {
        assert_eq!(def.optional_costs[i].kind, Kicker);
        // Try both an inflated count and duplicate announcements of one price.
        for request in [vec![(i, 2)], vec![(i, 1), (i, 1)]] {
            let mut g = game();
            let id = g.create_object_from_definition(def, A, Zone::Stack);
            let mut state = PriorityLoopState::new(g.players_in_game());
            state.pending_cast = Some(PendingCast::new(
                id,
                Zone::Hand,
                A,
                Default::default(),
                CastStage::ChoosingOptionalCosts,
                None,
                vec![],
                CastingMethod::Normal,
                OptionalCostsPaid::from_costs(&def.optional_costs),
                None,
                id,
            ));
            let result = apply_priority_response_with_dm(
                &mut g,
                &mut TriggerQueue::new(),
                &mut state,
                &PriorityResponse::OptionalCosts(request),
                &mut SelectFirstDecisionMaker,
            );
            assert!(
                matches!(&result,Err(GameLoopError::ActionCancelled(message))
                if message.contains("nonrepeatable optional cost")),
                "duplicate kicker response: {result:?}"
            );
            assert!(g.stack.is_empty());
        }
    }
}

fn cast_trigger(def: &CardDefinition, observer: &CardDefinition, multi: bool) {
    for index in prices(def) {
        assert_eq!(
            def.optional_costs[index].kind,
            if multi { Multikicker } else { Kicker }
        );
        for &times in if multi { &[0, 1, 3][..] } else { &[0, 1][..] } {
            let mut g = game();
            let watcher = g.create_object_from_definition(observer, A, Zone::Battlefield);
            let spell = announced(&mut g, def, index, times);
            let event = TriggerEvent::new(
                SpellCastEvent::from_completed_cast(spell, A, Zone::Hand, &g),
                Default::default(),
            );
            let count = check_triggers(&g, &event)
                .into_iter()
                .filter(|e| e.source == watcher)
                .count();
            assert_eq!(
                count,
                usize::from(times != 0),
                "slot {index} paid {times} times"
            );
            let receipt = &g.object(spell).unwrap().optional_costs_paid;
            assert_eq!(receipt.was_kicked(), times > 0);
            assert_eq!(receipt.kick_count(), times);
        }
    }
}

fn copied_spell(def: &CardDefinition, permanent: bool) {
    for index in prices(def) {
        for times in [
            0,
            if def.optional_costs[index].kind == Multikicker {
                2
            } else {
                1
            },
        ] {
            let mut g = game();
            let id = announced(&mut g, def, index, times);
            let mut ctx = EffectContext::new_default(g.new_object_id(), A);
            CopySpellEffect::single(ChooseSpec::SpecificObject(id))
                .execute(&mut g, &mut ctx)
                .unwrap();
            assert_eq!(g.stack.len(), 2);
            let copy = g.stack.last().unwrap();
            assert_ne!(copy.object_id, id);
            assert_eq!(copy.optional_costs_paid.times_paid(index), times);
            assert_eq!(copy.optional_costs_paid.was_kicked(), times > 0);
            if permanent {
                resolve_stack_entry(&mut g).unwrap();
                let token = g
                    .battlefield
                    .iter()
                    .filter_map(|id| g.object(*id))
                    .find(|o| o.kind == ObjectKind::Token && o.name == def.card.name)
                    .expect("permanent spell copy must enter as a token");
                assert_eq!(token.optional_costs_paid.times_paid(index), times);
                assert_eq!(token.optional_costs_paid.was_kicked(), times > 0);
                assert_eq!(g.stack.last().unwrap().object_id, id);
            }
        }
    }
}

fn permanent(def: &CardDefinition, copy: bool) {
    let mut g = game();
    let index = prices(def)[0];
    announced(&mut g, def, index, 1);
    resolve_stack_entry(&mut g).unwrap();
    let original = *g
        .battlefield
        .iter()
        .find(|id| g.object(**id).unwrap().name == def.card.name)
        .unwrap();
    assert!(g.object(original).unwrap().optional_costs_paid.was_kicked());
    let other = if copy {
        let mut ctx = EffectContext::new_default(g.new_object_id(), A);
        CreateTokenCopyEffect::one(ChooseSpec::SpecificObject(original))
            .execute(&mut g, &mut ctx)
            .unwrap();
        *g.battlefield
            .iter()
            .find(|id| g.object(**id).unwrap().kind == ObjectKind::Token)
            .expect("copy token")
    } else {
        let hand = g.create_object_from_definition(def, A, Zone::Hand);
        let stable = g.object(hand).unwrap().stable_id;
        let result = g
            .move_object_with_etb_processing_with_dm(
                hand,
                Zone::Battlefield,
                &mut SelectFirstDecisionMaker,
            )
            .unwrap();
        assert!(!result.pending && result.programs.is_empty());
        g.find_object_by_stable_id(stable).unwrap()
    };
    assert_ne!(other, original);
    let object = g.object(other).unwrap();
    assert_eq!(object.zone, Zone::Battlefield);
    assert_eq!(object.name, def.card.name);
    assert!(!object.optional_costs_paid.was_kicked());
    assert_eq!(object.optional_costs_paid.kick_count(), 0);
    assert!(g.object(original).unwrap().optional_costs_paid.was_kicked());
}

thread_local! {
    static OBSERVER:CardDefinition=ironsmith_compiler_runtime::compile_to_runtime_definition(
        "Coralhelm Chronicler","Mana cost: {2}{U}\nType: Creature — Merfolk Wizard\nPower/Toughness: 2/2\nWhenever you cast a kicked spell, draw a card, then discard a card.",false).unwrap();
}

pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "once" => cannot_repeat(&c.def),
        "paid" | "multi_paid" => {
            OBSERVER.with(|observer| cast_trigger(&c.def, observer, c.scenario == "multi_paid"))
        }
        "observer" | "multi_observer" => {
            let multi = c.scenario == "multi_observer";
            let b = CardDefinitionBuilder::new(CardId::new(), "Kicker probe")
                .card_types(vec![CardType::Creature])
                .power_toughness(PowerToughness::fixed(2, 2));
            let price = ironsmith::ManaCost::from_generic(1);
            let def = if multi {
                b.multikicker_mana(price)
            } else {
                b.kicker_mana(price)
            }
            .build();
            cast_trigger(&def, &c.def, multi);
        }
        "stack_permanent" | "stack_spell" => copied_spell(&c.def, c.scenario == "stack_permanent"),
        "token_copy" | "uncast" => permanent(&c.def, c.scenario == "token_copy"),
        _ => panic!("unknown kicker case {}", c.id),
    }
}
