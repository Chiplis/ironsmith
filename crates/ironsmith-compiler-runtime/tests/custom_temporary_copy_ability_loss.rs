//! Timed layer-six copy modifiers apply before entry without erasing the copied text.
#[path="custom_final_next_wave_support.rs"] mod source_support;
use ironsmith::{GameState,ObjectId,PlayerId,Zone};
use ironsmith::decision::{LegalAction,SelectFirstDecisionMaker,compute_legal_actions};
const A:PlayerId=PlayerId(0);
fn game()->GameState{let mut g=GameState::new(vec!["A".into(),"B".into()],20);g.turn.active_player=A;g.turn.priority_player=Some(A);g.turn.phase=ironsmith::Phase::FirstMain;g.turn.step=None;g}
fn donor(g:&mut GameState)->ObjectId{let d=ironsmith_compiler_runtime::compile_to_runtime_definition("Independent copied text","Type: Creature\nPower/Toughness: 2/2\nFlying\nWhen this creature enters, you gain 7 life.",false).unwrap();g.create_object_from_definition(&d,A,Zone::Battlefield)}
fn settle(g:&mut GameState){let mut q=ironsmith::triggers::TriggerQueue::new();let mut dm=SelectFirstDecisionMaker;for _ in 0..16{ironsmith::game_loop::drain_pending_trigger_events_with_dm(g,&mut q,&mut dm).unwrap();ironsmith::game_loop::put_triggers_on_stack_with_dm(g,&mut q,&mut dm).unwrap();if g.stack.is_empty(){return}ironsmith::game_loop::resolve_stack_entry_with(g,&mut dm).unwrap().expect_complete();}panic!("entry did not settle")}
fn copy(g:&mut GameState,source:ObjectId,temporary:bool)->ObjectId{let mut effect=ironsmith::effects::CreateTokenCopyEffect::one(ironsmith::target::ChooseSpec::SpecificObject(source));if temporary{effect.ability_loss_until=Some(ironsmith::effect::Until::EndOfTurn);}let before=g.battlefield.clone();g.push_to_stack(ironsmith::game_state::StackEntry::ability(source,A,vec![ironsmith::Effect::new(effect)]));settle(g);*g.battlefield.iter().find(|id|!before.contains(id)).unwrap()}
#[test]
fn temporary_copy_loss_precedes_etb_but_is_not_copiable_and_expires(){
 let mut g=game();let original=donor(&mut g);let temporary=copy(&mut g,original,true);
 assert_eq!(g.player(A).unwrap().life,20,"copied ETB ability is absent as the token enters");
 assert!(g.current_abilities(temporary).unwrap().is_empty());
 let printed=g.calculated_copiable_values(original).unwrap();let copied=g.calculated_copiable_values(temporary).unwrap();assert_eq!(copied.abilities.len(),printed.abilities.len());assert_eq!(copied.ability_labels,printed.ability_labels);
 let independent=copy(&mut g,temporary,false);assert!(g.object_has_static_ability_id(independent,ironsmith::static_abilities::StaticAbilityId::Flying));assert_eq!(g.player(A).unwrap().life,27,"another copy sees the preserved copiable ETB text");
 ironsmith::turn::execute_cleanup_step(&mut g);assert!(g.object_has_static_ability_id(temporary,ironsmith::static_abilities::StaticAbilityId::Flying));assert_eq!(g.player(A).unwrap().life,27,"expiration does not retroactively trigger an entry");
}
