//! CR 702.62. Hand actions, upkeep ticks and the last-counter trigger are
//! separate events. Probe each independently to keep failures attributable.
use super::*;
use CounterType::Time;
use ironsmith::{
    DecisionMaker, Effect, LegalAction, ManaSymbol, SpecialAction, StackEntry, Step, Subtype,
    Target, TriggerQueue, TriggeredAbilityEntry, check_triggers,
    decision::SelectFirstDecisionMaker,
    decisions::context::{BooleanContext, NumberContext},
    game_loop::{
        extract_target_requirements_from_program_with_modes, put_triggers_on_stack_with_dm,
        resolve_stack_entry_with,
    },
    generate_step_trigger_events,
    special_actions::perform,
    static_abilities::StaticAbilityId,
};

struct Announce;
impl DecisionMaker for Announce {
    fn decide_number(&mut self, _: &GameState, ctx: &NumberContext) -> u32 {
        2.clamp(ctx.min, ctx.max)
    }
}
#[derive(Default)]
struct Decline(bool);
impl DecisionMaker for Decline {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.0 |= c.can_accept;
        false
    }
}
fn offered(g: &GameState, card: ObjectId) -> bool {
    ironsmith::compute_legal_actions(g,A).unwrap().iter().any(|action|
        matches!(action,LegalAction::SpecialAction(SpecialAction::Suspend{card_id}) if *card_id==card))
}

fn support(g: &mut GameState) {
    let body = CardDefinitionBuilder::new(CardId::new(), "Target soldier")
        .card_types(vec![CardType::Artifact, CardType::Creature])
        .subtypes(vec![Subtype::Soldier])
        .power_toughness(PowerToughness::fixed(3, 3))
        .build();
    for owner in [A, B] {
        let id = g.create_object_from_definition(&body, owner, Zone::Battlefield);
        g.add_counters(id, CounterType::PlusOnePlusOne, 1);
        g.create_object_from_definition(&body, owner, Zone::Hand);
        g.create_object_from_definition(&body, owner, Zone::Graveyard);
        let land = CardDefinitionBuilder::new(CardId::new(), "Nonbasic")
            .card_types(vec![CardType::Land])
            .build();
        g.create_object_from_definition(&land, owner, Zone::Battlefield);
        g.create_object_from_definition(&land, owner, Zone::Graveyard);
    }
}

fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut SelectFirstDecisionMaker)
        .unwrap()
        .expect_complete();
}
fn stack_trigger(g: &mut GameState, e: TriggeredAbilityEntry) {
    let mut q = TriggerQueue::new();
    q.add(e);
    put_triggers_on_stack_with_dm(g, &mut q, &mut SelectFirstDecisionMaker).unwrap();
    assert_eq!(g.stack.len(), 1);
    assert!(g.stack[0].is_ability);
}
fn stifle(g: &mut GameState) {
    let target = g.stack[0].target_id();
    let d = CardDefinitionBuilder::new(CardId::new(), "Stifle probe")
        .card_types(vec![CardType::Instant])
        .with_spell_effect(vec![Effect::counter_activated_or_triggered_ability()])
        .build();
    // Use the suspend controller's own spell. An opponent's spell entering
    // their graveyard would independently trigger Nihilith.
    let response = g.create_object_from_definition(&d, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(response, A).with_targets(vec![Target::Object(target)]));
    resolve(g);
    assert!(
        g.stack.is_empty(),
        "countered trigger remained on the stack"
    );
}

fn upkeep(g: &mut GameState, id: ObjectId, owner: PlayerId) -> Vec<TriggeredAbilityEntry> {
    g.turn.turn_number += 1;
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Upkeep);
    g.turn.active_player = owner;
    g.turn.priority_player = Some(owner);
    let event = generate_step_trigger_events(g).unwrap();
    check_triggers(g, &event)
        .into_iter()
        .filter(|e| e.source == id)
        .collect()
}
fn tick(g: &mut GameState, id: ObjectId) {
    let mut events = upkeep(g, id, A);
    assert_eq!(events.len(), 1, "owner upkeep should tick");
    stack_trigger(g, events.pop().unwrap());
}

// Clockspinning supplies a real targeting predicate for "suspended card".
fn valid_target(g: &GameState, id: ObjectId) -> bool {
    static CLOCK: std::sync::OnceLock<CardDefinition> = std::sync::OnceLock::new();
    let d=CLOCK.get_or_init(||ironsmith_compiler_runtime::compile_to_runtime_definition(
        "Clockspinning","Mana cost: {U}\nType: Instant\nBuyback {3}\nChoose a counter on target permanent or suspended card. Remove that counter from that permanent or card or put another of those counters on it.",false).unwrap());
    let req = extract_target_requirements_from_program_with_modes(
        g,
        d.spell_effect.as_ref().unwrap(),
        A,
        None,
        None,
    );
    assert_eq!(req.len(), 1);
    req[0].legal_targets.contains(&Target::Object(id))
}

fn is_cast(trigger: &TriggeredAbilityEntry) -> bool {
    trigger
        .ability
        .effects
        .all_effects()
        .into_iter()
        .any(|e| e.0.contains_current_source_suspend_cast())
}

fn remove(g: &mut GameState, id: ObjectId) -> Vec<TriggeredAbilityEntry> {
    let remover = creature(g, "Outside effect", 1, 1);
    let (removed, event) = g
        .remove_counters(id, Time, 1, Some(remover), Some(A))
        .unwrap();
    assert_eq!(removed, 1);
    check_triggers(g, &event)
        .into_iter()
        .filter(|e| e.source == id)
        .collect()
}
fn last(g: &mut GameState, id: ObjectId, pair: bool) {
    let events = remove(g, id);
    if pair {
        assert_eq!(
            events.len(),
            2,
            "independent time-counter and suspend abilities"
        );
    }
    let mut casts = events.into_iter().filter(is_cast);
    stack_trigger(g, casts.next().expect("no suspend cast trigger"));
    assert!(casts.next().is_none());
    assert_eq!(g.counter_count(id, Time), 0);
    assert_eq!(g.object(id).unwrap().zone, Zone::Exile);
}

fn from_hand(c: &Case) {
    let mut g = game();
    let card_id = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let stable = g.object(card_id).unwrap().stable_id;
    for symbol in [
        ManaSymbol::Red,
        ManaSymbol::Blue,
        ManaSymbol::Green,
        ManaSymbol::White,
        ManaSymbol::Black,
        ManaSymbol::Colorless,
    ] {
        g.player_mut(A).unwrap().mana_pool.add(symbol, 5);
    }
    assert!(!g.physical_card_viewable_by(card_id, B));
    assert!(offered(&g, card_id), "main phase special action");
    if matches!(c.scenario.as_str(), "instant" | "sorcery") {
        g.turn.phase = Phase::Beginning;
        g.turn.step = Some(Step::Upkeep);
        assert_eq!(offered(&g, card_id), c.scenario == "instant");
        g.turn.priority_player = Some(B);
        assert!(
            ironsmith::special_actions::can_perform(
                &SpecialAction::Suspend { card_id },
                &g,
                A,
                &mut Announce
            )
            .is_err()
        );
    } else {
        perform(SpecialAction::Suspend { card_id }, &mut g, A, &mut Announce).unwrap();
        let id = g.find_object_by_stable_id(stable).unwrap();
        assert_eq!(g.object(id).unwrap().zone, Zone::Exile);
        assert!(!g.is_face_down(id));
        assert!(g.physical_card_viewable_by(id, B));
        assert!(g.stack.is_empty());
        assert_eq!(g.turn_store.turn_history.total_spells_cast_this_turn(), 0);
        assert!(!offered(&g, id));
        let count = g.counter_count(id, Time);
        assert!(count > 0);
        if let Some(expected) = c.scenario.strip_prefix("lifecycle:") {
            assert_eq!(
                count,
                if expected == "X" {
                    2
                } else {
                    expected.parse::<u32>().unwrap()
                }
            );
            // Probe both the upkeep tick and an independent last-counter removal
            // from the very same suspended state.
            let mut upkeep_case = g.clone();
            assert!(upkeep(&mut upkeep_case, id, B).is_empty());
            tick(&mut upkeep_case, id);
            resolve(&mut upkeep_case);
            assert_eq!(upkeep_case.counter_count(id, Time), count - 1);
            if count > 1 {
                g.remove_counters(id, Time, count - 1, None, None).unwrap();
            }
            last(&mut g, id, false);
        } else if c.scenario == "targets" {
            support(&mut g);
            if count > 1 {
                g.remove_counters(id, Time, count - 1, None, None).unwrap();
            }
            last(&mut g, id, false);
            assert!(g.stack[0].targets.is_empty());
            resolve(&mut g);
            assert_eq!(g.stack.len(), 1);
            assert!(!g.stack[0].is_ability);
            assert!(!g.stack[0].targets.is_empty());
        }
    }
}

pub(super) fn run(c: &Case) {
    let k = c.scenario.as_str();
    if k.starts_with("lifecycle:")
        || matches!(k, "face_up" | "special" | "instant" | "sorcery" | "targets")
    {
        from_hand(c);
    } else {
        let mut g = game();
        let id = g.create_object_from_definition(&c.def, A, Zone::Exile);
        let stable = g.object(id).unwrap().stable_id;
        g.add_counters(id, Time, 2);
        match k {
            "status" => {
                let wrong_zone = g.create_object_from_definition(&c.def, A, Zone::Hand);
                let no_time = g.create_object_from_definition(&c.def, A, Zone::Exile);
                let plain = CardDefinitionBuilder::new(CardId::new(), "Plain")
                    .card_types(vec![CardType::Sorcery])
                    .build();
                let no_suspend = g.create_object_from_definition(&plain, A, Zone::Exile);
                g.add_counters(no_suspend, Time, 1);
                g.add_counters(wrong_zone, Time, 1);
                g.add_counters(no_time, CounterType::Charge, 1);
                assert!(valid_target(&g, id));
                for x in [wrong_zone, no_time, no_suspend] {
                    assert!(!valid_target(&g, x));
                }
            }
            "stifle_tick" => {
                tick(&mut g, id);
                stifle(&mut g);
                assert_eq!(g.counter_count(id, Time), 2);
                assert!(upkeep(&mut g, id, B).is_empty());
                tick(&mut g, id);
                resolve(&mut g);
                assert_eq!(g.counter_count(id, Time), 1);
            }
            "external" | "pair" | "decline" | "stifle_cast" | "haste" => {
                support(&mut g);
                assert!(
                    remove(&mut g, id).iter().all(|e| !is_cast(e)),
                    "early suspend trigger"
                );
                assert_eq!(g.counter_count(id, Time), 1);
                last(&mut g, id, k == "pair");
                match k {
                    "decline" | "stifle_cast" => {
                        if k == "decline" {
                            let mut dm = Decline::default();
                            resolve_stack_entry_with(&mut g, &mut dm)
                                .unwrap()
                                .expect_complete();
                            assert!(dm.0, "must be offered the option to cast");
                        } else {
                            stifle(&mut g);
                        }
                        assert!(g.stack.is_empty());
                        assert_eq!(g.object(id).unwrap().zone, Zone::Exile);
                        assert_eq!(g.counter_count(id, Time), 0);
                        assert!(!valid_target(&g, id));
                    }
                    "haste" => {
                        resolve(&mut g);
                        assert_eq!(g.stack.len(), 1);
                        assert!(!g.stack[0].is_ability);
                        resolve(&mut g);
                        let body = g.find_object_by_stable_id(stable).unwrap();
                        assert_eq!(g.object(body).unwrap().zone, Zone::Battlefield);
                        assert!(g.current_has_static_ability_id(body, StaticAbilityId::Haste));
                        g.set_current_controller(body, B).unwrap();
                        assert!(!g.current_has_static_ability_id(body, StaticAbilityId::Haste));
                    }
                    _ => assert!(matches!(k, "pair" | "external")),
                }
            }
            other => panic!("unknown suspend scenario {other}"),
        }
    }
}
