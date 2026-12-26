//! Spirited invokes a current activated occurrence through the real activation
//! pipeline, with its complete cost waived and its restrictions retained.
use ironsmith::decision::{DecisionMaker, SelectFirstDecisionMaker};
use ironsmith::effects::{EffectContext, execute_effect};
use ironsmith::object::CounterType;
use ironsmith::target::ChooseSpec;
use ironsmith::{CardDefinition, Effect, GameState, ObjectId, PlayerId, Zone};
const A: PlayerId = PlayerId(0);
const SPIRITED: &str = "When this permanent enters, you may activate one of its activated abilities without paying that ability's cost.";
#[path="custom_final_next_wave_support.rs"] mod source_routes;
fn routes(text: &str) -> [CardDefinition; 2] {
    source_routes::definitions(&serde_json::json!({"name":"Spirited source","executable_text":text})).unwrap()
}
struct Choices {
    yes: bool,
}
impl DecisionMaker for Choices {
    fn decide_targets(&mut self,game:&GameState,ctx:&ironsmith::decisions::context::TargetsContext)->Vec<ironsmith::Target>{
        SelectFirstDecisionMaker.decide_targets(game,ctx)
    }
    fn decide_boolean(
        &mut self,
        _: &GameState,
        _: &ironsmith::decisions::context::BooleanContext,
    ) -> bool {
        self.yes
    }
}
fn drain(game: &mut GameState, dm: &mut impl DecisionMaker) {
    let mut queue = ironsmith::triggers::TriggerQueue::new();
    ironsmith::game_loop::drain_pending_trigger_events_with_dm(game, &mut queue, dm).unwrap();
    ironsmith::game_loop::put_triggers_on_stack_with_dm(game, &mut queue, dm).unwrap();
}
fn enter(
    game: &mut GameState,
    definition: &CardDefinition,
    dm: &mut impl DecisionMaker,
) -> ObjectId {
    let hand = game.create_object_from_definition(definition, A, Zone::Hand);
    let stable = game.object(hand).unwrap().stable_id;
    execute_effect(
        game,
        &Effect::new(ironsmith::effects::MoveToZoneEffect::new(
            ChooseSpec::SpecificObject(hand),
            Zone::Battlefield,
            false,
        )),
        &mut EffectContext::new_default(hand, A).with_decision_maker(dm),
    )
    .unwrap();
    let source = game.find_object_by_stable_id(stable).unwrap();
    drain(game, dm);
    assert_eq!(game.stack.len(), 1);
    source
}
fn finish(game: &mut GameState, dm: &mut impl DecisionMaker) {
    while !game.stack.is_empty() {
        ironsmith::game_loop::resolve_stack_entry_with(game, dm).unwrap().expect_complete();
        drain(game, dm);
    }
}
#[test]
fn chosen_type_does_not_reuse_an_obsolete_domain_across_an_optional_choice() {
    let prefix = "Type: Instant\nChoose artifact or enchantment. You may choose a creature type. ";
    let ambiguous = format!("{prefix}Target nonland permanent becomes the chosen type in addition to its other types until end of turn.");
    assert!(ironsmith_compiler_runtime::compile_to_runtime_definition("Ambiguous choice", &ambiguous, false).is_err());
    let explicit = format!("{prefix}Target creature becomes the chosen creature type in addition to its other types until end of turn.");
    source_routes::definitions(&serde_json::json!({"name":"Explicit domain","executable_text":explicit})).unwrap();
}

#[test]
fn explicit_chosen_card_type_text_retains_its_typed_domain_on_both_routes() {
    let text = "Type: Instant\nChoose artifact or enchantment. Target nonland permanent becomes the chosen card type in addition to its other types until end of turn.";
    for definition in source_routes::definitions(&serde_json::json!({"name":"Explicit card domain","executable_text":text})).unwrap() {
        fn has_card_domain(effect: &Effect) -> bool {
            if let Some(change) = effect.downcast_ref::<ironsmith::effects::BecomeCreatureTypeChoiceEffect>() {
                return change.use_source_chosen_type && change.use_source_chosen_card_type;
            }
            let mut found = false;
            effect.visit_child_effects(&mut |child| found |= has_card_domain(child));
            found
        }
        assert!(definition.spell_effect.as_ref().unwrap().all_effects_owned().iter().any(has_card_domain));
    }
}
