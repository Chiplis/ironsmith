//! Source-defined counter-menu failure produces its own targeted reflexive.
#[path="custom_final_next_wave_support.rs"]mod source_support;
use ironsmith::{GameState,PlayerId,Target,Zone};
use ironsmith::decision::{DecisionMaker,SelectFirstDecisionMaker,LegalAction,compute_legal_actions};
use ironsmith::object::CounterType;
use ironsmith::triggers::TriggerQueue;
const A:PlayerId=PlayerId(0);const B:PlayerId=PlayerId(1);
struct ChooseOpponent { targets:usize }
impl DecisionMaker for ChooseOpponent {
 fn decide_targets(&mut self,_:&GameState,ctx:&ironsmith::decisions::context::TargetsContext)->Vec<Target>{self.targets+=1;assert_eq!(ctx.requirements.len(),1);assert!(ctx.requirements[0].legal_targets.contains(&Target::Player(B)));vec![Target::Player(B)]}
 fn decide_options(&mut self,g:&GameState,c:&ironsmith::decisions::context::SelectOptionsContext)->Vec<usize>{SelectFirstDecisionMaker.decide_options(g,c)}
 fn decide_mana_payment(&mut self,g:&GameState,c:&ironsmith::decisions::context::ManaPaymentContext)->ironsmith::mana_payment::ManaPaymentResponse{SelectFirstDecisionMaker.decide_mana_payment(g,c)}
}
