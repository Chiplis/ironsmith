//! An exact copy property composes with arbitrary keyword identity, not payment.
mod custom_final_next_wave_support;
use ironsmith::{GameState,PlayerId,Zone};
use ironsmith::object::ObjectKind;
const A:PlayerId=PlayerId(0);
// Public frozen-condition API: the engine's filter matcher is crate-private.
fn snapshot_matches(game:&GameState,filter:&ironsmith::target::ObjectFilter,snapshot:&ironsmith::snapshot::ObjectSnapshot,source:ironsmith::ObjectId,you:PlayerId)->bool{
 let mut ctx=ironsmith::effects::EffectContext::new_default(source,you);ctx.set_tagged_objects("test_snapshot",vec![snapshot.clone()]);
 ironsmith::condition_eval::evaluate_condition_resolution(game,&ironsmith::effect::Condition::TaggedObjectMatchedLastKnown("test_snapshot".into(),filter.clone()),&ctx).unwrap()
}
#[test]
fn old_filter_wire_defaults_do_not_reclassify_objects_as_copies(){
 let value=serde_json::to_value(ironsmith_core::ObjectFilter::default()).unwrap();assert!(value.get("spell_copy").is_none());let decoded:ironsmith_core::ObjectFilter=serde_json::from_value(value).unwrap();assert!(!decoded.spell_copy);
}
