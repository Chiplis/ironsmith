//! Explicit mode boundaries compose with an optional program and outer siblings.
fn compile(text: &str) -> ironsmith_compiler::cards::CardDefinition {
    let builder = ironsmith_compiler::CardDefinitionBuilder::new(ironsmith_core::CardId::new(), "Modal scope witness");
    let (result, loss) = ironsmith_compiler::parse_loss::capture(|| ironsmith_compiler::word_claims::with_enforcement_options(true, true, || ironsmith_compiler::CompilerFacade::new().compile_definition(builder, text, ironsmith_compiler::CompilePolicy { allow_unsupported: false })));
    assert!(!loss.is_lossy(), "{}", loss.reasons_text());
    result.unwrap().definition
}
