//! Animation changes characteristics in place. Exercise the actual activated
//! abilities where the ruling concerns paying a cost or a printed threshold.
use super::*;
use ironsmith::{
    AbilityKind, ChooseSpec, DecisionMaker, EffectContext, EffectExecutor, LegalAction, ManaSymbol,
    PriorityLoopState, PriorityResponse, SelectObjectsContext, Step, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification, PtSublayer},
    decision::{GameProgress, SelectFirstDecisionMaker},
    decisions::context::DecisionContext,
    effects::{AttachToEffect, permanents::ReconfigureEffect},
    object::AttachmentTarget,
};

fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let source = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(source, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn pt(g: &GameState, x: ObjectId) -> (i32, i32) {
    (
        g.calculated_power(x).unwrap(),
        g.calculated_toughness(x).unwrap(),
    )
}
fn animate(g: &mut GameState, x: ObjectId) {
    change(g, x, Modification::AddCardTypes(vec![CardType::Creature]));
    change(
        g,
        x,
        Modification::SetPowerToughness {
            power: 13.into(),
            toughness: 14.into(),
            sublayer: PtSublayer::Setting,
        },
    );
    assert!(g.current_is_creature(x));
    assert_eq!(pt(g, x), (13, 14));
}

fn attack(g: &GameState, x: ObjectId) -> bool {
    g.current_is_creature(x) && ironsmith::can_attack(g.object(x).unwrap(), g)
}
fn offered(g: &GameState, x: ObjectId, i: usize) -> bool {
    ironsmith::compute_legal_actions(g,A).unwrap().iter().any(|a|matches!(a,
   LegalAction::ActivateAbility{source,ability_index}|LegalAction::ActivateManaAbility{source,ability_index}
    if *source==x&&*ability_index==i))
}
// Baked definitions may omit display labels. Locate the cost or effect
// structurally, then use the ordinary priority and resolution paths.
fn indices(g: &GameState, x: ObjectId, keyword: &str) -> Vec<usize> {
    g.current_abilities(x)
        .unwrap()
        .iter()
        .enumerate()
        .filter_map(|(i, a)| {
            let AbilityKind::Activated(act) = &a.kind else {
                return None;
            };
            let effects = act.effects.flattened_default_effects();
            let found = match keyword {
                "crew" => act.mana_cost.costs().iter().any(|cost| {
                    cost.effect_ref()
                        .and_then(|e| e.downcast_ref::<ironsmith::effects::CrewCostEffect>())
                        .is_some()
                }),
                "station" => effects.iter().any(|e| {
                    e.downcast_ref::<ironsmith::effects::PutCountersEffect>()
                        .is_some_and(|p| p.counter_type == CounterType::Charge)
                }),
                "reconfigure" => effects
                    .iter()
                    .any(|e| e.downcast_ref::<ReconfigureEffect>().is_some()),
                _ => unreachable!(),
            };
            found.then_some(i)
        })
        .collect()
}
struct Pick(Vec<ObjectId>);
impl DecisionMaker for Pick {
    fn decide_objects(&mut self, _: &GameState, ctx: &SelectObjectsContext) -> Vec<ObjectId> {
        self.0
            .iter()
            .copied()
            .filter(|x| ctx.candidates.iter().any(|c| c.legal && c.id == *x))
            .collect()
    }
}
fn activate(g: &mut GameState, x: ObjectId, i: usize, objects: Vec<ObjectId>) {
    g.turn.priority_player = Some(A);
    assert!(offered(g, x, i), "activation not offered");
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut q = TriggerQueue::new();
    let mut dm = Pick(objects);
    let a = LegalAction::ActivateAbility {
        source: x,
        ability_index: i,
    };
    let mut progress = ironsmith::game_loop::apply_priority_response_with_dm(
        g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(a),
        &mut dm,
    )
    .unwrap();
    for _ in 0..32 {
        if state.pending_activation.is_none() {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = progress else {
            panic!("pending activation has no decision")
        };
        assert!(
            !matches!(ctx, DecisionContext::Priority(_)),
            "priority during payment"
        );
        progress = ironsmith::game_loop::apply_decision_context_with_dm(
            g, &mut q, &mut state, &ctx, &mut dm,
        )
        .unwrap();
    }
    assert!(state.pending_activation.is_none());
    assert!(!g.stack.is_empty());
}
fn resolve(g: &mut GameState) {
    ironsmith::game_loop::resolve_stack_entry_with(g, &mut SelectFirstDecisionMaker)
        .unwrap()
        .expect_complete();
    g.turn.priority_player = Some(A);
    g.refresh_continuous_state().unwrap();
}

fn station(g: &mut GameState, x: ObjectId, args: &[&str]) {
    let level: u32 = args[2].parse().unwrap();
    let key = args[1];
    if key == "override" {
        animate(g, x);
        return;
    }
    if args.len() == 5 {
        assert!(!g.current_is_creature(x));
        g.set_summoning_sick(x);
        if level > 1 {
            g.add_counters(x, CounterType::Charge, level - 1).unwrap();
        }
        g.refresh_continuous_state().unwrap();
        assert!(!g.current_is_creature(x), "below threshold");
        g.add_counters(x, CounterType::Charge, 1).unwrap();
        g.refresh_continuous_state().unwrap();
        assert!(g.current_is_creature(x), "at threshold");
        assert_eq!(
            pt(g, x),
            (args[3].parse().unwrap(), args[4].parse().unwrap())
        );
        if key == "attack" {
            g.untap(x);
            assert_eq!(
                attack(g, x),
                g.object_has_ability(x, &ironsmith::StaticAbility::haste())
            );
            g.remove_summoning_sickness(x);
            assert!(attack(g, x));
        }
        if key == "copy" {
            assert!(
                !g.calculated_copiable_values(x)
                    .unwrap()
                    .card_types
                    .contains(&CardType::Creature)
            );
        }
        g.remove_counters(x, CounterType::Charge, 1, None, Some(A))
            .unwrap();
        g.refresh_continuous_state().unwrap();
        assert!(!g.current_is_creature(x), "below threshold again");
        return;
    }
    let i = indices(g, x, "station")[0];
    let start = match key {
        "above" => level,
        "negative" => 1,
        _ => 0,
    };
    if start > 0 {
        g.add_counters(x, CounterType::Charge, start).unwrap();
    }
    g.refresh_continuous_state().unwrap();
    assert!(!offered(g, x, i), "cannot station itself");
    let pilot = creature(g, "Pilot", if key == "negative" { -1 } else { 2 }, 3);
    g.set_summoning_sick(pilot);
    if key == "timing" {
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::BeginCombat);
        assert!(!offered(g, x, i));
        g.turn.phase = Phase::FirstMain;
        g.turn.step = None;
    }
    let power_at_payment = g.calculated_power(pilot).unwrap();
    activate(g, x, i, vec![pilot]);
    assert!(g.is_tapped(pilot));
    assert_eq!(g.counter_count(x, CounterType::Charge), start);
    if key == "power" {
        g.add_counters(pilot, CounterType::PlusOnePlusOne, 3)
            .unwrap();
        // The ship itself may buff the pilot (Sarcophagus gives +1/+0).
        assert_eq!(g.calculated_power(pilot), Some(power_at_payment + 3));
        let mut gone = g.clone();
        gone.move_object_by_effect(pilot, Zone::Graveyard).unwrap();
        resolve(&mut gone);
        assert_eq!(
            gone.counter_count(x, CounterType::Charge),
            start + (power_at_payment + 3) as u32,
            "last known power"
        );
    }
    resolve(g);
    let delta = match key {
        "power" => (power_at_payment + 3) as u32,
        "negative" => 0,
        _ => power_at_payment.max(0) as u32,
    };
    assert_eq!(g.counter_count(x, CounterType::Charge), start + delta);
}

fn crew(g: &mut GameState, x: ObjectId, args: &[&str]) {
    let key = args[1];
    assert!(!g.current_is_creature(x));
    if key == "override" {
        animate(g, x);
        return;
    }
    let i = indices(g, x, "crew")[0];
    assert!(!offered(g, x, i));
    let p = creature(g, "Pilot", 20, 2);
    g.set_summoning_sick(p);
    g.tap(p);
    assert!(!offered(g, x, i));
    g.untap(p);
    let mut pilots = vec![p];
    if key == "extra" {
        pilots.push(creature(g, "Copilot", 20, 2));
    }
    g.set_summoning_sick(x);
    let before = g
        .turn_store
        .turn_history
        .entered_battlefield_snapshots_this_turn()
        .len();
    activate(g, x, i, pilots.clone());
    for pilot in pilots {
        assert!(g.is_tapped(pilot), "crew cost paid before resolution");
    }
    assert!(!g.current_is_creature(x));
    resolve(g);
    assert!(g.current_is_creature(x));
    assert!(
        g.current_card_types(x)
            .unwrap()
            .contains(&CardType::Artifact)
    );
    let stats = (args[2].parse().unwrap(), args[3].parse().unwrap());
    assert_eq!(pt(g, x), stats);
    match key {
        "entry" => assert_eq!(
            g.turn_store
                .turn_history
                .entered_battlefield_snapshots_this_turn()
                .len(),
            before
        ),
        "copy" => assert!(
            !g.calculated_copiable_values(x)
                .unwrap()
                .card_types
                .contains(&CardType::Creature)
        ),
        "again" => {
            let other = creature(g, "Relief pilot", 20, 2);
            activate(g, x, i, vec![other]);
            assert!(g.is_tapped(other));
            resolve(g);
            assert_eq!(pt(g, x), stats);
        }
        "combat" | "sick" => {
            assert_eq!(
                attack(g, x),
                g.object_has_ability(x, &ironsmith::StaticAbility::haste())
            );
            g.remove_summoning_sickness(x);
            assert!(attack(g, x));
            let d = CardDefinitionBuilder::new(CardId::new(), "Attacker")
                .card_types(vec![CardType::Creature])
                .power_toughness(PowerToughness::fixed(3, 3))
                .build();
            let a = g.create_object_from_definition(&d, B, Zone::Battlefield);
            assert!(ironsmith::can_block(
                g.object(a).unwrap(),
                g.object(x).unwrap(),
                g
            ));
            g.tap(x);
            assert!(!ironsmith::can_block(
                g.object(a).unwrap(),
                g.object(x).unwrap(),
                g
            ));
        }
        "separate" => {
            assert!(g.object(p).unwrap().attached_to.is_none());
            g.add_counters(x, CounterType::PlusOnePlusOne, 1).unwrap();
            assert_eq!(pt(g, p), (20, 2));
            g.move_object_by_effect(x, Zone::Graveyard).unwrap();
            assert!(g.battlefield.contains(&p));
        }
        _ => assert!(!g.is_tapped(x)),
    }
}

fn gear(g: &mut GameState, x: ObjectId, key: &str) {
    let host = creature(g, "Host", 3, 4);
    let mut ctx = EffectContext::new_default(x, A);
    assert!(g.current_is_creature(x));
    let printed = g.calculated_subtypes(x);
    if key == "self" {
        AttachToEffect::new(ChooseSpec::SpecificObject(x))
            .execute(g, &mut ctx)
            .unwrap();
        assert_eq!(g.object(x).unwrap().attached_to, None);
    }
    if key == "shed" {
        let gear = CardDefinitionBuilder::new(CardId::new(), "Second Equipment")
            .card_types(vec![CardType::Artifact])
            .subtypes(vec![ironsmith::Subtype::Equipment])
            .build();
        let second = g.create_object_from_definition(&gear, A, Zone::Battlefield);
        assert!(g.attach_object_to_target(second, AttachmentTarget::Object(x)));
    }
    if matches!(key, "timing" | "tapped") {
        for color in [
            ManaSymbol::Red,
            ManaSymbol::White,
            ManaSymbol::Green,
            ManaSymbol::Blue,
            ManaSymbol::Black,
        ] {
            g.player_mut(A).unwrap().mana_pool.add(color, 10);
        }
        let ids = indices(g, x, "reconfigure");
        assert_eq!(ids.len(), 2);
        g.tap(x);
        assert_eq!(ids.iter().filter(|&&i| offered(g, x, i)).count(), 1);
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::BeginCombat);
        assert!(ids.iter().all(|&i| !offered(g, x, i)));
        g.turn.phase = Phase::FirstMain;
        g.turn.step = None;
    }
    AttachToEffect::new(ChooseSpec::SpecificObject(host))
        .execute(g, &mut ctx)
        .unwrap();
    g.refresh_continuous_state().unwrap();
    assert_eq!(
        g.object(x).unwrap().attached_to,
        Some(AttachmentTarget::Object(host))
    );
    if key == "shed" {
        ironsmith::apply_state_based_actions(g).unwrap();
        assert!(g.object(x).unwrap().attachments.is_empty());
        assert_eq!(
            g.object(x).unwrap().attached_to,
            Some(AttachmentTarget::Object(host)),
            "state-based actions must leave the reconfigured Equipment attached to its host"
        );
    }
    assert!(!g.current_is_creature(x));
    // Subtype loss has a separate ruling. An error here must not prevent
    // exercising the independent tap, timing and attachment scenarios.
    if key == "types" {
        let is_creature_type =
            |s: &ironsmith::Subtype| s.belongs_to_family(ironsmith::types::SubtypeFamily::Creature);
        assert!(printed.iter().any(is_creature_type));
        let attached = g.calculated_subtypes(x);
        assert!(attached.contains(&ironsmith::Subtype::Equipment));
        assert!(
            !attached.iter().any(is_creature_type),
            "creature subtypes must be lost on attachment: {attached:?}"
        );
    }
    if matches!(key, "timing" | "tapped") {
        assert!(g.is_tapped(x));
    } else {
        g.tap(host);
        assert!(!g.is_tapped(x));
        g.untap(host);
        if key != "independent" {
            g.tap(x);
        }
        assert!(!g.is_tapped(host));
    }
    {
        ReconfigureEffect::new(ChooseSpec::Source)
            .execute(g, &mut ctx)
            .unwrap();
        g.refresh_continuous_state().unwrap();
        assert!(g.current_is_creature(x));
        assert_eq!(g.is_tapped(x), key != "independent");
        assert!(g.object(x).unwrap().attached_to.is_none());
        assert_eq!(g.calculated_subtypes(x), printed);
    }
}

pub(super) fn run(c: &Case) {
    let args: Vec<_> = c.scenario.split(':').collect();
    let mut g = game();
    let x = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    g.refresh_continuous_state().unwrap();
    match args[0] {
        "station" => station(&mut g, x, &args),
        "crew" => crew(&mut g, x, &args),
        "gear" => gear(&mut g, x, args[1]),
        "animate" => {
            // A neutral tap ability lets us probe the same object on each side of animation.
            let a = CardDefinitionBuilder::new(CardId::new(), "Tap fixture")
                .with_tap_ability(vec![ironsmith::Effect::gain_life(1)])
                .build();
            let i = g.object(x).unwrap().abilities.len();
            g.object_mut(x)
                .unwrap()
                .abilities_mut()
                .push(a.abilities[0].clone());
            g.untap(x);
            g.set_summoning_sick(x);
            g.refresh_continuous_state().unwrap();
            assert!(offered(&g, x, i));
            animate(&mut g, x);
            assert!(!offered(&g, x, i) && !attack(&g, x));
            g.remove_summoning_sickness(x);
            assert!(offered(&g, x, i) && attack(&g, x));
        }
        _ => unreachable!(),
    }
}
