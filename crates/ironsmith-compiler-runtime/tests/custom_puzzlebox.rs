//! Per-source command-zone setup and exact persistent chosen-card consumption.
#[path="custom_final_next_wave_support.rs"] mod source_routes;
#[test]
fn incomplete_status_sequence_cannot_be_admitted_as_a_paid_activation(){
 for text in [
  "Type: Conspiracy\n{0}: Remove the locked status from this card in the command zone, then.",
  "Type: Conspiracy\n{0}: If this card has the locked status, remove the locked status from this card in the command zone, then.",
 ]{
  let input=serde_json::json!({"name":"Incomplete status sequence","executable_text":text});
  assert!(source_routes::definitions(&input).is_err(),"trailing then must not silently discard a claimed paid instruction");
 }
}
