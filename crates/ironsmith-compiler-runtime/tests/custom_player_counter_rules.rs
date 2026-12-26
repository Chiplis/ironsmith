//! Source-defined player counter meanings use ordinary persistent rules.
use ironsmith::{CardDefinition,Effect,GameState,PlayerId,Zone};
use ironsmith::effects::{EffectContext,ResolvedTarget,execute_effect};
use ironsmith_compiled_artifact::CompiledCardArtifact;
const A:PlayerId=PlayerId(0);const B:PlayerId=PlayerId(1);
fn definitions(kind:&str)->[CardDefinition;2] {
 let text=format!("Type: Sorcery\nTarget player gets three {kind} counters. Register a persistent rule named \"{kind} player counter meaning\" for that player with event condition \"You have one or more {kind} counters and it's the first main phase of the turn\" and ability \"At the beginning of each of your main phases, For each {kind} counter on you, do the following: Mill a card. If a nonland card was milled this way, you lose 1 life and remove a {kind} counter from yourself.\"");
 let (result,loss)=ironsmith_compiler::parse_loss::capture(||ironsmith_compiler::word_claims::with_enforcement_options(true,true,||ironsmith_compiler_runtime::compile_to_artifact("Tavo",&text,false)));
 assert!(!loss.is_lossy(),"{}",loss.reasons_text());let (artifact,direct)=result.unwrap();let restored=CompiledCardArtifact::from_json(&artifact.to_json().unwrap()).unwrap();assert_eq!(artifact,restored);
 [direct,ironsmith_runtime_catalog::artifact_materializer::materialize_artifact(&restored).unwrap()]
}
fn event(player:PlayerId)->ironsmith::triggers::TriggerEvent {
 ironsmith::triggers::TriggerEvent::new_with_provenance(ironsmith::events::phase::BeginningOfPrecombatMainPhaseEvent::new(player),Default::default())
}
fn ready(game:&mut GameState,player:PlayerId,ordinal:u32) {game.turn.active_player=player;game.turn.phase=ironsmith::game_state::Phase::FirstMain;game.turn.step=None;game.turn_store.main_phases_started_this_turn=ordinal;}
