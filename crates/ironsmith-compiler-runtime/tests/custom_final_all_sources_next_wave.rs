//! Complete physical sources; independent native/artifact routes preserve every sibling.
#[path = "custom_final_next_wave_support.rs"]
mod source_support;
// Native Effect::PartialEq deliberately compares executor Arc identity, not
// independently constructed executable programs. Compare complete typed wire
// definitions instead: every numeric identity, program, cost, target and source
// metadata field remains present; no ID or semantic field is discarded.
fn canonical_source(definition: ironsmith::CardDefinition) -> Result<serde_json::Value, String> {
    let wire=ironsmith_runtime_catalog::artifact_materializer::encode_runtime_definition(definition)
        .map_err(|error|format!("canonical runtime encoding: {error:?}"))?;
    serde_json::to_value(wire).map_err(|error|error.to_string())
}
fn source_deltas(left:&serde_json::Value,right:&serde_json::Value)->Vec<String>{
    fn walk(path:&str,left:&serde_json::Value,right:&serde_json::Value,out:&mut Vec<String>){
        if left==right || out.len()>=8{return;}
        match(left,right){
            (serde_json::Value::Object(a),serde_json::Value::Object(b))=>{
                let keys:std::collections::BTreeSet<_>=a.keys().chain(b.keys()).collect();
                for key in keys{match(a.get(key),b.get(key)){
                    (Some(a),Some(b))=>walk(&format!("{path}/{key}"),a,b,out),
                    _=>out.push(format!("{path}/{key}: field presence differs")),
                }if out.len()>=8{break;}}
            },
            (serde_json::Value::Array(a),serde_json::Value::Array(b))=>{
                if a.len()!=b.len(){out.push(format!("{path}: array length {} != {}",a.len(),b.len()));}
                for (index,(a,b)) in a.iter().zip(b).enumerate(){walk(&format!("{path}/{index}"),a,b,out);if out.len()>=8{break;}}
            },
            _=>out.push(format!("{path}: direct={} artifact={}",left.to_string().chars().take(240).collect::<String>(),right.to_string().chars().take(240).collect::<String>())),
        }
    }
    let mut out=Vec::new();walk("$",left,right,&mut out);out
}
#[test]
fn canonical_parity_erases_only_executor_pointer_identity_and_detects_semantic_deltas(){
    let input=serde_json::json!({"name":"Parity witness","executable_text":"Type: Sorcery\nDraw a card."});
    let [direct,artifact]=source_support::definitions(&input).unwrap();
    assert_ne!(direct.spell_effect,artifact.spell_effect,"independent runtime executors intentionally have different allocation identity");
    let left=canonical_source(direct).unwrap();let right=canonical_source(artifact).unwrap();
    assert_eq!(left,right,"same complete typed source program must survive independent routes");
    let mut changed=input;changed["executable_text"]=serde_json::json!("Type: Sorcery\nDraw two cards.");
    let [changed,_]=source_support::definitions(&changed).unwrap();
    let mut changed=canonical_source(changed).unwrap();
    // Reuse the original printed-card record only for this deliberate negative
    // witness: its effect must still differ after allocation identity is gone.
    changed["card"]=left["card"].clone();
    let deltas=source_deltas(&left,&changed);
    assert!(!deltas.is_empty());
    assert!(deltas.iter().any(|delta|delta.contains("spell_effect")),"draw quantity must remain observable: {deltas:?}");
    let mut identity=left.clone();identity["card"]["id"]=serde_json::json!(999999);
    assert!(!source_deltas(&left,&identity).is_empty(),"numeric card identity must never be normalized away");
}
