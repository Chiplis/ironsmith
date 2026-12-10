//! The compiler: Oracle text in, runtime card definition out.
//!
//! This crate owns no phase. It composes them — recognition in
//! `ironsmith-compiler-grammar`, lowering in `ironsmith-compiler-lowering` —
//! and is the only place that may name both. That is what keeps the phase
//! graph a line rather than a cycle: neither phase crate can reach the other,
//! so the pipeline can only be assembled here.

#![allow(ambiguous_glob_reexports)]

pub mod canonical_pipeline;
pub mod compiler_pipeline;
#[cfg(test)]
mod lowering_tests;
pub mod facade;
mod supplied_definitions;
pub use supplied_definitions::{compile_supplied_card_definition,compile_supplied_card_definition_bundle,SuppliedCardDefinitionSource,SuppliedCardDefinitionBundle};
pub mod pipeline;

pub use ironsmith_compiler_grammar::*;
pub use ironsmith_compiler_lowering::{
    CardDefinitionBuilder, battlefield_entry_counter_fusion, card_builders, card_tokens, cards,
    compile_support, condition_antecedent, effect_pipeline, lower, lowering, lowering_support,
    runtime_static_ability_helpers, with_custom_tokens, with_supplied_card_definitions, supplied_card_definition_named,
};

pub use facade::{
    CompilePolicy, CompiledCardText, CompilerBackend, CompilerCompileRequest, CompilerFacade,
    CompilerSourceDocument,
};
pub use pipeline::{LoweringPipeline, PostpassProcessor};

pub fn compile_card_text_with_policy(
    builder: CardDefinitionBuilder,
    text: impl Into<String>,
    allow_unsupported: bool,
) -> Result<facade::CompiledCardText<CardDefinition>, CardTextError> {
    let text = ironsmith_compiler_source::join_parenthetical_line_breaks(text.into());
    let surface_text = text.clone();
    // One vocabulary scope per compiled card: subtypes its own type line
    // declares (CR 205.3) are readable in its rules text, and never leak.
    ironsmith_core::custom_subtypes::with_compilation_scope(move || util::with_cached_parser_trace(move || {
        let mut context =
            parse_context_for_builder(&builder.card_builder, &text, allow_unsupported);
        compiler_pipeline::parse_text_with_annotations_lowered_with_facts_context(
            &mut context,
            builder,
            text,
        )
        .map(|lowered| {
            let mut definition = lowered.definition;
            definition.comma_surfaces =
                ironsmith_core::comma_surface::record_comma_surfaces(
                    &surface_text,
                );
            // Metadata lines ("Type: Legendary Planeswalker — Chandra") are
            // not rules text naming the card.
            let rules_text = surface_text
                .lines()
                .filter(|line| {
                    !matches!(ironsmith_compiler_source::parse_metadata_line(line), Ok(Some(_)))
                })
                .collect::<Vec<_>>()
                .join("\n");
            definition.oracle_short_name = ironsmith_compiler_grammar::util::record_oracle_short_self_name(
                &definition.card.name,
                &rules_text,
            );
            facade::CompiledCardText {
                definition,
                annotations: lowered.annotations,
            }
        })
    }))
}

pub fn compile_card_text(
    builder: CardDefinitionBuilder,
    text: impl Into<String>,
    allow_unsupported: bool,
) -> Result<facade::CompiledCardText<CardDefinition>, CardTextError> {
    compile_card_text_with_policy(builder, text, allow_unsupported)
}

pub fn parse_card_text(
    builder: CardDefinitionBuilder,
    text: impl Into<String>,
) -> Result<CardDefinition, CardTextError> {
    compile_card_text(builder, text, false).map(|compiled| compiled.definition)
}

pub fn parse_card_text_allow_unsupported(
    builder: CardDefinitionBuilder,
    text: impl Into<String>,
) -> Result<CardDefinition, CardTextError> {
    compile_card_text(builder, text, true).map(|compiled| compiled.definition)
}

/// Parsing a card's text from a builder.
///
/// Parsing is the whole pipeline — recognition then lowering — so it is not
/// something the definition builder can do by itself. This restores the
/// convenience for callers that already have the assembled compiler in scope,
/// without putting a pipeline call back inside the builder.
pub trait ParseCardText: Sized {
    fn parse_text(self, text: impl Into<String>) -> Result<CardDefinition, CardTextError>;

    fn parse_text_allow_unsupported(
        self,
        text: impl Into<String>,
    ) -> Result<CardDefinition, CardTextError>;
}

impl ParseCardText for CardDefinitionBuilder {
    fn parse_text(self, text: impl Into<String>) -> Result<CardDefinition, CardTextError> {
        parse_card_text(self, text)
    }

    fn parse_text_allow_unsupported(
        self,
        text: impl Into<String>,
    ) -> Result<CardDefinition, CardTextError> {
        parse_card_text_allow_unsupported(self, text)
    }
}

pub use ironsmith_compiler_grammar::with_custom_subtypes;
pub use ironsmith_core::custom_subtypes::CustomSubtypeDefinition;
