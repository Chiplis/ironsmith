//! Whole actor/consumer source admission is independent of formal matched-name inventories.
#[path="custom_final_next_wave_support.rs"] mod source_support;
fn whole_sources(file:&str,keyword:Option<&str>,expected_keys:&[&str]){
 let expected=expected_keys.len();
 let path=format!("{}/../../fixtures/custom_mechanics/{file}",env!("CARGO_MANIFEST_DIR"));
 let fixture:serde_json::Value=serde_json::from_str(&std::fs::read_to_string(&path).unwrap_or_else(|error|panic!("missing preserved cohort {file}: {error}"))).unwrap();
 let mut keys=std::collections::BTreeSet::new();let mut records=0;let mut passed=0;let mut errors=Vec::new();
 for row in fixture["mechanics"].as_array().unwrap(){
  if keyword.is_some_and(|keyword|row["keyword"].as_str()!=Some(keyword)){continue;}
  for card in row["representative_cards"].as_array().unwrap(){
   records+=1;let key=card["source_card_key"].as_str().or_else(||card["id"].as_str()).expect("exact physical key").trim_start_matches("msem:");
   assert!(keys.insert(key.to_owned()),"duplicate physical source {key} in {file}");let label=format!("{file} / {} / {key}",row["id"]);
   let result=std::panic::catch_unwind(std::panic::AssertUnwindSafe(||source_support::linked_definitions(card)));
   match result {
    Ok(Ok(faces))=>{let original_faces=card["source_faces"].as_array().map_or(1,Vec::len);if faces.len()!=original_faces{errors.push(format!("{label}: expected {original_faces} original faces, got {}",faces.len()));}else{for pair in faces { assert_eq!(ironsmith_text::compiled_text_lines(&pair[0]),ironsmith_text::compiled_text_lines(&pair[1]),"{label}"); }passed+=1;}}
    Ok(Err(error))=>errors.push(format!("{label}: {error}")),Err(_)=>errors.push(format!("{label}: compiler panic (see source diagnostic)"))
   }
  }
 }
 assert_eq!(records,expected,"original actor+consumer records");assert_eq!(keys.len(),expected,"exact physical key union");
 assert_eq!(keys,expected_keys.iter().map(|key|key.to_string()).collect::<std::collections::BTreeSet<_>>(),"exact source inventory must match producer+consumer proof");
 assert!(errors.is_empty(),"{} strict whole-source failures ({passed}/{expected} passed):\n{}",errors.len(),errors.join("\n"));
}
#[test]fn all_three_realm_sources_including_favor_abilities(){whole_sources("msem-realm-category.json",None,&["Hinode, Glorious Peak_MSC", "Lorilyf, Home-Tree_HZN", "Realms of the Goliaths_OTH"]);}
