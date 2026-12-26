//! Coordinated membership survives owner departure without copying onto new objects.
use ironsmith::{GameState,ObjectId,PlayerId,Zone,Effect};
use ironsmith::combat_state::{CombatState,AttackTarget};
use ironsmith::decision::AttackerDeclaration;
use ironsmith::triggers::TriggerQueue;
use ironsmith::effects::{execute_effect,EffectContext};
use ironsmith::target::ChooseSpec;
const A:PlayerId=PlayerId(0);const B:PlayerId=PlayerId(1);const C:PlayerId=PlayerId(2);
fn setup()->(GameState,[ObjectId;3]){let mut game=GameState::new(vec!["A".into(),"B".into(),"C".into()],20);game.turn.active_player=A;game.turn.phase=ironsmith::game_state::Phase::Combat;game.turn.step=Some(ironsmith::game_state::Step::DeclareAttackers);game.mark_combat_phase_started();let body=ironsmith_compiler_runtime::compile_to_runtime_definition("Group participant","Type: Creature\nPower/Toughness: 2/2",false).unwrap();let ids=std::array::from_fn(|_|{let id=game.create_object_from_definition(&body,A,Zone::Battlefield);game.remove_summoning_sickness(id);id});(game,ids)}
fn attack(game:&mut GameState,ids:&[ObjectId])->bool{let mut combat=CombatState::default();let mut queue=TriggerQueue::new();let declarations:Vec<_>=ids.iter().enumerate().map(|(i,id)|AttackerDeclaration{creature:*id,target:AttackTarget::Player(if i%2==0{B}else{C})}).collect();ironsmith::game_loop::apply_attacker_declarations(game,&mut combat,&mut queue,&declarations).is_ok()}
#[test]
fn owned_and_ownerless_groups_require_every_able_actor_without_sharing_defender(){for ownerless in [false,true]{for tapped in [false,true]{let(mut game,ids)=setup();game.link_object_group(if ownerless{None}else{Some(ids[0])},if ownerless{&ids[..]}else{&ids[1..]},true);if tapped{game.tap(ids[2]);}assert!(!attack(&mut game,&ids[..1]));let allowed=if tapped{&ids[..2]}else{&ids[..]};assert!(attack(&mut game,allowed));}}}
#[test]
fn group_survives_owner_departure_and_membership_is_exclusive(){let(mut game,ids)=setup();game.link_object_group(Some(ids[0]),&ids[1..],true);execute_effect(&mut game,&Effect::move_to_zone(ChooseSpec::SpecificObject(ids[0]),Zone::Graveyard,false),&mut EffectContext::new_default(ids[0],A)).unwrap();assert!(!attack(&mut game,&ids[1..2]));assert!(attack(&mut game,&ids[1..]));let(mut game,ids)=setup();game.link_object_group(Some(ids[0]),&ids[..],true);assert!(!game.object_group_members_owned_by(ids[0]).contains(&ids[0]));game.link_object_group(None,&[ids[1]],true);assert!(!game.object_group_members_owned_by(ids[0]).contains(&ids[1]));assert!(attack(&mut game,&[ids[1]]));}
#[test]
fn additions_redirect_into_the_owners_existing_membership_group(){let(mut game,ids)=setup();let extra=game.create_object_from_definition(&ironsmith_compiler_runtime::compile_to_runtime_definition("New participant","Type: Creature\nPower/Toughness: 1/1",false).unwrap(),A,Zone::Battlefield);game.link_object_group(Some(ids[0]),&[ids[1]],true);game.link_object_group(Some(ids[1]),&[extra],true);assert!(game.object_group_members_owned_by(ids[0]).contains(&extra));assert!(game.object_group_members_owned_by(ids[1]).is_empty());assert_eq!(game.object_group_members_with(ids[1]),game.object_group_members_with(extra));}
#[test]
fn blocking_together_allows_different_attackers_and_waives_unable_members(){for tapped in [false,true]{let(mut game,ids)=setup();game.link_object_group(Some(ids[0]),&ids[1..],true);if tapped{game.tap(ids[2]);}let body=ironsmith_compiler_runtime::compile_to_runtime_definition("Incoming attacker","Type: Creature\nPower/Toughness: 2/2",false).unwrap();let incoming:[ObjectId;2]=std::array::from_fn(|_|{let id=game.create_object_from_definition(&body,B,Zone::Battlefield);game.remove_summoning_sickness(id);id});game.turn.active_player=B;game.mark_combat_phase_started();let mut combat=CombatState::default();let mut queue=TriggerQueue::new();let declarations:Vec<_>=incoming.iter().map(|id|AttackerDeclaration{creature:*id,target:AttackTarget::Player(A)}).collect();ironsmith::game_loop::apply_attacker_declarations(&mut game,&mut combat,&mut queue,&declarations).unwrap();assert!(ironsmith::combat_state::declare_blockers(&game,&mut combat.clone(),vec![(ids[0],incoming[0])]).is_err());let mut blocks=vec![(ids[0],incoming[0]),(ids[1],incoming[1])];if !tapped{blocks.push((ids[2],incoming[0]));}assert!(ironsmith::combat_state::declare_blockers(&game,&mut combat,blocks).is_ok());}}

#[test]
fn member_attack_does_not_require_the_owner_to_attack(){let(mut game,ids)=setup();game.link_object_group(Some(ids[0]),&ids[1..],true);assert!(attack(&mut game,&ids[1..]));}

struct ChooseSecondGroup;
impl ironsmith::decision::DecisionMaker for ChooseSecondGroup {
 fn decide_options(&mut self,_:&GameState,ctx:&ironsmith::decisions::context::SelectOptionsContext)->Vec<usize>{assert_eq!(ctx.player,B,"the member's controller chooses, not the effect's controller");vec![ctx.options[1].index]}
}
#[test]
fn simultaneous_group_insertions_use_members_controller_choice(){
 let(mut game,ids)=setup();let body=ironsmith_compiler_runtime::compile_to_runtime_definition("Contested member","Type: Creature\nPower/Toughness: 1/1",false).unwrap();let member=game.create_object_from_definition(&body,B,Zone::Battlefield);
 let effect=ironsmith_core::LinkObjectsToGroupEffect{groups:vec![
  ironsmith_core::ObjectGroupAssignment{subjects:ChooseSpec::SpecificObject(member),owner:Some(ChooseSpec::SpecificObject(ids[0])),combat_together:true},
  ironsmith_core::ObjectGroupAssignment{subjects:ChooseSpec::SpecificObject(member),owner:Some(ChooseSpec::SpecificObject(ids[1])),combat_together:true},
 ]};
 execute_effect(&mut game,&Effect::new(effect),&mut EffectContext::new(ids[0],A,&mut ChooseSecondGroup)).unwrap();
 assert!(!game.object_group_members_owned_by(ids[0]).contains(&member));assert!(game.object_group_members_owned_by(ids[1]).contains(&member));
}
#[test]
fn group_filters_use_exact_source_membership_through_public_selector(){
 let(mut game,ids)=setup();game.link_object_group(Some(ids[0]),&[ids[1]],true);
 let mut filter=ironsmith::target::ObjectFilter::creature();filter.group_member_of=Some(Box::new(ChooseSpec::Source));
 let ctx=EffectContext::new_default(ids[0],A);
 let selected=ironsmith::effects::helpers::resolve_objects_from_spec(&game,&ChooseSpec::All(filter),&ctx).unwrap();
 assert_eq!(selected,vec![ids[1]],"only the exact source's member is selected; neither outsider nor owner qualifies");
}

struct StoryChoices(Vec<ObjectId>);
impl ironsmith::decision::DecisionMaker for StoryChoices {
 fn decide_number(&mut self,_:&GameState,ctx:&ironsmith::decisions::context::NumberContext)->u32{assert!(ctx.min<=1&&ctx.max>=1);1}
 fn decide_targets(&mut self,_:&GameState,ctx:&ironsmith::decisions::context::TargetsContext)->Vec<ironsmith::Target>{self.0.iter().map(|id|{let target=ironsmith::Target::Object(*id);assert!(ctx.requirements[0].legal_targets.contains(&target));target}).collect()}
}
#[test]
fn ordinary_copy_and_zone_reentry_do_not_copy_group_membership(){
 let(mut game,ids)=setup();game.link_object_group(Some(ids[0]),&[ids[1]],true);let stable=game.object(ids[1]).unwrap().stable_id;
 execute_effect(&mut game,&Effect::create_token_copy(ChooseSpec::SpecificObject(ids[1])),&mut EffectContext::new_default(ids[0],A)).unwrap();let copy=game.battlefield.iter().copied().find(|id|game.object(*id).unwrap().kind==ironsmith::ObjectKind::Token).unwrap();assert!(game.object_group_members_with(copy).is_empty());
 execute_effect(&mut game,&Effect::move_to_zone(ChooseSpec::SpecificObject(ids[1]),Zone::Graveyard,false),&mut EffectContext::new_default(ids[0],A)).unwrap();let graveyard=game.find_object_by_stable_id(stable).unwrap();execute_effect(&mut game,&Effect::move_to_zone(ChooseSpec::SpecificObject(graveyard),Zone::Battlefield,false),&mut EffectContext::new_default(ids[0],A)).unwrap();let returned=game.find_object_by_stable_id(stable).unwrap();assert_ne!(returned,ids[1]);assert!(game.object_group_members_with(returned).is_empty());assert!(game.object_group_members_with(ids[1]).contains(&ids[1]),"historical identity is distinct from its returned card");
}

#[path = "custom_final_next_wave_support.rs"]
mod token_addition_source_support;
