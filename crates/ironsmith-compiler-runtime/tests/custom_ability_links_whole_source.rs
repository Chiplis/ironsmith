//! Whole physical corpus equations and complete independent source programs.
#[path="custom_final_next_wave_support.rs"] mod source;
#[path="custom_typed_source_parity_support.rs"] mod parity;
use serde_json::Value;
use std::collections::BTreeSet;
fn root()->std::path::PathBuf {std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")}
fn read(path:&str)->Value {serde_json::from_str(&std::fs::read_to_string(root().join(path)).unwrap_or_else(|error|panic!("{path}: {error}"))).unwrap()}
