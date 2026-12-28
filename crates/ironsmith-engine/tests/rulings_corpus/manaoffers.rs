//! Tap real sources, then isolate CR 106.6 restrictions in the payment
//! planner. Do not allow auto-tapping a second source during these probes.
use super::myriad::{act, fund};
use super::*;
use Zone::{Battlefield as BF, Graveyard as GY, Hand};
use ironsmith::{
    Ability, AbilityKind,
    CardType::{Artifact, Creature, Instant, Land, Planeswalker},
    CastingMethod, DecisionMaker, Effect, LegalAction, ManaCost,
    ManaSymbol::{Blue, Colorless, Generic, White, X},
    StackEntry, StaticAbility, Subtype, Target, TotalCost, TriggerEvent,
    ability::ActivatedAbilityRuntimeExt,
    compute_legal_actions,
    costs::PaymentReason::{self, ActivateAbility, CastSpell},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, NumberContext, SelectObjectsContext},
    events::{DamageEvent, DamageTarget, EventCause},
    game_loop::resolve_stack_entry_with,
    mana_payment::{
        ManaPaymentExecution, ManaPaymentFailure, ManaPaymentRequest, execute_mana_payment_plan,
        plan_first_mana_payment,
    },
    object::AttachmentTarget,
    special_actions::{
        SpecialAction, TurnFaceUpMethod as Method, perform, perform_activate_mana_ability,
    },
};
fn named(route: &str, name: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":route,"faces":[name]})).remove(0)
}
fn put(g: &mut GameState, d: &CardDefinition, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, A, z)
}
fn probe(ty: CardType, sub: Option<Subtype>, n: u32) -> CardDefinition {
    let mut d = CardDefinitionBuilder::new(CardId::new(), "Payment probe")
        .card_types(vec![ty])
        .mana_cost(ManaCost::from_generic(n));
    if let Some(s) = sub {
        d = d.subtypes(vec![s]);
    }
    if ty == Creature {
        d = d.power_toughness(PowerToughness::fixed(3, 4));
    }
    if ty == Instant {
        d = d.with_spell_effect(vec![Effect::gain_life(1)]);
    }
    d.build()
}
struct Yes;
impl DecisionMaker for Yes {
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        if c.is_x_value { 1 } else { c.min }
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|o| o.legal)
            .take(c.max.unwrap_or(c.candidates.len()))
            .map(|o| o.id)
            .collect()
    }
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut Yes)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn program(g: &GameState, s: ObjectId, trigger: bool) -> StackEntry {
    let (i, p) = g
        .current_abilities(s)
        .unwrap()
        .into_iter()
        .enumerate()
        .find_map(|(i, a)| match a.kind {
            AbilityKind::Activated(x) if !trigger => Some((i, x.effects)),
            AbilityKind::Triggered(t) if trigger => Some((i, t.effects)),
            _ => None,
        })
        .unwrap();
    let o = g.object(s).unwrap();
    StackEntry::ability(s, A, p)
        .with_ability_index(i)
        .with_source_info(o.stable_id, o.name.to_string())
}
fn pool(g: &GameState) -> u32 {
    g.player(A).unwrap().mana_pool.total()
}
fn tap(g: &mut GameState, id: ObjectId) {
    g.remove_summoning_sickness(id);
    g.refresh_continuous_state().unwrap();
    let i = g
        .current_abilities(id)
        .unwrap()
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match &a.kind {
            AbilityKind::Activated(t) if t.is_runtime_mana_ability(g, id, A) => Some(i),
            _ => None,
        })
        .last()
        .expect("mana ability");
    perform_activate_mana_ability(g, A, id, i, &mut Yes).unwrap();
    assert!(g.stack.is_empty());
}
fn produce(g: &mut GameState, c: &Case) {
    let s = put(g, &c.def, BF);
    let mut id = s;
    match c.id {
        10143 => fund(g, "2gg"),
        14169 | 14170 => {
            g.add_counters(s, CounterType::Storage, 1).unwrap();
        }
        17325 | 17326 => {
            id = put(g, &probe(Land, None, 0), BF);
            assert!(g.attach_object_to_target(s, AttachmentTarget::Object(id)));
        }
        19458 => g.set_chosen_creature_type(s, Subtype::Kithkin),
        19871 => {
            g.add_counters(s, CounterType::Charge, 2).unwrap();
        }
        33436 => fund(g, "1"),
        _ => (),
    }
    tap(g, id);
    assert!(pool(g) > 0);
}
fn spend(g: &mut GameState, x: ObjectId, why: PaymentReason, cost: ManaCost, valid: bool) {
    let mut r = ManaPaymentRequest::new(A, x, why, cost);
    r.allow_mana_abilities = false;
    if !valid {
        assert!(
            matches!(
                plan_first_mana_payment(g, &r),
                Err(ManaPaymentFailure::NoLegalPlan)
            ),
            "unexpected payment from {:?}",
            g.object(x).unwrap().zone
        );
    } else {
        let p = plan_first_mana_payment(g, &r).expect("allowed use of mana");
        assert_eq!(
            execute_mana_payment_plan(g, &r, &p, &mut First).unwrap(),
            ManaPaymentExecution::Paid
        );
    }
}
fn one(g: &GameState, x: ObjectId, why: PaymentReason, valid: bool) {
    let mut h = g.clone();
    let before = pool(&h);
    spend(&mut h, x, why, ManaCost::from_generic(1), valid);
    assert_eq!(pool(&h), before - u32::from(valid));
}
fn source(c: &Case) {
    let g = &mut game();
    produce(g, c);
    let ty = match c.id {
        34542 | 46076 | 15125 | 60590 => Artifact,
        _ => Creature,
    };
    let subtype = match c.id {
        5381 => Some(Subtype::Wizard),
        14169 => Some(Subtype::Dragon),
        17326 => Some(Subtype::Rogue),
        19458 => Some(Subtype::Kithkin),
        19749 => Some(Subtype::Eldrazi),
        24120 | 50074 | 60297 => Some(Subtype::Elemental),
        34655 => Some(Subtype::Dinosaur),
        44139 => Some(Subtype::Myr),
        57217 => Some(Subtype::Elf),
        _ => None,
    };
    let mut d = probe(ty, subtype, 1);
    if c.id == 55560 {
        d.card.mana_cost = Some(ManaCost::from_symbols(vec![Blue]));
    }
    let anywhere = matches!(
        c.id,
        4395 | 17326 | 19458 | 24120 | 34542 | 34655 | 46076 | 55560
    );
    for z in [BF, Hand, GY] {
        let id = put(g, &d, z);
        one(
            g,
            id,
            ActivateAbility,
            c.id != 57217 && (z == BF || anywhere),
        );
        if z == BF {
            one(g, id, PaymentReason::Effect, false);
        }
    }
    let plain = put(g, &probe(CardType::Enchantment, None, 1), BF);
    one(g, plain, ActivateAbility, matches!(c.id, 4395 | 55560));
    if matches!(c.id, 60590 | 57217) {
        let spell = put(g, &d, Zone::Stack);
        one(g, spell, CastSpell, false);
    }
    if c.id == 57217 {
        let h = &mut game();
        let s = put(h, &c.def, BF);
        h.set_chosen_creature_type(s, Subtype::Elf);
        tap(h, s);
        let elf = put(h, &d, BF);
        one(h, elf, ActivateAbility, true);
    }
}
fn actions(g: &GameState, id: ObjectId) -> Vec<LegalAction> {
    compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id))
        .collect()
}
fn rider(c: &Case) {
    for alternate in [false, true] {
        if alternate && matches!(c.id, 14661 | 42783) {
            break;
        }
        let g = &mut game();
        produce(g, c);
        let total = pool(g);
        let (ty, sub) = match c.id {
            14661 => (Instant, None),
            42783 => (Artifact, None),
            44140 => (Creature, Some(Subtype::Myr)),
            50075 => (Creature, Some(Subtype::Elemental)),
            _ => (Creature, Some(Subtype::Dragon)),
        };
        let mut d = probe(ty, sub, if alternate { 6 } else { 0 });
        if alternate {
            d.alternative_casts = CardDefinitionBuilder::new(CardId::new(), "Dash")
                .dash(ManaCost::from_generic(total))
                .build()
                .alternative_casts;
        } else {
            d.additional_cost = TotalCost::mana(ManaCost::from_generic(total));
        }
        let x = put(g, &d, Hand);
        one(g, x, PaymentReason::Effect, false);
        let a=actions(g,x).into_iter().find(|a|matches!(a,LegalAction::CastSpell{casting_method,..}if casting_method.is_alternative()==alternate)).expect("cast with additional or alternate payment");
        act(g, A, a, &mut First).unwrap();
        let y = g.stack[0].object_id;
        assert_eq!(pool(g), 0);
        assert_eq!(g.object(y).unwrap().mana_spent_to_cast.total(), total);
    }
}
fn split(c: &Case) {
    for parts in [1u32, 2] {
        let g = &mut game();
        produce(g, c);
        assert_eq!(pool(g), 2);
        let plain = put(g, &probe(Creature, None, 1), Zone::Stack);
        one(g, plain, CastSpell, false);
        for i in 0..parts {
            let n = 2 / parts;
            let mut d = match c.id {
                17325 => probe(Creature, Some(Subtype::Assassin), n),
                33436 => probe(Planeswalker, None, n),
                33527 => {
                    if i == 0 {
                        probe(Creature, Some(Subtype::Mount), n)
                    } else {
                        probe(Artifact, Some(Subtype::Vehicle), n)
                    }
                }
                _ => probe(Creature, None, n),
            };
            if c.id == 19871 {
                d.card.mana_cost = Some(ManaCost::from_symbols(vec![X, Generic(n as u8)]));
            }
            let p = if c.id == 67823 { B } else { A };
            let x = g.create_object_from_definition(&d, p, Zone::Stack);
            g.stage_initial_controller_for_assembly(x, A);
            spend(g, x, CastSpell, d.card.mana_cost.clone().unwrap(), true);
            assert_eq!(pool(g), 2 - (i + 1) * n);
        }
    }
}
fn spend_special(c: &Case) {
    let g = &mut game();
    match c.id {
        14519 => {
            produce(g, c);
            produce(g, c);
            let x = put(
                g,
                &named("bearer-of-silence", "Bearer of Silence"),
                Zone::Stack,
            );
            let cost = ManaCost::from_symbols(vec![Generic(1), Colorless]);
            spend(g, x, PaymentReason::Effect, cost, true);
            assert_eq!(pool(g), 0);
        }
        35103 => {
            produce(g, c);
            let d = probe(Creature, None, 1);
            let x = put(g, &d, Zone::Stack);
            one(g, x, CastSpell, false);
            let hybrid = ManaCost::from_pips(vec![vec![Generic(2), White]]);
            spend(g, x, CastSpell, hybrid.clone(), true);
            assert_eq!(pool(g), 4);
            assert_eq!(g.player(A).unwrap().mana_pool.white, 0);
            spend(g, x, CastSpell, hybrid, false);
        }
        36052 => {
            let s = put(g, &c.def, BF);
            let a = put(g, &probe(Artifact, None, 1), BF);
            g.push_to_stack(program(g, s, true));
            resolve(g);
            assert_eq!(pool(g), 2);
            let d = probe(Creature, None, 1);
            let x = put(g, &d, BF);
            let spell = put(g, &d, Zone::Stack);
            let art = put(g, &probe(Artifact, None, 1), Zone::Stack);
            one(g, spell, CastSpell, false);
            one(g, art, CastSpell, true);
            for y in [a, x] {
                one(g, y, ActivateAbility, true);
                one(g, y, PaymentReason::Effect, true);
            }
        }
        44107 => {
            let src = put(g, &named("vedalken-engineer", "Vedalken Engineer"), BF);
            tap(g, src);
            put(g, &c.def, BF);
            g.refresh_continuous_state().unwrap();
            let mut bad = probe(Instant, None, 1);
            bad.card.mana_cost = Some(ManaCost::from_symbols(vec![Blue, White]));
            let id = put(g, &bad, Hand);
            assert!(actions(g, id).is_empty());
            let mut good = probe(Artifact, None, 1);
            good.card.mana_cost = bad.card.mana_cost;
            let id = put(g, &good, Hand);
            let a = actions(g, id).into_iter().next().unwrap();
            act(g, A, a, &mut First).unwrap();
            assert_eq!(pool(g), 0);
        }
        44143 | 44144 => {
            let id = put(g, &c.def, Hand);
            for valid in [false, true] {
                let mut h = g.clone();
                for _ in 0..2 {
                    let src = if valid {
                        put(&mut h, &named("llanowar-elves", "Llanowar Elves"), BF)
                    } else if c.id == 44143 {
                        put(
                            &mut h,
                            &named("elvish-spirit-guide", "Elvish Spirit Guide"),
                            Hand,
                        )
                    } else {
                        put(&mut h, &named("forest", "Forest"), BF)
                    };
                    tap(&mut h, src);
                }
                assert_eq!(pool(&h), 2);
                let a = actions(&h, id);
                assert_eq!(!a.is_empty(), valid);
                if valid {
                    act(&mut h, A, a.into_iter().next().unwrap(), &mut First).unwrap();
                    assert_eq!(pool(&h), 0);
                }
            }
        }
        47542 => {
            for method in [
                Method::TurnFaceUpAbility,
                Method::DisguiseAbility,
                Method::PrintedManaCost,
                Method::PrintedManaCost,
            ]
            .into_iter()
            .enumerate()
            {
                let mut h = g.clone();
                produce(&mut h, c);
                let cost = TotalCost::mana(ManaCost::from_generic(2));
                let mut d = CardDefinitionBuilder::new(CardId::new(), "Face")
                    .card_types(vec![Creature])
                    .power_toughness(PowerToughness::fixed(3, 4))
                    .mana_cost(ManaCost::from_generic(2));
                if method.0 < 2 {
                    d = d.with_ability(Ability::static_ability(if method.0 == 0 {
                        StaticAbility::morph(cost)
                    } else {
                        StaticAbility::disguise(cost)
                    }));
                }
                let x = put(&mut h, &d.build(), BF);
                assert!(h.set_face_down(x));
                if method.0 == 2 {
                    h.set_manifested(x);
                }
                if method.0 == 3 {
                    h.set_cloaked(x);
                }
                perform(
                    SpecialAction::TurnFaceUp {
                        permanent_id: x,
                        method: method.1,
                    },
                    &mut h,
                    A,
                    &mut First,
                )
                .unwrap();
                assert!(!h.is_face_down(x));
                assert_eq!(pool(&h), 0);
            }
        }
        _ => unreachable!(),
    }
}
fn choose(g: &mut GameState, a: LegalAction, kick: bool) {
    use ironsmith::{
        PriorityLoopState, PriorityResponse, TriggerQueue,
        decision::GameProgress,
        game_loop::{
            CastStage, apply_decision_context_with_dm as auto,
            apply_priority_response_with_dm as answer,
        },
    };
    let mut s = PriorityLoopState::new(g.players_in_game());
    let mut q = TriggerQueue::new();
    let mut progress = answer(
        g,
        &mut q,
        &mut s,
        &PriorityResponse::PriorityAction(a),
        &mut First,
    )
    .unwrap();
    for _ in 0..24 {
        if s.pending_cast.is_none() && s.pending_method_selection.is_none() {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = progress else {
            panic!("cast interrupted")
        };
        progress = if s
            .pending_cast
            .as_ref()
            .is_some_and(|p| p.stage == CastStage::ChoosingOptionalCosts)
        {
            answer(
                g,
                &mut q,
                &mut s,
                &PriorityResponse::OptionalCosts(if kick { vec![(0, 1)] } else { vec![] }),
                &mut First,
            )
        } else {
            auto(g, &mut q, &mut s, &ctx, &mut First)
        }
        .unwrap();
    }
    assert!(s.pending_cast.is_none() && s.pending_method_selection.is_none());
}
fn free(c: &Case) {
    let g = &mut game();
    if c.id == 12058 {
        g.turn.active_player = B;
        let d = CardDefinitionBuilder::new(CardId::new(), "Variable")
            .card_types(vec![Instant])
            .mana_cost(ManaCost::from_symbols(vec![X, Blue]))
            .with_spell_effect(vec![Effect::gain_life(1)])
            .build();
        g.create_object_from_definition(&d, B, Hand);
        let s = put(g, &c.def, BF);
        g.push_to_stack(program(g, s, false).with_targets(vec![Target::Player(B)]));
        resolve(g);
        assert_eq!(g.stack.len(), 2);
        assert_eq!(g.stack[0].controller, B);
        assert_eq!(g.stack[1].controller, A);
        for e in &g.stack {
            assert_eq!(e.x_value.unwrap_or(0), 0);
            assert_eq!(g.object(e.object_id).unwrap().mana_spent_to_cast.total(), 0);
        }
        return;
    }
    if c.id == 54782 {
        g.turn.active_player = B;
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(ironsmith::Step::CombatDamage);
        let src = g.create_object_from_definition(&probe(Creature, None, 1), B, BF);
        let card = g.create_object_from_definition(&probe(Creature, None, 6), B, Hand);
        let key = g.object(card).unwrap().stable_id;
        let s = put(g, &c.faces[1], BF);
        let ev = TriggerEvent::new_with_provenance(
            DamageEvent::with_cause(
                src,
                DamageTarget::Object(s),
                2,
                true,
                EventCause::combat_damage(src),
            ),
            Default::default(),
        );
        g.push_to_stack(program(g, s, true).with_triggering_event(ev));
        resolve(g);
        assert_eq!(g.stack.len(), 1);
        let spell = g.stack[0].object_id;
        assert_eq!(g.find_object_by_stable_id(key), Some(spell));
        assert_eq!(g.stack[0].controller, A);
        assert_eq!(g.object(spell).unwrap().mana_spent_to_cast.total(), 0);
        return;
    }
    let d = CardDefinitionBuilder::new(CardId::new(), "Test spell")
        .card_types(vec![Artifact])
        .mana_cost(ManaCost::from_generic(6))
        .with_ability(Ability::static_ability(StaticAbility::morph(
            TotalCost::mana(ManaCost::from_generic(1)),
        )))
        .additional_cost(TotalCost::from_cost(ironsmith::costs::Cost::life(3)))
        .kicker(TotalCost::from_cost(ironsmith::costs::Cost::life(2)))
        .build();
    let narset = c.id == 44550;
    let owner = if narset || c.id == 36678 { A } else { B };
    let x = g.create_object_from_definition(
        &d,
        owner,
        if narset { Zone::Library } else { Zone::Stack },
    );
    let key = g.object(x).unwrap().stable_id;
    if !narset {
        g.push_to_stack(StackEntry::new(x, owner));
    }
    match c.id {
        36672 | 36678 => {
            let s = put(g, &c.def, BF);
            g.push_to_stack(program(g, s, true).with_targets(vec![Target::Object(x)]));
        }
        44550 => {
            let s = put(g, &c.def, BF);
            g.push_to_stack(program(g, s, true));
        }
        68062 => {
            let s = put(g, &c.def, Zone::Stack);
            g.push_to_stack(StackEntry::new(s, A).with_targets(vec![Target::Object(x)]));
        }
        _ => unreachable!(),
    }
    resolve(g);
    let ex = g.find_object_by_stable_id(key).unwrap();
    assert!(g.exile.contains(&ex));
    g.turn.priority_player = Some(A);
    let mut short = g.clone();
    short.player_mut(A).unwrap().life = 2;
    assert!(actions(&short, ex).is_empty());
    for kick in [false, true] {
        let mut h = g.clone();
        fund(&mut h, "3");
        let choices = actions(&h, ex);
        assert!(!choices.is_empty(), "free cast must be available");
        for choice in choices {
            let mut h = h.clone();
            assert!(
                !matches!(&choice, LegalAction::CastSpell { casting_method,.. } if matches!(casting_method.origin_method(),CastingMethod::FaceDown|CastingMethod::FaceDownPlayFrom{..})),
                "illegal face down route: {choice:?}"
            );
            choose(&mut h, choice, kick);
            assert_eq!(h.stack.len(), 1);
            let spell = h.stack[0].object_id;
            assert_eq!(h.find_object_by_stable_id(key), Some(spell));
            assert!(!h.is_face_down(spell));
            assert_eq!(h.player(A).unwrap().life, if kick { 15 } else { 17 });
            assert_eq!(pool(&h), 3);
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "source" => source(c),
        "rider" => rider(c),
        "split" => split(c),
        "spend" => spend_special(c),
        "free" => free(c),
        _ => unreachable!(),
    }
}
