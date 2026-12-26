//! Real source linked admission and exact designation-scoped actual-color exception.
#[path="custom_final_next_wave_support.rs"]mod routes;
#[path="cf8_p08/play.rs"]mod play;
use ironsmith::{CardDefinition,GameState,ObjectId,PlayerId,Zone};
use ironsmith::ability::AbilityKind;
use ironsmith::decision::{LegalAction,compute_legal_actions};
use ironsmith::game_loop::resolve_stack_entry_with;
use ironsmith::mana::ManaSymbol;
use play::{A,B};
fn actual(name:&str)->Vec<[CardDefinition;2]>{
 let f:serde_json::Value=serde_json::from_str(include_str!("../../../fixtures/custom_mechanics/msem-final-real-source-next-wave.json")).unwrap();
 let c=f["mechanics"].as_array().unwrap().iter().flat_map(|r|r["representative_cards"].as_array().unwrap()).find(|c|c["name"]==name).unwrap();routes::linked_definitions(c).unwrap()
}
fn index(d:&CardDefinition,designation:&str)->usize{d.abilities.iter().position(|a|matches!(&a.kind,AbilityKind::Activated(_))&&a.has_designation(designation)).expect("explicit original activation designation")}
fn legal(g:&GameState,p:PlayerId,s:ObjectId,i:usize)->bool{compute_legal_actions(g,p).unwrap().contains(&LegalAction::ActivateAbility{source:s,ability_index:i})}
