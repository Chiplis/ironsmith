//! Battlefield merge reuses physical components while retaining owners and noncopiable state.
use ironsmith::{Effect, GameState, ObjectId, PlayerId, Zone};
use ironsmith::effects::{EffectContext,execute_effect};
const A:PlayerId=PlayerId(0);const B:PlayerId=PlayerId(1);
fn move_object(game:&mut GameState,id:ObjectId,zone:Zone){let result=execute_effect(game,&Effect::new(ironsmith::effects::MoveToZoneEffect::new(ironsmith::target::ChooseSpec::SpecificObject(id),zone,false)),&mut EffectContext::new_default(id,A)).unwrap();for event in result.events{game.queue_trigger_event(Default::default(),event);}}
#[test]
fn end_of_turn_phase_deadline_does_not_follow_a_new_incarnation() {
 let mut game=GameState::new(vec!["A".into(),"B".into()],20);let body=ironsmith_compiler_runtime::compile_to_runtime_definition("Physical creature","Type: Creature\nPower/Toughness: 2/2",false).unwrap();let source=game.create_object_from_definition(&body,A,Zone::Battlefield);
 let mut phase=ironsmith::effects::PhaseOutEffect::with_spec(ironsmith::target::ChooseSpec::SpecificObject(source));phase.duration=ironsmith::effects::PhaseOutDuration::UntilEndOfTurn;execute_effect(&mut game,&Effect::new(phase),&mut EffectContext::new_default(source,A)).unwrap();
 game.phase_in(source);let hand=game.move_object(source,Zone::Hand,ironsmith::events::cause::EventCause::effect()).unwrap();let new=game.move_object(hand,Zone::Battlefield,ironsmith::events::cause::EventCause::effect()).unwrap();assert_ne!(source,new);
 execute_effect(&mut game,&Effect::new(ironsmith::effects::PhaseOutEffect::with_spec(ironsmith::target::ChooseSpec::SpecificObject(new))),&mut EffectContext::new_default(new,A)).unwrap();
 ironsmith::turn::try_execute_cleanup_step(&mut game).unwrap();assert!(game.is_phased_out(new),"the canceled old deadline cannot return a different incarnation");
 ironsmith::turn::execute_untap_step(&mut game);assert!(!game.is_phased_out(new));
}
