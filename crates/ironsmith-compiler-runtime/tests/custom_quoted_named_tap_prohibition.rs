//! Full public nested-token route, strict claims and exact typed label ownership.
use ironsmith::{GameState,PlayerId,Zone};
use ironsmith::effects::{EffectContext,execute_effect};
#[test]
fn unsupported_sibling_text_is_not_claimed_as_part_of_the_payment_name(){
 let text="Type: Sorcery\nCreate a 1/1 black Elemental creature token with \"This creature can't be tapped to pay the generic tap payment named cadence. Invent an unrelated action.\"";
 assert!(ironsmith_compiler::word_claims::with_enforcement_options(true,true,||ironsmith_compiler_runtime::compile_to_runtime_definition("No blanket claims",text,false)).is_err());
}
