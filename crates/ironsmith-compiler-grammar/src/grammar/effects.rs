pub mod ability_loss_templates;
pub mod characteristic_assertions;
pub mod timed_draw_replacement;
use super::super::activation_and_restrictions::{
    normalize_cant_word_refs, parse_cant_restriction_clause, parse_cant_restrictions,
};
use super::super::grammar::structure::{
    IfClausePredicateSpec, split_if_clause_lexed, split_leading_result_prefix_lexed,
};
use super::super::lexer::{
    LexStream, LexedClause, OwnedLexToken, TokenKind, lex_line, parser_token_word_refs,
    render_token_slice, split_lexed_sentences, token_slice_all_are_kind, token_slice_at_is,
    token_slice_first_is, token_word_refs, trim_lexed_commas,
};
use super::super::object_filters::{parse_object_filter, parse_object_filter_lexed};
use super::super::search_library_support::{
    apply_search_library_mana_constraint, extract_search_library_mana_constraint,
    normalize_search_library_filter, parse_restriction_duration_lexed,
    parse_search_library_disjunction_filter, split_search_different_name_reference_filter,
    split_search_library_count_value_clause_lexed, split_search_same_name_reference_filter,
    word_slice_mentions_nth_from_top,
};
use super::super::util::{
    helper_tag_for_tokens, is_article, parse_card_type, parse_choice_count_token_prefix_consumed,
    parse_color, parse_number, parse_subject, parse_subtype_word, parse_target_phrase,
    span_from_tokens, trim_commas, trim_edge_punctuation_tokens,
};
use super::{leaf, primitives};
use crate::cards::builders::ForEachEffectAst;
use crate::cards::builders::{
    CardTextError, ChoiceCount, ConditionalEffectAst, EffectAst, IfResultPredicate, PlayerAst,
    PredicateAst, ReturnControllerAst, SearchLibrarySlotAst, SourcePredicateAst, SubjectAst,
    SubjectVerbActionAst, SubjectVerbRoleAst, TagKey, TargetAst, TextSpan,
};
use crate::effect::SearchSelectionMode;
use crate::static_abilities::StaticAbilityId;
use crate::target::{
    ObjectFilter, ObjectRef, PlayerFilter, TaggedObjectConstraint, TaggedOpbjectRelation,
};
use crate::types::{CardType, Subtype};
use crate::zone::Zone;
use ironsmith_core::Value;
use winnow::combinator::{alt, dispatch, fail, opt};
use crate::grammar::primitives::peek;
use winnow::error::{ContextError, ErrMode};
use winnow::prelude::*;
#[path = "effects/effect_composition.rs"]
mod bundle_rules;
pub use bundle_rules::*;
#[path = "effects/become_shapes.rs"]
pub mod become_shapes;
#[path = "effects/chain_carry.rs"]
pub mod chain_carry;
#[path = "effects/single_target_retarget.rs"]
pub mod single_target_retarget;
#[path = "effects/chain_splitting.rs"]
pub mod chain_splitting;
#[path = "effects/combat_damage_family_shapes.rs"]
pub mod combat_damage_family_shapes;
#[path = "effects/combat_shapes.rs"]
pub mod combat_shapes;
#[path = "effects/control_copy_attach_shapes.rs"]
pub mod control_copy_attach_shapes;
#[path = "effects/control_flow.rs"]
pub mod control_flow;
#[path = "effects/coordination.rs"]
pub mod coordination;
#[path = "effects/damage.rs"]
mod damage;
#[path = "effects/life_condition_targets.rs"]
mod life_condition_targets;
#[path = "effects/leading_condition_targets.rs"]
mod leading_condition_targets;
#[path = "effects/toughness_assignment.rs"]
pub mod toughness_assignment;
pub use damage::*;
#[path = "effects/delayed.rs"]
mod delayed;
pub use delayed::*;
#[path = "effects/delayed_sentence_shapes.rs"]
pub mod delayed_sentence_shapes;
#[path = "effects/delayed_step_shapes.rs"]
pub mod delayed_step_shapes;
#[path = "effects/delegated_partition_shapes.rs"]
pub mod delegated_partition_shapes;
#[path = "effects/dispatch_entry_shapes.rs"]
pub mod dispatch_entry_shapes;
#[path = "effects/divvy_shapes.rs"]
pub mod divvy_shapes;
#[path = "effects/fixed_mana_output.rs"]
mod fixed_mana_output;
pub use fixed_mana_output::*;
#[path = "effects/emblem_shapes.rs"]
pub mod emblem_shapes;
#[path = "effects/exile_shapes.rs"]
mod exile_shapes;
#[path = "effects/fanout_shapes.rs"]
pub mod fanout_shapes;
#[path = "effects/optional_companion_shapes.rs"]
pub mod optional_companion_shapes;
pub use exile_shapes::*;
#[path = "effects/exile_permission_followups.rs"]
mod exile_permission_followups;
#[path = "effects/followup_shapes.rs"]
pub mod followup_shapes;
pub use exile_permission_followups::*;
#[path = "effects/for_each_shapes.rs"]
pub mod for_each_shapes;
#[path = "effects/composition_shapes.rs"]
mod generic_program_shapes;
pub use generic_program_shapes::*;
#[path = "effects/gain_life_shapes.rs"]
mod gain_life_shapes;
#[path = "effects/generic_sequence_shapes.rs"]
pub mod generic_sequence_shapes;
pub use gain_life_shapes::*;
#[path = "effects/gain_ability_shapes.rs"]
pub mod gain_ability_shapes;
#[path = "effects/instead.rs"]
mod instead;
pub use instead::*;
#[path = "effects/control.rs"]
mod control;
#[path = "effects/labeled_dispatch.rs"]
pub mod labeled_dispatch;
#[path = "effects/looked_card_shapes.rs"]
pub mod looked_card_shapes;
pub use control::*;
pub use looked_card_shapes::{
    LookedCardDestinationShape, RevealedCardChooserShape, ThreeWayLookedCardDispositionShape,
    parse_counted_looked_hand_remainder_shape, parse_exact_looked_card_move_shape,
    parse_revealed_card_choice_shape, parse_three_way_looked_card_disposition_shape,
};
#[path = "effects/conditional_shapes.rs"]
mod conditional_shapes;
pub use conditional_shapes::*;
#[path = "effects/kicked_counter_replacement.rs"]
mod kicked_counter_replacement;
pub use kicked_counter_replacement::*;
#[path = "effects/creation_shapes.rs"]
mod creation_shapes;
pub use creation_shapes::*;
#[path = "effects/return_exchange.rs"]
mod return_exchange;
pub use return_exchange::*;
#[path = "effects/replacement_prevention_shapes.rs"]
mod replacement_prevention_shapes;
pub use replacement_prevention_shapes::*;
#[path = "effects/token_copy_control_shapes.rs"]
mod token_copy_control_shapes;
pub use token_copy_control_shapes::*;
#[path = "effects/rewrite_shapes.rs"]
mod rewrite_shapes;
pub use rewrite_shapes::*;
#[path = "effects/mana_replacement.rs"]
mod mana_replacement;
pub use mana_replacement::*;
#[path = "effects/misc_action_shapes.rs"]
pub mod misc_action_shapes;
#[path = "effects/next_spell_grants.rs"]
mod next_spell_grants;
#[path = "effects/remove_destroy_shapes.rs"]
pub mod remove_destroy_shapes;
#[path = "effects/resource_shapes.rs"]
pub mod resource_shapes;
#[path = "effects/sacrifice_discard_shapes.rs"]
pub mod sacrifice_discard_shapes;
#[path = "effects/four_clause_shapes.rs"]
pub mod sequence_quad_shapes;
pub use next_spell_grants::*;
#[path = "effects/search_library.rs"]
mod search_library;
pub use search_library::*;
#[path = "effects/source_linked_exile_sequences.rs"]
mod source_linked_exile_sequences;
pub use source_linked_exile_sequences::*;
#[path = "effects/choice_damage_shapes.rs"]
pub mod choice_damage_shapes;
#[path = "effects/clause_dispatch_shapes.rs"]
pub mod clause_dispatch_shapes;
#[path = "effects/clause_pattern_shapes.rs"]
pub mod clause_pattern_shapes;
#[path = "effects/clause_primitive_shapes.rs"]
pub mod clause_primitive_shapes;
#[path = "effects/counter_marker_shapes.rs"]
pub mod counter_marker_shapes;
#[path = "effects/counter_stat_shapes.rs"]
pub mod counter_stat_shapes;
#[path = "effects/sentence_predicate_shapes.rs"]
pub mod sentence_predicate_shapes;
#[path = "effects/linked_clauses.rs"]
mod sequence_pairs;
#[path = "effects/special_sentence_shapes.rs"]
pub mod special_sentence_shapes;
#[path = "effects/subject_verb_registry_shapes.rs"]
pub mod subject_verb_registry_shapes;
#[path = "effects/three_clause_shapes.rs"]
pub mod triple_sequence_shapes;
#[path = "effects/typed_clause_heads.rs"]
pub mod typed_clause_heads;
#[cfg(test)]
#[path = "effects/negated_untap_routing_tests.rs"]
mod negated_untap_routing_tests;
pub use sequence_pairs::*;
#[path = "effects/sentence_prelude.rs"]
mod sentence_prelude;
pub use sentence_prelude::*;
#[path = "effects/tap_shapes.rs"]
mod tap_shapes;
pub use tap_shapes::*;
#[path = "effects/unsupported_shapes.rs"]
mod unsupported_shapes;
pub use unsupported_shapes::*;
#[path = "effects/unless_clause.rs"]
mod unless_clause;
pub use unless_clause::*;
#[path = "effects/zone_counter_shapes.rs"]
pub mod zone_counter_shapes;
#[path = "effects/zone_move_shapes.rs"]
pub mod zone_move_shapes;
const IF_YOU_PHRASE: &[&str] = &["if", "you"];
const THIS_TURN_PHRASE: &[&str] = &["this", "turn"];
const THIS_WAY_PHRASE: &[&str] = &["this", "way"];
const MAX_SPEED_LABEL: &[&str] = &["max", "speed"];
const SPLIT_NEGATED_ACTION_PHRASES: &[&[&str]] = &[
    &["do", "not"],
    &["did", "not"],
    &["can", "not"],
    &["can", "t"],
    &["doesn", "t"],
    &["didn", "t"],
    &["don", "t"],
];
const THAT_WOULD_BE_DEALT_PHRASE: &[&str] = &["that", "would", "be", "dealt"];
const PREVENT_ALL_COMBAT_DAMAGE_PREFIX: &[&str] = &["prevent", "all", "combat", "damage"];
const LOSE_MANA_STEPS_PHASES_END_WORDS: &[&str] = &["lose", "mana", "steps", "phases", "end"];
const THAT_MANY_PREFIX: &[&str] = &["that", "many"];
const TRAILING_THAT_PLAYER_SHUFFLE_PHRASES: &[&[&str]] = &[
    &["then", "that", "player", "shuffle"],
    &["then", "that", "player", "shuffles"],
    &["that", "player", "shuffle"],
    &["that", "player", "shuffles"],
];
const LABELED_ABILITY_EXACT_PHRASES: &[&[&str]] = &[
    &["spell", "mastery"],
    &["fathomless", "descent"],
    &["totem", "armor"],
    &["fateful", "hour"],
    &["join", "forces"],
    &["pack", "tactics"],
    &["max", "speed"],
    &["leading", "from", "the", "front"],
    &["summary", "execution"],
    &["will", "of", "the", "council"],
    &["guardian", "protocols"],
    &["jolly", "gutpipes"],
    &["protection", "fighting", "style"],
    &["relentless", "march"],
    &["secret", "of", "the", "soul"],
    &["secrets", "of", "the", "soul"],
    &["flurry", "of", "blows"],
    &["gust", "of", "wind"],
    &["reverberating", "summons"],
    &["would", "you", "like", "a"],
];
const LABELED_ABILITY_FIRST_WORDS: &[&str] = &[
    "adamant",
    "addendum",
    "alliance",
    "ascend",
    "battalion",
    "enrage",
    "boast",
    "buyback",
    "celebration",
    "cycling",
    "bloodrush",
    "channel",
    "chroma",
    "cohort",
    "companion",
    "constellation",
    "converge",
    "corrupted",
    "coven",
    "eerie",
    "equip",
    "escape",
    "exhaust",
    "flashback",
    "harmonize",
    "delirium",
    "domain",
    "ferocious",
    "flurry",
    "formidable",
    "hellbent",
    "heroic",
    "imprint",
    "inspired",
    "landfall",
    "lieutenant",
    "magecraft",
    "metalcraft",
    "morbid",
    "parley",
    "partner",
    "protector",
    "radiance",
    "raid",
    "renew",
    "replicate",
    "revolt",
    "suspend",
    "spectacle",
    "stagger",
    "strive",
    "surge",
    "sweep",
    "threshold",
    "undergrowth",
    "void",
    "ward",
    // CR 207.2c ability words: flavor labels with no rules meaning
    // (eminence and valiant keep their dedicated label readers).
    "grandeur",
    "kinship",
    "paradox",
    "rally",
    "survival",
    "vivid",
];

fn token_is_any_word(token: &OwnedLexToken, words: &[&str]) -> bool {
    token.as_word().is_some_and(|_| {
        let text = token.parser_text();
        let mut idx = 0usize;
        while idx < words.len() {
            if words[idx] == text {
                return true;
            }
            idx += 1;
        }
        false
    })
}

fn search_put_attachment_target(
    search_tokens: &[OwnedLexToken],
    put_idx: Option<usize>,
) -> Result<Option<TargetAst>, CardTextError> {
    let Some(put_idx) = put_idx else {
        return Ok(None);
    };
    let put_tokens = &search_tokens[put_idx..];
    let Some((_, _, target_tokens)) = primitives::find_prefix(put_tokens, || {
        use winnow::Parser as _;
        alt((
            primitives::phrase(&["attached", "to"]),
            primitives::phrase(&["attach", "it", "to"]),
            primitives::phrase(&["attach", "them", "to"]),
            primitives::phrase(&["attach", "that", "card", "to"]),
        ))
        .void()
    }) else {
        return Ok(None);
    };
    let target_tokens = primitives::split_lexed_once_on_separator(target_tokens, || {
        use winnow::Parser as _;
        alt((
            primitives::comma().void(),
            primitives::kw("and").void(),
            primitives::kw("then").void(),
        ))
        .void()
    })
    .map(|(before, _)| before)
    .unwrap_or(target_tokens);
    let target_tokens = trim_commas(target_tokens);
    if target_tokens.is_empty() {
        return Ok(None);
    }
    let target_words = parser_token_word_refs(&target_tokens);
    let search_words = parser_token_word_refs(search_tokens);
    if target_words.len() == 2
        && target_words[0].eq_ignore_ascii_case("that")
        && target_words[1].eq_ignore_ascii_case("player")
        && crate::word_primitives::sequence_occurs(&search_words, &["enchanted", "player"])
    {
        // "attached to that player": the enchanted player named earlier.
        crate::word_claims::claim_tokens(&target_tokens);
        return Ok(Some(TargetAst::Player(
            PlayerFilter::TaggedPlayer((crate::tag::CompilerReferenceTag::Enchanted.bind()).into()),
            None,
        )));
    }
    parse_target_phrase(&target_tokens).map(Some)
}

fn words_contain_all(words: &[&str], required: &[&str]) -> bool {
    required
        .iter()
        .all(|required_word| words.iter().any(|word| word == required_word))
}

fn tokens_contain_any_non_article_word(tokens: &[OwnedLexToken], words: &[&str]) -> bool {
    let source_words = crate::util::non_article_token_word_refs(tokens);
    source_words.iter().any(|word| {
        let mut idx = 0usize;
        while idx < words.len() {
            if words[idx] == *word {
                return true;
            }
            idx += 1;
        }
        false
    })
}

fn zones_have(zones: &[Zone], expected: Zone) -> bool {
    let mut idx = 0usize;
    while idx < zones.len() {
        if zones[idx] == expected {
            return true;
        }
        idx += 1;
    }
    false
}

fn is_cant_negation_word(word: &str) -> bool {
    matches!(word, "can't" | "cant" | "cannot")
}

fn is_dont_negation_word(word: &str) -> bool {
    matches!(word, "doesn't" | "doesnt" | "don't" | "dont")
}

fn is_does_do_can_word(word: &str) -> bool {
    matches!(word, "does" | "do" | "can")
}

fn is_does_or_do_word(word: &str) -> bool {
    matches!(word, "does" | "do")
}

fn is_control_or_own_word(word: &str) -> bool {
    matches!(word, "control" | "controls" | "own" | "owns")
}

fn is_compact_negated_action_word(word: &str) -> bool {
    matches!(
        word,
        "cant" | "can't" | "cannot" | "doesnt" | "didnt" | "doesn't" | "didn't"
    )
}

fn is_prevent_damage_source_head_word(word: &str) -> bool {
    matches!(word, "target" | "that" | "this" | "it" | "those" | "them")
}

fn is_prevent_damage_explicit_target_source(tokens: &[OwnedLexToken]) -> bool {
    let words = token_word_refs(tokens);
    crate::word_primitives::sequence_occurs(&words, &["target"])
        && !crate::word_primitives::sequence_occurs(&words, &["other", "than", "target"])
}

fn is_prevent_damage_explicit_reference_word(word: &str) -> bool {
    matches!(word, "this" | "that" | "it" | "those" | "them")
}

pub fn cant_sentence_clause_tokens_for_restriction_scan_lexed(
    clause_tokens: &[OwnedLexToken],
) -> Vec<OwnedLexToken> {
    split_lexed_sentences(clause_tokens)
        .into_iter()
        .next()
        .unwrap_or(clause_tokens)
        .to_vec()
}

pub fn cant_sentence_has_supported_negation_gate_lexed(clause_tokens: &[OwnedLexToken]) -> bool {
    let Some((neg_start, _)) = find_cant_sentence_negation_span_lexed(clause_tokens) else {
        return false;
    };

    !clause_tokens[..neg_start]
        .iter()
        .enumerate()
        .any(|(index, token)| {
            token_is_any_word(token, &["and"])
                && !clause_tokens
                    .get(index + 1)
                    .is_some_and(|next| token_is_any_word(next, &["each", "every"]))
        })
}

pub fn find_cant_sentence_negation_span_lexed(tokens: &[OwnedLexToken]) -> Option<(usize, usize)> {
    let mut cursor = 0usize;

    while cursor < tokens.len() {
        let token = &tokens[cursor];
        // Clause-boundary callers retain authored case and curly apostrophes.
        // Match the token's semantic spelling without discarding its surface.
        let word = token.as_word().map(|_| token.parser_text());
        if word.is_some_and(is_cant_negation_word) {
            return Some((cursor, cursor + 1));
        }
        if word.is_some_and(is_dont_negation_word) {
            if cursor >= 2
                && parser_token_word_refs(&tokens[cursor - 2..cursor]).as_slice() == IF_YOU_PHRASE
            {
                cursor += 1;
                continue;
            }
            if tokens
                .get(cursor + 1)
                .is_some_and(|next| next.as_word().map(|_| next.parser_text()).is_some_and(is_control_or_own_word))
            {
                cursor += 1;
                continue;
            }
            return Some((cursor, cursor + 1));
        }
        if word.is_some_and(is_does_do_can_word)
            && tokens
                .get(cursor + 1)
                .is_some_and(|next| token_is_any_word(next, &["not"]))
        {
            if cursor >= 2
                && parser_token_word_refs(&tokens[cursor - 2..cursor]).as_slice() == IF_YOU_PHRASE
            {
                cursor += 2;
                continue;
            }
            if word.is_some_and(is_does_or_do_word)
                && tokens
                    .get(cursor + 2)
                    .is_some_and(|next| next.as_word().map(|_| next.parser_text()).is_some_and(is_control_or_own_word))
            {
                cursor += 1;
                continue;
            }
            return Some((cursor, cursor + 2));
        }
        cursor += 1;
    }

    None
}

fn cant_sentence_next_turn_suffix<'a>(
    input: &mut LexStream<'a>,
) -> Result<(), ErrMode<ContextError>> {
    alt((
        primitives::phrase(&["during", "that", "players", "next", "turn"]),
        primitives::phrase(&["during", "that", "player's", "next", "turn"]),
        primitives::phrase(&["during", "that", "player", "s", "next", "turn"]),
    ))
    .void()
    .parse_next(input)
}

/// "That player can't attack you or permanents you control during their next
/// turn." (Willie Lumpkin; also the subject-less body after "each opponent
/// who does"): an attack ban on that player's creatures that applies only
/// during that player's next turn. `IteratedPlayer` names "that player";
/// lowering rebinds it to the discourse player outside an iteration.
fn parse_next_turn_attack_ban_sentence(tokens: &[OwnedLexToken]) -> Option<EffectAst> {
    let words = crate::lexer::parser_token_word_refs(tokens);
    let rest = words
        .strip_prefix(&["that", "player"][..])
        .or_else(|| words.strip_prefix(&["they"][..]))
        .unwrap_or(&words);
    let (protected, tail) = match rest {
        [
            "cant" | "can't" | "cannot",
            "attack",
            "you",
            "or",
            protected @ ("permanents" | "planeswalkers"),
            "you",
            "control",
            "during",
            tail @ ..,
        ] => (Some(*protected), tail),
        // "Each opponent who does can't attack you during their next turn."
        // (Zagorka, Mother of Sanctum): only the player is protected; their
        // planeswalkers and battles stay attackable.
        ["cant" | "can't" | "cannot", "attack", "you", "during", tail @ ..] => (None, tail),
        _ => return None,
    };
    if !matches!(
        tail,
        ["their", "next", "turn"]
            | ["that", "players" | "player's", "next", "turn"]
            | ["that", "player", "s", "next", "turn"]
    ) {
        return None;
    }
    // The whole sentence was read word for word above.
    crate::word_claims::claim_words(&words);
    let mut attackers = ObjectFilter::creature();
    attackers.controller = Some(PlayerFilter::IteratedPlayer);
    // "permanents you control" also covers battles you control (CR 508.1b).
    let restriction = if protected.is_none() {
        crate::effect::Restriction::attack_player(attackers, PlayerFilter::You)
    } else if protected == Some("permanents") {
        crate::effect::Restriction::attack_player_or_permanents_controlled_by(
            attackers,
            PlayerFilter::You,
        )
    } else {
        crate::effect::Restriction::attack_player_or_planeswalkers_controlled_by(
            attackers,
            PlayerFilter::You,
        )
    };
    Some(EffectAst::subject_verb_cant_starting(
        restriction,
        crate::effect::Until::EndOfTurn,
        crate::effect::RestrictionStart::NextTurn(PlayerFilter::IteratedPlayer),
        None,
    ))
}

fn cant_sentence_for_as_long_as_marker<'a>(
    input: &mut LexStream<'a>,
) -> Result<(), ErrMode<ContextError>> {
    primitives::phrase(&["for", "as", "long", "as"])
        .void()
        .parse_next(input)
}

pub fn split_cant_sentence_next_turn_prefix_lexed(
    tokens: &[OwnedLexToken],
) -> Option<Vec<OwnedLexToken>> {
    let mut cursor = 0usize;

    while cursor < tokens.len() {
        let Some((_, rest)) =
            primitives::parse_prefix(&tokens[cursor..], cant_sentence_next_turn_suffix)
        else {
            cursor += 1;
            continue;
        };
        if token_slice_all_are_kind(rest, TokenKind::Period) {
            return Some(tokens[..cursor].to_vec());
        }
        cursor += 1;
    }

    None
}

#[derive(Debug, Clone)]
pub struct CantSentencePreparedClause {
    pub duration: crate::effect::Until,
    pub duration_surface: crate::effect::RestrictionDurationSurface,
    pub clause_tokens: Vec<OwnedLexToken>,
}

pub fn prepare_cant_sentence_restriction_clause_lexed(
    tokens: &[OwnedLexToken],
) -> Result<Option<CantSentencePreparedClause>, CardTextError> {
    // This complete coordination belongs to the compound effect reader.
    // Extracting the first restriction duration would discard the following
    // affirmative base-power/toughness change before statement dispatch.
    if parse_cant_blocked_base_power_toughness_tokens(tokens).is_some() {
        return Ok(None);
    }
    let duration_surface = parse_search_restriction_duration_shape_lexed(tokens)?
        .filter(|shape| shape.placement == SearchRestrictionDurationPlacement::Prefix)
        .map(|shape| match shape.duration {
            crate::effect::Until::EndOfTurn => {
                crate::effect::RestrictionDurationSurface::LeadingUntilEndOfTurn
            }
            crate::effect::Until::YourNextTurn => {
                crate::effect::RestrictionDurationSurface::LeadingUntilYourNextTurn
            }
            _ => crate::effect::RestrictionDurationSurface::Default,
        })
        .unwrap_or_default();
    // The named-player occurrence is represented only by a CantEffect.
    // Generic duration readers must not lend it to characteristic changes,
    // search permissions, or carried affirmative actions with no lifetime owner.
    let named_step = leaf::parse_leaf_restriction_duration_prefix_tokens(tokens)
        .filter(|parsed| parsed.duration == leaf::LeafDurationPhrase::PlayersNextUntapStep)
        .map(|parsed| trim_lexed_commas(parsed.rest).to_vec())
        .or_else(|| leaf::parse_leaf_restriction_duration_suffix_tokens(tokens)
            .filter(|parsed| parsed.duration == leaf::LeafDurationPhrase::PlayersNextUntapStep)
            .map(|parsed| trim_lexed_commas(parsed.rest).to_vec()));
    let prepared = if let Some(body) = named_step {
        Some((crate::effect::Until::PlayersNextUntapStep {
            player: crate::target::PlayerFilter::Target(Box::new(crate::target::PlayerFilter::Any)),
        }, body))
    } else {
        parse_restriction_duration_lexed(tokens)?
    };
    let Some((duration, clause_tokens)) = prepared else {
        return Ok(None);
    };
    if clause_tokens.is_empty() {
        return Err(CardTextError::ParseError(
            "restriction clause missing body".to_string(),
        ));
    }
    if split_leading_result_prefix_lexed(&clause_tokens).is_some()
        || clause_tokens
            .first()
            .is_some_and(|token| token_is_any_word(token, &["when", "whenever"]))
    {
        // A leading result/trigger intro owns the sentence ("If the player
        // doesn't, creatures they control can't attack you this turn" or
        // "When you discard a creature card this way, target creature you
        // control can't be blocked this turn"). The bare restriction rule
        // must not reinterpret the intro words as a subject filter. A leading
        // state condition which is not an IfResult stays here: conditional
        // restrictions ("If you have no cards in hand, this spell can't be
        // countered..." — Demonfire) are this rule's own shape.
        return Ok(None);
    }

    let clause_tokens = cant_sentence_clause_tokens_for_restriction_scan_lexed(&clause_tokens);
    if !cant_sentence_has_supported_negation_gate_lexed(&clause_tokens) {
        return Ok(None);
    }

    let coordinated_members =
        chain_splitting::split_effect_chain_on_and_tokens(&clause_tokens, true);
    if coordinated_members.len() > 1
        && coordinated_members.iter().any(|member| {
            super::activation_restrictions::parse_activation_negation_span_tokens(member).is_none()
                && (chain_splitting::find_chain_verb_tokens(member).is_some()
                    || chain_splitting::has_extended_effect_head_tokens(member))
        })
    {
        // A complete affirmative member is not part of the restriction.
        // Leave mixed action/restriction coordination to the typed chain
        // grammar so no member can be silently discarded by cant lowering.
        return Ok(None);
    }

    Ok(Some(CantSentencePreparedClause {
        duration,
        duration_surface,
        clause_tokens,
    }))
}

fn conditional_label_delimiter<'a>(input: &mut LexStream<'a>) -> Result<(), ErrMode<ContextError>> {
    alt((
        primitives::token_kind(TokenKind::Dash).void(),
        primitives::token_kind(TokenKind::EmDash).void(),
    ))
    .parse_next(input)
}

fn labeled_effect_prefix<'a>(input: &mut LexStream<'a>) -> Result<(), ErrMode<ContextError>> {
    (conditional_label_phrase, conditional_label_delimiter)
        .void()
        .parse_next(input)
}

pub fn split_labeled_effect_prefix_lexed(tokens: &[OwnedLexToken]) -> Option<&[OwnedLexToken]> {
    let (_, rest) = primitives::parse_prefix(tokens, labeled_effect_prefix)?;
    Some(rest)
}

fn is_labeled_ability_prefix_tokens(prefix: &[OwnedLexToken]) -> bool {
    if ironsmith_core::ActivatedAbilityKeyword::from_group_label(&crate::lexer::render_token_slice(prefix)).is_some() {
        crate::word_claims::claim_tokens(prefix);
        return true;
    }
    is_labeled_ability_prefix_words(&parser_token_word_refs(prefix))
}

fn is_labeled_ability_prefix_words(words: &[&str]) -> bool {
    if words.is_empty() {
        return false;
    }

    if let Some(rest) = primitives::parse_word_sequence_prefix(words, &["descend"])
        && rest.len() == 1
        && rest[0].chars().all(|ch| ch.is_ascii_digit())
    {
        return true;
    }

    if LABELED_ABILITY_EXACT_PHRASES
        .iter()
        .any(|expected| primitives::parse_word_sequence_complete(words, expected).is_some())
    {
        return true;
    }

    LABELED_ABILITY_FIRST_WORDS
        .iter()
        .any(|word| primitives::parse_word_sequence_prefix(words, &[*word]).is_some())
}

pub fn preserve_labeled_ability_prefix_for_parse_tokens(prefix: &[OwnedLexToken]) -> bool {
    let words = parser_token_word_refs(prefix);
    let Some(first) = words.first().copied() else {
        return false;
    };
    if words.as_slice() == MAX_SPEED_LABEL {
        return true;
    }

    matches!(
        first,
        "buyback"
            | "bestow"
            | "cumulative"
            | "cycling"
            | "echo"
            | "equip"
            | "escape"
            | "flashback"
            | "harmonize"
            | "boast"
            | "modular"
            | "partner"
            | "replicate"
            | "reinforce"
            | "reconfigure"
            | "renew"
            | "spectacle"
            | "strive"
            | "surge"
            | "suspend"
            | "ward"
    )
}

fn is_generic_ability_label_prefix_tokens(prefix: &[OwnedLexToken]) -> bool {
    let words = parser_token_word_refs(prefix);
    if words.is_empty() || words.len() > 4 {
        return false;
    }

    words.iter().all(|word| {
        word.chars().all(|ch| ch.is_ascii_alphanumeric())
            && word.chars().any(|ch| ch.is_ascii_alphabetic())
    })
}

fn starts_with_if_clause_tokens(tokens: &[OwnedLexToken]) -> bool {
    parser_token_word_refs(tokens)
        .first()
        .is_some_and(|word| *word == "if")
}

pub fn should_strip_labeled_ability_prefix_tokens(
    prefix: &[OwnedLexToken],
    remainder: &[OwnedLexToken],
) -> bool {
    // "• Mardu — If a creature attacking causes …" (Windcrag Siege): a bulleted
    // option label names the chosen mode and must survive normalization even
    // when the option's body is a conditional static sentence.
    if prefix
        .first()
        .is_some_and(|token| token.kind == TokenKind::Bullet)
    {
        return false;
    }
    !remainder.is_empty()
        && (is_labeled_ability_prefix_tokens(prefix)
            || ((starts_with_if_clause_tokens(remainder)
                || remainder.first().is_some_and(|token| token.is_any_word(&["when", "whenever", "at"])))
                && is_generic_ability_label_prefix_tokens(prefix)))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChooseNewTargetsClauseSplit<'a> {
    pub target_tokens: &'a [OwnedLexToken],
    pub count: Option<ChoiceCount>,
    pub explicit_target: bool,
    pub reference_target: bool,
    /// "choose a new target for ..." (singular authored noun).
    pub singular: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeTargetClauseSplit {
    pub target_tokens: Vec<OwnedLexToken>,
    pub fixed_to_source: bool,
    /// "to this creature": the source-reference words after "to" when
    /// `fixed_to_source`.
    pub fixed_source_tokens: Vec<OwnedLexToken>,
    /// "change the target of that spell to enchanted creature [if able]":
    /// the destination object phrase after "to" when it is not "this ...".
    pub fixed_target_tokens: Option<Vec<OwnedLexToken>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForEachDoesntClauseSplit<'a> {
    pub inner_tokens: &'a [OwnedLexToken],
    pub effect_tokens: &'a [OwnedLexToken],
    pub negation_idx: usize,
    pub negation_len: usize,
}

const CHOOSE_NEW_TARGET_PREFIXES: &[&[&str]] = &[
    &["choose", "new", "targets", "for"],
    &["chooses", "new", "targets", "for"],
    &["choose", "a", "new", "target", "for"],
    &["chooses", "a", "new", "target", "for"],
];
const CHOOSE_NEW_TARGET_REFERENCE_PREFIXES: &[&[&str]] = &[
    &["it"],
    &["them"],
    &["the", "copy"],
    &["the", "copies"],
    &["that", "copy"],
    &["those", "copies"],
    &["the", "spell"],
    &["that", "spell"],
];
const CHANGE_TARGET_PREFIXES: &[&[&str]] = &[
    &["change", "any", "targets", "of"],
    &["change", "the", "target", "of"],
    &["change", "the", "targets", "of"],
    &["change", "a", "target", "of"],
];
const FOR_EACH_OPPONENT_PREFIXES: &[&[&str]] = &[
    &["for", "each", "opponent"],
    &["for", "each", "opponents"],
    &["each", "opponent"],
    &["each", "opponents"],
];
const FOR_EACH_PLAYER_PREFIXES: &[&[&str]] = &[
    &["for", "each", "player"],
    &["for", "each", "players"],
    &["each", "player"],
    &["each", "players"],
];

pub fn split_choose_new_targets_clause_lexed(
    tokens: &[OwnedLexToken],
) -> Option<ChooseNewTargetsClauseSplit<'_>> {
    let (prefix, mut tail_tokens) =
        primitives::strip_lexed_prefix_phrases(tokens, CHOOSE_NEW_TARGET_PREFIXES)?;
    let singular = prefix.contains(&"target");
    if tail_tokens.is_empty() {
        return None;
    }

    if let Some((before_if, _)) = primitives::split_lexed_once_on_separator(tail_tokens, || {
        use winnow::Parser as _;
        primitives::kw("if").void()
    }) {
        tail_tokens = before_if;
    }
    if tail_tokens.is_empty() {
        return None;
    }

    if primitives::starts_with_any_phrase(tail_tokens, CHOOSE_NEW_TARGET_REFERENCE_PREFIXES) {
        return Some(ChooseNewTargetsClauseSplit {
            target_tokens: tail_tokens,
            count: None,
            explicit_target: false,
            reference_target: true,
            singular,
        });
    }

    if let Some((prefix, rest)) = primitives::strip_lexed_prefix_phrases(
        tail_tokens,
        &[&["any", "number", "of"], &["target"]],
    ) {
        return Some(ChooseNewTargetsClauseSplit {
            target_tokens: rest,
            count: (prefix.len() == 3).then_some(ChoiceCount::any_number()),
            explicit_target: prefix.len() != 3,
            reference_target: false,
            singular,
        });
    }

    Some(ChooseNewTargetsClauseSplit {
        target_tokens: tail_tokens,
        count: None,
        explicit_target: false,
        reference_target: false,
            singular,
    })
}

pub fn split_change_target_unless_clause_lexed(
    tokens: &[OwnedLexToken],
) -> Option<(&[OwnedLexToken], &[OwnedLexToken])> {
    primitives::split_lexed_once_on_separator(tokens, || {
        use winnow::Parser as _;
        primitives::kw("unless").void()
    })
    .map(|(main, unless)| (trim_lexed_commas(main), trim_lexed_commas(unless)))
}

pub fn split_change_target_clause_lexed(
    tokens: &[OwnedLexToken],
) -> Option<ChangeTargetClauseSplit> {
    let (_, after_prefix_tokens) =
        primitives::strip_lexed_prefix_phrases(tokens, CHANGE_TARGET_PREFIXES)?;
    if after_prefix_tokens.is_empty() {
        return None;
    }

    let mut tail_tokens = trim_commas(after_prefix_tokens).to_vec();
    let mut fixed_to_source = false;
    let mut fixed_source_tokens = Vec::new();
    let mut fixed_target_tokens = None;
    if let Some((before_to, to_tail)) =
        primitives::split_lexed_once_on_separator(&tail_tokens, || {
            use winnow::Parser as _;
            primitives::kw("to").void()
        })
    {
        let before_len = before_to.len();
        // "to this creature" / "to this permanent": the source itself.
        if token_slice_first_is(to_tail, "this")
            && crate::util::is_source_reference_words(&token_word_refs(trim_commas(to_tail).as_slice()))
        {
            fixed_to_source = true;
            fixed_source_tokens = trim_commas(to_tail).to_vec();
            tail_tokens.truncate(before_len);
        } else {
            let to_words = token_word_refs(to_tail);
            let keep = if to_words.ends_with(&["if", "able"]) {
                let view = crate::lexer::TokenWordView::new(to_tail);
                view.token_start_indices()
                    .get(to_words.len() - 2)
                    .copied()
                    .unwrap_or(to_tail.len())
            } else {
                to_tail.len()
            };
            let destination = trim_commas(&to_tail[..keep]).to_vec();
            if !destination.is_empty() {
                fixed_target_tokens = Some(destination);
                tail_tokens.truncate(before_len);
            }
        }
    }

    Some(ChangeTargetClauseSplit {
        target_tokens: tail_tokens,
        fixed_to_source,
        fixed_source_tokens,
        fixed_target_tokens,
    })
}

pub fn negated_action_word_index(words: &[&str]) -> Option<(usize, usize)> {
    let mut idx = 0usize;
    while idx < words.len() {
        if is_compact_negated_action_word(words[idx]) {
            return Some((idx, 1));
        }
        idx += 1;
    }
    let mut phrase_idx = 0usize;
    while phrase_idx < SPLIT_NEGATED_ACTION_PHRASES.len() {
        let phrase = SPLIT_NEGATED_ACTION_PHRASES[phrase_idx];
        let mut start = 0usize;
        while start + phrase.len() <= words.len() {
            let mut offset = 0usize;
            let mut matched = true;
            while offset < phrase.len() {
                if words[start + offset] != phrase[offset] {
                    matched = false;
                    break;
                }
                offset += 1;
            }
            if matched {
                debug_assert_eq!(phrase.len(), 2);
                return Some((start, 2));
            }
            start += 1;
        }
        phrase_idx += 1;
    }
    None
}

fn split_for_each_doesnt_clause_lexed<'a>(
    tokens: &'a [OwnedLexToken],
    prefixes: &'static [&'static [&'static str]],
) -> Option<ForEachDoesntClauseSplit<'a>> {
    let mut clause_tokens = tokens;
    if token_word_refs(clause_tokens)
        .first()
        .is_some_and(|word| *word == "then")
    {
        clause_tokens = &clause_tokens[1..];
    }
    let (_, rest_tokens) = primitives::strip_lexed_prefix_phrases(clause_tokens, prefixes)?;
    let inner_tokens = trim_lexed_commas(rest_tokens);
    let inner_clause = LexedClause::new(inner_tokens);
    let inner_words = token_word_refs(inner_tokens);
    if inner_words.first().is_none_or(|word| *word != "who") {
        return None;
    }
    let (negation_idx, negation_len) = negated_action_word_index(&inner_words)?;
    // In `who can't <effect>`, `can't` refers to the preceding per-player
    // action, so the effect begins immediately after it. A later comma can
    // belong to that effect's value surface (`half their life, rounded up`)
    // and must not be mistaken for the predicate/effect boundary used by
    // `who doesn't <predicate>, <effect>` clauses.
    let effect_token_start = if is_cant_negation_word(inner_words[negation_idx]) {
        inner_clause
            .after_words(negation_idx + negation_len)
            .map(|tail| inner_tokens.len() - tail.tokens().len())
            .unwrap_or(inner_tokens.len())
    } else if let Some((_, after_comma)) = primitives::split_lexed_once_on_comma(inner_tokens) {
        inner_tokens.len() - after_comma.len()
    } else if let Some(this_way) =
        primitives::parse_word_sequence_span(&inner_words, THIS_WAY_PHRASE)
    {
        inner_clause
            .after_words(this_way.start + this_way.len)
            .map(|tail| inner_tokens.len() - tail.tokens().len())
            .unwrap_or(inner_tokens.len())
    } else {
        inner_clause
            .after_words(negation_idx + negation_len)
            .map(|tail| inner_tokens.len() - tail.tokens().len())
            .unwrap_or(inner_tokens.len())
    };
    let effect_tokens = trim_lexed_commas(&inner_tokens[effect_token_start..]);
    (!effect_tokens.is_empty()).then_some(ForEachDoesntClauseSplit {
        inner_tokens,
        effect_tokens,
        negation_idx,
        negation_len,
    })
}

pub fn split_for_each_opponent_doesnt_clause_lexed(
    tokens: &[OwnedLexToken],
) -> Option<ForEachDoesntClauseSplit<'_>> {
    split_for_each_doesnt_clause_lexed(tokens, FOR_EACH_OPPONENT_PREFIXES)
}

pub fn split_for_each_player_doesnt_clause_lexed(
    tokens: &[OwnedLexToken],
) -> Option<ForEachDoesntClauseSplit<'_>> {
    split_for_each_doesnt_clause_lexed(tokens, FOR_EACH_PLAYER_PREFIXES)
}

pub fn split_negated_who_this_way_filter_tokens_lexed(
    inner_tokens: &[OwnedLexToken],
) -> Option<&[OwnedLexToken]> {
    let inner_clause = LexedClause::new(inner_tokens);
    let inner_words = token_word_refs(inner_tokens);
    if inner_words.first().is_none_or(|word| *word != "who") {
        return None;
    }
    let this_way_idx = primitives::parse_word_sequence_span(&inner_words, THIS_WAY_PHRASE)?.start;
    let (negation_idx, negation_len) = negated_action_word_index(&inner_words)?;
    let verb_idx = negation_idx + negation_len;
    let verb = inner_words.get(verb_idx).copied().unwrap_or("");
    if !matches!(verb, "discard" | "discarded") || this_way_idx <= verb_idx + 1 {
        return None;
    }

    let filter_clause = inner_clause
        .between_word_range(verb_idx + 1, this_way_idx)?
        .trimmed();
    let filter_tokens = filter_clause.tokens();
    (!filter_tokens.is_empty()).then_some(filter_tokens)
}

const PREVENT_DAMAGE_BY_PREFIXES: &[&[&str]] = &[&["that", "would", "be", "dealt", "by"]];
const PREVENT_DAMAGE_TO_AND_BY_PREFIXES: &[&[&str]] =
    &[&["that", "would", "be", "dealt", "to", "and", "dealt", "by"]];
const PREVENT_DAMAGE_TO_PREFIXES: &[&[&str]] = &[&["that", "would", "be", "dealt", "to"]];

fn parse_prevent_damage_source_excluding_target(
    tokens: &[OwnedLexToken],
) -> Result<Option<(crate::target::ObjectFilter, TargetAst)>, CardTextError> {
    let clause = LexedClause::new(tokens);
    let words = clause.word_refs();
    let Some(marker) = primitives::parse_word_sequence_span(&words, &["other", "than"]) else {
        return Ok(None);
    };
    let Some(source_clause) = clause.between_word_range(0, marker.start) else {
        return Ok(None);
    };
    let Some(excluded_clause) = clause.after_words(marker.start + marker.len) else {
        return Ok(None);
    };
    if source_clause.trimmed().tokens().is_empty() || excluded_clause.trimmed().tokens().is_empty()
    {
        return Ok(None);
    }
    let source_filter = parse_object_filter(source_clause.trimmed().tokens(), false)?;
    let excluded_target = parse_target_phrase(excluded_clause.trimmed().tokens())?;
    Ok(Some((source_filter, excluded_target)))
}

/// "creatures other than Werewolves and Wolves" (Moonmist): an "other than"
/// list made only of type words names a class of sources to leave out, not
/// one specific object. Folding it into the source filter's exclusions keeps
/// the spell untargeted (CR 115.1: only "target" makes a target) instead of
/// binding a single excluded object.
fn parse_prevent_damage_source_excluding_class(
    tokens: &[OwnedLexToken],
) -> Result<Option<crate::target::ObjectFilter>, CardTextError> {
    let clause = LexedClause::new(tokens);
    let words = clause.word_refs();
    let Some(marker) = primitives::parse_word_sequence_span(&words, &["other", "than"]) else {
        return Ok(None);
    };
    let excluded_words = &words[marker.start + marker.len..];
    let mut subtypes = Vec::new();
    let mut card_types = Vec::new();
    let mut supertypes = Vec::new();
    for word in excluded_words {
        if matches!(*word, "a" | "an" | "and" | "or" | "and/or") {
            continue;
        }
        if let Some(subtype) = crate::util::parse_subtype_flexible(word) {
            subtypes.push(subtype);
        } else if let Some(card_type) = crate::util::parse_card_type(word) {
            card_types.push(card_type);
        } else if let Some(supertype) = crate::util::parse_supertype_word(word) {
            supertypes.push(supertype);
        } else {
            return Ok(None);
        }
    }
    if subtypes.is_empty() && card_types.is_empty() && supertypes.is_empty() {
        return Ok(None);
    }
    let Some(source_clause) = clause.between_word_range(0, marker.start) else {
        return Ok(None);
    };
    if source_clause.trimmed().tokens().is_empty() {
        return Ok(None);
    }
    let Ok(mut source_filter) = parse_object_filter(source_clause.trimmed().tokens(), false) else {
        return Ok(None);
    };
    for subtype in subtypes {
        if !source_filter.excluded_subtypes.contains(&subtype) {
            source_filter.excluded_subtypes.push(subtype);
        }
    }
    for card_type in card_types {
        if !source_filter.excluded_card_types.contains(&card_type) {
            source_filter.excluded_card_types.push(card_type);
        }
    }
    for supertype in supertypes {
        if !source_filter.excluded_supertypes.contains(&supertype) {
            source_filter.excluded_supertypes.push(supertype);
        }
    }
    Ok(Some(source_filter))
}

/// The creatures outside "<set> creatures and <set> creatures", where each
/// set is "enchanted" or a card type ("enchantment creatures"). Other set
/// shapes are declined.
fn excepted_creature_sets_complement(tokens: &[OwnedLexToken]) -> Option<ObjectFilter> {
    let words = parser_token_word_refs(tokens);
    let mut filter = ObjectFilter::creature();
    for part in words.split(|word| *word == "and" || *word == "or") {
        match part {
            ["enchanted", "creatures"] => {
                filter.without_attached_object = Some(Box::new(
                    ObjectFilter::default().with_subtype(crate::types::Subtype::Aura),
                ));
            }
            [card_type, "creatures"] => {
                let card_type = crate::util::parse_card_type(card_type)?;
                if card_type == crate::types::CardType::Creature {
                    return None;
                }
                filter.excluded_card_types.push(card_type);
            }
            _ => return None,
        }
    }
    // Every excepted set and its connective matched an exact arm above.
    crate::word_claims::claim_tokens(tokens);
    Some(filter)
}

/// "it and each creature it's blocking" (Sewers of Estark): the spell's
/// target creature plus every attacking creature it blocks. A blocker is in
/// combat with exactly the attackers it blocks (CR 506.4), so the second arm
/// is "attacking creature in combat with the target". Both arms are
/// target-relative and are resolved into identity shields at resolution.
fn target_and_each_creature_it_blocks_source_filter(words: &[&str]) -> Option<ObjectFilter> {
    let matches = [
        ["it", "and", "each", "creature", "it's", "blocking"],
        ["it", "and", "each", "creature", "its", "blocking"],
    ]
    .iter()
    .any(|phrase| crate::word_primitives::parse_sequence_complete(words, phrase));
    if !matches {
        return None;
    }
    let mut target_creature = ObjectFilter::creature();
    target_creature.is_target_object = true;

    let mut blocked_attackers = ObjectFilter::creature();
    blocked_attackers.attacking = true;
    blocked_attackers.in_combat_with = Some(ObjectRef::Target);

    let mut source_filter = ObjectFilter::default();
    source_filter.any_of = vec![target_creature, blocked_attackers];
    source_filter.set_conjunctive_set_surface(true);
    Some(source_filter)
}

pub fn parse_prevent_damage_sentence_lexed(
    tokens: &[OwnedLexToken],
) -> Result<Option<EffectAst>, CardTextError> {
    let tokens = trim_edge_punctuation_tokens(tokens);
    let words = parser_token_word_refs(tokens);
    if words
        .iter()
        .any(|word| matches!(*word, "unless" | "pays" | "pay"))
    {
        return Ok(None);
    }
    if primitives::parse_prefix(tokens, primitives::phrase(PREVENT_ALL_COMBAT_DAMAGE_PREFIX))
        .is_none()
    {
        return Ok(None);
    }

    if tokens
        .iter()
        .enumerate()
        .any(|(index, token)| token.kind == TokenKind::Period && index + 1 != tokens.len())
    {
        return Err(CardTextError::ParseError(
            "combat prevention must consume one complete sentence".into(),
        ));
    }
    let clause = LexedClause::new(tokens);
    let durations = words
        .windows(2)
        .enumerate()
        .filter_map(|(index, pair)| {
            if pair == ["this", "turn"] {
                Some((index, crate::effect::Until::EndOfTurn))
            } else if pair == ["this", "combat"] {
                Some((index, crate::effect::Until::EndOfCombat))
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    let [(this_turn_idx, duration)] = durations.as_slice() else {
        return Err(CardTextError::ParseError(format!(
            "expected one complete combat-prevention duration (clause: '{}')",
            words.join(" ")
        )));
    };
    let this_turn_idx = *this_turn_idx;
    if this_turn_idx < PREVENT_ALL_COMBAT_DAMAGE_PREFIX.len() {
        return Err(CardTextError::ParseError(format!(
            "unsupported prevent-all-combat-damage duration (clause: '{}')",
            words.join(" ")
        )));
    }

    let before_duration = clause
        .between_word_range(PREVENT_ALL_COMBAT_DAMAGE_PREFIX.len(), this_turn_idx)
        .map(|part| part.tokens())
        .unwrap_or(&[]);
    let after_duration = clause
        .after_words(this_turn_idx + THIS_TURN_PHRASE.len())
        .map(|part| part.tokens())
        .unwrap_or(&[]);
    let mut core_tokens = Vec::with_capacity(before_duration.len() + after_duration.len());
    core_tokens.extend_from_slice(before_duration);
    core_tokens.extend_from_slice(after_duration);
    let core_clause = LexedClause::new(&core_tokens);
    let core_words = core_clause.word_refs();

    if primitives::parse_prefix(&core_tokens, primitives::phrase(THAT_WOULD_BE_DEALT_PHRASE))
        .is_some_and(|(_, rest)| rest.is_empty())
    {
        return Ok(Some(EffectAst::subject_verb_prevent_all_combat_damage(
            duration.clone(),
        )));
    }

    // "... this turn except combat damage that would be dealt by enchanted
    // creatures and enchantment creatures." (Inspire Awe): prevent combat
    // damage from every creature outside the excepted creature sets
    // (CR 615.1).
    if let Some((_, excepted_tokens)) = primitives::parse_prefix(
        &core_tokens,
        primitives::phrase(&[
            "that", "would", "be", "dealt", "except", "combat", "damage", "that", "would", "be",
            "dealt", "by",
        ]),
    ) && let Some(source_filter) = excepted_creature_sets_complement(excepted_tokens)
    {
        return Ok(Some(
            EffectAst::subject_verb_prevent_all_combat_damage_from_source_filter(
                source_filter,
                duration.clone(),
            ),
        ));
    }

    if let Some((_, source_tokens)) =
        primitives::strip_lexed_prefix_phrases(&core_tokens, PREVENT_DAMAGE_BY_PREFIXES)
    {
        // A target-relative source set must retain both identity arms. Parsing
        // this as an ordinary object filter makes "that creature" resolve to
        // the most recent collected set and silently drops the spell target.
        let source_words = parser_token_word_refs(source_tokens);
        if let Some(source_filter) = target_and_each_creature_it_blocks_source_filter(&source_words)
        {
            return Ok(Some(
                EffectAst::subject_verb_prevent_all_combat_damage_from_source_filter(
                    source_filter,
                    duration.clone(),
                ),
            ));
        }
        if crate::word_primitives::parse_sequence_complete(
            &source_words,
            &[
                "that", "creature", "and", "each", "creature", "blocking", "it",
            ],
        ) {
            let mut target_creature = ObjectFilter::creature();
            target_creature.is_target_object = true;

            let mut blockers = ObjectFilter::creature();
            blockers.blocking = true;
            blockers.in_combat_with = Some(ObjectRef::Target);

            let mut source_filter = ObjectFilter::default();
            source_filter.any_of = vec![target_creature, blockers];
            source_filter.set_conjunctive_set_surface(true);
            return Ok(Some(
                EffectAst::subject_verb_prevent_all_combat_damage_from_source_filter(
                    source_filter,
                    duration.clone(),
                ),
            ));
        }
        if let Some(source_filter) = parse_prevent_damage_source_excluding_class(source_tokens)? {
            return Ok(Some(
                EffectAst::subject_verb_prevent_all_combat_damage_from_source_filter(
                    source_filter,
                    duration.clone(),
                ),
            ));
        }
        if let Some((source_filter, excluded_target)) =
            parse_prevent_damage_source_excluding_target(source_tokens)?
        {
            return Ok(Some(
                EffectAst::subject_verb_prevent_all_combat_damage_from_source_filter_excluding_target(
                    source_filter,
                    excluded_target,
                    duration.clone(),
                ),
            ));
        }
        if source_tokens
            .first()
            .and_then(OwnedLexToken::as_word)
            .is_some_and(is_prevent_damage_source_head_word)
            || is_prevent_damage_explicit_target_source(source_tokens)
        {
            let (source, has_color_condition) =
                parse_prevent_damage_source_target_lexed(source_tokens, &words)?;
            return Ok(Some(prevent_damage_effect_with_optional_condition(
                source,
                has_color_condition,
                false,
                duration.clone(),
            )));
        }
        if let Ok(source_filter) = parse_object_filter(source_tokens, false) {
            return Ok(Some(
                EffectAst::subject_verb_prevent_all_combat_damage_from_source_filter(
                    source_filter,
                    duration.clone(),
                ),
            ));
        }
        let (source, has_color_condition) =
            parse_prevent_damage_source_target_lexed(source_tokens, &words)?;
        return Ok(Some(prevent_damage_effect_with_optional_condition(
            source,
            has_color_condition,
            false,
            duration.clone(),
        )));
    }

    if let Some((_, source_tokens)) =
        primitives::strip_lexed_prefix_phrases(&core_tokens, PREVENT_DAMAGE_TO_AND_BY_PREFIXES)
    {
        // CR 615.1: "dealt to and dealt by" prevents both directions.
        let (source, has_color_condition) =
            parse_prevent_damage_source_target_lexed(source_tokens, &words)?;
        if !has_color_condition {
            return Ok(Some(
                EffectAst::subject_verb_prevent_all_combat_damage_to_and_from_source(
                    source,
                    duration.clone(),
                ),
            ));
        }
        return Ok(Some(prevent_damage_effect_with_optional_condition(
            source,
            has_color_condition,
            false,
            duration.clone(),
        )));
    }

    if let Some((_, target_tokens)) =
        primitives::strip_lexed_prefix_phrases(&core_tokens, PREVENT_DAMAGE_TO_PREFIXES)
    {
        return parse_prevent_damage_target_scope_lexed(target_tokens, &words, duration.clone());
    }

    if let Some(would_deal) = primitives::parse_word_sequence_span(&core_words, &["would", "deal"])
    {
        let would_idx = would_deal.start;
        let Some(source_clause) = core_clause.before_word(would_idx) else {
            return Ok(None);
        };
        let source_tokens = source_clause.tokens();
        // "Prevent all combat damage that other creatures would deal this
        // turn" (Haze Frog): a relative "that" before a plural source set,
        // not the demonstrative of "that creature would deal".
        let source_tokens = if source_tokens.len() > 1
            && source_tokens.first().is_some_and(|token| token.is_word("that"))
            && source_tokens.last().is_some_and(|token| {
                token.is_any_word(&[
                    "sources",
                    "creatures",
                    "permanents",
                    "spells",
                    "artifacts",
                    "enchantments",
                    "planeswalkers",
                ])
            }) {
            crate::word_claims::claim_tokens(&source_tokens[..1]);
            &source_tokens[1..]
        } else {
            source_tokens
        };
        let damage_tail = core_clause
            .after_words(would_idx + 2)
            .map(|part| trim_edge_punctuation_tokens(part.tokens()))
            .unwrap_or(&[]);
        if !damage_tail.is_empty() && !prevent_damage_shares_color_clause_lexed(damage_tail) {
            return Err(CardTextError::ParseError(
                "combat source prevention cannot omit a recipient or trailing condition".into(),
            ));
        }
        // "a creature of your choice would deal": one chosen matching source,
        // not every object the filter describes.
        let source_words = crate::lexer::token_word_refs(source_tokens);
        if source_words.len() > 3
            && source_words.ends_with(&["of", "your", "choice"])
            && let Some(chosen_tokens) = source_tokens.get(..source_tokens.len().saturating_sub(3))
            && !chosen_tokens.iter().any(|token| token.matches_word("source"))
            && !is_prevent_damage_explicit_target_source(chosen_tokens)
            && let Ok(source_filter) = parse_object_filter(chosen_tokens, false)
        {
            // "of your choice": the chooser of the one matching source.
            crate::word_claims::claim_tokens(&source_tokens[source_tokens.len() - 3..]);
            return Ok(Some(
                EffectAst::subject_verb_prevent_all_combat_damage_from_chosen_source_filter(
                    source_filter,
                    duration.clone(),
                ),
            ));
        }
        if !source_tokens
            .first()
            .and_then(OwnedLexToken::as_word)
            .is_some_and(is_prevent_damage_source_head_word)
            && !is_prevent_damage_explicit_target_source(source_tokens)
            && let Ok(source_filter) = parse_object_filter(source_tokens, false)
        {
            return Ok(Some(
                EffectAst::subject_verb_prevent_all_combat_damage_from_source_filter(
                    source_filter,
                    duration.clone(),
                ),
            ));
        }
        let (source, has_color_condition) =
            parse_prevent_damage_source_target_lexed(source_tokens, &words)?;
        let damage_tail = core_clause
            .after_words(would_idx + 2)
            .map(|part| part.tokens())
            .unwrap_or(&[]);
        let has_color_condition =
            has_color_condition || prevent_damage_shares_color_clause_lexed(damage_tail);
        return Ok(Some(prevent_damage_effect_with_optional_condition(
            source,
            has_color_condition,
            true,
            duration.clone(),
        )));
    }

    Err(CardTextError::ParseError(format!(
        "unsupported prevent-all-combat-damage clause tail (clause: '{}')",
        words.join(" ")
    )))
}

pub fn parse_prevent_damage_source_target_lexed(
    tokens: &[OwnedLexToken],
    clause_words: &[&str],
) -> Result<(TargetAst, bool), CardTextError> {
    if tokens.is_empty() {
        return Err(CardTextError::ParseError(format!(
            "missing prevent-all source target (clause: '{}')",
            clause_words.join(" ")
        )));
    }

    let (tokens, has_color_condition) = strip_prevent_damage_shares_color_clause_lexed(tokens);
    // "dealt to and dealt by the creature" (Delirium): a definite singular
    // noun is an anaphor for the object the earlier instruction named, the
    // same reading the pump and sacrifice clauses give "the creature".
    if matches!(
        token_word_refs(tokens).as_slice(),
        ["the", "creature" | "permanent" | "artifact"]
    ) {
        // The definite noun read whole as the anaphor.
        crate::word_claims::claim_tokens(tokens);
        return Ok((
            TargetAst::Tagged(
                crate::tag::CompilerReferenceTag::It.bind(),
                span_from_tokens(tokens),
            ),
            has_color_condition,
        ));
    }
    let source_words = crate::util::non_article_token_word_refs(tokens);
    let is_explicit_reference =
        tokens_contain_any_non_article_word(tokens, &["target", "this", "that", "it"])
            || source_words
                .first()
                .is_some_and(|word| is_prevent_damage_explicit_reference_word(word));
    if !is_explicit_reference {
        return Err(CardTextError::ParseError(format!(
            "unsupported prevent-all source target '{}'",
            source_words.join(" ")
        )));
    }

    let source = parse_target_phrase(tokens)?;
    match source {
        TargetAst::Source(_)
        | TargetAst::Object(_, _, _)
        | TargetAst::Tagged(_, _)
        | TargetAst::WithCount(_, _)
        | TargetAst::WithCountValue(_, _, _) => Ok((source, has_color_condition)),
        _ => Err(CardTextError::ParseError(format!(
            "unsupported prevent-all source target '{}'",
            token_word_refs(tokens).join(" ")
        ))),
    }
}

fn prevent_damage_effect_with_optional_condition(
    source: TargetAst,
    has_color_condition: bool,
    source_would_deal_surface: bool,
    duration: crate::effect::Until,
) -> EffectAst {
    let condition_filter = match &source {
        TargetAst::Object(filter, _, _) => Some(filter.clone()),
        _ => None,
    };
    let prevent = if source_would_deal_surface {
        EffectAst::subject_verb_prevent_all_combat_damage_source_would_deal(source, duration)
    } else {
        EffectAst::subject_verb_prevent_all_combat_damage_from_source(source, duration)
    };
    if has_color_condition {
        let predicate = condition_filter.map_or_else(
            || {
                PredicateAst::TargetMatches(
                    ObjectFilter::default()
                        .shares_color_with_tagged(crate::tag::CompilerReferenceTag::It.bind()),
                )
            },
            |filter| {
                PredicateAst::TargetMatches(
                    filter.shares_color_with_tagged(crate::tag::CompilerReferenceTag::It.bind()),
                )
            },
        );
        EffectAst::Conditionals(ConditionalEffectAst::Conditional {
            predicate,
            if_true: vec![prevent],
            if_false: Vec::new(),
        })
    } else {
        prevent
    }
}

fn prevent_damage_shares_color_clause_lexed(tokens: &[OwnedLexToken]) -> bool {
    let words = crate::util::non_article_token_word_refs(tokens);
    [
        &["if", "it", "shares", "color", "with", "that", "permanent"][..],
        &["if", "it", "shares", "color", "with", "that", "object"][..],
        &["if", "it", "shares", "color", "with", "that", "creature"][..],
        &["if", "it", "shares", "color", "with", "it"][..],
    ]
    .iter()
    .any(|expected| primitives::parse_word_sequence_complete(&words, expected).is_some())
}

fn strip_prevent_damage_shares_color_clause_lexed(
    tokens: &[OwnedLexToken],
) -> (&[OwnedLexToken], bool) {
    let clause = LexedClause::new(tokens);
    let Some(if_idx) = clause.parse_last_word_position("if") else {
        return (tokens, false);
    };
    let Some(if_clause) = clause.from_word(if_idx) else {
        return (tokens, false);
    };
    if prevent_damage_shares_color_clause_lexed(if_clause.tokens())
        && let Some(head) = clause.before_word(if_idx)
    {
        return (head.tokens(), true);
    }
    (tokens, false)
}

pub fn parse_prevent_damage_target_scope_lexed(
    tokens: &[OwnedLexToken],
    clause_words: &[&str],
    duration: crate::effect::Until,
) -> Result<Option<EffectAst>, CardTextError> {
    if tokens.is_empty() {
        return Err(CardTextError::ParseError(format!(
            "missing prevent-all target scope (clause: '{}')",
            clause_words.join(" ")
        )));
    }

    let target_words = crate::util::non_article_token_word_refs(tokens);
    if target_words.len() == 1
        && target_words
            .first()
            .is_some_and(|word| matches!(*word, "player" | "players"))
    {
        // The recipient scope ("[each] player(s)").
        crate::word_claims::claim_tokens(tokens);
        return Ok(Some(
            EffectAst::subject_verb_prevent_all_combat_damage_to_players(duration),
        ));
    }
    if target_words.len() == 1 && target_words.first().is_some_and(|word| *word == "you") {
        crate::word_claims::claim_tokens(tokens);
        return Ok(Some(
            EffectAst::subject_verb_prevent_all_combat_damage_to_you(duration),
        ));
    }

    let target =
        crate::effect_sentences::clause_pattern_helpers::parse_prevention_target_phrase(tokens)?;
    Ok(Some(
        EffectAst::subject_verb_prevent_all_combat_damage_to_target(target, duration),
    ))
}

fn conditional_sentence_family_head<'a>(
    input: &mut LexStream<'a>,
) -> Result<(), ErrMode<ContextError>> {
    alt((
        primitives::phrase(&["then", "if"]),
        (
            conditional_label_phrase,
            opt(conditional_label_delimiter),
            primitives::kw("if"),
        )
            .void(),
        primitives::kw("if").void(),
    ))
    .parse_next(input)
}

pub fn split_conditional_sentence_family_head_lexed(
    tokens: &[OwnedLexToken],
) -> Option<&[OwnedLexToken]> {
    let (_, rest) = primitives::parse_prefix(tokens, conditional_sentence_family_head)?;
    let consumed = tokens.len().checked_sub(rest.len())?;
    consumed.checked_sub(1).map(|if_idx| &tokens[if_idx..])
}

/// "If it doesn't have \"<ability>,\" it gains that ability." (Musician): the
/// condition names the exact ability the consequence grants, so it is the
/// grant's own presence gate, not a predicate. Parse the consequence as the
/// plain grant "<subject> gains \"<ability>\"" and mark that grant to skip a
/// recipient that already has the ability. The quoted ability's closing comma
/// belongs to the outer sentence.
fn parse_grant_quoted_ability_if_absent_lexed(
    tokens: &[OwnedLexToken],
    parse_effect_chain_lexed: fn(&[OwnedLexToken]) -> Result<Vec<EffectAst>, CardTextError>,
) -> Option<Vec<EffectAst>> {
    if !tokens.first().is_some_and(|token| token.is_word("if")) {
        return None;
    }
    let open = tokens.iter().position(OwnedLexToken::is_quote)?;
    let close = open + 1 + tokens[open + 1..].iter().position(OwnedLexToken::is_quote)?;
    let head = &tokens[1..open];
    let ends_with_have = head.last().is_some_and(|token| token.is_word("have"));
    let subject_len = if ends_with_have
        && head.len() >= 3
        && head[head.len() - 2]
            .as_word()
            .is_some_and(is_dont_negation_word)
    {
        head.len() - 2
    } else if ends_with_have
        && head.len() >= 4
        && head[head.len() - 2].is_word("not")
        && head[head.len() - 3].is_any_word(&["does", "do"])
    {
        head.len() - 3
    } else {
        return None;
    };
    let subject = &head[..subject_len];
    let mut inner = &tokens[open + 1..close];
    while inner.last().is_some_and(OwnedLexToken::is_comma) {
        inner = &inner[..inner.len() - 1];
    }
    if inner.is_empty() {
        return None;
    }
    let mut tail = &tokens[close + 1..];
    while tail.last().is_some_and(OwnedLexToken::is_period) {
        tail = &tail[..tail.len() - 1];
    }
    let tail = trim_lexed_commas(tail);
    if tail.len() != subject_len + 3 || tail.iter().any(OwnedLexToken::is_quote) {
        return None;
    }
    let (tail_subject, verb) = tail.split_at(subject_len);
    if token_word_refs(tail_subject) != token_word_refs(subject)
        || !verb[0].is_any_word(&["gains", "gain"])
        || !verb[1].is_word("that")
        || !verb[2].is_word("ability")
    {
        return None;
    }
    let mut grant_tokens = tail_subject.to_vec();
    grant_tokens.push(verb[0].clone());
    grant_tokens.push(tokens[open].clone());
    grant_tokens.extend_from_slice(inner);
    grant_tokens.push(tokens[close].clone());
    let mut effects = parse_effect_chain_lexed(&grant_tokens).ok()?;
    let mut flagged = 0usize;
    for effect in &mut effects {
        if let EffectAst::SubjectVerb(crate::cards::builders::SubjectVerbEffectAst {
            action:
                SubjectVerbActionAst::Grants(
                    crate::cards::builders::GrantActionAst::GrantAbilitiesToTarget {
                        only_if_absent,
                        abilities,
                        condition: None,
                        ..
                    },
                ),
            ..
        }) = effect
            && !abilities.is_empty()
        {
            *only_if_absent = true;
            flagged += 1;
        }
    }
    if flagged == 1 {
        // The condition's subject and negated "have" (the quoted ability
        // reads itself in the grant) are the presence gate matched above.
        crate::word_claims::claim_tokens(&tokens[..open]);
    }
    (flagged == 1).then_some(effects)
}

pub fn parse_conditional_sentence_with_grammar_entrypoint_lexed(
    tokens: &[OwnedLexToken],
    parse_effect_chain_lexed: fn(&[OwnedLexToken]) -> Result<Vec<EffectAst>, CardTextError>,
) -> Result<Vec<EffectAst>, CardTextError> {
    if tokens.first().is_some_and(|token| token.is_word("if"))
        && let Some(comma) = tokens.iter().position(|token| token.is_comma())
        && let Some(shape) = parse_unless_pays_shape_tokens(&tokens[1..comma])
        && parser_token_word_refs(shape.player_tokens) == ["any", "player"]
    {
        let (player, cost) = crate::effect_sentences::parse_unless_pays_clause(&tokens[1..comma])?;
        let mut consequence = parse_effect_chain_lexed(&tokens[comma + 1..])?;
        for effect in &mut consequence {
            // An imperative consequence is performed by the ability's
            // controller, independently of which player accepted the offer.
            crate::effect_sentences::bind_implicit_player_context(effect, PlayerAst::You);
        }
        return Ok(vec![EffectAst::Conditionals(ConditionalEffectAst::IfEffectResult {
            effect: Box::new(EffectAst::Conditionals(ConditionalEffectAst::UnlessPays {
                effects: Vec::new(), player, cost, before_delayed_step: false,
            })),
            // UnlessPays reports Declined exactly when a cost was paid.
            predicate: crate::effect::EffectPredicate::WasDeclined,
            if_true: consequence,
        })]);
    }
    if let Some(effects) = single_target_retarget::parse(tokens)? {
        return Ok(effects);
    }
    // A condition can introduce a target without making its predicate part of
    // target legality. Declare that target first, then test the chosen type at
    // resolution. The whole consequence remains inside the condition.
    if tokens.first().is_some_and(|token| token.is_word("if"))
        && tokens.get(1).is_some_and(|token| token.is_word("target"))
        && let Some(comma) = tokens.iter().position(|token| token.is_comma())
        && let Some(is_index) = tokens[..comma].iter().position(|token| token.matches_word("is"))
    {
        let predicate_words = parser_token_word_refs(&tokens[is_index + 1..comma]);
        if matches!(
            predicate_words.as_slice(),
            ["chosen", "type"] | ["the", "chosen", "type"]
        ) {
            let target = parse_target_phrase(&tokens[1..is_index])?;
            let mut matching = ObjectFilter::default();
            matching.chosen_creature_type = true;
            let if_true = parse_effect_chain_lexed(&tokens[comma + 1..])?;
            crate::word_claims::claim_tokens(&tokens[is_index..comma]);
            return Ok(vec![
                EffectAst::subject_verb_explicit_target_only(target),
                EffectAst::Conditionals(ConditionalEffectAst::Conditional {
                    predicate: PredicateAst::TargetMatches(matching),
                    if_true,
                    if_false: Vec::new(),
                }),
            ]);
        }
    }
    if let Some(effects) = leading_condition_targets::leading_object_target_condition(
        tokens,
        parse_effect_chain_lexed,
    ) {
        return Ok(effects);
    }
    if let Some(effects) = leading_condition_targets::leading_definite_reference_condition(
        tokens,
        parse_effect_chain_lexed,
    ) {
        return Ok(effects);
    }
    // A result-memory gate and a live state gate can be alternatives. Test
    // the live gate first and consult the prior result only in its false arm,
    // so the consequence executes once even when both alternatives are true.
    if tokens.first().is_some_and(|token| token.is_word("if"))
        && let Some(comma) = tokens.iter().position(|token| token.is_comma())
        && let Some(or) = tokens[..comma].windows(2).position(|pair|
            pair[0].matches_word("or") && pair[1].matches_word("if"))
        && let Some(result) = super::structure::parse_if_result_predicate(&tokens[1..or])
    {
        let predicate = super::structure::parse_predicate_with_grammar_entrypoint_lexed(&tokens[or + 2..comma])?;
        let effects = parse_effect_chain_lexed(&tokens[comma + 1..])?;
        // The "or if" joining the two alternative gates.
        crate::word_claims::claim_tokens(&tokens[or..or + 2]);
        return Ok(vec![EffectAst::Conditionals(ConditionalEffectAst::Conditional {
            predicate,
            if_true: effects.clone(),
            if_false: vec![EffectAst::Conditionals(ConditionalEffectAst::IfResult {
                predicate: result,
                effects,
            })],
        })]);
    }
    if let Some(effects) =
        parse_grant_quoted_ability_if_absent_lexed(tokens, parse_effect_chain_lexed)
    {
        return Ok(effects);
    }
    let mut split = split_if_clause_lexed(tokens, parse_effect_chain_lexed)?;
    if let IfClausePredicateSpec::Conditional(predicate) = &split.predicate {
        crate::clause_support::bind_intervening_life_gained_that_many(predicate, &mut split.effects);
    }

    match split.predicate {
        IfClausePredicateSpec::Conditional(predicate) => {
            let mut effects = life_condition_targets::target_prelude(&predicate, tokens)?;
            effects.push(EffectAst::Conditionals(ConditionalEffectAst::Conditional {
                predicate,
                if_true: split.effects,
                if_false: Vec::new(),
            }));
            Ok(effects)
        }
        IfClausePredicateSpec::Result(predicate) => Ok(vec![EffectAst::Conditionals(
            ConditionalEffectAst::IfResult {
                predicate,
                effects: split.effects,
            },
        )]),
    }
}

pub fn parse_conditional_sentence_family_lexed(
    tokens: &[OwnedLexToken],
    parse_effect_chain_lexed: fn(&[OwnedLexToken]) -> Result<Vec<EffectAst>, CardTextError>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let Some(conditional_tokens) = split_conditional_sentence_family_head_lexed(tokens) else {
        return Ok(None);
    };

    parse_conditional_sentence_with_grammar_entrypoint_lexed(
        conditional_tokens,
        parse_effect_chain_lexed,
    )
    .map(Some)
}

/// Parse the player subject of a resolving rule that removes maximum hand
/// size for the rest of the game.
///
/// The duration is intentionally part of this grammar. A bare "You have no
/// maximum hand size" is a static ability, while the same words followed by
/// "for the rest of the game" establish a rule as a resolving effect.
pub fn parse_persistent_no_maximum_hand_size_player_lexed(
    tokens: &[OwnedLexToken],
) -> Option<PlayerFilter> {
    parse_persistent_maximum_hand_size_rule_lexed(tokens).map(|(restriction, _)| match restriction {
        crate::effect::Restriction::NoMaximumHandSize(player)
        | crate::effect::Restriction::ReduceMaximumHandSize(player, _) => player,
        _ => PlayerFilter::You,
    })
}

/// A resolving maximum-hand-size rule: either "no maximum hand size" or
/// "<player's> maximum hand size is reduced by N" (Inspired Idea), each with
/// its authored duration.
pub fn parse_persistent_maximum_hand_size_rule_lexed(
    tokens: &[OwnedLexToken],
) -> Option<(crate::effect::Restriction, crate::effect::Until)> {
    if let Some((player, until)) = parse_persistent_no_maximum_hand_size_lexed(tokens) {
        return Some((crate::effect::Restriction::no_maximum_hand_size(player), until));
    }
    parse_persistent_reduced_maximum_hand_size_lexed(tokens)
}

/// "Your maximum hand size is reduced by three for the rest of the game."
/// (Inspired Idea). Only the explicit duration makes this a resolving rule;
/// the bare sentence is the static ability.
fn parse_persistent_reduced_maximum_hand_size_lexed(
    tokens: &[OwnedLexToken],
) -> Option<(crate::effect::Restriction, crate::effect::Until)> {
    let words = token_word_refs(tokens);
    let (player, subject_words) = match words.as_slice() {
        ["your", ..] => (PlayerFilter::You, 1),
        ["each", "player's" | "players", ..] => (PlayerFilter::Any, 2),
        ["each", "opponent's" | "opponents", ..] => (PlayerFilter::Opponent, 2),
        _ => return None,
    };
    let rest = &words[subject_words..];
    let ["maximum", "hand", "size", "is", "reduced", "by", amount, duration @ ..] = rest else {
        return None;
    };
    let amount = crate::util::parse_number_word_u32(amount)?;
    let until = match duration {
        ["for", "the", "rest", "of", "the", "game"] => crate::effect::Until::Forever,
        ["until", "your", "next", "turn"] => crate::effect::Until::YourNextTurn,
        ["until", "end", "of", "turn"] | ["this", "turn"] => crate::effect::Until::EndOfTurn,
        _ => return None,
    };
    crate::word_claims::claim_words(&words);
    Some((
        crate::effect::Restriction::reduce_maximum_hand_size(player, amount),
        until,
    ))
}

/// Parse a resolving "no maximum hand size" rule together with its authored
/// duration ("for the rest of the game", "until your next turn", "until end
/// of turn", "this turn").
pub fn parse_persistent_no_maximum_hand_size_lexed(
    tokens: &[OwnedLexToken],
) -> Option<(PlayerFilter, crate::effect::Until)> {
    let words = token_word_refs(tokens);
    let (player, subject_words) = if crate::word_primitives::parse_sequence_prefix(&words, &["you"])
    {
        (PlayerFilter::You, 1)
    } else if crate::word_primitives::parse_sequence_prefix(&words, &["each", "player"]) {
        (PlayerFilter::Any, 2)
    } else if crate::word_primitives::parse_sequence_prefix(&words, &["each", "opponent"]) {
        (PlayerFilter::Opponent, 2)
    } else {
        return None;
    };
    let rest = &words[subject_words..];
    if !crate::word_primitives::parse_choice_sequence_prefix(
        rest,
        &[
            &["have", "has"],
            &["no"],
            &["maximum"],
            &["hand"],
            &["size"],
        ],
    ) {
        return None;
    }
    let until = match &rest[5..] {
        ["for", "the", "rest", "of", "the", "game"] => crate::effect::Until::Forever,
        ["until", "your", "next", "turn"] => crate::effect::Until::YourNextTurn,
        ["until", "end", "of", "turn"] | ["this", "turn"] => crate::effect::Until::EndOfTurn,
        _ => return None,
    };
    Some((player, until))
}

/// The player who retains mana in "<subject> don't lose this mana as steps and
/// phases end". A pronoun subject ("they", "that player") names the player the
/// surrounding sentence already introduced (for example the player who just
/// added the mana), not the ability's controller.
/// "you don't lose unspent red mana as steps and phases end" (The Last Agni
/// Kai): the retained mana is only of the named color.
fn dont_lose_mana_color(words: &[&str]) -> Option<crate::color::Color> {
    let mana = words.iter().position(|word| *word == "mana")?;
    let color_word = *words.get(mana.checked_sub(1)?)?;
    crate::color::Color::from_name(color_word)
}

/// Claim "don't lose this [color] mana as steps and phases end [this turn]"
/// when the retention sentence is exactly that shape after its subject; a
/// looser sentence keeps its unread words.
fn claim_dont_lose_mana_words(words: &[&str]) {
    fn take<'a, 'b>(rest: &mut &'a [&'b str], expected: &[&'static str]) -> bool {
        if rest.starts_with(expected) {
            *rest = &rest[expected.len()..];
            true
        } else {
            false
        }
    }
    let Some(negation) = words
        .iter()
        .position(|word| matches!(*word, "dont" | "don't" | "doesnt" | "doesn't"))
    else {
        return;
    };
    let mut rest = &words[negation + 1..];
    if !take(&mut rest, &["lose"]) {
        return;
    }
    // "this mana" or "unspent [red] mana" (The Last Agni Kai).
    if !take(&mut rest, &["this"]) {
        take(&mut rest, &["unspent"]);
    }
    if !take(&mut rest, &["mana"]) {
        // A color between "this" and "mana" ("this red mana").
        if !rest.first().is_some_and(|word| crate::color::Color::from_name(word).is_some()) {
            return;
        }
        rest = &rest[1..];
        if !take(&mut rest, &["mana"]) {
            return;
        }
    }
    if !take(&mut rest, &["as", "steps"]) {
        return;
    }
    take(&mut rest, &["and", "phases"]);
    if !take(&mut rest, &["end"]) {
        return;
    }
    take(&mut rest, &["this", "turn"]);
    if rest.is_empty() {
        crate::word_claims::claim_words(&words[negation..]);
        // The retaining player: "you", "they" / "that player" (the player
        // `dont_lose_mana_subject_player` binds).
        let subject_start = negation
            .checked_sub(2)
            .filter(|start| words[*start..negation] == ["that", "player"])
            .or_else(|| {
                negation
                    .checked_sub(1)
                    .filter(|start| matches!(words[*start], "they" | "you"))
            });
        if let Some(start) = subject_start {
            crate::word_claims::claim_words(&words[start..negation]);
        }
    }
}

fn dont_lose_mana_subject_player(words: &[&str]) -> PlayerAst {
    let Some(negation) = words
        .iter()
        .position(|word| matches!(*word, "dont" | "don't" | "do" | "doesnt" | "doesn't"))
    else {
        return PlayerAst::Implicit;
    };
    let mut subject = &words[..negation];
    if let Some(rest) = subject.strip_prefix(&["until", "end", "of", "turn"][..]) {
        subject = rest;
    }
    match subject {
        ["they"] | ["that", "player"] => PlayerAst::That,
        _ => PlayerAst::Implicit,
    }
}

pub(crate) fn parse_counted_next_untap_steps(
    tokens: &[OwnedLexToken],
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = crate::util::trim_edge_punctuation_tokens(tokens);
    let words = crate::lexer::token_word_refs(tokens);
    let Some(next) = words.iter().position(|word| *word == "next") else {
        return Ok(None);
    };
    let (Some(count_word), Some(untap), Some(steps)) =
        (words.get(next + 1), words.get(next + 2), words.get(next + 3))
    else {
        return Ok(None);
    };
    if *untap != "untap" || *steps != "steps" || next + 4 != words.len() {
        return Ok(None);
    }
    let Some(count) = crate::util::parse_number_word_u32(count_word).filter(|count| *count >= 2)
    else {
        return Ok(None);
    };
    let Some(count_token) = crate::lexer::TokenWordView::new(tokens)
        .map_word_or_end_to_token_boundary(next + 1)
    else {
        return Ok(None);
    };
    // Read the single-step sentence, then widen its duration.
    let mut single = tokens[..count_token].to_vec();
    single.push(OwnedLexToken::word("untap", crate::cards::builders::TextSpan::synthetic()));
    // Multiple controllers each have one next step; retain that plural
    // agreement while removing only the count from the duration.
    let step = if next >= 2 && words[next - 2] == "their" { "steps" } else { "step" };
    single.push(OwnedLexToken::word(step, crate::cards::builders::TextSpan::synthetic()));
    let mut effects = match parse_cant_effect_sentence_with_grammar_entrypoint_lexed(&single)? {
        Some(effects) => effects,
        None => return Ok(None),
    };
    let mut widened = 0;
    for effect in &mut effects {
        if let EffectAst::SubjectVerb(subject_verb) = effect
            && let crate::cards::builders::SubjectVerbActionAst::Cant {
                restriction: crate::effect::Restriction::Untap(_),
                duration: crate::effect::Until::ControllersNextUntapStep,
                duration_surface,
                ..
            } = &mut subject_verb.action
        {
            *duration_surface = crate::effect::RestrictionDurationSurface::NextUntapSteps(count);
            widened += 1;
        }
    }
    if widened != 1 {
        return Ok(None);
    }
    // The authored "untap steps" replaced by synthetic tokens above.
    crate::word_claims::claim_words(&words[next + 1..]);
    Ok(Some(effects))
}

/// Bind a named untap-step owner to the player targeted by this instruction.
pub(crate) fn parse_named_player_untap_restriction(
    tokens: &[OwnedLexToken],
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let Some(negation) = super::activation_restrictions::parse_activation_negation_span_tokens(tokens) else {
        return Ok(None);
    };
    let tail = parser_token_word_refs(&tokens[negation.end..]);
    let explicit_player = tail == ["untap", "during", "target", "players", "next", "untap", "step"];
    // "Lands target player controls don't untap during their next untap
    // step" (Mana Vapors, Exhaustion): with the subject bound to the target
    // player's permanents, "their" is that player (the shared controller).
    let referenced_player = tail == ["untap", "during", "that", "players", "next", "untap", "step"]
        || tail == ["untap", "during", "their", "next", "untap", "step"];
    if !explicit_player && !referenced_player { return Ok(None); }
    let subject = &tokens[..negation.first];
    let (object_tokens, player, controller_bound) = if let Some(target) = subject.iter().position(|token| token.matches_word("target")) {
        let player_words = parser_token_word_refs(&subject[target..]);
        let player = match player_words.as_slice() {
            ["target", "opponent", "controls"] => PlayerFilter::Opponent,
            ["target", "player", "controls"] => PlayerFilter::Any,
            _ => return Ok(None),
        };
        if !referenced_player { return Ok(None); }
        (&subject[..target], player, true)
    } else if explicit_player {
        (subject, PlayerFilter::Any, false)
    } else {
        // A prior target's demonstrative is handled by the existing reader.
        return Ok(None);
    };
    let mut filter = parse_object_filter(object_tokens, false)?;
    filter.zone = Some(Zone::Battlefield);
    // The player phrase, the negation and the untap-step tail matched above.
    crate::word_claims::claim_tokens(&subject[object_tokens.len()..]);
    crate::word_claims::claim_tokens(&tokens[negation.first..]);
    let target = TargetAst::Player(player.clone(), span_from_tokens(tokens));
    let player = PlayerFilter::Target(Box::new(player));
    if controller_bound { filter.controller = Some(player.clone()); }
    Ok(Some(vec![
        EffectAst::subject_verb_target_only(target),
        EffectAst::subject_verb_cant(
            crate::effect::Restriction::Untap(filter),
            crate::effect::Until::PlayersNextUntapStep { player },
            None,
        ),
    ]))
}

/// "Tatsunari and target Frog you control can't be blocked this turn except
/// by creatures with flying or reach.": a source reference coordinated with a
/// target shares one restriction; each subject gets its own copy.
pub(crate) fn parse_source_and_target_cant_effect(
    tokens: &[OwnedLexToken],
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let Some(negation) =
        crate::grammar::activation_restrictions::parse_activation_negation_span_tokens(tokens)
    else {
        return Ok(None);
    };
    let subject = &tokens[..negation.first];
    let Some(and_index) = subject.iter().position(|token| token.matches_word("and")) else {
        return Ok(None);
    };
    let left = &subject[..and_index];
    let right = &subject[and_index + 1..];
    let left_words = token_word_refs(left);
    if !matches!(
        left_words.as_slice(),
        // A self-name normalizes to the bare source word ("Tatsunari and
        // target Frog you control can't be blocked ...").
        ["this", "creature" | "permanent"] | ["this"]
    ) || !right.first().is_some_and(|token| token.is_word("target"))
        || subject.iter().any(OwnedLexToken::is_comma)
    {
        return Ok(None);
    }
    let tail = &tokens[negation.first..];
    let mut effects = Vec::new();
    for part in [left, right] {
        let mut sentence = part.to_vec();
        sentence.extend_from_slice(tail);
        let Some(parsed) = parse_cant_effect_sentence_with_grammar_entrypoint_lexed(&sentence)?
        else {
            return Ok(None);
        };
        effects.extend(parsed);
    }
    Ok(Some(effects))
}

pub fn parse_cant_effect_sentence_with_grammar_entrypoint_lexed(
    tokens: &[OwnedLexToken],
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    if let Some(effects) = parse_source_and_target_cant_effect(tokens)? {
        return Ok(Some(effects));
    }
    if let Some(effects) = parse_named_player_untap_restriction(tokens)? {
        return Ok(Some(effects));
    }
    if let Some(effects) = parse_counted_next_untap_steps(tokens)? {
        return Ok(Some(effects));
    }
    let words = token_word_refs(tokens);
    let parser_words = parser_token_word_refs(tokens);
    if crate::word_primitives::parse_choice_sequence_complete(
        &parser_words,
        &[
            &["this"],
            &["creature"],
            &["cant", "can't"],
            &["be"],
            &["blocked"],
            &["this"],
            &["combat"],
        ],
    ) {
        return Ok(Some(vec![EffectAst::subject_verb_cant(
            crate::effect::Restriction::be_blocked(ObjectFilter::source_with_surface(
                crate::target::SourceReferenceSurface::ThisPermanentType(
                    "this creature".to_string(),
                ),
            )),
            crate::effect::Until::EndOfCombat,
            None,
        )]));
    }
    if crate::word_primitives::parse_choice_sequence_complete(
        &parser_words,
        &[
            &["that"],
            &["creature"],
            &["doesnt", "doesn't"],
            &["untap"],
            &["during"],
            &["its"],
            &["controllers"],
            &["next"],
            &["untap"],
            &["step"],
        ],
    ) {
        // Keep the head noun: "that creature" can skip a newer antecedent
        // it cannot name (the cards just milled or revealed).
        let mut that_creature = ObjectFilter::tagged(crate::tag::CompilerReferenceTag::It.bind());
        that_creature.card_types = vec![crate::types::CardType::Creature];
        return Ok(Some(vec![EffectAst::subject_verb_cant(
            crate::effect::Restriction::Untap(that_creature),
            crate::effect::Until::ControllersNextUntapStep,
            None,
        )]));
    }
    if words.get(..3).is_some_and(|prefix| {
        matches!(
            prefix,
            [
                "each",
                "opponent" | "opponents" | "player" | "players",
                "who"
            ]
        )
    }) || words.get(..4).is_some_and(|prefix| {
        matches!(
            prefix,
            [
                "for",
                "each",
                "opponent" | "opponents" | "player" | "players",
                "who"
            ]
        )
    }) {
        return Ok(None);
    }

    if let Some(effects) = parse_mana_gated_restriction_pair(tokens)? {
        return Ok(Some(effects));
    }
    // "Ferocious — If you control a creature with power 4 or greater, those
    // creatures don't untap during their controllers' next untap steps."
    // (Icy Blast, Send to Sleep): a leading state condition over a restriction
    // on objects an earlier instruction named. The condition is checked as the
    // instruction resolves, so it gates the restriction effect itself.
    if let Some(conditional) = parse_leading_condition_anaphoric_cant_sentence(tokens)? {
        return Ok(Some(conditional));
    }

    if let Some((restriction, until)) = parse_persistent_maximum_hand_size_rule_lexed(tokens) {
        return Ok(Some(vec![EffectAst::subject_verb_cant(
            restriction,
            until,
            None,
        )]));
    }

    if let Some(effect) = parse_next_turn_attack_ban_sentence(tokens) {
        return Ok(Some(vec![effect]));
    }

    if let Some(prefix_tokens) = split_cant_sentence_next_turn_prefix_lexed(tokens) {
        let prefix_tokens = prefix_tokens.as_slice();
        if let Some(parsed) = parse_cant_restriction_clause(prefix_tokens)? {
            let next_turn_effects = match parsed.restriction {
                crate::effect::Restriction::CastSpellsMatching(player, spell_filter) => {
                    let restriction = crate::effect::Restriction::cast_spells_matching(
                        PlayerFilter::IteratedPlayer,
                        spell_filter,
                    );
                    let restriction = EffectAst::subject_verb_cant_starting(
                        restriction,
                        crate::effect::Until::EndOfTurn,
                        crate::effect::RestrictionStart::NextTurn(PlayerFilter::IteratedPlayer),
                        None,
                    );
                    match player {
                        PlayerFilter::Opponent => Some(vec![EffectAst::ForEach(
                            ForEachEffectAst::ForEachOpponent {
                                effects: vec![restriction],
                            },
                        )]),
                        PlayerFilter::IteratedPlayer => Some(vec![restriction]),
                        _ => None,
                    }
                }
                crate::effect::Restriction::CastMoreThanOneSpellEachTurn(player, spell_filter) => {
                    let restriction = crate::effect::Restriction::CastMoreThanOneSpellEachTurn(
                        PlayerFilter::IteratedPlayer,
                        spell_filter,
                    );
                    let restriction = EffectAst::subject_verb_cant_starting(
                        restriction,
                        crate::effect::Until::EndOfTurn,
                        crate::effect::RestrictionStart::NextTurn(PlayerFilter::IteratedPlayer),
                        None,
                    );
                    match player {
                        PlayerFilter::Opponent => Some(vec![EffectAst::ForEach(
                            ForEachEffectAst::ForEachOpponent {
                                effects: vec![restriction],
                            },
                        )]),
                        PlayerFilter::IteratedPlayer => Some(vec![restriction]),
                        _ => None,
                    }
                }
                _ => None,
            };

            if let Some(next_turn_effects) = next_turn_effects {
                return Ok(Some(next_turn_effects));
            }
        }
    }

    let source_tapped_duration = cant_sentence_has_source_remains_tapped_duration(tokens);
    // "Until end of combat, you don't lose this mana as steps end." (Fire
    // Lord Ozai): the same retention, ending with combat.
    if crate::word_primitives::sequence_occurs(&words, &["until", "end", "of", "combat"])
        && crate::word_primitives::sequence_occurs(&words, &["lose", "this", "mana", "as", "steps", "end"])
    {
        claim_dont_lose_mana_words(&words);
        let EffectAst::SubjectVerb(mut retention) =
            EffectAst::subject_verb_dont_lose_this_mana_as_steps_and_phases_end_this_turn_by(
                dont_lose_mana_subject_player(&words),
                dont_lose_mana_color(&words),
            )
        else {
            return Ok(None);
        };
        if let SubjectVerbActionAst::Mana(crate::cards::builders::ManaActionAst::DontLoseThisManaAsStepsAndPhasesEndThisTurn {
            until_end_of_combat,
            ..
        }) = &mut retention.action
        {
            *until_end_of_combat = true;
        }
        return Ok(Some(vec![EffectAst::SubjectVerb(retention)]));
    }
    if words_contain_all(&words, LOSE_MANA_STEPS_PHASES_END_WORDS) {
        claim_dont_lose_mana_words(&words);
        return Ok(Some(vec![
            EffectAst::subject_verb_dont_lose_this_mana_as_steps_and_phases_end_this_turn_by(
                dont_lose_mana_subject_player(&words),
                dont_lose_mana_color(&words),
            ),
        ]));
    }
    // "If the trial was failed, X can't attack or block ...": a leading
    // condition belongs to the conditional sentence, which owns its body.
    if tokens.first().is_some_and(|token| token.is_word("if")) {
        return Ok(None);
    }
    let Some(prepared_clause) = prepare_cant_sentence_restriction_clause_lexed(tokens)? else {
        return Ok(None);
    };
    let duration = prepared_clause.duration;
    // A plural subject can share one controller. Preserve the authored
    // singular step without extending the restriction beyond that step.
    let duration_surface = if duration == crate::effect::Until::ControllersNextUntapStep
        && matches!(parser_words.as_slice(), [.., "their", _, "next", "untap", "step"])
    {
        crate::effect::RestrictionDurationSurface::NextUntapSteps(1)
    } else {
        prepared_clause.duration_surface
    };
    let clause_tokens = prepared_clause.clause_tokens;

    // "damage that would reduce your life total to less than 1 reduces it to
    // 1 instead" (Angel's Grace, after its "until end of turn" duration).
    if token_word_refs(&clause_tokens).as_slice()
        == [
            "damage", "that", "would", "reduce", "your", "life", "total", "to", "less", "than",
            "1", "reduces", "it", "to", "1", "instead",
        ]
    {
        crate::word_claims::claim_tokens(&clause_tokens);
        return Ok(Some(vec![
            EffectAst::subject_verb_cant_starting_with_duration_surface(
                crate::effect::Restriction::damage_reduce_life_below_one(PlayerFilter::You),
                duration,
                crate::effect::RestrictionStart::Immediate,
                duration_surface,
                None,
            ),
        ]));
    }

    if let Some(restriction) = super::activation_costs::cant_shapes::parse_resolving_attack_tax(&clause_tokens)
    {
        return Ok(Some(vec![
            EffectAst::subject_verb_cant_starting_with_duration_surface(
                restriction,
                duration,
                crate::effect::RestrictionStart::Immediate,
                duration_surface,
                source_tapped_duration
                    .then_some(PredicateAst::Source(SourcePredicateAst::SourceIsTapped)),
            ),
        ]));
    }

    let Some(restrictions) = parse_cant_restrictions(&clause_tokens)? else {
        return Err(CardTextError::ParseError(format!(
            "unsupported restriction clause body (clause: '{}')",
            token_word_refs(&clause_tokens).join(" ")
        )));
    };

    let mut target: Option<crate::cards::builders::TargetAst> = None;
    let mut effects = Vec::new();
    for parsed in restrictions {
        if let Some(parsed_target) = parsed.target {
            if let Some(existing) = &target {
                if *existing != parsed_target {
                    return Err(CardTextError::ParseError(format!(
                        "unsupported mixed restriction targets (clause: '{}')",
                        token_word_refs(&clause_tokens).join(" ")
                    )));
                }
            } else {
                target = Some(parsed_target);
            }
        }
        effects.push(EffectAst::subject_verb_cant_starting_with_duration_surface(
            parsed.restriction,
            duration.clone(),
            crate::effect::RestrictionStart::Immediate,
            duration_surface,
            source_tapped_duration
                .then_some(PredicateAst::Source(SourcePredicateAst::SourceIsTapped)),
        ));
    }
    if let Some(target) = target {
        effects.insert(0, EffectAst::subject_verb_target_only(target));
    }

    Ok(Some(effects))
}

/// "Target player can't play lands this turn if {R} was spent to cast this
/// spell and can't cast creature spells this turn if {W} was spent to cast
/// this spell." (Moonhold): two restrictions on one target, each applied
/// only when its own mana-spent condition holds at resolution (CR 601.2h,
/// 608.2c). Both halves share the subject and its single target.
fn parse_mana_gated_restriction_pair(
    tokens: &[OwnedLexToken],
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = crate::util::trim_edge_punctuation_tokens(tokens);
    let is_cant = |token: &OwnedLexToken| {
        token.is_word("can't") || token.is_word("cant") || token.is_word("cannot")
    };
    let Some(split) = tokens
        .windows(2)
        .position(|pair| pair[0].matches_word("and") && is_cant(&pair[1]))
    else {
        return Ok(None);
    };
    let first = &tokens[..split];
    let Some(cant_idx) = first.iter().position(is_cant) else {
        return Ok(None);
    };
    let mut second = first[..cant_idx].to_vec();
    second.extend_from_slice(&tokens[split + 1..]);
    let mut target: Option<crate::cards::builders::TargetAst> = None;
    let mut gated = Vec::new();
    let mut condition_keywords = Vec::new();
    for segment in [first.to_vec(), second] {
        let Some(if_idx) = segment.iter().rposition(|token| token.matches_word("if")) else {
            return Ok(None);
        };
        condition_keywords.push(segment[if_idx].clone());
        let Some(predicate) = crate::grammar::primitives::probe_shape(
            super::filters::parse_predicate(&segment[if_idx + 1..]),
        ) else {
            return Ok(None);
        };
        if !matches!(predicate, PredicateAst::ManaSpentToCastThisSpellAtLeast { .. }) {
            return Ok(None);
        }
        let body = &segment[..if_idx];
        let body_words = token_word_refs(body);
        let Some(body) = body_words
            .ends_with(&["this", "turn"])
            .then(|| &body[..body.len().saturating_sub(2)])
        else {
            return Ok(None);
        };
        let Some(parsed) =
            crate::activation_and_restrictions::activation_restriction_clauses::parse_cant_restriction_clause(body)?
        else {
            return Ok(None);
        };
        if let Some(parsed_target) = parsed.target {
            match &target {
                Some(existing) if *existing != parsed_target => return Ok(None),
                Some(_) => {}
                None => target = Some(parsed_target),
            }
        }
        gated.push(EffectAst::Conditionals(ConditionalEffectAst::Conditional {
            predicate,
            if_true: vec![EffectAst::subject_verb_cant(
                parsed.restriction,
                crate::effect::Until::EndOfTurn,
                None,
            )],
            if_false: Vec::new(),
        }));
    }
    let Some(target) = target else {
        return Ok(None);
    };
    // Each half's "if", split from its restriction above.
    crate::word_claims::claim_tokens(&condition_keywords);
    let mut effects = vec![EffectAst::subject_verb_target_only(target)];
    effects.extend(gated);
    Ok(Some(effects))
}

fn parse_leading_condition_anaphoric_cant_sentence(
    tokens: &[OwnedLexToken],
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    if !tokens.first().is_some_and(|token| token.is_word("if")) {
        return Ok(None);
    }
    let Some(comma) = tokens.iter().position(|token| token.kind == TokenKind::Comma) else {
        return Ok(None);
    };
    let condition_tokens = &tokens[1..comma];
    let body = trim_lexed_commas(&tokens[comma + 1..]);
    // Only an anaphoric subject ("those creatures", "that creature", "they")
    // is claimed; result intros and self restrictions keep their owners.
    if condition_tokens.is_empty()
        || !body
            .first()
            .is_some_and(|token| token.is_any_word(&["those", "that", "they"]))
        || split_leading_result_prefix_lexed(tokens).is_some()
    {
        return Ok(None);
    }
    let Some(effects) = parse_cant_effect_sentence_with_grammar_entrypoint_lexed(body)? else {
        return Ok(None);
    };
    let predicate = super::filters::parse_condition_predicate_lexed(condition_tokens)?;
    Ok(Some(vec![EffectAst::Conditionals(ConditionalEffectAst::Conditional {
        predicate,
        if_true: effects,
        if_false: Vec::new(),
    })]))
}

pub fn parse_cant_effect_sentence(
    tokens: &[OwnedLexToken],
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    parse_cant_effect_sentence_with_grammar_entrypoint_lexed(tokens)
}
#[path = "effects/cant_duration_shapes.rs"]
mod cant_duration_shapes;
pub use cant_duration_shapes::*;

#[path = "effects/effects_library.rs"]
mod effects_library_programs;
pub use effects_library_programs::parse_search_library_sentence_with_grammar_entrypoint_lexed;

#[cfg(test)]
#[path = "effects/temporary_prevention_tests.rs"]
mod temporary_prevention_tests;

#[cfg(test)]
mod mixed_result_state_condition_tests {
    use super::*;
    #[test]
    fn prior_result_or_state_has_exclusive_consequence_branches() {
        let tokens = crate::lexer::lex_line("If you do or if you control another Dinosaur, you gain 3 life.", 0).unwrap();
        let effects = parse_conditional_sentence_with_grammar_entrypoint_lexed(
            &tokens, crate::effect_sentences::parse_effect_chain_lexed,
        ).unwrap();
        let [EffectAst::Conditionals(ConditionalEffectAst::Conditional {
            predicate, if_true, if_false,
        })] = effects.as_slice() else { panic!("expected state branch: {effects:?}"); };
        assert!(format!("{predicate:?}").contains("Dinosaur"));
        assert_eq!(if_true.len(), 1);
        let [EffectAst::Conditionals(ConditionalEffectAst::IfResult { predicate, effects })] = if_false.as_slice() else { panic!("expected result fallback: {if_false:?}"); };
        assert!(matches!(predicate, crate::cards::builders::IfResultPredicate::Did));
        assert_eq!(effects, if_true);
    }
}
