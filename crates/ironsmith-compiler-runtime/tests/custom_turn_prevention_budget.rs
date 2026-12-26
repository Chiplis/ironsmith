//! Recipient-local turn prevention budgets are distinct from per-event absorb.
use ironsmith::{CardDefinition,Effect,GameState,ObjectId,PlayerId,Zone,Value};
use ironsmith::effects::{execute_effect,EffectContext,DealDamageEffect,DealDamageBySourcesEffect};
use ironsmith::target::ChooseSpec;
use ironsmith::decision::{DecisionMaker,SelectFirstDecisionMaker};
use ironsmith_compiled_artifact::CompiledCardArtifact;
const A:PlayerId=PlayerId(0);const B:PlayerId=PlayerId(1);
fn definitions(all_but:bool)->[CardDefinition;2]{
 let prefix=if all_but{"all but the first"}else{"the first"};let text=format!("Type: Creature\nPower/Toughness: 2/20\nPrevent {prefix} 1 damage that would be dealt to this creature each turn.");
 let (result,loss)=ironsmith_compiler::parse_loss::capture(||ironsmith_compiler::word_claims::with_enforcement_options(true,true,||ironsmith_compiler_runtime::compile_to_artifact("Turn prevention witness",text,false)));
 assert!(!loss.is_lossy(),"{}",loss.reasons_text());let (artifact,direct)=result.unwrap();let decoded=CompiledCardArtifact::from_json(&artifact.to_json().unwrap()).unwrap();assert_eq!(decoded,artifact);[direct,ironsmith_runtime_catalog::artifact_materializer::materialize_artifact(&decoded).unwrap()]
}
fn setup(definition:&CardDefinition)->(GameState,ObjectId,ObjectId,ObjectId){let mut game=GameState::new(vec!["A".into(),"B".into()],20);let protected=game.create_object_from_definition(definition,A,Zone::Battlefield);let body=ironsmith_compiler_runtime::compile_to_runtime_definition("Damage witness","Type: Creature\nPower/Toughness: 3/20",false).unwrap();let x=game.create_object_from_definition(&body,B,Zone::Battlefield);let y=game.create_object_from_definition(&body,B,Zone::Battlefield);(game,protected,x,y)}
fn hit(game:&mut GameState,target:ObjectId,source:ObjectId,unpreventable:bool,dm:&mut dyn DecisionMaker){let effect=Effect::new(DealDamageEffect::new(3,ChooseSpec::SpecificObject(target)).with_unpreventable(unpreventable));execute_effect(game,&effect,&mut EffectContext::new_default(source,B).with_decision_maker(dm)).unwrap();}
struct ExternalFirst;
impl DecisionMaker for ExternalFirst{fn decide_options(&mut self,_:&GameState,ctx:&ironsmith::decisions::context::SelectOptionsContext)->Vec<usize>{ctx.options.iter().find(|o|o.legal&&o.description.contains("External prevention witness")).or_else(||ctx.options.iter().find(|o|o.legal)).map(|o|vec![o.index]).unwrap_or_default()}}
