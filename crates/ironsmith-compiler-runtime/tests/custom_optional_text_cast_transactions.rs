//! Public announcement/payment/target/copy transactions; deliberately unrun by worker.
use ironsmith::{GameState,GameProgress,PlayerId,ObjectId,Target,Zone};
use ironsmith::cards::CardDefinition;
use ironsmith::decision::{DecisionMaker,LegalAction,SelectFirstDecisionMaker,compute_legal_actions};
use ironsmith::decisions::context::{SelectOptionsContext,TargetsContext,ManaPaymentContext};
use ironsmith::mana_payment::ManaPaymentResponse;
use ironsmith::game_loop::{PriorityLoopState,PriorityResponse,apply_priority_response_with_dm,apply_decision_context_with_dm};
use ironsmith::game_state::Phase;
use ironsmith::mana::ManaSymbol;
use ironsmith::triggers::TriggerQueue;
use ironsmith::effects::{CopySpellEffect,EffectContext,EffectExecutor};
use ironsmith::target::ChooseSpec;
use ironsmith_compiled_artifact::CompiledCardArtifact;
const A:PlayerId=PlayerId(0); const B:PlayerId=PlayerId(1);
fn definitions()->[CardDefinition;2]{
 let text="Mana cost: {1}\nType: Instant\nAs you cast this spell, you may pay the following additional cost any number of times: {1}.\nFor each time you pay this spell's optional additional cost, remove one bracketed text fragment from it.\nDestroy target [black] creature [with flying].";
 let (artifact,direct)=ironsmith_compiler_runtime::compile_to_artifact("Subset transaction",text,false).unwrap();
 let decoded=CompiledCardArtifact::from_json(&artifact.to_json().unwrap()).unwrap();
 [direct,ironsmith_runtime_catalog::artifact_materializer::materialize_artifact(&decoded).unwrap()].map(|mut definition|{assert!(definition.attribute_custom_keyword_payment("glitch"));definition})
}
fn game()->GameState{
 let mut game=GameState::new(vec!["A".into(),"B".into()],20);game.turn.active_player=A;game.turn.priority_player=Some(A);game.turn.phase=Phase::FirstMain;game.turn.step=None;
 game.player_mut(A).unwrap().mana_pool.add(ManaSymbol::Colorless,30);game
}
fn targets(game:&mut GameState)->[ObjectId;4]{
 [("{B}",true),("{W}",true),("{B}",false),("{W}",false)].map(|(mana,flying)|{
  let text=format!("Mana cost: {mana}\nType: Creature — Bird\nPower/Toughness: 2/2{}",if flying{"\nFlying"}else{""});
  let definition=ironsmith_compiler_runtime::compile_to_runtime_definition("Victim",&text,false).unwrap();
  game.create_object_from_definition(&definition,B,Zone::Battlefield)
 })
}
struct Choices{payments:usize,fragments:Vec<usize>,legal:Vec<Target>,optional_seen:bool,fragment_seen:bool,target_seen:bool,cancel_mana:bool,cancel_seen:bool,mixed_branches:bool}
impl DecisionMaker for Choices{
 fn decide_options(&mut self,game:&GameState,ctx:&SelectOptionsContext)->Vec<usize>{
  if ctx.description.starts_with("Choose optional costs"){
   self.optional_seen=true;
   if self.mixed_branches{assert_eq!(ctx.options.len(),2);assert!(ctx.options.iter().all(|option|option.legal&&option.repeatable));return vec![ctx.options[0].index,ctx.options[1].index]}
   let option=ctx.options.iter().find(|option|option.legal).unwrap();assert!(option.repeatable);
   return vec![option.index;self.payments];
  }
  if ctx.description=="Choose bracketed text fragments to remove"{self.fragment_seen=true;assert_eq!(ctx.min,self.fragments.len());assert_eq!(ctx.max,self.fragments.len());return self.fragments.clone()}
  SelectFirstDecisionMaker.decide_options(game,ctx)
 }
 fn decide_targets(&mut self,game:&GameState,ctx:&TargetsContext)->Vec<Target>{
  if self.mixed_branches{
   let source=game.object(ctx.source).unwrap();assert!(source.optional_costs_before_payment_alternatives.is_some());assert!(source.optional_costs[0].cost.as_one_of().is_some());
   let captured=ironsmith::snapshot::ObjectSnapshot::from_object(source,game);
   assert!(captured.copiable_values.optional_costs[0].cost.as_one_of().is_none(),"pre-payment targeting snapshots retain authored copiable costs");
   assert!(source.to_card_definition().optional_costs[0].cost.as_one_of().is_none());
  }
  self.target_seen=true;assert_eq!(ctx.requirements.len(),1);
  let actual=&ctx.requirements[0].legal_targets;assert_eq!(actual.len(),self.legal.len());for target in &self.legal{assert!(actual.contains(target),"exact selected subset must govern target declaration")}
  vec![self.legal[0]]
 }
 fn decide_mana_payment(&mut self,game:&GameState,ctx:&ManaPaymentContext)->ManaPaymentResponse{
  if self.cancel_mana{self.cancel_seen=true;return ManaPaymentResponse::Cancel}SelectFirstDecisionMaker.decide_mana_payment(game,ctx)
 }
}
fn announce(game:&mut GameState,spell:ObjectId,choices:&mut Choices){
 let action=compute_legal_actions(game,A).unwrap().into_iter().find(|action|matches!(action,LegalAction::CastSpell{spell_id,..}if *spell_id==spell)).expect("some funded optional subset makes this cast legal");
 let mut queue=TriggerQueue::new();let mut state=PriorityLoopState::new(2);
 let mut progress=apply_priority_response_with_dm(game,&mut queue,&mut state,&PriorityResponse::PriorityAction(action),choices).unwrap();
 for _ in 0..64{
  if !state.has_pending_action(){return}
  let GameProgress::NeedsDecisionCtx(ctx)=progress else{panic!("unfinished transaction: {progress:?}")};
  // Resuming from cloned public state must retain pending subset announcements.
  *game=game.clone();state=state.clone();
  progress=apply_decision_context_with_dm(game,&mut queue,&mut state,&ctx,choices).unwrap();
 }panic!("transaction did not complete")
}
fn choices(payments:usize,fragments:Vec<usize>,legal:Vec<Target>)->Choices{Choices{payments,fragments,legal,optional_seen:false,fragment_seen:false,target_seen:false,cancel_mana:false,cancel_seen:false,mixed_branches:false}}
