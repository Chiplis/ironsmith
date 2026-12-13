//! Composers for static abilities the parser split out of one printed line
//! (a `SourceLineStaticGroup` marker followed by its members). Each composer
//! reads only the members' typed payloads and renders the printed sentence
//! once; none of them inspects a rendered line.

use super::*;
use ironsmith_core::StaticAbilityPayload as P;

type Model = crate::static_abilities::CompiledStaticAbility;

fn static_of(ability: &Ability) -> Option<&crate::static_abilities::StaticAbility> {
    match &ability.kind {
        AbilityKind::Static(static_ability) => Some(static_ability),
        _ => None,
    }
}

fn model_of(ability: &Ability) -> Option<&Model> {
    static_of(ability)?.compiled_model()
}

fn battlefield_only(members: &[Ability]) -> bool {
    members
        .iter()
        .all(|member| member.functional_zones.as_slice() == [Zone::Battlefield])
}

type GrantedModel = ironsmith_core::Ability<
    Model,
    crate::triggers::Trigger,
    crate::effect::Effect,
    crate::costs::Cost,
    crate::ConditionExpr,
>;

/// A granted keyword's own lowercase name ("double strike", "protection
/// from salamanders"), read from the granted ability model.
fn granted_keyword_name(granted: &GrantedModel) -> Option<String> {
    let ironsmith_core::AbilityKind::Static(granted) = &granted.kind else {
        return None;
    };
    let keyword = crate::static_abilities::StaticAbility::from_model(granted.clone());
    keyword
        .is_keyword()
        .then(|| keyword.display().to_ascii_lowercase())
}

/// An unconditional or conditional keyword grant to a filtered object set.
struct ObjectKeywordGrant<'a> {
    filter: &'a ObjectFilter,
    condition: Option<&'a Condition>,
    quantifier: Option<ironsmith_core::SetQuantifierSurface>,
    keyword: String,
}

fn object_keyword_grant(ability: &Ability) -> Option<ObjectKeywordGrant<'_>> {
    let P::GrantObjectAbilityForFilter(grant) = &model_of(ability)?.payload else {
        return None;
    };
    if !grant.additional_abilities.is_empty() || !granted_functions_on_battlefield(&grant.ability)
    {
        return None;
    }
    Some(ObjectKeywordGrant {
        filter: &grant.filter,
        condition: grant.condition.as_ref(),
        quantifier: grant.set_quantifier_surface,
        keyword: granted_keyword_name(&grant.ability)?,
    })
}

/// The grammatical subject of a static over `filter` ("Forests you
/// control", "All Swamps", "Each creature you control").
fn population_subject(
    filter: &ObjectFilter,
    quantifier: Option<ironsmith_core::SetQuantifierSurface>,
) -> String {
    crate::static_abilities::grant_subject_with_set_quantifier(filter, quantifier).0
}

pub(in crate::compiled_text) fn describe_source_line_merge(
    def: &CardDefinition,
    members: &[Ability],
    subject: &str,
) -> Option<String> {
    describe_conditioned_spell_and_activation_tax_pair(members, subject)
        .or_else(|| describe_cast_permission_with_any_mana_rider(members, subject))
        .or_else(|| describe_typed_source_line_merge(def, members, subject))
}

/// Which renderer asks for a clause: ordinary card text, or the semantic
/// audit (whose members are worded by the engine's audit display).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::compiled_text) enum ClausePath {
    Text,
    Audit,
}

/// The objects a clause is about.
#[derive(Debug, Clone, PartialEq)]
enum ClauseObjects {
    /// The source itself.
    Source,
    /// The object the source is attached to.
    Attached,
    Set(ObjectFilter),
}

impl ClauseObjects {
    fn of_filter(filter: &ObjectFilter) -> Self {
        if *filter == ObjectFilter::source() {
            Self::Source
        } else {
            Self::Set(filter.clone())
        }
    }

    /// Whether `self` and `other` are the same objects: equal filters, or the
    /// attached object named once by its filter and once by a grant to it.
    fn same_as(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Attached, Self::Set(filter)) | (Self::Set(filter), Self::Attached) => {
                attached_creature_subject(filter).is_some()
            }
            _ => self == other,
        }
    }
}

/// One static ability read as "<subject> <verb> <predicate> [<condition>]":
/// the typed parts both renderers print a shared-subject sentence from.
#[derive(Debug, Clone)]
pub(in crate::compiled_text) struct MemberClause {
    objects: ClauseObjects,
    reading: crate::static_abilities::StaticClauseReading,
    condition: Option<Condition>,
    /// A grant whose subject is one object by its filter (the source, the
    /// attached creature, "each ..."); `None` for an anthem.
    grant_reads_one_object: Option<bool>,
    protection: bool,
    /// "has base power and toughness 4/4" keeps its own verb beside granted
    /// abilities.
    own_has: bool,
}

/// What a clause's subject names, for a renderer that words the source and
/// the attached object itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::compiled_text) enum ClauseSubject {
    Source,
    Attached,
    Objects,
}

impl MemberClause {
    pub(in crate::compiled_text) fn subject(&self) -> ClauseSubject {
        match &self.objects {
            ClauseObjects::Source => ClauseSubject::Source,
            ClauseObjects::Attached => ClauseSubject::Attached,
            ClauseObjects::Set(filter) if attached_creature_subject(filter).is_some() => {
                ClauseSubject::Attached
            }
            ClauseObjects::Set(_) => ClauseSubject::Objects,
        }
    }

    /// The clause holds only under a condition.
    pub(in crate::compiled_text) fn is_conditioned(&self) -> bool {
        self.condition.is_some()
    }

    /// "gets +1/+1".
    pub(in crate::compiled_text) fn is_bonus(&self) -> bool {
        matches!(
            self.reading.predicate,
            crate::static_abilities::StaticClausePredicate::Gets(_)
        )
    }

    /// The clause grants an ability it prints in quotation marks.
    pub(in crate::compiled_text) fn quotes_ability(&self) -> bool {
        matches!(
            self.reading.predicate,
            crate::static_abilities::StaticClausePredicate::Has { keyword: false, .. }
        )
    }
}

/// `member` as a clause on `path`, for the payloads that read as one.
pub(in crate::compiled_text) fn member_clause(
    member: &Ability,
    path: ClausePath,
) -> Option<MemberClause> {
    if member.functional_zones.as_slice() != [Zone::Battlefield] {
        return None;
    }
    let static_ability = static_of(member)?;
    let model = static_ability.compiled_model()?;
    // Ordinary text words a conditioned sentence from its authored line.
    let conditioned_text = |condition: bool| condition && path == ClausePath::Text;
    match &model.payload {
        P::Anthem(anthem) => {
            // A fixed or per-count modifier is worded by the anthem itself;
            // other values are worded by the value renderer. The audit
            // reads a per-count modifier as its own sentence.
            let fixed = |value: &ironsmith_core::AnthemValue| {
                matches!(value, ironsmith_core::AnthemValue::Fixed(_))
            };
            if matches!(anthem.power, ironsmith_core::AnthemValue::Dynamic(_))
                || matches!(anthem.toughness, ironsmith_core::AnthemValue::Dynamic(_))
                || (path == ClausePath::Audit && !(fixed(&anthem.power) && fixed(&anthem.toughness)))
                || conditioned_text(anthem.condition.is_some())
            {
                return None;
            }
            Some(MemberClause {
                objects: match anthem.filter.as_ref() {
                    Some(filter) => ClauseObjects::Set(filter.clone()),
                    None => ClauseObjects::Source,
                },
                reading: static_ability.clause_reading()?,
                condition: anthem.condition.clone(),
                grant_reads_one_object: None,
                protection: false,
                own_has: false,
            })
        }
        P::GrantObjectAbilityForFilter(grant) => {
            if conditioned_text(grant.condition.is_some()) {
                return None;
            }
            let protection = matches!(
                &grant.ability.kind,
                ironsmith_core::AbilityKind::Static(granted)
                    if crate::static_abilities::StaticAbility::from_model(granted.clone())
                        .protection_from()
                        .is_some()
            );
            let objects = ClauseObjects::of_filter(&grant.filter);
            let reads_one_object = objects == ClauseObjects::Source
                || attached_creature_subject(&grant.filter).is_some()
                || grant.set_quantifier_surface
                    == Some(ironsmith_core::SetQuantifierSurface::Each);
            let mut reading = static_ability.clause_reading()?;
            // The audit display names a set you control by one of its
            // members ("A Sliver you control has double strike"); a sentence
            // about several of its abilities names the set ("Slivers you
            // control have double strike and haste", Thrumming Hivepool).
            if path == ClausePath::Audit
                && !reads_one_object
                && reading.singular
                && grant.set_quantifier_surface.is_none()
                && grant.filter.controller == Some(PlayerFilter::You)
                && grant.filter.any_of.is_empty()
                && (grant.filter.with_counter.is_none()
                    || grant.filter.union_surface.counter_requirement_surface().2)
                && let (subject, "are", _) =
                    crate::compiled_text::audit_readings::set_subject(&grant.filter)
            {
                reading.subject = subject;
                reading.singular = false;
            }
            Some(MemberClause {
                grant_reads_one_object: Some(reads_one_object),
                objects,
                reading,
                condition: grant.condition.clone(),
                protection,
                own_has: false,
            })
        }
        // The audit reads the ability granted to the attached object;
        // ordinary text names an unconditional granted keyword as authored.
        P::AttachedAbilityGrant(grant) => {
            let granted_keyword = match &grant.ability.kind {
                ironsmith_core::AbilityKind::Static(granted) => {
                    Some(crate::static_abilities::StaticAbility::from_model(granted.clone()))
                        .filter(|granted| granted.is_keyword())
                }
                _ => None,
            };
            let reading = match path {
                ClausePath::Audit => static_ability.clause_reading()?,
                ClausePath::Text => {
                    let parts = grant.authored_parts.as_ref().filter(|parts| !parts.quoted)?;
                    if granted_keyword.is_none()
                        || grant.condition.is_some()
                        || !grant.additional_abilities.is_empty()
                        || grant.protection_does_not_remove_controlled_attachments
                    {
                        return None;
                    }
                    crate::static_abilities::StaticClauseReading {
                        subject: parts.subject.clone(),
                        singular: true,
                        predicate: crate::static_abilities::StaticClausePredicate::Has {
                            granted: parts.granted.clone(),
                            keyword: true,
                        },
                        condition: None,
                        pronoun_after_lead: false,
                        granted_closing: None,
                    }
                }
            };
            Some(MemberClause {
                objects: ClauseObjects::Attached,
                reading,
                condition: grant.condition.clone(),
                grant_reads_one_object: Some(true),
                protection: granted_keyword
                    .is_some_and(|granted| granted.protection_from().is_some()),
                own_has: false,
            })
        }
        // The object set's base power and toughness, and the card types and
        // subtypes it has in addition to its own.
        P::SetBasePowerToughness { filter, .. }
        | P::AddCardTypes { filter, .. }
        | P::AddSubtypes { filter, .. } => {
            let objects = ClauseObjects::of_filter(filter);
            Some(MemberClause {
                grant_reads_one_object: Some(
                    objects == ClauseObjects::Source
                        || attached_creature_subject(filter).is_some()
                        || filter.set_quantifier_surface()
                            == Some(ironsmith_core::SetQuantifierSurface::Each),
                ),
                objects,
                reading: static_ability.clause_reading()?,
                condition: None,
                protection: false,
                own_has: matches!(&model.payload, P::SetBasePowerToughness { .. }),
            })
        }
        _ => None,
    }
}

/// "Equipped creature gets +0/+3 and has vigilance." (Accorder's Shield),
/// "Nontoken creatures you control get +1/+1 and have vigilance." (Always
/// Watching), "Enchanted creature can't be blocked and has shroud."
/// (Protective Bubble), "Enchanted creature gets +4/+4, has flying and first
/// strike, and is an Angel in addition to its other types." (Angelic
/// Destiny): statics about one object set, printed as one sentence. Each
/// member supplies its subject and predicate as typed parts; equal object
/// sets are established on the members' filters.
pub(in crate::compiled_text) fn describe_shared_subject_clause_group(
    members: &[Ability],
    path: ClausePath,
) -> Option<String> {
    let clauses = members
        .iter()
        .map(|member| member_clause(member, path))
        .collect::<Option<Vec<_>>>()?;
    compose_shared_subject_clauses(&clauses, path, None).map(|(sentence, _)| sentence)
}

/// [`describe_shared_subject_clause_group`] over clauses already read, and
/// how the sentence ends (a closing quoted ability holds its period).
/// `subject` names the shared subject in place of the members' own wording.
pub(in crate::compiled_text) fn compose_shared_subject_clauses(
    clauses: &[MemberClause],
    path: ClausePath,
    subject: Option<&str>,
) -> Option<(String, ironsmith_core::sentence_punctuation::SentenceEnding)> {
    use crate::static_abilities::StaticClausePredicate as Predicate;
    use crate::static_abilities::StaticConditionReading as Gate;
    use ironsmith_core::sentence_punctuation::SentenceEnding;
    let (first, rest) = clauses.split_first()?;
    if rest.is_empty()
        || rest.iter().any(|clause| {
            !clause.objects.same_as(&first.objects) || clause.condition != first.condition
        })
        // "protection from black and from red" (Akroma's Memorial) shares
        // one "protection" between its qualities; the audit names each
        // protection whole.
        || (path == ClausePath::Text
            && clauses.iter().filter(|clause| clause.protection).count() > 1)
        // "are Food artifacts in addition to their other types" (Ygra): two
        // added-type members are one complement.
        || clauses
            .iter()
            .filter(|clause| matches!(clause.reading.predicate, Predicate::Is(_)))
            .count()
            > 1
    {
        return None;
    }
    // The anthem's number agrees with the object set. A grant on its own is
    // singular only for the source, the attached creature, or "each ...".
    let anthem_singular = clauses
        .iter()
        .find(|clause| clause.grant_reads_one_object.is_none())
        .map(|clause| clause.reading.singular);
    let every_grant_reads_one_object =
        clauses.iter().all(|clause| clause.grant_reads_one_object != Some(false));
    let singular = match anthem_singular {
        Some(singular) => singular,
        None if first.reading.singular == every_grant_reads_one_object => first.reading.singular,
        None => return None,
    };
    // One trailing gate over a list of granted abilities ("has trample,
    // hexproof, and haste as long as your opponents control a
    // planeswalker", Syr Ginger): every member words the same gate.
    // "As long as there are seven or more cards in your graveyard, this
    // creature gets +3/+3 and has flying." (Mystic Enforcer): the audit reads
    // a gate over a bonus and what the object has first; over granted
    // keywords alone it closes the sentence.
    let mut gate_leads = false;
    let trailing_gate = match &first.reading.condition {
        None => {
            if clauses.iter().any(|clause| clause.reading.condition.is_some()) {
                return None;
            }
            None
        }
        Some(Gate::Trailing(gate)) => {
            let keywords_only = clauses.iter().all(|clause| {
                matches!(clause.reading.predicate, Predicate::Has { keyword: true, .. })
            });
            if clauses.iter().any(|clause| {
                clause.reading.condition != first.reading.condition
                    || clause.reading.pronoun_after_lead
            }) || (!keywords_only && path == ClausePath::Text)
            {
                return None;
            }
            gate_leads = !keywords_only;
            Some(gate.as_str())
        }
        Some(_) => return None,
    };
    // The predicates, each with its verb; granted abilities share a "has".
    let mut predicates: Vec<String> = Vec::new();
    let mut ending = SentenceEnding::Open;
    let mut index = 0usize;
    while index < clauses.len() {
        match &clauses[index].reading.predicate {
            Predicate::Gets(modifier) => {
                predicates.push(format!("{} {modifier}", if singular { "gets" } else { "get" }));
                index += 1;
            }
            Predicate::CantBeBlocked => {
                predicates.push("can't be blocked".to_string());
                index += 1;
            }
            Predicate::Is(complement) => {
                // The complement is worded for its own number.
                if clauses[index].reading.singular != singular {
                    return None;
                }
                predicates.push(format!("{} {complement}", if singular { "is" } else { "are" }));
                index += 1;
            }
            Predicate::Has { .. } => {
                // The run of granted abilities that share this "has".
                let mut granted_run: Vec<(String, bool)> = Vec::new();
                while let Some(clause) = clauses.get(index)
                    && let Predicate::Has { granted, keyword } = &clause.reading.predicate
                {
                    let closes_sentence =
                        index + 1 == clauses.len() && (trailing_gate.is_none() || gate_leads);
                    let fragment = match (&clause.reading.granted_closing, path) {
                        // A quoted ability that ends the sentence closes
                        // inside its quotation marks.
                        (Some(closing), _) if closes_sentence => {
                            ending = SentenceEnding::ClosedQuote;
                            closing.clone()
                        }
                        // The audit display names a keyword as its own line
                        // does; in a sentence it is a common noun.
                        (_, ClausePath::Audit) if *keyword => lowercase_first(granted),
                        _ => granted.clone(),
                    };
                    granted_run.push((fragment, *keyword));
                    index += 1;
                    if clause.own_has {
                        break;
                    }
                }
                // A quoted ability closes the sentence with its own period,
                // so only the last granted ability may be one.
                let (last, earlier) = granted_run.split_last()?;
                if earlier.iter().any(|(_, keyword)| !keyword) || (!last.1 && index < clauses.len())
                {
                    return None;
                }
                let mut predicate = String::from(if singular { "has " } else { "have " });
                match earlier {
                    [] => {}
                    [only] => {
                        predicate.push_str(&only.0);
                        predicate.push_str(" and ");
                    }
                    _ => {
                        for (granted, _) in earlier {
                            predicate.push_str(granted);
                            predicate.push_str(", ");
                        }
                        predicate.push_str("and ");
                    }
                }
                predicate.push_str(&last.0);
                predicates.push(predicate);
            }
        }
    }
    // "gets +4/+4, has flying and first strike, and is an Angel ...": three
    // or more predicates are a serial list.
    let mut sentence = subject.map_or_else(|| first.reading.subject.clone(), str::to_string);
    match predicates.as_slice() {
        [] => return None,
        [only] => {
            sentence.push(' ');
            sentence.push_str(only);
        }
        [left, right] => {
            sentence.push_str(&format!(" {left} and {right}"));
        }
        [leading @ .., last] => {
            for predicate in leading {
                sentence.push_str(&format!(" {predicate},"));
            }
            sentence.push_str(&format!(" and {last}"));
        }
    }
    match trailing_gate {
        Some(gate) if gate_leads => {
            // "Hellbent — As long as you have no cards in hand, ..." (CR
            // 207.2c): the ability word of an empty-hand gate.
            let ability_word = match &first.condition {
                Some(Condition::PlayerCardsInHandOrFewer { player: PlayerFilter::You, count: 0 }) => {
                    "Hellbent \u{2014} "
                }
                _ => "",
            };
            sentence = format!(
                "{ability_word}{}, {}",
                capitalize_first(gate),
                lowercase_first(&sentence)
            );
        }
        Some(gate) => {
            sentence.push(' ');
            sentence.push_str(gate);
        }
        None => {}
    }
    Some((sentence, ending))
}

/// The composers that render every word from typed fields (no member's own
/// display is embedded), so the semantic audit can use them as well.
pub(in crate::compiled_text) fn describe_typed_source_line_merge(
    def: &CardDefinition,
    members: &[Ability],
    subject: &str,
) -> Option<String> {
    describe_must_be_blocked_by_exactly_one_pair(members, subject)
        .or_else(|| describe_attached_turn_partitioned_keyword_pair(def, members))
        .or_else(|| describe_five_color_keyword_ladder(members))
        .or_else(|| describe_player_and_objects_protection_pair(members))
        .or_else(|| describe_player_and_object_union_hexproof_pair(members))
        .or_else(|| describe_land_population_animation_group(members))
        .or_else(|| describe_source_counter_threshold_keyword_and_subtype_pair(members, subject))
        .or_else(|| describe_conditioned_population_anthem_and_keyword_pair(members, subject))
        .or_else(|| describe_attached_ability_loss_and_set_characteristics_group(members))
        .or_else(|| describe_attached_anthem_keywords_and_combat_rule_group(members))
        .or_else(|| describe_conditioned_source_keyword_and_block_capacity_pair(members, subject))
        .or_else(|| describe_attached_anthem_with_conditional_replacement_pair(members))
        .or_else(|| describe_your_turn_anthem_and_keyword_pair(members, subject))
        .or_else(|| describe_enters_tapped_with_counters_pair(members, subject))
        .or_else(|| describe_attached_permanent_retype_with_granted_ability_group(members))
}

/// "This land enters tapped with two charge counters on it." (Vivid Crag,
/// The Watcher in the Water): the tapped entry and the entry counters of one
/// printed sentence.
fn describe_enters_tapped_with_counters_pair(members: &[Ability], subject: &str) -> Option<String> {
    let [tapped, counters] = members else {
        return None;
    };
    if tapped.functional_zones != counters.functional_zones
        || static_of(tapped)?.id() != crate::static_abilities::StaticAbilityId::EntersTapped
    {
        return None;
    }
    let P::EntersWithCountersValue { counter, count } = &model_of(counters)?.payload else {
        return None;
    };
    Some(format!(
        "{} enters tapped with {} on it",
        capitalize_first(subject),
        describe_put_counter_phrase(count, *counter)
    ))
}

/// "Enchanted permanent is a colorless land with "{T}: Add {C}" and loses all
/// other card types and abilities." (Imprisoned in the Moon), "... is a
/// colorless Clue artifact with "{2}, Sacrifice this artifact: Draw a card"
/// and loses all other abilities." (In Too Deep): the attached permanent's
/// card type is set, it keeps one granted ability, and everything else is
/// lost.
fn describe_attached_permanent_retype_with_granted_ability_group(
    members: &[Ability],
) -> Option<String> {
    let (loss, rest) = members.split_first()?;
    if !battlefield_only(members) {
        return None;
    }
    let P::RemoveAllAbilities(filter) = &model_of(loss)?.payload else {
        return None;
    };
    // The attached permanent itself: no characteristic narrows it.
    let [attachment] = filter.tagged_constraints.as_slice() else {
        return None;
    };
    let mut untagged = filter.clone();
    untagged.tagged_constraints.clear();
    if attachment.tag.as_str() != "enchanted"
        || attachment.relation != crate::target::TaggedOpbjectRelation::IsTaggedObject
        || untagged != ObjectFilter::default().in_zone(Zone::Battlefield)
    {
        return None;
    }
    let mut card_type = None;
    let mut names_lost_types = false;
    let mut subtype = None;
    let mut colorless = false;
    let mut granted = None;
    for member in rest {
        match &model_of(member)?.payload {
            P::SetCardTypes {
                filter: member_filter,
                card_types,
                loses_other_card_types_surface,
            } if member_filter == filter && card_type.is_none() => {
                let [only] = card_types.as_slice() else {
                    return None;
                };
                card_type = Some(*only);
                names_lost_types = *loses_other_card_types_surface;
            }
            P::AddSubtypes {
                filter: member_filter,
                subtypes,
            } if member_filter == filter && subtype.is_none() => {
                let [only] = subtypes.as_slice() else {
                    return None;
                };
                subtype = Some(only);
            }
            P::MakeColorless(member_filter) if member_filter == filter && !colorless => {
                colorless = true;
            }
            P::AttachedAbilityGrant(grant)
                if granted.is_none()
                    && grant.condition.is_none()
                    && grant.additional_abilities.is_empty() =>
            {
                granted = Some(
                    crate::static_abilities::StaticAbilityModelInterpreter::ability_from_model(
                        &grant.ability,
                    ),
                );
            }
            _ => return None,
        }
    }
    let card_type = card_type?;
    let granted = granted?;
    if !matches!(granted.kind, AbilityKind::Activated(_)) {
        return None;
    }
    let type_noun = card_type.name().to_ascii_lowercase();
    let mut words = Vec::new();
    if colorless {
        words.push("colorless".to_string());
    }
    if let Some(subtype) = subtype {
        words.push(subtype.to_string());
    }
    words.push(type_noun.clone());
    let quote = describe_inline_ability_with_self_subject(
        &granted,
        &format!("this {type_noun}"),
    );
    Some(format!(
        "Enchanted permanent is {} with \"{quote}\" and loses all other {}abilities",
        with_indefinite_article(&words.join(" ")),
        if names_lost_types { "card types and " } else { "" },
    ))
}

/// The attached creature a static's filter names ("Enchanted creature",
/// "Equipped creature"), when the filter is exactly that object.
fn attached_creature_subject(filter: &ObjectFilter) -> Option<&'static str> {
    exact_attached_creature_subject(filter)
}

/// A fixed, unconditional-surface anthem over `filter`: its modifier text.
fn fixed_anthem_modifier(
    anthem: &ironsmith_core::static_ability_model::Anthem<Condition>,
) -> Option<String> {
    let (ironsmith_core::AnthemValue::Fixed(power), ironsmith_core::AnthemValue::Fixed(toughness)) =
        (&anthem.power, &anthem.toughness)
    else {
        return None;
    };
    if anthem.set_quantifier_surface.is_some() || anthem.count_uses_where_x || anthem.additional_surface
    {
        return None;
    }
    Some(describe_fixed_anthem_modifier(*power, *toughness))
}

/// Oracle's order for a set of colors: a pair reads along the shorter arc of
/// the color wheel ("green and white", not "white and green").
fn color_set_words(colors: crate::color::ColorSet) -> Vec<String> {
    use crate::color::Color::*;
    let present = crate::color::Color::ALL
        .into_iter()
        .filter(|color| colors.contains(*color))
        .collect::<Vec<_>>();
    let ordered = match present.as_slice() {
        [White, Green] => vec![Green, White],
        [White, Red] => vec![Red, White],
        [Blue, Green] => vec![Green, Blue],
        _ => present,
    };
    ordered.into_iter().map(|color| color.name().to_string()).collect()
}

/// "Enchanted creature loses all abilities and is a blue Frog creature with
/// base power and toughness 1/1." (Frogify), "... is a Treefolk with base
/// power and toughness 0/4" (Lignify), "... named Legitimate Businessperson"
/// (Witness Protection): the attached creature loses its abilities and has
/// its creature types, and optionally its card type, colors, base power and
/// toughness and name, set.
fn describe_attached_ability_loss_and_set_characteristics_group(
    members: &[Ability],
) -> Option<String> {
    let (loss, rest) = members.split_first()?;
    if !battlefield_only(members) {
        return None;
    }
    let P::RemoveAllAbilities(filter) = &model_of(loss)?.payload else {
        return None;
    };
    let subject = attached_creature_subject(filter)?;
    let mut creature_noun = false;
    let mut creature_types: &[Subtype] = &[];
    let mut colors = None;
    let mut base_pt = None;
    let mut name = None;
    for member in rest {
        match &model_of(member)?.payload {
            P::SetCardTypes {
                filter: member_filter,
                card_types,
                ..
            } if member_filter == filter
                && card_types.as_slice() == [CardType::Creature]
                && !creature_noun =>
            {
                creature_noun = true;
            }
            P::SetCreatureSubtypes {
                filter: member_filter,
                subtypes,
            } if member_filter == filter && creature_types.is_empty() && !subtypes.is_empty() => {
                creature_types = subtypes;
            }
            P::SetColors {
                filter: member_filter,
                colors: set,
                ..
            } if member_filter == filter && colors.is_none() => {
                colors = Some(*set);
            }
            P::SetBasePowerToughness {
                filter: member_filter,
                power,
                toughness,
            } if member_filter == filter && base_pt.is_none() => {
                base_pt = Some((*power, *toughness));
            }
            P::SetName {
                filter: member_filter,
                name: set,
            } if member_filter == filter && name.is_none() => {
                name = Some(set);
            }
            _ => return None,
        }
    }
    if creature_types.is_empty() {
        return None;
    }
    let mut words = Vec::new();
    if let Some(colors) = colors {
        if colors.is_empty() {
            words.push("colorless".to_string());
        } else {
            words.push(join_with_and(&color_set_words(colors)));
        }
    }
    words.extend(creature_types.iter().map(|subtype| subtype.to_string()));
    if creature_noun {
        words.push("creature".to_string());
    }
    let mut text = format!(
        "{subject} loses all abilities and is {}",
        with_indefinite_article(&words.join(" "))
    );
    if let Some((power, toughness)) = base_pt {
        text.push_str(&format!(" with base power and toughness {power}/{toughness}"));
    }
    if let Some(name) = name {
        text.push_str(&format!(" named {name}"));
    }
    Some(text)
}

/// A granted combat rule that reads as a bare predicate of its recipient:
/// "can block an additional creature each combat", "assigns combat damage
/// equal to its toughness rather than its power".
fn combat_rule_predicate(rule: &Model) -> Option<String> {
    if let P::CanBlockAdditionalCreatureEachCombat(count) = &rule.payload {
        return Some(match count {
            1 => "can block an additional creature each combat".to_string(),
            count => format!(
                "can block an additional {} creatures each combat",
                i32::try_from(*count)
                    .ok()
                    .and_then(number_word)
                    .unwrap_or_else(|| count.to_string())
            ),
        });
    }
    (rule.id
        == Some(crate::static_abilities::StaticAbilityId::ThisCreatureAssignsCombatDamageUsingToughness))
    .then(|| "assigns combat damage equal to its toughness rather than its power".to_string())
}

/// "Enchanted creature gets +2/+2, has vigilance, and can block an
/// additional creature each combat." (Iona's Blessing), "Enchanted creature
/// gets +0/+2 and assigns combat damage equal to its toughness rather than
/// its power." (Gauntlets of Light): an anthem on the attached creature,
/// optional keyword grants, and a closing granted combat rule.
fn describe_attached_anthem_keywords_and_combat_rule_group(members: &[Ability]) -> Option<String> {
    let [anthem_member, keyword_members @ .., rule_member] = members else {
        return None;
    };
    if !battlefield_only(members) {
        return None;
    }
    let P::Anthem(anthem) = &model_of(anthem_member)?.payload else {
        return None;
    };
    let filter = anthem.filter.as_ref()?;
    let subject = attached_creature_subject(filter)?;
    if anthem.condition.is_some() || anthem.replacement_surface.is_some() {
        return None;
    }
    let modifier = fixed_anthem_modifier(anthem)?;
    let mut keywords = Vec::with_capacity(keyword_members.len());
    for member in keyword_members {
        let grant = object_keyword_grant(member)?;
        if grant.filter != filter || grant.condition.is_some() || grant.quantifier.is_some() {
            return None;
        }
        keywords.push(grant.keyword);
    }
    let P::GrantObjectAbilityForFilter(grant) = &model_of(rule_member)?.payload else {
        return None;
    };
    let ironsmith_core::AbilityKind::Static(rule) = &grant.ability.kind else {
        return None;
    };
    if grant.filter != *filter
        || grant.condition.is_some()
        || grant.set_quantifier_surface.is_some()
        || !grant.additional_abilities.is_empty()
    {
        return None;
    }
    let predicate = combat_rule_predicate(rule)?;
    Some(if keywords.is_empty() {
        format!("{subject} gets {modifier} and {predicate}")
    } else {
        format!(
            "{subject} gets {modifier}, has {}, and {predicate}",
            join_with_and(&keywords)
        )
    })
}

/// "As long as this creature is monstrous, it has reach and can block an
/// additional ninety-nine creatures each combat." (Hundred-Handed One): a
/// keyword and a blocking capacity the source has under one condition.
fn describe_conditioned_source_keyword_and_block_capacity_pair(
    members: &[Ability],
    subject: &str,
) -> Option<String> {
    let [keyword_member, capacity_member] = members else {
        return None;
    };
    if !battlefield_only(members) {
        return None;
    }
    let grant = object_keyword_grant(keyword_member)?;
    let condition = grant.condition?;
    if *grant.filter != ObjectFilter::source() || grant.quantifier.is_some() {
        return None;
    }
    let P::Conditional {
        ability: inner,
        condition: capacity_condition,
        ..
    } = &model_of(capacity_member)?.payload
    else {
        return None;
    };
    if capacity_condition != condition
        || !matches!(condition, Condition::SourceIsMonstrous)
        || !matches!(inner.payload, P::CanBlockAdditionalCreatureEachCombat(_))
    {
        return None;
    }
    Some(format!(
        "As long as {subject} is monstrous, it has {} and {}",
        grant.keyword,
        combat_rule_predicate(inner)?
    ))
}

/// "Equipped creature gets +1/+0. It gets +3/+1 instead as long as an
/// opponent has eight or more cards in their graveyard." (Mind Carver),
/// "Equipped creature gets +1/+1. If it's a Warrior, it gets +2/+1 instead."
/// (Relic Axe): a base anthem on the attached creature and the conditional
/// anthem that replaces it.
fn describe_attached_anthem_with_conditional_replacement_pair(
    members: &[Ability],
) -> Option<String> {
    let [base_member, replacement_member] = members else {
        return None;
    };
    if !battlefield_only(members) {
        return None;
    }
    let P::Anthem(base) = &model_of(base_member)?.payload else {
        return None;
    };
    let P::Anthem(replacement) = &model_of(replacement_member)?.payload else {
        return None;
    };
    let filter = base.filter.as_ref()?;
    let subject = attached_creature_subject(filter)?;
    let surface = replacement.replacement_surface.as_ref()?;
    let condition = replacement.condition.as_ref()?;
    if base.condition.is_some()
        || base.replacement_surface.is_some()
        || replacement.filter.as_ref() != Some(filter)
        || replacement.set_quantifier_surface.is_some()
        || replacement.count_uses_where_x
        || replacement.additional_surface
    {
        return None;
    }
    let base_modifier = fixed_anthem_modifier(base)?;
    let replaced = describe_fixed_anthem_modifier(surface.power, surface.toughness);
    // A condition on the attached creature itself leads as "If it's ...".
    if let Condition::AttachedToSourceMatches(attached) = condition {
        if !attached.tagged_constraints.is_empty() {
            return None;
        }
        let state = describe_simple_attached_match(attached)?;
        return Some(format!(
            "{subject} gets {base_modifier}. If it's {state}, it gets {replaced} instead"
        ));
    }
    let gate = attached_controller_graveyard_threshold(condition, filter)
        .unwrap_or_else(|| describe_condition(condition));
    Some(format!(
        "{subject} gets {base_modifier}. It gets {replaced} instead as long as {gate}"
    ))
}

/// "its controller has seven or more cards in their graveyard" (So Tiny): a
/// graveyard-size threshold on the controller of the attached object the
/// sentence is already about.
fn attached_controller_graveyard_threshold(
    condition: &Condition,
    attached: &ObjectFilter,
) -> Option<String> {
    let Condition::ValueComparison {
        left: Value::CardsInGraveyard(PlayerFilter::ControllerOf(crate::target::ObjectRef::Tagged(tag))),
        operator: crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
        right: Value::Fixed(count),
    } = condition
    else {
        return None;
    };
    let [constraint] = attached.tagged_constraints.as_slice() else {
        return None;
    };
    if constraint.tag != *tag {
        return None;
    }
    Some(format!(
        "its controller has {} or more cards in their graveyard",
        number_word(*count)?
    ))
}

/// "During your turn, equipped creature gets +1/+1 and has first strike."
/// (Hook Swords), "During your turn, this creature gets +2/+0 and has first
/// strike." (Prickleboar), "During your turn, creatures you control get
/// +1/+0 and have trample." (Street Riot): an anthem and a keyword grant
/// over one subject, both only during your turn.
fn describe_your_turn_anthem_and_keyword_pair(members: &[Ability], subject: &str) -> Option<String> {
    let [anthem_member, keyword_member] = members else {
        return None;
    };
    if !battlefield_only(members) {
        return None;
    }
    let P::Anthem(anthem) = &model_of(anthem_member)?.payload else {
        return None;
    };
    let your_turn = |condition: Option<&Condition>| {
        matches!(
            condition,
            Some(Condition::ActivationTiming(
                crate::ability::ActivationTiming::DuringYourTurn
            ))
        )
    };
    let grant = object_keyword_grant(keyword_member)?;
    if !your_turn(anthem.condition.as_ref())
        || !your_turn(grant.condition)
        || anthem.replacement_surface.is_some()
        || grant.quantifier.is_some()
    {
        return None;
    }
    let modifier = fixed_anthem_modifier(anthem)?;
    // (subject, singular)
    let (subject, singular) = match anthem.filter.as_ref() {
        None => {
            if *grant.filter != ObjectFilter::source() {
                return None;
            }
            (subject.to_string(), true)
        }
        Some(filter) => {
            if grant.filter != filter || filter.source {
                return None;
            }
            match attached_creature_subject(filter) {
                Some(attached) => (lowercase_first(attached), true),
                None if filter.tagged_constraints.is_empty() => {
                    (lowercase_first(&population_subject(filter, None)), false)
                }
                None => return None,
            }
        }
    };
    Some(if singular {
        format!(
            "During your turn, {subject} gets {modifier} and has {}",
            grant.keyword
        )
    } else {
        format!(
            "During your turn, {subject} get {modifier} and have {}",
            grant.keyword
        )
    })
}

/// "During your turn, spells your opponents cast cost {1} more to cast and
/// abilities your opponents activate cost {1} more to activate unless
/// they're mana abilities." (Tithe Taker): a spell tax and an activation tax
/// under one condition. The condition is printed once, by the first member.
fn describe_conditioned_spell_and_activation_tax_pair(
    members: &[Ability],
    subject: &str,
) -> Option<String> {
    let [spell_tax, activation_tax] = members else {
        return None;
    };
    let P::CostIncrease(increase) = &model_of(spell_tax)?.payload else {
        return None;
    };
    let condition = increase.condition.as_ref()?;
    let mut bare = model_of(activation_tax)?.clone();
    let P::ActivatedAbilityCostIncrease {
        condition: activation_condition,
        activator: Some(_),
        ..
    } = &mut bare.payload
    else {
        return None;
    };
    if activation_condition.as_ref() != Some(condition) {
        return None;
    }
    *activation_condition = None;
    let bare = crate::static_abilities::StaticAbility::from_model(bare);
    Some(format!(
        "{} and {}",
        describe_static_ability_with_subject(static_of(spell_tax)?, subject),
        describe_static_ability_with_subject(&bare, subject)
    ))
}

/// "During each player's turn, that player may cast a spell from among the
/// cards they don't own exiled with this creature, and mana of any type can
/// be spent to cast it." (Ian Malcolm, Chaotician): a play permission and the
/// mana-spending permission scoped to exactly the cards it covers.
fn describe_cast_permission_with_any_mana_rider(
    members: &[Ability],
    subject: &str,
) -> Option<String> {
    let [grant_member, spend_member] = members else {
        return None;
    };
    let grant_static = static_of(grant_member)?;
    // The permission itself, not one under a condition of its own.
    let P::Grants(grant) = &model_of(grant_member)?.payload else {
        return None;
    };
    // "cast it": the permission covers one spell each turn.
    if !matches!(grant.grantable, ironsmith_core::Grantable::PlayFrom)
        || grant.usage_limit.is_none()
    {
        return None;
    }
    let P::ManaSpendPermission { permission, .. } = &model_of(spend_member)?.payload else {
        return None;
    };
    if !matches!(
        permission.mode,
        ironsmith_core::value_model::ManaSpendMode::AnyColor
            | ironsmith_core::value_model::ManaSpendMode::AnyType
    ) || permission.mana_source_filter.is_some()
        || !matches!(
            &permission.scope,
            ironsmith_core::value_model::ManaSpendScope::CastingSpellsMatching(filter)
                if *filter == grant.filter
        )
    {
        return None;
    }
    Some(format!(
        "{}, and mana of any type can be spent to cast it",
        describe_static_ability_with_subject(grant_static, subject)
    ))
}

/// "This creature must be blocked by exactly one creature if able." (Nacatl
/// War-Pride): the block requirement and the one-blocker cap that makes it
/// "exactly one" are one printed rule.
fn describe_must_be_blocked_by_exactly_one_pair(
    members: &[Ability],
    subject: &str,
) -> Option<String> {
    let [requirement, maximum] = members else {
        return None;
    };
    let P::RuleRestriction {
        restriction: crate::effect::Restriction::MustBeBlocked(filter),
        additional_restrictions,
        ..
    } = &model_of(requirement)?.payload
    else {
        return None;
    };
    if !additional_restrictions.is_empty() || !filter.source {
        return None;
    }
    let P::CantBeBlockedByMoreThan(1) = &model_of(maximum)?.payload else {
        return None;
    };
    Some(format!(
        "{} must be blocked by exactly one creature if able",
        capitalize_first(subject)
    ))
}

/// "Equipped creature has deathtouch during your turn. Otherwise, it has
/// reach." (Hunter's Blowgun): two keyword grants to the attached object,
/// one on your turn and one on every other turn.
fn describe_attached_turn_partitioned_keyword_pair(
    def: &CardDefinition,
    members: &[Ability],
) -> Option<String> {
    let [your_turn, other_turns] = members else {
        return None;
    };
    let grant = |ability: &Ability| -> Option<(Option<Condition>, String)> {
        let P::AttachedAbilityGrant(grant) = &model_of(ability)?.payload else {
            return None;
        };
        if !grant.additional_abilities.is_empty()
            || grant.protection_does_not_remove_controlled_attachments
        {
            return None;
        }
        Some((grant.condition.clone(), granted_keyword_name(&grant.ability)?))
    };
    let (Some(Condition::YourTurn), your_keyword) = grant(your_turn)? else {
        return None;
    };
    let (Some(Condition::Not(inner)), other_keyword) = grant(other_turns)? else {
        return None;
    };
    if *inner != Condition::YourTurn {
        return None;
    }
    let attached = super::super::audit_attached_subject(def)?;
    Some(format!(
        "{} has {your_keyword} during your turn. Otherwise, it has {other_keyword}",
        capitalize_first(&attached)
    ))
}

/// "Each creature you control has vigilance if it's white, hexproof if it's
/// blue, lifelink if it's black, first strike if it's red, and trample if
/// it's green." (Scion of Draco): one keyword per color over one population,
/// in WUBRG order. A shorter run is separate printed lines (Righteous War).
fn describe_five_color_keyword_ladder(members: &[Ability]) -> Option<String> {
    if members.len() != crate::color::Color::ALL.len() || !battlefield_only(members) {
        return None;
    }
    let mut population: Option<ObjectFilter> = None;
    let mut arms = Vec::with_capacity(members.len());
    for (member, color) in members.iter().zip(crate::color::Color::ALL) {
        let grant = object_keyword_grant(member)?;
        if grant.condition.is_some()
            || grant.quantifier != Some(ironsmith_core::SetQuantifierSurface::Each)
            || grant.filter.colors != Some(crate::color::ColorSet::from_color(color))
        {
            return None;
        }
        let mut uncolored = grant.filter.clone();
        uncolored.colors = None;
        if population.as_ref().is_some_and(|known| *known != uncolored) {
            return None;
        }
        population = Some(uncolored);
        arms.push(format!("{} if it's {}", grant.keyword, color.name()));
    }
    Some(format!(
        "{} has {}",
        population_subject(&population?, Some(ironsmith_core::SetQuantifierSurface::Each)),
        join_with_and(&arms)
    ))
}

/// "You and permanents you control have protection from Salamanders." (Gor
/// Muldrak, Amphinologist): a protection grant to your permanents and the
/// same protection for you.
fn describe_player_and_objects_protection_pair(members: &[Ability]) -> Option<String> {
    let [object_member, player_member] = members else {
        return None;
    };
    if !battlefield_only(members) {
        return None;
    }
    let P::GrantObjectAbilityForFilter(grant) = &model_of(object_member)?.payload else {
        return None;
    };
    let ironsmith_core::AbilityKind::Static(granted) = &grant.ability.kind else {
        return None;
    };
    let P::Protection(crate::ability::ProtectionFrom::Permanents(quality)) = &granted.payload
    else {
        return None;
    };
    let P::PlayerProtectionFrom {
        player: PlayerFilter::You,
        source_filter,
        ..
    } = &model_of(player_member)?.payload
    else {
        return None;
    };
    if source_filter != quality
        || grant.condition.is_some()
        || grant.set_quantifier_surface.is_some()
        || !grant.additional_abilities.is_empty()
        || grant.filter.controller != Some(PlayerFilter::You)
        || grant.filter.source
    {
        return None;
    }
    Some(format!(
        "You and {} have {}",
        lowercase_first(&population_subject(&grant.filter, None)),
        granted_keyword_name(&grant.ability)?
    ))
}

/// "You, planeswalkers you control, and other creatures you control have
/// hexproof." (Shalai, Voice of Plenty): your own hexproof and a hexproof
/// grant to a union of your permanents.
fn describe_player_and_object_union_hexproof_pair(members: &[Ability]) -> Option<String> {
    let [player_member, object_member] = members else {
        return None;
    };
    if !battlefield_only(members) {
        return None;
    }
    let P::RuleRestriction {
        restriction: crate::effect::Restriction::PlayerHexproofFrom(PlayerFilter::You, sources),
        additional_restrictions,
        ..
    } = &model_of(player_member)?.payload
    else {
        return None;
    };
    if !additional_restrictions.is_empty() || *sources != ObjectFilter::default() {
        return None;
    }
    let P::GrantObjectAbilityForFilter(grant) = &model_of(object_member)?.payload else {
        return None;
    };
    let ironsmith_core::AbilityKind::Static(granted) = &grant.ability.kind else {
        return None;
    };
    if granted.id != Some(crate::static_abilities::StaticAbilityId::Hexproof)
        || grant.condition.is_some()
        || grant.set_quantifier_surface.is_some()
        || !grant.additional_abilities.is_empty()
        || grant.filter.controller != Some(PlayerFilter::You)
        || grant.filter.zone != Some(Zone::Battlefield)
        || grant.filter.any_of.len() < 2
    {
        return None;
    }
    let mut subjects = vec!["You".to_string()];
    for arm in &grant.filter.any_of {
        if arm.controller.is_some() || !arm.any_of.is_empty() {
            return None;
        }
        let mut population = arm.clone();
        population.controller = Some(PlayerFilter::You);
        population.zone = Some(Zone::Battlefield);
        population.other = false;
        subjects.push(format!(
            "{}{}",
            if arm.other { "other " } else { "" },
            lowercase_first(&population_subject(&population, None))
        ));
    }
    Some(format!("{} have hexproof", join_with_and(&subjects)))
}

/// "All Swamps are 1/1 black creatures that are still lands." (Kormus Bell),
/// "Forests you control are 1/1 green Elf creatures that are still lands."
/// (Ambush Commander), "Lands you control are 2/2 creatures with first
/// strike. They're still lands." (Natural Emergence): a land population
/// animated with a fixed base power and toughness, and optionally a color,
/// creature types or keywords.
fn describe_land_population_animation_group(members: &[Ability]) -> Option<String> {
    let (first, rest) = members.split_first()?;
    if !battlefield_only(members) {
        return None;
    }
    let P::AddCardTypes { filter, card_types } = &model_of(first)?.payload else {
        return None;
    };
    let land_population = if filter.subtypes.is_empty() {
        filter.card_types.as_slice() == [CardType::Land]
    } else {
        filter.card_types.is_empty()
            && filter.subtypes.iter().all(|subtype| subtype.is_basic_land_type())
    };
    if card_types.as_slice() != [CardType::Creature]
        || !land_population
        || filter.source
        || !filter.any_of.is_empty()
        || !filter.tagged_constraints.is_empty()
    {
        return None;
    }
    let mut base_pt = None;
    let mut color = None;
    let mut creature_types: &[Subtype] = &[];
    let mut keywords = Vec::new();
    for member in rest {
        match &model_of(member)?.payload {
            P::SetBasePowerToughness {
                filter: member_filter,
                power,
                toughness,
            } if member_filter == filter && base_pt.is_none() => {
                base_pt = Some((*power, *toughness));
            }
            P::SetColors {
                filter: member_filter,
                colors,
                ..
            } if member_filter == filter && color.is_none() => {
                let [single] = crate::color::Color::ALL
                    .into_iter()
                    .filter(|candidate| colors.contains(*candidate))
                    .collect::<Vec<_>>()[..]
                else {
                    return None;
                };
                color = Some(single);
            }
            P::AddSubtypes {
                filter: member_filter,
                subtypes,
            } if member_filter == filter && creature_types.is_empty() && !subtypes.is_empty() => {
                creature_types = subtypes;
            }
            P::GrantObjectAbilityForFilter(_) => {
                let grant = object_keyword_grant(member)?;
                if grant.filter != filter || grant.condition.is_some() || grant.quantifier.is_some()
                {
                    return None;
                }
                keywords.push(grant.keyword);
            }
            _ => return None,
        }
    }
    let (power, toughness) = base_pt?;
    let subject = population_subject(filter, None);
    if !keywords.is_empty() {
        if color.is_some() || !creature_types.is_empty() {
            return None;
        }
        return Some(format!(
            "{subject} are {power}/{toughness} creatures with {}. They're still lands",
            join_with_and(&keywords)
        ));
    }
    let mut description = format!("{power}/{toughness}");
    if let Some(color) = color {
        description.push(' ');
        description.push_str(color.name());
    }
    for subtype in creature_types {
        description.push(' ');
        description.push_str(&subtype.to_string());
    }
    Some(format!(
        "{subject} are {description} creatures that are still lands"
    ))
}

/// "As long as this creature has three or more +1/+1 counters on it, it has
/// flying and is a Knight in addition to its other types." (Skyknight
/// Squire): a keyword and a creature type the source has under one counter
/// threshold on itself.
fn describe_source_counter_threshold_keyword_and_subtype_pair(
    members: &[Ability],
    subject: &str,
) -> Option<String> {
    let [keyword_member, subtype_member] = members else {
        return None;
    };
    if !battlefield_only(members) {
        return None;
    }
    let grant = object_keyword_grant(keyword_member)?;
    let condition = grant.condition?;
    if *grant.filter != ObjectFilter::source() || grant.quantifier.is_some() {
        return None;
    }
    let P::Conditional {
        ability: inner,
        condition: subtype_condition,
        ..
    } = &model_of(subtype_member)?.payload
    else {
        return None;
    };
    let P::AddSubtypes { filter, subtypes } = &inner.payload else {
        return None;
    };
    let [subtype] = subtypes.as_slice() else {
        return None;
    };
    if subtype_condition != condition || *filter != ObjectFilter::source() {
        return None;
    }
    let threshold = source_counter_threshold_condition_surface(condition, subject)?;
    Some(format!(
        "As long as {threshold}, it has {} and is {} in addition to its other types",
        grant.keyword,
        with_indefinite_article(&subtype.to_string())
    ))
}

/// "As long as Raksha Golden Cub is equipped, Cat creatures you control get
/// +2/+2 and have double strike." (Raksha Golden Cub): an anthem and a
/// keyword grant over one population under one condition.
fn describe_conditioned_population_anthem_and_keyword_pair(
    members: &[Ability],
    subject: &str,
) -> Option<String> {
    let [anthem_member, keyword_member] = members else {
        return None;
    };
    if !battlefield_only(members) {
        return None;
    }
    let P::Anthem(anthem) = &model_of(anthem_member)?.payload else {
        return None;
    };
    let (ironsmith_core::AnthemValue::Fixed(power), ironsmith_core::AnthemValue::Fixed(toughness)) =
        (&anthem.power, &anthem.toughness)
    else {
        return None;
    };
    let population = anthem.filter.as_ref()?;
    let condition = anthem.condition.as_ref()?;
    let grant = object_keyword_grant(keyword_member)?;
    if !matches!(condition, Condition::SourceIsEquipped)
        || grant.condition != Some(condition)
        || grant.filter != population
        || grant.quantifier.is_some()
        || anthem.set_quantifier_surface.is_some()
        || anthem.count_uses_where_x
        || anthem.additional_surface
        || anthem.replacement_surface.is_some()
        || population.source
        || !population.tagged_constraints.is_empty()
    {
        return None;
    }
    Some(format!(
        "As long as {subject} is equipped, {} get {} and have {}",
        lowercase_first(&population_subject(population, None)),
        describe_fixed_anthem_modifier(*power, *toughness),
        grant.keyword
    ))
}
