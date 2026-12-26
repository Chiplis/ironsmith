//! Actor-owned choices and real-card ownership remain aligned across routes.
use ironsmith::{CardDefinition,GameState,PlayerId,Zone};
use ironsmith::effects::{EffectContext,execute_effect};
const A:PlayerId=PlayerId(0); const B:PlayerId=PlayerId(1);
fn routes(text:&str)->[CardDefinition;2] {
 let pool=[("First design","Type: Sorcery\nDraw a card."),("Second design","Type: Sorcery\nGain 2 life.")].into_iter().map(|(name,text)|ironsmith_compiler::compile_supplied_card_definition(name,text,&[],&[],&[]).unwrap()).collect();
 let (artifact,direct)=ironsmith_compiler::with_supplied_card_definitions(pool,||ironsmith_compiler::word_claims::with_enforcement_options(true,true,||ironsmith_compiler_runtime::compile_to_artifact("Actor source",text,false))).unwrap();
 [direct,ironsmith_runtime_catalog::artifact_materializer::materialize_artifact(&artifact).unwrap()]
}
#[derive(Default)]struct OwnerChoices{accept:bool,booleans:Vec<PlayerId>,modes:Vec<PlayerId>}
impl ironsmith::decision::DecisionMaker for OwnerChoices {
 fn decide_boolean(&mut self,_:&GameState,ctx:&ironsmith::decisions::context::BooleanContext)->bool{self.booleans.push(ctx.player);self.accept}
 fn decide_options(&mut self,_:&GameState,ctx:&ironsmith::decisions::context::SelectOptionsContext)->Vec<usize>{self.modes.push(ctx.player);vec![1]}
}
