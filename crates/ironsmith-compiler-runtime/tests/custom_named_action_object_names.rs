//! Historical object names gate global candidate spell prices, never the granting source alone.
#[path="custom_final_next_wave_support.rs"] mod support;
use ironsmith::{GameState,ObjectId,PlayerId,Zone};
use ironsmith::decision::{LegalAction,compute_legal_actions};
use ironsmith::effects::{EffectContext,execute_effect};
use ironsmith::target::{ChooseSpec,ObjectFilter,PlayerFilter};
const A:PlayerId=PlayerId(0);const B:PlayerId=PlayerId(1);
// Public frozen-condition API: the engine's filter matcher is crate-private.
fn snapshot_matches(game:&GameState,filter:&ObjectFilter,snapshot:&ironsmith::snapshot::ObjectSnapshot,source:ObjectId,you:PlayerId)->bool{
 let mut ctx=EffectContext::new_default(source,you);ctx.set_tagged_objects("test_snapshot",vec![snapshot.clone()]);
 ironsmith::condition_eval::evaluate_condition_resolution(game,&ironsmith::effect::Condition::TaggedObjectMatchedLastKnown("test_snapshot".into(),filter.clone()),&ctx).unwrap()
}
fn object_matches(game:&GameState,filter:&ObjectFilter,id:ObjectId,you:PlayerId)->bool{snapshot_matches(game,filter,&ironsmith::snapshot::ObjectSnapshot::from_object_id(game,id).unwrap(),id,you)}
fn definition(name:&str,text:&str)->ironsmith::CardDefinition{ironsmith_compiler_runtime::compile_to_runtime_definition(name,text,false).unwrap()}
fn complete(game:&mut GameState,source:ObjectId,object:ObjectId,label:&str,player:PlayerId){
 let program=ironsmith::effects::NamedActionProgramEffect{completion:ironsmith_core::effect::NamedActionProgramCompletion::ProgramCompleted,objects:Some(ChooseSpec::SpecificObject(object)),label:label.into(),player:PlayerFilter::Specific(player),effects:vec![]};
 let outcome=execute_effect(game,&ironsmith::Effect::new(program),&mut EffectContext::new_default(source,player)).unwrap();
 assert!(outcome.events.iter().any(|event|event.downcast::<ironsmith::events::NamedActionEvent>().is_some()));
 for event in outcome.events{game.queue_trigger_event(event.provenance(),event);}
}
fn can_cast(game:&GameState,id:ObjectId,player:PlayerId)->bool{compute_legal_actions(game,player).unwrap().into_iter().any(|action|matches!(action,LegalAction::CastSpell{spell_id,..}if spell_id==id))}
#[test]
fn retained_split_card_both_names_match_and_unrelated_names_do_not(){
 let mut game=GameState::new(vec!["A".into(),"B".into()],20);
 let performer=game.create_object_from_definition(&definition("Independent performer","Type: Artifact"),A,Zone::Battlefield);
 let mut split=definition("First Name","Type: Instant\nYou gain 1 life.");split.card.linked_face_layout=ironsmith::card::LinkedFaceLayout::Split;split.card.other_face_name=Some("Second Name".into());
 let object=game.create_object_from_definition(&split,A,Zone::Hand);complete(&mut game,performer,object,"inscribe example",A);
 let candidate=game.create_object_from_definition(&definition("Second Name","Type: Instant\nYou gain 1 life."),A,Zone::Hand);
 let mut filter=ObjectFilter::default();filter.shares_name_with_named_action_objects=Some(ironsmith_core::NamedActionObjectNameCondition{label:"inscribe example".into(),player:PlayerFilter::You,this_turn:true});
 assert!(object_matches(&game,&filter,candidate,A));
 let other=game.create_object_from_definition(&definition("Unrelated Name","Type: Instant\nYou gain 1 life."),A,Zone::Hand);assert!(!object_matches(&game,&filter,other,A));
}
