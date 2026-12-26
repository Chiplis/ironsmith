//! Atomic as-transform characteristics from complete preserved source faces.
#[path="custom_final_next_wave_support.rs"] mod source_support;
#[path="cf8_p08/play.rs"] mod play;
use ironsmith::{CardDefinition, GameState, ObjectId, Zone};
use ironsmith::effects::{EffectContext, execute_effect};
use ironsmith::object::CounterType;
use ironsmith::color::{Color, ColorSet};
use ironsmith::mana::ManaSymbol;

fn source(key:&str)->serde_json::Value {
    let fixture:serde_json::Value=serde_json::from_str(include_str!("../../../fixtures/custom_mechanics/msem-final-real-source-next-wave.json")).unwrap();
    fixture["mechanics"].as_array().unwrap().iter().flat_map(|row|row["representative_cards"].as_array().unwrap())
        .find(|card|card["source_card_key"]==key).unwrap().clone()
}
fn linked(game:&mut GameState,source:&serde_json::Value,route:usize)->CardDefinition {
    let faces=source_support::linked_definitions(source).unwrap();
    for pair in &faces {game.register_linked_face_definition(&pair[route]);}
    faces[0][route].clone()
}
fn transform(game:&mut GameState,id:ObjectId)->ironsmith::effect::EffectOutcome {
    execute_effect(game,&ironsmith::Effect::new(ironsmith::effects::TransformEffect::source()),
        &mut EffectContext::new_default(id,play::A)).unwrap()
}
