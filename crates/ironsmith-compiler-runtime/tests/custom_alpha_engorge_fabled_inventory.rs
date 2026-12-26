//! Complete physical inventory, independent source routes, and actual entry cases.
//! New inputs must be materialized by the parent before this target is executed.
#[path = "custom_final_next_wave_support.rs"]
mod source;
use ironsmith::{CardDefinition, GameState, ObjectId, PlayerId, Zone};
use ironsmith::decision::{DecisionMaker, SelectFirstDecisionMaker};
use serde_json::Value;
const A: PlayerId = PlayerId(0);
fn fixture() -> Value {
    serde_json::from_str(include_str!("../../../fixtures/custom_mechanics/msem-alpha-engorge-fabled-complete-inventory.json")).unwrap()
}
fn physical(key: &str) -> Value {
    fixture()["mechanics"].as_array().unwrap().iter()
        .flat_map(|row| row["representative_cards"].as_array().unwrap())
        .find(|card| card["source_card_key"] == key).unwrap().clone()
}
fn definitions(key: &str) -> [CardDefinition; 2] {
    let mut faces = source::linked_definitions(&physical(key))
        .unwrap_or_else(|error| panic!("{key}: {error}"));
    assert_eq!(faces.len(), 1);
    faces.remove(0)
}
fn enter(game: &mut GameState, id: ObjectId, dm: &mut dyn DecisionMaker) -> ObjectId {
    let receipt=game.move_object_with_etb_processing_with_dm(id,Zone::Battlefield,dm).unwrap();
    assert!(!receipt.pending);receipt.original.into_result().unwrap().new_id
}

fn wire(definition: CardDefinition) -> Result<Value, String> {
    let definition=ironsmith_runtime_catalog::artifact_materializer::encode_runtime_definition(definition)
        .map_err(|error|format!("complete runtime encoding: {error:?}"))?;
    serde_json::to_value(definition).map_err(|error|error.to_string())
}
#[test]
fn actual_meadow_macaque_choice_adds_status_only_when_accepted_and_counter_removal_keeps_it() {
    struct Choice(bool);
    impl DecisionMaker for Choice {
        fn decide_boolean(&mut self, _: &GameState, _: &ironsmith::decisions::context::BooleanContext) -> bool { self.0 }
    }
    for definition in definitions("Meadow Macaque_GNJ") {
        for accepted in [false, true] {
            let mut game = GameState::new(vec!["A".into(), "B".into()], 20);
            let id = game.create_object_from_definition(&definition, A, Zone::Hand);
            let entered = enter(&mut game, id, &mut Choice(accepted));
            assert_eq!(game.has_custom_status(entered, "alpha"), accepted);
            assert_eq!(game.object(entered).unwrap().counters.get(&ironsmith::object::CounterType::PlusOnePlusOne).copied().unwrap_or(0), u32::from(accepted));
            game.object_mut(entered).unwrap().remove_counters(ironsmith::object::CounterType::PlusOnePlusOne, 1);
            assert_eq!(game.has_custom_status(entered, "alpha"), accepted);
        }
    }
}
fn setup() -> GameState {
    let mut game=GameState::new(vec!["A".into(),"B".into()],20);game.turn.active_player=A;
    game.turn.priority_player=Some(A);game.turn.phase=ironsmith::Phase::FirstMain;game.turn.step=None;game
}
fn ordinary(name:&str,text:&str)->CardDefinition {
    ironsmith_compiler_runtime::compile_to_runtime_definition(name,text,false).unwrap()
}
fn settle(game:&mut GameState,dm:&mut dyn DecisionMaker) {
    let mut queue=ironsmith::triggers::TriggerQueue::new();
    for _ in 0..64 {
        ironsmith::game_loop::drain_pending_trigger_events_with_dm(game,&mut queue,dm).unwrap();
        ironsmith::game_loop::put_triggers_on_stack_with_dm(game,&mut queue,dm).unwrap();
        if game.stack.is_empty(){return;}
        ironsmith::game_loop::resolve_stack_entry_with(game,dm).unwrap().expect_complete();
    }
    panic!("source scenario did not settle");
}
fn announce(game:&mut GameState,action:ironsmith::decision::LegalAction,dm:&mut impl DecisionMaker) {
    use ironsmith::game_loop::{PriorityLoopState,PriorityResponse,apply_priority_response_with_dm,apply_decision_context_with_dm};
    let mut queue=ironsmith::triggers::TriggerQueue::new();let mut state=PriorityLoopState::new(2);
    let mut progress=apply_priority_response_with_dm(game,&mut queue,&mut state,&PriorityResponse::PriorityAction(action),dm).unwrap();
    for _ in 0..64 {
        if !state.has_pending_action(){return;}
        let ironsmith::GameProgress::NeedsDecisionCtx(ctx)=progress else{panic!("{progress:?}")};
        progress=apply_decision_context_with_dm(game,&mut queue,&mut state,&ctx,dm).unwrap();
    }
    panic!("source announcement did not finish");
}
fn cast_action(game:&GameState,id:ObjectId,alternative:bool)->Option<ironsmith::decision::LegalAction> {
    ironsmith::decision::compute_legal_actions(game,A).unwrap().into_iter().find(|action|matches!(action,
        ironsmith::decision::LegalAction::CastSpell{spell_id,casting_method,..} if *spell_id==id
            && matches!(casting_method,ironsmith::alternative_cast::CastingMethod::Alternative(_))==alternative))
}
#[test]
fn xiejuan_status_transition_observes_actual_entry_choice_and_other_creatures() {
    struct Choice(bool);impl DecisionMaker for Choice {
        fn decide_boolean(&mut self,_:&GameState,_:&ironsmith::decisions::context::BooleanContext)->bool{self.0}
    }
    for definition in definitions("Xiejuan, the Regal Beast_GNJ") {for accepted in [false,true] {
        let mut game=setup();let creature=ordinary("Independent companion","Type: Creature\nPower/Toughness: 1/1");
        for _ in 0..2{game.create_object_from_definition(&creature,A,Zone::Battlefield);}
        let land=ordinary("Independent library card","Type: Basic Land — Forest");
        for _ in 0..4{game.create_object_from_definition(&land,A,Zone::Library);}
        let source=game.create_object_from_definition(&definition,A,Zone::Hand);let entered=enter(&mut game,source,&mut Choice(accepted));
        settle(&mut game,&mut Choice(accepted));
        assert_eq!(game.has_custom_status(entered,"alpha"),accepted);
        assert_eq!(game.player(A).unwrap().hand.len(),if accepted{2}else{0},"entry status event must use the actual resulting source and exclude itself from other creatures");
    }}
}
