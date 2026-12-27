//! Generic activation history: actual payment, exact occurrence and lifetime.
#[path = "custom_final_next_wave_support.rs"]
mod source_support;
use ironsmith::{GameState, PlayerId, Zone};
const A: PlayerId = PlayerId(0);
#[test]
fn optional_joint_player_subject_gives_each_participant_their_own_choice_and_keeps_followup_controller(){
    struct Decisions { asked:Vec<PlayerId> }
    impl ironsmith::decision::DecisionMaker for Decisions {
        fn decide_boolean(&mut self,_:&GameState,ctx:&ironsmith::decisions::context::BooleanContext)->bool{
            self.asked.push(ctx.player);ctx.player==PlayerId(1)
        }
    }
    for definition in source_support::definitions(&serde_json::json!({"name":"Independent joint offer","executable_text":"Type: Sorcery\nYou and each opponent may gain 1 life. Draw a card."})).unwrap(){
        let mut game=GameState::new(vec!["A".into(),"B".into(),"C".into()],20);
        let source=game.create_object_from_definition(&definition,A,Zone::Stack);
        let card=ironsmith_compiler_runtime::compile_to_runtime_definition("Draw witness","Type: Basic Land — Island",false).unwrap();
        let top=game.create_object_from_definition(&card,A,Zone::Library);let stable=game.object(top).unwrap().stable_id;
        let mut decisions=Decisions{asked:Vec::new()};
        let mut context=ironsmith::effects::EffectContext::new_default(source,A).with_decision_maker(&mut decisions);
        for effect in definition.spell_effect.as_ref().unwrap().iter(){ironsmith::effects::execute_effect(&mut game,effect,&mut context).unwrap();}
        drop(context);
        let mut asked=decisions.asked;asked.sort();assert_eq!(asked,vec![A,PlayerId(1),PlayerId(2)]);
        assert_eq!(game.player(A).unwrap().life,20);assert_eq!(game.player(PlayerId(1)).unwrap().life,21);assert_eq!(game.player(PlayerId(2)).unwrap().life,20);
        assert_eq!(game.object(game.find_object_by_stable_id(stable).unwrap()).unwrap().zone,Zone::Hand,"mandatory following sentence belongs only to the controller");
    }
}
