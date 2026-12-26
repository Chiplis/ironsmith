//! Actual Trial sources through generic announcement programs/payment receipts.
#[path="custom_final_next_wave_support.rs"] mod source_support;
use ironsmith::{CardDefinition,GameState,ObjectId,PlayerId,Zone};
use ironsmith::decision::{DecisionMaker,SelectFirstDecisionMaker,compute_legal_actions,LegalAction};
use ironsmith::game_loop::{PriorityLoopState,PriorityResponse,apply_priority_response_with_dm,apply_decision_context_with_dm};
const A:PlayerId=PlayerId(0);const B:PlayerId=PlayerId(1);const C:PlayerId=PlayerId(2);
fn definitions(id:&str)->[CardDefinition;2] {
    let fixture:serde_json::Value=serde_json::from_str(include_str!("../../../fixtures/custom_mechanics/msem-casting-middle.json")).unwrap();
    let row=fixture["mechanics"].as_array().unwrap().iter().find(|row|row["id"]==id).unwrap();let card=&row["representative_cards"][0];
    source_support::definitions(card).unwrap()
}
fn game()->GameState {
    let mut game=GameState::new(vec!["A".into(),"B".into(),"C".into()],20);
    game.turn.active_player=A;game.turn.priority_player=Some(A);game.turn.phase=ironsmith::game_state::Phase::FirstMain;
    for symbol in [ironsmith::mana::ManaSymbol::White,ironsmith::mana::ManaSymbol::Blue,ironsmith::mana::ManaSymbol::Black,ironsmith::mana::ManaSymbol::Red,ironsmith::mana::ManaSymbol::Green,ironsmith::mana::ManaSymbol::Colorless] {game.player_mut(A).unwrap().mana_pool.add(symbol,10);}
    game
}
struct Choices {pay:bool,target:Option<ObjectId>,target_seen:bool,require_targets:bool}
impl Choices {fn new(pay:bool)->Self {Self {pay,target:None,target_seen:false,require_targets:false}}}
impl DecisionMaker for Choices {
    fn decide_boolean(&mut self,_:&GameState,ctx:&ironsmith::decisions::context::BooleanContext)->bool {
        if ctx.player!=A && self.require_targets {assert!(self.target_seen,"opponent offer follows actual target announcement");}self.pay
    }
    fn decide_options(&mut self,game:&GameState,ctx:&ironsmith::decisions::context::SelectOptionsContext)->Vec<usize>{SelectFirstDecisionMaker.decide_options(game,ctx)}
    fn decide_objects(&mut self,game:&GameState,ctx:&ironsmith::decisions::context::SelectObjectsContext)->Vec<ObjectId>{SelectFirstDecisionMaker.decide_objects(game,ctx)}
    fn decide_targets(&mut self,game:&GameState,ctx:&ironsmith::decisions::context::TargetsContext)->Vec<ironsmith::Target>{self.target_seen=true;self.target.map(|target|vec![ironsmith::Target::Object(target)]).unwrap_or_else(||SelectFirstDecisionMaker.decide_targets(game,ctx))}
}
fn begin(game:&mut GameState,card:ObjectId,dm:&mut Choices)->(PriorityLoopState,ironsmith::triggers::TriggerQueue,ironsmith::GameProgress) {
    let action=compute_legal_actions(game,A).unwrap().into_iter().find(|action|matches!(action,LegalAction::CastSpell {spell_id,..} if *spell_id==card)).unwrap();
    let mut state=PriorityLoopState::new(3);let mut queue=ironsmith::triggers::TriggerQueue::new();
    let progress=apply_priority_response_with_dm(game,&mut queue,&mut state,&PriorityResponse::PriorityAction(action),dm).unwrap();(state,queue,progress)
}
fn finish(game:&mut GameState,state:&mut PriorityLoopState,queue:&mut ironsmith::triggers::TriggerQueue,mut progress:ironsmith::GameProgress,dm:&mut Choices) {
    for _ in 0..64 {if !state.has_pending_action(){return;}let ironsmith::GameProgress::NeedsDecisionCtx(ctx)=progress else{panic!("{progress:?}")};progress=apply_decision_context_with_dm(game,queue,state,&ctx,dm).unwrap();}panic!("casting did not finish");
}
fn cast(game:&mut GameState,card:ObjectId,dm:&mut Choices) {
    let (mut state,mut queue,progress)=begin(game,card,dm);finish(game,&mut state,&mut queue,progress,dm);
    // CR 603.3: abilities that triggered while the spell was cast go on the
    // stack the next time a player would receive priority.
    ironsmith::game_loop::put_triggers_on_stack_with_dm(game,&mut queue,dm).unwrap();
}
fn settle(game:&mut GameState,dm:&mut Choices) {
    let mut queue=ironsmith::triggers::TriggerQueue::new();ironsmith::game_loop::drain_pending_trigger_events_with_dm(game,&mut queue,dm).unwrap();ironsmith::game_loop::put_triggers_on_stack_with_dm(game,&mut queue,dm).unwrap();
}
fn failure_count(events:&[ironsmith::triggers::TriggerEvent])->usize {
    events.iter().filter(|event|event.downcast::<ironsmith::events::NamedActionEvent>().is_some_and(|event|event.label=="fail trial")).count()
}
fn copy_trial_spell(game:&mut GameState,spell:ObjectId,dm:&mut Choices)->ObjectId {
    let outcome=ironsmith::effects::execute_effect(game,&ironsmith::Effect::copy_spell(ironsmith::target::ChooseSpec::SpecificObject(spell)),&mut ironsmith::effects::EffectContext::new(spell,A,dm)).unwrap();
    assert_eq!(failure_count(&outcome.events),0,"copying does not repeat a failed-payment action");
    for event in outcome.events {game.queue_trigger_event(event.provenance(),event);}
    assert_eq!(failure_count(&game.take_pending_trigger_events()),0,"copying publishes no new payment outcome");
    let copy=game.stack.last().unwrap().object_id;assert_ne!(copy,spell);assert_eq!(game.object(copy).unwrap().named_payment_outcomes,game.object(spell).unwrap().named_payment_outcomes);copy
}
