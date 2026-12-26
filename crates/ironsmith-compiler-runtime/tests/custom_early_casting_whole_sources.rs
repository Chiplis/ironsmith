//! Complete preserved physical bodies; missing materialization is a failure, never a skipped source.
#[path="custom_final_next_wave_support.rs"] mod source_support;
fn collect(family:&str,expected:&[&str]){
 let fixture:serde_json::Value=serde_json::from_str(include_str!("../../../fixtures/custom_mechanics/msem-early-casting-whole-sources.json")).unwrap();
 let cards=fixture["mechanics"].as_array().unwrap().iter().filter(|row|row["family"]==family).flat_map(|row|row["representative_cards"].as_array().unwrap()).collect::<Vec<_>>();
 let actual=cards.iter().map(|card|card["id"].as_str().unwrap()).collect::<std::collections::BTreeSet<_>>();
 let expected=expected.iter().copied().collect::<std::collections::BTreeSet<_>>();assert_eq!(actual,expected,"whole physical source equation for {family}");assert_eq!(cards.len(),actual.len(),"no duplicate physical source in one family");
 let mut failures=Vec::new();
 for card in cards {
  let key=card["id"].as_str().unwrap();
  match source_support::linked_definitions(card){
   Err(error)=>failures.push(format!("{key}: {error}")),
   Ok(pairs)=>{
    assert_eq!(pairs.len(),card["source_faces"].as_array().unwrap().len(),"every original linked face of {key} remains present");
    for [direct,artifact] in pairs {
     assert!(!ironsmith::cards::generated_definition_has_unimplemented_content(&direct),"native unsupported content: {key}");
     assert!(!ironsmith::cards::generated_definition_has_unimplemented_content(&artifact),"artifact unsupported content: {key}");
     assert_eq!(ironsmith_text::compiled_text_lines(&direct),ironsmith_text::compiled_text_lines(&artifact),"independent native/artifact program surfaces differ: {key}");
    }
   }
  }
 }
 assert!(failures.is_empty(),"{} whole-source admission failures for {family}:\n{}",failures.len(),failures.join("\n"));
}
#[test]
fn all_infiltrate_physical_sources_preserve_their_whole_bodies_on_independent_routes(){
 collect("infiltrate",&[
  "msem:Captain of the Exiled_TWR",
  "msem:Cauldish Hookblade_TWR",
  "msem:Exile's Vanguard_TWR",
  "msem:Exiled Warband_TWR",
  "msem:Ferris's Crewmate_TWR",
  "msem:Hand of the Exiled_TWR",
  "msem:Helene, Steel of the Exiled_TWR",
  "msem:Merciless Exiled_TWR",
  "msem:Poacher's Bounty_OTH",
  "msem:Rapscallion Duo_TWR",
 ]);
}
#[test]
fn all_motivate_physical_sources_preserve_their_whole_bodies_on_independent_routes(){
 collect("motivate",&[
  "msem:Althestran Oathsworn_TOW",
  "msem:Celestian Crusader_TOW",
  "msem:Frontline Commander_TOW",
  "msem:General Merthilios_TOW",
  "msem:Goriana Battlechief_TOW",
  "msem:Goriana Naturalist_TOW",
  "msem:Goriana Tactician_TOW",
  "msem:Imposing Bulkvine_TOW",
  "msem:Loxodon Battlepriest_TOW",
  "msem:Merthilios' Escort_TOW",
  "msem:Nroxi Beastmaster_TOW",
  "msem:Rampaging Tremorwurm_TOW",
  "msem:Valtrian Cavalier_TOW",
  "msem:Warchief of the Goriana_OTH",
 ]);
}
