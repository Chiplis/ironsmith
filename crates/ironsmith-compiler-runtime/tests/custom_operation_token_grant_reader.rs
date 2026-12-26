//! Complete ordinary quoted abilities under an explicit operation scope.
#[path="custom_final_next_wave_support.rs"] mod source_support;
#[test]
fn unread_child_is_not_accepted_as_a_complete_token_grant(){
 let text="Type: Creature\nPower/Toughness: 3/3\nAs you perform the forge bundle action, tokens you create gain \"Whenever this creature deals combat damage to a player, perform an undefined database operation.\"";
 assert!(ironsmith_compiler_runtime::compile_to_artifact("Rejected scoped grant",text,false).is_err());
}
