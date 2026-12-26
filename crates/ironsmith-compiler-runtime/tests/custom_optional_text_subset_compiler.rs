//! Every optional text subset is a compiled program, independent of keyword names.
use ironsmith_core::ability_model::AbilityKind;
use ironsmith_core::StaticAbilityPayload;
fn compile(text:&str)->ironsmith_compiler::cards::CardDefinition {
 let builder=ironsmith_compiler::CardDefinitionBuilder::new(ironsmith_core::CardId::new(),"Finite text witness");
 let (result,loss)=ironsmith_compiler::parse_loss::capture(||ironsmith_compiler::word_claims::with_enforcement_options(true,true,||ironsmith_compiler::CompilerFacade::new().compile_definition(builder,text,ironsmith_compiler::CompilePolicy{allow_unsupported:false})));
 assert!(!loss.is_lossy(),"{}",loss.reasons_text());result.unwrap().definition
}
const MARKER:&str="For each time you pay this spell's optional additional cost, remove one bracketed text fragment from it.";
#[test]
fn generic_repeatable_optional_cost_prefix_accepts_mana_discard_life_and_sacrifice(){
 for payment in ["{1}","Discard a card","Pay 3 life","Sacrifice a creature"]{
 let definition=compile(&format!("Type: Sorcery\nAs you cast this spell, you may pay the following additional cost any number of times: {payment}.\nYou gain 1 life."));
 assert_eq!(definition.optional_costs.len(),1);assert!(definition.optional_costs[0].repeatable);
 }
}
#[test]
fn incomplete_and_excessive_fragment_documents_are_rejected_before_enumeration(){
 let cost="As you cast this spell, you may pay the following additional cost any number of times: {1}.";
 for body in ["Draw [a card.","Draw a card]."]{
 let text=format!("Type: Sorcery\n{cost}\n{MARKER}\n{body}");let builder=ironsmith_compiler::CardDefinitionBuilder::new(ironsmith_core::CardId::new(),"Malformed text");assert!(ironsmith_compiler::CompilerFacade::new().compile_definition(builder,text,ironsmith_compiler::CompilePolicy::default()).is_err());
 }
 let text=format!("Type: Sorcery\n{cost}\n{MARKER}\n{}",(0..13).map(|_|"[You gain 1 life.]").collect::<Vec<_>>().join(" "));let builder=ironsmith_compiler::CardDefinitionBuilder::new(ironsmith_core::CardId::new(),"Resource limit");assert!(ironsmith_compiler::CompilerFacade::new().compile_definition(builder,text,ironsmith_compiler::CompilePolicy::default()).is_err());
}
