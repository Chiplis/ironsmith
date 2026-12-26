//! CR107.3b applies to nonzero selected zone prices as well as free ones.
#[path = "custom_final_next_wave_support.rs"] mod source;
use ironsmith::{CardDefinition,GameState,ObjectId,PlayerId,Zone};
use ironsmith::decision::{DecisionMaker,SelectFirstDecisionMaker,LegalAction,compute_legal_actions};
const A:PlayerId=PlayerId(0);
struct ChooseX(u32);
impl DecisionMaker for ChooseX {
    fn decide_number(&mut self,_:&GameState,ctx:&ironsmith::decisions::context::NumberContext)->u32 {self.0.max(ctx.min).min(ctx.max)}
    fn decide_boolean(&mut self,_:&GameState,ctx:&ironsmith::decisions::context::BooleanContext)->bool {ctx.can_accept}
    fn decide_objects(&mut self,game:&GameState,ctx:&ironsmith::decisions::context::SelectObjectsContext)->Vec<ObjectId> {SelectFirstDecisionMaker.decide_objects(game,ctx)}
    fn decide_options(&mut self,game:&GameState,ctx:&ironsmith::decisions::context::SelectOptionsContext)->Vec<usize> {SelectFirstDecisionMaker.decide_options(game,ctx)}
}
fn definitions(printed:&str,price:&str,minimum:bool)->[CardDefinition;2] {
    source::definitions(&serde_json::json!({"name":"Selected zone X witness","executable_text":format!(
        "Mana cost: {printed}\nType: Sorcery\nAs an additional cost to cast this spell, exile X cards from your graveyard.\nYou may cast this spell from your graveyard for {price} rather than pay its mana cost.\nYou draw X cards and you lose X life.{}",if minimum {"\nX can't be 0."} else {""})})).unwrap()
}
fn setup(definition:&CardDefinition)->(GameState,ObjectId,Vec<ironsmith::ids::StableId>) {
    let mut game=GameState::new(vec!["A".into(),"B".into()],20);
    game.turn.active_player=A;game.turn.priority_player=Some(A);game.turn.phase=ironsmith::Phase::FirstMain;game.turn.step=None;
    let source=game.create_object_from_definition(definition,A,Zone::Graveyard);
    let filler=ironsmith_compiler_runtime::compile_to_runtime_definition("Independent X payment control","Type: Artifact",false).unwrap();
    let materials=(0..3).map(|_| {let id=game.create_object_from_definition(&filler,A,Zone::Graveyard);game.object(id).unwrap().stable_id}).collect();
    for _ in 0..3 {game.create_object_from_definition(&filler,A,Zone::Library);}
    game.player_mut(A).unwrap().mana_pool.add(ironsmith::mana::ManaSymbol::Colorless,2);
    (game,source,materials)
}
fn announce(game:&mut GameState,source:ObjectId,dm:&mut impl DecisionMaker)->Result<ObjectId,String> {
    use ironsmith::game_loop::{PriorityLoopState,PriorityResponse,apply_priority_response_with_dm,apply_decision_context_with_dm};
    let action=compute_legal_actions(game,A).map_err(|e|format!("{e:?}"))?.into_iter().find(|action|matches!(action,LegalAction::CastSpell {spell_id,..}if *spell_id==source)).ok_or("no legal selected price")?;
    let mut state=PriorityLoopState::new(2);let mut queue=ironsmith::triggers::TriggerQueue::new();
    let mut progress=apply_priority_response_with_dm(game,&mut queue,&mut state,&PriorityResponse::PriorityAction(action),dm).map_err(|e|format!("{e:?}"))?;
    for _ in 0..64 {
        if !state.has_pending_action() {break;}
        let ironsmith::GameProgress::NeedsDecisionCtx(context)=progress else {return Err(format!("unfinished {progress:?}"));};
        progress=apply_decision_context_with_dm(game,&mut queue,&mut state,&context,dm).map_err(|e|format!("{e:?}"))?;
    }
    if state.has_pending_action() {return Err("cast did not settle".into());}
    game.stack.last().map(|entry|entry.object_id).ok_or("cast did not commit".into())
}
