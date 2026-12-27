//! Complete Cache source cohort and independent linked-token behavior.
#[path = "custom_final_next_wave_support.rs"]
mod custom_final_next_wave_support;
use ironsmith::{CardDefinition, Effect, GameState, PlayerId, Zone};
use ironsmith::effects::{EffectContext,execute_effect};
const A:PlayerId=PlayerId(0);const B:PlayerId=PlayerId(1);
fn fixture()->serde_json::Value{serde_json::from_str(include_str!("../../../fixtures/custom_mechanics/revolution-cache-linked.json")).unwrap()}
fn definitions(name:&str)->[CardDefinition;2]{let f=fixture();let source=f["mechanics"].as_array().unwrap().iter().flat_map(|m|m["representative_cards"].as_array().unwrap()).find(|c|c["name"]==name).unwrap();custom_final_next_wave_support::linked_definitions(source).unwrap().remove(0)}
fn ordinary(name:&str,text:&str)->CardDefinition{ironsmith_compiler_runtime::compile_to_runtime_definition(name,text,false).unwrap()}
fn game()->GameState{let mut g=GameState::new(vec!["A".into(),"B".into()],20);g.turn.active_player=A;g.turn.priority_player=Some(A);g.turn.phase=ironsmith::game_state::Phase::FirstMain;g.turn.step=None;g}
#[test]
fn several_created_sources_independently_supply_controller_inspection(){
 let mut g=GameState::new(vec!["A".into(),"B".into(),"C".into()],20);let c=PlayerId(2);let definition=ordinary("Inspection host","Type: Artifact");let first=g.create_object_from_definition(&definition,A,Zone::Battlefield);let second=g.create_object_from_definition(&definition,A,Zone::Battlefield);let card=g.create_object_from_definition(&definition,A,Zone::Exile);g.set_face_down(card);
 for source in [first,second]{execute_effect(&mut g,&Effect::new(ironsmith_core::GrantExileControllerInspectionEffect{target:ironsmith::target::ChooseSpec::SpecificObject(card),sources:ironsmith::target::ChooseSpec::SpecificObject(source)}),&mut EffectContext::new_default(source,A)).unwrap();}
 for (source,player) in [(first,B),(second,c)]{execute_effect(&mut g,&Effect::new(ironsmith::effects::GainControlEffect::permanent(ironsmith::target::ChooseSpec::SpecificObject(source))),&mut EffectContext::new_default(source,player)).unwrap();g.refresh_continuous_state().unwrap();assert!(g.can_player_look_at_face_down_exiled_card(card,player));}
 assert!(g.can_player_look_at_face_down_exiled_card(card,A));let hand=g.move_object(card,Zone::Hand,ironsmith::events::EventCause::effect()).unwrap();let returned=g.move_object(hand,Zone::Exile,ironsmith::events::EventCause::effect()).unwrap();g.set_face_down(returned);assert!(!g.can_player_look_at_face_down_exiled_card(returned,B));assert!(!g.can_player_look_at_face_down_exiled_card(returned,c));
}

#[test]
fn token_with_its_own_exile_family_cannot_borrow_its_creators_unrelated_card(){
 let raw:Vec<serde_json::Value>=serde_json::from_str(include_str!("../../../fixtures/linked_exile_static_permissions.json.fixture")).unwrap();let oracle=raw.iter().find(|row|row["name"]=="Bane Alley Broker").unwrap()["oracle_text"].as_str().unwrap().replace("Bane Alley Broker","Observer");
 let input=serde_json::json!({"name":"Creator","executable_text":"Type: Sorcery\nExile the top card of your library. Create a 2/2 colorless creature token named Observer.","custom_token_definitions":[{"name":"Observer","token":true,"executable_text":format!("Type: Creature — Human Rogue\nPower/Toughness: 2/2\n{oracle}")}]});
 for definition in custom_final_next_wave_support::definitions(&input).unwrap(){
  let mut g=game();let payload=ordinary("Unrelated exile","Type: Instant\nYou gain 1 life.");g.create_object_from_definition(&payload,A,Zone::Library);let source=g.create_object_from_definition(&definition,A,Zone::Stack);let mut ctx=EffectContext::new_default(source,A);for effect in definition.spell_effect.as_ref().unwrap().all_effects(){execute_effect(&mut g,effect,&mut ctx).unwrap();}drop(ctx);let token=*g.battlefield.iter().find(|id|g.object(**id).unwrap().name=="Observer").unwrap();assert_eq!(g.get_exiled_with_source_links(source).len(),1);assert!(g.get_exiled_with_source_links(token).is_empty(),"an internal token producer must retain its own acquisition");
  assert!(g.object(token).unwrap().abilities.iter().any(|ability|matches!(&ability.kind,ironsmith::ability::AbilityKind::Static(ability)if ability.source_exiled_inspection_pair().flatten().is_some())));
 }
}
