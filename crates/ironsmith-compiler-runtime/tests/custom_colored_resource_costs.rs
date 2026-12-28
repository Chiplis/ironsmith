//! Generic matching constraint composes with ordinary tap/exile payment owners.
use ironsmith::{Effect,GameState,PlayerId,Zone};
use ironsmith::decision::SelectFirstDecisionMaker;
use ironsmith::costs::{Cost,CostContext};
use ironsmith::target::{ObjectFilter,ChooseSpec,PlayerFilter};
const A:PlayerId=PlayerId(0);const B:PlayerId=PlayerId(1);
fn body(mana:&str)->ironsmith::CardDefinition{ironsmith_compiler_runtime::compile_to_runtime_definition("Contribution",&format!("Mana cost: {mana}\nType: Creature\nPower/Toughness: 2/2"),false).unwrap()}
fn contribution_cost(count:usize)->Cost{
 let mut filter=ObjectFilter::default();filter.any_of=vec![ObjectFilter::creature().you_control().untapped().in_zone(Zone::Battlefield),ObjectFilter::default().owned_by(PlayerFilter::You).in_zone(Zone::Graveyard)];
 let tag:ironsmith::tag::TagKey="contribution".into();
 let choose=ironsmith::effects::ChooseObjectsEffect::new(filter,ironsmith::ChoiceCount::exactly(count),PlayerFilter::You,tag.clone()).with_aggregate_constraint(ironsmith::effect::ChoiceAggregateConstraint{metric:ironsmith::effect::ChoiceAggregateMetric::DistinctColorRepresentatives,minimum:Some(ironsmith::effect::Value::Fixed(count as i32)),maximum:ironsmith::effect::Value::Fixed(count as i32)});
 let selected=ObjectFilter::default().match_tagged(tag,ironsmith::filter::TaggedOpbjectRelation::IsTaggedObject);
 Cost::try_effect(Effect::new(ironsmith::effects::SequenceEffect::new(vec![Effect::new(choose),Effect::new(ironsmith::effects::TapEffect::with_spec(ChooseSpec::All(selected.clone().in_zone(Zone::Battlefield)))),Effect::new(ironsmith::effects::ExileEffect::with_spec(ChooseSpec::All(selected.in_zone(Zone::Graveyard))))]))).expect("the complete resource program must pass public cost admission")
}
#[test]
fn multicolor_matching_can_use_mixed_tap_and_exile_resources_without_reusing_any_object(){
 let mut game=GameState::new(vec!["A".into(),"B".into()],20);
 let source=game.create_object_from_definition(&body("{0}"),A,Zone::Stack);
 let dual=game.create_object_from_definition(&body("{W}{U}"),A,Zone::Battlefield);
 let white=game.create_object_from_definition(&body("{W}"),A,Zone::Battlefield);
 let red=game.create_object_from_definition(&body("{R}"),A,Zone::Graveyard);let red_stable=game.object(red).unwrap().stable_id;
 let enemy=game.create_object_from_definition(&body("{G}"),B,Zone::Battlefield);
 let tapped=game.create_object_from_definition(&body("{B}"),A,Zone::Battlefield);game.tap(tapped);
 let cost=contribution_cost(3);let mut dm=SelectFirstDecisionMaker;let mut ctx=CostContext::new(source,A,&mut dm);
 assert!(cost.can_pay(&game,&ctx).is_ok());cost.pay(&mut game,&mut ctx).unwrap();
 assert!(game.is_tapped(dual));assert!(game.is_tapped(white));assert!(!game.is_tapped(enemy));assert!(game.is_tapped(tapped));
 assert_eq!(game.object(game.find_object_by_stable_id(red_stable).unwrap()).unwrap().zone,Zone::Exile);
}
#[test]
fn colorless_or_same_color_objects_and_a_single_multicolor_object_cannot_fake_distinct_contributions(){
 for mono in [false,true]{
 let mut game=GameState::new(vec!["A".into(),"B".into()],20);let source=game.create_object_from_definition(&body("{0}"),A,Zone::Stack);
 let first=game.create_object_from_definition(&body(if mono{"{W}"}else{"{W}{U}{B}{R}{G}"}),A,Zone::Battlefield);
 let rest=(0..4).map(|_|game.create_object_from_definition(&body(if mono{"{W}"}else{"{0}"}),A,Zone::Battlefield)).collect::<Vec<_>>();
 let cost=contribution_cost(2);let mut dm=SelectFirstDecisionMaker;let mut ctx=CostContext::new(source,A,&mut dm);
 assert!(cost.can_pay(&game,&ctx).is_err());assert!(cost.pay(&mut game,&mut ctx).is_err());assert!(!game.is_tapped(first));assert!(rest.iter().all(|id|!game.is_tapped(*id)));assert!(game.exile.is_empty());
 }}
#[test]
fn representative_target_relation_rejects_noninjective_partial_and_complete_sets(){
 use ironsmith::Target;
 use ironsmith::targeting::ResolvedTargetAggregateConstraint;
 for masks in [[1,1],[31,0],[3,1]]{
  let target1=Target::Object(ironsmith::ObjectId(10));let target2=Target::Object(ironsmith::ObjectId(11));
  let constraint=ResolvedTargetAggregateConstraint{metric:ironsmith::effect::ChoiceAggregateMetric::DistinctColorRepresentatives,maximum:2,target_values:vec![(target1,masks[0]),(target2,masks[1])],one_per_card_type:None,distinct_values:None};
  assert_eq!(constraint.allows(&[target1,target2]),masks==[3,1]);assert_eq!(constraint.supports_minimum(2),masks==[3,1]);
 }
}
