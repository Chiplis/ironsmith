//! Type-line words as players read them. Built-in enum variants are named for
//! their printed word, so `Debug` spells them; custom vocabulary is a struct
//! whose `Debug` output is its raw byte array, so it must use its own name.
use ironsmith::types::{CardType, Subtype, Supertype};

pub(crate) fn supertype_label(value: &Supertype) -> String {
    match value {
        Supertype::Custom(_) => title_case(value.name()),
        _ => format!("{value:?}"),
    }
}

pub(crate) fn card_type_label(value: &CardType) -> String {
    format!("{value:?}")
}

/// Subtypes print as `Display` ("Time Lord", "Urza's", custom "Hushbloom").
pub(crate) fn subtype_label(value: &Subtype) -> String {
    value.to_string()
}

fn title_case(name: &str) -> String {
    name.split(' ')
        .map(|word| {
            let mut chars = word.chars();
            chars.next().map_or_else(String::new, |first| first.to_uppercase().chain(chars).collect())
        })
        .collect::<Vec<_>>()
        .join(" ")
}
