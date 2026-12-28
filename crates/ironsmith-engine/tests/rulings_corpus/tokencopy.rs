//! Donor tests start at token creation. They do not test the activation that
//! requested it. shared: scenarios use a controlled donor with known stats.
use super::*;
use ironsmith::{
    ChooseSpec, ColorSet, Effect, EffectContext, EffectExecutor, ObjectKind, StackEntry, Subtype,
    TriggerQueue, UnifiedObjectSnapshot,
    decision::SelectFirstDecisionMaker,
    effects::CreateTokenCopyEffect,
    game_loop::{apply_priority_response_with_dm, put_triggers_on_stack, resolve_stack_entry},
    object::AttachmentTarget,
    static_abilities::StaticAbilityId,
};

fn mana(g: &GameState, id: ObjectId) -> u32 {
    UnifiedObjectSnapshot::from_object(g.object(id).unwrap(), g).mana_value()
}

fn duplicate(g: &mut GameState, donor: ObjectId, rule: &str) -> ObjectId {
    let mut action = CreateTokenCopyEffect::one(ChooseSpec::SpecificObject(donor));
    match rule {
        "offspring" | "shared:nested_1" => action.set_base_power_toughness = Some((1, 1)),
        "embalm" | "eternalize" => {
            let black = rule == "eternalize";
            action = action
                .set_colors(if black {
                    ColorSet::BLACK
                } else {
                    ColorSet::WHITE
                })
                .added_subtype(Subtype::Zombie)
                .without_mana_cost();
            if black {
                action.set_base_power_toughness = Some((4, 4));
            }
        }
        _ => {}
    }
    let mut ctx = EffectContext::new_default(g.new_object_id(), A);
    let outcome = action.execute(g, &mut ctx).unwrap();
    let ironsmith::effect::OutcomeValue::Objects(ids) = outcome.value else {
        panic!("copy not created")
    };
    // A solved Case of the Pilfered Proof adds a Clue to the event.
    let token = if rule == "case" {
        let copies: Vec<_> = ids
            .into_iter()
            .filter(|&x| g.current_has_subtype(x, Subtype::Case))
            .collect();
        assert_eq!(copies.len(), 1);
        copies[0]
    } else {
        assert_eq!(ids.len(), 1);
        ids[0]
    };
    assert_ne!(token, donor);
    assert_eq!(g.object(token).unwrap().kind, ObjectKind::Token);
    assert_eq!(g.object(token).unwrap().zone, Zone::Battlefield);
    token
}

fn stats(g: &GameState, id: ObjectId) -> (Option<i32>, Option<i32>) {
    (g.current_power(id), g.current_toughness(id))
}

fn named(c: &Case) {
    let mut g = game();
    let rule = c.scenario.as_str();
    let teacher = (rule == "shared:level").then(|| {
        super::subject(
            &serde_json::json!({"route":"student-of-warfare","faces":["Student of Warfare"]}),
        )
    });
    let d = teacher.as_ref().map(|defs| &defs[0]).unwrap_or(&c.def);
    let mut donor = g.create_object_from_definition(d, A, Zone::Battlefield);
    let original = stats(&g, donor);
    match rule {
        "case" => {
            assert!(g.solve_case(donor));
        }
        "mount" => g.set_saddled_until_end_of_turn(donor),
        "suspect" => {
            assert!(g.set_suspected(donor));
        }
        "level" | "shared:level" => {
            g.add_counters(donor, CounterType::Level, 20).unwrap();
        }
        "backup" => {}
        _ => {
            g.add_counters(donor, CounterType::PlusOnePlusOne, 5)
                .unwrap();
            g.tap(donor);
            assert_eq!(g.counter_count(donor, CounterType::PlusOnePlusOne), 5);
            if matches!(rule, "encore" | "embalm" | "eternalize") {
                donor = g.move_object_by_effect(donor, Zone::Graveyard).unwrap();
            }
        }
    }
    let token = duplicate(&mut g, donor, rule);
    assert_eq!(g.current_name(token), g.current_name(donor));
    match rule {
        "case" => assert!(g.is_case_solved(donor) && !g.is_case_solved(token)),
        "mount" => assert!(g.is_saddled(donor) && !g.is_saddled(token)),
        "suspect" => assert!(g.is_suspected(donor) && !g.is_suspected(token)),
        "level" | "shared:level" => {
            assert_eq!(g.counter_count(token, CounterType::Level), 0);
            // Remove continuous buffs from the original Commander or Vindicator.
            let high = stats(&g, donor);
            let abilities = g.current_abilities(donor).unwrap().len();
            g.move_object_by_effect(donor, Zone::Exile).unwrap();
            assert_eq!(stats(&g, token), original);
            // These levelers gate their tap abilities with activation conditions
            // rather than adding or removing declarations. Compare legal actions
            // at zero, intermediate and maximum level with no mana for level up.
            if matches!(
                c.name.as_str(),
                "Enclave Cryptologist" | "Kazandu Tuskcaller"
            ) {
                let taps = |g: &mut GameState, id| {
                    g.remove_summoning_sickness(id);
                    g.refresh_continuous_state().unwrap();
                    ironsmith::compute_legal_actions(g, A)
                        .unwrap()
                        .iter()
                        .filter_map(|a| match a {
                            ironsmith::LegalAction::ActivateAbility {
                                source,
                                ability_index,
                            } if *source == id => Some(*ability_index),
                            _ => None,
                        })
                        .collect::<Vec<_>>()
                };
                assert!(taps(&mut g, token).is_empty());
                let mut middle = g.clone();
                middle.add_counters(token, CounterType::Level, 2).unwrap();
                let mid = taps(&mut middle, token);
                assert_eq!(mid.len(), 1);
                let mut upper = g.clone();
                upper.add_counters(token, CounterType::Level, 20).unwrap();
                let top = taps(&mut upper, token);
                assert_eq!(top.len(), 1);
                assert_ne!(mid, top);
            } else {
                assert_ne!(high, original);
            }
            g.add_counters(token, CounterType::Level, 20).unwrap();
            assert_eq!(stats(&g, token), high);
            assert_eq!(g.current_abilities(token).unwrap().len(), abilities);
        }
        "backup" => {
            let labels = |id| {
                let obj = g.object(id).unwrap();
                obj.abilities
                    .iter()
                    .enumerate()
                    .map(|(i, a)| (std::mem::discriminant(&a.kind), obj.ability_label(i)))
                    .collect::<Vec<_>>()
            };
            assert!(!labels(donor).is_empty());
            assert_eq!(labels(token), labels(donor));
        }
        "embalm" | "eternalize" => {
            let next = duplicate(&mut g, token, "");
            for id in [token, next] {
                assert_eq!(g.current_name(id), g.current_name(donor));
                assert!(g.current_has_subtype(id, Subtype::Zombie));
                assert_eq!(
                    g.current_colors(id),
                    Some(if rule == "eternalize" {
                        ColorSet::BLACK
                    } else {
                        ColorSet::WHITE
                    })
                );
                assert!(g.object(id).unwrap().mana_cost.is_none());
                assert_eq!(mana(&g, id), 0);
                assert_eq!(g.counter_count(id, CounterType::PlusOnePlusOne), 0);
                if rule == "eternalize" {
                    assert_eq!(stats(&g, id), (Some(4), Some(4)));
                }
            }
        }
        "ravenous" | "offspring" | "encore" | "donor" => {
            assert_eq!(g.counter_count(token, CounterType::PlusOnePlusOne), 0);
            if rule == "offspring" {
                assert_eq!(stats(&g, token), (Some(1), Some(1)));
            }
            assert_eq!(mana(&g, token), mana(&g, donor));
        }
        _ => panic!("unknown donor rule"),
    }
}

fn compile(name: &str, text: &str) -> CardDefinition {
    thread_local! {
        static DEFS:std::cell::RefCell<std::collections::HashMap<String,CardDefinition>>=std::cell::RefCell::new(std::collections::HashMap::new());
    }
    DEFS.with(|defs| {
        defs.borrow_mut()
            .entry(name.to_owned())
            .or_insert_with(|| {
                ironsmith_compiler_runtime::compile_to_runtime_definition(name, text, false)
                    .unwrap()
            })
            .clone()
    })
}

fn entry(as_token: bool) {
    let mut g = game();
    let d = compile(
        "Counter witness",
        "Mana cost: {2}{U}\nType: Creature — Drake\nPower/Toughness: 2/3\nThis creature enters with two +1/+1 counters on it.\nWhen this creature enters, you gain 1 life.",
    );
    let donor = if as_token {
        g.create_token_object_from_definition(&d, A, Zone::Battlefield)
    } else {
        g.create_object_from_definition(&d, A, Zone::Battlefield)
    };
    g.add_counters(donor, CounterType::PlusOnePlusOne, 5)
        .unwrap();
    g.take_pending_trigger_events();
    g.push_to_stack(StackEntry::ability(
        donor,
        A,
        vec![Effect::create_token_copy(ChooseSpec::SpecificObject(donor))],
    ));
    let mut state = ironsmith::PriorityLoopState::new(g.players_in_game());
    let mut queue = TriggerQueue::new();
    for _ in 0..2 {
        apply_priority_response_with_dm(
            &mut g,
            &mut queue,
            &mut state,
            &ironsmith::PriorityResponse::PriorityAction(ironsmith::LegalAction::PassPriority),
            &mut SelectFirstDecisionMaker,
        )
        .unwrap();
    }
    assert_eq!(g.battlefield.len(), 2);
    let token = *g.battlefield.iter().find(|&&id| id != donor).unwrap();
    assert_eq!(g.counter_count(token, CounterType::PlusOnePlusOne), 2);
    assert_eq!(g.counter_count(donor, CounterType::PlusOnePlusOne), 5);
    assert_eq!(
        queue.entries.iter().filter(|e| e.source == token).count(),
        1
    );
    put_triggers_on_stack(&mut g, &mut queue).unwrap();
    assert_eq!(g.player(A).unwrap().life, 20);
    resolve_stack_entry(&mut g).unwrap();
    assert_eq!(g.player(A).unwrap().life, 21);
}

fn shared(key: &str) {
    let mut g = game();
    let d = compile(
        "Printed witness",
        "Mana cost: {X}{2}{U}\nType: Creature — Drake\nPower/Toughness: 3/4\nFlying",
    );
    let mut donor = if key == "token" {
        g.create_token_object_from_definition(&d, A, Zone::Battlefield)
    } else {
        g.create_object_from_definition(&d, A, Zone::Battlefield)
    };
    match key {
        "face_down" => {
            assert_eq!(stats(&g, donor), (Some(3), Some(4)));
            assert!(g.set_face_down(donor));
            let token = duplicate(&mut g, donor, "");
            assert!(g.is_face_down(donor) && !g.is_face_down(token));
            assert_eq!(stats(&g, token), (Some(2), Some(2)));
            assert!(g.current_colors(token).unwrap().is_empty());
            assert!(g.current_subtypes(token).unwrap().is_empty());
            assert!(g.current_abilities(token).unwrap().is_empty());
            assert_eq!(mana(&g, token), 0);
            let name = g.current_name(token).unwrap();
            assert!(name.is_empty() || name == ironsmith::object::FACE_DOWN_DISPLAY_NAME);
        }
        "powerstone" | "mana" => {
            let d = CardDefinitionBuilder::new(CardId::new(), "Powerstone")
                .card_types(vec![CardType::Artifact])
                .subtypes(vec![Subtype::Powerstone])
                .build();
            let stone = g.create_token_object_from_definition(&d, A, Zone::Battlefield);
            g.tap(stone);
            let second = duplicate(&mut g, stone, "");
            assert!(g.is_tapped(stone) && !g.is_tapped(second));
            assert!(g.current_has_subtype(second, Subtype::Powerstone));
            assert_eq!(mana(&g, stone), 0);
            let token = duplicate(&mut g, donor, "");
            assert_eq!(mana(&g, token), 3);
            assert_eq!(
                g.object(token).unwrap().mana_cost,
                g.object(donor).unwrap().mana_cost
            );
        }
        "suspect" => {
            assert!(g.set_suspected(donor));
            let token = duplicate(&mut g, donor, "");
            assert!(g.is_suspected(donor) && !g.is_suspected(token));
        }
        "token" | "printed" | "x" | "nested" | "nested_1" | "graveyard" | "offspring" => {
            if key.starts_with("nested") {
                let first = duplicate(&mut g, donor, "");
                g.move_object_by_effect(donor, Zone::Exile).unwrap();
                donor = first;
            }
            if matches!(key, "printed" | "token" | "graveyard") {
                let aura = compile(
                    "Giant Strength",
                    "Mana cost: {R}{R}\nType: Enchantment — Aura\nEnchant creature\nEnchanted creature gets +2/+2.",
                );
                let aura = g.create_object_from_definition(&aura, A, Zone::Battlefield);
                assert!(g.attach_object_to_target(aura, AttachmentTarget::Object(donor)));
                assert_eq!(stats(&g, donor), (Some(5), Some(6)));
            }
            g.tap(donor);
            g.add_counters(donor, CounterType::PlusOnePlusOne, 5)
                .unwrap();
            if key == "graveyard" {
                donor = g.move_object_by_effect(donor, Zone::Graveyard).unwrap();
            }
            let token = duplicate(
                &mut g,
                donor,
                if matches!(key, "nested_1" | "offspring") {
                    "shared:nested_1"
                } else {
                    ""
                },
            );
            assert_eq!(g.current_name(token).as_deref(), Some("Printed witness"));
            assert!(g.current_has_static_ability_id(token, StaticAbilityId::Flying));
            assert!(!g.is_tapped(token));
            assert!(g.object(token).unwrap().attachments.is_empty());
            assert_eq!(g.counter_count(token, CounterType::PlusOnePlusOne), 0);
            assert_eq!(
                stats(&g, token),
                if matches!(key, "nested_1" | "offspring") {
                    (Some(1), Some(1))
                } else {
                    (Some(3), Some(4))
                }
            );
            assert_eq!(mana(&g, token), 3);
            assert!(
                g.object(token)
                    .unwrap()
                    .mana_cost
                    .as_deref()
                    .unwrap()
                    .has_x()
            );
        }
        _ => panic!("unknown shared copy scenario"),
    }
}

pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "shared:level" => named(c),
        "shared:entry" => entry(false),
        "shared:token_entry" => entry(true),
        key if key.starts_with("shared:") => shared(&key[7..]),
        _ => named(c),
    }
}
