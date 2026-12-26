//! Source749 submodules invoke actual retained activated occurrences.
use ironsmith::{CardDefinition,GameState,ObjectId,Zone};
use ironsmith::decision::{compute_legal_actions,LegalAction};
use ironsmith::game_loop::{drain_pending_trigger_events_with_dm,put_triggers_on_stack_with_dm,resolve_stack_entry_with};
#[path="cf8_p08/support.rs"] mod support;
#[path="cf8_p08/play.rs"] mod play;
fn fixture()->serde_json::Value{serde_json::from_str(include_str!("../../../fixtures/custom_mechanics/msem-module.json")).unwrap()}
#[path="custom_final_next_wave_support.rs"] mod source_routes;
fn definitions(card:&serde_json::Value)->[CardDefinition;2]{
 source_routes::definitions(card).unwrap_or_else(|error|panic!("{}: {error}",card["name"]))
}
fn source(name:&str)->[CardDefinition;2]{definitions(fixture()["mechanics"][0]["representative_cards"].as_array().unwrap().iter().find(|card|card["name"]==name).unwrap())}
fn legal(game:&GameState,source:ObjectId,index:usize)->bool{compute_legal_actions(game,play::A).unwrap().iter().any(|action|matches!(action,LegalAction::ActivateAbility{source:id,ability_index}|LegalAction::ActivateManaAbility{source:id,ability_index} if *id==source&&*ability_index==index))}
fn enter_existing(game:&mut GameState,card:ObjectId,dm:&mut play::Script)->ObjectId{
 let stable=game.object(card).unwrap().stable_id;
 let entry={let mut ctx=ironsmith::effects::EffectContext::new(card,play::A,dm);
  ironsmith::effects::execute_effect(game,&ironsmith::Effect::put_onto_battlefield(ironsmith::target::ChooseSpec::SpecificObject(card),false,ironsmith::target::PlayerFilter::You),&mut ctx).unwrap()};
 for event in entry.events {game.queue_trigger_event(Default::default(),event);}
 let id=game.find_object_by_stable_id(stable).unwrap();
 let mut queue=ironsmith::triggers::TriggerQueue::new();
 drain_pending_trigger_events_with_dm(game,&mut queue,dm).unwrap();put_triggers_on_stack_with_dm(game,&mut queue,dm).unwrap();assert_eq!(game.stack.len(),1);id
}
fn enter(game:&mut GameState,definition:&CardDefinition,dm:&mut play::Script)->ObjectId{
 let card=game.create_object_from_definition(definition,play::A,Zone::Hand);enter_existing(game,card,dm)
}
#[test]
fn comma_separated_spell_types_filter_the_exact_exiled_pool_on_both_routes(){
 let body="Type: Sorcery\nMana cost: {0}\nExile the top three cards of your library. You may cast an enchantment, instant, or sorcery spell exiled this way until the end of your next turn.";
 for definition in support::definitions("Filtered exile permission",body){
  let mut game=play::game();let source=game.create_object_from_definition(&definition,play::A,Zone::Stack);
  let mut originals=Vec::new();
  for (name,text) in [("Eligible enchantment","Type: Enchantment\nMana cost: {0}"),("Eligible instant","Type: Instant\nMana cost: {0}\nYou gain 1 life."),("Excluded creature","Type: Creature\nMana cost: {0}\nPower/Toughness: 1/1")]{
   let card=ironsmith_compiler_runtime::compile_to_runtime_definition(name,text,false).unwrap();
   let id=game.create_object_from_definition(&card,play::A,Zone::Library);originals.push((name,game.object(id).unwrap().stable_id));
  }
  let mut ctx=ironsmith::effects::EffectContext::new_default(source,play::A);
  let program=ironsmith::Effect::new(ironsmith::effects::SequenceEffect::new(definition.spell_effect.as_ref().unwrap().all_effects_owned()));
  ironsmith::effects::execute_effect(&mut game,&program,&mut ctx).unwrap();
  let actions=compute_legal_actions(&game,play::A).unwrap();
  for (name,stable) in originals{
   let id=game.find_object_by_stable_id(stable).unwrap();assert_eq!(game.object(id).unwrap().zone,Zone::Exile);
   let cast=actions.iter().any(|action|matches!(action,LegalAction::CastSpell{spell_id,from_zone:Zone::Exile,..}if *spell_id==id));
   assert_eq!(cast,name!="Excluded creature","complete type list must filter the actual exiled packet: {name}");
  }
 }
}
