//! Exact local payment and counter-kind result composition for source programs.
#[test]
fn amount_life_paid_never_binds_ordinary_loss_or_unrelated_x() {
 for prefix in ["You lose 3 life.","Choose a number.","You gain 3 life."] {
  let text=format!("Type: Sorcery\n{prefix} Create an X/X black Demon creature token, where X is the amount of life paid.");
  assert!(ironsmith_compiler_runtime::compile_to_runtime_definition("Unpaid source",&text,false).is_err(),"{prefix}");
 }
}
