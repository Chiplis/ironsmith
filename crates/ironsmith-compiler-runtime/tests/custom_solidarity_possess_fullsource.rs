//! Exact full sources, independent compiler/artifact routes and real resolution paths.
mod custom_final_next_wave_support;
use ironsmith::{CardDefinition,GameState,PlayerId,ObjectId,Zone};
use ironsmith::decision::SelectFirstDecisionMaker;
use ironsmith::effects::{execute_effect,EffectContext};
const A:PlayerId=PlayerId(0);const B:PlayerId=PlayerId(1);
fn fixture(family:&str)->serde_json::Value { serde_json::from_str(match family {
 "Solidarity"=>include_str!("../../../fixtures/custom_mechanics/revolution-solidarity-complete.json"),
 "Possess"=>include_str!("../../../fixtures/custom_mechanics/revolution-possess-complete.json"), _=>unreachable!()
}).unwrap() }
fn source(family:&str,name:&str)->serde_json::Value {fixture(family)["mechanics"][0]["representative_cards"].as_array().unwrap().iter().find(|c|c["name"]==name).unwrap().clone()}
fn definitions(family:&str,name:&str)->[CardDefinition;2]{custom_final_next_wave_support::definitions(&source(family,name)).unwrap_or_else(|e|panic!("{name}: {e}"))}
fn body(game:&mut GameState,owner:PlayerId,types:&str)->ObjectId{
 let d=ironsmith_compiler_runtime::compile_to_runtime_definition("Independent attacker",&format!("Type: Creature — {types}\nPower/Toughness: 2/2"),false).unwrap();game.create_object_from_definition(&d,owner,Zone::Battlefield)
}
fn queue_attack(game:&mut GameState,attacker:ObjectId,defender:PlayerId){
 let mut combat=ironsmith::combat_state::CombatState::default();combat.attackers.push(ironsmith::combat_state::AttackerInfo{creature:attacker,target:ironsmith::combat_state::AttackTarget::Player(defender)});
 let declaration=std::sync::Arc::from(combat.attackers.clone());game.combat=Some(combat);game.invalidate_continuous_state_public();
 game.queue_trigger_event(Default::default(),ironsmith::triggers::TriggerEvent::new(ironsmith::events::CreatureAttackedEvent::new(attacker,ironsmith::events::AttackEventTarget::Player(defender)).with_declared_attackers(declaration),Default::default()));
}
fn stack_triggers(game:&mut GameState)->usize{
 let mut q=ironsmith::triggers::TriggerQueue::new();let mut dm=SelectFirstDecisionMaker;
 ironsmith::game_loop::drain_pending_trigger_events_with_dm(game,&mut q,&mut dm).unwrap();let n=q.entries.len();ironsmith::game_loop::put_triggers_on_stack_with_dm(game,&mut q,&mut dm).unwrap();n
}
fn resolve_all(game:&mut GameState){while !game.stack.is_empty(){ironsmith::game_loop::resolve_stack_entry_with(game,&mut SelectFirstDecisionMaker).unwrap().expect_complete();}}
fn banners(game:&GameState,owner:PlayerId)->Vec<ObjectId>{game.battlefield.iter().copied().filter(|id|game.object(*id).is_some_and(|o|o.name.as_str()=="Solidarity"&&game.controller_of(o)==owner)).collect()}
