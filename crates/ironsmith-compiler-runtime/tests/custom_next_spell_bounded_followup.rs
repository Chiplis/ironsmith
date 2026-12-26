//! Bounded two-sentence next-spell grants keep cast timing and entry programs.
#[path="custom_final_next_wave_support.rs"]mod support;
#[path="cf8_p08/play.rs"]mod play;
use ironsmith::{CardDefinition,GameState,ObjectId,Zone,PlayerId};
use ironsmith::decision::{DecisionMaker,SelectFirstDecisionMaker,LegalAction,compute_legal_actions};
const A:PlayerId=PlayerId::from_index(0);const B:PlayerId=PlayerId::from_index(1);
fn sources()->[CardDefinition;2]{let fixture:serde_json::Value=serde_json::from_str(include_str!("../../../fixtures/custom_mechanics/msem-final-real-source-next-wave.json")).unwrap();let source=fixture["mechanics"].as_array().unwrap().iter().flat_map(|row|row["representative_cards"].as_array().unwrap()).find(|card|card["name"]=="Skittish Prey").unwrap();support::definitions(source).unwrap()}
fn keyword(game:&GameState,id:ObjectId)->bool{game.current_characteristics(id).unwrap().abilities.iter().any(|ability|matches!(&ability.kind,ironsmith::ability::AbilityKind::Static(value) if value.custom_keyword_name().is_some_and(|name|name=="voracious")))}
fn castable(game:&GameState,id:ObjectId,player:PlayerId)->bool{compute_legal_actions(game,player).unwrap().iter().any(|action|matches!(action,LegalAction::CastSpell{spell_id,..}if *spell_id==id))}
fn resolve_source(game:&mut GameState,source:&CardDefinition){play::give_mana(game,A,ironsmith::mana::ManaSymbol::Green,12);play::cast(game,A,source,&mut play::Script::default());ironsmith::game_loop::resolve_stack_entry_with(game,&mut SelectFirstDecisionMaker).unwrap().expect_complete();}
struct Sacrifices{ids:Vec<ObjectId>,seen:bool}
impl DecisionMaker for Sacrifices{
 fn decide_boolean(&mut self,_:&GameState,_:&ironsmith::decisions::context::BooleanContext)->bool{true}
 fn decide_objects(&mut self,_:&GameState,ctx:&ironsmith::decisions::context::SelectObjectsContext)->Vec<ObjectId>{self.seen=true;assert_eq!(ctx.max,Some(2));for id in &self.ids{assert!(ctx.candidates.iter().any(|candidate|candidate.id==*id&&candidate.legal));}self.ids.clone()}
}
