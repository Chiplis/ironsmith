//! Complete fourteen-family physical input, independent routes and whole typed transport.
//! Parent materializes the preserved source input; every missing source stays a failure.
#[path = "custom_final_next_wave_support.rs"]
mod source;
use serde_json::Value;
fn wire(definition: ironsmith::CardDefinition) -> Result<Value,String> {
 let definition=ironsmith_runtime_catalog::artifact_materializer::encode_runtime_definition(definition)
  .map_err(|error|format!("complete runtime encoding: {error:?}"))?;
 serde_json::to_value(definition).map_err(|error|error.to_string())
}
