//! Event-time hand reveal rights, followed by a separately resolving cast offer.
use ironsmith::{CardDefinition,GameState,ObjectId,PlayerId,Zone};
use ironsmith::decision::{DecisionMaker,SelectFirstDecisionMaker,compute_legal_actions,LegalAction};
use ironsmith::effects::{execute_effect,EffectContext};
const A:PlayerId=PlayerId(0);const B:PlayerId=PlayerId(1);
fn definitions(event:&str,price:&str)->[CardDefinition;2] {
    let text=format!("Mana cost: {{4}}{{U}}\nType: Sorcery\nYou may reveal this card from your hand as {event}. When you reveal this card this way, you may cast it by {price} rather than its mana cost.\nYou gain 2 life.");
    text_definitions("Event price",&text)
}
fn creature(game:&mut GameState,owner:PlayerId)->ObjectId {
    let definition=ironsmith_compiler_runtime::compile_to_runtime_definition("Independent creature","Type: Creature\nPower/Toughness: 2/2",false).unwrap();
    game.create_object_from_definition(&definition,owner,Zone::Battlefield)
}
fn game()->GameState {
    let mut game=GameState::new(vec!["A".into(),"B".into()],20);
    game.turn.active_player=B;game.turn.priority_player=Some(A);game.turn.phase=ironsmith::game_state::Phase::Combat;game.turn.step=Some(ironsmith::game_state::Step::DeclareBlockers);game
}
struct Choices(bool);
impl DecisionMaker for Choices {
    fn decide_boolean(&mut self,_:&GameState,_:&ironsmith::decisions::context::BooleanContext)->bool{self.0}
    fn decide_objects(&mut self,game:&GameState,ctx:&ironsmith::decisions::context::SelectObjectsContext)->Vec<ObjectId>{SelectFirstDecisionMaker.decide_objects(game,ctx)}
    fn decide_targets(&mut self,game:&GameState,ctx:&ironsmith::decisions::context::TargetsContext)->Vec<ironsmith::Target>{SelectFirstDecisionMaker.decide_targets(game,ctx)}
}
fn collect(game:&mut GameState,dm:&mut impl DecisionMaker) {
    let mut queue=ironsmith::triggers::TriggerQueue::new();
    ironsmith::game_loop::drain_pending_trigger_events_with_dm(game,&mut queue,dm).unwrap();
    ironsmith::game_loop::put_triggers_on_stack_with_dm(game,&mut queue,dm).unwrap();
}
fn block(game:&mut GameState,owner:PlayerId) {
    let blocker=creature(game,owner);let attacker=creature(game,if owner==A{B}else{A});
    let event=ironsmith::events::CreatureBlockedEvent::with_snapshots(blocker,attacker,ironsmith::snapshot::ObjectSnapshot::from_object_id(game,blocker).unwrap(),ironsmith::snapshot::ObjectSnapshot::from_object_id(game,attacker).unwrap());
    game.queue_trigger_event(Default::default(),ironsmith::triggers::TriggerEvent::new_with_provenance(event,Default::default()));
}
struct PrivateOpening {pause:bool,pending:bool,requested:Vec<Vec<ObjectId>>}
impl DecisionMaker for PrivateOpening {
    fn decide_boolean(&mut self,_:&GameState,_:&ironsmith::decisions::context::BooleanContext)->bool {true}
    fn decide_objects(&mut self,game:&GameState,ctx:&ironsmith::decisions::context::SelectObjectsContext)->Vec<ObjectId> {
        if ctx.reveal_policy==ironsmith::decisions::context::SelectionRevealPolicy::Public && ctx.player==A {
            let chosen=ctx.candidates.iter().map(|candidate|candidate.id).collect::<Vec<_>>();self.requested.push(chosen.clone());self.pending=self.pause;chosen
        } else {SelectFirstDecisionMaker.decide_objects(game,ctx)}
    }
    fn decide_targets(&mut self,game:&GameState,ctx:&ironsmith::decisions::context::TargetsContext)->Vec<ironsmith::Target>{SelectFirstDecisionMaker.decide_targets(game,ctx)}
    fn awaiting_choice(&self)->bool {self.pending}
}
#[path="custom_final_next_wave_support.rs"] mod source_support;
fn text_definitions(name:&str,text:&str)->[CardDefinition;2] {
    source_support::definitions(&serde_json::json!({"name":name,"executable_text":text,"custom_keyword_identities":[],"custom_keyword_payments":[]})).unwrap()
}
fn source_definitions(name:&str)->[CardDefinition;2] {
    let fixture:serde_json::Value=serde_json::from_str(include_str!("../../../fixtures/custom_mechanics/msem-casting-middle.json")).unwrap();
    let card=fixture["mechanics"].as_array().unwrap().iter().flat_map(|row|row["representative_cards"].as_array().unwrap()).find(|card|card["name"]==name).unwrap();source_support::definitions(card).unwrap()
}
fn cast_normal(game:&mut GameState,card:ObjectId,dm:&mut Choices) {
    let action=compute_legal_actions(game,A).unwrap().into_iter().find(|action|matches!(action,LegalAction::CastSpell {spell_id,casting_method:ironsmith::alternative_cast::CastingMethod::Normal,..} if *spell_id==card)).unwrap();
    let mut state=ironsmith::game_loop::PriorityLoopState::new(2);let mut queue=ironsmith::triggers::TriggerQueue::new();
    let mut progress=ironsmith::game_loop::apply_priority_response_with_dm(game,&mut queue,&mut state,&ironsmith::game_loop::PriorityResponse::PriorityAction(action),dm).unwrap();
    for _ in 0..32 {if !state.has_pending_action(){break;}let ironsmith::GameProgress::NeedsDecisionCtx(ctx)=progress else{panic!("{progress:?}")};progress=ironsmith::game_loop::apply_decision_context_with_dm(game,&mut queue,&mut state,&ctx,dm).unwrap();}assert!(!state.has_pending_action());
}
