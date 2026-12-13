//! Typed reading of a trigger's event clause.
//!
//! `TriggerMatcher::display()` is a finished sentence ("Whenever a player taps
//! an enchanted Forest for mana"). A renderer that needs one part of it under
//! another construction ("Whenever enchanted Forest is tapped for mana") asks
//! the matcher for the same sentence in typed parts instead of taking the
//! string apart. A matcher that offers a reading builds its `display()` from
//! it, so the two never disagree.

use crate::target::PlayerFilter;

/// The word that opens a trigger's event clause (CR 603.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriggerLead {
    When,
    Whenever,
    At,
}

impl TriggerLead {
    /// The capitalized lead word.
    pub fn word(self) -> &'static str {
        match self {
            TriggerLead::When => "When",
            TriggerLead::Whenever => "Whenever",
            TriggerLead::At => "At",
        }
    }
}

/// A noun phrase with its article kept apart from the noun.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TriggerNounPhrase {
    /// "a"/"an" when the phrase takes an indefinite article; `None` when the
    /// noun carries its own determiner ("this land", "you", "another ...").
    pub article: Option<&'static str>,
    /// The phrase after the article.
    pub noun: String,
    /// Whether the noun names the one object the trigger's source is
    /// attached to ("enchanted land", CR 303.4e).
    pub names_attached_object: bool,
    /// The indefinite article this phrase takes in a sentence about one
    /// such object, when the trigger's own display leaves it out
    /// ("enchanted creature you control attacks"); [`Self::text`] does not
    /// print it.
    pub elided_article: Option<&'static str>,
}

impl TriggerNounPhrase {
    /// A phrase that takes no article.
    pub fn bare(noun: impl Into<String>) -> Self {
        Self {
            article: None,
            noun: noun.into(),
            names_attached_object: false,
            elided_article: None,
        }
    }

    /// A phrase led by `article`.
    pub fn with_article(article: &'static str, noun: impl Into<String>) -> Self {
        Self {
            article: Some(article),
            noun: noun.into(),
            names_attached_object: false,
            elided_article: None,
        }
    }

    /// The phrase with the article its display leaves out, if any.
    pub fn text_with_elided_article(&self) -> String {
        match self.elided_article {
            Some(article) => format!("{article} {}", self.noun),
            None => self.text(),
        }
    }

    /// The phrase as it reads in the trigger's display sentence.
    pub fn text(&self) -> String {
        match self.article {
            Some(article) => format!("{article} {}", self.noun),
            None => self.noun.clone(),
        }
    }
}

/// What the watched event is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriggerEventKind {
    /// A player taps a permanent for mana.
    TapsForMana,
    /// A player casts a spell.
    CastsSpell,
    /// A player activates an ability.
    ActivatesAbility,
    /// A source deals damage of any kind.
    DealsDamage,
    /// A source deals combat damage.
    DealsCombatDamage,
    /// A source deals noncombat damage.
    DealsNoncombatDamage,
    /// An object or player is dealt damage.
    IsDealtDamage,
    /// A creature attacks.
    Attacks,
    /// A creature attacks and isn't blocked.
    AttacksAndIsntBlocked,
    /// A permanent is put into a graveyard from the battlefield, worded
    /// "dies".
    Dies,
    /// An object is put into a graveyard, worded that way.
    PutIntoGraveyard,
    /// An object enters the battlefield.
    Enters,
    /// A permanent leaves the battlefield.
    LeavesBattlefield,
    /// The beginning of a step or phase.
    BeginningOfStepOrPhase,
    /// A player gains life.
    GainsLife,
}

/// What a trailing qualifier of the event clause restricts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriggerQualifierKind {
    /// "for mana".
    ForMana,
    /// "this turn".
    ThisTurn,
    /// "during your turn", "during an opponent's turn".
    DuringTurn,
    /// "during combat".
    DuringCombat,
    /// Any other trailing restriction.
    Other,
}

/// One trailing qualifier of the event clause, without its leading space.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TriggerQualifier {
    pub kind: TriggerQualifierKind,
    pub text: String,
}

/// A trigger's display sentence as "<lead> <subject> <verb> [<object>]
/// [<qualifier>...]".
#[derive(Debug, Clone, PartialEq)]
pub struct TriggerClauseReading {
    pub lead: TriggerLead,
    pub event: TriggerEventKind,
    /// Who or what performs the event; for [`TriggerLead::At`] the time
    /// phrase ("the beginning of your first main phase") with an empty verb.
    pub subject: TriggerNounPhrase,
    /// Whether the subject is a group acting together ("one or more
    /// creatures you control deal ...").
    pub subject_plural: bool,
    /// The player the subject denotes, when it is a player.
    pub subject_player: Option<PlayerFilter>,
    /// The verb as it agrees with the subject ("taps", "cast", "deals combat
    /// damage to"); a preposition that binds the object is part of it.
    pub verb: String,
    pub object: Option<TriggerNounPhrase>,
    pub qualifiers: Vec<TriggerQualifier>,
}

impl TriggerClauseReading {
    /// "Whenever <subject> <verb>".
    pub fn whenever(
        event: TriggerEventKind,
        subject: impl Into<String>,
        verb: impl Into<String>,
    ) -> Self {
        Self {
            lead: TriggerLead::Whenever,
            event,
            subject: TriggerNounPhrase::bare(subject),
            subject_plural: false,
            subject_player: None,
            verb: verb.into(),
            object: None,
            qualifiers: Vec::new(),
        }
    }

    /// "At <time phrase>".
    pub fn at(event: TriggerEventKind, time: impl Into<String>) -> Self {
        Self {
            lead: TriggerLead::At,
            event,
            subject: TriggerNounPhrase::bare(time),
            subject_plural: false,
            subject_player: None,
            verb: String::new(),
            object: None,
            qualifiers: Vec::new(),
        }
    }

    /// This reading with `object` after the verb.
    pub fn with_object(mut self, object: impl Into<String>) -> Self {
        self.object = Some(TriggerNounPhrase::bare(object));
        self
    }

    /// This reading with `object`, article kept apart, after the verb.
    pub fn with_object_phrase(mut self, object: TriggerNounPhrase) -> Self {
        self.object = Some(object);
        self
    }

    /// This reading with `subject`, article kept apart, before the verb.
    pub fn with_subject_phrase(mut self, subject: TriggerNounPhrase) -> Self {
        self.subject = subject;
        self
    }

    /// One reading for arms that say the same thing of different objects:
    /// "<lead> <subject> <verb> <object> or <object>" ("deals combat damage
    /// to a player or planeswalker"). An indefinite article the first object
    /// states covers the later ones. `None` unless every arm has an object
    /// and the arms agree on every other part.
    pub fn joined_over_objects(arms: &[Self]) -> Option<Self> {
        let (first, rest) = arms.split_first()?;
        let first_object = first.object.as_ref()?;
        if rest.is_empty() {
            return None;
        }
        let mut objects = vec![first_object.text()];
        for arm in rest {
            let object = arm.object.as_ref()?;
            if arm.lead != first.lead
                || arm.event != first.event
                || arm.subject != first.subject
                || arm.subject_plural != first.subject_plural
                || arm.subject_player != first.subject_player
                || arm.verb != first.verb
                || arm.qualifiers != first.qualifiers
            {
                return None;
            }
            objects.push(if first_object.article.is_some() && object.article.is_some() {
                object.noun.clone()
            } else {
                object.text()
            });
        }
        let last = objects.pop()?;
        let joined = match objects.as_slice() {
            [only] => format!("{only} or {last}"),
            several => format!("{}, or {last}", several.join(", ")),
        };
        let mut reading = first.clone();
        reading.object = Some(TriggerNounPhrase {
            article: None,
            noun: joined,
            names_attached_object: false,
            elided_article: None,
        });
        Some(reading)
    }

    /// This reading with a group subject.
    pub fn with_plural_subject(mut self) -> Self {
        self.subject_plural = true;
        self
    }

    /// This reading with the player its subject denotes.
    pub fn with_subject_player(mut self, player: PlayerFilter) -> Self {
        self.subject_player = Some(player);
        self
    }

    /// This reading with one more trailing qualifier; an empty `text` adds
    /// none.
    pub fn with_qualifier(mut self, kind: TriggerQualifierKind, text: impl Into<String>) -> Self {
        let text = text.into();
        if !text.is_empty() {
            self.qualifiers.push(TriggerQualifier { kind, text });
        }
        self
    }

    /// The event clause after its lead word.
    pub fn event_text(&self) -> String {
        let mut text = self.subject.text();
        for part in [Some(self.verb.clone()), self.object.as_ref().map(TriggerNounPhrase::text)]
            .into_iter()
            .flatten()
            .chain(self.qualifiers.iter().map(|qualifier| qualifier.text.clone()))
        {
            if part.is_empty() {
                continue;
            }
            if !text.is_empty() {
                text.push(' ');
            }
            text.push_str(&part);
        }
        text
    }

    /// The object and qualifiers: what follows the verb.
    pub fn predicate_text_after_verb(&self) -> String {
        let mut text = String::new();
        for part in self
            .object
            .as_ref()
            .map(TriggerNounPhrase::text)
            .into_iter()
            .chain(self.qualifiers.iter().map(|qualifier| qualifier.text.clone()))
        {
            if part.is_empty() {
                continue;
            }
            if !text.is_empty() {
                text.push(' ');
            }
            text.push_str(&part);
        }
        text
    }

    /// The verb, object and qualifiers: the clause without lead and subject.
    pub fn predicate_text(&self) -> String {
        let rest = self.predicate_text_after_verb();
        match (self.verb.is_empty(), rest.is_empty()) {
            (true, _) => rest,
            (false, true) => self.verb.clone(),
            (false, false) => format!("{} {rest}", self.verb),
        }
    }

    /// The whole display sentence.
    pub fn text(&self) -> String {
        format!("{} {}", self.lead.word(), self.event_text())
    }

    /// Whether a trailing qualifier of `kind` is present.
    pub fn has_qualifier(&self, kind: TriggerQualifierKind) -> bool {
        self.qualifiers.iter().any(|qualifier| qualifier.kind == kind)
    }
}
