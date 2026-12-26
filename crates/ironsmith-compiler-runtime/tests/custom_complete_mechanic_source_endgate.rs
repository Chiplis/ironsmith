//! Universal source completeness/strict compiler/artifact gate. Gameplay remains separately required.
#[path = "custom_final_next_wave_support.rs"]
mod source_support;
use serde_json::Value;
use std::collections::{BTreeMap,BTreeSet};
use std::path::{Path,PathBuf};
fn root()->PathBuf{Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")}
fn json(path:&Path)->Result<Value,String>{let text=std::fs::read_to_string(path).map_err(|e|format!("{}: {e}",path.display()))?;serde_json::from_str(&text).map_err(|e|format!("{}: {e}",path.display()))}
fn manifest()->Result<Value,String>{let path=std::env::var_os("IRONSMITH_CUSTOM_SOURCE_ENDGATE_MANIFEST").map(PathBuf::from).unwrap_or_else(||root().join("fixtures/custom_mechanics/custom-source-endgate.json"));json(&path)}
fn string<'a>(v:&'a Value,k:&str)->Result<&'a str,String>{v[k].as_str().ok_or_else(||format!("missing string {k}"))}
fn array<'a>(v:&'a Value,k:&str)->Result<&'a Vec<Value>,String>{v[k].as_array().ok_or_else(||format!("missing array {k}"))}
fn corpus_record<'a>(corpus:&'a Value,key:&str)->Result<&'a Value,String>{array(corpus,"cards")?.iter().find(|c|c["key"].as_str()==Some(key)).ok_or_else(||format!("authoritative physical key missing: {key}"))}
fn immutable_fields(source:&Value,expected:&Value)->Result<(),String>{for(k,v)in expected.as_object().ok_or("immutable source fields must be an object")?{if source.get(k)!=Some(v){return Err(format!("immutable original field changed: {k}"));}}Ok(())}
fn normalized_key(scope:&str,key:&str)->String{let bare=key.strip_prefix("revolution:").or_else(||key.strip_prefix("rev:")).or_else(||key.strip_prefix("msem:")).unwrap_or(key);format!("{scope}:{bare}")}
fn locate(fixture:&Value,case:&Value)->Result<Value,String>{
 let row=array(fixture,"mechanics")?.iter().find(|r|r["id"]==case["row_id"]).ok_or_else(||format!("canonical row {} missing",case["row_id"]))?;
 let key=string(case,"physical_key")?;let scope=key.split(':').next().ok_or("physical key lacks scope")?;
 let cards=array(row,"representative_cards")?;
 let matches:Vec<_>=cards.iter().filter(|c|c["source_card_key"].as_str().or_else(||c["id"].as_str()).is_some_and(|k|normalized_key(scope,k)==key)).collect();
 let card=matches.iter().find(|c|c["id"]==case["record_id"]).copied().or_else(||(matches.len()==1).then(||matches[0])).ok_or_else(||format!("missing/ambiguous canonical physical record {key}"))?;
 let source=if let Some(field)=case["nested_field"].as_str(){card.get(field).ok_or_else(||format!("independent clause missing: {field}"))?}else{card};
 immutable_fields(source,&case["immutable_original_fields"])?;Ok(source.clone())
}
fn parity_deltas(left:&Value,right:&Value)->Vec<String>{
 fn walk(path:&str,a:&Value,b:&Value,out:&mut Vec<String>){
  if a==b||out.len()>=8{return;}
  match(a,b){
   (Value::Object(a),Value::Object(b))=>{let keys:BTreeSet<_>=a.keys().chain(b.keys()).collect();for k in keys{match(a.get(k),b.get(k)){(Some(a),Some(b))=>walk(&format!("{path}/{k}"),a,b,out),_=>out.push(format!("{path}/{k}: field presence differs"))}if out.len()>=8{break;}}},
   (Value::Array(a),Value::Array(b))=>{if a.len()!=b.len(){out.push(format!("{path}: length {} != {}",a.len(),b.len()));}for(i,(a,b))in a.iter().zip(b).enumerate(){walk(&format!("{path}/{i}"),a,b,out);if out.len()>=8{break;}}},
   _=>out.push(format!("{path}: native={} artifact={}",a.to_string().chars().take(240).collect::<String>(),b.to_string().chars().take(240).collect::<String>())),
  }
 }
 let mut result=Vec::new();walk("$",left,right,&mut result);result
}
fn compile_case(source:Value,expected_faces:usize)->Result<usize,String>{
 let routes=source_support::linked_definitions(&source)?;
 if routes.len()!=expected_faces{return Err(format!("complete physical face count changed: expected {expected_faces}, got {}",routes.len()));}
 let mut failures=Vec::new();
 for(index,[direct,artifact])in routes.into_iter().enumerate(){
  let left=ironsmith_runtime_catalog::artifact_materializer::encode_runtime_definition(direct).map_err(|e|format!("face {index} native typed encoding: {e:?}"));
  let right=ironsmith_runtime_catalog::artifact_materializer::encode_runtime_definition(artifact).map_err(|e|format!("face {index} artifact typed encoding: {e:?}"));
  match(left,right){
   (Ok(a),Ok(b))=>match(serde_json::to_value(a),serde_json::to_value(b)){
    (Ok(a),Ok(b))if a==b=>{},
    (Ok(a),Ok(b))=>failures.push(format!("face {index}: complete typed native/artifact definition differs: {}",parity_deltas(&a,&b).join("; "))),
    (Err(e),_)|(_,Err(e))=>failures.push(format!("face {index}: full typed serialization: {e}")),
   },
   (Err(e),_)|(_,Err(e))=>failures.push(e),
  }
 }
 if failures.is_empty(){Ok(expected_faces)}else{Err(failures.join("\n"))}
}
