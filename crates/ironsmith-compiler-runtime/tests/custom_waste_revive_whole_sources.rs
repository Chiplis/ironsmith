//! Whole physical sources, strict claims, independent native/artifact routes.
#[path="custom_final_next_wave_support.rs"] mod source_support;
use serde_json::Value;
fn fixture(revive:bool)->Value {serde_json::from_str(if revive {include_str!("../../../fixtures/custom_mechanics/msem-revive-whole-source-inputs.json")}else{include_str!("../../../fixtures/custom_mechanics/revolution-waste-bound.json")}).unwrap()}
fn cards(data:&Value)->Vec<&Value>{data["mechanics"].as_array().unwrap().iter().flat_map(|row|row["representative_cards"].as_array().unwrap()).collect()}
fn named(name:&str)->[ironsmith::CardDefinition;2]{let data=fixture(true);let card=cards(&data).into_iter().find(|c|c["name"]==name).unwrap_or_else(||panic!("missing full source {name}"));source_support::definitions(card).unwrap()}
const A:ironsmith::PlayerId=ironsmith::PlayerId(0);
fn setup()->ironsmith::GameState{let mut game=ironsmith::GameState::new(vec!["A".into(),"B".into()],20);game.turn.active_player=A;game.turn.priority_player=Some(A);game.turn.phase=ironsmith::game_state::Phase::FirstMain;game.turn.step=None;game}
fn activate(game:&mut ironsmith::GameState,source:ironsmith::ObjectId){
 use ironsmith::decision::compute_legal_actions;use ironsmith::game_loop::*;
 let selected=compute_legal_actions(game,A).unwrap().into_iter().find(|a|matches!(a,ironsmith::decision::LegalAction::ActivateAbility{source:id,..}if *id==source)).expect("complete real source activation must be affordable");
 let mut dm=ironsmith::decision::SelectFirstDecisionMaker;let mut state=PriorityLoopState::new(2);let mut queue=ironsmith::triggers::TriggerQueue::new();
 let mut progress=apply_priority_response_with_dm(game,&mut queue,&mut state,&PriorityResponse::PriorityAction(selected),&mut dm).unwrap();
 for _ in 0..64{if !state.has_pending_action(){break}let ironsmith::GameProgress::NeedsDecisionCtx(ctx)=progress else{panic!("{progress:?}")};progress=apply_decision_context_with_dm(game,&mut queue,&mut state,&ctx,&mut dm).unwrap();}
 assert!(!state.has_pending_action());assert_eq!(game.stack.len(),1);resolve_stack_entry_with(game,&mut dm).unwrap().expect_complete();
}
#[test]fn real_revive_completion_binds_created_token_to_both_heterogeneous_observers(){
 for route in 0..2{let mut game=setup();let k=game.create_object_from_definition(&named("Kugoja, Perished Conduit")[route],A,ironsmith::Zone::Battlefield);let t=game.create_object_from_definition(&named("Tomb Scavenger")[route],A,ironsmith::Zone::Battlefield);let before=game.calculated_power(t).unwrap();let k_before=game.calculated_power(k).unwrap();
 let card=named("Revived Colpah")[route].clone();let source=game.create_object_from_definition(&card,A,ironsmith::Zone::Graveyard);game.player_mut(A).unwrap().mana_pool.add(ironsmith::mana::ManaSymbol::Colorless,3);game.player_mut(A).unwrap().mana_pool.add(ironsmith::mana::ManaSymbol::Black,1);activate(&mut game,source);
 let token=*game.battlefield.iter().find(|id|game.object(**id).unwrap().name=="Revived Colpah").unwrap();assert!(game.object(token).unwrap().mana_cost.is_none());let token_before=game.calculated_power(token).unwrap();
 let mut dm=ironsmith::decision::SelectFirstDecisionMaker;let mut queue=ironsmith::triggers::TriggerQueue::new();ironsmith::game_loop::drain_pending_trigger_events_with_dm(&mut game,&mut queue,&mut dm).unwrap();ironsmith::game_loop::put_triggers_on_stack_with_dm(&mut game,&mut queue,&mut dm).unwrap();assert_eq!(game.stack.len(),2,"one actual completion, not an ETB-from-graveyard duplicate");
 while !game.stack.is_empty(){ironsmith::game_loop::resolve_stack_entry_with(&mut game,&mut dm).unwrap().expect_complete();}
 assert_eq!(game.calculated_power(token),Some(token_before+2));assert_eq!(game.calculated_power(t),Some(before+2));assert_eq!(game.calculated_power(k),Some(k_before));assert!(game.current_has_static_ability_id(token,ironsmith_core::StaticAbilityId::Haste));assert!(game.current_has_static_ability_id(token,ironsmith_core::StaticAbilityId::Menace));
 }
}

#[test]fn aura_revive_chooses_attachment_only_on_resolution_and_never_enters_unattached(){
 for route in 0..2{for eligible in [false,true]{let mut game=setup();
 let host=eligible.then(||{let d=ironsmith_compiler_runtime::compile_to_runtime_definition("Aura host","Type: Creature\nPower/Toughness: 5/5",false).unwrap();game.create_object_from_definition(&d,A,ironsmith::Zone::Battlefield)});
 let source=game.create_object_from_definition(&named("Enduring Plague")[route],A,ironsmith::Zone::Graveyard);game.player_mut(A).unwrap().mana_pool.add(ironsmith::mana::ManaSymbol::Colorless,6);game.player_mut(A).unwrap().mana_pool.add(ironsmith::mana::ManaSymbol::Black,1);activate(&mut game,source);
 let auras:Vec<_>=game.battlefield.iter().filter_map(|id|game.object(*id)).filter(|object|object.name=="Enduring Plague").collect();assert_eq!(auras.len(),usize::from(eligible));
 if let Some(host)=host{assert_eq!(auras[0].attached_to,Some(ironsmith::object::AttachmentTarget::Object(host)));assert!(auras[0].mana_cost.is_none());assert_eq!(game.calculated_power(host),Some(2));assert_eq!(game.calculated_toughness(host),Some(2));}
 }}
}

#[test]fn ordinary_copy_token_with_revive_ability_is_not_a_revive_completion(){
 for route in 0..2{let mut game=setup();game.create_object_from_definition(&named("Kugoja, Perished Conduit")[route],A,ironsmith::Zone::Battlefield);game.create_object_from_definition(&named("Tomb Scavenger")[route],A,ironsmith::Zone::Battlefield);let original=game.create_object_from_definition(&named("Revived Colpah")[route],A,ironsmith::Zone::Battlefield);
 let copy=ironsmith_compiler_runtime::compile_to_runtime_definition("Ordinary copy witness","Type: Sorcery
Create a token that's a copy of target creature.",false).unwrap();let source=game.create_object_from_definition(&copy,A,ironsmith::Zone::Stack);let mut dm=ironsmith::decision::SelectFirstDecisionMaker;let mut ctx=ironsmith::effects::EffectContext::new(source,A,&mut dm).with_targets(vec![ironsmith::effects::ResolvedTarget::Object(original)]);for effect in copy.spell_effect.as_ref().unwrap().all_effects(){ironsmith::effects::execute_effect(&mut game,effect,&mut ctx).unwrap();}
 assert_eq!(game.battlefield.iter().filter(|id|game.object(**id).unwrap().name=="Revived Colpah").count(),2);
 let mut queue=ironsmith::triggers::TriggerQueue::new();ironsmith::game_loop::drain_pending_trigger_events_with_dm(&mut game,&mut queue,&mut dm).unwrap();ironsmith::game_loop::put_triggers_on_stack_with_dm(&mut game,&mut queue,&mut dm).unwrap();assert!(game.stack.is_empty(),"keyword marker and ordinary token ETB do not manufacture completion");
 }
}
