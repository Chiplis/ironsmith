//! Chosen outside-game cards use original printed deck text, not current abilities.
use ironsmith::{CardDefinition,GameState,PlayerId,Zone};
use ironsmith::pregame_setup::{PregameSetupSession,PrintedStartingDeckCard,PregameSetupError};
const A:PlayerId=PlayerId(0);const B:PlayerId=PlayerId(1);
fn definitions()->[CardDefinition;2]{
 let text="Type: Legendary Creature — Human Bard\nPower/Toughness: 4/4\nChosen outside game card \"first mate\": Each nonland card in your starting deck has \"+1/+1 counter\" or \"harmonize\" in its printed rules text. You may exchange this card with a card in your opening hand.";
 let (artifact,direct)=ironsmith_compiler::word_claims::with_enforcement_options(true,true,||ironsmith_compiler_runtime::compile_to_artifact("Lilia of the Soul",text,false)).unwrap();
 assert!(direct.spell_effect.is_none(),"deck choice belongs to printed static abilities");
 let restored=ironsmith_compiled_artifact::CompiledCardArtifact::from_json(&artifact.to_json().unwrap()).unwrap();
 [direct,ironsmith_runtime_catalog::artifact_materializer::materialize_artifact(&restored).unwrap()]
}
fn index(def:&CardDefinition)->usize{def.abilities.iter().position(|a|matches!(&a.kind,ironsmith::AbilityKind::Static(s) if matches!(s.pregame_action_kind(),Some(ironsmith::static_abilities::PregameActionKind::ChosenOutsideGame(_))))).unwrap()}
fn make_deck(g:&mut GameState,valid:bool)->Vec<PrintedStartingDeckCard>{
 let mut evidence=Vec::new();
 for (kind,text) in [("Land",""),("Artifact","Put a +1/+1 counter on target creature."),("Artifact",if valid{"Harmonize."}else{"Draw a card."})]{
  let def=ironsmith_compiler_runtime::compile_to_runtime_definition("Starting deck memory",&format!("Type: {kind}"),false).unwrap();
  let object=g.create_object_from_definition(&def,A,Zone::Library);
  evidence.push(PrintedStartingDeckCard{object,original_printed_rules_text:text.into()});
 }
 evidence
}
