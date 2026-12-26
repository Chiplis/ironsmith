//! Independent ordinary preparation, derived cross-card payment, and a
//! one-shot trigger after successful spell resolution. Requires spell-resolution patch.
use ironsmith::{GameState, PlayerId, Zone};
use ironsmith::card::CardBuilder;
use ironsmith::ids::CardId;
use ironsmith::mana::{ManaCost, ManaSymbol};
use ironsmith::types::CardType;
use ironsmith::decision::SelectFirstDecisionMaker;
use ironsmith::special_actions::{SpecialAction, can_perform_check, perform};
use ironsmith_compiler_runtime::{compile_to_artifact, compile_to_runtime_definition};
use ironsmith_runtime_catalog::artifact_materializer::materialize_artifact;
const A: PlayerId = PlayerId::from_index(0);
const B: PlayerId = PlayerId::from_index(1);
fn definitions(text: &str) -> [ironsmith::cards::CardDefinition; 2] {
    let (direct, loss) = ironsmith_compiler::parse_loss::capture(|| compile_to_runtime_definition("Preparation audit", text, false));
    assert!(!loss.is_lossy(), "{}", loss.reasons_text());
    let direct = direct.unwrap();
    let (compiled, loss) = ironsmith_compiler::parse_loss::capture(|| compile_to_artifact("Preparation audit", text, false));
    assert!(!loss.is_lossy(), "{}", loss.reasons_text());
    let (artifact, _) = compiled.unwrap();
    let restored = ironsmith_compiled_artifact::CompiledCardArtifact::from_json(&artifact.to_json().unwrap()).unwrap();
    [direct, materialize_artifact(&restored).unwrap()]
}
fn game() -> GameState {
    let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
    game.turn.priority_player = Some(A);
    game.turn.phase = ironsmith::game_state::Phase::FirstMain;
    game
}
fn preparation_action(game:&GameState,card:ironsmith::ObjectId)->SpecialAction {
 if let Some((index,method))=game.object(card).unwrap().alternative_casts.iter().enumerate().find(|(_,method)|method.exile_preparation().is_some()) {
  return SpecialAction::PrepareExile {card_id:card,method_index:index,preparation:method.exile_preparation().unwrap().clone()};
 }
 let grants=game.effect_store.grant_registry.granted_alternative_casts_for_card(game,card,Zone::Hand,A);
 let (index,grant)=grants.iter().enumerate().find(|(_,grant)|grant.method.exile_preparation().is_some()).expect("exact granted preparation");
 SpecialAction::PrepareGrantedExile {card_id:card,grant:ironsmith::alternative_cast::GrantSelection {identity:grant.permission_identity.clone().unwrap(),source:grant.source_id,index},preparation:grant.method.exile_preparation().unwrap().clone()}
}
fn resolution_event(game: &mut GameState, controller: PlayerId) -> ironsmith::triggers::TriggerEvent {
    let card = CardBuilder::new(CardId::new(), "Resolved spell witness").card_types(vec![CardType::Instant]).build();
    let spell = game.create_object_from_card(&card, controller, Zone::Stack);
    let snapshot = ironsmith::snapshot::ObjectSnapshot::from_object(game.object(spell).unwrap(), game);
    ironsmith::triggers::TriggerEvent::new(ironsmith::events::spells::SpellResolvedEvent::new(spell, controller, snapshot), Default::default())
}
