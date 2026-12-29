use crate::tag::TagKeyWalk;

use crate::{
    CardType, ChoiceAggregateConstraint, ChoiceCount, ChooseSpec, Color, ColorSet, CounterType,
    EffectMetric, KeywordActionKind, ManaCost, ManaSymbol, ObjectId, PlayerId, PriorEffectAction,
    SourceReferenceSurface, StaticAbilityId, Subtype, SubtypeFamily, Supertype, TagKey, Value,
    Zone, effect_model::EventValueSpec,
};

/// Describe a shared filter over either combat role without dropping the
/// outer filter's power, ownership, or other common restrictions.
pub fn describe_shared_combat_role_union(filter: &ObjectFilter) -> Option<String> {
    let [first, second] = filter.any_of.as_slice() else {
        return None;
    };
    if filter.union_connective() != ObjectFilterUnionConnective::Or
        || filter.attacking
        || filter.blocking
        || filter.nonattacking
        || filter.nonblocking
        || !filter.card_types.is_empty()
        || !filter.all_card_types.is_empty()
        || !((first.attacking && !first.blocking && !second.attacking && second.blocking)
            || (first.blocking && !first.attacking && !second.blocking && second.attacking))
    {
        return None;
    }
    let mut common = first.clone();
    common.attacking = false;
    common.blocking = false;
    let mut other = second.clone();
    other.attacking = false;
    other.blocking = false;
    if common != other {
        return None;
    }
    let mut type_only = common.clone();
    type_only.card_types.clear();
    type_only.all_card_types.clear();
    type_only.set_explicit_card_type_noun(None);
    if type_only != ObjectFilter::default() {
        return None;
    }
    let mut combined = filter.clone();
    combined.any_of.clear();
    combined.set_explicit_card_type_noun(common.explicit_card_type_noun());
    combined.card_types = common.card_types.clone();
    combined.all_card_types = common.all_card_types.clone();
    combined.attacking = first.attacking;
    combined.blocking = first.blocking;
    let (role, alternatives) = if first.attacking {
        ("attacking ", "attacking or blocking ")
    } else {
        ("blocking ", "blocking or attacking ")
    };
    let description = combined.description();
    description
        .contains(role)
        .then(|| description.replacen(role, alternatives, 1))
}

/// Two bare combat-history alternatives over one shared outer object domain.
/// Keep every common restriction and require exact branch shapes before
/// shortening the shared turn window.
pub fn describe_shared_combat_history_union(filter: &ObjectFilter) -> Option<String> {
    let [first, second] = filter.any_of.as_slice() else { return None; };
    if filter.union_connective() != ObjectFilterUnionConnective::Or
        || filter.attacked_this_turn || filter.blocked_this_turn || filter.was_blocked_this_turn
    { return None; }
    let bare = |branch: &ObjectFilter| {
        let mut branch = branch.clone();
        branch.union_surface = ObjectFilter::default().union_surface;
        branch
    };
    let attacked = ObjectFilter::from(crate::filter_model::ObjectFilterFields { attacked_this_turn: true, ..Default::default() });
    let blocked = ObjectFilter::from(crate::filter_model::ObjectFilterFields { blocked_this_turn: true, ..Default::default() });
    let was_blocked = ObjectFilter::from(crate::filter_model::ObjectFilterFields { was_blocked_this_turn: true, ..Default::default() });
    let (left, right) = (bare(first), bare(second));
    let (base, from, to) = if (left == attacked && right == blocked) || (left == blocked && right == attacked) {
        (attacked, "that attacked this turn", "that attacked or blocked this turn")
    } else if (left == blocked && right == was_blocked) || (left == was_blocked && right == blocked) {
        (blocked, "that blocked this turn", "that blocked or was blocked this turn")
    } else { return None; };
    let mut combined = filter.clone();
    combined.any_of.clear();
    combined.attacked_this_turn = base.attacked_this_turn;
    combined.blocked_this_turn = base.blocked_this_turn;
    let description = combined.description();
    description.contains(from).then(|| description.replacen(from, to, 1))
}

/// Title-case an all-lowercase card name, keeping short function words
/// lowercase after the first word ("crown of empires" -> "Crown of Empires").
/// A name that already carries capitals is returned unchanged.
pub fn title_case_card_name(name: &str) -> String {
    // Runtime placeholders ("{chosen name}") are not card names.
    if name.starts_with('{') || name.chars().any(|ch| ch.is_uppercase()) {
        return name.to_string();
    }
    name.split(' ')
        .enumerate()
        .map(|(index, word)| {
            let minor = matches!(
                word,
                "of" | "the" | "a" | "an" | "and" | "or" | "to" | "in" | "on" | "at" | "from"
                    | "for" | "with" | "by" | "into" | "upon"
            );
            if index > 0 && minor {
                return word.to_string();
            }
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The determiner an "other"/"another" source exclusion supplies
/// ([`ObjectFilter::source_exclusion_determiner`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum SourceExclusionDeterminer {
    /// "each other creature": the quantifier is the determiner.
    Quantified,
    /// "another creature": "another" is the indefinite article.
    Indefinite,
    /// "another target creature": the phrase opens with its own determiner.
    OwnLead,
}

fn ensure_indefinite_article(text: String) -> String {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return "a permanent".to_string();
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("a ")
        || lower.starts_with("an ")
        || lower.starts_with("the ")
        || lower.starts_with("another ")
        || lower.starts_with("each ")
        || lower.starts_with("all ")
        || lower.starts_with("this ")
        || lower.starts_with("that ")
        || lower.starts_with("those ")
        || lower.starts_with("target ")
        || lower.starts_with("any ")
        || lower.starts_with("up to ")
        || lower.starts_with("at least ")
        || matches!(lower.as_str(), "him" | "her" | "it" | "them" | "you")
        || lower.chars().next().is_some_and(|ch| ch.is_ascii_digit())
    {
        return trimmed.to_string();
    }
    let first = trimmed.chars().next().unwrap_or('a').to_ascii_lowercase();
    let article = if matches!(first, 'a' | 'e' | 'i' | 'o' | 'u') {
        "an"
    } else {
        "a"
    };
    format!("{article} {trimmed}")
}

fn correct_leading_indefinite_article(text: String) -> String {
    let Some(rest) = text.strip_prefix("a ") else {
        return text;
    };
    if rest
        .chars()
        .next()
        .is_some_and(|first| matches!(first.to_ascii_lowercase(), 'a' | 'e' | 'i' | 'o' | 'u'))
    {
        format!("an {rest}")
    } else {
        text
    }
}

/// "instant or sorcery card from your graveyard or exiled card with
/// flashback": adjacent zone-qualified union branches that differ only in
/// their single card type read as one shared-noun type list ("instant or
/// sorcery card in your graveyard") instead of repeating the zone.
fn merge_card_type_only_union_branches(branches: &[ObjectFilter]) -> Vec<ObjectFilter> {
    let strip = |filter: &ObjectFilter| {
        let mut stripped = filter.clone();
        stripped.card_types.clear();
        stripped.union_surface = ObjectFilterUnionSurface::default();
        stripped
    };
    let mut merged: Vec<ObjectFilter> = Vec::with_capacity(branches.len());
    for branch in branches {
        if let Some(last) = merged.last_mut()
            && branch.zone.is_some()
            && branch.any_of.is_empty()
            && branch.card_types.len() == 1
            && !last.card_types.is_empty()
            && !last.card_types.contains(&branch.card_types[0])
            && strip(last) == strip(branch)
        {
            last.card_types.push(branch.card_types[0]);
            last.union_surface = branch.union_surface;
            continue;
        }
        merged.push(branch.clone());
    }
    merged
}

fn describe_filter_union_list(
    mut parts: Vec<String>,
    connective: ObjectFilterUnionConnective,
    serial_or: bool,
) -> String {
    match parts.as_slice() {
        [] => return String::new(),
        [single] => return single.clone(),
        [first, second] => {
            let joiner = match connective {
                ObjectFilterUnionConnective::Or => "or",
                ObjectFilterUnionConnective::AndOr => "and/or",
            };
            return format!("{first} {joiner} {second}");
        }
        _ => {}
    }

    if connective == ObjectFilterUnionConnective::Or && !serial_or {
        return parts.join(" or ");
    }
    let last = parts.pop().expect("union list has at least three parts");
    let joiner = match connective {
        ObjectFilterUnionConnective::Or => "or",
        ObjectFilterUnionConnective::AndOr => "and/or",
    };
    format!("{}, {joiner} {last}", parts.join(", "))
}

/// A union whose arms are one shared plain noun narrowed by exactly one
/// combat or tap status each ("attacking, blocking, or tapped creature") reads
/// as one adjective list over that noun.
fn describe_status_adjective_union(filter: &ObjectFilter) -> Option<String> {
    if filter.any_of.len() < 3
        || filter.has_conjunctive_set_surface()
        || filter.union_connective() != ObjectFilterUnionConnective::Or
    {
        return None;
    }
    let mut outer = filter.clone();
    outer.any_of.clear();
    outer.union_surface = Default::default();
    // A battlefield zone adds nothing to a combat or tap status.
    if matches!(outer.zone, Some(Zone::Battlefield)) {
        outer.zone = None;
    }
    if outer != ObjectFilter::default() {
        return None;
    }
    let mut shared: Option<ObjectFilter> = None;
    let mut adjectives = Vec::new();
    for branch in &filter.any_of {
        let statuses = [
            (branch.attacking, "attacking"),
            (branch.blocking, "blocking"),
            (branch.tapped, "tapped"),
            (branch.untapped, "untapped"),
        ];
        let mut set = statuses.iter().filter(|(on, _)| *on);
        let (Some((_, adjective)), None) = (set.next(), set.next()) else {
            return None;
        };
        let mut base = branch.clone();
        base.attacking = false;
        base.blocking = false;
        base.tapped = false;
        base.untapped = false;
        base.union_surface = Default::default();
        if matches!(base.zone, Some(Zone::Battlefield)) {
            base.zone = None;
        }
        let mut plain_noun = ObjectFilter::default();
        plain_noun.card_types = base.card_types.clone();
        if base != plain_noun || base.card_types.len() != 1 {
            return None;
        }
        match &shared {
            Some(existing) if *existing != base => return None,
            Some(_) => {}
            None => shared = Some(base),
        }
        adjectives.push((*adjective).to_string());
    }
    let noun = shared?.description();
    Some(format!(
        "{} {noun}",
        describe_filter_union_list(adjectives, ObjectFilterUnionConnective::Or, true)
    ))
}

/// Rejoin an exact-mana-cost union that shares every other characteristic.
/// `{1}` is an executable printed-cost predicate, not a mana-value spelling,
/// so this compaction is safe only when the typed branch costs are the sole
/// branch difference.
fn describe_exact_mana_cost_union(filter: &ObjectFilter) -> Option<String> {
    if filter.any_of.len() < 2
        || filter.has_conjunctive_set_surface()
        || filter.union_connective() != ObjectFilterUnionConnective::Or
    {
        return None;
    }

    let mut outer_remainder = filter.clone();
    outer_remainder.any_of.clear();
    outer_remainder.zone = None;
    outer_remainder.controller = None;
    outer_remainder.owner = None;
    outer_remainder.other = false;
    outer_remainder.union_surface = ObjectFilterUnionSurface::default();
    if outer_remainder != ObjectFilter::default() {
        return None;
    }

    let mut common_base = None;
    let mut costs = Vec::with_capacity(filter.any_of.len());
    for branch in &filter.any_of {
        if !branch.any_of.is_empty() {
            return None;
        }
        let mut base = branch.clone();
        let cost = base.exact_mana_cost.take()?;
        if let Some(expected) = common_base.as_ref() {
            if &base != expected {
                return None;
            }
        } else {
            common_base = Some(base);
        }
        costs.push(cost.to_oracle());
    }

    let mut base = common_base?;
    if base.controller.is_none() {
        base.controller = filter.controller.clone();
    }
    if base.owner.is_none() {
        base.owner = filter.owner.clone();
    }
    if filter.other {
        base.other = true;
    }
    Some(format!(
        "{} with mana cost {}",
        base.description(),
        describe_filter_union_list(costs, ObjectFilterUnionConnective::Or, false)
    ))
}

fn describe_conjunctive_filter_list(mut parts: Vec<String>) -> String {
    match parts.as_slice() {
        [] => return String::new(),
        [single] => return single.clone(),
        [first, second] => return format!("{first} and {second}"),
        _ => {}
    }
    let last = parts
        .pop()
        .expect("conjunctive list has at least three parts");
    format!("{}, and {last}", parts.join(", "))
}

/// A reference to an object for use in filters and effects.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub enum ObjectRef {
    #[default]
    Target,
    Specific(ObjectId),
    Tagged(TagKey),
    /// The candidate object an enclosing object filter is currently
    /// evaluating, for comparison operands relative to that candidate
    /// ("with mana value less than or equal to the number of cards in its
    /// controller's graveyard"). Only resolvable while matching that filter.
    FilterCandidate,
}

impl TagKeyWalk for ObjectRef {
    fn for_each_tag_key(&self, f: &mut dyn FnMut(&TagKey)) {
        match self {
            Self::Tagged(tag) => f(tag),
            Self::Target | Self::Specific(_) | Self::FilterCandidate => {}
        }
    }
    fn map_tag_keys(&mut self, f: &mut dyn FnMut(&mut TagKey)) {
        match self {
            Self::Tagged(tag) => f(tag),
            Self::Target | Self::Specific(_) | Self::FilterCandidate => {}
        }
    }
    fn for_each_object_ref(&self, f: &mut dyn FnMut(&ObjectRef)) {
        f(self);
    }
}

impl ObjectRef {
    pub fn tagged(tag: impl Into<TagKey>) -> Self {
        Self::Tagged(tag.into())
    }

    pub fn specific(id: ObjectId) -> Self {
        Self::Specific(id)
    }
}

/// Constraint requiring the candidate object to be a legal target for a
/// referenced stack object.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, Eq, TagKeyWalk, Hash)]
pub struct TargetabilityConstraint {
    pub stack_object: ObjectRef,
    /// Restrict candidates to controllers different from the spell's current object targets.
    #[cfg_attr(feature = "serde", serde(default))]
    pub exclude_current_target_controllers: bool,
}

impl TargetabilityConstraint {
    pub fn by_stack_object(stack_object: ObjectRef) -> Self {
        Self {
            stack_object,
            exclude_current_target_controllers: false,
        }
    }
}

/// The connective Oracle used for a set-union inside an object filter.
///
/// Both variants have the same inclusive-union runtime meaning. Keeping the
/// distinction lets compiled text preserve Oracle's `and/or` surface without
/// changing which objects match the filter.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, TagKeyWalk)]
pub enum ObjectFilterUnionConnective {
    #[default]
    Or,
    AndOr,
}

/// Oracle-facing noun retained for a same-name tagged-object relationship.
///
/// The tag and [`TaggedOpbjectRelation::SameNameAsTagged`] remain the runtime
/// source of truth. This value only prevents a later renderer from collapsing
/// an authored antecedent such as "that spell" or "that creature" to the
/// ambiguous pronoun "it".
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk)]
pub enum SameNameAntecedentSurface {
    Card,
    Spell,
    Permanent,
    Creature,
    Object,
    Land,
}

impl SameNameAntecedentSurface {
    pub fn from_noun(noun: &str) -> Option<Self> {
        match noun {
            "card" | "cards" => Some(Self::Card),
            "spell" | "spells" => Some(Self::Spell),
            "permanent" | "permanents" => Some(Self::Permanent),
            "creature" | "creatures" => Some(Self::Creature),
            "object" | "objects" => Some(Self::Object),
            "land" | "lands" => Some(Self::Land),
            _ => None,
        }
    }

    pub fn phrase(self) -> &'static str {
        match self {
            Self::Card => "that card",
            Self::Spell => "that spell",
            Self::Permanent => "that permanent",
            Self::Creature => "that creature",
            Self::Object => "that object",
            Self::Land => "that land",
        }
    }

    pub const fn source_phrase(self) -> &'static str {
        match self {
            Self::Card => "this card",
            Self::Spell => "this spell",
            Self::Permanent => "this permanent",
            Self::Creature => "this creature",
            Self::Object => "this object",
            Self::Land => "this land",
        }
    }
}

/// Authored source noun in a chosen-name relationship such as "a name chosen
/// for this enchantment."
///
/// The tagged same-name constraint remains the executable relationship. This
/// equality-transparent value only preserves which source noun Oracle used.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk)]
pub enum ChosenNameSourceSurface {
    Artifact,
    Card,
    Creature,
    Enchantment,
    Permanent,
    Source,
}

impl ChosenNameSourceSurface {
    pub fn from_noun(noun: &str) -> Option<Self> {
        match noun {
            "artifact" => Some(Self::Artifact),
            "card" => Some(Self::Card),
            "creature" => Some(Self::Creature),
            "enchantment" => Some(Self::Enchantment),
            "permanent" => Some(Self::Permanent),
            "source" => Some(Self::Source),
            _ => None,
        }
    }

    pub fn phrase(self) -> &'static str {
        match self {
            Self::Artifact => "this artifact",
            Self::Card => "this card",
            Self::Creature => "this creature",
            Self::Enchantment => "this enchantment",
            Self::Permanent => source_self_reference("this permanent"),
            Self::Source => source_self_reference("this source"),
        }
    }
}

/// Authored noun in a demonstrative condition subject such as "that land."
///
/// Tagged-object identity remains the runtime source of truth. This value is
/// equality-transparent presentation metadata retained on the comparison
/// filter so compiled text does not collapse an explicit antecedent to "it."
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk)]
pub enum DemonstrativeAntecedentSurface {
    Artifact,
    Card,
    Creature,
    Enchantment,
    Land,
    Object,
    Permanent,
    Source,
    Spell,
    Token,
}

impl DemonstrativeAntecedentSurface {
    pub fn from_noun(noun: &str) -> Option<Self> {
        match noun {
            "artifact" => Some(Self::Artifact),
            "card" => Some(Self::Card),
            "creature" | "creatures" => Some(Self::Creature),
            "enchantment" => Some(Self::Enchantment),
            "land" => Some(Self::Land),
            "object" => Some(Self::Object),
            "permanent" => Some(Self::Permanent),
            "source" => Some(Self::Source),
            "spell" => Some(Self::Spell),
            "token" => Some(Self::Token),
            _ => None,
        }
    }

    pub fn phrase(self) -> &'static str {
        match self {
            Self::Artifact => "that artifact",
            Self::Card => "that card",
            Self::Creature => "that creature",
            Self::Enchantment => "that enchantment",
            Self::Land => "that land",
            Self::Object => "that object",
            Self::Permanent => "that permanent",
            Self::Source => "that source",
            Self::Spell => "that spell",
            Self::Token => "that token",
        }
    }
}

/// Oracle-facing action used when a filter refers back to the object paid as
/// an additional cost. Object identity remains a tagged runtime relation;
/// this value preserves the authored action on the cost object.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk)]
pub enum AdditionalCostObjectAction {
    Sacrificed,
    Exiled,
    TappedForSpellCost,
}

impl AdditionalCostObjectAction {
    pub const fn past_participle(self) -> &'static str {
        match self {
            Self::Sacrificed => "sacrificed",
            Self::Exiled => "exiled",
            Self::TappedForSpellCost => "tapped",
        }
    }
}

/// Presentation-only description of an explicit additional-cost object
/// reference such as "the sacrificed creature" or "the exiled permanent."
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk)]
pub struct AdditionalCostObjectSurface {
    pub action: AdditionalCostObjectAction,
    pub kind: crate::target_model::SacrificedObjectKind,
}

impl AdditionalCostObjectSurface {
    pub const fn new(
        action: AdditionalCostObjectAction,
        kind: crate::target_model::SacrificedObjectKind,
    ) -> Self {
        Self { action, kind }
    }

    pub fn description(self) -> String {
        if self.action == AdditionalCostObjectAction::TappedForSpellCost {
            return format!(
                "the {} tapped to pay this spell's additional cost",
                self.kind.noun()
            );
        }
        format!("the {} {}", self.action.past_participle(), self.kind.noun())
    }
}

/// Authored opponent quantifier in a "played by ..." entry restriction.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk)]
pub enum PlayedByOpponentSurface {
    YourOpponents,
    AnOpponent,
    Opponents,
}

impl PlayedByOpponentSurface {
    pub const fn description(self) -> &'static str {
        match self {
            Self::YourOpponents => "your opponents",
            Self::AnOpponent => "an opponent",
            Self::Opponents => "opponents",
        }
    }
}

/// Oracle wording for an object's current-turn graveyard-entry history.
///
/// The `entered_graveyard_*` flags remain the executable semantics. This
/// equality-transparent surface distinguishes the broad canonical wording
/// "put there this turn" from an explicitly authored "from anywhere" clause.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk)]
pub enum GraveyardEntryHistorySurface {
    PutThereThisTurn,
    PutThereFromAnywhereThisTurn,
    PutThereFromBattlefieldThisTurn,
}

/// Oracle-facing domain for a characteristic rule whose executable filter is
/// intentionally global. The filter still selects objects by its ordinary
/// semantic fields; this distinguishes the authored object categories that
/// jointly cover that global set.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk)]
pub enum GlobalCharacteristicDomainSurface {
    CardsOutsideBattlefieldSpellsAndPermanents,
}

/// Presentation metadata for an [`ObjectFilter`].
///
/// `PartialEq` is intentionally semantic-transparent: `ObjectFilter` derives
/// equality and is used throughout lowering, deduplication, and runtime shape
/// checks. Oracle-only spelling choices must therefore compare equal to the
/// same runtime filter rendered with a canonical surface.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, Default, TagKeyWalk)]
pub struct ObjectFilterUnionSurface {
    connective: ObjectFilterUnionConnective,
    /// Oracle placed subtype arms before card-type arms in a mixed
    /// type-or-subtype union (for example, "Vehicles and/or creatures").
    /// Matching is order-independent; this preserves only authored order.
    subtype_before_card_type: bool,
    /// Oracle placed a shared `card` or `spell` noun after every member of a
    /// mixed union, as in "creature or Aura spell".
    terminal_noun_after_type_subtype_union: bool,
    /// Oracle used `and` to describe the members of one inclusive object set,
    /// as in "Plants and Treefolk you control".
    conjunctive_set_surface: bool,
    /// Oracle used a serial-comma `or` list instead of repeating `or`
    /// between every member.
    serial_or_list: bool,
    /// Oracle used one indefinite article shared by every member of a union,
    /// as in "a Kraken, Leviathan, Merfolk, Octopus, or Serpent."
    shared_indefinite_article: bool,
    /// Oracle placed controller scope after a restrictive `with`/`without`
    /// predicate, as in "permanent with fading you control." Controller
    /// identity remains semantic; this retains only authored word order.
    controller_after_qualifiers: bool,
    /// Oracle placed the controller after an enters event, as in "a land
    /// enters under an opponent's control." The ordinary controller filter
    /// remains the matching constraint; this retains only authored word order.
    enters_under_controller: bool,
    /// Oracle used the plural player pronoun for the actor and the controlled
    /// object in the same clause, as in "they return a land they control."
    /// Player identity remains the ordinary iterated-player filter.
    iterated_actor_pronoun: bool,
    /// Oracle used the pre-M10-style "played by [an opponent/your
    /// opponents]" entry surface. The controller filter remains the runtime
    /// meaning; this typed hint preserves the authored entry wording.
    played_by_opponent: Option<PlayedByOpponentSurface>,
    /// Oracle phrased a caster restriction as "except during its controller's
    /// turn." Runtime matching excludes spells cast by the active player;
    /// this hint retains the equivalent authored exception surface.
    except_during_controller_turn: bool,
    /// A cost modifier authored the candidate restriction as a trailing
    /// "if it has ..." clause. Ability markers remain the executable filter.
    trailing_candidate_ability_condition: bool,
    /// Oracle referred to a creature type selected by the current resolving
    /// instruction as "a type chosen this way" rather than the source's
    /// persistent singular "chosen type".
    chosen_type_this_way: bool,
    /// The chosen creature type was already named in the same sentence, so
    /// this mention refers back to it as "of that type" ("where X is the
    /// number of creatures you control of that type", Kindred Summons).
    #[cfg_attr(feature = "serde", serde(default))]
    chosen_type_anaphor: bool,
    /// Oracle named the excluded types as an exception list ("all
    /// permanents except for artifacts and lands", Scourglass) rather than
    /// "non-" prefixes. The excluded types stay the executable filter.
    #[cfg_attr(feature = "serde", serde(default))]
    except_for_exclusions: bool,
    /// Oracle distributed the plural noun's mana value qualifier over its
    /// members ("target cards each with mana value 2 or less", Dewdrop
    /// Cure). The qualifier holds for every member either way.
    #[cfg_attr(feature = "serde", serde(default))]
    distributive_each_qualifier: bool,
    /// Oracle used the compact relational surface "with equal or lesser mana
    /// value" for a comparison against the object established by the prior
    /// instruction. The tagged constraint remains the executable relation.
    equal_or_lesser_mana_value: bool,
    one_or_more: bool,
    /// Oracle repeated an indefinite article for every arm of an explicit
    /// object-filter union (for example, "a Doctor card, a card with ..., or
    /// a Vehicle card"). This controls punctuation and articles only.
    explicit_branch_articles: bool,
    /// Oracle selected one member of a previously established tagged set with
    /// wording such as "one of them". Lowering owns the actual choice; this
    /// flag only preserves that authored reference in compiled text.
    one_of_tagged_set: bool,
    /// Oracle referred to a previously established plural object set using
    /// the bare pronoun `them`. The tagged constraint retains identity; this
    /// flag only distinguishes that surface from `those creatures`, etc.
    plural_pronoun_reference: bool,
    /// The authored singular `it` refers to the tagged object. Zone and owner
    /// restrictions remain executable even when its noun is rendered briefly.
    #[cfg_attr(feature = "serde", serde(default))]
    singular_pronoun_reference: bool,
    /// Oracle explicitly quantified this set with `all` or distributive
    /// `each`. This is presentation-only and does not change the matched set.
    set_quantifier: Option<crate::effect::SetQuantifierSurface>,
    /// Oracle authored this filter's object noun in the plural. Runtime
    /// matching is number-agnostic; this is retained for nested relation
    /// surfaces such as "attached to permanents you control."
    plural_object_noun: bool,
    /// Oracle placed a return destination before its object set, as in
    /// "return to your hand all enchantments." The destination and selected
    /// objects remain represented by the ordinary return effect.
    return_destination_first: bool,
    /// Oracle explicitly used `card`/`cards` for this filter's noun.
    ///
    /// Lowering may intentionally clear a nonbattlefield zone after it has
    /// encoded the actual movement or event elsewhere. Keep the noun surface
    /// independently so that the same semantic filter does not render as a
    /// battlefield `permanent` merely because its contextual zone moved.
    explicit_card_noun: bool,
    /// Card-type noun explicitly authored alongside another characteristic.
    ///
    /// Some canonical subtype renderings omit an inferred type noun (for
    /// example, `Urza's` rather than `Urza's land`). This equality-transparent
    /// hint retains an explicitly written noun when that distinction matters.
    explicit_card_type_noun: Option<CardType>,
    counter_requirement_one_or_more: bool,
    counter_requirement_plural_noun: bool,
    counter_requirement_plural_subject: bool,
    /// Oracle placed the ownership clause before a nonbattlefield zone, as in
    /// "cards you own in exile", rather than using the canonical possessive
    /// zone surface "cards in your exile".
    owner_before_zone: bool,
    /// Oracle named a keyword marker with the ability noun ("a card with a
    /// kicker ability") instead of the bare keyword ("cards with cycling").
    #[cfg_attr(feature = "serde", serde(default))]
    keyword_ability_noun: bool,
    /// Oracle stated an absence with the objects as the copular subject ("if
    /// no creatures are on the battlefield", Pestilence) instead of the
    /// existential "there are no Zombies on the battlefield" (Sarcomancy).
    #[cfg_attr(feature = "serde", serde(default))]
    absence_subject: bool,
    /// Oracle stated a count threshold as "at least N" ("if you control at
    /// least five other Forests", Roiling Canopy) instead of "N or more".
    #[cfg_attr(feature = "serde", serde(default))]
    count_at_least: bool,
    /// How Oracle named the spell a convoking creature paid for: 0 = "this
    /// spell", 1 = "it", 2 = "this creature" (CR 702.51a; the permanent
    /// spell is "it"/"this creature" once it resolved).
    #[cfg_attr(feature = "serde", serde(default))]
    convoked_referent: u8,
    /// "a land of each basic land type" (Sundering Titan): one choice per
    /// basic land type, named by the per-type quantifier.
    #[cfg_attr(feature = "serde", serde(default))]
    each_basic_land_type: bool,
    /// Oracle placed a counter requirement after the zone clause, as in
    /// "cards in exile with a memory counter on them". Counter matching and
    /// zone matching remain ordinary semantic filter fields.
    counter_requirement_after_zone: bool,
    /// The enclosing distributive instruction began with an authored `Then`.
    /// This is retained on the iterated filter because source-sentence
    /// grouping may be flattened after a later lifecycle sentence is folded
    /// into the iteration payload.
    for_each_leading_then: bool,
    counter_exclusion_plural_noun: bool,
    counter_exclusion_plural_subject: bool,
    /// Oracle expressed an intrinsic attachment state postpositively, as in
    /// "creatures you control that are enchanted", instead of the canonical
    /// adjective form "enchanted creatures you control".
    relative_attachment_state: bool,
    /// Oracle expressed a coordinated subtype list as a relative clause, for
    /// example "creature that's an Insect, Rat, Spider, or Squirrel".
    relative_characteristic_list: bool,
    /// Oracle named "any color" as the relative clause "that's one or more
    /// colors" (Ugin's Construct) rather than the adjective "colored".
    #[cfg_attr(feature = "serde", serde(default))]
    relative_one_or_more_colors: bool,
    /// Oracle explicitly related this object set to a prior producer with
    /// `... this way`. The generated runtime tag retains identity; this field
    /// preserves the authored action without deriving semantics from tag text.
    prior_effect_action: Option<PriorEffectAction>,
    /// Oracle described this result as a card "put into a graveyard this
    /// way". A mill producer has the same executable result set, so its tag
    /// cannot preserve this authored wording by itself.
    put_into_graveyard_this_way: bool,
    /// Explicit noun/action for a reference to an additional-cost object.
    /// This is deliberately equality-transparent with the rest of this
    /// presentation metadata.
    additional_cost_object: Option<AdditionalCostObjectSurface>,
    /// Authored noun for a `SameNameAsTagged` antecedent. The tagged relation
    /// carries identity; this field only preserves the unambiguous noun.
    same_name_antecedent: Option<SameNameAntecedentSurface>,
    /// Authored source noun in a chosen-name relationship. The tagged
    /// constraint remains the executable name comparison.
    chosen_name_source: Option<ChosenNameSourceSurface>,
    /// Authored noun for an explicit demonstrative condition subject.
    demonstrative_antecedent: Option<DemonstrativeAntecedentSurface>,
    /// Authored relative clause for current-turn graveyard entry.
    graveyard_entry_history: Option<GraveyardEntryHistorySurface>,
    /// Authored multi-zone/domain expansion for a global characteristic rule.
    global_characteristic_domain: Option<GlobalCharacteristicDomainSurface>,
    /// Oracle explicitly named the battlefield in a current-turn entry
    /// relative clause. The ordinary zone and history predicate remain the
    /// executable semantics; this retains only the authored surface.
    entered_battlefield_explicit_surface: bool,
    /// Explicit location in an activated-ability source clause.
    #[cfg_attr(feature = "serde", serde(default))]
    activation_source_battlefield_surface: bool,
    /// Oracle used the causative entry surface `a player puts ... onto the
    /// battlefield`. The ordinary zone-change trigger and triggering-object
    /// controller relation remain the executable semantics.
    player_puts_onto_battlefield_surface: bool,
    /// Oracle introduced an entry-history condition with "you had ...
    /// enter" rather than the canonical past-tense relative clause.
    you_had_entry_surface: bool,
    /// Oracle placed a mana-source cast predicate after a granted ability as
    /// an `if` clause ("has split second if mana from ... was spent") rather
    /// than inside the affected-spell noun phrase. The ordinary
    /// `mana_from_source_spent_to_cast` filter remains executable.
    mana_source_spent_trailing_if_surface: bool,
    /// Oracle framed this turn-long stack-object grant as
    /// "as you cast ... this turn, they gain ...".
    as_you_cast_this_turn_surface: bool,
    /// Authored comparison noun; the tagged relation alone carries identity.
    #[cfg_attr(feature = "serde", serde(default))]
    shared_type_antecedent: Option<DemonstrativeAntecedentSurface>,
    /// Oracle stated the continuous-control history as a trailing exception
    /// ("..., except for creatures the player hasn't controlled continuously
    /// since the beginning of the turn"). The executable predicate stays on
    /// `controlled_continuously_since_turn_began`.
    #[cfg_attr(feature = "serde", serde(default))]
    continuous_control_exception: bool,
    /// The same exclusion authored as a trailing "Ignore this effect for each
    /// creature the player didn't control continuously since the beginning
    /// of the turn." sentence (Siren's Call).
    #[cfg_attr(feature = "serde", serde(default))]
    continuous_control_ignore_effect: bool,
    /// Oracle stated a single-player-target requirement as "with a single
    /// target if that target is you" (Reflecting Mirror) instead of the
    /// canonical "that targets only a player" (Rebound). `target_count` and
    /// `targets_only_player` remain the executable semantics.
    #[cfg_attr(feature = "serde", serde(default))]
    single_target_if_that_target_surface: bool,
    /// Oracle named source-linked exiled cards as "the exiled card(s) used
    /// to craft it" (CR 702.167c). The `SourceExiled` tagged constraint stays
    /// the executable identity; this keeps only the authored craft wording.
    #[cfg_attr(feature = "serde", serde(default))]
    craft_material_reference: bool,
    /// Oracle named a planeswalker's activated ability as its "loyalty
    /// ability of a planeswalker" (Verdant Command). The stack kind and
    /// source card type remain the executable filter.
    #[cfg_attr(feature = "serde", serde(default))]
    loyalty_ability_noun: bool,
    /// Oracle authored a distinct-name count with the prefix "differently
    /// named <objects>" (Seven of Nine) rather than "<objects> with different
    /// names" (Field of the Dead). `Value::DistinctNames` stays the semantics.
    #[cfg_attr(feature = "serde", serde(default))]
    differently_named_prefix: bool,
    /// Oracle priced equip activations as "Equip costs you pay" (Auriok
    /// Steelshaper) rather than "Equip abilities you activate". The
    /// `EquipAbility` cost condition stays the executable gate.
    #[cfg_attr(feature = "serde", serde(default))]
    equip_costs_paid: bool,
    /// Oracle named the source-linked exiled set definitely, as "the exiled
    /// cards" (Sutured Ghoul). The `SourceExiled` constraint stays the
    /// executable identity; this keeps only the authored noun phrase.
    #[cfg_attr(feature = "serde", serde(default))]
    definite_exiled_reference: bool,
    /// Oracle named the source of an attachment's granted ability as "the
    /// object it was unattached from" ("unless it was unattached from a
    /// Ninja", Shuriken). `SourceMatches` stays the executable test.
    #[cfg_attr(feature = "serde", serde(default))]
    unattached_from_reference: bool,
    /// Oracle contracted an existential graveyard check as "there's a
    /// Lesson card in your graveyard" (Aang, Walltop Sentries) rather than
    /// "there is ..." (Platypus-Bear). The zone and owner stay the filter.
    #[cfg_attr(feature = "serde", serde(default))]
    contracted_existential: bool,
    /// Oracle read a this-turn history count in the simple past ("as long as
    /// you sacrificed a permanent this turn", Goblin Blast-Runner) rather
    /// than the perfect ("you've sacrificed"). The history query stays the
    /// executable condition; this keeps only the authored tense.
    #[cfg_attr(feature = "serde", serde(default))]
    simple_past_history_surface: bool,
    /// Oracle listed several excluded keywords as a `without` phrase
    /// ("target creature without first strike, double strike, or
    /// vigilance", Grand Master of Flowers) rather than the relative clause
    /// "that doesn't have ..." (Path of Mettle). The excluded static
    /// abilities stay the executable filter.
    #[cfg_attr(feature = "serde", serde(default))]
    without_keyword_list: bool,
    /// Oracle spelled the source exclusion as a trailing "other than
    /// <source>" ("target attacking legendary creature you control other
    /// than Shaun", Shaun, Father of Synths) rather than "another". `other`
    /// stays the executable exclusion.
    #[cfg_attr(feature = "serde", serde(default))]
    other_than_source: bool,
    /// Oracle placed the supertype before the combat or tap state
    /// ("legendary attacking creature", Tilonalli's Skinshifter) rather than
    /// the usual "attacking legendary creature".
    #[cfg_attr(feature = "serde", serde(default))]
    supertype_before_state: bool,
}

impl ObjectFilterUnionSurface {
    pub const fn new(connective: ObjectFilterUnionConnective) -> Self {
        Self {
            connective,
            subtype_before_card_type: false,
            terminal_noun_after_type_subtype_union: false,
            conjunctive_set_surface: false,
            serial_or_list: false,
            shared_indefinite_article: false,
            controller_after_qualifiers: false,
            enters_under_controller: false,
            iterated_actor_pronoun: false,
            played_by_opponent: None,
            except_during_controller_turn: false,
            trailing_candidate_ability_condition: false,
            chosen_type_this_way: false,
            chosen_type_anaphor: false,
            except_for_exclusions: false,
            distributive_each_qualifier: false,
            equal_or_lesser_mana_value: false,
            one_or_more: false,
            explicit_branch_articles: false,
            one_of_tagged_set: false,
            plural_pronoun_reference: false,
            singular_pronoun_reference: false,
            set_quantifier: None,
            plural_object_noun: false,
            return_destination_first: false,
            explicit_card_noun: false,
            explicit_card_type_noun: None,
            counter_requirement_one_or_more: false,
            counter_requirement_plural_noun: false,
            counter_requirement_plural_subject: false,
            owner_before_zone: false,
            keyword_ability_noun: false,
            absence_subject: false,
            count_at_least: false,
            convoked_referent: 0,
            each_basic_land_type: false,
            counter_requirement_after_zone: false,
            for_each_leading_then: false,
            counter_exclusion_plural_noun: false,
            counter_exclusion_plural_subject: false,
            relative_attachment_state: false,
            relative_characteristic_list: false,
            relative_one_or_more_colors: false,
            prior_effect_action: None,
            put_into_graveyard_this_way: false,
            additional_cost_object: None,
            same_name_antecedent: None,
            chosen_name_source: None,
            demonstrative_antecedent: None,
            graveyard_entry_history: None,
            global_characteristic_domain: None,
            entered_battlefield_explicit_surface: false,
            activation_source_battlefield_surface: false,
            player_puts_onto_battlefield_surface: false,
            you_had_entry_surface: false,
            mana_source_spent_trailing_if_surface: false,
            as_you_cast_this_turn_surface: false,
            shared_type_antecedent: None,
            continuous_control_exception: false,
            continuous_control_ignore_effect: false,
            single_target_if_that_target_surface: false,
            craft_material_reference: false,
            loyalty_ability_noun: false,
            differently_named_prefix: false,
            equip_costs_paid: false,
            definite_exiled_reference: false,
            unattached_from_reference: false,
            contracted_existential: false,
            simple_past_history_surface: false,
            without_keyword_list: false,
            other_than_source: false,
            supertype_before_state: false,
        }
    }

    pub const fn connective(self) -> ObjectFilterUnionConnective {
        self.connective
    }

    pub const fn with_connective(mut self, connective: ObjectFilterUnionConnective) -> Self {
        self.connective = connective;
        self
    }

    pub const fn with_subtype_before_card_type(mut self, subtype_first: bool) -> Self {
        self.subtype_before_card_type = subtype_first;
        self
    }

    pub const fn subtype_before_card_type(self) -> bool {
        self.subtype_before_card_type
    }

    pub const fn with_terminal_noun_after_type_subtype_union(mut self, terminal: bool) -> Self {
        self.terminal_noun_after_type_subtype_union = terminal;
        self
    }

    pub const fn terminal_noun_after_type_subtype_union(self) -> bool {
        self.terminal_noun_after_type_subtype_union
    }

    pub const fn with_conjunctive_set_surface(mut self, conjunctive: bool) -> Self {
        self.conjunctive_set_surface = conjunctive;
        self
    }

    pub const fn conjunctive_set_surface(self) -> bool {
        self.conjunctive_set_surface
    }

    pub const fn with_serial_or_list(mut self, serial: bool) -> Self {
        self.serial_or_list = serial;
        self
    }

    pub const fn serial_or_list(self) -> bool {
        self.serial_or_list
    }

    pub const fn with_shared_indefinite_article(mut self, shared: bool) -> Self {
        self.shared_indefinite_article = shared;
        self
    }

    pub const fn shared_indefinite_article(self) -> bool {
        self.shared_indefinite_article
    }

    pub const fn with_controller_after_qualifiers(mut self, postpositive: bool) -> Self {
        self.controller_after_qualifiers = postpositive;
        self
    }

    pub const fn controller_after_qualifiers(self) -> bool {
        self.controller_after_qualifiers
    }

    pub const fn with_enters_under_controller(mut self, postpositive: bool) -> Self {
        self.enters_under_controller = postpositive;
        self
    }

    pub const fn enters_under_controller(self) -> bool {
        self.enters_under_controller
    }

    pub const fn with_iterated_actor_pronoun(mut self, pronoun: bool) -> Self {
        self.iterated_actor_pronoun = pronoun;
        self
    }

    pub const fn iterated_actor_pronoun(self) -> bool {
        self.iterated_actor_pronoun
    }

    pub const fn with_played_by_opponent(
        mut self,
        surface: Option<PlayedByOpponentSurface>,
    ) -> Self {
        self.played_by_opponent = surface;
        self
    }

    pub const fn played_by_opponent(self) -> Option<PlayedByOpponentSurface> {
        self.played_by_opponent
    }

    pub const fn with_except_during_controller_turn(mut self, except: bool) -> Self {
        self.except_during_controller_turn = except;
        self
    }

    pub const fn except_during_controller_turn(self) -> bool {
        self.except_during_controller_turn
    }

    pub const fn with_trailing_candidate_ability_condition(mut self, trailing: bool) -> Self {
        self.trailing_candidate_ability_condition = trailing;
        self
    }

    pub const fn trailing_candidate_ability_condition(self) -> bool {
        self.trailing_candidate_ability_condition
    }

    pub const fn with_chosen_type_this_way(mut self, this_way: bool) -> Self {
        self.chosen_type_this_way = this_way;
        self
    }

    pub const fn chosen_type_this_way(self) -> bool {
        self.chosen_type_this_way
    }

    pub const fn with_chosen_type_anaphor(mut self, anaphor: bool) -> Self {
        self.chosen_type_anaphor = anaphor;
        self
    }

    pub const fn chosen_type_anaphor(self) -> bool {
        self.chosen_type_anaphor
    }

    pub const fn with_except_for_exclusions(mut self, except_for: bool) -> Self {
        self.except_for_exclusions = except_for;
        self
    }

    pub const fn except_for_exclusions(self) -> bool {
        self.except_for_exclusions
    }

    pub const fn with_distributive_each_qualifier(mut self, each: bool) -> Self {
        self.distributive_each_qualifier = each;
        self
    }

    pub const fn distributive_each_qualifier(self) -> bool {
        self.distributive_each_qualifier
    }

    pub const fn with_equal_or_lesser_mana_value(mut self, compact: bool) -> Self {
        self.equal_or_lesser_mana_value = compact;
        self
    }

    pub const fn equal_or_lesser_mana_value(self) -> bool {
        self.equal_or_lesser_mana_value
    }

    pub const fn one_or_more(self) -> bool {
        self.one_or_more
    }

    pub const fn with_one_or_more(mut self, one_or_more: bool) -> Self {
        self.one_or_more = one_or_more;
        self
    }

    pub const fn with_explicit_branch_articles(mut self, explicit: bool) -> Self {
        self.explicit_branch_articles = explicit;
        self
    }

    pub const fn explicit_branch_articles(self) -> bool {
        self.explicit_branch_articles
    }

    pub const fn with_one_of_tagged_set(mut self, one_of_tagged_set: bool) -> Self {
        self.one_of_tagged_set = one_of_tagged_set;
        self
    }

    pub const fn one_of_tagged_set(self) -> bool {
        self.one_of_tagged_set
    }

    pub const fn with_plural_pronoun_reference(mut self, pronoun: bool) -> Self {
        self.plural_pronoun_reference = pronoun;
        self
    }

    pub const fn plural_pronoun_reference(self) -> bool {
        self.plural_pronoun_reference
    }

    pub const fn with_singular_pronoun_reference(mut self, pronoun: bool) -> Self {
        self.singular_pronoun_reference = pronoun;
        self
    }

    pub const fn singular_pronoun_reference(self) -> bool {
        self.singular_pronoun_reference
    }

    pub const fn with_set_quantifier(
        mut self,
        set_quantifier: Option<crate::effect::SetQuantifierSurface>,
    ) -> Self {
        self.set_quantifier = set_quantifier;
        self
    }

    pub const fn set_quantifier(self) -> Option<crate::effect::SetQuantifierSurface> {
        self.set_quantifier
    }

    pub const fn with_plural_object_noun(mut self, plural: bool) -> Self {
        self.plural_object_noun = plural;
        self
    }

    pub const fn plural_object_noun(self) -> bool {
        self.plural_object_noun
    }

    pub const fn with_return_destination_first(mut self, destination_first: bool) -> Self {
        self.return_destination_first = destination_first;
        self
    }

    pub const fn return_destination_first(self) -> bool {
        self.return_destination_first
    }

    pub const fn explicit_card_noun(self) -> bool {
        self.explicit_card_noun
    }

    pub const fn with_explicit_card_noun(mut self, explicit_card_noun: bool) -> Self {
        self.explicit_card_noun = explicit_card_noun;
        self
    }

    pub const fn explicit_card_type_noun(self) -> Option<CardType> {
        self.explicit_card_type_noun
    }

    pub const fn with_explicit_card_type_noun(mut self, card_type: Option<CardType>) -> Self {
        self.explicit_card_type_noun = card_type;
        self
    }

    pub const fn with_counter_requirement_surface(
        mut self,
        one_or_more: bool,
        plural_noun: bool,
        plural_subject: bool,
    ) -> Self {
        self.counter_requirement_one_or_more = one_or_more;
        self.counter_requirement_plural_noun = plural_noun;
        self.counter_requirement_plural_subject = plural_subject;
        self
    }

    pub const fn counter_requirement_surface(self) -> (bool, bool, bool) {
        (
            self.counter_requirement_one_or_more,
            self.counter_requirement_plural_noun,
            self.counter_requirement_plural_subject,
        )
    }

    pub const fn with_owner_before_zone(mut self, owner_before_zone: bool) -> Self {
        self.owner_before_zone = owner_before_zone;
        self
    }

    pub const fn owner_before_zone(self) -> bool {
        self.owner_before_zone
    }

    pub const fn with_keyword_ability_noun(mut self, noun: bool) -> Self {
        self.keyword_ability_noun = noun;
        self
    }

    pub const fn keyword_ability_noun(self) -> bool {
        self.keyword_ability_noun
    }

    pub const fn with_absence_subject(mut self, absence_subject: bool) -> Self {
        self.absence_subject = absence_subject;
        self
    }

    pub const fn absence_subject(self) -> bool {
        self.absence_subject
    }

    pub const fn with_count_at_least(mut self, at_least: bool) -> Self {
        self.count_at_least = at_least;
        self
    }

    pub const fn count_at_least(self) -> bool {
        self.count_at_least
    }

    pub const fn with_convoked_referent(mut self, referent: u8) -> Self {
        self.convoked_referent = referent;
        self
    }

    pub const fn convoked_referent(self) -> u8 {
        self.convoked_referent
    }

    pub const fn with_each_basic_land_type(mut self, each: bool) -> Self {
        self.each_basic_land_type = each;
        self
    }

    pub const fn each_basic_land_type(self) -> bool {
        self.each_basic_land_type
    }

    pub const fn with_counter_requirement_after_zone(mut self, after_zone: bool) -> Self {
        self.counter_requirement_after_zone = after_zone;
        self
    }

    pub const fn counter_requirement_after_zone(self) -> bool {
        self.counter_requirement_after_zone
    }

    pub const fn with_for_each_leading_then(mut self, leading_then: bool) -> Self {
        self.for_each_leading_then = leading_then;
        self
    }

    pub const fn for_each_leading_then(self) -> bool {
        self.for_each_leading_then
    }

    pub const fn with_counter_exclusion_surface(
        mut self,
        plural_noun: bool,
        plural_subject: bool,
    ) -> Self {
        self.counter_exclusion_plural_noun = plural_noun;
        self.counter_exclusion_plural_subject = plural_subject;
        self
    }

    pub const fn counter_exclusion_surface(self) -> (bool, bool) {
        (
            self.counter_exclusion_plural_noun,
            self.counter_exclusion_plural_subject,
        )
    }

    pub const fn with_relative_attachment_state(mut self, relative: bool) -> Self {
        self.relative_attachment_state = relative;
        self
    }

    pub const fn relative_attachment_state(self) -> bool {
        self.relative_attachment_state
    }

    pub const fn with_relative_characteristic_list(mut self, relative: bool) -> Self {
        self.relative_characteristic_list = relative;
        self
    }

    pub const fn relative_characteristic_list(self) -> bool {
        self.relative_characteristic_list
    }

    pub const fn with_relative_one_or_more_colors(mut self, relative: bool) -> Self {
        self.relative_one_or_more_colors = relative;
        self
    }

    pub const fn relative_one_or_more_colors(self) -> bool {
        self.relative_one_or_more_colors
    }

    pub const fn with_prior_effect_action(mut self, action: Option<PriorEffectAction>) -> Self {
        self.prior_effect_action = action;
        self
    }

    pub const fn prior_effect_action(self) -> Option<PriorEffectAction> {
        self.prior_effect_action
    }

    pub const fn with_put_into_graveyard_this_way(mut self, authored: bool) -> Self {
        self.put_into_graveyard_this_way = authored;
        self
    }

    pub const fn put_into_graveyard_this_way(self) -> bool {
        self.put_into_graveyard_this_way
    }

    pub const fn with_additional_cost_object(
        mut self,
        surface: Option<AdditionalCostObjectSurface>,
    ) -> Self {
        self.additional_cost_object = surface;
        self
    }

    pub const fn additional_cost_object(self) -> Option<AdditionalCostObjectSurface> {
        self.additional_cost_object
    }

    pub const fn with_same_name_antecedent(
        mut self,
        surface: Option<SameNameAntecedentSurface>,
    ) -> Self {
        self.same_name_antecedent = surface;
        self
    }

    pub const fn same_name_antecedent(self) -> Option<SameNameAntecedentSurface> {
        self.same_name_antecedent
    }

    pub const fn with_chosen_name_source(
        mut self,
        surface: Option<ChosenNameSourceSurface>,
    ) -> Self {
        self.chosen_name_source = surface;
        self
    }

    pub const fn chosen_name_source(self) -> Option<ChosenNameSourceSurface> {
        self.chosen_name_source
    }

    pub const fn with_shared_type_antecedent(mut self, surface: Option<DemonstrativeAntecedentSurface>) -> Self {
        self.shared_type_antecedent = surface;
        self
    }
    pub const fn shared_type_antecedent(self) -> Option<DemonstrativeAntecedentSurface> { self.shared_type_antecedent }

    pub const fn with_continuous_control_exception(mut self, exception: bool) -> Self {
        self.continuous_control_exception = exception;
        self
    }

    pub const fn continuous_control_exception(self) -> bool {
        self.continuous_control_exception
    }

    pub const fn with_continuous_control_ignore_effect(mut self, ignore: bool) -> Self {
        self.continuous_control_ignore_effect = ignore;
        self
    }

    pub const fn continuous_control_ignore_effect(self) -> bool {
        self.continuous_control_ignore_effect
    }

    pub const fn with_single_target_if_that_target(mut self, surface: bool) -> Self {
        self.single_target_if_that_target_surface = surface;
        self
    }

    pub const fn single_target_if_that_target(self) -> bool {
        self.single_target_if_that_target_surface
    }

    pub const fn with_craft_material_reference(mut self, authored: bool) -> Self {
        self.craft_material_reference = authored;
        self
    }

    pub const fn craft_material_reference(self) -> bool {
        self.craft_material_reference
    }

    pub const fn with_equip_costs_paid(mut self, authored: bool) -> Self {
        self.equip_costs_paid = authored;
        self
    }

    pub const fn equip_costs_paid(self) -> bool {
        self.equip_costs_paid
    }

    pub const fn with_differently_named_prefix(mut self, authored: bool) -> Self {
        self.differently_named_prefix = authored;
        self
    }

    pub const fn differently_named_prefix(self) -> bool {
        self.differently_named_prefix
    }

    pub const fn with_loyalty_ability_noun(mut self, authored: bool) -> Self {
        self.loyalty_ability_noun = authored;
        self
    }

    pub const fn loyalty_ability_noun(self) -> bool {
        self.loyalty_ability_noun
    }

    pub const fn with_definite_exiled_reference(mut self, authored: bool) -> Self {
        self.definite_exiled_reference = authored;
        self
    }

    pub const fn definite_exiled_reference(self) -> bool {
        self.definite_exiled_reference
    }

    pub const fn with_unattached_from_reference(mut self, authored: bool) -> Self {
        self.unattached_from_reference = authored;
        self
    }

    pub const fn unattached_from_reference(self) -> bool {
        self.unattached_from_reference
    }

    pub const fn with_simple_past_history_surface(mut self, authored: bool) -> Self {
        self.simple_past_history_surface = authored;
        self
    }

    pub const fn simple_past_history_surface(self) -> bool {
        self.simple_past_history_surface
    }

    pub const fn with_demonstrative_antecedent(
        mut self,
        surface: Option<DemonstrativeAntecedentSurface>,
    ) -> Self {
        self.demonstrative_antecedent = surface;
        self
    }

    pub const fn demonstrative_antecedent(self) -> Option<DemonstrativeAntecedentSurface> {
        self.demonstrative_antecedent
    }

    pub const fn with_graveyard_entry_history(
        mut self,
        surface: Option<GraveyardEntryHistorySurface>,
    ) -> Self {
        self.graveyard_entry_history = surface;
        self
    }

    pub const fn graveyard_entry_history(self) -> Option<GraveyardEntryHistorySurface> {
        self.graveyard_entry_history
    }

    pub const fn with_global_characteristic_domain(
        mut self,
        surface: Option<GlobalCharacteristicDomainSurface>,
    ) -> Self {
        self.global_characteristic_domain = surface;
        self
    }

    pub const fn global_characteristic_domain(self) -> Option<GlobalCharacteristicDomainSurface> {
        self.global_characteristic_domain
    }

    pub const fn with_activation_source_battlefield_surface(mut self, explicit: bool) -> Self {
        self.activation_source_battlefield_surface = explicit;
        self
    }

    pub const fn activation_source_battlefield_surface(self) -> bool {
        self.activation_source_battlefield_surface
    }

    pub const fn with_entered_battlefield_explicit_surface(mut self, explicit: bool) -> Self {
        self.entered_battlefield_explicit_surface = explicit;
        self
    }

    pub const fn entered_battlefield_explicit_surface(self) -> bool {
        self.entered_battlefield_explicit_surface
    }

    pub const fn with_player_puts_onto_battlefield_surface(mut self, authored: bool) -> Self {
        self.player_puts_onto_battlefield_surface = authored;
        self
    }

    pub const fn player_puts_onto_battlefield_surface(self) -> bool {
        self.player_puts_onto_battlefield_surface
    }

    pub const fn with_you_had_entry_surface(mut self, authored: bool) -> Self {
        self.you_had_entry_surface = authored;
        self
    }

    pub const fn you_had_entry_surface(self) -> bool {
        self.you_had_entry_surface
    }

    pub const fn with_mana_source_spent_trailing_if_surface(mut self, trailing: bool) -> Self {
        self.mana_source_spent_trailing_if_surface = trailing;
        self
    }

    pub const fn mana_source_spent_trailing_if_surface(self) -> bool {
        self.mana_source_spent_trailing_if_surface
    }

    pub const fn with_as_you_cast_this_turn_surface(mut self, authored: bool) -> Self {
        self.as_you_cast_this_turn_surface = authored;
        self
    }

    pub const fn as_you_cast_this_turn_surface(self) -> bool {
        self.as_you_cast_this_turn_surface
    }
}

// Presentation-only metadata is ignored by PartialEq.
impl std::hash::Hash for ObjectFilterUnionSurface {
    fn hash<H: std::hash::Hasher>(&self, _: &mut H) {}
}

impl PartialEq for ObjectFilterUnionSurface {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

impl Eq for ObjectFilterUnionSurface {}

/// Which power/toughness reference a filter should use.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, TagKeyWalk, Hash)]
pub enum PtReference {
    #[default]
    Effective,
    Base,
}

/// Relationship between a candidate object's own power and toughness.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk, Hash)]
pub enum PowerToughnessRelation {
    PowerGreaterThanToughness,
    ToughnessGreaterThanPower,
    NotEqual,
}

/// Relationship an object may have with a tagged object set.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk, Hash)]
pub enum TaggedOpbjectRelation {
    IsTaggedObject,
    /// Matches the captured object incarnation, never a later zone-change object.
    SameObjectId,
    /// Identity membership retained from an entry-time sacrifice choice. This
    /// is runtime-equivalent to `IsTaggedObject`, while preserving the authored
    /// characteristic surface "sacrificed as it entered."
    IsTaggedObjectSacrificedAsSourceEntered,
    SharesCardType,
    /// Runtime-equivalent to `SharesCardType`, while preserving the rare
    /// Oracle surface that explicitly says "permanent type."
    SharesPermanentType,
    SharesSubtypeWithTagged,
    /// The candidate must share at least one subtype with every object in the
    /// tagged set. The shared subtype may differ between tagged objects.
    SharesSubtypeWithEachTagged,
    SharesColorWithTagged,
    SharesMostCommonPermanentColor,
    SameStableId,
    SameNameAsTagged,
    DifferentNameFromTagged,
    SameControllerAsTagged,
    SameManaValueAsTagged,
    /// The candidate shares a mana value with a different object in the
    /// tagged set. Unlike `SameManaValueAsTagged`, membership in the set does
    /// not make this relation vacuously true for the candidate itself.
    SameManaValueAsAnotherTagged,
    ManaValueLteTagged,
    ManaValueLtTagged,
    AttachedToTaggedObject,
    /// The candidate was among the attachments recorded on the tagged
    /// object's last-known snapshot. Unlike `AttachedToTaggedObject`, this
    /// remains true after the tagged object leaves the battlefield and the
    /// game's ordinary attachment cleanup detaches the candidate.
    WasAttachedToTaggedObject,
    SoulbondPartnerOfTagged,
    /// The candidate is in the same attacking band as the tagged object
    /// (CR 702.22): "creatures banded with it".
    BandedWithTagged,
    IsNotTaggedObject,
    /// The candidate is an object target of the tagged stack object (a spell
    /// or ability still on the stack): "gain control of those permanents"
    /// after "whenever you cast a spell that targets one or more permanents".
    TargetedByTaggedObject,
    /// The candidate could produce at least one type of mana that the tagged
    /// object could produce (Mana Web).
    SharesProducibleManaTypeWithTagged,
    /// Positive damage from this exact object incarnation to the remembered
    /// recipient during the current turn, even if that recipient has left.
    DealtDamageToTaggedThisTurn { combat_only: bool },
    /// The candidate is the object the tagged object was attached to, per the
    /// tagged object's last-known snapshot ("If that Equipment was attached to
    /// a creature, ... that creature", Unforge). Appended for wire stability.
    WasHostOfTaggedObject,
    /// The candidate has a name chosen by its own owner among the tagged
    /// name choices ("If the card a player revealed has the name they chose",
    /// Conundrum Sphinx): each chooser's snapshot is controlled by that
    /// chooser. Appended for wire stability.
    SameNameAsTaggedChosenByOwner,
    /// The candidate shares no card type with any tagged object ("a card of
    /// the other type" relative to the triggering instant or sorcery spell,
    /// Gale, Waterdeep Prodigy). Appended for wire stability.
    SharesNoCardTypeWithTagged,
    /// Positive damage from the tagged object incarnation to the candidate
    /// during the current turn, even if the tagged object has since left
    /// ("a creature dealt damage by the targeted creature this turn",
    /// Runesword). Appended for wire stability.
    WasDealtDamageByTaggedThisTurn,
    /// The tagged Aura could legally be attached to the candidate (its
    /// enchant ability and protection, CR 303.4) and is not the permanent it
    /// is attached to now: "another permanent it can enchant" (Aura Graft).
    /// Appended for wire stability.
    CouldBeEnchantedByTagged,
    /// A name chosen for the source which the tagged object does not have.
    OtherChosenNameThanTagged,
}

/// A characteristic that can be compared between a candidate object and a
/// separately filtered set of objects.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk, Hash)]
pub enum ObjectCharacteristic {
    CardType,
    /// Runtime-equivalent to `CardType`, while preserving Oracle's
    /// "permanent type" surface.
    PermanentType,
    Subtype(SubtypeFamily),
    Color,
    ManaValue,
    /// At least one shared name; nameless objects never share a name.
    Name,
    /// Identical card-type sets ("two cards that share all their card
    /// types"). Appended for wire stability.
    AllCardTypes,
}

impl ObjectCharacteristic {
    /// Whether two card-type lists are the same set, the comparison behind
    /// `AllCardTypes`. Typeless objects never share all their card types.
    pub fn card_type_sets_match(left: &[CardType], right: &[CardType]) -> bool {
        !left.is_empty()
            && left.iter().all(|card_type| right.contains(card_type))
            && right.iter().all(|card_type| left.contains(card_type))
    }

    pub fn sharing_phrase(self) -> String {
        match self {
            Self::AllCardTypes => "all their card types".to_string(),
            Self::CardType => "a card type".to_string(),
            Self::PermanentType => "a permanent type".to_string(),
            Self::Subtype(family) => format!("a {}", family.type_phrase()),
            Self::Color => "a color".to_string(),
            Self::ManaValue => "mana value".to_string(),
            Self::Name => "a name".to_string(),
        }
    }
}

/// Whether a candidate must share at least one listed characteristic with the
/// comparison set, or share none of them.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk, Hash)]
pub enum ObjectCharacteristicRelationKind {
    SharesAny,
    SharesNone,
    /// At least one candidate subtype in a declared family is absent from
    /// the union of matching comparison objects. Partial overlap is allowed.
    HasUnrepresentedSubtype,
}

/// A relation between the candidate object and all objects selected by
/// `comparison`.
///
/// Multiple characteristics are alternatives, matching Oracle constructions
/// such as "shares a color or mana value with the exiled card."
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct ObjectCharacteristicRelation {
    pub kind: ObjectCharacteristicRelationKind,
    pub characteristics: Vec<ObjectCharacteristic>,
    pub comparison: ObjectFilter,
    /// "another" is relative to the candidate being compared, not the
    /// ability's source. Older relation payloads retain inclusive semantics.
    #[cfg_attr(feature = "serde", serde(default))]
    pub exclude_candidate: bool,
}

impl ObjectCharacteristicRelation {
    pub fn shares(characteristics: Vec<ObjectCharacteristic>, comparison: ObjectFilter) -> Self {
        Self {
            kind: ObjectCharacteristicRelationKind::SharesAny,
            characteristics,
            comparison,
            exclude_candidate: false,
        }
    }

    pub fn shares_none(
        characteristics: Vec<ObjectCharacteristic>,
        comparison: ObjectFilter,
    ) -> Self {
        Self {
            kind: ObjectCharacteristicRelationKind::SharesNone,
            characteristics,
            comparison,
            exclude_candidate: false,
        }
    }

    pub fn excluding_candidate(mut self) -> Self {
        self.exclude_candidate = true;
        self
    }

    pub fn comparison_description(&self) -> String {
        if self.comparison.zone == Some(Zone::Hand)
            && self.comparison.owner == Some(PlayerFilter::OwnerOf(ObjectRef::FilterCandidate))
            && (ObjectFilter::from(crate::filter_model::ObjectFilterFields {
                zone: None,
                owner: None,
                ..crate::filter_model::ObjectFilterFields::from(self.comparison.clone())
            })) == ObjectFilter::default()
        {
            return if self.exclude_candidate {
                "another card in their hand"
            } else {
                "a card in their hand"
            }
            .into();
        }
        if self.comparison.tagged_constraints.iter().any(|constraint| {
            constraint.relation == TaggedOpbjectRelation::IsTaggedObject
                && constraint.tag.as_str() == crate::SOURCE_EXILED_TAG
        }) {
            return "the exiled card".to_string();
        }

        let description = self.comparison.description();
        if self.exclude_candidate {
            let bare = description
                .strip_prefix("a ")
                .or_else(|| description.strip_prefix("an "))
                .unwrap_or(&description);
            return format!("another {bare}");
        }
        let keep_bare_reference = self.comparison.tagged_constraints.iter().any(|constraint| {
            constraint.relation == TaggedOpbjectRelation::IsTaggedObject
                && matches!(constraint.tag.as_str(), "equipped" | "enchanted")
        });
        if keep_bare_reference {
            description
        } else {
            ensure_indefinite_article(description)
        }
    }
}

/// Alternative casting capability qualifier for card filters.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk, Hash)]
pub enum AlternativeCastKind {
    Blitz,
    Dash,
    Flashback,
    JumpStart,
    Escape,
    Madness,
    Miracle,
    Suspend,
    Foretell,
}

/// Counter-state qualifier for object filters.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk, Hash)]
pub enum CounterConstraint {
    Any,
    Typed(CounterType),
    AtLeast {
        counter_type: Option<CounterType>,
        count: u32,
    },
}

/// A parity requirement for numeric object properties.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk, Hash)]
pub enum ParityRequirement {
    Odd,
    Even,
    Chosen,
    /// The parity other than the source's chosen quality ("without mana
    /// value of the chosen quality").
    NotChosen,
}

impl ParityRequirement {
    pub fn explicit_label(self) -> Option<&'static str> {
        match self {
            Self::Odd => Some("odd"),
            Self::Even => Some("even"),
            Self::Chosen | Self::NotChosen => None,
        }
    }

    pub fn describe_axis(self, axis: &str) -> String {
        match self {
            Self::Odd | Self::Even => {
                format!("with {} {axis}", self.explicit_label().unwrap_or(""))
            }
            Self::Chosen => format!("with {axis} of the chosen quality"),
            Self::NotChosen => format!("without {axis} of the chosen quality"),
        }
    }
}

/// Power relationship against the source object in filter context.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk, Hash)]
pub enum SourcePowerRelation {
    LessThanSource,
}

/// Stack object kind constraint for stack-targeting filters.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk, Hash)]
pub enum StackObjectKind {
    Spell,
    Ability,
    ActivatedAbility,
    TriggeredAbility,
    SpellOrAbility,
}

/// A tagged-object constraint used by object filters.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, Eq, TagKeyWalk, Hash)]
pub struct TaggedObjectConstraint {
    pub tag: TagKey,
    pub relation: TaggedOpbjectRelation,
}

/// Filter for selecting players.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, Default, TagKeyWalk, Hash)]
#[tag_walk(player_ref)]
pub enum PlayerFilter {
    #[default]
    Any,
    You,
    NotYou,
    Opponent,
    Teammate,
    /// The nearest in-game player seated to the effect controller's left.
    PlayerToYourLeft,
    /// The nearest in-game player seated to the effect controller's right.
    PlayerToYourRight,
    Active,
    Defending,
    Attacking,
    DamagedPlayer,
    EffectController,
    Specific(PlayerId),
    MostLifeTied,
    LowestLifeTied,
    MostCardsInHand,
    CastCardTypeThisTurn(CardType),
    /// A player the source creature attacked this turn.
    ///
    /// This is source-relative rather than controller-relative: it matches
    /// the player named by a `CreatureAttackedEvent` whose attacker is the
    /// current resolving source.
    AttackedBySourceThisTurn,
    /// A player matching `base` that the current source object has dealt
    /// positive damage to at any earlier point in this game.
    ///
    /// Source identity is object-instance-relative: a permanent that leaves
    /// and returns does not inherit the earlier object's damage history.
    WasDealtDamageBySourceThisGame {
        base: Box<PlayerFilter>,
        /// Only damage dealt this turn ("target player dealt damage by this
        /// creature this turn", Wicked Akuba). Older payloads mean this game.
        #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "std::ops::Not::not"))]
        this_turn: bool,
    },
    /// A player matching `base` who was dealt positive combat damage this
    /// game by an object matching `sources` at the time it dealt that damage.
    WasDealtCombatDamageBySourcesThisGame {
        base: Box<PlayerFilter>,
        sources: Box<ObjectFilter>,
    },
    /// A player matching `base` who has lost life during the current turn.
    ///
    /// This is a target-legality fact as well as a resolution-time filter:
    /// effects such as "target player who lost life this turn" must reject a
    /// player before the target is announced when their history does not
    /// satisfy the qualifier.
    LostLifeThisTurn {
        base: Box<PlayerFilter>,
    },
    /// A player matching `base` who was dealt positive combat damage this
    /// turn by at least `minimum` distinct objects matching `sources` at the
    /// time they dealt that damage.
    WasDealtCombatDamageByDistinctSourcesThisTurn {
        base: Box<PlayerFilter>,
        sources: Box<ObjectFilter>,
        minimum: u32,
    },
    CardsInHandAtLeastMoreThanYou {
        base: Box<PlayerFilter>,
        count: u32,
    },
    HasMoreLifeThanYou {
        base: Box<PlayerFilter>,
    },
    /// An opponent of `player` who controls strictly more objects matching
    /// `filter` than that player controls.
    OpponentWithMoreControlledObjectsThan {
        player: Box<PlayerFilter>,
        filter: Box<ObjectFilter>,
        /// Compare in the other direction: the opponent has strictly fewer
        /// matching objects than that player (Oath of Ghouls). When `filter`
        /// names a zone other than the battlefield, each player's count is
        /// the matching cards they own in that zone.
        #[cfg_attr(feature = "serde", serde(default))]
        fewer: bool,
        /// "... as you activate this ability" (Keeper of the Beasts): the
        /// comparison is a targeting restriction checked only as the target
        /// is chosen; on resolution only the opponent relation is rechecked
        /// (CR 601.2c via 602.2b, 608.2b).
        #[cfg_attr(feature = "serde", serde(default))]
        as_you_activate: bool,
        /// "who has at least two fewer creature cards in their graveyard than
        /// you do" (Keeper of the Dead): the least margin of the comparison.
        /// `0` (and `1`) is the plain strict comparison. Appended.
        #[cfg_attr(feature = "serde", serde(default))]
        minimum_difference: u32,
    },
    /// The unique in-game player who controls more objects matching `filter`
    /// than every other in-game player. No player matches when the lead is
    /// tied.
    ControlsMost {
        filter: Box<ObjectFilter>,
    },
    MaxSpeed {
        base: Box<PlayerFilter>,
        has_max_speed: bool,
    },
    /// The opponents of the player(s) `base` names ("each of that player's
    /// opponents"), as opposed to `Opponent`, which is relative to you.
    OpponentOf(Box<PlayerFilter>),
    ChosenPlayer,
    TaggedPlayer(TagKey),
    IteratedPlayer,
    TargetPlayerOrControllerOfTarget,
    Target(Box<PlayerFilter>),
    /// A player selected by an earlier target declaration. Runtime resolution
    /// is identical to `Target`, but compiled text uses anaphoric
    /// "that player" / "their" wording and does not imply a new target.
    AliasedTarget(Box<PlayerFilter>),
    Excluding {
        base: Box<PlayerFilter>,
        excluded: Box<PlayerFilter>,
    },
    ControllerOf(ObjectRef),
    OwnerOf(ObjectRef),
    AliasedOwnerOf(ObjectRef),
    AliasedControllerOf(ObjectRef),
    /// Every in-game player tied for the minimum current number of matching
    /// permanents. Iteration snapshots this set before applying any actions.
    /// Appended to preserve existing serialized variant ordinals.
    ControlsFewestTied {
        filter: Box<ObjectFilter>,
    },
    /// "the player to their left": the nearest in-game player seated to the
    /// left of the player `base` names (CR 101.4a). Appended to preserve
    /// existing serialized variant ordinals.
    PlayerToLeftOf(Box<PlayerFilter>),
    /// "who cast a spell this turn" / "who attacked with a creature this
    /// turn" (Angelic Arbiter): players by this turn's history. Appended to
    /// preserve existing serialized variant ordinals.
    TurnHistory(PlayerTurnHistoryFilter),
    /// A player who owns at least one object matching the complete filter.
    /// Used for quantified personal zones without iterating individual cards.
    OwnsMatchingObject { filter: Box<ObjectFilter> },
    /// Every in-game player matching `base` whose life total is at least that
    /// of every other in-game player matching `base` ("an opponent with the
    /// most life among your opponents"): ties all match, so the chooser picks
    /// among the tied players. Appended to preserve serialized ordinals.
    MostLifeTiedAmong { base: Box<PlayerFilter> },
    /// A player matching `base` whose `quantity` is strictly greater than
    /// that of every player `other` names ("target player who has more life
    /// than they do", Oath of Mages). No match when `other` names nobody.
    /// Appended to preserve serialized ordinals.
    QuantityGreaterThanPlayer {
        base: Box<PlayerFilter>,
        other: Box<PlayerFilter>,
        quantity: PlayerQuantity,
    },
    /// A player who controls at least one permanent matching the complete
    /// filter ("each player who controls a white creature", Disorder). The
    /// filter is evaluated with that player as the iterated player.
    /// Appended to preserve serialized ordinals.
    ControlsMatchingObject { filter: Box<ObjectFilter> },
    /// "the opponent to your left" (Barroom Brawl): the nearest in-game
    /// opponent seated to the effect controller's left. Distinct from
    /// `PlayerToYourLeft` when a teammate sits there. Appended to preserve
    /// serialized ordinals.
    OpponentToYourLeft,
    /// "the monarch" (Azure Fleet Admiral, CR 724): the player who currently
    /// has the monarch designation; matches no one while there is none.
    /// Appended to preserve serialized ordinals.
    Monarch,
    /// "that player or that planeswalker's owner" / "... that battle's
    /// protector": the player of an earlier "target player or <object>"
    /// choice, or the named relation of the chosen object. The owner/protector
    /// counterpart of `TargetPlayerOrControllerOfTarget`. Appended to preserve
    /// serialized ordinals.
    TargetPlayerOrRelatedPlayerOfTarget(TargetObjectPlayerRelation),
    /// Existential attachment relation, independent of ownership/controller.
    /// Each matching player is selected once even with multiple attachments.
    WithMatchingAttachments { base: Box<PlayerFilter>, filter: Box<ObjectFilter> },
}

/// The player an object names in [`PlayerFilter::TargetPlayerOrRelatedPlayerOfTarget`].
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, TagKeyWalk)]
pub enum TargetObjectPlayerRelation {
    /// The object's owner.
    Owner,
    /// The battle's designated protector (CR 310.8).
    Protector,
}

impl TargetObjectPlayerRelation {
    pub fn noun(self) -> &'static str {
        match self {
            Self::Owner => "owner",
            Self::Protector => "protector",
        }
    }
}

/// A per-player quantity compared by [`PlayerFilter::QuantityGreaterThanPlayer`].
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, TagKeyWalk)]
pub enum PlayerQuantity {
    Life,
    CardsInHand,
}

impl PlayerQuantity {
    pub fn noun_phrase(self) -> &'static str {
        match self {
            Self::Life => "life",
            Self::CardsInHand => "cards in hand",
        }
    }
}

/// A player's action this turn, for [`PlayerFilter::TurnHistory`].
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, TagKeyWalk)]
pub enum PlayerTurnHistoryFilter {
    /// Cast one or more spells this turn.
    CastSpell,
    /// Attacked with one or more creatures this turn.
    AttackedWithCreature,
    /// Was dealt damage this turn ("any target that was dealt damage this
    /// turn", Needle Drop). Appended to preserve serialized ordinals.
    WasDealtDamage,
    /// Attacked you or a planeswalker you control with one or more creatures
    /// this turn ("each opponent who attacked you or a planeswalker you
    /// control this turn", Sandswirl Wanderglyph). "You" is the filter
    /// context's controller. Appended to preserve serialized ordinals.
    AttackedYouOrYourPlaneswalker,
}

impl PlayerTurnHistoryFilter {
    pub fn relative_clause(self) -> &'static str {
        match self {
            Self::CastSpell => "who cast a spell this turn",
            Self::AttackedWithCreature => "who attacked with a creature this turn",
            Self::WasDealtDamage => "that was dealt damage this turn",
            Self::AttackedYouOrYourPlaneswalker => {
                "who attacked you or a planeswalker you control this turn"
            }
        }
    }
}

impl PlayerFilter {
    /// Live attacking opponents of the attacked player captured by this
    /// declaration event. The runtime binds the set when constructing a filter
    /// context; the event's original attacking players are a different role.
    pub fn opponents_attacking_event_defender() -> Self {
        Self::excluding(
            Self::TaggedPlayer(crate::tag::CURRENT_PLAYERS_ATTACKING_EVENT_DEFENDER_TAG.into()),
            Self::your_team(),
        )
    }
    pub fn is_opponents_attacking_event_defender(&self) -> bool {
        self == &Self::opponents_attacking_event_defender()
    }
    pub fn target_player() -> Self {
        Self::Target(Box::new(Self::Any))
    }

    pub fn target_opponent() -> Self {
        Self::Target(Box::new(Self::Opponent))
    }

    /// "another target player": a second player target distinct from the
    /// player target announced earlier in the same ability.
    pub fn another_target_player() -> Self {
        Self::Target(Box::new(Self::excluding(Self::Any, Self::target_player())))
    }

    pub fn excluding(base: PlayerFilter, excluded: PlayerFilter) -> Self {
        Self::Excluding {
            base: Box::new(base),
            excluded: Box::new(excluded),
        }
    }

    /// You and every teammate of yours. In a non-team game this matches only
    /// you, because every other player is an opponent.
    pub fn your_team() -> Self {
        Self::excluding(Self::Any, Self::Opponent)
    }

    pub fn is_your_team(&self) -> bool {
        matches!(
            self,
            Self::Excluding { base, excluded }
                if matches!(base.as_ref(), Self::Any)
                    && matches!(excluded.as_ref(), Self::Opponent)
        )
    }

    /// Returns the otherwise-legal player filter for an authored relational
    /// target such as "another target player." The referenced earlier target
    /// is enforced by target-assignment distinctness, not by independently
    /// matching that unresolved reference as part of the new target's domain.
    pub fn relative_target_exclusion_base(&self) -> Option<&Self> {
        let Self::Excluding { base, excluded } = self else {
            return None;
        };
        matches!(excluded.as_ref(), Self::Target(_) | Self::AliasedTarget(_))
            .then_some(base.as_ref())
    }

    pub fn with_max_speed(base: PlayerFilter) -> Self {
        Self::MaxSpeed {
            base: Box::new(base),
            has_max_speed: true,
        }
    }

    pub fn without_max_speed(base: PlayerFilter) -> Self {
        Self::MaxSpeed {
            base: Box::new(base),
            has_max_speed: false,
        }
    }

    pub fn was_dealt_damage_by_source_this_game(base: PlayerFilter) -> Self {
        Self::WasDealtDamageBySourceThisGame {
            base: Box::new(base),
            this_turn: false,
        }
    }

    /// A player matching `base` the current source dealt damage to this turn.
    pub fn was_dealt_damage_by_source_this_turn(base: PlayerFilter) -> Self {
        Self::WasDealtDamageBySourceThisGame {
            base: Box::new(base),
            this_turn: true,
        }
    }

    pub fn was_dealt_combat_damage_by_sources_this_game(
        base: PlayerFilter,
        sources: ObjectFilter,
    ) -> Self {
        Self::WasDealtCombatDamageBySourcesThisGame {
            base: Box::new(base),
            sources: Box::new(sources),
        }
    }

    pub fn lost_life_this_turn(base: PlayerFilter) -> Self {
        Self::LostLifeThisTurn {
            base: Box::new(base),
        }
    }

    pub fn was_dealt_combat_damage_by_distinct_sources_this_turn(
        base: PlayerFilter,
        sources: ObjectFilter,
        minimum: u32,
    ) -> Self {
        Self::WasDealtCombatDamageByDistinctSourcesThisTurn {
            base: Box::new(base),
            sources: Box::new(sources),
            minimum,
        }
    }

    pub fn mentions_iterated_player(&self) -> bool { self.mentions_player_filter(&PlayerFilter::IteratedPlayer) }

    pub fn mentions_player_filter(&self, needle: &PlayerFilter) -> bool {
        if self == needle { return true; }
        match self {
            Self::IteratedPlayer => false,
            Self::Target(inner) | Self::AliasedTarget(inner) => inner.mentions_player_filter(needle),
            Self::CardsInHandAtLeastMoreThanYou { base, .. } => base.mentions_player_filter(needle),
            Self::WasDealtDamageBySourceThisGame { base, .. } => base.mentions_player_filter(needle),
            Self::WasDealtCombatDamageBySourcesThisGame { base, sources } => {
                base.mentions_player_filter(needle) || sources.mentions_player_filter(needle)
            }
            Self::LostLifeThisTurn { base } => base.mentions_player_filter(needle),
            Self::WasDealtCombatDamageByDistinctSourcesThisTurn { base, sources, .. } => {
                base.mentions_player_filter(needle) || sources.mentions_player_filter(needle)
            }
            Self::HasMoreLifeThanYou { base } | Self::MostLifeTiedAmong { base } => base.mentions_player_filter(needle),
            Self::QuantityGreaterThanPlayer { base, other, .. } => {
                base.mentions_player_filter(needle) || other.mentions_player_filter(needle)
            }
            Self::OpponentWithMoreControlledObjectsThan { player, filter, .. } => {
                player.mentions_player_filter(needle) || filter.mentions_player_filter(needle)
            }
            Self::WithMatchingAttachments { base, filter } => {
                base.mentions_player_filter(needle) || filter.mentions_player_filter(needle)
            }
            Self::ControlsMost { filter } | Self::ControlsFewestTied { filter } | Self::OwnsMatchingObject { filter } | Self::ControlsMatchingObject { filter } => {
                filter.mentions_player_filter(needle)
            }
            Self::OpponentOf(base) | Self::PlayerToLeftOf(base) | Self::MaxSpeed { base, .. } => {
                base.mentions_player_filter(needle)
            }
            Self::Excluding { base, excluded } => {
                base.mentions_player_filter(needle) || excluded.mentions_player_filter(needle)
            }
            Self::Any
            | Self::You
            | Self::NotYou
            | Self::Opponent
            | Self::Teammate
            | Self::PlayerToYourLeft
            | Self::OpponentToYourLeft
            | Self::Monarch
            | Self::PlayerToYourRight
            | Self::Active
            | Self::Defending
            | Self::Attacking
            | Self::DamagedPlayer
            | Self::EffectController
            | Self::Specific(_)
            | Self::MostLifeTied
            | Self::LowestLifeTied
            | Self::MostCardsInHand
            | Self::CastCardTypeThisTurn(_)
            | Self::TurnHistory(_)
            | Self::AttackedBySourceThisTurn
            | Self::ChosenPlayer
            | Self::TaggedPlayer(_)
            | Self::TargetPlayerOrControllerOfTarget
            | Self::TargetPlayerOrRelatedPlayerOfTarget(_)
            | Self::ControllerOf(_)
            | Self::OwnerOf(_)
            | Self::AliasedOwnerOf(_)
            | Self::AliasedControllerOf(_) => false,
        }
    }

    pub fn description(&self) -> String {
        match self {
            Self::TurnHistory(history) => format!("a player {}", history.relative_clause()),
            Self::Any => "a player".to_string(),
            Self::You => "you".to_string(),
            Self::NotYou => "a player other than you".to_string(),
            Self::Opponent => "an opponent".to_string(),
            Self::Teammate => "a teammate".to_string(),
            Self::PlayerToYourLeft => "the player to your left".to_string(),
            Self::OpponentToYourLeft => "the opponent to your left".to_string(),
            Self::Monarch => "the monarch".to_string(),
            Self::PlayerToYourRight => "the player to your right".to_string(),
            Self::Active => "the active player".to_string(),
            Self::Defending => defending_player_noun().to_string(),
            Self::Attacking => "the attacking player".to_string(),
            Self::DamagedPlayer => "that player".to_string(),
            Self::EffectController => spell_caster_reference(),
            Self::Specific(_) => "that player".to_string(),
            Self::MostLifeTied => "a player with the most life or tied for most life".to_string(),
            Self::LowestLifeTied => {
                "a player with the lowest life or tied for lowest life".to_string()
            }
            Self::MostCardsInHand => "the player who has the most cards in hand".to_string(),
            Self::CastCardTypeThisTurn(card_type) => format!(
                "a player who cast one or more {} spells this turn",
                card_type.to_string().to_ascii_lowercase()
            ),
            Self::AttackedBySourceThisTurn => {
                "a player this creature attacked this turn".to_string()
            }
            Self::WasDealtDamageBySourceThisGame { base, this_turn } => if *this_turn {
                format!("{} dealt damage by this source this turn", base.description())
            } else {
                format!("{} this source has dealt damage to this game", base.description())
            },
            Self::WasDealtCombatDamageBySourcesThisGame { base, sources } => format!(
                "{} dealt combat damage this game by {}",
                base.description(),
                sources.description()
            ),
            Self::LostLifeThisTurn { base } => {
                format!("{} who lost life this turn", base.description())
            }
            Self::WasDealtCombatDamageByDistinctSourcesThisTurn {
                base,
                sources,
                minimum,
            } => format!(
                "{} who was dealt combat damage by {} this turn",
                base.description(),
                describe_distinct_source_threshold(sources, *minimum)
            ),
            Self::CardsInHandAtLeastMoreThanYou { base, count } => {
                let count_text = crate::cardinal_word(*count).unwrap_or_else(|| count.to_string());
                format!(
                    "{} who has at least {} more cards in hand than you do as you activate this ability",
                    base.description(),
                    count_text
                )
            }
            Self::HasMoreLifeThanYou { base } => {
                format!(
                    "{} who has more life than you do as you activate this ability",
                    base.description()
                )
            }
            Self::OpponentWithMoreControlledObjectsThan {
                player,
                filter,
                fewer,
                as_you_activate: true,
                minimum_difference,
            } if matches!(player.as_ref(), Self::You)
                && filter.zone.is_some_and(|zone| zone != Zone::Battlefield) =>
            {
                // "who has at least two fewer creature cards in their
                // graveyard than you do as you activate this ability"
                // (Keeper of the Dead).
                let mut counted = filter.as_ref().clone();
                let zone = counted.zone.take();
                let mut noun = counted.description();
                if !noun.ends_with(" card") && noun != "card" {
                    noun.push_str(" card");
                }
                let noun = pluralize_count_terminal_word(&noun);
                let zone_text = match zone {
                    Some(Zone::Graveyard) => " in their graveyard",
                    Some(Zone::Hand) => " in their hand",
                    Some(Zone::Library) => " in their library",
                    Some(Zone::Exile) => " in exile",
                    _ => "",
                };
                let margin = match *minimum_difference {
                    0 | 1 => String::new(),
                    2 => "at least two ".to_string(),
                    3 => "at least three ".to_string(),
                    count => format!("at least {count} "),
                };
                let comparison = if *fewer { "fewer" } else { "more" };
                format!(
                    "an opponent who has {margin}{comparison} {noun}{zone_text} than you do as you activate this ability"
                )
            }
            Self::OpponentWithMoreControlledObjectsThan {
                player,
                filter,
                fewer: true,
                ..
            } => {
                let mut counted = filter.as_ref().clone();
                let zone = counted.zone.take();
                let mut noun = counted.description();
                // Objects counted outside the battlefield are cards
                // ("fewer creature cards in it").
                if zone.is_some_and(|zone| zone != Zone::Battlefield)
                    && !noun.ends_with(" card")
                    && noun != "card"
                {
                    noun.push_str(" card");
                }
                let noun = pluralize_count_terminal_word(&noun);
                let zone_noun = match zone {
                    Some(Zone::Graveyard) => Some("graveyard"),
                    Some(Zone::Hand) => Some("hand"),
                    Some(Zone::Library) => Some("library"),
                    _ => None,
                };
                match zone_noun {
                    Some(zone_noun) => format!(
                        "an opponent of {} whose {zone_noun} has fewer {noun} in it than their {zone_noun} does",
                        player.description(),
                    ),
                    None => format!(
                        "an opponent of {} who has fewer {noun}{} than they do",
                        player.description(),
                        if zone == Some(Zone::Exile) {
                            " in exile"
                        } else {
                            ""
                        },
                    ),
                }
            }
            Self::OpponentWithMoreControlledObjectsThan {
                player,
                filter,
                as_you_activate: true,
                ..
            } if matches!(player.as_ref(), Self::You) => format!(
                "an opponent who controls more {} than you do as you activate this ability",
                pluralize_count_terminal_word(&filter.description())
            ),
            // "a player who controls more lands than you" (Cartographer's
            // Hawk): only an opponent can, so name the comparison with you.
            Self::OpponentWithMoreControlledObjectsThan { player, filter, .. }
                if matches!(player.as_ref(), Self::You)
                    && filter.zone.is_none_or(|zone| zone == Zone::Battlefield) =>
            {
                format!(
                    "an opponent who controls more {} than you",
                    pluralize_count_terminal_word(&filter.description())
                )
            }
            Self::OpponentWithMoreControlledObjectsThan { player, filter, .. } => format!(
                "an opponent of {} who controls more {} than they do",
                player.description(),
                pluralize_count_terminal_word(&filter.description())
            ),
            Self::ControlsMost { filter } => format!(
                "the player who controls the most {}",
                pluralize_count_terminal_word(&filter.description())
            ),
            Self::OwnsMatchingObject { filter } => format!("a player who owns {}", filter.description()),
            Self::ControlsMatchingObject { filter } => format!("a player who controls {}", filter.description()),
            Self::WithMatchingAttachments { base, filter } => format!("{} with {} attached to them", base.description(), filter.description()),
            Self::MostLifeTiedAmong { base } => describe_most_life_tied_among(base),
            Self::QuantityGreaterThanPlayer { base, other, quantity } => {
                describe_quantity_greater_than_player(base, other, *quantity)
            }
            Self::ControlsFewestTied { filter } => format!(
                "a player who controls the fewest {}",
                pluralize_count_terminal_word(&filter.description())
            ),
            Self::OpponentOf(base) => format!("an opponent of {}", base.description()),
            Self::PlayerToLeftOf(base) => match base.as_ref() {
                Self::IteratedPlayer => "the player to their left".to_string(),
                base => format!("the player to the left of {}", base.description()),
            },
            Self::MaxSpeed {
                base,
                has_max_speed,
            } => {
                let verb = if *has_max_speed {
                    "has max speed"
                } else {
                    "doesn't have max speed"
                };
                format!("{} who {verb}", base.description())
            }
            Self::ChosenPlayer if chosen_player_reads_as_that_player() => "that player".to_string(),
            Self::ChosenPlayer => "the chosen player".to_string(),
            Self::TaggedPlayer(tag) if tag.as_str() == "enchanted" => enchanted_player_phrase(),
            Self::TaggedPlayer(_) => "that player".to_string(),
            Self::IteratedPlayer => "that player".to_string(),
            Self::TargetPlayerOrControllerOfTarget => {
                "that player or that object's controller".to_string()
            }
            Self::TargetPlayerOrRelatedPlayerOfTarget(relation) => {
                format!("that player or that object's {}", relation.noun())
            }
            Self::Target(inner) => format!("target {}", inner.description()),
            Self::AliasedTarget(_) => "that player".to_string(),
            Self::Excluding { .. } if self.is_opponents_attacking_event_defender() => {
                "an opponent attacking that player".into()
            }
            Self::Excluding { base, excluded } => {
                format!(
                    "{} other than {}",
                    base.description(),
                    excluded.description()
                )
            }
            Self::ControllerOf(ObjectRef::Tagged(_) | ObjectRef::Target) => {
                "its controller".to_string()
            }
            Self::OwnerOf(ObjectRef::Tagged(_) | ObjectRef::Target) => "its owner".to_string(),
            Self::ControllerOf(_) => "that object's controller".to_string(),
            Self::OwnerOf(_) => "that object's owner".to_string(),
            Self::AliasedOwnerOf(_) | Self::AliasedControllerOf(_) => "that player".to_string(),
        }
    }
}

/// A numeric comparison for filtering.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
#[derive(Hash)]
pub enum Comparison {
    Equal(i32),
    OneOf(Vec<i32>),
    NotEqual(i32),
    LessThan(i32),
    LessThanOrEqual(i32),
    GreaterThan(i32),
    GreaterThanOrEqual(i32),
    EqualExpr(Box<Value>),
    NotEqualExpr(Box<Value>),
    LessThanExpr(Box<Value>),
    LessThanOrEqualExpr(Box<Value>),
    GreaterThanExpr(Box<Value>),
    GreaterThanOrEqualExpr(Box<Value>),
}

impl Comparison {
    /// Replace every candidate-relative counter operand
    /// ([`Value::CountersOnFilterCandidate`]) with the candidate's actual
    /// count, so the comparison can be evaluated for that candidate.
    pub fn bind_filter_candidate_counters(
        &self,
        counters: &std::collections::BTreeMap<CounterType, u32>,
    ) -> Self {
        fn bind(value: &Value, counters: &std::collections::BTreeMap<CounterType, u32>) -> Value {
            match value {
                Value::CountersOnFilterCandidate(Some(counter_type)) => {
                    Value::Fixed(counters.get(counter_type).copied().unwrap_or(0) as i32)
                }
                Value::CountersOnFilterCandidate(None) => {
                    Value::Fixed(counters.values().copied().sum::<u32>() as i32)
                }
                Value::SurfaceHinted { value, hints } => Value::SurfaceHinted {
                    value: Box::new(bind(value, counters)),
                    hints: hints.clone(),
                },
                Value::Add(left, right) => Value::Add(
                    Box::new(bind(left, counters)),
                    Box::new(bind(right, counters)),
                ),
                other => other.clone(),
            }
        }
        let rebind = |value: &Value| Box::new(bind(value, counters));
        match self {
            Self::EqualExpr(value) => Self::EqualExpr(rebind(value)),
            Self::NotEqualExpr(value) => Self::NotEqualExpr(rebind(value)),
            Self::LessThanExpr(value) => Self::LessThanExpr(rebind(value)),
            Self::LessThanOrEqualExpr(value) => Self::LessThanOrEqualExpr(rebind(value)),
            Self::GreaterThanExpr(value) => Self::GreaterThanExpr(rebind(value)),
            Self::GreaterThanOrEqualExpr(value) => Self::GreaterThanOrEqualExpr(rebind(value)),
            other => other.clone(),
        }
    }

    /// Whether the right-hand operand counts objects relative to the
    /// candidate being filtered ([`ObjectRef::FilterCandidate`]).
    pub fn references_filter_candidate(&self) -> bool {
        fn player_is_candidate_relative(player: Option<&PlayerFilter>) -> bool {
            matches!(
                player,
                Some(
                    PlayerFilter::ControllerOf(ObjectRef::FilterCandidate)
                        | PlayerFilter::OwnerOf(ObjectRef::FilterCandidate)
                )
            )
        }
        fn value_is_candidate_relative(value: &Value) -> bool {
            match value {
                Value::SurfaceHinted { value, .. } => value_is_candidate_relative(value),
                Value::Count(filter) | Value::CountScaled(filter, _) => {
                    player_is_candidate_relative(filter.owner.as_ref())
                        || player_is_candidate_relative(filter.controller.as_ref())
                }
                Value::Add(left, right) => {
                    value_is_candidate_relative(left) || value_is_candidate_relative(right)
                }
                Value::CountersOnFilterCandidate(_) => true,
                // "with the greatest power among creatures that player
                // controls": the aggregate's scope follows the candidate.
                Value::GreatestPower(filter)
                | Value::GreatestToughness(filter)
                | Value::GreatestManaValue(filter)
                | Value::LeastPower(filter)
                | Value::LeastToughness(filter)
                | Value::LeastManaValue(filter) => {
                    player_is_candidate_relative(filter.owner.as_ref())
                        || player_is_candidate_relative(filter.controller.as_ref())
                }
                _ => false,
            }
        }
        match self {
            Self::EqualExpr(value)
            | Self::NotEqualExpr(value)
            | Self::LessThanExpr(value)
            | Self::LessThanOrEqualExpr(value)
            | Self::GreaterThanExpr(value)
            | Self::GreaterThanOrEqualExpr(value) => value_is_candidate_relative(value),
            _ => false,
        }
    }

    /// Compare an event quantity without wrapping or equating large values to i32::MAX.
    pub fn satisfies_unsigned(&self, value: u32) -> bool {
        match i32::try_from(value) {
            Ok(value) => self.satisfies(value),
            Err(_) => matches!(
                self,
                Self::NotEqual(_) | Self::GreaterThan(_) | Self::GreaterThanOrEqual(_)
            ),
        }
    }

    pub fn satisfies(&self, value: i32) -> bool {
        match self {
            Self::Equal(n) => value == *n,
            Self::OneOf(values) => values.contains(&value),
            Self::NotEqual(n) => value != *n,
            Self::LessThan(n) => value < *n,
            Self::LessThanOrEqual(n) => value <= *n,
            Self::GreaterThan(n) => value > *n,
            Self::GreaterThanOrEqual(n) => value >= *n,
            Self::EqualExpr(_)
            | Self::NotEqualExpr(_)
            | Self::LessThanExpr(_)
            | Self::LessThanOrEqualExpr(_)
            | Self::GreaterThanExpr(_)
            | Self::GreaterThanOrEqualExpr(_) => false,
        }
    }
}

/// Turn-scoped counter-placement provenance required by an object filter.
///
/// This is intentionally distinct from [`CounterConstraint`]. A permanent can
/// still have a counter that was placed on an earlier turn or by a different
/// player; this constraint asks which player controlled the source of the
/// counter-placement event for this exact object during the current turn.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct CountersPutOnThisTurnConstraint {
    /// `None` matches counters of any type.
    pub counter_type: Option<CounterType>,
    /// The controller recorded on the source of the counter-placement event.
    pub source_controller: PlayerFilter,
    /// Minimum total number placed by matching sources this turn.
    pub minimum: u32,
}

impl CountersPutOnThisTurnConstraint {
    pub fn new(
        counter_type: Option<CounterType>,
        source_controller: PlayerFilter,
        minimum: u32,
    ) -> Self {
        Self {
            counter_type,
            source_controller,
            minimum,
        }
    }
}

/// Lasting per-source counter history of the exact object: "a land that a
/// mire counter was put onto with this artifact but that a mire counter has
/// not been removed from with this artifact" (Cyclopean Tomb). "This
/// artifact" is the current source instance (stable identity), so the history
/// is still readable after that source has left the battlefield.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct CounterSourceHistoryConstraint {
    pub counter_type: CounterType,
    /// The source has put a counter of this kind on the object.
    pub put_by_source: bool,
    /// The source has never removed a counter of this kind from the object.
    pub not_removed_by_source: bool,
    /// Authored noun for the source ("artifact" in "with this artifact");
    /// display only.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub source_noun: Option<String>,
}

/// Oracle spelling retained for a literal card name.
///
/// The normalized value in [`ObjectFilter::name`] or
/// [`ObjectFilter::excluded_name`] remains the semantic source of truth for matching and filter equality. This wrapper is
/// deliberately equality-transparent so capitalization and punctuation never
/// affect lowering, deduplication, or runtime behavior.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Default, TagKeyWalk)]
pub struct LiteralNameSurface(Option<String>);

pub type ExcludedNameSurface = LiteralNameSurface;

impl LiteralNameSurface {
    pub fn new(surface: impl Into<String>) -> Self {
        Self(Some(surface.into()))
    }

    pub fn as_deref(&self) -> Option<&str> {
        self.0.as_deref()
    }
}

// Presentation-only metadata is ignored by PartialEq.
impl std::hash::Hash for LiteralNameSurface {
    fn hash<H: std::hash::Hasher>(&self, _: &mut H) {}
}

impl PartialEq for LiteralNameSurface {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

/// One of the three sectors a space sculptor divides the battlefield into
/// (CR 702.158).
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SectorName {
    Alpha,
    Beta,
    Gamma,
}

impl SectorName {
    pub const ALL: [Self; 3] = [Self::Alpha, Self::Beta, Self::Gamma];

    /// The sector's name word ("alpha"), also the named option recorded
    /// when a player chooses a sector.
    pub fn word(self) -> &'static str {
        match self {
            Self::Alpha => "alpha",
            Self::Beta => "beta",
            Self::Gamma => "gamma",
        }
    }

    pub fn from_word(word: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|sector| sector.word().eq_ignore_ascii_case(word.trim()))
    }
}

/// A space-sculptor sector requirement on a permanent's current sector
/// designation (CR 702.158b).
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SectorPredicate {
    /// "creatures in the alpha sector": assigned to this sector.
    In(SectorName),
    /// Not assigned to this sector (including unassigned permanents).
    NotIn(SectorName),
    /// "in the sector of your choice": assigned to the sector most recently
    /// chosen for the filter's source (its recorded named option).
    ChosenBySource,
}

impl SectorPredicate {
    pub fn description(self) -> String {
        match self {
            Self::In(sector) => format!("in the {} sector", sector.word()),
            Self::NotIn(sector) => format!("not in the {} sector", sector.word()),
            Self::ChosenBySource => {
                CHOSEN_SECTOR_OF_YOUR_CHOICE.with(|flag| {
                    if flag.get() != NO_SECTOR_CHOICE {
                        flag.set(SECTOR_CHOICE_READ);
                    }
                });
                chosen_sector_phrase().to_string()
            }
        }
    }
}

/// How [`SectorPredicate::ChosenBySource`] currently reads (see
/// [`with_chosen_sector_of_your_choice`]), without recording a read.
pub fn chosen_sector_phrase() -> &'static str {
    if CHOSEN_SECTOR_OF_YOUR_CHOICE.with(|flag| flag.get() != NO_SECTOR_CHOICE) {
        "in the sector of your choice"
    } else {
        "in the chosen sector"
    }
}

thread_local! {
    static CHOSEN_SECTOR_OF_YOUR_CHOICE: std::cell::Cell<u8> =
        const { std::cell::Cell::new(NO_SECTOR_CHOICE) };
}

const NO_SECTOR_CHOICE: u8 = 0;
const SECTOR_CHOICE_OPEN: u8 = 1;
const SECTOR_CHOICE_READ: u8 = 2;

/// Run `render` with the source's chosen sector read as the choice the
/// instruction itself makes ("each creature in the sector of your choice",
/// Space Beleren), returning whether any description read it.
pub fn with_chosen_sector_of_your_choice<R>(render: impl FnOnce() -> R) -> (R, bool) {
    struct Restore(u8);
    impl Drop for Restore {
        fn drop(&mut self) {
            CHOSEN_SECTOR_OF_YOUR_CHOICE.with(|flag| flag.set(self.0));
        }
    }
    let _restore =
        Restore(CHOSEN_SECTOR_OF_YOUR_CHOICE.with(|flag| flag.replace(SECTOR_CHOICE_OPEN)));
    let rendered = render();
    let read = CHOSEN_SECTOR_OF_YOUR_CHOICE.with(|flag| flag.get()) == SECTOR_CHOICE_READ;
    (rendered, read)
}

thread_local! {
    static CONTINUOUS_CONTROL_BY_CHOOSER: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };
}

fn with_render_flag<R>(
    key: &'static std::thread::LocalKey<std::cell::Cell<bool>>,
    render: impl FnOnce() -> R,
) -> R {
    struct Restore(&'static std::thread::LocalKey<std::cell::Cell<bool>>, bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            self.0.with(|flag| flag.set(self.1));
        }
    }
    let _restore = Restore(key, key.with(|flag| flag.replace(true)));
    render()
}

/// Run `render` with the chosen object's continuous-control history read
/// from its chooser, who controls it ("a creature of their choice that they
/// controlled since the beginning of the turn", Keldon Twilight).
pub fn with_continuous_control_by_chooser<R>(render: impl FnOnce() -> R) -> R {
    with_render_flag(&CONTINUOUS_CONTROL_BY_CHOOSER, render)
}

/// Names retained on exact objects of an actual completed named operation.
#[cfg_attr(feature="serde",derive(serde::Serialize,serde::Deserialize))]
#[derive(Debug,Clone,PartialEq,TagKeyWalk, Hash)]
pub struct NamedActionObjectNameCondition {
    pub label:String,
    pub player:PlayerFilter,
    pub this_turn:bool,
}

/// A pure positional library predicate. It neither inspects nor reveals cards.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct LibraryBoundary {
    pub from_top: bool,
    /// Box the recursive Value -> Count(ObjectFilter) -> LibraryBoundary path.
    /// Serde and tag traversal retain the same logical count operand.
    pub count: Box<Value>,
}

/// A named operation's proposed subject set, qualified before replacement.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct NamedActionObjectRequirement { pub minimum: u32, pub filter: Box<ObjectFilter> }

/// Exiled members related to one or more exact battlefield hosts.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct RelatedExileAnchor {
    pub relationship: String,
    pub host: Box<crate::ChooseSpec>,
}
/// A host's named exiled-card collection, independently qualified and counted.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct RelatedExileMembers {
    pub relationship: String,
    pub filter: Box<ObjectFilter>,
    pub count: Comparison,
}

/// Filter for selecting objects (permanents, spells, cards).
///
/// A shared handle to [`ObjectFilterFields`]. The field record is several
/// kilobytes, and filters sit inside conditions, values, restrictions and
/// effects that are moved and cloned constantly; keeping the record behind
/// one pointer makes every such container small and every clone a reference
/// count. Reads go through `Deref`; a write through `DerefMut` copies the
/// record first when it is shared, so handles never observe each other's
/// edits. Serialized form is exactly that of the field record.
#[derive(Debug, Default)]
struct CachedLayeredFallback(std::sync::OnceLock<bool>);

impl Clone for CachedLayeredFallback {
    fn clone(&self) -> Self {
        Self(std::sync::OnceLock::new())
    }
}

impl PartialEq for CachedLayeredFallback {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

impl Eq for CachedLayeredFallback {}

impl std::hash::Hash for CachedLayeredFallback {
    fn hash<H: std::hash::Hasher>(&self, _state: &mut H) {}
}

impl crate::tag::TagKeyWalk for CachedLayeredFallback {
    fn for_each_tag_key(&self, _f: &mut dyn FnMut(&crate::tag::TagKey)) {}
    fn map_tag_keys(&mut self, _f: &mut dyn FnMut(&mut crate::tag::TagKey)) {}
}

#[derive(Clone, PartialEq, Default, TagKeyWalk, Hash)]
struct ObjectFilterRecord {
    fields: ObjectFilterFields,
    layered_fallback: CachedLayeredFallback,
}

#[derive(Clone, PartialEq, Default, TagKeyWalk, Hash)]
pub struct ObjectFilter(std::sync::Arc<ObjectFilterRecord>);

impl ObjectFilter {
    #[inline]
    pub fn layered_clone_fallback_cached(
        &self,
        compute: impl FnOnce(&ObjectFilterFields) -> bool,
    ) -> bool {
        *self
            .0
            .layered_fallback
            .0
            .get_or_init(|| compute(&self.0.fields))
    }
}

impl std::ops::Deref for ObjectFilter {
    type Target = ObjectFilterFields;

    fn deref(&self) -> &Self::Target {
        &self.0.fields
    }
}

impl std::ops::DerefMut for ObjectFilter {
    fn deref_mut(&mut self) -> &mut Self::Target {
        let rec = std::sync::Arc::make_mut(&mut self.0);
        let _ = rec.layered_fallback.0.take();
        &mut rec.fields
    }
}

impl From<ObjectFilterFields> for ObjectFilter {
    fn from(fields: ObjectFilterFields) -> Self {
        Self(std::sync::Arc::new(ObjectFilterRecord {
            fields,
            layered_fallback: CachedLayeredFallback::default(),
        }))
    }
}

impl From<ObjectFilter> for ObjectFilterFields {
    fn from(filter: ObjectFilter) -> Self {
        std::sync::Arc::unwrap_or_clone(filter.0).fields
    }
}

impl From<&ObjectFilter> for ObjectFilterFields {
    fn from(filter: &ObjectFilter) -> Self {
        filter.0.fields.clone()
    }
}

#[cfg(feature = "serde")]
impl serde::Serialize for ObjectFilter {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.fields.serialize(serializer)
    }
}

#[cfg(feature = "serde")]
impl<'de> serde::Deserialize<'de> for ObjectFilter {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        ObjectFilterFields::deserialize(deserializer).map(Self::from)
    }
}

/// "it would destroy a land you control": an action a stack object's
/// resolution would perform, and the objects it would perform it on.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct WouldActOn {
    pub action: PriorEffectAction,
    pub object: Box<ObjectFilter>,
    /// The player who must perform the action ("cause you to sacrifice a
    /// land"); `None` when any performer counts.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub actor: Option<PlayerFilter>,
}

impl WouldActOn {
    pub fn new(action: PriorEffectAction, object: ObjectFilter) -> Self {
        Self { action, object: Box::new(object), actor: None }
    }

    pub fn with_actor(mut self, actor: PlayerFilter) -> Self {
        self.actor = Some(actor);
        self
    }

    /// "destroy a land you control", "return a creature you control to its
    /// owner's hand", "cause you to sacrifice a land"
    pub fn description(&self) -> String {
        let destination = match self.action {
            PriorEffectAction::Returned => " to its owner's hand",
            _ => "",
        };
        let action = format!(
            "{} {}{destination}",
            self.action.base_verb(),
            ensure_indefinite_article(self.object.description())
        );
        match &self.actor {
            None => action,
            Some(PlayerFilter::You) => format!("cause you to {action}"),
            Some(actor) => format!(
                "cause {} to {action}",
                ensure_indefinite_article(describe_player_filter(actor))
            ),
        }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, TagKeyWalk)]
pub enum CastZoneOwner {
    You,
    Caster,
    ObjectOwner,
}

impl CastZoneOwner {
    pub fn matches(self, holder: PlayerId, you: Option<PlayerId>, caster: Option<PlayerId>, owner: PlayerId) -> bool {
        match self {
            Self::You => Some(holder) == you,
            Self::Caster => Some(holder) == caster,
            Self::ObjectOwner => holder == owner,
        }
    }
}

/// The fields of an [`ObjectFilter`].
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, PartialEq, Default, TagKeyWalk, Hash)]
pub struct ObjectFilterFields {
    pub zone: Option<Zone>,
    /// Members of a persistent group owned by the referenced object.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub group_member_of: Option<Box<ChooseSpec>>,
    /// Actors in the same persistent association as the referenced object.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub same_group_as: Option<Box<ChooseSpec>>,
    /// Match a saved reference only while that exact object still exists,
    /// using its current characteristics rather than its saved snapshot.
    #[cfg_attr(feature = "serde", serde(default))]
    pub match_current_state: bool,
    /// A card-quality predicate reads the face underneath a face-down overlay.
    /// Revealing a permanent does not itself turn that permanent face up.
    #[cfg_attr(feature = "serde", serde(default))]
    pub use_face_up_characteristics: bool,
    /// Require the current permanent to have the renowned designation.
    #[cfg_attr(feature = "serde", serde(default))]
    pub renowned: bool,
    /// Require each named custom status on the exact permanent incarnation.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Vec::is_empty"))]
    pub custom_statuses: Vec<String>,
    /// Current eligibility to contribute a tap to this opaque named payment.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub named_tap_payment: Option<String>,
    /// Candidate spell carries text added from this source card's exact identity.
    #[cfg_attr(feature = "serde", serde(default))]
    pub text_added_from_source: bool,
    /// A copied rule's source-relative origin is frozen before its text is appended.
    #[cfg_attr(feature = "serde", serde(default))]
    pub text_added_from_stable: Option<crate::ids::StableId>,
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Vec::is_empty"))]
    pub excluded_custom_statuses: Vec<String>,
    pub controller: Option<PlayerFilter>,
    pub cast_by: Option<PlayerFilter>,
    /// A stack spell must not have been cast from this zone.
    ///
    /// This is distinct from `zone`: for stack spells, a non-stack `zone`
    /// is the positive "cast from <zone>" constraint, while this field
    /// represents Oracle restrictions such as "a spell that wasn't cast
    /// from its owner's hand."
    pub excluded_cast_origin_zone: Option<Zone>,
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub excluded_cast_zone_owner: Option<CastZoneOwner>,
    /// Whose private zone the spell was cast from. The copy and its zone can
    /// have different owners under CR 112.2a and 707.12.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub cast_origin_zone_owner: Option<PlayerFilter>,
    pub cast_this_turn: bool,
    pub first_spell_cast_each_turn: bool,
    /// "spells that share a color with the spell most recently cast this
    /// turn" (Mana Maze): the candidate shares at least one color with the
    /// last spell cast this turn by any player. Appended with a serde default.
    #[cfg_attr(feature = "serde", serde(default))]
    pub shares_color_with_last_spell_cast_this_turn: bool,
    /// Exact ordinal among spells matching this filter that the caster has
    /// cast this turn. `None` is the ordinary unrestricted set; `Some(2)` is
    /// the reusable surface used by "the second spell you cast each turn".
    pub spell_cast_ordinal_each_turn: Option<u32>,
    /// Minimum ordinal among matching spells cast by the bound caster this turn.
    #[cfg_attr(feature = "serde", serde(default))]
    pub spell_cast_minimum_each_turn: Option<u32>,
    /// A stack spell must have had mana produced by a matching source spent
    /// to cast it. The runtime evaluates this against the source snapshots
    /// recorded on the spell as each mana unit is paid.
    pub mana_from_source_spent_to_cast: Option<Box<ObjectFilter>>,
    pub owner: Option<PlayerFilter>,
    pub single_graveyard: bool,
    pub targets_player: Option<PlayerFilter>,
    pub targets_object: Option<Box<ObjectFilter>>,
    pub targets_any_of: bool,
    pub stack_kind: Option<StackObjectKind>,
    pub target_count: Option<ChoiceCount>,
    pub target_set_same_controller: bool,
    pub target_set_different_controllers: bool,
    /// Each selected target is bound to the player who controlled it when
    /// announced, rather than only to a different-controller set relation.
    #[cfg_attr(feature = "serde", serde(default))]
    pub target_controller_fixed_on_announcement: bool,
    /// "two target creatures ... that share a creature type": every selected
    /// target shares at least one creature type with the others.
    #[cfg_attr(feature = "serde", serde(default))]
    pub target_set_shared_creature_type: bool,
    /// "any number of target creatures with equal toughness" (V.A.T.S.):
    /// every selected target has the same value of this characteristic.
    #[cfg_attr(feature = "serde", serde(default))]
    pub target_set_equal_metric: Option<crate::effect::ChoiceAggregateMetric>,
    /// Constraint on the selected target set rather than on each candidate.
    ///
    /// This is boxed because an aggregate maximum may itself contain a
    /// [`Value`] that references a [`ChooseSpec`], which contains an
    /// `ObjectFilter` in turn.
    pub target_set_aggregate_constraint: Option<Box<ChoiceAggregateConstraint>>,
    pub targets_only_player: Option<PlayerFilter>,
    pub targets_only_object: Option<Box<ObjectFilter>>,
    pub targets_only_any_of: bool,
    pub could_be_targeted_by: Option<TargetabilityConstraint>,
    /// Excludes objects that are the target of an ability on the stack whose
    /// source matches this filter ("that isn't the target of an ability from
    /// another creature named Goblin Artisans").
    #[cfg_attr(feature = "serde", serde(default))]
    pub not_targeted_by_ability_from: Option<Box<ObjectFilter>>,
    /// Requires a spell or ability on the stack whose resolution, judged as
    /// if it resolved right now, would perform an action on a matching object
    /// ("counter target spell if it would destroy a land you control").
    #[cfg_attr(feature = "serde", serde(default, alias = "would_destroy_object"))]
    pub would_act_on: Option<WouldActOn>,
    pub card_types: Vec<CardType>,
    pub all_card_types: Vec<CardType>,
    /// Number of distinct card types on the candidate, independent of its
    /// supertypes and subtypes.
    #[cfg_attr(feature = "serde", serde(default))]
    pub card_type_count: Option<Comparison>,
    /// Number of distinct creature types on the candidate ("creatures with
    /// two or more creature types").
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub creature_type_count: Option<Comparison>,
    pub excluded_card_types: Vec<CardType>,
    pub subtypes: Vec<Subtype>,
    /// CR 715.2a: the Adventure selector denotes the object's alternative
    /// characteristics, not the subtype of the spell being cast.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "std::ops::Not::not"))]
    pub has_adventure: bool,
    /// Every listed subtype must be present. This represents compound
    /// subtype phrases such as "Eldrazi Spawn"; `subtypes` remains the
    /// inclusive-any form used by "Elf or Goblin".
    pub all_subtypes: Vec<Subtype>,
    pub type_or_subtype_union: bool,
    pub union_surface: ObjectFilterUnionSurface,
    pub excluded_subtypes: Vec<Subtype>,
    pub supertypes: Vec<Supertype>,
    pub excluded_supertypes: Vec<Supertype>,
    pub colors: Option<ColorSet>,
    pub required_colors: Option<ColorSet>,
    pub chosen_color: bool,
    /// Candidate shares at least one color with the pregame draft choices
    /// recorded for the indicated named card group.
    pub colors_chosen_while_drafting_named: Option<String>,
    /// Candidate's name is one its filter player ("you") noted while
    /// drafting cards with the indicated name ("a name you noted for cards
    /// named Noble Banneret").
    pub name_noted_while_drafting_named: Option<String>,
    /// Candidate has a creature type recorded in this player’s named draft-note group.
    pub creature_types_noted_while_drafting_named: Option<String>,
    /// Candidate is a card its filter player ("you") exiled with cards of
    /// the indicated name ("a card you exiled with cards named Volatile
    /// Chimera"), recorded across every card of that name.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub exiled_with_cards_named: Option<String>,
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub related_exile_anchor: Option<RelatedExileAnchor>,
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub library_boundary: Option<LibraryBoundary>,
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub related_exile_members: Option<RelatedExileMembers>,
    pub chosen_land_type: bool,
    /// Requires at least one of the five basic land subtypes.  This is not
    /// the same as requiring the Basic supertype: nonbasic dual lands can
    /// have basic land types, while a Basic land need not be constrained by
    /// how its supertypes are printed.
    pub has_basic_land_type: bool,
    pub has_nonbasic_land_type: bool,
    pub chosen_creature_type: bool,
    pub chosen_card_type: bool,
    pub excluded_chosen_creature_type: bool,
    /// Excludes every creature type accumulated by choices made during the
    /// current source's resolution, rather than only its last singular type.
    pub excluded_any_chosen_creature_type: bool,
    pub excluded_colors: ColorSet,
    pub colorless: bool,
    pub multicolored: bool,
    /// "double-faced card" (CR 712.1): the object has a second face.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "std::ops::Not::not"))]
    pub double_faced: bool,
    pub monocolored: bool,
    pub all_colors: Option<bool>,
    pub exactly_two_colors: Option<bool>,
    pub color_count: Option<Comparison>,
    pub historic: bool,
    pub nonhistoric: bool,
    pub modified: bool,
    /// Requires a permanent currently designated as suspected.
    pub suspected: bool,
    /// Requires a transformed permanent: a transforming double-faced
    /// permanent with its back face up (CR 712, "transformed permanent").
    #[cfg_attr(feature = "serde", serde(default))]
    pub transformed: bool,
    /// Requires a permanent currently designated as goaded.
    #[cfg_attr(feature = "serde", serde(default))]
    pub goaded: bool,
    /// "prepared": a permanent with the prepared designation, or a spell cast
    /// from a prepared permanent's prepare spell copy ("Whenever you cast a
    /// prepared spell", Codie, Ravenous Codex).
    #[cfg_attr(feature = "serde", serde(default))]
    pub prepared: bool,
    /// Requires the current Ring-bearer designation (or its captured LKI).
    #[cfg_attr(feature = "serde", serde(default))]
    pub ring_bearer: bool,
    /// Candidate is the target of this named directed link from the filter source.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub linked_from_source: Option<String>,
    /// Requires a current space-sculptor sector designation (CR 702.158b).
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    #[tag_walk(skip)]
    pub sector: Option<SectorPredicate>,
    pub sticker: Option<KeywordActionKind>,
    pub token: bool,
    pub nontoken: bool,
    pub face_down: Option<bool>,
    /// Requires a card currently marked as having been exiled by the foretell
    /// special action. This is distinct from merely being face down in exile.
    pub foretold: bool,
    /// Requires a card currently in exile because warp's delayed trigger
    /// exiled it ("a warped creature card you own in exile", CR 702.185).
    #[cfg_attr(feature = "serde", serde(default))]
    pub warped: bool,
    pub other: bool,
    pub tapped: bool,
    pub untapped: bool,
    pub attacking: bool,
    /// Requires this creature to be its controller's only declared attacker
    /// in the current combat.
    pub attacking_alone: bool,
    /// Requires this creature to be blocking while no other creature is
    /// blocking ("blocking alone", CR 506.5).
    #[cfg_attr(feature = "serde", serde(default))]
    pub blocking_alone: bool,
    pub attacked_this_turn: bool,
    /// "that attacked you this turn" (Jabari's Influence): the creature was
    /// declared as an attacker this turn attacking a player matching this
    /// filter (CR 508.1b). Attacking a planeswalker or battle doesn't count.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub attacked_player_this_turn: Option<PlayerFilter>,
    /// Requires an object that was the source of an activated ability this
    /// turn. For planeswalkers, Oracle conventionally phrases this as a
    /// planeswalker "that was activated this turn."
    pub ability_activated_this_turn: bool,
    /// Requires a creature that was declared as a blocker during this turn.
    pub blocked_this_turn: bool,
    /// Passive combat history: this exact attacker became blocked this turn.
    #[cfg_attr(feature = "serde", serde(default))]
    pub was_blocked_this_turn: bool,
    pub didnt_attack_this_turn: bool,
    /// Requires a creature that attacked during its controller's most recent
    /// turn ("creatures that attacked during their controller's last turn",
    /// Halls of Mist).
    #[cfg_attr(feature = "serde", serde(default))]
    pub attacked_during_controllers_last_turn: bool,
    /// Requires a creature that is legally able to attack. This is used with
    /// turn history for instructions that affect creatures that did not
    /// attack, except for creatures that couldn't attack.
    pub could_have_attacked_this_turn: bool,
    pub attacking_player_or_planeswalker_controlled_by: Option<PlayerFilter>,
    /// When set with `attacking_player_or_planeswalker_controlled_by`, require
    /// the attack target itself to be that player rather than a planeswalker
    /// they control.
    pub attacking_player_only: bool,
    /// Requires a Battle whose current designated protector matches this
    /// player. This is distinct from controller/owner: Sieges are normally
    /// controlled by the player who cast them and protected by an opponent.
    pub protected_by: Option<PlayerFilter>,
    /// The battlefield object this object is attached to must match this
    /// filter. Unlike a tagged-object relation, this is an intrinsic selector
    /// and is valid without a prior effect establishing a tag.
    pub attached_to_object: Option<Box<ObjectFilter>>,
    pub attached_to_player: Option<PlayerFilter>,
    /// At least one attachment on this object must match the inner filter
    /// ("a creature with a legendary Equipment attached to it").
    pub with_attached_object: Option<Box<ObjectFilter>>,
    /// No attachment on this object may match the inner filter. This is the
    /// executable complement of `with_attached_object` for selectors such as
    /// "creatures that aren't enchanted."
    pub without_attached_object: Option<Box<ObjectFilter>>,
    /// The candidate is an Aura that could legally enchant a battlefield
    /// object matching the inner filter ("an Aura card that could enchant
    /// that creature").
    #[cfg_attr(feature = "serde", serde(default))]
    pub could_enchant_object: Option<Box<ObjectFilter>>,
    /// The object's controller must control a battlefield permanent matching
    /// the inner filter ("creature whose controller controls an Island").
    #[cfg_attr(feature = "serde", serde(default))]
    pub controller_controls: Option<Box<ObjectFilter>>,
    pub nonattacking: bool,
    pub enlist_eligible: bool,
    pub blocking: bool,
    pub nonblocking: bool,
    pub blocked: bool,
    pub blocked_by: Option<ObjectRef>,
    pub blocked_by_source: bool,
    /// The candidate blocked this ability's source during the current turn.
    /// Directional history, distinct from being blocked by the source.
    #[cfg_attr(feature = "serde", serde(default))]
    pub blocked_source_this_turn: bool,
    /// The current source crewed this Vehicle this turn ("a Vehicle crewed
    /// by this creature this turn"). Read from the turn's crew history.
    #[cfg_attr(feature = "serde", serde(default))]
    pub crewed_by_source_this_turn: bool,
    /// The candidate was tapped this turn to pay a cost of one of the current
    /// source's abilities ("Merfolk tapped this turn to pay for its
    /// abilities", Vodalian War Machine). Read from the turn's tap history.
    #[cfg_attr(feature = "serde", serde(default))]
    pub tapped_to_pay_for_source_abilities_this_turn: bool,
    /// "that hasn't been phased out with this Attraction" (Ferris Wheel):
    /// the candidate never phased out because of the current source.
    #[cfg_attr(feature = "serde", serde(default))]
    pub not_phased_out_with_source: bool,
    /// This creature either blocked an object matching the nested filter or
    /// was blocked by one this turn. Runtime matching uses the declaration
    /// event's object snapshots so the other creature can be checked using
    /// last known information after it leaves the battlefield.
    pub blocked_or_was_blocked_by_this_turn: Option<Box<ObjectFilter>>,
    pub unblocked: bool,
    /// Requires the candidate to be one of the object targets in the current
    /// resolution context. This is an identity relation, not merely the
    /// Oracle-facing `target` determiner used by a choice specification.
    pub is_target_object: bool,
    pub in_combat_with_source: bool,
    /// Requires an attacking creature whose attack target (player,
    /// planeswalker, or battle) is the same one the current source is
    /// attacking ("another target creature attacking the same player or
    /// planeswalker", Kitesail Skirmisher).
    #[cfg_attr(feature = "serde", serde(default))]
    pub attacking_same_defender_as_source: bool,
    /// Requires an object the current source Aura could legally enchant
    /// (CR 303.4: its enchant ability and protection), wherever that Aura
    /// currently is ("a creature at random this Aura can enchant",
    /// Infectious Rage).
    #[cfg_attr(feature = "serde", serde(default))]
    pub could_be_enchanted_by_source: bool,
    /// Requires the candidate creature to be in the current combat with the
    /// referenced creature: either it blocks that creature or that creature
    /// blocks it. This is distinct from `in_combat_with_source` because some
    /// spells select a creature and then affect the creatures fighting it.
    pub in_combat_with: Option<ObjectRef>,
    pub entered_since_your_last_turn_ended: bool,
    /// `Some(true)` requires a permanent its controller has controlled
    /// continuously since the beginning of the turn; `Some(false)` requires
    /// one they haven't. This is the summoning-sickness notion of CR 302.6
    /// ("non-Wall creature the active player has controlled continuously
    /// since the beginning of the turn").
    #[cfg_attr(feature = "serde", serde(default))]
    pub controlled_continuously_since_turn_began: Option<bool>,
    /// Requires an object that has not entered the battlefield during the
    /// current turn.
    pub didnt_enter_battlefield_this_turn: bool,
    pub entered_battlefield_this_turn: bool,
    pub entered_battlefield_controller: Option<PlayerFilter>,
    /// The permanent was turned face up during the current turn (CR 708.8),
    /// read from the turn's history, not from its current face state.
    #[cfg_attr(feature = "serde", serde(default))]
    pub turned_face_up_this_turn: bool,
    /// The object was put onto the battlefield by an effect of the current
    /// source object (for example, "the creature put onto the battlefield
    /// with this enchantment").
    pub put_onto_battlefield_with_source: bool,
    /// Oracle-facing source noun for the relation above. Runtime identity is
    /// carried by the relation and the game-state link, not this surface hint.
    pub put_onto_battlefield_with_source_surface: Option<SourceReferenceSurface>,
    /// The object was assimilated by an effect of the current source object
    /// ("the Borg assimilated with this Saga", The Best of Both Worlds): the
    /// source's lasting control change still applies to this exact object,
    /// or (for an assimilated card) the source put it onto the battlefield.
    #[cfg_attr(feature = "serde", serde(default))]
    pub assimilated_with_source: bool,
    /// Authored source noun used by `assimilated_with_source`, for example
    /// "this Saga". Display only.
    #[cfg_attr(feature = "serde", serde(default))]
    pub assimilated_with_source_surface: Option<SourceReferenceSurface>,
    /// This object is a token created by the resolving ability's source
    /// instance. Creation provenance is tracked by stable source and token
    /// identities so a source-leaves trigger can still match correctly.
    pub created_with_source: bool,
    /// Authored source noun used by `created_with_source`, for example
    /// "this enchantment".
    pub created_with_source_surface: Option<SourceReferenceSurface>,
    pub entered_graveyard_this_turn: bool,
    pub entered_graveyard_from_battlefield_this_turn: bool,
    /// The object moved from a library to a graveyard during the current turn.
    /// This is stable-identity history, not merely a present-zone qualifier.
    pub entered_graveyard_from_library_this_turn: bool,
    /// This graveyard incarnation was put there this turn from anywhere other
    /// than the battlefield ("cards in your graveyard that were put there
    /// from anywhere other than the battlefield this turn", Banon). Appended.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "std::ops::Not::not"))]
    pub entered_graveyard_not_from_battlefield_this_turn: bool,
    /// This graveyard incarnation was not put there during the current
    /// combat phase ("that wasn't put there this combat", Storrev, Devkarin
    /// Lich). Appended.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "std::ops::Not::not"))]
    pub not_put_into_graveyard_this_combat: bool,
    /// This exact graveyard incarnation resulted from a mill instruction this turn.
    pub milled_into_graveyard_this_turn: bool,
    pub surveilled_this_turn: bool,
    /// The object fought this turn ("a creature that fought this turn",
    /// Boxing Ring). Stable-identity history of fight keyword actions.
    pub fought_this_turn: bool,
    /// The object is an attacking creature whose attack target is a battle
    /// ("if it's attacking a battle", Rampaging Geoderm).
    pub attacking_battle: bool,
    /// The object is an attacking creature whose attack target is a
    /// planeswalker ("Whenever this creature attacks a planeswalker").
    #[cfg_attr(feature = "serde", serde(default))]
    pub attacking_planeswalker: bool,
    /// Requires this exact object to have received matching counters this turn
    /// from a source controlled by the matching player.
    pub counters_put_on_this_turn: Option<CountersPutOnThisTurnConstraint>,
    /// Lasting per-source counter history of this exact object ("a land
    /// that a mire counter was put onto with this artifact but ...").
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub counter_source_history: Option<CounterSourceHistoryConstraint>,
    pub discarded_or_cycled_this_turn_by: Option<PlayerFilter>,
    pub was_dealt_damage_this_turn: bool,
    /// Active voice: the object itself DEALT damage this turn
    /// ("target creature that dealt damage this turn").
    pub dealt_damage_this_turn: bool,
    pub dealt_damage_by_source_this_turn: Option<crate::DamagedBySource>,
    /// The current source object has dealt positive damage to this exact
    /// object at any earlier point in the game.
    pub was_dealt_damage_by_source_this_game: bool,
    pub dealt_damage_to_player_this_turn: Option<PlayerFilter>,
    /// Restrict that history relation to combat damage from this exact object.
    #[cfg_attr(feature = "serde", serde(default))]
    pub dealt_damage_to_player_this_turn_combat_only: bool,
    pub drawn_this_turn: bool,
    pub power: Option<Comparison>,
    pub power_parity: Option<ParityRequirement>,
    pub power_reference: PtReference,
    pub power_relative_to_source: Option<SourcePowerRelation>,
    pub power_greater_than_base_power: bool,
    /// Compare this object's effective and base power in the same live/LKI frame.
    #[cfg_attr(feature = "serde", serde(default))]
    pub power_comparison_to_base: Option<crate::ValueComparisonOperator>,
    pub power_toughness_relation: Option<PowerToughnessRelation>,
    pub toughness: Option<Comparison>,
    pub toughness_reference: PtReference,
    pub total_power_toughness: Option<Comparison>,
    pub mana_value: Option<Comparison>,
    pub mana_value_parity: Option<ParityRequirement>,
    pub mana_value_eq_counters_on_source: Option<CounterType>,
    /// Requires the candidate's printed mana cost to equal this exact cost.
    /// This is intentionally distinct from mana value: `{1}` must not match
    /// `{W}`, even though both have mana value 1.
    pub exact_mana_cost: Option<ManaCost>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub mana_cost_payable_with: Option<crate::mana::ManaPaymentBudget>,
    pub has_mana_cost: bool,
    /// Requires at least one printed mana-cost pip that can be paid with life
    /// (a Phyrexian mana symbol). Oracle represents this family as `{H}` in
    /// characteristic filters even though actual card costs use `{W/P}`, etc.
    pub has_phyrexian_mana_symbol: bool,
    /// Requires an object with a mana ability capable of producing at least
    /// one of these symbols. This is a capability predicate, not a mana-cost
    /// or color-characteristic constraint.
    pub could_produce_mana: Vec<ManaSymbol>,
    pub has_tap_activated_ability: bool,
    /// Requires an object with at least one activated ability that isn't a
    /// mana ability ("a land with an activated ability that isn't a mana
    /// ability").
    #[cfg_attr(feature = "serde", serde(default))]
    pub has_non_mana_activated_ability: bool,
    pub no_abilities: bool,
    pub no_x_in_cost: bool,
    pub has_x_in_cost: bool,
    pub with_counter: Option<CounterConstraint>,
    pub without_counter: Option<CounterConstraint>,
    pub total_counters_parity: Option<ParityRequirement>,
    pub name: Option<String>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub name_surface: LiteralNameSurface,
    pub excluded_name: Option<String>,
    pub excluded_name_surface: ExcludedNameSurface,
    /// The candidate's current name must belong to an oracle identity whose
    /// earliest eligible paper printing was in this expansion.
    pub name_originally_printed_in_set: Option<String>,
    /// The candidate has no name ("creatures that don't have a name",
    /// Pompous Gadabout): a face-down object (CR 708.2a).
    #[cfg_attr(feature = "serde", serde(default))]
    pub nameless: bool,
    pub distinct_names: bool,
    /// Selection-set constraint: chosen objects must have pairwise distinct
    /// mana values. This does not change whether an individual object matches.
    pub distinct_mana_values: bool,
    pub distinct_powers: bool,
    pub distinct_creature_types: bool,
    /// Selection-set constraint: all chosen objects must share at least one
    /// land type ("two basic land cards that share a land type", Myriad
    /// Landscape). This does not change whether an individual object matches.
    #[cfg_attr(feature = "serde", serde(default))]
    pub shares_land_type: bool,
    /// Selection-set constraint: chosen cards must be assignable to distinct
    /// card-type slots. A multitype card may satisfy any one of its types, but
    /// the same type cannot be assigned to two chosen cards.
    pub one_per_card_type: bool,
    pub alternative_cast: Option<AlternativeCastKind>,
    pub static_abilities: Vec<StaticAbilityId>,
    pub excluded_static_abilities: Vec<StaticAbilityId>,
    /// Literal presence/absence of the cumulative-upkeep keyword mechanic.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub has_cumulative_upkeep: Option<bool>,
    /// Candidate was an affected object in this turn's named operation,
    /// performed by an exact source or captured object reference.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub named_action_recipient_this_turn: Option<Box<(String,ChooseSpec)>>,
    pub ability_markers: Vec<String>,
    pub excluded_ability_markers: Vec<String>,
    pub no_shared_creature_types_with: Vec<ObjectFilter>,
    pub characteristic_relations: Vec<ObjectCharacteristicRelation>,
    pub shares_creature_type_with_source: bool,
    pub is_commander: bool,
    pub noncommander: bool,
    pub tagged_constraints: Vec<TaggedObjectConstraint>,
    pub specific: Option<ObjectId>,
    /// One object that never matches. Bound at runtime only, never authored:
    /// a granted cast's cost that can't use the granting permanent ("Scotty
    /// can't be beamed up to cast a spell this way", Scotty, Miracle Worker).
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub excluded_specific: Option<ObjectId>,
    pub any_of: Vec<ObjectFilter>,
    pub source: bool,
    pub source_surface: Option<SourceReferenceSurface>,
    /// Selection-set constraint: all chosen objects share at least one name.
    /// This never changes whether an individual object matches the filter.
    #[cfg_attr(feature = "serde", serde(default))]
    pub shares_name: bool,
    /// Selection-set constraint: the intersection of the chosen objects' colors
    /// must contain a color. Colorless objects do not share a color.
    #[cfg_attr(feature = "serde", serde(default))]
    pub shares_color: bool,
    /// Requires at least one activated ability, mana abilities included
    /// ("four or more nonlands with activated abilities", CR 602.1).
    #[cfg_attr(feature = "serde", serde(default))]
    pub has_activated_ability: bool,
    /// Requires at least this many activated abilities, mana abilities
    /// included ("Activate only if this creature has another activated
    /// ability", Tazri, Stalwart Survivor: this one and one more).
    #[cfg_attr(feature = "serde", serde(default))]
    pub min_activated_abilities: Option<u32>,
    /// Selection-set constraint: all chosen objects share at least one card
    /// type ("two that share a card type"). Never changes whether an
    /// individual object matches.
    #[cfg_attr(feature = "serde", serde(default))]
    pub shares_card_type: bool,
    /// Exact latest successfully drawn incarnation for a matching player this
    /// turn. Never falls back when that card leaves its current zone.
    #[cfg_attr(feature = "serde", serde(default))]
    pub last_drawn_this_turn: Option<PlayerFilter>,
    /// Count printed pips containing this color; hybrid pips count once,
    /// independently of the color or amount of mana actually paid.
    #[cfg_attr(feature = "serde", serde(default))]
    pub mana_symbol_count: Option<(Color, ChoiceCount)>,
    /// Count printed pips containing any colored mana symbol ("three or more
    /// colored mana symbols in its mana cost"); a hybrid or Phyrexian pip is
    /// one symbol, and a colorless or generic pip is none.
    #[cfg_attr(feature = "serde", serde(default))]
    pub colored_mana_symbol_count: Option<ChoiceCount>,
    /// The object is a card: not a token and not a copy of a card or spell
    /// ("Whenever a player casts a card", CR 108.2 / CR 707.12).
    #[cfg_attr(feature = "serde", serde(default))]
    pub physical_card: bool,
    /// A stack spell that wasn't cast: a copy, or a card put onto the stack
    /// without being cast ("copy target spell you control that wasn't cast",
    /// Errant, Street Artist; CR 601.1, 707.10).
    #[cfg_attr(feature = "serde", serde(default))]
    pub not_cast: bool,
    /// Match a producer's exact destination incarnation in its
    /// original public zone. An unspecified zone searches public zones;
    /// an explicit zone remains an additional constraint.
    #[cfg_attr(feature = "serde", serde(default))]
    pub match_captured_public_destination: bool,
    /// CR 601.3e: a card matches when it, or any face it could be cast as
    /// (a split half, an Adventure, a modal DFC's back face), matches. Used
    /// for "cast an instant or sorcery spell ... from a graveyard" choices.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "std::ops::Not::not"))]
    pub castable_face_match: bool,
    /// Internal action eligibility: the current object must not be subject
    /// to any of these source-owned rule modifications.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Vec::is_empty"))]
    pub excluded_rules: Vec<crate::value_model::ObjectRule>,
    /// Candidate shares any name with an operation object's immutable receipt.
    #[cfg_attr(feature="serde",serde(default,skip_serializing_if="Option::is_none"))]
    pub shares_name_with_named_action_objects:Option<NamedActionObjectNameCondition>,
    /// The candidate has a name noted for an exact referenced object incarnation.
    #[cfg_attr(feature="serde",serde(default,skip_serializing_if="Option::is_none"))]
    pub name_noted_for:Option<Box<ChooseSpec>>,
    /// Exact linked producer/reader relationship; never source-wide name notes.
    #[cfg_attr(feature="serde",serde(default,skip_serializing_if="Option::is_none"))]
    pub noted_name_pair:Option<crate::LinkedExilePair>,
    /// The audited filter parse that produced this filter (compiler
    /// word-claim audit only); never part of the filter's meaning.
    #[cfg_attr(feature = "serde", serde(skip))]
    #[tag_walk(skip)]
    pub claim_origin: ClaimOrigin,
    /// Exact copy-of-card/spell identity, not merely an uncast stack object.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "std::ops::Not::not"))]
    pub spell_copy: bool,
    /// "a spell for its showcase cost": the candidate's own cast receipt
    /// records this paid cost label, including custom-named alternative
    /// costs (CR 601.2b, 118.9).
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub cast_paid_label: Option<crate::cost_model::OptionalCostRef>,
}

/// Which audited object-filter parse produced a filter, for the compiler's
/// word-claim audit: a card check traces an obligation ("this parse left
/// these words unread") to the filter the card kept by this id rather than
/// by matching debug text. Pure metadata: filters compare equal and hash
/// alike whatever their origin, serde skips it, and `Debug` shows it only
/// inside [`with_claim_origins_in_debug`], so every other debug-text use
/// (identities, digests, the audit's own text comparisons) is unchanged.
#[derive(Clone, Copy, Default)]
pub struct ClaimOrigin(Option<u32>);

impl ClaimOrigin {
    pub const fn new(id: u32) -> Self {
        Self(Some(id))
    }

    pub const fn id(self) -> Option<u32> {
        self.0
    }

    pub const fn is_none(self) -> bool {
        self.0.is_none()
    }
}

impl PartialEq for ClaimOrigin {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

impl Eq for ClaimOrigin {}

impl std::hash::Hash for ClaimOrigin {
    fn hash<H: std::hash::Hasher>(&self, _state: &mut H) {}
}

impl std::fmt::Debug for ClaimOrigin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.0 {
            Some(id) => write!(f, "ClaimOrigin({id})"),
            None => f.write_str("ClaimOrigin(-)"),
        }
    }
}

thread_local! {
    /// Set by [`with_plural_object_noun_agreement`].
    static PLURAL_OBJECT_NOUN_AGREEMENT: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };
    /// Set by [`with_singular_object_noun_agreement`].
    static SINGULAR_OBJECT_NOUN_AGREEMENT: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };
    /// Set by [`with_plural_collection_description`] (`PLURAL_COLLECTION`)
    /// and [`with_moved_collection_description`] (`MOVED_COLLECTION`).
    static PLURAL_COLLECTION_DESCRIPTION: std::cell::Cell<u8> =
        const { std::cell::Cell::new(NO_COLLECTION) };
}

const NO_COLLECTION: u8 = 0;
const PLURAL_COLLECTION: u8 = 1;
const MOVED_COLLECTION: u8 = 2;
const PLURAL_ORIGIN_COLLECTION: u8 = 3;
const PLURAL_NUMBER: u8 = 4;

/// Run `f` with the next top-level `ObjectFilter::description` in the
/// plural: the head noun is plural and its relative clauses agree with it
/// ("creatures you control of that type", "permanents that are one or more
/// colors"). Zones and origins keep their ordinary wording. Callers that
/// need a plural noun phrase read it here instead of pluralizing a singular
/// description afterwards.
pub fn with_plural_number_description<T>(f: impl FnOnce() -> T) -> T {
    with_collection_description(PLURAL_NUMBER, || with_plural_object_noun_agreement(f))
}

/// Run `f` with every top-level `ObjectFilter::description` read as the
/// whole collection of matching objects that a mass zone move takes: the head
/// noun and its relative clauses are plural, graveyards are counted per card,
/// and your own graveyard is the move's origin ("all land cards from your
/// graveyard", "all creature cards in graveyards", "all permanent cards ...
/// that were put there from the battlefield this turn"). Nested descriptions
/// keep their own number.
pub fn with_plural_collection_description<T>(f: impl FnOnce() -> T) -> T {
    with_collection_description(PLURAL_COLLECTION, f)
}

/// [`with_plural_collection_description`] for a collection named as an
/// origin: every graveyard reads "from graveyards" ("can't play land cards
/// from graveyards", Tomik, Distinguished Advokist).
pub fn with_plural_origin_collection_description<T>(f: impl FnOnce() -> T) -> T {
    with_collection_description(PLURAL_ORIGIN_COLLECTION, f)
}

/// Run `f` with every top-level `ObjectFilter::description` read as the
/// members a mass zone move takes one by one: the noun keeps its number, and
/// your own graveyard is the move's origin ("each creature card with mana
/// value X from your graveyard"). Nested descriptions keep their own zones.
pub fn with_moved_collection_description<T>(f: impl FnOnce() -> T) -> T {
    with_collection_description(MOVED_COLLECTION, f)
}

/// Whether the next top-level description names your graveyard as the origin
/// of a mass move (see [`with_moved_collection_description`]), so a card
/// name it carries precedes that origin ("all cards named Demigod of Revenge
/// from your graveyard").
pub fn moves_collection_from_your_graveyard(filter: &ObjectFilter) -> bool {
    !matches!(
        PLURAL_COLLECTION_DESCRIPTION.with(|flag| flag.get()),
        NO_COLLECTION | PLURAL_NUMBER
    )
        && filter.zone == Some(Zone::Graveyard)
        && filter.owner == Some(PlayerFilter::You)
        && !filter.has_owner_before_zone_surface()
}

fn with_collection_description<T>(mode: u8, f: impl FnOnce() -> T) -> T {
    struct Restore(u8);
    impl Drop for Restore {
        fn drop(&mut self) {
            PLURAL_COLLECTION_DESCRIPTION.with(|flag| flag.set(self.0));
        }
    }
    let _restore = Restore(PLURAL_COLLECTION_DESCRIPTION.with(|flag| flag.replace(mode)));
    f()
}

thread_local! {
    /// Set by [`with_folded_target_declaration`].
    static FOLDED_TARGET_DECLARATION: std::cell::RefCell<Option<(String, String)>> =
        const { std::cell::RefCell::new(None) };
}

/// Run `render` with the objects tagged `tag` named by their target
/// declaration (`declaration`, e.g. "target creature"): a lone clause whose
/// target declaration was folded into it names the target in place of its
/// bare tagged reference (Silver Surfer, Galactus's Herald).
pub fn with_folded_target_declaration<T>(
    tag: &str,
    declaration: &str,
    render: impl FnOnce() -> T,
) -> T {
    struct Restore(Option<(String, String)>);
    impl Drop for Restore {
        fn drop(&mut self) {
            let previous = self.0.take();
            FOLDED_TARGET_DECLARATION.with(|cell| *cell.borrow_mut() = previous);
        }
    }
    let _restore = Restore(FOLDED_TARGET_DECLARATION.with(|cell| {
        cell.borrow_mut()
            .replace((tag.to_string(), declaration.to_string()))
    }));
    render()
}

/// The declaration folded for the objects tagged `tag`, if any (see
/// [`with_folded_target_declaration`]).
pub fn folded_target_declaration(tag: &str) -> Option<String> {
    FOLDED_TARGET_DECLARATION.with(|cell| {
        cell.borrow()
            .as_ref()
            .filter(|(folded, _)| folded == tag)
            .map(|(_, declaration)| declaration.clone())
    })
}

/// The folded declaration naming `filter`, when it is exactly the bare
/// reference to the folded tag.
fn folded_target_declaration_for(filter: &ObjectFilter) -> Option<String> {
    let [constraint] = filter.tagged_constraints.as_slice() else {
        return None;
    };
    if constraint.relation != TaggedOpbjectRelation::IsTaggedObject {
        return None;
    }
    let declaration = FOLDED_TARGET_DECLARATION.with(|cell| {
        cell.borrow()
            .as_ref()
            .filter(|(tag, _)| tag == constraint.tag.as_str())
            .map(|(_, declaration)| declaration.clone())
    })?;
    let mut rest = filter.clone();
    rest.tagged_constraints.clear();
    (rest == ObjectFilter::default()).then_some(declaration)
}

thread_local! {
    static IN_COMBAT_TARGET_REFERENCE: std::cell::RefCell<Option<String>> =
        const { std::cell::RefCell::new(None) };
}

/// Run `f` with a combat relation to the instruction's target naming that
/// target as it was declared ("creatures blocking target attacking
/// creature", Feint) rather than as a bare "target creature".
pub fn with_in_combat_target_reference<T>(reference: &str, f: impl FnOnce() -> T) -> T {
    struct Restore(Option<String>);
    impl Drop for Restore {
        fn drop(&mut self) {
            let saved = self.0.take();
            IN_COMBAT_TARGET_REFERENCE.with(|cell| *cell.borrow_mut() = saved);
        }
    }
    let _restore = Restore(
        IN_COMBAT_TARGET_REFERENCE.with(|cell| cell.borrow_mut().replace(reference.to_string())),
    );
    f()
}

/// Run `f` with relative clauses agreeing with a plural object noun the
/// caller renders ("other creatures you control that share a creature type
/// with it", Haunted One), even when the filter itself records no plural
/// noun surface.
pub fn with_plural_object_noun_agreement<T>(f: impl FnOnce() -> T) -> T {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            PLURAL_OBJECT_NOUN_AGREEMENT.with(|flag| flag.set(self.0));
        }
    }
    let _restore = Restore(PLURAL_OBJECT_NOUN_AGREEMENT.with(|flag| flag.replace(true)));
    f()
}

/// Run `f` with relative clauses agreeing with a singular object noun the
/// caller renders ("target creature that isn't of the chosen type", Callous
/// Oppressor). Clauses whose unmarked form is plural consult this.
pub fn with_singular_object_noun_agreement<T>(f: impl FnOnce() -> T) -> T {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            SINGULAR_OBJECT_NOUN_AGREEMENT.with(|flag| flag.set(self.0));
        }
    }
    let _restore = Restore(SINGULAR_OBJECT_NOUN_AGREEMENT.with(|flag| flag.replace(true)));
    f()
}

thread_local! {
    /// Set by [`with_quantified_description`].
    static QUANTIFIED_DESCRIPTION: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Set by [`with_exclusion_split_description`]: top-level descriptions
    /// leave out their "other"/"another" exclusion word and record it in
    /// [`EXCLUSION_OMITTED`] instead.
    static SPLIT_EXCLUSION: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static EXCLUSION_OMITTED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static SHOW_CLAIM_ORIGINS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Run `f` with every top-level `ObjectFilter::description` read as the
/// phrase a quantifier ("each", "for each", "the number of") governs: the
/// source or tagged exclusion reads "other", not "another" (see
/// [`ObjectFilter::quantified_description`]).
pub fn with_quantified_description<T>(f: impl FnOnce() -> T) -> T {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            QUANTIFIED_DESCRIPTION.with(|flag| flag.set(self.0));
        }
    }
    let _restore = Restore(QUANTIFIED_DESCRIPTION.with(|flag| flag.replace(true)));
    f()
}

/// Run `f` with top-level descriptions quantified (see
/// [`with_quantified_description`]) and without their exclusion word, and
/// report whether any of them excluded the source or a tagged object. A
/// caller composes the determiners itself: "up to one other target card",
/// "another target creature".
pub fn with_exclusion_split_description<T>(f: impl FnOnce() -> T) -> (bool, T) {
    struct Restore(bool, bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            SPLIT_EXCLUSION.with(|flag| flag.set(self.0));
            EXCLUSION_OMITTED.with(|flag| flag.set(self.1));
        }
    }
    let _restore = Restore(
        SPLIT_EXCLUSION.with(|flag| flag.replace(true)),
        EXCLUSION_OMITTED.with(|flag| flag.replace(false)),
    );
    let value = with_quantified_description(f);
    (EXCLUSION_OMITTED.with(|flag| flag.get()), value)
}

/// For a renderer outside `ObjectFilter::description` that writes its own
/// exclusion word: under [`with_exclusion_split_description`] it leaves the
/// word out and this records the omission (returns true); otherwise it keeps
/// the word (returns false).
pub fn omit_split_exclusion() -> bool {
    if !SPLIT_EXCLUSION.with(|flag| flag.get()) {
        return false;
    }
    EXCLUSION_OMITTED.with(|flag| flag.set(true));
    true
}

/// Run `f` with `ObjectFilter`'s `Debug` including each stamped
/// [`ClaimOrigin`] (`claim_origin: ClaimOrigin(<id>)`), on this thread only.
pub fn with_claim_origins_in_debug<T>(f: impl FnOnce() -> T) -> T {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            SHOW_CLAIM_ORIGINS.with(|show| show.set(self.0));
        }
    }
    let _restore = Restore(SHOW_CLAIM_ORIGINS.with(|show| show.replace(true)));
    f()
}

// Written out only so `claim_origin` stays out of the output (see
// `ClaimOrigin`); otherwise exactly the derived form. The destructuring is
// exhaustive, so a new field does not compile until it is listed here.
impl std::fmt::Debug for ObjectFilter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let ObjectFilterFields {
            zone,
            group_member_of,
            same_group_as,
            match_current_state,
            use_face_up_characteristics,
            renowned,
            custom_statuses,
            named_tap_payment,
            text_added_from_source,
            text_added_from_stable,
            excluded_custom_statuses,
            controller,
            cast_by,
            excluded_cast_origin_zone,
            excluded_cast_zone_owner,
            cast_origin_zone_owner,
            cast_this_turn,
            first_spell_cast_each_turn,
            shares_color_with_last_spell_cast_this_turn,
            spell_cast_ordinal_each_turn,
            spell_cast_minimum_each_turn,
            mana_from_source_spent_to_cast,
            owner,
            single_graveyard,
            targets_player,
            targets_object,
            targets_any_of,
            stack_kind,
            target_count,
            target_set_same_controller,
            target_set_different_controllers,
            target_controller_fixed_on_announcement,
            target_set_shared_creature_type,
            target_set_equal_metric,
            target_set_aggregate_constraint,
            targets_only_player,
            targets_only_object,
            targets_only_any_of,
            could_be_targeted_by,
            not_targeted_by_ability_from,
            would_act_on,
            card_types,
            all_card_types,
            card_type_count,
            creature_type_count,
            excluded_card_types,
            subtypes,
            has_adventure,
            all_subtypes,
            type_or_subtype_union,
            union_surface,
            excluded_subtypes,
            supertypes,
            excluded_supertypes,
            colors,
            required_colors,
            chosen_color,
            colors_chosen_while_drafting_named,
            name_noted_while_drafting_named,
            creature_types_noted_while_drafting_named,
            exiled_with_cards_named,
            related_exile_anchor,
            library_boundary,
            related_exile_members,
            chosen_land_type,
            has_basic_land_type,
            has_nonbasic_land_type,
            chosen_creature_type,
            chosen_card_type,
            excluded_chosen_creature_type,
            excluded_any_chosen_creature_type,
            excluded_colors,
            colorless,
            multicolored,
            double_faced,
            monocolored,
            all_colors,
            exactly_two_colors,
            color_count,
            historic,
            nonhistoric,
            modified,
            suspected,
            transformed,
            goaded,
            prepared,
            ring_bearer,
            linked_from_source,
            sector,
            sticker,
            token,
            nontoken,
            face_down,
            foretold,
            warped,
            other,
            tapped,
            untapped,
            attacking,
            attacking_alone,
            blocking_alone,
            attacked_this_turn,
            attacked_player_this_turn,
            ability_activated_this_turn,
            blocked_this_turn,
            was_blocked_this_turn,
            didnt_attack_this_turn,
            attacked_during_controllers_last_turn,
            could_have_attacked_this_turn,
            attacking_player_or_planeswalker_controlled_by,
            attacking_player_only,
            protected_by,
            attached_to_object,
            attached_to_player,
            with_attached_object,
            without_attached_object,
            could_enchant_object,
            controller_controls,
            nonattacking,
            enlist_eligible,
            blocking,
            nonblocking,
            blocked,
            blocked_by,
            blocked_by_source,
            blocked_source_this_turn,
            crewed_by_source_this_turn,
            tapped_to_pay_for_source_abilities_this_turn,
            not_phased_out_with_source,
            blocked_or_was_blocked_by_this_turn,
            unblocked,
            is_target_object,
            in_combat_with_source,
            attacking_same_defender_as_source,
            could_be_enchanted_by_source,
            in_combat_with,
            entered_since_your_last_turn_ended,
            controlled_continuously_since_turn_began,
            didnt_enter_battlefield_this_turn,
            entered_battlefield_this_turn,
            entered_battlefield_controller,
            turned_face_up_this_turn,
            put_onto_battlefield_with_source,
            put_onto_battlefield_with_source_surface,
            assimilated_with_source,
            assimilated_with_source_surface,
            created_with_source,
            created_with_source_surface,
            entered_graveyard_this_turn,
            entered_graveyard_from_battlefield_this_turn,
            entered_graveyard_from_library_this_turn,
            entered_graveyard_not_from_battlefield_this_turn,
            not_put_into_graveyard_this_combat,
            milled_into_graveyard_this_turn,
            surveilled_this_turn,
            fought_this_turn,
            attacking_battle,
            attacking_planeswalker,
            counters_put_on_this_turn,
            counter_source_history,
            discarded_or_cycled_this_turn_by,
            was_dealt_damage_this_turn,
            dealt_damage_this_turn,
            dealt_damage_by_source_this_turn,
            was_dealt_damage_by_source_this_game,
            dealt_damage_to_player_this_turn,
            dealt_damage_to_player_this_turn_combat_only,
            drawn_this_turn,
            power,
            power_parity,
            power_reference,
            power_relative_to_source,
            power_greater_than_base_power,
            power_comparison_to_base,
            power_toughness_relation,
            toughness,
            toughness_reference,
            total_power_toughness,
            mana_value,
            mana_value_parity,
            mana_value_eq_counters_on_source,
            exact_mana_cost,
            mana_cost_payable_with,
            has_mana_cost,
            has_phyrexian_mana_symbol,
            could_produce_mana,
            has_tap_activated_ability,
            has_non_mana_activated_ability,
            no_abilities,
            no_x_in_cost,
            has_x_in_cost,
            with_counter,
            without_counter,
            total_counters_parity,
            name,
            name_surface,
            excluded_name,
            excluded_name_surface,
            name_originally_printed_in_set,
            nameless,
            distinct_names,
            distinct_mana_values,
            distinct_powers,
            distinct_creature_types,
            shares_land_type,
            one_per_card_type,
            alternative_cast,
            static_abilities,
            excluded_static_abilities,
            has_cumulative_upkeep,
            named_action_recipient_this_turn,
            ability_markers,
            excluded_ability_markers,
            no_shared_creature_types_with,
            characteristic_relations,
            shares_creature_type_with_source,
            is_commander,
            noncommander,
            tagged_constraints,
            specific,
            excluded_specific,
            any_of,
            source,
            source_surface,
            shares_name,
            shares_name_with_named_action_objects,
            name_noted_for,
            noted_name_pair,
            shares_color,
            has_activated_ability,
            min_activated_abilities,
            shares_card_type,
            last_drawn_this_turn,
            mana_symbol_count,
            colored_mana_symbol_count,
            physical_card,
            not_cast,
            spell_copy,
            cast_paid_label,
            match_captured_public_destination,
            castable_face_match,
            excluded_rules,
            claim_origin,
        } = &self.0.fields;
        let mut out = f.debug_struct("ObjectFilter");
        out.field("zone", zone);
        out.field("group_member_of", group_member_of);
        out.field("same_group_as", same_group_as);
        out.field("match_current_state", match_current_state);
        out.field("use_face_up_characteristics", use_face_up_characteristics);
        out.field("renowned", renowned);
        out.field("custom_statuses", custom_statuses);
        out.field("named_tap_payment", named_tap_payment);
        out.field("text_added_from_source", text_added_from_source);
        out.field("text_added_from_stable", text_added_from_stable);
        out.field("excluded_custom_statuses", excluded_custom_statuses);
        out.field("controller", controller);
        out.field("cast_by", cast_by);
        out.field("excluded_cast_origin_zone", excluded_cast_origin_zone);
        out.field("excluded_cast_zone_owner", excluded_cast_zone_owner);
        out.field("cast_origin_zone_owner", cast_origin_zone_owner);
        out.field("cast_this_turn", cast_this_turn);
        out.field("first_spell_cast_each_turn", first_spell_cast_each_turn);
        out.field("shares_color_with_last_spell_cast_this_turn", shares_color_with_last_spell_cast_this_turn);
        out.field("spell_cast_ordinal_each_turn", spell_cast_ordinal_each_turn);
        out.field("spell_cast_minimum_each_turn", spell_cast_minimum_each_turn);
        out.field("mana_from_source_spent_to_cast", mana_from_source_spent_to_cast);
        out.field("owner", owner);
        out.field("single_graveyard", single_graveyard);
        out.field("targets_player", targets_player);
        out.field("targets_object", targets_object);
        out.field("targets_any_of", targets_any_of);
        out.field("stack_kind", stack_kind);
        out.field("target_count", target_count);
        out.field("target_set_same_controller", target_set_same_controller);
        out.field("target_set_different_controllers", target_set_different_controllers);
        out.field("target_controller_fixed_on_announcement", target_controller_fixed_on_announcement);
        out.field("target_set_shared_creature_type", target_set_shared_creature_type);
        out.field("target_set_equal_metric", target_set_equal_metric);
        out.field("target_set_aggregate_constraint", target_set_aggregate_constraint);
        out.field("targets_only_player", targets_only_player);
        out.field("targets_only_object", targets_only_object);
        out.field("targets_only_any_of", targets_only_any_of);
        out.field("could_be_targeted_by", could_be_targeted_by);
        out.field("not_targeted_by_ability_from", not_targeted_by_ability_from);
        out.field("would_act_on", would_act_on);
        out.field("card_types", card_types);
        out.field("all_card_types", all_card_types);
        out.field("card_type_count", card_type_count);
        out.field("creature_type_count", creature_type_count);
        out.field("excluded_card_types", excluded_card_types);
        out.field("subtypes", subtypes);
        out.field("has_adventure", has_adventure);
        out.field("all_subtypes", all_subtypes);
        out.field("type_or_subtype_union", type_or_subtype_union);
        out.field("union_surface", union_surface);
        out.field("excluded_subtypes", excluded_subtypes);
        out.field("supertypes", supertypes);
        out.field("excluded_supertypes", excluded_supertypes);
        out.field("colors", colors);
        out.field("required_colors", required_colors);
        out.field("chosen_color", chosen_color);
        out.field("colors_chosen_while_drafting_named", colors_chosen_while_drafting_named);
        out.field("name_noted_while_drafting_named", name_noted_while_drafting_named);
        out.field("creature_types_noted_while_drafting_named", creature_types_noted_while_drafting_named);
        out.field("exiled_with_cards_named", exiled_with_cards_named);
        out.field("related_exile_anchor", related_exile_anchor);
        out.field("library_boundary", library_boundary);
        out.field("related_exile_members", related_exile_members);
        out.field("chosen_land_type", chosen_land_type);
        out.field("has_basic_land_type", has_basic_land_type);
        out.field("has_nonbasic_land_type", has_nonbasic_land_type);
        out.field("chosen_creature_type", chosen_creature_type);
        out.field("chosen_card_type", chosen_card_type);
        out.field("excluded_chosen_creature_type", excluded_chosen_creature_type);
        out.field("excluded_any_chosen_creature_type", excluded_any_chosen_creature_type);
        out.field("excluded_colors", excluded_colors);
        out.field("colorless", colorless);
        out.field("multicolored", multicolored);
        out.field("double_faced", double_faced);
        out.field("monocolored", monocolored);
        out.field("all_colors", all_colors);
        out.field("exactly_two_colors", exactly_two_colors);
        out.field("color_count", color_count);
        out.field("historic", historic);
        out.field("nonhistoric", nonhistoric);
        out.field("modified", modified);
        out.field("suspected", suspected);
        out.field("transformed", transformed);
        out.field("goaded", goaded);
        out.field("prepared", prepared);
        out.field("ring_bearer", ring_bearer);
        out.field("linked_from_source", linked_from_source);
        out.field("sector", sector);
        out.field("sticker", sticker);
        out.field("token", token);
        out.field("nontoken", nontoken);
        out.field("face_down", face_down);
        out.field("foretold", foretold);
        out.field("warped", warped);
        out.field("other", other);
        out.field("tapped", tapped);
        out.field("untapped", untapped);
        out.field("attacking", attacking);
        out.field("attacking_alone", attacking_alone);
        out.field("blocking_alone", blocking_alone);
        out.field("attacked_this_turn", attacked_this_turn);
        out.field("attacked_player_this_turn", attacked_player_this_turn);
        out.field("ability_activated_this_turn", ability_activated_this_turn);
        out.field("blocked_this_turn", blocked_this_turn);
        out.field("was_blocked_this_turn", was_blocked_this_turn);
        out.field("didnt_attack_this_turn", didnt_attack_this_turn);
        out.field("attacked_during_controllers_last_turn", attacked_during_controllers_last_turn);
        out.field("could_have_attacked_this_turn", could_have_attacked_this_turn);
        out.field("attacking_player_or_planeswalker_controlled_by", attacking_player_or_planeswalker_controlled_by);
        out.field("attacking_player_only", attacking_player_only);
        out.field("protected_by", protected_by);
        out.field("attached_to_object", attached_to_object);
        out.field("attached_to_player", attached_to_player);
        out.field("with_attached_object", with_attached_object);
        out.field("without_attached_object", without_attached_object);
        out.field("could_enchant_object", could_enchant_object);
        out.field("controller_controls", controller_controls);
        out.field("nonattacking", nonattacking);
        out.field("enlist_eligible", enlist_eligible);
        out.field("blocking", blocking);
        out.field("nonblocking", nonblocking);
        out.field("blocked", blocked);
        out.field("blocked_by", blocked_by);
        out.field("blocked_by_source", blocked_by_source);
        out.field("blocked_source_this_turn", blocked_source_this_turn);
        out.field("crewed_by_source_this_turn", crewed_by_source_this_turn);
        out.field("tapped_to_pay_for_source_abilities_this_turn", tapped_to_pay_for_source_abilities_this_turn);
        out.field("not_phased_out_with_source", not_phased_out_with_source);
        out.field("blocked_or_was_blocked_by_this_turn", blocked_or_was_blocked_by_this_turn);
        out.field("unblocked", unblocked);
        out.field("is_target_object", is_target_object);
        out.field("in_combat_with_source", in_combat_with_source);
        out.field("attacking_same_defender_as_source", attacking_same_defender_as_source);
        out.field("could_be_enchanted_by_source", could_be_enchanted_by_source);
        out.field("in_combat_with", in_combat_with);
        out.field("entered_since_your_last_turn_ended", entered_since_your_last_turn_ended);
        out.field("controlled_continuously_since_turn_began", controlled_continuously_since_turn_began);
        out.field("didnt_enter_battlefield_this_turn", didnt_enter_battlefield_this_turn);
        out.field("entered_battlefield_this_turn", entered_battlefield_this_turn);
        out.field("entered_battlefield_controller", entered_battlefield_controller);
        out.field("turned_face_up_this_turn", turned_face_up_this_turn);
        out.field("put_onto_battlefield_with_source", put_onto_battlefield_with_source);
        out.field("put_onto_battlefield_with_source_surface", put_onto_battlefield_with_source_surface);
        out.field("assimilated_with_source", assimilated_with_source);
        out.field("assimilated_with_source_surface", assimilated_with_source_surface);
        out.field("created_with_source", created_with_source);
        out.field("created_with_source_surface", created_with_source_surface);
        out.field("entered_graveyard_this_turn", entered_graveyard_this_turn);
        out.field("entered_graveyard_from_battlefield_this_turn", entered_graveyard_from_battlefield_this_turn);
        out.field("entered_graveyard_from_library_this_turn", entered_graveyard_from_library_this_turn);
        out.field("entered_graveyard_not_from_battlefield_this_turn", entered_graveyard_not_from_battlefield_this_turn);
        out.field("not_put_into_graveyard_this_combat", not_put_into_graveyard_this_combat);
        out.field("milled_into_graveyard_this_turn", milled_into_graveyard_this_turn);
        out.field("surveilled_this_turn", surveilled_this_turn);
        out.field("fought_this_turn", fought_this_turn);
        out.field("attacking_battle", attacking_battle);
        out.field("attacking_planeswalker", attacking_planeswalker);
        out.field("counters_put_on_this_turn", counters_put_on_this_turn);
        out.field("counter_source_history", counter_source_history);
        out.field("discarded_or_cycled_this_turn_by", discarded_or_cycled_this_turn_by);
        out.field("was_dealt_damage_this_turn", was_dealt_damage_this_turn);
        out.field("dealt_damage_this_turn", dealt_damage_this_turn);
        out.field("dealt_damage_by_source_this_turn", dealt_damage_by_source_this_turn);
        out.field("was_dealt_damage_by_source_this_game", was_dealt_damage_by_source_this_game);
        out.field("dealt_damage_to_player_this_turn", dealt_damage_to_player_this_turn);
        out.field("dealt_damage_to_player_this_turn_combat_only", dealt_damage_to_player_this_turn_combat_only);
        out.field("drawn_this_turn", drawn_this_turn);
        out.field("power", power);
        out.field("power_parity", power_parity);
        out.field("power_reference", power_reference);
        out.field("power_relative_to_source", power_relative_to_source);
        out.field("power_greater_than_base_power", power_greater_than_base_power);
        out.field("power_comparison_to_base", power_comparison_to_base);
        out.field("power_toughness_relation", power_toughness_relation);
        out.field("toughness", toughness);
        out.field("toughness_reference", toughness_reference);
        out.field("total_power_toughness", total_power_toughness);
        out.field("mana_value", mana_value);
        out.field("mana_value_parity", mana_value_parity);
        out.field("mana_value_eq_counters_on_source", mana_value_eq_counters_on_source);
        out.field("exact_mana_cost", exact_mana_cost);
        out.field("mana_cost_payable_with", mana_cost_payable_with);
        out.field("has_mana_cost", has_mana_cost);
        out.field("has_phyrexian_mana_symbol", has_phyrexian_mana_symbol);
        out.field("could_produce_mana", could_produce_mana);
        out.field("has_tap_activated_ability", has_tap_activated_ability);
        out.field("has_non_mana_activated_ability", has_non_mana_activated_ability);
        out.field("no_abilities", no_abilities);
        out.field("no_x_in_cost", no_x_in_cost);
        out.field("has_x_in_cost", has_x_in_cost);
        out.field("with_counter", with_counter);
        out.field("without_counter", without_counter);
        out.field("total_counters_parity", total_counters_parity);
        out.field("name", name);
        out.field("name_surface", name_surface);
        out.field("excluded_name", excluded_name);
        out.field("excluded_name_surface", excluded_name_surface);
        out.field("name_originally_printed_in_set", name_originally_printed_in_set);
        out.field("nameless", nameless);
        out.field("distinct_names", distinct_names);
        out.field("distinct_mana_values", distinct_mana_values);
        out.field("distinct_powers", distinct_powers);
        out.field("distinct_creature_types", distinct_creature_types);
        out.field("shares_land_type", shares_land_type);
        out.field("one_per_card_type", one_per_card_type);
        out.field("alternative_cast", alternative_cast);
        out.field("static_abilities", static_abilities);
        out.field("excluded_static_abilities", excluded_static_abilities);
        out.field("has_cumulative_upkeep", has_cumulative_upkeep);
        out.field("named_action_recipient_this_turn", named_action_recipient_this_turn);
        out.field("ability_markers", ability_markers);
        out.field("excluded_ability_markers", excluded_ability_markers);
        out.field("no_shared_creature_types_with", no_shared_creature_types_with);
        out.field("characteristic_relations", characteristic_relations);
        out.field("shares_creature_type_with_source", shares_creature_type_with_source);
        out.field("is_commander", is_commander);
        out.field("noncommander", noncommander);
        out.field("tagged_constraints", tagged_constraints);
        out.field("specific", specific);
        // Runtime-only binding; absent from every compiled definition.
        if excluded_specific.is_some() {
            out.field("excluded_specific", excluded_specific);
        }
        out.field("any_of", any_of);
        out.field("source", source);
        out.field("source_surface", source_surface);
        out.field("shares_name", shares_name);
        out.field("shares_name_with_named_action_objects", shares_name_with_named_action_objects);
        out.field("name_noted_for", name_noted_for);
        out.field("noted_name_pair", noted_name_pair);
        out.field("shares_color", shares_color);
        out.field("has_activated_ability", has_activated_ability);
        out.field("min_activated_abilities", min_activated_abilities);
        out.field("shares_card_type", shares_card_type);
        out.field("last_drawn_this_turn", last_drawn_this_turn);
        out.field("mana_symbol_count", mana_symbol_count);
        out.field("colored_mana_symbol_count", colored_mana_symbol_count);
        out.field("physical_card", physical_card);
        out.field("not_cast", not_cast);
        out.field("spell_copy", spell_copy);
        out.field("cast_paid_label", cast_paid_label);
        out.field("match_captured_public_destination", match_captured_public_destination);
        out.field("castable_face_match", castable_face_match);
        out.field("excluded_rules", excluded_rules);
        if !claim_origin.is_none() && SHOW_CLAIM_ORIGINS.with(std::cell::Cell::get) {
            out.field("claim_origin", claim_origin);
        }
        out.finish()
    }
}

impl ObjectFilter {
    /// The noun phrase alone, when the enclosing value supplies the name constraint.
    pub fn without_distinct_names(&self) -> Self {
        let mut subject = self.clone();
        if subject.distinct_names {
            subject.distinct_names = false;
        }
        subject
    }

    /// Whether this filter carries the complete permanent card-type domain.
    ///
    /// Parsers use this typed representation for an authored `permanent`
    /// noun when the surrounding filter needs to retain object
    /// characteristics. Keeping the distinction from an otherwise untyped
    /// battlefield filter lets renderers preserve the authored noun.
    pub fn has_all_permanent_card_types(&self) -> bool {
        const PERMANENT_CARD_TYPES: [CardType; 6] = [
            CardType::Artifact,
            CardType::Creature,
            CardType::Enchantment,
            CardType::Land,
            CardType::Planeswalker,
            CardType::Battle,
        ];

        self.card_types.len() == PERMANENT_CARD_TYPES.len()
            && PERMANENT_CARD_TYPES
                .iter()
                .all(|card_type| self.card_types.contains(card_type))
    }

    /// Whether this stack filter carries the complete permanent-spell domain.
    ///
    /// Lands are deliberately absent because they cannot be spells. Keeping
    /// this check separate from [`Self::has_all_permanent_card_types`] lets a
    /// conditional retain its executable card-type filter while rendering the
    /// authored aggregate noun `permanent spell`.
    pub fn has_all_permanent_spell_card_types(&self) -> bool {
        const PERMANENT_SPELL_CARD_TYPES: [CardType; 5] = [
            CardType::Artifact,
            CardType::Creature,
            CardType::Enchantment,
            CardType::Planeswalker,
            CardType::Battle,
        ];

        matches!(self.zone, Some(Zone::Stack))
            && matches!(self.stack_kind, Some(StackObjectKind::Spell))
            && self.card_types.len() == PERMANENT_SPELL_CARD_TYPES.len()
            && PERMANENT_SPELL_CARD_TYPES
                .iter()
                .all(|card_type| self.card_types.contains(card_type))
    }

    pub fn set_controller_after_qualifiers_surface(&mut self, postpositive: bool) {
        self.union_surface = self
            .union_surface
            .with_controller_after_qualifiers(postpositive);
    }

    pub fn has_controller_after_qualifiers_surface(&self) -> bool {
        self.union_surface.controller_after_qualifiers()
    }

    pub fn set_enters_under_controller_surface(&mut self, postpositive: bool) {
        self.union_surface = self
            .union_surface
            .with_enters_under_controller(postpositive);
    }

    pub fn has_enters_under_controller_surface(&self) -> bool {
        self.union_surface.enters_under_controller()
    }

    pub fn set_iterated_actor_pronoun_surface(&mut self, pronoun: bool) {
        self.union_surface = self.union_surface.with_iterated_actor_pronoun(pronoun);
    }

    pub fn has_iterated_actor_pronoun_surface(&self) -> bool {
        self.union_surface.iterated_actor_pronoun()
    }

    pub fn set_played_by_opponent_surface(&mut self, surface: PlayedByOpponentSurface) {
        self.union_surface = self.union_surface.with_played_by_opponent(Some(surface));
    }

    pub fn played_by_opponent_surface(&self) -> Option<PlayedByOpponentSurface> {
        self.union_surface.played_by_opponent()
    }

    pub fn set_except_during_controller_turn_surface(&mut self, except: bool) {
        self.union_surface = self
            .union_surface
            .with_except_during_controller_turn(except);
    }

    pub fn has_except_during_controller_turn_surface(&self) -> bool {
        self.union_surface.except_during_controller_turn()
    }

    pub fn set_trailing_candidate_ability_condition_surface(&mut self, trailing: bool) {
        self.union_surface = self
            .union_surface
            .with_trailing_candidate_ability_condition(trailing);
    }

    pub fn has_trailing_candidate_ability_condition_surface(&self) -> bool {
        self.union_surface.trailing_candidate_ability_condition()
    }

    pub fn set_chosen_type_this_way_surface(&mut self, this_way: bool) {
        self.union_surface = self.union_surface.with_chosen_type_this_way(this_way);
    }

    pub fn has_chosen_type_this_way_surface(&self) -> bool {
        self.union_surface.chosen_type_this_way()
    }

    /// Render the chosen creature type as a back-reference ("of that
    /// type") to a mention earlier in the same sentence.
    pub fn set_chosen_type_anaphor_surface(&mut self, anaphor: bool) {
        self.union_surface = self.union_surface.with_chosen_type_anaphor(anaphor);
    }

    /// The excluded types were authored as an "except for" list.
    pub fn set_except_for_exclusions_surface(&mut self, except_for: bool) {
        self.union_surface = self.union_surface.with_except_for_exclusions(except_for);
    }

    pub fn has_except_for_exclusions_surface(&self) -> bool {
        self.union_surface.except_for_exclusions()
    }

    /// The mana value qualifier was authored distributively ("each with").
    pub fn set_distributive_each_qualifier_surface(&mut self, each: bool) {
        self.union_surface = self.union_surface.with_distributive_each_qualifier(each);
    }

    pub fn has_distributive_each_qualifier_surface(&self) -> bool {
        self.union_surface.distributive_each_qualifier()
    }

    pub fn mentions_iterated_player(&self) -> bool { self.mentions_player_filter(&PlayerFilter::IteratedPlayer) }

    pub fn mentions_player_filter(&self, needle: &PlayerFilter) -> bool {
        [
            self.controller.as_ref(),
            self.cast_by.as_ref(),
            self.owner.as_ref(),
            self.targets_player.as_ref(),
            self.targets_only_player.as_ref(),
            self.attacking_player_or_planeswalker_controlled_by.as_ref(),
            self.protected_by.as_ref(),
            self.attached_to_player.as_ref(),
            self.entered_battlefield_controller.as_ref(),
            self.counters_put_on_this_turn
                .as_ref()
                .map(|constraint| &constraint.source_controller),
            self.discarded_or_cycled_this_turn_by.as_ref(),
            self.dealt_damage_to_player_this_turn.as_ref(),
            self.last_drawn_this_turn.as_ref(),
        ]
        .into_iter()
        .flatten()
        .any(|filter| filter.mentions_player_filter(needle))
            || self
                .targets_object
                .as_deref()
                .is_some_and(|filter| filter.mentions_player_filter(needle))
            || self
                .mana_from_source_spent_to_cast
                .as_deref()
                .is_some_and(|filter| filter.mentions_player_filter(needle))
            || self
                .targets_only_object
                .as_deref()
                .is_some_and(|filter| filter.mentions_player_filter(needle))
            || self
                .attached_to_object
                .as_deref()
                .is_some_and(|filter| filter.mentions_player_filter(needle))
            || self
                .blocked_or_was_blocked_by_this_turn
                .as_deref()
                .is_some_and(|filter| filter.mentions_player_filter(needle))
            || self
                .no_shared_creature_types_with
                .iter()
                .any(|filter| filter.mentions_player_filter(needle))
            || self
                .characteristic_relations
                .iter()
                .any(|relation| relation.comparison.mentions_player_filter(needle))
            || self
                .any_of
                .iter()
                .any(|filter| filter.mentions_player_filter(needle))
    }

    /// Preserve the Oracle connective used for this filter's inclusive union.
    /// This does not affect runtime matching or semantic equality.
    pub fn with_union_connective(mut self, connective: ObjectFilterUnionConnective) -> Self {
        self.union_surface = self.union_surface.with_connective(connective);
        self
    }

    pub fn set_union_connective(&mut self, connective: ObjectFilterUnionConnective) {
        self.union_surface = self.union_surface.with_connective(connective);
    }

    pub fn union_connective(&self) -> ObjectFilterUnionConnective {
        self.union_surface.connective()
    }

    pub fn set_subtype_before_card_type_union_surface(&mut self, subtype_first: bool) {
        self.union_surface = self
            .union_surface
            .with_subtype_before_card_type(subtype_first);
    }

    pub fn has_subtype_before_card_type_union_surface(&self) -> bool {
        self.union_surface.subtype_before_card_type()
    }

    pub fn set_terminal_noun_after_type_subtype_union_surface(&mut self, terminal: bool) {
        self.union_surface = self
            .union_surface
            .with_terminal_noun_after_type_subtype_union(terminal);
    }

    pub fn has_terminal_noun_after_type_subtype_union_surface(&self) -> bool {
        self.union_surface.terminal_noun_after_type_subtype_union()
    }

    pub fn set_conjunctive_set_surface(&mut self, conjunctive: bool) {
        self.union_surface = self.union_surface.with_conjunctive_set_surface(conjunctive);
    }

    pub fn has_conjunctive_set_surface(&self) -> bool {
        self.union_surface.conjunctive_set_surface()
    }

    pub fn set_without_keyword_list_surface(&mut self, without: bool) {
        self.union_surface.without_keyword_list = without;
    }

    pub fn has_without_keyword_list_surface(&self) -> bool {
        self.union_surface.without_keyword_list
    }

    pub fn set_contracted_existential_surface(&mut self, contracted: bool) {
        self.union_surface.contracted_existential = contracted;
    }

    /// "there's" or "there is" for an existential check over this filter.
    pub fn existential_there_is(&self) -> &'static str {
        if self.union_surface.contracted_existential { "there's" } else { "there is" }
    }

    pub fn set_other_than_source_surface(&mut self, other_than: bool) {
        self.union_surface.other_than_source = other_than;
    }

    pub fn has_other_than_source_surface(&self) -> bool {
        self.union_surface.other_than_source
    }

    pub fn set_supertype_before_state_surface(&mut self, before: bool) {
        self.union_surface.supertype_before_state = before;
    }

    pub fn has_supertype_before_state_surface(&self) -> bool {
        self.union_surface.supertype_before_state
    }

    pub fn set_serial_or_list_surface(&mut self, serial: bool) {
        self.union_surface = self.union_surface.with_serial_or_list(serial);
    }

    pub fn has_serial_or_list_surface(&self) -> bool {
        self.union_surface.serial_or_list()
    }

    pub fn set_shared_indefinite_article_surface(&mut self, shared: bool) {
        self.union_surface = self.union_surface.with_shared_indefinite_article(shared);
    }

    pub fn has_shared_indefinite_article_surface(&self) -> bool {
        self.union_surface.shared_indefinite_article()
    }

    pub fn set_union_one_or_more(&mut self, one_or_more: bool) {
        self.union_surface = self.union_surface.with_one_or_more(one_or_more);
    }

    pub fn union_is_one_or_more(&self) -> bool {
        self.union_surface.one_or_more()
    }

    pub fn set_explicit_union_branch_articles(&mut self, explicit: bool) {
        self.union_surface = self.union_surface.with_explicit_branch_articles(explicit);
    }

    pub fn has_explicit_union_branch_articles(&self) -> bool {
        self.union_surface.explicit_branch_articles()
    }

    pub fn set_one_of_tagged_set_surface(&mut self, one_of_tagged_set: bool) {
        self.union_surface = self.union_surface.with_one_of_tagged_set(one_of_tagged_set);
    }

    pub fn has_one_of_tagged_set_surface(&self) -> bool {
        self.union_surface.one_of_tagged_set()
    }

    pub fn set_plural_pronoun_reference_surface(&mut self, pronoun: bool) {
        self.union_surface = self.union_surface.with_plural_pronoun_reference(pronoun);
    }

    pub fn has_plural_pronoun_reference_surface(&self) -> bool {
        self.union_surface.plural_pronoun_reference()
    }

    pub fn set_singular_pronoun_reference_surface(&mut self, pronoun: bool) {
        self.union_surface = self.union_surface.with_singular_pronoun_reference(pronoun);
    }

    pub fn has_singular_pronoun_reference_surface(&self) -> bool {
        self.union_surface.singular_pronoun_reference()
    }

    /// Preserve an authored leading `all`/`each` quantifier without changing
    /// filter equality or runtime matching.
    pub fn set_set_quantifier_surface(
        &mut self,
        surface: Option<crate::effect::SetQuantifierSurface>,
    ) {
        self.union_surface = self.union_surface.with_set_quantifier(surface);
    }

    pub fn set_quantifier_surface(&self) -> Option<crate::effect::SetQuantifierSurface> {
        self.union_surface.set_quantifier()
    }

    /// Preserve whether this filter's noun was authored in the plural.
    /// This is useful for nested relation filters whose ordinary singular
    /// description would otherwise erase "permanents" or "creatures."
    pub fn set_plural_object_noun_surface(&mut self, plural: bool) {
        self.union_surface = self.union_surface.with_plural_object_noun(plural);
    }

    pub fn has_plural_object_noun_surface(&self) -> bool {
        self.union_surface.plural_object_noun()
    }

    /// Preserve destination-first return word order without changing the
    /// selected objects or destination semantics.
    pub fn set_return_destination_first_surface(&mut self, destination_first: bool) {
        self.union_surface = self
            .union_surface
            .with_return_destination_first(destination_first);
    }

    pub fn has_return_destination_first_surface(&self) -> bool {
        self.union_surface.return_destination_first()
    }

    /// Preserve an explicit Oracle `card`/`cards` noun without changing the
    /// zones or object characteristics used for matching.
    pub fn set_explicit_card_noun(&mut self, explicit_card_noun: bool) {
        self.union_surface = self
            .union_surface
            .with_explicit_card_noun(explicit_card_noun);
    }

    pub fn has_explicit_card_noun(&self) -> bool {
        self.union_surface.explicit_card_noun()
    }

    /// Preserve a card-type noun that Oracle wrote explicitly even when the
    /// semantic filter could infer it from an adjacent subtype.
    pub fn set_explicit_card_type_noun(&mut self, card_type: Option<CardType>) {
        self.union_surface = self.union_surface.with_explicit_card_type_noun(card_type);
    }

    pub fn explicit_card_type_noun(&self) -> Option<CardType> {
        self.union_surface.explicit_card_type_noun()
    }

    /// Preserve whether Oracle used `one or more`, `counter`/`counters`, and
    /// `it`/`them` for a positive counter requirement. This changes rendering
    /// only.
    pub fn set_counter_requirement_surface(
        &mut self,
        one_or_more: bool,
        plural_noun: bool,
        plural_subject: bool,
    ) {
        self.union_surface = self.union_surface.with_counter_requirement_surface(
            one_or_more,
            plural_noun,
            plural_subject,
        );
    }

    pub fn counter_requirement_surface(&self) -> (bool, bool, bool) {
        self.union_surface.counter_requirement_surface()
    }

    pub fn set_owner_before_zone_surface(&mut self, owner_before_zone: bool) {
        self.union_surface = self.union_surface.with_owner_before_zone(owner_before_zone);
    }

    pub fn has_owner_before_zone_surface(&self) -> bool {
        self.union_surface.owner_before_zone()
    }

    pub fn set_keyword_ability_noun_surface(&mut self, noun: bool) {
        self.union_surface = self.union_surface.with_keyword_ability_noun(noun);
    }

    pub fn has_keyword_ability_noun_surface(&self) -> bool {
        self.union_surface.keyword_ability_noun()
    }

    pub fn set_absence_subject_surface(&mut self, absence_subject: bool) {
        self.union_surface = self.union_surface.with_absence_subject(absence_subject);
    }

    pub fn has_absence_subject_surface(&self) -> bool {
        self.union_surface.absence_subject()
    }

    pub fn set_count_at_least_surface(&mut self, at_least: bool) {
        self.union_surface = self.union_surface.with_count_at_least(at_least);
    }

    pub fn has_count_at_least_surface(&self) -> bool {
        self.union_surface.count_at_least()
    }

    /// 0 = "this spell", 1 = "it", 2 = "this creature".
    pub fn set_convoked_referent_surface(&mut self, referent: u8) {
        self.union_surface = self.union_surface.with_convoked_referent(referent);
    }

    pub fn convoked_referent_surface(&self) -> u8 {
        self.union_surface.convoked_referent()
    }

    pub fn set_each_basic_land_type_surface(&mut self, each: bool) {
        self.union_surface = self.union_surface.with_each_basic_land_type(each);
    }

    pub fn has_each_basic_land_type_surface(&self) -> bool {
        self.union_surface.each_basic_land_type()
    }

    pub fn set_counter_requirement_after_zone_surface(&mut self, after_zone: bool) {
        self.union_surface = self
            .union_surface
            .with_counter_requirement_after_zone(after_zone);
    }

    pub fn has_counter_requirement_after_zone_surface(&self) -> bool {
        self.union_surface.counter_requirement_after_zone()
    }

    pub fn set_for_each_leading_then_surface(&mut self, leading_then: bool) {
        self.union_surface = self.union_surface.with_for_each_leading_then(leading_then);
    }

    pub fn has_for_each_leading_then_surface(&self) -> bool {
        self.union_surface.for_each_leading_then()
    }

    /// Preserve whether Oracle used `counter`/`counters` and `it`/`them` for
    /// a negative counter requirement. This changes rendering only.
    pub fn set_counter_exclusion_surface(&mut self, plural_noun: bool, plural_subject: bool) {
        self.union_surface = self
            .union_surface
            .with_counter_exclusion_surface(plural_noun, plural_subject);
    }

    pub fn counter_exclusion_surface(&self) -> (bool, bool) {
        self.union_surface.counter_exclusion_surface()
    }

    /// Preserve postpositive attachment wording without changing matching.
    pub fn set_relative_attachment_state_surface(&mut self, relative: bool) {
        self.union_surface = self.union_surface.with_relative_attachment_state(relative);
    }

    pub fn has_relative_attachment_state_surface(&self) -> bool {
        self.union_surface.relative_attachment_state()
    }

    /// Preserve relative-clause wording for a coordinated characteristic list.
    pub fn set_relative_characteristic_list_surface(&mut self, relative: bool) {
        self.union_surface = self
            .union_surface
            .with_relative_characteristic_list(relative);
    }

    pub fn has_relative_characteristic_list_surface(&self) -> bool {
        self.union_surface.relative_characteristic_list()
    }

    /// Render "any color" as the relative clause "that's one or more
    /// colors" instead of the adjective "colored".
    pub fn set_relative_one_or_more_colors_surface(&mut self, relative: bool) {
        self.union_surface = self.union_surface.with_relative_one_or_more_colors(relative);
    }

    /// Whether this description's wording depends on grammatical number
    /// beyond its head noun (a relative clause's copula, a back-reference),
    /// so a plural reading must come from
    /// [`with_plural_number_description`] rather than from pluralizing the
    /// singular text.
    pub fn has_number_sensitive_surface(&self) -> bool {
        self.union_surface.relative_one_or_more_colors()
            || self.union_surface.chosen_type_anaphor()
    }

    /// Preserve an explicit `... this way` object-reference action without
    /// changing the set of objects matched at runtime.
    pub fn set_prior_effect_action_surface(&mut self, action: Option<PriorEffectAction>) {
        self.union_surface = self.union_surface.with_prior_effect_action(action);
    }

    pub fn prior_effect_action_surface(&self) -> Option<PriorEffectAction> {
        self.union_surface.prior_effect_action()
    }

    /// Preserve "put into a graveyard this way" independently from the
    /// producer action used for executable result correlation.
    pub fn set_put_into_graveyard_this_way_surface(&mut self, authored: bool) {
        self.union_surface = self
            .union_surface
            .with_put_into_graveyard_this_way(authored);
    }

    pub fn has_put_into_graveyard_this_way_surface(&self) -> bool {
        self.union_surface.put_into_graveyard_this_way()
    }

    /// Preserve the authored additional-cost noun without changing runtime
    /// filter matching.
    pub fn set_additional_cost_object_surface(
        &mut self,
        surface: Option<AdditionalCostObjectSurface>,
    ) {
        self.union_surface = self.union_surface.with_additional_cost_object(surface);
    }

    /// Preserve the authored noun of a same-name antecedent without changing
    /// the tagged runtime relationship.
    pub fn set_same_name_antecedent_surface(&mut self, surface: Option<SameNameAntecedentSurface>) {
        self.union_surface = self.union_surface.with_same_name_antecedent(surface);
    }

    pub fn same_name_antecedent_surface(&self) -> Option<SameNameAntecedentSurface> {
        self.union_surface.same_name_antecedent()
    }

    /// Preserve the authored source noun of a chosen-name relationship
    /// without changing the tagged runtime comparison.
    pub fn set_chosen_name_source_surface(&mut self, surface: Option<ChosenNameSourceSurface>) {
        self.union_surface = self.union_surface.with_chosen_name_source(surface);
    }

    pub fn chosen_name_source_surface(&self) -> Option<ChosenNameSourceSurface> {
        self.union_surface.chosen_name_source()
    }

    pub fn set_shared_type_antecedent_surface(&mut self, surface: Option<DemonstrativeAntecedentSurface>) {
        self.union_surface = self.union_surface.with_shared_type_antecedent(surface);
    }
    pub fn shared_type_antecedent_surface(&self) -> Option<DemonstrativeAntecedentSurface> {
        self.union_surface.shared_type_antecedent()
    }

    /// Preserve an authored "except for <noun> the player hasn't controlled
    /// continuously since the beginning of the turn" exclusion surface.
    pub fn set_continuous_control_exception_surface(&mut self, exception: bool) {
        self.union_surface = self.union_surface.with_continuous_control_exception(exception);
    }

    pub fn has_continuous_control_exception_surface(&self) -> bool {
        self.union_surface.continuous_control_exception()
    }

    /// Preserve an authored "Ignore this effect for each <noun> the player
    /// didn't control continuously since the beginning of the turn." surface.
    pub fn set_continuous_control_ignore_effect_surface(&mut self, ignore: bool) {
        self.union_surface = self.union_surface.with_continuous_control_ignore_effect(ignore);
    }

    pub fn has_continuous_control_ignore_effect_surface(&self) -> bool {
        self.union_surface.continuous_control_ignore_effect()
    }

    /// Preserve an authored "with a single target if that target is ..."
    /// stack-object requirement (Reflecting Mirror).
    pub fn set_single_target_if_that_target_surface(&mut self, surface: bool) {
        self.union_surface = self.union_surface.with_single_target_if_that_target(surface);
    }

    pub fn has_single_target_if_that_target_surface(&self) -> bool {
        self.union_surface.single_target_if_that_target()
    }

    /// Preserve the authored "exiled card(s) used to craft it" wording of a
    /// source-linked exile reference (CR 702.167c).
    pub fn set_craft_material_reference(&mut self, authored: bool) {
        self.union_surface = self.union_surface.with_craft_material_reference(authored);
    }

    pub fn has_craft_material_reference(&self) -> bool {
        self.union_surface.craft_material_reference()
    }

    /// Preserve the authored "loyalty ability of a planeswalker" noun of a
    /// stack-ability filter without changing matching.
    pub fn set_loyalty_ability_noun_surface(&mut self, authored: bool) {
        self.union_surface = self.union_surface.with_loyalty_ability_noun(authored);
    }

    pub fn has_loyalty_ability_noun_surface(&self) -> bool {
        self.union_surface.loyalty_ability_noun()
    }

    /// Preserve the authored definite "the exiled cards" wording of a
    /// source-linked exile reference.
    pub fn set_definite_exiled_reference(&mut self, authored: bool) {
        self.union_surface = self.union_surface.with_definite_exiled_reference(authored);
    }

    pub fn has_definite_exiled_reference(&self) -> bool {
        self.union_surface.definite_exiled_reference()
    }

    /// Preserve the authored "it was unattached from <filter>" wording of a
    /// granted ability's source test.
    pub fn set_unattached_from_reference(&mut self, authored: bool) {
        self.union_surface = self.union_surface.with_unattached_from_reference(authored);
    }

    pub fn has_unattached_from_reference(&self) -> bool {
        self.union_surface.unattached_from_reference()
    }

    /// Preserve the authored simple-past tense of a this-turn history count
    /// ("you sacrificed a permanent this turn") without changing matching.
    pub fn set_simple_past_history_surface(&mut self, authored: bool) {
        self.union_surface = self.union_surface.with_simple_past_history_surface(authored);
    }

    pub fn has_simple_past_history_surface(&self) -> bool {
        self.union_surface.simple_past_history_surface()
    }

    /// Preserve the authored "Equip costs you pay" head of an equip cost
    /// modifier without changing filter matching.
    pub fn set_equip_costs_paid_surface(&mut self, authored: bool) {
        self.union_surface = self.union_surface.with_equip_costs_paid(authored);
    }

    pub fn has_equip_costs_paid_surface(&self) -> bool {
        self.union_surface.equip_costs_paid()
    }

    /// Preserve the authored noun of an explicit demonstrative condition
    /// subject without changing filter matching.
    pub fn set_demonstrative_antecedent_surface(
        &mut self,
        surface: Option<DemonstrativeAntecedentSurface>,
    ) {
        self.union_surface = self.union_surface.with_demonstrative_antecedent(surface);
    }

    pub fn demonstrative_antecedent_surface(&self) -> Option<DemonstrativeAntecedentSurface> {
        self.union_surface.demonstrative_antecedent()
    }

    /// Preserve the authored graveyard-entry relative clause without changing
    /// the executable current-turn history predicate.
    pub fn set_graveyard_entry_history_surface(
        &mut self,
        surface: Option<GraveyardEntryHistorySurface>,
    ) {
        self.union_surface = self.union_surface.with_graveyard_entry_history(surface);
    }

    pub fn graveyard_entry_history_surface(&self) -> Option<GraveyardEntryHistorySurface> {
        self.union_surface.graveyard_entry_history()
    }

    /// Preserve the authored categories of an executable global
    /// characteristic rule. This is equality-transparent presentation data;
    /// the ordinary filter fields remain the runtime selector.
    pub fn set_global_characteristic_domain_surface(
        &mut self,
        surface: Option<GlobalCharacteristicDomainSurface>,
    ) {
        self.union_surface = self
            .union_surface
            .with_global_characteristic_domain(surface);
    }

    pub fn global_characteristic_domain_surface(
        &self,
    ) -> Option<GlobalCharacteristicDomainSurface> {
        self.union_surface.global_characteristic_domain()
    }

    /// Preserve an explicit battlefield location in an activation source.
    pub fn set_activation_source_battlefield_surface(&mut self, explicit: bool) {
        self.union_surface = self
            .union_surface
            .with_activation_source_battlefield_surface(explicit);
    }

    pub fn has_activation_source_battlefield_surface(&self) -> bool {
        self.union_surface.activation_source_battlefield_surface()
    }

    /// Preserve the explicit battlefield wording of a current-turn entry clause.
    pub fn set_entered_battlefield_explicit_surface(&mut self, explicit: bool) {
        self.union_surface = self
            .union_surface
            .with_entered_battlefield_explicit_surface(explicit);
    }

    pub fn has_entered_battlefield_explicit_surface(&self) -> bool {
        self.union_surface.entered_battlefield_explicit_surface()
    }

    /// Preserve the causative `a player puts ... onto the battlefield`
    /// spelling without changing object-filter matching.
    pub fn set_player_puts_onto_battlefield_surface(&mut self, authored: bool) {
        self.union_surface = self
            .union_surface
            .with_player_puts_onto_battlefield_surface(authored);
    }

    pub fn has_player_puts_onto_battlefield_surface(&self) -> bool {
        self.union_surface.player_puts_onto_battlefield_surface()
    }

    /// Preserve the authored "you had ... enter" history surface without
    /// changing the executable entry-history filter.
    pub fn set_you_had_entry_surface(&mut self, authored: bool) {
        self.union_surface = self.union_surface.with_you_had_entry_surface(authored);
    }

    pub fn has_you_had_entry_surface(&self) -> bool {
        self.union_surface.you_had_entry_surface()
    }

    pub fn set_mana_source_spent_trailing_if_surface(&mut self, trailing: bool) {
        self.union_surface = self
            .union_surface
            .with_mana_source_spent_trailing_if_surface(trailing);
    }

    pub fn has_mana_source_spent_trailing_if_surface(&self) -> bool {
        self.union_surface.mana_source_spent_trailing_if_surface()
    }

    pub fn set_as_you_cast_this_turn_surface(&mut self, authored: bool) {
        self.union_surface = self
            .union_surface
            .with_as_you_cast_this_turn_surface(authored);
    }

    pub fn has_as_you_cast_this_turn_surface(&self) -> bool {
        self.union_surface.as_you_cast_this_turn_surface()
    }

    pub fn additional_cost_object_surface(&self) -> Option<AdditionalCostObjectSurface> {
        self.union_surface.additional_cost_object()
    }

    /// Constraints on the chosen collection as a whole. Per-object matching
    /// ignores them, so every count or selection consumer must apply them.
    pub fn has_selection_set_constraint(&self) -> bool {
        self.distinct_names
            || self.distinct_mana_values
            || self.distinct_powers
            || self.distinct_creature_types
            || self.shares_land_type
            || self.shares_name
            || self.shares_color
            || self.shares_card_type
            || self.one_per_card_type
    }

    pub fn uses_power_or_toughness_characteristics(&self) -> bool {
        self.power.is_some()
            || self.power_parity.is_some()
            || self.power_relative_to_source.is_some()
            || self.power_greater_than_base_power
            || self.power_comparison_to_base.is_some()
            || self.power_toughness_relation.is_some()
            || self.distinct_powers
            || self.distinct_creature_types
            || self.toughness.is_some()
            || self.total_power_toughness.is_some()
            || self
                .attached_to_object
                .as_deref()
                .is_some_and(Self::uses_power_or_toughness_characteristics)
            || self
                .blocked_or_was_blocked_by_this_turn
                .as_deref()
                .is_some_and(Self::uses_power_or_toughness_characteristics)
            || self.characteristic_relations.iter().any(|relation| {
                relation
                    .comparison
                    .uses_power_or_toughness_characteristics()
            })
            || self
                .any_of
                .iter()
                .any(Self::uses_power_or_toughness_characteristics)
    }

    pub fn uses_non_pt_battlefield_characteristics(&self) -> bool {
        self.controller.is_some()
            || !self.card_types.is_empty()
            || !self.all_card_types.is_empty()
            || !self.excluded_card_types.is_empty()
            || !self.subtypes.is_empty()
            || !self.all_subtypes.is_empty()
            || self.type_or_subtype_union
            || !self.excluded_subtypes.is_empty()
            || !self.supertypes.is_empty()
            || !self.excluded_supertypes.is_empty()
            || self.colors.is_some()
            || self.required_colors.is_some()
            || self.chosen_color
            || self.colors_chosen_while_drafting_named.is_some()
            || self.name_noted_while_drafting_named.is_some()
            || self.creature_types_noted_while_drafting_named.is_some()
            || self.exiled_with_cards_named.is_some()
            || self.related_exile_anchor.is_some()
            || self.library_boundary.is_some()
            || self.related_exile_members.is_some()
            || self.sector.is_some()
            || self.chosen_land_type
            || self.has_basic_land_type
            || self.has_nonbasic_land_type
            || self.chosen_creature_type
            || self.chosen_card_type
            || self.excluded_chosen_creature_type
            || self.excluded_any_chosen_creature_type
            || !self.excluded_colors.is_empty()
            || self.colorless
            || self.multicolored
            || self.monocolored
            || self.all_colors.is_some()
            || self.exactly_two_colors.is_some()
            || self.color_count.is_some()
            || self.card_type_count.is_some()
            || self.creature_type_count.is_some()
            || self.historic
            || self.nonhistoric
            || self.modified
            || self.sticker.is_some()
            || self.enlist_eligible
            || self.group_member_of.is_some()
            || self.same_group_as.is_some()
            || self.linked_from_source.is_some()
            || self.attached_to_object.is_some()
            || self.could_enchant_object.is_some()
            || self.could_be_enchanted_by_source
            || self.blocked_or_was_blocked_by_this_turn.is_some()
            || self.attached_to_player.is_some()
            || self.surveilled_this_turn
            || self.fought_this_turn
            || self.counters_put_on_this_turn.is_some()
            || self.counter_source_history.is_some()
            || self.discarded_or_cycled_this_turn_by.is_some()
            || self.drawn_this_turn
            || self.last_drawn_this_turn.is_some()
            || self.mana_value.is_some()
            || self.mana_value_parity.is_some()
            || self.mana_value_eq_counters_on_source.is_some()
            || self.exact_mana_cost.is_some()
            || self.mana_cost_payable_with.is_some()
            || self.has_mana_cost
            || self.mana_symbol_count.is_some()
            || self.colored_mana_symbol_count.is_some()
            || self.physical_card
            || self.not_cast
            || self.spell_copy
            || self.cast_paid_label.is_some()
            || self.has_phyrexian_mana_symbol
            || !self.could_produce_mana.is_empty()
            || self.has_tap_activated_ability
            || self.has_non_mana_activated_ability
            || self.has_activated_ability
            || self.min_activated_abilities.is_some()
            || self.no_abilities
            || self.no_x_in_cost
            || self.has_x_in_cost
            || self.name.is_some()
            || self.shares_name_with_named_action_objects.is_some()
            || self.name_noted_for.is_some()
            || self.excluded_name.is_some()
            || self.name_originally_printed_in_set.is_some()
            || self.nameless
            || self.distinct_mana_values
            || self.shares_land_type
            || self.one_per_card_type
            || self.alternative_cast.is_some()
            || !self.static_abilities.is_empty()
            || !self.excluded_static_abilities.is_empty()
            || self.has_cumulative_upkeep.is_some()
            || !self.ability_markers.is_empty()
            || !self.excluded_ability_markers.is_empty()
            || !self.no_shared_creature_types_with.is_empty()
            || !self.characteristic_relations.is_empty()
            || self.shares_creature_type_with_source
            || !self.tagged_constraints.is_empty()
            || self
                .attached_to_object
                .as_deref()
                .is_some_and(Self::uses_non_pt_battlefield_characteristics)
            || self
                .blocked_or_was_blocked_by_this_turn
                .as_deref()
                .is_some_and(Self::uses_non_pt_battlefield_characteristics)
            || self.characteristic_relations.iter().any(|relation| {
                relation
                    .comparison
                    .uses_non_pt_battlefield_characteristics()
            })
            || self
                .any_of
                .iter()
                .any(Self::uses_non_pt_battlefield_characteristics)
    }

    pub fn permanent() -> Self {
        Self::from(crate::filter_model::ObjectFilterFields {
            zone: Some(Zone::Battlefield),
            ..Default::default()
        })
    }

    pub fn permanent_card() -> Self {
        Self::from(crate::filter_model::ObjectFilterFields {
            card_types: vec![
                CardType::Artifact,
                CardType::Creature,
                CardType::Enchantment,
                CardType::Land,
                CardType::Planeswalker,
                CardType::Battle,
            ],
            ..Default::default()
        })
    }

    pub fn specific(id: ObjectId) -> Self {
        Self::from(crate::filter_model::ObjectFilterFields {
            specific: Some(id),
            ..Default::default()
        })
    }

    pub fn creature() -> Self {
        Self::from(crate::filter_model::ObjectFilterFields {
            zone: Some(Zone::Battlefield),
            card_types: vec![CardType::Creature],
            ..Default::default()
        })
    }

    pub fn artifact() -> Self {
        Self::from(crate::filter_model::ObjectFilterFields {
            zone: Some(Zone::Battlefield),
            card_types: vec![CardType::Artifact],
            ..Default::default()
        })
    }

    pub fn enchantment() -> Self {
        Self::from(crate::filter_model::ObjectFilterFields {
            zone: Some(Zone::Battlefield),
            card_types: vec![CardType::Enchantment],
            ..Default::default()
        })
    }

    pub fn land() -> Self {
        Self::from(crate::filter_model::ObjectFilterFields {
            zone: Some(Zone::Battlefield),
            card_types: vec![CardType::Land],
            ..Default::default()
        })
    }

    pub fn planeswalker() -> Self {
        Self::from(crate::filter_model::ObjectFilterFields {
            zone: Some(Zone::Battlefield),
            card_types: vec![CardType::Planeswalker],
            ..Default::default()
        })
    }

    pub fn spell() -> Self {
        Self::from(crate::filter_model::ObjectFilterFields {
            zone: Some(Zone::Stack),
            stack_kind: Some(StackObjectKind::Spell),
            ..Default::default()
        })
    }

    pub fn spell_or_ability() -> Self {
        Self::from(crate::filter_model::ObjectFilterFields {
            zone: Some(Zone::Stack),
            stack_kind: Some(StackObjectKind::SpellOrAbility),
            ..Default::default()
        })
    }

    pub fn ability() -> Self {
        Self::from(crate::filter_model::ObjectFilterFields {
            zone: Some(Zone::Stack),
            stack_kind: Some(StackObjectKind::Ability),
            ..Default::default()
        })
    }

    pub fn activated_ability() -> Self {
        Self::from(crate::filter_model::ObjectFilterFields {
            zone: Some(Zone::Stack),
            stack_kind: Some(StackObjectKind::ActivatedAbility),
            ..Default::default()
        })
    }

    pub fn instant_or_sorcery() -> Self {
        Self::from(crate::filter_model::ObjectFilterFields {
            zone: Some(Zone::Stack),
            card_types: vec![CardType::Instant, CardType::Sorcery],
            stack_kind: Some(StackObjectKind::Spell),
            ..Default::default()
        })
    }

    pub fn noncreature_spell() -> Self {
        Self::from(crate::filter_model::ObjectFilterFields {
            excluded_card_types: vec![CardType::Creature, CardType::Land],
            ..Default::default()
        })
    }

    pub fn nonland_permanent() -> Self {
        Self::from(crate::filter_model::ObjectFilterFields {
            zone: Some(Zone::Battlefield),
            excluded_card_types: vec![CardType::Land],
            ..Default::default()
        })
    }

    pub fn noncreature_permanent() -> Self {
        Self::from(crate::filter_model::ObjectFilterFields {
            zone: Some(Zone::Battlefield),
            excluded_card_types: vec![CardType::Creature],
            ..Default::default()
        })
    }

    pub fn nonland() -> Self {
        Self::from(crate::filter_model::ObjectFilterFields {
            excluded_card_types: vec![CardType::Land],
            ..Default::default()
        })
    }

    pub fn in_zone(mut self, zone: Zone) -> Self {
        self.zone = Some(zone);
        self
    }

    pub fn with_default_zone(mut self, zone: Zone) -> Self {
        self.zone.get_or_insert(zone);
        self
    }

    pub fn ensure_zone(&mut self, zone: Zone) -> Zone {
        *self.zone.get_or_insert(zone)
    }

    pub fn has_search_stated_quality(&self) -> bool {
        let generic = Self::from(crate::filter_model::ObjectFilterFields {
            zone: self.zone,
            owner: self.owner.clone(),
            controller: self.controller.clone(),
            cast_by: self.cast_by.clone(),
            excluded_cast_origin_zone: self.excluded_cast_origin_zone,
            excluded_cast_zone_owner: self.excluded_cast_zone_owner,
            cast_origin_zone_owner: self.cast_origin_zone_owner.clone(),
            first_spell_cast_each_turn: self.first_spell_cast_each_turn,
            spell_cast_ordinal_each_turn: self.spell_cast_ordinal_each_turn,
            spell_cast_minimum_each_turn: self.spell_cast_minimum_each_turn,
            single_graveyard: self.single_graveyard,
            // Identity membership limits the area being searched; only
            // characteristic comparisons with tagged objects state qualities
            // that permit failure to find in a hidden zone.
            tagged_constraints: self.tagged_constraints.iter()
                .filter(|constraint| matches!(constraint.relation,
                    TaggedOpbjectRelation::IsTaggedObject
                    | TaggedOpbjectRelation::SameObjectId
                    | TaggedOpbjectRelation::SameStableId
                    | TaggedOpbjectRelation::IsNotTaggedObject
                    | TaggedOpbjectRelation::IsTaggedObjectSacrificedAsSourceEntered
                ))
                .cloned().collect(),
            ..crate::filter_model::ObjectFilterFields::from(Self::default())
        });
        self != &generic
    }

    pub fn targeting(mut self, player: Option<PlayerFilter>, object: Option<ObjectFilter>) -> Self {
        self.zone = Some(Zone::Stack);
        self.targets_player = player;
        self.targets_object = object.map(Box::new);
        self
    }

    pub fn targeting_only(
        mut self,
        player: Option<PlayerFilter>,
        object: Option<ObjectFilter>,
    ) -> Self {
        self.zone = Some(Zone::Stack);
        self.targets_only_player = player;
        self.targets_only_object = object.map(Box::new);
        if self.targets_only_player.is_some() && self.targets_only_object.is_some() {
            self.targets_only_any_of = true;
        }
        self
    }

    pub fn targeting_only_player(self, player: PlayerFilter) -> Self {
        self.targeting_only(Some(player), None)
    }

    pub fn targeting_only_object(self, object: ObjectFilter) -> Self {
        self.targeting_only(None, Some(object))
    }

    /// Bounded cast predicates whose remaining operands are all printed
    /// characteristics of the completed spell. Relation and history queries
    /// retain their existing owners; new fields fail this check by default.
    pub fn has_only_completed_cast_characteristics(&self) -> bool {
        // A spell's printed characteristic disjunction is evaluated against
        // one completed cast snapshot. The source's choice gates this single
        // trigger, even when multiple axes match.
        if self.any_of.len() == 3 {
            let source_comparison = |comparison: &Option<Comparison>| matches!(comparison,
                Some(Comparison::EqualExpr(value))
                    if matches!(value.unhinted(), Value::SourceChosenNumber { .. }));
            let mut axes = [false; 3];
            let all_axes = self.any_of.iter().all(|branch| {
                let mut residual = branch.clone();
                let axis = if source_comparison(&residual.mana_value) { residual.mana_value = None; 0 }
                    else if source_comparison(&residual.power) { residual.power = None; 1 }
                    else if source_comparison(&residual.toughness) { residual.toughness = None; 2 }
                    else { return false; };
                axes[axis] = true;
                residual == Self::default()
            });
            let mut residual = self.clone();
            residual.any_of.clear(); residual.zone = None; residual.stack_kind = None;
            residual.has_mana_cost = false;
            if all_axes && axes.into_iter().all(|axis| axis) && residual == Self::default() {
                return true;
            }
        }
        if self.mana_symbol_count.is_none() && self.mana_value_eq_counters_on_source.is_none()
            && self.target_count.is_none() {
            return false;
        }
        if !matches!(self.zone, None | Some(Zone::Stack))
            || !matches!(self.stack_kind, None | Some(StackObjectKind::Spell)) {
            return false;
        }
        let mut residual = self.clone();
        residual.zone = None;
        residual.stack_kind = None;
        residual.has_mana_cost = false;
        residual.mana_symbol_count = None;
        residual.mana_value_eq_counters_on_source = None;
        residual.target_count = None;
        residual.card_types.clear();
        residual.all_card_types.clear();
        residual.excluded_card_types.clear();
        residual.subtypes.clear();
        residual.has_adventure = false;
        residual.excluded_subtypes.clear();
        residual.supertypes.clear();
        residual.excluded_supertypes.clear();
        residual.colors = None;
        residual == Self::default()
    }

    pub fn mana_symbol_count_description(&self) -> Option<String> {
        let (color_word, count) = match (self.mana_symbol_count, self.colored_mana_symbol_count) {
            (Some((color, count)), _) => (color.name().to_string(), count),
            (None, Some(count)) => ("colored".to_string(), count),
            (None, None) => return None,
        };
        let number = |n: usize| {
            const WORDS: [&str; 11] = [
                "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine",
                "ten",
            ];
            WORDS.get(n).map_or_else(|| n.to_string(), |word| (*word).to_string())
        };
        let quantity = match count.max {
            None => format!("{} or more", number(count.min)),
            Some(max) if max == count.min => number(max),
            Some(max) if count.min == 0 => format!("up to {}", number(max)),
            Some(max) => format!("between {} and {}", number(count.min), number(max)),
        };
        Some(format!("with {quantity} {color_word} mana symbols in its mana cost"))
    }

    pub fn with_target_count(mut self, count: ChoiceCount) -> Self {
        self.target_count = Some(count);
        self
    }

    pub fn target_count_exact(self, count: usize) -> Self {
        self.with_target_count(ChoiceCount::exactly(count))
    }

    pub fn could_be_targeted_by(mut self, stack_object: ObjectRef) -> Self {
        self.could_be_targeted_by = Some(TargetabilityConstraint::by_stack_object(stack_object));
        self
    }

    pub fn targeting_player(self, player: PlayerFilter) -> Self {
        self.targeting(Some(player), None)
    }

    pub fn targeting_object(self, object: ObjectFilter) -> Self {
        self.targeting(None, Some(object))
    }

    pub fn controlled_by(mut self, controller: PlayerFilter) -> Self {
        self.controller = Some(controller);
        self
    }

    pub fn attacking_player_or_planeswalker_controlled_by(mut self, player: PlayerFilter) -> Self {
        self.attacking_player_or_planeswalker_controlled_by = Some(player);
        self
    }

    pub fn attacking_player(mut self, player: PlayerFilter) -> Self {
        self.attacking_player_or_planeswalker_controlled_by = Some(player);
        self.attacking_player_only = true;
        self
    }

    pub fn protected_by(mut self, player: PlayerFilter) -> Self {
        self.protected_by = Some(player);
        self
    }

    pub fn cast_by(mut self, caster: PlayerFilter) -> Self {
        self.cast_by = Some(caster);
        self
    }

    pub fn cast_by_you(self) -> Self {
        self.cast_by(PlayerFilter::You)
    }

    pub fn not_cast_from_zone(mut self, zone: Zone) -> Self {
        self.excluded_cast_origin_zone = Some(zone);
        self
    }

    pub fn first_spell_cast_each_turn(mut self) -> Self {
        self.first_spell_cast_each_turn = true;
        self
    }

    pub fn spell_cast_ordinal_each_turn(mut self, ordinal: u32) -> Self {
        self.spell_cast_ordinal_each_turn = Some(ordinal);
        self
    }

    pub fn you_control(self) -> Self {
        self.controlled_by(PlayerFilter::You)
    }

    pub fn opponent_controls(self) -> Self {
        self.controlled_by(PlayerFilter::Opponent)
    }

    pub fn owned_by(mut self, owner: PlayerFilter) -> Self {
        self.owner = Some(owner);
        self
    }

    pub fn single_graveyard(mut self) -> Self {
        self.single_graveyard = true;
        self
    }

    pub fn other(mut self) -> Self {
        self.other = true;
        self
    }

    pub fn with_type(mut self, card_type: CardType) -> Self {
        self.card_types.push(card_type);
        self
    }

    pub fn with_all_type(mut self, card_type: CardType) -> Self {
        self.all_card_types.push(card_type);
        self
    }

    pub fn without_type(mut self, card_type: CardType) -> Self {
        self.excluded_card_types.push(card_type);
        self
    }

    pub fn with_subtype(mut self, subtype: Subtype) -> Self {
        self.subtypes.push(subtype);
        self
    }

    pub fn with_all_subtype(mut self, subtype: Subtype) -> Self {
        self.all_subtypes.push(subtype);
        self
    }

    pub fn without_subtype(mut self, subtype: Subtype) -> Self {
        self.excluded_subtypes.push(subtype);
        self
    }

    pub fn exclude_subtype(self, subtype: Subtype) -> Self {
        self.without_subtype(subtype)
    }

    pub fn with_supertype(mut self, supertype: Supertype) -> Self {
        self.supertypes.push(supertype);
        self
    }

    pub fn without_supertype(mut self, supertype: Supertype) -> Self {
        self.excluded_supertypes.push(supertype);
        self
    }

    pub fn nonbasic(self) -> Self {
        self.without_supertype(Supertype::Basic)
    }

    pub fn token(mut self) -> Self {
        self.token = true;
        self
    }

    pub fn nontoken(mut self) -> Self {
        self.nontoken = true;
        self
    }

    pub fn face_down(mut self) -> Self {
        self.face_down = Some(true);
        self
    }

    pub fn face_up(mut self) -> Self {
        self.face_down = Some(false);
        self
    }

    pub fn tapped(mut self) -> Self {
        self.tapped = true;
        self
    }

    pub fn untapped(mut self) -> Self {
        self.untapped = true;
        self
    }

    pub fn enlist_eligible(mut self) -> Self {
        self.enlist_eligible = true;
        self
    }

    pub fn with_power(mut self, cmp: Comparison) -> Self {
        self.power = Some(cmp);
        self.power_reference = PtReference::Effective;
        self
    }

    pub fn with_power_parity(mut self, parity: ParityRequirement) -> Self {
        self.power_parity = Some(parity);
        self
    }

    pub fn with_base_power(mut self, cmp: Comparison) -> Self {
        self.power = Some(cmp);
        self.power_reference = PtReference::Base;
        self
    }

    pub fn with_power_less_than_source(mut self) -> Self {
        self.power_relative_to_source = Some(SourcePowerRelation::LessThanSource);
        self
    }

    pub fn with_power_toughness_relation(mut self, relation: PowerToughnessRelation) -> Self {
        self.power_toughness_relation = Some(relation);
        self
    }

    pub fn with_toughness(mut self, cmp: Comparison) -> Self {
        self.toughness = Some(cmp);
        self.toughness_reference = PtReference::Effective;
        self
    }

    pub fn with_total_power_toughness(mut self, cmp: Comparison) -> Self {
        self.total_power_toughness = Some(cmp);
        self
    }

    pub fn with_base_toughness(mut self, cmp: Comparison) -> Self {
        self.toughness = Some(cmp);
        self.toughness_reference = PtReference::Base;
        self
    }

    pub fn with_mana_value(mut self, cmp: Comparison) -> Self {
        self.mana_value = Some(cmp);
        self
    }

    pub fn with_color_count(mut self, cmp: Comparison) -> Self {
        self.color_count = Some(cmp);
        self
    }

    /// Protection from a card type chosen as the permanent entered (Serra's
    /// Emissary) covers every object of that type, not only permanents.
    pub fn protection_chosen_card_type_quality(&self) -> Option<&'static str> {
        (self.chosen_card_type
            && (ObjectFilter::from(crate::filter_model::ObjectFilterFields {
                chosen_card_type: false,
                union_surface: Default::default(),
                ..crate::filter_model::ObjectFilterFields::from(self.clone())
            })) == ObjectFilter::default())
        .then_some("the chosen card type")
    }

    /// A protection quality stated solely in terms of mana-value parity.
    pub fn protection_mana_value_parity_quality(&self) -> Option<&'static str> {
        let parity = self.mana_value_parity?;
        if *self != ObjectFilter::default().with_mana_value_parity(parity) {
            return None;
        }
        Some(match parity {
            ParityRequirement::Odd => "odd mana values",
            ParityRequirement::Even => "even mana values",
            ParityRequirement::Chosen => "each mana value of the chosen quality",
            ParityRequirement::NotChosen => "each mana value not of the chosen quality",
        })
    }

    pub fn with_mana_value_parity(mut self, parity: ParityRequirement) -> Self {
        self.mana_value_parity = Some(parity);
        self
    }

    pub fn with_total_counters_parity(mut self, parity: ParityRequirement) -> Self {
        self.total_counters_parity = Some(parity);
        self
    }

    pub fn with_colors(mut self, colors: ColorSet) -> Self {
        self.colors = Some(colors);
        self
    }

    pub fn of_chosen_color(mut self) -> Self {
        self.chosen_color = true;
        self
    }

    pub fn of_colors_chosen_while_drafting_named(mut self, card_name: impl Into<String>) -> Self {
        self.colors_chosen_while_drafting_named = Some(card_name.into());
        self
    }

    pub fn of_chosen_land_type(mut self) -> Self {
        self.chosen_land_type = true;
        self
    }

    pub fn of_chosen_creature_type(mut self) -> Self {
        self.chosen_creature_type = true;
        self
    }

    pub fn discarded_or_cycled_this_turn_by(mut self, player: PlayerFilter) -> Self {
        self.discarded_or_cycled_this_turn_by = Some(player);
        self
    }

    pub fn with_counters_put_on_this_turn(
        mut self,
        constraint: CountersPutOnThisTurnConstraint,
    ) -> Self {
        self.counters_put_on_this_turn = Some(constraint);
        self
    }

    pub fn with_counter_source_history(mut self, constraint: CounterSourceHistoryConstraint) -> Self {
        self.counter_source_history = Some(constraint);
        self
    }

    pub fn of_chosen_card_type(mut self) -> Self {
        self.chosen_card_type = true;
        self
    }

    pub fn not_of_chosen_creature_type(mut self) -> Self {
        self.excluded_chosen_creature_type = true;
        self
    }

    pub fn not_of_any_chosen_creature_type(mut self) -> Self {
        self.excluded_any_chosen_creature_type = true;
        self
    }

    pub fn without_colors(mut self, colors: ColorSet) -> Self {
        self.excluded_colors = self.excluded_colors.union(colors);
        self
    }

    pub fn colorless(mut self) -> Self {
        self.colorless = true;
        self
    }

    pub fn multicolored(mut self) -> Self {
        self.multicolored = true;
        self
    }

    pub fn monocolored(mut self) -> Self {
        self.monocolored = true;
        self
    }

    pub fn historic(mut self) -> Self {
        self.historic = true;
        self
    }

    pub fn nonhistoric(mut self) -> Self {
        self.nonhistoric = true;
        self
    }

    pub fn modified(mut self) -> Self {
        self.modified = true;
        self
    }

    /// The unique current designation for the ability's controller. This
    /// noun remains meaningful if the designated permanent stops being a creature.
    pub fn your_ring_bearer() -> Self {
        Self::from(crate::filter_model::ObjectFilterFields {
            ring_bearer: true,
            controller: Some(PlayerFilter::You),
            zone: Some(Zone::Battlefield),
            ..crate::filter_model::ObjectFilterFields::from(Self::default())
        })
    }

    pub fn ring_bearer(mut self) -> Self {
        self.ring_bearer = true;
        self
    }

    pub fn suspected(mut self) -> Self {
        self.suspected = true;
        self
    }

    pub fn named(mut self, name: impl Into<String>) -> Self {
        let name = name.into();
        self.name_surface = LiteralNameSurface::new(name.clone());
        self.name = Some(name);
        self
    }

    pub fn set_name_surface(&mut self, surface: impl Into<String>) {
        self.name_surface = LiteralNameSurface::new(surface);
    }

    pub fn name_surface(&self) -> Option<&str> {
        let surface = self.name_surface.as_deref()?;
        let semantic = self.name.as_deref()?;
        let normalized = |text: &str| {
            text.chars()
                .filter(char::is_ascii_alphanumeric)
                .map(|ch| ch.to_ascii_lowercase())
                .collect::<String>()
        };
        (normalized(surface) == normalized(semantic)).then_some(surface)
    }

    /// The name this filter requires as a card name reads: the validated
    /// spelling when one is kept, otherwise the semantic (lowercased) name in
    /// title case ("tower worker" -> "Tower Worker").
    pub fn name_display(&self) -> Option<String> {
        if let Some(surface) = self.name_surface() {
            return Some(surface.to_string());
        }
        self.name.as_deref().map(title_case_card_name)
    }

    pub fn not_named(mut self, name: impl Into<String>) -> Self {
        let name = name.into();
        self.excluded_name_surface = ExcludedNameSurface::new(name.clone());
        self.excluded_name = Some(name);
        self
    }

    pub fn set_excluded_name_surface(&mut self, surface: impl Into<String>) {
        self.excluded_name_surface = ExcludedNameSurface::new(surface);
    }

    pub fn excluded_name_surface(&self) -> Option<&str> {
        self.excluded_name_surface.as_deref()
    }

    pub fn commander(mut self) -> Self {
        self.is_commander = true;
        self
    }

    pub fn noncommander(mut self) -> Self {
        self.noncommander = true;
        self
    }

    pub fn with_alternative_cast(mut self, kind: AlternativeCastKind) -> Self {
        self.alternative_cast = Some(kind);
        self
    }

    pub fn with_any_counter(mut self) -> Self {
        self.with_counter = Some(CounterConstraint::Any);
        self
    }

    pub fn with_counter_type(mut self, counter_type: CounterType) -> Self {
        self.with_counter = Some(CounterConstraint::Typed(counter_type));
        self
    }

    pub fn without_any_counter(mut self) -> Self {
        self.without_counter = Some(CounterConstraint::Any);
        self
    }

    pub fn without_counter_type(mut self, counter_type: CounterType) -> Self {
        self.without_counter = Some(CounterConstraint::Typed(counter_type));
        self
    }

    pub fn with_static_ability(mut self, ability_id: StaticAbilityId) -> Self {
        if !self.static_abilities.contains(&ability_id) {
            self.static_abilities.push(ability_id);
        }
        self
    }

    pub fn without_static_ability(mut self, ability_id: StaticAbilityId) -> Self {
        if !self.excluded_static_abilities.contains(&ability_id) {
            self.excluded_static_abilities.push(ability_id);
        }
        self
    }

    pub fn with_ability_marker(mut self, marker: impl Into<String>) -> Self {
        let marker = marker.into();
        if !self
            .ability_markers
            .iter()
            .any(|m| m.eq_ignore_ascii_case(&marker))
        {
            self.ability_markers.push(marker);
        }
        self
    }

    pub fn without_ability_marker(mut self, marker: impl Into<String>) -> Self {
        let marker = marker.into();
        if !self
            .excluded_ability_markers
            .iter()
            .any(|m| m.eq_ignore_ascii_case(&marker))
        {
            self.excluded_ability_markers.push(marker);
        }
        self
    }

    pub fn sharing_no_creature_types_with(mut self, filter: ObjectFilter) -> Self {
        self.no_shared_creature_types_with.push(filter);
        self
    }

    pub fn sharing_characteristics_with(
        mut self,
        characteristics: Vec<ObjectCharacteristic>,
        comparison: ObjectFilter,
    ) -> Self {
        self.characteristic_relations
            .push(ObjectCharacteristicRelation::shares(
                characteristics,
                comparison,
            ));
        self
    }

    pub fn sharing_no_characteristics_with(
        mut self,
        characteristics: Vec<ObjectCharacteristic>,
        comparison: ObjectFilter,
    ) -> Self {
        self.characteristic_relations
            .push(ObjectCharacteristicRelation::shares_none(
                characteristics,
                comparison,
            ));
        self
    }

    pub fn with_tap_activated_ability(mut self) -> Self {
        self.has_tap_activated_ability = true;
        self
    }

    pub fn match_tagged(mut self, tag: impl Into<TagKey>, relation: TaggedOpbjectRelation) -> Self {
        let constraint = TaggedObjectConstraint {
            tag: tag.into(),
            relation,
        };
        if !self.tagged_constraints.contains(&constraint) {
            self.tagged_constraints.push(constraint);
        }
        self
    }

    pub fn shares_card_type_with_tagged(self, tag: impl Into<TagKey>) -> Self {
        self.match_tagged(tag, TaggedOpbjectRelation::SharesCardType)
    }

    pub fn shares_color_with_tagged(self, tag: impl Into<TagKey>) -> Self {
        self.match_tagged(tag, TaggedOpbjectRelation::SharesColorWithTagged)
    }

    pub fn shares_most_common_permanent_color(self) -> Self {
        self.match_tagged(
            TagKey::new(crate::tag::MOST_COMMON_PERMANENT_COLOR_TAG),
            TaggedOpbjectRelation::SharesMostCommonPermanentColor,
        )
    }

    pub fn shares_subtype_with_tagged(self, tag: impl Into<TagKey>) -> Self {
        self.match_tagged(tag, TaggedOpbjectRelation::SharesSubtypeWithTagged)
    }

    pub fn shares_subtype_with_each_tagged(self, tag: impl Into<TagKey>) -> Self {
        self.match_tagged(tag, TaggedOpbjectRelation::SharesSubtypeWithEachTagged)
    }

    pub fn same_stable_id_as_tagged(self, tag: impl Into<TagKey>) -> Self {
        self.match_tagged(tag, TaggedOpbjectRelation::SameStableId)
    }

    pub fn tagged(tag: impl Into<TagKey>) -> Self {
        Self::default().match_tagged(tag, TaggedOpbjectRelation::IsTaggedObject)
    }

    pub fn exact_tagged(tag: impl Into<TagKey>) -> Self {
        Self::default().match_tagged(tag, TaggedOpbjectRelation::SameObjectId)
    }

    pub fn not_tagged(self, tag: impl Into<TagKey>) -> Self {
        self.match_tagged(tag, TaggedOpbjectRelation::IsNotTaggedObject)
    }

    pub fn any_of_types(types: &[CardType]) -> Self {
        Self::from(crate::filter_model::ObjectFilterFields {
            zone: Some(Zone::Battlefield),
            card_types: types.to_vec(),
            ..Default::default()
        })
    }

    pub fn source() -> Self {
        Self::from(crate::filter_model::ObjectFilterFields {
            source: true,
            ..Default::default()
        })
    }

    /// A source reference with no characteristic restriction. Presentation of
    /// "this spell"/"this creature" does not restrict what the source can become.
    pub fn is_source_only(&self) -> bool {
        let mut source = Self::source();
        source.source_surface = self.source_surface.clone();
        *self == source
    }

    pub fn source_with_surface(surface: SourceReferenceSurface) -> Self {
        Self::source().with_source_surface(surface)
    }

    pub fn with_source_surface(mut self, surface: SourceReferenceSurface) -> Self {
        self.source = true;
        self.source_surface = Some(surface);
        self
    }

    /// Whether a bare source attachment names the object this Aura enchants:
    /// the renderer names the card "this Aura" and no attachment tag
    /// ("enchanted creature") already names the object, so the adjective is
    /// never doubled.
    fn attached_to_rendered_aura(&self) -> bool {
        if SOURCE_SELF_REFERENCE.with(std::cell::Cell::get) != Some("this Aura") {
            return false;
        }
        !self.tagged_constraints.iter().any(|constraint| {
            constraint.relation == TaggedOpbjectRelation::IsTaggedObject
                && matches!(constraint.tag.as_str(), "enchanted" | "equipped" | "fortified")
        })
    }

    /// "enchanted"/"equipped" (CR 303.4, 301.5): an object with any Aura or
    /// Equipment attached, when that attachment has no further qualifier.
    fn with_attached_adjective(&self) -> Option<&'static str> {
        let attached = self.with_attached_object.as_deref()?;
        // "enchanted creature" from an Aura's own text: the attachment is
        // this source.
        if attached.source {
            let mut rest = attached.clone();
            let surface = rest.source_surface.take();
            rest.source = false;
            rest.zone = None;
            if rest != ObjectFilter::default() {
                return None;
            }
            return match surface {
                Some(crate::SourceReferenceSurface::ThisPermanentType(noun)) if noun == "Aura" => {
                    Some("enchanted")
                }
                Some(crate::SourceReferenceSurface::ThisPermanentType(noun))
                    if noun == "Equipment" =>
                {
                    Some("equipped")
                }
                // "Aura spells you cast that target enchanted creature"
                // (Strong Back): a bare source attachment read while the
                // renderer names the card as an Aura is the object it
                // enchants.
                None if self.attached_to_rendered_aura() => Some("enchanted"),
                _ => None,
            };
        }
        let mut rest = attached.clone();
        rest.zone = None;
        let (card_type, adjective) = match rest.subtypes.as_slice() {
            [Subtype::Aura] => (CardType::Enchantment, "enchanted"),
            [Subtype::Equipment] => (CardType::Artifact, "equipped"),
            _ => return None,
        };
        if !(rest.card_types.is_empty() || rest.card_types == [card_type]) {
            return None;
        }
        rest.card_types.clear();
        rest.subtypes.clear();
        (rest == ObjectFilter::default()).then_some(adjective)
    }

    /// Describe this filter with `noun` standing in for the generic
    /// "permanent" head noun an untyped, zone-unrestricted filter would
    /// otherwise get. A zone-unrestricted filter matches objects in every
    /// zone ("a black source", "a card revealed this way"), so callers that
    /// know the object class of their context name it instead of narrowing
    /// the surface to permanents.
    pub fn description_with_default_noun(&self, noun: &'static str) -> String {
        with_untyped_filter_default_noun(noun, || self.description())
    }

    pub fn description(&self) -> String {
        if let Some(declaration) = folded_target_declaration_for(self) {
            clear_recorded_filter_phrase();
            return declaration;
        }
        let raw = self.description_text();
        let raw_len = raw.len();
        let text = comma_separate_stacked_negations(raw);
        settle_recorded_filter_phrase(raw_len, text.len());
        text
    }

    /// [`Self::description`] together with the typed reading of the phrase
    /// it produced: its indefinite article, its exclusion word, its head
    /// noun and its controller phrase (see [`FilterPhrase`]).
    pub fn describe(&self) -> FilterPhrase {
        describe_filter_phrase(|| self.description())
    }

    /// [`Self::describe`] with `noun` as the untyped default head noun (see
    /// [`Self::description_with_default_noun`]).
    pub fn describe_with_default_noun(&self, noun: &'static str) -> FilterPhrase {
        describe_filter_phrase(|| self.description_with_default_noun(noun))
    }

    /// The noun phrase a quantifier such as "each" governs: the exclusion of
    /// the source or of a tagged object reads "other" ("each other creature
    /// you control"), because "another" is the indefinite article fused with
    /// "other" and a quantified phrase has no article of its own. Only this
    /// top-level filter is affected; nested descriptions keep their own
    /// determiners.
    pub fn quantified_description(&self) -> String {
        with_quantified_description(|| self.description())
    }

    /// The definite possessive this filter reads as when it names only your
    /// own commander ("your commander"), so callers composing a determiner
    /// ("you control a ...") leave the possessive bare.
    pub fn possessive_commander_description(&self) -> Option<String> {
        describe_possessive_commander_subject(self)
    }

    /// Which determiner the source exclusion word ("other"/"another") of
    /// this description stands in for, decided the way [`Self::description_text`]
    /// chooses it: a quantified description reads "other" with no article;
    /// otherwise "another" carries the indefinite article unless the noun
    /// phrase already opens with its own determiner (a target, the chosen
    /// object, the source).
    fn source_exclusion_determiner(&self) -> SourceExclusionDeterminer {
        if QUANTIFIED_DESCRIPTION.with(std::cell::Cell::get) {
            return SourceExclusionDeterminer::Quantified;
        }
        let owns_lead = self.is_target_object
            || self.source
            || self.tagged_constraints.iter().any(|constraint| {
                (matches!(constraint.relation, TaggedOpbjectRelation::IsTaggedObject)
                    && constraint.tag.as_str().starts_with("targeted"))
                    || (matches!(
                        constraint.relation,
                        TaggedOpbjectRelation::IsTaggedObject | TaggedOpbjectRelation::SameObjectId
                    ) && constraint.tag.as_str() == "__chosen_objects__")
            });
        if owns_lead {
            SourceExclusionDeterminer::OwnLead
        } else {
            SourceExclusionDeterminer::Indefinite
        }
    }

    fn description_text(&self) -> String {
        // "a source you control other than this artifact", "each creature
        // you control other than this creature that shares a creature type
        // ..." (Talon of Pain, Resplendent Marshal): an authored trailing
        // source exclusion follows the noun phrase and its qualifiers, ahead
        // of a relative clause.
        if self.other
            && self.has_other_than_source_surface()
            && !SPLIT_EXCLUSION.with(|flag| flag.get())
            && !self.tagged_constraints.iter().any(|constraint| {
                constraint.relation == TaggedOpbjectRelation::IsNotTaggedObject
            })
        {
            let mut unexcluded = self.clone();
            unexcluded.other = false;
            unexcluded.set_other_than_source_surface(false);
            let text = unexcluded.description_text();
            let unexcluded_len = text.len();
            // The exclusion moves behind the noun, but the determiner stays
            // the one the "other" form takes: a quantified "other" reads
            // with the quantifier alone, an unquantified "another" is the
            // indefinite article fused with "other".
            let text = match self.source_exclusion_determiner() {
                SourceExclusionDeterminer::Indefinite => ensure_indefinite_article(text),
                SourceExclusionDeterminer::Quantified | SourceExclusionDeterminer::OwnLead => text,
            };
            let article_added = text.len() - unexcluded_len;
            let source = if source_self_reference_installed() {
                source_self_reference("").to_string()
            } else {
                self.source_surface
                    .as_ref()
                    .map(source_reference_surface_text)
                    .unwrap_or_else(|| this_perm().to_string())
            };
            let exclusion = format!(" other than {source}");
            let relative_at = [" that share", " that has", " that have", " that is", " that's", " that are"]
                .iter()
                .filter_map(|marker| text.find(marker))
                .min();
            let text = match relative_at {
                Some(at) => format!("{}{exclusion}{}", &text[..at], &text[at..]),
                None => format!("{text}{exclusion}"),
            };
            record_extended_filter_phrase(unexcluded_len, article_added, text.len());
            return text;
        }
        // Only the outermost description is quantified: nested descriptions
        // (qualifiers, exclusions) keep their own determiners. The flag is
        // restored on return for the next top-level description in scope.
        let quantified = QUANTIFIED_DESCRIPTION.with(|flag| flag.replace(false));
        let split_exclusion = SPLIT_EXCLUSION.with(|flag| flag.replace(false));
        let collection = PLURAL_COLLECTION_DESCRIPTION.with(|flag| flag.replace(NO_COLLECTION));
        let plural_collection =
            matches!(collection, PLURAL_COLLECTION | PLURAL_ORIGIN_COLLECTION);
        let moved_collection = !matches!(collection, NO_COLLECTION | PLURAL_NUMBER);
        // The head noun and its agreement are plural for a collection and
        // for an explicitly plural description alike.
        let plural_noun = plural_collection || collection == PLURAL_NUMBER;
        struct RestoreQuantified(bool, bool, u8);
        impl Drop for RestoreQuantified {
            fn drop(&mut self) {
                QUANTIFIED_DESCRIPTION.with(|flag| flag.set(self.0));
                SPLIT_EXCLUSION.with(|flag| flag.set(self.1));
                PLURAL_COLLECTION_DESCRIPTION.with(|flag| flag.set(self.2));
            }
        }
        let _restore_quantified =
            RestoreQuantified(quantified, split_exclusion, collection);
        let reflexive_controller = take_reflexive_controller();
        let exclusion_word = |quantified: bool| -> Option<String> {
            if split_exclusion {
                EXCLUSION_OMITTED.with(|flag| flag.set(true));
                None
            } else {
                Some(if quantified { "other" } else { "another" }.to_string())
            }
        };
        if let Some(text) = describe_controlled_permanent_or_owned_zone_card_union(self) {
            return text;
        }
        if let Some(text) = describe_suspended_card(self) {
            return text;
        }
        // "each permanent and each suspended card" (Dust of Moments): a union
        // of battlefield permanents and suspended cards in exile quantifies
        // each domain on its own (CR 702.62b).
        if let [permanents, suspended] = self.any_of.as_slice()
            && permanents.zone == Some(Zone::Battlefield)
            && let Some(suspended_text) = describe_suspended_card(suspended)
            && {
                let mut rest = self.clone();
                rest.any_of.clear();
                rest.union_surface = Default::default();
                rest == ObjectFilter::default()
            }
        {
            let mut bare = permanents.clone();
            bare.zone = None;
            bare.union_surface = Default::default();
            if bare == ObjectFilter::default() {
                return format!("permanent and each {suspended_text}");
            }
            bare.with_counter = None;
            let permanents_text = permanents.description();
            if bare == ObjectFilter::default() && permanents_text.starts_with("permanent ") {
                return format!("{permanents_text} and each {suspended_text}");
            }
        }
        // "card in a graveyard that was discarded or put there from a
        // library this turn" (Ghost of Ramirez DePietro): one graveyard card
        // with either recent history.
        if let [left, right] = self.any_of.as_slice()
            && *left
                == (ObjectFilter::from(crate::filter_model::ObjectFilterFields {
                    discarded_or_cycled_this_turn_by: Some(PlayerFilter::Any),
                    ..crate::filter_model::ObjectFilterFields::from(ObjectFilter::default())
                }))
            && *right
                == (ObjectFilter::from(crate::filter_model::ObjectFilterFields {
                    entered_graveyard_this_turn: true,
                    entered_graveyard_from_library_this_turn: true,
                    ..crate::filter_model::ObjectFilterFields::from(ObjectFilter::default())
                }))
        {
            let mut base = self.clone();
            base.any_of.clear();
            return format!(
                "{} that was discarded or put there from a library this turn",
                base.description()
            );
        }
        // "each creature except for tokens you control" (Ajani Unrelenting):
        // the survivors are the base objects that you don't control or that
        // are nontoken.
        if let [left, right] = self.any_of.as_slice() {
            // "card other than a basic land card" (Kotose, the Silent
            // Spider): the nonland-or-nonbasic exception union over one
            // shared base.
            if left.excluded_card_types.as_slice() == [CardType::Land]
                && right.excluded_supertypes.as_slice() == [Supertype::Basic]
                && left.excluded_supertypes.is_empty()
                && right.excluded_card_types.is_empty()
                && (ObjectFilter::from(crate::filter_model::ObjectFilterFields {
                    any_of: Vec::new(),
                    union_surface: Default::default(),
                    ..crate::filter_model::ObjectFilterFields::from(self.clone())
                })) == ObjectFilter::default()
            {
                let mut common = left.clone();
                common.excluded_card_types.clear();
                let mut other = right.clone();
                other.excluded_supertypes.clear();
                if common == other && common.card_types.is_empty() {
                    let base = common.description();
                    if let Some(rest) = base.strip_prefix("card") {
                        return format!("card other than a basic land card{rest}");
                    }
                }
            }
            let not_you = ObjectFilter::default().controlled_by(PlayerFilter::NotYou);
            let mut nontoken = ObjectFilter::default();
            nontoken.nontoken = true;
            if ((*left == not_you && *right == nontoken)
                || (*left == nontoken && *right == not_you))
                && self.controller.is_none()
                && !self.token
                && !self.nontoken
            {
                let mut base = self.clone();
                base.any_of.clear();
                return format!("{} except for tokens you control", base.description());
            }
            // "each creature except for creatures you control with flying"
            // (Flame Sweep): survivors are those you don't control or that
            // lack the one named static ability.
            let lacking = |branch: &ObjectFilter| match branch.excluded_static_abilities.as_slice() {
                [ability] if *branch == ObjectFilter::default().without_static_ability(*ability) => {
                    Some(*ability)
                }
                _ => None,
            };
            let excepted = if *left == not_you { lacking(right) } else if *right == not_you { lacking(left) } else { None };
            if let Some(ability) = excepted
                && self.controller.is_none()
                && !self.static_abilities.contains(&ability)
                && !self.excluded_static_abilities.contains(&ability)
            {
                let mut base = self.clone();
                base.any_of.clear();
                if base.zone == Some(Zone::Battlefield) {
                    base.zone = None;
                }
                let base_text = base.description();
                let kept = base
                    .clone()
                    .controlled_by(PlayerFilter::You)
                    .with_static_ability(ability)
                    .description();
                let kept = kept
                    .strip_prefix("a ")
                    .or_else(|| kept.strip_prefix("an "))
                    .unwrap_or(&kept);
                if !base_text.contains(' ')
                    && let Some(rest) = kept.strip_prefix(base_text.as_str())
                {
                    return format!("{base_text} except for {base_text}s{rest}");
                }
            }
        }
        // A union of bare result tags ("those tokens" across several
        // creation results) is one referenced set; describe it as one.
        if self.any_of.len() > 1
            && self.any_of.iter().all(|branch| {
                branch.tagged_constraints.len() == 1 && {
                    let mut bare = branch.clone();
                    bare.tagged_constraints.clear();
                    bare == ObjectFilter::default()
                }
            })
        {
            let mut set = self.clone();
            set.any_of.clear();
            set.tagged_constraints
                .push(self.any_of[0].tagged_constraints[0].clone());
            return set.description();
        }
        // Exact owned-card and coordinated domains retain their plural scope
        // before generic complement grouping chooses a singular description.
        if let Some(description) =
            describe_controlled_battlefield_and_owned_nonbattlefield_card_union(self)
        {
            return description;
        }
        if let Some(description) = describe_owned_nonbattlefield_card_union(self) {
            return description;
        }
        if let Some(description) = describe_owned_non_battlefield_or_stack_card_union(self) {
            return description;
        }
        if let Some(description) = describe_nonbattlefield_card_union(self) {
            return description;
        }
        if let Some(grouped) = group_nonbattlefield_card_domains(self) {
            return grouped.description();
        }
        if let Some(description) = describe_shared_combat_role_union(self) {
            return description;
        }
        if let Some(description) = describe_shared_combat_history_union(self) {
            return description;
        }
        let any_of_keyword_clause =
            describe_simple_any_of_keyword_clause(&self.any_of, self.union_connective());
        if let Some(description) = describe_relative_characteristic_list_filter(self) {
            return description;
        }
        if let Some(description) = describe_characteristic_or_mana_production_union(self) {
            return description;
        }
        if let Some(description) = describe_color_or_card_type_union(self) {
            return description;
        }
        // The branch-scoped renderer redescribes this filter's own outer
        // scope, so it keeps this description's determiner modes ("up to one
        // other target tapped creature or Vehicle", Prowl).
        let branch_scoped = if split_exclusion {
            let (omitted, text) =
                with_exclusion_split_description(|| describe_branch_scoped_card_type_union(self));
            if omitted {
                EXCLUSION_OMITTED.with(|flag| flag.set(true));
            }
            text
        } else if quantified {
            with_quantified_description(|| describe_branch_scoped_card_type_union(self))
        } else {
            describe_branch_scoped_card_type_union(self)
        };
        if let Some(description) = branch_scoped {
            return description;
        }
        if let Some(description) = describe_owner_scoped_zone_union(self) {
            return description;
        }
        if let Some(description) = describe_you_own_or_control_union(self) {
            return description;
        }
        if let Some(description) = describe_possessive_commander_subject(self) {
            return description;
        }
        if let Some(description) = describe_exact_mana_cost_union(self) {
            return description;
        }
        // "Equipment named Sword of Kaldra, Shield of Kaldra, and Helm of
        // Kaldra": a serial list of literal names over one shared noun.
        if self.any_of.len() >= 3
            && self.any_of.iter().all(|branch| {
                let mut rest = branch.clone();
                rest.name = None;
                rest.name_surface = LiteralNameSurface::default();
                branch.name.is_some() && rest == ObjectFilter::default()
            })
        {
            let mut base = self.clone();
            base.any_of.clear();
            let names = self
                .any_of
                .iter()
                .map(|branch| {
                    branch
                        .name_surface()
                        .or(branch.name.as_deref())
                        .unwrap_or_default()
                        .to_string()
                })
                .collect::<Vec<_>>();
            if let Some((last, rest)) = names.split_last() {
                return format!(
                    "{} named {}, and {last}",
                    base.description(),
                    rest.join(", ")
                );
            }
        }
        // "creature card in your graveyard that's an artifact or that has mana
        // value 3 or less" (Desdemona, Freedom's Edge): a required head noun
        // narrowed by two alternative relative clauses.
        if any_of_keyword_clause.is_none()
            && !self.card_types.is_empty()
            && let [type_branch, quality_branch] = self.any_of.as_slice()
            && !type_branch.card_types.is_empty()
            && quality_branch.card_types.is_empty()
            && quality_branch.mana_value.is_some()
        {
            let mut base = self.clone();
            base.any_of.clear();
            let mut type_only = type_branch.clone();
            type_only.zone = None;
            let mut mana_only = quality_branch.clone();
            mana_only.zone = None;
            let quality = mana_only.description();
            if let Some((_, quality)) = quality.split_once(" with ") {
                return format!(
                    "{} that's {} or that has {}",
                    base.description(),
                    ensure_indefinite_article(type_only.description()),
                    quality
                );
            }
        }
        if any_of_keyword_clause.is_none()
            && let Some(description) = describe_same_power_or_toughness_as_union(self)
        {
            return description;
        }
        // "Aura and Equipment attached to it" (Wyleth, Soul of Steel): an
        // attachment every arm shares is one relation on the whole union.
        if any_of_keyword_clause.is_none()
            && self.attached_to_object.is_none()
            && self.any_of.len() >= 2
            && let Some(host) = self.any_of[0].attached_to_object.clone()
            && self.any_of.iter().all(|branch| branch.attached_to_object.as_ref() == Some(&host))
        {
            let mut hoisted = self.clone();
            hoisted.attached_to_object = Some(host);
            for branch in &mut hoisted.any_of {
                branch.attached_to_object = None;
            }
            // The hoisted filter is read in this description's own mode.
            QUANTIFIED_DESCRIPTION.with(|flag| flag.set(quantified));
            SPLIT_EXCLUSION.with(|flag| flag.set(split_exclusion));
            return hoisted.description_text();
        }
        // "attacking, blocking, or tapped creature" (Sonar Strike): branches
        // that differ only in one combat/tap status share one noun.
        if any_of_keyword_clause.is_none()
            && let Some(description) = describe_status_adjective_union(self)
        {
            return description;
        }
        if any_of_keyword_clause.is_none() && !self.any_of.is_empty() {
            let explicit_branch_articles = self.has_explicit_union_branch_articles();
            let shared_colors = self.colors.filter(|colors| {
                self.any_of
                    .iter()
                    .all(|branch| branch.colors.is_none() || branch.colors == Some(*colors))
            });
            let merged_branches = merge_card_type_only_union_branches(&self.any_of);
            let branch_descriptions = merged_branches
                .iter()
                .enumerate()
                .map(|(branch_index, branch)| {
                    // "this creature and those creatures" (Noble Banneret): a
                    // conjunctive set arm that refers back to the objects an
                    // earlier clause named.
                    if self.has_conjunctive_set_surface()
                        && branch.has_plural_pronoun_reference_surface()
                        && let [card_type] = branch.card_types.as_slice()
                    {
                        return format!("those {}s", card_type.name().to_ascii_lowercase());
                    }
                    // Zone-only arms ("creature card you own in exile and in
                    // your graveyard") share every other predicate with the
                    // outer filter; describe each arm as that full selector
                    // so the shared characteristics are not dropped.
                    if self.zone.is_none()
                        && shared_colors.is_none()
                        && branch.zone.is_some()
                        && (ObjectFilter::from(crate::filter_model::ObjectFilterFields {
                            zone: None,
                            union_surface: Default::default(),
                            ..crate::filter_model::ObjectFilterFields::from(branch.clone())
                        })) == ObjectFilter::default()
                        && (!self.card_types.is_empty() || !self.subtypes.is_empty())
                        && self.tagged_constraints.is_empty()
                    {
                        let mut merged = self.clone();
                        merged.any_of.clear();
                        merged.zone = branch.zone;
                        return merged.description();
                    }
                    let mut described_branch = branch.clone();
                    if shared_colors.is_some() {
                        described_branch.colors = None;
                    }
                    if described_branch.controller.is_none() {
                        described_branch.controller = self.controller.clone();
                    }
                    if described_branch.owner.is_none() {
                        described_branch.owner = self.owner.clone();
                    }
                    if self.other {
                        described_branch.other = true;
                    }
                    // "for each Cave you control and each Cave card in your
                    // graveyard" (Gargantuan Leech): every arm of a quantified
                    // conjunctive set is itself quantified.
                    if quantified && self.has_conjunctive_set_surface() {
                        described_branch.quantified_description()
                    } else if collection == PLURAL_NUMBER && self.has_conjunctive_set_surface() {
                        // "noncreature permanents you control and noncreature
                        // cards in your graveyard" (Dragon Man, Reformed
                        // Robot): every arm of a plural conjunctive set is
                        // itself plural.
                        with_plural_number_description(|| described_branch.description())
                    } else if split_exclusion && branch_index == 0 {
                        // "up to one other target creature or another spell"
                        // (Aang): the leading arm's exclusion moves ahead of
                        // the target determiner with the rest of the split.
                        let (omitted, text) =
                            with_exclusion_split_description(|| described_branch.description());
                        if omitted {
                            EXCLUSION_OMITTED.with(|flag| flag.set(true));
                        }
                        text
                    } else {
                        described_branch.description()
                    }
                })
                .map(correct_leading_indefinite_article)
                .map(|description| {
                    // A quantified arm takes the quantifier, not an article.
                    if explicit_branch_articles
                        && !(quantified && self.has_conjunctive_set_surface())
                    {
                        ensure_indefinite_article(description)
                    } else {
                        description
                    }
                })
                .collect::<Vec<String>>();
            // "activated or triggered ability from a noncreature source"
            // (Dissonant Wave): two stack-ability branches that differ only
            // in the ability kind share one noun phrase.
            if let [left_branch, right_branch] = merged_branches.as_slice()
                && let [left, right] = branch_descriptions.as_slice()
                && shared_colors.is_none()
                && !self.has_conjunctive_set_surface()
                && self.union_connective() == ObjectFilterUnionConnective::Or
                && self.group_member_of.is_none()
                && self.same_group_as.is_none()
                && self.attached_to_object.is_none()
                && self.attached_to_player.is_none()
                && left_branch.stack_kind == Some(StackObjectKind::ActivatedAbility)
                && right_branch.stack_kind == Some(StackObjectKind::TriggeredAbility)
                && {
                    let mut left_base = left_branch.clone();
                    let mut right_base = right_branch.clone();
                    left_base.stack_kind = None;
                    right_base.stack_kind = None;
                    left_base == right_base
                }
                && left.matches("activated ability").count() == 1
                && left.replacen("activated ability", "triggered ability", 1) == *right
            {
                return left.replacen("activated ability", "activated or triggered ability", 1);
            }
            // "creature with power or toughness 1 or less" (Tetsuko Umezawa,
            // Sword of the Squeak): two branches that differ only in the
            // compared stat share one noun phrase.
            if let [left, right] = branch_descriptions.as_slice()
                && shared_colors.is_none()
                && !self.has_conjunctive_set_surface()
                && self.union_connective() == ObjectFilterUnionConnective::Or
                && self.group_member_of.is_none()
                && self.same_group_as.is_none()
                && self.attached_to_object.is_none()
                && self.attached_to_player.is_none()
                && left.matches(" power ").count() == 1
                && !left.contains("toughness")
                && left.replacen(" power ", " toughness ", 1) == *right
            {
                return left.replacen(" power ", " power or toughness ", 1);
            }
            let mut description = if self.has_conjunctive_set_surface() && quantified {
                // The quantifier repeats on each later arm.
                let arms = branch_descriptions
                    .into_iter()
                    .enumerate()
                    .map(|(index, arm)| if index == 0 { arm } else { format!("each {arm}") })
                    .collect();
                describe_conjunctive_filter_list(arms)
            } else if self.has_conjunctive_set_surface() {
                describe_conjunctive_filter_list(branch_descriptions)
            } else {
                describe_filter_union_list(
                    branch_descriptions,
                    self.union_connective(),
                    explicit_branch_articles || shared_colors.is_some(),
                )
            };
            if let Some(colors) = shared_colors {
                let colors = Color::ALL
                    .into_iter()
                    .filter(|color| colors.contains(*color))
                    .map(|color| color.name().to_string())
                    .collect();
                description = format!(
                    "{} {description}",
                    describe_filter_union_list(colors, ObjectFilterUnionConnective::Or, false)
                );
            }
            if let Some(attached_to) = &self.attached_to_object {
                description.push_str(&format!(" attached to {}", attached_host_description(attached_to)));
            }
            if let Some(attached_to_player) = &self.attached_to_player {
                description.push_str(&format!(
                    " attached to {}",
                    attached_to_player.description()
                ));
            }
            // "up to two basic land cards and/or Town cards with different
            // names" (Reach the Horizon): set-wide qualifiers on the union.
            if self.distinct_names {
                description.push_str(" with different names");
            }
            if self.distinct_mana_values {
                description.push_str(" with different mana values");
            }
            if self.distinct_powers {
                description.push_str(" with different powers");
            }
            return description;
        }

        if self == &ObjectFilter::your_ring_bearer() {
            return "your Ring-bearer".to_string();
        }

        let mut parts = Vec::new();
        let mut post_noun_qualifiers: Vec<String> = Vec::new();
        if self.text_added_from_source || self.text_added_from_stable.is_some() {
            post_noun_qualifiers.push("with text added from this card".into());
        }
        if let Some(name) = &self.named_tap_payment { post_noun_qualifiers.push(format!("as payment named \"{name}\"")); }
        for name in &self.excluded_custom_statuses { post_noun_qualifiers.push(format!("without the {name} status")); }
        for name in &self.custom_statuses {
            post_noun_qualifiers.push(format!("with the {name} status"));
        }
        if self.renowned {
            parts.push("renowned".to_string());
        }
        let append_token_after_type = self.token;
        let mut controller_suffix: Option<String> = None;
        let mut owner_suffix: Option<String> = None;
        let source_surface_text = if self.source {
            self.source_surface
                .as_ref()
                .map(source_reference_surface_text)
        } else {
            None
        };
        // "a permanent other than that creature or this Equipment" (Saw): a
        // two-object exclusion of the triggering object and this source.
        let excluded_triggering_and_source = (self.other
            && self.tagged_constraints.iter().any(|constraint| {
                constraint.relation == TaggedOpbjectRelation::IsNotTaggedObject
                    && constraint.tag.as_str() == "triggering"
            }))
        .then(|| self.source_surface.as_ref().map(source_reference_surface_text))
        .flatten();
        if self.other && excluded_triggering_and_source.is_none() {
            // `other` is semantically an exclusion of the source, but Oracle
            // expresses that relation adjectivally as "another".  The source
            // surface still matters when `source` itself is described; it
            // should not expand an ordinary trigger subject into the internal
            // phrase "... other than this permanent".
            parts.extend(exclusion_word(quantified));
        }
        if self.is_target_object {
            parts.push("target".to_string());
        }
        let has_target_tag = self.tagged_constraints.iter().any(|constraint| {
            matches!(constraint.relation, TaggedOpbjectRelation::IsTaggedObject)
                && constraint.tag.as_str().starts_with("targeted")
        });
        if has_target_tag {
            parts.push("target".to_string());
        }
        // "sacrifice the chosen creature" (Tyrannical Pitlord): an exact
        // identity link to the as-enters choice reads the same as membership.
        let has_chosen_tag = self.tagged_constraints.iter().any(|constraint| {
            matches!(
                constraint.relation,
                TaggedOpbjectRelation::IsTaggedObject | TaggedOpbjectRelation::SameObjectId
            ) && constraint.tag.as_str() == "__chosen_objects__"
        });
        if has_chosen_tag {
            parts.push("the chosen".to_string());
        }
        if self.source {
            parts.push(source_surface_text.clone().unwrap_or_else(|| {
                // A watcher bound to a declared object observes that object
                // as its own source (see [`with_watched_source_object`]).
                if watched_source_object_noun().is_some() { "that" } else { "this" }
                    .to_string()
            }));
        }
        if self.modified {
            parts.push("modified".to_string());
        }
        if self.suspected {
            parts.push(crate::keyword_forms::SUSPECTED.to_string());
        }
        if self.transformed {
            parts.push("transformed".to_string());
        }
        if self.prepared {
            parts.push("prepared".to_string());
        }
        if self.goaded {
            parts.push(crate::keyword_forms::GOADED.to_string());
        }
        if self.ring_bearer
            && (!self.card_types.is_empty()
                || !self.all_card_types.is_empty()
                || !self.subtypes.is_empty()
                || !self.all_subtypes.is_empty()
                || self.token)
        {
            post_noun_qualifiers.push("that is a Ring-bearer".to_string());
        }

        // A quantified phrase ("each", "for each") takes its determiner from
        // the quantifier, so it gets no indefinite article here.
        let has_leading_determiner = quantified
            || self.other
            || self.is_target_object
            || has_target_tag
            || has_chosen_tag
            || self.source;

        if let Some(ref ctrl) = self.controller {
            match ctrl {
                // "an opponent chooses up to two nonland permanents they
                // control" (Devastating Mastery): a referenced player who is
                // the subject of the clause controls the objects as "they".
                PlayerFilter::IteratedPlayer
                | PlayerFilter::DamagedPlayer
                | PlayerFilter::TaggedPlayer(_)
                | PlayerFilter::ControllerOf(_)
                | PlayerFilter::AliasedControllerOf(_)
                    if clause_subject_player_is(ctrl) =>
                {
                    if !has_leading_determiner {
                        parts.insert(0, "a".to_string());
                    }
                    controller_suffix = Some("they control".to_string());
                }
                PlayerFilter::You => {
                    if !has_leading_determiner {
                        parts.insert(0, "a".to_string());
                    }
                    controller_suffix = Some(
                        if past_tense_control() { "you controlled" } else { "you control" }
                            .to_string(),
                    );
                }
                PlayerFilter::NotYou => {
                    if !has_leading_determiner {
                        parts.insert(0, "a".to_string());
                    }
                    controller_suffix = Some("you don't control".to_string());
                }
                PlayerFilter::Opponent => {
                    if !has_leading_determiner {
                        parts.insert(0, "a".to_string());
                    }
                    controller_suffix = Some(
                        if past_tense_control() {
                            "an opponent controlled"
                        } else {
                            "an opponent controls"
                        }
                        .to_string(),
                    );
                }
                PlayerFilter::Any => {}
                // "creatures the active player controls" (Siren's Call,
                // Maddening Imp): Oracle scopes the active player's
                // permanents with a controller clause, never a possessive.
                PlayerFilter::Active => {
                    controller_suffix = Some("the active player controls".to_string());
                }
                PlayerFilter::EffectController => {
                    parts.push(format!("{}'s", spell_caster_reference()))
                }
                PlayerFilter::Specific(_) => parts.push("a specific player's".to_string()),
                PlayerFilter::MostLifeTied => {
                    parts.push("the player with the most life's".to_string())
                }
                PlayerFilter::LowestLifeTied => {
                    parts.push("the player with the lowest life's".to_string())
                }
                PlayerFilter::MostCardsInHand => {
                    parts.push("the player with the most cards in hand's".to_string())
                }
                PlayerFilter::CastCardTypeThisTurn(card_type) => parts.push(format!(
                    "a player who cast one or more {} spells this turn's",
                    card_type.to_string().to_ascii_lowercase()
                )),
                PlayerFilter::TurnHistory(history) => {
                    parts.push(format!("a player {}'s", history.relative_clause()))
                }
                PlayerFilter::AttackedBySourceThisTurn => {
                    parts.push(describe_possessive_player_filter(ctrl));
                }
                PlayerFilter::WasDealtDamageBySourceThisGame { .. } => {
                    parts.push(describe_possessive_player_filter(ctrl));
                }
                PlayerFilter::WasDealtCombatDamageBySourcesThisGame { .. } => {
                    parts.push(describe_possessive_player_filter(ctrl));
                }
                PlayerFilter::LostLifeThisTurn { .. } => {
                    parts.push(describe_possessive_player_filter(ctrl));
                }
                PlayerFilter::WasDealtCombatDamageByDistinctSourcesThisTurn { .. } => {
                    if !has_leading_determiner {
                        parts.insert(0, "a".to_string());
                    }
                    post_noun_qualifiers.push(format!("controlled by {}", ctrl.description()));
                }
                PlayerFilter::CardsInHandAtLeastMoreThanYou { .. } => {
                    parts.push(describe_possessive_player_filter(ctrl));
                }
                PlayerFilter::HasMoreLifeThanYou { .. } => {
                    parts.push(describe_possessive_player_filter(ctrl));
                }
                PlayerFilter::OpponentWithMoreControlledObjectsThan { .. } => {
                    parts.push(describe_possessive_player_filter(ctrl));
                }
                PlayerFilter::ControlsMost { .. } | PlayerFilter::ControlsFewestTied { .. } | PlayerFilter::OwnsMatchingObject { .. } | PlayerFilter::ControlsMatchingObject { .. } | PlayerFilter::WithMatchingAttachments { .. } | PlayerFilter::MostLifeTiedAmong { .. } | PlayerFilter::QuantityGreaterThanPlayer { .. } => {
                    parts.push(describe_possessive_player_filter(ctrl));
                }
                // "any number of target attacking creatures their opponents
                // control" (Portal Manipulator): the opponents of an
                // already-named target player.
                PlayerFilter::OpponentOf(base)
                    if matches!(
                        base.as_ref(),
                        PlayerFilter::Target(_) | PlayerFilter::AliasedTarget(_)
                    ) =>
                {
                    controller_suffix = Some("their opponents control".to_string());
                }
                PlayerFilter::OpponentOf(_)
                | PlayerFilter::PlayerToLeftOf(_)
                | PlayerFilter::MaxSpeed { .. } => {
                    parts.push(describe_possessive_player_filter(ctrl));
                }
                // A cast chooser's modes name that player ("each creature
                // that player controls", Misfortune).
                PlayerFilter::ChosenPlayer if chosen_player_reads_as_that_player() => {
                    if !has_leading_determiner {
                        parts.insert(0, "a".to_string());
                    }
                    controller_suffix = Some("that player controls".to_string());
                }
                PlayerFilter::ChosenPlayer => parts.push("the chosen player's".to_string()),
                PlayerFilter::TaggedPlayer(tag) => {
                    if !has_leading_determiner {
                        parts.insert(0, "a".to_string());
                    }
                    // "creatures enchanted player controls" (Curse of
                    // Conformity) keeps the attachment's player noun.
                    controller_suffix = Some(if tag.as_str() == "enchanted" {
                        format!("{} controls", enchanted_player_phrase())
                    } else if let Some(option) =
                        tag.as_str().strip_prefix("__player_option_choice__:")
                    {
                        // "creatures controlled by players who chose war"
                        format!("controlled by players who chose {option}")
                    } else {
                        "that player controls".to_string()
                    });
                }
                PlayerFilter::Teammate => parts.push("a teammate's".to_string()),
                // "target creature the player to your left controls".
                PlayerFilter::PlayerToYourLeft | PlayerFilter::OpponentToYourLeft | PlayerFilter::PlayerToYourRight | PlayerFilter::Monarch => {
                    if !has_leading_determiner {
                        parts.insert(0, "a".to_string());
                    }
                    controller_suffix = Some(format!("{} controls", describe_player_filter(ctrl)));
                }
                PlayerFilter::Defending => {
                    if !has_leading_determiner {
                        parts.insert(0, "a".to_string());
                    }
                    // "defending player chooses an untapped creature they
                    // control" (Crashing Boars): the clause's own subject.
                    controller_suffix = Some(if clause_subject_player_is(&PlayerFilter::Defending) {
                        "they control".to_string()
                    } else {
                        format!("{} controls", defending_player_noun())
                    });
                }
                PlayerFilter::Attacking => parts.push("an attacking player's".to_string()),
                PlayerFilter::DamagedPlayer => {
                    if !has_leading_determiner {
                        parts.insert(0, "a".to_string());
                    }
                    controller_suffix = Some("that player controls".to_string());
                }
                PlayerFilter::IteratedPlayer => {
                    if !has_leading_determiner {
                        parts.insert(0, "a".to_string());
                    }
                    controller_suffix = Some(if iterated_player_reads_as_pronoun() {
                        "they control".to_string()
                    } else {
                        "that player controls".to_string()
                    })
                }
                PlayerFilter::TargetPlayerOrControllerOfTarget => {
                    if !has_leading_determiner {
                        parts.insert(0, "a".to_string());
                    }
                    controller_suffix =
                        Some("that player or that object's controller controls".to_string())
                }
                PlayerFilter::TargetPlayerOrRelatedPlayerOfTarget(relation) => {
                    if !has_leading_determiner {
                        parts.insert(0, "a".to_string());
                    }
                    controller_suffix = Some(format!(
                        "that player or that object's {} controls",
                        relation.noun()
                    ))
                }
                PlayerFilter::Excluding { .. } if ctrl.is_your_team() => {
                    if !has_leading_determiner {
                        parts.insert(0, "a".to_string());
                    }
                    controller_suffix = Some("your team controls".to_string());
                }
                PlayerFilter::Excluding { base, excluded }
                    if matches!(base.as_ref(), PlayerFilter::Any)
                        && matches!(
                            excluded.as_ref(),
                            PlayerFilter::ControllerOf(ObjectRef::Tagged(_) | ObjectRef::Target)
                        ) =>
                {
                    if !has_leading_determiner {
                        parts.insert(0, "a".to_string());
                    }
                    controller_suffix = Some("another player controls".to_string());
                }
                PlayerFilter::Excluding { .. } => {
                    parts.push(describe_possessive_player_filter(ctrl));
                }
                // A target restriction checked "as you activate this
                // ability" names the announced player target; a later
                // object target restricted to it reads "that player
                // controls" (Keeper of the Dead).
                PlayerFilter::Target(inner)
                    if matches!(
                        inner.as_ref(),
                        PlayerFilter::OpponentWithMoreControlledObjectsThan {
                            as_you_activate: true,
                            ..
                        }
                    ) =>
                {
                    if !has_leading_determiner {
                        parts.insert(0, "a".to_string());
                    }
                    controller_suffix = Some("that player controls".to_string());
                }
                PlayerFilter::Target(inner) if player_target_already_named(inner) => {
                    if !has_leading_determiner {
                        parts.insert(0, "a".to_string());
                    }
                    controller_suffix = Some("that player controls".to_string());
                }
                PlayerFilter::Target(inner) => {
                    if !has_leading_determiner {
                        parts.insert(0, "a".to_string());
                    }
                    let inner_desc = describe_player_filter(inner.as_ref());
                    let target_kind = inner_desc
                        .strip_prefix("a ")
                        .or_else(|| inner_desc.strip_prefix("an "))
                        .unwrap_or(&inner_desc);
                    controller_suffix = Some(format!("target {target_kind} controls"));
                }
                PlayerFilter::AliasedTarget(_) => {
                    if !has_leading_determiner {
                        parts.insert(0, "a".to_string());
                    }
                    // "Target opponent exiles a creature they control" (Blot
                    // Out): the targeted player is the clause's own subject.
                    controller_suffix = Some(if clause_subject_player_names(ctrl) {
                        "they control".to_string()
                    } else {
                        "that player controls".to_string()
                    });
                }
                PlayerFilter::ControllerOf(_) => {
                    if !has_leading_determiner {
                        parts.insert(0, "a".to_string());
                    }
                    controller_suffix = Some("its controller controls".to_string());
                }
                PlayerFilter::OwnerOf(_) => parts.push("an owner's".to_string()),
                // "all tokens that player controls" (Legions to Ashes): an
                // aliased controller reads as a control relation, like an
                // aliased target player.
                PlayerFilter::AliasedControllerOf(_) => {
                    if !has_leading_determiner {
                        parts.insert(0, "a".to_string());
                    }
                    controller_suffix = Some("that player controls".to_string());
                }
                PlayerFilter::AliasedOwnerOf(_) => parts.push("that player's".to_string()),
            }
        }
        // The referenced controller is the subject of the clause (see
        // [`with_reflexive_controller`]): "exiles a creature they control".
        if reflexive_controller.0
            && controller_suffix.as_deref() == Some("that player controls")
        {
            controller_suffix = Some("they control".to_string());
        }

        // "target creature you cast this turn" (Cycle of Life): a permanent
        // whose spell its controller cast this turn.
        let you_cast_this_turn = self.cast_this_turn
            && self.cast_by == Some(PlayerFilter::You)
            && self.zone != Some(Zone::Stack);
        if you_cast_this_turn {
            post_noun_qualifiers.push("you cast this turn".to_string());
        } else if let Some(cast_by) = &self.cast_by {
            post_noun_qualifiers.push(format!("cast by {}", describe_player_filter(cast_by)));
        }
        if let Some(zone) = self.excluded_cast_origin_zone {
            let origin = match zone {
                Zone::Hand => "its owner's hand".to_string(),
                Zone::Graveyard => "a graveyard".to_string(),
                Zone::Library => "a library".to_string(),
                Zone::Exile => "exile".to_string(),
                Zone::Command => "the command zone".to_string(),
                Zone::Battlefield => "the battlefield".to_string(),
                Zone::Stack => "the stack".to_string(),
                Zone::Ante => "ante".to_string(),
                Zone::OutsideGame => "outside the game".to_string(),
            };
            let origin = match self.excluded_cast_zone_owner {
                Some(CastZoneOwner::You) => format!("your {zone}"),
                Some(CastZoneOwner::Caster) => format!("its caster's {zone}"),
                Some(CastZoneOwner::ObjectOwner) => format!("its owner's {zone}"),
                None => origin,
            };
            post_noun_qualifiers.push(format!("that wasn't cast from {origin}"));
        }
        if self.spell_copy {post_noun_qualifiers.push("that is a copy".to_string());}
        if let Some(label) = &self.cast_paid_label {
            post_noun_qualifiers.push(format!("cast for its {} cost", label.display_label().to_ascii_lowercase()));
        }
        if self.not_cast {
            post_noun_qualifiers.push("that wasn't cast".to_string());
        }
        if self.cast_this_turn && !you_cast_this_turn {
            post_noun_qualifiers.push("cast this turn".to_string());
        }
        if self.first_spell_cast_each_turn {
            post_noun_qualifiers.push("first spell cast each turn".to_string());
        }
        if self.shares_color_with_last_spell_cast_this_turn {
            post_noun_qualifiers
                .push("that share a color with the spell most recently cast this turn".to_string());
        }
        if let Some(minimum) = self.spell_cast_minimum_each_turn {
            post_noun_qualifiers.push(format!(
                "with matching cast ordinal at least {minimum} this turn"
            ));
        }
        if let Some(ordinal) = self.spell_cast_ordinal_each_turn {
            let word = match ordinal {
                1 => "first".to_string(),
                2 => "second".to_string(),
                3 => "third".to_string(),
                other => format!("{other}th"),
            };
            post_noun_qualifiers.push(format!("{word} spell cast each turn"));
        }
        if let Some(source_filter) = &self.mana_from_source_spent_to_cast {
            post_noun_qualifiers.push(format!(
                "that mana from {} was spent to cast",
                ensure_indefinite_article(source_filter.description())
            ));
        }

        let owner_conveyed_by_zone = matches!(
            self.zone,
            Some(Zone::Graveyard | Zone::Hand | Zone::Library | Zone::Exile | Zone::Command)
        ) && !self.foretold
            && !self.warped
            && !self.has_owner_before_zone_surface();
        if !owner_conveyed_by_zone && let Some(ref owner) = self.owner {
            if controller_suffix.is_none() && !has_leading_determiner {
                parts.insert(0, "a".to_string());
            }
            owner_suffix = Some(match owner {
                PlayerFilter::You => "you own".to_string(),
                PlayerFilter::NotYou => "you don't own".to_string(),
                PlayerFilter::Opponent => "an opponent owns".to_string(),
                PlayerFilter::Any => "a player owns".to_string(),
                PlayerFilter::Active => "the active player owns".to_string(),
                PlayerFilter::EffectController => format!("{} owns", spell_caster_reference()),
                PlayerFilter::Specific(_) => "that player owns".to_string(),
                PlayerFilter::MostLifeTied => {
                    "the player with the most life or tied for most life owns".to_string()
                }
                PlayerFilter::LowestLifeTied => {
                    "the player with the lowest life or tied for lowest life owns".to_string()
                }
                PlayerFilter::MostCardsInHand => {
                    "the player who has the most cards in hand owns".to_string()
                }
                PlayerFilter::CastCardTypeThisTurn(card_type) => format!(
                    "a player who cast one or more {} spells this turn owns",
                    card_type.to_string().to_ascii_lowercase()
                ),
                PlayerFilter::TurnHistory(history) => {
                    format!("a player {} owns", history.relative_clause())
                }
                PlayerFilter::AttackedBySourceThisTurn => {
                    format!("{} owns", describe_player_filter(owner))
                }
                PlayerFilter::WasDealtDamageBySourceThisGame { .. } => {
                    format!("{} owns", describe_player_filter(owner))
                }
                PlayerFilter::WasDealtCombatDamageBySourcesThisGame { .. } => {
                    format!("{} owns", describe_player_filter(owner))
                }
                PlayerFilter::LostLifeThisTurn { .. } => {
                    format!("{} owns", describe_player_filter(owner))
                }
                PlayerFilter::WasDealtCombatDamageByDistinctSourcesThisTurn { .. } => {
                    format!("{} owns", describe_player_filter(owner))
                }
                PlayerFilter::CardsInHandAtLeastMoreThanYou { .. } => {
                    format!("{} owns", describe_player_filter(owner))
                }
                PlayerFilter::HasMoreLifeThanYou { .. } => {
                    format!("{} owns", describe_player_filter(owner))
                }
                PlayerFilter::OpponentWithMoreControlledObjectsThan { .. } => {
                    format!("{} owns", describe_player_filter(owner))
                }
                PlayerFilter::ControlsMost { .. } | PlayerFilter::ControlsFewestTied { .. } | PlayerFilter::OwnsMatchingObject { .. } | PlayerFilter::ControlsMatchingObject { .. } | PlayerFilter::WithMatchingAttachments { .. } | PlayerFilter::MostLifeTiedAmong { .. } | PlayerFilter::QuantityGreaterThanPlayer { .. } => {
                    format!("{} owns", describe_player_filter(owner))
                }
                PlayerFilter::OpponentOf(_)
                | PlayerFilter::PlayerToLeftOf(_)
                | PlayerFilter::MaxSpeed { .. } => {
                    format!("{} owns", describe_player_filter(owner))
                }
                PlayerFilter::ChosenPlayer => "the chosen player owns".to_string(),
                PlayerFilter::TaggedPlayer(_) => "that player owns".to_string(),
                PlayerFilter::Teammate => "a teammate owns".to_string(),
                PlayerFilter::PlayerToYourLeft | PlayerFilter::OpponentToYourLeft | PlayerFilter::PlayerToYourRight | PlayerFilter::Monarch => {
                    format!("{} owns", describe_player_filter(owner))
                }
                PlayerFilter::Defending => format!("{} owns", defending_player_noun()),
                PlayerFilter::Attacking => "an attacking player owns".to_string(),
                PlayerFilter::DamagedPlayer => "that player owns".to_string(),
                PlayerFilter::IteratedPlayer if iterated_player_reads_as_pronoun() => {
                    "they own".to_string()
                }
                PlayerFilter::IteratedPlayer => "that player owns".to_string(),
                PlayerFilter::TargetPlayerOrControllerOfTarget => {
                    "that player or that object's controller owns".to_string()
                }
                PlayerFilter::TargetPlayerOrRelatedPlayerOfTarget(relation) => {
                    format!("that player or that object's {} owns", relation.noun())
                }
                // "a spell they don't own": every owner except the player the
                // surrounding clause is about.
                PlayerFilter::Excluding { base, excluded }
                    if matches!(base.as_ref(), PlayerFilter::Any)
                        && matches!(excluded.as_ref(), PlayerFilter::IteratedPlayer) =>
                {
                    "they don't own".to_string()
                }
                PlayerFilter::Excluding { .. } => {
                    format!("{} owns", describe_player_filter(owner))
                }
                PlayerFilter::Target(inner) => {
                    format!("target {} owns", describe_player_filter(inner.as_ref()))
                }
                PlayerFilter::AliasedTarget(_) => "that player owns".to_string(),
                PlayerFilter::ControllerOf(_) => "that object's controller owns".to_string(),
                PlayerFilter::OwnerOf(_) => "that object's owner owns".to_string(),
                PlayerFilter::AliasedOwnerOf(_) | PlayerFilter::AliasedControllerOf(_) => {
                    "that player owns".to_string()
                }
            });
        }

        if self.nontoken && !self.has_explicit_card_noun() {
            parts.push("nontoken".to_string());
        }
        if let Some(face_down) = self.face_down {
            parts.push(if face_down {
                "face-down".to_string()
            } else {
                "face-up".to_string()
            });
        }
        if self.foretold {
            parts.push(crate::keyword_forms::FORETOLD.to_string());
        }
        if self.warped {
            parts.push(crate::keyword_forms::WARPED.to_string());
        }
        if let Some(colors) = self.required_colors {
            let mut color_words = Vec::new();
            if colors.contains(Color::White) {
                color_words.push("white");
            }
            if colors.contains(Color::Blue) {
                color_words.push("blue");
            }
            if colors.contains(Color::Black) {
                color_words.push("black");
            }
            if colors.contains(Color::Red) {
                color_words.push("red");
            }
            if colors.contains(Color::Green) {
                color_words.push("green");
            }
            if !color_words.is_empty() {
                parts.push(format!("both {}", color_words.join(" and ")));
            }
        } else if let Some(colors) = self.colors {
            if colors.contains_all(Color::ALL.into_iter().collect::<ColorSet>()) {
                if self.union_surface.relative_one_or_more_colors() {
                    let plural = self.union_surface.plural_object_noun()
                        || PLURAL_OBJECT_NOUN_AGREEMENT.with(std::cell::Cell::get);
                    post_noun_qualifiers.push(
                        if plural { "that are one or more colors" } else { "that's one or more colors" }
                            .to_string(),
                    );
                } else {
                    parts.push("colored".to_string());
                }
            } else {
                let mut color_words = Vec::new();
                if colors.contains(Color::White) {
                    color_words.push("white");
                }
                if colors.contains(Color::Blue) {
                    color_words.push("blue");
                }
                if colors.contains(Color::Black) {
                    color_words.push("black");
                }
                if colors.contains(Color::Red) {
                    color_words.push("red");
                }
                if colors.contains(Color::Green) {
                    color_words.push("green");
                }
                // Two-color pairs read in their color-wheel order: "green or
                // white", "red or white", "green or blue".
                if matches!(
                    color_words.as_slice(),
                    ["white", "green"] | ["white", "red"] | ["blue", "green"]
                ) {
                    color_words.swap(0, 1);
                }
                if !color_words.is_empty() {
                    parts.push(describe_filter_union_list(
                        color_words.into_iter().map(str::to_string).collect(),
                        self.union_connective(),
                        false,
                    ));
                }
            }
        }
        if self.chosen_color {
            post_noun_qualifiers.push("of the chosen color".to_string());
        }
        if let Some(card_name) = &self.colors_chosen_while_drafting_named {
            post_noun_qualifiers.push(format!(
                "that's one or more of the colors chosen as you drafted cards named {card_name}"
            ));
        }
        if let Some(sticker) = self.sticker {
            let sticker = match sticker {
                KeywordActionKind::ArtSticker => "an art sticker",
                KeywordActionKind::AbilitySticker => "an ability sticker",
                KeywordActionKind::PowerToughnessSticker => "a power and toughness sticker",
                KeywordActionKind::NameSticker => "a name sticker",
                _ => "a sticker",
            };
            post_noun_qualifiers.push(format!("with {sticker} on it"));
        }
        if self.chosen_land_type {
            post_noun_qualifiers.push("of the chosen land type".to_string());
        }
        if self.has_basic_land_type {
            post_noun_qualifiers.push("with a basic land type".to_string());
        }
        if self.has_nonbasic_land_type {
            post_noun_qualifiers.push("with a nonbasic land type".to_string());
        }
        // Chosen-quality back-references follow the controller suffix in
        // oracle order ("creatures you control of the chosen type") — but
        // only when there IS one; zone qualifiers ("cards of that type from
        // their graveyard") keep the chosen phrase next to the noun.
        let defer_chosen_qualifiers = controller_suffix.is_some() || owner_suffix.is_some();
        let mut chosen_trailing_qualifiers: Vec<String> = Vec::new();
        if self.chosen_creature_type {
            let qualifier = if self.has_chosen_type_this_way_surface() {
                "of a type chosen this way"
            } else if self.union_surface.chosen_type_anaphor() {
                "of that type"
            } else {
                "of the chosen type"
            };
            if defer_chosen_qualifiers {
                chosen_trailing_qualifiers.push(qualifier.to_string());
            } else {
                post_noun_qualifiers.push(qualifier.to_string());
            }
        }
        if self.chosen_card_type {
            if defer_chosen_qualifiers {
                chosen_trailing_qualifiers.push("of the chosen type".to_string());
            } else {
                post_noun_qualifiers.push("of the chosen type".to_string());
            }
        }
        if let Some(set_name) = &self.name_originally_printed_in_set {
            post_noun_qualifiers.push(format!(
                "with a name originally printed in the {set_name} expansion"
            ));
        }
        if self.nameless {
            post_noun_qualifiers.push(
                if self.union_surface.plural_object_noun() {
                    "that don't have a name"
                } else {
                    "that doesn't have a name"
                }
                .to_string(),
            );
        }
        if let Some(card_name) = &self.creature_types_noted_while_drafting_named {
            post_noun_qualifiers.push(format!("of a type you noted for cards named {card_name}"));
        }
        if let Some(sector) = self.sector {
            post_noun_qualifiers.push(sector.description());
        }
        if let Some(owner)=&self.name_noted_for {
            let actor=match owner.base(){ChooseSpec::Source=>"this permanent".into(),ChooseSpec::Tagged(_)=>"that permanent".into(),ChooseSpec::SpecificObject(id)=>format!("object {}",id.0),_=>"the referenced permanent".into()};
            post_noun_qualifiers.push(format!("with a name noted for {actor}"));
        }
        if let Some(card_name) = &self.name_noted_while_drafting_named {
            post_noun_qualifiers.push(format!("with a name you noted for cards named {card_name}"));
        }
        if let Some(relation)=&self.related_exile_anchor {
            let host=match relation.host.base(){crate::ChooseSpec::Source=>"this permanent".to_string(),crate::ChooseSpec::Tagged(_)=>"the referenced permanent".to_string(),crate::ChooseSpec::All(filter)|crate::ChooseSpec::Object(filter)=>filter.description(),_=>"the exact referenced host".to_string()};
            post_noun_qualifiers.push(format!("linked to {host} under the {} relationship",relation.relationship));
        }
        if let Some(relation)=&self.related_exile_members {
            post_noun_qualifiers.push(format!("with a number of {} linked under the {} relationship {}",relation.filter.description(),relation.relationship,describe_comparison(&relation.count)));
        }
        if let Some(boundary)=&self.library_boundary {
            post_noun_qualifiers.push(format!("among the {} {:?} cards of its owner's library",if boundary.from_top{"top"}else{"bottom"},boundary.count));
        }
        if let Some(card_name) = &self.exiled_with_cards_named {
            post_noun_qualifiers.push(format!("you exiled with cards named {card_name}"));
        }
        if self.excluded_chosen_creature_type || self.excluded_any_chosen_creature_type {
            let qualifier = if self.has_chosen_type_this_way_surface() {
                "that aren't of a type chosen this way"
            } else if SINGULAR_OBJECT_NOUN_AGREEMENT.with(std::cell::Cell::get) {
                "that isn't of the chosen type"
            } else {
                "that aren't of the chosen type"
            };
            if defer_chosen_qualifiers {
                chosen_trailing_qualifiers.push(qualifier.to_string());
            } else {
                post_noun_qualifiers.push(qualifier.to_string());
            }
        }
        if !self.no_shared_creature_types_with.is_empty() {
            let comparison = self
                .no_shared_creature_types_with
                .iter()
                .map(|filter| ensure_indefinite_article(filter.description()))
                .collect::<Vec<_>>()
                .join(" or ");
            post_noun_qualifiers.push(format!(
                "that doesn't share a creature type with {comparison}"
            ));
        }
        for relation in &self.characteristic_relations {
            if relation.kind == ObjectCharacteristicRelationKind::HasUnrepresentedSubtype {
                let families=relation.characteristics.iter().filter_map(|kind|match kind { ObjectCharacteristic::Subtype(family)=>Some(family.type_phrase()),_=>None }).collect::<Vec<_>>().join(" or ");
                post_noun_qualifiers.push(format!("that has a {families} no {} has",relation.comparison_description()));
                continue;
            }
            if relation.characteristics == [ObjectCharacteristic::Name] {
                let phrase = match relation.kind {
                    ObjectCharacteristicRelationKind::HasUnrepresentedSubtype => unreachable!("subtype relation rendered above"),
                    ObjectCharacteristicRelationKind::SharesAny => "with the same name as",
                    ObjectCharacteristicRelationKind::SharesNone => {
                        "that doesn't have the same name as"
                    }
                };
                post_noun_qualifiers
                    .push(format!("{phrase} {}", relation.comparison_description()));
                continue;
            }
            let characteristics = relation
                .characteristics
                .iter()
                .map(|characteristic| characteristic.sharing_phrase())
                .collect::<Vec<_>>()
                .join(" or ");
            let verb = match relation.kind {
                ObjectCharacteristicRelationKind::HasUnrepresentedSubtype => unreachable!("subtype relation rendered above"),
                ObjectCharacteristicRelationKind::SharesAny => "shares",
                ObjectCharacteristicRelationKind::SharesNone => "doesn't share",
            };
            post_noun_qualifiers.push(format!(
                "that {verb} {characteristics} with {}",
                relation.comparison_description()
            ));
        }
        if self.shares_creature_type_with_source {
            post_noun_qualifiers.push("that shares a creature type with this creature".to_string());
        }
        for constraint in &self.tagged_constraints {
            match constraint.relation {
                TaggedOpbjectRelation::IsTaggedObject
                | TaggedOpbjectRelation::SameObjectId
                | TaggedOpbjectRelation::IsTaggedObjectSacrificedAsSourceEntered => {
                    match constraint.tag.as_str() {
                        tag if tag.starts_with("source_collection:") => {
                            post_noun_qualifiers.push(format!("from the {} collection", &tag["source_collection:".len()..]));
                        }
                        "it" => parts.push("that".to_string()),
                        "enchanted" => parts.push("enchanted".to_string()),
                        "equipped" => parts.push("equipped".to_string()),
                        "fortified" => parts.push("fortified".to_string()),
                        "convoked_this_spell" => {
                            let referent = match self.convoked_referent_surface() {
                                1 => "it",
                                2 => "this creature",
                                _ => "this spell",
                            };
                            post_noun_qualifiers.push(format!("that convoked {referent}"));
                        }
                        "improvised_this_spell" => {
                            post_noun_qualifiers.push("that improvised this spell".to_string());
                        }
                        "crewed_it_this_turn" => {
                            post_noun_qualifiers.push("that crewed it this turn".to_string());
                        }
                        "saddled_it_this_turn" => {
                            post_noun_qualifiers.push("that saddled it this turn".to_string());
                        }
                        // "choose up to that many creatures tapped this way"
                        // (Suppression Ray): the record of what a "tap all"
                        // actually tapped.
                        "__tapped_this_way_result__" => {
                            post_noun_qualifiers.push("tapped this way".to_string());
                        }
                        // "the number of Goblins it devoured" (Voracious
                        // Dragon): the permanents its devour sacrificed.
                        tag if tag == crate::tag::SOURCE_DEVOURED_TAG => {
                            post_noun_qualifiers.push("it devoured".to_string());
                        }
                        tag if tag == crate::SOURCE_EXILED_TAG
                            && self.has_craft_material_reference() =>
                        {
                            // CR 702.167c: the craft materials stay linked
                            // to the permanent the craft returned.
                            parts.push("exiled".to_string());
                            post_noun_qualifiers.push("used to craft it".to_string());
                        }
                        tag if tag == crate::SOURCE_EXILED_TAG => {
                            post_noun_qualifiers.push(format!("exiled with {}", this_perm()));
                        }
                        tag if tag == crate::tag::EXILED_BY_YOU_TAG => {
                            post_noun_qualifiers.push("you exiled".to_string());
                        }
                        tag if tag == crate::tag::SOURCE_EXILED_BY_YOU_TAG => {
                            post_noun_qualifiers.push(format!("you exiled with {}", this_perm()));
                        }
                        tag if tag == crate::tag::SOURCE_EXILED_BY_YOU_THIS_TURN_TAG => {
                            post_noun_qualifiers
                                .push(format!("you exiled with {} this turn", this_perm()));
                        }
                        _ => {}
                    }
                }
                TaggedOpbjectRelation::IsNotTaggedObject
                    if constraint.tag.as_str().starts_with("tap_cost_") =>
                {
                    // "Target creature other than the creature tapped this
                    // way" (Veteran's Voice): excludes the cost's tapped object.
                    post_noun_qualifiers
                        .push("other than the creature tapped this way".to_string());
                }
                TaggedOpbjectRelation::IsNotTaggedObject
                    if constraint.tag.as_str() == crate::tag::PRIOR_PROCESS_CHOICES_TAG =>
                {
                    // A repeated process's later rounds exclude earlier
                    // rounds' choices; the enclosing "repeat this process
                    // except that ..." clause spells that exclusion, and the
                    // first round chooses "a card", not "another card".
                }
                TaggedOpbjectRelation::IsNotTaggedObject
                    if !self.other
                        && matches!(constraint.tag.as_str(), "enchanted" | "equipped") =>
                {
                    // "a creature of their choice other than enchanted
                    // creature" (Sporogenic Infection): the excluded object
                    // is the source's attachment, not the source itself, so
                    // "another" would name the wrong exclusion.
                    post_noun_qualifiers.push(format!(
                        "other than {} creature",
                        constraint.tag.as_str()
                    ));
                }
                TaggedOpbjectRelation::IsNotTaggedObject
                    if constraint.tag.as_str() == "triggering"
                        && excluded_triggering_and_source.is_some() =>
                {
                    let source = excluded_triggering_and_source.as_deref().unwrap_or_default();
                    post_noun_qualifiers.push(format!("other than that creature or {source}"));
                }
                TaggedOpbjectRelation::IsNotTaggedObject => {
                    // `other` already spells this exclusion adjectivally. The
                    // tagged form carries the executable identity, so naming
                    // both would read "another other creature".
                    if !self.other && !parts.iter().any(|part| part == "other") {
                        // A leading indefinite article fuses with the
                        // exclusion: "another creature card", not "an other".
                        if parts.last().is_some_and(|part| part == "a" || part == "an") {
                            parts.pop();
                            parts.extend(exclusion_word(quantified));
                        } else {
                            parts.extend(exclusion_word(true));
                        }
                    }
                }
                TaggedOpbjectRelation::SameNameAsTagged => {
                    if constraint.tag.as_str() == crate::SOURCE_EXILED_TAG {
                        post_noun_qualifiers.push(
                            format!("with the same name as a card exiled with {}", this_perm()),
                        );
                    } else if constraint.tag.as_str() == "__chosen_name__"
                        && self.same_name_antecedent_surface().is_none()
                    {
                        // "Choose a card name ... all cards with the chosen
                        // name" (Tamiyo, Collector of Tales): the antecedent
                        // is the chosen name, not an object.
                        post_noun_qualifiers.push("with the chosen name".to_string());
                    } else {
                        let antecedent = self
                            .same_name_antecedent_surface()
                            .map(|surface| {
                                if constraint.tag.as_str() == crate::SOURCE_OBJECT_TAG {
                                    surface.source_phrase()
                                } else {
                                    surface.phrase()
                                }
                            })
                            .unwrap_or_else(|| match constraint.tag.as_str() {
                                // The implicit object tag is established by choosing or revealing
                                // a card. Keeping the lexical kind avoids an ambiguous pronoun
                                // across a following search through multiple zones.
                                "__it__" => "that card",
                                crate::SOURCE_OBJECT_TAG => source_self_reference("this source"),
                                // A triggering spell is commonly followed by a same-name search or
                                // graveyard count. Battlefield trigger subjects remain permanents.
                                "triggering" if self.zone != Some(Zone::Battlefield) => {
                                    "that spell"
                                }
                                crate::SPELLS_CAST_THIS_TURN_TAG => {
                                    "a spell that was cast this turn"
                                }
                                _ => "it",
                            });
                        let qualifier = if antecedent == "it"
                            && let Some(override_qualifier) = same_name_pronoun_qualifier()
                        {
                            override_qualifier
                        } else {
                            format!("with the same name as {antecedent}")
                        };
                        post_noun_qualifiers.push(qualifier);
                    }
                }
                TaggedOpbjectRelation::OtherChosenNameThanTagged => {
                    post_noun_qualifiers.push("with the other chosen name".to_string());
                }
                TaggedOpbjectRelation::DifferentNameFromTagged => {
                    if let Some(surface) = self.same_name_antecedent_surface() {
                        let antecedent = if constraint.tag.as_str() == crate::SOURCE_OBJECT_TAG {
                            surface.source_phrase()
                        } else {
                            surface.phrase()
                        };
                        post_noun_qualifiers
                            .push(format!("with a different name than {antecedent}"));
                    } else {
                        post_noun_qualifiers
                            .push("with a different name from those objects".to_string());
                    }
                }
                TaggedOpbjectRelation::SameControllerAsTagged => {
                    post_noun_qualifiers.push("controlled by its controller".to_string());
                }
                TaggedOpbjectRelation::SameManaValueAsTagged => {
                    if let Some(surface) = self.additional_cost_object_surface() {
                        post_noun_qualifiers.push(format!(
                            "with the same mana value as {}",
                            surface.description()
                        ));
                    } else if constraint.tag.as_str().starts_with("sacrifice_cost_") {
                        post_noun_qualifiers.push(
                            "with the same mana value as the sacrificed creature".to_string(),
                        );
                    } else if constraint.tag.as_str() == "triggering"
                        && self.zone != Some(Zone::Battlefield)
                    {
                        // "spells with the same mana value as that spell"
                        // (Living Breakthrough): as with a same-name
                        // relation, a triggering spell is "that spell".
                        post_noun_qualifiers
                            .push("with the same mana value as that spell".to_string());
                    } else if constraint.tag.as_str() == "triggering"
                        && triggering_object_is_spell()
                    {
                        // "destroy all permanents with that spell's mana
                        // value" (Celestial Kirin): a cast trigger's object
                        // is the spell.
                        post_noun_qualifiers.push("with that spell's mana value".to_string());
                    } else {
                        post_noun_qualifiers.push("with the same mana value as it".to_string());
                    }
                }
                TaggedOpbjectRelation::SameManaValueAsAnotherTagged => {
                    post_noun_qualifiers
                        .push("with the same mana value as another tagged object".to_string());
                }
                TaggedOpbjectRelation::ManaValueLteTagged => {
                    if self.union_surface.equal_or_lesser_mana_value()
                        && constraint.tag.as_str() != "triggering"
                    {
                        post_noun_qualifiers.push("with equal or lesser mana value".to_string());
                    } else if constraint.tag.as_str() == "triggering" {
                        post_noun_qualifiers
                            .push("with equal or lesser mana value than that spell".to_string());
                    } else if let Some(noun) = tagged_object_noun(constraint.tag.as_str()) {
                        post_noun_qualifiers.push(format!(
                            "with mana value less than or equal to that {noun}'s mana value"
                        ));
                    } else {
                        post_noun_qualifiers.push(
                            "with mana value less than or equal to its mana value".to_string(),
                        );
                    }
                }
                TaggedOpbjectRelation::ManaValueLtTagged => {
                    post_noun_qualifiers.push(
                        if comparand_is_implicit() {
                            "with lesser mana value"
                        } else {
                            "with lesser mana value than it"
                        }
                        .to_string(),
                    );
                }
                TaggedOpbjectRelation::SharesColorWithTagged => {
                    if let Some(surface) = self.additional_cost_object_surface() {
                        post_noun_qualifiers.push(format!(
                            "that shares a color with {}",
                            surface.description()
                        ));
                    } else {
                        post_noun_qualifiers.push("that shares a color with it".to_string());
                    }
                }
                TaggedOpbjectRelation::SharesMostCommonPermanentColor => {
                    post_noun_qualifiers.push(
                        "that shares a color with the most common color among all permanents or a color tied for most common"
                            .to_string(),
                    );
                }
                TaggedOpbjectRelation::SharesSubtypeWithTagged => {
                    if let Some(surface) = self.additional_cost_object_surface() {
                        post_noun_qualifiers.push(format!(
                            "that shares a creature type with {}",
                            surface.description()
                        ));
                    } else {
                        // A plural noun agrees: "creatures you control that
                        // share a creature type with it" (Mana Echoes).
                        post_noun_qualifiers.push(
                            if self.union_surface.plural_object_noun()
                                || PLURAL_OBJECT_NOUN_AGREEMENT.with(std::cell::Cell::get)
                            {
                                "that share a creature type with it"
                            } else {
                                "that shares a creature type with it"
                            }
                            .to_string(),
                        );
                    }
                }
                TaggedOpbjectRelation::SharesSubtypeWithEachTagged => {
                    post_noun_qualifiers.push(
                        "that shares a creature type with each creature tapped this way"
                            .to_string(),
                    );
                }
                TaggedOpbjectRelation::SharesCardType => {
                    if let Some(surface) = self.shared_type_antecedent_surface() {
                        post_noun_qualifiers.push(format!("that shares a card type with {}", surface.phrase()));
                        continue;
                    }
                    if constraint.tag.as_str() == crate::SOURCE_EXILED_TAG {
                        post_noun_qualifiers.push(
                            format!("that shares a card type with a card exiled with {}", this_perm()),
                        );
                        continue;
                    }
                    if let Some(surface) = self.additional_cost_object_surface() {
                        post_noun_qualifiers.push(format!(
                            "that shares a card type with {}",
                            surface.description()
                        ));
                        continue;
                    }
                    if constraint.tag.as_str().starts_with("sacrificed_")
                        || constraint.tag.as_str().starts_with("sacrifice_cost_")
                    {
                        post_noun_qualifiers.push(
                            "that shares a card type with the sacrificed permanent".to_string(),
                        );
                        continue;
                    }
                    // The source of the cycling ability whose draw is being
                    // replaced (or whose cycle triggered): "the cycled card".
                    if constraint.tag.as_str() == "triggering_source" {
                        post_noun_qualifiers
                            .push("that shares a card type with the cycled card".to_string());
                        continue;
                    }
                    post_noun_qualifiers.push("that shares a card type with it".to_string());
                }
                TaggedOpbjectRelation::SharesPermanentType => {
                    if let Some(surface) = self.additional_cost_object_surface() {
                        post_noun_qualifiers.push(format!(
                            "that shares a permanent type with {}",
                            surface.description()
                        ));
                    } else {
                        post_noun_qualifiers
                            .push("that shares a permanent type with it".to_string());
                    }
                }
                TaggedOpbjectRelation::AttachedToTaggedObject => {
                    post_noun_qualifiers.push("attached to it".to_string());
                }
                TaggedOpbjectRelation::WasAttachedToTaggedObject => {
                    post_noun_qualifiers.push("that was attached to it".to_string());
                }
                TaggedOpbjectRelation::WasHostOfTaggedObject => {
                    post_noun_qualifiers.push("it was attached to".to_string());
                }
                TaggedOpbjectRelation::SameNameAsTaggedChosenByOwner => {
                    post_noun_qualifiers.push("with the name its owner chose".to_string());
                }
                TaggedOpbjectRelation::SharesNoCardTypeWithTagged => {
                    post_noun_qualifiers.push("of the other type".to_string());
                }
                TaggedOpbjectRelation::WasDealtDamageByTaggedThisTurn => {
                    post_noun_qualifiers.push("dealt damage by it this turn".to_string());
                }
                TaggedOpbjectRelation::CouldBeEnchantedByTagged => {
                    post_noun_qualifiers.push("it can enchant".to_string());
                }
                TaggedOpbjectRelation::DealtDamageToTaggedThisTurn { combat_only } => {
                    post_noun_qualifiers.push(if combat_only {
                        "that dealt combat damage to it this turn"
                    } else { "that dealt damage to it this turn" }.to_string());
                }
                TaggedOpbjectRelation::SoulbondPartnerOfTagged => {
                    post_noun_qualifiers.push("paired with it".to_string());
                }
                TaggedOpbjectRelation::BandedWithTagged => {
                    post_noun_qualifiers.push("banded with it".to_string());
                }
                TaggedOpbjectRelation::SharesProducibleManaTypeWithTagged => {
                    post_noun_qualifiers.push(
                        "that could produce any type of mana that land could produce".to_string(),
                    );
                }
                TaggedOpbjectRelation::TargetedByTaggedObject => {
                    post_noun_qualifiers.push(
                        if constraint.tag.as_str() == "triggering" {
                            "targeted by that spell"
                        } else {
                            "targeted by it"
                        }
                        .to_string(),
                    );
                }
                TaggedOpbjectRelation::SameStableId => {}
            }
        }
        if !self.supertypes.is_empty() {
            for supertype in &self.supertypes {
                parts.push(supertype.name().to_string());
            }
        }
        // "ability from a noncreature source" (Dissonant Wave): a stack
        // ability's type exclusion qualifies its source, as card types do.
        let excluded_type_qualifies_ability_source = !self.excluded_card_types.is_empty()
            && self.card_types.is_empty()
            && matches!(self.zone, Some(Zone::Stack))
            && matches!(
                self.stack_kind,
                Some(
                    StackObjectKind::Ability
                        | StackObjectKind::ActivatedAbility
                        | StackObjectKind::TriggeredAbility
                )
            );
        if excluded_type_qualifies_ability_source {
            let mut excluded_card_types: Vec<CardType> = Vec::new();
            for card_type in &self.excluded_card_types {
                if !excluded_card_types.contains(card_type) {
                    excluded_card_types.push(*card_type);
                }
            }
            let excluded = excluded_card_types
                .iter()
                .map(|card_type| format!("non{}", describe_card_type_word(*card_type)))
                .collect::<Vec<_>>()
                .join(", ");
            post_noun_qualifiers.push(format!("from a {excluded} source"));
        } else if !self.excluded_card_types.is_empty() {
            // A repeated exclusion ("nonland, nonland") is one restriction.
            let mut excluded_card_types: Vec<CardType> = Vec::new();
            for card_type in &self.excluded_card_types {
                if !excluded_card_types.contains(card_type) {
                    excluded_card_types.push(*card_type);
                }
            }
            for (index, card_type) in excluded_card_types.iter().enumerate() {
                let comma = (index + 1 < excluded_card_types.len()).then_some(",");
                parts.push(format!(
                    "non{}{}",
                    describe_card_type_word(*card_type),
                    comma.unwrap_or_default()
                ));
            }
        }
        if !self.excluded_supertypes.is_empty() {
            for supertype in &self.excluded_supertypes {
                parts.push(format!("non{}", supertype.name()));
            }
        }
        // An excluded subtype follows the combat state ("attacking
        // non-Human creature", Barge In; "attacking non-Faerie creature").
        let mut excluded_subtype_parts: Vec<String> = Vec::new();
        if !self.excluded_subtypes.is_empty() {
            let mut remaining = self.excluded_subtypes.clone();
            let outlaw_pack = [
                Subtype::Assassin,
                Subtype::Mercenary,
                Subtype::Pirate,
                Subtype::Rogue,
                Subtype::Warlock,
            ];
            if outlaw_pack
                .iter()
                .all(|subtype| remaining.contains(subtype))
            {
                parts.push("non-outlaw".to_string());
                remaining.retain(|subtype| !outlaw_pack.contains(subtype));
            }
            for subtype in &remaining {
                parts.push(format!("non-{subtype}"));
                excluded_subtype_parts.push(format!("non-{subtype}"));
            }
        }
        if !self.excluded_colors.is_empty() {
            if self.excluded_colors.contains(Color::White) {
                parts.push("nonwhite".to_string());
            }
            if self.excluded_colors.contains(Color::Blue) {
                parts.push("nonblue".to_string());
            }
            if self.excluded_colors.contains(Color::Black) {
                parts.push("nonblack".to_string());
            }
            if self.excluded_colors.contains(Color::Red) {
                parts.push("nonred".to_string());
            }
            if self.excluded_colors.contains(Color::Green) {
                parts.push("nongreen".to_string());
            }
        }
        // "ability ... from a colorless source" (Abstruse Archaic): stack
        // abilities are matched through their source object, so the color
        // quality names the source, not the (always colorless) ability.
        let colorless_qualifies_ability_source = self.colorless
            && matches!(self.zone, Some(Zone::Stack))
            && matches!(
                self.stack_kind,
                Some(
                    StackObjectKind::Ability
                        | StackObjectKind::ActivatedAbility
                        | StackObjectKind::TriggeredAbility
                )
            );
        if colorless_qualifies_ability_source {
            post_noun_qualifiers.push("from a colorless source".to_string());
        } else if self.colorless {
            parts.push("colorless".to_string());
        }
        if self.multicolored {
            parts.push("multicolored".to_string());
        }
        if self.double_faced {
            parts.push("double-faced".to_string());
        }
        if self.monocolored {
            parts.push("monocolored".to_string());
        }
        if let Some(all_colors) = self.all_colors {
            if all_colors {
                post_noun_qualifiers.push("that are all colors".to_string());
            } else {
                post_noun_qualifiers.push("that are not all colors".to_string());
            }
        }
        if let Some(exactly_two_colors) = self.exactly_two_colors {
            // Oracle order puts the color-count clause after the controller
            // suffix ("permanents you control that are exactly two colors").
            // The relative clause agrees with the noun: "a card that's
            // exactly two colors" (Guildpact Paragon), "a nonland permanent
            // ... that isn't exactly two colors" (Invasion of Ravnica);
            // plural renderings pluralize the clause with their noun.
            let plural = self.union_surface.plural_object_noun()
                || PLURAL_OBJECT_NOUN_AGREEMENT.with(std::cell::Cell::get);
            let clause = match (exactly_two_colors, plural) {
                (true, true) => "that are exactly two colors",
                (false, true) => "that aren't exactly two colors",
                (true, false) => "that's exactly two colors",
                (false, false) => "that isn't exactly two colors",
            }
            .to_string();
            if defer_chosen_qualifiers {
                chosen_trailing_qualifiers.push(clause);
            } else {
                post_noun_qualifiers.push(clause);
            }
        }
        if self.historic {
            parts.push("historic".to_string());
        }
        if self.nonhistoric {
            post_noun_qualifiers.push("that's not historic".to_string());
        }
        if let Some(relation) = &self.linked_from_source {
            post_noun_qualifiers.push(format!("linked by {relation} to this permanent"));
        }

        if self.is_commander
            && !(self.card_types.is_empty()
                && self.all_card_types.is_empty()
                && self.subtypes.is_empty()
                && self.all_subtypes.is_empty()
                && !self.token)
        {
            // With no type noun, "commander" IS the noun ("Commanders you
            // control"), handled by the default-noun selection below.
            parts.push("commander".to_string());
        }
        if self.noncommander {
            parts.push("noncommander".to_string());
        }
        // "each creature it blocked this combat": the triggering blocker's
        // own blocked set reads as a relative clause.
        let blocked_by_triggering = matches!(
            &self.blocked_by,
            Some(ObjectRef::Tagged(tag)) if tag.as_str() == "triggering"
        );
        if self.blocked && self.unblocked {
            parts.push("blocked/unblocked".to_string());
        } else {
            if self.blocked && !blocked_by_triggering {
                parts.push("blocked".to_string());
            }
            if self.unblocked {
                parts.push("unblocked".to_string());
            }
        }
        if blocked_by_triggering {
            post_noun_qualifiers.push("it blocked this combat".to_string());
        } else if let Some(blocker) = &self.blocked_by {
            let blocker_text = match blocker {
                ObjectRef::Target => "target creature",
                ObjectRef::Specific(_) => "that creature",
                ObjectRef::Tagged(tag) if tag.as_str() == "blocking" => "the blocking creature",
                ObjectRef::Tagged(tag) if tag.as_str() == "equipped" => "equipped creature",
                ObjectRef::Tagged(tag) if tag.as_str() == "enchanted" => "enchanted creature",
                ObjectRef::Tagged(_) | ObjectRef::FilterCandidate => "one of those creatures",
            };
            post_noun_qualifiers.push(format!("blocked by {blocker_text} this turn"));
        }
        if self.blocked_by_source {
            post_noun_qualifiers.push("blocked by this creature".to_string());
        }
        if self.blocked_source_this_turn {
            post_noun_qualifiers.push("that blocked this creature this turn".to_string());
        }
        if self.crewed_by_source_this_turn {
            post_noun_qualifiers.push("crewed by this creature this turn".to_string());
        }
        if self.tapped_to_pay_for_source_abilities_this_turn {
            post_noun_qualifiers.push("tapped this turn to pay for its abilities".to_string());
        }
        if self.not_phased_out_with_source {
            post_noun_qualifiers.push("that hasn't been phased out with this permanent".to_string());
        }
        if let Some(combat_partner) = &self.blocked_or_was_blocked_by_this_turn {
            let mut partner_description = combat_partner.description();
            if combat_partner.card_types.as_slice() == [CardType::Creature]
                && !combat_partner.subtypes.is_empty()
            {
                partner_description = partner_description.replacen(" creature", "", 1);
            }
            // A pure back-reference to one earlier object reads "it".
            let partner_is_reference = combat_partner.card_types.is_empty()
                && combat_partner.subtypes.is_empty()
                && combat_partner.controller.is_none()
                && !combat_partner.tagged_constraints.is_empty()
                && combat_partner.tagged_constraints.iter().all(|constraint| {
                    constraint.relation == TaggedOpbjectRelation::IsTaggedObject
                });
            let partner_text = if partner_is_reference {
                "it".to_string()
            } else {
                ensure_indefinite_article(partner_description)
            };
            post_noun_qualifiers.push(format!(
                "that blocked or was blocked by {partner_text} this turn"
            ));
        }
        let attached_adjective = self.with_attached_adjective();
        if let Some(adjective) = attached_adjective {
            parts.push(adjective.to_string());
        }
        // Oracle orders the tapped state before "nontoken" ("untapped
        // nontoken artifact", "tapped nontoken creatures").
        let tapped_state = if self.tapped && self.untapped {
            Some("tapped/untapped")
        } else if self.tapped {
            Some("tapped")
        } else if self.untapped {
            Some("untapped")
        } else {
            None
        };
        // Oracle orders a tap or combat state before "legendary" ("untapped
        // legendary creature", "attacking legendary creature") unless the
        // authored surface put the supertype first.
        let state_before_supertype = |parts: &[String]| {
            (!self.has_supertype_before_state_surface())
                .then(|| parts.iter().position(|part| part.eq_ignore_ascii_case("legendary")))
                .flatten()
        };
        if let Some(state) = tapped_state {
            let nontoken = parts.iter().position(|part| part == "nontoken");
            match nontoken.into_iter().chain(state_before_supertype(&parts)).min() {
                Some(index) => parts.insert(index, state.to_string()),
                None => parts.push(state.to_string()),
            }
        }
        if self.attacking && self.blocking {
            parts.push("attacking/blocking".to_string());
        } else {
            if self.attacking
                && !self.attacking_alone
                && !self.attacking_same_defender_as_source
                && self
                    .attacking_player_or_planeswalker_controlled_by
                    .is_none()
            {
                // Oracle orders the combat state before "modified"
                // ("attacking modified creature", Mirror-Style Master).
                match parts
                    .iter()
                    .position(|part| part == "modified" || excluded_subtype_parts.contains(part))
                    .into_iter()
                    .chain(state_before_supertype(&parts))
                    .min()
                {
                    Some(index) => parts.insert(index, "attacking".to_string()),
                    None => parts.push("attacking".to_string()),
                }
            }
            if self.blocking && !self.in_combat_with_source && self.in_combat_with.is_none() {
                parts.push("blocking".to_string());
            }
        }
        if self.attacking_alone {
            post_noun_qualifiers.push("that's attacking alone".to_string());
        }
        if self.blocking_alone {
            post_noun_qualifiers.push("that's blocking alone".to_string());
        }
        if let Some(player_filter) = &self.attacked_player_this_turn {
            post_noun_qualifiers.push(format!(
                "that attacked {} this turn",
                player_filter.description()
            ));
        } else if self.attacked_this_turn {
            post_noun_qualifiers.push("that attacked this turn".to_string());
        }
        if self.ability_activated_this_turn {
            let clause = if self.card_types == [CardType::Planeswalker] {
                "that was activated this turn"
            } else {
                "that had an ability activated this turn"
            };
            post_noun_qualifiers.push(clause.to_string());
        }
        if self.attacked_during_controllers_last_turn {
            post_noun_qualifiers.push(
                if self.union_surface.plural_object_noun() {
                    "that attacked during their controller's last turn"
                } else {
                    "that attacked during its controller's last turn"
                }
                .to_string(),
            );
        }
        if self.blocked_this_turn {
            post_noun_qualifiers.push("that blocked this turn".to_string());
        }
        if self.was_blocked_this_turn {
            post_noun_qualifiers.push("that was blocked this turn".to_string());
        }
        if self.didnt_attack_this_turn {
            let clause = if self.could_have_attacked_this_turn {
                "that didn't attack this turn, except for creatures that couldn't attack"
            } else if self.didnt_enter_battlefield_this_turn {
                "that didn't attack or enter this turn"
            } else {
                "that didn't attack this turn"
            };
            post_noun_qualifiers.push(clause.to_string());
        } else if self.could_have_attacked_this_turn {
            post_noun_qualifiers.push("that could have attacked this turn".to_string());
        }
        if let Some(player_filter) = &self.attacking_player_or_planeswalker_controlled_by {
            if matches!(player_filter, PlayerFilter::Opponent) && !self.attacking_player_only {
                post_noun_qualifiers
                    .push("attacking your opponents and/or planeswalkers they control".to_string());
            } else {
                let player_text = if matches!(player_filter, PlayerFilter::ChosenPlayer) {
                    "the last chosen player".to_string()
                } else {
                    player_filter.description()
                };
                if self.attacking_player_only {
                    let relation = if matches!(player_filter, PlayerFilter::ChosenPlayer) {
                        format!("attacking {player_text}")
                    } else if matches!(player_filter, PlayerFilter::Defending)
                        && DEFENDING_PLAYER_AS_ATTACKED_PLAYER.with(std::cell::Cell::get)
                    {
                        "attacking that player".to_string()
                    } else {
                        format!("that's attacking {player_text}")
                    };
                    post_noun_qualifiers.push(relation);
                } else {
                    let controller_pronoun = if matches!(player_filter, PlayerFilter::You) {
                        "you"
                    } else {
                        "they"
                    };
                    post_noun_qualifiers.push(format!(
                        "that's attacking {player_text} or a planeswalker {controller_pronoun} control"
                    ));
                }
            }
        }
        if let Some(player_filter) = &self.protected_by {
            let player = match player_filter {
                PlayerFilter::IteratedPlayer => "that player".to_string(),
                other => other.description(),
            };
            post_noun_qualifiers.push(format!("{player} protects"));
        }
        if self.attacking_same_defender_as_source {
            post_noun_qualifiers.push("attacking the same player or planeswalker".to_string());
        }
        if self.could_be_enchanted_by_source {
            post_noun_qualifiers.push("this Aura can enchant".to_string());
        }
        if self.in_combat_with_source {
            post_noun_qualifiers.push(if self.blocking {
                "blocking this creature".to_string()
            } else {
                "blocking or blocked by this creature".to_string()
            });
        }
        if let Some(reference) = &self.in_combat_with {
            let declared_target = IN_COMBAT_TARGET_REFERENCE.with(|cell| cell.borrow().clone());
            let reference = match reference {
                ObjectRef::Target => declared_target.as_deref().unwrap_or("target creature"),
                ObjectRef::Specific(_) => "that creature",
                ObjectRef::Tagged(tag) if tag.as_str() == "blocking" => "the blocking creature",
                ObjectRef::Tagged(tag) if tag.as_str() == "equipped" => "equipped creature",
                ObjectRef::Tagged(tag) if tag.as_str() == "enchanted" => "enchanted creature",
                ObjectRef::Tagged(_) | ObjectRef::FilterCandidate => "that creature",
            };
            post_noun_qualifiers.push(if self.blocking {
                format!("blocking {reference}")
            } else {
                format!("blocking or blocked by {reference}")
            });
        }
        if self.nonattacking && self.nonblocking {
            parts.push("nonattacking, nonblocking".to_string());
        } else {
            if self.nonattacking {
                parts.push("nonattacking".to_string());
            }
            if self.enlist_eligible {
                parts.push("enlist-eligible".to_string());
            }
            if self.nonblocking {
                parts.push("nonblocking".to_string());
            }
        }
        if self.entered_since_your_last_turn_ended {
            post_noun_qualifiers.push("that entered since your last turn ended".to_string());
        }
        match self.controlled_continuously_since_turn_began {
            Some(true) if CONTINUOUS_CONTROL_BY_CHOOSER.with(|flag| flag.get()) => {
                post_noun_qualifiers
                    .push("that they controlled since the beginning of the turn".to_string())
            }
            Some(true) => post_noun_qualifiers.push(
                "that its controller has controlled continuously since the beginning of the turn"
                    .to_string(),
            ),
            Some(false) => post_noun_qualifiers.push(
                "that its controller hasn't controlled continuously since the beginning of the turn"
                    .to_string(),
            ),
            None => {}
        }
        if self.didnt_enter_battlefield_this_turn && !self.didnt_attack_this_turn {
            post_noun_qualifiers.push("that didn't enter this turn".to_string());
        }
        if self.no_abilities {
            post_noun_qualifiers.push("with no abilities".to_string());
        }
        if !self.could_produce_mana.is_empty() {
            post_noun_qualifiers.push(format!(
                "that could produce {}",
                describe_mana_symbol_list(&self.could_produce_mana)
            ));
        }

        let subtype_implies_type = (!self.subtypes.is_empty() || !self.all_subtypes.is_empty())
            && matches!(self.zone, None | Some(Zone::Battlefield))
            && self.all_card_types.is_empty()
            && self.card_types.is_empty();
        let has_all_permanent_types = self.has_all_permanent_card_types();
        let has_all_permanent_spell_types = self.has_all_permanent_spell_card_types();
        let stack_source_ability = matches!(self.zone, Some(Zone::Stack))
            && matches!(
                self.stack_kind,
                Some(
                    StackObjectKind::Ability
                        | StackObjectKind::ActivatedAbility
                        | StackObjectKind::TriggeredAbility
                )
            );

        // The class of the head noun, decided with the noun itself.
        let mut head_noun_kind = FilterHeadNoun::Type;
        let mut type_phrase = if !self.all_card_types.is_empty() {
            Some((
                true,
                self.all_card_types
                    .iter()
                    .map(|t| t.name().to_string())
                    .collect::<Vec<_>>()
                    .join(" "),
            ))
        } else if !self.card_types.is_empty() {
            if stack_source_ability {
                let kind = self.stack_kind.unwrap_or(StackObjectKind::Ability);
                if self.has_loyalty_ability_noun_surface()
                    && matches!(kind, StackObjectKind::ActivatedAbility)
                {
                    // "loyalty ability of a planeswalker" (Verdant Command).
                    post_noun_qualifiers.push(format!(
                        "of {}",
                        describe_card_type_source_phrase(&self.card_types, self.union_connective())
                    ));
                    head_noun_kind = FilterHeadNoun::Ability;
                    Some((false, "loyalty ability".to_string()))
                } else {
                    post_noun_qualifiers.push(format!(
                        "from {} source",
                        describe_card_type_source_phrase(&self.card_types, self.union_connective())
                    ));
                    head_noun_kind = FilterHeadNoun::of_stack_object(kind);
                    Some((false, describe_stack_object_kind(kind).to_string()))
                }
            } else if has_all_permanent_types || has_all_permanent_spell_types {
                head_noun_kind = FilterHeadNoun::Permanent;
                Some((true, "permanent".to_string()))
            } else {
                let card_type_phrase = if self.has_conjunctive_set_surface() {
                    describe_conjunctive_filter_list(
                        self.card_types
                            .iter()
                            .map(|card_type| card_type.name().to_string())
                            .collect(),
                    )
                } else {
                    describe_card_type_list(&self.card_types, self.union_connective())
                };
                Some((true, card_type_phrase))
            }
        } else if has_chosen_tag && self.explicit_card_type_noun().is_some() {
            Some((
                true,
                self.explicit_card_type_noun().unwrap().name().to_string(),
            ))
        } else if !self.token && !subtype_implies_type {
            let (default_kind, default_noun) = if self.source {
                match self.zone {
                    Some(Zone::Graveyard)
                    | Some(Zone::Hand)
                    | Some(Zone::Library)
                    | Some(Zone::Exile)
                    | Some(Zone::Command)
                    | Some(Zone::Ante)
                    | Some(Zone::OutsideGame) => (FilterHeadNoun::Card, "card"),
                    _ => (
                        FilterHeadNoun::Source,
                        watched_source_object_noun().unwrap_or_else(|| {
                            source_self_reference("this source")
                                .strip_prefix("this ")
                                .unwrap_or("source")
                        }),
                    ),
                }
            } else {
                match self.zone {
                    Some(Zone::Battlefield) | None if self.ring_bearer => {
                        (FilterHeadNoun::RingBearer, "Ring-bearer")
                    }
                    Some(Zone::Battlefield) | None if self.is_commander => {
                        (FilterHeadNoun::Commander, "commander")
                    }
                    None => match UNTYPED_DEFAULT_NOUN.with(std::cell::Cell::get) {
                        Some(noun) => (FilterHeadNoun::Context, noun),
                        None => (FilterHeadNoun::Permanent, "permanent"),
                    },
                    Some(Zone::Battlefield) => (FilterHeadNoun::Permanent, "permanent"),
                    Some(Zone::Stack) => {
                        let kind = self.stack_kind.unwrap_or({
                            if self.has_mana_cost {
                                StackObjectKind::Spell
                            } else {
                                StackObjectKind::SpellOrAbility
                            }
                        });
                        if kind == StackObjectKind::SpellOrAbility
                            && self.has_conjunctive_set_surface()
                        {
                            (FilterHeadNoun::SpellOrAbility, "spell and ability")
                        } else {
                            (FilterHeadNoun::of_stack_object(kind), describe_stack_object_kind(kind))
                        }
                    }
                    Some(Zone::Graveyard)
                    | Some(Zone::Hand)
                    | Some(Zone::Library)
                    | Some(Zone::Exile)
                    | Some(Zone::Command)
                    | Some(Zone::Ante)
                    | Some(Zone::OutsideGame)
                        if self.is_commander =>
                    {
                        (FilterHeadNoun::Commander, "commander")
                    }
                    Some(Zone::Graveyard)
                    | Some(Zone::Hand)
                    | Some(Zone::Library)
                    | Some(Zone::Exile)
                    | Some(Zone::Command)
                    | Some(Zone::Ante)
                    | Some(Zone::OutsideGame) => (FilterHeadNoun::Card, "card"),
                }
            };
            // The object this Aura enchants is of the kind it can enchant.
            let enchanted_object = default_kind == FilterHeadNoun::Permanent
                && (attached_adjective == Some("enchanted")
                    || self.tagged_constraints.iter().any(|constraint| {
                        constraint.relation == TaggedOpbjectRelation::IsTaggedObject
                            && constraint.tag.as_str() == "enchanted"
                    }));
            let enchanted_noun = enchanted_object.then(enchanted_object_noun).flatten();
            head_noun_kind = if enchanted_noun.is_some() {
                FilterHeadNoun::Context
            } else {
                default_kind
            };
            let noun = enchanted_noun.unwrap_or_else(|| default_noun.to_string());
            Some((false, noun))
        } else {
            None
        };

        let subtype_parts = if !self.subtypes.is_empty() || !self.all_subtypes.is_empty() {
            let mut parts = if self.all_subtypes.is_empty() {
                Vec::new()
            } else {
                vec![
                    self.all_subtypes
                        .iter()
                        .map(std::string::ToString::to_string)
                        .collect::<Vec<_>>()
                        .join(" "),
                ]
            };
            let mut remaining = self.subtypes.clone();
            let outlaw_pack = [
                Subtype::Assassin,
                Subtype::Mercenary,
                Subtype::Pirate,
                Subtype::Rogue,
                Subtype::Warlock,
            ];
            if outlaw_pack
                .iter()
                .all(|subtype| remaining.contains(subtype))
            {
                parts.push("outlaw".to_string());
                remaining.retain(|subtype| !outlaw_pack.contains(subtype));
            }
            let sea_monster_pack = [
                Subtype::Kraken,
                Subtype::Leviathan,
                Subtype::Octopus,
                Subtype::Serpent,
                Subtype::Whale,
            ];
            if sea_monster_pack
                .iter()
                .all(|subtype| remaining.contains(subtype))
            {
                parts.push("sea monster".to_string());
                remaining.retain(|subtype| !sea_monster_pack.contains(subtype));
            }
            // A subtype that the same filter also excludes is already spelled out by
            // the "non-<subtype>" prefix, so repeating it as the noun doubles the
            // word ("non-human Human creature"). Only drop it when a card type is
            // still around to supply the noun, since a subtype-only filter leans on
            // the subtype word itself.
            if !self.excluded_subtypes.is_empty() && !subtype_implies_type {
                remaining.retain(|subtype| !self.excluded_subtypes.contains(subtype));
            }
            parts.extend(remaining.iter().map(std::string::ToString::to_string));
            parts
        } else {
            Vec::new()
        };
        let subtype_phrase = (!subtype_parts.is_empty()).then(|| {
            let description = if self.has_conjunctive_set_surface() {
                describe_conjunctive_filter_list(subtype_parts.clone())
            } else {
                describe_filter_union_list(
                    subtype_parts.clone(),
                    self.union_connective(),
                    self.has_serial_or_list_surface(),
                )
            };
            if self.has_shared_indefinite_article_surface() {
                ensure_indefinite_article(description)
            } else {
                description
            }
        });

        if self.has_explicit_card_noun() {
            match type_phrase.as_mut() {
                Some((true, phrase)) if !phrase.ends_with(" card") => {
                    phrase.push_str(" card");
                    head_noun_kind = FilterHeadNoun::Card;
                }
                Some((false, phrase)) if phrase == "permanent" => {
                    *phrase = "card".to_string();
                    head_noun_kind = FilterHeadNoun::Card;
                }
                None => {
                    type_phrase = Some((false, "card".to_string()));
                    head_noun_kind = FilterHeadNoun::Card;
                }
                _ => {}
            }
        }

        if let Some((type_is_card_type, phrase)) = type_phrase.as_mut()
            && *type_is_card_type
            && matches!(
                self.zone,
                Some(Zone::Graveyard | Zone::Hand | Zone::Library | Zone::Exile | Zone::Command)
            )
            && !phrase.ends_with(" card")
        {
            phrase.push_str(" card");
            head_noun_kind = FilterHeadNoun::Card;
        }
        if let Some((type_is_card_type, phrase)) = type_phrase.as_mut()
            && *type_is_card_type
            && matches!(self.zone, Some(Zone::Stack))
            && !phrase.ends_with(" spell")
        {
            phrase.push_str(" spell");
            head_noun_kind = FilterHeadNoun::Spell;
        }
        if type_phrase.is_none() {
            // A subtype (or nothing) is the head.
            head_noun_kind = FilterHeadNoun::Type;
        }
        if self.has_plural_object_noun_surface()
            && matches!(
                self.attacking_player_or_planeswalker_controlled_by,
                Some(PlayerFilter::Opponent)
            )
            && !self.attacking_player_only
            && let Some((_, phrase)) = type_phrase.as_mut()
        {
            *phrase = pluralize_count_terminal_word(phrase);
        }

        let creature_only = self.all_card_types.is_empty()
            && self.card_types.len() == 1
            && self.card_types[0] == CardType::Creature;
        let planeswalker_only = self.all_card_types.is_empty()
            && self.card_types.len() == 1
            && self.card_types[0] == CardType::Planeswalker;
        let land_only = self.all_card_types.is_empty()
            && self.card_types.len() == 1
            && self.card_types[0] == CardType::Land
            && !matches!(self.zone, Some(Zone::Stack));
        let source_surface_replaces_noun = self.source && source_surface_text.is_some();
        let head_noun_index = parts.len();
        let mut head_noun_pluralized = false;
        let generic_head_noun =
            matches!((&type_phrase, &subtype_phrase), (Some((false, _)), None));
        if source_surface_replaces_noun {
            // The parsed oracle surface already contains the self-reference noun
            // ("this Equipment", "this creature", a short card name, etc.).
        } else if self.type_or_subtype_union {
            match (type_phrase, subtype_phrase) {
                (Some((_, mut type_phrase)), Some(subtype_phrase)) => {
                    let terminal_noun = self
                        .has_terminal_noun_after_type_subtype_union_surface()
                        .then(|| {
                            [" card", " spell"].into_iter().find_map(|suffix| {
                                type_phrase
                                    .strip_suffix(suffix)
                                    .map(|head| (head.to_string(), suffix.trim().to_string()))
                            })
                        })
                        .flatten();
                    if let Some((head, _)) = &terminal_noun {
                        type_phrase = head.clone();
                    }

                    let subtype_first = self.has_subtype_before_card_type_union_surface();
                    let preserve_individual_arms = subtype_first || terminal_noun.is_some();
                    let mut union_parts = if preserve_individual_arms {
                        subtype_parts
                    } else {
                        vec![subtype_phrase]
                    };
                    if subtype_first {
                        union_parts.push(type_phrase);
                    } else {
                        union_parts.insert(0, type_phrase);
                    }
                    let mut description = describe_filter_union_list(
                        union_parts,
                        self.union_connective(),
                        preserve_individual_arms,
                    );
                    if let Some((_, terminal_noun)) = terminal_noun {
                        description.push(' ');
                        description.push_str(&terminal_noun);
                    } else if !subtype_first {
                        // The union closes with a subtype word.
                        head_noun_kind = FilterHeadNoun::Type;
                    }
                    parts.push(description);
                }
                (Some((_, type_phrase)), None) => parts.push(type_phrase),
                (None, Some(subtype_phrase)) => parts.push(subtype_phrase),
                (None, None) => {}
            }
        } else {
            match (type_phrase, subtype_phrase) {
                (Some((_, type_phrase)), Some(subtype_phrase))
                    if creature_only || planeswalker_only =>
                {
                    parts.push(subtype_phrase);
                    parts.push(type_phrase);
                }
                (Some((_, type_phrase)), Some(subtype_phrase)) if land_only => {
                    parts.push(subtype_phrase);
                    if self.explicit_card_type_noun() == Some(CardType::Land) {
                        parts.push(type_phrase);
                    } else if self.has_explicit_card_noun()
                        || matches!(
                            self.zone,
                            Some(
                                Zone::Graveyard
                                    | Zone::Hand
                                    | Zone::Library
                                    | Zone::Exile
                                    | Zone::Command
                                    | Zone::OutsideGame
                            )
                        )
                    {
                        parts.push("card".to_string());
                        head_noun_kind = FilterHeadNoun::Card;
                    } else {
                        // The land type word alone is the head ("Forest").
                        head_noun_kind = FilterHeadNoun::Type;
                    }
                }
                (Some((type_is_card_type, type_phrase)), Some(subtype_phrase))
                    if !type_is_card_type && type_phrase == "card" =>
                {
                    parts.push(subtype_phrase);
                    parts.push(type_phrase);
                }
                (Some((_, type_phrase)), Some(subtype_phrase)) => {
                    // The type phrase is the head noun ahead of a trailing
                    // subtype: "all permanent cards Nightstalker".
                    if plural_noun {
                        parts.push(pluralize_count_terminal_word(&type_phrase));
                        head_noun_pluralized = true;
                    } else {
                        parts.push(type_phrase);
                    }
                    parts.push(subtype_phrase);
                }
                // "the number of untapped artifacts, creatures, and lands you
                // control" (Maraxus of Keld): a plural permanent-type union names
                // each type in the plural.
                (Some(_), None)
                    if plural_noun
                        && self.card_types.len() >= 2
                        && self.all_card_types.is_empty()
                        && !self.token
                        && !self.has_conjunctive_set_surface()
                        && !self.has_explicit_card_noun()
                        && !has_all_permanent_types
                        && !has_all_permanent_spell_types
                        && !stack_source_ability
                        && matches!(self.zone, None | Some(Zone::Battlefield)) =>
                {
                    parts.push(describe_filter_union_list(
                        self.card_types
                            .iter()
                            .map(|card_type| card_type.plural_name().to_string())
                            .collect(),
                        self.union_connective(),
                        true,
                    ));
                    head_noun_pluralized = true;
                }
                (Some((_, type_phrase)), None) => parts.push(type_phrase),
                (None, Some(subtype_phrase)) => parts.push(subtype_phrase),
                (None, None) => {}
            }
        }
        if append_token_after_type {
            parts.push("token".to_string());
            head_noun_kind = FilterHeadNoun::Token;
        }
        // A described collection names its members with the plural head noun.
        if plural_noun
            && !head_noun_pluralized
            && !source_surface_replaces_noun
            && parts.len() > head_noun_index
            && let Some(head) = parts.last_mut()
        {
            *head = pluralize_count_terminal_word(head);
        }

        // "non-Wall creature the active player has controlled continuously
        // since the beginning of the turn": the continuous-control history
        // replaces the plain controller scope instead of restating it with
        // "that its controller has controlled ...".
        const CONTINUOUS_CONTROL_QUALIFIER: &str =
            "that its controller has controlled continuously since the beginning of the turn";
        if self.controlled_continuously_since_turn_began == Some(true)
            && owner_suffix.is_none()
            && post_noun_qualifiers
                .iter()
                .any(|qualifier| qualifier == CONTINUOUS_CONTROL_QUALIFIER)
            && let Some(controller) = controller_suffix.clone()
            && let Some((player, verb)) = controller
                .strip_suffix(" controls")
                .map(|player| (player, "has"))
                .or_else(|| controller.strip_suffix(" control").map(|player| (player, "have")))
            && !player.is_empty()
            && !player.ends_with(" don't")
            && !player.ends_with(" doesn't")
            && player != "you"
        {
            post_noun_qualifiers.retain(|qualifier| qualifier != CONTINUOUS_CONTROL_QUALIFIER);
            controller_suffix = Some(format!(
                "{player} {verb} controlled continuously since the beginning of the turn"
            ));
        }

        let recorded_head = recording_filter_phrase()
            .then(|| parts.get(head_noun_index..).map(|head| head.join(" ")))
            .flatten()
            .filter(|head| !head.is_empty() && !source_surface_replaces_noun);
        let recorded_controller =
            recording_filter_phrase().then(|| controller_suffix.clone()).flatten();
        // Oracle places controller and owner scope immediately after the noun,
        // before restrictive qualifiers: "a creature you control with
        // deathtouch", not "a creature with deathtouch you control". Keep the
        // scope attached to the noun here so every later AST-derived
        // qualifier follows it consistently.
        match (controller_suffix.take(), owner_suffix.take()) {
            (Some(controller), Some(owner))
                if controller == "you control" && owner == "you own" =>
            {
                parts.push("you both own and control".to_string());
            }
            (Some(controller), Some(owner))
                if controller == "you control" && owner == "you don't own" =>
            {
                parts.push("you control but don't own".to_string());
            }
            (Some(controller), Some(owner))
                if controller == "you don't control" && owner == "you don't own" =>
            {
                parts.push("you neither own nor control".to_string());
            }
            (Some(controller), Some(owner))
                if controller == "that player controls" && owner == "that player owns" =>
            {
                parts.push("that player both owns and controls".to_string());
            }
            (Some(controller), Some(owner))
                if controller == "you don't control" && owner == "you own" =>
            {
                parts.push("you own but don't control".to_string());
            }
            // "permanents they control but don't own" (Blim, Comedic Genius):
            // the iterated player controls them while every other player
            // owns them.
            (Some(controller), Some(owner))
                if controller == "that player controls" && owner == "they don't own" =>
            {
                parts.push("they control but don't own".to_string());
            }
            (Some(controller), Some(owner)) => {
                parts.push(format!("{owner} but {controller}"));
            }
            (Some(controller), None) => parts.push(controller),
            (None, Some(owner)) => parts.push(owner),
            (None, None) => {}
        }
        // What follows the head noun and its controller/owner scope.
        let qualifier_index = parts.len();

        if self.has_each_basic_land_type_surface() {
            parts.push("of each basic land type".to_string());
        }
        if !post_noun_qualifiers.is_empty() {
            // Independent reference-resolution paths can retain aliases for
            // the same tagged producer (for example, both a sacrifice result
            // tag and its cost tag). Keep every typed constraint in the AST,
            // but do not repeat an identical English qualifier when those
            // aliases describe the same relation.
            let mut rendered_qualifiers = Vec::with_capacity(post_noun_qualifiers.len());
            for qualifier in &post_noun_qualifiers {
                if !rendered_qualifiers.contains(qualifier) {
                    rendered_qualifiers.push(qualifier.clone());
                }
            }
            parts.extend(rendered_qualifiers);
        }
        if self.distinct_names {
            parts.push("with different names".to_string());
        }
        if self.distinct_mana_values && self.mana_value.is_none() {
            parts.push("with different mana values".to_string());
        }
        if self.distinct_powers {
            parts.push("with different powers".to_string());
        }
        if self.distinct_creature_types {
            parts.push("that share no creature types".to_string());
        }
        if self.shares_land_type {
            parts.push("that share a land type".to_string());
        }
        if self.shares_name {
            parts.push("with the same name".to_string());
        }
        if let Some(history)=&self.shares_name_with_named_action_objects {
            parts.push(format!("sharing a name with a card from {} {} action{}",describe_possessive_player_filter(&history.player),history.label,if history.this_turn {" this turn"}else{""}));
        }
        if self.shares_color {
            parts.push("that share a color".to_string());
        }
        if self.shares_card_type {
            parts.push("that share a card type".to_string());
        }
        if self.target_set_shared_creature_type {
            parts.push("that share a creature type".to_string());
        }
        if self.one_per_card_type {
            parts.push("with at most one card of each card type".to_string());
        }

        if self.name.is_some() {
            let name_display = self.name_display().unwrap_or_default();
            let name = name_display.as_str();
            match (&controller_suffix, &owner_suffix) {
                (Some(controller), Some(owner)) => {
                    if controller == "you control" && owner == "you own" {
                        parts.push("you both own and control".to_string());
                    } else if controller == "you control" && owner == "you don't own" {
                        parts.push("you control but don't own".to_string());
                    } else if controller == "that player controls" && owner == "that player owns" {
                        parts.push("that player both owns and controls".to_string());
                    } else {
                        parts.push(controller.clone());
                        parts.push(owner.clone());
                    }
                }
                (Some(controller), None) => parts.push(controller.clone()),
                (None, Some(owner)) => parts.push(owner.clone()),
                (None, None) => {}
            }
            if self.name.as_deref() == Some("{one of the chosen names}") {
                return format!("{} with one of the chosen names", ensure_indefinite_article(parts.join(" ")));
            }
            if name == "{chosen name}" {
                // The name is a runtime back-reference to a previously chosen
                // card name, not a literal card name.
                let joined = parts.join(" ");
                let joined_len = joined.len();
                let lead = ensure_indefinite_article(joined);
                let text = format!("{lead} with that name");
                record_led_filter_phrase(&parts, joined_len, lead.len(), text.len());
                return text;
            }
            // A moved collection names its origin after the name.
            let origin = if moved_collection
                && self.zone == Some(Zone::Graveyard)
                && self.owner == Some(PlayerFilter::You)
                && !self.has_owner_before_zone_surface()
            {
                " from your graveyard"
            } else {
                ""
            };
            let joined = parts.join(" ");
            let joined_len = joined.len();
            let lead = ensure_indefinite_article(joined);
            let text = format!("{lead} named {name}{origin}");
            record_led_filter_phrase(&parts, joined_len, lead.len(), text.len());
            return text;
        }
        if let Some(ref name) = self.excluded_name {
            let name = self.excluded_name_surface().unwrap_or(name);
            // "Dragon cards not named Tiamat that each have different names":
            // the set qualifier follows the name exclusion.
            if self.distinct_names
                && let Some(index) = parts.iter().position(|part| part == "with different names")
            {
                parts.remove(index);
                return format!(
                    "{} not named {} with different names",
                    parts.join(" "),
                    name
                );
            }
            return format!("{} not named {}", parts.join(" "), name);
        }

        let has_power_or_toughness_qualifier = self.power.is_some()
            || self.toughness.is_some()
            || self.power_parity.is_some()
            || self.power_greater_than_base_power
            || self.power_comparison_to_base.is_some()
            || self.power_toughness_relation.is_some()
            || self.power_relative_to_source.is_some()
            || self.total_power_toughness.is_some();
        let has_counter_qualifier = self.with_counter.is_some()
            || self.without_counter.is_some()
            || self.total_counters_parity.is_some();
        if let Some(scope) = explicit_extremum_scope(self) {
            if self.controller.is_some() && self.controller == scope.controller {
                controller_suffix = None;
            }
            if self.owner.is_some() && self.owner == scope.owner {
                owner_suffix = None;
            }
        }
        if (has_power_or_toughness_qualifier || has_counter_qualifier)
            && owner_suffix.is_none()
            && let Some(controller) = controller_suffix.take()
        {
            parts.push(controller);
        }

        if let (Some(power), Some(toughness)) = (&self.power, &self.toughness)
            && let (Comparison::Equal(power_value), Comparison::Equal(toughness_value)) =
                (power, toughness)
            && self.power_reference == self.toughness_reference
        {
            let label = match self.power_reference {
                PtReference::Effective => "power and toughness",
                PtReference::Base => "base power and toughness",
            };
            parts.push(format!("with {label} {power_value}/{toughness_value}"));
        } else {
            if let Some(ref power) = self.power {
                let label = match self.power_reference {
                    PtReference::Effective => "power",
                    PtReference::Base => "base power",
                };
                // "a creature card with lesser power" than the triggering
                // or source creature (Shadowfax, Mentor). An authored
                // possessive ("power less than Lena's power") keeps its
                // surface hint and its spelled-out comparison.
                let lesser_than_referent = matches!(
                    power,
                    Comparison::LessThanExpr(value)
                        if matches!(value.as_ref(), Value::PowerOf(spec)
                            if matches!(spec.as_ref(), ChooseSpec::Source)
                                || matches!(spec.base(), ChooseSpec::Tagged(tag) if tag.as_str() == "triggering"))
                );
                parts.push(if lesser_than_referent && label == "power" {
                    "with lesser power".to_string()
                } else {
                    describe_extremum_filter_comparison(power, label)
                        .unwrap_or_else(|| format!("with {label} {}", describe_comparison(power)))
                });
            }
            if let Some(power_parity) = self.power_parity {
                let axis = match self.power_reference {
                    PtReference::Effective => "power",
                    PtReference::Base => "base power",
                };
                parts.push(power_parity.describe_axis(axis));
            }
            if self.power_greater_than_base_power {
                parts.push("with power greater than its base power".to_string());
            }
            if let Some(operator) = self.power_comparison_to_base {
                let relation = match operator {
                    crate::ValueComparisonOperator::GreaterThan => "greater than",
                    crate::ValueComparisonOperator::GreaterThanOrEqual => {
                        "greater than or equal to"
                    }
                    crate::ValueComparisonOperator::Equal => "equal to",
                    crate::ValueComparisonOperator::LessThan => "less than",
                    crate::ValueComparisonOperator::LessThanOrEqual => "less than or equal to",
                    crate::ValueComparisonOperator::NotEqual => "different from",
                };
                parts.push(format!("with power {relation} its base power"));
            }
            if let Some(relation) = self.power_toughness_relation {
                match relation {
                    PowerToughnessRelation::PowerGreaterThanToughness => {
                        parts.push("with power greater than its toughness".to_string());
                    }
                    PowerToughnessRelation::ToughnessGreaterThanPower => {
                        parts.push("with toughness greater than its power".to_string());
                    }
                    PowerToughnessRelation::NotEqual => {
                        parts.push("with power and toughness that aren't equal".to_string());
                    }
                }
            }
            if let Some(relation) = self.power_relative_to_source {
                match relation {
                    SourcePowerRelation::LessThanSource => {
                        parts.push("with power less than this creature's power".to_string());
                    }
                }
            }
            if let Some(ref toughness) = self.toughness {
                let label = match self.toughness_reference {
                    PtReference::Effective => "toughness",
                    PtReference::Base => "base toughness",
                };
                parts.push(
                    describe_extremum_filter_comparison(toughness, label).unwrap_or_else(|| {
                        format!("with {label} {}", describe_comparison(toughness))
                    }),
                );
            }
        }
        if let Some(ref total_power_toughness) = self.total_power_toughness {
            // "a creature card with the same total power and toughness"
            // (Wild Pair): equal to the referenced object's own total.
            let same_total = matches!(
                total_power_toughness,
                Comparison::EqualExpr(total)
                    if matches!(
                        total.unhinted(),
                        Value::Add(power, toughness)
                            if matches!(
                                (power.unhinted(), toughness.unhinted()),
                                (Value::PowerOf(left), Value::ToughnessOf(right))
                                    if left.unhinted() == right.unhinted()
                            )
                    )
            );
            if same_total {
                parts.push("with the same total power and toughness".to_string());
            } else {
                parts.push(format!(
                    "with total power and toughness {}",
                    describe_comparison(total_power_toughness)
                ));
            }
        }
        if self.mana_cost_payable_with.is_some() { parts.push("whose mana cost could be paid by some or all of the retained mana payment".into()); }
        if let Some(ref exact_mana_cost) = self.exact_mana_cost {
            parts.push(format!("with mana cost {}", exact_mana_cost.to_oracle()));
        }
        // "a card with {X} in its mana cost" (Rosheen): the typed axis must
        // not vanish from the noun phrase.
        if self.has_x_in_cost {
            parts.push("with {X} in its mana cost".to_string());
        }
        if let Some(ref mana_value) = self.mana_value {
            if self.distinct_mana_values {
                // "target creature cards that each have a different mana
                // value X or less" (Agadeem's Awakening): the distinct-value
                // set constraint and the value cap read as one clause.
                parts.push(format!(
                    "that each have a different mana value {}",
                    describe_mana_value_comparison(mana_value)
                ));
            } else {
                parts.push(
                    describe_extremum_filter_comparison(mana_value, "mana value")
                        .unwrap_or_else(|| {
                            format!(
                                "with mana value {}",
                                describe_mana_value_comparison(mana_value)
                            )
                        }),
                );
            }
        }
        if let Some(constraint) = self.target_set_aggregate_constraint.as_deref() {
            let metric = match constraint.metric {
                crate::ChoiceAggregateMetric::Power => "power",
                crate::ChoiceAggregateMetric::Toughness => "toughness",
                crate::ChoiceAggregateMetric::ManaValue => "mana value",
                crate::ChoiceAggregateMetric::DistinctCardTypes => "distinct card types",
                crate::ChoiceAggregateMetric::DistinctColorRepresentatives => "distinct represented colors",
                crate::ChoiceAggregateMetric::ManaSymbolsOfColor(_) => "mana symbols",
            };
            if let crate::ChoiceAggregateMetric::ManaSymbolsOfColor(color) = constraint.metric
                && let Some(minimum) = constraint.minimum.as_ref()
            {
                // "with fifteen or more black mana symbols among their mana
                // costs" (Baron Helmut Zemo): counted across the whole set.
                let minimum = match minimum.unhinted() {
                    Value::Fixed(minimum) => format!("{minimum} or more"),
                    _ => describe_comparison(&Comparison::GreaterThanOrEqualExpr(Box::new(
                        minimum.clone(),
                    ))),
                };
                parts.push(format!(
                    "with {minimum} {} mana symbols among their mana costs",
                    color.name()
                ));
            } else if constraint.metric == crate::ChoiceAggregateMetric::DistinctCardTypes
                && let Some(minimum) = constraint.minimum.as_ref()
            {
                // "with four or more card types among them" (Winter, Cynical
                // Opportunist): the types are counted across the whole set.
                let minimum = match minimum.unhinted() {
                    Value::Fixed(minimum) => format!("{minimum} or more"),
                    _ => describe_comparison(&Comparison::GreaterThanOrEqualExpr(Box::new(
                        minimum.clone(),
                    ))),
                };
                parts.push(format!("with {minimum} card types among them"));
            } else if let Some(minimum) = constraint.minimum.as_ref() {
                let minimum = match minimum.unhinted() {
                    Value::Fixed(minimum) => format!("{minimum} or greater"),
                    _ => describe_comparison(&Comparison::GreaterThanOrEqualExpr(Box::new(
                        minimum.clone(),
                    ))),
                };
                parts.push(format!("with total {metric} {minimum}"));
            } else {
                let maximum = match constraint.maximum.unhinted() {
                    Value::Fixed(maximum) => format!("{maximum} or less"),
                    _ => describe_comparison(&Comparison::LessThanOrEqualExpr(Box::new(
                        constraint.maximum.clone(),
                    ))),
                };
                parts.push(format!("with total {metric} {maximum}"));
            }
        }
        if let Some(ref count) = self.card_type_count {
            parts.push(match count {
                Comparison::GreaterThanOrEqual(minimum) => {
                    format!("with {minimum} or more card types")
                }
                _ => format!("with card type count {}", describe_comparison(count)),
            });
        }
        if let Some(ref count) = self.creature_type_count {
            parts.push(match count {
                Comparison::GreaterThanOrEqual(minimum @ 2..=9) => format!(
                    "with {} or more creature types",
                    ["two", "three", "four", "five", "six", "seven", "eight", "nine"]
                        [(*minimum - 2) as usize]
                ),
                Comparison::GreaterThanOrEqual(minimum) => {
                    format!("with {minimum} or more creature types")
                }
                _ => format!("with creature type count {}", describe_comparison(count)),
            });
        }
        if let Some(ref color_count) = self.color_count {
            parts.push(match color_count {
                Comparison::Equal(count @ 2..=5) => format!(
                    "with exactly {} colors",
                    ["two", "three", "four", "five"][(*count - 2) as usize]
                ),
                _ => format!("with color count {}", describe_comparison(color_count)),
            });
        }
        if let Some(mana_value_parity) = self.mana_value_parity {
            // A plural noun takes plural values with an explicit parity:
            // "spells with even mana values" (Void Winnower); "of the chosen
            // quality" keeps the singular ("Creatures with mana value of the
            // chosen quality", Twins of Discord).
            parts.push(mana_value_parity.describe_axis(
                if self.union_surface.plural_object_noun()
                    && mana_value_parity.explicit_label().is_some()
                {
                    "mana values"
                } else {
                    "mana value"
                },
            ));
        }
        if let Some(counter_type) = self.mana_value_eq_counters_on_source {
            parts.push(format!(
                "with mana value equal to the number of {} counters on this artifact",
                counter_type.description()
            ));
        }
        if let Some(description) = self.mana_symbol_count_description() { parts.push(description); }
        if self.has_phyrexian_mana_symbol {
            parts.push("with {H} in its mana cost".to_string());
        }
        if let Some(clause) = any_of_keyword_clause {
            parts.push(format!("with {clause}"));
        }
        for ability in &self.static_abilities {
            if let Some(label) = describe_filter_static_ability(*ability) {
                // Oracle names a morph creature "a creature with a morph
                // ability".
                if *ability == StaticAbilityId::Morph {
                    parts.push(format!("with a {label} ability"));
                } else {
                    parts.push(format!("with {}", label));
                }
            }
        }
        if let Some(query)=&self.named_action_recipient_this_turn {
            let actor=match query.1.base(){ChooseSpec::Source=>"this permanent".into(),ChooseSpec::Tagged(_)=>"that permanent".into(),ChooseSpec::SpecificObject(id)=>format!("object {}",id.0),_=>"the referenced permanent".into()};
            parts.push(format!("that was affected by the {} action performed by {actor} this turn",query.0));
        }
        for marker in &self.ability_markers {
            if marker.eq_ignore_ascii_case("modal") {
                parts.push("that's modal".to_string());
                continue;
            }
            // "a spell using blink": a custom keyword's paid designation.
            if let Some(label) = marker.strip_prefix("cast using ") {
                parts.push(format!("that was cast using custom cost \"{}\"", label.to_ascii_lowercase()));
                continue;
            }
            if let Some(label) = marker.strip_prefix("using ") {
                parts.push(format!("using custom cost \"{}\"", label.to_ascii_lowercase()));
                continue;
            }
            let marker = marker.to_ascii_lowercase();
            if self.has_keyword_ability_noun_surface() {
                // "a card with a kicker ability" (Coralhelm Chronicler).
                let article = if marker.starts_with(['a', 'e', 'i', 'o', 'u']) {
                    "an"
                } else {
                    "a"
                };
                parts.push(format!("with {article} {marker} ability"));
            } else {
                parts.push(format!("with {marker}"));
            }
        }
        if self.excluded_static_abilities.len() > 1 {
            // Oracle writes a multi-keyword exclusion as one serial clause
            // ("that doesn't have first strike, double strike, vigilance, or
            // haste"), never as repeated "without" parts.
            let labels = self
                .excluded_static_abilities
                .iter()
                .filter_map(|ability| describe_filter_static_ability(*ability))
                .collect::<Vec<_>>();
            if let [leading @ .., last] = labels.as_slice()
                && !leading.is_empty()
            {
                if self.union_surface.without_keyword_list {
                    let separator = if leading.len() > 1 { "," } else { "" };
                    parts.push(format!("without {}{separator} or {last}", leading.join(", ")));
                } else {
                    parts.push(format!(
                        "that doesn't have {}, or {last}",
                        leading.join(", ")
                    ));
                }
            }
        } else {
            for ability in &self.excluded_static_abilities {
                if let Some(label) = describe_filter_static_ability(*ability) {
                    parts.push(format!("without {}", label));
                }
            }
        }
        if let Some(has) = self.has_cumulative_upkeep {
            parts.push(if has { "with cumulative upkeep" } else { "that doesn't have cumulative upkeep" }.into());
        }
        for marker in &self.excluded_ability_markers {
            parts.push(format!("without {}", marker.to_ascii_lowercase()));
        }
        if let Some(counter_requirement) = self
            .with_counter
            .filter(|_| !self.has_counter_requirement_after_zone_surface())
        {
            let (one_or_more, plural_noun, plural_subject) = self.counter_requirement_surface();
            parts.push(format!(
                "with {}{} on {}",
                if one_or_more { "one or more " } else { "" },
                describe_counter_constraint(counter_requirement, plural_noun),
                if plural_subject { "them" } else { "it" }
            ));
        }
        if let Some(counter_exclusion) = self.without_counter {
            let (plural_noun, plural_subject) = self.counter_exclusion_surface();
            // "target creature with no counters on it" (Heartless Act).
            if matches!(counter_exclusion, CounterConstraint::Any) {
                parts.push(format!(
                    "with no counters on {}",
                    if plural_subject { "them" } else { "it" }
                ));
            } else {
                parts.push(format!(
                    "without {} on {}",
                    describe_counter_constraint(counter_exclusion, plural_noun),
                    if plural_subject { "them" } else { "it" }
                ));
            }
        }
        if let Some(total_counters_parity) = self.total_counters_parity {
            match total_counters_parity {
                ParityRequirement::Odd | ParityRequirement::Even => parts.push(format!(
                    "with an {} number of counters on it",
                    total_counters_parity.explicit_label().unwrap_or("")
                )),
                ParityRequirement::Chosen => {
                    parts.push("with a number of counters on it of the chosen quality".to_string())
                }
                ParityRequirement::NotChosen => parts
                    .push("without a number of counters on it of the chosen quality".to_string()),
            }
        }
        if let Some(kind) = self.alternative_cast {
            parts.push(format!("with {}", describe_alternative_cast_kind(kind)));
        }
        if self.has_tap_activated_ability {
            parts.push("that has an activated ability with {T} in its cost".to_string());
        }
        if self.has_non_mana_activated_ability {
            parts.push("with an activated ability that isn't a mana ability".to_string());
        }
        if let Some(count) = self.min_activated_abilities {
            parts.push(format!("with {count} or more activated abilities"));
        }

        let has_source_exiled_constraint = self.tagged_constraints.iter().any(|constraint| {
            constraint.relation == TaggedOpbjectRelation::IsTaggedObject
                && constraint.tag.as_str() == crate::SOURCE_EXILED_TAG
        });
        let zone_part_index = parts.len();
        if let Some(zone) = self.zone {
            let zone_name = match zone {
                Zone::Battlefield => None,
                Zone::Graveyard => Some("graveyard"),
                Zone::Hand => Some("hand"),
                Zone::Library => Some("library"),
                Zone::Exile => Some("exile"),
                Zone::Stack => None,
                Zone::Command => Some("command zone"),
                Zone::Ante => Some("ante"),
                Zone::OutsideGame => Some("outside the game"),
            };
            if zone == Zone::Exile && has_source_exiled_constraint {
            } else if let Some(zone_name) = zone_name {
                if (self.foretold || self.warped) && zone == Zone::Exile {
                    parts.push("in exile".to_string());
                } else if self.has_owner_before_zone_surface() {
                    parts.push(format!("in {}", zone_name));
                } else if moved_collection
                    && zone == Zone::Graveyard
                    && self.owner == Some(PlayerFilter::You)
                {
                    parts.push("from your graveyard".to_string());
                } else if plural_collection
                    && zone == Zone::Graveyard
                    && self.owner == Some(PlayerFilter::Opponent)
                {
                    parts.push("in your opponents' graveyards".to_string());
                } else if let Some(owner) = &self.owner {
                    let preposition =
                        if OWNED_ZONE_AS_SOURCE.with(std::cell::Cell::get) { "from" } else { "in" };
                    parts.push(format!(
                        "{preposition} {} {}",
                        describe_possessive_player_filter(owner),
                        zone_name
                    ));
                } else if zone == Zone::Graveyard && self.single_graveyard {
                    parts.push("from a single graveyard".to_string());
                } else if zone == Zone::Graveyard {
                    parts.push(if counts_every_graveyard() {
                        "in all graveyards".to_string()
                    } else if collection == PLURAL_ORIGIN_COLLECTION {
                        "from graveyards".to_string()
                    } else if plural_collection {
                        "in graveyards".to_string()
                    } else {
                        "in a graveyard".to_string()
                    });
                } else {
                    parts.push(format!("in {}", zone_name));
                }
            }
        }

        // The zone locative, when the zone block above named one.
        let zone_part = (parts.len() == zone_part_index + 1).then_some(zone_part_index);

        if let Some(counter_requirement) = self
            .with_counter
            .filter(|_| self.has_counter_requirement_after_zone_surface())
        {
            let (one_or_more, plural_noun, plural_subject) = self.counter_requirement_surface();
            parts.push(format!(
                "with {}{} on {}",
                if one_or_more { "one or more " } else { "" },
                describe_counter_constraint(counter_requirement, plural_noun),
                if plural_subject { "them" } else { "it" }
            ));
        }

        let has_entered_battlefield_this_turn_clause = (self.entered_battlefield_this_turn
            || self.entered_battlefield_controller.is_some())
            && self.zone == Some(Zone::Battlefield);
        if has_entered_battlefield_this_turn_clause
            && self.entered_battlefield_controller.is_none()
            && owner_suffix.is_none()
            && let Some(controller) = controller_suffix.take()
        {
            parts.push(controller);
        }

        if has_entered_battlefield_this_turn_clause {
            let clause = if let Some(controller) = &self.entered_battlefield_controller {
                match controller {
                    PlayerFilter::You => {
                        "that entered the battlefield under your control this turn".to_string()
                    }
                    PlayerFilter::Opponent => {
                        "that entered the battlefield under an opponent's control this turn"
                            .to_string()
                    }
                    PlayerFilter::Any => "that entered this turn".to_string(),
                    other => format!(
                        "that entered the battlefield under {} control this turn",
                        describe_possessive_player_filter(other)
                    ),
                }
            } else if self.has_entered_battlefield_explicit_surface() {
                "that entered the battlefield this turn".to_string()
            } else {
                "that entered this turn".to_string()
            };
            parts.push(clause);
        }

        if self.turned_face_up_this_turn {
            parts.push("that was turned face up this turn".to_string());
        }

        if self.put_onto_battlefield_with_source {
            let source = self
                .put_onto_battlefield_with_source_surface
                .as_ref()
                .map(SourceReferenceSurface::display_text)
                .unwrap_or_else(|| "this permanent".to_string());
            parts.push(format!("put onto the battlefield with {source}"));
        }

        if self.assimilated_with_source {
            let source = self
                .assimilated_with_source_surface
                .as_ref()
                .map(SourceReferenceSurface::display_text)
                .unwrap_or_else(|| "this permanent".to_string());
            parts.push(format!("assimilated with {source}"));
        }

        if self.created_with_source {
            let source = self
                .created_with_source_surface
                .as_ref()
                .map(SourceReferenceSurface::display_text)
                .unwrap_or_else(|| "this permanent".to_string());
            parts.push(format!("created with {source}"));
        }

        if self.milled_into_graveyard_this_turn {
            parts.push("that was milled this turn".to_string());
        }

        // The graveyard-entry history agrees with a plural collection noun.
        let put_there = if plural_noun {
            "that were put there"
        } else {
            "that was put there"
        };
        if self.entered_graveyard_from_library_this_turn && self.zone == Some(Zone::Graveyard) {
            parts.push(format!("{put_there} from their library this turn"));
        } else if self.entered_graveyard_not_from_battlefield_this_turn
            && self.zone == Some(Zone::Graveyard)
        {
            parts.push(format!(
                "{put_there} from anywhere other than the battlefield this turn"
            ));
        } else if self.entered_graveyard_from_battlefield_this_turn
            && self.zone == Some(Zone::Graveyard)
        {
            parts.push(format!("{put_there} from the battlefield this turn"));
        } else if self.entered_graveyard_this_turn && self.zone == Some(Zone::Graveyard) {
            let clause = match self.graveyard_entry_history_surface() {
                Some(GraveyardEntryHistorySurface::PutThereFromAnywhereThisTurn) => {
                    format!("{put_there} from anywhere this turn")
                }
                _ => format!("{put_there} this turn"),
            };
            parts.push(clause);
        }
        if self.not_put_into_graveyard_this_combat {
            parts.push("that wasn't put there this combat".to_string());
        }
        if self.surveilled_this_turn {
            parts.push("you've surveilled this turn".to_string());
        }
        if self.fought_this_turn {
            parts.push("that fought this turn".to_string());
        }
        if self.attacking_battle {
            parts.push("attacking a battle".to_string());
        }
        if self.attacking_planeswalker {
            parts.push("attacking a planeswalker".to_string());
        }
        if let Some(constraint) = &self.counters_put_on_this_turn {
            parts.push(describe_counters_put_on_this_turn_constraint(constraint));
        }
        if let Some(constraint) = &self.counter_source_history {
            parts.push(describe_counter_source_history_constraint(constraint));
        }
        if let Some(player) = &self.discarded_or_cycled_this_turn_by {
            let actor = describe_player_filter(player);
            parts.push(format!("{actor} cycled or discarded this turn"));
        }

        if self.was_dealt_damage_this_turn {
            parts.push("that was dealt damage this turn".to_string());
        }
        if self.dealt_damage_this_turn {
            parts.push("that dealt damage this turn".to_string());
        }
        if let Some(damager) = &self.dealt_damage_by_source_this_turn {
            let source = match damager {
                crate::DamagedBySource::ThisCreature => "this creature",
                crate::DamagedBySource::EquippedCreature => "equipped creature",
                crate::DamagedBySource::EnchantedCreature => "enchanted creature",
            };
            parts.push(format!("that was dealt damage by {source} this turn"));
        }
        if self.was_dealt_damage_by_source_this_game {
            parts.push("that this source has dealt damage to this game".to_string());
        }
        if let Some(player) = &self.dealt_damage_to_player_this_turn {
            parts.push(format!(
                "that dealt {}damage to {} this turn",
                if self.dealt_damage_to_player_this_turn_combat_only {
                    "combat "
                } else {
                    ""
                },
                if *player == PlayerFilter::Any {
                    "a player".to_string()
                } else {
                    describe_player_filter(player)
                }
            ));
        }
        if self.drawn_this_turn {
            parts.push("drawn this turn".to_string());
        }
        if let Some(player) = &self.last_drawn_this_turn {
            parts.push(format!(
                "drawn last this turn by {}",
                describe_player_filter(player)
            ));
        }

        parts.extend(chosen_trailing_qualifiers);

        if let Some(owner) = &self.group_member_of { parts.push(format!("in group owned by {}", describe_counter_holder(owner))); }
        if let Some(member) = &self.same_group_as { parts.push(format!("in the same group as {}", describe_counter_holder(member))); }
        if let Some(attached_to) = &self.attached_to_object {
            parts.push(format!("attached to {}", attached_host_description(attached_to)));
        }
        if let Some(host) = &self.could_enchant_object {
            // A tagged host is a back-reference ("it", "that creature").
            let mut untagged = host.as_ref().clone();
            untagged.tagged_constraints.clear();
            let host_text = if host.tagged_constraints.is_empty() {
                host.description()
            } else if untagged == ObjectFilter::default() {
                "it".to_string()
            } else {
                format!("that {}", untagged.description())
            };
            parts.push(format!("that could enchant {host_text}"));
        }
        // "enchanted creature" / "equipped creature" already names the object
        // the source is attached to (CR 303.4e, 301.5c); a source-only
        // attachment test on the same filter repeats it.
        let attachment_named_by_tag = self.tagged_constraints.iter().any(|constraint| {
            constraint.relation == TaggedOpbjectRelation::IsTaggedObject
                && matches!(constraint.tag.as_str(), "enchanted" | "equipped" | "fortified")
        });
        let source_only_attachment = self.with_attached_object.as_deref().is_some_and(|attached| {
            let mut probe = attached.clone();
            probe.source_surface = None;
            probe == ObjectFilter::source()
        });
        if let Some(with_attached) = &self.with_attached_object
            && attached_adjective.is_none()
            && !(attachment_named_by_tag && source_only_attachment)
        {
            let inner = with_attached.description();
            let surfaced = if inner.starts_with("another ") || inner.starts_with("other ") {
                inner
            } else {
                ensure_indefinite_article(inner)
            };
            parts.push(format!("with {surfaced} attached to it"));
        }
        if let Some(controlled) = &self.controller_controls {
            parts.push(format!(
                "whose controller controls {}",
                ensure_indefinite_article(controlled.description())
            ));
        }
        if let Some(without_attached) = &self.without_attached_object {
            let is_aura = without_attached.zone == Some(Zone::Battlefield)
                && without_attached.card_types == [CardType::Enchantment]
                && without_attached.subtypes == [Subtype::Aura]
                && {
                    let mut semantic = (**without_attached).clone();
                    semantic.zone = None;
                    semantic.card_types.clear();
                    semantic.subtypes.clear();
                    semantic == ObjectFilter::default()
                };
            if is_aura {
                parts.push("that isn't enchanted".to_string());
            } else {
                parts.push(format!(
                    "without {} attached to it",
                    ensure_indefinite_article(without_attached.description())
                ));
            }
        }
        if let Some(attached_to_player) = &self.attached_to_player {
            parts.push(format!("attached to {}", attached_to_player.description()));
        }

        let mut appended_targeting_only = false;
        if self.targets_only_player.is_some() || self.targets_only_object.is_some() {
            let mut target_fragments = Vec::new();
            if let Some(player_filter) = &self.targets_only_player {
                let mut text = describe_player_filter(player_filter);
                if text != "you" {
                    text = ensure_indefinite_article(text);
                }
                target_fragments.push(text);
            }
            if let Some(object_filter) = &self.targets_only_object {
                let mut text = ensure_indefinite_article(object_filter.description());
                if let Some(count) = self.target_count
                    && count.is_single()
                    && (text.starts_with("a ") || text.starts_with("an "))
                {
                    if let Some(rest) = text.strip_prefix("a ") {
                        text = format!("a single {rest}");
                    } else if let Some(rest) = text.strip_prefix("an ") {
                        text = format!("a single {rest}");
                    }
                }
                target_fragments.push(text);
            }
            if !target_fragments.is_empty() {
                let target_text = if target_fragments.len() == 2
                    && self.targets_only_any_of
                    && target_fragments[0] == "a player"
                    && target_fragments[1].starts_with("a single ")
                    && matches!(self.union_connective(), ObjectFilterUnionConnective::Or)
                {
                    // "targets only a single permanent or player" (Radiate,
                    // Chef's Kiss): the single-object noun leads.
                    format!("{} or player", target_fragments[1])
                } else if target_fragments.len() == 2 {
                    let joiner = if self.targets_only_any_of {
                        match self.union_connective() {
                            ObjectFilterUnionConnective::Or => "or",
                            ObjectFilterUnionConnective::AndOr => "and/or",
                        }
                    } else {
                        "and"
                    };
                    format!("{} {} {}", target_fragments[0], joiner, target_fragments[1])
                } else {
                    target_fragments[0].clone()
                };
                // "target spell with a single target if that target is you"
                // (Reflecting Mirror): exactly one target, and that target is
                // the named player.
                if self.targets_only_object.is_none()
                    && target_fragments.len() == 1
                    && self.has_single_target_if_that_target_surface()
                    && self.target_count.is_some_and(|count| count.is_single() && count.min == 1)
                {
                    parts.push(format!("with a single target if that target is {target_text}"));
                } else {
                    parts.push(format!("that targets only {target_text}"));
                }
                appended_targeting_only = true;
            }
        }

        if let Some(count) = self.target_count
            && !appended_targeting_only
        {
            let phrase = if count.is_single() {
                Some("with a single target".to_string())
            } else if let Some(max) = count.max {
                if count.min == max {
                    Some(format!("with {} targets", max))
                } else if count.min == 0 {
                    Some(format!("with up to {} targets", max))
                } else {
                    Some(format!("with between {} and {} targets", count.min, max))
                }
            } else if count.min == 0 {
                Some("with any number of targets".to_string())
            } else if count.min == 1 {
                // "a spell with one or more targets" (Voracious
                // Bibliophile, Wyll's Reversal).
                Some("with one or more targets".to_string())
            } else {
                Some(format!("with at least {} targets", count.min))
            };
            if let Some(phrase) = phrase {
                parts.push(phrase);
            }
        }

        if !appended_targeting_only {
            let mut target_fragments = Vec::new();
            if let Some(player_filter) = &self.targets_player {
                let mut text = describe_player_filter(player_filter);
                if text != "you" {
                    text = ensure_indefinite_article(text);
                }
                target_fragments.push(text);
            }
            if let Some(object_filter) = &self.targets_object {
                target_fragments.push(ensure_indefinite_article(object_filter.description()));
            }
            if !target_fragments.is_empty() {
                let target_text = if target_fragments.len() == 2 {
                    let joiner = if self.targets_any_of {
                        match self.union_connective() {
                            ObjectFilterUnionConnective::Or => "or",
                            ObjectFilterUnionConnective::AndOr => "and/or",
                        }
                    } else {
                        "and"
                    };
                    format!("{} {} {}", target_fragments[0], joiner, target_fragments[1])
                } else {
                    target_fragments[0].clone()
                };
                parts.push(format!("that targets {target_text}"));
            }
        }

        if let Some(targetability) = &self.could_be_targeted_by {
            let stack_text = match &targetability.stack_object {
                ObjectRef::Target => "that spell",
                ObjectRef::Tagged(tag)
                    if matches!(tag.as_str(), "triggering" | "__it__" | "it") =>
                {
                    "that spell"
                }
                ObjectRef::Tagged(tag) if tag.as_str().contains("copied") => "the copy",
                ObjectRef::Tagged(_) | ObjectRef::Specific(_) | ObjectRef::FilterCandidate => {
                    "that object"
                }
            };
            parts.push(format!("{stack_text} could target"));
        }

        if let Some(source_filter) = &self.not_targeted_by_ability_from {
            parts.push(format!(
                "that isn't the target of an ability from {}",
                source_filter.description()
            ));
        }
        if let Some(would) = &self.would_act_on {
            parts.push(format!("that would {}", would.description()));
        }

        let text = correct_leading_indefinite_article(parts.join(" "));
        if recording_filter_phrase() {
            let article = parts.len() > 1 && parts[0] == "a";
            let exclusion = match parts.first().map(String::as_str) {
                Some("another") => Some(FilterExclusionWord::Another),
                Some("other") => Some(FilterExclusionWord::Other),
                _ => None,
            };
            let after_lead = usize::from(article || exclusion.is_some());
            record_filter_phrase(RecordedFilterPhrase {
                text_len: text.len(),
                // "a" may have been corrected to "an".
                article_len: if article {
                    text.len() - parts[1..].join(" ").len()
                } else {
                    0
                },
                exclusion,
                target: parts.get(after_lead).is_some_and(|part| part == "target"),
                // The head opens the phrase when only the article or the
                // exclusion word precedes it.
                head_start: (head_noun_index == after_lead && recorded_head.is_some())
                    .then(|| text.len() - parts[after_lead..].join(" ").len()),
                head_at: recorded_head
                    .is_some()
                    .then(|| text.len() - parts[head_noun_index..].join(" ").len()),
                head_noun: recorded_head.is_some().then_some(head_noun_kind),
                // A suffix of the joined parts starts at a fixed distance
                // from the end of the phrase.
                qualifiers_at: recorded_head.is_some().then(|| {
                    text.len()
                        - parts
                            .get(qualifier_index..)
                            .map_or(0, |rest| rest.join(" ").len())
                }),
                zone: zone_part.zip(self.zone).map(|(index, zone)| {
                    let start = text.len() - parts[index..].join(" ").len();
                    (zone, start, start + parts[index].len())
                }),
                head: recorded_head,
                generic_head: generic_head_noun,
                controller: recorded_controller,
            });
        }
        text
    }
}

fn describe_mana_symbol_for_filter(symbol: ManaSymbol) -> String {
    match symbol {
        ManaSymbol::White => "{W}".to_string(),
        ManaSymbol::Blue => "{U}".to_string(),
        ManaSymbol::Black => "{B}".to_string(),
        ManaSymbol::Red => "{R}".to_string(),
        ManaSymbol::Green => "{G}".to_string(),
        ManaSymbol::Colorless => "{C}".to_string(),
        ManaSymbol::Generic(value) => format!("{{{value}}}"),
        ManaSymbol::Snow => "{S}".to_string(),
        ManaSymbol::Life(_) => "{P}".to_string(),
        ManaSymbol::X => "{X}".to_string(),
    }
}

fn describe_mana_symbol_list(symbols: &[ManaSymbol]) -> String {
    describe_filter_union_list(
        symbols
            .iter()
            .copied()
            .map(describe_mana_symbol_for_filter)
            .collect(),
        ObjectFilterUnionConnective::Or,
        false,
    )
}

/// Factor a shared object domain around a characteristic/capability union.
///
/// This is the executable shape of phrases such as "land that is snow or
/// could produce {C}": the land domain applies to both arms, while being snow
/// and mana-production capability remain independent predicates.
fn describe_characteristic_or_mana_production_union(filter: &ObjectFilter) -> Option<String> {
    let [first, second] = filter.any_of.as_slice() else {
        return None;
    };

    fn supertype_branch(branch: &ObjectFilter) -> Option<Supertype> {
        let [supertype] = branch.supertypes.as_slice() else {
            return None;
        };
        let mut remainder = branch.clone();
        remainder.supertypes.clear();
        (remainder == ObjectFilter::default()).then_some(*supertype)
    }

    fn mana_branch(branch: &ObjectFilter) -> Option<&[ManaSymbol]> {
        if branch.could_produce_mana.is_empty() {
            return None;
        }
        let mut remainder = branch.clone();
        remainder.could_produce_mana.clear();
        (remainder == ObjectFilter::default()).then_some(branch.could_produce_mana.as_slice())
    }

    let (supertype, mana) = supertype_branch(first)
        .zip(mana_branch(second))
        .or_else(|| supertype_branch(second).zip(mana_branch(first)))?;
    let mut shared = filter.clone();
    shared.any_of.clear();
    let subject = shared.description();
    let copula = if shared.has_plural_object_noun_surface() {
        "are"
    } else {
        "is"
    };
    Some(format!(
        "{subject} that {copula} {} or could produce {}",
        supertype.name(),
        describe_mana_symbol_list(mana)
    ))
}

/// The object an attachment is attached to: "a creature", or the source
/// itself. A source host Oracle names by the card's name (surfaced as the
/// bare demonstrative) is the card's own self-reference noun ("each Aura
/// and Equipment attached to this creature", Kellan, the Fae-Blooded).
fn attached_host_description(attached_to: &ObjectFilter) -> String {
    if !attached_to.source {
        return ensure_indefinite_article(attached_to.description());
    }
    let mut host = attached_to.clone();
    host.zone = None;
    let surface = host.source_surface.take();
    if host == ObjectFilter::source()
        && matches!(&surface, Some(SourceReferenceSurface::ThisPermanentType(noun)) if noun == "this")
    {
        return this_perm().to_string();
    }
    attached_to.description()
}

fn source_reference_surface_text(surface: &SourceReferenceSurface) -> String {
    surface.display_text()
}

/// "a permanent you control or a card from your hand or graveyard" (Lich's
/// Mastery): one plain controlled-permanent arm plus plain owned-card arms
/// in your hand, graveyard, or library.
fn describe_controlled_permanent_or_owned_zone_card_union(filter: &ObjectFilter) -> Option<String> {
    if filter.any_of.len() < 2 {
        return None;
    }
    let mut outer = filter.clone();
    outer.any_of.clear();
    outer.union_surface = ObjectFilterUnionSurface::default();
    if outer != ObjectFilter::default() {
        return None;
    }
    let plain = |branch: &ObjectFilter| {
        let mut rest = branch.clone();
        rest.zone = None;
        rest.controller = None;
        rest.owner = None;
        rest.union_surface = ObjectFilterUnionSurface::default();
        rest == ObjectFilter::default()
    };
    let mut battlefield = false;
    let mut zones = Vec::new();
    for branch in &filter.any_of {
        if !plain(branch) {
            return None;
        }
        match (branch.zone, branch.controller.as_ref(), branch.owner.as_ref()) {
            (Some(Zone::Battlefield), Some(PlayerFilter::You), None) if !battlefield => {
                battlefield = true;
            }
            (Some(zone @ (Zone::Hand | Zone::Graveyard | Zone::Library)), None, Some(PlayerFilter::You))
                if !zones.contains(&zone) =>
            {
                zones.push(zone);
            }
            _ => return None,
        }
    }
    if !battlefield || zones.is_empty() {
        return None;
    }
    let zone_names = zones
        .iter()
        .map(|zone| match zone {
            Zone::Hand => "hand",
            Zone::Graveyard => "graveyard",
            _ => "library",
        })
        .collect::<Vec<_>>();
    let zone_text = match zone_names.as_slice() {
        [one] => one.to_string(),
        [first, second] => format!("{first} or {second}"),
        [rest @ .., last] => format!("{}, or {last}", rest.join(", ")),
        [] => return None,
    };
    Some(format!("permanent you control or a card from your {zone_text}"))
}

/// Compact a controlled battlefield set coordinated with the same class of
/// owned cards in every nonbattlefield zone.
pub fn describe_controlled_battlefield_and_owned_nonbattlefield_card_union(
    filter: &ObjectFilter,
) -> Option<String> {
    if !filter.has_conjunctive_set_surface() || filter.any_of.len() != 8 {
        return None;
    }

    let mut outer = filter.clone();
    outer.any_of.clear();
    outer.union_surface = ObjectFilterUnionSurface::default();
    if outer != ObjectFilter::default() {
        return None;
    }

    let battlefield_index = filter.any_of.iter().position(|branch| {
        branch.zone == Some(Zone::Battlefield)
            && branch.controller == Some(PlayerFilter::You)
            && branch.owner.is_none()
    })?;
    let battlefield = &filter.any_of[battlefield_index];
    let mut battlefield_basis = battlefield.clone();
    battlefield_basis.zone = None;
    battlefield_basis.controller = None;

    let nonbattlefield_branches = filter
        .any_of
        .iter()
        .enumerate()
        .filter(|(index, _)| *index != battlefield_index)
        .map(|(_, branch)| branch.clone())
        .collect::<Vec<_>>();
    let nonbattlefield = ObjectFilter::from(crate::filter_model::ObjectFilterFields {
        any_of: nonbattlefield_branches,
        ..crate::filter_model::ObjectFilterFields::from(ObjectFilter::default())
    });
    let mut common = nonbattlefield_card_union_basis(&nonbattlefield)?;
    if common.owner != Some(PlayerFilter::You) || common.controller.is_some() {
        return None;
    }
    common.owner = None;
    // Card/permanent noun and plurality describe their distinct domains;
    // every executable object predicate must still agree.
    common.set_explicit_card_noun(false);
    common.set_plural_object_noun_surface(false);
    battlefield_basis.set_explicit_card_noun(false);
    battlefield_basis.set_plural_object_noun_surface(false);
    if common != battlefield_basis {
        return None;
    }
    let owned_cards = describe_owned_nonbattlefield_card_union(&nonbattlefield)?;

    let mut battlefield_surface = battlefield.clone();
    battlefield_surface.set_plural_object_noun_surface(false);
    Some(format!(
        "{} and {owned_cards}",
        describe_count_filter_subject(&battlefield_surface)
    ))
}

// Recover a complete zone complement even when an enclosing union flattened
// its arms. Group only identical card predicates, leaving all outer constraints
// and unrelated alternatives intact.
fn group_nonbattlefield_card_domains(filter: &ObjectFilter) -> Option<ObjectFilter> {
    if filter.union_connective() != ObjectFilterUnionConnective::Or || filter.any_of.len() <= 7 {
        return None;
    }
    fn basis(arm: &ObjectFilter) -> Option<ObjectFilter> {
        let zone = arm.zone?;
        if matches!(zone, Zone::Battlefield | Zone::OutsideGame) || !arm.has_explicit_card_noun() {
            return None;
        }
        let mut result = arm.clone();
        result.zone = None;
        if zone == Zone::Stack {
            if result.stack_kind != Some(StackObjectKind::Spell) {
                return None;
            }
            result.stack_kind = None;
        }
        Some(result)
    }
    for seed in &filter.any_of {
        let Some(common) = basis(seed) else {
            continue;
        };
        let indices: Vec<_> = filter
            .any_of
            .iter()
            .enumerate()
            .filter_map(|(i, arm)| (basis(arm).as_ref() == Some(&common)).then_some(i))
            .collect();
        let grouped = ObjectFilter::from(crate::filter_model::ObjectFilterFields {
            any_of: indices.iter().map(|&i| filter.any_of[i].clone()).collect(),
            ..crate::filter_model::ObjectFilterFields::from(ObjectFilter::default())
        });
        if describe_nonbattlefield_card_union(&grouped).is_none() {
            continue;
        }
        let mut result = filter.clone();
        result.any_of = filter
            .any_of
            .iter()
            .enumerate()
            .filter_map(|(i, arm)| {
                if i == indices[0] {
                    Some(grouped.clone())
                } else if indices.contains(&i) {
                    None
                } else {
                    Some(arm.clone())
                }
            })
            .collect();
        return Some(result);
    }
    None
}

/// Extract the common card predicate over every actual nonbattlefield
/// game zone. OutsideGame is not a zone (CR 400.11); stack arms select
/// spells rather than stack abilities.
fn nonbattlefield_card_union_basis(filter: &ObjectFilter) -> Option<ObjectFilter> {
    if filter.union_connective() != ObjectFilterUnionConnective::Or || filter.any_of.len() != 7 {
        return None;
    }
    let mut outer = filter.clone();
    outer.any_of.clear();
    outer.union_surface = ObjectFilterUnionSurface::default();
    if outer != ObjectFilter::default() {
        return None;
    }
    let mut zones = std::collections::HashSet::new();
    let mut basis: Option<ObjectFilter> = None;
    for arm in &filter.any_of {
        let zone = arm.zone?;
        if matches!(zone, Zone::Battlefield | Zone::OutsideGame) || !zones.insert(zone) {
            return None;
        }
        let mut candidate = arm.clone();
        candidate.zone = None;
        if zone == Zone::Stack {
            if candidate.stack_kind != Some(StackObjectKind::Spell) {
                return None;
            }
            candidate.stack_kind = None;
        }
        if !candidate.has_explicit_card_noun() {
            return None;
        }
        match &basis {
            Some(base) if *base != candidate => return None,
            None => basis = Some(candidate),
            _ => {}
        }
    }
    basis
}

fn describe_nonbattlefield_card_union(filter: &ObjectFilter) -> Option<String> {
    Some(format!(
        "{} not on the battlefield",
        nonbattlefield_card_union_basis(filter)?.description()
    ))
}

/// "creature cards you own in any zone other than the battlefield or the
/// stack" (The Muckslinger Gang): one owner-scoped card predicate over exactly
/// the six game zones other than the battlefield and the stack (CR 400.11:
/// outside the game is not a zone). Any other partial domain is not certified.
pub fn describe_owned_non_battlefield_or_stack_card_union(filter: &ObjectFilter) -> Option<String> {
    if filter.union_connective() != ObjectFilterUnionConnective::Or || filter.any_of.len() != 6 {
        return None;
    }
    let mut outer = filter.clone();
    outer.any_of.clear();
    outer.union_surface = ObjectFilterUnionSurface::default();
    if outer != ObjectFilter::default() {
        return None;
    }
    let mut zones = std::collections::HashSet::new();
    let mut basis: Option<ObjectFilter> = None;
    for arm in &filter.any_of {
        let zone = arm.zone?;
        if matches!(zone, Zone::Battlefield | Zone::Stack | Zone::OutsideGame)
            || !zones.insert(zone)
        {
            return None;
        }
        let mut candidate = arm.clone();
        candidate.zone = None;
        if !candidate.has_explicit_card_noun() {
            return None;
        }
        match &basis {
            Some(base) if *base != candidate => return None,
            None => basis = Some(candidate),
            _ => {}
        }
    }
    let mut basis = basis?;
    if basis.owner != Some(PlayerFilter::You) || basis.controller.is_some() {
        return None;
    }
    basis.owner = None;
    basis.set_plural_object_noun_surface(false);
    let description = basis.description();
    let noun = description
        .strip_prefix("an ")
        .or_else(|| description.strip_prefix("a "))
        .or_else(|| description.strip_prefix("the "))
        .unwrap_or(&description)
        .trim();
    let noun = noun.strip_suffix(" card")?.trim();
    Some(if noun.is_empty() {
        "cards you own in any zone other than the battlefield or the stack".to_string()
    } else {
        format!("{noun} cards you own in any zone other than the battlefield or the stack")
    })
}

/// Render an owner-scoped complete card domain without certifying a partial
/// set of zones or dropping its shared card predicates.
pub fn describe_owned_nonbattlefield_card_union(filter: &ObjectFilter) -> Option<String> {
    let mut shared_basis = nonbattlefield_card_union_basis(filter)?;
    if shared_basis.owner != Some(PlayerFilter::You) || shared_basis.controller.is_some() {
        return None;
    }
    shared_basis.owner = None;
    shared_basis.set_plural_object_noun_surface(false);
    let description = shared_basis.description();
    let noun = description
        .strip_prefix("an ")
        .or_else(|| description.strip_prefix("a "))
        .or_else(|| description.strip_prefix("the "))
        .unwrap_or(&description)
        .trim();
    let noun = noun.strip_suffix(" card")?.trim();
    if noun.is_empty() {
        Some("cards you own that aren't on the battlefield".to_string())
    } else {
        Some(format!(
            "{noun} cards you own that aren't on the battlefield"
        ))
    }
}

/// An owner-scoped union of bare zones ("all cards from all opponents'
/// hands and graveyards") — the generic branch join would lose the owner
/// and mangle pluralization.
pub fn describe_owner_scoped_zone_union(filter: &ObjectFilter) -> Option<String> {
    if filter.any_of.len() != 2 || !matches!(filter.owner, Some(PlayerFilter::Opponent)) {
        return None;
    }
    let mut zones = Vec::with_capacity(filter.any_of.len());
    for branch in &filter.any_of {
        let zone = branch.zone?;
        let probe = ObjectFilter::from(crate::filter_model::ObjectFilterFields {
            zone: Some(zone),
            ..crate::filter_model::ObjectFilterFields::from(ObjectFilter::default())
        });
        if branch != &probe {
            return None;
        }
        zones.push(match zone {
            Zone::Hand => "hands",
            Zone::Graveyard => "graveyards",
            Zone::Library => "libraries",
            _ => return None,
        });
    }
    let outer_probe = ObjectFilter::from(crate::filter_model::ObjectFilterFields {
        owner: filter.owner.clone(),
        any_of: filter.any_of.clone(),
        union_surface: filter.union_surface,
        ..crate::filter_model::ObjectFilterFields::from(ObjectFilter::default())
    });
    if filter != &outer_probe {
        return None;
    }
    Some(format!(
        "cards from all opponents' {} and {}",
        zones[0], zones[1]
    ))
}

/// Compact mirrored ownership/controller branches while preserving their
/// shared object constraints.
///
/// `(permanent owned by you) OR (permanent controlled by you)` is the typed
/// form of Oracle's "a permanent you own or control". The two branches must
/// otherwise be identical so genuinely distinct selectors remain expanded.
/// Oracle uses the possessive for the bare commander subject — "Whenever **your
/// commander** deals combat damage to a player" — and reserves the indefinite
/// "a commander you own" for the cross-zone value reference, e.g. Cloudkill's
/// "the greatest mana value of a commander you own on the battlefield or in the
/// command zone". Those value references are zone unions whose arms do not carry
/// `owner`, so requiring an explicit `owner: You` on a bare, otherwise-unqualified
/// commander filter separates the two without a scorer rewrite (a REWRITES pair
/// collapsing the two spellings damaged Cloudkill and Majestic Genesis, whose
/// oracle really does say "a commander you own").
fn describe_possessive_commander_subject(filter: &ObjectFilter) -> Option<String> {
    if !filter.is_commander
        || filter.owner != Some(PlayerFilter::You)
        || !matches!(filter.controller, None | Some(PlayerFilter::You))
        || !matches!(filter.zone, None | Some(Zone::Battlefield))
        || !filter.any_of.is_empty()
    {
        return None;
    }
    // Anything the possessive cannot express keeps the spelled-out form.
    if !filter.card_types.is_empty()
        || !filter.all_card_types.is_empty()
        || !filter.subtypes.is_empty()
        || !filter.all_subtypes.is_empty()
        || !filter.supertypes.is_empty()
        || !filter.excluded_card_types.is_empty()
        || !filter.excluded_subtypes.is_empty()
        || !filter.tagged_constraints.is_empty()
        || filter.name.is_some()
        || filter.shares_name_with_named_action_objects.is_some()
        || filter.name_noted_for.is_some()
        || filter.specific.is_some()
        || filter.token
        || filter.nontoken
        || filter.other
        || filter.power.is_some()
        || filter.toughness.is_some()
        || filter.mana_value.is_some()
        || filter.exact_mana_cost.is_some()
        || filter.mana_cost_payable_with.is_some()
        || filter.with_counter.is_some()
        || filter.without_counter.is_some()
        || filter.colors.is_some()
        || filter.attacking
        || filter.attacking_alone
        || filter.blocking_alone
        || filter.blocking
        || filter.tapped
        || filter.untapped
    {
        return None;
    }
    Some("your commander".to_string())
}

fn describe_you_own_or_control_union(filter: &ObjectFilter) -> Option<String> {
    if filter.union_connective() != ObjectFilterUnionConnective::Or {
        return None;
    }
    let mut outer = filter.clone();
    outer.any_of.clear();
    outer.union_surface = ObjectFilterUnionSurface::default();
    if outer != ObjectFilter::default() {
        return None;
    }
    let [first, second] = filter.any_of.as_slice() else {
        return None;
    };

    let (owned, controlled) = if first.owner == Some(PlayerFilter::You)
        && first.controller.is_none()
        && second.controller == Some(PlayerFilter::You)
        && second.owner.is_none()
    {
        (first, second)
    } else if second.owner == Some(PlayerFilter::You)
        && second.controller.is_none()
        && first.controller == Some(PlayerFilter::You)
        && first.owner.is_none()
    {
        (second, first)
    } else {
        return None;
    };

    let mut owned_base = owned.clone();
    owned_base.owner = None;
    let mut controlled_base = controlled.clone();
    controlled_base.controller = None;
    if owned_base != controlled_base {
        return None;
    }

    Some(format!(
        "{} you own or control",
        ensure_indefinite_article(owned_base.description())
    ))
}

fn relative_characteristic_selector_description(filter: &ObjectFilter) -> Option<String> {
    if !filter.any_of.is_empty() {
        return None;
    }
    let description = match (
        filter.card_types.as_slice(),
        filter.subtypes.as_slice(),
        filter.token,
    ) {
        ([card_type], [], false) => card_type.name().to_string(),
        ([], [subtype], false) => subtype.to_string(),
        ([], [], true) => "token".to_string(),
        _ => return None,
    };

    let mut remainder = filter.clone();
    remainder.card_types.clear();
    remainder.subtypes.clear();
    remainder.token = false;
    (remainder == ObjectFilter::default()).then_some(description)
}

pub fn describe_relative_characteristic_list_filter(filter: &ObjectFilter) -> Option<String> {
    if !filter.has_relative_characteristic_list_surface() {
        return None;
    }

    let mut base = filter.clone();
    let (selectors, negated) = if filter.any_of.len() >= 2 {
        let selectors = filter
            .any_of
            .iter()
            .map(relative_characteristic_selector_description)
            .collect::<Option<Vec<_>>>()?;
        base.any_of.clear();
        (selectors, false)
    } else if filter.subtypes.len() >= 2 && filter.excluded_subtypes.is_empty() {
        let selectors = filter
            .subtypes
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>();
        base.subtypes.clear();
        (selectors, false)
    } else if filter.excluded_subtypes.len() >= 2 && filter.subtypes.is_empty() {
        let selectors = filter
            .excluded_subtypes
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>();
        base.excluded_subtypes.clear();
        (selectors, true)
    } else if filter.type_or_subtype_union && filter.card_types.len() + filter.subtypes.len() >= 2 {
        let selectors = filter
            .card_types
            .iter()
            .map(|card_type| card_type.name().to_string())
            .chain(filter.subtypes.iter().map(ToString::to_string))
            .collect::<Vec<_>>();
        base.card_types.clear();
        base.subtypes.clear();
        (selectors, false)
    } else {
        return None;
    };

    base.type_or_subtype_union = false;
    base.set_relative_characteristic_list_surface(false);
    let base_description = base.description();
    let selector_description = if filter.has_explicit_union_branch_articles() {
        describe_filter_union_list(
            selectors
                .into_iter()
                .map(ensure_indefinite_article)
                .collect(),
            filter.union_connective(),
            filter.has_serial_or_list_surface(),
        )
    } else {
        ensure_indefinite_article(describe_filter_union_list(
            selectors,
            filter.union_connective(),
            filter.has_serial_or_list_surface(),
        ))
    };
    let relation = if negated { "that isn't" } else { "that's" };
    Some(format!(
        "{base_description} {relation} {selector_description}"
    ))
}

/// "black or artifact creature", "red or artifact source you control": a
/// shared outer selector narrowed by one color arm and one card-type arm.
/// The alternatives render in place of the shared color adjective.
pub fn describe_color_or_card_type_union(filter: &ObjectFilter) -> Option<String> {
    let [first, second] = filter.any_of.as_slice() else {
        return None;
    };
    let color_only = |branch: &ObjectFilter| {
        let color = branch.colors?;
        (*branch
            == ObjectFilter::from(crate::filter_model::ObjectFilterFields {
                colors: Some(color),
                ..crate::filter_model::ObjectFilterFields::from(ObjectFilter::default())
            }))
        .then_some(color)
    };
    let type_only = |branch: &ObjectFilter| match branch.card_types.as_slice() {
        [card_type] if *branch == ObjectFilter::default().with_type(*card_type) => {
            Some(*card_type)
        }
        _ => None,
    };
    let (color, card_type) = match (color_only(first), type_only(second)) {
        (Some(color), Some(card_type)) => (color, card_type),
        _ => (color_only(second)?, type_only(first)?),
    };
    if filter.colors.is_some() || filter.union_connective() != ObjectFilterUnionConnective::Or {
        return None;
    }
    let mut outer = filter.clone();
    outer.any_of.clear();
    let plain = outer.description();
    outer.colors = Some(color);
    let colored = outer.description();
    let plain_words = plain.split(' ').collect::<Vec<_>>();
    let colored_words = colored.split(' ').collect::<Vec<_>>();
    if colored_words.len() <= plain_words.len() {
        return None;
    }
    let prefix = plain_words
        .iter()
        .zip(&colored_words)
        .take_while(|(left, right)| left == right)
        .count();
    let inserted = colored_words.len() - plain_words.len();
    if colored_words[prefix + inserted..] != plain_words[prefix..] {
        return None;
    }
    let card_type_name = card_type.name().to_ascii_lowercase();
    let mut words = colored_words[..prefix + inserted]
        .iter()
        .map(|word| word.to_string())
        .collect::<Vec<_>>();
    words.push("or".to_string());
    words.push(card_type_name);
    words.extend(plain_words[prefix..].iter().map(|word| word.to_string()));
    Some(correct_leading_indefinite_article(words.join(" ")))
}

pub fn describe_branch_scoped_card_type_union(filter: &ObjectFilter) -> Option<String> {
    if filter.any_of.len() < 2 {
        return None;
    }

    // A source exclusion can belong to only one independently nouned arm,
    // as in `another creature you control or a land you control`. Factoring
    // the shared controller onto a single suffix would render that semantic
    // distinction ambiguously as `another creature or land you control`.
    // Let the general union renderer materialize the common scope on each arm
    // so the authored branch-local determiner remains explicit.
    let first_other = filter.any_of.first()?.other;
    if !filter.has_conjunctive_set_surface()
        && filter
            .any_of
            .iter()
            .skip(1)
            .any(|branch| branch.other != first_other)
    {
        return None;
    }

    let mut outer = filter.clone();
    outer.any_of.clear();
    let mut branches = filter.any_of.clone();
    // Serial characteristic lists are sometimes parsed as a left-associated
    // union tree. When the authored outer surface is conjunctive and a nested
    // node carries no semantic predicate of its own, flatten that container
    // for rendering so shared outer scope can qualify every list member.
    // The executable filter remains unchanged.
    if outer.has_conjunctive_set_surface() {
        let mut flattened = Vec::new();
        for branch in branches {
            let mut container = branch.clone();
            container.any_of.clear();
            if !branch.any_of.is_empty() && container == ObjectFilter::default() {
                flattened.extend(branch.any_of.clone());
            } else {
                flattened.push(branch);
            }
        }
        branches = flattened;
    }
    // The filter parser can distribute a shared state adjective over every
    // union arm while retaining controller/zone scope on the outer filter.
    // Factor those identical predicates back out before validating the arms
    // as characteristic selectors, preserving both semantics and the authored
    // shared surface ("untapped artifacts and/or creatures you control").
    if branches.iter().all(|branch| branch.tapped) {
        outer.tapped = true;
        for branch in &mut branches {
            branch.tapped = false;
        }
    }
    if branches.iter().all(|branch| branch.untapped) {
        outer.untapped = true;
        for branch in &mut branches {
            branch.untapped = false;
        }
    }
    if let Some(stack_kind) = branches
        .first()
        .and_then(|branch| branch.stack_kind)
        .filter(|stack_kind| {
            branches
                .iter()
                .all(|branch| branch.stack_kind == Some(*stack_kind))
        })
    {
        outer.stack_kind = Some(stack_kind);
        for branch in &mut branches {
            branch.stack_kind = None;
        }
    }
    if branches.iter().all(|branch| branch.has_mana_cost) {
        outer.has_mana_cost = true;
        for branch in &mut branches {
            branch.has_mana_cost = false;
        }
    }
    if branches
        .iter()
        .all(|branch| branch.has_phyrexian_mana_symbol)
    {
        outer.has_phyrexian_mana_symbol = true;
        for branch in &mut branches {
            branch.has_phyrexian_mana_symbol = false;
        }
    }

    let shared_card_noun = outer.has_explicit_card_noun()
        || matches!(
            outer.zone,
            Some(
                Zone::Graveyard
                    | Zone::Hand
                    | Zone::Library
                    | Zone::Exile
                    | Zone::Command
                    | Zone::OutsideGame
            )
        );
    let mut selectors = Vec::new();
    for branch in &branches {
        if !branch_scoped_union_arm_is_characteristic_selector(branch) {
            return None;
        }
        if shared_card_noun
            && branch.supertypes.len() == 1
            && branch.card_types.is_empty()
            && branch.subtypes.is_empty()
        {
            selectors.push(branch.supertypes[0].to_string());
        } else {
            selectors.push(branch.description());
        }
    }

    if !outer.card_types.is_empty()
        || !outer.all_card_types.is_empty()
        || !outer.excluded_card_types.is_empty()
        || !outer.subtypes.is_empty()
        || !outer.all_subtypes.is_empty()
        || outer.type_or_subtype_union
        || !outer.excluded_subtypes.is_empty()
        || !outer.supertypes.is_empty()
        || !outer.excluded_supertypes.is_empty()
        || outer.required_colors.is_some()
        || !outer.excluded_colors.is_empty()
        || outer.colorless
        || outer.multicolored
        || outer.monocolored
    {
        return None;
    }

    let selector = if filter.has_conjunctive_set_surface() {
        describe_conjunctive_filter_list(selectors)
    } else {
        describe_filter_union_list(selectors, filter.union_connective(), true)
    };
    let placeholder = if outer.has_explicit_card_noun()
        || matches!(
            outer.zone,
            Some(
                Zone::Graveyard
                    | Zone::Hand
                    | Zone::Library
                    | Zone::Exile
                    | Zone::Command
                    | Zone::OutsideGame
            )
        ) {
        "card"
    } else if outer.zone == Some(Zone::Stack) {
        "spell"
    } else {
        "permanent"
    };
    let replacement = if placeholder == "permanent" || selector.ends_with(placeholder) {
        selector
    } else {
        format!("{selector} {placeholder}")
    };
    let mut description =
        replace_first_description_word(&outer.description(), placeholder, &replacement)?;
    // A branch-local source exclusion already supplies the determiner
    // ("another Pest"). Do not retain the outer placeholder's article when
    // that selector becomes the coordinated list head.
    for doubled in ["a another ", "an another ", "a other ", "an other "] {
        if description.starts_with(doubled) {
            let determiner = doubled
                .split_once(' ')
                .map(|(_, remainder)| remainder)
                .unwrap_or(doubled);
            description.replace_range(..doubled.len(), determiner);
            break;
        }
    }
    // Re-evaluate the article against the complete rendered phrase. Shared
    // adjectives can precede the replacement noun ("a tapped artifact",
    // "a red instant"), so looking only at the first character of the
    // replacement incorrectly produced "an tapped" and "an red".
    Some(correct_leading_indefinite_article(description))
}

fn branch_scoped_union_arm_is_characteristic_selector(filter: &ObjectFilter) -> bool {
    let single_characteristic =
        filter.card_types.len() + filter.subtypes.len() + filter.supertypes.len() == 1
            && filter.all_card_types.is_empty();
    // The leaf parser currently preserves an intersecting phrase such as
    // `artifact creature` in both its permissive card-type list and its exact
    // all-types list. Treat that redundant representation as the same typed
    // selector instead of falling back to per-branch rendering, which loses
    // shared outer modifiers such as `nontoken`.
    let intersecting_card_types = filter.subtypes.is_empty()
        && filter.all_card_types.len() >= 2
        && (filter.card_types.is_empty() || filter.card_types == filter.all_card_types);
    if !filter.any_of.is_empty()
        || (!single_characteristic && !intersecting_card_types)
        || !filter.all_subtypes.is_empty()
        || filter.type_or_subtype_union
        || filter.zone.is_some()
        || filter.controller.is_some()
        || filter.owner.is_some()
    {
        return false;
    }

    let mut remainder = filter.clone();
    if remainder.tagged_constraints.iter().any(|constraint| {
        constraint.relation != TaggedOpbjectRelation::IsTaggedObject
            || !matches!(constraint.tag.as_str(), "enchanted" | "equipped")
    }) {
        return false;
    }
    remainder.card_types.clear();
    remainder.all_card_types.clear();
    remainder.subtypes.clear();
    remainder.all_subtypes.clear();
    remainder.supertypes.clear();
    remainder.excluded_card_types.clear();
    remainder.excluded_subtypes.clear();
    remainder.excluded_supertypes.clear();
    remainder.excluded_colors = ColorSet::new();
    remainder.zone = None;
    remainder.controller = None;
    remainder.owner = None;
    remainder.power = None;
    remainder.toughness = None;
    remainder.mana_value = None;
    // State adjectives may be scoped to just one arm while zone/controller
    // qualifiers live on the outer union (for example, "untapped artifacts
    // and/or creatures you control"). They are still valid characteristic
    // selectors and remain present in each arm's rendered description.
    remainder.tapped = false;
    remainder.untapped = false;
    // "Other" is a branch-local source exclusion, not a separate domain
    // predicate. Keep it on the rendered selector (for example,
    // "Skeletons you control and other Zombies you control") while allowing
    // the outer battlefield/controller scope to qualify the whole union.
    remainder.other = false;
    remainder.tagged_constraints.clear();
    remainder == ObjectFilter::default()
}

fn replace_first_description_word(text: &str, word: &str, replacement: &str) -> Option<String> {
    let start = text.match_indices(word).find_map(|(start, matched)| {
        let before_is_boundary =
            start == 0 || !text.as_bytes()[start.saturating_sub(1)].is_ascii_alphanumeric();
        let end = start + matched.len();
        let after_is_boundary = end == text.len() || !text.as_bytes()[end].is_ascii_alphanumeric();
        (before_is_boundary && after_is_boundary).then_some(start)
    })?;
    let end = start + word.len();
    Some(format!("{}{}{}", &text[..start], replacement, &text[end..]))
}

fn describe_simple_any_of_keyword_clause(
    any_of: &[ObjectFilter],
    connective: ObjectFilterUnionConnective,
) -> Option<String> {
    if any_of.len() < 2 {
        return None;
    }

    let mut labels = Vec::new();
    for filter in any_of {
        if !filter.any_of.is_empty() {
            return None;
        }

        let mut stripped = filter.clone();
        stripped.static_abilities.clear();
        stripped.excluded_static_abilities.clear();
        stripped.ability_markers.clear();
        stripped.excluded_ability_markers.clear();
        if stripped != ObjectFilter::default() {
            return None;
        }

        if filter.static_abilities.len() == 1 && filter.ability_markers.is_empty() {
            let label = describe_filter_static_ability(filter.static_abilities[0])?;
            labels.push(label.to_string());
            continue;
        }
        if filter.ability_markers.len() == 1 && filter.static_abilities.is_empty() {
            labels.push(filter.ability_markers[0].to_ascii_lowercase());
            continue;
        }

        return None;
    }

    Some(describe_filter_union_list(labels, connective, false))
}

/// Wording for [`PlayerFilter::MostLifeTiedAmong`] ("an opponent with the
/// most life among your opponents").
pub fn describe_most_life_tied_among(base: &PlayerFilter) -> String {
    match base {
        PlayerFilter::Opponent => "an opponent with the most life among your opponents".to_string(),
        PlayerFilter::Any => "a player with the most life or tied for most life".to_string(),
        other => format!(
            "{} with the most life or tied for most life among them",
            other.description()
        ),
    }
}

/// Wording for [`PlayerFilter::QuantityGreaterThanPlayer`] ("a player who
/// has more life than they do").
pub fn describe_quantity_greater_than_player(
    base: &PlayerFilter,
    other: &PlayerFilter,
    quantity: PlayerQuantity,
) -> String {
    let other_text = match other {
        PlayerFilter::You => "you do".to_string(),
        PlayerFilter::IteratedPlayer
        | PlayerFilter::Active
        | PlayerFilter::TaggedPlayer(_)
        | PlayerFilter::ChosenPlayer => "they do".to_string(),
        other => other.description(),
    };
    format!(
        "{} who has more {} than {other_text}",
        base.description(),
        quantity.noun_phrase()
    )
}

fn describe_distinct_source_threshold(sources: &ObjectFilter, minimum: u32) -> String {
    // "by this creature": the source itself is the only possible source.
    if sources.source && minimum <= 1 {
        return sources.description();
    }
    let sources = if let [subtype] = sources.subtypes.as_slice() {
        let mut remainder = sources.clone();
        remainder.subtypes.clear();
        if remainder.card_types == [CardType::Creature] {
            remainder.card_types.clear();
        }
        if remainder.zone == Some(Zone::Battlefield) {
            remainder.zone = None;
        }
        if remainder == ObjectFilter::default() {
            pluralize_count_terminal_word(&subtype.to_string())
        } else {
            let source = sources.description();
            let source = source
                .strip_prefix("an ")
                .or_else(|| source.strip_prefix("a "))
                .unwrap_or(&source);
            pluralize_count_terminal_word(source)
        }
    } else {
        let source = sources.description();
        let source = source
            .strip_prefix("an ")
            .or_else(|| source.strip_prefix("a "))
            .unwrap_or(&source);
        pluralize_count_terminal_word(source)
    };
    let minimum = crate::cardinal_word(minimum).unwrap_or_else(|| minimum.to_string());
    format!("{minimum} or more {sources}")
}

fn describe_possessive_player_filter(filter: &PlayerFilter) -> String {
    match filter {
        PlayerFilter::Any => "a player's".to_string(),
        PlayerFilter::You => "your".to_string(),
        PlayerFilter::NotYou => "a non-you player's".to_string(),
        PlayerFilter::Opponent => "an opponent's".to_string(),
        PlayerFilter::Teammate => "a teammate's".to_string(),
        PlayerFilter::PlayerToYourLeft => "the player to your left's".to_string(),
        PlayerFilter::OpponentToYourLeft => "the opponent to your left's".to_string(),
        PlayerFilter::Monarch => "the monarch's".to_string(),
        PlayerFilter::PlayerToYourRight => "the player to your right's".to_string(),
        PlayerFilter::Active => "the active player's".to_string(),
        PlayerFilter::Defending => format!("{}'s", defending_player_noun()),
        PlayerFilter::Attacking => "an attacking player's".to_string(),
        PlayerFilter::DamagedPlayer => "that player's".to_string(),
        PlayerFilter::EffectController => format!("{}'s", spell_caster_reference()),
        PlayerFilter::Specific(_) => "that player's".to_string(),
        PlayerFilter::MostLifeTied => "the chosen player's".to_string(),
        PlayerFilter::LowestLifeTied => "the chosen player's".to_string(),
        PlayerFilter::MostCardsInHand => "the player with the most cards in hand's".to_string(),
        PlayerFilter::CastCardTypeThisTurn(card_type) => format!(
            "a player who cast one or more {} spells this turn's",
            card_type.to_string().to_ascii_lowercase()
        ),
        PlayerFilter::TurnHistory(history) => format!("a player {}'s", history.relative_clause()),
        PlayerFilter::AttackedBySourceThisTurn => {
            "a player this creature attacked this turn's".to_string()
        }
        PlayerFilter::WasDealtDamageBySourceThisGame { base, this_turn } => format!(
            "{} this source has dealt damage to this {}'s",
            describe_player_filter(base),
            if *this_turn { "turn" } else { "game" }
        ),
        PlayerFilter::WasDealtCombatDamageBySourcesThisGame { base, sources } => format!(
            "{} dealt combat damage this game by {}'s",
            describe_player_filter(base),
            sources.description()
        ),
        PlayerFilter::LostLifeThisTurn { base } => {
            format!("{} who lost life this turn's", describe_player_filter(base))
        }
        PlayerFilter::WasDealtCombatDamageByDistinctSourcesThisTurn { .. } => {
            format!("{}'s", describe_player_filter(filter))
        }
        PlayerFilter::CardsInHandAtLeastMoreThanYou { base, count } => {
            let count_text = crate::cardinal_word(*count).unwrap_or_else(|| count.to_string());
            format!(
                "{} who has at least {count_text} more cards in hand than you do as you activate this ability's",
                describe_player_filter(base)
            )
        }
        PlayerFilter::HasMoreLifeThanYou { base } => {
            format!(
                "{} who has more life than you do as you activate this ability's",
                describe_player_filter(base)
            )
        }
        PlayerFilter::OpponentWithMoreControlledObjectsThan { fewer: true, .. } => {
            format!("{}'s", filter.description())
        }
        PlayerFilter::OpponentWithMoreControlledObjectsThan { player, filter, .. } => format!(
            "an opponent of {} who controls more {} than they do's",
            describe_player_filter(player),
            pluralize_count_terminal_word(&filter.description())
        ),
        PlayerFilter::ControlsMost { .. } | PlayerFilter::ControlsFewestTied { .. } | PlayerFilter::OwnsMatchingObject { .. } | PlayerFilter::ControlsMatchingObject { .. } | PlayerFilter::WithMatchingAttachments { .. } | PlayerFilter::MostLifeTiedAmong { .. } | PlayerFilter::QuantityGreaterThanPlayer { .. } => {
            format!("{}'s", filter.description())
        }
        PlayerFilter::OpponentOf(_) | PlayerFilter::PlayerToLeftOf(_) => {
            format!("{}'s", describe_player_filter(filter))
        }
        PlayerFilter::MaxSpeed {
            base,
            has_max_speed,
        } => {
            let verb = if *has_max_speed {
                "has max speed"
            } else {
                "doesn't have max speed"
            };
            format!("{} who {verb}'s", describe_player_filter(base))
        }
        PlayerFilter::ChosenPlayer if chosen_player_reads_as_that_player() => "that player's".to_string(),
        PlayerFilter::ChosenPlayer => "the chosen player's".to_string(),
        PlayerFilter::TaggedPlayer(_) => "that player's".to_string(),
        PlayerFilter::IteratedPlayer if iterated_player_reads_as_pronoun() => "their".to_string(),
        PlayerFilter::IteratedPlayer => "that player's".to_string(),
        PlayerFilter::TargetPlayerOrControllerOfTarget => {
            "that player or that object's controller's".to_string()
        }
        PlayerFilter::TargetPlayerOrRelatedPlayerOfTarget(relation) => {
            format!("that player or that object's {}'s", relation.noun())
        }
        PlayerFilter::Excluding { .. } if filter.is_opponents_attacking_event_defender() => {
            "an opponent attacking that player's".into()
        }
        PlayerFilter::Excluding { base, excluded } => format!(
            "{} other than {}",
            describe_possessive_player_filter(base),
            describe_possessive_player_filter(excluded)
        ),
        PlayerFilter::Target(inner) => {
            let base = match inner.as_ref() {
                PlayerFilter::Any => "target player".to_string(),
                other => format!("target {}", describe_player_filter(other)),
            };
            format!("{base}'s")
        }
        PlayerFilter::AliasedTarget(_) => "that player's".to_string(),
        PlayerFilter::ControllerOf(
            ObjectRef::Tagged(_) | ObjectRef::Target | ObjectRef::FilterCandidate,
        ) => "its controller's".to_string(),
        PlayerFilter::OwnerOf(ObjectRef::Tagged(_) | ObjectRef::Target) => {
            "its owner's".to_string()
        }
        PlayerFilter::ControllerOf(_) => "that object's controller's".to_string(),
        PlayerFilter::OwnerOf(_) => "that object's owner's".to_string(),
        PlayerFilter::AliasedOwnerOf(_) | PlayerFilter::AliasedControllerOf(_) => {
            "that player's".to_string()
        }
    }
}

pub(crate) fn describe_player_filter(filter: &PlayerFilter) -> String {
    match filter {
        PlayerFilter::Any => "player".to_string(),
        PlayerFilter::You => "you".to_string(),
        PlayerFilter::NotYou => "player other than you".to_string(),
        PlayerFilter::Opponent => "opponent".to_string(),
        PlayerFilter::Teammate => "teammate".to_string(),
        PlayerFilter::PlayerToYourLeft => "the player to your left".to_string(),
        PlayerFilter::OpponentToYourLeft => "the opponent to your left".to_string(),
        PlayerFilter::Monarch => "the monarch".to_string(),
        PlayerFilter::PlayerToYourRight => "the player to your right".to_string(),
        PlayerFilter::Active => "active player".to_string(),
        PlayerFilter::Defending => defending_player_noun().to_string(),
        PlayerFilter::Attacking => "attacking player".to_string(),
        PlayerFilter::DamagedPlayer => "that player".to_string(),
        PlayerFilter::EffectController => spell_caster_reference(),
        PlayerFilter::Specific(_) => "player".to_string(),
        PlayerFilter::MostLifeTied => "player with the most life or tied for most life".to_string(),
        PlayerFilter::LowestLifeTied => {
            "player with the lowest life or tied for lowest life".to_string()
        }
        PlayerFilter::MostCardsInHand => "the player who has the most cards in hand".to_string(),
        PlayerFilter::CastCardTypeThisTurn(card_type) => format!(
            "player who cast one or more {} spells this turn",
            card_type.to_string().to_ascii_lowercase()
        ),
        PlayerFilter::TurnHistory(history) => format!("player {}", history.relative_clause()),
        PlayerFilter::AttackedBySourceThisTurn => {
            "player this creature attacked this turn".to_string()
        }
        PlayerFilter::WasDealtDamageBySourceThisGame { base, this_turn } => if *this_turn {
            format!("{} dealt damage by this source this turn", describe_player_filter(base))
        } else {
            format!("{} this source has dealt damage to this game", describe_player_filter(base))
        },
        PlayerFilter::WasDealtCombatDamageBySourcesThisGame { base, sources } => format!(
            "{} dealt combat damage this game by {}",
            describe_player_filter(base),
            sources.description()
        ),
        PlayerFilter::LostLifeThisTurn { base } => {
            format!("{} who lost life this turn", describe_player_filter(base))
        }
        PlayerFilter::WasDealtCombatDamageByDistinctSourcesThisTurn {
            base,
            sources,
            minimum,
        } => format!(
            "{} who was dealt combat damage by {} this turn",
            describe_player_filter(base),
            describe_distinct_source_threshold(sources, *minimum)
        ),
        PlayerFilter::CardsInHandAtLeastMoreThanYou { base, count } => {
            let count_text = crate::cardinal_word(*count).unwrap_or_else(|| count.to_string());
            format!(
                "{} who has at least {count_text} more cards in hand than you do as you activate this ability",
                describe_player_filter(base)
            )
        }
        PlayerFilter::HasMoreLifeThanYou { base } => {
            format!(
                "{} who has more life than you do as you activate this ability",
                describe_player_filter(base)
            )
        }
        PlayerFilter::OpponentWithMoreControlledObjectsThan { fewer: true, .. } => {
            filter.description().trim_start_matches("an ").to_string()
        }
        PlayerFilter::OpponentWithMoreControlledObjectsThan { player, filter, .. } => format!(
            "opponent of {} who controls more {} than they do",
            describe_player_filter(player),
            pluralize_count_terminal_word(&filter.description())
        ),
        PlayerFilter::ControlsMost { filter } => format!(
            "the player who controls the most {}",
            pluralize_count_terminal_word(&filter.description())
        ),
        PlayerFilter::OwnsMatchingObject { filter } => format!("player who owns {}", filter.description()),
        PlayerFilter::ControlsMatchingObject { filter } => format!("player who controls {}", filter.description()),
        PlayerFilter::WithMatchingAttachments { base, filter } => format!("{} with {} attached to them", describe_player_filter(base), filter.description()),
        PlayerFilter::MostLifeTiedAmong { base } => describe_most_life_tied_among(base)
            .trim_start_matches("an ")
            .trim_start_matches("a ")
            .to_string(),
        PlayerFilter::QuantityGreaterThanPlayer { base, other, quantity } => {
            describe_quantity_greater_than_player(base, other, *quantity)
                .trim_start_matches("an ")
                .trim_start_matches("a ")
                .to_string()
        }
        PlayerFilter::ControlsFewestTied { filter } => format!(
            "player who controls the fewest {}",
            pluralize_count_terminal_word(&filter.description())
        ),
        PlayerFilter::OpponentOf(base) => {
            format!("an opponent of {}", describe_player_filter(base))
        }
        PlayerFilter::PlayerToLeftOf(base) => match base.as_ref() {
            PlayerFilter::IteratedPlayer => "the player to their left".to_string(),
            base => format!("the player to the left of {}", describe_player_filter(base)),
        },
        PlayerFilter::MaxSpeed {
            base,
            has_max_speed,
        } => {
            let verb = if *has_max_speed {
                "has max speed"
            } else {
                "doesn't have max speed"
            };
            format!("{} who {verb}", describe_player_filter(base))
        }
        PlayerFilter::ChosenPlayer => "chosen player".to_string(),
        PlayerFilter::TaggedPlayer(tag) if tag.as_str() == "enchanted" => enchanted_player_phrase(),
        PlayerFilter::TaggedPlayer(tag)
            if tag.as_str() == crate::tag::ATTACKING_GROUP_DEFENDERS_TAG =>
        {
            "those players".to_string()
        }
        // "players who chose war" (Archangel of Strife).
        PlayerFilter::TaggedPlayer(tag)
            if tag.as_str().starts_with("__player_option_choice__:") =>
        {
            format!(
                "players who chose {}",
                tag.as_str().trim_start_matches("__player_option_choice__:")
            )
        }
        PlayerFilter::TaggedPlayer(_) => "that player".to_string(),
        PlayerFilter::IteratedPlayer => "that player".to_string(),
        PlayerFilter::TargetPlayerOrControllerOfTarget => {
            "that player or that object's controller".to_string()
        }
        PlayerFilter::TargetPlayerOrRelatedPlayerOfTarget(relation) => {
            format!("that player or that object's {}", relation.noun())
        }
        PlayerFilter::Excluding { .. } if filter.is_opponents_attacking_event_defender() => {
            "opponent attacking that player".into()
        }
        PlayerFilter::Excluding { base, excluded } => format!(
            "{} other than {}",
            describe_player_filter(base),
            describe_player_filter(excluded)
        ),
        PlayerFilter::Target(inner) => format!("target {}", describe_player_filter(inner)),
        PlayerFilter::AliasedTarget(_) => "that player".to_string(),
        PlayerFilter::ControllerOf(_) => "controller".to_string(),
        PlayerFilter::OwnerOf(_) => "owner".to_string(),
        PlayerFilter::AliasedOwnerOf(_) | PlayerFilter::AliasedControllerOf(_) => {
            "that player".to_string()
        }
    }
}

pub fn describe_counter_source_history_constraint(
    constraint: &CounterSourceHistoryConstraint,
) -> String {
    let counter = constraint.counter_type.description();
    let article = if counter.starts_with(['a', 'e', 'i', 'o', 'u']) { "an" } else { "a" };
    let source = constraint.source_noun.as_deref().unwrap_or("source");
    let mut clauses = Vec::new();
    if constraint.put_by_source {
        clauses.push(format!("that {article} {counter} counter was put onto with this {source}"));
    }
    if constraint.not_removed_by_source {
        clauses.push(format!(
            "that {article} {counter} counter has not been removed from with this {source}"
        ));
    }
    clauses.join(" but ")
}

fn describe_counters_put_on_this_turn_constraint(
    constraint: &CountersPutOnThisTurnConstraint,
) -> String {
    let actor = match &constraint.source_controller {
        PlayerFilter::You => "you've put".to_string(),
        PlayerFilter::Opponent => "an opponent has put".to_string(),
        PlayerFilter::Any => "a player has put".to_string(),
        PlayerFilter::IteratedPlayer | PlayerFilter::AliasedTarget(_) => {
            "that player has put".to_string()
        }
        player => format!("{} has put", describe_player_filter(player)),
    };
    let Some(counter_type) = constraint.counter_type else {
        // Untyped: "that you've put a counter on this turn" (La Forge).
        return match constraint.minimum {
            1 => format!("that {actor} a counter on this turn"),
            minimum => format!("that {actor} {minimum} or more counters on this turn"),
        };
    };
    let quantity = match constraint.minimum {
        1 => "one or more".to_string(),
        minimum => format!("{minimum} or more"),
    };
    let counter = counter_type.description().into_owned();
    format!("that {actor} {quantity} {counter} counters on this turn")
}

fn describe_card_type_word(card_type: CardType) -> &'static str {
    card_type.name()
}

fn describe_card_type_list(
    card_types: &[CardType],
    connective: ObjectFilterUnionConnective,
) -> String {
    describe_filter_union_list(
        card_types
            .iter()
            .map(|card_type| card_type.name().to_string())
            .collect(),
        connective,
        true,
    )
}

fn describe_card_type_source_phrase(
    card_types: &[CardType],
    connective: ObjectFilterUnionConnective,
) -> String {
    let types = describe_card_type_list(card_types, connective);
    if types.is_empty() {
        return "a source".to_string();
    }
    let article = if types
        .chars()
        .next()
        .is_some_and(|ch| matches!(ch.to_ascii_lowercase(), 'a' | 'e' | 'i' | 'o' | 'u'))
    {
        "an"
    } else {
        "a"
    };
    format!("{article} {types}")
}

fn describe_stack_object_kind(kind: StackObjectKind) -> &'static str {
    match kind {
        StackObjectKind::Spell => "spell",
        StackObjectKind::Ability => "ability",
        StackObjectKind::ActivatedAbility => "activated ability",
        StackObjectKind::TriggeredAbility => "triggered ability",
        StackObjectKind::SpellOrAbility => "spell or ability",
    }
}

fn describe_counter_constraint(constraint: CounterConstraint, plural: bool) -> String {
    match constraint {
        CounterConstraint::Any if plural => "counters".to_string(),
        CounterConstraint::Any => "a counter".to_string(),
        CounterConstraint::Typed(counter_type) if plural => {
            format!("{} counters", counter_type.description())
        }
        CounterConstraint::Typed(counter_type) => {
            let name = counter_type.description();
            // "an everything counter", "an oil counter", "an hourglass
            // counter" (a silent "h").
            let article = if name.starts_with(['a', 'e', 'i', 'o', 'A', 'E', 'I', 'O'])
                || name.to_ascii_lowercase().starts_with("hour")
            {
                "an"
            } else {
                "a"
            };
            format!("{article} {name} counter")
        }
        CounterConstraint::AtLeast {
            counter_type,
            count,
        } => {
            let count = crate::cardinal_word(count).unwrap_or_else(|| count.to_string());
            match counter_type {
                Some(counter_type) => {
                    format!("{count} or more {} counters", counter_type.description())
                }
                None => format!("{count} or more counters"),
            }
        }
    }
}

/// CR 702.62b: a card in exile with suspend and a time counter on it is a
/// "suspended card" ("a suspended card you own", Amy Pond).
fn describe_suspended_card(filter: &ObjectFilter) -> Option<String> {
    if filter.zone != Some(Zone::Exile)
        || filter.alternative_cast != Some(AlternativeCastKind::Suspend)
        || filter.with_counter != Some(CounterConstraint::Typed(CounterType::Time))
    {
        return None;
    }
    let owner = match &filter.owner {
        None => "",
        Some(PlayerFilter::You) => " you own",
        Some(_) => return None,
    };
    let mut rest = filter.clone();
    rest.zone = None;
    rest.alternative_cast = None;
    rest.with_counter = None;
    rest.owner = None;
    rest.union_surface = Default::default();
    (rest == ObjectFilter::default()).then(|| format!("suspended card{owner}"))
}

fn describe_alternative_cast_kind(kind: AlternativeCastKind) -> &'static str {
    match kind {
        AlternativeCastKind::Blitz => "blitz",
        AlternativeCastKind::Dash => "dash",
        AlternativeCastKind::Flashback => "flashback",
        AlternativeCastKind::JumpStart => "jump-start",
        AlternativeCastKind::Escape => "escape",
        AlternativeCastKind::Madness => "madness",
        AlternativeCastKind::Miracle => "miracle",
        AlternativeCastKind::Suspend => "suspend",
        AlternativeCastKind::Foretell => "foretell",
    }
}

pub fn describe_filter_static_ability(ability_id: StaticAbilityId) -> Option<&'static str> {
    use StaticAbilityId::*;
    match ability_id {
        Flying => Some("flying"),
        FirstStrike => Some("first strike"),
        DoubleStrike => Some("double strike"),
        Deathtouch => Some("deathtouch"),
        Defender => Some("defender"),
        Flash => Some("flash"),
        Haste => Some("haste"),
        Hexproof => Some("hexproof"),
        Indestructible => Some("indestructible"),
        Intimidate => Some("intimidate"),
        Lifelink => Some("lifelink"),
        Menace => Some("menace"),
        Reach => Some("reach"),
        Skulk => Some("skulk"),
        Shroud => Some("shroud"),
        Trample => Some("trample"),
        TrampleOverPlaneswalkers => Some("trample over planeswalkers"),
        Vigilance => Some("vigilance"),
        Fear => Some("fear"),
        Flanking => Some("flanking"),
        Landwalk => Some("landwalk"),
        Bloodthirst => Some("bloodthirst"),
        Morph => Some("morph"),
        Disguise => Some("disguise"),
        Megamorph => Some("megamorph"),
        Shadow => Some("shadow"),
        Horsemanship => Some("horsemanship"),
        Wither => Some("wither"),
        Infect => Some("infect"),
        Changeling => Some("changeling"),
        Cascade => Some("cascade"),
        Convoke => Some("convoke"),
        Phasing => Some("phasing"),
        _ => None,
    }
}

fn pluralize_count_terminal_word(phrase: &str) -> String {
    let (prefix, word) = phrase
        .rsplit_once(' ')
        .map_or(("", phrase), |(prefix, word)| (prefix, word));
    let lower = word.to_ascii_lowercase();
    let plural = match lower.as_str() {
        "plains" | "urzas" | "myr" | "merfolk" | "equipment" | "starfish" | "fish" => word.to_string(),
        "elf" => "elves".to_string(),
        "dwarf" => "dwarves".to_string(),
        "wolf" => "wolves".to_string(),
        "werewolf" => "werewolves".to_string(),
        "mouse" => "mice".to_string(),
        _ if lower.ends_with('y')
            && lower.len() > 1
            && !matches!(
                lower.as_bytes().get(lower.len() - 2).copied(),
                Some(b'a' | b'e' | b'i' | b'o' | b'u')
            ) =>
        {
            format!("{}ies", &word[..word.len() - 1])
        }
        _ if lower.ends_with('s')
            || lower.ends_with('x')
            || lower.ends_with('z')
            || lower.ends_with("ch")
            || lower.ends_with("sh") =>
        {
            format!("{word}es")
        }
        _ => format!("{word}s"),
    };
    let plural = if word.chars().next().is_some_and(char::is_uppercase) {
        let mut chars = plural.chars();
        match chars.next() {
            Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
            None => String::new(),
        }
    } else {
        plural
    };
    if prefix.is_empty() {
        plural
    } else {
        format!("{prefix} {plural}")
    }
}

/// "sacrificed", "destroyed", ... for "<objects> <participle> this way".
fn prior_effect_action_participle(action: PriorEffectAction) -> Option<&'static str> {
    Some(match action {
        PriorEffectAction::Sacrificed => "sacrificed",
        PriorEffectAction::Destroyed => "destroyed",
        PriorEffectAction::Exiled => "exiled",
        PriorEffectAction::Discarded => "discarded",
        PriorEffectAction::Milled => "milled",
        PriorEffectAction::Revealed => "revealed",
        PriorEffectAction::Returned => "returned",
        PriorEffectAction::Tapped => "tapped",
        PriorEffectAction::Drawn => "drawn",
        PriorEffectAction::Died => "that died",
        _ => return None,
    })
}

fn describe_count_filter_subject(filter: &ObjectFilter) -> String {
    // A set produced by a hidden-zone action ("cards discarded this way",
    // Scythe Specter) is a set of cards, not permanents.
    let card_result = filter.zone.is_none()
        && filter.tagged_constraints.iter().any(|constraint| {
            constraint.relation == TaggedOpbjectRelation::IsTaggedObject
                && ["discarded", "revealed", "milled", "drawn"].iter().any(|action| {
                    let tag = constraint.tag.as_str();
                    tag.starts_with(&format!("{action}_"))
                        || tag.starts_with(&format!("__sentence_helper_{action}_"))
                })
        });
    let description = if card_result {
        filter.description_with_default_noun("card")
    } else {
        filter.description()
    };
    let bare = description
        .strip_prefix("a ")
        .or_else(|| description.strip_prefix("an "))
        .unwrap_or(&description);
    let suffix_start = [
        " you control",
        " you don't control",
        " you own",
        " you don't own",
        " an opponent controls",
        " an opponent owns",
        " a player controls",
        " a player owns",
        " that player controls",
        " that player owns",
        " they control",
        " they own",
        " defending player controls",
        " defending player owns",
        " attacking player controls",
        " active player controls",
        " its controller controls",
        " target player controls",
        " target opponent controls",
        " a teammate controls",
        " your team controls",
        " in ",
        " on ",
        " with ",
        " without ",
        " that ",
        " named ",
        " not named ",
        " attached to ",
    ]
    .iter()
    .filter_map(|marker| bare.find(marker))
    .min()
    .unwrap_or(bare.len());
    let (noun, suffix) = bare.split_at(suffix_start);
    format!("{}{}", pluralize_count_terminal_word(noun.trim()), suffix)
}

fn extremum_value_scope(value: &Value) -> Option<&ObjectFilter> {
    match value.unhinted() {
        Value::GreatestPower(scope)
        | Value::GreatestToughness(scope)
        | Value::GreatestManaValue(scope)
        | Value::LeastPower(scope)
        | Value::LeastToughness(scope)
        | Value::LeastManaValue(scope) => Some(scope),
        _ => None,
    }
}

fn explicit_extremum_scope(filter: &ObjectFilter) -> Option<&ObjectFilter> {
    [&filter.power, &filter.toughness, &filter.mana_value]
        .into_iter()
        .flatten()
        .find_map(|comparison| {
            let Comparison::EqualExpr(value) = comparison else {
                return None;
            };
            if value.has_surface_hint(crate::ValueSurfaceHint::ExtremumImplicitScope) {
                None
            } else {
                extremum_value_scope(value)
            }
        })
}

fn describe_extremum_scope(filter: &ObjectFilter) -> String {
    let is_tagged_set = filter
        .tagged_constraints
        .iter()
        .any(|constraint| constraint.relation == TaggedOpbjectRelation::IsTaggedObject);
    if is_tagged_set && filter.has_explicit_card_noun() {
        "those cards".to_string()
    } else {
        describe_count_filter_subject(filter)
    }
}

fn describe_extremum_filter_comparison(
    comparison: &Comparison,
    characteristic: &str,
) -> Option<String> {
    // "with equal or lesser power" (Body Launderer), "with lesser toughness"
    // (Colfenor): the comparand is the same characteristic of the clause's
    // antecedent, which the compact relational surface leaves implicit.
    let relative = match comparison {
        Comparison::LessThanOrEqualExpr(value) => Some(("equal or lesser", value)),
        Comparison::LessThanExpr(value) => Some(("lesser", value)),
        Comparison::GreaterThanOrEqualExpr(value) => Some(("equal or greater", value)),
        Comparison::GreaterThanExpr(value) => Some(("greater", value)),
        _ => None,
    };
    if let Some((relation, value)) = relative {
        let (value_characteristic, spec) = match value.unhinted() {
            Value::PowerOf(spec) => ("power", spec),
            Value::ToughnessOf(spec) => ("toughness", spec),
            _ => return None,
        };
        let antecedent = matches!(
            spec.unhinted(),
            crate::ChooseSpec::Tagged(tag) if matches!(tag.as_str(), "triggering" | "__it__")
        );
        return (antecedent && characteristic == value_characteristic)
            .then(|| format!("with {relation} {characteristic}"));
    }
    let Comparison::EqualExpr(value) = comparison else {
        return None;
    };
    let (direction, value_characteristic, scope) = match value.unhinted() {
        Value::GreatestPower(scope) => ("greatest", "power", scope),
        Value::GreatestToughness(scope) => ("greatest", "toughness", scope),
        Value::GreatestManaValue(scope) => ("greatest", "mana value", scope),
        Value::LeastPower(scope) => ("least", "power", scope),
        Value::LeastToughness(scope) => ("lowest", "toughness", scope),
        Value::LeastManaValue(scope) => ("lowest", "mana value", scope),
        _ => return None,
    };
    if characteristic != value_characteristic {
        return None;
    }

    let mut description = format!("with the {direction} {characteristic}");
    if !value.has_surface_hint(crate::ValueSurfaceHint::ExtremumImplicitScope) {
        description.push_str(" among ");
        description.push_str(&describe_extremum_scope(scope));
        if scope.zone == Some(Zone::Battlefield)
            && value.has_surface_hint(crate::ValueSurfaceHint::ExtremumExplicitBattlefieldScope)
        {
            description.push_str(" on the battlefield");
        }
    }
    if value.has_surface_hint(crate::ValueSurfaceHint::ExtremumTiedShort) {
        description.push_str(&format!(" or tied for {direction}"));
    } else if value.has_surface_hint(crate::ValueSurfaceHint::ExtremumTiedForCharacteristic) {
        description.push_str(&format!(" or tied for the {direction} {characteristic}"));
    }
    Some(description)
}

/// "creature with the same power and/or toughness as this creature": two
/// branches identical except that one requires power equal to an object's
/// power and the other toughness equal to that object's toughness.
fn describe_same_power_or_toughness_as_union(filter: &ObjectFilter) -> Option<String> {
    let [power_branch, toughness_branch] = filter.any_of.as_slice() else {
        return None;
    };
    if (ObjectFilter::from(crate::filter_model::ObjectFilterFields {
        any_of: Vec::new(),
        union_surface: Default::default(),
        ..crate::filter_model::ObjectFilterFields::from(filter.clone())
    })) != ObjectFilter::default()
    {
        return None;
    }
    let Some(Comparison::EqualExpr(power)) = &power_branch.power else {
        return None;
    };
    let Some(Comparison::EqualExpr(toughness)) = &toughness_branch.toughness else {
        return None;
    };
    let (Value::PowerOf(power_spec), Value::ToughnessOf(toughness_spec)) =
        (power.unhinted(), toughness.unhinted())
    else {
        return None;
    };
    if power_spec != toughness_spec || power_branch.toughness.is_some() || toughness_branch.power.is_some() {
        return None;
    }
    let mut base = power_branch.clone();
    base.power = None;
    let mut other = toughness_branch.clone();
    other.toughness = None;
    if base != other {
        return None;
    }
    let connective = match filter.union_connective() {
        ObjectFilterUnionConnective::AndOr => "and/or same",
        ObjectFilterUnionConnective::Or => "or",
    };
    Some(format!(
        "{} with the same power {connective} toughness as {}",
        base.description(),
        describe_counter_holder(power_spec)
    ))
}

fn describe_counter_holder(spec: &ChooseSpec) -> String {
    if let Some(surface) = spec.source_reference_surface() {
        return surface.display_text();
    }
    match spec.base() {
        ChooseSpec::Source => "this creature".to_string(),
        ChooseSpec::Target(_) => "that creature".to_string(),
        // A triggering object that carries counters is a permanent event
        // subject ("the number of counters on that creature", Puca's
        // Covenant), never a spell.
        ChooseSpec::Tagged(tag) if tag.as_str() == "triggering" => "that creature".to_string(),
        ChooseSpec::Tagged(_) | ChooseSpec::Iterated => "it".to_string(),
        ChooseSpec::All(filter) => describe_count_filter_subject(filter),
        _ => "that object".to_string(),
    }
}

fn describe_comparison(cmp: &Comparison) -> String {
    fn describe_value_expr(value: &Value) -> String {
        match value {
            Value::SurfaceHinted { value: _, hints }
                if hints.contains(&crate::ValueSurfaceHint::WhereXIs) =>
            {
                "X".to_string()
            }
            Value::SurfaceHinted { value, hints } => {
                if hints.contains(&crate::ValueSurfaceHint::MasculineSourcePossessive)
                    && matches!(value.unhinted(), Value::SourcePower)
                {
                    return "his power".to_string();
                }
                if hints.contains(&crate::ValueSurfaceHint::FeminineSourcePossessive)
                    && matches!(value.unhinted(), Value::SourcePower)
                {
                    return "her power".to_string();
                }
                if hints.contains(&crate::ValueSurfaceHint::RevealedCardReference)
                    && matches!(value.unhinted(), Value::ManaValueOf(_))
                {
                    return "the revealed card's mana value".to_string();
                }
                if hints.contains(&crate::ValueSurfaceHint::PriorEffectResult)
                    && matches!(value.unhinted(), Value::EventValue(EventValueSpec::Amount))
                {
                    return "the result".to_string();
                }
                // "with mana value equal to that number" (Void).
                if hints.contains(&crate::ValueSurfaceHint::ThatChosenNumber) {
                    return "that number".to_string();
                }
                if hints.contains(&crate::ValueSurfaceHint::CountersAmong)
                    && let Value::CountersOn(spec, counter_type) = value.unhinted()
                    && let ChooseSpec::All(filter) = spec.unhinted()
                {
                    let subject = describe_count_filter_subject(filter);
                    return match counter_type {
                        Some(counter_type) => format!(
                            "the number of {} counters among {subject}",
                            counter_type.description()
                        ),
                        None => format!("the number of counters among {subject}"),
                    };
                }
                if let Some(kind) = hints.iter().find_map(|hint| match hint {
                    crate::ValueSurfaceHint::SacrificedObject(kind) => Some(*kind),
                    _ => None,
                }) {
                    let characteristic = match value.unhinted() {
                        Value::PowerOf(_) => Some("power"),
                        Value::ToughnessOf(_) => Some("toughness"),
                        Value::ManaValueOf(_) => Some("mana value"),
                        _ => None,
                    };
                    if let Some(characteristic) = characteristic {
                        return format!("the sacrificed {}'s {characteristic}", kind.noun());
                    }
                }
                describe_value_expr(value)
            }
            Value::Fixed(v) => v.to_string(),
            Value::X => "X".to_string(),
            Value::Count(filter) => {
                format!("the number of {}", describe_count_filter_subject(filter))
            }
            Value::CountScaled(filter, factor) => {
                format!(
                    "{factor} times the number of {}",
                    describe_count_filter_subject(filter)
                )
            }
            Value::GreatestCount(filter) => format!(
                "the greatest number of {}",
                describe_count_filter_subject(filter)
            ),
            Value::LeastCount(filter) => format!(
                "the number of {} of the player with the fewest",
                describe_count_filter_subject(filter)
            ),
            Value::GreatestSharedCreatureTypeCount(filter) => format!(
                "the greatest number of {} that have a creature type in common",
                describe_count_filter_subject(filter)
            ),
            Value::CardTypesSharedByAll(filter) => format!(
                "the number of card types shared by all {}",
                describe_count_filter_subject(filter)
            ),
            Value::DividedRoundedDown(value, divisor) => {
                format!(
                    "{} divided by {divisor}, rounded down",
                    describe_value_expr(value)
                )
            }
            Value::LandsEnteredBattlefieldThisTurn(player) => {
                format!(
                    "the number of lands that entered the battlefield under {} control this turn",
                    describe_possessive_player_filter(player)
                )
            }
            Value::ColorsAmong(filter) => {
                format!("the number of colors among {}", filter.description())
            }
            Value::ColorPairsAmong(filter) => {
                format!(
                    "the number of different color pairs among {}",
                    filter.description()
                )
            }
            Value::CardTypesAmong(filter) => {
                format!("the number of card types among {}", filter.description())
            }
            Value::PermanentTypesAmong(filter) => {
                format!("the number of permanent types among {}", filter.description())
            }
            Value::GreatestPower(filter) => {
                format!(
                    "the greatest power among {}",
                    describe_count_filter_subject(filter)
                )
            }
            Value::GreatestToughness(filter) => format!(
                "the greatest toughness among {}",
                describe_count_filter_subject(filter)
            ),
            Value::GreatestManaValue(filter) => format!(
                "the greatest mana value among {}",
                describe_count_filter_subject(filter)
            ),
            Value::LeastPower(filter) => {
                format!(
                    "the least power among {}",
                    describe_count_filter_subject(filter)
                )
            }
            Value::LeastToughness(filter) => format!(
                "the lowest toughness among {}",
                describe_count_filter_subject(filter)
            ),
            Value::LeastManaValue(filter) => format!(
                "the lowest mana value among {}",
                describe_count_filter_subject(filter)
            ),
            Value::StaticAbilitiesAmong { filter, abilities } => {
                let names = abilities
                    .iter()
                    .map(|ability| format!("{ability:?}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!(
                    "the number of abilities from among {names} among {}",
                    filter.description()
                )
            }
            Value::CreatureTypesAmong(filter) => {
                format!(
                    "the number of creature types among {}",
                    filter.description()
                )
            }
            Value::PlaneswalkerTypesAmong(filter) => format!(
                "the number of planeswalker types among {}",
                describe_count_filter_subject(filter)
            ),
            Value::SubtypesAmong { family, filter } => format!(
                "the number of {} among {}",
                crate::DistinctCharacteristic::Subtypes(*family).plural_phrase(),
                describe_count_filter_subject(filter)
            ),
            Value::DistinctAmongSpellsCastThisTurn {
                characteristic,
                filter,
                ..
            } => format!(
                "the number of {} among {} cast this turn",
                characteristic.plural_phrase(),
                describe_count_filter_subject(filter)
            ),
            Value::DistinctManaCosts(filter) => format!(
                "the number of different mana costs among {}",
                describe_count_filter_subject(filter)
            ),
            Value::CommandersCastFromCommandZoneBy(player) => format!(
                "the number of times {} cast a commander from the command zone this game",
                player.description()
            ),
            Value::CommanderCastCountOf(_) => {
                "the number of times it's been cast from the command zone this game".to_string()
            }
            Value::DamageHistory(query) => query.describe_with_reference(|spec| {
                if let Some(surface) = spec.source_reference_surface() {
                    return surface.display_text().to_string();
                }
                match spec.base() {
                    ChooseSpec::Source => source_self_reference("this source").into(),
                    ChooseSpec::Object(filter) => filter.description(),
                    _ => "that object".into(),
                }
            }),
            Value::MaximumLifeTotal(players) | Value::MinimumLifeTotal(players) => {
                let scope = match players {
                    PlayerFilter::Any => "all players".to_string(),
                    PlayerFilter::Opponent => "your opponents".to_string(),
                    _ => players.description(),
                };
                format!("the {} life total among {scope}", if matches!(value, Value::MinimumLifeTotal(_)) { "lowest" } else { "highest" })
            }
            Value::CountPlayersBelowHalfStartingLifeTotal(players) => {
                let scope = match players {
                    PlayerFilter::Opponent => "opponents".to_string(),
                    PlayerFilter::Any => "players".to_string(),
                    _ => players.description(),
                };
                format!(
                    "the number of {scope} whose life total is less than half their starting life total"
                )
            }
            Value::LifeTotal(PlayerFilter::MostLifeTied) => {
                "the highest life total among all players".to_string()
            }
            Value::LifeTotal(player) => {
                format!("{} life total", describe_possessive_player_filter(player))
            }
            Value::LifeTotalAsTurnBegan(player) => {
                format!(
                    "{} life total as the turn began",
                    describe_possessive_player_filter(player)
                )
            }
            Value::LifeTotalDifference(player) => {
                format!("difference between {player:?} players' life totals")
            }
            Value::Speed(player) => format!("{player:?}'s speed"),
            Value::StartingLifeTotal(player) => format!("{player:?}'s starting life total"),
            Value::StartingDeckSize(player) => format!("the number of cards in {player:?}'s starting deck"),
            Value::NamedActionCount {object,label,this_turn} => format!("the number of times {} has performed the {label} action{}",describe_counter_holder(object),if *this_turn {" this turn"}else{""}),
            Value::SourceChosenNumber { .. } => "the chosen number".to_string(),
            Value::DraftNotedHighestNumber { card_name } => {
                format!("the highest number you noted for cards named {card_name}")
            }
            // "Choose a number ... with power greater than or equal to the
            // chosen number" (Expel the Interlopers).
            Value::PriorEffectMetric { query, .. }
                if query.action == Some(crate::PriorEffectAction::ChosenNumber) =>
            {
                "the chosen number".to_string()
            }
            Value::LastNotedLifeTotal => "last noted life total".to_string(),
            Value::ThisAbilityManaProductionCountThisTurn => {
                "the number of times you have added mana with this ability this turn".to_string()
            }
            Value::ThisAbilityResolvedThisTurnCount => {
                "the number of times this ability has resolved this turn".to_string()
            }
            Value::CountersOnSource(counter_type) => {
                format!(
                    "the number of {} counters on it",
                    counter_type.description()
                )
            }
            // CR 306.5b: a planeswalker's loyalty is its number of loyalty
            // counters ("with mana value less than this planeswalker's
            // loyalty", Nahiri, the Unforgiving).
            Value::CountersOn(spec, Some(CounterType::Loyalty))
                if matches!(spec.base(), ChooseSpec::Source) =>
            {
                format!("{}'s loyalty", describe_counter_holder(spec))
            }
            Value::CountersOn(spec, Some(counter_type)) => {
                format!(
                    "the number of {} counters on {}",
                    counter_type.description(),
                    describe_counter_holder(spec)
                )
            }
            Value::CountersOn(spec, None) => {
                format!(
                    "the number of counters on {}",
                    describe_counter_holder(spec)
                )
            }
            Value::CountersOnFilterCandidate(Some(counter_type)) => {
                format!(
                    "the number of {} counters on it",
                    counter_type.description()
                )
            }
            Value::CountersOnFilterCandidate(None) => "the number of counters on it".to_string(),
            Value::PlayerNamedActionCount { player, label, window } => format!(
                "the number of times {} performed the {label} action {}",
                match player { PlayerFilter::You => "you".to_string(), other => format!("{other:?}") },
                window.surface()
            ),
            Value::PlayerCounters(player, counter_type) => {
                let holder = match player {
                    PlayerFilter::You => "you have".to_string(),
                    PlayerFilter::Opponent => "an opponent has".to_string(),
                    PlayerFilter::Any => "a player has".to_string(),
                    PlayerFilter::Target(_)
                    | PlayerFilter::AliasedTarget(_)
                    | PlayerFilter::Specific(_) => "that player has".to_string(),
                    other => format!("{} has", other.description()),
                };
                format!(
                    "the number of {} counters {holder}",
                    counter_type.description()
                )
            }
            Value::SourcePower => "this creature's power".to_string(),
            Value::SourceToughness => "this creature's toughness".to_string(),
            // "with power less than or equal to the amassed Army's power"
            // (Grishnákh, Brash Instigator): the amass result is the Army.
            Value::PowerOf(spec)
                if matches!(spec.base(), crate::ChooseSpec::Tagged(tag)
                    if tag.as_str().starts_with("amassed_")) =>
            {
                "the amassed Army's power".to_string()
            }
            Value::PowerOf(spec) => {
                format!("{} power", describe_value_choose_spec_possessive(spec))
            }
            Value::ToughnessOf(spec) => {
                format!("{} toughness", describe_value_choose_spec_possessive(spec))
            }
            Value::BasePowerOf(spec) => {
                format!("{} base power", describe_value_choose_spec_possessive(spec))
            }
            Value::StationContributionOf(spec) => {
                format!("{} power", describe_value_choose_spec_possessive(spec))
            }
            Value::TimesPaidLabelOf {reference,..} => format!("the number of times that object's additional {} cost was paid", reference.custom_keyword.as_deref().unwrap_or("named")),
            Value::KicksPaidOf(_) => "the number of times it was kicked".to_string(),
            Value::ModeSelectionsOf(_) => {
                "the number of times you chose a mode for that spell".to_string()
            }
            Value::ManaSpentToCast(_) => "the amount of mana spent to cast it".to_string(),
            Value::GenericManaInManaCostOf(spec) => {
                if let ChooseSpec::Tagged(tag) = spec.base()
                    && tag.as_str() == "triggering"
                {
                    return "the amount of generic mana in that spell's mana cost".to_string();
                }
                format!(
                    "the amount of generic mana in {} mana cost",
                    describe_value_choose_spec_possessive(spec)
                )
            }
            Value::ManaValueOf(spec) => {
                if let ChooseSpec::Tagged(tag) = spec.base() {
                    if tag.as_str() == "triggering" {
                        return "that spell's mana value".to_string();
                    }
                    if tag.as_str() == crate::SOURCE_EXILED_TAG {
                        return "the exiled spell's mana value".to_string();
                    }
                }
                if spec.source_reference_surface().is_some() {
                    format!("{} mana value", describe_value_choose_spec_possessive(spec))
                } else {
                    "that card's mana value".to_string()
                }
            }
            Value::UnspentMana(player) => {
                let subject = player.description();
                let verb = if matches!(player, PlayerFilter::You) {
                    "have"
                } else {
                    "has"
                };
                format!("the amount of unspent mana {subject} {verb}")
            }
            Value::DevotionToColors { player, colors } => format!(
                "{} devotion to {}", describe_possessive_player_filter(player),
                crate::Color::ALL.into_iter().filter(|color| colors.contains(*color)).map(|color| color.name()).collect::<Vec<_>>().join(" and ")
            ),
            Value::Devotion { player, color } => format!(
                "{} devotion to {}",
                describe_possessive_player_filter(player),
                color.name()
            ),
            Value::Add(left, right) => {
                format!(
                    "{} plus {}",
                    describe_value_expr(left),
                    describe_value_expr(right)
                )
            }
            Value::EventValue(EventValueSpec::CastSpell(_)) => "that much".to_string(),
            Value::EventValue(EventValueSpec::Amount) => "that damage".to_string(),
            Value::EventValue(EventValueSpec::LifeChange {
                gained,
                for_controller,
            }) => format!(
                "the amount of life {} {}",
                if *for_controller {
                    "you"
                } else {
                    "that player"
                },
                if *gained { "gained" } else { "lost" },
            ),
            Value::EventValue(EventValueSpec::ManaSpentOnKeyword { .. }) =>
                "the amount of matching mana spent on that keyword cost".to_string(),
            Value::EventValue(EventValueSpec::DieBatchTotal) => {
                "the total result of those dice".to_string()
            }
            Value::EventValue(EventValueSpec::DieResultsAtLeast(minimum)) => {
                format!("the number of those die results of {minimum} or higher")
            }
            Value::EventValue(EventValueSpec::DieResult) => "the result of that roll".to_string(),
            Value::EventValue(EventValueSpec::LifeAmount) => "that much life".to_string(),
            Value::EventValue(EventValueSpec::BlockersBeyondFirst { .. }) => {
                "a dynamic blocker count".to_string()
            }
            Value::EffectValue(_) => "that result".to_string(),
            Value::ColorsOfManaSpentToCastThisSpell => {
                "the number of colors of mana spent to cast this spell".to_string()
            }
            Value::ManaFromSourceSpentToCastThisSpell {
                source_filter,
                include_source_noun,
                reference,
            } => {
                let mut source = source_filter.description();
                if *include_source_noun {
                    source.push_str(" source");
                }
                format!(
                    "the amount of mana from {source} spent to cast {}",
                    reference.text()
                )
            }
            Value::EffectMetric {
                metric: EffectMetric::OtherNumber,
                ..
            } => "the other result".to_string(),
            // "with mana value less than or equal to that amount of excess
            // damage" (Unleash the Inferno).
            Value::EffectMetric {
                metric: EffectMetric::ExcessDamage,
                ..
            } => "that amount of excess damage".to_string(),
            Value::BasicLandTypesAmong(filter) => {
                let among = if filter.card_types == [crate::types::CardType::Land]
                    && filter.controller == Some(PlayerFilter::You)
                {
                    "lands you control".to_string()
                } else {
                    filter.description()
                };
                format!("the number of basic land types among {among}")
            }
            Value::LifeLostThisTurn(PlayerFilter::Opponent) => {
                "the total amount of life your opponents have lost this turn".to_string()
            }
            Value::LifeLostThisTurn(PlayerFilter::You) => {
                "the amount of life you lost this turn".to_string()
            }
            Value::LifeGainedThisTurn(PlayerFilter::You) => {
                "the amount of life you gained this turn".to_string()
            }
            // "power less than or equal to the number of +1/+1 counters
            // removed this way" (Simic Manipulator): the filter's
            // prior-action surface supplies "removed this way".
            Value::PriorEffectMetric { query, .. }
                if query.metric == EffectMetric::Count
                    && query.action == Some(PriorEffectAction::Removed)
                    && query.filter.is_none()
                    && query.player.is_none() =>
            {
                // An untyped removal ("remove all of them", Sarulf) counts
                // counters of every kind removed.
                match query.counter_type {
                    Some(counter_type) => {
                        format!("the number of {} counters", counter_type.description())
                    }
                    None => "the number of counters".to_string(),
                }
            }
            // "less than the revealed card's mana value": the one card an
            // exact prior action produced.
            Value::PriorEffectMetric { query, .. }
                if query.metric == EffectMetric::FirstManaValue
                    && query.filter.is_none()
                    && query.player.is_none() =>
            {
                let card = match query.action {
                    Some(crate::value_model::PriorEffectAction::Revealed) => "the revealed card",
                    Some(crate::value_model::PriorEffectAction::Exiled) => "the exiled card",
                    Some(crate::value_model::PriorEffectAction::Discarded) => "the discarded card",
                    Some(crate::value_model::PriorEffectAction::Sacrificed) => {
                        "the sacrificed permanent"
                    }
                    _ => "that card",
                };
                format!("{card}'s mana value")
            }
            // "mana value less than or equal to the number of creatures
            // sacrificed this way" (The Hunger Tide Rises): the count of the
            // objects an exact prior action affected.
            Value::PriorEffectMetric { query, .. }
                if query.metric == EffectMetric::Count
                    && query.player.is_none()
                    && query.counter_type.is_none()
                    && query.action.is_some_and(|action| {
                        prior_effect_action_participle(action).is_some()
                    }) =>
            {
                let participle = query
                    .action
                    .and_then(prior_effect_action_participle)
                    .unwrap_or_default();
                let noun = query.filter.as_ref().map_or_else(
                    || "cards".to_string(),
                    |filter| {
                        let mut filter = filter.clone();
                        filter.zone = None;
                        describe_count_filter_subject(&filter)
                    },
                );
                format!("the number of {noun} {participle} this way")
            }
            _ => "a dynamic value".to_string(),
        }
    }

    let describe_values = |values: &[i32]| -> String {
        match values.len() {
            0 => String::new(),
            1 => values[0].to_string(),
            2 => format!("{} or {}", values[0], values[1]),
            _ => {
                let head = values[..values.len() - 1]
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("{head}, or {}", values[values.len() - 1])
            }
        }
    };
    match cmp {
        Comparison::Equal(v) => format!("{v}"),
        Comparison::OneOf(values) => describe_values(values),
        Comparison::NotEqual(v) => format!("not equal to {v}"),
        Comparison::LessThan(v) => format!("less than {v}"),
        Comparison::LessThanOrEqual(v) => format!("{v} or less"),
        Comparison::GreaterThan(v) => format!("greater than {v}"),
        Comparison::GreaterThanOrEqual(v) => format!("{v} or greater"),
        Comparison::EqualExpr(value) => format!("equal to {}", describe_value_expr(value)),
        Comparison::NotEqualExpr(value) => {
            format!("not equal to {}", describe_value_expr(value))
        }
        Comparison::LessThanExpr(value) => format!("less than {}", describe_value_expr(value)),
        Comparison::LessThanOrEqualExpr(value) => {
            if value.has_surface_hint(crate::ValueSurfaceHint::ExplicitComparison)
                || matches!(value.unhinted(), Value::CountersOnSource(_))
                || matches!(
                    value.unhinted(),
                    Value::EffectMetric {
                        metric: EffectMetric::OtherNumber,
                        ..
                    }
                )
            {
                format!("less than or equal to {}", describe_value_expr(value))
            } else {
                format!("{} or less", describe_value_expr(value))
            }
        }
        Comparison::GreaterThanExpr(value) => {
            format!("greater than {}", describe_value_expr(value))
        }
        Comparison::GreaterThanOrEqualExpr(value) => {
            if value.has_surface_hint(crate::ValueSurfaceHint::ExplicitComparison)
                || matches!(value.unhinted(), Value::CountersOnSource(_))
                || matches!(
                    value.unhinted(),
                    Value::EffectMetric {
                        metric: EffectMetric::OtherNumber,
                        ..
                    }
                )
            {
                format!("greater than or equal to {}", describe_value_expr(value))
            } else {
                format!("{} or greater", describe_value_expr(value))
            }
        }
    }
}

/// Exact mana-value filters conventionally omit "equal to" before X
/// ("a spell with mana value X"), while other dynamic expressions retain the
/// explicit comparator. Keep this axis-specific so power, toughness, and
/// other comparisons continue to render their required relation.
pub fn describe_mana_value_comparison(cmp: &Comparison) -> String {
    match cmp {
        Comparison::EqualExpr(value) if matches!(value.unhinted(), Value::X) => "X".to_string(),
        _ => describe_comparison(cmp),
    }
}

fn describe_value_choose_spec_possessive(spec: &ChooseSpec) -> String {
    if let Some(kind) = spec.sacrificed_object_kind() {
        return format!("the sacrificed {}'s", kind.noun());
    }
    if let Some(surface) = spec.source_reference_surface() {
        let subject = surface.display_text();
        return if subject.ends_with('s') {
            format!("{subject}'")
        } else {
            format!("{subject}'s")
        };
    }
    // "power greater than target creature's power": an inline single target
    // is named where the value reads it.
    if spec.is_target()
        && spec.count().max == Some(1)
        && let ChooseSpec::Object(filter) = spec.base()
    {
        let desc = filter.description();
        let noun = desc
            .strip_prefix("a ")
            .or_else(|| desc.strip_prefix("an "))
            .unwrap_or(&desc);
        return format!("target {noun}'s");
    }
    let subject = match spec.base() {
        ChooseSpec::Tagged(tag) if tag.as_str() == crate::EXPLOITED_TAG => {
            "the exploited creature".to_string()
        }
        ChooseSpec::Tagged(_) => "it".to_string(),
        ChooseSpec::Source => "this creature".to_string(),
        ChooseSpec::Target(_) => "that creature".to_string(),
        _ => "it".to_string(),
    };
    if subject == "it" {
        "its".to_string()
    } else if subject.ends_with('s') {
        format!("{subject}'")
    } else {
        format!("{subject}'s")
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Comparison, ObjectFilter, ObjectFilterUnionConnective, ObjectRef, ParityRequirement,
        PlayerFilter, PtReference, StackObjectKind, TaggedObjectConstraint, TaggedOpbjectRelation,
        describe_comparison, describe_mana_value_comparison,
    };
    use crate::{
        CardType, ColorSet, CounterConstraint, CounterType, ManaSymbol, ObjectId, Subtype,
        Supertype, TagKey, Value, ValueSurfaceHint, Zone,
    };

    #[test]
    fn search_quality_distinguishes_tagged_area_from_tagged_characteristic() {
        let area = ObjectFilter::tagged("pool")
            .match_tagged("pool", TaggedOpbjectRelation::SameObjectId)
            .in_zone(Zone::Library)
            .owned_by(PlayerFilter::You);
        assert!(!area.has_search_stated_quality());
        let quality = area.match_tagged("reference", TaggedOpbjectRelation::SharesColorWithTagged);
        assert!(quality.has_search_stated_quality());
    }

    #[test]
    fn object_ref_helpers_preserve_payloads() {
        assert_eq!(
            ObjectRef::tagged("destroyed"),
            ObjectRef::Tagged(TagKey::from("destroyed"))
        );
        assert_eq!(
            ObjectRef::specific(ObjectId::from_raw(7)),
            ObjectRef::Specific(ObjectId::from_raw(7))
        );
    }

    #[test]
    fn player_filter_builders_and_descriptions_are_stable() {
        assert_eq!(
            PlayerFilter::target_player().description(),
            "target a player"
        );
        assert_eq!(
            PlayerFilter::target_opponent().description(),
            "target an opponent"
        );
        assert_eq!(
            PlayerFilter::excluding(PlayerFilter::Opponent, PlayerFilter::Defending).description(),
            "an opponent other than defending player"
        );
        assert_eq!(
            PlayerFilter::CastCardTypeThisTurn(CardType::Artifact).description(),
            "a player who cast one or more artifact spells this turn"
        );
    }

    #[test]
    fn iterated_player_detection_only_flags_dynamic_variants() {
        assert!(PlayerFilter::IteratedPlayer.mentions_iterated_player());
        assert!(!PlayerFilter::target_player().mentions_iterated_player());
        assert!(
            PlayerFilter::excluding(PlayerFilter::IteratedPlayer, PlayerFilter::Opponent)
                .mentions_iterated_player()
        );
    }

    #[test]
    fn filter_support_types_keep_expected_defaults() {
        assert_eq!(PtReference::default(), PtReference::Effective);
        assert_eq!(ObjectRef::default(), ObjectRef::Target);
        assert_eq!(
            TaggedObjectConstraint {
                tag: TagKey::from("chosen"),
                relation: TaggedOpbjectRelation::IsTaggedObject,
            }
            .relation,
            TaggedOpbjectRelation::IsTaggedObject
        );
        assert_eq!(
            StackObjectKind::SpellOrAbility,
            StackObjectKind::SpellOrAbility
        );
    }

    #[test]
    fn parity_requirement_formats_axes() {
        assert_eq!(ParityRequirement::Odd.explicit_label(), Some("odd"));
        assert_eq!(
            ParityRequirement::Even.describe_axis("mana value"),
            "with even mana value"
        );
        assert_eq!(
            ParityRequirement::Chosen.describe_axis("power"),
            "with power of the chosen quality"
        );
    }

    #[test]
    fn exact_x_mana_value_uses_canonical_surface() {
        assert_eq!(
            describe_mana_value_comparison(&Comparison::EqualExpr(Box::new(Value::X))),
            "X"
        );
        assert_eq!(
            describe_mana_value_comparison(&Comparison::EqualExpr(Box::new(Value::Fixed(2)))),
            "equal to 2"
        );
    }

    #[test]
    fn dynamic_comparison_surface_and_value_subject_are_preserved() {
        let life_total = Value::LifeTotal(PlayerFilter::You)
            .with_surface_hint(ValueSurfaceHint::ExplicitComparison);
        assert_eq!(
            describe_comparison(&Comparison::GreaterThanOrEqualExpr(Box::new(life_total))),
            "greater than or equal to your life total"
        );

        let vampires = Value::Count(
            ObjectFilter::default()
                .with_subtype(Subtype::Vampire)
                .you_control(),
        )
        .with_surface_hint(ValueSurfaceHint::ExplicitComparison);
        assert_eq!(
            describe_comparison(&Comparison::LessThanOrEqualExpr(Box::new(vampires))),
            "less than or equal to the number of Vampires you control"
        );

        let postfix = Value::LifeTotal(PlayerFilter::You);
        assert_eq!(
            describe_comparison(&Comparison::LessThanOrEqualExpr(Box::new(postfix))),
            "your life total or less"
        );

        let experience_counters = Value::PlayerCounters(PlayerFilter::You, CounterType::Experience);
        assert_eq!(
            describe_comparison(&Comparison::GreaterThanExpr(Box::new(experience_counters))),
            "greater than the number of experience counters you have"
        );
    }

    #[test]
    fn revealed_card_reference_survives_dynamic_filter_comparison_rendering() {
        let mana_value = Value::ManaValueOf(Box::new(crate::ChooseSpec::Tagged(TagKey::from(
            "__public_revealed",
        ))))
        .with_surface_hint(ValueSurfaceHint::RevealedCardReference);

        assert_eq!(
            describe_comparison(&Comparison::LessThanExpr(Box::new(mana_value))),
            "less than the revealed card's mana value"
        );
    }

    #[test]
    fn and_or_union_surface_renders_without_changing_filter_equality() {
        let semantic_filter = ObjectFilter::default()
            .with_type(CardType::Artifact)
            .with_type(CardType::Creature);
        let surfaced_filter = semantic_filter
            .clone()
            .with_union_connective(ObjectFilterUnionConnective::AndOr);

        assert_eq!(semantic_filter, surfaced_filter);
        assert_eq!(semantic_filter.description(), "artifact or creature");
        assert_eq!(surfaced_filter.description(), "artifact and/or creature");
        assert_eq!(
            surfaced_filter.union_connective(),
            ObjectFilterUnionConnective::AndOr
        );
    }

    #[test]
    fn excluded_name_surface_preserves_oracle_spelling_without_changing_filter_equality() {
        let normalized = ObjectFilter::default().not_named("staff of eden vaults key");
        let mut surfaced = normalized.clone();
        surfaced.set_excluded_name_surface("Staff of Eden, Vault's Key");

        assert_eq!(normalized, surfaced);
        assert_eq!(
            surfaced.description(),
            "permanent not named Staff of Eden, Vault's Key"
        );
    }

    #[test]
    fn controlled_but_not_owned_scope_renders_in_oracle_order() {
        let filter = ObjectFilter::default()
            .you_control()
            .owned_by(PlayerFilter::NotYou);

        assert_eq!(
            filter.description(),
            "a permanent you control but don't own"
        );
    }

    #[test]
    fn mirrored_owner_or_controller_branches_share_the_object_noun() {
        let permanent = ObjectFilter::permanent();
        let union = ObjectFilter::from(crate::filter_model::ObjectFilterFields {
            any_of: vec![
                permanent.clone().owned_by(PlayerFilter::You),
                permanent.controlled_by(PlayerFilter::You),
            ],
            ..crate::filter_model::ObjectFilterFields::from(ObjectFilter::default())
        });

        assert_eq!(union.description(), "a permanent you own or control");

        let distinct = ObjectFilter::from(crate::filter_model::ObjectFilterFields {
            any_of: vec![
                ObjectFilter::permanent().owned_by(PlayerFilter::You),
                ObjectFilter::creature().controlled_by(PlayerFilter::You),
            ],
            ..crate::filter_model::ObjectFilterFields::from(ObjectFilter::default())
        });
        assert_eq!(
            distinct.description(),
            "a permanent you own or a creature you control"
        );
    }

    #[test]
    fn shared_color_and_controller_qualify_a_conjunctive_spell_type_union() {
        let mut filter = ObjectFilter::spell().you_control();
        filter.colors = Some(ColorSet::RED);
        filter.any_of = vec![
            ObjectFilter::default().with_type(CardType::Instant),
            ObjectFilter::default().with_type(CardType::Sorcery),
        ];
        filter.set_conjunctive_set_surface(true);

        assert_eq!(
            filter.description(),
            "a red instant and sorcery spell you control"
        );
    }

    #[test]
    fn flat_subtype_set_uses_its_conjunctive_list_surface() {
        let mut filter = ObjectFilter::from(crate::filter_model::ObjectFilterFields {
            zone: Some(Zone::Battlefield),
            controller: Some(PlayerFilter::You),
            subtypes: vec![Subtype::Spider, Subtype::Boar, Subtype::Bat],
            other: true,
            ..crate::filter_model::ObjectFilterFields::from(ObjectFilter::default())
        });
        filter.set_conjunctive_set_surface(true);

        assert_eq!(
            filter.description(),
            "another Spider, Boar, and Bat you control"
        );
    }

    #[test]
    fn shared_outer_controller_qualifies_union_with_spell_fields_on_branches() {
        let spell_branch = |card_type| ObjectFilter::from(crate::filter_model::ObjectFilterFields {
            stack_kind: Some(StackObjectKind::Spell),
            card_types: vec![card_type],
            has_mana_cost: true,
            ..crate::filter_model::ObjectFilterFields::from(ObjectFilter::default())
        });
        let mut filter = ObjectFilter::from(crate::filter_model::ObjectFilterFields {
            zone: Some(Zone::Stack),
            controller: Some(PlayerFilter::You),
            any_of: vec![
                spell_branch(CardType::Instant),
                spell_branch(CardType::Sorcery),
            ],
            ..crate::filter_model::ObjectFilterFields::from(ObjectFilter::default())
        });
        filter.set_conjunctive_set_surface(true);

        assert_eq!(
            filter.description(),
            "an instant and sorcery spell you control"
        );
    }

    #[test]
    fn outer_controller_materializes_on_mixed_domain_union_branches() {
        let mut creature_spell = ObjectFilter::spell().with_type(CardType::Creature);
        creature_spell.has_mana_cost = true;
        let mut filter = ObjectFilter::from(crate::filter_model::ObjectFilterFields {
            controller: Some(PlayerFilter::You),
            any_of: vec![ObjectFilter::creature(), creature_spell],
            ..crate::filter_model::ObjectFilterFields::from(ObjectFilter::default())
        });
        filter.set_conjunctive_set_surface(true);

        assert_eq!(
            filter.description(),
            "a creature you control and a creature spell you control"
        );
    }

    #[test]
    fn outer_other_materializes_on_mixed_domain_union_branches() {
        let mut filter = ObjectFilter::from(crate::filter_model::ObjectFilterFields {
            controller: Some(PlayerFilter::You),
            other: true,
            any_of: vec![
                ObjectFilter::default()
                    .with_type(CardType::Artifact)
                    .with_type(CardType::Creature)
                    .with_all_type(CardType::Artifact)
                    .with_all_type(CardType::Creature)
                    .nontoken(),
                ObjectFilter::default().with_subtype(Subtype::Vehicle),
            ],
            ..crate::filter_model::ObjectFilterFields::from(ObjectFilter::default())
        });
        filter.set_conjunctive_set_surface(true);

        assert_eq!(
            filter.description(),
            "another nontoken artifact creature you control and another Vehicle you control"
        );
    }

    #[test]
    fn plural_counter_surface_renders_without_changing_filter_equality() {
        let semantic_filter = ObjectFilter::default()
            .with_type(CardType::Creature)
            .you_control()
            .with_counter_type(CounterType::PlusOnePlusOne);
        let mut surfaced_filter = semantic_filter.clone();
        surfaced_filter.set_counter_requirement_surface(false, true, true);

        assert_eq!(semantic_filter, surfaced_filter);
        assert_eq!(
            semantic_filter.description(),
            "a creature you control with a +1/+1 counter on it"
        );
        assert_eq!(
            surfaced_filter.description(),
            "a creature you control with +1/+1 counters on them"
        );

        let mut any_counter = ObjectFilter::permanent().with_any_counter();
        any_counter.set_counter_requirement_surface(false, true, true);
        assert_eq!(any_counter.description(), "permanent with counters on them");
    }

    #[test]
    fn one_or_more_counter_surface_renders_without_changing_filter_equality() {
        let semantic_filter = ObjectFilter::planeswalker().with_counter_type(CounterType::Loyalty);
        let mut one_or_more = semantic_filter.clone();
        one_or_more.set_counter_requirement_surface(true, true, false);

        assert_eq!(semantic_filter, one_or_more);
        assert_eq!(
            one_or_more.description(),
            "planeswalker with one or more loyalty counters on it"
        );
    }

    #[test]
    fn counter_threshold_constraint_renders_its_exact_cardinal_minimum() {
        let mut filter = ObjectFilter::default()
            .with_type(CardType::Creature)
            .you_control();
        filter.with_counter = Some(CounterConstraint::AtLeast {
            counter_type: Some(CounterType::PlusOnePlusOne),
            count: 12,
        });
        filter.set_counter_requirement_surface(false, true, true);

        assert_eq!(
            filter.description(),
            "a creature you control with twelve or more +1/+1 counters on them"
        );
    }

    #[test]
    fn branch_scoped_type_union_factors_shared_card_domain() {
        let mut filter = ObjectFilter::from(crate::filter_model::ObjectFilterFields {
            zone: Some(Zone::Graveyard),
            owner: Some(PlayerFilter::You),
            any_of: vec![
                ObjectFilter::default().with_type(CardType::Artifact),
                ObjectFilter::from(crate::filter_model::ObjectFilterFields {
                    card_types: vec![CardType::Enchantment],
                    excluded_subtypes: vec![Subtype::Aura],
                    ..Default::default()
                }),
            ],
            ..Default::default()
        });
        filter.set_explicit_card_noun(true);

        assert_eq!(
            filter.description(),
            "artifact or non-Aura enchantment card in your graveyard"
        );
    }

    #[test]
    fn branch_scoped_characteristic_union_keeps_comparison_on_its_arm() {
        let mut filter = ObjectFilter::from(crate::filter_model::ObjectFilterFields {
            zone: Some(Zone::Battlefield),
            any_of: vec![
                ObjectFilter::creature().with_power(Comparison::LessThanOrEqual(2)),
                ObjectFilter::default().with_subtype(Subtype::Wall),
            ],
            ..Default::default()
        });
        for branch in &mut filter.any_of {
            branch.zone = None;
        }
        filter.set_union_connective(ObjectFilterUnionConnective::AndOr);

        assert_eq!(
            filter.description(),
            "creature with power 2 or less and/or Wall"
        );
    }

    #[test]
    fn branch_scoped_characteristic_union_factors_conjunctive_controller_scope() {
        let mut filter = ObjectFilter::from(crate::filter_model::ObjectFilterFields {
            zone: Some(Zone::Battlefield),
            controller: Some(PlayerFilter::You),
            any_of: vec![
                ObjectFilter::default().with_subtype(Subtype::Plant),
                ObjectFilter::default().with_subtype(Subtype::Treefolk),
            ],
            ..Default::default()
        });
        filter.set_conjunctive_set_surface(true);

        assert_eq!(filter.description(), "a Plant and Treefolk you control");
    }

    #[test]
    fn branch_scoped_conjunctive_union_accepts_intersecting_card_type_selector() {
        let mut filter = ObjectFilter::from(crate::filter_model::ObjectFilterFields {
            zone: Some(Zone::Battlefield),
            controller: Some(PlayerFilter::You),
            any_of: vec![
                ObjectFilter::default()
                    .with_all_type(CardType::Artifact)
                    .with_all_type(CardType::Creature),
                ObjectFilter::default().with_subtype(Subtype::Hero),
            ],
            ..crate::filter_model::ObjectFilterFields::from(ObjectFilter::default())
        });
        filter.set_conjunctive_set_surface(true);

        assert_eq!(
            filter.description(),
            "an artifact creature and Hero you control"
        );
    }

    #[test]
    fn branch_scoped_characteristic_union_keeps_other_on_one_arm() {
        let mut filter = ObjectFilter::from(crate::filter_model::ObjectFilterFields {
            zone: Some(Zone::Battlefield),
            controller: Some(PlayerFilter::You),
            any_of: vec![
                ObjectFilter::default().with_subtype(Subtype::Skeleton),
                ObjectFilter::default()
                    .with_subtype(Subtype::Zombie)
                    .other(),
            ],
            ..Default::default()
        });
        filter.set_conjunctive_set_surface(true);

        assert_eq!(
            filter.description(),
            "a Skeleton and another Zombie you control"
        );
    }

    #[test]
    fn branch_scoped_characteristic_union_flattens_a_serial_list_container() {
        let leading = ObjectFilter::from(crate::filter_model::ObjectFilterFields {
            any_of: vec![
                ObjectFilter::default().with_subtype(Subtype::Pest).other(),
                ObjectFilter::default().with_subtype(Subtype::Bat),
                ObjectFilter::default().with_subtype(Subtype::Insect),
                ObjectFilter::default().with_subtype(Subtype::Snake),
            ],
            ..crate::filter_model::ObjectFilterFields::from(ObjectFilter::default())
        });
        let mut filter = ObjectFilter::from(crate::filter_model::ObjectFilterFields {
            zone: Some(Zone::Battlefield),
            controller: Some(PlayerFilter::You),
            any_of: vec![
                leading,
                ObjectFilter::default().with_subtype(Subtype::Spider),
            ],
            ..crate::filter_model::ObjectFilterFields::from(ObjectFilter::default())
        });
        filter.set_conjunctive_set_surface(true);

        assert_eq!(
            filter.description(),
            "another Pest, Bat, Insect, Snake, and Spider you control"
        );
    }

    #[test]
    fn branch_scoped_type_union_factors_shared_tap_state_and_controller_scope() {
        for (tapped, untapped, expected) in [
            (true, false, "a tapped artifact and/or creature you control"),
            (
                false,
                true,
                "an untapped artifact and/or creature you control",
            ),
        ] {
            let mut artifact = ObjectFilter::default().with_type(CardType::Artifact);
            artifact.tapped = tapped;
            artifact.untapped = untapped;
            let mut creature = ObjectFilter::default().with_type(CardType::Creature);
            creature.tapped = tapped;
            creature.untapped = untapped;
            let filter = ObjectFilter::from(crate::filter_model::ObjectFilterFields {
                zone: Some(Zone::Battlefield),
                controller: Some(PlayerFilter::You),
                any_of: vec![artifact, creature],
                ..Default::default()
            })
            .with_union_connective(ObjectFilterUnionConnective::AndOr);

            assert_eq!(filter.description(), expected);
        }
    }

    #[test]
    fn branch_scoped_type_union_keeps_arm_tap_state_and_outer_controller_scope() {
        let mut artifact = ObjectFilter::default().with_type(CardType::Artifact);
        artifact.untapped = true;
        let filter = ObjectFilter::from(crate::filter_model::ObjectFilterFields {
            zone: Some(Zone::Battlefield),
            controller: Some(PlayerFilter::You),
            any_of: vec![
                artifact,
                ObjectFilter::default().with_type(CardType::Creature),
            ],
            ..Default::default()
        })
        .with_union_connective(ObjectFilterUnionConnective::AndOr);

        assert_eq!(
            filter.description(),
            "an untapped artifact and/or creature you control"
        );
    }

    #[test]
    fn branch_scoped_type_union_does_not_repeat_a_shared_card_noun() {
        let mut creature_card = ObjectFilter::default().with_type(CardType::Creature);
        creature_card.set_explicit_card_noun(true);
        let filter = ObjectFilter::from(crate::filter_model::ObjectFilterFields {
            zone: Some(Zone::Library),
            owner: Some(PlayerFilter::You),
            any_of: vec![
                ObjectFilter::default().with_type(CardType::Artifact),
                creature_card,
            ],
            ..Default::default()
        })
        .with_union_connective(ObjectFilterUnionConnective::AndOr);

        assert_eq!(
            filter.description(),
            "artifact and/or creature card in your library"
        );
    }

    #[test]
    fn branch_scoped_supertype_or_subtype_union_uses_one_shared_card_noun() {
        let filter = ObjectFilter::from(crate::filter_model::ObjectFilterFields {
            zone: Some(Zone::Graveyard),
            owner: Some(PlayerFilter::You),
            any_of: vec![
                ObjectFilter::from(crate::filter_model::ObjectFilterFields {
                    supertypes: vec![Supertype::Legendary],
                    ..Default::default()
                }),
                ObjectFilter::from(crate::filter_model::ObjectFilterFields {
                    subtypes: vec![Subtype::Rat],
                    ..Default::default()
                }),
            ],
            ..Default::default()
        });

        assert_eq!(
            filter.description(),
            "legendary or Rat card in your graveyard"
        );
    }

    #[test]
    fn branch_scoped_type_union_factors_shared_battlefield_domain() {
        let filter = ObjectFilter::from(crate::filter_model::ObjectFilterFields {
            zone: Some(Zone::Battlefield),
            any_of: vec![
                ObjectFilter::default().with_type(CardType::Artifact),
                ObjectFilter::from(crate::filter_model::ObjectFilterFields {
                    card_types: vec![CardType::Enchantment],
                    excluded_subtypes: vec![Subtype::Aura],
                    ..Default::default()
                }),
                ObjectFilter::default().with_type(CardType::Land),
            ],
            ..Default::default()
        });

        assert_eq!(
            filter.description(),
            "artifact, non-Aura enchantment, or land"
        );
    }

    #[test]
    fn relative_and_controller_qualified_unions_keep_their_authored_shape() {
        let mut relative = ObjectFilter::creature()
            .you_control()
            .with_subtype(Subtype::Fungus)
            .with_subtype(Subtype::Saproling)
            .with_union_connective(ObjectFilterUnionConnective::AndOr);
        relative.set_relative_characteristic_list_surface(true);
        assert_eq!(
            relative.description(),
            "a creature you control that's a Fungus and/or Saproling"
        );

        let mut relative_with_repeated_articles = ObjectFilter::creature().you_control().other();
        relative_with_repeated_articles.any_of = vec![
            ObjectFilter::default().token(),
            ObjectFilter::default().with_subtype(Subtype::Rabbit),
        ];
        relative_with_repeated_articles.set_relative_characteristic_list_surface(true);
        relative_with_repeated_articles.set_explicit_union_branch_articles(true);
        assert_eq!(
            relative_with_repeated_articles.description(),
            "another creature you control that's a token or a Rabbit"
        );

        let mut controller_qualified = ObjectFilter::creature()
            .you_control()
            .with_subtype(Subtype::Vehicle)
            .with_union_connective(ObjectFilterUnionConnective::AndOr);
        controller_qualified.type_or_subtype_union = true;
        assert_eq!(
            controller_qualified.description(),
            "a creature and/or Vehicle you control"
        );

        let mut subtype_first = controller_qualified;
        subtype_first.set_subtype_before_card_type_union_surface(true);
        assert_eq!(
            subtype_first.description(),
            "a Vehicle and/or creature you control"
        );

        let mut shared_spell_noun = ObjectFilter::from(crate::filter_model::ObjectFilterFields {
            zone: Some(Zone::Stack),
            card_types: vec![CardType::Creature],
            subtypes: vec![Subtype::Aura],
            type_or_subtype_union: true,
            ..Default::default()
        });
        shared_spell_noun.set_union_connective(ObjectFilterUnionConnective::Or);
        shared_spell_noun.set_terminal_noun_after_type_subtype_union_surface(true);
        assert_eq!(shared_spell_noun.description(), "creature or Aura spell");
    }

    #[test]
    fn explicit_card_noun_survives_a_cleared_zone_without_changing_filter_equality() {
        let semantic_filter = ObjectFilter::creature();
        let mut surfaced_filter = semantic_filter.clone();
        surfaced_filter.set_explicit_card_noun(true);

        assert_eq!(semantic_filter, surfaced_filter);
        assert_eq!(semantic_filter.description(), "creature");
        assert_eq!(surfaced_filter.description(), "creature card");

        let mut untyped_card = ObjectFilter::default().nontoken();
        untyped_card.set_explicit_card_noun(true);
        assert_eq!(untyped_card.description(), "card");
    }

    #[test]
    fn shared_creature_type_comparison_domains_each_keep_an_article() {
        let filter = ObjectFilter::spell()
            .with_type(CardType::Creature)
            .sharing_no_creature_types_with(ObjectFilter::creature().you_control())
            .sharing_no_creature_types_with(
                ObjectFilter::default()
                    .with_type(CardType::Creature)
                    .in_zone(Zone::Graveyard)
                    .owned_by(PlayerFilter::You),
            );

        assert_eq!(
            filter.description(),
            "creature spell that doesn't share a creature type with a creature you control or a creature card in your graveyard"
        );
    }

    #[test]
    fn explicit_land_type_noun_is_surface_only_for_subtyped_lands() {
        let semantic_filter = ObjectFilter::land()
            .with_subtype(Subtype::Urzas)
            .you_control();
        let mut surfaced_filter = semantic_filter.clone();
        surfaced_filter.set_explicit_card_type_noun(Some(CardType::Land));

        assert_eq!(semantic_filter, surfaced_filter);
        assert_eq!(semantic_filter.description(), "an Urza's you control");
        assert_eq!(surfaced_filter.description(), "an Urza's land you control");
    }

    #[test]
    fn original_printing_set_predicate_renders_as_a_typed_qualifier() {
        let filter = ObjectFilter::from(crate::filter_model::ObjectFilterFields {
            card_types: vec![CardType::Artifact],
            nontoken: true,
            name_originally_printed_in_set: Some("Antiquities".to_string()),
            ..Default::default()
        });

        assert!(filter.uses_non_pt_battlefield_characteristics());
        assert_eq!(
            filter.description(),
            "nontoken artifact with a name originally printed in the Antiquities expansion"
        );
    }

    #[test]
    fn attack_destination_constraint_does_not_repeat_attacking_as_an_adjective() {
        let mut filter = ObjectFilter::creature()
            .attacking_player_or_planeswalker_controlled_by(PlayerFilter::You);
        filter.attacking = true;

        assert_eq!(
            filter.description(),
            "creature that's attacking you or a planeswalker you control"
        );
    }

    #[test]
    fn attack_destination_constraint_uses_the_prior_player_as_pronoun_antecedent() {
        let filter = ObjectFilter::creature()
            .attacking_player_or_planeswalker_controlled_by(PlayerFilter::IteratedPlayer);

        assert_eq!(
            filter.description(),
            "creature that's attacking that player or a planeswalker they control"
        );
    }

    #[test]
    fn opponent_attack_destination_uses_authored_group_surface() {
        let filter = ObjectFilter::creature()
            .attacking_player_or_planeswalker_controlled_by(PlayerFilter::Opponent);

        assert_eq!(
            filter.description(),
            "creature attacking your opponents and/or planeswalkers they control"
        );
    }

    #[test]
    fn characteristic_or_mana_capability_union_factors_the_shared_domain() {
        let filter = ObjectFilter::from(crate::filter_model::ObjectFilterFields {
            zone: Some(Zone::Battlefield),
            card_types: vec![CardType::Land],
            any_of: vec![
                ObjectFilter::from(crate::filter_model::ObjectFilterFields {
                    supertypes: vec![Supertype::Snow],
                    ..Default::default()
                }),
                ObjectFilter::from(crate::filter_model::ObjectFilterFields {
                    could_produce_mana: vec![ManaSymbol::Colorless],
                    ..Default::default()
                }),
            ],
            ..Default::default()
        });

        assert!(filter.uses_non_pt_battlefield_characteristics());
        assert_eq!(
            filter.description(),
            "land that is snow or could produce {C}"
        );
    }

    #[test]
    fn entered_battlefield_history_surface_preserves_explicit_zone_only_when_authored() {
        let mut abbreviated = ObjectFilter::creature().in_zone(Zone::Battlefield);
        abbreviated.entered_battlefield_this_turn = true;
        assert_eq!(abbreviated.description(), "creature that entered this turn");

        let mut explicit = abbreviated.clone();
        explicit.set_entered_battlefield_explicit_surface(true);
        assert_eq!(
            explicit.description(),
            "creature that entered the battlefield this turn"
        );
        assert_eq!(abbreviated, explicit);
    }

    #[test]
    fn owned_zone_then_counter_order_is_equality_transparent() {
        let semantic = ObjectFilter::creature()
            .in_zone(Zone::Exile)
            .owned_by(PlayerFilter::You)
            .with_counter_type(CounterType::Named("memory".into()));
        let mut surfaced = semantic.clone();
        surfaced.set_owner_before_zone_surface(true);
        surfaced.set_counter_requirement_after_zone_surface(true);
        surfaced.set_for_each_leading_then_surface(true);

        assert_eq!(semantic, surfaced);
        assert_eq!(
            surfaced.description(),
            "a creature card you own in exile with a memory counter on it"
        );
    }

    #[test]
    fn claim_origin_is_invisible_outside_the_audit_debug_scope() {
        let plain = ObjectFilter::default().in_zone(Zone::Graveyard);
        let mut stamped = plain.clone();
        stamped.claim_origin = super::ClaimOrigin::new(42);
        assert_eq!(plain, stamped);
        assert_eq!(format!("{plain:?}"), format!("{stamped:?}"));
        assert_eq!(format!("{plain:#?}"), format!("{stamped:#?}"));
        assert!(!format!("{plain:?}").contains("claim_origin"));
        let shown = super::with_claim_origins_in_debug(|| format!("{stamped:?}"));
        assert!(shown.contains("claim_origin: ClaimOrigin(42)"));
        assert!(!format!("{stamped:?}").contains("ClaimOrigin"));
        // Unstamped filters print nothing even inside the scope.
        let unstamped = super::with_claim_origins_in_debug(|| format!("{plain:?}"));
        assert_eq!(unstamped, format!("{plain:?}"));
        // A clone keeps the stamp.
        assert_eq!(stamped.clone().claim_origin.id(), Some(42));
    }

    #[test]
    fn hand_written_debug_keeps_current_field_order_and_payloads() {
        let text = format!("{:?}", ObjectFilter::default());
        assert!(text.starts_with("ObjectFilter { zone: None, group_member_of: None, same_group_as: None, match_current_state: false, "));
        assert!(text.ends_with("excluded_rules: [] }"));

        // Group-reference fields precede current-state matching in the model;
        // neither their payloads nor their positions may disappear from Debug.
        let filter = ObjectFilter::from(crate::filter_model::ObjectFilterFields {
            zone: Some(Zone::Exile),
            group_member_of: Some(Box::new(crate::target_model::ChooseSpec::Source)),
            same_group_as: Some(Box::new(crate::target_model::ChooseSpec::SourceController)),
            match_current_state: true,
            ..Default::default()
        });
        let text = format!("{filter:?}");
        assert!(text.starts_with("ObjectFilter { zone: Some(Exile), group_member_of: Some(Source), same_group_as: Some(SourceController), match_current_state: true, "));
        assert!(text.ends_with("excluded_rules: [] }"));
    }
}

#[cfg(test)]
mod nonbattlefield_union_rendering_tests {
    use super::*;
    fn owned_creature_cards() -> ObjectFilter {
        ObjectFilter::from(crate::filter_model::ObjectFilterFields {
            any_of: [
                Zone::Hand,
                Zone::Library,
                Zone::Graveyard,
                Zone::Exile,
                Zone::Command,
                Zone::Stack,
                Zone::Ante,
            ]
            .into_iter()
            .map(|zone| {
                let mut arm = ObjectFilter::creature().in_zone(zone);
                arm.owner = Some(PlayerFilter::You);
                arm.set_explicit_card_noun(true);
                if zone == Zone::Stack {
                    arm.stack_kind = Some(StackObjectKind::Spell);
                }
                arm
            })
            .collect(),
            ..crate::filter_model::ObjectFilterFields::from(ObjectFilter::default())
        })
    }

    #[test]
    fn complete_owned_card_domain_preserves_owner_and_stack_spell_constraint() {
        let filter = owned_creature_cards();
        assert_eq!(
            describe_owned_nonbattlefield_card_union(&filter),
            Some("creature cards you own that aren't on the battlefield".to_string())
        );
        assert_eq!(
            filter.description(),
            "creature cards you own that aren't on the battlefield"
        );
        for changed in [
            "stack ability",
            "duplicate zone",
            "different owner",
            "different predicate",
            "outer predicate",
            "outside-game arm",
        ] {
            let mut altered = filter.clone();
            match changed {
                "stack ability" => altered.any_of[5].stack_kind = Some(StackObjectKind::Ability),
                "duplicate zone" => altered.any_of[6].zone = Some(Zone::Hand),
                "different owner" => altered.any_of[2].owner = Some(PlayerFilter::Opponent),
                "different predicate" => altered.any_of[2].subtypes.push(Subtype::Elf),
                "outside-game arm" => {
                    let mut arm = altered.any_of[0].clone();
                    arm.zone = Some(Zone::OutsideGame);
                    altered.any_of.push(arm);
                }
                _ => altered.tapped = true,
            }
            assert_eq!(
                describe_owned_nonbattlefield_card_union(&altered),
                None,
                "{changed}"
            );
        }
    }

    #[test]
    fn partial_owned_card_union_cannot_claim_complete_nonbattlefield_scope() {
        let mut filter = owned_creature_cards();
        filter.any_of.truncate(5);
        assert_eq!(
            describe_owned_nonbattlefield_card_union(&filter),
            None,
            "missing stack and ante cards is a partial scope"
        );
        let mut missing = owned_creature_cards();
        missing.any_of.remove(5);
        assert_eq!(describe_owned_nonbattlefield_card_union(&missing), None);
    }

    #[test]
    fn controlled_battlefield_and_owned_cards_preserve_complete_distinct_domains() {
        let mut filter = owned_creature_cards();
        let battlefield = ObjectFilter::creature()
            .in_zone(Zone::Battlefield)
            .you_control();
        filter.any_of.insert(0, battlefield);
        filter.set_conjunctive_set_surface(true);
        assert_eq!(
            describe_controlled_battlefield_and_owned_nonbattlefield_card_union(&filter),
            Some(
                "creatures you control and creature cards you own that aren't on the battlefield"
                    .to_string()
            )
        );
        assert_eq!(
            filter.description(),
            "creatures you control and creature cards you own that aren't on the battlefield"
        );
        for changed in [
            "partial",
            "stack ability",
            "different battlefield predicate",
            "different card owner",
        ] {
            let mut altered = filter.clone();
            match changed {
                "partial" => altered.any_of.truncate(6),
                "stack ability" => altered.any_of[6].stack_kind = Some(StackObjectKind::Ability),
                "different battlefield predicate" => altered.any_of[0].subtypes.push(Subtype::Elf),
                _ => altered.any_of[2].owner = Some(PlayerFilter::Opponent),
            }
            assert_eq!(
                describe_controlled_battlefield_and_owned_nonbattlefield_card_union(&altered),
                None,
                "{changed}"
            );
        }
    }

    #[test]
    fn complete_card_domain_complement_compacts_but_partial_union_does_not() {
        let mut filter = ObjectFilter::default();
        filter.any_of = [
            Zone::Hand,
            Zone::Library,
            Zone::Graveyard,
            Zone::Exile,
            Zone::Command,
            Zone::Stack,
            Zone::Ante,
        ]
        .into_iter()
        .map(|zone| {
            let mut arm = ObjectFilter::default().in_zone(zone);
            arm.set_explicit_card_noun(true);
            if zone == Zone::Stack {
                arm.stack_kind = Some(StackObjectKind::Spell);
            }
            arm
        })
        .collect();
        assert_eq!(filter.description(), "card not on the battlefield");
        let mut enclosing = filter.clone();
        enclosing.any_of.insert(0, ObjectFilter::creature());
        assert_eq!(
            enclosing.description(),
            "creature or card not on the battlefield"
        );
        filter.any_of.pop();
        assert!(!filter.description().contains("not on the battlefield"));
    }
    #[test]
    fn common_color_predicate_is_rendered_over_coordinated_domains() {
        let filter = ObjectFilter::from(crate::filter_model::ObjectFilterFields {
            colors: Some(ColorSet::BLUE),
            any_of: vec![ObjectFilter::creature(), ObjectFilter::spell()],
            ..crate::filter_model::ObjectFilterFields::from(ObjectFilter::default())
        });
        assert_eq!(filter.description(), "blue creature or spell");
    }
}

std::thread_local! {
    /// Control relations read in the past tense; see
    /// [`with_past_tense_control`].
    static PAST_TENSE_CONTROL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn past_tense_control() -> bool {
    PAST_TENSE_CONTROL.with(std::cell::Cell::get)
}

/// Run `render` with the "you control" and "an opponent controls" relations
/// of every filter it describes in the past tense ("you controlled", "an
/// opponent controlled"): the filter matched a remembered object, such as
/// a creature dealt excess damage this turn (Rith, Liberated Primeval) or an
/// Aura that was attached to the triggering creature (Dawn Evangel).
pub fn with_past_tense_control<R>(render: impl FnOnce() -> R) -> R {
    let previous = PAST_TENSE_CONTROL.with(|cell| cell.replace(true));
    let rendered = render();
    PAST_TENSE_CONTROL.with(|cell| cell.set(previous));
    rendered
}

std::thread_local! {
    /// Head-noun override for untyped zone-unrestricted filters; see
    /// [`ObjectFilter::description_with_default_noun`].
    static UNTYPED_DEFAULT_NOUN: std::cell::Cell<Option<&'static str>> =
        const { std::cell::Cell::new(None) };
}

/// Run `render` with `noun` as the head noun of every untyped,
/// zone-unrestricted filter it describes (see
/// [`ObjectFilter::description_with_default_noun`]).
pub fn with_untyped_filter_default_noun<R>(noun: &'static str, render: impl FnOnce() -> R) -> R {
    let previous = UNTYPED_DEFAULT_NOUN.with(|cell| cell.replace(Some(noun)));
    let rendered = render();
    UNTYPED_DEFAULT_NOUN.with(|cell| cell.set(previous));
    rendered
}

std::thread_local! {
    /// Set while an ability whose trigger names the attacked player renders
    /// ("Whenever a creature attacks one of your opponents, that player
    /// loses 1 life"): the defending player is that named player.
    static ATTACKED_PLAYER_NAMED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Run `render` with the defending player named by the ability's trigger
/// when `named` is true (see [`defending_player_noun`]).
pub fn with_attacked_player_named<R>(named: bool, render: impl FnOnce() -> R) -> R {
    let previous = ATTACKED_PLAYER_NAMED.with(|cell| cell.replace(named));
    let rendered = render();
    ATTACKED_PLAYER_NAMED.with(|cell| cell.set(previous));
    rendered
}

std::thread_local! {
    /// Set while an ability whose trigger fires on a spell being cast or
    /// copied renders: its triggering object is "that spell".
    static TRIGGERING_OBJECT_IS_SPELL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

std::thread_local! {
    /// How a same-name qualifier whose antecedent would read as the bare
    /// pronoun "it" is spelled instead, set by a renderer that knows the
    /// antecedent ("all other permanents with the same name as that
    /// permanent", Maelstrom Pulse; "with that name", Moratorium Stone).
    static SAME_NAME_PRONOUN_QUALIFIER: std::cell::RefCell<Option<String>> =
        const { std::cell::RefCell::new(None) };
}

/// Render with a same-name pronoun antecedent spelled as `qualifier`.
pub fn with_same_name_pronoun_qualifier<T>(qualifier: &str, render: impl FnOnce() -> T) -> T {
    let previous =
        SAME_NAME_PRONOUN_QUALIFIER.with(|cell| cell.replace(Some(qualifier.to_string())));
    let rendered = render();
    SAME_NAME_PRONOUN_QUALIFIER.with(|cell| *cell.borrow_mut() = previous);
    rendered
}

fn same_name_pronoun_qualifier() -> Option<String> {
    SAME_NAME_PRONOUN_QUALIFIER.with(|cell| cell.borrow().clone())
}

std::thread_local! {
    /// Set while a cost paid by a player other than you renders ("unless its
    /// controller discards their hand", Perplex): the payer's own zones read
    /// "their".
    static PAYER_THIRD_PERSON: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Scope rendering a cost paid by another player (see [`payer_possessive`]).
pub struct PayerPossessiveScope(bool);

impl PayerPossessiveScope {
    pub fn install(third_person: bool) -> Self {
        Self(PAYER_THIRD_PERSON.with(|cell| cell.replace(third_person)))
    }
}

impl Drop for PayerPossessiveScope {
    fn drop(&mut self) {
        PAYER_THIRD_PERSON.with(|cell| cell.set(self.0));
    }
}

/// The possessive a cost uses for its payer's own zones: "your", or "their"
/// while another player's payment renders.
pub fn payer_possessive() -> &'static str {
    if PAYER_THIRD_PERSON.with(std::cell::Cell::get) { "their" } else { "your" }
}

std::thread_local! {
    /// The noun of the declared object a delayed watcher is bound to, set
    /// while that watcher's trigger renders: its source self-reference names
    /// that object ("Whenever that creature is dealt damage ...", Glyph of
    /// Life).
    static WATCHED_SOURCE_OBJECT_NOUN: std::cell::Cell<Option<&'static str>> =
        const { std::cell::Cell::new(None) };
}

/// Run `render` with source self-references naming the watched declared
/// object, a `noun` ("creature", "permanent").
pub fn with_watched_source_object<R>(noun: Option<&'static str>, render: impl FnOnce() -> R) -> R {
    let previous = WATCHED_SOURCE_OBJECT_NOUN.with(|cell| cell.replace(noun));
    let rendered = render();
    WATCHED_SOURCE_OBJECT_NOUN.with(|cell| cell.set(previous));
    rendered
}

fn watched_source_object_noun() -> Option<&'static str> {
    WATCHED_SOURCE_OBJECT_NOUN.with(std::cell::Cell::get)
}

/// Run `render` with the triggering object known to be a spell when `spell`
/// is true (see [`triggering_object_is_spell`]).
pub fn with_triggering_object_spell<R>(spell: bool, render: impl FnOnce() -> R) -> R {
    let previous = TRIGGERING_OBJECT_IS_SPELL.with(|cell| cell.replace(spell));
    let rendered = render();
    TRIGGERING_OBJECT_IS_SPELL.with(|cell| cell.set(previous));
    rendered
}

/// Whether the rendering ability's triggering object is a spell.
pub fn triggering_object_is_spell() -> bool {
    TRIGGERING_OBJECT_IS_SPELL.with(std::cell::Cell::get)
}

/// "that player" when the trigger already named the attacked player,
/// otherwise "defending player".
pub fn defending_player_noun() -> &'static str {
    if ATTACKED_PLAYER_NAMED.with(std::cell::Cell::get) { "that player" } else { "defending player" }
}

std::thread_local! {
    /// The card's own self-reference ("this creature", "this land") while a
    /// renderer that knows the card describes its abilities; see
    /// [`SourceSelfReferenceScope`].
    static SOURCE_SELF_REFERENCE: std::cell::Cell<Option<&'static str>> =
        const { std::cell::Cell::new(None) };
}

std::thread_local! {
    /// Whether the installed self-reference is a resolving spell's own name
    /// (see [`SourceSelfReferenceScope::install_card_name`]).
    static SOURCE_SELF_REFERENCE_IS_CARD_NAME: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };
}

/// While alive, a bare self-reference to the source names the card's own
/// kind ("this creature", "this Aura") instead of the generic "this source"
/// or "this permanent" a card-agnostic renderer must use.
pub struct SourceSelfReferenceScope(Option<&'static str>, bool, Option<&'static str>);

impl SourceSelfReferenceScope {
    fn replace(subject: Option<&'static str>, is_card_name: bool) -> Self {
        Self(
            SOURCE_SELF_REFERENCE.with(|cell| cell.replace(subject)),
            SOURCE_SELF_REFERENCE_IS_CARD_NAME.with(|cell| cell.replace(is_card_name)),
            SOURCE_DAMAGE_SUBJECT.with(std::cell::Cell::get),
        )
    }

    /// Like [`Self::replace`], also lifting the ability's damage subject: a
    /// nested granted or created ability names its own damage source.
    fn replace_lifting_damage_subject(subject: Option<&'static str>, is_card_name: bool) -> Self {
        let scope = Self::replace(subject, is_card_name);
        SOURCE_DAMAGE_SUBJECT.with(|cell| cell.set(None));
        scope
    }

    pub fn install(subject: &'static str) -> Self {
        Self::replace(Some(subject), false)
    }

    /// A resolving instant or sorcery names itself ("Exile Harness
    /// Infinity"); nested abilities it creates or grants lift this with
    /// [`Self::suspend_card_name`].
    pub fn install_card_name(name: &'static str) -> Self {
        Self::replace(Some(name), true)
    }

    /// Render without the card's self-reference: a granted ability's "this"
    /// names the object it is granted to, not the granting card.
    pub fn suspend() -> Self {
        Self::replace_lifting_damage_subject(None, false)
    }

    /// Lift only a spell's own-name self-reference; a recipient subject an
    /// outer renderer installed ("this creature") stays.
    pub fn suspend_card_name() -> Self {
        let is_card_name = SOURCE_SELF_REFERENCE_IS_CARD_NAME.with(std::cell::Cell::get);
        if is_card_name {
            Self::replace_lifting_damage_subject(None, false)
        } else {
            let scope = Self(
                SOURCE_SELF_REFERENCE.with(std::cell::Cell::get),
                false,
                SOURCE_DAMAGE_SUBJECT.with(std::cell::Cell::get),
            );
            SOURCE_DAMAGE_SUBJECT.with(|cell| cell.set(None));
            scope
        }
    }
}

impl Drop for SourceSelfReferenceScope {
    fn drop(&mut self) {
        SOURCE_SELF_REFERENCE.with(|cell| cell.set(self.0));
        SOURCE_SELF_REFERENCE_IS_CARD_NAME.with(|cell| cell.set(self.1));
        SOURCE_DAMAGE_SUBJECT.with(|cell| cell.set(self.2));
    }
}

std::thread_local! {
    /// How a permanent's ability names its own damage source ("this
    /// creature", "it"); see [`SourceDamageSubjectScope`].
    static SOURCE_DAMAGE_SUBJECT: std::cell::Cell<Option<&'static str>> =
        const { std::cell::Cell::new(None) };
    /// The noun a pronoun damage subject stands for; see
    /// [`SourceDamageSubjectScope::install_pronoun`].
    static SOURCE_DAMAGE_NOUN: std::cell::Cell<Option<&'static str>> =
        const { std::cell::Cell::new(None) };
}

/// While alive, an ability's damage from its own source names `subject`
/// ("{T}: This creature deals 1 damage to any target"). Lifted for nested
/// granted abilities by [`SourceSelfReferenceScope::suspend`] and
/// [`SourceSelfReferenceScope::suspend_card_name`].
pub struct SourceDamageSubjectScope(Option<&'static str>, Option<&'static str>);

impl SourceDamageSubjectScope {
    pub fn install(subject: &str) -> Self {
        Self::replace(Some(interned_self_reference_name(subject)), None)
    }

    /// The trigger's own sentence names the source with `pronoun` ("When
    /// this creature enters, it deals 2 damage ..."); a modal bullet, its own
    /// sentence, names it with `noun` ("• This creature deals 1 damage ...").
    pub fn install_pronoun(pronoun: &str, noun: &str) -> Self {
        Self::replace(
            Some(interned_self_reference_name(pronoun)),
            Some(interned_self_reference_name(noun)),
        )
    }

    /// Render a clause that opens a new sentence (a modal bullet, a later
    /// sentence of the ability): the source's noun replaces a pronoun subject.
    pub fn for_new_sentence() -> Option<Self> {
        let noun = SOURCE_DAMAGE_NOUN.with(std::cell::Cell::get)?;
        SOURCE_DAMAGE_SUBJECT.with(std::cell::Cell::get)?;
        Some(Self::replace(Some(noun), None))
    }

    fn replace(subject: Option<&'static str>, noun: Option<&'static str>) -> Self {
        Self(
            SOURCE_DAMAGE_SUBJECT.with(|cell| cell.replace(subject)),
            SOURCE_DAMAGE_NOUN.with(|cell| cell.replace(noun)),
        )
    }
}

impl Drop for SourceDamageSubjectScope {
    fn drop(&mut self) {
        SOURCE_DAMAGE_SUBJECT.with(|cell| cell.set(self.0));
        SOURCE_DAMAGE_NOUN.with(|cell| cell.set(self.1));
    }
}

/// The installed [`SourceDamageSubjectScope`] subject, if any.
pub fn source_damage_subject() -> Option<&'static str> {
    SOURCE_DAMAGE_SUBJECT.with(std::cell::Cell::get)
}

std::thread_local! {
    /// How the spell being rendered names itself after "the player who cast"
    /// while a renderer that knows the card describes it; see
    /// [`SpellCasterSourceNameScope`].
    static SPELL_CASTER_SOURCE_NAME: std::cell::Cell<Option<&'static str>> =
        const { std::cell::Cell::new(None) };
}

/// While alive, "the player who cast this spell" names the instant or sorcery
/// being rendered ("the player who cast Hellish Rebuke").
pub struct SpellCasterSourceNameScope(Option<&'static str>);

impl SpellCasterSourceNameScope {
    pub fn install(name: &'static str) -> Self {
        Self(SPELL_CASTER_SOURCE_NAME.with(|cell| cell.replace(Some(name))))
    }
}

impl Drop for SpellCasterSourceNameScope {
    fn drop(&mut self) {
        SPELL_CASTER_SOURCE_NAME.with(|cell| cell.set(self.0));
    }
}

/// The player who cast the spell this ability belongs to (CR 608.2: the
/// effect's controller): "the player who cast this spell", or the spell's
/// name while [`SpellCasterSourceNameScope`] is installed.
pub fn spell_caster_reference() -> String {
    let spell = SPELL_CASTER_SOURCE_NAME.with(std::cell::Cell::get).unwrap_or("this spell");
    format!("the player who cast {spell}")
}

/// The installed card self-reference ("this creature"), or `generic` when
/// the renderer does not know the card.
/// A card's own name as a self-reference for [`SourceSelfReferenceScope`].
/// Names are interned once per thread, so the scope keeps its `&'static str`
/// contract without leaking per render.
pub fn interned_self_reference_name(name: &str) -> &'static str {
    std::thread_local! {
        static NAMES: std::cell::RefCell<std::collections::HashSet<&'static str>> =
            std::cell::RefCell::new(std::collections::HashSet::new());
    }
    NAMES.with(|names| {
        let mut names = names.borrow_mut();
        if let Some(interned) = names.get(name) {
            return *interned;
        }
        let interned: &'static str = Box::leak(name.to_string().into_boxed_str());
        names.insert(interned);
        interned
    })
}

pub fn source_self_reference(generic: &'static str) -> &'static str {
    SOURCE_SELF_REFERENCE.with(std::cell::Cell::get).unwrap_or(generic)
}

std::thread_local! {
    /// The source as a trigger names it, for the trigger body's source-bound
    /// phrases (see [`with_source_bound_subject`]).
    static SOURCE_BOUND_SUBJECT: std::cell::RefCell<Option<String>> =
        const { std::cell::RefCell::new(None) };
}

/// Run `render` with source-bound phrases in a trigger body ("until this
/// enchantment leaves the battlefield", "for as long as you control
/// Dragonlord Silumgar", "attach this Equipment to", "When this Aura leaves
/// the battlefield") naming `subject`, the source as the trigger names it,
/// rather than the generic self-reference the body's resolution-subject pass
/// turns into "it".
pub fn with_source_bound_subject<R>(subject: &str, render: impl FnOnce() -> R) -> R {
    struct Restore(Option<String>);
    impl Drop for Restore {
        fn drop(&mut self) {
            SOURCE_BOUND_SUBJECT.with(|cell| *cell.borrow_mut() = self.0.take());
        }
    }
    let _restore =
        Restore(SOURCE_BOUND_SUBJECT.with(|cell| cell.replace(Some(subject.to_string()))));
    render()
}

thread_local! {
    static GRANTED_ABILITY_SELF_SUBJECT: std::cell::RefCell<Option<String>> =
        const { std::cell::RefCell::new(None) };
}

/// Run `render` describing an ability granted to an object that its own
/// self-references name as `subject` ("it gains \"Whenever this Vehicle
/// deals damage, ...\"", Captain Rex Nebula). Trigger matchers that name
/// their source read it in place of the generic "this permanent".
pub fn with_granted_ability_self_subject<R>(subject: &str, render: impl FnOnce() -> R) -> R {
    struct Restore(Option<String>);
    impl Drop for Restore {
        fn drop(&mut self) {
            GRANTED_ABILITY_SELF_SUBJECT.with(|cell| *cell.borrow_mut() = self.0.take());
        }
    }
    let _restore = Restore(
        GRANTED_ABILITY_SELF_SUBJECT.with(|cell| cell.replace(Some(subject.to_string()))),
    );
    render()
}

/// The source noun a trigger matcher names itself with: the granted
/// ability's recipient (see [`with_granted_ability_self_subject`]) or
/// [`this_perm`].
pub fn trigger_source_subject() -> String {
    GRANTED_ABILITY_SELF_SUBJECT
        .with(|cell| cell.borrow().clone())
        .unwrap_or_else(|| this_perm().to_string())
}

thread_local! {
    /// Player targets an earlier instruction of the same sequence already
    /// named (see [`with_named_player_target_scope`]).
    static NAMED_PLAYER_TARGETS: std::cell::RefCell<Option<Vec<PlayerFilter>>> =
        const { std::cell::RefCell::new(None) };
}

/// Render a multi-instruction sequence remembering the player targets its
/// instructions name, so a later object controlled by the same target reads
/// "that player controls" ("Target player creates X Zombies, then up to one
/// target creature gets -1/-1 ... for each Zombie that player controls",
/// Dark Salvation). Nested scopes share the outer record.
pub fn with_named_player_target_scope<T>(render: impl FnOnce() -> T) -> T {
    let opened = NAMED_PLAYER_TARGETS.with(|cell| {
        let mut cell = cell.borrow_mut();
        if cell.is_some() {
            false
        } else {
            *cell = Some(Vec::new());
            true
        }
    });
    struct Close(bool);
    impl Drop for Close {
        fn drop(&mut self) {
            if self.0 {
                NAMED_PLAYER_TARGETS.with(|cell| *cell.borrow_mut() = None);
            }
        }
    }
    let _close = Close(opened);
    render()
}

/// Record that the sequence already named the target player `player`,
/// inside a [`with_named_player_target_scope`].
pub fn note_named_player_target(player: &PlayerFilter) {
    NAMED_PLAYER_TARGETS.with(|cell| {
        if let Some(named) = cell.borrow_mut().as_mut()
            && !named.contains(player)
        {
            named.push(player.clone());
        }
    });
}

/// Whether an earlier instruction of the sequence already named the target
/// player `player` (see [`with_named_player_target_scope`]).
pub fn player_target_already_named(player: &PlayerFilter) -> bool {
    NAMED_PLAYER_TARGETS.with(|cell| {
        cell.borrow()
            .as_ref()
            .is_some_and(|named| named.contains(player))
    })
}

/// The bound trigger subject in scope (see [`with_source_bound_subject`]).
pub fn source_bound_subject() -> Option<String> {
    SOURCE_BOUND_SUBJECT.with(|cell| cell.borrow().clone())
}

/// The resolving spell's own name while
/// [`SourceSelfReferenceScope::install_card_name`] is in effect.
pub fn spell_self_name() -> Option<&'static str> {
    if SOURCE_SELF_REFERENCE_IS_CARD_NAME.with(std::cell::Cell::get) {
        SOURCE_SELF_REFERENCE.with(std::cell::Cell::get)
    } else {
        None
    }
}

/// Whether a card self-reference is installed for the current render.
pub fn source_self_reference_installed() -> bool {
    SOURCE_SELF_REFERENCE.with(std::cell::Cell::get).is_some()
}

/// [`source_self_reference`] for a renderer's generic "this permanent".
pub fn this_perm() -> &'static str {
    source_self_reference("this permanent")
}

/// [`source_self_reference`] for a renderer's generic "this source".
pub fn this_src() -> &'static str {
    source_self_reference("this source")
}

/// [`this_perm`] opening a sentence.
pub fn cap_this_perm() -> String {
    capitalize_self_reference(this_perm())
}

/// [`this_src`] opening a sentence.
pub fn cap_this_src() -> String {
    capitalize_self_reference(this_src())
}

fn capitalize_self_reference(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

std::thread_local! {
    /// The kind of object this Aura can enchant ("creature"), while a
    /// renderer that knows the card describes its abilities.
    static ENCHANTED_OBJECT_NOUN: std::cell::RefCell<Option<String>> =
        const { std::cell::RefCell::new(None) };
}

/// While alive, the object this Aura enchants is named by the one kind its
/// enchant restriction allows ("enchanted creature", CR 303.4a) instead of
/// the generic "enchanted permanent".
pub struct EnchantedObjectNounScope(Option<String>);

impl EnchantedObjectNounScope {
    pub fn install(noun: Option<String>) -> Self {
        Self(ENCHANTED_OBJECT_NOUN.with(|cell| cell.replace(noun)))
    }
}

impl Drop for EnchantedObjectNounScope {
    fn drop(&mut self) {
        let previous = self.0.take();
        ENCHANTED_OBJECT_NOUN.with(|cell| *cell.borrow_mut() = previous);
    }
}

std::thread_local! {
    /// The attached host's name while a renderer that knows the attaching
    /// card describes its abilities ("equipped creature", "enchanted land").
    static ATTACHED_OBJECT_SUBJECT: std::cell::RefCell<Option<String>> =
        const { std::cell::RefCell::new(None) };
}

/// While alive, the object this Aura, Equipment, or Fortification is
/// attached to is named the way the card names its host (CR 301.5, 303.4):
/// "equipped creature has ..." instead of the card-agnostic "the object this
/// is attached to".
pub struct AttachedObjectSubjectScope(Option<String>);

impl AttachedObjectSubjectScope {
    pub fn install(subject: Option<String>) -> Self {
        Self(ATTACHED_OBJECT_SUBJECT.with(|cell| cell.replace(subject)))
    }
}

impl Drop for AttachedObjectSubjectScope {
    fn drop(&mut self) {
        let previous = self.0.take();
        ATTACHED_OBJECT_SUBJECT.with(|cell| *cell.borrow_mut() = previous);
    }
}

/// The installed attached-host name, else "the object this is attached to".
pub fn attached_object_subject() -> String {
    ATTACHED_OBJECT_SUBJECT
        .with(|cell| cell.borrow().clone())
        .unwrap_or_else(|| "the object this is attached to".to_string())
}

pub fn enchanted_object_noun() -> Option<String> {
    ENCHANTED_OBJECT_NOUN.with(|cell| cell.borrow().clone())
}

/// "enchanted {noun}" for the object this Aura enchants: the kind installed
/// by [`EnchantedObjectNounScope`], else `default_noun`.
pub fn enchanted_object_reference(default_noun: &str) -> String {
    format!(
        "enchanted {}",
        enchanted_object_noun().as_deref().unwrap_or(default_noun)
    )
}

std::thread_local! {
    /// The enchanted player's noun while a card renders: "enchanted
    /// opponent" for an Aura with "Enchant opponent" (CR 303.4a; Archnemesis).
    static ENCHANTED_PLAYER_NOUN: std::cell::Cell<&'static str> = const { std::cell::Cell::new("player") };
    /// Set while a trigger body renders after its trigger named the
    /// enchanted player's turn: "At the beginning of combat on enchanted
    /// opponent's turn, that player may pay ..." (Overencumbered).
    static ENCHANTED_PLAYER_INTRODUCED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Render `render` with the enchanted player named by `noun`.
pub fn with_enchanted_player_noun<R>(noun: &'static str, render: impl FnOnce() -> R) -> R {
    let previous = ENCHANTED_PLAYER_NOUN.with(|cell| cell.replace(noun));
    let rendered = render();
    ENCHANTED_PLAYER_NOUN.with(|cell| cell.set(previous));
    rendered
}

/// Render `render` with the enchanted player already introduced (see
/// [`ENCHANTED_PLAYER_INTRODUCED`]).
pub fn with_enchanted_player_introduced<R>(introduced: bool, render: impl FnOnce() -> R) -> R {
    let previous = ENCHANTED_PLAYER_INTRODUCED.with(|cell| cell.replace(introduced));
    let rendered = render();
    ENCHANTED_PLAYER_INTRODUCED.with(|cell| cell.set(previous));
    rendered
}

/// "enchanted player", "enchanted opponent", or "that player" once the
/// trigger introduced it.
pub fn enchanted_player_phrase() -> String {
    if ENCHANTED_PLAYER_INTRODUCED.with(std::cell::Cell::get) {
        return "that player".to_string();
    }
    format!("enchanted {}", ENCHANTED_PLAYER_NOUN.with(std::cell::Cell::get))
}

/// The enchanted player's noun without the introduced read-back: "enchanted
/// player" or "enchanted opponent" (trigger and controller surfaces).
pub fn enchanted_player_name() -> String {
    format!("enchanted {}", ENCHANTED_PLAYER_NOUN.with(std::cell::Cell::get))
}

std::thread_local! {
    /// A tagged object the rendering ability names by its one kind: "that
    /// Aura's mana value", "for as long as that Aura is attached to it"
    /// (Eriette, the Beguiler's attachment trigger).
    static TAGGED_OBJECT_NOUN: std::cell::RefCell<Option<(String, String)>> =
        const { std::cell::RefCell::new(None) };
}

/// While alive, references to the object tagged `tag` read "that {noun}".
pub struct TaggedObjectNounScope(Option<(String, String)>);

impl TaggedObjectNounScope {
    pub fn install(tag: &str, noun: String) -> Self {
        Self(TAGGED_OBJECT_NOUN.with(|cell| cell.replace(Some((tag.to_string(), noun)))))
    }
}

impl Drop for TaggedObjectNounScope {
    fn drop(&mut self) {
        let previous = self.0.take();
        TAGGED_OBJECT_NOUN.with(|cell| *cell.borrow_mut() = previous);
    }
}

/// The noun [`TaggedObjectNounScope`] installed for `tag`, if any.
pub fn tagged_object_noun(tag: &str) -> Option<String> {
    TAGGED_OBJECT_NOUN.with(|cell| {
        cell.borrow()
            .as_ref()
            .filter(|(installed, _)| installed == tag)
            .map(|(_, noun)| noun.clone())
    })
}

#[cfg(all(test,feature="serde"))]
mod library_boundary_indirection_tests {
    use super::*;
    #[test]
    fn nested_boundary_counts_roundtrip_without_changing_wire_shape() {
        let mut inner=ObjectFilter::default();
        inner.library_boundary=Some(LibraryBoundary{from_top:false,count:Box::new(Value::Fixed(2))});
        let count=Value::Count(inner);
        let boundary=LibraryBoundary{from_top:true,count:Box::new(count.clone())};
        let wire=serde_json::to_value(&boundary).unwrap();
        assert_eq!(wire.get("count"),Some(&serde_json::to_value(&count).unwrap()),"indirection is transparent on the wire");
        let restored:LibraryBoundary=serde_json::from_value(wire).unwrap();
        assert_eq!(restored,boundary);
        assert_eq!(restored.count.as_ref(),&count,"the complete nested filter/count operand survives");
    }
}


std::thread_local! {
    /// Set by [`with_owned_zone_as_source`].
    static OWNED_ZONE_AS_SOURCE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Run `render` with an owned zone named as the place an object leaves
/// ("cast target nonland card from your graveyard", Elemental Time
/// Flamingo) instead of where it is ("in your graveyard").
pub fn with_owned_zone_as_source<R>(render: impl FnOnce() -> R) -> R {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            OWNED_ZONE_AS_SOURCE.with(|cell| cell.set(self.0));
        }
    }
    let _restore = Restore(OWNED_ZONE_AS_SOURCE.with(|cell| cell.replace(true)));
    render()
}

std::thread_local! {
    /// Set while the iterated player is the subject of the clause rendering
    /// ("each opponent chooses a creature they control", "that player mills
    /// X cards, where X is the number of cards in their hand").
    static ITERATED_PLAYER_PRONOUN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether [`PlayerFilter::IteratedPlayer`] currently reads as the plural
/// player pronoun (see [`with_iterated_player_pronoun`]).
pub fn iterated_player_reads_as_pronoun() -> bool {
    ITERATED_PLAYER_PRONOUN.with(std::cell::Cell::get)
}

/// Run `render` with the iterated player as the clause's subject, so the
/// objects they control are "they control" and their zones are "their".
pub fn with_iterated_player_pronoun<R>(render: impl FnOnce() -> R) -> R {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            ITERATED_PLAYER_PRONOUN.with(|cell| cell.set(self.0));
        }
    }
    let _restore = Restore(ITERATED_PLAYER_PRONOUN.with(|cell| cell.replace(true)));
    render()
}

std::thread_local! {
    /// Set while the iterated player, already introduced, is a clause's
    /// subject pronoun ("If they do, they gain control of this creature").
    static ITERATED_PLAYER_SUBJECT_PRONOUN: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };
}

/// Whether [`PlayerFilter::IteratedPlayer`] in subject position currently
/// reads as "they" (see [`with_iterated_player_subject_pronoun`]).
pub fn iterated_player_reads_as_subject_pronoun() -> bool {
    ITERATED_PLAYER_SUBJECT_PRONOUN.with(std::cell::Cell::get)
}

/// Run `render` with the iterated player's subject reading as "they" (plural
/// verb agreement): the branch of an optional action the player just took or
/// declined ("that player may pay 2 life. If they don't, they return a
/// permanent they control to its owner's hand", Umbilicus).
pub fn with_iterated_player_subject_pronoun<R>(render: impl FnOnce() -> R) -> R {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            ITERATED_PLAYER_SUBJECT_PRONOUN.with(|cell| cell.set(self.0));
        }
    }
    let _restore = Restore(ITERATED_PLAYER_SUBJECT_PRONOUN.with(|cell| cell.replace(true)));
    render()
}

std::thread_local! {
    /// The player who is the subject of the clause rendering ("defending
    /// player chooses a creature they control"); see
    /// [`with_clause_subject_player`].
    static CLAUSE_SUBJECT_PLAYER: std::cell::RefCell<Option<PlayerFilter>> =
        const { std::cell::RefCell::new(None) };
}

/// Whether `player` is the subject of the clause rendering, so objects it
/// controls read "they control".
pub fn clause_subject_player_is(player: &PlayerFilter) -> bool {
    CLAUSE_SUBJECT_PLAYER.with(|cell| cell.borrow().as_ref() == Some(player))
}

/// Whether `player` names the subject of the clause rendering, either as the
/// same player or as a back-reference to the subject's target choice.
fn clause_subject_player_names(player: &PlayerFilter) -> bool {
    CLAUSE_SUBJECT_PLAYER.with(|cell| match (cell.borrow().as_ref(), player) {
        (Some(subject), player) if subject == player => true,
        (Some(PlayerFilter::Target(subject)), PlayerFilter::AliasedTarget(alias)) => {
            subject == alias
        }
        _ => false,
    })
}

/// Run `render` with `player` as the subject of the clause, so objects that
/// player controls read "they control".
pub fn with_clause_subject_player<R>(player: &PlayerFilter, render: impl FnOnce() -> R) -> R {
    struct Restore(Option<PlayerFilter>);
    impl Drop for Restore {
        fn drop(&mut self) {
            CLAUSE_SUBJECT_PLAYER.with(|cell| *cell.borrow_mut() = self.0.take());
        }
    }
    let _restore = Restore(CLAUSE_SUBJECT_PLAYER.with(|cell| cell.replace(Some(player.clone()))));
    render()
}

std::thread_local! {
    /// Set while rendering the modes of a modal whose modes a player chooses
    /// as it is cast ("An opponent chooses one —"): that player is the
    /// spell's chosen player and its modes call them "that player".
    static CHOSEN_PLAYER_AS_THAT_PLAYER: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };
}

/// Whether [`PlayerFilter::ChosenPlayer`] currently reads "that player"
/// (see [`with_chosen_player_as_that_player`]).
pub fn chosen_player_reads_as_that_player() -> bool {
    CHOSEN_PLAYER_AS_THAT_PLAYER.with(std::cell::Cell::get)
}

/// Run `render` with the chosen player described as "that player".
pub fn with_chosen_player_as_that_player<R>(render: impl FnOnce() -> R) -> R {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            CHOSEN_PLAYER_AS_THAT_PLAYER.with(|cell| cell.set(self.0));
        }
    }
    let _restore = Restore(CHOSEN_PLAYER_AS_THAT_PLAYER.with(|cell| cell.replace(true)));
    render()
}

std::thread_local! {
    /// Set while a player-only attack trigger's body renders: the attacked
    /// player it binds is the defending player its filters name.
    static DEFENDING_PLAYER_AS_ATTACKED_PLAYER: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };
}

/// Run `render` with creatures attacking the defending player described as
/// "attacking that player", the attacked player the trigger introduced
/// ("Whenever Namor attacks a player ..., other creatures you control
/// attacking that player get +2/+0").
pub fn with_defending_player_as_attacked_player<R>(render: impl FnOnce() -> R) -> R {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            DEFENDING_PLAYER_AS_ATTACKED_PLAYER.with(|cell| cell.set(self.0));
        }
    }
    let _restore = Restore(DEFENDING_PLAYER_AS_ATTACKED_PLAYER.with(|cell| cell.replace(true)));
    render()
}

/// Oracle always separates stacked negated qualifiers with commas
/// ("nonartifact, nonblack creature", "non-Angel, non-Demon creature"),
/// whichever filter fields produced them.
fn comma_separate_stacked_negations(text: String) -> String {
    fn is_negated_qualifier(word: &str) -> bool {
        let word = word.trim_end_matches(',');
        word.len() > 3
            && word.starts_with("non")
            && !word.starts_with("none")
            && word[3..].chars().all(|ch| ch.is_alphabetic() || ch == '-')
    }
    let words = text.split(' ').collect::<Vec<_>>();
    if words.len() < 2 {
        return text;
    }
    let mut out = String::with_capacity(text.len() + 4);
    for (index, word) in words.iter().enumerate() {
        if index > 0 {
            out.push(' ');
        }
        out.push_str(word);
        if !word.ends_with(',')
            && is_negated_qualifier(word)
            && words.get(index + 1).is_some_and(|next| is_negated_qualifier(next))
        {
            out.push(',');
        }
    }
    out
}

std::thread_local! {
    /// Set while a count describes the objects it counts: an ownerless
    /// graveyard set spans every graveyard ("the number of creature cards in
    /// all graveyards"), where a selection reads "a card in a graveyard".
    static COUNTS_EVERY_GRAVEYARD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn counts_every_graveyard() -> bool {
    COUNTS_EVERY_GRAVEYARD.with(std::cell::Cell::get)
}

/// Run `render` with ownerless graveyard filters described as "in all
/// graveyards" (see [`counts_every_graveyard`]).
pub fn with_counted_graveyards_surface<R>(render: impl FnOnce() -> R) -> R {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            COUNTS_EVERY_GRAVEYARD.with(|cell| cell.set(self.0));
        }
    }
    let _restore = Restore(COUNTS_EVERY_GRAVEYARD.with(|cell| cell.replace(true)));
    render()
}


/// The word a description excludes its source or a tagged object with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterExclusionWord {
    /// "another creature": the indefinite article fused with "other".
    Another,
    /// "other creatures", "each other creature": a quantifier or plural
    /// supplies the determiner.
    Other,
}

/// The class of a described filter's head noun.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterHeadNoun {
    /// "permanent".
    Permanent,
    /// "card", or a typed head that closes with it ("creature card").
    Card,
    /// "spell", or a typed head that closes with it ("creature spell").
    Spell,
    /// "ability", "activated ability", "triggered ability", "loyalty
    /// ability".
    Ability,
    /// "spell or ability", "spell and ability".
    SpellOrAbility,
    /// The source's own object noun ("source", or the watched object's).
    Source,
    /// "commander".
    Commander,
    /// "Ring-bearer".
    RingBearer,
    /// "token" after the type words ("Goblin token").
    Token,
    /// A noun the rendering context supplied for an untyped filter (see
    /// [`ObjectFilter::description_with_default_noun`]).
    Context,
    /// The type or subtype word itself ("creature", "Goblin").
    Type,
}

impl FilterHeadNoun {
    const fn of_stack_object(kind: StackObjectKind) -> Self {
        match kind {
            StackObjectKind::Spell => Self::Spell,
            StackObjectKind::Ability
            | StackObjectKind::ActivatedAbility
            | StackObjectKind::TriggeredAbility => Self::Ability,
            StackObjectKind::SpellOrAbility => Self::SpellOrAbility,
        }
    }
}

impl FilterExclusionWord {
    pub const fn word(self) -> &'static str {
        match self {
            Self::Another => "another",
            Self::Other => "other",
        }
    }
}

/// An [`ObjectFilter::description`] with the typed reading of its parts, so
/// a caller composing its own determiner, number or controller wording reads
/// them here instead of inspecting the rendered phrase. A part the
/// description did not report (an authored special-case surface) reads as
/// absent.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FilterPhrase {
    text: String,
    article_len: usize,
    exclusion: Option<FilterExclusionWord>,
    target: bool,
    head_start: Option<usize>,
    head_at: Option<usize>,
    head: Option<String>,
    head_noun: Option<FilterHeadNoun>,
    generic_head: bool,
    controller: Option<String>,
    qualifiers_at: Option<usize>,
    zone: Option<(Zone, usize, usize)>,
}

impl FilterPhrase {
    /// The whole phrase, exactly as [`ObjectFilter::description`] returns it.
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn into_text(self) -> String {
        self.text
    }

    /// The indefinite article the phrase opens with ("a", "an").
    pub fn indefinite_article(&self) -> Option<&str> {
        (self.article_len > 0).then(|| &self.text[..self.article_len - 1])
    }

    /// The phrase without its leading indefinite article.
    pub fn without_article(&self) -> &str {
        &self.text[self.article_len..]
    }

    /// The exclusion word the phrase opens with.
    pub fn exclusion(&self) -> Option<FilterExclusionWord> {
        self.exclusion
    }

    /// The phrase after its leading exclusion word, when it has one.
    pub fn without_exclusion(&self) -> Option<&str> {
        self.exclusion.map(|word| &self.text[word.word().len() + 1..])
    }

    /// The phrase with its leading exclusion read as `word` ("another
    /// creature" under a quantifier is "other creature"). A phrase with no
    /// leading exclusion is unchanged.
    pub fn with_exclusion_word(&self, word: FilterExclusionWord) -> String {
        match self.without_exclusion() {
            Some(rest) => format!("{} {rest}", word.word()),
            None => self.text.clone(),
        }
    }

    /// Whether "target" follows the phrase's article or exclusion word.
    pub fn is_target(&self) -> bool {
        self.target
    }

    /// The head noun phrase ("creature", "creature card", "Goblin token").
    pub fn head(&self) -> Option<&str> {
        self.head.as_deref()
    }

    /// What follows the head noun, when the head opens the phrase (only an
    /// article or exclusion word precedes it): " you control", " with
    /// flying", or nothing.
    pub fn after_leading_head(&self) -> Option<&str> {
        let start = self.head_start?;
        self.text.get(start + self.head.as_deref()?.len()..)
    }

    /// Whether the head noun is the generic class noun of an untyped filter
    /// ("permanent", "card", "spell") rather than an authored type.
    pub fn has_generic_head(&self) -> bool {
        self.head.is_some() && self.generic_head
    }

    /// The class of the head noun: the class noun itself for an untyped
    /// filter, or the noun a typed head closes with ("creature card" is a
    /// card, "Goblin" a type word).
    pub fn head_noun(&self) -> Option<FilterHeadNoun> {
        self.head_noun
    }

    /// The class noun of an untyped filter's generic head.
    pub fn generic_head(&self) -> Option<FilterHeadNoun> {
        self.head_noun.filter(|_| self.has_generic_head())
    }

    /// The phrase up to its head noun, wherever the head sits: the article,
    /// exclusion word and adjectives, with their trailing space.
    pub fn before_head(&self) -> Option<&str> {
        self.text.get(..self.head_at?)
    }

    /// [`Self::before_head`] without the leading indefinite article.
    pub fn before_head_without_article(&self) -> Option<&str> {
        self.text.get(self.article_len..self.head_at?)
    }

    /// What follows the head noun, wherever the head sits: " you control",
    /// " with flying", or nothing.
    pub fn after_head(&self) -> Option<&str> {
        self.text.get(self.head_at? + self.head.as_deref()?.len()..)
    }

    /// The phrase up to and including its head noun and the controller or
    /// owner scope that follows it ("a creature you control").
    pub fn through_scope(&self) -> Option<&str> {
        self.text.get(..self.qualifiers_at?).map(str::trim_end)
    }

    /// What follows the head noun and its controller or owner scope: the
    /// qualifiers and relative clauses (" with flying", " that attacked
    /// this turn"), or nothing.
    pub fn qualifiers(&self) -> Option<&str> {
        let at = self.qualifiers_at?;
        let through = self.text.get(..at)?.trim_end().len();
        self.text.get(through..)
    }

    /// The zone the phrase names with a locative ("in your graveyard").
    pub fn zone(&self) -> Option<Zone> {
        self.zone.map(|(zone, _, _)| zone)
    }

    /// The zone locative as written ("in your graveyard", "from a single
    /// graveyard").
    pub fn zone_part(&self) -> Option<&str> {
        let (_, start, end) = self.zone?;
        self.text.get(start..end)
    }

    /// The phrase without its zone locative.
    pub fn without_zone(&self) -> Option<String> {
        let (_, start, end) = self.zone?;
        let lead = self.text.get(..start)?.trim_end();
        Some(format!("{lead}{}", self.text.get(end..)?))
    }

    /// The phrase with its head noun in the plural and no indefinite
    /// article ("creature you control with flying" reads "creatures you
    /// control with flying"): the head is pluralized where it sits, so a
    /// postpositive qualifier keeps its own number.
    pub fn plural(&self) -> Option<String> {
        let at = self.head_at?;
        let head = self.head.as_deref()?;
        Some(format!(
            "{}{}{}",
            self.text.get(self.article_len..at)?,
            pluralize_count_terminal_word(head),
            self.text.get(at + head.len()..)?
        ))
    }

    /// The controller phrase that follows the head noun ("you control",
    /// "that player controls").
    pub fn controller(&self) -> Option<&str> {
        self.controller.as_deref()
    }
}

#[derive(Debug, Clone, Default)]
struct RecordedFilterPhrase {
    /// Length of the description text this record reads; a record is the
    /// reading of a returned description only when the lengths agree.
    text_len: usize,
    article_len: usize,
    exclusion: Option<FilterExclusionWord>,
    target: bool,
    head_start: Option<usize>,
    /// Where the head noun starts, wherever it sits in the phrase.
    head_at: Option<usize>,
    head: Option<String>,
    head_noun: Option<FilterHeadNoun>,
    generic_head: bool,
    controller: Option<String>,
    /// Where the text after the head noun and its controller/owner scope
    /// starts (the end of the phrase when nothing follows them).
    qualifiers_at: Option<usize>,
    /// The zone locative: the zone and its byte range in the phrase.
    zone: Option<(Zone, usize, usize)>,
}

std::thread_local! {
    /// Set by [`describe_filter_phrase`] while a caller reads a description's
    /// parts.
    static RECORDING_FILTER_PHRASE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static RECORDED_FILTER_PHRASE: std::cell::RefCell<Option<RecordedFilterPhrase>> =
        const { std::cell::RefCell::new(None) };
    /// Set by [`with_reflexive_controller`].
    static REFLEXIVE_CONTROLLER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn recording_filter_phrase() -> bool {
    RECORDING_FILTER_PHRASE.with(std::cell::Cell::get)
}

fn record_filter_phrase(record: RecordedFilterPhrase) {
    RECORDED_FILTER_PHRASE.with(|cell| *cell.borrow_mut() = Some(record));
}

fn clear_recorded_filter_phrase() {
    if recording_filter_phrase() {
        RECORDED_FILTER_PHRASE.with(|cell| *cell.borrow_mut() = None);
    }
}

/// The reading of a description that opens with `parts` joined (`joined_len`
/// long), given its indefinite article where it needed one (`lead_len` long
/// with it), and continues to `text_len`: only the lead is reported.
fn record_led_filter_phrase(parts: &[String], joined_len: usize, lead_len: usize, text_len: usize) {
    if !recording_filter_phrase() || parts.is_empty() {
        return;
    }
    let exclusion = match parts[0].as_str() {
        "another" => Some(FilterExclusionWord::Another),
        "other" => Some(FilterExclusionWord::Other),
        _ => None,
    };
    let article_len = if lead_len > joined_len {
        lead_len - joined_len
    } else if parts.len() > 1 && parts[0] == "a" {
        2
    } else {
        0
    };
    let after_lead = usize::from(exclusion.is_some() || (article_len > 0 && lead_len == joined_len));
    record_filter_phrase(RecordedFilterPhrase {
        text_len,
        article_len,
        exclusion,
        target: parts.get(after_lead).is_some_and(|part| part == "target"),
        ..RecordedFilterPhrase::default()
    });
}

/// A description built by extending the one just recorded (`inner_len`
/// long) with `article_added` leading bytes of indefinite article and a
/// trailing clause, `text_len` long in all.
fn record_extended_filter_phrase(inner_len: usize, article_added: usize, text_len: usize) {
    if !recording_filter_phrase() {
        return;
    }
    RECORDED_FILTER_PHRASE.with(|cell| {
        let mut cell = cell.borrow_mut();
        match cell.as_mut() {
            Some(record) if record.text_len == inner_len => {
                if article_added > 0 {
                    record.article_len = article_added;
                    record.head_start = record.head_start.map(|start| start + article_added);
                    record.head_at = record.head_at.map(|start| start + article_added);
                }
                // The trailing clause may sit inside the qualifiers.
                record.qualifiers_at = None;
                record.zone = None;
                record.text_len = text_len;
            }
            _ => *cell = None,
        }
    });
}

/// Keep the recorded reading only if it is the reading of the description
/// being returned: a nested description (a qualifier, an exclusion) is
/// strictly shorter than the phrase that contains it.
fn settle_recorded_filter_phrase(raw_len: usize, text_len: usize) {
    if !recording_filter_phrase() {
        return;
    }
    RECORDED_FILTER_PHRASE.with(|cell| {
        let mut cell = cell.borrow_mut();
        match cell.as_mut() {
            Some(record) if record.text_len == raw_len => {
                if text_len != raw_len {
                    // Separators were inserted ahead of the head noun.
                    record.head_start = None;
                    record.head_at = None;
                    record.qualifiers_at = None;
                    record.zone = None;
                }
                record.text_len = text_len;
            }
            _ => *cell = None,
        }
    });
}

fn describe_filter_phrase(render: impl FnOnce() -> String) -> FilterPhrase {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            RECORDING_FILTER_PHRASE.with(|flag| flag.set(self.0));
        }
    }
    let _restore = Restore(RECORDING_FILTER_PHRASE.with(|flag| flag.replace(true)));
    RECORDED_FILTER_PHRASE.with(|cell| *cell.borrow_mut() = None);
    let text = render();
    let record = RECORDED_FILTER_PHRASE
        .with(|cell| cell.borrow_mut().take())
        .filter(|record| record.text_len == text.len())
        .unwrap_or_default();
    FilterPhrase {
        text,
        article_len: record.article_len,
        exclusion: record.exclusion,
        target: record.target,
        head_start: record.head_start,
        head_at: record.head_at,
        head: record.head,
        head_noun: record.head_noun,
        generic_head: record.generic_head,
        controller: record.controller,
        qualifiers_at: record.qualifiers_at,
        zone: record.zone,
    }
}

/// The top-level reflexive-controller request, taken (and restored on drop)
/// by the description that reads it so nested descriptions keep their own
/// controller wording.
struct ReflexiveController(bool);

impl Drop for ReflexiveController {
    fn drop(&mut self) {
        REFLEXIVE_CONTROLLER.with(|flag| flag.set(self.0));
    }
}

fn take_reflexive_controller() -> ReflexiveController {
    ReflexiveController(REFLEXIVE_CONTROLLER.with(|flag| flag.replace(false)))
}

/// Run `render` with the top-level description's referenced controller read
/// as the subject of the clause: objects "that player controls" read "they
/// control" ("target opponent exiles a creature they control").
pub fn with_reflexive_controller<R>(render: impl FnOnce() -> R) -> R {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            REFLEXIVE_CONTROLLER.with(|flag| flag.set(self.0));
        }
    }
    let _restore = Restore(REFLEXIVE_CONTROLLER.with(|flag| flag.replace(true)));
    render()
}

std::thread_local! {
    /// Set by [`with_implicit_comparand`] and [`implicit_comparand_scope`].
    static IMPLICIT_COMPARAND: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn comparand_is_implicit() -> bool {
    IMPLICIT_COMPARAND.with(std::cell::Cell::get)
}

/// Restores the comparand wording when dropped (see
/// [`implicit_comparand_scope`]).
pub struct ImplicitComparandScope(bool);

impl Drop for ImplicitComparandScope {
    fn drop(&mut self) {
        IMPLICIT_COMPARAND.with(|flag| flag.set(self.0));
    }
}

/// Until the returned scope drops, a comparison against the object the
/// clause already names leaves that object unsaid: "a creature card with
/// lesser mana value", where the triggering spell or permanent is the
/// comparand the sentence opened with.
pub fn implicit_comparand_scope() -> ImplicitComparandScope {
    ImplicitComparandScope(IMPLICIT_COMPARAND.with(|flag| flag.replace(true)))
}

/// Run `render` under an [`implicit_comparand_scope`].
pub fn with_implicit_comparand<R>(render: impl FnOnce() -> R) -> R {
    let _scope = implicit_comparand_scope();
    render()
}
