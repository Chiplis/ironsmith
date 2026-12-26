//! Generic external triggered classes use choices of occurrences and normal trigger announcements.
use ironsmith::{CardDefinition,Effect,GameState,PlayerId,Zone};
use ironsmith::decision::{DecisionMaker,SelectFirstDecisionMaker};
use ironsmith::effects::{EffectContext,execute_effect};
use ironsmith_compiled_artifact::CompiledCardArtifact;
const A:PlayerId=PlayerId(0);const B:PlayerId=PlayerId(1);
fn definitions(name:&str,text:&str)->[CardDefinition;2]{let(result,loss)=ironsmith_compiler::parse_loss::capture(||ironsmith_compiler::word_claims::with_enforcement_options(true,true,||ironsmith_compiler_runtime::compile_to_artifact(name,text,false)));assert!(!loss.is_lossy(),"{}",loss.reasons_text());let(artifact,direct)=result.unwrap();let decoded=CompiledCardArtifact::from_json(&artifact.to_json().unwrap()).unwrap();assert_eq!(artifact,decoded);let indirect=ironsmith_runtime_catalog::artifact_materializer::materialize_artifact(&decoded).unwrap();assert_eq!(ironsmith_text::compiled_text_lines(&direct),ironsmith_text::compiled_text_lines(&indirect));
 let expected=text.lines().filter(|line|line.trim_start().starts_with("Externally triggered ability named ")).count();
 if expected>0 { for definition in [&direct,&indirect] {
  let actual=definition.abilities.iter().filter(|ability|matches!(&ability.kind,ironsmith::AbilityKind::Triggered(triggered)
   if triggered.trigger.downcast_ref::<ironsmith::triggers::special::CustomTrigger>().is_some_and(|marker|marker.id.starts_with("externally-triggered:")))).count();
  assert_eq!(actual,expected,"every external header must own a retained triggered program before invocation");
  assert!(definition.spell_effect.is_none(),"an external ability body cannot escape as a spell program");
 }}
 [direct,indirect]}
fn invoke(game:&mut GameState,definition:&CardDefinition,dm:&mut dyn DecisionMaker){let source=game.create_object_from_definition(definition,A,Zone::Stack);let effects=definition.spell_effect.as_ref().unwrap().all_effects_owned();execute_effect(game,&Effect::new(ironsmith::effects::SequenceEffect::new(effects)),&mut EffectContext::new(source,A,dm)).unwrap();}
fn settle(game:&mut GameState){let mut queue=ironsmith::triggers::TriggerQueue::new();ironsmith::game_loop::drain_pending_trigger_events_with_dm(game,&mut queue,&mut SelectFirstDecisionMaker).unwrap();ironsmith::game_loop::put_triggers_on_stack_with_dm(game,&mut queue,&mut SelectFirstDecisionMaker).unwrap();while !game.stack.is_empty(){ironsmith::game_loop::resolve_stack_entry_with(game,&mut SelectFirstDecisionMaker).unwrap().expect_complete();}}
struct Decline;
impl DecisionMaker for Decline{fn decide_options(&mut self,_:&GameState,_:&ironsmith::decisions::context::SelectOptionsContext)->Vec<usize>{vec![]}}
struct ChooseAllAndDouble { accept: bool, prompts: usize }
impl DecisionMaker for ChooseAllAndDouble {
 fn decide_options(&mut self,_:&GameState,ctx:&ironsmith::decisions::context::SelectOptionsContext)->Vec<usize>{(0..ctx.max.min(ctx.options.len())).collect()}
 fn decide_boolean(&mut self,_:&GameState,_:&ironsmith::decisions::context::BooleanContext)->bool{self.prompts+=1;self.accept}
}
