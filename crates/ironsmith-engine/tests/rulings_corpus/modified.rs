//! Counter history through state-based actions, payments and proliferation.
use super::*;
use ironsmith::{
    AbilityKind, ChooseSpec, DecisionMaker, Effect, EffectContext, LegalAction, ManaSymbol,
    ObjectFilter, PriorityLoopState, PriorityResponse, SelectObjectsContext, StackEntry, Target,
    TriggerEvent, TriggerQueue, Until, Value, check_triggers, compute_legal_actions,
    costs::{CostContext, CostPaymentResult},
    decision::{GameProgress, SelectFirstDecisionMaker},
    decisions::{
        context::{DecisionContext, ProliferateContext},
        specs::ProliferateResponse,
    },
    effects::PutCountersEffect,
    events::{KeywordActionKind, SpellCastEvent, ZoneChangeEvent},
    game_loop::{
        apply_decision_context_with_dm, apply_priority_response_with_dm, check_and_apply_sbas,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    static_abilities::StaticAbilityId,
};
const P: CounterType = CounterType::PlusOnePlusOne;
const M: CounterType = CounterType::MinusOneMinusOne;
fn fixture(name: &str, route: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":route,"faces":[name]})).remove(0)
}
fn effect(g: &mut GameState, src: ObjectId, who: PlayerId, e: Effect) {
    ironsmith::execute_effect(g, &e, &mut EffectContext::new_default(src, who)).unwrap();
}
fn modified(c: &Case, k: &str) {
    for (ty, player) in [(P, A), (M, B), (CounterType::Charge, B)] {
        let mut g = game();
        let src = g.create_object_from_definition(
            &c.def,
            A,
            match k {
                "modified" => Zone::Hand,
                "exploit" => Zone::Hand,
                _ => Zone::Battlefield,
            },
        );
        let x = if k == "flying" {
            src
        } else {
            creature(&mut g, "Marked", 4, 4)
        };
        let other = creature(&mut g, "Unmarked", 8, 8);
        let giver = CardDefinitionBuilder::new(CardId::new(), "Counter source")
            .card_types(vec![CardType::Artifact])
            .build();
        let giver = g.create_object_from_definition(&giver, player, Zone::Battlefield);
        let verify = |g: &GameState, active: bool| {
            let n = ironsmith::effects::resolve_value(
                g,
                &Value::Count(ObjectFilter::creature().you_control().modified()),
                &EffectContext::new_default(src, A),
            )
            .unwrap();
            assert_eq!(n, i32::from(active));
            match k {
                "modified" => {}
                "power" => assert_eq!(g.current_power(src), Some(1 + 2 * n)),
                "exploit" => {
                    struct Pick(ObjectId);
                    impl DecisionMaker for Pick {
                        fn decide_targets(
                            &mut self,
                            _: &GameState,
                            _: &ironsmith::decisions::context::TargetsContext,
                        ) -> Vec<Target> {
                            vec![Target::Object(self.0)]
                        }
                    }
                    let mut t = g.clone();
                    // Exploit counts modified creatures as it is cast.
                    // Casting through priority records that snapshot.
                    t.player_mut(A).unwrap().mana_pool.add(ManaSymbol::Black, 2);
                    let cast = compute_legal_actions(&t, A)
                        .unwrap()
                        .into_iter()
                        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==src))
                        .unwrap();
                    announce(&mut t, cast, &mut Pick(other));
                    assert_eq!(t.stack[0].targets, vec![Target::Object(other)]);
                    if active {
                        t.remove_counters(x, ty, 1, Some(giver), Some(player))
                            .unwrap();
                    } else {
                        t.add_counters(x, ty, 1).unwrap();
                    }
                    resolve_stack_entry_with(&mut t, &mut SelectFirstDecisionMaker)
                        .unwrap()
                        .expect_complete();
                    assert_eq!(t.current_toughness(other), Some(6 - n));
                }
                _ => {
                    let ability = match k {
                        "flying" => StaticAbilityId::Flying,
                        "haste" => StaticAbilityId::Haste,
                        "lifelink" => StaticAbilityId::Lifelink,
                        _ => StaticAbilityId::Trample,
                    };
                    assert_eq!(g.current_has_static_ability_id(x, ability), active);
                    assert!(!g.current_has_static_ability_id(other, ability));
                }
            }
        };
        verify(&g, false);
        effect(
            &mut g,
            giver,
            player,
            Effect::put_counters(ty, 1, ChooseSpec::SpecificObject(x)),
        );
        assert_eq!(g.counter_count(x, ty), 1);
        verify(&g, true);
        g.remove_counters(x, ty, 1, Some(giver), Some(player))
            .unwrap();
        verify(&g, false);
    }
}
fn infect(c: &Case, k: &str) {
    for blocked in [false, true] {
        let mut g = game();
        let d = if c.scenario.starts_with("shared:") {
            g.create_object_from_definition(&c.def, A, Zone::Hand);
            fixture("Blight Mamba", "blight-mamba")
        } else {
            c.def.clone()
        };
        let src = g.create_object_from_definition(&d, A, Zone::Battlefield);
        let victim = creature(&mut g, "Body", 5, 5);
        if blocked {
            effect(
                &mut g,
                victim,
                A,
                Effect::prevent_all_damage(Until::EndOfTurn),
            );
        }
        effect(
            &mut g,
            src,
            A,
            Effect::deal_damage(2, ChooseSpec::SpecificObject(victim)),
        );
        effect(
            &mut g,
            src,
            A,
            Effect::deal_damage(2, ChooseSpec::SpecificPlayer(B)),
        );
        let n = if blocked { 0 } else { 2 };
        assert_eq!(g.counter_count(victim, M), n);
        assert_eq!(g.damage_on(victim), 0);
        assert_eq!(
            g.player(B).unwrap().poison_counters,
            if blocked { 0 } else { 2 }
        );
        assert_eq!(g.player(B).unwrap().life, 20);
        if k == "remain" {
            effect(
                &mut g,
                victim,
                A,
                Effect::regenerate(ChooseSpec::SpecificObject(victim), Until::EndOfTurn),
            );
            effect(
                &mut g,
                src,
                A,
                Effect::destroy(ChooseSpec::SpecificObject(victim)),
            );
            assert!(g.battlefield.contains(&victim) && g.is_tapped(victim));
            assert_eq!(g.counter_count(victim, M), n);
            ironsmith::turn::execute_cleanup_step(&mut g);
            assert_eq!(g.counter_count(victim, M), n);
        }
    }
}
fn modular(c: &Case, shared: bool) {
    for damage in [0, 1] {
        let mut g = game();
        let template = if shared {
            fixture("Arcbound Worker", "arcbound-worker")
        } else {
            c.def.clone()
        };
        let src = g.create_object_from_definition(&template, A, Zone::Battlefield);
        let giver = if shared {
            g.create_object_from_definition(&c.def, B, Zone::Hand)
        } else {
            src
        };
        let target = CardDefinitionBuilder::new(CardId::new(), "Recipient")
            .card_types(vec![CardType::Artifact, CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();
        let target = g.create_object_from_definition(&target, A, Zone::Battlefield);
        g.add_counters(src, P, 4);
        let plus = g.counter_count(src, P);
        let minus = g.current_toughness(src).unwrap() - damage;
        assert!(minus > 0);
        if damage > 0 {
            g.mark_damage(src, 1);
        }
        effect(
            &mut g,
            giver,
            if shared { B } else { A },
            Effect::put_counters(M, minus, ChooseSpec::SpecificObject(src)),
        );
        assert_eq!(g.counter_count(src, P), plus);
        let mut q = TriggerQueue::new();
        check_and_apply_sbas(&mut g, &mut q).unwrap();
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        assert!(!g.battlefield.contains(&src));
        q.entries.retain(|t| {
            t.source == src
                && t.triggering_event
                    .downcast::<ZoneChangeEvent>()
                    .is_some_and(|z| z.to == Zone::Graveyard)
        });
        assert_eq!(q.entries.len(), 1, "expected one modular death trigger");
        let change = q.entries[0]
            .triggering_event
            .downcast::<ZoneChangeEvent>()
            .unwrap();
        let snapshot = change.snapshot.as_ref().expect("last known information");
        assert_eq!(snapshot.counter_count(P), plus);
        assert_eq!(snapshot.counter_count(M), minus as u32);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut SelectFirstDecisionMaker).unwrap();
        assert_eq!(g.counter_count(target, P), 0);
        resolve_stack_entry_with(&mut g, &mut SelectFirstDecisionMaker)
            .unwrap()
            .expect_complete();
        assert_eq!(g.counter_count(target, P), plus);
    }
}

struct Payment(ObjectId);
impl DecisionMaker for Payment {
    fn decide_objects(&mut self, _: &GameState, ctx: &SelectObjectsContext) -> Vec<ObjectId> {
        assert_eq!((ctx.min, ctx.max), (1, Some(1)));
        assert!(ctx.candidates.iter().any(|c| c.legal && c.id == self.0));
        vec![self.0]
    }
}
fn activate(g: &mut GameState, src: ObjectId, index: usize, dm: &mut impl DecisionMaker) {
    let action = LegalAction::ActivateAbility {
        source: src,
        ability_index: index,
    };
    announce(g, action, dm);
}
fn announce(g: &mut GameState, action: LegalAction, dm: &mut impl DecisionMaker) {
    assert!(compute_legal_actions(g, A).unwrap().contains(&action));
    let mut q = TriggerQueue::new();
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut progress = apply_priority_response_with_dm(
        g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(action),
        dm,
    )
    .unwrap();
    for _ in 0..24 {
        if state.pending_activation.is_none()
            && state.pending_cast.is_none()
            && state.pending_method_selection.is_none()
        {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = progress else {
            panic!("missing cost choice")
        };
        assert!(
            !matches!(ctx, DecisionContext::Priority(_)),
            "priority during payment"
        );
        progress = apply_decision_context_with_dm(g, &mut q, &mut state, &ctx, dm).unwrap();
    }
    assert!(state.pending_activation.is_none());
    assert!(state.pending_cast.is_none() && state.pending_method_selection.is_none());
    assert_eq!(g.stack.len(), 1);
}
fn blight(c: &Case, k: &str) {
    let mut g = game();
    let d = if c.scenario.starts_with("shared:") {
        g.create_object_from_definition(&c.def, A, Zone::Hand);
        fixture("Champion of the Weird", "champion-of-the-weird")
    } else {
        c.def.clone()
    };
    let (idx, cost) = d
        .abilities
        .iter()
        .enumerate()
        .find_map(|(i, a)| {
            let AbilityKind::Activated(a) = &a.kind else {
                return None;
            };
            a.mana_cost
                .costs()
                .iter()
                .find(|cost| {
                    cost.effect_ref()
                        .and_then(|e| e.downcast_ref::<PutCountersEffect>())
                        .is_some_and(|p| p.completion_action == Some(KeywordActionKind::Blight))
                })
                .map(|cost| (i, cost))
        })
        .expect("printed blight cost");
    let n = if d.card.name == "Champion of the Weird" {
        2
    } else {
        1
    };
    let enemy = CardDefinitionBuilder::new(CardId::new(), "Opponent")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(5, 5))
        .build();
    let enemy = g.create_object_from_definition(&enemy, B, Zone::Battlefield);
    let src = g.create_object_from_definition(
        &d,
        A,
        if k == "priority" {
            Zone::Battlefield
        } else {
            Zone::Hand
        },
    );
    let mut auto = SelectFirstDecisionMaker;
    let ctx = CostContext::new(src, A, &mut auto);
    if k == "empty" {
        assert!(cost.can_pay(&g, &ctx).is_err());
    }
    let size = if k == "fatal" { 1 } else { 5 };
    let choice = creature(&mut g, "Chosen", size, size);
    let other = creature(&mut g, "Other", 4, 4);
    assert!(cost.can_pay(&g, &ctx).is_ok());
    let mut dm = Payment(choice);
    if k == "priority" {
        g.remove_summoning_sickness(src);
        if d.card.name == "Sting-Slinger" {
            g.player_mut(A).unwrap().mana_pool.add(ManaSymbol::Red, 2);
        }
        activate(&mut g, src, idx, &mut dm);
    } else {
        assert!(matches!(
            cost.pay(&mut g, &mut CostContext::new(src, A, &mut dm))
                .unwrap(),
            CostPaymentResult::Paid
        ));
    }
    assert_eq!(g.counter_count(choice, M), n);
    assert_eq!(g.counter_count(other, M), 0);
    assert_eq!(g.counter_count(enemy, M), 0);
    check_and_apply_sbas(&mut g, &mut TriggerQueue::new()).unwrap();
    assert_eq!(g.battlefield.contains(&choice), k != "fatal");
}

struct Proliferate(Vec<ObjectId>, usize);
impl DecisionMaker for Proliferate {
    fn decide_proliferate(
        &mut self,
        g: &GameState,
        ctx: &ProliferateContext,
    ) -> ProliferateResponse {
        let id = self.0[self.1];
        assert!(ctx.eligible_permanents.iter().any(|x| x.0 == id));
        if self.1 == 1 {
            assert_eq!(g.counter_count(self.0[0], P), 2);
        }
        self.1 += 1;
        ProliferateResponse {
            permanents: vec![id],
            players: vec![],
        }
    }
    fn decide_priority(
        &mut self,
        _: &GameState,
        _: &ironsmith::decisions::context::PriorityContext,
    ) -> LegalAction {
        assert!(
            self.1 == 0 || self.1 == self.0.len(),
            "priority between actions"
        );
        LegalAction::PassPriority
    }
}
fn resolve(g: &mut GameState, ids: Vec<ObjectId>) {
    let mut dm = Proliferate(ids, 0);
    resolve_stack_entry_with(g, &mut dm)
        .unwrap()
        .expect_complete();
    assert_eq!(dm.1, dm.0.len());
}
fn twice(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let a = creature(&mut g, "First", 3, 3);
    let b = creature(&mut g, "Second", 3, 3);
    g.add_counters(a, P, 1);
    g.add_counters(b, M, 1);
    g.player_mut(A)
        .unwrap()
        .mana_pool
        .add(ManaSymbol::Colorless, 4);
    let index = c
        .def
        .abilities
        .iter()
        .position(|a| matches!(a.kind, AbilityKind::Activated(_)))
        .unwrap();
    activate(&mut g, src, index, &mut SelectFirstDecisionMaker);
    let mut dm = Proliferate(vec![a, b], 0);
    ironsmith::game_loop::run_priority_loop_with(&mut g, &mut TriggerQueue::new(), &mut dm)
        .unwrap()
        .expect_complete();
    assert_eq!(dm.1, 2);
    assert_eq!(g.counter_count(a, P), 2);
    assert_eq!(g.counter_count(b, M), 2);
}
fn on_cast(c: &Case, hatchling: bool) {
    for starting in [0, 4] {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        if starting > 0 {
            g.add_counters(src, M, starting);
        }
        let x = creature(&mut g, "Control", 3, 3);
        g.add_counters(x, P, 1);
        let d = CardDefinitionBuilder::new(CardId::new(), "Spell")
            .card_types(vec![CardType::Instant])
            .color_indicator(c.def.card.colors())
            .with_spell_effect(vec![Effect::gain_life(1)])
            .build();
        let id = g.create_object_from_definition(&d, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(id, A));
        let event = TriggerEvent::new_with_provenance(
            SpellCastEvent::from_completed_cast(id, A, Zone::Hand, &g),
            Default::default(),
        );
        let mut q = TriggerQueue::new();
        for t in check_triggers(&g, &event)
            .into_iter()
            .filter(|t| t.source == src)
        {
            q.add(t);
        }
        assert_eq!(q.entries.len(), if hatchling { 2 } else { 1 });
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut SelectFirstDecisionMaker).unwrap();
        if hatchling {
            for i in 1..=2 {
                resolve(&mut g, vec![]);
                assert_eq!(g.counter_count(src, M), starting.saturating_sub(i));
                assert!(g.battlefield.contains(&src));
            }
        } else {
            resolve(&mut g, vec![x]);
            assert_eq!(g.counter_count(x, P), 2);
        }
        assert_eq!(g.player(A).unwrap().life, 20);
        assert_eq!(g.stack.len(), 1);
        resolve(&mut g, vec![]);
        assert_eq!(g.player(A).unwrap().life, 21);
    }
}
fn lethal(c: &Case, k: &str) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let other = creature(&mut g, "Other", 2, 2);
    let survivor = creature(&mut g, "Survivor", 7, 7);
    let victim = if k == "martyr" { other } else { src };
    g.add_counters(victim, P, 1);
    g.add_counters(survivor, P, 1);
    let mut effects = vec![Effect::deal_damage(
        g.current_toughness(src).unwrap(),
        ChooseSpec::SpecificObject(src),
    )];
    if k == "martyr" {
        effects.push(Effect::deal_damage(3, ChooseSpec::SpecificObject(other)));
    }
    g.push_to_stack(StackEntry::ability(survivor, A, effects));
    resolve_stack_entry_with(&mut g, &mut SelectFirstDecisionMaker)
        .unwrap()
        .expect_complete();
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
    check_and_apply_sbas(&mut g, &mut q).unwrap();
    try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
    assert!(!g.battlefield.contains(&victim) && !g.battlefield.contains(&src));
    q.entries.retain(|e| e.source == src);
    assert_eq!(q.entries.len(), 1);
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut SelectFirstDecisionMaker).unwrap();
    resolve(&mut g, vec![survivor]);
    assert_eq!(g.counter_count(survivor, P), 2);
    assert!(!g.battlefield.contains(&victim));
}

fn required(c: &Case) {
    let mut g = game();
    let spell = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let foe = CardDefinitionBuilder::new(CardId::new(), "Foe")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(4, 4))
        .build();
    let foe = g.create_object_from_definition(&foe, B, Zone::Battlefield);
    g.player_mut(A).unwrap().mana_pool.add(ManaSymbol::Green, 2);
    let legal = |g: &GameState| {
        compute_legal_actions(g, A)
            .unwrap()
            .iter()
            .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==spell))
    };
    assert!(!legal(&g));
    let mine = creature(&mut g, "Only target", 3, 3);
    g.add_counters(mine, P, 1);
    assert!(legal(&g));
    let id = g.move_object_by_effect(spell, Zone::Stack).unwrap();
    g.push_to_stack(StackEntry::new(id, A).with_targets(vec![Target::Object(mine)]));
    resolve(&mut g, vec![mine]);
    assert_eq!(g.counter_count(mine, P), 2);
    assert_eq!((g.damage_on(mine), g.damage_on(foe)), (0, 0));
}

fn targeted(c: &Case, k: &str) {
    for valid in [false, true] {
        let mut g = game();
        let marker = creature(&mut g, "Marker", 5, 5);
        g.add_counters(marker, P, 1);
        let mut d = CardDefinitionBuilder::new(CardId::new(), "Responder")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(4, 4));
        if k == "sickness" {
            d = d.indestructible();
        }
        let mut targets = vec![];
        let spell = g.create_object_from_definition(&c.def, A, Zone::Hand);
        if k == "fuel" {
            g.player_mut(A).unwrap().mana_pool.add(ManaSymbol::Blue, 4);
            let legal = |g: &GameState| {
                compute_legal_actions(g, A)
                    .unwrap()
                    .iter()
                    .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==spell))
            };
            assert!(!legal(&g));
            let target = g.create_object_from_definition(&d.build(), B, Zone::Stack);
            g.push_to_stack(StackEntry::new(target, B));
            assert!(legal(&g));
            targets.push(Target::Object(target));
            if !valid {
                g.pop_from_stack().unwrap();
                g.move_object_by_effect(target, Zone::Graveyard).unwrap();
            }
        } else {
            let target = g.create_object_from_definition(&d.build(), B, Zone::Battlefield);
            if k == "smell" {
                let mine = creature(&mut g, "Fighter", 3, 3);
                targets.push(Target::Object(mine));
                if !valid {
                    g.move_object_by_effect(mine, Zone::Graveyard).unwrap();
                }
            }
            targets.push(Target::Object(target));
            if !valid || k == "smell" {
                g.move_object_by_effect(target, Zone::Graveyard).unwrap();
            }
        }
        let spell = g.move_object_by_effect(spell, Zone::Stack).unwrap();
        g.push_to_stack(StackEntry::new(spell, A).with_targets(targets.clone()));
        resolve(&mut g, if valid { vec![marker] } else { vec![] });
        assert_eq!(g.counter_count(marker, P), 1 + u32::from(valid));
        if valid {
            let Target::Object(target) = targets[0] else {
                unreachable!()
            };
            match k {
                "smell" => assert_eq!(g.damage_on(target), 0),
                "sickness" => assert!(g.battlefield.contains(&target)),
                "volt" => assert_eq!(g.damage_on(target), 3),
                "fuel" => assert!(g.stack.is_empty()),
                _ => unreachable!(),
            }
        }
    }
}

pub(super) fn run(c: &Case) {
    let k = c.scenario.trim_start_matches("shared:");
    match k {
        "required" => required(c),
        "single" | "empty" | "priority" | "fatal" => blight(c, k),
        "snapshot" | "modular" => modular(c, k == "snapshot"),
        "prevent" | "remain" => infect(c, k),
        "twice" => twice(c),
        "tide" | "hatchling" => on_cast(c, k == "hatchling"),
        "martyr" | "lethal" => lethal(c, k),
        "fuel" | "sickness" | "smell" | "volt" => targeted(c, k),
        "modified" | "lifelink" | "haste" | "trample" | "power" | "flying" | "exploit" => {
            modified(c, k)
        }
        _ => unreachable!(),
    }
}
