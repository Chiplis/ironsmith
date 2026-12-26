//! Recipient-local turn prevention budgets are distinct from per-event absorb.
use ironsmith::{CardDefinition,Effect,GameState,ObjectId,PlayerId,Zone,Value};
use ironsmith::effects::{execute_effect,EffectContext,DealDamageEffect,DealDamageBySourcesEffect};
use ironsmith::target::ChooseSpec;
use ironsmith::decision::{DecisionMaker,SelectFirstDecisionMaker};
use ironsmith_compiled_artifact::CompiledCardArtifact;
const A:PlayerId=PlayerId(0);const B:PlayerId=PlayerId(1);
fn definitions(all_but:bool)->[CardDefinition;2]{
 let prefix=if all_but{"all but the first"}else{"the first"};let text=format!("Type: Creature\nPower/Toughness: 2/20\nPrevent {prefix} 1 damage that would be dealt to this creature each turn.");
 let (result,loss)=ironsmith_compiler::parse_loss::capture(||ironsmith_compiler::word_claims::with_enforcement_options(true,true,||ironsmith_compiler_runtime::compile_to_artifact("Selo",text,false)));
 assert!(!loss.is_lossy(),"{}",loss.reasons_text());let (artifact,direct)=result.unwrap();let decoded=CompiledCardArtifact::from_json(&artifact.to_json().unwrap()).unwrap();assert_eq!(decoded,artifact);[direct,ironsmith_runtime_catalog::artifact_materializer::materialize_artifact(&decoded).unwrap()]
}
fn setup(definition:&CardDefinition)->(GameState,ObjectId,ObjectId,ObjectId){let mut game=GameState::new(vec!["A".into(),"B".into()],20);let protected=game.create_object_from_definition(definition,A,Zone::Battlefield);let body=ironsmith_compiler_runtime::compile_to_runtime_definition("Damage witness","Type: Creature\nPower/Toughness: 3/20",false).unwrap();let x=game.create_object_from_definition(&body,B,Zone::Battlefield);let y=game.create_object_from_definition(&body,B,Zone::Battlefield);(game,protected,x,y)}
fn hit(game:&mut GameState,target:ObjectId,source:ObjectId,unpreventable:bool,dm:&mut dyn DecisionMaker){let effect=Effect::new(DealDamageEffect::new(3,ChooseSpec::SpecificObject(target)).with_unpreventable(unpreventable));execute_effect(game,&effect,&mut EffectContext::new_default(source,B).with_decision_maker(dm)).unwrap();}
struct ExternalFirst;
impl DecisionMaker for ExternalFirst{fn decide_options(&mut self,_:&GameState,ctx:&ironsmith::decisions::context::SelectOptionsContext)->Vec<usize>{ctx.options.iter().find(|o|o.legal&&o.description.contains("External prevention witness")).or_else(||ctx.options.iter().find(|o|o.legal)).map(|o|vec![o.index]).unwrap_or_default()}}
#[path="custom_final_next_wave_support.rs"] mod level_source_support;
#[test]
fn named_source_trigger_in_level_band_keeps_the_enclosing_source_and_range() {
 for name in ["Level-band witness", "Another named permanent"] {
  let input=serde_json::json!({"name":name,"executable_text":format!("Type: Creature\nPower/Toughness: 2/2\nLEVEL 3+\nWhenever {name} deals combat damage to a player, draw a card.\n7/7")});
  for definition in level_source_support::definitions(&input).unwrap() {
   for level in [0,2,3,4] {
    let mut game=GameState::new(vec!["A".into(),"B".into()],20);let a=PlayerId(0);
    let source=game.create_object_from_definition(&definition,a,Zone::Battlefield);
    if level>0{game.add_counters(source,ironsmith::CounterType::Level,level).unwrap();}
    let triggers=game.current_abilities(source).unwrap().iter().filter(|ability|matches!(&ability.kind,ironsmith::AbilityKind::Triggered(_))).count();
    assert_eq!(triggers,usize::from(level>=3),"{name}: level {level}");
    assert_eq!(game.calculated_power(source),Some(if level>=3{7}else{2}));
   }
  }
 }
}
