use crate::zone::Zone;

use super::super::lexer::{OwnedLexToken, is_authored_proper_name_phrase};
use super::shared_util::reference_shapes;
use super::{abilities, leaf, primitives};

const STATIC_LIBRARY_SEARCH_ZONE_PHRASES: &[&[&str]] = &[
    &["while", "youre", "searching", "your", "library"],
    &["while", "you're", "searching", "your", "library"],
];
const FROM_YOUR_LIBRARY_PHRASE: &[&str] = &["from", "your", "library"];
const CAST_OR_PLAY_SELF_FROM_GRAVEYARD_PHRASES: &[&[&str]] = &[
    &["cast", "this", "card", "from", "your", "graveyard"],
    &["cast", "this", "spell", "from", "your", "graveyard"],
    &["cast", "this", "permanent", "from", "your", "graveyard"],
    &["cast", "this", "creature", "from", "your", "graveyard"],
    &["cast", "this", "artifact", "from", "your", "graveyard"],
    &["cast", "this", "enchantment", "from", "your", "graveyard"],
    &["play", "this", "card", "from", "your", "graveyard"],
    &["play", "this", "permanent", "from", "your", "graveyard"],
];
const CAST_OR_PLAY_SELF_FROM_EXILE_PHRASES: &[&[&str]] = &[
    &["cast", "this", "card", "from", "exile"],
    &["play", "this", "card", "from", "exile"],
];
const CAUSES_YOU_TO_DISCARD_THIS_CARD_PHRASE: &[&str] =
    &["causes", "you", "to", "discard", "this", "card"];
const INSTEAD_OF_PUTTING_IT_INTO_YOUR_GRAVEYARD_PHRASE: &[&str] = &[
    "instead",
    "of",
    "putting",
    "it",
    "into",
    "your",
    "graveyard",
];
const SOURCE_NOT_ON_BATTLEFIELD_PHRASES: &[&[&str]] = &[
    &["this", "creature", "isn't", "on", "the", "battlefield"],
    &["this", "permanent", "isn't", "on", "the", "battlefield"],
    &["this", "card", "isn't", "on", "the", "battlefield"],
    &["this", "isn't", "on", "the", "battlefield"],
    &["it", "isn't", "on", "the", "battlefield"],
    &["this", "creature", "isnt", "on", "the", "battlefield"],
    &["this", "permanent", "isnt", "on", "the", "battlefield"],
    &["this", "card", "isnt", "on", "the", "battlefield"],
    &["this", "isnt", "on", "the", "battlefield"],
    &["it", "isnt", "on", "the", "battlefield"],
    &["this", "creature", "is", "not", "on", "the", "battlefield"],
    &["this", "permanent", "is", "not", "on", "the", "battlefield"],
    &["this", "card", "is", "not", "on", "the", "battlefield"],
    &["this", "is", "not", "on", "the", "battlefield"],
    &["it", "is", "not", "on", "the", "battlefield"],
];
const STATIC_ZONE_HINT_PHRASES: &[(&[&str], Zone)] = &[
    (&["this", "card", "is", "in", "your", "hand"], Zone::Hand),
    (
        &["there", "is", "this", "card", "in", "your", "hand"],
        Zone::Hand,
    ),
    (
        &["this", "card", "is", "in", "your", "graveyard"],
        Zone::Graveyard,
    ),
    (
        &["this", "card", "is", "in", "a", "graveyard"],
        Zone::Graveyard,
    ),
    (
        &["this", "creature", "is", "in", "your", "graveyard"],
        Zone::Graveyard,
    ),
    (
        &["this", "permanent", "is", "in", "your", "graveyard"],
        Zone::Graveyard,
    ),
    (
        &["this", "object", "is", "in", "your", "graveyard"],
        Zone::Graveyard,
    ),
    (
        &["there", "is", "this", "card", "in", "your", "graveyard"],
        Zone::Graveyard,
    ),
    (
        &["this", "card", "is", "in", "your", "library"],
        Zone::Library,
    ),
    (
        &["there", "is", "this", "card", "in", "your", "library"],
        Zone::Library,
    ),
    // "As long as Torrent of Lava is on the stack, ..." (CR 113.6): a
    // spell's static ability that functions while it is a spell.
    (&["this", "is", "on", "the", "stack"], Zone::Stack),
    (&["this", "spell", "is", "on", "the", "stack"], Zone::Stack),
    (&["this", "card", "is", "in", "exile"], Zone::Exile),
    (&["there", "is", "this", "card", "in", "exile"], Zone::Exile),
    (
        &["this", "card", "is", "in", "the", "command", "zone"],
        Zone::Command,
    ),
    (
        &["this", "card", "is", "in", "your", "command", "zone"],
        Zone::Command,
    ),
    (
        &[
            "there", "is", "this", "card", "in", "the", "command", "zone",
        ],
        Zone::Command,
    ),
];
const TRIGGER_ZONE_HINT_PHRASES: &[(&[&str], Zone)] = &[
    (
        &["exile", "this", "card", "from", "your", "graveyard"],
        Zone::Graveyard,
    ),
    (
        &["exile", "this", "from", "your", "graveyard"],
        Zone::Graveyard,
    ),
    (&["if", "this", "is", "in", "your", "hand"], Zone::Hand),
    (
        &["if", "this", "card", "is", "in", "your", "hand"],
        Zone::Hand,
    ),
    (
        &["if", "this", "is", "in", "your", "graveyard"],
        Zone::Graveyard,
    ),
    (
        &["if", "this", "card", "is", "in", "your", "graveyard"],
        Zone::Graveyard,
    ),
    (
        &[
            "if",
            "this",
            "card",
            "is",
            "the",
            "only",
            "creature",
            "card",
            "in",
            "your",
            "graveyard",
        ],
        Zone::Graveyard,
    ),
    (
        &["if", "this", "creature", "is", "in", "your", "graveyard"],
        Zone::Graveyard,
    ),
    (
        &["if", "this", "permanent", "is", "in", "your", "graveyard"],
        Zone::Graveyard,
    ),
    (
        &["if", "this", "object", "is", "in", "your", "graveyard"],
        Zone::Graveyard,
    ),
    (
        &["if", "this", "is", "in", "your", "library"],
        Zone::Library,
    ),
    (
        &["if", "this", "card", "is", "in", "your", "library"],
        Zone::Library,
    ),
    (&["if", "this", "is", "in", "exile"], Zone::Exile),
    (&["if", "this", "card", "is", "in", "exile"], Zone::Exile),
    (&["if", "this", "card", "is", "exiled"], Zone::Exile),
    // CR 702.62b: a suspended card is in exile, so "if this card is
    // suspended" (Deep-Sea Kraken, Nihilith) triggers from exile.
    (&["if", "this", "card", "is", "suspended"], Zone::Exile),
    (&["if", "this", "is", "suspended"], Zone::Exile),
    (
        &["if", "this", "is", "in", "the", "command", "zone"],
        Zone::Command,
    ),
    (
        &["if", "this", "card", "is", "in", "the", "command", "zone"],
        Zone::Command,
    ),
    (
        &["if", "this", "is", "in", "your", "command", "zone"],
        Zone::Command,
    ),
    (
        &["if", "this", "card", "is", "in", "your", "command", "zone"],
        Zone::Command,
    ),
];
const TRIGGER_ZONE_OR_BATTLEFIELD_HINT_PHRASES: &[&[&str]] = &[
    &[
        "if", "this", "is", "in", "the", "command", "zone", "or", "on", "the", "battlefield",
    ],
    &[
        "if", "this", "card", "is", "in", "the", "command", "zone", "or", "on", "the",
        "battlefield",
    ],
];
const RETURN_SELF_FROM_GRAVEYARD_PHRASES: &[&[&str]] = &[
    &["return", "this", "from", "your", "graveyard"],
    &["return", "this", "card", "from", "your", "graveyard"],
    &["return", "this", "creature", "from", "your", "graveyard"],
    &["return", "this", "permanent", "from", "your", "graveyard"],
    // Casting the card moves it out of the graveyard too (CR 113.6k).
    &["cast", "this", "card", "from", "your", "graveyard"],
    &["cast", "this", "creature", "from", "your", "graveyard"],
    &["cast", "this", "permanent", "from", "your", "graveyard"],
];
const DISCARD_THIS_CARD_PHRASE: &[&str] = &["discard", "this", "card"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TriggerFunctionalZoneFacts {
    pub excluded_zones: Vec<Zone>,
    pub explicit_zone: Option<Zone>,
    /// The zone hint continues "... or on the battlefield" (eminence), so the
    /// ability functions in both the explicit zone and the battlefield.
    pub explicit_zone_or_battlefield: bool,
    pub returns_self_from_graveyard: bool,
    pub discards_this_card: bool,
}

#[cfg(test)]
mod tests;

#[path = "functional_zones/trigger.rs"]
mod trigger_programs;
pub use trigger_programs::{parse_trigger_functional_zone_facts_tokens, split_ability_function_exclusion};
use trigger_programs::parse_trigger_zone_hint_tokens;
#[path = "functional_zones/object_action.rs"]
mod object_action_programs;
pub use object_action_programs::{parse_static_functional_zones_tokens,
    parse_source_command_or_battlefield_condition_tokens};
#[path = "functional_zones/core.rs"]
mod core_programs;
use core_programs::{has_any_phrase, has_phrase};
#[path = "functional_zones/permission.rs"]
mod permission_programs;
use permission_programs::normalized_activated_zone_words;
#[path = "functional_zones/reference.rs"]
mod reference_programs;
use reference_programs::{
    contains_named_source_command_zone_move, is_named_or_normalized_source_surface,
    trim_named_source_surface,
};

#[path = "functional_zones/activated_zone_resolution.rs"]
mod activated_zone_resolution;
pub use activated_zone_resolution::parse_activated_functional_zones_tokens;

pub(crate) fn granted_trigger_zones(
    trigger: &crate::cards::builders::TriggerSpec,
    tokens: &[OwnedLexToken],
) -> Vec<Zone> {
    // A granted trigger has its own source. Determine its functional
    // zones from the quoted ability just as for a printed trigger.
    let facts = crate::grammar::functional_zones::parse_trigger_functional_zone_facts_tokens(tokens);
    crate::semantic_line_parsing::derive_triggered_ability_functional_zones_from_facts(
        trigger,
        &crate::model::facts::TriggerFunctionalZoneFacts {
            excluded_zones: facts.excluded_zones,
            explicit_zone: facts.explicit_zone,
            explicit_zone_or_battlefield: facts.explicit_zone_or_battlefield,
            returns_self_from_graveyard: facts.returns_self_from_graveyard,
            discards_this_card: facts.discards_this_card,
        },
    )
}
