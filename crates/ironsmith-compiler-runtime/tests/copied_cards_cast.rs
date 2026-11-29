//! Source-authored and deliberately unrun (cf8 p04): "Copy <cards> [N times].
//! You may cast [any number of] the copies [without paying their mana
//! costs]." Each copy is cast through the tagged-cast copy mode, once per
//! copy made; every cast is optional (CR 707.12).
use ironsmith::cards::CardDefinition;
use ironsmith_compiled_artifact::CompiledCardArtifact;
use ironsmith_compiler_runtime::{compile_to_artifact, compile_to_runtime_definition};
use ironsmith_runtime_catalog::artifact_materializer::materialize_artifact;

fn definitions(index: usize) -> [CardDefinition; 2] {
    let rows: Vec<serde_json::Value> =
        serde_json::from_str(include_str!("../../../fixtures/copied_cards_cast.json.fixture"))
            .unwrap();
    let row = &rows[index];
    let name = row["name"].as_str().unwrap();
    let text = row["text"].as_str().unwrap();
    let (direct, loss) = ironsmith_compiler::parse_loss::capture(|| {
        compile_to_runtime_definition(name, text, false)
    });
    assert!(!loss.is_lossy(), "{}", loss.reasons_text());
    let (compiled, loss) =
        ironsmith_compiler::parse_loss::capture(|| compile_to_artifact(name, text, false));
    assert!(!loss.is_lossy(), "{}", loss.reasons_text());
    let (artifact, _) = compiled.unwrap();
    let restored = CompiledCardArtifact::from_json(&artifact.to_json().unwrap()).unwrap();
    assert_eq!(artifact, restored);
    [direct.unwrap(), materialize_artifact(&restored).unwrap()]
}

fn copy_casts(debug: &str) -> usize {
    debug.matches("as_copy: true").count()
}

#[test]
fn mnemonic_deluge_casts_three_free_copies_of_the_exiled_card() {
    for definition in definitions(0) {
        assert!(!ironsmith::cards::generated_definition_has_unimplemented_content(&definition));
        let effects = definition.spell_effect.as_ref().unwrap().flattened_default_effects();
        let repeat = effects.iter().find_map(|effect|
            effect.downcast_ref::<ironsmith::effects::RepeatEffectsEffect>()).unwrap();
        assert_eq!(repeat.count, ironsmith::effect::Value::Fixed(3));
        let mut casts = Vec::new();
        for effect in &repeat.effects {
            effect.visit_child_effects(&mut |child| {
                if let Some(cast) = child.downcast_ref::<ironsmith::effects::CastTaggedEffect>() {
                    casts.push(cast.clone());
                }
            });
        }
        assert_eq!(casts.len(), 1);
        assert!(casts[0].as_copy);
        assert!(casts[0].without_paying_mana_cost);
        assert!(!casts[0].allow_land);
    }
}

#[test]
fn arcane_bombardment_casts_a_copy_of_each_card_exiled_with_it() {
    for definition in definitions(1) {
        assert!(!ironsmith::cards::generated_definition_has_unimplemented_content(&definition));
        let debug = format!("{definition:?}");
        assert!(copy_casts(&debug) >= 1, "{debug}");
        assert!(debug.contains("__source_exiled__") || debug.contains("SourceExiled"), "{debug}");
    }
}

#[test]
fn chandra_ultimate_chooses_an_exiled_spell_card_and_casts_three_copies() {
    for definition in definitions(2) {
        assert!(!ironsmith::cards::generated_definition_has_unimplemented_content(&definition));
        let debug = format!("{definition:?}");
        assert!(copy_casts(&debug) >= 3, "{debug}");
        assert!(debug.contains("ChooseObjects"), "{debug}");
    }
}

#[test]
fn bloodthirsty_adversary_casts_copies_inside_its_reflexive_payment_result() {
    for definition in definitions(3) {
        assert!(!ironsmith::cards::generated_definition_has_unimplemented_content(&definition));
        let debug = format!("{definition:?}");
        assert!(copy_casts(&debug) >= 1, "{debug}");
        assert!(debug.contains("without_paying_mana_cost: true"), "{debug}");
        assert!(debug.contains("PlusOnePlusOne"), "{debug}");
    }
}

#[test]
fn zethi_casts_copies_of_exiled_cards_with_kick_counters() {
    for definition in definitions(4) {
        assert!(!ironsmith::cards::generated_definition_has_unimplemented_content(&definition));
        let debug = format!("{definition:?}");
        assert!(copy_casts(&debug) >= 1, "{debug}");
        assert!(debug.contains("kick"), "{debug}");
        assert!(debug.contains("Exile"), "{debug}");
    }
}

#[test]
fn current_controller_and_owner_of_the_cast_zone_are_independent_of_the_caster() {
    use ironsmith::{CardId, CardType, GameState, PlayerId, StackEntry, Zone};
    use ironsmith::cards::builders::CardDefinitionBuilder;
    use ironsmith::game_loop::resolve_stack_entry;
    let [alice, bob] = [PlayerId(0), PlayerId(1)];
    let forest = CardDefinitionBuilder::new(CardId::new(), "Forest").card_types(vec![CardType::Land]).build();
    let draw = compile_to_runtime_definition("Twinned Vision",
        "Mana cost: {1}{U}\nType: Instant\nDraw a card. If this spell wasn't cast from your hand, draw two cards instead.", false).unwrap();
    let counters = compile_to_runtime_definition("Patched Plaything",
        "Mana cost: {2}{W}\nType: Artifact Creature — Toy\nPower/Toughness: 4/3\nDouble strike\nThis creature enters with two -1/-1 counters on it if you cast it from your hand.", false).unwrap();
    for (definition, draws_cards) in [(&draw, true), (&counters, false)] {
        for owner in [alice, bob] {
            for caster in [alice, bob] {
                for controller in [alice, bob] {
                    let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
                    for _ in 0..3 { game.create_object_from_definition(&forest, controller, Zone::Library); }
                    let spell = game.create_object_from_definition(definition, owner, Zone::Stack);
                    let identity = game.object(spell).unwrap().stable_id;
                    let origin = Some(ironsmith_core::cost_model::CompletedCastOrigin { caster, zone: Zone::Hand, zone_owner: owner });
                    game.object_mut(spell).unwrap().optional_costs_paid.cast_origin = origin;
                    let mut entry = StackEntry::new(spell, caster);
                    entry.optional_costs_paid.cast_origin = origin;
                    game.push_to_stack(entry);
                    if caster != controller {
                        let source = game.create_object_from_definition(&forest, controller, Zone::Battlefield);
                        let gain = ironsmith::effects::GainControlEffect::permanent(ironsmith::ChooseSpec::SpecificObject(spell));
                        game.push_to_stack(StackEntry::ability(source, controller, vec![ironsmith::Effect::new(gain)]));
                        resolve_stack_entry(&mut game).unwrap();
                    }
                    assert_eq!(game.current_controller(spell), Some(controller));
                    resolve_stack_entry(&mut game).unwrap();
                    if draws_cards {
                        assert_eq!(game.player(controller).unwrap().hand.len(), if controller == owner { 1 } else { 2 },
                            "draw: owner {owner:?}, caster {caster:?}, controller {controller:?}");
                    } else {
                        let permanent = game.object(game.find_object_by_stable_id(identity).unwrap()).unwrap();
                        let count = game.counter_count(permanent.id, ironsmith::object::CounterType::MinusOneMinusOne);
                        assert_eq!(count, if caster == controller && owner == controller { 2 } else { 0 },
                            "entry: owner {owner:?}, caster {caster:?}, controller {controller:?}");
                    }
                }
            }
        }
    }
}

#[test]
fn casting_a_copy_from_another_players_hand_retains_that_hand_and_the_new_owner() {
    use ironsmith::cards::builders::CardDefinitionBuilder;
    use ironsmith::decision::SelectFirstDecisionMaker;
    use ironsmith::effects::{CastTaggedEffect, EffectContext, execute_effect};
    use ironsmith::{CardId, CardType, Effect, GameState, PlayerFilter, PlayerId, Zone};
    let alice = PlayerId(0);
    let bob = PlayerId(1);
    let vision = compile_to_runtime_definition("Twinned Vision",
        "Mana cost: {1}{U/R}\nType: Instant\nDraw a card. If this spell wasn't cast from your hand, draw two cards instead.", false).unwrap();
    let forest = CardDefinitionBuilder::new(CardId::new(), "Forest").card_types(vec![CardType::Land]).build();
    for owner in [alice, bob] {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let original = game.create_object_from_definition(&vision, owner, Zone::Hand);
        let source = game.create_object_from_definition(&forest, alice, Zone::Battlefield);
        for _ in 0..3 { game.create_object_from_definition(&forest, alice, Zone::Library); }
        let original_card = ironsmith::snapshot::ObjectSnapshot::from_object_id(&game, original).unwrap();
        let mut choices = SelectFirstDecisionMaker;
        let mut context = EffectContext::new(source, alice, &mut choices);
        context.set_tagged_objects("original", vec![original_card]);
        let cast = CastTaggedEffect::new("original", PlayerFilter::You).as_copy().without_paying_mana_cost();
        execute_effect(&mut game, &Effect::new(cast), &mut context).unwrap();
        assert_eq!(game.stack.len(), 1);
        let entry = game.stack.last().unwrap();
        let copy = game.object(entry.object_id).unwrap();
        assert_eq!(copy.owner, alice);
        assert_eq!(copy.optional_costs_paid.cast_origin.unwrap().zone_owner, owner);
        assert_eq!(entry.optional_costs_paid.cast_origin, copy.optional_costs_paid.cast_origin);
        let initial = game.player(alice).unwrap().hand.len();
        ironsmith::game_loop::resolve_stack_entry(&mut game).unwrap();
        assert_eq!(game.object(original).unwrap().zone, Zone::Hand);
        assert_eq!(game.player(alice).unwrap().hand.len() - initial, if owner == alice { 1 } else { 2 });
    }
}

#[test]
fn venser_checks_whose_hand_the_entering_creature_was_cast_from() {
    use ironsmith::{GameState, PlayerId, StackEntry, Zone};
    use ironsmith::object::CounterType;
    let alice = PlayerId(0);
    let bob = PlayerId(1);
    let venser = compile_to_runtime_definition("Venser, Visionary Traveler",
        "Mana cost: {3}{W}{U}\nType: Legendary Planeswalker — Venser\nLoyalty: 4\nEach nontoken creature you control that wasn't cast from your hand enters with two additional +1/+1 counters on it.", false).unwrap();
    let creature = compile_to_runtime_definition("Llanowar Elves",
        "Mana cost: {G}\nType: Creature — Elf Druid\nPower/Toughness: 1/1\n{T}: Add {G}.", false).unwrap();
    for (owner, from, expected) in [(bob, Zone::Hand, 0), (alice, Zone::Hand, 2), (bob, Zone::Graveyard, 2)] {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        game.create_object_from_definition(&venser, bob, Zone::Battlefield);
        let spell = game.create_object_from_definition(&creature, owner, Zone::Stack);
        let stable = game.object(spell).unwrap().stable_id;
        let origin = Some(ironsmith_core::cost_model::CompletedCastOrigin { caster: bob, zone: from, zone_owner: owner });
        game.object_mut(spell).unwrap().optional_costs_paid.cast_origin = origin;
        let mut entry = StackEntry::new(spell, bob);
        entry.optional_costs_paid.cast_origin = origin;
        game.push_to_stack(entry);
        ironsmith::game_loop::resolve_stack_entry(&mut game).unwrap();
        let elf = game.find_object_by_stable_id(stable).unwrap();
        assert_eq!(game.object(elf).unwrap().zone, Zone::Battlefield);
        assert_eq!(game.counter_count(elf, CounterType::PlusOnePlusOne), expected, "{owner:?} / {from:?}");
    }
}

#[test]
fn drannith_magistrate_checks_the_original_hand_before_allowing_a_cast_copy() {
    use ironsmith::decision::SelectFirstDecisionMaker;
    use ironsmith::effects::{CastTaggedEffect, EffectContext, execute_effect};
    use ironsmith::{Effect, GameState, PlayerFilter, PlayerId, Zone};

    let alice = PlayerId(0);
    let bob = PlayerId(1);
    let magistrate = compile_to_runtime_definition(
        "Drannith Magistrate",
        "Mana cost: {1}{W}\nType: Creature — Human Wizard\nPower/Toughness: 1/3\nYour opponents can't cast spells from anywhere other than their hands.",
        false,
    ).unwrap();
    let spell = compile_to_runtime_definition(
        "Twinned Vision",
        "Mana cost: {1}{U/R}\nType: Instant\nDraw a card. If this spell wasn't cast from your hand, draw two cards instead.",
        false,
    ).unwrap();

    for hand in [alice, bob] {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let source = game.create_object_from_definition(&magistrate, bob, Zone::Battlefield);
        let card = game.create_object_from_definition(&spell, hand, Zone::Hand);
        let original = ironsmith::snapshot::ObjectSnapshot::from_object_id(&game, card).unwrap();
        let mut choices = SelectFirstDecisionMaker;
        let mut context = EffectContext::new(source, alice, &mut choices);
        context.set_tagged_objects("original", vec![original]);
        let cast = CastTaggedEffect::new("original", PlayerFilter::You)
            .as_copy()
            .without_paying_mana_cost();
        execute_effect(&mut game, &Effect::new(cast), &mut context).unwrap();
        assert_eq!(game.stack.len(), usize::from(hand == alice), "hand of {hand:?}");
        assert_eq!(game.player(hand).unwrap().hand.as_slice(), &[card]);
    }
}
