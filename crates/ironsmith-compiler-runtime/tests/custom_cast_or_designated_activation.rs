//! One resolution-time alternative invokes one native cast or retained activation.
#[path="custom_final_next_wave_support.rs"] mod source_routes;
#[path="cf8_p08/play.rs"] mod play;
use ironsmith::{CardDefinition,Effect,GameState,ObjectId,Zone};
use ironsmith::decision::{DecisionMaker,SelectFirstDecisionMaker};
use ironsmith::effects::{EffectContext,execute_effect};
fn definitions(name:&str,text:&str)->[CardDefinition;2]{source_routes::definitions(&serde_json::json!({"name":name,"executable_text":text})).unwrap_or_else(|error|panic!("{name}: {error}"))}
const INSTRUCTION:&str="Type: Sorcery\nYou may cast an enchantment spell from your hand without paying its mana cost or activate an activated ability with designation sample of a permanent you control without paying its costs during sample actions.";
struct Decisions{mode:usize,accept:bool,offers:Vec<String>}
impl DecisionMaker for Decisions{
 fn decide_options(&mut self,game:&GameState,ctx:&ironsmith::decisions::context::SelectOptionsContext)->Vec<usize>{
  self.offers.push(ctx.description.clone());
  if ctx.options.len()==2 && ctx.options.iter().any(|option|option.description.to_ascii_lowercase().contains("designation sample")){assert!(ctx.options.iter().any(|option|option.index==self.mode&&option.legal));vec![self.mode]}
  else{SelectFirstDecisionMaker.decide_options(game,ctx)}
 }
 fn decide_boolean(&mut self,_:&GameState,_:&ironsmith::decisions::context::BooleanContext)->bool{self.accept}
 fn decide_objects(&mut self,game:&GameState,ctx:&ironsmith::decisions::context::SelectObjectsContext)->Vec<ObjectId>{SelectFirstDecisionMaker.decide_objects(game,ctx)}
 fn decide_targets(&mut self,game:&GameState,ctx:&ironsmith::decisions::context::TargetsContext)->Vec<ironsmith::Target>{SelectFirstDecisionMaker.decide_targets(game,ctx)}
}
