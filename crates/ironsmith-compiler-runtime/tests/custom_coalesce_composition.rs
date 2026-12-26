//! Selected-price composition preserves the original spell, physical card and copy provenance.
use ironsmith::{CardDefinition,Effect,GameState,ObjectId,PlayerId,Zone};
use ironsmith::decision::{LegalAction,SelectFirstDecisionMaker,compute_legal_actions};
use ironsmith::effects::{EffectContext,execute_effect};
use ironsmith::target::ChooseSpec;
#[path = "custom_final_next_wave_support.rs"] mod source_support;
const A:PlayerId=PlayerId(0);
const RULES:&str="You may cast this spell from your graveyard for {2} rather than pay its mana cost. If you cast this spell this way, put it onto the battlefield as a Horror creature as it resolves. If this spell is kindred, it also keeps its creature types. Copies of this spell cannot enter the battlefield. If this spell would leave the stack other than being put onto the battlefield, exile it instead. If the permanent this spell becomes would leave the battlefield, exile it instead.";
fn definitions(kindred:bool,effect:&str)->[CardDefinition;2]{
 let text=format!("Mana cost: {{1}}\nType: {}Sorcery — {}Revelation\nPower/Toughness: 7/8\n{effect}\n{RULES}",if kindred{"Kindred "}else{""},if kindred{"Elf "}else{""});
 // Synthetic controls explicitly supply the sourced format vocabulary as
 // input data; the admission scope belongs to this one source compilation.
 let registry:serde_json::Value=serde_json::from_str(include_str!("../../../fixtures/custom_mechanics/source-subtypes.json")).unwrap();
 let type_line=text.lines().find_map(|line|line.strip_prefix("Type: ")).unwrap();
 let type_words:std::collections::BTreeSet<_>=type_line.split(|ch:char|!ch.is_alphanumeric()).filter(|word|!word.is_empty()).map(str::to_lowercase).collect();
 let vocabulary:Vec<_>=registry["definitions"].as_array().unwrap().iter().filter(|entry|entry["scope"]=="msem" && type_words.contains(&entry["singular"].as_str().unwrap().to_lowercase())).cloned().collect();
 source_support::definitions(&serde_json::json!({"name":"Physical resolution witness","executable_text":text,"custom_subtypes":vocabulary})).unwrap()

}
fn setup(definition:&CardDefinition,zone:Zone)->(GameState,ObjectId){
 let mut game=GameState::new(vec!["A".into(),"B".into()],20);game.register_linked_face_definition(definition);game.turn.active_player=A;game.turn.priority_player=Some(A);game.turn.phase=ironsmith::Phase::FirstMain;game.turn.step=None;
 let source=game.create_object_from_definition(definition,A,zone);(game,source)
}
fn cast(game:&mut GameState,source:ObjectId){
 use ironsmith::game_loop::{PriorityLoopState,PriorityResponse,apply_priority_response_with_dm,apply_decision_context_with_dm};
 let action=compute_legal_actions(game,A).unwrap().into_iter().find(|action|matches!(action,LegalAction::CastSpell{spell_id,..}if *spell_id==source)).expect("source has a legal casting price");
 let mut state=PriorityLoopState::new(2);let mut queue=ironsmith::triggers::TriggerQueue::new();let mut dm=SelectFirstDecisionMaker;
 let mut progress=apply_priority_response_with_dm(game,&mut queue,&mut state,&PriorityResponse::PriorityAction(action),&mut dm).unwrap();
 for _ in 0..64{if !state.has_pending_action(){break;}let ironsmith::GameProgress::NeedsDecisionCtx(ctx)=progress else{panic!("{progress:?}")};progress=apply_decision_context_with_dm(game,&mut queue,&mut state,&ctx,&mut dm).unwrap();}assert!(!state.has_pending_action());
}
fn move_to(game:&mut GameState,source:ObjectId,zone:Zone)->ObjectId{
 let stable=game.object(source).unwrap().stable_id;execute_effect(game,&Effect::new(ironsmith::effects::MoveToZoneEffect::new(ChooseSpec::SpecificObject(source),zone,false)),&mut EffectContext::new_default(source,A)).unwrap();game.find_object_by_stable_id(stable).unwrap()
}
fn mana(game:&mut GameState,n:u32){game.player_mut(A).unwrap().mana_pool.add(ironsmith::mana::ManaSymbol::Colorless,n);}
