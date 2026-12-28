//! Recipient-local turn prevention budgets are distinct from per-event absorb.
use ironsmith::{GameState, PlayerId, Zone};
#[path="custom_final_next_wave_support.rs"] mod level_source_support;
#[test]
fn named_source_trigger_in_level_band_keeps_the_enclosing_source_and_range() {
 for name in ["Level-band witness", "Another named permanent"] {
  let input=serde_json::json!({"name":name,"executable_text":format!("Type: Creature\nPower/Toughness: 2/2\nLEVEL 3+\nWhenever {name} deals combat damage to a player, draw a card.\n7/7")});
  for definition in level_source_support::definitions(&input).unwrap() {
   for level in [0,2,3,4] {
    let mut game=GameState::new(vec!["A".into(),"B".into()],20);let a=PlayerId(0);
    let source=game.create_object_from_definition(&definition,a,Zone::Battlefield);
    if level>0{game.add_counters(source,ironsmith::CounterType::Level,level).unwrap();}
    let triggers=game.current_abilities(source).unwrap().iter().filter(|ability|matches!(&ability.kind,ironsmith::AbilityKind::Triggered(_))).count();
    assert_eq!(triggers,usize::from(level>=3),"{name}: level {level}");
    assert_eq!(game.calculated_power(source),Some(if level>=3{7}else{2}));
   }
  }
 }
}
