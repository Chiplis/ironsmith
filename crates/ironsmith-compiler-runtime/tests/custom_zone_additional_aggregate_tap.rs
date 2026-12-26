//! Actual source graveyard permission composes normal mana and an aggregate tap price.
#[path="custom_final_next_wave_support.rs"] mod source_support;
use ironsmith::{CardDefinition,GameState,ObjectId,PlayerId,Zone};
use ironsmith::decision::{DecisionMaker,SelectFirstDecisionMaker,LegalAction,compute_legal_actions};
use ironsmith::game_loop::{PriorityLoopState,PriorityResponse,apply_priority_response_with_dm,apply_decision_context_with_dm,resolve_stack_entry_with};
use ironsmith::triggers::TriggerQueue;
const A:PlayerId=PlayerId(0);const B:PlayerId=PlayerId(1);
fn definitions()->[CardDefinition;2]{
    let fixture:serde_json::Value=serde_json::from_str(include_str!("../../../fixtures/custom_mechanics/msem-final-real-source-next-wave.json")).unwrap();
    let source=fixture["mechanics"].as_array().unwrap().iter().flat_map(|row|row["representative_cards"].as_array().unwrap()).find(|source|source["source_card_key"]=="Heir's Legacy_MC25").unwrap();
    source_support::definitions(source).unwrap()
}
fn creature(power:i32)->CardDefinition{ironsmith_compiler_runtime::compile_to_runtime_definition("Tap resource",&format!("Type: Creature\nPower/Toughness: {power}/3"),false).unwrap()}
fn game(blue:u32)->GameState{
    let mut game=GameState::new(vec!["A".into(),"B".into()],20);
    game.turn.active_player=A;game.turn.priority_player=Some(A);game.turn.phase=ironsmith::game_state::Phase::FirstMain;game.turn.step=None;
    game.player_mut(A).unwrap().mana_pool.add(ironsmith::mana::ManaSymbol::Blue,blue);
    game.player_mut(A).unwrap().mana_pool.add(ironsmith::mana::ManaSymbol::Colorless,1);game
}
struct PayAllResources;
impl DecisionMaker for PayAllResources{
    fn decide_objects(&mut self,_:&GameState,ctx:&ironsmith::decisions::context::SelectObjectsContext)->Vec<ObjectId>{ctx.candidates.iter().filter(|candidate|candidate.legal).map(|candidate|candidate.id).collect()}
}
fn cast_action(game:&GameState,id:ObjectId)->Option<LegalAction>{compute_legal_actions(game,A).unwrap().into_iter().find(|action|matches!(action,LegalAction::CastSpell{spell_id,..}if *spell_id==id))}
fn cast(game:&mut GameState,id:ObjectId){
    let action=cast_action(game,id).expect("the complete printed mana plus tap price is affordable");
    let mut state=PriorityLoopState::new(2);let mut queue=TriggerQueue::new();let mut dm=PayAllResources;
    let mut progress=apply_priority_response_with_dm(game,&mut queue,&mut state,&PriorityResponse::PriorityAction(action),&mut dm).unwrap();
    for _ in 0..64{if !state.has_pending_action(){return}let ironsmith::GameProgress::NeedsDecisionCtx(ctx)=progress else{panic!("untyped casting pause")};progress=apply_decision_context_with_dm(game,&mut queue,&mut state,&ctx,&mut dm).unwrap();}
    panic!("casting did not complete");
}
