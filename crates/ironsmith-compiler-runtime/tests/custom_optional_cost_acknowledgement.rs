//! A paid total has its own acknowledgement, independent of empty physical leaves.
#[path="custom_final_next_wave_support.rs"] mod source_support;
use ironsmith::{Effect,GameState,PlayerId,Zone};
use ironsmith::effects::{EffectExecutor,MayEffect};
use ironsmith::effect::EffectPredicateRuntimeExt;
use ironsmith::decision::{DecisionMaker,SelectFirstDecisionMaker};
const A:PlayerId=PlayerId(0);
// SelectFirst deliberately selects a nonempty legal maximum. This test's zero
// payment scenario instead explicitly accepts while choosing zero resources.
struct PaymentChoices { choose_empty:bool }
impl DecisionMaker for PaymentChoices {
 fn decide_boolean(&mut self,g:&GameState,c:&ironsmith::decisions::context::BooleanContext)->bool {SelectFirstDecisionMaker.decide_boolean(g,c)}
 fn decide_options(&mut self,g:&GameState,c:&ironsmith::decisions::context::SelectOptionsContext)->Vec<usize>{SelectFirstDecisionMaker.decide_options(g,c)}
 fn decide_number(&mut self,g:&GameState,c:&ironsmith::decisions::context::NumberContext)->u32{SelectFirstDecisionMaker.decide_number(g,c)}
 fn decide_objects(&mut self,g:&GameState,c:&ironsmith::decisions::context::SelectObjectsContext)->Vec<ironsmith::ObjectId>{
  if self.choose_empty && c.min==0 {Vec::new()} else {SelectFirstDecisionMaker.decide_objects(g,c)}
 }
}

fn creature(mana:&str)->ironsmith::CardDefinition{
    ironsmith_compiler_runtime::compile_to_runtime_definition("Resource",&format!("Mana cost: {mana}\nType: Creature\nPower/Toughness: 2/2"),false).unwrap()
}
fn optional_owner(effect:&Effect)->MayEffect{
    let mut effect=effect;
    while let Some(child)=effect.transparent_child_effect(){effect=child;}
    effect.downcast_ref::<MayEffect>().expect("source compiles a typed optional cost owner").clone()
}
