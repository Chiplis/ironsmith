//! Ordinary permission on the exact linked Yearning Clockwork source, independent routes.
#[path="custom_final_next_wave_support.rs"] mod source_support;
use ironsmith::{CardDefinition,GameState,ObjectId,PlayerId,Zone};
use ironsmith::decision::{LegalAction,compute_legal_actions};
use ironsmith::color::ColorSet;
use ironsmith::continuous::{EffectTarget,Modification};
use ironsmith::effects::{ApplyContinuousEffect,EffectContext,EffectExecutor};
const A:PlayerId=PlayerId(0); const B:PlayerId=PlayerId(1);
fn source()->Vec<[CardDefinition;2]> {
    let fixture:serde_json::Value=serde_json::from_str(include_str!("../../../fixtures/custom_mechanics/msem-final-real-source-next-wave.json")).unwrap();
    let card=fixture["mechanics"].as_array().unwrap().iter().flat_map(|r|r["representative_cards"].as_array().unwrap()).find(|c|c["source_card_key"]=="Yearning Clockwork//Breathing Spellwork_HQZ").unwrap();
    assert_eq!(card["source_faces"].as_array().unwrap().len(),2);
    source_support::linked_definitions(card).unwrap()
}
fn setup(back:&CardDefinition)->(GameState,ObjectId) {
    let mut g=GameState::new(vec!["A".into(),"B".into()],20);
    g.turn.active_player=A;g.turn.priority_player=Some(A);g.turn.phase=ironsmith::game_state::Phase::FirstMain;g.turn.step=None;
    let source=g.create_object_from_definition(back,A,Zone::Battlefield);
    colors(&mut g,source,ColorSet::BLUE); (g,source)
}
fn colors(g:&mut GameState,id:ObjectId,colors:ColorSet) {
    ApplyContinuousEffect::new(EffectTarget::Specific(id),Modification::SetColors(colors),ironsmith::effect::Until::Forever)
        .execute(g,&mut EffectContext::new_default(id,A)).unwrap();
}
fn card(g:&mut GameState,owner:PlayerId,color:&str,kind:&str)->ObjectId {
    let indicator=if color.is_empty(){String::new()}else{format!("Color indicator: {color}\n")};
    let text=if kind=="Land" {"Type: Land".to_string()}else{format!("Mana cost: {{0}}\n{indicator}Type: {kind}\nYou gain 1 life.")};
    let d=ironsmith_compiler_runtime::compile_to_runtime_definition("Ordinary candidate",&text,false).unwrap();
    g.create_object_from_definition(&d,owner,Zone::Library)
}
fn playable(g:&GameState,player:PlayerId,id:ObjectId)->bool {
    compute_legal_actions(g,player).unwrap().iter().any(|a|matches!(a,
       LegalAction::CastSpell{spell_id,..} if *spell_id==id) || matches!(a,LegalAction::PlayLand{land_id} if *land_id==id))
}
