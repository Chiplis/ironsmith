//! Complete frozen-corpus ownership scope; availability is not gameplay certification.
#[path="custom_final_next_wave_support.rs"] mod source;
use ironsmith::CardDefinition;
use serde_json::Value;
fn wire(definition:CardDefinition)->Result<Value,String>{
 let definition=ironsmith_runtime_catalog::artifact_materializer::encode_runtime_definition(definition).map_err(|error|format!("complete typed encoding: {error:?}"))?;
 serde_json::to_value(definition).map_err(|error|error.to_string())
}
