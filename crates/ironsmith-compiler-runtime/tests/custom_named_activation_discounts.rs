//! Exact named activation cost facts; complete Fallow Grave/Revived Colpah control.
#[path="custom_final_next_wave_support.rs"] mod source_routes;
#[path="cf8_p08/play.rs"] mod play;
use ironsmith::{CardDefinition,GameState,Zone};
use ironsmith::ability::AbilityKind;
use ironsmith::decision::{LegalAction,compute_legal_actions,ActivationCostAbility};
use ironsmith::mana::ManaSymbol;
fn definitions(name:&str,text:&str)->[CardDefinition;2] {
 source_routes::definitions(&serde_json::json!({"name":name,"executable_text":text})).unwrap()
}
const FALLOW:&str="Mana cost: {1}{G}\nType: Enchantment\nActivated abilities named \"revive\" of cards in your graveyard cost {1} less to activate.\nSacrifice Fallow Grave: Create a 1/1 black Worm creature token.";
const COLPAH:&str="Mana cost: {1}{B}\nType: Creature — Cat Horror\nPower/Toughness: 2/1\nMenace\n{3}{B}, Exile this card from your graveyard: This is the revive activated ability. Create a token that's a copy of this card, except it has no mana cost. Perform the revive action with tokens created this way. Activate only as a sorcery.";
fn funding(game:&mut GameState) {play::give_mana(game,play::A,ManaSymbol::Colorless,2);play::give_mana(game,play::A,ManaSymbol::Black,1);}
fn witness()->[CardDefinition;2] {
 source_routes::definitions(&serde_json::json!({"name":"Independent labeled activation witness","custom_keyword_identities":["revive"],
  "executable_text":"Mana cost: {1}{B}\nType: Creature — Cat Horror\nPower/Toughness: 2/1\n{3}{B}, Exile this card from your graveyard: This is the revive activated ability. You gain 1 life.\n{3}{B}, Exile this card from your graveyard: This is the revival activated ability. You gain 2 life.\n{3}{B}, Exile this card from your graveyard: You gain 3 life."})).unwrap()
}
