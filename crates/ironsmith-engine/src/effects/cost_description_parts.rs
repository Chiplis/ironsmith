//! Typed reading of an effect's printed cost.
//!
//! `CostCapability::cost_description()` is a finished phrase ("Sacrifice a
//! creature", "Pay 2 life"). A renderer that needs the same cost under
//! another construction ("unless that player sacrifices a creature", "by
//! discarding a card") asks for the action and what it acts on instead of
//! taking the phrase apart. An effect that offers parts builds its
//! `cost_description()` from them, so the two never disagree.

/// The action a cost is paid with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CostVerb {
    Pay,
    Sacrifice,
    Discard,
    Exile,
    Return,
    Tap,
    Untap,
    Reveal,
    Mill,
    Remove,
    Put,
    Behold,
    /// "Collect evidence N" (CR 701.59).
    CollectEvidence,
    /// "Blight N".
    Blight,
    /// "Waterbend {N}".
    Waterbend,
}

impl CostVerb {
    /// The capitalized imperative that opens the printed cost.
    pub fn word(self) -> &'static str {
        match self {
            CostVerb::Pay => "Pay",
            CostVerb::Sacrifice => "Sacrifice",
            CostVerb::Discard => "Discard",
            CostVerb::Exile => "Exile",
            CostVerb::Return => "Return",
            CostVerb::Tap => "Tap",
            CostVerb::Untap => "Untap",
            CostVerb::Reveal => "Reveal",
            CostVerb::Mill => "Mill",
            CostVerb::Remove => "Remove",
            CostVerb::Put => "Put",
            CostVerb::Behold => "Behold",
            CostVerb::CollectEvidence => "Collect evidence",
            CostVerb::Blight => "Blight",
            CostVerb::Waterbend => "Waterbend",
        }
    }

    /// The plain form, as after "you" or "may" ("sacrifice").
    pub fn plain(self) -> &'static str {
        match self {
            CostVerb::Pay => "pay",
            CostVerb::Sacrifice => "sacrifice",
            CostVerb::Discard => "discard",
            CostVerb::Exile => "exile",
            CostVerb::Return => "return",
            CostVerb::Tap => "tap",
            CostVerb::Untap => "untap",
            CostVerb::Reveal => "reveal",
            CostVerb::Mill => "mill",
            CostVerb::Remove => "remove",
            CostVerb::Put => "put",
            CostVerb::Behold => "behold",
            CostVerb::CollectEvidence => "collect evidence",
            CostVerb::Blight => "blight",
            CostVerb::Waterbend => "waterbend",
        }
    }

    /// The third-person singular form ("sacrifices").
    pub fn third_person(self) -> &'static str {
        match self {
            CostVerb::Pay => "pays",
            CostVerb::Sacrifice => "sacrifices",
            CostVerb::Discard => "discards",
            CostVerb::Exile => "exiles",
            CostVerb::Return => "returns",
            CostVerb::Tap => "taps",
            CostVerb::Untap => "untaps",
            CostVerb::Reveal => "reveals",
            CostVerb::Mill => "mills",
            CostVerb::Remove => "removes",
            CostVerb::Put => "puts",
            CostVerb::Behold => "beholds",
            CostVerb::CollectEvidence => "collects evidence",
            CostVerb::Blight => "blights",
            CostVerb::Waterbend => "waterbends",
        }
    }

    /// The gerund, as after "by" ("sacrificing").
    pub fn gerund(self) -> &'static str {
        match self {
            CostVerb::Pay => "paying",
            CostVerb::Sacrifice => "sacrificing",
            CostVerb::Discard => "discarding",
            CostVerb::Exile => "exiling",
            CostVerb::Return => "returning",
            CostVerb::Tap => "tapping",
            CostVerb::Untap => "untapping",
            CostVerb::Reveal => "revealing",
            CostVerb::Mill => "milling",
            CostVerb::Remove => "removing",
            CostVerb::Put => "putting",
            CostVerb::Behold => "beholding",
            CostVerb::CollectEvidence => "collecting evidence",
            CostVerb::Blight => "blighting",
            CostVerb::Waterbend => "waterbending",
        }
    }
}

/// A printed cost as "<verb> <object>".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CostDescriptionParts {
    pub verb: CostVerb,
    /// What the verb acts on, with its amount ("a creature", "2 life",
    /// "two cards from your graveyard").
    pub object: String,
}

impl CostDescriptionParts {
    pub fn new(verb: CostVerb, object: impl Into<String>) -> Self {
        Self { verb, object: object.into() }
    }

    /// The printed cost.
    pub fn text(&self) -> String {
        if self.object.is_empty() {
            self.verb.word().to_string()
        } else {
            format!("{} {}", self.verb.word(), self.object)
        }
    }
}
