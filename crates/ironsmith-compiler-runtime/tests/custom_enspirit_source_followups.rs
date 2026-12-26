//! Actual full Enspirit consumers; root prepares/materializes the preserved source fixture.
#[path="custom_final_next_wave_support.rs"] mod source_support;
use ironsmith::{CardDefinition,GameState,ObjectId,PlayerId,Zone};
use ironsmith::decision::{DecisionMaker,SelectFirstDecisionMaker,LegalAction,compute_legal_actions};
use ironsmith::effects::{EffectContext,EffectExecutor};
const A:PlayerId=PlayerId(0);const B:PlayerId=PlayerId(1);
fn actual(name:&str)->[CardDefinition;2]{
 let path=std::env::var("IRONSMITH_MIDDLE_WHOLE_SOURCE_FIXTURE").unwrap_or_else(|_|format!("{}/../../fixtures/custom_mechanics/msem-middle-whole-source-input.json",env!("CARGO_MANIFEST_DIR")));
 let fixture:serde_json::Value=serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
 let card=fixture["mechanics"].as_array().unwrap().iter().flat_map(|row|row["representative_cards"].as_array().unwrap()).find(|card|card["name"]==name).unwrap();
 source_support::definitions(card).unwrap_or_else(|error|panic!("whole {name}: {error}"))
}
fn ordinary(name:&str,text:&str)->CardDefinition{ironsmith_compiler_runtime::compile_to_runtime_definition(name,text,false).unwrap()}
fn game()->GameState{let mut g=GameState::new(vec!["A".into(),"B".into()],20);g.turn.active_player=A;g.turn.priority_player=Some(A);g.turn.phase=ironsmith::Phase::FirstMain;g.turn.step=None;for player in[A,B]{for mana in[ironsmith::mana::ManaSymbol::White,ironsmith::mana::ManaSymbol::Blue,ironsmith::mana::ManaSymbol::Black,ironsmith::mana::ManaSymbol::Red,ironsmith::mana::ManaSymbol::Green,ironsmith::mana::ManaSymbol::Colorless]{g.player_mut(player).unwrap().mana_pool.add(mana,20);}}g}
struct Choices{resource:Option<ObjectId>,pay:bool}
impl DecisionMaker for Choices{
 fn decide_boolean(&mut self,_:&GameState,_:&ironsmith::decisions::context::BooleanContext)->bool{self.pay}
 fn decide_options(&mut self,g:&GameState,c:&ironsmith::decisions::context::SelectOptionsContext)->Vec<usize>{if c.description.starts_with("Choose optional costs"){return c.options.iter().filter(|o|self.pay&&o.legal).map(|o|o.index).collect();}SelectFirstDecisionMaker.decide_options(g,c)}
 fn decide_objects(&mut self,g:&GameState,c:&ironsmith::decisions::context::SelectObjectsContext)->Vec<ObjectId>{if let Some(resource)=self.resource{if c.candidates.iter().any(|v|v.id==resource&&v.legal){return vec![resource];}}SelectFirstDecisionMaker.decide_objects(g,c)}
}
fn action(g:&mut GameState,a:LegalAction,dm:&mut Choices){use ironsmith::game_loop::*;let mut q=ironsmith::triggers::TriggerQueue::new();let mut s=PriorityLoopState::new(2);let mut p=apply_priority_response_with_dm(g,&mut q,&mut s,&PriorityResponse::PriorityAction(a),dm).unwrap();for _ in 0..80{if !s.has_pending_action(){return;}let ironsmith::GameProgress::NeedsDecisionCtx(c)=p else{panic!("{p:?}")};p=apply_decision_context_with_dm(g,&mut q,&mut s,&c,dm).unwrap();}panic!("announcement incomplete")}
fn cast(g:&mut GameState,player:PlayerId,d:&CardDefinition,dm:&mut Choices)->ObjectId{g.turn.priority_player=Some(player);let id=g.create_object_from_definition(d,player,Zone::Hand);let action=compute_legal_actions(g,player).unwrap().into_iter().find(|a|matches!(a,LegalAction::CastSpell{spell_id,casting_method:ironsmith::alternative_cast::CastingMethod::Normal,..}if *spell_id==id)).expect("actual normal cast");self::action(g,action,dm);g.stack.iter().find(|entry|!entry.is_ability).unwrap().object_id}
fn flush(g:&mut GameState,dm:&mut Choices){let mut q=ironsmith::triggers::TriggerQueue::new();ironsmith::game_loop::drain_pending_trigger_events_with_dm(g,&mut q,dm).unwrap();ironsmith::game_loop::put_triggers_on_stack_with_dm(g,&mut q,dm).unwrap();}
fn resolve(g:&mut GameState,dm:&mut Choices){ironsmith::game_loop::resolve_stack_entry_with(g,dm).unwrap().expect_complete();}
fn move_to(g:&mut GameState,id:ObjectId,to:Zone)->ObjectId{let stable=g.object(id).unwrap().stable_id;g.move_object_by_effect(id,to).unwrap();g.find_object_by_stable_id(stable).unwrap()}
fn donor(g:&mut GameState)->ObjectId{let d=ordinary("Independent linked donor","Mana cost: {4}\nType: Creature — Elf\nPower/Toughness: 2/3");g.create_object_from_definition(&d,A,Zone::Battlefield)}
fn begin_upkeep(g:&mut GameState,dm:&mut Choices){g.turn.phase=ironsmith::Phase::Beginning;g.turn.step=Some(ironsmith::Step::Upkeep);g.queue_trigger_event(Default::default(),ironsmith::triggers::TriggerEvent::new(ironsmith::events::BeginningOfUpkeepEvent::new(A),Default::default()));flush(g,dm);}
fn tokens(g:&GameState)->Vec<ObjectId>{g.battlefield.iter().copied().filter(|id|g.object(*id).is_some_and(|o|o.kind==ironsmith::ObjectKind::Token)).collect()}
fn activate_jeama(g:&mut GameState,definition:&CardDefinition,dm:&mut Choices)->ObjectId{let source=g.create_object_from_definition(definition,A,Zone::Battlefield);g.remove_summoning_sickness(source);let selected=compute_legal_actions(g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::ActivateAbility{source:id,..}if *id==source)).unwrap();action(g,selected,dm);assert!(g.is_tapped(source));resolve(g,dm);source}
