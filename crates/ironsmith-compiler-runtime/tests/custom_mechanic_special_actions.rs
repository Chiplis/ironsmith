//! Source-backed, direct/artifact parity for an independently described
//! face-down entry and its separate exile/cast permission.
use ironsmith_compiler_runtime::{compile_to_artifact, compile_to_runtime_definition};
use ironsmith_runtime_catalog::artifact_materializer::materialize_artifact;
#[path = "custom_final_next_wave_support.rs"] mod source_support;
