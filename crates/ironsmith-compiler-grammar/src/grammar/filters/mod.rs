use winnow::Parser;
use winnow::combinator::alt;

use super::super::activation_and_restrictions::activated_line_core::parse_named_number;
use super::super::keyword_static::parse_pt_modifier;
use super::super::lexer::OwnedLexToken;
use super::super::object_filters::{
    parse_attached_reference_or_another_disjunction, parse_object_filter_lexed, push_unique,
    set_has, slice_has,
};
use super::super::util::{
    FilterKeywordListConnective, apply_filter_keyword_constraint, comparison_to_at_least_threshold,
    comparison_to_strict_at_least_threshold, comparison_to_value_comparison_operator, is_article,
    is_demonstrative_object_head, is_non_outlaw_word, is_outlaw_word, is_permanent_type,
    is_source_reference_words, non_article_token_word_refs, non_article_word_refs,
    parse_alternative_cast_words, parse_card_type, parse_color,
    parse_filter_keyword_constraint_list_words, parse_filter_keyword_constraint_words,
    parse_greater_than_or_equal_quantity_prefix, parse_less_than_or_equal_quantity_prefix,
    parse_mana_symbol_word_flexible, parse_non_color, parse_non_subtype, parse_non_supertype,
    parse_non_type, parse_number, parse_number_word_u32, parse_quantity_comparison_prefix,
    parse_subtype_flexible, parse_subtype_word, parse_supertype_word, parse_unsigned_pt_word,
    parse_zone_word, push_outlaw_subtypes, source_reference_surface_for_words,
    strip_leading_article_word_refs, this_source_surface_for_words, trim_commas, word_refs_except,
};
use super::primitives::{self, TokenWordView, split_lexed_slices_on_and, split_lexed_slices_on_or};
use super::values::parse_mana_symbol;
use crate::cards::builders::{
    CardTextError, PlayerAst, PredicateAst, TagKey, TurnHistoryPredicateAst,
};
use crate::color::{Color, ColorSet};
use crate::effect::Value;
use crate::filter::TaggedObjectConstraint;
use crate::grammar::shared_util::value_semantics::parse_filter_comparison_tokens;
use crate::mana::ManaSymbol;
use crate::target::{
    ObjectFilter, ObjectRef, PlayerFilter, SourceReferenceSurface, TaggedOpbjectRelation,
    TargetabilityConstraint,
};
use crate::types::{CardType, Subtype, Supertype};
use crate::zone::Zone;

mod chosen_type_references;
mod color_and_sticker_facts;
mod complete_mixed_target;
pub(crate) use complete_mixed_target::parse_complete_mixed_target_object_filter;
mod counter_constraints;
mod decorations;
mod domain_unions;
pub use domain_unions::{
    parse_branch_scoped_object_filter_union_lexed, parse_domain_union_object_filter_lexed,
    parse_elided_shared_domain_union, parse_repeated_selector_domain_union_lexed,
    parse_subtype_color_shared_card_union_lexed,
};
mod extremum;
mod meld_and_special_subjects;
mod live_name_relations;
pub(crate) use live_name_relations::parse_live_name_relation;
mod naming_and_reference;
mod player_relations;
mod predicate_phrases;
pub mod reference_tag_stage;
mod reference_tag_word_facts;
mod simple;
pub mod spell_filters;

pub(super) use chosen_type_references::*;
use color_and_sticker_facts::*;
pub use extremum::{parse_extremum_object_filter_lexed, parse_extremum_object_filter_words};
pub(super) use meld_and_special_subjects::*;
use naming_and_reference::*;
pub(crate) use naming_and_reference::parse_source_number_spell_axes;
use player_relations::*;
pub(crate) use player_relations::split_trailing_counters_put_on_this_turn_clause;
pub(crate) use player_relations::{
    render_display_token_slice, source_noun_case_display, this_source_noun_surface,
};
pub(super) use predicate_phrases::*;
pub use predicate_phrases::{
    WinnowAtom as PermissionAtom, WinnowCaptureKind as PermissionCaptureKind,
    WinnowCaptureRole as PermissionCaptureRole, WinnowSequence as PermissionSequence,
    parse_intrinsic_source_counter_condition,
    parse_source_keyword_condition_filter as parse_source_keyword_condition_filter_lexed,
    parse_there_are_source_counters_at_least_predicate,
};

pub fn parse_condition_predicate_lexed(
    tokens: &[OwnedLexToken],
) -> Result<PredicateAst, CardTextError> {
    predicate_phrases::parse_predicate(tokens)
}

pub fn parse_condition_predicate_lexed_with_context(
    context: crate::parse_context::ParseContextView<'_>,
    tokens: &[OwnedLexToken],
) -> Result<PredicateAst, CardTextError> {
    let normalized = crate::util::normalize_source_reference_tokens_with_context(context, tokens)?;
    predicate_phrases::parse_predicate(&normalized)
}
pub(super) use reference_tag_stage::*;

pub use counter_constraints::{
    intern_counter_name, parse_counter_type_from_tokens, parse_counter_type_lex_token,
    parse_counter_type_word, parse_counter_type_words, parse_filter_counter_constraint_words,
    preserve_filter_counter_constraint_surface_tokens,
    preserve_filter_counter_constraint_surface_words,
};
pub use decorations::{
    FilterTailDecoration,
    apply_filter_tail_decoration, apply_parity_filter_phrases, parse_filter_distinct_names_tokens,
    parse_filter_lexed_envelope, parse_filter_tail_decoration_split_words,
    parse_filter_tail_decoration_tokens, parse_filter_word_envelope,
    strip_not_on_battlefield_or_stack_phrase, strip_not_on_battlefield_phrase,
    trim_vote_winner_suffix,
};
pub use meld_and_special_subjects::parse_same_color_mana_spent_to_cast_predicate;
pub use reference_tag_stage::{
    apply_supertype_or_mana_capability_union, is_attack_destination_relation,
    parse_object_filter_with_grammar_entrypoint_lexed,
};
pub use simple::{
    parse_filter_face_state_words, parse_simple_object_filter_lexed,
    parse_simple_object_filter_words, preserve_branch_scoped_card_type_union,
};
pub use spell_filters::{
    parse_object_filter_with_grammar_entrypoint, parse_spell_filter_with_grammar_entrypoint,
    parse_spell_filter_with_grammar_entrypoint_lexed, spell_filter_union,
};
