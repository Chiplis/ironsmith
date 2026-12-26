//! Battlefield merge reuses physical components while retaining owners and noncopiable state.
use ironsmith::{CardDefinition,Effect,GameState,ObjectId,PlayerId,Zone};
use ironsmith::ability::AbilityKind;
use ironsmith::decision::{DecisionMaker,SelectFirstDecisionMaker};
use ironsmith::effects::{EffectContext,execute_effect};
use ironsmith::object::{AttachmentTarget,CounterType,ObjectKind};
use ironsmith_compiled_artifact::CompiledCardArtifact;
const A:PlayerId=PlayerId(0);const B:PlayerId=PlayerId(1);
struct Choices{accept:bool,incoming_top:bool}
impl DecisionMaker for Choices{
 fn decide_boolean(&mut self,_:&GameState,_:&ironsmith::decisions::context::BooleanContext)->bool{self.accept}
 fn decide_objects(&mut self,game:&GameState,ctx:&ironsmith::decisions::context::SelectObjectsContext)->Vec<ObjectId>{SelectFirstDecisionMaker.decide_objects(game,ctx)}
 fn decide_options(&mut self,game:&GameState,ctx:&ironsmith::decisions::context::SelectOptionsContext)->Vec<usize>{if ctx.description=="Choose the order of the merged permanent"{vec![usize::from(!self.incoming_top)]}else{SelectFirstDecisionMaker.decide_options(game,ctx)}}
}
fn definitions(name:&str,text:&str)->[CardDefinition;2]{let(result,loss)=ironsmith_compiler::parse_loss::capture(||ironsmith_compiler::word_claims::with_enforcement_options(true,true,||ironsmith_compiler_runtime::compile_to_artifact(name,text,false)));assert!(!loss.is_lossy(),"{}",loss.reasons_text());let(artifact,direct)=result.unwrap();let restored=CompiledCardArtifact::from_json(&artifact.to_json().unwrap()).unwrap();assert_eq!(artifact,restored);[direct,ironsmith_runtime_catalog::artifact_materializer::materialize_artifact(&restored).unwrap()]}
fn merge_effect(definition:&CardDefinition)->ironsmith::effects::MergePermanentsEffect{definition.abilities.iter().find_map(|a|match&a.kind{AbilityKind::Activated(a)=>a.effects.all_effects().iter().find_map(|effect|effect.downcast_ref::<ironsmith::effects::MergePermanentsEffect>().cloned()),_=>None}).unwrap()}
fn merge(game:&mut GameState,prototype:&ironsmith::effects::MergePermanentsEffect,incoming:ObjectId,host:ObjectId,top:bool){let mut payload=prototype.clone();payload.host=ironsmith::target::ObjectFilter::specific(host);let mut dm=Choices{accept:true,incoming_top:top};let outcome=execute_effect(game,&Effect::new(payload),&mut EffectContext::new_default(incoming,A).with_decision_maker(&mut dm)).unwrap();assert_eq!(outcome.instruction_result().count_or_zero(),1);}
fn move_object(game:&mut GameState,id:ObjectId,zone:Zone){let result=execute_effect(game,&Effect::new(ironsmith::effects::MoveToZoneEffect::new(ironsmith::target::ChooseSpec::SpecificObject(id),zone,false)),&mut EffectContext::new_default(id,A)).unwrap();for event in result.events{game.queue_trigger_event(Default::default(),event);}}
fn flush(game:&mut GameState,dm:&mut Choices){let mut queue=ironsmith::triggers::TriggerQueue::new();ironsmith::game_loop::drain_pending_trigger_events_with_dm(game,&mut queue,dm).unwrap();ironsmith::game_loop::put_triggers_on_stack_with_dm(game,&mut queue,dm).unwrap();}
const OPERATION:&str="Mana cost: {3}{R}\nType: Creature — Human Wizard\nPower/Toughness: 4/5\nFlying\n{0}: Merge this permanent with another creature you control, choosing which is on top and moving all counters and attachments to the merged permanent.";
#[test]
fn end_of_turn_phase_deadline_does_not_follow_a_new_incarnation() {
 let mut game=GameState::new(vec!["A".into(),"B".into()],20);let body=ironsmith_compiler_runtime::compile_to_runtime_definition("Physical creature","Type: Creature\nPower/Toughness: 2/2",false).unwrap();let source=game.create_object_from_definition(&body,A,Zone::Battlefield);
 let mut phase=ironsmith::effects::PhaseOutEffect::with_spec(ironsmith::target::ChooseSpec::SpecificObject(source));phase.duration=ironsmith::effects::PhaseOutDuration::UntilEndOfTurn;execute_effect(&mut game,&Effect::new(phase),&mut EffectContext::new_default(source,A)).unwrap();
 game.phase_in(source);let hand=game.move_object(source,Zone::Hand,ironsmith::events::cause::EventCause::effect()).unwrap();let new=game.move_object(hand,Zone::Battlefield,ironsmith::events::cause::EventCause::effect()).unwrap();assert_ne!(source,new);
 execute_effect(&mut game,&Effect::new(ironsmith::effects::PhaseOutEffect::with_spec(ironsmith::target::ChooseSpec::SpecificObject(new))),&mut EffectContext::new_default(new,A)).unwrap();
 ironsmith::turn::try_execute_cleanup_step(&mut game).unwrap();assert!(game.is_phased_out(new),"the canceled old deadline cannot return a different incarnation");
 ironsmith::turn::execute_untap_step(&mut game);assert!(!game.is_phased_out(new));
}
