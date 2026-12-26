//! Actual Attain source, generic minimum actual color payment.
#[path = "custom_final_next_wave_support.rs"]
mod source_support;
use ironsmith::{CardDefinition, GameState, PlayerId, Zone};
const A: PlayerId = PlayerId(0);
fn definitions(id: &str) -> Vec<[CardDefinition; 2]> {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../fixtures/custom_mechanics/msem-final-abilities.json"
    ))
    .unwrap();
    let row = fixture["mechanics"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == id)
        .unwrap();
    let card = &row["representative_cards"][0];
    source_support::linked_definitions(card).unwrap()
}
fn independent_definitions(name:&str,text:&str)->[CardDefinition;2] {
    source_support::definitions(&serde_json::json!({"name":name,"executable_text":text})).unwrap()
}
struct LastChoice;
impl ironsmith::decision::DecisionMaker for LastChoice {
    fn decide_options(&mut self,_:&GameState,ctx:&ironsmith::decisions::context::SelectOptionsContext)->Vec<usize>{
        ctx.options.iter().rev().find(|option|option.legal).map(|option|vec![option.index]).unwrap_or_default()
    }
}
#[test]
fn activator_scoped_reducer_retains_one_total_mana_floor_and_colored_pips(){
    use ironsmith::decision::{compute_legal_actions,LegalAction};use ironsmith::mana::ManaSymbol;
    let reducers=independent_definitions("Independent activation teacher","Type: Creature\nPower/Toughness: 3/5\nActivated abilities you activate cost {3} less to activate. This effect can't reduce the mana in that cost to less than one mana.");
    for (price,colored) in [("{2}",false),("{1}{U}",true)]{let bodies=independent_definitions("Independent priced recipient",&format!("Type: Creature\nPower/Toughness: 2/2\n{price}: You gain 1 life."));
    for route in 0..2{let mut g=GameState::new(vec!["A".into(),"B".into()],20);g.turn.active_player=A;g.turn.priority_player=Some(A);g.turn.phase=ironsmith::Phase::FirstMain;g.turn.step=None;
        g.create_object_from_definition(&reducers[route],A,Zone::Battlefield);let host=g.create_object_from_definition(&bodies[route],A,Zone::Battlefield);
        let legal=|game:&GameState|compute_legal_actions(game,A).unwrap().iter().any(|action|matches!(action,LegalAction::ActivateAbility{source,..}if *source==host));
        assert!(!legal(&g),"minimum floor does not create a free activation");g.player_mut(A).unwrap().mana_pool.add(ManaSymbol::Colorless,1);assert_eq!(legal(&g),!colored,"generic reduction cannot erase a colored pip");
        if colored{g.player_mut(A).unwrap().mana_pool.add(ManaSymbol::Blue,1);assert!(legal(&g));}
        let opponent=g.create_object_from_definition(&bodies[route],PlayerId(1),Zone::Battlefield);g.turn.priority_player=Some(PlayerId(1));
        g.player_mut(PlayerId(1)).unwrap().mana_pool.add(if colored{ManaSymbol::Blue}else{ManaSymbol::Colorless},1);
        assert!(!compute_legal_actions(&g,PlayerId(1)).unwrap().iter().any(|action|matches!(action,LegalAction::ActivateAbility{source,..}if *source==opponent)),"opponent's activation receives no reduction");
    }}
}
