//! Composed granted abilities remain one resolution-time alternative.
#[path="custom_final_next_wave_support.rs"] mod source_support;
use ironsmith::{GameState,ObjectId,PlayerId,Zone};
use ironsmith::decision::{DecisionMaker,SelectFirstDecisionMaker,compute_legal_actions,LegalAction};
const A:PlayerId=PlayerId(0);const B:PlayerId=PlayerId(1);
struct Choices {mode:usize,target:ObjectId,choices:usize,targets:usize}
impl DecisionMaker for Choices {
    fn decide_targets(&mut self,_:&GameState,_:&ironsmith::decisions::context::TargetsContext)->Vec<ironsmith::Target>{self.targets+=1;vec![ironsmith::Target::Object(self.target)]}
    fn decide_options(&mut self,game:&GameState,ctx:&ironsmith::decisions::context::SelectOptionsContext)->Vec<usize>{
        if ctx.options.len()==2 && ctx.options.iter().any(|option|option.description.to_ascii_lowercase().contains("lifelink")) {self.choices+=1;vec![self.mode]}else{SelectFirstDecisionMaker.decide_options(game,ctx)}
    }
}
