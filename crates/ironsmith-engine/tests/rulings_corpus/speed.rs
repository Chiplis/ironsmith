//! Real Class and exhaust activations, independent speed, and speed gates.
use super::*;
use ironsmith::{
    AbilityKind, DecisionMaker, Effect, EffectContext, EffectExecutor, LegalAction, ManaSymbol,
    PlayerFilter, StackEntry, Step, TriggerQueue, Until, Value,
    continuous::{EffectTarget, Modification},
    decision::SelectFirstDecisionMaker,
    decisions::context::PriorityContext,
    effects::{ApplyContinuousEffect, GainLifeEffect},
    game_loop::{resolve_stack_entry_with, run_priority_loop_with},
    object::AttachmentTarget,
};
use ironsmith_core::ActivatedAbilityKeyword::ClassLevel;

fn fixture(name: &str, route: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":route,"faces":[name]})).remove(0)
}

fn fuel(g: &mut GameState) {
    let player = g.player_mut(A).unwrap();
    for color in [
        ManaSymbol::White,
        ManaSymbol::Red,
        ManaSymbol::Blue,
        ManaSymbol::Black,
        ManaSymbol::Green,
    ] {
        player.mana_pool.add(color, 5);
    }
    player.energy_counters = 10;
}

fn check_state(g: &mut GameState) {
    ironsmith::rules::state_based::apply_state_based_actions_with(g, &mut SelectFirstDecisionMaker)
        .unwrap();
}

fn speed(c: &Case) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    if c.name == "Lightwheel Enhancements" {
        let host = creature(&mut g, "Aura host", 2, 2);
        assert!(g.attach_object_to_target(id, AttachmentTarget::Object(host)));
    }
    let ctx = EffectContext::new_default(id, A);
    let read = |g: &GameState| {
        ironsmith::effects::resolve_value(g, &Value::Speed(PlayerFilter::You), &ctx).unwrap()
    };
    assert_eq!(read(&g), 0);
    assert_eq!(g.player_speed(A), None);
    check_state(&mut g);
    assert!(g.stack.is_empty());
    assert_eq!(g.player_speed(A), Some(1));
    assert_eq!(read(&g), 1);
    assert_eq!(g.player_speed(B), None);
    match c.scenario.as_str() {
        "control" => {
            ApplyContinuousEffect::new(
                EffectTarget::Specific(id),
                Modification::ChangeController(B),
                Until::Forever,
            )
            .execute(&mut g, &mut EffectContext::new_default(id, A))
            .unwrap();
            g.refresh_continuous_state().unwrap();
            assert_eq!(g.controller_of_id(id), Some(B));
            check_state(&mut g);
            assert_eq!((g.player_speed(A), g.player_speed(B)), (Some(1), Some(1)));
            assert!(g.stack.is_empty());
        }
        "retain" => {
            g.move_object_by_effect(id, Zone::Exile).unwrap();
            check_state(&mut g);
            assert_eq!(g.player_speed(A), Some(1));
            // Two opponent life-loss events in one turn produce a single increase.
            let src = creature(&mut g, "Drain", 1, 1);
            for _ in 0..2 {
                g.push_to_stack(StackEntry::ability(
                    src,
                    A,
                    vec![Effect::lose_life_player(1, PlayerFilter::Specific(B))],
                ));
                run_priority_loop_with(
                    &mut g,
                    &mut TriggerQueue::new(),
                    &mut SelectFirstDecisionMaker,
                )
                .unwrap()
                .expect_complete();
                assert_eq!(g.player_speed(A), Some(2));
            }
            assert_eq!(g.player(B).unwrap().life, 18);
        }
        "read" | "independent" | "cap" | "shared:max" => {
            for expected in [2, 3, 4, 4] {
                g.increase_speed(A, 1);
                assert_eq!(read(&g), expected);
                assert_eq!(g.has_max_speed(A), expected == 4);
                assert_eq!(g.player_speed(B), None);
            }
            g.increase_speed(B, 2);
            assert_eq!(g.player_speed(A), Some(4));
            assert_eq!(g.player_speed(B), Some(2));
            if c.scenario == "shared:max" {
                max_permissions();
            }
        }
        _ => unreachable!(),
    }
}

fn max_permissions() {
    let car = fixture("Walking Sarcophagus", "walking-sarcophagus");
    let aura = fixture("Lightwheel Enhancements", "lightwheel-enhancements");
    for n in [3, 4] {
        let mut g = game();
        let id = g.create_object_from_definition(&car, A, Zone::Battlefield);
        let spell = g.create_object_from_definition(&aura, A, Zone::Graveyard);
        g.increase_speed(A, n);
        fuel(&mut g);
        assert_eq!(
            (g.calculated_power(id), g.calculated_toughness(id)),
            if n == 4 {
                (Some(3), Some(3))
            } else {
                (Some(2), Some(1))
            }
        );
        let can_cast=ironsmith::compute_legal_actions(&g,A).unwrap().iter().any(|a|
            matches!(a,LegalAction::CastSpell{spell_id,from_zone:Zone::Graveyard,..} if *spell_id==spell));
        assert_eq!(can_cast, n == 4);
    }
}

fn activation(action: &LegalAction, id: ObjectId, index: usize) -> bool {
    matches!(action,LegalAction::ActivateAbility{source,ability_index}|LegalAction::ActivateManaAbility{source,ability_index} if *source==id && *ability_index==index)
}
fn legal(g: &GameState, id: ObjectId, index: usize) -> bool {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .iter()
        .any(|a| activation(a, id, index))
}

// Activate exactly once and inspect the stack at both players' priority windows.
struct Activate {
    id: ObjectId,
    index: usize,
    done: bool,
    observer: Option<ObjectId>,
    response: ObjectId,
    saw_response: bool,
    saw_trigger: bool,
}
impl DecisionMaker for Activate {
    fn decide_priority(&mut self, g: &GameState, c: &PriorityContext) -> LegalAction {
        if c.player == A && !self.done {
            self.done = true;
            return c
                .actions
                .iter()
                .find(|a| activation(a, self.id, self.index))
                .expect("activation unavailable")
                .clone();
        }
        if c.player == B && !g.stack.is_empty() {
            assert!(c.actions.iter().any(|a| activation(a, self.response, 0)));
            if let Some(observer) = self.observer {
                let count = g.counter_count(observer, CounterType::PlusOnePlusOne);
                if count == 0 {
                    assert_eq!(g.stack.len(), 2);
                    assert_eq!(g.stack.last().unwrap().object_id, observer);
                    self.saw_trigger = true;
                } else {
                    assert_eq!(count, 1);
                    assert_eq!(g.stack.last().unwrap().object_id, self.id);
                    assert_eq!(g.counter_count(self.id, CounterType::PlusOnePlusOne), 0);
                    self.saw_response = true;
                }
            } else if g.stack.last().unwrap().object_id == self.id && g.class_level(self.id) == 1 {
                self.saw_response = true;
            }
        }
        LegalAction::PassPriority
    }
}
fn activate(g: &mut GameState, id: ObjectId, index: usize, observer: Option<ObjectId>) {
    // Pass-only priority is automatically consumed by the engine. Give Bob
    // an actual response so the decision hook observes both stack windows.
    let response = CardDefinitionBuilder::new(CardId::new(), "Response")
        .card_types(vec![CardType::Artifact])
        .with_tap_ability(vec![Effect::gain_life(1)])
        .build();
    let response = g.create_object_from_definition(&response, B, Zone::Battlefield);
    let mut dm = Activate {
        response,
        id,
        index,
        done: false,
        observer,
        saw_response: false,
        saw_trigger: false,
    };
    run_priority_loop_with(g, &mut TriggerQueue::new(), &mut dm)
        .unwrap()
        .expect_complete();
    assert!(dm.done && dm.saw_response);
    assert_eq!(dm.saw_trigger, observer.is_some());
}

fn exhaust(c: &Case, kind: &str) {
    let mut g = game();
    let d = if c.scenario.starts_with("shared:") {
        fixture("Prowcatcher Specialist", "prowcatcher-specialist")
    } else {
        c.def.clone()
    };
    let src = g.create_object_from_definition(&d, A, Zone::Battlefield);
    g.remove_summoning_sickness(src);
    fuel(&mut g);
    let land = CardDefinitionBuilder::new(CardId::new(), "Land")
        .card_types(vec![CardType::Land])
        .build();
    g.create_object_from_definition(&land, A, Zone::Battlefield);
    let vehicle = CardDefinitionBuilder::new(CardId::new(), "Vehicle")
        .card_types(vec![CardType::Artifact])
        .subtypes(vec![ironsmith::Subtype::Vehicle])
        .build();
    g.create_object_from_definition(&vehicle, A, Zone::Battlefield);
    let index = g
        .current_abilities(src)
        .unwrap()
        .iter()
        .position(|a| matches!(&a.kind,AbilityKind::Activated(x) if x.is_exhaust_ability()))
        .unwrap();
    assert!(legal(&g, src, index));
    match kind {
        "trigger_order" => {
            let watch = if c.name == "Adrenaline Jockey" {
                c.def.clone()
            } else {
                fixture("Adrenaline Jockey", "adrenaline-jockey")
            };
            let observer = g.create_object_from_definition(&watch, A, Zone::Battlefield);
            activate(&mut g, src, index, Some(observer));
            assert_eq!(g.counter_count(src, CounterType::PlusOnePlusOne), 2);
            assert!(!legal(&g, src, index));
        }
        "timing" => {
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(Step::Upkeep);
            assert!(legal(&g, src, index));
            g.turn.active_player = B;
            g.turn.priority_player = Some(A);
            g.push_to_stack(StackEntry::ability(src, B, vec![Effect::gain_life(1)]));
            assert_eq!(legal(&g, src, index), d.card.name != "Bitter Work");
        }
        "reset" => {
            g.record_ability_activation(src, index);
            assert!(g.exhaust_ability_activated(src, index));
            assert!(!legal(&g, src, index));
            let exile = g.move_object_by_effect(src, Zone::Exile).unwrap();
            let new_id = g.move_object_by_effect(exile, Zone::Battlefield).unwrap();
            assert_ne!(src, new_id);
            g.remove_summoning_sickness(new_id);
            assert!(!g.exhaust_ability_activated(new_id, index));
            assert!(legal(&g, new_id, index));
        }
        _ => unreachable!(),
    }
}

fn bar(g: &GameState, id: ObjectId, to: u32) -> usize {
    g.current_abilities(id)
        .unwrap()
        .iter()
        .position(
            |a| matches!(&a.kind,AbilityKind::Activated(x) if x.keyword==Some(ClassLevel(to))),
        )
        .expect("missing Class level bar")
}

fn level(g: &mut GameState, id: ObjectId, to: u32) {
    let index = bar(g, id, to);
    let abilities = g.current_abilities(id).unwrap();
    let AbilityKind::Activated(a) = &abilities[index].kind else {
        unreachable!()
    };
    g.push_to_stack(StackEntry::ability(id, A, a.effects.clone()));
    assert_eq!(g.class_level(id), to - 1);
    resolve_stack_entry_with(g, &mut SelectFirstDecisionMaker)
        .unwrap()
        .expect_complete();
    assert_eq!(g.class_level(id), to);
}

fn class(c: &Case) {
    let mut g = game();
    fuel(&mut g);
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    assert_eq!(g.class_level(id), 1);
    match c.scenario.as_str() {
        "class_stack" => {
            // Include a creature for target selection and cards for draw triggers.
            creature(&mut g, "Trainee", 2, 2);
            for _ in 0..5 {
                g.create_object_from_definition(&c.def, A, Zone::Library);
            }
            let index = bar(&g, id, 2);
            activate(&mut g, id, index, None);
            assert_eq!(g.class_level(id), 2);
        }
        "class_independent" => {
            let other = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            let third = fixture(
                if c.name == "Wizard Class" {
                    "Cleric Class"
                } else {
                    "Wizard Class"
                },
                if c.name == "Wizard Class" {
                    "cleric-class"
                } else {
                    "wizard-class"
                },
            );
            let separate = g.create_object_from_definition(&third, A, Zone::Battlefield);
            check_state(&mut g);
            assert!(
                [id, other, separate]
                    .iter()
                    .all(|i| g.battlefield.contains(i))
            );
            level(&mut g, id, 2);
            level(&mut g, id, 3);
            level(&mut g, other, 2);
            assert_eq!(
                [
                    g.class_level(id),
                    g.class_level(other),
                    g.class_level(separate)
                ],
                [3, 2, 1]
            );
        }
        "class_bars" | "shared:class_sections" => {
            for current in 1..=3 {
                for next in 2..=3 {
                    let idx = bar(&g, id, next);
                    assert_eq!(
                        legal(&g, id, idx),
                        next == current + 1,
                        "level {current} to {next}"
                    );
                    g.turn.phase = Phase::Beginning;
                    g.turn.step = Some(Step::Upkeep);
                    assert!(!legal(&g, id, idx));
                    g.turn.phase = Phase::FirstMain;
                    g.turn.step = None;
                }
                if current < 3 {
                    level(&mut g, id, current + 1);
                }
            }
            if c.scenario == "shared:class_sections" {
                sections();
            }
        }
        _ => unreachable!(),
    }
}

fn sections() {
    // Observable examples for all three sections, including earlier abilities
    // staying active after the second bar resolves.
    let mut g = game();
    let cleric = fixture("Cleric Class", "cleric-class");
    let barbarian = fixture("Barbarian Class", "barbarian-class");
    let first = g.create_object_from_definition(&cleric, A, Zone::Battlefield);
    let second = g.create_object_from_definition(&barbarian, A, Zone::Battlefield);
    let body = creature(&mut g, "Witness", 1, 1);
    for n in 1..=3 {
        if n > 1 {
            level(&mut g, first, n);
            level(&mut g, second, n);
        }
        let before = g.player(A).unwrap().life;
        let gain = GainLifeEffect::you(1)
            .execute(&mut g, &mut EffectContext::new_default(body, A))
            .unwrap();
        assert_eq!(g.player(A).unwrap().life, before + 2);
        let triggers = gain
            .events
            .iter()
            .flat_map(|e| ironsmith::check_triggers(&g, e))
            .filter(|t| t.source == first)
            .count();
        assert_eq!(triggers, usize::from(n >= 2));
        assert_eq!(
            g.object_has_ability(body, &ironsmith::StaticAbility::haste()),
            n == 3
        );
    }
}

pub(super) fn run(c: &Case) {
    let key = c.scenario.strip_prefix("shared:").unwrap_or(&c.scenario);
    match key {
        "control" | "retain" | "cap" | "independent" | "read" | "max" => speed(c),
        "timing" | "reset" | "trigger_order" => exhaust(c, key),
        "class_stack" | "class_bars" | "class_independent" | "class_sections" => class(c),
        _ => panic!("unknown speed scenario"),
    }
}
