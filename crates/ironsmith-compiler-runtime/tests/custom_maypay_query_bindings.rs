//! Optional full-payment query uses the same bindings as public activation prices.
use ironsmith::{GameState,Zone,PlayerId,Effect};
use ironsmith::costs::{Cost,CostContext};
use ironsmith::effects::MayEffect;
fn optional(effect:&Effect)->Option<MayEffect>{
 if let Some(may)=effect.downcast_ref::<MayEffect>(){if may.pay_as_cost{return Some(may.clone());}}
 let mut found=None;
 effect.0.visit_child_effects(&mut |child|{if found.is_none(){found=optional(child);}});
 found
}
